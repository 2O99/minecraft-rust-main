//! `ToggleElement`, `ChoiceElement` and `LabelElement`.

use super::{Target, gui_rect_i, icon, java_equals_ignore_case};
use crate::cb::setting::Value;
use crate::gui::hud_editor::element::theme::*;
use crate::gui::hud_editor::element::{Bounds, ElemCtx, Element};
use crate::gui::render_util::render_icon;
use mc_render::DrawList;

/// The arrows either side of a toggle's or choice's value: whether the
/// mouse is over the right one (`isXHovering`) and the left one
/// (`isYHovering`).
fn arrow_zones(b: &Bounds, mouse_x: i32, mouse_y: i32) -> (bool, bool) {
    let Bounds {
        x,
        y,
        width: w,
        scale: s,
        y_offset: yo,
        ..
    } = *b;
    let (mx, my) = (mouse_x as f32, mouse_y as f32);
    let row = my > (y + yo) as f32 * s && my < (y as f32 + 10.0 + yo as f32) * s;
    let right = mx > ((x + w) as f32 - 48.0) * s && mx < ((x + w) as f32 - 10.0) * s && row;
    let left = mx > ((x + w) as f32 - 92.0) * s && mx < ((x + w) as f32 - 48.0) * s && row;
    (right, left)
}

/// The slide of a changed value: `animationSpeed` grows towards 50 and
/// the slide ends there.
fn advance(cx: &ElemCtx, index: &mut i32, speed: &mut f32) {
    if *speed >= 50.0 {
        *index = 0;
        *speed = 0.0;
    } else {
        let f2 = cx.fps_transition_speed(50.0 + *speed * 15.0);
        *speed = (*speed + f2).min(50.0);
    }
}

/// The two rectangles that hide the sliding values outside the arrows.
fn masks(l: &mut DrawList, b: &Bounds, dark: bool) {
    let (x, y, w) = (b.x, b.y, b.width);
    let c = pick(dark, DARK_BACKGROUND_4, LIGHT_BACKGROUND);
    gui_rect_i(l, x + w - 130, y + 2, x + w - 72, y + 12, c);
    gui_rect_i(l, x + w - 22, y + 2, x + w + 4, y + 12, c);
}

/// `ToggleElement`: ON / OFF between two arrows.
pub struct Toggle {
    pub b: Bounds,
    pub target: Target,
    /// `optionValueIndex`: 0 still, 1 sliding in from the left, 2 from the
    /// right.
    pub option_value_index: i32,
    pub animation_speed: f32,
    /// `optionValue`: the value sliding out.
    pub option_value: String,
}

impl Toggle {
    pub fn new(target: Target, scale: f32) -> Self {
        let mut b = Bounds::new(scale);
        b.height = 12;
        Toggle {
            b,
            target,
            option_value_index: 0,
            animation_speed: 0.0,
            option_value: String::new(),
        }
    }
}

impl Element for Toggle {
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
        let (x_hover, y_hover) = arrow_zones(&self.b, mouse_x, mouse_y);
        let Bounds { x, y, width: w, .. } = self.b;
        let dark = cx.dark();
        let fonts = cx.ctx.fonts;
        let font = &fonts.ubuntu_medium_16;
        let s = &cx.ctx.cb.settings(self.target.0).0[self.target.1];
        let on = if s.bool() { "ON" } else { "OFF" };
        let text2 = pick(dark, DARK_TEXT_2, LIGHT_TEXT_2);
        font.draw(
            l,
            &s.name.to_uppercase(),
            (x + 10) as f32,
            (y + 2) as f32,
            if y_hover || x_hover {
                pick(dark, DARK_TEXT_3, LIGHT_TEXT_3)
            } else {
                text2
            },
        );
        if self.option_value_index == 0 {
            font.draw_centered(l, on, (x + w - 48) as f32, (y + 2) as f32, text2);
        } else {
            let one = self.option_value_index == 1;
            let slide = if one {
                -self.animation_speed
            } else {
                self.animation_speed
            };
            font.draw_centered(
                l,
                &self.option_value,
                (x + w) as f32 - 48.0 - slide,
                (y + 2) as f32,
                text2,
            );
            let at = if one {
                (x + w - 98) as f32 + self.animation_speed
            } else {
                (x + w + 2) as f32 - self.animation_speed
            };
            font.draw_centered(l, on, at, (y + 2) as f32, text2);
            advance(cx, &mut self.option_value_index, &mut self.animation_speed);
            masks(l, &self.b, dark);
        }
        let d = if dark { 1.0 } else { 0.0 };
        let (left, right) = (
            cx.ctx.texture(&icon("left.png")),
            cx.ctx.texture(&icon("right.png")),
        );
        l.set_color(d, d, d, if y_hover { 0.8 } else { 0.45 });
        render_icon(l, left, 4.0, (x + w) as f32 - 82.0, y as f32 + 3.0);
        l.set_color(d, d, d, if x_hover { 0.8 } else { 0.45 });
        render_icon(l, right, 4.0, (x + w) as f32 - 22.0, y as f32 + 3.0);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, _button: i32) {
        let (right, left) = arrow_zones(&self.b, mouse_x, mouse_y);
        if (left || right) && self.option_value_index == 0 {
            self.option_value_index = if left { 1 } else { 2 };
            self.animation_speed = 0.0;
            let on = cx.ctx.cb.settings(self.target.0).0[self.target.1].bool();
            self.option_value = if on { "ON" } else { "OFF" }.to_string();
            cx.ctx.play("gui.button.press");
            cx.ctx
                .cb
                .set_value(self.target.0, self.target.1, Value::Bool(!on));
            // Turning "Enable Team View" off also disables the Teammates
            // mod, which is not ported.
        }
    }
}

/// `ChoiceElement`: one of a setting's accepted strings between two
/// arrows. A setting whose name ends in "color" shows the value as a
/// colour code, drawn in its own colour.
pub struct Choice {
    pub b: Bounds,
    pub target: Target,
    pub option_value_index: i32,
    pub animation_speed: f32,
    pub option_value: String,
}

impl Choice {
    pub fn new(target: Target, scale: f32) -> Self {
        let mut b = Bounds::new(scale);
        b.height = 12;
        Choice {
            b,
            target,
            option_value_index: 0,
            animation_speed: 0.0,
            option_value: String::new(),
        }
    }

    /// What a click on the arrows does to the value: the next accepted
    /// string to the right, the previous one to the left, wrapping. The
    /// first accepted string equal (ignoring case) to the value counts;
    /// none leaves it alone.
    pub fn step(
        &mut self,
        accepted: &[String],
        value: &str,
        right: bool,
        left: bool,
    ) -> Option<String> {
        for i in 0..accepted.len() {
            if !java_equals_ignore_case(&accepted[i].to_lowercase(), value) {
                continue;
            }
            self.option_value = value.to_string();
            if right {
                self.option_value_index = 2;
                return Some(if i + 1 >= accepted.len() {
                    accepted[0].clone()
                } else {
                    accepted[i + 1].clone()
                });
            }
            if !left {
                continue;
            }
            self.option_value_index = 1;
            return Some(if i == 0 {
                accepted[accepted.len() - 1].clone()
            } else {
                accepted[i - 1].clone()
            });
        }
        None
    }
}

impl Element for Choice {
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
        let (x_hover, y_hover) = arrow_zones(&self.b, mouse_x, mouse_y);
        let Bounds { x, y, width: w, .. } = self.b;
        let dark = cx.dark();
        let fonts = cx.ctx.fonts;
        let font = &fonts.ubuntu_medium_16;
        let s = &cx.ctx.cb.settings(self.target.0).0[self.target.1];
        let value = s.str().to_string();
        let text2 = pick(dark, DARK_TEXT_2, LIGHT_TEXT_2);
        font.draw(
            l,
            &s.name.to_uppercase(),
            (x + 10) as f32,
            (y + 2) as f32,
            if y_hover || x_hover {
                pick(dark, DARK_TEXT_3, LIGHT_TEXT_3)
            } else {
                text2
            },
        );
        let ends_with_color = s.name.to_lowercase().ends_with("color");
        let black = 0xFF00_0000;
        let coded = format!("\u{a7}{value}{value}");
        if !ends_with_color {
            if self.option_value_index == 0 {
                font.draw_centered(l, &value, (x + w - 48) as f32, (y + 2) as f32, text2);
            } else {
                let one = self.option_value_index == 1;
                let slide = if one {
                    -self.animation_speed
                } else {
                    self.animation_speed
                };
                font.draw_centered(
                    l,
                    &self.option_value,
                    (x + w - 48) as f32 - slide,
                    (y + 2) as f32,
                    text2,
                );
                let at = if one {
                    (x + w - 98) as f32 + self.animation_speed
                } else {
                    (x + w + 2) as f32 - self.animation_speed
                };
                font.draw_centered(l, &value, at, (y + 2) as f32, text2);
                advance(cx, &mut self.option_value_index, &mut self.animation_speed);
                masks(l, &self.b, dark);
            }
        } else if self.option_value_index == 0 {
            let f3 = font.string_width(&value) as f32;
            font.draw(
                l,
                &value,
                (x + w) as f32 - 44.738_373 * 1.061_728_4 - f3 / 2.0,
                y as f32 + 1.74 * 1.436_781_6,
                black,
            );
            font.draw(
                l,
                &coded,
                (x + w - 48) as f32 - f3 / 2.0,
                (y + 2) as f32,
                black,
            );
        } else {
            let one = self.option_value_index == 1;
            let slide = if one {
                -self.animation_speed
            } else {
                self.animation_speed
            };
            font.draw_centered(
                l,
                &self.option_value,
                (x + w - 48) as f32 - slide,
                (y + 2) as f32,
                text2,
            );
            let f4 = font.string_width(&value) as f32;
            if one {
                font.draw(
                    l,
                    &value,
                    (x + w) as f32 - 110.217_39 * 0.884_615_36 - f4 / 2.0 + self.animation_speed,
                    y as f32 + 0.809_523_8 * 3.088_235_1,
                    black,
                );
                font.draw(
                    l,
                    &coded,
                    (x + w - 98) as f32 - f4 / 2.0 + self.animation_speed,
                    (y + 2) as f32,
                    black,
                );
            } else {
                font.draw(
                    l,
                    &value,
                    (x + w) as f32 - 2.629_629_6 * 0.570_422_5 - f4 / 2.0 - self.animation_speed,
                    y as f32 + 0.040_983_606 * 61.0,
                    black,
                );
                font.draw(
                    l,
                    &coded,
                    (x + w - 2) as f32 - f4 / 2.0 - self.animation_speed,
                    (y + 2) as f32,
                    black,
                );
            }
            advance(cx, &mut self.option_value_index, &mut self.animation_speed);
            masks(l, &self.b, dark);
        }
        let d = if dark { 1.0 } else { 0.0 };
        let (left, right) = (
            cx.ctx.texture(&icon("left.png")),
            cx.ctx.texture(&icon("right.png")),
        );
        l.set_color(
            d,
            d,
            d,
            if y_hover {
                0.685_714_3 * 1.166_666_6
            } else {
                0.541_666_7 * 0.830_769_2
            },
        );
        render_icon(l, left, 4.0, (x + w - 82) as f32, (y + 3) as f32);
        l.set_color(
            d,
            d,
            d,
            if x_hover {
                0.825_806_44 * 0.968_75
            } else {
                3.379_310_4 * 0.133_163_26
            },
        );
        render_icon(l, right, 4.0, (x + w - 22) as f32, (y + 3) as f32);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, _button: i32) {
        let (right, left) = arrow_zones(&self.b, mouse_x, mouse_y);
        if (left || right) && self.option_value_index == 0 {
            cx.ctx.play("gui.button.press");
            let s = &cx.ctx.cb.settings(self.target.0).0[self.target.1];
            let (accepted, value) = (s.accepted.clone(), s.str().to_string());
            if let Some(next) = self.step(&accepted, &value, right, left) {
                cx.ctx
                    .cb
                    .set_value(self.target.0, self.target.1, Value::Str(next));
            }
        }
    }
}

/// `LabelElement`: a heading over the settings that follow it.
pub struct Label {
    pub b: Bounds,
    pub target: Target,
}

impl Label {
    pub fn new(target: Target, scale: f32) -> Self {
        let mut b = Bounds::new(scale);
        b.height = 12;
        Label { b, target }
    }
}

impl Element for Label {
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
        _mouse_x: i32,
        _mouse_y: i32,
        _partial: f32,
    ) {
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        let dark = cx.dark();
        let text = cx.ctx.cb.settings(self.target.0).0[self.target.1]
            .str()
            .to_uppercase();
        cx.ctx.fonts.ubuntu_medium_16.draw(
            l,
            &text,
            (x + 2) as f32,
            (y + 2) as f32,
            pick(dark, DARK_TEXT, LIGHT_TEXT),
        );
        gui_rect_i(
            l,
            x + 2,
            y + h - 1,
            x + w / 2 - 20,
            y + h,
            pick(dark, DARK_DULL_TEXT_3, LIGHT_DULL_TEXT_3),
        );
    }

    fn mouse_click(&mut self, _cx: &mut ElemCtx, _mouse_x: i32, _mouse_y: i32, _button: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::Owner;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn choices_wrap_both_ways() {
        let accepted = strings(&["vertical", "horizontal"]);
        let mut c = Choice::new((Owner::Global, 0), 1.0);
        assert_eq!(
            c.step(&accepted, "horizontal", true, false).as_deref(),
            Some("vertical")
        );
        assert_eq!(c.option_value_index, 2);
        assert_eq!(c.option_value, "horizontal");
        assert_eq!(
            c.step(&accepted, "vertical", false, true).as_deref(),
            Some("horizontal")
        );
        assert_eq!(c.option_value_index, 1);
        let three = strings(&["value", "percent", "none"]);
        assert_eq!(
            c.step(&three, "percent", true, false).as_deref(),
            Some("none")
        );
        assert_eq!(
            c.step(&three, "percent", false, true).as_deref(),
            Some("value")
        );
        // Java lower-cases the accepted string, then ignores case anyway.
        assert_eq!(
            c.step(&strings(&["ON", "If Damaged"]), "on", true, false)
                .as_deref(),
            Some("If Damaged")
        );
        // An unknown value stays.
        assert_eq!(c.step(&three, "other", true, false), None);
    }

    #[test]
    fn arrows_are_the_java_zones() {
        let mut b = Bounds::new(0.5);
        b.set_dimensions(100, 40, 200, 12);
        // The right arrow: x in (252, 290) units, y in (40, 50).
        assert_eq!(arrow_zones(&b, 135, 22), (true, false));
        // The left arrow: x in (208, 252).
        assert_eq!(arrow_zones(&b, 115, 22), (false, true));
        // 252 units is the edge of both.
        assert_eq!(arrow_zones(&b, 126, 22), (false, false));
        assert_eq!(arrow_zones(&b, 135, 26), (false, false));
        b.y_offset = -20;
        assert_eq!(arrow_zones(&b, 135, 12), (true, false));
    }
}
