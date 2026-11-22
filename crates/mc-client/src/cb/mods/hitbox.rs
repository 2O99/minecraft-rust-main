//! `ModuleHitbox` ("Hitboxes"): the F3+B boxes, with colours, an
//! overlay, the eye height and the look vector.

use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting};

pub const SHOW_OWN: &str = "Show Own Hitbox";
pub const HITBOX_OUTLINE: &str = "Hitbox Outline";
pub const HITBOX_OVERLAY: &str = "Hitbox Overlay";
pub const OUTLINE_COLOR: &str = "Outline Color";
pub const OVERLAY_COLOR: &str = "Overlay Color";
pub const OWN_OUTLINE_COLOR: &str = "Own Hitbox Outline Color";
pub const OWN_OVERLAY_COLOR: &str = "Own Hitbox Overlay Color";
pub const EYE_HEIGHT: &str = "Eye Height";
pub const EYE_HEIGHT_COLOR: &str = "Eye Height Color";
pub const LOOK_VECTOR: &str = "Look Vector";
pub const LOOK_VECTOR_COLOR: &str = "Look Vector Color";
pub const LINE_THICKNESS: &str = "Line Thickness";
pub const ITEMS: &str = "Show Item Hitboxes";

/// What the hitbox pass draws while the mod is on (colours ARGB).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hitbox {
    pub show_own: bool,
    pub items: bool,
    pub outline: Option<u32>,
    pub overlay: Option<u32>,
    pub own_outline: Option<u32>,
    pub own_overlay: Option<u32>,
    pub eye_height: Option<u32>,
    pub look_vector: Option<u32>,
    pub thickness: f32,
}

impl Hitbox {
    pub fn of(m: Option<&Module>) -> Option<Hitbox> {
        let s = &m.filter(|m| m.enabled)?.settings;
        let (outline, overlay) = (s.bool(HITBOX_OUTLINE), s.bool(HITBOX_OVERLAY));
        let c = |name: &str| s.color(name) as u32;
        Some(Hitbox {
            show_own: s.bool(SHOW_OWN),
            items: s.bool(ITEMS),
            outline: outline.then(|| c(OUTLINE_COLOR)),
            overlay: overlay.then(|| c(OVERLAY_COLOR)),
            own_outline: outline.then(|| c(OWN_OUTLINE_COLOR)),
            own_overlay: overlay.then(|| c(OWN_OVERLAY_COLOR)),
            eye_height: s.bool(EYE_HEIGHT).then(|| c(EYE_HEIGHT_COLOR)),
            look_vector: s.bool(LOOK_VECTOR).then(|| c(LOOK_VECTOR_COLOR)),
            thickness: s.float(LINE_THICKNESS).clamp(1.0, 5.0),
        })
    }
}

/// `new ModuleHitbox()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::HITBOX);
    m.description = "Shows an outline around an entity's hitbox.";
    m.set_default_state(false);
    m.push(Setting::label("Hitbox Options").level(Level::Simple));
    m.push(
        Setting::new(SHOW_OWN, false)
            .desc("Show your own hitbox in third person.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(ITEMS, true)
            .desc("Show the hitboxes of dropped items.")
            .level(Level::Medium),
    );
    m.push(
        Setting::new(HITBOX_OUTLINE, true)
            .desc("Draw the outline of the hitbox.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(HITBOX_OVERLAY, false)
            .desc("Fill the hitbox with a colour.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(EYE_HEIGHT, true)
            .desc("Draw a line at the entity's eye height.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(LOOK_VECTOR, true)
            .desc("Draw a line where the entity is looking.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(LINE_THICKNESS, 2.0f32)
            .range(1.0f32, 5.0f32)
            .desc("The thickness of the lines.")
            .level(Level::Medium),
    );
    m.push(Setting::label("Color Options").level(Level::Medium));
    m.push(
        Setting::color(OUTLINE_COLOR, -1)
            .level(Level::Medium)
            .cond(|c| c.own.bool(HITBOX_OUTLINE)),
    );
    m.push(
        Setting::color(OVERLAY_COLOR, 0x33FF_FFFF)
            .level(Level::Medium)
            .cond(|c| c.own.bool(HITBOX_OVERLAY)),
    );
    m.push(
        Setting::color(OWN_OUTLINE_COLOR, -1)
            .level(Level::Medium)
            .cond(|c| c.own.bool(SHOW_OWN) && c.own.bool(HITBOX_OUTLINE)),
    );
    m.push(
        Setting::color(OWN_OVERLAY_COLOR, 0x33FF_FFFF)
            .level(Level::Medium)
            .cond(|c| c.own.bool(SHOW_OWN) && c.own.bool(HITBOX_OVERLAY)),
    );
    m.push(
        Setting::color(EYE_HEIGHT_COLOR, 0xFFFF_0000u32 as i32)
            .level(Level::Medium)
            .cond(|c| c.own.bool(EYE_HEIGHT)),
    );
    m.push(
        Setting::color(LOOK_VECTOR_COLOR, 0xFF00_00FFu32 as i32)
            .level(Level::Medium)
            .cond(|c| c.own.bool(LOOK_VECTOR)),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_while_on() {
        let mut m = module();
        assert_eq!(Hitbox::of(Some(&m)), None);
        m.enabled = true;
        let h = Hitbox::of(Some(&m)).unwrap();
        assert_eq!(h.outline, Some(0xFFFF_FFFF));
        assert_eq!(h.overlay, None);
        assert_eq!(h.eye_height, Some(0xFFFF_0000));
        assert_eq!(h.look_vector, Some(0xFF00_00FF));
        assert!(!h.show_own && h.items);
    }
}
