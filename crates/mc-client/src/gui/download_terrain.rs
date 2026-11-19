//! `GuiDownloadTerrain`: shown from `S01PacketJoinGame` until the server
//! first places the player. It keeps the connection alive while the world
//! arrives, and CheatBreaker adds Reconnect and Disconnect buttons once it
//! has been open for five seconds.

use super::select_world::{draw_buttons, pressed_button};
use super::widgets::{Button, View, dirt_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::servers::ServerData;
use mc_protocol::play::ClientPacket;

/// `GuiDownloadTerrain`
pub struct GuiDownloadTerrain {
    view: View,
    buttons: Vec<Button>,
    /// `field_146593_f`: ticks since it opened.
    ticks: i32,
    /// `lastMouseEvent`: when it was made.
    opened_ms: Option<i64>,
    /// `mc.playerServerData`, for Reconnect.
    server: ServerData,
    /// `addToSendQueue` calls not yet taken.
    packets: Vec<ClientPacket>,
}

impl GuiDownloadTerrain {
    pub fn new(server: ServerData) -> Self {
        GuiDownloadTerrain {
            view: View::default(),
            buttons: Vec::new(),
            ticks: 0,
            opened_ms: None,
            server,
            packets: Vec::new(),
        }
    }

    /// `updateScreen`: the buttons after five seconds (laid out for the
    /// current size; `initGui` clears them), and a `C00PacketKeepAlive`
    /// every second.
    fn update(&mut self, now_ms: i64) {
        self.ticks += 1;
        let opened = *self.opened_ms.get_or_insert(now_ms);
        let (w, h) = (self.view.width, self.view.height);
        if now_ms - opened >= 5000 && self.buttons.is_empty() {
            self.buttons.push(Button::new(
                1,
                w / 2 - 100,
                h / 4 + 120 + 36,
                99,
                20,
                "Reconnect",
            ));
            self.buttons.push(Button::new(
                2,
                w / 2 + 2,
                h / 4 + 120 + 36,
                99,
                20,
                "Disconnect",
            ));
        }
        if self.ticks % 20 == 0 {
            self.packets.push(ClientPacket::KeepAlive { id: 0 });
        }
    }
}

impl Screen for GuiDownloadTerrain {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        self.opened_ms.get_or_insert(ctx.now);
        self.buttons.clear();
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        self.update(ctx.now);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        // func_146278_c(0): the dirt, even over the world.
        dirt_background(&mut l, ctx, w, h, 0);
        let text = ctx.tr("multiplayer.downloadingTerrain");
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &text, w / 2, h / 2 - 50, 0xFFFFFF);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    /// `actionPerformed`: both buttons leave the server first.
    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(1) => Action::Connect(Box::new(self.server.clone())),
            Some(2) => Action::Disconnect,
            _ => Action::None,
        }
    }

    /// `keyTyped` does nothing: Escape cannot close it.
    fn key_typed(&mut self, _ctx: &mut Ctx, _key: Key, _ch: Option<char>) -> Action {
        Action::None
    }

    fn pauses_game(&self) -> bool {
        false
    }

    fn take_packets(&mut self) -> Vec<ClientPacket> {
        std::mem::take(&mut self.packets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_alive_every_second_and_offers_buttons_after_five() {
        let mut s = GuiDownloadTerrain::new(ServerData::new("s", "localhost"));
        s.view.width = 427;
        s.view.height = 240;
        s.opened_ms = Some(0);
        let mut sent = 0;
        for t in 1..=100 {
            s.update(t * 50);
            sent += s.take_packets().len();
            if t == 99 {
                assert!(s.buttons.is_empty(), "before five seconds");
            }
        }
        assert_eq!(sent, 5);
        let ids: Vec<_> = s.buttons.iter().map(|b| (b.id, b.x, b.y, b.w)).collect();
        assert_eq!(ids, vec![(1, 113, 216, 99), (2, 215, 216, 99)]);
    }
}
