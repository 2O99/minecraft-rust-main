//! `ModuleSaturation`: the player's food saturation level.

use super::simple::{self, Java, Kind, Pattern, Size, Threw, View};
use crate::cb::anchor::GuiAnchor;
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use crate::player::GameType;
use std::any::Any;

pub const HIDE_IN_CREATIVE: &str = "Hide in Creative Mode";
pub const AMOUNT_COLORS: &str = "Color Based on Amount";
pub const TRAILING_ZEROS: &str = "Show trailing zeros";
pub const DECIMALS: &str = "Decimals";
pub const HIGHEST_COLOR: &str = "Highest Amount Color";
pub const HIGH_COLOR: &str = "High Amount Color";
pub const MEDIUM_COLOR: &str = "Medium Amount Color";
pub const LOW_COLOR: &str = "Low Amount Color";
pub const EMPTY_COLOR: &str = "Empty Amount Color";

/// `level()`: the saturation with "Decimals" places, rounded half up
/// (`String.format`), or without trailing zeros (`DecimalFormat`).
pub fn level(s: &Settings, saturation: f32) -> String {
    let dec = s.int(DECIMALS).max(0) as usize;
    let saturation = saturation as f64;
    if !s.bool(TRAILING_ZEROS) && dec != 0 {
        simple::decimal_format(saturation, Pattern::hashes(dec))
    } else {
        simple::format_fixed(saturation, dec)
    }
}

/// The Saturation mod's own state: none.
pub struct Saturation;

impl Kind for Saturation {
    fn extra_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(HIDE_IN_CREATIVE, true)
                .desc("Hide the mod in Creative mode.")
                .level(Level::Medium),
        );
        m.push(
            Setting::new(AMOUNT_COLORS, false)
                .desc("Make the text color be based off the amount of saturation levels you have.")
                .level(Level::Medium),
        );
    }

    fn extra_format_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(TRAILING_ZEROS, false)
                .desc("Show all trailing zeros.")
                .level(Level::Medium)
                .cond(|c| c.own.int(DECIMALS) != 0),
        );
        m.push(
            Setting::new(DECIMALS, 0)
                .desc("Change how many decimals the mod should display.")
                .range(0, 17)
                .level(Level::Medium),
        );
    }

    fn extra_color_settings(&self, m: &mut Module) {
        for (name, color, desc) in [
            (
                HIGHEST_COLOR,
                -2097185,
                "The text color that will show when the saturation level is over 15.",
            ),
            (
                HIGH_COLOR,
                -4522079,
                "The text color that will show when the saturation level is between 11-15.",
            ),
            (
                MEDIUM_COLOR,
                -103,
                "The text color that will show when the saturation level is between 6-10.",
            ),
            (
                LOW_COLOR,
                -48574,
                "The text color that will show when the saturation level is between 1-5.",
            ),
            (
                EMPTY_COLOR,
                -5627615,
                "The text color that will show when the saturation level is empty.",
            ),
        ] {
            m.push(
                Setting::color(name, color)
                    .desc(desc)
                    .level(Level::Advanced)
                    .cond(|c| c.own.bool(AMOUNT_COLORS)),
            );
        }
    }

    fn size(&self) -> Size {
        Size::new(10.0, 18.0, 24.0, 18.0, 30.0, 80.0)
    }

    fn default_format(&self) -> &'static str {
        "%VALUE%"
    }

    fn brackets(&self) -> bool {
        false
    }

    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        let p = v.player.ok_or(Threw)?;
        // mc.playerController.isNotCreative()
        let shown = p.game_type != GameType::Creative || !s.bool(HIDE_IN_CREATIVE);
        if simple::excluded(s, p.food.saturation as f64 as i32) {
            return Ok(None);
        }
        Ok(shown.then(|| level(s, p.food.saturation)))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("Saturation".into())
    }

    fn preview_string(&mut self, s: &Settings, v: &View<'_>) -> String {
        v.player
            .map_or_else(String::new, |p| level(s, p.food.saturation))
    }

    /// `getColor`: by the amount when "Color Based on Amount" is on.
    fn color(&mut self, s: &Settings, v: &View<'_>) -> i32 {
        let saturation = v.player.map_or(0.0, |p| p.food.saturation as f64);
        if !s.bool(AMOUNT_COLORS) {
            return s.color(simple::TEXT_COLOR);
        }
        s.color(if saturation <= 0.0 {
            EMPTY_COLOR
        } else if saturation <= 5.0 {
            LOW_COLOR
        } else if saturation <= 10.0 {
            MEDIUM_COLOR
        } else if saturation <= 15.0 {
            HIGH_COLOR
        } else {
            HIGHEST_COLOR
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleSaturation()`.
pub fn module() -> Module {
    let mut m = simple::module_named(super::SATURATION, Saturation);
    m.description = "Displays your current food saturation level.";
    m.creators = vec!["Eum3"];
    m.set_default_anchor(GuiAnchor::MiddleBottomRight);
    m.set_default_translations(-15.0, -35.0);
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;
    use crate::cb::{Cb, Owner};
    use crate::player::PlayerState;

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(
            names(&m),
            base_names(
                &[HIDE_IN_CREATIVE, AMOUNT_COLORS],
                &[TRAILING_ZEROS, DECIMALS],
                &[
                    HIGHEST_COLOR,
                    HIGH_COLOR,
                    MEDIUM_COLOR,
                    LOW_COLOR,
                    EMPTY_COLOR
                ]
            )
        );
        let s = &m.settings;
        assert_eq!(s.get(HIDE_IN_CREATIVE).value, Value::Bool(true));
        assert_eq!(s.get(AMOUNT_COLORS).value, Value::Bool(false));
        assert_eq!(s.get(TRAILING_ZEROS).value, Value::Bool(false));
        assert_eq!(s.get(DECIMALS).value, Value::Int(0));
        assert_eq!(
            (s.get(DECIMALS).min.clone(), s.get(DECIMALS).max.clone()),
            (Some(Value::Int(0)), Some(Value::Int(17)))
        );
        let colors: Vec<i32> = [
            HIGHEST_COLOR,
            HIGH_COLOR,
            MEDIUM_COLOR,
            LOW_COLOR,
            EMPTY_COLOR,
        ]
        .iter()
        .map(|n| s.color(n))
        .collect();
        assert_eq!(colors, [-2097185, -4522079, -103, -48574, -5627615]);
        assert_eq!(s.get(EMPTY_COLOR).level, Some(Level::Advanced));
        assert_eq!(s.get(simple::BACKGROUND_HEIGHT).value, Value::Float(18.0));
        assert_eq!(s.get(simple::BACKGROUND_WIDTH).value, Value::Float(30.0));
        assert_eq!(
            (
                s.get(simple::BACKGROUND_WIDTH).min_f(),
                s.get(simple::BACKGROUND_WIDTH).max_f()
            ),
            (Some(18.0), Some(80.0))
        );
        assert_eq!(s.str(simple::FORMAT_BACKGROUND), "%VALUE%");
        assert_eq!(s.str(simple::FORMAT_NO_BACKGROUND), "%VALUE%");
        assert!(!s.bool(simple::SHOW_BACKGROUND));
        assert!(s.bool(simple::ALWAYS_CENTER));
        assert_eq!(m.anchor, Some(GuiAnchor::MiddleBottomRight));
        assert_eq!((m.x_translation, m.y_translation), (-15.0, -35.0));
        assert_eq!(m.creators, ["Eum3"]);

        let dir = std::env::temp_dir().join("cb-saturation-conditions");
        let mut cb = Cb::new(&dir);
        cb.modules = vec![module()];
        let shown = |cb: &Cb, name: &str| {
            let s = cb.modules[0].settings.get(name).clone();
            cb.condition_met(Owner::Module(0), &s)
        };
        assert!(!shown(&cb, TRAILING_ZEROS));
        assert!(!shown(&cb, LOW_COLOR));
        assert!(shown(&cb, simple::TEXT_COLOR));
        cb.modules[0].settings.get_mut(DECIMALS).value = 2.into();
        cb.modules[0].settings.get_mut(AMOUNT_COLORS).value = true.into();
        assert!(shown(&cb, TRAILING_ZEROS));
        assert!(shown(&cb, LOW_COLOR));
        assert!(!shown(&cb, simple::TEXT_COLOR));
    }

    #[test]
    fn level_formats() {
        let mut m = module();
        let set = |m: &mut Module, dec: i32, zeros: bool| {
            m.settings.get_mut(DECIMALS).value = dec.into();
            m.settings.get_mut(TRAILING_ZEROS).value = zeros.into();
        };
        assert_eq!(level(&m.settings, 2.5), "3", "%.0f rounds half up");
        assert_eq!(level(&m.settings, 4.4), "4");
        set(&mut m, 1, false);
        assert_eq!(level(&m.settings, 5.0), "5");
        assert_eq!(level(&m.settings, 2.4), "2.4");
        assert_eq!(level(&m.settings, 0.5), "0.5");
        set(&mut m, 3, true);
        assert_eq!(level(&m.settings, 5.0), "5.000");
        assert_eq!(level(&m.settings, 2.4), "2.400");
        set(&mut m, 17, false);
        assert_eq!(level(&m.settings, 2.4), "2.4000000953674316");
        set(&mut m, 17, true);
        assert_eq!(level(&m.settings, 2.4), "2.40000009536743160");
    }

    #[test]
    fn value_creative_and_colors() {
        let mut m = module();
        let mut p = PlayerState::new(GameType::Survival);
        p.food.saturation = 7.6;
        let info = HudInfo::default();
        let mut k = Saturation;
        assert_eq!(k.value(&m.settings, &view(&info)), Err(Threw));
        let v = View {
            player: Some(&p),
            ..view(&info)
        };
        assert_eq!(k.value(&m.settings, &v), Ok(Some("8".into())));
        assert_eq!(k.color(&m.settings, &v), -1);
        m.settings.get_mut(AMOUNT_COLORS).value = true.into();
        assert_eq!(k.color(&m.settings, &v), -103);
        m.settings.get_mut(simple::HIDE_VALUE).value = "At".into();
        m.settings.get_mut(simple::HIDDEN_VALUE).value = 7.into();
        assert_eq!(k.value(&m.settings, &v), Ok(None), "(int) 7.6 is 7");

        let mut creative = PlayerState::new(GameType::Creative);
        creative.food.saturation = 0.0;
        let v = View {
            player: Some(&creative),
            ..view(&info)
        };
        m.settings.get_mut(simple::HIDE_VALUE).value = "OFF".into();
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        assert_eq!(k.preview_string(&m.settings, &v), "0");
        assert_eq!(k.color(&m.settings, &v), -5627615);
        m.settings.get_mut(HIDE_IN_CREATIVE).value = false.into();
        assert_eq!(k.value(&m.settings, &v), Ok(Some("0".into())));

        for (sat, color) in [
            (5.0, -48574),
            (10.0, -103),
            (15.0, -4522079),
            (15.5, -2097185),
        ] {
            creative.food.saturation = sat;
            let v = View {
                player: Some(&creative),
                ..view(&info)
            };
            assert_eq!(k.color(&m.settings, &v), color, "{sat}");
        }
    }
}
