//! Item behaviour that depends on the item class: tools against blocks,
//! weapon damage, food and item use.
//!
//! Ported from `net.minecraft.item.Item` (`func_150893_a` — strength
//! against a block, `func_150897_b` — can harvest, `onBlockDestroyed`,
//! `hitEntity`, `getItemAttributeModifiers`, `getItemUseAction`,
//! `getMaxItemUseDuration`) and its overrides in `ItemTool`, `ItemPickaxe`,
//! `ItemAxe`, `ItemSpade`, `ItemSword`, `ItemShears`, `ItemFood` (with
//! `ItemSoup`, `ItemAppleGold`, `ItemSeedFood` and `ItemFishFood`),
//! `ItemBow`, `ItemPotion` and `ItemBucketMilk`; `Item.ToolMaterial`;
//! `ItemStack.isItemStackDamageable` / `attemptDamageItem` / `damageItem`;
//! `EnchantmentHelper.getEnchantmentLevel`,
//! `EnchantmentDurability.negateDamage`; and `InventoryPlayer.func_146023_a`
//! / `func_146025_b`.
//!
//! Java dispatches these through virtual methods. Here [`ItemDef::class`]
//! selects the override; a block is told apart by its registry name where
//! Java compares against a `Blocks` constant, and a material by its
//! `Material` field name where Java compares against a `Material` constant
//! (the unnamed ones keep their SRG names, e.g. `field_151572_C` for
//! pumpkins and melons). `ItemHoe` overrides none of these methods, so a hoe
//! digs, harvests and hits like any other item, but it has a
//! [`ToolMaterial`].

use crate::{ItemDef, ItemStack};
use mc_core::JavaRandom;
use mc_nbt::{NbtCompound, NbtList, NbtTag};
use mc_world::block::BlockDef;

/// `Enchantment.effectId` values used by the block-breaking code.
pub const ENCH_EFFICIENCY: i16 = 32;
pub const ENCH_SILK_TOUCH: i16 = 33;
pub const ENCH_UNBREAKING: i16 = 34;
pub const ENCH_FORTUNE: i16 = 35;

/// `EnumAction`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseAction {
    None,
    Eat,
    Drink,
    Block,
    Bow,
}

/// `ItemFood`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Food {
    /// `func_150905_g` (heal amount, in half shanks).
    pub heal: i32,
    /// `func_150906_h` (saturation modifier).
    pub saturation: f32,
    /// `alwaysEdible`
    pub always_edible: bool,
}

/// `Item.ToolMaterial`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolMaterial {
    Wood,
    Stone,
    Iron,
    /// Diamond: the Java constant is still called `EMERALD`.
    Emerald,
    Gold,
}

impl ToolMaterial {
    /// `getHarvestLevel`: 3 diamond, 2 iron, 1 stone, 0 wood and gold.
    pub fn harvest_level(self) -> i32 {
        match self {
            ToolMaterial::Wood | ToolMaterial::Gold => 0,
            ToolMaterial::Stone => 1,
            ToolMaterial::Iron => 2,
            ToolMaterial::Emerald => 3,
        }
    }

    /// `getMaxUses`: the durability of the tools made of it.
    pub fn max_uses(self) -> i32 {
        match self {
            ToolMaterial::Wood => 59,
            ToolMaterial::Stone => 131,
            ToolMaterial::Iron => 250,
            ToolMaterial::Emerald => 1561,
            ToolMaterial::Gold => 32,
        }
    }

    /// `getEfficiencyOnProperMaterial`: the dig speed against the blocks a
    /// tool is meant for.
    pub fn efficiency(self) -> f32 {
        match self {
            ToolMaterial::Wood => 2.0,
            ToolMaterial::Stone => 4.0,
            ToolMaterial::Iron => 6.0,
            ToolMaterial::Emerald => 8.0,
            ToolMaterial::Gold => 12.0,
        }
    }

    /// `getDamageVsEntity`: added to the base attack damage of the tool
    /// class.
    pub fn damage_vs_entity(self) -> f32 {
        match self {
            ToolMaterial::Wood | ToolMaterial::Gold => 0.0,
            ToolMaterial::Stone => 1.0,
            ToolMaterial::Iron => 2.0,
            ToolMaterial::Emerald => 3.0,
        }
    }

    /// `getEnchantability`
    pub fn enchantability(self) -> i32 {
        match self {
            ToolMaterial::Wood => 15,
            ToolMaterial::Stone => 5,
            ToolMaterial::Iron => 14,
            ToolMaterial::Emerald => 10,
            ToolMaterial::Gold => 22,
        }
    }
}

/// The `Item.ToolMaterial` an `ItemTool` (`func_150913_i`), `ItemSword`
/// (`field_150933_b`) or `ItemHoe` (`theToolMaterial`) was constructed with;
/// `None` for every other item.
///
/// [`ItemDef`] does not record the constructor argument, so it is read off
/// the registry name: `Item.registerItems` names every one of these items
/// `<material>_<tool>`, with `wooden`, `stone`, `iron`, `diamond` (the
/// `EMERALD` constant) or `golden`.
pub fn tool_material(item: &ItemDef) -> Option<ToolMaterial> {
    if !matches!(
        item.class,
        "ItemSpade" | "ItemPickaxe" | "ItemAxe" | "ItemSword" | "ItemHoe"
    ) {
        return None;
    }
    match item.name.split_once('_')?.0 {
        "wooden" => Some(ToolMaterial::Wood),
        "stone" => Some(ToolMaterial::Stone),
        "iron" => Some(ToolMaterial::Iron),
        "diamond" => Some(ToolMaterial::Emerald),
        "golden" => Some(ToolMaterial::Gold),
        _ => None,
    }
}

/// The item classes that override the tool methods of `Item`, with the
/// material their constructor took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolClass {
    /// `ItemSpade extends ItemTool`
    Spade(ToolMaterial),
    /// `ItemPickaxe extends ItemTool`
    Pickaxe(ToolMaterial),
    /// `ItemAxe extends ItemTool`
    Axe(ToolMaterial),
    /// `ItemSword`
    Sword(ToolMaterial),
    /// `ItemShears`
    Shears,
}

impl ToolClass {
    /// `None` for the classes that inherit `Item`'s defaults, hoes included.
    fn of(item: &ItemDef) -> Option<ToolClass> {
        Some(match item.class {
            "ItemSpade" => ToolClass::Spade(tool_material(item)?),
            "ItemPickaxe" => ToolClass::Pickaxe(tool_material(item)?),
            "ItemAxe" => ToolClass::Axe(tool_material(item)?),
            "ItemSword" => ToolClass::Sword(tool_material(item)?),
            "ItemShears" => ToolClass::Shears,
            _ => return None,
        })
    }
}

/// `ItemPickaxe.field_150915_c`: the blocks a pickaxe is effective against
/// whatever their material.
const PICKAXE_BLOCKS: [&str; 23] = [
    "cobblestone",
    "double_stone_slab",
    "stone_slab",
    "stone",
    "sandstone",
    "mossy_cobblestone",
    "iron_ore",
    "iron_block",
    "coal_ore",
    "gold_block",
    "gold_ore",
    "diamond_ore",
    "diamond_block",
    "ice",
    "netherrack",
    "lapis_ore",
    "lapis_block",
    "redstone_ore",
    "lit_redstone_ore",
    "rail",
    "detector_rail",
    "golden_rail",
    "activator_rail",
];

/// `ItemAxe.field_150917_c`
const AXE_BLOCKS: [&str; 7] = [
    "planks",
    "bookshelf",
    "log",
    "log2",
    "chest",
    "pumpkin",
    "lit_pumpkin",
];

/// `ItemSpade.field_150916_c`
const SPADE_BLOCKS: [&str; 10] = [
    "grass",
    "dirt",
    "sand",
    "gravel",
    "snow_layer",
    "snow",
    "clay",
    "farmland",
    "soul_sand",
    "mycelium",
];

/// `ItemStack.func_150997_a(block)` → `Item.func_150893_a`: the dig speed
/// of the item against a block (1.0 for anything that is not a proper tool).
pub fn strength_vs_block(item: &ItemDef, block: &BlockDef) -> f32 {
    let material = block.material.name;
    let (tool, effective) = match ToolClass::of(item) {
        // ItemPickaxe.func_150893_a: iron, anvil and rock materials, then
        // ItemTool.func_150893_a (the effective set).
        Some(ToolClass::Pickaxe(tool)) => (
            tool,
            matches!(material, "iron" | "anvil" | "rock") || PICKAXE_BLOCKS.contains(&block.name),
        ),
        // ItemAxe.func_150893_a: wood, plants and vine materials, then
        // ItemTool.func_150893_a.
        Some(ToolClass::Axe(tool)) => (
            tool,
            matches!(material, "wood" | "plants" | "vine") || AXE_BLOCKS.contains(&block.name),
        ),
        // ItemSpade only has ItemTool.func_150893_a.
        Some(ToolClass::Spade(tool)) => (tool, SPADE_BLOCKS.contains(&block.name)),
        // ItemSword.func_150893_a
        Some(ToolClass::Sword(_)) => {
            return if block.name == "web" {
                15.0
            } else if matches!(
                material,
                "plants" | "vine" | "coral" | "leaves" | "field_151572_C"
            ) {
                1.5
            } else {
                1.0
            };
        }
        // ItemShears.func_150893_a
        Some(ToolClass::Shears) => {
            return if block.name == "web" || material == "leaves" {
                15.0
            } else if block.name == "wool" {
                5.0
            } else {
                1.0
            };
        }
        // Item.func_150893_a
        None => return 1.0,
    };
    if effective {
        // ItemTool.efficiencyOnProperMaterial
        tool.efficiency()
    } else {
        1.0
    }
}

/// `ItemStack.func_150998_b(block)` → `Item.func_150897_b`: whether the
/// item can harvest a block whose material requires a tool.
pub fn can_harvest_block(item: &ItemDef, block: &BlockDef) -> bool {
    match ToolClass::of(item) {
        // ItemPickaxe.func_150897_b
        Some(ToolClass::Pickaxe(tool)) => {
            let level = tool.harvest_level();
            match block.name {
                "obsidian" => level == 3,
                "diamond_block" | "diamond_ore" => level >= 2,
                "emerald_ore" | "emerald_block" => level >= 2,
                "gold_block" | "gold_ore" => level >= 2,
                "iron_block" | "iron_ore" => level >= 1,
                "lapis_block" | "lapis_ore" => level >= 1,
                "redstone_ore" | "lit_redstone_ore" => level >= 2,
                _ => matches!(block.material.name, "rock" | "iron" | "anvil"),
            }
        }
        // ItemSpade.func_150897_b
        Some(ToolClass::Spade(_)) => matches!(block.name, "snow_layer" | "snow"),
        // ItemSword.func_150897_b
        Some(ToolClass::Sword(_)) => block.name == "web",
        // ItemShears.func_150897_b
        Some(ToolClass::Shears) => matches!(block.name, "web" | "redstone_wire" | "tripwire"),
        // Item.func_150897_b, which ItemAxe does not override.
        Some(ToolClass::Axe(_)) | None => false,
    }
}

/// `Item.onBlockDestroyed`: the durability the item loses for breaking a
/// block of the given hardness (0 when it takes none).
pub fn block_destroyed_damage(item: &ItemDef, block: &BlockDef) -> i32 {
    // `(double)block.getBlockHardness(world, x, y, z) != 0.0D`
    let has_hardness = f64::from(block.hardness) != 0.0;
    match ToolClass::of(item) {
        // ItemTool.onBlockDestroyed
        Some(ToolClass::Spade(_) | ToolClass::Pickaxe(_) | ToolClass::Axe(_)) => {
            i32::from(has_hardness)
        }
        // ItemSword.onBlockDestroyed
        Some(ToolClass::Sword(_)) => 2 * i32::from(has_hardness),
        // ItemShears.onBlockDestroyed: one point for what shears are for,
        // whatever its hardness; anything else goes to Item.onBlockDestroyed.
        Some(ToolClass::Shears) => i32::from(
            block.material.name == "leaves"
                || matches!(block.name, "web" | "tallgrass" | "vine" | "tripwire"),
        ),
        // Item.onBlockDestroyed
        None => 0,
    }
}

/// `Item.hitEntity`: the durability the item loses for hitting an entity.
pub fn hit_entity_damage(item: &ItemDef) -> i32 {
    match ToolClass::of(item) {
        // ItemTool.hitEntity
        Some(ToolClass::Spade(_) | ToolClass::Pickaxe(_) | ToolClass::Axe(_)) => 2,
        // ItemSword.hitEntity
        Some(ToolClass::Sword(_)) => 1,
        // Item.hitEntity (ItemSaddle.hitEntity saddles a pig instead of
        // damaging the stack).
        Some(ToolClass::Shears) | None => 0,
    }
}

/// The `generic.attackDamage` modifier of the item
/// (`getItemAttributeModifiers`): added to the player's base damage of 1.
///
/// `ItemSword` registers `4.0F + getDamageVsEntity()` and `ItemTool` the
/// base its subclass passes to the constructor (spade 1, pickaxe 2, axe 3)
/// plus `getDamageVsEntity()`; no other item has a modifier.
pub fn attack_damage_bonus(item: &ItemDef) -> f32 {
    attack_modifier(item).unwrap_or(0.0)
}

/// `getItemAttributeModifiers`: the amount of the item's
/// `generic.attackDamage` modifier, `None` for items without one.
pub fn attack_modifier(item: &ItemDef) -> Option<f32> {
    Some(match ToolClass::of(item)? {
        ToolClass::Spade(tool) => 1.0 + tool.damage_vs_entity(),
        ToolClass::Pickaxe(tool) => 2.0 + tool.damage_vs_entity(),
        ToolClass::Axe(tool) => 3.0 + tool.damage_vs_entity(),
        ToolClass::Sword(tool) => 4.0 + tool.damage_vs_entity(),
        ToolClass::Shears => return None,
    })
}

/// `instanceof ItemFood`
fn is_food_class(class: &str) -> bool {
    matches!(
        class,
        "ItemFood" | "ItemSoup" | "ItemAppleGold" | "ItemSeedFood" | "ItemFishFood"
    )
}

/// The `ItemFood` constructor arguments of `Item.registerItems` by registry
/// name: heal amount, saturation modifier and whether `setAlwaysEdible` is
/// called. `ItemSoup(6)` takes the 0.6 of the two-argument `ItemFood`
/// constructor; the two `ItemFishFood` items are in [`FishType`].
const FOODS: [(&str, i32, f32, bool); 20] = [
    ("apple", 4, 0.3, false),
    ("mushroom_stew", 6, 0.6, false),
    ("bread", 5, 0.6, false),
    ("porkchop", 3, 0.3, false),
    ("cooked_porkchop", 8, 0.8, false),
    ("golden_apple", 4, 1.2, true),
    ("cookie", 2, 0.1, false),
    ("melon", 2, 0.3, false),
    ("beef", 3, 0.3, false),
    ("cooked_beef", 8, 0.8, false),
    ("chicken", 2, 0.3, false),
    ("cooked_chicken", 6, 0.6, false),
    ("rotten_flesh", 4, 0.1, false),
    ("spider_eye", 2, 0.8, false),
    ("carrot", 4, 0.6, false),
    ("potato", 1, 0.3, false),
    ("baked_potato", 6, 0.6, false),
    ("poisonous_potato", 2, 0.3, false),
    ("golden_carrot", 6, 1.2, false),
    ("pumpkin_pie", 8, 0.3, false),
];

/// `ItemFishFood.FishType`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FishType {
    Cod,
    Salmon,
    Clownfish,
    Pufferfish,
}

impl FishType {
    /// `func_150974_a`: the type an item damage selects; unknown values are
    /// cod.
    fn from_damage(damage: i32) -> FishType {
        match damage {
            1 => FishType::Salmon,
            2 => FishType::Clownfish,
            3 => FishType::Pufferfish,
            _ => FishType::Cod,
        }
    }

    /// `func_150975_c` and `func_150967_d`: heal amount and saturation
    /// modifier of the raw fish.
    fn raw(self) -> (i32, f32) {
        match self {
            FishType::Cod | FishType::Salmon => (2, 0.1),
            FishType::Clownfish | FishType::Pufferfish => (1, 0.1),
        }
    }

    /// `func_150970_e` and `func_150977_f`: heal amount and saturation
    /// modifier of the cooked fish, for the types that can be cooked
    /// (`func_150973_i`).
    fn cooked(self) -> Option<(i32, f32)> {
        match self {
            FishType::Cod => Some((5, 0.6)),
            FishType::Salmon => Some((6, 0.8)),
            FishType::Clownfish | FishType::Pufferfish => None,
        }
    }
}

/// `ItemFood.func_150905_g` / `func_150906_h` / `alwaysEdible` of an item
/// with the given damage value.
fn food_with_damage(item: &ItemDef, damage: i32) -> Option<Food> {
    if !is_food_class(item.class) {
        return None;
    }
    if item.class == "ItemFishFood" {
        // ItemFishFood.func_150905_g / func_150906_h: the cooked item
        // (`field_150907_b`, registered as "cooked_fished") uses the cooked
        // values of the types that can be cooked.
        let fish = FishType::from_damage(damage);
        let (heal, saturation) = if item.name == "cooked_fished" {
            fish.cooked().unwrap_or_else(|| fish.raw())
        } else {
            fish.raw()
        };
        return Some(Food {
            heal,
            saturation,
            always_edible: false,
        });
    }
    FOODS
        .iter()
        .find(|food| food.0 == item.name)
        .map(|&(_, heal, saturation, always_edible)| Food {
            heal,
            saturation,
            always_edible,
        })
}

/// `ItemFood` properties, for food items.
///
/// The values of `ItemFishFood` depend on the stack's damage
/// (`ItemFishFood.FishType`); this gives those of damage 0 — cod, which is
/// also what unknown damage values fall back to: 2 / 0.1 raw and 5 / 0.6
/// cooked. [`food_for_stack`] reads the damage.
pub fn food(item: &ItemDef) -> Option<Food> {
    food_with_damage(item, 0)
}

/// `ItemFood.func_150905_g(stack)`, `func_150906_h(stack)` and
/// `alwaysEdible` for the stack's item: [`food`], with the fish type of
/// `ItemFishFood` taken from the stack's damage.
pub fn food_for_stack(stack: &ItemStack) -> Option<Food> {
    food_with_damage(stack.item, stack.damage)
}

/// `ItemFood.setPotionEffect(id, seconds, amplifier, probability)`: the
/// effect `onFoodEaten` may give, as (potion id, seconds, amplifier,
/// chance).
pub fn food_potion_effect(item: &ItemDef) -> Option<(u8, i32, i32, f32)> {
    use crate::potion::{HUNGER, POISON, REGENERATION};
    Some(match item.name {
        "golden_apple" => (REGENERATION, 5, 1, 1.0),
        "chicken" => (HUNGER, 30, 0, 0.3),
        "rotten_flesh" => (HUNGER, 30, 0, 0.8),
        "spider_eye" => (POISON, 5, 0, 1.0),
        "poisonous_potato" => (POISON, 5, 0, 0.6),
        _ => return None,
    })
}

/// `Item.getItemUseAction`
pub fn use_action(item: &ItemDef) -> UseAction {
    match item.class {
        // ItemFood.getItemUseAction
        class if is_food_class(class) => UseAction::Eat,
        // ItemPotion, whatever its damage (onItemRightClick throws a splash
        // potion instead of putting it in use), and ItemBucketMilk.
        "ItemPotion" | "ItemBucketMilk" => UseAction::Drink,
        "ItemSword" => UseAction::Block,
        "ItemBow" => UseAction::Bow,
        _ => UseAction::None,
    }
}

/// `Item.getMaxItemUseDuration`
pub fn max_use_duration(item: &ItemDef) -> i32 {
    match item.class {
        // ItemFood, ItemPotion and ItemBucketMilk
        class if is_food_class(class) => 32,
        "ItemPotion" | "ItemBucketMilk" => 32,
        "ItemSword" | "ItemBow" => 72000,
        _ => 0,
    }
}

/// `MathHelper.floor_float`, with Java's wrapping `int` arithmetic.
fn floor_float(value: f32) -> i32 {
    let truncated = value as i32;
    if value < truncated as f32 {
        truncated.wrapping_sub(1)
    } else {
        truncated
    }
}

/// `MathHelper.floor_double`, with Java's wrapping `int` arithmetic.
fn floor_double(value: f64) -> i32 {
    let truncated = value as i32;
    if value < f64::from(truncated) {
        truncated.wrapping_sub(1)
    } else {
        truncated
    }
}

/// The value of a numeric tag before `NBTBase.NBTPrimitive`'s narrowing
/// getters truncate it (`func_150289_e` to a short, `func_150290_f` to a
/// byte): integers as they are, floats floored with
/// `MathHelper.floor_float` / `floor_double`. `None` for a missing key or a
/// tag that is not a number, which `NBTTagCompound.getShort` / `getByte`
/// read as 0.
fn nbt_integral(compound: &NbtCompound, key: &str) -> Option<i64> {
    Some(match compound.get(key)? {
        NbtTag::Byte(value) => i64::from(*value),
        NbtTag::Short(value) => i64::from(*value),
        NbtTag::Int(value) => i64::from(*value),
        NbtTag::Long(value) => *value,
        NbtTag::Float(value) => i64::from(floor_float(*value)),
        NbtTag::Double(value) => i64::from(floor_double(*value)),
        _ => return None,
    })
}

/// `NBTTagCompound.getShort`: any numeric tag, narrowed to its low 16 bits.
/// Enchantments are not always stored as shorts — the JSON parser behind
/// `/give` turns `{id:34,lvl:3}` into ints.
fn nbt_short(compound: &NbtCompound, key: &str) -> i16 {
    nbt_integral(compound, key).unwrap_or(0) as i16
}

/// `NBTTagCompound.getBoolean`: `getByte(key) != 0`, where the byte is the
/// low 8 bits of any numeric tag.
fn nbt_boolean(compound: &NbtCompound, key: &str) -> bool {
    nbt_integral(compound, key).unwrap_or(0) as i8 != 0
}

/// The `(id, lvl)` pairs of `ItemStack.getEnchantmentTagList()`, read with
/// `getCompoundTagAt(i).getShort(..)` like every loop of `EnchantmentHelper`.
///
/// `getTagList("ench", 10)` gives an empty list when the stack has no tag,
/// `ench` is not a list, or the list holds anything but compounds; a list
/// has a single element type, so keeping its compounds is the same thing.
fn enchantments(stack: &ItemStack) -> impl Iterator<Item = (i16, i16)> + '_ {
    stack
        .tag
        .as_ref()
        .and_then(|tag| tag.get_list("ench"))
        .into_iter()
        .flat_map(NbtList::iter)
        .filter_map(NbtTag::as_compound)
        .map(|entry| (nbt_short(entry, "id"), nbt_short(entry, "lvl")))
}

/// `EnchantmentHelper.getEnchantmentLevel(id, stack)`: the level stored in
/// the stack's `ench` tag list (0 when absent).
pub fn enchantment_level(stack: &ItemStack, id: i16) -> i32 {
    enchantments(stack)
        .find(|&(enchantment, _)| enchantment == id)
        .map_or(0, |(_, level)| i32::from(level))
}

/// `ItemStack.isItemStackDamageable`: the item has durability
/// (`getMaxDamage() > 0`) and the stack's tag does not set `Unbreakable`.
pub fn is_item_stack_damageable(stack: &ItemStack) -> bool {
    stack.item.max_damage > 0
        && !stack
            .tag
            .as_ref()
            .is_some_and(|tag| nbt_boolean(tag, "Unbreakable"))
}

/// `EnchantmentDurability.negateDamage`: whether Unbreaking of the given
/// level spares the item one point of damage. Armor first has a flat 60%
/// chance of taking the point; then (and for anything else) the point is
/// negated unless `nextInt(level + 1)` is 0.
fn negate_damage(item: &ItemDef, level: i32, rand: &mut JavaRandom) -> bool {
    // `instanceof ItemArmor`; the float is only drawn for armor.
    if item.class == "ItemArmor" && rand.next_float() < 0.6 {
        return false;
    }
    rand.next_int_bounded(level + 1) > 0
}

/// `ItemStack.attemptDamageItem(amount, rand)`: adds `amount` to the
/// stack's damage, less the points Unbreaking negates
/// (`EnchantmentDurability.negateDamage`, rolled once per point), and
/// returns `true` when the damage then exceeds the item's maximum. The
/// excess damage stays in the stack, as in Java; stacks that are not
/// [`is_item_stack_damageable`] are left alone.
pub fn attempt_damage_item(stack: &mut ItemStack, amount: i32, rand: &mut JavaRandom) -> bool {
    if !is_item_stack_damageable(stack) {
        return false;
    }
    let mut amount = amount;
    if amount > 0 {
        let unbreaking = enchantment_level(stack, ENCH_UNBREAKING);
        let mut negated = 0;
        if unbreaking > 0 {
            for _ in 0..amount {
                if negate_damage(stack.item, unbreaking, rand) {
                    negated += 1;
                }
            }
        }
        amount -= negated;
        if amount <= 0 {
            return false;
        }
    }
    stack.damage = stack.damage.wrapping_add(amount);
    stack.damage > i32::from(stack.item.max_damage)
}

/// `ItemStack.damageItem(amount, entity)` for a survival player: applies
/// `attemptDamageItem` (with Unbreaking) and returns `true` when the item
/// broke (the caller then removes it and plays the break effects).
///
/// A broken stack gets its damage reset, as Java ends with
/// `this.itemDamage = 0`. What involves the holder stays with the caller:
/// the creative-mode check that skips the call altogether, and after a
/// break `renderBrokenItemStack`, `--stackSize` (not below 0), the break
/// statistic and removing the emptied stack from its slot.
pub fn damage_item(stack: &mut ItemStack, amount: i32, rand: &mut JavaRandom) -> bool {
    if !attempt_damage_item(stack, amount, rand) {
        return false;
    }
    stack.damage = 0;
    true
}

/// `InventoryPlayer.func_146023_a(block)`: the dig speed of the held stack
/// against a block, 1.0 for an empty hand.
pub fn inventory_strength_vs_block(held: Option<&ItemStack>, block: &BlockDef) -> f32 {
    let mut strength = 1.0;
    if let Some(stack) = held {
        strength *= strength_vs_block(stack.item, block);
    }
    strength
}

/// `InventoryPlayer.func_146025_b(block)` (`EntityPlayer.canHarvestBlock`):
/// whether the player harvests the block with the held stack — it then
/// drops, and digs with the faster divisor of
/// `Block.getPlayerRelativeBlockHardness`. Always true for a material that
/// needs no tool (`Material.isToolNotRequired`), otherwise the held item's
/// [`can_harvest_block`].
pub fn inventory_can_harvest_block(held: Option<&ItemStack>, block: &BlockDef) -> bool {
    !block.material.requires_tool || held.is_some_and(|stack| can_harvest_block(stack.item, block))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{all_items, item_by_name};
    use mc_world::block::{BLOCKS, block_by_name};

    const MATERIALS: [(&str, ToolMaterial); 5] = [
        ("wooden", ToolMaterial::Wood),
        ("stone", ToolMaterial::Stone),
        ("iron", ToolMaterial::Iron),
        ("diamond", ToolMaterial::Emerald),
        ("golden", ToolMaterial::Gold),
    ];

    fn item(name: &str) -> &'static ItemDef {
        item_by_name(name).unwrap_or_else(|| panic!("no item named {name}"))
    }

    fn block(name: &str) -> &'static BlockDef {
        block_by_name(name).unwrap_or_else(|| panic!("no block named {name}"))
    }

    fn stack(name: &str) -> ItemStack {
        ItemStack::new(item(name), 1, 0)
    }

    /// A stack with an `ench` list of short `id` / `lvl` compounds, as
    /// `ItemStack.addEnchantment` writes it.
    fn enchanted(name: &str, enchantments: &[(i16, i16)]) -> ItemStack {
        let mut list = NbtList::new();
        for &(id, level) in enchantments {
            let mut entry = NbtCompound::new();
            entry.put_short("id", id);
            entry.put_short("lvl", level);
            list.push_compound(entry).unwrap();
        }
        let mut tag = NbtCompound::new();
        tag.put_list("ench", list);
        let mut stack = stack(name);
        stack.tag = Some(tag);
        stack
    }

    fn food_values(food: Option<Food>) -> Option<(i32, f32, bool)> {
        food.map(|f| (f.heal, f.saturation, f.always_edible))
    }

    #[test]
    fn tool_material_constants_match_the_enum() {
        let values = |m: ToolMaterial| {
            (
                m.harvest_level(),
                m.max_uses(),
                m.efficiency(),
                m.damage_vs_entity(),
                m.enchantability(),
            )
        };
        assert_eq!(values(ToolMaterial::Wood), (0, 59, 2.0, 0.0, 15));
        assert_eq!(values(ToolMaterial::Stone), (1, 131, 4.0, 1.0, 5));
        assert_eq!(values(ToolMaterial::Iron), (2, 250, 6.0, 2.0, 14));
        assert_eq!(values(ToolMaterial::Emerald), (3, 1561, 8.0, 3.0, 10));
        assert_eq!(values(ToolMaterial::Gold), (0, 32, 12.0, 0.0, 22));
    }

    #[test]
    fn tool_material_follows_register_items() {
        for (prefix, material) in MATERIALS {
            for tool in ["sword", "shovel", "pickaxe", "axe", "hoe"] {
                let def = item(&format!("{prefix}_{tool}"));
                assert_eq!(tool_material(def), Some(material), "{}", def.name);
                // setMaxDamage(material.getMaxUses())
                assert_eq!(i32::from(def.max_damage), material.max_uses());
            }
        }
        // Same prefixes, but not ItemTool / ItemSword / ItemHoe.
        for name in [
            "iron_ingot",
            "iron_helmet",
            "iron_door",
            "iron_horse_armor",
            "golden_apple",
            "golden_carrot",
            "golden_rail",
            "diamond",
            "diamond_ore",
            "stone",
            "stone_slab",
            "wooden_door",
            "wooden_button",
            "shears",
            "bow",
        ] {
            assert_eq!(tool_material(item(name)), None, "{name}");
        }
        let tools = all_items().filter(|i| {
            matches!(
                i.class,
                "ItemSpade" | "ItemPickaxe" | "ItemAxe" | "ItemSword" | "ItemHoe"
            )
        });
        let mut count = 0;
        for tool in tools {
            assert!(tool_material(tool).is_some(), "{}", tool.name);
            count += 1;
        }
        assert_eq!(count, 25);
    }

    #[test]
    fn block_and_material_names_exist_in_the_block_table() {
        for name in PICKAXE_BLOCKS
            .iter()
            .chain(&AXE_BLOCKS)
            .chain(&SPADE_BLOCKS)
            .chain(&[
                "obsidian",
                "emerald_ore",
                "emerald_block",
                "web",
                "wool",
                "tallgrass",
                "vine",
                "tripwire",
                "redstone_wire",
            ])
        {
            block(name);
        }
        // The `Material` field names the overrides compare against. No
        // registered block is made of `Material.coral`.
        for (name, material) in [
            ("stone", "rock"),
            ("iron_block", "iron"),
            ("anvil", "anvil"),
            ("planks", "wood"),
            ("sapling", "plants"),
            ("tallgrass", "vine"),
            ("leaves", "leaves"),
            ("leaves2", "leaves"),
            ("pumpkin", "field_151572_C"),
            ("melon_block", "field_151572_C"),
        ] {
            assert_eq!(block(name).material.name, material, "{name}");
        }
    }

    #[test]
    fn pickaxe_speed_per_material() {
        for (prefix, material) in MATERIALS {
            let pick = item(&format!("{prefix}_pickaxe"));
            let speed = material.efficiency();
            assert_eq!(strength_vs_block(pick, block("stone")), speed);
            // By material, without being in the effective set: rock, iron
            // and anvil.
            for name in ["furnace", "obsidian", "iron_bars", "iron_door", "anvil"] {
                assert_eq!(strength_vs_block(pick, block(name)), speed, "{name}");
            }
            // By the effective set, whatever the material.
            for name in ["ice", "rail", "golden_rail", "lapis_block", "netherrack"] {
                assert_eq!(strength_vs_block(pick, block(name)), speed, "{name}");
            }
            // Neither: packed ice and glass are not pickaxe blocks in 1.7.10.
            for name in ["dirt", "planks", "packed_ice", "glass", "piston", "web"] {
                assert_eq!(strength_vs_block(pick, block(name)), 1.0, "{name}");
            }
        }
        let speeds: Vec<f32> = MATERIALS
            .iter()
            .map(|(prefix, _)| {
                strength_vs_block(item(&format!("{prefix}_pickaxe")), block("stone"))
            })
            .collect();
        assert_eq!(speeds, [2.0, 4.0, 6.0, 8.0, 12.0]);
    }

    #[test]
    fn pickaxe_harvest_levels() {
        let pick = |prefix: &str| item(&format!("{prefix}_pickaxe"));
        let harvesters = |name: &str| -> Vec<&'static str> {
            MATERIALS
                .iter()
                .map(|(prefix, _)| *prefix)
                .filter(|prefix| can_harvest_block(pick(prefix), block(name)))
                .collect()
        };
        assert!(!can_harvest_block(pick("wooden"), block("iron_ore")));
        assert!(can_harvest_block(pick("stone"), block("iron_ore")));
        assert!(!can_harvest_block(pick("iron"), block("obsidian")));
        assert!(can_harvest_block(pick("diamond"), block("obsidian")));

        let all = ["wooden", "stone", "iron", "diamond", "golden"];
        assert_eq!(harvesters("obsidian"), ["diamond"]);
        for name in [
            "diamond_ore",
            "diamond_block",
            "emerald_ore",
            "emerald_block",
            "gold_ore",
            "gold_block",
            "redstone_ore",
            "lit_redstone_ore",
        ] {
            assert_eq!(harvesters(name), ["iron", "diamond"], "{name}");
        }
        for name in ["iron_ore", "iron_block", "lapis_ore", "lapis_block"] {
            assert_eq!(harvesters(name), ["stone", "iron", "diamond"], "{name}");
        }
        // Everything else goes by material: rock, iron and anvil.
        for name in [
            "stone",
            "coal_ore",
            "furnace",
            "iron_bars",
            "anvil",
            "hopper",
        ] {
            assert_eq!(harvesters(name), all, "{name}");
        }
        for name in ["dirt", "planks", "snow", "web", "ice", "rail", "glass"] {
            assert!(harvesters(name).is_empty(), "{name}");
        }
    }

    #[test]
    fn shovel_on_dirt_and_snow() {
        let shovel = item("iron_shovel");
        for name in SPADE_BLOCKS {
            assert_eq!(strength_vs_block(shovel, block(name)), 6.0, "{name}");
        }
        assert_eq!(strength_vs_block(item("wooden_shovel"), block("dirt")), 2.0);
        assert_eq!(
            strength_vs_block(item("golden_shovel"), block("snow")),
            12.0
        );
        for name in ["stone", "planks", "hay_block", "tnt"] {
            assert_eq!(strength_vs_block(shovel, block(name)), 1.0, "{name}");
        }

        assert!(can_harvest_block(
            item("wooden_shovel"),
            block("snow_layer")
        ));
        assert!(can_harvest_block(shovel, block("snow")));
        assert!(!can_harvest_block(shovel, block("dirt")));
        assert!(!can_harvest_block(shovel, block("stone")));
    }

    #[test]
    fn axe_on_wood() {
        let axe = item("stone_axe");
        for name in AXE_BLOCKS {
            assert_eq!(strength_vs_block(axe, block(name)), 4.0, "{name}");
        }
        // Wood, plants and vine materials outside the effective set.
        for name in ["crafting_table", "fence", "sapling", "vine", "tallgrass"] {
            assert_eq!(strength_vs_block(axe, block(name)), 4.0, "{name}");
        }
        // Pumpkins are in the set, melons are not; ladders are circuits.
        for name in ["melon_block", "ladder", "leaves", "stone", "wool", "cactus"] {
            assert_eq!(strength_vs_block(axe, block(name)), 1.0, "{name}");
        }
        assert_eq!(strength_vs_block(item("diamond_axe"), block("planks")), 8.0);
        assert_eq!(strength_vs_block(item("wooden_axe"), block("log2")), 2.0);
        // ItemAxe keeps Item.func_150897_b.
        assert!(!can_harvest_block(axe, block("planks")));
        assert!(!can_harvest_block(axe, block("stone")));
    }

    #[test]
    fn sword_on_web_and_plants() {
        for (prefix, _) in MATERIALS {
            let sword = item(&format!("{prefix}_sword"));
            assert_eq!(strength_vs_block(sword, block("web")), 15.0);
            // Leaves, plants, vine and pumpkin/melon materials.
            for name in [
                "leaves",
                "leaves2",
                "sapling",
                "red_flower",
                "tallgrass",
                "vine",
                "pumpkin",
                "melon_block",
            ] {
                assert_eq!(strength_vs_block(sword, block(name)), 1.5, "{name}");
            }
            for name in ["stone", "planks", "wool", "cactus", "dirt"] {
                assert_eq!(strength_vs_block(sword, block(name)), 1.0, "{name}");
            }
            assert!(can_harvest_block(sword, block("web")));
            assert!(!can_harvest_block(sword, block("stone")));
            assert!(!can_harvest_block(sword, block("leaves")));
        }
    }

    #[test]
    fn shears_on_wool_leaves_and_web() {
        let shears = item("shears");
        assert_eq!(strength_vs_block(shears, block("wool")), 5.0);
        assert_eq!(strength_vs_block(shears, block("leaves")), 15.0);
        assert_eq!(strength_vs_block(shears, block("leaves2")), 15.0);
        assert_eq!(strength_vs_block(shears, block("web")), 15.0);
        for name in ["vine", "tallgrass", "carpet", "stone", "tripwire"] {
            assert_eq!(strength_vs_block(shears, block(name)), 1.0, "{name}");
        }
        for name in ["web", "redstone_wire", "tripwire"] {
            assert!(can_harvest_block(shears, block(name)), "{name}");
        }
        for name in ["leaves", "wool", "vine", "stone"] {
            assert!(!can_harvest_block(shears, block(name)), "{name}");
        }
    }

    #[test]
    fn hand_and_plain_items_dig_at_base_speed() {
        for name in ["stone", "dirt", "planks", "web", "leaves", "wool"] {
            let target = block(name);
            assert_eq!(inventory_strength_vs_block(None, target), 1.0, "{name}");
            // Hoes are not ItemTools.
            for plain in ["stick", "diamond", "iron_hoe", "bow", "stone", "apple"] {
                assert_eq!(strength_vs_block(item(plain), target), 1.0, "{plain}");
                assert!(!can_harvest_block(item(plain), target), "{plain}");
                assert_eq!(
                    inventory_strength_vs_block(Some(&stack(plain)), target),
                    1.0
                );
            }
        }
        let pick = stack("diamond_pickaxe");
        assert_eq!(
            inventory_strength_vs_block(Some(&pick), block("stone")),
            8.0
        );
        assert_eq!(inventory_strength_vs_block(Some(&pick), block("dirt")), 1.0);
    }

    #[test]
    fn other_item_classes_keep_the_item_defaults() {
        // Only ItemTool's subclasses, ItemSword and ItemShears override
        // func_150893_a, func_150897_b, onBlockDestroyed or (with a
        // durability cost) hitEntity.
        let overriding = [
            "ItemSpade",
            "ItemPickaxe",
            "ItemAxe",
            "ItemSword",
            "ItemShears",
        ];
        let mut plain = 0;
        for def in all_items().filter(|i| !overriding.contains(&i.class)) {
            plain += 1;
            assert_eq!(hit_entity_damage(def), 0, "{}", def.name);
            assert_eq!(attack_damage_bonus(def), 0.0, "{}", def.name);
            for target in BLOCKS.iter() {
                let case = (def.name, target.name);
                assert_eq!(strength_vs_block(def, target), 1.0, "{case:?}");
                assert!(!can_harvest_block(def, target), "{case:?}");
                assert_eq!(block_destroyed_damage(def, target), 0, "{case:?}");
            }
        }
        // Fifteen ItemTools, five swords and the shears.
        assert_eq!(plain, all_items().count() - 21);

        // A tool is either at its material's speed or at the base speed.
        for def in all_items() {
            let Some(material) = tool_material(def) else {
                continue;
            };
            if def.class == "ItemSword" || def.class == "ItemHoe" {
                continue;
            }
            for target in BLOCKS.iter() {
                let speed = strength_vs_block(def, target);
                assert!(
                    speed == 1.0 || speed == material.efficiency(),
                    "{} on {}: {speed}",
                    def.name,
                    target.name
                );
            }
        }
    }

    #[test]
    fn inventory_harvest_needs_a_tool_only_for_some_materials() {
        // Material.isToolNotRequired
        for name in ["dirt", "planks", "leaves", "wool", "glass", "ice", "tnt"] {
            assert!(inventory_can_harvest_block(None, block(name)), "{name}");
            let stick = stack("stick");
            assert!(inventory_can_harvest_block(Some(&stick), block(name)));
        }
        // Rock, iron, anvil, web, snow layer and crafted snow need one.
        for name in ["stone", "iron_block", "anvil", "web", "snow_layer", "snow"] {
            assert!(!inventory_can_harvest_block(None, block(name)), "{name}");
            let stick = stack("stick");
            assert!(!inventory_can_harvest_block(Some(&stick), block(name)));
        }
        let wooden = stack("wooden_pickaxe");
        assert!(inventory_can_harvest_block(Some(&wooden), block("stone")));
        assert!(!inventory_can_harvest_block(
            Some(&wooden),
            block("iron_ore")
        ));
        assert!(!inventory_can_harvest_block(Some(&wooden), block("snow")));
        assert!(inventory_can_harvest_block(Some(&wooden), block("dirt")));
        let shovel = stack("wooden_shovel");
        assert!(inventory_can_harvest_block(Some(&shovel), block("snow")));
        assert!(inventory_can_harvest_block(
            Some(&shovel),
            block("snow_layer")
        ));
        assert!(!inventory_can_harvest_block(Some(&shovel), block("stone")));
        let sword = stack("wooden_sword");
        assert!(inventory_can_harvest_block(Some(&sword), block("web")));
        let shears = stack("shears");
        assert!(inventory_can_harvest_block(Some(&shears), block("web")));
        let axe = stack("diamond_axe");
        assert!(!inventory_can_harvest_block(Some(&axe), block("web")));
        assert!(!inventory_can_harvest_block(Some(&axe), block("stone")));
    }

    #[test]
    fn attack_damage_bonuses() {
        let bonus = |name: &str| attack_damage_bonus(item(name));
        // ItemSword: 4 + material.
        assert_eq!(bonus("wooden_sword"), 4.0);
        assert_eq!(bonus("golden_sword"), 4.0);
        assert_eq!(bonus("stone_sword"), 5.0);
        assert_eq!(bonus("iron_sword"), 6.0);
        assert_eq!(bonus("diamond_sword"), 7.0);
        // ItemTool: spade 1, pickaxe 2, axe 3, + material.
        assert_eq!(bonus("iron_pickaxe"), 4.0);
        assert_eq!(bonus("wooden_pickaxe"), 2.0);
        assert_eq!(bonus("diamond_pickaxe"), 5.0);
        assert_eq!(bonus("wooden_shovel"), 1.0);
        assert_eq!(bonus("diamond_shovel"), 4.0);
        assert_eq!(bonus("golden_axe"), 3.0);
        assert_eq!(bonus("stone_axe"), 4.0);
        assert_eq!(bonus("diamond_axe"), 6.0);
        // Hoes, shears and everything else have no modifier.
        for name in ["diamond_hoe", "shears", "bow", "stick", "stone", "apple"] {
            assert_eq!(bonus(name), 0.0, "{name}");
        }
    }

    #[test]
    fn durability_lost_breaking_blocks_and_hitting_entities() {
        let lost = |name: &str, target: &str| block_destroyed_damage(item(name), block(target));
        // ItemTool: 1 unless the block has no hardness.
        for tool in ["iron_pickaxe", "wooden_shovel", "diamond_axe"] {
            assert_eq!(lost(tool, "stone"), 1, "{tool}");
            assert_eq!(lost(tool, "leaves"), 1, "{tool}");
            assert_eq!(lost(tool, "bedrock"), 1, "{tool}");
            assert_eq!(lost(tool, "torch"), 0, "{tool}");
            assert_eq!(lost(tool, "tallgrass"), 0, "{tool}");
            assert_eq!(hit_entity_damage(item(tool)), 2, "{tool}");
        }
        // ItemSword: 2 unless the block has no hardness.
        assert_eq!(lost("iron_sword", "stone"), 2);
        assert_eq!(lost("iron_sword", "web"), 2);
        assert_eq!(lost("iron_sword", "red_flower"), 0);
        assert_eq!(hit_entity_damage(item("iron_sword")), 1);
        // ItemShears: 1 for leaves, web, tall grass, vines and tripwire
        // (hardness or not), nothing otherwise.
        for target in ["leaves", "leaves2", "web", "tallgrass", "vine", "tripwire"] {
            assert_eq!(lost("shears", target), 1, "{target}");
        }
        for target in ["wool", "stone", "redstone_wire", "deadbush"] {
            assert_eq!(lost("shears", target), 0, "{target}");
        }
        assert_eq!(hit_entity_damage(item("shears")), 0);
        // Item: nothing.
        for plain in ["iron_hoe", "stick", "bow", "saddle", "fishing_rod", "stone"] {
            assert_eq!(lost(plain, "stone"), 0, "{plain}");
            assert_eq!(hit_entity_damage(item(plain)), 0, "{plain}");
        }
    }

    #[test]
    fn food_table_follows_register_items() {
        let expected = [
            ("apple", 4, 0.3, false),
            ("mushroom_stew", 6, 0.6, false),
            ("bread", 5, 0.6, false),
            ("porkchop", 3, 0.3, false),
            ("cooked_porkchop", 8, 0.8, false),
            ("golden_apple", 4, 1.2, true),
            ("fish", 2, 0.1, false),
            ("cooked_fished", 5, 0.6, false),
            ("cookie", 2, 0.1, false),
            ("melon", 2, 0.3, false),
            ("beef", 3, 0.3, false),
            ("cooked_beef", 8, 0.8, false),
            ("chicken", 2, 0.3, false),
            ("cooked_chicken", 6, 0.6, false),
            ("rotten_flesh", 4, 0.1, false),
            ("spider_eye", 2, 0.8, false),
            ("carrot", 4, 0.6, false),
            ("potato", 1, 0.3, false),
            ("baked_potato", 6, 0.6, false),
            ("poisonous_potato", 2, 0.3, false),
            ("golden_carrot", 6, 1.2, false),
            ("pumpkin_pie", 8, 0.3, false),
        ];
        for (name, heal, saturation, always_edible) in expected {
            assert_eq!(
                food_values(food(item(name))),
                Some((heal, saturation, always_edible)),
                "{name}"
            );
        }
        // Exactly the registered ItemFood subclasses are food.
        let mut foods = 0;
        for def in all_items() {
            let is_food = expected.iter().any(|(name, ..)| *name == def.name);
            assert_eq!(food(def).is_some(), is_food, "{}", def.name);
            assert_eq!(is_food_class(def.class), is_food, "{}", def.name);
            foods += usize::from(is_food);
        }
        assert_eq!(foods, expected.len());
        // The cake item places the block; milk and potions are drunk.
        for name in [
            "cake",
            "milk_bucket",
            "potion",
            "wheat",
            "sugar",
            "melon_block",
        ] {
            assert_eq!(food(item(name)), None, "{name}");
        }
    }

    #[test]
    fn fish_food_depends_on_the_damage() {
        let fish = |name: &str, damage: i32| {
            let stack = ItemStack::new(item(name), 1, damage);
            food_values(food_for_stack(&stack)).map(|(heal, saturation, _)| (heal, saturation))
        };
        // Cod, salmon, clownfish, pufferfish; anything else is cod.
        assert_eq!(fish("fish", 0), Some((2, 0.1)));
        assert_eq!(fish("fish", 1), Some((2, 0.1)));
        assert_eq!(fish("fish", 2), Some((1, 0.1)));
        assert_eq!(fish("fish", 3), Some((1, 0.1)));
        assert_eq!(fish("fish", 4), Some((2, 0.1)));
        // Only cod and salmon have cooked values.
        assert_eq!(fish("cooked_fished", 0), Some((5, 0.6)));
        assert_eq!(fish("cooked_fished", 1), Some((6, 0.8)));
        assert_eq!(fish("cooked_fished", 2), Some((1, 0.1)));
        assert_eq!(fish("cooked_fished", 3), Some((1, 0.1)));
        assert_eq!(fish("cooked_fished", 32767), Some((5, 0.6)));
        // Other food ignores the damage (an enchanted golden apple).
        let apple = ItemStack::new(item("golden_apple"), 1, 1);
        assert_eq!(food_for_stack(&apple), food(item("golden_apple")));
        assert_eq!(food_for_stack(&stack("stick")), None);
    }

    #[test]
    fn use_actions_and_durations() {
        let action = |name: &str| (use_action(item(name)), max_use_duration(item(name)));
        for name in [
            "apple",
            "bread",
            "mushroom_stew",
            "golden_apple",
            "carrot",
            "potato",
            "fish",
            "cooked_fished",
            "rotten_flesh",
        ] {
            assert_eq!(action(name), (UseAction::Eat, 32), "{name}");
        }
        assert_eq!(action("potion"), (UseAction::Drink, 32));
        assert_eq!(action("milk_bucket"), (UseAction::Drink, 32));
        for (prefix, _) in MATERIALS {
            let sword = format!("{prefix}_sword");
            assert_eq!(action(&sword), (UseAction::Block, 72000));
        }
        assert_eq!(action("bow"), (UseAction::Bow, 72000));
        for name in [
            "iron_pickaxe",
            "shears",
            "stick",
            "stone",
            "bucket",
            "water_bucket",
            "glass_bottle",
            "cake",
            "fishing_rod",
        ] {
            assert_eq!(action(name), (UseAction::None, 0), "{name}");
        }
    }

    #[test]
    fn enchantment_level_reads_the_ench_list() {
        let pick = enchanted(
            "diamond_pickaxe",
            &[(ENCH_EFFICIENCY, 5), (ENCH_UNBREAKING, 3)],
        );
        assert_eq!(enchantment_level(&pick, ENCH_EFFICIENCY), 5);
        assert_eq!(enchantment_level(&pick, ENCH_UNBREAKING), 3);
        assert_eq!(enchantment_level(&pick, ENCH_SILK_TOUCH), 0);
        assert_eq!(enchantment_level(&pick, ENCH_FORTUNE), 0);

        // No tag, a tag without the list, an empty list.
        let mut plain = stack("diamond_pickaxe");
        assert_eq!(enchantment_level(&plain, ENCH_EFFICIENCY), 0);
        let mut tag = NbtCompound::new();
        tag.put_int("RepairCost", 2);
        plain.tag = Some(tag.clone());
        assert_eq!(enchantment_level(&plain, ENCH_EFFICIENCY), 0);
        tag.put_list("ench", NbtList::new());
        plain.tag = Some(tag);
        assert_eq!(enchantment_level(&plain, ENCH_EFFICIENCY), 0);

        // The first entry with the id wins.
        let twice = enchanted("iron_sword", &[(ENCH_FORTUNE, 2), (ENCH_FORTUNE, 3)]);
        assert_eq!(enchantment_level(&twice, ENCH_FORTUNE), 2);
    }

    #[test]
    fn enchantment_level_narrows_numbers_like_get_short() {
        // `/give ... {ench:[{id:35,lvl:3}]}` stores ints.
        let mut entry = NbtCompound::new();
        entry.put_int("id", 35);
        entry.put_int("lvl", 3);
        // Bytes, longs and floats narrow too; a float is floored.
        let mut mixed = NbtCompound::new();
        mixed.put_byte("id", 32);
        mixed.put_float("lvl", 4.9);
        let mut wide = NbtCompound::new();
        wide.put_long("id", 0x1_0000 + 33);
        wide.put_double("lvl", -0.5);
        // A string is not a number: it reads as 0 (Protection's id).
        let mut text = NbtCompound::new();
        text.put_string("id", "34");
        text.put_short("lvl", 7);
        let mut list = NbtList::new();
        for entry in [entry, mixed, wide, text] {
            list.push_compound(entry).unwrap();
        }
        let mut tag = NbtCompound::new();
        tag.put_list("ench", list);
        let mut stack = stack("diamond_pickaxe");
        stack.tag = Some(tag);
        assert_eq!(enchantment_level(&stack, ENCH_FORTUNE), 3);
        assert_eq!(enchantment_level(&stack, ENCH_EFFICIENCY), 4);
        assert_eq!(enchantment_level(&stack, ENCH_SILK_TOUCH), -1);
        assert_eq!(enchantment_level(&stack, ENCH_UNBREAKING), 0);
        assert_eq!(enchantment_level(&stack, 0), 7);

        // `ench` must be a list of compounds.
        let mut tag = NbtCompound::new();
        tag.put_int("ench", 34);
        stack.tag = Some(tag);
        assert_eq!(enchantment_level(&stack, ENCH_UNBREAKING), 0);
        let mut ints = NbtList::new();
        ints.push_int(34).unwrap();
        let mut tag = NbtCompound::new();
        tag.put_list("ench", ints);
        stack.tag = Some(tag);
        assert_eq!(enchantment_level(&stack, ENCH_UNBREAKING), 0);
        assert_eq!(enchantment_level(&stack, 0), 0);
    }

    #[test]
    fn floors_wrap_like_java_ints() {
        assert_eq!(floor_float(4.9), 4);
        assert_eq!(floor_float(-0.5), -1);
        assert_eq!(floor_float(-3.0), -3);
        assert_eq!(floor_float(f32::NAN), 0);
        assert_eq!(floor_float(1e30), i32::MAX);
        assert_eq!(floor_float(-1e30), i32::MAX);
        assert_eq!(floor_double(-0.5), -1);
        assert_eq!(floor_double(7.0), 7);
        assert_eq!(floor_double(-1e300), i32::MAX);
    }

    #[test]
    fn damage_item_breaks_past_max_damage() {
        let mut rand = JavaRandom::new(0);
        let untouched = rand.state();
        // 59 uses: the damage may reach the maximum, the next point breaks.
        let mut pick = stack("wooden_pickaxe");
        for used in 1..=59 {
            assert!(!damage_item(&mut pick, 1, &mut rand));
            assert_eq!(pick.damage, used);
        }
        assert!(damage_item(&mut pick, 1, &mut rand));
        // `itemDamage = 0`; the stack size is the caller's to decrement.
        assert_eq!((pick.damage, pick.size), (0, 1));

        // A sword loses two points per block.
        let mut sword = ItemStack::new(item("golden_sword"), 1, 31);
        assert!(damage_item(&mut sword, 2, &mut rand));
        let mut sword = ItemStack::new(item("golden_sword"), 1, 30);
        assert!(!damage_item(&mut sword, 2, &mut rand));
        assert_eq!(sword.damage, 32);
        assert!(!damage_item(&mut sword, 0, &mut rand));
        assert_eq!(sword.damage, 32);

        // attemptDamageItem leaves the excess damage in the stack.
        let mut shears = ItemStack::new(item("shears"), 1, 238);
        assert!(attempt_damage_item(&mut shears, 1, &mut rand));
        assert_eq!(shears.damage, 239);

        // Without Unbreaking the random source is never consulted.
        assert_eq!(rand.state(), untouched);
    }

    #[test]
    fn only_damageable_stacks_take_damage() {
        let mut rand = JavaRandom::new(0);
        // getMaxDamage() == 0
        for name in ["bread", "stick", "stone", "potion", "golden_apple"] {
            let mut stack = ItemStack::new(item(name), 1, 3);
            assert!(!is_item_stack_damageable(&stack), "{name}");
            assert!(!damage_item(&mut stack, 100, &mut rand), "{name}");
            assert_eq!(stack.damage, 3, "{name}");
        }
        // Every item with durability, armor included.
        for def in all_items() {
            let stack = ItemStack::new(def, 1, 0);
            assert_eq!(
                is_item_stack_damageable(&stack),
                def.max_damage > 0,
                "{}",
                def.name
            );
        }
        // The Unbreakable tag, however it is typed.
        let mut pick = ItemStack::new(item("wooden_pickaxe"), 1, 59);
        let mut tag = NbtCompound::new();
        tag.put_bool("Unbreakable", true);
        pick.tag = Some(tag);
        assert!(!is_item_stack_damageable(&pick));
        assert!(!damage_item(&mut pick, 1, &mut rand));
        assert_eq!(pick.damage, 59);
        let mut tag = NbtCompound::new();
        tag.put_int("Unbreakable", 1);
        pick.tag = Some(tag);
        assert!(!is_item_stack_damageable(&pick));
        // getByte keeps the low 8 bits: 256 is false.
        let mut tag = NbtCompound::new();
        tag.put_int("Unbreakable", 256);
        pick.tag = Some(tag);
        assert!(is_item_stack_damageable(&pick));
        let mut tag = NbtCompound::new();
        tag.put_bool("Unbreakable", false);
        pick.tag = Some(tag);
        assert!(is_item_stack_damageable(&pick));
        assert!(damage_item(&mut pick, 1, &mut rand));
    }

    #[test]
    fn unbreaking_spares_tools_three_times_out_of_four_at_level_three() {
        // Each point is negated when nextInt(level + 1) > 0; tools draw
        // nothing else.
        let mut pick = enchanted("diamond_pickaxe", &[(ENCH_UNBREAKING, 3)]);
        let mut rand = JavaRandom::new(1234);
        let mut oracle = rand.clone();
        let mut expected = 0;
        for _ in 0..4000 {
            assert!(!damage_item(&mut pick, 1, &mut rand));
            if oracle.next_int_bounded(4) == 0 {
                expected += 1;
            }
            assert_eq!(pick.damage, expected);
        }
        assert_eq!(rand.state(), oracle.state());
        // A quarter of the 4000 points, give or take.
        assert!((900..=1100).contains(&pick.damage), "{}", pick.damage);

        // Unbreaking I halves the damage, point by point.
        let mut sword = enchanted("diamond_sword", &[(ENCH_UNBREAKING, 1)]);
        let mut total = 0;
        for _ in 0..500 {
            let before = sword.damage;
            assert!(!damage_item(&mut sword, 2, &mut rand));
            let taken = (0..2).filter(|_| oracle.next_int_bounded(2) == 0).count() as i32;
            assert_eq!(sword.damage - before, taken);
            total += taken;
        }
        assert_eq!(rand.state(), oracle.state());
        assert!((420..=580).contains(&total), "{total}");
    }

    #[test]
    fn unbreaking_on_armor_takes_the_point_six_times_out_of_ten_first() {
        let mut chestplate = enchanted("diamond_chestplate", &[(ENCH_UNBREAKING, 3)]);
        let mut rand = JavaRandom::new(99);
        let mut oracle = rand.clone();
        let mut expected = 0;
        for _ in 0..500 {
            assert!(!damage_item(&mut chestplate, 1, &mut rand));
            // nextFloat() < 0.6F short-circuits the nextInt.
            if oracle.next_float() < 0.6 || oracle.next_int_bounded(4) == 0 {
                expected += 1;
            }
            assert_eq!(chestplate.damage, expected);
        }
        assert_eq!(rand.state(), oracle.state());
        // 0.6 + 0.4 / 4 = 70% of the points.
        assert!((310..=390).contains(&expected), "{expected}");
    }

    #[test]
    fn unbreaking_can_still_let_an_item_break() {
        let mut pick = enchanted("golden_pickaxe", &[(ENCH_UNBREAKING, 3)]);
        let mut rand = JavaRandom::new(7);
        let mut uses = 0;
        while !damage_item(&mut pick, 1, &mut rand) {
            uses += 1;
            assert!(uses < 10_000, "never broke");
        }
        // 33 points of damage at one in four: far more than 33 uses.
        assert!(uses > 33, "{uses}");
        assert_eq!(pick.damage, 0);
    }
}
