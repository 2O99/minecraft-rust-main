//! World, chunk and block storage for Minecraft 1.7.10.
//!
//! Ported from `net.minecraft.world`, `net.minecraft.world.chunk` and
//! `net.minecraft.world.chunk.storage`.
//!
//! # Status
//!
//! Implemented and tested: [`nibble::NibbleArray`],
//! [`section::ExtendedBlockStorage`], [`chunk::Chunk`], the Anvil
//! [`region::RegionFile`] / [`region::RegionFileCache`] and
//! [`anvil::AnvilChunkLoader`].
//!
//! [`flatworld`] is a temporary demo world used by the renderer and will be
//! removed once the client renders saved worlds. See `docs/PROGRESS.md`.

pub mod anvil;
pub mod biome;
pub mod block;
pub mod celestial;
pub mod chunk;
pub mod error;
pub mod flatworld;
pub mod r#gen;
pub mod nibble;
pub mod noise;
pub mod region;
pub mod section;

pub use anvil::{AnvilChunkLoader, LoadedChunk};
pub use chunk::{Chunk, ChunkEvent, LightType};
pub use error::{WorldError, WorldResult};
pub use nibble::NibbleArray;
pub use region::{RegionFile, RegionFileCache};
pub use section::{BlockProperties, DefaultBlockProperties, ExtendedBlockStorage, SECTION_VOLUME};
