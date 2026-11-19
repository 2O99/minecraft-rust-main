//! `ModulePlayerList` ("Player List"): the tab list, moved and restyled.
//! While the mod is on and drawn, `GuiIngame` leaves the list to it; with
//! "Toggle HUD Keybind" hiding it, `GuiIngame` has it draw at the vanilla
//! spot instead ([`crate::gui::hud::GuiIngame::draw_player_list`]).
//!
//! Two of its options depend on CheatBreaker parts the port lacks:
//! `ProfileHandler.validate` asks the CheatBreaker websocket's list of
//! online players, which is not ported, so no row is a CheatBreaker
//! player's (no logo, no CheatBreaker highlight); and the Nick Hider is
//! not ported, so no name is replaced and its "Custom Name String" is its
//! default, the session's username.

use super::{DrawOp, play, strip_color};
use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::{Hud, HudInfo};
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{CondCtx, Level, Setting, Settings};
use crate::gui::hud::TabLayout;
use crate::scoreboard::Scoreboard;
use mc_render::VanillaFont;

pub const SHOW_BACKGROUND: &str = "Show Background";
pub const ROW_BACKGROUND: &str = "Show Row Background";
pub const HIGHLIGHT_SELF_ROW: &str = "Highlight Own Row";
pub const HIGHLIGHT_CB_ROWS: &str = "Highlight CheatBreaker Players' Row";
pub const PING_ROW_COLOR: &str = "Use Ping Color for Row Background";
pub const ROW_COLOR: &str = "Row Background Color";
pub const SELF_ROW_COLOR: &str = "Self Row Color";
pub const CB_ROW_COLOR: &str = "CheatBreaker Row Color";
pub const BACKGROUND_COLOR: &str = "Background Color";
pub const NAME_SHADOW: &str = "Name Text Shadow";
pub const SHOW_LOGO: &str = "Show CheatBreaker Logo";
pub const HIGHLIGHT_SELF_NAME: &str = "Highlight Own Name";
pub const HIGHLIGHT_CB_NAMES: &str = "Highlight CheatBreaker Players' Name";
pub const SELF_TEXT_COLOR: &str = "Self Text Color";
pub const CB_TEXT_COLOR: &str = "CheatBreaker Text Color";
pub const SHOW_PING: &str = "Show Ping";
pub const PING_AS_NUMBER: &str = "Show Ping as Number";
pub const PING_SHADOW: &str = "Ping Text Shadow";
pub const DYNAMIC_PING_COLOR: &str = "Dynamic Ping Number Color";
pub const STATIC_PING_COLOR: &str = "Static Ping Color";
pub const LOW_PING_COLOR: &str = "Low Ping Color";
pub const MEDIUM_PING_COLOR: &str = "Medium Ping Color";
pub const HIGH_PING_COLOR: &str = "High Ping Color";
pub const EXTREME_PING_COLOR: &str = "Extremely High Ping Color";

/// `client/logo_white.png`
const LOGO: &str = "minecraft/client/logo_white.png";

/// `new ModulePlayerList()`.
pub fn module() -> Module {
    let mut m = Module::new(super::PLAYER_LIST);
    m.set_default_anchor(GuiAnchor::MiddleTop);
    m.set_default_translations(0.0, 12.0);
    m.not_render_hud = false;
    let rows = |c: &CondCtx<'_>| c.own.bool(ROW_BACKGROUND);
    let number = |c: &CondCtx<'_>| c.own.bool(SHOW_PING) && c.own.bool(PING_AS_NUMBER);
    let dynamic = |c: &CondCtx<'_>| {
        c.own.bool(SHOW_PING) && c.own.bool(PING_AS_NUMBER) && c.own.bool(DYNAMIC_PING_COLOR)
    };

    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(Setting::new(SHOW_BACKGROUND, true).level(Level::Simple));
    m.push(Setting::new(ROW_BACKGROUND, true).level(Level::Simple));
    m.push(Setting::new(HIGHLIGHT_SELF_ROW, false).level(Level::Simple));
    m.push(Setting::new(HIGHLIGHT_CB_ROWS, false).level(Level::Simple));
    m.push(
        Setting::new(PING_ROW_COLOR, false)
            .level(Level::Simple)
            .cond(rows),
    );
    m.push(
        Setting::color(ROW_COLOR, 0x20FFFFFF)
            .level(Level::Simple)
            .cond(rows),
    );
    m.push(
        Setting::color(SELF_ROW_COLOR, 0x40AA0000)
            .level(Level::Medium)
            .cond(|c| c.own.bool(ROW_BACKGROUND) && c.own.bool(HIGHLIGHT_SELF_ROW)),
    );
    m.push(
        Setting::color(CB_ROW_COLOR, 0x40DA4253)
            .level(Level::Medium)
            .cond(|c| c.own.bool(ROW_BACKGROUND) && c.own.bool(HIGHLIGHT_CB_ROWS)),
    );
    m.push(Setting::color(BACKGROUND_COLOR, 0x80000000u32 as i32).level(Level::Simple));

    m.push(Setting::label("Name Options").level(Level::Simple));
    m.push(Setting::new(NAME_SHADOW, true).level(Level::Simple));
    m.push(Setting::new(SHOW_LOGO, true).level(Level::Simple));
    m.push(Setting::new(HIGHLIGHT_SELF_NAME, false).level(Level::Simple));
    m.push(Setting::new(HIGHLIGHT_CB_NAMES, false).level(Level::Simple));
    m.push(
        Setting::color(SELF_TEXT_COLOR, 0xFFCC2222u32 as i32)
            .level(Level::Medium)
            .cond(|c| c.own.bool(HIGHLIGHT_SELF_NAME)),
    );
    m.push(
        Setting::color(CB_TEXT_COLOR, 0xFFFB6576u32 as i32)
            .level(Level::Medium)
            .cond(|c| c.own.bool(HIGHLIGHT_CB_NAMES)),
    );

    m.push(Setting::label("Ping Options").level(Level::Simple));
    m.push(Setting::new(SHOW_PING, true).level(Level::Simple));
    m.push(
        Setting::new(PING_AS_NUMBER, false)
            .level(Level::Simple)
            .cond(|c| c.own.bool(SHOW_PING)),
    );
    m.push(
        Setting::new(PING_SHADOW, true)
            .level(Level::Medium)
            .cond(number),
    );
    m.push(
        Setting::new(DYNAMIC_PING_COLOR, true)
            .level(Level::Medium)
            .cond(number),
    );
    m.push(
        Setting::color(STATIC_PING_COLOR, 0xFFFFFF55u32 as i32)
            .level(Level::Advanced)
            .cond(|c| {
                c.own.bool(SHOW_PING)
                    && c.own.bool(PING_AS_NUMBER)
                    && !c.own.bool(DYNAMIC_PING_COLOR)
            }),
    );
    m.push(
        Setting::color(LOW_PING_COLOR, 0xFF55FF55u32 as i32)
            .level(Level::Advanced)
            .cond(dynamic),
    );
    m.push(
        Setting::color(MEDIUM_PING_COLOR, 0xFFFFFF55u32 as i32)
            .level(Level::Advanced)
            .cond(dynamic),
    );
    m.push(
        Setting::color(HIGH_PING_COLOR, 0xFFFF5555u32 as i32)
            .level(Level::Advanced)
            .cond(dynamic),
    );
    m.push(
        Setting::color(EXTREME_PING_COLOR, 0xFFAA0000u32 as i32)
            .level(Level::Advanced)
            .cond(dynamic),
    );
    m.description = "Customize the player list tab.";
    m.imp = Some(Box::new(PlayerList));
    m
}

/// `ProfileHandler.validate(name, true)`: whether a CheatBreaker player's
/// name is in `name`. Nobody is: the websocket listing them is not
/// ported.
fn validate(_name: &str) -> bool {
    false
}

/// `nickHiderMod.customNameString`, at its default (the Nick Hider is not
/// ported).
fn custom_name(username: &str) -> &str {
    username
}

/// The mod's own state: none.
pub struct PlayerList;

impl PlayerList {
    /// `render(x, y)` into the HUD, sizing the mod.
    pub fn render(m: &mut Module, hud: &mut Hud<'_, '_, '_>, x: i32, y: i32) {
        let session = hud.ctx.session;
        let font = &hud.ctx.fonts.vanilla;
        let (ops, (w, h)) = render_ops(
            &m.settings,
            font,
            hud.info,
            &session.username,
            hud.scoreboard,
            x,
            y,
        );
        m.set_dimensions(w, h);
        play(&ops, hud.list, hud.ctx);
    }

    fn place(m: &Module, hud: &mut Hud<'_, '_, '_>) {
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
    }
}

impl ModImpl for PlayerList {
    /// `onPreviewDraw`: the list as it stands, key held or not.
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud {
            return;
        }
        hud.list.push();
        PlayerList::place(m, hud);
        PlayerList::render(m, hud, 0, 0);
        hud.list.pop();
    }

    /// `onGuiDraw`: the list while the key is held.
    fn draw(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            let list_objective = hud.scoreboard.display_slot(0).is_some();
            hud.list.push();
            PlayerList::place(m, hud);
            if hud.info.shows_player_list(list_objective) {
                PlayerList::render(m, hud, 0, 0);
            }
            hud.list.pop();
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `render(x, y)`: the background, then each of the
/// `currentServerMaxPlayers` slots (row, name, list-objective score and
/// ping), the slots `TabLayout` columns wide from (x + 1, (byte) y + 1),
/// between `glEnable(GL_BLEND)` and `glDisable(GL_BLEND)`. Returns what is
/// drawn and the size it gives the mod. `username` is the session's. Like
/// `func_96529_a`, the score lookup gives each listed player a
/// list-objective score (0) if they had none.
pub fn render_ops(
    s: &Settings,
    font: &VanillaFont,
    info: &HudInfo,
    username: &str,
    board: &mut Scoreboard,
    x: i32,
    y: i32,
) -> (Vec<DrawOp>, (f32, f32)) {
    let mut ops = vec![DrawOp::Blend(true)];
    let list_objective = board.display_slot(0);
    let max = info.max_players;
    let TabLayout {
        columns,
        rows,
        column_width,
    } = TabLayout::of(max);
    let y8 = i32::from(y as i8);
    if s.bool(SHOW_BACKGROUND) {
        ops.push(DrawOp::rect(
            x as f32,
            y8 as f32,
            x as f32 + (column_width * columns + 1) as f32,
            (y8 + 9 * rows) as f32 + 1.0,
            s.color(BACKGROUND_COLOR),
        ));
    }
    let size = (
        (x + column_width * columns) as f32 + 1.01,
        (y8 + 9 * rows + 1) as f32,
    );
    let row_background = s.bool(ROW_BACKGROUND);
    let shadow = s.bool(NAME_SHADOW);
    for i in 0..max {
        let x46 = x + i % columns * column_width + 1;
        let y23 = y8 + i / columns * 9 + 1;
        let entry = info.player_info.get(i as usize);
        let mut pint = s.color(ROW_COLOR);
        if let Some(&(_, rt)) = entry {
            pint = match i32::from(rt) {
                rt if rt < -1 => s.color(LOW_PING_COLOR),
                rt if rt < 150 => s.color(LOW_PING_COLOR),
                rt if rt < 300 => s.color(MEDIUM_PING_COLOR),
                rt if rt < 600 => s.color(HIGH_PING_COLOR),
                rt if rt < 1000 => s.color(EXTREME_PING_COLOR),
                _ => s.color(ROW_COLOR),
            };
        }
        // new Color(r, g, b, min(row alpha, ping alpha)).getRGB()
        let alpha = ((s.color(ROW_COLOR) >> 24) & 255).min((pint >> 24) & 255);
        let ping_row = alpha << 24 | (pint & 0xFF_FFFF);
        let row_fill = |s: &Settings| {
            if s.bool(PING_ROW_COLOR) {
                ping_row
            } else {
                s.color(ROW_COLOR)
            }
        };
        let (x1, y1) = (x46 as f32, y23 as f32);
        let (x2, y2) = ((x46 + column_width - 1) as f32, (y23 + 8) as f32);
        if row_background && entry.is_none() {
            ops.push(DrawOp::rect(x1, y1, x2, y2, row_fill(s)));
        }
        ops.push(DrawOp::AlphaTest(true));
        let Some((name, rt)) = entry else {
            continue;
        };
        let rt = i32::from(*rt);
        let player_name = board.format_player_name(name);
        let own = player_name.contains(username) || player_name.contains(custom_name(username));
        let cb_player = validate(&player_name);
        if row_background {
            let color = if own && s.bool(HIGHLIGHT_SELF_ROW) {
                s.color(SELF_ROW_COLOR)
            } else if cb_player && s.bool(HIGHLIGHT_CB_ROWS) {
                s.color(CB_ROW_COLOR)
            } else {
                row_fill(s)
            };
            ops.push(DrawOp::rect(x1, y1, x2, y2, color));
        }
        let show_icon = s.bool(SHOW_LOGO) && cb_player;
        let to_add = match (show_icon, player_name.contains(' ')) {
            (false, _) => 0,
            (true, true) => 15,
            (true, false) => 14,
        };
        if show_icon {
            ops.push(DrawOp::Image {
                texture: LOGO,
                x: x46 as f32 + 1.0,
                y: y23 as f32 + 1.0,
                w: 12.0,
                h: 6.0,
            });
        }
        let name_x = to_add as f32 + x46 as f32;
        let name_op = if own && s.bool(HIGHLIGHT_SELF_NAME) {
            DrawOp::text(
                strip_color(&player_name),
                name_x,
                y1,
                s.color(SELF_TEXT_COLOR),
                shadow,
            )
        } else if cb_player && s.bool(HIGHLIGHT_CB_NAMES) {
            DrawOp::text(
                strip_color(&player_name),
                name_x,
                y1,
                s.color(CB_TEXT_COLOR),
                shadow,
            )
        } else {
            DrawOp::text(player_name.clone(), name_x, y1, 0xFFFFFF, shadow)
        };
        ops.push(name_op);
        if let Some(objective) = list_objective {
            let start = x46 + font.string_width(&player_name) + 5;
            let end = x46 + column_width - 12 - 5;
            if end - start > 5 {
                let points = *board.score_mut(name, Some(objective));
                let text = format!("§e{points}");
                let tx = (end - font.string_width(&text)) as f32;
                ops.push(DrawOp::text(text, tx, y1, 0xFFFFFF, true));
            }
        }
        let (index, mut ping_color) = match rt {
            rt if rt < -1 => (5, s.color(LOW_PING_COLOR)),
            rt if rt < 150 => (0, s.color(LOW_PING_COLOR)),
            rt if rt < 300 => (1, s.color(MEDIUM_PING_COLOR)),
            rt if rt < 600 => (2, s.color(HIGH_PING_COLOR)),
            rt if rt < 1000 => (3, s.color(EXTREME_PING_COLOR)),
            _ => (4, -1),
        };
        if !s.bool(DYNAMIC_PING_COLOR) {
            ping_color = s.color(STATIC_PING_COLOR);
        }
        if rt != -1 && rt != 0 && s.bool(SHOW_PING) {
            if !s.bool(PING_AS_NUMBER) {
                ops.push(DrawOp::Icon {
                    x: (x46 + column_width - 12) as f32,
                    y: y1,
                    u: 0.0,
                    v: (176 + index * 8) as f32,
                    w: 10.0,
                    h: 8.0,
                });
            } else {
                let text = rt.to_string();
                let tx = x46 as f32 + column_width as f32 - font.string_width(&text) as f32;
                ops.push(DrawOp::text(text, tx, y1, ping_color, s.bool(PING_SHADOW)));
            }
        }
    }
    ops.push(DrawOp::Blend(false));
    (ops, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(players: &[(&str, i16)], max_players: i32) -> HudInfo {
        HudInfo {
            player_info: players.iter().map(|&(n, p)| (n.to_string(), p)).collect(),
            max_players,
            ..Default::default()
        }
    }

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        let s = &m.settings;
        let rows: Vec<(&str, String, Option<Level>)> = s
            .iter()
            .skip(5)
            .map(|s| (s.name.as_str(), s.value.java_string(), s.level))
            .collect();
        let simple = Some(Level::Simple);
        let medium = Some(Level::Medium);
        let advanced = Some(Level::Advanced);
        let expect = [
            ("label", "General Options", simple),
            (SHOW_BACKGROUND, "true", simple),
            (ROW_BACKGROUND, "true", simple),
            (HIGHLIGHT_SELF_ROW, "false", simple),
            (HIGHLIGHT_CB_ROWS, "false", simple),
            (PING_ROW_COLOR, "false", simple),
            (ROW_COLOR, "553648127", simple),
            (SELF_ROW_COLOR, "1084882944", medium),
            (CB_ROW_COLOR, "1088045651", medium),
            (BACKGROUND_COLOR, "-2147483648", simple),
            ("label", "Name Options", simple),
            (NAME_SHADOW, "true", simple),
            (SHOW_LOGO, "true", simple),
            (HIGHLIGHT_SELF_NAME, "false", simple),
            (HIGHLIGHT_CB_NAMES, "false", simple),
            (SELF_TEXT_COLOR, "-3399134", medium),
            (CB_TEXT_COLOR, "-301706", medium),
            ("label", "Ping Options", simple),
            (SHOW_PING, "true", simple),
            (PING_AS_NUMBER, "false", simple),
            (PING_SHADOW, "true", medium),
            (DYNAMIC_PING_COLOR, "true", medium),
            (STATIC_PING_COLOR, "-171", advanced),
            (LOW_PING_COLOR, "-11141291", advanced),
            (MEDIUM_PING_COLOR, "-171", advanced),
            (HIGH_PING_COLOR, "-43691", advanced),
            (EXTREME_PING_COLOR, "-5636096", advanced),
        ];
        let expect: Vec<(&str, String, Option<Level>)> = expect
            .iter()
            .map(|(n, v, l)| (*n, v.to_string(), *l))
            .collect();
        assert_eq!(rows, expect);
        for name in [ROW_COLOR, SELF_ROW_COLOR, BACKGROUND_COLOR, LOW_PING_COLOR] {
            let set = s.get(name);
            assert_eq!(
                (set.min_f(), set.max_f()),
                (Some(i32::MIN as f64), Some(i32::MAX as f64))
            );
        }
        assert_eq!(m.default_anchor, Some(GuiAnchor::MiddleTop));
        assert_eq!((m.x_translation, m.y_translation), (0.0, 12.0));
        assert!(!m.not_render_hud, "Toggle HUD Keybind hides it");
        assert!(!m.default_state);
        assert_eq!(m.description, "Customize the player list tab.");
        assert_eq!(m.preview, crate::cb::module::Preview::None);
    }

    #[test]
    fn settings_show_under_their_java_conditions() {
        let cb = crate::cb::Cb::new(std::path::Path::new(""));
        let mut m = module();
        let shown = |m: &Module, name: &str| {
            let ctx = CondCtx {
                own: &m.settings,
                module: Some(m),
                cb: &cb,
            };
            m.settings.get(name).condition.is_none_or(|c| c(&ctx))
        };
        assert!(shown(&m, ROW_COLOR) && shown(&m, PING_ROW_COLOR));
        assert!(!shown(&m, SELF_ROW_COLOR) && !shown(&m, CB_ROW_COLOR));
        assert!(shown(&m, PING_AS_NUMBER));
        assert!(!shown(&m, PING_SHADOW) && !shown(&m, LOW_PING_COLOR));
        m.settings.get_mut(HIGHLIGHT_SELF_ROW).value = true.into();
        m.settings.get_mut(PING_AS_NUMBER).value = true.into();
        assert!(shown(&m, SELF_ROW_COLOR));
        assert!(shown(&m, PING_SHADOW) && shown(&m, LOW_PING_COLOR));
        assert!(!shown(&m, STATIC_PING_COLOR));
        m.settings.get_mut(DYNAMIC_PING_COLOR).value = false.into();
        assert!(shown(&m, STATIC_PING_COLOR) && !shown(&m, HIGH_PING_COLOR));
        m.settings.get_mut(ROW_BACKGROUND).value = false.into();
        m.settings.get_mut(SHOW_PING).value = false.into();
        assert!(!shown(&m, ROW_COLOR) && !shown(&m, SELF_ROW_COLOR));
        assert!(!shown(&m, PING_AS_NUMBER) && !shown(&m, STATIC_PING_COLOR));
        assert!(shown(&m, BACKGROUND_COLOR));
    }

    fn rects(ops: &[DrawOp]) -> Vec<([f32; 4], u32)> {
        ops.iter()
            .filter_map(|o| match o {
                DrawOp::Rect {
                    x1,
                    y1,
                    x2,
                    y2,
                    color,
                } => Some(([*x1, *y1, *x2, *y2], *color)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_default_list() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let s = module().settings;
        let mut board = Scoreboard::default();
        let tab = info(&[("Tester", 42), ("Notch", 0)], 4);
        let (ops, size) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        // One column of four 150-wide rows, the background one larger.
        assert_eq!(size, (151.01, 37.0));
        assert_eq!(
            rects(&ops),
            [
                ([0.0, 0.0, 151.0, 37.0], 0x80000000),
                ([1.0, 1.0, 150.0, 9.0], 0x20FFFFFF),
                ([1.0, 10.0, 150.0, 18.0], 0x20FFFFFF),
                ([1.0, 19.0, 150.0, 27.0], 0x20FFFFFF),
                ([1.0, 28.0, 150.0, 36.0], 0x20FFFFFF),
            ]
        );
        // Names in white with a shadow; a ping of 0 shows no bars, 42
        // the full five.
        assert!(ops.contains(&DrawOp::text("Tester", 1.0, 1.0, 0xFFFFFF, true)));
        assert!(ops.contains(&DrawOp::text("Notch", 1.0, 10.0, 0xFFFFFF, true)));
        let icons: Vec<&DrawOp> = ops
            .iter()
            .filter(|o| matches!(o, DrawOp::Icon { .. }))
            .collect();
        assert_eq!(
            icons,
            [&DrawOp::Icon {
                x: 139.0,
                y: 1.0,
                u: 0.0,
                v: 176.0,
                w: 10.0,
                h: 8.0
            }]
        );
        // At the vanilla spot, (byte) y: 200 wraps to -56.
        let (ops, size) = render_ops(&s, &font, &tab, "Tester", &mut board, 137, 200);
        assert_eq!(size, (288.01, -19.0));
        assert_eq!(rects(&ops)[1].0, [138.0, -55.0, 287.0, -47.0]);
    }

    #[test]
    fn gl_state_follows_javas_calls() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let mut s = module().settings;
        let mut board = Scoreboard::default();
        let tab = info(&[("Tester", 42)], 1);
        let blended = |ops: &[DrawOp]| {
            let mut on = true;
            let mut out = Vec::new();
            for op in ops {
                if matches!(op, DrawOp::Text { .. }) {
                    out.push(op.blends(on));
                }
                on = op.blend_after(on);
            }
            out
        };
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        // glEnable(GL_BLEND), the box, glEnable(GL_ALPHA_TEST) after the
        // slot's empty-row check, the own row, the name, the ping bars,
        // glDisable(GL_BLEND).
        let calls: Vec<&str> = ops
            .iter()
            .map(|o| match o {
                DrawOp::Blend(true) => "blend on",
                DrawOp::Blend(false) => "blend off",
                DrawOp::AlphaTest(true) => "alpha test on",
                DrawOp::AlphaTest(false) => "alpha test off",
                DrawOp::Rect { .. } => "rect",
                DrawOp::Text { .. } => "text",
                DrawOp::Icon { .. } => "icon",
                DrawOp::Image { .. } => "image",
                DrawOp::Outline { .. } => "outline",
            })
            .collect();
        assert_eq!(
            calls,
            [
                "blend on",
                "rect",
                "alpha test on",
                "rect",
                "text",
                "icon",
                "blend off"
            ]
        );
        // The row's drawRect leaves blending off for the name on it.
        assert_eq!(blended(&ops), [false]);
        // Without the background and rows, render's glEnable holds.
        s.get_mut(SHOW_BACKGROUND).value = false.into();
        s.get_mut(ROW_BACKGROUND).value = false.into();
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        assert_eq!(blended(&ops), [true]);
    }

    #[test]
    fn ping_bars_numbers_and_row_colours() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let mut s = module().settings;
        let mut board = Scoreboard::default();
        let pings = [-5, -1, 0, 1, 149, 150, 299, 300, 599, 600, 999, 1000];
        let players: Vec<(String, i16)> = pings.iter().map(|&p| (format!("P{p}"), p)).collect();
        let players: Vec<(&str, i16)> = players.iter().map(|(n, p)| (n.as_str(), *p)).collect();
        let tab = info(&players, 12);
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        let bars: Vec<(f32, f32)> = ops
            .iter()
            .filter_map(|o| match o {
                DrawOp::Icon { y, v, .. } => Some((*y, *v)),
                _ => None,
            })
            .collect();
        // -1 and 0 draw nothing; below -1 is the cross.
        let row = |i: usize| (i * 9 + 1) as f32;
        assert_eq!(
            bars,
            [
                (row(0), 216.0),
                (row(3), 176.0),
                (row(4), 176.0),
                (row(5), 184.0),
                (row(6), 184.0),
                (row(7), 192.0),
                (row(8), 192.0),
                (row(9), 200.0),
                (row(10), 200.0),
                (row(11), 208.0),
            ]
        );
        // As numbers, coloured by ping (1000 and over: white).
        s.get_mut(PING_AS_NUMBER).value = true.into();
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        let numbers: Vec<(String, f32, u32)> = ops
            .iter()
            .filter_map(|o| match o {
                DrawOp::Text { text, x, color, .. } if !text.starts_with('P') => {
                    Some((text.clone(), *x, *color))
                }
                _ => None,
            })
            .collect();
        let at = |t: &str| 151.0 - font.string_width(t) as f32;
        assert_eq!(numbers[0], ("-5".into(), at("-5"), 0xFF55FF55));
        assert_eq!(numbers[1], ("1".into(), at("1"), 0xFF55FF55));
        assert_eq!(numbers[3].2, 0xFFFFFF55);
        assert_eq!(numbers[5].2, 0xFFFF5555);
        assert_eq!(numbers[7].2, 0xFFAA0000);
        assert_eq!(numbers[9], ("1000".into(), at("1000"), 0xFFFFFFFF));
        s.get_mut(DYNAMIC_PING_COLOR).value = false.into();
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        assert!(ops.iter().all(|o| match o {
            DrawOp::Text { text, color, .. } => text.starts_with('P') || *color == 0xFFFFFF55,
            _ => true,
        }));
        // Rows in their ping's colour, at the row colour's alpha.
        s.get_mut(PING_ROW_COLOR).value = true.into();
        s.get_mut(SHOW_PING).value = false.into();
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        let colors: Vec<u32> = rects(&ops).iter().skip(1).map(|r| r.1).collect();
        assert_eq!(
            colors,
            [
                0x2055FF55, 0x2055FF55, 0x2055FF55, 0x2055FF55, 0x2055FF55, 0x20FFFF55, 0x20FFFF55,
                0x20FF5555, 0x20FF5555, 0x20AA0000, 0x20AA0000, 0x20FFFFFF,
            ]
        );
        assert!(!ops.iter().any(|o| matches!(o, DrawOp::Icon { .. })));
    }

    #[test]
    fn own_row_and_name_highlights() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let mut s = module().settings;
        s.get_mut(HIGHLIGHT_SELF_ROW).value = true.into();
        s.get_mut(HIGHLIGHT_SELF_NAME).value = true.into();
        s.get_mut(HIGHLIGHT_CB_ROWS).value = true.into();
        s.get_mut(HIGHLIGHT_CB_NAMES).value = true.into();
        let mut board = Scoreboard::default();
        board
            .handle_team("red", 0, "Red", "§c", "§7", 3, &["Tester".into()])
            .unwrap();
        let tab = info(&[("Tester", 20), ("Notch", 20)], 2);
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        let r = rects(&ops);
        assert_eq!(r[1].1, 0x40AA0000, "own row");
        assert_eq!(r[2].1, 0x20FFFFFF, "nobody is a CheatBreaker player");
        // The own name loses its colours (not gray) in the own colour.
        assert!(ops.contains(&DrawOp::text(
            "§rTester§7",
            1.0,
            1.0,
            0xFFCC2222u32 as i32,
            true
        )));
        assert!(ops.contains(&DrawOp::text("Notch", 1.0, 10.0, 0xFFFFFF, true)));
        assert!(!ops.iter().any(|o| matches!(o, DrawOp::Image { .. })));
    }

    #[test]
    fn list_objective_scores_need_room() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let s = module().settings;
        let mut board = Scoreboard::default();
        board.handle_objective("kills", "Kills", 0).unwrap();
        board.handle_display(0, "kills").unwrap();
        board.handle_score("Notch", 0, "kills", 7);
        let tab = info(&[("Notch", 20), ("jeb_", 20)], 2);
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        let end = 1 + 150 - 17;
        assert!(ops.contains(&DrawOp::text(
            "§e7",
            (end - font.string_width("§e7")) as f32,
            1.0,
            0xFFFFFF,
            true
        )));
        assert!(ops.contains(&DrawOp::text(
            "§e0",
            (end - font.string_width("§e0")) as f32,
            10.0,
            0xFFFFFF,
            true
        )));
        // func_96529_a gave jeb_ a score.
        let kills = board.get_objective("kills").unwrap();
        assert_eq!(board.score("jeb_", kills), Some(0));
        // 255 slots: 13 columns 23 wide leave no room.
        let tab = info(&[("Steve", 20)], 255);
        let (ops, _) = render_ops(&s, &font, &tab, "Tester", &mut board, 0, 0);
        assert!(
            !ops.iter()
                .any(|o| matches!(o, DrawOp::Text { text, .. } if text.starts_with("§e")))
        );
        assert_eq!(board.score("Steve", kills), None);
    }
}
