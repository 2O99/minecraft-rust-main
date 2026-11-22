//! `ModulePing`: the player's latency to the server, as the player list
//! has it.

use super::simple::{self, Java, Kind, View};
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const HIDE_IN_SINGLEPLAYER: &str = "Hide in Singleplayer";

/// The Ping mod's own state: none.
pub struct Ping;

impl Ping {
    /// The player's own `responseTime` in the player list, if it is there.
    pub fn latency(v: &View<'_>) -> Option<i16> {
        v.info
            .player_info
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&v.info.username))
            .map(|&(_, ms)| ms)
    }
}

impl Kind for Ping {
    fn extra_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(HIDE_IN_SINGLEPLAYER, true)
                .desc("Hides the mod in Singleplayer.")
                .level(Level::Medium),
        );
    }

    fn default_format(&self) -> &'static str {
        "%VALUE% %LABEL%"
    }

    /// The latency in milliseconds; nothing in single player while hidden
    /// there.
    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        if v.info.server.is_none() {
            return Ok((!s.bool(HIDE_IN_SINGLEPLAYER)).then(|| "0".to_string()));
        }
        Ok(Some(Ping::latency(v).unwrap_or(0).max(0).to_string()))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("ms".into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModulePing()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::PING, "[34 ms]", Ping);
    m.description = "Displays your server latency.";
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;

    #[test]
    fn the_players_own_latency_is_shown() {
        let info = HudInfo {
            username: "Carlos".into(),
            server: Some("mc.example.net".into()),
            player_info: vec![("bob".into(), 90), ("carlos".into(), 42)],
            ..Default::default()
        };
        let v = View {
            info: &info,
            player: None,
            now: 0,
            forward_code: 0,
            back_code: 0,
        };
        assert_eq!(Ping::latency(&v), Some(42));
        let m = module();
        assert_eq!(Ping.value(&m.settings, &v).unwrap().as_deref(), Some("42"));
        let sp = HudInfo::default();
        let v = View { info: &sp, ..v };
        assert_eq!(Ping.value(&m.settings, &v).unwrap(), None);
    }
}
