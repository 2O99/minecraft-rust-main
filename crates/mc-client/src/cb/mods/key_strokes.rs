//! `ModuleKeyStrokes` ("Key Strokes") and its `Key`: the movement keys,
//! the mouse buttons, the space bar and the sneak key as boxes that light
//! up while held, fading between their colours, with the clicks of the
//! last second.

use std::collections::HashSet;

use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module, SCALE};
use crate::cb::setting::{CondCtx, Level, Setting, Settings};
use crate::settings::GameSettings;
use mc_render::{DrawList, VanillaFont};

const MOVEMENT_KEYS: &str = "Show movement keys";
const CLICKS: &str = "Show clicks";
const SPACEBAR: &str = "Show spacebar";
const SNEAK: &str = "Show sneak key";
const LEFT_CPS: &str = "Left CPS";
const RIGHT_CPS: &str = "Right CPS";
const CPS_BACKGROUND_HEIGHT: &str = "CPS Background Height";
const CPS_COLOR: &str = "CPS Color";
const CPS_COLOR_PRESSED: &str = "CPS Color (Pressed)";
const SPACEBAR_LINE: &str = "Show Spacebar Line";
const CENTER_SPACEBAR_LINE: &str = "Center Spacebar Line";
const SPACEBAR_LINE_WIDTH: &str = "Spacebar Line Width";
const SPACEBAR_LINE_HEIGHT: &str = "Spacebar Line Height";
const SPACEBAR_HEIGHT: &str = "Spacebar Height";
const SNEAK_KEYBIND_NAME: &str = "Show Sneak Keybind Name";
const SNEAK_HEIGHT: &str = "Sneak Box Height";
const TEXT_SHADOW: &str = "Text Shadow";
const LITERAL_KEYS: &str = "Literal Keys";
const ARROWS: &str = "Replace names with arrows";
const LEGACY_POSITION: &str = "Legacy Position";
const BACKGROUND: &str = "Show Background";
const BORDER: &str = "Show Border";
const SPLIT_BOX_SIZE: &str = "Split Box Size";
const BOX_SIZE: &str = "Box size";
const BOX_SIZE_HEIGHT: &str = "Box size height";
const GAP: &str = "Gap";
const BORDER_THICKNESS: &str = "Border Thickness";
const TEXT_FADE_TIME: &str = "Text Fade Time";
const BACKGROUND_FADE_TIME: &str = "Background Fade Time";
const BORDER_FADE_TIME: &str = "Border Fade Time";
const TEXT_COLOR: &str = "Text Color";
const TEXT_COLOR_PRESSED: &str = "Text Color (Pressed)";
const BACKGROUND_COLOR: &str = "Background Color";
const BACKGROUND_COLOR_PRESSED: &str = "Background Color (Pressed)";
const BORDER_COLOR: &str = "Border Color";
const BORDER_COLOR_PRESSED: &str = "Border Color (Pressed)";

/// The "Left CPS" and "Right CPS" choices.
const CPS_MODES: [&str; 4] = ["OFF", "Replace Clicks", "With Clicks", "Separate"];
const REPLACE_CLICKS: &str = "Replace Clicks";
const WITH_CLICKS: &str = "With Clicks";
const SEPARATE: &str = "Separate";

/// `FontRenderer.FONT_HEIGHT / 2`, an int division.
const HALF_FONT_HEIGHT: f32 = 4.0;
/// `cpsScale` of the smaller click counts.
const CPS_SCALE: f32 = 0.6666;

/// `new ModuleKeyStrokes()`.
pub fn module() -> Module {
    let mut m = Module::new(super::KEY_STROKES);
    m.set_default_anchor(GuiAnchor::LeftTop);
    m.set_default_translations(0.0, 5.0);
    m.set_default_state(false);

    let clicks = |c: &CondCtx<'_>| c.own.bool(CLICKS);
    let spacebar = |c: &CondCtx<'_>| c.own.bool(SPACEBAR);
    let line = |c: &CondCtx<'_>| c.own.bool(SPACEBAR) && c.own.bool(SPACEBAR_LINE);
    let sneak = |c: &CondCtx<'_>| c.own.bool(SNEAK);
    let background = |c: &CondCtx<'_>| c.own.bool(BACKGROUND);
    let border = |c: &CondCtx<'_>| c.own.bool(BORDER);
    // `clicks && left.equals(x) || right.equals(x)`: the right button's
    // choice shows them even with the clicks hidden.
    let with_clicks = |c: &CondCtx<'_>| {
        (c.own.bool(CLICKS) && c.own.str(LEFT_CPS) == WITH_CLICKS)
            || c.own.str(RIGHT_CPS) == WITH_CLICKS
    };

    m.push(Setting::label("Key Options").level(Level::Simple));
    m.push(Setting::new(MOVEMENT_KEYS, true).level(Level::Simple));
    m.push(Setting::new(CLICKS, true).level(Level::Simple));
    m.push(Setting::new(SPACEBAR, false).level(Level::Simple));
    m.push(Setting::new(SNEAK, false).level(Level::Simple));

    m.push(
        Setting::label("Click Options")
            .level(Level::Medium)
            .cond(clicks),
    );
    m.push(
        Setting::choice(LEFT_CPS, "OFF", &CPS_MODES)
            .level(Level::Medium)
            .cond(clicks),
    );
    m.push(
        Setting::choice(RIGHT_CPS, "OFF", &CPS_MODES)
            .level(Level::Medium)
            .cond(clicks),
    );
    m.push(
        Setting::new(CPS_BACKGROUND_HEIGHT, 13.0f32)
            .range(10.0f32, 24.0f32)
            .unit("px")
            .level(Level::Medium)
            .cond(|c| {
                (c.own.bool(CLICKS) && c.own.str(LEFT_CPS) == SEPARATE)
                    || c.own.str(RIGHT_CPS) == SEPARATE
            }),
    );
    m.push(
        Setting::color(CPS_COLOR, -1)
            .level(Level::Simple)
            .cond(with_clicks),
    );
    m.push(
        Setting::color(CPS_COLOR_PRESSED, -16777216)
            .level(Level::Simple)
            .cond(with_clicks),
    );

    m.push(
        Setting::label("Spacebar Options")
            .level(Level::Medium)
            .cond(spacebar),
    );
    m.push(
        Setting::new(SPACEBAR_LINE, true)
            .level(Level::Medium)
            .cond(spacebar),
    );
    m.push(
        Setting::new(CENTER_SPACEBAR_LINE, false)
            .level(Level::Medium)
            .cond(line),
    );
    m.push(
        Setting::new(SPACEBAR_LINE_WIDTH, 4.0f32)
            .range(1.0f32, 8.0f32)
            .unit("px")
            .level(Level::Advanced)
            .cond(line),
    );
    m.push(
        Setting::new(SPACEBAR_LINE_HEIGHT, 1.0f32)
            .range(0.5f32, 2.0f32)
            .unit("px")
            .level(Level::Advanced)
            .cond(line),
    );
    m.push(
        Setting::new(SPACEBAR_HEIGHT, 50.0f32)
            .range(0.0f32, 100.0f32)
            .unit("%")
            .level(Level::Advanced)
            .cond(spacebar),
    );

    m.push(
        Setting::label("Sneak Options")
            .level(Level::Medium)
            .cond(sneak),
    );
    m.push(
        Setting::new(SNEAK_KEYBIND_NAME, false)
            .level(Level::Medium)
            .cond(sneak),
    );
    m.push(
        Setting::new(SNEAK_HEIGHT, 72.0f32)
            .range(45.0f32, 100.0f32)
            .unit("%")
            .level(Level::Advanced)
            .cond(sneak),
    );

    m.push(Setting::label("Text Options").level(Level::Medium));
    m.push(Setting::new(TEXT_SHADOW, false).level(Level::Medium));
    m.push(Setting::new(LITERAL_KEYS, false).level(Level::Medium));
    m.push(
        Setting::new(ARROWS, false)
            .level(Level::Simple)
            .cond(|c| c.own.bool(MOVEMENT_KEYS)),
    );
    m.push(
        Setting::new(LEGACY_POSITION, false)
            .level(Level::Medium)
            .cond(|c| c.own.bool(MOVEMENT_KEYS) || c.own.bool(CLICKS)),
    );

    m.push(Setting::label("Background Options").level(Level::Medium));
    m.push(Setting::new(BACKGROUND, true).level(Level::Medium));
    m.push(Setting::new(BORDER, false).level(Level::Medium));
    m.push(Setting::new(SPLIT_BOX_SIZE, false).level(Level::Medium));
    m.push(
        Setting::new(BOX_SIZE, 18.0f32)
            .range(10.0f32, 32.0f32)
            .unit("px")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(BOX_SIZE_HEIGHT, 18.0f32)
            .range(10.0f32, 32.0f32)
            .unit("px")
            .level(Level::Medium)
            .cond(|c| c.own.bool(SPLIT_BOX_SIZE)),
    );
    m.push(
        Setting::new(GAP, 1.0f32)
            .range(0.0f32, 4.0f32)
            .unit("px")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(BORDER_THICKNESS, 1.0f32)
            .range(0.0f32, 3.0f32)
            .unit("px")
            .level(Level::Medium)
            .cond(border),
    );

    m.push(Setting::label("Fade Options").level(Level::Medium));
    m.push(
        Setting::new(TEXT_FADE_TIME, 0.0f32)
            .range(0.0f32, 200.0f32)
            .unit("ms")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(BACKGROUND_FADE_TIME, 75.0f32)
            .range(0.0f32, 200.0f32)
            .unit("ms")
            .level(Level::Medium)
            .cond(background),
    );
    m.push(
        Setting::new(BORDER_FADE_TIME, 100.0f32)
            .range(0.0f32, 200.0f32)
            .unit("ms")
            .level(Level::Medium)
            .cond(border),
    );

    m.push(Setting::label("Color Options").level(Level::Simple));
    m.push(Setting::color(TEXT_COLOR, -1).level(Level::Simple));
    m.push(Setting::color(TEXT_COLOR_PRESSED, -16777216).level(Level::Simple));
    m.push(
        Setting::color(BACKGROUND_COLOR, 0x6F00_0000)
            .level(Level::Simple)
            .cond(background),
    );
    m.push(
        Setting::color(BACKGROUND_COLOR_PRESSED, 0x6FFF_FFFF)
            .level(Level::Simple)
            .cond(background),
    );
    m.push(
        Setting::color(BORDER_COLOR, 0x9F00_0000u32 as i32)
            .level(Level::Simple)
            .cond(border),
    );
    m.push(
        Setting::color(BORDER_COLOR_PRESSED, 0x9FFF_FFFFu32 as i32)
            .level(Level::Simple)
            .cond(border),
    );

    m.set_preview_icon("minecraft/client/icons/mods/wasd.png", 55.0, 37.0);
    m.description = "Displays when your movement keys, mouse or spacebar is pressed.";
    m.creators = vec!["Fyu"];
    m.imp = Some(Box::new(KeyStrokes::default()));
    m
}

/// The key codes `updateKeyElements` and `Key.render` read from
/// `mc.gameSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Codes {
    pub forward: i32,
    pub left: i32,
    pub back: i32,
    pub right: i32,
    pub jump: i32,
    pub attack: i32,
    pub use_item: i32,
    pub sneak: i32,
}

impl Codes {
    pub fn of(s: &GameSettings) -> Codes {
        let code = |desc: &str| {
            crate::keys::KEY_BINDINGS
                .iter()
                .find(|k| k.description == desc)
                .map_or(0, |k| k.code(s))
        };
        Codes {
            forward: code("key.forward"),
            left: code("key.left"),
            back: code("key.back"),
            right: code("key.right"),
            jump: code("key.jump"),
            attack: code("key.attack"),
            use_item: code("key.use"),
            sneak: code("key.sneak"),
        }
    }
}

/// What `Key.render` reads from LWJGL and the game.
pub struct Input<'a> {
    /// `mc.currentScreen` is null, a `GuiContainer` or the
    /// `HudLayoutEditorGui`: only then does a held key light up.
    pub screen_allows: bool,
    /// `Keyboard.isKeyDown`.
    pub keys_held: &'a HashSet<i32>,
    /// `Mouse.isButtonDown` for buttons 0–2.
    pub mouse_held: [bool; 3],
    pub codes: Codes,
    /// `leftCPS.size()` and `rightCPS.size()`.
    pub left_cps: usize,
    pub right_cps: usize,
    /// `System.currentTimeMillis`.
    pub now: i64,
}

impl Input<'_> {
    /// `Mouse.isButtonDown` for the attack (−100) and use (−99) codes,
    /// else `Keyboard.isKeyDown` (LWJGL throws for another mouse button's
    /// code; the port reads it as up).
    pub fn held(&self, code: i32) -> bool {
        match code {
            -100 => self.mouse_held[0],
            -99 => self.mouse_held[1],
            c => c > 0 && self.keys_held.contains(&c),
        }
    }
}

/// The colour settings `Key.render` is given (`getColorValue`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    pub text: i32,
    pub text_pressed: i32,
    pub background: i32,
    pub background_pressed: i32,
    pub border: i32,
    pub border_pressed: i32,
    pub clicks: i32,
    pub clicks_pressed: i32,
}

impl Colors {
    pub fn of(s: &Settings) -> Colors {
        Colors {
            text: s.color(TEXT_COLOR),
            text_pressed: s.color(TEXT_COLOR_PRESSED),
            background: s.color(BACKGROUND_COLOR),
            background_pressed: s.color(BACKGROUND_COLOR_PRESSED),
            border: s.color(BORDER_COLOR),
            border_pressed: s.color(BORDER_COLOR_PRESSED),
            clicks: s.color(CPS_COLOR),
            clicks_pressed: s.color(CPS_COLOR_PRESSED),
        }
    }
}

/// The colours a fade runs between, taken at a key's last press or
/// release: from (`*PressedColor`) to (`*UnpressedColor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edge {
    background: (i32, i32),
    text: (i32, i32),
    clicks: (i32, i32),
    border: (i32, i32),
}

/// The colours a key draws with in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shades {
    pub background: i32,
    pub text: i32,
    /// `getCPSTextColor`.
    pub clicks: i32,
    /// `getTextShadowColor`: the spacebar line's shadow.
    pub shadow: i32,
    pub border: i32,
}

/// `(a, r, g, b)` of an ARGB colour (`Color.getAlpha` ...).
fn channels(c: i32) -> [i32; 4] {
    [(c >> 24) & 255, (c >> 16) & 255, (c >> 8) & 255, c & 255]
}

/// `new Color(r, g, b, a).getRGB()`.
fn argb(a: i32, r: i32, g: i32, b: i32) -> i32 {
    (a << 24) | (r << 16) | (g << 8) | b
}

/// `t` of the way from `from` to `to`, a channel at a time:
/// `(int) Math.abs(t·to + (1 − t)·from)`.
pub fn fade((from, to): (i32, i32), t: f32) -> i32 {
    let (f, o) = (channels(from), channels(to));
    let mix = |i: usize| (t * o[i] as f32 + (1.0 - t) * f[i] as f32).abs() as i32;
    argb(mix(0), mix(1), mix(2), mix(3))
}

/// `Key`: one box, the input it shows and its fade.
#[derive(Debug, Clone, Default)]
pub struct Key {
    pub display: String,
    pub code: i32,
    pub width: f32,
    pub height: f32,
    pressed: bool,
    last_pressed: i64,
    /// Unset until the first press: CheatBreaker's colours are null then,
    /// which never matters because `lastPressed` is 0.
    edge: Option<Edge>,
}

impl Key {
    pub fn new(display: String, code: i32, width: f32, height: f32) -> Key {
        Key {
            display,
            code,
            width,
            height,
            ..Key::default()
        }
    }

    fn same_layout(&self, o: &Key) -> bool {
        self.display == o.display
            && self.code == o.code
            && self.width.to_bits() == o.width.to_bits()
            && self.height.to_bits() == o.height.to_bits()
    }

    /// The first half of `Key.render`: whether the key is held, its press
    /// or release, and this frame's colours.
    pub fn shades(&mut self, s: &Settings, input: &Input<'_>, c: &Colors) -> Shades {
        let now = input.now;
        let pressed = input.screen_allows && input.held(self.code);
        if pressed != self.pressed {
            self.pressed = pressed;
            self.last_pressed = now;
            let pair = |off: i32, on: i32| if pressed { (off, on) } else { (on, off) };
            self.edge = Some(Edge {
                background: pair(c.background, c.background_pressed),
                text: pair(c.text, c.text_pressed),
                clicks: pair(c.clicks, c.clicks_pressed),
                border: pair(c.border, c.border_pressed),
            });
        }
        let since = (now - self.last_pressed) as f32;
        let edge = self.edge;
        let fading = |time: f32| edge.filter(|_| since < time).map(|e| (e, since / time));
        let pick = |off: i32, on: i32| if pressed { on } else { off };
        let background = match fading(s.float(BACKGROUND_FADE_TIME)) {
            Some((e, t)) => fade(e.background, t),
            None => pick(c.background, c.background_pressed),
        };
        let (text, clicks, shadow) = match fading(s.float(TEXT_FADE_TIME)) {
            Some((e, t)) => {
                let text = fade(e.text, t);
                let [a, r, g, b] = channels(text);
                (text, fade(e.clicks, t), argb(a, r / 4, g / 4, b / 4))
            }
            None => {
                let text = pick(c.text, c.text_pressed);
                let [_, r, g, b] = channels(text);
                let clicks = pick(c.clicks, c.clicks_pressed);
                (text, clicks, argb(255, r / 4, g / 4, b / 4))
            }
        };
        let border = match fading(s.float(BORDER_FADE_TIME)) {
            Some((e, t)) => fade(e.border, t),
            None => pick(c.border, c.border_pressed),
        };
        Shades {
            background,
            text,
            clicks,
            shadow,
            border,
        }
    }

    /// `Key.render`: the box at (x, y), its border, and its name, its
    /// clicks or (for the jump key) the spacebar line.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        l: &mut DrawList,
        font: &VanillaFont,
        s: &Settings,
        input: &Input<'_>,
        x: f32,
        y: f32,
        c: &Colors,
        shadow: bool,
    ) {
        let shades = self.shades(s, input, c);
        let (w, h) = (self.width, self.height);
        if s.bool(BACKGROUND) {
            l.rect(x, y, x + w, y + h, shades.background as u32);
        }
        if s.bool(BORDER) {
            let bt = s.float(BORDER_THICKNESS);
            super::draw_outline(
                l,
                x - bt,
                y - bt,
                x + w + bt,
                y + h + bt,
                bt,
                shades.border as u32,
            );
        }
        if self.code == input.codes.jump && s.bool(SPACEBAR_LINE) {
            let line_h = s.float(SPACEBAR_LINE_HEIGHT);
            let half = w / (12.0 - s.float(SPACEBAR_LINE_WIDTH));
            let pos = if s.bool(CENTER_SPACEBAR_LINE) {
                h / 2.0 - line_h / 2.0
            } else {
                3.0
            };
            if shadow {
                l.rect(
                    x + w / 2.0 - half + 1.0,
                    y + pos + 1.0,
                    x + w / 2.0 + half + 1.0,
                    y + pos + 1.0 + line_h,
                    shades.shadow as u32,
                );
            }
            l.rect(
                x + w / 2.0 - half,
                y + pos,
                x + w / 2.0 + half,
                y + pos + line_h,
                shades.text as u32,
            );
            return;
        }
        let legacy = s.bool(LEGACY_POSITION);
        let name_half = (font.string_width(&self.display) / 2) as f32;
        let (mut x_pos, mut y_pos) = if legacy {
            (
                x + w / 2.0 - name_half,
                y + h / 2.0 - HALF_FONT_HEIGHT + 1.0,
            )
        } else {
            (
                x + w / 2.0 - name_half + 0.26,
                y + h / 2.0 - HALF_FONT_HEIGHT + 0.65,
            )
        };
        let box_size = s.float(BOX_SIZE);
        let attack = self.code == input.codes.attack;
        let use_item = self.code == input.codes.use_item;
        let option = if attack {
            s.str(LEFT_CPS)
        } else if use_item {
            s.str(RIGHT_CPS)
        } else {
            ""
        };
        if attack || use_item {
            if box_size > 14.0 && option == WITH_CLICKS {
                l.push();
                l.scale(CPS_SCALE, CPS_SCALE, 1.0);
                let clicks_y = y + h / 2.0 - HALF_FONT_HEIGHT + 6.0;
                let n = if self.display == "RMB" {
                    input.right_cps
                } else {
                    input.left_cps
                };
                let clicks = format!("{n} CPS");
                let clicks_x = x + w / 2.0 - font.string_width(&clicks) as f32 / 2.0 * CPS_SCALE;
                font.draw_to(
                    l,
                    &clicks,
                    clicks_x / CPS_SCALE,
                    clicks_y / CPS_SCALE,
                    shades.clicks as u32,
                    shadow,
                );
                l.pop();
                y_pos = y + h / 2.0 - HALF_FONT_HEIGHT - 3.0;
            } else if option == REPLACE_CLICKS {
                l.push();
                // glScalef(1), then glScalef(0.6666) for each of the two
                // buttons this key is bound like that has clicks.
                let mut cps_scale = 1.0f32;
                let mut clicks = self.display.clone();
                let suffix = if box_size < 15.0 { "" } else { " CPS" };
                for (bound, n) in [(attack, input.left_cps), (use_item, input.right_cps)] {
                    if bound && n > 0 {
                        clicks = format!("{n}{suffix}");
                        if box_size > 15.0 {
                            cps_scale = CPS_SCALE;
                            l.scale(CPS_SCALE, CPS_SCALE, 1.0);
                        }
                    }
                }
                let half = font.string_width(&clicks) as f32 / 2.0 * cps_scale;
                let changed = box_size > 15.0 && clicks != self.display;
                if legacy {
                    x_pos = x + w / 2.0 - half;
                    y_pos = y + h / 2.0 - HALF_FONT_HEIGHT + if changed { 2.0 } else { 1.0 };
                } else {
                    x_pos = x + w / 2.0 - half + 0.26;
                    y_pos = y + h / 2.0 - HALF_FONT_HEIGHT + if changed { 1.65 } else { 0.65 };
                }
                font.draw_to(
                    l,
                    &clicks,
                    x_pos / cps_scale,
                    y_pos / cps_scale,
                    shades.text as u32,
                    shadow,
                );
                l.pop();
            }
        }
        if option != REPLACE_CLICKS {
            font.draw_to(l, &self.display, x_pos, y_pos, shades.text as u32, shadow);
        }
    }
}

/// The keys `updateKeyElements` lays out.
#[derive(Debug, Clone, Default)]
pub struct Keys {
    pub forward: Key,
    pub left: Key,
    pub back: Key,
    pub right: Key,
    pub attack: Key,
    pub use_item: Key,
    pub space: Key,
    pub sneak: Key,
}

impl Keys {
    fn all(&self) -> [&Key; 8] {
        [
            &self.forward,
            &self.left,
            &self.back,
            &self.right,
            &self.attack,
            &self.use_item,
            &self.space,
            &self.sneak,
        ]
    }

    fn same_layout(&self, o: &Keys) -> bool {
        self.all()
            .iter()
            .zip(o.all())
            .all(|(a, b)| a.same_layout(b))
    }
}

/// `getKeyOrMouseName`: "LMB" / "RMB" for the first two mouse buttons,
/// LWJGL's `BUTTONn` for the others, a key's symbol with "Literal Keys",
/// else `Keyboard.getKeyName` (empty where LWJGL has no name and Java
/// carries a null, which draws nothing).
pub fn key_or_mouse_name(code: i32, literal: bool) -> String {
    if code < 0 {
        // Mouse.getButtonName: BUTTON0 to BUTTON15.
        return match code + 100 {
            0 => "LMB".to_string(),
            1 => "RMB".to_string(),
            b @ 2..=15 => format!("BUTTON{b}"),
            _ => String::new(),
        };
    }
    if literal {
        let symbol = match code {
            41 => Some("~"),
            12 | 74 => Some("-"),
            40 => Some("'"),
            26 => Some("["),
            27 => Some("]"),
            43 => Some("\\"),
            53 | 181 => Some("/"),
            51 => Some(","),
            52 => Some("."),
            39 => Some(";"),
            13 => Some("="),
            200 => Some("▲"),
            208 => Some("▼"),
            203 => Some("◀"),
            205 => Some("▶"),
            55 => Some("*"),
            78 => Some("+"),
            _ => None,
        };
        if let Some(s) = symbol {
            return s.to_string();
        }
    }
    crate::keys::key_name(code).unwrap_or_default().to_string()
}

/// `updateKeyElements`: the keys' names and sizes. A name wider than its
/// box (times the mod's "Scale") is cut to its first letter.
pub fn update_key_elements(s: &Settings, font: &VanillaFont, c: Codes) -> Keys {
    let literal = s.bool(LITERAL_KEYS);
    let name = |code: i32| key_or_mouse_name(code, literal);
    let arrows = s.bool(ARROWS);
    let bt = if s.bool(BORDER) {
        s.float(BORDER_THICKNESS)
    } else {
        0.0
    };
    let box_size = s.float(BOX_SIZE);
    let box_height = if s.bool(SPLIT_BOX_SIZE) {
        s.float(BOX_SIZE_HEIGHT)
    } else {
        box_size
    };
    let scale = s.float(SCALE);
    // `width > room ? name.substring(0, 1) : name`.
    let fit = |name: String, room: f32| {
        if font.string_width(&name) as f32 * scale > room {
            name.chars().next().map(String::from).unwrap_or_default()
        } else {
            name
        }
    };
    let movement = |arrow: &str, code: i32| {
        let shown = if arrows {
            arrow.to_string()
        } else {
            fit(name(code), box_size)
        };
        Key::new(shown, code, box_size, box_height)
    };
    let forward = movement("▲", c.forward);
    let left = movement("◀", c.left);
    let back = movement("▼", c.back);
    let right = movement("▶", c.right);
    let gap = s.float(GAP);
    let mouse_width = (left.width + back.width + right.width + gap + bt * 2.0) / 2.0;
    let full_width = left.width + back.width + right.width + 2.0 * gap + bt * 4.0;
    let sneak = if s.bool(SNEAK_KEYBIND_NAME) {
        name(c.sneak)
    } else {
        "SNEAK".to_string()
    };
    Keys {
        attack: Key::new(
            fit(name(c.attack), mouse_width),
            c.attack,
            mouse_width,
            box_height,
        ),
        use_item: Key::new(
            fit(name(c.use_item), mouse_width),
            c.use_item,
            mouse_width,
            box_height,
        ),
        space: Key::new(
            fit(name(c.jump), full_width),
            c.jump,
            full_width,
            box_height * s.float(SPACEBAR_HEIGHT) / 100.0,
        ),
        sneak: Key::new(
            fit(sneak, full_width),
            c.sneak,
            full_width,
            box_height * s.float(SNEAK_HEIGHT) / 100.0,
        ),
        forward,
        left,
        back,
        right,
    }
}

/// `ModuleKeyStrokes`' state: its keys and the clicks it counts.
#[derive(Debug, Default)]
pub struct KeyStrokes {
    pub keys: Option<Keys>,
    /// `leftCPS` / `rightCPS`: when the buttons were clicked.
    pub left_cps: Vec<i64>,
    pub right_cps: Vec<i64>,
}

impl KeyStrokes {
    /// `updateKeyElements`, whenever its result changes. CheatBreaker
    /// calls it from the settings' `onChange`, slider drags, profile loads
    /// and mod resets; comparing the layout covers those, and a key
    /// rebound in Controls too. A new layout starts every key unpressed,
    /// as the new `Key`s do.
    pub fn update_keys(&mut self, s: &Settings, font: &VanillaFont, codes: Codes) {
        let keys = update_key_elements(s, font, codes);
        if !self.keys.as_ref().is_some_and(|k| k.same_layout(&keys)) {
            self.keys = Some(keys);
        }
    }

    /// `leftCPS.removeIf(t < now − 1000)` and the same for the right.
    pub fn prune(&mut self, now: i64) {
        self.left_cps.retain(|&t| t >= now - 1000);
        self.right_cps.retain(|&t| t >= now - 1000);
    }

    /// `onGuiDraw` once scaled and moved: the keys and the separate
    /// counters, which are centred on the mod's last width. Returns the
    /// mod's new size (`setDimensions`).
    pub fn render(
        &mut self,
        mod_width: f32,
        s: &Settings,
        l: &mut DrawList,
        font: &VanillaFont,
        input: &Input<'_>,
    ) -> (f32, f32) {
        let Some(k) = self.keys.as_mut() else {
            return (0.0, 0.0);
        };
        let gap = s.float(GAP);
        let bt = if s.bool(BORDER) {
            s.float(BORDER_THICKNESS)
        } else {
            0.0
        };
        let cps_height = s.float(CPS_BACKGROUND_HEIGHT);
        let c = Colors::of(s);
        let shadow = s.bool(TEXT_SHADOW);
        let (mut width, mut height) = (0.0f32, 0.0f32);
        if s.bool(MOVEMENT_KEYS) {
            let middle = k.left.width + gap + bt * 2.0;
            let row = k.forward.height + gap + bt * 2.0;
            let right = k.left.width + k.back.width + 2.0 * gap + bt * 4.0;
            k.forward.render(l, font, s, input, middle, 0.0, &c, shadow);
            k.left.render(l, font, s, input, 0.0, row, &c, shadow);
            k.back.render(l, font, s, input, middle, row, &c, shadow);
            k.right.render(l, font, s, input, right, row, &c, shadow);
            width = k.left.width + k.back.width + k.right.width + 2.0 * gap + bt * 2.0;
            height += k.forward.height + 2.0 * gap + k.back.height;
        }
        if s.bool(CLICKS) {
            let y = height + bt * 4.0;
            let x = k.attack.width + gap + bt * 2.0;
            k.attack.render(l, font, s, input, 0.0, y, &c, shadow);
            k.use_item.render(l, font, s, input, x, y, &c, shadow);
            width = k.attack.width + k.use_item.width + gap + bt * 2.0;
            height += k.use_item.height + gap + bt * 2.0;
        }
        if s.bool(SPACEBAR) {
            k.space
                .render(l, font, s, input, 0.0, height + bt * 4.0, &c, shadow);
            width = k.space.width;
            height += k.space.height + gap + bt * 2.0;
        }
        if s.bool(SNEAK) {
            k.sneak
                .render(l, font, s, input, 0.0, height + bt * 4.0, &c, shadow);
            width = k.attack.width + k.use_item.width + gap + bt * 2.0;
            height += k.sneak.height + gap + bt * 2.0;
        }
        let counters = [
            (LEFT_CPS, input.left_cps, " CPS"),
            (RIGHT_CPS, input.right_cps, " RCPS"),
        ];
        for (choice, count, suffix) in counters {
            if s.str(choice) != SEPARATE {
                continue;
            }
            let text = format!("{count}{suffix}");
            let row = k.left.width + k.back.width + k.right.width + 2.0 * gap;
            let top = height + bt * 4.0;
            if s.bool(BACKGROUND) {
                l.rect(
                    0.0,
                    top,
                    row + bt * 4.0,
                    top + cps_height,
                    c.background as u32,
                );
            }
            if s.bool(BORDER) {
                super::draw_outline(
                    l,
                    -bt,
                    height + bt * 3.0,
                    row + bt * 5.0,
                    height + bt * 5.0 + cps_height,
                    bt,
                    c.border as u32,
                );
            }
            let x = mod_width / 2.0 - (font.string_width(&text) / 2) as f32 - 0.1;
            let y = top + (cps_height / 2.0 - 3.49);
            font.draw_to(l, &text, x, y, c.clicks as u32, shadow);
            width = k.attack.width + k.use_item.width + gap + bt * 2.0;
            height += cps_height + gap + bt * 2.0;
        }
        (width, height - gap + bt * 2.0)
    }
}

impl ModImpl for KeyStrokes {
    /// `onGuiDraw`.
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        let fonts = hud.ctx.fonts;
        let codes = Codes::of(hud.ctx.settings);
        self.update_keys(&m.settings, &fonts.vanilla, codes);
        let now = hud.ctx.now;
        hud.list.push();
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
        self.prune(now);
        let info = hud.info;
        let input = Input {
            screen_allows: !info.screen_open || info.container_open || info.layout_editor_open,
            keys_held: &info.keys_held,
            mouse_held: hud.ctx.mouse_down,
            codes,
            left_cps: self.left_cps.len(),
            right_cps: self.right_cps.len(),
            now,
        };
        let (w, h) = self.render(m.width, &m.settings, hud.list, &fonts.vanilla, &input);
        m.set_dimensions(w, h);
        hud.list.pop();
    }

    /// `onClick`.
    fn click(&mut self, _m: &mut Module, button: i32, now_ms: i64) {
        match button {
            0 => self.left_cps.push(now_ms),
            1 => self.right_cps.push(now_ms),
            _ => {}
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::mods::test_font;
    use crate::cb::setting::Value;
    use crate::cb::{Cb, Owner};

    fn codes() -> Codes {
        Codes::of(&GameSettings::default())
    }

    fn input(held: &HashSet<i32>, now: i64, screen_allows: bool) -> Input<'_> {
        Input {
            screen_allows,
            keys_held: held,
            mouse_held: [false; 3],
            codes: codes(),
            left_cps: 0,
            right_cps: 0,
            now,
        }
    }

    fn set(m: &mut Module, name: &str, v: Value) {
        m.settings.get_mut(name).value = v;
    }

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        let names: Vec<&str> = m.settings.iter().skip(5).map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "label",
                MOVEMENT_KEYS,
                CLICKS,
                SPACEBAR,
                SNEAK,
                "label",
                LEFT_CPS,
                RIGHT_CPS,
                CPS_BACKGROUND_HEIGHT,
                CPS_COLOR,
                CPS_COLOR_PRESSED,
                "label",
                SPACEBAR_LINE,
                CENTER_SPACEBAR_LINE,
                SPACEBAR_LINE_WIDTH,
                SPACEBAR_LINE_HEIGHT,
                SPACEBAR_HEIGHT,
                "label",
                SNEAK_KEYBIND_NAME,
                SNEAK_HEIGHT,
                "label",
                TEXT_SHADOW,
                LITERAL_KEYS,
                ARROWS,
                LEGACY_POSITION,
                "label",
                BACKGROUND,
                BORDER,
                SPLIT_BOX_SIZE,
                BOX_SIZE,
                BOX_SIZE_HEIGHT,
                GAP,
                BORDER_THICKNESS,
                "label",
                TEXT_FADE_TIME,
                BACKGROUND_FADE_TIME,
                BORDER_FADE_TIME,
                "label",
                TEXT_COLOR,
                TEXT_COLOR_PRESSED,
                BACKGROUND_COLOR,
                BACKGROUND_COLOR_PRESSED,
                BORDER_COLOR,
                BORDER_COLOR_PRESSED,
            ]
        );
        let values: Vec<String> = m
            .settings
            .iter()
            .skip(5)
            .map(|s| s.value.java_string())
            .collect();
        assert_eq!(
            values,
            [
                "Key Options",
                "true",
                "true",
                "false",
                "false",
                "Click Options",
                "OFF",
                "OFF",
                "13.0",
                "-1",
                "-16777216",
                "Spacebar Options",
                "true",
                "false",
                "4.0",
                "1.0",
                "50.0",
                "Sneak Options",
                "false",
                "72.0",
                "Text Options",
                "false",
                "false",
                "false",
                "false",
                "Background Options",
                "true",
                "false",
                "false",
                "18.0",
                "18.0",
                "1.0",
                "1.0",
                "Fade Options",
                "0.0",
                "75.0",
                "100.0",
                "Color Options",
                "-1",
                "-16777216",
                "1862270976",
                "1879048191",
                "-1627389952",
                "-1610612737",
            ]
        );
        use Level::{Advanced as A, Medium as M, Simple as S};
        let levels: Vec<Level> = m.settings.iter().skip(5).filter_map(|s| s.level).collect();
        assert_eq!(
            levels,
            [
                S, S, S, S, S, M, M, M, M, S, S, M, M, M, A, A, A, M, M, A, M, M, M, S, M, M, M, M,
                M, S, M, M, M, M, M, M, M, S, S, S, S, S, S, S
            ]
        );
        let s = &m.settings;
        let bounds = |n: &str| (s.get(n).min_f(), s.get(n).max_f(), s.get(n).unit.clone());
        assert_eq!(
            bounds(CPS_BACKGROUND_HEIGHT),
            (Some(10.0), Some(24.0), "px".into())
        );
        assert_eq!(
            bounds(SPACEBAR_LINE_WIDTH),
            (Some(1.0), Some(8.0), "px".into())
        );
        assert_eq!(
            bounds(SPACEBAR_LINE_HEIGHT),
            (Some(0.5), Some(2.0), "px".into())
        );
        assert_eq!(
            bounds(SPACEBAR_HEIGHT),
            (Some(0.0), Some(100.0), "%".into())
        );
        assert_eq!(bounds(SNEAK_HEIGHT), (Some(45.0), Some(100.0), "%".into()));
        assert_eq!(bounds(BOX_SIZE), (Some(10.0), Some(32.0), "px".into()));
        assert_eq!(
            bounds(BOX_SIZE_HEIGHT),
            (Some(10.0), Some(32.0), "px".into())
        );
        assert_eq!(bounds(GAP), (Some(0.0), Some(4.0), "px".into()));
        assert_eq!(
            bounds(BORDER_THICKNESS),
            (Some(0.0), Some(3.0), "px".into())
        );
        for n in [TEXT_FADE_TIME, BACKGROUND_FADE_TIME, BORDER_FADE_TIME] {
            assert_eq!(bounds(n), (Some(0.0), Some(200.0), "ms".into()));
        }
        assert_eq!(s.get(LEFT_CPS).accepted, CPS_MODES);
        assert_eq!(s.get(RIGHT_CPS).accepted, CPS_MODES);
        assert_eq!(m.anchor, Some(GuiAnchor::LeftTop));
        assert_eq!((m.x_translation, m.y_translation), (0.0, 5.0));
        assert!(!m.enabled);
        assert_eq!(m.creators, ["Fyu"]);
    }

    #[test]
    fn conditions_keep_the_java_precedence() {
        let mut cb = Cb::new(&std::env::temp_dir());
        let i = cb.module_index(super::super::KEY_STROKES).unwrap();
        let shown =
            |cb: &Cb, n: &str| cb.condition_met(Owner::Module(i), cb.modules[i].settings.get(n));
        assert!(!shown(&cb, CPS_COLOR));
        assert!(!shown(&cb, CPS_BACKGROUND_HEIGHT));
        assert!(shown(&cb, LEFT_CPS));
        let s = &mut cb.modules[i].settings;
        s.get_mut(CLICKS).value = Value::Bool(false);
        s.get_mut(LEFT_CPS).value = Value::Str(WITH_CLICKS.into());
        s.get_mut(RIGHT_CPS).value = Value::Str(SEPARATE.into());
        assert!(!shown(&cb, LEFT_CPS));
        assert!(!shown(&cb, CPS_COLOR), "the left choice needs the clicks");
        assert!(shown(&cb, CPS_BACKGROUND_HEIGHT), "the right one does not");
        let s = &mut cb.modules[i].settings;
        s.get_mut(SPACEBAR).value = Value::Bool(true);
        s.get_mut(SPACEBAR_LINE).value = Value::Bool(false);
        assert!(shown(&cb, SPACEBAR_HEIGHT));
        assert!(!shown(&cb, SPACEBAR_LINE_WIDTH));
        assert!(shown(&cb, LEGACY_POSITION));
        assert!(!shown(&cb, BORDER_FADE_TIME));
    }

    #[test]
    fn key_names_follow_get_key_or_mouse_name() {
        assert_eq!(key_or_mouse_name(-100, false), "LMB");
        assert_eq!(key_or_mouse_name(-99, true), "RMB");
        assert_eq!(key_or_mouse_name(-98, false), "BUTTON2");
        assert_eq!(key_or_mouse_name(-85, false), "BUTTON15");
        assert_eq!(key_or_mouse_name(-84, false), "");
        assert_eq!(key_or_mouse_name(-101, false), "");
        assert_eq!(key_or_mouse_name(17, false), "W");
        assert_eq!(key_or_mouse_name(41, false), "GRAVE");
        assert_eq!(key_or_mouse_name(41, true), "~");
        assert_eq!(key_or_mouse_name(181, true), "/");
        assert_eq!(key_or_mouse_name(74, true), "-");
        assert_eq!(key_or_mouse_name(205, true), "▶");
        assert_eq!(key_or_mouse_name(205, false), "RIGHT");
        assert_eq!(key_or_mouse_name(57, true), "SPACE");
        assert_eq!(key_or_mouse_name(84, false), "");
    }

    #[test]
    fn keys_are_laid_out_as_update_key_elements() {
        let Some(font) = test_font() else { return };
        let mut m = module();
        let k = update_key_elements(&m.settings, &font, codes());
        let look = |k: &Key| (k.display.clone(), k.code, k.width, k.height);
        assert_eq!(look(&k.forward), ("W".into(), 17, 18.0, 18.0));
        assert_eq!(look(&k.right), ("D".into(), 32, 18.0, 18.0));
        assert_eq!(look(&k.attack), ("LMB".into(), -100, 27.5, 18.0));
        assert_eq!(look(&k.use_item), ("RMB".into(), -99, 27.5, 18.0));
        assert_eq!(look(&k.space), ("SPACE".into(), 57, 56.0, 9.0));
        assert_eq!(look(&k.sneak), ("SNEAK".into(), 42, 56.0, 12.96));

        set(&mut m, ARROWS, Value::Bool(true));
        set(&mut m, BORDER, Value::Bool(true));
        set(&mut m, SPLIT_BOX_SIZE, Value::Bool(true));
        set(&mut m, BOX_SIZE_HEIGHT, Value::Float(20.0));
        let k = update_key_elements(&m.settings, &font, codes());
        let arrows = [&k.forward, &k.left, &k.back, &k.right].map(|k| k.display.clone());
        assert_eq!(arrows, ["▲", "◀", "▼", "▶"]);
        assert_eq!(look(&k.attack), ("LMB".into(), -100, 28.5, 20.0));
        assert_eq!(look(&k.space), ("SPACE".into(), 57, 60.0, 10.0));

        // Names wider than their box keep their first letter.
        let mut m = module();
        set(&mut m, BOX_SIZE, Value::Float(10.0));
        set(&mut m, SNEAK_KEYBIND_NAME, Value::Bool(true));
        let mut c = codes();
        c.forward = 200;
        let k = update_key_elements(&m.settings, &font, c);
        assert_eq!(k.forward.display, "U", "UP is 12 px");
        assert_eq!(k.sneak.display, "L", "LSHIFT is 34 px, the row 32");
        set(&mut m, BOX_SIZE, Value::Float(18.0));
        let k = update_key_elements(&m.settings, &font, c);
        assert_eq!(
            (k.forward.display.as_str(), k.sneak.display.as_str()),
            ("UP", "LSHIFT")
        );
        // "Scale" counts: UP is 12 × 1.5 = 18 wide.
        set(&mut m, SCALE, Value::Float(1.5));
        let k = update_key_elements(&m.settings, &font, c);
        assert_eq!(k.forward.display, "UP");
        set(&mut m, BOX_SIZE, Value::Float(17.0));
        let k = update_key_elements(&m.settings, &font, c);
        assert_eq!(k.forward.display, "U");
    }

    #[test]
    fn the_mod_is_sized_as_on_gui_draw() {
        let Some(font) = test_font() else { return };
        let held = HashSet::new();
        let size = |m: &Module| {
            let mut ks = KeyStrokes::default();
            ks.update_keys(&m.settings, &font, codes());
            let mut l = DrawList::new(854, 480, 427.0, 240.0);
            ks.render(
                m.width,
                &m.settings,
                &mut l,
                &font,
                &input(&held, 1_000_000, true),
            )
        };
        let mut m = module();
        assert_eq!(size(&m), (56.0, 56.0));
        set(&mut m, SPACEBAR, Value::Bool(true));
        assert_eq!(size(&m), (56.0, 66.0));
        set(&mut m, BORDER, Value::Bool(true));
        assert_eq!(size(&m), (60.0, 72.0));
        let mut m = module();
        set(&mut m, LEFT_CPS, Value::Str(SEPARATE.into()));
        assert_eq!(size(&m), (56.0, 70.0));
        set(&mut m, SNEAK, Value::Bool(true));
        set(&mut m, MOVEMENT_KEYS, Value::Bool(false));
        // Clicks 18 + 1, sneak 12.96 + 1, the counter 13 + 1, less a gap.
        let (w, h) = size(&m);
        assert_eq!(w, 56.0);
        assert!((h - 45.96).abs() < 1e-4, "{h}");
    }

    #[test]
    fn a_held_key_fades_to_its_pressed_colours() {
        let mut m = module();
        set(&mut m, BACKGROUND_FADE_TIME, Value::Float(100.0));
        set(&mut m, TEXT_FADE_TIME, Value::Float(100.0));
        let s = &m.settings;
        let c = Colors::of(s);
        let mut key = Key::new("W".into(), 17, 18.0, 18.0);
        let up = HashSet::new();
        let down = HashSet::from([17]);
        let hex = |v: u32| v as i32;
        let shades = |key: &mut Key, held: &HashSet<i32>, now: i64, allows: bool| {
            let sh = key.shades(s, &input(held, now, allows), &c);
            [sh.background, sh.text, sh.clicks, sh.shadow, sh.border]
        };
        let unpressed = [0x6F00_0000, -1, -1, hex(0xFF3F_3F3F), hex(0x9F00_0000)];
        assert_eq!(shades(&mut key, &up, 1000, true), unpressed);
        // Held under a screen that is no container: still up.
        assert_eq!(shades(&mut key, &down, 1500, false), unpressed);
        assert_eq!(shades(&mut key, &down, 2000, true), unpressed);
        assert_eq!(
            shades(&mut key, &down, 2050, true),
            [
                0x6F7F_7F7F,
                hex(0xFF7F_7F7F),
                hex(0xFF7F_7F7F),
                hex(0xFF1F_1F1F),
                hex(0x9F7F_7F7F)
            ]
        );
        let pressed = [
            0x6FFF_FFFF,
            -16777216,
            -16777216,
            hex(0xFF00_0000),
            hex(0x9FFF_FFFF),
        ];
        assert_eq!(shades(&mut key, &down, 2100, true), pressed);
        // Released: back from the pressed colours.
        assert_eq!(shades(&mut key, &up, 3000, true), pressed);
        assert_eq!(shades(&mut key, &up, 3100, true), unpressed);
    }

    #[test]
    fn only_the_first_mouse_buttons_are_read_from_the_mouse() {
        let held = HashSet::from([0, 17, -98]);
        let mut i = input(&held, 0, true);
        i.mouse_held = [true, false, true];
        assert!(i.held(-100));
        assert!(!i.held(-99));
        assert!(!i.held(-98), "Java throws on a third button");
        assert!(!i.held(0));
        assert!(i.held(17));
    }

    #[test]
    fn clicks_count_for_a_second() {
        let mut m = module();
        let mut ks = KeyStrokes::default();
        for t in [1000, 1500, 2100] {
            ks.click(&mut m, 0, t);
        }
        ks.click(&mut m, 1, 1100);
        ks.click(&mut m, 2, 1100);
        ks.prune(2200);
        assert_eq!(ks.left_cps, [1500, 2100]);
        assert!(ks.right_cps.is_empty());
    }

    #[test]
    fn a_new_layout_resets_the_keys() {
        let Some(font) = test_font() else { return };
        let mut m = module();
        let mut ks = KeyStrokes::default();
        ks.update_keys(&m.settings, &font, codes());
        let down = HashSet::from([17]);
        let c = Colors::of(&m.settings);
        let k = ks.keys.as_mut().unwrap();
        k.forward.shades(&m.settings, &input(&down, 5000, true), &c);
        assert!(k.forward.pressed);
        ks.update_keys(&m.settings, &font, codes());
        assert!(ks.keys.as_ref().unwrap().forward.pressed, "same layout");
        set(&mut m, GAP, Value::Float(2.0));
        ks.update_keys(&m.settings, &font, codes());
        assert!(!ks.keys.as_ref().unwrap().forward.pressed);
    }
}
