//! `ModuleCPS`: the clicks of the last second, left, right or both (with
//! a line between them).

use super::combat;
use super::simple::{self, Java, Kind, Rendered, View};
use crate::cb::TickCtx;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use mc_render::DrawList;
use std::any::Any;
use std::collections::VecDeque;

pub const PREVENT_DOUBLE_CLICKS: &str = "Prevent Double Clicks";
pub const COUNTER: &str = "Counter";
pub const LINE_COLOR: &str = "Line Color";

pub const LEFT: &str = "Left Clicks";
pub const RIGHT: &str = "Right Clicks";
pub const BOTH: &str = "Both";
pub const HIGHER: &str = "Higher";

/// The CPS mod's state.
#[derive(Debug, Default)]
pub struct Cps {
    /// `leftCPS` / `rightCPS`: when each click was.
    left: VecDeque<i64>,
    right: VecDeque<i64>,
    /// `leftClickCounter` and `space`, as the last value left them (null,
    /// which is as wide as "", before).
    left_counter: String,
    space: String,
    /// `hasClickedThisTick`.
    has_clicked_this_tick: bool,
}

impl Cps {
    /// The clicks in the last second (for tests).
    pub fn counts(&self) -> (usize, usize) {
        (self.left.len(), self.right.len())
    }
}

/// `RenderUtil.drawRectWithShadow`: the rect, over a copy a pixel down and
/// right at a quarter of its colour.
pub fn draw_rect_with_shadow(
    l: &mut DrawList,
    x: f32,
    y: f32,
    x2: f32,
    y2: f32,
    color: i32,
    shadow: bool,
) {
    if shadow {
        let c = color as u32;
        let quarter = |shift: u32| ((c >> shift & 255) / 4) << shift;
        let dark = (c & 0xFF00_0000) | quarter(16) | quarter(8) | quarter(0);
        l.rect(x + 1.0, y + 1.0, x2 + 1.0, y2 + 1.0, dark);
    }
    l.rect(x, y, x2, y2, color as u32);
}

/// `StringUtils.substringBefore`.
fn substring_before<'a>(s: &'a str, separator: &str) -> &'a str {
    s.find(separator).map_or(s, |i| &s[..i])
}

impl Kind for Cps {
    fn extra_settings(&self, m: &mut Module) {
        m.push(Setting::new(PREVENT_DOUBLE_CLICKS, false).cond(|_| false));
        m.push(
            Setting::choice(COUNTER, LEFT, &[LEFT, RIGHT, BOTH, HIGHER])
                .desc(
                    "Determines which and when clicks should be shown.\
                     \n\
                     \n§bLeft Clicks:§r Only show left clicks.\
                     \n§bRight Clicks:§r Only show right clicks.\
                     \n§bBoth:§r Show both left and right clicks.\
                     \n§bHigher:§r Shows either left or right clicks depending which has a higher amount.",
                )
                .level(Level::Simple),
        );
        combat::hide_setting(m, Level::Medium);
    }

    fn extra_format_settings(&self, m: &mut Module) {
        combat::waiting_settings(m, "", self.brackets());
    }

    fn extra_color_settings(&self, m: &mut Module) {
        m.push(
            Setting::color(LINE_COLOR, 0xFF20_2020_u32 as i32)
                .level(Level::Simple)
                .cond(|c| c.own.str(COUNTER) == BOTH),
        );
    }

    /// `getValueString`: the exclusion looks at the clicks before the old
    /// ones go.
    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        let counter = s.str(COUNTER);
        if simple::excluded(s, self.left.len() as i32) && counter == LEFT {
            return Ok(None);
        }
        if simple::excluded(s, self.right.len() as i32) && counter == RIGHT {
            return Ok(None);
        }
        if !combat::shown(s) {
            return Ok(None);
        }
        let since = v.now - 1000;
        self.left.retain(|&t| t >= since);
        self.right.retain(|&t| t >= since);
        self.left_counter = if counter != RIGHT {
            self.left.len().to_string()
        } else {
            String::new()
        };
        let right_counter = if counter != LEFT {
            self.right.len().to_string()
        } else {
            String::new()
        };
        self.space = if counter == BOTH { "  " } else { "" }.to_string();
        Ok(Some(if counter == HIGHER {
            self.left.len().max(self.right.len()).to_string()
        } else {
            format!("{}{}{}", self.left_counter, self.space, right_counter)
        }))
    }

    fn label(&mut self, s: &Settings, _v: &View<'_>) -> Java<String> {
        let counter = s.str(COUNTER);
        let right = counter == RIGHT || (counter == HIGHER && self.left.len() < self.right.len());
        Ok(format!("{}CPS", if right { "R" } else { "" }))
    }

    fn preview_string(&mut self, s: &Settings, _v: &View<'_>) -> String {
        if s.str(COUNTER) == BOTH { "9  2" } else { "9" }.to_string()
    }

    fn waiting_message(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        combat::waiting_message(self, s, v)
    }

    /// `drawRectWithShadow` after `render`: with both counters, a line
    /// between them, placed by the format (not the text drawn).
    fn after_render(&mut self, r: &mut Rendered<'_, '_>) {
        let s = r.settings;
        let background = s.bool(simple::SHOW_BACKGROUND);
        let centered = background || s.bool(simple::ALWAYS_CENTER);
        let total = if background {
            s.str(simple::FORMAT_BACKGROUND)
        } else {
            s.str(simple::FORMAT_NO_BACKGROUND)
        };
        let font = r.font;
        let mut x = font.string_width(substring_before(total, "%VALUE%")) as f32
            + font.string_width(&self.left_counter) as f32
            + (font.string_width(&self.space) as f32 / 2.0 - 0.1);
        let y = if centered {
            s.float(simple::BACKGROUND_HEIGHT) / 2.0 - 4.5
        } else {
            -1.0
        };
        let shadow = if background {
            s.bool(simple::TEXT_SHADOW_BACKGROUND)
        } else {
            s.bool(simple::TEXT_SHADOW_NO_BACKGROUND)
        };
        if centered {
            let Ok(label) = self.label(s, r.view) else {
                return;
            };
            let Ok(text) = simple::replace_all(total, "%LABEL%", &label)
                .and_then(|t| simple::replace_all(&t, "%VALUE%", r.value))
            else {
                return;
            };
            x += r.width / 2.0 - (font.string_width(&text) / 2) as f32;
        }
        if s.str(COUNTER) == BOTH {
            draw_rect_with_shadow(r.list, x, y, x + 1.0, y + 9.0, s.color(LINE_COLOR), shadow);
        }
    }

    fn tick(&mut self, _s: &Settings, _cx: &mut TickCtx<'_>) {
        self.has_clicked_this_tick = false;
    }

    /// `onClick`: a left or right click (the cancel of a second left click
    /// in a tick is never read).
    fn click(&mut self, s: &Settings, button: i32, now: i64) {
        if s.bool(PREVENT_DOUBLE_CLICKS) && self.has_clicked_this_tick {
            return;
        }
        if button == 0 {
            self.has_clicked_this_tick = true;
            self.left.push_back(now);
        }
        if button == 1 {
            self.right.push_back(now);
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleCPS()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::CPS, "[9 CPS]", Cps::default());
    m.description = "Displays your clicks per second.";
    m.creators = vec!["Fyu"];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::combat::tests::reset;
    use crate::cb::mods::simple::SimpleHud;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::module::ModImpl;
    use crate::cb::setting::Value;
    use crate::cb::{Cb, Owner};

    fn settings_with(counter: &str) -> Settings {
        let mut m = module();
        m.settings.get_mut(COUNTER).value = counter.into();
        m.settings
    }

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(
            names(&m),
            base_names(
                &[
                    PREVENT_DOUBLE_CLICKS,
                    COUNTER,
                    combat::HIDE_WHEN_NOT_ATTACKING
                ],
                &[combat::WAITING_BACKGROUND, combat::WAITING_NO_BACKGROUND],
                &[LINE_COLOR],
            )
        );
        let s = &m.settings;
        assert_eq!(s.get(PREVENT_DOUBLE_CLICKS).value, Value::Bool(false));
        assert_eq!(s.get(PREVENT_DOUBLE_CLICKS).level, None);
        assert_eq!(s.str(COUNTER), LEFT);
        assert_eq!(s.get(COUNTER).accepted, [LEFT, RIGHT, BOTH, HIGHER]);
        assert_eq!(s.get(COUNTER).level, Some(Level::Simple));
        assert!(s.get(COUNTER).description.starts_with(
            "Determines which and when clicks should be shown.\n\n§bLeft Clicks:§r Only show left clicks.\n"
        ));
        assert!(s.get(COUNTER).description.ends_with(
            "\n§bHigher:§r Shows either left or right clicks depending which has a higher amount."
        ));
        assert_eq!(
            s.get(combat::HIDE_WHEN_NOT_ATTACKING).level,
            Some(Level::Medium)
        );
        assert_eq!(s.str(combat::WAITING_BACKGROUND), "");
        assert_eq!(s.str(combat::WAITING_NO_BACKGROUND), "");
        assert_eq!(s.get(LINE_COLOR).value, Value::Int(-14671840));
        assert_eq!(s.get(LINE_COLOR).level, Some(Level::Simple));
        assert_eq!(s.str(simple::FORMAT_BACKGROUND), "%VALUE% %LABEL%");
        assert_eq!(m.description, "Displays your clicks per second.");
        assert_eq!(m.creators, ["Fyu"]);

        let dir = std::env::temp_dir().join("cb-cps-conditions");
        let mut cb = Cb::new(&dir);
        cb.modules = vec![module()];
        let shown = |cb: &Cb, name: &str| {
            let s = cb.modules[0].settings.get(name).clone();
            cb.condition_met(Owner::Module(0), &s)
        };
        assert!(!shown(&cb, PREVENT_DOUBLE_CLICKS));
        assert!(!shown(&cb, LINE_COLOR));
        assert!(shown(&cb, combat::WAITING_BACKGROUND));
        assert!(!shown(&cb, combat::WAITING_NO_BACKGROUND));
        cb.modules[0].settings.get_mut(COUNTER).value = BOTH.into();
        assert!(shown(&cb, LINE_COLOR));
    }

    #[test]
    fn counts_the_last_second() {
        reset(0);
        let info = HudInfo::default();
        let mut v = view(&info);
        let mut k = Cps::default();
        for t in [0, 100, 900, 1000] {
            k.click(&settings_with(LEFT), 0, t);
        }
        k.click(&settings_with(LEFT), 1, 950);
        k.click(&settings_with(LEFT), 2, 950);
        v.now = 1500;
        let s = settings_with(LEFT);
        assert_eq!(k.value(&s, &v), Ok(Some("2".into())));
        assert_eq!(k.counts(), (2, 1));
        assert_eq!(k.label(&s, &v), Ok("CPS".into()));
        let s = settings_with(RIGHT);
        assert_eq!(k.value(&s, &v), Ok(Some("1".into())));
        assert_eq!(k.label(&s, &v), Ok("RCPS".into()));
        let s = settings_with(BOTH);
        assert_eq!(k.value(&s, &v), Ok(Some("2  1".into())));
        assert_eq!(k.preview_string(&s, &v), "9  2");
        let s = settings_with(HIGHER);
        assert_eq!(k.value(&s, &v), Ok(Some("2".into())));
        assert_eq!(k.label(&s, &v), Ok("CPS".into()));
        // Higher names the right clicks while there are more of them.
        k.click(&s, 1, 2400);
        v.now = 2450;
        assert_eq!(k.value(&s, &v), Ok(Some("1".into())));
        assert_eq!(k.counts(), (0, 1));
        assert_eq!(k.label(&s, &v), Ok("RCPS".into()));
        assert_eq!(k.preview_string(&s, &v), "9");
    }

    #[test]
    fn exclusion_reads_the_clicks_before_they_expire() {
        reset(0);
        let info = HudInfo::default();
        let mut v = view(&info);
        let mut k = Cps::default();
        let mut s = settings_with(LEFT);
        s.get_mut(simple::HIDE_VALUE).value = "At".into();
        s.get_mut(simple::HIDDEN_VALUE).value = Value::Int(1);
        k.click(&s, 0, 0);
        v.now = 5000;
        // One click (long expired) is still counted for the exclusion.
        assert_eq!(k.value(&s, &v), Ok(None));
        s.get_mut(simple::HIDDEN_VALUE).value = Value::Int(0);
        assert_eq!(k.value(&s, &v), Ok(Some("0".into())));
        // Right Clicks is only excluded on the right clicks.
        let mut s = settings_with(RIGHT);
        s.get_mut(simple::HIDE_VALUE).value = "At".into();
        assert_eq!(k.value(&s, &v), Ok(None));
        s.get_mut(COUNTER).value = BOTH.into();
        assert_eq!(k.value(&s, &v), Ok(Some("0  0".into())));
    }

    #[test]
    fn hidden_when_not_attacking() {
        reset(0);
        let info = HudInfo::default();
        let v = view(&info);
        let mut k = Cps::default();
        let mut s = settings_with(LEFT);
        s.get_mut(combat::HIDE_WHEN_NOT_ATTACKING).value = true.into();
        assert_eq!(k.value(&s, &v), Ok(None));
        combat::with(|st| st.last_attack_time = 1);
        assert_eq!(k.value(&s, &v), Ok(Some("0".into())));
    }

    #[test]
    fn double_clicks_and_the_tick() {
        reset(0);
        let mut k = Cps::default();
        let mut s = settings_with(LEFT);
        s.get_mut(PREVENT_DOUBLE_CLICKS).value = true.into();
        k.click(&s, 0, 1);
        k.click(&s, 0, 2);
        // A right click after a left one in the same tick is dropped too.
        k.click(&s, 1, 3);
        assert_eq!(k.counts(), (1, 0));
        let mut hud = SimpleHud {
            kind: Box::new(k),
            icon_texture: None,
        };
        let mut m = module();
        m.settings = s.clone();
        let dir = std::env::temp_dir().join("cb-cps-tick");
        let game = crate::settings::GameSettings::default();
        let info = HudInfo::default();
        let mut cx = TickCtx {
            now_ms: 4,
            server: None,
            info: &info,
            settings: &game,
            game_dir: &dir,
        };
        hud.tick(&mut m, &mut cx);
        hud.click(&mut m, 0, 5);
        assert_eq!(hud.kind::<Cps>().unwrap().counts(), (2, 0));
    }

    /// The rects drawn into a list whose units are its pixels, as (left,
    /// top, right, bottom, ARGB).
    fn rects(l: &DrawList) -> Vec<(f32, f32, f32, f32, u32)> {
        let (w, h) = (l.target.0 as f32, l.target.1 as f32);
        let at = |v: &mc_render::GuiVertex| {
            let [x, y, _, cw] = v.position;
            ((x / cw * 0.5 + 0.5) * w, (0.5 - y / cw * 0.5) * h)
        };
        l.vertices
            .chunks(6)
            .map(|q| {
                let (left, bottom) = at(&q[0]);
                let (right, top) = at(&q[2]);
                let c = q[0].color;
                let argb = (c & 0xFF00_0000) | (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
                (left, top, right, bottom, argb)
            })
            .collect()
    }

    fn assert_rects(got: &[(f32, f32, f32, f32, u32)], want: &[(f32, f32, f32, f32, u32)]) {
        assert_eq!(got.len(), want.len(), "{got:?}");
        for (g, w) in got.iter().zip(want) {
            let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
            assert!(
                close(g.0, w.0)
                    && close(g.1, w.1)
                    && close(g.2, w.2)
                    && close(g.3, w.3)
                    && g.4 == w.4,
                "{got:?} != {want:?}"
            );
        }
    }

    #[test]
    fn the_line_follows_the_format() {
        let Some(font) = crate::cb::mods::test_font() else {
            return;
        };
        reset(0);
        let info = HudInfo::default();
        let v = view(&info);
        assert_eq!(
            ["0", " ", "[", "0  0 CPS"].map(|t| font.string_width(t)),
            [6, 4, 4, 42]
        );
        let draw = |k: &mut Cps, s: &Settings, value: &str| {
            let mut list = DrawList::new(100, 100, 100.0, 100.0);
            k.after_render(&mut Rendered {
                settings: s,
                view: &v,
                list: &mut list,
                font: &font,
                width: 56.0,
                value,
            });
            rects(&list)
        };
        let mut k = Cps::default();
        let mut s = settings_with(BOTH);
        let value = k.value(&s, &v).unwrap().unwrap();
        assert_eq!(value, "0  0");
        // Background "%VALUE% %LABEL%": "0" and half of "  " less 0.1 in,
        // plus where "0  0 CPS" starts in the 56 wide background; no
        // shadow.
        let x = 6.0 + (8.0 / 2.0 - 0.1) + (56.0 / 2.0 - 21.0);
        let y = 13.0 / 2.0 - 4.5;
        assert_rects(
            &draw(&mut k, &s, &value),
            &[(x, y, x + 1.0, y + 9.0, 0xFF20_2020)],
        );
        // No background "[%VALUE% %LABEL%]": after the bracket, a line
        // higher, with the shadow at a quarter of the colour.
        s.get_mut(simple::SHOW_BACKGROUND).value = false.into();
        let x = 4.0 + 6.0 + 3.9;
        assert_rects(
            &draw(&mut k, &s, &value),
            &[
                (x + 1.0, 0.0, x + 2.0, 9.0, 0xFF08_0808),
                (x, -1.0, x + 1.0, 8.0, 0xFF20_2020),
            ],
        );
        // Only with both counters.
        s.get_mut(COUNTER).value = LEFT.into();
        assert!(draw(&mut k, &s, "0").is_empty());
    }
}
