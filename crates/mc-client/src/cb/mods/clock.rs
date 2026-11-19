//! `ModuleClock`: the time of day, as `SimpleDateFormat` writes it in the
//! local time zone.

use super::simple::{self, Java, Kind, View};
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use chrono::Timelike;
use std::any::Any;

pub const MILITARY: &str = "Military (24 hour) time";
pub const MERIDIEM: &str = "Show Meridiem (AM/PM) Marker";
pub const SECONDS: &str = "Show Seconds";

/// `new SimpleDateFormat(hour + ":mm" + seconds + meridiem).format(date)`:
/// `h` (1–12) or `HH` (00–23), the minutes, `:ss` with the seconds and
/// ` a` (`AM` / `PM`) with the marker outside military time.
pub fn format_time(
    hour: u32,
    minute: u32,
    second: u32,
    military: bool,
    meridiem: bool,
    seconds: bool,
) -> String {
    let mut s = if military {
        format!("{hour:02}")
    } else {
        match hour % 12 {
            0 => "12".to_string(),
            h => h.to_string(),
        }
    };
    s.push_str(&format!(":{minute:02}"));
    if seconds {
        s.push_str(&format!(":{second:02}"));
    }
    if meridiem && !military {
        s.push_str(if hour < 12 { " AM" } else { " PM" });
    }
    s
}

/// The Clock mod's own state: none.
pub struct Clock;

impl Kind for Clock {
    fn extra_format_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(MILITARY, false)
                .desc("Show the clock time in military time format.")
                .level(Level::Medium),
        );
        m.push(
            Setting::new(MERIDIEM, true)
                .desc("Show the AM/PM marker.")
                .level(Level::Medium)
                .cond(|c| !c.own.bool(MILITARY)),
        );
        m.push(
            Setting::new(SECONDS, false)
                .desc("Displays the seconds.")
                .level(Level::Medium),
        );
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    /// `getValueString`: `new Date()` in the local time zone.
    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        let t = chrono::DateTime::from_timestamp_millis(v.now)
            .unwrap_or_default()
            .with_timezone(&chrono::Local);
        Ok(Some(format_time(
            t.hour(),
            t.minute(),
            t.second(),
            s.bool(MILITARY),
            s.bool(MERIDIEM),
            s.bool(SECONDS),
        )))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("Time".into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleClock()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::CLOCK, "[11:11 AM]", Clock);
    m.description = "Displays the current time.";
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;
    use crate::cb::{Cb, Owner};

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(
            names(&m),
            base_names(&[], &[MILITARY, MERIDIEM, SECONDS], &[])
        );
        let s = &m.settings;
        assert_eq!(s.get(MILITARY).value, Value::Bool(false));
        assert_eq!(s.get(MERIDIEM).value, Value::Bool(true));
        assert_eq!(s.get(SECONDS).value, Value::Bool(false));
        for name in [MILITARY, MERIDIEM, SECONDS] {
            assert_eq!(s.get(name).level, Some(Level::Medium));
        }
        assert_eq!(s.str(simple::FORMAT_BACKGROUND), "%VALUE%");
        assert_eq!(s.str(simple::FORMAT_NO_BACKGROUND), "[%VALUE%]");
        assert!(s.bool(simple::SHOW_BACKGROUND));
        assert_eq!(m.description, "Displays the current time.");

        let dir = std::env::temp_dir().join("cb-clock-conditions");
        let mut cb = Cb::new(&dir);
        cb.modules = vec![module()];
        let shown = |cb: &Cb, name: &str| {
            let s = cb.modules[0].settings.get(name).clone();
            cb.condition_met(Owner::Module(0), &s)
        };
        assert!(shown(&cb, MERIDIEM));
        cb.modules[0].settings.get_mut(MILITARY).value = true.into();
        assert!(!shown(&cb, MERIDIEM));
        // The exclusion is never offered for the clock.
        assert!(!shown(&cb, simple::HIDE_VALUE));
    }

    #[test]
    fn simple_date_format_patterns() {
        // h:mm a
        assert_eq!(format_time(0, 5, 9, false, true, false), "12:05 AM");
        assert_eq!(format_time(11, 11, 0, false, true, false), "11:11 AM");
        assert_eq!(format_time(12, 0, 0, false, true, false), "12:00 PM");
        assert_eq!(format_time(23, 59, 59, false, true, true), "11:59:59 PM");
        // h:mm, no marker
        assert_eq!(format_time(13, 7, 0, false, false, false), "1:07");
        // HH:mm(:ss): the marker never shows in military time.
        assert_eq!(format_time(0, 5, 9, true, true, false), "00:05");
        assert_eq!(format_time(9, 5, 3, true, false, true), "09:05:03");
        assert_eq!(format_time(23, 0, 0, true, true, true), "23:00:00");
    }

    #[test]
    fn value_is_the_local_time() {
        let mut m = module();
        let info = HudInfo::default();
        let mut v = view(&info);
        v.now = 1_700_000_000_123;
        let t = chrono::DateTime::from_timestamp_millis(v.now)
            .unwrap()
            .with_timezone(&chrono::Local);
        let mut clock = Clock;
        assert_eq!(
            clock.value(&m.settings, &v),
            Ok(Some(format_time(
                t.hour(),
                t.minute(),
                t.second(),
                false,
                true,
                false
            )))
        );
        m.settings.get_mut(MILITARY).value = true.into();
        m.settings.get_mut(SECONDS).value = true.into();
        assert_eq!(
            clock.value(&m.settings, &v),
            Ok(Some(format!(
                "{:02}:{:02}:{:02}",
                t.hour(),
                t.minute(),
                t.second()
            )))
        );
        assert_eq!(clock.label(&m.settings, &v), Ok("Time".into()));
    }
}
