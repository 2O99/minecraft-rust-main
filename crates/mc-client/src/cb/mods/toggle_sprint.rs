//! `ModuleToggleSprint` and `MinecraftMovementInputHelper`: the sprint
//! and sneak keys made toggles, a faster creative flight on the sprint
//! key, and the status the mod shows.
//!
//! While the mod is enabled the player's living update is CheatBreaker's
//! own (`toggleSprintVersionOnLivingUpdate`, in the player code), which
//! reads the keys through [`update_move_state`] and the mod's settings
//! through [`active`].

use super::simple::{self, Java, Kind, Pattern, Size, View};
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use crate::entity::player::{InputState, MovementInput};
use std::any::Any;
use std::cell::RefCell;

pub const TOGGLE_SPRINT: &str = "Toggle Sprint";
pub const TOGGLE_SNEAK: &str = "Toggle Sneak";
pub const DOUBLE_TAP: &str = "Double Tap";
pub const FLY_BOOST: &str = "Fly Boost";
pub const FLY_BOOST_AMOUNT: &str = "Fly Boost Amount";
pub const FLY_BOOST_STRING: &str = "Fly Boost String";
pub const FLY_STRING: &str = "Fly String";
pub const RIDING_STRING: &str = "Riding String";
pub const DESCEND_STRING: &str = "Descend String";
pub const DISMOUNT_STRING: &str = "Dismount String";
pub const SNEAKING_STRING: &str = "Sneaking String";
pub const SPRINTING_HELD_STRING: &str = "Sprinting Held String";
pub const SPRINTING_VANILLA_STRING: &str = "Sprinting Vanilla String";
pub const SPRINTING_TOGGLE_STRING: &str = "Sprinting Toggle String";
pub const SNEAKING_TOGGLE_STRING: &str = "Sneaking Toggle String";

/// The format settings, their defaults in `getExtraFormatSettings` order.
const STRINGS: [(&str, &str); 10] = [
    (FLY_BOOST_STRING, "Flying (%BOOST%x boost)"),
    (FLY_STRING, "Flying"),
    (RIDING_STRING, "Riding"),
    (DESCEND_STRING, "Descending"),
    (DISMOUNT_STRING, "Dismounting"),
    (SNEAKING_STRING, "Sneaking (Key Held)"),
    (SPRINTING_HELD_STRING, "Sprinting (Key Held)"),
    (SPRINTING_VANILLA_STRING, "Sprinting (Vanilla)"),
    (SPRINTING_TOGGLE_STRING, "Sprinting (Toggled)"),
    (SNEAKING_TOGGLE_STRING, "Sneaking (Toggled)"),
];

/// The enabled mod's settings, as the player code reads them.
#[derive(Debug, Clone, PartialEq)]
pub struct Active {
    pub toggle_sprint: bool,
    pub toggle_sneak: bool,
    pub double_tap: bool,
    pub fly_boost: bool,
    pub fly_boost_amount: f32,
    pub fly_boost_string: String,
    pub fly_string: String,
    pub riding_string: String,
    pub descend_string: String,
    pub dismount_string: String,
    pub sneak_held_string: String,
    pub sprint_held_string: String,
    pub sprint_vanilla_string: String,
    pub sprint_toggled_string: String,
    pub sneak_toggled_string: String,
}

impl Active {
    pub fn of(s: &Settings) -> Active {
        let text = |name: &str| s.str(name).to_string();
        Active {
            toggle_sprint: s.bool(TOGGLE_SPRINT),
            toggle_sneak: s.bool(TOGGLE_SNEAK),
            double_tap: s.bool(DOUBLE_TAP),
            fly_boost: s.bool(FLY_BOOST),
            fly_boost_amount: s.float(FLY_BOOST_AMOUNT),
            fly_boost_string: text(FLY_BOOST_STRING),
            fly_string: text(FLY_STRING),
            riding_string: text(RIDING_STRING),
            descend_string: text(DESCEND_STRING),
            dismount_string: text(DISMOUNT_STRING),
            sneak_held_string: text(SNEAKING_STRING),
            sprint_held_string: text(SPRINTING_HELD_STRING),
            sprint_vanilla_string: text(SPRINTING_VANILLA_STRING),
            sprint_toggled_string: text(SPRINTING_TOGGLE_STRING),
            sneak_toggled_string: text(SNEAKING_TOGGLE_STRING),
        }
    }
}

/// `MinecraftMovementInputHelper`'s statics.
#[derive(Debug, Clone, PartialEq)]
pub struct Helper {
    /// `isSprinting`: the toggled sprint (on from the start).
    pub sprinting: bool,
    /// `superSusBoolean`: the sprint key was held more than 300 ms, so it
    /// worked as a held key.
    pub super_sus: bool,
    /// `aSusBoolean`: the sprint came from a double tap.
    pub a_sus: bool,
    /// `!toggleSprint`, as the last update read it.
    pub not_toggle: bool,
    /// When the sneak and sprint keys went down.
    pub sneak_pressed_at: i64,
    pub sprint_pressed_at: i64,
    /// The sneak and sprint keys were down at the last update.
    pub sneak_was_down: bool,
    pub sprint_was_down: bool,
    /// The sneak started while riding.
    pub sneak_riding: bool,
    /// Riding at the last update, and the toggled sprint before it.
    pub was_riding: bool,
    pub sprint_before_riding: bool,
    /// `toggleSprintString`: what the mod shows.
    pub status: String,
}

impl Default for Helper {
    fn default() -> Self {
        Helper {
            sprinting: true,
            super_sus: false,
            a_sus: false,
            not_toggle: false,
            sneak_pressed_at: 0,
            sprint_pressed_at: 0,
            sneak_was_down: false,
            sprint_was_down: false,
            sneak_riding: false,
            was_riding: false,
            sprint_before_riding: false,
            status: String::new(),
        }
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
    static HELPER: RefCell<Helper> = RefCell::new(Helper::default());
}

/// After each `TickEvent`: the mod's settings for the player code, while
/// it is enabled.
pub fn publish(m: Option<&Module>) {
    let active = m.filter(|m| m.enabled).map(|m| Active::of(&m.settings));
    ACTIVE.with(|a| *a.borrow_mut() = active);
}

/// The mod's settings while it is enabled (`toggleSprintMod.isEnabled()`).
pub fn active() -> Option<Active> {
    ACTIVE.with(|a| a.borrow().clone())
}

/// The helper's statics.
pub fn helper<R>(f: impl FnOnce(&mut Helper) -> R) -> R {
    HELPER.with(|h| f(&mut h.borrow_mut()))
}

/// `setSprintState`.
pub fn set_sprint_state(sprinting: bool, double_tapped: bool) {
    helper(|h| {
        h.sprinting = sprinting;
        h.a_sus = double_tapped;
    });
}

/// What the helper reads of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerView {
    /// `isRiding()`.
    pub riding: bool,
    /// `capabilities.isFlying` / `isCreativeMode`.
    pub flying: bool,
    pub creative: bool,
    /// `getFoodStats().getFoodLevel()`.
    pub food_level: i32,
}

/// `MinecraftMovementInputHelper.lIIIIlIIllIIlIIlIIIlIIllI(mc, input,
/// player)`, `updatePlayerMoveState` while the mod is on: the movement
/// keys, the sneak key as a toggle (a press shorter than 300 ms latches),
/// the sprint key toggling the sprint, then the status.
pub fn update_move_state(
    input: &mut MovementInput,
    keys: &InputState,
    p: &PlayerView,
    ts: &Active,
    now: i64,
) {
    helper(|h| {
        input.move_strafe = 0.0;
        input.move_forward = 0.0;
        if keys.forward {
            input.move_forward += 1.0;
        }
        if keys.back {
            input.move_forward -= 1.0;
        }
        if keys.left {
            input.move_strafe += 1.0;
        }
        if keys.right {
            input.move_strafe -= 1.0;
        }
        if p.riding && !h.was_riding {
            h.was_riding = true;
            h.sprint_before_riding = h.sprinting;
        } else if h.was_riding && !p.riding {
            h.was_riding = false;
            if h.sprint_before_riding && !h.sprinting {
                h.sprinting = true;
                h.sprint_pressed_at = now;
                h.sprint_was_down = true;
                h.super_sus = false;
            }
        }
        input.jump = keys.jump;
        if ts.toggle_sneak {
            if keys.sneak && !h.sneak_was_down {
                if p.riding || p.flying {
                    input.sneak = true;
                    h.sneak_riding = p.riding;
                } else {
                    input.sneak = !input.sneak;
                }
                h.sneak_pressed_at = now;
                h.sneak_was_down = true;
            }
            if !keys.sneak && h.sneak_was_down {
                if p.flying || h.sneak_riding || now - h.sneak_pressed_at > 300 {
                    input.sneak = false;
                }
                h.sneak_was_down = false;
            }
        } else {
            input.sneak = keys.sneak;
        }
        if input.sneak {
            input.move_strafe =
                (input.move_strafe as f64 * (1.7f32 as f64 * 0.176_470_583_285_427_56)) as f32;
            input.move_forward =
                (input.move_forward as f64 * (0.199_999_999_999_999_98 * 1.5)) as f32;
        }
        let fed = p.food_level as f32 > 6.0 || p.flying;
        let can_toggle = !input.sneak && !p.flying && fed;
        h.not_toggle = !ts.toggle_sprint;
        if (can_toggle || h.not_toggle)
            && keys.sprint
            && !h.sprint_was_down
            && !p.flying
            && !h.not_toggle
        {
            h.sprinting = !h.sprinting;
            h.sprint_pressed_at = now;
            h.sprint_was_down = true;
            h.super_sus = false;
        }
        if (can_toggle || h.not_toggle) && !keys.sprint && h.sprint_was_down {
            if now - h.sprint_pressed_at > 300 {
                h.super_sus = true;
            }
            h.sprint_was_down = false;
        }
        h.status = status(h, input, keys, p, ts);
    });
}

/// The status: flying (boosted), riding, sneaking or descending, or the
/// sprint held, toggled or vanilla (a held key, a double tap or the toggle
/// off).
fn status(
    h: &Helper,
    input: &MovementInput,
    keys: &InputState,
    p: &PlayerView,
    ts: &Active,
) -> String {
    let mut s = String::new();
    if p.flying {
        if ts.fly_boost && keys.sprint && p.creative {
            let boost = simple::decimal_format(ts.fly_boost_amount as f64, Pattern::HASH_POINT_00);
            s += &ts.fly_boost_string.replace("%BOOST%", &boost);
        } else {
            s += &ts.fly_string;
        }
    }
    if p.riding {
        s += &ts.riding_string;
    }
    if input.sneak {
        s = if p.flying {
            ts.descend_string.clone()
        } else if p.riding {
            ts.dismount_string.clone()
        } else if keys.sneak {
            s + &ts.sneak_held_string
        } else {
            s + &ts.sneak_toggled_string
        };
    } else if h.sprinting && !p.flying && !p.riding {
        let vanilla = h.super_sus || h.not_toggle || h.a_sus;
        s += if keys.sprint {
            &ts.sprint_held_string
        } else if vanilla {
            &ts.sprint_vanilla_string
        } else {
            &ts.sprint_toggled_string
        };
    }
    s
}

/// The ToggleSprint mod: its value is the helper's status.
pub struct ToggleSprint;

impl Kind for ToggleSprint {
    fn extra_settings(&self, m: &mut Module) {
        m.push(Setting::label("Toggle Sprint/Sneak Options").level(Level::Medium));
        m.push(
            Setting::new(TOGGLE_SPRINT, true)
                .desc("Makes sprinting toggleable instead of held down.")
                .level(Level::Simple),
        );
        m.push(
            Setting::new(TOGGLE_SNEAK, false)
                .desc("Makes sneaking toggleable instead of held down.")
                .level(Level::Simple),
        );
        m.push(
            Setting::new(DOUBLE_TAP, false)
                .desc(
                    "Determine if double tapping the moving forward key should make the player \
                     start sprinting.",
                )
                .level(Level::Simple),
        );
        m.push(Setting::label("Fly Boost"));
        m.push(
            Setting::new(FLY_BOOST, true)
                .desc("Determine if pressing the sprint key should boost the fly speed.")
                .level(Level::Simple),
        );
        m.push(
            Setting::new(FLY_BOOST_AMOUNT, 4.0f32)
                .desc("Change the boost amount.")
                .range(1.0f32, 10.0f32)
                .unit("x")
                .cond(|c| c.own.bool(FLY_BOOST))
                .level(Level::Simple),
        );
    }

    fn extra_format_settings(&self, m: &mut Module) {
        for (name, value) in STRINGS {
            m.push(Setting::new(name, value).level(Level::Advanced));
        }
    }

    fn size(&self) -> Size {
        Size::new(10.0, 13.0, 24.0, 40.0, 56.0, 120.0)
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    fn value(&mut self, _s: &Settings, _v: &View<'_>) -> Java<Option<String>> {
        let status = helper(|h| h.status.clone());
        Ok((!status.is_empty()).then_some(status))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("Sprint Status".into())
    }

    fn preview_string(&mut self, s: &Settings, _v: &View<'_>) -> String {
        s.str(SPRINTING_TOGGLE_STRING).to_string()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleToggleSprint()`: no background, not centred, and its HUD can
/// be hidden by its binding.
pub fn module() -> Module {
    let mut m = simple::module(
        super::TOGGLE_SPRINT,
        "[Sprinting (Toggled)]",
        1.0,
        false,
        false,
        ToggleSprint,
    );
    m.set_default_state(false);
    m.not_render_hud = false;
    m.description = "Makes your sprint and sneak keys toggleable.";
    m.creators = vec!["deeznueces"];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;
    use crate::cb::{Cb, Owner};

    fn reset() {
        helper(|h| *h = Helper::default());
    }

    /// The settings at their defaults.
    fn defaults() -> Active {
        Active::of(&module().settings)
    }

    fn walker() -> PlayerView {
        PlayerView {
            riding: false,
            flying: false,
            creative: false,
            food_level: 20,
        }
    }

    fn keys() -> InputState {
        InputState::default()
    }

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        let extra = [
            "label",
            TOGGLE_SPRINT,
            TOGGLE_SNEAK,
            DOUBLE_TAP,
            "label",
            FLY_BOOST,
            FLY_BOOST_AMOUNT,
        ];
        let format: Vec<&str> = STRINGS.iter().map(|(n, _)| *n).collect();
        assert_eq!(names(&m), base_names(&extra, &format, &[]));
        let s = &m.settings;
        let at = |name: &str| s.iter().position(|x| x.name == name).unwrap();
        assert_eq!(
            s.0[at(TOGGLE_SPRINT) - 1].value,
            Value::Str("Toggle Sprint/Sneak Options".into())
        );
        assert_eq!(s.0[at(TOGGLE_SPRINT) - 1].level, Some(Level::Medium));
        assert_eq!(s.0[at(FLY_BOOST) - 1].value, Value::Str("Fly Boost".into()));
        assert_eq!(s.0[at(FLY_BOOST) - 1].level, None);
        assert_eq!(s.get(TOGGLE_SPRINT).value, Value::Bool(true));
        assert_eq!(s.get(TOGGLE_SNEAK).value, Value::Bool(false));
        assert_eq!(s.get(DOUBLE_TAP).value, Value::Bool(false));
        assert_eq!(
            s.get(DOUBLE_TAP).description,
            "Determine if double tapping the moving forward key should make the player start sprinting."
        );
        assert_eq!(s.get(FLY_BOOST).value, Value::Bool(true));
        assert_eq!(s.get(FLY_BOOST_AMOUNT).value, Value::Float(4.0));
        assert_eq!(
            (
                s.get(FLY_BOOST_AMOUNT).min_f(),
                s.get(FLY_BOOST_AMOUNT).max_f()
            ),
            (Some(1.0), Some(10.0))
        );
        assert_eq!(s.get(FLY_BOOST_AMOUNT).unit, "x");
        for name in [
            TOGGLE_SPRINT,
            TOGGLE_SNEAK,
            DOUBLE_TAP,
            FLY_BOOST,
            FLY_BOOST_AMOUNT,
        ] {
            assert_eq!(s.get(name).level, Some(Level::Simple), "{name}");
        }
        for (name, value) in STRINGS {
            assert_eq!(s.str(name), value);
            assert_eq!(s.get(name).level, Some(Level::Advanced));
        }
        assert!(!s.bool(simple::SHOW_BACKGROUND));
        assert!(!s.bool(simple::ALWAYS_CENTER));
        assert_eq!(s.get(simple::BACKGROUND_WIDTH).max_f(), Some(120.0));
        assert_eq!(s.str(simple::FORMAT_BACKGROUND), "%VALUE%");
        assert_eq!(s.str(simple::FORMAT_NO_BACKGROUND), "[%VALUE%]");
        assert_eq!(
            m.preview,
            crate::cb::module::Preview::Label {
                text: "[Sprinting (Toggled)]".into(),
                size: 1.0
            }
        );
        assert!(!m.enabled && !m.not_render_hud);
        assert_eq!(
            m.description,
            "Makes your sprint and sneak keys toggleable."
        );
        assert_eq!(m.creators, ["deeznueces"]);

        let dir = std::env::temp_dir().join("cb-toggle-sprint-conditions");
        let mut cb = Cb::new(&dir);
        cb.modules = vec![module()];
        let shown = |cb: &Cb| {
            let s = cb.modules[0].settings.get(FLY_BOOST_AMOUNT).clone();
            cb.condition_met(Owner::Module(0), &s)
        };
        assert!(shown(&cb));
        cb.modules[0].settings.get_mut(FLY_BOOST).value = false.into();
        assert!(!shown(&cb));
    }

    #[test]
    fn published_only_while_enabled() {
        let mut m = module();
        publish(Some(&m));
        assert_eq!(active(), None);
        m.enabled = true;
        m.settings.get_mut(FLY_BOOST_AMOUNT).value = Value::Float(2.5);
        publish(Some(&m));
        assert_eq!(active().map(|a| a.fly_boost_amount), Some(2.5));
        publish(None);
        assert_eq!(active(), None);
    }

    #[test]
    fn sprint_key_toggles_the_sprint() {
        reset();
        let ts = defaults();
        let mut input = MovementInput::default();
        let p = walker();
        let forward = InputState {
            forward: true,
            ..keys()
        };
        // On from the start: toggled.
        update_move_state(&mut input, &forward, &p, &ts, 0);
        assert_eq!((input.move_forward, input.move_strafe), (1.0, 0.0));
        assert_eq!(helper(|h| h.status.clone()), "Sprinting (Toggled)");
        // A tap turns it off; holding the key shows it held.
        let sprint = InputState {
            sprint: true,
            ..forward
        };
        update_move_state(&mut input, &sprint, &p, &ts, 1000);
        assert!(!helper(|h| h.sprinting));
        assert_eq!(helper(|h| h.status.clone()), "");
        update_move_state(&mut input, &forward, &p, &ts, 1100);
        assert!(!helper(|h| h.super_sus || h.sprint_was_down));
        // Pressed again and held past 300 ms: a vanilla (held) sprint.
        update_move_state(&mut input, &sprint, &p, &ts, 2000);
        assert!(helper(|h| h.sprinting));
        assert_eq!(helper(|h| h.status.clone()), "Sprinting (Key Held)");
        update_move_state(&mut input, &forward, &p, &ts, 2301);
        assert!(helper(|h| h.super_sus));
        assert_eq!(helper(|h| h.status.clone()), "Sprinting (Vanilla)");
        // Toggle Sprint off: the key does nothing, the sprint reads vanilla.
        reset();
        let mut ts = defaults();
        ts.toggle_sprint = false;
        update_move_state(&mut input, &sprint, &p, &ts, 0);
        assert!(helper(|h| h.sprinting && h.not_toggle));
        assert_eq!(helper(|h| h.status.clone()), "Sprinting (Key Held)");
        update_move_state(&mut input, &forward, &p, &ts, 50);
        assert_eq!(helper(|h| h.status.clone()), "Sprinting (Vanilla)");
        // Hungry: the key cannot toggle.
        reset();
        let hungry = PlayerView { food_level: 6, ..p };
        update_move_state(&mut input, &sprint, &hungry, &defaults(), 0);
        assert!(helper(|h| h.sprinting && !h.sprint_was_down));
    }

    #[test]
    fn sneak_key_latches_on_a_short_press() {
        reset();
        let mut ts = defaults();
        ts.toggle_sneak = true;
        let mut input = MovementInput::default();
        let p = walker();
        let sneak = InputState {
            sneak: true,
            forward: true,
            left: true,
            ..keys()
        };
        let up = InputState {
            forward: true,
            left: true,
            ..keys()
        };
        update_move_state(&mut input, &sneak, &p, &ts, 0);
        assert!(input.sneak);
        let slow_strafe = (1.7f32 as f64 * 0.176_470_583_285_427_56) as f32;
        let slow_forward = (0.199_999_999_999_999_98 * 1.5) as f32;
        assert_eq!(
            (input.move_strafe, input.move_forward),
            (slow_strafe, slow_forward)
        );
        assert_eq!(helper(|h| h.status.clone()), "Sneaking (Key Held)");
        // Let go within 300 ms: still sneaking, toggled.
        update_move_state(&mut input, &up, &p, &ts, 300);
        assert!(input.sneak);
        assert_eq!(helper(|h| h.status.clone()), "Sneaking (Toggled)");
        // Pressed again: off.
        update_move_state(&mut input, &sneak, &p, &ts, 1000);
        assert!(!input.sneak);
        update_move_state(&mut input, &up, &p, &ts, 1100);
        // Pressed and held past 300 ms: a held sneak, off on release.
        update_move_state(&mut input, &sneak, &p, &ts, 2000);
        assert!(input.sneak);
        update_move_state(&mut input, &up, &p, &ts, 2301);
        assert!(!input.sneak);
        // Without Toggle Sneak the key is the sneak.
        update_move_state(&mut input, &sneak, &p, &defaults(), 3000);
        assert!(input.sneak);
        update_move_state(&mut input, &up, &p, &defaults(), 3010);
        assert!(!input.sneak);
    }

    #[test]
    fn flying_status_and_boost() {
        reset();
        let ts = defaults();
        let mut input = MovementInput::default();
        let flying = PlayerView {
            flying: true,
            creative: true,
            ..walker()
        };
        let sprint = InputState {
            sprint: true,
            ..keys()
        };
        update_move_state(&mut input, &keys(), &flying, &ts, 0);
        assert_eq!(helper(|h| h.status.clone()), "Flying");
        update_move_state(&mut input, &sprint, &flying, &ts, 0);
        assert_eq!(helper(|h| h.status.clone()), "Flying (4.00x boost)");
        // Flying, the sprint key never toggles.
        assert!(helper(|h| h.sprinting && !h.sprint_was_down));
        let mut ts = defaults();
        ts.fly_boost_amount = 1.1;
        update_move_state(&mut input, &sprint, &flying, &ts, 0);
        assert_eq!(helper(|h| h.status.clone()), "Flying (1.10x boost)");
        // Descending replaces the flight.
        let sneak = InputState {
            sneak: true,
            ..keys()
        };
        update_move_state(&mut input, &sneak, &flying, &ts, 0);
        assert_eq!(helper(|h| h.status.clone()), "Descending");
    }

    #[test]
    fn the_mod_shows_the_status() {
        reset();
        let m = module();
        let info = HudInfo::default();
        let v = view(&info);
        let mut k = ToggleSprint;
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        assert_eq!(k.preview_string(&m.settings, &v), "Sprinting (Toggled)");
        helper(|h| h.status = "Flying".into());
        assert_eq!(k.value(&m.settings, &v), Ok(Some("Flying".into())));
        assert_eq!(k.label(&m.settings, &v), Ok("Sprint Status".into()));
        set_sprint_state(false, true);
        assert!(helper(|h| !h.sprinting && h.a_sus));
    }
}
