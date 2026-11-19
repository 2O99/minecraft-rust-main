//! The fog: `EntityRenderer.setupFog` with OptiFine's fog options
//! (`ofFogType`, `ofFogStart`, `ofDepthFog`, `ofClearWater`), the far plane
//! of `setupCameraTransform`, and the end of `updateFogColor` (water or
//! lava around the eye, the light about the view entity, the void's dark,
//! blindness and night vision).
//!
//! OptiFine's Fog option picks how the fog is measured: Fancy (`ofFogType`
//! 2) asks for `GL_EYE_RADIAL_NV`, the distance from the eye, and cuts the
//! far plane to 0.95 of the render distance; Fast (1) leaves the depth
//! along the view and cuts it to 0.83; OFF (3) turns `GL_FOG` off for the
//! terrain, the entities, the particles and the weather whenever the
//! ordinary fog would apply (`fogStandard`). The sky keeps its fog in every
//! case, and so does the fog of blindness, water and lava.

use crate::entity::player::EYE_HEIGHT;
use crate::game::Game;
use crate::player::PlayerState;
use glam::{Mat4, Vec3};
use mc_core::MathHelper;
use mc_item::potion;
use mc_render::FogMode;
use mc_world::block::shape;

/// OptiFine's `ofFogType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FogType {
    Fast,
    Fancy,
    Off,
}

impl FogType {
    /// `ofFogType`: 1 Fast, 2 Fancy, 3 OFF.
    pub fn from_option(v: i32) -> Self {
        match v {
            2 => FogType::Fancy,
            3 => FogType::Off,
            _ => FogType::Fast,
        }
    }
}

/// OptiFine's fog options.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogOptions {
    pub fog_type: FogType,
    /// `ofFogStart`: where linear fog starts, as a fraction of the far
    /// plane (`Config.getFogStart`).
    pub start: f32,
    /// `ofDepthFog`: the fog closes in and darkens near the void.
    pub depth_fog: bool,
    /// `ofClearWater`: thin fog under water.
    pub clear_water: bool,
}

impl Default for FogOptions {
    /// OptiFine's defaults.
    fn default() -> Self {
        FogOptions {
            fog_type: FogType::Fast,
            start: 0.8,
            depth_fog: true,
            clear_water: false,
        }
    }
}

/// The material of the block the camera is in
/// (`ActiveRenderInfo.getBlockAtEntityViewpoint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Medium {
    #[default]
    Air,
    Water,
    Lava,
}

/// What the fog depends on about the view entity and its world.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FogState {
    /// What the camera is in.
    pub medium: Medium,
    /// `capabilities.isCreativeMode`: no depth fog.
    pub creative: bool,
    /// `WorldProvider.getWorldHasVoidParticles`
    pub void_particles: bool,
    /// `WorldProvider.getVoidFogYFactor`: 1 for flat worlds, else 1/32.
    pub void_fog_y_factor: f64,
    /// `WorldProvider.doesXZShowFog` (the Nether's provider).
    pub xz_shows_fog: bool,
    /// The sky light of the view entity's `getBrightnessForRender`.
    pub sky_light: u8,
    /// The view entity's `posY`, interpolated.
    pub y: f64,
    /// The ticks left of a blindness effect.
    pub blindness: Option<i32>,
    /// A water breathing effect.
    pub water_breathing: bool,
    /// `getNightVisionBrightness` while a night vision effect lasts.
    pub night_vision: Option<f32>,
    /// `EnchantmentHelper.getRespiration`
    pub respiration: i32,
}

/// The fog of a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogSetup {
    /// `farPlaneDistance`
    pub far_plane: f32,
    /// `setupFog(0)` for the terrain, the entities, the particles and the
    /// weather, or `None` while `GL_FOG` is off for them.
    pub world: Option<FogMode>,
    /// `setupFog(-1)` for the sky.
    pub sky: FogMode,
    /// `GL_FOG_DISTANCE_MODE_NV` is `GL_EYE_RADIAL_NV`.
    pub radial: bool,
}

/// `setupCameraTransform`'s `farPlaneDistance`: the render distance in
/// blocks, cut to 0.95 of it for Fancy fog and 0.83 for Fast.
pub fn far_plane(render_distance: i32, fog_type: FogType) -> f32 {
    let far = (render_distance * 16) as f32;
    match fog_type {
        FogType::Fancy => far * 0.95,
        FogType::Fast => far * 0.83,
        FogType::Off => far,
    }
}

/// `setupCameraTransform`'s far clipping distance: twice the far plane,
/// at least 128 (256 in the End).
pub fn clip_distance(far_plane: f32, the_end: bool) -> f32 {
    if the_end {
        256.0
    } else {
        (far_plane * 2.0).max(128.0)
    }
}

/// `setupFog(par1, partial)`, `sky` standing for `par1 < 0`: the fog mode
/// and `fogStandard` (neither blindness nor a liquid).
pub fn setup_fog(o: &FogOptions, s: &FogState, far_plane: f32, sky: bool) -> (FogMode, bool) {
    if let Some(duration) = s.blindness {
        let mut d = 5.0;
        if duration < 20 {
            d = 5.0 + (far_plane - 5.0) * (1.0 - duration as f32 / 20.0);
        }
        let mode = if sky {
            FogMode::Linear {
                start: 0.0,
                end: d * 0.8,
            }
        } else {
            FogMode::Linear {
                start: d * 0.25,
                end: d,
            }
        };
        return (mode, false);
    }
    // `cloudFog` comes next: `RenderGlobal.hasCloudFog` is always false.
    match s.medium {
        Medium::Water => {
            let mut density = if s.water_breathing {
                0.05
            } else {
                0.1 - s.respiration as f32 * 0.03
            };
            if o.clear_water {
                density = 0.02;
            }
            (FogMode::Exp { density }, false)
        }
        Medium::Lava => (FogMode::Exp { density: 2.0 }, false),
        Medium::Air => {
            let mut d = far_plane;
            if o.depth_fog && s.void_particles && !s.creative {
                let mut k = s.sky_light as f64 / 16.0 + (s.y + 4.0) / 32.0;
                if k < 1.0 {
                    if k < 0.0 {
                        k = 0.0;
                    }
                    k *= k;
                    let f = (100.0 * k as f32).max(5.0);
                    if d > f {
                        d = f;
                    }
                }
            }
            let mut mode = if sky {
                FogMode::Linear { start: 0.0, end: d }
            } else {
                FogMode::Linear {
                    start: d * o.start,
                    end: d,
                }
            };
            if s.xz_shows_fog {
                mode = FogMode::Linear {
                    start: far_plane * 0.05,
                    end: far_plane,
                };
            }
            (mode, true)
        }
    }
}

/// The fog of a frame: `setupFog(-1)` for the sky and `setupFog(0)` for the
/// rest, which OptiFine's Fog OFF leaves without fog when it is the
/// ordinary kind.
pub fn setup(o: &FogOptions, s: &FogState, render_distance: i32) -> FogSetup {
    let far = far_plane(render_distance, o.fog_type);
    let (world, standard) = setup_fog(o, s, far, false);
    let (sky, _) = setup_fog(o, s, far, true);
    FogSetup {
        far_plane: far,
        world: (!(o.fog_type == FogType::Off && standard)).then_some(world),
        sky,
        radial: o.fog_type == FogType::Fancy,
    }
}

/// `EntityRenderer.updateRenderer`'s `fogColor1` target: the light at the
/// view entity's block, raised towards 1 with the render distance.
pub fn fog_brightness_target(light_brightness: f32, render_distance: i32) -> f32 {
    let d = render_distance as f32 / 16.0;
    light_brightness * (1.0 - d) + d
}

/// The end of `updateFogColor`, from the world's fog colour (sky, sunrise,
/// rain and thunder already blended in): water or lava around the eye,
/// `brightness` (`fogColor2 → fogColor1`), the dark near the void and of
/// blindness, and night vision.
pub fn finish_fog_color(base: [f32; 3], o: &FogOptions, s: &FogState, brightness: f32) -> [f32; 3] {
    let [mut r, mut g, mut b] = base;
    match s.medium {
        Medium::Water => {
            let k = s.respiration as f32 * 0.2;
            r = 0.02 + k;
            g = 0.02 + k;
            b = 0.2 + k;
        }
        Medium::Lava => {
            r = 0.6;
            g = 0.1;
            b = 0.0;
        }
        Medium::Air => {}
    }
    r *= brightness;
    g *= brightness;
    b *= brightness;
    let factor = if o.depth_fog {
        s.void_fog_y_factor
    } else {
        1.0
    };
    let mut k = s.y * factor;
    if let Some(duration) = s.blindness {
        if duration < 20 {
            k *= (1.0 - duration as f32 / 20.0) as f64;
        } else {
            k = 0.0;
        }
    }
    if k < 1.0 {
        if k < 0.0 {
            k = 0.0;
        }
        k *= k;
        r = (r as f64 * k) as f32;
        g = (g as f64 * k) as f32;
        b = (b as f64 * k) as f32;
    }
    if let Some(nv) = s.night_vision {
        // Brighten towards the colour scaled until its largest channel is 1.
        let mut m = 1.0 / r;
        if m > 1.0 / g {
            m = 1.0 / g;
        }
        if m > 1.0 / b {
            m = 1.0 / b;
        }
        r = r * (1.0 - nv) + r * m * nv;
        g = g * (1.0 - nv) + g * m * nv;
        b = b * (1.0 - nv) + b * m * nv;
    }
    [r, g, b]
}

/// `EntityRenderer.getNightVisionBrightness` while the player has night
/// vision: full until ten seconds are left, then flickering out.
pub fn night_vision_brightness(player: &PlayerState, partial: f32) -> Option<f32> {
    let duration = player.effects.get(potion::NIGHT_VISION)?.duration;
    Some(if duration > 200 {
        1.0
    } else {
        0.7 + MathHelper::sin((duration as f32 - partial) * std::f32::consts::PI * 0.2) * 0.3
    })
}

/// The fog's view of the game: the local player as the view entity, seen
/// through the frame's `modelview`.
pub fn fog_state(game: &Game, modelview: Mat4, partial: f32) -> FogState {
    let e = &game.entity.e;
    let p = &game.player;
    let armor = p.inventory.armor.iter().map(|s| s.as_ref());
    FogState {
        medium: medium_at(game, view_point(game, modelview, partial)),
        creative: p.abilities.instabuild,
        void_particles: game.world_has_void_particles(),
        void_fog_y_factor: game.void_fog_y_factor(),
        xz_shows_fog: game.is_hell(),
        sky_light: e.light_for_render(&game.world).1,
        y: e.render_pos(partial)[1],
        blindness: p.effects.get(potion::BLINDNESS).map(|e| e.duration),
        water_breathing: p.is_potion_active(potion::WATER_BREATHING),
        night_vision: night_vision_brightness(p, partial),
        // EnchantmentHelper.getRespiration: the best of the armour.
        respiration: mc_item::enchantment::max_level(mc_item::enchantment::RESPIRATION, armor),
    }
}

/// `ActiveRenderInfo.projectViewFromEntity`: where the camera looks from,
/// as the eye (`posY + getEyeHeight`) plus the screen centre on the near
/// plane, unprojected through the frame's modelview (`objectX/Y/Z`).
pub fn view_point(game: &Game, modelview: Mat4, partial: f32) -> [f64; 3] {
    let e = &game.entity.e;
    let pd = partial as f64;
    // gluUnProject of the screen centre at window depth 0: the point on the
    // near plane (0.05 ahead of the eye) straight in front of the camera.
    let near = modelview
        .inverse()
        .transform_point3(Vec3::new(0.0, 0.0, -0.05));
    [
        e.prev_pos_x + (e.pos_x - e.prev_pos_x) * pd + near.x as f64,
        e.prev_pos_y + (e.pos_y - e.prev_pos_y) * pd + EYE_HEIGHT as f64 + near.y as f64,
        e.prev_pos_z + (e.pos_z - e.prev_pos_z) * pd + near.z as f64,
    ]
}

/// `ActiveRenderInfo.getBlockAtEntityViewpoint`'s material: the block at
/// the view point, or the one above it when the point is over the surface
/// of the liquid it is in.
pub fn medium_at(game: &Game, p: [f64; 3]) -> Medium {
    let w = &game.world;
    // ChunkPosition(Vec3) floors each coordinate.
    let (x, mut y, z) = (
        MathHelper::floor_double(p[0]),
        MathHelper::floor_double(p[1]),
        MathHelper::floor_double(p[2]),
    );
    let mut def = w.def(x, y, z);
    if def.is_some_and(|d| d.material.liquid) {
        let fill = shape::liquid_height_percent(w.metadata(x, y, z)) - 0.111_111_11;
        let surface = (y + 1) as f32 - fill;
        if p[1] >= surface as f64 {
            y += 1;
            def = w.def(x, y, z);
        }
    }
    match def.map(|d| d.material.name) {
        Some("water") => Medium::Water,
        Some("lava") => Medium::Lava,
        _ => Medium::Air,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(mode: FogMode) -> (f32, f32) {
        match mode {
            FogMode::Linear { start, end } => (start, end),
            FogMode::Exp { .. } => panic!("not linear: {mode:?}"),
        }
    }

    fn air() -> FogState {
        FogState {
            void_fog_y_factor: 0.031_25,
            sky_light: 15,
            y: 70.0,
            ..FogState::default()
        }
    }

    #[test]
    fn the_far_plane_follows_the_fog_type() {
        assert!((far_plane(12, FogType::Fast) - 192.0 * 0.83).abs() < 1e-4);
        assert!((far_plane(12, FogType::Fancy) - 192.0 * 0.95).abs() < 1e-4);
        assert_eq!(far_plane(12, FogType::Off), 192.0);
        assert_eq!(clip_distance(far_plane(2, FogType::Off), false), 128.0);
        assert_eq!(clip_distance(far_plane(16, FogType::Off), false), 512.0);
        assert_eq!(clip_distance(512.0, true), 256.0);
    }

    #[test]
    fn ordinary_fog_starts_at_the_fog_start_option() {
        let o = FogOptions::default();
        let f = setup(&o, &air(), 12);
        let far = 192.0 * 0.83;
        let (start, end) = linear(f.world.unwrap());
        assert!((start - far * 0.8).abs() < 1e-3 && (end - far).abs() < 1e-3);
        // The sky's fog starts at the eye and ends at the far plane.
        assert_eq!(linear(f.sky), (0.0, far));
        assert!(!f.radial, "Fast fog is planar");
        let fancy = setup(
            &FogOptions {
                fog_type: FogType::Fancy,
                start: 0.2,
                ..o
            },
            &air(),
            12,
        );
        assert!(fancy.radial);
        let (start, _) = linear(fancy.world.unwrap());
        assert!((start - 192.0 * 0.95 * 0.2).abs() < 1e-3);
    }

    #[test]
    fn fog_off_clears_the_world_but_not_the_sky() {
        let o = FogOptions {
            fog_type: FogType::Off,
            ..FogOptions::default()
        };
        let f = setup(&o, &air(), 8);
        assert_eq!(f.world, None);
        assert_eq!(linear(f.sky), (0.0, 128.0));
        // Water's fog is no ordinary fog: it stays.
        let water = FogState {
            medium: Medium::Water,
            ..air()
        };
        assert_eq!(
            setup(&o, &water, 8).world,
            Some(FogMode::Exp { density: 0.1 })
        );
    }

    #[test]
    fn liquids_use_exponential_fog() {
        let o = FogOptions::default();
        let mut s = FogState {
            medium: Medium::Water,
            respiration: 2,
            ..air()
        };
        let (mode, standard) = setup_fog(&o, &s, 100.0, false);
        assert!(!standard);
        let FogMode::Exp { density } = mode else {
            panic!("{mode:?}")
        };
        assert!((density - 0.04).abs() < 1e-6, "respiration thins it");
        s.water_breathing = true;
        assert_eq!(
            setup_fog(&o, &s, 100.0, false).0,
            FogMode::Exp { density: 0.05 }
        );
        let clear = FogOptions {
            clear_water: true,
            ..o
        };
        assert_eq!(
            setup_fog(&clear, &s, 100.0, true).0,
            FogMode::Exp { density: 0.02 }
        );
        s.medium = Medium::Lava;
        assert_eq!(
            setup_fog(&o, &s, 100.0, false).0,
            FogMode::Exp { density: 2.0 }
        );
    }

    #[test]
    fn blindness_closes_the_fog_in_to_five_blocks() {
        let o = FogOptions::default();
        let mut s = FogState {
            blindness: Some(200),
            ..air()
        };
        assert_eq!(linear(setup_fog(&o, &s, 100.0, false).0), (1.25, 5.0));
        assert_eq!(linear(setup_fog(&o, &s, 100.0, true).0), (0.0, 4.0));
        // Wearing off over the last second.
        s.blindness = Some(10);
        assert_eq!(linear(setup_fog(&o, &s, 105.0, false).0).1, 55.0);
    }

    #[test]
    fn depth_fog_closes_in_near_the_void() {
        let o = FogOptions::default();
        let s = FogState {
            void_particles: true,
            sky_light: 0,
            y: 12.0,
            ..air()
        };
        // (0 / 16 + 16 / 32)² × 100 = 25 blocks.
        assert_eq!(linear(setup_fog(&o, &s, 150.0, true).0), (0.0, 25.0));
        // Not in creative, not without the option, not in daylight.
        let creative = FogState {
            creative: true,
            ..s
        };
        assert_eq!(linear(setup_fog(&o, &creative, 150.0, true).0).1, 150.0);
        let off = FogOptions {
            depth_fog: false,
            ..o
        };
        assert_eq!(linear(setup_fog(&off, &s, 150.0, true).0).1, 150.0);
        let lit = FogState { sky_light: 15, ..s };
        assert_eq!(linear(setup_fog(&o, &lit, 150.0, true).0).1, 150.0);
        // At the bottom of the world it never closes in nearer than 5.
        let bottom = FogState { y: -4.0, ..s };
        assert_eq!(linear(setup_fog(&o, &bottom, 150.0, true).0).1, 5.0);
    }

    #[test]
    fn the_fog_colour_darkens_under_water_and_near_the_void() {
        let o = FogOptions::default();
        let base = [0.7, 0.8, 1.0];
        assert_eq!(finish_fog_color(base, &o, &air(), 1.0), base);
        let water = FogState {
            medium: Medium::Water,
            ..air()
        };
        assert_eq!(finish_fog_color(base, &o, &water, 1.0), [0.02, 0.02, 0.2]);
        let lava = FogState {
            medium: Medium::Lava,
            ..air()
        };
        assert_eq!(finish_fog_color(base, &o, &lava, 0.5), [0.3, 0.05, 0.0]);
        // At y 16 the void factor is 0.5: a quarter of the colour.
        let low = FogState { y: 16.0, ..air() };
        let c = finish_fog_color(base, &o, &low, 1.0);
        assert!((c[2] - 0.25).abs() < 1e-6, "{c:?}");
        // Without depth fog the factor is 1: only below y 1.
        let off = FogOptions {
            depth_fog: false,
            ..o
        };
        assert_eq!(finish_fog_color(base, &off, &low, 1.0), base);
        // Blindness is black.
        let blind = FogState {
            blindness: Some(100),
            ..air()
        };
        assert_eq!(finish_fog_color(base, &o, &blind, 1.0), [0.0; 3]);
    }

    #[test]
    fn night_vision_lifts_the_fog_colour() {
        let o = FogOptions::default();
        let s = FogState {
            night_vision: Some(1.0),
            ..air()
        };
        let c = finish_fog_color([0.25, 0.4, 0.5], &o, &s, 1.0);
        assert!(
            (c[2] - 1.0).abs() < 1e-6 && (c[0] - 0.5).abs() < 1e-6,
            "{c:?}"
        );
    }

    #[test]
    fn the_brightness_target_rises_with_the_render_distance() {
        assert_eq!(fog_brightness_target(0.0, 16), 1.0);
        assert_eq!(fog_brightness_target(1.0, 2), 1.0);
        assert!((fog_brightness_target(0.0, 8) - 0.5).abs() < 1e-6);
    }
}
