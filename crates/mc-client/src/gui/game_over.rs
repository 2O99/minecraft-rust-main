//! `GuiGameOver`: the death screen, with its respawn and title-screen
//! buttons, enabled after a second.

use super::select_world::{YesNo, draw_buttons, pressed_button};
use super::widgets::{Button, View};
use super::{Action, Ctx, Key, Screen, Ui};

/// `GuiGameOver`.
pub struct GuiGameOver {
    view: View,
    buttons: Vec<Button>,
    /// `field_146347_a`: ticks since the screen opened.
    ticks: i32,
    /// `WorldInfo.isHardcoreModeEnabled`
    hardcore: bool,
    /// `mc.isIntegratedServerRunning()`
    singleplayer: bool,
}

impl GuiGameOver {
    pub fn new(hardcore: bool, singleplayer: bool) -> Self {
        GuiGameOver {
            view: View::default(),
            buttons: Vec::new(),
            ticks: 0,
            hardcore,
            singleplayer,
        }
    }

    /// `initGui`'s buttons, all disabled until the twentieth tick.
    fn layout(
        hardcore: bool,
        singleplayer: bool,
        tr: &dyn Fn(&str) -> String,
        w: i32,
        h: i32,
    ) -> Vec<Button> {
        let mut v = if hardcore {
            // Deleting the world of an integrated server, or leaving a
            // server's.
            let key = if singleplayer {
                "deathScreen.deleteWorld"
            } else {
                "deathScreen.leaveServer"
            };
            vec![Button::wide(1, w / 2 - 100, h / 4 + 96, tr(key))]
        } else {
            vec![
                Button::wide(0, w / 2 - 100, h / 4 + 72, tr("deathScreen.respawn")),
                Button::wide(1, w / 2 - 100, h / 4 + 96, tr("deathScreen.titleScreen")),
            ]
        };
        for b in &mut v {
            b.enabled = false;
        }
        v
    }
}

impl Screen for GuiGameOver {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let tr = |k: &str| ctx.i18n.tr(k);
        let enabled = self.ticks >= 20;
        self.buttons = Self::layout(
            self.hardcore,
            self.singleplayer,
            &tr,
            self.view.width,
            self.view.height,
        );
        for b in &mut self.buttons {
            b.enabled = enabled;
        }
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.ticks += 1;
        if self.ticks == 20 {
            for b in &mut self.buttons {
                b.enabled = true;
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        l.gradient_rect(0.0, 0.0, w as f32, h as f32, 0x6050_0000, 0xA080_3030);
        l.push();
        l.scale(2.0, 2.0, 2.0);
        let title = if self.hardcore {
            ctx.tr("deathScreen.title.hardcore")
        } else {
            ctx.tr("deathScreen.title")
        };
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &title, w / 2 / 2, 30, 0xFFFFFF);
        l.pop();
        if self.hardcore {
            let info = ctx.tr("deathScreen.hardcoreInfo");
            ctx.fonts
                .vanilla
                .draw_centered(&mut l, &info, w / 2, 144, 0xFFFFFF);
        }
        let score = ctx.player.as_ref().map_or(0, |p| p.score);
        let line = format!("{}: \u{a7}e{score}", ctx.tr("deathScreen.score"));
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &line, w / 2, 100, 0xFFFFFF);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(0) => Action::Respawn,
            Some(1) => Action::Open(Box::new(YesNo::new(
                ctx.tr("deathScreen.quit.confirm"),
                String::new(),
                ctx.tr("deathScreen.titleScreen"),
                ctx.tr("deathScreen.respawn"),
                0,
            ))),
            _ => Action::None,
        }
    }

    /// `keyTyped` does nothing: Escape cannot close the death screen.
    fn key_typed(&mut self, _ctx: &mut Ctx, _key: Key, _ch: Option<char>) -> Action {
        Action::None
    }

    fn pauses_game(&self) -> bool {
        false
    }

    fn is_game_over(&self) -> bool {
        true
    }

    /// `confirmClicked`: leave for the title screen, or respawn.
    fn confirm(&mut self, _ctx: &mut Ctx, result: bool, _id: i32) -> Action {
        if result {
            Action::Disconnect
        } else {
            Action::Respawn
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_start_disabled() {
        let tr = |k: &str| k.to_string();
        let v = GuiGameOver::layout(false, true, &tr, 427, 240);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].id, v[0].y), (0, 132));
        assert_eq!((v[1].id, v[1].y), (1, 156));
        assert!(v.iter().all(|b| !b.enabled));
        let hc = GuiGameOver::layout(true, true, &tr, 427, 240);
        assert_eq!(hc[0].text, "deathScreen.deleteWorld");
        let hc = GuiGameOver::layout(true, false, &tr, 427, 240);
        assert_eq!(
            (hc[0].id, hc[0].text.as_str()),
            (1, "deathScreen.leaveServer")
        );
    }
}
