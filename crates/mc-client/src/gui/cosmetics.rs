//! The cosmetics screen (capes and wings to wear) and the emote wheel.
//!
//! Both are the port's own (see [`crate::cb::cosmetics`]): CheatBreaker's
//! `GuiCosmetics` and `EmoteGUI` are not in the reference it follows.

use super::select_world::{draw_buttons, pressed_button};
use super::widgets::{Button, View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::cb::cosmetics::{self, CAPES, Emote, WINGS};
use mc_render::{DrawList, TextureId};

const TILE_W: i32 = 52;
const TILE_H: i32 = 58;
const GAP: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Capes,
    Wings,
}

/// The capes and wings, one tab each, as a grid of pictures: "None" first,
/// the one worn outlined. A click wears it.
pub struct CosmeticsScreen {
    view: View,
    buttons: Vec<Button>,
    tab: Tab,
    /// Rows scrolled past.
    scroll: i32,
}

impl Default for CosmeticsScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl CosmeticsScreen {
    pub fn new() -> Self {
        CosmeticsScreen {
            view: View::default(),
            buttons: Vec::new(),
            tab: Tab::Capes,
            scroll: 0,
        }
    }

    fn names(&self) -> &'static [&'static str] {
        match self.tab {
            Tab::Capes => CAPES,
            Tab::Wings => WINGS,
        }
    }

    /// The grid: its columns, where it starts and how many rows show.
    fn grid(&self) -> (i32, i32, i32, i32) {
        let (w, h) = (self.view.width, self.view.height);
        let cols = ((w - 20 + GAP) / (TILE_W + GAP)).clamp(1, 8);
        let left = (w - (cols * (TILE_W + GAP) - GAP)) / 2;
        let top = 58;
        let rows = ((h - 50 - top + GAP) / (TILE_H + GAP)).max(1);
        (cols, left, top, rows)
    }

    /// The tile under (`mx`, `my`): 0 is "None", then the names.
    fn tile_at(&self, mx: i32, my: i32) -> Option<usize> {
        let (cols, left, top, rows) = self.grid();
        if mx < left || my < top {
            return None;
        }
        let (c, r) = ((mx - left) / (TILE_W + GAP), (my - top) / (TILE_H + GAP));
        let inside = (mx - left) % (TILE_W + GAP) < TILE_W && (my - top) % (TILE_H + GAP) < TILE_H;
        if c >= cols || r >= rows || !inside {
            return None;
        }
        let i = ((r + self.scroll) * cols + c) as usize;
        (i <= self.names().len()).then_some(i)
    }

    fn max_scroll(&self) -> i32 {
        let (cols, _, _, rows) = self.grid();
        let total = (self.names().len() as i32 + 1 + cols - 1) / cols;
        (total - rows).max(0)
    }

    fn worn(&self, ctx: &Ctx) -> Option<String> {
        let w = &ctx.cb.cosmetics.worn;
        match self.tab {
            Tab::Capes => w.cape.clone(),
            Tab::Wings => w.wings.clone(),
        }
    }

    /// A cape's front (the 64 × 32 layout's `bipedCloak` face, whatever
    /// the texture's size) or a pair of wings' picture, centred in `x, y,
    /// w, h`.
    #[allow(clippy::too_many_arguments)]
    fn picture(&self, l: &mut DrawList, ctx: &mut Ctx, name: &str, x: f32, y: f32, w: f32, h: f32) {
        l.set_color(1.0, 1.0, 1.0, 1.0);
        match self.tab {
            Tab::Capes => {
                let tex = ctx.texture(&cosmetics::cape_texture(name));
                l.bind(tex);
                let (pw, ph) = (h * 10.0 / 16.0, h);
                l.textured(
                    x + (w - pw) / 2.0,
                    y,
                    pw,
                    ph,
                    1.0 / 64.0,
                    1.0 / 32.0,
                    11.0 / 64.0,
                    17.0 / 32.0,
                );
            }
            Tab::Wings => {
                let tex = ctx.texture(&cosmetics::wings_preview(name));
                l.bind(tex);
                let s = w.min(h);
                l.textured(
                    x + (w - s) / 2.0,
                    y + (h - s) / 2.0,
                    s,
                    s,
                    0.0,
                    0.0,
                    1.0,
                    1.0,
                );
            }
        }
    }
}

impl Screen for CosmeticsScreen {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        let mut capes = Button::new(0, w / 2 - 102, 28, 100, 20, "Capes");
        let mut wings = Button::new(1, w / 2 + 2, 28, 100, 20, "Wings");
        capes.enabled = self.tab != Tab::Capes;
        wings.enabled = self.tab != Tab::Wings;
        self.buttons = vec![
            capes,
            wings,
            Button::wide(2, w / 2 - 100, h - 26, ctx.tr("gui.done")),
        ];
        self.scroll = self.scroll.min(self.max_scroll());
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, "Cosmetics", w / 2, 12, 0xFFFFFF);

        let (cols, left, top, rows) = self.grid();
        let worn = self.worn(ctx);
        let hovered = self.tile_at(mx, my);
        let names = self.names();
        for r in 0..rows {
            for c in 0..cols {
                let i = ((r + self.scroll) * cols + c) as usize;
                if i > names.len() {
                    break;
                }
                let (x, y) = (left + c * (TILE_W + GAP), top + r * (TILE_H + GAP));
                let (xf, yf) = (x as f32, y as f32);
                let name = i.checked_sub(1).map(|n| names[n]);
                let on = name.map(str::to_string) == worn;
                let hover = hovered == Some(i);
                l.bind(TextureId::WHITE);
                let fill = if hover { 0x6040_4040 } else { 0x6000_0000 };
                l.rect(xf, yf, xf + TILE_W as f32, yf + TILE_H as f32, fill);
                if on {
                    let red = 0xFFE3_241F;
                    let (x2, y2) = (xf + TILE_W as f32, yf + TILE_H as f32);
                    l.rect(xf, yf, x2, yf + 1.0, red);
                    l.rect(xf, y2 - 1.0, x2, y2, red);
                    l.rect(xf, yf, xf + 1.0, y2, red);
                    l.rect(x2 - 1.0, yf, x2, y2, red);
                }
                match name {
                    Some(n) => self.picture(
                        &mut l,
                        ctx,
                        n,
                        xf + 4.0,
                        yf + 5.0,
                        TILE_W as f32 - 8.0,
                        40.0,
                    ),
                    None => ctx.fonts.vanilla.draw_centered(
                        &mut l,
                        "None",
                        x + TILE_W / 2,
                        y + TILE_H / 2 - 4,
                        0xAAAAAA,
                    ),
                }
            }
        }
        // The tile pointed at (or the one worn) by name.
        let label = hovered
            .map(|i| i.checked_sub(1).map(|n| names[n].to_string()))
            .unwrap_or(worn);
        let label = label.map_or_else(|| "None".to_string(), |n| cosmetics::display_name(&n));
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &label, w / 2, h - 40, 0xFFFFFF);
        if self.max_scroll() > 0 {
            let page = format!("{} / {}", self.scroll + 1, self.max_scroll() + 1);
            ctx.fonts
                .vanilla
                .draw(&mut l, &page, 6.0, (h - 20) as f32, 0x808080);
        }
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(0) => {
                self.tab = Tab::Capes;
                self.scroll = 0;
                self.init(ctx);
                return Action::None;
            }
            Some(1) => {
                self.tab = Tab::Wings;
                self.scroll = 0;
                self.init(ctx);
                return Action::None;
            }
            Some(_) => return Action::Back,
            None => {}
        }
        if button == 0
            && let Some(i) = self.tile_at(mx, my)
        {
            ctx.play("gui.button.press");
            let name = i.checked_sub(1).map(|n| self.names()[n]);
            match self.tab {
                Tab::Capes => ctx.cb.cosmetics.set_cape(name),
                Tab::Wings => ctx.cb.cosmetics.set_wings(name),
            }
        }
        Action::None
    }

    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, delta: f32) {
        let step = if delta > 0.0 { -1 } else { 1 };
        self.scroll = (self.scroll + step).clamp(0, self.max_scroll());
    }

    fn key_typed(&mut self, _ctx: &mut Ctx, key: Key, _ch: Option<char>) -> Action {
        if key == Key::Escape {
            Action::Back
        } else {
            Action::None
        }
    }

    fn pauses_game(&self) -> bool {
        false
    }
}

/// The emote wheel (the Emote key, B): the nine emotes round a circle,
/// the one pointed at named over it. A click plays it.
pub struct EmoteWheel {
    view: View,
}

impl Default for EmoteWheel {
    fn default() -> Self {
        Self::new()
    }
}

/// Where the icons sit, from the middle.
const RADIUS: f32 = 46.0;
/// The icons' size.
const ICON: f32 = 22.0;
/// The wheel's edge: a translucent dark disc with a thin dark outline.
const OUTER: f32 = 72.0;
/// The small ring round the crosshair; pointing inside it picks nothing.
const INNER: f32 = 15.0;

/// A ring between radii `r1` and `r2` from angle `a0` to `a1` (radians,
/// clockwise from the top), in one colour.
fn arc(l: &mut DrawList, c: (f32, f32), r1: f32, r2: f32, a0: f32, a1: f32, rgba: [f32; 4]) {
    let segs = (((a1 - a0).abs() / std::f32::consts::TAU) * 96.0)
        .ceil()
        .max(2.0) as usize;
    let at = |r: f32, a: f32| [c.0 + a.sin() * r, c.1 - a.cos() * r];
    for k in 0..segs {
        let t0 = a0 + (a1 - a0) * k as f32 / segs as f32;
        let t1 = a0 + (a1 - a0) * (k + 1) as f32 / segs as f32;
        l.quad(
            [at(r1, t0), at(r2, t0), at(r2, t1), at(r1, t1)],
            [[0.0; 2]; 4],
            [rgba; 4],
        );
    }
}

impl EmoteWheel {
    pub fn new() -> Self {
        EmoteWheel {
            view: View::default(),
        }
    }

    fn center(&self) -> (f32, f32) {
        (self.view.width as f32 / 2.0, self.view.height as f32 / 2.0)
    }

    /// Where emote `i`'s icon is centred: round the circle from the top.
    fn slot(&self, i: usize) -> (f32, f32) {
        let (cx, cy) = self.center();
        let a = i as f32 / Emote::ALL.len() as f32 * std::f32::consts::TAU;
        (cx + a.sin() * RADIUS, cy - a.cos() * RADIUS)
    }

    /// The emote whose slice of the wheel (`mx`, `my`) is in, away from
    /// the middle.
    fn pointed(&self, mx: i32, my: i32) -> Option<Emote> {
        let (cx, cy) = self.center();
        let (dx, dy) = (mx as f32 - cx, my as f32 - cy);
        let d2 = dx * dx + dy * dy;
        if d2 < INNER * INNER || d2 > (OUTER * 1.6) * (OUTER * 1.6) {
            return None;
        }
        let n = Emote::ALL.len() as f32;
        let a = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU);
        let i = ((a / std::f32::consts::TAU * n) + 0.5).floor() as usize % Emote::ALL.len();
        Some(Emote::ALL[i])
    }
}

impl Screen for EmoteWheel {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (cx, cy) = self.center();
        let pointed = self.pointed(mx, my);
        // The wheel, as the PvP clients draw it: a translucent dark disc
        // with a thin outline, and a small ring round the crosshair.
        const TAU: f32 = std::f32::consts::TAU;
        let c = (cx, cy);
        l.bind(TextureId::WHITE);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        arc(&mut l, c, INNER, OUTER, 0.0, TAU, [0.0, 0.0, 0.0, 0.38]);
        arc(&mut l, c, 0.0, INNER - 1.0, 0.0, TAU, [0.0, 0.0, 0.0, 0.38]);
        if let Some(i) = pointed.and_then(|p| Emote::ALL.iter().position(|e| *e == p)) {
            // The slice pointed at, a little lighter.
            let half = TAU / Emote::ALL.len() as f32 / 2.0;
            let a = i as f32 / Emote::ALL.len() as f32 * TAU;
            arc(
                &mut l,
                c,
                INNER,
                OUTER - 1.0,
                a - half,
                a + half,
                [1.0, 1.0, 1.0, 0.14],
            );
        }
        let line = [0.0, 0.0, 0.0, 0.85];
        arc(&mut l, c, OUTER - 1.0, OUTER, 0.0, TAU, line);
        arc(&mut l, c, INNER - 1.0, INNER, 0.0, TAU, line);
        for (i, e) in Emote::ALL.into_iter().enumerate() {
            let (x, y) = self.slot(i);
            let on = pointed == Some(e);
            let size = if on { ICON + 6.0 } else { ICON };
            let tex = ctx.texture(e.icon());
            l.bind(tex);
            if on {
                l.set_color(1.0, 1.0, 1.0, 1.0);
            } else {
                l.set_color(0.85, 0.85, 0.85, 0.9);
            }
            l.textured(
                x - size / 2.0,
                y - size / 2.0,
                size,
                size,
                0.0,
                0.0,
                1.0,
                1.0,
            );
        }
        l.set_color(1.0, 1.0, 1.0, 1.0);
        // The name sits over the wheel, leaving the crosshair clear.
        if let Some(e) = pointed {
            ctx.fonts.vanilla.draw_centered(
                &mut l,
                e.name(),
                cx as i32,
                (cy - OUTER) as i32 - 14,
                0xFFFFFF,
            );
        }
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if button != 0 {
            return Action::CloseAll;
        }
        match self.pointed(mx, my) {
            Some(e) => {
                ctx.cb.cosmetics.play(e, ctx.now);
                Action::CloseAll
            }
            None => Action::None,
        }
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, _ch: Option<char>) -> Action {
        let emote_key = ctx
            .cb
            .key_codes
            .iter()
            .find(|(d, _)| d == "Emote")
            .map(|(_, c)| *c);
        if key == Key::Escape || Some(ctx.key_code) == emote_key {
            Action::CloseAll
        } else {
            Action::None
        }
    }

    fn pauses_game(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_points_at_each_emote() {
        let mut w = EmoteWheel::new();
        w.view.width = 400;
        w.view.height = 300;
        for (i, e) in Emote::ALL.into_iter().enumerate() {
            let (x, y) = w.slot(i);
            assert_eq!(w.pointed(x as i32, y as i32), Some(e), "{e:?}");
        }
        assert_eq!(w.pointed(200, 150), None, "the middle");
    }

    #[test]
    fn the_grid_finds_its_tiles() {
        let mut s = CosmeticsScreen::new();
        s.view.width = 427;
        s.view.height = 240;
        let (cols, left, top, rows) = s.grid();
        assert!(cols >= 6 && rows >= 1);
        assert_eq!(s.tile_at(left + 1, top + 1), Some(0), "None");
        assert_eq!(s.tile_at(left + TILE_W + GAP + 1, top + 1), Some(1));
        assert_eq!(s.tile_at(left + TILE_W + 1, top + 1), None, "the gap");
        assert!(s.max_scroll() > 0, "more capes than fit");
        s.tab = Tab::Wings;
        assert_eq!(s.max_scroll(), 0);
    }
}
