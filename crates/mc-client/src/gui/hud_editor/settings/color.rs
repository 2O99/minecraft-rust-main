//! `ColorPickerElement` and the `ColorPickerColorElement` swatches it
//! draws.
//!
//! Closed, the picker is a row with the colour's swatch, its hex value and
//! a "(+)" to make it a favourite. Clicking the row opens the saturation
//! and brightness square, the hue and opacity bars, the CHROMA (rainbow)
//! and SPEED boxes and three columns of swatches: the 16 chat colours, the
//! recent colours and the favourites.

use super::{Target, draw_circle, gui_rect, gui_rect_i, java_round_float, rect_with_outline};
use crate::cb::setting::{Value, hsb_to_argb, rgb_to_hsb};
use crate::gui::fade::jc;
use crate::gui::hud_editor::element::theme::*;
use crate::gui::hud_editor::element::{Bounds, ElemCtx, Element};
use mc_render::DrawList;

/// `GlobalSettings.recentColors` and `favouriteColors` hold 16 at most.
const MAX_SWATCHES: usize = 16;

/// The chat colour codes, in the order of the vanilla swatches.
const CODES: &str = "0123456789abcdefklmnor";

/// `ColorPickerColorElement.handleDrawElement`: a box outlined in the
/// theme's text colour, filled with the colour made opaque.
fn draw_swatch(l: &mut DrawList, b: &Bounds, color: i32, dark: bool) {
    let Bounds {
        x,
        y,
        width: w,
        height: h,
        ..
    } = *b;
    rect_with_outline(
        l,
        x as f32,
        y as f32,
        (x + w) as f32,
        (y + h) as f32,
        1.0,
        pick(dark, DARK_TEXT_4, LIGHT_TEXT_4),
        0,
    );
    gui_rect_i(
        l,
        x + 1,
        y + 1,
        x + w - 1,
        y + h - 1,
        color as u32 | 0xFF00_0000,
    );
}

/// `new Color(r, g, b, alpha).getRGB()` for the red, green and blue of
/// `rgb`.
fn with_alpha(rgb: i32, alpha: i32) -> i32 {
    ((alpha & 0xFF) << 24) | (rgb & 0xFF_FFFF)
}

/// Where the picker's cursor goes for a colour: saturation across the
/// square, brightness up it (`(int) (s * width)`,
/// `(int) (height - b * height)`), and the colour's hue.
pub fn picker_for(color: i32, x_diff: f32, y_diff: f32) -> (f32, [i32; 2]) {
    let [h, s, b] = rgb_to_hsb(color >> 16 & 0xFF, color >> 8 & 0xFF, color & 0xFF);
    (h, [(s * x_diff) as i32, (y_diff - b * y_diff) as i32])
}

/// Row `n3` of the opacity bar: the colour with an alpha falling from 255
/// at the top.
pub fn opacity_color(value: i32, n3: i32, y_diff: f32) -> i32 {
    with_alpha(value, java_round_float(255.0 - n3 as f32 / y_diff * 255.0))
}

/// What dragging the hue bar sets: the value's saturation and brightness
/// at `hue`, keeping its alpha.
pub fn hue_color(value: i32, hue: f32) -> i32 {
    let [_, s, b] = rgb_to_hsb(value >> 16 & 0xFF, value >> 8 & 0xFF, value & 0xFF);
    with_alpha(hsb_to_argb(hue, s, b), value >> 24 & 0xFF)
}

/// The `n`th swatch of the recent or favourite colours: 8 to a column,
/// columns 12 units apart.
pub fn swatch_at(n: i32, n2: i32, index: usize) -> (i32, i32) {
    let (column, row) = ((index / 8) as i32, (index % 8) as i32);
    (n + column * 12, n2 + row * 12)
}

/// The `n`th chat colour swatch: the first column on the right.
pub fn chat_swatch_at(n: i32, n2: i32, index: usize) -> (i32, i32) {
    let (column, row) = ((index / 8) as i32, (index % 8) as i32);
    let n9 = 8 * 2 / 8 * 12;
    (n + n9 - column * 12 - 12, n2 + row * n9 - row * 12)
}

/// Add a colour to the recent or favourite colours, dropping the oldest
/// past 16.
fn push_capped(list: &mut Vec<i32>, color: i32) {
    if list.len() >= MAX_SWATCHES {
        list.remove(0);
    }
    list.push(color);
}

/// The square, the bars and the boxes, from `x + 56`, `y + 25`.
#[derive(Debug, Clone, Copy, Default)]
struct Picker {
    x: f32,
    y: f32,
    x_diff: f32,
    y_diff: f32,
}

/// `ColorPickerElement`.
pub struct ColorPicker {
    pub b: Bounds,
    pub target: Target,
    pub expanded: bool,
    /// Dragging in the square, the hue bar and the opacity bar.
    pub picking: bool,
    pub hue_dragging: bool,
    pub opacity_dragging: bool,
    pub hue: f32,
    /// The opacity bar's marker, 0 at the top.
    pub opacity: f32,
    picker: Picker,
    /// Where the recent and favourite colours were drawn last.
    recent_at: (i32, i32),
    favourite_at: (i32, i32),
    /// The chat colour swatches as drawn last (`colors`): clicks test
    /// these.
    chat: Vec<Bounds>,
}

impl ColorPicker {
    pub fn new(target: Target, scale: f32) -> Self {
        ColorPicker {
            b: Bounds::new(scale),
            target,
            expanded: false,
            picking: false,
            hue_dragging: false,
            opacity_dragging: false,
            hue: 1.0,
            opacity: 1.0,
            picker: Picker::default(),
            recent_at: (0, 0),
            favourite_at: (0, 0),
            chat: vec![Bounds::new(scale); 16],
        }
    }

    fn value(&self, cx: &ElemCtx) -> i32 {
        cx.ctx.cb.settings(self.target.0).0[self.target.1].int()
    }

    fn set(&self, cx: &mut ElemCtx, color: i32) {
        cx.ctx
            .cb
            .set_value(self.target.0, self.target.1, Value::Int(color));
    }

    fn set_picker(&self, cx: &mut ElemCtx, at: [i32; 2]) {
        cx.ctx.cb.settings_mut(self.target.0).0[self.target.1].picker = Some(at);
    }

    /// `addRecentColor`, when a drag ends.
    fn add_recent_color(&self, cx: &mut ElemCtx) {
        let v = self.value(cx);
        push_capped(&mut cx.ctx.cb.recent_colors, v);
        cx.ctx.play("gui.button.press");
    }

    /// The mouse over the "(+)" / "(-)" at the row's right.
    fn over_favourite(&self, mouse_x: i32, mouse_y: i32) -> bool {
        let Bounds {
            x,
            y,
            width: w,
            scale: s,
            y_offset: yo,
            ..
        } = self.b;
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        mx > (x + w - 40) as f32 * s
            && mx < (x + w - 12) as f32 * s
            && my > (y + yo) as f32 * s
            && my < (y + 18 + yo) as f32 * s
    }

    /// The square: the pixels in the current hue with the value's alpha,
    /// a drag setting the colour under the mouse (or the nearest edge
    /// pixel when the mouse has left the square), and the cursor.
    fn draw_square(&mut self, l: &mut DrawList, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32) {
        let Picker {
            x: px,
            y: py,
            x_diff: pxd,
            y_diff: pyd,
        } = self.picker;
        let (sc, yo) = (self.b.scale, self.b.y_offset as f32);
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        let mut cursor: Option<[i32; 2]> = None;
        let mut n3 = 0;
        while (n3 as f32) < pxd {
            let mut n4 = 0;
            while (n4 as f32) < pyd {
                let f2 = n3 as f32 / pxd;
                let f3 = 1.0 - n4 as f32 / pyd;
                let rgb = hsb_to_argb(self.hue, f2, f3);
                let color = with_alpha(rgb, self.value(cx) >> 24 & 0xFF);
                let (fx, fy) = (n3 as f32, n4 as f32);
                let bl3 = mx >= (px + fx) * sc && mx <= (px + fx + 1.0) * sc;
                let bl4 = my <= (py + fy + 1.0 + yo) * sc && my > (py + fy + yo) * sc;
                let bl5 = bl3 && bl4;
                let bl6 = n3 == 0 && mx < px * sc && bl4;
                let bl7 = n4 == 0 && my < (py + yo) * sc && bl3;
                let bl8 = fx == pxd - 1.0 && mx > (px + pxd) * sc && bl4;
                let bl2 = fy == pyd - 1.0 && my > (py + pyd + yo) * sc && bl3;
                if self.picking && (bl5 || bl6 || bl7 || bl8 || bl2) {
                    self.set(cx, color);
                    self.set_picker(cx, [n3, n4]);
                }
                let s = &cx.ctx.cb.settings(self.target.0).0[self.target.1];
                if let Some(at) = s.picker {
                    cursor = Some(at);
                } else if color == s.int() {
                    cursor = Some([n3, n4]);
                }
                // Each pixel is drawn opaque in its colour.
                gui_rect(
                    l,
                    px + fx,
                    py + fy,
                    px + fx + 1.0,
                    py + fy + 1.0,
                    rgb as u32,
                );
                n4 += 1;
            }
            n3 += 1;
        }
        if let Some([a, b]) = cursor {
            l.set_color(0.0, 0.0, 0.0, 3.0 * 0.25);
            draw_circle(
                l,
                (px + a as f32 + 1.220_588_2 * 0.913_494) as f64,
                (py + b as f32 + 0.097_222_224 * 11.468_572) as f64,
                4.0,
            );
            l.set_color(1.0, 1.0, 1.0, 1.0);
            draw_circle(
                l,
                (px + a as f32 + 0.241_935_48 * 4.608_667) as f64,
                (py + b as f32 + 0.231_578_95 * 4.814_772_6) as f64,
                2.7,
            );
        }
    }

    /// `drawHueSlider`: the hues top to bottom; a drag sets the value's
    /// colour at the marker's old hue, then moves the marker.
    fn draw_hue_slider(&mut self, l: &mut DrawList, cx: &mut ElemCtx, mouse_y: i32, text5: u32) {
        let Picker {
            x: px,
            y: py,
            x_diff: pxd,
            y_diff: pyd,
        } = self.picker;
        let (sc, yo) = (self.b.scale, self.b.y_offset as f32);
        let base = px + pxd;
        gui_rect(l, base + 4.0, py - 1.0, base + 14.0, py + 1.0 + pyd, text5);
        let my = mouse_y as f32;
        let mut n3 = 0;
        while (n3 as f32) < pyd {
            let fy = n3 as f32;
            if self.hue_dragging && my >= (yo + py + fy) * sc && my <= (yo + py + fy + 1.0) * sc {
                let color = hue_color(self.value(cx), self.hue);
                self.set(cx, color);
                self.hue = fy / pyd;
            }
            let c = hsb_to_argb(fy / pyd, 1.0, 1.0);
            gui_rect(l, base + 5.0, py + fy, base + 13.0, py + fy + 1.0, c as u32);
            n3 += 1;
        }
        let f = -1.0 + pyd * self.hue;
        gui_rect(
            l,
            base + 4.0,
            py + f,
            base + 14.0,
            py + f + 3.0,
            jc(-822083584),
        );
        gui_rect(
            l,
            base + 4.0,
            py + f + 1.0,
            base + 14.0,
            py + f + 2.0,
            jc(-805306369),
        );
    }

    /// `drawOpacitySlider`: the colour fading out top to bottom over a
    /// checkerboard.
    fn draw_opacity_slider(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_y: i32,
        text5: u32,
    ) {
        let Picker {
            x: px,
            y: py,
            x_diff: pxd,
            y_diff: pyd,
        } = self.picker;
        let (sc, yo) = (self.b.scale, self.b.y_offset as f32);
        let base = px + pxd;
        gui_rect(l, base + 18.0, py - 1.0, base + 28.0, py + 1.0 + pyd, text5);
        // `drawOpacityCheckerboard`.
        let mut bl = true;
        let mut n = 2;
        while (n as f32) < pyd - 4.0 {
            if !bl {
                let f = n as f32;
                gui_rect(
                    l,
                    base + 19.0,
                    py + f,
                    base + 23.0,
                    py + f + 4.0,
                    0xFFFF_FFFF,
                );
                gui_rect(
                    l,
                    base + 23.0,
                    py + f + 4.0,
                    base + 27.0,
                    py + f + 8.0,
                    0xFFFF_FFFF,
                );
                gui_rect(
                    l,
                    base + 23.0,
                    py + f,
                    base + 27.0,
                    py + f + 4.0,
                    0xFF90_9090,
                );
                gui_rect(
                    l,
                    base + 19.0,
                    py + f + 4.0,
                    base + 23.0,
                    py + f + 8.0,
                    jc(-7303024),
                );
            }
            bl = !bl;
            n += 4;
        }
        let my = mouse_y as f32;
        let mut n3 = 0;
        while (n3 as f32) < pyd {
            let fy = n3 as f32;
            let n5 = opacity_color(self.value(cx), n3, pyd);
            if self.opacity_dragging && my >= (yo + py + fy) * sc && my <= (yo + py + fy + 1.0) * sc
            {
                self.opacity = fy / pyd;
                self.set(cx, n5);
            }
            gui_rect(
                l,
                base + 19.0,
                py + fy,
                base + 27.0,
                py + fy + 1.0,
                n5 as u32,
            );
            n3 += 1;
        }
        let f = -1.0 + pyd * self.opacity;
        gui_rect(
            l,
            base + 18.0,
            py + f,
            base + 28.0,
            py + f + 3.0,
            jc(-822083584),
        );
        gui_rect(
            l,
            base + 18.0,
            py + f + 1.0,
            base + 28.0,
            py + f + 2.0,
            jc(-805306369),
        );
    }

    /// `drawInstantColorSelectionBoxes` for the recent or favourite
    /// colours.
    fn draw_swatches(&self, l: &mut DrawList, colors: &[i32], at: (i32, i32), dark: bool) {
        for (i, &c) in colors.iter().enumerate() {
            let (x, y) = swatch_at(at.0, at.1, i);
            let mut b = Bounds::new(self.b.scale);
            b.y_offset = self.b.y_offset;
            b.set_dimensions(x, y, 10, 10);
            draw_swatch(l, &b, c, dark);
        }
    }

    /// `drawInstantColorSelectionBoxes` for the chat colours: the code a
    /// swatch stands for shows beside it under the mouse.
    fn draw_chat_swatches(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        at: (i32, i32),
        mouse_x: i32,
        mouse_y: i32,
        dark: bool,
    ) {
        let codes = mc_render::cbfont::color_codes();
        let fonts = cx.ctx.fonts;
        for i in 0..16 {
            let (x, y) = chat_swatch_at(at.0, at.1, i);
            let b = &mut self.chat[i];
            b.scale = self.b.scale;
            b.y_offset = self.b.y_offset;
            b.set_dimensions(x, y, 10, 10);
            if cx.in_editor && b.contains(mouse_x, mouse_y) {
                gui_rect_i(l, x + 12, y - 1, x + 26, y + 11, jc(-1087492562));
                fonts.ubuntu_medium_16.draw_with_shadow(
                    l,
                    &format!("&{}", &CODES[i..i + 1]),
                    (x + 14) as f32,
                    y as f32,
                    0xFFFF_FFFF,
                );
            }
            draw_swatch(l, b, codes[i] as i32, dark);
        }
    }

    /// `lIIIIlIIllIIlIIlIIIlIIllI` for the recent or favourite colours: a
    /// click on a swatch takes its colour, alpha included.
    fn pick_swatch(
        &mut self,
        cx: &mut ElemCtx,
        colors: &[i32],
        at: (i32, i32),
        mouse_x: i32,
        mouse_y: i32,
    ) {
        for (i, &c) in colors.iter().enumerate() {
            let (x, y) = swatch_at(at.0, at.1, i);
            let mut b = Bounds::new(self.b.scale);
            b.y_offset = self.b.y_offset;
            b.set_dimensions(x, y, 10, 10);
            if cx.in_editor && b.contains(mouse_x, mouse_y) {
                self.set(cx, c);
                cx.ctx.play("gui.button.press");
                let (hue, at) = picker_for(c, self.picker.x_diff, self.picker.y_diff);
                self.hue = hue;
                self.set_picker(cx, at);
            }
        }
    }

    /// The same for the chat colours, where they were drawn: the value
    /// keeps its alpha.
    fn pick_chat_swatch(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32) {
        let codes = mc_render::cbfont::color_codes();
        for (i, &code) in codes.iter().enumerate().take(16) {
            if !(cx.in_editor && self.chat[i].contains(mouse_x, mouse_y)) {
                continue;
            }
            let c = code as i32;
            let v = self.value(cx);
            self.set(cx, with_alpha(c, v >> 24 & 0xFF));
            cx.ctx.play("gui.button.press");
            let (hue, at) = picker_for(c, self.picker.x_diff, self.picker.y_diff);
            self.hue = hue;
            self.set_picker(cx, at);
        }
    }
}

impl Element for ColorPicker {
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
        self.b.height = if self.expanded { 130 } else { 18 };
        let Bounds {
            x,
            y,
            width: w,
            scale: sc,
            y_offset: yo,
            ..
        } = self.b;
        let (px, py) = ((x + 56) as f32, (y + 25) as f32);
        let (px2, py2) = ((x + 176) as f32, (y + 119) as f32);
        self.picker = Picker {
            x: px,
            y: py,
            x_diff: px2 - px,
            y_diff: py2 - py,
        };
        let dark = cx.dark();
        let fonts = cx.ctx.fonts;
        let (owner, i) = self.target;
        let s = cx.ctx.cb.settings(owner).0[i].clone();
        fonts.ubuntu_medium_16.draw(
            l,
            &s.name.to_uppercase(),
            (x + 10) as f32,
            (y + 4) as f32,
            pick(dark, DARK_TEXT_2, LIGHT_TEXT_2),
        );
        let mut swatch = Bounds::new(sc);
        swatch.set_dimensions(x + 160, y + 3, 14, 14);
        swatch.y_offset = yo;
        draw_swatch(l, &swatch, s.color_value(), dark);
        gui_rect_i(
            l,
            x + 186,
            y + 16,
            x + w - 16,
            y + 17,
            pick(dark, DARK_TEXT_6, LIGHT_TEXT_6),
        );
        let text4 = pick(dark, DARK_TEXT_4, LIGHT_TEXT_4);
        let text5 = pick(dark, DARK_TEXT_5, LIGHT_TEXT_5);
        let bold = &fonts.play_bold_18;
        bold.draw(l, "#", (x + 188) as f32, (y + 4) as f32, text4);
        // `Integer.toHexString`.
        let hex = format!("{:x}", s.color_value() as u32);
        bold.draw(l, &hex, (x + 194) as f32, (y + 4) as f32, text4);
        let hovering = self.over_favourite(mouse_x, mouse_y);
        let favourite = cx.ctx.cb.favourite_colors.contains(&s.int());
        let label = match (favourite, hovering) {
            (false, true) => "(Favorite)",
            (false, false) => "(+)",
            (true, true) => "(Un-favorite)",
            (true, false) => "(-)",
        };
        bold.draw(
            l,
            label,
            (x + w - 16 - bold.string_width(label)) as f32,
            (y + 4) as f32,
            if hovering { text5 } else { text4 },
        );
        if !self.expanded {
            return;
        }
        let released = !cx.ctx.mouse_down[0];
        if self.picking && released {
            self.picking = false;
            self.add_recent_color(cx);
        }
        if self.hue_dragging && released {
            self.hue_dragging = false;
            self.add_recent_color(cx);
        }
        if self.opacity_dragging && released {
            self.opacity_dragging = false;
            self.add_recent_color(cx);
        }
        gui_rect_i(l, x + 55, y + 24, x + 177, y + 120, text5);
        gui_rect(l, px, py, px2, py2, 0xFFFF_FFFF);
        self.draw_square(l, cx, mouse_x, mouse_y);
        let st = &cx.ctx.cb.settings(owner).0[i];
        let (rainbow, speed) = (st.rainbow, st.speed);
        let (on, off) = (jc(-13369549), 0xFFFF_FFFF);
        gui_rect(l, px - 51.0, py + 1.0, px - 43.0, py + 9.0, 0xFF00_0000);
        gui_rect(
            l,
            px - 50.0,
            py + 2.0,
            px - 44.0,
            py + 8.0,
            if rainbow { on } else { off },
        );
        fonts
            .play_regular_16
            .draw(l, "CHROMA", px - 40.0, py, text4);
        if rainbow {
            gui_rect(l, px - 51.0, py + 10.0, px - 43.0, py + 18.0, 0xFF00_0000);
            gui_rect(
                l,
                px - 50.0,
                py + 11.0,
                px - 44.0,
                py + 17.0,
                if speed { on } else { off },
            );
            fonts
                .play_regular_16
                .draw(l, "SPEED", px - 40.0, py + 10.0, text4);
        }
        self.draw_hue_slider(l, cx, mouse_y, text5);
        self.draw_opacity_slider(l, cx, mouse_y, text5);
        let pxd = self.picker.x_diff;
        self.recent_at = ((px + pxd + 64.0) as i32, py as i32);
        let recent = cx.ctx.cb.recent_colors.clone();
        self.draw_swatches(l, &recent, self.recent_at, dark);
        self.favourite_at = ((px + pxd + 94.0) as i32, py as i32);
        let favourites = cx.ctx.cb.favourite_colors.clone();
        self.draw_swatches(l, &favourites, self.favourite_at, dark);
        let chat_at = ((px + pxd + 34.0) as i32, py as i32);
        self.draw_chat_swatches(l, cx, chat_at, mouse_x, mouse_y, dark);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, _button: i32) {
        let Bounds {
            x,
            y,
            width: w,
            scale: s,
            y_offset: yo,
            ..
        } = self.b;
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        let on_favourite = self.over_favourite(mouse_x, mouse_y);
        let on_row = mx > x as f32 * s
            && mx < (x + w - 40) as f32 * s
            && my > (y + yo) as f32 * s
            && my < (y + 18 + yo) as f32 * s;
        if on_row {
            cx.ctx.play("gui.button.press");
            let (hue, at) = picker_for(self.value(cx), self.picker.x_diff, self.picker.y_diff);
            self.hue = hue;
            self.set_picker(cx, at);
            self.expanded = !self.expanded;
        } else if on_favourite {
            let v = self.value(cx);
            let favourites = &mut cx.ctx.cb.favourite_colors;
            if favourites.contains(&v) {
                favourites.retain(|&c| c != v);
            } else {
                push_capped(favourites, v);
            }
            cx.ctx.play("gui.button.press");
        } else if self.expanded {
            self.pick_chat_swatch(cx, mouse_x, mouse_y);
            let recent = cx.ctx.cb.recent_colors.clone();
            self.pick_swatch(cx, &recent, self.recent_at, mouse_x, mouse_y);
            let favourites = cx.ctx.cb.favourite_colors.clone();
            self.pick_swatch(cx, &favourites, self.favourite_at, mouse_x, mouse_y);
            let Picker {
                x: px,
                y: py,
                x_diff: pxd,
                y_diff: pyd,
            } = self.picker;
            let yo = yo as f32;
            let chroma = mx > (px - 51.0) * s
                && my > (py + 1.0 + yo) * s
                && mx < (px - 43.0) * s
                && my < (py + 9.0 + yo) * s;
            // The SPEED box answers even while it is hidden.
            let speed = mx > (px - 51.0) * s
                && my > (py + 10.0 + yo) * s
                && mx < (px - 43.0) * s
                && my < (py + 19.0 + yo) * s;
            if mx > px * s && mx < (px + pxd) * s && my > (py + yo) * s && my < (py + pyd + yo) * s
            {
                self.picking = true;
            }
            let bars = my > (py - 1.0 + yo) * s && my < (py + 1.0 + pyd + yo) * s;
            if mx > (px + pxd + 4.0) * s && mx < (px + pxd + 14.0) * s && bars {
                self.hue_dragging = true;
            }
            if mx > (px + pxd + 18.0) * s && mx < (px + pxd + 28.0) * s && bars {
                self.opacity_dragging = true;
            }
            let (owner, i) = self.target;
            if chroma {
                cx.ctx.play("gui.button.press");
                let st = &mut cx.ctx.cb.settings_mut(owner).0[i];
                st.rainbow = !st.rainbow;
            }
            if speed {
                cx.ctx.play("gui.button.press");
                let st = &mut cx.ctx.cb.settings_mut(owner).0[i];
                st.speed = !st.speed;
            }
        }
        // Pack Tweaks' "Colored String Color" also reloads the world's
        // renderers (`renderGlobal.loadRenderers`); the panel has no hold on
        // the world renderer.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_follows_saturation_and_brightness() {
        // Red: hue 0, saturation 1, brightness 1, the top right corner.
        assert_eq!(
            picker_for(0xFFFF_0000u32 as i32, 120.0, 94.0),
            (0.0, [120, 0])
        );
        // Grey 128: no saturation, brightness 128/255.
        let (hue, at) = picker_for(0xFF80_8080u32 as i32, 120.0, 94.0);
        assert_eq!(hue, 0.0);
        assert_eq!(at, [0, (94.0f32 - 128.0 / 255.0 * 94.0) as i32]);
        assert_eq!(at, [0, 46]);
        // Before the first draw the square has no size.
        assert_eq!(picker_for(-1, 0.0, 0.0).1, [0, 0]);
    }

    #[test]
    fn opacity_falls_from_the_top() {
        let red = 0xFFFF_0000u32 as i32;
        assert_eq!(opacity_color(red, 0, 94.0) as u32, 0xFFFF_0000);
        // 255 - 47/94 * 255 = 127.5, rounded up.
        assert_eq!(opacity_color(red, 47, 94.0) as u32, 0x80FF_0000);
        assert_eq!(opacity_color(red, 93, 94.0) as u32, 0x03FF_0000);
    }

    #[test]
    fn the_hue_bar_keeps_saturation_brightness_and_alpha() {
        // Half-transparent red moved to a third of the way round: green.
        assert_eq!(
            hue_color(0x80FF_0000u32 as i32, 1.0 / 3.0) as u32,
            0x8000_FF00
        );
        // Grey has no hue to change.
        assert_eq!(hue_color(0xFF80_8080u32 as i32, 0.5) as u32, 0xFF80_8080);
    }

    #[test]
    fn swatches_stack_eight_to_a_column() {
        assert_eq!(swatch_at(240, 25, 0), (240, 25));
        assert_eq!(swatch_at(240, 25, 7), (240, 109));
        assert_eq!(swatch_at(240, 25, 8), (252, 25));
        // The chat colours start in the right-hand column.
        assert_eq!(chat_swatch_at(210, 25, 0), (222, 25));
        assert_eq!(chat_swatch_at(210, 25, 7), (222, 109));
        assert_eq!(chat_swatch_at(210, 25, 8), (210, 25));
        assert_eq!(chat_swatch_at(210, 25, 15), (210, 109));
    }

    #[test]
    fn recent_colours_keep_the_last_sixteen() {
        let mut list: Vec<i32> = (0..16).collect();
        push_capped(&mut list, 16);
        assert_eq!(list.len(), 16);
        assert_eq!(list[0], 1);
        assert_eq!(list[15], 16);
    }

    #[test]
    fn picker_layout_before_and_after_a_draw() {
        let p = ColorPicker::new((crate::cb::Owner::Global, 0), 0.5);
        assert_eq!(p.hue, 1.0);
        assert_eq!(p.opacity, 1.0);
        assert_eq!(p.b.height, 0);
        assert_eq!(p.chat.len(), 16);
        assert!(!p.chat[0].contains(0, 0));
    }
}
