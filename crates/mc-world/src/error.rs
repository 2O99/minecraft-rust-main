//! Error type for world storage.
//!
//! Vanilla mostly swallows storage errors (`printStackTrace` and return
//! `null`). The Rust port surfaces them so callers can decide; the places
//! where vanilla returns `null` for a missing chunk return `Ok(None)` here.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WorldError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("NBT error: {0}")]
    Nbt(#[from] mc_nbt::NbtError),

    #[error("array `{field}` has length {found}, expected {expected}")]
    InvalidArrayLength {
        field: &'static str,
        expected: usize,
        found: usize,
    },

    #[error("chunk ({x}, {z}) is outside the 32×32 region")]
    OutOfRegion { x: i32, z: i32 },

    #[error("chunk payload of {0} bytes needs 256 or more sectors")]
    ChunkTooLarge(usize),

    #[error("unknown chunk compression type {0}")]
    UnknownCompression(u8),

    #[error("chunk ({x}, {z}) is missing tag `{tag}`")]
    MissingTag { x: i32, z: i32, tag: &'static str },

    #[error("region file was opened read-only")]
    ReadOnly,

    #[error("section index {0} is outside 0..16")]
    BadSectionIndex(i32),
}

pub type WorldResult<T> = Result<T, WorldError>;
