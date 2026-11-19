//! Particles (`net.minecraft.client.particle.EffectRenderer`, `EntityFX`).
//!
//! Ported: the block particles (`EntityDiggingFX`) that breaking, hitting
//! and sprinting on a block throw up, the rain splashes (`EntityRainFX`)
//! and smoke over lava (`EntitySmokeFX`) that
//! `EntityRenderer.addRainParticles` adds, and what the blocks' display
//! ticks give off: flames (`EntityFlameFX`), lava sparks (`EntityLavaFX`),
//! redstone dust (`EntityReddustFX`), portal and enchanting swirls
//! (`EntityPortalFX`, `EntityEnchantmentTableParticleFX`), drips
//! (`EntityDropParticleFX`) and their splashes (`EntitySplashFX`), and the
//! motes in water (`EntitySuspendFX`), over mycelium and near the void
//! (`EntityAuraFX`). Then what fights and potions give off: critical-hit
//! sparks (`EntityCritFX`, in bursts from `EntityCrit2FX`), potion swirls
//! (`EntitySpellParticleFX`), the fragments of items (`EntityBreakingFX`:
//! food being eaten, a splash potion's glass), death puffs
//! (`EntityExplodeFX`), and hearts, notes, clouds, wakes and snow
//! (`EntityHeartFX`, `EntityNoteFX`, `EntityCloudFX`, `EntityFishWakeFX`,
//! `EntitySnowShovelFX`). Each particle is a small entity that falls and
//! collides like any other.

use super::{Entity, MoveOpts};
use crate::cb::particles::ParticlesMod;
use crate::world_view::ClientWorld;
use mc_core::{JavaRandom, MathHelper};
use mc_item::{ItemDef, item_by_id, item_by_name};
use mc_world::block::{BlockDef, block_by_id, shape};
use std::f32::consts::PI;

/// `EffectRenderer.particleTextures`: the sheet `fxLayers[0]` draws from.
pub const PARTICLE_TEXTURES: &str = "minecraft/textures/particle/particles.png";

/// `EntityFX(World, x, y, z)`: a 0.2 box centred on the point, and the
/// texture jitter, scale and lifetime drawn from the entity's own `rand`.
struct FxBase {
    e: Entity,
    jitter: [f32; 2],
    scale: f32,
    max_age: i32,
}

fn fx_base(x: f64, y: f64, z: f64) -> FxBase {
    let mut e = Entity::new();
    e.set_size(0.2, 0.2);
    e.y_offset = e.height / 2.0;
    e.set_position(x, y, z);
    e.last_tick_pos_x = x;
    e.last_tick_pos_y = y;
    e.last_tick_pos_z = z;
    e.prev_pos_x = x;
    e.prev_pos_y = y;
    e.prev_pos_z = z;
    let jitter = [e.rand.next_float() * 3.0, e.rand.next_float() * 3.0];
    let scale = (e.rand.next_float() * 0.5 + 0.5) * 2.0;
    let max_age = (4.0 / (e.rand.next_float() * 0.9 + 0.1)) as i32;
    FxBase {
        e,
        jitter,
        scale,
        max_age,
    }
}

/// The rest of `EntityFX(World, x, y, z, vx, vy, vz)`: the given motion
/// plus a random push (`Math.random()`), rescaled to a small speed, plus a
/// lift.
fn random_motion(e: &mut Entity, rand: &mut JavaRandom, vx: f64, vy: f64, vz: f64) {
    e.motion_x = vx + ((rand.next_double() * 2.0 - 1.0) as f32 * 0.4) as f64;
    e.motion_y = vy + ((rand.next_double() * 2.0 - 1.0) as f32 * 0.4) as f64;
    e.motion_z = vz + ((rand.next_double() * 2.0 - 1.0) as f32 * 0.4) as f64;
    let speed = (rand.next_double() + rand.next_double() + 1.0) as f32 * 0.15;
    let len = MathHelper::sqrt_double(
        e.motion_x * e.motion_x + e.motion_y * e.motion_y + e.motion_z * e.motion_z,
    );
    e.motion_x = e.motion_x / len as f64 * speed as f64 * 0.400_000_005_960_464_5;
    e.motion_y =
        e.motion_y / len as f64 * speed as f64 * 0.400_000_005_960_464_5 + 0.100_000_001_490_116_12;
    e.motion_z = e.motion_z / len as f64 * speed as f64 * 0.400_000_005_960_464_5;
}

/// `EntityFX(World, x, y, z, vx, vy, vz)`: the base and its random push.
fn fx_moving(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> FxBase {
    let mut base = fx_base(pos[0], pos[1], pos[2]);
    random_motion(&mut base.e, rand, motion[0], motion[1], motion[2]);
    base
}

/// What a `particles.png` particle is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MiscKind {
    /// `EntityRainFX`: a drop splashing where rain lands.
    Rain,
    /// `EntitySplashFX`: a rain drop with less gravity (a water drip
    /// landing).
    Splash,
    /// `EntitySmokeFX`
    Smoke,
    /// `EntityFlameFX`
    Flame,
    /// `EntityLavaFX`: a spark that leaps from lava, trailing smoke.
    Lava,
    /// `EntityReddustFX`
    Reddust,
    /// `EntityPortalFX`
    Portal,
    /// `EntityEnchantmentTableParticleFX`: a glyph drawn from a bookshelf
    /// into an enchantment table.
    Enchantment,
    /// `EntityDropParticleFX` of `Material.water`.
    DripWater,
    /// `EntityDropParticleFX` of `Material.lava`.
    DripLava,
    /// `EntitySuspendFX`: a mote in still water.
    Suspend,
    /// `EntityBubbleFX`: a bubble rising through water.
    Bubble,
    /// `EntityAuraFX`: the dust near the void and over mycelium.
    Aura,
    /// `EntityCritFX`: a spark of a critical hit (`crit`), or of an
    /// enchanted weapon's (`magicCrit`, bluish, on the next tile).
    Crit,
    /// `EntitySpellParticleFX`: a potion swirl, counting down from tile
    /// `base + 7` (128 for most, 144 for instant effects and witches).
    Spell { base: i32 },
    /// `EntityExplodeFX`: a puff where something died or exploded.
    Explode,
    /// `EntityCloudFX`
    Cloud,
    /// `EntityHeartFX` (`heart`, `angryVillager`)
    Heart,
    /// `EntityNoteFX`
    Note,
    /// `EntityFishWakeFX`: a drop in a fish's wake.
    Wake,
    /// `EntitySnowShovelFX`
    SnowShovel,
}

/// A player as `World.getClosestPlayerToEntity` sees it, which a cloud
/// sinks to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NearPlayer {
    /// `posX/Y/Z`
    pub pos: [f64; 3],
    /// `boundingBox.minY`
    pub min_y: f64,
    pub motion_y: f64,
}

/// `getClosestPlayer(x, y, z, range)`: the first nearest within range.
fn closest_player(players: &[NearPlayer], at: [f64; 3], range: f64) -> Option<NearPlayer> {
    let mut best: Option<(f64, NearPlayer)> = None;
    for p in players {
        let (dx, dy, dz) = (p.pos[0] - at[0], p.pos[1] - at[1], p.pos[2] - at[2]);
        let d = dx * dx + dy * dy + dz * dz;
        if (range < 0.0 || d < range * range) && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, *p));
        }
    }
    best.map(|(_, p)| p)
}

/// A particle a particle spawns as it updates (`worldObj.spawnParticle`):
/// lava's smoke, a landing drop's splash.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spawn {
    pub name: &'static str,
    pub pos: [f64; 3],
    pub motion: [f64; 3],
}

/// A particle drawn from [`PARTICLE_TEXTURES`] (`fxLayers[0]`).
#[derive(Debug, Clone)]
pub struct MiscFx {
    pub e: Entity,
    pub kind: MiscKind,
    /// `setParticleTextureIndex`: the tile, 16 to a row.
    pub texture_index: i32,
    pub age: i32,
    pub max_age: i32,
    /// `particleScale`, or the scale `renderParticle` sizes from
    /// (`flameScale`, `lavaParticleScale`, `reddustParticleScale`,
    /// `portalParticleScale`, `smokeParticleScale`).
    pub scale: f32,
    /// `particleGravity`
    pub gravity: f32,
    /// `particleRed/Green/Blue`
    pub color: [f32; 3],
    /// `particleAlpha`
    pub alpha: f32,
    /// Where a portal or enchanting particle started
    /// (`portalPosX/Y/Z`, `field_70568_aq` …): it moves along its motion
    /// from there.
    pub origin: [f64; 3],
    /// `EntityDropParticleFX.bobTimer`: the ticks a drop hangs.
    pub bob_timer: i32,
}

impl MiscFx {
    fn new(e: Entity, kind: MiscKind, texture_index: i32, scale: f32, max_age: i32) -> Self {
        let origin = [e.pos_x, e.pos_y, e.pos_z];
        MiscFx {
            e,
            kind,
            texture_index,
            age: 0,
            max_age,
            scale,
            gravity: 0.0,
            color: [1.0; 3],
            alpha: 1.0,
            origin,
            bob_timer: 0,
        }
    }

    /// `EntityRainFX(World, x, y, z)`
    fn rain(rand: &mut JavaRandom, x: f64, y: f64, z: f64) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, [x, y, z], [0.0; 3]);
        e.motion_x *= 0.300_000_011_920_928_96;
        e.motion_y = (rand.next_double() as f32 * 0.2 + 0.1) as f64;
        e.motion_z *= 0.300_000_011_920_928_96;
        let texture_index = 19 + e.rand.next_int_bounded(4);
        // The box shrinks towards its minimum corner; yOffset stays 0.1.
        e.set_size(0.01, 0.01);
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        let mut fx = MiscFx::new(e, MiscKind::Rain, texture_index, scale, max_age);
        fx.gravity = 0.06;
        fx
    }

    /// `EntitySplashFX(World, x, y, z, vx, vy, vz)`: a rain drop on the
    /// next tile, falling more slowly; given a level push it hops along it.
    fn splash(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let mut fx = MiscFx::rain(rand, pos[0], pos[1], pos[2]);
        fx.kind = MiscKind::Splash;
        fx.gravity = 0.04;
        // nextTextureIndexX
        fx.texture_index += 1;
        if motion[1] == 0.0 && (motion[0] != 0.0 || motion[2] != 0.0) {
            fx.e.motion_x = motion[0];
            fx.e.motion_y = motion[1] + 0.1;
            fx.e.motion_z = motion[2];
        }
        fx
    }

    /// `EntitySmokeFX(World, x, y, z, vx, vy, vz, size)`: `smoke` is size 1,
    /// `largesmoke` 2.5.
    fn smoke(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3], size: f32) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        e.motion_x = e.motion_x * 0.100_000_001_490_116_12 + motion[0];
        e.motion_y = e.motion_y * 0.100_000_001_490_116_12 + motion[1];
        e.motion_z = e.motion_z * 0.100_000_001_490_116_12 + motion[2];
        let grey = (rand.next_double() * 0.300_000_011_920_928_96) as f32;
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        let max_age = (max_age as f32 * size) as i32;
        // smokeParticleScale: the base scale × 0.75 × size.
        let mut fx = MiscFx::new(e, MiscKind::Smoke, 0, scale * 0.75 * size, max_age);
        fx.color = [grey; 3];
        fx
    }

    /// `EntityFlameFX`: a flame that barely drifts from where it is lit and
    /// goes through walls (`noClip`).
    fn flame(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, motion);
        e.motion_x = e.motion_x * 0.009_999_999_776_482_582 + motion[0];
        e.motion_y = e.motion_y * 0.009_999_999_776_482_582 + motion[1];
        e.motion_z = e.motion_z * 0.009_999_999_776_482_582 + motion[2];
        // A jittered position computed and thrown away; its draws stay.
        for _ in 0..6 {
            e.rand.next_float();
        }
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32 + 4;
        e.no_clip = true;
        MiscFx::new(e, MiscKind::Flame, 48, scale, max_age)
    }

    /// `EntityLavaFX(World, x, y, z)`: a spark that leaps up out of lava.
    fn lava(rand: &mut JavaRandom, pos: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        e.motion_x *= 0.800_000_011_920_929;
        e.motion_y *= 0.800_000_011_920_929;
        e.motion_z *= 0.800_000_011_920_929;
        e.motion_y = (e.rand.next_float() * 0.4 + 0.05) as f64;
        let scale = scale * (e.rand.next_float() * 2.0 + 0.2);
        let max_age = (16.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        MiscFx::new(e, MiscKind::Lava, 49, scale, max_age)
    }

    /// `EntityReddustFX(World, x, y, z, red, green, blue)`: a speck of the
    /// given colour (red when it is black), a little varied.
    fn reddust(rand: &mut JavaRandom, pos: [f64; 3], color: [f32; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        e.motion_x *= 0.100_000_001_490_116_12;
        e.motion_y *= 0.100_000_001_490_116_12;
        e.motion_z *= 0.100_000_001_490_116_12;
        let red = if color[0] == 0.0 { 1.0 } else { color[0] };
        let k = rand.next_double() as f32 * 0.4 + 0.6;
        let mut shade =
            |c: f32| ((rand.next_double() * 0.200_000_002_980_232_24) as f32 + 0.8) * c * k;
        let color = [shade(red), shade(color[1]), shade(color[2])];
        // The size argument is 1.
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        let mut fx = MiscFx::new(e, MiscKind::Reddust, 0, scale * 0.75, max_age);
        fx.color = color;
        fx
    }

    /// `EntityPortalFX`: a purple speck sucked from `pos + motion` back to
    /// `pos` along a curve, rising.
    fn portal(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, .. } = fx_moving(rand, pos, motion);
        e.motion_x = motion[0];
        e.motion_y = motion[1];
        e.motion_z = motion[2];
        let k = e.rand.next_float() * 0.6 + 0.4;
        let scale = e.rand.next_float() * 0.2 + 0.5;
        let max_age = (rand.next_double() * 10.0) as i32 + 40;
        e.no_clip = true;
        let texture_index = (rand.next_double() * 8.0) as i32;
        let mut fx = MiscFx::new(e, MiscKind::Portal, texture_index, scale, max_age);
        fx.color = [1.0 * k * 0.9, 1.0 * k * 0.3, 1.0 * k];
        fx.origin = pos;
        fx
    }

    /// `EntityEnchantmentTableParticleFX`: a glyph flying from `pos +
    /// motion` to `pos`, dropping at the end.
    fn enchantment(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, .. } = fx_moving(rand, pos, motion);
        e.motion_x = motion[0];
        e.motion_y = motion[1];
        e.motion_z = motion[2];
        let k = e.rand.next_float() * 0.6 + 0.4;
        let scale = e.rand.next_float() * 0.5 + 0.2;
        let max_age = (rand.next_double() * 10.0) as i32 + 30;
        e.no_clip = true;
        let texture_index = (rand.next_double() * 26.0 + 1.0 + 224.0) as i32;
        let mut fx = MiscFx::new(e, MiscKind::Enchantment, texture_index, scale, max_age);
        fx.color = [1.0 * k * 0.9, 1.0 * k * 0.9, 1.0 * k];
        fx.origin = pos;
        fx
    }

    /// `EntityDropParticleFX(World, x, y, z, material)`: a drop that hangs
    /// for two seconds, then falls.
    fn drip(rand: &mut JavaRandom, pos: [f64; 3], lava: bool) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        e.motion_x = 0.0;
        e.motion_y = 0.0;
        e.motion_z = 0.0;
        e.set_size(0.01, 0.01);
        let max_age = (64.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        let kind = if lava {
            MiscKind::DripLava
        } else {
            MiscKind::DripWater
        };
        let mut fx = MiscFx::new(e, kind, 113, scale, max_age);
        fx.color = if lava {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        fx.gravity = 0.06;
        fx.bob_timer = 40;
        fx
    }

    /// `EntitySuspendFX`: a still bluish mote an eighth of a block below
    /// the point, gone once it is out of water.
    fn suspend(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, [pos[0], pos[1] - 0.125, pos[2]], motion);
        e.set_size(0.01, 0.01);
        let scale = scale * (e.rand.next_float() * 0.6 + 0.2);
        e.motion_x = motion[0] * 0.0;
        e.motion_y = motion[1] * 0.0;
        e.motion_z = motion[2] * 0.0;
        let max_age = (16.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        let mut fx = MiscFx::new(e, MiscKind::Suspend, 0, scale, max_age);
        fx.color = [0.4, 0.4, 0.7];
        fx
    }

    /// `EntityBubbleFX`: a bubble carried a fifth of the given motion,
    /// rising until it leaves the water.
    fn bubble(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, motion);
        e.set_size(0.02, 0.02);
        let scale = scale * (e.rand.next_float() * 0.6 + 0.2);
        let mut push = |v: f64| {
            v * 0.200_000_002_980_232_24 + ((rand.next_double() * 2.0 - 1.0) as f32 * 0.02) as f64
        };
        e.motion_x = push(motion[0]);
        e.motion_y = push(motion[1]);
        e.motion_z = push(motion[2]);
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        MiscFx::new(e, MiscKind::Bubble, 32, scale, max_age)
    }

    /// `EntityAuraFX`: a grey mote drifting slowly through anything.
    fn aura(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, motion);
        let grey = e.rand.next_float() * 0.1 + 0.2;
        e.set_size(0.02, 0.02);
        let scale = scale * (e.rand.next_float() * 0.6 + 0.5);
        e.motion_x *= 0.019_999_999_552_965_164;
        e.motion_y *= 0.019_999_999_552_965_164;
        e.motion_z *= 0.019_999_999_552_965_164;
        let max_age = (20.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        e.no_clip = true;
        let mut fx = MiscFx::new(e, MiscKind::Aura, 0, scale, max_age);
        fx.color = [grey; 3];
        fx
    }

    /// `EntityCritFX(World, x, y, z, vx, vy, vz)`: a grey spark thrown
    /// along the motion given, updated once as it is made.
    fn crit(rand: &mut JavaRandom, world: &ClientWorld, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        e.motion_x = e.motion_x * 0.100_000_001_490_116_12 + motion[0] * 0.4;
        e.motion_y = e.motion_y * 0.100_000_001_490_116_12 + motion[1] * 0.4;
        e.motion_z = e.motion_z * 0.100_000_001_490_116_12 + motion[2] * 0.4;
        let grey = (rand.next_double() * 0.300_000_011_920_928_96 + 0.600_000_023_841_857_9) as f32;
        // The size argument is 1.
        let max_age = (6.0 / (rand.next_double() * 0.8 + 0.6)) as i32;
        let mut fx = MiscFx::new(e, MiscKind::Crit, 65, scale * 0.75, max_age);
        fx.color = [grey; 3];
        fx.update_crit(world);
        fx
    }

    /// `EntitySpellParticleFX`: a swirl that keeps a fifth of the given
    /// lift, and a tenth of its random push when given none sideways. It
    /// shows tile 0 until its first update.
    fn spell(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3], base: i32) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, motion);
        e.motion_y *= 0.200_000_002_980_232_24;
        if motion[0] == 0.0 && motion[2] == 0.0 {
            e.motion_x *= 0.100_000_001_490_116_12;
            e.motion_z *= 0.100_000_001_490_116_12;
        }
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        MiscFx::new(e, MiscKind::Spell { base }, 0, scale * 0.75, max_age)
    }

    /// `EntityExplodeFX`: a pale puff with the motion given and a little
    /// wobble, of any size from one to seven.
    fn explode(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, .. } = fx_moving(rand, pos, motion);
        let mut wobble = |v: f64| v + ((rand.next_double() * 2.0 - 1.0) as f32 * 0.05) as f64;
        e.motion_x = wobble(motion[0]);
        e.motion_y = wobble(motion[1]);
        e.motion_z = wobble(motion[2]);
        let grey = e.rand.next_float() * 0.3 + 0.7;
        let scale = e.rand.next_float() * e.rand.next_float() * 6.0 + 1.0;
        let max_age = (16.0 / (e.rand.next_float() as f64 * 0.8 + 0.2)) as i32 + 2;
        let mut fx = MiscFx::new(e, MiscKind::Explode, 0, scale, max_age);
        fx.color = [grey; 3];
        fx
    }

    /// `EntityCloudFX`: a pale puff two and a half times smoke's size.
    fn cloud(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        let size = 2.5f32;
        e.motion_x = e.motion_x * 0.100_000_001_490_116_12 + motion[0];
        e.motion_y = e.motion_y * 0.100_000_001_490_116_12 + motion[1];
        e.motion_z = e.motion_z * 0.100_000_001_490_116_12 + motion[2];
        let shade = 1.0 - (rand.next_double() * 0.300_000_011_920_928_96) as f32;
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.3)) as i32;
        let max_age = (max_age as f32 * size) as i32;
        let mut fx = MiscFx::new(e, MiscKind::Cloud, 0, scale * 0.75 * size, max_age);
        fx.color = [shade; 3];
        fx
    }

    /// `EntityHeartFX(World, x, y, z, …)`: a heart floating up, whatever
    /// motion it is given.
    fn heart(rand: &mut JavaRandom, pos: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        e.motion_x *= 0.009_999_999_776_482_582;
        e.motion_y *= 0.009_999_999_776_482_582;
        e.motion_z *= 0.009_999_999_776_482_582;
        e.motion_y += 0.1;
        // The size argument is 2.
        MiscFx::new(e, MiscKind::Heart, 80, scale * 0.75 * 2.0, 16)
    }

    /// `EntityNoteFX`: a note coloured round the hue circle by its pitch
    /// (`motion[0]`, 0–1).
    fn note(rand: &mut JavaRandom, pos: [f64; 3], pitch: f64) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        e.motion_x *= 0.009_999_999_776_482_582;
        e.motion_y *= 0.009_999_999_776_482_582;
        e.motion_z *= 0.009_999_999_776_482_582;
        e.motion_y += 0.2;
        let hue = |shift: f32| MathHelper::sin((pitch as f32 + shift) * PI * 2.0) * 0.65 + 0.35;
        let mut fx = MiscFx::new(e, MiscKind::Note, 64, scale * 0.75 * 2.0, 6);
        fx.color = [hue(0.0), hue(0.333_333_34), hue(0.666_666_7)];
        fx
    }

    /// `EntityFishWakeFX`: a tiny white drop moving as it is told.
    fn wake(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, [0.0; 3]);
        // The push and lift it first gets are overwritten below.
        e.motion_x *= 0.300_000_011_920_928_96;
        e.motion_y = (rand.next_double() as f32 * 0.2 + 0.1) as f64;
        e.motion_z *= 0.300_000_011_920_928_96;
        e.set_size(0.01, 0.01);
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        e.motion_x = motion[0];
        e.motion_y = motion[1];
        e.motion_z = motion[2];
        MiscFx::new(e, MiscKind::Wake, 19, scale, max_age)
    }

    /// `EntitySnowShovelFX`: a pale flake falling through the smoke tiles.
    fn snow_shovel(rand: &mut JavaRandom, pos: [f64; 3], motion: [f64; 3]) -> Self {
        let FxBase { mut e, scale, .. } = fx_moving(rand, pos, motion);
        e.motion_x = e.motion_x * 0.100_000_001_490_116_12 + motion[0];
        e.motion_y = e.motion_y * 0.100_000_001_490_116_12 + motion[1];
        e.motion_z = e.motion_z * 0.100_000_001_490_116_12 + motion[2];
        let shade = 1.0 - (rand.next_double() * 0.300_000_011_920_928_96) as f32;
        // The size argument is 1.
        let max_age = (8.0 / (rand.next_double() * 0.8 + 0.2)) as i32;
        let mut fx = MiscFx::new(e, MiscKind::SnowShovel, 0, scale * 0.75, max_age);
        fx.color = [shade; 3];
        fx
    }

    /// `multiplyVelocity`: the sideways motion and the motion beyond the
    /// usual lift, scaled.
    pub fn multiply_velocity(&mut self, f: f32) {
        let e = &mut self.e;
        e.motion_x *= f as f64;
        e.motion_y = (e.motion_y - 0.100_000_001_490_116_12) * f as f64 + 0.100_000_001_490_116_12;
        e.motion_z *= f as f64;
    }

    /// The `particleScale` the particle is drawn with (each kind's
    /// `renderParticle`): smoke, redstone dust, crits, clouds, hearts,
    /// notes and snow grow to full size over their first 1/32 of life,
    /// flames shrink by half and lava sparks to nothing, portal specks
    /// grow as they arrive.
    pub fn render_scale(&self, partial: f32) -> f32 {
        let life = || (self.age as f32 + partial) / self.max_age as f32;
        match self.kind {
            MiscKind::Smoke
            | MiscKind::Reddust
            | MiscKind::Crit
            | MiscKind::Cloud
            | MiscKind::Heart
            | MiscKind::Note
            | MiscKind::SnowShovel => self.scale * (life() * 32.0).clamp(0.0, 1.0),
            MiscKind::Flame => {
                let f = life();
                self.scale * (1.0 - f * f * 0.5)
            }
            MiscKind::Lava => {
                let f = life();
                self.scale * (1.0 - f * f)
            }
            MiscKind::Portal => {
                let f = 1.0 - life();
                self.scale * (1.0 - f * f)
            }
            MiscKind::Rain
            | MiscKind::Splash
            | MiscKind::Enchantment
            | MiscKind::DripWater
            | MiscKind::DripLava
            | MiscKind::Suspend
            | MiscKind::Bubble
            | MiscKind::Aura
            | MiscKind::Spell { .. }
            | MiscKind::Explode
            | MiscKind::Wake => self.scale,
        }
    }

    /// `getBrightnessForRender(partial)` as lightmap levels (`block`,
    /// `sky`): the packed `<< 4` values over 16, fractions kept, as the
    /// lightmap is sampled between its texels. A flame and a lava spark
    /// light themselves, flames as they burn down; portal and enchanting
    /// particles brighten as they arrive; a lava drop glows.
    pub fn brightness(&self, world: &ClientWorld, partial: f32) -> (f32, f32) {
        let (block, sky) = self.e.light_for_render(world);
        let (block, sky) = (block as i32 * 16, sky as i32 * 16);
        let (block, sky) = match self.kind {
            MiscKind::Flame => {
                let f = ((self.age as f32 + partial) / self.max_age as f32).clamp(0.0, 1.0);
                ((block + (f * 15.0 * 16.0) as i32).min(240), sky)
            }
            MiscKind::Lava => (240, sky),
            MiscKind::Portal | MiscKind::Enchantment => {
                let f = self.age as f32 / self.max_age as f32;
                let f = f * f;
                let f = f * f;
                (block, (sky + (f * 15.0 * 16.0) as i32).min(240))
            }
            // 257: past the last texel, which the lightmap clamps to.
            MiscKind::DripLava => (257, 0),
            _ => (block, sky),
        };
        (block as f32 / 16.0, sky as f32 / 16.0)
    }

    fn on_update(
        &mut self,
        world: &ClientWorld,
        rand: &mut JavaRandom,
        players: &[NearPlayer],
    ) -> Option<Spawn> {
        match self.kind {
            MiscKind::Rain | MiscKind::Splash => self.update_rain(world, rand),
            MiscKind::Smoke => self.update_smoke(world, 0, 0.004),
            // EntityReddustFX.onUpdate: smoke's, without the lift.
            MiscKind::Reddust => self.update_smoke(world, 0, 0.0),
            // EntitySpellParticleFX.onUpdate: smoke's, on its own tiles.
            MiscKind::Spell { base } => self.update_smoke(world, base, 0.004),
            MiscKind::Flame => self.update_flame(world),
            MiscKind::Lava => return self.update_lava(world),
            MiscKind::Portal => self.update_portal(),
            MiscKind::Enchantment => self.update_enchantment(),
            MiscKind::DripWater | MiscKind::DripLava => return self.update_drip(world),
            MiscKind::Suspend => self.update_suspend(world),
            MiscKind::Bubble => self.update_bubble(world),
            MiscKind::Aura => self.update_aura(world),
            MiscKind::Crit => self.update_crit(world),
            MiscKind::Explode => self.update_explode(world),
            MiscKind::Cloud => self.update_cloud(world, players),
            MiscKind::Heart => self.update_heart(world, 0.860_000_014_305_114_7),
            MiscKind::Note => self.update_heart(world, 0.660_000_026_226_043_7),
            MiscKind::Wake => self.update_wake(world),
            MiscKind::SnowShovel => self.update_snow_shovel(world),
        }
        None
    }

    fn save_prev_pos(&mut self) {
        let e = &mut self.e;
        e.prev_pos_x = e.pos_x;
        e.prev_pos_y = e.pos_y;
        e.prev_pos_z = e.pos_z;
    }

    /// `if (particleAge++ >= particleMaxAge) setDead()`
    fn age_one(&mut self) {
        let old = self.age;
        self.age += 1;
        if old >= self.max_age {
            self.e.is_dead = true;
        }
    }

    /// `if (particleMaxAge-- <= 0) setDead()`: the particles that count
    /// their lifetime down.
    fn count_down(&mut self) {
        let left = self.max_age;
        self.max_age -= 1;
        if left <= 0 {
            self.e.is_dead = true;
        }
    }

    fn move_by_motion(&mut self, world: &ClientWorld) {
        let e = &mut self.e;
        let (mx, my, mz) = (e.motion_x, e.motion_y, e.motion_z);
        e.move_entity(world, mx, my, mz, MoveOpts::default());
    }

    fn scale_motion(&mut self, f: f64) {
        self.e.motion_x *= f;
        self.e.motion_y *= f;
        self.e.motion_z *= f;
    }

    /// `if (onGround) { motionX *= 0.7; motionZ *= 0.7; }`
    fn ground_friction(&mut self) {
        if self.e.on_ground {
            self.e.motion_x *= 0.699_999_988_079_071;
            self.e.motion_z *= 0.699_999_988_079_071;
        }
    }

    /// Whether the particle is below the surface of the liquid (or inside
    /// the solid block) it is in, which ends rain drops and drips.
    fn sunk(&self, world: &ClientWorld) -> bool {
        let e = &self.e;
        let (x, y, z) = (
            MathHelper::floor_double(e.pos_x),
            MathHelper::floor_double(e.pos_y),
            MathHelper::floor_double(e.pos_z),
        );
        if world
            .def(x, y, z)
            .is_some_and(|d| d.material.liquid || d.material.solid)
        {
            let meta = world.metadata(x, y, z);
            let surface = ((y + 1) as f32 - shape::liquid_height_percent(meta)) as f64;
            return e.pos_y < surface;
        }
        false
    }

    /// `EntityRainFX.onUpdate`: the drop dies on its timer, half the time
    /// on landing, and once it sinks below a liquid's surface or into a
    /// solid block.
    fn update_rain(&mut self, world: &ClientWorld, rand: &mut JavaRandom) {
        self.save_prev_pos();
        self.e.motion_y -= self.gravity as f64;
        self.move_by_motion(world);
        self.scale_motion(0.980_000_019_073_486_3);
        self.count_down();
        if self.e.on_ground {
            if rand.next_double() < 0.5 {
                self.e.is_dead = true;
            }
            self.ground_friction();
        }
        if self.sunk(world) {
            self.e.is_dead = true;
        }
    }

    /// `EntitySmokeFX.onUpdate`: rises, darkening through the eight tiles
    /// from `base`, and spreads out when it bumps into a ceiling.
    fn update_smoke(&mut self, world: &ClientWorld, base: i32, lift: f64) {
        self.save_prev_pos();
        self.age_one();
        self.texture_index = base + (7 - self.age * 8 / self.max_age);
        self.e.motion_y += lift;
        self.move_by_motion(world);
        let e = &mut self.e;
        if e.pos_y == e.prev_pos_y {
            e.motion_x *= 1.1;
            e.motion_z *= 1.1;
        }
        self.scale_motion(0.959_999_978_542_327_9);
        self.ground_friction();
    }

    /// `EntityFlameFX.onUpdate`
    fn update_flame(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.age_one();
        self.move_by_motion(world);
        self.scale_motion(0.959_999_978_542_327_9);
        self.ground_friction();
    }

    /// `EntityLavaFX.onUpdate`: falls back, trailing smoke less and less
    /// often as it ages.
    fn update_lava(&mut self, world: &ClientWorld) -> Option<Spawn> {
        self.save_prev_pos();
        self.age_one();
        let f = self.age as f32 / self.max_age as f32;
        let e = &mut self.e;
        let smoke = (e.rand.next_float() > f).then_some(Spawn {
            name: "smoke",
            pos: [e.pos_x, e.pos_y, e.pos_z],
            motion: [e.motion_x, e.motion_y, e.motion_z],
        });
        e.motion_y -= 0.03;
        self.move_by_motion(world);
        self.scale_motion(0.999_000_012_874_603_3);
        self.ground_friction();
        smoke
    }

    /// `EntityPortalFX.onUpdate`: along the curve from `origin + motion`
    /// back to `origin`, a block above it at first.
    fn update_portal(&mut self) {
        self.save_prev_pos();
        let f = self.age as f32 / self.max_age as f32;
        let rise = f;
        let f = 1.0 - (-f + f * f * 2.0);
        let e = &mut self.e;
        e.pos_x = self.origin[0] + e.motion_x * f as f64;
        e.pos_y = self.origin[1] + e.motion_y * f as f64 + (1.0 - rise) as f64;
        e.pos_z = self.origin[2] + e.motion_z * f as f64;
        self.age_one();
    }

    /// `EntityEnchantmentTableParticleFX.onUpdate`: straight from `origin +
    /// motion` to `origin`, sinking 1.2 blocks at the end.
    fn update_enchantment(&mut self) {
        self.save_prev_pos();
        let f = 1.0 - self.age as f32 / self.max_age as f32;
        let drop = 1.0 - f;
        let drop = drop * drop;
        let drop = drop * drop;
        let e = &mut self.e;
        e.pos_x = self.origin[0] + e.motion_x * f as f64;
        e.pos_y = self.origin[1] + e.motion_y * f as f64 - (drop * 1.2) as f64;
        e.pos_z = self.origin[2] + e.motion_z * f as f64;
        self.age_one();
    }

    /// `EntityDropParticleFX.onUpdate`: hangs while its bob timer runs,
    /// then falls; water splashes where it lands, lava spreads into a
    /// puddle tile and cools from yellow to red.
    fn update_drip(&mut self, world: &ClientWorld) -> Option<Spawn> {
        let lava = self.kind == MiscKind::DripLava;
        self.save_prev_pos();
        self.color = if lava {
            [
                1.0,
                16.0 / (40 - self.bob_timer + 16) as f32,
                4.0 / (40 - self.bob_timer + 8) as f32,
            ]
        } else {
            [0.2, 0.3, 1.0]
        };
        self.e.motion_y -= self.gravity as f64;
        let bob = self.bob_timer;
        self.bob_timer -= 1;
        if bob > 0 {
            self.scale_motion(0.02);
            self.texture_index = 113;
        } else {
            self.texture_index = 112;
        }
        self.move_by_motion(world);
        self.scale_motion(0.980_000_019_073_486_3);
        self.count_down();
        let mut splash = None;
        if self.e.on_ground {
            if lava {
                self.texture_index = 114;
            } else {
                self.e.is_dead = true;
                let e = &self.e;
                splash = Some(Spawn {
                    name: "splash",
                    pos: [e.pos_x, e.pos_y, e.pos_z],
                    motion: [0.0; 3],
                });
            }
            self.ground_friction();
        }
        if self.sunk(world) {
            self.e.is_dead = true;
        }
        splash
    }

    /// Whether the block the particle is in is of `Material.water`.
    fn in_water(&self, world: &ClientWorld) -> bool {
        let e = &self.e;
        world
            .def(
                MathHelper::floor_double(e.pos_x),
                MathHelper::floor_double(e.pos_y),
                MathHelper::floor_double(e.pos_z),
            )
            .is_some_and(|d| d.material.name == "water")
    }

    /// `EntitySuspendFX.onUpdate`
    fn update_suspend(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.move_by_motion(world);
        if !self.in_water(world) {
            self.e.is_dead = true;
        }
        self.count_down();
    }

    /// `EntityBubbleFX.onUpdate`
    fn update_bubble(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.e.motion_y += 0.002;
        self.move_by_motion(world);
        self.scale_motion(0.850_000_023_841_857_9);
        if !self.in_water(world) {
            self.e.is_dead = true;
        }
        self.count_down();
    }

    /// `EntityAuraFX.onUpdate`
    fn update_aura(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.move_by_motion(world);
        self.scale_motion(0.99);
        self.count_down();
    }

    /// `EntityCritFX.onUpdate`: slows sharply and drops, yellowing.
    fn update_crit(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.age_one();
        self.move_by_motion(world);
        self.color[1] = (self.color[1] as f64 * 0.96) as f32;
        self.color[2] = (self.color[2] as f64 * 0.9) as f32;
        self.scale_motion(0.699_999_988_079_071);
        self.e.motion_y -= 0.019_999_999_552_965_164;
        self.ground_friction();
    }

    /// `EntityExplodeFX.onUpdate`: rises, fading through the smoke tiles.
    fn update_explode(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.age_one();
        self.texture_index = 7 - self.age * 8 / self.max_age;
        self.e.motion_y += 0.004;
        self.move_by_motion(world);
        self.scale_motion(0.899_999_976_158_142_1);
        self.ground_friction();
    }

    /// `EntityCloudFX.onUpdate`: drifts through the smoke tiles, sinking
    /// to the feet of a player within two blocks.
    fn update_cloud(&mut self, world: &ClientWorld, players: &[NearPlayer]) {
        self.save_prev_pos();
        self.age_one();
        self.texture_index = 7 - self.age * 8 / self.max_age;
        self.move_by_motion(world);
        self.scale_motion(0.959_999_978_542_327_9);
        let e = &mut self.e;
        if let Some(p) = closest_player(players, [e.pos_x, e.pos_y, e.pos_z], 2.0)
            && e.pos_y > p.min_y
        {
            e.pos_y += (p.min_y - e.pos_y) * 0.2;
            e.motion_y += (p.motion_y - e.motion_y) * 0.2;
            let (x, y, z) = (e.pos_x, e.pos_y, e.pos_z);
            e.set_position(x, y, z);
        }
        self.ground_friction();
    }

    /// `EntityHeartFX.onUpdate` (and `EntityNoteFX`'s, slowing more):
    /// spreads out against a ceiling.
    fn update_heart(&mut self, world: &ClientWorld, drag: f64) {
        self.save_prev_pos();
        self.age_one();
        self.move_by_motion(world);
        let e = &mut self.e;
        if e.pos_y == e.prev_pos_y {
            e.motion_x *= 1.1;
            e.motion_z *= 1.1;
        }
        self.scale_motion(drag);
        self.ground_friction();
    }

    /// `EntityFishWakeFX.onUpdate`: counts down, growing a thousandth of a
    /// block a tick and cycling through the splash tiles.
    fn update_wake(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.e.motion_y -= self.gravity as f64;
        self.move_by_motion(world);
        self.scale_motion(0.980_000_019_073_486_3);
        let grown = 60 - self.max_age;
        let size = grown as f32 * 0.001;
        self.e.set_size(size, size);
        self.texture_index = 19 + grown % 4;
        self.count_down();
    }

    /// `EntitySnowShovelFX.onUpdate`: falls, fading through the smoke
    /// tiles.
    fn update_snow_shovel(&mut self, world: &ClientWorld) {
        self.save_prev_pos();
        self.age_one();
        self.texture_index = 7 - self.age * 8 / self.max_age;
        self.e.motion_y -= 0.03;
        self.move_by_motion(world);
        self.scale_motion(0.990_000_009_536_743_2);
        self.ground_friction();
    }
}

/// `EntityFX.onUpdate`: ages, falls by `gravity`, slows, and slows more
/// on the ground.
fn fx_update(e: &mut Entity, age: &mut i32, max_age: i32, gravity: f32, world: &ClientWorld) {
    e.last_tick_pos_x = e.pos_x;
    e.last_tick_pos_y = e.pos_y;
    e.last_tick_pos_z = e.pos_z;
    e.prev_pos_x = e.pos_x;
    e.prev_pos_y = e.pos_y;
    e.prev_pos_z = e.pos_z;
    let old = *age;
    *age += 1;
    if old >= max_age {
        e.is_dead = true;
    }
    e.motion_y -= 0.04 * gravity as f64;
    let (mx, my, mz) = (e.motion_x, e.motion_y, e.motion_z);
    e.move_entity(world, mx, my, mz, MoveOpts::default());
    e.motion_x *= 0.980_000_019_073_486_3;
    e.motion_y *= 0.980_000_019_073_486_3;
    e.motion_z *= 0.980_000_019_073_486_3;
    if e.on_ground {
        e.motion_x *= 0.699_999_988_079_071;
        e.motion_z *= 0.699_999_988_079_071;
    }
}

/// `EntityBreakingFX` (`fxLayers[2]`): a fragment of an item's icon
/// (`Item.getIconFromDamage`), from food being eaten, a splash potion's
/// glass, a snowball (`snowballpoof`) or a slime (`slime`).
#[derive(Debug, Clone)]
pub struct BreakingFx {
    pub e: Entity,
    pub item: &'static ItemDef,
    /// The damage value the icon is chosen by.
    pub damage: i32,
    /// `particleTextureJitterX/Y`: which quarter of the icon it shows.
    pub jitter: [f32; 2],
    pub age: i32,
    pub max_age: i32,
    /// `particleScale`
    pub scale: f32,
}

impl BreakingFx {
    /// `EntityBreakingFX(World, x, y, z, Item, meta)`: half a particle's
    /// size, falling like a block fragment (`Blocks.snow`'s gravity, 1).
    fn new(rand: &mut JavaRandom, pos: [f64; 3], item: &'static ItemDef, damage: i32) -> Self {
        let FxBase {
            e,
            jitter,
            scale,
            max_age,
        } = fx_moving(rand, pos, [0.0; 3]);
        BreakingFx {
            e,
            item,
            damage,
            jitter,
            age: 0,
            max_age,
            scale: scale / 2.0,
        }
    }

    /// The form with a motion: a tenth of the random push, plus the
    /// motion given.
    fn moving(
        rand: &mut JavaRandom,
        pos: [f64; 3],
        motion: [f64; 3],
        item: &'static ItemDef,
        damage: i32,
    ) -> Self {
        let mut fx = BreakingFx::new(rand, pos, item, damage);
        let e = &mut fx.e;
        e.motion_x = e.motion_x * 0.100_000_001_490_116_12 + motion[0];
        e.motion_y = e.motion_y * 0.100_000_001_490_116_12 + motion[1];
        e.motion_z = e.motion_z * 0.100_000_001_490_116_12 + motion[2];
        fx
    }

    fn on_update(&mut self, world: &ClientWorld) {
        fx_update(&mut self.e, &mut self.age, self.max_age, 1.0, world);
    }
}

/// What `EntityCrit2FX` reads of the entity it follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CritTarget {
    pub pos_x: f64,
    pub pos_z: f64,
    /// `boundingBox.minY`
    pub min_y: f64,
    pub width: f32,
    pub height: f32,
}

/// `EntityCrit2FX` (`fxLayers[3]`): for three ticks, a burst of `crit` or
/// `magicCrit` sparks out of the middle of an entity that was struck. It
/// draws nothing itself.
#[derive(Debug, Clone)]
pub struct CritEmitter {
    /// `theEntity`
    pub entity_id: i32,
    /// The entity as last seen (it is kept after the entity is gone).
    pub target: CritTarget,
    /// The particle's own `rand`.
    rand: JavaRandom,
    name: &'static str,
    multiplier: f32,
    current_life: i32,
    pub is_dead: bool,
}

impl CritEmitter {
    /// `onUpdate`: up to `16 × multiplier` sparks from points inside a
    /// ball a quarter of the entity's size, flying outwards and up.
    fn burst(&mut self) -> Vec<Spawn> {
        let t = self.target;
        let mut out = Vec::new();
        let mut i = 0;
        while (i as f32) < 16.0 * self.multiplier {
            let r = &mut self.rand;
            let dx = (r.next_float() * 2.0 - 1.0) as f64;
            let dy = (r.next_float() * 2.0 - 1.0) as f64;
            let dz = (r.next_float() * 2.0 - 1.0) as f64;
            if dx * dx + dy * dy + dz * dz <= 1.0 {
                out.push(Spawn {
                    name: self.name,
                    pos: [
                        t.pos_x + dx * t.width as f64 / 4.0,
                        t.min_y + (t.height / 2.0) as f64 + dy * t.height as f64 / 4.0,
                        t.pos_z + dz * t.width as f64 / 4.0,
                    ],
                    motion: [dx, dy + 0.2, dz],
                });
            }
            i += 1;
        }
        self.current_life += 1;
        if self.current_life >= 3 {
            self.is_dead = true;
        }
        out
    }
}

/// `EntityDiggingFX`: a fragment of a block's texture.
#[derive(Debug, Clone)]
pub struct DiggingFx {
    pub e: Entity,
    /// The block whose texture (`getIcon(0, meta)`) the particle shows.
    pub block: &'static BlockDef,
    pub meta: u8,
    /// `particleTextureJitterX/Y`: which quarter of the icon it shows.
    pub jitter: [f32; 2],
    pub age: i32,
    pub max_age: i32,
    /// `particleScale`
    pub scale: f32,
    /// `particleGravity`
    pub gravity: f32,
    /// `particleRed/Green/Blue`
    pub color: [f32; 3],
}

impl DiggingFx {
    /// `EntityDiggingFX(World, x, y, z, vx, vy, vz, Block, meta)` over
    /// `EntityFX`'s constructors.
    #[allow(clippy::too_many_arguments)]
    fn new(
        rand: &mut JavaRandom,
        x: f64,
        y: f64,
        z: f64,
        vx: f64,
        vy: f64,
        vz: f64,
        block: &'static BlockDef,
        meta: u8,
    ) -> Self {
        let FxBase {
            mut e,
            jitter,
            scale,
            max_age,
        } = fx_base(x, y, z);
        // EntityFX(World, x, y, z, vx, vy, vz): `Math.random()`.
        random_motion(&mut e, rand, vx, vy, vz);

        DiggingFx {
            e,
            block,
            meta,
            jitter,
            age: 0,
            max_age,
            // blockParticleGravity is 1 for every vanilla block.
            gravity: 1.0,
            color: [0.6; 3],
            scale: scale / 2.0,
        }
    }

    /// `applyColourMultiplier`: tint by `Block.colorMultiplier`, except for
    /// grass blocks.
    fn apply_colour_multiplier(mut self, color: u32) -> Self {
        if self.block.name != "grass" {
            self.color[0] *= ((color >> 16) & 255) as f32 / 255.0;
            self.color[1] *= ((color >> 8) & 255) as f32 / 255.0;
            self.color[2] *= (color & 255) as f32 / 255.0;
        }
        self
    }

    /// `multiplyVelocity`
    fn multiply_velocity(mut self, f: f32) -> Self {
        self.e.motion_x *= f as f64;
        self.e.motion_y =
            (self.e.motion_y - 0.100_000_001_490_116_12) * f as f64 + 0.100_000_001_490_116_12;
        self.e.motion_z *= f as f64;
        self
    }

    /// `multipleParticleScaleBy`
    fn multiply_scale(mut self, f: f32) -> Self {
        self.e.set_size(0.2 * f, 0.2 * f);
        self.scale *= f;
        self
    }

    /// `EntityFX.onUpdate`
    fn on_update(&mut self, world: &ClientWorld) {
        fx_update(
            &mut self.e,
            &mut self.age,
            self.max_age,
            self.gravity,
            world,
        );
    }
}

/// OptiFine's particle switches `RenderGlobal.doSpawnParticle` consults
/// (`Config.isAnimatedFlame` …), all on by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FxSettings {
    /// `ofAnimatedFlame`
    pub flame: bool,
    /// `ofAnimatedSmoke`
    pub smoke: bool,
    /// `ofAnimatedRedstone`
    pub redstone: bool,
    /// `ofPortalParticles`
    pub portal: bool,
    /// `ofDrippingWaterLava`
    pub dripping: bool,
    /// `ofVoidParticles`
    pub void: bool,
    /// `ofWaterParticles`
    pub water: bool,
    /// `ofPotionParticles`
    pub potion: bool,
    /// `ofAnimatedExplosion`
    pub explosion: bool,
}

impl Default for FxSettings {
    fn default() -> Self {
        FxSettings {
            flame: true,
            smoke: true,
            redstone: true,
            portal: true,
            dripping: true,
            void: true,
            water: true,
            potion: true,
            explosion: true,
        }
    }
}

/// What `RenderGlobal.doSpawnParticle` looks at besides the particle.
pub struct SpawnCtx<'a> {
    pub world: &'a ClientWorld,
    /// `mc.renderViewEntity`'s position.
    pub camera: [f64; 3],
    /// `gameSettings.particleSetting`: 0 all, 1 decreased, 2 minimal.
    pub setting: u32,
    pub fx: FxSettings,
    /// `theWorld.rand`
    pub rand: &'a mut JavaRandom,
    /// `theWorld.playerEntities`, which clouds sink to as they update.
    pub players: &'a [NearPlayer],
}

/// Which of `EffectRenderer.fxLayers` a new particle joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// `fxLayers[0]`: [`EffectRenderer::misc`].
    Misc,
    /// `fxLayers[1]`: [`EffectRenderer::digging`].
    Digging,
    /// `fxLayers[2]`: [`EffectRenderer::items`].
    Items,
}

/// `EffectRenderer`
#[derive(Debug)]
pub struct EffectRenderer {
    /// `fxLayers[0]`: the particles drawn from [`PARTICLE_TEXTURES`].
    pub misc: Vec<MiscFx>,
    /// `fxLayers[1]`: the particles drawn with the block atlas.
    pub digging: Vec<DiggingFx>,
    /// `fxLayers[2]`: the particles drawn with the item icons.
    pub items: Vec<BreakingFx>,
    /// `fxLayers[3]`: the critical-hit emitters, which draw nothing.
    pub emitters: Vec<CritEmitter>,
    /// CheatBreaker's particle module, which `doSpawnParticle`, the block
    /// fragments and the critical hits consult.
    pub cb: ParticlesMod,
    /// Stands in for `Math.random()`.
    rand: JavaRandom,
}

impl Default for EffectRenderer {
    fn default() -> Self {
        EffectRenderer {
            misc: Vec::new(),
            digging: Vec::new(),
            items: Vec::new(),
            emitters: Vec::new(),
            cb: ParticlesMod::default(),
            rand: JavaRandom::new(super::fresh_seed()),
        }
    }
}

/// `addEffect`: a layer holds at most 4000 particles, dropping its oldest.
fn add_to<T>(layer: &mut Vec<T>, fx: T) {
    if layer.len() >= 4000 {
        layer.remove(0);
    }
    layer.push(fx);
}

/// `Item.getItemById` of an `iconcrack_<id>[_<meta>]` name: the item and
/// damage value, `None` where Java's parsing throws or finds no item.
fn icon_crack(rest: &str) -> Option<(&'static ItemDef, i32)> {
    let mut parts = rest.splitn(2, '_');
    let id: i32 = parts.next()?.parse().ok()?;
    let damage = match parts.next() {
        Some(meta) => meta.parse().ok()?,
        None => 0,
    };
    let item = u16::try_from(id).ok().and_then(item_by_id)?;
    Some((item, damage))
}

impl EffectRenderer {
    /// `addEffect` for `fxLayers[1]`.
    fn add(&mut self, fx: DiggingFx) {
        add_to(&mut self.digging, fx);
    }

    /// `addEffect` for `fxLayers[0]`.
    fn add_misc(&mut self, fx: MiscFx) {
        add_to(&mut self.misc, fx);
    }

    /// `addEffect(new EntityRainFX(world, x, y, z))`
    pub fn add_rain(&mut self, x: f64, y: f64, z: f64) {
        let fx = MiscFx::rain(&mut self.rand, x, y, z);
        self.add_misc(fx);
    }

    /// `addEffect(new EntitySmokeFX(world, x, y, z, vx, vy, vz))`
    pub fn add_smoke(&mut self, pos: [f64; 3], motion: [f64; 3]) {
        let fx = MiscFx::smoke(&mut self.rand, pos, motion, 1.0);
        self.add_misc(fx);
    }

    /// `RenderGlobal.doSpawnParticle` for the particles ported: whether one
    /// was made. With "decreased" particles a third are dropped
    /// (`theWorld.rand`); explosions show at any distance, the rest within
    /// 16 blocks of the camera (crits within 196), and each kind only while
    /// OptiFine's switch for it is on (and CheatBreaker's for potions).
    pub fn spawn(
        &mut self,
        ctx: &mut SpawnCtx<'_>,
        name: &str,
        pos: [f64; 3],
        motion: [f64; 3],
    ) -> bool {
        self.spawn_fx(ctx, name, pos, motion).is_some()
    }

    /// [`EffectRenderer::spawn`], handing back a `particles.png` particle
    /// it made, as `RenderGlobal.playAuxSFX` tints a splash potion's
    /// swirls.
    pub fn spawn_misc(
        &mut self,
        ctx: &mut SpawnCtx<'_>,
        name: &str,
        pos: [f64; 3],
        motion: [f64; 3],
    ) -> Option<&mut MiscFx> {
        match self.spawn_fx(ctx, name, pos, motion) {
            Some(Layer::Misc) => self.misc.last_mut(),
            _ => None,
        }
    }

    /// `doSpawnParticle`: the layer the particle joined, if one was made.
    pub fn spawn_fx(
        &mut self,
        ctx: &mut SpawnCtx<'_>,
        name: &str,
        pos: [f64; 3],
        motion: [f64; 3],
    ) -> Option<Layer> {
        let mut setting = ctx.setting;
        if setting == 1 && ctx.rand.next_int_bounded(3) == 0 {
            setting = 2;
        }
        // EntityHugeExplodeFX, EntityLargeExplodeFX and
        // EntityFireworkSparkFX are not ported.
        if matches!(name, "hugeexplosion" | "largeexplode" | "fireworksSpark") {
            return None;
        }
        let (dx, dy, dz) = (
            ctx.camera[0] - pos[0],
            ctx.camera[1] - pos[1],
            ctx.camera[2] - pos[2],
        );
        let max = if name == "crit" { 196.0 } else { 16.0 };
        if dx * dx + dy * dy + dz * dz > max * max || setting > 1 {
            return None;
        }
        let fx = ctx.fx;
        let cb = self.cb;
        let rand = &mut self.rand;
        let made = match name {
            "bubble" => Some(MiscFx::bubble(rand, pos, motion)),
            "suspended" => fx.water.then(|| MiscFx::suspend(rand, pos, motion)),
            "depthsuspend" => fx.void.then(|| MiscFx::aura(rand, pos, motion)),
            "townaura" => Some(MiscFx::aura(rand, pos, motion)),
            "crit" => Some(MiscFx::crit(rand, ctx.world, pos, motion)),
            "magicCrit" => {
                let mut p = MiscFx::crit(rand, ctx.world, pos, motion);
                let [r, g, b] = p.color;
                p.color = [r * 0.3, g * 0.8, b];
                // nextTextureIndexX
                p.texture_index += 1;
                Some(p)
            }
            "smoke" => fx.smoke.then(|| MiscFx::smoke(rand, pos, motion, 1.0)),
            "mobSpell" | "mobSpellAmbient" | "spell" | "instantSpell" if fx.potion => {
                cb.spell_alpha(name).map(|alpha| {
                    let mob = name.starts_with("mob");
                    // The active effects' swirls carry their colour in the
                    // motion.
                    let given = if mob { [0.0; 3] } else { motion };
                    let base = if name == "instantSpell" { 144 } else { 128 };
                    let mut p = MiscFx::spell(rand, pos, given, base);
                    if let Some(a) = alpha {
                        p.alpha = a;
                    }
                    if mob {
                        p.color = [motion[0] as f32, motion[1] as f32, motion[2] as f32];
                    }
                    p
                })
            }
            "witchMagic" if fx.potion => {
                let mut p = MiscFx::spell(rand, pos, motion, 144);
                let k = ctx.rand.next_float() * 0.5 + 0.35;
                p.color = [1.0 * k, 0.0 * k, 1.0 * k];
                Some(p)
            }
            "note" => Some(MiscFx::note(rand, pos, motion[0])),
            "portal" => fx.portal.then(|| MiscFx::portal(rand, pos, motion)),
            "enchantmenttable" => Some(MiscFx::enchantment(rand, pos, motion)),
            "explode" => fx.explosion.then(|| MiscFx::explode(rand, pos, motion)),
            "flame" => fx.flame.then(|| MiscFx::flame(rand, pos, motion)),
            "lava" => Some(MiscFx::lava(rand, pos)),
            "splash" => Some(MiscFx::splash(rand, pos, motion)),
            "wake" => Some(MiscFx::wake(rand, pos, motion)),
            "largesmoke" => fx.smoke.then(|| MiscFx::smoke(rand, pos, motion, 2.5)),
            "cloud" => Some(MiscFx::cloud(rand, pos, motion)),
            "reddust" => fx.redstone.then(|| {
                let color = [motion[0] as f32, motion[1] as f32, motion[2] as f32];
                MiscFx::reddust(rand, pos, color)
            }),
            "dripWater" => fx.dripping.then(|| MiscFx::drip(rand, pos, false)),
            "dripLava" => fx.dripping.then(|| MiscFx::drip(rand, pos, true)),
            "snowshovel" => Some(MiscFx::snow_shovel(rand, pos, motion)),
            "heart" => Some(MiscFx::heart(rand, pos)),
            "angryVillager" => {
                let mut p = MiscFx::heart(rand, [pos[0], pos[1] + 0.5, pos[2]]);
                p.texture_index = 81;
                p.color = [1.0; 3];
                Some(p)
            }
            "happyVillager" => {
                let mut p = MiscFx::aura(rand, pos, motion);
                p.texture_index = 82;
                p.color = [1.0; 3];
                Some(p)
            }
            // The potion particles with OptiFine's switch off, and
            // `footstep` (EntityFootStepFX, not ported).
            "mobSpell" | "mobSpellAmbient" | "spell" | "instantSpell" | "witchMagic"
            | "footstep" => None,
            _ => return self.spawn_item_or_block_particle(ctx.world, name, pos, motion),
        };
        let p = made?;
        self.add_misc(p);
        Some(Layer::Misc)
    }

    /// `snowballpoof`, `slime`, `iconcrack_<id>[_<meta>]`, and
    /// `blockcrack_<id>_<meta>` and `blockdust_<id>_<meta>`.
    fn spawn_item_or_block_particle(
        &mut self,
        world: &ClientWorld,
        name: &str,
        pos: [f64; 3],
        motion: [f64; 3],
    ) -> Option<Layer> {
        let crumb = match name {
            "snowballpoof" | "slime" => {
                let item = item_by_name(if name == "slime" {
                    "slime_ball"
                } else {
                    "snowball"
                })?;
                Some(BreakingFx::new(&mut self.rand, pos, item, 0))
            }
            _ => match name.strip_prefix("iconcrack_") {
                Some(rest) => {
                    let (item, damage) = icon_crack(rest)?;
                    Some(BreakingFx::moving(
                        &mut self.rand,
                        pos,
                        motion,
                        item,
                        damage,
                    ))
                }
                None => None,
            },
        };
        if let Some(fx) = crumb {
            add_to(&mut self.items, fx);
            return Some(Layer::Items);
        }
        let block = |rest: &str| {
            let mut parts = rest.split('_');
            let id: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let meta: u8 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            (id, meta)
        };
        if let Some(rest) = name.strip_prefix("blockcrack_") {
            let (id, meta) = block(rest);
            self.spawn_block_crack(world, id, meta, pos, motion);
        } else {
            let (id, meta) = block(name.strip_prefix("blockdust_")?);
            self.spawn_block_dust(world, id, meta, pos, motion);
        }
        Some(Layer::Digging)
    }

    /// `addEffect(new EntityCrit2FX(world, entity, name, multiplier))`:
    /// the first burst comes at once, the other two on the next ticks.
    pub fn add_crit_emitter(
        &mut self,
        ctx: &mut SpawnCtx<'_>,
        entity_id: i32,
        target: CritTarget,
        name: &'static str,
        multiplier: f32,
    ) {
        let at = [
            target.pos_x,
            target.min_y + (target.height / 2.0) as f64,
            target.pos_z,
        ];
        // EntityFX(World, x, y, z, motion…): the entity's own motion, which
        // only changes how the emitter would move; it never does.
        let FxBase { e, .. } = fx_moving(&mut self.rand, at, [0.0; 3]);
        let mut emitter = CritEmitter {
            entity_id,
            target,
            rand: e.rand,
            name,
            multiplier,
            current_life: 0,
            is_dead: false,
        };
        for s in emitter.burst() {
            self.spawn(ctx, s.name, s.pos, s.motion);
        }
        add_to(&mut self.emitters, emitter);
    }

    /// `func_147215_a` (`addBlockDestroyEffects`): 64 fragments of a broken
    /// block, unless CheatBreaker hides them.
    pub fn add_block_destroy_effects(
        &mut self,
        world: &ClientWorld,
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: u8,
    ) {
        if !self.cb.shows_block_breaking() {
            return;
        }
        let Some(def) = block_by_id(id).filter(|_| id != 0) else {
            return;
        };
        let color = world.color_multiplier(def, meta, x, y, z);
        let n = 4;
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    let px = x as f64 + (i as f64 + 0.5) / n as f64;
                    let py = y as f64 + (j as f64 + 0.5) / n as f64;
                    let pz = z as f64 + (k as f64 + 0.5) / n as f64;
                    let fx = DiggingFx::new(
                        &mut self.rand,
                        px,
                        py,
                        pz,
                        px - x as f64 - 0.5,
                        py - y as f64 - 0.5,
                        pz - z as f64 - 0.5,
                        def,
                        meta,
                    )
                    .apply_colour_multiplier(color);
                    self.add(fx);
                }
            }
        }
    }

    /// `addBlockHitEffects`: one fragment from the face being hit, unless
    /// CheatBreaker hides them.
    pub fn add_block_hit_effects(&mut self, world: &ClientWorld, x: i32, y: i32, z: i32, side: u8) {
        if !self.cb.shows_block_breaking() {
            return;
        }
        let Some(def) = world.def(x, y, z) else {
            return;
        };
        let b = shape::bounds_after_ray_trace(world, x, y, z);
        let pad = 0.1f32;
        let p2 = (pad * 2.0) as f64;
        let mut px = x as f64 + self.rand.next_double() * (b[3] - b[0] - p2) + pad as f64 + b[0];
        let mut py = y as f64 + self.rand.next_double() * (b[4] - b[1] - p2) + pad as f64 + b[1];
        let mut pz = z as f64 + self.rand.next_double() * (b[5] - b[2] - p2) + pad as f64 + b[2];
        match side {
            0 => py = y as f64 + b[1] - pad as f64,
            1 => py = y as f64 + b[4] + pad as f64,
            2 => pz = z as f64 + b[2] - pad as f64,
            3 => pz = z as f64 + b[5] + pad as f64,
            4 => px = x as f64 + b[0] - pad as f64,
            5 => px = x as f64 + b[3] + pad as f64,
            _ => {}
        }
        let meta = world.metadata(x, y, z);
        let color = world.color_multiplier(def, meta, x, y, z);
        let fx = DiggingFx::new(&mut self.rand, px, py, pz, 0.0, 0.0, 0.0, def, meta)
            .apply_colour_multiplier(color)
            .multiply_velocity(0.2)
            .multiply_scale(0.6);
        self.add(fx);
    }

    /// `World.spawnParticle("blockcrack_<id>_<meta>", …)`: the fragments a
    /// sprinting entity kicks up.
    pub fn spawn_block_crack(
        &mut self,
        world: &ClientWorld,
        id: u16,
        meta: u8,
        pos: [f64; 3],
        motion: [f64; 3],
    ) {
        let Some(def) = block_by_id(id).filter(|_| id != 0) else {
            return;
        };
        let (x, y, z) = (
            MathHelper::floor_double(pos[0]),
            MathHelper::floor_double(pos[1]),
            MathHelper::floor_double(pos[2]),
        );
        // RenderGlobal.doSpawnParticle: applyRenderColor(meta).
        let color = world.color_multiplier(def, meta, x, y, z);
        let fx = DiggingFx::new(
            &mut self.rand,
            pos[0],
            pos[1],
            pos[2],
            motion[0],
            motion[1],
            motion[2],
            def,
            meta,
        )
        .apply_colour_multiplier(color);
        self.add(fx);
    }

    /// `World.spawnParticle("blockdust_<id>_<meta>", …)`
    /// (`EntityBlockDustFX`): fragments like `blockcrack_`, which keep the
    /// motion they were given instead of a random one (the dust of a hard
    /// landing, `playAuxSFX(2006)`).
    pub fn spawn_block_dust(
        &mut self,
        world: &ClientWorld,
        id: u16,
        meta: u8,
        pos: [f64; 3],
        motion: [f64; 3],
    ) {
        let Some(def) = block_by_id(id).filter(|_| id != 0) else {
            return;
        };
        let (x, y, z) = (
            MathHelper::floor_double(pos[0]),
            MathHelper::floor_double(pos[1]),
            MathHelper::floor_double(pos[2]),
        );
        let color = world.color_multiplier(def, meta, x, y, z);
        let mut fx = DiggingFx::new(
            &mut self.rand,
            pos[0],
            pos[1],
            pos[2],
            motion[0],
            motion[1],
            motion[2],
            def,
            meta,
        )
        .apply_colour_multiplier(color);
        fx.e.motion_x = motion[0];
        fx.e.motion_y = motion[1];
        fx.e.motion_z = motion[2];
        self.add(fx);
    }

    /// `updateEffects`: the four layers in turn. What a particle spawns as
    /// it updates (lava's smoke, a landing drop's splash) goes through
    /// [`EffectRenderer::spawn`] and, joining the end of the layer being
    /// updated, is updated in the same pass; the sparks the critical-hit
    /// emitters of the last layer throw join the first, which is done.
    pub fn update(&mut self, ctx: &mut SpawnCtx<'_>) {
        let mut i = 0;
        while i < self.misc.len() {
            if let Some(s) = self.misc[i].on_update(ctx.world, &mut self.rand, ctx.players) {
                self.spawn(ctx, s.name, s.pos, s.motion);
            }
            i += 1;
        }
        self.misc.retain(|fx| !fx.e.is_dead);
        for fx in &mut self.digging {
            fx.on_update(ctx.world);
        }
        self.digging.retain(|fx| !fx.e.is_dead);
        for fx in &mut self.items {
            fx.on_update(ctx.world);
        }
        self.items.retain(|fx| !fx.e.is_dead);
        let mut emitters = std::mem::take(&mut self.emitters);
        for emitter in &mut emitters {
            for s in emitter.burst() {
                self.spawn(ctx, s.name, s.pos, s.motion);
            }
        }
        emitters.retain(|e| !e.is_dead);
        self.emitters = emitters;
    }

    /// `clearEffects`
    pub fn clear(&mut self) {
        self.misc.clear();
        self.digging.clear();
        self.items.clear();
        self.emitters.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    /// `updateEffects` with the camera at `camera` and every particle
    /// shown.
    fn update_at(fx: &mut EffectRenderer, w: &ClientWorld, camera: [f64; 3]) {
        update_near(fx, w, camera, &[]);
    }

    /// `updateEffects` with these players in the world.
    fn update_near(
        fx: &mut EffectRenderer,
        w: &ClientWorld,
        camera: [f64; 3],
        players: &[NearPlayer],
    ) {
        let mut rand = JavaRandom::new(1);
        let mut ctx = SpawnCtx {
            world: w,
            camera,
            setting: 0,
            fx: FxSettings::default(),
            rand: &mut rand,
            players,
        };
        fx.update(&mut ctx);
    }

    fn update(fx: &mut EffectRenderer, w: &ClientWorld) {
        update_at(fx, w, [0.0; 3]);
    }

    fn spawn_with(
        fx: &mut EffectRenderer,
        w: &ClientWorld,
        settings: FxSettings,
        name: &str,
        pos: [f64; 3],
        motion: [f64; 3],
    ) -> bool {
        let mut rand = JavaRandom::new(1);
        let mut ctx = SpawnCtx {
            world: w,
            camera: pos,
            setting: 0,
            fx: settings,
            rand: &mut rand,
            players: &[],
        };
        fx.spawn(&mut ctx, name, pos, motion)
    }

    fn spawn(
        fx: &mut EffectRenderer,
        w: &ClientWorld,
        name: &str,
        pos: [f64; 3],
        motion: [f64; 3],
    ) -> bool {
        spawn_with(fx, w, FxSettings::default(), name, pos, motion)
    }

    fn stone_floor() -> ClientWorld {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        c.set_block(8, 63, 8, 1, 0, &VanillaBlocks);
        w.insert(c);
        w
    }

    #[test]
    fn breaking_a_block_throws_sixty_four_fragments_that_expire() {
        let w = stone_floor();
        let mut fx = EffectRenderer::default();
        fx.add_block_destroy_effects(&w, 8, 64, 8, 1, 0);
        assert_eq!(fx.digging.len(), 64);
        assert!(fx.digging.iter().all(|p| p.color == [0.6; 3]));
        // maxAge is at most 4 / 0.1 = 40 ticks.
        for _ in 0..42 {
            update(&mut fx, &w);
        }
        assert!(fx.digging.is_empty());
    }

    #[test]
    fn rain_splashes_are_tiny_drops_that_soon_vanish() {
        let w = stone_floor();
        let mut fx = EffectRenderer::default();
        for _ in 0..50 {
            fx.add_rain(8.5, 64.1, 8.5);
        }
        assert!(
            fx.misc
                .iter()
                .all(|p| (19..23).contains(&p.texture_index) && p.e.width == 0.01)
        );
        assert!(fx.misc.iter().all(|p| (0.1..0.3).contains(&p.e.motion_y)));
        // maxAge is at most 8 / 0.2 = 40 ticks.
        for _ in 0..42 {
            update(&mut fx, &w);
        }
        assert!(fx.misc.is_empty());
    }

    #[test]
    fn rain_drops_die_inside_water() {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        let water = mc_world::block::block_by_name("water").unwrap().id;
        c.set_block(8, 63, 8, water as u32, 0, &VanillaBlocks);
        w.insert(c);
        let mut fx = EffectRenderer::default();
        // Below the surface of still water (8/9 of the block).
        fx.add_rain(8.5, 63.5, 8.5);
        update(&mut fx, &w);
        assert!(fx.misc.is_empty());
    }

    #[test]
    fn smoke_darkens_through_its_tiles_and_fades_in() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        fx.add_smoke([0.5, 300.0, 0.5], [0.0; 3]);
        let p = &fx.misc[0];
        assert!(p.color[0] < 0.3 && p.color[0] == p.color[2]);
        assert_eq!(p.render_scale(0.0), 0.0, "drawn at no size before it ages");
        let max_age = p.max_age;
        let mut last = i32::MAX;
        for _ in 0..max_age {
            update(&mut fx, &w);
            let p = &fx.misc[0];
            assert!(p.texture_index <= last);
            last = p.texture_index;
        }
        update(&mut fx, &w);
        assert!(fx.misc.is_empty());
    }

    #[test]
    fn hit_fragments_are_smaller_and_slower() {
        let w = stone_floor();
        let mut fx = EffectRenderer::default();
        fx.add_block_hit_effects(&w, 8, 63, 8, 1);
        let p = &fx.digging[0];
        assert!(
            (p.e.pos_y - (64.0 + 0.1f32 as f64)).abs() < 1e-6,
            "above the top face"
        );
        assert!(p.e.width < 0.13);
    }

    #[test]
    fn particles_show_only_near_the_camera_and_as_the_options_allow() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        assert!(spawn(&mut fx, &w, "flame", at, [0.0; 3]));
        let mut rand = JavaRandom::new(1);
        let mut far = SpawnCtx {
            world: &w,
            camera: [0.5, 100.0, 17.0],
            setting: 0,
            fx: FxSettings::default(),
            rand: &mut rand,
            players: &[],
        };
        assert!(!fx.spawn(&mut far, "flame", at, [0.0; 3]), "16.5 away");
        assert!(
            fx.spawn(&mut far, "crit", at, [0.0; 3]),
            "crits show from further"
        );
        far.setting = 2;
        far.camera = at;
        assert!(!fx.spawn(&mut far, "flame", at, [0.0; 3]), "minimal");
        let off = FxSettings {
            flame: false,
            smoke: false,
            redstone: false,
            portal: false,
            dripping: false,
            void: false,
            water: false,
            potion: false,
            explosion: false,
        };
        for name in [
            "flame",
            "smoke",
            "largesmoke",
            "reddust",
            "portal",
            "dripWater",
            "dripLava",
            "depthsuspend",
            "suspended",
            "mobSpell",
            "mobSpellAmbient",
            "spell",
            "instantSpell",
            "witchMagic",
            "explode",
        ] {
            assert!(!spawn_with(&mut fx, &w, off, name, at, [0.0; 3]), "{name}");
        }
        // The ones OptiFine has no switch for.
        for name in ["townaura", "enchantmenttable", "lava", "splash"] {
            assert!(spawn_with(&mut fx, &w, off, name, at, [0.0; 3]), "{name}");
        }
        for name in ["footstep", "hugeexplosion", "iconcrack_9999", "iconcrack_x"] {
            assert!(!spawn(&mut fx, &w, name, at, [0.0; 3]), "{name}");
        }
        assert_eq!(fx.misc.len(), 6);
    }

    #[test]
    fn crits_fly_out_and_magic_ones_are_blue() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        spawn(&mut fx, &w, "crit", at, [1.0, 0.2, 0.0]);
        spawn(&mut fx, &w, "magicCrit", at, [1.0, 0.2, 0.0]);
        let crit = &fx.misc[0];
        assert_eq!(
            (crit.kind, crit.texture_index, crit.age),
            (MiscKind::Crit, 65, 1)
        );
        // Updated once as it is made: moved along 0.4 of the motion given.
        assert!(crit.e.pos_x > 0.8 && crit.e.pos_x < 1.0, "{}", crit.e.pos_x);
        assert!(crit.color[0] >= 0.6 && crit.color[2] < crit.color[0]);
        assert!((4..=10).contains(&crit.max_age), "6 / (0.6..1.4)");
        let magic = &fx.misc[1];
        assert_eq!(magic.texture_index, 66);
        assert!(magic.color[2] > magic.color[1] && magic.color[1] > magic.color[0]);
        assert_eq!(magic.render_scale(-1.0), 0.0, "fades in like smoke");
    }

    #[test]
    fn a_critical_hit_bursts_for_three_ticks_from_the_middle_of_the_entity() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let target = CritTarget {
            pos_x: 0.5,
            pos_z: 0.5,
            min_y: 100.0,
            width: 0.6,
            height: 1.8,
        };
        let mut rand = JavaRandom::new(1);
        let mut ctx = SpawnCtx {
            world: &w,
            camera: [0.5, 100.0, 0.5],
            setting: 0,
            fx: FxSettings::default(),
            rand: &mut rand,
            players: &[],
        };
        fx.add_crit_emitter(&mut ctx, 7, target, "crit", 1.0);
        let first = fx.misc.len();
        // Points inside the unit ball out of 16 tries: about half.
        assert!((2..=16).contains(&first), "{first}");
        assert!(fx.misc.iter().all(|p| p.kind == MiscKind::Crit));
        assert_eq!(fx.emitters.len(), 1);
        update(&mut fx, &w);
        update(&mut fx, &w);
        assert!(fx.emitters.is_empty(), "three bursts in all");
        assert!(fx.misc.len() > first);
        // A bigger multiplier, more sparks.
        let mut more = EffectRenderer::default();
        more.add_crit_emitter(&mut ctx, 7, target, "magicCrit", 10.0);
        assert!(more.misc.len() > 30);
        assert!(more.misc.iter().all(|p| p.texture_index == 66));
    }

    #[test]
    fn potion_swirls_take_their_colour_and_cycle_their_tiles() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        assert!(spawn(&mut fx, &w, "mobSpell", at, [0.2, 0.4, 0.6]));
        assert!(spawn(&mut fx, &w, "mobSpellAmbient", at, [0.2, 0.4, 0.6]));
        assert!(spawn(&mut fx, &w, "instantSpell", at, [0.1, 0.2, 0.1]));
        let p = &fx.misc[0];
        assert_eq!(p.color, [0.2, 0.4, 0.6]);
        assert_eq!((p.texture_index, p.alpha), (0, 1.0), "tile 0 at first");
        assert!(p.e.motion_x.abs() < 0.02, "no sideways push of its own");
        assert_eq!(fx.misc[1].alpha, 0.15, "ambient swirls are faint");
        update(&mut fx, &w);
        assert!((128..=135).contains(&fx.misc[0].texture_index));
        assert!((144..=151).contains(&fx.misc[2].texture_index));
        // CheatBreaker's module can hide or fade them.
        fx.cb.enabled = true;
        fx.cb.active_effect = false;
        fx.cb.normal_splash_opacity = 50.0;
        assert!(!spawn(&mut fx, &w, "mobSpell", at, [0.2, 0.4, 0.6]));
        assert!(spawn(&mut fx, &w, "spell", at, [0.0; 3]));
        assert_eq!(fx.misc.last().unwrap().alpha, 0.5);
    }

    #[test]
    fn items_crumble_into_fragments_of_their_icon() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        let potion = item_by_name("potion").unwrap();
        let name = format!("iconcrack_{}_16421", potion.id);
        assert!(spawn(&mut fx, &w, &name, at, [0.0, 0.2, 0.0]));
        assert!(spawn(&mut fx, &w, "snowballpoof", at, [0.0; 3]));
        assert!(spawn(&mut fx, &w, "slime", at, [0.0; 3]));
        assert!(fx.misc.is_empty());
        let names: Vec<_> = fx.items.iter().map(|p| (p.item.name, p.damage)).collect();
        assert_eq!(
            names,
            [("potion", 16421), ("snowball", 0), ("slime_ball", 0)]
        );
        let glass = &fx.items[0];
        assert!(glass.e.motion_y > 0.1, "thrown up");
        let max_age = fx.items.iter().map(|p| p.max_age).max().unwrap();
        for _ in 0..=max_age {
            update(&mut fx, &w);
        }
        assert!(fx.items.is_empty());
    }

    #[test]
    fn death_puffs_rise_and_clouds_sink_to_a_player() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        spawn(&mut fx, &w, "explode", at, [0.0; 3]);
        spawn(&mut fx, &w, "cloud", [0.5, 101.0, 0.5], [0.0; 3]);
        let puff = &fx.misc[0];
        assert!(puff.scale >= 1.0 && puff.scale <= 7.0);
        assert!(puff.color[0] >= 0.7);
        let player = NearPlayer {
            pos: [0.5, 100.5, 0.5],
            min_y: 100.0,
            motion_y: 0.0,
        };
        let cloud_y = fx.misc[1].e.pos_y;
        update_near(&mut fx, &w, at, &[player]);
        assert!((0..=7).contains(&fx.misc[0].texture_index));
        assert!(fx.misc[1].e.pos_y < cloud_y - 0.15, "pulled down");
    }

    #[test]
    fn hearts_and_notes() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        spawn(&mut fx, &w, "heart", at, [5.0, 5.0, 5.0]);
        spawn(&mut fx, &w, "angryVillager", at, [0.0; 3]);
        spawn(&mut fx, &w, "note", at, [0.0, 0.0, 0.0]);
        let heart = &fx.misc[0];
        assert_eq!((heart.texture_index, heart.max_age), (80, 16));
        assert!(heart.e.motion_y > 0.09 && heart.e.motion_x.abs() < 0.01);
        assert_eq!(fx.misc[1].texture_index, 81);
        assert!(fx.misc[1].e.pos_y > 100.4);
        let note = &fx.misc[2];
        assert_eq!((note.texture_index, note.max_age), (64, 6));
        // Pitch 0: sin(0), sin(120°), sin(240°).
        assert!((note.color[0] - 0.35).abs() < 1e-6);
        assert!(note.color[1] > 0.9 && note.color[2] < 0.0);
    }

    #[test]
    fn a_flame_lights_itself_as_it_burns_down_and_shrinks() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        spawn(&mut fx, &w, "flame", [0.5, 100.0, 0.5], [0.0; 3]);
        let p = &fx.misc[0];
        assert_eq!((p.kind, p.texture_index), (MiscKind::Flame, 48));
        assert!(p.e.no_clip);
        assert!((12..=44).contains(&p.max_age), "8 / (0.2..1) + 4");
        // It barely moves: a hundredth of the usual push.
        let speed = p.e.motion_x.abs() + p.e.motion_y.abs() + p.e.motion_z.abs();
        assert!(speed < 0.01);
        // In the dark (an unloaded chunk) it starts unlit, then glows.
        assert_eq!(p.brightness(&w, 0.0), (0.0, 0.0));
        let full = p.render_scale(0.0);
        let max_age = p.max_age;
        for _ in 0..max_age / 2 {
            update(&mut fx, &w);
        }
        let p = &fx.misc[0];
        let (block, sky) = p.brightness(&w, 0.0);
        assert!(block > 6.0 && block < 9.0 && sky == 0.0, "{block}");
        assert!(p.render_scale(0.0) < full);
        for _ in 0..max_age {
            update(&mut fx, &w);
        }
        assert!(fx.misc.is_empty());
    }

    #[test]
    fn a_lava_spark_leaps_glows_and_trails_smoke() {
        let w = stone_floor();
        let mut fx = EffectRenderer::default();
        let at = [8.5, 64.0, 8.5];
        spawn(&mut fx, &w, "lava", at, [0.0; 3]);
        let p = &fx.misc[0];
        assert_eq!((p.kind, p.texture_index), (MiscKind::Lava, 49));
        assert!((0.05..0.45).contains(&p.e.motion_y), "leaps up");
        assert_eq!(p.brightness(&w, 0.0).0, 15.0, "full block light");
        // The first update almost always trails smoke (the chance is
        // 1 - age / maxAge), which is updated in the same pass.
        let mut smoked = false;
        for _ in 0..20 {
            let mut fx = EffectRenderer::default();
            spawn(&mut fx, &w, "lava", at, [0.0; 3]);
            update_at(&mut fx, &w, at);
            if let Some(s) = fx.misc.iter().find(|p| p.kind == MiscKind::Smoke) {
                assert_eq!(s.age, 1, "updated in the same pass");
                smoked = true;
            }
        }
        assert!(smoked);
        // It falls back onto the stone and burns out.
        for _ in 0..90 {
            update_at(&mut fx, &w, at);
        }
        assert!(!fx.misc.iter().any(|p| p.kind == MiscKind::Lava));
    }

    #[test]
    fn redstone_dust_takes_its_colour_and_black_means_red() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        spawn(&mut fx, &w, "reddust", at, [0.0; 3]);
        let [r, g, b] = fx.misc[0].color;
        assert!((0.48..=1.0).contains(&r) && g == 0.0 && b == 0.0);
        spawn(&mut fx, &w, "reddust", at, [0.0, 1.0, 0.0]);
        let [r, g, _] = fx.misc[1].color;
        assert!(r > 0.4 && g > 0.4, "a red of 0 becomes 1");
        assert_eq!(fx.misc[0].render_scale(0.0), 0.0, "grows in like smoke");
    }

    #[test]
    fn portal_specks_return_to_where_they_were_spawned() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 100.0, 0.5];
        spawn(&mut fx, &w, "portal", at, [1.0, 0.0, 0.0]);
        let p = &fx.misc[0];
        assert!(p.e.no_clip && (40..50).contains(&p.max_age));
        assert!(p.color[2] > p.color[0] && p.color[0] > p.color[1], "purple");
        update(&mut fx, &w);
        let p = &fx.misc[0];
        // At age 0: the full motion out, a block up.
        assert_eq!(p.e.pos_x, 1.5);
        assert_eq!(p.e.pos_y, 101.0);
        let max_age = p.max_age;
        for _ in 1..max_age {
            update(&mut fx, &w);
        }
        let p = &fx.misc[0];
        assert!((p.e.pos_x - 0.5).abs() < 0.1 && (p.e.pos_y - 100.0).abs() < 0.1);
        assert!(p.brightness(&w, 0.0).1 > 10.0, "brightened as it arrived");
        update(&mut fx, &w);
        update(&mut fx, &w);
        assert!(fx.misc.is_empty());
    }

    #[test]
    fn enchanting_glyphs_fly_to_the_table() {
        let w = ClientWorld::new();
        let mut fx = EffectRenderer::default();
        let at = [0.5, 102.0, 0.5];
        spawn(&mut fx, &w, "enchantmenttable", at, [2.0, -1.5, 0.0]);
        let p = &fx.misc[0];
        assert!((225..=250).contains(&p.texture_index), "a glyph");
        update(&mut fx, &w);
        assert_eq!(fx.misc[0].e.pos_x, 2.5, "starts at the bookshelf");
        let max_age = fx.misc[0].max_age;
        for _ in 1..max_age {
            update(&mut fx, &w);
        }
        let p = &fx.misc[0];
        assert!((p.e.pos_x - 0.5).abs() < 0.1);
        assert!(p.e.pos_y < 101.5, "sinks at the end");
    }

    #[test]
    fn a_water_drop_hangs_falls_and_splashes() {
        let w = stone_floor();
        let mut fx = EffectRenderer::default();
        let at = [8.5, 66.0, 8.5];
        spawn(&mut fx, &w, "dripWater", at, [0.0; 3]);
        let p = &fx.misc[0];
        assert_eq!(
            (p.kind, p.texture_index, p.bob_timer),
            (MiscKind::DripWater, 113, 40)
        );
        for _ in 0..40 {
            update_at(&mut fx, &w, at);
        }
        let p = &fx.misc[0];
        assert!((p.e.pos_y - 66.0).abs() < 0.06, "hangs for 40 ticks");
        assert_eq!(p.color, [0.2, 0.3, 1.0]);
        let mut splashed = false;
        for _ in 0..40 {
            update_at(&mut fx, &w, at);
            splashed |= fx.misc.iter().any(|p| p.kind == MiscKind::Splash);
        }
        assert!(!fx.misc.iter().any(|p| p.kind == MiscKind::DripWater));
        assert!(splashed, "a splash where it landed");
    }

    #[test]
    fn a_lava_drop_glows_and_spreads_where_it_lands() {
        let w = stone_floor();
        let mut fx = EffectRenderer::default();
        let at = [8.5, 65.0, 8.5];
        spawn(&mut fx, &w, "dripLava", at, [0.0; 3]);
        assert_eq!(fx.misc[0].brightness(&w, 0.0), (257.0 / 16.0, 0.0));
        for _ in 0..60 {
            update_at(&mut fx, &w, at);
        }
        let p = &fx.misc[0];
        assert!(p.e.on_ground);
        assert_eq!(p.texture_index, 114, "a puddle");
        assert_eq!(p.color[0], 1.0);
        assert!(p.color[1] < 0.5, "cooled from yellow");
    }

    #[test]
    fn bubbles_rise_and_pop_at_the_surface() {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        let water = mc_world::block::block_by_name("water").unwrap().id;
        for y in 60..64 {
            c.set_block(8, y, 8, water as u32, 0, &VanillaBlocks);
        }
        w.insert(c);
        let mut fx = EffectRenderer::default();
        let at = [8.5, 61.0, 8.5];
        spawn(&mut fx, &w, "bubble", at, [0.0, -0.5, 0.0]);
        let p = &fx.misc[0];
        assert_eq!(
            (p.kind, p.texture_index, p.e.width),
            (MiscKind::Bubble, 32, 0.02)
        );
        // A fifth of the plunge, give or take 0.02.
        assert!((p.e.motion_y + 0.1).abs() <= 0.02 + 1e-6);
        let max_age = p.max_age;
        let mut highest = f64::MIN;
        for _ in 0..max_age + 1 {
            update_at(&mut fx, &w, at);
            if let Some(p) = fx.misc.first() {
                highest = highest.max(p.e.pos_y);
            }
        }
        assert!(fx.misc.is_empty(), "gone by its age");
        assert!(highest < 64.0, "never above the water");
        // In the air it pops at once.
        spawn(&mut fx, &w, "bubble", [8.5, 66.0, 8.5], [0.0; 3]);
        update_at(&mut fx, &w, at);
        assert!(fx.misc.is_empty());
    }

    #[test]
    fn motes_in_water_die_out_of_it() {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        let water = mc_world::block::block_by_name("water").unwrap().id;
        c.set_block(8, 63, 8, water as u32, 0, &VanillaBlocks);
        w.insert(c);
        let mut fx = EffectRenderer::default();
        spawn(&mut fx, &w, "suspended", [8.5, 63.6, 8.5], [0.0; 3]);
        spawn(&mut fx, &w, "suspended", [8.5, 65.0, 8.5], [0.0; 3]);
        let p = &fx.misc[0];
        assert_eq!(p.e.pos_y, 63.6 - 0.125, "an eighth below");
        assert_eq!(p.color, [0.4, 0.4, 0.7]);
        update_at(&mut fx, &w, [8.5, 64.0, 8.5]);
        assert_eq!(fx.misc.len(), 1, "the one in the air died");
        let y = fx.misc[0].e.pos_y;
        assert!((y - (63.6 - 0.125)).abs() < 1e-9, "and they stay put");
    }

    #[test]
    fn void_dust_drifts_slowly_through_blocks() {
        let w = stone_floor();
        let mut fx = EffectRenderer::default();
        let at = [8.5, 63.5, 8.5];
        spawn(&mut fx, &w, "depthsuspend", at, [0.0; 3]);
        let p = &fx.misc[0];
        assert!(p.e.no_clip && p.color[0] >= 0.2 && p.color[0] < 0.3);
        assert!(p.e.motion_y.abs() < 0.01);
        assert!((20..=100).contains(&p.max_age));
        update_at(&mut fx, &w, at);
        assert_eq!(fx.misc.len(), 1, "inside the stone, still there");
    }
}
