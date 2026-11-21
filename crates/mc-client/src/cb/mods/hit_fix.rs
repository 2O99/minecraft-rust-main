//! "Hit Fix" (from the 600 Client): no 10-tick cooldown after a left click
//! that hits nothing, so a missed swing never delays the next one.
//!
//! `Minecraft.clickMouse` sets `leftClickCounter = 10` on a miss outside
//! creative; with the mod on that becomes 0.

use crate::cb::module::Module;

/// Vanilla's cooldown after a missed left click, in ticks.
pub const MISS_COOLDOWN: i32 = 10;

thread_local! {
    /// Whether the mod is on, as the game thread reads it; published each
    /// tick by [`publish`] (vanilla until the first tick).
    static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Make `on` what [`cooldown`] answers from.
pub fn publish(on: bool) {
    ACTIVE.with(|c| c.set(on));
}

/// `V17HitFixHooks.attackCooldown`: the cooldown a missed click sets.
pub fn cooldown(vanilla: i32) -> i32 {
    if ACTIVE.with(|c| c.get()) {
        0
    } else {
        vanilla
    }
}

/// `new HitFixModule()`: on by default.
pub fn module() -> Module {
    let mut m = Module::new(super::HIT_FIX);
    m.set_default_state(true);
    m.set_preview_label("Hit Fix", 1.0);
    m.description = "Removes the 1.7.10 cooldown applied when you miss a left click.";
    m.creators = vec!["600 Client"];
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_miss_costs_nothing_while_on() {
        publish(true);
        assert_eq!(cooldown(MISS_COOLDOWN), 0);
        publish(false);
        assert_eq!(cooldown(MISS_COOLDOWN), MISS_COOLDOWN);
        publish(true);
    }

    #[test]
    fn on_by_default() {
        assert!(module().default_state);
    }
}
