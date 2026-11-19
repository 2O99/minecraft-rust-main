//! Painting the launcher's window, in logical pixels (the window is
//! [`W`] × [`H`] at 100 %; everything is scaled by the display's factor).
//!
//! Each frame paints everything from the state and records where the
//! things that can be clicked are ([`Hit`]); the last one recorded under
//! the pointer is the one it is over.

use crate::strings::Words;
use crate::ui::canvas::{Canvas, Color, Img, Paint, Rect};
use crate::ui::text::{Face, Fonts};
use crate::{Busy, Modal, Phase, SignIn, State, Task, Tone, cpu_profile_name};
use image::RgbaImage;
use mc_launcher::install::CpuProfile;
use mc_launcher::install::Stage;
use std::collections::HashMap;

pub const W: f32 = 960.0;
pub const H: f32 = 600.0;
const TITLE_H: f32 = 44.0;
const BOTTOM_H: f32 = 56.0;

pub const ACCENT: Color = Color::rgb(0xE3242B);
const ACCENT_HI: Color = Color::rgb(0xF0343B);
const ACCENT_LO: Color = Color::rgb(0xC21C22);
const BG: Color = Color::rgb(0x0B0B0F);
const PANEL: Color = Color::rgb(0x141419);
const TEXT: Color = Color::WHITE;
const TEXT2: Color = Color::rgba(0xFFFFFF, 158);
const TEXT3: Color = Color::rgba(0xFFFFFF, 102);
const LINE: Color = Color::rgba(0xFFFFFF, 20);
const GOOD: Color = Color::rgb(0x3BD16F);
const WARN: Color = Color::rgb(0xF5A524);

/// What can be pointed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hit {
    /// The title bar, which moves the window.
    Drag,
    Minimize,
    Close,
    Play,
    SignIn,
    SignOut,
    Settings,
    Folder,
    /// Around a dialog, and the dialog itself (they only stop clicks).
    Backdrop,
    Panel,
    ModalClose,
    CloseOnLaunch,
    /// A "CPU Optimization" choice, by its place in `CpuProfile::ALL`.
    Cpu(u8),
    OpenFolder,
    Repair,
    CopyCode,
    Cancel,
    Retry,
}

impl Hit {
    /// It does something when clicked (the pointing hand).
    pub fn clickable(self) -> bool {
        !matches!(self, Hit::Drag | Hit::Backdrop | Hit::Panel)
    }
}

/// The topmost thing at (`x`, `y`).
pub fn hit_at(hits: &[(Hit, Rect)], x: f32, y: f32) -> Option<Hit> {
    hits.iter()
        .rev()
        .find(|(_, r)| r.contains(x, y))
        .map(|(h, _)| *h)
}

/// What moves on its own: hovering, the dialog appearing, the switch and
/// the progress bar.
#[derive(Debug, Default)]
pub struct Anim {
    hover: HashMap<Hit, f32>,
    pub hovered: Option<Hit>,
    pub pressed: Option<Hit>,
    pub modal: f32,
    pub toggle: f32,
    pub bar: f32,
    /// Seconds since the launcher started, for the spinners.
    pub time: f32,
}

fn approach(v: &mut f32, target: f32, k: f32) -> bool {
    *v += (target - *v) * k;
    if (target - *v).abs() < 0.004 {
        *v = target;
        false
    } else {
        true
    }
}

impl Anim {
    pub fn hover(&self, h: Hit) -> f32 {
        self.hover.get(&h).copied().unwrap_or(0.0)
    }

    /// Held down with the pointer still on it.
    pub fn down(&self, h: Hit) -> bool {
        self.pressed == Some(h) && self.hovered == Some(h)
    }

    /// Settle everything as it would end up (for snapshots).
    pub fn settle(&mut self, st: &State) {
        for _ in 0..400 {
            if !self.step(0.05, st) {
                break;
            }
        }
    }

    /// Move on by `dt` seconds; whether anything is still moving.
    pub fn step(&mut self, dt: f32, st: &State) -> bool {
        let mut moving = false;
        let fast = 1.0 - (-dt * 16.0).exp();
        if let Some(h) = self.hovered {
            self.hover.entry(h).or_insert(0.0);
        }
        let hovered = self.hovered;
        for (hit, v) in self.hover.iter_mut() {
            let target = if Some(*hit) == hovered { 1.0 } else { 0.0 };
            moving |= approach(v, target, fast);
        }
        self.hover.retain(|_, v| *v > 0.0);
        if matches!(st.modal, Modal::None) {
            self.modal = 0.0;
        } else {
            moving |= approach(&mut self.modal, 1.0, 1.0 - (-dt * 11.0).exp());
        }
        let on = if st.close_on_launch { 1.0 } else { 0.0 };
        moving |= approach(&mut self.toggle, on, fast);
        match bar_target(st) {
            Some(t) if t < self.bar => self.bar = t,
            Some(t) => moving |= approach(&mut self.bar, t, 1.0 - (-dt * 7.0).exp()),
            None => self.bar = 0.0,
        }
        let waiting = match &st.modal {
            Modal::SignIn(s) => s.error.is_none(),
            _ => false,
        };
        moving || waiting || matches!(st.phase, Phase::Busy(_))
    }
}

/// How far the current stage is, when it counts.
pub fn fraction(b: &Busy) -> Option<f32> {
    match (b.task, b.progress) {
        (Task::Install(Stage::Resources | Stage::Objects), Some((done, total))) => {
            Some(if total == 0 {
                1.0
            } else {
                (done as f64 / total as f64) as f32
            })
        }
        _ => None,
    }
}

fn bar_target(st: &State) -> Option<f32> {
    match &st.phase {
        Phase::Busy(b) => fraction(b),
        _ => None,
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Megabytes with one decimal, in the user's way of writing them.
pub fn mb(w: &Words, bytes: u64) -> String {
    let s = format!("{:.1}", bytes as f64 / 1e6);
    if w.comma { s.replace('.', ",") } else { s }
}

/// The pictures, as the resources have them.
pub struct Art {
    /// The window's background picture.
    pub background: RgbaImage,
    pub logo: RgbaImage,
    pub cog: RgbaImage,
    pub folder: RgbaImage,
    /// Steve's face, for an account whose skin is not here (yet).
    pub steve: RgbaImage,
}

/// The pictures at the window's scale, and its background.
pub struct Images {
    pub background: Vec<u32>,
    pub logo: Img,
    pub mark: Img,
    pub cog: Img,
    pub folder: Img,
    pub face: Img,
}

impl Images {
    pub fn new(art: &Art, face: Option<&RgbaImage>, w: usize, h: usize, s: f32) -> Images {
        let px = |v: f32| (v * s).round().max(1.0) as u32;
        let face = face.unwrap_or(&art.steve);
        // Whole blocks of the 8 × 8 face.
        let face_px = ((5.0 * s).round().max(1.0) as u32) * 8;
        Images {
            background: background(&art.background, w, h, s),
            logo: Img::scaled(&art.logo, px(76.0), px(76.0)),
            mark: Img::scaled(&art.logo, px(20.0), px(20.0)),
            cog: Img::scaled(&art.cog, px(16.0), px(16.0)),
            folder: Img::scaled(&art.folder, px(16.0), px(16.0)),
            face: Img::blocky(face, face_px, face_px),
        }
    }

    pub fn set_face(&mut self, art: &Art, face: Option<&RgbaImage>, s: f32) {
        let face_px = ((5.0 * s).round().max(1.0) as u32) * 8;
        self.face = Img::blocky(face.unwrap_or(&art.steve), face_px, face_px);
    }
}

/// A small hash of a pixel's place, for dithering the dark gradients.
fn noise(x: usize, y: usize) -> f32 {
    let mut n = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xFFFF) as f32 / 65535.0 - 0.5
}

/// The point of the background picture (fractions of its width and height)
/// that matters most, the face in it: it is kept clear of the text.
const FOCUS: (f32, f32) = (0.43, 0.37);
/// Where across the window [`FOCUS`] goes.
const FOCUS_AT: f32 = 0.68;

/// Where the background picture goes: its size, scaled to fill the
/// window's height (and to reach its right edge), and its left edge, which
/// puts [`FOCUS`] at [`FOCUS_AT`] of the width.
fn place(pic_w: u32, pic_h: u32, w: usize, h: usize) -> (u32, u32, i64) {
    let (pw, ph) = (pic_w.max(1) as f32, pic_h.max(1) as f32);
    let (fw, fh) = (w as f32, h as f32);
    let right = fw * (1.0 - FOCUS_AT) / (pw * (1.0 - FOCUS.0));
    let scale = (fh / ph).max(right);
    let (sw, sh) = (
        (pw * scale).round().max(1.0) as u32,
        (ph * scale).round().max(1.0) as u32,
    );
    let x0 = (fw * FOCUS_AT - sw as f32 * FOCUS.0).round() as i64;
    (sw, sh, x0)
}

/// The window's background: the picture on the right, its face clear of
/// the text, fading into the dark on the left where the text is, with a
/// faint red glow behind the logo.
fn background(pic: &RgbaImage, w: usize, h: usize, s: f32) -> Vec<u32> {
    let (fw, fh) = (w as f32, h as f32);
    let (sw, sh, x0) = place(pic.width(), pic.height(), w, h);
    let img = image::imageops::resize(pic, sw, sh, image::imageops::FilterType::CatmullRom);
    // Taller than the window only when widened to reach its right edge:
    // keep the focus's height in view.
    let y0 = -(((sh as f32 - fh) * FOCUS.1).max(0.0) as i64);
    let base = [f32::from(BG.r), f32::from(BG.g), f32::from(BG.b)];
    let red = [
        f32::from(ACCENT.r),
        f32::from(ACCENT.g),
        f32::from(ACCENT.b),
    ];
    let (gx, gy, gr) = (130.0 * s, 230.0 * s, 470.0 * s);
    let mut out = vec![0u32; w * h];
    for y in 0..h {
        let fy = y as f32 / fh;
        let vertical = 0.9 * smooth(0.58, 1.0, fy) + 0.5 * (1.0 - smooth(0.0, 0.14, fy));
        for x in 0..w {
            let fx = x as f32 / fw;
            let mut c = base;
            let (ix, iy) = (x as i64 - x0, y as i64 - y0);
            if ix >= 0 && iy >= 0 && ix < i64::from(sw) && iy < i64::from(sh) {
                let p = img.get_pixel(ix as u32, iy as u32);
                c = [
                    f32::from(p[0]) * 0.92,
                    f32::from(p[1]) * 0.92,
                    f32::from(p[2]) * 0.92,
                ];
            }
            // Dark under the text, the picture nearly as it is from a
            // little left of its focus.
            let side_shade = 0.1 + 0.9 * (1.0 - smooth(0.22, FOCUS_AT - 0.1, fx));
            let shade = 1.0 - (1.0 - side_shade) * (1.0 - vertical.min(1.0));
            let (dx, dy) = (x as f32 - gx, y as f32 - gy);
            let d = (dx * dx + dy * dy).sqrt() / gr;
            let glow = if d < 1.0 {
                (1.0 - d).powi(2) * 0.13
            } else {
                0.0
            };
            let n = noise(x, y);
            let mut v = [0u32; 3];
            for i in 0..3 {
                let shaded = c[i] + (base[i] - c[i]) * shade;
                let lit = shaded + (red[i] - shaded) * glow;
                v[i] = (lit + n + 0.5).clamp(0.0, 255.0) as u32;
            }
            out[y * w + x] = v[0] << 16 | v[1] << 8 | v[2];
        }
    }
    out
}

/// Draws in logical pixels.
pub struct Painter<'a> {
    pub c: &'a mut Canvas,
    pub fonts: &'a mut Fonts,
    pub s: f32,
    pub hits: &'a mut Vec<(Hit, Rect)>,
    /// Everything drawn fades by this (a dialog appearing).
    pub fade: f32,
}

impl Painter<'_> {
    fn px(&self, r: Rect) -> Rect {
        let s = self.s;
        Rect::new(r.x * s, r.y * s, r.w * s, r.h * s)
    }

    fn k(&self, c: Color) -> Color {
        if self.fade >= 1.0 {
            c
        } else {
            c.alpha(self.fade)
        }
    }

    pub fn hit(&mut self, h: Hit, r: Rect) {
        self.hits.push((h, r));
    }

    fn fill(&mut self, r: Rect, radius: f32, c: Color) {
        let (r, c) = (self.px(r), self.k(c));
        self.c.fill(r, radius * self.s, c);
    }

    fn rounded(&mut self, r: Rect, radius: f32, paint: Paint) {
        let paint = match paint {
            Paint::Solid(c) => Paint::Solid(self.k(c)),
            Paint::Vertical(a, b) => Paint::Vertical(self.k(a), self.k(b)),
        };
        let r = self.px(r);
        self.c.rounded(r, radius * self.s, paint);
    }

    fn stroke(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        let (r, c) = (self.px(r), self.k(c));
        self.c.stroke(r, radius * self.s, width * self.s, c);
    }

    fn shadow(&mut self, r: Rect, radius: f32, blur: f32, c: Color) {
        let (r, c) = (self.px(r), self.k(c));
        self.c.shadow(r, radius * self.s, blur * self.s, c);
    }

    fn line(&mut self, ax: f32, ay: f32, bx: f32, by: f32, width: f32, c: Color) {
        let (s, c) = (self.s, self.k(c));
        self.c.line(ax * s, ay * s, bx * s, by * s, width * s, c);
    }

    fn spinner(&mut self, cx: f32, cy: f32, radius: f32, time: f32, c: Color) {
        let (s, c) = (self.s, self.k(c));
        let track = c.alpha(0.18);
        self.c.arc(
            cx * s,
            cy * s,
            radius * s,
            2.4 * s,
            0.0,
            std::f32::consts::TAU,
            track,
        );
        let sweep = 1.6 + 1.0 * (time * 2.2).sin();
        self.c
            .arc(cx * s, cy * s, radius * s, 2.4 * s, time * 5.0, sweep, c);
    }

    fn image(&mut self, img: &Img, x: f32, y: f32, radius: f32) {
        let fade = self.fade.min(1.0);
        self.c
            .image(img, x * self.s, y * self.s, radius * self.s, fade);
    }

    fn tinted(&mut self, img: &Img, x: f32, y: f32, c: Color) {
        let c = self.k(c);
        self.c.tinted(img, x * self.s, y * self.s, c);
    }

    /// Text from `x` on the line `baseline`; where it ends.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        face: Face,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        c: Color,
        spacing: f32,
    ) -> f32 {
        let (s, c) = (self.s, self.k(c));
        self.fonts.draw(
            self.c,
            face,
            size * s,
            x * s,
            baseline * s,
            text,
            c,
            spacing * s,
        ) / s
    }

    #[allow(clippy::too_many_arguments)]
    fn centered(
        &mut self,
        face: Face,
        size: f32,
        cx: f32,
        cy: f32,
        text: &str,
        c: Color,
        spacing: f32,
    ) {
        let (s, c) = (self.s, self.k(c));
        self.fonts
            .centered(self.c, face, size * s, cx * s, cy * s, text, c, spacing * s);
    }

    fn width(&mut self, face: Face, size: f32, text: &str, spacing: f32) -> f32 {
        self.fonts
            .width(face, size * self.s, text, spacing * self.s)
            / self.s
    }

    fn fit(&mut self, face: Face, size: f32, text: &str, max: f32) -> String {
        self.fonts.fit(face, size * self.s, text, max * self.s)
    }

    /// `text` broken into lines no wider than `max`.
    fn wrap(&mut self, face: Face, size: f32, text: &str, max: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if line.is_empty() || self.width(face, size, &candidate, 0.0) <= max {
                line = candidate;
            } else {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
}

/// Paint the whole window.
pub fn draw(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    if p.c.px.len() == img.background.len() {
        p.c.px.copy_from_slice(&img.background);
    }
    hero(p, st, an, img);
    account(p, st, an, img);
    bottom_bar(p, st, an, img);
    match &st.modal {
        Modal::Settings => settings(p, st, an),
        Modal::SignIn(s) => sign_in(p, st, s, an),
        Modal::None => {}
    }
    p.fade = 1.0;
    // Last, so the window can always be moved, minimised and closed.
    title_bar(p, an, img);
    p.stroke(
        Rect::new(0.0, 0.0, W, H),
        0.0,
        1.0,
        Color::rgba(0xFFFFFF, 26),
    );
}

fn title_bar(p: &mut Painter, an: &Anim, img: &Images) {
    p.hit(Hit::Drag, Rect::new(0.0, 0.0, W, TITLE_H));
    p.image(&img.mark, 18.0, 12.0, 0.0);
    p.text(
        Face::Bold,
        12.0,
        47.0,
        27.0,
        "CHEATBREAKER",
        TEXT.alpha(0.9),
        2.4,
    );
    let min = Rect::new(W - 92.0, 0.0, 46.0, 38.0);
    let close = Rect::new(W - 46.0, 0.0, 46.0, 38.0);
    p.hit(Hit::Minimize, min);
    p.hit(Hit::Close, close);
    let (hm, hc) = (an.hover(Hit::Minimize), an.hover(Hit::Close));
    if hm > 0.0 {
        p.fill(min, 0.0, Color::WHITE.alpha(0.08 * hm));
    }
    if hc > 0.0 {
        p.fill(close, 0.0, ACCENT.alpha(hc));
    }
    let (mx, my) = (min.cx(), min.cy());
    p.line(mx - 5.0, my, mx + 5.0, my, 1.2, TEXT.alpha(0.7 + 0.3 * hm));
    let (cx, cy) = (close.cx(), close.cy());
    let c = TEXT.alpha(0.7 + 0.3 * hc);
    p.line(cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0, 1.2, c);
    p.line(cx - 5.0, cy + 5.0, cx + 5.0, cy - 5.0, 1.2, c);
}

fn hero(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    let w = st.words;
    let x = 64.0;
    let logo = Rect::new(x, 104.0, 76.0, 76.0);
    p.shadow(logo.grow(-10.0), 38.0, 44.0, ACCENT.alpha(0.45));
    p.image(&img.logo, logo.x, logo.y, 0.0);
    p.text(Face::Bold, 13.0, x + 2.0, 220.0, w.tagline, ACCENT_HI, 3.4);
    p.text(Face::Title, 58.0, x - 3.0, 280.0, "CheatBreaker", TEXT, 0.0);
    p.text(Face::Light, 16.5, x, 314.0, w.subtitle, TEXT2, 0.0);
    play_button(p, st, an, Rect::new(x, 346.0, 300.0, 58.0));
    status_line(p, st, an, x, 438.0, 470.0);
}

fn button_label(st: &State, b: &Busy) -> String {
    let w = st.words;
    let base = match b.task {
        Task::Install(Stage::Checking) | Task::Account if !b.repair => w.preparing,
        Task::Starting => w.opening,
        _ if b.repair => w.repairing,
        _ => w.installing,
    };
    match fraction(b) {
        Some(t) => format!("{base}  {}%", (t * 100.0).floor() as u32),
        None => base.to_string(),
    }
}

fn play_button(p: &mut Painter, st: &State, an: &Anim, r: Rect) {
    let w = st.words;
    let radius = 12.0;
    match &st.phase {
        Phase::Idle => {
            p.hit(Hit::Play, r);
            let h = an.hover(Hit::Play);
            let down = an.down(Hit::Play);
            let r = if down { r.grow(-1.5) } else { r };
            p.shadow(
                r.offset(0.0, 8.0),
                radius,
                28.0,
                ACCENT.alpha(0.32 + 0.22 * h),
            );
            let paint = if down {
                Paint::Vertical(ACCENT_LO, ACCENT_LO.mix(BG, 0.15))
            } else {
                Paint::Vertical(
                    ACCENT_HI.mix(Color::WHITE, 0.08 * h),
                    ACCENT.mix(ACCENT_LO, 0.6 - 0.4 * h),
                )
            };
            p.rounded(r, radius, paint);
            p.stroke(r, radius, 1.0, Color::WHITE.alpha(0.10 + 0.08 * h));
            let label = if st.error.is_some() { w.retry } else { w.play };
            p.centered(Face::Bold, 19.0, r.cx(), r.cy(), label, TEXT, 3.0);
        }
        Phase::Busy(b) => {
            p.fill(r, radius, Color::rgb(0x17171D));
            match fraction(b) {
                Some(_) => {
                    if an.bar > 0.0 {
                        let fill = Rect::new(r.x, r.y, r.w * an.bar, r.h);
                        p.shadow(fill.offset(0.0, 6.0), radius, 22.0, ACCENT.alpha(0.25));
                        p.rounded(fill, radius, Paint::Vertical(ACCENT_HI, ACCENT_LO));
                    }
                }
                None => {
                    // Going, without a measure: a band sweeping across.
                    let t = (an.time / 1.5).fract();
                    let t = t * t * (3.0 - 2.0 * t);
                    let bw = r.w * 0.38;
                    let bx = r.x - bw + (r.w + bw) * t;
                    let (x0, x1) = (bx.max(r.x), (bx + bw).min(r.right()));
                    if x1 - x0 > 1.0 {
                        let band = Rect::new(x0, r.y, x1 - x0, r.h);
                        p.rounded(
                            band,
                            radius.min(band.w / 2.0),
                            Paint::Vertical(ACCENT_HI, ACCENT_LO),
                        );
                    }
                }
            }
            p.stroke(r, radius, 1.0, LINE);
            let label = button_label(st, b);
            p.centered(Face::Bold, 16.0, r.cx(), r.cy(), &label, TEXT, 2.6);
        }
        Phase::Running => {
            p.fill(r, radius, Color::WHITE.alpha(0.06));
            p.stroke(r, radius, 1.0, LINE);
            let tw = p.width(Face::Bold, 16.0, w.running, 2.6);
            let (dot, gap) = (8.0, 12.0);
            let x0 = r.cx() - (tw + dot + gap) / 2.0;
            p.fill(Rect::new(x0, r.cy() - dot / 2.0, dot, dot), dot / 2.0, GOOD);
            let cap = p.fonts.cap_height(Face::Bold, 16.0 * p.s) / p.s;
            p.text(
                Face::Bold,
                16.0,
                x0 + dot + gap,
                r.cy() + cap / 2.0,
                w.running,
                TEXT2,
                2.6,
            );
        }
    }
}

fn status_line(p: &mut Painter, st: &State, an: &Anim, x: f32, y: f32, max: f32) {
    let (tone, text) = crate::status(st);
    let color = match tone {
        Tone::Good => GOOD,
        Tone::Warn => WARN,
        Tone::Bad => ACCENT_HI,
        Tone::Busy => ACCENT_HI,
        Tone::Plain => Color::rgba(0xFFFFFF, 140),
    };
    let pulse = if tone == Tone::Busy {
        0.45 + 0.55 * (an.time * 3.2).sin().abs()
    } else {
        1.0
    };
    p.fill(
        Rect::new(x + 1.0, y - 9.0, 8.0, 8.0),
        4.0,
        color.alpha(pulse),
    );
    let ink = if tone == Tone::Bad {
        TEXT.alpha(0.86)
    } else {
        TEXT2
    };
    for (i, line) in p
        .wrap(Face::Regular, 14.0, &text, max - 20.0)
        .iter()
        .take(3)
        .enumerate()
    {
        p.text(
            Face::Regular,
            14.0,
            x + 20.0,
            y + i as f32 * 20.0,
            line,
            ink,
            0.0,
        );
    }
}

fn ms_logo(p: &mut Painter, x: f32, y: f32, size: f32) {
    let gap = (size * 0.08).max(1.0);
    let q = (size - gap) / 2.0;
    let squares = [
        (0.0, 0.0, 0xF25022),
        (q + gap, 0.0, 0x7FBA00),
        (0.0, q + gap, 0x00A4EF),
        (q + gap, q + gap, 0xFFB900),
    ];
    for (dx, dy, c) in squares {
        p.fill(Rect::new(x + dx, y + dy, q, q), 0.0, Color::rgb(c));
    }
}

fn account(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    let w = st.words;
    let busy = matches!(st.phase, Phase::Busy(_));
    match &st.account {
        Some(a) => {
            let card = Rect::new(W - 24.0 - 268.0, 64.0, 268.0, 64.0);
            p.fill(card, 14.0, Color::rgba(0x0B0B0F, 170));
            p.stroke(card, 14.0, 1.0, LINE);
            let face = img.face.w as f32 / p.s;
            let fy = card.cy() - face / 2.0;
            p.fill(
                Rect::new(card.x + 12.0, fy, face, face).grow(1.0),
                7.0,
                Color::WHITE.alpha(0.12),
            );
            p.image(&img.face, card.x + 12.0, fy, 6.0);
            let tx = card.x + 12.0 + face + 12.0;
            let name = p.fit(Face::Bold, 15.0, &a.name, 116.0);
            p.text(Face::Bold, 15.0, tx, card.y + 29.0, &name, TEXT, 0.0);
            p.text(
                Face::Regular,
                12.0,
                tx,
                card.y + 47.0,
                w.microsoft_account,
                TEXT3,
                0.0,
            );
            if !busy {
                let tw = p.width(Face::Medium, 12.5, w.sign_out, 0.0);
                let b = Rect::new(
                    card.right() - 14.0 - tw - 24.0,
                    card.cy() - 15.0,
                    tw + 24.0,
                    30.0,
                );
                p.hit(Hit::SignOut, b);
                let h = an.hover(Hit::SignOut);
                p.fill(b, 9.0, Color::WHITE.alpha(0.06 + 0.08 * h));
                p.centered(
                    Face::Medium,
                    12.5,
                    b.cx(),
                    b.cy(),
                    w.sign_out,
                    TEXT.alpha(0.72 + 0.28 * h),
                    0.0,
                );
            }
        }
        None => {
            let tw = p.width(Face::Medium, 14.0, w.sign_in, 0.0);
            let bw = 18.0 + 18.0 + 12.0 + tw + 20.0;
            let b = Rect::new(W - 24.0 - bw, 72.0, bw, 46.0);
            if !busy {
                p.hit(Hit::SignIn, b);
            }
            let h = an.hover(Hit::SignIn);
            let b = if an.down(Hit::SignIn) {
                b.grow(-1.0)
            } else {
                b
            };
            p.shadow(b.offset(0.0, 6.0), 10.0, 22.0, Color::rgba(0x000000, 120));
            p.fill(b, 10.0, Color::WHITE.mix(Color::rgb(0xE6E6EC), h));
            ms_logo(p, b.x + 18.0, b.cy() - 9.0, 18.0);
            let cap = p.fonts.cap_height(Face::Medium, 14.0 * p.s) / p.s;
            p.text(
                Face::Medium,
                14.0,
                b.x + 48.0,
                b.cy() + cap / 2.0,
                w.sign_in,
                Color::rgb(0x1B1B1F),
                0.0,
            );
        }
    }
}

fn bottom_bar(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    let w = st.words;
    let bar = Rect::new(0.0, H - BOTTOM_H, W, BOTTOM_H);
    p.fill(bar, 0.0, Color::rgba(0x000000, 80));
    p.fill(Rect::new(0.0, bar.y, W, 1.0), 0.0, LINE);
    let version = w.version_line.replace("{}", env!("CARGO_PKG_VERSION"));
    p.text(
        Face::Regular,
        12.0,
        24.0,
        bar.cy() + 4.0,
        &version,
        TEXT3,
        0.0,
    );
    let mut right = W - 16.0;
    for (hit, icon, label) in [
        (Hit::Folder, &img.folder, w.folder),
        (Hit::Settings, &img.cog, w.settings),
    ] {
        let tw = p.width(Face::Medium, 13.0, label, 0.0);
        let b = Rect::new(
            right - (14.0 + 16.0 + 9.0 + tw + 16.0),
            bar.cy() - 17.0,
            14.0 + 16.0 + 9.0 + tw + 16.0,
            34.0,
        );
        right = b.x - 6.0;
        p.hit(hit, b);
        let h = an.hover(hit);
        if h > 0.0 {
            p.fill(b, 9.0, Color::WHITE.alpha(0.08 * h));
        }
        let ink = TEXT.alpha(0.6 + 0.4 * h);
        p.tinted(icon, b.x + 14.0, b.cy() - 8.0, ink);
        let cap = p.fonts.cap_height(Face::Medium, 13.0 * p.s) / p.s;
        p.text(
            Face::Medium,
            13.0,
            b.x + 14.0 + 16.0 + 9.0,
            b.cy() + cap / 2.0,
            label,
            ink,
            0.0,
        );
    }
}

/// A dialog's backdrop and panel, rising into place as it appears.
fn modal_frame(p: &mut Painter, an: &Anim, w: f32, h: f32) -> Rect {
    let t = ease_out(an.modal);
    p.c.wash(Color::rgba(0x050508, (165.0 * t) as u8));
    p.hit(Hit::Backdrop, Rect::new(0.0, 0.0, W, H));
    let panel = Rect::new((W - w) / 2.0, (H - h) / 2.0 + 16.0 * (1.0 - t), w, h);
    p.hit(Hit::Panel, panel);
    p.fade = t;
    p.shadow(
        panel.offset(0.0, 20.0),
        18.0,
        50.0,
        Color::rgba(0x000000, 170),
    );
    p.fill(panel, 16.0, PANEL);
    p.stroke(panel, 16.0, 1.0, LINE);
    panel
}

fn close_button(p: &mut Painter, an: &Anim, hit: Hit, r: Rect) {
    p.hit(hit, r);
    let h = an.hover(hit);
    if h > 0.0 {
        p.fill(r, 8.0, Color::WHITE.alpha(0.08 * h));
    }
    let c = TEXT.alpha(0.55 + 0.45 * h);
    let (cx, cy) = (r.cx(), r.cy());
    p.line(cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0, 1.4, c);
    p.line(cx - 5.0, cy + 5.0, cx + 5.0, cy - 5.0, 1.4, c);
}

fn primary(p: &mut Painter, an: &Anim, hit: Hit, r: Rect, label: &str) {
    p.hit(hit, r);
    let h = an.hover(hit);
    let r = if an.down(hit) { r.grow(-1.0) } else { r };
    p.shadow(
        r.offset(0.0, 5.0),
        10.0,
        18.0,
        ACCENT.alpha(0.22 + 0.18 * h),
    );
    p.rounded(
        r,
        10.0,
        Paint::Vertical(
            ACCENT_HI.mix(Color::WHITE, 0.08 * h),
            ACCENT.mix(ACCENT_LO, 0.5),
        ),
    );
    p.centered(Face::Bold, 14.0, r.cx(), r.cy(), label, TEXT, 0.4);
}

fn ghost(p: &mut Painter, an: &Anim, hit: Hit, r: Rect, label: &str, enabled: bool) {
    if enabled {
        p.hit(hit, r);
    }
    let h = if enabled { an.hover(hit) } else { 0.0 };
    p.fill(r, 10.0, Color::WHITE.alpha(0.06 + 0.06 * h));
    p.stroke(r, 10.0, 1.0, LINE);
    let ink = if enabled {
        TEXT.alpha(0.85 + 0.15 * h)
    } else {
        TEXT.alpha(0.3)
    };
    p.centered(Face::Medium, 13.5, r.cx(), r.cy(), label, ink, 0.0);
}

fn toggle(p: &mut Painter, an: &Anim, r: Rect) {
    p.hit(Hit::CloseOnLaunch, r.grow(6.0));
    let t = an.toggle;
    let h = an.hover(Hit::CloseOnLaunch);
    p.fill(
        r,
        r.h / 2.0,
        Color::WHITE.alpha(0.16 + 0.06 * h).mix(ACCENT, t),
    );
    let knob = r.h - 6.0;
    let kx = r.x + 3.0 + (r.w - knob - 6.0) * t;
    p.shadow(
        Rect::new(kx, r.y + 4.0, knob, knob),
        knob / 2.0,
        6.0,
        Color::rgba(0x000000, 90),
    );
    p.fill(
        Rect::new(kx, r.y + 3.0, knob, knob),
        knob / 2.0,
        Color::WHITE,
    );
}

/// A setting: its name and what it does, wrapped to `max`.
fn setting(p: &mut Painter, x: f32, y: f32, max: f32, name: &str, hint: &str) {
    p.text(Face::Medium, 14.5, x, y + 18.0, name, TEXT, 0.0);
    for (i, line) in p.wrap(Face::Regular, 12.5, hint, max).iter().enumerate() {
        p.text(
            Face::Regular,
            12.5,
            x,
            y + 38.0 + i as f32 * 17.0,
            line,
            TEXT3,
            0.0,
        );
    }
}

/// "CPU Optimization": the processor found and the four profiles, one
/// picked, from (`x`, `y`) across `width`; its height.
fn cpu_section(p: &mut Painter, st: &State, an: &Anim, x: f32, y: f32, width: f32) -> f32 {
    let w = st.words;
    let hint_w = width - 46.0;
    let auto_hint = w
        .cpu_auto_hint
        .replace("{}", cpu_profile_name(w, st.cpu.auto));
    let options: Vec<(CpuProfile, &str, Vec<String>)> = CpuProfile::ALL
        .into_iter()
        .map(|c| {
            let hint = match c {
                CpuProfile::Auto => auto_hint.as_str(),
                CpuProfile::AmdX3d => w.cpu_x3d_hint,
                CpuProfile::IntelHybrid => w.cpu_intel_hint,
                CpuProfile::Default => w.cpu_default_hint,
            };
            let lines = p.wrap(Face::Regular, 12.0, hint, hint_w);
            (c, cpu_profile_name(w, c), lines)
        })
        .collect();
    p.text(Face::Medium, 14.5, x, y + 18.0, w.cpu_title, TEXT, 0.0);
    let detected = w.cpu_detected.replace("{}", &st.cpu.name);
    let detected = p.fit(Face::Regular, 12.5, &detected, width);
    p.text(Face::Regular, 12.5, x, y + 38.0, &detected, TEXT3, 0.0);
    let mut oy = y + 52.0;
    for (i, (c, name, lines)) in options.iter().enumerate() {
        let hit = Hit::Cpu(i as u8);
        let r = Rect::new(x, oy, width, 34.0 + lines.len() as f32 * 16.0);
        p.hit(hit, r);
        let h = an.hover(hit);
        let on = st.cpu_profile == *c;
        if on {
            p.fill(r, 10.0, ACCENT.alpha(0.13));
            p.stroke(r, 10.0, 1.0, ACCENT.alpha(0.55));
        } else {
            p.fill(r, 10.0, Color::WHITE.alpha(0.03 + 0.05 * h));
            p.stroke(r, 10.0, 1.0, LINE);
        }
        let dot = Rect::new(x + 14.0, oy + 12.0, 14.0, 14.0);
        if on {
            p.fill(dot, 7.0, ACCENT);
            p.fill(dot.grow(-4.0), 3.0, Color::WHITE);
        } else {
            p.stroke(dot, 7.0, 1.5, TEXT.alpha(0.35 + 0.3 * h));
        }
        p.text(Face::Medium, 13.5, x + 38.0, oy + 24.0, name, TEXT, 0.0);
        for (j, line) in lines.iter().enumerate() {
            p.text(
                Face::Regular,
                12.0,
                x + 38.0,
                oy + 42.0 + j as f32 * 16.0,
                line,
                TEXT3,
                0.0,
            );
        }
        oy += r.h + 8.0;
    }
    p.text(
        Face::Regular,
        12.0,
        x,
        oy + 12.0,
        w.cpu_next_launch,
        TEXT3,
        0.0,
    );
    oy + 18.0 - y
}

/// [`cpu_section`]'s height, without drawing.
fn cpu_section_height(p: &mut Painter, st: &State, width: f32) -> f32 {
    let w = st.words;
    let auto_hint = w
        .cpu_auto_hint
        .replace("{}", cpu_profile_name(w, st.cpu.auto));
    let hints = [
        auto_hint.as_str(),
        w.cpu_x3d_hint,
        w.cpu_intel_hint,
        w.cpu_default_hint,
    ];
    52.0 + hints
        .iter()
        .map(|h| 42.0 + p.wrap(Face::Regular, 12.0, h, width - 46.0).len() as f32 * 16.0)
        .sum::<f32>()
        + 18.0
}

fn settings(p: &mut Painter, st: &State, an: &Anim) {
    let w = st.words;
    // Two columns: the launcher's settings, then "CPU Optimization".
    let (pw, left_w, gap) = (880.0, 390.0, 40.0);
    let text_w = left_w - 130.0;
    let cpu_w = pw - 56.0 - left_w - gap;
    let path = st.game_dir.display().to_string();
    let path = p.fit(Face::Regular, 12.5, &path, text_w);
    let rows = [
        (w.close_on_launch, w.close_on_launch_hint),
        (w.game_folder, path.as_str()),
        (w.repair, w.repair_hint),
    ];
    let heights: Vec<f32> = rows
        .iter()
        .map(|(_, hint)| 26.0 + p.wrap(Face::Regular, 12.5, hint, text_w).len() as f32 * 17.0)
        .collect();
    let left_h = heights.iter().map(|h| h + 22.0).sum::<f32>();
    let ph = 76.0 + left_h.max(cpu_section_height(p, st, cpu_w)) + 44.0;
    let panel = modal_frame(p, an, pw, ph);
    let (x, right) = (panel.x + 28.0, panel.x + 28.0 + left_w);
    p.text(Face::Bold, 19.0, x, panel.y + 44.0, w.settings, TEXT, 0.0);
    close_button(
        p,
        an,
        Hit::ModalClose,
        Rect::new(panel.right() - 50.0, panel.y + 18.0, 32.0, 32.0),
    );

    let idle = matches!(st.phase, Phase::Idle);
    let mut y = panel.y + 76.0;
    let cpu_x = right + gap;
    p.fill(
        Rect::new(right + gap / 2.0, y, 1.0, ph - 76.0 - 52.0),
        0.0,
        LINE,
    );
    cpu_section(p, st, an, cpu_x, y, cpu_w);
    for (i, ((name, hint), h)) in rows.iter().zip(&heights).enumerate() {
        if i > 0 {
            p.fill(Rect::new(x, y - 11.0, left_w, 1.0), 0.0, LINE);
        }
        setting(p, x, y, text_w, name, hint);
        let button = Rect::new(right - 104.0, y + h / 2.0 - 14.0, 104.0, 36.0);
        match i {
            0 => toggle(
                p,
                an,
                Rect::new(right - 46.0, y + h / 2.0 - 9.0, 46.0, 26.0),
            ),
            1 => ghost(p, an, Hit::OpenFolder, button, w.open, true),
            _ => ghost(p, an, Hit::Repair, button, w.repair_button, idle),
        }
        y += h + 22.0;
    }
    p.text(
        Face::Regular,
        12.0,
        x,
        panel.bottom() - 24.0,
        w.mojang_note,
        TEXT3,
        0.0,
    );
}

fn sign_in(p: &mut Painter, st: &State, s: &SignIn, an: &Anim) {
    let w = st.words;
    let inner = 440.0;
    let step2 = p.wrap(Face::Regular, 14.0, w.signin_step2, inner);
    let error = s
        .error
        .as_ref()
        .map(|e| p.wrap(Face::Regular, 14.0, e, inner));
    let ph = if s.note.is_some() { 34.0 } else { 0.0 }
        + match (&error, &s.code) {
            (Some(lines), _) => 84.0 + lines.len().min(4) as f32 * 21.0 + 36.0 + 42.0 + 30.0,
            (None, Some(_)) => 84.0 + 24.0 + step2.len() as f32 * 20.0 + 12.0 + 86.0 + 74.0 + 30.0,
            (None, None) => 250.0,
        };
    let panel = modal_frame(p, an, inner + 60.0, ph);
    let x = panel.x + 30.0;
    ms_logo(p, x, panel.y + 30.0, 18.0);
    p.text(
        Face::Bold,
        19.0,
        x + 30.0,
        panel.y + 46.0,
        w.signin_title,
        TEXT,
        0.0,
    );
    close_button(
        p,
        an,
        Hit::Cancel,
        Rect::new(panel.right() - 50.0, panel.y + 20.0, 32.0, 32.0),
    );
    let mut y = panel.y + 84.0;
    if let Some(note) = s.note {
        p.fill(Rect::new(x, y - 16.0, inner, 34.0), 9.0, WARN.alpha(0.12));
        p.text(Face::Medium, 13.0, x + 14.0, y + 5.0, note, WARN, 0.0);
        y += 34.0;
    }
    let bottom = Rect::new(x, panel.bottom() - 30.0 - 42.0, inner, 42.0);

    if let Some(lines) = &error {
        for (i, line) in lines.iter().take(4).enumerate() {
            p.text(
                Face::Regular,
                14.0,
                x,
                y + 12.0 + i as f32 * 21.0,
                line,
                TEXT.alpha(0.86),
                0.0,
            );
        }
        let half = (inner - 12.0) / 2.0;
        ghost(
            p,
            an,
            Hit::Cancel,
            Rect::new(x, bottom.y, half, bottom.h),
            w.signin_cancel,
            true,
        );
        primary(
            p,
            an,
            Hit::Retry,
            Rect::new(x + half + 12.0, bottom.y, half, bottom.h),
            w.signin_retry,
        );
        return;
    }

    let Some(code) = &s.code else {
        let cy = panel.y + panel.h * 0.46;
        p.spinner(panel.cx(), cy, 15.0, an.time, ACCENT_HI);
        p.centered(
            Face::Regular,
            14.0,
            panel.cx(),
            cy + 44.0,
            w.signin_requesting,
            TEXT2,
            0.0,
        );
        ghost(p, an, Hit::Cancel, bottom, w.signin_cancel, true);
        return;
    };

    // 1. Open the page (its address stands out). 2. Enter the code.
    let (before, after) = w
        .signin_step1
        .split_once("{}")
        .unwrap_or((w.signin_step1, ""));
    let site = code.verification_uri.trim_start_matches("https://");
    let mut tx = p.text(Face::Regular, 14.0, x, y + 6.0, before, TEXT2, 0.0);
    tx = p.text(Face::Medium, 14.0, tx, y + 6.0, site, TEXT, 0.0);
    p.text(Face::Regular, 14.0, tx, y + 6.0, after, TEXT2, 0.0);
    y += 24.0;
    for line in &step2 {
        p.text(Face::Regular, 14.0, x, y + 6.0, line, TEXT2, 0.0);
        y += 20.0;
    }
    y += 12.0;
    let field = Rect::new(x, y, inner, 70.0);
    p.fill(field, 12.0, Color::WHITE.alpha(0.05));
    p.stroke(field, 12.0, 1.0, Color::WHITE.alpha(0.10));
    p.centered(
        Face::Bold,
        34.0,
        field.cx(),
        field.cy(),
        &code.user_code,
        TEXT,
        6.0,
    );
    y += field.h + 16.0;

    let label = if s.copied {
        w.signin_copied
    } else {
        w.signin_copy
    };
    primary(p, an, Hit::CopyCode, Rect::new(x, y, inner, 44.0), label);
    y += 44.0 + 30.0;

    let step = match s.step {
        None => w.signin_waiting,
        Some(mc_client::auth::Step::XboxLive) => w.signin_xbox,
        Some(mc_client::auth::Step::Minecraft) => w.signin_minecraft,
        Some(mc_client::auth::Step::Profile) => w.signin_profile,
    };
    let tw = p.width(Face::Regular, 13.5, step, 0.0);
    let sx = panel.cx() - (tw + 26.0) / 2.0;
    p.spinner(sx + 8.0, y - 4.5, 7.0, an.time, ACCENT_HI);
    p.text(Face::Regular, 13.5, sx + 26.0, y, step, TEXT2, 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture fills the window's height, reaches its right edge and
    /// has its focus where it should be, whatever its shape.
    #[test]
    fn the_picture_fills_the_right_with_its_focus_in_place() {
        for (pw, ph) in [(474, 248), (1920, 1080), (512, 512), (3000, 600)] {
            let (w, h) = (960, 600);
            let (sw, sh, x0) = place(pw, ph, w, h);
            assert!(sh as usize >= h, "{pw}x{ph}: {sh}");
            assert!(x0 + i64::from(sw) >= w as i64, "{pw}x{ph}: {x0} + {sw}");
            let focus = x0 as f32 + sw as f32 * FOCUS.0;
            assert!((focus - w as f32 * FOCUS_AT).abs() <= 1.0, "{pw}x{ph}: {focus}");
            // The aspect is kept.
            let (a, b) = (pw as f32 / ph as f32, sw as f32 / sh as f32);
            assert!((a - b).abs() / a < 0.01, "{pw}x{ph}: {a} {b}");
        }
    }

    #[test]
    fn the_carried_picture_decodes() {
        let pic = image::load_from_memory_with_format(
            include_bytes!("../assets/background.webp"),
            image::ImageFormat::WebP,
        )
        .unwrap();
        assert!(pic.width() > 0 && pic.height() > 0);
        let px = background(&pic.to_rgba8(), 96, 60, 0.1);
        assert_eq!(px.len(), 96 * 60);
    }
}
