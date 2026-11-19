//! `ChunkProviderGenerate.populate`: lakes, dungeons, the biome
//! decorators (ores, trees, plants, springs) and the snow/ice pass.
//!
//! Structures (`mapFeaturesEnabled`: mineshafts, villages, strongholds,
//! temples) and the animal spawning that follows `decorate` are not
//! ported; the latter only draws from the random after every block has
//! been placed.

mod decorator;
pub mod features;
pub mod ids;
mod loot;
pub mod trees;
pub mod world;

pub use decorator::{PopulateState, flower};
pub use world::{ChunkSource, GenWorld, PendingTick};

use ids::*;
use mc_core::JavaRandom;

/// The chunk-population random: `setSeed(seed)`, two odd longs, then
/// `setSeed(cx * a + cz * b ^ seed)`.
pub fn population_random(seed: i64, cx: i32, cz: i32) -> JavaRandom {
    let mut r = JavaRandom::new(seed);
    let a = r.next_long() / 2 * 2 + 1;
    let b = r.next_long() / 2 * 2 + 1;
    r.set_seed(
        (cx as i64)
            .wrapping_mul(a)
            .wrapping_add((cz as i64).wrapping_mul(b))
            ^ seed,
    );
    r
}

/// Populates chunk (`cx`, `cz`); the features spill into the +x/+z
/// neighbours, which the world's [`ChunkSource`] must provide.
pub fn populate<S: ChunkSource>(
    w: &mut GenWorld<S>,
    state: &mut PopulateState,
    seed: i64,
    cx: i32,
    cz: i32,
) {
    w.fall_instantly = true;
    let k = cx * 16;
    let l = cz * 16;
    let biome = w.biome_id(k + 16, l + 16);
    let mut r = population_random(seed, cx, cz);

    if biome != 2 && biome != 17 && r.next_int_bounded(4) == 0 {
        let x = k + r.next_int_bounded(16) + 8;
        let y = r.next_int_bounded(256);
        let z = l + r.next_int_bounded(16) + 8;
        features::lake(w, &mut r, WATER, x, y, z);
    }
    if r.next_int_bounded(8) == 0 {
        let x = k + r.next_int_bounded(16) + 8;
        let n = r.next_int_bounded(248) + 8;
        let y = r.next_int_bounded(n);
        let z = l + r.next_int_bounded(16) + 8;
        if y < 63 || r.next_int_bounded(10) == 0 {
            features::lake(w, &mut r, LAVA, x, y, z);
        }
    }
    for _ in 0..8 {
        let x = k + r.next_int_bounded(16) + 8;
        let y = r.next_int_bounded(256);
        let z = l + r.next_int_bounded(16) + 8;
        features::dungeon(w, &mut r, x, y, z);
    }

    state.decorate(w, &mut r, biome, k, l);

    let (k, l) = (k + 8, l + 8);
    for x in 0..16 {
        for z in 0..16 {
            let h = w.precipitation_height(k + x, l + z);
            if w.freezable(k + x, h - 1, l + z) {
                w.set_block(k + x, h - 1, l + z, ICE, 0, world::SEND);
            }
            if w.can_snow_at(k + x, h, l + z) {
                w.set_block(k + x, h, l + z, SNOW_LAYER, 0, world::SEND);
            }
        }
    }
    w.fall_instantly = false;
}
