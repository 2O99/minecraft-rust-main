//! Vanilla GUI building blocks: `GuiButton`, `GuiSlot`, `GuiTextField`,
//! `GuiOptionSlider` and the backgrounds of `GuiScreen`. Coordinates are
//! vanilla scaled units.

use super::fade::{ColorFade, jc};
use super::{Ctx, Key, ScaledResolution};
use mc_render::{Blend, DrawList, TextureId, VanillaFont};
use std::sync::Mutex;

pub const WIDGETS: &str = "minecraft/textures/gui/widgets.png";
pub const OPTIONS_BACKGROUND: &str = "minecraft/textures/gui/options_background.png";

/// Per-screen geometry: the vanilla scaled size and the mouse in it.
#[derive(Debug, Clone, Copy, Default)]
pub struct View {
    pub width: i32,
    pub height: i32,
    res: Option<ScaledResolution>,
}

impl View {
    pub fn new(ctx: &Ctx) -> Self {
        let r = ctx.resolution();
        View {
            width: r.width as i32,
            height: r.height as i32,
            res: Some(r),
        }
    }

    /// Display pixels → scaled units.
    pub fn mouse(&self, ctx: &Ctx, px: (f32, f32)) -> (i32, i32) {
        let r = self.res.unwrap_or_else(|| ctx.resolution());
        r.mouse(ctx.display.0, ctx.display.1, px.0, px.1)
    }

    /// A draw list in scaled units for the current display.
    pub fn list(&self, ctx: &Ctx) -> DrawList {
        let r = self.res.unwrap_or_else(|| ctx.resolution());
        DrawList::new(
            ctx.display.0,
            ctx.display.1,
            r.width_f as f32,
            r.height_f as f32,
        )
    }

    /// Scale factor from scaled units to display pixels.
    pub fn scale(&self) -> u32 {
        self.res.map_or(1, |r| r.scale_factor)
    }
}

/// CheatBreaker's `GuiScreen.blurColor` and `blurColorOffSet`: the static
/// colour fades its container background is drawn with.
struct BlurColors {
    top: ColorFade,
    bottom: ColorFade,
}

static BLUR_COLORS: Mutex<Option<BlurColors>> = Mutex::new(None);

fn with_blur_colors<R>(f: impl FnOnce(&mut BlurColors) -> R) -> R {
    let mut guard = BLUR_COLORS.lock().unwrap_or_else(|e| e.into_inner());
    let colors = guard.get_or_insert_with(|| BlurColors {
        top: ColorFade::new(0, jc(-553648128)),
        bottom: ColorFade::new(0, 1243487774),
    });
    f(colors)
}

/// `GuiScreen.blurGui`'s animation (the "GUI Blur" shader is not ported):
/// a screen opened over the game, not over another screen, fades its
/// background in again.
pub fn restart_blur_colors(now: i64) {
    with_blur_colors(|c| {
        c.top.restart(now);
        c.bottom.restart(now);
    });
}

/// The colours of the CheatBreaker container background at `now`
/// (`blurColor.getColor(true)`, `blurColorOffSet.getColor(true)`).
pub fn blur_colors(now: i64) -> (u32, u32) {
    with_blur_colors(|c| (c.top.color(now, true), c.bottom.color(now, true)))
}

/// `GuiScreen.drawDefaultBackground`: the dirt texture on the title
/// screens. Over a world, CheatBreaker's "Container Background" picks its
/// own gradient (fading in from clear over 175 ms), vanilla's dark one
/// (`func_146270_b`) or none.
pub fn default_background(l: &mut DrawList, ctx: &mut Ctx, w: i32, h: i32) {
    if ctx.in_world {
        let (w, h) = (w as f32, h as f32);
        match ctx.cb.global.str(crate::cb::global::CONTAINER_BACKGROUND) {
            "CheatBreaker" => {
                let (top, bottom) = blur_colors(ctx.now);
                l.gradient_rect(0.0, 0.0, w, h, top, bottom);
            }
            "Vanilla" => l.gradient_rect(0.0, 0.0, w, h, 0xC010_1010, 0xD010_1010),
            _ => {}
        }
    } else {
        dirt_background(l, ctx, w, h, 0);
    }
}

/// `GuiScreen.drawBackground(tint)`: `options_background.png` tiled at 32
/// units and darkened to 0x404040.
pub fn dirt_background(l: &mut DrawList, ctx: &mut Ctx, w: i32, h: i32, offset: i32) {
    let tex = ctx.texture(OPTIONS_BACKGROUND);
    let (w, h) = (w as f32, h as f32);
    let f = 32.0;
    let c = mc_render::argb(0xFF40_4040);
    l.bind(tex);
    l.quad(
        [[0.0, h], [w, h], [w, 0.0], [0.0, 0.0]],
        [
            [0.0, h / f + offset as f32],
            [w / f, h / f + offset as f32],
            [w / f, offset as f32],
            [0.0, offset as f32],
        ],
        [c; 4],
    );
    l.bind(TextureId::WHITE);
}

/// `GuiButton`.
#[derive(Debug, Clone)]
pub struct Button {
    pub id: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub text: String,
    pub enabled: bool,
    pub visible: bool,
}

impl Button {
    pub fn new(id: i32, x: i32, y: i32, w: i32, h: i32, text: impl Into<String>) -> Self {
        Button {
            id,
            x,
            y,
            w,
            h,
            text: text.into(),
            enabled: true,
            visible: true,
        }
    }

    /// The 200×20 default size.
    pub fn wide(id: i32, x: i32, y: i32, text: impl Into<String>) -> Self {
        Self::new(id, x, y, 200, 20, text)
    }

    pub fn hovered(&self, mx: i32, my: i32) -> bool {
        mx >= self.x && my >= self.y && mx < self.x + self.w && my < self.y + self.h
    }

    /// `mousePressed`.
    pub fn pressed(&self, mx: i32, my: i32) -> bool {
        self.enabled && self.visible && self.hovered(mx, my)
    }

    /// `drawButton`.
    pub fn draw(&self, l: &mut DrawList, ctx: &mut Ctx, mx: i32, my: i32) {
        if !self.visible {
            return;
        }
        let tex = ctx.texture(WIDGETS);
        let hover = self.hovered(mx, my);
        let state = if !self.enabled {
            0
        } else if hover {
            2
        } else {
            1
        };
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.bind(tex);
        let (x, y, w, h) = (self.x as f32, self.y as f32, self.w as f32, self.h as f32);
        let v = 46.0 + state as f32 * 20.0;
        let half = (self.w / 2) as f32;
        l.textured_modal(x, y, 0.0, v, half, h);
        l.textured_modal(x + half, y, 200.0 - half, v, half, h);
        l.bind(TextureId::WHITE);
        let _ = w;
        let color = if !self.enabled {
            10_526_880
        } else if hover {
            16_777_120
        } else {
            14_737_632
        };
        ctx.fonts.vanilla.draw_centered(
            l,
            &self.text,
            self.x + self.w / 2,
            self.y + (self.h - 8) / 2,
            color,
        );
    }
}

/// `GuiOptionSlider`: a button whose face is a draggable knob.
#[derive(Debug, Clone)]
pub struct Slider {
    pub button: Button,
    /// Normalised value 0–1.
    pub value: f32,
    pub dragging: bool,
}

impl Slider {
    pub fn new(id: i32, x: i32, y: i32, value: f32, text: String) -> Self {
        Slider {
            button: Button::new(id, x, y, 150, 20, text),
            value,
            dragging: false,
        }
    }

    fn set_from_mouse(&mut self, mx: i32) {
        let b = &self.button;
        self.value = ((mx - (b.x + 4)) as f32 / (b.w - 8) as f32).clamp(0.0, 1.0);
    }

    /// `mousePressed`; true if the slider took the click.
    pub fn press(&mut self, mx: i32, my: i32) -> bool {
        if self.button.pressed(mx, my) {
            self.set_from_mouse(mx);
            self.dragging = true;
            true
        } else {
            false
        }
    }

    pub fn release(&mut self) {
        self.dragging = false;
    }

    /// Draws the track (disabled-button texture) and knob; follows the
    /// mouse while dragging (`mouseDragged`). Returns true if the value
    /// changed.
    pub fn draw(&mut self, l: &mut DrawList, ctx: &mut Ctx, mx: i32, my: i32) -> bool {
        let before = self.value;
        if self.dragging && ctx.mouse_down[0] {
            self.set_from_mouse(mx);
        } else {
            self.dragging = false;
        }
        let b = self.button.clone();
        let tex = ctx.texture(WIDGETS);
        let hover = b.hovered(mx, my);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.bind(tex);
        let (x, y, h) = (b.x as f32, b.y as f32, b.h as f32);
        let half = (b.w / 2) as f32;
        l.textured_modal(x, y, 0.0, 46.0, half, h);
        l.textured_modal(x + half, y, 200.0 - half, 46.0, half, h);
        let kx = (b.x + (self.value * (b.w - 8) as f32) as i32) as f32;
        l.textured_modal(kx, y, 0.0, 66.0, 4.0, 20.0);
        l.textured_modal(kx + 4.0, y, 196.0, 66.0, 4.0, 20.0);
        l.bind(TextureId::WHITE);
        let color = if hover { 16_777_120 } else { 14_737_632 };
        ctx.fonts
            .vanilla
            .draw_centered(l, &b.text, b.x + b.w / 2, b.y + (b.h - 8) / 2, color);
        (self.value - before).abs() > f32::EPSILON
    }
}

/// The list content of a [`SlotList`] (`GuiSlot`'s abstract methods).
pub trait SlotSource {
    fn size(&self) -> usize;
    fn is_selected(&self, index: usize) -> bool;
    #[allow(clippy::too_many_arguments)] // `GuiSlot.drawSlot`
    fn draw_slot(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        index: usize,
        x: i32,
        y: i32,
        height: i32,
        mx: i32,
        my: i32,
    );
}

/// `GuiSlot`: a scrolling list between `top` and `bottom`.
#[derive(Debug, Clone)]
pub struct SlotList {
    pub width: i32,
    pub height: i32,
    pub top: i32,
    pub bottom: i32,
    pub slot_height: i32,
    pub left: i32,
    pub right: i32,
    pub amount_scrolled: f32,
    pub show_selection_box: bool,
    pub header_padding: i32,
    /// `getListWidth` (220 for `GuiSlot`).
    pub list_w: i32,
    /// `getScrollBarX` − width / 2 (124 for `GuiSlot`).
    pub bar_offset: i32,
    /// `getContentHeight` per entry; `slot_height` unless a list
    /// overrides it (`GuiSlotShaders` uses 18 with 16-unit slots).
    pub content_per_slot: i32,
    /// `func_148143_b`: false while an entry handles a press, which stops
    /// the list from dragging until the button is released.
    pub enabled: bool,
    initial_click_y: f32,
    scroll_multiplier: f32,
    last_clicked: Option<usize>,
    last_click_time: i64,
    /// A click from this frame, consumed by `draw`.
    pending: Option<(i32, i32)>,
}

/// What a click on the list did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotClick {
    pub index: usize,
    pub double: bool,
}

impl SlotList {
    pub fn new(width: i32, height: i32, top: i32, bottom: i32, slot_height: i32) -> Self {
        SlotList {
            width,
            height,
            top,
            bottom,
            slot_height,
            left: 0,
            right: width,
            amount_scrolled: 0.0,
            show_selection_box: true,
            header_padding: 0,
            list_w: 220,
            bar_offset: 124,
            content_per_slot: slot_height,
            enabled: true,
            initial_click_y: -2.0,
            scroll_multiplier: 1.0,
            last_clicked: None,
            last_click_time: 0,
            pending: None,
        }
    }

    /// `getListWidth`.
    pub fn list_width(&self) -> i32 {
        self.list_w
    }

    fn content_height(&self, size: usize) -> i32 {
        size as i32 * self.content_per_slot + self.header_padding
    }

    /// `func_148135_f`: how far the list can scroll.
    pub fn max_scroll(&self, size: usize) -> i32 {
        self.content_height(size) - (self.bottom - self.top - 4)
    }

    fn bind_amount(&mut self, size: usize) {
        let mut max = self.max_scroll(size);
        if max < 0 {
            max /= 2;
        }
        if max < 0 {
            max = 0;
        }
        self.amount_scrolled = self.amount_scrolled.clamp(0.0, max as f32);
    }

    /// `getScrollBarX`.
    fn scroll_bar_x(&self) -> i32 {
        self.width / 2 + self.bar_offset
    }

    /// `GuiListExtended.func_148179_a`: the entry under a press and the
    /// press relative to the entry's top-left corner.
    pub fn entry_at(&self, size: usize, mx: i32, my: i32) -> Option<(usize, i32, i32)> {
        if my < self.top || my > self.bottom {
            return None;
        }
        let i = self.slot_at(size, mx, my)?;
        let x = self.left + self.width / 2 - self.list_width() / 2 + 2;
        let y = self.top + 4 - self.amount_scrolled as i32
            + i as i32 * self.slot_height
            + self.header_padding;
        Some((i, mx - x, my - y))
    }

    /// The slot under the mouse (`func_148124_c`).
    pub fn slot_at(&self, size: usize, mx: i32, my: i32) -> Option<usize> {
        let l = self.left + self.width / 2 - self.list_width() / 2;
        let r = self.left + self.width / 2 + self.list_width() / 2;
        let rel = my - self.top - self.header_padding + self.amount_scrolled as i32 - 4;
        let idx = rel / self.slot_height;
        (mx < self.scroll_bar_x()
            && mx >= l
            && mx <= r
            && idx >= 0
            && rel >= 0
            && (idx as usize) < size)
            .then_some(idx as usize)
    }

    /// Mouse wheel: one notch scrolls half a slot.
    pub fn scroll(&mut self, delta: f32) {
        let d = if delta > 0.0 {
            -1
        } else if delta < 0.0 {
            1
        } else {
            0
        };
        self.amount_scrolled += (d * self.slot_height / 2) as f32;
    }

    /// Record a left click to be handled by the next `draw`, as `GuiSlot`
    /// polls the mouse there.
    pub fn click(&mut self, mx: i32, my: i32) {
        self.pending = Some((mx, my));
    }

    /// `drawScreen`. Returns the element clicked this frame, if any.
    pub fn draw<S: SlotSource>(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        src: &mut S,
        mx: i32,
        my: i32,
    ) -> Option<SlotClick> {
        let size = src.size();
        let bar_x = self.scroll_bar_x();
        let bar_r = bar_x + 6;
        let mut clicked = None;
        let inside = mx > self.left && mx < self.right && my > self.top && my < self.bottom;
        let pending = self.pending.take();
        if !ctx.mouse_down[0] {
            self.enabled = true;
        }
        if inside && self.enabled && (ctx.mouse_down[0] || pending.is_some()) {
            if self.initial_click_y == -1.0 || pending.is_some() {
                let mut drag = true;
                let lx = self.width / 2 - self.list_width() / 2;
                let rx = self.width / 2 + self.list_width() / 2;
                let rel = my - self.top - self.header_padding + self.amount_scrolled as i32 - 4;
                let idx = rel / self.slot_height;
                if mx >= lx && mx <= rx && idx >= 0 && rel >= 0 && (idx as usize) < size {
                    let i = idx as usize;
                    let double =
                        self.last_clicked == Some(i) && ctx.now - self.last_click_time < 250;
                    clicked = Some(SlotClick { index: i, double });
                    self.last_clicked = Some(i);
                    self.last_click_time = ctx.now;
                } else if mx >= lx && mx <= rx && rel < 0 {
                    drag = false;
                }
                if mx >= bar_x && mx <= bar_r {
                    self.scroll_multiplier = -1.0;
                    let max = self.max_scroll(size).max(1);
                    let span = self.bottom - self.top;
                    let thumb =
                        (span * span / self.content_height(size).max(1)).clamp(32, span - 8);
                    self.scroll_multiplier /= (span - thumb) as f32 / max as f32;
                } else {
                    self.scroll_multiplier = 1.0;
                }
                self.initial_click_y = if drag { my as f32 } else { -2.0 };
            } else if self.initial_click_y >= 0.0 {
                self.amount_scrolled -= (my as f32 - self.initial_click_y) * self.scroll_multiplier;
                self.initial_click_y = my as f32;
            }
        } else {
            self.initial_click_y = -1.0;
        }
        self.bind_amount(size);

        // The list background, scrolled with the content.
        let tex = ctx.texture(OPTIONS_BACKGROUND);
        let f = 32.0;
        let s = self.amount_scrolled as i32;
        let (left, right, top, bottom) = (
            self.left as f32,
            self.right as f32,
            self.top as f32,
            self.bottom as f32,
        );
        let c = mc_render::argb(0xFF20_2020);
        l.bind(tex);
        l.quad(
            [[left, bottom], [right, bottom], [right, top], [left, top]],
            [
                [left / f, (self.bottom + s) as f32 / f],
                [right / f, (self.bottom + s) as f32 / f],
                [right / f, (self.top + s) as f32 / f],
                [left / f, (self.top + s) as f32 / f],
            ],
            [c; 4],
        );
        l.bind(TextureId::WHITE);

        let x = self.left + self.width / 2 - self.list_width() / 2 + 2;
        let y0 = self.top + 4 - s;
        for i in 0..size {
            let y = y0 + i as i32 * self.slot_height + self.header_padding;
            let h = self.slot_height - 4;
            if y <= self.bottom && y + h >= self.top {
                if self.show_selection_box && src.is_selected(i) {
                    let l0 = (self.left + (self.width / 2 - self.list_width() / 2)) as f32;
                    let r0 = (self.left + self.width / 2 + self.list_width() / 2) as f32;
                    let (yt, yb) = (y as f32, (y + h) as f32);
                    l.rect(l0, yt - 2.0, r0, yb + 2.0, 0xFF80_8080);
                    l.rect(l0 + 1.0, yt - 1.0, r0 - 1.0, yb + 1.0, 0xFF00_0000);
                }
                src.draw_slot(l, ctx, i, x, y, h, mx, my);
            }
        }

        // Dirt over the parts outside the list, and the shadow gradients.
        self.overlay_background(l, ctx, 0, self.top);
        self.overlay_background(l, ctx, self.bottom, self.height);
        l.set_alpha_test(false);
        l.gradient_rect(left, top, right, top + 4.0, 0xFF00_0000, 0x0000_0000);
        l.gradient_rect(left, bottom - 4.0, right, bottom, 0x0000_0000, 0xFF00_0000);
        let max = self.max_scroll(size);
        if max > 0 {
            let span = self.bottom - self.top;
            let thumb =
                (span * span / self.content_height(size).max(1)).clamp(32, (span - 8).max(32));
            let ty = (s * (span - thumb) / max + self.top).max(self.top);
            let (bx, br) = (bar_x as f32, bar_r as f32);
            l.rect(bx, top, br, bottom, 0xFF00_0000);
            l.rect(bx, ty as f32, br, (ty + thumb) as f32, 0xFF80_8080);
            l.rect(
                bx,
                ty as f32,
                br - 1.0,
                (ty + thumb - 1) as f32,
                0xFFC0_C0C0,
            );
        }
        l.set_alpha_test(true);
        clicked
    }

    /// `overlayBackground(y1, y2)`.
    fn overlay_background(&self, l: &mut DrawList, ctx: &mut Ctx, y1: i32, y2: i32) {
        let tex = ctx.texture(OPTIONS_BACKGROUND);
        let f = 32.0;
        let (left, right) = (self.left as f32, (self.left + self.width) as f32);
        let c = mc_render::argb(0xFF40_4040);
        l.bind(tex);
        l.quad(
            [
                [left, y2 as f32],
                [right, y2 as f32],
                [right, y1 as f32],
                [left, y1 as f32],
            ],
            [
                [0.0, y2 as f32 / f],
                [self.width as f32 / f, y2 as f32 / f],
                [self.width as f32 / f, y1 as f32 / f],
                [0.0, y1 as f32 / f],
            ],
            [c; 4],
        );
        l.bind(TextureId::WHITE);
    }
}

/// `ChatAllowedCharacters.isAllowedCharacter`.
pub fn allowed_char(c: char) -> bool {
    c != '\u{a7}' && c >= ' ' && c != '\u{7f}'
}

/// Alt (left, or the right one that is AltGr) is held: `LMENU` or `RMENU`.
fn alt_held(ctx: &Ctx) -> bool {
    ctx.keys_held.contains(&56) || ctx.keys_held.contains(&184)
}

/// `ChatAllowedCharacters.filerAllowedCharacters`.
pub fn filter_allowed(s: &str) -> String {
    s.chars().filter(|c| allowed_char(*c)).collect()
}

/// `GuiTextField`.
#[derive(Debug, Clone)]
pub struct TextField {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub text: String,
    pub max_length: usize,
    pub focused: bool,
    pub enabled: bool,
    pub visible: bool,
    pub background: bool,
    /// `enabledColor` (`setTextColor`)
    pub text_color: u32,
    cursor_counter: i32,
    /// Cursor and selection end, in characters.
    cursor: usize,
    selection: usize,
    scroll: usize,
}

impl TextField {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        TextField {
            x,
            y,
            w,
            h,
            text: String::new(),
            max_length: 32,
            focused: false,
            enabled: true,
            visible: true,
            background: true,
            text_color: 14_737_632,
            cursor_counter: 0,
            cursor: 0,
            selection: 0,
            scroll: 0,
        }
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte(&self, i: usize) -> usize {
        self.text
            .char_indices()
            .nth(i)
            .map_or(self.text.len(), |(b, _)| b)
    }

    /// `updateCursorCounter`.
    pub fn tick(&mut self) {
        self.cursor_counter += 1;
    }

    /// `setText`.
    pub fn set_text(&mut self, s: &str) {
        self.text = s.chars().take(self.max_length).collect();
        self.cursor = self.len();
        self.selection = self.cursor;
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = (
            self.cursor.min(self.selection),
            self.cursor.max(self.selection),
        );
        self.text[self.byte(a)..self.byte(b)].to_string()
    }

    /// `writeText`: replace the selection with `s`.
    pub fn write(&mut self, s: &str) {
        let s = filter_allowed(s);
        let (a, b) = (
            self.cursor.min(self.selection),
            self.cursor.max(self.selection),
        );
        let room = self.max_length.saturating_sub(self.len() - (b - a));
        let ins: String = s.chars().take(room).collect();
        let (ba, bb) = (self.byte(a), self.byte(b));
        self.text.replace_range(ba..bb, &ins);
        self.cursor = a + ins.chars().count();
        self.selection = self.cursor;
    }

    /// `getCursorPosition`.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// `func_146197_a(-1, getCursorPosition(), false)`: where the word the
    /// cursor ends starts (after the last space before it).
    pub fn word_start(&self) -> usize {
        self.text
            .chars()
            .take(self.cursor)
            .collect::<Vec<_>>()
            .iter()
            .rposition(|&c| c == ' ')
            .map_or(0, |i| i + 1)
    }

    /// `deleteFromCursor`: `n` characters after the cursor (before it when
    /// negative), or the selection.
    pub fn delete_from_cursor(&mut self, n: i32) {
        self.delete(n, false);
    }

    /// `getNthWordFromPos`.
    fn word_from(&self, n: i32, pos: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = pos;
        let back = n < 0;
        for _ in 0..n.unsigned_abs() {
            if !back {
                while i < chars.len() && chars[i] != ' ' {
                    i += 1;
                }
                while i < chars.len() && chars[i] == ' ' {
                    i += 1;
                }
            } else {
                while i > 0 && chars[i - 1] == ' ' {
                    i -= 1;
                }
                while i > 0 && chars[i - 1] != ' ' {
                    i -= 1;
                }
            }
        }
        i
    }

    fn delete(&mut self, n: i32, words: bool) {
        if self.text.is_empty() {
            return;
        }
        if self.selection != self.cursor {
            self.write("");
            return;
        }
        let target = if words {
            self.word_from(n, self.cursor)
        } else {
            (self.cursor as i32 + n).clamp(0, self.len() as i32) as usize
        };
        let (a, b) = (self.cursor.min(target), self.cursor.max(target));
        let (ba, bb) = (self.byte(a), self.byte(b));
        self.text.replace_range(ba..bb, "");
        if n < 0 {
            self.cursor = a;
        }
        self.cursor = self.cursor.min(self.len());
        self.selection = self.cursor;
    }

    fn move_to(&mut self, pos: usize, select: bool) {
        self.cursor = pos.min(self.len());
        if !select {
            self.selection = self.cursor;
        }
    }

    /// `textboxKeyTyped`; true if the key was consumed.
    pub fn key(&mut self, ctx: &Ctx, key: Key, ch: Option<char>) -> bool {
        if !self.focused {
            return false;
        }
        let (ctrl, shift) = (ctx.ctrl, ctx.shift);
        match key {
            Key::Backspace => {
                if self.enabled {
                    self.delete(-1, ctrl);
                }
                true
            }
            Key::Delete => {
                if self.enabled {
                    self.delete(1, ctrl);
                }
                true
            }
            Key::Home => {
                self.move_to(0, shift);
                true
            }
            Key::End => {
                let n = self.len();
                self.move_to(n, shift);
                true
            }
            Key::Left => {
                let p = if ctrl {
                    self.word_from(-1, self.cursor)
                } else {
                    self.cursor.saturating_sub(1)
                };
                self.move_to(p, shift);
                true
            }
            Key::Right => {
                let p = if ctrl {
                    self.word_from(1, self.cursor)
                } else {
                    self.cursor + 1
                };
                self.move_to(p, shift);
                true
            }
            _ => match ch {
                Some('a' | 'A') if ctrl => {
                    self.cursor = self.len();
                    self.selection = 0;
                    true
                }
                // Ctrl+C, Ctrl+V and Ctrl+X through the system clipboard
                // (`GuiScreen.setClipboardString` / `getClipboardString`).
                Some('c' | 'C') if ctrl => {
                    crate::clipboard::set(&self.selected_text());
                    true
                }
                Some('v' | 'V') if ctrl => {
                    if self.enabled {
                        self.write(&crate::clipboard::get());
                    }
                    true
                }
                Some('x' | 'X') if ctrl => {
                    crate::clipboard::set(&self.selected_text());
                    if self.enabled {
                        self.write("");
                    }
                    true
                }
                // Ctrl alone gives the plain letter (Ctrl+S is "s"), not
                // something to type; AltGr, which Windows sends as Ctrl and
                // Alt together, types its symbol (`?` is AltGr+W and `/`
                // AltGr+Q on a Brazilian layout without their own key).
                Some(c) if allowed_char(c) && (!ctrl || alt_held(ctx)) => {
                    if self.enabled {
                        self.write(&c.to_string());
                    }
                    true
                }
                _ => false,
            },
        }
    }

    /// `mouseClicked`: focus on click inside, place the cursor.
    pub fn mouse_clicked(&mut self, font: &VanillaFont, mx: i32, my: i32) {
        let inside = mx >= self.x && mx < self.x + self.w && my >= self.y && my < self.y + self.h;
        self.focused = inside;
        if inside {
            let rel = mx - self.x - if self.background { 4 } else { 0 };
            let visible: String = self.text.chars().skip(self.scroll).collect();
            let shown = font.trim_to_width(&visible, rel, false);
            let p = self.scroll + shown.chars().count();
            self.move_to(p, false);
        }
    }

    fn inner_width(&self) -> i32 {
        if self.background { self.w - 8 } else { self.w }
    }

    /// `setSelectionPos`'s scroll adjustment.
    fn fix_scroll(&mut self, font: &VanillaFont) {
        let w = self.inner_width();
        self.scroll = self.scroll.min(self.len());
        let visible: String = self.text.chars().skip(self.scroll).collect();
        let shown = font.trim_to_width(&visible, w, false).chars().count();
        let end = shown + self.scroll;
        let sel = self.selection;
        if sel == self.scroll {
            let before: String = self.text.chars().take(self.scroll).collect();
            self.scroll = self
                .scroll
                .saturating_sub(font.trim_to_width(&before, w, true).chars().count());
        }
        if sel > end {
            self.scroll += sel - end;
        } else if sel <= self.scroll {
            self.scroll = sel;
        }
        self.scroll = self.scroll.min(self.len());
    }

    /// `drawTextBox`.
    pub fn draw(&mut self, l: &mut DrawList, font: &VanillaFont) {
        if !self.visible {
            return;
        }
        self.fix_scroll(font);
        let (x, y, w, h) = (self.x as f32, self.y as f32, self.w as f32, self.h as f32);
        if self.background {
            l.rect(x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0, 0xFFA0_A0A0);
            l.rect(x, y, x + w, y + h, 0xFF00_0000);
        }
        let color = if self.enabled {
            self.text_color
        } else {
            7_368_816
        };
        let rel_cursor = self.cursor as i32 - self.scroll as i32;
        let mut rel_sel = self.selection as i32 - self.scroll as i32;
        let visible: String = self.text.chars().skip(self.scroll).collect();
        let shown = font.trim_to_width(&visible, self.inner_width(), false);
        let n = shown.chars().count() as i32;
        let cursor_in = rel_cursor >= 0 && rel_cursor <= n;
        let blink = self.focused && self.cursor_counter / 6 % 2 == 0 && cursor_in;
        let tx = if self.background { self.x + 4 } else { self.x };
        let ty = if self.background {
            self.y + (self.h - 8) / 2
        } else {
            self.y
        };
        let mut end_x = tx;
        rel_sel = rel_sel.min(n);
        if n > 0 {
            let head: String = if cursor_in {
                shown.chars().take(rel_cursor as usize).collect()
            } else {
                shown.clone()
            };
            end_x = font.draw_with_shadow(l, &head, tx as f32, ty as f32, color);
        }
        let mid = self.cursor < self.len() || self.len() >= self.max_length;
        let mut cx = end_x;
        if !cursor_in {
            cx = if rel_cursor > 0 { tx + self.w } else { tx };
        } else if mid {
            cx = end_x - 1;
            end_x -= 1;
        }
        if n > 0 && cursor_in && rel_cursor < n {
            let tail: String = shown.chars().skip(rel_cursor as usize).collect();
            font.draw_with_shadow(l, &tail, end_x as f32, ty as f32, color);
        }
        if blink {
            if mid {
                l.rect(
                    cx as f32,
                    (ty - 1) as f32,
                    (cx + 1) as f32,
                    (ty + 1 + font.font_height) as f32,
                    0xFFD0_D0D0,
                );
            } else {
                font.draw_with_shadow(l, "_", cx as f32, ty as f32, color);
            }
        }
        if rel_sel != rel_cursor {
            let sel_text: String = shown.chars().take(rel_sel.max(0) as usize).collect();
            let sx = tx + font.string_width(&sel_text);
            self.highlight(l, cx, ty - 1, sx - 1, ty + 1 + font.font_height);
        }
    }

    /// `drawCursorVertical`: the selection highlight, emulating
    /// `GL_LOGIC_OP OR_REVERSE` with blue: red and green inverted, blue full.
    fn highlight(&self, l: &mut DrawList, x1: i32, y1: i32, x2: i32, y2: i32) {
        let (mut a, mut b) = (x1.min(x2), x1.max(x2));
        let (c, d) = (y1.min(y2), y1.max(y2));
        let right = self.x + self.w;
        a = a.min(right);
        b = b.min(right);
        l.set_blend(Blend::Invert);
        l.set_alpha_test(false);
        l.rect(a as f32, c as f32, b as f32, d as f32, 0xFFFF_FF00);
        l.set_blend(Blend::Additive);
        l.rect(a as f32, c as f32, b as f32, d as f32, 0xFF00_00FF);
        l.set_blend(Blend::Alpha);
        l.set_alpha_test(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_at_the_cursor_starts_after_the_last_space() {
        let mut f = TextField::new(0, 0, 0, 0);
        f.max_length = 100;
        f.set_text("/msg Not");
        assert_eq!(f.word_start(), 5);
        f.delete_from_cursor(f.word_start() as i32 - f.cursor() as i32);
        assert_eq!(f.text, "/msg ");
        f.write("Notch");
        assert_eq!(f.text, "/msg Notch");
        f.set_text("abc");
        assert_eq!(f.word_start(), 0);
    }

    #[test]
    fn button_hit_box_is_half_open() {
        let b = Button::wide(0, 10, 10, "x");
        assert!(b.pressed(10, 10));
        assert!(b.pressed(209, 29));
        assert!(!b.pressed(210, 10));
        let mut d = b.clone();
        d.enabled = false;
        assert!(!d.pressed(15, 15));
    }

    #[test]
    fn slot_hit_testing_and_scroll_bounds() {
        let mut s = SlotList::new(427, 240, 32, 176, 36);
        // Slot 0 starts 4 units below the top.
        assert_eq!(s.slot_at(10, 213, 32 + 4), Some(0));
        assert_eq!(s.slot_at(10, 213, 32 + 4 + 36), Some(1));
        assert_eq!(s.slot_at(10, 50, 40), None, "left of the list");
        assert_eq!(s.slot_at(1, 213, 32 + 4 + 36), None, "past the end");
        assert_eq!(s.max_scroll(10), 360 - 140);
        s.amount_scrolled = 1000.0;
        s.bind_amount(10);
        assert_eq!(s.amount_scrolled, 220.0);
        s.scroll(1.0);
        assert_eq!(s.amount_scrolled, 202.0);
    }

    #[test]
    fn text_field_editing() {
        let mut t = TextField::new(0, 0, 200, 20);
        t.focused = true;
        t.write("New World");
        assert_eq!(t.text, "New World");
        t.delete(-1, true);
        assert_eq!(t.text, "New ");
        t.write("Wörld\u{a7}c");
        assert_eq!(t.text, "New Wörldc", "only the section sign is filtered");
        t.delete(-1, false);
        t.move_to(0, false);
        t.move_to(3, true);
        assert_eq!(t.selected_text(), "New");
        t.write("Old");
        assert_eq!(t.text, "Old Wörld");
        t.max_length = 10;
        t.move_to(9, false);
        t.write("abc");
        assert_eq!(t.text, "Old Wörlda");
    }
}

/// `GuiScreen.func_146283_a` (`drawHoveringText`): a tooltip with the
/// purple border, kept inside the `w` × `h` screen.
pub fn draw_hovering_text(
    l: &mut DrawList,
    font: &VanillaFont,
    lines: &[String],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    if lines.is_empty() {
        return;
    }
    let k = lines
        .iter()
        .map(|s| font.string_width(s))
        .max()
        .unwrap_or(0);
    let mut j2 = x + 12;
    let mut k2 = y - 12;
    let mut i1 = 8;
    if lines.len() > 1 {
        i1 += 2 + (lines.len() as i32 - 1) * 10;
    }
    if j2 + k > w {
        j2 -= 28 + k;
    }
    if k2 + i1 + 6 > h {
        k2 = h - i1 - 6;
    }
    let g = |l: &mut DrawList, x1: i32, y1: i32, x2: i32, y2: i32, a: u32, b: u32| {
        l.gradient_rect(x1 as f32, y1 as f32, x2 as f32, y2 as f32, a, b);
    };
    let bg = 0xF010_0010;
    g(l, j2 - 3, k2 - 4, j2 + k + 3, k2 - 3, bg, bg);
    g(l, j2 - 3, k2 + i1 + 3, j2 + k + 3, k2 + i1 + 4, bg, bg);
    g(l, j2 - 3, k2 - 3, j2 + k + 3, k2 + i1 + 3, bg, bg);
    g(l, j2 - 4, k2 - 3, j2 - 3, k2 + i1 + 3, bg, bg);
    g(l, j2 + k + 3, k2 - 3, j2 + k + 4, k2 + i1 + 3, bg, bg);
    let k1: u32 = 0x5050_00FF;
    let l1 = ((k1 & 0x00FE_FEFE) >> 1) | (k1 & 0xFF00_0000);
    g(l, j2 - 3, k2 - 3 + 1, j2 - 3 + 1, k2 + i1 + 3 - 1, k1, l1);
    g(
        l,
        j2 + k + 2,
        k2 - 3 + 1,
        j2 + k + 3,
        k2 + i1 + 3 - 1,
        k1,
        l1,
    );
    g(l, j2 - 3, k2 - 3, j2 + k + 3, k2 - 3 + 1, k1, k1);
    g(l, j2 - 3, k2 + i1 + 2, j2 + k + 3, k2 + i1 + 3, l1, l1);
    for (i, s) in lines.iter().enumerate() {
        font.draw_with_shadow(l, s, j2 as f32, k2 as f32, 0xFFFF_FFFF);
        if i == 0 {
            k2 += 2;
        }
        k2 += 10;
    }
}

/// Standard base64 (as Netty's `Base64.decode`), ignoring whitespace.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let data = bytes.split(|b| *b == b'=').next().unwrap_or(&[]);
    let mut out = Vec::with_capacity(data.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for &c in data {
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod b64_tests {
    #[test]
    fn decodes_base64() {
        assert_eq!(super::base64_decode("QUJD").unwrap(), b"ABC");
        assert_eq!(super::base64_decode("QUI=").unwrap(), b"AB");
        assert_eq!(
            super::base64_decode("aGVsbG8gd29ybGQ=\n").unwrap(),
            b"hello world"
        );
        assert!(super::base64_decode("**").is_none());
    }
}
