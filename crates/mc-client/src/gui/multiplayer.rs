//! Multiplayer screens: `GuiMultiplayer` (with `ServerSelectionList`,
//! `ServerListEntryNormal`, `ServerListEntryLanScan`,
//! `ServerListEntryLanDetected`), `GuiScreenAddServer`,
//! `GuiScreenServerList` (direct connect), CheatBreaker's
//! `UnsafeServerWarningGUI`, `GuiConnecting` and `GuiDisconnected`.

use super::select_world::{YesNo, draw_buttons, pressed_button};
use super::widgets::{
    Button, SlotList, SlotSource, TextField, View, base64_decode, default_background,
    draw_hovering_text,
};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::accounts::AccountStore;
use crate::auth::{self, JoinError};
use crate::servers::{
    self, LanDetector, LanServer, PingState, Pinger, ServerData, ServerList, UnsafeAction,
};
use crate::session::Session;
use mc_protocol::chat::{Component, Content};
use mc_protocol::login::LoginReply;
use mc_render::{DrawList, Filter, TextureId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const ICONS: &str = "minecraft/textures/gui/icons.png";
const UNKNOWN_SERVER: &str = "minecraft/textures/misc/unknown_pack.png";
const SELECTION_BUTTONS: &str = "minecraft/textures/gui/resource_packs.png";
const CB_ICON: &str = "minecraft/client/icons/cb.png";

/// One row of the `ServerSelectionList`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// `ServerListEntryNormal` (or `ServerListEntryPinned`) by list index.
    Server(usize),
    /// `ServerListEntryLanScan`.
    LanScan,
    /// `ServerListEntryLanDetected` by LAN index.
    Lan(usize),
}

/// Which dialog the multiplayer screen is waiting on (`field_146807_u` …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Delete,
    Direct,
    Add,
    Edit,
}

/// A loaded server icon.
struct Icon {
    texture: TextureId,
    data: String,
}

/// `GuiMultiplayer`.
pub struct Multiplayer {
    view: View,
    list: ServerList,
    lan: Vec<LanServer>,
    detector: Option<LanDetector>,
    pinger: Pinger,
    pings: HashMap<String, Arc<Mutex<PingState>>>,
    icons: HashMap<String, Icon>,
    slots: SlotList,
    selected: Option<usize>,
    buttons: Vec<Button>,
    initialised: bool,
    pending: Option<Pending>,
    /// `field_146811_z`: the server being added, edited or joined directly.
    editing: ServerData,
    tooltip: Option<String>,
    last_click: (Option<usize>, i64),
    action: Option<Action>,
}

impl Multiplayer {
    pub fn new() -> Self {
        Multiplayer {
            view: View::default(),
            list: ServerList::default(),
            lan: Vec::new(),
            detector: None,
            pinger: Pinger::new(),
            pings: HashMap::new(),
            icons: HashMap::new(),
            slots: SlotList::new(0, 0, 0, 0, 36),
            selected: None,
            buttons: Vec::new(),
            initialised: false,
            pending: None,
            editing: ServerData::default(),
            tooltip: None,
            last_click: (None, 0),
            action: None,
        }
    }

    /// `ServerSelectionList.func_148180_b` over all rows.
    fn entries(&self) -> Vec<Entry> {
        let mut e: Vec<Entry> = (0..self.list.servers.len()).map(Entry::Server).collect();
        e.push(Entry::LanScan);
        e.extend((0..self.lan.len()).map(Entry::Lan));
        e
    }

    fn entry(&self, i: Option<usize>) -> Option<Entry> {
        i.and_then(|i| self.entries().get(i).copied())
    }

    /// `func_146790_a`: select a row and update the buttons.
    fn select(&mut self, i: Option<usize>) {
        self.selected = i;
        let e = self.entry(i);
        let any = e.is_some_and(|e| e != Entry::LanScan);
        let normal = matches!(e, Some(Entry::Server(_)));
        for b in &mut self.buttons {
            match b.id {
                1 => b.enabled = any,
                7 | 2 => b.enabled = normal,
                _ => {}
            }
        }
    }

    /// `func_146791_a`: join, via the unsafe-server warning if listed.
    fn connect(&mut self, data: ServerData) -> Action {
        match servers::unsafe_server(&data.ip) {
            Some((reason, action)) => Action::Open(Box::new(UnsafeServerWarning::new(
                data,
                reason.to_string(),
                action == UnsafeAction::Block,
            ))),
            None => Action::Open(Box::new(Connecting::new(data))),
        }
    }

    /// `func_146796_h`: join the selected row.
    fn join_selected(&mut self) -> Action {
        match self.entry(self.selected) {
            Some(Entry::Server(i)) => {
                let d = self.list.servers[i].clone();
                self.connect(d)
            }
            Some(Entry::Lan(i)) => {
                let s = &self.lan[i];
                let d = ServerData {
                    lan: true,
                    ..ServerData::new(s.motd.clone(), s.address.clone())
                };
                self.connect(d)
            }
            _ => Action::None,
        }
    }

    fn can_move_up(&self, i: usize) -> bool {
        i > 0 && !self.list.servers[i - 1].dont_save
    }

    /// `lIIIIIIIIIlIllIIllIlIIlIl`: the reference client requires the row
    /// to not be the first one here too, so the top server has no down
    /// arrow (Shift+Down still moves it).
    fn can_move_down(&self, i: usize) -> bool {
        i > 0 && i + 1 < self.list.servers.len()
    }

    fn move_server(&mut self, i: usize, up: bool) {
        let j = if up { i - 1 } else { i + 1 };
        self.list.swap(i, j);
        self.select(Some(j));
        let d = self.slots.slot_height as f32;
        self.slots.amount_scrolled += if up { -d } else { d };
    }

    fn action_performed(&mut self, ctx: &mut Ctx, id: i32) -> Action {
        let sel = self.entry(self.selected);
        match (id, sel) {
            (2, Some(Entry::Server(i))) => {
                self.pending = Some(Pending::Delete);
                let name = self.list.servers[i].name.clone();
                Action::Open(Box::new(YesNo::new(
                    ctx.tr("selectServer.deleteQuestion"),
                    format!("'{name}' {}", ctx.tr("selectServer.deleteWarning")),
                    ctx.tr("selectServer.deleteButton"),
                    ctx.tr("gui.cancel"),
                    i as i32,
                )))
            }
            (1, _) => self.join_selected(),
            (4, _) => {
                self.pending = Some(Pending::Direct);
                self.editing = ServerData::new(ctx.tr("selectServer.defaultName"), "");
                Action::Open(Box::new(DirectConnect::new()))
            }
            (3, _) => {
                self.pending = Some(Pending::Add);
                self.editing = ServerData::new(ctx.tr("selectServer.defaultName"), "");
                Action::Open(Box::new(AddServer::new(self.editing.clone())))
            }
            (7, Some(Entry::Server(i))) => {
                self.pending = Some(Pending::Edit);
                self.editing = self.list.servers[i].clone();
                Action::Open(Box::new(AddServer::new(self.editing.clone())))
            }
            // Cancel: `displayGuiScreen(new VanillaMenu())`, which opens
            // the configured title screen.
            (0, _) => Action::CloseAll,
            // Refresh: `new GuiMultiplayer(parent)`.
            (8, _) => Action::Replace(Box::new(Multiplayer::new())),
            _ => Action::None,
        }
    }

    /// Keep the icon texture in step with the stored icon
    /// (`ServerListEntryNormal.func_148297_b`).
    fn update_icon(&mut self, ctx: &mut Ctx, i: usize) {
        let ip = self.list.servers[i].ip.clone();
        if let Some(st) = self.pings.get(&ip).map(|p| p.lock().unwrap().clone())
            && st.icon_reported
            && st.icon != self.list.servers[i].icon
        {
            self.list.servers[i].icon = st.icon.clone();
            self.list.save();
        }
        let data = self.list.servers[i].icon.clone();
        let current = self.icons.get(&ip).map(|i| i.data.clone());
        if data == current {
            return;
        }
        if let Some(old) = self.icons.remove(&ip) {
            ctx.gpu.gui.delete(old.texture);
        }
        let Some(b64) = data else { return };
        let decoded = base64_decode(&b64)
            .and_then(|bytes| {
                image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()
            })
            .map(|img| img.to_rgba8())
            .filter(|img| img.width() == 64 && img.height() == 64);
        match decoded {
            Some(img) => {
                let gpu = &mut ctx.gpu;
                let texture = gpu.gui.create_texture(
                    gpu.device,
                    gpu.queue,
                    64,
                    64,
                    img.as_raw(),
                    Filter::Nearest,
                );
                self.icons.insert(ip, Icon { texture, data: b64 });
            }
            None => {
                let s = &self.list.servers[i];
                tracing::error!("Invalid icon for server {} ({})", s.name, s.ip);
                self.list.servers[i].icon = None;
            }
        }
    }
}

impl Default for Multiplayer {
    fn default() -> Self {
        Self::new()
    }
}

/// The per-frame data a row needs.
struct Rows<'a> {
    screen_w: i32,
    list_w: i32,
    entries: Vec<Entry>,
    servers: &'a ServerList,
    lan: &'a [LanServer],
    pings: &'a mut HashMap<String, Arc<Mutex<PingState>>>,
    pinger: &'a mut Pinger,
    icons: &'a HashMap<String, Icon>,
    selected: Option<usize>,
    hovered: Option<usize>,
    can_up: Vec<bool>,
    can_down: Vec<bool>,
    tooltip: Option<String>,
    touchscreen: bool,
}

impl SlotSource for Rows<'_> {
    fn size(&self) -> usize {
        self.entries.len()
    }

    fn is_selected(&self, i: usize) -> bool {
        self.selected == Some(i)
    }

    fn draw_slot(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        i: usize,
        x: i32,
        y: i32,
        h: i32,
        mx: i32,
        my: i32,
    ) {
        let w = self.list_w;
        match self.entries[i] {
            Entry::LanScan => {
                let f = &ctx.fonts.vanilla;
                let y0 = y + h / 2 - f.font_height / 2;
                let t = ctx.tr("lanServer.scanning");
                f.draw(
                    l,
                    &t,
                    (self.screen_w / 2 - f.string_width(&t) / 2) as f32,
                    y0 as f32,
                    0xFFFFFF,
                );
                let dots = match (ctx.now / 300).rem_euclid(4) {
                    1 | 3 => "o O o",
                    2 => "o o O",
                    _ => "O o o",
                };
                f.draw(
                    l,
                    dots,
                    (self.screen_w / 2 - f.string_width(dots) / 2) as f32,
                    (y0 + f.font_height) as f32,
                    8_421_504,
                );
            }
            Entry::Lan(n) => {
                let s = &self.lan[n];
                let f = &ctx.fonts.vanilla;
                f.draw(
                    l,
                    &ctx.tr("lanServer.title"),
                    (x + 35) as f32,
                    (y + 1) as f32,
                    0xFFFFFF,
                );
                f.draw(l, &s.motd, (x + 35) as f32, (y + 12) as f32, 8_421_504);
                f.draw(l, &s.address, (x + 35) as f32, (y + 23) as f32, 3_158_064);
            }
            Entry::Server(n) => self.draw_server(l, ctx, i, n, x, y, w, mx, my),
        }
    }
}

impl Rows<'_> {
    /// `ServerListEntryNormal.func_148279_a`.
    #[allow(clippy::too_many_arguments)]
    fn draw_server(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        row: usize,
        n: usize,
        x: i32,
        y: i32,
        w: i32,
        mx: i32,
        my: i32,
    ) {
        let data = &self.servers.servers[n];
        let slot = self
            .pings
            .entry(data.ip.clone())
            .or_insert_with(|| self.pinger.submit(&data.ip))
            .clone();
        let st = slot.lock().unwrap().clone();

        if ServerData::is_cheatbreaker(&st) {
            let tex = ctx.texture(CB_ICON);
            l.bind(tex);
            l.textured(
                (x - 20) as f32,
                (y + 14) as f32,
                16.0,
                8.0,
                0.0,
                0.0,
                1.0,
                1.0,
            );
            l.bind(TextureId::WHITE);
        }
        // 1.8 servers are spoken to in their own protocol.
        let too_new = st.version > mc_protocol::PROTOCOL_VERSION
            && st.version != mc_protocol::v47::PROTOCOL_VERSION;
        let too_old = st.version < mc_protocol::PROTOCOL_VERSION;
        let mismatch = too_new || too_old;
        let f = &ctx.fonts.vanilla;
        f.draw(l, &data.name, (x + 35) as f32, (y + 1) as f32, 0xFFFFFF);
        for (k, line) in f.wrap(&st.motd, w - 32 - 2).iter().take(2).enumerate() {
            f.draw(
                l,
                line,
                (x + 35) as f32,
                (y + 12 + f.font_height * k as i32) as f32,
                8_421_504,
            );
        }
        let right = if mismatch {
            format!("\u{a7}4{}", st.game_version)
        } else {
            st.population.clone()
        };
        let rw = f.string_width(&right);
        f.draw(
            l,
            &right,
            (x + w - rw - 15 - 2) as f32,
            (y + 1) as f32,
            8_421_504,
        );
        let (mut u, v_index, status, players) = if mismatch {
            (
                0,
                5,
                if too_new {
                    "Client out of date!"
                } else {
                    "Server out of date!"
                }
                .to_string(),
                st.player_list.clone(),
            )
        } else if st.ping != -2 {
            let v = match st.ping {
                p if p < 0 => 5,
                p if p < 150 => 0,
                p if p < 300 => 1,
                p if p < 600 => 2,
                p if p < 1000 => 3,
                _ => 4,
            };
            if st.ping < 0 {
                (0, v, "(no connection)".to_string(), None)
            } else {
                (0, v, format!("{}ms", st.ping), st.player_list.clone())
            }
        } else {
            let mut v = ((ctx.now / 100 + row as i64 * 2) & 7) as i32;
            if v > 4 {
                v = 8 - v;
            }
            (1, v, "Pinging...".to_string(), None)
        };
        if u > 1 {
            u = 1;
        }
        let icons = ctx.texture(ICONS);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.bind(icons);
        l.textured_sized(
            (x + w - 15) as f32,
            y as f32,
            (u * 10) as f32,
            (176 + v_index * 8) as f32,
            10.0,
            8.0,
            256.0,
            256.0,
        );
        let icon = match self.icons.get(&data.ip) {
            Some(i) => i.texture,
            None => ctx.texture(UNKNOWN_SERVER),
        };
        l.bind(icon);
        l.textured_sized(x as f32, y as f32, 0.0, 0.0, 32.0, 32.0, 32.0, 32.0);
        l.bind(TextureId::WHITE);
        let (rx, ry) = (mx - x, my - y);
        if rx >= w - 15 && rx <= w - 5 && (0..=8).contains(&ry) {
            self.tooltip = Some(status);
        } else if rx >= w - rw - 15 - 2 && rx <= w - 15 - 2 && (0..=8).contains(&ry) {
            self.tooltip = players;
        }
        if self.touchscreen || self.hovered == Some(row) {
            let up = self.can_up[n];
            let down = self.can_down[n];
            let any = up || down;
            l.rect(
                x as f32,
                y as f32,
                (x + 32) as f32,
                (y + 32) as f32,
                0xA090_9090,
            );
            let tex = ctx.texture(SELECTION_BUTTONS);
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.bind(tex);
            let shift = if any { 6 } else { 0 };
            let join_v = if rx < if any { 16 } else { 32 } {
                32.0
            } else {
                0.0
            };
            l.textured_sized(
                (x - shift) as f32,
                y as f32,
                0.0,
                join_v,
                32.0,
                32.0,
                256.0,
                256.0,
            );
            if up {
                let v = if rx < 32 && rx > 16 && ry < 16 {
                    32.0
                } else {
                    0.0
                };
                l.textured_sized(x as f32, y as f32, 96.0, v, 32.0, 32.0, 256.0, 256.0);
            }
            if down {
                let v = if rx < 32 && rx > 16 && ry > 16 {
                    32.0
                } else {
                    0.0
                };
                l.textured_sized(x as f32, y as f32, 64.0, v, 32.0, 32.0, 256.0, 256.0);
            }
            l.bind(TextureId::WHITE);
        }
    }
}

impl Screen for Multiplayer {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        if !self.initialised {
            self.initialised = true;
            self.list = ServerList::load(ctx.game_dir);
            match LanDetector::start() {
                Ok(d) => self.detector = Some(d),
                Err(e) => tracing::warn!("Unable to start LAN server detection: {e}"),
            }
        }
        let scroll = self.slots.amount_scrolled;
        self.slots = SlotList::new(w, h, 32, h - 64, 36);
        self.slots.amount_scrolled = scroll;
        // ServerSelectionList: wider rows and the scroll bar moved right.
        self.slots.list_w = 220 + 85;
        self.slots.bar_offset = 124 + 30;
        self.buttons = vec![
            Button::new(7, w / 2 - 154, h - 28, 70, 20, ctx.tr("selectServer.edit")),
            Button::new(2, w / 2 - 74, h - 28, 70, 20, ctx.tr("selectServer.delete")),
            Button::new(
                1,
                w / 2 - 154,
                h - 52,
                100,
                20,
                ctx.tr("selectServer.select"),
            ),
            Button::new(
                4,
                w / 2 - 50,
                h - 52,
                100,
                20,
                ctx.tr("selectServer.direct"),
            ),
            Button::new(
                3,
                w / 2 + 4 + 50,
                h - 52,
                100,
                20,
                ctx.tr("selectServer.add"),
            ),
            Button::new(8, w / 2 + 4, h - 28, 70, 20, ctx.tr("selectServer.refresh")),
            Button::new(0, w / 2 + 4 + 76, h - 28, 75, 20, ctx.tr("gui.cancel")),
        ];
        self.select(self.selected);
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        if let Some(lan) = self.detector.as_ref().and_then(LanDetector::take_update) {
            self.lan = lan;
        }
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        for i in 0..self.list.servers.len() {
            self.update_icon(ctx, i);
        }
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let entries = self.entries();
        let hovered = self.slots.slot_at(entries.len(), mx, my);
        let n = self.list.servers.len();
        let can_up = (0..n).map(|i| self.can_move_up(i)).collect();
        let can_down = (0..n).map(|i| self.can_move_down(i)).collect();
        let mut rows = Rows {
            screen_w: w,
            list_w: self.slots.list_w,
            entries,
            servers: &self.list,
            lan: &self.lan,
            pings: &mut self.pings,
            pinger: &mut self.pinger,
            icons: &self.icons,
            selected: self.selected,
            hovered,
            can_up,
            can_down,
            tooltip: None,
            touchscreen: ctx.settings.touchscreen,
        };
        // Rows handle their own clicks (GuiListExtended), so the polled
        // click GuiSlot reports is ignored.
        let _ = self.slots.draw(&mut l, ctx, &mut rows, mx, my);
        self.tooltip = rows.tooltip.take();
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &ctx.tr("multiplayer.title"), w / 2, 20, 0xFFFFFF);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        if let Some(t) = &self.tooltip {
            let lines: Vec<String> = t.split('\n').map(str::to_string).collect();
            draw_hovering_text(&mut l, &ctx.fonts.vanilla, &lines, mx, my, w, h);
        }
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if let Some(id) = pressed_button(ctx, &self.buttons, mx, my, button) {
            return self.action_performed(ctx, id);
        }
        let entries = self.entries();
        let Some((i, rx, ry)) = self.slots.entry_at(entries.len(), mx, my) else {
            return Action::None;
        };
        match entries[i] {
            Entry::Server(n) => {
                // ServerListEntryNormal.func_148278_a
                self.select(Some(i));
                let double = self.last_click.0 == Some(i) && ctx.now - self.last_click.1 < 250;
                self.last_click = (Some(i), ctx.now);
                let mut action = if double {
                    self.join_selected()
                } else {
                    Action::None
                };
                let up = self.can_move_up(n);
                let down = self.can_move_down(n);
                if rx <= 32 {
                    if rx < if up || down { 16 } else { 32 } {
                        let d = self.list.servers[n].clone();
                        action = self.connect(d);
                        self.slots.enabled = false;
                    } else if rx > 16 && ry < 16 && up {
                        self.move_server(n, true);
                        self.slots.enabled = false;
                    } else if rx > 16 && ry > 16 && down {
                        self.move_server(n, false);
                        self.slots.enabled = false;
                    }
                }
                action
            }
            Entry::Lan(_) => {
                self.select(Some(i));
                let double = self.last_click.0 == Some(i) && ctx.now - self.last_click.1 < 250;
                self.last_click = (Some(i), ctx.now);
                if double {
                    self.join_selected()
                } else {
                    Action::None
                }
            }
            Entry::LanScan => Action::None,
        }
    }

    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, delta: f32) {
        self.slots.scroll(delta);
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, _ch: Option<char>) -> Action {
        let Some(sel) = self.selected else {
            return if key == Key::Escape {
                Action::CloseAll
            } else {
                Action::None
            };
        };
        let size = self.entries().len();
        let step = self.slots.slot_height as f32;
        match key {
            Key::Up => {
                if ctx.shift {
                    if sel > 0 && matches!(self.entry(Some(sel)), Some(Entry::Server(_))) {
                        self.move_server(sel, true);
                    }
                } else if sel > 0 {
                    self.select(Some(sel - 1));
                    self.slots.amount_scrolled -= step;
                    if self.entry(self.selected) == Some(Entry::LanScan) {
                        if sel - 1 > 0 {
                            self.select(Some(size - 1));
                            self.slots.amount_scrolled -= step;
                        } else {
                            self.select(None);
                        }
                    }
                } else {
                    self.select(None);
                }
                Action::None
            }
            Key::Down => {
                if ctx.shift {
                    if sel + 1 < self.list.servers.len() {
                        self.move_server(sel, false);
                    }
                } else if sel < size {
                    self.select(Some(sel + 1));
                    self.slots.amount_scrolled += step;
                    if self.entry(self.selected) == Some(Entry::LanScan) {
                        if sel + 1 < size - 1 {
                            self.select(Some(size + 1));
                            self.slots.amount_scrolled += step;
                        } else {
                            self.select(None);
                        }
                    }
                } else {
                    self.select(None);
                }
                Action::None
            }
            Key::Enter => {
                if self.buttons.iter().any(|b| b.id == 1 && b.enabled) {
                    self.action_performed(ctx, 1)
                } else {
                    Action::None
                }
            }
            Key::Escape => Action::CloseAll,
            _ => Action::None,
        }
    }

    fn confirm(&mut self, _ctx: &mut Ctx, result: bool, _id: i32) -> Action {
        let sel = self.entry(self.selected);
        match self.pending.take() {
            Some(Pending::Delete) => {
                if let (true, Some(Entry::Server(i))) = (result, sel) {
                    let ip = self.list.servers.remove(i).ip;
                    self.pings.remove(&ip);
                    self.list.save();
                    self.select(None);
                }
                Action::None
            }
            Some(Pending::Direct) => {
                if result {
                    let d = self.editing.clone();
                    self.action = Some(self.connect(d));
                }
                Action::None
            }
            Some(Pending::Add) => {
                if result {
                    self.list.servers.push(self.editing.clone());
                    self.list.save();
                    self.select(None);
                }
                Action::None
            }
            Some(Pending::Edit) => {
                if let (true, Some(Entry::Server(i))) = (result, sel) {
                    let old_ip = self.list.servers[i].ip.clone();
                    self.list.servers[i] = self.editing.clone();
                    if old_ip != self.editing.ip {
                        self.pings.remove(&old_ip);
                    }
                    self.list.save();
                }
                Action::None
            }
            None => Action::None,
        }
    }

    fn reply(
        &mut self,
        ctx: &mut Ctx,
        result: bool,
        id: i32,
        data: Box<dyn std::any::Any>,
    ) -> Action {
        if let Ok(d) = data.downcast::<ServerData>() {
            if self.pending == Some(Pending::Direct) {
                self.editing.ip = d.ip;
            } else {
                self.editing = *d;
            }
        }
        self.confirm(ctx, result, id)
    }

    fn take_action(&mut self) -> Action {
        self.action.take().unwrap_or(Action::None)
    }

    fn removed(&mut self, ctx: &mut Ctx) {
        self.detector = None;
        self.pinger.cancel();
        for (_, i) in self.icons.drain() {
            ctx.gpu.gui.delete(i.texture);
        }
    }
}

/// `parent.confirmClicked(ok, 0)` from the add/edit/direct dialogs, with
/// the edited server (Java mutates the shared `ServerData`).
fn finish_edit(data: Option<ServerData>) -> Action {
    match data {
        Some(d) => Action::Reply(true, 0, Box::new(d)),
        None => Action::Confirm(false, 0),
    }
}

/// `GuiScreenAddServer`.
pub struct AddServer {
    view: View,
    data: ServerData,
    name: TextField,
    ip: TextField,
    buttons: Vec<Button>,
    initialised: bool,
}

impl AddServer {
    pub fn new(data: ServerData) -> Self {
        AddServer {
            view: View::default(),
            data,
            name: TextField::new(0, 0, 200, 20),
            ip: TextField::new(0, 0, 200, 20),
            buttons: Vec::new(),
            initialised: false,
        }
    }

    fn resource_label(&self, ctx: &Ctx) -> String {
        format!(
            "{}: {}",
            ctx.tr("addServer.resourcePack"),
            ctx.tr(self.data.resource_mode.key())
        )
    }

    fn update_done(&mut self) {
        let ok = !self.ip.text.is_empty() && !self.name.text.is_empty();
        self.buttons[0].enabled = ok;
    }

    fn action(&mut self, ctx: &mut Ctx, id: i32) -> Action {
        match id {
            2 => {
                self.data.resource_mode = self.data.resource_mode.next();
                self.buttons[2].text = self.resource_label(ctx);
                Action::None
            }
            1 => finish_edit(None),
            0 if self.buttons[0].enabled => {
                self.data.name = self.name.text.clone();
                self.data.ip = self.ip.text.clone();
                finish_edit(Some(self.data.clone()))
            }
            _ => Action::None,
        }
    }
}

impl Screen for AddServer {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.buttons = vec![
            Button::wide(0, w / 2 - 100, h / 4 + 96 + 18, ctx.tr("addServer.add")),
            Button::wide(1, w / 2 - 100, h / 4 + 120 + 18, ctx.tr("gui.cancel")),
            Button::wide(2, w / 2 - 100, h / 4 + 72, self.resource_label(ctx)),
        ];
        let (name, ip) = if self.initialised {
            (self.name.text.clone(), self.ip.text.clone())
        } else {
            (self.data.name.clone(), self.data.ip.clone())
        };
        let focus_ip = self.initialised && self.ip.focused;
        self.initialised = true;
        self.name = TextField::new(w / 2 - 100, 66, 200, 20);
        self.name.focused = !focus_ip;
        self.name.set_text(&name);
        self.ip = TextField::new(w / 2 - 100, 106, 200, 20);
        self.ip.max_length = 128;
        self.ip.focused = focus_ip;
        self.ip.set_text(&ip);
        self.update_done();
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.ip.tick();
        self.name.tick();
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        let f = &ctx.fonts.vanilla;
        f.draw_centered(&mut l, &ctx.tr("addServer.title"), w / 2, 17, 0xFFFFFF);
        f.draw_with_shadow(
            &mut l,
            &ctx.tr("addServer.enterName"),
            (w / 2 - 100) as f32,
            53.0,
            10_526_880,
        );
        f.draw_with_shadow(
            &mut l,
            &ctx.tr("addServer.enterIp"),
            (w / 2 - 100) as f32,
            94.0,
            10_526_880,
        );
        self.name.draw(&mut l, f);
        self.ip.draw(&mut l, f);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        let a = match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(id) => self.action(ctx, id),
            None => Action::None,
        };
        self.ip.mouse_clicked(&ctx.fonts.vanilla, mx, my);
        self.name.mouse_clicked(&ctx.fonts.vanilla, mx, my);
        a
    }

    /// Escape does nothing here (the screen does not call the default).
    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        self.name.key(ctx, key, ch);
        self.ip.key(ctx, key, ch);
        if key == Key::Tab {
            self.name.focused = !self.name.focused;
            self.ip.focused = !self.ip.focused;
        }
        let a = if key == Key::Enter {
            self.action(ctx, 0)
        } else {
            Action::None
        };
        self.update_done();
        a
    }
}

/// `GuiScreenServerList`: direct connect.
pub struct DirectConnect {
    view: View,
    field: TextField,
    buttons: Vec<Button>,
    initialised: bool,
}

impl DirectConnect {
    pub fn new() -> Self {
        DirectConnect {
            view: View::default(),
            field: TextField::new(0, 0, 200, 20),
            buttons: Vec::new(),
            initialised: false,
        }
    }

    fn update_done(&mut self) {
        self.buttons[0].enabled = !self.field.text.is_empty();
    }

    fn action(&mut self, id: i32) -> Action {
        match id {
            1 => finish_edit(None),
            0 if self.buttons[0].enabled => {
                finish_edit(Some(ServerData::new("", self.field.text.clone())))
            }
            _ => Action::None,
        }
    }
}

impl Default for DirectConnect {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for DirectConnect {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.buttons = vec![
            Button::wide(
                0,
                w / 2 - 100,
                h / 4 + 96 + 12,
                ctx.tr("selectServer.select"),
            ),
            Button::wide(1, w / 2 - 100, h / 4 + 120 + 12, ctx.tr("gui.cancel")),
        ];
        let text = if self.initialised {
            self.field.text.clone()
        } else {
            ctx.settings.last_server.clone()
        };
        self.initialised = true;
        self.field = TextField::new(w / 2 - 100, 116, 200, 20);
        self.field.max_length = 128;
        self.field.focused = true;
        self.field.set_text(&text);
        self.update_done();
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.field.tick();
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        let f = &ctx.fonts.vanilla;
        f.draw_centered(&mut l, &ctx.tr("selectServer.direct"), w / 2, 20, 0xFFFFFF);
        f.draw_with_shadow(
            &mut l,
            &ctx.tr("addServer.enterIp"),
            (w / 2 - 100) as f32,
            100.0,
            10_526_880,
        );
        self.field.draw(&mut l, f);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        let a = match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(id) => self.action(id),
            None => Action::None,
        };
        self.field.mouse_clicked(&ctx.fonts.vanilla, mx, my);
        a
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        if self.field.key(ctx, key, ch) {
            self.update_done();
            Action::None
        } else if key == Key::Enter {
            self.action(0)
        } else {
            Action::None
        }
    }

    /// `onGuiClosed`: remember the address.
    fn removed(&mut self, ctx: &mut Ctx) {
        ctx.settings.last_server = self.field.text.clone();
        super::options_screens::save(ctx);
    }
}

/// CheatBreaker's `UnsafeServerWarningGUI`.
pub struct UnsafeServerWarning {
    view: View,
    data: ServerData,
    reason: String,
    blocked: bool,
    opened: Option<i64>,
}

impl UnsafeServerWarning {
    pub fn new(data: ServerData, reason: String, blocked: bool) -> Self {
        UnsafeServerWarning {
            view: View::default(),
            data,
            reason,
            blocked,
            opened: None,
        }
    }

    fn seconds_left(&self, now: i64) -> i64 {
        match self.opened {
            None => 10,
            Some(t) => (10_999 - (now - t)) / 1000,
        }
    }

    fn leave_text(&self) -> &'static str {
        if self.blocked {
            "Leave"
        } else {
            "Get me out of here!"
        }
    }

    /// The hit boxes of the two text buttons (leave, continue).
    fn hits(&self, ctx: &Ctx, mx: i32, my: i32) -> (bool, bool) {
        let (w, h) = (self.view.width, self.view.height);
        let f2 = 0.5_f32;
        let lw = ctx.fonts.vanilla.string_width(self.leave_text()) as f32;
        let cont = mx > w / 2 + 20 && mx < w / 2 + 140 && my > h / 2 + 40 && my < h / 2 + 50;
        let lx = if self.blocked {
            w / 2 - 20
        } else {
            w / 2 - 130
        };
        let leave =
            mx > lx && (mx as f32) < lx as f32 + lw / f2 && my > h / 2 + 30 && my < h / 2 + 42;
        (leave, cont)
    }
}

/// `WordWrap.from(text).maxWidth(50).insertHyphens(false).wrap()`:
/// greedy wrapping at 50 characters on spaces.
pub fn word_wrap(text: &str, max: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let extra = if line.is_empty() { 0 } else { 1 };
            if !line.is_empty() && line.chars().count() + extra + word.chars().count() > max {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines
}

impl Screen for UnsafeServerWarning {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        self.opened.get_or_insert(ctx.now);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let n3 = self.seconds_left(ctx.now);
        let (leave_hover, cont_hover) = self.hits(ctx, mx, my);
        super::render_util::rounded_rect(
            &mut l,
            (w / 2 - 140) as f64,
            (h / 2 - 100) as f64,
            (w / 2 + 140) as f64,
            (h / 2 + 50) as f64,
            8.0,
            0x4FFF_0000,
        );
        let f = &ctx.fonts.vanilla;
        if !self.blocked {
            let s = 0.52_f32;
            let cont = format!(
                "I understand the risk, continue anyways {}",
                if n3 > 0 {
                    format!("({n3})")
                } else {
                    String::new()
                }
            );
            let color = if cont_hover {
                0xFFFF_FFFF
            } else if n3 <= 0 {
                0xFFE2_E2E2
            } else {
                0xFFB2_B2B2
            };
            l.push();
            l.scale(s, s, s);
            f.draw_with_shadow(
                &mut l,
                &cont,
                (((w / 2 + 20) as f32 / s) as i32) as f32,
                (((h / 2 + 40) as f32 / s) as i32) as f32,
                color,
            );
            l.pop();
        }
        let lines = word_wrap(&self.reason, 50);
        let mut index = 0;
        for line in &lines {
            f.draw_centered(&mut l, line, w / 2, h / 2 - 70 + index * 20, 0xFFFF_FFFF);
            index += 1;
        }
        if !self.blocked {
            f.draw_centered(
                &mut l,
                "Join at \u{a7}lyour own\u{a7}r risk!",
                w / 2,
                h / 2 - 70 + index * 20,
                0xFFFF_FFFF,
            );
        }
        let title = if self.blocked {
            "THIS SERVER IS \u{a7}cBLOCKED"
        } else {
            "WARNING!"
        };
        f.draw_centered(&mut l, title, w / 2, h / 2 - 90, 0xFFFF_FFFF);
        let leave_color = if leave_hover {
            0xFFFF_FFFF
        } else {
            0xFFE2_E2E2
        };
        if self.blocked {
            f.draw_centered(&mut l, self.leave_text(), w / 2, h / 2 + 30, leave_color);
        } else {
            f.draw_with_shadow(
                &mut l,
                self.leave_text(),
                (w / 2 - 130) as f32,
                (h / 2 + 30) as f32,
                leave_color,
            );
        }
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), _button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        let (leave, cont) = self.hits(ctx, mx, my);
        if leave {
            ctx.play("gui.button.press");
            return Action::Back;
        }
        if cont && !self.blocked {
            ctx.play("gui.button.press");
            if self.seconds_left(ctx.now) <= 0 {
                return Action::Replace(Box::new(Connecting::new(self.data.clone())));
            }
        }
        Action::None
    }
}

/// How a connection attempt ended.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // one per connection attempt
enum Outcome {
    /// `GuiDisconnected(parent, title, reason)`.
    Failed {
        title: &'static str,
        reason: Component,
    },
    /// `NetHandlerLoginClient.handleLoginSuccess`: the connection moved to
    /// the PLAY state, for a `NetHandlerPlayClient` to take over.
    Joined(Box<Joined>),
}

/// A server that let the player in: the connection, now in the PLAY
/// state, and who the server says the player is.
#[derive(Debug)]
pub struct Joined {
    pub stream: std::net::TcpStream,
    /// The ciphers an online-mode login turned on.
    pub ciphers: Option<crate::net::Ciphers>,
    /// The protocol the server speaks.
    pub wire: crate::net::Wire,
    pub server: ServerData,
    /// `GameProfile` from `S02PacketLoginSuccess`.
    pub uuid: String,
    pub name: String,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // one per connection screen
enum ConnState {
    Connecting,
    Authorizing,
    Done(Outcome),
}

fn translated(key: &str, args: Vec<Component>) -> Component {
    Component {
        content: Content::Translate {
            key: key.to_string(),
            with: args,
        },
        style: Default::default(),
        extra: Vec::new(),
    }
}

/// `GuiConnecting`: pings the server (the reference client waits for the
/// ping to learn whether it is a CheatBreaker server), then starts the
/// login.
pub struct Connecting {
    view: View,
    data: ServerData,
    state: Arc<Mutex<ConnState>>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    started: bool,
    buttons: Vec<Button>,
}

impl Connecting {
    pub fn new(data: ServerData) -> Self {
        Connecting {
            view: View::default(),
            data,
            state: Arc::new(Mutex::new(ConnState::Connecting)),
            cancelled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            started: false,
            buttons: Vec::new(),
        }
    }

    fn start(&mut self, session: Session, accounts: Arc<Mutex<AccountStore>>) {
        let data = self.data.clone();
        let state = self.state.clone();
        let cancelled = self.cancelled.clone();
        std::thread::Builder::new()
            .name("Server Connector".into())
            .spawn(move || {
                let outcome = connect(&data, &session, &accounts, &state, &cancelled);
                if !cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                    *state.lock().unwrap() = ConnState::Done(outcome);
                }
            })
            .ok();
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The session's access token, renewed first when it belongs to a saved
/// account whose token has run out.
fn current_token(
    session: &Session,
    accounts: &Mutex<AccountStore>,
    http: &crate::http::Client,
) -> Option<String> {
    if let Some(id) = session.profile_id() {
        let saved = accounts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .is_some();
        if saved {
            match crate::accounts::renew(accounts, &id, http, now_ms()) {
                Ok(a) => return Some(a.access_token),
                Err(e) => tracing::warn!("Could not renew {}'s session: {e}", session.username),
            }
        }
    }
    session.token.clone()
}

/// `NetHandlerLoginClient.handleEncryptionRequest`: tell the session
/// service about the join (`joinServer`; a LAN server lets it fail), send
/// `C01PacketEncryptionResponse`, then read the server's answer through
/// the cipher (`enableEncryption`).
fn encrypted_login(
    stream: &mut std::net::TcpStream,
    data: &ServerData,
    session: &Session,
    accounts: &Mutex<AccountStore>,
    request: (&str, &[u8], &[u8]),
    wire: &crate::net::Wire,
) -> Result<(LoginReply, crate::net::Ciphers), Box<Outcome>> {
    use mc_protocol::crypt::{Cfb8, CipherReader, RsaPublicKey, new_shared_key, server_id_hash};
    let (server_id, public_key, verify_token) = request;
    let internal = |e: &dyn std::fmt::Display| {
        Box::new(Outcome::Failed {
            title: "connect.failed",
            reason: translated(
                "disconnect.genericReason",
                vec![Component::text(format!("Internal Exception: {e}"))],
            ),
        })
    };
    let login_failed = |info: Component| {
        Box::new(Outcome::Failed {
            title: "connect.failed",
            reason: translated("disconnect.loginFailedInfo", vec![info]),
        })
    };
    let secret = new_shared_key().map_err(|e| internal(&e))?;
    let key = RsaPublicKey::from_der(public_key).map_err(|e| internal(&e))?;
    let hash = server_id_hash(server_id, public_key, &secret);
    let joined = match crate::http::Client::new() {
        Ok(http) => {
            let token = current_token(session, accounts, &http);
            auth::join_server(
                &http,
                token.as_deref(),
                session.profile_id().as_deref(),
                &hash,
            )
        }
        Err(_) => Err(JoinError::Unavailable),
    };
    if !data.lan {
        match joined {
            Ok(()) => {}
            Err(JoinError::Unavailable) => {
                return Err(login_failed(translated(
                    "disconnect.loginFailedInfo.serversUnavailable",
                    vec![],
                )));
            }
            Err(JoinError::InvalidCredentials) => {
                return Err(login_failed(translated(
                    "disconnect.loginFailedInfo.invalidSession",
                    vec![],
                )));
            }
            Err(JoinError::Other(message)) => return Err(login_failed(Component::text(message))),
        }
    }
    match wire {
        crate::net::Wire::V47(t) => {
            mc_protocol::v47::send_encryption_response(stream, t, &key, &secret, verify_token)
        }
        crate::net::Wire::V5 => {
            mc_protocol::login::send_encryption_response(stream, &key, &secret, verify_token)
        }
    }
    .map_err(|e| internal(&e))?;
    let mut reader = CipherReader::new(&mut *stream, Cfb8::new(&secret));
    let reply = match wire {
        crate::net::Wire::V47(t) => mc_protocol::v47::read_login_reply(&mut reader, t),
        crate::net::Wire::V5 => mc_protocol::login::read_reply(&mut reader),
    }
    .map_err(|e| internal(&e))?;
    let (_, decrypt) = reader.into_parts();
    Ok((
        reply,
        crate::net::Ciphers {
            decrypt,
            encrypt: Cfb8::new(&secret),
        },
    ))
}

/// The connection thread of `GuiConnecting.func_146367_a`.
fn connect(
    data: &ServerData,
    session: &Session,
    accounts: &Mutex<AccountStore>,
    state: &Mutex<ConnState>,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Outcome {
    let ip = data.ip.as_str();
    use std::time::Duration;
    let addr = servers::ServerAddress::parse(ip, &servers::srv);
    tracing::info!("Connecting to {}, {}", addr.host, addr.port);
    let failed = |reason: String| Outcome::Failed {
        title: "connect.failed",
        reason: translated("disconnect.genericReason", vec![Component::text(reason)]),
    };
    let Some(sock) = servers::resolve(&addr.host, addr.port) else {
        return failed("Unknown host".into());
    };
    let ping = servers::ping(ip, Duration::from_secs(5));
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return failed("Aborted".into());
    }
    let protocol = if ServerData::is_cheatbreaker(&ping) {
        -1332
    } else {
        mc_protocol::PROTOCOL_VERSION
    };
    // A server that answered the ping with a newer protocol (and so does
    // not take 1.7.10 clients), or that refused 1.7.10 before, is spoken to
    // as a 1.8 client.
    static NEEDS_1_8: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let known = NEEDS_1_8.lock().unwrap().iter().any(|s| s == ip);
    let v47 = || crate::net::Wire::V47(std::sync::Arc::new(mc_protocol::v47::Translator::new()));
    let as_1_8 = protocol == mc_protocol::PROTOCOL_VERSION && (ping.version > protocol || known);
    if as_1_8 {
        tracing::info!("Server is protocol {}, connecting as 1.8", ping.version);
        return login(
            sock,
            &addr,
            data,
            session,
            accounts,
            state,
            cancelled,
            protocol,
            v47(),
        )
        .0;
    }
    let (outcome, refused) = login(
        sock,
        &addr,
        data,
        session,
        accounts,
        state,
        cancelled,
        protocol,
        crate::net::Wire::V5,
    );
    // A 1.8 server whose ping claims 1.7.10 (some proxies echo the client's
    // version) turns 1.7.10 away at login: try again as 1.8, and keep its
    // answer only if that gets further.
    if refused && protocol == mc_protocol::PROTOCOL_VERSION {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return outcome;
        }
        tracing::info!("Refused as 1.7.10, trying again as 1.8");
        let (second, refused_again) = login(
            sock,
            &addr,
            data,
            session,
            accounts,
            state,
            cancelled,
            protocol,
            v47(),
        );
        if !refused_again {
            NEEDS_1_8.lock().unwrap().push(ip.to_string());
            return second;
        }
    }
    outcome
}

/// One login attempt over a new connection, speaking `wire`. The flag says
/// whether the server turned the client away before encryption (a kick at
/// login, or the connection dropped), which a server that wants another
/// protocol does.
#[allow(clippy::too_many_arguments)]
fn login(
    sock: std::net::SocketAddr,
    addr: &servers::ServerAddress,
    data: &ServerData,
    session: &Session,
    accounts: &Mutex<AccountStore>,
    state: &Mutex<ConnState>,
    cancelled: &std::sync::atomic::AtomicBool,
    protocol: i32,
    wire: crate::net::Wire,
) -> (Outcome, bool) {
    use std::time::Duration;
    let failed = |reason: String| Outcome::Failed {
        title: "connect.failed",
        reason: translated("disconnect.genericReason", vec![Component::text(reason)]),
    };
    let mut stream = match std::net::TcpStream::connect_timeout(&sock, Duration::from_secs(30)) {
        Ok(s) => s,
        Err(e) => return (failed(format!("java.net.ConnectException: {e}")), true),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_nodelay(true);
    *state.lock().unwrap() = ConnState::Authorizing;
    let first = match &wire {
        crate::net::Wire::V47(t) => {
            mc_protocol::v47::login_start(&mut stream, t, &addr.host, addr.port, &session.username)
        }
        crate::net::Wire::V5 => mc_protocol::login::start(
            &mut stream,
            protocol,
            &addr.host,
            addr.port,
            &session.username,
        ),
    };
    let reply = match first {
        Ok(LoginReply::EncryptionRequest {
            server_id,
            public_key,
            verify_token,
        }) => {
            let request = (server_id.as_str(), &public_key[..], &verify_token[..]);
            match encrypted_login(&mut stream, data, session, accounts, request, &wire) {
                Ok((reply, ciphers)) => Ok((reply, Some(ciphers))),
                Err(outcome) => return (*outcome, false),
            }
        }
        other => other.map(|reply| (reply, None)),
    };
    match reply {
        Ok((LoginReply::Disconnect(reason), ciphers)) => (
            Outcome::Failed {
                title: "connect.failed",
                reason,
            },
            ciphers.is_none(),
        ),
        Ok((LoginReply::Success { uuid, name }, ciphers)) => {
            if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = stream.shutdown(std::net::Shutdown::Both);
                return (failed("Aborted".into()), false);
            }
            (
                Outcome::Joined(Box::new(Joined {
                    stream,
                    ciphers,
                    wire,
                    server: data.clone(),
                    uuid,
                    name,
                })),
                false,
            )
        }
        // A second request once the connection is encrypted.
        Ok((LoginReply::EncryptionRequest { .. }, _)) => {
            (failed("Unexpected encryption request".into()), false)
        }
        Err(e) => (failed(e.to_string()), true),
    }
}

impl Screen for Connecting {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.buttons = vec![Button::wide(
            0,
            w / 2 - 100,
            h / 2 + 50,
            ctx.tr("gui.cancel"),
        )];
        if !self.started {
            self.started = true;
            self.start(ctx.session.clone(), ctx.accounts.clone());
        }
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let key = match *self.state.lock().unwrap() {
            ConnState::Connecting => "connect.connecting",
            _ => "connect.authorizing",
        };
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &ctx.tr(key), w / 2, h / 2 - 50, 0xFFFFFF);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if pressed_button(ctx, &self.buttons, mx, my, button) == Some(0) {
            self.cancelled
                .store(true, std::sync::atomic::Ordering::Relaxed);
            return Action::Back;
        }
        Action::None
    }

    fn key_typed(&mut self, _ctx: &mut Ctx, _key: Key, _ch: Option<char>) -> Action {
        Action::None
    }

    fn is_connecting(&self) -> bool {
        true
    }

    fn take_action(&mut self) -> Action {
        let mut state = self.state.lock().unwrap();
        if !matches!(&*state, ConnState::Done(_)) {
            return Action::None;
        }
        match std::mem::replace(&mut *state, ConnState::Authorizing) {
            ConnState::Done(Outcome::Failed { title, reason }) => Action::Replace(Box::new(
                Disconnected::new(title, reason, Some(self.data.clone())),
            )),
            ConnState::Done(Outcome::Joined(j)) => Action::JoinServer(j),
            _ => Action::None,
        }
    }
}

/// `GuiDisconnected`.
pub struct Disconnected {
    view: View,
    title_key: &'static str,
    reason: Component,
    lines: Vec<String>,
    server: Option<ServerData>,
    buttons: Vec<Button>,
}

impl Disconnected {
    pub fn new(title_key: &'static str, reason: Component, server: Option<ServerData>) -> Self {
        Disconnected {
            view: View::default(),
            title_key,
            reason,
            lines: Vec::new(),
            server,
            buttons: Vec::new(),
        }
    }
}

impl Screen for Disconnected {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        // The button row uses the line count of the previous init, as in
        // the reference client.
        let fh = ctx.fonts.vanilla.font_height;
        let n = h / 2 - 30
            + if self.lines.is_empty() {
                40
            } else {
                (self.lines.len() as i32 + 1) * fh
            };
        self.buttons = vec![
            Button::wide(0, w / 2 - 100, n + 12, ctx.tr("gui.toMenu")),
            Button::wide(1, w / 2 - 100, n + 36, "Reconnect"),
        ];
        let i18n = ctx.i18n;
        let text = self.reason.formatted_text(&|k| i18n.template(k));
        self.lines = ctx.fonts.vanilla.wrap(&text, w - 50);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let f = &ctx.fonts.vanilla;
        f.draw_centered(
            &mut l,
            &ctx.tr(self.title_key),
            w / 2,
            h / 2 - 50,
            11_184_810,
        );
        let mut y = h / 2 - 30;
        for line in &self.lines {
            f.draw_centered(&mut l, line, w / 2, y, 0xFFFFFF);
            y += f.font_height;
        }
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(0) => Action::Back,
            Some(1) => match &self.server {
                Some(d) => Action::Replace(Box::new(Connecting::new(d.clone()))),
                None => Action::None,
            },
            _ => Action::None,
        }
    }

    fn key_typed(&mut self, _ctx: &mut Ctx, _key: Key, _ch: Option<char>) -> Action {
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_wrap_breaks_at_fifty_columns() {
        let t = "This server is a test IP for warned servers and it has a long reason";
        let lines = word_wrap(t, 50);
        assert!(lines.iter().all(|l| l.chars().count() <= 50), "{lines:?}");
        assert_eq!(lines.join(" "), t);
        assert_eq!(word_wrap("short", 50), vec!["short"]);
    }
}
