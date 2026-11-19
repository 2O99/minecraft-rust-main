//! `ChunkProviderGenerate` (`RandomLevelSource`): the overworld terrain
//! density field, biome surfaces, caves and ravines.
//!
//! Population (trees, ores, lakes, dungeons, snow) is not ported yet;
//! chunks are saved with `TerrainPopulated = 0` so vanilla decorates them
//! when it opens the world.

use super::ChunkBuffer;
use super::biome_class::{blocks::*, lookup};
use super::caves::{CarveTarget, carve};
use super::layer::{BiomeLayers, LayerWorldType, SPAWN_BIOMES, stored_biome_id};
use super::octaves::OctaveNoise;
use super::surface::{MesaBands, gen_terrain_blocks};
use crate::biome::{Biome, biome_or_default};
use crate::noise::PerlinNoise;
use mc_core::{JavaRandom, MathHelper};
use std::collections::HashMap;

/// The world types `ChunkProviderGenerate` serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverworldType {
    Default,
    Default11,
    LargeBiomes,
    Amplified,
}

impl OverworldType {
    fn layers(self) -> LayerWorldType {
        match self {
            OverworldType::Default => LayerWorldType::Default,
            OverworldType::Default11 => LayerWorldType::Default11,
            OverworldType::LargeBiomes => LayerWorldType::LargeBiomes,
            OverworldType::Amplified => LayerWorldType::Amplified,
        }
    }
}

/// Generator state for one overworld. Immutable after construction, so
/// chunks can be generated from several threads.
#[derive(Debug, Clone)]
pub struct OverworldGenerator {
    seed: i64,
    ty: OverworldType,
    pub layers: BiomeLayers,
    min_limit: OctaveNoise,
    max_limit: OctaveNoise,
    main: OctaveNoise,
    surface: PerlinNoise,
    depth: OctaveNoise,
    parabolic: [f32; 25],
    mesa: MesaBands,
}

impl OverworldGenerator {
    pub fn new(seed: i64, ty: OverworldType) -> Self {
        let mut rand = JavaRandom::new(seed);
        let min_limit = OctaveNoise::new(&mut rand, 16);
        let max_limit = OctaveNoise::new(&mut rand, 16);
        let main = OctaveNoise::new(&mut rand, 8);
        let surface = PerlinNoise::new(&mut rand, 4);
        let _scale = OctaveNoise::new(&mut rand, 10); // noiseGen5, unused
        let depth = OctaveNoise::new(&mut rand, 16);
        let mut parabolic = [0f32; 25];
        for i in -2i32..=2 {
            for j in -2i32..=2 {
                parabolic[(i + 2 + (j + 2) * 5) as usize] =
                    10.0 / MathHelper::sqrt_float((i * i + j * j) as f32 + 0.2);
            }
        }
        OverworldGenerator {
            seed,
            ty,
            layers: BiomeLayers::new(seed, ty.layers()),
            min_limit,
            max_limit,
            main,
            surface,
            depth,
            parabolic,
            mesa: MesaBands::new(seed),
        }
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    /// `func_147423_a`: the 5×33×5 density field at noise-cell origin
    /// (x, 0, z), given the 10×10 generation biomes around it.
    fn density(&self, x: i32, z: i32, biomes: &[&'static Biome]) -> Vec<f64> {
        let mut depth = Vec::new();
        let mut main = Vec::new();
        let mut min = Vec::new();
        let mut max = Vec::new();
        self.depth.generate_2d(&mut depth, x, z, 5, 5, 200.0, 200.0);
        self.main.generate(
            &mut main,
            x,
            0,
            z,
            5,
            33,
            5,
            8.555150000000001,
            4.277575000000001,
            8.555150000000001,
        );
        self.min_limit
            .generate(&mut min, x, 0, z, 5, 33, 5, 684.412, 684.412, 684.412);
        self.max_limit
            .generate(&mut max, x, 0, z, 5, 33, 5, 684.412, 684.412, 684.412);
        let mut out = vec![0.0; 825];
        let mut i3 = 0;
        let mut i2 = 0;
        for ix in 0..5 {
            for iz in 0..5 {
                let mut var_max = 0.0f32;
                let mut var_min = 0.0f32;
                let mut total = 0.0f32;
                let centre = biomes[ix + 2 + (iz + 2) * 10];
                for dx in -2i32..=2 {
                    for dz in -2i32..=2 {
                        let b = biomes[(ix as i32 + dx + 2 + (iz as i32 + dz + 2) * 10) as usize];
                        let mut lo = b.min_height;
                        let mut hi = b.max_height;
                        if self.ty == OverworldType::Amplified && lo > 0.0 {
                            lo = 1.0 + lo * 2.0;
                            hi = 1.0 + hi * 4.0;
                        }
                        let mut w = self.parabolic[(dx + 2 + (dz + 2) * 5) as usize] / (lo + 2.0);
                        if b.min_height > centre.min_height {
                            w /= 2.0;
                        }
                        var_max += hi * w;
                        var_min += lo * w;
                        total += w;
                    }
                }
                var_max /= total;
                var_min /= total;
                var_max = var_max * 0.9 + 0.1;
                var_min = (var_min * 4.0 - 1.0) / 8.0;
                let mut d = depth[i2] / 8000.0;
                if d < 0.0 {
                    d = -d * 0.3;
                }
                d = d * 3.0 - 2.0;
                if d < 0.0 {
                    d /= 2.0;
                    if d < -1.0 {
                        d = -1.0;
                    }
                    d /= 1.4;
                    d /= 2.0;
                } else {
                    if d > 1.0 {
                        d = 1.0;
                    }
                    d /= 8.0;
                }
                i2 += 1;
                let mut base = var_min as f64;
                let scale = var_max as f64;
                base += d * 0.2;
                base = base * 8.5 / 8.0;
                let mid = 8.5 + base * 4.0;
                for iy in 0..33 {
                    let mut falloff = (iy as f64 - mid) * 12.0 * 128.0 / 256.0 / scale;
                    if falloff < 0.0 {
                        falloff *= 4.0;
                    }
                    let a = min[i3] / 512.0;
                    let b = max[i3] / 512.0;
                    let t = (main[i3] / 10.0 + 1.0) / 2.0;
                    let mut v = if t < 0.0 {
                        a
                    } else if t > 1.0 {
                        b
                    } else {
                        a + (b - a) * t
                    } - falloff;
                    if iy > 29 {
                        let f = ((iy - 29) as f32 / 3.0) as f64;
                        v = v * (1.0 - f) + -10.0 * f;
                    }
                    out[i3] = v;
                    i3 += 1;
                }
            }
        }
        out
    }

    /// `func_147424_a`: stone, water and air from the density field.
    fn base_terrain(&self, cx: i32, cz: i32, buf: &mut ChunkBuffer) {
        let biomes_for_generation =
            self.layers
                .biomes_for_generation(cx * 4 - 2, cz * 4 - 2, 10, 10);
        let biomes: Vec<&'static Biome> = biomes_for_generation
            .iter()
            .map(|&v| lookup(v).unwrap_or_else(|| biome_or_default(0)))
            .collect();
        let field = self.density(cx * 4, cz * 4, &biomes);
        for x4 in 0..4 {
            let r0 = x4 * 5;
            let r1 = (x4 + 1) * 5;
            for z4 in 0..4 {
                let c00 = (r0 + z4) * 33;
                let c01 = (r0 + z4 + 1) * 33;
                let c10 = (r1 + z4) * 33;
                let c11 = (r1 + z4 + 1) * 33;
                for y8 in 0..32 {
                    let k = 0.125;
                    let mut a = field[c00 + y8];
                    let mut b = field[c01 + y8];
                    let mut c = field[c10 + y8];
                    let mut d = field[c11 + y8];
                    let da = (field[c00 + y8 + 1] - a) * k;
                    let db = (field[c01 + y8 + 1] - b) * k;
                    let dc = (field[c10 + y8 + 1] - c) * k;
                    let dd = (field[c11 + y8 + 1] - d) * k;
                    for yy in 0..8 {
                        let q = 0.25;
                        let mut e = a;
                        let mut f = b;
                        let de = (c - a) * q;
                        let df = (d - b) * q;
                        for xx in 0..4 {
                            let y = y8 * 8 + yy;
                            let mut idx = ((xx + x4 * 4) << 12 | (z4 * 4) << 8 | y) as isize - 256;
                            let step = (f - e) * q;
                            let mut v = e - step;
                            for _ in 0..4 {
                                idx += 256;
                                v += step;
                                buf.ids[idx as usize] = if v > 0.0 {
                                    STONE
                                } else if y < 63 {
                                    WATER
                                } else {
                                    AIR
                                };
                            }
                            e += de;
                            f += df;
                        }
                        a += da;
                        b += db;
                        c += dc;
                        d += dd;
                    }
                }
            }
        }
    }

    /// `provideChunk` without population: the blocks and the biome ids
    /// stored in the chunk.
    pub fn generate(&self, cx: i32, cz: i32) -> (ChunkBuffer, [u8; 256]) {
        let mut rand = JavaRandom::new(
            (cx as i64)
                .wrapping_mul(341_873_128_712)
                .wrapping_add((cz as i64).wrapping_mul(132_897_987_541)),
        );
        let mut buf = ChunkBuffer::new();
        self.base_terrain(cx, cz, &mut buf);
        let ids = self.layers.biomes_at(cx * 16, cz * 16, 16, 16);
        let biomes: Vec<&'static Biome> = ids
            .iter()
            .map(|&v| lookup(v).unwrap_or_else(|| biome_or_default(0)))
            .collect();
        // func_147422_a
        let mut stone = Vec::new();
        self.surface.grid(
            &mut stone,
            (cx * 16) as f64,
            (cz * 16) as f64,
            16,
            16,
            0.0625,
            0.0625,
            1.0,
            0.5,
        );
        // Each biome object's `topBlock` after its last column.
        let mut tops = [GRASS; 256];
        for i in 0..16 {
            for j in 0..16 {
                let b = biomes[j + i * 16];
                tops[b.id as usize] = gen_terrain_blocks(
                    b,
                    &self.mesa,
                    &mut rand,
                    &mut buf,
                    cx * 16 + i as i32,
                    cz * 16 + j as i32,
                    stone[j + i * 16],
                );
            }
        }
        let top = |x: usize, z: usize| tops[biomes[x + z * 16].id as usize];
        carve(
            self.seed,
            &mut CarveTarget {
                cx,
                cz,
                buf: &mut buf,
                top_block: &top,
            },
        );
        let mut stored = [0u8; 256];
        for (s, &v) in stored.iter_mut().zip(&ids) {
            *s = stored_biome_id(v);
        }
        (buf, stored)
    }

    /// `WorldServer.createSpawnPosition`: a spawn-biome position near the
    /// origin, then random steps until the top block is grass (at most
    /// 1000 tries). Y is `getAverageGroundLevel` (64).
    ///
    /// Vanilla tests the top block of populated chunks; population is not
    /// ported yet, so this tests the generated terrain (trees and snow
    /// cannot block a candidate here).
    pub fn find_spawn(&self) -> (i32, i32, i32) {
        let mut rand = JavaRandom::new(self.seed);
        let (mut x, mut z) = self
            .layers
            .find_biome_position(0, 0, 256, &SPAWN_BIOMES, &mut rand)
            .unwrap_or((0, 0));
        let mut cache: HashMap<(i32, i32), ChunkBuffer> = HashMap::new();
        let mut tries = 0;
        while self.top_block(&mut cache, x, z) != GRASS {
            x += rand.next_int_bounded(64) - rand.next_int_bounded(64);
            z += rand.next_int_bounded(64) - rand.next_int_bounded(64);
            tries += 1;
            if tries == 1000 {
                break;
            }
        }
        (x, 64, z)
    }

    /// `World.getTopBlock`: the block under the first air above y = 63.
    fn top_block(&self, cache: &mut HashMap<(i32, i32), ChunkBuffer>, x: i32, z: i32) -> u16 {
        let buf = cache
            .entry((x >> 4, z >> 4))
            .or_insert_with(|| self.generate(x >> 4, z >> 4).0);
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let mut y = 63;
        while y + 1 < 256 && buf.ids[ChunkBuffer::index(lx, y + 1, lz)] != AIR {
            y += 1;
        }
        buf.ids[ChunkBuffer::index(lx, y, lz)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_is_on_grass_in_a_spawn_biome() {
        let g = OverworldGenerator::new(12345, OverworldType::Default);
        let (x, y, z) = g.find_spawn();
        assert_eq!(y, 64);
        let mut cache = HashMap::new();
        assert_eq!(g.top_block(&mut cache, x, z), GRASS);
        assert!(x.abs() < 2048 && z.abs() < 2048);
    }

    #[test]
    fn generated_chunk_converts_to_a_lit_chunk() {
        let g = OverworldGenerator::new(1, OverworldType::Default);
        let (buf, biomes) = g.generate(0, 0);
        let c = buf.into_chunk(0, 0, biomes, &crate::section::DefaultBlockProperties);
        assert_eq!(c.block(0, 0, 0), BEDROCK as u32);
        assert!(c.height_value(8, 8) > 40);
        assert_eq!(c.biomes(), &biomes);
    }
}
