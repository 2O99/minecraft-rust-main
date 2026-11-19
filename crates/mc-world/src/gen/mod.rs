//! Overworld terrain generation (`net.minecraft.world.gen`): the biome
//! layer stack, the noise generators and `ChunkProviderGenerate`.

pub mod biome_class;
pub mod caves;
pub mod flat;
pub mod layer;
pub mod octaves;
pub mod overworld;
pub mod populate;
pub mod surface;

pub use flat::{FlatGenerator, FlatGeneratorInfo};
pub use layer::{BiomeLayers, LayerWorldType};
pub use overworld::{OverworldGenerator, OverworldType};

use crate::chunk::Chunk;
use crate::section::BlockProperties;

/// A chunk being generated: vanilla's `Block[65536]` / `byte[65536]`
/// arrays, indexed `x << 12 | z << 8 | y`.
#[derive(Debug, Clone)]
pub struct ChunkBuffer {
    pub ids: Vec<u16>,
    pub meta: Vec<u8>,
}

impl Default for ChunkBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkBuffer {
    pub fn new() -> Self {
        ChunkBuffer {
            ids: vec![0; 65536],
            meta: vec![0; 65536],
        }
    }

    #[inline]
    pub fn index(x: usize, y: usize, z: usize) -> usize {
        (x << 12) | (z << 8) | y
    }

    pub fn get(&self, x: usize, y: usize, z: usize) -> (u16, u8) {
        let i = Self::index(x, y, z);
        (self.ids[i], self.meta[i])
    }

    /// `new Chunk(world, blocks, meta, x, z)` plus the generated biome
    /// array and `generateSkylightMap`.
    pub fn into_chunk<P: BlockProperties>(
        self,
        cx: i32,
        cz: i32,
        biomes: [u8; 256],
        props: &P,
    ) -> Chunk {
        let ids: Vec<u32> = self.ids.iter().map(|&i| i as u32).collect();
        let mut c = Chunk::from_generated(cx, cz, true, &ids, Some(&self.meta), props);
        c.set_biomes(biomes);
        c.generate_skylight_map(props);
        c
    }
}

/// `WorldProvider.createChunkGenerator` for the overworld, chosen by the
/// save's `generatorName` (`WorldType.parseWorldType`, case-insensitive,
/// unknown names are `default`) and `generatorVersion` (`default` version 0
/// is `default_1_1`).
#[derive(Debug, Clone)]
pub enum WorldGenerator {
    Overworld(Box<OverworldGenerator>),
    Flat(Box<FlatGenerator>),
}

impl WorldGenerator {
    pub fn new(seed: i64, generator: &str, version: i32, options: &str) -> Self {
        let ty = match generator.to_ascii_lowercase().as_str() {
            "flat" => return WorldGenerator::Flat(Box::new(FlatGenerator::new(seed, options))),
            "largebiomes" => OverworldType::LargeBiomes,
            "amplified" => OverworldType::Amplified,
            "default_1_1" => OverworldType::Default11,
            _ if version == 0 => OverworldType::Default11,
            _ => OverworldType::Default,
        };
        WorldGenerator::Overworld(Box::new(OverworldGenerator::new(seed, ty)))
    }

    /// `provideChunk`: the generated blocks and biome ids.
    pub fn generate(&self, cx: i32, cz: i32) -> (ChunkBuffer, [u8; 256]) {
        match self {
            WorldGenerator::Overworld(g) => g.generate(cx, cz),
            WorldGenerator::Flat(g) => g.generate(cx, cz),
        }
    }

    /// `WorldServer.createSpawnPosition`.
    pub fn find_spawn(&self) -> (i32, i32, i32) {
        match self {
            WorldGenerator::Overworld(g) => g.find_spawn(),
            WorldGenerator::Flat(g) => g.find_spawn(),
        }
    }

    /// A generated chunk, lit (`provideChunk` + `generateSkylightMap`).
    pub fn chunk<P: BlockProperties>(&self, cx: i32, cz: i32, props: &P) -> Chunk {
        let (buf, biomes) = self.generate(cx, cz);
        buf.into_chunk(cx, cz, biomes, props)
    }
}
