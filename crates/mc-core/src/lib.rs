//! `mc-core` — shared primitives for the Minecraft 1.7.10 Rust port.
//!
//! Every module here is a faithful port of the corresponding vanilla 1.7.10
//! class. Bit-for-bit fidelity matters: vanilla relies on exact floating point
//! behaviour (e.g. [`math::floor_double`] differing from `as i32` for negative
//! values) and on table-driven trigonometry whose error is part of observed
//! gameplay.
//!
//! Ported from:
//! - `net.minecraft.util.MathHelper`
//! - `net.minecraft.util.Vec3`

pub mod math;
pub mod random;
pub mod vec;

pub use math::MathHelper;
pub use random::JavaRandom;
pub use vec::Vec3;

/// The Minecraft protocol/network version for 1.7.10, used in the handshake
/// packet (`C00Handshake`, field `protocolVersion`).
pub const PROTOCOL_VERSION_1_7_10: i32 = 5;

/// Vanilla 1.7.10 `GameSettings` limits and engine constants.
pub const TICKS_PER_SECOND: u32 = 20;

/// Vertical limit of a 1.7.10 world, inclusive-exclusive (`0..256`).
pub const WORLD_HEIGHT: i32 = 256;

/// Half-width of a chunk in blocks.
pub const CHUNK_WIDTH: usize = 16;

/// Chunk area in blocks.
pub const CHUNK_BLOCK_COUNT: usize = CHUNK_WIDTH * CHUNK_WIDTH;

/// Chunk volume in blocks.
pub const CHUNK_VOLUME: usize = CHUNK_BLOCK_COUNT * WORLD_HEIGHT as usize;
