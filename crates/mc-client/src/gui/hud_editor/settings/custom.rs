//! `ui.element.type.custom`: `NewSliderElement`, `KeybindElement`,
//! `ExcludePotionsElement` and `GlobalSettingsElement`.
//!
//! `CrosshairElement` (the crosshair preview under the Crosshair mod's
//! preview label) needs the Crosshair mod, `XRayOptionsElement` a staff
//! mod, and `WorldTimeElement` is never built by CheatBreaker; none of
//! them is here.

use super::{
    Target, draw_circle, gui_rect, gui_rect_i, icon, java_equals_ignore_case, java_round_float,
    key_name, round_rect,
};
use crate::cb::mods::potion_effects::{EXCLUDABLE, INVENTORY};
use crate::cb::setting::{
    Setting, SettingType, Value, java_float, parse_java_double, parse_java_float,
};
use crate::gui::fade::jc;
use crate::gui::hud_editor::element::theme::*;
use crate::gui::hud_editor::element::{
    Bounds, ButtonElement, ElemCtx, Element, FontId, java_round,
};
use crate::gui::render_util::{render_icon, render_icon_rect};
use mc_render::{DrawList, TextureId};

/// The slider's track length in units (`n3 - 18`).
const TRACK: f64 = 130.0;

/// `NewSliderElement`: a setting's number on a track, with the track's
/// end icons or a centre label when the setting names them.
pub struct NewSlider {
    pub b: Bounds,
    pub target: Target,
    /// `settingValue`: the value the knob shows, easing towards the
    /// setting's.
    pub setting_value: f32,
    /// `value`: the value under the mouse while dragging.
    pub value: f32,
    pub interacting: bool,
    pub has_icon: bool,
    pub has_center_label: bool,
}

/// `Float.parseFloat("" + value)`.
fn float_of(v: &Value) -> f32 {
    parse_java_float(&v.java_string()).unwrap_or(0.0)
}

/// The value the mouse is over while dragging: the track maps `min..max`
/// onto 130 units from `x + 180`, rounded to hundredths, then to a whole
/// number for an integer setting or with left Shift held, and kept in
/// range.
pub fn drag_value(min: f32, max: f32, mouse_x: i32, x: i32, scale: f32, whole: bool) -> f32 {
    let a = mouse_x as f32 - (x + 180) as f32 * scale;
    let v = min as f64 + a as f64 * ((max - min) as f64 / (TRACK * scale as f64));
    let mut value = java_round(v * 100.0) as f32 / 100.0;
    if whole {
        value = java_round_float(value) as f32;
    }
    if value < min {
        value = min;
    } else if value > max {
        value = max;
    }
    value
}

/// One frame of the knob easing from `shown` towards `target`: faster
/// the further it has to go and the wider the range, slower at higher
/// frame rates.
pub fn ease(shown: f32, target: f32, min: f32, max: f32, fps: u32) -> f32 {
    let f3 = if target < shown {
        shown - target
    } else {
        target - shown
    };
    let mut f6 = ((max - min) / 20.0 + f3 * 8.0) / (fps + 1) as f32;
    if (f6 as f64) < 0.18f32 as f64 * 5.555_555_334_797_621E-4 {
        f6 = 2.133_333_4 * 4.687_499_7E-5;
    }
    if shown < target {
        if shown + f6 <= target {
            shown + f6
        } else {
            target
        }
    } else if shown > target {
        if shown - f6 >= target {
            shown - f6
        } else {
            target
        }
    } else {
        shown
    }
}

/// The value as the setting's type stores it: `Integer.parseInt((int)
/// value + "")`, the float, or `Double.parseDouble(value + "")`.
pub fn typed_value(kind: Option<SettingType>, value: f32) -> Option<Value> {
    match kind {
        Some(SettingType::Integer) => Some(Value::Int(value as i32)),
        Some(SettingType::Float) => Some(Value::Float(value)),
        Some(SettingType::Double) => parse_java_double(&java_float(value)).map(Value::Double),
        _ => None,
    }
}

impl NewSlider {
    pub fn new(s: &Setting, target: Target, scale: f32) -> Self {
        let mut b = Bounds::new(scale);
        b.height = 22;
        NewSlider {
            b,
            target,
            setting_value: float_of(&s.value),
            value: 0.0,
            interacting: false,
            has_icon: false,
            has_center_label: false,
        }
    }

    /// `ff`: the bottom of the track's hover zone.
    fn ff(&self) -> i32 {
        if self.b.height == 12 { 10 } else { 20 }
    }
}

impl Element for NewSlider {
    fn bounds(&self) -> &Bounds {
        &self.b
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        &mut self.b
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        _partial: f32,
    ) {
        let n3 = 148;
        if self.interacting && !cx.ctx.mouse_down[0] {
            self.interacting = false;
        }
        let (mut y_pos, mut y_pos2, mut y_pos3, mut ff) = (8.0f32, 16.0f32, 17.25f32, 20);
        let Bounds {
            x,
            y,
            scale: sc,
            y_offset: yo,
            ..
        } = self.b;
        let dark = cx.dark();
        let fonts = cx.ctx.fonts;
        let font = &fonts.ubuntu_medium_16;
        let s = cx.ctx.cb.settings(self.target.0).0[self.target.1].clone();
        let text = pick(dark, DARK_TEXT, LIGHT_TEXT);
        let text2 = pick(dark, DARK_TEXT_2, LIGHT_TEXT_2);
        if !s.center_label.is_empty() {
            let cx2 = (x + 172 + n3 / 2) as f32;
            font.draw_centered(l, &s.center_label, cx2, (y - 2) as f32, text2);
            gui_rect(
                l,
                cx2 - 0.5,
                (y + 8) as f32,
                cx2 + 0.5,
                (y + 14) as f32,
                text,
            );
            self.has_center_label = true;
        }
        let d = if dark { 1.0 } else { 0.0 };
        l.set_color(d, d, d, 0.43);
        let left = (x + 180) as f32;
        let right = (x + 170 + n3 - 10) as f32;
        let ticks = |l: &mut DrawList| {
            gui_rect(
                l,
                left - 0.450_980_4 * 1.108_695_6,
                (y + 12) as f32,
                left + 0.456_521_75 * 1.095_238_1,
                (y + 14) as f32,
                text,
            );
        };
        let right_tick = |l: &mut DrawList| {
            gui_rect(
                l,
                right - 1.1875 * 0.421_052_63,
                (y + 12) as f32,
                right + 0.467_391_3 * 1.069_767_5,
                (y + 14) as f32,
                text,
            );
        };
        let end = (x + 170 + n3) as f32;
        if !s.left_icon.is_empty() && !s.right_icon.is_empty() {
            let lt = cx.ctx.texture(&icon(&format!("{}.png", s.left_icon)));
            let rt = cx.ctx.texture(&icon(&format!("{}.png", s.right_icon)));
            render_icon_rect(l, lt, left - 5.0, (y + 3) as f32, 10.0, 10.0);
            ticks(l);
            render_icon_rect(l, rt, end - 10.0 - 5.0, (y + 3) as f32, 10.0, 10.0);
            right_tick(l);
            self.has_icon = true;
        } else if s.name.ends_with("Opacity") {
            let lt = cx.ctx.texture(&icon("circle-hollow-64.png"));
            let rt = cx.ctx.texture(&icon("circle-64.png"));
            render_icon_rect(l, lt, left - 4.0, (y + 3) as f32, 7.5, 7.5);
            ticks(l);
            render_icon_rect(l, rt, end - 7.5 - 6.5, (y + 3) as f32, 7.5, 7.5);
            right_tick(l);
            self.has_icon = true;
        } else if s.name.ends_with("Volume") {
            let lt = cx.ctx.texture(&icon("volume-mute-64.png"));
            let rt = cx.ctx.texture(&icon("volume-up-64.png"));
            render_icon_rect(l, lt, left - 3.25, (y + 3) as f32, 7.5, 7.5);
            ticks(l);
            render_icon_rect(l, rt, end - 7.5 - 5.0, (y + 3) as f32, 7.5, 7.5);
            right_tick(l);
            self.has_icon = true;
        } else if s.name == "World Time" {
            let lt = cx.ctx.texture(&icon("moon-64.png"));
            let rt = cx.ctx.texture(&icon("sun-64.png"));
            render_icon_rect(l, lt, left - 3.25, (y + 3) as f32, 7.5, 7.5);
            ticks(l);
            render_icon_rect(l, rt, right - 5.0, (y + 2) as f32, 10.0, 10.0);
            right_tick(l);
            self.has_icon = true;
        }
        if s.name.ends_with("Scale") || s.name.ends_with("Scale Multiplier") {
            let t = cx.ctx.texture(&icon("letter-t-64.png"));
            render_icon_rect(l, t, left - 3.0, (y + 4) as f32, 6.0, 6.0);
            ticks(l);
            render_icon_rect(l, t, right - 4.0, y as f32 + 2.5, 8.0, 8.0);
            right_tick(l);
            self.has_icon = true;
        }
        if !self.has_icon && !self.has_center_label {
            self.b.height = 12;
            y_pos = 2.0;
            y_pos2 = 6.0;
            y_pos3 = 7.25;
            ff = 10;
        }
        font.draw(
            l,
            &s.name.to_uppercase(),
            (x + 10) as f32,
            y as f32 + y_pos,
            text2,
        );
        if s.show_value {
            let string = s.value.java_string() + &s.unit;
            let at = (x + 169) as f32 - font.string_width(&string) as f32;
            font.draw(l, &string, at, y as f32 + y_pos, text2);
        }
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        let bl = mx > (x + 170) as f32 * sc
            && mx < (x + 170 + n3 - 2) as f32 * sc
            && my > (y + 4 + yo) as f32 * sc
            && my < (y + ff + yo) as f32 * sc;
        round_rect(
            l,
            (x + 174) as f64,
            (y as f32 + y_pos2) as f64,
            (x + 170 + n3 - 4) as f64,
            (y as f32 + y_pos2 + 2.0) as f64,
            1.0,
            if bl { text2 } else { text },
        );
        let (Some(min), Some(max)) = (&s.min, &s.max) else {
            return;
        };
        let (f4, f5) = (float_of(min), float_of(max));
        let kind = s.java_type();
        if self.interacting {
            // `Keyboard.isKeyDown(Keyboard.KEY_LSHIFT)`.
            let whole = kind == Some(SettingType::Integer) || cx.ctx.keys_held.contains(&42);
            self.value = drag_value(f4, f5, mouse_x, x, sc, whole);
            if let Some(v) = typed_value(kind, self.value) {
                cx.ctx.cb.set_value(self.target.0, self.target.1, v);
            }
        }
        let current = float_of(&cx.ctx.cb.settings(self.target.0).0[self.target.1].value);
        self.setting_value = ease(self.setting_value, current, f4, f5, cx.ctx.fps);
        let d2 = (100.0f32 * ((self.setting_value - f4) / (f5 - f4))) as f64;
        round_rect(
            l,
            (x + 174) as f64,
            (y as f32 + y_pos2) as f64,
            (x + 180) as f64 + TRACK * d2 / 100.0,
            (y as f32 + y_pos2 + 2.0) as f64,
            4.0,
            jc(-12418828),
        );
        let knob_y = (y as f32 + y_pos3) as f64;
        l.set_color(0.666_666_7 * 0.375, 0.45, 1.0, 1.0);
        draw_circle(
            l,
            (x as f32 + 1359.3749 * 0.133_333_34) as f64 + TRACK * d2 / 100.0,
            knob_y,
            31.125_001_159_496_648 * 0.144_578_307_867_050_17,
        );
        l.set_color(1.0, 1.0, 1.0, 1.0);
        draw_circle(
            l,
            (x as f32 + 39.5 * 4.588_608) as f64 + TRACK * d2 / 100.0,
            knob_y,
            1.687_500_004_656_612_9 * 1.6f32 as f64,
        );
    }

    fn mouse_click(&mut self, _cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, button: i32) {
        let Bounds {
            x,
            y,
            scale: s,
            y_offset: yo,
            ..
        } = self.b;
        let ff = self.ff();
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        let hovering = mx > (x + 170) as f32 * s
            && mx < (x + 170 + 148 - 2) as f32 * s
            && my > (y + 4 + yo) as f32 * s
            && my < (y + ff + yo) as f32 * s;
        if button == 0 && hovering {
            self.interacting = true;
        }
    }
}

/// `KeybindElement`: a key binding's key or mouse button, set by clicking
/// the button and pressing a key (Backspace clears it) or another mouse
/// button.
///
/// CheatBreaker reads the last LWJGL key and mouse events while drawing;
/// the panel hands the presses in through [`Keybind::key_event`] and
/// [`Keybind::mouse_event`], and the next draw takes them.
pub struct Keybind {
    pub b: Bounds,
    pub target: Target,
    pub button: ButtonElement,
    /// `using`: waiting for a key.
    pub using: bool,
    key: Option<i32>,
    mouse: Option<i32>,
}

/// The button's text for a binding: the key's name, or "Button n" for a
/// mouse button (counted from 1).
fn binding_label(s: &Setting) -> String {
    if s.has_mouse_bind {
        format!("Button {}", s.int() + 1)
    } else {
        key_name(s.int())
    }
}

impl Keybind {
    pub fn new(s: &Setting, target: Target, scale: f32) -> Self {
        let mut b = Bounds::new(scale);
        b.height = 15;
        Keybind {
            b,
            target,
            button: ButtonElement::with_font(
                FontId::PlayBold18,
                None,
                &binding_label(s),
                -100,
                0,
                96,
                18,
                jc(-9442858),
                scale,
            ),
            using: false,
            key: None,
            mouse: None,
        }
    }

    /// A key went down (`Keyboard.getEventKeyState`).
    pub fn key_event(&mut self, key: i32) {
        self.key = Some(key);
    }

    /// A mouse button went down; the left button never binds.
    pub fn mouse_event(&mut self, button: i32) {
        if button != 0 {
            self.mouse = Some(button);
        }
    }

    /// Bind nothing: CheatBreaker's answer to Backspace or a key already
    /// in use.
    fn clear(&mut self, cx: &mut ElemCtx) {
        let (owner, i) = self.target;
        cx.ctx.cb.set_value(owner, i, Value::Int(0));
        self.button.option = "NONE".to_string();
        cx.ctx.cb.settings_mut(owner).0[i].has_mouse_bind = false;
        self.using = false;
    }
}

impl Element for Keybind {
    fn bounds(&self) -> &Bounds {
        &self.b
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        &mut self.b
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        partial: f32,
    ) {
        let Bounds {
            x,
            y,
            width: w,
            y_offset: yo,
            ..
        } = self.b;
        let (key, mouse) = (self.key.take(), self.mouse.take());
        let (owner, i) = self.target;
        let dark = cx.dark();
        let name = cx.ctx.cb.settings(owner).0[i].name.to_uppercase();
        cx.ctx.fonts.ubuntu_medium_16.draw(
            l,
            &name,
            (x + 10) as f32,
            (y + 4) as f32,
            pick(dark, DARK_TEXT_2, LIGHT_TEXT_2),
        );
        if let (true, Some(key)) = (self.using, key) {
            cx.ctx.play("gui.button.press");
            if java_equals_ignore_case(&key_name(key), "Back")
                || cx.ctx.cb.is_bound_to_another(self.target, key)
            {
                self.clear(cx);
                return;
            }
            cx.ctx.cb.set_value(owner, i, Value::Int(key));
            cx.ctx.cb.settings_mut(owner).0[i].has_mouse_bind = false;
            self.button.option = key_name(cx.ctx.cb.settings(owner).0[i].int());
            self.using = false;
        }
        if let (true, Some(button)) = (self.using, mouse) {
            if cx.ctx.cb.is_bound_to_another(self.target, button) {
                self.clear(cx);
                return;
            }
            cx.ctx.cb.set_value(owner, i, Value::Int(button));
            cx.ctx.cb.settings_mut(owner).0[i].has_mouse_bind = true;
            self.button.option = format!("Button {}", cx.ctx.cb.settings(owner).0[i].int() + 1);
            self.using = false;
        }
        self.button.b.y_offset = yo;
        self.button.set_dimensions(x + w - 110, y, 96, 18);
        self.button.draw(l, cx, mouse_x, mouse_y, partial);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, _button: i32) {
        if self.button.is_mouse_inside(cx, mouse_x, mouse_y) {
            cx.ctx.play("gui.button.press");
            self.using = true;
            self.button.option = "<PRESS ANY KEY>".to_string();
        }
    }
}

/// `ExcludePotionsElement`: the potion effects as a grid of their icons,
/// green when excluded.
pub struct ExcludePotions {
    pub b: Bounds,
    pub target: Target,
}

/// The grid cell of the `n`th potion: 15 to a row, 20 units apart.
fn cell(x: i32, y: i32, n: i32) -> (i32, i32) {
    (x + 12 + n % 15 * 20, y + 14 + n / 15 * 20)
}

impl ExcludePotions {
    pub fn new(target: Target, scale: f32) -> Self {
        let mut b = Bounds::new(scale);
        b.height = 50;
        ExcludePotions { b, target }
    }

    fn over(&self, n5: i32, n6: i32, mouse_x: i32, mouse_y: i32) -> bool {
        let (s, yo) = (self.b.scale, self.b.y_offset);
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        mx > (n5 - 2) as f32 * s
            && mx < (n5 + 18) as f32 * s
            && my > (n6 - 2 + yo) as f32 * s
            && my < (n6 + 18 + yo) as f32 * s
    }
}

impl Element for ExcludePotions {
    fn bounds(&self) -> &Bounds {
        &self.b
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        &mut self.b
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        _partial: f32,
    ) {
        let Bounds { x, y, .. } = self.b;
        let dark = cx.dark();
        let inventory = cx.ctx.texture(INVENTORY);
        let s = &cx.ctx.cb.settings(self.target.0).0[self.target.1];
        cx.ctx.fonts.ubuntu_medium_16.draw(
            l,
            &s.name.to_uppercase(),
            (x + 10) as f32,
            (y + 2) as f32,
            pick(dark, DARK_TEXT_2, LIGHT_TEXT_2),
        );
        let excluded = s.list().to_vec();
        // CheatBreaker draws the icons with the GUI item lighting on; they
        // are drawn unlit here.
        l.set_color(1.0, 1.0, 1.0, 1.0);
        let mut n = 0;
        for id in EXCLUDABLE {
            let Some(potion) = mc_item::potion::by_id(id) else {
                continue;
            };
            let (n5, n6) = cell(x, y, n);
            if excluded.contains(&id) {
                gui_rect_i(l, n5 - 2, n6 - 2, n5 + 18, n6 + 18, 0x7F00_FF00);
            } else if self.over(n5, n6, mouse_x, mouse_y) {
                gui_rect_i(l, n5 - 2, n6 - 2, n5 + 18, n6 + 18, 0x4F00_00FF);
            }
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.bind(inventory);
            let n7 = potion.icon as i32;
            l.textured_modal(
                (n5 - 1) as f32,
                n6 as f32 - 1.0,
                (n7 % 8 * 18) as f32,
                (198 + n7 / 8 * 18) as f32,
                18.0,
                18.0,
            );
            l.bind(TextureId::WHITE);
            n += 1;
        }
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, button: i32) {
        let Bounds { x, y, .. } = self.b;
        let (owner, i) = self.target;
        let accepted = cx.ctx.cb.settings(owner).0[i].accepted_values.clone();
        for (n, item) in accepted.into_iter().enumerate() {
            let (n7, n8) = cell(x, y, n as i32);
            if self.over(n7, n8, mouse_x, mouse_y) && button == 0 {
                let mut list = cx.ctx.cb.settings(owner).0[i].list().to_vec();
                if list.contains(&item) {
                    list.retain(|&v| v != item);
                } else {
                    list.push(item);
                }
                // The list is changed in place before `setValue`, so a
                // profile the change starts already holds it.
                cx.ctx.cb.settings_mut(owner).0[i].value = Value::List(list.clone());
                cx.ctx.cb.set_value(owner, i, Value::List(list));
                cx.ctx.play("gui.button.press");
            }
        }
    }
}

/// `GlobalSettingsElement`: the "CheatBreaker Settings" row at the top of
/// the mod list.
pub struct GlobalSettingsElement {
    pub b: Bounds,
    pub highlight: u32,
    /// `progressiveRect`: the highlight's height, out of 75.
    pub progressive_rect: i32,
}

impl GlobalSettingsElement {
    pub fn new(highlight: u32, scale: f32) -> Self {
        GlobalSettingsElement {
            b: Bounds::new(scale),
            highlight,
            progressive_rect: 0,
        }
    }
}

impl Element for GlobalSettingsElement {
    fn bounds(&self) -> &Bounds {
        &self.b
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        &mut self.b
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        _partial: f32,
    ) {
        let bl = self.is_mouse_inside(cx, mouse_x, mouse_y);
        let n3 = 75;
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        let dark = cx.dark();
        gui_rect_i(
            l,
            x,
            y + h - 1,
            x + w,
            y + h,
            pick(dark, DARK_DULL_TEXT, LIGHT_DULL_TEXT),
        );
        let f2 = cx.fps_transition_speed(790.0);
        if bl {
            if self.progressive_rect < n3 {
                self.progressive_rect = (self.progressive_rect as f32 + f2) as i32;
                if self.progressive_rect > n3 {
                    self.progressive_rect = n3;
                }
            }
        } else if self.progressive_rect > 0 {
            self.progressive_rect = if self.progressive_rect as f32 - f2 < 0.0 {
                0
            } else {
                (self.progressive_rect as f32 - f2) as i32
            };
        }
        if self.progressive_rect > 0 {
            let f3 = self.progressive_rect as f32 / n3 as f32 * 100.0;
            let top = (y as f32 + (h as f32 - h as f32 * f3 / 100.0)) as i32;
            gui_rect_i(l, x, top, x + w, y + h, self.highlight);
        }
        let d = if dark { 1.0 } else { 0.0 };
        let arrow = cx.ctx.texture(&icon("right.png"));
        l.set_color(d, d, d, 1.466_666_7 * 0.238_636_36);
        render_icon(l, arrow, 2.2 * 1.136_363_6, (x + 6) as f32, y as f32 + 6.0);
        cx.ctx.fonts.play_bold_18.draw(
            l,
            "CHEATBREAKER SETTINGS",
            x as f32 + 14.0,
            y as f32 + 3.0,
            pick(dark, DARK_DULL_TEXT_2, LIGHT_DULL_TEXT_2),
        );
    }

    fn mouse_click(&mut self, _cx: &mut ElemCtx, _mouse_x: i32, _mouse_y: i32, _button: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_maps_the_track_onto_the_range() {
        // Scale 0.5: the track starts at (x + 180) * 0.5 GUI pixels and
        // 130 units cover the range.
        let x = 100;
        let start = 140; // (100 + 180) * 0.5
        assert_eq!(drag_value(0.5, 1.5, start, x, 0.5, false), 0.5);
        assert_eq!(drag_value(0.5, 1.5, start + 65, x, 0.5, false), 1.5);
        // 13 pixels: 26 units of 130, a fifth of the range.
        assert_eq!(drag_value(0.5, 1.5, start + 13, x, 0.5, false), 0.7);
        // Hundredths: 1 pixel is 2/130 of the range.
        assert_eq!(drag_value(0.5, 1.5, start + 1, x, 0.5, false), 0.52);
        assert_eq!(drag_value(0.0, 100.0, start + 1, x, 0.5, false), 1.54);
        // Whole numbers for integers or with Shift.
        assert_eq!(drag_value(0.0, 100.0, start + 1, x, 0.5, true), 2.0);
        assert_eq!(drag_value(1.0, 10.0, start + 30, x, 0.5, true), 5.0);
        // Kept in range.
        assert_eq!(drag_value(0.5, 1.5, start - 20, x, 0.5, false), 0.5);
        assert_eq!(drag_value(0.5, 1.5, start + 400, x, 0.5, false), 1.5);
    }

    #[test]
    fn values_keep_the_setting_type() {
        assert_eq!(
            typed_value(Some(SettingType::Integer), 7.0),
            Some(Value::Int(7))
        );
        assert_eq!(
            typed_value(Some(SettingType::Float), 0.7),
            Some(Value::Float(0.7))
        );
        // Through `Float.toString`: 0.7f is 0.7, not 0.699999988.
        assert_eq!(
            typed_value(Some(SettingType::Double), 0.7),
            Some(Value::Double(0.7))
        );
        assert_eq!(typed_value(Some(SettingType::Boolean), 1.0), None);
    }

    #[test]
    fn the_knob_eases_towards_the_value() {
        // ((1.5 - 0.5) / 20 + 1 * 8) / 61 per frame at 60 fps.
        let step = ((1.5f32 - 0.5) / 20.0 + 1.0 * 8.0) / 61.0;
        assert_eq!(ease(0.5, 1.5, 0.5, 1.5, 60), 0.5 + step);
        assert_eq!(ease(1.5, 0.5, 0.5, 1.5, 60), 1.5 - step);
        // A step that would pass the value lands on it.
        let f3 = 1.5f32 - 1.49;
        let f6 = ((1.5f32 - 0.5) / 20.0 + f3 * 8.0) / 61.0;
        assert_eq!(ease(1.49, 1.5, 0.5, 1.5, 60), 1.49 + f6);
        assert_eq!(ease(1.4995, 1.5, 0.5, 1.5, 60), 1.5);
        assert_eq!(ease(1.5, 1.5, 0.5, 1.5, 60), 1.5);
        // A tiny step is raised to the floor.
        let floor = 2.133_333_4f32 * 4.687_499_7E-5;
        assert_eq!(ease(0.0, 1.0, 0.0, 0.0, 100_000_000), floor);
    }

    #[test]
    fn potions_sit_fifteen_to_a_row() {
        assert_eq!(cell(100, 40, 0), (112, 54));
        assert_eq!(cell(100, 40, 14), (392, 54));
        assert_eq!(cell(100, 40, 15), (112, 74));
        assert_eq!(cell(100, 40, 18), (172, 74));
    }

    #[test]
    fn bindings_name_keys_and_buttons() {
        let mut s = Setting::keybind("Toggle Mod Keybind");
        assert_eq!(binding_label(&s), "NONE");
        s.value = Value::Int(42);
        assert_eq!(binding_label(&s), "LSHIFT");
        s.has_mouse_bind = true;
        s.value = Value::Int(2);
        assert_eq!(binding_label(&s), "Button 3");
        let k = Keybind::new(&s, (crate::cb::Owner::Global, 0), 0.5);
        assert_eq!(k.button.option, "Button 3");
        assert_eq!(k.b.height, 15);
    }

    #[test]
    fn only_other_buttons_than_the_left_bind() {
        let s = Setting::keybind("Toggle Mod Keybind");
        let mut k = Keybind::new(&s, (crate::cb::Owner::Global, 0), 0.5);
        k.mouse_event(0);
        assert_eq!(k.mouse, None);
        k.mouse_event(1);
        assert_eq!(k.mouse, Some(1));
    }
}
