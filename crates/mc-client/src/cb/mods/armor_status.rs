//! `ModuleArmorStatus` ("Armor Status"), `ArmorStatusItem` and
//! `ArmorStatusDamageComparable`: the worn armour and the held item with
//! their durability, in a column or a row.

use crate::cb::anchor::{GuiAnchor, Position};
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{CondCtx, Level, Setting, Settings};
use crate::i18n::I18n;
use mc_item::ItemStack;
use mc_item::inventory::InventoryPlayer;
use mc_render::{DrawList, VanillaFont};

const LIST_MODE: &str = "List Mode";
const ITEM_NAME: &str = "Item Name";
const ITEM_COUNT: &str = "Item Count";
const EQUIPPED_ITEM: &str = "Equipped Item";
const SHOW_WHILE_TYPING: &str = "Show While Typing";
const DAMAGE_OVERLAY: &str = "Damage Overlay";
const DAMAGE_AMOUNT: &str = "Show Damage Amount";
const ITEM_DAMAGE: &str = "Show Item Damage";
const ARMOR_DAMAGE: &str = "Show Armor Damage";
const MAX_DAMAGE: &str = "Show Max Damage";
const DISPLAY_TYPE: &str = "Damage Display Type";
const THRESHOLD: &str = "Damage Threshold Type";

/// `damageColors`: the colour code of the first entry whose percent the
/// durability does not exceed.
pub const DAMAGE_COLORS: [(i32, &str); 6] = [
    (10, "4"),
    (25, "c"),
    (40, "6"),
    (60, "e"),
    (80, "7"),
    (100, "f"),
];

/// `ArmorStatusDamageComparable.getDamageColor`.
pub fn damage_color(n: i32) -> &'static str {
    DAMAGE_COLORS
        .iter()
        .find(|(percent, _)| n <= *percent)
        .map_or("f", |(_, code)| code)
}

/// `new ModuleArmorStatus()`.
pub fn module() -> Module {
    let mut m = Module::new(super::ARMOR_STATUS);
    m.set_default_anchor(GuiAnchor::RightBottom);
    m.set_default_state(false);
    let equipped = |c: &CondCtx<'_>| c.own.bool(EQUIPPED_ITEM);
    let damage_shown = |c: &CondCtx<'_>| {
        (c.own.bool(EQUIPPED_ITEM) && c.own.bool(ITEM_DAMAGE)) || c.own.bool(ARMOR_DAMAGE)
    };
    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(
        Setting::choice(LIST_MODE, "vertical", &["vertical", "horizontal"]).level(Level::Simple),
    );
    m.push(Setting::new(ITEM_NAME, false).level(Level::Simple));
    m.push(
        Setting::new(ITEM_COUNT, true)
            .level(Level::Simple)
            .cond(equipped),
    );
    m.push(Setting::new(EQUIPPED_ITEM, true).level(Level::Simple));
    m.push(Setting::new(SHOW_WHILE_TYPING, false).level(Level::Advanced));
    m.push(Setting::label("Damage Options").level(Level::Simple));
    m.push(Setting::new(DAMAGE_OVERLAY, true).level(Level::Medium));
    m.push(Setting::choice(DAMAGE_AMOUNT, "ON", &["ON", "If Damaged"]).level(Level::Simple));
    m.push(
        Setting::new(ITEM_DAMAGE, true)
            .level(Level::Simple)
            .cond(equipped),
    );
    m.push(Setting::new(ARMOR_DAMAGE, true).level(Level::Simple));
    m.push(
        Setting::new(MAX_DAMAGE, false)
            .level(Level::Medium)
            .cond(|c| c.own.bool(ITEM_DAMAGE) || c.own.bool(ARMOR_DAMAGE)),
    );
    m.push(
        Setting::label("Damage Display")
            .level(Level::Simple)
            .cond(damage_shown),
    );
    m.push(
        Setting::choice(DISPLAY_TYPE, "value", &["value", "percent", "none"])
            .level(Level::Simple)
            .cond(damage_shown),
    );
    m.push(
        Setting::choice(THRESHOLD, "percent", &["percent", "value"])
            .level(Level::Simple)
            .cond(damage_shown),
    );
    m.set_preview_icon(
        "minecraft/client/icons/mods/diamond_chestplate.png",
        34.0,
        34.0,
    );
    m.description = "Displays your current armor and holding item durability.";
    m.creators = vec!["bspkrs", "jadedcat"];
    m.imp = Some(Box::new(ArmorStatus));
    m
}

/// `ItemStack.isItemStackDamageable`: an item with durability, unless
/// tagged "Unbreakable".
pub fn is_damageable(stack: &ItemStack) -> bool {
    stack.item.max_damage > 0
        && !stack
            .tag
            .as_ref()
            .and_then(|t| t.get_byte("Unbreakable"))
            .is_some_and(|b| b != 0)
}

/// `ItemStack.isItemDamaged`.
pub fn is_damaged(stack: &ItemStack) -> bool {
    is_damageable(stack) && stack.damage > 0
}

/// `ArmorStatusItem`: one row (or column) of the list, measured as it is
/// made.
#[derive(Debug, Clone)]
pub struct ArmorStatusItem {
    pub item: ItemStack,
    pub icon_w: i32,
    pub icon_h: i32,
    pub pad_w: i32,
    item_width: i32,
    item_height: i32,
    display_text: String,
    display_text_width: i32,
    text: String,
    text_width: i32,
    /// `isArmor`: "Show Armor Damage" rather than "Show Item Damage"
    /// decides its text.
    pub is_armor: bool,
}

impl ArmorStatusItem {
    /// `new ArmorStatusItem(stack, iconW, iconH, padW, isArmor)` and its
    /// `initSize`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        s: &Settings,
        font: &VanillaFont,
        i18n: &I18n,
        item: ItemStack,
        icon_w: i32,
        icon_h: i32,
        pad_w: i32,
        is_armor: bool,
    ) -> Self {
        let mut it = ArmorStatusItem {
            item,
            icon_w,
            icon_h,
            pad_w,
            item_width: 0,
            item_height: 0,
            display_text: String::new(),
            display_text_width: 0,
            text: String::new(),
            text_width: 0,
            is_armor,
        };
        let item_name = s.bool(ITEM_NAME);
        it.item_height = if item_name {
            (font.font_height * 2).max(icon_h)
        } else {
            font.font_height.max(icon_h)
        };
        let stack = &it.item;
        let amount = if s.str(DAMAGE_AMOUNT) == "ON" {
            is_damageable(stack)
        } else {
            is_damaged(stack)
        };
        let shown = (is_armor && s.bool(ARMOR_DAMAGE)) || (!is_armor && s.bool(ITEM_DAMAGE));
        if shown && amount {
            let max = stack.item.max_damage as i32 + 1;
            let left = max - stack.damage;
            let threshold = if s.str(THRESHOLD).eq_ignore_ascii_case("percent") {
                left * 100 / max
            } else {
                left
            };
            let display = s.str(DISPLAY_TYPE);
            if display.eq_ignore_ascii_case("value") {
                let of_max = if s.bool(MAX_DAMAGE) {
                    format!("/{max}")
                } else {
                    String::new()
                };
                it.text = format!("§{}{left}{of_max}", damage_color(threshold));
            } else if display.eq_ignore_ascii_case("percent") {
                it.text = format!("§{}{}%", damage_color(threshold), left * 100 / max);
            }
        }
        it.text_width = font.string_width(&super::strip_codes(&it.text));
        it.item_width = pad_w + icon_w + pad_w + it.text_width;
        if item_name {
            it.display_text = mc_item::tooltip::display_name(&it.item, i18n);
            let name_width = font.string_width(&super::strip_codes(&it.display_text));
            it.item_width = pad_w + icon_w + pad_w + name_width.max(it.text_width);
        }
        it.display_text_width = font.string_width(&super::strip_codes(&it.display_text));
        it
    }

    pub fn width(&self) -> i32 {
        self.item_width
    }

    pub fn height(&self) -> i32 {
        self.item_height
    }

    /// The durability text (`§<colour><value>`), empty when not shown.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn display_text(&self) -> &str {
        &self.display_text
    }

    /// `renderTo(f, f2)`: the icon at the left of `f` (or, on the right
    /// half of the screen, ending at `f`) and the texts beside it.
    fn render_to(&self, hud: &mut Hud<'_, '_, '_>, s: &Settings, right: bool, f: f32, f2: f32) {
        let fonts = hud.ctx.fonts;
        let font = &fonts.vanilla;
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        let icon_x = if right {
            (f - (self.icon_w + self.pad_w) as f32) as i32
        } else {
            f as i32
        };
        let icon_y = f2 as i32;
        crate::gui::items::render_item(hud.list, hud.ctx, &self.item, icon_x as f32, icon_y as f32);
        let inventory = hud.player.map(|p| &p.inventory);
        render_item_overlay(
            hud.list,
            font,
            inventory,
            &self.item,
            icon_x,
            icon_y,
            s.bool(DAMAGE_OVERLAY),
            s.bool(ITEM_COUNT),
        );
        let text_y = f2
            + if s.bool(ITEM_NAME) {
                self.item_height / 2
            } else {
                self.item_height / 4
            } as f32;
        let display = format!("{}§r", self.display_text);
        let text = format!("{}§r", self.text);
        if right {
            let edge = f - (self.pad_w + self.icon_w + self.pad_w) as f32;
            font.draw_with_shadow(
                hud.list,
                &display,
                edge - self.display_text_width as f32,
                f2,
                0xFFFFFF,
            );
            font.draw_with_shadow(
                hud.list,
                &text,
                edge - self.text_width as f32,
                text_y,
                0xFFFFFF,
            );
        } else {
            let x = f + self.icon_w as f32 + self.pad_w as f32;
            font.draw_with_shadow(hud.list, &display, x, f2, 0xFFFFFF);
            font.draw_with_shadow(hud.list, &text, x, text_y, 0xFFFFFF);
        }
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
    }
}

/// `HudUtil.countInInventory`: the items of `item` (of damage `damage`,
/// or any with -1) in the main inventory.
pub fn count_in_inventory(inv: &InventoryPlayer, item: u16, damage: i32) -> i32 {
    inv.main
        .iter()
        .flatten()
        .filter(|s| s.item.id == item && (damage == -1 || s.damage == damage))
        .map(|s| s.size)
        .sum()
}

/// `HudUtil.renderItemOverlayIntoGUI(font, stack, x, y, damageOverlay,
/// itemCount)`: the durability bar, and instead of the stack size how many
/// of the item the inventory holds (arrows, for a bow).
#[allow(clippy::too_many_arguments)]
pub fn render_item_overlay(
    list: &mut DrawList,
    font: &VanillaFont,
    inventory: Option<&InventoryPlayer>,
    stack: &ItemStack,
    x: i32,
    y: i32,
    damage_overlay: bool,
    item_count: bool,
) {
    if !(damage_overlay || item_count) {
        return;
    }
    if is_damaged(stack) && damage_overlay {
        let damage = stack.damage as f64;
        let max = stack.item.max_damage as f64;
        // Math.round: half up.
        let len = (13.0 - damage * 13.0 / max + 0.5).floor() as i32;
        let g = (255.0 - damage * 255.0 / max + 0.5).floor() as i32;
        let bar = ((255 - g) << 16) | (g << 8);
        let back = (((255 - g) / 4) << 16) | 0x3F00;
        let quad = |list: &mut DrawList, w: i32, h: i32, color: i32| {
            let (x, y) = ((x + 2) as f32, (y + 13) as f32);
            list.rect(x, y, x + w as f32, y + h as f32, 0xFF00_0000 | color as u32);
        };
        quad(list, 13, 2, 0);
        quad(list, 12, 1, back);
        quad(list, len, 1, bar);
        list.set_color(1.0, 1.0, 1.0, 1.0);
    }
    if item_count {
        let mut n = 0;
        if let Some(inv) = inventory {
            if stack.max_stack() > 1 {
                n = count_in_inventory(inv, stack.item.id, stack.damage);
            } else if stack.item.name == "bow"
                && let Some(arrow) = mc_item::item_by_name("arrow")
            {
                n = count_in_inventory(inv, arrow.id, -1);
            }
        }
        if n > 1 {
            let s = n.to_string();
            let sx = (x + 19 - 2 - font.string_width(&s)) as f32;
            font.draw_with_shadow(list, &s, sx, (y + 6 + 3) as f32, 0xFFFFFF);
        }
    }
}

/// An x, y pair: where an item draws, or the mod's width and height.
pub type Point = (f32, f32);

/// `render`'s layout: where each item goes and the mod's new size
/// (`None` for an empty list or an unknown "List Mode").
pub fn layout(
    s: &Settings,
    right: bool,
    last_width: f32,
    items: &[ArmorStatusItem],
) -> (Vec<Point>, Option<Point>) {
    let mut spots = Vec::new();
    if items.is_empty() {
        return (spots, None);
    }
    let step = if s.bool(ITEM_NAME) { 18 } else { 16 };
    let mode = s.str(LIST_MODE);
    if mode.eq_ignore_ascii_case("vertical") {
        let mut y = 0;
        let mut width = 0;
        for it in items {
            spots.push((if right { last_width } else { 0.0 }, y as f32));
            y += step;
            if it.width() > width {
                width = it.width();
            }
        }
        (spots, Some((width as f32, y as f32)))
    } else if mode.eq_ignore_ascii_case("horizontal") {
        let mut width = 0;
        let mut height = 0;
        for it in items {
            if right {
                width += it.width();
            }
            spots.push((width as f32, 0.0));
            if !right {
                width += it.width();
            }
            if it.height() > height {
                height += it.height();
            }
        }
        (spots, Some((width as f32, height as f32)))
    } else {
        (spots, None)
    }
}

/// The mod's behaviour (its state is all in the settings).
pub struct ArmorStatus;

impl ArmorStatus {
    /// `render(mc, list)`.
    fn render(&self, m: &mut Module, hud: &mut Hud<'_, '_, '_>, items: &[ArmorStatusItem]) {
        let right = m.position() == Position::Right;
        let (spots, size) = layout(&m.settings, right, m.width, items);
        for (it, (x, y)) in items.iter().zip(spots) {
            it.render_to(hud, &m.settings, right, x, y);
        }
        if let Some((w, h)) = size {
            m.width = w;
            m.height = h;
        }
    }

    fn item(
        m: &Module,
        hud: &Hud<'_, '_, '_>,
        stack: ItemStack,
        is_armor: bool,
    ) -> ArmorStatusItem {
        ArmorStatusItem::new(
            &m.settings,
            &hud.ctx.fonts.vanilla,
            hud.ctx.i18n,
            stack,
            16,
            16,
            2,
            is_armor,
        )
    }

    /// `render` inside `scaleAndTranslate`, white before and after.
    fn draw_list(&self, m: &mut Module, hud: &mut Hud<'_, '_, '_>, items: &[ArmorStatusItem]) {
        hud.list.push();
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
        self.render(m, hud, items);
        hud.list.set_color(1.0, 1.0, 1.0, 1.0);
        hud.list.pop();
    }
}

/// The stacks the preview falls back to: a diamond helmet, chestplate,
/// leggings and boots, and a diamond sword.
pub const PREVIEW_ARMOR: [u16; 4] = [310, 311, 312, 313];
pub const PREVIEW_HELD: u16 = 276;

impl ModImpl for ArmorStatus {
    /// `onPreviewDraw`: the player's armour, or a diamond set.
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud {
            return;
        }
        let Some(player) = hud.player else {
            return;
        };
        let mut items = Vec::new();
        for i in (0..4).rev() {
            if let Some(stack) = &player.inventory.armor[i] {
                items.push(Self::item(m, hud, stack.clone(), true));
            }
        }
        if items.is_empty() {
            for id in PREVIEW_ARMOR {
                if let Some(def) = mc_item::item_by_id(id) {
                    items.push(Self::item(m, hud, ItemStack::new(def, 1, 0), true));
                }
            }
        }
        let equipped = m.settings.bool(EQUIPPED_ITEM);
        if let (true, Some(held)) = (equipped, player.inventory.current_item()) {
            items.push(Self::item(m, hud, held.clone(), false));
        } else if equipped && let Some(def) = mc_item::item_by_id(PREVIEW_HELD) {
            items.push(Self::item(m, hud, ItemStack::new(def, 1, 0), false));
        }
        self.draw_list(m, hud, &items);
    }

    /// `onGuiDraw`: nothing in the editor (the preview shows there) or,
    /// unless "Show While Typing", in the chat.
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        let editor = hud.info.layout_editor_open || hud.info.module_place_open;
        if editor || (hud.info.chat_open && !m.settings.bool(SHOW_WHILE_TYPING)) {
            return;
        }
        let Some(player) = hud.player else {
            return;
        };
        // updateItems: helmet to boots, then the held item.
        let mut items = Vec::new();
        for i in (-1..=3).rev() {
            let stack = if i == -1 {
                if m.settings.bool(EQUIPPED_ITEM) {
                    player.inventory.current_item()
                } else {
                    None
                }
            } else {
                player.inventory.armor[i as usize].as_ref()
            };
            if let Some(stack) = stack {
                items.push(Self::item(m, hud, stack.clone(), i > -1));
            }
        }
        if !items.is_empty() {
            self.draw_list(m, hud, &items);
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(id: u16, damage: i32) -> ItemStack {
        ItemStack::new(mc_item::item_by_id(id).unwrap(), 1, damage)
    }

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        let names: Vec<&str> = m.settings.iter().skip(5).map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "label",
                LIST_MODE,
                ITEM_NAME,
                ITEM_COUNT,
                EQUIPPED_ITEM,
                SHOW_WHILE_TYPING,
                "label",
                DAMAGE_OVERLAY,
                DAMAGE_AMOUNT,
                ITEM_DAMAGE,
                ARMOR_DAMAGE,
                MAX_DAMAGE,
                "label",
                DISPLAY_TYPE,
                THRESHOLD,
            ]
        );
        let values: Vec<String> = m
            .settings
            .iter()
            .skip(5)
            .map(|s| s.value.java_string())
            .collect();
        assert_eq!(
            values,
            [
                "General Options",
                "vertical",
                "false",
                "true",
                "true",
                "false",
                "Damage Options",
                "true",
                "ON",
                "true",
                "true",
                "false",
                "Damage Display",
                "value",
                "percent"
            ]
        );
        let s = &m.settings;
        assert_eq!(s.get(SHOW_WHILE_TYPING).level, Some(Level::Advanced));
        assert_eq!(s.get(DAMAGE_OVERLAY).level, Some(Level::Medium));
        assert_eq!(s.get(MAX_DAMAGE).level, Some(Level::Medium));
        assert_eq!(s.get(DISPLAY_TYPE).accepted, ["value", "percent", "none"]);
        assert_eq!(m.default_anchor, Some(GuiAnchor::RightBottom));
        assert_eq!(
            m.description,
            "Displays your current armor and holding item durability."
        );
    }

    #[test]
    fn damage_colours_pick_the_first_bound_not_exceeded() {
        assert_eq!(damage_color(0), "4");
        assert_eq!(damage_color(10), "4");
        assert_eq!(damage_color(11), "c");
        assert_eq!(damage_color(40), "6");
        assert_eq!(damage_color(79), "7");
        assert_eq!(damage_color(100), "f");
        assert_eq!(damage_color(101), "f");
    }

    #[test]
    fn items_measure_their_texts() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let mut map = std::collections::HashMap::new();
        map.insert(
            "item.helmetDiamond.name".to_string(),
            "Diamond Helmet".to_string(),
        );
        let i18n = I18n::from_map(map);
        let mut s = module().settings;
        // A diamond helmet (363 durability + 1) with 100 used: 264 left,
        // 72 %.
        let helmet = stack(310, 100);
        let it = ArmorStatusItem::new(&s, &font, &i18n, helmet.clone(), 16, 16, 2, true);
        assert_eq!(it.text(), "§7264");
        assert_eq!(it.height(), 16);
        // "264": three digits of 6.
        assert_eq!(it.width(), 2 + 16 + 2 + 18);
        s.get_mut(MAX_DAMAGE).value = true.into();
        s.get_mut(THRESHOLD).value = "value".into();
        let it = ArmorStatusItem::new(&s, &font, &i18n, helmet.clone(), 16, 16, 2, true);
        assert_eq!(it.text(), "§f264/364");
        s.get_mut(DISPLAY_TYPE).value = "percent".into();
        s.get_mut(THRESHOLD).value = "percent".into();
        let it = ArmorStatusItem::new(&s, &font, &i18n, helmet.clone(), 16, 16, 2, true);
        assert_eq!(it.text(), "§772%");
        s.get_mut(DISPLAY_TYPE).value = "none".into();
        let it = ArmorStatusItem::new(&s, &font, &i18n, helmet.clone(), 16, 16, 2, true);
        assert_eq!((it.text(), it.width()), ("", 20));
        // "If Damaged" leaves a new item out; armour damage off hides it.
        s.get_mut(DISPLAY_TYPE).value = "value".into();
        s.get_mut(DAMAGE_AMOUNT).value = "If Damaged".into();
        let it = ArmorStatusItem::new(&s, &font, &i18n, stack(310, 0), 16, 16, 2, true);
        assert_eq!(it.text(), "");
        s.get_mut(ARMOR_DAMAGE).value = false.into();
        let it = ArmorStatusItem::new(&s, &font, &i18n, helmet.clone(), 16, 16, 2, true);
        assert_eq!(it.text(), "");
        // Item names make the rows 18 high and as wide as the longer text.
        let mut s = module().settings;
        s.get_mut(ITEM_NAME).value = true.into();
        let it = ArmorStatusItem::new(&s, &font, &i18n, helmet, 16, 16, 2, true);
        assert_eq!(it.display_text(), "Diamond Helmet");
        assert_eq!(it.height(), 18);
        assert_eq!(it.width(), 20 + font.string_width("Diamond Helmet"));
        // Undamageable stacks have no text.
        let it = ArmorStatusItem::new(&s, &font, &i18n, stack(1, 0), 16, 16, 2, false);
        assert_eq!(it.text(), "");
    }

    #[test]
    fn column_and_row_layouts() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let i18n = I18n::default();
        let mut s = module().settings;
        let items: Vec<ArmorStatusItem> = [310, 311, 276]
            .iter()
            .map(|&id| ArmorStatusItem::new(&s, &font, &i18n, stack(id, 0), 16, 16, 2, id != 276))
            .collect();
        // New diamond gear: 364/1562 left, "364" and "1562".
        let widths: Vec<i32> = items.iter().map(|i| i.width()).collect();
        assert_eq!(widths, [38, 38, 44]);
        let (spots, size) = layout(&s, false, 0.0, &items);
        assert_eq!(spots, [(0.0, 0.0), (0.0, 16.0), (0.0, 32.0)]);
        assert_eq!(size, Some((44.0, 48.0)));
        let (spots, _) = layout(&s, true, 50.0, &items);
        assert!(
            spots.iter().all(|&(x, _)| x == 50.0),
            "right-aligned at the last width"
        );
        s.get_mut(LIST_MODE).value = "horizontal".into();
        let (spots, size) = layout(&s, false, 0.0, &items);
        assert_eq!(spots, [(0.0, 0.0), (38.0, 0.0), (76.0, 0.0)]);
        assert_eq!(size, Some((120.0, 16.0)));
        let (spots, size) = layout(&s, true, 0.0, &items);
        assert_eq!(spots, [(38.0, 0.0), (76.0, 0.0), (120.0, 0.0)]);
        assert_eq!(size, Some((120.0, 16.0)));
        assert_eq!(layout(&s, true, 0.0, &[]).1, None);
    }

    #[test]
    fn counts_and_the_durability_bar() {
        let mut inv = InventoryPlayer::new();
        let arrow = mc_item::item_by_name("arrow").unwrap();
        inv.main[3] = Some(ItemStack::new(arrow, 20, 0));
        inv.main[30] = Some(ItemStack::new(arrow, 5, 0));
        inv.main[8] = Some(stack(261, 0));
        assert_eq!(count_in_inventory(&inv, arrow.id, -1), 25);
        assert_eq!(count_in_inventory(&inv, arrow.id, 1), 0);
        let Some(font) = super::super::test_font() else {
            return;
        };
        let mut list = DrawList::new(854, 480, 427.0, 240.0);
        // A bow counts the arrows; a damaged one gets the three bar quads.
        let bow = stack(261, 192);
        render_item_overlay(&mut list, &font, Some(&inv), &bow, 0, 0, true, true);
        let rects = list
            .commands
            .iter()
            .filter(|c| c.texture == mc_render::TextureId::WHITE)
            .count();
        assert!(rects >= 1);
        let before = list.vertices.len();
        render_item_overlay(&mut list, &font, Some(&inv), &bow, 0, 0, true, false);
        assert_eq!(list.vertices.len() - before, 3 * 6, "three quads, no count");
        let mut tagged = stack(261, 192);
        let mut tag = mc_nbt::NbtCompound::new();
        tag.put_byte("Unbreakable", 1);
        tagged.tag = Some(tag);
        assert!(!is_damaged(&tagged) && !is_damageable(&tagged));
    }
}
