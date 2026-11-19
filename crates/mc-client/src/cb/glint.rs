//! `ModuleEnchantmentGlint` ("Enchantment Glint"): where the enchantment
//! glint is drawn (the inventory, dropped and held items, armor), in which
//! colours, and the Shiny Pots box around potions. CheatBreaker draws the
//! glint only through this mod, so with it off nothing glints; it is on by
//! default.

use super::module::Module;
use super::setting::{CondCtx, Setting};

const INVENTORY: &str = "Inventory Glint";
const DROPPED: &str = "Dropped Item Glint";
const HELD: &str = "Held Item Glint";
const ARMOR: &str = "Armor Glint";
const SHOW_POTION_COLOR: &str = "Show Potion Color (Inventory)";
const ONLY_POTION_GLINT: &str = "Only Render Potion Glint (Inventory)";
const EXCLUDE_POTION_GLINT: &str = "Exclude Potion Glint (Inventory)";
const SHINY_POTS: &str = "Shiny Pots";
const BOUNDARY: &str = "Shiny Pots Boundary";
const INVENTORY_COLOR: &str = "Inventory Glint Color";
const DROPPED_COLOR: &str = "Dropped Item Glint Color";
const HELD_COLOR: &str = "Held Item Glint Color";
const ARMOR_COLOR: &str = "Armor Glint Color";

/// The colours' default, vanilla's glint purple (0xFF8040CC).
const DEFAULT_COLOR: i32 = -8_372_020;

/// `RES_ITEM_GLINT`
pub const TEXTURE: &str = "minecraft/textures/misc/enchanted_item_glint.png";

/// The module's state and settings, with their defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlintMod {
    /// `isEnabled`
    pub enabled: bool,
    /// "Inventory Glint"
    pub inventory: bool,
    /// "Dropped Item Glint"
    pub dropped: bool,
    /// "Held Item Glint"
    pub held: bool,
    /// "Armor Glint"
    pub armor: bool,
    /// "Show Potion Color (Inventory)": a coloured stack glints in its own
    /// colour.
    pub show_potion_color: bool,
    /// "Only Render Potion Glint (Inventory)"
    pub only_potion_glint: bool,
    /// "Exclude Potion Glint (Inventory)"
    pub exclude_potion_glint: bool,
    /// "Shiny Pots"
    pub shiny_pots: bool,
    /// "Shiny Pots Boundary" is "Entire Slot" rather than "To Border".
    pub entire_slot: bool,
    /// The colours' `getColorValue` (ARGB).
    pub inventory_color: i32,
    pub dropped_color: i32,
    pub held_color: i32,
    pub armor_color: i32,
}

impl Default for GlintMod {
    fn default() -> Self {
        GlintMod {
            enabled: true,
            inventory: true,
            dropped: true,
            held: true,
            armor: true,
            show_potion_color: false,
            only_potion_glint: false,
            exclude_potion_glint: false,
            shiny_pots: false,
            entire_slot: true,
            inventory_color: DEFAULT_COLOR,
            dropped_color: DEFAULT_COLOR,
            held_color: DEFAULT_COLOR,
            armor_color: DEFAULT_COLOR,
        }
    }
}

/// `new ModuleEnchantmentGlint()`.
pub fn module() -> Module {
    let mut m = Module::new(super::mods::ENCHANTMENT_GLINT);
    m.set_default_state(true);
    m.push(Setting::label("Glint Options"));
    m.push(Setting::new(INVENTORY, true));
    m.push(Setting::new(DROPPED, true));
    m.push(Setting::new(HELD, true));
    m.push(Setting::new(ARMOR, true));
    let inventory = |c: &CondCtx<'_>| c.own.bool(INVENTORY);
    m.push(Setting::label("Potion Options").cond(inventory));
    m.push(Setting::new(SHOW_POTION_COLOR, false).cond(inventory));
    m.push(Setting::new(ONLY_POTION_GLINT, false).cond(inventory));
    m.push(Setting::new(EXCLUDE_POTION_GLINT, false).cond(inventory));
    m.push(
        Setting::new(SHINY_POTS, false)
            .desc("Show a glint box around potions.")
            .cond(inventory),
    );
    m.push(
        Setting::choice(BOUNDARY, "Entire Slot", &["Entire Slot", "To Border"])
            .cond(|c| c.own.bool(INVENTORY) && c.own.bool(SHINY_POTS)),
    );
    m.push(Setting::label("Color Options").cond(|c| {
        c.own.bool(INVENTORY) || c.own.bool(DROPPED) || c.own.bool(HELD) || c.own.bool(ARMOR)
    }));
    m.push(Setting::color(INVENTORY_COLOR, DEFAULT_COLOR).cond(inventory));
    m.push(Setting::color(DROPPED_COLOR, DEFAULT_COLOR).cond(|c| c.own.bool(DROPPED)));
    m.push(Setting::color(HELD_COLOR, DEFAULT_COLOR).cond(|c| c.own.bool(HELD)));
    m.push(Setting::color(ARMOR_COLOR, DEFAULT_COLOR).cond(|c| c.own.bool(ARMOR)));
    m.set_preview_icon("minecraft/client/icons/mods/ench_sword.png", 32.0, 32.0);
    m.description = "Customize the enchantment glint and/or enable shiny pots overlay.";
    m
}

/// The channels of an ARGB colour: `(c >> 16 & 0xFF) / 255.0F` and so on,
/// as `[r, g, b, a]`.
fn channels(c: i32) -> [f32; 4] {
    let ch = |shift: i32| (c >> shift & 0xFF) as f32 / 255.0;
    [ch(16), ch(8), ch(0), ch(24)]
}

/// The colour a glint is drawn over a model in: the setting's colour times
/// its alpha and 0.76 (`ItemRenderer.renderItem`, `renderDroppedItem`,
/// `RendererLivingEntity.doRender`).
fn model_tint(color: i32) -> [f32; 3] {
    let [r, g, b, a] = channels(color);
    let a = a * 0.76;
    [r * a, g * a, b * a]
}

/// The glint over a stack in a GUI slot (`renderItemAndEffectIntoGUI`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InventoryGlint {
    /// The `glColor4f` it is drawn in.
    pub color: [f32; 3],
    /// "Shiny Pots": `GL_ONE_MINUS_DST_ALPHA` rather than `GL_DST_ALPHA`.
    pub shiny: bool,
    /// `renderGlint` over the whole slot (x − 2, y − 2, 20 × 20) rather
    /// than the icon (16 × 16).
    pub entire_slot: bool,
}

impl GlintMod {
    /// The state of the "Enchantment Glint" mod, as the renderers read it.
    pub fn from_module(m: &Module) -> Self {
        let s = &m.settings;
        GlintMod {
            enabled: m.enabled,
            inventory: s.bool(INVENTORY),
            dropped: s.bool(DROPPED),
            held: s.bool(HELD),
            armor: s.bool(ARMOR),
            show_potion_color: s.bool(SHOW_POTION_COLOR),
            only_potion_glint: s.bool(ONLY_POTION_GLINT),
            exclude_potion_glint: s.bool(EXCLUDE_POTION_GLINT),
            shiny_pots: s.bool(SHINY_POTS),
            entire_slot: s.str(BOUNDARY) == "Entire Slot",
            inventory_color: s.color(INVENTORY_COLOR),
            dropped_color: s.color(DROPPED_COLOR),
            held_color: s.color(HELD_COLOR),
            armor_color: s.color(ARMOR_COLOR),
        }
    }

    /// The glint's colour over a glinting stack held in a hand, or `None`
    /// when the mod leaves it out.
    pub fn held(&self) -> Option<[f32; 3]> {
        (self.enabled && self.held).then(|| model_tint(self.held_color))
    }

    /// The same over a dropped stack.
    pub fn dropped(&self) -> Option<[f32; 3]> {
        (self.enabled && self.dropped).then(|| model_tint(self.dropped_color))
    }

    /// The same over enchanted armor.
    pub fn armor(&self) -> Option<[f32; 3]> {
        (self.enabled && self.armor).then(|| model_tint(self.armor_color))
    }

    /// The glint over a glinting stack in a slot whose first pass is drawn
    /// in `color` (`getColorFromItemStack(stack, 0)`): any colour but white
    /// counts as a potion's.
    pub fn inventory(&self, color: u32) -> Option<InventoryGlint> {
        if !(self.enabled && self.inventory) {
            return None;
        }
        let potion = color != 0xFF_FFFF;
        let [r, g, b, a] = channels(self.inventory_color);
        let tint = if potion && self.show_potion_color {
            let [pr, pg, pb, _] = channels(color as i32);
            [pr * a, pg * a, pb * a]
        } else {
            [r * a, g * a, b * a]
        };
        let shown = if potion {
            !self.exclude_potion_glint
        } else {
            !self.only_potion_glint
        };
        shown.then_some(InventoryGlint {
            color: tint,
            shiny: self.shiny_pots,
            entire_slot: self.entire_slot,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_vanillas_glint() {
        let m = module();
        assert!(m.enabled);
        let g = GlintMod::from_module(&m);
        assert_eq!(g, GlintMod::default());
        // 0xFF8040CC: vanilla's glColor4f(0.5, 0.25, 0.8) (as 128, 64, 204).
        assert_eq!(DEFAULT_COLOR as u32, 0xFF80_40CC);
        let held = g.held().unwrap();
        assert!((held[0] - 128.0 / 255.0 * 0.76).abs() < 1e-6);
        assert!((held[2] - 204.0 / 255.0 * 0.76).abs() < 1e-6);
        let inv = g.inventory(0xFF_FFFF).unwrap();
        assert_eq!(inv.color, [128.0 / 255.0, 64.0 / 255.0, 204.0 / 255.0]);
        assert!(!inv.shiny && inv.entire_slot);
    }

    #[test]
    fn the_switches_leave_the_glint_out() {
        let off = GlintMod {
            enabled: false,
            ..GlintMod::default()
        };
        assert_eq!(off.held(), None);
        assert_eq!(off.inventory(0xFF_FFFF), None);
        let no_armor = GlintMod {
            armor: false,
            ..GlintMod::default()
        };
        assert_eq!(no_armor.armor(), None);
        assert!(no_armor.dropped().is_some());
    }

    #[test]
    fn potion_options_pick_coloured_stacks() {
        let healing = 0xF8_2423;
        let only = GlintMod {
            only_potion_glint: true,
            ..GlintMod::default()
        };
        assert!(only.inventory(0xFF_FFFF).is_none());
        assert!(only.inventory(healing).is_some());
        let exclude = GlintMod {
            exclude_potion_glint: true,
            ..GlintMod::default()
        };
        assert!(exclude.inventory(healing).is_none());
        assert!(exclude.inventory(0xFF_FFFF).is_some());
        let colored = GlintMod {
            show_potion_color: true,
            inventory_color: 0x80FF_FFFFu32 as i32,
            ..GlintMod::default()
        };
        let a = 128.0 / 255.0;
        assert_eq!(
            colored.inventory(healing).unwrap().color,
            [248.0 / 255.0 * a, 36.0 / 255.0 * a, 35.0 / 255.0 * a]
        );
        // A white stack keeps the setting's colour.
        assert_eq!(colored.inventory(0xFF_FFFF).unwrap().color, [a, a, a]);
    }
}
