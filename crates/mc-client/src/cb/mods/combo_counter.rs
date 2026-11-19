//! `ModuleComboCounter`: the hits landed in a row on one entity, until two
//! seconds without an attack or a hit taken.

use super::combat::{self, Clear, TickWork};
use super::simple::{self, Java, Kind, View};
use crate::cb::TickCtx;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Settings};
use std::any::Any;

/// The Combo Counter: its hits are [`combat::Combo`]'s.
pub struct ComboCounter;

impl Kind for ComboCounter {
    fn extra_settings(&self, m: &mut Module) {
        combat::hide_setting(m, Level::Medium);
    }

    fn extra_format_settings(&self, m: &mut Module) {
        combat::waiting_settings(m, "No %LABEL%", self.brackets());
    }

    fn value(&mut self, s: &Settings, _v: &View<'_>) -> Java<Option<String>> {
        let hits = combat::with(|st| st.combo.hits.len()) as i32;
        if simple::excluded(s, hits) {
            return Ok(None);
        }
        Ok(combat::shown(s).then(|| hits.to_string()))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("Combo".into())
    }

    fn preview_string(&mut self, _s: &Settings, _v: &View<'_>) -> String {
        "6".into()
    }

    fn waiting_message(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        combat::waiting_message(self, s, v)
    }

    fn tick(&mut self, _s: &Settings, cx: &mut TickCtx<'_>) {
        combat::queue(TickWork::Reset {
            now: cx.now_ms,
            clear: Clear::Combo,
        });
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleComboCounter()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::COMBO_COUNTER, "[6 Combo]", ComboCounter);
    m.description = "Displays how many times you hit someone in a row within 2 seconds.";
    m.creators = vec!["Erouax"];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::combat::tests::reset;
    use crate::cb::mods::simple::SimpleHud;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(
            names(&m),
            base_names(
                &[combat::HIDE_WHEN_NOT_ATTACKING],
                &[combat::WAITING_BACKGROUND, combat::WAITING_NO_BACKGROUND],
                &[],
            )
        );
        let s = &m.settings;
        assert_eq!(
            s.get(combat::HIDE_WHEN_NOT_ATTACKING).value,
            Value::Bool(false)
        );
        assert_eq!(
            s.get(combat::HIDE_WHEN_NOT_ATTACKING).level,
            Some(Level::Medium)
        );
        assert_eq!(s.str(combat::WAITING_BACKGROUND), "No %LABEL%");
        assert_eq!(s.str(combat::WAITING_NO_BACKGROUND), "[No %LABEL%]");
        for name in [combat::WAITING_BACKGROUND, combat::WAITING_NO_BACKGROUND] {
            assert_eq!(s.get(name).level, Some(Level::Advanced));
        }
        assert_eq!(s.get(simple::HIDDEN_VALUE).max, Some(Value::Int(30)));
        assert_eq!(
            m.description,
            "Displays how many times you hit someone in a row within 2 seconds."
        );
        assert_eq!(m.creators, ["Erouax"]);
    }

    #[test]
    fn counts_the_hits_and_waits_for_an_attack() {
        reset(1000);
        let info = HudInfo::default();
        let v = view(&info);
        let mut m = module();
        let mut hud = m.imp.take().unwrap();
        let hud = hud.as_any_mut().downcast_mut::<SimpleHud>().unwrap();
        // No attack yet: the waiting message, with the label in.
        assert_eq!(
            hud.counter(&m.settings, &v, "0", false),
            Ok("No Combo".into())
        );
        m.settings.get_mut(simple::SHOW_BACKGROUND).value = false.into();
        assert_eq!(
            hud.counter(&m.settings, &v, "0", false),
            Ok("[No Combo]".into())
        );
        // Two hits on entity 5.
        combat::attacked(5);
        combat::entity_hurt(5, 1, false);
        combat::attacked(5);
        combat::entity_hurt(5, 1, false);
        let mut k = ComboCounter;
        assert_eq!(k.value(&m.settings, &v), Ok(Some("2".into())));
        assert_eq!(
            hud.counter(&m.settings, &v, "2", false),
            Ok("[2 Combo]".into())
        );
        // The exclusion reads the hits.
        m.settings.get_mut(simple::HIDE_VALUE).value = "Below".into();
        m.settings.get_mut(simple::HIDDEN_VALUE).value = Value::Int(3);
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        m.settings.get_mut(simple::HIDE_VALUE).value = "OFF".into();
        // A waiting message with the value in it shows the hits.
        m.settings.get_mut(combat::WAITING_NO_BACKGROUND).value = "%VALUE% %LABEL%!".into();
        combat::with(|st| st.last_attack_time = 0);
        assert_eq!(
            hud.counter(&m.settings, &v, "2", false),
            Ok("2 Combo!".into())
        );
        // Hidden when not attacking: no value, so the value's null makes the
        // message throw.
        m.settings.get_mut(combat::HIDE_WHEN_NOT_ATTACKING).value = true.into();
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        assert_eq!(k.waiting_message(&m.settings, &v), Err(simple::Threw));
        assert_eq!(k.preview_string(&m.settings, &v), "6");
    }

    #[test]
    fn two_seconds_after_the_attack_the_hits_go() {
        reset(1000);
        combat::attacked(5);
        combat::entity_hurt(5, 1, false);
        let game = crate::settings::GameSettings::default();
        let info = HudInfo::default();
        let dir = std::env::temp_dir();
        let tick = |now_ms| {
            let mut cx = TickCtx {
                now_ms,
                server: None,
                info: &info,
                settings: &game,
                game_dir: &dir,
            };
            ComboCounter.tick(&Settings::default(), &mut cx);
            combat::after_packets();
        };
        tick(3000);
        assert_eq!(combat::with(|st| st.combo.hits.len()), 1);
        tick(3001);
        assert!(combat::with(|st| st.combo.hits.is_empty()));
        assert_eq!(combat::last_attack_time(), 0);
    }
}
