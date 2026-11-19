//! `AbstractSimpleCombatHudModule`: what the combat counters (CPS, Combo
//! Counter, Reach Display, Sprint Reset Counter) share — "Hide When Not
//! Attacking", the waiting message, the two-second reset — and the static
//! state the game code feeds them: `lastAttackTime`,
//! `ModuleReachDisplay.lastRange` and the combo and sprint reset hits.
//!
//! The game reports attacks and hurt entities through [`attack`],
//! [`attacked`] and [`entity_hurt`]. Java fires `TickEvent` after the
//! tick's packets and the port before them, so what the counters'
//! `TickEvent` handlers do is queued ([`queue`]) and runs once the packets
//! are in ([`after_packets`]).

use super::simple::{self, Java, Kind, Threw, View};
use crate::cb::hud::HudInfo;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::cell::RefCell;

pub const HIDE_WHEN_NOT_ATTACKING: &str = "Hide When Not Attacking";
pub const WAITING_BACKGROUND: &str = "Waiting (Background)";
pub const WAITING_NO_BACKGROUND: &str = "Waiting (No Background)";

/// `ModuleComboCounter`'s statics.
#[derive(Debug, Clone, PartialEq)]
pub struct Combo {
    /// `hits`: when each hit of the combo landed.
    pub hits: Vec<i64>,
    /// `lastAttacked`: the entity attacked last, until its hurt status
    /// arrives (−1 then).
    pub last_attacked: i32,
    /// `lastCombo`: the entity the combo is on.
    pub last_combo: i32,
}

impl Default for Combo {
    fn default() -> Self {
        Combo {
            hits: Vec::new(),
            last_attacked: -1,
            last_combo: 0,
        }
    }
}

/// `ModuleSprintResetCounter`'s statics, and the fields of its one
/// instance that its tick keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct SprintResets {
    /// `temphits`: hits landed while sprinting forward, not yet followed by
    /// a reset.
    pub temp_hits: Vec<i64>,
    /// `wTaps` / `sTaps`: the resets by letting go of forward (and
    /// pressing it again) or by pressing back.
    pub w_taps: Vec<i64>,
    pub s_taps: Vec<i64>,
    pub last_attacked: i32,
    pub last_combo: i32,
    /// `pressed`: forward was held at the last look.
    pub pressed: bool,
    /// `almostw`: forward was let go after a hit; pressing it again is a
    /// W-tap.
    pub almost_w: bool,
}

impl Default for SprintResets {
    fn default() -> Self {
        SprintResets {
            temp_hits: Vec::new(),
            w_taps: Vec::new(),
            s_taps: Vec::new(),
            last_attacked: -1,
            last_combo: 0,
            pressed: false,
            almost_w: false,
        }
    }
}

/// What the Sprint Reset Counter's `TickEvent` handler read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SprintTick {
    /// `System.currentTimeMillis`.
    pub now: i64,
    /// `keyBindForward.getIsKeyPressed() && thePlayer.isSprinting()`.
    pub forward_sprinting: bool,
    /// `wpressed` and `spressed`: the forward and back keys held, or what
    /// `Keyboard.isKeyDown` throws for a code it has no key for.
    pub w: Java<bool>,
    pub s: Java<bool>,
}

/// What a combat counter's `clear` empties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clear {
    /// `ModuleComboCounter.clear`: the hits.
    Combo,
    /// `ModuleReachDisplay.clear`: the last range.
    Reach,
}

/// A combat counter's `TickEvent` handler, waiting for the tick's packets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TickWork {
    /// `onTickEvent`: two seconds after the last attack the attack time
    /// goes back to 0 and the mod clears.
    Reset { now: i64, clear: Clear },
    /// `ModuleSprintResetCounter.onTick`.
    Sprint(SprintTick),
}

/// The combat counters' shared state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stats {
    /// `AbstractSimpleCombatHudModule.lastAttackTime` (0: no attack in
    /// the last two seconds).
    pub last_attack_time: i64,
    /// `ModuleReachDisplay.lastRange`.
    pub last_range: f64,
    pub combo: Combo,
    pub sprint: SprintResets,
    /// `keyBindForward.getIsKeyPressed()` where the packets and `TickEvent`
    /// read it: as the last tick's key handling left it.
    pub forward_binding: bool,
    /// The binding at this tick, for the next.
    next_forward_binding: bool,
    /// This tick's `TickEvent` handlers, in the order they were
    /// registered, until the packets are in.
    pending: Vec<TickWork>,
}

thread_local! {
    static STATS: RefCell<Stats> = RefCell::new(Stats::default());
}

/// The shared state.
pub fn with<R>(f: impl FnOnce(&mut Stats) -> R) -> R {
    STATS.with(|s| f(&mut s.borrow_mut()))
}

/// `lastAttackTime`.
pub fn last_attack_time() -> i64 {
    with(|s| s.last_attack_time)
}

/// `PlayerControllerMP.attackEntity` by the player: the distance from the
/// eyes to where the crosshair met the entity.
pub fn attack(range: f64) {
    let now = super::clock_ms();
    with(|s| {
        s.last_range = range;
        s.last_attack_time = now;
    });
}

/// `NetHandlerPlayClient.addToSendQueue` of an attack (`C02PacketUseEntity`)
/// on an entity the world has.
pub fn attacked(id: i32) {
    let now = super::clock_ms();
    with(|s| {
        s.combo.last_attacked = id;
        s.sprint.last_attacked = id;
        s.last_attack_time = now;
    });
}

/// `handleEntityStatus` with status 2 (hurt) for an entity the world has:
/// a hit on the entity attacked last counts for the combo (a hit on
/// another entity starts a new one), the player being hurt ends the combo,
/// and a hit while sprinting forward waits for a sprint reset.
pub fn entity_hurt(id: i32, player_id: i32, sprinting: bool) {
    let now = super::clock_ms();
    with(|s| {
        if s.combo.last_attacked == id {
            s.combo.last_attacked = -1;
            if s.combo.last_combo != id {
                s.combo.hits.clear();
            }
            s.combo.hits.push(now);
            s.combo.last_combo = id;
        } else if id == player_id {
            s.combo.hits.clear();
        }
        if s.sprint.last_attacked == id {
            s.sprint.last_attacked = -1;
            if s.sprint.last_combo != id {
                s.sprint.temp_hits.clear();
            }
            if s.forward_binding && sprinting {
                s.sprint.temp_hits.push(now);
            }
            s.sprint.last_combo = id;
        }
    });
}

/// Before the `TickEvent` handlers: what a tick the game did not run left
/// queued runs, and the forward binding the game code reads this tick
/// becomes the one the last tick ended with (Java handles the keys after
/// the packets and `TickEvent`).
pub fn begin_tick(info: &HudInfo) {
    after_packets();
    with(|s| {
        s.forward_binding = s.next_forward_binding;
        s.next_forward_binding = info.forward_pressed;
    });
}

/// Queue a counter's `TickEvent` handler for [`after_packets`].
pub fn queue(work: TickWork) {
    with(|s| s.pending.push(work));
}

/// The tick's packets are in: the counters' `TickEvent` handlers run.
pub fn after_packets() {
    with(|st| {
        for work in std::mem::take(&mut st.pending) {
            match work {
                TickWork::Reset { now, clear } => {
                    if now - st.last_attack_time > 2000 {
                        st.last_attack_time = 0;
                        match clear {
                            Clear::Combo => st.combo.hits.clear(),
                            Clear::Reach => st.last_range = 0.0,
                        }
                    }
                }
                TickWork::Sprint(t) => sprint_tick(st, &t),
            }
        }
    });
}

/// `ModuleSprintResetCounter.onTick`, from what it read at `TickEvent`.
fn sprint_tick(st: &mut Stats, t: &SprintTick) {
    let (Ok(w), Ok(s)) = (t.w, t.s) else {
        return;
    };
    let sp = &mut st.sprint;
    if t.forward_sprinting && !sp.temp_hits.is_empty() {
        if s {
            sp.s_taps.push(t.now);
            sp.temp_hits.clear();
            return;
        }
        if w && !sp.pressed {
            sp.pressed = true;
            if sp.almost_w {
                sp.w_taps.push(t.now);
            }
            sp.almost_w = false;
            sp.temp_hits.clear();
        } else if sp.pressed && !w {
            sp.pressed = false;
            sp.almost_w = true;
        }
    }
    if t.now - st.last_attack_time > 2000 {
        st.last_attack_time = 0;
        st.sprint.w_taps.clear();
        st.sprint.s_taps.clear();
    }
}

/// A key binding's code (`getKeyCode`).
pub fn binding(settings: &crate::settings::GameSettings, desc: &str) -> i32 {
    crate::keys::KEY_BINDINGS
        .iter()
        .find(|k| k.description == desc)
        .map_or(0, |k| k.code(settings))
}

/// `lastAttackTime != 0 || !hideWhenNotAttacking`.
pub fn shown(s: &Settings) -> bool {
    last_attack_time() != 0 || !s.bool(HIDE_WHEN_NOT_ATTACKING)
}

/// `getExtraSettings`'s "Hide When Not Attacking".
pub fn hide_setting(m: &mut Module, level: Level) {
    m.push(Setting::new(HIDE_WHEN_NOT_ATTACKING, false).level(level));
}

/// `getExtraFormatSettings`: the waiting messages, with and without the
/// background (in brackets without it when the mod has brackets).
pub fn waiting_settings(m: &mut Module, waiting: &str, brackets: bool) {
    m.push(
        Setting::new(WAITING_BACKGROUND, waiting)
            .cond(|c| c.own.bool(simple::SHOW_BACKGROUND))
            .level(Level::Advanced),
    );
    let no_background = if brackets && !waiting.is_empty() {
        format!("[{waiting}]")
    } else {
        waiting.to_string()
    };
    m.push(
        Setting::new(WAITING_NO_BACKGROUND, no_background)
            .cond(|c| !c.own.bool(simple::SHOW_BACKGROUND))
            .level(Level::Advanced),
    );
}

/// `pattern` replaced by a value that may be null: a
/// `NullPointerException` once the pattern is found.
pub fn replace_value(hay: &str, pattern: &str, value: Option<&str>) -> Java<String> {
    match value {
        Some(v) => simple::replace_all(hay, pattern, v),
        None if hay.contains(pattern) => Err(Threw),
        None => Ok(hay.to_string()),
    }
}

/// `getWaitingMessage`: before any attack, the waiting message for the
/// background setting (when not empty), with the label and the value in.
pub fn waiting_message<K: Kind>(k: &mut K, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
    if last_attack_time() != 0 {
        return Ok(None);
    }
    let format = if s.bool(simple::SHOW_BACKGROUND) {
        s.str(WAITING_BACKGROUND)
    } else {
        s.str(WAITING_NO_BACKGROUND)
    };
    if format.is_empty() {
        return Ok(None);
    }
    let format = format.to_string();
    let label = k.label(s, v)?;
    let text = simple::replace_all(&format, "%LABEL%", &label)?;
    let value = k.value(s, v)?;
    Ok(Some(replace_value(&text, "%VALUE%", value.as_deref())?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Fresh shared state at `now`.
    pub fn reset(now: i64) {
        with(|s| *s = Stats::default());
        super::super::set_clock(now);
    }

    fn tick(now: i64, w: bool, s: bool) -> TickWork {
        TickWork::Sprint(SprintTick {
            now,
            forward_sprinting: true,
            w: Ok(w),
            s: Ok(s),
        })
    }

    #[test]
    fn hooks_follow_the_java_handlers() {
        reset(1000);
        attack(2.5);
        assert_eq!(with(|s| (s.last_range, s.last_attack_time)), (2.5, 1000));
        // A hit on the attacked entity starts the combo.
        super::super::set_clock(1100);
        attacked(7);
        assert_eq!(
            with(|s| (
                s.combo.last_attacked,
                s.sprint.last_attacked,
                s.last_attack_time
            )),
            (7, 7, 1100)
        );
        entity_hurt(7, 1, true);
        with(|s| {
            assert_eq!(s.combo.hits, [1100]);
            assert_eq!((s.combo.last_attacked, s.combo.last_combo), (-1, 7));
            // The forward binding was not down: no sprint hit.
            assert!(s.sprint.temp_hits.is_empty());
            assert_eq!(s.sprint.last_combo, 7);
        });
        // A second hurt without a new attack does not count.
        entity_hurt(7, 1, true);
        assert_eq!(with(|s| s.combo.hits.len()), 1);
        // Hitting another entity starts over.
        attacked(8);
        entity_hurt(8, 1, true);
        assert_eq!(with(|s| s.combo.hits.clone()), [1100]);
        assert_eq!(with(|s| s.combo.last_combo), 8);
        attacked(8);
        entity_hurt(8, 1, true);
        assert_eq!(with(|s| s.combo.hits.len()), 2);
        // The player being hurt ends the combo.
        entity_hurt(1, 1, false);
        assert!(with(|s| s.combo.hits.is_empty()));
    }

    #[test]
    fn forward_binding_lags_a_tick() {
        reset(0);
        let down = HudInfo {
            forward_pressed: true,
            ..Default::default()
        };
        begin_tick(&down);
        assert!(!with(|s| s.forward_binding));
        begin_tick(&HudInfo::default());
        assert!(with(|s| s.forward_binding));
        // A sprinting hit with the binding down waits for a reset.
        attacked(3);
        entity_hurt(3, 1, true);
        assert_eq!(with(|s| s.sprint.temp_hits.len()), 1);
        begin_tick(&HudInfo::default());
        attacked(3);
        entity_hurt(3, 1, true);
        assert_eq!(with(|s| s.sprint.temp_hits.len()), 1, "binding up");
    }

    #[test]
    fn resets_wait_for_the_packets() {
        reset(0);
        with(|s| {
            s.last_attack_time = 1000;
            s.last_range = 3.1;
            s.combo.hits = vec![900];
        });
        queue(TickWork::Reset {
            now: 3000,
            clear: Clear::Reach,
        });
        after_packets();
        assert_eq!(with(|s| (s.last_attack_time, s.last_range)), (1000, 3.1));
        // Two seconds and a millisecond after the attack.
        queue(TickWork::Reset {
            now: 3001,
            clear: Clear::Reach,
        });
        queue(TickWork::Reset {
            now: 3001,
            clear: Clear::Combo,
        });
        assert_eq!(last_attack_time(), 1000, "waits for the packets");
        after_packets();
        with(|s| {
            assert_eq!((s.last_attack_time, s.last_range), (0, 0.0));
            // The second handler sees the time at 0 and clears too.
            assert!(s.combo.hits.is_empty());
        });
        // A tick the game did not run: its handlers run at the next one.
        with(|s| s.combo.hits = vec![5]);
        queue(TickWork::Reset {
            now: 9000,
            clear: Clear::Combo,
        });
        begin_tick(&HudInfo::default());
        assert!(with(|s| s.combo.hits.is_empty() && s.pending.is_empty()));
    }

    #[test]
    fn sprint_tick_counts_resets_after_the_packets() {
        reset(5000);
        with(|s| {
            s.last_attack_time = 4900;
            s.sprint.temp_hits = vec![4950];
            s.sprint.pressed = true;
        });
        // Forward let go after the hit, then pressed again: a W-tap.
        queue(tick(5000, false, false));
        assert!(with(|s| s.sprint.pressed), "waits for the packets");
        after_packets();
        assert_eq!(
            with(|s| (s.sprint.pressed, s.sprint.almost_w)),
            (false, true)
        );
        queue(tick(5050, true, false));
        after_packets();
        with(|s| {
            assert_eq!(s.sprint.w_taps, [5050]);
            assert!(s.sprint.temp_hits.is_empty());
            assert!(s.sprint.pressed && !s.sprint.almost_w);
        });
        // Back pressed after a hit: an S-tap.
        with(|s| s.sprint.temp_hits = vec![5100]);
        queue(tick(5100, true, true));
        after_packets();
        assert_eq!(with(|s| s.sprint.s_taps.clone()), [5100]);
        assert!(with(|s| s.sprint.temp_hits.is_empty()));
        // A hit that lands in the tick's packets is seen by that tick.
        with(|s| s.sprint.pressed = false);
        queue(tick(5150, true, false));
        with(|s| s.sprint.temp_hits = vec![5150]);
        after_packets();
        assert!(with(|s| s.sprint.pressed && s.sprint.temp_hits.is_empty()));
        // Without the forward binding and sprinting, nothing counts.
        with(|s| s.sprint.temp_hits = vec![5200]);
        queue(TickWork::Sprint(SprintTick {
            now: 5200,
            forward_sprinting: false,
            w: Ok(false),
            s: Ok(true),
        }));
        after_packets();
        assert_eq!(with(|s| s.sprint.s_taps.len()), 1);
        // A key code Keyboard cannot read ends the tick before the reset.
        queue(TickWork::Sprint(SprintTick {
            now: 9000,
            forward_sprinting: true,
            w: Err(Threw),
            s: Ok(false),
        }));
        after_packets();
        assert_eq!(last_attack_time(), 4900);
        // Two seconds without an attack clear the taps.
        queue(tick(9000, false, false));
        after_packets();
        with(|s| {
            assert_eq!(s.last_attack_time, 0);
            assert!(s.sprint.w_taps.is_empty() && s.sprint.s_taps.is_empty());
        });
    }

    #[test]
    fn replace_value_throws_only_on_a_match() {
        assert_eq!(
            replace_value("No Combo", "%VALUE%", None),
            Ok("No Combo".into())
        );
        assert_eq!(replace_value("%VALUE% hits", "%VALUE%", None), Err(Threw));
        assert_eq!(
            replace_value("%VALUE% hits", "%VALUE%", Some("3")),
            Ok("3 hits".into())
        );
    }
}
