//! Error types for NBT encoding/decoding.

use std::io;

/// Errors produced while reading or writing NBT data.
#[derive(Debug, thiserror::Error)]
pub enum NbtError {
    #[error("I/O error while processing NBT: {0}")]
    Io(#[from] io::Error),

    #[error("unknown NBT tag type id {id}")]
    UnknownTagType { id: u8 },

    #[error("root NBT tag must be a compound (got type id {found})")]
    UnexpectedRootType { found: u8 },

    #[error("NBT nesting exceeded the maximum depth of {max}")]
    MaxDepthExceeded { max: u32 },

    #[error("NBT payload too large: tried to allocate {tried} bytes, max {max}")]
    TooLarge { tried: u64, max: u64 },

    #[error("truncated NBT stream: unexpected end of input")]
    UnexpectedEof,

    #[error("invalid modified-UTF-8 sequence: {0}")]
    InvalidUtf8(&'static str),

    #[error("NBT string exceeds the 65535-byte modified-UTF-8 limit (got {len})")]
    StringTooLong { len: usize },

    #[error("NBT list of type {expected} received element of type {found}")]
    ListTypeMismatch { expected: u8, found: u8 },
}

/// Convenience alias used throughout the crate.
pub type NbtResult<T> = Result<T, NbtError>;
