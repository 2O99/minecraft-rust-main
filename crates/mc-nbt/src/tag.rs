//! The twelve NBT tag types — port of `net.minecraft.nbt.NBTBase` and subclasses.
//!
//! Type ids match `NBTBase.NBTTypes`:
//! `["END","BYTE","SHORT","INT","LONG","FLOAT","DOUBLE","BYTE[]","STRING","LIST","COMPOUND","INT[]"]`

use crate::error::{NbtError, NbtResult};
use crate::java_utf8;
use crate::tracker::NbtSizeTracker;
use byteorder::{BigEndian, ReadBytesExt, WriteBytesExt};
use std::io::{Read, Write};

/// NBT type ids, from `NBTBase.NBTTypes`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagType {
    End = 0,
    Byte = 1,
    Short = 2,
    Int = 3,
    Long = 4,
    Float = 5,
    Double = 6,
    ByteArray = 7,
    String = 8,
    List = 9,
    Compound = 10,
    IntArray = 11,
}

impl TagType {
    /// `NBTBase.func_150284_a` — build an empty tag of this type.
    pub fn empty_tag(self) -> NbtTag {
        match self {
            TagType::End => NbtTag::End,
            TagType::Byte => NbtTag::Byte(0),
            TagType::Short => NbtTag::Short(0),
            TagType::Int => NbtTag::Int(0),
            TagType::Long => NbtTag::Long(0),
            TagType::Float => NbtTag::Float(0.0),
            TagType::Double => NbtTag::Double(0.0),
            TagType::ByteArray => NbtTag::ByteArray(Vec::new()),
            TagType::String => NbtTag::String(String::new()),
            TagType::List => NbtTag::List(NbtList::new()),
            TagType::Compound => NbtTag::Compound(NbtCompound::new()),
            TagType::IntArray => NbtTag::IntArray(Vec::new()),
        }
    }

    pub fn from_id(id: u8) -> NbtResult<Self> {
        match id {
            0 => Ok(TagType::End),
            1 => Ok(TagType::Byte),
            2 => Ok(TagType::Short),
            3 => Ok(TagType::Int),
            4 => Ok(TagType::Long),
            5 => Ok(TagType::Float),
            6 => Ok(TagType::Double),
            7 => Ok(TagType::ByteArray),
            8 => Ok(TagType::String),
            9 => Ok(TagType::List),
            10 => Ok(TagType::Compound),
            11 => Ok(TagType::IntArray),
            _ => Err(NbtError::UnknownTagType { id }),
        }
    }
}

/// A dynamically-typed NBT value.
#[derive(Debug, Clone, PartialEq)]
pub enum NbtTag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(NbtList),
    Compound(NbtCompound),
    IntArray(Vec<i32>),
}

impl NbtTag {
    /// `NBTBase.getId`
    pub fn type_id(&self) -> u8 {
        match self {
            NbtTag::End => 0,
            NbtTag::Byte(_) => 1,
            NbtTag::Short(_) => 2,
            NbtTag::Int(_) => 3,
            NbtTag::Long(_) => 4,
            NbtTag::Float(_) => 5,
            NbtTag::Double(_) => 6,
            NbtTag::ByteArray(_) => 7,
            NbtTag::String(_) => 8,
            NbtTag::List(_) => 9,
            NbtTag::Compound(_) => 10,
            NbtTag::IntArray(_) => 11,
        }
    }

    pub fn tag_type(&self) -> TagType {
        TagType::from_id(self.type_id()).expect("internal type ids are always valid")
    }

    /// `NBTBase.copy`
    pub fn copy(&self) -> NbtTag {
        self.clone()
    }

    /// Read the payload of an already-typed tag (name already consumed).
    ///
    /// Ported from `NBTBase.func_152446_a`.
    pub fn read_payload<R: Read>(
        &mut self,
        input: &mut R,
        depth: u32,
        tracker: &mut NbtSizeTracker,
    ) -> NbtResult<()> {
        match self {
            NbtTag::End => {}
            NbtTag::Byte(v) => {
                *v = input.read_i8()?;
                tracker.track(8)?;
            }
            NbtTag::Short(v) => {
                *v = input.read_i16::<BigEndian>()?;
                tracker.track(16)?;
            }
            NbtTag::Int(v) => {
                *v = input.read_i32::<BigEndian>()?;
                tracker.track(32)?;
            }
            NbtTag::Long(v) => {
                *v = input.read_i64::<BigEndian>()?;
                tracker.track(64)?;
            }
            NbtTag::Float(v) => {
                *v = input.read_f32::<BigEndian>()?;
                tracker.track(32)?;
            }
            NbtTag::Double(v) => {
                *v = input.read_f64::<BigEndian>()?;
                tracker.track(64)?;
            }
            NbtTag::ByteArray(v) => {
                let len = input.read_i32::<BigEndian>()?;
                if len < 0 {
                    return Err(NbtError::InvalidUtf8("negative array length"));
                }
                let len = len as usize;
                tracker.track(8 * len as u64 + 32)?;
                let mut buf = vec![0u8; len];
                input.read_exact(&mut buf)?;
                *v = buf;
            }
            NbtTag::String(v) => {
                *v = java_utf8::read_utf(input)?;
                tracker.track(16 * v.len() as u64)?;
            }
            NbtTag::List(v) => v.read_payload(input, depth, tracker)?,
            NbtTag::Compound(v) => v.read_payload(input, depth, tracker)?,
            NbtTag::IntArray(v) => {
                let len = input.read_i32::<BigEndian>()?;
                if len < 0 {
                    return Err(NbtError::InvalidUtf8("negative array length"));
                }
                let len = len as usize;
                tracker.track(32 * len as u64 + 32)?;
                let mut buf = Vec::with_capacity(len);
                for _ in 0..len {
                    buf.push(input.read_i32::<BigEndian>()?);
                }
                *v = buf;
            }
        }
        Ok(())
    }

    /// Write the payload of this tag (name and type handled by the caller).
    ///
    /// Ported from `NBTBase.write`.
    pub fn write_payload<W: Write>(&self, out: &mut W) -> NbtResult<()> {
        match self {
            NbtTag::End => {}
            NbtTag::Byte(v) => out.write_i8(*v)?,
            NbtTag::Short(v) => out.write_i16::<BigEndian>(*v)?,
            NbtTag::Int(v) => out.write_i32::<BigEndian>(*v)?,
            NbtTag::Long(v) => out.write_i64::<BigEndian>(*v)?,
            NbtTag::Float(v) => out.write_f32::<BigEndian>(*v)?,
            NbtTag::Double(v) => out.write_f64::<BigEndian>(*v)?,
            NbtTag::ByteArray(v) => {
                out.write_i32::<BigEndian>(v.len() as i32)?;
                out.write_all(v)?;
            }
            NbtTag::String(v) => java_utf8::write_utf(out, v)?,
            NbtTag::List(v) => v.write_payload(out)?,
            NbtTag::Compound(v) => v.write_payload(out)?,
            NbtTag::IntArray(v) => {
                out.write_i32::<BigEndian>(v.len() as i32)?;
                for &i in v {
                    out.write_i32::<BigEndian>(i)?;
                }
            }
        }
        Ok(())
    }

    // --- Typed accessors, mirroring the NBTPrimitive widening contract. ---

    pub fn as_byte(&self) -> Option<i8> {
        match self {
            NbtTag::Byte(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_short(&self) -> Option<i16> {
        match self {
            NbtTag::Short(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_int(&self) -> Option<i32> {
        match self {
            NbtTag::Int(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_long(&self) -> Option<i64> {
        match self {
            NbtTag::Long(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_float(&self) -> Option<f32> {
        match self {
            NbtTag::Float(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_double(&self) -> Option<f64> {
        match self {
            NbtTag::Double(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            NbtTag::String(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_compound(&self) -> Option<&NbtCompound> {
        match self {
            NbtTag::Compound(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<&NbtList> {
        match self {
            NbtTag::List(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_byte_array(&self) -> Option<&[u8]> {
        match self {
            NbtTag::ByteArray(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_int_array(&self) -> Option<&[i32]> {
        match self {
            NbtTag::IntArray(v) => Some(v),
            _ => None,
        }
    }
}

/// An ordered list of NBT tags, all of the same type.
///
/// Ported from `net.minecraft.nbt.NBTTagList`.
#[derive(Debug, Clone, PartialEq)]
pub struct NbtList {
    tag_type: u8,
    items: Vec<NbtTag>,
}

impl NbtList {
    pub const ID: u8 = 9;

    /// Create an empty list. Vanilla starts with `tagType = 0` and infers it on
    /// write from the first element; an empty list stays type 0.
    pub fn new() -> Self {
        Self {
            tag_type: 0,
            items: Vec::new(),
        }
    }

    /// Create a list constrained to a specific element type.
    pub fn with_type(ty: TagType) -> Self {
        Self {
            tag_type: ty as u8,
            items: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn element_type(&self) -> u8 {
        self.tag_type
    }

    pub fn iter(&self) -> std::slice::Iter<'_, NbtTag> {
        self.items.iter()
    }

    pub fn get(&self, index: usize) -> Option<&NbtTag> {
        self.items.get(index)
    }

    /// Append a tag, pinning the element type if this is the first element.
    pub fn push(&mut self, tag: NbtTag) -> NbtResult<()> {
        let id = tag.type_id();
        if id == 0 {
            return Err(NbtError::UnknownTagType { id: 0 });
        }
        if self.items.is_empty() {
            self.tag_type = id;
        } else if self.tag_type != id {
            return Err(NbtError::ListTypeMismatch {
                expected: self.tag_type,
                found: id,
            });
        }
        self.items.push(tag);
        Ok(())
    }

    pub fn push_byte(&mut self, v: i8) -> NbtResult<()> {
        self.push(NbtTag::Byte(v))
    }
    pub fn push_short(&mut self, v: i16) -> NbtResult<()> {
        self.push(NbtTag::Short(v))
    }
    pub fn push_int(&mut self, v: i32) -> NbtResult<()> {
        self.push(NbtTag::Int(v))
    }
    pub fn push_long(&mut self, v: i64) -> NbtResult<()> {
        self.push(NbtTag::Long(v))
    }
    pub fn push_float(&mut self, v: f32) -> NbtResult<()> {
        self.push(NbtTag::Float(v))
    }
    pub fn push_double(&mut self, v: f64) -> NbtResult<()> {
        self.push(NbtTag::Double(v))
    }
    pub fn push_string(&mut self, v: impl Into<String>) -> NbtResult<()> {
        self.push(NbtTag::String(v.into()))
    }
    pub fn push_byte_array(&mut self, v: Vec<u8>) -> NbtResult<()> {
        self.push(NbtTag::ByteArray(v))
    }
    pub fn push_int_array(&mut self, v: Vec<i32>) -> NbtResult<()> {
        self.push(NbtTag::IntArray(v))
    }
    pub fn push_compound(&mut self, v: NbtCompound) -> NbtResult<()> {
        self.push(NbtTag::Compound(v))
    }
    pub fn push_list(&mut self, v: NbtList) -> NbtResult<()> {
        self.push(NbtTag::List(v))
    }

    pub(crate) fn read_payload<R: Read>(
        &mut self,
        input: &mut R,
        depth: u32,
        tracker: &mut NbtSizeTracker,
    ) -> NbtResult<()> {
        if depth > crate::MAX_DEPTH {
            return Err(NbtError::MaxDepthExceeded {
                max: crate::MAX_DEPTH,
            });
        }
        tracker.track(8)?;
        self.tag_type = input.read_u8()?;
        let len = input.read_i32::<BigEndian>()?;
        if len < 0 {
            return Err(NbtError::InvalidUtf8("negative list length"));
        }
        self.items = Vec::with_capacity(len as usize);
        let element_type = TagType::from_id(self.tag_type)?;
        for _ in 0..len {
            let mut tag = element_type.empty_tag();
            tag.read_payload(input, depth + 1, tracker)?;
            self.items.push(tag);
        }
        Ok(())
    }

    pub(crate) fn write_payload<W: Write>(&self, out: &mut W) -> NbtResult<()> {
        // Vanilla infers the type from the first element on write.
        let type_id = if self.items.is_empty() {
            0
        } else {
            self.items[0].type_id()
        };
        out.write_u8(type_id)?;
        out.write_i32::<BigEndian>(self.items.len() as i32)?;
        for item in &self.items {
            item.write_payload(out)?;
        }
        Ok(())
    }
}

impl Default for NbtList {
    fn default() -> Self {
        Self::new()
    }
}

/// A map of named NBT tags.
///
/// Ported from `net.minecraft.nbt.NBTTagCompound`.
///
/// Insertion order is preserved because vanilla iterates a `LinkedHashMap`-like
/// `HashMap`; for Anvil round-tripping the byte order of keys matters for
/// reproducible output, so a `Vec` of pairs is used here instead of a hash map.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NbtCompound {
    entries: Vec<(String, NbtTag)>,
}

impl NbtCompound {
    pub const ID: u8 = 10;

    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, key: &str) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }

    pub fn get(&self, key: &str) -> Option<&NbtTag> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut NbtTag> {
        self.entries
            .iter_mut()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    /// Insert or replace a named tag, preserving position on replace.
    pub fn put(&mut self, key: impl Into<String>, tag: NbtTag) {
        let key = key.into();
        if let Some((_, v)) = self.entries.iter_mut().find(|(k, _)| *k == key) {
            *v = tag;
        } else {
            self.entries.push((key, tag));
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<NbtTag> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(pos).1)
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &NbtTag)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    // --- Convenience putters ---

    pub fn put_byte(&mut self, key: impl Into<String>, v: i8) {
        self.put(key, NbtTag::Byte(v));
    }
    pub fn put_short(&mut self, key: impl Into<String>, v: i16) {
        self.put(key, NbtTag::Short(v));
    }
    pub fn put_int(&mut self, key: impl Into<String>, v: i32) {
        self.put(key, NbtTag::Int(v));
    }
    pub fn put_long(&mut self, key: impl Into<String>, v: i64) {
        self.put(key, NbtTag::Long(v));
    }
    pub fn put_float(&mut self, key: impl Into<String>, v: f32) {
        self.put(key, NbtTag::Float(v));
    }
    pub fn put_double(&mut self, key: impl Into<String>, v: f64) {
        self.put(key, NbtTag::Double(v));
    }
    pub fn put_string(&mut self, key: impl Into<String>, v: impl Into<String>) {
        self.put(key, NbtTag::String(v.into()));
    }
    pub fn put_byte_array(&mut self, key: impl Into<String>, v: Vec<u8>) {
        self.put(key, NbtTag::ByteArray(v));
    }
    pub fn put_int_array(&mut self, key: impl Into<String>, v: Vec<i32>) {
        self.put(key, NbtTag::IntArray(v));
    }
    pub fn put_compound(&mut self, key: impl Into<String>, v: NbtCompound) {
        self.put(key, NbtTag::Compound(v));
    }
    pub fn put_list(&mut self, key: impl Into<String>, v: NbtList) {
        self.put(key, NbtTag::List(v));
    }

    /// Vanilla booleans are stored as TAG_Byte 0/1.
    pub fn put_bool(&mut self, key: impl Into<String>, v: bool) {
        self.put_byte(key, v as i8);
    }

    // --- Typed getters with vanilla's "hasKey" style fallback ---

    pub fn get_byte(&self, key: &str) -> Option<i8> {
        self.get(key)?.as_byte()
    }
    pub fn get_short(&self, key: &str) -> Option<i16> {
        self.get(key)?.as_short()
    }
    pub fn get_int(&self, key: &str) -> Option<i32> {
        self.get(key)?.as_int()
    }
    pub fn get_long(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_long()
    }
    pub fn get_float(&self, key: &str) -> Option<f32> {
        self.get(key)?.as_float()
    }
    pub fn get_double(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_double()
    }
    pub fn get_string(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }
    pub fn get_compound(&self, key: &str) -> Option<&NbtCompound> {
        self.get(key)?.as_compound()
    }
    pub fn get_list(&self, key: &str) -> Option<&NbtList> {
        self.get(key)?.as_list()
    }
    pub fn get_byte_array(&self, key: &str) -> Option<&[u8]> {
        self.get(key)?.as_byte_array()
    }
    pub fn get_int_array(&self, key: &str) -> Option<&[i32]> {
        self.get(key)?.as_int_array()
    }
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        Some(self.get_byte(key)? != 0)
    }

    /// `NBTTagCompound.copy`
    pub fn copy(&self) -> NbtCompound {
        self.clone()
    }

    pub(crate) fn read_payload<R: Read>(
        &mut self,
        input: &mut R,
        depth: u32,
        tracker: &mut NbtSizeTracker,
    ) -> NbtResult<()> {
        if depth > crate::MAX_DEPTH {
            return Err(NbtError::MaxDepthExceeded {
                max: crate::MAX_DEPTH,
            });
        }
        self.entries.clear();
        loop {
            let type_id = input.read_u8()?;
            if type_id == 0 {
                break;
            }
            let name = java_utf8::read_utf(input)?;
            tracker.track(16 * name.len() as u64)?;
            let mut tag = TagType::from_id(type_id)?.empty_tag();
            tag.read_payload(input, depth + 1, tracker)?;
            self.entries.push((name, tag));
        }
        Ok(())
    }

    pub(crate) fn write_payload<W: Write>(&self, out: &mut W) -> NbtResult<()> {
        for (key, tag) in &self.entries {
            out.write_u8(tag.type_id())?;
            java_utf8::write_utf(out, key)?;
            tag.write_payload(out)?;
        }
        out.write_u8(0)?; // TAG_End terminator
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn type_ids_match_nbt_types_table() {
        assert_eq!(NbtTag::End.type_id(), 0);
        assert_eq!(NbtTag::Byte(0).type_id(), 1);
        assert_eq!(NbtTag::Short(0).type_id(), 2);
        assert_eq!(NbtTag::Int(0).type_id(), 3);
        assert_eq!(NbtTag::Long(0).type_id(), 4);
        assert_eq!(NbtTag::Float(0.0).type_id(), 5);
        assert_eq!(NbtTag::Double(0.0).type_id(), 6);
        assert_eq!(NbtTag::ByteArray(vec![]).type_id(), 7);
        assert_eq!(NbtTag::String(String::new()).type_id(), 8);
        assert_eq!(NbtTag::List(NbtList::new()).type_id(), 9);
        assert_eq!(NbtTag::Compound(NbtCompound::new()).type_id(), 10);
        assert_eq!(NbtTag::IntArray(vec![]).type_id(), 11);
    }

    #[test]
    fn unknown_type_id_rejected() {
        assert!(TagType::from_id(12).is_err());
        assert!(TagType::from_id(255).is_err());
    }

    #[test]
    fn big_endian_int_encoding() {
        let mut buf = Vec::new();
        NbtTag::Int(0x01020304).write_payload(&mut buf).unwrap();
        assert_eq!(buf, vec![0x01, 0x02, 0x03, 0x04]);
    }

    #[test]
    fn big_endian_long_encoding() {
        let mut buf = Vec::new();
        NbtTag::Long(1).write_payload(&mut buf).unwrap();
        assert_eq!(buf, vec![0, 0, 0, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn float_encoding_preserves_bits() {
        let v: f32 = 0.49823147;
        let mut buf = Vec::new();
        NbtTag::Float(v).write_payload(&mut buf).unwrap();
        let mut cursor = Cursor::new(buf);
        let mut tag = NbtTag::Float(0.0);
        tag.read_payload(&mut cursor, 0, &mut NbtSizeTracker::unlimited())
            .unwrap();
        assert_eq!(tag, NbtTag::Float(v));
    }

    #[test]
    fn byte_array_roundtrip() {
        let data: Vec<u8> = (0..=255).collect();
        let mut buf = Vec::new();
        NbtTag::ByteArray(data.clone())
            .write_payload(&mut buf)
            .unwrap();
        assert_eq!(&buf[0..4], &[0, 0, 1, 0]); // length 256
        let mut cursor = Cursor::new(buf);
        let mut tag = NbtTag::ByteArray(vec![]);
        tag.read_payload(&mut cursor, 0, &mut NbtSizeTracker::unlimited())
            .unwrap();
        assert_eq!(tag, NbtTag::ByteArray(data));
    }

    #[test]
    fn int_array_roundtrip() {
        let data = vec![-1i32, 0, 1, i32::MAX, i32::MIN];
        let mut buf = Vec::new();
        NbtTag::IntArray(data.clone())
            .write_payload(&mut buf)
            .unwrap();
        let mut cursor = Cursor::new(buf);
        let mut tag = NbtTag::IntArray(vec![]);
        tag.read_payload(&mut cursor, 0, &mut NbtSizeTracker::unlimited())
            .unwrap();
        assert_eq!(tag, NbtTag::IntArray(data));
    }

    #[test]
    fn compound_roundtrip_preserves_keys() {
        let mut c = NbtCompound::new();
        c.put_int("a", 1);
        c.put_string("b", "two");
        c.put_double("c", 3.5);

        let mut buf = Vec::new();
        c.write_payload(&mut buf).unwrap();
        let mut cursor = Cursor::new(buf);
        let mut decoded = NbtCompound::new();
        decoded
            .read_payload(&mut cursor, 0, &mut NbtSizeTracker::unlimited())
            .unwrap();

        assert_eq!(decoded, c);
        assert_eq!(decoded.get_int("a"), Some(1));
        assert_eq!(decoded.get_string("b"), Some("two"));
        assert_eq!(decoded.get_double("c"), Some(3.5));
    }

    #[test]
    fn compound_put_replaces_in_place() {
        let mut c = NbtCompound::new();
        c.put_int("a", 1);
        c.put_int("b", 2);
        c.put_int("a", 99);
        assert_eq!(c.len(), 2);
        assert_eq!(c.get_int("a"), Some(99));
        // Order preserved: "a" still first.
        assert_eq!(c.keys().collect::<Vec<_>>(), vec!["a", "b"]);
    }

    #[test]
    fn compound_remove() {
        let mut c = NbtCompound::new();
        c.put_int("a", 1);
        assert_eq!(c.remove("a"), Some(NbtTag::Int(1)));
        assert!(c.is_empty());
        assert_eq!(c.remove("a"), None);
    }

    #[test]
    fn bool_stored_as_byte() {
        let mut c = NbtCompound::new();
        c.put_bool("flag", true);
        assert_eq!(c.get("flag"), Some(&NbtTag::Byte(1)));
        assert_eq!(c.get_bool("flag"), Some(true));
        c.put_bool("flag", false);
        assert_eq!(c.get_bool("flag"), Some(false));
    }

    #[test]
    fn empty_list_writes_type_zero() {
        let mut buf = Vec::new();
        NbtList::new().write_payload(&mut buf).unwrap();
        assert_eq!(buf, vec![0, 0, 0, 0, 0]);
    }

    #[test]
    fn list_infers_type_from_first_element() {
        let mut list = NbtList::new();
        list.push_long(1).unwrap();
        list.push_long(2).unwrap();
        let mut buf = Vec::new();
        list.write_payload(&mut buf).unwrap();
        assert_eq!(buf[0], 4); // TAG_Long
        assert_eq!(&buf[1..5], &[0, 0, 0, 2]);
    }

    #[test]
    fn list_rejects_mixed_types() {
        let mut list = NbtList::new();
        list.push_int(1).unwrap();
        assert!(matches!(
            list.push_string("nope"),
            Err(NbtError::ListTypeMismatch {
                expected: 3,
                found: 8
            })
        ));
    }

    #[test]
    fn list_roundtrip() {
        let mut list = NbtList::new();
        list.push_long(11).unwrap();
        list.push_long(12).unwrap();
        list.push_long(13).unwrap();
        let mut buf = Vec::new();
        list.write_payload(&mut buf).unwrap();
        let mut cursor = Cursor::new(buf);
        let mut decoded = NbtList::new();
        decoded
            .read_payload(&mut cursor, 0, &mut NbtSizeTracker::unlimited())
            .unwrap();
        assert_eq!(decoded, list);
        assert_eq!(decoded.len(), 3);
    }

    #[test]
    fn nested_compound_in_list_roundtrip() {
        let mut inner = NbtCompound::new();
        inner.put_string("k", "v");
        let mut list = NbtList::new();
        list.push_compound(inner.clone()).unwrap();
        list.push_compound(inner.clone()).unwrap();

        let mut buf = Vec::new();
        list.write_payload(&mut buf).unwrap();
        let mut cursor = Cursor::new(buf);
        let mut decoded = NbtList::new();
        decoded
            .read_payload(&mut cursor, 0, &mut NbtSizeTracker::unlimited())
            .unwrap();
        assert_eq!(decoded, list);
    }

    #[test]
    fn depth_limit_enforced_on_list() {
        let mut buf = Vec::new();
        // Write a list whose payload claims type Compound, then nest deeply.
        buf.push(10);
        buf.extend_from_slice(&[0, 0, 0, 0, 0]); // 0 elements
        let mut cursor = Cursor::new(buf);
        let mut list = NbtList::new();
        // Depth already past the cap.
        assert!(
            list.read_payload(
                &mut cursor,
                crate::MAX_DEPTH + 1,
                &mut NbtSizeTracker::unlimited()
            )
            .is_err()
        );
    }

    #[test]
    fn typed_getters_return_none_on_wrong_type() {
        let mut c = NbtCompound::new();
        c.put_int("a", 1);
        assert_eq!(c.get_string("a"), None);
        assert_eq!(c.get_byte("a"), None);
        assert_eq!(c.get_int("missing"), None);
    }
}
