//! `ModuleReachDisplay`: how far from the eyes the last hit landed.

use super::combat::{self, Clear, TickWork};
use super::simple::{self, Exclusion, Java, Kind, Pattern, View};
use crate::cb::TickCtx;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const TRAILING_ZEROS: &str = "Show trailing zeros";
pub const DECIMALS: &str = "Decimals";

/// `getPreviewString`'s range, Java's `2.78003410578201503` (the same
/// double).
pub const PREVIEW_RANGE: f64 = 2.780_034_105_782_015;

/// A range as the settings write it: `String.format("%.Nf")` with the
/// trailing zeros, else `DecimalFormat("#.##…")`.
pub fn range_string(s: &Settings, range: f64) -> String {
    let decimals = s.int(DECIMALS).max(0) as usize;
    if s.bool(TRAILING_ZEROS) {
        simple::format_fixed(range, decimals)
    } else {
        simple::decimal_format(range, Pattern::hashes(decimals))
    }
}

/// The Reach Display: its range is [`combat::Stats::last_range`].
pub struct ReachDisplay;

impl Kind for ReachDisplay {
    fn extra_settings(&self, m: &mut Module) {
        combat::hide_setting(m, Level::Medium);
    }

    fn extra_format_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(TRAILING_ZEROS, true)
                .desc("Show all trailing zeros.")
                .level(Level::Medium)
                .cond(|c| c.own.int(DECIMALS) != 0),
        );
        m.push(
            Setting::new(DECIMALS, 1)
                .desc("Change how many decimals the mod should display.")
                .range(0, 16)
                .level(Level::Medium),
        );
        combat::waiting_settings(m, "", self.brackets());
    }

    fn exclusion(&self) -> Exclusion {
        Exclusion {
            min: 0,
            def: 2,
            max: 5,
        }
    }

    /// `getValueString`: the exclusion compares the whole blocks.
    fn value(&mut self, s: &Settings, _v: &View<'_>) -> Java<Option<String>> {
        let range = combat::with(|st| st.last_range);
        if simple::excluded(s, range as i32) {
            return Ok(None);
        }
        Ok(combat::shown(s).then(|| range_string(s, range)))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("blocks".into())
    }

    fn preview_string(&mut self, s: &Settings, _v: &View<'_>) -> String {
        range_string(s, PREVIEW_RANGE)
    }

    fn waiting_message(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        combat::waiting_message(self, s, v)
    }

    fn tick(&mut self, _s: &Settings, cx: &mut TickCtx<'_>) {
        combat::queue(TickWork::Reset {
            now: cx.now_ms,
            clear: Clear::Reach,
        });
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleReachDisplay()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::REACH_DISPLAY, "[2.8 blocks]", ReachDisplay);
    m.description = "Displays how far you hit an entity.";
    m.creators = vec!["dewgs"];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::combat::tests::reset;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;
    use crate::cb::{Cb, Owner};

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(
            names(&m),
            base_names(
                &[combat::HIDE_WHEN_NOT_ATTACKING],
                &[
                    TRAILING_ZEROS,
                    DECIMALS,
                    combat::WAITING_BACKGROUND,
                    combat::WAITING_NO_BACKGROUND
                ],
                &[],
            )
        );
        let s = &m.settings;
        assert_eq!(s.get(TRAILING_ZEROS).value, Value::Bool(true));
        assert_eq!(
            s.get(TRAILING_ZEROS).description,
            "Show all trailing zeros."
        );
        assert_eq!(s.get(DECIMALS).value, Value::Int(1));
        assert_eq!(
            (s.get(DECIMALS).min_f(), s.get(DECIMALS).max_f()),
            (Some(0.0), Some(16.0))
        );
        assert_eq!(
            s.get(DECIMALS).description,
            "Change how many decimals the mod should display."
        );
        for name in [TRAILING_ZEROS, DECIMALS, combat::HIDE_WHEN_NOT_ATTACKING] {
            assert_eq!(s.get(name).level, Some(Level::Medium));
        }
        assert_eq!(s.str(combat::WAITING_BACKGROUND), "");
        assert_eq!(s.str(combat::WAITING_NO_BACKGROUND), "");
        assert_eq!(s.get(simple::HIDDEN_VALUE).value, Value::Int(2));
        assert_eq!(
            (
                s.get(simple::HIDDEN_VALUE).min_f(),
                s.get(simple::HIDDEN_VALUE).max_f()
            ),
            (Some(0.0), Some(5.0))
        );
        assert_eq!(m.description, "Displays how far you hit an entity.");
        assert_eq!(m.creators, ["dewgs"]);

        let dir = std::env::temp_dir().join("cb-reach-conditions");
        let mut cb = Cb::new(&dir);
        cb.modules = vec![module()];
        let shown = |cb: &Cb| {
            let s = cb.modules[0].settings.get(TRAILING_ZEROS).clone();
            cb.condition_met(Owner::Module(0), &s)
        };
        assert!(shown(&cb));
        cb.modules[0].settings.get_mut(DECIMALS).value = Value::Int(0);
        assert!(!shown(&cb));
    }

    #[test]
    fn ranges_and_the_preview() {
        reset(0);
        let info = HudInfo::default();
        let v = view(&info);
        let mut m = module();
        let mut k = ReachDisplay;
        assert_eq!(Ok(PREVIEW_RANGE), "2.78003410578201503".parse::<f64>());
        assert_eq!(k.preview_string(&m.settings, &v), "2.8");
        combat::with(|st| st.last_range = 3.0);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("3.0".into())));
        let set = |m: &mut Module, decimals: i32, zeros: bool| {
            m.settings.get_mut(DECIMALS).value = Value::Int(decimals);
            m.settings.get_mut(TRAILING_ZEROS).value = zeros.into();
        };
        set(&mut m, 3, false);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("3".into())));
        assert_eq!(k.preview_string(&m.settings, &v), "2.78");
        set(&mut m, 16, true);
        assert_eq!(k.preview_string(&m.settings, &v), "2.7800341057820150");
        set(&mut m, 16, false);
        assert_eq!(k.preview_string(&m.settings, &v), "2.780034105782015");
        // No decimals: DecimalFormat keeps the point.
        set(&mut m, 0, false);
        assert_eq!(k.preview_string(&m.settings, &v), "3.");
        set(&mut m, 0, true);
        assert_eq!(k.preview_string(&m.settings, &v), "3");
        assert_eq!(k.label(&m.settings, &v), Ok("blocks".into()));
    }

    #[test]
    fn exclusion_reads_whole_blocks() {
        reset(0);
        let info = HudInfo::default();
        let v = view(&info);
        let mut m = module();
        let mut k = ReachDisplay;
        m.settings.get_mut(simple::HIDE_VALUE).value = "At".into();
        combat::with(|st| st.last_range = 2.99);
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        combat::with(|st| st.last_range = 3.01);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("3.0".into())));
    }

    #[test]
    fn two_seconds_after_the_attack_the_range_goes() {
        reset(500);
        combat::attack(3.4);
        let game = crate::settings::GameSettings::default();
        let info = HudInfo::default();
        let dir = std::env::temp_dir();
        let mut cx = TickCtx {
            now_ms: 2501,
            server: None,
            info: &info,
            settings: &game,
            game_dir: &dir,
        };
        ReachDisplay.tick(&Settings::default(), &mut cx);
        assert_eq!(
            combat::with(|st| st.last_range),
            3.4,
            "waits for the packets"
        );
        combat::after_packets();
        assert_eq!(
            combat::with(|st| (st.last_range, st.last_attack_time)),
            (0.0, 0)
        );
    }
}
