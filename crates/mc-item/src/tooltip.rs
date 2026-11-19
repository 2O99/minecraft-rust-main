//! `ItemStack.getTooltip`, `getDisplayName`, `getRarity` and `hasEffect`,
//! with the `Item.getItemStackDisplayName` and `addInformation` overrides
//! of the item classes that have them.
//!
//! CheatBreaker's `getTooltip` lets a server hide parts of a tooltip
//! through the stack's `hidden` compound (`ItemFlag`), and draws the
//! attribute lines only while its Show Modifiers setting is on.

use crate::enchantment::{self, CreatureAttribute};
use crate::{ItemStack, Translate, decimal_format, potion, stack::DYE_NAMES, tool};
use mc_nbt::{NbtCompound, NbtList, NbtTag};

/// `EnumRarity`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    /// `rarityColor`: the formatting code a tooltip's first line takes.
    pub fn color_code(self) -> &'static str {
        match self {
            Rarity::Common => "§f",
            Rarity::Uncommon => "§e",
            Rarity::Rare => "§b",
            Rarity::Epic => "§d",
        }
    }
}

/// `ItemStack.getRarity`
pub fn rarity(stack: &ItemStack) -> Rarity {
    match stack.item.class {
        "ItemAppleGold" if stack.damage == 0 => Rarity::Rare,
        "ItemAppleGold" => Rarity::Epic,
        "ItemRecord" => Rarity::Rare,
        "ItemEnchantedBook"
            if enchantment::stored_enchantments(stack).is_some_and(|l| !l.is_empty()) =>
        {
            Rarity::Uncommon
        }
        _ if enchantment::is_enchanted(stack) => Rarity::Rare,
        _ => Rarity::Common,
    }
}

/// `ItemStack.hasEffect`: whether the stack is drawn with the enchantment
/// glint.
pub fn has_effect(stack: &ItemStack) -> bool {
    match stack.item.class {
        "ItemExpBottle" | "ItemEditableBook" | "ItemEnchantedBook" | "ItemSimpleFoiled" => true,
        "ItemAppleGold" => stack.damage > 0,
        "ItemPotion" => potion::has_effect(stack),
        _ => enchantment::is_enchanted(stack),
    }
}

/// `ItemStack.hasDisplayName`: a `display.Name` string.
pub fn has_display_name(stack: &ItemStack) -> bool {
    stack.display_name_tag().is_some()
}

/// `Item.getItemStackDisplayName`: the item's own name for the stack.
pub fn item_display_name(stack: &ItemStack, t: &dyn Translate) -> String {
    let plain = || t.tr(&stack.translation_key()).trim().to_string();
    let tag = stack.tag.as_ref();
    match stack.item.class {
        "ItemPotion" => potion::display_name(stack, t),
        // ItemEditableBook: the book's title.
        "ItemEditableBook" => match tag.and_then(|t| t.get_string("title")) {
            Some(title) if !title.is_empty() => title.to_string(),
            _ => plain(),
        },
        // "Spawn" and the entity's name.
        "ItemMonsterPlacer" => {
            let name = plain();
            match crate::creative::spawn_egg_entity(stack.damage) {
                Some(e) => format!("{name} {}", t.tr(&format!("entity.{e}.name"))),
                None => name,
            }
        }
        // ItemSkull: a player head names its owner.
        "ItemSkull" if stack.damage == 3 => {
            let owner = match tag.and_then(|t| t.get("SkullOwner")) {
                Some(NbtTag::Compound(c)) => c.get_string("Name").map(str::to_string),
                Some(NbtTag::String(s)) => Some(s.clone()),
                _ => None,
            };
            match owner {
                Some(o) => t.tr_format("item.skull.player.name", &[&o]),
                None => plain(),
            }
        }
        _ => plain(),
    }
}

/// `ItemStack.getDisplayName`: the custom name, else the item's name.
pub fn display_name(stack: &ItemStack, t: &dyn Translate) -> String {
    match stack.display_name_tag() {
        Some(n) => n.to_string(),
        None => item_display_name(stack, t),
    }
}

/// `ItemFlag`: the parts of a tooltip a server can hide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemFlag {
    DisplayName,
    ItemStackInformation,
    Enchantments,
    Color,
    Lore,
    AttributeModifiers,
    Unbreakable,
    Durability,
}

impl ItemFlag {
    fn name(self) -> &'static str {
        match self {
            ItemFlag::DisplayName => "DISPLAY_NAME",
            ItemFlag::ItemStackInformation => "ITEM_STACK_INFORMATION",
            ItemFlag::Enchantments => "ENCHANTMENTS",
            ItemFlag::Color => "COLOR",
            ItemFlag::Lore => "LORE",
            ItemFlag::AttributeModifiers => "ATTRIBUTE_MODIFIERS",
            ItemFlag::Unbreakable => "UNBREAKABLE",
            ItemFlag::Durability => "DURABILITY",
        }
    }
}

/// `ItemStack.isCorrectFlag`: a part shows unless `hidden.<FLAG>` is 1.
fn shows(stack: &ItemStack, flag: ItemFlag) -> bool {
    let Some(hidden) = stack.tag.as_ref().and_then(|t| t.get("hidden")) else {
        return true;
    };
    // getCompoundTag: anything but a compound reads as an empty one.
    let Some(hidden) = hidden.as_compound() else {
        return true;
    };
    match hidden.get(flag.name()) {
        None => true,
        Some(v) => java_byte(Some(v)) != 1,
    }
}

/// `NBTPrimitive.func_150290_f`: any number tag as a Java `byte`.
fn java_byte(tag: Option<&NbtTag>) -> i8 {
    match tag {
        Some(NbtTag::Byte(v)) => *v,
        Some(NbtTag::Short(v)) => *v as i8,
        Some(NbtTag::Int(v)) => *v as i8,
        Some(NbtTag::Long(v)) => *v as i8,
        Some(NbtTag::Float(v)) => (v.floor() as i32) as i8,
        Some(NbtTag::Double(v)) => (v.floor() as i32) as i8,
        _ => 0,
    }
}

/// `NBTTagCompound.getTagList(key, 10)`: the compounds of a list (none if
/// it holds anything else).
fn compound_list<'a>(c: &'a NbtCompound, key: &str) -> Vec<&'a NbtCompound> {
    c.get_list(key)
        .map(|l| l.iter().filter_map(NbtTag::as_compound).collect())
        .unwrap_or_default()
}

/// `NBTTagCompound.getIntArray`
fn int_array<'a>(c: &'a NbtCompound, key: &str) -> &'a [i32] {
    c.get_int_array(key).unwrap_or(&[])
}

/// `ItemDye.field_150922_c`: the firework colours of the dyes.
const DYE_FIREWORK_COLORS: [i32; 16] = [
    1973019, 11743532, 3887386, 5320730, 2437522, 8073150, 2651799, 11250603, 4408131, 14188952,
    4312372, 14602026, 6719955, 12801229, 15435844, 15790320,
];

/// `ItemFireworkCharge.func_150902_a`: the lines describing an explosion.
pub fn explosion_lines(e: &NbtCompound, t: &dyn Translate) -> Vec<String> {
    let mut lines = Vec::new();
    let kind = java_byte(e.get("Type"));
    lines.push(if (0..=4).contains(&kind) {
        t.tr(&format!("item.fireworksCharge.type.{kind}"))
            .trim()
            .to_string()
    } else {
        t.tr("item.fireworksCharge.type").trim().to_string()
    });
    let names = |colors: &[i32]| {
        colors
            .iter()
            .map(|c| match DYE_FIREWORK_COLORS.iter().position(|d| d == c) {
                Some(i) => t.tr(&format!("item.fireworksCharge.{}", DYE_NAMES[i])),
                None => t.tr("item.fireworksCharge.customColor"),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let colors = int_array(e, "Colors");
    if !colors.is_empty() {
        lines.push(names(colors));
    }
    let fade = int_array(e, "FadeColors");
    if !fade.is_empty() {
        lines.push(format!(
            "{} {}",
            t.tr("item.fireworksCharge.fadeTo"),
            names(fade)
        ));
    }
    if java_byte(e.get("Trail")) != 0 {
        lines.push(t.tr("item.fireworksCharge.trail"));
    }
    if java_byte(e.get("Flicker")) != 0 {
        lines.push(t.tr("item.fireworksCharge.flicker"));
    }
    lines
}

/// `Item.addInformation` and its overrides.
pub fn add_information(stack: &ItemStack, t: &dyn Translate, lines: &mut Vec<String>) {
    let tag = stack.tag.as_ref();
    match stack.item.class {
        "ItemPotion" => potion::add_information(stack, t, lines),
        // ItemEnchantedBook: the stored enchantments.
        "ItemEnchantedBook" => {
            if let Some(list) = enchantment::stored_enchantments(stack) {
                for (id, lvl) in enchantment::list_levels(list) {
                    if let Some(e) = enchantment::by_id(id as i32) {
                        lines.push(translated_name(e, lvl as i32, t));
                    }
                }
            }
        }
        // ItemEditableBook: "by <author>".
        "ItemEditableBook" => {
            if let Some(author) = tag.and_then(|t| t.get_string("author"))
                && !author.is_empty()
            {
                lines.push(format!("§7{}", t.tr_format("book.byAuthor", &[author])));
            }
        }
        // ItemRecord: the artist and title.
        "ItemRecord" => {
            let record = stack
                .item
                .name
                .strip_prefix("record_")
                .unwrap_or(stack.item.name);
            lines.push(t.tr(&format!("item.record.{record}.desc")));
        }
        "ItemFireworkCharge" => {
            if let Some(tag) = tag {
                let empty = NbtCompound::new();
                let e = tag.get_compound("Explosion").unwrap_or(&empty);
                lines.extend(explosion_lines(e, t));
            }
        }
        "ItemFirework" => {
            if let Some(tag) = tag {
                let empty = NbtCompound::new();
                let f = tag.get_compound("Fireworks").unwrap_or(&empty);
                if let Some(flight) = f.get("Flight").filter(|v| is_number(v)) {
                    lines.push(format!(
                        "{} {}",
                        t.tr("item.fireworks.flight"),
                        java_byte(Some(flight))
                    ));
                }
                for e in compound_list(f, "Explosions") {
                    let mut l = explosion_lines(e, t);
                    for line in l.iter_mut().skip(1) {
                        line.insert_str(0, "  ");
                    }
                    lines.extend(l);
                }
            }
        }
        _ => {}
    }
}

/// `func_150297_b(key, 99)`: any number tag.
fn is_number(t: &NbtTag) -> bool {
    matches!(
        t,
        NbtTag::Byte(_)
            | NbtTag::Short(_)
            | NbtTag::Int(_)
            | NbtTag::Long(_)
            | NbtTag::Float(_)
            | NbtTag::Double(_)
    )
}

/// `Enchantment.getTranslatedName(level)`: "Sharpness V".
pub fn translated_name(e: &enchantment::Enchantment, level: i32, t: &dyn Translate) -> String {
    format!(
        "{} {}",
        t.tr(e.name),
        t.tr(&enchantment::Enchantment::level_key(level))
    )
}

/// One entry of `ItemStack.getAttributeModifiers`.
#[derive(Debug, Clone, PartialEq)]
pub struct StackModifier {
    /// The attribute's unlocalized name (`generic.attackDamage`).
    pub attribute: String,
    pub amount: f64,
    pub operation: i32,
    /// The item's own weapon modifier (`Item.field_111210_e`), which the
    /// tooltip adds the enchantments' damage to.
    pub weapon: bool,
}

/// `ItemStack.getAttributeModifiers`: the stack's `AttributeModifiers`
/// list (entries with a zero half in their UUID are skipped), else the
/// item's own (`getItemAttributeModifiers`: swords and tools add attack
/// damage).
pub fn attribute_modifiers(stack: &ItemStack) -> Vec<StackModifier> {
    let tag = stack.tag.as_ref();
    if let Some(NbtTag::List(list)) = tag.and_then(|t| t.get("AttributeModifiers")) {
        return nbt_modifiers(list);
    }
    tool::attack_modifier(stack.item)
        .map(|amount| StackModifier {
            attribute: "generic.attackDamage".into(),
            amount: amount as f64,
            operation: 0,
            weapon: true,
        })
        .into_iter()
        .collect()
}

/// `SharedMonsterAttributes.readAttributeModifierFromNBT` over a list.
fn nbt_modifiers(list: &NbtList) -> Vec<StackModifier> {
    list.iter()
        .filter_map(NbtTag::as_compound)
        .filter_map(|c| {
            let most = c.get_long("UUIDMost").unwrap_or(0);
            let least = c.get_long("UUIDLeast").unwrap_or(0);
            if most == 0 || least == 0 {
                return None;
            }
            Some(StackModifier {
                attribute: c.get_string("AttributeName").unwrap_or("").to_string(),
                amount: c.get_double("Amount").unwrap_or(0.0),
                operation: c.get_int("Operation").unwrap_or(0),
                weapon: false,
            })
        })
        .collect()
}

/// `ItemStack.getTooltip(player, advanced)`: the name, the item's own
/// lines, enchantments, dye colour, lore, attribute modifiers,
/// unbreakable and (advanced) durability. Lines carry their own
/// formatting codes; the caller colours the first by rarity and the rest
/// gray (`GuiScreen.renderToolTip`).
pub fn tooltip(
    stack: &ItemStack,
    t: &dyn Translate,
    advanced: bool,
    show_modifiers: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    if shows(stack, ItemFlag::DisplayName) {
        let mut name = display_name(stack, t);
        if has_display_name(stack) {
            name = format!("§o{name}§r");
        }
        if advanced {
            let mut close = "";
            if !name.is_empty() {
                name.push_str(" (");
                close = ")";
            }
            let id = stack.item.id;
            if stack.has_subtypes() {
                name.push_str(&format!("#{id:04}/{}{close}", stack.damage));
            } else {
                name.push_str(&format!("#{id:04}{close}"));
            }
        } else if !has_display_name(stack) && stack.item.name == "filled_map" {
            name.push_str(&format!(" #{}", stack.damage));
        }
        lines.push(name);
    }
    if shows(stack, ItemFlag::ItemStackInformation) {
        add_information(stack, t, &mut lines);
    }
    if let Some(tag) = &stack.tag {
        if shows(stack, ItemFlag::Enchantments)
            && let Some(list) = enchantment::enchantment_tags(stack)
        {
            for (id, lvl) in enchantment::list_levels(list) {
                if let Some(e) = enchantment::by_id(id as i32) {
                    lines.push(translated_name(e, lvl as i32, t));
                }
            }
        }
        if let Some(display) = tag.get_compound("display") {
            if shows(stack, ItemFlag::Color)
                && let Some(NbtTag::Int(color)) = display.get("color")
            {
                lines.push(if advanced {
                    format!("Color: #{:X}", *color as u32)
                } else {
                    format!("§o{}", t.tr("item.dyed"))
                });
            }
            if shows(stack, ItemFlag::Lore)
                && let Some(NbtTag::List(lore)) = display.get("Lore")
            {
                // getTagList("Lore", 8): a list of anything else reads
                // empty; getStringTagAt gives "" for a non-string.
                if lore.element_type() == 8 || lore.is_empty() {
                    for l in lore.iter() {
                        lines.push(format!("§5§o{}", l.as_str().unwrap_or("")));
                    }
                }
            }
        }
    }
    let modifiers = attribute_modifiers(stack);
    if shows(stack, ItemFlag::AttributeModifiers) && !modifiers.is_empty() && show_modifiers {
        lines.push(String::new());
        for m in crate::java_hash_order(modifiers, |m| m.attribute.as_str()) {
            let mut d = m.amount;
            if m.weapon {
                d += enchantment::living_modifier(Some(stack), CreatureAttribute::Undefined) as f64;
            }
            let shown = if m.operation != 1 && m.operation != 2 {
                d
            } else {
                d * 100.0
            };
            let name = t.tr(&format!("attribute.name.{}", m.attribute));
            if d > 0.0 {
                let n = decimal_format(shown);
                lines.push(format!(
                    "§9{}",
                    t.tr_format(
                        &format!("attribute.modifier.plus.{}", m.operation),
                        &[&n, &name]
                    )
                ));
            } else if d < 0.0 {
                let n = decimal_format(-shown);
                lines.push(format!(
                    "§c{}",
                    t.tr_format(
                        &format!("attribute.modifier.take.{}", m.operation),
                        &[&n, &name]
                    )
                ));
            }
        }
    }
    if shows(stack, ItemFlag::Unbreakable)
        && stack
            .tag
            .as_ref()
            .is_some_and(|t| java_byte(t.get("Unbreakable")) != 0)
    {
        lines.push(format!("§9{}", t.tr("item.unbreakable")));
    }
    if shows(stack, ItemFlag::Durability) && advanced && stack.is_damaged() {
        let max = stack.item.max_damage as i32;
        lines.push(format!("Durability: {} / {max}", max - stack.damage));
    }
    lines
}

/// `GuiScreen.renderToolTip`'s colours: the first line in the rarity's
/// colour, the rest gray.
pub fn colored_tooltip(stack: &ItemStack, mut lines: Vec<String>) -> Vec<String> {
    let rarity = rarity(stack).color_code();
    for (i, l) in lines.iter_mut().enumerate() {
        l.insert_str(0, if i == 0 { rarity } else { "§7" });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_by_name;
    use std::collections::HashMap;

    struct Lang(HashMap<&'static str, &'static str>);

    impl Translate for Lang {
        fn tr(&self, key: &str) -> String {
            self.0.get(key).map_or(key, |v| v).to_string()
        }
        fn tr_format(&self, key: &str, args: &[&str]) -> String {
            let mut out = self.tr(key).replace("%%", "\u{0}");
            for a in args {
                out = out.replacen("%s", a, 1);
            }
            out.replace('\u{0}', "%")
        }
    }

    fn lang() -> Lang {
        Lang(HashMap::from([
            ("item.swordDiamond.name", "Diamond Sword"),
            ("item.helmetCloth.name", "Leather Cap"),
            ("item.appleGold.name", "Golden Apple"),
            ("enchantment.damage.all", "Sharpness"),
            ("enchantment.durability", "Unbreaking"),
            ("enchantment.level.3", "III"),
            ("enchantment.level.5", "V"),
            ("attribute.name.generic.attackDamage", "Attack Damage"),
            ("attribute.modifier.plus.0", "+%s %s"),
            ("item.dyed", "Dyed"),
            ("item.unbreakable", "Unbreakable"),
            ("item.record.13.desc", "C418 - 13"),
            ("item.fireworksCharge.type.1", "Large Ball"),
            ("item.fireworksCharge.red", "Red"),
            ("item.fireworksCharge.customColor", "Custom"),
            ("item.fireworksCharge.trail", "Trail"),
        ]))
    }

    fn stack(name: &str, damage: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), 1, damage)
    }

    fn enchant(s: &mut ItemStack, list: &[(i16, i16)]) {
        let mut l = NbtList::new();
        for &(id, lvl) in list {
            let mut c = NbtCompound::new();
            c.put_short("id", id);
            c.put_short("lvl", lvl);
            l.push_compound(c).unwrap();
        }
        s.tag
            .get_or_insert_with(NbtCompound::new)
            .put_list("ench", l);
    }

    #[test]
    fn a_sword_lists_its_enchantments_and_damage() {
        let t = lang();
        let mut sword = stack("diamond_sword", 0);
        assert_eq!(
            tooltip(&sword, &t, false, true),
            ["Diamond Sword", "", "§9+7 Attack Damage"]
        );
        enchant(&mut sword, &[(16, 5), (34, 3)]);
        assert_eq!(
            tooltip(&sword, &t, false, true),
            [
                "Diamond Sword",
                "Sharpness V",
                "Unbreaking III",
                "",
                "§9+13.25 Attack Damage"
            ]
        );
        assert_eq!(rarity(&sword), Rarity::Rare);
        assert!(has_effect(&sword));
        // Show Modifiers off drops the attribute block.
        assert_eq!(tooltip(&sword, &t, false, false).len(), 3);
        let colored = colored_tooltip(&sword, tooltip(&sword, &t, false, false));
        assert_eq!(colored[0], "§bDiamond Sword");
        assert_eq!(colored[1], "§7Sharpness V");
    }

    #[test]
    fn names_lore_colour_and_advanced_ids() {
        let t = lang();
        let mut cap = stack("leather_helmet", 5);
        let mut display = NbtCompound::new();
        display.put_int("color", 0xFF0000);
        display.put_string("Name", "Lucky".to_string());
        let mut lore = NbtList::new();
        lore.push(NbtTag::String("line one".into())).unwrap();
        display.put_list("Lore", lore);
        let mut tag = NbtCompound::new();
        tag.put_compound("display", display);
        tag.put_byte("Unbreakable", 1);
        cap.tag = Some(tag);
        assert_eq!(
            tooltip(&cap, &t, false, true),
            ["§oLucky§r", "§oDyed", "§5§oline one", "§9Unbreakable"]
        );
        let adv = tooltip(&cap, &t, true, true);
        assert_eq!(adv[0], "§oLucky§r (#0298)");
        assert_eq!(adv[1], "Color: #FF0000");
        assert_eq!(adv.last().unwrap(), "Durability: 50 / 55");
        let apple = stack("golden_apple", 1);
        assert_eq!(tooltip(&apple, &t, true, true)[0], "Golden Apple (#0322/1)");
        assert_eq!(rarity(&apple), Rarity::Epic);
        assert!(has_effect(&apple));
    }

    #[test]
    fn servers_can_hide_tooltip_parts() {
        let t = lang();
        let mut sword = stack("diamond_sword", 0);
        enchant(&mut sword, &[(16, 1)]);
        let mut hidden = NbtCompound::new();
        hidden.put_byte("ENCHANTMENTS", 1);
        hidden.put_byte("ATTRIBUTE_MODIFIERS", 1);
        sword.tag.as_mut().unwrap().put_compound("hidden", hidden);
        assert_eq!(tooltip(&sword, &t, false, true), ["Diamond Sword"]);
    }

    #[test]
    fn records_books_and_fireworks_describe_themselves() {
        let t = lang();
        let disc = stack("record_13", 0);
        assert_eq!(tooltip(&disc, &t, false, true)[1], "C418 - 13");
        assert_eq!(rarity(&disc), Rarity::Rare);
        let book = crate::creative::enchanted_book(16, 3).unwrap();
        let lines = tooltip(&book, &t, false, true);
        assert_eq!(lines[1], "Sharpness III");
        assert_eq!(rarity(&book), Rarity::Uncommon);
        let mut star = stack("firework_charge", 0);
        let mut e = NbtCompound::new();
        e.put_byte("Type", 1);
        e.put_int_array("Colors", vec![11743532, 7]);
        e.put_byte("Trail", 1);
        let mut tag = NbtCompound::new();
        tag.put_compound("Explosion", e);
        star.tag = Some(tag);
        assert_eq!(
            &tooltip(&star, &t, false, true)[1..],
            ["Large Ball", "Red, Custom", "Trail"]
        );
    }
}
