//! "Time Changer", ported from the 600 Client (`TimeChangerModule` and
//! `V17TimeChangerHooks`): the time of day the client shows (the sky, the
//! light, the sun and moon, the clock) set to day, sunset or night, or to
//! the computer's clock. The world's own time, the server's or the save's,
//! carries on underneath and is what the game keeps and saves.
//!
//! Two differences from the 600 Client: its "Horizon Y Level" is a setting
//! nothing reads, here it moves the height the sky darkens below; and its
//! "Use Real Current Time" puts midnight at sunrise (time 0), six hours
//! early, here 06:00 is sunrise and noon is noon.

use crate::cb::Cb;
use crate::cb::module::{ModImpl, Module};
use crate::cb::setting::{Level, Setting, Settings};

pub const OVERWORLD_SKY: &str = "Overworld Sky";
pub const HORIZON_Y_LEVEL: &str = "Horizon Y Level";
pub const USE_REAL_CURRENT_TIME: &str = "Use Real Current Time";
pub const TIME_PASSAGE: &str = "Time Passage";

pub const DAY: &str = "Day";
pub const SUNSET: &str = "Sunset";
pub const NIGHT: &str = "Night";

/// `DAY_TIME`, `SUNSET_TIME` and `NIGHT_TIME`.
pub const DAY_TIME: i64 = 6000;
pub const SUNSET_TIME: i64 = 12000;
pub const NIGHT_TIME: i64 = 18000;

/// `new TimeChangerModule()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::TIME_CHANGER);
    m.set_default_state(false);
    m.push(
        Setting::choice(OVERWORLD_SKY, DAY, &[DAY, SUNSET, NIGHT])
            .desc("Controls the sky style used in the overworld.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(HORIZON_Y_LEVEL, 0)
            .range(-64, 256)
            .desc("Adjusts the horizon height offset.")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(USE_REAL_CURRENT_TIME, false)
            .desc("Uses your system clock for the time of day.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(TIME_PASSAGE, false)
            .desc("Allows time to continue moving after applying the selected time.")
            .level(Level::Simple),
    );
    m.set_preview_label("Time Changer", 1.0);
    m.description = "Changes the client-side time of day and overworld sky.";
    m.creators = vec!["600 Client"];
    m.imp = Some(Box::new(TimeChanger::default()));
    m
}

/// `selectedTime`: the "Overworld Sky" as a time of day.
pub fn selected_time(s: &Settings) -> i64 {
    match s.str(OVERWORLD_SKY) {
        SUNSET => SUNSET_TIME,
        NIGHT => NIGHT_TIME,
        _ => DAY_TIME,
    }
}

/// The time of day at `hour`:`minute` on the clock: 06:00 is sunrise (0),
/// noon 6000, 18:00 sunset (12000) and midnight 18000.
pub fn real_time(hour: u32, minute: u32) -> i64 {
    let minutes = i64::from(hour) * 60 + i64::from(minute);
    (minutes * 24000 / 1440 - DAY_TIME).rem_euclid(24000)
}

/// The settings the shown time follows; a change starts "Time Passage"
/// over (`onSettingChanged`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub selected: i64,
    pub real: bool,
    pub passage: bool,
}

impl Choice {
    pub fn of(s: &Settings) -> Choice {
        Choice {
            selected: selected_time(s),
            real: s.bool(USE_REAL_CURRENT_TIME),
            passage: s.bool(TIME_PASSAGE),
        }
    }
}

/// The Time Changer's state: the time "Time Passage" applied, moving on
/// since (`applied`).
#[derive(Debug, Default)]
pub struct TimeChanger {
    passing: Option<i64>,
    last: Option<Choice>,
}

impl TimeChanger {
    /// One client tick (`updateTimeChanger`): the time to show, given the
    /// clock's (`real`) and whether the world's time moves at all
    /// (`doDaylightCycle`).
    pub fn tick(&mut self, choice: Choice, real: i64, daylight_cycle: bool) -> i64 {
        if self.last != Some(choice) {
            self.passing = None;
            self.last = Some(choice);
        }
        if choice.real {
            return real;
        }
        if !choice.passage {
            return choice.selected;
        }
        // Applied once, then the client's clock moves it on a tick at a
        // time, as WorldClient.tick does the world's.
        let t = match self.passing {
            None => choice.selected,
            Some(t) if daylight_cycle => t + 1,
            Some(t) => t,
        };
        self.passing = Some(t);
        t
    }

    /// `resetAppliedTime`.
    pub fn reset(&mut self) {
        self.passing = None;
        self.last = None;
    }
}

impl ModImpl for TimeChanger {
    /// `onDisabled`: the next time it is on, the selected time applies
    /// again.
    fn enabled(&mut self, _m: &mut Module, on: bool) {
        if !on {
            self.reset();
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A client tick of the mod: the time of day the client shows and how far
/// the horizon moves, while it is on (`None` and 0 while off).
pub fn tick(cb: &mut Cb, daylight_cycle: bool) -> (Option<i64>, f64) {
    use chrono::Timelike;
    let Some(m) = cb.module_mut(super::TIME_CHANGER) else {
        return (None, 0.0);
    };
    if !m.enabled {
        if let Some(k) = m.imp_mut::<TimeChanger>() {
            k.reset();
        }
        return (None, 0.0);
    }
    let choice = Choice::of(&m.settings);
    let horizon = f64::from(m.settings.int(HORIZON_Y_LEVEL));
    let now = chrono::Local::now();
    let real = real_time(now.hour(), now.minute());
    let time = match m.imp_mut::<TimeChanger>() {
        Some(k) => k.tick(choice, real, daylight_cycle),
        None => choice.selected,
    };
    (Some(time), horizon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::setting::Value;

    fn choice(sky: &str, real: bool, passage: bool) -> Choice {
        let mut s = module().settings;
        s.get_mut(OVERWORLD_SKY).value = sky.into();
        s.get_mut(USE_REAL_CURRENT_TIME).value = real.into();
        s.get_mut(TIME_PASSAGE).value = passage.into();
        Choice::of(&s)
    }

    #[test]
    fn defaults_are_the_600_clients() {
        let m = module();
        assert!(!m.default_state);
        let s = &m.settings;
        assert_eq!(s.str(OVERWORLD_SKY), DAY);
        assert_eq!(s.get(OVERWORLD_SKY).accepted, [DAY, SUNSET, NIGHT]);
        assert_eq!(s.get(HORIZON_Y_LEVEL).value, Value::Int(0));
        assert_eq!(
            (
                s.get(HORIZON_Y_LEVEL).min_f(),
                s.get(HORIZON_Y_LEVEL).max_f()
            ),
            (Some(-64.0), Some(256.0))
        );
        assert!(!s.bool(USE_REAL_CURRENT_TIME) && !s.bool(TIME_PASSAGE));
    }

    #[test]
    fn the_sky_picks_the_time() {
        let mut k = TimeChanger::default();
        assert_eq!(k.tick(choice(DAY, false, false), 0, true), 6000);
        assert_eq!(k.tick(choice(SUNSET, false, false), 0, true), 12000);
        assert_eq!(k.tick(choice(NIGHT, false, false), 0, true), 18000);
        // Without Time Passage it stays put.
        assert_eq!(k.tick(choice(NIGHT, false, false), 0, true), 18000);
    }

    #[test]
    fn time_passage_starts_at_the_sky_and_moves_on() {
        let mut k = TimeChanger::default();
        let c = choice(SUNSET, false, true);
        assert_eq!(k.tick(c, 0, true), 12000);
        assert_eq!(k.tick(c, 0, true), 12001);
        assert_eq!(k.tick(c, 0, true), 12002);
        // doDaylightCycle off: the clock stands.
        assert_eq!(k.tick(c, 0, false), 12002);
        // A setting changed: applied again from the new sky.
        assert_eq!(k.tick(choice(DAY, false, true), 0, true), 6000);
        assert_eq!(k.tick(choice(DAY, false, true), 0, true), 6001);
        // Turned off and on: from the sky again.
        k.reset();
        assert_eq!(k.tick(choice(DAY, false, true), 0, true), 6000);
    }

    #[test]
    fn the_real_clock_maps_to_the_day() {
        assert_eq!(real_time(6, 0), 0);
        assert_eq!(real_time(12, 0), 6000);
        assert_eq!(real_time(18, 0), 12000);
        assert_eq!(real_time(0, 0), 18000);
        assert_eq!(real_time(23, 59), 17_983);
        // The clock wins over the sky and Time Passage.
        let mut k = TimeChanger::default();
        assert_eq!(k.tick(choice(NIGHT, true, true), 7000, true), 7000);
        assert_eq!(k.tick(choice(NIGHT, true, true), 7016, true), 7016);
    }

    #[test]
    fn only_while_on() {
        let dir = std::env::temp_dir().join("cb-time-changer");
        let mut cb = Cb::new(&dir);
        cb.modules = vec![module()];
        assert_eq!(tick(&mut cb, true), (None, 0.0));
        cb.modules[0].enabled = true;
        cb.modules[0].settings.get_mut(OVERWORLD_SKY).value = NIGHT.into();
        cb.modules[0].settings.get_mut(HORIZON_Y_LEVEL).value = Value::Int(-20);
        assert_eq!(tick(&mut cb, true), (Some(NIGHT_TIME), -20.0));
        // Off: nothing shown, and Time Passage starts over next time.
        cb.modules[0].settings.get_mut(TIME_PASSAGE).value = true.into();
        assert_eq!(tick(&mut cb, true), (Some(NIGHT_TIME), -20.0));
        assert_eq!(tick(&mut cb, true), (Some(NIGHT_TIME + 1), -20.0));
        cb.modules[0].enabled = false;
        assert_eq!(tick(&mut cb, true), (None, 0.0));
        cb.modules[0].enabled = true;
        assert_eq!(tick(&mut cb, true), (Some(NIGHT_TIME), -20.0));
    }
}
