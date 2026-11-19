//! `ModuleCrosshair` ("Crosshair"): the vanilla crosshair replaced by one
//! drawn from rectangles (size, gap, thickness, a dot, an outline, colours),
//! or the pack's crosshair in a colour; off by default. Drawn by
//! `GuiIngame.renderGameOverlay` in the crosshair's place
//! (`drawCrosshair(width / 2, height / 2, true)`).

use super::mods::CROSSHAIR;
use super::module::{GUI_SCALE, Module, SCALE};
use super::setting::{CondCtx, Setting, Settings};
use crate::gui::render_util::box_with_outline;
use mc_render::{Blend, DrawList, TextureId};

const PREVIEW_BACKGROUND: &str = "Preview Background";
const USE_PACK_CROSSHAIR: &str = "Use Pack Crosshair";
const OUTLINE: &str = "Outline";
const DOT: &str = "Dot";
const THICKNESS: &str = "Thickness";
const OUTLINE_THICKNESS: &str = "Outline Thickness";
const SIZE: &str = "Size";
const GAP: &str = "Gap";
const DOT_SIZE: &str = "Dot Size";
const VANILLA_BLENDING: &str = "Vanilla Blending";
const CROSSHAIR_COLOR: &str = "Crosshair Color";
const DOT_COLOR: &str = "Dot Color";
const OUTLINE_COLOR: &str = "Outline Color";

/// `new ModuleCrosshair()` (`super("Crosshair", "Normal")`).
pub fn module() -> Module {
    let custom = |c: &CondCtx<'_>| !c.own.bool(USE_PACK_CROSSHAIR);
    let mut m = Module::with_gui_scale(CROSSHAIR, "Normal");
    m.set_default_state(false);
    m.push(Setting::label("Crosshair Preview"));
    m.push(
        Setting::choice(
            PREVIEW_BACKGROUND,
            "Birch",
            &[
                "Birch", "Roofed", "Swamp", "Hills", "Desert", "Mesa", "Nether", "Sky",
            ],
        )
        .desc(
            "Change the preview background to see what the crosshair can look like in multiple \
             environments.",
        ),
    );
    m.push(Setting::label("General Options"));
    m.push(Setting::new(USE_PACK_CROSSHAIR, false));
    m.push(
        Setting::new(OUTLINE, false)
            .desc("Add an outline around the crosshair.")
            .cond(custom),
    );
    m.push(Setting::new(DOT, false).cond(custom));
    m.push(
        Setting::new(THICKNESS, 2.0f32)
            .desc("Change the thickness of the crosshair.")
            .range(0.5f32, 3.0f32)
            .unit("px")
            .cond(custom),
    );
    m.push(
        Setting::new(OUTLINE_THICKNESS, 0.5f32)
            .desc("Change the outline thickness of the crosshair.")
            .range(0.5f32, 3.0f32)
            .unit("px")
            .cond(|c| !c.own.bool(USE_PACK_CROSSHAIR) && c.own.bool(OUTLINE)),
    );
    m.push(
        Setting::new(SIZE, 4.0f32)
            .desc("Change the size of the crosshair.")
            .range(1.0f32, 10.0f32)
            .unit("px")
            .cond(custom),
    );
    m.push(
        Setting::new(GAP, 2.0f32)
            .desc("Change how distant the cross is from the center.")
            .range(1.0f32, 7.5f32)
            .unit("px")
            .cond(custom),
    );
    m.push(
        Setting::new(DOT_SIZE, 1.0f32)
            .desc("Change the size of the dot.")
            .range(0.5f32, 3.0f32)
            .unit("px")
            .cond(|c| !c.own.bool(USE_PACK_CROSSHAIR) && c.own.bool(DOT)),
    );
    m.push(Setting::label("Color Options"));
    m.push(
        Setting::new(VANILLA_BLENDING, true)
            .desc("Make the crosshair's color invert depending on what you are looking at."),
    );
    m.push(Setting::color(CROSSHAIR_COLOR, -1).desc("Change the color of the crosshair."));
    m.push(
        Setting::color(DOT_COLOR, -1)
            .desc("Change the color of the crosshair dot.")
            .cond(|c| !c.own.bool(USE_PACK_CROSSHAIR) && c.own.bool(DOT)),
    );
    m.push(
        Setting::color(OUTLINE_COLOR, 0xAF00_0000u32 as i32)
            .desc("Change the color of the crosshair outline.")
            .cond(|c| !c.own.bool(USE_PACK_CROSSHAIR) && c.own.bool(OUTLINE)),
    );
    m.description = "Replace the Vanilla crosshair with your own custom crosshair.";
    m
}

/// `drawCrosshair`'s scale with `scale` true: "Scale" over the scale
/// factor as the mod's "GUI Scale" says, or at "Global" times
/// `masterScale()` (which holds "Scale" again, as Java multiplies it).
pub fn draw_scale(m: &Module, global: &Settings, scale_factor: f32) -> f32 {
    let scale = m.settings.float(SCALE);
    match m.settings.str(GUI_SCALE) {
        "Global" => scale * m.master_scale(global, scale_factor),
        "Small" => scale * 0.5 / scale_factor,
        "Normal" => scale / scale_factor,
        "Large" => scale * 1.5 / scale_factor,
        "Auto" => scale * 2.0 / scale_factor,
        _ => scale,
    }
}

/// The rectangles of the custom crosshair around (x, y): the dot (if on),
/// then left, right, top and bottom arms.
pub fn arms(m: &Module, x: f32, y: f32) -> (Option<[f32; 4]>, [[f32; 4]; 4]) {
    let s = &m.settings;
    let (size, gap, t) = (s.float(SIZE), s.float(GAP), s.float(THICKNESS) / 2.0);
    let d = s.float(DOT_SIZE);
    let dot = s.bool(DOT).then_some([x - d, y - d, x + d, y + d]);
    (
        dot,
        [
            [x - gap - size, y - t, x - gap, y + t],
            [x + gap, y - t, x + gap + size, y + t],
            [x - t, y - gap - size, x + t, y - gap],
            [x - t, y + gap, x + t, y + gap + size],
        ],
    )
}

/// `drawCrosshair(x, y, true)`. `icons` is `Gui.icons` (the pack's
/// crosshair is its top-left 16 × 16).
pub fn draw(
    l: &mut DrawList,
    m: &Module,
    global: &Settings,
    scale_factor: f32,
    icons: TextureId,
    (x, y): (f32, f32),
) {
    let s = &m.settings;
    let k = draw_scale(m, global, scale_factor);
    let (x, y) = (x / k, y / k);
    l.push();
    l.scale(k, k, k);
    let color = s.color(CROSSHAIR_COLOR) as u32;
    let c = mc_render::argb(color);
    l.set_color(c[0], c[1], c[2], c[3]);
    let saved_test = l.alpha_test();
    l.set_alpha_test(true);
    let blending = s.bool(VANILLA_BLENDING);
    if s.bool(USE_PACK_CROSSHAIR) {
        l.set_blend(if blending {
            Blend::Crosshair
        } else {
            Blend::SrcColor
        });
        l.bind(icons);
        l.textured_modal(x - 7.0, y - 7.0, 0.0, 0.0, 16.0, 16.0);
    } else {
        if blending {
            l.set_blend(Blend::Crosshair);
        }
        let (dot, arms) = arms(m, x, y);
        // drawRoundedRect(..., 0, color): the crosshair colour, the dot's
        // included (Java passes the crosshair colour for both).
        if let Some([x1, y1, x2, y2]) = dot {
            l.rect(x1, y1, x2, y2, color);
        }
        for [x1, y1, x2, y2] in arms {
            l.rect(x1, y1, x2, y2, color);
        }
        if s.bool(OUTLINE) {
            let o = s.color(OUTLINE_COLOR) as u32;
            let w = s.float(OUTLINE_THICKNESS);
            for [x1, y1, x2, y2] in arms.into_iter().chain(dot) {
                box_with_outline(l, x1, y1, x2, y2, w, o, 0);
            }
        }
    }
    l.set_alpha_test(saved_test);
    l.set_color(1.0, 1.0, 1.0, 1.0);
    l.set_blend(Blend::Alpha);
    l.pop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::setting::Value;

    #[test]
    fn defaults_and_shape() {
        let m = module();
        assert!(!m.enabled);
        assert_eq!(m.settings.str(GUI_SCALE), "Normal");
        let (dot, arms) = arms(&m, 100.0, 50.0);
        assert_eq!(dot, None);
        // Size 4, gap 2, thickness 2.
        assert_eq!(arms[0], [94.0, 49.0, 98.0, 51.0]);
        assert_eq!(arms[1], [102.0, 49.0, 106.0, 51.0]);
        assert_eq!(arms[2], [99.0, 44.0, 101.0, 48.0]);
        assert_eq!(arms[3], [99.0, 52.0, 101.0, 56.0]);
        // "Normal": Scale (1) over the scale factor.
        let g = crate::cb::global::settings();
        assert_eq!(draw_scale(&m, &g, 2.0), 0.5);
    }

    #[test]
    fn the_dot_and_gui_scales() {
        let mut m = module();
        let set = |m: &mut Module, name: &str, v: Value| {
            let i = m.settings.index(name).unwrap();
            m.settings.0[i].value = v;
        };
        set(&mut m, DOT, Value::Bool(true));
        set(&mut m, DOT_SIZE, Value::Float(1.5));
        let (dot, _) = arms(&m, 10.0, 10.0);
        assert_eq!(dot, Some([8.5, 8.5, 11.5, 11.5]));
        let g = crate::cb::global::settings();
        set(&mut m, GUI_SCALE, Value::Str("Large".into()));
        assert_eq!(draw_scale(&m, &g, 3.0), 0.5);
        set(&mut m, GUI_SCALE, Value::Str("Default".into()));
        assert_eq!(draw_scale(&m, &g, 3.0), 1.0);
    }
}
