//! Coordinates: where the player stands, which way they look, and
//! optionally the biome and chunk, a stopwatch timer and the FPS, each in
//! its own box. Its settings follow the newer CheatBreaker build's
//! Coordinates mod (its names and choices); the drawing is the port's own.

use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{Level, Setting, Settings};
use mc_render::{DrawList, VanillaFont};

pub const COORDS_MODE: &str = "Coords Mode";
pub const BASIC: &str = "Basic";
pub const CHEVRON: &str = "Chevron";
pub const BIOME: &str = "Biome";
pub const CHUNK: &str = "Chunk";
pub const FULL: &str = "Full";
pub const MODES: [&str; 5] = [BASIC, CHEVRON, BIOME, CHUNK, FULL];
pub const TP_FORMAT: &str = "TP Format";
pub const COPY_KEYBIND: &str = "Copy Coords Keybind";
pub const SHADED_COORDS: &str = "Shaded Coords";
pub const BOX_COLOR: &str = "Box Color";
pub const TITLE_COLOR: &str = "Title Color";
pub const POSITIVE_COLOR: &str = "Positive Color";
pub const NEGATIVE_COLOR: &str = "Negative Color";
pub const POSITIVE_CHUNK_COLOR: &str = "Positive Chunk Color";
pub const NEGATIVE_CHUNK_COLOR: &str = "Negative Chunk Color";
pub const COMPASS_COLOR: &str = "Compass Color";
pub const BIOME_COLOR: &str = "Biome Color";
pub const TIMER_VISIBLE: &str = "Timer Visible";
pub const TIMER_RUNNING: &str = "Timer Running";
pub const TIMER_KEYBIND: &str = "Start/Stop Timer Keybind";
pub const TIMER_RESET_KEYBIND: &str = "Reset Timer Keybind";
pub const SHADED_TIMER: &str = "Shaded Timer";
pub const RUNNING_COLOR: &str = "Running Color";
pub const STOPPED_COLOR: &str = "Stopped Color";
pub const FPS_VISIBLE: &str = "FPS Visible";
pub const SHADED_FPS: &str = "Shaded FPS";
pub const FPS_COLOR: &str = "FPS Color";

/// The way a player at `yaw` looks, in eight steps: 0° looks south (+Z),
/// 90° west, 180° north, 270° east.
pub fn direction(yaw: f32) -> &'static str {
    const NAMES: [&str; 8] = ["S", "SW", "W", "NW", "N", "NE", "E", "SE"];
    NAMES[step(yaw)]
}

/// The direction's full name.
pub fn direction_name(yaw: f32) -> &'static str {
    const NAMES: [&str; 8] = [
        "South",
        "South-West",
        "West",
        "North-West",
        "North",
        "North-East",
        "East",
        "South-East",
    ];
    NAMES[step(yaw)]
}

fn step(yaw: f32) -> usize {
    let step = (f64::from(yaw) * 8.0 / 360.0 + 0.5).floor() as i64;
    step.rem_euclid(8) as usize
}

/// Which way walking forward moves X and Z: +1, -1 or 0 (when the yaw is
/// nearly along the other axis).
pub fn heading(yaw: f32) -> (i32, i32) {
    let r = f64::from(yaw).to_radians();
    let (dx, dz) = (-r.sin(), r.cos());
    let sign = |v: f64| {
        if v > 0.2 {
            1
        } else if v < -0.2 {
            -1
        } else {
            0
        }
    };
    (sign(dx), sign(dz))
}

/// The block a coordinate is in.
pub fn block(v: f64) -> i64 {
    v.floor() as i64
}

/// The text the copy key puts on the clipboard: `x y z`, or a `/tp`
/// command with "TP Format" on.
pub fn copy_text(tp: bool, pos: [f64; 3]) -> String {
    let [x, y, z] = pos.map(block);
    if tp {
        format!("/tp {x} {y} {z}")
    } else {
        format!("{x} {y} {z}")
    }
}

/// A stopwatch reading, `hh:mm:ss`.
pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// A run of text in one colour.
type Span = (String, i32);
/// A line of runs.
type Line = Vec<Span>;

/// What the coordinates box shows.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    pub pos: [f64; 3],
    pub yaw: f32,
    pub biome: &'static str,
}

/// The coordinates box's lines in the chosen mode.
pub fn lines(s: &Settings, p: &Place) -> Vec<Line> {
    let title = s.color(TITLE_COLOR);
    let num = |v: i64| {
        let c = if v < 0 {
            s.color(NEGATIVE_COLOR)
        } else {
            s.color(POSITIVE_COLOR)
        };
        (v.to_string(), c)
    };
    let chunk_num = |v: i64| {
        let c = if v < 0 {
            s.color(NEGATIVE_CHUNK_COLOR)
        } else {
            s.color(POSITIVE_CHUNK_COLOR)
        };
        (v.to_string(), c)
    };
    let compass = s.color(COMPASS_COLOR);
    let [x, y, z] = p.pos.map(block);
    let basic = || -> Line {
        vec![
            ("(".into(), title),
            num(x),
            (", ".into(), title),
            num(y),
            (", ".into(), title),
            num(z),
            (") ".into(), title),
            (direction(p.yaw).into(), compass),
        ]
    };
    let chevrons = || -> Vec<Line> {
        let (hx, hz) = heading(p.yaw);
        let arrow = |h: i32| match h {
            1 => " +",
            -1 => " -",
            _ => "",
        };
        vec![
            vec![("» X: ".into(), title), num(x), (arrow(hx).into(), compass)],
            vec![("» Y: ".into(), title), num(y)],
            vec![("» Z: ".into(), title), num(z), (arrow(hz).into(), compass)],
            vec![
                ("» ".into(), title),
                (
                    format!("{} ({})", direction_name(p.yaw), direction(p.yaw)),
                    compass,
                ),
            ],
        ]
    };
    let biome = || -> Line {
        vec![
            ("Biome: ".into(), title),
            (p.biome.into(), s.color(BIOME_COLOR)),
        ]
    };
    let chunk = || -> Line {
        vec![
            ("Chunk: ".into(), title),
            chunk_num(x >> 4),
            (", ".into(), title),
            chunk_num(z >> 4),
            (" (".into(), title),
            chunk_num(x & 15),
            (", ".into(), title),
            chunk_num(z & 15),
            (")".into(), title),
        ]
    };
    match s.str(COORDS_MODE) {
        CHEVRON => chevrons(),
        BIOME => vec![basic(), biome()],
        CHUNK => vec![basic(), chunk()],
        FULL => {
            let mut l = chevrons();
            l.push(biome());
            l.push(chunk());
            l
        }
        _ => vec![basic()],
    }
}

/// The stopwatch: time counted before the last start, and when it started
/// if it runs.
#[derive(Debug, Default, Clone, Copy)]
pub struct Stopwatch {
    pub counted_ms: i64,
    pub started_ms: Option<i64>,
}

impl Stopwatch {
    pub fn elapsed(&self, now: i64) -> i64 {
        self.counted_ms + self.started_ms.map_or(0, |s| (now - s).max(0))
    }

    /// Starts or stops it to match `running`.
    pub fn set_running(&mut self, running: bool, now: i64) {
        match (running, self.started_ms) {
            (true, None) => self.started_ms = Some(now),
            (false, Some(s)) => {
                self.counted_ms += (now - s).max(0);
                self.started_ms = None;
            }
            _ => {}
        }
    }

    pub fn reset(&mut self, now: i64) {
        self.counted_ms = 0;
        if self.started_ms.is_some() {
            self.started_ms = Some(now);
        }
    }
}

/// The Coordinates mod's state: the stopwatch, and the position last drawn
/// (for the copy key).
#[derive(Debug, Default)]
pub struct Coordinates {
    pub watch: Stopwatch,
    last_pos: Option<[f64; 3]>,
    /// The copy key was pressed: copied on the next frame.
    copy: bool,
    /// The reset key was pressed.
    reset: bool,
}

const PAD: f32 = 3.0;
const LINE: f32 = 10.0;
const GAP: f32 = 2.0;

/// One box: its lines, whether it has a background.
fn draw_box(
    l: &mut DrawList,
    font: &VanillaFont,
    lines: &[Line],
    y: f32,
    shaded: bool,
    box_color: i32,
) -> (f32, f32) {
    let w = lines
        .iter()
        .map(|line| line.iter().map(|(t, _)| font.string_width(t)).sum::<i32>())
        .max()
        .unwrap_or(0) as f32;
    let h = lines.len() as f32 * LINE - 1.0;
    let (bw, bh) = (w + PAD * 2.0, h + PAD * 2.0);
    if shaded {
        l.rect(0.0, y, bw, y + bh, box_color as u32);
    }
    for (i, line) in lines.iter().enumerate() {
        let mut x = PAD;
        let ty = y + PAD + i as f32 * LINE;
        for (text, color) in line {
            font.draw_with_shadow(l, text, x, ty, *color as u32);
            x += font.string_width(text) as f32;
        }
    }
    (bw, bh)
}

impl ModImpl for Coordinates {
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        let info = hud.info;
        let now = hud.ctx.now;
        let s = &m.settings;
        self.watch.set_running(s.bool(TIMER_RUNNING), now);
        if std::mem::take(&mut self.reset) {
            self.watch.reset(now);
        }
        let place = if hud.player.is_some() {
            Place {
                pos: info.pos,
                yaw: info.yaw,
                biome: info.biome.unwrap_or("Unknown"),
            }
        } else {
            // The HUD editor over the title screen: the preview's values.
            Place {
                pos: [16.5, 65.0, 120.5],
                yaw: 135.0,
                biome: "Plains",
            }
        };
        if hud.player.is_some() {
            self.last_pos = Some(place.pos);
        }
        if std::mem::take(&mut self.copy) {
            if let Some(pos) = self.last_pos {
                crate::clipboard::set(&copy_text(s.bool(TP_FORMAT), pos));
            }
        }
        let font = &hud.ctx.fonts.vanilla;
        let box_color = s.color(BOX_COLOR);
        let mut boxes: Vec<(Vec<Line>, bool)> = vec![(lines(s, &place), s.bool(SHADED_COORDS))];
        if s.bool(TIMER_VISIBLE) {
            let c = if self.watch.started_ms.is_some() {
                s.color(RUNNING_COLOR)
            } else {
                s.color(STOPPED_COLOR)
            };
            boxes.push((
                vec![vec![(clock(self.watch.elapsed(now)), c)]],
                s.bool(SHADED_TIMER),
            ));
        }
        if s.bool(FPS_VISIBLE) {
            boxes.push((
                vec![vec![(format!("{} FPS", info.fps), s.color(FPS_COLOR))]],
                s.bool(SHADED_FPS),
            ));
        }
        hud.list.push();
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
        let (mut w, mut y) = (0.0f32, 0.0f32);
        for (i, (lines, shaded)) in boxes.iter().enumerate() {
            if i > 0 {
                y += GAP;
            }
            let (bw, bh) = draw_box(hud.list, font, lines, y, *shaded, box_color);
            w = w.max(bw);
            y += bh;
        }
        m.set_dimensions(w, y);
        hud.list.pop();
    }

    fn key(&mut self, m: &mut Module, key: i32) {
        if key <= 0 {
            return;
        }
        let s = &mut m.settings;
        if key == s.int(COPY_KEYBIND) {
            self.copy = true;
        }
        if key == s.int(TIMER_KEYBIND) {
            let on = !s.bool(TIMER_RUNNING);
            s.get_mut(TIMER_RUNNING).value = on.into();
        }
        if key == s.int(TIMER_RESET_KEYBIND) {
            self.reset = true;
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// The Coordinates mod: on, at the top left.
pub fn module() -> Module {
    let mut m = Module::new(super::COORDINATES);
    m.description = "Displays your coordinates, a stopwatch timer and your FPS.";
    m.set_default_anchor(GuiAnchor::LeftTop);
    m.set_default_translations(2.0, 2.0);
    m.set_default_state(true);
    m.not_render_hud = false;
    m.set_preview_label("(16, 65, 120) NW", 1.5);

    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(
        Setting::choice(COORDS_MODE, BASIC, &MODES)
            .desc("Layout of the coordinates display.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(TP_FORMAT, false)
            .desc("Copy coords in teleport format.")
            .level(Level::Medium),
    );
    m.push(
        Setting::keybind(COPY_KEYBIND)
            .desc("Copies your coordinates to the clipboard.")
            .level(Level::Simple),
    );

    m.push(Setting::label("Background Options").level(Level::Simple));
    m.push(
        Setting::new(SHADED_COORDS, true)
            .desc("Draw the coords background.")
            .level(Level::Simple),
    );
    m.push(Setting::color(BOX_COLOR, 0x6F00_0000).level(Level::Simple));

    m.push(Setting::label("Coordinates Color Options").level(Level::Simple));
    m.push(Setting::color(TITLE_COLOR, 0xFFAA_AAAAu32 as i32).level(Level::Simple));
    m.push(Setting::color(POSITIVE_COLOR, 0xFF55_FF55u32 as i32).level(Level::Simple));
    m.push(Setting::color(NEGATIVE_COLOR, 0xFFFF_5555u32 as i32).level(Level::Simple));
    m.push(Setting::color(POSITIVE_CHUNK_COLOR, 0xFF55_FFFFu32 as i32).level(Level::Medium));
    m.push(Setting::color(NEGATIVE_CHUNK_COLOR, 0xFFFF_AA00u32 as i32).level(Level::Medium));
    m.push(Setting::color(COMPASS_COLOR, 0xFFFF_FF55u32 as i32).level(Level::Simple));
    m.push(Setting::color(BIOME_COLOR, 0xFFFF_FFFFu32 as i32).level(Level::Medium));

    m.push(Setting::label("Timer Options").level(Level::Simple));
    m.push(
        Setting::new(TIMER_VISIBLE, false)
            .desc("Shows a stopwatch under the coordinates.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(TIMER_RUNNING, false)
            .desc("Starts or stops the stopwatch.")
            .level(Level::Simple),
    );
    m.push(Setting::keybind(TIMER_KEYBIND).level(Level::Simple));
    m.push(Setting::keybind(TIMER_RESET_KEYBIND).level(Level::Simple));
    m.push(Setting::new(SHADED_TIMER, true).level(Level::Medium));
    m.push(Setting::label("Timer Color Options").level(Level::Medium));
    m.push(Setting::color(RUNNING_COLOR, 0xFF55_FF55u32 as i32).level(Level::Medium));
    m.push(Setting::color(STOPPED_COLOR, 0xFFFF_5555u32 as i32).level(Level::Medium));

    m.push(Setting::label("FPS Options").level(Level::Simple));
    m.push(
        Setting::new(FPS_VISIBLE, false)
            .desc("Shows your FPS under the coordinates.")
            .level(Level::Simple),
    );
    m.push(Setting::new(SHADED_FPS, true).level(Level::Medium));
    m.push(Setting::label("FPS Color Options").level(Level::Medium));
    m.push(Setting::color(FPS_COLOR, -1).level(Level::Medium));

    m.imp = Some(Box::new(Coordinates::default()));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &Line) -> String {
        line.iter().map(|(t, _)| t.as_str()).collect()
    }

    fn place() -> Place {
        Place {
            pos: [-229.48, 64.0, -77.07],
            yaw: 180.0,
            biome: "Plains",
        }
    }

    #[test]
    fn directions_follow_the_yaw() {
        assert_eq!(direction(0.0), "S");
        assert_eq!(direction(90.0), "W");
        assert_eq!(direction(180.0), "N");
        assert_eq!(direction(270.0), "E");
        assert_eq!(direction(-90.0), "E");
        assert_eq!(direction(45.0), "SW");
        assert_eq!(direction(359.0), "S");
        assert_eq!(direction(720.0 + 135.0), "NW");
        assert_eq!(direction_name(135.0), "North-West");
    }

    #[test]
    fn heading_says_which_way_x_and_z_go() {
        assert_eq!(heading(0.0), (0, 1));
        assert_eq!(heading(90.0), (-1, 0));
        assert_eq!(heading(180.0), (0, -1));
        assert_eq!(heading(270.0), (1, 0));
        assert_eq!(heading(135.0), (-1, -1));
    }

    #[test]
    fn every_mode_has_its_lines() {
        let mut m = module();
        assert!(m.default_state);
        let s = &mut m.settings;
        let all = |s: &Settings| lines(s, &place()).iter().map(text).collect::<Vec<_>>();
        assert_eq!(all(s), ["(-230, 64, -78) N"]);
        s.get_mut(COORDS_MODE).value = CHEVRON.into();
        assert_eq!(
            all(s),
            ["» X: -230", "» Y: 64", "» Z: -78 -", "» North (N)"]
        );
        s.get_mut(COORDS_MODE).value = BIOME.into();
        assert_eq!(all(s), ["(-230, 64, -78) N", "Biome: Plains"]);
        s.get_mut(COORDS_MODE).value = CHUNK.into();
        assert_eq!(all(s), ["(-230, 64, -78) N", "Chunk: -15, -5 (10, 2)"]);
        s.get_mut(COORDS_MODE).value = FULL.into();
        assert_eq!(all(s).len(), 6);
    }

    #[test]
    fn negative_values_take_the_negative_colour() {
        let m = module();
        let s = &m.settings;
        let l = &lines(s, &place())[0];
        assert_eq!(l[1], ("-230".to_string(), s.color(NEGATIVE_COLOR)));
        assert_eq!(l[3], ("64".to_string(), s.color(POSITIVE_COLOR)));
    }

    #[test]
    fn copy_is_blocks_or_a_tp_command() {
        assert_eq!(copy_text(false, place().pos), "-230 64 -78");
        assert_eq!(copy_text(true, place().pos), "/tp -230 64 -78");
    }

    #[test]
    fn the_stopwatch_counts_while_running() {
        let mut w = Stopwatch::default();
        w.set_running(true, 1_000);
        assert_eq!(w.elapsed(3_500), 2_500);
        w.set_running(false, 4_000);
        assert_eq!(w.elapsed(10_000), 3_000);
        w.set_running(true, 10_000);
        assert_eq!(w.elapsed(11_000), 4_000);
        w.reset(11_000);
        assert_eq!(w.elapsed(12_000), 1_000);
        assert_eq!(clock(3_725_000), "01:02:05");
    }
}
