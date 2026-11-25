//! `ModuleNametag` ("Nametag"): how the names over players draw.

use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting};

pub const SHOW_OWN: &str = "Show Own Nametag";
pub const WHEN_GUI_HIDDEN: &str = "Show Nametags when GUI is hidden";
pub const TEXT_SHADOW: &str = "Text Shadow";
pub const BACKGROUND: &str = "Background";
pub const BACKGROUND_COLOR: &str = "Background Color";
pub const TEXT_COLOR: &str = "Text Color";

/// What `passSpecialRender` draws with: vanilla's look while the mod is
/// off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NametagStyle {
    /// The player's own name in third person.
    pub show_own: bool,
    /// Names still draw with F1's hidden GUI.
    pub when_gui_hidden: bool,
    pub shadow: bool,
    pub background: bool,
    /// ARGB.
    pub background_color: u32,
    /// ARGB: the name's colour where no formatting code changes it.
    pub text_color: u32,
}

impl Default for NametagStyle {
    fn default() -> Self {
        NametagStyle {
            show_own: false,
            when_gui_hidden: false,
            shadow: false,
            background: true,
            background_color: 0x4000_0000,
            text_color: 0xFFFF_FFFF,
        }
    }
}

impl NametagStyle {
    /// The mod's settings while it is on, vanilla's look otherwise.
    pub fn of(m: Option<&Module>) -> NametagStyle {
        let Some(m) = m.filter(|m| m.enabled) else {
            return NametagStyle::default();
        };
        let s = &m.settings;
        NametagStyle {
            show_own: s.bool(SHOW_OWN),
            when_gui_hidden: s.bool(WHEN_GUI_HIDDEN),
            shadow: s.bool(TEXT_SHADOW),
            background: s.bool(BACKGROUND),
            background_color: s.color(BACKGROUND_COLOR) as u32,
            text_color: s.color(TEXT_COLOR) as u32,
        }
    }
}

/// `new ModuleNametag()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::NAMETAG);
    m.description = "Customize the nametags above players.";
    m.set_default_state(false);
    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(
        Setting::new(SHOW_OWN, false)
            .desc("Show your own nametag in third person.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(WHEN_GUI_HIDDEN, false)
            .desc("Keep drawing nametags while the GUI is hidden (F1).")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(TEXT_SHADOW, false)
            .desc("Draw the names with a shadow.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(BACKGROUND, true)
            .desc("Draw the box behind the names.")
            .level(Level::Simple),
    );
    m.push(Setting::label("Color Options").level(Level::Medium));
    m.push(
        Setting::color(BACKGROUND_COLOR, 0x4000_0000)
            .level(Level::Medium)
            .cond(|c| c.own.bool(BACKGROUND)),
    );
    m.push(Setting::color(TEXT_COLOR, -1).level(Level::Medium));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_look_while_off() {
        let mut m = module();
        assert_eq!(NametagStyle::of(Some(&m)), NametagStyle::default());
        m.enabled = true;
        assert_eq!(NametagStyle::of(Some(&m)), NametagStyle::default());
        m.settings.get_mut(SHOW_OWN).value = true.into();
        m.settings.get_mut(TEXT_SHADOW).value = true.into();
        let s = NametagStyle::of(Some(&m));
        assert!(s.show_own && s.shadow);
        assert_eq!(NametagStyle::of(None), NametagStyle::default());
    }
}
