//! Java's "modified UTF-8", used by `DataOutput.writeUTF` / `DataInput.readUTF`.
//!
//! NBT strings are **not** standard UTF-8. `DataOutput.writeUTF` uses a variant
//! that differs in two ways, and both are observable in real world files:
//!
//! 1. `U+0000` is encoded as `0xC0 0x80` (two bytes) rather than `0x00`, so the
//!    byte stream contains no NUL bytes.
//! 2. Characters above the BMP are encoded as CESU-8: each UTF-16 surrogate
//!    half is encoded separately as a 3-byte sequence, giving 6 bytes per
//!    astral character instead of 4.
//!
//! A length prefix in bytes (u16, big-endian) precedes the payload, and the
//! payload is capped at 65535 bytes.
//!
//! Using `String::as_bytes` / `str::from_utf8` here would silently corrupt
//! any tag containing an emoji, a NUL, or an unpaired surrogate.

use crate::error::{NbtError, NbtResult};
use byteorder::{BigEndian, ReadBytesExt, WriteBytesExt};
use std::io::{Read, Write};

/// Write a string in modified UTF-8 with a u16 length prefix.
///
/// Ported from `DataOutput.writeUTF`.
pub fn write_utf<W: Write>(out: &mut W, s: &str) -> NbtResult<()> {
    let bytes = encode(s)?;
    if bytes.len() > u16::MAX as usize {
        return Err(NbtError::StringTooLong { len: bytes.len() });
    }
    out.write_u16::<BigEndian>(bytes.len() as u16)?;
    out.write_all(&bytes)?;
    Ok(())
}

/// Read a string in modified UTF-8 with a u16 length prefix.
///
/// Ported from `DataInput.readUTF`.
pub fn read_utf<R: Read>(input: &mut R) -> NbtResult<String> {
    let len = input.read_u16::<BigEndian>()? as usize;
    let mut buf = vec![0u8; len];
    input.read_exact(&mut buf)?;
    decode(&buf)
}

/// Encode a Rust `str` as modified UTF-8, without a length prefix.
pub fn encode(s: &str) -> NbtResult<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() + 8);
    for ch in s.chars() {
        let cp = ch as u32;
        match cp {
            // U+0000 → two-byte form.
            0 => out.extend_from_slice(&[0xC0, 0x80]),
            // Single byte: 0x0001..=0x007F
            0x01..=0x7F => out.push(cp as u8),
            // Two bytes: 0x0080..=0x07FF (also covers 0x0000 handled above)
            0x80..=0x07FF => {
                out.push(0xC0 | (cp >> 6) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            // Three bytes: BMP characters, excluding surrogates.
            0x0800..=0xD7FF | 0xE000..=0xFFFF => {
                out.push(0xE0 | (cp >> 12) as u8);
                out.push(0x80 | ((cp >> 6) & 0x3F) as u8);
                out.push(0x80 | (cp & 0x3F) as u8);
            }
            // Astral: CESU-8 — encode the surrogate pair separately.
            0x10000..=0x10FFFF => {
                let v = cp - 0x10000;
                let high = 0xD800 + (v >> 10);
                let low = 0xDC00 + (v & 0x3FF);
                for surrogate in [high, low] {
                    out.push(0xE0 | (surrogate >> 12) as u8);
                    out.push(0x80 | ((surrogate >> 6) & 0x3F) as u8);
                    out.push(0x80 | (surrogate & 0x3F) as u8);
                }
            }
            // Unpaired surrogate in the source — cannot be represented.
            0xD800..=0xDFFF => {
                return Err(NbtError::InvalidUtf8("unpaired surrogate in input"));
            }
            _ => unreachable!("char is always a valid scalar value"),
        }
    }
    Ok(out)
}

/// Decode modified UTF-8 into a Rust `String`.
///
/// Accepts CESU-8 surrogate pairs, and maps the two-byte NUL encoding back to
/// `U+0000`.
pub fn decode(bytes: &[u8]) -> NbtResult<String> {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b1 = bytes[i];
        match b1 {
            // 0xxxxxxx — but 0x00 is invalid in modified UTF-8.
            0x00 => return Err(NbtError::InvalidUtf8("bare NUL byte")),
            0x01..=0x7F => {
                out.push(b1 as char);
                i += 1;
            }
            // 110xxxxx 10xxxxxx
            0xC0..=0xDF => {
                if i + 1 >= bytes.len() {
                    return Err(NbtError::UnexpectedEof);
                }
                let b2 = bytes[i + 1];
                if b2 & 0xC0 != 0x80 {
                    return Err(NbtError::InvalidUtf8("bad continuation byte"));
                }
                let cp = ((b1 as u32 & 0x1F) << 6) | (b2 as u32 & 0x3F);
                // 0xC0 0x80 is the encoded NUL.
                if b1 == 0xC0 && b2 == 0x80 {
                    out.push('\0');
                } else {
                    match char::from_u32(cp) {
                        Some(c) => out.push(c),
                        None => return Err(NbtError::InvalidUtf8("invalid two-byte sequence")),
                    }
                }
                i += 2;
            }
            // 1110xxxx 10xxxxxx 10xxxxxx
            0xE0..=0xEF => {
                if i + 2 >= bytes.len() {
                    return Err(NbtError::UnexpectedEof);
                }
                let b2 = bytes[i + 1];
                let b3 = bytes[i + 2];
                if b2 & 0xC0 != 0x80 || b3 & 0xC0 != 0x80 {
                    return Err(NbtError::InvalidUtf8("bad continuation byte"));
                }
                let cp =
                    ((b1 as u32 & 0x0F) << 12) | ((b2 as u32 & 0x3F) << 6) | (b3 as u32 & 0x3F);

                if (0xD800..0xDC00).contains(&cp) {
                    // High surrogate: must be followed by a low surrogate.
                    if i + 5 >= bytes.len() {
                        return Err(NbtError::UnexpectedEof);
                    }
                    let b4 = bytes[i + 3];
                    let b5 = bytes[i + 4];
                    let b6 = bytes[i + 5];
                    if b4 & 0xF0 != 0xE0 || b5 & 0xC0 != 0x80 || b6 & 0xC0 != 0x80 {
                        return Err(NbtError::InvalidUtf8("high surrogate not followed by low"));
                    }
                    let low =
                        ((b4 as u32 & 0x0F) << 12) | ((b5 as u32 & 0x3F) << 6) | (b6 as u32 & 0x3F);
                    if !(0xDC00..0xE000).contains(&low) {
                        return Err(NbtError::InvalidUtf8("invalid low surrogate"));
                    }
                    let combined = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
                    match char::from_u32(combined) {
                        Some(c) => out.push(c),
                        None => return Err(NbtError::InvalidUtf8("invalid surrogate pair")),
                    }
                    i += 6;
                } else if (0xDC00..0xE000).contains(&cp) {
                    return Err(NbtError::InvalidUtf8("unpaired low surrogate"));
                } else {
                    match char::from_u32(cp) {
                        Some(c) => out.push(c),
                        None => return Err(NbtError::InvalidUtf8("invalid three-byte sequence")),
                    }
                    i += 3;
                }
            }
            _ => return Err(NbtError::InvalidUtf8("invalid leading byte")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn ascii_roundtrip() {
        for s in ["", "hello", "Bananrama", "a"] {
            let encoded = encode(s).unwrap();
            assert_eq!(decode(&encoded).unwrap(), s);
        }
    }

    #[test]
    fn nul_is_encoded_as_c0_80() {
        let encoded = encode("\0").unwrap();
        assert_eq!(encoded, vec![0xC0, 0x80]);
        assert!(!encoded.contains(&0x00), "must contain no NUL bytes");
        assert_eq!(decode(&encoded).unwrap(), "\0");
    }

    #[test]
    fn nul_inside_string_survives() {
        let s = "a\0b";
        let encoded = encode(s).unwrap();
        assert_eq!(encoded, vec![b'a', 0xC0, 0x80, b'b']);
        assert_eq!(decode(&encoded).unwrap(), s);
    }

    #[test]
    fn differs_from_standard_utf8_for_nul() {
        // This is the whole reason this module exists.
        assert_eq!("\0".as_bytes(), &[0x00]);
        assert_eq!(encode("\0").unwrap(), vec![0xC0, 0x80]);
    }

    #[test]
    fn astral_character_uses_cesu8_six_bytes() {
        // U+1F600 GRINNING FACE: 4 bytes in UTF-8, 6 in CESU-8.
        let s = "\u{1F600}";
        assert_eq!(s.len(), 4);
        let encoded = encode(s).unwrap();
        assert_eq!(encoded.len(), 6, "CESU-8 uses 6 bytes");
        assert_eq!(decode(&encoded).unwrap(), s);
    }

    #[test]
    fn cesu8_matches_expected_bytes() {
        // U+1F600 → surrogates D83D DE00 → ED A0 BD ED B8 80
        assert_eq!(
            encode("\u{1F600}").unwrap(),
            vec![0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80]
        );
    }

    #[test]
    fn two_byte_range() {
        for cp in [0x80u32, 0x7FF, 0xE9] {
            let c = char::from_u32(cp).unwrap();
            let s = c.to_string();
            assert_eq!(decode(&encode(&s).unwrap()).unwrap(), s);
        }
    }

    #[test]
    fn three_byte_bmp_range() {
        for cp in [0x800u32, 0x4E2D, 0xD7FF, 0xE000, 0xFFFF] {
            let c = char::from_u32(cp).unwrap();
            let s = c.to_string();
            assert_eq!(decode(&encode(&s).unwrap()).unwrap(), s);
        }
    }

    #[test]
    fn length_prefix_is_big_endian_u16() {
        let mut buf = Vec::new();
        write_utf(&mut buf, "hi").unwrap();
        assert_eq!(buf, vec![0, 2, b'h', b'i']);
    }

    #[test]
    fn write_read_roundtrip_with_prefix() {
        let mut buf = Vec::new();
        write_utf(&mut buf, "test string").unwrap();
        let mut cursor = Cursor::new(buf);
        assert_eq!(read_utf(&mut cursor).unwrap(), "test string");
    }

    #[test]
    fn empty_string_has_zero_length_prefix() {
        let mut buf = Vec::new();
        write_utf(&mut buf, "").unwrap();
        assert_eq!(buf, vec![0, 0]);
    }

    #[test]
    fn oversized_string_is_rejected() {
        let long: String = "a".repeat(70000);
        let mut buf = Vec::new();
        assert!(matches!(
            write_utf(&mut buf, &long),
            Err(NbtError::StringTooLong { .. })
        ));
    }

    #[test]
    fn bare_nul_byte_is_rejected() {
        assert!(matches!(
            decode(&[0x00]),
            Err(NbtError::InvalidUtf8("bare NUL byte"))
        ));
    }

    #[test]
    fn truncated_sequence_is_rejected() {
        assert!(matches!(
            decode(&[0xE0, 0x80]),
            Err(NbtError::UnexpectedEof)
        ));
        assert!(matches!(decode(&[0xC0]), Err(NbtError::UnexpectedEof)));
    }

    #[test]
    fn unpaired_surrogate_is_rejected() {
        // Lone high surrogate, no low surrogate follows.
        assert!(decode(&[0xED, 0xA0, 0xBD]).is_err());
        // Lone low surrogate.
        assert!(matches!(
            decode(&[0xED, 0xB8, 0x80]),
            Err(NbtError::InvalidUtf8("unpaired low surrogate"))
        ));
    }

    #[test]
    fn java_specific_max_boundary() {
        // 65535 bytes is the limit; 65536 is not.
        let ok: String = "a".repeat(65535);
        assert!(encode(&ok).unwrap().len() == 65535);
        let mut buf = Vec::new();
        assert!(write_utf(&mut buf, &ok).is_ok());

        let too_long: String = "a".repeat(65536);
        let mut buf2 = Vec::new();
        assert!(write_utf(&mut buf2, &too_long).is_err());
    }

    #[test]
    fn mixed_content_roundtrip() {
        let s = "Hello, 世界! \u{1F600} \0 end";
        let encoded = encode(s).unwrap();
        assert_eq!(decode(&encoded).unwrap(), s);
    }
}
