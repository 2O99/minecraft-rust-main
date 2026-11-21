//! "Keymod", ported from the 600 Client (`KeymodModule` and `KeymodHud`):
//! a compact panel with a label, the clicks per second after an accent
//! bar, the movement keys after a divider and a ring that follows the
//! mouse around a dot.
//!
//! The 600 Client steps its pulses and the ring once a rendered frame,
//! tuned for 60 frames a second; here they are stepped by the time that
//! passed, so they look the same at any frame rate.

use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{Level, Setting, Settings};
use mc_render::{DrawList, TextureId, VanillaFont};

use super::key_strokes::Codes;

pub const RAINBOW_CHROMA: &str = "Rainbow Chroma";
/// The 600 Client's "Label": a setting called "label" is a heading here.
pub const LABEL: &str = "Panel Label";
pub const CUSTOM_LABEL: &str = "Custom Label";
pub const TEXT_COLOR: &str = "Text Color";
pub const TEXT_PULSE_COLOR: &str = "Text Pulse Color";
pub const TEXT_PULSE: &str = "Text Pulse";
pub const TEXT_RAINBOW: &str = "Text Rainbow";
pub const TEXT_SHADOW: &str = "Text Shadow";
pub const BACKGROUND_COLOR: &str = "Background Color";
pub const SIDEBAR_COLOR: &str = "Sidebar Color";
pub const SIDEBAR_PULSE_COLOR: &str = "Sidebar Pulse Color";
pub const SIDEBAR_PULSE: &str = "Sidebar Pulse";
pub const SIDEBAR_RAINBOW: &str = "Sidebar Rainbow";
pub const DIVIDER_COLOR: &str = "Divider Color";
pub const DIVIDER_PULSE_COLOR: &str = "Divider Pulse Color";
pub const DIVIDER_PULSE: &str = "Divider Pulse";
pub const DIVIDER_RAINBOW: &str = "Divider Rainbow";
pub const CIRCLE_COLOR: &str = "Circle Color";
pub const CIRCLE_PULSE_COLOR: &str = "Circle Pulse Color";
pub const CIRCLE_PULSE: &str = "Circle Pulse";
pub const CIRCLE_RAINBOW: &str = "Circle Rainbow";
pub const CIRCLE_MULTIPLIER_X: &str = "Circle Horizontal Multiplier";
pub const CIRCLE_MULTIPLIER_Y: &str = "Circle Vertical Multiplier";
pub const CIRCLE_SMOOTH_X: &str = "Circle Horizontal Smoothing";
pub const CIRCLE_SMOOTH_Y: &str = "Circle Vertical Smoothing";
pub const CPS_COLOR: &str = "CPS Color";
pub const CPS_PULSE_COLOR: &str = "CPS Pulse Color";
pub const CPS_PULSE: &str = "CPS Pulse";
pub const CPS_RAINBOW: &str = "CPS Rainbow";
pub const CPS_SHADOW: &str = "CPS Shadow";
pub const WASD_COLOR: &str = "WASD Color";
pub const WASD_PRESSED_COLOR: &str = "WASD Pressed Color";
pub const WASD_RAINBOW: &str = "WASD Rainbow";
pub const WASD_SHADOW: &str = "WASD Shadow";

pub const LABEL_CLIENT: &str = "600 Client";
pub const LABEL_USERNAME: &str = "Username";
pub const LABEL_KEYMOD: &str = "Keymod";
/// Not in the 600 Client: the "Custom Label" text.
pub const LABEL_CUSTOM: &str = "Custom";
pub const LABEL_NONE: &str = "None";
const LABELS: [&str; 5] = [
    LABEL_CLIENT,
    LABEL_USERNAME,
    LABEL_KEYMOD,
    LABEL_CUSTOM,
    LABEL_NONE,
];

/// `BLUE`.
const BLUE: i32 = -12_417_292;

/// The parts that pulse, in `PART_*` order.
const PART_TEXT: usize = 0;
const PART_SIDEBAR: usize = 1;
const PART_DIVIDER: usize = 2;
const PART_CIRCLE: usize = 3;
const PART_CPS: usize = 4;
/// Each part's pulse colour, in `PART_*` order.
const PULSE_COLORS: [&str; 5] = [
    TEXT_PULSE_COLOR,
    SIDEBAR_PULSE_COLOR,
    DIVIDER_PULSE_COLOR,
    CIRCLE_PULSE_COLOR,
    CPS_PULSE_COLOR,
];

/// The frame the 600 Client's numbers are per.
const FRAME_MS: f32 = 1000.0 / 60.0;
/// `PULSE_DECAY_PER_FRAME`.
const PULSE_DECAY: f32 = 20.0;
/// `CIRCLE_RANGE_X` / `CIRCLE_RANGE_Y`.
const CIRCLE_RANGE_X: f32 = 12.0;
const CIRCLE_RANGE_Y: f32 = 10.0;

/// `KeymodHud`'s layout.
pub const HEIGHT: f32 = 54.0;
const OFFSET_X: f32 = 1.0;
const OFFSET_Y: f32 = 6.0;
const MIN_BAR_WIDTH: f32 = 60.0;
const TAIL_WIDTH: f32 = 58.0;
const BAR_TOP: f32 = 14.0;
const BAR_BOTTOM: f32 = 35.0;
const TAIL_BOTTOM: f32 = 48.0;
/// `glLineWidth` of the divider and the ring, in screen pixels.
const DIVIDER_PX: f32 = 3.0;
const RING_PX: f32 = 5.0;
/// The ring's radius and the dot's, and their segments (`i * 5°`).
const RING_RADIUS: f32 = 5.0;
const DOT_RADIUS: f32 = 2.0;
const SEGMENTS: usize = 72;

/// `new KeymodModule()`.
pub fn module() -> Module {
    let mut m = Module::new(super::KEYMOD);
    m.set_default_anchor(GuiAnchor::LeftMiddle);
    m.set_default_translations(2.0, -40.0);
    m.set_default_state(false);

    m.push(Setting::label("General").level(Level::Simple));
    m.push(
        Setting::new(RAINBOW_CHROMA, false)
            .desc("Makes rainbow colors cycle much faster.")
            .level(Level::Medium),
    );

    m.push(Setting::label("Text").level(Level::Simple));
    m.push(
        Setting::choice(LABEL, LABEL_CLIENT, &LABELS)
            .desc("Text shown at the top of the panel.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(CUSTOM_LABEL, "")
            .level(Level::Simple)
            .cond(|c| c.own.str(LABEL) == LABEL_CUSTOM),
    );
    m.push(Setting::color(TEXT_COLOR, BLUE).level(Level::Simple));
    m.push(Setting::color(TEXT_PULSE_COLOR, -1).level(Level::Medium));
    m.push(
        Setting::new(TEXT_PULSE, false)
            .desc("Flashes the label when you left click.")
            .level(Level::Medium),
    );
    m.push(Setting::new(TEXT_RAINBOW, false).level(Level::Simple));
    m.push(Setting::new(TEXT_SHADOW, true).level(Level::Simple));

    m.push(Setting::label("Background").level(Level::Simple));
    m.push(Setting::color(BACKGROUND_COLOR, 0x500F_0F0F).level(Level::Simple));

    m.push(Setting::label("Sidebar").level(Level::Simple));
    m.push(Setting::color(SIDEBAR_COLOR, BLUE).level(Level::Simple));
    m.push(Setting::color(SIDEBAR_PULSE_COLOR, -1).level(Level::Medium));
    m.push(
        Setting::new(SIDEBAR_PULSE, false)
            .desc("Flashes the sidebar when you left click.")
            .level(Level::Medium),
    );
    m.push(Setting::new(SIDEBAR_RAINBOW, false).level(Level::Simple));

    m.push(Setting::label("Divider").level(Level::Simple));
    m.push(Setting::color(DIVIDER_COLOR, BLUE).level(Level::Simple));
    m.push(Setting::color(DIVIDER_PULSE_COLOR, -1).level(Level::Medium));
    m.push(
        Setting::new(DIVIDER_PULSE, false)
            .desc("Flashes the divider when you left click.")
            .level(Level::Medium),
    );
    m.push(Setting::new(DIVIDER_RAINBOW, false).level(Level::Simple));

    m.push(Setting::label("Mouse Circle").level(Level::Simple));
    m.push(Setting::color(CIRCLE_COLOR, BLUE).level(Level::Simple));
    m.push(Setting::color(CIRCLE_PULSE_COLOR, -1).level(Level::Medium));
    m.push(
        Setting::new(CIRCLE_PULSE, false)
            .desc("Flashes the circle when you left click.")
            .level(Level::Medium),
    );
    m.push(Setting::new(CIRCLE_RAINBOW, false).level(Level::Simple));
    m.push(
        Setting::new(CIRCLE_MULTIPLIER_X, 6.0f32)
            .range(0.5f32, 12.0f32)
            .desc("How far the circle moves for horizontal mouse movement.")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(CIRCLE_MULTIPLIER_Y, 2.5f32)
            .range(0.5f32, 12.0f32)
            .desc("How far the circle moves for vertical mouse movement.")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(CIRCLE_SMOOTH_X, 1.2f32)
            .range(0.1f32, 5.0f32)
            .desc("How many pixels per frame the circle moves horizontally.")
            .level(Level::Advanced),
    );
    m.push(
        Setting::new(CIRCLE_SMOOTH_Y, 0.9f32)
            .range(0.1f32, 5.0f32)
            .desc("How many pixels per frame the circle moves vertically.")
            .level(Level::Advanced),
    );

    m.push(Setting::label("CPS").level(Level::Simple));
    m.push(Setting::color(CPS_COLOR, -51_646).level(Level::Simple));
    m.push(Setting::color(CPS_PULSE_COLOR, -1).level(Level::Medium));
    m.push(
        Setting::new(CPS_PULSE, false)
            .desc("Flashes the CPS counter when you left click.")
            .level(Level::Medium),
    );
    m.push(Setting::new(CPS_RAINBOW, false).level(Level::Simple));
    m.push(Setting::new(CPS_SHADOW, false).level(Level::Simple));

    m.push(Setting::label("WASD").level(Level::Simple));
    m.push(Setting::color(WASD_COLOR, BLUE).level(Level::Simple));
    m.push(Setting::color(WASD_PRESSED_COLOR, -12_454_722).level(Level::Simple));
    m.push(Setting::new(WASD_RAINBOW, false).level(Level::Simple));
    m.push(Setting::new(WASD_SHADOW, false).level(Level::Simple));

    m.set_preview_icon("minecraft/client/icons/mods/wasd.png", 55.0, 37.0);
    m.description = "Compact WASD, CPS and mouse movement panel.";
    m.creators = vec!["600 Client"];
    m.imp = Some(Box::new(Keymod::default()));
    m
}

/// `getLabelText`.
pub fn label_text(s: &Settings, username: &str) -> String {
    match s.str(LABEL) {
        LABEL_NONE => String::new(),
        LABEL_USERNAME => username.to_string(),
        LABEL_CUSTOM => s.str(CUSTOM_LABEL).to_string(),
        other => other.to_string(),
    }
}

/// `rainbow()`: the hue of the moment, at 80% saturation and brightness,
/// opaque.
fn rainbow(s: &Settings, now: i64) -> u32 {
    let period = if s.bool(RAINBOW_CHROMA) { 1000 } else { 7500 };
    let hue = now.rem_euclid(period) as f32 / period as f32;
    0xFF00_0000 | (mc_world::biome::hsb_to_rgb(hue, 0.8, 0.8) & 0xFF_FFFF)
}

/// `getColor(part)`.
fn color(s: &Settings, color: &str, rainbow_on: &str, now: i64) -> u32 {
    if s.bool(rainbow_on) {
        rainbow(s, now)
    } else {
        s.color(color) as u32
    }
}

/// `step`: `current` moved toward `target` by at most `amount`.
fn step(current: f32, target: f32, amount: f32) -> f32 {
    if current < target {
        (current + amount).min(target)
    } else if current > target {
        (current - amount).max(target)
    } else {
        current
    }
}

/// The Keymod's state between frames.
#[derive(Debug, Default)]
pub struct Keymod {
    /// When the left button was clicked, for the last second's count.
    pub clicks: Vec<i64>,
    /// `pulseAlpha`, per part.
    pub pulse: [f32; 5],
    /// `circleOffsetX` / `circleOffsetY`.
    pub offset: (f32, f32),
    /// Where the ring is heading.
    target: (f32, f32),
    /// The mouse's motion and the time not yet turned into a target: at
    /// least a 60 fps frame of it, so a faster frame rate (with a count or
    /// two of motion a frame) moves the ring as far.
    motion: (f32, f32, f32),
    /// The last frame's time.
    last_frame: Option<i64>,
}

impl Keymod {
    /// `updateMouse`: the pulses fade and the ring steps toward the
    /// mouse's motion (`dx` right, `dy` down), or back to the middle while
    /// a screen is open.
    pub fn update_mouse(&mut self, s: &Settings, dx: f32, dy: f32, screen_open: bool, now: i64) {
        let dt = self
            .last_frame
            .map_or(0.0, |t| (now - t).clamp(0, 250) as f32);
        self.last_frame = Some(now);
        let frames = dt / FRAME_MS;
        for a in &mut self.pulse {
            *a = (*a - PULSE_DECAY * frames).max(0.0);
        }
        if screen_open {
            self.target = (0.0, 0.0);
            self.motion = (0.0, 0.0, 0.0);
        } else {
            self.motion.0 += dx;
            self.motion.1 += dy;
            self.motion.2 += dt;
            if self.motion.2 >= FRAME_MS {
                // The motion of one 60 fps frame.
                let k = FRAME_MS / self.motion.2;
                self.target = (
                    (self.motion.0 * k * s.float(CIRCLE_MULTIPLIER_X))
                        .clamp(-CIRCLE_RANGE_X, CIRCLE_RANGE_X),
                    (self.motion.1 * k * s.float(CIRCLE_MULTIPLIER_Y))
                        .clamp(-CIRCLE_RANGE_Y, CIRCLE_RANGE_Y),
                );
                self.motion = (0.0, 0.0, 0.0);
            }
        }
        self.offset.0 = step(
            self.offset.0,
            self.target.0,
            s.float(CIRCLE_SMOOTH_X) * frames,
        );
        self.offset.1 = step(
            self.offset.1,
            self.target.1,
            s.float(CIRCLE_SMOOTH_Y) * frames,
        );
    }

    /// `onClick`: a left click counts, and starts every part's pulse at
    /// its pulse colour's alpha.
    pub fn on_click(&mut self, s: &Settings, button: i32, now: i64) {
        if button != 0 {
            return;
        }
        self.clicks.push(now);
        for (a, name) in self.pulse.iter_mut().zip(PULSE_COLORS) {
            *a = ((s.color(name) as u32) >> 24) as f32;
        }
    }

    /// The left clicks of the last second.
    pub fn cps(&mut self, now: i64) -> usize {
        self.clicks.retain(|&t| t >= now - 1000);
        self.clicks.len()
    }

    /// `getPulseColor(part)`: the pulse colour at its fading alpha, or
    /// nothing.
    fn pulse_color(&self, s: &Settings, part: usize, on: &str) -> Option<u32> {
        let alpha = self.pulse[part] as u32;
        (s.bool(on) && alpha > 0)
            .then(|| (alpha.min(255) << 24) | (s.color(PULSE_COLORS[part]) as u32 & 0xFF_FFFF))
    }

    /// `KeymodHud.render` at the mod's origin: the panel for `label`, the
    /// keys held (`[forward, left, back, right]`) and `cps`. Returns its
    /// size.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        s: &Settings,
        l: &mut DrawList,
        font: &VanillaFont,
        label: &str,
        keys: [bool; 4],
        cps: usize,
        now: i64,
    ) -> (f32, f32) {
        let bar = (font.string_width(label) as f32).max(MIN_BAR_WIDTH);
        let total = bar + TAIL_WIDTH;
        // The divider and the ring are GL lines: their width is in pixels.
        let (x0, _) = l.to_pixels(0.0, 0.0);
        let (x1, _) = l.to_pixels(1.0, 0.0);
        let per_unit = (x1 - x0).abs().max(0.01);

        l.push();
        l.translate(OFFSET_X, OFFSET_Y, 0.0);
        let background = s.color(BACKGROUND_COLOR) as u32;
        l.rect(0.0, BAR_TOP, bar, BAR_BOTTOM, background);
        fill(
            l,
            &[
                [bar, BAR_TOP],
                [bar, BAR_BOTTOM],
                [bar + 15.0, TAIL_BOTTOM],
                [total, TAIL_BOTTOM],
                [total, BAR_TOP],
            ],
            background,
        );

        let sidebar = color(s, SIDEBAR_COLOR, SIDEBAR_RAINBOW, now);
        l.rect(-1.0, BAR_TOP, 2.0, BAR_BOTTOM, sidebar);
        if let Some(p) = self.pulse_color(s, PART_SIDEBAR, SIDEBAR_PULSE) {
            l.rect(-1.0, BAR_TOP, 2.0, BAR_BOTTOM, p);
        }

        let divider_x = total - 42.0;
        let half = DIVIDER_PX / 2.0 / per_unit;
        let divider = color(s, DIVIDER_COLOR, DIVIDER_RAINBOW, now);
        l.rect(divider_x - half, -6.0, divider_x + half, 12.0, divider);
        if let Some(p) = self.pulse_color(s, PART_DIVIDER, DIVIDER_PULSE) {
            l.rect(divider_x - half, -6.0, divider_x + half, 12.0, p);
        }

        // renderCircle: the dot stays, the ring follows the mouse.
        let (cx, cy) = (total - 24.0, 31.0);
        let (rx, ry) = (cx + self.offset.0, cy + self.offset.1);
        let ring_half = RING_PX / 2.0 / per_unit;
        let circle = color(s, CIRCLE_COLOR, CIRCLE_RAINBOW, now);
        let circle_pulse = self.pulse_color(s, PART_CIRCLE, CIRCLE_PULSE);
        for c in std::iter::once(circle).chain(circle_pulse) {
            fill(l, &circle_points(cx, cy, DOT_RADIUS), c);
        }
        for c in std::iter::once(circle).chain(circle_pulse) {
            ring(l, rx, ry, RING_RADIUS, ring_half, c);
        }

        if !label.is_empty() {
            let shadow = s.bool(TEXT_SHADOW);
            let text = color(s, TEXT_COLOR, TEXT_RAINBOW, now);
            font.draw_to(l, label, 0.0, 0.0, text, shadow);
            if let Some(p) = self.pulse_color(s, PART_TEXT, TEXT_PULSE) {
                font.draw_to(l, label, 0.0, 0.0, p, shadow);
            }
        }

        let keys_x = total - 26.0;
        let shadow = s.bool(WASD_SHADOW);
        let wasd = |pressed: bool| {
            if pressed {
                s.color(WASD_PRESSED_COLOR) as u32
            } else {
                color(s, WASD_COLOR, WASD_RAINBOW, now)
            }
        };
        let [forward, left, back, right] = keys;
        font.draw_to(l, "W", keys_x, -6.0, wasd(forward), shadow);
        font.draw_to(l, "S", keys_x, 4.0, wasd(back), shadow);
        font.draw_to(l, "A", keys_x - 10.0, 4.0, wasd(left), shadow);
        font.draw_to(l, "D", keys_x + 10.0, 4.0, wasd(right), shadow);

        // renderCps: the count at 12, "CPS" centred on 34.
        let count = cps.to_string();
        let label_x = (34 - font.string_width("CPS") / 2) as f32;
        let shadow = s.bool(CPS_SHADOW);
        let cps_color = color(s, CPS_COLOR, CPS_RAINBOW, now);
        let cps_pulse = self.pulse_color(s, PART_CPS, CPS_PULSE);
        for c in std::iter::once(cps_color).chain(cps_pulse) {
            font.draw_to(l, "CPS", label_x, 21.0, c, shadow);
            font.draw_to(l, &count, 12.0, 21.0, c, shadow);
        }
        l.pop();
        (total + OFFSET_X, HEIGHT)
    }
}

/// The points of a circle (`i * 5°`).
fn circle_points(cx: f32, cy: f32, r: f32) -> Vec<[f32; 2]> {
    (0..SEGMENTS)
        .map(|i| {
            let a = (i as f32 * 5.0).to_radians();
            [cx + a.cos() * r, cy + a.sin() * r]
        })
        .collect()
}

/// A convex polygon in an ARGB colour.
fn fill(l: &mut DrawList, points: &[[f32; 2]], argb: u32) {
    let [r, g, b, a] = mc_render::gui::argb(argb);
    l.bind(TextureId::WHITE);
    l.set_color(r, g, b, a);
    l.polygon(points);
    l.set_color(1.0, 1.0, 1.0, 1.0);
}

/// `circle(x, y, radius, width)`: a `GL_LINE_LOOP` `half` units either
/// side of the radius.
fn ring(l: &mut DrawList, cx: f32, cy: f32, radius: f32, half: f32, argb: u32) {
    let c = mc_render::gui::argb(argb);
    let (inner, outer) = ((radius - half).max(0.0), radius + half);
    l.set_color(1.0, 1.0, 1.0, 1.0);
    l.bind(TextureId::WHITE);
    let at = |i: usize, r: f32| {
        let a = (i as f32 * 5.0).to_radians();
        [cx + a.cos() * r, cy + a.sin() * r]
    };
    for i in 0..SEGMENTS {
        l.quad(
            [
                at(i, inner),
                at(i, outer),
                at(i + 1, outer),
                at(i + 1, inner),
            ],
            [[0.0; 2]; 4],
            [c; 4],
        );
    }
}

impl ModImpl for Keymod {
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        let now = hud.ctx.now;
        let info = hud.info;
        let [dx, dy] = info.mouse_delta;
        self.update_mouse(&m.settings, dx, dy, info.screen_open, now);
        // getRawMovementControls: the keys as they are, whatever the screen.
        let c = Codes::of(hud.ctx.settings);
        let held = |code: i32| code > 0 && info.keys_held.contains(&code);
        let keys = [held(c.forward), held(c.left), held(c.back), held(c.right)];
        let label = label_text(&m.settings, &hud.ctx.session.username);
        let cps = self.cps(now);
        let fonts = hud.ctx.fonts;
        hud.list.push();
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
        let (w, h) = self.render(
            &m.settings,
            hud.list,
            &fonts.vanilla,
            &label,
            keys,
            cps,
            now,
        );
        m.set_dimensions(w, h);
        hud.list.pop();
    }

    fn click(&mut self, m: &mut Module, button: i32, now_ms: i64) {
        self.on_click(&m.settings, button, now_ms);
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
    use crate::cb::setting::Value;

    fn settings() -> Settings {
        module().settings
    }

    /// Frames `ms` apart for `for_ms`, the mouse moving `speed` counts a
    /// second to the right and down.
    fn run(k: &mut Keymod, s: &Settings, start: i64, ms: i64, for_ms: i64, speed: f32) -> i64 {
        let mut t = start;
        while t < start + for_ms {
            t += ms;
            let d = speed * ms as f32 / 1000.0;
            k.update_mouse(s, d, d, false, t);
        }
        t
    }

    #[test]
    fn defaults_are_the_600_clients() {
        let s = settings();
        assert_eq!(s.str(LABEL), LABEL_CLIENT);
        assert_eq!(s.color(TEXT_COLOR) as u32, 0xFF42_86F4);
        assert_eq!(s.color(SIDEBAR_COLOR), BLUE);
        assert_eq!(s.color(DIVIDER_COLOR), BLUE);
        assert_eq!(s.color(CIRCLE_COLOR), BLUE);
        assert_eq!(s.color(WASD_COLOR), BLUE);
        assert_eq!(s.color(WASD_PRESSED_COLOR) as u32, 0xFF41_F4BE);
        assert_eq!(s.color(CPS_COLOR) as u32, 0xFFFF_3642);
        assert_eq!(s.color(BACKGROUND_COLOR), 0x500F_0F0F);
        assert_eq!(s.float(CIRCLE_MULTIPLIER_X), 6.0);
        assert_eq!(s.float(CIRCLE_MULTIPLIER_Y), 2.5);
        assert_eq!(s.float(CIRCLE_SMOOTH_X), 1.2);
        assert_eq!(s.float(CIRCLE_SMOOTH_Y), 0.9);
        assert!(s.bool(TEXT_SHADOW));
        assert!(!s.bool(CPS_SHADOW) && !s.bool(WASD_SHADOW));
        for on in [
            TEXT_PULSE,
            SIDEBAR_PULSE,
            DIVIDER_PULSE,
            CIRCLE_PULSE,
            CPS_PULSE,
        ] {
            assert_eq!(s.get(on).value, Value::Bool(false));
        }
    }

    #[test]
    fn the_label_follows_its_choice() {
        let mut s = settings();
        assert_eq!(label_text(&s, "cinnox21"), "600 Client");
        for (choice, want) in [
            (LABEL_USERNAME, "cinnox21"),
            (LABEL_KEYMOD, "Keymod"),
            (LABEL_NONE, ""),
        ] {
            s.get_mut(LABEL).value = choice.into();
            assert_eq!(label_text(&s, "cinnox21"), want);
        }
        s.get_mut(LABEL).value = LABEL_CUSTOM.into();
        s.get_mut(CUSTOM_LABEL).value = "hi".into();
        assert_eq!(label_text(&s, "cinnox21"), "hi");
    }

    #[test]
    fn the_ring_steps_toward_the_mouse_within_its_range() {
        let s = settings();
        let mut k = Keymod::default();
        k.update_mouse(&s, 0.0, 0.0, false, 0);
        // One 60 fps frame with a count of motion: 6 right and 2.5 down,
        // reached 1.2 and 0.9 a frame.
        let f = FRAME_MS.ceil() as i64;
        k.update_mouse(&s, 1.0, 1.0, false, f);
        let frames = f as f32 / FRAME_MS;
        assert!((k.offset.0 - 1.2 * frames).abs() < 1e-3, "{:?}", k.offset);
        assert!((k.offset.1 - 0.9 * frames).abs() < 1e-3, "{:?}", k.offset);
        for i in 2..20 {
            k.update_mouse(&s, 1.0, 1.0, false, f * i);
        }
        assert!(
            (k.offset.0 - 6.0 * FRAME_MS / f as f32).abs() < 0.01,
            "{:?}",
            k.offset
        );
        // A fling is held to the range.
        for i in 20..40 {
            k.update_mouse(&s, 50.0, -50.0, false, f * i);
        }
        assert_eq!(k.offset, (CIRCLE_RANGE_X, -CIRCLE_RANGE_Y));
        // Still, it comes back; a screen open sends it back too.
        for i in 40..80 {
            k.update_mouse(&s, 0.0, 0.0, false, f * i);
        }
        assert_eq!(k.offset, (0.0, 0.0));
        k.update_mouse(&s, 50.0, 50.0, false, f * 80);
        k.update_mouse(&s, 50.0, 50.0, true, f * 81);
        for i in 82..120 {
            k.update_mouse(&s, 50.0, 50.0, true, f * i);
        }
        assert_eq!(k.offset, (0.0, 0.0));
    }

    #[test]
    fn the_frame_rate_does_not_change_how_far_it_goes() {
        let s = settings();
        let (mut slow, mut fast) = (Keymod::default(), Keymod::default());
        slow.update_mouse(&s, 0.0, 0.0, false, 0);
        fast.update_mouse(&s, 0.0, 0.0, false, 0);
        // 60 counts a second: one a 60 fps frame.
        run(&mut slow, &s, 0, 17, 400, 60.0);
        run(&mut fast, &s, 0, 1, 400, 60.0);
        assert!(slow.offset.0 > 4.0, "{:?}", slow.offset);
        assert!(
            (slow.offset.0 - fast.offset.0).abs() < 0.5,
            "{:?} {:?}",
            slow.offset,
            fast.offset
        );
        assert!(
            (slow.offset.1 - fast.offset.1).abs() < 0.5,
            "{:?} {:?}",
            slow.offset,
            fast.offset
        );
    }

    #[test]
    fn a_left_click_counts_and_pulses() {
        let s = settings();
        let mut k = Keymod::default();
        k.update_mouse(&s, 0.0, 0.0, false, 0);
        k.on_click(&s, 1, 10);
        assert_eq!(k.pulse, [0.0; 5]);
        k.on_click(&s, 0, 10);
        k.on_click(&s, 0, 600);
        assert_eq!(k.pulse, [255.0; 5]);
        assert_eq!(k.cps(1000), 2);
        assert_eq!(k.cps(1200), 1);
        // 20 alpha a 60 fps frame.
        k.update_mouse(&s, 0.0, 0.0, false, 100);
        let want = 255.0 - PULSE_DECAY * 100.0 / FRAME_MS;
        assert!((k.pulse[PART_CPS] - want).abs() < 1e-3);
        k.update_mouse(&s, 0.0, 0.0, false, 300);
        assert_eq!(k.pulse, [0.0; 5]);
        // Only drawn for the parts whose pulse is on.
        k.on_click(&s, 0, 300);
        assert_eq!(k.pulse_color(&s, PART_CPS, CPS_PULSE), None);
        let mut on = settings();
        on.get_mut(CPS_PULSE).value = true.into();
        assert_eq!(k.pulse_color(&on, PART_CPS, CPS_PULSE), Some(0xFFFF_FFFF));
    }

    /// A stand-in font: every glyph as wide as its cell.
    fn font() -> VanillaFont {
        let ascii = vec![255u8; 128 * 128 * 4];
        VanillaFont::new(&ascii, 128, 128, &[], false)
    }

    #[test]
    fn the_panel_is_sized_as_keymod_hud() {
        let font = font();
        let s = settings();
        let k = Keymod::default();
        let mut l = DrawList::new(400, 400, 400.0, 400.0);
        // The bar is at least 60 wide; the tail adds 58 and the offset 1.
        let (w, h) = k.render(&s, &mut l, &font, "", [false; 4], 0, 0);
        assert_eq!((w, h), (MIN_BAR_WIDTH + TAIL_WIDTH + OFFSET_X, HEIGHT));
        assert!(!l.is_empty());
        let long = "a long label for the bar";
        let mut l = DrawList::new(400, 400, 400.0, 400.0);
        let (w, _) = k.render(&s, &mut l, &font, long, [true; 4], 3, 0);
        assert_eq!(w, font.string_width(long) as f32 + TAIL_WIDTH + OFFSET_X);
    }

    #[test]
    fn rainbow_is_opaque_and_moves() {
        let mut s = settings();
        s.get_mut(CPS_RAINBOW).value = true.into();
        let a = color(&s, CPS_COLOR, CPS_RAINBOW, 0);
        let b = color(&s, CPS_COLOR, CPS_RAINBOW, 2000);
        assert_ne!(a, b);
        assert_eq!(a >> 24, 0xFF);
        s.get_mut(CPS_RAINBOW).value = false.into();
        assert_eq!(color(&s, CPS_COLOR, CPS_RAINBOW, 0), 0xFFFF_3642);
    }

    #[test]
    fn enabling_keeps_its_colours() {
        let dir = std::env::temp_dir().join("cb-keymod-colors");
        let mut cb = crate::cb::Cb::new(&dir);
        cb.modules = vec![module()];
        let before = cb.modules[0].settings.color(CPS_COLOR);
        crate::gui::hud_editor::preview::toggle_for_tests(&mut cb, 0);
        assert!(cb.modules[0].enabled);
        assert_eq!(cb.modules[0].settings.color(CPS_COLOR), before);
    }
}
