//! The round shadow below an entity: the shadow half of
//! `Render.doRenderShadowAndFire`, with `renderShadow` and
//! `func_147907_a`.
//!
//! CheatBreaker draws it whatever the graphics setting (its copy of
//! `doRenderShadowAndFire` has the `fancyGraphics` test commented out) and
//! adds the "Entity Shadows" global setting to turn it off.

use super::RenderCtx;
use crate::game::Game;
use crate::world_view::ClientWorld;
use glam::{DVec3, Vec3};
use mc_core::MathHelper;
use mc_render::tess::{TessBlend, TessState};
use mc_render::{Tess, light_brightness};

/// `Render.shadowTextures`; its `.mcmeta` clamps it.
pub const SHADOW_TEXTURE: &str = "minecraft/textures/misc/shadow.png";

/// A renderer's shadow (`Render.shadowSize` and `shadowOpaque`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub size: f32,
    pub opaque: f32,
}

impl Shadow {
    /// `RenderPlayer`: `RendererLivingEntity(model, 0.5F)`. Players are not
    /// `EntityLiving`s, so neither the render size nor childhood scale it.
    pub const PLAYER: Shadow = Shadow {
        size: 0.5,
        opaque: 1.0,
    };
    /// `RenderItem`
    pub const ITEM: Shadow = Shadow {
        size: 0.15,
        opaque: 0.75,
    };
    /// `RenderFallingBlock`
    pub const FALLING_BLOCK: Shadow = Shadow {
        size: 0.5,
        opaque: 1.0,
    };
}

/// The entity a shadow is drawn for.
#[derive(Debug, Clone, Copy)]
pub struct Caster {
    pub shadow: Shadow,
    /// `lastTickPos + (pos − lastTickPos) × partial`
    pub pos: DVec3,
    /// `posX/Y/Z` this tick, which the distance fade measures from.
    pub current: DVec3,
    /// `Entity.getShadowSize()`: how far above `posY` the shadow is cast
    /// from (half the height, 0 for `EntityOtherPlayerMP` and falling
    /// blocks).
    pub height: f32,
    /// `Entity.isInvisible()`
    pub invisible: bool,
}

/// One quad of a shadow, relative to the render origin, drawn in white at
/// `alpha`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowQuad {
    pub corners: [Vec3; 4],
    pub uv: [[f32; 2]; 4],
    pub alpha: f32,
}

/// The light a shadow fades with: `World.getBlockLightValue` and
/// `World.getLightBrightness`.
pub struct ShadowLight<'w> {
    pub world: &'w ClientWorld,
    /// `World.skylightSubtracted`
    pub skylight_subtracted: i32,
    /// The light brightness table's floor: 0.1 in the Nether.
    pub ambient: f32,
}

impl ShadowLight<'_> {
    fn value(&self, x: i32, y: i32, z: i32) -> i32 {
        self.world
            .block_light_value(x, y, z, self.skylight_subtracted)
    }

    fn brightness(&self, x: i32, y: i32, z: i32) -> f32 {
        light_brightness(self.value(x, y, z), self.ambient)
    }
}

/// `doRenderShadowAndFire`'s test and fade: the shadow's alpha
/// (`(1 − distance² / 256) × shadowOpaque`), or `None` when none is drawn.
/// `viewer` is `RenderManager.viewerPosX/Y/Z`.
pub fn shadow_alpha(c: &Caster, viewer: DVec3) -> Option<f32> {
    if c.shadow.size <= 0.0 || c.invisible {
        return None;
    }
    let d = c.current - viewer;
    let dist = d.x * d.x + d.y * d.y + d.z * d.z;
    let alpha = ((1.0 - dist / 256.0) * c.shadow.opaque as f64) as f32;
    (alpha > 0.0).then_some(alpha)
}

/// `Render.renderShadow`: the quads the shadow lays on the tops of the
/// blocks below the entity. `origin` is the render origin
/// (`RenderManager.renderPosX/Y/Z`) and `alpha` the faded opacity.
pub fn shadow_quads(light: &ShadowLight, c: &Caster, origin: DVec3, alpha: f32) -> Vec<ShadowQuad> {
    let size = c.shadow.size;
    let sh = c.height as f64;
    // The x, y, z the renderer is called with.
    let rel = c.pos - origin;
    let (px, py, pz) = (c.pos.x, c.pos.y + sh, c.pos.z);
    let x0 = MathHelper::floor_double(px - size as f64);
    let x1 = MathHelper::floor_double(px + size as f64);
    let y0 = MathHelper::floor_double(py - size as f64);
    let y1 = MathHelper::floor_double(py);
    let z0 = MathHelper::floor_double(pz - size as f64);
    let z1 = MathHelper::floor_double(pz + size as f64);
    // func_147907_a's arguments: the entity's place and the world-to-origin
    // offset, both with getShadowSize() added to y.
    let at = DVec3::new(rel.x, rel.y + sh, rel.z);
    let off = DVec3::new(rel.x - px, rel.y - py + sh, rel.z - pz);
    let mut quads = Vec::new();
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                // Not air, and lit above 3.
                let Some(below) = light.world.def(x, y - 1, z) else {
                    continue;
                };
                if light.value(x, y, z) <= 3 {
                    continue;
                }
                let block = (x, y, z);
                if let Some(q) =
                    shadow_quad(light, below.render_as_normal, at, block, alpha, size, off)
                {
                    quads.push(q);
                }
            }
        }
    }
    quads
}

/// `func_147907_a`: the quad on top of the block below `(x, y, z)`. A
/// block rendered as a normal block is a full cube, so its bounds are
/// 0 to 1.
fn shadow_quad(
    light: &ShadowLight,
    normal_block: bool,
    at: DVec3,
    (x, y, z): (i32, i32, i32),
    alpha: f32,
    size: f32,
    off: DVec3,
) -> Option<ShadowQuad> {
    if !normal_block {
        return None;
    }
    let a =
        (alpha as f64 - (at.y - (y as f64 + off.y)) / 2.0) * 0.5 * light.brightness(x, y, z) as f64;
    if a < 0.0 {
        return None;
    }
    let a = a.min(1.0) as f32;
    let (min, max) = (0.0, 1.0);
    let qx0 = x as f64 + min + off.x;
    let qx1 = x as f64 + max + off.x;
    let qy = y as f64 + min + off.y + 0.015625;
    let qz0 = z as f64 + min + off.z;
    let qz1 = z as f64 + max + off.z;
    let s = size as f64;
    let u0 = ((at.x - qx0) / 2.0 / s + 0.5) as f32;
    let u1 = ((at.x - qx1) / 2.0 / s + 0.5) as f32;
    let v0 = ((at.z - qz0) / 2.0 / s + 0.5) as f32;
    let v1 = ((at.z - qz1) / 2.0 / s + 0.5) as f32;
    let p = |x: f64, z: f64| Vec3::new(x as f32, qy as f32, z as f32);
    Some(ShadowQuad {
        corners: [p(qx0, qz0), p(qx0, qz1), p(qx1, qz1), p(qx1, qz0)],
        uv: [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
        alpha: a,
    })
}

/// `doRenderShadowAndFire` (the shadow), drawn after the entity with the
/// light it was drawn in: blended, without writing depth, unlit.
pub fn render_shadow(t: &mut Tess, rc: &mut RenderCtx, game: &Game, c: &Caster, origin: DVec3) {
    let Some(alpha) = shadow_alpha(c, origin) else {
        return;
    };
    let light = ShadowLight {
        world: &game.world,
        skylight_subtracted: game.env.skylight_subtracted,
        ambient: if game.is_hell() { 0.1 } else { 0.0 },
    };
    let quads = shadow_quads(&light, c, origin, alpha);
    if quads.is_empty() {
        return;
    }
    let state = t.state;
    let lighting = t.lighting();
    t.state = TessState {
        blend: TessBlend::Alpha,
        depth_write: false,
        ..state
    };
    // The quads carry no normal; lit from straight above, the standard
    // item lights add up to full brightness, as unlit.
    t.disable_lighting();
    t.bind(rc.texture(SHADOW_TEXTURE).0);
    for q in &quads {
        t.set_color(1.0, 1.0, 1.0, q.alpha);
        t.quad(q.corners, q.uv);
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.set_lighting(lighting);
    t.state = TessState {
        blend: TessBlend::None,
        depth_write: true,
        ..state
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    /// Stone up to y = 63 in chunk (0, 0), lit by the sky.
    fn floor() -> ClientWorld {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        for x in 0..16 {
            for z in 0..16 {
                c.set_block(x, 63, z, 1, 0, &VanillaBlocks);
            }
        }
        c.generate_skylight_map(&VanillaBlocks);
        w.insert(c);
        w
    }

    fn player_at(x: f64, y: f64, z: f64, height: f32) -> Caster {
        let p = DVec3::new(x, y, z);
        Caster {
            shadow: Shadow::PLAYER,
            pos: p,
            current: p,
            height,
            invisible: false,
        }
    }

    #[test]
    fn shadows_fade_out_sixteen_blocks_away() {
        let c = player_at(8.5, 64.0, 8.5, 0.0);
        let near = shadow_alpha(&c, DVec3::new(8.5, 65.62, 8.5)).unwrap();
        assert!((near - (1.0 - 1.62f32 * 1.62 / 256.0)).abs() < 1e-5);
        assert_eq!(shadow_alpha(&c, DVec3::new(24.5, 64.0, 8.5)), None);
        let item = Caster {
            shadow: Shadow::ITEM,
            ..c
        };
        assert!((shadow_alpha(&item, c.current).unwrap() - 0.75).abs() < 1e-6);
        let invisible = Caster {
            invisible: true,
            ..c
        };
        assert_eq!(shadow_alpha(&invisible, c.current), None);
    }

    #[test]
    fn another_player_casts_a_shadow_on_the_ground_below() {
        let w = floor();
        let light = ShadowLight {
            world: &w,
            skylight_subtracted: 0,
            ambient: 0.0,
        };
        // EntityOtherPlayerMP: posY is the feet, getShadowSize() is 0.
        let c = player_at(8.5, 64.0, 8.5, 0.0);
        let origin = DVec3::new(8.5, 65.62, 6.0);
        let quads = shadow_quads(&light, &c, origin, 1.0);
        // The search reaches floor(8.5 + 0.5) = 9, so the next blocks get
        // quads too; their texture coordinates lie past the clamped,
        // transparent edge of the texture.
        assert_eq!(quads.len(), 4);
        let q = quads[0];
        // On top of the stone, 1/64 up, relative to the origin.
        assert!((q.corners[0].y - (64.015625 - 65.62) as f32).abs() < 1e-5);
        assert_eq!(q.corners[0].x, -0.5);
        assert_eq!(q.corners[2].z, 3.0);
        // Full sky light: (1 − 0 / 2) × 0.5 × 1.
        assert!((q.alpha - 0.5).abs() < 1e-6);
        // The texture spans the shadow's diameter: the block edges are
        // half a radius out from its centre.
        assert_eq!(q.uv[0], [1.0, 1.0]);
        assert_eq!(q.uv[2], [0.0, 0.0]);
    }

    #[test]
    fn a_shadow_across_a_block_edge_splits_and_fades_with_height() {
        let w = floor();
        let light = ShadowLight {
            world: &w,
            skylight_subtracted: 0,
            ambient: 0.0,
        };
        // Standing on a block corner, half a block up.
        let c = player_at(8.0, 64.5, 8.0, 0.0);
        let quads = shadow_quads(&light, &c, DVec3::ZERO, 1.0);
        assert_eq!(quads.len(), 4);
        for q in &quads {
            // (1 − 0.5 / 2) × 0.5
            assert!((q.alpha - 0.375).abs() < 1e-6);
        }
        // A block up, the shadow is half as dark, and gone once the
        // distance fade has taken the alpha below the height's share.
        let up = player_at(8.0, 65.0, 8.0, 0.0);
        let quads = shadow_quads(&light, &up, DVec3::ZERO, 1.0);
        assert_eq!(quads.len(), 4);
        assert!((quads[0].alpha - 0.25).abs() < 1e-6);
        assert!(shadow_quads(&light, &up, DVec3::ZERO, 0.4).is_empty());
        // Further up, the blocks searched are all air.
        let high = player_at(8.0, 66.1, 8.0, 0.0);
        assert!(shadow_quads(&light, &high, DVec3::ZERO, 1.0).is_empty());
    }

    #[test]
    fn the_local_player_casts_from_above_its_eyes() {
        // EntityPlayerSP's posY is its eyes (feet + 1.62) and its shadow is
        // cast from half its height above that, so the blocks searched are
        // the air around its head: no shadow, as in 1.7.10.
        let w = floor();
        let light = ShadowLight {
            world: &w,
            skylight_subtracted: 0,
            ambient: 0.0,
        };
        let c = player_at(8.5, 65.62, 8.5, 0.9);
        assert!(shadow_quads(&light, &c, DVec3::ZERO, 1.0).is_empty());
    }

    #[test]
    fn dark_blocks_and_non_cubes_take_no_shadow() {
        let mut w = floor();
        let light = |w: &ClientWorld| {
            shadow_quads(
                &ShadowLight {
                    world: w,
                    skylight_subtracted: 15,
                    ambient: 0.0,
                },
                &player_at(8.5, 64.0, 8.5, 0.0),
                DVec3::ZERO,
                1.0,
            )
        };
        // Midnight sky light (15 − 15): the light test needs more than 3.
        assert!(light(&w).is_empty());
        // Slabs are not rendered as normal blocks.
        for (x, z) in [(8, 8), (9, 8), (8, 9), (9, 9)] {
            w.set_block(x, 63, z, 44, 0);
        }
        let lit = shadow_quads(
            &ShadowLight {
                world: &w,
                skylight_subtracted: 0,
                ambient: 0.0,
            },
            &player_at(8.5, 64.0, 8.5, 0.0),
            DVec3::ZERO,
            1.0,
        );
        assert!(lit.is_empty());
    }

    #[test]
    fn the_nether_brightness_table_has_a_floor() {
        assert_eq!(light_brightness(15, 0.0), 1.0);
        assert_eq!(light_brightness(0, 0.0), 0.0);
        assert!((light_brightness(0, 0.1) - 0.1).abs() < 1e-6);
        assert!((light_brightness(15, 0.1) - 1.0).abs() < 1e-6);
    }
}
