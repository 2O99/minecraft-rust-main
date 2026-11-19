//! `ModuleHitColor` ("Hit Color"): the damage tint over hurt and dying
//! entities (`RendererLivingEntity.doRender`), on by default. Its colour,
//! whether the armour is tinted too, whether the entity's light dims it, and
//! a fade over the hurt time. Off, the tint is vanilla's: red, 40%, dimmed
//! by the light.

use super::mods::HIT_COLOR;
use super::module::Module;
use super::setting::{CondCtx, Setting};

const TOGGLE: &str = "Enable Hit Color";
const AFFECT_ARMOR: &str = "Affect Armor";
const AFFECTED_BRIGHTNESS: &str = "Affected by brightness";
const FADE: &str = "Animation Type";
const COLOR: &str = "Hit Color";

/// `new ModuleHitColor()`.
pub fn module() -> Module {
    let on = |c: &CondCtx<'_>| c.own.bool(TOGGLE);
    let mut m = Module::new(HIT_COLOR);
    m.set_default_state(true);
    m.push(Setting::new(TOGGLE, true));
    m.push(Setting::label("General Options").cond(on));
    m.push(Setting::new(AFFECT_ARMOR, true).cond(on));
    m.push(Setting::new(AFFECTED_BRIGHTNESS, true).cond(on));
    m.push(Setting::choice(FADE, "None", &["None", "Linear In/Out", "Linear Out"]).cond(on));
    m.push(Setting::label("Color Options").cond(on));
    m.push(Setting::color(COLOR, 0x66FF_0000).cond(on));
    m.description = "Customize the damage tint overlay on entities.";
    m.set_preview_icon("minecraft/client/icons/mods/hittint.png", 32.0, 32.0);
    m
}

/// "Animation Type".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fade {
    None,
    /// Fades in over the first half of the hurt time, out over the second.
    InOut,
    /// Fades out from the hit.
    Out,
}

/// The damage tint to draw over a model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HurtTint {
    pub color: [f32; 4],
    /// The armour layers are tinted too.
    pub armor: bool,
}

/// The Hit Color mod as the entity renderer reads it. The default is the
/// mod's defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitColorMod {
    /// `isEnabled`
    pub enabled: bool,
    /// "Enable Hit Color": off, no tint at all while the mod is on.
    pub toggle: bool,
    pub affect_armor: bool,
    pub affected_brightness: bool,
    pub fade: Fade,
    /// ARGB.
    pub color: i32,
}

impl Default for HitColorMod {
    fn default() -> Self {
        HitColorMod {
            enabled: true,
            toggle: true,
            affect_armor: true,
            affected_brightness: true,
            fade: Fade::None,
            color: 0x66FF_0000,
        }
    }
}

impl HitColorMod {
    pub fn from_module(m: &Module) -> Self {
        let s = &m.settings;
        HitColorMod {
            enabled: m.enabled,
            toggle: s.bool(TOGGLE),
            affect_armor: s.bool(AFFECT_ARMOR),
            affected_brightness: s.bool(AFFECTED_BRIGHTNESS),
            fade: match s.str(FADE) {
                "Linear In/Out" => Fade::InOut,
                "Linear Out" => Fade::Out,
                _ => Fade::None,
            },
            color: s.color(COLOR),
        }
    }

    /// The tint over an entity with `hurt_time` and `death_time`, whose
    /// `getBrightness` is `brightness`; `None` when none is drawn.
    pub fn tint(&self, hurt_time: i32, death_time: i32, brightness: f32) -> Option<HurtTint> {
        if (self.enabled && !self.toggle) || (hurt_time <= 0 && death_time <= 0) {
            return None;
        }
        if !self.enabled {
            return Some(HurtTint {
                color: [brightness, 0.0, 0.0, 0.4],
                armor: true,
            });
        }
        let b = if self.affected_brightness {
            brightness
        } else {
            1.0
        };
        let c = self.color;
        let channel = |shift: u32| (c >> shift & 255) as f32 / 255.0;
        let mut alpha = channel(24);
        if self.fade != Fade::None {
            let mut percent = 1.0 - hurt_time as f32 / 10.0;
            percent = match self.fade {
                Fade::InOut if percent < 0.5 => percent / 0.5,
                Fade::InOut => (1.0 - percent) / 0.5,
                _ => 1.0 - percent,
            };
            alpha *= percent;
        }
        Some(HurtTint {
            color: [b * channel(16), b * channel(8), b * channel(0), alpha],
            armor: self.affect_armor,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_and_vanilla() {
        let m = module();
        let h = HitColorMod::from_module(&m);
        assert_eq!(h, HitColorMod::default());
        // No hurt, no tint.
        assert_eq!(h.tint(0, 0, 0.5), None);
        // The default colour: red at 0x66 / 255, dimmed by the light.
        let t = h.tint(10, 0, 0.5).unwrap();
        assert_eq!(t.color, [0.5, 0.0, 0.0, 0x66 as f32 / 255.0]);
        assert!(t.armor);
        // Off: vanilla's.
        let off = HitColorMod {
            enabled: false,
            toggle: false,
            ..h
        };
        assert_eq!(off.tint(3, 0, 0.7).unwrap().color, [0.7, 0.0, 0.0, 0.4]);
        assert_eq!(off.tint(0, 5, 0.7).unwrap().color, [0.7, 0.0, 0.0, 0.4]);
        // On with the toggle off: none.
        let none = HitColorMod { toggle: false, ..h };
        assert_eq!(none.tint(10, 0, 1.0), None);
    }

    #[test]
    fn colour_brightness_armor_and_fades() {
        let h = HitColorMod {
            color: 0x8000_FF00u32 as i32,
            affected_brightness: false,
            affect_armor: false,
            ..HitColorMod::default()
        };
        let t = h.tint(10, 0, 0.2).unwrap();
        assert_eq!(t.color[..3], [0.0, 1.0, 0.0]);
        assert!(!t.armor);
        let a = 128.0 / 255.0;
        let out = HitColorMod {
            fade: Fade::Out,
            ..h
        };
        // Just hit (hurtTime 10): full; half way: half.
        assert!((out.tint(10, 0, 1.0).unwrap().color[3] - a).abs() < 1e-6);
        assert!((out.tint(5, 0, 1.0).unwrap().color[3] - a * 0.5).abs() < 1e-6);
        let in_out = HitColorMod {
            fade: Fade::InOut,
            ..h
        };
        assert_eq!(in_out.tint(10, 0, 1.0).unwrap().color[3], 0.0);
        assert!((in_out.tint(5, 0, 1.0).unwrap().color[3] - a).abs() < 1e-6);
    }
}
