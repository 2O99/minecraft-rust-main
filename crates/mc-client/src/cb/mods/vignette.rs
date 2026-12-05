//! "Vignette" (from the 600 Client): the vignette drawn at a fixed
//! strength, even with Fast graphics or a bright spot.

use crate::cb::module::Module;
use crate::cb::setting::{Setting, Settings};

pub const INTENSITY: &str = "Intensity";

/// `new VignetteModule()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::VIGNETTE);
    m.set_default_state(false);
    m.push(
        Setting::new(INTENSITY, 0.8f32)
            .range(0.0f32, 1.0f32)
            .desc("How dark the edges of the screen get."),
    );
    m.set_preview_label("Vignette", 1.0);
    m.description =
        "Forces the vignette with a fixed strength, even with Fullbright or Fast graphics.";
    m.creators = vec!["600 Client"];
    m
}

/// `getIntensity`, clamped to 0..1.
pub fn intensity(s: &Settings) -> f32 {
    s.float(INTENSITY).clamp(0.0, 1.0)
}

/// The forced vignette's intensity while the mod is on.
pub fn forced(m: Option<&Module>) -> Option<f32> {
    m.filter(|m| m.enabled).map(|m| intensity(&m.settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_only_while_on() {
        let mut m = module();
        assert_eq!(forced(Some(&m)), None);
        m.enabled = true;
        assert_eq!(forced(Some(&m)), Some(0.8));
        m.settings.get_mut(INTENSITY).value = 2.0f32.into();
        assert_eq!(forced(Some(&m)), Some(1.0));
        assert_eq!(forced(None), None);
    }
}
