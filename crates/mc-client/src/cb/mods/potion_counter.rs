//! `ModulePotionCounter`: the healing potions (or bowls of soup) in the
//! player's main inventory.

use super::simple::{self, Java, Kind, Threw, View};
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use crate::player::PlayerState;
use std::any::Any;

pub const HIDE_WHEN_EMPTY: &str = "Hide When Empty";
pub const COUNTER: &str = "Counter";

/// `getItemFromPlayersInventory`: with "Pots", the splash potions of
/// healing (damage 16421, or 16453 for level II) in `mainInventory`; else
/// the stacks of mushroom stew (`ItemSoup`). Stacks count once whatever
/// their size.
pub fn count(p: &PlayerState, counter: &str) -> i32 {
    let main = p.inventory.main.iter().flatten();
    if counter == "Pots" {
        main.filter(|s| s.item.class == "ItemPotion" && (s.damage == 16421 || s.damage == 16453))
            .count() as i32
    } else {
        main.filter(|s| s.item.class == "ItemSoup").count() as i32
    }
}

/// The Potion Counter's own state: none.
pub struct PotionCounter;

impl PotionCounter {
    /// `mc.thePlayer` (a `NullPointerException` without one).
    fn count(s: &Settings, v: &View<'_>) -> Java<i32> {
        Ok(count(v.player.ok_or(Threw)?, s.str(COUNTER)))
    }
}

impl Kind for PotionCounter {
    fn extra_settings(&self, m: &mut Module) {
        m.push(
            Setting::new(HIDE_WHEN_EMPTY, false)
                .desc("Hide the mod when there are none of the selected counter item in your inventory.")
                .level(Level::Medium),
        );
        m.push(
            Setting::choice(COUNTER, "Pots", &["Pots", "Soup"])
                .desc("Count Healing potions or Soup.")
                .level(Level::Simple),
        );
    }

    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        if simple::excluded(s, PotionCounter::count(s, v)?) {
            return Ok(None);
        }
        let n = PotionCounter::count(s, v)?;
        if n == 0 && s.bool(HIDE_WHEN_EMPTY) {
            return Ok(None);
        }
        Ok(Some(n.to_string()))
    }

    /// The counter's name, without its `s` for one.
    fn label(&mut self, s: &Settings, v: &View<'_>) -> Java<String> {
        let counter = s.str(COUNTER);
        Ok(if PotionCounter::count(s, v)? == 1 {
            counter.replace('s', "")
        } else {
            counter.to_string()
        })
    }

    fn preview_string(&mut self, _s: &Settings, _v: &View<'_>) -> String {
        "10".into()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModulePotionCounter()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::POTION_COUNTER, "[10 Pots]", PotionCounter);
    m.description = "Displays the amount of healing potions or bowls of soup in your inventory.";
    m.creators = vec!["Maxwell"];
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;
    use crate::player::GameType;
    use mc_item::{ItemStack, item_by_id};

    fn stack(id: u16, damage: i32) -> Option<ItemStack> {
        Some(ItemStack::new(item_by_id(id).unwrap(), 1, damage))
    }

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(names(&m), base_names(&[HIDE_WHEN_EMPTY, COUNTER], &[], &[]));
        let s = &m.settings;
        assert_eq!(s.get(HIDE_WHEN_EMPTY).value, Value::Bool(false));
        assert_eq!(s.get(HIDE_WHEN_EMPTY).level, Some(Level::Medium));
        assert_eq!(s.str(COUNTER), "Pots");
        assert_eq!(s.get(COUNTER).accepted, ["Pots", "Soup"]);
        assert_eq!(s.get(COUNTER).level, Some(Level::Simple));
        assert_eq!(m.creators, ["Maxwell"]);
        assert_eq!(s.get(simple::HIDDEN_VALUE).value, Value::Int(0));
        assert_eq!(s.get(simple::HIDDEN_VALUE).max, Some(Value::Int(30)));
    }

    #[test]
    fn counts_healing_splash_potions_or_soup() {
        let mut p = PlayerState::new(GameType::Survival);
        p.inventory.main[0] = stack(373, 16421);
        p.inventory.main[5] = stack(373, 16453);
        // A drinkable healing potion, a splash potion of harming and a
        // bowl are not counted.
        p.inventory.main[6] = stack(373, 8197);
        p.inventory.main[7] = stack(373, 16428);
        p.inventory.main[8] = stack(281, 0);
        p.inventory.main[35] = stack(282, 0);
        p.inventory.main[20] = Some(ItemStack::new(item_by_id(282).unwrap(), 3, 0));
        // Armor is not the main inventory.
        p.inventory.armor[0] = stack(373, 16421);
        assert_eq!(count(&p, "Pots"), 2);
        assert_eq!(count(&p, "Soup"), 2);
    }

    #[test]
    fn value_and_label() {
        let mut m = module();
        let mut p = PlayerState::new(GameType::Survival);
        let info = HudInfo::default();
        let mut v = view(&info);
        let mut k = PotionCounter;
        assert_eq!(k.value(&m.settings, &v), Err(Threw), "no player");
        v.player = Some(&p);
        assert_eq!(k.value(&m.settings, &v), Ok(Some("0".into())));
        assert_eq!(k.label(&m.settings, &v), Ok("Pots".into()));
        m.settings.get_mut(HIDE_WHEN_EMPTY).value = true.into();
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        p.inventory.main[3] = stack(373, 16421);
        let v = View {
            player: Some(&p),
            ..view(&info)
        };
        assert_eq!(k.value(&m.settings, &v), Ok(Some("1".into())));
        assert_eq!(k.label(&m.settings, &v), Ok("Pot".into()));
        m.settings.get_mut(COUNTER).value = "Soup".into();
        assert_eq!(k.label(&m.settings, &v), Ok("Soup".into()));
        assert_eq!(k.value(&m.settings, &v), Ok(None), "no soup");
        // "Hide when value is" Below 2 hides a single potion.
        m.settings.get_mut(COUNTER).value = "Pots".into();
        m.settings.get_mut(simple::HIDE_VALUE).value = "Below".into();
        m.settings.get_mut(simple::HIDDEN_VALUE).value = 2.into();
        assert_eq!(k.value(&m.settings, &v), Ok(None));
        assert_eq!(k.preview_string(&m.settings, &v), "10");
    }
}
