//! The camera: `EntityRenderer.setupCameraTransform`, `orientCamera`,
//! `setupViewBobbing`, `hurtCameraEffect` and `getFOVModifier`.

use super::SceneOpts;
use crate::cb::perspective::{BobElement, Look, PerspectiveMod};
use crate::entity::player::EYE_HEIGHT;
use crate::game::Game;
use glam::DVec3;
use mc_core::{MathHelper, Vec3};
use mc_item::potion;
use mc_render::{Tess, View};
use mc_world::block::shape;
use std::f32::consts::PI;

/// `EntityRenderer.thirdPersonDistance`
const THIRD_PERSON_DISTANCE: f64 = 4.0;

/// The camera of a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraSetup {
    pub view: View,
    /// The vertical field of view used for the world, degrees.
    pub fov: f32,
    /// The far clipping distance (`farPlaneDistance × 2`, at least 128).
    pub clip_distance: f32,
    /// `RenderManager.playerViewY`: the yaw billboards face.
    pub view_yaw: f32,
    /// `RenderManager.playerViewX`
    pub view_pitch: f32,
    /// The world Y of the view entity's eyes.
    pub eye_y: f64,
}

/// `EntityRenderer.getFOVModifier(partialTicks, useFovSetting)`
pub fn fov_modifier(game: &Game, o: &SceneOpts, use_setting: bool) -> f32 {
    let mut fov = 70.0f32;
    if use_setting {
        fov = o.fov;
        if o.dynamic_fov {
            fov *= game.fov_modifier_hand_prev
                + (game.fov_modifier_hand - game.fov_modifier_hand_prev) * o.partial;
        }
    }
    // OptiFine's zoom: a quarter of the view, the hand's too.
    if o.zoom {
        fov /= 4.0;
    }
    if game.player.health <= 0.0 {
        let t = game.entity.death_time as f32 + o.partial;
        fov /= (1.0 - 500.0 / (t + 500.0)) * 2.0 + 1.0;
    }
    // ActiveRenderInfo.getBlockAtEntityViewpoint
    if game
        .entity
        .e
        .is_inside_of_material(&game.world, "water", EYE_HEIGHT)
    {
        fov = fov * 60.0 / 70.0;
    }
    fov
}

/// `hurtCameraEffect`: the view rolls when the player is hurt and tips over
/// when it dies; CheatBreaker's Perspective mod sets how far it rolls, or
/// turns both off.
pub fn hurt_camera_effect(t: &mut Tess, game: &Game, partial: f32, pm: &PerspectiveMod) {
    let Some(intensity) = pm.hurt_camera() else {
        return;
    };
    let p = &game.entity;
    // In 1.7.10 the hurt reaches the client player through a packet that
    // runTick handles before the entity update, so the first frame drawn
    // already shows hurtTime 9: the screen tips over at once and eases
    // back. Here a hurt set in the middle of a tick (singleplayer's own
    // damage, or HitFix's packets between ticks) would show hurtTime 10
    // and the roll climbing from nothing first, as 1.8.9 looks; it is shown
    // from where 1.7.10 starts instead. (Singleplayer's own damage starts
    // the hurt at 9 for the same reason.)
    let mut f = if p.hurt_time >= p.max_hurt_time && p.max_hurt_time > 0 {
        (p.max_hurt_time - 1) as f32 - partial
    } else {
        p.hurt_time as f32 - partial
    };
    if game.player.health <= 0.0 {
        let d = p.death_time as f32 + partial;
        t.rotate(40.0 - 8000.0 / (d + 200.0), 0.0, 0.0, 1.0);
    }
    if f >= 0.0 && p.max_hurt_time > 0 {
        f /= p.max_hurt_time as f32;
        f = MathHelper::sin(f * f * f * f * PI);
        let yaw = p.attacked_at_yaw;
        t.rotate(-yaw, 0.0, 1.0, 0.0);
        t.rotate(-f * intensity, 0.0, 0.0, 1.0);
        t.rotate(yaw, 0.0, 1.0, 0.0);
    }
}

/// `setupViewBobbing`, or with CheatBreaker's Perspective mod on its own
/// (`ModulePerspective.setupViewBobbing(partialTicks, element)`): the
/// screen and the hand bob apart, each with its intensity, and maybe only
/// while sprinting. With the mod's defaults the two are the same.
pub fn setup_view_bobbing(
    t: &mut Tess,
    game: &Game,
    partial: f32,
    pm: &PerspectiveMod,
    element: BobElement,
) {
    let p = &game.entity;
    let step = p.e.distance_walked_modified - p.e.prev_distance_walked_modified;
    let walked = -(p.e.distance_walked_modified + step * partial);
    let bob = p.prev_camera_yaw + (p.camera_yaw - p.prev_camera_yaw) * partial;
    let tilt = p.prev_camera_pitch + (p.camera_pitch - p.prev_camera_pitch) * partial;
    if !pm.enabled {
        t.translate(
            MathHelper::sin(walked * PI) * bob * 0.5,
            -(MathHelper::cos(walked * PI) * bob).abs(),
            0.0,
        );
        t.rotate(MathHelper::sin(walked * PI) * bob * 3.0, 0.0, 0.0, 1.0);
        t.rotate(
            (MathHelper::cos(walked * PI - 0.2) * bob).abs() * 5.0,
            1.0,
            0.0,
            0.0,
        );
        t.rotate(tilt, 1.0, 0.0, 0.0);
        return;
    }
    let Some((bob, intensity)) = pm.view_bobbing(element, bob, p.is_sprinting()) else {
        return;
    };
    t.translate(
        MathHelper::sin(walked * PI) * bob * 0.5 * intensity,
        -(MathHelper::cos(walked * PI) * bob * intensity).abs(),
        0.0,
    );
    t.rotate(
        MathHelper::sin(walked * PI) * bob * 3.0 * intensity,
        0.0,
        0.0,
        1.0,
    );
    t.rotate(
        (MathHelper::cos(walked * PI - 0.2) * bob).abs() * 5.0 * intensity,
        1.0,
        0.0,
        0.0,
    );
    t.rotate(tilt, 1.0, 0.0, 0.0);
}

/// The rotation the camera turns with: Drag to Look's while it is on
/// (`freelookOrientCamera`), else the view entity's.
fn camera_look(game: &Game, o: &SceneOpts) -> Look {
    o.free_look.unwrap_or_else(|| {
        let e = &game.entity.e;
        Look {
            yaw: e.rotation_yaw,
            prev_yaw: e.prev_rotation_yaw,
            pitch: e.rotation_pitch,
            prev_pitch: e.prev_rotation_pitch,
        }
    })
}

/// `setupCameraTransform`'s `timeInPortal` warp: the view squeezed along
/// an axis that turns about (0, 1, 1), slowly under nausea.
pub fn warp_view(t: &mut Tess, game: &Game, partial: f32) {
    let p = &game.entity;
    let warp = p.prev_time_in_portal + (p.time_in_portal - p.prev_time_in_portal) * partial;
    if warp > 0.0 {
        let speed = if game.player.is_potion_active(potion::NAUSEA) {
            7
        } else {
            20
        };
        let mut squeeze = 5.0 / (warp * warp + 5.0) - warp * 0.04;
        squeeze *= squeeze;
        let angle = (game.renderer_update_count as f32 + partial) * speed as f32;
        t.rotate(angle, 0.0, 1.0, 1.0);
        t.scale(1.0 / squeeze, 1.0, 1.0);
        t.rotate(-angle, 0.0, 1.0, 1.0);
    }
}

/// `orientCamera`: the eye, or the camera behind (or in front of) the
/// player, pulled in so it does not pass through blocks; with Drag to Look
/// on (`freelookOrientCamera`) turned by its rotation instead of the
/// player's.
fn orient_camera(t: &mut Tess, game: &Game, o: &SceneOpts) {
    let p = &game.entity;
    let e = &p.e;
    let look = camera_look(game, o);
    let partial = o.partial;
    let pd = partial as f64;
    // yOffset − 1.62: zero for a standing player, negative for a corpse.
    let y_shift = e.y_offset - 1.62;
    let x = e.prev_pos_x + (e.pos_x - e.prev_pos_x) * pd;
    let y = e.prev_pos_y + (e.pos_y - e.prev_pos_y) * pd - y_shift as f64;
    let z = e.prev_pos_z + (e.pos_z - e.prev_pos_z) * pd;

    if o.third_person > 0 {
        let mut dist = THIRD_PERSON_DISTANCE;
        let yaw = look.yaw;
        let mut pitch = look.pitch;
        if o.third_person == 2 {
            pitch += 180.0;
        }
        let dx = (-MathHelper::sin(yaw / 180.0 * PI) * MathHelper::cos(pitch / 180.0 * PI)) as f64
            * dist;
        let dz =
            (MathHelper::cos(yaw / 180.0 * PI) * MathHelper::cos(pitch / 180.0 * PI)) as f64 * dist;
        let dy = (-MathHelper::sin(pitch / 180.0 * PI)) as f64 * dist;
        for i in 0..8 {
            let ox = ((i & 1) * 2 - 1) as f32 * 0.1;
            let oy = (((i >> 1) & 1) * 2 - 1) as f32 * 0.1;
            let oz = (((i >> 2) & 1) * 2 - 1) as f32 * 0.1;
            let start = Vec3::new(x + ox as f64, y + oy as f64, z + oz as f64);
            let end = Vec3::new(
                x - dx + ox as f64 + oz as f64,
                y - dy + oy as f64,
                z - dz + oz as f64,
            );
            if let Some(hit) = shape::ray_trace_blocks(&game.world, start, end, false, false, false)
            {
                let d = hit.pos.distance_to(Vec3::new(x, y, z));
                if d < dist {
                    dist = d;
                }
            }
        }
        if o.third_person == 2 {
            t.rotate(180.0, 0.0, 1.0, 0.0);
        }
        t.rotate(look.pitch - pitch, 1.0, 0.0, 0.0);
        t.rotate(look.yaw - yaw, 0.0, 1.0, 0.0);
        t.translate(0.0, 0.0, -dist as f32);
        t.rotate(yaw - look.yaw, 0.0, 1.0, 0.0);
        t.rotate(pitch - look.pitch, 1.0, 0.0, 0.0);
    } else {
        t.translate(0.0, 0.0, -0.1);
    }

    t.rotate(look.pitch_at(partial), 1.0, 0.0, 0.0);
    t.rotate(look.yaw_at(partial) + 180.0, 0.0, 1.0, 0.0);
    t.translate(0.0, y_shift, 0.0);
}

/// `setupCameraTransform`
pub fn setup(game: &Game, o: &SceneOpts, aspect: f32) -> CameraSetup {
    let clip_distance = super::fog::clip_distance(o.far_plane, o.the_end);
    let fov = fov_modifier(game, o, true);

    let mut t = Tess::new(o.target.0, o.target.1);
    t.perspective(fov, aspect, 0.05, clip_distance);
    t.load_identity();
    hurt_camera_effect(&mut t, game, o.partial, &o.perspective);
    if o.view_bobbing {
        setup_view_bobbing(&mut t, game, o.partial, &o.perspective, BobElement::Screen);
    }
    warp_view(&mut t, game, o.partial);
    orient_camera(&mut t, game, o);

    let e = &game.entity.e;
    let pos = e.render_pos(o.partial);
    // RenderManager.cacheActiveRenderInfo: billboards face Drag to Look's
    // camera while it is on; the front view turns them round.
    let look = camera_look(game, o);
    let mut view_yaw = look.yaw_at(o.partial);
    let mut view_pitch = look.pitch_at(o.partial);
    if o.third_person == 2 {
        view_yaw += 180.0;
        view_pitch = -view_pitch;
    }
    CameraSetup {
        view: View {
            projection: t.projection(),
            modelview: t.modelview(),
            origin: DVec3::new(pos[0], pos[1], pos[2]),
        },
        fov,
        clip_distance,
        view_yaw,
        view_pitch,
        eye_y: pos[1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::player::PlayerEntity;
    use crate::game::TickInput;
    use crate::player::{GameType, PlayerState};
    use crate::world_view::ClientWorld;
    use mc_render::tess::{Fog, FogMode};
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    fn game(yaw: f32, pitch: f32) -> Game {
        let mut world = ClientWorld::new();
        for cx in -1..=1 {
            for cz in -1..=1 {
                let mut c = Chunk::new(cx, cz, true);
                for x in 0..16 {
                    for z in 0..16 {
                        c.set_block(x, 63, z, 1, 0, &VanillaBlocks);
                    }
                }
                c.generate_skylight_map(&VanillaBlocks);
                world.insert(c);
            }
        }
        let mut entity = PlayerEntity::new();
        entity.place(8.5, 64.0, 8.5, yaw, pitch);
        let mut g = Game::new(world, PlayerState::new(GameType::Creative), entity, 0, 6000);
        for _ in 0..3 {
            g.tick(&TickInput::default());
        }
        g
    }

    fn opts(third_person: u8) -> SceneOpts {
        SceneOpts {
            partial: 1.0,
            third_person,
            fov: 70.0,
            dynamic_fov: true,
            view_bobbing: false,
            render_distance: 8,
            far_plane: 128.0,
            the_end: false,
            fancy_graphics: true,
            mesher: mc_render::ChunkMesher::default(),
            hide_gui: false,
            target: (854, 480),
            fog: Some(Fog {
                color: [1.0; 3],
                mode: FogMode::Linear {
                    start: 32.0,
                    end: 128.0,
                },
                radial: true,
            }),
            zoom: false,
            entity_distance: 0.0,
            tile_entity_distance: 0.0,
            hide_moving_arrows: false,
            hide_grounded_arrows: false,
            hide_stuck_arrows: false,
            entity_shadows: true,
            fire_on_entities: true,
            sky: Default::default(),
            perspective: Default::default(),
            pack_tweaks: Default::default(),
            free_look: None,
            nametag: Default::default(),
            block_overlay: None,
            hitbox: None,
        }
    }

    /// Where a point relative to the render origin lands in eye space.
    fn eye(cam: &CameraSetup, p: glam::Vec3) -> glam::Vec3 {
        cam.view.modelview.transform_point3(p)
    }

    #[test]
    fn first_person_looks_along_the_yaw() {
        // Yaw 0 faces +Z: a point ahead is in front of the camera (−Z eye).
        let g = game(0.0, 0.0);
        let cam = setup(&g, &opts(0), 1.0);
        let ahead = eye(&cam, glam::Vec3::new(0.0, 0.0, 5.0));
        assert!(ahead.z < -5.0 && ahead.x.abs() < 1e-4, "{ahead:?}");
        // East (+X) is on the left when facing south.
        let east = eye(&cam, glam::Vec3::new(1.0, 0.0, 5.0));
        assert!(east.x < 0.0, "{east:?}");
        // Yaw 90 faces −X.
        let g = game(90.0, 0.0);
        let cam = setup(&g, &opts(0), 1.0);
        let west = eye(&cam, glam::Vec3::new(-5.0, 0.0, 0.0));
        assert!(west.z < -5.0, "{west:?}");
    }

    #[test]
    fn third_person_sits_four_blocks_behind() {
        let g = game(0.0, 0.0);
        let cam = setup(&g, &opts(1), 1.0);
        // The player's eye is 4 blocks in front of the camera.
        let p = eye(&cam, glam::Vec3::ZERO);
        assert!((p.z + 4.0).abs() < 1e-3, "{p:?}");
        // Front view: the camera is ahead, looking back.
        let cam = setup(&g, &opts(2), 1.0);
        let p = eye(&cam, glam::Vec3::ZERO);
        assert!((p.z + 4.0).abs() < 1e-3, "{p:?}");
        let behind_player = eye(&cam, glam::Vec3::new(0.0, 0.0, -3.0));
        assert!(behind_player.z < p.z, "the camera faces the player's front");
        assert_eq!(cam.view_yaw, 180.0);
    }

    #[test]
    fn third_person_camera_is_stopped_by_walls() {
        let mut g = game(0.0, 0.0);
        // A wall two blocks behind the player (−Z).
        for x in 6..=10 {
            for y in 64..=68 {
                g.world.set_block(x, y, 6, 1, 0);
            }
        }
        let cam = setup(&g, &opts(1), 1.0);
        let p = eye(&cam, glam::Vec3::ZERO);
        assert!(p.z > -1.6, "pulled in to about 1.4 blocks: {p:?}");
    }

    #[test]
    fn fov_narrows_under_water_and_widens_when_sprinting() {
        let mut g = game(0.0, 0.0);
        assert_eq!(fov_modifier(&g, &opts(0), true), 70.0);
        g.fov_modifier_hand = 1.15;
        g.fov_modifier_hand_prev = 1.15;
        assert!((fov_modifier(&g, &opts(0), true) - 80.5).abs() < 1e-3);
        // The hand always uses 70.
        assert_eq!(fov_modifier(&g, &opts(0), false), 70.0);
    }
}
