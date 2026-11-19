//! `InputFieldElementPromptGui`: the box a text setting is edited in,
//! drawn over the HUD editor. Enter saves the text, Escape leaves it; both
//! go back to the editor showing the setting's mod.

use super::Panel;
use super::settings::Target;
use crate::cb::Notification;
use crate::gui::cb_menu::merge;
use crate::gui::fade::jc;
use crate::gui::widgets::{TextField, View, default_background};
use crate::gui::{Action, Ctx, Key, Screen, Ui};

/// The dialog box: a dark frame round a light grey panel.
pub(crate) fn draw_box(l: &mut mc_render::DrawList, w: i32, h: i32) {
    l.rect(
        (w / 2 - 73) as f32,
        (h / 2 - 19) as f32,
        (w / 2 + 73) as f32,
        (h / 2 + 8) as f32,
        jc(-11250604),
    );
    l.rect(
        (w / 2 - 72) as f32,
        (h / 2 - 18) as f32,
        (w / 2 + 72) as f32,
        (h / 2 + 7) as f32,
        jc(-3881788),
    );
}

/// Where the dialogs write their label, in units of `scale`: `n3 / 2 -
/// 70 / scale`, `n4 / 2 - 17 / scale` for a GUI `w × h`.
pub(crate) fn label_at(w: i32, h: i32, scale: f32) -> (f32, f32) {
    let n3 = (w as f32 / scale) as i32;
    let n4 = (h as f32 / scale) as i32;
    (
        (n3 / 2) as f32 - 70.0 / scale,
        (n4 / 2) as f32 - 17.0 / scale,
    )
}

/// `GuiTextField.mouseClicked`: any button focuses the field when it is
/// inside and unfocuses it otherwise; the left button also moves the
/// cursor.
pub(crate) fn click_field(field: &mut TextField, ctx: &Ctx, mx: i32, my: i32, button: u32) {
    if button == 0 {
        field.mouse_clicked(&ctx.fonts.vanilla, mx, my);
    } else {
        field.focused = in_field(field, mx, my);
    }
}

/// The mouse over a text field: its left and top edges are inside.
fn in_field(field: &TextField, mx: i32, my: i32) -> bool {
    mx >= field.x && mx < field.x + field.w && my >= field.y && my < field.y + field.h
}

/// `InputFieldElementPromptGui`.
pub struct InputFieldElementPromptGui {
    view: View,
    target: Target,
    scale: f32,
    field: TextField,
    /// `showGui`: the first `initGui` builds the field, a second one (a
    /// resize) goes back to the editor.
    show_gui: bool,
    close: bool,
}

impl InputFieldElementPromptGui {
    pub fn new(target: Target, scale: f32) -> Self {
        InputFieldElementPromptGui {
            view: View::default(),
            target,
            scale,
            field: TextField::new(0, 0, 140, 10),
            show_gui: true,
            close: false,
        }
    }

    /// `displayGuiScreen(editor)`, then the mods panel and
    /// `sendBackToModuleList(currentModule)`.
    fn back_to_settings(ctx: &mut Ctx) -> Action {
        ctx.cb.reopen_editor = Some(Panel::Settings);
        Action::Back
    }
}

impl Screen for InputFieldElementPromptGui {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        if !self.show_gui {
            self.close = true;
            return;
        }
        self.show_gui = false;
        let (w, h) = (self.view.width, self.view.height);
        self.field = TextField::new(w / 2 - 70, h / 2 - 6, 140, 10);
        let value = ctx.cb.settings(self.target.0).0[self.target.1]
            .str()
            .to_string();
        self.field.set_text(&value);
        self.field.focused = true;
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.field.tick();
    }

    fn draw(&mut self, ui: &mut Ui, _mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        draw_box(&mut l, w, h);
        l.push();
        l.scale(self.scale, self.scale, self.scale);
        let (x, y) = label_at(w, h, self.scale);
        let name = &ctx.cb.settings(self.target.0).0[self.target.1].name;
        ctx.fonts
            .ubuntu_medium_16
            .draw(&mut l, name, x, y, 0x6F00_0000);
        l.pop();
        self.field.max_length = 64;
        self.field.draw(&mut l, &ctx.fonts.vanilla);
        merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        click_field(&mut self.field, ctx, mx, my, button);
        Action::None
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        match ctx.key_code {
            1 => Self::back_to_settings(ctx),
            28 => {
                let text = self.field.text.clone();
                ctx.cb.set_value(
                    self.target.0,
                    self.target.1,
                    crate::cb::setting::Value::Str(text),
                );
                ctx.cb.notifications.push(Notification {
                    kind: "info",
                    text: "\u{a7}aUpdated custom string value successfully.".to_string(),
                    duration_ms: 5000,
                });
                Self::back_to_settings(ctx)
            }
            _ => {
                self.field.key(ctx, key, ch);
                Action::None
            }
        }
    }

    fn take_action(&mut self) -> Action {
        if std::mem::take(&mut self.close) {
            Action::Back
        } else {
            Action::None
        }
    }

    fn draws_parent(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_scales_with_the_editor() {
        // 427 × 240 GUI units at scale 0.5: 854 × 480 units.
        assert_eq!(label_at(427, 240, 0.5), (427.0 - 140.0, 240.0 - 34.0));
        // Odd sizes are halved as ints.
        assert_eq!(label_at(427, 241, 1.0), (213.0 - 70.0, 120.0 - 17.0));
    }

    #[test]
    fn the_field_takes_its_left_and_top_edges() {
        let f = TextField::new(10, 10, 140, 10);
        assert!(in_field(&f, 10, 10));
        assert!(in_field(&f, 149, 19));
        assert!(!in_field(&f, 150, 10));
        assert!(!in_field(&f, 10, 20));
        assert!(!in_field(&f, 9, 15));
    }

    #[test]
    fn a_resize_goes_back_to_the_editor() {
        let mut p = InputFieldElementPromptGui::new((crate::cb::Owner::Global, 0), 0.5);
        assert!(matches!(p.take_action(), Action::None));
        p.show_gui = false;
        p.close = true;
        assert!(matches!(p.take_action(), Action::Back));
        assert!(matches!(p.take_action(), Action::None));
        assert!(p.draws_parent());
    }
}
