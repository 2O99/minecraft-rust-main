//! `Block.getIcon(side, meta)` — which texture each face of a block uses.
//!
//! Ported from the `getIcon` / `registerBlockIcons` pair of each block class.
//! Names are file stems under `assets/minecraft/textures/blocks`. Blocks
//! whose icon is not listed here use `BlockDef::texture`, which is what
//! vanilla's base `Block.registerBlockIcons` loads.
//!
//! Sides: 0 bottom, 1 top, 2 north (−Z), 3 south (+Z), 4 west (−X), 5 east (+X).

use mc_world::block::BlockDef;

/// Dye colour names in metadata order (`BlockColored`: `~meta & 15` indexes
/// `ItemDye.field_150921_b`, which reverses the dye order back to this).
pub const COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "silver",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

fn pick<const N: usize>(names: &[&'static str; N], i: u8) -> &'static str {
    names.get(i as usize).copied().unwrap_or(names[0])
}

macro_rules! colored {
    ($prefix:literal) => {{
        const T: [&str; 16] = [
            concat!($prefix, "white"),
            concat!($prefix, "orange"),
            concat!($prefix, "magenta"),
            concat!($prefix, "light_blue"),
            concat!($prefix, "yellow"),
            concat!($prefix, "lime"),
            concat!($prefix, "pink"),
            concat!($prefix, "gray"),
            concat!($prefix, "silver"),
            concat!($prefix, "cyan"),
            concat!($prefix, "purple"),
            concat!($prefix, "blue"),
            concat!($prefix, "brown"),
            concat!($prefix, "green"),
            concat!($prefix, "red"),
            concat!($prefix, "black"),
        ];
        T
    }};
}

const WOOL: [&str; 16] = colored!("wool_colored_");
const CLAY: [&str; 16] = colored!("hardened_clay_stained_");
const GLASS: [&str; 16] = colored!("glass_");
const PLANKS: [&str; 6] = [
    "planks_oak",
    "planks_spruce",
    "planks_birch",
    "planks_jungle",
    "planks_acacia",
    "planks_big_oak",
];
const LOG_SIDE: [&str; 6] = [
    "log_oak",
    "log_spruce",
    "log_birch",
    "log_jungle",
    "log_acacia",
    "log_big_oak",
];
const LOG_TOP: [&str; 6] = [
    "log_oak_top",
    "log_spruce_top",
    "log_birch_top",
    "log_jungle_top",
    "log_acacia_top",
    "log_big_oak_top",
];
const LEAVES: [&str; 6] = [
    "leaves_oak",
    "leaves_spruce",
    "leaves_birch",
    "leaves_jungle",
    "leaves_acacia",
    "leaves_big_oak",
];
/// `BlockOldLeaf` / `BlockNewLeaf`'s textures for fast graphics.
const LEAVES_OPAQUE: [&str; 6] = [
    "leaves_oak_opaque",
    "leaves_spruce_opaque",
    "leaves_birch_opaque",
    "leaves_jungle_opaque",
    "leaves_acacia_opaque",
    "leaves_big_oak_opaque",
];

/// `BlockNewLeaf.getIcon`: big oak for type 1, acacia otherwise.
fn new_leaf(meta: u8) -> u8 {
    if meta & 3 == 1 { 5 } else { 4 }
}

/// The texture of `leaves` and `leaves2` under fast graphics
/// (`BlockLeaves.setGraphicsLevel(false)`), or `None` for other blocks.
pub fn leaves_opaque_icon(def: &BlockDef, meta: u8) -> Option<&'static str> {
    match def.name {
        "leaves" => Some(pick(&LEAVES_OPAQUE, meta & 3)),
        "leaves2" => Some(pick(&LEAVES_OPAQUE, new_leaf(meta))),
        _ => None,
    }
}
const SAPLING: [&str; 6] = [
    "sapling_oak",
    "sapling_spruce",
    "sapling_birch",
    "sapling_jungle",
    "sapling_acacia",
    "sapling_roofed_oak",
];
const RED_FLOWER: [&str; 9] = [
    "flower_rose",
    "flower_blue_orchid",
    "flower_allium",
    "flower_houstonia",
    "flower_tulip_red",
    "flower_tulip_orange",
    "flower_tulip_white",
    "flower_tulip_pink",
    "flower_oxeye_daisy",
];
const SANDSTONE_SIDE: [&str; 3] = ["sandstone_normal", "sandstone_carved", "sandstone_smooth"];
const STONEBRICK: [&str; 4] = [
    "stonebrick",
    "stonebrick_mossy",
    "stonebrick_cracked",
    "stonebrick_carved",
];
const DOUBLE_PLANT_TOP: [&str; 6] = [
    "double_plant_sunflower_front",
    "double_plant_syringa_top",
    "double_plant_grass_top",
    "double_plant_fern_top",
    "double_plant_rose_top",
    "double_plant_paeonia_top",
];
const DOUBLE_PLANT_BOTTOM: [&str; 6] = [
    "double_plant_sunflower_bottom",
    "double_plant_syringa_bottom",
    "double_plant_grass_bottom",
    "double_plant_fern_bottom",
    "double_plant_rose_bottom",
    "double_plant_paeonia_bottom",
];

/// `BlockRotatedPillar.getIcon`: `meta & 12` is the axis, `meta & 3` the type.
fn pillar(side: u8, meta: u8, top: &'static str, sides: &'static str) -> &'static str {
    let axis = meta & 12;
    let end = match axis {
        0 => side <= 1,
        4 => side == 4 || side == 5,
        8 => side == 2 || side == 3,
        _ => false,
    };
    if end { top } else { sides }
}

/// `BlockStoneSlab.getIcon` texture for slab type `t` (0–7).
fn stone_slab(side: u8, t: u8) -> &'static str {
    match t {
        0 => {
            if side <= 1 {
                "stone_slab_top"
            } else {
                "stone_slab_side"
            }
        }
        1 => sandstone(side, 0),
        2 => "planks_oak",
        3 => "cobblestone",
        4 => "brick",
        5 => "stonebrick",
        6 => "nether_brick",
        _ => quartz(side, 0),
    }
}

/// `BlockSandStone.getIcon`.
fn sandstone(side: u8, meta: u8) -> &'static str {
    if side == 1 || (side == 0 && (meta == 1 || meta == 2)) {
        "sandstone_top"
    } else if side == 0 {
        "sandstone_bottom"
    } else {
        pick(&SANDSTONE_SIDE, meta)
    }
}

/// `BlockQuartz.getIcon`.
fn quartz(side: u8, meta: u8) -> &'static str {
    match meta {
        2 if side <= 1 => "quartz_block_lines_top",
        3 if side == 4 || side == 5 => "quartz_block_lines_top",
        4 if side == 2 || side == 3 => "quartz_block_lines_top",
        2..=4 => "quartz_block_lines",
        1 if side <= 1 => "quartz_block_chiseled_top",
        1 => "quartz_block_chiseled",
        _ if side == 1 => "quartz_block_top",
        _ if side == 0 => "quartz_block_bottom",
        _ => "quartz_block_side",
    }
}

/// The texture for one face of a block, or `None` for blocks that
/// `RenderBlocks` does not draw (render type −1).
pub fn block_icon(def: &BlockDef, meta: u8, side: u8) -> Option<&'static str> {
    if def.render_type < 0 {
        return None;
    }
    let top = side == 1;
    let bottom = side == 0;
    let ends = side <= 1;
    Some(match def.name {
        "grass" => {
            if top {
                "grass_top"
            } else if bottom {
                "dirt"
            } else {
                "grass_side"
            }
        }
        "dirt" => match (meta, side) {
            (2, 1) => "dirt_podzol_top",
            (2, 0) => "dirt",
            (2, _) => "dirt_podzol_side",
            _ => "dirt",
        },
        "mycelium" => {
            if top {
                "mycelium_top"
            } else if bottom {
                "dirt"
            } else {
                "mycelium_side"
            }
        }
        "sand" => {
            if meta == 1 {
                "red_sand"
            } else {
                "sand"
            }
        }
        "planks" | "wooden_slab" | "double_wooden_slab" => pick(&PLANKS, meta & 7),
        "log" => pillar(
            side,
            meta,
            pick(&LOG_TOP, meta & 3),
            pick(&LOG_SIDE, meta & 3),
        ),
        "log2" => pillar(
            side,
            meta,
            pick(&LOG_TOP, (meta & 3) + 4),
            pick(&LOG_SIDE, (meta & 3) + 4),
        ),
        "leaves" => pick(&LEAVES, meta & 3),
        "leaves2" => pick(&LEAVES, new_leaf(meta)),
        "sapling" => pick(&SAPLING, meta & 7),
        "tallgrass" => match meta {
            0 => "deadbush",
            2 => "fern",
            _ => "tallgrass",
        },
        "yellow_flower" => "flower_dandelion",
        "red_flower" => pick(&RED_FLOWER, meta),
        "double_plant" => {
            // Metadata ≥ 8 is the upper half; its type comes from the block
            // below, which needs world access — use the grass top as vanilla
            // does for an orphaned upper half.
            if meta & 8 != 0 {
                pick(&DOUBLE_PLANT_TOP, 2)
            } else {
                pick(&DOUBLE_PLANT_BOTTOM, meta & 7)
            }
        }
        "wool" | "carpet" => pick(&WOOL, meta & 15),
        "stained_hardened_clay" => pick(&CLAY, meta & 15),
        "stained_glass" => pick(&GLASS, meta & 15),
        "sandstone" => sandstone(side, meta),
        "stone_slab" | "double_stone_slab" => {
            let side = if def.name == "double_stone_slab" && meta & 8 != 0 {
                1
            } else {
                side
            };
            stone_slab(side, meta & 7)
        }
        "quartz_block" => quartz(side, meta),
        "stonebrick" => pick(&STONEBRICK, meta),
        "monster_egg" => match meta {
            1 => "cobblestone",
            2 => "stonebrick",
            3 => "stonebrick_mossy",
            4 => "stonebrick_cracked",
            5 => "stonebrick_carved",
            _ => "stone",
        },
        "cobblestone" | "cobblestone_wall" => {
            if def.name == "cobblestone_wall" && meta == 1 {
                "cobblestone_mossy"
            } else {
                "cobblestone"
            }
        }
        "brick_block" => "brick",
        "mossy_cobblestone" => "cobblestone_mossy",
        "furnace" | "lit_furnace" => {
            if ends {
                "furnace_top"
            } else if side == meta {
                if def.name == "lit_furnace" {
                    "furnace_front_on"
                } else {
                    "furnace_front_off"
                }
            } else {
                "furnace_side"
            }
        }
        "dispenser" | "dropper" => {
            let facing = meta & 7;
            let front_h = if def.name == "dispenser" {
                "dispenser_front_horizontal"
            } else {
                "dropper_front_horizontal"
            };
            let front_v = if def.name == "dispenser" {
                "dispenser_front_vertical"
            } else {
                "dropper_front_vertical"
            };
            if side == facing {
                if facing <= 1 { front_v } else { front_h }
            } else if facing <= 1 || ends {
                "furnace_top"
            } else {
                "furnace_side"
            }
        }
        "pumpkin" | "lit_pumpkin" => {
            let face = if def.name == "lit_pumpkin" {
                "pumpkin_face_on"
            } else {
                "pumpkin_face_off"
            };
            // BlockPumpkin: meta 2 → face north, 3 → east, 0 → south, 1 → west.
            let face_side = match meta & 3 {
                0 => 3,
                1 => 4,
                2 => 2,
                _ => 5,
            };
            if ends {
                "pumpkin_top"
            } else if side == face_side {
                face
            } else {
                "pumpkin_side"
            }
        }
        "melon_block" => {
            if ends {
                "melon_top"
            } else {
                "melon_side"
            }
        }
        "crafting_table" => match side {
            1 => "crafting_table_top",
            0 => "planks_oak",
            2 | 4 => "crafting_table_front",
            _ => "crafting_table_side",
        },
        "tnt" => match side {
            0 => "tnt_bottom",
            1 => "tnt_top",
            _ => "tnt_side",
        },
        "bookshelf" => {
            if ends {
                "planks_oak"
            } else {
                "bookshelf"
            }
        }
        "cactus" => match side {
            1 => "cactus_top",
            0 => "cactus_bottom",
            _ => "cactus_side",
        },
        "jukebox" => {
            if top {
                "jukebox_top"
            } else {
                "jukebox_side"
            }
        }
        "enchanting_table" => match side {
            0 => "enchanting_table_bottom",
            1 => "enchanting_table_top",
            _ => "enchanting_table_side",
        },
        "hay_block" => pillar(side, meta, "hay_block_top", "hay_block_side"),
        "farmland" => {
            if top {
                if meta > 0 {
                    "farmland_wet"
                } else {
                    "farmland_dry"
                }
            } else {
                "dirt"
            }
        }
        "snow_layer" | "snow" => "snow",
        "brown_mushroom_block" | "red_mushroom_block" => {
            let skin = if def.name == "brown_mushroom_block" {
                "mushroom_block_skin_brown"
            } else {
                "mushroom_block_skin_red"
            };
            match meta {
                10 if side > 1 => "mushroom_block_skin_stem",
                1..=9 if top => skin,
                1 if side == 4 || side == 2 => skin,
                2 if side == 2 => skin,
                3 if side == 2 || side == 5 => skin,
                4 if side == 4 => skin,
                6 if side == 5 => skin,
                7 if side == 3 || side == 4 => skin,
                8 if side == 3 => skin,
                9 if side == 3 || side == 5 => skin,
                14 => skin,
                15 if side > 1 => "mushroom_block_skin_stem",
                _ => "mushroom_block_inside",
            }
        }
        "piston" | "sticky_piston" => {
            let facing = meta & 7;
            if facing > 5 {
                "piston_top_normal"
            } else if side == facing {
                if meta & 8 != 0 {
                    "piston_inner"
                } else if def.name == "sticky_piston" {
                    "piston_top_sticky"
                } else {
                    "piston_top_normal"
                }
            } else if side == (facing ^ 1) {
                "piston_bottom"
            } else {
                "piston_side"
            }
        }
        // BlockPistonExtension: the head face shows the piston top, the
        // rest the side texture.
        "piston_head" => {
            if side == meta & 7 {
                if meta & 8 != 0 {
                    "piston_top_sticky"
                } else {
                    "piston_top_normal"
                }
            } else {
                "piston_side"
            }
        }
        "redstone_lamp" => "redstone_lamp_off",
        "lit_redstone_lamp" => "redstone_lamp_on",
        "lit_redstone_ore" => "redstone_ore",
        "redstone_wire" => "redstone_dust_cross",
        "noteblock" => "noteblock",
        "cake" => match side {
            1 => "cake_top",
            0 => "cake_bottom",
            4 if meta > 0 => "cake_inner",
            _ => "cake_side",
        },
        "water" | "flowing_water" => {
            if ends {
                "water_still"
            } else {
                "water_flow"
            }
        }
        "lava" | "flowing_lava" => {
            if ends {
                "lava_still"
            } else {
                "lava_flow"
            }
        }
        "fire" => "fire_layer_0",
        "wheat" => {
            const S: [&str; 8] = [
                "wheat_stage_0",
                "wheat_stage_1",
                "wheat_stage_2",
                "wheat_stage_3",
                "wheat_stage_4",
                "wheat_stage_5",
                "wheat_stage_6",
                "wheat_stage_7",
            ];
            pick(&S, meta & 7)
        }
        "carrots" | "potatoes" => {
            // BlockCarrot/BlockPotato: stages 0,0,1,1,2,2,2,3 over meta 0–7.
            let stage = match meta & 7 {
                0 | 1 => 0,
                2 | 3 => 1,
                4..=6 => 2,
                _ => 3,
            };
            const C: [&str; 4] = [
                "carrots_stage_0",
                "carrots_stage_1",
                "carrots_stage_2",
                "carrots_stage_3",
            ];
            const P: [&str; 4] = [
                "potatoes_stage_0",
                "potatoes_stage_1",
                "potatoes_stage_2",
                "potatoes_stage_3",
            ];
            if def.name == "carrots" {
                C[stage]
            } else {
                P[stage]
            }
        }
        "nether_wart" => {
            let stage = match meta & 3 {
                0 => 0,
                1 | 2 => 1,
                _ => 2,
            };
            [
                "nether_wart_stage_0",
                "nether_wart_stage_1",
                "nether_wart_stage_2",
            ][stage]
        }
        "pumpkin_stem" => "pumpkin_stem_disconnected",
        "melon_stem" => "melon_stem_disconnected",
        "wooden_door" | "iron_door" => {
            let base = if def.name == "wooden_door" {
                ["door_wood_lower", "door_wood_upper"]
            } else {
                ["door_iron_lower", "door_iron_upper"]
            };
            base[((meta & 8) != 0) as usize]
        }
        "glass_pane" => "glass",
        "stained_glass_pane" => pick(&GLASS, meta & 15),
        "end_portal_frame" => match side {
            1 => "endframe_top",
            0 => "end_stone",
            _ => "endframe_side",
        },
        "command_block" => "command_block",
        "anvil" => "anvil_base",
        "hopper" => "hopper_outside",
        "cauldron" => match side {
            1 => "cauldron_top",
            0 => "cauldron_bottom",
            _ => "cauldron_side",
        },
        "brewing_stand" => "brewing_stand",
        "daylight_detector" => {
            if top {
                "daylight_detector_top"
            } else {
                "daylight_detector_side"
            }
        }
        "golden_rail" => {
            if meta & 8 != 0 {
                "rail_golden_powered"
            } else {
                "rail_golden"
            }
        }
        "activator_rail" => {
            if meta & 8 != 0 {
                "rail_activator_powered"
            } else {
                "rail_activator"
            }
        }
        "detector_rail" => {
            if meta & 8 != 0 {
                "rail_detector_powered"
            } else {
                "rail_detector"
            }
        }
        "rail" => {
            if meta >= 6 {
                "rail_normal_turned"
            } else {
                "rail_normal"
            }
        }
        "unlit_redstone_torch" => "redstone_torch_off",
        "redstone_torch" => "redstone_torch_on",
        "unpowered_repeater" => "repeater_off",
        "powered_repeater" => "repeater_on",
        "unpowered_comparator" => "comparator_off",
        "powered_comparator" => "comparator_on",
        "tripwire_hook" => "trip_wire_source",
        "tripwire" => "trip_wire",
        "mob_spawner" => "mob_spawner",
        "beacon" => "beacon",
        "flower_pot" => "flower_pot",
        // BlockSkull.getIcon: soul sand's.
        "skull" => "soul_sand",
        "standing_sign" | "wall_sign" => "planks_oak",
        "chest" | "trapped_chest" => "planks_oak",
        "ender_chest" => "obsidian",
        "bed" => {
            if meta & 8 != 0 {
                if top { "bed_head_top" } else { "bed_head_side" }
            } else if top {
                "bed_feet_top"
            } else {
                "bed_feet_side"
            }
        }
        "stone_pressure_plate" => "stone",
        "wooden_pressure_plate" | "wooden_button" | "fence" | "fence_gate" | "oak_stairs" => {
            "planks_oak"
        }
        "spruce_stairs" => "planks_spruce",
        "birch_stairs" => "planks_birch",
        "jungle_stairs" => "planks_jungle",
        "acacia_stairs" => "planks_acacia",
        "dark_oak_stairs" => "planks_big_oak",
        "stone_stairs" => "cobblestone",
        "brick_stairs" => "brick",
        "stone_brick_stairs" => "stonebrick",
        "nether_brick_stairs" | "nether_brick_fence" => "nether_brick",
        "sandstone_stairs" => sandstone(side, 0),
        "quartz_stairs" => quartz(side, 0),
        "stone_button" => "stone",
        "light_weighted_pressure_plate" => "gold_block",
        "heavy_weighted_pressure_plate" => "iron_block",
        "trapdoor" => "trapdoor",
        "iron_bars" => "iron_bars",
        "ice" => "ice",
        "packed_ice" => "ice_packed",
        "end_stone" => "end_stone",
        "dragon_egg" => "dragon_egg",
        // `BlockCocoa.getCocoaIcon(age)`.
        "cocoa" => match (meta & 12) >> 2 {
            0 => "cocoa_stage_0",
            1 => "cocoa_stage_1",
            _ => "cocoa_stage_2",
        },
        "vine" => "vine",
        "waterlily" => "waterlily",
        "web" => "web",
        "reeds" => "reeds",
        "deadbush" => "deadbush",
        "ladder" => "ladder",
        "lever" => "lever",
        "torch" => "torch_on",
        "portal" => "portal",
        _ => def.texture,
    })
}

/// Every texture name [`block_icon`] can return, for building the atlas.
/// `destroy_stage_0` … `destroy_stage_9`: the block-damage overlay icons.
pub const DESTROY_STAGES: [&str; 10] = [
    "destroy_stage_0",
    "destroy_stage_1",
    "destroy_stage_2",
    "destroy_stage_3",
    "destroy_stage_4",
    "destroy_stage_5",
    "destroy_stage_6",
    "destroy_stage_7",
    "destroy_stage_8",
    "destroy_stage_9",
];

pub fn all_icon_names() -> Vec<&'static str> {
    let mut names = Vec::new();
    for def in mc_world::block::BLOCKS {
        for meta in 0..16u8 {
            for side in 0..6u8 {
                if let Some(n) = block_icon(def, meta, side) {
                    names.push(n);
                }
            }
        }
    }
    // Drawn by the mesher on top of block icons (fancy grass, snowed grass).
    names.extend(["grass_side_overlay", "grass_side_snowed"]);
    // Leaves under fast graphics.
    names.extend(LEAVES_OPAQUE);
    // Upper halves of double plants take their type from the block below,
    // which `block_icon` can't see; the item icons use them too.
    names.extend(DOUBLE_PLANT_TOP);
    // `RenderGlobal.registerDestroyBlockIcons` (the mining crack) and
    // `BlockFire`'s second layer (the burning overlay in first person).
    names.extend(DESTROY_STAGES);
    names.push("fire_layer_1");
    names.sort_unstable();
    names.dedup();
    names
}

/// `BlockColored`-style biome tint category of a face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    None,
    /// `ColorizerGrass` — grass tops, tall grass, ferns, double grass.
    Grass,
    /// `ColorizerFoliage` — leaves, vines.
    Foliage,
    /// Spruce leaves: `ColorizerFoliage.getFoliageColorPine` (0x619961).
    Pine,
    /// Birch leaves: `ColorizerFoliage.getFoliageColorBirch` (0x80A755).
    Birch,
    /// `BlockLiquid.colorMultiplier` for water: the biome's water colour.
    Water,
    /// Lily pads: fixed 0x208030.
    LilyPad,
    /// Melon / pumpkin stems: colour from growth stage.
    Stem,
}

/// Which tint applies to a face (`Block.colorMultiplier`).
///
/// Grass blocks tint only the top; their sides use the untinted
/// `grass_side` texture (the tinted overlay is drawn in fancy graphics and is
/// not yet implemented).
pub fn tint_for(def: &BlockDef, meta: u8, side: u8) -> Tint {
    match def.name {
        "grass" if side == 1 => Tint::Grass,
        "tallgrass" if meta != 0 => Tint::Grass,
        "double_plant" if matches!(meta & 7, 2 | 3) || meta & 8 != 0 => Tint::Grass,
        "leaves" => match meta & 3 {
            1 => Tint::Pine,
            2 => Tint::Birch,
            _ => Tint::Foliage,
        },
        "leaves2" | "vine" => Tint::Foliage,
        "water" | "flowing_water" => Tint::Water,
        "waterlily" => Tint::LilyPad,
        "pumpkin_stem" | "melon_stem" => Tint::Stem,
        _ => Tint::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_world::block::block_by_name;
    use std::path::Path;

    fn icon(name: &str, meta: u8, side: u8) -> &'static str {
        block_icon(block_by_name(name).unwrap(), meta, side).unwrap()
    }

    #[test]
    fn grass_uses_three_textures() {
        assert_eq!(icon("grass", 0, 1), "grass_top");
        assert_eq!(icon("grass", 0, 0), "dirt");
        assert_eq!(icon("grass", 0, 2), "grass_side");
    }

    #[test]
    fn logs_follow_axis_and_type() {
        assert_eq!(icon("log", 0, 1), "log_oak_top");
        assert_eq!(icon("log", 0, 2), "log_oak");
        assert_eq!(icon("log", 2, 3), "log_birch");
        assert_eq!(icon("log", 4 | 1, 5), "log_spruce_top", "east-west log");
        assert_eq!(icon("log", 4 | 1, 1), "log_spruce");
        assert_eq!(icon("log2", 1, 1), "log_big_oak_top");
    }

    #[test]
    fn colored_blocks_use_metadata() {
        assert_eq!(icon("wool", 0, 0), "wool_colored_white");
        assert_eq!(icon("wool", 14, 3), "wool_colored_red");
        assert_eq!(
            icon("stained_hardened_clay", 15, 1),
            "hardened_clay_stained_black"
        );
        assert_eq!(icon("stained_glass", 3, 1), "glass_light_blue");
    }

    #[test]
    fn slabs_and_sandstone() {
        assert_eq!(icon("stone_slab", 0, 1), "stone_slab_top");
        assert_eq!(icon("stone_slab", 0, 2), "stone_slab_side");
        assert_eq!(
            icon("double_stone_slab", 8, 2),
            "stone_slab_top",
            "smooth double slab"
        );
        assert_eq!(icon("stone_slab", 3, 2), "cobblestone");
        assert_eq!(icon("sandstone", 1, 0), "sandstone_top");
        assert_eq!(icon("sandstone", 0, 0), "sandstone_bottom");
        assert_eq!(icon("sandstone", 2, 4), "sandstone_smooth");
    }

    #[test]
    fn unrendered_blocks_have_no_icon() {
        assert!(block_icon(block_by_name("air").unwrap(), 0, 0).is_none());
        assert!(block_icon(block_by_name("standing_sign").unwrap(), 0, 0).is_none());
    }

    #[test]
    fn tints() {
        let g = block_by_name("grass").unwrap();
        assert_eq!(tint_for(g, 0, 1), Tint::Grass);
        assert_eq!(tint_for(g, 0, 2), Tint::None);
        assert_eq!(tint_for(block_by_name("leaves").unwrap(), 1, 0), Tint::Pine);
        assert_eq!(
            tint_for(block_by_name("tallgrass").unwrap(), 0, 0),
            Tint::None,
            "dead bush"
        );
    }

    /// Every icon name must exist as a texture in the original assets.
    #[test]
    fn every_icon_exists_in_the_java_assets() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../Tellinq-CB-1.7.10/src/main/resources/assets/minecraft/textures/blocks");
        if !dir.is_dir() {
            eprintln!("skipping: {} not present", dir.display());
            return;
        }
        let missing: Vec<_> = all_icon_names()
            .into_iter()
            .filter(|n| !dir.join(format!("{n}.png")).is_file())
            .collect();
        assert!(missing.is_empty(), "missing textures: {missing:?}");
    }
}
