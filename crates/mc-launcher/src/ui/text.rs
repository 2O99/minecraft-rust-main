//! Text in CheatBreaker's TrueType fonts (Raleway, Ubuntu, Roboto),
//! rasterised by fontdue and kept per glyph and size.

use super::canvas::{Canvas, Color};
use std::collections::HashMap;
use std::rc::Rc;

/// The faces the launcher uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(dead_code)] // Title and Light: loaded, not used by the current screens.
pub enum Face {
    /// Raleway Black, for the title.
    Title,
    /// Ubuntu Bold.
    Bold,
    /// Ubuntu Medium.
    Medium,
    /// Roboto Regular.
    Regular,
    /// Roboto Light.
    Light,
}

/// The fonts' files, in [`Face`] order, under the resources.
pub const FILES: [&str; 5] = [
    "assets/minecraft/client/font/Raleway-Black.ttf",
    "assets/minecraft/client/font/Ubuntu-B.ttf",
    "assets/minecraft/client/font/Ubuntu-M.ttf",
    "assets/minecraft/client/font/Roboto-Regular.ttf",
    "assets/minecraft/client/font/Roboto-Light.ttf",
];

struct Glyph {
    xmin: i32,
    ymin: i32,
    w: usize,
    h: usize,
    advance: f32,
    coverage: Vec<u8>,
}

pub struct Fonts {
    faces: Vec<fontdue::Font>,
    cache: HashMap<(Face, char, u32), Rc<Glyph>>,
}

impl Fonts {
    /// The five faces' bytes, in [`Face`] order.
    pub fn new(files: Vec<Vec<u8>>) -> Result<Fonts, String> {
        let faces = files
            .into_iter()
            .map(|bytes| fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        if faces.len() != FILES.len() {
            return Err("missing fonts".into());
        }
        Ok(Fonts {
            faces,
            cache: HashMap::new(),
        })
    }

    fn glyph(&mut self, face: Face, c: char, px: f32) -> Rc<Glyph> {
        let key = (face, c, (px * 16.0).round() as u32);
        if let Some(g) = self.cache.get(&key) {
            return g.clone();
        }
        let (m, coverage) = self.faces[face as usize].rasterize(c, px);
        let g = Rc::new(Glyph {
            xmin: m.xmin,
            ymin: m.ymin,
            w: m.width,
            h: m.height,
            advance: m.advance_width,
            coverage,
        });
        self.cache.insert(key, g.clone());
        g
    }

    fn kern(&self, face: Face, a: char, b: char, px: f32) -> f32 {
        self.faces[face as usize]
            .horizontal_kern(a, b, px)
            .unwrap_or(0.0)
    }

    /// How wide `text` is, `spacing` added between letters.
    pub fn width(&mut self, face: Face, px: f32, text: &str, spacing: f32) -> f32 {
        let mut x = 0.0;
        let mut prev: Option<char> = None;
        for c in text.chars() {
            if let Some(p) = prev {
                x += self.kern(face, p, c, px) + spacing;
            }
            x += self.glyph(face, c, px).advance;
            prev = Some(c);
        }
        x
    }

    /// The height of a capital letter.
    pub fn cap_height(&mut self, face: Face, px: f32) -> f32 {
        self.glyph(face, 'H', px).h as f32
    }

    /// Draw `text` from `x` on the line `baseline`; the pen's end.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        face: Face,
        px: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        spacing: f32,
    ) -> f32 {
        let mut pen = x;
        let mut prev: Option<char> = None;
        for c in text.chars() {
            if let Some(p) = prev {
                pen += self.kern(face, p, c, px) + spacing;
            }
            let g = self.glyph(face, c, px);
            if g.w > 0 && g.h > 0 {
                let gx = (pen + g.xmin as f32).round() as i32;
                let gy = (baseline - g.h as f32 - g.ymin as f32).round() as i32;
                canvas.mask(gx, gy, g.w, g.h, &g.coverage, color);
            }
            pen += g.advance;
            prev = Some(c);
        }
        pen
    }

    /// Draw `text` centred on (`cx`, `cy`), centring its capitals.
    #[allow(clippy::too_many_arguments)]
    pub fn centered(
        &mut self,
        canvas: &mut Canvas,
        face: Face,
        px: f32,
        cx: f32,
        cy: f32,
        text: &str,
        color: Color,
        spacing: f32,
    ) {
        let w = self.width(face, px, text, spacing);
        let cap = self.cap_height(face, px);
        self.draw(
            canvas,
            face,
            px,
            (cx - w * 0.5).round(),
            (cy + cap * 0.5).round(),
            text,
            color,
            spacing,
        );
    }

    /// `text`, cut short with "…" to fit in `max`.
    pub fn fit(&mut self, face: Face, px: f32, text: &str, max: f32) -> String {
        if self.width(face, px, text, 0.0) <= max {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        for keep in (0..chars.len()).rev() {
            let s: String = chars[..keep].iter().collect::<String>() + "…";
            if self.width(face, px, &s, 0.0) <= max {
                return s;
            }
        }
        "…".into()
    }
}
