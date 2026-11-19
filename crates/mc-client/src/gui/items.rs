//! `RenderItem.renderItemIntoGUI` / `renderItemOverlayIntoGUI`: item
//! stacks drawn in slots.
//!
//! Block items whose render type `RenderBlocks.renderItemIn3d` accepts are
//! drawn as small isometric blocks from the block atlas, lit the way
//! `RenderHelper.enableGUIStandardItemLighting` lights them; everything
//! else is a flat 16×16 icon (`textures/items/<name>.png`, or the block's
//! own texture for flat block items such as flowers and torches).
//!
//! The GUI has no depth buffer, so the faces of a block are culled by
//! their eye-space normal and drawn back to front.
//!
//! The enchantment glint (CheatBreaker's, through its Enchantment Glint
//! mod) adds its texture to the slot by the destination alpha, which the
//! icons leave where they cover the slot. Vanilla also keeps it to the
//! icon by a `GL_EQUAL` depth test; here the slot's alpha is cleared before
//! the icons instead, which keeps it the same way.

use super::Ctx;
use crate::cb::glint::{self, InventoryGlint};
use glam::{Mat3, Mat4, Vec3};
use mc_item::{ItemDef, ItemStack, potion, tooltip};
use mc_render::textures::{Tint, block_icon, tint_for};
use mc_render::{Blend, BlockDef, DrawList, ModelChest, TextureAtlas, TextureId, argb};

/// The block atlas as a GUI texture, and the biome colours inventory
/// blocks are tinted with (`getRenderColor`).
#[derive(Clone, Copy)]
pub struct ItemIcons<'a> {
    pub atlas: &'a TextureAtlas,
    pub texture: TextureId,
    /// `ColorizerGrass.getGrassColor(0.5, 1.0)`
    pub grass: u32,
    /// `ColorizerFoliage.getFoliageColor(0.5, 1.0)`
    pub foliage: u32,
}

impl ItemIcons<'_> {
    pub(crate) fn tint(&self, t: Tint) -> u32 {
        match t {
            Tint::Grass => self.grass,
            Tint::Foliage => self.foliage,
            Tint::Pine => 0x619961,
            Tint::Birch => 0x80A755,
            Tint::LilyPad => 0x208030,
            _ => 0xFFFFFF,
        }
    }

    pub(crate) fn uv(&self, icon: &str) -> Option<[f32; 4]> {
        self.atlas.find_tile(icon).map(|t| self.atlas.tile_uv(t))
    }
}

/// `RenderBlocks.renderItemIn3d`
pub fn render_in_3d(render_type: i8) -> bool {
    matches!(
        render_type,
        0 | 10 | 11 | 13 | 16 | 21 | 22 | 26 | 27 | 31 | 32 | 34 | 35 | 39
    )
}

pub(crate) type Bounds = [f32; 6];
const FULL: Bounds = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// The boxes `renderBlockAsItem` draws, with the block whose icons each
/// uses (`None`: the item's own block). The constructor bounds or
/// `setBlockBoundsForItemRender` give the single-box shapes.
pub(crate) fn item_boxes(def: &BlockDef) -> Vec<(Bounds, Option<&'static str>)> {
    let px = |v: f32| v / 16.0;
    let one = |b: Bounds| vec![(b, None)];
    match def.render_type {
        10 => vec![
            ([0.0, 0.0, 0.0, 1.0, 1.0, 0.5], None),
            ([0.0, 0.0, 0.5, 1.0, 0.5, 1.0], None),
        ],
        11 => {
            let (w, b) = (0.125, 0.0625);
            vec![
                ([0.5 - w, 0.0, 0.0, 0.5 + w, 1.0, w * 2.0], None),
                ([0.5 - w, 0.0, 1.0 - w * 2.0, 0.5 + w, 1.0, 1.0], None),
                (
                    [
                        0.5 - b,
                        1.0 - b * 3.0,
                        -b * 2.0,
                        0.5 + b,
                        1.0 - b,
                        1.0 + b * 2.0,
                    ],
                    None,
                ),
                (
                    [
                        0.5 - b,
                        0.5 - b * 3.0,
                        -b * 2.0,
                        0.5 + b,
                        0.5 - b,
                        1.0 + b * 2.0,
                    ],
                    None,
                ),
            ]
        }
        21 => {
            let w = 0.0625;
            vec![
                ([0.5 - w, 0.3, 0.0, 0.5 + w, 1.0, w * 2.0], None),
                ([0.5 - w, 0.3, 1.0 - w * 2.0, 0.5 + w, 1.0, 1.0], None),
                ([0.5 - w, 0.5, 0.0, 0.5 + w, 1.0 - w, 1.0], None),
            ]
        }
        32 => vec![
            ([0.0, 0.0, 0.3125, 1.0, 0.8125, 0.6875], None),
            ([0.25, 0.0, 0.25, 0.75, 1.0, 0.75], None),
        ],
        34 => vec![
            ([0.125, 0.0, 0.125, 0.875, 0.1875, 0.875], Some("obsidian")),
            (
                [0.1875, 0.1875, 0.1875, 0.8125, 0.875, 0.8125],
                Some("beacon"),
            ),
            (FULL, Some("glass")),
        ],
        13 => one([px(1.0), 0.0, px(1.0), px(15.0), 1.0, px(15.0)]),
        22 => one([px(1.0), 0.0, px(1.0), px(15.0), px(14.0), px(15.0)]),
        27 => one([px(1.0), 0.0, px(1.0), px(15.0), 1.0, px(15.0)]),
        35 => one([px(2.0), 0.0, 0.0, px(14.0), 1.0, 1.0]),
        _ => one(match def.name {
            "stone_slab" | "wooden_slab" => [0.0, 0.0, 0.0, 1.0, 0.5, 1.0],
            "snow_layer" => [0.0, 0.0, 0.0, 1.0, 0.125, 1.0],
            "carpet" => [0.0, 0.0, 0.0, 1.0, px(1.0), 1.0],
            "farmland" => [0.0, 0.0, 0.0, 1.0, px(15.0), 1.0],
            "enchanting_table" => [0.0, 0.0, 0.0, 1.0, 0.75, 1.0],
            "end_portal_frame" => [0.0, 0.0, 0.0, 1.0, px(13.0), 1.0],
            "daylight_detector" => [0.0, 0.0, 0.0, 1.0, 0.375, 1.0],
            "stone_pressure_plate"
            | "wooden_pressure_plate"
            | "light_weighted_pressure_plate"
            | "heavy_weighted_pressure_plate" => [0.0, 0.375, 0.0, 1.0, 0.625, 1.0],
            "stone_button" | "wooden_button" => [0.3125, 0.375, 0.375, 0.6875, 0.625, 0.625],
            "trapdoor" => [0.0, 0.5 - 0.09375, 0.0, 1.0, 0.5 + 0.09375, 1.0],
            _ => FULL,
        }),
    }
}

/// The vertices of face `side` of box `b` with their texture coordinates
/// within the icon, in `RenderBlocks.renderFace*` order.
pub(crate) fn face(b: Bounds, side: usize) -> ([Vec3; 4], [[f32; 2]; 4]) {
    let [x0, y0, z0, x1, y1, z1] = b;
    let v = |x, y, z| Vec3::new(x, y, z);
    let (p, uv): ([Vec3; 4], [[f32; 2]; 4]) = match side {
        0 => (
            [v(x0, y0, z1), v(x0, y0, z0), v(x1, y0, z0), v(x1, y0, z1)],
            [[x0, z1], [x0, z0], [x1, z0], [x1, z1]],
        ),
        1 => (
            [v(x1, y1, z1), v(x1, y1, z0), v(x0, y1, z0), v(x0, y1, z1)],
            [[x1, z1], [x1, z0], [x0, z0], [x0, z1]],
        ),
        2 => (
            [v(x0, y1, z0), v(x1, y1, z0), v(x1, y0, z0), v(x0, y0, z0)],
            [
                [1.0 - x0, 1.0 - y1],
                [1.0 - x1, 1.0 - y1],
                [1.0 - x1, 1.0 - y0],
                [1.0 - x0, 1.0 - y0],
            ],
        ),
        3 => (
            [v(x0, y1, z1), v(x0, y0, z1), v(x1, y0, z1), v(x1, y1, z1)],
            [
                [x0, 1.0 - y1],
                [x0, 1.0 - y0],
                [x1, 1.0 - y0],
                [x1, 1.0 - y1],
            ],
        ),
        4 => (
            [v(x0, y1, z1), v(x0, y1, z0), v(x0, y0, z0), v(x0, y0, z1)],
            [
                [z1, 1.0 - y1],
                [z0, 1.0 - y1],
                [z0, 1.0 - y0],
                [z1, 1.0 - y0],
            ],
        ),
        _ => (
            [v(x1, y0, z1), v(x1, y0, z0), v(x1, y1, z0), v(x1, y1, z1)],
            [
                [1.0 - z1, 1.0 - y0],
                [1.0 - z0, 1.0 - y0],
                [1.0 - z0, 1.0 - y1],
                [1.0 - z1, 1.0 - y1],
            ],
        ),
    };
    (p, uv)
}

pub(crate) const NORMALS: [Vec3; 6] = [
    Vec3::NEG_Y,
    Vec3::Y,
    Vec3::NEG_Z,
    Vec3::Z,
    Vec3::NEG_X,
    Vec3::X,
];

/// `RenderHelper.enableGUIStandardItemLighting`: the two item lights in
/// eye space (set under `glRotatef(-30, 0,1,0)` and `glRotatef(165, 1,0,0)`).
fn gui_lights() -> [Vec3; 2] {
    let m =
        Mat3::from_rotation_y((-30f32).to_radians()) * Mat3::from_rotation_x(165f32.to_radians());
    [
        m * Vec3::new(0.2, 1.0, -0.7).normalize(),
        m * Vec3::new(-0.2, 1.0, 0.7).normalize(),
    ]
}

/// Fixed-function lighting for a face: 0.4 ambient + 0.6 per light.
fn brightness(n: Vec3, lights: &[Vec3; 2]) -> f32 {
    let d: f32 = lights.iter().map(|l| n.dot(*l).max(0.0)).sum();
    (0.4 + 0.6 * d).min(1.0)
}

/// `renderItemIntoGUI`'s transform for a block at slot position (x, y),
/// up to `renderBlockAsItem`.
fn slot_block_transform(l: &mut DrawList, x: f32, y: f32) {
    l.translate(x - 2.0, y + 3.0, -3.0);
    l.scale(10.0, 10.0, 10.0);
    l.translate(1.0, 0.5, 1.0);
    l.scale(1.0, 1.0, -1.0);
    l.rotate(210.0, 1.0, 0.0, 0.0);
    l.rotate(45.0, 0.0, 1.0, 0.0);
    l.rotate(-90.0, 0.0, 1.0, 0.0);
}

/// `renderBlockAsItem` for a chest (render type 22) in a slot: the model
/// `TileEntityRendererChestHelper` has its tile entity's renderer draw
/// (shut, unturned) in the chest's `texture`, its faces culled and sorted
/// like a block's.
fn render_chest(l: &mut DrawList, texture: TextureId, x: f32, y: f32) {
    l.push();
    slot_block_transform(l, x, y);
    l.rotate(90.0, 0.0, 1.0, 0.0);
    l.translate(-0.5, -0.5, -0.5);
    // TileEntityChestRenderer at the origin: translate(0, 1, 1) and
    // scale(1, −1, −1); meta 0 turns it no further.
    let local = Mat4::from_translation(Vec3::new(0.0, 1.0, 1.0))
        * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0));
    let m = l.matrix();
    let normal_m = Mat3::from_mat4(m).inverse().transpose();
    let lights = gui_lights();
    let mut faces: Vec<_> = ModelChest::new()
        .faces(local)
        .into_iter()
        .filter_map(|f| {
            let n = (normal_m * f.normal).normalize_or_zero();
            if n.z <= 0.0 {
                return None;
            }
            let centre = (f.pos[0] + f.pos[1] + f.pos[2] + f.pos[3]) / 4.0;
            let k = brightness(n, &lights);
            Some((m.transform_point3(centre).z, f.pos, f.uv, [k, k, k, 1.0]))
        })
        .collect();
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    l.bind(texture);
    for (_, p, uv, color) in faces {
        l.quad3(p, uv, [color; 4]);
    }
    l.pop();
}

/// Draw `def` as an inventory block at slot position (x, y).
fn render_block(l: &mut DrawList, icons: &ItemIcons, def: &BlockDef, meta: u8, x: f32, y: f32) {
    // renderBlockAsItem: dispensers, droppers and furnaces show their front.
    let meta = if matches!(def.name, "dispenser" | "dropper" | "furnace") {
        3
    } else {
        meta
    };
    let full_path = matches!(def.render_type, 0 | 31 | 39 | 16 | 26);
    l.push();
    slot_block_transform(l, x, y);
    if full_path {
        l.rotate(90.0, 0.0, 1.0, 0.0);
    }
    l.translate(-0.5, -0.5, -0.5);
    let m = l.matrix();
    let normal_m = Mat3::from_mat4(m).inverse().transpose();
    let lights = gui_lights();
    let grass = def.name == "grass";
    // The whole block takes getRenderColor (grass only on its top).
    let block_tint = if grass {
        0xFFFFFF
    } else {
        icons.tint(tint_for(def, meta, 2))
    };
    let mut faces = Vec::new();
    for (b, other) in item_boxes(def) {
        let other = other.and_then(mc_render::block_by_name);
        for (side, normal) in NORMALS.iter().enumerate() {
            let n = (normal_m * *normal).normalize_or_zero();
            if n.z <= 0.0 {
                continue;
            }
            let icon = match other {
                Some(o) => block_icon(o, 0, side as u8),
                None if full_path => block_icon(def, meta, side as u8),
                None => block_icon(def, 0, side as u8),
            };
            let Some(uvr) = icon.and_then(|i| icons.uv(i)) else {
                continue;
            };
            let (p, t) = face(b, side);
            let centre = (p[0] + p[1] + p[2] + p[3]) / 4.0;
            let depth = m.transform_point3(centre).z;
            let tint = if grass && side == 1 {
                icons.tint(Tint::Grass)
            } else {
                block_tint
            };
            let k = brightness(n, &lights);
            let c = argb(0xFF00_0000 | tint);
            let color = [c[0] * k, c[1] * k, c[2] * k, 1.0];
            let uv = t.map(|[u, v]| {
                [
                    uvr[0] + (uvr[2] - uvr[0]) * u.clamp(0.0, 1.0),
                    uvr[1] + (uvr[3] - uvr[1]) * v.clamp(0.0, 1.0),
                ]
            });
            faces.push((depth, p, uv, color));
        }
    }
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    l.bind(icons.texture);
    for (_, p, uv, color) in faces {
        l.quad3(p, uv, [color; 4]);
    }
    l.pop();
}

/// `ItemDye.field_150921_b`: dye texture names by damage.
const DYE_TEXTURES: [&str; 16] = [
    "black",
    "red",
    "green",
    "brown",
    "blue",
    "purple",
    "cyan",
    "silver",
    "gray",
    "pink",
    "lime",
    "yellow",
    "light_blue",
    "magenta",
    "orange",
    "white",
];

/// `ItemArmor.getColor` with no `display.color` tag (leather's brown).
const LEATHER: u32 = 0xA06540;

/// The item-texture passes of a non-block icon (`getIconFromDamage`,
/// `getIconFromDamageForRenderPass`, `getColorFromItemStack`).
pub(crate) fn item_passes(item: &ItemDef, stack: &ItemStack) -> Vec<(String, u32)> {
    let d = stack.damage;
    let base = item.texture.unwrap_or(item.name).to_string();
    let color = stack
        .tag
        .as_ref()
        .and_then(|t| t.get_compound("display"))
        .and_then(|t| t.get_int("color"));
    match item.class {
        "ItemDye" => vec![(
            format!("dye_powder_{}", DYE_TEXTURES[d.clamp(0, 15) as usize]),
            0xFFFFFF,
        )],
        "ItemCoal" if d == 1 => vec![("charcoal".into(), 0xFFFFFF)],
        "ItemBow" => vec![("bow_standby".into(), 0xFFFFFF)],
        "ItemFishingRod" => vec![("fishing_rod_uncast".into(), 0xFFFFFF)],
        "ItemFishFood" => {
            let kind = ["cod", "salmon", "clownfish", "pufferfish"][d.clamp(0, 3) as usize];
            let cooked = item.name == "cooked_fished" && d <= 1;
            vec![(
                format!("fish_{kind}_{}", if cooked { "cooked" } else { "raw" }),
                0xFFFFFF,
            )]
        }
        "ItemSkull" => vec![(
            format!(
                "skull_{}",
                ["skeleton", "wither", "zombie", "steve", "creeper"][d.clamp(0, 4) as usize]
            ),
            0xFFFFFF,
        )],
        "ItemPotion" => {
            // Pass 0 is the liquid overlay in the damage value's colour,
            // pass 1 the bottle (getIconFromDamageForRenderPass).
            let bottle = if potion::is_splash(d) {
                "potion_bottle_splash"
            } else {
                "potion_bottle_drinkable"
            };
            vec![
                ("potion_overlay".into(), potion::color(stack, 0)),
                (bottle.into(), potion::color(stack, 1)),
            ]
        }
        "ItemArmor" if base.starts_with("leather_") => vec![
            (base.clone(), color.map_or(LEATHER, |c| c as u32 & 0xFFFFFF)),
            (format!("{base}_overlay"), 0xFFFFFF),
        ],
        "ItemMonsterPlacer" => {
            // getColorFromItemStack: the egg's two entity colours.
            let (a, b) =
                mc_item::creative::spawn_egg_colors(stack.damage).unwrap_or((0xFFFFFF, 0xFFFFFF));
            vec![("spawn_egg".into(), a), ("spawn_egg_overlay".into(), b)]
        }
        _ => vec![(base, 0xFFFFFF)],
    }
}

/// The flat atlas icon of a block item that is not drawn in 3D
/// (`ItemBlock.getIconFromDamage` and its subclasses).
pub(crate) fn flat_block_icon(item: &ItemDef, def: &BlockDef, meta: u8) -> Option<String> {
    if def.name == "double_plant" {
        const NAMES: [&str; 6] = ["sunflower", "syringa", "grass", "fern", "rose", "paeonia"];
        let m = (meta as usize).min(5);
        return Some(if m == 0 {
            "double_plant_sunflower_front".into()
        } else {
            format!("double_plant_{}_top", NAMES[m])
        });
    }
    let side = if item.class == "ItemBlock" { 1 } else { 2 };
    block_icon(def, meta, side).map(str::to_string)
}

/// `renderItemAndEffectIntoGUI`: the stack's icon, then the enchantment
/// glint over a glinting stack.
pub fn render_item(l: &mut DrawList, ctx: &mut Ctx, stack: &ItemStack, x: f32, y: f32) {
    let item = stack.item;
    let meta = stack.damage.clamp(0, 15) as u8;
    let saved = l.color();
    if let (Some(def), Some(icons)) = (item.block_def(), ctx.items) {
        // getItemSpriteNumber: blocks with an item icon (the hopper) use
        // the items texture.
        if def.name != "hopper" {
            // A block drawn in 3D never glints: the glint's quad lies at
            // `zLevel`, which the `GL_EQUAL` depth test finds nowhere on
            // the turned block.
            if def.render_type == 22 {
                let path = crate::render::tile_entity::chest_texture(def.name, false);
                let (texture, _, _) = ctx.texture_sized(path);
                render_chest(l, texture, x, y);
                l.set_color(saved[0], saved[1], saved[2], saved[3]);
                return;
            }
            if render_in_3d(def.render_type) {
                render_block(l, &icons, def, meta, x, y);
                l.set_color(saved[0], saved[1], saved[2], saved[3]);
                return;
            }
            if let Some(uv) = flat_block_icon(item, def, meta).and_then(|i| icons.uv(&i)) {
                let color = icons.tint(tint_for(def, meta, 2));
                let glint = inventory_glint(ctx, stack, color);
                let state = begin_icons(l, glint.is_some(), x, y);
                let c = argb(0xFF00_0000 | color);
                l.bind(icons.texture);
                l.set_color(c[0], c[1], c[2], 1.0);
                l.textured(x, y, 16.0, 16.0, uv[0], uv[1], uv[2], uv[3]);
                if let Some(g) = glint {
                    render_glint(l, ctx, g, false, x, y);
                }
                end_icons(l, state);
                l.set_color(saved[0], saved[1], saved[2], saved[3]);
                return;
            }
        }
    }
    let passes = if item.block.is_some() {
        vec![(item.name.to_string(), 0xFFFFFF)]
    } else {
        item_passes(item, stack)
    };
    // requiresMultipleRenderPasses
    let multi_pass = passes.len() > 1;
    let glint = passes
        .first()
        .and_then(|&(_, color)| inventory_glint(ctx, stack, color));
    let state = begin_icons(l, glint.is_some(), x, y);
    for (name, color) in passes {
        let resource = format!("minecraft/textures/items/{name}.png");
        let (tex, w, h) = ctx.texture_sized(&resource);
        // Animated icons (compass, clock) are vertical strips: the frame
        // they are on.
        let [u0, v0, u1, v1] = ctx.textures.frame_uv(&resource, w, h);
        let c = argb(0xFF00_0000 | color);
        l.bind(tex);
        l.set_color(c[0], c[1], c[2], 1.0);
        l.textured(x, y, 16.0, 16.0, u0, v0, u1, v1);
    }
    if let Some(g) = glint {
        render_glint(l, ctx, g, multi_pass, x, y);
    }
    end_icons(l, state);
    l.set_color(saved[0], saved[1], saved[2], saved[3]);
}

/// The glint over `stack` in a slot, when it glints (`hasEffect`) and the
/// Enchantment Glint mod draws it there; `color` is its first pass's.
fn inventory_glint(ctx: &Ctx, stack: &ItemStack, color: u32) -> Option<InventoryGlint> {
    if !tooltip::has_effect(stack) {
        return None;
    }
    ctx.cb.glint().inventory(color)
}

/// The state the icons of a flat item are drawn in: blended with
/// `OpenGlHelper.glBlendFunc(770, 771, 1, 0)`, which writes their alpha.
/// Before the icons of a glinting stack the slot's alpha is cleared (as
/// `renderItemIntoGUI` clears it for a multi-pass item), so the glint adds
/// only over the icons. Returns the caller's blend and alpha mask.
fn begin_icons(l: &mut DrawList, glints: bool, x: f32, y: f32) -> (Blend, bool) {
    let state = (l.blend(), l.write_alpha());
    if glints {
        let alpha_test = l.alpha_test();
        l.set_write_alpha(true);
        l.set_alpha_test(false);
        l.set_blend(Blend::ClearAlpha);
        l.rect(x - 2.0, y - 2.0, x + 18.0, y + 18.0, 0xFFFF_FFFF);
        l.set_alpha_test(alpha_test);
    }
    l.set_blend(Blend::Alpha);
    state
}

fn end_icons(l: &mut DrawList, (blend, write_alpha): (Blend, bool)) {
    l.set_blend(blend);
    l.set_write_alpha(write_alpha);
}

/// `RenderItem.renderGlint` as `renderItemAndEffectIntoGUI` draws it: two
/// layers of the glint texture scrolling across the slot (or the icon,
/// with "To Border"), added where the icons left alpha, or with Shiny Pots
/// where they did not.
fn render_glint(
    l: &mut DrawList,
    ctx: &mut Ctx,
    g: InventoryGlint,
    multi_pass: bool,
    x: f32,
    y: f32,
) {
    let (texture, _, _) = ctx.texture_sized(glint::TEXTURE);
    let alpha_test = l.alpha_test();
    l.bind(texture);
    l.set_alpha_test(true);
    l.set_color(g.color[0], g.color[1], g.color[2], 1.0);
    let (gx, gy, size) = if g.entire_slot {
        (x - 2.0, y - 2.0, 20.0)
    } else {
        (x, y, 16.0)
    };
    // Each layer leaves the alpha it covered 0 (the blend's alpha factors
    // are 0, 0), so without Shiny Pots only the first one shows. With it,
    // the first fills the slot around a multi-pass item's icons and the
    // second the whole quad. Over a single-pass item vanilla's depth test
    // keeps both to the icon, where the first adds nothing (but through
    // translucent texels) and the second all of itself: that second layer
    // is what is drawn.
    let (blend, layers): (Blend, &[usize]) = match (g.shiny, multi_pass) {
        (false, _) => (Blend::DstAlphaAdd, &[0, 1]),
        (true, true) => (Blend::InvDstAlphaAdd, &[0, 1]),
        (true, false) => (Blend::DstAlphaAdd, &[1]),
    };
    l.set_blend(blend);
    for &layer in layers {
        let (p, uv) = glint_layer(layer, ctx.now, gx, gy, size, size);
        l.quad(p, uv, [[1.0; 4]; 4]);
    }
    l.set_alpha_test(alpha_test);
}

/// One layer of `renderGlint` over (x, y, w, h): its quad and texture
/// coordinates, a 256th of the texture per unit, sheared, and scrolling
/// with `Minecraft.getSystemTime` (`now_ms`).
pub fn glint_layer(
    layer: usize,
    now_ms: i64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> ([[f32; 2]; 4], [[f32; 2]; 4]) {
    let period = 3000 + layer as i64 * 1873;
    let scroll = now_ms.rem_euclid(period) as f32 / (3000.0 + (layer * 1873) as f32) * 256.0;
    let shear = if layer == 1 { -1.0 } else { 4.0 };
    let k = 0.003_906_25f32;
    (
        [[x, y + h], [x + w, y + h], [x + w, y], [x, y]],
        [
            [(scroll + h * shear) * k, h * k],
            [(scroll + w + h * shear) * k, h * k],
            [(scroll + w) * k, 0.0],
            [scroll * k, 0.0],
        ],
    )
}

/// `renderItemOverlayIntoGUI`: the stack size and the durability bar.
pub fn render_overlay(l: &mut DrawList, ctx: &Ctx, stack: &ItemStack, x: f32, y: f32) {
    render_overlay_text(l, ctx, stack, x, y, None);
}

/// `renderItemOverlayIntoGUI` with its count text: `text` replaces the
/// count, and shows even for a single item.
pub fn render_overlay_text(
    l: &mut DrawList,
    ctx: &Ctx,
    stack: &ItemStack,
    x: f32,
    y: f32,
    text: Option<&str>,
) {
    let font = &ctx.fonts.vanilla;
    if stack.size > 1 || text.is_some() {
        let s = text.map_or_else(|| stack.size.to_string(), str::to_string);
        let w = font.string_width(&s) as f32;
        font.draw_with_shadow(l, &s, x + 19.0 - 2.0 - w, y + 6.0 + 3.0, 0xFFFFFF);
    }
    if stack.is_damaged() {
        let max = stack.item.max_damage as f64;
        let d = stack.damage as f64;
        let len = (13.0 - d * 13.0 / max).round() as f32;
        let g = (255.0 - d * 255.0 / max).round() as u32;
        let bar = ((255 - g) << 16) | (g << 8);
        let back = (((255 - g) / 4) << 16) | 0x3F00;
        let (bx, by) = (x + 2.0, y + 13.0);
        l.rect(bx, by, bx + 13.0, by + 2.0, 0xFF00_0000);
        l.rect(bx, by, bx + 12.0, by + 1.0, 0xFF00_0000 | back);
        l.rect(bx, by, bx + len, by + 1.0, 0xFF00_0000 | bar);
    }
}

/// `ItemStack.getDisplayName`: the custom name, else the item's own name
/// for the stack.
pub fn display_name(ctx: &Ctx, stack: &ItemStack) -> String {
    tooltip::display_name(stack, ctx.i18n)
}

/// `GlobalSettings.SHOW_MODIFIERS`: CheatBreaker draws the attribute
/// lines of tooltips unless the console turns them off.
pub const SHOW_MODIFIERS: bool = true;

/// `GuiScreen.renderToolTip`'s lines: `ItemStack.getTooltip` with the first
/// line in the stack's rarity colour and the rest gray.
pub fn tooltip_lines(ctx: &Ctx, stack: &ItemStack) -> Vec<String> {
    let lines = tooltip::tooltip(
        stack,
        ctx.i18n,
        ctx.settings.advanced_item_tooltips,
        SHOW_MODIFIERS,
    );
    tooltip::colored_tooltip(stack, lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_lights_brighten_the_top_most() {
        let lights = gui_lights();
        // The faces an inventory block shows, in eye space after the item
        // rotation (the matrix is orthonormal, so normals transform by it).
        let m = Mat3::from_diagonal(Vec3::new(1.0, 1.0, -1.0))
            * Mat3::from_rotation_x(210f32.to_radians())
            * Mat3::from_rotation_y(45f32.to_radians());
        let visible: Vec<(usize, f32)> = NORMALS
            .iter()
            .enumerate()
            .map(|(i, n)| (i, (m * *n).normalize()))
            .filter(|(_, n)| n.z > 0.0)
            .map(|(i, n)| (i, brightness(n, &lights)))
            .collect();
        assert_eq!(visible.len(), 3, "a top and two sides");
        let top = visible
            .iter()
            .find(|(i, _)| *i == 1)
            .expect("top visible")
            .1;
        assert!(visible.iter().all(|&(_, b)| b <= top));
    }

    #[test]
    fn glint_layers_slide_and_shear_as_render_glint() {
        let (p, uv) = glint_layer(0, 1500, 10.0, 20.0, 16.0, 16.0);
        assert_eq!(p, [[10.0, 36.0], [26.0, 36.0], [26.0, 20.0], [10.0, 20.0]]);
        // Halfway through 3 s the texture has slid 128 of its 256 units;
        // the bottom edge is sheared 4 units along per unit down.
        let k = 1.0 / 256.0;
        assert_eq!(
            uv,
            [
                [192.0 * k, 16.0 * k],
                [208.0 * k, 16.0 * k],
                [144.0 * k, 0.0],
                [128.0 * k, 0.0]
            ]
        );
        // The second layer takes 4.873 s and leans the other way.
        let (_, uv) = glint_layer(1, 4873 * 3, 0.0, 0.0, 20.0, 20.0);
        assert_eq!(uv[3], [0.0, 0.0]);
        assert_eq!(uv[0], [-20.0 * k, 20.0 * k]);
    }

    #[test]
    fn variant_textures() {
        let dye = mc_item::item_by_name("dye").unwrap();
        let s = ItemStack::new(dye, 1, 4);
        assert_eq!(item_passes(dye, &s)[0].0, "dye_powder_blue");
        let cap = mc_item::item_by_name("leather_helmet").unwrap();
        let s = ItemStack::new(cap, 1, 0);
        let p = item_passes(cap, &s);
        assert_eq!(p[0], ("leather_helmet".to_string(), LEATHER));
        assert_eq!(p[1].0, "leather_helmet_overlay");
        assert!(render_in_3d(0) && !render_in_3d(1));
    }

    #[test]
    fn potions_take_their_liquid_colour() {
        let bottle = mc_item::item_by_name("potion").unwrap();
        // Splash Potion of Healing II and a plain water bottle.
        let heal = ItemStack::new(bottle, 1, 16421);
        assert_eq!(
            item_passes(bottle, &heal),
            vec![
                ("potion_overlay".to_string(), 16262179),
                ("potion_bottle_splash".to_string(), 0xFFFFFF)
            ]
        );
        let water = ItemStack::new(bottle, 1, 0);
        assert_eq!(item_passes(bottle, &water)[0].1, 0x385DC6);
        assert_eq!(item_passes(bottle, &water)[1].0, "potion_bottle_drinkable");
    }
}
