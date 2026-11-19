//! `FurnaceRecipes` and the fuel half of `TileEntityFurnace`: what a
//! furnace smelts into what (`func_151395_a`), the experience its output is
//! worth (`func_151398_b`), and how long fuel burns (`func_145952_a`,
//! `getItemBurnTime`).
//!
//! The recipes are kept in a `HashMap` in Java, keyed by stacks that compare
//! by identity, so the lookups go through its entries in no fixed order.
//! No two inputs (nor two outputs worth different amounts) overlap, so the
//! order never shows; here they are tried in the order they are registered.

use crate::tool::{ToolMaterial, tool_material};
use crate::{ItemDef, ItemStack, item_by_name};

/// `OreDictionary`'s wildcard damage (32767): any variant of the input.
const ANY: i32 = 32767;

/// One `smeltingList` entry and the `experienceList` entry of its output:
/// the input item and damage, the output item and damage, and the
/// experience one output is worth.
struct Smelting {
    input: (&'static str, i32),
    output: (&'static str, i32),
    xp: f32,
}

const fn smelt(input: (&'static str, i32), output: (&'static str, i32), xp: f32) -> Smelting {
    Smelting { input, output, xp }
}

/// `new FurnaceRecipes()`: blocks and items registered with
/// `func_151393_a` / `func_151396_a` take any damage; the fish that can be
/// cooked (`FishType.func_150973_i`: cod and salmon) only their own.
const RECIPES: [Smelting; 22] = [
    smelt(("iron_ore", ANY), ("iron_ingot", 0), 0.7),
    smelt(("gold_ore", ANY), ("gold_ingot", 0), 1.0),
    smelt(("diamond_ore", ANY), ("diamond", 0), 1.0),
    smelt(("sand", ANY), ("glass", 0), 0.1),
    smelt(("porkchop", ANY), ("cooked_porkchop", 0), 0.35),
    smelt(("beef", ANY), ("cooked_beef", 0), 0.35),
    smelt(("chicken", ANY), ("cooked_chicken", 0), 0.35),
    smelt(("cobblestone", ANY), ("stone", 0), 0.1),
    smelt(("clay_ball", ANY), ("brick", 0), 0.3),
    smelt(("clay", ANY), ("hardened_clay", 0), 0.35),
    smelt(("cactus", ANY), ("dye", 2), 0.2),
    smelt(("log", ANY), ("coal", 1), 0.15),
    smelt(("log2", ANY), ("coal", 1), 0.15),
    smelt(("emerald_ore", ANY), ("emerald", 0), 1.0),
    smelt(("potato", ANY), ("baked_potato", 0), 0.35),
    smelt(("netherrack", ANY), ("netherbrick", 0), 0.1),
    smelt(("fish", 0), ("cooked_fished", 0), 0.35),
    smelt(("fish", 1), ("cooked_fished", 1), 0.35),
    smelt(("coal_ore", ANY), ("coal", 0), 0.1),
    smelt(("redstone_ore", ANY), ("redstone", 0), 0.7),
    smelt(("lapis_ore", ANY), ("dye", 4), 0.2),
    smelt(("quartz_ore", ANY), ("quartz", 0), 0.2),
];

/// `func_151397_a(stack, key)`: the key's item, with the key's damage or
/// any.
fn matches(stack: &ItemStack, (name, damage): (&str, i32)) -> bool {
    stack.item.name == name && (damage == ANY || damage == stack.damage)
}

/// `FurnaceRecipes.func_151395_a` (`getSmeltingResult`): what one of the
/// stack's items smelts into, a stack of one.
pub fn smelting_result(stack: &ItemStack) -> Option<ItemStack> {
    let r = RECIPES.iter().find(|r| matches(stack, r.input))?;
    let item = item_by_name(r.output.0)?;
    Some(ItemStack::new(item, 1, r.output.1))
}

/// `FurnaceRecipes.func_151398_b`: the experience one of the stack's items
/// is worth as a furnace's output (0 for anything else).
pub fn smelting_experience(stack: &ItemStack) -> f32 {
    RECIPES
        .iter()
        .find(|r| matches(stack, r.output))
        .map_or(0.0, |r| r.xp)
}

/// `TileEntityFurnace.func_145952_a` (`getItemBurnTime`): the ticks one of
/// the stack's items burns for. Wooden slabs, then other blocks of wood,
/// then blocks of coal; wooden tools, swords and hoes; sticks, coal, lava,
/// saplings and blaze rods.
pub fn item_burn_time(stack: &ItemStack) -> i32 {
    let item = stack.item;
    if let Some(block) = item.block_def().filter(|b| b.id != 0) {
        if block.name == "wooden_slab" {
            return 150;
        }
        if block.material.name == "wood" {
            return 300;
        }
        if block.name == "coal_block" {
            return 16000;
        }
    }
    if tool_material(item) == Some(ToolMaterial::Wood) {
        return 200;
    }
    match item.name {
        "stick" => 100,
        "coal" => 1600,
        "lava_bucket" => 20000,
        "sapling" => 100,
        "blaze_rod" => 2400,
        _ => 0,
    }
}

/// `TileEntityFurnace.func_145954_b` (`isItemFuel`)
pub fn is_fuel(stack: &ItemStack) -> bool {
    item_burn_time(stack) > 0
}

/// Every item [`smelting_result`] takes, as `(item, damage or 32767)`.
pub fn smelting_inputs() -> impl Iterator<Item = (&'static ItemDef, i32)> {
    RECIPES
        .iter()
        .filter_map(|r| Some((item_by_name(r.input.0)?, r.input.1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::all_items;

    fn stack(name: &str, damage: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), 1, damage)
    }

    #[test]
    fn every_recipe_names_real_items() {
        for r in &RECIPES {
            assert!(item_by_name(r.input.0).is_some(), "{}", r.input.0);
            assert!(item_by_name(r.output.0).is_some(), "{}", r.output.0);
        }
        assert_eq!(smelting_inputs().count(), RECIPES.len());
    }

    #[test]
    fn ores_food_and_blocks_smelt() {
        let result = |name: &str, damage: i32| {
            smelting_result(&stack(name, damage)).map(|s| (s.item.name, s.size, s.damage))
        };
        assert_eq!(result("iron_ore", 0), Some(("iron_ingot", 1, 0)));
        assert_eq!(result("cobblestone", 0), Some(("stone", 1, 0)));
        // Any log, of either block, makes charcoal.
        assert_eq!(result("log", 2), Some(("coal", 1, 1)));
        assert_eq!(result("log2", 1), Some(("coal", 1, 1)));
        assert_eq!(result("cactus", 0), Some(("dye", 1, 2)));
        assert_eq!(result("lapis_ore", 0), Some(("dye", 1, 4)));
        // Cod and salmon cook; clownfish and pufferfish don't.
        assert_eq!(result("fish", 1), Some(("cooked_fished", 1, 1)));
        assert_eq!(result("fish", 2), None);
        assert_eq!(result("fish", 3), None);
        assert_eq!(result("dirt", 0), None);
        assert_eq!(result("iron_ingot", 0), None);
    }

    #[test]
    fn the_output_is_worth_its_recipes_experience() {
        assert_eq!(smelting_experience(&stack("iron_ingot", 0)), 0.7);
        assert_eq!(smelting_experience(&stack("gold_ingot", 0)), 1.0);
        // Coal from ore and charcoal from logs are different outputs.
        assert_eq!(smelting_experience(&stack("coal", 0)), 0.1);
        assert_eq!(smelting_experience(&stack("coal", 1)), 0.15);
        assert_eq!(smelting_experience(&stack("dye", 2)), 0.2);
        assert_eq!(smelting_experience(&stack("dye", 1)), 0.0);
        assert_eq!(smelting_experience(&stack("iron_ore", 0)), 0.0);
    }

    #[test]
    fn fuel_burns_as_long_as_get_item_burn_time_says() {
        let burn = |name: &str| item_burn_time(&stack(name, 0));
        assert_eq!(burn("coal"), 1600);
        assert_eq!(burn("coal_block"), 16000);
        assert_eq!(burn("lava_bucket"), 20000);
        assert_eq!(burn("blaze_rod"), 2400);
        assert_eq!(burn("stick"), 100);
        assert_eq!(burn("sapling"), 100);
        // Slabs of wood burn half as long as other wooden blocks.
        assert_eq!(burn("wooden_slab"), 150);
        for wooden in [
            "planks",
            "log",
            "log2",
            "oak_stairs",
            "fence",
            "chest",
            "crafting_table",
            "bookshelf",
            "trapdoor",
            "wooden_pressure_plate",
            "daylight_detector",
            "brown_mushroom_block",
        ] {
            assert_eq!(burn(wooden), 300, "{wooden}");
        }
        for tool in [
            "wooden_pickaxe",
            "wooden_axe",
            "wooden_shovel",
            "wooden_sword",
            "wooden_hoe",
        ] {
            assert_eq!(burn(tool), 200, "{tool}");
        }
        // Wooden things that are not ItemBlocks or tools don't burn.
        for not_fuel in [
            "wooden_door",
            "sign",
            "boat",
            "bowl",
            "stone_pickaxe",
            "wooden_button",
            "ladder",
            "cobblestone",
            "water_bucket",
            "bucket",
        ] {
            assert_eq!(burn(not_fuel), 0, "{not_fuel}");
        }
        assert!(is_fuel(&stack("coal", 1)), "charcoal");
        assert!(!is_fuel(&stack("iron_ingot", 0)));
        // Of the items at or above 256, only these burn.
        let fuel: Vec<&str> = all_items()
            .filter(|i| i.block.is_none() && item_burn_time(&ItemStack::new(i, 1, 0)) > 0)
            .map(|i| i.name)
            .collect();
        assert_eq!(
            fuel,
            [
                "coal",
                "wooden_sword",
                "wooden_shovel",
                "wooden_pickaxe",
                "wooden_axe",
                "stick",
                "wooden_hoe",
                "lava_bucket",
                "blaze_rod",
            ]
        );
    }
}
