//! `ModuleEnvironmentChanger` ("Environment Changer"): the weather drawn
//! as you like it, whatever the world's is.

use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting};

pub const WEATHER: &str = "Custom Weather";
pub const SNOW: &str = "Snow";
pub const WEATHERS: [&str; 4] = ["Current Weather", "Clear", "Rain", "Thunder"];

/// What the mod does to the weather: the forced (rain, thunder) strengths
/// and whether everything falls as snow.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Environment {
    pub forced: Option<(f32, f32)>,
    pub snow: bool,
}

impl Environment {
    /// The mod's weather while it is on, the world's otherwise.
    pub fn of(m: Option<&Module>) -> Environment {
        let Some(m) = m.filter(|m| m.enabled) else {
            return Environment::default();
        };
        let s = &m.settings;
        let forced = match s.str(WEATHER) {
            "Clear" => Some((0.0, 0.0)),
            "Rain" => Some((1.0, 0.0)),
            "Thunder" => Some((1.0, 1.0)),
            _ => None,
        };
        Environment {
            forced,
            snow: s.bool(SNOW),
        }
    }
}

/// `new ModuleEnvironmentChanger()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::ENVIRONMENT_CHANGER);
    m.description = "Allows you to change the environment around you to your liking.";
    m.set_default_state(false);
    m.set_preview_icon("minecraft/client/icons/mods/env-changer.png", 32.0, 32.0);
    m.push(Setting::label("Weather Settings").level(Level::Simple));
    m.push(
        Setting::choice(WEATHER, "Current Weather", &WEATHERS)
            .desc("The weather you see: the world's, or always clear, rain or thunder.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(SNOW, false)
            .desc("Rain falls as snow everywhere.")
            .level(Level::Simple),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_world_weather_while_off() {
        let mut m = module();
        m.settings.get_mut(WEATHER).value = "Rain".into();
        assert_eq!(Environment::of(Some(&m)), Environment::default());
        m.enabled = true;
        assert_eq!(Environment::of(Some(&m)).forced, Some((1.0, 0.0)));
        m.settings.get_mut(WEATHER).value = "Current Weather".into();
        m.settings.get_mut(SNOW).value = true.into();
        assert_eq!(
            Environment::of(Some(&m)),
            Environment {
                forced: None,
                snow: true
            }
        );
    }
}
