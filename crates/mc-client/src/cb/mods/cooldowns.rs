//! `ModuleCooldowns` ("Cooldowns"): the ender pearl cooldown, timed from
//! the throw or read from the experience level (servers that show it
//! there).

use super::simple::{self, Java, Kind, View};
use crate::cb::TickCtx;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const PEARL_COOLDOWN: &str = "Pearl Cooldown";
pub const VIA_XP: &str = "Use Pearl Cooldown via XP";

/// The Cooldowns mod's state: when the last pearl went.
#[derive(Default)]
pub struct Cooldowns {
    /// `HudInfo.pearls_thrown` as the last tick saw it.
    seen: Option<u32>,
    /// When the pearl timer started.
    started_ms: Option<i64>,
}

/// What is left of a `seconds`-long cooldown started at `started`, in
/// milliseconds.
pub fn remaining_ms(started: Option<i64>, seconds: i32, now: i64) -> i64 {
    started.map_or(0, |t| (t + seconds as i64 * 1000 - now).max(0))
}

/// `12.3s`.
pub fn format_seconds(ms: i64) -> String {
    format!("{:.1}s", ms as f64 / 1000.0)
}

impl Kind for Cooldowns {
    fn extra_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(PEARL_COOLDOWN, 16)
                .range(1, 60)
                .desc("How many seconds the ender pearl cooldown lasts.")
                .level(Level::Simple)
                .cond(|c| !c.own.bool(VIA_XP)),
        );
        m.push(
            Setting::new(VIA_XP, false)
                .desc(
                    "Read the pearl cooldown from your experience level, as some servers show it.",
                )
                .level(Level::Simple),
        );
    }

    fn default_format(&self) -> &'static str {
        "%LABEL%: %VALUE%"
    }

    fn tick(&mut self, _s: &Settings, cx: &mut TickCtx<'_>) {
        let n = cx.info.pearls_thrown;
        if self.seen.is_some_and(|seen| seen != n) {
            self.started_ms = Some(cx.now_ms);
        }
        self.seen = Some(n);
    }

    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        if s.bool(VIA_XP) {
            let level = v.info.xp_level;
            return Ok((v.player.is_some() && level > 0).then(|| format!("{level}s")));
        }
        let left = remaining_ms(self.started_ms, s.int(PEARL_COOLDOWN), v.now);
        Ok((left > 0).then(|| format_seconds(left)))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("Pearl".into())
    }

    fn preview_string(&mut self, _s: &Settings, _v: &View<'_>) -> String {
        "9.0s".into()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleCooldowns()`.
pub fn module() -> Module {
    let mut m =
        simple::module_with_preview(super::COOLDOWNS, "[Pearl: 9.0s]", Cooldowns::default());
    m.description = "Displays your ender pearl cooldown.";
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timer_counts_down() {
        assert_eq!(remaining_ms(None, 16, 1000), 0);
        assert_eq!(remaining_ms(Some(1000), 16, 1000), 16_000);
        assert_eq!(remaining_ms(Some(1000), 16, 10_000), 7_000);
        assert_eq!(remaining_ms(Some(1000), 16, 30_000), 0);
        assert_eq!(format_seconds(7_050), "7.0s");
        assert_eq!(format_seconds(15_960), "16.0s");
    }
}
