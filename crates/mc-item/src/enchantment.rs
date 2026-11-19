//! `Enchantment`: the registry of enchantments (ids, translation keys,
//! weights, maximum levels and what they apply to), and the parts of
//! `EnchantmentHelper` that read levels off stacks.

use crate::ItemStack;
use mc_nbt::{NbtCompound, NbtList, NbtTag};

/// `EnumEnchantmentType`: what an enchantment can be put on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnchantmentType {
    All,
    Armor,
    ArmorFeet,
    ArmorLegs,
    ArmorTorso,
    ArmorHead,
    Weapon,
    Digger,
    FishingRod,
    Breakable,
    Bow,
}

/// `EnumCreatureAttribute`: the kind of creature a weapon hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreatureAttribute {
    #[default]
    Undefined,
    Undead,
    Arthropod,
}

/// One registered enchantment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Enchantment {
    /// `effectId`
    pub id: u8,
    /// `getName()`: the translation key.
    pub name: &'static str,
    /// `getWeight()`
    pub weight: u8,
    /// `getMaxLevel()`
    pub max_level: u8,
    /// `type`
    pub kind: EnchantmentType,
}

pub const PROTECTION: i16 = 0;
pub const FIRE_PROTECTION: i16 = 1;
pub const FEATHER_FALLING: i16 = 2;
pub const BLAST_PROTECTION: i16 = 3;
pub const PROJECTILE_PROTECTION: i16 = 4;
pub const RESPIRATION: i16 = 5;
pub const AQUA_AFFINITY: i16 = 6;
pub const THORNS: i16 = 7;
pub const SHARPNESS: i16 = 16;
pub const SMITE: i16 = 17;
pub const BANE_OF_ARTHROPODS: i16 = 18;
pub const KNOCKBACK: i16 = 19;
pub const FIRE_ASPECT: i16 = 20;
pub const LOOTING: i16 = 21;
pub const EFFICIENCY: i16 = 32;
pub const SILK_TOUCH: i16 = 33;
pub const UNBREAKING: i16 = 34;
pub const FORTUNE: i16 = 35;
pub const POWER: i16 = 48;
pub const PUNCH: i16 = 49;
pub const FLAME: i16 = 50;
pub const INFINITY: i16 = 51;
pub const LUCK_OF_THE_SEA: i16 = 61;
pub const LURE: i16 = 62;

const fn ench(
    id: u8,
    name: &'static str,
    weight: u8,
    max_level: u8,
    kind: EnchantmentType,
) -> Enchantment {
    Enchantment {
        id,
        name,
        weight,
        max_level,
        kind,
    }
}

use EnchantmentType as T;

/// `Enchantment.enchantmentsList`, in id order (`enchantmentsBookList`).
pub static ENCHANTMENTS: [Enchantment; 24] = [
    ench(0, "enchantment.protect.all", 10, 4, T::Armor),
    ench(1, "enchantment.protect.fire", 5, 4, T::Armor),
    ench(2, "enchantment.protect.fall", 5, 4, T::ArmorFeet),
    ench(3, "enchantment.protect.explosion", 2, 4, T::Armor),
    ench(4, "enchantment.protect.projectile", 5, 4, T::Armor),
    ench(5, "enchantment.oxygen", 2, 3, T::ArmorHead),
    ench(6, "enchantment.waterWorker", 2, 1, T::ArmorHead),
    ench(7, "enchantment.thorns", 1, 3, T::ArmorTorso),
    ench(16, "enchantment.damage.all", 10, 5, T::Weapon),
    ench(17, "enchantment.damage.undead", 5, 5, T::Weapon),
    ench(18, "enchantment.damage.arthropods", 5, 5, T::Weapon),
    ench(19, "enchantment.knockback", 5, 2, T::Weapon),
    ench(20, "enchantment.fire", 2, 2, T::Weapon),
    ench(21, "enchantment.lootBonus", 2, 3, T::Weapon),
    ench(32, "enchantment.digging", 10, 5, T::Digger),
    ench(33, "enchantment.untouching", 1, 1, T::Digger),
    ench(34, "enchantment.durability", 5, 3, T::Breakable),
    ench(35, "enchantment.lootBonusDigger", 2, 3, T::Digger),
    ench(48, "enchantment.arrowDamage", 10, 5, T::Bow),
    ench(49, "enchantment.arrowKnockback", 2, 2, T::Bow),
    ench(50, "enchantment.arrowFire", 2, 1, T::Bow),
    ench(51, "enchantment.arrowInfinite", 1, 1, T::Bow),
    ench(61, "enchantment.lootBonusFishing", 2, 3, T::FishingRod),
    ench(62, "enchantment.fishingSpeed", 2, 3, T::FishingRod),
];

/// `Enchantment.enchantmentsList[id]`
pub fn by_id(id: i32) -> Option<&'static Enchantment> {
    ENCHANTMENTS.iter().find(|e| e.id as i32 == id)
}

impl Enchantment {
    /// `getTranslatedName(level)`'s keys: the name and
    /// `enchantment.level.<level>`, joined by a space once translated.
    pub fn level_key(level: i32) -> String {
        format!("enchantment.level.{level}")
    }

    /// `func_152376_a(level, attribute)`: the extra damage a weapon
    /// enchantment deals to a kind of creature.
    pub fn damage_bonus(&self, level: i32, attribute: CreatureAttribute) -> f32 {
        match (self.id as i16, attribute) {
            (SHARPNESS, _) => level as f32 * 1.25,
            (SMITE, CreatureAttribute::Undead)
            | (BANE_OF_ARTHROPODS, CreatureAttribute::Arthropod) => level as f32 * 2.5,
            _ => 0.0,
        }
    }
}

/// `NBTPrimitive.func_150289_e`: any number as a Java `short`.
fn java_short(tag: Option<&NbtTag>) -> i16 {
    match tag {
        Some(NbtTag::Byte(v)) => *v as i16,
        Some(NbtTag::Short(v)) => *v,
        Some(NbtTag::Int(v)) => *v as i16,
        Some(NbtTag::Long(v)) => *v as i16,
        Some(NbtTag::Float(v)) => (v.floor() as i32) as i16,
        Some(NbtTag::Double(v)) => (v.floor() as i32) as i16,
        _ => 0,
    }
}

/// `NBTTagList.getCompoundTagAt`: the compounds of a list (none for a list
/// of anything else).
fn compounds(list: &NbtList) -> impl Iterator<Item = &NbtCompound> {
    list.iter().filter_map(NbtTag::as_compound)
}

/// The `(id, lvl)` pairs of an enchantment list.
pub fn list_levels(list: &NbtList) -> Vec<(i16, i16)> {
    compounds(list)
        .map(|c| (java_short(c.get("id")), java_short(c.get("lvl"))))
        .collect()
}

/// `ItemStack.getEnchantmentTagList`: the `ench` list.
pub fn enchantment_tags(stack: &ItemStack) -> Option<&NbtList> {
    stack.tag.as_ref()?.get_list("ench")
}

/// `ItemEnchantedBook.func_92110_g`: a book's `StoredEnchantments`.
pub fn stored_enchantments(stack: &ItemStack) -> Option<&NbtList> {
    stack.tag.as_ref()?.get_list("StoredEnchantments")
}

/// `ItemStack.isItemEnchanted`
pub fn is_enchanted(stack: &ItemStack) -> bool {
    stack
        .tag
        .as_ref()
        .is_some_and(|t| t.get("ench").is_some_and(|e| matches!(e, NbtTag::List(_))))
}

/// `EnchantmentHelper.getEnchantmentLevel`: the level of `id` on a stack
/// (the first entry with that id), 0 without one.
pub fn level(id: i16, stack: Option<&ItemStack>) -> i32 {
    let Some(list) = stack.and_then(enchantment_tags) else {
        return 0;
    };
    list_levels(list)
        .into_iter()
        .find(|(i, _)| *i == id)
        .map_or(0, |(_, l)| l as i32)
}

/// `EnchantmentHelper.getMaxEnchantmentLevel`: the highest level of `id`
/// on any of the stacks.
pub fn max_level<'a>(id: i16, stacks: impl IntoIterator<Item = Option<&'a ItemStack>>) -> i32 {
    stacks
        .into_iter()
        .map(|s| level(id, s))
        .max()
        .unwrap_or(0)
        .max(0)
}

/// `EnchantmentHelper.getEnchantments`: the `(id, level)` pairs of a stack
/// (a book's stored ones), later entries replacing earlier ones of the same
/// id.
pub fn enchantments(stack: &ItemStack) -> Vec<(i16, i16)> {
    let list = if stack.item.name == "enchanted_book" {
        stored_enchantments(stack)
    } else {
        enchantment_tags(stack)
    };
    let mut out: Vec<(i16, i16)> = Vec::new();
    for (id, lvl) in list.map(list_levels).unwrap_or_default() {
        match out.iter_mut().find(|(i, _)| *i == id) {
            Some(e) => e.1 = lvl,
            None => out.push((id, lvl)),
        }
    }
    out
}

/// `EnchantmentHelper.func_152377_a`: the extra damage the stack's
/// enchantments deal to a kind of creature.
pub fn living_modifier(stack: Option<&ItemStack>, attribute: CreatureAttribute) -> f32 {
    let Some(list) = stack.and_then(enchantment_tags) else {
        return 0.0;
    };
    list_levels(list)
        .into_iter()
        .filter_map(|(id, lvl)| by_id(id as i32).map(|e| e.damage_bonus(lvl as i32, attribute)))
        .sum()
}

/// `EnumEnchantmentType.canEnchantItem` for the item of `stack`.
pub fn can_enchant(kind: EnchantmentType, stack: &ItemStack) -> bool {
    let item = stack.item;
    match kind {
        EnchantmentType::All => true,
        EnchantmentType::Breakable if item.is_damageable() => true,
        _ => {
            if let Some((slot, _)) = item.armor {
                kind == EnchantmentType::Armor
                    || matches!(
                        (slot, kind),
                        (0, EnchantmentType::ArmorHead)
                            | (1, EnchantmentType::ArmorTorso)
                            | (2, EnchantmentType::ArmorLegs)
                            | (3, EnchantmentType::ArmorFeet)
                    )
            } else {
                match item.class {
                    "ItemSword" => kind == EnchantmentType::Weapon,
                    "ItemTool" | "ItemPickaxe" | "ItemAxe" | "ItemSpade" => {
                        kind == EnchantmentType::Digger
                    }
                    "ItemBow" => kind == EnchantmentType::Bow,
                    "ItemFishingRod" => kind == EnchantmentType::FishingRod,
                    _ => false,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_by_name;

    fn enchanted(name: &str, list: &[(i16, i16)]) -> ItemStack {
        let mut s = ItemStack::new(item_by_name(name).unwrap(), 1, 0);
        let mut l = NbtList::new();
        for &(id, lvl) in list {
            let mut c = NbtCompound::new();
            c.put_short("id", id);
            c.put_short("lvl", lvl);
            l.push_compound(c).unwrap();
        }
        let mut tag = NbtCompound::new();
        tag.put_list("ench", l);
        s.tag = Some(tag);
        s
    }

    #[test]
    fn the_registry_matches_enchantment_java() {
        assert_eq!(ENCHANTMENTS.len(), 24);
        let sharp = by_id(16).unwrap();
        assert_eq!(
            (sharp.name, sharp.max_level, sharp.weight),
            ("enchantment.damage.all", 5, 10)
        );
        assert_eq!(by_id(2).unwrap().kind, EnchantmentType::ArmorFeet);
        assert_eq!(by_id(34).unwrap().name, "enchantment.durability");
        assert!(by_id(8).is_none());
        assert_eq!(Enchantment::level_key(3), "enchantment.level.3");
    }

    #[test]
    fn levels_come_from_the_ench_list() {
        let helmet = enchanted("diamond_helmet", &[(0, 4), (5, 3)]);
        assert_eq!(level(RESPIRATION, Some(&helmet)), 3);
        assert_eq!(level(THORNS, Some(&helmet)), 0);
        assert_eq!(level(RESPIRATION, None), 0);
        let boots = enchanted("diamond_boots", &[(2, 4)]);
        assert_eq!(
            max_level(RESPIRATION, [Some(&boots), Some(&helmet), None]),
            3
        );
        assert!(is_enchanted(&helmet));
        assert_eq!(enchantments(&helmet), vec![(0, 4), (5, 3)]);
    }

    #[test]
    fn sharpness_adds_a_quarter_heart_and_more_per_level() {
        let sword = enchanted("diamond_sword", &[(16, 5), (20, 2)]);
        assert_eq!(
            living_modifier(Some(&sword), CreatureAttribute::Undefined),
            6.25
        );
        let smite = enchanted("iron_sword", &[(17, 2)]);
        assert_eq!(
            living_modifier(Some(&smite), CreatureAttribute::Undefined),
            0.0
        );
        assert_eq!(
            living_modifier(Some(&smite), CreatureAttribute::Undead),
            5.0
        );
    }

    #[test]
    fn enchantment_types_pick_their_items() {
        let sword = ItemStack::new(item_by_name("iron_sword").unwrap(), 1, 0);
        let helmet = ItemStack::new(item_by_name("iron_helmet").unwrap(), 1, 0);
        assert!(can_enchant(EnchantmentType::Weapon, &sword));
        assert!(can_enchant(EnchantmentType::Breakable, &sword));
        assert!(!can_enchant(EnchantmentType::Armor, &sword));
        assert!(can_enchant(EnchantmentType::ArmorHead, &helmet));
        assert!(!can_enchant(EnchantmentType::ArmorFeet, &helmet));
    }
}
