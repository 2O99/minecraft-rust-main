//! `ModuleSprintResetCounter`: the sprint resets (W-taps by letting go of
//! forward, S-taps by pressing back) after hits landed sprinting.

use super::combat::{self, SprintTick, TickWork};
use super::simple::{self, Java, Kind, Threw, View};
use crate::cb::TickCtx;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const COUNTER: &str = "Counter";
pub const FORWARD: &str = "Forward";
pub const BACKWARDS: &str = "Backwards";
pub const HIGHER: &str = "Higher";

/// `Keyboard.getKeyName`: `null` for a code LWJGL has no name for, an
/// exception outside its 256 keys.
pub fn key_name(code: i32) -> Java<&'static str> {
    if !(0..256).contains(&code) {
        return Err(Threw);
    }
    Ok(crate::keys::key_name(code).unwrap_or("null"))
}

/// What `onTick` reads of a key: the mouse button of codes −99 and −100
/// (0 and 1, the other way round from the bindings), else the keyboard,
/// and nothing while a screen other than a container or the HUD editor
/// is open.
fn held(info: &crate::cb::hud::HudInfo, code: i32) -> Java<bool> {
    if info.screen_open && !info.container_open && !info.layout_editor_open {
        return Ok(false);
    }
    match code {
        -99 => Ok(info.mouse_held[0]),
        -100 => Ok(info.mouse_held[1]),
        c if (0..256).contains(&c) => Ok(info.keys_held.contains(&c)),
        _ => Err(Threw),
    }
}

/// The Sprint Reset Counter's own fields (its taps are
/// [`combat::SprintResets`]).
#[derive(Debug, Default)]
pub struct SprintResetCounter {
    /// `keyCode`: the forward or back key, as the last tick chose it.
    key_code: i32,
    /// `counter`: as the last value left it.
    counter: usize,
}

impl Kind for SprintResetCounter {
    /// `getExtraSettings`, which leaves the base's out: its own "Hide When
    /// Not Attacking".
    fn extra_settings(&self, m: &mut Module) {
        m.push(Setting::choice(
            COUNTER,
            FORWARD,
            &[FORWARD, BACKWARDS, HIGHER],
        ));
        combat::hide_setting(m, Level::Simple);
    }

    fn extra_format_settings(&self, m: &mut Module) {
        combat::waiting_settings(m, "", self.brackets());
    }

    /// `getValueString`: no exclusion.
    fn value(&mut self, s: &Settings, _v: &View<'_>) -> Java<Option<String>> {
        if !combat::shown(s) {
            return Ok(None);
        }
        let (w, b) = combat::with(|st| (st.sprint.w_taps.len(), st.sprint.s_taps.len()));
        self.counter = if s.str(COUNTER) == FORWARD { w } else { b };
        if s.str(COUNTER) == HIGHER {
            self.counter = w.max(b);
        }
        Ok(Some(self.counter.to_string()))
    }

    /// `getLabelString`: the key's name and "Tap" or "Taps".
    fn label(&mut self, s: &Settings, v: &View<'_>) -> Java<String> {
        let mut code = self.key_code;
        if s.str(COUNTER) == HIGHER {
            let (w, b) = combat::with(|st| (st.sprint.w_taps.len(), st.sprint.s_taps.len()));
            code = if b > w { v.back_code } else { v.forward_code };
        }
        let plural = if self.counter != 1 { "s" } else { "" };
        Ok(format!("{}Tap{plural}", key_name(code)?))
    }

    fn preview_string(&mut self, _s: &Settings, _v: &View<'_>) -> String {
        "4".into()
    }

    fn waiting_message(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        combat::waiting_message(self, s, v)
    }

    /// `onTick`: the keys are read now, the hits once the packets are in.
    fn tick(&mut self, s: &Settings, cx: &mut TickCtx<'_>) {
        let forward = combat::binding(cx.settings, "key.forward");
        let back = combat::binding(cx.settings, "key.back");
        self.key_code = if s.str(COUNTER) == FORWARD {
            forward
        } else {
            back
        };
        let forward_sprinting = combat::with(|st| st.forward_binding) && cx.info.sprinting;
        combat::queue(TickWork::Sprint(SprintTick {
            now: cx.now_ms,
            forward_sprinting,
            w: held(cx.info, forward),
            s: held(cx.info, back),
        }));
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleSprintResetCounter()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(
        super::SPRINT_RESET_COUNTER,
        "[4 WTaps]",
        SprintResetCounter::default(),
    );
    m.description = "Displays the amount of times you sprint reset.";
    m.creators = vec!["AgentManny"];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::combat::tests::reset;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;
    use std::collections::HashSet;

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(
            names(&m),
            base_names(
                &[COUNTER, combat::HIDE_WHEN_NOT_ATTACKING],
                &[combat::WAITING_BACKGROUND, combat::WAITING_NO_BACKGROUND],
                &[],
            )
        );
        let s = &m.settings;
        assert_eq!(s.str(COUNTER), FORWARD);
        assert_eq!(s.get(COUNTER).accepted, [FORWARD, BACKWARDS, HIGHER]);
        assert_eq!(s.get(COUNTER).level, None);
        assert_eq!(
            s.get(combat::HIDE_WHEN_NOT_ATTACKING).level,
            Some(Level::Simple)
        );
        assert_eq!(s.str(combat::WAITING_BACKGROUND), "");
        assert_eq!(s.str(combat::WAITING_NO_BACKGROUND), "");
        assert_eq!(
            m.description,
            "Displays the amount of times you sprint reset."
        );
        assert_eq!(m.creators, ["AgentManny"]);
    }

    fn tick(k: &mut SprintResetCounter, s: &Settings, info: &HudInfo, now_ms: i64) {
        let game = crate::settings::GameSettings::default();
        let dir = std::env::temp_dir();
        let mut cx = TickCtx {
            now_ms,
            server: None,
            info,
            settings: &game,
            game_dir: &dir,
        };
        k.tick(s, &mut cx);
    }

    /// A game tick as `Cb::tick` and the game run it.
    fn step(k: &mut SprintResetCounter, s: &Settings, info: &HudInfo, now_ms: i64) {
        combat::begin_tick(info);
        tick(k, s, info, now_ms);
        combat::after_packets();
    }

    fn hit() {
        combat::attacked(9);
        combat::entity_hurt(9, 1, true);
    }

    #[test]
    fn counts_w_taps_and_names_the_key() {
        reset(1000);
        let mut m = module();
        let mut k = SprintResetCounter::default();
        let info = HudInfo::default();
        let v = view(&info);
        // The label's key comes from the last tick (none yet: NONE).
        assert_eq!(k.value(&m.settings, &v), Ok(Some("0".into())));
        assert_eq!(k.label(&m.settings, &v), Ok("NONETaps".into()));
        // Sprinting forward; the binding reads down a tick later.
        let down = HudInfo {
            forward_pressed: true,
            sprinting: true,
            keys_held: HashSet::from([17]),
            ..Default::default()
        };
        let up = HudInfo {
            keys_held: HashSet::new(),
            ..down.clone()
        };
        step(&mut k, &m.settings, &down, 1000);
        hit();
        assert!(
            combat::with(|st| st.sprint.temp_hits.is_empty()),
            "binding up"
        );
        step(&mut k, &m.settings, &down, 1050);
        hit();
        assert_eq!(combat::with(|st| st.sprint.temp_hits.len()), 1);
        // W held at the next tick: only remembered (the hit is used up).
        step(&mut k, &m.settings, &down, 1100);
        assert!(combat::with(
            |st| st.sprint.pressed && st.sprint.temp_hits.is_empty()
        ));
        // Another hit, W let go and held again: one W-tap.
        hit();
        step(&mut k, &m.settings, &up, 1150);
        assert!(combat::with(|st| st.sprint.almost_w));
        step(&mut k, &m.settings, &down, 1200);
        assert_eq!(combat::with(|st| st.sprint.w_taps.clone()), [1200]);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("1".into())));
        assert_eq!(k.label(&m.settings, &v), Ok("WTap".into()));
        // Backwards counts the S-taps, named by the back key.
        m.settings.get_mut(COUNTER).value = BACKWARDS.into();
        step(&mut k, &m.settings, &up, 1250);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("0".into())));
        assert_eq!(k.label(&m.settings, &v), Ok("STaps".into()));
        // Higher: the larger count, named by the view's binding.
        m.settings.get_mut(COUNTER).value = HIGHER.into();
        assert_eq!(k.value(&m.settings, &v), Ok(Some("1".into())));
        assert_eq!(k.label(&m.settings, &v), Ok("WTap".into()));
        assert_eq!(k.preview_string(&m.settings, &v), "4");
    }

    #[test]
    fn keys_as_on_tick_reads_them() {
        let mut info = HudInfo {
            keys_held: HashSet::from([17]),
            mouse_held: [true, false, false],
            ..Default::default()
        };
        assert_eq!(held(&info, 17), Ok(true));
        assert_eq!(held(&info, 31), Ok(false));
        assert_eq!(held(&info, 0), Ok(false));
        // −99 is read as the left button and −100 as the right.
        assert_eq!(held(&info, -99), Ok(true));
        assert_eq!(held(&info, -100), Ok(false));
        assert_eq!(held(&info, -98), Err(Threw));
        assert_eq!(held(&info, 256), Err(Threw));
        // A chat or menu hides the keys; a container or the editor not.
        info.screen_open = true;
        assert_eq!(held(&info, 17), Ok(false));
        assert_eq!(held(&info, -98), Ok(false));
        info.container_open = true;
        assert_eq!(held(&info, 17), Ok(true));
        info.container_open = false;
        info.layout_editor_open = true;
        assert_eq!(held(&info, 17), Ok(true));
        assert_eq!(key_name(17), Ok("W"));
        assert_eq!(key_name(-100), Err(Threw));
        assert_eq!(key_name(255), Ok("null"));
    }

    #[test]
    fn a_key_on_tick_cannot_read_stops_the_reset() {
        reset(0);
        let mut k = SprintResetCounter::default();
        let mut m = module();
        // Back bound to the middle mouse button: Keyboard.isKeyDown(-98).
        let mut game = crate::settings::GameSettings::default();
        crate::keys::KEY_BINDINGS
            .iter()
            .find(|b| b.description == "key.back")
            .unwrap()
            .set_code(&mut game, -98);
        combat::with(|st| st.last_attack_time = 100);
        let info = HudInfo::default();
        let dir = std::env::temp_dir();
        let mut cx = TickCtx {
            now_ms: 5000,
            server: None,
            info: &info,
            settings: &game,
            game_dir: &dir,
        };
        m.settings.get_mut(COUNTER).value = BACKWARDS.into();
        k.tick(&m.settings, &mut cx);
        combat::after_packets();
        assert_eq!(combat::last_attack_time(), 100);
        // The key code was still set: the label throws on it.
        let v = view(&info);
        assert_eq!(k.label(&m.settings, &v), Err(Threw));
        m.settings.get_mut(combat::HIDE_WHEN_NOT_ATTACKING).value = Value::Bool(true);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("0".into())));
    }
}
