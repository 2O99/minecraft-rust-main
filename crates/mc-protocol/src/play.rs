//! PLAY-state packets — port of the protocol 5 packet classes in
//! `net.minecraft.network.play.server` (`S00PacketKeepAlive` …
//! `S40PacketDisconnect`) and `net.minecraft.network.play.client`
//! (`C00PacketKeepAlive` … `C17PacketCustomPayload`).
//!
//! [`ServerPacket::decode`] reads a clientbound packet the way that class's
//! `readPacketData` does, and [`ClientPacket::encode`] writes a serverbound
//! packet the way its `writePacketData` does. The opposite directions,
//! [`ServerPacket::encode`] and [`ClientPacket::decode`], mirror the other
//! half of each class (the server's view) for tests and mock servers. Packet
//! ids are positions in the `EnumConnectionState.PLAY` registry, the same
//! numbers as [`crate::packet`].
//!
//! # Fidelity notes
//!
//! - **Framing errors are `MessageDeserializer.decode`'s.** An id the registry
//!   has no class for is [`PlayError::UnknownPacket`] ("Bad packet id"), and
//!   bytes left after `readPacketData` are [`PlayError::TrailingBytes`]
//!   ("Packet was larger than I expected"). Nothing here panics on input.
//! - **Signedness follows the Java read call**: `readByte` → `i8`,
//!   `readUnsignedByte` → `u8`, `readShort` → `i16`. Where a field is wider or
//!   differently signed than the wire value, its doc comment says so, and
//!   encoding truncates the way `writeByte(int)` / `writeShort(int)` do.
//! - **Every count is checked before allocating.** Java trusts the wire
//!   (`new byte[n]`, `new ArrayList(n)`); here a count must fit in the bytes
//!   left in the packet, and a negative count is an error even where Java's
//!   `for (i < n)` loop would quietly read nothing (`S0C`, `S20`, `S37`,
//!   `S3E`) or Java skips the array (`S22`, `C17`).
//! - **Fixed point stays raw.** Entity positions are ×32, velocities ×8000,
//!   angles 256 steps per turn, sound positions ×8 and pitch ×63, and block
//!   hit offsets ×16; the `*_SCALE` constants hold the factors.
//! - **Chunk payloads are zlib** (`java.util.zip.Inflater`). Java inflates once
//!   into a zero-filled buffer of fixed size, so a short stream leaves zero
//!   padding instead of failing, and only a corrupt stream is an error ("Bad
//!   compressed data format"). Both behaviours are reproduced.
//! - **JSON and enums are not interpreted.** `S02` and `S40` keep the raw JSON
//!   that Java parses with `IChatComponent.Serializer` inside
//!   `readPacketData`; game types, difficulties, world types and statistic
//!   names stay as the wire values Java maps through `GameType.getByID`,
//!   `WorldType.parseWorldType` and `StatList`.
//! - **CheatBreaker's `PacketBuffer` differs from vanilla on bad strings**: its
//!   `readStringFromBuffer` prints the exception and returns `null` instead of
//!   throwing (for an over-long byte length without consuming the string
//!   bytes, so the rest of the packet is misread), and `writeStringToBuffer`
//!   writes nothing at all for a string over 32767 bytes. [`PacketBuffer`]
//!   returns an error in both cases. The fork's server-side
//!   `C01PacketChatMessage.readPacketData` strips `${jndi:ldap`
//!   (CVE-2021-44228), which [`ClientPacket::decode`] reproduces.

use crate::buf::{EncodeError, PacketBuffer, VarIntDecodeError};
use mc_nbt::NbtCompound;
use std::borrow::Cow;
use std::io::{self, Write};

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Why a PLAY packet could not be decoded or encoded.
///
/// Java has one failure path for all of these: an exception out of
/// `Packet.readPacketData` or `MessageDeserializer.decode`, which
/// `NetworkManager.exceptionCaught` turns into a disconnect. The variants keep
/// the causes apart.
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    /// A fixed-width or VarInt field could not be read, usually because the
    /// packet ended early (`PacketBuffer.readInt` and friends).
    #[error("read error: {0}")]
    Read(#[from] VarIntDecodeError),
    /// A string or NBT field failed (`PacketBuffer.readStringFromBuffer`,
    /// `writeStringToBuffer`, `readNBTTagCompoundFromBuffer`).
    #[error("string or NBT codec error: {0}")]
    Encode(#[from] EncodeError),
    /// zlib compression failed while encoding chunk data.
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    /// `MessageDeserializer.decode`: "Bad packet id", an id the
    /// `EnumConnectionState.PLAY` registry has no packet class for.
    #[error("Bad packet id {id}")]
    UnknownPacket { id: i32 },
    /// `MessageDeserializer.decode`: "Packet was larger than I expected",
    /// bytes left over after the packet's fields were read.
    #[error(
        "Packet was larger than I expected, found {extra} bytes extra whilst reading packet {id}"
    )]
    TrailingBytes { id: i32, extra: usize },
    /// The fields parsed but a value is unusable: a negative or oversized
    /// count, a corrupt zlib stream ("Bad compressed data format"), an unknown
    /// `DataWatcher` type, or a value the wire format cannot carry.
    #[error("bad packet data: {0}")]
    BadData(String),
}

fn bad(msg: impl Into<String>) -> PlayError {
    PlayError::BadData(msg.into())
}

// ---------------------------------------------------------------------------
// Fixed-point scales
// ---------------------------------------------------------------------------

/// Entity positions travel as `MathHelper.floor_double(pos * 32.0D)` and are
/// read back as `raw / 32.0D` (`NetHandlerPlayClient.handleEntityTeleport`).
pub const POSITION_SCALE: f64 = 32.0;

/// Velocities travel as `(int)(motion * 8000.0D)`, after the
/// `S12PacketEntityVelocity` constructor clamps them to ±3.9 blocks per tick.
pub const VELOCITY_SCALE: f64 = 8000.0;

/// Angles travel as one byte per full turn: `NetHandlerPlayClient` reads
/// `(float)(raw * 360) / 256.0F`.
pub const ANGLE_STEPS_PER_TURN: f32 = 256.0;

/// `S29PacketSoundEffect` positions are `(int)(pos * 8.0D)`, read back as
/// `raw / 8.0F`.
pub const SOUND_POSITION_SCALE: f32 = 8.0;

/// `S29PacketSoundEffect` pitch is `(int)(pitch * 63.0F)` clamped to 0..=255,
/// read back as `raw / 63.0F`.
pub const SOUND_PITCH_SCALE: f32 = 63.0;

/// `C08PacketPlayerBlockPlacement` hit offsets are `(int)(hit * 16.0F)` bytes,
/// read back as `raw / 16.0F`.
pub const HIT_SCALE: f32 = 16.0;

// ---------------------------------------------------------------------------
// Small wire helpers
// ---------------------------------------------------------------------------

/// `PacketBuffer.readUnsignedByte`.
fn read_ubyte(b: &mut PacketBuffer) -> Result<u8, PlayError> {
    Ok(b.read_byte()? as u8)
}

/// `PacketBuffer.readUnsignedShort`.
fn read_ushort(b: &mut PacketBuffer) -> Result<u16, PlayError> {
    Ok(b.read_short()? as u16)
}

/// `PacketBuffer.writeByte(int)` for a value Java holds unsigned.
fn write_ubyte(b: &mut PacketBuffer, v: u8) {
    b.write_byte(v as i8);
}

/// Check a wire count before allocating for it: it must not be negative, and
/// `n` elements of at least `min_bytes` each must fit in what is left of the
/// packet. Java instead allocates whatever the count says.
fn checked_count(
    n: i64,
    min_bytes: usize,
    b: &PacketBuffer,
    what: &str,
) -> Result<usize, PlayError> {
    if n < 0 {
        return Err(bad(format!("negative {what} count {n}")));
    }
    let needed = (n as u64).saturating_mul(min_bytes as u64);
    let remaining = b.remaining();
    if needed > remaining as u64 {
        return Err(bad(format!(
            "{what} count {n} needs at least {needed} bytes, only {remaining} left"
        )));
    }
    Ok(n as usize)
}

/// `MessageDeserializer.decode`: the packet must consume its whole payload.
fn check_consumed(id: i32, b: &PacketBuffer) -> Result<(), PlayError> {
    match b.remaining() {
        0 => Ok(()),
        extra => Err(PlayError::TrailingBytes { id, extra }),
    }
}

/// `String.substring(0, max)` on UTF-16 code units, as the `C01` constructor,
/// `C14PacketTabComplete.writePacketData` and `S0CPacketSpawnPlayer` apply it
/// before `writeStringToBuffer`. A surrogate pair cut in half leaves a lone
/// high surrogate, which `getBytes(Charsets.UTF_8)` turns into `?`.
fn truncate_utf16(s: &str, max_units: usize) -> Cow<'_, str> {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        let width = c.len_utf16();
        if units + width > max_units {
            let mut cut = s[..i].to_string();
            if units < max_units {
                cut.push('?');
            }
            return Cow::Owned(cut);
        }
        units += width;
    }
    Cow::Borrowed(s)
}

/// Four sign lines (`S33PacketUpdateSign` / `C12PacketUpdateSign`), each read
/// with `readStringFromBuffer(15)`.
fn read_sign_lines(b: &mut PacketBuffer) -> Result<[String; 4], PlayError> {
    Ok([
        b.read_string(15)?,
        b.read_string(15)?,
        b.read_string(15)?,
        b.read_string(15)?,
    ])
}

fn write_sign_lines(b: &mut PacketBuffer, lines: &[String; 4]) -> Result<(), PlayError> {
    for line in lines {
        b.write_string(line)?;
    }
    Ok(())
}

/// The ability flag byte of `S39PacketPlayerAbilities` and
/// `C13PacketPlayerAbilities.writePacketData`: 1 invulnerable, 2 flying,
/// 4 may fly, 8 creative.
fn ability_flags(invulnerable: bool, flying: bool, allow_flying: bool, creative: bool) -> i8 {
    let mut flags = 0;
    if invulnerable {
        flags |= 1;
    }
    if flying {
        flags |= 2;
    }
    if allow_flying {
        flags |= 4;
    }
    if creative {
        flags |= 8;
    }
    flags
}

/// A length that `writeShort` must carry as an unsigned 16-bit value
/// (`S34PacketMaps`, `S3FPacketCustomPayload`).
fn u16_len(len: usize, what: &str) -> Result<u16, PlayError> {
    u16::try_from(len)
        .map_err(|_| bad(format!("{what} of {len} bytes does not fit a short length")))
}

/// A count that `writeShort` must carry as a non-negative short.
fn i16_count(len: usize, what: &str) -> Result<i16, PlayError> {
    i16::try_from(len).map_err(|_| bad(format!("{len} {what} do not fit a short count")))
}

/// A count or length written with `writeInt` / `writeVarIntToBuffer`.
fn i32_count(len: usize, what: &str) -> Result<i32, PlayError> {
    i32::try_from(len).map_err(|_| bad(format!("{len} {what} do not fit an int count")))
}

// ---------------------------------------------------------------------------
// Item stacks
// ---------------------------------------------------------------------------

/// `PacketBuffer.readItemStackFromBuffer`: an item stack on the wire.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    /// `Item.getIdFromItem`. Never negative in a present stack: a negative id
    /// is the empty-slot marker. Unknown ids are kept (Java builds an
    /// `ItemStack` around a `null` item).
    pub id: i16,
    /// `ItemStack.stackSize`, written with `writeByte`.
    pub count: i8,
    /// `ItemStack.getItemDamage()`: durability used, or the metadata variant.
    pub damage: i16,
    /// `ItemStack.stackTagCompound`, gzip-compressed on the wire behind a
    /// short length (-1 when absent) and read with a 2 MiB `NBTSizeTracker`.
    pub tag: Option<NbtCompound>,
}

/// `PacketBuffer.readItemStackFromBuffer`: a short item id and, only when it
/// is not negative, a count byte, a damage short and the NBT tag. A negative
/// id is the empty slot (`null` in Java) and nothing else follows it.
pub fn read_slot(buf: &mut PacketBuffer) -> Result<Option<Slot>, PlayError> {
    let id = buf.read_short()?;
    if id < 0 {
        return Ok(None);
    }
    let count = buf.read_byte()?;
    let damage = buf.read_short()?;
    let tag = buf.read_nbt()?;
    Ok(Some(Slot {
        id,
        count,
        damage,
        tag,
    }))
}

/// `PacketBuffer.writeItemStackToBuffer`: `None` is the id -1 alone.
///
/// Java sends the tag only when `Item.isDamageable() || Item.getShareTag()`,
/// and `getShareTag` returns true for every 1.7.10 item, so the tag is always
/// written. A present slot with a negative id would be read back as empty and
/// desynchronise the stream, so it is refused.
pub fn write_slot(buf: &mut PacketBuffer, slot: Option<&Slot>) -> Result<(), PlayError> {
    match slot {
        None => buf.write_short(-1),
        Some(s) => {
            if s.id < 0 {
                return Err(bad(format!(
                    "item id {} would be read back as an empty slot",
                    s.id
                )));
            }
            buf.write_short(s.id);
            buf.write_byte(s.count);
            buf.write_short(s.damage);
            buf.write_nbt(s.tag.as_ref())?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Entity metadata
// ---------------------------------------------------------------------------

/// `DataWatcher.WatchableObject` values.
#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    /// Type 0, `Byte`.
    Byte(i8),
    /// Type 1, `Short`.
    Short(i16),
    /// Type 2, `Integer`.
    Int(i32),
    /// Type 3, `Float`.
    Float(f32),
    /// Type 4, `String`, read with `readStringFromBuffer(32767)`.
    String(String),
    /// Type 5, `ItemStack` (`readItemStackFromBuffer`).
    Slot(Option<Slot>),
    /// Type 6, `ChunkCoordinates`: three ints, x, y, z.
    Coords(i32, i32, i32),
}

impl MetaValue {
    /// The type number `DataWatcher.dataTypes` gives this value's class: the
    /// top three bits of the entry header.
    pub fn type_id(&self) -> u8 {
        match self {
            Self::Byte(_) => 0,
            Self::Short(_) => 1,
            Self::Int(_) => 2,
            Self::Float(_) => 3,
            Self::String(_) => 4,
            Self::Slot(_) => 5,
            Self::Coords(..) => 6,
        }
    }
}

/// `DataWatcher.WatchableObject`: one metadata entry, its index (0..=31) and
/// value.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchedObject {
    pub index: u8,
    pub value: MetaValue,
}

/// `DataWatcher.readWatchedListFromPacketBuffer`: entries until the byte 127.
///
/// Each entry starts with `type << 5 | index`. Java has no case for type 7
/// and adds a `null` entry that crashes the handler later; here it is an
/// error. Java returns `null` for an empty list; here it is an empty `Vec`.
pub fn read_metadata(buf: &mut PacketBuffer) -> Result<Vec<WatchedObject>, PlayError> {
    let mut list = Vec::new();
    loop {
        let header = buf.read_byte()?;
        if header == 127 {
            return Ok(list);
        }
        let header = header as u8;
        let index = header & 31;
        let value = match header >> 5 {
            0 => MetaValue::Byte(buf.read_byte()?),
            1 => MetaValue::Short(buf.read_short()?),
            2 => MetaValue::Int(buf.read_int()?),
            3 => MetaValue::Float(buf.read_float()?),
            4 => MetaValue::String(buf.read_string(32767)?),
            5 => MetaValue::Slot(read_slot(buf)?),
            6 => {
                let x = buf.read_int()?;
                let y = buf.read_int()?;
                let z = buf.read_int()?;
                MetaValue::Coords(x, y, z)
            }
            kind => {
                return Err(bad(format!(
                    "unknown DataWatcher type {kind} at index {index}"
                )));
            }
        };
        list.push(WatchedObject { index, value });
    }
}

/// `DataWatcher.writeWatchedListToPacketBuffer`: each entry as
/// `writeWatchableObjectToPacketBuffer` writes it, then the byte 127.
///
/// Java masks the index with `& 31` (`DataWatcher.addObject` already refuses
/// indexes above 31), and a `Float` at index 31 would produce the header 127
/// and end the list early; both are refused here instead.
pub fn write_metadata(buf: &mut PacketBuffer, list: &[WatchedObject]) -> Result<(), PlayError> {
    for entry in list {
        if entry.index > 31 {
            return Err(bad(format!(
                "DataWatcher index {} is above 31",
                entry.index
            )));
        }
        let header = (entry.value.type_id() << 5) | entry.index;
        if header == 127 {
            return Err(bad(
                "a Float at DataWatcher index 31 would read back as the 127 terminator",
            ));
        }
        write_ubyte(buf, header);
        match &entry.value {
            MetaValue::Byte(v) => buf.write_byte(*v),
            MetaValue::Short(v) => buf.write_short(*v),
            MetaValue::Int(v) => buf.write_int(*v),
            MetaValue::Float(v) => buf.write_float(*v),
            MetaValue::String(v) => buf.write_string(v)?,
            MetaValue::Slot(v) => write_slot(buf, v.as_ref())?,
            MetaValue::Coords(x, y, z) => {
                buf.write_int(*x);
                buf.write_int(*y);
                buf.write_int(*z);
            }
        }
    }
    buf.write_byte(127);
    Ok(())
}

// ---------------------------------------------------------------------------
// Chunk payloads
// ---------------------------------------------------------------------------

/// Bytes `S21PacketChunkData.readPacketData` reserves per section in the
/// primary bitmap: as if every section carried blocks (4096) plus metadata,
/// block light, sky light and add nibbles (2048 each).
const CHUNK_SECTION_RESERVED_BYTES: usize = 12288;

/// The biome array that follows the sections of a full chunk.
const BIOME_BYTES: usize = 256;

/// The most an `S26PacketMapChunkBulk` may inflate to before decoding gives
/// up: about 340 chunks of the largest possible size (196864 bytes each).
/// Vanilla servers send at most 5 chunks per packet
/// (`S26PacketMapChunkBulk.func_149258_c`); Java itself has no limit.
pub const MAX_BULK_INFLATED_BYTES: usize = 64 * 1024 * 1024;

/// `S21PacketChunkData` after inflating; `data` is the raw byte layout `Chunk.fillChunk` reads.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkData {
    /// Chunk column x (`chunkXPos`).
    pub x: i32,
    /// Chunk column z (`chunkZPos`).
    pub z: i32,
    /// Ground-up continuous (`func_149274_i`): the whole column with biomes.
    /// Always true for chunks split out of an `S26PacketMapChunkBulk`.
    pub full: bool,
    /// Bit `n` set: section `n` (blocks `16n..16n+15`) is present.
    pub primary: u16,
    /// Bit `n` set: section `n` carries the "add" nibbles (block ids ≥ 256).
    pub add: u16,
    /// Inflated payload. From `S21` it is the whole zero-filled buffer Java
    /// inflates into (`12288 * popcount(primary)`, plus 256 when `full`);
    /// from `S26` it is exactly this chunk's share of the bulk buffer.
    pub data: Vec<u8>,
}

impl ChunkData {
    /// `NetHandlerPlayClient.handleChunkData`: a full chunk with an empty
    /// primary bitmap unloads the column (`WorldClient.doPreChunk(x, z,
    /// false)`) instead of filling it.
    pub fn is_unload(&self) -> bool {
        self.full && self.primary == 0
    }
}

/// `S26PacketMapChunkBulk.readPacketData`'s per-chunk share of the inflated
/// buffer: blocks, metadata and block light for each section, the biome
/// array, add nibbles for each add section, and sky light for each section
/// when the packet carries it.
fn bulk_chunk_len(primary: u16, add: u16, sky_light: bool) -> usize {
    let sections = primary.count_ones() as usize;
    let add_sections = add.count_ones() as usize;
    let sky = if sky_light { 2048 * sections } else { 0 };
    8192 * sections + BIOME_BYTES + 2048 * add_sections + sky
}

/// `Inflater.inflate(byte[])` as `S21`/`S26` call it: inflate a zlib stream
/// once into `out`, which stays zero past whatever the stream produces. A
/// stream that ends early is not an error; a corrupt one is.
fn inflate_into(compressed: &[u8], out: &mut [u8]) -> Result<(), PlayError> {
    let mut z = flate2::Decompress::new(true);
    loop {
        let consumed = z.total_in() as usize;
        let produced = z.total_out() as usize;
        if produced >= out.len() {
            return Ok(());
        }
        let status = z
            .decompress(
                &compressed[consumed..],
                &mut out[produced..],
                flate2::FlushDecompress::None,
            )
            .map_err(|_| bad("Bad compressed data format"))?;
        if matches!(status, flate2::Status::StreamEnd) {
            return Ok(());
        }
        if z.total_in() as usize == consumed && z.total_out() as usize == produced {
            // Out of input: Java leaves the rest of the buffer zeroed.
            return Ok(());
        }
    }
}

/// `Deflater` as the `S21`/`S26` constructors use it (zlib wrapper, default
/// level).
fn deflate(data: &[u8]) -> Result<Vec<u8>, PlayError> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

/// `S21PacketChunkData.readPacketData`.
fn read_chunk_data(b: &mut PacketBuffer) -> Result<ChunkData, PlayError> {
    let x = b.read_int()?;
    let z = b.read_int()?;
    let full = b.read_boolean()?;
    let primary = b.read_short()? as u16;
    let add = b.read_short()? as u16;
    let compressed_len = b.read_int()?;
    let compressed_len = checked_count(i64::from(compressed_len), 1, b, "compressed chunk byte")?;
    let compressed = b.read_bytes(compressed_len)?;
    let reserved = CHUNK_SECTION_RESERVED_BYTES * primary.count_ones() as usize
        + if full { BIOME_BYTES } else { 0 };
    let mut data = vec![0; reserved];
    inflate_into(&compressed, &mut data)?;
    Ok(ChunkData {
        x,
        z,
        full,
        primary,
        add,
        data,
    })
}

/// `S21PacketChunkData.writePacketData`: the payload deflated, behind its
/// compressed length.
fn write_chunk_data(b: &mut PacketBuffer, c: &ChunkData) -> Result<(), PlayError> {
    let compressed = deflate(&c.data)?;
    b.write_int(c.x);
    b.write_int(c.z);
    b.write_boolean(c.full);
    b.write_short(c.primary as i16);
    b.write_short(c.add as i16);
    b.write_int(i32_count(compressed.len(), "compressed chunk bytes")?);
    b.write_bytes(&compressed);
    Ok(())
}

/// `S26PacketMapChunkBulk.readPacketData`: one deflated buffer for all
/// chunks, then each chunk's coordinates and bitmaps, which decide how the
/// buffer is split.
fn read_map_chunk_bulk(b: &mut PacketBuffer) -> Result<ServerPacket, PlayError> {
    let count = b.read_short()?;
    let compressed_len = b.read_int()?;
    let sky_light = b.read_boolean()?;
    if count < 0 {
        return Err(bad(format!("negative chunk count {count}")));
    }
    let compressed_len = checked_count(i64::from(compressed_len), 1, b, "compressed chunk byte")?;
    let compressed = b.read_bytes(compressed_len)?;
    let count = checked_count(i64::from(count), 12, b, "chunk")?;
    let mut columns = Vec::with_capacity(count);
    let mut total: u64 = 0;
    for _ in 0..count {
        let x = b.read_int()?;
        let z = b.read_int()?;
        let primary = b.read_short()? as u16;
        let add = b.read_short()? as u16;
        let len = bulk_chunk_len(primary, add, sky_light);
        total += len as u64;
        columns.push((x, z, primary, add, len));
    }
    if total > MAX_BULK_INFLATED_BYTES as u64 {
        return Err(bad(format!(
            "chunk bulk would inflate to {total} bytes, more than {MAX_BULK_INFLATED_BYTES}"
        )));
    }
    let total = total as usize;
    // Java inflates into 196864 bytes per chunk and copies each chunk's share
    // out of the front; only that prefix matters. One spare byte lets a
    // stream of exactly `total` bytes run to its end, so its checksum is
    // still verified.
    let mut inflated = vec![0; total + 1];
    inflate_into(&compressed, &mut inflated)?;
    let mut chunks = Vec::with_capacity(count);
    let mut offset = 0;
    for (x, z, primary, add, len) in columns {
        chunks.push(ChunkData {
            x,
            z,
            full: true,
            primary,
            add,
            data: inflated[offset..offset + len].to_vec(),
        });
        offset += len;
    }
    Ok(ServerPacket::MapChunkBulk { sky_light, chunks })
}

/// `S26PacketMapChunkBulk.writePacketData`. Every chunk must be full and its
/// data exactly the length the reader will cut for it.
fn write_map_chunk_bulk(
    b: &mut PacketBuffer,
    sky_light: bool,
    chunks: &[ChunkData],
) -> Result<(), PlayError> {
    let count = i16_count(chunks.len(), "chunks")?;
    let mut raw = Vec::new();
    for c in chunks {
        if !c.full {
            return Err(bad(format!(
                "chunk ({}, {}) is not full; a bulk packet only carries full chunks",
                c.x, c.z
            )));
        }
        let expected = bulk_chunk_len(c.primary, c.add, sky_light);
        if c.data.len() != expected {
            return Err(bad(format!(
                "chunk ({}, {}) has {} bytes, its bitmaps call for {expected}",
                c.x,
                c.z,
                c.data.len()
            )));
        }
        raw.extend_from_slice(&c.data);
    }
    let compressed = deflate(&raw)?;
    b.write_short(count);
    b.write_int(i32_count(compressed.len(), "compressed chunk bytes")?);
    b.write_boolean(sky_light);
    b.write_bytes(&compressed);
    for c in chunks {
        b.write_int(c.x);
        b.write_int(c.z);
        b.write_short(c.primary as i16);
        b.write_short(c.add as i16);
    }
    Ok(())
}

/// One `S22PacketMultiBlockChange` record: position inside the chunk and the new block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockRecord {
    /// 0..=15, from bits 12..=15 of the position short.
    pub x: u8,
    /// 0..=255, the low byte of the position short.
    pub y: u8,
    /// 0..=15, from bits 8..=11 of the position short.
    pub z: u8,
    /// Block id 0..=4095, bits 4..=15 of the block short.
    pub block: i32,
    /// Block metadata 0..=15, the low nibble of the block short.
    pub meta: u8,
}

impl BlockRecord {
    /// `NetHandlerPlayClient.handleMultiBlockChange`: `pos >> 12 & 15`,
    /// `pos >> 8 & 15`, `pos & 255`, `block >> 4 & 4095`, `block & 15`.
    fn unpack(pos: i16, block: i16) -> Self {
        let pos = i32::from(pos);
        let block = i32::from(block);
        Self {
            x: ((pos >> 12) & 15) as u8,
            z: ((pos >> 8) & 15) as u8,
            y: (pos & 255) as u8,
            block: (block >> 4) & 4095,
            meta: (block & 15) as u8,
        }
    }

    /// The `S22PacketMultiBlockChange` constructor's two shorts. Out-of-range
    /// values are masked the way it masks them (`& 4095`, `& 15`).
    fn pack(&self) -> (i16, i16) {
        let pos =
            (i32::from(self.x & 15) << 12) | (i32::from(self.z & 15) << 8) | i32::from(self.y);
        let block = ((self.block & 4095) << 4) | i32::from(self.meta & 15);
        (pos as i16, block as i16)
    }
}

// ---------------------------------------------------------------------------
// Entity attributes
// ---------------------------------------------------------------------------

/// `S20PacketEntityProperties.Snapshot`: one attribute and its modifiers.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityProperty {
    /// Attribute name such as `generic.movementSpeed` (`readStringFromBuffer(64)`).
    pub key: String,
    /// Base value before modifiers.
    pub base: f64,
    /// Modifiers, behind a short count.
    pub modifiers: Vec<AttributeModifier>,
}

/// `AttributeModifier` as `S20PacketEntityProperties` sends it: Java names
/// every received modifier "Unknown synced attribute modifier".
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeModifier {
    /// Two longs, most significant first.
    pub uuid: uuid::Uuid,
    pub amount: f64,
    /// 0 add, 1 multiply base, 2 multiply total. The `AttributeModifier`
    /// constructor throws for anything else (`Validate.inclusiveBetween(0, 2)`),
    /// which fails the packet; decoding does the same.
    pub operation: i8,
}

// ---------------------------------------------------------------------------
// Clientbound packets
// ---------------------------------------------------------------------------

/// A clientbound PLAY packet (`EnumConnectionState.PLAY`, server to client).
///
/// Entity positions are fixed point ×32 ([`POSITION_SCALE`]), velocities
/// ×8000 ([`VELOCITY_SCALE`]) and angles 256 steps per turn
/// ([`ANGLE_STEPS_PER_TURN`]) unless a variant says otherwise.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerPacket {
    /// `S00PacketKeepAlive` (0x00): answer with a `C00PacketKeepAlive`
    /// carrying the same id.
    KeepAlive { id: i32 },
    /// `S01PacketJoinGame` (0x01). Hardcore is bit 3 of the game-type byte
    /// (`readUnsignedByte`), `game_type` is the rest of it. `level_type` is
    /// the `WorldType` name; Java falls back to `DEFAULT` for unknown names.
    JoinGame {
        entity_id: i32,
        hardcore: bool,
        game_type: u8,
        dimension: i8,
        difficulty: u8,
        max_players: u8,
        level_type: String,
    },
    /// `S02PacketChat` (0x02): an `IChatComponent` as JSON, unparsed (see
    /// [`crate::chat`]). 1.7.10 has no chat position byte.
    Chat { json: String },
    /// `S03PacketTimeUpdate` (0x03). `day_time` is negated when the server's
    /// `doDaylightCycle` rule is off (zero becomes -1), which
    /// `WorldClient.setWorldTime` undoes.
    TimeUpdate { total_time: i64, day_time: i64 },
    /// `S04PacketEntityEquipment` (0x04): `slot` 0 is the held item, 1..=4
    /// the armour from boots to helmet.
    EntityEquipment {
        entity_id: i32,
        slot: i16,
        item: Option<Slot>,
    },
    /// `S05PacketSpawnPosition` (0x05): the compass target, in blocks.
    SpawnPosition { x: i32, y: i32, z: i32 },
    /// `S06PacketUpdateHealth` (0x06): wire order health (float), food
    /// (`writeShort`, widened here), saturation (float).
    UpdateHealth {
        health: f32,
        food: i32,
        saturation: f32,
    },
    /// `S07PacketRespawn` (0x07): wire order dimension (int), difficulty,
    /// game type (both unsigned bytes), level type.
    Respawn {
        dimension: i32,
        difficulty: u8,
        game_type: u8,
        level_type: String,
    },
    /// `S08PacketPlayerPosLook` (0x08): absolute position and look in plain
    /// doubles and floats. `y` is eye level: `NetHandlerPlayServer` sends
    /// feet + 1.62, and `NetHandlerPlayClient.handlePlayerPosLook` answers
    /// with a `C06PacketPlayerPosLook`.
    PlayerPosLook {
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    /// `S09PacketHeldItemChange` (0x09): hotbar slot 0..=8.
    HeldItemChange { slot: i8 },
    /// `S0APacketUseBed` (0x0A): block coordinates. `y` is read with
    /// `readByte`, so a bed above y = 127 arrives negative, as in Java.
    UseBed {
        entity_id: i32,
        x: i32,
        y: i32,
        z: i32,
    },
    /// `S0BPacketAnimation` (0x0B): 0 swing arm, 1 hurt, 2 leave bed, 4
    /// critical hit, 5 magic critical hit (`handleAnimation`).
    Animation { entity_id: i32, kind: u8 },
    /// `S0CPacketSpawnPlayer` (0x0C). `uuid` is the `GameProfile` id as text
    /// (`readStringFromBuffer(36)`); Java parses it with `UUID.fromString` in
    /// `readPacketData`, here it is kept verbatim. `properties` are
    /// (name, value, signature) triples such as the skin `textures`.
    /// `current_item` is the held item id, 0 for none.
    SpawnPlayer {
        entity_id: i32,
        uuid: String,
        name: String,
        properties: Vec<(String, String, String)>,
        x: i32,
        y: i32,
        z: i32,
        yaw: i8,
        pitch: i8,
        current_item: i16,
        metadata: Vec<WatchedObject>,
    },
    /// `S0DPacketCollectItem` (0x0D).
    CollectItem {
        collected_id: i32,
        collector_id: i32,
    },
    /// `S0EPacketSpawnObject` (0x0E): note the wire order puts pitch before
    /// yaw. `data` is object-specific (`EntityTrackerEntry.func_151260_c`:
    /// the shooter's entity id for arrows and fireballs, `block | meta << 16`
    /// for falling blocks, the facing for item frames, the minecart type,
    /// ...); the three velocity shorts follow only when `data > 0`, so
    /// `speed` is `Some` exactly then.
    SpawnObject {
        entity_id: i32,
        kind: i8,
        x: i32,
        y: i32,
        z: i32,
        pitch: i8,
        yaw: i8,
        data: i32,
        speed: Option<(i16, i16, i16)>,
    },
    /// `S0FPacketSpawnMob` (0x0F): `kind` is the `EntityList` id
    /// (`readByte() & 255`).
    SpawnMob {
        entity_id: i32,
        kind: u8,
        x: i32,
        y: i32,
        z: i32,
        yaw: i8,
        pitch: i8,
        /// Despite the name this is the head **yaw**:
        /// `NetHandlerPlayClient.handleSpawnMob` assigns it to
        /// `rotationYawHead`. The name is kept for API compatibility.
        head_pitch: i8,
        vx: i16,
        vy: i16,
        vz: i16,
        metadata: Vec<WatchedObject>,
    },
    /// `S10PacketSpawnPainting` (0x10): `title` is the `EnumArt` name
    /// (`readStringFromBuffer(EnumArt.maxArtTitleLength)`, 13 characters),
    /// the position is the block it hangs on, `direction` 0..=3.
    SpawnPainting {
        entity_id: i32,
        title: String,
        x: i32,
        y: i32,
        z: i32,
        direction: i32,
    },
    /// `S11PacketSpawnExperienceOrb` (0x11): `count` is the experience value.
    SpawnExperienceOrb {
        entity_id: i32,
        x: i32,
        y: i32,
        z: i32,
        count: i16,
    },
    /// `S12PacketEntityVelocity` (0x12).
    EntityVelocity {
        entity_id: i32,
        vx: i16,
        vy: i16,
        vz: i16,
    },
    /// `S13PacketDestroyEntities` (0x13): behind a signed byte count, so at
    /// most 127 ids.
    DestroyEntities { ids: Vec<i32> },
    /// `S14PacketEntity` (0x14): the base packet, no movement.
    Entity { entity_id: i32 },
    /// `S14PacketEntity.S15PacketEntityRelMove` (0x15): position deltas ×32.
    EntityRelMove {
        entity_id: i32,
        dx: i8,
        dy: i8,
        dz: i8,
    },
    /// `S14PacketEntity.S16PacketEntityLook` (0x16).
    EntityLook { entity_id: i32, yaw: i8, pitch: i8 },
    /// `S14PacketEntity.S17PacketEntityLookMove` (0x17).
    EntityLookMove {
        entity_id: i32,
        dx: i8,
        dy: i8,
        dz: i8,
        yaw: i8,
        pitch: i8,
    },
    /// `S18PacketEntityTeleport` (0x18).
    EntityTeleport {
        entity_id: i32,
        x: i32,
        y: i32,
        z: i32,
        yaw: i8,
        pitch: i8,
    },
    /// `S19PacketEntityHeadLook` (0x19).
    EntityHeadLook { entity_id: i32, yaw: i8 },
    /// `S19PacketEntityStatus`, registered at 0x1A despite its name
    /// (`Entity.handleHealthUpdate` status codes: 2 hurt, 3 dead, ...).
    EntityStatus { entity_id: i32, status: i8 },
    /// `S1BPacketEntityAttach` (0x1B): wire order rider, vehicle, leash flag.
    /// `vehicle_id` -1 detaches; `leash` 1 means a lead rather than riding.
    EntityAttach {
        entity_id: i32,
        vehicle_id: i32,
        leash: u8,
    },
    /// `S1CPacketEntityMetadata` (0x1C).
    EntityMetadata {
        entity_id: i32,
        metadata: Vec<WatchedObject>,
    },
    /// `S1DPacketEntityEffect` (0x1D): `duration` in ticks.
    EntityEffect {
        entity_id: i32,
        effect_id: i8,
        amplifier: i8,
        duration: i16,
    },
    /// `S1EPacketRemoveEntityEffect` (0x1E).
    RemoveEntityEffect { entity_id: i32, effect_id: u8 },
    /// `S1FPacketSetExperience` (0x1F): wire order bar (float), level, total
    /// (both `writeShort`, widened here). Note that
    /// `NetHandlerPlayClient.handleSetExperience` calls
    /// `setXPStats(bar, total, level)`, a different order.
    SetExperience { bar: f32, level: i32, total: i32 },
    /// `S20PacketEntityProperties` (0x20).
    EntityProperties {
        entity_id: i32,
        properties: Vec<EntityProperty>,
    },
    /// `S21PacketChunkData` (0x21).
    ChunkData(ChunkData),
    /// `S22PacketMultiBlockChange` (0x22). The wire carries a record count
    /// and a byte array; like `handleMultiBlockChange`, which stops at the
    /// end of the array, decoding keeps `min(count, bytes / 4)` records.
    MultiBlockChange {
        chunk_x: i32,
        chunk_z: i32,
        records: Vec<BlockRecord>,
    },
    /// `S23PacketBlockChange` (0x23): `y` is an unsigned byte, `block` a
    /// VarInt block id, `meta` an unsigned byte.
    BlockChange {
        x: i32,
        y: i32,
        z: i32,
        block: i32,
        meta: u8,
    },
    /// `S24PacketBlockAction` (0x24): note blocks, pistons, chests. `y` is a
    /// short; `block` is the VarInt block id masked with `& 4095`.
    BlockAction {
        x: i32,
        y: i32,
        z: i32,
        event_id: u8,
        event_param: u8,
        block: i32,
    },
    /// `S25PacketBlockBreakAnim` (0x25). Java reads `stage` unsigned; it is
    /// kept here as `i8` with the same bits. `RenderGlobal.destroyBlockPartially`
    /// draws stages 0..=9 and removes the overlay for anything else, so 255
    /// (-1 here) clears it.
    BlockBreakAnim {
        breaker_id: i32,
        x: i32,
        y: i32,
        z: i32,
        stage: i8,
    },
    /// `S26PacketMapChunkBulk` (0x26): one deflated buffer split into full
    /// chunks exactly as `readPacketData` splits it. `sky_light` says whether
    /// each section carries sky light (false in the Nether and the End).
    MapChunkBulk {
        sky_light: bool,
        chunks: Vec<ChunkData>,
    },
    /// `S27PacketExplosion` (0x27): the centre travels as floats, widened
    /// here as `(double)readFloat()`. Each record is a block offset from the
    /// centre truncated with `(int)`; [`explosion_block`] resolves it. `push`
    /// is the knockback added to the player's motion.
    Explosion {
        x: f64,
        y: f64,
        z: f64,
        radius: f32,
        records: Vec<(i8, i8, i8)>,
        push: (f32, f32, f32),
    },
    /// `S28PacketEffect` (0x28): `kind` is the `playAuxSFX` id, `y` an
    /// unsigned byte; `global` plays it for every player
    /// (`playBroadcastSound`).
    Effect {
        kind: i32,
        x: i32,
        y: i32,
        z: i32,
        data: i32,
        global: bool,
    },
    /// `S29PacketSoundEffect` (0x29): raw fixed point as on the wire. The
    /// position is ×8 ([`SOUND_POSITION_SCALE`]): the sound plays at
    /// `x / 8.0F`. The pitch is ×63 ([`SOUND_PITCH_SCALE`]), clamped to
    /// 0..=255 by the constructor: the pitch is `pitch / 63.0F`.
    SoundEffect {
        name: String,
        x: i32,
        y: i32,
        z: i32,
        volume: f32,
        pitch: u8,
    },
    /// `S2APacketParticles` (0x2A): plain floats; `ox`/`oy`/`oz` are the
    /// random spread.
    Particles {
        name: String,
        x: f32,
        y: f32,
        z: f32,
        ox: f32,
        oy: f32,
        oz: f32,
        speed: f32,
        count: i32,
    },
    /// `S2BPacketChangeGameState` (0x2B): rain, game mode changes, credits
    /// and the other `handleChangeGameState` reasons.
    ChangeGameState { reason: u8, value: f32 },
    /// `S2CPacketSpawnGlobalEntity` (0x2C): `kind` 1 is a lightning bolt.
    SpawnGlobalEntity {
        entity_id: i32,
        kind: i8,
        x: i32,
        y: i32,
        z: i32,
    },
    /// `S2DPacketOpenWindow` (0x2D): `use_title` says whether `title` is
    /// literal or a translation key. Inventory type 11 (horse) is followed
    /// by the horse's entity id, so `entity_id` is `Some` exactly then.
    OpenWindow {
        window_id: u8,
        inventory_type: u8,
        title: String,
        slot_count: u8,
        use_title: bool,
        entity_id: Option<i32>,
    },
    /// `S2EPacketCloseWindow` (0x2E).
    CloseWindow { window_id: u8 },
    /// `S2FPacketSetSlot` (0x2F): window -1 sets the stack on the cursor
    /// (`handleSetSlot` ignores the slot then; servers send -1).
    SetSlot {
        window_id: i8,
        slot: i16,
        item: Option<Slot>,
    },
    /// `S30PacketWindowItems` (0x30): every slot of a window, behind a short
    /// count.
    WindowItems {
        window_id: u8,
        items: Vec<Option<Slot>>,
    },
    /// `S31PacketWindowProperty` (0x31): furnace progress, enchantment
    /// levels and the like.
    WindowProperty {
        window_id: u8,
        property: i16,
        value: i16,
    },
    /// `S32PacketConfirmTransaction` (0x32). Java reads the window id with
    /// `readUnsignedByte`; it is kept as `i8` with the same bits (vanilla
    /// window ids stay below 101).
    ConfirmTransaction {
        window_id: i8,
        action: i16,
        accepted: bool,
    },
    /// `S33PacketUpdateSign` (0x33): `y` is a short; lines are read with a
    /// 15-character limit.
    UpdateSign {
        x: i32,
        y: i32,
        z: i32,
        lines: [String; 4],
    },
    /// `S34PacketMaps` (0x34): raw map data behind an unsigned short length
    /// (`MapData.updateMPMapData` interprets it).
    Maps { map_id: i32, data: Vec<u8> },
    /// `S35PacketUpdateTileEntity` (0x35): `y` is a short; `action` picks the
    /// tile entity kind (1 mob spawner, 2 command block, 3 beacon, 4 skull,
    /// 5 flower pot).
    UpdateTileEntity {
        x: i32,
        y: i32,
        z: i32,
        action: u8,
        nbt: Option<NbtCompound>,
    },
    /// `S36PacketSignEditorOpen` (0x36): three ints.
    SignEditorOpen { x: i32, y: i32, z: i32 },
    /// `S37PacketStatistics` (0x37): (statistic id, value) pairs. Java drops
    /// names `StatList.func_151177_a` does not know; they are kept here.
    Statistics { entries: Vec<(String, i32)> },
    /// `S38PacketPlayerListItem` (0x38): one tab-list row; `online` false
    /// removes it.
    PlayerListItem {
        name: String,
        online: bool,
        ping: i16,
    },
    /// `S39PacketPlayerAbilities` (0x39): flag byte 1 invulnerable, 2 flying,
    /// 4 may fly, 8 creative, then the two speeds.
    PlayerAbilities {
        invulnerable: bool,
        flying: bool,
        allow_flying: bool,
        creative: bool,
        fly_speed: f32,
        walk_speed: f32,
    },
    /// `S3APacketTabComplete` (0x3A).
    TabComplete { matches: Vec<String> },
    /// `S3BPacketScoreboardObjective` (0x3B): `action` 0 create, 1 remove,
    /// 2 update the display name. The display name is always on the wire in
    /// 1.7.10.
    ScoreboardObjective {
        name: String,
        display_name: String,
        action: i8,
    },
    /// `S3CPacketUpdateScore` (0x3C): `action` 0 sets, 1 removes. The
    /// objective and value are only on the wire when `action != 1`;
    /// otherwise they hold Java's field defaults, "" and 0.
    UpdateScore {
        player: String,
        action: i8,
        objective: String,
        value: i32,
    },
    /// `S3DPacketDisplayScoreboard` (0x3D): position 0 list, 1 sidebar,
    /// 2 below name.
    DisplayScoreboard { position: i8, objective: String },
    /// `S3EPacketTeams` (0x3E): `mode` 0 create, 1 remove, 2 update, 3 add
    /// players, 4 remove players. Display name, prefix, suffix and the
    /// friendly-fire flags are on the wire for modes 0 and 2, the player
    /// list (short count) for modes 0, 3 and 4; absent fields hold Java's
    /// defaults ("", 0, empty).
    Teams {
        name: String,
        mode: i8,
        display_name: String,
        prefix: String,
        suffix: String,
        friendly_flags: i8,
        players: Vec<String>,
    },
    /// `S3FPacketCustomPayload` (0x3F): plugin channel message, data behind
    /// an unsigned short length.
    CustomPayload { channel: String, data: Vec<u8> },
    /// `S40PacketDisconnect` (0x40): the kick reason as `IChatComponent`
    /// JSON, unparsed.
    Disconnect { json: String },
}

/// `S27PacketExplosion.readPacketData`: the block a record names.
///
/// Records are offsets from the centre truncated toward zero with `(int)`,
/// not floored, so a centre of x = -1.5 is based at -1. The sums wrap like
/// Java `int` arithmetic.
pub fn explosion_block(x: f64, y: f64, z: f64, record: (i8, i8, i8)) -> (i32, i32, i32) {
    (
        (x as i32).wrapping_add(i32::from(record.0)),
        (y as i32).wrapping_add(i32::from(record.1)),
        (z as i32).wrapping_add(i32::from(record.2)),
    )
}

/// `MessageDeserializer.decode` for a clientbound frame whose packet id has
/// already been read: decode the payload and require that it is used up.
pub fn decode_frame(id: i32, mut payload: PacketBuffer) -> Result<ServerPacket, PlayError> {
    ServerPacket::decode(id, &mut payload)
}

impl ServerPacket {
    /// The packet's id in the `EnumConnectionState.PLAY` clientbound registry.
    pub fn id(&self) -> i32 {
        match self {
            Self::KeepAlive { .. } => 0x00,
            Self::JoinGame { .. } => 0x01,
            Self::Chat { .. } => 0x02,
            Self::TimeUpdate { .. } => 0x03,
            Self::EntityEquipment { .. } => 0x04,
            Self::SpawnPosition { .. } => 0x05,
            Self::UpdateHealth { .. } => 0x06,
            Self::Respawn { .. } => 0x07,
            Self::PlayerPosLook { .. } => 0x08,
            Self::HeldItemChange { .. } => 0x09,
            Self::UseBed { .. } => 0x0A,
            Self::Animation { .. } => 0x0B,
            Self::SpawnPlayer { .. } => 0x0C,
            Self::CollectItem { .. } => 0x0D,
            Self::SpawnObject { .. } => 0x0E,
            Self::SpawnMob { .. } => 0x0F,
            Self::SpawnPainting { .. } => 0x10,
            Self::SpawnExperienceOrb { .. } => 0x11,
            Self::EntityVelocity { .. } => 0x12,
            Self::DestroyEntities { .. } => 0x13,
            Self::Entity { .. } => 0x14,
            Self::EntityRelMove { .. } => 0x15,
            Self::EntityLook { .. } => 0x16,
            Self::EntityLookMove { .. } => 0x17,
            Self::EntityTeleport { .. } => 0x18,
            Self::EntityHeadLook { .. } => 0x19,
            Self::EntityStatus { .. } => 0x1A,
            Self::EntityAttach { .. } => 0x1B,
            Self::EntityMetadata { .. } => 0x1C,
            Self::EntityEffect { .. } => 0x1D,
            Self::RemoveEntityEffect { .. } => 0x1E,
            Self::SetExperience { .. } => 0x1F,
            Self::EntityProperties { .. } => 0x20,
            Self::ChunkData(_) => 0x21,
            Self::MultiBlockChange { .. } => 0x22,
            Self::BlockChange { .. } => 0x23,
            Self::BlockAction { .. } => 0x24,
            Self::BlockBreakAnim { .. } => 0x25,
            Self::MapChunkBulk { .. } => 0x26,
            Self::Explosion { .. } => 0x27,
            Self::Effect { .. } => 0x28,
            Self::SoundEffect { .. } => 0x29,
            Self::Particles { .. } => 0x2A,
            Self::ChangeGameState { .. } => 0x2B,
            Self::SpawnGlobalEntity { .. } => 0x2C,
            Self::OpenWindow { .. } => 0x2D,
            Self::CloseWindow { .. } => 0x2E,
            Self::SetSlot { .. } => 0x2F,
            Self::WindowItems { .. } => 0x30,
            Self::WindowProperty { .. } => 0x31,
            Self::ConfirmTransaction { .. } => 0x32,
            Self::UpdateSign { .. } => 0x33,
            Self::Maps { .. } => 0x34,
            Self::UpdateTileEntity { .. } => 0x35,
            Self::SignEditorOpen { .. } => 0x36,
            Self::Statistics { .. } => 0x37,
            Self::PlayerListItem { .. } => 0x38,
            Self::PlayerAbilities { .. } => 0x39,
            Self::TabComplete { .. } => 0x3A,
            Self::ScoreboardObjective { .. } => 0x3B,
            Self::UpdateScore { .. } => 0x3C,
            Self::DisplayScoreboard { .. } => 0x3D,
            Self::Teams { .. } => 0x3E,
            Self::CustomPayload { .. } => 0x3F,
            Self::Disconnect { .. } => 0x40,
        }
    }

    /// `Packet.generatePacket` + `readPacketData`, then
    /// `MessageDeserializer.decode`'s leftover check: decode the payload of
    /// clientbound packet `id` and require that nothing is left over.
    pub fn decode(id: i32, buf: &mut PacketBuffer) -> Result<ServerPacket, PlayError> {
        let packet = Self::read_body(id, buf)?;
        check_consumed(id, buf)?;
        Ok(packet)
    }

    /// Each `S..Packet.readPacketData`, field by field in wire order.
    fn read_body(id: i32, b: &mut PacketBuffer) -> Result<ServerPacket, PlayError> {
        Ok(match id {
            0x00 => Self::KeepAlive { id: b.read_int()? },
            0x01 => {
                let entity_id = b.read_int()?;
                let mode = read_ubyte(b)?;
                Self::JoinGame {
                    entity_id,
                    hardcore: mode & 8 == 8,
                    game_type: mode & !8,
                    dimension: b.read_byte()?,
                    difficulty: read_ubyte(b)?,
                    max_players: read_ubyte(b)?,
                    level_type: b.read_string(16)?,
                }
            }
            0x02 => Self::Chat {
                json: b.read_string(32767)?,
            },
            0x03 => Self::TimeUpdate {
                total_time: b.read_long()?,
                day_time: b.read_long()?,
            },
            0x04 => Self::EntityEquipment {
                entity_id: b.read_int()?,
                slot: b.read_short()?,
                item: read_slot(b)?,
            },
            0x05 => Self::SpawnPosition {
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
            },
            0x06 => Self::UpdateHealth {
                health: b.read_float()?,
                food: i32::from(b.read_short()?),
                saturation: b.read_float()?,
            },
            0x07 => Self::Respawn {
                dimension: b.read_int()?,
                difficulty: read_ubyte(b)?,
                game_type: read_ubyte(b)?,
                level_type: b.read_string(16)?,
            },
            0x08 => Self::PlayerPosLook {
                x: b.read_double()?,
                y: b.read_double()?,
                z: b.read_double()?,
                yaw: b.read_float()?,
                pitch: b.read_float()?,
                on_ground: b.read_boolean()?,
            },
            0x09 => Self::HeldItemChange {
                slot: b.read_byte()?,
            },
            0x0A => Self::UseBed {
                entity_id: b.read_int()?,
                x: b.read_int()?,
                y: i32::from(b.read_byte()?),
                z: b.read_int()?,
            },
            0x0B => Self::Animation {
                entity_id: b.read_var_int()?,
                kind: read_ubyte(b)?,
            },
            0x0C => {
                let entity_id = b.read_var_int()?;
                let uuid = b.read_string(36)?;
                let name = b.read_string(16)?;
                let count = b.read_var_int()?;
                let count = checked_count(i64::from(count), 3, b, "profile property")?;
                let mut properties = Vec::with_capacity(count);
                for _ in 0..count {
                    let key = b.read_string(32767)?;
                    let value = b.read_string(32767)?;
                    let signature = b.read_string(32767)?;
                    properties.push((key, value, signature));
                }
                Self::SpawnPlayer {
                    entity_id,
                    uuid,
                    name,
                    properties,
                    x: b.read_int()?,
                    y: b.read_int()?,
                    z: b.read_int()?,
                    yaw: b.read_byte()?,
                    pitch: b.read_byte()?,
                    current_item: b.read_short()?,
                    metadata: read_metadata(b)?,
                }
            }
            0x0D => Self::CollectItem {
                collected_id: b.read_int()?,
                collector_id: b.read_int()?,
            },
            0x0E => {
                let entity_id = b.read_var_int()?;
                let kind = b.read_byte()?;
                let x = b.read_int()?;
                let y = b.read_int()?;
                let z = b.read_int()?;
                let pitch = b.read_byte()?;
                let yaw = b.read_byte()?;
                let data = b.read_int()?;
                let speed = if data > 0 {
                    Some((b.read_short()?, b.read_short()?, b.read_short()?))
                } else {
                    None
                };
                Self::SpawnObject {
                    entity_id,
                    kind,
                    x,
                    y,
                    z,
                    pitch,
                    yaw,
                    data,
                    speed,
                }
            }
            0x0F => Self::SpawnMob {
                entity_id: b.read_var_int()?,
                kind: read_ubyte(b)?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                yaw: b.read_byte()?,
                pitch: b.read_byte()?,
                head_pitch: b.read_byte()?,
                vx: b.read_short()?,
                vy: b.read_short()?,
                vz: b.read_short()?,
                metadata: read_metadata(b)?,
            },
            0x10 => Self::SpawnPainting {
                entity_id: b.read_var_int()?,
                title: b.read_string(13)?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                direction: b.read_int()?,
            },
            0x11 => Self::SpawnExperienceOrb {
                entity_id: b.read_var_int()?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                count: b.read_short()?,
            },
            0x12 => Self::EntityVelocity {
                entity_id: b.read_int()?,
                vx: b.read_short()?,
                vy: b.read_short()?,
                vz: b.read_short()?,
            },
            0x13 => {
                let count = b.read_byte()?;
                let count = checked_count(i64::from(count), 4, b, "entity id")?;
                let mut ids = Vec::with_capacity(count);
                for _ in 0..count {
                    ids.push(b.read_int()?);
                }
                Self::DestroyEntities { ids }
            }
            0x14 => Self::Entity {
                entity_id: b.read_int()?,
            },
            0x15 => Self::EntityRelMove {
                entity_id: b.read_int()?,
                dx: b.read_byte()?,
                dy: b.read_byte()?,
                dz: b.read_byte()?,
            },
            0x16 => Self::EntityLook {
                entity_id: b.read_int()?,
                yaw: b.read_byte()?,
                pitch: b.read_byte()?,
            },
            0x17 => Self::EntityLookMove {
                entity_id: b.read_int()?,
                dx: b.read_byte()?,
                dy: b.read_byte()?,
                dz: b.read_byte()?,
                yaw: b.read_byte()?,
                pitch: b.read_byte()?,
            },
            0x18 => Self::EntityTeleport {
                entity_id: b.read_int()?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                yaw: b.read_byte()?,
                pitch: b.read_byte()?,
            },
            0x19 => Self::EntityHeadLook {
                entity_id: b.read_int()?,
                yaw: b.read_byte()?,
            },
            0x1A => Self::EntityStatus {
                entity_id: b.read_int()?,
                status: b.read_byte()?,
            },
            0x1B => Self::EntityAttach {
                entity_id: b.read_int()?,
                vehicle_id: b.read_int()?,
                leash: read_ubyte(b)?,
            },
            0x1C => Self::EntityMetadata {
                entity_id: b.read_int()?,
                metadata: read_metadata(b)?,
            },
            0x1D => Self::EntityEffect {
                entity_id: b.read_int()?,
                effect_id: b.read_byte()?,
                amplifier: b.read_byte()?,
                duration: b.read_short()?,
            },
            0x1E => Self::RemoveEntityEffect {
                entity_id: b.read_int()?,
                effect_id: read_ubyte(b)?,
            },
            0x1F => Self::SetExperience {
                bar: b.read_float()?,
                level: i32::from(b.read_short()?),
                total: i32::from(b.read_short()?),
            },
            0x20 => {
                let entity_id = b.read_int()?;
                let count = b.read_int()?;
                // Each attribute is at least a one-byte name, a double and a
                // short modifier count.
                let count = checked_count(i64::from(count), 11, b, "attribute")?;
                let mut properties = Vec::with_capacity(count);
                for _ in 0..count {
                    let key = b.read_string(64)?;
                    let base = b.read_double()?;
                    let modifier_count = b.read_short()?;
                    let modifier_count =
                        checked_count(i64::from(modifier_count), 25, b, "attribute modifier")?;
                    let mut modifiers = Vec::with_capacity(modifier_count);
                    for _ in 0..modifier_count {
                        let uuid = b.read_uuid()?;
                        let amount = b.read_double()?;
                        let operation = b.read_byte()?;
                        if !(0..=2).contains(&operation) {
                            return Err(bad(format!(
                                "Invalid operation {operation} for attribute modifier {uuid}"
                            )));
                        }
                        modifiers.push(AttributeModifier {
                            uuid,
                            amount,
                            operation,
                        });
                    }
                    properties.push(EntityProperty {
                        key,
                        base,
                        modifiers,
                    });
                }
                Self::EntityProperties {
                    entity_id,
                    properties,
                }
            }
            0x21 => Self::ChunkData(read_chunk_data(b)?),
            0x22 => {
                let chunk_x = b.read_int()?;
                let chunk_z = b.read_int()?;
                let count = read_ushort(b)?;
                let size = b.read_int()?;
                let size = checked_count(i64::from(size), 1, b, "block change byte")?;
                // The handler reads the array through a `DataInputStream`
                // and stops at whichever ends first, the count or the bytes.
                let mut data = PacketBuffer::from_bytes(b.read_bytes(size)?);
                let n = usize::from(count).min(data.remaining() / 4);
                let mut records = Vec::with_capacity(n);
                for _ in 0..n {
                    let pos = data.read_short()?;
                    let block = data.read_short()?;
                    records.push(BlockRecord::unpack(pos, block));
                }
                Self::MultiBlockChange {
                    chunk_x,
                    chunk_z,
                    records,
                }
            }
            0x23 => Self::BlockChange {
                x: b.read_int()?,
                y: i32::from(read_ubyte(b)?),
                z: b.read_int()?,
                block: b.read_var_int()?,
                meta: read_ubyte(b)?,
            },
            0x24 => Self::BlockAction {
                x: b.read_int()?,
                y: i32::from(b.read_short()?),
                z: b.read_int()?,
                event_id: read_ubyte(b)?,
                event_param: read_ubyte(b)?,
                block: b.read_var_int()? & 4095,
            },
            0x25 => Self::BlockBreakAnim {
                breaker_id: b.read_var_int()?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                stage: b.read_byte()?,
            },
            0x26 => read_map_chunk_bulk(b)?,
            0x27 => {
                let x = f64::from(b.read_float()?);
                let y = f64::from(b.read_float()?);
                let z = f64::from(b.read_float()?);
                let radius = b.read_float()?;
                let count = b.read_int()?;
                let count = checked_count(i64::from(count), 3, b, "explosion record")?;
                let mut records = Vec::with_capacity(count);
                for _ in 0..count {
                    records.push((b.read_byte()?, b.read_byte()?, b.read_byte()?));
                }
                let push = (b.read_float()?, b.read_float()?, b.read_float()?);
                Self::Explosion {
                    x,
                    y,
                    z,
                    radius,
                    records,
                    push,
                }
            }
            0x28 => Self::Effect {
                kind: b.read_int()?,
                x: b.read_int()?,
                y: i32::from(read_ubyte(b)?),
                z: b.read_int()?,
                data: b.read_int()?,
                global: b.read_boolean()?,
            },
            0x29 => Self::SoundEffect {
                name: b.read_string(256)?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                volume: b.read_float()?,
                pitch: read_ubyte(b)?,
            },
            0x2A => Self::Particles {
                name: b.read_string(64)?,
                x: b.read_float()?,
                y: b.read_float()?,
                z: b.read_float()?,
                ox: b.read_float()?,
                oy: b.read_float()?,
                oz: b.read_float()?,
                speed: b.read_float()?,
                count: b.read_int()?,
            },
            0x2B => Self::ChangeGameState {
                reason: read_ubyte(b)?,
                value: b.read_float()?,
            },
            0x2C => Self::SpawnGlobalEntity {
                entity_id: b.read_var_int()?,
                kind: b.read_byte()?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
            },
            0x2D => {
                let window_id = read_ubyte(b)?;
                let inventory_type = read_ubyte(b)?;
                let title = b.read_string(32)?;
                let slot_count = read_ubyte(b)?;
                let use_title = b.read_boolean()?;
                let entity_id = if inventory_type == 11 {
                    Some(b.read_int()?)
                } else {
                    None
                };
                Self::OpenWindow {
                    window_id,
                    inventory_type,
                    title,
                    slot_count,
                    use_title,
                    entity_id,
                }
            }
            0x2E => Self::CloseWindow {
                window_id: read_ubyte(b)?,
            },
            0x2F => Self::SetSlot {
                window_id: b.read_byte()?,
                slot: b.read_short()?,
                item: read_slot(b)?,
            },
            0x30 => {
                let window_id = read_ubyte(b)?;
                let count = b.read_short()?;
                let count = checked_count(i64::from(count), 2, b, "window slot")?;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    items.push(read_slot(b)?);
                }
                Self::WindowItems { window_id, items }
            }
            0x31 => Self::WindowProperty {
                window_id: read_ubyte(b)?,
                property: b.read_short()?,
                value: b.read_short()?,
            },
            0x32 => Self::ConfirmTransaction {
                window_id: b.read_byte()?,
                action: b.read_short()?,
                accepted: b.read_boolean()?,
            },
            0x33 => Self::UpdateSign {
                x: b.read_int()?,
                y: i32::from(b.read_short()?),
                z: b.read_int()?,
                lines: read_sign_lines(b)?,
            },
            0x34 => {
                let map_id = b.read_var_int()?;
                let len = read_ushort(b)?;
                Self::Maps {
                    map_id,
                    data: b.read_bytes(usize::from(len))?,
                }
            }
            0x35 => Self::UpdateTileEntity {
                x: b.read_int()?,
                y: i32::from(b.read_short()?),
                z: b.read_int()?,
                action: read_ubyte(b)?,
                nbt: b.read_nbt()?,
            },
            0x36 => Self::SignEditorOpen {
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
            },
            0x37 => {
                let count = b.read_var_int()?;
                let count = checked_count(i64::from(count), 2, b, "statistic")?;
                let mut entries = Vec::with_capacity(count);
                for _ in 0..count {
                    let name = b.read_string(32767)?;
                    let value = b.read_var_int()?;
                    entries.push((name, value));
                }
                Self::Statistics { entries }
            }
            0x38 => Self::PlayerListItem {
                name: b.read_string(16)?,
                online: b.read_boolean()?,
                ping: b.read_short()?,
            },
            0x39 => {
                let flags = b.read_byte()?;
                Self::PlayerAbilities {
                    invulnerable: flags & 1 != 0,
                    flying: flags & 2 != 0,
                    allow_flying: flags & 4 != 0,
                    creative: flags & 8 != 0,
                    fly_speed: b.read_float()?,
                    walk_speed: b.read_float()?,
                }
            }
            0x3A => {
                let count = b.read_var_int()?;
                let count = checked_count(i64::from(count), 1, b, "tab completion")?;
                let mut matches = Vec::with_capacity(count);
                for _ in 0..count {
                    matches.push(b.read_string(32767)?);
                }
                Self::TabComplete { matches }
            }
            0x3B => Self::ScoreboardObjective {
                name: b.read_string(16)?,
                display_name: b.read_string(32)?,
                action: b.read_byte()?,
            },
            0x3C => {
                let player = b.read_string(16)?;
                let action = b.read_byte()?;
                let (objective, value) = if action != 1 {
                    (b.read_string(16)?, b.read_int()?)
                } else {
                    (String::new(), 0)
                };
                Self::UpdateScore {
                    player,
                    action,
                    objective,
                    value,
                }
            }
            0x3D => Self::DisplayScoreboard {
                position: b.read_byte()?,
                objective: b.read_string(16)?,
            },
            0x3E => {
                let name = b.read_string(16)?;
                let mode = b.read_byte()?;
                let (display_name, prefix, suffix, friendly_flags) = if mode == 0 || mode == 2 {
                    (
                        b.read_string(32)?,
                        b.read_string(16)?,
                        b.read_string(16)?,
                        b.read_byte()?,
                    )
                } else {
                    (String::new(), String::new(), String::new(), 0)
                };
                let mut players = Vec::new();
                if mode == 0 || mode == 3 || mode == 4 {
                    // `for (i = 0; i < count; ++i)`: a negative count reads
                    // no names.
                    let count = b.read_short()?.max(0);
                    let count = checked_count(i64::from(count), 1, b, "team player")?;
                    players.reserve(count);
                    for _ in 0..count {
                        players.push(b.read_string(40)?);
                    }
                }
                Self::Teams {
                    name,
                    mode,
                    display_name,
                    prefix,
                    suffix,
                    friendly_flags,
                    players,
                }
            }
            0x3F => {
                let channel = b.read_string(20)?;
                let len = read_ushort(b)?;
                Self::CustomPayload {
                    channel,
                    data: b.read_bytes(usize::from(len))?,
                }
            }
            0x40 => Self::Disconnect {
                json: b.read_string(32767)?,
            },
            other => return Err(PlayError::UnknownPacket { id: other }),
        })
    }

    /// Each `S..Packet.writePacketData`: the packet id and its payload, as a
    /// server would send them (for tests and mock servers).
    pub fn encode(&self) -> Result<(i32, PacketBuffer), PlayError> {
        let mut b = PacketBuffer::new();
        match self {
            Self::KeepAlive { id } => b.write_int(*id),
            Self::JoinGame {
                entity_id,
                hardcore,
                game_type,
                dimension,
                difficulty,
                max_players,
                level_type,
            } => {
                b.write_int(*entity_id);
                let mode = if *hardcore {
                    *game_type | 8
                } else {
                    *game_type
                };
                write_ubyte(&mut b, mode);
                b.write_byte(*dimension);
                write_ubyte(&mut b, *difficulty);
                write_ubyte(&mut b, *max_players);
                b.write_string(level_type)?;
            }
            Self::Chat { json } | Self::Disconnect { json } => b.write_string(json)?,
            Self::TimeUpdate {
                total_time,
                day_time,
            } => {
                b.write_long(*total_time);
                b.write_long(*day_time);
            }
            Self::EntityEquipment {
                entity_id,
                slot,
                item,
            } => {
                b.write_int(*entity_id);
                b.write_short(*slot);
                write_slot(&mut b, item.as_ref())?;
            }
            Self::SpawnPosition { x, y, z } | Self::SignEditorOpen { x, y, z } => {
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
            }
            Self::UpdateHealth {
                health,
                food,
                saturation,
            } => {
                b.write_float(*health);
                b.write_short(*food as i16);
                b.write_float(*saturation);
            }
            Self::Respawn {
                dimension,
                difficulty,
                game_type,
                level_type,
            } => {
                b.write_int(*dimension);
                write_ubyte(&mut b, *difficulty);
                write_ubyte(&mut b, *game_type);
                b.write_string(level_type)?;
            }
            Self::PlayerPosLook {
                x,
                y,
                z,
                yaw,
                pitch,
                on_ground,
            } => {
                b.write_double(*x);
                b.write_double(*y);
                b.write_double(*z);
                b.write_float(*yaw);
                b.write_float(*pitch);
                b.write_boolean(*on_ground);
            }
            Self::HeldItemChange { slot } => b.write_byte(*slot),
            Self::UseBed { entity_id, x, y, z } => {
                b.write_int(*entity_id);
                b.write_int(*x);
                b.write_byte(*y as i8);
                b.write_int(*z);
            }
            Self::Animation { entity_id, kind } => {
                b.write_var_int(*entity_id);
                write_ubyte(&mut b, *kind);
            }
            Self::SpawnPlayer {
                entity_id,
                uuid,
                name,
                properties,
                x,
                y,
                z,
                yaw,
                pitch,
                current_item,
                metadata,
            } => {
                b.write_var_int(*entity_id);
                b.write_string(uuid)?;
                b.write_string(&truncate_utf16(name, 16))?;
                b.write_var_int(i32_count(properties.len(), "profile properties")?);
                for (key, value, signature) in properties {
                    b.write_string(key)?;
                    b.write_string(value)?;
                    b.write_string(signature)?;
                }
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_byte(*yaw);
                b.write_byte(*pitch);
                b.write_short(*current_item);
                write_metadata(&mut b, metadata)?;
            }
            Self::CollectItem {
                collected_id,
                collector_id,
            } => {
                b.write_int(*collected_id);
                b.write_int(*collector_id);
            }
            Self::SpawnObject {
                entity_id,
                kind,
                x,
                y,
                z,
                pitch,
                yaw,
                data,
                speed,
            } => {
                b.write_var_int(*entity_id);
                b.write_byte(*kind);
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_byte(*pitch);
                b.write_byte(*yaw);
                b.write_int(*data);
                if *data > 0 {
                    let (vx, vy, vz) = speed.unwrap_or((0, 0, 0));
                    b.write_short(vx);
                    b.write_short(vy);
                    b.write_short(vz);
                }
            }
            Self::SpawnMob {
                entity_id,
                kind,
                x,
                y,
                z,
                yaw,
                pitch,
                head_pitch,
                vx,
                vy,
                vz,
                metadata,
            } => {
                b.write_var_int(*entity_id);
                write_ubyte(&mut b, *kind);
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_byte(*yaw);
                b.write_byte(*pitch);
                b.write_byte(*head_pitch);
                b.write_short(*vx);
                b.write_short(*vy);
                b.write_short(*vz);
                write_metadata(&mut b, metadata)?;
            }
            Self::SpawnPainting {
                entity_id,
                title,
                x,
                y,
                z,
                direction,
            } => {
                b.write_var_int(*entity_id);
                b.write_string(title)?;
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_int(*direction);
            }
            Self::SpawnExperienceOrb {
                entity_id,
                x,
                y,
                z,
                count,
            } => {
                b.write_var_int(*entity_id);
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_short(*count);
            }
            Self::EntityVelocity {
                entity_id,
                vx,
                vy,
                vz,
            } => {
                b.write_int(*entity_id);
                b.write_short(*vx);
                b.write_short(*vy);
                b.write_short(*vz);
            }
            Self::DestroyEntities { ids } => {
                let count = i8::try_from(ids.len()).map_err(|_| {
                    bad(format!("{} entity ids do not fit a byte count", ids.len()))
                })?;
                b.write_byte(count);
                for id in ids {
                    b.write_int(*id);
                }
            }
            Self::Entity { entity_id } => b.write_int(*entity_id),
            Self::EntityRelMove {
                entity_id,
                dx,
                dy,
                dz,
            } => {
                b.write_int(*entity_id);
                b.write_byte(*dx);
                b.write_byte(*dy);
                b.write_byte(*dz);
            }
            Self::EntityLook {
                entity_id,
                yaw,
                pitch,
            } => {
                b.write_int(*entity_id);
                b.write_byte(*yaw);
                b.write_byte(*pitch);
            }
            Self::EntityLookMove {
                entity_id,
                dx,
                dy,
                dz,
                yaw,
                pitch,
            } => {
                b.write_int(*entity_id);
                b.write_byte(*dx);
                b.write_byte(*dy);
                b.write_byte(*dz);
                b.write_byte(*yaw);
                b.write_byte(*pitch);
            }
            Self::EntityTeleport {
                entity_id,
                x,
                y,
                z,
                yaw,
                pitch,
            } => {
                b.write_int(*entity_id);
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_byte(*yaw);
                b.write_byte(*pitch);
            }
            Self::EntityHeadLook { entity_id, yaw } => {
                b.write_int(*entity_id);
                b.write_byte(*yaw);
            }
            Self::EntityStatus { entity_id, status } => {
                b.write_int(*entity_id);
                b.write_byte(*status);
            }
            Self::EntityAttach {
                entity_id,
                vehicle_id,
                leash,
            } => {
                b.write_int(*entity_id);
                b.write_int(*vehicle_id);
                write_ubyte(&mut b, *leash);
            }
            Self::EntityMetadata {
                entity_id,
                metadata,
            } => {
                b.write_int(*entity_id);
                write_metadata(&mut b, metadata)?;
            }
            Self::EntityEffect {
                entity_id,
                effect_id,
                amplifier,
                duration,
            } => {
                b.write_int(*entity_id);
                b.write_byte(*effect_id);
                b.write_byte(*amplifier);
                b.write_short(*duration);
            }
            Self::RemoveEntityEffect {
                entity_id,
                effect_id,
            } => {
                b.write_int(*entity_id);
                write_ubyte(&mut b, *effect_id);
            }
            Self::SetExperience { bar, level, total } => {
                b.write_float(*bar);
                b.write_short(*level as i16);
                b.write_short(*total as i16);
            }
            Self::EntityProperties {
                entity_id,
                properties,
            } => {
                b.write_int(*entity_id);
                b.write_int(i32_count(properties.len(), "attributes")?);
                for p in properties {
                    b.write_string(&p.key)?;
                    b.write_double(p.base);
                    b.write_short(i16_count(p.modifiers.len(), "attribute modifiers")?);
                    for m in &p.modifiers {
                        b.write_uuid(&m.uuid);
                        b.write_double(m.amount);
                        b.write_byte(m.operation);
                    }
                }
            }
            Self::ChunkData(c) => write_chunk_data(&mut b, c)?,
            Self::MultiBlockChange {
                chunk_x,
                chunk_z,
                records,
            } => {
                let count = u16::try_from(records.len()).map_err(|_| {
                    bad(format!(
                        "{} block changes do not fit a short count",
                        records.len()
                    ))
                })?;
                b.write_int(*chunk_x);
                b.write_int(*chunk_z);
                b.write_short(count as i16);
                b.write_int(i32::from(count) * 4);
                for r in records {
                    let (pos, block) = r.pack();
                    b.write_short(pos);
                    b.write_short(block);
                }
            }
            Self::BlockChange {
                x,
                y,
                z,
                block,
                meta,
            } => {
                b.write_int(*x);
                b.write_byte(*y as i8);
                b.write_int(*z);
                b.write_var_int(*block);
                write_ubyte(&mut b, *meta);
            }
            Self::BlockAction {
                x,
                y,
                z,
                event_id,
                event_param,
                block,
            } => {
                b.write_int(*x);
                b.write_short(*y as i16);
                b.write_int(*z);
                write_ubyte(&mut b, *event_id);
                write_ubyte(&mut b, *event_param);
                b.write_var_int(*block & 4095);
            }
            Self::BlockBreakAnim {
                breaker_id,
                x,
                y,
                z,
                stage,
            } => {
                b.write_var_int(*breaker_id);
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_byte(*stage);
            }
            Self::MapChunkBulk { sky_light, chunks } => {
                write_map_chunk_bulk(&mut b, *sky_light, chunks)?;
            }
            Self::Explosion {
                x,
                y,
                z,
                radius,
                records,
                push,
            } => {
                b.write_float(*x as f32);
                b.write_float(*y as f32);
                b.write_float(*z as f32);
                b.write_float(*radius);
                b.write_int(i32_count(records.len(), "explosion records")?);
                for (dx, dy, dz) in records {
                    b.write_byte(*dx);
                    b.write_byte(*dy);
                    b.write_byte(*dz);
                }
                b.write_float(push.0);
                b.write_float(push.1);
                b.write_float(push.2);
            }
            Self::Effect {
                kind,
                x,
                y,
                z,
                data,
                global,
            } => {
                b.write_int(*kind);
                b.write_int(*x);
                b.write_byte(*y as i8);
                b.write_int(*z);
                b.write_int(*data);
                b.write_boolean(*global);
            }
            Self::SoundEffect {
                name,
                x,
                y,
                z,
                volume,
                pitch,
            } => {
                b.write_string(name)?;
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
                b.write_float(*volume);
                write_ubyte(&mut b, *pitch);
            }
            Self::Particles {
                name,
                x,
                y,
                z,
                ox,
                oy,
                oz,
                speed,
                count,
            } => {
                b.write_string(name)?;
                for v in [x, y, z, ox, oy, oz, speed] {
                    b.write_float(*v);
                }
                b.write_int(*count);
            }
            Self::ChangeGameState { reason, value } => {
                write_ubyte(&mut b, *reason);
                b.write_float(*value);
            }
            Self::SpawnGlobalEntity {
                entity_id,
                kind,
                x,
                y,
                z,
            } => {
                b.write_var_int(*entity_id);
                b.write_byte(*kind);
                b.write_int(*x);
                b.write_int(*y);
                b.write_int(*z);
            }
            Self::OpenWindow {
                window_id,
                inventory_type,
                title,
                slot_count,
                use_title,
                entity_id,
            } => {
                write_ubyte(&mut b, *window_id);
                write_ubyte(&mut b, *inventory_type);
                b.write_string(title)?;
                write_ubyte(&mut b, *slot_count);
                b.write_boolean(*use_title);
                if *inventory_type == 11 {
                    b.write_int(entity_id.unwrap_or(0));
                }
            }
            Self::CloseWindow { window_id } => write_ubyte(&mut b, *window_id),
            Self::SetSlot {
                window_id,
                slot,
                item,
            } => {
                b.write_byte(*window_id);
                b.write_short(*slot);
                write_slot(&mut b, item.as_ref())?;
            }
            Self::WindowItems { window_id, items } => {
                write_ubyte(&mut b, *window_id);
                b.write_short(i16_count(items.len(), "window slots")?);
                for item in items {
                    write_slot(&mut b, item.as_ref())?;
                }
            }
            Self::WindowProperty {
                window_id,
                property,
                value,
            } => {
                write_ubyte(&mut b, *window_id);
                b.write_short(*property);
                b.write_short(*value);
            }
            Self::ConfirmTransaction {
                window_id,
                action,
                accepted,
            } => {
                b.write_byte(*window_id);
                b.write_short(*action);
                b.write_boolean(*accepted);
            }
            Self::UpdateSign { x, y, z, lines } => {
                b.write_int(*x);
                b.write_short(*y as i16);
                b.write_int(*z);
                write_sign_lines(&mut b, lines)?;
            }
            Self::Maps { map_id, data } => {
                b.write_var_int(*map_id);
                b.write_short(u16_len(data.len(), "map data")? as i16);
                b.write_bytes(data);
            }
            Self::UpdateTileEntity {
                x,
                y,
                z,
                action,
                nbt,
            } => {
                b.write_int(*x);
                b.write_short(*y as i16);
                b.write_int(*z);
                write_ubyte(&mut b, *action);
                b.write_nbt(nbt.as_ref())?;
            }
            Self::Statistics { entries } => {
                b.write_var_int(i32_count(entries.len(), "statistics")?);
                for (name, value) in entries {
                    b.write_string(name)?;
                    b.write_var_int(*value);
                }
            }
            Self::PlayerListItem { name, online, ping } => {
                b.write_string(name)?;
                b.write_boolean(*online);
                b.write_short(*ping);
            }
            Self::PlayerAbilities {
                invulnerable,
                flying,
                allow_flying,
                creative,
                fly_speed,
                walk_speed,
            } => {
                b.write_byte(ability_flags(
                    *invulnerable,
                    *flying,
                    *allow_flying,
                    *creative,
                ));
                b.write_float(*fly_speed);
                b.write_float(*walk_speed);
            }
            Self::TabComplete { matches } => {
                b.write_var_int(i32_count(matches.len(), "tab completions")?);
                for m in matches {
                    b.write_string(m)?;
                }
            }
            Self::ScoreboardObjective {
                name,
                display_name,
                action,
            } => {
                b.write_string(name)?;
                b.write_string(display_name)?;
                b.write_byte(*action);
            }
            Self::UpdateScore {
                player,
                action,
                objective,
                value,
            } => {
                b.write_string(player)?;
                b.write_byte(*action);
                if *action != 1 {
                    b.write_string(objective)?;
                    b.write_int(*value);
                }
            }
            Self::DisplayScoreboard {
                position,
                objective,
            } => {
                b.write_byte(*position);
                b.write_string(objective)?;
            }
            Self::Teams {
                name,
                mode,
                display_name,
                prefix,
                suffix,
                friendly_flags,
                players,
            } => {
                b.write_string(name)?;
                b.write_byte(*mode);
                if *mode == 0 || *mode == 2 {
                    b.write_string(display_name)?;
                    b.write_string(prefix)?;
                    b.write_string(suffix)?;
                    b.write_byte(*friendly_flags);
                }
                if *mode == 0 || *mode == 3 || *mode == 4 {
                    b.write_short(i16_count(players.len(), "team players")?);
                    for p in players {
                        b.write_string(p)?;
                    }
                }
            }
            Self::CustomPayload { channel, data } => {
                b.write_string(channel)?;
                b.write_short(u16_len(data.len(), "custom payload")? as i16);
                b.write_bytes(data);
            }
        }
        Ok((self.id(), b))
    }
}

// ---------------------------------------------------------------------------
// Serverbound packets
// ---------------------------------------------------------------------------

/// A serverbound PLAY packet (`EnumConnectionState.PLAY`, client to server).
#[derive(Debug, Clone, PartialEq)]
pub enum ClientPacket {
    /// `C00PacketKeepAlive` (0x00): echoes the id of the last
    /// `S00PacketKeepAlive`.
    KeepAlive { id: i32 },
    /// `C01PacketChatMessage` (0x01): a chat line or command. The Java
    /// constructor cuts it to 100 UTF-16 code units, and encoding does the
    /// same; the server reads at most 100 characters.
    Chat { message: String },
    /// `C02PacketUseEntity` (0x02): action byte 0 interact, 1 attack. The
    /// server indexes the action table with `readByte() % 2`.
    UseEntity { target_id: i32, attack: bool },
    /// `C03PacketPlayer` (0x03): only the on-ground flag.
    Player { on_ground: bool },
    /// `C03PacketPlayer.C04PacketPlayerPosition` (0x04). Wire order is x, y,
    /// stance, z, on-ground: `EntityClientPlayerMP.sendMotionUpdates` passes
    /// `boundingBox.minY` (feet) as `y` and `posY` (eyes) as `stance`.
    PlayerPosition {
        x: f64,
        y: f64,
        stance: f64,
        z: f64,
        on_ground: bool,
    },
    /// `C03PacketPlayer.C05PacketPlayerLook` (0x05).
    PlayerLook {
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    /// `C03PacketPlayer.C06PacketPlayerPosLook` (0x06): wire order x, y,
    /// stance, z, yaw, pitch, on-ground, as for `C04`. While riding the
    /// client sends `(motionX, -999, -999, motionZ)` instead of a position.
    PlayerPosLook {
        x: f64,
        y: f64,
        stance: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    /// `C07PacketPlayerDigging` (0x07): status 0 start, 1 cancel, 2 finish,
    /// 3 drop stack, 4 drop item, 5 release the used item. `y` goes on the
    /// wire as one unsigned byte (`writeByte` truncation).
    PlayerDigging {
        status: u8,
        x: i32,
        y: i32,
        z: i32,
        face: u8,
    },
    /// `C08PacketPlayerBlockPlacement` (0x08): `y` is one unsigned byte.
    /// `PlayerControllerMP.sendUseItem` sends x = y = z = -1 with `direction`
    /// 255 to use the held item without a target block (y = -1 goes out as
    /// 0xFF). Each hit offset is sent as the byte `(int)(hit * 16.0F)`
    /// ([`HIT_SCALE`]) and read back as `unsigned / 16.0F`.
    PlayerBlockPlacement {
        x: i32,
        y: i32,
        z: i32,
        direction: u8,
        item: Option<Slot>,
        hit_x: f32,
        hit_y: f32,
        hit_z: f32,
    },
    /// `C09PacketHeldItemChange` (0x09): hotbar slot 0..=8.
    HeldItemChange { slot: i16 },
    /// `C0APacketAnimation` (0x0A): kind 1 is the arm swing, the only kind
    /// `NetHandlerPlayServer.processAnimation` acts on.
    Animation { entity_id: i32, kind: u8 },
    /// `C0BPacketEntityAction` (0x0B): action 1 sneak, 2 stop sneaking,
    /// 3 leave bed, 4 start sprinting, 5 stop sprinting, 6 horse jump
    /// (`jump_boost` 0..=100), 7 open the horse inventory.
    EntityAction {
        entity_id: i32,
        action: u8,
        jump_boost: i32,
    },
    /// `C0CPacketInput` (0x0C): steering while riding.
    Input {
        strafe: f32,
        forward: f32,
        jump: bool,
        sneak: bool,
    },
    /// `C0DPacketCloseWindow` (0x0D).
    CloseWindow { window_id: u8 },
    /// `C0EPacketClickWindow` (0x0E): `action` is the transaction number the
    /// server confirms with `S32PacketConfirmTransaction`; `item` is the
    /// stack the client predicts the click affects.
    ClickWindow {
        window_id: u8,
        slot: i16,
        button: u8,
        action: i16,
        mode: u8,
        item: Option<Slot>,
    },
    /// `C0FPacketConfirmTransaction` (0x0F).
    ConfirmTransaction {
        window_id: u8,
        action: i16,
        accepted: bool,
    },
    /// `C10PacketCreativeInventoryAction` (0x10).
    CreativeInventoryAction { slot: i16, item: Option<Slot> },
    /// `C11PacketEnchantItem` (0x11): `enchantment` is the table row 0..=2.
    EnchantItem { window_id: u8, enchantment: u8 },
    /// `C12PacketUpdateSign` (0x12): `y` is a short on the wire; the server
    /// reads each line with a 15-character limit.
    UpdateSign {
        x: i32,
        y: i32,
        z: i32,
        lines: [String; 4],
    },
    /// `C13PacketPlayerAbilities` (0x13): the same flag byte as
    /// `S39PacketPlayerAbilities`, then the two speeds.
    PlayerAbilities {
        invulnerable: bool,
        flying: bool,
        allow_flying: bool,
        creative: bool,
        fly_speed: f32,
        walk_speed: f32,
    },
    /// `C14PacketTabComplete` (0x14): `writePacketData` cuts the text to
    /// 32767 UTF-16 code units.
    TabComplete { text: String },
    /// `C15PacketClientSettings` (0x15): locale such as `en_US` (at most 7
    /// characters), view distance, chat visibility 0 full / 1 system /
    /// 2 hidden, chat colours, difficulty 0..=3, show cape.
    ClientSettings {
        locale: String,
        view_distance: u8,
        chat_visibility: u8,
        chat_colors: bool,
        difficulty: u8,
        show_cape: bool,
    },
    /// `C16PacketClientStatus` (0x16): 0 respawn, 1 request statistics,
    /// 2 open-inventory achievement. The server indexes its table with
    /// `readByte() % 3`.
    ClientStatus { action: u8 },
    /// `C17PacketCustomPayload` (0x17): plugin channel message. The Java
    /// constructor rejects payloads of 32767 bytes or more.
    CustomPayload { channel: String, data: Vec<u8> },
}

/// `C08PacketPlayerBlockPlacement.writePacketData`: `writeByte((int)(hit *
/// 16.0F))`. Rust's float-to-int `as` saturates and maps NaN to 0 exactly as
/// Java's `(int)` does, and the byte keeps the low 8 bits.
fn hit_to_byte(hit: f32) -> i8 {
    (hit * HIT_SCALE) as i32 as i8
}

impl ClientPacket {
    /// The packet's id in the `EnumConnectionState.PLAY` serverbound registry.
    pub fn id(&self) -> i32 {
        match self {
            Self::KeepAlive { .. } => 0x00,
            Self::Chat { .. } => 0x01,
            Self::UseEntity { .. } => 0x02,
            Self::Player { .. } => 0x03,
            Self::PlayerPosition { .. } => 0x04,
            Self::PlayerLook { .. } => 0x05,
            Self::PlayerPosLook { .. } => 0x06,
            Self::PlayerDigging { .. } => 0x07,
            Self::PlayerBlockPlacement { .. } => 0x08,
            Self::HeldItemChange { .. } => 0x09,
            Self::Animation { .. } => 0x0A,
            Self::EntityAction { .. } => 0x0B,
            Self::Input { .. } => 0x0C,
            Self::CloseWindow { .. } => 0x0D,
            Self::ClickWindow { .. } => 0x0E,
            Self::ConfirmTransaction { .. } => 0x0F,
            Self::CreativeInventoryAction { .. } => 0x10,
            Self::EnchantItem { .. } => 0x11,
            Self::UpdateSign { .. } => 0x12,
            Self::PlayerAbilities { .. } => 0x13,
            Self::TabComplete { .. } => 0x14,
            Self::ClientSettings { .. } => 0x15,
            Self::ClientStatus { .. } => 0x16,
            Self::CustomPayload { .. } => 0x17,
        }
    }

    /// Each `C..Packet.writePacketData` (with the truncation some
    /// constructors apply first): the packet id and its payload.
    pub fn encode(&self) -> Result<(i32, PacketBuffer), PlayError> {
        let mut b = PacketBuffer::new();
        match self {
            Self::KeepAlive { id } => b.write_int(*id),
            Self::Chat { message } => b.write_string(&truncate_utf16(message, 100))?,
            Self::UseEntity { target_id, attack } => {
                b.write_int(*target_id);
                b.write_byte(i8::from(*attack));
            }
            Self::Player { on_ground } => b.write_boolean(*on_ground),
            Self::PlayerPosition {
                x,
                y,
                stance,
                z,
                on_ground,
            } => {
                b.write_double(*x);
                b.write_double(*y);
                b.write_double(*stance);
                b.write_double(*z);
                b.write_boolean(*on_ground);
            }
            Self::PlayerLook {
                yaw,
                pitch,
                on_ground,
            } => {
                b.write_float(*yaw);
                b.write_float(*pitch);
                b.write_boolean(*on_ground);
            }
            Self::PlayerPosLook {
                x,
                y,
                stance,
                z,
                yaw,
                pitch,
                on_ground,
            } => {
                b.write_double(*x);
                b.write_double(*y);
                b.write_double(*stance);
                b.write_double(*z);
                b.write_float(*yaw);
                b.write_float(*pitch);
                b.write_boolean(*on_ground);
            }
            Self::PlayerDigging {
                status,
                x,
                y,
                z,
                face,
            } => {
                write_ubyte(&mut b, *status);
                b.write_int(*x);
                b.write_byte(*y as i8);
                b.write_int(*z);
                write_ubyte(&mut b, *face);
            }
            Self::PlayerBlockPlacement {
                x,
                y,
                z,
                direction,
                item,
                hit_x,
                hit_y,
                hit_z,
            } => {
                b.write_int(*x);
                b.write_byte(*y as i8);
                b.write_int(*z);
                write_ubyte(&mut b, *direction);
                write_slot(&mut b, item.as_ref())?;
                b.write_byte(hit_to_byte(*hit_x));
                b.write_byte(hit_to_byte(*hit_y));
                b.write_byte(hit_to_byte(*hit_z));
            }
            Self::HeldItemChange { slot } => b.write_short(*slot),
            Self::Animation { entity_id, kind } => {
                b.write_int(*entity_id);
                write_ubyte(&mut b, *kind);
            }
            Self::EntityAction {
                entity_id,
                action,
                jump_boost,
            } => {
                b.write_int(*entity_id);
                write_ubyte(&mut b, *action);
                b.write_int(*jump_boost);
            }
            Self::Input {
                strafe,
                forward,
                jump,
                sneak,
            } => {
                b.write_float(*strafe);
                b.write_float(*forward);
                b.write_boolean(*jump);
                b.write_boolean(*sneak);
            }
            Self::CloseWindow { window_id } => write_ubyte(&mut b, *window_id),
            Self::ClickWindow {
                window_id,
                slot,
                button,
                action,
                mode,
                item,
            } => {
                write_ubyte(&mut b, *window_id);
                b.write_short(*slot);
                write_ubyte(&mut b, *button);
                b.write_short(*action);
                write_ubyte(&mut b, *mode);
                write_slot(&mut b, item.as_ref())?;
            }
            Self::ConfirmTransaction {
                window_id,
                action,
                accepted,
            } => {
                write_ubyte(&mut b, *window_id);
                b.write_short(*action);
                b.write_boolean(*accepted);
            }
            Self::CreativeInventoryAction { slot, item } => {
                b.write_short(*slot);
                write_slot(&mut b, item.as_ref())?;
            }
            Self::EnchantItem {
                window_id,
                enchantment,
            } => {
                write_ubyte(&mut b, *window_id);
                write_ubyte(&mut b, *enchantment);
            }
            Self::UpdateSign { x, y, z, lines } => {
                b.write_int(*x);
                b.write_short(*y as i16);
                b.write_int(*z);
                write_sign_lines(&mut b, lines)?;
            }
            Self::PlayerAbilities {
                invulnerable,
                flying,
                allow_flying,
                creative,
                fly_speed,
                walk_speed,
            } => {
                b.write_byte(ability_flags(
                    *invulnerable,
                    *flying,
                    *allow_flying,
                    *creative,
                ));
                b.write_float(*fly_speed);
                b.write_float(*walk_speed);
            }
            Self::TabComplete { text } => b.write_string(&truncate_utf16(text, 32767))?,
            Self::ClientSettings {
                locale,
                view_distance,
                chat_visibility,
                chat_colors,
                difficulty,
                show_cape,
            } => {
                b.write_string(locale)?;
                write_ubyte(&mut b, *view_distance);
                write_ubyte(&mut b, *chat_visibility);
                b.write_boolean(*chat_colors);
                write_ubyte(&mut b, *difficulty);
                b.write_boolean(*show_cape);
            }
            Self::ClientStatus { action } => write_ubyte(&mut b, *action),
            Self::CustomPayload { channel, data } => {
                if data.len() >= 32767 {
                    return Err(bad(format!(
                        "Payload may not be larger than 32k (got {} bytes)",
                        data.len()
                    )));
                }
                b.write_string(channel)?;
                b.write_short(data.len() as i16);
                b.write_bytes(data);
            }
        }
        Ok((self.id(), b))
    }

    /// Each `C..Packet.readPacketData` as the server runs it, then
    /// `MessageDeserializer.decode`'s leftover check (for tests and mock
    /// servers).
    pub fn decode(id: i32, buf: &mut PacketBuffer) -> Result<ClientPacket, PlayError> {
        let packet = Self::read_body(id, buf)?;
        check_consumed(id, buf)?;
        Ok(packet)
    }

    fn read_body(id: i32, b: &mut PacketBuffer) -> Result<ClientPacket, PlayError> {
        Ok(match id {
            0x00 => Self::KeepAlive { id: b.read_int()? },
            0x01 => Self::Chat {
                message: b.read_string(100)?.replace("${jndi:ldap", ""),
            },
            0x02 => {
                let target_id = b.read_int()?;
                let action = b.read_byte()?;
                if action < 0 {
                    // `field_151421_c[readByte() % 2]` with a negative index.
                    return Err(bad(format!(
                        "use-entity action {action} has no table entry"
                    )));
                }
                Self::UseEntity {
                    target_id,
                    attack: action % 2 == 1,
                }
            }
            0x03 => Self::Player {
                on_ground: read_ubyte(b)? != 0,
            },
            0x04 => Self::PlayerPosition {
                x: b.read_double()?,
                y: b.read_double()?,
                stance: b.read_double()?,
                z: b.read_double()?,
                on_ground: read_ubyte(b)? != 0,
            },
            0x05 => Self::PlayerLook {
                yaw: b.read_float()?,
                pitch: b.read_float()?,
                on_ground: read_ubyte(b)? != 0,
            },
            0x06 => Self::PlayerPosLook {
                x: b.read_double()?,
                y: b.read_double()?,
                stance: b.read_double()?,
                z: b.read_double()?,
                yaw: b.read_float()?,
                pitch: b.read_float()?,
                on_ground: read_ubyte(b)? != 0,
            },
            0x07 => Self::PlayerDigging {
                status: read_ubyte(b)?,
                x: b.read_int()?,
                y: i32::from(read_ubyte(b)?),
                z: b.read_int()?,
                face: read_ubyte(b)?,
            },
            0x08 => Self::PlayerBlockPlacement {
                x: b.read_int()?,
                y: i32::from(read_ubyte(b)?),
                z: b.read_int()?,
                direction: read_ubyte(b)?,
                item: read_slot(b)?,
                hit_x: f32::from(read_ubyte(b)?) / HIT_SCALE,
                hit_y: f32::from(read_ubyte(b)?) / HIT_SCALE,
                hit_z: f32::from(read_ubyte(b)?) / HIT_SCALE,
            },
            0x09 => Self::HeldItemChange {
                slot: b.read_short()?,
            },
            0x0A => Self::Animation {
                entity_id: b.read_int()?,
                kind: read_ubyte(b)?,
            },
            0x0B => Self::EntityAction {
                entity_id: b.read_int()?,
                action: read_ubyte(b)?,
                jump_boost: b.read_int()?,
            },
            0x0C => Self::Input {
                strafe: b.read_float()?,
                forward: b.read_float()?,
                jump: b.read_boolean()?,
                sneak: b.read_boolean()?,
            },
            0x0D => Self::CloseWindow {
                window_id: read_ubyte(b)?,
            },
            0x0E => Self::ClickWindow {
                window_id: read_ubyte(b)?,
                slot: b.read_short()?,
                button: read_ubyte(b)?,
                action: b.read_short()?,
                mode: read_ubyte(b)?,
                item: read_slot(b)?,
            },
            0x0F => Self::ConfirmTransaction {
                window_id: read_ubyte(b)?,
                action: b.read_short()?,
                accepted: b.read_byte()? != 0,
            },
            0x10 => Self::CreativeInventoryAction {
                slot: b.read_short()?,
                item: read_slot(b)?,
            },
            0x11 => Self::EnchantItem {
                window_id: read_ubyte(b)?,
                enchantment: read_ubyte(b)?,
            },
            0x12 => Self::UpdateSign {
                x: b.read_int()?,
                y: i32::from(b.read_short()?),
                z: b.read_int()?,
                lines: read_sign_lines(b)?,
            },
            0x13 => {
                let flags = b.read_byte()?;
                Self::PlayerAbilities {
                    invulnerable: flags & 1 != 0,
                    flying: flags & 2 != 0,
                    allow_flying: flags & 4 != 0,
                    creative: flags & 8 != 0,
                    fly_speed: b.read_float()?,
                    walk_speed: b.read_float()?,
                }
            }
            0x14 => Self::TabComplete {
                text: b.read_string(32767)?,
            },
            0x15 => Self::ClientSettings {
                locale: b.read_string(7)?,
                view_distance: read_ubyte(b)?,
                chat_visibility: read_ubyte(b)?,
                chat_colors: b.read_boolean()?,
                difficulty: read_ubyte(b)?,
                show_cape: b.read_boolean()?,
            },
            0x16 => {
                let action = b.read_byte()?;
                if action < 0 {
                    // `field_151404_e[readByte() % 3]` with a negative index.
                    return Err(bad(format!("client status {action} has no table entry")));
                }
                Self::ClientStatus {
                    action: (action % 3) as u8,
                }
            }
            0x17 => {
                let channel = b.read_string(20)?;
                let len = b.read_short()?;
                if len < 0 {
                    return Err(bad(format!("negative custom payload length {len}")));
                }
                // The server reads the data only for 0 < len < 32767; at
                // 32767 the bytes stay unread and the leftover check fails.
                let data = if len > 0 && len < 32767 {
                    b.read_bytes(len as usize)?
                } else {
                    Vec::new()
                };
                Self::CustomPayload { channel, data }
            }
            other => return Err(PlayError::UnknownPacket { id: other }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet;
    use std::collections::BTreeSet;

    /// Decode clientbound packet `id` from bytes assembled the way the
    /// matching `writePacketData` writes them.
    fn server(id: i32, build: impl FnOnce(&mut PacketBuffer)) -> Result<ServerPacket, PlayError> {
        let mut b = PacketBuffer::new();
        build(&mut b);
        ServerPacket::decode(id, &mut b)
    }

    fn client(id: i32, build: impl FnOnce(&mut PacketBuffer)) -> Result<ClientPacket, PlayError> {
        let mut b = PacketBuffer::new();
        build(&mut b);
        ClientPacket::decode(id, &mut b)
    }

    fn server_roundtrip(p: &ServerPacket) {
        let (id, buf) = p.encode().unwrap();
        assert_eq!(id, p.id());
        assert_eq!(&decode_frame(id, buf).unwrap(), p);
    }

    fn client_roundtrip(p: &ClientPacket) {
        let (id, mut buf) = p.encode().unwrap();
        assert_eq!(id, p.id());
        assert_eq!(&ClientPacket::decode(id, &mut buf).unwrap(), p);
    }

    fn encoded(p: &ClientPacket) -> Vec<u8> {
        p.encode().unwrap().1.into_inner()
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn pattern(len: usize, seed: u8) -> Vec<u8> {
        (0..len)
            .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
            .collect()
    }

    /// A `DataWatcher` entry header byte.
    fn header(kind: u8, index: u8) -> i8 {
        ((kind << 5) | index) as i8
    }

    fn sample_tag() -> NbtCompound {
        let mut t = NbtCompound::new();
        t.put_string("Name", "Excalibur".to_string());
        t.put_int("RepairCost", 3);
        t
    }

    /// A packet body builder, boxed so a table of them can be looped over.
    type Build = Box<dyn FnOnce(&mut PacketBuffer)>;

    fn is_bad_data<T>(r: Result<T, PlayError>) -> bool {
        matches!(r, Err(PlayError::BadData(_)))
    }

    // --- Slots ---

    #[test]
    fn empty_slot_is_a_lone_minus_one() {
        let mut b = PacketBuffer::new();
        write_slot(&mut b, None).unwrap();
        assert_eq!(b.as_slice(), &[0xFF, 0xFF]);
        assert_eq!(read_slot(&mut b).unwrap(), None);
        assert_eq!(b.remaining(), 0);

        // Any negative id is empty, and nothing after it belongs to the slot.
        let mut b = PacketBuffer::from_bytes(vec![0x80, 0x00, 0x2A]);
        assert_eq!(read_slot(&mut b).unwrap(), None);
        assert_eq!(b.remaining(), 1);
    }

    #[test]
    fn slot_with_nbt_matches_hand_assembled_bytes() {
        let tag = sample_tag();
        let gz = mc_nbt::compress_root(&tag).unwrap();
        let mut wire = PacketBuffer::new();
        wire.write_short(276);
        wire.write_byte(1);
        wire.write_short(17);
        wire.write_short(gz.len() as i16);
        wire.write_bytes(&gz);

        let slot = read_slot(&mut wire).unwrap().unwrap();
        let expected = Slot {
            id: 276,
            count: 1,
            damage: 17,
            tag: Some(tag),
        };
        assert_eq!(slot, expected);
        assert_eq!(wire.remaining(), 0);

        let mut out = PacketBuffer::new();
        write_slot(&mut out, Some(&slot)).unwrap();
        assert_eq!(out.as_slice(), wire.as_slice());

        // No tag: the NBT length is -1.
        let plain = Slot {
            id: 1,
            count: 64,
            damage: 0,
            tag: None,
        };
        let mut out = PacketBuffer::new();
        write_slot(&mut out, Some(&plain)).unwrap();
        assert_eq!(out.as_slice(), &[0, 1, 64, 0, 0, 0xFF, 0xFF]);
        assert_eq!(read_slot(&mut out).unwrap(), Some(plain));
    }

    #[test]
    fn slot_with_negative_id_is_refused() {
        let slot = Slot {
            id: -1,
            count: 1,
            damage: 0,
            tag: None,
        };
        assert!(is_bad_data(write_slot(
            &mut PacketBuffer::new(),
            Some(&slot)
        )));
    }

    // --- DataWatcher ---

    #[test]
    fn metadata_of_every_type_matches_hand_assembled_bytes() {
        let mut wire = PacketBuffer::new();
        wire.write_byte(header(0, 0));
        wire.write_byte(-5);
        wire.write_byte(header(1, 1));
        wire.write_short(300);
        wire.write_byte(header(2, 2));
        wire.write_int(-70_000);
        wire.write_byte(header(3, 6));
        wire.write_float(20.0);
        wire.write_byte(header(4, 10));
        wire.write_string("Dinnerbone").unwrap();
        wire.write_byte(header(5, 11));
        wire.write_short(1);
        wire.write_byte(64);
        wire.write_short(0);
        wire.write_short(-1);
        wire.write_byte(header(5, 12));
        wire.write_short(-1);
        wire.write_byte(header(6, 31));
        wire.write_int(1);
        wire.write_int(-2);
        wire.write_int(3);
        wire.write_byte(127);

        let list = read_metadata(&mut wire).unwrap();
        assert_eq!(wire.remaining(), 0);
        let expected = vec![
            WatchedObject {
                index: 0,
                value: MetaValue::Byte(-5),
            },
            WatchedObject {
                index: 1,
                value: MetaValue::Short(300),
            },
            WatchedObject {
                index: 2,
                value: MetaValue::Int(-70_000),
            },
            WatchedObject {
                index: 6,
                value: MetaValue::Float(20.0),
            },
            WatchedObject {
                index: 10,
                value: MetaValue::String("Dinnerbone".into()),
            },
            WatchedObject {
                index: 11,
                value: MetaValue::Slot(Some(Slot {
                    id: 1,
                    count: 64,
                    damage: 0,
                    tag: None,
                })),
            },
            WatchedObject {
                index: 12,
                value: MetaValue::Slot(None),
            },
            WatchedObject {
                index: 31,
                value: MetaValue::Coords(1, -2, 3),
            },
        ];
        assert_eq!(list, expected);
        for (entry, kind) in list.iter().zip([0, 1, 2, 3, 4, 5, 5, 6]) {
            assert_eq!(entry.value.type_id(), kind);
        }

        let mut out = PacketBuffer::new();
        write_metadata(&mut out, &list).unwrap();
        assert_eq!(out.as_slice(), wire.as_slice());
    }

    #[test]
    fn empty_metadata_is_just_the_terminator() {
        let mut out = PacketBuffer::new();
        write_metadata(&mut out, &[]).unwrap();
        assert_eq!(out.as_slice(), &[0x7F]);
        assert_eq!(read_metadata(&mut out).unwrap(), Vec::new());
    }

    #[test]
    fn bad_metadata_is_rejected() {
        // Type 7 has no case in readWatchedListFromPacketBuffer.
        let mut b = PacketBuffer::from_bytes(vec![header(7, 3) as u8, 0, 0x7F]);
        assert!(is_bad_data(read_metadata(&mut b)));
        // A list without its terminator runs off the end.
        let mut b = PacketBuffer::from_bytes(vec![header(0, 0) as u8, 1]);
        assert!(matches!(read_metadata(&mut b), Err(PlayError::Read(_))));
        // A Float at index 31 would be the terminator; indexes stop at 31.
        let float31 = WatchedObject {
            index: 31,
            value: MetaValue::Float(1.0),
        };
        assert!(is_bad_data(write_metadata(
            &mut PacketBuffer::new(),
            &[float31]
        )));
        let index32 = WatchedObject {
            index: 32,
            value: MetaValue::Byte(0),
        };
        assert!(is_bad_data(write_metadata(
            &mut PacketBuffer::new(),
            &[index32]
        )));
    }

    // --- S21 / S26 chunk payloads ---

    fn chunk_wire(
        x: i32,
        z: i32,
        full: bool,
        primary: u16,
        add: u16,
        compressed: &[u8],
    ) -> impl FnOnce(&mut PacketBuffer) + '_ {
        move |b: &mut PacketBuffer| {
            b.write_int(x);
            b.write_int(z);
            b.write_boolean(full);
            b.write_short(primary as i16);
            b.write_short(add as i16);
            b.write_int(compressed.len() as i32);
            b.write_bytes(compressed);
        }
    }

    #[test]
    fn chunk_data_inflates_into_the_java_buffer() {
        // Two sections (0 and 2) with sky light and no add data, plus biomes:
        // what `S21PacketChunkData.func_149269_a` deflates.
        let primary = 0b101;
        let real_len = 2 * (4096 + 3 * 2048) + 256;
        let raw = pattern(real_len, 7);
        let compressed = zlib(&raw);
        let p = server(0x21, chunk_wire(-3, 7, true, primary, 0, &compressed)).unwrap();
        let ServerPacket::ChunkData(c) = p else {
            panic!("{p:?}")
        };
        assert_eq!(
            (c.x, c.z, c.full, c.primary, c.add),
            (-3, 7, true, 0b101, 0)
        );
        // Java reserves 12288 bytes per section and zero-fills the rest.
        assert_eq!(c.data.len(), 2 * 12288 + 256);
        assert_eq!(&c.data[..real_len], &raw[..]);
        assert!(c.data[real_len..].iter().all(|&v| v == 0));
        assert!(!c.is_unload());
    }

    #[test]
    fn chunk_data_high_sections_and_unload() {
        // Section 15 sets the sign bit of the bitmap short.
        let raw = pattern(12288, 1);
        let p = server(0x21, chunk_wire(0, 0, false, 0x8000, 0x8000, &zlib(&raw))).unwrap();
        let ServerPacket::ChunkData(c) = p else {
            panic!("{p:?}")
        };
        assert_eq!((c.primary, c.add, c.data.len()), (0x8000, 0x8000, 12288));
        assert_eq!(c.data, raw);

        // Full with an empty bitmap: the unload form (biomes only).
        let p = server(0x21, chunk_wire(4, 5, true, 0, 0, &zlib(&[0; 256]))).unwrap();
        let ServerPacket::ChunkData(c) = p else {
            panic!("{p:?}")
        };
        assert!(c.is_unload());
        assert_eq!(c.data.len(), 256);
    }

    #[test]
    fn chunk_data_short_or_corrupt_streams() {
        let raw = pattern(4096 + 3 * 2048 + 256, 9);
        let compressed = zlib(&raw);
        // A stream cut short is zero padding, not an error (Java ignores
        // `needsInput()`).
        let cut = &compressed[..compressed.len() / 2];
        let p = server(0x21, chunk_wire(0, 0, true, 1, 0, cut)).unwrap();
        let ServerPacket::ChunkData(c) = p else {
            panic!("{p:?}")
        };
        assert_eq!(c.data.len(), 12288 + 256);
        let produced = c.data.iter().zip(&raw).take_while(|(a, b)| a == b).count();
        assert!(produced > 0 && produced < raw.len());

        // Garbage is "Bad compressed data format".
        let garbage = [0x78, 0x9C, 0xFF, 0xFF, 0xFF, 0xFF];
        let err = server(0x21, chunk_wire(0, 0, true, 1, 0, &garbage)).unwrap_err();
        assert!(
            err.to_string().contains("Bad compressed data format"),
            "{err}"
        );

        // Negative or oversized compressed lengths never allocate.
        for len in [-1, i32::MAX] {
            let r = server(0x21, |b| {
                b.write_int(0);
                b.write_int(0);
                b.write_boolean(true);
                b.write_short(1);
                b.write_short(0);
                b.write_int(len);
            });
            assert!(is_bad_data(r), "length {len}");
        }
    }

    /// Bytes as `S26PacketMapChunkBulk.writePacketData` lays them out.
    fn bulk_wire(sky: bool, chunks: &[(i32, i32, u16, u16, Vec<u8>)]) -> PacketBuffer {
        let raw: Vec<u8> = chunks.iter().flat_map(|c| c.4.iter().copied()).collect();
        let compressed = zlib(&raw);
        let mut b = PacketBuffer::new();
        b.write_short(chunks.len() as i16);
        b.write_int(compressed.len() as i32);
        b.write_boolean(sky);
        b.write_bytes(&compressed);
        for (x, z, primary, add, _) in chunks {
            b.write_int(*x);
            b.write_int(*z);
            b.write_short(*primary as i16);
            b.write_short(*add as i16);
        }
        b
    }

    #[test]
    fn map_chunk_bulk_splits_per_chunk_with_sky_light() {
        // A: one section, no add. B: two sections, add data for section 1.
        let a_len = 8192 + 256 + 2048; // blocks/meta/light, biomes, sky
        let b_len = 2 * 8192 + 256 + 2048 + 2 * 2048; // + one add section
        assert_eq!((a_len, b_len), (10496, 22784));
        let a = (1, 2, 0b1, 0, pattern(a_len, 1));
        let b = (-1, -2, 0b11, 0b10, pattern(b_len, 2));
        let mut wire = bulk_wire(true, &[a.clone(), b.clone()]);
        let p = ServerPacket::decode(0x26, &mut wire).unwrap();
        let expected = ServerPacket::MapChunkBulk {
            sky_light: true,
            chunks: vec![
                ChunkData {
                    x: a.0,
                    z: a.1,
                    full: true,
                    primary: a.2,
                    add: a.3,
                    data: a.4,
                },
                ChunkData {
                    x: b.0,
                    z: b.1,
                    full: true,
                    primary: b.2,
                    add: b.3,
                    data: b.4,
                },
            ],
        };
        assert_eq!(p, expected);
        server_roundtrip(&p);
    }

    #[test]
    fn map_chunk_bulk_without_sky_light() {
        // The Nether: no sky light, so each section is 2048 bytes shorter.
        let a_len = 8192 + 256;
        let b_len = 3 * 8192 + 256 + 2 * 2048;
        let a = (0, 0, 0b1, 0, pattern(a_len, 3));
        let b = (5, 6, 0b111, 0b101, pattern(b_len, 4));
        let mut wire = bulk_wire(false, &[a.clone(), b.clone()]);
        let ServerPacket::MapChunkBulk { sky_light, chunks } =
            ServerPacket::decode(0x26, &mut wire).unwrap()
        else {
            panic!("not a bulk packet")
        };
        assert!(!sky_light);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].data, a.4);
        assert_eq!((chunks[1].x, chunks[1].z, chunks[1].add), (5, 6, 0b101));
        assert_eq!(chunks[1].data, b.4);
        assert!(chunks.iter().all(|c| c.full));
    }

    #[test]
    fn map_chunk_bulk_pads_short_streams_with_zeros() {
        // Metadata promises two chunks but the stream only holds the first:
        // Java's zero-filled buffer gives the second chunk all zeros.
        let a = pattern(8192 + 256 + 2048, 5);
        let compressed = zlib(&a);
        let mut b = PacketBuffer::new();
        b.write_short(2);
        b.write_int(compressed.len() as i32);
        b.write_boolean(true);
        b.write_bytes(&compressed);
        for x in [0, 1] {
            b.write_int(x);
            b.write_int(0);
            b.write_short(1);
            b.write_short(0);
        }
        let ServerPacket::MapChunkBulk { chunks, .. } = ServerPacket::decode(0x26, &mut b).unwrap()
        else {
            panic!("not a bulk packet")
        };
        assert_eq!(chunks[0].data, a);
        assert_eq!(chunks[1].data, vec![0; a.len()]);
    }

    #[test]
    fn map_chunk_bulk_counts_are_bounded() {
        // Negative count (Java: NegativeArraySizeException).
        assert!(is_bad_data(server(0x26, |b| {
            b.write_short(-1);
            b.write_int(0);
            b.write_boolean(true);
        })));
        // A large count with no metadata behind it.
        assert!(is_bad_data(server(0x26, |b| {
            b.write_short(i16::MAX);
            b.write_int(0);
            b.write_boolean(true);
        })));
        // 400 maximal chunks would inflate to ~79 MB: refused before
        // allocating.
        let compressed = zlib(&[]);
        assert!(is_bad_data(server(0x26, |b| {
            b.write_short(400);
            b.write_int(compressed.len() as i32);
            b.write_boolean(true);
            b.write_bytes(&compressed);
            for _ in 0..400 {
                b.write_int(0);
                b.write_int(0);
                b.write_short(-1);
                b.write_short(-1);
            }
        })));
    }

    #[test]
    fn map_chunk_bulk_encode_checks_lengths() {
        let short = ServerPacket::MapChunkBulk {
            sky_light: true,
            chunks: vec![ChunkData {
                x: 0,
                z: 0,
                full: true,
                primary: 1,
                add: 0,
                data: vec![0; 10],
            }],
        };
        assert!(is_bad_data(short.encode()));
        let partial = ServerPacket::MapChunkBulk {
            sky_light: false,
            chunks: vec![ChunkData {
                x: 0,
                z: 0,
                full: false,
                primary: 0,
                add: 0,
                data: vec![0; 256],
            }],
        };
        assert!(is_bad_data(partial.encode()));
    }

    // --- S22 ---

    #[test]
    fn multi_block_change_records() {
        let records: [(i32, i32); 3] = [
            ((3 << 12) | (15 << 8) | 64, (4000 << 4) | 9), // block id with the sign bit set
            ((15 << 12) | 255, (1 << 4) | 0xF),
            (0, 0),
        ];
        let wire = |count: u16, records: &[(i32, i32)]| {
            let mut b = PacketBuffer::new();
            b.write_int(-2);
            b.write_int(5);
            b.write_short(count as i16);
            b.write_int(records.len() as i32 * 4);
            for (pos, block) in records {
                b.write_short(*pos as i16);
                b.write_short(*block as i16);
            }
            b
        };
        let expected = [
            BlockRecord {
                x: 3,
                y: 64,
                z: 15,
                block: 4000,
                meta: 9,
            },
            BlockRecord {
                x: 15,
                y: 255,
                z: 0,
                block: 1,
                meta: 15,
            },
            BlockRecord {
                x: 0,
                y: 0,
                z: 0,
                block: 0,
                meta: 0,
            },
        ];
        let p = ServerPacket::decode(0x22, &mut wire(3, &records)).unwrap();
        assert_eq!(
            p,
            ServerPacket::MultiBlockChange {
                chunk_x: -2,
                chunk_z: 5,
                records: expected.to_vec(),
            }
        );
        let (_, out) = p.encode().unwrap();
        assert_eq!(out.as_slice(), wire(3, &records).as_slice());

        // The handler stops at whichever ends first: the count or the bytes.
        let ServerPacket::MultiBlockChange { records: got, .. } =
            ServerPacket::decode(0x22, &mut wire(9, &records[..2])).unwrap()
        else {
            panic!()
        };
        assert_eq!(got, expected[..2].to_vec());
        let ServerPacket::MultiBlockChange { records: got, .. } =
            ServerPacket::decode(0x22, &mut wire(1, &records)).unwrap()
        else {
            panic!()
        };
        assert_eq!(got, expected[..1].to_vec());

        // A negative byte count is refused (Java would skip the array).
        assert!(is_bad_data(server(0x22, |b| {
            b.write_int(0);
            b.write_int(0);
            b.write_short(1);
            b.write_int(-4);
        })));
    }

    // --- Entities ---

    #[test]
    fn spawn_player_with_properties() {
        let p = server(0x0C, |b| {
            b.write_var_int(42);
            b.write_string("069a79f4-44e9-4726-a5be-fca90e38aaf5")
                .unwrap();
            b.write_string("Notch").unwrap();
            b.write_var_int(2);
            for (k, v, s) in [("textures", "eyJ0", "c2ln"), ("cape", "", "")] {
                b.write_string(k).unwrap();
                b.write_string(v).unwrap();
                b.write_string(s).unwrap();
            }
            b.write_int(336);
            b.write_int(2048);
            b.write_int(-160);
            b.write_byte(64);
            b.write_byte(-32);
            b.write_short(276);
            b.write_byte(header(0, 0));
            b.write_byte(0);
            b.write_byte(header(1, 1));
            b.write_short(300);
            b.write_byte(127);
        })
        .unwrap();
        let expected = ServerPacket::SpawnPlayer {
            entity_id: 42,
            uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
            name: "Notch".into(),
            properties: vec![
                ("textures".into(), "eyJ0".into(), "c2ln".into()),
                ("cape".into(), String::new(), String::new()),
            ],
            x: 336,
            y: 2048,
            z: -160,
            yaw: 64,
            pitch: -32,
            current_item: 276,
            metadata: vec![
                WatchedObject {
                    index: 0,
                    value: MetaValue::Byte(0),
                },
                WatchedObject {
                    index: 1,
                    value: MetaValue::Short(300),
                },
            ],
        };
        assert_eq!(p, expected);
        server_roundtrip(&p);

        // writePacketData cuts the profile name to 16 characters.
        let mut long = expected.clone();
        if let ServerPacket::SpawnPlayer { name, .. } = &mut long {
            *name = "ABCDEFGHIJKLMNOPQRS".into();
        }
        let (_, buf) = long.encode().unwrap();
        let ServerPacket::SpawnPlayer { name, .. } = decode_frame(0x0C, buf).unwrap() else {
            panic!()
        };
        assert_eq!(name, "ABCDEFGHIJKLMNOP");
    }

    #[test]
    fn spawn_object_speed_follows_positive_data() {
        let wire = |data: i32, speed: bool| {
            move |b: &mut PacketBuffer| {
                b.write_var_int(7);
                b.write_byte(60);
                b.write_int(32);
                b.write_int(64);
                b.write_int(96);
                b.write_byte(10); // pitch comes first on the wire
                b.write_byte(20);
                b.write_int(data);
                if speed {
                    b.write_short(100);
                    b.write_short(-200);
                    b.write_short(300);
                }
            }
        };
        let base = |data: i32, speed: Option<(i16, i16, i16)>| ServerPacket::SpawnObject {
            entity_id: 7,
            kind: 60,
            x: 32,
            y: 64,
            z: 96,
            pitch: 10,
            yaw: 20,
            data,
            speed,
        };
        assert_eq!(server(0x0E, wire(0, false)).unwrap(), base(0, None));
        assert_eq!(
            server(0x0E, wire(5, true)).unwrap(),
            base(5, Some((100, -200, 300)))
        );
        // The rule is `data > 0`, so a negative value carries no speed and
        // shorts after it are leftovers.
        assert_eq!(server(0x0E, wire(-1, false)).unwrap(), base(-1, None));
        assert!(matches!(
            server(0x0E, wire(-1, true)),
            Err(PlayError::TrailingBytes { id: 0x0E, extra: 6 })
        ));
        server_roundtrip(&base(5, Some((1, 2, 3))));
        // Encoding follows writePacketData: no speed unless data > 0.
        let (_, buf) = base(0, Some((1, 2, 3))).encode().unwrap();
        assert_eq!(decode_frame(0x0E, buf).unwrap(), base(0, None));
    }

    #[test]
    fn join_game_splits_the_hardcore_bit() {
        let p = server(0x01, |b| {
            b.write_int(17);
            b.write_byte(0x09);
            b.write_byte(-1);
            b.write_byte(3);
            b.write_byte(200u8 as i8);
            b.write_string("largeBiomes").unwrap();
        })
        .unwrap();
        assert_eq!(
            p,
            ServerPacket::JoinGame {
                entity_id: 17,
                hardcore: true,
                game_type: 1,
                dimension: -1,
                difficulty: 3,
                max_players: 200,
                level_type: "largeBiomes".into(),
            }
        );
        server_roundtrip(&p);
    }

    #[test]
    fn widened_short_fields_keep_wire_order() {
        // S06: health, food (short), saturation.
        let p = server(0x06, |b| {
            b.write_float(20.0);
            b.write_short(18);
            b.write_float(5.0);
        })
        .unwrap();
        assert_eq!(
            p,
            ServerPacket::UpdateHealth {
                health: 20.0,
                food: 18,
                saturation: 5.0,
            }
        );
        // S1F: bar, level, total.
        let p = server(0x1F, |b| {
            b.write_float(0.25);
            b.write_short(7);
            b.write_short(160);
        })
        .unwrap();
        assert_eq!(
            p,
            ServerPacket::SetExperience {
                bar: 0.25,
                level: 7,
                total: 160,
            }
        );
        // S0A: the bed's y is a signed byte.
        let p = server(0x0A, |b| {
            b.write_int(1);
            b.write_int(10);
            b.write_byte(200u8 as i8);
            b.write_int(-10);
        })
        .unwrap();
        assert_eq!(
            p,
            ServerPacket::UseBed {
                entity_id: 1,
                x: 10,
                y: -56,
                z: -10,
            }
        );
        // S25: the stage byte keeps its bits; 255 clears the overlay.
        let p = server(0x25, |b| {
            b.write_var_int(3);
            b.write_int(1);
            b.write_int(2);
            b.write_int(3);
            b.write_byte(-1);
        })
        .unwrap();
        assert!(matches!(p, ServerPacket::BlockBreakAnim { stage: -1, .. }));
    }

    #[test]
    fn entity_properties_and_invalid_operations() {
        let uuid = uuid::Uuid::from_u64_pair(0x0102_0304_0506_0708, 0x1112_1314_1516_1718);
        let wire = |operation: i8| {
            move |b: &mut PacketBuffer| {
                b.write_int(9);
                b.write_int(1);
                b.write_string("generic.movementSpeed").unwrap();
                b.write_double(0.1);
                b.write_short(1);
                b.write_long(0x0102_0304_0506_0708);
                b.write_long(0x1112_1314_1516_1718);
                b.write_double(0.3);
                b.write_byte(operation);
            }
        };
        let p = server(0x20, wire(2)).unwrap();
        assert_eq!(
            p,
            ServerPacket::EntityProperties {
                entity_id: 9,
                properties: vec![EntityProperty {
                    key: "generic.movementSpeed".into(),
                    base: 0.1,
                    modifiers: vec![AttributeModifier {
                        uuid,
                        amount: 0.3,
                        operation: 2,
                    }],
                }],
            }
        );
        // AttributeModifier's constructor only accepts operations 0..=2.
        assert!(is_bad_data(server(0x20, wire(3))));
        assert!(is_bad_data(server(0x20, wire(-1))));
    }

    #[test]
    fn explosion_records_are_relative_to_the_truncated_centre() {
        let p = server(0x27, |b| {
            b.write_float(-1.5);
            b.write_float(64.75);
            b.write_float(10.0);
            b.write_float(3.0);
            b.write_int(2);
            for v in [-1, 0, 1, 2, -3, 0] {
                b.write_byte(v);
            }
            b.write_float(0.5);
            b.write_float(-0.25);
            b.write_float(0.0);
        })
        .unwrap();
        let ServerPacket::Explosion {
            x,
            y,
            z,
            radius,
            records,
            push,
        } = &p
        else {
            panic!("{p:?}")
        };
        assert_eq!((*x, *y, *z, *radius), (-1.5, 64.75, 10.0, 3.0));
        let expected: [(i8, i8, i8); 2] = [(-1, 0, 1), (2, -3, 0)];
        assert_eq!(records.as_slice(), &expected);
        assert_eq!(*push, (0.5, -0.25, 0.0));
        // (int)-1.5 is -1, so the first block is x = -2, not floor-based -3.
        assert_eq!(explosion_block(*x, *y, *z, records[0]), (-2, 64, 11));
        assert_eq!(explosion_block(*x, *y, *z, records[1]), (1, 61, 10));
        server_roundtrip(&p);
    }

    #[test]
    fn sound_effect_is_raw_fixed_point() {
        let p = server(0x29, |b| {
            b.write_string("mob.zombie.say").unwrap();
            b.write_int(804);
            b.write_int(512);
            b.write_int(-8);
            b.write_float(1.0);
            b.write_byte(-1);
        })
        .unwrap();
        let ServerPacket::SoundEffect { x, y, z, pitch, .. } = &p else {
            panic!("{p:?}")
        };
        assert_eq!((*x, *y, *z, *pitch), (804, 512, -8, 255));
        assert_eq!(*x as f32 / SOUND_POSITION_SCALE, 100.5);
        assert_eq!(*z as f32 / SOUND_POSITION_SCALE, -1.0);
        assert_eq!(f32::from(*pitch) / SOUND_PITCH_SCALE, 255.0 / 63.0);
        server_roundtrip(&p);
    }

    // --- Windows, scoreboard, misc ---

    #[test]
    fn open_window_reads_the_horse_id_only_for_type_11() {
        let wire = |kind: u8| {
            move |b: &mut PacketBuffer| {
                b.write_byte(3);
                b.write_byte(kind as i8);
                b.write_string("Horse").unwrap();
                b.write_byte(2);
                b.write_boolean(true);
                b.write_int(77);
            }
        };
        assert_eq!(
            server(0x2D, wire(11)).unwrap(),
            ServerPacket::OpenWindow {
                window_id: 3,
                inventory_type: 11,
                title: "Horse".into(),
                slot_count: 2,
                use_title: true,
                entity_id: Some(77),
            }
        );
        assert!(matches!(
            server(0x2D, wire(0)),
            Err(PlayError::TrailingBytes { extra: 4, .. })
        ));
    }

    #[test]
    fn update_score_removal_has_no_objective() {
        let p = server(0x3C, |b| {
            b.write_string("Notch").unwrap();
            b.write_byte(1);
        })
        .unwrap();
        assert_eq!(
            p,
            ServerPacket::UpdateScore {
                player: "Notch".into(),
                action: 1,
                objective: String::new(),
                value: 0,
            }
        );
        server_roundtrip(&p);
    }

    /// Decode `bytes` (as the server's `writePacketData` wrote them) as
    /// clientbound packet `id`, and check the packet writes them back.
    fn golden(id: i32, bytes: &[u8]) -> ServerPacket {
        let p = ServerPacket::decode(id, &mut PacketBuffer::from_bytes(bytes.to_vec())).unwrap();
        let (out, buf) = p.encode().unwrap();
        assert_eq!(out, id);
        assert_eq!(buf.as_slice(), bytes, "{p:?}");
        p
    }

    const KILLS: [u8; 6] = [5, b'k', b'i', b'l', b'l', b's'];
    const NOTCH: [u8; 6] = [5, b'N', b'o', b't', b'c', b'h'];
    const RED: [u8; 4] = [3, b'r', b'e', b'd'];

    #[test]
    fn scoreboard_objective_golden_bytes() {
        // Name (16), display name (32) and the action byte, whatever the
        // action: 1.7.10 writes the display name for a removal too.
        let create = [&KILLS[..], &[5, b'K', b'i', b'l', b'l', b's', 0]].concat();
        assert_eq!(
            golden(0x3B, &create),
            ServerPacket::ScoreboardObjective {
                name: "kills".into(),
                display_name: "Kills".into(),
                action: 0,
            }
        );
        let remove = [&KILLS[..], &[0, 1]].concat();
        assert_eq!(
            golden(0x3B, &remove),
            ServerPacket::ScoreboardObjective {
                name: "kills".into(),
                display_name: String::new(),
                action: 1,
            }
        );
        // "§cKills": the section sign is two UTF-8 bytes.
        let rename = [
            &KILLS[..],
            &[8, 0xC2, 0xA7, b'c', b'K', b'i', b'l', b'l', b's', 2],
        ]
        .concat();
        assert_eq!(
            golden(0x3B, &rename),
            ServerPacket::ScoreboardObjective {
                name: "kills".into(),
                display_name: "\u{a7}cKills".into(),
                action: 2,
            }
        );
        // readStringFromBuffer(16): a 17-character name is refused.
        let long = server(0x3B, |b| {
            b.write_string(&"x".repeat(17)).unwrap();
            b.write_string("").unwrap();
            b.write_byte(0);
        });
        assert!(long.is_err());
        let long_display = server(0x3B, |b| {
            b.write_string("kills").unwrap();
            b.write_string(&"x".repeat(33)).unwrap();
            b.write_byte(0);
        });
        assert!(long_display.is_err());
    }

    #[test]
    fn update_score_golden_bytes() {
        let set = [&NOTCH[..], &[0], &KILLS[..], &[0, 0, 0, 3]].concat();
        assert_eq!(
            golden(0x3C, &set),
            ServerPacket::UpdateScore {
                player: "Notch".into(),
                action: 0,
                objective: "kills".into(),
                value: 3,
            }
        );
        let negative = [&NOTCH[..], &[0], &KILLS[..], &[0xFF, 0xFF, 0xFF, 0xFE]].concat();
        assert!(matches!(
            golden(0x3C, &negative),
            ServerPacket::UpdateScore { value: -2, .. }
        ));
        // Any action but 1 carries the objective and the value.
        let other = [&NOTCH[..], &[7], &KILLS[..], &[0, 0, 1, 0]].concat();
        assert_eq!(
            golden(0x3C, &other),
            ServerPacket::UpdateScore {
                player: "Notch".into(),
                action: 7,
                objective: "kills".into(),
                value: 256,
            }
        );
        let remove = [&NOTCH[..], &[1]].concat();
        assert_eq!(
            golden(0x3C, &remove),
            ServerPacket::UpdateScore {
                player: "Notch".into(),
                action: 1,
                objective: String::new(),
                value: 0,
            }
        );
        // A removal with an objective and value after it leaves those ten
        // bytes unread ("10 bytes extra whilst reading packet 60").
        let extra = [&NOTCH[..], &[1], &KILLS[..], &[0, 0, 0, 3]].concat();
        assert!(matches!(
            ServerPacket::decode(0x3C, &mut PacketBuffer::from_bytes(extra)),
            Err(PlayError::TrailingBytes { extra: 10, .. })
        ));
    }

    #[test]
    fn display_scoreboard_golden_bytes() {
        let sidebar = [&[1][..], &KILLS[..]].concat();
        assert_eq!(
            golden(0x3D, &sidebar),
            ServerPacket::DisplayScoreboard {
                position: 1,
                objective: "kills".into(),
            }
        );
        // An empty name clears the slot; the position is a signed byte
        // the handler indexes the slots with.
        assert_eq!(
            golden(0x3D, &[0, 0]),
            ServerPacket::DisplayScoreboard {
                position: 0,
                objective: String::new(),
            }
        );
        assert!(matches!(
            golden(0x3D, &[0xFF, 0]),
            ServerPacket::DisplayScoreboard { position: -1, .. }
        ));
    }

    #[test]
    fn teams_golden_bytes() {
        let team = |mode: i8, display: &str, prefix: &str, flags: i8, players: &[&str]| {
            ServerPacket::Teams {
                name: "red".into(),
                mode,
                display_name: display.into(),
                prefix: prefix.into(),
                suffix: String::new(),
                friendly_flags: flags,
                players: players.iter().map(|p| p.to_string()).collect(),
            }
        };
        // Create: display name (32), prefix and suffix (16 each), the
        // friendly-fire flags, then a short count of names (40 each).
        let create = [
            &RED[..],
            &[0],
            &[3, b'R', b'e', b'd'],
            &[3, 0xC2, 0xA7, b'c'],
            &[0],
            &[3],
            &[0, 2],
            &NOTCH[..],
            &[4, b'j', b'e', b'b', b'_'],
        ]
        .concat();
        assert_eq!(
            golden(0x3E, &create),
            team(0, "Red", "\u{a7}c", 3, &["Notch", "jeb_"])
        );
        // Remove: the name and mode only.
        assert_eq!(
            golden(0x3E, &[&RED[..], &[1]].concat()),
            team(1, "", "", 0, &[])
        );
        // Update: the team's fields, no names.
        let update = [&RED[..], &[2], &[3, b'R', b'e', b'd'], &[0, 0, 1]].concat();
        assert_eq!(golden(0x3E, &update), team(2, "Red", "", 1, &[]));
        // Add and remove players: the names only.
        let add = [&RED[..], &[3, 0, 1], &[4, b'j', b'e', b'b', b'_']].concat();
        assert_eq!(golden(0x3E, &add), team(3, "", "", 0, &["jeb_"]));
        assert_eq!(
            golden(0x3E, &[&RED[..], &[4, 0, 0]].concat()),
            team(4, "", "", 0, &[])
        );
        // Another mode carries nothing more.
        assert_eq!(
            golden(0x3E, &[&RED[..], &[9]].concat()),
            team(9, "", "", 0, &[])
        );
        // A negative count reads no names (the loop never runs), and
        // writes back as 0.
        let negative = [&RED[..], &[3, 0xFF, 0xFF]].concat();
        let p = ServerPacket::decode(0x3E, &mut PacketBuffer::from_bytes(negative)).unwrap();
        assert_eq!(p, team(3, "", "", 0, &[]));
        assert_eq!(
            p.encode().unwrap().1.as_slice(),
            [&RED[..], &[3, 0, 0]].concat().as_slice()
        );
        // ... and leaves any names that follow unread.
        let left = [&RED[..], &[4, 0x80, 0x00], &NOTCH[..]].concat();
        assert!(matches!(
            ServerPacket::decode(0x3E, &mut PacketBuffer::from_bytes(left)),
            Err(PlayError::TrailingBytes { extra: 6, .. })
        ));
    }

    #[test]
    fn player_list_item_golden_bytes() {
        let p = server(0x38, |b| {
            b.write_string("jeb_").unwrap();
            b.write_boolean(true);
            b.write_short(150);
        })
        .unwrap();
        assert_eq!(
            p,
            ServerPacket::PlayerListItem {
                name: "jeb_".into(),
                online: true,
                ping: 150,
            }
        );
        let (id, buf) = p.encode().unwrap();
        assert_eq!(id, 0x38);
        assert_eq!(buf.as_slice(), &[4, b'j', b'e', b'b', b'_', 1, 0, 150]);
    }

    #[test]
    fn player_abilities_flags() {
        let decode = |flags: u8| {
            server(0x39, |b| {
                b.write_byte(flags as i8);
                b.write_float(0.05);
                b.write_float(0.1);
            })
            .unwrap()
        };
        assert_eq!(
            decode(0b1010),
            ServerPacket::PlayerAbilities {
                invulnerable: false,
                flying: true,
                allow_flying: false,
                creative: true,
                fly_speed: 0.05,
                walk_speed: 0.1,
            }
        );
        assert!(matches!(
            decode(0x0F),
            ServerPacket::PlayerAbilities {
                invulnerable: true,
                flying: true,
                allow_flying: true,
                creative: true,
                ..
            }
        ));
        // Only the low four bits mean anything.
        assert!(matches!(
            decode(0xF0),
            ServerPacket::PlayerAbilities {
                invulnerable: false,
                flying: false,
                allow_flying: false,
                creative: false,
                ..
            }
        ));
        let (_, buf) = decode(0b0101).encode().unwrap();
        assert_eq!(buf.as_slice()[0], 0b0101);
        // C13 writes the same byte.
        let c13 = ClientPacket::PlayerAbilities {
            invulnerable: true,
            flying: false,
            allow_flying: true,
            creative: false,
            fly_speed: 0.05,
            walk_speed: 0.1,
        };
        assert_eq!(encoded(&c13)[0], 0b0101);
    }

    #[test]
    fn disconnect_keeps_the_raw_json() {
        let json = r#"{"text":"Kicked","color":"red"}"#;
        let p = server(0x40, |b| b.write_string(json).unwrap()).unwrap();
        assert_eq!(p, ServerPacket::Disconnect { json: json.into() });
        let (id, buf) = p.encode().unwrap();
        assert_eq!(id, 0x40);
        let mut expected = PacketBuffer::new();
        expected.write_string(json).unwrap();
        assert_eq!(buf.as_slice(), expected.as_slice());
    }

    #[test]
    fn payload_lengths_are_checked_on_encode() {
        let big = |len: usize| ServerPacket::CustomPayload {
            channel: "MC|Brand".into(),
            data: vec![0; len],
        };
        assert!(big(65535).encode().is_ok());
        assert!(is_bad_data(big(65536).encode()));
        let map = ServerPacket::Maps {
            map_id: 1,
            data: vec![0; 65536],
        };
        assert!(is_bad_data(map.encode()));
        let ids = ServerPacket::DestroyEntities {
            ids: (0..128).collect(),
        };
        assert!(is_bad_data(ids.encode()));
        let c17 = |len: usize| ClientPacket::CustomPayload {
            channel: "MC|BEdit".into(),
            data: vec![0; len],
        };
        assert!(c17(32766).encode().is_ok());
        assert!(is_bad_data(c17(32767).encode()));
    }

    // --- Serverbound ---

    #[test]
    fn position_packets_put_stance_between_y_and_z() {
        let c04 = ClientPacket::PlayerPosition {
            x: 1.0,
            y: 64.0,
            stance: 65.62,
            z: -4.0,
            on_ground: true,
        };
        let mut expected = PacketBuffer::new();
        for v in [1.0, 64.0, 65.62, -4.0] {
            expected.write_double(v);
        }
        expected.write_boolean(true);
        assert_eq!(c04.id(), 0x04);
        assert_eq!(encoded(&c04), expected.as_slice());
        client_roundtrip(&c04);

        let c06 = ClientPacket::PlayerPosLook {
            x: 1.0,
            y: 64.0,
            stance: 65.62,
            z: -4.0,
            yaw: 90.0,
            pitch: -12.5,
            on_ground: false,
        };
        let mut expected = PacketBuffer::new();
        for v in [1.0, 64.0, 65.62, -4.0] {
            expected.write_double(v);
        }
        expected.write_float(90.0);
        expected.write_float(-12.5);
        expected.write_boolean(false);
        assert_eq!(c06.id(), 0x06);
        assert_eq!(encoded(&c06), expected.as_slice());
        client_roundtrip(&c06);
    }

    #[test]
    fn block_placement_hit_offsets_are_sixteenths() {
        let item = Slot {
            id: 4,
            count: 12,
            damage: 0,
            tag: None,
        };
        let p = ClientPacket::PlayerBlockPlacement {
            x: 10,
            y: 64,
            z: -3,
            direction: 1,
            item: Some(item.clone()),
            hit_x: 0.5,
            hit_y: 1.0,
            hit_z: 0.96875,
        };
        let mut expected = PacketBuffer::new();
        expected.write_int(10);
        expected.write_byte(64);
        expected.write_int(-3);
        expected.write_byte(1);
        write_slot(&mut expected, Some(&item)).unwrap();
        // (int)(0.96875 * 16) = (int)15.5 = 15.
        for v in [8, 16, 15] {
            expected.write_byte(v);
        }
        assert_eq!(encoded(&p), expected.as_slice());
        let (_, mut buf) = p.encode().unwrap();
        let ClientPacket::PlayerBlockPlacement {
            hit_x,
            hit_y,
            hit_z,
            ..
        } = ClientPacket::decode(0x08, &mut buf).unwrap()
        else {
            panic!()
        };
        assert_eq!((hit_x, hit_y, hit_z), (0.5, 1.0, 0.9375));

        // "Use item" (`sendUseItem`): y = -1 and direction 255 both go out as
        // 0xFF; a negative hit keeps its low byte and the server reads it
        // unsigned, and NaN becomes 0 as with Java's `(int)` cast.
        let use_item = ClientPacket::PlayerBlockPlacement {
            x: -1,
            y: -1,
            z: -1,
            direction: 255,
            item: None,
            hit_x: -0.25,
            hit_y: 0.0,
            hit_z: f32::NAN,
        };
        let bytes = encoded(&use_item);
        assert_eq!(bytes[4], 0xFF);
        assert_eq!(bytes[9], 0xFF);
        assert_eq!(&bytes[bytes.len() - 3..], &[0xFC, 0, 0]);
        let ClientPacket::PlayerBlockPlacement { y, hit_x, .. } =
            ClientPacket::decode(0x08, &mut PacketBuffer::from_bytes(bytes)).unwrap()
        else {
            panic!()
        };
        assert_eq!((y, hit_x), (255, 15.75));
    }

    #[test]
    fn chat_is_cut_to_100_utf16_units() {
        let sent = |message: String| {
            let (_, mut buf) = ClientPacket::Chat { message }.encode().unwrap();
            buf.read_string(32767).unwrap()
        };
        assert_eq!(sent("a".repeat(150)), "a".repeat(100));
        // An astral character straddling unit 100 leaves a lone surrogate,
        // which Java's UTF-8 encoder writes as '?'.
        assert_eq!(
            sent(format!("{}\u{1F600}", "a".repeat(99))),
            format!("{}?", "a".repeat(99))
        );
        let fits = format!("{}\u{1F600}", "a".repeat(98));
        assert_eq!(sent(fits.clone()), fits);
    }

    #[test]
    fn chat_decode_strips_jndi_lookups() {
        // CheatBreaker's C01PacketChatMessage.readPacketData patch.
        let p = client(0x01, |b| b.write_string("hi ${jndi:ldap://x/a}").unwrap()).unwrap();
        assert_eq!(
            p,
            ClientPacket::Chat {
                message: "hi ://x/a}".into()
            }
        );
    }

    #[test]
    fn serverbound_table_lookups() {
        // C02: readByte() % 2 picks the action; a negative byte has no entry.
        let use_entity = |action: i8| {
            client(0x02, |b| {
                b.write_int(5);
                b.write_byte(action);
            })
        };
        assert_eq!(
            use_entity(3).unwrap(),
            ClientPacket::UseEntity {
                target_id: 5,
                attack: true
            }
        );
        assert!(is_bad_data(use_entity(-1)));
        // C16: readByte() % 3.
        assert_eq!(
            client(0x16, |b| b.write_byte(4)).unwrap(),
            ClientPacket::ClientStatus { action: 1 }
        );
        assert!(is_bad_data(client(0x16, |b| b.write_byte(-2))));
        // C17: data is read only for 0 < len < 32767.
        assert_eq!(
            client(0x17, |b| {
                b.write_string("MC|Brand").unwrap();
                b.write_short(0);
            })
            .unwrap(),
            ClientPacket::CustomPayload {
                channel: "MC|Brand".into(),
                data: Vec::new()
            }
        );
        assert!(is_bad_data(client(0x17, |b| {
            b.write_string("MC|Brand").unwrap();
            b.write_short(-1);
        })));
    }

    // --- Framing and bounds ---

    #[test]
    fn unknown_ids_trailing_bytes_and_truncation() {
        assert!(matches!(
            server(0x41, |_| {}),
            Err(PlayError::UnknownPacket { id: 0x41 })
        ));
        assert!(matches!(
            server(-1, |_| {}),
            Err(PlayError::UnknownPacket { id: -1 })
        ));
        assert!(matches!(
            client(0x18, |_| {}),
            Err(PlayError::UnknownPacket { id: 0x18 })
        ));
        assert!(matches!(
            server(0x00, |b| {
                b.write_int(1);
                b.write_byte(0);
            }),
            Err(PlayError::TrailingBytes { id: 0, extra: 1 })
        ));
        assert!(matches!(
            server(0x00, |b| b.write_short(1)),
            Err(PlayError::Read(_))
        ));
        assert!(matches!(
            server(0x02, |b| b.write_var_int(10)),
            Err(PlayError::Encode(_))
        ));
        let err = server(0x41, |_| {}).unwrap_err();
        assert_eq!(err.to_string(), "Bad packet id 65");
    }

    #[test]
    fn negative_counts_are_errors() {
        let cases: Vec<(i32, Build)> = vec![
            (0x13, Box::new(|b: &mut PacketBuffer| b.write_byte(-1))),
            (
                0x30,
                Box::new(|b: &mut PacketBuffer| {
                    b.write_byte(0);
                    b.write_short(-1);
                }),
            ),
            (0x3A, Box::new(|b: &mut PacketBuffer| b.write_var_int(-1))),
            (0x37, Box::new(|b: &mut PacketBuffer| b.write_var_int(-5))),
            (
                0x20,
                Box::new(|b: &mut PacketBuffer| {
                    b.write_int(1);
                    b.write_int(-1);
                }),
            ),
            (
                0x27,
                Box::new(|b: &mut PacketBuffer| {
                    for _ in 0..4 {
                        b.write_float(0.0);
                    }
                    b.write_int(-1);
                }),
            ),
            // Not S3E: its count only bounds a loop, so a negative one
            // reads no names (teams_golden_bytes).
            (
                0x0C,
                Box::new(|b: &mut PacketBuffer| {
                    b.write_var_int(1);
                    b.write_string("u").unwrap();
                    b.write_string("n").unwrap();
                    b.write_var_int(-1);
                }),
            ),
        ];
        for (id, build) in cases {
            assert!(is_bad_data(server(id, build)), "packet {id:#04x}");
        }
    }

    #[test]
    fn absurd_counts_error_without_allocating() {
        let cases: Vec<(i32, Build)> = vec![
            (
                0x3A,
                Box::new(|b: &mut PacketBuffer| b.write_var_int(i32::MAX)),
            ),
            (
                0x37,
                Box::new(|b: &mut PacketBuffer| b.write_var_int(i32::MAX)),
            ),
            (
                0x20,
                Box::new(|b: &mut PacketBuffer| {
                    b.write_int(1);
                    b.write_int(i32::MAX);
                }),
            ),
            (
                0x27,
                Box::new(|b: &mut PacketBuffer| {
                    for _ in 0..4 {
                        b.write_float(0.0);
                    }
                    b.write_int(i32::MAX);
                }),
            ),
            (
                0x0C,
                Box::new(|b: &mut PacketBuffer| {
                    b.write_var_int(1);
                    b.write_string("u").unwrap();
                    b.write_string("n").unwrap();
                    b.write_var_int(i32::MAX);
                }),
            ),
            (
                0x30,
                Box::new(|b: &mut PacketBuffer| {
                    b.write_byte(0);
                    b.write_short(i16::MAX);
                }),
            ),
            (
                0x22,
                Box::new(|b: &mut PacketBuffer| {
                    b.write_int(0);
                    b.write_int(0);
                    b.write_short(-1);
                    b.write_int(i32::MAX);
                }),
            ),
        ];
        for (id, build) in cases {
            assert!(is_bad_data(server(id, build)), "packet {id:#04x}");
        }
    }

    #[test]
    fn ids_agree_with_the_packet_table() {
        let s = |p: ServerPacket| p.id();
        assert_eq!(
            s(ServerPacket::EntityStatus {
                entity_id: 0,
                status: 0
            }),
            packet::S_ENTITY_STATUS.id
        );
        assert_eq!(
            s(ServerPacket::EntityHeadLook {
                entity_id: 0,
                yaw: 0
            }),
            packet::S_ENTITY_HEAD_LOOK.id
        );
        assert_eq!(
            s(ServerPacket::MapChunkBulk {
                sky_light: true,
                chunks: Vec::new()
            }),
            packet::S_MAP_CHUNK_BULK.id
        );
        assert_eq!(
            s(ServerPacket::Disconnect {
                json: String::new()
            }),
            packet::S_DISCONNECT.id
        );
        assert_eq!(
            ClientPacket::Player { on_ground: true }.id(),
            packet::C_PLAYER.id
        );
        assert_eq!(
            ClientPacket::CustomPayload {
                channel: String::new(),
                data: Vec::new()
            }
            .id(),
            packet::C_CUSTOM_PAYLOAD.id
        );
    }

    // --- Every variant both ways ---

    fn every_server_packet() -> Vec<ServerPacket> {
        use ServerPacket as S;
        let slot = Some(Slot {
            id: 1,
            count: 64,
            damage: 0,
            tag: None,
        });
        let meta = vec![
            WatchedObject {
                index: 0,
                value: MetaValue::Byte(0),
            },
            WatchedObject {
                index: 6,
                value: MetaValue::Float(20.0),
            },
        ];
        vec![
            S::KeepAlive { id: 123_456 },
            S::JoinGame {
                entity_id: 1,
                hardcore: false,
                game_type: 2,
                dimension: 0,
                difficulty: 2,
                max_players: 20,
                level_type: "default".into(),
            },
            S::Chat {
                json: r#"{"text":"hi"}"#.into(),
            },
            S::TimeUpdate {
                total_time: 1_000_000,
                day_time: -6000,
            },
            S::EntityEquipment {
                entity_id: 5,
                slot: 4,
                item: slot.clone(),
            },
            S::SpawnPosition { x: 1, y: 64, z: -1 },
            S::UpdateHealth {
                health: 19.5,
                food: 17,
                saturation: 2.5,
            },
            S::Respawn {
                dimension: 1,
                difficulty: 3,
                game_type: 0,
                level_type: "flat".into(),
            },
            S::PlayerPosLook {
                x: 0.5,
                y: 65.62,
                z: -0.5,
                yaw: 90.0,
                pitch: -10.0,
                on_ground: false,
            },
            S::HeldItemChange { slot: 8 },
            S::UseBed {
                entity_id: 9,
                x: 1,
                y: -100,
                z: 2,
            },
            S::Animation {
                entity_id: 9,
                kind: 1,
            },
            S::SpawnPlayer {
                entity_id: 10,
                uuid: "069a79f4-44e9-4726-a5be-fca90e38aaf5".into(),
                name: "Notch".into(),
                properties: Vec::new(),
                x: 1,
                y: 2,
                z: 3,
                yaw: 4,
                pitch: 5,
                current_item: 0,
                metadata: meta.clone(),
            },
            S::CollectItem {
                collected_id: 1,
                collector_id: 2,
            },
            S::SpawnObject {
                entity_id: 3,
                kind: 70,
                x: 1,
                y: 2,
                z: 3,
                pitch: 0,
                yaw: 64,
                data: 12,
                speed: Some((1, 2, 3)),
            },
            S::SpawnMob {
                entity_id: 4,
                kind: 200,
                x: 1,
                y: 2,
                z: 3,
                yaw: 1,
                pitch: 2,
                head_pitch: 3,
                vx: -1,
                vy: 0,
                vz: 1,
                metadata: meta.clone(),
            },
            S::SpawnPainting {
                entity_id: 5,
                title: "SkullAndRoses".into(),
                x: 1,
                y: 2,
                z: 3,
                direction: 2,
            },
            S::SpawnExperienceOrb {
                entity_id: 6,
                x: 1,
                y: 2,
                z: 3,
                count: 11,
            },
            S::EntityVelocity {
                entity_id: 7,
                vx: -8000,
                vy: 0,
                vz: 31200,
            },
            S::DestroyEntities { ids: vec![1, 2, 3] },
            S::Entity { entity_id: 8 },
            S::EntityRelMove {
                entity_id: 8,
                dx: -1,
                dy: 2,
                dz: -3,
            },
            S::EntityLook {
                entity_id: 8,
                yaw: 4,
                pitch: -5,
            },
            S::EntityLookMove {
                entity_id: 8,
                dx: 1,
                dy: 2,
                dz: 3,
                yaw: 4,
                pitch: 5,
            },
            S::EntityTeleport {
                entity_id: 8,
                x: -32,
                y: 2048,
                z: 99,
                yaw: -128,
                pitch: 127,
            },
            S::EntityHeadLook {
                entity_id: 8,
                yaw: 100,
            },
            S::EntityStatus {
                entity_id: 8,
                status: 2,
            },
            S::EntityAttach {
                entity_id: 8,
                vehicle_id: -1,
                leash: 1,
            },
            S::EntityMetadata {
                entity_id: 8,
                metadata: meta.clone(),
            },
            S::EntityEffect {
                entity_id: 8,
                effect_id: 1,
                amplifier: 2,
                duration: 600,
            },
            S::RemoveEntityEffect {
                entity_id: 8,
                effect_id: 1,
            },
            S::SetExperience {
                bar: 0.5,
                level: 30,
                total: 1395,
            },
            S::EntityProperties {
                entity_id: 8,
                properties: vec![EntityProperty {
                    key: "generic.maxHealth".into(),
                    base: 20.0,
                    modifiers: Vec::new(),
                }],
            },
            S::ChunkData(ChunkData {
                x: 1,
                z: 2,
                full: false,
                primary: 0b10,
                add: 0,
                data: pattern(12288, 1),
            }),
            S::ChunkData(ChunkData {
                x: -1,
                z: -2,
                full: true,
                primary: 0b11,
                add: 0b1,
                data: pattern(2 * 12288 + 256, 2),
            }),
            S::MultiBlockChange {
                chunk_x: 1,
                chunk_z: -1,
                records: vec![BlockRecord {
                    x: 15,
                    y: 255,
                    z: 0,
                    block: 4095,
                    meta: 15,
                }],
            },
            S::BlockChange {
                x: 1,
                y: 255,
                z: 3,
                block: 1,
                meta: 0,
            },
            S::BlockAction {
                x: 1,
                y: 64,
                z: 3,
                event_id: 1,
                event_param: 2,
                block: 54,
            },
            S::BlockBreakAnim {
                breaker_id: 1,
                x: 2,
                y: 3,
                z: 4,
                stage: 9,
            },
            S::MapChunkBulk {
                sky_light: true,
                chunks: vec![ChunkData {
                    x: 0,
                    z: 0,
                    full: true,
                    primary: 1,
                    add: 1,
                    data: pattern(8192 + 256 + 2048 + 2048, 3),
                }],
            },
            S::Explosion {
                x: 1.5,
                y: 64.0,
                z: -3.25,
                radius: 4.0,
                records: vec![(0, 0, 0), (-1, 2, -3)],
                push: (0.125, 0.25, 0.5),
            },
            S::Effect {
                kind: 1001,
                x: 1,
                y: 255,
                z: 3,
                data: 0,
                global: true,
            },
            S::SoundEffect {
                name: "random.click".into(),
                x: 8,
                y: 16,
                z: -24,
                volume: 1.0,
                pitch: 63,
            },
            S::Particles {
                name: "heart".into(),
                x: 1.0,
                y: 2.0,
                z: 3.0,
                ox: 0.125,
                oy: 0.25,
                oz: 0.5,
                speed: 0.0,
                count: 5,
            },
            S::ChangeGameState {
                reason: 3,
                value: 1.0,
            },
            S::SpawnGlobalEntity {
                entity_id: 1,
                kind: 1,
                x: 32,
                y: 64,
                z: 96,
            },
            S::OpenWindow {
                window_id: 1,
                inventory_type: 0,
                title: "Chest".into(),
                slot_count: 27,
                use_title: false,
                entity_id: None,
            },
            S::CloseWindow { window_id: 1 },
            S::SetSlot {
                window_id: -1,
                slot: -1,
                item: slot.clone(),
            },
            S::WindowItems {
                window_id: 0,
                items: vec![None, slot.clone(), None],
            },
            S::WindowProperty {
                window_id: 1,
                property: 0,
                value: 200,
            },
            S::ConfirmTransaction {
                window_id: 1,
                action: 12,
                accepted: false,
            },
            S::UpdateSign {
                x: 1,
                y: 64,
                z: 2,
                lines: [
                    "a".into(),
                    String::new(),
                    "c".into(),
                    "fifteen chars!!".into(),
                ],
            },
            S::Maps {
                map_id: 3,
                data: vec![2, 0, 1, 2, 3],
            },
            S::UpdateTileEntity {
                x: 1,
                y: 64,
                z: 2,
                action: 1,
                nbt: Some(sample_tag()),
            },
            S::SignEditorOpen { x: 1, y: 2, z: 3 },
            S::Statistics {
                entries: vec![
                    ("stat.jump".into(), 12),
                    ("achievement.openInventory".into(), 1),
                ],
            },
            S::PlayerListItem {
                name: "jeb_".into(),
                online: false,
                ping: -1,
            },
            S::PlayerAbilities {
                invulnerable: true,
                flying: false,
                allow_flying: true,
                creative: false,
                fly_speed: 0.05,
                walk_speed: 0.1,
            },
            S::TabComplete {
                matches: vec!["/help".into(), "/home".into()],
            },
            S::ScoreboardObjective {
                name: "kills".into(),
                display_name: "Kills".into(),
                action: 0,
            },
            S::UpdateScore {
                player: "Notch".into(),
                action: 0,
                objective: "kills".into(),
                value: 3,
            },
            S::DisplayScoreboard {
                position: 1,
                objective: "kills".into(),
            },
            S::Teams {
                name: "red".into(),
                mode: 0,
                display_name: "Red".into(),
                prefix: "\u{a7}c".into(),
                suffix: String::new(),
                friendly_flags: 1,
                players: vec!["Notch".into()],
            },
            S::Teams {
                name: "red".into(),
                mode: 1,
                display_name: String::new(),
                prefix: String::new(),
                suffix: String::new(),
                friendly_flags: 0,
                players: Vec::new(),
            },
            S::Teams {
                name: "red".into(),
                mode: 3,
                display_name: String::new(),
                prefix: String::new(),
                suffix: String::new(),
                friendly_flags: 0,
                players: vec!["jeb_".into(), "Dinnerbone".into()],
            },
            S::CustomPayload {
                channel: "MC|Brand".into(),
                data: b"vanilla".to_vec(),
            },
            S::Disconnect {
                json: r#"{"text":"bye"}"#.into(),
            },
        ]
    }

    #[test]
    fn every_server_packet_roundtrips() {
        let packets = every_server_packet();
        let ids: BTreeSet<i32> = packets.iter().map(ServerPacket::id).collect();
        assert_eq!(ids, (0x00..=0x40).collect::<BTreeSet<i32>>());
        for p in &packets {
            server_roundtrip(p);
        }
    }

    fn every_client_packet() -> Vec<ClientPacket> {
        use ClientPacket as C;
        let slot = Some(Slot {
            id: 276,
            count: 1,
            damage: 3,
            tag: Some(sample_tag()),
        });
        vec![
            C::KeepAlive { id: -7 },
            C::Chat {
                message: "/home".into(),
            },
            C::UseEntity {
                target_id: 3,
                attack: false,
            },
            C::Player { on_ground: true },
            C::PlayerPosition {
                x: 0.5,
                y: 64.0,
                stance: 65.62,
                z: 0.5,
                on_ground: true,
            },
            C::PlayerLook {
                yaw: 180.0,
                pitch: 90.0,
                on_ground: false,
            },
            C::PlayerPosLook {
                x: 0.5,
                y: -999.0,
                stance: -999.0,
                z: 0.25,
                yaw: 1.0,
                pitch: 2.0,
                on_ground: false,
            },
            C::PlayerDigging {
                status: 2,
                x: 10,
                y: 255,
                z: -10,
                face: 5,
            },
            C::PlayerBlockPlacement {
                x: 1,
                y: 64,
                z: 1,
                direction: 1,
                item: slot.clone(),
                hit_x: 0.0,
                hit_y: 0.5,
                hit_z: 0.9375,
            },
            C::HeldItemChange { slot: 8 },
            C::Animation {
                entity_id: 1,
                kind: 1,
            },
            C::EntityAction {
                entity_id: 1,
                action: 6,
                jump_boost: 100,
            },
            C::Input {
                strafe: -0.98,
                forward: 0.98,
                jump: true,
                sneak: false,
            },
            C::CloseWindow { window_id: 3 },
            C::ClickWindow {
                window_id: 1,
                slot: 36,
                button: 1,
                action: 7,
                mode: 4,
                item: slot.clone(),
            },
            C::ConfirmTransaction {
                window_id: 1,
                action: -3,
                accepted: true,
            },
            C::CreativeInventoryAction {
                slot: 36,
                item: None,
            },
            C::EnchantItem {
                window_id: 2,
                enchantment: 2,
            },
            C::UpdateSign {
                x: -5,
                y: 70,
                z: 5,
                lines: ["one".into(), "two".into(), String::new(), "four".into()],
            },
            C::PlayerAbilities {
                invulnerable: false,
                flying: true,
                allow_flying: true,
                creative: true,
                fly_speed: 0.05,
                walk_speed: 0.1,
            },
            C::TabComplete {
                text: "/gamemode c".into(),
            },
            C::ClientSettings {
                locale: "en_US".into(),
                view_distance: 2,
                chat_visibility: 0,
                chat_colors: true,
                difficulty: 2,
                show_cape: true,
            },
            C::ClientStatus { action: 0 },
            C::CustomPayload {
                channel: "MC|Brand".into(),
                data: b"cheatbreaker".to_vec(),
            },
        ]
    }

    #[test]
    fn every_client_packet_roundtrips() {
        let packets = every_client_packet();
        let ids: BTreeSet<i32> = packets.iter().map(ClientPacket::id).collect();
        assert_eq!(ids, (0x00..=0x17).collect::<BTreeSet<i32>>());
        for p in &packets {
            client_roundtrip(p);
        }
    }
}
