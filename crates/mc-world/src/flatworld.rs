//! A deterministic test world.
//!
//! This is **not** the vanilla terrain generator. It exists so the renderer has
//! something to draw before `net.minecraft.world.gen` is ported, and it is
//! marked as such in `docs/PROGRESS.md`.
//!
//! What it provides that a placeholder would not: real chunk-shaped block and
//! light data, with enough variety (grass, dirt, stone, water) to make culling,
//! per-face textures and lighting visible.

use crate::nibble::NibbleArray;
use crate::section::{DefaultBlockProperties, ExtendedBlockStorage, SECTION_VOLUME};

/// A flat world with a grass/dirt/stone column and a water lake.
///
/// Deterministic for a given seed-like layout: no randomness, so tests and
/// screenshots are reproducible.
#[derive(Debug, Clone)]
pub struct FlatWorld {
    /// Half-width in chunks; the world spans `-radius..=radius` in both axes.
    pub radius: i32,
    /// Water level.
    pub sea_level: i32,
}

impl FlatWorld {
    pub fn new(radius: i32) -> Self {
        // Must sit above `height_at`'s maximum (64 + 3 + 3 = 70) for the lake
        // to be visible; at 62 the terrain would always cover it.
        Self {
            radius,
            sea_level: 72,
        }
    }

    /// Ground height at a world column.
    ///
    /// A simple sinusoidal ridge so the surface is not perfectly flat, which
    /// would hide culling bugs.
    pub fn height_at(&self, x: i32, z: i32) -> i32 {
        let h = ((x as f32 * 0.15).sin() + (z as f32 * 0.15).sin()) * 3.0;
        64 + h as i32
    }

    /// Block id at world coordinates.
    pub fn block_at(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..256).contains(&y) {
            return 0;
        }
        let ground = self.height_at(x, z);

        if y < ground - 4 {
            return 1; // stone
        }
        if y < ground {
            return 3; // dirt
        }
        if y == ground {
            // A water lake in one quadrant, so translucency has something to
            // show once it is implemented.
            let in_lake = x > 8 && x < 40 && z > 8 && z < 40;
            if in_lake && y <= self.sea_level {
                return 9; // water
            }
            return 2; // grass
        }
        if y <= self.sea_level {
            let in_lake = x > 8 && x < 40 && z > 8 && z < 40;
            if in_lake {
                return 9; // water
            }
        }
        0 // air
    }

    /// Whether the column is within the generated region.
    pub fn contains(&self, x: i32, z: i32) -> bool {
        x >= -self.radius * 16
            && x < (self.radius + 1) * 16
            && z >= -self.radius * 16
            && z < (self.radius + 1) * 16
    }
}

/// A 16×256×16 column of the world, ready for meshing.
#[derive(Debug)]
pub struct Chunk {
    pub x: i32,
    pub z: i32,
    sections: [Option<ExtendedBlockStorage>; 16],
    block_light: [Option<NibbleArray>; 16],
    sky_light: [Option<NibbleArray>; 16],
}

impl Chunk {
    pub fn generate(world: &FlatWorld, cx: i32, cz: i32) -> Self {
        let mut sections: [Option<ExtendedBlockStorage>; 16] = Default::default();
        let mut block_light: [Option<NibbleArray>; 16] = Default::default();
        let mut sky_light: [Option<NibbleArray>; 16] = Default::default();
        let props = DefaultBlockProperties;

        for sy in 0..16usize {
            let base_y = sy * 16;
            let mut has_content = false;
            let mut section = ExtendedBlockStorage::new(base_y as i32, true);

            for ly in 0..16 {
                let y = base_y + ly;
                for lz in 0..16 {
                    for lx in 0..16 {
                        let wx = cx * 16 + lx as i32;
                        let wz = cz * 16 + lz as i32;
                        let id = world.block_at(wx, y as i32, wz);
                        if id != 0 {
                            has_content = true;
                        }
                        section.set_block_id(lx, ly, lz, id as u32, &props);
                    }
                }
            }

            if has_content {
                sections[sy] = Some(section);
                // Full sky light above the surface, zero below it.
                let mut sky = NibbleArray::new(SECTION_VOLUME, 4);
                for ly in 0..16 {
                    let y = base_y + ly;
                    for lz in 0..16 {
                        for lx in 0..16 {
                            let wx = cx * 16 + lx as i32;
                            let wz = cz * 16 + lz as i32;
                            let value = if y as i32 > world.height_at(wx, wz) {
                                15
                            } else {
                                0
                            };
                            sky.set(lx, ly, lz, value);
                        }
                    }
                }
                sky_light[sy] = Some(sky);
                block_light[sy] = Some(NibbleArray::new(SECTION_VOLUME, 4));
            }
        }

        Self {
            x: cx,
            z: cz,
            sections,
            block_light,
            sky_light,
        }
    }

    /// Block id in chunk-local coordinates.
    pub fn block_at(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..16).contains(&x) || !(0..256).contains(&y) || !(0..16).contains(&z) {
            return 0;
        }
        let sy = (y / 16) as usize;
        match &self.sections[sy] {
            Some(s) => s.get_block_id(x as usize, (y % 16) as usize, z as usize) as u16,
            None => 0,
        }
    }

    /// Packed light `block | sky << 4`.
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> u32 {
        if !(0..16).contains(&x) || !(0..256).contains(&y) || !(0..16).contains(&z) {
            return 0xFF;
        }
        let sy = (y / 16) as usize;
        let ly = (y % 16) as usize;
        let block = self.block_light[sy]
            .as_ref()
            .map(|a| a.get(x as usize, ly, z as usize) as u32)
            .unwrap_or(0);
        let sky = self.sky_light[sy]
            .as_ref()
            .map(|a| a.get(x as usize, ly, z as usize) as u32)
            .unwrap_or(15);
        block | (sky << 4)
    }

    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(|s| s.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_is_grass_over_dirt_over_stone() {
        let w = FlatWorld::new(4);
        // Pick a column outside the lake region.
        let (x, z) = (-100, -100);
        let ground = w.height_at(x, z);
        assert_eq!(w.block_at(x, ground, z), 2, "top is grass");
        assert_eq!(w.block_at(x, ground - 1, z), 3, "below is dirt");
        assert_eq!(w.block_at(x, ground - 5, z), 1, "deep is stone");
    }

    #[test]
    fn above_surface_is_air_or_water() {
        let w = FlatWorld::new(4);
        let (x, z) = (-100, -100);
        let ground = w.height_at(x, z);
        assert_eq!(w.block_at(x, ground + 1, z), 0);
    }

    #[test]
    fn out_of_range_is_air() {
        let w = FlatWorld::new(4);
        assert_eq!(w.block_at(0, -1, 0), 0);
        assert_eq!(w.block_at(0, 256, 0), 0);
    }

    #[test]
    fn lake_contains_water_at_sea_level() {
        let w = FlatWorld::new(4);
        assert_eq!(w.block_at(20, w.sea_level, 20), 9);
    }

    #[test]
    fn height_is_deterministic() {
        let w = FlatWorld::new(4);
        assert_eq!(w.height_at(3, 7), w.height_at(3, 7));
    }

    #[test]
    fn height_varies_across_the_world() {
        let w = FlatWorld::new(4);
        let mut values = std::collections::HashSet::new();
        for x in (0..64).step_by(4) {
            for z in (0..64).step_by(4) {
                values.insert(w.height_at(x, z));
            }
        }
        assert!(values.len() > 1, "a flat surface would hide culling bugs");
    }

    #[test]
    fn chunk_generation_matches_world() {
        let w = FlatWorld::new(2);
        let chunk = Chunk::generate(&w, 0, 0);
        for (lx, lz) in [(0, 0), (7, 9), (15, 15)] {
            for ly in [0i32, 60, 64, 70] {
                assert_eq!(
                    chunk.block_at(lx, ly, lz),
                    w.block_at(lx, ly, lz),
                    "mismatch at {lx},{ly},{lz}"
                );
            }
        }
    }

    #[test]
    fn chunk_local_reads_out_of_range_are_air() {
        let w = FlatWorld::new(2);
        let chunk = Chunk::generate(&w, 0, 0);
        assert_eq!(chunk.block_at(-1, 64, 0), 0);
        assert_eq!(chunk.block_at(16, 64, 0), 0);
        assert_eq!(chunk.block_at(0, 256, 0), 0);
    }

    #[test]
    fn generated_chunk_is_not_empty() {
        let w = FlatWorld::new(2);
        let chunk = Chunk::generate(&w, 0, 0);
        assert!(!chunk.is_empty());
    }

    #[test]
    fn sky_light_is_full_above_the_surface() {
        let w = FlatWorld::new(2);
        let chunk = Chunk::generate(&w, 0, 0);
        let ground = w.height_at(0, 0);
        let packed = chunk.light_at(0, ground + 1, 0);
        assert_eq!(packed >> 4, 15, "sky light above ground is full");
    }
}
