//! Constructors for the screens the title menus open.
//!
//! Each returns the [`Action`] that opens the screen. Screens that have not
//! been ported yet log that fact and leave the current screen open; they
//! are tracked in `TODO.md`.

use super::cb_menu::MenuType;
use super::{Action, Ctx, Screen};

pub fn not_ported(name: &str) -> Action {
    tracing::warn!("{name} is not ported yet");
    Action::None
}

/// `GuiSelectWorld`.
pub fn select_world() -> Action {
    Action::Open(Box::new(super::select_world::SelectWorld::new()))
}

/// `GuiCreateWorld`, optionally pre-filled from an existing save
/// ("Re-Create").
pub fn create_world(recreate_from: Option<String>) -> Action {
    Action::Open(Box::new(super::create_world::CreateWorld::new(
        recreate_from,
    )))
}

/// `GuiMultiplayer`.
pub fn multiplayer() -> Action {
    Action::Open(Box::new(super::multiplayer::Multiplayer::new()))
}

/// `GuiOptions`.
pub fn options() -> Action {
    Action::Open(Box::new(super::options_screens::OptionsScreen::new()))
}

/// `GuiLanguage`.
pub fn language() -> Action {
    Action::Open(Box::new(super::options_screens::LanguageScreen::new()))
}

/// `GuiControls`.
pub fn controls() -> Action {
    Action::Open(Box::new(super::controls::ControlsScreen::new()))
}

/// `GuiResourcePacks` (the CheatBreaker resource pack screen).
pub fn resource_packs(ctx: &Ctx) -> Action {
    Action::Open(Box::new(super::resource_packs::ResourcePacksScreen::new(
        ctx,
    )))
}

/// The OptiFine sub-pages of the video settings, by button id: 201
/// details, 202 quality, 211 animations, 212 performance, 222 other,
/// 231 shaders.
pub fn optifine_page(ctx: &Ctx, id: i32) -> Action {
    match super::optifine::Page::from_button(id) {
        Some(p) => Action::Open(Box::new(super::optifine::OfPage::new(p))),
        None => super::shaders::open(ctx),
    }
}

/// `CBOldMenu` / `VanillaMenu`.
pub fn title_screen(t: MenuType) -> Option<Box<dyn Screen>> {
    match t {
        MenuType::Main => Some(Box::new(super::cb_menu::MainMenu::new())),
        MenuType::Old | MenuType::Vanilla => None,
    }
}
