//! Items drawn in the world: `ItemRenderer.renderItem` /
//! `renderItemIn2D`, `RenderBlocks.renderBlockAsItem`, `RenderItem.doRender`
//! (dropped items) and `RenderFallingBlock`.

use super::{RenderCtx, no_cull, tile_entity};
use crate::cb::glint;
use crate::entity::falling::FallingBlock;
use crate::entity::item::ItemEntity;
use crate::gui::items::{NORMALS, face, flat_block_icon, item_boxes, item_passes, render_in_3d};
use glam::{Mat4, Vec3, Vec4};
use mc_core::JavaRandom;
use mc_item::{ItemDef, ItemStack, tool, tooltip};
use mc_render::textures::{Tint, block_icon, tint_for};
use mc_render::{BlockDef, ModelChest, Tess, TessBlend, TessState, TextureId};
use std::f32::consts::PI;

/// An `IIcon` bound to its texture, with the colour of its render pass
/// (`Item.getColorFromItemStack`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Icon {
    pub texture: TextureId,
    /// `getMinU`, `getMinV`, `getMaxU`, `getMaxV`.
    pub uv: [f32; 4],
    /// `getIconWidth`, `getIconHeight`.
    pub size: (u32, u32),
    pub color: u32,
}

fn rgb(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
    ]
}

fn inventory_tint(rc: &RenderCtx, t: Tint) -> u32 {
    match t {
        Tint::Grass => rc.grass,
        Tint::Foliage => rc.foliage,
        Tint::Pine => 0x61_9961,
        Tint::Birch => 0x80_A755,
        Tint::LilyPad => 0x20_8030,
        _ => 0xFF_FFFF,
    }
}

/// The block an item stack is drawn as in 3D (`getItemSpriteNumber() == 0`,
/// an `ItemBlock`, and `RenderBlocks.renderItemIn3d`).
pub fn block_in_3d(stack: &ItemStack) -> Option<&'static BlockDef> {
    stack
        .item
        .block_def()
        .filter(|d| d.name != "hopper" && render_in_3d(d.render_type))
}

/// What `EntityPlayer.getItemIcon` asks of the player holding a stack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Holder {
    /// `fishEntity != null`: the rod is drawn cast.
    pub fishing: bool,
    /// `itemInUseCount`, while an item is in use (`itemInUse != null`).
    pub item_in_use_count: Option<i32>,
}

impl Holder {
    /// The icon `EntityPlayer.getItemIcon` puts in place of the stack's
    /// own: the cast rod, or the bow drawn back by how long it has been
    /// pulled.
    pub fn icon(self, stack: &ItemStack) -> Option<&'static str> {
        match stack.item.name {
            "fishing_rod" if self.fishing => Some("fishing_rod_cast"),
            "bow" => match tool::max_use_duration(stack.item) - self.item_in_use_count? {
                d if d >= 18 => Some("bow_pulling_2"),
                d if d > 13 => Some("bow_pulling_1"),
                d if d > 0 => Some("bow_pulling_0"),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The flat icons of a stack held by a player, one per render pass
/// (`EntityPlayer.getItemIcon`).
pub fn held_icons(rc: &mut RenderCtx, stack: &ItemStack, holder: Holder) -> Vec<Icon> {
    match holder.icon(stack) {
        Some(name) => {
            let resource = format!("minecraft/textures/items/{name}.png");
            let (texture, w, h) = rc.texture(&resource);
            vec![Icon {
                texture,
                uv: rc.textures.frame_uv(&resource, w, h),
                size: (w.max(1), w.max(1)),
                color: 0xFF_FFFF,
            }]
        }
        None => stack_icons(rc, stack),
    }
}

/// The flat icons of a stack, one per render pass
/// (`EntityLivingBase.getItemIcon`).
pub fn stack_icons(rc: &mut RenderCtx, stack: &ItemStack) -> Vec<Icon> {
    let item = stack.item;
    let meta = stack.damage.clamp(0, 15) as u8;
    if let Some(def) = item.block_def().filter(|d| d.name != "hopper")
        && let Some(uv) = flat_block_icon(item, def, meta).and_then(|i| rc.block_uv(&i))
    {
        let n = rc.atlas.tile_size;
        return vec![Icon {
            texture: rc.atlas_texture,
            uv,
            size: (n, n),
            color: inventory_tint(rc, tint_for(def, meta, 2)),
        }];
    }
    let passes = if item.block.is_some() {
        vec![(item.name.to_string(), 0xFF_FFFF)]
    } else {
        item_passes(item, stack)
    };
    passes
        .into_iter()
        .map(|(name, color)| {
            let resource = format!("minecraft/textures/items/{name}.png");
            let (texture, w, h) = rc.texture(&resource);
            // Animated icons are vertical strips: the frame they are on.
            Icon {
                texture,
                uv: rc.textures.frame_uv(&resource, w, h),
                size: (w.max(1), w.max(1)),
                color,
            }
        })
        .collect()
}

/// `Item.getIconFromDamage(damage)`: the item's icon for a damage value,
/// as `EntityBreakingFX` takes it. Of the render passes that is the first,
/// but for a potion the bottle without its liquid.
pub fn damage_icon(rc: &mut RenderCtx, item: &'static ItemDef, damage: i32) -> Option<Icon> {
    let icons = stack_icons(rc, &ItemStack::new(item, 1, damage));
    if item.class == "ItemPotion" {
        icons.last().copied()
    } else {
        icons.first().copied()
    }
}

/// `ItemRenderer.renderItemIn2D(tess, maxU, minV, minU, maxV, width,
/// height, thickness)`: a sprite extruded to a slab one pixel thick.
#[allow(clippy::too_many_arguments)]
pub fn render_item_in_2d(
    t: &mut Tess,
    u1: f32,
    v1: f32,
    u2: f32,
    v2: f32,
    width: u32,
    height: u32,
    thickness: f32,
) {
    item_in_2d(t, [u1, v1, u2, v2], (width, height), thickness, |_| true);
}

/// [`render_item_in_2d`] for `stack`: a potion of a high resolution pack
/// (512x and up), whose bottle would take thousands of edge slices a frame,
/// gets at most [`POTION_SLICES`] of them, spread out; everything else
/// keeps one per texel.
#[allow(clippy::too_many_arguments)]
fn stack_in_2d(
    t: &mut Tess,
    stack: &ItemStack,
    [u1, v1, u2, v2]: [f32; 4],
    (width, height): (u32, u32),
    thickness: f32,
) {
    let slices = if stack.item.id == POTION {
        (width.min(POTION_SLICES), height.min(POTION_SLICES))
    } else {
        (width, height)
    };
    sliced_in_2d(
        t,
        [u1, v1, u2, v2],
        slices,
        (width, height),
        thickness,
        |_| true,
    );
}

/// `Items.potionitem`.
const POTION: u16 = 373;

/// The most edge slices a potion's icon gets across or down: 4x those of
/// a 16x icon, still closer together than the slab is thick (1/16).
const POTION_SLICES: u32 = 64;

/// [`render_item_in_2d`], leaving out the edge slices whose plane (their
/// x or y in the unit square) `keep` turns down.
fn item_in_2d(
    t: &mut Tess,
    uv: [f32; 4],
    size: (u32, u32),
    thickness: f32,
    keep: impl Fn(f32) -> bool,
) {
    sliced_in_2d(t, uv, size, size, thickness, keep);
}

/// [`item_in_2d`] with `(width, height)` edge slices over an icon of
/// `texels`: each slice shows the texels beside its plane.
fn sliced_in_2d(
    t: &mut Tess,
    [u1, v1, u2, v2]: [f32; 4],
    (width, height): (u32, u32),
    texels: (u32, u32),
    thickness: f32,
    keep: impl Fn(f32) -> bool,
) {
    let z = -thickness;
    let v = Vec3::new;
    t.set_normal(0.0, 0.0, 1.0);
    t.quad(
        [
            v(0.0, 0.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(1.0, 1.0, 0.0),
            v(0.0, 1.0, 0.0),
        ],
        [[u1, v2], [u2, v2], [u2, v1], [u1, v1]],
    );
    t.set_normal(0.0, 0.0, -1.0);
    t.quad(
        [
            v(0.0, 1.0, z),
            v(1.0, 1.0, z),
            v(1.0, 0.0, z),
            v(0.0, 0.0, z),
        ],
        [[u1, v1], [u2, v1], [u2, v2], [u1, v2]],
    );
    // Half a texel, so each edge slice shows the texels beside its plane.
    let half_u = 0.5 * (u1 - u2) / texels.0.max(1) as f32;
    let half_v = 0.5 * (v2 - v1) / texels.1.max(1) as f32;
    t.set_normal(-1.0, 0.0, 0.0);
    for i in 0..width {
        let f = i as f32 / width as f32;
        if !keep(f) {
            continue;
        }
        let u = u1 + (u2 - u1) * f - half_u;
        t.quad(
            [v(f, 0.0, z), v(f, 0.0, 0.0), v(f, 1.0, 0.0), v(f, 1.0, z)],
            [[u, v2], [u, v2], [u, v1], [u, v1]],
        );
    }
    t.set_normal(1.0, 0.0, 0.0);
    for i in 0..width {
        let f = i as f32 / width as f32;
        let u = u1 + (u2 - u1) * f - half_u;
        let x = f + 1.0 / width as f32;
        if !keep(x) {
            continue;
        }
        t.quad(
            [v(x, 1.0, z), v(x, 1.0, 0.0), v(x, 0.0, 0.0), v(x, 0.0, z)],
            [[u, v1], [u, v1], [u, v2], [u, v2]],
        );
    }
    t.set_normal(0.0, 1.0, 0.0);
    for i in 0..height {
        let f = i as f32 / height as f32;
        let vv = v2 + (v1 - v2) * f - half_v;
        let y = f + 1.0 / height as f32;
        if !keep(y) {
            continue;
        }
        t.quad(
            [v(0.0, y, 0.0), v(1.0, y, 0.0), v(1.0, y, z), v(0.0, y, z)],
            [[u1, vv], [u2, vv], [u2, vv], [u1, vv]],
        );
    }
    t.set_normal(0.0, -1.0, 0.0);
    for i in 0..height {
        let f = i as f32 / height as f32;
        if !keep(f) {
            continue;
        }
        let vv = v2 + (v1 - v2) * f - half_v;
        t.quad(
            [v(1.0, f, 0.0), v(0.0, f, 0.0), v(0.0, f, z), v(1.0, f, z)],
            [[u2, vv], [u1, vv], [u1, vv], [u2, vv]],
        );
    }
}

/// The glint's texture matrix for one of its two layers over an item
/// (`ItemRenderer.renderItem`, `renderDroppedItem`): `glScalef(0.125)`,
/// a translation scrolling with `Minecraft.getSystemTime`, and a turn.
pub fn item_glint_matrix(layer: usize, now_ms: i64) -> Mat4 {
    let (period, sign, angle) = if layer == 0 {
        (3000, 1.0, -50.0f32)
    } else {
        (4873, -1.0, 10.0)
    };
    let scroll = now_ms.rem_euclid(period) as f32 / period as f32 * 8.0;
    Mat4::from_scale(Vec3::splat(0.125))
        * Mat4::from_translation(Vec3::new(sign * scroll, 0.0, 0.0))
        * Mat4::from_axis_angle(Vec3::Z, angle.to_radians())
}

/// `GL_TEXTURE`'s matrix `m` applied to the vertices recorded since
/// `start`.
pub fn transform_uv(t: &mut Tess, start: usize, m: Mat4) {
    for v in &mut t.vertices[start..] {
        let uv = m * Vec4::new(v.uv[0], v.uv[1], 0.0, 1.0);
        v.uv = [uv.x, uv.y];
    }
}

/// The glint's state over what was just drawn in `t.state`: `GL_EQUAL`
/// depth, its blend, and no lighting (`glDisable(GL_LIGHTING)`; the
/// lightmap still applies). Returns what to put back.
pub fn begin_glint(t: &mut Tess, rc: &mut RenderCtx, tint: [f32; 3]) -> GlintSaved {
    let saved = GlintSaved {
        state: t.state,
        lighting: t.lighting(),
        color: t.color(),
        texture: t.texture(),
    };
    let (texture, _, _) = rc.texture(glint::TEXTURE);
    t.state = TessState {
        blend: TessBlend::Glint,
        depth_equal: true,
        ..t.state
    };
    t.disable_lighting();
    t.bind(texture);
    t.set_color(tint[0], tint[1], tint[2], 1.0);
    saved
}

/// The state [`begin_glint`] replaced.
pub struct GlintSaved {
    state: TessState,
    lighting: Option<[Vec3; 2]>,
    color: [f32; 4],
    texture: TextureId,
}

impl GlintSaved {
    pub fn restore(self, t: &mut Tess) {
        t.state = self.state;
        t.set_lighting(self.lighting);
        let c = self.color;
        t.set_color(c[0], c[1], c[2], c[3]);
        t.bind(self.texture);
    }
}

/// The glint over the item slab just drawn from a `size`-texel icon: its
/// two layers as `renderItemIn2D(0, 0, 1, 1, slices, slices, thickness)`
/// under their texture matrices. Of the slices only those in a plane of
/// the icon's own can pass `GL_EQUAL` (`renderDroppedItem` asks for 255),
/// so only those are drawn.
fn render_glint_2d(
    t: &mut Tess,
    rc: &mut RenderCtx,
    tint: [f32; 3],
    slices: u32,
    thickness: f32,
    size: u32,
) {
    let saved = begin_glint(t, rc, tint);
    let texels = size.max(1) as f32;
    for layer in 0..2 {
        let start = t.vertices.len();
        item_in_2d(t, [0.0, 0.0, 1.0, 1.0], (slices, slices), thickness, |p| {
            (p * texels).fract() == 0.0
        });
        transform_uv(t, start, item_glint_matrix(layer, rc.now_ms));
    }
    saved.restore(t);
}

/// `RenderBlocks.renderBlockAsItem(block, meta, 1.0)`: the block centred on
/// the origin, with `useInventoryTint`.
pub fn render_block_as_item(t: &mut Tess, rc: &mut RenderCtx, def: &'static BlockDef, meta: u8) {
    if def.render_type == 22 {
        // TileEntityRendererChestHelper: a shut chest of the block's kind,
        // drawn by its tile entity's renderer (meta 0: no turn).
        t.push();
        t.rotate(90.0, 0.0, 1.0, 0.0);
        t.translate(-0.5, -0.5, -0.5);
        let (texture, _, _) = rc.texture(tile_entity::chest_texture(def.name, false));
        t.bind(texture);
        tile_entity::draw_chest(
            t,
            &mut ModelChest::new(),
            Vec3::ZERO,
            0,
            (false, false),
            0.0,
        );
        t.pop();
        return;
    }
    let meta = if matches!(def.name, "dispenser" | "dropper" | "furnace") {
        3
    } else {
        meta
    };
    let full_path = matches!(def.render_type, 0 | 31 | 39 | 16 | 26);
    let meta = if def.render_type == 16 { 1 } else { meta };
    let grass = def.name == "grass";
    let block_tint = if grass {
        0xFF_FFFF
    } else {
        inventory_tint(rc, tint_for(def, meta, 2))
    };
    let base = t.color();
    let translucent = def.render_pass != 0;
    let saved_state = t.state;
    if translucent {
        t.state = super::blended(t.state);
    }
    t.bind(rc.atlas_texture);
    t.push();
    if full_path {
        t.rotate(90.0, 0.0, 1.0, 0.0);
    }
    t.translate(-0.5, -0.5, -0.5);
    for (b, other) in item_boxes(def) {
        let other = other.and_then(mc_render::block_by_name);
        for (side, n) in NORMALS.iter().enumerate() {
            let icon = match other {
                Some(o) => block_icon(o, 0, side as u8),
                None if full_path => block_icon(def, meta, side as u8),
                None => block_icon(def, 0, side as u8),
            };
            let Some(uvr) = icon.and_then(|i| rc.block_uv(i)) else {
                continue;
            };
            let tint = if grass && side == 1 {
                rc.grass
            } else {
                block_tint
            };
            let c = rgb(tint);
            t.set_color(c[0] * base[0], c[1] * base[1], c[2] * base[2], base[3]);
            t.set_normal(n.x, n.y, n.z);
            let (p, uv) = face(b, side);
            t.quad(
                p,
                uv.map(|[u, v]| {
                    [
                        uvr[0] + (uvr[2] - uvr[0]) * u.clamp(0.0, 1.0),
                        uvr[1] + (uvr[3] - uvr[1]) * v.clamp(0.0, 1.0),
                    ]
                }),
            );
        }
    }
    t.pop();
    t.state = saved_state;
    t.set_color(base[0], base[1], base[2], base[3]);
}

/// `ItemRenderer.renderItem(entity, stack, pass)` for every pass: the
/// stack as an entity holds it, in the unit square the caller positioned.
/// After the first pass of a glinting stack comes the enchantment glint
/// (`ItemRendererOF.renderItem`, through CheatBreaker's Enchantment Glint
/// mod).
pub fn render_item(t: &mut Tess, rc: &mut RenderCtx, stack: &ItemStack, holder: Holder) {
    if let Some(def) = block_in_3d(stack) {
        render_block_as_item(t, rc, def, stack.damage.clamp(0, 15) as u8);
        return;
    }
    let base = t.color();
    let saved_state = t.state;
    t.state = no_cull(t.state);
    let glint = rc.glint.held().filter(|_| tooltip::has_effect(stack));
    for (pass, icon) in held_icons(rc, stack, holder).into_iter().enumerate() {
        let c = rgb(icon.color);
        t.set_color(c[0] * base[0], c[1] * base[1], c[2] * base[2], base[3]);
        t.bind(icon.texture);
        t.push();
        t.translate(0.0, -0.3, 0.0);
        t.scale(1.5, 1.5, 1.5);
        t.rotate(50.0, 0.0, 1.0, 0.0);
        t.rotate(335.0, 0.0, 0.0, 1.0);
        t.translate(-0.9375, -0.0625, 0.0);
        let [u0, v0, u1, v1] = icon.uv;
        stack_in_2d(t, stack, [u1, v0, u0, v1], icon.size, 0.0625);
        if let (0, Some(tint)) = (pass, glint) {
            render_glint_2d(t, rc, tint, 16, 0.0625, icon.size.0);
        }
        t.pop();
    }
    t.state = saved_state;
    t.set_color(base[0], base[1], base[2], base[3]);
}

/// `RenderItem.doRender(EntityItem, x, y, z, yaw, partialTicks)`, the
/// camera's yaw and pitch as `RenderManager.playerViewY` / `playerViewX`.
#[allow(clippy::too_many_arguments)]
pub fn render_item_entity(
    t: &mut Tess,
    rc: &mut RenderCtx,
    item: &ItemEntity,
    pos: Vec3,
    partial: f32,
    fancy: bool,
    (view_yaw, view_pitch): (f32, f32),
    pt: &crate::cb::pack_tweaks::PackTweaks,
) {
    let stack = &item.stack;
    // `this.random.setSeed(187L)`
    let mut random = JavaRandom::new(187);
    let age = item.age as f32 + partial;
    let bob = mc_core::MathHelper::sin(age / 10.0 + item.hover_start) * 0.1 + 0.1;
    let spin = (age / 20.0 + item.hover_start) * (180.0 / PI);
    let copies = match stack.size {
        n if n > 40 => 5,
        n if n > 20 => 4,
        n if n > 5 => 3,
        n if n > 1 => 2,
        _ => 1,
    };
    t.push();
    t.translate(pos.x, pos.y + bob, pos.z);
    if let Some(def) = block_in_3d(stack) {
        t.rotate(spin, 0.0, 1.0, 0.0);
        let scale = if matches!(def.render_type, 1 | 19 | 12 | 2) {
            0.5
        } else {
            0.25
        };
        t.scale(scale, scale, scale);
        for i in 0..copies {
            t.push();
            if i > 0 {
                let ox = (random.next_float() * 2.0 - 1.0) * 0.2 / scale;
                let oy = (random.next_float() * 2.0 - 1.0) * 0.2 / scale;
                let oz = (random.next_float() * 2.0 - 1.0) * 0.2 / scale;
                t.translate(ox, oy, oz);
            }
            render_block_as_item(t, rc, def, stack.damage.clamp(0, 15) as u8);
            t.pop();
        }
    } else {
        t.scale(0.5, 0.5, 0.5);
        let saved_state = t.state;
        t.state = no_cull(t.state);
        let glint = rc.glint.dropped().filter(|_| tooltip::has_effect(stack));
        for icon in stack_icons(rc, stack) {
            let c = rgb(icon.color);
            t.set_color(c[0], c[1], c[2], 1.0);
            t.bind(icon.texture);
            let [u0, v0, u1, v1] = icon.uv;
            t.push();
            if fancy {
                // renderDroppedItem, fancy graphics: a stack of slabs,
                // spinning, or with Pack Tweaks' "3D Face player" turned to
                // the camera (and tipped to it, "Rotate towards camera").
                if pt.dropped_faces_camera() {
                    t.rotate(360.0 - view_yaw, 0.0, 1.0, 0.0);
                    if pt.dropped_pitch(true) {
                        t.rotate(view_pitch, 1.0, 0.0, 0.0);
                    }
                } else {
                    t.rotate(spin, 0.0, 1.0, 0.0);
                }
                let thick = 0.0625f32;
                let gap = 0.021_875f32;
                let layers = match stack.size {
                    n if n < 2 => 1,
                    n if n < 16 => 2,
                    n if n < 32 => 3,
                    _ => 4,
                };
                t.translate(-0.5, -0.25, -((thick + gap) * layers as f32 / 2.0));
                for _ in 0..layers {
                    t.translate(0.0, 0.0, thick + gap);
                    t.bind(icon.texture);
                    t.set_color(c[0], c[1], c[2], 1.0);
                    stack_in_2d(t, stack, [u1, v0, u0, v1], icon.size, thick);
                    if let Some(tint) = glint {
                        render_glint_2d(t, rc, tint, 255, thick, icon.size.0);
                    }
                }
            } else {
                // Fast graphics: sprites facing the camera.
                for i in 0..copies {
                    t.push();
                    if i > 0 {
                        let ox = (random.next_float() * 2.0 - 1.0) * 0.3;
                        let oy = (random.next_float() * 2.0 - 1.0) * 0.3;
                        let oz = (random.next_float() * 2.0 - 1.0) * 0.3;
                        t.translate(ox, oy, oz);
                    }
                    t.rotate(180.0 - view_yaw, 0.0, 1.0, 0.0);
                    // Pack Tweaks' "Rotate towards camera".
                    if pt.dropped_pitch(false) {
                        t.rotate(-view_pitch, 1.0, 0.0, 0.0);
                    }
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
                    t.pop();
                }
            }
            t.pop();
        }
        t.state = saved_state;
    }
    t.pop();
    t.set_color(1.0, 1.0, 1.0, 1.0);
}

/// `RenderFallingBlock.doRender`: the block drawn at the entity's position.
pub fn render_falling_block(t: &mut Tess, rc: &RenderCtx, f: &FallingBlock, pos: Vec3) {
    let Some(def) = f.def() else {
        return;
    };
    if !render_in_3d(def.render_type) {
        return;
    }
    // The world mesher's face shading (`RenderBlocks.renderBlockSandFalling`:
    // 0.5 bottom, 1.0 top, 0.8 north/south, 0.6 west/east) instead of
    // `GL_LIGHTING`.
    let lighting = t.lighting();
    t.disable_lighting();
    t.bind(rc.atlas_texture);
    t.push();
    t.translate(pos.x - 0.5, pos.y - 0.5, pos.z - 0.5);
    const SHADE: [f32; 6] = [0.5, 1.0, 0.8, 0.8, 0.6, 0.6];
    for (side, shade) in SHADE.iter().enumerate() {
        let Some(uvr) = block_icon(def, f.meta, side as u8).and_then(|i| rc.block_uv(i)) else {
            continue;
        };
        t.set_color(*shade, *shade, *shade, 1.0);
        let (p, uv) = face([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], side);
        t.quad(
            p,
            uv.map(|[u, v]| {
                [
                    uvr[0] + (uvr[2] - uvr[0]) * u,
                    uvr[1] + (uvr[3] - uvr[1]) * v,
                ]
            }),
        );
    }
    t.pop();
    t.set_lighting(lighting);
    t.set_color(1.0, 1.0, 1.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extruded_sprite_has_two_faces_and_a_rim() {
        let mut t = Tess::new(64, 64);
        render_item_in_2d(&mut t, 1.0, 0.0, 0.0, 1.0, 16, 16, 0.0625);
        // Front, back, and 16 slices on each of the four sides.
        assert_eq!(t.vertices.len(), (2 + 16 * 4) * 6);
    }

    #[test]
    fn only_high_resolution_potions_get_a_bounded_rim() {
        let item = |id| mc_item::item_by_id(id).unwrap();
        let mut t = Tess::new(64, 64);
        let potion = ItemStack::new(item(POTION), 1, 0);
        stack_in_2d(&mut t, &potion, [1.0, 0.0, 0.0, 1.0], (512, 512), 0.0625);
        assert_eq!(t.vertices.len(), (2 + POTION_SLICES as usize * 4) * 6);
        let mut t = Tess::new(64, 64);
        let sword = ItemStack::new(item(276), 1, 0);
        stack_in_2d(&mut t, &sword, [1.0, 0.0, 0.0, 1.0], (512, 512), 0.0625);
        assert_eq!(t.vertices.len(), (2 + 512 * 4) * 6);
    }

    #[test]
    fn the_glint_keeps_the_slices_in_the_icons_planes() {
        let icon = |p: f32| (p * 16.0).fract() == 0.0;
        // renderDroppedItem's 255 slices: only the outermost ones lie in a
        // plane of a 16-texel icon.
        let mut dropped = Tess::new(64, 64);
        item_in_2d(&mut dropped, [0.0, 0.0, 1.0, 1.0], (255, 255), 0.0625, icon);
        assert_eq!(dropped.vertices.len(), (2 + 4) * 6);
        // ItemRendererOF's 16: all of them.
        let mut held = Tess::new(64, 64);
        item_in_2d(&mut held, [0.0, 0.0, 1.0, 1.0], (16, 16), 0.0625, icon);
        assert_eq!(held.vertices.len(), (2 + 16 * 4) * 6);
    }

    #[test]
    fn the_glint_scrolls_and_turns_by_its_texture_matrix() {
        let at = |m: Mat4, u: f32, v: f32| {
            let p = m * Vec4::new(u, v, 0.0, 1.0);
            [p.x, p.y]
        };
        let turn = (-50f32).to_radians();
        let [u, v] = at(item_glint_matrix(0, 0), 1.0, 0.0);
        assert!((u - 0.125 * turn.cos()).abs() < 1e-6);
        assert!((v - 0.125 * turn.sin()).abs() < 1e-6);
        // Halfway through its 3 s the first layer has slid 4 units; the
        // second (4.873 s) slides the other way.
        assert!((at(item_glint_matrix(0, 1500), 0.0, 0.0)[0] - 0.5).abs() < 1e-6);
        let back = at(item_glint_matrix(1, 4873 + 2436), 0.0, 0.0)[0];
        assert!((back + 0.125 * (2436.0 / 4873.0 * 8.0)).abs() < 1e-6);
    }

    #[test]
    fn transform_uv_moves_only_the_new_vertices() {
        let mut t = Tess::new(64, 64);
        render_item_in_2d(&mut t, 1.0, 0.0, 0.0, 1.0, 1, 1, 0.1);
        let start = t.vertices.len();
        render_item_in_2d(&mut t, 1.0, 0.0, 0.0, 1.0, 1, 1, 0.1);
        let before = t.vertices.clone();
        transform_uv(
            &mut t,
            start,
            Mat4::from_translation(Vec3::new(0.5, 0.25, 0.0)),
        );
        assert_eq!(t.vertices[..start], before[..start]);
        for (a, b) in t.vertices[start..].iter().zip(&before[start..]) {
            assert_eq!(a.position, b.position);
            assert_eq!(a.uv, [b.uv[0] + 0.5, b.uv[1] + 0.25]);
        }
    }

    #[test]
    fn blocks_are_drawn_in_3d_and_flat_items_are_not() {
        let stone = ItemStack::new(mc_item::item_by_name("stone").unwrap(), 1, 0);
        let torch = ItemStack::new(mc_item::item_by_name("torch").unwrap(), 1, 0);
        let pick = ItemStack::new(mc_item::item_by_name("iron_pickaxe").unwrap(), 1, 0);
        assert_eq!(block_in_3d(&stone).map(|d| d.name), Some("stone"));
        assert!(block_in_3d(&torch).is_none());
        assert!(block_in_3d(&pick).is_none());
    }

    #[test]
    fn players_hold_cast_rods_and_drawn_bows() {
        let stack = |name| ItemStack::new(mc_item::item_by_name(name).unwrap(), 1, 0);
        let (rod, bow) = (stack("fishing_rod"), stack("bow"));
        let idle = Holder::default();
        assert_eq!(idle.icon(&rod), None);
        assert_eq!(idle.icon(&bow), None);
        let fishing = Holder {
            fishing: true,
            ..idle
        };
        assert_eq!(fishing.icon(&rod), Some("fishing_rod_cast"));
        assert_eq!(fishing.icon(&stack("carrot_on_a_stick")), None);
        // Drawn for 72000 − count ticks: 1–13, 14–17, 18 on.
        let drawn = |ticks| Holder {
            item_in_use_count: Some(72000 - ticks),
            ..idle
        };
        assert_eq!(drawn(0).icon(&bow), None);
        assert_eq!(drawn(1).icon(&bow), Some("bow_pulling_0"));
        assert_eq!(drawn(13).icon(&bow), Some("bow_pulling_0"));
        assert_eq!(drawn(14).icon(&bow), Some("bow_pulling_1"));
        assert_eq!(drawn(18).icon(&bow), Some("bow_pulling_2"));
        assert_eq!(drawn(18).icon(&rod), None);
    }
}
