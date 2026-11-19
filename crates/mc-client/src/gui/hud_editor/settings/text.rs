//! `TextFieldElement`: a string setting ("Format (Background)", the
//! AutoText hotkeys). Clicking the row opens `InputFieldElementPromptGui`
//! to edit the value; a hotkey also has a key binding button.
//!
//! The row's `InputFieldElement` only ever shows its label, the value the
//! setting had when the panel was built: the mod list never hands it a
//! click or a key, so it is never focused and its text stays empty.

use super::{ActiveKeybind, Target, key_name};
use crate::cb::mods;
use crate::cb::setting::Setting;
use crate::gui::fade::jc;
use crate::gui::hud_editor::Request;
use crate::gui::hud_editor::element::theme::*;
use crate::gui::hud_editor::element::{Bounds, ButtonElement, ElemCtx, Element, FontId};
use crate::gui::hud_editor::prompt::InputFieldElementPromptGui;
use mc_render::DrawList;

/// `TextFieldElement`.
pub struct TextFieldElement {
    pub b: Bounds,
    pub target: Target,
    /// `keybindButton`.
    pub button: ButtonElement,
    /// `usingKeybind`: waiting for a key.
    pub using: bool,
    /// `showKeybind`: the setting is an AutoText hotkey.
    pub show_keybind: bool,
    /// The `InputFieldElement`'s label (`setting.getValue().toString()`).
    pub label: String,
    /// The `InputFieldElement`'s position (`setElementSize`).
    pub input_x: f32,
    pub input_y: f32,
    active: ActiveKeybind,
    key: Option<i32>,
    mouse: Option<i32>,
    /// `Keyboard.getEventKey()`: the last key pressed.
    last_key: i32,
}

impl TextFieldElement {
    pub fn new(s: &Setting, target: Target, scale: f32, active: ActiveKeybind) -> Self {
        let label = if s.has_mouse_bind {
            format!("Button {}", s.key_code + 1)
        } else {
            key_name(s.key_code)
        };
        let mut b = Bounds::new(scale);
        b.height = 18;
        TextFieldElement {
            b,
            target,
            button: ButtonElement::with_font(
                FontId::PlayBold18,
                None,
                &label,
                -100,
                0,
                50,
                18,
                jc(-9442858),
                scale,
            ),
            using: false,
            show_keybind: s.name.starts_with("Hotkey"),
            label: s.value.java_string(),
            input_x: 0.0,
            input_y: 0.0,
            active,
            key: None,
            mouse: None,
            last_key: 0,
        }
    }

    /// A key went down (`Keyboard.getEventKeyState`).
    pub fn key_event(&mut self, key: i32) {
        self.key = Some(key);
        self.last_key = key;
    }

    /// A mouse button went down; the left button never binds.
    pub fn mouse_event(&mut self, button: i32) {
        if button != 0 {
            self.mouse = Some(button);
        }
    }

    /// `clearKeybind`.
    fn clear(&mut self, cx: &mut ElemCtx) {
        self.active.borrow_mut().clear();
        self.button.option = "NONE".to_string();
        let s = &mut cx.ctx.cb.settings_mut(self.target.0).0[self.target.1];
        s.has_mouse_bind = false;
        set_key_code(s, 0);
        self.using = false;
    }

    /// Whether `key` is an AutoText hotkey's key or bound elsewhere
    /// (CheatBreaker only asks while going through the hotkeys).
    fn taken(&self, cx: &mut ElemCtx, key: i32) -> bool {
        let hotkeys: Vec<i32> = cx
            .ctx
            .cb
            .module(mods::AUTO_TEXT)
            .map(|m| m.settings.iter().map(|s| s.key_code).collect())
            .unwrap_or_default();
        hotkeys
            .into_iter()
            .any(|code| key == code || cx.ctx.cb.is_bound_to_another(self.target, key))
    }
}

/// `Setting.setKeyCode`.
fn set_key_code(s: &mut Setting, code: i32) {
    s.key_code = code;
    s.has_keycode = true;
}

impl Element for TextFieldElement {
    fn bounds(&self) -> &Bounds {
        &self.b
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        &mut self.b
    }

    fn set_dimensions(&mut self, x: i32, y: i32, width: i32, height: i32) {
        self.b.set_dimensions(x, y, width, height);
        self.input_x = (self.b.x + if self.show_keybind { 65 } else { 150 }) as f32;
        self.input_y = (y + height) as f32 - 14.0;
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        partial: f32,
    ) {
        let (key, mouse) = (self.key.take(), self.mouse.take());
        let (owner, i) = self.target;
        let name = cx.ctx.cb.settings(owner).0[i].name.clone();
        if let (true, true, Some(key)) = (self.using, self.show_keybind, key) {
            cx.ctx.play("gui.button.press");
            *self.active.borrow_mut() = name.clone();
            if self.taken(cx, key) {
                self.clear(cx);
            }
            // Backspace clears the binding.
            if key == 14 {
                self.clear(cx);
            }
            if self.button.option != "NONE" {
                self.button.conflict = false;
                let s = &mut cx.ctx.cb.settings_mut(owner).0[i];
                s.has_mouse_bind = false;
                set_key_code(s, key);
                self.button.option = key_name(s.key_code);
                self.using = false;
                self.active.borrow_mut().clear();
            }
        }
        if let (true, true, Some(button)) = (self.using, self.show_keybind, mouse) {
            cx.ctx.play("gui.button.press");
            *self.active.borrow_mut() = name.clone();
            if self.taken(cx, button) {
                self.clear(cx);
            }
            if self.last_key == 14 {
                self.clear(cx);
            }
            if self.button.option != "NONE" {
                self.button.conflict = false;
                let s = &mut cx.ctx.cb.settings_mut(owner).0[i];
                set_key_code(s, button);
                s.has_mouse_bind = true;
                self.button.option = format!("Button {}", s.key_code + 1);
                self.using = false;
                self.active.borrow_mut().clear();
            }
        }
        let Bounds {
            x,
            y,
            width: w,
            y_offset: yo,
            ..
        } = self.b;
        if self.show_keybind {
            self.button.b.y_offset = yo;
            self.button.set_dimensions(x + w - 110, y, 96, 18);
            self.button.draw(l, cx, mouse_x, mouse_y, partial);
        }
        let dark = cx.dark();
        let text2 = pick(dark, DARK_TEXT_2, LIGHT_TEXT_2);
        let fonts = cx.ctx.fonts;
        fonts.ubuntu_medium_16.draw(
            l,
            &name.to_uppercase(),
            (x + 10) as f32,
            (y + 4) as f32,
            text2,
        );
        let hk = self.show_keybind;
        super::gui_rect_i(
            l,
            x + if hk { 65 } else { 148 },
            y + 16,
            x + w - if hk { 120 } else { 16 },
            y + 17,
            text2,
        );
        // `InputFieldElement.drawElement` with no background, no text and
        // no focus: the label alone.
        fonts
            .play_bold_18
            .draw(l, &self.label, self.input_x, self.input_y, text2);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, _button: i32) {
        if self.button.is_mouse_inside(cx, mouse_x, mouse_y) && self.show_keybind {
            if !self.active.borrow().is_empty() {
                return;
            }
            let name = cx.ctx.cb.settings(self.target.0).0[self.target.1]
                .name
                .clone();
            *self.active.borrow_mut() = name;
            cx.ctx.play("gui.button.press");
            self.using = true;
            self.button.option = "<PRESS ANY KEY>".to_string();
        }
        let Bounds {
            x,
            y,
            width: w,
            scale: s,
            y_offset: yo,
            ..
        } = self.b;
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        let on_text = mx > x as f32 * s
            && mx < (x + w - if self.show_keybind { 120 } else { 40 }) as f32 * s
            && my > (y + yo) as f32 * s
            && my < (y + 18 + yo) as f32 * s;
        if on_text {
            cx.request(Request::Open(Box::new(InputFieldElementPromptGui::new(
                self.target,
                s,
            ))));
            cx.ctx.play("gui.button.press");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::Owner;

    #[test]
    fn the_label_is_the_value_when_built() {
        let s = Setting::new("Format (Background)", "[%VALUE%]");
        let t = TextFieldElement::new(&s, (Owner::Global, 0), 0.5, ActiveKeybind::default());
        assert_eq!(t.label, "[%VALUE%]");
        assert!(!t.show_keybind);
        assert_eq!(t.b.height, 18);
        assert_eq!(t.button.option, "NONE");
    }

    #[test]
    fn the_input_sits_after_the_name() {
        let s = Setting::new("Format (Background)", "x");
        let mut t = TextFieldElement::new(&s, (Owner::Global, 0), 0.5, ActiveKeybind::default());
        t.set_dimensions(100, 40, 200, 18);
        assert_eq!((t.input_x, t.input_y), (250.0, 44.0));
        let mut h = Setting::new("Hotkey 1", "/Command");
        h.key_code = 30;
        h.has_keycode = true;
        let mut t = TextFieldElement::new(&h, (Owner::Global, 0), 0.5, ActiveKeybind::default());
        assert!(t.show_keybind);
        assert_eq!(t.button.option, "A");
        t.set_dimensions(100, 40, 200, 18);
        assert_eq!(t.input_x, 165.0);
        h.has_mouse_bind = true;
        h.key_code = 1;
        let t = TextFieldElement::new(&h, (Owner::Global, 0), 0.5, ActiveKeybind::default());
        assert_eq!(t.button.option, "Button 2");
    }
}
