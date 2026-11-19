//! `module.AbstractModule`: a mod's state, position and settings.
//!
//! What a particular mod does lives behind [`ModImpl`]; the shared fields
//! and the maths of `scaleAndTranslate` / `getScaledPoints` /
//! `masterScale` live here. The state changes that may start a new
//! profile (`setState`, `setAnchor`, `setRenderHud`) are on [`super::Cb`],
//! which owns the profiles.

use super::anchor::{GuiAnchor, Position, anchor_offset};
use super::hud::Hud;
use super::setting::{Level, Setting, Settings};
use mc_render::DrawList;

/// `PreviewType` and its data: what the mod list shows for a mod.
#[derive(Debug, Clone, PartialEq)]
pub enum Preview {
    None,
    /// `setPreviewLabel(label, size)`.
    Label {
        text: String,
        size: f32,
    },
    /// `setPreviewIcon(location, width, height)`.
    Icon {
        texture: String,
        w: f32,
        h: f32,
    },
}

/// The events a mod subscribes to (`AbstractModule.eventMap`); a mod
/// receives them only while enabled, in the order the mods were enabled.
pub trait ModImpl {
    /// `TickEvent`: every `runTick`, paused or not.
    fn tick(&mut self, _m: &mut Module, _cx: &mut super::TickCtx<'_>) {}
    /// `GuiDrawEvent`: the HUD, under the chat.
    fn draw(&mut self, _m: &mut Module, _hud: &mut Hud<'_, '_, '_>) {}
    /// `GuiDrawBypassDebugEvent`: before `GuiDrawEvent`, even over the
    /// debug screen.
    fn draw_bypass_debug(&mut self, _m: &mut Module, _hud: &mut Hud<'_, '_, '_>) {}
    /// `PreviewDrawEvent`: while the HUD editor is open, before
    /// `GuiDrawEvent`.
    fn preview(&mut self, _m: &mut Module, _hud: &mut Hud<'_, '_, '_>) {}
    /// `ClickEvent`: a mouse button pressed in game.
    fn click(&mut self, _m: &mut Module, _button: i32, _now_ms: i64) {}
    /// `KeyboardEvent`: a key pressed in game.
    fn key(&mut self, _m: &mut Module, _key: i32) {}
    /// `onEnable` / `onDisable`.
    fn enabled(&mut self, _m: &mut Module, _on: bool) {}
    /// For downcasting to a mod's own state.
    fn as_any(&self) -> &dyn std::any::Any;
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
}

/// A mod that only has settings (the Particles mod: the game reads them).
pub struct NoImpl;

impl ModImpl for NoImpl {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `AbstractModule`.
pub struct Module {
    pub name: &'static str,
    pub description: &'static str,
    pub creators: Vec<&'static str>,
    pub enabled: bool,
    pub default_state: bool,
    pub anchor: Option<GuiAnchor>,
    pub default_anchor: Option<GuiAnchor>,
    pub x_translation: f32,
    pub default_x_translation: f32,
    pub y_translation: f32,
    pub default_y_translation: f32,
    pub render_hud: bool,
    pub default_render_hud: bool,
    pub was_render_hud: bool,
    pub default_was_render_hud: bool,
    /// The "Temp Toggle HUD Keybind" state; never saved.
    pub hidden_from_hud: bool,
    /// The size the mod last drew at, before `masterScale`
    /// (`setDimensions`).
    pub width: f32,
    pub height: f32,
    /// `notRenderHUD`: "Toggle HUD Keybind" does nothing.
    pub not_render_hud: bool,
    pub settings: Settings,
    pub default_gui_scale: &'static str,
    pub preview: Preview,
    /// The mod's own behaviour; taken out while it runs.
    pub imp: Option<Box<dyn ModImpl>>,
}

impl std::fmt::Debug for Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Module")
            .field("name", &self.name)
            .field("enabled", &self.enabled)
            .field("anchor", &self.anchor)
            .finish_non_exhaustive()
    }
}

/// The base settings every mod starts with.
pub const SCALE: &str = "Scale";
pub const GUI_SCALE: &str = "GUI Scale";
pub const TOGGLE_KEYBIND: &str = "Toggle Mod Keybind";
pub const HIDE_KEYBIND: &str = "Toggle HUD Keybind";
pub const TEMP_HIDE_KEYBIND: &str = "Temp Toggle HUD Keybind";

/// `excludeOptions`: the choices of a "Hide when value is" setting, read by
/// [`Module::exclude_array_options`].
pub const EXCLUDE_OPTIONS: [&str; 5] = ["OFF", "Above", "Below", "At", "Not At"];

impl Module {
    /// `AbstractModule(name)`.
    pub fn new(name: &'static str) -> Self {
        Module::with_gui_scale(name, "Global")
    }

    /// `AbstractModule(name, defaultGuiScale)`.
    pub fn with_gui_scale(name: &'static str, default_gui_scale: &'static str) -> Self {
        let mut m = Module {
            name,
            description: "",
            creators: Vec::new(),
            enabled: false,
            default_state: false,
            anchor: None,
            default_anchor: None,
            x_translation: 0.0,
            default_x_translation: 0.0,
            y_translation: 0.0,
            default_y_translation: 0.0,
            render_hud: true,
            default_render_hud: true,
            was_render_hud: false,
            default_was_render_hud: false,
            hidden_from_hud: false,
            width: 0.0,
            height: 0.0,
            not_render_hud: true,
            settings: Settings::default(),
            default_gui_scale,
            preview: Preview::None,
            imp: Some(Box::new(NoImpl)),
        };
        m.push(
            Setting::new(SCALE, 1.0f32)
                .desc("Change the scale of the mod.")
                .range(0.5f32, 1.5f32)
                .unit("x")
                .center("1.0x"),
        );
        m.push(
            Setting::choice(
                GUI_SCALE,
                default_gui_scale,
                &["Global", "Default", "Small", "Normal", "Large", "Auto"],
            )
            .desc("Change the scale of the mod.")
            .level(Level::Medium),
        );
        m.push(Setting::keybind(TOGGLE_KEYBIND).level(Level::Simple));
        m.push(Setting::keybind(HIDE_KEYBIND).level(Level::Simple));
        m.push(Setting::keybind(TEMP_HIDE_KEYBIND).level(Level::Simple));
        m
    }

    /// `new Setting(this, ...)`.
    pub fn push(&mut self, s: Setting) {
        self.settings.push(s);
    }

    /// `setDefaultState` while the mod is built (the event registration
    /// is the [`super::Cb`]'s, in build order).
    pub fn set_default_state(&mut self, state: bool) {
        self.enabled = state;
        self.default_state = state;
    }

    /// `setDefaultAnchor`.
    pub fn set_default_anchor(&mut self, anchor: GuiAnchor) {
        self.anchor = Some(anchor);
        self.default_anchor = Some(anchor);
    }

    /// `setDefaultTranslations`.
    pub fn set_default_translations(&mut self, x: f32, y: f32) {
        self.x_translation = x;
        self.y_translation = y;
        self.default_x_translation = x;
        self.default_y_translation = y;
    }

    /// `setDefaultRenderHud`.
    pub fn set_default_render_hud(&mut self, on: bool) {
        self.render_hud = on;
        self.default_render_hud = on;
    }

    /// `setPreviewLabel`.
    pub fn set_preview_label(&mut self, text: &str, size: f32) {
        self.preview = Preview::Label {
            text: text.to_string(),
            size,
        };
    }

    /// `setPreviewIcon`.
    pub fn set_preview_icon(&mut self, texture: &str, w: f32, h: f32) {
        self.preview = Preview::Icon {
            texture: texture.to_string(),
            w,
            h,
        };
    }

    /// `setTranslations`.
    pub fn set_translations(&mut self, x: f32, y: f32) {
        self.x_translation = x;
        self.y_translation = y;
    }

    /// `setDimensions`.
    pub fn set_dimensions(&mut self, w: f32, h: f32) {
        self.width = w;
        self.height = h;
    }

    /// `getPosition`: the horizontal side of the mod's anchor.
    pub fn position(&self) -> Position {
        self.anchor.unwrap_or(GuiAnchor::LeftTop).horizontal()
    }

    /// `masterScale`: "Scale" × "Mod Scale Multiplier" × the "GUI Scale"
    /// (or, at "Global", the global "Mod Scale") over
    /// `CheatBreaker.getScaleFactor`.
    pub fn master_scale(&self, global: &Settings, scale_factor: f32) -> f32 {
        let gui_scale = self.settings.str(GUI_SCALE);
        let which = if gui_scale == "Global" {
            global.str(super::global::MOD_SCALE)
        } else {
            gui_scale
        };
        let mut k = 1.0f32;
        match which {
            "Small" => k *= 0.5 / scale_factor,
            "Normal" => k /= scale_factor,
            "Large" => k *= 1.5 / scale_factor,
            "Auto" => k *= 2.0 / scale_factor,
            _ => {}
        }
        self.settings.float(SCALE) * global.float(super::global::MOD_SCALE_MULTIPLIER) * k
    }

    /// `scaleAndTranslate(sr, width, height)` with the scale already
    /// worked out: scales `list` and moves it to the mod's corner.
    pub fn scale_and_translate(
        &self,
        list: &mut DrawList,
        sw: i32,
        sh: i32,
        scale: f32,
        width: f32,
        height: f32,
    ) {
        list.scale(scale, scale, scale);
        let [x, y] = anchor_offset(
            self.anchor.unwrap_or(GuiAnchor::LeftTop),
            sw,
            sh,
            width * scale,
            height * scale,
        );
        list.translate(x / scale, y / scale, 0.0);
        list.translate(self.x_translation / scale, self.y_translation / scale, 0.0);
    }

    /// `getScaledPoints`: the mod's corner in units of its own scale, with
    /// or without its translation.
    pub fn scaled_points(&self, sw: i32, sh: i32, scale: f32, translated: bool) -> [f32; 2] {
        let [x, y] = anchor_offset(
            self.anchor.unwrap_or(GuiAnchor::LeftTop),
            sw,
            sh,
            self.width * scale,
            self.height * scale,
        );
        let (tx, ty) = if translated {
            (self.x_translation, self.y_translation)
        } else {
            (0.0, 0.0)
        };
        [(x + tx) / scale, (y + ty) / scale]
    }

    /// `excludeArrayOptions`: whether `real` is hidden by a "Hide when
    /// value is" choice and the "Hidden value(s)" slider.
    pub fn exclude_array_options(choice: &str, real: i32, slider: f32) -> bool {
        let r = real as f32;
        match choice {
            "Above" => r > slider,
            "Below" => r < slider,
            "At" => r == slider,
            "Not At" => r != slider,
            _ => false,
        }
    }

    /// The mod's behaviour, downcast.
    pub fn imp_ref<T: 'static>(&self) -> Option<&T> {
        self.imp.as_ref()?.as_any().downcast_ref::<T>()
    }

    pub fn imp_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.imp.as_mut()?.as_any_mut().downcast_mut::<T>()
    }

    /// Run `f` with the mod's behaviour taken out, so it can change the
    /// mod too.
    pub fn with_imp<R>(&mut self, f: impl FnOnce(&mut dyn ModImpl, &mut Module) -> R) -> Option<R> {
        let mut imp = self.imp.take()?;
        let r = f(imp.as_mut(), self);
        self.imp = Some(imp);
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::global;

    #[test]
    fn base_settings_match_abstract_module() {
        let m = Module::new("Test");
        let names: Vec<&str> = m.settings.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                SCALE,
                GUI_SCALE,
                TOGGLE_KEYBIND,
                HIDE_KEYBIND,
                TEMP_HIDE_KEYBIND
            ]
        );
        let scale = m.settings.get(SCALE);
        assert_eq!(scale.float(), 1.0);
        assert_eq!((scale.min_f(), scale.max_f()), (Some(0.5), Some(1.5)));
        assert_eq!(scale.center_label, "1.0x");
        assert_eq!(m.settings.str(GUI_SCALE), "Global");
        assert!(m.render_hud && !m.was_render_hud && m.not_render_hud);
    }

    #[test]
    fn master_scale_follows_global_mod_scale() {
        let mut g = global::settings();
        let mut m = Module::new("Test");
        // "Default" and a legacy-free scale factor of 1 (GUI scale 2).
        assert_eq!(m.master_scale(&g, 1.0), 1.0);
        g.get_mut(global::MOD_SCALE).value = "Small".into();
        assert_eq!(m.master_scale(&g, 1.0), 0.5);
        // GUI scale 3: getScaleFactor = 1.5.
        g.get_mut(global::MOD_SCALE).value = "Auto".into();
        assert!((m.master_scale(&g, 1.5) - 2.0 / 1.5).abs() < 1e-6);
        m.settings.get_mut(GUI_SCALE).value = "Large".into();
        m.settings.get_mut(SCALE).value = 0.5f32.into();
        g.get_mut(global::MOD_SCALE_MULTIPLIER).value = 2.0f32.into();
        assert!((m.master_scale(&g, 1.0) - 1.5).abs() < 1e-6);
        // "Default" ignores the GUI scale.
        m.settings.get_mut(GUI_SCALE).value = "Default".into();
        assert!((m.master_scale(&g, 2.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn scaled_points_of_a_right_top_mod() {
        let mut m = Module::new("Test");
        m.set_default_anchor(GuiAnchor::RightTop);
        m.set_dimensions(56.0, 13.0);
        m.set_translations(-10.0, 4.0);
        assert_eq!(m.scaled_points(427, 240, 1.0, false), [369.0, 2.0]);
        assert_eq!(m.scaled_points(427, 240, 1.0, true), [359.0, 6.0]);
        assert_eq!(
            m.scaled_points(427, 240, 2.0, true),
            [(427.0 - 112.0 - 2.0 - 10.0) / 2.0, 3.0]
        );
        assert!(Module::exclude_array_options("Above", 61, 60.0));
        assert!(!Module::exclude_array_options("OFF", 61, 60.0));
        assert!(Module::exclude_array_options("Not At", 61, 60.0));
    }
}
