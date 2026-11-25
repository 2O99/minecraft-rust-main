//! The editor's Mods panel: `ui.element.module.ModulePreviewContainer`,
//! a grid of every mod, and its cells, `ModulePreviewElement`: the mod's
//! preview, its name and its "Enable" / "Add to HUD" / "Options" buttons.

use super::element::{Bounds, ButtonElement, ElemCtx, Element, FontId, Scroll, ScrollPanel, theme};
use super::place::ModulePlaceGui;
use super::{Panel, Request};
use crate::cb::mods::{
    ARMOR_STATUS, BLOCK_OVERLAY, BOSS_BAR, CHAT, COOLDOWNS, CROSSHAIR, DIRECTION_HUD,
    ENCHANTMENT_GLINT, HIT_COLOR, MINIMAP, NAMETAG, NOTIFICATIONS, PACK_TWEAKS, PLAYER_LIST,
    POTION_EFFECTS, SCOREBOARD,
};
use crate::cb::module::{Module, Preview};
use crate::cb::setting::{SettingType, Value};
use crate::cb::{Cb, Owner, global};
use crate::gui::fade::jc;
use crate::gui::render_util::{box_with_outline, render_icon_rect, rounded_rect};
use mc_render::DrawList;

/// `Keyboard.KEY_LSHIFT`.
const KEY_LSHIFT: i32 = 42;
/// Java's `-1`.
const WHITE: u32 = 0xFFFF_FFFF;
const PRESS: &str = "gui.button.press";

/// `GlobalSettings.compactMode` ("Mod List") is "Compact".
fn compact_mode(cb: &Cb) -> bool {
    cb.global.str(global::MOD_LIST) == "Compact"
}

/// The colour of a button that turns something off (`-5756117`) or on
/// (`-13916106`).
fn on_off_color(on: bool) -> u32 {
    if on { jc(-5756117) } else { jc(-13916106) }
}

/// `ModulePreviewContainer`.
pub struct ModulePreviewContainer {
    pub b: Bounds,
    pub scroll: Scroll,
    /// `moduleList`.
    elements: Vec<ModulePreviewElement>,
}

impl ModulePreviewContainer {
    /// `new ModulePreviewContainer(scale, x, y, width, height)` before its
    /// cells are made (see [`ModulePreviewContainer::load`]).
    pub fn new(scale: f32, x: i32, y: i32, width: i32, height: i32) -> Self {
        let mut b = Bounds::new(scale);
        b.set_dimensions(x, y, width, height);
        ModulePreviewContainer {
            b,
            scroll: Scroll::new(x, y),
            elements: Vec::new(),
        }
    }

    /// The rest of the constructor: a cell for every mod but
    /// Notifications.
    pub fn load(&mut self, cb: &Cb) {
        let compact = compact_mode(cb);
        let scale = self.b.scale;
        self.elements = (0..cb.modules.len())
            .filter(|&i| cb.modules[i].name != NOTIFICATIONS)
            .map(|i| ModulePreviewElement::new(cb, i, scale, compact))
            .collect();
    }

    /// The mods the cells show, in order.
    pub fn modules(&self) -> impl Iterator<Item = usize> + '_ {
        self.elements.iter().map(|e| e.module)
    }
}

/// Where `handleDrawElement` puts `count` cells: three to a row, 120 units
/// apart, rows 112 units apart (20 in compact mode). Also returns
/// `scrollHeight`, which counts a full 112-unit row for a part-filled last
/// row whatever the mode.
fn layout(count: usize, x: i32, y: i32, compact: bool) -> (Vec<[i32; 4]>, i32) {
    let multiplier = if compact { 20 } else { 112 };
    let y_increase = 0;
    let (mut n3, mut n4, mut addon) = (0, 0, 0);
    let mut cells = Vec::with_capacity(count);
    for _ in 0..count {
        cells.push([
            x + 4 + n3 * 120,
            y + 4 + n4 * multiplier + y_increase,
            116,
            if compact { 16 } else { 108 },
        ]);
        addon = 112;
        n3 += 1;
        if n3 != 3 {
            continue;
        }
        n4 += 1;
        n3 = 0;
        addon = 0;
    }
    (cells, 4 + n4 * multiplier + y_increase + addon)
}

impl Element for ModulePreviewContainer {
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
        use theme::*;
        let compact = compact_mode(cx.ctx.cb);
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        rounded_rect(
            l,
            x as f64,
            y as f64,
            (x + w) as f64,
            (y + h + 2) as f64,
            8.0,
            pick(cx.dark(), DARK_BACKGROUND_4, LIGHT_BACKGROUND_4),
        );
        let inside = self.is_mouse_inside(cx, mouse_x, mouse_y);
        self.scroll.begin(l, &self.b, inside);
        let (cells, scroll_height) = layout(self.elements.len(), x, y, compact);
        for (e, [cx_, cy, cw, ch]) in self.elements.iter_mut().zip(cells) {
            e.b.y_offset = self.scroll.scroll_amount;
            e.set_dimensions(cx_, cy, cw, ch);
            e.draw(l, cx, mouse_x, mouse_y, partial);
        }
        self.scroll.scroll_height = scroll_height;
        let down = cx.ctx.mouse_down[0];
        self.scroll.end(l, &self.b, mouse_x, mouse_y, down);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, button: i32) {
        self.scroll.mouse_click(&self.b, mouse_x, mouse_y, button);
        for e in &mut self.elements {
            if !e.is_mouse_inside(cx, mouse_x, mouse_y) {
                continue;
            }
            e.mouse_click(cx, mouse_x, mouse_y, button);
        }
    }

    fn on_scroll(&mut self, n: i32) {
        self.scroll.wheel(&self.b, n);
    }
}

impl ScrollPanel for ModulePreviewContainer {
    fn scroll(&self) -> &Scroll {
        &self.scroll
    }

    fn scroll_mut(&mut self) -> &mut Scroll {
        &mut self.scroll
    }

    fn has_settings(&self, _cb: &Cb, _module: usize) -> bool {
        false
    }

    fn module_mouse_click(&mut self, _cx: &mut ElemCtx, _module: usize) {}
}

/// `ModulePreviewElement`: one mod's cell.
pub struct ModulePreviewElement {
    pub b: Bounds,
    /// The mod, an index into `Cb::modules`.
    module: usize,
    /// "Options" (the cog in compact mode).
    options: ButtonElement,
    /// "Add to HUD" / "Hide from HUD" / "Return to HUD", or "Enable" /
    /// "Disable" for a mod that is not on the HUD.
    main: ButtonElement,
    /// "Enable" / "Disable" beside it, for mods that can leave the HUD
    /// and stay on.
    secondary: ButtonElement,
    /// The "Mod List" setting when the cell was made.
    compact: bool,
}

impl ModulePreviewElement {
    /// `new ModulePreviewElement(container, module, scale)`. The buttons'
    /// boxes come from the cell's, which are all 0 until the first draw
    /// places it.
    pub fn new(cb: &Cb, module: usize, scale: f32, compact: bool) -> Self {
        let m = &cb.modules[module];
        let valid = m.name != MINIMAP && m.name != NOTIFICATIONS;
        let main_label = match (m.anchor.is_some(), m.render_hud) {
            (false, true) => "Disable",
            (false, false) => "Enable",
            (true, true) => "Hide from HUD",
            (true, false) => "Add to HUD",
        };
        let secondary_label = if m.enabled { "Disable" } else { "Enable" };
        let options_label = if compact { "cog-64.png" } else { "Options" };
        let (x, y, width, height) = (0, 0, 0, 0);
        let secondary = ButtonElement::with_font(
            FontId::PlayRegular14,
            None,
            secondary_label,
            x + width / 2 + 2,
            y + height - 38,
            x + width - 4,
            y + height - 24,
            on_off_color(m.enabled),
            scale,
        );
        let options = ButtonElement::with_font(
            FontId::PlayBold18,
            None,
            options_label,
            x + 4,
            y + height - 20,
            x + width - 4,
            y + height - 6,
            jc(-12418828),
            scale,
        );
        let mut main = ButtonElement::with_font(
            FontId::PlayRegular14,
            None,
            main_label,
            x + 4,
            y + height - 38,
            x + width / 2 - 2,
            y + height - 24,
            on_off_color(m.render_hud),
            scale,
        );
        main.allow_add_to_hud(valid);
        ModulePreviewElement {
            b: Bounds::new(scale),
            module,
            options,
            main,
            secondary,
            compact,
        }
    }

    /// Everything drawn above the name outside compact mode: a stand-in
    /// for the mod's HUD (text for a few mods, else the mod's preview
    /// label, its initials or its icon). `l` is inside the cell's matrix
    /// push, so a scale set here ends with the cell.
    fn draw_preview(&self, l: &mut DrawList, cx: &mut ElemCtx) {
        let fonts = cx.ctx.fonts;
        let font = &fonts.vanilla;
        let session = cx.ctx.session;
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        let (name, preview) = {
            let m = &cx.ctx.cb.modules[self.module];
            (m.name, m.preview.clone())
        };
        let mut n3 = 0;
        let mut n4 = 0;
        if name == ARMOR_STATUS {
            n3 = -10;
            let s = "329/329";
            let f2 = font.string_width(s) as f32;
            let px = ((x + 1 + w / 2) as f32 - f2 / 2.0) as i32;
            font.draw_with_shadow(l, s, px as f32, (y + h / 2 - 18) as f32, WHITE);
        } else if name == POTION_EFFECTS {
            n4 = -30;
            let px = (x + 8 + w / 2 - 20) as f32;
            font.draw_with_shadow(l, "Speed II", px, (y + h / 2 - 36) as f32, WHITE);
            font.draw_with_shadow(l, "0:42", px, (y + h / 2 - 26) as f32, WHITE);
        } else if name == SCOREBOARD {
            l.rect(
                (x + 20) as f32,
                (y + h / 2 - 44) as f32,
                (x + w - 20) as f32,
                (y + h / 2 - 6) as f32,
                0x6F00_0000,
            );
            vanilla_centered(font, l, "Score", x + w / 2, y + h / 2 - 40);
            font.draw_with_shadow(l, "Steve", (x + 24) as f32, (y + h / 2 - 28) as f32, WHITE);
            font.draw_with_shadow(l, "Alex", (x + 24) as f32, (y + h / 2 - 18) as f32, WHITE);
            vanilla_centered(font, l, "§c0", x + w - 26, y + h / 2 - 18);
            vanilla_centered(font, l, "§c1", x + w - 26, y + h / 2 - 28);
        } else if name == BOSS_BAR {
            n3 = 3;
            let s = "Wither";
            let f2 = font.string_width(s) as f32;
            let px = ((x + 1 + w / 2) as f32 - f2 / 2.0) as i32;
            font.draw_with_shadow(l, s, px as f32, (y + h / 2 - 36) as f32, WHITE);
        } else if name == PLAYER_LIST {
            let row = |l: &mut DrawList, top: i32, bottom: i32, c: u32, inset: i32| {
                l.rect(
                    (x + inset) as f32,
                    (y + h / 2 - top) as f32,
                    (x + w - inset) as f32,
                    (y + h / 2 - bottom) as f32,
                    c,
                );
            };
            row(l, 44, 7, 0x6F00_0000, 20);
            row(l, 43, 35, 0x20FF_FFFF, 21);
            row(l, 34, 26, 0x20FF_FFFF, 21);
            row(l, 25, 17, 0x20FF_FFFF, 21);
            row(l, 16, 8, 0x20FF_FFFF, 21);
            let names = [session.username.as_str(), "Steve", "Alex", "Notch"];
            let pings = [("§a", "15"), ("§a", "75"), ("§e", "155"), ("§e", "250")];
            for (k, dy) in [43, 34, 25, 16].into_iter().enumerate() {
                let py = (y + h / 2 - dy) as f32;
                font.draw_with_shadow(l, names[k], (x + 21) as f32, py, WHITE);
                let (code, ping) = pings[k];
                let px = (x + w - 21 - font.string_width(ping)) as f32;
                font.draw_with_shadow(l, &format!("{code}{ping}"), px, py, WHITE);
            }
        } else if name == CHAT {
            l.rect(
                (x + 10) as f32,
                (y + h / 2 - 35) as f32,
                (x + w - 10) as f32,
                (y + h / 2 - 17) as f32,
                0x6F00_0000,
            );
            let px = (x + 10) as f32;
            font.draw_with_shadow(l, "§aSteve§f: Hey.", px, (y + h / 2 - 34) as f32, WHITE);
            font.draw_with_shadow(l, "§aAlex§f: Hi!", px, (y + h / 2 - 25) as f32, WHITE);
        } else if name == NAMETAG {
            let username = session.username.as_str();
            let width = font.string_width(username);
            let account = if width > 94 { "Steve" } else { username };
            let width = font.string_width(account);
            l.rect(
                (x + w / 2 - width / 2 - 8) as f32,
                (y + h / 2 - 33) as f32,
                (x + w / 2 + width / 2 + 8) as f32,
                (y + h / 2 - 24) as f32,
                1_862_270_976,
            );
            font.draw(
                l,
                account,
                (x + w / 2 - font.string_width(account) / 2 + 7) as f32,
                (y + h / 2 - 32) as f32,
                WHITE,
            );
            // The string left the GL colour white for the logo.
            let tex = cx.ctx.texture("minecraft/client/logo_white.png");
            let saved = l.color();
            l.set_color(1.0, 1.0, 1.0, 1.0);
            render_icon_rect(
                l,
                tex,
                (x + w / 2 - width / 2 - 7) as f32,
                (y + h / 2 - 32) as f32,
                13.0,
                7.0,
            );
            l.set_color(saved[0], saved[1], saved[2], saved[3]);
        } else if name == CROSSHAIR {
            // glScalef(2, 2, 0), then glScalef(1, 1, 0), which leaves the
            // x2 in place for the label below.
            l.scale(2.0, 2.0, 0.0);
            let (size, gap, thickness) = (6.0f32, 4.0f32, 2.0f32);
            let cx_ = (x + w / 2) as f32 / 2.0;
            let cy = (y + h / 2 - 27) as f32 / 2.0;
            let (outline, body) = (jc(-1358954496), WHITE);
            let t = thickness / 2.0;
            box_with_outline(
                l,
                cx_ - gap - size,
                cy - t,
                cx_ - gap,
                cy + t,
                0.5,
                outline,
                body,
            );
            box_with_outline(
                l,
                cx_ + gap,
                cy - t,
                cx_ + gap + size,
                cy + t,
                0.5,
                outline,
                body,
            );
            box_with_outline(
                l,
                cx_ - t,
                cy - gap - size,
                cx_ + t,
                cy - gap,
                0.5,
                outline,
                body,
            );
            box_with_outline(
                l,
                cx_ - t,
                cy + gap,
                cx_ + t,
                cy + gap + size,
                0.5,
                outline,
                body,
            );
            l.scale(1.0, 1.0, 0.0);
        }

        let labelled = matches!(preview, Preview::None | Preview::Label { .. });
        if name == COOLDOWNS {
            // `new CooldownRenderer("EnderPearl", 368, 9000L).render(...)`:
            // the Cooldowns mod and its renderer are not ported.
        } else if labelled
            && name != SCOREBOARD
            && name != PLAYER_LIST
            && name != CHAT
            && name != NAMETAG
        {
            let (f2, text) = match &preview {
                Preview::Label { text, size } => (*size, text.clone()),
                _ => (2.0, initials(name)),
            };
            l.scale(f2, f2, f2);
            let f3 = font.string_width(&text) as f32 * f2;
            let px = (((x + 1 + w / 2) as f32 - f3 / 2.0) / f2) as i32 as f32;
            let py = ((y + h / 2 - 32) as f32 / f2) as i32 as f32;
            if preview == Preview::None && !self.compact {
                font.draw(l, &text, px, py, jc(-13750738));
            } else {
                font.draw_with_shadow(l, &text, px, py, WHITE);
            }
        } else if let Preview::Icon {
            texture,
            w: f4,
            h: f2,
        } = &preview
        {
            let tex = cx.ctx.texture(texture);
            let saved = l.color();
            l.set_color(1.0, 1.0, 1.0, 1.0);
            render_icon_rect(
                l,
                tex,
                (x + w / 2) as f32 - f4 / 2.0 + n4 as f32,
                (y + n3 + h / 2 - 26) as f32 - f2 / 2.0,
                *f4,
                *f2,
            );
            l.set_color(saved[0], saved[1], saved[2], saved[3]);
        }
    }
}

/// `FontRenderer.drawCenteredStringWithShadow(String, int, int, int)` in
/// white: centred on a float half width, with its shadow.
fn vanilla_centered(font: &mc_render::VanillaFont, l: &mut DrawList, text: &str, x: i32, y: i32) {
    let w = font.string_width(text);
    font.draw_with_shadow(l, text, x as f32 - w as f32 / 2.0, y as f32, WHITE);
}

/// The preview of a mod without one: the first letter of each word, all
/// but the first lower-cased ("Boss bar" → "Bb").
fn initials(name: &str) -> String {
    let mut s = String::new();
    for word in name.split(' ').filter(|w| !w.is_empty()) {
        let first: String = word.chars().take(1).collect();
        if s.is_empty() {
            s.push_str(&first);
        } else {
            s.push_str(&first.to_lowercase());
        }
    }
    s
}

/// The name a compact cell shows: cut to 14 characters and ".." once it
/// has 14 or more besides spaces.
fn compact_name(name: &str) -> String {
    let max = 14;
    if name.chars().filter(|&c| c != ' ').count() >= max {
        let cut: String = name.chars().take(max).collect();
        format!("{}..", cut.trim_matches(|c: char| c <= ' '))
    } else {
        name.to_string()
    }
}

/// `mainEnableDisableButton.optionString` outside compact mode (the
/// click sets it this way in compact mode too, until the next draw).
fn main_label(m: &Module, lshift: bool) -> &'static str {
    if m.anchor.is_none() {
        if m.render_hud && m.enabled {
            "Disable"
        } else {
            "Enable"
        }
    } else if m.render_hud && m.enabled {
        "Hide from HUD"
    } else if m.was_render_hud && !lshift {
        "Return to HUD"
    } else {
        "Add to HUD"
    }
}

/// `applyDefaultColor`: with "Apply Default Color When Enabling Mods" on,
/// every integer setting whose name has "color" (but not "background",
/// "border", "pressed", "amount" or "line") takes the "Default color".
/// Some mods keep their colours. Returns how many settings changed: each
/// plays the button sound.
fn apply_default_color(cb: &mut Cb, i: usize) -> usize {
    let kept = [
        DIRECTION_HUD,
        PLAYER_LIST,
        ENCHANTMENT_GLINT,
        PACK_TWEAKS,
        BLOCK_OVERLAY,
        HIT_COLOR,
        CROSSHAIR,
        SCOREBOARD,
        // Not in CheatBreaker: its colours are its look.
        crate::cb::mods::KEYMOD,
    ];
    if kept.contains(&cb.modules[i].name) || !cb.global.bool(global::RESET_COLORS) {
        return 0;
    }
    let mut sounds = 0;
    for idx in 0..cb.modules[i].settings.len() {
        let s = &cb.modules[i].settings.0[idx];
        let name = s.name.to_lowercase();
        if s.java_type() != Some(SettingType::Integer)
            || !name.contains("color")
            || ["background", "border", "pressed", "amount", "line"]
                .iter()
                .any(|w| name.contains(w))
        {
            continue;
        }
        sounds += 1;
        let c = cb.global.color(global::DEFAULT_COLOR);
        cb.set_value(Owner::Module(i), idx, Value::Int(c));
    }
    sounds
}

/// [`toggle_state`], for other modules' tests.
#[cfg(test)]
pub(crate) fn toggle_for_tests(cb: &mut Cb, i: usize) -> usize {
    toggle_state(cb, i)
}

/// The "Enable" / "Disable" button and a compact cell's click: flip the
/// mod, colouring it as it comes on. Returns the colour sounds.
fn toggle_state(cb: &mut Cb, i: usize) -> usize {
    cb.modules[i].was_render_hud = true;
    let on = !cb.modules[i].enabled;
    cb.set_state(i, on);
    let mut sounds = 0;
    if cb.modules[i].enabled {
        sounds += apply_default_color(cb, i);
        cb.set_state(i, true);
    }
    sounds
}

/// The main button's click before `wasRenderHud` is set: put the mod on
/// the HUD (or take it off). A mod with an anchor that never was on the
/// HUD, or with Left Shift held, is placed by hand: the returned
/// `ModulePlaceGui` (whose constructor turns the mod on) is opened.
fn press_main(cb: &mut Cb, i: usize, lshift: bool) -> (usize, Option<ModulePlaceGui>) {
    let mut sounds = 0;
    let mut place = None;
    let placed_by_hand = |cb: &Cb| {
        let m = &cb.modules[i];
        m.anchor.is_some() && (lshift || !m.was_render_hud)
    };
    if !cb.modules[i].enabled {
        cb.set_render_hud(i, true);
        sounds += apply_default_color(cb, i);
        if placed_by_hand(cb) {
            place = Some(ModulePlaceGui::new(cb, i));
        } else {
            cb.set_state(i, true);
        }
    } else {
        let on = !cb.modules[i].render_hud;
        cb.set_render_hud(i, on);
        if cb.modules[i].render_hud {
            sounds += apply_default_color(cb, i);
            if placed_by_hand(cb) {
                place = Some(ModulePlaceGui::new(cb, i));
            } else {
                cb.set_state(i, true);
            }
        } else if cb.modules[i].not_render_hud && cb.modules[i].enabled {
            cb.set_state(i, false);
        }
    }
    (sounds, place)
}

fn play_n(cx: &mut ElemCtx, n: usize) {
    for _ in 0..n {
        cx.ctx.play(PRESS);
    }
}

impl Element for ModulePreviewElement {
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
        use theme::*;
        let dark = cx.dark();
        let lshift = cx.ctx.keys_held.contains(&KEY_LSHIFT);
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        let (name, enabled, render_hud, not_render_hud, label) = {
            let m = &cx.ctx.cb.modules[self.module];
            (
                m.name,
                m.enabled,
                m.render_hud,
                m.not_render_hud,
                main_label(m, lshift),
            )
        };
        let bottom = if self.compact { y + 16 } else { y + h };
        let background = if enabled {
            pick(dark, DARK_ENABLED_BACKGROUND, LIGHT_ENABLED_BACKGROUND)
        } else {
            pick(dark, DARK_INACTIVE_BACKGROUND, LIGHT_INACTIVE_BACKGROUND)
        };
        l.rect(
            x as f32,
            y as f32,
            (x + w) as f32,
            bottom as f32,
            background,
        );
        l.push();
        if !self.compact {
            self.draw_preview(l, cx);
        }
        l.pop();

        let fonts = cx.ctx.fonts;
        let font = &fonts.play_bold_18;
        if self.compact {
            let name = compact_name(name);
            font.draw(l, &name, (x + 4) as f32, (y + 4) as f32, 0x5F00_0000);
            font.draw(l, &name, (x + 3) as f32, (y + 3) as f32, WHITE);
        } else {
            let cx_ = (x + w / 2) as f32;
            font.draw_centered(l, name, cx_ - 0.5, (y + h / 2 - 4 + 1) as f32, 0x5F00_0000);
            font.draw_centered(l, name, cx_ - 1.5, (y + h / 2 - 4) as f32, WHITE);
        }

        if !self.compact {
            self.secondary.option = (if enabled { "Disable" } else { "Enable" }).to_string();
            self.secondary.b.y_offset = self.b.y_offset;
            self.secondary.small_icon = false;
            if !not_render_hud {
                // Java's height is (y + h - 24) - (y + h - 38).
                self.secondary
                    .set_dimensions(x + w / 2 + 8, y + h - 38, w / 2 - 12, 14);
                self.secondary.draw(l, cx, mouse_x, mouse_y, partial);
            }
        }

        self.main.option = if self.compact {
            if enabled {
                "delete-64.png"
            } else {
                "plus-64.png"
            }
        } else {
            label
        }
        .to_string();
        self.main.color = on_off_color(render_hud && enabled);
        let (mw, mh) = if self.compact {
            (10, 10)
        } else if not_render_hud {
            (w - 8, 14)
        } else {
            (w / 2 + 2, 14)
        };
        self.main.set_dimensions(
            x + if self.compact { 87 } else { 4 },
            y + if self.compact { 3 } else { h - 38 },
            mw,
            mh,
        );
        self.main.b.y_offset = self.b.y_offset;
        self.main.small_icon = self.compact;
        self.main.draw(l, cx, mouse_x, mouse_y, partial);

        self.options.set_dimensions(
            x + if self.compact { 102 } else { 4 },
            y + if self.compact { 3 } else { h - 20 },
            if self.compact { 10 } else { w - 8 },
            if self.compact { 10 } else { 16 },
        );
        self.options.small_icon = self.compact;
        self.options.b.y_offset = self.b.y_offset;
        self.options.draw(l, cx, mouse_x, mouse_y, partial);
    }

    /// `handleMouseClick`, whatever the button.
    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, _button: i32) {
        let i = self.module;
        let lshift = cx.ctx.keys_held.contains(&KEY_LSHIFT);
        if self.options.is_mouse_inside(cx, mouse_x, mouse_y) {
            cx.ctx.play(PRESS);
            cx.request(Request::OpenSettings {
                module: Some(i),
                back: Some(Panel::Modules),
                scroll: None,
                reset_color: false,
            });
        } else if !cx.ctx.cb.modules[i].not_render_hud
            && self.secondary.is_mouse_inside(cx, mouse_x, mouse_y)
        {
            cx.ctx.play(PRESS);
            let sounds = toggle_state(cx.ctx.cb, i);
            play_n(cx, sounds);
            let on = cx.ctx.cb.modules[i].enabled;
            self.secondary.option = (if on { "Disable" } else { "Enable" }).to_string();
            self.secondary.color = on_off_color(on);
        } else if self.main.allowed && self.main.is_mouse_inside(cx, mouse_x, mouse_y) {
            cx.ctx.play(PRESS);
            let (sounds, place) = press_main(cx.ctx.cb, i, lshift);
            play_n(cx, sounds);
            if let Some(gui) = place {
                cx.request(Request::Open(Box::new(gui)));
                // mc.currentScreen is the ModulePlaceGui from here on.
                cx.in_editor = false;
            }
            let m = &mut cx.ctx.cb.modules[i];
            m.was_render_hud = true;
            self.main.option = main_label(m, lshift).to_string();
            self.main.color = on_off_color(m.render_hud && m.enabled);
        }

        if self.compact
            && self.is_mouse_inside(cx, mouse_x, mouse_y)
            && !self.main.is_mouse_inside(cx, mouse_x, mouse_y)
            && !self.secondary.is_mouse_inside(cx, mouse_x, mouse_y)
            && !self.options.is_mouse_inside(cx, mouse_x, mouse_y)
        {
            cx.ctx.play(PRESS);
            let sounds = toggle_state(cx.ctx.cb, i);
            play_n(cx, sounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::anchor::GuiAnchor;
    use crate::cb::setting::Setting;

    fn cb() -> Cb {
        let dir = std::env::temp_dir().join(format!("mc-preview-{}", std::process::id()));
        Cb::new(&dir)
    }

    /// A mod named `name` with the colour settings `applyDefaultColor`
    /// looks at.
    fn coloured(name: &'static str) -> Module {
        let mut m = Module::new(name);
        m.push(Setting::color("Text Color", 0x1234));
        m.push(Setting::color("Background Color", 0x1234));
        m.push(Setting::color("Border Color", 0x1234));
        m.push(Setting::color("Line Color", 0x1234));
        m.push(Setting::new("Color Amount", 3.0f32));
        m.push(Setting::new("Shadow color", 7));
        m
    }

    #[test]
    fn the_grid_has_three_columns() {
        let (cells, height) = layout(7, 100, 50, false);
        assert_eq!(cells[0], [104, 54, 116, 108]);
        assert_eq!(cells[1], [224, 54, 116, 108]);
        assert_eq!(cells[2], [344, 54, 116, 108]);
        assert_eq!(cells[3], [104, 166, 116, 108]);
        assert_eq!(cells[6], [104, 278, 116, 108]);
        // Two full rows and a part-filled one.
        assert_eq!(height, 4 + 2 * 112 + 112);
        let (_, height) = layout(6, 100, 50, false);
        assert_eq!(height, 4 + 2 * 112);
    }

    #[test]
    fn compact_rows_are_short_but_a_part_row_still_counts_112() {
        let (cells, height) = layout(4, 0, 0, true);
        assert_eq!(cells[2], [244, 4, 116, 16]);
        assert_eq!(cells[3], [4, 24, 116, 16]);
        assert_eq!(height, 4 + 20 + 112);
    }

    #[test]
    fn every_mod_but_notifications_gets_a_cell() {
        let mut cb = cb();
        cb.modules.push(Module::new(NOTIFICATIONS));
        let mut c = ModulePreviewContainer::new(0.5, 10, 20, 370, 85);
        c.load(&cb);
        let shown: Vec<usize> = c.modules().collect();
        let expected: Vec<usize> = (0..cb.modules.len())
            .filter(|&i| cb.modules[i].name != NOTIFICATIONS)
            .collect();
        assert_eq!(shown, expected);
        assert_eq!(shown.len() + 2, cb.modules.len());
        assert_eq!(c.b.scale, 0.5);
        assert_eq!((c.scroll.x2, c.scroll.y2), (10, 20));
    }

    #[test]
    fn the_buttons_start_from_an_empty_box() {
        let mut cb = cb();
        let i = cb.module_index(ARMOR_STATUS).unwrap();
        cb.set_state(i, true);
        let e = ModulePreviewElement::new(&cb, i, 1.0, false);
        let b = |e: &ButtonElement| (e.b.x, e.b.y, e.b.width, e.b.height);
        assert_eq!(b(&e.secondary), (2, -38, -4, -24));
        assert_eq!(b(&e.options), (4, -20, -4, -6));
        assert_eq!(b(&e.main), (4, -38, -2, -24));
        assert_eq!(e.secondary.option, "Disable");
        assert_eq!(e.secondary.color, jc(-5756117));
        assert_eq!(e.options.option, "Options");
        assert_eq!(e.options.font, FontId::PlayBold18);
        assert_eq!(e.main.font, FontId::PlayRegular14);
        assert!(e.main.allowed);
        let e = ModulePreviewElement::new(&cb, i, 1.0, true);
        assert_eq!(e.options.option, "cog-64.png");
    }

    #[test]
    fn the_minimap_cannot_be_added_from_its_cell() {
        let mut cb = cb();
        cb.modules.push(Module::new(MINIMAP));
        let i = cb.modules.len() - 1;
        let e = ModulePreviewElement::new(&cb, i, 1.0, false);
        assert!(!e.main.allowed);
    }

    #[test]
    fn the_constructor_label_ignores_the_state() {
        let mut cb = cb();
        let i = cb.module_index(ARMOR_STATUS).unwrap();
        cb.set_anchor(i, Some(GuiAnchor::LeftTop));
        cb.set_render_hud(i, true);
        cb.set_state(i, false);
        let e = ModulePreviewElement::new(&cb, i, 1.0, false);
        assert_eq!(e.main.option, "Hide from HUD");
        assert_eq!(e.main.color, jc(-5756117));
        cb.set_anchor(i, None);
        cb.set_render_hud(i, false);
        let e = ModulePreviewElement::new(&cb, i, 1.0, false);
        assert_eq!(e.main.option, "Enable");
        assert_eq!(e.main.color, jc(-13916106));
    }

    #[test]
    fn main_labels_follow_hud_state_and_left_shift() {
        let mut m = Module::new("Test");
        m.anchor = None;
        m.render_hud = true;
        m.enabled = true;
        assert_eq!(main_label(&m, false), "Disable");
        m.enabled = false;
        assert_eq!(main_label(&m, false), "Enable");
        m.anchor = Some(GuiAnchor::LeftTop);
        m.enabled = true;
        assert_eq!(main_label(&m, false), "Hide from HUD");
        m.render_hud = false;
        assert_eq!(main_label(&m, false), "Add to HUD");
        m.was_render_hud = true;
        assert_eq!(main_label(&m, false), "Return to HUD");
        assert_eq!(main_label(&m, true), "Add to HUD");
    }

    #[test]
    fn initials_lower_case_all_but_the_first() {
        assert_eq!(initials("Boss bar"), "Bb");
        assert_eq!(initials("Zans Minimap"), "Zm");
        assert_eq!(initials("Sprint Reset Counter"), "Src");
        assert_eq!(initials("CPS"), "C");
    }

    #[test]
    fn compact_names_are_cut_at_14() {
        assert_eq!(compact_name("Armor Status"), "Armor Status");
        // 18 letters besides spaces: the first 14 characters, trimmed.
        assert_eq!(compact_name("Sprint Reset Counter"), "Sprint Reset C..");
        assert_eq!(compact_name("Enchantment Glint"), "Enchantment Gl..");
        // "Potion Effects" is 13 letters: kept.
        assert_eq!(compact_name("Potion Effects"), "Potion Effects");
        assert_eq!(compact_name("Environment Changer"), "Environment Ch..");
        // The cut lands after a space, which trim() drops.
        assert_eq!(compact_name("Abcdefghijklm Nopq"), "Abcdefghijklm..");
    }

    #[test]
    fn the_default_colour_goes_to_plain_colour_settings_only() {
        let mut cb = cb();
        cb.modules.push(coloured("Test Mod"));
        let i = cb.modules.len() - 1;
        let k = cb.global.index(global::DEFAULT_COLOR).unwrap();
        cb.global.0[k].value = Value::Int(-65536);
        assert_eq!(apply_default_color(&mut cb, i), 2);
        let s = &cb.modules[i].settings;
        assert_eq!(s.int("Text Color"), -65536);
        assert_eq!(s.int("Shadow color"), -65536);
        assert_eq!(s.int("Background Color"), 0x1234);
        assert_eq!(s.int("Border Color"), 0x1234);
        assert_eq!(s.int("Line Color"), 0x1234);
        assert_eq!(s.float("Color Amount"), 3.0);
    }

    #[test]
    fn some_mods_and_the_setting_keep_their_colours() {
        let mut cb = cb();
        cb.modules.push(coloured(SCOREBOARD));
        let i = cb.modules.len() - 1;
        assert_eq!(apply_default_color(&mut cb, i), 0);
        cb.modules.push(coloured("Test Mod"));
        let i = cb.modules.len() - 1;
        let k = cb.global.index(global::RESET_COLORS).unwrap();
        cb.global.0[k].value = Value::Bool(false);
        assert_eq!(apply_default_color(&mut cb, i), 0);
        assert_eq!(cb.modules[i].settings.int("Text Color"), 0x1234);
    }

    #[test]
    fn toggling_marks_the_mod_as_seen_on_the_hud() {
        let mut cb = cb();
        cb.modules.push(coloured("Test Mod"));
        let i = cb.modules.len() - 1;
        assert_eq!(toggle_state(&mut cb, i), 2);
        assert!(cb.modules[i].enabled && cb.modules[i].was_render_hud);
        assert_eq!(toggle_state(&mut cb, i), 0);
        assert!(!cb.modules[i].enabled);
    }

    #[test]
    fn adding_a_new_mod_to_the_hud_places_it_by_hand() {
        let mut cb = cb();
        let i = cb.module_index(ARMOR_STATUS).unwrap();
        cb.set_state(i, false);
        cb.set_render_hud(i, false);
        cb.set_anchor(i, Some(GuiAnchor::LeftTop));
        cb.modules[i].was_render_hud = false;
        let (_, place) = press_main(&mut cb, i, false);
        let place = place.expect("a ModulePlaceGui");
        assert_eq!(place.module(), i);
        assert!(cb.modules[i].enabled && cb.modules[i].render_hud);
    }

    #[test]
    fn returning_a_mod_to_the_hud_keeps_its_place() {
        let mut cb = cb();
        let i = cb.module_index(ARMOR_STATUS).unwrap();
        cb.set_state(i, false);
        cb.set_render_hud(i, false);
        cb.set_anchor(i, Some(GuiAnchor::LeftTop));
        cb.modules[i].was_render_hud = true;
        let (_, place) = press_main(&mut cb, i, false);
        assert!(place.is_none());
        assert!(cb.modules[i].enabled && cb.modules[i].render_hud);
        // Left Shift places it again.
        cb.set_state(i, false);
        let (_, place) = press_main(&mut cb, i, true);
        assert!(place.is_some());
    }

    #[test]
    fn hiding_a_mod_turns_it_off_when_it_cannot_run_hidden() {
        let mut cb = cb();
        let i = cb.module_index(ARMOR_STATUS).unwrap();
        cb.set_anchor(i, Some(GuiAnchor::LeftTop));
        cb.set_state(i, true);
        cb.set_render_hud(i, true);
        cb.modules[i].not_render_hud = true;
        let (sounds, place) = press_main(&mut cb, i, false);
        assert_eq!(sounds, 0);
        assert!(place.is_none());
        assert!(!cb.modules[i].render_hud && !cb.modules[i].enabled);
        cb.set_state(i, true);
        cb.set_render_hud(i, true);
        cb.modules[i].not_render_hud = false;
        press_main(&mut cb, i, false);
        assert!(!cb.modules[i].render_hud && cb.modules[i].enabled);
    }

    #[test]
    fn a_mod_without_an_anchor_just_comes_on() {
        let mut cb = cb();
        let i = cb.module_index(ARMOR_STATUS).unwrap();
        cb.set_anchor(i, None);
        cb.set_state(i, false);
        cb.modules[i].was_render_hud = false;
        let (_, place) = press_main(&mut cb, i, true);
        assert!(place.is_none());
        assert!(cb.modules[i].enabled && cb.modules[i].render_hud);
    }
}
