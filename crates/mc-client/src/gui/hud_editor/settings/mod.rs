//! The widgets the settings panel builds for each setting
//! (`ui.element.type`, `ui.element.type.custom`) and the lists
//! `ModuleListElement`'s constructor builds from them.
//!
//! Java's widgets keep a reference to their `Setting`; here a widget keeps
//! its [`Target`], the settings list and index, and reads the setting from
//! [`Cb`] each time. Writes go through [`Cb::set_value`]
//! (`Setting.setValue`) so a change on the default profile starts a new
//! profile, as in CheatBreaker.
//!
//! `Gui.drawRect` and `RenderUtil.drawRoundedRect` leave their colour as
//! the current GL colour, and CheatBreaker draws some icons in it (the
//! slider's right-hand icon is drawn in the colour of the tick under the
//! left one); [`gui_rect`] and [`round_rect`] do the same to the draw
//! list. The panels put the colour back when they are done.

pub mod basic;
pub mod color;
pub mod custom;
pub mod text;

use super::element::{Bounds, ElemCtx, Element};
use crate::cb::module::{GUI_SCALE, HIDE_KEYBIND, SCALE, TEMP_HIDE_KEYBIND};
use crate::cb::setting::{Setting, SettingType};
use crate::cb::{Cb, Owner, global, mods};
use crate::gui::render_util::rounded_rect;
use mc_render::{DrawList, TextureId, argb};
use std::cell::RefCell;
use std::rc::Rc;

/// The setting a widget edits: its list and its index there.
pub type Target = (Owner, usize);

/// `ModuleAutoText.activeKeybindName`, shared by the text fields of one
/// panel (the AutoText mod is not ported, so the panel keeps it).
pub type ActiveKeybind = Rc<RefCell<String>>;

/// The `client/icons/` texture called `name`.
pub(crate) fn icon(name: &str) -> String {
    format!("minecraft/client/icons/{name}")
}

/// `Gui.drawRect`, which leaves the rectangle's colour as the GL colour.
pub(crate) fn gui_rect(l: &mut DrawList, x1: f32, y1: f32, x2: f32, y2: f32, color: u32) {
    l.rect(x1, y1, x2, y2, color);
    let c = argb(color);
    l.set_color(c[0], c[1], c[2], c[3]);
}

/// [`gui_rect`] with Java's `int` arguments.
pub(crate) fn gui_rect_i(l: &mut DrawList, x1: i32, y1: i32, x2: i32, y2: i32, color: u32) {
    gui_rect(l, x1 as f32, y1 as f32, x2 as f32, y2 as f32, color);
}

/// `RenderUtil.drawRoundedRect`, which also leaves its colour set.
pub(crate) fn round_rect(
    l: &mut DrawList,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    radius: f64,
    color: u32,
) {
    rounded_rect(l, x1, y1, x2, y2, radius, color);
    let c = argb(color);
    l.set_color(c[0], c[1], c[2], c[3]);
}

/// `Gui.drawRectWithOutline(x1, y1, x2, y2, thickness, outline, body)`.
#[allow(clippy::too_many_arguments)] // mirrors the Java signature
pub(crate) fn rect_with_outline(
    l: &mut DrawList,
    f: f32,
    f2: f32,
    f3: f32,
    f4: f32,
    f5: f32,
    outline: u32,
    body: u32,
) {
    gui_rect(l, f + f5, f2 + f5, f3 - f5, f4 - f5, body);
    gui_rect(l, f, f2 + f5, f + f5, f4 - f5, outline);
    gui_rect(l, f3 - f5, f2 + f5, f3, f4 - f5, outline);
    gui_rect(l, f, f2, f3, f2 + f5, outline);
    gui_rect(l, f, f4 - f5, f3, f4, outline);
}

/// `RenderUtil.drawCircle(x, y, radius)`: a `GL_TRIANGLE_FAN` in the
/// current colour, from the centre round 30 steps of the circle.
pub(crate) fn draw_circle(l: &mut DrawList, d: f64, d2: f64, d3: f64) {
    let mut pts = vec![[d as f32, d2 as f32]];
    let d4 = std::f64::consts::PI * 2.0;
    let d5 = d4 / 30.0;
    let mut d6 = -d5;
    while d6 < d4 {
        pts.push([
            (d + d3 * (-d6).cos()) as f32,
            (d2 + d3 * (-d6).sin()) as f32,
        ]);
        d6 += d5;
    }
    l.bind(TextureId::WHITE);
    l.polygon(&pts);
}

/// `String.equalsIgnoreCase`: the same length and every pair of
/// characters equal, in upper case or in lower case.
pub(crate) fn java_equals_ignore_case(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    a.len() == b.len()
        && a.iter().zip(&b).all(|(&x, &y)| {
            let upper = |c: char| c.to_uppercase().next().unwrap_or(c);
            let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
            x == y || upper(x) == upper(y) || lower(upper(x)) == lower(upper(y))
        })
}

/// `Math.round(float)`: halves round up.
pub(crate) fn java_round_float(f: f32) -> i32 {
    ((f as f64) + 0.5).floor() as i32
}

/// `Keyboard.getKeyName(code)` (`null`, which CheatBreaker would crash
/// on, is empty).
pub(crate) fn key_name(code: i32) -> String {
    crate::keys::key_name(code).unwrap_or_default().to_string()
}

/// A setting widget of the settings panel.
pub enum Widget {
    Toggle(basic::Toggle),
    Choice(basic::Choice),
    Label(basic::Label),
    Slider(custom::NewSlider),
    Color(color::ColorPicker),
    Keybind(custom::Keybind),
    Potions(custom::ExcludePotions),
    Text(text::TextFieldElement),
}

impl Widget {
    fn element(&self) -> &dyn Element {
        match self {
            Widget::Toggle(w) => w,
            Widget::Choice(w) => w,
            Widget::Label(w) => w,
            Widget::Slider(w) => w,
            Widget::Color(w) => w,
            Widget::Keybind(w) => w,
            Widget::Potions(w) => w,
            Widget::Text(w) => w,
        }
    }

    fn element_mut(&mut self) -> &mut dyn Element {
        match self {
            Widget::Toggle(w) => w,
            Widget::Choice(w) => w,
            Widget::Label(w) => w,
            Widget::Slider(w) => w,
            Widget::Color(w) => w,
            Widget::Keybind(w) => w,
            Widget::Potions(w) => w,
            Widget::Text(w) => w,
        }
    }

    /// The widget's `setting`.
    pub fn target(&self) -> Target {
        match self {
            Widget::Toggle(w) => w.target,
            Widget::Choice(w) => w.target,
            Widget::Label(w) => w.target,
            Widget::Slider(w) => w.target,
            Widget::Color(w) => w.target,
            Widget::Keybind(w) => w.target,
            Widget::Potions(w) => w.target,
            Widget::Text(w) => w.target,
        }
    }

    /// A key pressed while the panel is shown, for the widgets that read
    /// `Keyboard.getEventKey` while drawing (the key bindings).
    pub fn key_event(&mut self, key: i32) {
        match self {
            Widget::Keybind(w) => w.key_event(key),
            Widget::Text(w) => w.key_event(key),
            _ => {}
        }
    }

    /// A mouse button pressed while the panel is shown
    /// (`Mouse.getEventButton`).
    pub fn mouse_event(&mut self, button: i32) {
        match self {
            Widget::Keybind(w) => w.mouse_event(button),
            Widget::Text(w) => w.mouse_event(button),
            _ => {}
        }
    }
}

impl Element for Widget {
    fn bounds(&self) -> &Bounds {
        self.element().bounds()
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        self.element_mut().bounds_mut()
    }

    fn set_dimensions(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.element_mut().set_dimensions(x, y, width, height);
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        partial: f32,
    ) {
        self.element_mut().draw(l, cx, mouse_x, mouse_y, partial);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, button: i32) {
        self.element_mut().mouse_click(cx, mouse_x, mouse_y, button);
    }

    fn height(&self) -> i32 {
        self.element().height()
    }
}

/// The widget `ModuleListElement`'s constructor makes for one of a mod's
/// settings, if any.
fn module_widget(
    cb: &Cb,
    module: usize,
    index: usize,
    scale: f32,
    active: &ActiveKeybind,
) -> Option<Widget> {
    let m = &cb.modules[module];
    let s: &Setting = &m.settings.0[index];
    let target = (Owner::Module(module), index);
    // The mod's own `scale`, `guiScale`, `tempHideFromHUDKeybind` and
    // `hideFromHUDKeybind` settings are left out for mods off the HUD,
    // except for the crosshair.
    let not_crosshair = m.name != mods::CROSSHAIR;
    let off_hud = m.anchor.is_none() && not_crosshair;
    Some(match s.java_type()? {
        SettingType::Boolean => Widget::Toggle(basic::Toggle::new(target, scale)),
        SettingType::Double | SettingType::Integer | SettingType::Float => {
            if off_hud && s.name == SCALE {
                return None;
            }
            let integer = s.java_type() == Some(SettingType::Integer);
            if integer && s.name.to_lowercase().contains("color") {
                Widget::Color(color::ColorPicker::new(target, scale))
            } else if integer && s.name.ends_with("Keybind") {
                if off_hud && s.name == TEMP_HIDE_KEYBIND {
                    return None;
                }
                if m.not_render_hud && not_crosshair && s.name == HIDE_KEYBIND {
                    return None;
                }
                Widget::Keybind(custom::Keybind::new(s, target, scale))
            } else {
                Widget::Slider(custom::NewSlider::new(s, target, scale))
            }
        }
        SettingType::ArrayList => Widget::Potions(custom::ExcludePotions::new(target, scale)),
        SettingType::StringArray => {
            if off_hud && s.name == GUI_SCALE {
                return None;
            }
            Widget::Choice(basic::Choice::new(target, scale))
        }
        SettingType::String => {
            let text = s.name.ends_with("String")
                || s.name.contains("Background)")
                || (s.name.starts_with("Hotkey") && (s.has_keycode || s.has_mouse_bind))
                // The port's own text settings (Keymod's "Custom Label").
                || s.name == crate::cb::mods::keymod::CUSTOM_LABEL;
            if text {
                Widget::Text(text::TextFieldElement::new(
                    s,
                    target,
                    scale,
                    active.clone(),
                ))
            } else if java_equals_ignore_case(&s.name, "label") {
                // A label equal to the crosshair's preview label is followed
                // by a `CrosshairElement`; the Crosshair mod is not ported.
                Widget::Label(basic::Label::new(target, scale))
            } else {
                return None;
            }
        }
    })
}

/// `moduleElementListMap.get(module)`: a mod's widgets, in the order of
/// its settings (none for the minimap, which has its own options).
pub fn module_widgets(cb: &Cb, module: usize, scale: f32, active: &ActiveKeybind) -> Vec<Widget> {
    if cb.modules[module].name == mods::MINIMAP {
        return Vec::new();
    }
    (0..cb.modules[module].settings.len())
        .filter_map(|i| module_widget(cb, module, i, scale, active))
        .collect()
}

/// `settingElement`: the widgets of the CheatBreaker settings.
pub fn global_widgets(cb: &Cb, scale: f32) -> Vec<Widget> {
    let mut out = Vec::new();
    for (i, s) in cb.global.iter().enumerate() {
        let target = (Owner::Global, i);
        match s.java_type() {
            Some(SettingType::Boolean) => {
                out.push(Widget::Toggle(basic::Toggle::new(target, scale)))
            }
            Some(SettingType::Double | SettingType::Integer | SettingType::Float) => {
                let integer = s.java_type() == Some(SettingType::Integer);
                if integer && s.name.to_lowercase().contains("color") {
                    out.push(Widget::Color(color::ColorPicker::new(target, scale)));
                } else if s.name != global::CURRENT_MENU {
                    out.push(Widget::Slider(custom::NewSlider::new(s, target, scale)));
                }
            }
            Some(SettingType::StringArray) => {
                out.push(Widget::Choice(basic::Choice::new(target, scale)))
            }
            Some(SettingType::String) if java_equals_ignore_case(&s.name, "label") => {
                out.push(Widget::Label(basic::Label::new(target, scale)))
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::module::Module;
    use crate::cb::setting::{Setting, Value};

    fn cb() -> Cb {
        Cb::new(std::path::Path::new("."))
    }

    fn kinds(list: &[Widget]) -> Vec<&'static str> {
        list.iter()
            .map(|w| match w {
                Widget::Toggle(_) => "toggle",
                Widget::Choice(_) => "choice",
                Widget::Label(_) => "label",
                Widget::Slider(_) => "slider",
                Widget::Color(_) => "color",
                Widget::Keybind(_) => "keybind",
                Widget::Potions(_) => "potions",
                Widget::Text(_) => "text",
            })
            .collect()
    }

    #[test]
    fn settings_become_the_java_widgets() {
        let mut cb = cb();
        let mut m = Module::new("Test");
        m.push(Setting::label("Options"));
        m.push(Setting::new("On", true));
        m.push(Setting::new("Size", 2.0f32).range(1.0f32, 3.0f32));
        m.push(Setting::color("Text Color", -1));
        m.push(Setting::choice("Mode", "a", &["a", "b"]));
        m.push(Setting::new("Custom String", "x"));
        m.push(Setting::new("Plain", "x"));
        m.push(Setting::new("Ids", Value::List(vec![])).accepted_values(&[1]));
        cb.modules.push(m);
        let i = cb.modules.len() - 1;
        let active = ActiveKeybind::default();
        let list = module_widgets(&cb, i, 0.5, &active);
        // `Module::new` adds the HUD settings first; this mod is off the
        // HUD, so its scale, GUI scale and temporary hide binding are left
        // out.
        let names: Vec<&str> = list
            .iter()
            .map(|w| cb.modules[i].settings.0[w.target().1].name.as_str())
            .collect();
        assert!(!names.contains(&SCALE));
        assert!(!names.contains(&GUI_SCALE));
        assert!(!names.contains(&TEMP_HIDE_KEYBIND));
        assert!(names.contains(&crate::cb::module::TOGGLE_KEYBIND));
        let own: Vec<&str> = kinds(&list)
            .into_iter()
            .zip(&names)
            .filter(|(_, n)| {
                [
                    "label",
                    "On",
                    "Size",
                    "Text Color",
                    "Mode",
                    "Custom String",
                    "Ids",
                ]
                .contains(n)
            })
            .map(|(k, _)| k)
            .collect();
        assert_eq!(
            own,
            [
                "label", "toggle", "slider", "color", "choice", "text", "potions"
            ]
        );
    }

    #[test]
    fn mods_on_the_hud_keep_their_scale_settings() {
        let mut cb = cb();
        let i = cb.module_index(mods::POTION_EFFECTS).unwrap();
        cb.modules[i].anchor = Some(crate::cb::anchor::GuiAnchor::LeftTop);
        let active = ActiveKeybind::default();
        let list = module_widgets(&cb, i, 0.5, &active);
        let names: Vec<&str> = list
            .iter()
            .map(|w| cb.modules[i].settings.0[w.target().1].name.as_str())
            .collect();
        assert!(names.contains(&SCALE));
        assert!(names.contains(&TEMP_HIDE_KEYBIND));
        cb.modules[i].anchor = None;
        let list = module_widgets(&cb, i, 0.5, &active);
        assert!(
            list.iter()
                .all(|w| cb.modules[i].settings.0[w.target().1].name != SCALE)
        );
    }

    #[test]
    fn the_global_list_skips_the_current_menu() {
        let cb = cb();
        let list = global_widgets(&cb, 0.5);
        assert!(
            list.iter()
                .all(|w| cb.global.0[w.target().1].name != global::CURRENT_MENU)
        );
        let dark = cb.global.index(global::DARK_MODE).unwrap();
        assert!(
            list.iter()
                .any(|w| matches!(w, Widget::Toggle(_)) && w.target().1 == dark)
        );
        let color = cb.global.index(global::DEFAULT_COLOR).unwrap();
        assert!(
            list.iter()
                .any(|w| matches!(w, Widget::Color(_)) && w.target().1 == color)
        );
    }

    #[test]
    fn java_string_helpers() {
        assert!(java_equals_ignore_case("Vertical", "vERTICAL"));
        assert!(!java_equals_ignore_case("a", "ab"));
        assert_eq!(java_round_float(2.5), 3);
        assert_eq!(java_round_float(-2.5), -2);
        assert_eq!(java_round_float(0.499_999_97), 0);
        assert_eq!(key_name(14), "BACK");
        assert_eq!(key_name(0), "NONE");
    }

    #[test]
    fn circles_have_the_java_point_count() {
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        draw_circle(&mut l, 10.0, 10.0, 4.0);
        // The centre and 31 points round: 30 triangles.
        assert_eq!(l.vertices.len(), 30 * 3);
    }
}
