//! `GuiNewChat` (the chat lines over the HUD) and `GuiChat` (the input
//! line the chat key opens).
//!
//! CheatBreaker's Chat mod (`ModuleChat`, [`crate::cb::mods::chat`]) is off
//! by default, which leaves vanilla's `func_146230_a` drawing the chat; on,
//! `drawCustomChat` draws it, on the HUD with the mod's sizes
//! ([`ChatOptions`]).

use super::select_world::{draw_buttons, pressed_button};
use super::widgets::{Button, TextField, View, default_background, draw_hovering_text};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::cb::mods::chat as cb_chat;
use crate::cb::module::Module;
use crate::settings::GameSettings;
use mc_protocol::chat::{ClickAction, Component, HoverAction, Style};
use mc_render::{Blend, DrawList, VanillaFont};

/// `ChatLine`: one drawn line (or one message, in `chatLines`).
#[derive(Debug, Clone, PartialEq)]
pub struct ChatLine {
    /// `updateCounterCreated`: `GuiIngame.updateCounter` when it was added.
    pub updated_counter: i32,
    /// The formatted text of a drawn line.
    pub text: String,
    /// `chatLineID`: lines with an id other than 0 replace each other.
    pub id: i32,
    /// The line's pieces (its `ChatComponentText` siblings): the text as
    /// appended, with the style of the part it came from, for
    /// `func_146236_a`.
    pub pieces: Vec<(String, Style)>,
}

/// `GuiNewChat`
#[derive(Debug, Clone, Default)]
pub struct GuiNewChat {
    /// `sentMessages`: what was typed, for the history keys.
    pub sent_messages: Vec<String>,
    /// `chatLines`: whole messages, newest first.
    chat_lines: Vec<(i32, Component, i32)>,
    /// `drawnChatLines`: the wrapped lines, newest first.
    pub drawn_lines: Vec<ChatLine>,
    /// `scrollPos`
    pub scroll_pos: i32,
    /// `isScrolled`
    pub is_scrolled: bool,
    /// `newLines`: the newest message's drawn lines, less one; Smooth Chat
    /// fades these in.
    pub new_lines: i32,
    /// `percentComplete`: how far Smooth Chat has got since the newest
    /// message, 0 to 1.
    pub percent_complete: f32,
    /// `prevMillis`: the clock at the last `drawCustomChat`.
    pub prev_millis: i64,
    /// `animationPercent`: `percentComplete` eased.
    pub animation_percent: f32,
}

/// `EnumChatFormatting.getTextWithoutFormattingCodes`.
pub fn strip_formatting(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}'
            && chars
                .clone()
                .next()
                .is_some_and(|n| "0123456789abcdefklmnorABCDEFKLMNOR".contains(n))
        {
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// `func_146235_b`: formatting codes stay in chat text only with chat
/// colours on.
fn chat_colours(settings: &GameSettings, s: String) -> String {
    if settings.chat_colors {
        s
    } else {
        strip_formatting(&s)
    }
}

/// What `GuiNewChat` reads besides its lines: the chat options
/// (`gameSettings`) and CheatBreaker's Chat mod
/// (`getModuleManager().chatMod`).
#[derive(Clone, Copy)]
pub struct ChatOptions<'a> {
    pub settings: &'a GameSettings,
    /// The Chat mod; `None` only where the mods are not built (tests).
    pub chat_mod: Option<&'a Module>,
}

impl<'a> ChatOptions<'a> {
    /// The options and the client's Chat mod.
    pub fn new(settings: &'a GameSettings, cb: &'a crate::cb::Cb) -> Self {
        ChatOptions {
            settings,
            chat_mod: cb.module(crate::cb::mods::CHAT),
        }
    }

    /// The Chat mod while it is on and drawn on the HUD
    /// (`isRenderHud() && isEnabled()`): the chat then takes its sizes.
    pub fn on_hud(&self) -> Option<&'a Module> {
        self.chat_mod.filter(|m| m.enabled && m.render_hud)
    }

    /// `func_146228_f`: the width in pixels.
    pub fn width(&self) -> i32 {
        match self.on_hud() {
            Some(m) => m.settings.int(cb_chat::WIDTH),
            None => crate::options::chat_width_px(self.settings.chat_width),
        }
    }

    /// `func_146246_g`: the height in pixels.
    pub fn height(&self, open: bool) -> i32 {
        match self.on_hud() {
            Some(m) => cb_chat::chat_height(m, open),
            None => crate::options::chat_height_px(if open {
                self.settings.chat_height_focused
            } else {
                self.settings.chat_height_unfocused
            }),
        }
    }

    /// `func_146244_h`: the scale of the text.
    pub fn scale(&self) -> f32 {
        match self.on_hud() {
            Some(m) => m.settings.float(cb_chat::TEXT_SCALE) / 100.0,
            None => self.settings.chat_scale,
        }
    }

    /// `func_146232_i`: how many lines fit.
    pub fn line_count(&self, open: bool) -> i32 {
        self.height(open) / 9
    }

    /// "Unlimited Chat", which Java reads with the mod off too: no line is
    /// dropped past the hundredth.
    fn unlimited(&self) -> bool {
        self.chat_mod
            .is_some_and(|m| m.settings.bool(cb_chat::UNLIMITED_CHAT))
    }
}

/// `MathHelper.ceiling_float_int`, overflowing as Java's does.
fn ceiling_float_int(f: f32) -> i32 {
    let i = f as i32;
    if f > i as f32 { i.wrapping_add(1) } else { i }
}

/// `GuiNewChat.clamp`.
fn java_clamp(n: f32, min: f32, max: f32) -> f32 {
    if n < min { min } else { n.min(max) }
}

/// The alpha a line `age` ticks old is drawn from: opaque, fading out over
/// the last of its ten seconds; always opaque with the chat open.
fn line_alpha(age: i32, open: bool) -> i32 {
    if open {
        return 255;
    }
    let mut f = age as f64 / 200.0;
    f = 1.0 - f;
    f *= 10.0;
    f = f.clamp(0.0, 1.0);
    f *= f;
    (255.0 * f) as i32
}

impl GuiNewChat {
    /// `func_146227_a` / `func_146234_a`: add a message (an `id` other than
    /// 0 replaces the lines of the last message with that id) and log it.
    #[allow(clippy::too_many_arguments)]
    pub fn print(
        &mut self,
        c: &Component,
        id: i32,
        counter: i32,
        font: &VanillaFont,
        o: &ChatOptions,
        translate: &dyn Fn(&str) -> Option<String>,
        open: bool,
    ) {
        self.percent_complete = 0.0;
        self.add(c, id, counter, false, font, o, translate, open);
        tracing::info!("[CHAT] {}", c.unformatted_text(translate));
    }

    /// `func_146234_av`: add a message without logging it.
    pub fn print_quietly(
        &mut self,
        c: &Component,
        counter: i32,
        font: &VanillaFont,
        o: &ChatOptions,
        translate: &dyn Fn(&str) -> Option<String>,
        open: bool,
    ) {
        self.percent_complete = 0.0;
        self.add(c, 0, counter, false, font, o, translate, open);
    }

    /// `func_146237_a`: wrap a message into drawn lines.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        c: &Component,
        id: i32,
        counter: i32,
        refresh: bool,
        font: &VanillaFont,
        o: &ChatOptions,
        translate: &dyn Fn(&str) -> Option<String>,
        open: bool,
    ) {
        if id != 0 {
            self.delete_line(id);
        }
        let max = (o.width() as f32 / o.scale()).floor() as i32;
        // Each drawn line is a `ChatComponentText("")` whose siblings are
        // the pieces; drawing uses its `getFormattedText`: every non-empty
        // piece as its style's code, its text and a reset. The piece text
        // starts with the code too (stripped with chat colours off, unlike
        // the style's own code).
        let mut lines: Vec<(String, Vec<(String, Style)>)> = Vec::new();
        let mut line = String::new();
        let mut pieces = Vec::new();
        let mut used = 0;
        let colors = |s: String| chat_colours(o.settings, s);
        let mut parts = c.styled_parts(translate);
        let mut i = 0;
        while i < parts.len() {
            let (style, text) = parts[i].clone();
            let code = style.formatting_code();
            let piece = colors(code.clone() + &text);
            let mut width = font.string_width(&piece);
            let mut shown = piece.clone();
            let mut wrap = false;
            if used + width > max {
                let mut head = font.trim_to_width(&piece, max - used, false);
                let rest = (head.len() < piece.len()).then(|| piece[head.len()..].to_string());
                if let Some(mut rest) = rest.filter(|r| !r.is_empty()) {
                    // Break at the last space of what fits.
                    if let Some(sp) = head.rfind(' ')
                        && font.string_width(&piece[..sp]) > 0
                    {
                        head = piece[..sp].to_string();
                        rest = piece[sp..].to_string();
                    }
                    // Nothing fits on an empty line: vanilla would split
                    // the same text forever (no font is that wide, but
                    // stay safe).
                    if used == 0 && font.string_width(&head) == 0 {
                        head = piece.clone();
                    } else {
                        // The rest keeps the part's style.
                        parts.insert(i + 1, (style.clone(), rest));
                    }
                }
                width = font.string_width(&head);
                shown = head;
                wrap = true;
            }
            if used + width <= max || used == 0 {
                used += width;
                if !shown.is_empty() {
                    line.push_str(&code);
                    line.push_str(&shown);
                    line.push_str("\u{a7}r");
                }
                pieces.push((shown, style));
            } else {
                wrap = true;
            }
            if wrap {
                lines.push((std::mem::take(&mut line), std::mem::take(&mut pieces)));
                used = 0;
            }
            i += 1;
        }
        lines.push((line, pieces));
        let made = lines.len() as i32;
        for (text, pieces) in lines {
            self.drawn_lines.insert(
                0,
                ChatLine {
                    updated_counter: counter,
                    text,
                    id,
                    pieces,
                },
            );
            if open && self.scroll_pos > 0 {
                self.is_scrolled = true;
                self.scroll(1, o, open);
            }
        }
        let unlimited = o.unlimited();
        if !unlimited {
            self.drawn_lines.truncate(100);
        }
        if !refresh {
            self.chat_lines.insert(0, (counter, c.clone(), id));
            if !unlimited {
                self.chat_lines.truncate(100);
            }
        }
        // setNewLines
        self.new_lines = made - 1;
    }

    /// `func_146242_c`: remove the lines with an id.
    fn delete_line(&mut self, id: i32) {
        self.drawn_lines.retain(|l| l.id != id);
        if let Some(i) = self.chat_lines.iter().position(|l| l.2 == id) {
            self.chat_lines.remove(i);
        }
    }

    /// `func_146245_b`: wrap every message again (after a chat option or
    /// the Chat mod changed).
    pub fn refresh(
        &mut self,
        font: &VanillaFont,
        o: &ChatOptions,
        translate: &dyn Fn(&str) -> Option<String>,
    ) {
        self.drawn_lines.clear();
        self.reset_scroll();
        let lines = self.chat_lines.clone();
        for (counter, c, id) in lines.iter().rev() {
            self.add(c, *id, *counter, true, font, o, translate, false);
        }
    }

    /// `func_146231_a`: forget every line, and what was typed.
    pub fn clear(&mut self) {
        self.drawn_lines.clear();
        self.chat_lines.clear();
        self.sent_messages.clear();
    }

    /// `func_146239_a`: remember a typed line.
    pub fn add_to_sent(&mut self, s: &str) {
        if self.sent_messages.last().is_none_or(|l| l != s) {
            self.sent_messages.push(s.to_string());
        }
    }

    /// `resetScroll`
    pub fn reset_scroll(&mut self) {
        self.scroll_pos = 0;
        self.is_scrolled = false;
    }

    /// `func_146229_b`: scroll by `n` lines.
    pub fn scroll(&mut self, n: i32, o: &ChatOptions, open: bool) {
        self.scroll_pos += n;
        let size = self.drawn_lines.len() as i32;
        let lines = o.line_count(open);
        if self.scroll_pos > size - lines {
            self.scroll_pos = size - lines;
        }
        if self.scroll_pos <= 0 {
            self.scroll_pos = 0;
            self.is_scrolled = false;
        }
    }

    /// `func_146236_a`: the piece of a drawn line under the mouse while the
    /// chat is open, as appended to the line and with its style. `mouse` is
    /// LWJGL's (`Mouse.getX`, `Mouse.getY`: display pixels, y up from the
    /// bottom row), `display_h` the display's height and `master_scale`
    /// the Chat mod's `masterScale`, which only matters while it is on the
    /// HUD.
    pub fn piece_at(
        &self,
        mouse: (i32, i32),
        res: &super::ScaledResolution,
        display_h: i32,
        master_scale: f32,
        o: &ChatOptions,
        font: &VanillaFont,
    ) -> Option<&(String, Style)> {
        let sf = (res.scale_factor as i32).max(1);
        // Vanilla's corner: 2 units in, 28 up.
        let mut x = mouse.0 / sf - 2;
        let mut y = mouse.1 / sf - 28;
        if let Some(m) = o.chat_mod.filter(|m| m.enabled) {
            if m.render_hud {
                // The mod's corner, in its own scale.
                let p = m.scaled_points(res.width as i32, res.height as i32, master_scale, true);
                x = ((mouse.0 / sf) as f32 / master_scale - p[0]) as i32;
                y = ((mouse.1 / sf) as f32 / master_scale - (display_h / sf) as f32 / master_scale
                    + m.height
                    + p[1]) as i32;
            } else {
                y = (y as f32 - m.settings.float(cb_chat::CHAT_HEIGHT_FIX)) as i32;
            }
        }
        let scale = o.scale();
        let x = (x as f32 / scale).floor() as i32;
        let y = (y as f32 / scale).floor() as i32;
        if x < 0 || y < 0 {
            return None;
        }
        let shown = o.line_count(true).min(self.drawn_lines.len() as i32);
        let fh = font.font_height;
        if x > (o.width() as f32 / scale).floor() as i32 || y >= fh * shown + shown {
            return None;
        }
        let line = self
            .drawn_lines
            .get(usize::try_from(y / fh + self.scroll_pos).ok()?)?;
        let mut right = 0;
        line.pieces.iter().find(|(text, _)| {
            right += font.string_width(&chat_colours(o.settings, text.clone()));
            right > x
        })
    }

    /// `func_146230_a`: the lines of the last ten seconds, fading during
    /// the last second (all of them while the chat is open), at the
    /// current transform (`GuiIngame` moves it to `scaledHeight − 48`).
    /// Nothing while the Chat mod is hidden from the HUD and the chat is
    /// closed.
    pub fn draw(
        &self,
        l: &mut DrawList,
        font: &VanillaFont,
        o: &ChatOptions,
        update_counter: i32,
        open: bool,
    ) {
        // EnumChatVisibility.HIDDEN
        if o.settings.chat_visibility == 2 {
            return;
        }
        if o.chat_mod.is_some_and(|m| m.hidden_from_hud) && !open {
            return;
        }
        let max_lines = o.line_count(open);
        let total = self.drawn_lines.len() as i32;
        if total == 0 {
            return;
        }
        let opacity = o.settings.chat_opacity * 0.9 + 0.1;
        let scale = o.scale();
        let width = ceiling_float_int(o.width() as f32 / scale);
        l.push();
        l.translate(2.0, 20.0, 0.0);
        l.scale(scale, scale, 1.0);
        l.set_blend(Blend::Alpha);
        let mut shown = 0;
        let mut i = 0;
        while i + self.scroll_pos < total && i < max_lines {
            let line = &self.drawn_lines[(i + self.scroll_pos) as usize];
            let age = update_counter.wrapping_sub(line.updated_counter);
            if age < 200 || open {
                let alpha = (line_alpha(age, open) as f32 * opacity) as i32;
                shown += 1;
                if alpha > 3 {
                    let y = -i * 9;
                    l.rect(
                        0.0,
                        (y - 9) as f32,
                        width.wrapping_add(4) as f32,
                        y as f32,
                        ((alpha / 2) as u32) << 24,
                    );
                    let color = 0x00FF_FFFFu32.wrapping_add((alpha as u32) << 24);
                    font.draw_with_shadow(l, &line.text, 0.0, (y - 8) as f32, color);
                }
            }
            i += 1;
        }
        if open {
            self.draw_scrollbar(l, font.font_height, total, shown);
        }
        l.pop();
    }

    /// CheatBreaker's `drawCustomChat`: the chat as the Chat mod styles it,
    /// at the current transform (the mod's corner on the HUD, else
    /// vanilla's spot, moved by "Chat Height Position"). `smooth` is
    /// "Smooth Chat" (off for the editor's preview), `layout_editor` the
    /// HUD editor being the screen, `now_ms` the clock
    /// (`System.currentTimeMillis`) and `username` the session's, for the
    /// own-name highlight.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_custom(
        &mut self,
        l: &mut DrawList,
        font: &VanillaFont,
        o: &ChatOptions,
        update_counter: i32,
        smooth: bool,
        open: bool,
        layout_editor: bool,
        now_ms: i64,
        username: &str,
    ) {
        let Some(m) = o.chat_mod else {
            return;
        };
        // EnumChatVisibility.HIDDEN
        if o.settings.chat_visibility == 2 {
            return;
        }
        // Hidden from the HUD ("Temp Toggle HUD Keybind"): nothing while
        // the chat is closed, but in the HUD editor.
        let shown_in_editor = !m.render_hud || !layout_editor;
        if m.hidden_from_hud && !open && shown_in_editor {
            return;
        }
        let s = &m.settings;
        let max_lines = o.line_count(open);
        let total = self.drawn_lines.len() as i32;
        let opacity =
            o.settings.chat_opacity * s.float(cb_chat::MASTER_OPACITY) / 100.0 * 0.9 + 0.1;
        let diff = now_ms - self.prev_millis;
        self.prev_millis = now_ms;
        // updatePercentage
        if self.percent_complete < 1.0 {
            self.percent_complete +=
                0.001 * s.float(cb_chat::SMOOTH_CHAT_SPEED) / 2.0 * diff as f32;
        }
        self.percent_complete = java_clamp(self.percent_complete, 0.0, 1.0);
        let t = self.percent_complete - 1.0;
        self.animation_percent = java_clamp(1.0 - t * t * t * t, 0.0, 1.0);
        if total <= 0 {
            return;
        }
        let scale = o.scale();
        let width = ceiling_float_int(o.width() as f32 / scale);
        l.push();
        let mut y = if m.render_hud {
            m.height
        } else {
            20.0 - s.float(cb_chat::CHAT_HEIGHT_FIX)
        };
        // The newest lines slide up into place.
        if smooth && !self.is_scrolled {
            y += (9.0 - 9.0 * self.animation_percent) * scale;
        }
        l.translate(if m.render_hud { 0.0 } else { 2.0 }, y, 0.0);
        l.scale(scale, scale, 1.0);
        let background = match s.str(cb_chat::SHOW_BACKGROUND) {
            "ON" => true,
            "While Typing" => open,
            _ => false,
        };
        let background_color = s.color(cb_chat::BACKGROUND_COLOR) as u32;
        let full = s.str(cb_chat::BACKGROUND_WIDTH) == "Full";
        let strip = s.bool(cb_chat::STRIP_COLORS);
        let text_color = s.color(cb_chat::TEXT_COLOR) as u32;
        let text_opacity = s.float(cb_chat::TEXT_OPACITY);
        let shadow = s.bool(cb_chat::TEXT_SHADOW);
        let mut shown = 0;
        let mut i = 0;
        while i + self.scroll_pos < total && i < max_lines {
            // lineBeingDrawn
            let index = i + self.scroll_pos;
            let line = &self.drawn_lines[index as usize];
            let age = update_counter.wrapping_sub(line.updated_counter);
            if age < 200 || open {
                let alpha = (line_alpha(age, open) as f32 * opacity) as i32;
                shown += 1;
                if alpha > 3 {
                    let top = -i * 9;
                    if background {
                        let a = (((background_color >> 24) & 255) as f32 * (alpha as f32 / 255.0))
                            as u32;
                        let w = if full {
                            width.wrapping_add(4)
                        } else {
                            font.string_width(&line.text)
                        };
                        let color = self.background_opacity(
                            (a.min(255) << 24) | (background_color & 0xFF_FFFF),
                            smooth,
                            index,
                        );
                        l.set_blend(Blend::Alpha);
                        l.rect(0.0, (top - 9) as f32, w as f32, top as f32, color);
                    }
                    let text = cb_chat::highlight_name(s, &line.text, username);
                    let text = if strip {
                        crate::cb::mods::strip_color(&text)
                    } else {
                        text
                    };
                    let color = if strip {
                        text_color
                    } else {
                        0x00FF_FFFFu32.wrapping_add((alpha as u32) << 24)
                    };
                    let color = self.text_opacity(color, smooth, index, text_opacity);
                    l.set_blend(Blend::Alpha);
                    font.draw_to(l, &text, 0.0, (top - 8) as f32, color, shadow);
                    l.set_alpha_test(false);
                }
            }
            i += 1;
        }
        if open {
            l.set_blend(Blend::Alpha);
            self.draw_scrollbar(l, font.font_height, total, shown);
        }
        l.pop();
    }

    /// `modifyTextOpacity`: the colour's alpha times "Text Opacity", and
    /// with Smooth Chat the newest message's lines fading in.
    fn text_opacity(&self, original: u32, smooth: bool, line: i32, text_opacity: f32) -> u32 {
        let a = ((original >> 24) & 0xFF) as f32;
        if smooth && line <= self.new_lines {
            let a = (a * self.animation_percent * text_opacity / 100.0) as i32;
            return (original & 0xFF_FFFF) | ((a as u32) << 24);
        }
        // new Color(r, g, b, a).getRGB()
        let a = ((a * text_opacity / 100.0) as i32).clamp(0, 255) as u32;
        (a << 24) | (original & 0xFF_FFFF)
    }

    /// `modifyBackgroundOpacity`: with Smooth Chat the newest message's
    /// backgrounds fade in.
    fn background_opacity(&self, original: u32, smooth: bool, line: i32) -> u32 {
        if smooth && line <= self.new_lines {
            let a = (((original >> 24) & 0xFF) as f32 * self.animation_percent) as i32;
            return (original & 0xFF_FFFF) | ((a as u32) << 24);
        }
        original
    }

    /// The open chat's scroll bar, left of the lines: `total` lines in
    /// all, `shown` of them drawn.
    fn draw_scrollbar(&self, l: &mut DrawList, fh: i32, total: i32, shown: i32) {
        l.translate(-3.0, 0.0, 0.0);
        let all = total * fh + total;
        let visible = shown * fh + shown;
        let top = self.scroll_pos * visible / total;
        let bar = visible * visible / all;
        if all != visible {
            let a: u32 = if top > 0 { 170 } else { 96 };
            let color = if self.is_scrolled {
                13_382_451
            } else {
                3_355_562
            };
            l.rect(
                0.0,
                -top as f32,
                2.0,
                (-top - bar) as f32,
                color + (a << 24),
            );
            l.rect(
                2.0,
                -top as f32,
                1.0,
                (-top - bar) as f32,
                13_421_772 + (a << 24),
            );
        }
    }
}

/// `GuiChat`
pub struct GuiChat {
    /// `field_146409_v`: the text it opens with ("/" for the command key).
    initial: String,
    /// `field_146411_u`: the link waiting on the prompt.
    url: Option<String>,
    field: TextField,
    /// `field_146416_h`: the history entry shown.
    history_index: usize,
    /// `field_146410_g`: what was typed before browsing the history.
    typed: String,
    /// `field_146414_r`: completions were asked for and not yet answered.
    waiting: bool,
    /// `field_146417_i`: Tab steps through `completions`.
    cycling: bool,
    /// `field_146412_t`
    completions: Vec<String>,
    /// `field_146413_s`: the completion Tab writes next.
    completion: usize,
    view: View,
    opened: bool,
}

impl GuiChat {
    pub fn new(initial: &str) -> Self {
        GuiChat {
            initial: initial.to_string(),
            url: None,
            field: TextField::new(0, 0, 0, 0),
            history_index: 0,
            typed: String::new(),
            waiting: false,
            cycling: false,
            completions: Vec::new(),
            completion: 0,
            view: View::default(),
            opened: false,
        }
    }

    /// `func_146402_a`: step through the sent history.
    fn history(&mut self, ctx: &mut Ctx, step: i32) {
        let Some(chat) = ctx.chat.as_deref() else {
            return;
        };
        let n = chat.sent_messages.len();
        let i = (self.history_index as i32 + step).clamp(0, n as i32) as usize;
        if i == self.history_index {
            return;
        }
        if i == n {
            self.history_index = n;
            let typed = self.typed.clone();
            self.field.set_text(&typed);
        } else {
            if self.history_index == n {
                self.typed = self.field.text.clone();
            }
            let s = chat.sent_messages[i].clone();
            self.field.set_text(&s);
            self.history_index = i;
        }
    }

    /// `func_146404_p_`: Tab. The first press asks the server to complete
    /// the text before the cursor; while cycling, each press puts the next
    /// completion in place of the word at the cursor, listing them all in
    /// the chat when there are several.
    fn autocomplete(&mut self, ctx: &mut Ctx) {
        let start = self.field.word_start();
        if self.cycling {
            self.field
                .delete_from_cursor(start as i32 - self.field.cursor() as i32);
            if self.completion >= self.completions.len() {
                self.completion = 0;
            }
        } else {
            self.completions.clear();
            self.completion = 0;
            let before: String = self.field.text.chars().take(self.field.cursor()).collect();
            // func_146405_a
            if !before.is_empty()
                && let Some(p) = ctx.player.as_deref_mut()
            {
                p.tab_complete = Some(before);
                self.waiting = true;
            }
            if self.completions.is_empty() {
                return;
            }
            self.cycling = true;
            self.field
                .delete_from_cursor(start as i32 - self.field.cursor() as i32);
        }
        if self.completions.len() > 1 {
            // printChatMessageWithOptionalDeletion(..., 1): the list
            // replaces the last one.
            let list = Component::text(self.completions.join(", "));
            let o = ChatOptions::new(&*ctx.settings, &*ctx.cb);
            let i18n = ctx.i18n;
            if let Some(chat) = ctx.chat.as_deref_mut() {
                chat.print(
                    &list,
                    1,
                    ctx.update_counter,
                    &ctx.fonts.vanilla,
                    &o,
                    &|k| i18n.template(k),
                    true,
                );
            }
        }
        let next = self.completions[self.completion].clone();
        self.completion += 1;
        self.field.write(&next);
    }

    /// `func_146403_a`: remember and send a line.
    fn send(ctx: &mut Ctx, text: &str) {
        if let Some(chat) = ctx.chat.as_deref_mut() {
            chat.add_to_sent(text);
        }
        if let Some(p) = ctx.player.as_deref_mut() {
            p.sent_chat.push(text.to_string());
        }
    }

    /// `mouseClicked` on a piece of the chat with a click event
    /// (`gameSettings.chatLinks`): with shift the piece's text goes into
    /// the field, else the event runs. `None` when the mouse is over no
    /// such piece, and the field takes the click.
    fn click_link(&mut self, ctx: &mut Ctx, mouse: (f32, f32)) -> Option<Action> {
        let (text, event) = {
            let (text, style) = piece_under(ctx, mouse)?;
            (text.clone(), style.click.clone()?)
        };
        if ctx.shift {
            // func_146191_b
            self.field.write(&text);
            return Some(Action::None);
        }
        match event.action {
            ClickAction::OpenUrl => match check_link(&event.value) {
                Ok(()) if ctx.settings.chat_links_prompt => {
                    self.url = Some(event.value.clone());
                    // displayGuiScreen closes this screen (onGuiClosed)
                    // while the prompt is up.
                    if let Some(chat) = ctx.chat.as_deref_mut() {
                        chat.reset_scroll();
                    }
                    let prompt = ConfirmOpenLink::new(ctx, &event.value, 0);
                    return Some(Action::Open(Box::new(prompt)));
                }
                Ok(()) => browse(&event.value),
                Err(e) => tracing::error!("Can't open url for {event:?}: {e}"),
            },
            ClickAction::OpenFile => {
                // new File(value).toURI()
                let path = std::path::absolute(&event.value)
                    .unwrap_or_else(|_| std::path::PathBuf::from(&event.value));
                browse(&path.to_string_lossy());
            }
            ClickAction::SuggestCommand => self.field.set_text(&event.value),
            ClickAction::RunCommand => Self::send(ctx, &event.value),
            // CheatBreaker's screenshot message's "[Copy]".
            ClickAction::CopyScreenshot => {
                if !crate::screenshot::copy(ctx.game_dir, &event.value) {
                    tracing::warn!("could not copy the screenshot {}", event.value);
                }
            }
            // "[Upload]" (to imgur) is not ported, and never offered.
            _ => tracing::error!("Don't know how to handle {event:?}"),
        }
        Some(Action::None)
    }
}

/// `ingameGUI.getChatGUI().func_146245_b()` from a screen: every message
/// wrapped again to the chat's sizes.
pub fn refresh_chat(ctx: &mut Ctx) {
    let o = ChatOptions::new(&*ctx.settings, &*ctx.cb);
    let (fonts, i18n) = (ctx.fonts, ctx.i18n);
    if let Some(chat) = ctx.chat.as_deref_mut() {
        chat.refresh(&fonts.vanilla, &o, &|k| i18n.template(k));
    }
}

/// `Mouse.getX` / `Mouse.getY`: the cursor in display pixels, y counted up
/// from the bottom row.
fn lwjgl_mouse(ctx: &Ctx, mouse: (f32, f32)) -> (i32, i32) {
    (
        mouse.0.max(0.0) as i32,
        ctx.display.1 as i32 - mouse.1.max(0.0) as i32 - 1,
    )
}

/// `getChatGUI().func_146236_a(Mouse.getX(), Mouse.getY())`: the piece of
/// the chat under the mouse.
fn piece_under<'c>(ctx: &'c Ctx, mouse: (f32, f32)) -> Option<&'c (String, Style)> {
    let chat = ctx.chat.as_deref()?;
    let res = ctx.resolution();
    let o = ChatOptions::new(&*ctx.settings, &*ctx.cb);
    let sf = ctx
        .cb
        .scale_factor(ctx.settings.gui_scale, res.scale_factor);
    let master_scale = o
        .chat_mod
        .map_or(1.0, |m| m.master_scale(&ctx.cb.global, sf));
    chat.piece_at(
        lwjgl_mouse(ctx, mouse),
        &res,
        ctx.display.1 as i32,
        master_scale,
        &o,
        &ctx.fonts.vanilla,
    )
}

/// `GuiChat.drawScreen`'s tooltip for the piece of the chat under the
/// mouse: a SHOW_TEXT hover's formatted text, a line per "\n".
/// SHOW_ITEM (`JsonToNBT`, then the item's tooltip) and SHOW_ACHIEVEMENT
/// (`StatList`) are not ported yet and show nothing.
fn hover_lines(ctx: &Ctx, mouse: (f32, f32)) -> Option<Vec<String>> {
    let (_, style) = piece_under(ctx, mouse)?;
    let hover = style.hover.as_ref()?;
    match hover.action {
        HoverAction::ShowText => {
            let text = hover.value.formatted_text(&|k| ctx.i18n.template(k));
            Some(text.split('\n').map(str::to_string).collect())
        }
        HoverAction::ShowItem | HoverAction::ShowAchievement => None,
    }
}

/// `field_152175_f`: the schemes a chat link may have.
const LINK_SCHEMES: [&str; 2] = ["http", "https"];

/// `new URI(value)` and the scheme check before a chat link opens: the
/// characters `java.net.URI` takes (RFC 2396: no spaces, quotes, angle or
/// curly brackets, and `%` only before two hex digits), and an http or
/// https scheme. A link without a scheme would crash Java's client
/// (`getScheme()` is null); it is refused here like any bad link.
fn check_link(value: &str) -> Result<(), String> {
    let chars: Vec<char> = value.chars().collect();
    let scheme_end = value.find(':');
    // Brackets belong to an IPv6 host, inside the authority.
    let authority = scheme_end
        .map(|e| e + 1)
        .filter(|&s| value[s..].starts_with("//"))
        .map(|s| {
            let start = value[..s + 2].chars().count();
            let len = value[s + 2..]
                .find(['/', '?', '#'])
                .map_or(value[s + 2..].chars().count(), |n| {
                    value[s + 2..s + 2 + n].chars().count()
                });
            start..start + len
        });
    let mut hashes = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let ok = match c {
            '%' => {
                let hex = |j: usize| chars.get(j).is_some_and(|c| c.is_ascii_hexdigit());
                if !(hex(i + 1) && hex(i + 2)) {
                    return Err(format!("Malformed escape pair at index {i}: {value}"));
                }
                i += 3;
                continue;
            }
            '#' => {
                hashes += 1;
                hashes == 1
            }
            '[' | ']' => authority.as_ref().is_some_and(|a| a.contains(&i)),
            c if c.is_ascii_alphanumeric() => true,
            c if "-_.!~*'();/?:@&=+$,".contains(c) => true,
            // RFC 2396's "other": any other character outside ASCII, but
            // not a control or a space.
            c => !c.is_ascii() && !c.is_control() && !c.is_whitespace(),
        };
        if !ok {
            return Err(format!("Illegal character at index {i}: {value}"));
        }
        i += 1;
    }
    let scheme = scheme_end.map(|e| &value[..e]).filter(|s| {
        s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    let Some(scheme) = scheme else {
        return Err(format!("No scheme: {value}"));
    };
    let rest = &value[scheme.len() + 1..];
    if rest.is_empty() {
        return Err(format!(
            "Expected scheme-specific part at index {}: {value}",
            scheme.len() + 1
        ));
    }
    if rest == "//" {
        return Err(format!(
            "Expected authority at index {}: {value}",
            scheme.len() + 3
        ));
    }
    let scheme = scheme.to_lowercase();
    if !LINK_SCHEMES.contains(&scheme.as_str()) {
        return Err(format!("Unsupported protocol: {scheme}"));
    }
    Ok(())
}

/// `func_146407_a`: `Desktop.browse`, the desktop's handler for a link
/// (the browser) or a file.
fn browse(target: &str) {
    let result = if cfg!(windows) {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", target])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("/usr/bin/open")
            .arg(target)
            .spawn()
    } else {
        std::process::Command::new("xdg-open").arg(target).spawn()
    };
    if let Err(e) = result {
        tracing::error!("Couldn't open link: {e}");
    }
}

/// `GuiConfirmOpenLink` (a `GuiYesNo`) for an untrusted link: open it,
/// copy it, or leave it.
pub struct ConfirmOpenLink {
    view: View,
    title: String,
    url: String,
    warning: String,
    /// The yes, copy and no labels.
    labels: [String; 3],
    id: i32,
    buttons: Vec<Button>,
}

impl ConfirmOpenLink {
    /// `new GuiConfirmOpenLink(parent, url, id, false)`.
    pub fn new(ctx: &Ctx, url: &str, id: i32) -> Self {
        ConfirmOpenLink {
            view: View::default(),
            title: ctx.tr("chat.link.confirm"),
            url: url.to_string(),
            warning: ctx.tr("chat.link.warning"),
            labels: [ctx.tr("gui.yes"), ctx.tr("chat.copy"), ctx.tr("gui.no")],
            id,
            buttons: Vec::new(),
        }
    }
}

impl Screen for ConfirmOpenLink {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let [yes, copy, no] = self.labels.clone();
        self.buttons = vec![
            Button::new(0, w / 2 - 155, h / 6 + 96, 100, 20, yes),
            Button::new(2, w / 2 - 50, h / 6 + 96, 100, 20, copy),
            Button::new(1, w / 2 + 55, h / 6 + 96, 100, 20, no),
        ];
    }

    /// `GuiYesNo.drawScreen`, then the warning.
    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        let font = &ctx.fonts.vanilla;
        font.draw_centered(&mut l, &self.title, w / 2, 70, 0xFFFFFF);
        font.draw_centered(&mut l, &self.url, w / 2, 90, 0xFFFFFF);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &self.warning, w / 2, 110, 16_764_108);
        super::cb_menu::merge(&mut ui.list, l);
    }

    /// `actionPerformed`: "Copy" puts the link on the clipboard; every
    /// button then answers (yes only for "Yes").
    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(id) => {
                if id == 2 {
                    crate::clipboard::set(&self.url);
                }
                Action::Confirm(id == 0, self.id)
            }
            None => Action::None,
        }
    }
}

impl Screen for GuiChat {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        // initGui runs again on a resize; keep what was typed.
        let text = if self.opened {
            self.field.text.clone()
        } else {
            self.history_index = ctx.chat.as_deref().map_or(0, |c| c.sent_messages.len());
            self.initial.clone()
        };
        self.opened = true;
        self.field = TextField::new(4, h - 12, w - 4, 12);
        self.field.max_length = 100;
        self.field.background = false;
        self.field.focused = true;
        self.field.set_text(&text);
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.field.tick();
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let mut l: DrawList = self.view.list(ctx);
        let (w, h) = (self.view.width as f32, self.view.height as f32);
        // The field's background, in the Chat mod's "Background Color"
        // (whose default is vanilla's), unless the mod is on without
        // "Show Input Field Background".
        let background = ctx
            .cb
            .module(crate::cb::mods::CHAT)
            .map_or(Some(0x8000_0000), |m| {
                (!m.enabled || m.settings.bool(cb_chat::INPUT_FIELD_BACKGROUND))
                    .then(|| m.settings.color(cb_chat::BACKGROUND_COLOR) as u32)
            });
        if let Some(color) = background {
            l.set_blend(Blend::Alpha);
            l.rect(2.0, h - 14.0, w - 2.0, h - 2.0, color);
        }
        self.field.draw(&mut l, &ctx.fonts.vanilla);
        if let Some(lines) = hover_lines(ctx, mouse) {
            let (mx, my) = self.view.mouse(ctx, mouse);
            let (w, h) = (self.view.width, self.view.height);
            draw_hovering_text(&mut l, &ctx.fonts.vanilla, &lines, mx, my, w, h);
        }
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button == 0
            && ctx.settings.chat_links
            && let Some(action) = self.click_link(ctx, mouse)
        {
            return action;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        self.field.mouse_clicked(&ctx.fonts.vanilla, mx, my);
        // setCanLoseFocus(false)
        self.field.focused = true;
        Action::None
    }

    fn mouse_scrolled(&mut self, ctx: &mut Ctx, delta: f32) {
        let mut n = delta.signum() as i32;
        if n == 0 {
            return;
        }
        if !ctx.shift {
            n *= 7;
        }
        let o = ChatOptions::new(&*ctx.settings, &*ctx.cb);
        if let Some(chat) = ctx.chat.as_deref_mut() {
            chat.scroll(n, &o, true);
        }
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        self.waiting = false;
        if key == Key::Tab {
            self.autocomplete(ctx);
            return Action::None;
        }
        self.cycling = false;
        match key {
            Key::Escape => Action::CloseAll,
            Key::Enter => {
                let text = self.field.text.trim().to_string();
                if !text.is_empty() {
                    Self::send(ctx, &text);
                }
                Action::CloseAll
            }
            Key::Up => {
                self.history(ctx, -1);
                Action::None
            }
            Key::Down => {
                self.history(ctx, 1);
                Action::None
            }
            _ => {
                // Page Up / Page Down scroll a screenful.
                let page = match ctx.key_code {
                    201 => Some(1),
                    209 => Some(-1),
                    _ => None,
                };
                if let Some(dir) = page {
                    let o = ChatOptions::new(&*ctx.settings, &*ctx.cb);
                    if let Some(chat) = ctx.chat.as_deref_mut() {
                        let n = o.line_count(true) - 1;
                        chat.scroll(dir * n, &o, true);
                    }
                } else {
                    self.field.key(ctx, key, ch);
                }
                Action::None
            }
        }
    }

    fn pauses_game(&self) -> bool {
        false
    }

    fn removed(&mut self, ctx: &mut Ctx) {
        if let Some(chat) = ctx.chat.as_deref_mut() {
            chat.reset_scroll();
        }
    }

    /// `confirmClicked` from the link prompt: the link opens on yes, then
    /// `displayGuiScreen(this)`, whose `initGui` starts the field over
    /// from the text the chat was opened with.
    fn confirm(&mut self, _ctx: &mut Ctx, result: bool, id: i32) -> Action {
        if id == 0 {
            if result && let Some(url) = &self.url {
                browse(url);
            }
            self.url = None;
            self.opened = false;
        }
        Action::None
    }

    /// `func_146406_a`: the server's completions. When they share a
    /// longer start than the word typed, that start replaces the word;
    /// otherwise Tab steps through them, starting now.
    fn tab_completions(&mut self, ctx: &mut Ctx, matches: &[String]) {
        if !self.waiting {
            return;
        }
        self.cycling = false;
        self.completions = matches.iter().filter(|m| !m.is_empty()).cloned().collect();
        let start = self.field.word_start();
        let word: String = self.field.text.chars().skip(start).collect();
        let prefix = common_prefix(matches);
        if !prefix.is_empty() && word.to_lowercase() != prefix.to_lowercase() {
            self.field
                .delete_from_cursor(start as i32 - self.field.cursor() as i32);
            self.field.write(&prefix);
        } else if !self.completions.is_empty() {
            self.cycling = true;
            self.autocomplete(ctx);
        }
    }

    fn is_chat(&self) -> bool {
        true
    }
}

/// `StringUtils.getCommonPrefix`: the start all of `strings` share.
fn common_prefix(strings: &[String]) -> String {
    let Some(first) = strings.first() else {
        return String::new();
    };
    let mut len = first.chars().count();
    for s in &strings[1..] {
        len = first
            .chars()
            .zip(s.chars())
            .take(len)
            .take_while(|(a, b)| a == b)
            .count();
    }
    first.chars().take(len).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_common_prefix_is_what_every_match_starts_with() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(common_prefix(&s(&["Notch", "Nox", "NoName"])), "No");
        assert_eq!(common_prefix(&s(&["/help"])), "/help");
        assert_eq!(common_prefix(&s(&["abc", "xyz"])), "");
        assert_eq!(common_prefix(&[]), "");
    }

    #[test]
    fn formatting_codes_are_stripped() {
        assert_eq!(
            strip_formatting("\u{a7}cRed \u{a7}lbold\u{a7}r."),
            "Red bold."
        );
        assert_eq!(strip_formatting("100\u{a7}"), "100\u{a7}");
    }

    #[test]
    fn scrolling_stays_within_the_lines() {
        let settings = GameSettings::default();
        let mut chat = GuiNewChat::default();
        for i in 0..30 {
            chat.drawn_lines.insert(
                0,
                ChatLine {
                    updated_counter: i,
                    text: format!("line {i}"),
                    id: 0,
                    pieces: Vec::new(),
                },
            );
        }
        // 180 px focused: 20 lines.
        let o = ChatOptions {
            settings: &settings,
            chat_mod: None,
        };
        chat.scroll(100, &o, true);
        assert_eq!(chat.scroll_pos, 10);
        chat.scroll(-100, &o, true);
        assert_eq!(chat.scroll_pos, 0);
        assert!(!chat.is_scrolled);
    }

    #[test]
    fn links_are_checked_as_java_reads_them() {
        assert!(check_link("https://www.cheatbreaker.com").is_ok());
        assert!(check_link("HTTP://example.com/a?b=c#d").is_ok());
        assert!(check_link("http://[::1]:80/x").is_ok());
        assert!(check_link("http://example.com/%41").is_ok());
        assert!(
            check_link("ftp://example.com").is_err(),
            "unsupported scheme"
        );
        assert!(check_link("www.example.com").is_err(), "no scheme");
        assert!(check_link("http://exa mple.com").is_err());
        assert!(check_link("http://example.com/\"a\"").is_err());
        assert!(check_link("http://example.com/%4").is_err());
        assert!(check_link("http://example.com/[x]").is_err());
        assert!(check_link("http:").is_err());
        assert!(check_link("http://").is_err());
        assert!(check_link("file:///C:/x").is_err());
    }

    #[test]
    fn the_piece_under_the_mouse_carries_its_click() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        let settings = GameSettings::default();
        let c = Component::from_json_str(
            r#"["Click ",{"text":"here","clickEvent":{"action":"run_command","value":"/spawn"}}]"#,
        )
        .unwrap();
        let mut chat = GuiNewChat::default();
        let o = ChatOptions {
            settings: &settings,
            chat_mod: None,
        };
        chat.print(&c, 0, 0, &font, &o, &|_| None, true);
        let line = &chat.drawn_lines[0];
        assert_eq!(line.text, "Click \u{a7}rhere\u{a7}r");
        assert_eq!(line.pieces.len(), 2);
        // GUI scale 2: the bottom line spans 28..37 units up, from 2 in.
        let click = font.string_width("Click ");
        let res = super::super::ScaledResolution::new(854, 480, 2, false);
        let at = |x: i32, y: i32| chat.piece_at((x * 2, y * 2), &res, 480, 1.0, &o, &font);
        assert_eq!(at(2, 28).map(|p| p.0.as_str()), Some("Click "));
        assert_eq!(at(2 + click - 1, 28).map(|p| p.0.as_str()), Some("Click "));
        let here = at(2 + click, 30).unwrap();
        assert_eq!(here.0, "here");
        assert_eq!(
            here.1.click.as_ref().map(|e| (e.action, e.value.as_str())),
            Some((ClickAction::RunCommand, "/spawn"))
        );
        assert!(at(2 + click + 100, 28).is_none(), "past the text");
        assert!(at(1, 28).is_none(), "left of the chat");
        assert!(at(2, 27).is_none(), "below the chat");
        // A line is nine units high; above the drawn lines nothing is hit.
        assert!(at(2, 36).is_some());
        assert!(at(2, 37).is_none());
        assert!(at(2, 38).is_none());
    }

    /// One line, "Click here", its second word running /spawn.
    fn clickable(font: &VanillaFont, o: &ChatOptions) -> GuiNewChat {
        let c = Component::from_json_str(
            r#"["Click ",{"text":"here","clickEvent":{"action":"run_command","value":"/spawn"}}]"#,
        )
        .unwrap();
        let mut chat = GuiNewChat::default();
        chat.print(&c, 0, 0, font, o, &|_| None, true);
        chat
    }

    #[test]
    fn the_chat_mod_moves_what_the_mouse_finds() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        let settings = GameSettings::default();
        let mut m = cb_chat::module();
        m.enabled = true;
        let res = super::super::ScaledResolution::new(854, 480, 2, false);
        // `Mouse` coordinates of a point in GUI units from the top left.
        let mouse = |x: i32, y: i32| (x * 2, 480 - y * 2 - 1);
        let click = font.string_width("Click ");
        // Off the HUD: vanilla's spot, 10 units higher.
        m.render_hud = false;
        m.settings.get_mut(cb_chat::CHAT_HEIGHT_FIX).value = 10.0f32.into();
        let o = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        let chat = clickable(&font, &o);
        let word = |x: i32, y: i32, o: &ChatOptions| {
            chat.piece_at(mouse(x, y), &res, 480, 1.0, o, &font)
                .map(|p| p.0.clone())
        };
        // The bottom row of the line: 240 − 28 − 10 − 1.
        assert_eq!(word(2 + click, 201, &o).as_deref(), Some("here"));
        assert_eq!(word(2 + click, 202, &o), None);
        // On the HUD, moved to (10, -50) from the bottom-left corner, one
        // line high: its corner is at (12, 240 − 9 − 2 − 50).
        m.settings.get_mut(cb_chat::CHAT_HEIGHT_FIX).value = 0.0f32.into();
        m.render_hud = true;
        m.set_dimensions(324.0, 9.0);
        m.set_translations(10.0, -50.0);
        let o = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        assert_eq!(word(13, 187, &o).as_deref(), Some("Click "));
        assert_eq!(word(12 + click, 179, &o).as_deref(), Some("here"));
        assert_eq!(word(13, 188, &o), None, "below the mod");
        assert_eq!(word(11, 187, &o), None, "left of the mod");
        // The mod's own width bounds it: 40 px.
        m.settings.get_mut(cb_chat::WIDTH).value = 40.into();
        let o = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        assert_eq!(word(12 + 41, 187, &o), None);
    }

    #[test]
    fn the_chat_mod_sizes_the_chat_on_the_hud() {
        let settings = GameSettings::default();
        let mut m = cb_chat::module();
        let vanilla = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        assert_eq!((vanilla.width(), vanilla.height(false)), (320, 90));
        m.settings.get_mut(cb_chat::WIDTH).value = 200.into();
        m.settings.get_mut(cb_chat::FOCUSED_HEIGHT).value = 99.into();
        m.settings.get_mut(cb_chat::TEXT_SCALE).value = 50.0f32.into();
        // Off: the options decide.
        let o = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        assert_eq!((o.width(), o.height(true), o.scale()), (320, 180, 1.0));
        m.enabled = true;
        let o = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        assert_eq!((o.width(), o.height(true), o.scale()), (200, 99, 0.5));
        assert_eq!(o.line_count(true), 11);
        // Hidden from the HUD, it leaves the sizes to the options.
        m.render_hud = false;
        let o = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        assert_eq!((o.width(), o.line_count(true)), (320, 20));
    }

    #[test]
    fn unlimited_chat_keeps_every_line_even_with_the_mod_off() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        let settings = GameSettings::default();
        let mut m = cb_chat::module();
        let fill = |m: &Module| {
            let o = ChatOptions {
                settings: &settings,
                chat_mod: Some(m),
            };
            let mut chat = GuiNewChat::default();
            for i in 0..150 {
                chat.print(
                    &Component::text(format!("{i}")),
                    0,
                    0,
                    &font,
                    &o,
                    &|_| None,
                    false,
                );
            }
            (chat.drawn_lines.len(), chat.chat_lines.len())
        };
        assert_eq!(fill(&m), (100, 100));
        m.settings.get_mut(cb_chat::UNLIMITED_CHAT).value = true.into();
        assert!(!m.enabled);
        assert_eq!(fill(&m), (150, 150));
    }

    #[test]
    fn smooth_chat_eases_the_newest_message_in() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        let settings = GameSettings::default();
        let mut m = cb_chat::module();
        m.enabled = true;
        m.render_hud = false;
        let o = ChatOptions {
            settings: &settings,
            chat_mod: Some(&m),
        };
        let mut chat = GuiNewChat::default();
        let long = "word ".repeat(80);
        chat.print(&Component::text(long), 0, 0, &font, &o, &|_| None, false);
        let lines = chat.drawn_lines.len() as i32;
        assert!(lines > 1);
        assert_eq!(chat.new_lines, lines - 1);
        let mut l = DrawList::new(854, 480, 427.0, 240.0);
        chat.prev_millis = 1_000;
        chat.draw_custom(&mut l, &font, &o, 0, true, false, false, 1_100, "Steve");
        // 0.001 × 8 / 2 × 100 ms.
        assert!((chat.percent_complete - 0.4).abs() < 1e-6);
        let t: f32 = 0.4 - 1.0;
        assert!((chat.animation_percent - (1.0 - t * t * t * t)).abs() < 1e-6);
        // The newest lines fade with it; older ones only by Text Opacity.
        let faded = chat.text_opacity(0xFFFF_FFFF, true, 0, 50.0);
        assert_eq!(
            faded >> 24,
            (255.0 * chat.animation_percent * 50.0 / 100.0) as u32
        );
        assert_eq!(chat.text_opacity(0xFFFF_FFFF, true, lines, 50.0) >> 24, 127);
        assert_eq!(chat.text_opacity(0xFFFF_FFFF, false, 0, 50.0) >> 24, 127);
        assert_eq!(chat.background_opacity(0x80FF_FFFF, false, 0), 0x80FF_FFFF);
        chat.draw_custom(&mut l, &font, &o, 0, true, false, false, 100_000, "Steve");
        assert_eq!((chat.percent_complete, chat.animation_percent), (1.0, 1.0));
        // A new message starts it over.
        chat.print(&Component::text("hi"), 0, 0, &font, &o, &|_| None, false);
        assert_eq!((chat.percent_complete, chat.new_lines), (0.0, 0));
    }

    #[test]
    fn java_float_helpers() {
        assert_eq!(ceiling_float_int(2.5), 3);
        assert_eq!(ceiling_float_int(3.0), 3);
        assert_eq!(
            ceiling_float_int(f32::INFINITY),
            i32::MIN,
            "overflows as Java's"
        );
        assert_eq!(java_clamp(1.5, 0.0, 1.0), 1.0);
        assert_eq!(java_clamp(-0.5, 0.0, 1.0), 0.0);
        assert_eq!(line_alpha(0, false), 255);
        assert_eq!(line_alpha(200, false), 0);
        assert_eq!(line_alpha(190, false), 63);
        assert_eq!(line_alpha(500, true), 255);
    }
}
