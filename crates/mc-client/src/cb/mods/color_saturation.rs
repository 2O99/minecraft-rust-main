//! `ModuleColorSaturation` ("Color Saturation"): the world's hue,
//! saturation, brightness and contrast, changed by a post shader.

use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting};

pub const HUE: &str = "Hue";
pub const SATURATION: &str = "Saturation";
pub const BRIGHTNESS: &str = "Brightness";
pub const CONTRAST: &str = "Contrast";

/// Hue (degrees), saturation, brightness and contrast while the mod is
/// on; `None` otherwise.
pub fn color(m: Option<&Module>) -> Option<[f32; 4]> {
    let s = &m.filter(|m| m.enabled)?.settings;
    Some([
        s.float(HUE).clamp(-180.0, 180.0),
        s.float(SATURATION).clamp(0.0, 2.0),
        s.float(BRIGHTNESS).clamp(0.0, 2.0),
        s.float(CONTRAST).clamp(0.0, 2.0),
    ])
}

/// `new ModuleColorSaturation()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::COLOR_SATURATION);
    m.description =
        "Allows you to adjust the hue, saturation, brightness, and contrast of your screen.";
    m.set_default_state(false);
    m.set_preview_label("Color Saturation", 1.0);
    m.push(
        Setting::new(HUE, 0.0f32)
            .range(-180.0f32, 180.0f32)
            .desc("Turn the colours around the colour wheel.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(SATURATION, 1.0f32)
            .range(0.0f32, 2.0f32)
            .unit("x")
            .desc("How vivid the colours are (0 is black and white).")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(BRIGHTNESS, 1.0f32)
            .range(0.0f32, 2.0f32)
            .unit("x")
            .desc("How bright the screen is.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(CONTRAST, 1.0f32)
            .range(0.0f32, 2.0f32)
            .unit("x")
            .desc("How far apart the dark and light colours are.")
            .level(Level::Simple),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_by_default() {
        let mut m = module();
        assert_eq!(color(Some(&m)), None);
        m.enabled = true;
        assert_eq!(color(Some(&m)), Some([0.0, 1.0, 1.0, 1.0]));
        m.settings.get_mut(SATURATION).value = 5.0f32.into();
        assert_eq!(color(Some(&m)).unwrap()[1], 2.0);
    }
}
