//! `ui.module.HudLayoutEditorGui`: CheatBreaker's mod menu, opened with
//! Right Shift ("Open Menu") or the pause menu's "Mods" button. The HUD
//! mods show as boxes to drag, select, resize and snap together; the
//! "Mods", cog and profiles buttons slide the panels in under them
//! (`modulesElement`, `settingsElement`, `profilesElement`). Also
//! `ModulePosition`, `ModuleActionData` and `ModuleDataHolder`.
//!
//! Left out: the "GUI Blur" shader (`renderBlur`), the bug report's text
//! field and its sending (the button still draws and toggles), the staff
//! mods and their panel, and VoxelMap's `hide` option (the minimap is not
//! ported). Java's statics `draggingModule` and `allMenusClosed` are
//! fields here; `initGui` resets both either way.

use super::element::{ButtonElement, ElemCtx, Element, ScrollPanel, java_round};
use super::module_list::ModuleListElement;
use super::preview::ModulePreviewContainer;
use super::profiles::ProfilesListElement;
use super::timsort;
use super::{Panel, Request};
use crate::cb::anchor::{GuiAnchor, Position, anchor_at, snap_offset};
use crate::cb::mods::{CHAT, MINIMAP, PLAYER_LIST};
use crate::cb::module::{Module, SCALE};
use crate::cb::setting::{Value, java_float};
use crate::cb::{Cb, Notification, Owner, global};
use crate::gui::cb_menu::merge;
use crate::gui::fade::jc;
use crate::gui::render_util::{render_icon, render_icon_rect, rounded_rect};
use crate::gui::{Action, Ctx, Fonts, Key, Screen, Ui};
use mc_render::{CbFont, DrawList, TextureId};

const PRESS: &str = "gui.button.press";
/// Java's `-1`.
const WHITE: u32 = 0xFFFF_FFFF;
/// `miniMapMod.getVoxelMap().getMapOptions().hide`: VoxelMap is not
/// ported, so the option is never on.
const MINIMAP_HIDE: bool = false;
/// `Keyboard.KEY_LEFT`, `KEY_RIGHT`, `KEY_UP`, `KEY_DOWN`.
const KEY_LEFT: i32 = 203;
const KEY_RIGHT: i32 = 205;
const KEY_UP: i32 = 200;
const KEY_DOWN: i32 = 208;
/// The buttons' highlight (`-12418828`).
const BLUE: u32 = jc(-12418828);
/// The snapping guides (`-3596854`).
const GUIDE: u32 = jc(-3596854);
/// The frame round the screen while a mod is dragged (`-15599126`).
const EDGE: u32 = jc(-15599126);
/// `guiElements` in Java's order (the staff mods' panel left out).
const PANELS: [Panel; 3] = [Panel::Modules, Panel::Settings, Panel::Profiles];
/// The range a corner drag keeps "Scale" in.
const MIN_SCALE: f32 = 1.042_105_3 * 0.479_797_96;
const MAX_SCALE: f32 = 1.896_226_4 * 0.791_044_8;

/// `notExperimentalBuild`: the build version is neither "Production" nor
/// "Preview" (the port's version is the crate's, as in
/// [`crate::gui::cb_menu::build_info`]).
fn not_experimental_build() -> bool {
    let v = env!("CARGO_PKG_VERSION");
    v != "Production" && v != "Preview"
}

/// `lo <= v && v <= hi`.
fn within(v: f32, lo: f32, hi: f32) -> bool {
    (lo..=hi).contains(&v)
}

/// `lo < v && v < hi`.
fn between(v: f32, lo: f32, hi: f32) -> bool {
    v > lo && v < hi
}

/// The screen as the editor sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Geo {
    /// `this.width` / `this.height`.
    sw: i32,
    sh: i32,
    /// `scaledResolution.getScaleFactor()`.
    gui_sf: u32,
    /// `CheatBreaker.getScaleFactor()`.
    sf: f32,
    /// `1 / CheatBreaker.getScaleFactor()`.
    scale: f32,
    /// `mc.displayWidth` / `displayHeight`.
    display: (u32, u32),
}

impl Geo {
    fn new(sw: i32, sh: i32, gui_sf: u32, sf: f32) -> Self {
        Geo {
            sw,
            sh,
            gui_sf,
            sf,
            scale: 1.0 / sf,
            display: (sw as u32 * gui_sf, sh as u32 * gui_sf),
        }
    }

    fn of(ctx: &Ctx) -> Self {
        let res = ctx.resolution();
        let sf = ctx
            .cb
            .scale_factor(ctx.settings.gui_scale, res.scale_factor);
        Geo {
            display: ctx.display,
            ..Geo::new(res.width as i32, res.height as i32, res.scale_factor, sf)
        }
    }

    /// `(int)((float)this.width / scale)`: the width in editor units.
    fn n5(&self) -> i32 {
        (self.sw as f32 / self.scale) as i32
    }

    fn n6(&self) -> i32 {
        (self.sh as f32 / self.scale) as i32
    }

    /// `module.masterScale()`.
    fn ms(&self, cb: &Cb, i: usize) -> f32 {
        cb.modules[i].master_scale(&cb.global, self.sf)
    }

    /// `module.getScaledPoints(scaledResolution, translated)`.
    fn pts(&self, cb: &Cb, i: usize, translated: bool) -> [f32; 2] {
        let ms = self.ms(cb, i);
        cb.modules[i].scaled_points(self.sw, self.sh, ms, translated)
    }
}

/// `ModulePosition`: a selected mod and where the mouse holds it (the
/// mouse minus the mod's translation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulePosition {
    /// An index into `Cb::modules`.
    pub module: usize,
    pub x: f32,
    pub y: f32,
}

/// `ModuleActionData`: the anchors and translations of the selected mods,
/// for undo and redo. The "scale" it keeps is `masterScale()`, which undo
/// writes back into "Scale", as CheatBreaker does.
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleActionData {
    /// The mod, its anchor, x and y translation and `masterScale()`.
    entries: Vec<(usize, GuiAnchor, f32, f32, f32)>,
}

impl ModuleActionData {
    /// `new ModuleActionData(editor, positions)`: mods off the HUD are
    /// left out.
    fn new(cb: &Cb, sf: f32, positions: &[ModulePosition]) -> Self {
        let entries = positions
            .iter()
            .filter_map(|p| {
                let m = &cb.modules[p.module];
                m.anchor.map(|a| {
                    (
                        p.module,
                        a,
                        m.x_translation,
                        m.y_translation,
                        m.master_scale(&cb.global, sf),
                    )
                })
            })
            .collect();
        ModuleActionData { entries }
    }

    /// The loop of Ctrl+Z / Ctrl+Y: `setAnchor`, `setTranslations`,
    /// `scale.setValue`.
    fn apply(&self, cb: &mut Cb) {
        for &(i, anchor, x, y, v) in &self.entries {
            cb.set_anchor(i, Some(anchor));
            cb.modules[i].set_translations(x, y);
            set_scale(cb, i, v);
        }
    }
}

/// `module.data.ScreenLocation`: the corner a resize holds still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenLocation {
    RightBottom,
    LeftBottom,
    RightTop,
    LeftTop,
}

/// `ModuleDataHolder`: a mod being resized by a corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModuleDataHolder {
    pub module: usize,
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub location: ScreenLocation,
    /// "Scale" when the corner was grabbed.
    pub scale: f32,
    /// The anchor then, which the release puts back.
    pub anchor: Option<GuiAnchor>,
}

impl ModuleDataHolder {
    fn new(cb: &Cb, module: usize, location: ScreenLocation, mouse_x: i32, mouse_y: i32) -> Self {
        let m = &cb.modules[module];
        ModuleDataHolder {
            module,
            mouse_x,
            mouse_y,
            location,
            scale: m.settings.float(SCALE),
            anchor: m.anchor,
        }
    }
}

/// The editor's panels.
struct Panels {
    modules: ModulePreviewContainer,
    settings: ModuleListElement,
    profiles: ProfilesListElement,
}

impl Panels {
    fn get(&self, p: Panel) -> &dyn ScrollPanel {
        match p {
            Panel::Modules => &self.modules,
            Panel::Settings => &self.settings,
            Panel::Profiles => &self.profiles,
        }
    }

    fn get_mut(&mut self, p: Panel) -> &mut dyn ScrollPanel {
        match p {
            Panel::Modules => &mut self.modules,
            Panel::Settings => &mut self.settings,
            Panel::Profiles => &mut self.profiles,
        }
    }
}

/// What the editor's own handlers use of [`Ctx`]: the mods, the sounds
/// and the modifier keys.
struct Io<'a> {
    cb: &'a mut Cb,
    sounds: &'a mut Vec<String>,
    /// `isCtrlKeyDown` / `isShiftKeyDown`.
    ctrl: bool,
    shift: bool,
}

impl<'a> Io<'a> {
    fn of(ctx: &'a mut Ctx) -> Self {
        Io {
            ctrl: ctx.ctrl,
            shift: ctx.shift,
            cb: &mut *ctx.cb,
            sounds: &mut *ctx.sounds,
        }
    }

    /// `playSound(PositionedSoundRecord.func_147674_a("gui.button.press"))`.
    fn press(&mut self) {
        self.sounds.push(PRESS.to_string());
    }
}

/// `java.awt.Rectangle.intersects`, overflow checks included.
fn intersects(t: [i32; 4], r: [i32; 4]) -> bool {
    let [tx, ty, mut tw, mut th] = t;
    let [rx, ry, mut rw, mut rh] = r;
    if rw <= 0 || rh <= 0 || tw <= 0 || th <= 0 {
        return false;
    }
    rw = rw.wrapping_add(rx);
    rh = rh.wrapping_add(ry);
    tw = tw.wrapping_add(tx);
    th = th.wrapping_add(ty);
    (rw < rx || rw > tx) && (rh < ry || rh > ty) && (tw < tx || tw > rx) && (th < ty || th > ry)
}

/// The sort's distance from `r` to the dragged mod's box `r2`, in
/// Java's `int`s.
fn distance(r: [i32; 4], r2: [i32; 4]) -> f32 {
    let f = r[0]
        .wrapping_sub(r2[0])
        .wrapping_abs()
        .wrapping_sub(r2[2] / 2)
        .max(0) as f32;
    let f2 = r[1]
        .wrapping_sub(r2[1])
        .wrapping_abs()
        .wrapping_sub(r2[3] / 2)
        .max(0) as f32;
    f * f + f2 * f2
}

/// The top-left corner and size of a mod's box in GUI pixels, as the
/// sort's `Rectangle`s cut them to `int`s; `swap` gives the height as the
/// width and the width as the height, as Java does for the mods compared.
fn sort_rect(cb: &Cb, g: &Geo, i: usize, swap: bool) -> [i32; 4] {
    let m = &cb.modules[i];
    let ms = g.ms(cb, i);
    let a = g.pts(cb, i, true);
    let (w, h) = if swap {
        (m.height, m.width)
    } else {
        (m.width, m.height)
    };
    [
        (a[0] * ms) as i32,
        (a[1] * ms) as i32,
        (w * ms) as i32,
        (h * ms) as i32,
    ]
}

/// `this.modules.sort(...)` while a mod is dragged: the farthest from it
/// first. The comparator breaks the contract, and `TimSort` may give up
/// half way; Java prints the exception and keeps the list as it is.
fn sort_by_distance(modules: &mut [usize], cb: &Cb, g: &Geo, dragging: usize) {
    let rects: Vec<Option<[i32; 4]>> = (0..cb.modules.len())
        .map(|i| cb.modules[i].anchor.map(|_| sort_rect(cb, g, i, true)))
        .collect();
    let target = sort_rect(cb, g, dragging, false);
    let _ = timsort::sort(modules, |&a, &b| {
        if a == dragging || b == dragging {
            return 0;
        }
        let (Some(r1), Some(r2)) = (rects[a], rects[b]) else {
            return 0;
        };
        if distance(r1, target) > distance(r2, target) {
            -1
        } else {
            1
        }
    });
}

/// `lIIIIlIIllIIlIIlIIIlIIllI(module, f, arrf, n)`: keep a translation 2
/// units inside the left and right edges.
fn clamp_x(sw: i32, f: f32, arrf: [f32; 2], ms: f32, n: i32) -> f32 {
    let f3 = 2.0f32;
    if f + arrf[0] * ms < f3 {
        -arrf[0] * ms + f3
    } else if f + arrf[0] * ms + n as f32 > sw as f32 - f3 {
        sw as f32 - arrf[0] * ms - n as f32 - f3
    } else {
        f
    }
}

/// `lIIIIIIIIIlIllIIllIlIIlIl(module, f, arrf, n)`: the same for the top
/// and bottom edges.
fn clamp_y(sh: i32, f: f32, arrf: [f32; 2], ms: f32, n: i32) -> f32 {
    let f3 = 2.0f32;
    if f + arrf[1] * ms < f3 {
        -arrf[1] * ms + f3
    } else if f + arrf[1] * ms + n as f32 > sh as f32 - f3 {
        sh as f32 - arrf[1] * ms - n as f32 - f3
    } else {
        f
    }
}

/// `Gui.drawRectWithOutline(x1, y1, x2, y2, thickness, outline, body)`:
/// the outline inside the box.
#[allow(clippy::too_many_arguments)] // mirrors the Java signature
fn draw_rect_with_outline(
    l: &mut DrawList,
    f: f32,
    f2: f32,
    f3: f32,
    f4: f32,
    f5: f32,
    outline: u32,
    body: u32,
) {
    l.rect(f + f5, f2 + f5, f3 - f5, f4 - f5, body);
    l.rect(f, f2 + f5, f + f5, f4 - f5, outline);
    l.rect(f3 - f5, f2 + f5, f3, f4 - f5, outline);
    l.rect(f, f2, f3, f2 + f5, outline);
    l.rect(f, f4 - f5, f3, f4, outline);
}

/// `module.scale.setValue(v)`.
fn set_scale(cb: &mut Cb, i: usize, v: f32) {
    if let Some(k) = cb.modules[i].settings.index(SCALE) {
        cb.set_value(Owner::Module(i), k, Value::Float(v));
    }
}

/// `lIIIIlIIllIIlIIlIIIlIIllI(module, anchor, x, y, resolution)`: move
/// the mod to another anchor without moving it on screen.
fn change_anchor(cb: &mut Cb, g: &Geo, i: usize, anchor: Option<GuiAnchor>) {
    if anchor != cb.modules[i].anchor {
        let a = g.pts(cb, i, true);
        cb.set_anchor(i, anchor);
        let b = g.pts(cb, i, false);
        let ms = g.ms(cb, i);
        cb.modules[i].set_translations(a[0] * ms - b[0] * ms, a[1] * ms - b[1] * ms);
    }
}

/// The resize half of `drawScreen`: "Scale" follows the mouse from the
/// corner grabbed, to two decimals.
fn resize(cb: &mut Cb, dh: &ModuleDataHolder, mouse_x: i32, mouse_y: i32) {
    let (dx, dy) = (mouse_x - dh.mouse_x, mouse_y - dh.mouse_y);
    let f12 = match dh.location {
        ScreenLocation::RightBottom => dh.scale - (dy + dx) as f32 / 115.0,
        ScreenLocation::LeftTop => dh.scale + (dy + dx) as f32 / 115.0,
        ScreenLocation::RightTop => dh.scale - (dx - dy) as f32 / 115.0,
        ScreenLocation::LeftBottom => dh.scale + (dx - dy) as f32 / 115.0,
    };
    if (MIN_SCALE..=MAX_SCALE).contains(&f12) {
        set_scale(
            cb,
            dh.module,
            (java_round(f12 as f64 * 100.0) / 100.0) as f32,
        );
    }
}

/// `module == miniMapMod`.
fn is_minimap(m: &Module) -> bool {
    m.name == MINIMAP
}

/// `module.getName().contains("Zans") && ...getMapOptions().hide`.
fn hidden_minimap(m: &Module) -> bool {
    m.name.contains("Zans") && MINIMAP_HIDE
}

/// The test `dragModule` and the box drawing start with: off the HUD,
/// off, the minimap, or hidden with "Toggle HUD Keybind".
fn skipped(m: &Module) -> bool {
    m.anchor.is_none() || !m.enabled || is_minimap(m) || (!m.not_render_hud && !m.render_hud)
}

/// `new Color(r, g, b, a).getRGB()` for float components.
fn awt_color(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let c = |v: f32| ((v * 255.0 + 0.5) as i32 as u32) & 255;
    (c(a) << 24) | (c(r) << 16) | (c(g) << 8) | c(b)
}

/// `RenderUtil.startScissorBox(n, n2, n3, n4, f, n5)`: Java's
/// `glScissor` counts from the bottom of the display; this is the same
/// box from the top, cut to the display's top left.
fn scissor_rect(n: i32, n2: i32, n3: i32, n4: i32, f: f32, n5: i32, display_h: u32) -> [u32; 4] {
    let n6 = n4 - n2;
    let n7 = n3 - n;
    let n8 = n5 - n4;
    let x = (n as f32 * f) as i32;
    let y = (n8 as f32 * f) as i32;
    let w = (n7 as f32 * f) as i32;
    let h = (n6 as f32 * f) as i32;
    let top = display_h as i32 - y - h;
    let left = x.max(0);
    let right = (x + w).max(left);
    let top_c = top.max(0);
    let bottom = (top + h).max(top_c);
    [
        left as u32,
        top_c as u32,
        (right - left) as u32,
        (bottom - top_c) as u32,
    ]
}

/// `drawShortcutString`: a key in a rounded white box.
fn shortcut(l: &mut DrawList, font: &CbFont, s: &str, x: i32, y: i32) {
    let width = font.string_width(s) as f32;
    rounded_rect(
        l,
        x as f64,
        y as f64,
        (x as f32 + width + 4.0) as f64,
        (y + 10) as f64,
        2.0,
        jc(-1073741825),
    );
    font.draw(l, s, (x + 2) as f32, y as f32, jc(-16777216));
}

/// `drawShortcutHints`: the box over the "?" button.
fn draw_shortcut_hints(l: &mut DrawList, fonts: &Fonts, g: &Geo) {
    let scale = g.scale;
    l.push();
    l.translate(4.0, g.sh as f32 - 245.0 * scale, 0.0);
    l.scale(scale, scale, scale);
    l.rect(0.0, 0.0, 240.0, 200.0, jc(-1895825408));
    fonts
        .ubuntu_medium_16
        .draw(l, "Shortcuts & Movement", 4.0, 2.0, WHITE);
    l.rect(4.0, 12.0, 234.0, 2.581_521_7 * 4.842_105_4, 0x4FFF_FFFF);
    let font = &fonts.play_regular_14;
    let (ctrl, pos) = if cfg!(target_os = "macos") {
        ("CMD", 2)
    } else {
        ("CTRL", 0)
    };
    let text = |l: &mut DrawList, s: &str, x: i32, n: i32| {
        font.draw(l, s, x as f32, n as f32, WHITE);
    };
    let mut n = 16;
    shortcut(l, font, "Mouse1", 6, n);
    text(l, "| \u{a7}bHOLD\u{a7}r Add mods to selected region", 80, n);
    n += 12;
    shortcut(l, font, "Mouse1", 6, n);
    text(l, "| \u{a7}bHOLD\u{a7}r Select & drag mods", 80, n);
    n += 12;
    shortcut(l, font, "Mouse2", 6, n);
    text(
        l,
        "| \u{a7}bCLICK\u{a7}r Reset mod to closest position",
        80,
        n,
    );
    n += 12;
    shortcut(l, font, "Mouse2", 6, n);
    text(
        l,
        "| \u{a7}bHOLD\u{a7}r Don't lock mods while dragging",
        80,
        n,
    );
    for (key, what) in [
        ("Mouse1", "| Toggle (multiple) mod selection"),
        ("A", "| Select all mods"),
        ("X", "| Remove selected mod(s) from HUD"),
        ("R", "| Reset selected mod(s) scale"),
        ("Z", "| Undo mod movements"),
        ("Y", "| Redo mod movements"),
    ] {
        n += 12;
        shortcut(l, font, ctrl, 6, n);
        text(l, "+", 30 - pos, n);
        shortcut(l, font, key, 36 - pos, n);
        text(l, what, 80, n);
    }
    n += 12;
    shortcut(l, font, "SHIFT", 6, n);
    text(l, "+", 32, n);
    shortcut(l, font, "Arrows", 38, n);
    text(l, "| Smaller mod movements", 80, n);
    n += 12;
    shortcut(l, font, ctrl, 6, n);
    text(l, "+", 30 - pos, n);
    shortcut(l, font, "Arrows", 36 - pos, n);
    text(l, "| Larger mod movements", 80, n);
    n = 172;
    shortcut(l, font, "Up", 31, n);
    n += 12;
    shortcut(l, font, "Left", 6, n);
    shortcut(l, font, "Down", 26, n);
    shortcut(l, font, "Right", 51, n);
    text(l, "| Move selected mod(s) with precision", 80, n);
    l.pop();
}

/// The "Open Menu" key (`keyBindOpenMenu.isPressed()` in
/// `Minecraft.runTick`): whether the editor opens. In streamer mode with
/// "Disable Mod Menu Keybind" it does not, and "Notify when pressed" says
/// how to open it instead.
pub fn open_menu_pressed(cb: &mut Cb) -> bool {
    let g = &cb.global;
    if g.bool(global::STREAMER_MODE) && g.bool(global::DISABLE_MOD_MENU_KEYBIND) {
        if g.bool(global::NOTIFY_WHEN_PRESSED) {
            let instruction = if g.bool(global::HOLD_MODS_BUTTON) {
                format!(
                    "hold \u{a7}6Mods\u{a7}r for \u{a7}b{} seconds",
                    java_float(g.float(global::HOLD_DURATION))
                )
            } else {
                "click \u{a7}6Mods".to_string()
            };
            cb.notifications.push(Notification {
                kind: "info",
                text: format!(
                    "Streamer mode is \u{a7}aenabled\u{a7}r! Press escape and {instruction}\u{a7}r to open the Mod Menu."
                ),
                duration_ms: 5000,
            });
        }
        return false;
    }
    true
}

/// `HudLayoutEditorGui`.
pub struct HudLayoutEditorGui {
    /// `positions`: the selected mods.
    positions: Vec<ModulePosition>,
    /// `modules`: every mod, in the order the last drag sorted them.
    modules: Vec<usize>,
    show_guides_button: ButtonElement,
    /// `helpButton`: "?", which shows the shortcuts and hides the chat.
    help_button: ButtonElement,
    bug_report_button: ButtonElement,
    /// `buttons`: "Mods", the cog and the profiles icon.
    buttons: Vec<ButtonElement>,
    /// Built by `initGui`.
    panels: Option<Panels>,
    /// `allElements`: the panel shown.
    all_elements: Option<Panel>,
    /// `currentScrollableElement`: the panel the next tick shows.
    current: Option<Panel>,
    /// `draggingModule`.
    dragging: Option<usize>,
    /// `IlIlIIIlllllIIIlIlIlIllII`: the mouse moved since the drag began.
    moved: bool,
    mouse_x2: f32,
    mouse_y2: f32,
    /// `undoList` / `redo`.
    undo: Vec<ModuleActionData>,
    redo: Vec<ModuleActionData>,
    /// `mouseX` / `mouseY`: where a selection box began, -1 for none.
    mouse_x: i32,
    mouse_y: i32,
    /// `showModSizeOutline`: the eye button hides the boxes.
    show_mod_size_outline: bool,
    data_holder: Option<ModuleDataHolder>,
    /// `isBugReportOpen` (its text field is not ported).
    bug_report_open: bool,
    /// `allMenusClosed`: the next tick closes the panel.
    all_menus_closed: bool,
    arrow_key_moves: i32,
    /// `animationPhase`: the logo's fade and slide.
    animation_phase: f32,
    /// The screen asked for opened a `ModulePlaceGui`, which comes back to
    /// a new editor with the Mods panel at its old scroll.
    placing: bool,
    /// What a handler or a draw decided for the application.
    pending: Option<Action>,
    /// `initGui` ran once: later runs are this editor shown again.
    initialised: bool,
}

impl Default for HudLayoutEditorGui {
    fn default() -> Self {
        Self::new()
    }
}

impl HudLayoutEditorGui {
    /// `new HudLayoutEditorGui()`; `initGui` builds the rest.
    pub fn new() -> Self {
        let placeholder = || ButtonElement::new(None, "", 0, 0, 0, 0, BLUE, 1.0);
        HudLayoutEditorGui {
            positions: Vec::new(),
            modules: Vec::new(),
            show_guides_button: placeholder(),
            help_button: placeholder(),
            bug_report_button: placeholder(),
            buttons: Vec::new(),
            panels: None,
            all_elements: None,
            current: None,
            dragging: None,
            moved: false,
            mouse_x2: 0.0,
            mouse_y2: 0.0,
            undo: Vec::new(),
            redo: Vec::new(),
            mouse_x: -1,
            mouse_y: -1,
            show_mod_size_outline: false,
            data_holder: None,
            bug_report_open: false,
            all_menus_closed: false,
            arrow_key_moves: 0,
            animation_phase: 0.0,
            placing: false,
            pending: None,
            initialised: false,
        }
    }

    /// The fields a new `HudLayoutEditorGui` starts with that `initGui`
    /// leaves alone.
    fn reset_instance(&mut self) {
        self.positions.clear();
        self.moved = false;
        self.mouse_x2 = 0.0;
        self.mouse_y2 = 0.0;
        self.show_mod_size_outline = false;
        self.bug_report_open = false;
        self.animation_phase = 0.0;
    }

    /// `initGui`, and what the screen that brought the editor back asked
    /// for: a new editor after `ModulePlaceGui`, or a panel
    /// ([`Cb::reopen_editor`]).
    fn init_with(&mut self, cb: &mut Cb, g: &Geo) {
        let reopen = if self.initialised {
            cb.reopen_editor.take()
        } else {
            cb.reopen_editor = None;
            None
        };
        let placing = std::mem::take(&mut self.placing);
        let old_scroll = self.panels.as_ref().map(|p| p.modules.scroll.scroll_amount);
        if placing {
            self.reset_instance();
        }
        self.init_gui(cb, g);
        self.initialised = true;
        cb.profiles_changed = false;
        if placing {
            self.current = Some(Panel::Modules);
            if let Some(p) = self.panels.as_mut() {
                p.modules.scroll.bottom = false;
                if let Some(s) = old_scroll {
                    p.modules.scroll.scroll_amount = s;
                }
                p.modules.b.y_offset = 0;
            }
        }
        if let Some(p) = reopen {
            self.show_panel(cb, p);
        }
    }

    /// `initGui`.
    fn init_gui(&mut self, cb: &Cb, g: &Geo) {
        self.modules = (0..cb.modules.len()).collect();
        self.undo.clear();
        self.redo.clear();
        self.mouse_x = -1;
        self.mouse_y = -1;
        self.arrow_key_moves = 0;
        self.dragging = None;
        self.all_elements = None;
        self.current = None;
        self.data_holder = None;
        self.all_menus_closed = false;
        let scale = g.scale;
        let (n5, n6) = (g.n5(), g.n6());
        let mut modules =
            ModulePreviewContainer::new(scale, n5 / 2 - 565, n6 / 2 + 14, 370, n6 / 2 - 35);
        modules.load(cb);
        let settings = ModuleListElement::new(scale, n5 / 2 + 195, n6 / 2 + 14, 370, n6 / 2 - 35);
        let profiles =
            ProfilesListElement::new(cb, scale, n5 / 2 - 565, n6 / 2 + 14, 370, n6 / 2 - 35);
        self.panels = Some(Panels {
            modules,
            settings,
            profiles,
        });
        self.show_guides_button =
            ButtonElement::new(None, "eye-64.png", 4, n6 - 32, 28, 28, BLUE, scale);
        self.help_button = ButtonElement::new(None, "?", 36, n6 - 32, 28, 28, BLUE, scale);
        self.bug_report_button =
            ButtonElement::new(None, "Bug report", 68, n6 - 32, 140, 28, BLUE, scale);
        self.buttons = vec![
            ButtonElement::new(
                Some(Panel::Modules),
                "Mods",
                n5 / 2 - 50,
                n6 / 2 - 19,
                100,
                28,
                jc(-13916106),
                scale,
            ),
            ButtonElement::new(
                Some(Panel::Settings),
                "cog-64.png",
                n5 / 2 + 54,
                n6 / 2 - 19,
                28,
                28,
                BLUE,
                scale,
            ),
            ButtonElement::new(
                Some(Panel::Profiles),
                "profiles-64.png",
                n5 / 2 - 82,
                n6 / 2 - 19,
                28,
                28,
                BLUE,
                scale,
            ),
        ];
        self.animation_phase = 5.0;
    }

    /// The panel a screen over the editor asked for when it came back:
    /// the settings go back to the mod shown last
    /// (`ModulePreviewElement.sendBackToModuleList`).
    fn show_panel(&mut self, cb: &Cb, p: Panel) {
        if p == Panel::Settings
            && let Some(ps) = self.panels.as_mut()
        {
            let s = &mut ps.settings;
            s.reset_color = false;
            s.back = Some(Panel::Modules);
            s.module = cb
                .current_module
                .as_deref()
                .and_then(|n| cb.module_index(n));
            s.scroll.scroll_amount = cb.last_setting_scroll as i32;
        }
        self.current = Some(p);
    }

    /// What CheatBreaker does to `HudLayoutEditorGui.instance` from
    /// elsewhere: a setting that opens a new editor, and
    /// `createNewProfile`'s `profilesList.loadProfiles()`.
    fn after_event(&mut self, cb: &mut Cb, g: &Geo) {
        if let Some(p) = cb.reopen_editor.take() {
            self.reset_instance();
            self.init_gui(cb, g);
            cb.profiles_changed = false;
            self.show_panel(cb, p);
        }
        if std::mem::take(&mut cb.profiles_changed)
            && let Some(ps) = self.panels.as_mut()
        {
            ps.profiles.load_profiles(cb);
        }
    }

    /// What the elements asked for, in order.
    fn apply_requests(&mut self, requests: Vec<Request>, in_editor: bool) {
        for r in requests {
            match r {
                Request::Show(p) => self.current = p,
                Request::OpenSettings {
                    module,
                    back,
                    scroll,
                    reset_color,
                } => {
                    if let Some(ps) = self.panels.as_mut() {
                        let s = &mut ps.settings;
                        s.reset_color = reset_color;
                        s.module = module;
                        s.back = back;
                        if let Some(v) = scroll {
                            s.scroll.scroll_amount = v;
                        }
                    }
                    self.current = Some(Panel::Settings);
                }
                // A screen opened while the editor is drawn under another
                // one has nothing to replace.
                Request::Open(s) => {
                    if in_editor {
                        self.placing = s.is_module_place();
                        self.pending = Some(Action::Open(s));
                    }
                }
            }
        }
    }

    /// `getSelectedModules(module) != null`.
    fn selected(&self, i: usize) -> bool {
        self.positions.iter().any(|p| p.module == i)
    }

    /// `allElements.isMouseInside(mouseX, mouseY)` with the editor on top.
    fn over_open_panel(&self, mx: i32, my: i32) -> bool {
        match (self.all_elements, self.panels.as_ref()) {
            (Some(a), Some(ps)) => ps.get(a).bounds().contains(mx, my),
            _ => false,
        }
    }

    /// `updateScreen`; `held` is `Keyboard.isKeyDown` for 203, 205, 200
    /// and 208.
    fn tick_with(&mut self, cb: &mut Cb, g: &Geo, held: [bool; 4]) {
        self.set_direction(g.n5());
        let [left, right, up, down] = held;
        if !self.positions.is_empty() && (left || right || up || down) {
            self.arrow_key_moves += 1;
            if self.arrow_key_moves > 10 {
                for p in &self.positions {
                    let m = &mut cb.modules[p.module];
                    let (x, y) = (m.x_translation as i32, m.y_translation as i32);
                    let (x, y) = if left {
                        (x.wrapping_sub(1), y)
                    } else if right {
                        (x.wrapping_add(1), y)
                    } else if up {
                        (x, y.wrapping_sub(1))
                    } else {
                        (x, y.wrapping_add(1))
                    };
                    m.set_translations(x as f32, y as f32);
                }
            }
        }
        let f2 = if self.animation_phase > 30.0 {
            2.0 + self.animation_phase / 2.0
        } else {
            4.0
        };
        self.animation_phase = if self.animation_phase + f2 >= 255.0 {
            255.0
        } else {
            (self.animation_phase + f2) as i32 as f32
        };
    }

    /// `setDirection`: close the panel shown, or swap in the one asked for.
    fn set_direction(&mut self, n: i32) {
        if self.all_menus_closed {
            if let Some(a) = self.all_elements {
                self.close_panel(a);
            }
        } else if let Some(c) = self.current {
            if let Some(a) = self.all_elements {
                self.close_panel(a);
            }
            if let Some(ps) = self.panels.as_mut() {
                ps.get_mut(c).bounds_mut().x = n / 2 - 185;
            }
            self.current = None;
            self.all_elements = Some(c);
        }
    }

    /// `lIIIIlIIllIIlIIlIIIlIIllI(element, true, n)`: the panel back to its
    /// place off to the side.
    fn close_panel(&mut self, p: Panel) {
        if let Some(ps) = self.panels.as_mut() {
            let e = ps.get_mut(p);
            let x2 = e.scroll().x2;
            e.bounds_mut().x = x2;
        }
        self.all_menus_closed = false;
        self.all_elements = None;
    }

    /// The part of `drawScreen` that moves things: the dragged mods (and
    /// their snapping), or the resized one.
    fn drag_step(&mut self, cb: &mut Cb, g: &Geo, mx: i32, my: i32, right_down: bool) {
        if let Some(d) = self.dragging {
            sort_by_distance(&mut self.modules, cb, g, d);
            if let Some(k) = self.positions.iter().position(|p| p.module == d) {
                let p = self.positions.remove(k);
                self.positions.push(p);
            }
            for k in 0..self.positions.len() {
                self.drag_module(cb, g, k, mx, my, right_down);
                if !cb.global.bool(global::SNAP_MODULES)
                    || !self.moved
                    || right_down
                    || self.positions[k].module != d
                {
                    continue;
                }
                self.snap(cb, g, k);
            }
        } else if let Some(dh) = self.data_holder {
            resize(cb, &dh, mx, my);
        }
    }

    /// `dragModule(positions[k], mouseX, mouseY, resolution)`.
    fn drag_module(&mut self, cb: &mut Cb, g: &Geo, k: usize, n: i32, n2: i32, right_down: bool) {
        let p = self.positions[k];
        let i = p.module;
        if skipped(&cb.modules[i]) {
            return;
        }
        let mut f = n as f32 - p.x;
        let mut f2 = n2 as f32 - p.y;
        let dragged = self.dragging == Some(i);
        if !self.moved && dragged && !(n as f32 == self.mouse_x2 && n2 as f32 == self.mouse_y2) {
            if self.undo.len() > 50 {
                self.undo.remove(0);
            }
            self.undo
                .push(ModuleActionData::new(cb, g.sf, &self.positions));
            cb.create_new_profile();
            self.moved = true;
        }
        let arrf = g.pts(cb, i, false);
        if !right_down && self.moved && dragged {
            let (f3, f4) = (f, f2);
            let ms = g.ms(cb, i);
            let m = &cb.modules[i];
            f = clamp_x(g.sw, f, arrf, ms, (m.width * ms) as i32);
            f2 = clamp_y(g.sh, f2, arrf, ms, (m.height * ms) as i32);
            let (f5, f6) = (f3 - f, f4 - f2);
            for (j, q) in self.positions.iter().enumerate() {
                if j == k {
                    continue;
                }
                let qi = q.module;
                let arrf = g.pts(cb, qi, false);
                let qms = g.ms(cb, qi);
                let qm = &cb.modules[qi];
                let f7 = clamp_x(
                    g.sw,
                    qm.x_translation - f5,
                    arrf,
                    qms,
                    (qm.width * qms) as i32,
                );
                let f8 = clamp_y(
                    g.sh,
                    qm.y_translation - f6,
                    arrf,
                    qms,
                    (qm.height * qms) as i32,
                );
                cb.modules[qi].set_translations(f7, f8);
            }
        }
        if self.moved {
            cb.modules[i].set_translations(f, f2);
        }
    }

    /// `snapHorizontalPosition`: every selected mod moves along.
    fn snap_horizontal(&self, cb: &mut Cb, v: f32) {
        for p in &self.positions {
            let m = &mut cb.modules[p.module];
            m.set_translations(m.x_translation + v, m.y_translation);
        }
    }

    /// `snapVerticalPosition`.
    fn snap_vertical(&self, cb: &mut Cb, v: f32) {
        for p in &self.positions {
            let m = &mut cb.modules[p.module];
            m.set_translations(m.x_translation, m.y_translation + v);
        }
    }

    /// The snapping of the dragged mod (`positions[k]`): to the middle of
    /// the screen and to the edges of the other mods on the HUD.
    fn snap(&self, cb: &mut Cb, g: &Geo, k: usize) {
        let pi = self.positions[k].module;
        for i in self.modules.clone() {
            let pp = g.pts(cb, pi, true);
            let pms = g.ms(cb, pi);
            let (pw, ph) = (cb.modules[pi].width, cb.modules[pi].height);
            let center_v = (g.sh / 2) as f32 - (pp[1] + ph / 2.0) * pms;
            let center_h = (g.sw / 2) as f32 - (pp[0] + pw / 2.0) * pms;
            let s = cb.global.float(global::SNAPPING_STRENGTH);
            let in_range = |v: f32| within(v, -s, s);
            if in_range(center_h) {
                self.snap_horizontal(cb, center_h);
            }
            if in_range(center_v) {
                self.snap_vertical(cb, center_v);
            }
            let m = &cb.modules[i];
            if self.selected(i)
                || m.anchor.is_none()
                || !m.render_hud
                || !m.enabled
                || hidden_minimap(m)
            {
                continue;
            }
            let mp = g.pts(cb, i, true);
            let mms = g.ms(cb, i);
            let (mw, mh) = (m.width, m.height);
            let f6 = mp[0] * mms - pp[0] * pms;
            let f7 = (mp[0] + mw) * mms - (pp[0] + pw) * pms;
            let f8 = (mp[0] + mw) * mms - pp[0] * pms;
            let f9 = mp[0] * mms - (pp[0] + pw) * pms;
            let f10 = mp[1] * mms - pp[1] * pms;
            let f3 = (mp[1] + mh) * mms - (pp[1] + ph) * pms;
            let f2 = (mp[1] + mh) * mms - pp[1] * pms;
            let f11 = mp[1] * mms - (pp[1] + ph) * pms;
            let mut bl = true;
            let mut bl2 = true;
            if in_range(f6) {
                bl = false;
                self.snap_horizontal(cb, f6);
            }
            if in_range(f7) && bl {
                bl = false;
                self.snap_horizontal(cb, f7);
            }
            if in_range(f9) && bl {
                bl = false;
                self.snap_horizontal(cb, f9);
            }
            if in_range(f8) && bl {
                self.snap_horizontal(cb, f8);
            }
            if in_range(f10) {
                bl2 = false;
                self.snap_vertical(cb, f10);
            }
            if in_range(f3) && bl2 {
                bl2 = false;
                self.snap_vertical(cb, f3);
            }
            if in_range(f11) && bl2 {
                bl2 = false;
                self.snap_vertical(cb, f11);
            }
            if in_range(f2) && bl2 {
                self.snap_vertical(cb, f2);
            }
        }
    }

    /// `debugOutputHud`: the anchor and translations under each selected
    /// mod.
    fn debug_output(&self, l: &mut DrawList, cb: &Cb, fonts: &Fonts, g: &Geo) {
        for &i in &self.modules {
            if !self.selected(i) {
                continue;
            }
            let m = &cb.modules[i];
            let ms = g.ms(cb, i);
            let p = g.pts(cb, i, true);
            let anchor = m.anchor.map_or("null", |a| a.label());
            let text = format!(
                "{anchor}, {}, {}",
                java_float(m.x_translation),
                java_float(m.y_translation)
            );
            fonts.vanilla.draw_with_shadow(
                l,
                &text,
                p[0] * ms,
                p[1] * ms + m.height * ms + 1.0,
                WHITE,
            );
        }
    }

    /// The guides of the dragged mod's snapping, and the outlines of the
    /// mods it lines up with.
    fn draw_guides(&self, l: &mut DrawList, cb: &Cb, g: &Geo, right_down: bool) {
        let Some(d) = self.dragging else {
            return;
        };
        if right_down {
            return;
        }
        let (w, h) = (g.sw as f64, g.sh as f64);
        let rr = |l: &mut DrawList, x1: f32, y1: f32, x2: f32, y2: f32| {
            rounded_rect(l, x1 as f64, y1 as f64, x2 as f64, y2 as f64, 0.0, GUIDE);
        };
        for p in &self.positions {
            if p.module != d || !cb.global.bool(global::SNAP_MODULES) {
                continue;
            }
            let pi = p.module;
            for &i in &self.modules {
                let pp = g.pts(cb, pi, true);
                let pms = g.ms(cb, pi);
                let pm = &cb.modules[pi];
                let center_h = (g.sw / 2) as f32 - (pp[0] + pm.width / 2.0) * pms;
                let center_v = (g.sh / 2) as f32 - (pp[1] + pm.height / 2.0) * pms;
                let s = cb.global.float(global::SNAPPING_STRENGTH);
                let in_range = |v: f32| within(v, -s, s);
                if in_range(center_v) {
                    let y = (g.sh / 2) as f32;
                    rounded_rect(l, 0.0, (y - 0.25) as f64, w, (y + 0.25) as f64, 0.0, GUIDE);
                }
                if in_range(center_h) {
                    let x = (g.sw / 2) as f32;
                    rounded_rect(l, (x - 0.25) as f64, 0.0, (x + 0.25) as f64, h, 0.0, GUIDE);
                }
                let m = &cb.modules[i];
                if self.selected(i) || skipped(m) {
                    continue;
                }
                let mp = g.pts(cb, i, true);
                let mms = g.ms(cb, i);
                let f2 = mp[0] * mms - pp[0] * pms;
                let f3 = (mp[0] + m.width) * mms - (pp[0] + pm.width) * pms;
                let f4 = (mp[0] + m.width) * mms - pp[0] * pms;
                let f5 = mp[0] * mms - (pp[0] + pm.width) * pms;
                let f6 = mp[1] * mms - pp[1] * pms;
                let f7 = (mp[1] + m.height) * mms - (pp[1] + pm.height) * pms;
                let f8 = (mp[1] + m.height) * mms - pp[1] * pms;
                let f9 = mp[1] * mms - (pp[1] + pm.height) * pms;
                let left = mp[0] * mms;
                let right = (mp[0] + m.width) * mms;
                let top = mp[1] * mms;
                let bottom = (mp[1] + m.height) * mms;
                let (fw, fh) = (g.sw as f32, g.sh as f32);
                let mut highlight = false;
                if in_range(f2) {
                    highlight = true;
                    rr(l, left - 0.666_666_7 * 0.75, 0.0, left, fh);
                }
                if in_range(f3) {
                    highlight = true;
                    rr(l, right, 0.0, right + 1.727_272_7 * 0.289_473_68, fh);
                }
                if in_range(f5) {
                    highlight = true;
                    rr(l, left, 0.0, left + 0.297_752_83 * 1.679_245_2, fh);
                }
                if in_range(f4) {
                    highlight = true;
                    rr(l, right, 0.0, right + 1.523_809_6 * 0.328_125, fh);
                }
                if in_range(f6) {
                    highlight = true;
                    rr(l, 0.0, top, fw, top + 0.388_888_9 * 1.285_714_3);
                }
                if in_range(f7) {
                    highlight = true;
                    rr(l, 0.0, bottom, fw, bottom + 0.517_241_36 * 0.966_666_7);
                }
                if in_range(f9) {
                    highlight = true;
                    rr(l, 0.0, top, fw, top + 0.166_666_67 * 3.0);
                }
                if in_range(f8) {
                    highlight = true;
                    rr(l, 0.0, bottom - 0.581_081_1 * 0.860_465_1, fw, bottom);
                }
                if !highlight {
                    continue;
                }
                l.push();
                m.scale_and_translate(l, g.sw, g.sh, mms, m.width, m.height);
                draw_rect_with_outline(
                    l,
                    0.0,
                    0.0,
                    m.width,
                    m.height,
                    0.019_230_77 * 26.0,
                    0,
                    449_387_978,
                );
                l.pop();
            }
        }
    }

    /// `lIIIIlIIllIIlIIlIIIlIIllI(scale, module, ...)`: a mod's box, its
    /// cog and delete icons, the green corner under the mouse (only for
    /// the first mod with one, `bl`) and its name. False when a corner
    /// was drawn.
    #[allow(clippy::too_many_arguments)] // the screen, mouse and draw state
    fn draw_module(
        &self,
        l: &mut DrawList,
        cb: &Cb,
        fonts: &Fonts,
        icons: (TextureId, TextureId),
        g: &Geo,
        i: usize,
        (mx, my): (i32, i32),
        bl: bool,
        hide_boxes: bool,
    ) -> bool {
        let m = &cb.modules[i];
        if skipped(m) {
            return true;
        }
        let mut bl3 = false;
        let ms = g.ms(cb, i);
        let (w, h) = (m.width, m.height);
        l.push();
        let o = g.pts(cb, i, true);
        m.scale_and_translate(l, g.sw, g.sh, ms, w, h);
        let mut n6 = 0;
        let mut bl2 = self.mouse_x != -1;
        if bl2 {
            let rec = [
                (o[0] * ms - 2.0) as i32,
                (o[1] * ms - 2.0) as i32,
                (w * ms + 4.0) as i32,
                (h * ms + 4.0) as i32,
            ];
            n6 = self.mouse_x.min(mx);
            let n5 = self.mouse_y.min(my);
            let n4 = self.mouse_x.max(mx) - n6;
            let n3 = self.mouse_y.max(my) - n5;
            bl2 = intersects(rec, [n6, n5, n4, n3]);
        }
        let (fx, fy) = (mx as f32, my as f32);
        let small = w < 22.0 || h < 8.0;
        let hovering =
            between(fx, o[0] * ms, (o[0] + w) * ms) && between(fy, o[1] * ms, (o[1] + h) * ms);
        let has_hovered = between(fx, o[0] * ms, (o[0] + w) * ms)
            && between(fy, o[1] * ms, (o[1] + h + 10.0) * ms);
        if !self.show_mod_size_outline && !hide_boxes {
            if self.selected(i) || bl2 {
                let body = if hovering { 0x2AFF_FFFF } else { 0x1AFF_FFFF };
                draw_rect_with_outline(l, 0.0, 0.0, w, h, 0.4, 0x9F00_FFFF, body);
            } else {
                let outline = if hovering { 0x80FF_FFFF } else { 0x6FFF_FFFF };
                let body = if hovering { 0x3AFF_FFFF } else { 0x1AFF_FFFF };
                draw_rect_with_outline(l, 0.0, 0.0, w, h, 0.4, outline, body);
            }
        }
        if !self.show_mod_size_outline && (hovering || small && has_hovered) {
            let has_settings = !m.settings.is_empty();
            let n5 = has_settings
                && within(fx, (o[0] + 2.0) * ms, (o[0] + 10.0) * ms)
                && within(fy, (o[1] + h - 8.0) * ms, (o[1] + h - 2.0) * ms);
            let n4 = between(fx, (o[0] + w - 10.0) * ms, (o[0] + w - 2.0) * ms)
                && between(fy, (o[1] + h - 8.0) * ms, (o[1] + h - 2.0) * ms);
            let n53 = has_settings
                && within(
                    fx,
                    (o[0] + w / 2.0 - 10.0) * ms,
                    (o[0] + w / 2.0 - 2.0) * ms,
                )
                && within(fy, (o[1] + h + 2.0) * ms, (o[1] + h + 10.0) * ms);
            let n43 = between(fx, (o[0] + w / 2.0) * ms, (o[0] + w / 2.0 + 8.0) * ms)
                && between(fy, (o[1] + h + 2.0) * ms, (o[1] + h + 10.0) * ms);
            let cog_x = if small { w / 2.0 - 7.0 } else { 2.0 };
            let delete_x = if small { w / 2.0 + 1.0 } else { w - 8.0 };
            let y = if small { h + 2.0 } else { h - 7.5 };
            let saved = l.color();
            if has_settings {
                let hot = if small { n53 } else { n5 };
                l.set_color(1.0, 1.0, 1.0, if hot { 1.0 } else { 0.6 });
                render_icon(l, icons.0, 3.0, cog_x, y);
            }
            let hot = if small { n43 } else { n4 };
            l.set_color(0.8, 0.2, 0.2, if hot { 1.0 } else { 0.6 });
            render_icon(l, icons.1, 3.0, delete_x, y);
            l.set_color(saved[0], saved[1], saved[2], saved[3]);
        }
        l.push();
        let f3 = g.scale / ms;
        l.scale(f3, f3, f3);
        if bl {
            let held = |loc| {
                self.data_holder
                    .is_some_and(|d| d.module == i && d.location == loc)
            };
            let near = |cx: f32, cy: f32| {
                n6 == 0
                    && within(fx, (cx - 5.0) * ms, (cx + 5.0) * ms)
                    && within(fy, (cy - 5.0) * ms, (cy + 5.0) * ms)
            };
            let n4 = held(ScreenLocation::LeftBottom) || near(o[0] + w, o[1]);
            let n3 = held(ScreenLocation::RightTop) || near(o[0], o[1] + h);
            let bl5 = held(ScreenLocation::RightBottom) || near(o[0], o[1]);
            let bl6 = held(ScreenLocation::LeftTop) || near(o[0] + w, o[1] + h);
            let free = self.mouse_x == -1;
            let corner = if free && bl5 {
                Some((0.0, 0.0))
            } else if free && n4 {
                Some((w / f3, 0.0))
            } else if free && bl6 {
                Some((w / f3, h / f3))
            } else if free && n3 {
                Some((0.0, h / f3))
            } else {
                None
            };
            if let Some((tx, ty)) = corner {
                let f4 = 4.0f32;
                l.push();
                l.translate(tx, ty, 0.0);
                l.rect(-f4 / 2.0, -f4 / 2.0, f4 / 2.0, f4 / 2.0, 0xFF00_FF00);
                l.pop();
            }
            bl3 = free && (bl5 || n4 || n3 || bl6);
        }
        let font = &fonts.ubuntu_medium_16;
        let fh = font.height();
        let f5 = if o[1] - fh as f32 - 6.0 < 0.0 {
            h * ms / g.scale
        } else {
            (-fh - 4) as f32
        };
        if cb.global.bool(global::SHOW_MOD_NAME) {
            let name = if m.hidden_from_hud {
                format!("{}\u{a7}7 (Hidden)", m.name)
            } else {
                m.name.to_string()
            };
            match m.position() {
                Position::Left => {
                    font.draw_with_shadow(l, &name, 0.0, f5, WHITE);
                }
                Position::Center => {
                    font.draw_centered_with_shadow(l, &name, w * ms / g.scale / 2.0, f5, WHITE);
                }
                Position::Right => {
                    let x = w * ms / g.scale - font.string_width(&name) as f32;
                    font.draw_with_shadow(l, &name, x, f5, WHITE);
                }
                Position::Top | Position::Bottom => {}
            }
        }
        l.pop();
        l.pop();
        !bl3
    }

    /// The end of `drawScreen` for a selection box: the box while the
    /// left button is down, then the mods it touches become the
    /// selection.
    fn finish_selection(&mut self, cb: &Cb, g: &Geo, mx: i32, my: i32) {
        self.positions.clear();
        for &i in &self.modules {
            let m = &cb.modules[i];
            if m.anchor.is_none() || !m.enabled || hidden_minimap(m) {
                continue;
            }
            let a = g.pts(cb, i, true);
            let ms = g.ms(cb, i);
            let object = [
                (a[0] * ms - 2.0) as i32,
                (a[1] * ms - 2.0) as i32,
                (m.width * ms + 4.0) as i32,
                (m.height * ms + 4.0) as i32,
            ];
            let n11 = self.mouse_x.min(mx);
            let n10 = self.mouse_y.min(my);
            let rect = [
                n11,
                n10,
                self.mouse_x.max(mx) - n11,
                self.mouse_y.max(my) - n10,
            ];
            if !intersects(object, rect) {
                continue;
            }
            self.positions.push(ModulePosition {
                module: i,
                x: mx as f32 - m.x_translation,
                y: my as f32 - m.y_translation,
            });
        }
        self.mouse_x = -1;
        self.mouse_y = -1;
    }

    /// `drawScreen`. `in_editor` is false while a screen over the editor
    /// draws it (`mc.currentScreen` is that screen); `hide_boxes` when that
    /// screen is a `ProfileCreatorGui`.
    fn render(&mut self, ui: &mut Ui, mouse: (f32, f32), in_editor: bool, hide_boxes: bool) {
        let partial = ui.partial;
        let ctx = &mut *ui.ctx;
        let g = Geo::of(ctx);
        let res = ctx.resolution();
        let (mx, my) = res.mouse(ctx.display.0, ctx.display.1, mouse.0, mouse.1);
        let mut l = DrawList::new(
            ctx.display.0,
            ctx.display.1,
            res.width_f as f32,
            res.height_f as f32,
        );
        let fonts: &Fonts = ctx.fonts;
        let right_down = ctx.mouse_down[1];
        let icons = (
            ctx.texture("minecraft/client/icons/cog-64.png"),
            ctx.texture("minecraft/client/icons/delete-64.png"),
        );
        let logo = ctx.texture("minecraft/client/logo_white.png");
        // renderBlur: CheatBreaker's "GUI Blur" shader is not ported; with
        // the setting off (its default) Java draws nothing here either.
        if self.dragging.is_some() {
            if ctx.cb.global.bool(global::SHOW_DEBUG_OUTPUT) {
                self.debug_output(&mut l, ctx.cb, fonts, &g);
            }
            if !right_down {
                let (w, h) = (g.sw as f64, g.sh as f64);
                rounded_rect(&mut l, 2.0, 2.0, 2.5, h - 2.0, 0.0, EDGE);
                rounded_rect(
                    &mut l,
                    (g.sw as f32 - 2.5) as f64,
                    2.0,
                    w - 2.0,
                    h - 2.0,
                    0.0,
                    EDGE,
                );
                rounded_rect(&mut l, 2.0, 2.0, w - 2.0, 2.5, 0.0, EDGE);
                rounded_rect(
                    &mut l,
                    2.0,
                    (g.sh as f32 - 2.5) as f64,
                    w - 2.0,
                    h - 2.0,
                    0.0,
                    EDGE,
                );
            }
        }
        self.drag_step(ctx.cb, &g, mx, my, right_down);
        self.draw_guides(&mut l, ctx.cb, &g, right_down);
        let mut bl = true;
        for idx in 0..self.modules.len() {
            let i = self.modules[idx];
            if self.draw_module(
                &mut l,
                ctx.cb,
                fonts,
                icons,
                &g,
                i,
                (mx, my),
                bl,
                hide_boxes,
            ) {
                continue;
            }
            bl = false;
        }
        l.push();
        l.scale(g.scale, g.scale, g.scale);
        let (n5, n6) = (g.n5(), g.n6());
        let requests = {
            let mut cx = ElemCtx::new(ctx, in_editor);
            self.show_guides_button
                .draw(&mut l, &mut cx, mx, my, partial);
            self.help_button.draw(&mut l, &mut cx, mx, my, partial);
            if not_experimental_build() {
                self.bug_report_button
                    .draw(&mut l, &mut cx, mx, my, partial);
            }
            // isBugReportOpen: the description field and its label are
            // not ported.
            let f13 = self.animation_phase * 8.0 / 255.0;
            let saved = l.color();
            l.push();
            let mut n7 = 0x00FF_FFFF;
            if f13 / 4.0 > 0.0 && f13 / 4.0 < 1.0 {
                n7 = awt_color(1.0, 1.0, 1.0, f13 / 4.0);
            }
            // glColor4f clamps the alpha to 1.
            l.set_color(1.0, 1.0, 1.0, f13.min(1.0));
            if f13 > 1.0 {
                l.translate(
                    -((self.animation_phase * 2.0) - 32.0) / 12.0 - 1.0,
                    0.0,
                    0.0,
                );
            }
            render_icon_rect(
                &mut l,
                logo,
                (n5 / 2 - 14) as f32,
                (n6 / 2 - 47) as f32,
                28.0,
                15.0,
            );
            if f13 > 1.0 {
                let y = (n6 / 2 - 45) as f32;
                fonts
                    .play_bold_18
                    .draw(&mut l, "| CHEAT", n5 as f32 / 2.0 + 18.0, y, n7);
                fonts
                    .play_regular_18
                    .draw(&mut l, "BREAKER", n5 as f32 / 2.0 + 53.0, y, n7);
            }
            l.pop();
            l.set_color(saved[0], saved[1], saved[2], saved[3]);
            for b in &mut self.buttons {
                b.draw(&mut l, &mut cx, mx, my, partial);
            }
            if self.dragging.is_none() {
                l.push();
                let f = g.gui_sf as f32 * g.scale;
                l.set_scissor(Some(scissor_rect(
                    n5 / 2 - 185,
                    n6 / 2 + 15,
                    n5 / 2 + 185,
                    n6 - 20,
                    f,
                    n6,
                    g.display.1,
                )));
                let (all, current) = (self.all_elements, self.current);
                if let Some(ps) = self.panels.as_mut() {
                    for p in PANELS {
                        if Some(p) != all && Some(p) != current {
                            continue;
                        }
                        ps.get_mut(p).draw(&mut l, &mut cx, mx, my, partial);
                    }
                }
                l.set_scissor(None);
                l.pop();
            }
            std::mem::take(&mut cx.requests)
        };
        l.pop();
        if self.mouse_x != -1 {
            if ctx.mouse_down[0] {
                if self.mouse_x != mx && self.mouse_y != my {
                    draw_rect_with_outline(
                        &mut l,
                        self.mouse_x as f32,
                        self.mouse_y as f32,
                        mx as f32,
                        my as f32,
                        0.49,
                        jc(-1358888961),
                        0x1F00_FFFF,
                    );
                }
            } else {
                self.finish_selection(ctx.cb, &g, mx, my);
            }
        }
        if in_editor
            && self.help_button.b.contains(mx, my)
            && (self.all_elements.is_none() || !self.over_open_panel(mx, my))
        {
            draw_shortcut_hints(&mut l, fonts, &g);
        }
        merge(&mut ui.list, l);
        self.apply_requests(requests, in_editor);
    }

    /// `lIIIIlIIllIIlIIlIIIlIIllI(resolution, x, y)`: the first mod on the
    /// HUD with a cog or delete icon zone under the mouse.
    fn module_icon_at(&self, cb: &Cb, g: &Geo, n: i32, n2: i32) -> Option<usize> {
        let (fx, fy) = (n as f32, n2 as f32);
        self.modules.iter().copied().find(|&i| {
            let m = &cb.modules[i];
            if m.anchor.is_none() {
                return false;
            }
            let a = g.pts(cb, i, true);
            let ms = g.ms(cb, i);
            let (w, h) = (m.width, m.height);
            let has_settings = !m.settings.is_empty();
            let bl2 = has_settings
                && within(fx, a[0] * ms, (a[0] + 10.0) * ms)
                && within(fy, (a[1] + h - 10.0) * ms, (a[1] + h + 2.0) * ms);
            let bl = between(fx, (a[0] + w - 10.0) * ms, (a[0] + w + 2.0) * ms)
                && between(fy, (a[1] + h - 10.0) * ms, (a[1] + h + 2.0) * ms);
            let bl3 = has_settings
                && within(
                    fx,
                    (a[0] + w / 2.0 - 10.0) * ms,
                    (a[0] + w / 2.0 - 2.0) * ms,
                )
                && within(fy, (a[1] + h + 2.0) * ms, (a[1] + h + 12.0) * ms);
            let bl4 = between(fx, (a[0] + w / 2.0) * ms, (a[0] + w / 2.0 + 8.0) * ms)
                && between(fy, (a[1] + h + 2.0) * ms, (a[1] + h + 12.0) * ms);
            bl || bl2 || bl3 || bl4
        })
    }

    /// `lIIIIIIIIIlIllIIllIlIIlIl(resolution, x, y)`: the mouse is inside a
    /// mod on the HUD (on or off).
    fn any_module_under(&self, cb: &Cb, g: &Geo, n: i32, n2: i32) -> bool {
        let (fx, fy) = (n as f32, n2 as f32);
        self.modules.iter().any(|&i| {
            let m = &cb.modules[i];
            if m.anchor.is_none() {
                return false;
            }
            let a = g.pts(cb, i, true);
            let ms = g.ms(cb, i);
            between(fx, a[0] * ms, (a[0] + m.width) * ms)
                && between(fy, a[1] * ms, (a[1] + m.height) * ms)
        })
    }

    /// The cog under a mod: its settings in the settings panel.
    fn open_settings(&mut self, i: usize) {
        if let Some(ps) = self.panels.as_mut() {
            ps.settings.reset_color = false;
            ps.settings.module = Some(i);
        }
        self.current = Some(Panel::Settings);
    }

    /// `mouseClicked` away from the open panel; true where Java returns
    /// early.
    fn click_hud(&mut self, io: &mut Io, g: &Geo, mx: i32, my: i32, button: i32) -> bool {
        let (fx, fy) = (mx as f32, my as f32);
        let icon_module = self.module_icon_at(io.cb, g, mx, my);
        if let (false, Some(i)) = (self.dragging.is_some() && self.moved, icon_module) {
            let m = &io.cb.modules[i];
            let sp = g.pts(io.cb, i, true);
            let ms = g.ms(io.cb, i);
            let (w, h) = (m.width, m.height);
            let small = w < 22.0 || h < 8.0;
            let has_settings = !m.settings.is_empty();
            let on = m.enabled;
            let settings_icon = !small
                && on
                && has_settings
                && within(fx, sp[0] * ms, (sp[0] + 10.0) * ms)
                && within(fy, (sp[1] + h - 10.0) * ms, (sp[1] + h + 2.0) * ms);
            let delete_icon = !small
                && on
                && between(fx, (sp[0] + w - 10.0) * ms, (sp[0] + w + 2.0) * ms)
                && between(fy, (sp[1] + h - 10.0) * ms, (sp[1] + h + 2.0) * ms);
            let settings_shifted = small
                && on
                && has_settings
                && within(
                    fx,
                    (sp[0] + w / 2.0 - 10.0) * ms,
                    (sp[0] + w / 2.0 - 2.0) * ms,
                )
                && within(fy, (sp[1] + h + 2.0) * ms, (sp[1] + h + 12.0) * ms);
            let delete_shifted = small
                && on
                && between(fx, (sp[0] + w / 2.0) * ms, (sp[0] + w / 2.0 + 8.0) * ms)
                && between(fy, (sp[1] + h + 2.0) * ms, (sp[1] + h + 12.0) * ms);
            if settings_icon || settings_shifted {
                io.press();
                self.open_settings(i);
            } else if delete_icon || delete_shifted {
                io.press();
                io.cb.set_state(i, false);
            }
            if !small {
                return true;
            }
        }
        for i in self.modules.clone() {
            let m = &io.cb.modules[i];
            if m.anchor.is_none() || !m.enabled || is_minimap(m) {
                continue;
            }
            let a = g.pts(io.cb, i, true);
            let ms = g.ms(io.cb, i);
            let (w, h) = (m.width, m.height);
            let inside =
                between(fx, a[0] * ms, (a[0] + w) * ms) && between(fy, a[1] * ms, (a[1] + h) * ms);
            let held = |loc| {
                self.data_holder
                    .is_some_and(|d| d.module == i && d.location == loc)
            };
            let near = |cx: f32, cy: f32| {
                !inside
                    && within(fx, (cx - 5.0) * ms, (cx + 5.0) * ms)
                    && within(fy, (cy - 5.0) * ms, (cy + 5.0) * ms)
            };
            let bl5 = held(ScreenLocation::LeftBottom) || near(a[0] + w, a[1]);
            let bl6 = held(ScreenLocation::RightTop) || near(a[0], a[1] + h);
            let bl7 = held(ScreenLocation::RightBottom) || near(a[0], a[1]);
            let bl = held(ScreenLocation::LeftTop) || near(a[0] + w, a[1] + h);
            if self.mouse_x != -1 || !bl5 && !bl6 && !bl7 && !bl {
                continue;
            }
            let (location, anchor) = if bl5 {
                (ScreenLocation::LeftBottom, GuiAnchor::LeftBottom)
            } else if bl6 {
                (ScreenLocation::RightTop, GuiAnchor::RightTop)
            } else if bl7 {
                (ScreenLocation::RightBottom, GuiAnchor::RightBottom)
            } else {
                (ScreenLocation::LeftTop, GuiAnchor::LeftTop)
            };
            if self.any_module_under(io.cb, g, mx, my) {
                continue;
            }
            if button == 0 {
                self.undo
                    .push(ModuleActionData::new(io.cb, g.sf, &self.positions));
                self.data_holder = Some(ModuleDataHolder::new(io.cb, i, location, mx, my));
                change_anchor(io.cb, g, i, Some(anchor));
            } else if button == 1 {
                let old = io.cb.modules[i].anchor;
                change_anchor(io.cb, g, i, Some(anchor));
                set_scale(io.cb, i, 1.0);
                change_anchor(io.cb, g, i, old);
            }
            return true;
        }
        if self.dragging.is_none() {
            if self.show_guides_button.b.contains(mx, my) {
                io.press();
                self.show_mod_size_outline = !self.show_mod_size_outline;
            } else if self.bug_report_button.b.contains(mx, my) && not_experimental_build() {
                io.press();
                // bugReportTextField.setFocused(true): the field is not
                // ported.
                self.bug_report_open = !self.bug_report_open;
            }
            self.handle_main_button_press(io, mx, my, button);
            self.click_modules(io, g, mx, my, button);
        }
        if self.buttons.iter().any(|b| b.b.contains(mx, my)) {
            return true;
        }
        if self.any_module_under(io.cb, g, mx, my) {
            return true;
        }
        if !self.positions.is_empty() {
            self.positions.clear();
            io.press();
        }
        self.mouse_x = mx;
        self.mouse_y = my;
        false
    }

    /// `handleMainButtonPress`: "Mods", the cog and the profiles icon
    /// show their panel, or close the one shown.
    fn handle_main_button_press(&mut self, io: &mut Io, n: i32, n2: i32, n3: i32) {
        for k in 0..self.buttons.len() {
            let (inside, panel) = (self.buttons[k].b.contains(n, n2), self.buttons[k].panel);
            if n3 != 0 || !inside || self.all_menus_closed {
                continue;
            }
            if panel.is_some() && self.all_elements != panel && self.current.is_none() {
                io.press();
                self.current = panel;
                continue;
            }
            if panel.is_none() || self.current.is_some() {
                continue;
            }
            io.press();
            self.all_menus_closed = true;
        }
    }

    /// `lIIIIlIIllIIlIIlIIIlIIllI(resolution, x, y, button)`: a click on a
    /// mod starts a drag (Ctrl adds it to the selection or takes it out),
    /// takes its icons, or with the right button puts it back where its
    /// anchor snaps to.
    fn click_modules(&mut self, io: &mut Io, g: &Geo, mx: i32, my: i32, n3: i32) {
        let (fx, fy) = (mx as f32, my as f32);
        for i in self.modules.clone() {
            let m = &io.cb.modules[i];
            if m.anchor.is_none() || !m.enabled || hidden_minimap(m) {
                continue;
            }
            let sp = g.pts(io.cb, i, true);
            let ms = g.ms(io.cb, i);
            let (w, h) = (m.width, m.height);
            if !(between(fx, sp[0] * ms, (sp[0] + w) * ms)
                && between(fy, sp[1] * ms, (sp[1] + h) * ms))
            {
                continue;
            }
            let has_settings = !m.settings.is_empty();
            let bl3 = has_settings
                && within(fx, sp[0] * ms, (sp[0] + 10.0) * ms)
                && within(fy, (sp[1] + h - 10.0) * ms, (sp[1] + h + 2.0) * ms);
            let bl = between(fx, (sp[0] + w - 10.0) * ms, (sp[0] + w + 2.0) * ms)
                && between(fy, (sp[1] + h - 10.0) * ms, (sp[1] + h + 2.0) * ms);
            let bl57 = has_settings
                && within(
                    fx,
                    (sp[0] + w / 2.0 - 10.0) * ms,
                    (sp[0] + w / 2.0 - 2.0) * ms,
                )
                && within(fy, (sp[1] + h + 2.0) * ms, (sp[1] + h + 12.0) * ms);
            let bl4 = between(fx, (sp[0] + w / 2.0) * ms, (sp[0] + w / 2.0 + 8.0) * ms)
                && between(fy, (sp[1] + h + 2.0) * ms, (sp[1] + h + 12.0) * ms);
            let small = w < 22.0 || h < 8.0;
            let d = if small { !bl57 && !bl4 } else { !bl3 && !bl };
            let minimap = is_minimap(m);
            let (xt, yt) = (m.x_translation, m.y_translation);
            if n3 == 0 && d && !minimap {
                let mut bl5 = true;
                if self.selected(i) {
                    self.positions.retain(|p| p.module != i);
                    bl5 = false;
                }
                let f4 = fx - xt * ms;
                let f5 = fy - yt * ms;
                self.mouse_x2 = fx;
                self.mouse_y2 = fy;
                self.moved = false;
                self.dragging = Some(i);
                if !self.selected(i) {
                    if !io.ctrl && bl5 {
                        self.positions.clear();
                    }
                    if bl5 || !io.ctrl {
                        self.positions.push(ModulePosition {
                            module: i,
                            x: f4,
                            y: f5,
                        });
                    }
                }
                self.set_selected_modules_position(io.cb, mx, my);
            }
            if n3 == 0 && !(self.all_elements.is_some() && self.over_open_panel(mx, my)) {
                if if small { bl57 } else { bl3 } {
                    io.press();
                    self.open_settings(i);
                } else if if small { bl4 } else { bl } {
                    io.press();
                    io.cb.set_state(i, false);
                }
            } else if n3 == 1 {
                io.press();
                self.undo
                    .push(ModuleActionData::new(io.cb, g.sf, &self.positions));
                let m = &io.cb.modules[i];
                let snap = snap_offset(m.anchor.unwrap_or(GuiAnchor::LeftTop));
                let (x, y) =
                    if (m.name == CHAT || m.name == PLAYER_LIST) && m.anchor == m.default_anchor {
                        (m.default_x_translation, m.default_y_translation)
                    } else {
                        (snap[0], snap[1])
                    };
                io.cb.modules[i].set_translations(x, y);
            }
            if minimap {
                continue;
            }
            break;
        }
    }

    /// `setSelectedModulesPosition`: the selection held where the mouse is.
    fn set_selected_modules_position(&mut self, cb: &Cb, n: i32, n2: i32) {
        for p in &mut self.positions {
            let m = &cb.modules[p.module];
            if m.anchor.is_none() {
                continue;
            }
            p.x = n as f32 - m.x_translation;
            p.y = n2 as f32 - m.y_translation;
        }
    }

    /// `mouseMovedOrUp(x, y, button)`.
    fn release_with(&mut self, io: &mut Io, g: &Geo, mx: i32, my: i32, button: i32) {
        if button != 0 {
            return;
        }
        if let Some(dh) = self.data_holder.take() {
            change_anchor(io.cb, g, dh.module, dh.anchor);
        }
        let Some(d) = self.dragging else {
            return;
        };
        if self.moved {
            for k in 0..self.positions.len() {
                let i = self.positions[k].module;
                let anchor = anchor_at(mx as f32, my as f32, g.sw, g.sh);
                if anchor == GuiAnchor::MiddleMiddle
                    || Some(anchor) == io.cb.modules[i].anchor
                    || !self.moved
                {
                    continue;
                }
                change_anchor(io.cb, g, i, Some(anchor));
                let m = &io.cb.modules[i];
                self.positions[k].x = mx as f32 - m.x_translation;
                self.positions[k].y = my as f32 - m.y_translation;
            }
            if !self.selected(d) {
                let m = &io.cb.modules[d];
                self.positions.push(ModulePosition {
                    module: d,
                    x: mx as f32 - m.x_translation,
                    y: my as f32 - m.y_translation,
                });
            }
            io.press();
        }
        self.dragging = None;
    }

    /// `keyTyped(c, n)` for the editor itself.
    fn key_with(&mut self, io: &mut Io, g: &Geo, n: i32) -> Action {
        let mut action = Action::None;
        if n == 1 {
            io.cb.write_config();
            action = Action::CloseAll;
        }
        // isBugReportOpen: Enter's DebugInfoHandler.ReportThatBug and the
        // text field are not ported.
        let ctrl = io.ctrl;
        if n == 30 && ctrl {
            for i in self.modules.clone() {
                let m = &io.cb.modules[i];
                if m.enabled && m.anchor.is_some() && !self.selected(i) {
                    // Java reads its own `mouseX` / `mouseY` fields here:
                    // the selection box's start, -1 without one.
                    let ms = g.ms(io.cb, i);
                    let x = self.mouse_x as f32 - m.x_translation * ms;
                    let y = self.mouse_y as f32 - m.y_translation * ms;
                    self.positions.push(ModulePosition { module: i, x, y });
                }
            }
        }
        if n == 45 && ctrl {
            for i in self.modules.clone() {
                if self.selected(i) {
                    io.cb.set_state(i, false);
                }
            }
        }
        if n == 19 && ctrl {
            for i in self.modules.clone() {
                if self.selected(i) {
                    set_scale(io.cb, i, 1.0);
                }
            }
        }
        if n == 44 && ctrl {
            if let Some(data) = self.undo.last().cloned() {
                let n2 = self.undo.len() - 1;
                data.apply(io.cb);
                if self.redo.len() > 50 {
                    self.redo.remove(0);
                }
                self.redo.push(data);
                self.undo.remove(n2);
            }
        } else if n == 21 && ctrl {
            if let Some(data) = self.redo.last().cloned() {
                let n3 = self.redo.len() - 1;
                data.apply(io.cb);
                if self.redo.len() > 50 {
                    self.redo.remove(0);
                }
                self.undo.push(data);
                // After the cap took the first entry, Java's
                // `redo.remove(n3)` is past the end and throws.
                if n3 < self.redo.len() {
                    self.redo.remove(n3);
                }
            }
        } else {
            self.arrow_key_moves = 0;
            for p in &self.positions {
                let amount = if io.ctrl && io.shift {
                    1.0 / g.sf / 4.0
                } else if io.ctrl {
                    4.0
                } else if io.shift {
                    1.0 / g.sf / 2.0
                } else {
                    1.0
                };
                let m = &mut io.cb.modules[p.module];
                let (x, y) = (m.x_translation, m.y_translation);
                match n {
                    KEY_LEFT => m.set_translations(x - amount, y),
                    KEY_RIGHT => m.set_translations(x + amount, y),
                    KEY_UP => m.set_translations(x, y - amount),
                    KEY_DOWN => m.set_translations(x, y + amount),
                    _ => {}
                }
            }
        }
        action
    }

    /// The panel drawn: the one shown, or the one the next tick shows.
    fn panel_drawn(&self) -> Option<Panel> {
        self.all_elements.or(self.current)
    }
}

impl Screen for HudLayoutEditorGui {
    fn init(&mut self, ctx: &mut Ctx) {
        let g = Geo::of(ctx);
        self.init_with(ctx.cb, &g);
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        let g = Geo::of(ctx);
        let held = [KEY_LEFT, KEY_RIGHT, KEY_UP, KEY_DOWN].map(|k| ctx.keys_held.contains(&k));
        self.tick_with(ctx.cb, &g, held);
        self.after_event(ctx.cb, &g);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        self.render(ui, mouse, true, false);
        let g = Geo::of(ui.ctx);
        self.after_event(ui.ctx.cb, &g);
    }

    fn draw_under(&mut self, ui: &mut Ui, mouse: (f32, f32), over: &dyn Screen) {
        self.render(ui, mouse, false, over.is_hud_editor());
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let g = Geo::of(ctx);
        let res = ctx.resolution();
        let (mx, my) = res.mouse(ctx.display.0, ctx.display.1, mouse.0, mouse.1);
        let button = button as i32;
        // The settings' key binding widgets read `Mouse.getEventButton`
        // when they draw.
        if let Some(ps) = self.panels.as_mut() {
            ps.settings.mouse_event(button);
        }
        if let (true, Some(a)) = (self.over_open_panel(mx, my), self.all_elements) {
            let requests = {
                let mut cx = ElemCtx::new(ctx, true);
                if let Some(ps) = self.panels.as_mut() {
                    ps.get_mut(a).mouse_click(&mut cx, mx, my, button);
                }
                std::mem::take(&mut cx.requests)
            };
            self.apply_requests(requests, true);
            if !self.positions.is_empty() {
                self.arrow_key_moves = 0;
            }
        } else {
            let mut io = Io::of(ctx);
            if !self.click_hud(&mut io, &g, mx, my, button) && !self.positions.is_empty() {
                self.arrow_key_moves = 0;
            }
        }
        self.after_event(ctx.cb, &g);
        self.pending.take().unwrap_or(Action::None)
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let g = Geo::of(ctx);
        let res = ctx.resolution();
        let (mx, my) = res.mouse(ctx.display.0, ctx.display.1, mouse.0, mouse.1);
        self.release_with(&mut Io::of(ctx), &g, mx, my, button as i32);
        self.after_event(ctx.cb, &g);
        self.pending.take().unwrap_or(Action::None)
    }

    /// `handleMouseInput`'s `Mouse.getEventDWheel()`: 120 a notch.
    fn mouse_scrolled(&mut self, ctx: &mut Ctx, delta: f32) {
        let n = (delta * 120.0).round() as i32;
        if let (Some(a), Some(ps)) = (self.all_elements, self.panels.as_mut()) {
            ps.get_mut(a).on_scroll(n);
        }
        let g = Geo::of(ctx);
        self.after_event(ctx.cb, &g);
    }

    fn key_typed(&mut self, ctx: &mut Ctx, _key: Key, ch: Option<char>) -> Action {
        let g = Geo::of(ctx);
        let n = ctx.key_code;
        // While the Mods panel's search field takes the keys, only Escape
        // reaches the editor's shortcuts (Ctrl+A selects the typed text,
        // not every mod; the arrows do not move mods).
        let typing = self.panel_drawn() == Some(Panel::Modules)
            && self.panels.as_ref().is_some_and(|p| p.modules.typing);
        let action = if typing && n != 1 {
            Action::None
        } else {
            self.key_with(&mut Io::of(ctx), &g, n)
        };
        // The settings' key binding widgets read `Keyboard.getEventKey`
        // when they draw; Escape closes the editor instead.
        if let (true, Some(p), Some(ps)) = (n != 1, self.panel_drawn(), self.panels.as_mut()) {
            let mut cx = ElemCtx::new(ctx, true);
            ps.get_mut(p).key_typed(&mut cx, ch.unwrap_or('\0'), n);
        }
        self.after_event(ctx.cb, &g);
        match self.pending.take() {
            Some(a) => a,
            None => action,
        }
    }

    fn take_action(&mut self) -> Action {
        self.pending.take().unwrap_or(Action::None)
    }

    fn is_hud_editor(&self) -> bool {
        true
    }

    fn is_layout_editor(&self) -> bool {
        true
    }

    /// `GuiNewChat.drawChat`: no chat while the mouse is on "?".
    fn hides_chat(&self, mouse: (i32, i32)) -> bool {
        self.help_button.b.contains(mouse.0, mouse.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::mods::{ARMOR_STATUS, KEY_STROKES};

    /// 854 × 480 at GUI scale 2: 427 × 240, CheatBreaker scale factor 1.
    fn fixture(tag: &str) -> (Cb, Geo) {
        let dir = std::env::temp_dir().join(format!("cb-editor-{tag}-{}", std::process::id()));
        let mut cb = Cb::new(&dir);
        for m in &mut cb.modules {
            m.anchor = None;
            m.enabled = false;
        }
        cb.event_order.clear();
        (cb, Geo::new(427, 240, 2, 1.0))
    }

    /// A 40 × 20 mod at the top left, `(x, y)` from its anchor's corner.
    fn put(cb: &mut Cb, name: &str, x: f32, y: f32) -> usize {
        let i = cb.module_index(name).unwrap();
        let m = &mut cb.modules[i];
        m.anchor = Some(GuiAnchor::LeftTop);
        m.enabled = true;
        m.set_dimensions(40.0, 20.0);
        m.set_translations(x, y);
        i
    }

    fn editor(cb: &mut Cb, g: &Geo) -> HudLayoutEditorGui {
        let mut e = HudLayoutEditorGui::new();
        e.init_with(cb, g);
        e
    }

    fn io<'a>(cb: &'a mut Cb, sounds: &'a mut Vec<String>) -> Io<'a> {
        Io {
            cb,
            sounds,
            ctrl: false,
            shift: false,
        }
    }

    fn translation(cb: &Cb, i: usize) -> (f32, f32) {
        (cb.modules[i].x_translation, cb.modules[i].y_translation)
    }

    #[test]
    fn init_gui_lays_out_the_buttons_and_panels() {
        let (mut cb, g) = fixture("init");
        let e = editor(&mut cb, &g);
        let at = |b: &ButtonElement| (b.b.x, b.b.y, b.b.width, b.b.height);
        assert_eq!(at(&e.buttons[0]), (163, 101, 100, 28));
        assert_eq!(e.buttons[0].option, "Mods");
        assert_eq!(at(&e.buttons[1]), (267, 101, 28, 28));
        assert_eq!(at(&e.buttons[2]), (131, 101, 28, 28));
        assert_eq!(at(&e.show_guides_button), (4, 208, 28, 28));
        assert_eq!(at(&e.help_button), (36, 208, 28, 28));
        assert_eq!(at(&e.bug_report_button), (68, 208, 140, 28));
        let ps = e.panels.as_ref().unwrap();
        let b = ps.modules.b;
        assert_eq!((b.x, b.y, b.width, b.height), (-352, 134, 370, 85));
        assert_eq!(ps.settings.b.x, 408);
        assert_eq!(ps.profiles.b.x, -352);
        assert_eq!(e.animation_phase, 5.0);
        assert_eq!(e.modules.len(), cb.modules.len());
    }

    #[test]
    fn the_logo_fades_in_faster_and_faster() {
        let (mut cb, g) = fixture("anim");
        let mut e = editor(&mut cb, &g);
        let mut seen = vec![e.animation_phase];
        for _ in 0..12 {
            e.tick_with(&mut cb, &g, [false; 4]);
            seen.push(e.animation_phase);
        }
        let want = [5, 9, 13, 17, 21, 25, 29, 33, 51, 78, 119, 180, 255];
        assert_eq!(seen, want.map(|v| v as f32));
    }

    #[test]
    fn rectangles_intersect_as_awt_does() {
        assert!(!intersects([8, 8, 44, 24], [55, 0, 145, 100]));
        assert!(intersects([98, 8, 44, 24], [55, 0, 145, 100]));
        // An empty selection touches nothing.
        assert!(!intersects([98, 8, 44, 24], [100, 10, 0, 50]));
        assert_eq!(distance([0, 0, 10, 10], [20, 0, 10, 4]), 225.0);
        assert_eq!(distance([18, 1, 10, 10], [20, 0, 10, 4]), 0.0);
    }

    #[test]
    fn the_panels_scissor_box_is_counted_from_the_top() {
        // n5 = 427, n6 = 240: x 28..398, y 135..220, two pixels a unit.
        assert_eq!(
            scissor_rect(28, 135, 398, 220, 2.0, 240, 480),
            [56, 270, 740, 170]
        );
        // Past the top left the box is cut (the renderer cuts it to the
        // bottom right).
        assert_eq!(scissor_rect(-10, -5, 10, 5, 1.0, 10, 10), [0, 0, 10, 5]);
    }

    #[test]
    fn the_buttons_open_and_close_panels_on_the_next_tick() {
        let (mut cb, g) = fixture("panels");
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        assert!(e.click_hud(&mut io(&mut cb, &mut sounds), &g, 200, 110, 0));
        assert_eq!(e.current, Some(Panel::Modules));
        assert_eq!(sounds, [PRESS]);
        e.tick_with(&mut cb, &g, [false; 4]);
        assert_eq!((e.current, e.all_elements), (None, Some(Panel::Modules)));
        assert_eq!(e.panels.as_ref().unwrap().modules.b.x, 28);
        // "Mods" again closes it.
        assert!(e.click_hud(&mut io(&mut cb, &mut sounds), &g, 200, 110, 0));
        assert!(e.all_menus_closed);
        e.tick_with(&mut cb, &g, [false; 4]);
        assert_eq!(e.all_elements, None);
        assert!(!e.all_menus_closed);
        assert_eq!(e.panels.as_ref().unwrap().modules.b.x, -352);
        // The cog swaps the settings in.
        e.click_hud(&mut io(&mut cb, &mut sounds), &g, 280, 110, 0);
        e.tick_with(&mut cb, &g, [false; 4]);
        assert_eq!(e.all_elements, Some(Panel::Settings));
        assert_eq!(e.panels.as_ref().unwrap().settings.b.x, 28);
    }

    #[test]
    fn dragging_moves_the_mod_and_undo_puts_it_back() {
        let (mut cb, g) = fixture("drag");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        // The box is 10..50 × 10..30.
        assert!(e.click_hud(&mut io(&mut cb, &mut sounds), &g, 30, 20, 0));
        assert_eq!(e.dragging, Some(a));
        assert_eq!(
            e.positions,
            [ModulePosition {
                module: a,
                x: 22.0,
                y: 12.0
            }]
        );
        // Not moved yet: nothing happens.
        e.drag_step(&mut cb, &g, 30, 20, false);
        assert!(!e.moved && e.undo.is_empty());
        e.drag_step(&mut cb, &g, 60, 50, false);
        assert!(e.moved);
        assert_eq!(translation(&cb, a), (38.0, 38.0));
        assert_eq!(e.undo.len(), 1);
        e.release_with(&mut io(&mut cb, &mut sounds), &g, 60, 50, 0);
        assert_eq!(e.dragging, None);
        assert_eq!(cb.modules[a].anchor, Some(GuiAnchor::LeftTop));
        // Ctrl+Z, then Ctrl+Y, which applies the same snapshot again.
        let mut i = io(&mut cb, &mut sounds);
        i.ctrl = true;
        e.key_with(&mut i, &g, 44);
        assert_eq!(translation(&cb, a), (8.0, 8.0));
        assert_eq!((e.undo.len(), e.redo.len()), (0, 1));
        let mut i = io(&mut cb, &mut sounds);
        i.ctrl = true;
        e.key_with(&mut i, &g, 21);
        assert_eq!(translation(&cb, a), (8.0, 8.0));
        assert_eq!((e.undo.len(), e.redo.len()), (1, 0));
    }

    #[test]
    fn a_drag_stays_two_units_inside_the_screen_unless_the_right_button_is_down() {
        let (mut cb, g) = fixture("clamp");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        e.click_hud(&mut io(&mut cb, &mut sounds), &g, 30, 20, 0);
        e.drag_step(&mut cb, &g, 0, 0, false);
        assert_eq!(translation(&cb, a), (0.0, 0.0));
        e.drag_step(&mut cb, &g, 0, 0, true);
        assert_eq!(translation(&cb, a), (-22.0, -12.0));
    }

    #[test]
    fn a_drop_in_another_section_changes_the_anchor() {
        let (mut cb, g) = fixture("anchor");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        e.click_hud(&mut io(&mut cb, &mut sounds), &g, 30, 20, 0);
        e.drag_step(&mut cb, &g, 400, 50, false);
        assert_eq!(translation(&cb, a), (378.0, 38.0));
        e.release_with(&mut io(&mut cb, &mut sounds), &g, 400, 50, 0);
        // The same place from the top right: 380 - (427 - 40 - 2).
        assert_eq!(cb.modules[a].anchor, Some(GuiAnchor::RightTop));
        assert_eq!(translation(&cb, a), (-5.0, 38.0));
        assert_eq!((e.positions[0].x, e.positions[0].y), (405.0, 12.0));
        assert_eq!(sounds.last().map(String::as_str), Some(PRESS));
    }

    #[test]
    fn a_dragged_mod_snaps_to_the_edge_of_another() {
        let (mut cb, g) = fixture("snap");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let b = put(&mut cb, KEY_STROKES, 98.0, 8.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        e.click_hud(&mut io(&mut cb, &mut sounds), &g, 30, 20, 0);
        // 101 is a unit off B's left edge (100).
        e.drag_step(&mut cb, &g, 121, 60, false);
        assert_eq!(translation(&cb, a), (98.0, 48.0));
        assert_eq!(translation(&cb, b), (98.0, 8.0));
        // Off: no snapping.
        let k = cb.global.index(global::SNAP_MODULES).unwrap();
        cb.global.0[k].value = Value::Bool(false);
        e.drag_step(&mut cb, &g, 122, 60, false);
        assert_eq!(translation(&cb, a), (100.0, 48.0));
    }

    #[test]
    fn the_sort_puts_the_farthest_mod_first() {
        let (mut cb, g) = fixture("sort");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let b = put(&mut cb, KEY_STROKES, 300.0, 100.0);
        let d = cb.module_index(crate::cb::mods::POTION_EFFECTS).unwrap();
        put(&mut cb, crate::cb::mods::POTION_EFFECTS, 20.0, 20.0);
        let mut order = [a, b];
        sort_by_distance(&mut order, &cb, &g, d);
        assert_eq!(order, [b, a]);
        let mut order = [b, a, d];
        sort_by_distance(&mut order, &cb, &g, d);
        assert_eq!(order, [b, a, d]);
    }

    #[test]
    fn a_selection_box_selects_the_mods_it_touches() {
        let (mut cb, g) = fixture("select");
        put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let b = put(&mut cb, KEY_STROKES, 98.0, 8.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        assert!(!e.click_hud(&mut io(&mut cb, &mut sounds), &g, 200, 100, 0));
        assert_eq!((e.mouse_x, e.mouse_y), (200, 100));
        e.finish_selection(&cb, &g, 55, 0);
        assert_eq!(
            e.positions,
            [ModulePosition {
                module: b,
                x: 55.0 - 98.0,
                y: -8.0
            }]
        );
        assert_eq!((e.mouse_x, e.mouse_y), (-1, -1));
        // A click on nothing clears the selection, with a sound.
        sounds.clear();
        e.click_hud(&mut io(&mut cb, &mut sounds), &g, 200, 100, 0);
        assert!(e.positions.is_empty());
        assert_eq!(sounds, [PRESS]);
    }

    #[test]
    fn a_corner_drag_resizes_round_the_opposite_corner() {
        let (mut cb, g) = fixture("resize");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        // The top left corner holds the bottom right still.
        assert!(e.click_hud(&mut io(&mut cb, &mut sounds), &g, 10, 12, 0));
        let dh = e.data_holder.unwrap();
        assert_eq!(dh.location, ScreenLocation::RightBottom);
        assert_eq!(dh.anchor, Some(GuiAnchor::LeftTop));
        assert_eq!(cb.modules[a].anchor, Some(GuiAnchor::RightBottom));
        assert_eq!(translation(&cb, a), (10.0 - 387.0, 10.0 - 220.0));
        assert_eq!(e.undo.len(), 1);
        // 20 units up and left: 1 + 20 / 115, to two decimals.
        e.drag_step(&mut cb, &g, 0, 2, false);
        assert_eq!(cb.modules[a].settings.float(SCALE), 1.17);
        e.release_with(&mut io(&mut cb, &mut sounds), &g, 0, 2, 0);
        assert!(e.data_holder.is_none());
        assert_eq!(cb.modules[a].anchor, Some(GuiAnchor::LeftTop));
        let (x, y) = translation(&cb, a);
        // The bottom right corner stays at (50, 30): 50 - 46.8 - 2.
        assert!((x - 1.2).abs() < 1e-3 && (y - 4.6).abs() < 1e-3, "{x}, {y}");
        // The range ends at 0.5 and 1.5.
        e.data_holder = Some(ModuleDataHolder::new(&cb, a, ScreenLocation::LeftTop, 0, 0));
        e.drag_step(&mut cb, &g, 200, 200, false);
        assert_eq!(cb.modules[a].settings.float(SCALE), 1.17);
    }

    #[test]
    fn the_right_button_on_a_corner_resets_the_scale() {
        let (mut cb, g) = fixture("rescale");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        set_scale(&mut cb, a, 1.25);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        // 1.25 × 40 = 50 wide: the top right corner is at (60, 10).
        assert!(e.click_hud(&mut io(&mut cb, &mut sounds), &g, 61, 11, 1));
        assert_eq!(cb.modules[a].settings.float(SCALE), 1.0);
        assert_eq!(cb.modules[a].anchor, Some(GuiAnchor::LeftTop));
        // The bottom left corner held still: (10, 35) - 20 high.
        let (x, y) = translation(&cb, a);
        assert!(
            (x - 8.0).abs() < 1e-4 && (y - 13.0).abs() < 1e-4,
            "{x}, {y}"
        );
    }

    #[test]
    fn undo_writes_master_scale_into_scale() {
        let (mut cb, g) = fixture("quirk");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let k = cb.global.index(global::MOD_SCALE_MULTIPLIER).unwrap();
        cb.global.0[k].value = Value::Float(1.5);
        let data = ModuleActionData::new(
            &cb,
            g.sf,
            &[ModulePosition {
                module: a,
                x: 0.0,
                y: 0.0,
            }],
        );
        data.apply(&mut cb);
        assert_eq!(cb.modules[a].settings.float(SCALE), 1.5);
        // Mods off the HUD are left out.
        cb.modules[a].anchor = None;
        let data = ModuleActionData::new(
            &cb,
            g.sf,
            &[ModulePosition {
                module: a,
                x: 0.0,
                y: 0.0,
            }],
        );
        assert!(data.entries.is_empty());
    }

    #[test]
    fn redo_past_the_cap_does_not_panic() {
        let (mut cb, g) = fixture("redo");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let mut e = editor(&mut cb, &g);
        e.positions.push(ModulePosition {
            module: a,
            x: 0.0,
            y: 0.0,
        });
        let snapshot = ModuleActionData::new(&cb, g.sf, &e.positions);
        e.redo = vec![snapshot; 51];
        let mut sounds = Vec::new();
        let mut i = io(&mut cb, &mut sounds);
        i.ctrl = true;
        e.key_with(&mut i, &g, 21);
        assert_eq!((e.undo.len(), e.redo.len()), (1, 50));
    }

    #[test]
    fn arrows_move_the_selection() {
        let (mut cb, g) = fixture("arrows");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let mut e = editor(&mut cb, &g);
        e.positions.push(ModulePosition {
            module: a,
            x: 0.0,
            y: 0.0,
        });
        let mut sounds = Vec::new();
        let mut key = |e: &mut HudLayoutEditorGui, cb: &mut Cb, n, ctrl, shift| {
            let mut i = io(cb, &mut sounds);
            i.ctrl = ctrl;
            i.shift = shift;
            e.key_with(&mut i, &g, n);
        };
        key(&mut e, &mut cb, KEY_RIGHT, false, false);
        assert_eq!(translation(&cb, a), (9.0, 8.0));
        key(&mut e, &mut cb, KEY_DOWN, true, false);
        assert_eq!(translation(&cb, a), (9.0, 12.0));
        key(&mut e, &mut cb, KEY_LEFT, false, true);
        assert_eq!(translation(&cb, a), (8.5, 12.0));
        key(&mut e, &mut cb, KEY_UP, true, true);
        assert_eq!(translation(&cb, a), (8.5, 11.75));
        // Held down, the arrows repeat from the eleventh tick, a whole
        // unit from the translation cut to an int.
        for _ in 0..10 {
            e.tick_with(&mut cb, &g, [true, false, false, false]);
        }
        assert_eq!(translation(&cb, a), (8.5, 11.75));
        e.tick_with(&mut cb, &g, [true, false, false, false]);
        assert_eq!(translation(&cb, a), (7.0, 11.0));
        e.tick_with(&mut cb, &g, [false, false, true, false]);
        assert_eq!(translation(&cb, a), (7.0, 10.0));
    }

    #[test]
    fn ctrl_shortcuts_select_reset_and_remove() {
        let (mut cb, g) = fixture("ctrl");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let b = put(&mut cb, KEY_STROKES, 98.0, 8.0);
        set_scale(&mut cb, a, 1.3);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        let mut i = io(&mut cb, &mut sounds);
        i.ctrl = true;
        e.key_with(&mut i, &g, 30);
        assert!(e.selected(a) && e.selected(b) && e.positions.len() == 2);
        e.key_with(&mut i, &g, 19);
        assert_eq!(i.cb.modules[a].settings.float(SCALE), 1.0);
        e.key_with(&mut i, &g, 45);
        assert!(!i.cb.modules[a].enabled && !i.cb.modules[b].enabled);
    }

    #[test]
    fn the_icons_open_the_settings_or_remove_the_mod() {
        let (mut cb, g) = fixture("icons");
        let a = put(&mut cb, ARMOR_STATUS, 8.0, 8.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        // The cog: 10..20 × 20..32.
        assert!(e.click_hud(&mut io(&mut cb, &mut sounds), &g, 12, 28, 0));
        assert_eq!(e.current, Some(Panel::Settings));
        let s = &e.panels.as_ref().unwrap().settings;
        assert_eq!((s.module, s.reset_color), (Some(a), false));
        assert_eq!(e.dragging, None);
        // The cross: 40..52 × 20..32.
        assert!(e.click_hud(&mut io(&mut cb, &mut sounds), &g, 45, 28, 0));
        assert!(!cb.modules[a].enabled);
        assert_eq!(sounds, [PRESS, PRESS]);
    }

    #[test]
    fn the_right_button_on_a_mod_puts_it_at_its_snap_position() {
        let (mut cb, g) = fixture("snapback");
        let a = put(&mut cb, ARMOR_STATUS, 30.0, 30.0);
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        // The box is 32..72 × 32..52, and 2..42 × 2..22 once moved: the
        // mouse is off every mod when Java looks again, so the click goes
        // on to start a selection box there.
        assert!(!e.click_hud(&mut io(&mut cb, &mut sounds), &g, 50, 40, 1));
        assert_eq!(translation(&cb, a), (0.0, 0.0));
        assert_eq!(e.undo.len(), 1);
        assert_eq!(e.dragging, None);
        assert_eq!((e.mouse_x, e.mouse_y), (50, 40));
        assert_eq!(sounds, [PRESS]);
    }

    #[test]
    fn the_eye_hides_the_boxes() {
        let (mut cb, g) = fixture("eye");
        let mut e = editor(&mut cb, &g);
        let mut sounds = Vec::new();
        e.click_hud(&mut io(&mut cb, &mut sounds), &g, 10, 220, 0);
        assert!(e.show_mod_size_outline);
        e.click_hud(&mut io(&mut cb, &mut sounds), &g, 100, 220, 0);
        assert_eq!(e.bug_report_open, not_experimental_build());
    }

    #[test]
    fn coming_back_from_a_prompt_reopens_the_settings() {
        let (mut cb, g) = fixture("reopen");
        let mut e = editor(&mut cb, &g);
        e.positions.push(ModulePosition {
            module: 0,
            x: 0.0,
            y: 0.0,
        });
        cb.current_module = Some(cb.modules[3].name.to_string());
        cb.last_setting_scroll = -42.0;
        cb.reopen_editor = Some(Panel::Settings);
        e.init_with(&mut cb, &g);
        assert_eq!(cb.reopen_editor, None);
        assert_eq!(e.current, Some(Panel::Settings));
        let s = &e.panels.as_ref().unwrap().settings;
        assert_eq!(
            (s.module, s.back, s.scroll.scroll_amount),
            (Some(3), Some(Panel::Modules), -42)
        );
        // initGui keeps the selection.
        assert_eq!(e.positions.len(), 1);
    }

    #[test]
    fn a_new_editor_ignores_a_stale_reopen() {
        let (mut cb, g) = fixture("stale");
        cb.reopen_editor = Some(Panel::Profiles);
        let e = editor(&mut cb, &g);
        assert_eq!((e.current, cb.reopen_editor), (None, None));
    }

    #[test]
    fn placing_a_mod_comes_back_to_a_new_editor_at_the_old_scroll() {
        let (mut cb, g) = fixture("place");
        let a = cb.module_index(ARMOR_STATUS).unwrap();
        let mut e = editor(&mut cb, &g);
        e.positions.push(ModulePosition {
            module: a,
            x: 0.0,
            y: 0.0,
        });
        e.show_mod_size_outline = true;
        e.panels.as_mut().unwrap().modules.scroll.scroll_amount = -100;
        let place = super::super::place::ModulePlaceGui::new(&mut cb, a);
        e.apply_requests(vec![Request::Open(Box::new(place))], true);
        assert!(e.placing);
        assert!(matches!(e.take_action(), Action::Open(_)));
        e.init_with(&mut cb, &g);
        assert_eq!(e.current, Some(Panel::Modules));
        assert_eq!(
            e.panels.as_ref().unwrap().modules.scroll.scroll_amount,
            -100
        );
        assert!(e.positions.is_empty() && !e.show_mod_size_outline && !e.placing);
        // Drawn under another screen, a screen to open is dropped.
        let place = super::super::place::ModulePlaceGui::new(&mut cb, a);
        e.apply_requests(vec![Request::Open(Box::new(place))], false);
        assert!(e.pending.is_none() && !e.placing);
    }

    #[test]
    fn a_new_profile_reloads_the_profiles_panel() {
        let (mut cb, g) = fixture("profiles");
        let mut e = editor(&mut cb, &g);
        cb.profiles_changed = true;
        e.after_event(&mut cb, &g);
        assert!(!cb.profiles_changed);
        // "Mod List" opens a new editor on the Mods panel.
        e.show_mod_size_outline = true;
        cb.reopen_editor = Some(Panel::Modules);
        e.after_event(&mut cb, &g);
        assert_eq!(e.current, Some(Panel::Modules));
        assert!(!e.show_mod_size_outline);
    }

    #[test]
    fn the_open_menu_key_respects_streamer_mode() {
        let (mut cb, _) = fixture("streamer");
        assert!(open_menu_pressed(&mut cb));
        assert!(cb.notifications.is_empty());
        let set = |cb: &mut Cb, name: &str, v: Value| {
            let k = cb.global.index(name).unwrap();
            cb.global.0[k].value = v;
        };
        set(&mut cb, global::STREAMER_MODE, Value::Bool(true));
        assert!(!open_menu_pressed(&mut cb));
        assert_eq!(
            cb.notifications[0].text,
            "Streamer mode is \u{a7}aenabled\u{a7}r! Press escape and hold \u{a7}6Mods\u{a7}r for \u{a7}b5.0 seconds\u{a7}r to open the Mod Menu."
        );
        assert_eq!(
            (cb.notifications[0].kind, cb.notifications[0].duration_ms),
            ("info", 5000)
        );
        set(&mut cb, global::HOLD_MODS_BUTTON, Value::Bool(false));
        assert!(!open_menu_pressed(&mut cb));
        assert_eq!(
            cb.notifications[1].text,
            "Streamer mode is \u{a7}aenabled\u{a7}r! Press escape and click \u{a7}6Mods\u{a7}r to open the Mod Menu."
        );
        set(&mut cb, global::NOTIFY_WHEN_PRESSED, Value::Bool(false));
        assert!(!open_menu_pressed(&mut cb));
        assert_eq!(cb.notifications.len(), 2);
        set(
            &mut cb,
            global::DISABLE_MOD_MENU_KEYBIND,
            Value::Bool(false),
        );
        assert!(open_menu_pressed(&mut cb));
    }

    #[test]
    fn the_help_button_hides_the_chat() {
        let (mut cb, g) = fixture("chat");
        let e = editor(&mut cb, &g);
        assert!(e.hides_chat((50, 220)));
        assert!(!e.hides_chat((10, 10)));
        assert!(e.is_hud_editor() && e.is_layout_editor() && !e.is_module_place());
    }

    #[test]
    fn awt_colours_round_each_channel() {
        assert_eq!(awt_color(1.0, 1.0, 1.0, 0.5), 0x80FF_FFFF);
        assert_eq!(awt_color(1.0, 1.0, 1.0, 0.0), 0x00FF_FFFF);
    }
}
