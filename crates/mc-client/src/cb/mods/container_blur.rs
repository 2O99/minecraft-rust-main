//! `ModuleContainerBlur` ("Container Blur"): the world blurred behind
//! chests, the inventory and the other container screens.

use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting};

pub const RADIUS: &str = "Blur Radius";

/// The blur radius in pixels of a `height`-pixel frame with a container
/// open, 0 otherwise.
pub fn radius(m: Option<&Module>, container_open: bool, height: u32) -> f32 {
    match m.filter(|m| m.enabled) {
        Some(m) if container_open => {
            m.settings.int(RADIUS).clamp(1, 20) as f32 * height.max(1) as f32 / 480.0
        }
        _ => 0.0,
    }
}

/// `new ModuleContainerBlur()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::CONTAINER_BLUR);
    m.description = "Adds a blur to containers.";
    m.set_default_state(false);
    m.set_preview_label("Container Blur", 1.0);
    m.push(
        Setting::new(RADIUS, 6)
            .range(1, 20)
            .desc("How strong the blur is.")
            .level(Level::Simple),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_behind_containers() {
        let mut m = module();
        assert_eq!(radius(Some(&m), true, 480), 0.0);
        m.enabled = true;
        assert_eq!(radius(Some(&m), false, 480), 0.0);
        assert_eq!(radius(Some(&m), true, 480), 6.0);
        assert_eq!(radius(Some(&m), true, 960), 12.0);
    }
}
