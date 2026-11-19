//! Items (`net.minecraft.item.Item`), item stacks and the player's
//! inventory (`InventoryPlayer`).
//!
//! Items with ids of 256 and up come from a table generated from the Java
//! source (`tools/gen_items.py`); block items (ids below 256) are derived
//! from the block table the way `Item.registerItems` derives them.

pub mod crafting;
pub mod creative;
pub mod enchantment;
mod generated;
pub mod inventory;
pub mod potion;
pub mod smelting;
pub mod stack;
pub mod tool;
pub mod tooltip;

pub use generated::ITEMS;
pub use inventory::InventoryPlayer;
pub use stack::ItemStack;

use mc_world::block::{BlockDef, block_by_id};
use std::sync::OnceLock;

/// `StatCollector`: how item names and descriptions are translated.
pub trait Translate {
    /// `translateToLocal`
    fn tr(&self, key: &str) -> String;
    /// `translateToLocalFormatted`: `String.format` over the translation.
    fn tr_format(&self, key: &str, args: &[&str]) -> String;
}

/// `ItemStack.field_111284_a`, `new DecimalFormat("#.###")`: at most
/// three decimals (rounded half-even) and no trailing zeros. Java takes
/// the decimal separator from the system locale; this always uses `.`.
pub fn decimal_format(v: f64) -> String {
    if !v.is_finite() {
        return if v.is_nan() {
            "\u{FFFD}".into()
        } else if v > 0.0 {
            "\u{221E}".into()
        } else {
            "-\u{221E}".into()
        };
    }
    let s = format!("{:.3}", v.abs());
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if v < 0.0 && s != "0" {
        format!("-{s}")
    } else {
        s.to_string()
    }
}

/// Java's `String.hashCode`.
pub fn java_string_hash(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

/// The order a Java 8 `HashMap` built with the default capacity iterates
/// string keys in (by bucket, `(h ^ h >>> 16) & (capacity − 1)`, then by
/// insertion), keeping the values of one key together in insertion order
/// the way a Guava `HashMultimap`'s `entries()` does.
pub fn java_hash_order<T>(items: Vec<T>, key: impl Fn(&T) -> &str) -> Vec<T> {
    let mut groups: Vec<(String, Vec<T>)> = Vec::new();
    for it in items {
        let k = key(&it).to_string();
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(it),
            None => groups.push((k, vec![it])),
        }
    }
    let capacity = java_hash_capacity(groups.len());
    groups.sort_by_key(|(k, _)| java_hash_bucket(java_string_hash(k), capacity));
    groups.into_iter().flat_map(|(_, v)| v).collect()
}

/// The table size of a Java 8 `HashMap` / `HashSet` made with the default
/// capacity once it has held `max_len` entries: 16, doubled each time the
/// entries pass three quarters of it (a table never shrinks).
pub fn java_hash_capacity(max_len: usize) -> usize {
    let mut capacity = 16usize;
    while max_len * 4 > capacity * 3 {
        capacity *= 2;
    }
    capacity
}

/// The bucket of a Java 8 `HashMap` of `capacity` a key with `hashCode`
/// `h` goes in (`(h ^ h >>> 16) & (capacity − 1)`). Iteration goes bucket by
/// bucket, each in the order its entries went in.
pub fn java_hash_bucket(h: i32, capacity: usize) -> usize {
    ((h ^ ((h as u32) >> 16) as i32) as u32 as usize) & (capacity - 1)
}

/// The static properties of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemDef {
    pub id: u16,
    /// Registry name, e.g. `"iron_sword"`.
    pub name: &'static str,
    /// The Java class, e.g. `"ItemSword"`.
    pub class: &'static str,
    /// `setUnlocalizedName` (`item.<x>.name`, or `tile.<x>.name` for blocks).
    pub unlocalized: &'static str,
    /// `setTextureName` (`textures/items/<x>.png`); `None` for block items.
    pub texture: Option<&'static str>,
    /// `getItemStackLimit`.
    pub max_stack: u8,
    /// `getMaxDamage`; 0 means the item takes no damage.
    pub max_damage: u16,
    /// `getHasSubtypes`: the damage value selects a variant.
    pub has_subtypes: bool,
    /// `isFull3D` (held like a tool).
    pub full_3d: bool,
    /// `ItemArmor`: (armor type 0 helmet … 3 boots, `damageReduceAmount`).
    pub armor: Option<(u8, u8)>,
    /// The block an `ItemBlock` places.
    pub block: Option<u16>,
    /// `getCreativeTab`: the `CreativeTabs` index, if any.
    pub creative_tab: Option<u8>,
}

impl ItemDef {
    /// `getUnlocalizedName()` + `.name`: the translation key of the
    /// undamaged item.
    pub fn translation_key(&self) -> String {
        let prefix = if self.block.is_some() { "tile" } else { "item" };
        format!("{prefix}.{}.name", self.unlocalized)
    }

    /// `isDamageable`
    pub fn is_damageable(&self) -> bool {
        self.max_damage > 0 && !self.has_subtypes
    }

    pub fn block_def(&self) -> Option<&'static BlockDef> {
        self.block.and_then(block_by_id)
    }
}

/// Blocks `Item.registerItems` gives no item.
const NO_ITEM: &[&str] = &[
    "air",
    "brewing_stand",
    "bed",
    "nether_wart",
    "cauldron",
    "flower_pot",
    "wheat",
    "reeds",
    "cake",
    "skull",
    "piston_head",
    "piston_extension",
    "lit_redstone_ore",
    "powered_repeater",
    "pumpkin_stem",
    "standing_sign",
    "powered_comparator",
    "tripwire",
    "lit_redstone_lamp",
    "melon_stem",
    "unlit_redstone_torch",
    "unpowered_comparator",
    "redstone_wire",
    "wall_sign",
    "unpowered_repeater",
    "iron_door",
    "wooden_door",
];

/// The `ItemBlock` subclass and translation key `registerItems` uses.
fn block_item_class(b: &BlockDef) -> (&'static str, &'static str, bool) {
    let multi = |un: &'static str| ("ItemMultiTexture", un, true);
    match b.name {
        "wool" => ("ItemCloth", "cloth", true),
        "stained_hardened_clay" => ("ItemCloth", "clayHardenedStained", true),
        "stained_glass" => ("ItemCloth", "stainedGlass", true),
        "stained_glass_pane" => ("ItemCloth", "stainedGlassPane", true),
        "carpet" => ("ItemCloth", "woolCarpet", true),
        "dirt" => multi("dirt"),
        "sand" => multi("sand"),
        "log" | "log2" => multi("log"),
        "planks" => multi("wood"),
        "monster_egg" => multi("monsterStoneEgg"),
        "stonebrick" => multi("stonebricksmooth"),
        "sandstone" => multi("sandStone"),
        "quartz_block" => multi("quartzBlock"),
        "stone_slab" | "double_stone_slab" => ("ItemSlab", "stoneSlab", true),
        "wooden_slab" | "double_wooden_slab" => ("ItemSlab", "woodSlab", true),
        "sapling" => multi("sapling"),
        "leaves" | "leaves2" => ("ItemLeaves", "leaves", true),
        "vine" => ("ItemColored", b.unlocalized, false),
        "tallgrass" => ("ItemColored", b.unlocalized, true),
        "yellow_flower" => multi("flower"),
        "red_flower" => multi("rose"),
        "snow_layer" => ("ItemSnow", b.unlocalized, false),
        "waterlily" => ("ItemLilyPad", b.unlocalized, false),
        "piston" | "sticky_piston" => ("ItemPiston", b.unlocalized, false),
        "cobblestone_wall" => multi("cobbleWall"),
        "anvil" => ("ItemAnvilBlock", "anvil", true),
        "double_plant" => ("ItemDoublePlant", "doublePlant", true),
        _ => ("ItemBlock", b.unlocalized, false),
    }
}

fn block_items() -> &'static [Option<ItemDef>] {
    static TABLE: OnceLock<Vec<Option<ItemDef>>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..256u16)
            .map(|id| {
                let b = block_by_id(id)?;
                if NO_ITEM.contains(&b.name) {
                    return None;
                }
                let (class, unlocalized, has_subtypes) = block_item_class(b);
                Some(ItemDef {
                    id,
                    name: b.name,
                    class,
                    unlocalized,
                    texture: None,
                    max_stack: 64,
                    max_damage: 0,
                    has_subtypes,
                    full_3d: false,
                    armor: None,
                    block: Some(id),
                    // ItemBlock.getCreativeTab → the block's tab.
                    creative_tab: b.creative_tab,
                })
            })
            .collect()
    })
}

/// `Item.getItemById`
pub fn item_by_id(id: u16) -> Option<&'static ItemDef> {
    if id < 256 {
        block_items()[id as usize].as_ref()
    } else {
        ITEMS
            .binary_search_by_key(&id, |i| i.id)
            .ok()
            .map(|i| &ITEMS[i])
    }
}

/// `Item.itemRegistry.getObject(name)` (without the `minecraft:` prefix).
pub fn item_by_name(name: &str) -> Option<&'static ItemDef> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    block_items()
        .iter()
        .flatten()
        .chain(ITEMS.iter())
        .find(|i| i.name == name)
}

/// Every registered item, by id.
pub fn all_items() -> impl Iterator<Item = &'static ItemDef> {
    block_items().iter().flatten().chain(ITEMS.iter())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_format_matches_java() {
        // Values from `new DecimalFormat("#.###")` under the ROOT locale.
        for (v, s) in [
            (0.5, "0.5"),
            (20.000000298023224, "20"),
            (130.0, "130"),
            (0.0625, "0.062"),
            (0.1875, "0.188"),
            (2.0005, "2.001"),
            (0.0, "0"),
            (0.0004, "0"),
            (9.9996, "10"),
            (-0.5, "-0.5"),
            (1234567.891, "1234567.891"),
        ] {
            assert_eq!(decimal_format(v), s, "{v}");
        }
    }

    #[test]
    fn java_hash_order_follows_hash_map_buckets() {
        assert_eq!(java_string_hash("generic.attackDamage"), {
            let mut h = 0i32;
            for c in "generic.attackDamage".chars() {
                h = h.wrapping_mul(31).wrapping_add(c as i32);
            }
            h
        });
        let keys = [
            "generic.movementSpeed",
            "generic.attackDamage",
            "generic.maxHealth",
        ];
        let bucket = |k: &str| {
            let h = java_string_hash(k);
            (h ^ ((h as u32) >> 16) as i32) & 15
        };
        let ordered = java_hash_order(keys.to_vec(), |k| k);
        assert!(ordered.windows(2).all(|w| bucket(w[0]) <= bucket(w[1])));
        assert_eq!(
            java_hash_order(vec![("a", 1), ("b", 2), ("a", 3)], |p| p.0).len(),
            3
        );
    }

    #[test]
    fn items_are_sorted_and_unique() {
        assert!(ITEMS.windows(2).all(|w| w[0].id < w[1].id));
    }

    #[test]
    fn tools_and_armor_take_material_durability() {
        let pick = item_by_name("diamond_pickaxe").unwrap();
        assert_eq!((pick.id, pick.max_stack, pick.max_damage), (278, 1, 1561));
        assert!(pick.full_3d && pick.is_damageable());
        let helm = item_by_id(310).unwrap();
        assert_eq!((helm.max_damage, helm.armor), (363, Some((0, 3))));
        assert_eq!(item_by_name("bucket").unwrap().max_stack, 16);
        assert_eq!(item_by_name("snowball").unwrap().max_stack, 16);
        assert_eq!(item_by_name("record_13").unwrap().max_stack, 1);
        assert!(item_by_name("dye").unwrap().has_subtypes);
    }

    #[test]
    fn block_items_follow_register_items() {
        let stone = item_by_id(1).unwrap();
        assert_eq!(stone.translation_key(), "tile.stone.name");
        assert_eq!(stone.block, Some(1));
        assert!(
            item_by_name("wheat").map(|i| i.id) != Some(59),
            "the crop has no item"
        );
        assert!(item_by_id(55).is_none(), "redstone wire");
        assert_eq!(item_by_id(35).unwrap().class, "ItemCloth");
        assert_eq!(item_by_id(5).unwrap().translation_key(), "tile.wood.name");
        assert_eq!(item_by_name("minecraft:apple").unwrap().id, 260);
        assert_eq!(
            item_by_id(260).unwrap().translation_key(),
            "item.apple.name"
        );
    }
}
