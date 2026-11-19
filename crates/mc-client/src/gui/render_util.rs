//! CheatBreaker's `RenderUtil` drawing helpers.

use mc_render::{DrawList, TextureId};

/// `renderIcon(texture, size, x, y)`: the whole texture in a
/// `2·size × 2·size` square.
pub fn render_icon(list: &mut DrawList, tex: TextureId, size: f32, x: f32, y: f32) {
    list.bind(tex);
    list.textured(x, y, size * 2.0, size * 2.0, 0.0, 0.0, 1.0, 1.0);
    list.bind(TextureId::WHITE);
}

/// `renderIcon(texture, x, y, width, height)`.
pub fn render_icon_rect(list: &mut DrawList, tex: TextureId, x: f32, y: f32, w: f32, h: f32) {
    list.bind(tex);
    list.textured(x, y, w, h, 0.0, 0.0, 1.0, 1.0);
    list.bind(TextureId::WHITE);
}

/// `drawHorizontalLine(x1, x2, y, color)`.
pub fn horizontal_line(list: &mut DrawList, x1: f32, x2: f32, y: f32, color: u32) {
    let (a, b) = if x2 < x1 { (x2, x1) } else { (x1, x2) };
    list.rect(a, y, b + 1.0, y + 1.0, color);
}

/// `drawVerticalLine(x, y1, y2, color)`.
pub fn vertical_line(list: &mut DrawList, x: f32, y1: f32, y2: f32, color: u32) {
    let (a, b) = if y2 < y1 { (y2, y1) } else { (y1, y2) };
    list.rect(x, a + 1.0, x + 1.0, b, color);
}

/// `drawGradientRectWithOutline`: a gradient body with a 1-px (half-unit)
/// outline and clipped corners.
#[allow(clippy::too_many_arguments)] // mirrors the Java signature
pub fn gradient_rect_with_outline(
    list: &mut DrawList,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    outline: u32,
    start: u32,
    end: u32,
) {
    list.push();
    list.scale(0.5, 0.5, 0.5);
    let (l, t, r, b) = (left * 2.0, top * 2.0, right * 2.0, bottom * 2.0);
    list.gradient_rect(l + 1.0, t + 1.0, r - 1.0, b - 1.0, start, end);
    vertical_line(list, l, t + 1.0, b - 2.0, outline);
    vertical_line(list, r - 1.0, t + 1.0, b - 2.0, outline);
    horizontal_line(list, l + 2.0, r - 3.0, t, outline);
    horizontal_line(list, l + 2.0, r - 3.0, b - 1.0, outline);
    horizontal_line(list, l + 1.0, l + 1.0, t + 1.0, outline);
    horizontal_line(list, r - 2.0, r - 2.0, t + 1.0, outline);
    horizontal_line(list, r - 2.0, r - 2.0, b - 2.0, outline);
    horizontal_line(list, l + 1.0, l + 1.0, b - 2.0, outline);
    list.pop();
}

/// `drawRectWithOutline`: like the gradient version with a flat body.
pub fn rect_with_outline(
    list: &mut DrawList,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    outline: u32,
    body: u32,
) {
    gradient_rect_with_outline(list, left, top, right, bottom, outline, body, body);
}

/// `drawRoundedRect(x1, y1, x2, y2, radius, color)`: a `GL_POLYGON` of four
/// quarter circles in 3° steps, drawn at half scale.
pub fn rounded_rect(
    list: &mut DrawList,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    radius: f64,
    color: u32,
) {
    let (d, d2, d3, d4, r) = (x1 * 2.0, y1 * 2.0, x2 * 2.0, y2 * 2.0, radius);
    let mut pts = Vec::with_capacity(4 * 31);
    let rad = |deg: i32| deg as f64 * std::f64::consts::PI / 180.0;
    for n in (0..=90).step_by(3) {
        pts.push([d + r + rad(n).sin() * -r, d2 + r + rad(n).cos() * -r]);
    }
    for n in (90..=180).step_by(3) {
        pts.push([d + r + rad(n).sin() * -r, d4 - r + rad(n).cos() * -r]);
    }
    for n in (0..=90).step_by(3) {
        pts.push([d3 - r + rad(n).sin() * r, d4 - r + rad(n).cos() * r]);
    }
    for n in (90..=180).step_by(3) {
        pts.push([d3 - r + rad(n).sin() * r, d2 + r + rad(n).cos() * r]);
    }
    let pts: Vec<[f32; 2]> = pts
        .into_iter()
        .map(|p| [p[0] as f32, p[1] as f32])
        .collect();
    let saved = list.color();
    let c = mc_render::argb(color);
    list.push();
    list.scale(0.5, 0.5, 0.5);
    list.bind(TextureId::WHITE);
    list.set_color(c[0], c[1], c[2], c[3]);
    list.polygon(&pts);
    list.pop();
    list.set_color(saved[0], saved[1], saved[2], saved[3]);
}

/// `Gui.drawBoxWithOutLine`.
#[allow(clippy::too_many_arguments)]
pub fn box_with_outline(
    list: &mut DrawList,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    t: f32,
    outline: u32,
    body: u32,
) {
    list.rect(x1, y1, x2, y2, body);
    list.rect(x1 - t, y1 - t, x1, y2 + t, outline);
    list.rect(x2, y1 - t, x2 + t, y2 + t, outline);
    list.rect(x1, y1 - t, x2, y1, outline);
    list.rect(x1, y2, x2, y2 + t, outline);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_is_twice_its_size() {
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        render_icon(&mut l, TextureId(5), 10.0, 8.0, 6.0);
        let xs: Vec<f32> = l.vertices.iter().map(|v| l_px(&l, v).0).collect();
        let max = xs.iter().cloned().fold(f32::MIN, f32::max);
        let min = xs.iter().cloned().fold(f32::MAX, f32::min);
        assert!((max - min - 20.0).abs() < 1e-3);
        assert_eq!(l.commands[0].texture, TextureId(5));
    }

    fn l_px(l: &DrawList, v: &mc_render::GuiVertex) -> (f32, f32) {
        let (w, h) = l.target;
        (
            (v.position[0] * 0.5 + 0.5) * w as f32,
            (0.5 - v.position[1] * 0.5) * h as f32,
        )
    }

    #[test]
    fn rounded_rect_has_four_arcs() {
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        rounded_rect(&mut l, 10.0, 10.0, 50.0, 20.0, 8.0, 0xFFDA4253);
        // 4 × 31 points → 122 fan triangles.
        assert_eq!(l.vertices.len(), (4 * 31 - 2) * 3);
        for v in &l.vertices {
            let (x, y) = l_px(&l, v);
            assert!(
                (9.9..=50.1).contains(&x) && (9.9..=20.1).contains(&y),
                "{x},{y}"
            );
        }
    }

    #[test]
    fn outline_rect_stays_inside_its_bounds() {
        let mut l = DrawList::new(200, 200, 200.0, 200.0);
        gradient_rect_with_outline(
            &mut l, 10.0, 10.0, 110.0, 22.0, 0xFF000000, 0xFF111111, 0xFF222222,
        );
        for v in &l.vertices {
            let (x, y) = l_px(&l, v);
            assert!(
                (9.99..=110.01).contains(&x) && (9.99..=22.01).contains(&y),
                "{x},{y}"
            );
        }
    }
}
