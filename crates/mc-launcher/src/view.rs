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
const TITLE_H: f32 = 72.0;
const BOTTOM_H: f32 = 38.0;

pub const ACCENT: Color = Color::rgb(0xE3242B);
const ACCENT_HI: Color = Color::rgb(0xF0343B);
const ACCENT_LO: Color = Color::rgb(0xC21C22);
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
    /// "Memory (RAM)": a step down or up.
    MemoryLess,
    MemoryMore,
    OpenFolder,
    Repair,
    CopyCode,
    Cancel,
    Retry,
    /// Opens the accounts dialog.
    Accounts,
    /// A saved account in the dialog, by its place in `State::accounts`.
    Account(u8),
    AddAccount,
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
    /// The whole window before anything is drawn on it: the top bar, the
    /// banner with the picture, the light page and the footer.
    pub background: Vec<u32>,
    pub logo: Img,
    pub cog: Img,
    pub folder: Img,
    pub face: Img,
    /// The faces of the saved accounts, by UUID, for the accounts dialog.
    pub others: HashMap<String, Img>,
}

/// The size of the face in the top bar, in whole blocks of 5.
fn face_px(s: f32) -> u32 {
    ((5.0 * s).round().max(1.0) as u32) * 8
}

impl Images {
    pub fn new(art: &Art, face: Option<&RgbaImage>, w: usize, h: usize, s: f32) -> Images {
        let px = |v: f32| (v * s).round().max(1.0) as u32;
        let face = face.unwrap_or(&art.steve);
        Images {
            background: background(&art.background, w, h, s),
            logo: Img::scaled(&art.logo, px(48.0), px(48.0)),
            cog: Img::scaled(&art.cog, px(22.0), px(22.0)),
            folder: Img::scaled(&art.folder, px(22.0), px(22.0)),
            face: Img::blocky(face, face_px(s), face_px(s)),
            others: HashMap::new(),
        }
    }

    pub fn set_face(&mut self, art: &Art, face: Option<&RgbaImage>, s: f32) {
        self.face = Img::blocky(face.unwrap_or(&art.steve), face_px(s), face_px(s));
    }

    /// A saved account's face, for the accounts dialog.
    pub fn set_other(&mut self, uuid: &str, face: &RgbaImage, s: f32) {
        self.others
            .insert(uuid.to_string(), Img::blocky(face, face_px(s), face_px(s)));
    }
}

/// A small hash of a pixel's place, for dithering the gradients.
fn noise(x: usize, y: usize) -> f32 {
    let mut n = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xFFFF) as f32 / 65535.0 - 0.5
}

/// The point of the background picture (fractions of its width and height)
/// that matters most, the face in it: it stays in view when cropped.
const FOCUS: (f32, f32) = (0.43, 0.37);

/// `pic` scaled to cover `w` × `h` and cropped around [`FOCUS`].
fn cover(pic: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (w, h) = (w.max(1), h.max(1));
    let (pw, ph) = (pic.width().max(1) as f32, pic.height().max(1) as f32);
    let scale = (w as f32 / pw).max(h as f32 / ph);
    let (sw, sh) = (
        ((pw * scale).round() as u32).max(w),
        ((ph * scale).round() as u32).max(h),
    );
    let img = image::imageops::resize(pic, sw, sh, image::imageops::FilterType::CatmullRom);
    let x0 = ((sw as f32 * FOCUS.0 - w as f32 / 2.0).round().max(0.0) as u32).min(sw - w);
    let y0 = ((sh as f32 * FOCUS.1 - h as f32 / 2.0).round().max(0.0) as u32).min(sh - h);
    image::imageops::crop_imm(&img, x0, y0, w, h).to_image()
}

fn rgb(c: Color) -> u32 {
    u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
}

/// The window's ground: the dark top bar, the picture in the banner under
/// it, the light page and the dark footer.
fn background(pic: &RgbaImage, w: usize, h: usize, s: f32) -> Vec<u32> {
    let top = ((TITLE_H * s).round() as usize).min(h);
    let banner_end = (((TITLE_H + BANNER_H) * s).round() as usize).min(h);
    let footer = (((H - BOTTOM_H) * s).round() as usize).min(h);
    let mut out = vec![rgb(PAGE); w * h];
    out[..top * w].fill(rgb(TOP_BAR));
    out[footer * w..].fill(rgb(FOOTER));
    let bh = banner_end.saturating_sub(top);
    if bh > 0 && w > 0 {
        let img = cover(pic, w as u32, bh as u32);
        let fh = bh as f32;
        for y in 0..bh {
            // A little darker at the top, under the bar.
            let shade = 0.25 * (1.0 - smooth(0.0, 0.3, y as f32 / fh));
            for x in 0..w {
                let p = img.get_pixel(x as u32, y as u32);
                let n = noise(x, y);
                let v: Vec<u32> = (0..3)
                    .map(|i| {
                        let c = f32::from(p[i]) * (1.0 - shade);
                        (c + n + 0.5).clamp(0.0, 255.0) as u32
                    })
                    .collect();
                out[(top + y) * w + x] = v[0] << 16 | v[1] << 8 | v[2];
            }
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

/// The banner with the picture, under the top bar.
const BANNER_H: f32 = 150.0;
const MARGIN: f32 = 22.0;
/// The right column: the quick links and this PC.
const SIDE_X: f32 = W - MARGIN - 292.0;
const SIDE_W: f32 = 292.0;
const PLAY: Rect = Rect {
    x: (W - 300.0) / 2.0,
    y: TITLE_H + BANNER_H - 38.0,
    w: 300.0,
    h: 72.0,
};

const TOP_BAR: Color = Color::rgb(0x2B2B2B);
const PAGE: Color = Color::rgb(0xE4E4E4);
const FOOTER: Color = Color::rgb(0x2B2B2B);
const INK: Color = Color::rgb(0x333333);
const INK2: Color = Color::rgb(0x555555);
const INK3: Color = Color::rgb(0x8A8A8A);
const AUTHOR: Color = Color::rgb(0xD5432B);
const GREEN: Color = Color::rgb(0x2E7B12);
const GREEN_HI: Color = Color::rgb(0x3A9419);
const GREEN_EDGE: Color = Color::rgb(0x55A532);

/// Paint the whole window.
pub fn draw(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    if p.c.px.len() == img.background.len() {
        p.c.px.copy_from_slice(&img.background);
    }
    p.hit(Hit::Drag, Rect::new(0.0, 0.0, W, TITLE_H));
    top_bar(p, st, an, img);
    post(p, st, an);
    side(p, st, an, img);
    play_button(p, st, an, PLAY);
    footer(p, st);
    match &st.modal {
        Modal::Settings => settings(p, st, an),
        Modal::SignIn(s) => sign_in(p, st, s, an),
        Modal::Accounts => accounts(p, st, an, img),
        Modal::None => {}
    }
    p.fade = 1.0;
    // Last, so the window can always be moved, minimised and closed.
    window_buttons(p, an);
}

/// The white squares at the top right: minimise and close.
fn window_buttons(p: &mut Painter, an: &Anim) {
    let close = Rect::new(W - 44.0, TITLE_H / 2.0 - 11.0, 22.0, 22.0);
    let min = Rect::new(W - 76.0, TITLE_H / 2.0 - 11.0, 22.0, 22.0);
    for (hit, r) in [(Hit::Minimize, min), (Hit::Close, close)] {
        p.hit(hit, r.grow(5.0));
        let h = an.hover(hit);
        let ground = if hit == Hit::Close {
            Color::rgb(0xEEEEEE).mix(ACCENT, h)
        } else {
            Color::rgb(0xEEEEEE).mix(Color::WHITE, h)
        };
        p.fill(r, 3.0, ground);
        let ink = if hit == Hit::Close {
            TOP_BAR.mix(Color::WHITE, h)
        } else {
            TOP_BAR
        };
        let (cx, cy) = (r.cx(), r.cy());
        if hit == Hit::Close {
            p.line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, 2.2, ink);
            p.line(cx - 4.5, cy + 4.5, cx + 4.5, cy - 4.5, 2.2, ink);
        } else {
            p.line(cx - 5.0, cy + 3.0, cx + 5.0, cy + 3.0, 2.2, ink);
        }
    }
}

/// A tab of the top bar: its label from `x`; where it ends.
fn tab(p: &mut Painter, an: &Anim, hit: Option<Hit>, x: f32, label: &str, on: bool) -> f32 {
    let size = 18.0;
    let tw = p.width(Face::Medium, size, label, 0.0);
    let cap = p.fonts.cap_height(Face::Medium, size * p.s) / p.s;
    let cy = TITLE_H / 2.0;
    let h = match hit {
        Some(hit) => {
            p.hit(hit, Rect::new(x - 10.0, cy - 18.0, tw + 20.0, 36.0));
            an.hover(hit)
        }
        None => 0.0,
    };
    let ink = if on {
        Color::WHITE
    } else {
        Color::rgb(0xD8D8D8).mix(Color::WHITE, h)
    };
    p.text(Face::Medium, size, x, cy + cap / 2.0, label, ink, 0.0);
    if h > 0.0 {
        p.fill(
            Rect::new(x, cy + cap / 2.0 + 7.0, tw, 2.0),
            1.0,
            ACCENT.alpha(h),
        );
    }
    x + tw
}

/// The dark bar: the logo, the tabs, and the account on the right.
fn top_bar(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    let w = st.words;
    let logo = img.logo.w as f32 / p.s;
    p.image(&img.logo, MARGIN, TITLE_H / 2.0 - logo / 2.0, 0.0);
    let mut x = MARGIN + logo + 38.0;
    x = tab(p, an, None, x, w.home, true) + 38.0;
    x = tab(p, an, Some(Hit::Settings), x, w.settings, false) + 38.0;
    tab(p, an, Some(Hit::Folder), x, w.folder, false);

    let busy = matches!(st.phase, Phase::Busy(_));
    let right = W - 76.0 - 34.0;
    let cy = TITLE_H / 2.0;
    match &st.account {
        Some(a) => {
            let name = p.fit(Face::Medium, 18.0, &a.name, 170.0);
            let tw = p.width(Face::Medium, 18.0, &name, 0.0);
            let cap = p.fonts.cap_height(Face::Medium, 18.0 * p.s) / p.s;
            p.text(Face::Medium, 18.0, right - tw, cy + cap / 2.0, &name, Color::WHITE, 0.0);
            let face = img.face.w as f32 / p.s;
            p.image(&img.face, right - tw - 22.0 - face, cy - face / 2.0, 0.0);
        }
        None => {
            let size = 15.0;
            let tw = p.width(Face::Medium, size, w.sign_in, 0.0);
            let b = Rect::new(right - (14.0 + 16.0 + 10.0 + tw + 14.0), cy - 18.0, 14.0 + 16.0 + 10.0 + tw + 14.0, 36.0);
            if !busy {
                p.hit(Hit::SignIn, b);
            }
            let h = an.hover(Hit::SignIn);
            p.fill(b, 3.0, Color::WHITE.mix(Color::rgb(0xE2E2E2), h));
            ms_logo(p, b.x + 14.0, b.cy() - 8.0, 16.0);
            let cap = p.fonts.cap_height(Face::Medium, size * p.s) / p.s;
            p.text(
                Face::Medium,
                size,
                b.x + 40.0,
                b.cy() + cap / 2.0,
                w.sign_in,
                INK,
                0.0,
            );
        }
    }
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

/// The green button over the banner's edge.
fn play_button(p: &mut Painter, st: &State, an: &Anim, r: Rect) {
    let w = st.words;
    p.shadow(r.offset(0.0, 3.0), 2.0, 10.0, Color::rgba(0x000000, 70));
    match &st.phase {
        Phase::Idle => {
            p.hit(Hit::Play, r);
            let h = an.hover(Hit::Play);
            let down = an.down(Hit::Play);
            let ground = if down {
                GREEN.mix(Color::rgb(0x000000), 0.12)
            } else {
                GREEN.mix(GREEN_HI, h)
            };
            p.fill(r, 2.0, ground);
            p.stroke(r, 2.0, 1.0, GREEN_EDGE.alpha(0.6 + 0.4 * h));
            let label = if st.error.is_some() {
                w.retry.to_string()
            } else {
                format!("{} 1.7.10", w.launch)
            };
            p.centered(Face::Medium, 19.0, r.cx(), r.cy(), &label, Color::WHITE, 0.3);
        }
        Phase::Busy(b) => {
            p.fill(r, 2.0, GREEN);
            if fraction(b).is_some() {
                if an.bar > 0.0 {
                    p.fill(Rect::new(r.x, r.y, r.w * an.bar, r.h), 2.0, GREEN_HI);
                }
            }
            p.stroke(r, 2.0, 1.0, GREEN_EDGE.alpha(0.6));
            let label = button_label(st, b);
            let size = 17.0;
            let tw = p.width(Face::Medium, size, &label, 0.2);
            let x0 = r.cx() - (tw + 30.0) / 2.0;
            p.spinner(x0 + 10.0, r.cy(), 9.0, an.time, Color::WHITE);
            let cap = p.fonts.cap_height(Face::Medium, size * p.s) / p.s;
            p.text(
                Face::Medium,
                size,
                x0 + 30.0,
                r.cy() + cap / 2.0,
                &label,
                Color::WHITE,
                0.2,
            );
        }
        Phase::Running => {
            p.fill(r, 2.0, GREEN.mix(Color::rgb(0x444444), 0.6));
            let size = 17.0;
            let tw = p.width(Face::Medium, size, w.running, 0.2);
            let (dot, gap) = (9.0, 12.0);
            let x0 = r.cx() - (tw + dot + gap) / 2.0;
            p.fill(Rect::new(x0, r.cy() - dot / 2.0, dot, dot), dot / 2.0, GOOD);
            let cap = p.fonts.cap_height(Face::Medium, size * p.s) / p.s;
            p.text(
                Face::Medium,
                size,
                x0 + dot + gap,
                r.cy() + cap / 2.0,
                w.running,
                Color::WHITE,
                0.2,
            );
        }
    }
}

/// The post on the left: what this launcher is, and what it is doing.
fn post(p: &mut Painter, st: &State, an: &Anim) {
    let w = st.words;
    let x = MARGIN;
    let max = SIDE_X - 40.0 - x;
    let mut y = TITLE_H + BANNER_H + 82.0;
    p.text(Face::Regular, 26.0, x, y, w.news_title, INK, 0.0);
    y += 26.0;
    let version = format!("v{}  ·  ", env!("CARGO_PKG_VERSION"));
    let end = p.text(Face::Regular, 14.0, x, y, &version, INK2, 0.0);
    p.text(Face::Regular, 14.0, end, y, w.news_by, AUTHOR, 0.0);

    // What the launcher is doing, or what is wrong.
    y += 28.0;
    let (tone, text) = crate::status(st);
    let color = match tone {
        Tone::Good => Color::rgb(0x2E9B3F),
        Tone::Warn => Color::rgb(0xC98612),
        Tone::Bad | Tone::Busy => AUTHOR,
        Tone::Plain => INK3,
    };
    let pulse = if tone == Tone::Busy {
        0.45 + 0.55 * (an.time * 3.2).sin().abs()
    } else {
        1.0
    };
    p.fill(Rect::new(x + 1.0, y - 9.0, 8.0, 8.0), 4.0, color.alpha(pulse));
    for line in p.wrap(Face::Medium, 14.0, &text, max - 18.0).iter().take(2) {
        p.text(Face::Medium, 14.0, x + 18.0, y, line, INK, 0.0);
        y += 20.0;
    }

    y += 12.0;
    for line in p.wrap(Face::Regular, 14.5, w.news_body, max) {
        p.text(Face::Regular, 14.5, x, y, &line, INK2, 0.0);
        y += 21.0;
    }
    y += 10.0;
    for point in w.news_points {
        p.fill(Rect::new(x + 12.0, y - 7.0, 5.0, 5.0), 2.5, INK2);
        for line in p.wrap(Face::Regular, 14.5, point, max - 30.0) {
            p.text(Face::Regular, 14.5, x + 28.0, y, &line, INK2, 0.0);
            y += 21.0;
        }
    }
}

/// A person: a head over shoulders.
fn person(p: &mut Painter, cx: f32, cy: f32, c: Color) {
    p.fill(Rect::new(cx - 5.5, cy - 11.0, 11.0, 11.0), 5.5, c);
    p.fill(Rect::new(cx - 10.0, cy + 2.0, 20.0, 10.0), 6.0, c);
    p.fill(Rect::new(cx - 10.0, cy + 7.0, 20.0, 5.0), 0.0, c);
}

/// One of the quick links.
fn link(p: &mut Painter, an: &Anim, hit: Option<Hit>, r: Rect, label: &str) -> f32 {
    let h = match hit {
        Some(hit) => {
            p.hit(hit, r);
            an.hover(hit)
        }
        None => 0.0,
    };
    p.fill(r, 2.0, Color::rgb(0xF2F2F2).mix(Color::WHITE, h));
    p.stroke(r, 2.0, 1.0, Color::rgb(0xCCCCCC));
    let cap = p.fonts.cap_height(Face::Regular, 15.5 * p.s) / p.s;
    let ink = if hit.is_some() { INK2 } else { INK3 };
    p.text(Face::Regular, 15.5, r.x + 66.0, r.cy() + cap / 2.0, label, ink, 0.0);
    h
}

/// The right column: the quick links and this PC.
fn side(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    let w = st.words;
    let x = SIDE_X;
    let mut y = TITLE_H + BANNER_H + 46.0;
    p.text(Face::Regular, 25.0, x, y, w.quick_links, INK, 0.0);
    y += 14.0;
    let busy = matches!(st.phase, Phase::Busy(_));
    let row = |y: f32| Rect::new(x, y, SIDE_W, 50.0);
    let icon_ink = Color::rgb(0x3C3C3C);

    let account = match (&st.account, busy) {
        (_, true) => None,
        (_, false) => Some(Hit::Accounts),
    };
    let label = if st.account.is_some() {
        w.switch_account
    } else {
        w.sign_in
    };
    link(p, an, account, row(y), label);
    person(p, x + 32.0, y + 25.0, icon_ink);
    y += 52.0;
    link(p, an, Some(Hit::Folder), row(y), w.folder);
    p.tinted(&img.folder, x + 21.0, y + 14.0, icon_ink);
    y += 52.0;
    link(p, an, Some(Hit::Settings), row(y), w.settings);
    p.tinted(&img.cog, x + 21.0, y + 14.0, icon_ink);
    y += 52.0;

    // This PC.
    y += 40.0;
    p.text(Face::Regular, 25.0, x, y, w.your_pc, INK, 0.0);
    y += 26.0;
    let cpu = p.fit(Face::Regular, 13.5, &st.cpu.name, SIDE_W);
    p.text(Face::Regular, 13.5, x, y, &cpu, INK2, 0.0);
    y += 20.0;
    let profile = format!(
        "{}: {}",
        w.profile_label,
        cpu_profile_name(w, st.cpu_profile)
    );
    let profile = p.fit(Face::Regular, 13.5, &profile, SIDE_W);
    p.text(Face::Regular, 13.5, x, y, &profile, INK3, 0.0);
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

/// The dark footer: the version, and that this is not Mojang's.
fn footer(p: &mut Painter, st: &State) {
    let w = st.words;
    let cy = H - BOTTOM_H / 2.0;
    let cap = p.fonts.cap_height(Face::Regular, 12.5 * p.s) / p.s;
    let version = env!("CARGO_PKG_VERSION");
    let gray = Color::rgb(0x8C8C8C);
    p.text(Face::Regular, 12.5, MARGIN, cy + cap / 2.0, version, gray, 0.0);
    p.centered(Face::Regular, 13.0, W / 2.0, cy, w.not_affiliated, gray, 0.0);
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

/// Megabytes as the settings show them: "4 GB", "4.5 GB".
pub fn gigabytes(mb: u64) -> String {
    if mb % 1024 == 0 {
        format!("{} GB", mb / 1024)
    } else {
        format!("{:.1} GB", mb as f64 / 1024.0)
    }
}

/// "Memory (RAM)": `-`, the amount and `+` in `r`, with a bar under them
/// showing where it sits in this machine's range.
fn memory_control(p: &mut Painter, st: &State, an: &Anim, r: Rect) {
    let (min, max) = mc_client::memory::range(st.physical_mb);
    let b = r.h;
    let less = Rect::new(r.x, r.y, b, b);
    let more = Rect::new(r.right() - b, r.y, b, b);
    for (hit, button, enabled) in [
        (Hit::MemoryLess, less, st.memory_mb > min),
        (Hit::MemoryMore, more, st.memory_mb < max),
    ] {
        if enabled {
            p.hit(hit, button);
        }
        let h = if enabled { an.hover(hit) } else { 0.0 };
        let button = if enabled && an.down(hit) {
            button.grow(-1.0)
        } else {
            button
        };
        p.fill(button, 8.0, Color::WHITE.alpha(0.06 + 0.08 * h));
        p.stroke(button, 8.0, 1.0, LINE);
        let ink = if enabled {
            TEXT.alpha(0.8 + 0.2 * h)
        } else {
            TEXT.alpha(0.25)
        };
        let (cx, cy) = (button.cx(), button.cy());
        p.line(cx - 5.0, cy, cx + 5.0, cy, 1.6, ink);
        if hit == Hit::MemoryMore {
            p.line(cx, cy - 5.0, cx, cy + 5.0, 1.6, ink);
        }
    }
    let label = gigabytes(st.memory_mb);
    p.centered(Face::Bold, 14.0, r.cx(), r.cy(), &label, TEXT, 0.0);
    let track = Rect::new(r.x, r.bottom() + 8.0, r.w, 4.0);
    p.fill(track, 2.0, Color::WHITE.alpha(0.1));
    let t = if max > min {
        (st.memory_mb.saturating_sub(min)) as f32 / (max - min) as f32
    } else {
        1.0
    };
    if t > 0.0 {
        p.fill(
            Rect::new(track.x, track.y, (track.w * t).max(track.h), track.h),
            2.0,
            ACCENT,
        );
    }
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
    let memory_hint = w
        .memory_hint
        .replace("{}", &format!("{:.0}", st.physical_mb as f64 / 1024.0));
    let rows = [
        (w.close_on_launch, w.close_on_launch_hint),
        (w.memory, memory_hint.as_str()),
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
            1 => memory_control(
                p,
                st,
                an,
                Rect::new(right - 122.0, y + h / 2.0 - 16.0, 122.0, 30.0),
            ),
            2 => ghost(p, an, Hit::OpenFolder, button, w.open, true),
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

/// The accounts dialog: each saved account (the one in use marked), a
/// click plays as it; then adding another and signing out of this one.
fn accounts(p: &mut Painter, st: &State, an: &Anim, img: &Images) {
    let w = st.words;
    let inner = 380.0;
    let (row_h, gap) = (50.0, 8.0);
    let rows = st.accounts.len() as f32;
    let ph = 84.0 + rows * (row_h + gap) + 12.0 + 42.0 + 30.0;
    let panel = modal_frame(p, an, inner + 60.0, ph);
    let x = panel.x + 30.0;
    p.text(Face::Bold, 19.0, x, panel.y + 46.0, w.accounts_title, TEXT, 0.0);
    close_button(
        p,
        an,
        Hit::ModalClose,
        Rect::new(panel.right() - 50.0, panel.y + 20.0, 32.0, 32.0),
    );
    let idle = matches!(st.phase, Phase::Idle);
    let playing = st.account.as_ref().map(|a| a.uuid.as_str());
    let mut y = panel.y + 76.0;
    for (i, (uuid, name)) in st.accounts.iter().enumerate() {
        let r = Rect::new(x, y, inner, row_h);
        let current = playing == Some(uuid.as_str());
        let hit = Hit::Account(i.min(255) as u8);
        if idle && !current {
            p.hit(hit, r);
        }
        let h = an.hover(hit);
        if current {
            p.fill(r, 10.0, ACCENT.alpha(0.13));
            p.stroke(r, 10.0, 1.0, ACCENT.alpha(0.55));
        } else {
            p.fill(r, 10.0, Color::WHITE.alpha(0.04 + 0.06 * h));
            p.stroke(r, 10.0, 1.0, LINE);
        }
        let face = img.others.get(uuid).unwrap_or(&img.face);
        let fs = face.w as f32 / p.s;
        p.image(face, x + 14.0, r.cy() - fs / 2.0, 3.0);
        let cap = p.fonts.cap_height(Face::Medium, 15.0 * p.s) / p.s;
        let name = p.fit(Face::Medium, 15.0, name, inner - 150.0);
        p.text(
            Face::Medium,
            15.0,
            x + 14.0 + fs + 14.0,
            r.cy() + cap / 2.0,
            &name,
            TEXT.alpha(if current { 1.0 } else { 0.8 + 0.2 * h }),
            0.0,
        );
        if current {
            let tw = p.width(Face::Medium, 12.5, w.in_use, 0.0);
            let cap = p.fonts.cap_height(Face::Medium, 12.5 * p.s) / p.s;
            p.text(
                Face::Medium,
                12.5,
                r.right() - 16.0 - tw,
                r.cy() + cap / 2.0,
                w.in_use,
                ACCENT_HI,
                0.0,
            );
        }
        y += row_h + gap;
    }
    let bottom = Rect::new(x, panel.bottom() - 30.0 - 42.0, inner, 42.0);
    if st.account.is_some() {
        let half = (inner - 12.0) / 2.0;
        primary(
            p,
            an,
            Hit::AddAccount,
            Rect::new(x, bottom.y, half, bottom.h),
            w.add_account,
        );
        ghost(
            p,
            an,
            Hit::SignOut,
            Rect::new(x + half + 12.0, bottom.y, half, bottom.h),
            w.sign_out,
            idle,
        );
    } else {
        primary(p, an, Hit::AddAccount, bottom, w.add_account);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture is cropped to exactly the size asked for, whatever its
    /// shape.
    #[test]
    fn the_picture_covers_what_it_is_cropped_to() {
        for (pw, ph) in [(474, 248), (1920, 1080), (512, 512), (3000, 600)] {
            let pic = RgbaImage::new(pw, ph);
            for (w, h) in [(960, 600), (686, 262), (1, 1)] {
                assert_eq!(cover(&pic, w, h).dimensions(), (w, h), "{pw}x{ph}");
            }
        }
    }

    #[test]
    fn the_play_button_sits_on_the_banners_edge() {
        let edge = TITLE_H + BANNER_H;
        assert!(PLAY.y < edge && PLAY.bottom() > edge);
        assert!(PLAY.x > 0.0 && PLAY.right() < SIDE_X);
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
