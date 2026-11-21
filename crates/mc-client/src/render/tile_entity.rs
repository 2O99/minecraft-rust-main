//! Tile entities drawn on their own, after the entities
//! (`RenderGlobal.renderEntities` → `TileEntityRendererDispatcher`):
//! chests (`TileEntityChestRenderer`) and ender chests
//! (`TileEntityEnderChestRenderer`), with `ModelChest` and
//! `ModelLargeChest`.
//!
//! The chunk renderers list the blocks whose tile entity has a special
//! renderer when they are built (`WorldRenderer.tileEntityRenderers`); the
//! other special renderers (signs, mob spawners, skulls…) are not ported
//! yet, and their blocks are skipped here.

use super::RenderCtx;
use crate::game::Game;
use glam::{DVec3, Vec3};
use mc_render::{ModelChest, Tess, block_by_id};
use std::f32::consts::PI;
use std::sync::OnceLock;

/// `TileEntity.getMaxRenderDistanceSquared`
const MAX_RENDER_DISTANCE_SQ: f64 = 4096.0;

/// `TileEntityChestRenderer.field_147509_j`: the renderer, made when the
/// game starts, draws Christmas presents from 24 to 26 December.
pub fn christmas() -> bool {
    static CHRISTMAS: OnceLock<bool> = OnceLock::new();
    *CHRISTMAS.get_or_init(|| {
        use chrono::Datelike;
        let today = chrono::Local::now();
        today.month() == 12 && (24..=26).contains(&today.day())
    })
}

/// The texture a chest block is drawn with, `large` for a pair: a trapped
/// chest (`func_145980_j() == 1`) keeps its own at Christmas; an ender
/// chest has one.
pub fn chest_texture(block: &str, large: bool) -> &'static str {
    match (block, large) {
        ("ender_chest", _) => "minecraft/textures/entity/chest/ender.png",
        ("trapped_chest", false) => "minecraft/textures/entity/chest/trapped.png",
        ("trapped_chest", true) => "minecraft/textures/entity/chest/trapped_double.png",
        (_, false) if christmas() => "minecraft/textures/entity/chest/christmas.png",
        (_, true) if christmas() => "minecraft/textures/entity/chest/christmas_double.png",
        (_, false) => "minecraft/textures/entity/chest/normal.png",
        (_, true) => "minecraft/textures/entity/chest/normal_double.png",
    }
}

/// `renderTileEntityAt` with the texture bound: the model with its corner
/// at `at`, turned to the block's facing (`meta` 2–5), moved over the
/// other half of a pair when the turn would put it there (`x_pos` /
/// `z_pos`: a chest of its kind on the +X / +Z side), and the lid `lid`
/// open (0 shut, 1 open), eased as `1 − (1 − lid)³`.
pub fn draw_chest(
    t: &mut Tess,
    model: &mut ModelChest,
    at: Vec3,
    meta: u8,
    pair: (bool, bool),
    lid: f32,
) {
    t.push();
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.translate(at.x, at.y + 1.0, at.z + 1.0);
    t.scale(1.0, -1.0, -1.0);
    t.translate(0.5, 0.5, 0.5);
    let angle: i16 = match meta {
        2 => 180,
        4 => 90,
        5 => -90,
        _ => 0,
    };
    if meta == 2 && pair.0 {
        t.translate(1.0, 0.0, 0.0);
    }
    if meta == 5 && pair.1 {
        t.translate(0.0, 0.0, -1.0);
    }
    t.rotate(angle as f32, 0.0, 1.0, 0.0);
    t.translate(-0.5, -0.5, -0.5);
    model.lid.rotate_angle[0] = -(lid_ease(lid) * PI / 2.0);
    model.render_all(t);
    t.pop();
    t.set_color(1.0, 1.0, 1.0, 1.0);
}

/// `1 − (1 − f)³`: the lid swings fast at first and slows as it opens.
fn lid_ease(f: f32) -> f32 {
    let f = 1.0 - f;
    1.0 - f * f * f
}

thread_local! {
    /// The small and the large chest models, built once.
    static CHEST_MODELS: std::cell::RefCell<(ModelChest, ModelChest)> =
        std::cell::RefCell::new((ModelChest::new(), ModelChest::large()));
}

/// The listed tile entities within 64 blocks of the view's position
/// (`getDistanceFrom` from the block's centre) and in the camera's frustum
/// (OptiFine's `isBoundingBoxInFrustum` on their render box), each lit by
/// the light at its block (`getLightBrightnessForSkyBlocks`) and drawn at
/// its corner relative to `origin` (`staticPlayerX/Y/Z`).
pub fn render_tile_entities(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    list: &[(i32, i32, i32)],
    origin: DVec3,
    partial: f32,
    frustum: &mc_render::Frustum,
    max_distance: f32,
) {
    if list.is_empty() {
        return;
    }
    CHEST_MODELS.with_borrow_mut(|(small, large)| {
        render_tile_entities_with(
            t,
            rc,
            game,
            list,
            origin,
            partial,
            frustum,
            max_distance,
            small,
            large,
        )
    });
}

#[allow(clippy::too_many_arguments)]
fn render_tile_entities_with(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    list: &[(i32, i32, i32)],
    origin: DVec3,
    partial: f32,
    frustum: &mc_render::Frustum,
    max_distance: f32,
    small: &mut ModelChest,
    large: &mut ModelChest,
) {
    let lid_at = |x: i32, y: i32, z: i32| {
        game.chest_lids
            .get(&(x, y, z))
            .map_or(0.0, |l| l.angle_at(partial))
    };
    for &(x, y, z) in list {
        let (dx, dy, dz) = (
            x as f64 + 0.5 - origin.x,
            y as f64 + 0.5 - origin.y,
            z as f64 + 0.5 - origin.z,
        );
        if dx * dx + dy * dy + dz * dz >= MAX_RENDER_DISTANCE_SQ {
            continue;
        }
        // The FPS Boost's "Tile Entity Distance".
        if max_distance > 0.0
            && dx * dx + dy * dy + dz * dz > f64::from(max_distance * max_distance)
        {
            continue;
        }
        // The block, and the other half of a pair on the +X or +Z side.
        let (x0, y0, z0) = (x as f64, y as f64, z as f64);
        if !frustum.intersects_box(
            DVec3::new(x0, y0, z0),
            DVec3::new(x0 + 2.0, y0 + 1.0, z0 + 2.0),
        ) {
            continue;
        }
        let id = game.world.block(x, y, z);
        let Some(def) = block_by_id(id) else {
            continue;
        };
        let at = Vec3::new(
            (x as f64 - origin.x) as f32,
            (y as f64 - origin.y) as f32,
            (z as f64 - origin.z) as f32,
        );
        let meta = game.world.metadata(x, y, z);
        match def.class {
            "BlockChest" => {
                // func_145979_i: the chests of its kind beside it. The
                // half on the −X or −Z side draws the pair.
                let beside = |dx: i32, dz: i32| game.world.block(x + dx, y, z + dz) == id;
                if beside(0, -1) || beside(-1, 0) {
                    continue;
                }
                let (x_pos, z_pos) = (beside(1, 0), beside(0, 1));
                let pair = x_pos || z_pos;
                let (texture, _, _) = rc.texture(chest_texture(def.name, pair));
                t.bind(texture);
                t.set_brightness(rc.light(game.world.light_for_render(x, y, z)));
                let model = if pair { &mut *large } else { &mut *small };
                draw_chest(t, model, at, meta, (x_pos, z_pos), lid_at(x, y, z));
            }
            "BlockEnderChest" => {
                let (texture, _, _) = rc.texture(chest_texture(def.name, false));
                t.bind(texture);
                t.set_brightness(rc.light(game.world.light_for_render(x, y, z)));
                draw_chest(t, small, at, meta, (false, false), lid_at(x, y, z));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chest_textures_follow_the_kind_and_the_pair() {
        assert_eq!(
            chest_texture("ender_chest", true),
            "minecraft/textures/entity/chest/ender.png"
        );
        assert_eq!(
            chest_texture("trapped_chest", true),
            "minecraft/textures/entity/chest/trapped_double.png"
        );
        let normal = chest_texture("chest", false);
        assert!(
            normal.ends_with(if christmas() {
                "christmas.png"
            } else {
                "normal.png"
            }),
            "{normal}"
        );
    }

    #[test]
    fn the_lid_eases_open() {
        assert_eq!(lid_ease(0.0), 0.0);
        assert_eq!(lid_ease(1.0), 1.0);
        // A tenth open after one tick is already 27 % of the swing.
        assert!((lid_ease(0.1) - 0.271).abs() < 1e-6);
    }

    /// Where the knob (the second box) ends up for a chest at the origin
    /// facing `meta`.
    fn knob_centre(meta: u8, pair: (bool, bool), large: bool) -> Vec3 {
        let mut t = Tess::new(16, 16);
        let mut m = if large {
            ModelChest::large()
        } else {
            ModelChest::new()
        };
        draw_chest(&mut t, &mut m, Vec3::ZERO, meta, pair, 0.0);
        let knob = &t.vertices[36..72];
        knob.iter()
            .map(|v| Vec3::from_slice(&v.position[..3]))
            .sum::<Vec3>()
            / knob.len() as f32
    }

    // The chest's sides are a sixteenth in from the block's; the knob
    // juts out from the front one to the block's edge.
    const NEAR: f32 = 1.0 / 16.0;
    const FAR: f32 = 15.0 / 16.0;

    #[test]
    fn the_knob_faces_the_way_the_chest_does() {
        // 2 north (−Z), 3 south (+Z), 4 west (−X), 5 east (+X).
        let n = knob_centre(2, (false, false), false);
        assert!(n.z < NEAR && (n.x - 0.5).abs() < 1e-4, "{n}");
        let s = knob_centre(3, (false, false), false);
        assert!(s.z > FAR && (s.x - 0.5).abs() < 1e-4, "{s}");
        let w = knob_centre(4, (false, false), false);
        assert!(w.x < NEAR && (w.z - 0.5).abs() < 1e-4, "{w}");
        let e = knob_centre(5, (false, false), false);
        assert!(e.x > FAR && (e.z - 0.5).abs() < 1e-4, "{e}");
        // Shut, the knob's middle is at the lid's seam, 9/16 up.
        assert!((s.y - 0.5625).abs() < 1e-4, "{s}");
    }

    #[test]
    fn a_pair_is_drawn_over_both_blocks() {
        // Facing north with the other half east (+X): the knob sits
        // between the two blocks.
        let n = knob_centre(2, (true, false), true);
        assert!(n.z < NEAR && (n.x - 1.0).abs() < 1e-4, "{n}");
        // Facing east with the other half south (+Z).
        let e = knob_centre(5, (false, true), true);
        assert!(e.x > FAR && (e.z - 1.0).abs() < 1e-4, "{e}");
        // Facing south with the other half east: no shift needed.
        let s = knob_centre(3, (true, false), true);
        assert!(s.z > FAR && (s.x - 1.0).abs() < 1e-4, "{s}");
        // Facing west with the other half south.
        let w = knob_centre(4, (false, true), true);
        assert!(w.x < NEAR && (w.z - 1.0).abs() < 1e-4, "{w}");
    }
}
