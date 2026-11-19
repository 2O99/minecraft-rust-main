//! Wire codecs — port of `net.minecraft.network.PacketBuffer`.
//!
//! Everything the 1.7.10 protocol puts on the wire goes through these
//! primitives: VarInt, VarLong, length-prefixed UTF-8 strings, UUIDs,
//! compressed NBT, and item slots.
//!
//! # Fidelity notes
//!
//! - **Strings are UTF-8, not Java modified UTF-8.** `PacketBuffer` uses
//!   `Charsets.UTF_8` explicitly, unlike NBT's `DataOutput.writeUTF`. The two
//!   encodings are *not* interchangeable, so this buffer must not reuse
//!   `mc_nbt::java_utf8`.
//! - **VarInts are little-endian, 7 bits per byte, continuation bit 0x80.**
//!   Vanilla's reader throws only after 5 bytes; the same bound is enforced.
//! - **The string length check compares against `maxLength * 4` in bytes but
//!   `maxLength` in characters.** Both checks are preserved because they reject
//!   different inputs.

use byteorder::{BigEndian, ReadBytesExt, WriteBytesExt};
use mc_nbt::{NbtCompound, NbtSizeTracker};
use std::io::{self, Read, Write};

/// Maximum UTF-8 byte length of a protocol string, from `writeStringToBuffer`.
pub const MAX_STRING_BYTES: usize = 32767;

/// Maximum number of bytes a VarInt may occupy.
pub const MAX_VARINT_BYTES: usize = 5;

/// Maximum number of bytes a VarLong may occupy.
pub const MAX_VARLONG_BYTES: usize = 10;

/// Errors from reading protocol primitives.
#[derive(Debug, thiserror::Error)]
pub enum VarIntDecodeError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("VarInt is too big (more than {MAX_VARINT_BYTES} bytes)")]
    TooLong,
    #[error("VarInt is not minimally encoded (trailing padding bytes)")]
    NotMinimal,
    #[error("VarLong is too big (more than {MAX_VARLONG_BYTES} bytes)")]
    LongTooLong,
}

/// Errors from writing protocol primitives.
#[derive(Debug, thiserror::Error)]
pub enum EncodeError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("read error while encoding: {0}")]
    Decode(#[from] VarIntDecodeError),
    #[error("string too big: {len} bytes encoded, max {MAX_STRING_BYTES}")]
    StringTooLong { len: usize },
}

/// A growable byte buffer with the 1.7.10 wire codecs.
///
/// Wraps a `Vec<u8>` with a read cursor so packets can be encoded and decoded
/// in place, mirroring how `PacketBuffer` wraps a Netty `ByteBuf`.
#[derive(Debug, Clone, Default)]
pub struct PacketBuffer {
    data: Vec<u8>,
    read_pos: usize,
}

impl PacketBuffer {
    pub fn new() -> Self {
        Self {
            data: Vec::new(),
            read_pos: 0,
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            data: Vec::with_capacity(cap),
            read_pos: 0,
        }
    }

    pub fn from_bytes(data: Vec<u8>) -> Self {
        Self { data, read_pos: 0 }
    }

    pub fn into_inner(self) -> Vec<u8> {
        self.data
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Bytes remaining to be read.
    pub fn remaining(&self) -> usize {
        self.data.len() - self.read_pos
    }

    pub fn read_pos(&self) -> usize {
        self.read_pos
    }

    pub fn set_read_pos(&mut self, pos: usize) {
        self.read_pos = pos.min(self.data.len());
    }

    pub fn rewind(&mut self) {
        self.read_pos = 0;
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.read_pos = 0;
    }

    // --- Raw access ---

    pub fn write_byte(&mut self, v: i8) {
        self.data.push(v as u8);
    }

    pub fn read_byte(&mut self) -> Result<i8, VarIntDecodeError> {
        if self.remaining() == 0 {
            return Err(VarIntDecodeError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "no bytes remaining",
            )));
        }
        let b = self.data[self.read_pos] as i8;
        self.read_pos += 1;
        Ok(b)
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.data.extend_from_slice(bytes);
    }

    pub fn read_bytes(&mut self, count: usize) -> Result<Vec<u8>, VarIntDecodeError> {
        if self.remaining() < count {
            return Err(VarIntDecodeError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!("wanted {count} bytes, {} remaining", self.remaining()),
            )));
        }
        let out = self.data[self.read_pos..self.read_pos + count].to_vec();
        self.read_pos += count;
        Ok(out)
    }

    // --- VarInt ---

    /// `PacketBuffer.getVarIntSize`
    pub fn var_int_size(value: i32) -> usize {
        if value & -128 == 0 {
            1
        } else if value & -16384 == 0 {
            2
        } else if value & -2097152 == 0 {
            3
        } else if value & -268435456 == 0 {
            4
        } else {
            5
        }
    }

    /// `PacketBuffer.writeVarIntToBuffer`
    ///
    /// Java's `>>>` on an `int` is a *logical* shift, so negative values still
    /// terminate after 5 bytes. Rust's `>>` on `i32` is arithmetic and would
    /// sign-extend forever, hence the explicit `u32`.
    pub fn write_var_int(&mut self, value: i32) {
        let mut v = value as u32;
        while v & 0xFFFF_FF80 != 0 {
            self.data.push((v & 0x7F) as u8 | 0x80);
            v >>= 7;
        }
        self.data.push(v as u8);
    }

    /// `PacketBuffer.readVarIntFromBuffer`
    ///
    /// The shift is `wrapping_shl` because a hostile stream can present a
    /// sixth byte; a plain `<<` would panic on the shift rather than returning
    /// the error vanilla raises (`"VarInt too big"`). The bound check still
    /// rejects the value.
    pub fn read_var_int(&mut self) -> Result<i32, VarIntDecodeError> {
        let mut result = 0i32;
        let mut shift = 0;
        loop {
            let byte = self.read_byte()? as u8;
            result |= ((byte & 0x7F) as i32).wrapping_shl(shift);
            shift += 7;
            if shift > 35 {
                return Err(VarIntDecodeError::TooLong);
            }
            if byte & 0x80 == 0 {
                break;
            }
        }
        Ok(result)
    }

    // --- VarLong (used by chunk and statistic packets) ---

    /// Same logical-shift consideration as [`Self::write_var_int`].
    pub fn write_var_long(&mut self, value: i64) {
        let mut v = value as u64;
        while v & !0x7Fu64 != 0 {
            self.data.push((v & 0x7F) as u8 | 0x80);
            v >>= 7;
        }
        self.data.push(v as u8);
    }

    pub fn read_var_long(&mut self) -> Result<i64, VarIntDecodeError> {
        let mut result = 0i64;
        let mut shift = 0;
        loop {
            let byte = self.read_byte()? as u8;
            result |= ((byte & 0x7F) as i64).wrapping_shl(shift);
            shift += 7;
            if shift > 70 {
                return Err(VarIntDecodeError::LongTooLong);
            }
            if byte & 0x80 == 0 {
                break;
            }
        }
        Ok(result)
    }

    // --- Fixed-width primitives ---

    pub fn write_short(&mut self, v: i16) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }

    pub fn read_short(&mut self) -> Result<i16, VarIntDecodeError> {
        let b = self.read_bytes(2)?;
        Ok(i16::from_be_bytes([b[0], b[1]]))
    }

    pub fn write_int(&mut self, v: i32) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }

    pub fn read_int(&mut self) -> Result<i32, VarIntDecodeError> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn write_long(&mut self, v: i64) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }

    pub fn read_long(&mut self) -> Result<i64, VarIntDecodeError> {
        let b = self.read_bytes(8)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    pub fn write_float(&mut self, v: f32) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }

    pub fn read_float(&mut self) -> Result<f32, VarIntDecodeError> {
        let b = self.read_bytes(4)?;
        Ok(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn write_double(&mut self, v: f64) {
        self.data.extend_from_slice(&v.to_be_bytes());
    }

    pub fn read_double(&mut self) -> Result<f64, VarIntDecodeError> {
        let b = self.read_bytes(8)?;
        Ok(f64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    pub fn write_boolean(&mut self, v: bool) {
        self.data.push(v as u8);
    }

    pub fn read_boolean(&mut self) -> Result<bool, VarIntDecodeError> {
        Ok(self.read_byte()? != 0)
    }

    // --- Strings (UTF-8, not modified UTF-8) ---

    /// `PacketBuffer.writeStringToBuffer`
    pub fn write_string(&mut self, s: &str) -> Result<(), EncodeError> {
        let bytes = s.as_bytes();
        if bytes.len() > MAX_STRING_BYTES {
            return Err(EncodeError::StringTooLong { len: bytes.len() });
        }
        self.write_var_int(bytes.len() as i32);
        self.write_bytes(bytes);
        Ok(())
    }

    /// `PacketBuffer.readStringFromBuffer`
    ///
    /// `max_length` is in *characters*. Vanilla rejects when the byte count
    /// exceeds `max_length * 4` **and** when the decoded character count
    /// exceeds `max_length`; both are reproduced.
    pub fn read_string(&mut self, max_length: usize) -> Result<String, EncodeError> {
        let byte_len = self.read_var_int()?;
        if byte_len < 0 {
            return Err(EncodeError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "encoded string length is negative",
            )));
        }
        let byte_len = byte_len as usize;
        if byte_len > max_length * 4 {
            return Err(EncodeError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("string byte length {byte_len} > {}", max_length * 4),
            )));
        }
        let bytes = self.read_bytes(byte_len)?;
        let s = String::from_utf8(bytes)
            .map_err(|e| EncodeError::Io(io::Error::new(io::ErrorKind::InvalidData, e)))?;
        if s.chars().count() > max_length {
            return Err(EncodeError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("string length {} > {max_length}", s.chars().count()),
            )));
        }
        Ok(s)
    }

    // --- UUID ---

    /// `PacketBuffer.writeUUID` — two big-endian longs, most significant first.
    pub fn write_uuid(&mut self, uuid: &uuid::Uuid) {
        let (msb, lsb) = uuid.as_u64_pair();
        self.write_long(msb as i64);
        self.write_long(lsb as i64);
    }

    pub fn read_uuid(&mut self) -> Result<uuid::Uuid, VarIntDecodeError> {
        let msb = self.read_long()? as u64;
        let lsb = self.read_long()? as u64;
        Ok(uuid::Uuid::from_u64_pair(msb, lsb))
    }

    // --- NBT ---

    /// `PacketBuffer.writeNBTTagCompoundToBuffer` — writes `-1` for `None`.
    pub fn write_nbt(&mut self, tag: Option<&NbtCompound>) -> Result<(), EncodeError> {
        match tag {
            None => self.write_short(-1),
            Some(t) => {
                let compressed = mc_nbt::compress_root(t).map_err(|e| {
                    EncodeError::Io(io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
                })?;
                if compressed.len() > i16::MAX as usize {
                    return Err(EncodeError::StringTooLong {
                        len: compressed.len(),
                    });
                }
                self.write_short(compressed.len() as i16);
                self.write_bytes(&compressed);
            }
        }
        Ok(())
    }

    /// `PacketBuffer.readNBTTagCompoundFromBuffer` — uses the 2 MiB budget.
    pub fn read_nbt(&mut self) -> Result<Option<NbtCompound>, EncodeError> {
        let len = self.read_short()?;
        if len < 0 {
            return Ok(None);
        }
        let bytes = self.read_bytes(len as usize)?;
        let tag = mc_nbt::read_compressed_bytes(&bytes, &mut NbtSizeTracker::network())
            .map_err(|e| EncodeError::Io(io::Error::new(io::ErrorKind::InvalidData, e)))?;
        Ok(Some(tag))
    }
}

impl Write for PacketBuffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.data.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for PacketBuffer {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.remaining());
        buf[..n].copy_from_slice(&self.data[self.read_pos..self.read_pos + n]);
        self.read_pos += n;
        Ok(n)
    }
}

/// Read a big-endian `i32` from a generic reader.
#[inline]
pub fn read_be_i32<R: Read>(r: &mut R) -> io::Result<i32> {
    r.read_i32::<BigEndian>()
}

/// Write a big-endian `i32` to a generic writer.
#[inline]
pub fn write_be_i32<W: Write>(w: &mut W, v: i32) -> io::Result<()> {
    w.write_i32::<BigEndian>(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn var_int_size_matches_vanilla_table() {
        assert_eq!(PacketBuffer::var_int_size(0), 1);
        assert_eq!(PacketBuffer::var_int_size(127), 1);
        assert_eq!(PacketBuffer::var_int_size(128), 2);
        assert_eq!(PacketBuffer::var_int_size(16383), 2);
        assert_eq!(PacketBuffer::var_int_size(16384), 3);
        assert_eq!(PacketBuffer::var_int_size(2097151), 3);
        assert_eq!(PacketBuffer::var_int_size(2097152), 4);
        assert_eq!(PacketBuffer::var_int_size(268435455), 4);
        assert_eq!(PacketBuffer::var_int_size(268435456), 5);
        assert_eq!(PacketBuffer::var_int_size(-1), 5);
    }

    #[test]
    fn var_int_roundtrip_boundaries() {
        for v in [
            0,
            1,
            127,
            128,
            255,
            16383,
            16384,
            2097151,
            2097152,
            i32::MAX,
            -1,
            i32::MIN,
        ] {
            let mut buf = PacketBuffer::new();
            buf.write_var_int(v);
            assert_eq!(
                buf.len(),
                PacketBuffer::var_int_size(v),
                "encoded size for {v}"
            );
            buf.rewind();
            assert_eq!(buf.read_var_int().unwrap(), v);
        }
    }

    #[test]
    fn var_int_known_wire_encodings() {
        let mut b = PacketBuffer::new();
        b.write_var_int(0);
        assert_eq!(b.as_slice(), &[0x00]);

        let mut b = PacketBuffer::new();
        b.write_var_int(1);
        assert_eq!(b.as_slice(), &[0x01]);

        let mut b = PacketBuffer::new();
        b.write_var_int(127);
        assert_eq!(b.as_slice(), &[0x7f]);

        let mut b = PacketBuffer::new();
        b.write_var_int(128);
        assert_eq!(b.as_slice(), &[0x80, 0x01]);

        let mut b = PacketBuffer::new();
        b.write_var_int(25565); // default Minecraft port
        assert_eq!(b.as_slice(), &[0xdd, 0xc7, 0x01]);

        let mut b = PacketBuffer::new();
        b.write_var_int(-1);
        assert_eq!(b.as_slice(), &[0xff, 0xff, 0xff, 0xff, 0x0f]);

        let mut b = PacketBuffer::new();
        b.write_var_int(i32::MIN);
        assert_eq!(b.as_slice(), &[0x80, 0x80, 0x80, 0x80, 0x08]);
    }

    #[test]
    fn var_int_terminates_for_negative_values() {
        // A naive arithmetic-shift implementation would loop forever here.
        for v in [-1i32, -128, -1000, i32::MIN, i32::MAX] {
            let mut b = PacketBuffer::new();
            b.write_var_int(v);
            assert!(b.len() <= MAX_VARINT_BYTES);
            b.rewind();
            assert_eq!(b.read_var_int().unwrap(), v);
        }
    }

    #[test]
    fn var_int_overlong_is_rejected() {
        // Six bytes with continuation bits set — must not decode.
        let mut b = PacketBuffer::from_bytes(vec![0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
        assert!(matches!(b.read_var_int(), Err(VarIntDecodeError::TooLong)));
    }

    #[test]
    fn var_int_truncated_is_rejected() {
        let mut b = PacketBuffer::from_bytes(vec![0x80]);
        assert!(b.read_var_int().is_err());
    }

    #[test]
    fn var_long_roundtrip() {
        for v in [0i64, 1, 127, 128, i64::MAX, i64::MIN, -1] {
            let mut b = PacketBuffer::new();
            b.write_var_long(v);
            assert!(b.len() <= MAX_VARLONG_BYTES);
            b.rewind();
            assert_eq!(b.read_var_long().unwrap(), v);
        }
    }

    #[test]
    fn fixed_width_primitives_are_big_endian() {
        let mut b = PacketBuffer::new();
        b.write_short(258);
        b.write_int(0x01020304);
        b.write_long(1);
        b.write_float(1.0);
        b.write_double(1.0);
        assert_eq!(&b.as_slice()[0..2], &[0x01, 0x02]);
        assert_eq!(&b.as_slice()[2..6], &[0x01, 0x02, 0x03, 0x04]);
        b.rewind();
        assert_eq!(b.read_short().unwrap(), 258);
        assert_eq!(b.read_int().unwrap(), 0x01020304);
        assert_eq!(b.read_long().unwrap(), 1);
        assert_eq!(b.read_float().unwrap(), 1.0);
        assert_eq!(b.read_double().unwrap(), 1.0);
    }

    #[test]
    fn float_bits_preserved() {
        let v = 0.49823147f32;
        let mut b = PacketBuffer::new();
        b.write_float(v);
        b.rewind();
        assert_eq!(b.read_float().unwrap(), v);
    }

    #[test]
    fn boolean_roundtrip() {
        let mut b = PacketBuffer::new();
        b.write_boolean(true);
        b.write_boolean(false);
        assert_eq!(b.as_slice(), &[1, 0]);
        b.rewind();
        assert!(b.read_boolean().unwrap());
        assert!(!b.read_boolean().unwrap());
    }

    #[test]
    fn string_is_utf8_not_modified_utf8() {
        // PacketBuffer uses Charsets.UTF_8, so NUL is a single byte here.
        let mut b = PacketBuffer::new();
        b.write_string("\0").unwrap();
        assert_eq!(b.as_slice(), &[0x01, 0x00]);
        b.rewind();
        assert_eq!(b.read_string(100).unwrap(), "\0");
    }

    #[test]
    fn string_roundtrip() {
        let long = "a".repeat(1000);
        for s in ["", "hello", "世界", &long] {
            let mut b = PacketBuffer::new();
            b.write_string(s).unwrap();
            b.rewind();
            assert_eq!(b.read_string(32767).unwrap(), s);
        }
    }

    #[test]
    fn string_max_length_is_enforced_on_characters() {
        let mut b = PacketBuffer::new();
        b.write_string("hello").unwrap();
        b.rewind();
        assert!(b.read_string(4).is_err());
    }

    #[test]
    fn oversized_string_is_rejected_on_write() {
        let mut b = PacketBuffer::new();
        let long = "a".repeat(MAX_STRING_BYTES + 1);
        assert!(matches!(
            b.write_string(&long),
            Err(EncodeError::StringTooLong { .. })
        ));
    }

    #[test]
    fn negative_string_length_is_rejected() {
        // VarInt -1 encodes to five 0xff... bytes.
        let mut b = PacketBuffer::new();
        b.write_var_int(-1);
        b.rewind();
        assert!(b.read_string(100).is_err());
    }

    #[test]
    fn uuid_roundtrip() {
        let u = uuid::Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap();
        let mut b = PacketBuffer::new();
        b.write_uuid(&u);
        assert_eq!(b.len(), 16);
        b.rewind();
        assert_eq!(b.read_uuid().unwrap(), u);
    }

    #[test]
    fn uuid_writes_msb_first() {
        let u = uuid::Uuid::from_u64_pair(0x0001020304050607, 0x08090A0B0C0D0E0F);
        let mut b = PacketBuffer::new();
        b.write_uuid(&u);
        assert_eq!(
            b.as_slice(),
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
        );
    }

    #[test]
    fn nbt_none_writes_minus_one() {
        let mut b = PacketBuffer::new();
        b.write_nbt(None).unwrap();
        assert_eq!(b.as_slice(), &[0xff, 0xff]);
        b.rewind();
        assert!(b.read_nbt().unwrap().is_none());
    }

    #[test]
    fn nbt_roundtrip() {
        let mut tag = NbtCompound::new();
        tag.put_string("display", "Sword");
        tag.put_int("Damage", 5);

        let mut b = PacketBuffer::new();
        b.write_nbt(Some(&tag)).unwrap();
        b.rewind();
        let decoded = b.read_nbt().unwrap().unwrap();
        assert_eq!(decoded, tag);
    }

    #[test]
    fn empty_buffer_reads_fail_cleanly() {
        let mut b = PacketBuffer::new();
        assert!(b.read_byte().is_err());
        assert!(b.read_var_int().is_err());
        assert_eq!(b.remaining(), 0);
    }

    #[test]
    fn read_pos_tracking() {
        let mut b = PacketBuffer::from_bytes(vec![1, 2, 3, 4]);
        assert_eq!(b.remaining(), 4);
        b.read_byte().unwrap();
        assert_eq!(b.read_pos(), 1);
        assert_eq!(b.remaining(), 3);
        b.rewind();
        assert_eq!(b.read_pos(), 0);
    }

    #[test]
    fn sequential_var_ints_do_not_interfere() {
        let mut b = PacketBuffer::new();
        b.write_var_int(300);
        b.write_var_int(5);
        b.write_var_int(-3);
        b.rewind();
        assert_eq!(b.read_var_int().unwrap(), 300);
        assert_eq!(b.read_var_int().unwrap(), 5);
        assert_eq!(b.read_var_int().unwrap(), -3);
    }
}
