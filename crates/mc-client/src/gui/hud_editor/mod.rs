//! CheatBreaker's mod menu, opened with Right Shift
//! (`ui.module.HudLayoutEditorGui`), the screens it opens and the
//! `ui.element` panels it shows.
//!
//! Java's elements write into the editor through the
//! `HudLayoutEditorGui.instance` singleton
//! (`instance.currentScrollableElement = instance.settingsElement`,
//! `settingsElement.module = module`); here an element pushes a
//! [`Request`] into its [`element::ElemCtx`] and the editor carries the
//! requests out, in order, once the element's handler returns.

pub mod editor;
pub mod element;
pub mod module_list;
pub mod place;
pub mod preview;
pub mod profile_creator;
pub mod profiles;
pub mod prompt;
pub mod settings;
pub mod timsort;

pub use crate::cb::config::Panel;

/// What an element asks of the editor.
pub enum Request {
    /// `currentScrollableElement = panel` (`None`: `null`, no panel open).
    Show(Option<Panel>),
    /// `settingsElement.resetColor = reset_color;
    /// settingsElement.module = module;
    /// settingsElement.scrollableElement = back;`
    /// (`scrollAmount = scroll` when given) and
    /// `currentScrollableElement = settingsElement`. `module` indexes
    /// `Cb::modules`; `None` shows the global settings.
    OpenSettings {
        module: Option<usize>,
        back: Option<Panel>,
        scroll: Option<i32>,
        reset_color: bool,
    },
    /// `mc.displayGuiScreen(screen)` over the editor.
    Open(Box<dyn crate::gui::Screen>),
}
