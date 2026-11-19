//! `ModuleMotionBlur` ("Motion Blur"), off by default: a post shader over
//! the world that mixes each frame with the last ones. "Amount" sets how
//! much stays; "Old Blur" goes back to the earlier `phosphor` shader, which
//! keeps the brighter of the new frame and the old one dimmed (tinted by
//! "Color").
//!
//! In Java the module loads the shader group on a tick with no screen
//! open, and a screen stops it when "GUI Blur" is on, as the mod menu always
//! does; [`active`] says the same of a frame.

use super::mods::MOTION_BLUR;
use super::module::Module;
use super::setting::{CondCtx, Level, Setting};

const OLD_BLUR: &str = "Old Blur";
const AMOUNT: &str = "Amount";
const COLOR: &str = "Color";

/// `new ModuleMotionBlur()`.
pub fn module() -> Module {
    let old = |c: &CondCtx<'_>| c.own.bool(OLD_BLUR);
    let mut m = Module::new(MOTION_BLUR);
    m.set_default_state(false);
    m.push(
        Setting::new(OLD_BLUR, false)
            .desc("Revert to the previously used motion blur shader.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(AMOUNT, 10)
            .desc("Change the amount of blur intensity.")
            .range(0, 100)
            .unit("%")
            .level(Level::Simple),
    );
    m.push(
        Setting::color(COLOR, -1)
            .desc("Change the color of the motion blur.")
            .level(Level::Simple)
            .cond(old),
    );
    m.set_preview_icon("minecraft/client/icons/mods/swordblur.png", 40.0, 40.0);
    m.description = "Adds a shader to blur your surroundings while moving.";
    m.creators = vec!["Fyu (Original)", "Moonsworth LLC (Newer shader)"];
    m
}

/// The blur a frame is drawn with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlur {
    /// "Old Blur": `shaders/post/motionblur.json`, else
    /// `lunar_motionblur.json`.
    pub old: bool,
    /// The `Phosphor` uniform `drawShader` sets.
    pub phosphor: [f32; 3],
}

impl MotionBlur {
    /// The mod's blur, `None` while it is off.
    pub fn from_module(m: &Module) -> Option<Self> {
        if !m.enabled {
            return None;
        }
        let s = &m.settings;
        let old = s.bool(OLD_BLUR);
        let amount = s.int(AMOUNT);
        let (factor, color) = if old {
            (0.7 + amount as f32 / 1000.0 * 3.0 - 0.01, s.color(COLOR))
        } else {
            (1.0 - amount as f32 / 100.0 * 0.9, -1)
        };
        let channel = |shift: i32| (color >> shift & 0xFF) as f32 / 255.0;
        Some(MotionBlur {
            old,
            phosphor: [
                factor * channel(16),
                factor * channel(8),
                factor * channel(0),
            ],
        })
    }

    /// `ShaderGroup.getShaderGroupName`, which the debug screen shows.
    pub fn name(&self) -> &'static str {
        if self.old {
            "minecraft:shaders/post/motionblur.json"
        } else {
            "minecraft:shaders/post/lunar_motionblur.json"
        }
    }
}

/// Whether the shader runs this frame: the mod on, in a world, and no
/// screen that stops it (the mod menu's editors always, any screen while
/// "GUI Blur" is on).
pub fn active(
    blur: Option<MotionBlur>,
    in_world: bool,
    screen_open: bool,
    editor_open: bool,
    gui_blur: bool,
) -> Option<MotionBlur> {
    blur.filter(|_| in_world && !editor_open && !(screen_open && gui_blur))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_amount_sets_how_much_of_the_new_frame_shows() {
        let mut m = module();
        assert!(MotionBlur::from_module(&m).is_none());
        m.enabled = true;
        let b = MotionBlur::from_module(&m).unwrap();
        assert!(!b.old);
        assert!((b.phosphor[0] - 0.91).abs() < 1e-6);
        assert_eq!(b.phosphor[0], b.phosphor[1]);
        assert_eq!(b.name(), "minecraft:shaders/post/lunar_motionblur.json");
    }

    #[test]
    fn a_screen_stops_it_only_with_gui_blur() {
        let mut m = module();
        m.enabled = true;
        let b = MotionBlur::from_module(&m);
        assert!(active(b, true, false, false, true).is_some());
        assert!(active(b, true, true, false, false).is_some());
        assert!(active(b, true, true, false, true).is_none());
        assert!(active(b, true, true, true, false).is_none());
        assert!(active(b, false, false, false, false).is_none());
    }
}
