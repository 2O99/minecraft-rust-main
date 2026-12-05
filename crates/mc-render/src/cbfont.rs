//! CheatBreaker's TrueType font renderer (`CBFont` + `CBFontRenderer`).
//!
//! The Java client rasterises the first 256 characters of a TTF with
//! `java.awt` into a 1048-pixel-wide sheet, laid out left to right in cells
//! `advance + 8` wide, and draws them at half scale. Widths are reported in
//! half units. This port rasterises with `fontdue` and keeps the layout,
//! metrics and drawing rules (colour codes, shadow, the −1/×2/−3 offsets).
//!
//! AWT's `deriveFont(BOLD/ITALIC)` on a font with only one face synthesises
//! the style; the bold, italic and bold-italic sheets here are synthesised
//! the same way (horizontal emboldening and a shear).

use crate::gui::{DrawList, TextureId};

/// Width of the glyph sheet (`CBFont.imgSize`).
pub const SHEET: u32 = 1048;

/// `CharData`: a glyph cell in the sheet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CharData {
    pub width: i32,
    pub height: i32,
    pub stored_x: i32,
    pub stored_y: i32,
}

/// Glyph style; indexes [`CbFont::sheets`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Regular = 0,
    Bold = 1,
    Italic = 2,
    BoldItalic = 3,
}

/// One rasterised glyph sheet: RGBA8 (white, coverage in alpha).
#[derive(Debug, Clone)]
pub struct Sheet {
    pub chars: [CharData; 256],
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A TTF loaded at one size, with its four style sheets.
pub struct CbFont {
    pub size: f32,
    pub sheets: Vec<Sheet>,
    font_height: i32,
    char_offset: i32,
    /// GPU textures for the sheets, filled in by the caller after upload.
    pub textures: [TextureId; 4],
    color_codes: [u32; 32],
}

/// `setupMinecraftColorCodes`: the 16 colours and their shadows.
pub fn color_codes() -> [u32; 32] {
    let mut out = [0u32; 32];
    for (i, slot) in out.iter_mut().enumerate() {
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
        *slot = (r & 255) << 16 | (g & 255) << 8 | (b & 255);
    }
    out
}

#[derive(Debug, thiserror::Error)]
pub enum FontError {
    #[error("invalid font: {0}")]
    Parse(&'static str),
}

/// AWT `FontDesignMetrics.getAscent`: `(int)(0.95 + ascent)`.
fn awt_ascent(ascent: f32) -> i32 {
    (0.95 + ascent) as i32
}

fn build_sheet(font: &fontdue::Font, size: f32, style: Style) -> (Sheet, i32) {
    let lm = font
        .horizontal_line_metrics(size)
        .unwrap_or(fontdue::LineMetrics {
            ascent: size,
            descent: 0.0,
            line_gap: 0.0,
            new_line_size: size,
        });
    let ascent = lm.ascent;
    let descent = -lm.descent;
    let leading = lm.line_gap;
    // Rectangle2D.getBounds() of the logical bounds (0, -ascent, adv, a+d+l).
    let cell_h = ((-ascent + ascent + descent + leading).ceil() - (-ascent).floor()) as i32;
    let bold = matches!(style, Style::Bold | Style::BoldItalic);
    let italic = matches!(style, Style::Italic | Style::BoldItalic);
    let embolden = if bold {
        (size / 24.0).max(1.0).round() as i32
    } else {
        0
    };
    let baseline = awt_ascent(ascent);

    let mut chars = [CharData::default(); 256];
    let mut glyphs = Vec::with_capacity(256);
    let (mut row_h, mut x, mut y) = (0i32, 0i32, 1i32);
    let mut font_height = -1;
    for (i, cd) in chars.iter_mut().enumerate() {
        let c = char::from_u32(i as u32).unwrap_or('\0');
        let visible = !c.is_control();
        let adv = if visible {
            font.metrics(c, size).advance_width + embolden as f32
        } else {
            0.0
        };
        cd.width = adv.ceil() as i32 + 8;
        cd.height = cell_h;
        if x + cd.width >= SHEET as i32 {
            x = 0;
            y += row_h;
            row_h = 0;
        }
        row_h = row_h.max(cd.height);
        cd.stored_x = x;
        cd.stored_y = y;
        font_height = font_height.max(cd.height);
        if visible {
            glyphs.push((c, x + 2, y + baseline, (x, y, cd.width, cd.height)));
        }
        x += cd.width;
    }
    let height = (y + row_h + 1).max(1) as u32;
    let mut alpha = vec![0u8; (SHEET * height) as usize];
    let shear = if italic { 0.2 } else { 0.0 };
    for (c, ox, base, (cx, cy, cw, ch)) in glyphs {
        let (m, bitmap) = font.rasterize(c, size);
        let left = ox + m.xmin;
        let top = base - m.ymin - m.height as i32;
        for gy in 0..m.height as i32 {
            // Synthetic oblique: shift rows by their height above the baseline.
            let dx = ((base - (top + gy)) as f32 * shear).round() as i32;
            for gx in 0..m.width as i32 {
                let a = bitmap[(gy * m.width as i32 + gx) as usize];
                if a == 0 {
                    continue;
                }
                for e in 0..=embolden {
                    let px = left + gx + dx + e;
                    let py = top + gy;
                    // Only inside the glyph's own cell: a glyph taller than
                    // the font (an accented capital) would otherwise leave
                    // dots at the bottom of the cell above it.
                    let inside = px >= cx && px < cx + cw && py >= cy && py < cy + ch;
                    if inside && (px as u32) < SHEET && (py as u32) < height {
                        let p = &mut alpha[(py as u32 * SHEET + px as u32) as usize];
                        *p = (*p).max(a);
                    }
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(alpha.len() * 4);
    for a in alpha {
        rgba.extend_from_slice(&[255, 255, 255, a]);
    }
    (
        Sheet {
            chars,
            width: SHEET,
            height,
            rgba,
        },
        font_height,
    )
}

impl CbFont {
    /// `new CBFontRenderer(resource, size)` from TTF bytes.
    pub fn new(ttf: &[u8], size: f32) -> Result<Self, FontError> {
        let font = fontdue::Font::from_bytes(
            ttf,
            fontdue::FontSettings {
                scale: size,
                ..Default::default()
            },
        )
        .map_err(FontError::Parse)?;
        let mut sheets = Vec::with_capacity(4);
        let mut font_height = -1;
        for style in [
            Style::Regular,
            Style::Bold,
            Style::Italic,
            Style::BoldItalic,
        ] {
            let (sheet, h) = build_sheet(&font, size, style);
            if style == Style::Regular {
                font_height = h;
            }
            sheets.push(sheet);
        }
        Ok(CbFont {
            size,
            sheets,
            font_height,
            char_offset: 0,
            textures: [TextureId::WHITE; 4],
            color_codes: color_codes(),
        })
    }

    /// `CBFont.getHeight`.
    pub fn height(&self) -> i32 {
        (self.font_height - 8) / 2
    }

    fn chars(&self, style: Style) -> &[CharData; 256] {
        &self.sheets[style as usize].chars
    }

    /// `CBFontRenderer.getStringWidth` (half units, integer-divided).
    pub fn string_width(&self, text: &str) -> i32 {
        let chars = self.chars(Style::Regular);
        let mut w = 0;
        let mut it = text.chars();
        while let Some(c) = it.next() {
            if c == '\u{a7}' {
                // `indexOf` is called with the '§' itself, so every code
                // resets the style; the next character is skipped.
                it.next();
                continue;
            }
            let i = c as u32;
            if i < 256 {
                w += chars[i as usize].width - 8 + self.char_offset;
            }
        }
        w / 2
    }

    /// `drawString(text, x, y, color)`; returns the end x.
    pub fn draw(&self, list: &mut DrawList, text: &str, x: f32, y: f32, color: u32) -> f32 {
        self.draw_impl(list, text, x as f64, y as f64, color, false)
    }

    /// `drawCenteredString`.
    pub fn draw_centered(
        &self,
        list: &mut DrawList,
        text: &str,
        x: f32,
        y: f32,
        color: u32,
    ) -> f32 {
        self.draw(
            list,
            text,
            x - (self.string_width(text) / 2) as f32,
            y,
            color,
        )
    }

    /// `drawStringWithShadow`: the shadow at +1, +1 then the text.
    pub fn draw_with_shadow(
        &self,
        list: &mut DrawList,
        text: &str,
        x: f32,
        y: f32,
        color: u32,
    ) -> f32 {
        let s = self.draw_impl(list, text, x as f64 + 1.0, y as f64 + 1.0, color, true);
        s.max(self.draw_impl(list, text, x as f64, y as f64, color, false))
    }

    /// `drawCenteredStringWithShadow(text, x, y, color)`.
    pub fn draw_centered_with_shadow(
        &self,
        list: &mut DrawList,
        text: &str,
        x: f32,
        y: f32,
        color: u32,
    ) -> f32 {
        let x = x - (self.string_width(text) / 2) as f32;
        self.draw_impl(list, text, x as f64 + 1.0, y as f64 + 1.0, color, true);
        self.draw(list, text, x, y, color)
    }

    fn draw_impl(
        &self,
        list: &mut DrawList,
        text: &str,
        x: f64,
        y: f64,
        color: u32,
        shadow: bool,
    ) -> f32 {
        let mut x = x - 1.0;
        let mut color = color;
        if color == 0x20FF_FFFF {
            color = 0xFF_FFFF;
        }
        if color & 0xFC00_0000 == 0 {
            color |= 0xFF00_0000;
        }
        if shadow {
            color = (color & 0xFC_FCFC) >> 2 | (color & 0xFF00_0000);
        }
        let alpha = ((color >> 24) & 255) as f32 / 255.0;
        let rgb = |c: u32| {
            [
                ((c >> 16) & 255) as f32 / 255.0,
                ((c >> 8) & 255) as f32 / 255.0,
                (c & 255) as f32 / 255.0,
            ]
        };
        x *= 2.0;
        let y = (y - 3.0) * 2.0;
        let saved_color = list.color();
        list.push();
        list.scale(0.5, 0.5, 0.5);
        let mut cur = rgb(color);
        list.set_color(cur[0], cur[1], cur[2], alpha);
        let (mut bold, mut italic, mut strike, mut underline) = (false, false, false, false);
        let mut style = Style::Regular;
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\u{a7}' {
                let code = chars
                    .get(i + 1)
                    .and_then(|n| "0123456789abcdefklmnor".find(*n))
                    .map(|p| p as i32)
                    .unwrap_or(-1);
                if code < 16 {
                    (bold, italic, strike, underline) = (false, false, false, false);
                    style = Style::Regular;
                    let mut idx = if (0..=15).contains(&code) { code } else { 15 };
                    if shadow {
                        idx += 16;
                    }
                    cur = rgb(self.color_codes[idx as usize]);
                    list.set_color(cur[0], cur[1], cur[2], alpha);
                } else if code == 17 {
                    bold = true;
                    style = if italic {
                        Style::BoldItalic
                    } else {
                        Style::Bold
                    };
                } else if code == 18 {
                    strike = true;
                } else if code == 19 {
                    underline = true;
                } else if code == 20 {
                    italic = true;
                    style = if bold {
                        Style::BoldItalic
                    } else {
                        Style::Italic
                    };
                } else if code == 21 {
                    (bold, italic, strike, underline) = (false, false, false, false);
                    style = Style::Regular;
                    cur = rgb(color);
                    list.set_color(cur[0], cur[1], cur[2], alpha);
                }
                i += 2;
                continue;
            }
            i += 1;
            let ci = c as u32;
            if ci >= 256 {
                continue;
            }
            let sheet = &self.sheets[style as usize];
            let cd = sheet.chars[ci as usize];
            let (fx, fy) = (x as f32, y as f32 + 6.0);
            let (w, h) = (cd.width as f32, cd.height as f32);
            let u = cd.stored_x as f32 / SHEET as f32;
            let v = cd.stored_y as f32 / sheet.height as f32;
            let du = w / SHEET as f32;
            let dv = h / sheet.height as f32;
            list.bind(self.textures[style as usize]);
            list.quad(
                [[fx, fy + h], [fx + w, fy + h], [fx + w, fy], [fx, fy]],
                [[u, v + dv], [u + du, v + dv], [u + du, v], [u, v]],
                [[1.0; 4]; 4],
            );
            let line = |list: &mut DrawList, ly: f64| {
                let c = list.color();
                let a = ((c[3] * 255.0) as u32) << 24;
                let k = |v: f32| (v * 255.0) as u32;
                let argb = a | k(c[0]) << 16 | k(c[1]) << 8 | k(c[2]);
                list.rect(
                    x as f32,
                    ly as f32,
                    (x + cd.width as f64 - 8.0) as f32,
                    ly as f32 + 1.0,
                    argb,
                );
            };
            if strike {
                line(list, y + (cd.height / 2) as f64);
            }
            if underline {
                line(list, y + cd.height as f64 - 2.0);
            }
            x += (cd.width - 8 + self.char_offset) as f64;
        }
        list.pop();
        list.set_color(
            saved_color[0],
            saved_color[1],
            saved_color[2],
            saved_color[3],
        );
        (x / 2.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roboto() -> Option<Vec<u8>> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../Tellinq-CB-1.7.10/src/main/resources/assets/minecraft/client/font/Roboto-Regular.ttf");
        std::fs::read(p).ok()
    }

    #[test]
    fn colour_codes_match_vanilla() {
        let c = color_codes();
        assert_eq!(c[0], 0x000000);
        assert_eq!(c[6], 0xFFAA00, "gold");
        assert_eq!(c[15], 0xFFFFFF);
        assert_eq!(c[31], 0x3F3F3F);
        assert_eq!(c[12], 0xFF5555);
    }

    #[test]
    fn sheet_layout_follows_cbfont() {
        let Some(ttf) = roboto() else { return };
        let f = CbFont::new(&ttf, 24.0).unwrap();
        let s = &f.sheets[0];
        // Cells are laid out left to right starting at y = 1.
        assert_eq!(s.chars[0].stored_x, 0);
        assert_eq!(s.chars[0].stored_y, 1);
        for i in 1..256 {
            let (a, b) = (s.chars[i - 1], s.chars[i]);
            assert!(b.stored_x == a.stored_x + a.width || b.stored_x == 0);
            assert!(b.stored_x + b.width < SHEET as i32);
        }
        // Control characters are empty cells 8 wide.
        assert_eq!(s.chars[10].width, 8);
        assert!(f.height() > 0);
    }

    #[test]
    fn widths_are_half_units_and_skip_colour_codes() {
        let Some(ttf) = roboto() else { return };
        let f = CbFont::new(&ttf, 24.0).unwrap();
        let w = f.string_width("CheatBreaker");
        // Roboto at 24 px: roughly 140 px wide, i.e. ~70 half units.
        assert!((55..=85).contains(&w), "{w}");
        assert_eq!(f.string_width("\u{a7}cCheatBreaker"), w);
        assert_eq!(f.string_width(""), 0);
    }

    #[test]
    fn glyphs_have_coverage() {
        let Some(ttf) = roboto() else { return };
        let f = CbFont::new(&ttf, 13.0).unwrap();
        let s = &f.sheets[0];
        let a = s.chars['A' as usize];
        let mut any = false;
        for y in a.stored_y..a.stored_y + a.height {
            for x in a.stored_x..a.stored_x + a.width {
                any |= s.rgba[((y as u32 * SHEET + x as u32) * 4 + 3) as usize] > 0;
            }
        }
        assert!(any, "'A' is rasterised inside its cell");
    }

    #[test]
    fn drawing_returns_the_advance() {
        let Some(ttf) = roboto() else { return };
        let f = CbFont::new(&ttf, 13.0).unwrap();
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        let end = f.draw(&mut l, "SINGLEPLAYER", 10.0, 10.0, 0xFFFFFFFF);
        let expect = ((10.0 - 1.0) * 2.0
            + "SINGLEPLAYER"
                .chars()
                .map(|c| (f.sheets[0].chars[c as usize].width - 8) as f64)
                .sum::<f64>())
            / 2.0;
        assert!((end as f64 - expect).abs() < 1e-3);
        assert_eq!(l.vertices.len(), 12 * 6);
        // The shadow colour is a quarter of the text colour.
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        f.draw_with_shadow(&mut l, "A", 0.0, 0.0, 0xFFFFFFFF);
        assert_eq!(l.vertices[0].color & 0xFF, 0x3F);
        assert_eq!(l.vertices[6].color & 0xFF, 0xFF);
    }
}
