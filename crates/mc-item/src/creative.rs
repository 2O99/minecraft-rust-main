//! `CreativeTabs` and the item lists the creative inventory shows
//! (`Item.getSubItems` / `Block.getSubBlocks`, the brewed potions of
//! `ItemPotion.getSubItems` and the enchanted books
//! `CreativeTabs.addEnchantmentBooksToList` appends).

use crate::enchantment::{ENCHANTMENTS, EnchantmentType};
use crate::{ItemDef, ItemStack, all_items, item_by_name, potion};
use mc_nbt::{NbtCompound, NbtList};

/// `CreativeTabs.creativeTabArray`, by index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreativeTab {
    pub index: u8,
    /// `tabLabel` (`itemGroup.<label>` translates it).
    pub label: &'static str,
    /// `getIconItemStack`: item name and damage.
    pub icon: (&'static str, i32),
    /// `getBackgroundImageName` (`creative_inventory/tab_<name>`).
    pub background: &'static str,
    /// `shouldHidePlayerInventory` (false: no scroll bar).
    pub scrolls: bool,
    /// `drawInForegroundOfTab`
    pub title: bool,
}

const fn tab(index: u8, label: &'static str, icon: (&'static str, i32)) -> CreativeTab {
    CreativeTab {
        index,
        label,
        icon,
        background: "items.png",
        scrolls: true,
        title: true,
    }
}

pub const INVENTORY_TAB: u8 = 11;
pub const SEARCH_TAB: u8 = 5;

pub const TABS: [CreativeTab; 12] = [
    tab(0, "buildingBlocks", ("brick_block", 0)),
    // func_151243_f: the paeonia.
    tab(1, "decorations", ("double_plant", 5)),
    tab(2, "redstone", ("redstone", 0)),
    tab(3, "transportation", ("golden_rail", 0)),
    tab(4, "misc", ("lava_bucket", 0)),
    CreativeTab {
        background: "item_search.png",
        ..tab(5, "search", ("compass", 0))
    },
    tab(6, "food", ("apple", 0)),
    tab(7, "tools", ("iron_axe", 0)),
    tab(8, "combat", ("golden_sword", 0)),
    tab(9, "brewing", ("potion", 0)),
    tab(10, "materials", ("stick", 0)),
    CreativeTab {
        background: "inventory.png",
        scrolls: false,
        title: false,
        ..tab(11, "inventory", ("chest", 0))
    },
];

impl CreativeTab {
    /// `getTabColumn`
    pub fn column(&self) -> i32 {
        self.index as i32 % 6
    }

    /// `isTabInFirstRow`
    pub fn first_row(&self) -> bool {
        self.index < 6
    }

    /// `getTranslatedTabLabel`
    pub fn translation_key(&self) -> String {
        format!("itemGroup.{}", self.label)
    }

    pub fn icon_stack(&self) -> Option<ItemStack> {
        item_by_name(self.icon.0).map(|i| ItemStack::new(i, 1, self.icon.1))
    }
}

/// `EntityList.entityEggs`, in registration order: entity id, name,
/// primary and secondary colour.
pub const SPAWN_EGGS: [(i32, &str, u32, u32); 24] = [
    (50, "Creeper", 894731, 0),
    (51, "Skeleton", 12698049, 4802889),
    (52, "Spider", 3419431, 11013646),
    (54, "Zombie", 44975, 7969893),
    (55, "Slime", 5349438, 8306542),
    (56, "Ghast", 16382457, 12369084),
    (57, "PigZombie", 15373203, 5009705),
    (58, "Enderman", 1447446, 0),
    (59, "CaveSpider", 803406, 11013646),
    (60, "Silverfish", 7237230, 3158064),
    (61, "Blaze", 16167425, 16775294),
    (62, "LavaSlime", 3407872, 16579584),
    (65, "Bat", 4996656, 986895),
    (66, "Witch", 3407872, 5349438),
    (90, "Pig", 15771042, 14377823),
    (91, "Sheep", 15198183, 16758197),
    (92, "Cow", 4470310, 10592673),
    (93, "Chicken", 10592673, 16711680),
    (94, "Squid", 2243405, 7375001),
    (95, "Wolf", 14144467, 13545366),
    (96, "MushroomCow", 10489616, 12040119),
    (98, "Ozelot", 15720061, 5653556),
    (100, "EntityHorse", 12623485, 15656192),
    (120, "Villager", 5651507, 12422002),
];

/// The damage values `getSubItems` / `getSubBlocks` list for an item.
pub fn sub_damages(item: &ItemDef) -> Vec<i32> {
    let range = |n: i32| (0..n).collect();
    match item.block {
        Some(_) => match item.name {
            "wool"
            | "stained_hardened_clay"
            | "stained_glass"
            | "stained_glass_pane"
            | "carpet" => range(16),
            "planks" | "sapling" => range(6),
            "log" | "leaves" | "stonebrick" => range(4),
            "log2" | "leaves2" | "sand" | "cobblestone_wall" => range(2),
            "dirt" => vec![0, 2],
            "sandstone" | "quartz_block" | "anvil" => range(3),
            "red_flower" => range(9),
            "double_plant" | "monster_egg" => range(6),
            "tallgrass" => vec![1, 2],
            "stone_slab" => vec![0, 1, 3, 4, 5, 6, 7],
            "wooden_slab" => range(6),
            "double_stone_slab" | "double_wooden_slab" => Vec::new(),
            _ => vec![0],
        },
        None => match item.class {
            "ItemDye" => range(16),
            "ItemCoal" | "ItemAppleGold" => range(2),
            "ItemSkull" => range(5),
            // FishType: cod, salmon, clownfish, pufferfish; only the first
            // two cook.
            "ItemFishFood" if item.name == "cooked_fished" => range(2),
            "ItemFishFood" => range(4),
            "ItemMonsterPlacer" => SPAWN_EGGS.iter().map(|e| e.0).collect(),
            "ItemPotion" => potion::sub_damages(),
            _ => vec![0],
        },
    }
}

/// `Item.getSubItems`
pub fn sub_items(item: &'static ItemDef) -> Vec<ItemStack> {
    sub_damages(item)
        .into_iter()
        .map(|d| ItemStack::new(item, 1, d))
        .collect()
}

/// `ItemEnchantedBook.getEnchantedItemStack(new EnchantmentData(id,
/// level))`: a book storing one enchantment.
pub fn enchanted_book(id: u8, level: i16) -> Option<ItemStack> {
    let mut s = ItemStack::new(item_by_name("enchanted_book")?, 1, 0);
    let mut e = NbtCompound::new();
    e.put_short("id", id as i16);
    e.put_short("lvl", level);
    let mut list = NbtList::new();
    list.push_compound(e).ok()?;
    let mut tag = NbtCompound::new();
    tag.put_list("StoredEnchantments", list);
    s.tag = Some(tag);
    Some(s)
}

/// `CreativeTabs.func_111225_m`: the enchantment types whose books a tab
/// lists.
pub fn tab_enchantment_types(tab: u8) -> &'static [EnchantmentType] {
    use EnchantmentType as T;
    match tab {
        4 => &[T::All],
        7 => &[T::Digger, T::FishingRod, T::Breakable],
        8 => &[
            T::Armor,
            T::ArmorFeet,
            T::ArmorHead,
            T::ArmorLegs,
            T::ArmorTorso,
            T::Bow,
            T::Weapon,
        ],
        _ => &[],
    }
}

/// `CreativeTabs.displayAllReleventItems`: the tab's items in registry
/// order, then a book at the maximum level of each enchantment of the
/// tab's types (`addEnchantmentBooksToList`).
pub fn tab_items(tab: u8) -> Vec<ItemStack> {
    let types = tab_enchantment_types(tab);
    all_items()
        .filter(|i| i.creative_tab == Some(tab))
        .flat_map(sub_items)
        .chain(
            ENCHANTMENTS
                .iter()
                .filter(|e| types.contains(&e.kind))
                .filter_map(|e| enchanted_book(e.id, e.max_level as i16)),
        )
        .collect()
}

/// Every item on any tab, then every level of every enchantment as a
/// book (`GuiContainerCreative.func_147053_i` before the search filter).
pub fn searchable_items() -> Vec<ItemStack> {
    all_items()
        .filter(|i| i.creative_tab.is_some())
        .flat_map(sub_items)
        .chain(
            ENCHANTMENTS
                .iter()
                .flat_map(|e| (1..=e.max_level as i16).filter_map(|l| enchanted_book(e.id, l))),
        )
        .collect()
}

/// `ItemMonsterPlacer` colours for an entity id.
pub fn spawn_egg_colors(id: i32) -> Option<(u32, u32)> {
    SPAWN_EGGS.iter().find(|e| e.0 == id).map(|e| (e.2, e.3))
}

/// `EntityList.getStringFromID` for spawn eggs.
pub fn spawn_egg_entity(id: i32) -> Option<&'static str> {
    SPAWN_EGGS.iter().find(|e| e.0 == id).map(|e| e.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_hold_their_items_in_registry_order() {
        let blocks = tab_items(0);
        assert_eq!(blocks[0].item.name, "stone");
        assert!(
            blocks
                .iter()
                .any(|s| s.item.name == "planks" && s.damage == 5)
        );
        assert!(!blocks.iter().any(|s| s.item.name == "double_stone_slab"));
        let food = tab_items(6);
        assert_eq!(food[0].item.name, "apple");
        assert!(
            food.iter()
                .any(|s| s.item.name == "golden_apple" && s.damage == 1)
        );
        let misc = tab_items(4);
        assert_eq!(
            misc.iter().filter(|s| s.item.name == "spawn_egg").count(),
            24
        );
        assert!(tab_items(INVENTORY_TAB).is_empty());
        assert!(
            !searchable_items()
                .iter()
                .any(|s| s.item.name == "wheat" && s.item.block.is_some())
        );
    }

    #[test]
    fn brewing_lists_every_potion_and_tools_list_books() {
        let brewing = tab_items(9);
        let potions: Vec<i32> = brewing
            .iter()
            .filter(|s| s.item.name == "potion")
            .map(|s| s.damage)
            .collect();
        assert_eq!(&potions[..4], &[0, 8193, 8225, 8257]);
        assert_eq!(potions.len(), 57);
        // Tools: efficiency, silk touch, unbreaking, fortune, luck of the
        // sea and lure, each at its maximum level.
        let books: Vec<_> = tab_items(7)
            .into_iter()
            .filter(|s| s.item.name == "enchanted_book")
            .collect();
        assert_eq!(books.len(), 6);
        assert_eq!(crate::enchantment::enchantments(&books[0]), vec![(32, 5)]);
        assert!(tab_items(4).iter().all(|s| s.item.name != "enchanted_book"));
        let search = searchable_items();
        let all_books = search
            .iter()
            .filter(|s| s.item.name == "enchanted_book")
            .count();
        let levels: usize = ENCHANTMENTS.iter().map(|e| e.max_level as usize).sum();
        assert_eq!(all_books, levels);
    }

    #[test]
    fn tab_layout() {
        assert!(TABS[5].first_row() && TABS[5].column() == 5);
        assert!(!TABS[11].first_row() && TABS[11].column() == 5);
        assert_eq!(TABS[0].icon_stack().unwrap().item.name, "brick_block");
    }
}
