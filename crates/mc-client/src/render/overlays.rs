//! `RenderGlobal.drawSelectionBox`, `RenderGlobal.drawBlockDamageTexture`
//! and `EffectRenderer.renderParticles`.

use super::items::damage_icon;
use super::{RenderCtx, blended};
use crate::entity::particle::PARTICLE_TEXTURES;
use crate::game::Game;
use glam::{DVec3, Vec3};
use mc_physics::AxisAlignedBB;
use mc_render::mesh::{ChunkMesh, ChunkMesher};
use mc_render::tess::{AlphaTest, TessBlend, TessState};
use mc_render::textures::{DESTROY_STAGES, block_icon};
use mc_render::{Tess, TextureId};
use mc_world::block::shape;

/// `RenderGlobal.drawOutlinedBoundingBox`: the bottom loop, the top loop
/// and the four vertical edges.
pub fn draw_outlined_bounding_box(t: &mut Tess, bb: &AxisAlignedBB, width: f32) {
    let p = |x: f64, y: f64, z: f64| Vec3::new(x as f32, y as f32, z as f32);
    let (x0, y0, z0, x1, y1, z1) = (bb.min_x, bb.min_y, bb.min_z, bb.max_x, bb.max_y, bb.max_z);
    for y in [y0, y1] {
        let loop_ = [p(x0, y, z0), p(x1, y, z0), p(x1, y, z1), p(x0, y, z1)];
        for i in 0..4 {
            t.line(loop_[i], loop_[(i + 1) % 4], width);
        }
    }
    for (x, z) in [(x0, z0), (x1, z0), (x1, z1), (x0, z1)] {
        t.line(p(x, y0, z), p(x, y1, z), width);
    }
}

/// An ARGB colour as `glColor4f` takes it.
fn argb(c: u32) -> [f32; 4] {
    let f = |s: u32| ((c >> s) & 255) as f32 / 255.0;
    [f(16), f(8), f(0), f(24)]
}

/// The six faces of a box, filled.
fn draw_filled_box(t: &mut Tess, bb: &AxisAlignedBB) {
    let p = |x: f64, y: f64, z: f64| Vec3::new(x as f32, y as f32, z as f32);
    let (x0, y0, z0, x1, y1, z1) = (bb.min_x, bb.min_y, bb.min_z, bb.max_x, bb.max_y, bb.max_z);
    let st = [[0.0; 2]; 4];
    t.quad(
        [p(x0, y0, z0), p(x1, y0, z0), p(x1, y0, z1), p(x0, y0, z1)],
        st,
    );
    t.quad(
        [p(x0, y1, z1), p(x1, y1, z1), p(x1, y1, z0), p(x0, y1, z0)],
        st,
    );
    t.quad(
        [p(x0, y0, z0), p(x0, y1, z0), p(x1, y1, z0), p(x1, y0, z0)],
        st,
    );
    t.quad(
        [p(x1, y0, z1), p(x1, y1, z1), p(x0, y1, z1), p(x0, y0, z1)],
        st,
    );
    t.quad(
        [p(x0, y0, z1), p(x0, y1, z1), p(x0, y1, z0), p(x0, y0, z0)],
        st,
    );
    t.quad(
        [p(x1, y0, z0), p(x1, y1, z0), p(x1, y1, z1), p(x1, y0, z1)],
        st,
    );
}

/// `RenderGlobal.drawSelectionBox`: the black outline around the block the
/// crosshair is on. `origin` is the interpolated player position the scene
/// is drawn relative to. The Block Overlay mod (`style`) changes the
/// outline's colour and thickness and can fill the box.
pub fn draw_selection_box(
    t: &mut Tess,
    game: &Game,
    x: i32,
    y: i32,
    z: i32,
    origin: DVec3,
    style: Option<crate::cb::mods::block_overlay::BlockOverlay>,
) {
    if game.world.block(x, y, z) == 0 {
        return;
    }
    let saved = t.state;
    t.state = TessState {
        alpha_test: AlphaTest::Off,
        depth_write: false,
        ..blended(saved)
    };
    t.bind(TextureId::WHITE);
    let f = 0.002;
    let bb = shape::selected_box(&game.world, x, y, z)
        .expand(f, f, f)
        .offset_box(-origin.x, -origin.y, -origin.z);
    match style {
        None => {
            t.set_color(0.0, 0.0, 0.0, 0.4);
            draw_outlined_bounding_box(t, &bb, 2.0);
        }
        Some(s) => {
            if let Some(c) = s.overlay {
                let [r, g, b, a] = argb(c);
                t.set_color(r, g, b, a);
                let cull = t.state.cull;
                t.state.cull = false;
                draw_filled_box(t, &bb);
                t.state.cull = cull;
            }
            if let Some(c) = s.outline {
                let [r, g, b, a] = argb(c);
                t.set_color(r, g, b, a);
                draw_outlined_bounding_box(t, &bb, s.thickness);
            }
        }
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.state = saved;
}

/// The Hitbox mod: `RenderManager.renderDebugBoundingBox` for the other
/// players, dropped items and (in third person) the player, with the eye
/// height line and the look vector.
pub fn draw_hitboxes(
    t: &mut Tess,
    game: &Game,
    h: &crate::cb::mods::hitbox::Hitbox,
    origin: DVec3,
    partial: f32,
    third_person: bool,
) {
    let saved = t.state;
    t.state = TessState {
        alpha_test: AlphaTest::Off,
        depth_write: false,
        cull: false,
        ..blended(saved)
    };
    t.bind(TextureId::WHITE);
    let color = |t: &mut Tess, c: u32| {
        let [r, g, b, a] = argb(c);
        t.set_color(r, g, b, a);
    };
    // One entity: its box moved to where it draws this frame.
    let one = |t: &mut Tess,
               e: &crate::entity::Entity,
               look: Option<(f32, f32)>,
               eye: f32,
               outline: Option<u32>,
               overlay: Option<u32>| {
        let pos = e.render_pos(partial);
        let (dx, dy, dz) = (
            pos[0] - e.pos_x - origin.x,
            pos[1] - e.pos_y - origin.y,
            pos[2] - e.pos_z - origin.z,
        );
        let bb = e.bounding_box.offset_box(dx, dy, dz);
        if let Some(c) = overlay {
            color(t, c);
            draw_filled_box(t, &bb);
        }
        if let Some(c) = outline {
            color(t, c);
            draw_outlined_bounding_box(t, &bb, h.thickness);
        }
        if look.is_none() {
            return;
        }
        let ey = bb.min_y + eye as f64;
        if let Some(c) = h.eye_height {
            color(t, c);
            let p = |x: f64, z: f64| Vec3::new(x as f32, ey as f32, z as f32);
            let (x0, z0, x1, z1) = (bb.min_x, bb.min_z, bb.max_x, bb.max_z);
            let loop_ = [p(x0, z0), p(x1, z0), p(x1, z1), p(x0, z1)];
            for i in 0..4 {
                t.line(loop_[i], loop_[(i + 1) % 4], h.thickness);
            }
        }
        if let (Some(c), Some((yaw, pitch))) = (h.look_vector, look) {
            color(t, c);
            let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
            let dir = Vec3::new(
                -yaw.sin() * pitch.cos(),
                -pitch.sin(),
                yaw.cos() * pitch.cos(),
            );
            let cx = ((bb.min_x + bb.max_x) / 2.0) as f32;
            let cz = ((bb.min_z + bb.max_z) / 2.0) as f32;
            let from = Vec3::new(cx, ey as f32, cz);
            t.line(from, from + dir * 2.0, h.thickness);
        }
    };
    let lerp = |a: f32, b: f32| a + (b - a) * partial;
    for p in &game.players {
        let yaw = lerp(p.prev_rotation_yaw_head, p.rotation_yaw_head);
        let pitch = lerp(p.e.prev_rotation_pitch, p.e.rotation_pitch);
        one(t, &p.e, Some((yaw, pitch)), 1.62, h.outline, h.overlay);
    }
    if h.items {
        for i in &game.items {
            one(t, &i.e, None, 0.0, h.outline, h.overlay);
        }
    }
    if h.show_own && third_person {
        let e = &game.entity.e;
        let look = (
            lerp(e.prev_rotation_yaw, e.rotation_yaw),
            lerp(e.prev_rotation_pitch, e.rotation_pitch),
        );
        one(t, e, Some(look), 1.62, h.own_outline, h.own_overlay);
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.state = saved;
}

/// The quads of `mesh` re-textured with the atlas rectangle `uv`, as
/// `RenderBlocks.overrideBlockTexture` draws them, offset to `offset`.
fn override_texture(t: &mut Tess, mesh: &ChunkMesh, uv: [f32; 4], offset: Vec3) {
    let [u0, v0, u1, v1] = uv;
    for q in mesh.vertices.as_chunks::<4>().0 {
        let p = [0, 1, 2, 3].map(|i| Vec3::from(q[i].position) + offset);
        let st = [0, 1, 2, 3].map(|i| {
            let [s, tt] = q[i].uv;
            [u0 + (u1 - u0) * s, v0 + (v1 - v0) * tt]
        });
        t.quad(p, st);
    }
}

/// `RenderGlobal.drawBlockDamageTexture`: the cracks over the blocks being
/// mined (the player's own and, on a server, other players'), their colour
/// multiplied into the terrain under them. `mesher` is the chunks'
/// `RenderBlocks` settings.
pub fn draw_block_damage(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    origin: DVec3,
    mesher: ChunkMesher,
) {
    let others = game
        .remote
        .as_ref()
        .into_iter()
        .flat_map(|r| r.damaged_blocks.values().map(|(d, _)| *d));
    let damaged: Vec<_> = game.damaged_block.into_iter().chain(others).collect();
    if damaged.is_empty() {
        return;
    }
    let saved = t.state;
    let lighting = t.lighting();
    let light = t.brightness();
    t.disable_lighting();
    // tessellator.disableColor(): no shading or light, only glColor.
    t.set_brightness([1.0; 3]);
    t.state = TessState {
        blend: TessBlend::Crack,
        alpha_test: AlphaTest::Default,
        polygon_offset: true,
        depth_write: false,
        cull: false,
        ..saved
    };
    t.bind(rc.atlas_texture);
    t.set_color(1.0, 1.0, 1.0, 0.5);
    // renderBlockUsingTexture: the block's own geometry (none for glass
    // CheatBreaker's Clear Glass clears); fancy grass sides skip their
    // overlay while a texture is overridden.
    let mesher = ChunkMesher {
        fancy_graphics: false,
        ..mesher
    };
    for d in damaged {
        let (dx, dy, dz) = (
            d.x as f64 - origin.x,
            d.y as f64 - origin.y,
            d.z as f64 - origin.z,
        );
        // Farther than 32 blocks, Java drops the entry (Game::tick does).
        if dx * dx + dy * dy + dz * dz > 1024.0 || game.world.block(d.x, d.y, d.z) == 0 {
            continue;
        }
        let Some(uv) = rc.block_uv(DESTROY_STAGES[d.stage.min(9) as usize]) else {
            continue;
        };
        let (cx, cz) = (d.x >> 4, d.z >> 4);
        let view = game.world.view(cx, cz, rc.atlas);
        let meshes = mesher.mesh_block_at(&view, d.x & 15, d.y, d.z & 15);
        let offset = Vec3::new(
            ((cx << 4) as f64 - origin.x) as f32,
            -origin.y as f32,
            ((cz << 4) as f64 - origin.z) as f32,
        );
        override_texture(t, &meshes.solid, uv, offset);
        override_texture(t, &meshes.translucent, uv, offset);
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.set_brightness(light);
    t.set_lighting(lighting);
    t.state = saved;
}

/// `EffectRenderer.renderParticles`: layer 0 (`particles.png`: rain
/// splashes, smoke, crits, potion swirls), then layer 1 (block fragments,
/// from the atlas) and layer 2 (item fragments, from the items' icons).
/// The billboard axes come from `ActiveRenderInfo`, which uses the
/// player's rotation and mirrors them in the front view.
pub fn render_particles(
    t: &mut Tess,
    rc: &mut RenderCtx,
    game: &Game,
    origin: DVec3,
    partial: f32,
    mirror: bool,
) {
    let fx = &game.effects;
    if fx.misc.is_empty() && fx.digging.is_empty() && fx.items.is_empty() {
        return;
    }
    // ActiveRenderInfo.updateRenderInfo
    let m = if mirror { -1.0 } else { 1.0 };
    let yaw = game.entity.e.rotation_yaw.to_radians();
    let pitch = game.entity.e.rotation_pitch.to_radians();
    let rx = yaw.cos() * m;
    let rz = yaw.sin() * m;
    let ryz = -rz * pitch.sin() * m;
    let rxy = rx * pitch.sin() * m;
    let rxz = pitch.cos();

    let saved = t.state;
    let lighting = t.lighting();
    let light = t.brightness();
    t.disable_lighting();
    t.state = TessState {
        alpha_test: AlphaTest::Min,
        depth_write: false,
        cull: false,
        ..blended(saved)
    };
    let pd = partial as f64;
    let interpolated = |e: &crate::entity::Entity| {
        (
            (e.prev_pos_x + (e.pos_x - e.prev_pos_x) * pd - origin.x) as f32,
            (e.prev_pos_y + (e.pos_y - e.prev_pos_y) * pd - origin.y) as f32,
            (e.prev_pos_z + (e.pos_z - e.prev_pos_z) * pd - origin.z) as f32,
        )
    };

    // EntityFX.renderParticle: a tile of particles.png, 16 to a row.
    if !game.effects.misc.is_empty() {
        let (texture, _, _) = rc.texture(PARTICLE_TEXTURES);
        t.bind(texture);
    }
    for fx in &game.effects.misc {
        let u0 = (fx.texture_index % 16) as f32 / 16.0;
        let u1 = u0 + 0.062_437_5;
        let v0 = (fx.texture_index / 16) as f32 / 16.0;
        let v1 = v0 + 0.062_437_5;
        let s = 0.1 * fx.render_scale(partial);
        let (px, py, pz) = interpolated(&fx.e);
        let (block, sky) = fx.brightness(&game.world, partial);
        t.set_brightness(rc.light_lerp(block, sky));
        t.set_color(fx.color[0], fx.color[1], fx.color[2], fx.alpha);
        t.quad(
            [
                Vec3::new(px - rx * s - ryz * s, py - rxz * s, pz - rz * s - rxy * s),
                Vec3::new(px - rx * s + ryz * s, py + rxz * s, pz - rz * s + rxy * s),
                Vec3::new(px + rx * s + ryz * s, py + rxz * s, pz + rz * s + rxy * s),
                Vec3::new(px + rx * s - ryz * s, py - rxz * s, pz + rz * s - rxy * s),
            ],
            [[u1, v1], [u1, v0], [u0, v0], [u0, v1]],
        );
    }

    t.bind(rc.atlas_texture);
    for fx in &game.effects.digging {
        let Some(icon) = block_icon(fx.block, fx.meta, 0) else {
            continue;
        };
        let Some([iu0, iv0, iu1, iv1]) = rc.block_uv(icon) else {
            continue;
        };
        // getInterpolatedU(jitter / 4 × 16): a quarter of the icon.
        let [jx, jy] = fx.jitter;
        let u0 = iu0 + (iu1 - iu0) * (jx / 4.0);
        let u1 = iu0 + (iu1 - iu0) * ((jx + 1.0) / 4.0);
        let v0 = iv0 + (iv1 - iv0) * (jy / 4.0);
        let v1 = iv0 + (iv1 - iv0) * ((jy + 1.0) / 4.0);
        let s = 0.1 * fx.scale;
        let (px, py, pz) = interpolated(&fx.e);
        t.set_brightness(rc.light(fx.e.light_for_render(&game.world)));
        t.set_color(fx.color[0], fx.color[1], fx.color[2], 1.0);
        t.quad(
            [
                Vec3::new(px - rx * s - ryz * s, py - rxz * s, pz - rz * s - rxy * s),
                Vec3::new(px - rx * s + ryz * s, py + rxz * s, pz - rz * s + rxy * s),
                Vec3::new(px + rx * s + ryz * s, py + rxz * s, pz + rz * s + rxy * s),
                Vec3::new(px + rx * s - ryz * s, py - rxz * s, pz + rz * s - rxy * s),
            ],
            [[u0, v1], [u0, v0], [u1, v0], [u1, v1]],
        );
    }

    // EntityBreakingFX.renderParticle: a quarter of the item's icon,
    // opaque.
    for fx in &game.effects.items {
        let Some(icon) = damage_icon(rc, fx.item, fx.damage) else {
            continue;
        };
        t.bind(icon.texture);
        let [iu0, iv0, iu1, iv1] = icon.uv;
        let [jx, jy] = fx.jitter;
        let u0 = iu0 + (iu1 - iu0) * (jx / 4.0);
        let u1 = iu0 + (iu1 - iu0) * ((jx + 1.0) / 4.0);
        let v0 = iv0 + (iv1 - iv0) * (jy / 4.0);
        let v1 = iv0 + (iv1 - iv0) * ((jy + 1.0) / 4.0);
        let s = 0.1 * fx.scale;
        let (px, py, pz) = interpolated(&fx.e);
        t.set_brightness(rc.light(fx.e.light_for_render(&game.world)));
        t.set_color(1.0, 1.0, 1.0, 1.0);
        t.quad(
            [
                Vec3::new(px - rx * s - ryz * s, py - rxz * s, pz - rz * s - rxy * s),
                Vec3::new(px - rx * s + ryz * s, py + rxz * s, pz - rz * s + rxy * s),
                Vec3::new(px + rx * s + ryz * s, py + rxz * s, pz + rz * s + rxy * s),
                Vec3::new(px + rx * s - ryz * s, py - rxz * s, pz + rz * s - rxy * s),
            ],
            [[u0, v1], [u0, v0], [u1, v0], [u1, v1]],
        );
    }
    t.set_color(1.0, 1.0, 1.0, 1.0);
    t.set_brightness(light);
    t.set_lighting(lighting);
    t.state = saved;
}
