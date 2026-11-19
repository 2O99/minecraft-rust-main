//! The fire on a burning entity: the fire half of
//! `Render.doRenderShadowAndFire`, with `renderEntityOnFire`.
//!
//! CheatBreaker draws it only while Pack Tweaks' "Fire on Entities" is on,
//! or while the mod is off ([`crate::cb::Cb::fire_on_entities`]).

use super::RenderCtx;
use crate::entity::Entity;
use glam::Vec3;
use mc_render::Tess;
use mc_render::tess::{AlphaTest, TessBlend, TessState};

/// `Blocks.fire.func_149840_c(0)` and `func_149840_c(1)`.
pub const FIRE_ICONS: [&str; 2] = ["fire_layer_0", "fire_layer_1"];

/// `RenderManager.renderEntityStatic`: a burning entity is drawn in the
/// lightmap's brightest corner (`15728880`), shadow and fire too.
pub const BURNING_LIGHT: (u8, u8) = (15, 15);

/// One layer of the fire, in the frame `renderEntityOnFire` draws it in
/// (after its scale, its turn to the camera and its push toward it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireLayer {
    /// The corners in `GL_QUADS` order.
    pub corners: [Vec3; 4],
    /// Which of [`FIRE_ICONS`].
    pub icon: usize,
    /// The icon's U swapped (`var18 / 2 % 2 == 0`).
    pub swap_u: bool,
}

/// The fire's frame and layers.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityFire {
    /// `width × 1.4`, the scale the layers are drawn at.
    pub scale: f32,
    /// The push toward the camera, `−0.3 + (int) (height / scale) × 0.02`.
    pub push: f32,
    pub layers: Vec<FireLayer>,
}

/// The layers `renderEntityOnFire` stacks on an entity `width` wide and
/// `height` tall whose `posY` is `above_min_y` over its bounding box's
/// bottom (the client player's eye height, half an item's height, 0 for
/// most others): one every 0.45 of `height / scale`, each smaller, higher
/// and further back than the last, the two icons taking turns and their
/// U swapped two layers in every four.
pub fn entity_fire(width: f32, height: f32, above_min_y: f32) -> EntityFire {
    let scale = width * 1.4;
    let mut half = 0.5f32;
    let shift = 0.0f32;
    let mut left = height / scale;
    let mut bottom = above_min_y;
    let push = -0.3 + (left as i32) as f32 * 0.02;
    let mut z = 0.0f32;
    let mut layers = Vec::new();
    // A zero width leaves `left` infinite, which Java would loop over
    // forever; nothing the port draws is that thin.
    if !left.is_finite() {
        return EntityFire {
            scale,
            push,
            layers,
        };
    }
    let mut i = 0usize;
    while left > 0.0 {
        let (x0, x1) = (half - shift, -half - shift);
        let (y0, y1) = (0.0 - bottom, 1.4 - bottom);
        layers.push(FireLayer {
            corners: [
                Vec3::new(x0, y0, z),
                Vec3::new(x1, y0, z),
                Vec3::new(x1, y1, z),
                Vec3::new(x0, y1, z),
            ],
            icon: i % 2,
            swap_u: (i / 2).is_multiple_of(2),
        });
        left -= 0.45;
        bottom -= 0.45;
        half *= 0.9;
        z += 0.03;
        i += 1;
    }
    EntityFire {
        scale,
        push,
        layers,
    }
}

/// `Render.renderEntityOnFire` for `e`, drawn at `rel` from the render
/// origin and turned to `view_yaw` (`RenderManager.playerViewY`): unlit,
/// in the light the entity was drawn in, cut out of the blocks atlas'
/// animated fire as the entity's own textures are (no blending, the
/// alpha test, the back faces culled).
pub fn render_entity_on_fire(t: &mut Tess, rc: &RenderCtx, e: &Entity, rel: Vec3, view_yaw: f32) {
    let (Some(icon0), Some(icon1)) = (rc.block_uv(FIRE_ICONS[0]), rc.block_uv(FIRE_ICONS[1]))
    else {
        return;
    };
    let fire = entity_fire(e.width, e.height, (e.pos_y - e.bounding_box.min_y) as f32);
    if fire.layers.is_empty() {
        return;
    }
    let state = t.state;
    let lighting = t.lighting();
    t.disable_lighting();
    t.state = TessState {
        blend: TessBlend::None,
        depth_write: true,
        cull: true,
        alpha_test: AlphaTest::Default,
        ..state
    };
    t.push();
    t.translate(rel.x, rel.y, rel.z);
    t.scale(fire.scale, fire.scale, fire.scale);
    t.rotate(-view_yaw, 0.0, 1.0, 0.0);
    t.translate(0.0, 0.0, fire.push);
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.bind(rc.atlas_texture);
    for layer in &fire.layers {
        let [min_u, min_v, max_u, max_v] = if layer.icon == 0 { icon0 } else { icon1 };
        // var20 and var22: minU and maxU, swapped on the swapping layers.
        let (u20, u22) = if layer.swap_u {
            (max_u, min_u)
        } else {
            (min_u, max_u)
        };
        t.quad(
            layer.corners,
            [[u22, max_v], [u20, max_v], [u20, min_v], [u22, min_v]],
        );
    }
    t.pop();
    t.set_lighting(lighting);
    t.state = state;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player seen by another client: 0.6 wide, 1.8 tall, `posY` at its
    /// feet.
    #[test]
    fn a_player_burns_in_five_layers() {
        let f = entity_fire(0.6, 1.8, 0.0);
        let scale = 0.6f32 * 1.4;
        assert_eq!(f.scale, scale);
        // (int) (1.8 / 0.84) = 2
        assert_eq!(f.push, -0.3 + 2.0 * 0.02);
        // 2.14, 1.69, 1.24, 0.79, 0.34, then below 0.
        assert_eq!(f.layers.len(), 5);
        assert_eq!(
            f.layers.iter().map(|l| l.icon).collect::<Vec<_>>(),
            [0, 1, 0, 1, 0]
        );
        assert_eq!(
            f.layers.iter().map(|l| l.swap_u).collect::<Vec<_>>(),
            [true, true, false, false, true]
        );
        let first = f.layers[0];
        assert_eq!(
            first.corners,
            [
                Vec3::new(0.5, 0.0, 0.0),
                Vec3::new(-0.5, 0.0, 0.0),
                Vec3::new(-0.5, 1.4, 0.0),
                Vec3::new(0.5, 1.4, 0.0),
            ]
        );
        // Each layer 0.9 as wide, 0.45 higher and 0.03 further back.
        let second = f.layers[1];
        assert_eq!(second.corners[0], Vec3::new(0.45, 0.45, 0.03));
        assert_eq!(second.corners[2], Vec3::new(-0.45, 1.4 + 0.45, 0.03));
        let mut half = 0.5f32;
        let mut bottom = 0.0f32;
        let mut z = 0.0f32;
        for l in &f.layers {
            assert_eq!(l.corners[0], Vec3::new(half, 0.0 - bottom, z));
            assert_eq!(l.corners[2], Vec3::new(-half, 1.4 - bottom, z));
            half *= 0.9;
            bottom -= 0.45;
            z += 0.03;
        }
    }

    /// The client player's `posY` is its eye, 1.62 over the box's bottom;
    /// a dropped item's is half its 0.25 height over it.
    #[test]
    fn the_layers_start_below_pos_y_by_its_height_over_the_box() {
        let local = entity_fire(0.6, 1.8, 1.62);
        assert_eq!(local.layers.len(), 5);
        assert_eq!(local.layers[0].corners[0].y, -1.62);
        assert_eq!(local.layers[0].corners[2].y, 1.4 - 1.62);

        let item = entity_fire(0.25, 0.25, 0.125);
        // 0.25 / 0.35 = 0.71: two layers, no extra push.
        assert_eq!(item.layers.len(), 2);
        assert_eq!(item.push, -0.3);
        assert_eq!(item.layers[0].corners[0].y, -0.125);
        assert_eq!(item.layers[1].corners[0].y, -0.125 + 0.45);
    }

    #[test]
    fn an_entity_without_width_draws_no_fire() {
        assert!(entity_fire(0.0, 1.8, 0.0).layers.is_empty());
        assert!(entity_fire(0.0, 0.0, 0.0).layers.is_empty());
    }
}
