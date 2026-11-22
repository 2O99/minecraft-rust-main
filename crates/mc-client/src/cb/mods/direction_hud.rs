//! `ModuleDirectionHUD`: the cardinal direction the player faces.

use super::simple::{self, Java, Kind, View};
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const SHOW_DEGREES: &str = "Show Degrees";

/// The Direction HUD mod's own state: none.
pub struct DirectionHud;

/// The eight-point direction of a yaw (0 faces south, 90 west).
pub fn cardinal(yaw: f32) -> &'static str {
    const NAMES: [&str; 8] = ["S", "SW", "W", "NW", "N", "NE", "E", "SE"];
    let i = ((yaw.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8;
    NAMES[i]
}

impl Kind for DirectionHud {
    fn extra_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(SHOW_DEGREES, false)
                .desc("Show the yaw in degrees next to the direction.")
                .level(Level::Medium),
        );
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        let yaw = v.info.yaw;
        let dir = cardinal(yaw);
        Ok(Some(if s.bool(SHOW_DEGREES) {
            format!("{dir} ({:.0}°)", yaw.rem_euclid(360.0))
        } else {
            dir.to_string()
        }))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("Facing".into())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleDirectionHUD()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::DIRECTION_HUD, "[NW]", DirectionHud);
    m.description = "Displays your cardinal direction.";
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaws_become_compass_points() {
        assert_eq!(cardinal(0.0), "S");
        assert_eq!(cardinal(90.0), "W");
        assert_eq!(cardinal(180.0), "N");
        assert_eq!(cardinal(-90.0), "E");
        assert_eq!(cardinal(135.0), "NW");
        assert_eq!(cardinal(359.0), "S");
    }
}
