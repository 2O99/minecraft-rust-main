//! `EntityRenderer.renderHand` with `ItemRenderer.renderItemInFirstPerson`
//! and `ItemRenderer.renderOverlays`.

use super::camera::{fov_modifier, hurt_camera_effect, setup_view_bobbing};
use super::items::{Holder, render_item};
use super::player::render_first_person_arm;
use super::{RenderCtx, SceneOpts, blended};
use crate::cb::perspective::BobElement;
use crate::entity::player::EYE_HEIGHT;
use crate::game::Game;
use glam::Vec3;
use mc_core::MathHelper;
use mc_item::tool::{self, UseAction};
use mc_render::Tess;
use mc_render::tess::{AlphaTest, TessState};
use mc_render::textures::block_icon;
use std::f32::consts::PI;

/// `textures/misc/underwater.png`
const UNDERWATER: &str = "minecraft/textures/misc/underwater.png";

/// `WorldProvider.lightBrightnessTable` for the surface: the brightness of
/// a light level.
fn brightness_of(level: i32) -> f32 {
    let f = 1.0 - level as f32 / 15.0;
    (1.0 - f) / (f * 3.0 + 1.0)
}

/// `EntityRenderer.renderHand`: the held item or arm and the view
/// overlays, in their own projection. `far_plane` is `farPlaneDistance`.
pub fn render_hand(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    o: &SceneOpts,
    aspect: f32,
    far_plane: f32,
) {
    let partial = o.partial;
    t.perspective(fov_modifier(game, o, false), aspect, 0.05, far_plane * 2.0);
    t.load_identity();
    t.set_fog(None);
    t.state = TessState::default();

    t.push();
    hurt_camera_effect(t, game, partial, &o.perspective);
    if o.view_bobbing {
        setup_view_bobbing(t, game, partial, &o.perspective, BobElement::Hand);
    }
    if o.third_person == 0 && !o.hide_gui {
        // Drag to Look in first person: the arm lags the camera's turn
        // ten times over (`renderItemInFirstPerson`'s f5).
        let drag = o
            .free_look
            .map_or(0.0, |l| game.entity.e.rotation_yaw - l.yaw);
        render_item_in_first_person(t, rc, game, partial, drag);
    }
    t.pop();

    if o.third_person == 0 {
        render_overlays(t, rc, game, &o.pack_tweaks);
    }
    t.disable_lighting();
    t.set_brightness([1.0; 3]);
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.state = TessState::default();
}

/// `ItemRenderer.renderItemInFirstPerson`
pub fn render_item_in_first_person(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    partial: f32,
    drag: f32,
) {
    let p = &game.entity;
    let e = &p.e;
    let equipped = game.held.prev_equipped_progress
        + (game.held.equipped_progress - game.held.prev_equipped_progress) * partial;
    let pitch = e.prev_rotation_pitch + (e.rotation_pitch - e.prev_rotation_pitch) * partial;
    let yaw = e.prev_rotation_yaw + (e.rotation_yaw - e.prev_rotation_yaw) * partial;
    t.push();
    t.rotate(pitch, 1.0, 0.0, 0.0);
    t.rotate(yaw, 0.0, 1.0, 0.0);
    t.enable_standard_item_lighting();
    t.pop();

    let arm_pitch =
        p.prev_render_arm_pitch + (p.render_arm_pitch - p.prev_render_arm_pitch) * partial;
    let arm_yaw =
        p.prev_render_arm_yaw + (p.render_arm_yaw - p.prev_render_arm_yaw) * partial + drag * 10.0;
    t.rotate((e.rotation_pitch - arm_pitch) * 0.1, 1.0, 0.0, 0.0);
    t.rotate((e.rotation_yaw - arm_yaw) * 0.1, 0.0, 1.0, 0.0);

    let stack = game.held.item.as_ref();
    let saved = t.state;
    // ItemCloth (wool and carpet) is drawn blended.
    if stack.is_some_and(|s| s.item.class == "ItemCloth") {
        t.state = blended(t.state);
    }
    let light = game.world.light_for_render(
        MathHelper::floor_double(e.pos_x),
        MathHelper::floor_double(e.pos_y),
        MathHelper::floor_double(e.pos_z),
    );
    t.set_brightness(rc.light(light));
    t.set_color(1.0, 1.0, 1.0, 1.0);

    let swing = p.swing_progress_at(partial);
    let sq = MathHelper::sqrt_float(swing);
    if let Some(stack) = stack {
        // The filled map's two-handed view needs map data the port does not
        // keep yet; a map is held like any other item.
        t.push();
        let f22 = 0.8f32;
        let using = p.item_in_use_count > 0;
        let action = tool::use_action(stack.item);
        if using {
            if matches!(action, UseAction::Eat | UseAction::Drink) {
                let f14 = p.item_in_use_count as f32 - partial + 1.0;
                let f15 = 1.0 - f14 / tool::max_use_duration(stack.item) as f32;
                let mut f16 = 1.0 - f15;
                f16 = f16 * f16 * f16;
                f16 = f16 * f16 * f16;
                f16 = f16 * f16 * f16;
                let f17 = 1.0 - f16;
                let bounce = if f15 as f64 > 0.2 { 1.0 } else { 0.0 };
                t.translate(
                    0.0,
                    (MathHelper::cos(f14 / 4.0 * PI) * 0.1).abs() * bounce,
                    0.0,
                );
                t.translate(f17 * 0.6, -f17 * 0.5, 0.0);
                t.rotate(f17 * 90.0, 0.0, 1.0, 0.0);
                t.rotate(f17 * 10.0, 1.0, 0.0, 0.0);
                t.rotate(f17 * 30.0, 0.0, 0.0, 1.0);
            }
        } else {
            let f14 = MathHelper::sin(swing * PI);
            let f15 = MathHelper::sin(sq * PI);
            t.translate(-f15 * 0.4, MathHelper::sin(sq * PI * 2.0) * 0.2, -f14 * 0.2);
        }
        t.translate(0.7 * f22, -0.65 * f22 - (1.0 - equipped) * 0.6, -0.9 * f22);
        t.rotate(45.0, 0.0, 1.0, 0.0);
        let f14 = MathHelper::sin(swing * swing * PI);
        let f15 = MathHelper::sin(sq * PI);
        t.rotate(-f14 * 20.0, 0.0, 1.0, 0.0);
        t.rotate(-f15 * 20.0, 0.0, 0.0, 1.0);
        t.rotate(-f15 * 80.0, 1.0, 0.0, 0.0);
        let s = 0.4f32;
        t.scale(s, s, s);
        if using {
            if action == UseAction::Block {
                t.translate(-0.5, 0.2, 0.0);
                t.rotate(30.0, 0.0, 1.0, 0.0);
                t.rotate(-80.0, 1.0, 0.0, 0.0);
                t.rotate(60.0, 0.0, 1.0, 0.0);
            } else if action == UseAction::Bow {
                t.rotate(-18.0, 0.0, 0.0, 1.0);
                t.rotate(-12.0, 0.0, 1.0, 0.0);
                t.rotate(-8.0, 1.0, 0.0, 0.0);
                t.translate(-0.9, 0.2, 0.0);
                let f18 = tool::max_use_duration(stack.item) as f32
                    - (p.item_in_use_count as f32 - partial + 1.0);
                let mut f19 = f18 / 20.0;
                f19 = (f19 * f19 + f19 * 2.0) / 3.0;
                if f19 > 1.0 {
                    f19 = 1.0;
                }
                if f19 > 0.1 {
                    t.translate(
                        0.0,
                        MathHelper::sin((f18 - 0.1) * 1.3) * 0.01 * (f19 - 0.1),
                        0.0,
                    );
                }
                t.translate(0.0, 0.0, f19 * 0.1);
                t.rotate(-335.0, 0.0, 0.0, 1.0);
                t.rotate(-50.0, 0.0, 1.0, 0.0);
                t.translate(0.0, 0.5, 0.0);
                let f20 = 1.0 + f19 * 0.2;
                t.scale(1.0, 1.0, f20);
                t.translate(0.0, -0.5, 0.0);
                t.rotate(50.0, 0.0, 1.0, 0.0);
                t.rotate(335.0, 0.0, 0.0, 1.0);
            }
        }
        // shouldRotateAroundWhenRendering
        if matches!(stack.item.class, "ItemFishingRod" | "ItemCarrotOnAStick") {
            t.rotate(180.0, 0.0, 1.0, 0.0);
        }
        // Every pass, each in its own colour.
        let holder = Holder {
            fishing: game.is_fishing(e.entity_id),
            item_in_use_count: p.item_in_use_slot.map(|_| p.item_in_use_count),
        };
        render_item(t, rc, stack, holder);
        t.pop();
    } else {
        t.push();
        let f22 = 0.8f32;
        let f14 = MathHelper::sin(swing * PI);
        let f15 = MathHelper::sin(sq * PI);
        t.translate(-f15 * 0.3, MathHelper::sin(sq * PI * 2.0) * 0.4, -f14 * 0.4);
        t.translate(0.8 * f22, -0.75 * f22 - (1.0 - equipped) * 0.6, -0.9 * f22);
        t.rotate(45.0, 0.0, 1.0, 0.0);
        let f14 = MathHelper::sin(swing * swing * PI);
        let f15 = MathHelper::sin(sq * PI);
        t.rotate(f15 * 70.0, 0.0, 1.0, 0.0);
        t.rotate(-f14 * 20.0, 0.0, 0.0, 1.0);
        t.translate(-1.0, 3.6, 3.5);
        t.rotate(120.0, 0.0, 0.0, 1.0);
        t.rotate(200.0, 1.0, 0.0, 0.0);
        t.rotate(-135.0, 0.0, 1.0, 0.0);
        t.translate(5.6, 0.0, 0.0);
        // bindTexture(thePlayer.getLocationSkin())
        render_first_person_arm(t, rc, p.textures.skin.as_deref());
        t.pop();
    }
    t.state = saved;
    t.disable_lighting();
}

/// A screen-filling quad at `z = −0.5` in the hand's projection.
fn screen_quad(t: &mut Tess, x0: f32, x1: f32, y0: f32, y1: f32, uv: [[f32; 2]; 4]) {
    let z = -0.5;
    t.quad(
        [
            Vec3::new(x0, y0, z),
            Vec3::new(x1, y0, z),
            Vec3::new(x1, y1, z),
            Vec3::new(x0, y1, z),
        ],
        uv,
    );
}

/// `ItemRenderer.renderOverlays`: fire (as Pack Tweaks sets it), the block
/// the head is in, water.
pub fn render_overlays(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    pt: &crate::cb::pack_tweaks::PackTweaks,
) {
    let p = &game.entity;
    let e = &p.e;
    // The lightmap is off for the overlays.
    t.disable_lighting();
    t.set_brightness([1.0; 3]);
    let base = TessState {
        alpha_test: AlphaTest::Off,
        ..TessState::default()
    };

    let fire = pt.first_person_fire().filter(|_| p.is_burning());
    if let Some((alpha, height)) = fire {
        // renderFireInFirstPerson
        if let Some([u0, v0, u1, v1]) = rc.block_uv("fire_layer_1") {
            t.state = blended(base);
            t.bind(rc.atlas_texture);
            t.set_color(1.0, 1.0, 1.0, alpha);
            for i in 0..2 {
                let sign = (i * 2 - 1) as f32;
                t.push();
                t.translate(-sign * 0.24, height, 0.0);
                t.rotate(sign * 10.0, 0.0, 1.0, 0.0);
                screen_quad(
                    t,
                    -0.5,
                    0.5,
                    -0.5,
                    0.5,
                    [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
                );
                t.pop();
            }
        }
    }

    if p.is_inside_opaque_block(&game.world) {
        let x = MathHelper::floor_double(e.pos_x);
        let y = MathHelper::floor_double(e.pos_y);
        let z = MathHelper::floor_double(e.pos_z);
        let mut block = game.world.def(x, y, z);
        let mut draws = Vec::new();
        if block.is_some_and(|d| d.is_normal_cube()) {
            draws.push(block);
        } else {
            for i in 0..8 {
                let ox = ((i % 2) as f32 - 0.5) * e.width * 0.9;
                let oy = (((i >> 1) % 2) as f32 - 0.5) * e.height * 0.2;
                let oz = (((i >> 2) % 2) as f32 - 0.5) * e.width * 0.9;
                let bx = MathHelper::floor_float(x as f32 + ox);
                let by = MathHelper::floor_float(y as f32 + oy);
                let bz = MathHelper::floor_float(z as f32 + oz);
                let d = game.world.def(bx, by, bz);
                if d.is_some_and(|d| d.is_normal_cube()) {
                    block = d;
                }
            }
        }
        // Vanilla draws again whenever the block is not air: a normal cube
        // at the eyes is drawn twice.
        if block.is_some_and(|d| d.id != 0) {
            draws.push(block);
        }
        t.state = base;
        t.bind(rc.atlas_texture);
        t.set_color(0.1, 0.1, 0.1, 0.5);
        for d in draws.into_iter().flatten() {
            // getBlockTextureFromSide(2)
            let Some([u0, v0, u1, v1]) = block_icon(d, 0, 2).and_then(|n| rc.block_uv(n)) else {
                continue;
            };
            screen_quad(
                t,
                -1.0,
                1.0,
                -1.0,
                1.0,
                [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
            );
        }
    }

    if e.is_inside_of_material(&game.world, "water", EYE_HEIGHT) {
        // renderWarpedTextureOverlay
        let (texture, _, _) = rc.texture(UNDERWATER);
        let b = brightness_of(p.light_level(&game.world, &game.env));
        t.state = blended(base);
        t.bind(texture);
        t.set_color(b, b, b, 0.5);
        let s = 4.0;
        let u = -e.rotation_yaw / 64.0;
        let v = e.rotation_pitch / 64.0;
        screen_quad(
            t,
            -1.0,
            1.0,
            -1.0,
            1.0,
            [[s + u, s + v], [u, s + v], [u, v], [s + u, v]],
        );
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.state = TessState::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_table_matches_the_surface_provider() {
        assert_eq!(brightness_of(15), 1.0);
        assert_eq!(brightness_of(0), 0.0);
        assert!((brightness_of(8) - 0.222_222).abs() < 1e-5);
    }
}
