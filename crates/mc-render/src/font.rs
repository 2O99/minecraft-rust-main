//! Vanilla `FontRenderer`: the 16×16 `ascii.png` bitmap font, the Unicode
//! glyph pages (`unicode_page_XX.png` + `glyph_sizes.bin`), `§` formatting
//! codes and drop shadows.
//!
//! Widths follow the OptiFine-patched renderer in the reference tree:
//! fractional widths for high-resolution `ascii.png` sheets and
//! `offsetBold = 1 / scale`.

use crate::gui::{DrawList, TextureId};
use crate::tess::Tess;
use glam::Vec3;
use std::cell::RefCell;
use std::sync::OnceLock;

/// Where `FontRenderer` draws its glyphs: the GUI's draw list, or the
/// world's tessellator (name tags), both under the current GL colour.
pub trait GlyphSink {
    /// `glGetFloat(GL_CURRENT_COLOR)`
    fn sink_color(&self) -> [f32; 4];
    /// `glColor4f`
    fn sink_set_color(&mut self, r: f32, g: f32, b: f32, a: f32);
    /// `bindTexture`
    fn sink_bind(&mut self, texture: TextureId);
    /// A textured quad at z = 0 in the current colour.
    fn sink_quad(&mut self, p: [[f32; 2]; 4], uv: [[f32; 2]; 4]);
    /// An untextured quad (`GL_TEXTURE_2D` off) in `argb`: strikethrough
    /// and underline.
    fn sink_rect(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32);
}

impl GlyphSink for DrawList {
    fn sink_color(&self) -> [f32; 4] {
        self.color()
    }
    fn sink_set_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.set_color(r, g, b, a);
    }
    fn sink_bind(&mut self, texture: TextureId) {
        self.bind(texture);
    }
    fn sink_quad(&mut self, p: [[f32; 2]; 4], uv: [[f32; 2]; 4]) {
        self.quad(p, uv, [[1.0; 4]; 4]);
    }
    fn sink_rect(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32) {
        self.rect(x1, y1, x2, y2, argb);
    }
}

impl GlyphSink for Tess {
    fn sink_color(&self) -> [f32; 4] {
        self.color()
    }
    fn sink_set_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.set_color(r, g, b, a);
    }
    fn sink_bind(&mut self, texture: TextureId) {
        self.bind(texture);
    }
    fn sink_quad(&mut self, p: [[f32; 2]; 4], uv: [[f32; 2]; 4]) {
        self.quad(p.map(|q| Vec3::new(q[0], q[1], 0.0)), uv);
    }
    fn sink_rect(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32) {
        let saved = self.color();
        let k = |s: u32| ((argb >> s) & 255) as f32 / 255.0;
        self.bind(TextureId::WHITE);
        self.set_color(k(16), k(8), k(0), k(24));
        let (l, r) = (x1.min(x2), x1.max(x2));
        let (t, b) = (y1.min(y2), y1.max(y2));
        self.quad(
            [
                Vec3::new(l, b, 0.0),
                Vec3::new(r, b, 0.0),
                Vec3::new(r, t, 0.0),
                Vec3::new(l, t, 0.0),
            ],
            [[0.0; 2]; 4],
        );
        self.set_color(saved[0], saved[1], saved[2], saved[3]);
    }
}

/// `ChatAllowedCharacters`' layout of `ascii.png` (index = cell).
pub const ASCII_CHARS: &str = "\u{c0}\u{c1}\u{c2}\u{c8}\u{ca}\u{cb}\u{cd}\u{d3}\u{d4}\u{d5}\u{da}\u{df}\u{e3}\u{f5}\u{11f}\u{130}\u{131}\u{152}\u{153}\u{15e}\u{15f}\u{174}\u{175}\u{17e}\u{207}\0\0\0\0\0\0\0 !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\0\u{c7}\u{fc}\u{e9}\u{e2}\u{e4}\u{e0}\u{e5}\u{e7}\u{ea}\u{eb}\u{e8}\u{ef}\u{ee}\u{ec}\u{c4}\u{c5}\u{c9}\u{e6}\u{c6}\u{f4}\u{f6}\u{f2}\u{fb}\u{f9}\u{ff}\u{d6}\u{dc}\u{f8}\u{a3}\u{d8}\u{d7}\u{192}\u{e1}\u{ed}\u{f3}\u{fa}\u{f1}\u{d1}\u{aa}\u{ba}\u{bf}\u{ae}\u{ac}\u{bd}\u{bc}\u{a1}\u{ab}\u{bb}\u{2591}\u{2592}\u{2593}\u{2502}\u{2524}\u{2561}\u{2562}\u{2556}\u{2555}\u{2563}\u{2551}\u{2557}\u{255d}\u{255c}\u{255b}\u{2510}\u{2514}\u{2534}\u{252c}\u{251c}\u{2500}\u{253c}\u{255e}\u{255f}\u{255a}\u{2554}\u{2569}\u{2566}\u{2560}\u{2550}\u{256c}\u{2567}\u{2568}\u{2564}\u{2565}\u{2559}\u{2558}\u{2552}\u{2553}\u{256b}\u{256a}\u{2518}\u{250c}\u{2588}\u{2584}\u{258c}\u{2590}\u{2580}\u{3b1}\u{3b2}\u{393}\u{3c0}\u{3a3}\u{3c3}\u{3bc}\u{3c4}\u{3a6}\u{398}\u{3a9}\u{3b4}\u{221e}\u{2205}\u{2208}\u{2229}\u{2261}\u{b1}\u{2265}\u{2264}\u{2320}\u{2321}\u{f7}\u{2248}\u{b0}\u{2219}\u{b7}\u{221a}\u{207f}\u{b2}\u{25a0}\0";

/// `String.indexOf` over [`ASCII_CHARS`] (a NUL matches the first NUL).
/// Every glyph drawn and measured looks itself up here, so the scan of the
/// sheet's 256 characters is done once, into a sorted table.
/// The Nick Hider's `(name, shown)`: every string the font measures or
/// draws has `name` replaced with `shown`.
static NAME_FILTER: std::sync::RwLock<Option<(String, String)>> = std::sync::RwLock::new(None);

/// Set (or clear) the name every string has replaced.
pub fn set_name_filter(filter: Option<(String, String)>) {
    let same = NAME_FILTER.read().is_ok_and(|f| *f == filter);
    if !same && let Ok(mut f) = NAME_FILTER.write() {
        *f = filter;
    }
}

/// `text` with the Nick Hider's name replaced.
fn filtered(text: &str) -> std::borrow::Cow<'_, str> {
    if let Ok(f) = NAME_FILTER.read()
        && let Some((from, to)) = f.as_ref()
        && text.contains(from.as_str())
    {
        return std::borrow::Cow::Owned(text.replace(from.as_str(), to));
    }
    std::borrow::Cow::Borrowed(text)
}

pub fn ascii_index(c: char) -> Option<usize> {
    // Printable ASCII sits at its own code point.
    if (' '..='~').contains(&c) {
        return Some(c as usize);
    }
    static CELLS: OnceLock<Vec<(char, u8)>> = OnceLock::new();
    let cells = CELLS.get_or_init(|| {
        let mut cells: Vec<(char, u8)> = Vec::new();
        for (i, ch) in ASCII_CHARS.chars().enumerate() {
            // indexOf finds the first cell holding the character.
            if !cells.iter().any(|&(x, _)| x == ch) {
                cells.push((ch, i as u8));
            }
        }
        cells.sort_unstable_by_key(|&(ch, _)| ch);
        cells
    });
    cells
        .binary_search_by_key(&c, |&(ch, _)| ch)
        .ok()
        .map(|k| cells[k].1 as usize)
}

/// The bitmap font.
pub struct VanillaFont {
    char_width: [f32; 256],
    glyph_width: Vec<u8>,
    pub offset_bold: f32,
    pub unicode: bool,
    pub ascii_texture: TextureId,
    /// `unicode_page_XX.png` textures. Drawing a glyph from a page without
    /// a texture records the page in `requested`; the owner uploads it with
    /// [`Self::set_page`] and the glyph appears from the next frame on.
    pages: RefCell<Vec<Option<TextureId>>>,
    requested: RefCell<Vec<usize>>,
    color_codes: [u32; 32],
    /// `FONT_HEIGHT`.
    pub font_height: i32,
    random: RefCell<mc_core::JavaRandom>,
}

impl VanillaFont {
    /// `readFontTexture` + `readGlyphSizes`. `ascii` is the RGBA8 sheet.
    pub fn new(ascii: &[u8], w: u32, h: u32, glyph_sizes: &[u8], unicode: bool) -> Self {
        let cw = (w / 16) as i32;
        let ch = (h / 16) as i32;
        let scale = w as f32 / 128.0;
        let offset_bold = 1.0 / scale.clamp(1.0, 2.0);
        let mut char_width = [0f32; 256];
        for (i, width) in char_width.iter_mut().enumerate() {
            let col = (i % 16) as i32;
            let row = (i / 16) as i32;
            let mut x = cw - 1;
            while x >= 0 {
                let px = col * cw + x;
                let empty = (0..ch).all(|y| {
                    let idx = (((row * ch + y) * w as i32 + px) * 4 + 3) as usize;
                    ascii.get(idx).copied().unwrap_or(0) <= 16
                });
                if !empty {
                    break;
                }
                x -= 1;
            }
            if i == 32 {
                x = if cw <= 8 {
                    (2.0 * scale) as i32
                } else {
                    (1.5 * scale) as i32
                };
            }
            *width = (x + 1) as f32 / scale + 1.0;
        }
        let mut glyph_width = vec![0u8; 65536];
        let n = glyph_sizes.len().min(65536);
        glyph_width[..n].copy_from_slice(&glyph_sizes[..n]);
        let mut color_codes = [0u32; 32];
        for (i, c) in color_codes.iter_mut().enumerate() {
            let i = i as u32;
            let k = (i >> 3 & 1) * 85;
            let mut r = (i >> 2 & 1) * 170 + k;
            let mut g = (i >> 1 & 1) * 170 + k;
            let mut b = (i & 1) * 170 + k;
            if i == 6 {
                r += 85;
            }
            if i >= 16 {
                r /= 4;
                g /= 4;
                b /= 4;
            }
            *c = (r & 255) << 16 | (g & 255) << 8 | (b & 255);
        }
        VanillaFont {
            char_width,
            glyph_width,
            offset_bold,
            unicode,
            ascii_texture: TextureId::WHITE,
            pages: RefCell::new(vec![None; 256]),
            requested: RefCell::new(Vec::new()),
            color_codes,
            font_height: 9,
            random: RefCell::new(mc_core::JavaRandom::new(0)),
        }
    }

    pub fn char_width_table(&self) -> &[f32; 256] {
        &self.char_width
    }

    fn uses_ascii(&self, c: char) -> Option<usize> {
        if self.unicode {
            return None;
        }
        ascii_index(c)
    }

    /// `getCharWidthFloat`.
    fn char_width_f(&self, c: char) -> f32 {
        if c == '\u{a7}' {
            return -1.0;
        }
        if c == ' ' {
            return self.char_width[32];
        }
        if let Some(i) = ascii_index(c).filter(|_| c as u32 > 0 && !self.unicode) {
            return self.char_width[i];
        }
        let g = self.glyph_width.get(c as usize).copied().unwrap_or(0);
        if g != 0 {
            let j = (g >> 4) as i32 & 15;
            let k = (g & 15) as i32 + 1;
            ((k - j) / 2 + 1) as f32
        } else {
            0.0
        }
    }

    /// `getCharWidth`.
    pub fn char_width(&self, c: char) -> i32 {
        self.char_width_f(c).round() as i32
    }

    /// `getStringWidth`.
    pub fn string_width(&self, text: &str) -> i32 {
        let text = &*filtered(text);
        let mut f = 0.0f32;
        let mut bold = false;
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            let mut w = self.char_width_f(c);
            if w < 0.0
                && let Some(code) = chars.clone().next()
            {
                chars.next();
                match code {
                    'l' | 'L' => bold = true,
                    'r' | 'R' => bold = false,
                    _ => {}
                }
                w = 0.0;
            }
            f += w;
            if bold && w > 0.0 {
                f += if self.unicode { 1.0 } else { self.offset_bold };
            }
        }
        f as i32
    }

    /// `trimStringToWidth(text, width, reverse)`.
    pub fn trim_to_width(&self, text: &str, width: i32, reverse: bool) -> String {
        let text = &*filtered(text);
        let chars: Vec<char> = text.chars().collect();
        let mut out: Vec<char> = Vec::new();
        let mut f = 0.0f32;
        let mut code = false;
        let mut bold = false;
        let n = chars.len() as i32;
        let (mut i, step) = if reverse { (n - 1, -1) } else { (0, 1) };
        while i >= 0 && i < n && f < width as f32 {
            let c = chars[i as usize];
            let w = self.char_width_f(c);
            if code {
                code = false;
                match c {
                    'l' | 'L' => bold = true,
                    'r' | 'R' => bold = false,
                    _ => {}
                }
            } else if w < 0.0 {
                code = true;
            } else {
                f += w;
                if bold {
                    f += 1.0;
                }
            }
            if f > width as f32 {
                break;
            }
            if reverse {
                out.insert(0, c);
            } else {
                out.push(c);
            }
            i += step;
        }
        out.into_iter().collect()
    }

    /// Unicode pages a string will draw from that have no texture yet.
    pub fn pages_needed(&self, text: &str) -> Vec<usize> {
        let text = &*filtered(text);
        let mut v: Vec<usize> = text
            .chars()
            .filter(|c| *c != ' ' && *c != '\u{a7}' && self.uses_ascii(*c).is_none())
            .filter(|c| (*c as u32) < 65536 && self.glyph_width[*c as usize] != 0)
            .map(|c| c as usize / 256)
            .filter(|p| self.pages.borrow()[*p].is_none())
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// `drawString(text, x, y, color)`; returns the end x.
    pub fn draw(&self, l: &mut DrawList, text: &str, x: f32, y: f32, color: u32) -> i32 {
        self.render(l, text, x, y, color, false)
    }

    /// `drawStringWithShadow`.
    pub fn draw_with_shadow(
        &self,
        l: &mut DrawList,
        text: &str,
        x: f32,
        y: f32,
        color: u32,
    ) -> i32 {
        let a = self.render(l, text, x + 1.0, y + 1.0, color, true);
        a.max(self.render(l, text, x, y, color, false))
    }

    /// `Gui.drawCenteredString`: centred, with shadow.
    pub fn draw_centered(&self, l: &mut DrawList, text: &str, x: i32, y: i32, color: u32) {
        let w = self.string_width(text);
        self.draw_with_shadow(l, text, (x - w / 2) as f32, y as f32, color);
    }

    /// `drawString(text, x, y, color, shadow)` into any [`GlyphSink`] (the
    /// world's name tags draw into the tessellator).
    pub fn draw_to<S: GlyphSink>(
        &self,
        s: &mut S,
        text: &str,
        x: f32,
        y: f32,
        color: u32,
        shadow: bool,
    ) -> i32 {
        if shadow {
            let a = self.render(s, text, x + 1.0, y + 1.0, color, true);
            a.max(self.render(s, text, x, y, color, false))
        } else {
            self.render(s, text, x, y, color, false)
        }
    }

    fn render<S: GlyphSink>(
        &self,
        l: &mut S,
        text: &str,
        x: f32,
        y: f32,
        color: u32,
        shadow: bool,
    ) -> i32 {
        let text = &*filtered(text);
        let mut color = color;
        if color & 0xFC00_0000 == 0 {
            color |= 0xFF00_0000;
        }
        if shadow {
            color = (color & 0xFC_FCFC) >> 2 | (color & 0xFF00_0000);
        }
        let comp = |c: u32| {
            [
                ((c >> 16) & 255) as f32 / 255.0,
                ((c >> 8) & 255) as f32 / 255.0,
                (c & 255) as f32 / 255.0,
            ]
        };
        let base = comp(color);
        let alpha = ((color >> 24) & 255) as f32 / 255.0;
        let saved = l.sink_color();
        let mut rgb = base;
        let (mut random, mut bold, mut strike, mut underline, mut italic) =
            (false, false, false, false, false);
        let mut pos_x = x;
        let mut pos_y = y;
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c == '\u{a7}'
                && let Some(next) = chars.clone().next()
            {
                chars.next();
                let code = "0123456789abcdefklmnor"
                    .find(next.to_ascii_lowercase())
                    .map_or(-1, |p| p as i32);
                if code < 16 {
                    (random, bold, strike, underline, italic) = (false, false, false, false, false);
                    let mut k = if (0..=15).contains(&code) { code } else { 15 };
                    if shadow {
                        k += 16;
                    }
                    rgb = comp(self.color_codes[k as usize]);
                } else {
                    match code {
                        16 => random = true,
                        17 => bold = true,
                        18 => strike = true,
                        19 => underline = true,
                        20 => italic = true,
                        _ => {
                            (random, bold, strike, underline, italic) =
                                (false, false, false, false, false);
                            rgb = base;
                        }
                    }
                }
                continue;
            }
            let mut idx = ascii_index(c);
            if random && let Some(k) = idx {
                loop {
                    let r = self.random.borrow_mut().next_int_bounded(256) as usize;
                    if self.char_width[k] as i32 == self.char_width[r] as i32 {
                        idx = Some(r);
                        break;
                    }
                }
            }
            let ascii = idx.filter(|_| !self.unicode);
            let off = if ascii.is_some() {
                self.offset_bold
            } else {
                0.5
            };
            let shift = (c == '\0' || ascii.is_none()) && shadow;
            l.sink_set_color(rgb[0], rgb[1], rgb[2], alpha);
            if shift {
                pos_x -= off;
                pos_y -= off;
            }
            let mut adv = self.render_char(l, ascii, c, italic, pos_x, pos_y);
            if shift {
                pos_x += off;
                pos_y += off;
            }
            if bold {
                let (bx, by) = if shift {
                    (pos_x + off - off, pos_y - off)
                } else {
                    (pos_x + off, pos_y)
                };
                self.render_char(l, ascii, c, italic, bx, by);
                adv += off;
            }
            if strike || underline {
                let a = ((alpha * 255.0) as u32) << 24;
                let k = |v: f32| (v * 255.0) as u32;
                let argb = a | k(rgb[0]) << 16 | k(rgb[1]) << 8 | k(rgb[2]);
                let fh = self.font_height as f32;
                if strike {
                    let sy = pos_y + (self.font_height / 2) as f32;
                    l.sink_rect(pos_x, sy - 1.0, pos_x + adv, sy, argb);
                }
                if underline {
                    l.sink_rect(pos_x - 1.0, pos_y + fh - 1.0, pos_x + adv, pos_y + fh, argb);
                }
            }
            pos_x += adv;
        }
        l.sink_set_color(saved[0], saved[1], saved[2], saved[3]);
        l.sink_bind(TextureId::WHITE);
        pos_x as i32
    }

    fn render_char<S: GlyphSink>(
        &self,
        l: &mut S,
        ascii: Option<usize>,
        c: char,
        italic: bool,
        x: f32,
        y: f32,
    ) -> f32 {
        if c == ' ' {
            return if self.unicode {
                4.0
            } else {
                self.char_width[32]
            };
        }
        let sk = if italic { 1.0 } else { 0.0 };
        if let Some(i) = ascii {
            let u = (i % 16 * 8) as f32;
            let v = (i / 16 * 8) as f32;
            let w = 7.99f32;
            l.sink_bind(self.ascii_texture);
            l.sink_quad(
                [
                    [x + sk, y],
                    [x - sk, y + 7.99],
                    [x + w - 1.0 - sk, y + 7.99],
                    [x + w - 1.0 + sk, y],
                ],
                [
                    [u / 128.0, v / 128.0],
                    [u / 128.0, (v + 7.99) / 128.0],
                    [(u + w - 1.0) / 128.0, (v + 7.99) / 128.0],
                    [(u + w - 1.0) / 128.0, v / 128.0],
                ],
            );
            return self.char_width[i];
        }
        let code = c as usize;
        let g = self.glyph_width.get(code).copied().unwrap_or(0);
        if g == 0 {
            return 0.0;
        }
        let start = ((g >> 4) & 15) as f32;
        let end = (g & 15) as f32 + 1.0;
        let page = self.pages.borrow()[code / 256];
        if page.is_none() {
            let mut r = self.requested.borrow_mut();
            if !r.contains(&(code / 256)) {
                r.push(code / 256);
            }
        }
        if let Some(tex) = page {
            let u = ((code % 16) * 16) as f32 + start;
            let v = ((code & 255) / 16 * 16) as f32;
            let w = end - start - 0.02;
            l.sink_bind(tex);
            l.sink_quad(
                [
                    [x + sk, y],
                    [x - sk, y + 7.99],
                    [x + w / 2.0 - sk, y + 7.99],
                    [x + w / 2.0 + sk, y],
                ],
                [
                    [u / 256.0, v / 256.0],
                    [u / 256.0, (v + 15.98) / 256.0],
                    [(u + w) / 256.0, (v + 15.98) / 256.0],
                    [(u + w) / 256.0, v / 256.0],
                ],
            );
        }
        (end - start) / 2.0 + 1.0
    }

    /// Pages drawn without a texture since the last call.
    pub fn take_requested_pages(&self) -> Vec<usize> {
        std::mem::take(&mut *self.requested.borrow_mut())
    }

    pub fn set_page(&self, page: usize, tex: TextureId) {
        if let Some(slot) = self.pages.borrow_mut().get_mut(page) {
            *slot = Some(tex);
        }
    }

    /// `listFormattedStringToWidth`: word-wrap into lines.
    pub fn wrap(&self, text: &str, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let candidate = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if self.string_width(&candidate) > width && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                    line = word.to_string();
                } else {
                    line = candidate;
                }
            }
            lines.push(line);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load() -> Option<VanillaFont> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../Tellinq-CB-1.7.10/src/main/resources/assets/minecraft");
        let img = image::open(root.join("textures/font/ascii.png"))
            .ok()?
            .to_rgba8();
        let sizes = std::fs::read(root.join("font/glyph_sizes.bin")).ok()?;
        Some(VanillaFont::new(
            img.as_raw(),
            img.width(),
            img.height(),
            &sizes,
            false,
        ))
    }

    #[test]
    fn ascii_table_has_256_cells() {
        assert_eq!(ASCII_CHARS.chars().count(), 256);
        assert_eq!(ascii_index('A'), Some(65));
        assert_eq!(ascii_index(' '), Some(32));
    }

    #[test]
    fn ascii_index_is_index_of() {
        let index_of = |c: char| ASCII_CHARS.chars().position(|x| x == c);
        for c in (0..0x3000)
            .filter_map(char::from_u32)
            .chain(['\u{4e00}', '\u{1f600}'])
        {
            assert_eq!(ascii_index(c), index_of(c), "{c:?}");
        }
        assert_eq!(ascii_index('\0'), Some(25), "the first NUL");
    }

    #[test]
    fn vanilla_widths() {
        let Some(f) = load() else { return };
        // The well-known vanilla metrics: space 4, 'i' 2, 'l' 3, 't' 4, 'A' 6.
        assert_eq!(f.char_width(' '), 4);
        assert_eq!(f.char_width('i'), 2);
        assert_eq!(f.char_width('l'), 3);
        assert_eq!(f.char_width('t'), 4);
        assert_eq!(f.char_width('A'), 6);
        assert_eq!(f.string_width("Singleplayer"), 62); // 6+2+6+6+3+6+6+3+6+6+6+6
        // Formatting codes are zero width; bold adds one per glyph.
        assert_eq!(f.string_width("\u{a7}cAB"), 12);
        assert_eq!(f.string_width("\u{a7}lAB"), 14);
    }

    #[test]
    fn unicode_glyphs_use_glyph_sizes() {
        let Some(f) = load() else { return };
        // A CJK character is not in ascii.png; it comes from page 0x4E.
        assert!(f.char_width('\u{4e00}') > 0);
        assert_eq!(f.pages_needed("a\u{4e00}"), vec![0x4e]);
    }

    #[test]
    fn trimming_respects_width() {
        let Some(f) = load() else { return };
        let t = f.trim_to_width("Hello world", 20, false);
        assert!(f.string_width(&t) <= 20);
        let r = f.trim_to_width("Hello world", 20, true);
        assert!("Hello world".ends_with(&r));
    }

    #[test]
    fn drawing_advances_like_the_width() {
        let Some(f) = load() else { return };
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        let end = f.draw(&mut l, "Options...", 10.0, 0.0, 0xFFFFFF);
        assert_eq!(end, 10 + f.string_width("Options..."));
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        f.draw_with_shadow(&mut l, "A", 0.0, 0.0, 0xFFFFFF);
        assert_eq!(l.vertices[0].color & 0xFF, 0x3F, "shadow is a quarter");
    }
}
