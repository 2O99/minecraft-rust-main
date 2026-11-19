//! NBT (Named Binary Tag) — port of `net.minecraft.nbt`.
//!
//! NBT is the on-disk and on-wire format for Minecraft 1.7.10: Anvil region
//! files, player data, level.dat, chunk entities, and item NBT all go through
//! it. Byte-exact compatibility is required for world files to round-trip.
//!
//! # Fidelity notes
//!
//! - **String encoding is Java's modified UTF-8**, not standard UTF-8. It
//!   encodes U+0000 as `0xC0 0x80` and uses CESU-8 for supplementary
//!   characters. [`java_utf8`] implements `DataOutput.writeUTF` exactly; using
//!   standard UTF-8 would corrupt any tag containing a NUL or an astral
//!   character (e.g. emoji in sign text or custom names).
//! - **Nesting depth is capped at 512**, matching `NBTTagList`/`NBTTagCompound`.
//!   This is a real DoS guard, not a formality.
//! - **Root tags are unnamed**: `CompressedStreamTools.func_150663_a` writes
//!   type, then an empty name, then the payload.

pub mod error;
pub mod java_utf8;
pub mod tag;
pub mod tracker;

pub use error::{NbtError, NbtResult};
pub use tag::{NbtCompound, NbtList, NbtTag};
pub use tracker::NbtSizeTracker;

use byteorder::{ReadBytesExt, WriteBytesExt};
use flate2::Compression;
use flate2::bufread::{GzDecoder, GzEncoder};
use std::io::{Cursor, Read, Write};

/// Maximum NBT nesting depth, matching vanilla's `depth > 512` check.
pub const MAX_DEPTH: u32 = 512;

/// Write a root compound tag, uncompressed.
///
/// Ported from `CompressedStreamTools.write(NBTTagCompound, DataOutput)`.
pub fn write_root<W: Write>(tag: &NbtCompound, out: &mut W) -> NbtResult<()> {
    write_root_unnamed(tag, out)
}

fn write_root_unnamed<W: Write>(tag: &NbtCompound, out: &mut W) -> NbtResult<()> {
    out.write_u8(NbtCompound::ID)?;
    java_utf8::write_utf(out, "")?;
    tag.write_payload(out)?;
    Ok(())
}

/// Read a root compound tag, uncompressed.
///
/// Ported from `CompressedStreamTools.func_152456_a`.
pub fn read_root<R: Read>(input: &mut R, tracker: &mut NbtSizeTracker) -> NbtResult<NbtCompound> {
    let type_id = input.read_u8()?;
    if type_id != NbtCompound::ID {
        if type_id == 0 {
            return Err(NbtError::UnexpectedRootType { found: 0 });
        }
        return Err(NbtError::UnexpectedRootType { found: type_id });
    }
    let _name = java_utf8::read_utf(input)?;
    let mut compound = NbtCompound::new();
    compound.read_payload(input, 0, tracker)?;
    Ok(compound)
}

/// Read a gzipped root compound from a byte slice.
///
/// Ported from `CompressedStreamTools.func_152457_a`, which is what
/// `PacketBuffer.readNBTTagCompoundFromBuffer` calls when decoding item NBT.
pub fn read_compressed_bytes(data: &[u8], tracker: &mut NbtSizeTracker) -> NbtResult<NbtCompound> {
    let mut decoder = GzDecoder::new(data);
    let mut buf = Vec::new();
    decoder.read_to_end(&mut buf)?;
    let mut cursor = Cursor::new(buf);
    read_root(&mut cursor, tracker)
}

/// Write a gzipped root compound into a byte vector.
///
/// Ported from `CompressedStreamTools.compress`, used by
/// `PacketBuffer.writeNBTTagCompoundToBuffer`.
pub fn compress_root(tag: &NbtCompound) -> NbtResult<Vec<u8>> {
    let mut raw = Vec::new();
    write_root(tag, &mut raw)?;
    let mut encoder = GzEncoder::new(Cursor::new(raw), Compression::default());
    let mut out = Vec::new();
    encoder.read_to_end(&mut out)?;
    Ok(out)
}

/// Read a gzipped root compound from any buffered reader.
///
/// Ported from `CompressedStreamTools.readCompressed`.
pub fn read_compressed<R: std::io::BufRead>(input: &mut R) -> NbtResult<NbtCompound> {
    let mut decoder = GzDecoder::new(input);
    let mut buf = Vec::new();
    decoder.read_to_end(&mut buf)?;
    let mut cursor = Cursor::new(buf);
    read_root(&mut cursor, &mut NbtSizeTracker::unlimited())
}

/// Write a gzipped root compound to any writer.
///
/// Ported from `CompressedStreamTools.writeCompressed`.
pub fn write_compressed<W: Write>(tag: &NbtCompound, out: &mut W) -> NbtResult<()> {
    let bytes = compress_root(tag)?;
    out.write_all(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample() -> NbtCompound {
        let mut root = NbtCompound::new();
        root.put_string("name", "Bananrama".to_string());
        root.put_byte("byteTest", 127);
        root.put_short("shortTest", 32767);
        root.put_int("intTest", 2147483647);
        root.put_long("longTest", 9223372036854775807);
        root.put_float("floatTest", 0.49823147);
        // Literal copied verbatim from vanilla's bigtest.nbt fixture.
        #[allow(clippy::excessive_precision)]
        root.put_double("doubleTest", 0.49312871321823148);
        root.put_byte_array(
            "byteArrayTest",
            (0..1000u32).map(|i| ((i * i) % 256) as u8).collect(),
        );

        let mut nested = NbtCompound::new();
        nested.put_string("ham", "Hampus".to_string());
        nested.put_float("egg", 0.5);
        root.put_compound("nested compound test", nested);

        let mut list = NbtList::new();
        list.push_long(11).unwrap();
        list.push_long(12).unwrap();
        list.push_long(13).unwrap();
        root.put_list("listTest (long)", list);
        root
    }

    #[test]
    fn roundtrip_uncompressed() {
        let original = sample();
        let mut buf = Vec::new();
        write_root(&original, &mut buf).unwrap();

        let decoded = read_root(&mut Cursor::new(buf), &mut NbtSizeTracker::unlimited()).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn roundtrip_gzip() {
        let original = sample();
        let compressed = compress_root(&original).unwrap();
        // Sanity: gzip magic.
        assert_eq!(&compressed[0..2], &[0x1f, 0x8b]);
        let decoded = read_compressed_bytes(&compressed, &mut NbtSizeTracker::unlimited()).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn root_tag_is_unnamed_and_typed_10() {
        let mut buf = Vec::new();
        write_root(&NbtCompound::new(), &mut buf).unwrap();
        assert_eq!(buf, vec![10, 0, 0, 0]);
    }

    #[test]
    fn empty_compound_serializes_to_type_then_name_then_end() {
        let mut buf = Vec::new();
        write_root(&NbtCompound::new(), &mut buf).unwrap();
        // type=10, name length=0, then TAG_End terminator
        assert_eq!(buf, vec![10, 0, 0, 0]);
    }

    #[test]
    fn non_compound_root_is_rejected() {
        // A root of type TAG_End (0) is what an empty stream looks like.
        let data = vec![0u8];
        let err = read_root(&mut Cursor::new(data), &mut NbtSizeTracker::unlimited());
        assert!(matches!(
            err,
            Err(NbtError::UnexpectedRootType { found: 0 })
        ));
    }

    #[test]
    fn unknown_tag_type_is_rejected() {
        let buf = vec![12u8]; // no such tag type
        let err = read_root(&mut Cursor::new(buf), &mut NbtSizeTracker::unlimited());
        assert!(err.is_err());
    }

    #[test]
    fn deeply_nested_input_is_rejected() {
        // Build a chain of 600 nested compounds by hand.
        let mut buf = Vec::new();
        let depth = 600;
        for _ in 0..depth {
            buf.push(10); // TAG_Compound
            buf.extend_from_slice(&[0, 0]); // empty name
        }
        buf.push(0); // terminator for innermost
        let err = read_root(&mut Cursor::new(buf), &mut NbtSizeTracker::unlimited());
        assert!(
            matches!(err, Err(NbtError::MaxDepthExceeded { .. })),
            "{err:?}"
        );
    }

    /// Build a chain of `count` nested compounds, properly terminated.
    ///
    /// Each level is `[type=10][empty name][inner…][TAG_End]`. The root sits at
    /// level 0, so a chain of `count` compounds has its innermost payload at
    /// level `count - 1`.
    fn nested_compound_chain(count: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        for _ in 0..count {
            buf.push(10); // TAG_Compound
            buf.extend_from_slice(&[0, 0]); // empty name
        }
        // One terminator per open compound.
        buf.resize(buf.len() + count as usize, 0);
        buf
    }

    #[test]
    fn nesting_exactly_at_limit_is_allowed() {
        // Innermost payload at level 512 == MAX_DEPTH, the deepest allowed.
        let buf = nested_compound_chain(MAX_DEPTH + 1);
        let result = read_root(&mut Cursor::new(buf), &mut NbtSizeTracker::unlimited());
        assert!(
            result.is_ok(),
            "chain of {} must be accepted",
            MAX_DEPTH + 1
        );
    }

    #[test]
    fn nesting_one_past_limit_is_rejected() {
        // Innermost payload at level 513 > MAX_DEPTH.
        let buf = nested_compound_chain(MAX_DEPTH + 2);
        let err = read_root(&mut Cursor::new(buf), &mut NbtSizeTracker::unlimited());
        assert!(
            matches!(err, Err(NbtError::MaxDepthExceeded { .. })),
            "expected MaxDepthExceeded, got {:?}",
            err.map(|_| "Ok")
        );
    }

    #[test]
    fn size_tracker_enforces_budget() {
        let mut tracker = NbtSizeTracker::new(1);
        let mut buf = Vec::new();
        write_root(&sample(), &mut buf).unwrap();
        let err = read_root(&mut Cursor::new(buf), &mut tracker);
        assert!(matches!(err, Err(NbtError::TooLarge { .. })), "{err:?}");
    }

    #[test]
    fn size_tracker_unlimited_never_trips() {
        let mut tracker = NbtSizeTracker::unlimited();
        for _ in 0..1000 {
            tracker.track(1_000_000).unwrap();
        }
    }

    #[test]
    fn write_compressed_matches_read_compressed() {
        let original = sample();
        let mut out = Vec::new();
        write_compressed(&original, &mut out).unwrap();
        let decoded = read_compressed(&mut Cursor::new(out)).unwrap();
        assert_eq!(decoded, original);
    }
}
