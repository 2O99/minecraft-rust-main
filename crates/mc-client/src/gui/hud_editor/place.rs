//! `ui.module.ModulePlaceGui`: after "Add to HUD" in the Mods panel the
//! mod follows the mouse over the screen's anchor sections until a left
//! click drops it there.

use crate::cb::anchor::{GuiAnchor, Position, anchor_at, module_section_center, section_origin};
use crate::cb::{Cb, global};
use crate::gui::fade::jc;
use crate::gui::render_util::rounded_rect;
use crate::gui::{Action, Ctx, Key, Screen, Ui};
use mc_render::DrawList;

/// `ModulePlaceGui`.
pub struct ModulePlaceGui {
    /// The mod being placed, an index into `Cb::modules`.
    module: usize,
}

impl ModulePlaceGui {
    /// `new ModulePlaceGui(editor, module)`: the constructor turns the mod
    /// on. The editor's Mods panel scroll, which Java reads back from the
    /// editor when the mod is dropped, stays with the editor below.
    pub fn new(cb: &mut Cb, module: usize) -> Self {
        cb.set_state(module, true);
        ModulePlaceGui { module }
    }

    /// The mod being placed.
    pub fn module(&self) -> usize {
        self.module
    }
}

/// `lIIIIlIIllIIlIIlIIIlIIllI(module, f, arrf, f2, false)`: keep the mod 3
/// units inside the left and right edges. The left test leaves out the
/// mod's scale, as Java does.
fn clamp_x(sw: i32, f: f32, arrf: [f32; 2], ms: f32, f2: f32) -> f32 {
    let n = 3;
    let mut f3 = f;
    if f3 + arrf[0] < n as f32 {
        f3 = -arrf[0] + n as f32;
    } else if f3 + arrf[0] * ms + f2 > (sw - n) as f32 {
        f3 = (sw as f32 - arrf[0] * ms - f2 - n as f32) as i32 as f32;
    }
    f3
}

/// `lIIIIIIIIIlIllIIllIlIIlIl(module, f, arrf, f2, false)`: the same, 2
/// units inside the top and bottom edges.
fn clamp_y(sh: i32, f: f32, arrf: [f32; 2], ms: f32, f2: f32) -> f32 {
    let n = 2;
    let mut f3 = f;
    if f3 + arrf[1] < n as f32 {
        f3 = -arrf[1] + n as f32;
    } else if f3 + arrf[1] * ms + f2 > (sh - n) as f32 {
        f3 = (sh as f32 - arrf[1] * ms - f2 - n as f32) as i32 as f32;
    }
    f3
}

/// The part of `drawScreen` that moves the mod: anchor it to the section
/// under the mouse (from no translation when the section changes), then
/// centre it on the mouse, kept on screen unless the right button is held.
/// Returns the section's anchor and its top left corner.
#[allow(clippy::too_many_arguments)] // the screen size, scale, mouse and button
pub fn follow_mouse(
    cb: &mut Cb,
    i: usize,
    sw: i32,
    sh: i32,
    sf: f32,
    mouse_x: i32,
    mouse_y: i32,
    right_down: bool,
) -> (GuiAnchor, [f32; 2]) {
    let (mx, my) = (mouse_x as f32, mouse_y as f32);
    let arrf = section_origin(mx, my, sw, sh);
    let anchor = anchor_at(mx, my, sw, sh);
    let m = &cb.modules[i];
    let ms = m.master_scale(&cb.global, sf);
    let arrf2 = module_section_center(mx, my, sw, sh, m.width * ms, m.height * ms);
    if Some(anchor) != m.anchor {
        cb.set_anchor(i, Some(anchor));
        cb.modules[i].set_translations(0.0, 0.0);
    }
    let mut f4 = mx - arrf[0] - arrf2[0];
    let mut f5 = my - arrf[1] - arrf2[1];
    if !right_down {
        let m = &cb.modules[i];
        let arrf3 = m.scaled_points(sw, sh, ms, false);
        f4 = clamp_x(sw, f4, arrf3, ms, (m.width * ms) as i32 as f32);
        f5 = clamp_y(sh, f5, arrf3, ms, (m.height * ms) as i32 as f32);
    }
    cb.modules[i].set_translations(f4, f5);
    (anchor, arrf)
}

impl Screen for ModulePlaceGui {
    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let res = ctx.resolution();
        let (mx, my) = res.mouse(ctx.display.0, ctx.display.1, mouse.0, mouse.1);
        let mut l = DrawList::new(
            ctx.display.0,
            ctx.display.1,
            res.width_f as f32,
            res.height_f as f32,
        );
        // renderBlur: CheatBreaker's "GUI Blur" shader is not ported; with
        // the setting off (its default) Java draws nothing here either.
        let (w, h) = (res.width as i32, res.height as i32);
        let grid = 0x6F00_0000;
        rounded_rect(
            &mut l,
            0.0,
            (h / 3) as f64,
            w as f64,
            ((h / 3) as f32 + 2.108_695_7 * 0.237_113_39) as f64,
            0.0,
            grid,
        );
        rounded_rect(
            &mut l,
            0.0,
            (h / 3 * 2) as f64,
            w as f64,
            ((h / 3 * 2) as f32 + 1.138_888_8 * 0.439_024_42) as f64,
            0.0,
            grid,
        );
        rounded_rect(
            &mut l,
            (w / 3) as f64,
            0.0,
            ((w / 3) as f32 + 0.420_731_72 * 1.188_405_8) as f64,
            h as f64,
            0.0,
            grid,
        );
        rounded_rect(
            &mut l,
            (w / 3 * 2) as f64,
            0.0,
            ((w / 3 * 2) as f32 + 0.280_701_76 * 1.781_25) as f64,
            h as f64,
            0.0,
            grid,
        );
        rounded_rect(
            &mut l,
            (w / 3 + w / 6) as f64,
            (h / 3 * 2) as f64,
            ((w / 3 + w / 6) as f32 + 6.700_000_3 * 0.074_626_86) as f64,
            h as f64,
            0.0,
            grid,
        );
        let sf = ctx
            .cb
            .scale_factor(ctx.settings.gui_scale, res.scale_factor);
        let i = self.module;
        let f2 = 1.0 / sf / ctx.cb.modules[i].master_scale(&ctx.cb.global, sf);
        let section = anchor_at(mx as f32, my as f32, w, h);
        let origin = section_origin(mx as f32, my as f32, w, h);
        if section != GuiAnchor::MiddleMiddle {
            let sw = if matches!(
                section,
                GuiAnchor::MiddleBottomLeft | GuiAnchor::MiddleBottomRight
            ) {
                w / 6
            } else {
                w / 3
            };
            l.rect(
                origin[0],
                origin[1],
                origin[0] + sw as f32,
                origin[1] + (h / 3) as f32,
                0x2F00_0000,
            );
        }
        let right_down = ctx.mouse_down[1];
        if !right_down {
            let edge = jc(-15599126);
            rounded_rect(
                &mut l,
                2.0,
                0.0,
                1.863_636_319_203_811_2 * 1.341_463_446_617_126_5,
                h as f64,
                0.0,
                edge,
            );
            rounded_rect(
                &mut l,
                (w as f32 - 1.119_791_6 * 2.232_558_3) as f64,
                0.0,
                (w - 2) as f64,
                h as f64,
                0.0,
                edge,
            );
            rounded_rect(
                &mut l,
                0.0,
                2.0,
                w as f64,
                0.4375 * 5.714_285_714_285_714,
                0.0,
                edge,
            );
            rounded_rect(
                &mut l,
                0.0,
                (h as f32 - 0.557_971 * 6.272_727_5) as f64,
                w as f64,
                (h - 3) as f64,
                0.0,
                edge,
            );
        }
        follow_mouse(ctx.cb, i, w, h, sf, mx, my, right_down);
        let m = &ctx.cb.modules[i];
        let ms = m.master_scale(&ctx.cb.global, sf);
        l.push();
        m.scale_and_translate(&mut l, w, h, ms, m.width, m.height);
        rounded_rect(
            &mut l,
            -2.0,
            -2.0,
            (m.width + 2.0) as f64,
            (m.height + 2.0) as f64,
            4.0,
            551_805_923,
        );
        l.push();
        l.scale(f2, f2, f2);
        if ctx.cb.global.bool(global::SHOW_MOD_NAME) {
            let font = &ctx.fonts.ubuntu_medium_16;
            let v = if my < 9 {
                m.height / f2
            } else {
                (-font.height() - 4) as f32
            };
            match m.position() {
                Position::Left => {
                    font.draw_with_shadow(&mut l, m.name, 0.0, v, 0xFFFF_FFFF);
                }
                Position::Center => {
                    font.draw_centered_with_shadow(
                        &mut l,
                        m.name,
                        m.width / f2 / 2.0,
                        v,
                        0xFFFF_FFFF,
                    );
                }
                Position::Right => {
                    let x = m.width / f2 - font.string_width(m.name) as f32;
                    font.draw_with_shadow(&mut l, m.name, x, v, 0xFFFF_FFFF);
                }
                Position::Top | Position::Bottom => {}
            }
        }
        l.pop();
        l.pop();
        crate::gui::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let res = ctx.resolution();
        let (mx, my) = res.mouse(ctx.display.0, ctx.display.1, mouse.0, mouse.1);
        let anchor = anchor_at(mx as f32, my as f32, res.width as i32, res.height as i32);
        ctx.cb.set_anchor(self.module, Some(anchor));
        ctx.play("gui.button.press");
        ctx.cb.set_state(self.module, true);
        // `displayGuiScreen(new HudLayoutEditorGui())` with the Mods panel
        // open at its old scroll: the editor below starts over when it is
        // shown again (it remembers that it opened this screen).
        Action::Back
    }

    /// `keyTyped` does nothing, Escape included.
    fn key_typed(&mut self, _ctx: &mut Ctx, _key: Key, _ch: Option<char>) -> Action {
        Action::None
    }

    fn is_hud_editor(&self) -> bool {
        true
    }

    fn is_module_place(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::mods::ARMOR_STATUS;

    fn cb_with_armor() -> (Cb, usize, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mc-place-{}", std::process::id()));
        let mut cb = Cb::new(&dir);
        let i = cb.module_index(ARMOR_STATUS).unwrap();
        cb.modules[i].set_dimensions(70.0, 20.0);
        (cb, i, dir)
    }

    #[test]
    fn the_constructor_turns_the_mod_on() {
        let (mut cb, i, _) = cb_with_armor();
        cb.set_state(i, false);
        let gui = ModulePlaceGui::new(&mut cb, i);
        assert!(cb.modules[i].enabled);
        assert_eq!(gui.module(), i);
        assert!(gui.is_hud_editor() && gui.is_module_place());
    }

    #[test]
    fn the_mod_is_centred_on_the_mouse_in_its_section() {
        // 854×480 at GUI scale 2: 427×240, CheatBreaker scale factor 1.
        let (mut cb, i, _) = cb_with_armor();
        cb.set_anchor(i, Some(GuiAnchor::LeftTop));
        cb.modules[i].set_translations(9.0, 9.0);
        // The middle of the top left section: (71, 40).
        let (anchor, origin) = follow_mouse(&mut cb, i, 427, 240, 1.0, 71, 40, false);
        assert_eq!(anchor, GuiAnchor::LeftTop);
        assert_eq!(origin, [0.0, 0.0]);
        // getPositions(module): (35, 10) for a 70×20 mod at scale 1.
        let m = &cb.modules[i];
        assert_eq!((m.x_translation, m.y_translation), (36.0, 30.0));
        // A new section: its anchor, then the translation from there.
        follow_mouse(&mut cb, i, 427, 240, 1.0, 400, 230, false);
        let m = &cb.modules[i];
        assert_eq!(m.anchor, Some(GuiAnchor::RightBottom));
        // 400 - 284.67 - (142.33 - 35) = 8 would put the mod past the
        // right edge: 3 units in, cut to an int.
        assert_eq!(m.x_translation, -3.0);
        assert_eq!(m.y_translation, -2.0);
    }

    #[test]
    fn the_right_button_lets_the_mod_leave_the_screen() {
        let (mut cb, i, _) = cb_with_armor();
        follow_mouse(&mut cb, i, 427, 240, 1.0, 1, 1, true);
        let m = &cb.modules[i];
        assert_eq!(m.anchor, Some(GuiAnchor::LeftTop));
        assert_eq!((m.x_translation, m.y_translation), (-34.0, -9.0));
        follow_mouse(&mut cb, i, 427, 240, 1.0, 1, 1, false);
        let m = &cb.modules[i];
        // The near edges skip the scale: -2 + 3 and -2 + 2.
        assert_eq!((m.x_translation, m.y_translation), (1.0, 0.0));
    }

    #[test]
    fn the_far_edges_are_cut_to_ints() {
        assert_eq!(clamp_x(427, 400.0, [2.0, 2.0], 1.0, 70.0), 352.0);
        assert_eq!(clamp_x(427, 400.0, [2.5, 2.0], 1.0, 70.0), 351.0);
        assert_eq!(clamp_y(240, 300.0, [2.0, 2.5], 1.0, 20.0), 215.0);
        assert_eq!(clamp_x(427, -10.0, [2.0, 2.0], 2.0, 70.0), 1.0);
    }
}
