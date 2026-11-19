//! The sky and the clouds: what `RenderGlobal.renderSky` draws between its
//! sky planes (the sunrise glow, the sun, the moon and the stars; the End's
//! sky box) and `renderClouds` / `renderCloudsFancy`, under OptiFine's
//! switches.
//!
//! The planes themselves (`glSkyList` above, the void and `glSkyList2` at
//! the horizon below) are drawn per pixel by the renderer's sky passes; the
//! geometry here goes into [`Tess`] lists drawn between them.

use super::RenderCtx;
use super::custom_sky::CustomSky;
use crate::game::Game;
use glam::Vec3;
use mc_core::{JavaRandom, MathHelper};
use mc_render::tess::{AlphaTest, Fog, TessBlend, TessState};
use mc_render::{Tess, TextureId};
use mc_world::celestial::{self, Weather};
use std::f32::consts::PI;
use std::sync::OnceLock;

/// `RenderGlobal.locationSunPng`
pub const SUN: &str = "minecraft/textures/environment/sun.png";
/// `RenderGlobal.locationMoonPhasesPng`
pub const MOON_PHASES: &str = "minecraft/textures/environment/moon_phases.png";
/// `RenderGlobal.locationCloudsPng`
pub const CLOUDS: &str = "minecraft/textures/environment/clouds.png";
/// `RenderGlobal.locationEndSkyPng`
pub const END_SKY: &str = "minecraft/textures/environment/end_sky.png";

/// `WorldProvider.getCloudHeight`
const CLOUD_HEIGHT: f32 = 128.0;

/// OptiFine's Clouds option resolved (`Config.isCloudsOff`,
/// `isCloudsFancy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clouds {
    Off,
    #[default]
    Fast,
    Fancy,
}

impl Clouds {
    /// `ofClouds`: 0 Default (fancy with Fancy graphics), 1 Fast, 2 Fancy,
    /// 3 Off.
    pub fn from_option(of_clouds: i32, fancy_graphics: bool) -> Self {
        match of_clouds {
            1 => Clouds::Fast,
            2 => Clouds::Fancy,
            3 => Clouds::Off,
            _ if fancy_graphics => Clouds::Fancy,
            _ => Clouds::Fast,
        }
    }
}

/// The options the sky and the clouds are drawn with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SkyOptions {
    /// OptiFine's Sky (`Config.isSkyEnabled`): the sky planes and the End's
    /// sky box.
    pub sky: bool,
    /// Sun & Moon (`Config.isSunMoonEnabled`): their textures and the
    /// sunrise glow.
    pub sun_moon: bool,
    /// Stars (`Config.isStarsEnabled`)
    pub stars: bool,
    pub clouds: Clouds,
    /// `GameSettings.shouldRenderClouds`: the Clouds video setting with a
    /// render distance of at least 4.
    pub should_render_clouds: bool,
    /// Cloud Height (`ofCloudsHeight`, 0 to 1): up to 128 blocks higher.
    pub clouds_height: f32,
}

impl Default for SkyOptions {
    fn default() -> Self {
        SkyOptions {
            sky: true,
            sun_moon: true,
            stars: true,
            clouds: Clouds::Fast,
            should_render_clouds: true,
            clouds_height: 0.0,
        }
    }
}

impl SkyOptions {
    /// `EntityRenderer.renderWorld` calls `renderSky` only with one of the
    /// sky, the sun and moon or the stars on.
    pub fn any(&self) -> bool {
        self.sky || self.sun_moon || self.stars
    }
}

/// `provider.isSurfaceWorld()`: the overworld (a single-player game is
/// always in it).
pub fn is_surface_world(game: &Game) -> bool {
    !game.is_hell() && !game.is_the_end()
}

/// `RenderGlobal.renderStars`: 1500 random points in a cube, the ones
/// inside the unit ball (and not too near its centre) becoming small
/// squares 100 away, each turned by a random angle about its direction.
pub fn stars() -> &'static [[Vec3; 4]] {
    static STARS: OnceLock<Vec<[Vec3; 4]>> = OnceLock::new();
    STARS.get_or_init(|| {
        let mut rand = JavaRandom::new(10842);
        let mut out: Vec<[Vec3; 4]> = Vec::new();
        for _ in 0..1500 {
            let mut x = (rand.next_float() * 2.0 - 1.0) as f64;
            let mut y = (rand.next_float() * 2.0 - 1.0) as f64;
            let mut z = (rand.next_float() * 2.0 - 1.0) as f64;
            let size = (0.15f32 + rand.next_float() * 0.1) as f64;
            let d = x * x + y * y + z * z;
            if d < 1.0 && d > 0.01 {
                let k = 1.0 / d.sqrt();
                x *= k;
                y *= k;
                z *= k;
                let (cx, cy, cz) = (x * 100.0, y * 100.0, z * 100.0);
                let a = x.atan2(z);
                let (sin_a, cos_a) = (a.sin(), a.cos());
                let b = (x * x + z * z).sqrt().atan2(y);
                let (sin_b, cos_b) = (b.sin(), b.cos());
                let c = rand.next_double() * std::f64::consts::PI * 2.0;
                let (sin_c, cos_c) = (c.sin(), c.cos());
                out.push(std::array::from_fn(|j| {
                    let j = j as i32;
                    let p = ((j & 2) - 1) as f64 * size;
                    let q = (((j + 1) & 2) - 1) as f64 * size;
                    let r = p * cos_c - q * sin_c;
                    let s = q * cos_c + p * sin_c;
                    let vy = r * sin_b;
                    let t = -r * cos_b;
                    let vx = t * sin_a - s * cos_a;
                    let vz = s * sin_a + t * cos_a;
                    Vec3::new((cx + vx) as f32, (cy + vy) as f32, (cz + vz) as f32)
                }));
            }
        }
        out
    })
}

/// What `RenderGlobal.renderSky` draws besides the sky planes: the End's
/// sky box, or the overworld's sunrise glow, custom sky, sun, moon and
/// stars. `t` holds the camera; nothing here is fogged, lit or writes
/// depth.
pub fn render_sky(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    partial: f32,
    o: &SkyOptions,
    custom_sky: &mut CustomSky,
) {
    if !o.any() {
        return;
    }
    t.set_fog(None);
    t.disable_lighting();
    t.set_brightness([1.0; 3]);
    let base = TessState {
        depth_write: false,
        alpha_test: AlphaTest::Off,
        ..TessState::default()
    };
    if game.is_the_end() {
        if o.sky {
            render_end_sky(t, rc, base);
        }
    } else if is_surface_world(game) {
        render_celestial(t, rc, game, partial, o, base, custom_sky);
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.state = TessState::default();
}

/// The End: six faces of a box 100 out, `end_sky.png` tiled 16 times on
/// each in a dark grey.
fn render_end_sky(t: &mut Tess, rc: &mut RenderCtx, base: TessState) {
    t.state = TessState {
        blend: TessBlend::Alpha,
        ..base
    };
    t.bind(rc.texture(END_SKY).0);
    // setColorOpaque_I(0x282828)
    let grey = 0x28 as f32 / 255.0;
    t.set_color(grey, grey, grey, 1.0);
    for face in 0..6 {
        t.push();
        match face {
            1 => t.rotate(90.0, 1.0, 0.0, 0.0),
            2 => t.rotate(-90.0, 1.0, 0.0, 0.0),
            3 => t.rotate(180.0, 1.0, 0.0, 0.0),
            4 => t.rotate(90.0, 0.0, 0.0, 1.0),
            5 => t.rotate(-90.0, 0.0, 0.0, 1.0),
            _ => {}
        }
        t.quad(
            [
                Vec3::new(-100.0, -100.0, -100.0),
                Vec3::new(-100.0, -100.0, 100.0),
                Vec3::new(100.0, -100.0, 100.0),
                Vec3::new(100.0, -100.0, -100.0),
            ],
            [[0.0, 0.0], [0.0, 16.0], [16.0, 16.0], [16.0, 0.0]],
        );
        t.pop();
    }
}

/// The overworld's sky between its planes.
fn render_celestial(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    partial: f32,
    o: &SkyOptions,
    base: TessState,
    custom_sky: &mut CustomSky,
) {
    let angle = celestial::celestial_angle(game.sky_time(), partial);
    // calcSunriseSunsetColors: a fan of 16 triangles, opaque in the middle
    // and clear at the rim, on the side the sun is on.
    if let Some(c) = celestial::sunrise_colors(angle).filter(|_| o.sun_moon) {
        t.state = TessState {
            blend: TessBlend::Alpha,
            ..base
        };
        t.bind(TextureId::WHITE);
        t.set_color(1.0, 1.0, 1.0, 1.0);
        t.push();
        t.rotate(90.0, 1.0, 0.0, 0.0);
        let side = if MathHelper::sin(angle * PI * 2.0) < 0.0 {
            180.0
        } else {
            0.0
        };
        t.rotate(side, 0.0, 0.0, 1.0);
        t.rotate(90.0, 0.0, 0.0, 1.0);
        let centre = Vec3::new(0.0, 100.0, 0.0);
        let rim = |i: i32| {
            let a = i as f32 * PI * 2.0 / 16.0;
            let (s, k) = (MathHelper::sin(a), MathHelper::cos(a));
            Vec3::new(s * 120.0, k * 120.0, -k * 40.0 * c[3])
        };
        let clear = [c[0], c[1], c[2], 0.0];
        for i in 0..16 {
            let (a, b) = (rim(i), rim(i + 1));
            // GL_TRIANGLE_FAN: each triangle as a quad with a repeated
            // corner.
            t.quad_colored([centre, a, b, b], [[0.0; 2]; 4], [c, clear, clear, clear]);
        }
        t.pop();
    }

    // The sun, the moon and the stars add their light, fading with the
    // rain.
    let sun_state = TessState {
        blend: TessBlend::Additive,
        ..base
    };
    t.state = sun_state;
    let clear_sky = 1.0 - game.weather.rain();
    t.set_color(1.0, 1.0, 1.0, clear_sky);
    t.push();
    t.rotate(-90.0, 0.0, 1.0, 0.0);
    // CustomSky.renderSky (the overworld is dimension 0), each layer under
    // its own blend; Blender.clearBlend puts back the sun's.
    custom_sky.render(t, rc, game, partial, 0, base);
    t.state = sun_state;
    t.set_color(1.0, 1.0, 1.0, clear_sky);
    t.rotate(angle * 360.0, 1.0, 0.0, 0.0);
    if o.sun_moon {
        t.bind(rc.texture(SUN).0);
        let s = 30.0;
        t.quad(
            [
                Vec3::new(-s, 100.0, -s),
                Vec3::new(s, 100.0, -s),
                Vec3::new(s, 100.0, s),
                Vec3::new(-s, 100.0, s),
            ],
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        );
        t.bind(rc.texture(MOON_PHASES).0);
        let phase = celestial::moon_phase(game.sky_time());
        let (col, row) = (phase % 4, phase / 4 % 2);
        let (u0, v0) = (col as f32 / 4.0, row as f32 / 2.0);
        let (u1, v1) = ((col + 1) as f32 / 4.0, (row + 1) as f32 / 2.0);
        let s = 20.0;
        t.quad(
            [
                Vec3::new(-s, -100.0, s),
                Vec3::new(s, -100.0, s),
                Vec3::new(s, -100.0, -s),
                Vec3::new(-s, -100.0, -s),
            ],
            [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
        );
    }
    // No stars in a world with custom sky layers.
    let star = celestial::star_brightness(angle) * clear_sky;
    if star > 0.0 && o.stars && !custom_sky.has_layers(0) {
        t.bind(TextureId::WHITE);
        t.set_color(star, star, star, star);
        for q in stars() {
            t.quad(*q, [[0.0; 2]; 4]);
        }
    }
    t.pop();
}

/// `EntityRenderer.renderCloudsCheck` → `RenderGlobal.renderClouds`: the
/// clouds in the terrain's fog, flat (Fast) or as boxes (Fancy). `t` holds
/// the camera.
pub fn render_clouds(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    partial: f32,
    o: &SkyOptions,
    fog: Option<Fog>,
) {
    if !o.should_render_clouds || o.clouds == Clouds::Off || !is_surface_world(game) {
        return;
    }
    // getCloudColour reads the rain and the thunder.
    let weather = Weather {
        rain: game.weather.rain(),
        thunder: game.weather.thunder(),
        lightning: 0.0,
    };
    t.set_fog(fog);
    t.disable_lighting();
    t.set_brightness([1.0; 3]);
    t.bind(rc.texture(CLOUDS).0);
    let state = TessState {
        blend: TessBlend::Alpha,
        cull: false,
        ..TessState::default()
    };
    let angle = celestial::celestial_angle(game.sky_time(), partial);
    let colour = celestial::cloud_colour(angle, weather);
    if o.clouds == Clouds::Fancy {
        render_clouds_fancy(t, game, partial, o, colour, state);
    } else {
        render_clouds_fast(t, game, partial, o, colour, state);
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.state = TessState::default();
}

/// The view entity's position at `partial` (`prevPos` to `pos`) and the
/// clouds' drift: they move 0.03 a tick along x.
fn cloud_origin(game: &Game, partial: f32) -> (f64, f32, f64, f64) {
    let e = &game.entity.e;
    let pd = partial as f64;
    let x = e.prev_pos_x + (e.pos_x - e.prev_pos_x) * pd;
    let y = (e.prev_pos_y + (e.pos_y - e.prev_pos_y) * pd) as f32;
    let z = e.prev_pos_z + (e.pos_z - e.prev_pos_z) * pd;
    let ticks = (game.cloud_tick_counter as f32 + partial) as f64;
    (x, y, z, ticks * 0.029_999_999_329_447_746)
}

/// `v` less whole multiples of 2048, keeping texture coordinates small.
fn wrap_2048(v: f64) -> f64 {
    v - (MathHelper::floor_double(v / 2048.0) * 2048) as f64
}

/// Fast clouds: one plane of 32-block squares 256 out, `clouds.png`
/// stretched over 2048 blocks. (OptiFine compiles the squares into a list
/// every 20 ticks and moves it by where the eye has gone since, which comes
/// to the same as working them out for the frame.)
fn render_clouds_fast(
    t: &mut Tess,
    game: &Game,
    partial: f32,
    o: &SkyOptions,
    [r, g, b]: [f32; 3],
    state: TessState,
) {
    let (x, eye_y, z, drift) = cloud_origin(game, partial);
    let scale = 4.882_812_5e-4_f32;
    let u = (wrap_2048(x + drift) * scale as f64) as f32;
    let v = (wrap_2048(z) * scale as f64) as f32;
    let h = CLOUD_HEIGHT - eye_y + 0.33 + o.clouds_height * 128.0;
    t.state = state;
    t.set_color(r, g, b, 0.8);
    let cell = 32;
    let extent = cell * (256 / cell);
    for i in (-extent..extent).step_by(cell as usize) {
        for j in (-extent..extent).step_by(cell as usize) {
            let (x0, x1) = (i as f32, (i + cell) as f32);
            let (z0, z1) = (j as f32, (j + cell) as f32);
            t.quad(
                [
                    Vec3::new(x0, h, z1),
                    Vec3::new(x1, h, z1),
                    Vec3::new(x1, h, z0),
                    Vec3::new(x0, h, z0),
                ],
                [
                    [x0 * scale + u, z1 * scale + v],
                    [x1 * scale + u, z1 * scale + v],
                    [x1 * scale + u, z0 * scale + v],
                    [x0 * scale + u, z0 * scale + v],
                ],
            );
        }
    }
}

/// Fancy clouds: each texel of `clouds.png` a 12×4×12 box. The bottom is
/// drawn while the eye is not far above it and the top while it is not
/// far below; sides face the eye's way. A first pass writes only depth,
/// so the second shows the nearest faces alone.
fn render_clouds_fancy(
    t: &mut Tess,
    game: &Game,
    partial: f32,
    o: &SkyOptions,
    [r, g, b]: [f32; 3],
    state: TessState,
) {
    const SIZE: f32 = 12.0;
    const THICKNESS: f32 = 4.0;
    const CELL: i32 = 8;
    const RADIUS: i32 = 4;
    const EDGE: f32 = 9.765_625e-4;
    let (x, eye_y, z, drift) = cloud_origin(game, partial);
    let tx = wrap_2048((x + drift) / SIZE as f64);
    let tz = wrap_2048(z / SIZE as f64 + 0.330_000_013_113_021_85);
    let h = CLOUD_HEIGHT - eye_y + 0.33 + o.clouds_height * 128.0;
    let texel = 0.003_906_25_f32;
    let u = MathHelper::floor_double(tx) as f32 * texel;
    let v = MathHelper::floor_double(tz) as f32 * texel;
    let fx = (tx - MathHelper::floor_double(tx) as f64) as f32;
    let fz = (tz - MathHelper::floor_double(tz) as f64) as f32;
    let cell = CELL as f32;
    t.push();
    t.scale(SIZE, 1.0, SIZE);
    for pass in 0..2 {
        // glColorMask(false, …) for the first pass.
        t.state = TessState {
            color_write: pass == 1,
            ..state
        };
        for cx in (-RADIUS + 1)..=RADIUS {
            for cz in (-RADIUS + 1)..=RADIUS {
                let ox = (cx * CELL) as f32;
                let oz = (cz * CELL) as f32;
                let px = ox - fx;
                let pz = oz - fz;
                let uv = |du: f32, dv: f32| [(ox + du) * texel + u, (oz + dv) * texel + v];
                let flat = |t: &mut Tess, y: f32| {
                    t.quad(
                        [
                            Vec3::new(px, y, pz + cell),
                            Vec3::new(px + cell, y, pz + cell),
                            Vec3::new(px + cell, y, pz),
                            Vec3::new(px, y, pz),
                        ],
                        [uv(0.0, cell), uv(cell, cell), uv(cell, 0.0), uv(0.0, 0.0)],
                    );
                };
                if h > -THICKNESS - 1.0 {
                    t.set_color(r * 0.7, g * 0.7, b * 0.7, 0.8);
                    flat(t, h);
                }
                if h <= THICKNESS + 1.0 {
                    t.set_color(r, g, b, 0.8);
                    flat(t, h + THICKNESS - EDGE);
                }
                t.set_color(r * 0.9, g * 0.9, b * 0.9, 0.8);
                let side_x = |t: &mut Tess, k: i32, offset: f32| {
                    let sx = px + k as f32 + offset;
                    let su = k as f32 + 0.5;
                    t.quad(
                        [
                            Vec3::new(sx, h, pz + cell),
                            Vec3::new(sx, h + THICKNESS, pz + cell),
                            Vec3::new(sx, h + THICKNESS, pz),
                            Vec3::new(sx, h, pz),
                        ],
                        [uv(su, cell), uv(su, cell), uv(su, 0.0), uv(su, 0.0)],
                    );
                };
                if cx > -1 {
                    for k in 0..CELL {
                        side_x(t, k, 0.0);
                    }
                }
                if cx <= 1 {
                    for k in 0..CELL {
                        side_x(t, k, 1.0 - EDGE);
                    }
                }
                t.set_color(r * 0.8, g * 0.8, b * 0.8, 0.8);
                let side_z = |t: &mut Tess, k: i32, offset: f32| {
                    let sz = pz + k as f32 + offset;
                    let sv = k as f32 + 0.5;
                    t.quad(
                        [
                            Vec3::new(px, h + THICKNESS, sz),
                            Vec3::new(px + cell, h + THICKNESS, sz),
                            Vec3::new(px + cell, h, sz),
                            Vec3::new(px, h, sz),
                        ],
                        [uv(0.0, sv), uv(cell, sv), uv(cell, sv), uv(0.0, sv)],
                    );
                };
                if cz > -1 {
                    for k in 0..CELL {
                        side_z(t, k, 0.0);
                    }
                }
                if cz <= 1 {
                    for k in 0..CELL {
                        side_z(t, k, 1.0 - EDGE);
                    }
                }
            }
        }
    }
    t.pop();
}

/// Whether the clouds go before the terrain (the eye below 128) or after
/// everything but the hand (at or above their height, OptiFine's Cloud
/// Height included): `EntityRenderer.renderWorld`'s two calls. Between the
/// two there are none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudPass {
    BeforeTerrain,
    AfterWorld,
    None,
}

/// Which of `renderWorld`'s cloud calls runs for an eye at `pos_y`
/// (`renderViewEntity.posY`).
pub fn cloud_pass(pos_y: f64, clouds_height: f32) -> CloudPass {
    if pos_y < 128.0 {
        CloudPass::BeforeTerrain
    } else if pos_y >= 128.0 + (clouds_height * 128.0) as f64 {
        CloudPass::AfterWorld
    } else {
        CloudPass::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_field_matches_render_stars() {
        let s = stars();
        // The points that land inside the ball out of 1500 in the cube.
        assert!(s.len() > 700 && s.len() < 900, "{}", s.len());
        for q in s {
            let centre = (q[0] + q[2]) * 0.5;
            assert!((centre.length() - 100.0).abs() < 1e-2);
            // Squares of side 0.3 to 0.5 (diagonal × √2).
            let side = q[0].distance(q[1]);
            assert!((0.29..0.51).contains(&side), "{side}");
            // Facing the eye: the corners lie in the plane square to the
            // direction.
            let n = centre.normalize();
            for c in q {
                assert!((*c - centre).dot(n).abs() < 1e-3);
            }
        }
        // The same field every time (Random(10842)).
        assert_eq!(s.as_ptr(), stars().as_ptr());
    }

    #[test]
    fn clouds_option_follows_optifine() {
        assert_eq!(Clouds::from_option(0, true), Clouds::Fancy);
        assert_eq!(Clouds::from_option(0, false), Clouds::Fast);
        assert_eq!(Clouds::from_option(1, true), Clouds::Fast);
        assert_eq!(Clouds::from_option(2, false), Clouds::Fancy);
        assert_eq!(Clouds::from_option(3, true), Clouds::Off);
    }

    #[test]
    fn clouds_drawn_below_or_above_but_not_between() {
        assert_eq!(cloud_pass(70.0, 0.0), CloudPass::BeforeTerrain);
        assert_eq!(cloud_pass(128.0, 0.0), CloudPass::AfterWorld);
        // Raised by Cloud Height: no clouds between 128 and their height.
        assert_eq!(cloud_pass(150.0, 0.5), CloudPass::None);
        assert_eq!(cloud_pass(192.0, 0.5), CloudPass::AfterWorld);
    }
}
