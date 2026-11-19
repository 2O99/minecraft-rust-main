//! `ModuleParticles` ("Particles"): CheatBreaker's switches for the
//! sprinting, block breaking, attack and potion particles. The module is
//! off by default, and then every particle shows as in vanilla.

use super::module::Module;
use super::setting::{CondCtx, Setting};

/// "Show When Damaged" / "Show When Attacking".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackMode {
    /// "OFF"
    Off,
    Vanilla,
    Override,
}

/// "Sharpness Particles" / "Crit Particles".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Never,
    Vanilla,
    Always,
}

/// A burst of `EntityCrit2FX`: the particle and its multiplier.
pub type Burst = (&'static str, f32);

/// The module's state and settings, with their defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticlesMod {
    /// `isEnabled`
    pub enabled: bool,
    /// "Show Sprinting Particles"
    pub sprinting: bool,
    /// "Show Block Breaking Particles"
    pub block_breaking: bool,
    /// "Show When Damaged": the crits of `S0BPacketAnimation` 4 and 5, and
    /// of the player's own hits in single player.
    pub damaged: AttackMode,
    /// "Show When Attacking": the crits of the player's own hits on a
    /// server.
    pub attacking: AttackMode,
    /// "Sharpness Particles"
    pub sharpness: Frequency,
    /// "Sharpness Multiplier", 0.1–10.
    pub sharpness_multiplier: f32,
    /// "Crit Particles"
    pub crit: Frequency,
    /// "Crit Multiplier", 0.1–10.
    pub crit_multiplier: f32,
    /// "Show Splash Particles"
    pub splash: bool,
    /// "Instant Splash Opacity", in percent.
    pub instant_splash_opacity: f32,
    /// "Normal Splash Opacity", in percent.
    pub normal_splash_opacity: f32,
    /// "Show Active Effect Particles"
    pub active_effect: bool,
    /// "Active Effect Opacity", in percent.
    pub active_effect_opacity: f32,
    /// "Ambient Effect Opacity", in percent.
    pub ambient_effect_opacity: f32,
}

impl Default for ParticlesMod {
    fn default() -> Self {
        ParticlesMod {
            enabled: false,
            sprinting: true,
            block_breaking: true,
            damaged: AttackMode::Override,
            attacking: AttackMode::Override,
            sharpness: Frequency::Vanilla,
            sharpness_multiplier: 1.0,
            crit: Frequency::Vanilla,
            crit_multiplier: 1.0,
            splash: true,
            instant_splash_opacity: 100.0,
            normal_splash_opacity: 100.0,
            active_effect: true,
            active_effect_opacity: 100.0,
            ambient_effect_opacity: 15.0,
        }
    }
}

/// `new ModuleParticles()`.
pub fn module() -> Module {
    let mut m = Module::new(super::mods::PARTICLES);
    let override_any = |c: &CondCtx<'_>| {
        c.own.str("Show When Damaged") == "Override"
            || c.own.str("Show When Attacking") == "Override"
    };
    m.push(Setting::label("General Particles"));
    m.push(Setting::new("Show Sprinting Particles", true));
    m.push(Setting::new("Show Block Breaking Particles", true));
    m.push(Setting::label("Attack Particles"));
    m.push(Setting::choice(
        "Show When Damaged",
        "Override",
        &["OFF", "Vanilla", "Override"],
    ));
    m.push(Setting::choice(
        "Show When Attacking",
        "Override",
        &["OFF", "Vanilla", "Override"],
    ));
    m.push(
        Setting::choice(
            "Sharpness Particles",
            "Vanilla",
            &["Never", "Vanilla", "Always"],
        )
        .cond(override_any),
    );
    m.push(
        Setting::new("Sharpness Multiplier", 1.0f32)
            .range(0.1f32, 10.0f32)
            .unit("x")
            .cond(|c| {
                c.own.str("Sharpness Particles") != "Never"
                    && (c.own.str("Show When Damaged") == "Override"
                        || c.own.str("Show When Attacking") == "Override")
            }),
    );
    m.push(
        Setting::choice("Crit Particles", "Vanilla", &["Never", "Vanilla", "Always"])
            .cond(override_any),
    );
    m.push(
        Setting::new("Crit Multiplier", 1.0f32)
            .range(0.1f32, 10.0f32)
            .unit("x")
            .cond(|c| {
                c.own.str("Crit Particles") != "Never"
                    && (c.own.str("Show When Damaged") == "Override"
                        || c.own.str("Show When Attacking") == "Override")
            }),
    );
    m.push(Setting::label("Effect Particles"));
    m.push(Setting::new("Show Splash Particles", true));
    let splash = |c: &CondCtx<'_>| c.own.bool("Show Splash Particles");
    m.push(
        Setting::new("Instant Splash Opacity", 100.0f32)
            .range(0.01f32, 100.0f32)
            .unit("%")
            .cond(splash),
    );
    m.push(
        Setting::new("Normal Splash Opacity", 100.0f32)
            .range(0.01f32, 100.0f32)
            .unit("%")
            .cond(splash),
    );
    m.push(Setting::new("Show Active Effect Particles", true));
    let active = |c: &CondCtx<'_>| c.own.bool("Show Active Effect Particles");
    m.push(
        Setting::new("Active Effect Opacity", 100.0f32)
            .range(0.01f32, 100.0f32)
            .unit("%")
            .cond(active),
    );
    m.push(
        Setting::new("Ambient Effect Opacity", 15.0f32)
            .range(0.01f32, 100.0f32)
            .unit("%")
            .cond(active),
    );
    m.set_preview_label("Particles", 1.0);
    m.description = "Change how particles appear.";
    m.creators = vec!["dewgs (Multipliers)"];
    m
}

fn attack_mode(s: &str) -> AttackMode {
    match s {
        "Vanilla" => AttackMode::Vanilla,
        "Override" => AttackMode::Override,
        _ => AttackMode::Off,
    }
}

fn frequency(s: &str) -> Frequency {
    match s {
        "Never" => Frequency::Never,
        "Always" => Frequency::Always,
        _ => Frequency::Vanilla,
    }
}

thread_local! {
    /// What `Entity.onEntityUpdate` asks the Particles mod on this thread
    /// (the game's), published each tick by [`publish`].
    static SPRINTING: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Make `m` the settings [`sprint_particles`] answers from.
pub fn publish(m: &ParticlesMod) {
    SPRINTING.with(|c| c.set(m.shows_sprinting()));
}

/// `!particlesMod.isEnabled() || particlesMod.sprintingParticles`: whether
/// a sprinting entity kicks up `blockcrack_` particles.
pub fn sprint_particles() -> bool {
    SPRINTING.with(|c| c.get())
}

impl ParticlesMod {
    /// The state of the "Particles" mod, as the particle code reads it.
    pub fn from_module(m: &Module) -> Self {
        let s = &m.settings;
        ParticlesMod {
            enabled: m.enabled,
            sprinting: s.bool("Show Sprinting Particles"),
            block_breaking: s.bool("Show Block Breaking Particles"),
            damaged: attack_mode(s.str("Show When Damaged")),
            attacking: attack_mode(s.str("Show When Attacking")),
            sharpness: frequency(s.str("Sharpness Particles")),
            sharpness_multiplier: s.float("Sharpness Multiplier"),
            crit: frequency(s.str("Crit Particles")),
            crit_multiplier: s.float("Crit Multiplier"),
            splash: s.bool("Show Splash Particles"),
            instant_splash_opacity: s.float("Instant Splash Opacity"),
            normal_splash_opacity: s.float("Normal Splash Opacity"),
            active_effect: s.bool("Show Active Effect Particles"),
            active_effect_opacity: s.float("Active Effect Opacity"),
            ambient_effect_opacity: s.float("Ambient Effect Opacity"),
        }
    }

    /// Whether sprinting kicks up `blockcrack_` particles
    /// (`Entity.onEntityUpdate`).
    pub fn shows_sprinting(&self) -> bool {
        !self.enabled || self.sprinting
    }

    /// Whether breaking and hitting blocks throws fragments
    /// (`EffectRenderer.func_147215_a`, `addBlockHitEffects`).
    pub fn shows_block_breaking(&self) -> bool {
        !self.enabled || self.block_breaking
    }

    /// `RenderGlobal.doSpawnParticle` for the potion particles: `None` when
    /// the module hides them, else the alpha they get (`setAlphaF`), or
    /// `Some(None)` when it leaves theirs alone.
    pub fn spell_alpha(&self, name: &str) -> Option<Option<f32>> {
        let shown = match name {
            "mobSpell" | "mobSpellAmbient" => self.active_effect,
            _ => self.splash,
        };
        if self.enabled && !shown {
            return None;
        }
        Some(match (name, self.enabled) {
            ("mobSpell", true) => Some(self.active_effect_opacity / 100.0),
            ("mobSpellAmbient", true) => Some(self.ambient_effect_opacity / 100.0),
            ("mobSpellAmbient", false) => Some(0.15),
            ("spell", true) => Some(self.normal_splash_opacity / 100.0),
            ("instantSpell", true) => Some(self.instant_splash_opacity / 100.0),
            _ => None,
        })
    }

    /// The `EntityCrit2FX` bursts `NetHandlerPlayClient.handleAnimation`
    /// adds for animation 4 (a critical hit) or 5 (an enchanted one).
    pub fn animation_bursts(&self, kind: u8) -> Vec<Burst> {
        let (name, frequency, multiplier) = match kind {
            4 => ("crit", self.crit, self.crit_multiplier),
            5 => ("magicCrit", self.sharpness, self.sharpness_multiplier),
            _ => return Vec::new(),
        };
        let replace = self.damaged == AttackMode::Override;
        let vanilla = self.damaged == AttackMode::Vanilla;
        let mut out = Vec::new();
        if self.enabled && !vanilla {
            if replace && frequency == Frequency::Vanilla {
                out.push((name, multiplier));
            }
        } else {
            out.push((name, 1.0));
        }
        if self.enabled && replace && !vanilla {
            if self.crit == Frequency::Always {
                out.push(("crit", self.crit_multiplier));
            }
            if self.sharpness == Frequency::Always {
                out.push(("magicCrit", self.sharpness_multiplier));
            }
        }
        out
    }

    /// The bursts `EntityPlayer.attackTargetEntityWithCurrentItem` adds for
    /// the player's own hit: `critical` (falling), `enchanted`
    /// (`getEnchantmentModifierLiving > 0`). Without the module these are
    /// `onCriticalHit` and `onEnchantmentCritical`.
    pub fn attack_bursts(&self, singleplayer: bool, critical: bool, enchanted: bool) -> Vec<Burst> {
        let mode = if singleplayer {
            self.damaged
        } else {
            self.attacking
        };
        let replace = mode == AttackMode::Override;
        let vanilla = mode == AttackMode::Vanilla;
        let mut out = Vec::new();
        let kinds = [
            (critical, "crit", self.crit, self.crit_multiplier),
            (
                enchanted,
                "magicCrit",
                self.sharpness,
                self.sharpness_multiplier,
            ),
        ];
        for (hit, name, frequency, multiplier) in kinds {
            if !(hit || self.enabled && frequency == Frequency::Always && !vanilla) {
                continue;
            }
            if self.enabled && !vanilla {
                if frequency != Frequency::Never && replace {
                    out.push((name, multiplier));
                }
            } else {
                out.push((name, 1.0));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_everything_is_vanilla() {
        let m = ParticlesMod::default();
        assert!(m.shows_sprinting() && m.shows_block_breaking());
        assert_eq!(m.spell_alpha("mobSpell"), Some(None));
        assert_eq!(m.spell_alpha("mobSpellAmbient"), Some(Some(0.15)));
        assert_eq!(m.spell_alpha("spell"), Some(None));
        assert_eq!(m.animation_bursts(4), vec![("crit", 1.0)]);
        assert_eq!(m.animation_bursts(5), vec![("magicCrit", 1.0)]);
        assert!(m.animation_bursts(1).is_empty());
        assert_eq!(
            m.attack_bursts(false, true, true),
            vec![("crit", 1.0), ("magicCrit", 1.0)]
        );
        assert!(m.attack_bursts(false, false, false).is_empty());
    }

    #[test]
    fn the_module_scales_hides_and_forces_bursts() {
        let mut m = ParticlesMod {
            enabled: true,
            crit_multiplier: 3.0,
            ..ParticlesMod::default()
        };
        assert_eq!(m.animation_bursts(4), vec![("crit", 3.0)]);
        m.crit = Frequency::Always;
        // Every hit shows crits, a critical one twice.
        assert_eq!(m.attack_bursts(false, false, false), vec![("crit", 3.0)]);
        assert_eq!(m.animation_bursts(4), vec![("crit", 3.0)]);
        assert_eq!(
            m.animation_bursts(5),
            vec![("magicCrit", 1.0), ("crit", 3.0)],
            "an enchanted hit shows crits too"
        );
        m.crit = Frequency::Never;
        assert!(m.attack_bursts(false, true, false).is_empty());
        m.attacking = AttackMode::Vanilla;
        assert_eq!(m.attack_bursts(false, true, false), vec![("crit", 1.0)]);
        m.attacking = AttackMode::Off;
        assert!(m.attack_bursts(false, true, true).is_empty());
        m.active_effect = false;
        assert_eq!(m.spell_alpha("mobSpell"), None);
        assert_eq!(m.spell_alpha("instantSpell"), Some(Some(1.0)));
    }

    #[test]
    fn the_module_defaults_match_the_hard_coded_ones() {
        let m = module();
        assert_eq!(ParticlesMod::from_module(&m), ParticlesMod::default());
        let names: Vec<&str> = m.settings.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names[5], "label");
        assert_eq!(names[6], "Show Sprinting Particles");
        assert_eq!(names.len(), 5 + 17);
    }

    #[test]
    fn sprinting_particles_follow_the_published_module() {
        std::thread::spawn(|| {
            assert!(sprint_particles());
            let mut p = ParticlesMod {
                enabled: true,
                sprinting: false,
                ..ParticlesMod::default()
            };
            publish(&p);
            assert!(!sprint_particles());
            p.enabled = false;
            publish(&p);
            assert!(sprint_particles(), "a disabled mod leaves them on");
        })
        .join()
        .unwrap();
    }
}
