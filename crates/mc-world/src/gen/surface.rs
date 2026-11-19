//! Biome surface rules: `BiomeGenBase.func_150573_a` / `func_150560_b`
//! and the overrides in `BiomeGenHills`, `BiomeGenTaiga`,
//! `BiomeGenSavanna.Mutated`, `BiomeGenSwamp` and `BiomeGenMesa`.
//!
//! Like vanilla, the column written is `(z & 15, x & 15)` in the chunk's
//! `x << 12 | z << 8 | y` array: the generator passes swapped coordinates,
//! and this port keeps that so worlds match 1.7.10 block for block.

use super::ChunkBuffer;
use super::biome_class::{Surface, blocks::*, surface_of};
use crate::biome::Biome;
use crate::noise::PerlinNoise;
use mc_core::JavaRandom;

/// `BiomeGenMesa`'s per-world clay band data.
#[derive(Debug, Clone)]
pub struct MesaBands {
    bands: [u8; 64],
    /// `field_150625_aG`: band offset noise.
    offset: PerlinNoise,
    /// `field_150623_aE` / `field_150624_aF`: bryce pillar noises. Vanilla
    /// seeds them with the *previous* world's seed (0 in a fresh game).
    pillar: PerlinNoise,
    pillar_cap: PerlinNoise,
}

impl MesaBands {
    /// `func_150619_a(seed)` plus the pillar noises of a fresh game.
    pub fn new(seed: i64) -> Self {
        let mut r = JavaRandom::new(seed);
        let offset = PerlinNoise::new(&mut r, 1);
        let mut b = [16u8; 64];
        let mut i = 0i32;
        while i < 64 {
            i += r.next_int_bounded(5) + 1;
            if i < 64 {
                b[i as usize] = 1;
            }
            i += 1;
        }
        for color in [4u8, 12, 14] {
            let n = r.next_int_bounded(4) + 2;
            let extra = if color == 12 { 2 } else { 1 };
            for _ in 0..n {
                let len = r.next_int_bounded(3) + extra;
                let start = r.next_int_bounded(64);
                let mut k = 0;
                while start + k < 64 && k < len {
                    b[(start + k) as usize] = color;
                    k += 1;
                }
            }
        }
        let n = r.next_int_bounded(3) + 3;
        let mut pos = 0i32;
        for _ in 0..n {
            pos += r.next_int_bounded(16) + 4;
            // A single-block white band with optional light-grey edges.
            let k = 0;
            if pos + k < 64 {
                b[(pos + k) as usize] = 0;
                if pos + k > 1 && r.next_boolean() {
                    b[(pos + k - 1) as usize] = 8;
                }
                if pos + k < 63 && r.next_boolean() {
                    b[(pos + k + 1) as usize] = 8;
                }
            }
        }
        let mut z = JavaRandom::new(0);
        let pillar = PerlinNoise::new(&mut z, 4);
        let pillar_cap = PerlinNoise::new(&mut z, 1);
        MesaBands {
            bands: b,
            offset,
            pillar,
            pillar_cap,
        }
    }

    /// `func_150618_d(x, y, z)` — vanilla samples the offset noise at
    /// `(x, x)`.
    fn band(&self, x: i32, y: i32) -> u8 {
        let v = self.offset.sample(x as f64 / 512.0, x as f64 / 512.0) * 2.0;
        let v = (v + 0.5).floor() as i32;
        self.bands[(y + v + 64).rem_euclid(64) as usize]
    }
}

#[inline]
fn column(x: i32, z: i32) -> usize {
    ((((z & 15) * 16) + (x & 15)) as usize) * 256
}

/// `func_150573_a` for the biome object `b` at world (x, z). Returns the
/// object's `topBlock` field afterwards: `BiomeGenHills`, `BiomeGenTaiga`
/// and `BiomeGenSavanna.Mutated` overwrite it per column, and the cave
/// carver later reads whatever the last column left there.
pub fn gen_terrain_blocks(
    b: &Biome,
    mesa: &MesaBands,
    rand: &mut JavaRandom,
    buf: &mut ChunkBuffer,
    x: i32,
    z: i32,
    noise: f64,
) -> u16 {
    match surface_of(b) {
        Surface::Plain {
            top,
            top_meta,
            filler,
        } => {
            base(b, rand, buf, x, z, noise, top, top_meta, filler);
            top
        }
        Surface::Hills(variant) => {
            let (top, filler) = if (noise < -1.0 || noise > 2.0) && variant == 2 {
                (GRAVEL, GRAVEL)
            } else if noise > 1.0 && variant != 1 {
                (STONE, STONE)
            } else {
                (GRASS, DIRT)
            };
            base(b, rand, buf, x, z, noise, top, 0, filler);
            top
        }
        Surface::MegaTaiga => {
            let (top, meta) = if noise > 1.75 {
                (DIRT, 1)
            } else if noise > -0.95 {
                (DIRT, 2)
            } else {
                (GRASS, 0)
            };
            base(b, rand, buf, x, z, noise, top, meta, DIRT);
            top
        }
        Surface::SavannaMutated => {
            let (top, meta, filler) = if noise > 1.75 {
                (STONE, 0, STONE)
            } else if noise > -0.5 {
                (DIRT, 1, DIRT)
            } else {
                (GRASS, 0, DIRT)
            };
            base(b, rand, buf, x, z, noise, top, meta, filler);
            top
        }
        // BiomeGenSwamp's pool loop breaks at y=255 on the first (air)
        // block it sees, so it never changes anything; only the default
        // surface remains.
        Surface::Swamp => {
            base(b, rand, buf, x, z, noise, GRASS, 0, DIRT);
            GRASS
        }
        Surface::Mesa { bryce, forest } => {
            mesa_terrain(mesa, rand, buf, x, z, noise, bryce, forest);
            SAND
        }
    }
}

/// `func_150560_b`.
#[allow(clippy::too_many_arguments)]
fn base(
    b: &Biome,
    rand: &mut JavaRandom,
    buf: &mut ChunkBuffer,
    x: i32,
    z: i32,
    noise: f64,
    top_block: u16,
    top_block_meta: u8,
    filler_block: u16,
) {
    let mut top = top_block;
    let mut meta = top_block_meta;
    let mut filler = filler_block;
    let mut run = -1;
    let depth = (noise / 3.0 + 3.0 + rand.next_double() * 0.25) as i32;
    let col = column(x, z);
    for y in (0..256).rev() {
        let i = col + y as usize;
        if y <= rand.next_int_bounded(5) {
            buf.ids[i] = BEDROCK;
            continue;
        }
        let here = buf.ids[i];
        if here == AIR {
            run = -1;
            continue;
        }
        if here != STONE {
            continue;
        }
        if run == -1 {
            if depth <= 0 {
                top = AIR;
                meta = 0;
                filler = STONE;
            } else if (59..=64).contains(&y) {
                top = top_block;
                meta = top_block_meta;
                filler = filler_block;
            }
            if y < 63 && top == AIR {
                top = if b.temperature_at(x, y, z) < 0.15 {
                    ICE
                } else {
                    WATER
                };
                meta = 0;
            }
            run = depth;
            if y >= 62 {
                buf.ids[i] = top;
                buf.meta[i] = meta;
            } else if y < 56 - depth {
                top = AIR;
                filler = STONE;
                buf.ids[i] = GRAVEL;
            } else {
                buf.ids[i] = filler;
            }
        } else if run > 0 {
            run -= 1;
            buf.ids[i] = filler;
            if run == 0 && filler == SAND {
                run = rand.next_int_bounded(4) + (y - 63).max(0);
                filler = SANDSTONE;
            }
        }
    }
}

/// `BiomeGenMesa.func_150573_a`.
#[allow(clippy::too_many_arguments)]
fn mesa_terrain(
    m: &MesaBands,
    rand: &mut JavaRandom,
    buf: &mut ChunkBuffer,
    x: i32,
    z: i32,
    noise: f64,
    bryce: bool,
    forest: bool,
) {
    let mut pillar = 0.0f64;
    if bryce {
        let i = (x & -16) + (z & 15);
        let j = (z & -16) + (x & 15);
        let d = noise
            .abs()
            .min(m.pillar.sample(i as f64 * 0.25, j as f64 * 0.25));
        if d > 0.0 {
            let s = 0.001953125;
            let cap_noise = m.pillar_cap.sample(i as f64 * s, j as f64 * s).abs();
            pillar = d * d * 2.5;
            let cap = (cap_noise * 50.0).ceil() + 14.0;
            if pillar > cap {
                pillar = cap;
            }
            pillar += 64.0;
        }
    }
    let mut top = STAINED_HARDENED_CLAY;
    let mut filler = STAINED_HARDENED_CLAY;
    let depth = (noise / 3.0 + 3.0 + rand.next_double() * 0.25) as i32;
    let banded = (noise / 3.0 * std::f64::consts::PI).cos() > 0.0;
    let mut run = -1;
    let mut sandy = false;
    let col = column(x, z);
    let pillar_top = pillar as i32;
    for y in (0..256).rev() {
        let i = col + y as usize;
        if buf.ids[i] == AIR && y < pillar_top {
            buf.ids[i] = STONE;
        }
        if y <= rand.next_int_bounded(5) {
            buf.ids[i] = BEDROCK;
            continue;
        }
        let here = buf.ids[i];
        if here == AIR {
            run = -1;
            continue;
        }
        if here != STONE {
            continue;
        }
        if run == -1 {
            sandy = false;
            if depth <= 0 {
                top = AIR;
                filler = STONE;
            } else if (59..=64).contains(&y) {
                top = STAINED_HARDENED_CLAY;
                filler = STAINED_HARDENED_CLAY;
            }
            if y < 63 && top == AIR {
                top = WATER;
            }
            let _ = top; // vanilla computes but never places it
            run = depth + (y - 63).max(0);
            if y >= 62 {
                if forest && y > 86 + depth * 2 {
                    if banded {
                        buf.ids[i] = DIRT;
                        buf.meta[i] = 1;
                    } else {
                        buf.ids[i] = GRASS;
                    }
                } else if y > 66 + depth {
                    let mut color = 16;
                    if (64..=127).contains(&y) {
                        if !banded {
                            color = m.band(x, y);
                        }
                    } else {
                        color = 1;
                    }
                    if color < 16 {
                        buf.ids[i] = STAINED_HARDENED_CLAY;
                        buf.meta[i] = color;
                    } else {
                        buf.ids[i] = HARDENED_CLAY;
                    }
                } else {
                    buf.ids[i] = SAND;
                    buf.meta[i] = 1;
                    sandy = true;
                }
            } else {
                buf.ids[i] = filler;
                if filler == STAINED_HARDENED_CLAY {
                    buf.meta[i] = 1;
                }
            }
        } else if run > 0 {
            run -= 1;
            if sandy {
                buf.ids[i] = STAINED_HARDENED_CLAY;
                buf.meta[i] = 1;
            } else {
                let color = m.band(x, y);
                if color < 16 {
                    buf.ids[i] = STAINED_HARDENED_CLAY;
                    buf.meta[i] = color;
                } else {
                    buf.ids[i] = HARDENED_CLAY;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesa_bands_are_deterministic_and_valid() {
        let a = MesaBands::new(1234);
        let b = MesaBands::new(1234);
        assert_eq!(a.bands, b.bands);
        assert!(a.bands.iter().all(|&c| c <= 16));
        assert!(a.bands.contains(&16));
    }
}
