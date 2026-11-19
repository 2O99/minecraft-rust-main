//! `GuiIngameMenu`: the pause menu, with CheatBreaker's "Server List" and
//! "Mods" buttons and its logo.

use super::fade::Fade;
use super::render_util::{render_icon, render_icon_rect};
use super::widgets::{Button, View, default_background};
use super::{Action, Ctx, Screen, Ui};
use mc_render::{DrawList, TextureId};

/// `GlobalSettings.currentMenuSetting`: 0 draws the red and white "CB"
/// above the buttons (the 2017 look, used here), 1 the spinning circle of
/// the 2018 menu. The global settings file is not ported.
const CURRENT_MENU_SETTING: i32 = 0;

/// `GuiIngameMenu`.
pub struct IngameMenu {
    view: View,
    buttons: Vec<Button>,
    /// `mc.isIntegratedServerRunning()` (a singleplayer world).
    singleplayer: bool,
    logo: TextureId,
    outer_logo: TextureId,
    inner_logo: TextureId,
    /// `logoRotationTime`: `CosineFade(4000)`, looping.
    logo_rotation: Fade,
    /// `modsButtonHeldDown` and `currentTime`: the "Mods" button held in
    /// streamer mode with "Require Mods Button Held in Game Menu".
    mods_held: bool,
    mods_held_since: i64,
    /// The editor the held "Mods" button opened while drawing.
    pending: Option<Action>,
}

impl IngameMenu {
    pub fn new(singleplayer: bool) -> Self {
        IngameMenu {
            view: View::default(),
            buttons: Vec::new(),
            singleplayer,
            logo: TextureId::WHITE,
            outer_logo: TextureId::WHITE,
            inner_logo: TextureId::WHITE,
            logo_rotation: Fade::cosine(4000),
            mods_held: false,
            mods_held_since: 0,
            pending: None,
        }
    }

    /// `mc.displayGuiScreen(new HudLayoutEditorGui())`: the editor takes
    /// the pause menu's place (it has no parent screen).
    fn mod_menu() -> Action {
        Action::Replace(Box::new(
            super::hud_editor::editor::HudLayoutEditorGui::new(),
        ))
    }

    /// The hold-down rule: streamer mode with "Require Mods Button Held in
    /// Game Menu".
    fn hold_to_open(ctx: &Ctx) -> bool {
        use crate::cb::global::{HOLD_MODS_BUTTON, STREAMER_MODE};
        ctx.cb.global.bool(STREAMER_MODE) && ctx.cb.global.bool(HOLD_MODS_BUTTON)
    }

    /// `initGui`'s button list for a `w` × `h` screen.
    fn layout(singleplayer: bool, tr: &dyn Fn(&str) -> String, w: i32, h: i32) -> Vec<Button> {
        let n = -16;
        let quit = if singleplayer {
            "menu.returnToMenu"
        } else {
            "menu.disconnect"
        };
        let mut v = vec![
            Button::wide(1, w / 2 - 100, h / 4 + 120 + n, tr(quit)),
            Button::wide(4, w / 2 - 100, h / 4 + 24 + n, tr("menu.returnToGame")),
            Button::new(0, w / 2 - 100, h / 4 + 96 + n, 98, 20, tr("menu.options")),
        ];
        let mut lan = Button::new(7, w / 2 + 2, h / 4 + 96 + n, 98, 20, tr("menu.shareToLan"));
        // `isSingleplayer() && !getIntegratedServer().getPublic()`.
        lan.enabled = singleplayer;
        v.push(Button::new(
            5,
            w / 2 - 100,
            h / 4 + 48 + n,
            98,
            20,
            tr("gui.achievements"),
        ));
        v.push(Button::new(
            6,
            w / 2 + 2,
            h / 4 + 48 + n,
            98,
            20,
            tr("gui.stats"),
        ));
        if !lan.enabled {
            v.push(Button::new(10, w / 2 + 2, h / 4 + 96 + n, 98, 20, "Mods"));
            v.push(Button::new(
                16,
                w / 2 - 100,
                h / 4 + 72 + n,
                200,
                20,
                "Server List",
            ));
        } else {
            v.push(lan);
            v.push(Button::new(
                16,
                w / 2 - 100,
                h / 4 + 72 + n,
                98,
                20,
                "Server List",
            ));
            v.push(Button::new(10, w / 2 + 2, h / 4 + 72 + n, 98, 20, "Mods"));
        }
        v
    }

    /// `drawLogo`: the outer ring spins half a turn per 4 s cycle above
    /// "Back to Game".
    fn draw_logo(&mut self, l: &mut DrawList, now: i64, w: f32) {
        if !self.logo_rotation.started() {
            self.logo_rotation.start(now);
            self.logo_rotation.set_looping();
        }
        let f = 18.0;
        let x = w / 2.0 - f;
        let y = if self.buttons.len() > 2 {
            self.buttons[1].y as f32 - f - 32.0
        } else {
            -100.0
        };
        l.push();
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.translate(x, y, 1.0);
        l.translate(f, f, f);
        l.rotate(180.0 * self.logo_rotation.amount(now), 0.0, 0.0, 1.0);
        l.translate(-f, -f, -f);
        render_icon(l, self.outer_logo, f, 0.0, 0.0);
        l.pop();
        render_icon(l, self.inner_logo, f, x, y);
    }
}

impl Screen for IngameMenu {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let tr = |k: &str| ctx.i18n.tr(k);
        self.buttons = Self::layout(self.singleplayer, &tr, self.view.width, self.view.height);
        self.logo = ctx.texture("minecraft/client/logo_white.png");
        self.outer_logo = ctx.texture("minecraft/client/logo_255_outer.png");
        self.inner_logo = ctx.texture("minecraft/client/logo_108_inner.png");
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        if CURRENT_MENU_SETTING == 1 {
            self.draw_logo(&mut l, ctx.now, w as f32);
        } else {
            let d = w.min(h) as f64 / (600.0 * 9.0);
            let (lw, lh) = ((600.0 * d) as i32, (356.0 * d) as i32);
            render_icon_rect(
                &mut l,
                self.logo,
                (w / 2 - lw / 2) as f32,
                (lh * 2) as f32,
                lw as f32,
                lh as f32,
            );
        }
        // "Mods (n)": the countdown while the button is held down in
        // streamer mode; the editor opens when it reaches 0.
        let label = if self.mods_held && ctx.mouse_down[0] && Self::hold_to_open(ctx) {
            let hold = ctx.cb.global.float(crate::cb::global::HOLD_DURATION);
            let countdown = if self.mods_held_since == 0 {
                hold as i32
            } else {
                ((hold * 1000.0 + 999.0 - (ctx.now - self.mods_held_since) as f32) / 1000.0) as i32
            };
            if countdown <= 0 {
                self.pending = Some(Self::mod_menu());
            }
            format!("Mods ({countdown})")
        } else {
            self.mods_held_since = 0;
            self.mods_held = false;
            "Mods".to_string()
        };
        if let Some(b) = self.buttons.iter_mut().find(|b| b.id == 10) {
            b.text = label;
        }
        // The "login services offline" banner needs CheatBreaker's
        // session servers, which are not ported.
        for b in &self.buttons {
            b.draw(&mut l, ctx, mx, my);
        }
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        if button != 0 {
            return Action::None;
        }
        let (mx, my) = self.view.mouse(ctx, mouse);
        let Some(id) = self
            .buttons
            .iter()
            .find(|b| b.pressed(mx, my))
            .map(|b| b.id)
        else {
            return Action::None;
        };
        ctx.play("gui.button.press");
        self.mods_held = false;
        match id {
            16 => Action::Open(Box::new(super::multiplayer::Multiplayer::new())),
            0 => super::screens::options(),
            // CheatBreaker's competitive-gamemode warning needs its net
            // handler, which only exists on CheatBreaker servers.
            1 => {
                if let Some(b) = self.buttons.iter_mut().find(|b| b.id == 1) {
                    b.enabled = false;
                }
                Action::Disconnect
            }
            4 => Action::CloseAll,
            5 => super::screens::not_ported("GuiAchievements"),
            6 => super::screens::not_ported("GuiStats"),
            7 => super::screens::not_ported("GuiShareToLan"),
            10 => {
                if Self::hold_to_open(ctx) {
                    self.mods_held = true;
                    self.mods_held_since = ctx.now;
                    Action::None
                } else {
                    Self::mod_menu()
                }
            }
            _ => Action::None,
        }
    }

    fn take_action(&mut self) -> Action {
        self.pending.take().unwrap_or(Action::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids_at(v: &[Button]) -> Vec<(i32, i32, i32, i32)> {
        v.iter().map(|b| (b.id, b.x, b.y, b.w)).collect()
    }

    #[test]
    fn singleplayer_layout_has_lan_and_half_width_server_list() {
        let tr = |k: &str| k.to_string();
        let v = IngameMenu::layout(true, &tr, 427, 240);
        assert_eq!(v[0].text, "menu.returnToMenu");
        assert_eq!(
            ids_at(&v),
            vec![
                (1, 113, 164, 200),
                (4, 113, 68, 200),
                (0, 113, 140, 98),
                (5, 113, 92, 98),
                (6, 215, 92, 98),
                (7, 215, 140, 98),
                (16, 113, 116, 98),
                (10, 215, 116, 98),
            ]
        );
        assert!(v[5].enabled);
    }

    #[test]
    fn multiplayer_layout_puts_mods_in_place_of_lan() {
        let tr = |k: &str| k.to_string();
        let v = IngameMenu::layout(false, &tr, 427, 240);
        assert_eq!(v[0].text, "menu.disconnect");
        assert_eq!(ids_at(&v)[5..], [(10, 215, 140, 98), (16, 113, 116, 200)]);
    }
}
