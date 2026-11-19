//! `ModuleScoreboard` ("Scoreboard"): the sidebar objective, moved and
//! restyled. CheatBreaker's `GuiIngame` no longer draws the sidebar itself
//! (vanilla's `func_96136_a` is gone and the objective it looks up is
//! thrown away), so with this mod off there is no sidebar. It is on by
//! default and draws on `GuiDrawBypassDebugEvent`, before the other mods.
//!
//! `removeNumbers()` also obeys `minimapRule`, which a CheatBreaker server
//! can set; the port has no such server, so the rule stays `NEUTRAL` and
//! the setting decides.

use super::{DrawOp, play, strip_color};
use crate::cb::anchor::GuiAnchor;
use crate::cb::hud::Hud;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{CondCtx, Level, Setting, Settings};
use crate::scoreboard::{ObjectiveId, Scoreboard};
use mc_render::VanillaFont;

pub const SHOW_BACKGROUND: &str = "Show Background";
pub const WIDTH_PADDING: &str = "Background Width Padding";
pub const SHOW_BORDER: &str = "Show Border";
pub const BORDER_THICKNESS: &str = "Border Thickness";
pub const REMOVE_NUMBERS: &str = "Remove Scoreboard numbers";
pub const TEXT_SHADOW: &str = "Text Shadow";
/// `customTextColor`
pub const STRIP_COLORS: &str = "Strip Formatting Colors";
pub const TEXT_COLOR: &str = "Text Color";
pub const NUMBERS_COLOR: &str = "Scoreboard Numbers Color";
pub const TOP_BACKGROUND_COLOR: &str = "Top Background Color";
pub const BACKGROUND_COLOR: &str = "Background Color";
pub const BORDER_COLOR: &str = "Border Color";

/// `new ModuleScoreboard()`.
pub fn module() -> Module {
    let mut m = Module::new(super::SCOREBOARD);
    m.set_default_anchor(GuiAnchor::RightMiddle);
    let background = |c: &CondCtx<'_>| c.own.bool(SHOW_BACKGROUND);
    // The first label has no customization level.
    m.push(Setting::label("Background Options"));
    m.push(Setting::new(SHOW_BACKGROUND, true).level(Level::Simple));
    m.push(
        Setting::new(WIDTH_PADDING, 4.0f32)
            .range(0.0f32, 10.0f32)
            .unit("px")
            .level(Level::Medium),
    );
    m.push(Setting::new(SHOW_BORDER, false).level(Level::Simple));
    m.push(
        Setting::new(BORDER_THICKNESS, 1.0f32)
            .range(0.25f32, 3.0f32)
            .unit("px")
            .level(Level::Medium)
            .cond(|c| c.own.bool(SHOW_BORDER) && c.own.bool(SHOW_BACKGROUND)),
    );
    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(Setting::new(REMOVE_NUMBERS, true).level(Level::Simple));
    m.push(Setting::new(TEXT_SHADOW, false).level(Level::Simple));
    m.push(Setting::label("Color Options").level(Level::Simple));
    m.push(Setting::new(STRIP_COLORS, false).level(Level::Medium));
    m.push(
        Setting::color(TEXT_COLOR, -1)
            .level(Level::Medium)
            .cond(|c| c.own.bool(STRIP_COLORS)),
    );
    m.push(
        Setting::color(NUMBERS_COLOR, 0xFFFF5555u32 as i32)
            .level(Level::Medium)
            .cond(|c| !c.own.bool(REMOVE_NUMBERS)),
    );
    m.push(
        Setting::color(TOP_BACKGROUND_COLOR, 0x60000000)
            .level(Level::Simple)
            .cond(background),
    );
    m.push(
        Setting::color(BACKGROUND_COLOR, 0x50000000)
            .level(Level::Simple)
            .cond(background),
    );
    m.push(
        Setting::color(BORDER_COLOR, 0x80000000u32 as i32)
            .level(Level::Simple)
            .cond(|c| c.own.bool(SHOW_BORDER)),
    );
    m.description = "Move and customize the Minecraft scoreboard to your liking.";
    m.set_default_state(true);
    m.imp = Some(Box::new(ScoreboardMod));
    m
}

/// `removeNumbers()` under the `NEUTRAL` minimap rule: the setting.
pub fn remove_numbers(s: &Settings) -> bool {
    s.bool(REMOVE_NUMBERS)
}

/// The board `onPreviewDraw` makes for the editor: an objective named
/// "CheatBreaker", shown as "§c§lCheat§f§lBreaker", with Steve and Alex at
/// 0.
pub fn preview_board() -> (Scoreboard, ObjectiveId) {
    let mut board = Scoreboard::default();
    let objective = board.new_objective("CheatBreaker");
    board.set_display_name(objective, "§c§lCheat§f§lBreaker");
    board.score_mut("Steve", Some(objective));
    board.score_mut("Alex", Some(objective));
    (board, objective)
}

/// The mod's own state: none.
pub struct ScoreboardMod;

impl ScoreboardMod {
    /// `scaleAndTranslate`, then the box's bottom-left corner moved to the
    /// mod's: `glTranslatef(removeNumbers ? -12 : 2, height, 0)`.
    fn place(m: &Module, hud: &mut Hud<'_, '_, '_>) {
        let scale = hud.master_scale(m);
        m.scale_and_translate(hud.list, hud.sw, hud.sh, scale, m.width, m.height);
        let x = if remove_numbers(&m.settings) {
            -12.0
        } else {
            2.0
        };
        hud.list.translate(x, m.height, 0.0);
    }

    /// `renderObjective`, sizing the mod.
    fn render(m: &mut Module, hud: &mut Hud<'_, '_, '_>, board: &Scoreboard, id: ObjectiveId) {
        let font = &hud.ctx.fonts.vanilla;
        let (ops, size) = objective_ops(&m.settings, font, board, id);
        if let Some((w, h)) = size {
            m.set_dimensions(w, h);
        }
        play(&ops, hud.list, hud.ctx);
    }
}

impl ModImpl for ScoreboardMod {
    /// `onPreviewDraw`: a made-up objective while the sidebar shows none.
    fn preview(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || hud.scoreboard.display_slot(1).is_some() {
            return;
        }
        hud.list.push();
        ScoreboardMod::place(m, hud);
        let (board, id) = preview_board();
        ScoreboardMod::render(m, hud, &board, id);
        hud.list.pop();
    }

    /// `onGuiDraw` (`GuiDrawBypassDebugEvent`): the sidebar objective.
    fn draw_bypass_debug(&mut self, m: &mut Module, hud: &mut Hud<'_, '_, '_>) {
        if !m.render_hud || (m.hidden_from_hud && !hud.info.layout_editor_open) {
            return;
        }
        hud.list.push();
        ScoreboardMod::place(m, hud);
        if let Some(id) = hud.scoreboard.display_slot(1) {
            let board = std::mem::take(hud.scoreboard);
            ScoreboardMod::render(m, hud, &board, id);
            *hud.scoreboard = board;
        }
        hud.list.pop();
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// `renderObjective`: the objective's scores, lowest at the bottom, each
/// row 9 high above the origin, under the title centred on the widest
/// "name: score"; with more than 15 scores nothing at all (but blending,
/// turned on first). Returns what is drawn and the size it gives the mod
/// (`None`: not drawn, the size stays).
pub fn objective_ops(
    s: &Settings,
    font: &VanillaFont,
    board: &Scoreboard,
    id: ObjectiveId,
) -> (Vec<DrawOp>, Option<(f32, f32)>) {
    let mut ops = vec![DrawOp::Blend(true)];
    let collection = board.sorted_scores(id);
    let remove_numbers = remove_numbers(s);
    let custom = s.bool(STRIP_COLORS);
    if collection.len() > 15 {
        return (ops, None);
    }
    let fh = font.font_height;
    let title = &board.objective(id).display_name;
    let mut n3 = font.string_width(title);
    let n4 = n3 + 16;
    for (name, points) in &collection {
        let string = format!("{}: §c{points}", board.format_player_name(name));
        n3 = n3.max(font.string_width(&string));
    }
    let (n5, n6, n7) = (0, 3, 0);
    let mut n8 = 0;
    let mut n9 = 0.0f32;
    let padding = s.float(WIDTH_PADDING);
    let width = if remove_numbers { -4.0 + padding } else { 0.0 };
    let left = (n7 - 2 + if remove_numbers { 14 } else { 0 }) as f32;
    let background = s.bool(SHOW_BACKGROUND);
    let shadow = s.bool(TEXT_SHADOW);
    let text_color = if custom { s.color(TEXT_COLOR) } else { -1 };
    let shown = |t: &str| {
        if custom {
            strip_color(t)
        } else {
            t.to_string()
        }
    };
    let size = collection.len() as i32;
    for (name, points) in &collection {
        let string = board.format_player_name(name);
        let string2 = points.to_string();
        n8 += 1;
        let n10 = n5 - n8 * fh;
        let n11 = (n3 + n6 + 6).max(n4);
        if background {
            ops.push(DrawOp::rect(
                left,
                n10 as f32,
                n11 as f32 + width,
                (n10 + fh) as f32,
                s.color(BACKGROUND_COLOR),
            ));
        }
        n9 = n11 as f32 - ((n7 - 2) as f32 + if remove_numbers { 18.0 - padding } else { 0.0 });
        let x = n7 as f32
            + if remove_numbers {
                14.0 + padding / 2.0
            } else {
                0.0
            };
        ops.push(DrawOp::Blend(true));
        ops.push(DrawOp::text(
            shown(&string),
            x,
            n10 as f32,
            text_color,
            shadow,
        ));
        if !remove_numbers {
            let x = n11 - font.string_width(&string2) - 2;
            ops.push(DrawOp::text(
                string2,
                x as f32,
                n10 as f32,
                s.color(NUMBERS_COLOR),
                shadow,
            ));
        }
        if n8 != size {
            continue;
        }
        if background {
            ops.push(DrawOp::rect(
                left,
                (n10 - fh - 1) as f32,
                n11 as f32 + width,
                (n10 - 1) as f32,
                s.color(TOP_BACKGROUND_COLOR),
            ));
            ops.push(DrawOp::rect(
                left,
                (n10 - 1) as f32,
                n11 as f32 + width,
                n10 as f32,
                s.color(BACKGROUND_COLOR),
            ));
        }
        let x = (n7 + n3 / 2 - font.string_width(title) / 2) as f32
            + if remove_numbers {
                12.0 + padding / 2.0
            } else {
                0.0
            };
        ops.push(DrawOp::text(
            shown(title),
            x,
            (n10 - fh) as f32,
            text_color,
            shadow,
        ));
        ops.push(DrawOp::Blend(false));
    }
    let right = (n3 + n6 + 6).max(n4);
    if s.bool(SHOW_BORDER) {
        let bt = s.float(BORDER_THICKNESS);
        ops.push(DrawOp::Outline {
            x1: left - bt,
            y1: -((size * fh + 10) as f32) - bt,
            x2: right as f32 + bt + width,
            y2: 0.0 + bt,
            thickness: bt,
            color: s.color(BORDER_COLOR) as u32,
        });
    }
    (ops, Some((n9, (size * fh + 10) as f32)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::setting::Value;

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        let s = &m.settings;
        let rows: Vec<(&str, String, Option<Level>)> = s
            .iter()
            .skip(5)
            .map(|s| (s.name.as_str(), s.value.java_string(), s.level))
            .collect();
        let expect = [
            ("label", "Background Options", None),
            (SHOW_BACKGROUND, "true", Some(Level::Simple)),
            (WIDTH_PADDING, "4.0", Some(Level::Medium)),
            (SHOW_BORDER, "false", Some(Level::Simple)),
            (BORDER_THICKNESS, "1.0", Some(Level::Medium)),
            ("label", "General Options", Some(Level::Simple)),
            (REMOVE_NUMBERS, "true", Some(Level::Simple)),
            (TEXT_SHADOW, "false", Some(Level::Simple)),
            ("label", "Color Options", Some(Level::Simple)),
            (STRIP_COLORS, "false", Some(Level::Medium)),
            (TEXT_COLOR, "-1", Some(Level::Medium)),
            (NUMBERS_COLOR, "-43691", Some(Level::Medium)),
            (TOP_BACKGROUND_COLOR, "1610612736", Some(Level::Simple)),
            (BACKGROUND_COLOR, "1342177280", Some(Level::Simple)),
            (BORDER_COLOR, "-2147483648", Some(Level::Simple)),
        ];
        let expect: Vec<(&str, String, Option<Level>)> = expect
            .iter()
            .map(|(n, v, l)| (*n, v.to_string(), *l))
            .collect();
        assert_eq!(rows, expect);
        let range = |n: &str| (s.get(n).min_f().unwrap(), s.get(n).max_f().unwrap());
        assert_eq!(range(WIDTH_PADDING), (0.0, 10.0));
        assert_eq!(range(BORDER_THICKNESS), (0.25, 3.0));
        assert_eq!(range(TEXT_COLOR), (i32::MIN as f64, i32::MAX as f64));
        assert_eq!(s.get(WIDTH_PADDING).unit, "px");
        assert_eq!(s.get(BORDER_THICKNESS).unit, "px");
        assert!(matches!(s.get(WIDTH_PADDING).value, Value::Float(_)));
        assert_eq!(m.default_anchor, Some(GuiAnchor::RightMiddle));
        assert!(m.default_state && m.enabled);
        assert!(m.not_render_hud, "Toggle HUD Keybind does nothing");
        assert_eq!(
            m.description,
            "Move and customize the Minecraft scoreboard to your liking."
        );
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
        assert!(!shown(&m, BORDER_THICKNESS));
        assert!(!shown(&m, NUMBERS_COLOR));
        assert!(!shown(&m, TEXT_COLOR));
        assert!(shown(&m, TOP_BACKGROUND_COLOR));
        m.settings.get_mut(SHOW_BORDER).value = true.into();
        m.settings.get_mut(REMOVE_NUMBERS).value = false.into();
        m.settings.get_mut(STRIP_COLORS).value = true.into();
        assert!(shown(&m, BORDER_THICKNESS));
        assert!(shown(&m, NUMBERS_COLOR));
        assert!(shown(&m, TEXT_COLOR));
        assert!(shown(&m, BORDER_COLOR));
        m.settings.get_mut(SHOW_BACKGROUND).value = false.into();
        assert!(!shown(&m, BORDER_THICKNESS));
        assert!(!shown(&m, BACKGROUND_COLOR));
        assert!(!shown(&m, TOP_BACKGROUND_COLOR));
        assert!(shown(&m, BORDER_COLOR));
    }

    /// "kills" shown as "Kills": Steve 1, Notch 3 (team red, "§c"), jeb_ 12.
    fn board() -> (Scoreboard, ObjectiveId) {
        let mut b = Scoreboard::default();
        b.handle_objective("kills", "Kills", 0).unwrap();
        for (p, v) in [("Notch", 3), ("jeb_", 12), ("Steve", 1)] {
            b.handle_score(p, 0, "kills", v);
        }
        b.handle_team("red", 0, "Red", "§c", "", 3, &["Notch".into()])
            .unwrap();
        let id = b.get_objective("kills").unwrap();
        (b, id)
    }

    fn texts(ops: &[DrawOp]) -> Vec<(String, f32, f32, u32)> {
        ops.iter()
            .filter_map(|o| match o {
                DrawOp::Text {
                    text, x, y, color, ..
                } => Some((text.clone(), *x, *y, *color)),
                _ => None,
            })
            .collect()
    }

    fn rects(ops: &[DrawOp]) -> Vec<[f32; 4]> {
        ops.iter()
            .filter_map(|o| match o {
                DrawOp::Rect { x1, y1, x2, y2, .. } => Some([*x1, *y1, *x2, *y2]),
                _ => None,
            })
            .collect()
    }

    /// Each text and whether it is drawn blended, from blending on.
    fn blended_texts(ops: &[DrawOp]) -> Vec<(String, bool)> {
        let mut on = true;
        let mut out = Vec::new();
        for op in ops {
            if let DrawOp::Text { text, .. } = op {
                out.push((text.clone(), op.blends(on)));
            }
            on = op.blend_after(on);
        }
        out
    }

    #[test]
    fn the_title_is_drawn_unblended_after_its_background() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let (b, id) = board();
        let mut s = module().settings;
        s.get_mut(REMOVE_NUMBERS).value = false.into();
        let (ops, _) = objective_ops(&s, &font, &b, id);
        // drawRect leaves blending off: each row turns it back on before
        // its name and score, nothing does after the title's two rects.
        let t = blended_texts(&ops);
        assert_eq!(t.len(), 7);
        assert_eq!(t[6], ("Kills".to_string(), false));
        assert!(t[..6].iter().all(|t| t.1));
        assert_eq!(ops.last(), Some(&DrawOp::Blend(false)));
        // Without the background nothing turns it off before the title.
        s.get_mut(SHOW_BACKGROUND).value = false.into();
        let (ops, _) = objective_ops(&s, &font, &b, id);
        assert!(blended_texts(&ops).iter().all(|t| t.1));
    }

    #[test]
    fn the_sidebar_with_the_numbers_shown() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let w = |s: &str| font.string_width(s);
        let (b, id) = board();
        let mut s = module().settings;
        s.get_mut(REMOVE_NUMBERS).value = false.into();
        let (ops, size) = objective_ops(&s, &font, &b, id);
        // The widest of the title and each "name: §cscore".
        let n3 = w("Kills")
            .max(w("Steve: §c1"))
            .max(w("§cNotch: §c3"))
            .max(w("jeb_: §c12"));
        let right = (n3 + 9).max(w("Kills") + 16);
        assert_eq!(size, Some(((right + 2) as f32, 37.0)));
        // Lowest score at the bottom, its number right-aligned in red.
        let red = 0xFFFF5555;
        assert_eq!(
            texts(&ops),
            [
                ("Steve".into(), 0.0, -9.0, 0xFFFFFFFF),
                ("1".into(), (right - w("1") - 2) as f32, -9.0, red),
                ("§cNotch".into(), 0.0, -18.0, 0xFFFFFFFF),
                ("3".into(), (right - w("3") - 2) as f32, -18.0, red),
                ("jeb_".into(), 0.0, -27.0, 0xFFFFFFFF),
                ("12".into(), (right - w("12") - 2) as f32, -27.0, red),
                // Centred on the widest line, above the top row.
                (
                    "Kills".into(),
                    (n3 / 2 - w("Kills") / 2) as f32,
                    -36.0,
                    0xFFFFFFFF
                ),
            ]
        );
        let r = right as f32;
        assert_eq!(
            rects(&ops),
            [
                [-2.0, -9.0, r, 0.0],
                [-2.0, -18.0, r, -9.0],
                [-2.0, -27.0, r, -18.0],
                [-2.0, -37.0, r, -28.0],
                [-2.0, -28.0, r, -27.0],
            ]
        );
        let colors: Vec<u32> = ops
            .iter()
            .filter_map(|o| match o {
                DrawOp::Rect { color, .. } => Some(*color),
                _ => None,
            })
            .collect();
        assert_eq!(
            colors,
            [0x50000000, 0x50000000, 0x50000000, 0x60000000, 0x50000000]
        );
    }

    #[test]
    fn the_sidebar_without_numbers_shifts_by_the_padding() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let w = |s: &str| font.string_width(s);
        let (b, id) = board();
        let mut s = module().settings;
        // The default: no numbers, 4 px of padding.
        let (ops, size) = objective_ops(&s, &font, &b, id);
        let n3 = w("Kills")
            .max(w("Steve: §c1"))
            .max(w("§cNotch: §c3"))
            .max(w("jeb_: §c12"));
        let right = (n3 + 9).max(w("Kills") + 16) as f32;
        // n9 = n11 - (-2 + 18 - padding)
        assert_eq!(size, Some((right - 12.0, 37.0)));
        let t = texts(&ops);
        assert_eq!(t.len(), 4, "no numbers");
        assert_eq!((t[0].1, t[0].2), (16.0, -9.0));
        assert_eq!(t[3].0, "Kills");
        assert_eq!(t[3].1, (n3 / 2 - w("Kills") / 2) as f32 + 14.0);
        assert_eq!(rects(&ops)[0], [12.0, -9.0, right, 0.0]);
        // More padding: wider background, text further in.
        s.get_mut(WIDTH_PADDING).value = 10.0f32.into();
        let (ops, size) = objective_ops(&s, &font, &b, id);
        assert_eq!(size, Some((right - 6.0, 37.0)));
        assert_eq!(texts(&ops)[0].1, 19.0);
        assert_eq!(rects(&ops)[0], [12.0, -9.0, right + 6.0, 0.0]);
    }

    #[test]
    fn fifteen_scores_at_most() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let mut b = Scoreboard::default();
        let id = b.add_objective("o");
        let s = module().settings;
        for i in 0..15 {
            *b.score_mut(&format!("P{i}"), Some(id)) = i;
        }
        let (ops, size) = objective_ops(&s, &font, &b, id);
        assert_eq!(size.unwrap().1, (15 * 9 + 10) as f32);
        assert_eq!(texts(&ops).len(), 16);
        // The title sits on the fifteenth row.
        assert_eq!(texts(&ops)[15].2, -144.0);
        *b.score_mut("P15", Some(id)) = 15;
        let (ops, size) = objective_ops(&s, &font, &b, id);
        // Only renderObjective's first call, glEnable(GL_BLEND).
        assert_eq!(ops, [DrawOp::Blend(true)]);
        assert_eq!(size, None, "the mod keeps its last size");
        // No scores: no rows and no title, only the size of an empty box.
        let mut empty = Scoreboard::default();
        let id = empty.add_objective("o");
        let (ops, size) = objective_ops(&s, &font, &empty, id);
        assert_eq!(ops, [DrawOp::Blend(true)]);
        assert_eq!(size, Some((0.0, 10.0)));
    }

    #[test]
    fn stripped_colours_border_and_shadow() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let (b, id) = board();
        let mut s = module().settings;
        s.get_mut(STRIP_COLORS).value = true.into();
        s.get_mut(TEXT_COLOR).value = (0xFF00FF00u32 as i32).into();
        s.get_mut(SHOW_BORDER).value = true.into();
        s.get_mut(BORDER_THICKNESS).value = 2.0f32.into();
        s.get_mut(TEXT_SHADOW).value = true.into();
        s.get_mut(SHOW_BACKGROUND).value = false.into();
        let (ops, _) = objective_ops(&s, &font, &b, id);
        let t = texts(&ops);
        assert_eq!(t[1].0, "§rNotch");
        assert!(t.iter().all(|t| t.3 == 0xFF00FF00));
        assert!(ops.iter().all(|o| !matches!(o, DrawOp::Rect { .. })));
        assert!(
            ops.iter()
                .all(|o| !matches!(o, DrawOp::Text { shadow: false, .. }))
        );
        let w = |s: &str| font.string_width(s);
        let n3 = w("Kills")
            .max(w("Steve: §c1"))
            .max(w("§cNotch: §c3"))
            .max(w("jeb_: §c12"));
        let right = (n3 + 9).max(w("Kills") + 16) as f32;
        assert_eq!(
            ops.last(),
            Some(&DrawOp::Outline {
                x1: 10.0,
                y1: -39.0,
                x2: right + 2.0,
                y2: 2.0,
                thickness: 2.0,
                color: 0x80000000,
            })
        );
    }

    #[test]
    fn the_preview_board_puts_steve_above_alex() {
        let Some(font) = super::super::test_font() else {
            return;
        };
        let (b, id) = preview_board();
        let (ops, size) = objective_ops(&module().settings, &font, &b, id);
        let t = texts(&ops);
        assert_eq!(t[0].0, "Alex");
        assert_eq!(t[0].2, -9.0);
        assert_eq!(t[1].0, "Steve");
        assert_eq!(t[2].0, "§c§lCheat§f§lBreaker");
        assert_eq!(size.unwrap().1, 28.0);
    }
}
