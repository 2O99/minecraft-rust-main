//! Coordinates: where the player stands and which way they look, without
//! the debug screen. Its settings follow 600 Client's `CoordinatesModule`
//! (X, Y, Z, direction, whole or decimal coordinates, side by side or one
//! under another), drawn as a simple HUD mod.

use super::simple::{self, Java, Kind, View};
use crate::cb::anchor::GuiAnchor;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;

pub const X_COORDINATE: &str = "X Coordinate";
pub const Y_COORDINATE: &str = "Y Coordinate";
pub const Z_COORDINATE: &str = "Z Coordinate";
pub const DIRECTION: &str = "Direction";
pub const DECIMAL: &str = "Decimal Coordinates";
pub const LIST_MODE: &str = "List Mode";
pub const HORIZONTAL: &str = "Horizontal";
pub const VERTICAL: &str = "Vertical";

/// The way a player at `yaw` looks, in eight steps: 0° looks south (+Z),
/// 90° west, 180° north, 270° east.
pub fn direction(yaw: f32) -> &'static str {
    const NAMES: [&str; 8] = ["S", "SW", "W", "NW", "N", "NE", "E", "SE"];
    let step = (f64::from(yaw) * 8.0 / 360.0 + 0.5).floor() as i64;
    NAMES[step.rem_euclid(8) as usize]
}

/// A coordinate as `CoordinatesModule.format` writes it: the block (floored)
/// or one decimal.
pub fn format(value: f64, decimal: bool) -> String {
    if decimal {
        format!("{value:.1}")
    } else {
        (value.floor() as i64).to_string()
    }
}

/// The line, from the position (feet) and the yaw.
pub fn line(s: &Settings, pos: [f64; 3], yaw: f32) -> String {
    let decimal = s.bool(DECIMAL);
    let mut parts = Vec::new();
    for (name, label, v) in [
        (X_COORDINATE, "X", pos[0]),
        (Y_COORDINATE, "Y", pos[1]),
        (Z_COORDINATE, "Z", pos[2]),
    ] {
        if s.bool(name) {
            parts.push(format!("{label}: {}", format(v, decimal)));
        }
    }
    if s.bool(DIRECTION) {
        parts.push(direction(yaw).to_string());
    }
    // One under another, or side by side.
    let separator = if s.str(LIST_MODE) == VERTICAL { "\n" } else { "  " };
    parts.join(separator)
}

/// The Coordinates mod's own state: none.
pub struct Coordinates;

impl Kind for Coordinates {
    fn extra_format_settings(&self, m: &mut Module) {
        for (name, desc) in [
            (X_COORDINATE, "Displays the X coordinate."),
            (Y_COORDINATE, "Displays the Y coordinate."),
            (Z_COORDINATE, "Displays the Z coordinate."),
            (DIRECTION, "Displays the direction you are facing."),
        ] {
            m.push(Setting::new(name, true).desc(desc).level(Level::Simple));
        }
        m.push(
            Setting::new(DECIMAL, false)
                .desc("Shows one decimal place instead of whole block coordinates.")
                .level(Level::Medium),
        );
        m.push(
            Setting::choice(LIST_MODE, HORIZONTAL, &[HORIZONTAL, VERTICAL])
                .desc("Controls how coordinate values are arranged.")
                .level(Level::Simple),
        );
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    fn brackets(&self) -> bool {
        false
    }

    /// Nothing without a player (the title screen); nothing either with
    /// every part turned off.
    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        if v.player.is_none() {
            return Ok(None);
        }
        let text = line(s, v.info.pos, v.info.yaw);
        Ok((!text.is_empty()).then_some(text))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("XYZ".into())
    }

    fn preview_string(&mut self, s: &Settings, _v: &View<'_>) -> String {
        line(s, [0.0, 64.0, 0.0], 0.0)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// The Coordinates mod: on, at the top left.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::COORDINATES, "X: 0  Y: 64  Z: 0  S", Coordinates);
    m.description = "Displays your coordinates on the HUD.";
    m.set_default_anchor(GuiAnchor::LeftTop);
    m.set_default_translations(2.0, 2.0);
    m.set_default_state(true);
    // The line is as wide as its text.
    m.settings.get_mut(simple::STATIC_BACKGROUND_WIDTH).value = false.into();
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_follow_the_yaw() {
        assert_eq!(direction(0.0), "S");
        assert_eq!(direction(90.0), "W");
        assert_eq!(direction(180.0), "N");
        assert_eq!(direction(270.0), "E");
        assert_eq!(direction(-90.0), "E");
        assert_eq!(direction(45.0), "SW");
        assert_eq!(direction(359.0), "S");
        assert_eq!(direction(720.0 + 135.0), "NW");
    }

    #[test]
    fn coordinates_are_blocks_or_one_decimal() {
        assert_eq!(format(-229.48, false), "-230");
        assert_eq!(format(64.0, false), "64");
        assert_eq!(format(-229.48, true), "-229.5");
        assert_eq!(format(12.04, true), "12.0");
    }

    #[test]
    fn the_line_has_the_parts_turned_on() {
        let mut m = module();
        assert!(m.default_state);
        let s = &mut m.settings;
        assert_eq!(line(s, [-229.48, 64.0, -77.07], 180.0), "X: -230  Y: 64  Z: -78  N");
        s.get_mut(Y_COORDINATE).value = false.into();
        s.get_mut(DIRECTION).value = false.into();
        s.get_mut(DECIMAL).value = true.into();
        assert_eq!(line(s, [-229.48, 64.0, -77.07], 180.0), "X: -229.5  Z: -77.1");
        s.get_mut(LIST_MODE).value = VERTICAL.into();
        assert_eq!(line(s, [-229.48, 64.0, -77.07], 180.0), "X: -229.5\nZ: -77.1");
    }
}
