//! `ModuleBlockOverlay` ("Block Overlay"): the outline around the block
//! the crosshair is on, in any colour and thickness, and a fill over it.

use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting};

pub const OUTLINE: &str = "Outline";
pub const OUTLINE_COLOR: &str = "Outline Color";
pub const OUTLINE_THICKNESS: &str = "Outline Thickness";
pub const OVERLAY: &str = "Overlay";
pub const OVERLAY_COLOR: &str = "Overlay Color";

/// How `drawSelectionBox` draws while the mod is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockOverlay {
    /// ARGB, `None` without the outline.
    pub outline: Option<u32>,
    pub thickness: f32,
    /// ARGB, `None` without the fill.
    pub overlay: Option<u32>,
}

impl BlockOverlay {
    /// The mod's look while it is on.
    pub fn of(m: Option<&Module>) -> Option<BlockOverlay> {
        let s = &m.filter(|m| m.enabled)?.settings;
        Some(BlockOverlay {
            outline: s.bool(OUTLINE).then(|| s.color(OUTLINE_COLOR) as u32),
            thickness: s.float(OUTLINE_THICKNESS).clamp(1.0, 10.0),
            overlay: s.bool(OVERLAY).then(|| s.color(OVERLAY_COLOR) as u32),
        })
    }
}

/// `new ModuleBlockOverlay()`: off by default.
pub fn module() -> Module {
    let mut m = Module::new(super::BLOCK_OVERLAY);
    m.description = "Replace the Vanilla outline with a customizable outline and overlay.";
    m.set_default_state(false);
    m.push(Setting::label("General Options").level(Level::Simple));
    m.push(
        Setting::new(OUTLINE, true)
            .desc("Draw an outline around the block you are looking at.")
            .level(Level::Simple),
    );
    m.push(
        Setting::new(OUTLINE_THICKNESS, 2.0f32)
            .range(1.0f32, 10.0f32)
            .desc("The thickness of the outline.")
            .level(Level::Simple)
            .cond(|c| c.own.bool(OUTLINE)),
    );
    m.push(
        Setting::new(OVERLAY, false)
            .desc("Fill the block you are looking at with a colour.")
            .level(Level::Simple),
    );
    m.push(Setting::label("Color Options").level(Level::Simple));
    m.push(
        Setting::color(OUTLINE_COLOR, 0x6600_0000)
            .level(Level::Simple)
            .cond(|c| c.own.bool(OUTLINE)),
    );
    m.push(
        Setting::color(OVERLAY_COLOR, 0x33FF_FFFF)
            .level(Level::Simple)
            .cond(|c| c.own.bool(OVERLAY)),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_while_on() {
        let mut m = module();
        assert_eq!(BlockOverlay::of(Some(&m)), None);
        m.enabled = true;
        let b = BlockOverlay::of(Some(&m)).unwrap();
        assert_eq!(b.outline, Some(0x6600_0000));
        assert_eq!(b.overlay, None);
        assert_eq!(b.thickness, 2.0);
        m.settings.get_mut(OVERLAY).value = true.into();
        m.settings.get_mut(OUTLINE).value = false.into();
        let b = BlockOverlay::of(Some(&m)).unwrap();
        assert_eq!((b.outline, b.overlay), (None, Some(0x33FF_FFFF)));
    }
}
