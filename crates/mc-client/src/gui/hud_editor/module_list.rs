//! The settings panel: `ui.element.module.ModuleListElement`, with the
//! rows of its mod list (`ModuleSettingsElement`, and
//! `GlobalSettingsElement` for the CheatBreaker settings).
//!
//! The panel shows one of three pages: the mod list, the CheatBreaker
//! settings (`resetColor`) or one mod's settings (`module`). Java builds
//! every page's widgets in the constructor; the port builds them when the
//! panel is first drawn or clicked, where it can read the mods.
//!
//! CheatBreaker's key binding widgets read LWJGL's last key and mouse
//! events while they draw. The editor hands the panel its key presses
//! through [`Element::key_typed`] and its mouse presses through
//! [`ModuleListElement::mouse_event`]; the widgets of the page shown take
//! them at their next draw.

use super::element::theme::*;
use super::element::{
    Bounds, ButtonElement, ElemCtx, Element, FontId, Scroll, ScrollPanel, should_hide,
};
use super::settings::custom::GlobalSettingsElement;
use super::settings::{
    ActiveKeybind, Target, Widget, global_widgets, gui_rect_i, icon, module_widgets, round_rect,
};
use super::{Panel, Request};
use crate::cb::setting::{SettingType, Value};
use crate::cb::{Cb, Owner, global, mods};
use crate::gui::fade::jc;
use crate::gui::render_util::render_icon;
use mc_render::DrawList;

/// `highlightColor`.
const HIGHLIGHT: u32 = jc(-12418828);

/// `hasSettings`: a mod with settings, or Zan's minimap, whose options
/// are its own.
pub fn has_settings(cb: &Cb, module: usize) -> bool {
    let m = &cb.modules[module];
    !m.settings.is_empty() || m.name.contains("Zans")
}

/// `progressiveRect`'s step in `ModuleSettingsElement`: up by `f2`
/// towards 75 while hovered, but only while that stays under 75 (so it
/// can stop short of it), down by `f2` to 0 otherwise.
fn row_step(p: i32, f2: f32, hovered: bool) -> i32 {
    const N3: i32 = 75;
    if hovered {
        if (p as f32 + f2) < N3 as f32 {
            return ((p as f32 + f2) as i32).min(N3);
        }
        p
    } else if p > 0 {
        if p as f32 - f2 < 0.0 {
            0
        } else {
            (p as f32 - f2) as i32
        }
    } else {
        p
    }
}

/// Where a mod's settings start under its header: below the title (22),
/// the description (35) or the creators (44).
fn settings_top(description: bool, creators: bool) -> i32 {
    if !description {
        22
    } else if !creators {
        35
    } else {
        44
    }
}

/// What the header adds to the page's `scrollHeight` after the settings:
/// the creators' line, or less without a description.
fn header_extra(description: bool, creators: bool) -> i32 {
    match (description, creators) {
        (true, true) => 13,
        (true, false) => 0,
        (false, _) => -13,
    }
}

/// "Original Creator: a", or "Original Creators: a, b".
fn creators_line(creators: &[&str]) -> String {
    format!(
        "Original Creator{}{}",
        if creators.len() != 1 { "s: " } else { ": " },
        creators.join(", ")
    )
}

/// The "Reset Settings" button's work: for each of the mod's settings,
/// every key binding widget's setting (every mod's, as CheatBreaker's
/// `ModuleManager.keybinds` holds them all) is unbound, then the setting
/// goes back to its default without starting a profile. So a key binding
/// of the mod that comes before its last setting ends unbound, whatever
/// its default.
pub fn reset_settings(cb: &mut Cb, keybinds: &[Target], module: usize) {
    for i in 0..cb.modules[module].settings.len() {
        for &(owner, si) in keybinds {
            if cb.settings(owner).0[si].name.ends_with("Keybind") {
                cb.settings_mut(owner).0[si].has_mouse_bind = false;
                cb.set_value(owner, si, Value::Int(0));
            }
        }
        let s = &mut cb.modules[module].settings.0[i];
        if s.has_keycode || s.has_mouse_bind {
            s.has_mouse_bind = false;
            // `setKeyCode(0)`.
            s.key_code = 0;
            s.has_keycode = true;
        }
        let d = s.default.clone();
        cb.set_value_quiet(Owner::Module(module), i, d);
    }
}

/// "Apply to all text": every mod's colour setting that is not a
/// background's takes the CheatBreaker settings' default colour. Returns
/// how many did (CheatBreaker plays a click for each).
pub fn apply_default_color(cb: &mut Cb) -> usize {
    let mut n = 0;
    for mi in 0..cb.modules.len() {
        for si in 0..cb.modules[mi].settings.len() {
            let s = &cb.modules[mi].settings.0[si];
            let lower = s.name.to_lowercase();
            if s.java_type() == Some(SettingType::Integer) && lower.contains("color") {
                if lower.contains("background") {
                    continue;
                }
                n += 1;
                let c = cb.global.get(global::DEFAULT_COLOR).color_value();
                cb.set_value(Owner::Module(mi), si, Value::Int(c));
            }
        }
    }
    n
}

/// Whether a widget's setting is hidden (`shouldHide`).
fn hidden(cb: &Cb, w: &Widget) -> bool {
    let (owner, i) = w.target();
    should_hide(cb, owner, &cb.settings(owner).0[i])
}

/// `ModuleSettingsElement`: a mod's row in the mod list.
#[derive(Debug, Clone)]
pub struct ModuleSettingsElement {
    pub b: Bounds,
    /// Indexes `Cb::modules`.
    pub module: usize,
    /// `progressiveRect`: the highlight's height, out of 75.
    pub progressive_rect: i32,
}

impl ModuleSettingsElement {
    pub fn new(module: usize, scale: f32) -> Self {
        ModuleSettingsElement {
            b: Bounds::new(scale),
            module,
            progressive_rect: 0,
        }
    }

    /// The start of `handleMouseClick`: whether the panel's scrollbar
    /// thumb is grabbed. CheatBreaker measures the panel's scrollbar
    /// against the row (its height and right edge), so the thumb it looks
    /// for is never under the mouse; kept as written.
    pub fn grabs_thumb(&self, scroll: &Scroll, mouse_x: i32, mouse_y: i32, button: i32) -> bool {
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            scale: s,
            ..
        } = self.b;
        let d = (h - 10) as f64;
        let d3 = d / scroll.scroll_height as f64 * 100.0;
        let d4 = d / 100.0 * d3;
        let d5 = scroll.scroll_amount as f64 / 100.0 * d3;
        let (mx, my, sd) = (mouse_x as f32, mouse_y as f64, s as f64);
        let in_x = mx > (x + w - 9) as f32 * s && mx < (x + w - 3) as f32 * s;
        let bl4 = in_x && my > ((y + 11) as f64 - d5) * sd && my < ((y + 8) as f64 + d4 - d5) * sd;
        let bl3 =
            in_x && (mouse_y as f32) > (y + 11) as f32 * s && my < ((y + 6) as f64 + d - 3.0) * sd;
        button == 0 && bl3 || bl4
    }
}

impl Element for ModuleSettingsElement {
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
        let settings = has_settings(cx.ctx.cb, self.module);
        if settings {
            self.progressive_rect =
                row_step(self.progressive_rect, cx.fps_transition_speed(790.0), bl);
            if self.progressive_rect > 0 {
                let f2 = self.progressive_rect as f32 / n3 as f32 * 100.0;
                let top = (y as f32 + (h as f32 - h as f32 * f2 / 100.0)) as i32;
                gui_rect_i(l, x, top, x + w, y + h, HIGHLIGHT);
            }
        }
        let d = if dark { 1.0 } else { 0.0 };
        l.set_color(d, d, d, 0.35);
        let arrow = cx.ctx.texture(&icon("right.png"));
        render_icon(l, arrow, 2.5, (x + 6) as f32, y as f32 + 6.0);
        let name = cx.ctx.cb.modules[self.module].name.to_uppercase();
        let color = if settings {
            pick(dark, DARK_DULL_TEXT_2, LIGHT_DULL_TEXT_2)
        } else {
            pick(dark, DARK_DULL_TEXT, LIGHT_DULL_TEXT)
        };
        cx.ctx
            .fonts
            .play_bold_18
            .draw(l, &name, x as f32 + 14.0, y as f32 + 3.0, color);
    }

    /// The panel takes a row's click ([`Self::grabs_thumb`], then
    /// [`ScrollPanel::module_mouse_click`]), as the row reaches into it.
    fn mouse_click(&mut self, _cx: &mut ElemCtx, _mouse_x: i32, _mouse_y: i32, _button: i32) {}
}

/// What `ModuleListElement`'s constructor builds from the mods.
struct Pages {
    /// `globalSettings`.
    global_row: GlobalSettingsElement,
    /// `moduleSetting`: a row per mod.
    rows: Vec<ModuleSettingsElement>,
    /// `backButton`.
    back: ButtonElement,
    /// `resetSettingsButton`.
    reset_settings: ButtonElement,
    /// `resetPositionButton`: made when a mod is on the HUD.
    reset_position: Option<ButtonElement>,
    /// `applyToAllTextButton`.
    apply_to_all: ButtonElement,
    /// `moduleElementListMap`, by mod; the minimap has no entry.
    lists: Vec<Option<Vec<Widget>>>,
    /// `settingElement`.
    global: Vec<Widget>,
}

impl Pages {
    fn new(cb: &Cb, b: &Bounds, active: &ActiveKeybind) -> Self {
        let Bounds {
            x,
            y,
            width: w,
            scale,
            ..
        } = *b;
        let rows = (0..cb.modules.len())
            .map(|i| ModuleSettingsElement::new(i, scale))
            .collect();
        let reset_position = cb.modules.iter().any(|m| m.anchor.is_some()).then(|| {
            ButtonElement::with_font(
                FontId::UbuntuMedium16,
                None,
                "Reset Position",
                x + 2,
                y + 4,
                14,
                14,
                HIGHLIGHT,
                scale,
            )
        });
        let lists = (0..cb.modules.len())
            .map(|i| {
                (cb.modules[i].name != mods::MINIMAP).then(|| module_widgets(cb, i, scale, active))
            })
            .collect();
        let global = global_widgets(cb, scale);
        let n5 = 25 + global.iter().map(|w| w.height()).sum::<i32>();
        Pages {
            global_row: GlobalSettingsElement::new(HIGHLIGHT, scale),
            rows,
            back: ButtonElement::new(None, "arrow-64.png", x + 2, y + 4, 28, 28, HIGHLIGHT, scale)
                .with_background(false),
            reset_settings: ButtonElement::with_font(
                FontId::UbuntuMedium16,
                None,
                "Reset Settings",
                x + 2,
                y + 4,
                14,
                14,
                HIGHLIGHT,
                scale,
            ),
            reset_position,
            apply_to_all: ButtonElement::with_font(
                FontId::PlayBold18,
                None,
                "Apply to all text",
                x + w - 120,
                y + n5 + 4,
                110,
                28,
                jc(-12418828),
                scale,
            ),
            lists,
            global,
        }
    }

    /// `ModuleManager.keybinds`' settings: those of every mod's key
    /// binding widgets.
    fn keybinds(&self) -> Vec<Target> {
        self.lists
            .iter()
            .flatten()
            .flatten()
            .filter_map(|w| match w {
                Widget::Keybind(k) => Some(k.target),
                _ => None,
            })
            .collect()
    }
}

/// `ModuleListElement`: the mod list, the CheatBreaker settings or one
/// mod's settings.
pub struct ModuleListElement {
    pub b: Bounds,
    pub scroll: Scroll,
    /// `module`: indexes `Cb::modules`; `None` is the mod list, or the
    /// CheatBreaker settings while `reset_color` is set.
    pub module: Option<usize>,
    /// `scrollableElement`: the panel the back arrow returns to.
    pub back: Option<Panel>,
    /// `resetColor`: the CheatBreaker settings are shown.
    pub reset_color: bool,
    /// Built on first use.
    pages: Option<Pages>,
    /// `ModuleAutoText.activeKeybindName`, which the text fields share.
    active: ActiveKeybind,
}

impl ModuleListElement {
    /// `new ModuleListElement(playerMods, scale, x, y, width, height)`.
    pub fn new(scale: f32, x: i32, y: i32, width: i32, height: i32) -> Self {
        let mut b = Bounds::new(scale);
        b.set_dimensions(x, y, width, height);
        ModuleListElement {
            b,
            scroll: Scroll::new(x, y),
            module: None,
            back: None,
            reset_color: false,
            pages: None,
            active: ActiveKeybind::default(),
        }
    }

    /// The widgets of the page shown, if it has any.
    fn page_mut(&mut self) -> Option<&mut Vec<Widget>> {
        let p = self.pages.as_mut()?;
        if self.module.is_none() && !self.reset_color {
            None
        } else if self.reset_color {
            Some(&mut p.global)
        } else {
            p.lists.get_mut(self.module?)?.as_mut()
        }
    }

    /// A mouse button went down over the editor (`Mouse.getEventButton`),
    /// for the key binding widgets of the page shown.
    pub fn mouse_event(&mut self, button: i32) {
        if let Some(list) = self.page_mut() {
            for w in list {
                w.mouse_event(button);
            }
        }
    }

    /// What `new HudLayoutEditorGui()` leaves the panel after "Reset
    /// Settings": widgets built again from the settings, and the scrolling
    /// from the start (`sendBackToModuleList`, which the request carries,
    /// then sets the page and the scroll).
    fn renew(&mut self) {
        self.scroll = Scroll::new(self.scroll.x2, self.scroll.y2);
        self.b.y_offset = 0;
        self.pages = None;
    }

    fn draw_pages(
        &mut self,
        p: &mut Pages,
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
            height: h,
            ..
        } = self.b;
        let dark = cx.dark();
        let fonts = cx.ctx.fonts;
        round_rect(
            l,
            x as f64,
            y as f64,
            (x + w) as f64,
            (y + h + 2) as f64,
            8.0,
            pick(dark, DARK_BACKGROUND_4, LIGHT_BACKGROUND_4),
        );
        let inside = self.is_mouse_inside(cx, mouse_x, mouse_y);
        self.scroll.begin(l, &self.b, inside);
        cx.ctx.cb.last_setting_scroll = self.scroll.scroll_amount as f32;
        let dull = pick(dark, DARK_DULL_TEXT, LIGHT_DULL_TEXT);
        let text4 = pick(dark, DARK_TEXT_4, LIGHT_TEXT_4);
        let text2 = pick(dark, DARK_TEXT_2, LIGHT_TEXT_2);
        if self.module.is_none() && !self.reset_color {
            self.scroll.scroll_height = 72;
            p.global_row.set_dimensions(x + 4, y + 4, w - 12, 18);
            p.global_row.b.y_offset = self.scroll.scroll_amount;
            p.global_row.draw(l, cx, mouse_x, mouse_y, partial);
            self.scroll.scroll_height += p.global_row.height();
            for (i, row) in p.rows.iter_mut().enumerate() {
                row.set_dimensions(x + 4, y + 24 + i as i32 * 20, w - 12, 18);
                row.b.y_offset = self.scroll.scroll_amount;
                row.draw(l, cx, mouse_x, mouse_y, partial);
                self.scroll.scroll_height += row.height();
            }
        } else if self.reset_color {
            gui_rect_i(
                l,
                x + 32,
                y + 4,
                x + 33,
                y + h.max(self.scroll.scroll_height) - 4,
                dull,
            );
            self.scroll.scroll_height = 25;
            p.back.set_dimensions(x + 2, y + 2, 28, 28);
            p.back.b.y_offset = self.scroll.scroll_amount;
            p.back.draw(l, cx, mouse_x, mouse_y, partial);
            fonts.ubuntu_medium_16.draw(
                l,
                "CHEATBREAKER SETTINGS",
                (x + 38) as f32,
                (y + 6) as f32,
                text4,
            );
            gui_rect_i(l, x + 38, y + 17, x + w - 6, y + 18, dull);
            let mut n3 = 0;
            for wd in p.global.iter_mut() {
                if hidden(cx.ctx.cb, wd) {
                    continue;
                }
                let wh = wd.height();
                wd.set_dimensions(x + 38, y + 22 + n3, w - 40, wh);
                wd.bounds_mut().y_offset = self.scroll.scroll_amount;
                wd.draw(l, cx, mouse_x, mouse_y, partial);
                n3 += 2 + wd.height();
                self.scroll.scroll_height += 2 + wd.height();
            }
            p.apply_to_all.b.y_offset = self.scroll.scroll_amount;
            p.apply_to_all
                .set_dimensions(x + w - 118, y + self.scroll.scroll_height, 100, 20);
            p.apply_to_all.draw(l, cx, mouse_x, mouse_y, partial);
            self.scroll.scroll_height += 24;
        } else if let Some(mi) = self.module {
            gui_rect_i(
                l,
                x + 32,
                y + 4,
                x + 33,
                y + h.max(self.scroll.scroll_height) - 4,
                dull,
            );
            self.scroll.scroll_height = 37;
            p.back.set_dimensions(x + 2, y + 2, 28, 28);
            p.back.b.y_offset = self.scroll.scroll_amount;
            p.back.draw(l, cx, mouse_x, mouse_y, partial);
            p.reset_settings.set_dimensions(x + w - 80, y + 7, 70, 10);
            p.reset_settings.b.y_offset = self.scroll.scroll_amount;
            p.reset_settings.draw(l, cx, mouse_x, mouse_y, partial);
            if cx.ctx.cb.modules[mi].anchor.is_some() {
                // CheatBreaker made the button if any mod was on the HUD.
                if let Some(rp) = p.reset_position.as_mut() {
                    rp.set_dimensions(x + w - 150, y + 7, 70, 10);
                    rp.b.y_offset = self.scroll.scroll_amount;
                    rp.draw(l, cx, mouse_x, mouse_y, partial);
                }
            }
            let m = &cx.ctx.cb.modules[mi];
            let name = m.name;
            let (description, creators) = (m.description, m.creators.clone());
            let empty = m.settings.is_empty();
            cx.ctx.cb.current_module = Some(name.to_string());
            let font = &fonts.ubuntu_medium_16;
            font.draw(
                l,
                &format!("{name} Settings").to_uppercase(),
                (x + 38) as f32,
                (y + 6) as f32,
                text4,
            );
            gui_rect_i(l, x + 38, y + 17, x + w - 12, y + 18, dull);
            let (has_desc, has_creators) = (!description.is_empty(), !creators.is_empty());
            if has_desc {
                font.draw(l, description, (x + 38) as f32, (y + 19) as f32, text4);
                if has_creators {
                    font.draw(
                        l,
                        &creators_line(&creators),
                        (x + 38) as f32,
                        (y + 28) as f32,
                        text4,
                    );
                    gui_rect_i(l, x + 38, y + 39, x + w - 12, y + 40, dull);
                } else {
                    gui_rect_i(l, x + 38, y + 30, x + w - 12, y + 31, dull);
                }
            }
            if name == mods::MINIMAP {
                // The key comes from VoxelMap's options, which the port
                // lacks: CheatBreaker's fallback text.
                font.draw(
                    l,
                    "PRESS 'M' INGAME FOR ZAN'S MINIMAP OPTIONS.",
                    (x + 38) as f32,
                    (y + 44) as f32,
                    text2,
                );
                self.scroll
                    .end(l, &self.b, mouse_x, mouse_y, cx.ctx.mouse_down[0]);
                return;
            }
            let top = settings_top(has_desc, has_creators);
            if empty {
                font.draw(
                    l,
                    &format!("{} DOES NOT HAVE ANY OPTIONS.", name.to_uppercase()).to_uppercase(),
                    (x + 38) as f32,
                    (y + top) as f32,
                    text2,
                );
            }
            let mut n4 = 0;
            if let Some(list) = p.lists[mi].as_mut() {
                for wd in list.iter_mut() {
                    if hidden(cx.ctx.cb, wd) {
                        continue;
                    }
                    let wh = wd.height();
                    wd.set_dimensions(x + 38, y + top + n4, w - 40, wh);
                    wd.bounds_mut().y_offset = self.scroll.scroll_amount;
                    wd.draw(l, cx, mouse_x, mouse_y, partial);
                    n4 += 2 + wd.height();
                    self.scroll.scroll_height += 2 + wd.height();
                }
            }
            self.scroll.scroll_height += header_extra(has_desc, has_creators);
        }
        self.scroll
            .end(l, &self.b, mouse_x, mouse_y, cx.ctx.mouse_down[0]);
    }

    /// `handleMouseClick` up to the scrollbar; true when "Reset Settings"
    /// replaced the panel.
    fn click_pages(
        &mut self,
        p: &mut Pages,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        button: i32,
    ) -> bool {
        let mut renew = false;
        if self.module.is_none() && !self.reset_color {
            if p.global_row.is_mouse_inside(cx, mouse_x, mouse_y) {
                cx.ctx.play("gui.button.press");
                self.reset_color = true;
                self.scroll.scroll_amount = 0;
                self.scroll.start_position = 0.0;
                self.b.y_offset = 0;
            } else {
                for row in &p.rows {
                    if !row.is_mouse_inside(cx, mouse_x, mouse_y)
                        || !has_settings(cx.ctx.cb, row.module)
                    {
                        continue;
                    }
                    if row.grabs_thumb(&self.scroll, mouse_x, mouse_y, button) {
                        self.scroll.hovering = true;
                    }
                    self.module_mouse_click(cx, row.module);
                }
            }
        } else if !p.back.is_mouse_inside(cx, mouse_x, mouse_y) {
            // On the CheatBreaker settings the button is not drawn but
            // keeps its last place, and CheatBreaker throws on the missing
            // mod; nothing happens here.
            if let (true, Some(mi)) = (
                p.reset_settings.is_mouse_inside(cx, mouse_x, mouse_y),
                self.module,
            ) {
                cx.ctx.play("gui.button.press");
                reset_settings(cx.ctx.cb, &p.keybinds(), mi);
                // `keystrokesMod.updateKeyElements()`: Key Strokes lays its
                // keys out again whenever their layout changes.
                let cb = &*cx.ctx.cb;
                let module = cb
                    .current_module
                    .as_deref()
                    .and_then(|n| cb.module_index(n));
                let scroll = Some(cb.last_setting_scroll as i32);
                cx.request(Request::OpenSettings {
                    module,
                    back: Some(Panel::Modules),
                    scroll,
                    reset_color: false,
                });
                renew = true;
            }
            if let Some(rp) = &p.reset_position
                && rp.is_mouse_inside(cx, mouse_x, mouse_y)
            {
                cx.ctx.play("gui.button.press");
                // Without a mod, CheatBreaker's `NullPointerException`
                // is caught after the click.
                if let Some(mi) = self.module {
                    let m = &mut cx.ctx.cb.modules[mi];
                    m.set_translations(m.default_x_translation, m.default_y_translation);
                    let anchor = m.default_anchor;
                    cx.ctx.cb.set_anchor(mi, anchor);
                }
            }
            let list = self
                .module
                .and_then(|mi| p.lists.get_mut(mi))
                .and_then(|l| l.as_mut());
            if let Some(list) = list {
                // Hidden settings keep the place they were last drawn at,
                // and take clicks there.
                for wd in list.iter_mut() {
                    if wd.is_mouse_inside(cx, mouse_x, mouse_y) {
                        wd.mouse_click(cx, mouse_x, mouse_y, button);
                    }
                }
            } else if self.reset_color {
                if p.apply_to_all.is_mouse_inside(cx, mouse_x, mouse_y) {
                    for _ in 0..apply_default_color(cx.ctx.cb) {
                        cx.ctx.play("gui.button.press");
                    }
                } else {
                    for wd in p.global.iter_mut() {
                        if wd.is_mouse_inside(cx, mouse_x, mouse_y) {
                            wd.mouse_click(cx, mouse_x, mouse_y, button);
                        }
                    }
                }
            }
        } else {
            cx.ctx.play("gui.button.press");
            self.module = None;
            self.reset_color = false;
            if let Some(back) = self.back {
                cx.request(Request::Show(Some(back)));
            }
        }
        renew
    }
}

impl Element for ModuleListElement {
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
        let saved = l.color();
        let mut p = match self.pages.take() {
            Some(p) => p,
            None => Pages::new(cx.ctx.cb, &self.b, &self.active),
        };
        self.draw_pages(&mut p, l, cx, mouse_x, mouse_y, partial);
        self.pages = Some(p);
        l.set_color(saved[0], saved[1], saved[2], saved[3]);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, button: i32) {
        let mut p = match self.pages.take() {
            Some(p) => p,
            None => Pages::new(cx.ctx.cb, &self.b, &self.active),
        };
        let renew = self.click_pages(&mut p, cx, mouse_x, mouse_y, button);
        self.scroll.mouse_click(&self.b, mouse_x, mouse_y, button);
        // The rest of the click went to the panel "Reset Settings" left
        // behind.
        if renew {
            self.renew();
        } else {
            self.pages = Some(p);
        }
    }

    /// CheatBreaker's `keyTyped` does nothing here; the port hands the
    /// key to the key binding widgets of the page shown (Escape closes
    /// the editor instead).
    fn key_typed(&mut self, _cx: &mut ElemCtx, _c: char, key: i32) {
        if key == 1 {
            return;
        }
        if let Some(list) = self.page_mut() {
            for w in list {
                w.key_event(key);
            }
        }
    }

    fn on_scroll(&mut self, n: i32) {
        self.scroll.wheel(&self.b, n);
    }
}

impl ScrollPanel for ModuleListElement {
    fn scroll(&self) -> &Scroll {
        &self.scroll
    }

    fn scroll_mut(&mut self) -> &mut Scroll {
        &mut self.scroll
    }

    fn has_settings(&self, cb: &Cb, module: usize) -> bool {
        has_settings(cb, module)
    }

    fn module_mouse_click(&mut self, cx: &mut ElemCtx, module: usize) {
        cx.ctx.play("gui.button.press");
        self.scroll.scroll_amount = 0;
        self.scroll.start_position = 0.0;
        self.b.y_offset = 0;
        self.module = Some(module);
        self.back = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::module::{Module, TOGGLE_KEYBIND};
    use crate::cb::setting::Setting;

    fn temp_cb(tag: &str) -> (Cb, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("cb-module-list-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cb = Cb::new(&dir);
        cb.load();
        (cb, dir)
    }

    #[test]
    fn rows_highlight_in_java_steps() {
        // 60 fps: 790 / 61.
        let f2 = 790.0 / 61.0;
        assert_eq!(row_step(0, f2, true), 12);
        assert_eq!(row_step(60, f2, true), 72);
        // A step that would reach 75 is not taken.
        assert_eq!(row_step(70, f2, true), 70);
        assert_eq!(row_step(74, 1.0, true), 74);
        assert_eq!(row_step(20, f2, false), 7);
        assert_eq!(row_step(10, f2, false), 0);
        assert_eq!(row_step(0, f2, false), 0);
    }

    #[test]
    fn the_header_moves_the_settings_down() {
        assert_eq!(settings_top(false, false), 22);
        assert_eq!(settings_top(false, true), 22);
        assert_eq!(settings_top(true, false), 35);
        assert_eq!(settings_top(true, true), 44);
        assert_eq!(header_extra(true, true), 13);
        assert_eq!(header_extra(true, false), 0);
        assert_eq!(header_extra(false, true), -13);
        assert_eq!(creators_line(&["Zan"]), "Original Creator: Zan");
        assert_eq!(creators_line(&["a", "b"]), "Original Creators: a, b");
    }

    #[test]
    fn a_rows_thumb_check_never_hits() {
        let mut row = ModuleSettingsElement::new(0, 0.5);
        row.set_dimensions(4, 24, 358, 18);
        let mut scroll = Scroll::new(0, 0);
        for (height, amount) in [(162, 0), (162, -40), (500, -200), (0, 0)] {
            scroll.scroll_height = height;
            scroll.scroll_amount = amount;
            for mx in 0..200 {
                for my in -100..100 {
                    assert!(!row.grabs_thumb(&scroll, mx, my, 0));
                }
            }
        }
    }

    #[test]
    fn mods_with_settings_open() {
        let mut cb = Cb::new(std::path::Path::new("."));
        assert!((0..cb.modules.len()).all(|i| has_settings(&cb, i)));
        let mut m = Module::new("Bare");
        m.settings = Default::default();
        cb.modules.push(m);
        assert!(!has_settings(&cb, cb.modules.len() - 1));
        let mut m = Module::new(mods::MINIMAP);
        m.settings = Default::default();
        cb.modules.push(m);
        assert!(has_settings(&cb, cb.modules.len() - 1));
    }

    #[test]
    fn the_pages_are_built_like_the_constructor() {
        let mut cb = Cb::new(std::path::Path::new("."));
        cb.modules.push(Module::new(mods::MINIMAP));
        let mut b = Bounds::new(0.5);
        b.set_dimensions(622, 254, 370, 205);
        let active = ActiveKeybind::default();
        let p = Pages::new(&cb, &b, &active);
        assert_eq!(p.rows.len(), cb.modules.len());
        assert!(p.lists.last().unwrap().is_none());
        assert!(p.lists[0].is_some());
        let heights: i32 = p.global.iter().map(|w| w.height()).sum();
        assert_eq!(p.apply_to_all.b.y, 254 + 25 + heights + 4);
        assert_eq!(p.apply_to_all.b.x, 622 + 370 - 120);
        assert_eq!(p.back.b.width, 28);
        let anchored = cb.modules.iter().any(|m| m.anchor.is_some());
        assert_eq!(p.reset_position.is_some(), anchored);
        // Every key binding widget is a binding of some mod.
        assert!(
            p.keybinds()
                .iter()
                .all(|&(o, i)| cb.settings(o).0[i].name.ends_with("Keybind"))
        );
    }

    #[test]
    fn reset_settings_unbinds_every_mod() {
        let (mut cb, dir) = temp_cb("reset");
        let mut m = Module::new("Test");
        m.push(Setting::new("First Keybind", 7));
        m.push(Setting::new("Size", 2.0f32).range(1.0f32, 3.0f32));
        m.push(Setting::new("Last Keybind", 5));
        cb.modules.push(m);
        let mi = cb.modules.len() - 1;
        let other = cb.module_index(mods::POTION_EFFECTS).unwrap();
        let toggle = cb.modules[other].settings.index(TOGGLE_KEYBIND).unwrap();
        cb.modules[other].settings.0[toggle].value = Value::Int(3);
        cb.modules[other].settings.0[toggle].has_mouse_bind = true;
        let size = cb.modules[mi].settings.index("Size").unwrap();
        cb.modules[mi].settings.0[size].value = Value::Float(2.5);
        let own_toggle = cb.modules[mi].settings.index(TOGGLE_KEYBIND).unwrap();
        cb.modules[mi].settings.0[own_toggle].key_code = 30;
        cb.modules[mi].settings.0[own_toggle].has_keycode = true;
        let first = cb.modules[mi].settings.index("First Keybind").unwrap();
        let last = cb.modules[mi].settings.index("Last Keybind").unwrap();
        let keybinds = vec![
            (Owner::Module(other), toggle),
            (Owner::Module(mi), first),
            (Owner::Module(mi), last),
        ];
        assert_eq!(
            cb.active_profile().map(|p| p.name.as_str()),
            Some("default")
        );
        reset_settings(&mut cb, &keybinds, mi);
        // Another mod's binding is unbound too.
        let s = &cb.modules[other].settings.0[toggle];
        assert_eq!((s.int(), s.has_mouse_bind), (0, false));
        let own = &cb.modules[mi].settings;
        assert_eq!(own.0[size].value, Value::Float(2.0));
        assert_eq!(
            (own.0[own_toggle].key_code, own.0[own_toggle].has_keycode),
            (0, true)
        );
        // Unbound again after its own reset; the last setting keeps its
        // default.
        assert_eq!(own.0[first].int(), 0);
        assert_eq!(own.0[last].int(), 5);
        // Unbinding is a change: the default profile was left.
        assert_eq!(
            cb.active_profile().map(|p| p.name.as_str()),
            Some("Profile 1")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn apply_to_all_skips_backgrounds() {
        let (mut cb, dir) = temp_cb("apply");
        let mut m = Module::new("Test");
        m.push(Setting::color("Text Color", -1));
        m.push(Setting::color("Background Color", 0x6F00_0000));
        m.push(Setting::new("Colors", 4));
        cb.modules.push(m);
        let mi = cb.modules.len() - 1;
        let dc = cb.global.index(global::DEFAULT_COLOR).unwrap();
        cb.global.0[dc].value = Value::Int(-16711936);
        let expected = cb
            .modules
            .iter()
            .flat_map(|m| m.settings.iter())
            .filter(|s| {
                let lower = s.name.to_lowercase();
                matches!(s.value, Value::Int(_))
                    && lower.contains("color")
                    && !lower.contains("background")
            })
            .count();
        assert_eq!(apply_default_color(&mut cb), expected);
        let s = &cb.modules[mi].settings;
        assert_eq!(s.get("Text Color").int(), -16711936);
        assert_eq!(s.get("Background Color").int(), 0x6F00_0000);
        // Any integer named like a colour takes it.
        assert_eq!(s.get("Colors").int(), -16711936);
        let _ = std::fs::remove_dir_all(dir);
    }
}
