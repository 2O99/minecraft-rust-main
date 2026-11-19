//! A software canvas. The launcher's window is painted on the CPU into a
//! 32-bit buffer (`0x00RRGGBB`, what GDI takes) and copied to the screen.
//! Shapes are drawn from signed distances, so their edges are smooth.

use std::sync::OnceLock;

/// A colour with straight (not premultiplied) alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const WHITE: Color = Color::rgb(0xFFFFFF);

    pub const fn rgb(hex: u32) -> Color {
        Color::rgba(hex, 255)
    }

    pub const fn rgba(hex: u32, a: u8) -> Color {
        Color {
            r: (hex >> 16) as u8,
            g: (hex >> 8) as u8,
            b: hex as u8,
            a,
        }
    }

    /// The same colour with its alpha scaled by `f`.
    pub fn alpha(self, f: f32) -> Color {
        Color {
            a: (f32::from(self.a) * f).round().clamp(0.0, 255.0) as u8,
            ..self
        }
    }

    /// From `self` (t = 0) to `other` (t = 1).
    pub fn mix(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        let l = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Color {
            r: l(self.r, other.r),
            g: l(self.g, other.g),
            b: l(self.b, other.b),
            a: l(self.a, other.a),
        }
    }
}

/// A rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }

    /// Grown by `d` on every side (shrunk when negative).
    pub fn grow(&self, d: f32) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
}

/// How a shape is filled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// Top colour to bottom colour.
    Vertical(Color, Color),
}

impl Paint {
    fn at(&self, t: f32) -> Color {
        match *self {
            Paint::Solid(c) => c,
            Paint::Vertical(a, b) => a.mix(b, t),
        }
    }
}

/// An image, premultiplied RGBA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

fn premultiply(src: &image::RgbaImage) -> image::RgbaImage {
    let mut out = src.clone();
    for p in out.pixels_mut() {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * a + 127) / 255) as u8;
        }
    }
    out
}

impl Img {
    /// `src` scaled to `w` × `h`, smoothly (premultiplied first, so
    /// transparent edges do not darken).
    pub fn scaled(src: &image::RgbaImage, w: u32, h: u32) -> Img {
        let (w, h) = (w.max(1), h.max(1));
        let pre = premultiply(src);
        let out = if (w, h) == src.dimensions() {
            pre
        } else {
            image::imageops::resize(&pre, w, h, image::imageops::FilterType::CatmullRom)
        };
        Img {
            w: w as usize,
            h: h as usize,
            px: out
                .pixels()
                .map(|p| [p[0].min(p[3]), p[1].min(p[3]), p[2].min(p[3]), p[3]])
                .collect(),
        }
    }

    /// `src` scaled up in blocks, for pixel art.
    pub fn blocky(src: &image::RgbaImage, w: u32, h: u32) -> Img {
        let pre = premultiply(src);
        let out = image::imageops::resize(
            &pre,
            w.max(1),
            h.max(1),
            image::imageops::FilterType::Nearest,
        );
        Img {
            w: out.width() as usize,
            h: out.height() as usize,
            px: out.pixels().map(|p| p.0).collect(),
        }
    }
}

/// Coverage to alpha, a little heavier than linear so light text on a dark
/// ground does not look thin.
fn coverage_alpha() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0.0; 256];
        for (i, v) in t.iter_mut().enumerate() {
            *v = (i as f32 / 255.0).powf(0.82);
        }
        t
    })
}

/// `src` (straight colour, 0–255) over `dst` with alpha `a` (0–1).
#[inline]
fn over(dst: u32, r: f32, g: f32, b: f32, a: f32) -> u32 {
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let nr = dr + (r - dr) * a;
    let ng = dg + (g - dg) * a;
    let nb = db + (b - db) * a;
    ((nr + 0.5) as u32) << 16 | ((ng + 0.5) as u32) << 8 | (nb + 0.5) as u32
}

/// A premultiplied pixel (colour 0–255, alpha 0–1) over `dst`.
#[inline]
fn over_premultiplied(dst: u32, r: f32, g: f32, b: f32, a: f32) -> u32 {
    let k = 1.0 - a;
    let nr = r + ((dst >> 16) & 0xFF) as f32 * k;
    let ng = g + ((dst >> 8) & 0xFF) as f32 * k;
    let nb = b + (dst & 0xFF) as f32 * k;
    ((nr.min(255.0) + 0.5) as u32) << 16
        | ((ng.min(255.0) + 0.5) as u32) << 8
        | (nb.min(255.0) + 0.5) as u32
}

/// Signed distance from a point to a rounded rectangle's edge (negative
/// inside).
pub fn rounded_distance(px: f32, py: f32, r: &Rect, radius: f32) -> f32 {
    let hw = r.w * 0.5;
    let hh = r.h * 0.5;
    let radius = radius.min(hw).min(hh).max(0.0);
    let qx = (px - (r.x + hw)).abs() - (hw - radius);
    let qy = (py - (r.y + hh)).abs() - (hh - radius);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius
}

/// The window's pixels.
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        Canvas {
            w,
            h,
            px: vec![0; w * h],
        }
    }

    /// The pixel rows and columns a rectangle (grown by `pad`) touches.
    fn span(&self, r: &Rect, pad: f32) -> (usize, usize, usize, usize) {
        let clamp = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
        let x0 = clamp((r.x - pad).floor(), self.w);
        let y0 = clamp((r.y - pad).floor(), self.h);
        let x1 = clamp((r.right() + pad).ceil(), self.w);
        let y1 = clamp((r.bottom() + pad).ceil(), self.h);
        (x0, y0, x1.max(x0), y1.max(y0))
    }

    /// Fill a rounded rectangle.
    pub fn rounded(&mut self, r: Rect, radius: f32, paint: Paint) {
        let (x0, y0, x1, y1) = self.span(&r, 1.0);
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let c = paint.at((py - r.y) / r.h.max(1.0));
            if c.a == 0 {
                continue;
            }
            let (cr, cg, cb, ca) = (
                f32::from(c.r),
                f32::from(c.g),
                f32::from(c.b),
                f32::from(c.a) / 255.0,
            );
            let row = y * self.w;
            for x in x0..x1 {
                let d = rounded_distance(x as f32 + 0.5, py, &r, radius);
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let i = row + x;
                    self.px[i] = over(self.px[i], cr, cg, cb, ca * cover);
                }
            }
        }
    }

    pub fn fill(&mut self, r: Rect, radius: f32, c: Color) {
        self.rounded(r, radius, Paint::Solid(c));
    }

    /// A line `width` wide along the inside of a rounded rectangle's edge.
    pub fn stroke(&mut self, r: Rect, radius: f32, width: f32, c: Color) {
        let (x0, y0, x1, y1) = self.span(&r, 1.0);
        let (cr, cg, cb, ca) = (
            f32::from(c.r),
            f32::from(c.g),
            f32::from(c.b),
            f32::from(c.a) / 255.0,
        );
        let half = width * 0.5;
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let row = y * self.w;
            for x in x0..x1 {
                let d = rounded_distance(x as f32 + 0.5, py, &r, radius);
                let ring = (d + half).abs() - half;
                let cover = (0.5 - ring).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let i = row + x;
                    self.px[i] = over(self.px[i], cr, cg, cb, ca * cover);
                }
            }
        }
    }

    /// A soft shadow (or glow) the shape of a rounded rectangle.
    pub fn shadow(&mut self, r: Rect, radius: f32, blur: f32, c: Color) {
        let blur = blur.max(0.5);
        let (x0, y0, x1, y1) = self.span(&r, blur + 1.0);
        let (cr, cg, cb, ca) = (
            f32::from(c.r),
            f32::from(c.g),
            f32::from(c.b),
            f32::from(c.a) / 255.0,
        );
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let row = y * self.w;
            for x in x0..x1 {
                let d = rounded_distance(x as f32 + 0.5, py, &r, radius);
                let t = (d / blur * 0.5 + 0.5).clamp(0.0, 1.0);
                let cover = 1.0 - t * t * (3.0 - 2.0 * t);
                if cover > 0.002 {
                    let i = row + x;
                    self.px[i] = over(self.px[i], cr, cg, cb, ca * cover);
                }
            }
        }
    }

    /// A line with round ends.
    pub fn line(&mut self, ax: f32, ay: f32, bx: f32, by: f32, width: f32, c: Color) {
        let bounds = Rect::new(ax.min(bx), ay.min(by), (bx - ax).abs(), (by - ay).abs());
        let (x0, y0, x1, y1) = self.span(&bounds, width + 1.0);
        let (cr, cg, cb, ca) = (
            f32::from(c.r),
            f32::from(c.g),
            f32::from(c.b),
            f32::from(c.a) / 255.0,
        );
        let (ux, uy) = (bx - ax, by - ay);
        let len2 = (ux * ux + uy * uy).max(1e-6);
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let row = y * self.w;
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5 - ax, py - ay);
                let h = ((px * ux + py * uy) / len2).clamp(0.0, 1.0);
                let (dx, dy) = (px - ux * h, py - uy * h);
                let d = (dx * dx + dy * dy).sqrt() - width * 0.5;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let i = row + x;
                    self.px[i] = over(self.px[i], cr, cg, cb, ca * cover);
                }
            }
        }
    }

    /// Part of a circle's outline, with round ends: from `start` (radians,
    /// clockwise from the right) through `sweep`.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        width: f32,
        start: f32,
        sweep: f32,
        c: Color,
    ) {
        let tau = std::f32::consts::TAU;
        let bounds = Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
        let (x0, y0, x1, y1) = self.span(&bounds, width + 1.0);
        let (cr, cg, cb, ca) = (
            f32::from(c.r),
            f32::from(c.g),
            f32::from(c.b),
            f32::from(c.a) / 255.0,
        );
        let half = width * 0.5;
        let start = start.rem_euclid(tau);
        let end = start + sweep;
        let ends = [
            (cx + radius * start.cos(), cy + radius * start.sin()),
            (cx + radius * end.cos(), cy + radius * end.sin()),
        ];
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            let row = y * self.w;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let (dx, dy) = (px - cx, py - cy);
                let along = (dy.atan2(dx) - start).rem_euclid(tau);
                let d = if along <= sweep {
                    ((dx * dx + dy * dy).sqrt() - radius).abs() - half
                } else {
                    ends.iter()
                        .map(|(ex, ey)| ((px - ex).powi(2) + (py - ey).powi(2)).sqrt())
                        .fold(f32::MAX, f32::min)
                        - half
                };
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let i = row + x;
                    self.px[i] = over(self.px[i], cr, cg, cb, ca * cover);
                }
            }
        }
    }

    /// Draw an image with its top left at (`x`, `y`), clipped to a rounded
    /// rectangle of its own size when `radius` is above zero.
    pub fn image(&mut self, img: &Img, x: f32, y: f32, radius: f32, alpha: f32) {
        let (ox, oy) = (x.round() as i64, y.round() as i64);
        let frame = Rect::new(ox as f32, oy as f32, img.w as f32, img.h as f32);
        for j in 0..img.h {
            let ty = oy + j as i64;
            if ty < 0 || ty >= self.h as i64 {
                continue;
            }
            for i in 0..img.w {
                let tx = ox + i as i64;
                if tx < 0 || tx >= self.w as i64 {
                    continue;
                }
                let p = img.px[j * img.w + i];
                if p[3] == 0 {
                    continue;
                }
                let mut k = alpha;
                if radius > 0.0 {
                    let d = rounded_distance(tx as f32 + 0.5, ty as f32 + 0.5, &frame, radius);
                    k *= (0.5 - d).clamp(0.0, 1.0);
                    if k <= 0.0 {
                        continue;
                    }
                }
                let idx = ty as usize * self.w + tx as usize;
                self.px[idx] = over_premultiplied(
                    self.px[idx],
                    f32::from(p[0]) * k,
                    f32::from(p[1]) * k,
                    f32::from(p[2]) * k,
                    f32::from(p[3]) / 255.0 * k,
                );
            }
        }
    }

    /// Draw an image's shape (its alpha) in one colour.
    pub fn tinted(&mut self, img: &Img, x: f32, y: f32, c: Color) {
        let (ox, oy) = (x.round() as i64, y.round() as i64);
        let (cr, cg, cb, ca) = (
            f32::from(c.r),
            f32::from(c.g),
            f32::from(c.b),
            f32::from(c.a) / 255.0,
        );
        for j in 0..img.h {
            let ty = oy + j as i64;
            if ty < 0 || ty >= self.h as i64 {
                continue;
            }
            for i in 0..img.w {
                let tx = ox + i as i64;
                let a = img.px[j * img.w + i][3];
                if tx < 0 || tx >= self.w as i64 || a == 0 {
                    continue;
                }
                let idx = ty as usize * self.w + tx as usize;
                self.px[idx] = over(self.px[idx], cr, cg, cb, ca * f32::from(a) / 255.0);
            }
        }
    }

    /// Coverage (a glyph) in a colour, top left at (`x`, `y`).
    pub fn mask(&mut self, x: i32, y: i32, w: usize, h: usize, coverage: &[u8], c: Color) {
        let table = coverage_alpha();
        let (cr, cg, cb, ca) = (
            f32::from(c.r),
            f32::from(c.g),
            f32::from(c.b),
            f32::from(c.a) / 255.0,
        );
        for j in 0..h {
            let ty = y + j as i32;
            if ty < 0 || ty >= self.h as i32 {
                continue;
            }
            for i in 0..w {
                let tx = x + i as i32;
                let v = coverage[j * w + i];
                if v == 0 || tx < 0 || tx >= self.w as i32 {
                    continue;
                }
                let idx = ty as usize * self.w + tx as usize;
                self.px[idx] = over(self.px[idx], cr, cg, cb, ca * table[v as usize]);
            }
        }
    }

    /// Lay a colour over everything.
    pub fn wash(&mut self, c: Color) {
        let (cr, cg, cb, ca) = (
            f32::from(c.r),
            f32::from(c.g),
            f32::from(c.b),
            f32::from(c.a) / 255.0,
        );
        for p in &mut self.px {
            *p = over(*p, cr, cg, cb, ca);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filled_square_covers_its_pixels_and_no_others() {
        let mut c = Canvas::new(10, 10);
        c.fill(Rect::new(2.0, 2.0, 4.0, 4.0), 0.0, Color::rgb(0xFF0000));
        assert_eq!(c.px[3 * 10 + 3], 0xFF0000);
        assert_eq!(c.px[5 * 10 + 5], 0xFF0000);
        assert_eq!(c.px[10 + 1], 0);
        assert_eq!(c.px[6 * 10 + 6], 0);
    }

    #[test]
    fn half_alpha_mixes_halfway() {
        let mut c = Canvas::new(1, 1);
        c.px[0] = 0x000000;
        c.wash(Color::rgba(0xFFFFFF, 128));
        let v = c.px[0] & 0xFF;
        assert!((127..=129).contains(&v), "{v:x}");
    }

    #[test]
    fn rounded_corners_leave_the_corner_pixel_out() {
        let mut c = Canvas::new(20, 20);
        c.fill(Rect::new(0.0, 0.0, 20.0, 20.0), 8.0, Color::WHITE);
        assert_eq!(c.px[0], 0, "the corner");
        assert_eq!(c.px[10 * 20 + 10], 0xFFFFFF, "the middle");
    }
}
