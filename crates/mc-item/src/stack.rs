//! `ItemStack`

use crate::{ItemDef, item_by_id};
use mc_nbt::NbtCompound;

/// `net.minecraft.item.ItemStack`.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemStack {
    pub item: &'static ItemDef,
    /// `stackSize` (vanilla keeps it as an int; saves store a byte).
    pub size: i32,
    /// `itemDamage`: durability used, or the variant for items with subtypes.
    pub damage: i32,
    /// `stackTagCompound`
    pub tag: Option<NbtCompound>,
    /// `animationsToGo`: the bob a slot plays when an item is picked up.
    pub animations_to_go: i32,
}

impl ItemStack {
    pub fn new(item: &'static ItemDef, size: i32, damage: i32) -> Self {
        ItemStack {
            item,
            size,
            damage: damage.max(0),
            tag: None,
            animations_to_go: 0,
        }
    }

    /// `ItemStack.loadItemStackFromNBT`: `None` for an unknown item id.
    pub fn from_nbt(c: &NbtCompound) -> Option<Self> {
        let id = c.get_short("id")? as u16;
        let item = item_by_id(id)?;
        let mut s = ItemStack::new(
            item,
            c.get_byte("Count").unwrap_or(0) as i32,
            c.get_short("Damage").unwrap_or(0) as i32,
        );
        s.tag = c.get_compound("tag").cloned();
        Some(s)
    }

    /// `writeToNBT`
    pub fn write_nbt(&self, c: &mut NbtCompound) {
        c.put_short("id", self.item.id as i16);
        c.put_byte("Count", self.size as i8);
        c.put_short("Damage", self.damage as i16);
        if let Some(t) = &self.tag {
            c.put_compound("tag", t.clone());
        }
    }

    /// `getMaxStackSize`
    pub fn max_stack(&self) -> i32 {
        self.item.max_stack as i32
    }

    /// `isStackable`
    pub fn is_stackable(&self) -> bool {
        self.max_stack() > 1 && (!self.item.is_damageable() || !self.is_damaged())
    }

    /// `isItemDamaged`
    pub fn is_damaged(&self) -> bool {
        self.item.is_damageable() && self.damage > 0
    }

    /// `getHasSubtypes`
    pub fn has_subtypes(&self) -> bool {
        self.item.has_subtypes
    }

    /// `isItemEqual`: same item and, for variants, the same damage.
    pub fn is_item_equal(&self, other: &ItemStack) -> bool {
        self.item.id == other.item.id && self.damage == other.damage
    }

    /// `areItemStackTagsEqual`
    pub fn tags_equal(&self, other: &ItemStack) -> bool {
        self.tag == other.tag
    }

    /// The custom name in `display.Name`, if the stack has one.
    pub fn display_name_tag(&self) -> Option<&str> {
        self.tag
            .as_ref()?
            .get_compound("display")?
            .get_string("Name")
    }

    /// `getUnlocalizedName` + `.name` for this variant.
    pub fn translation_key(&self) -> String {
        crate::stack::variant_key(self.item, self.damage)
            .unwrap_or_else(|| self.item.translation_key())
    }
}

/// `ItemDye.field_150923_a`: dye colour names by damage.
pub const DYE_NAMES: [&str; 16] = [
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
    "lightBlue",
    "magenta",
    "orange",
    "white",
];

/// The variant translation keys of the common subtype items
/// (`getUnlocalizedName(ItemStack)` overrides).
fn variant_key(item: &ItemDef, damage: i32) -> Option<String> {
    let d = damage.clamp(0, 15) as usize;
    fn pick<'a>(names: &[&'a str], damage: i32) -> Option<&'a str> {
        names.get(damage.max(0) as usize).or(names.first()).copied()
    }
    let pick = |names: &[&'static str]| pick(names, damage);
    let key = match (item.class, item.name) {
        // BlockColored.func_150032_b: wool colours run backwards.
        ("ItemCloth", _) => format!("tile.{}.{}", item.unlocalized, DYE_NAMES[15 - d]),
        ("ItemDye", _) => format!("item.{}.{}", item.unlocalized, DYE_NAMES[d]),
        ("ItemCoal", _) => (if damage == 1 {
            "item.charcoal"
        } else {
            "item.coal"
        })
        .to_string(),
        (_, "planks") => format!(
            "tile.wood.{}",
            pick(&["oak", "spruce", "birch", "jungle", "acacia", "big_oak"])?
        ),
        (_, "sapling") => format!(
            "tile.sapling.{}",
            pick(&["oak", "spruce", "birch", "jungle", "acacia", "roofed_oak"])?
        ),
        (_, "log") => format!("tile.log.{}", pick(&["oak", "spruce", "birch", "jungle"])?),
        (_, "log2") => format!("tile.log.{}", pick(&["acacia", "big_oak"])?),
        (_, "leaves") => format!(
            "tile.leaves.{}",
            pick(&["oak", "spruce", "birch", "jungle"])?
        ),
        (_, "leaves2") => format!("tile.leaves.{}", pick(&["acacia", "big_oak"])?),
        (_, "sand") => format!("tile.sand.{}", pick(&["default", "red"])?),
        (_, "dirt") => format!("tile.dirt.{}", pick(&["default", "default", "podzol"])?),
        (_, "sandstone") => format!(
            "tile.sandStone.{}",
            pick(&["default", "chiseled", "smooth"])?
        ),
        (_, "stonebrick") => format!(
            "tile.stonebricksmooth.{}",
            pick(&["default", "mossy", "cracked", "chiseled"])?
        ),
        (_, "red_flower") => format!(
            "tile.flower2.{}",
            pick(&[
                "poppy",
                "blueOrchid",
                "allium",
                "houstonia",
                "tulipRed",
                "tulipOrange",
                "tulipWhite",
                "tulipPink",
                "oxeyeDaisy"
            ])?
        ),
        (_, "yellow_flower") => "tile.flower1.dandelion".to_string(),
        (_, "double_plant") => format!(
            "tile.doublePlant.{}",
            pick(&["sunflower", "syringa", "grass", "fern", "rose", "paeonia"])?
        ),
        (_, "tallgrass") => format!("tile.tallgrass.{}", pick(&["shrub", "grass", "fern"])?),
        (_, "stone_slab") | (_, "double_stone_slab") => format!(
            "tile.stoneSlab.{}",
            pick(&[
                "stone",
                "sand",
                "wood",
                "cobble",
                "brick",
                "smoothStoneBrick",
                "netherBrick",
                "quartz"
            ])?
        ),
        (_, "wooden_slab") | (_, "double_wooden_slab") => format!(
            "tile.woodSlab.{}",
            pick(&["oak", "spruce", "birch", "jungle", "acacia", "big_oak"])?
        ),
        ("ItemAppleGold", _) => return None,
        _ => return None,
    };
    Some(format!("{key}.name"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_by_name;

    #[test]
    fn nbt_round_trip() {
        let mut s = ItemStack::new(item_by_name("diamond_sword").unwrap(), 1, 17);
        let mut tag = NbtCompound::new();
        tag.put_int("RepairCost", 2);
        s.tag = Some(tag);
        let mut c = NbtCompound::new();
        s.write_nbt(&mut c);
        assert_eq!(ItemStack::from_nbt(&c), Some(s));
        c.put_short("id", 4000);
        assert_eq!(ItemStack::from_nbt(&c), None);
    }

    #[test]
    fn damaged_tools_do_not_stack() {
        let mut s = ItemStack::new(item_by_name("iron_sword").unwrap(), 1, 0);
        assert!(!s.is_stackable());
        s = ItemStack::new(item_by_name("stone").unwrap(), 1, 0);
        assert!(s.is_stackable() && !s.is_damaged());
    }

    #[test]
    fn variant_names() {
        let wool = ItemStack::new(item_by_name("wool").unwrap(), 1, 14);
        assert_eq!(wool.translation_key(), "tile.cloth.red.name");
        let dye = ItemStack::new(item_by_name("dye").unwrap(), 1, 4);
        assert_eq!(dye.translation_key(), "item.dyePowder.blue.name");
        let planks = ItemStack::new(item_by_name("planks").unwrap(), 1, 2);
        assert_eq!(planks.translation_key(), "tile.wood.birch.name");
        let apple = ItemStack::new(item_by_name("apple").unwrap(), 1, 0);
        assert_eq!(apple.translation_key(), "item.apple.name");
    }
}
