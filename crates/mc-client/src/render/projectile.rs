//! `RenderSnowball` (snowballs, eggs, ender pearls, splash potions and
//! bottles o' enchanting), `RenderArrow` and `RenderFish`.

use super::RenderCtx;
use crate::entity::projectile::{Arrow, FishHook, Throwable, ThrownKind};
use crate::game::Game;
use glam::{DVec3, Vec3};
use mc_core::MathHelper;
use mc_item::potion::potion_color;
use mc_render::{Tess, TextureId};
use std::f32::consts::PI;

/// `glLineWidth` as the fishing line finds it: `drawSelectionBox` sets 2
/// and nothing in the world puts it back.
const LINE_WIDTH: f32 = 2.0;

/// An item texture (`TextureMap.locationItemsTexture`'s icon) with the
/// frame an animated strip is on.
fn item_icon(rc: &mut RenderCtx, name: &str) -> (TextureId, [f32; 4]) {
    let resource = format!("minecraft/textures/items/{name}.png");
    let (texture, w, h) = rc.texture(&resource);
    (texture, rc.textures.frame_uv(&resource, w, h))
}

/// `RenderSnowball.func_77026_a`: the icon on a quad turned to face the
/// camera, a quarter of it below the entity's position.
fn billboard(t: &mut Tess, texture: TextureId, [u0, v0, u1, v1]: [f32; 4], view: (f32, f32)) {
    t.bind(texture);
    t.rotate(180.0 - view.0, 0.0, 1.0, 0.0);
    t.rotate(-view.1, 1.0, 0.0, 0.0);
    t.set_normal(0.0, 1.0, 0.0);
    let v = Vec3::new;
    t.quad(
        [
            v(-0.5, -0.25, 0.0),
            v(0.5, -0.25, 0.0),
            v(0.5, 0.75, 0.0),
            v(-0.5, 0.75, 0.0),
        ],
        [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
    );
}

/// `RenderSnowball.doRender`: the item, half size, facing the camera; a
/// splash potion's liquid is drawn first in its colour
/// (`PotionHelper.func_77915_a`). `view` is `RenderManager.playerViewY/X`.
pub fn render_thrown(
    t: &mut Tess,
    rc: &mut RenderCtx,
    thrown: &Throwable,
    pos: Vec3,
    view: (f32, f32),
) {
    t.push();
    t.translate(pos.x, pos.y, pos.z);
    // GL_RESCALE_NORMAL under a uniform scale: the normal stays a unit one.
    t.scale(0.5, 0.5, 0.5);
    if let ThrownKind::Potion(damage) = thrown.kind {
        let c = potion_color(damage);
        let channel = |shift: u32| ((c >> shift) & 255) as f32 / 255.0;
        t.set_color(channel(16), channel(8), channel(0), 1.0);
        t.push();
        let (texture, uv) = item_icon(rc, "potion_overlay");
        billboard(t, texture, uv, view);
        t.pop();
        t.set_color(1.0, 1.0, 1.0, 1.0);
    }
    let (texture, uv) = item_icon(rc, thrown.kind.icon());
    billboard(t, texture, uv, view);
    t.pop();
}

/// `RenderArrow.doRender`: two crossed fins and the nock, turned along the
/// arrow's heading and quivering while `arrowShake` lasts. The normals are
/// given 0.05625 long under `GL_RESCALE_NORMAL`, which leaves them that
/// short: vanilla's arrows are lit mostly by the ambient light.
pub fn render_arrow(t: &mut Tess, rc: &mut RenderCtx, arrow: &Arrow, pos: Vec3, partial: f32) {
    let e = &arrow.e;
    let (texture, _, _) = rc.texture("minecraft/textures/entity/arrow.png");
    t.bind(texture);
    t.push();
    t.translate(pos.x, pos.y, pos.z);
    let yaw = e.prev_rotation_yaw + (e.rotation_yaw - e.prev_rotation_yaw) * partial;
    let pitch = e.prev_rotation_pitch + (e.rotation_pitch - e.prev_rotation_pitch) * partial;
    t.rotate(yaw - 90.0, 0.0, 1.0, 0.0);
    t.rotate(pitch, 0.0, 0.0, 1.0);
    let s = 0.05625f32;
    let rescale = t.rescale_normal;
    t.rescale_normal = true;
    let shake = arrow.shake as f32 - partial;
    if shake > 0.0 {
        t.rotate(-MathHelper::sin(shake * 3.0) * shake, 0.0, 0.0, 1.0);
    }
    t.rotate(45.0, 1.0, 0.0, 0.0);
    t.scale(s, s, s);
    t.translate(-4.0, 0.0, 0.0);
    let v = Vec3::new;
    // The nock: the head-on square at the back, both ways round.
    let nock = [
        [0.0, 5.0 / 32.0],
        [0.15625, 5.0 / 32.0],
        [0.15625, 10.0 / 32.0],
        [0.0, 10.0 / 32.0],
    ];
    t.set_normal(s, 0.0, 0.0);
    t.quad(
        [
            v(-7.0, -2.0, -2.0),
            v(-7.0, -2.0, 2.0),
            v(-7.0, 2.0, 2.0),
            v(-7.0, 2.0, -2.0),
        ],
        nock,
    );
    t.set_normal(-s, 0.0, 0.0);
    t.quad(
        [
            v(-7.0, 2.0, -2.0),
            v(-7.0, 2.0, 2.0),
            v(-7.0, -2.0, 2.0),
            v(-7.0, -2.0, -2.0),
        ],
        nock,
    );
    // The shaft and fletching, four times round the arrow.
    for _ in 0..4 {
        t.rotate(90.0, 1.0, 0.0, 0.0);
        t.set_normal(0.0, 0.0, s);
        t.quad(
            [
                v(-8.0, -2.0, 0.0),
                v(8.0, -2.0, 0.0),
                v(8.0, 2.0, 0.0),
                v(-8.0, 2.0, 0.0),
            ],
            [[0.0, 0.0], [0.5, 0.0], [0.5, 5.0 / 32.0], [0.0, 5.0 / 32.0]],
        );
    }
    t.rescale_normal = rescale;
    t.pop();
}

/// CheatBreaker's `RenderArrow.cancelRendering`, checked first by
/// `doRender`: "Hide Moving Arrows" hides an arrow in flight and "Hide
/// Grounded Arrows" one stuck in a block. Java counts an arrow as moving
/// only when its motion is positive on some axis.
pub fn cancel_rendering(arrow: &Arrow, hide_moving: bool, hide_grounded: bool) -> bool {
    let grounded = arrow.in_ground;
    let e = &arrow.e;
    let moving = e.motion_x > 0.0 || e.motion_y > 0.0 || e.motion_z > 0.0;
    (hide_moving && moving && !grounded) || (hide_grounded && grounded)
}

/// The player a fishing line runs to, as `RenderFish` reads it.
struct Angler {
    /// `prevPos + (pos − prevPos) × partial`
    pos: DVec3,
    /// The interpolated pitch and yaw, and `renderYawOffset`.
    pitch: f32,
    yaw: f32,
    body_yaw: f32,
    swing: f32,
    /// `== Minecraft.thePlayer`
    local: bool,
}

impl Angler {
    fn find(game: &Game, id: i32, partial: f32) -> Option<Self> {
        let lerp = |a: f64, b: f64| a + (b - a) * partial as f64;
        let lerp_f = |a: f32, b: f32| a + (b - a) * partial;
        if id == game.entity.e.entity_id {
            let p = &game.entity;
            let e = &p.e;
            return Some(Angler {
                pos: DVec3::new(
                    lerp(e.prev_pos_x, e.pos_x),
                    lerp(e.prev_pos_y, e.pos_y),
                    lerp(e.prev_pos_z, e.pos_z),
                ),
                pitch: lerp_f(e.prev_rotation_pitch, e.rotation_pitch),
                yaw: lerp_f(e.prev_rotation_yaw, e.rotation_yaw),
                body_yaw: lerp_f(p.prev_render_yaw_offset, p.render_yaw_offset),
                swing: p.swing_progress_at(partial),
                local: true,
            });
        }
        let p = game.players.iter().find(|p| p.e.entity_id == id)?;
        let e = &p.e;
        Some(Angler {
            pos: DVec3::new(
                lerp(e.prev_pos_x, e.pos_x),
                lerp(e.prev_pos_y, e.pos_y),
                lerp(e.prev_pos_z, e.pos_z),
            ),
            pitch: lerp_f(e.prev_rotation_pitch, e.rotation_pitch),
            yaw: lerp_f(e.prev_rotation_yaw, e.rotation_yaw),
            body_yaw: lerp_f(p.prev_render_yaw_offset, p.render_yaw_offset),
            swing: p.swing_progress_at(partial),
            local: false,
        })
    }

    /// Where the line leaves the rod: in first person a point beside the
    /// view that follows the swing, otherwise beside the body
    /// (`getEyeHeight`: 0 for the client player, whose `posY` is its eyes,
    /// 1.82 for `EntityOtherPlayerMP`).
    fn rod_tip(&self, third_person: u8) -> DVec3 {
        if third_person > 0 || !self.local {
            let a = self.body_yaw * PI / 180.0;
            let (sin, cos) = (MathHelper::sin(a) as f64, MathHelper::cos(a) as f64);
            let eye = if self.local { 0.0 } else { 1.82f32 as f64 };
            DVec3::new(
                self.pos.x - cos * 0.35 - sin * 0.85,
                self.pos.y + eye - 0.45,
                self.pos.z - sin * 0.35 + cos * 0.85,
            )
        } else {
            let k = MathHelper::sin(MathHelper::sqrt_float(self.swing) * PI);
            let v = mc_core::Vec3::new(-0.5, 0.03, 0.8)
                .rotate_around_x(-self.pitch * PI / 180.0)
                .rotate_around_y(-self.yaw * PI / 180.0)
                .rotate_around_y(k * 0.5)
                .rotate_around_x(-k * 0.7);
            self.pos + DVec3::new(v.x, v.y, v.z)
        }
    }
}

/// `RenderFish.doRender`: the bobber from the particle sheet facing the
/// camera, and a black line sagging from the rod to it. `pos` is the
/// hook's render position relative to `origin`.
#[allow(clippy::too_many_arguments)]
pub fn render_fish_hook(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    hook: &FishHook,
    pos: Vec3,
    partial: f32,
    view: (f32, f32),
    third_person: u8,
) {
    t.push();
    t.translate(pos.x, pos.y, pos.z);
    t.scale(0.5, 0.5, 0.5);
    let (texture, _, _) = rc.texture("minecraft/textures/particle/particles.png");
    t.bind(texture);
    t.rotate(180.0 - view.0, 0.0, 1.0, 0.0);
    t.rotate(-view.1, 1.0, 0.0, 0.0);
    t.set_normal(0.0, 1.0, 0.0);
    // Cell (1, 2) of the 16 × 16 sheet.
    let (u0, u1) = (8.0 / 128.0, 16.0 / 128.0);
    let (v0, v1) = (16.0 / 128.0, 24.0 / 128.0);
    let v = Vec3::new;
    t.quad(
        [
            v(-0.5, -0.5, 0.0),
            v(0.5, -0.5, 0.0),
            v(0.5, 0.5, 0.0),
            v(-0.5, 0.5, 0.0),
        ],
        [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
    );
    t.pop();

    let Some(angler) = Angler::find(game, hook.angler, partial) else {
        return;
    };
    let tip = angler.rod_tip(third_person);
    let e = &hook.e;
    let lerp = |a: f64, b: f64| a + (b - a) * partial as f64;
    let end = DVec3::new(
        lerp(e.prev_pos_x, e.pos_x),
        lerp(e.prev_pos_y, e.pos_y) + 0.25,
        lerp(e.prev_pos_z, e.pos_z),
    );
    let d = (tip - end).as_vec3();
    // GL_LINE_STRIP of 16 segments, untextured and unlit, in black.
    let lighting = t.lighting();
    t.disable_lighting();
    t.bind(TextureId::WHITE);
    t.set_color(0.0, 0.0, 0.0, 1.0);
    let point = |i: i32| {
        let f = i as f32 / 16.0;
        let sag = (f * f + f) * 0.5;
        Vec3::new(pos.x + d.x * f, pos.y + d.y * sag + 0.25, pos.z + d.z * f)
    };
    for i in 0..16 {
        t.line(point(i), point(i + 1), LINE_WIDTH);
    }
    t.set_lighting(lighting);
    t.set_color(1.0, 1.0, 1.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cheatbreaker_hides_moving_and_grounded_arrows() {
        let mut flying = Arrow::new(0.0, 64.0, 0.0);
        flying.e.motion_x = 0.5;
        flying.e.motion_y = -0.2;
        assert!(!cancel_rendering(&flying, false, false));
        assert!(cancel_rendering(&flying, true, false));
        assert!(!cancel_rendering(&flying, false, true));
        // Java only counts positive motion as moving.
        let mut falling = Arrow::new(0.0, 64.0, 0.0);
        falling.e.motion_x = -0.5;
        falling.e.motion_y = -0.2;
        falling.e.motion_z = -0.1;
        assert!(!cancel_rendering(&falling, true, false));
        let mut stuck = Arrow::new(0.0, 64.0, 0.0);
        stuck.in_ground = true;
        stuck.e.motion_y = 0.1;
        assert!(!cancel_rendering(&stuck, true, false));
        assert!(cancel_rendering(&stuck, false, true));
    }
}
