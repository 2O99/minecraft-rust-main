//! Protocol 47 (Minecraft 1.8.x) spoken by the 1.7.10 client.
//!
//! The game only knows the 1.7.10 packets ([`ServerPacket`] and
//! [`ClientPacket`]). On a server that only takes 1.8 clients the
//! connection runs through a [`Translator`] instead: each 1.8 packet the
//! server sends is read in its own layout and turned into the 1.7.10
//! packet(s) that mean the same thing, and each packet the game sends is
//! written the way a 1.8 client writes it.
//!
//! What 1.8 changed on the wire:
//!
//! - frames may be zlib-compressed once the server sends Set Compression
//!   (in LOGIN or PLAY), behind a second length;
//! - block positions are one packed long, entity ids VarInts;
//! - chunks hold one 16-bit block state per block, uncompressed;
//! - item NBT is plain NBT (a lone 0 byte for none) instead of gzip behind a
//!   short length;
//! - the tab list is keyed by UUID and carries the skins that Spawn Player
//!   no longer does;
//! - signs, window titles and chat carry chat JSON;
//! - blocks, items, mobs and particles that 1.7.10 does not have, which are
//!   swapped for the nearest thing it does.
//!
//! Titles, the world border, the tab header and footer, resource-pack
//! prompts and the camera have no 1.7.10 counterpart and are dropped.

use crate::buf::PacketBuffer;
use crate::chat::Component;
use crate::crypt::{CryptError, RsaPublicKey};
use crate::login::LoginReply;
use crate::play::{
    AttributeModifier, BlockRecord, ChunkData, ClientPacket, EntityProperty, MetaValue, PlayError,
    ServerPacket, Slot, WatchedObject,
};
use crate::status::{StatusError, read_packet, write_packet};
use mc_nbt::{NbtCompound, NbtSizeTracker};
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

/// The 1.8.x protocol version.
pub const PROTOCOL_VERSION: i32 = 47;

/// The largest packet a 1.8 frame may inflate to (`NettyCompressionDecoder`).
const MAX_INFLATED: usize = 2 * 1024 * 1024;

fn bad(msg: impl Into<String>) -> PlayError {
    PlayError::BadData(msg.into())
}

fn proto(e: impl std::fmt::Display) -> StatusError {
    StatusError::Protocol(e.to_string())
}

// ---------------------------------------------------------------------------
// Framing
// ---------------------------------------------------------------------------

fn read_var_int_from<R: Read>(r: &mut R) -> Result<i32, StatusError> {
    let mut value: u32 = 0;
    for i in 0..5 {
        let mut b = [0u8; 1];
        r.read_exact(&mut b)?;
        value |= ((b[0] & 0x7F) as u32) << (7 * i);
        if b[0] & 0x80 == 0 {
            return Ok(value as i32);
        }
    }
    Err(proto("VarInt too big"))
}

/// Read one frame. `threshold` below zero: compression is off and the
/// frame is `length | id | payload` as in 1.7.10. Otherwise it is
/// `length | data length | body`, the body deflated unless the data length
/// is 0.
pub fn read_frame<R: Read>(r: &mut R, threshold: i32) -> Result<(i32, PacketBuffer), StatusError> {
    if threshold < 0 {
        return read_packet(r);
    }
    let len = read_var_int_from(r)?;
    if !(0..=MAX_INFLATED as i32).contains(&len) {
        return Err(proto(format!("frame of {len} bytes")));
    }
    let mut data = vec![0u8; len as usize];
    r.read_exact(&mut data)?;
    let mut frame = PacketBuffer::from_bytes(data);
    let data_len = frame.read_var_int().map_err(proto)?;
    let body = if data_len == 0 {
        frame.as_slice()[frame.read_pos()..].to_vec()
    } else {
        if !(0..=MAX_INFLATED as i32).contains(&data_len) {
            return Err(proto(format!(
                "Badly compressed packet - size of {data_len}"
            )));
        }
        let mut out = Vec::with_capacity(data_len as usize);
        flate2::read::ZlibDecoder::new(&frame.as_slice()[frame.read_pos()..])
            .take(data_len as u64)
            .read_to_end(&mut out)?;
        if out.len() != data_len as usize {
            return Err(proto(format!(
                "Badly compressed packet - {} bytes, expected {data_len}",
                out.len()
            )));
        }
        out
    };
    let mut buf = PacketBuffer::from_bytes(body);
    let id = buf.read_var_int().map_err(proto)?;
    Ok((id, buf))
}

/// Write one frame, compressed as [`read_frame`] reads it.
pub fn write_frame<W: Write>(
    w: &mut W,
    id: i32,
    payload: &PacketBuffer,
    threshold: i32,
) -> io::Result<()> {
    if threshold < 0 {
        return write_packet(w, id, payload);
    }
    let mut body = PacketBuffer::new();
    body.write_var_int(id);
    body.write_bytes(payload.as_slice());
    let mut inner = PacketBuffer::new();
    if body.len() >= threshold as usize {
        inner.write_var_int(body.len() as i32);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(body.as_slice())?;
        inner.write_bytes(&z.finish()?);
    } else {
        inner.write_var_int(0);
        inner.write_bytes(body.as_slice());
    }
    let mut frame = PacketBuffer::new();
    frame.write_var_int(inner.len() as i32);
    frame.write_bytes(inner.as_slice());
    w.write_all(frame.as_slice())?;
    w.flush()
}

// ---------------------------------------------------------------------------
// Login
// ---------------------------------------------------------------------------

/// `C00Handshake(47, host, port, LOGIN)` and `C00PacketLoginStart`, then the
/// server's first answer.
pub fn login_start<S: Read + Write>(
    s: &mut S,
    t: &Translator,
    host: &str,
    port: u16,
    username: &str,
) -> Result<LoginReply, StatusError> {
    let mut hs = PacketBuffer::new();
    hs.write_var_int(PROTOCOL_VERSION);
    hs.write_string(host).map_err(proto)?;
    hs.write_short(port as i16);
    hs.write_var_int(2);
    write_packet(s, 0x00, &hs)?;
    let mut start = PacketBuffer::new();
    start.write_string(username).map_err(proto)?;
    write_packet(s, 0x00, &start)?;
    read_login_reply(s, t)
}

fn read_var_array(b: &mut PacketBuffer) -> Result<Vec<u8>, StatusError> {
    let n = b.read_var_int().map_err(proto)?;
    if n < 0 || n as usize > b.remaining() {
        return Err(proto("bad array length"));
    }
    b.read_bytes(n as usize).map_err(proto)
}

/// The next LOGIN packet. Set Compression (0x03) switches the framing and
/// is followed by the real answer.
pub fn read_login_reply<R: Read>(r: &mut R, t: &Translator) -> Result<LoginReply, StatusError> {
    loop {
        let (id, mut b) = read_frame(r, t.threshold())?;
        return match id {
            0x00 => {
                let json = b.read_string(32767).map_err(proto)?;
                Ok(LoginReply::Disconnect(
                    Component::from_json_str(&json).unwrap_or_else(|_| Component::text(json)),
                ))
            }
            0x01 => Ok(LoginReply::EncryptionRequest {
                server_id: b.read_string(20).map_err(proto)?,
                public_key: read_var_array(&mut b)?,
                verify_token: read_var_array(&mut b)?,
            }),
            0x02 => Ok(LoginReply::Success {
                uuid: b.read_string(36).map_err(proto)?,
                name: b.read_string(16).map_err(proto)?,
            }),
            0x03 => {
                let threshold = b.read_var_int().map_err(proto)?;
                t.set_threshold(threshold);
                continue;
            }
            other => Err(proto(format!("unexpected login packet {other:#x}"))),
        };
    }
}

/// `C01PacketEncryptionResponse` with VarInt lengths.
pub fn send_encryption_response<W: Write>(
    w: &mut W,
    t: &Translator,
    public_key: &RsaPublicKey,
    secret: &[u8; 16],
    verify_token: &[u8],
) -> Result<(), StatusError> {
    let crypt = |e: CryptError| proto(e);
    let mut p = PacketBuffer::new();
    for blob in [
        public_key.encrypt(secret).map_err(crypt)?,
        public_key.encrypt(verify_token).map_err(crypt)?,
    ] {
        p.write_var_int(blob.len() as i32);
        p.write_bytes(&blob);
    }
    write_frame(w, 0x01, &p, t.threshold())?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Wire helpers
// ---------------------------------------------------------------------------

/// A packed block position: x 26 bits, y 12, z 26.
pub fn unpack_position(v: i64) -> (i32, i32, i32) {
    let x = (v >> 38) as i32;
    let y = ((v << 26) >> 52) as i32;
    let z = ((v << 38) >> 38) as i32;
    (x, y, z)
}

pub fn pack_position(x: i32, y: i32, z: i32) -> i64 {
    ((i64::from(x) & 0x3FF_FFFF) << 38)
        | ((i64::from(y) & 0xFFF) << 26)
        | (i64::from(z) & 0x3FF_FFFF)
}

fn read_position(b: &mut PacketBuffer) -> Result<(i32, i32, i32), PlayError> {
    Ok(unpack_position(b.read_long()?))
}

fn write_position(b: &mut PacketBuffer, x: i32, y: i32, z: i32) {
    b.write_long(pack_position(x, y, z));
}

fn read_ubyte(b: &mut PacketBuffer) -> Result<u8, PlayError> {
    Ok(b.read_byte()? as u8)
}

fn write_ubyte(b: &mut PacketBuffer, v: u8) {
    b.write_byte(v as i8);
}

/// Plain NBT: a lone TAG_End for none.
fn read_nbt(b: &mut PacketBuffer) -> Result<Option<NbtCompound>, PlayError> {
    let pos = b.read_pos();
    if b.read_byte()? == 0 {
        return Ok(None);
    }
    let mut cur = io::Cursor::new(&b.as_slice()[pos..]);
    let tag = mc_nbt::read_root(&mut cur, &mut NbtSizeTracker::network())
        .map_err(|e| bad(format!("bad NBT: {e}")))?;
    b.set_read_pos(pos + cur.position() as usize);
    Ok(Some(tag))
}

fn write_nbt(b: &mut PacketBuffer, tag: Option<&NbtCompound>) -> Result<(), PlayError> {
    match tag {
        None => b.write_byte(0),
        Some(t) => {
            let mut out = Vec::new();
            mc_nbt::write_root(t, &mut out).map_err(|e| bad(format!("bad NBT: {e}")))?;
            b.write_bytes(&out);
        }
    }
    Ok(())
}

fn read_slot(b: &mut PacketBuffer) -> Result<Option<Slot>, PlayError> {
    let id = b.read_short()?;
    if id < 0 {
        return Ok(None);
    }
    let count = b.read_byte()?;
    let damage = b.read_short()?;
    let tag = read_nbt(b)?;
    let (id, damage) = map_item(id, damage);
    Ok(Some(Slot {
        id,
        count,
        damage,
        tag,
    }))
}

fn write_slot(b: &mut PacketBuffer, slot: Option<&Slot>) -> Result<(), PlayError> {
    match slot {
        None => b.write_short(-1),
        Some(s) => {
            b.write_short(s.id);
            b.write_byte(s.count);
            b.write_short(s.damage);
            write_nbt(b, s.tag.as_ref())?;
        }
    }
    Ok(())
}

/// Chat JSON as the `§`-formatted text 1.7.10 shows in signs and titles.
fn json_text(json: &str) -> String {
    match Component::from_json_str(json) {
        Ok(c) => {
            let s = c.formatted_text(&|_| None);
            // `formatted_text` closes every part with §r; one at the end is
            // noise on a sign.
            s.trim_end_matches("\u{a7}r").to_string()
        }
        Err(_) => json.to_string(),
    }
}

fn text_json(s: &str) -> String {
    serde_json::json!({ "text": s }).to_string()
}

// ---------------------------------------------------------------------------
// Blocks, items, mobs, particles
// ---------------------------------------------------------------------------

/// A 1.8 block (id, meta) as the nearest 1.7.10 block.
pub fn map_block(id: i32, meta: u8) -> (i32, u8) {
    match id {
        // Granite, diorite, andesite and their polished kinds.
        1 => (1, 0),
        // Wet sponge.
        19 => (19, 0),
        // Slime block.
        165 => (35, 5),
        // Barrier: invisible but solid; glass keeps the collision.
        166 => (20, 0),
        // Iron trapdoor.
        167 => (96, meta),
        // Prismarine, its bricks and dark prismarine.
        168 => (159, 9),
        // Sea lantern.
        169 => (89, 0),
        // Banners.
        176 | 177 => (0, 0),
        // Inverted daylight sensor.
        178 => (151, meta),
        // Red sandstone and its stairs and slabs.
        179 => (24, meta),
        180 => (128, meta),
        181 => (43, 1),
        182 => (44, 1 | (meta & 8)),
        // Spruce, birch, jungle, dark oak and acacia fence gates.
        183..=187 => (107, meta),
        // ... fences.
        188..=192 => (85, 0),
        // ... doors.
        193..=197 => (64, meta),
        id if id > 197 => (1, 0),
        _ => (id, meta),
    }
}

/// 1.8 block states `id << 4 | meta` as 1.7.10 (id, meta), for every
/// state.
fn block_table() -> &'static [(u16, u8)] {
    static TABLE: OnceLock<Vec<(u16, u8)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        (0..65536u32)
            .map(|state| {
                let (id, meta) = map_block((state >> 4) as i32, (state & 15) as u8);
                (id as u16, meta)
            })
            .collect()
    })
}

fn map_state(state: i32) -> (i32, u8) {
    let (id, meta) = block_table()[(state as u32 & 0xFFFF) as usize];
    (i32::from(id), meta)
}

/// A 1.8 item (id, damage) as the nearest 1.7.10 item.
pub fn map_item(id: i16, damage: i16) -> (i16, i16) {
    match id {
        165..=197 => {
            let (id, meta) = map_block(i32::from(id), (damage & 15) as u8);
            (id as i16, i16::from(meta))
        }
        // Prismarine shard and crystals.
        409 => (406, 0),
        410 => (348, 0),
        // Raw and cooked rabbit, rabbit stew, foot and hide.
        411 => (365, 0),
        412 => (366, 0),
        413 => (282, 0),
        414 => (288, 0),
        415 => (334, 0),
        // Armor stand.
        416 => (280, 0),
        // Raw and cooked mutton.
        423 => (363, 0),
        424 => (364, 0),
        // Banner: wool of its base colour.
        425 => (35, 15 - (damage & 15)),
        // Spruce, birch, jungle, acacia and dark oak doors.
        427..=431 => (324, 0),
        _ => (id, damage),
    }
}

/// A 1.8 mob type as one 1.7.10 has.
fn map_mob(kind: u8) -> u8 {
    match kind {
        // Endermite as a silverfish, guardian as a squid, rabbit as a
        // chicken.
        67 => 60,
        68 => 94,
        101 => 93,
        k => k,
    }
}

/// `EnumParticleTypes` by id, as 1.7.10 particle names (`None` for those it
/// has nothing like). `args` are the block or item the crack and dust
/// particles show.
fn particle_name(id: i32, args: &[i32]) -> Option<String> {
    const NAMES: [&str; 42] = [
        "explode",
        "largeexplode",
        "hugeexplosion",
        "fireworksSpark",
        "bubble",
        "splash",
        "splash", // wake
        "suspended",
        "depthsuspend",
        "crit",
        "magicCrit",
        "smoke",
        "largesmoke",
        "spell",
        "instantSpell",
        "mobSpell",
        "mobSpellAmbient",
        "witchMagic",
        "dripWater",
        "dripLava",
        "angryVillager",
        "happyVillager",
        "townaura",
        "note",
        "portal",
        "enchantmenttable",
        "flame",
        "lava",
        "footstep",
        "cloud",
        "reddust",
        "snowballpoof",
        "snowshovel",
        "slime",
        "heart",
        "", // barrier
        "iconcrack",
        "blockcrack",
        "blockdust",
        "splash", // droplet
        "",       // take
        "",       // mob appearance
    ];
    let name = *NAMES.get(usize::try_from(id).ok()?)?;
    match name {
        "" => None,
        "iconcrack" => {
            let item = *args.first().unwrap_or(&1) as i16;
            let damage = *args.get(1).unwrap_or(&0) as i16;
            let (item, damage) = map_item(item, damage);
            Some(format!("iconcrack_{item}_{damage}"))
        }
        "blockcrack" | "blockdust" => {
            let (block, meta) = map_state(*args.first().unwrap_or(&1));
            Some(format!("{name}_{block}_{meta}"))
        }
        n => Some(n.to_string()),
    }
}

/// Plugin channels whose payload is one string: bare bytes in 1.7.10, a
/// VarInt-prefixed string in 1.8.
fn string_channel(channel: &str) -> bool {
    matches!(channel, "MC|Brand" | "MC|ItemName")
}

/// `S2DPacketOpenWindow` type names as the 1.7.10 inventory types.
fn window_type(name: &str) -> u8 {
    match name {
        "minecraft:crafting_table" => 1,
        "minecraft:furnace" => 2,
        "minecraft:dispenser" => 3,
        "minecraft:enchanting_table" => 4,
        "minecraft:brewing_stand" => 5,
        "minecraft:villager" => 6,
        "minecraft:beacon" => 7,
        "minecraft:anvil" => 8,
        "minecraft:hopper" => 9,
        "minecraft:dropper" => 10,
        "EntityHorse" => 11,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Chunks
// ---------------------------------------------------------------------------

/// One 1.8 chunk column (`Chunk` as `S21`/`S26` write it: every section's
/// block states, then block light, then sky light, then biomes) as the
/// 1.7.10 layout `Chunk.fillChunk` reads: block id bytes, metadata,
/// block light, sky light, biomes. Returns the 1.7.10 bytes.
fn convert_column(mask: u16, full: bool, sky: bool, data: &[u8]) -> Result<Vec<u8>, PlayError> {
    let n = mask.count_ones() as usize;
    let need = n * (8192 + 2048) + if sky { n * 2048 } else { 0 } + if full { 256 } else { 0 };
    if data.len() < need {
        return Err(bad(format!(
            "chunk data of {} bytes, its bitmask calls for {need}",
            data.len()
        )));
    }
    let table = block_table();
    let mut out = vec![0u8; n * 4096 + n * 2048 + n * 2048 + if sky { n * 2048 } else { 0 }];
    let (ids, rest) = out.split_at_mut(n * 4096);
    let (metas, light) = rest.split_at_mut(n * 2048);
    for s in 0..n {
        let blocks = &data[s * 8192..(s + 1) * 8192];
        for i in 0..4096 {
            let state = u16::from_le_bytes([blocks[i * 2], blocks[i * 2 + 1]]);
            let (id, meta) = table[state as usize];
            ids[s * 4096 + i] = id as u8;
            let m = &mut metas[s * 2048 + i / 2];
            if i & 1 == 0 {
                *m |= meta & 15;
            } else {
                *m |= (meta & 15) << 4;
            }
        }
    }
    let light_len = n * 2048 + if sky { n * 2048 } else { 0 };
    light.copy_from_slice(&data[n * 8192..n * 8192 + light_len]);
    if full {
        let at = n * 8192 + light_len;
        out.extend_from_slice(&data[at..at + 256]);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Translator
// ---------------------------------------------------------------------------

/// What kind of entity an id is, for its metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Player,
    Mob(u8),
    ArmorStand,
    ItemFrame,
    Object,
}

/// One tab-list row.
#[derive(Debug, Clone)]
struct ListEntry {
    name: String,
    /// The text the 1.7.10 list shows (and is keyed by).
    shown: String,
    ping: i16,
    properties: Vec<(String, String, String)>,
}

#[derive(Debug, Default)]
struct State {
    list: HashMap<Uuid, ListEntry>,
    shown: HashSet<String>,
    kinds: HashMap<i32, Kind>,
    /// The player's own feet position and look, for relative teleports.
    pos: (f64, f64, f64),
    look: (f32, f32),
}

/// The protocol 47 side of a connection: the compression threshold and
/// what the translation needs to remember. Shared by the reading and
/// writing threads.
#[derive(Debug)]
pub struct Translator {
    threshold: AtomicI32,
    state: Mutex<State>,
    /// Answers 1.8 expects that the 1.7.10 game has no packet for (the
    /// resource pack status), written ahead of the game's next packet.
    replies: Mutex<Vec<(i32, PacketBuffer)>>,
    /// A trace of the packets that matter for movement, for finding why a
    /// server pulls the player back (`set_log`).
    log: Mutex<Option<DebugLog>>,
}

#[derive(Debug)]
struct DebugLog {
    file: std::fs::File,
    written: usize,
    started: std::time::Instant,
}

/// The trace stops growing past this.
const LOG_LIMIT: usize = 4 << 20;

/// Incoming packets left out of the trace: keep-alives, time, chunks,
/// blocks and the movement of other entities.
fn noisy(id: i32) -> bool {
    matches!(
        id,
        0x00 | 0x03 | 0x04 | 0x0F | 0x12 | 0x14..=0x1A | 0x1C | 0x20..=0x26 | 0x28 | 0x29 | 0x2A | 0x33 | 0x35 | 0x38
    )
}

impl Default for Translator {
    fn default() -> Self {
        Self::new()
    }
}

/// Mobs whose index 12 is the `EntityAgeable` age (an int in 1.7.10, a byte
/// in 1.8).
fn is_ageable(kind: u8) -> bool {
    matches!(kind, 90..=93 | 95 | 96 | 98 | 100 | 101 | 120)
}

impl Translator {
    pub fn new() -> Self {
        Translator {
            threshold: AtomicI32::new(-1),
            state: Mutex::new(State::default()),
            replies: Mutex::new(Vec::new()),
            log: Mutex::new(None),
        }
    }

    /// Trace this connection's movement packets to `path` (overwritten).
    pub fn set_log(&self, path: &std::path::Path) {
        if let Ok(file) = std::fs::File::create(path) {
            *self.log.lock().unwrap_or_else(|e| e.into_inner()) = Some(DebugLog {
                file,
                written: 0,
                started: std::time::Instant::now(),
            });
        }
    }

    fn note(&self, line: impl FnOnce() -> String) {
        let mut guard = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let Some(log) = guard.as_mut() else {
            return;
        };
        if log.written > LOG_LIMIT {
            return;
        }
        let mut text = line();
        if text.len() > 400 {
            let mut cut = 400;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
        }
        let text = format!("{:>8} {text}\n", log.started.elapsed().as_millis());
        log.written += text.len();
        let _ = log.file.write_all(text.as_bytes());
    }

    /// The answers queued while decoding, for the writer to send first.
    pub fn take_replies(&self) -> Vec<(i32, PacketBuffer)> {
        std::mem::take(&mut *self.replies.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn reply(&self, id: i32, b: PacketBuffer) {
        self.replies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((id, b));
    }

    /// The compression threshold, below zero while it is off.
    pub fn threshold(&self) -> i32 {
        self.threshold.load(Ordering::SeqCst)
    }

    pub fn set_threshold(&self, threshold: i32) {
        self.threshold.store(threshold, Ordering::SeqCst);
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 1.8 metadata as 1.7.10 has it for this kind of entity.
    fn metadata(&self, kind: Kind, list: Vec<(u8, Option<MetaValue>)>) -> Vec<WatchedObject> {
        let living = matches!(kind, Kind::Player | Kind::Mob(_) | Kind::ArmorStand);
        let mut out = Vec::new();
        for (index, value) in list {
            // Rotations (type 7) have no 1.7.10 type.
            let Some(value) = value else { continue };
            let index = match (kind, index) {
                // The silent flag.
                (_, 4) => continue,
                // Custom name and its visibility.
                (_, 2) if living => 10,
                (_, 3) if living => 11,
                (_, 2 | 3) => continue,
                (Kind::ArmorStand, 0) => {
                    let MetaValue::Byte(flags) = value else {
                        continue;
                    };
                    out.push(WatchedObject {
                        index: 0,
                        value: MetaValue::Byte(flags | 0x20),
                    });
                    continue;
                }
                // The stand's flags (small, marker, ...), where the client's
                // holograms read them.
                (Kind::ArmorStand, 10) => 20,
                (Kind::ArmorStand, i) if i >= 10 => continue,
                // The player's skin parts.
                (Kind::Player, 10) => continue,
                // EntityLiving's no-AI flag.
                (Kind::Mob(_), 15) => continue,
                // The enderman's carried block, a block state in 1.8.
                (Kind::Mob(58), 16) => {
                    let MetaValue::Short(state) = value else {
                        continue;
                    };
                    let (id, meta) = map_state(i32::from(state));
                    out.push(WatchedObject {
                        index: 16,
                        value: MetaValue::Byte(id as i8),
                    });
                    out.push(WatchedObject {
                        index: 17,
                        value: MetaValue::Byte(meta as i8),
                    });
                    continue;
                }
                (Kind::Mob(58), 17) => 18,
                (Kind::Mob(k), 12) if is_ageable(k) => {
                    if let MetaValue::Byte(age) = value {
                        out.push(WatchedObject {
                            index: 12,
                            value: MetaValue::Int(i32::from(age)),
                        });
                        continue;
                    }
                    12
                }
                // The item frame's item and rotation.
                (Kind::ItemFrame, 8) => 2,
                (Kind::ItemFrame, 9) => 3,
                (_, i) => i,
            };
            out.push(WatchedObject { index, value });
        }
        out
    }

    fn kind(&self, entity_id: i32) -> Kind {
        *self.state().kinds.get(&entity_id).unwrap_or(&Kind::Object)
    }

    /// Decode one 1.8 clientbound PLAY packet as the 1.7.10 packets that
    /// stand for it (none for those 1.7.10 has nothing like).
    pub fn decode(&self, id: i32, b: PacketBuffer) -> Result<Vec<ServerPacket>, PlayError> {
        if id == 0x08 {
            let mut raw = b.clone();
            self.note(|| {
                let mut f = || -> Result<String, PlayError> {
                    Ok(format!(
                        "<- S08 raw x={} y={} z={} yaw={} pitch={} flags={:#04x} (last sent {:?})",
                        raw.read_double()?,
                        raw.read_double()?,
                        raw.read_double()?,
                        raw.read_float()?,
                        raw.read_float()?,
                        raw.read_byte()?,
                        self.state().pos,
                    ))
                };
                f().unwrap_or_else(|e| format!("<- S08 unreadable: {e}"))
            });
        }
        let len = b.len();
        let out = self.decode_inner(id, b);
        if !noisy(id) {
            self.note(|| match &out {
                Ok(p) => format!("<- {id:#04x} ({len} bytes) {p:?}"),
                Err(e) => format!("<- {id:#04x} ({len} bytes) ERROR {e}"),
            });
        }
        out
    }

    fn decode_inner(&self, id: i32, mut b: PacketBuffer) -> Result<Vec<ServerPacket>, PlayError> {
        let b = &mut b;
        let one = |p: ServerPacket| Ok(vec![p]);
        match id {
            0x00 => one(ServerPacket::KeepAlive {
                id: b.read_var_int()?,
            }),
            0x01 => {
                let entity_id = b.read_int()?;
                let gm = read_ubyte(b)?;
                let dimension = b.read_byte()?;
                let difficulty = read_ubyte(b)?;
                let max_players = read_ubyte(b)?;
                let level_type = b.read_string(16)?;
                let _reduced_debug = b.read_boolean()?;
                let mut st = self.state();
                st.kinds.clear();
                st.kinds.insert(entity_id, Kind::Player);
                one(ServerPacket::JoinGame {
                    entity_id,
                    hardcore: gm & 8 != 0,
                    game_type: gm & 7,
                    dimension,
                    difficulty,
                    max_players,
                    level_type,
                })
            }
            0x02 => {
                let json = b.read_string(32767)?;
                let position = b.read_byte()?;
                // The action bar (2) has no place in 1.7.10's chat.
                if position == 2 {
                    return Ok(vec![]);
                }
                one(ServerPacket::Chat { json })
            }
            0x03 => one(ServerPacket::TimeUpdate {
                total_time: b.read_long()?,
                day_time: b.read_long()?,
            }),
            0x04 => one(ServerPacket::EntityEquipment {
                entity_id: b.read_var_int()?,
                slot: b.read_short()?,
                item: read_slot(b)?,
            }),
            0x05 => {
                let (x, y, z) = read_position(b)?;
                one(ServerPacket::SpawnPosition { x, y, z })
            }
            0x06 => one(ServerPacket::UpdateHealth {
                health: b.read_float()?,
                food: b.read_var_int()?,
                saturation: b.read_float()?,
            }),
            0x07 => {
                let p = ServerPacket::Respawn {
                    dimension: b.read_int()?,
                    difficulty: read_ubyte(b)?,
                    game_type: read_ubyte(b)?,
                    level_type: b.read_string(16)?,
                };
                let mut st = self.state();
                let me: Vec<i32> = st
                    .kinds
                    .iter()
                    .filter(|(_, k)| **k == Kind::Player)
                    .map(|(id, _)| *id)
                    .collect();
                st.kinds.retain(|id, _| me.contains(id));
                one(p)
            }
            0x08 => {
                let mut x = b.read_double()?;
                let mut y = b.read_double()?;
                let mut z = b.read_double()?;
                let mut yaw = b.read_float()?;
                let mut pitch = b.read_float()?;
                let flags = b.read_byte()?;
                let mut st = self.state();
                if flags & 0x01 != 0 {
                    x += st.pos.0;
                }
                if flags & 0x02 != 0 {
                    y += st.pos.1;
                }
                if flags & 0x04 != 0 {
                    z += st.pos.2;
                }
                if flags & 0x08 != 0 {
                    yaw += st.look.0;
                }
                if flags & 0x10 != 0 {
                    pitch += st.look.1;
                }
                st.pos = (x, y, z);
                st.look = (yaw, pitch);
                one(ServerPacket::PlayerPosLook {
                    x,
                    // posY: the feet plus yOffset, 1.62f widened as 1.7.10 does,
                    // so the client sends the feet back exactly.
                    y: y + f64::from(1.62f32),
                    z,
                    yaw,
                    pitch,
                    on_ground: false,
                })
            }
            0x09 => one(ServerPacket::HeldItemChange {
                slot: b.read_byte()?,
            }),
            0x0A => {
                let entity_id = b.read_var_int()?;
                let (x, y, z) = read_position(b)?;
                one(ServerPacket::UseBed { entity_id, x, y, z })
            }
            0x0B => one(ServerPacket::Animation {
                entity_id: b.read_var_int()?,
                kind: read_ubyte(b)?,
            }),
            0x0C => {
                let entity_id = b.read_var_int()?;
                let uuid = b.read_uuid()?;
                let x = b.read_int()?;
                let y = b.read_int()?;
                let z = b.read_int()?;
                let yaw = b.read_byte()?;
                let pitch = b.read_byte()?;
                let current_item = map_item(b.read_short()?, 0).0;
                let raw = read_metadata(b)?;
                let metadata = self.metadata(Kind::Player, raw);
                let mut st = self.state();
                st.kinds.insert(entity_id, Kind::Player);
                let (name, properties) = match st.list.get(&uuid) {
                    Some(e) => (e.name.clone(), e.properties.clone()),
                    None => (uuid.simple().to_string()[..16].to_string(), Vec::new()),
                };
                one(ServerPacket::SpawnPlayer {
                    entity_id,
                    uuid: uuid.hyphenated().to_string(),
                    name,
                    properties,
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    current_item,
                    metadata,
                })
            }
            0x0D => one(ServerPacket::CollectItem {
                collected_id: b.read_var_int()?,
                collector_id: b.read_var_int()?,
            }),
            0x0E => {
                let entity_id = b.read_var_int()?;
                let kind = b.read_byte()?;
                let x = b.read_int()?;
                let y = b.read_int()?;
                let z = b.read_int()?;
                let pitch = b.read_byte()?;
                let yaw = b.read_byte()?;
                let mut data = b.read_int()?;
                let speed = if data > 0 {
                    Some((b.read_short()?, b.read_short()?, b.read_short()?))
                } else {
                    None
                };
                if kind == 78 {
                    // An armor stand, mostly the invisible kind servers hang
                    // names on: mob 30, which 1.7.10 does not have, and
                    // which the client keeps as a hologram.
                    self.state().kinds.insert(entity_id, Kind::ArmorStand);
                    return one(ServerPacket::SpawnMob {
                        entity_id,
                        kind: 30,
                        x,
                        y,
                        z,
                        yaw,
                        pitch: 0,
                        head_pitch: yaw,
                        vx: 0,
                        vy: 0,
                        vz: 0,
                        metadata: vec![WatchedObject {
                            index: 0,
                            value: MetaValue::Byte(0x20),
                        }],
                    });
                }
                let k = if kind == 71 {
                    Kind::ItemFrame
                } else {
                    Kind::Object
                };
                self.state().kinds.insert(entity_id, k);
                if kind == 70 {
                    // Falling block: `state` in 1.8, `id | meta << 16` in
                    // 1.7.10.
                    let (id, meta) = map_block(data & 4095, ((data >> 12) & 15) as u8);
                    data = id | (i32::from(meta) << 16);
                }
                one(ServerPacket::SpawnObject {
                    entity_id,
                    kind,
                    x,
                    y,
                    z,
                    pitch,
                    yaw,
                    data,
                    speed: if data > 0 {
                        speed.or(Some((0, 0, 0)))
                    } else {
                        None
                    },
                })
            }
            0x0F => {
                let entity_id = b.read_var_int()?;
                let kind = map_mob(read_ubyte(b)?);
                let x = b.read_int()?;
                let y = b.read_int()?;
                let z = b.read_int()?;
                let yaw = b.read_byte()?;
                let pitch = b.read_byte()?;
                let head_pitch = b.read_byte()?;
                let vx = b.read_short()?;
                let vy = b.read_short()?;
                let vz = b.read_short()?;
                let raw = read_metadata(b)?;
                let metadata = self.metadata(Kind::Mob(kind), raw);
                self.state().kinds.insert(entity_id, Kind::Mob(kind));
                one(ServerPacket::SpawnMob {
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
                })
            }
            0x10 => {
                let entity_id = b.read_var_int()?;
                let title = b.read_string(13)?;
                let (x, y, z) = read_position(b)?;
                let direction = i32::from(read_ubyte(b)?);
                self.state().kinds.insert(entity_id, Kind::Object);
                one(ServerPacket::SpawnPainting {
                    entity_id,
                    title,
                    x,
                    y,
                    z,
                    direction,
                })
            }
            0x11 => one(ServerPacket::SpawnExperienceOrb {
                entity_id: b.read_var_int()?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                count: b.read_short()?,
            }),
            0x12 => one(ServerPacket::EntityVelocity {
                entity_id: b.read_var_int()?,
                vx: b.read_short()?,
                vy: b.read_short()?,
                vz: b.read_short()?,
            }),
            0x13 => {
                let n = b.read_var_int()?;
                if n < 0 || n as usize > b.remaining() {
                    return Err(bad(format!("{n} entities to destroy")));
                }
                let mut ids = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    ids.push(b.read_var_int()?);
                }
                let mut st = self.state();
                for id in &ids {
                    st.kinds.remove(id);
                }
                drop(st);
                // 1.7.10 counts them with a byte.
                Ok(ids
                    .chunks(127)
                    .map(|c| ServerPacket::DestroyEntities { ids: c.to_vec() })
                    .collect())
            }
            0x14 => one(ServerPacket::Entity {
                entity_id: b.read_var_int()?,
            }),
            0x15 => one(ServerPacket::EntityRelMove {
                entity_id: b.read_var_int()?,
                dx: b.read_byte()?,
                dy: b.read_byte()?,
                dz: b.read_byte()?,
            }),
            0x16 => one(ServerPacket::EntityLook {
                entity_id: b.read_var_int()?,
                yaw: b.read_byte()?,
                pitch: b.read_byte()?,
            }),
            0x17 => one(ServerPacket::EntityLookMove {
                entity_id: b.read_var_int()?,
                dx: b.read_byte()?,
                dy: b.read_byte()?,
                dz: b.read_byte()?,
                yaw: b.read_byte()?,
                pitch: b.read_byte()?,
            }),
            0x18 => one(ServerPacket::EntityTeleport {
                entity_id: b.read_var_int()?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                yaw: b.read_byte()?,
                pitch: b.read_byte()?,
            }),
            0x19 => one(ServerPacket::EntityHeadLook {
                entity_id: b.read_var_int()?,
                yaw: b.read_byte()?,
            }),
            0x1A => one(ServerPacket::EntityStatus {
                entity_id: b.read_int()?,
                status: b.read_byte()?,
            }),
            0x1B => one(ServerPacket::EntityAttach {
                entity_id: b.read_int()?,
                vehicle_id: b.read_int()?,
                leash: u8::from(b.read_boolean()?),
            }),
            0x1C => {
                let entity_id = b.read_var_int()?;
                let raw = read_metadata(b)?;
                let metadata = self.metadata(self.kind(entity_id), raw);
                if metadata.is_empty() {
                    return Ok(vec![]);
                }
                one(ServerPacket::EntityMetadata {
                    entity_id,
                    metadata,
                })
            }
            0x1D => {
                let entity_id = b.read_var_int()?;
                let effect_id = b.read_byte()?;
                let amplifier = b.read_byte()?;
                let duration = b.read_var_int()?.clamp(0, i32::from(i16::MAX)) as i16;
                let _hide_particles = b.read_boolean()?;
                one(ServerPacket::EntityEffect {
                    entity_id,
                    effect_id,
                    amplifier,
                    duration,
                })
            }
            0x1E => one(ServerPacket::RemoveEntityEffect {
                entity_id: b.read_var_int()?,
                effect_id: read_ubyte(b)?,
            }),
            0x1F => one(ServerPacket::SetExperience {
                bar: b.read_float()?,
                level: b.read_var_int()?,
                total: b.read_var_int()?,
            }),
            0x20 => {
                let entity_id = b.read_var_int()?;
                let n = b.read_int()?;
                let mut properties = Vec::new();
                for _ in 0..n.max(0) {
                    let key = b.read_string(64)?;
                    let base = b.read_double()?;
                    let m = b.read_var_int()?;
                    let mut modifiers = Vec::new();
                    for _ in 0..m.max(0) {
                        let uuid = b.read_uuid()?;
                        let amount = b.read_double()?;
                        let operation = b.read_byte()?;
                        if (0..=2).contains(&operation) {
                            modifiers.push(AttributeModifier {
                                uuid,
                                amount,
                                operation,
                            });
                        }
                    }
                    properties.push(EntityProperty {
                        key,
                        base,
                        modifiers,
                    });
                }
                one(ServerPacket::EntityProperties {
                    entity_id,
                    properties,
                })
            }
            0x21 => {
                let x = b.read_int()?;
                let z = b.read_int()?;
                let full = b.read_boolean()?;
                let mask = b.read_short()? as u16;
                let size = b.read_var_int()?;
                if size < 0 || size as usize > b.remaining() {
                    return Err(bad(format!("chunk of {size} bytes")));
                }
                let data = b.read_bytes(size as usize)?;
                // A full column with no sections and no bytes unloads it
                // (`doPreChunk(x, z, false)`), as in 1.7.10.
                if full && mask == 0 && data.is_empty() {
                    return one(ServerPacket::ChunkData(ChunkData {
                        x,
                        z,
                        full,
                        primary: 0,
                        add: 0,
                        data: Vec::new(),
                    }));
                }
                let n = mask.count_ones() as usize;
                let biomes = if full { 256 } else { 0 };
                let sky = data.len() >= n * 12288 + biomes;
                let mut data = convert_column(mask, full, sky, &data)?;
                // `S21PacketChunkData` leaves room for every array; the
                // data sits at the front.
                data.resize(12288 * n + biomes, 0);
                one(ServerPacket::ChunkData(ChunkData {
                    x,
                    z,
                    full,
                    primary: mask,
                    add: 0,
                    data,
                }))
            }
            0x22 => {
                let chunk_x = b.read_int()?;
                let chunk_z = b.read_int()?;
                let n = b.read_var_int()?;
                let mut records = Vec::new();
                for _ in 0..n.max(0) {
                    let xz = read_ubyte(b)?;
                    let y = read_ubyte(b)?;
                    let (block, meta) = map_state(b.read_var_int()?);
                    records.push(BlockRecord {
                        x: xz >> 4,
                        y,
                        z: xz & 15,
                        block,
                        meta,
                    });
                }
                one(ServerPacket::MultiBlockChange {
                    chunk_x,
                    chunk_z,
                    records,
                })
            }
            0x23 => {
                let (x, y, z) = read_position(b)?;
                let (block, meta) = map_state(b.read_var_int()?);
                one(ServerPacket::BlockChange {
                    x,
                    y,
                    z,
                    block,
                    meta,
                })
            }
            0x24 => {
                let (x, y, z) = read_position(b)?;
                let event_id = read_ubyte(b)?;
                let event_param = read_ubyte(b)?;
                let block = map_block(b.read_var_int()?, 0).0;
                one(ServerPacket::BlockAction {
                    x,
                    y,
                    z,
                    event_id,
                    event_param,
                    block,
                })
            }
            0x25 => {
                let breaker_id = b.read_var_int()?;
                let (x, y, z) = read_position(b)?;
                one(ServerPacket::BlockBreakAnim {
                    breaker_id,
                    x,
                    y,
                    z,
                    stage: b.read_byte()?,
                })
            }
            0x26 => {
                let sky_light = b.read_boolean()?;
                let n = b.read_var_int()?;
                if n < 0 || n as usize * 10 > b.remaining() {
                    return Err(bad(format!("{n} chunks in a bulk")));
                }
                let mut heads = Vec::new();
                for _ in 0..n {
                    heads.push((b.read_int()?, b.read_int()?, b.read_short()? as u16));
                }
                let mut chunks = Vec::new();
                for (x, z, mask) in heads {
                    let s = mask.count_ones() as usize;
                    let len = s * 10240 + if sky_light { s * 2048 } else { 0 } + 256;
                    let data = b.read_bytes(len)?;
                    chunks.push(ChunkData {
                        x,
                        z,
                        full: true,
                        primary: mask,
                        add: 0,
                        data: convert_column(mask, true, sky_light, &data)?,
                    });
                }
                one(ServerPacket::MapChunkBulk { sky_light, chunks })
            }
            0x27 => {
                let x = f64::from(b.read_float()?);
                let y = f64::from(b.read_float()?);
                let z = f64::from(b.read_float()?);
                let radius = b.read_float()?;
                let n = b.read_int()?;
                let mut records = Vec::new();
                for _ in 0..n.max(0) {
                    records.push((b.read_byte()?, b.read_byte()?, b.read_byte()?));
                }
                let push = (b.read_float()?, b.read_float()?, b.read_float()?);
                one(ServerPacket::Explosion {
                    x,
                    y,
                    z,
                    radius,
                    records,
                    push,
                })
            }
            0x28 => {
                let kind = b.read_int()?;
                let (x, y, z) = read_position(b)?;
                let mut data = b.read_int()?;
                let global = b.read_boolean()?;
                if kind == 2001 {
                    // Block break: the block state, `id | meta << 12` in
                    // both, through the block mapping.
                    let (id, meta) = map_state(((data & 4095) << 4) | ((data >> 12) & 15));
                    data = id | (i32::from(meta) << 12);
                }
                one(ServerPacket::Effect {
                    kind,
                    x,
                    y,
                    z,
                    data,
                    global,
                })
            }
            0x29 => one(ServerPacket::SoundEffect {
                name: b.read_string(256)?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
                volume: b.read_float()?,
                pitch: read_ubyte(b)?,
            }),
            0x2A => {
                let pid = b.read_int()?;
                let _long_distance = b.read_boolean()?;
                let x = b.read_float()?;
                let y = b.read_float()?;
                let z = b.read_float()?;
                let ox = b.read_float()?;
                let oy = b.read_float()?;
                let oz = b.read_float()?;
                let speed = b.read_float()?;
                let count = b.read_int()?;
                let nargs = match pid {
                    36 => 2,
                    37 | 38 => 1,
                    _ => 0,
                };
                let mut args = Vec::new();
                for _ in 0..nargs {
                    args.push(b.read_var_int()?);
                }
                let Some(name) = particle_name(pid, &args) else {
                    return Ok(vec![]);
                };
                one(ServerPacket::Particles {
                    name,
                    x,
                    y,
                    z,
                    ox,
                    oy,
                    oz,
                    speed,
                    count,
                })
            }
            0x2B => one(ServerPacket::ChangeGameState {
                reason: read_ubyte(b)?,
                value: b.read_float()?,
            }),
            0x2C => one(ServerPacket::SpawnGlobalEntity {
                entity_id: b.read_var_int()?,
                kind: b.read_byte()?,
                x: b.read_int()?,
                y: b.read_int()?,
                z: b.read_int()?,
            }),
            0x2D => {
                let window_id = read_ubyte(b)?;
                let kind = b.read_string(32)?;
                let title = b.read_string(32767)?;
                let slot_count = read_ubyte(b)?;
                let inventory_type = window_type(&kind);
                let entity_id = if inventory_type == 11 {
                    Some(b.read_int()?)
                } else {
                    None
                };
                // A plain translation key (`container.chest`) is passed as
                // one, so 1.7.10 translates it; anything else as text.
                let parsed = Component::from_json_str(&title).ok();
                let (title, use_title) = match parsed {
                    Some(Component {
                        content: crate::chat::Content::Translate { key, with },
                        extra,
                        ..
                    }) if with.is_empty() && extra.is_empty() => (key, false),
                    _ => (json_text(&title), true),
                };
                one(ServerPacket::OpenWindow {
                    window_id,
                    inventory_type,
                    title,
                    slot_count,
                    use_title,
                    entity_id,
                })
            }
            0x2E => one(ServerPacket::CloseWindow {
                window_id: read_ubyte(b)?,
            }),
            0x2F => one(ServerPacket::SetSlot {
                window_id: b.read_byte()?,
                slot: b.read_short()?,
                item: read_slot(b)?,
            }),
            0x30 => {
                let window_id = read_ubyte(b)?;
                let n = b.read_short()?;
                let mut items = Vec::new();
                for _ in 0..n.max(0) {
                    items.push(read_slot(b)?);
                }
                one(ServerPacket::WindowItems { window_id, items })
            }
            0x31 => one(ServerPacket::WindowProperty {
                window_id: read_ubyte(b)?,
                property: b.read_short()?,
                value: b.read_short()?,
            }),
            0x32 => one(ServerPacket::ConfirmTransaction {
                window_id: b.read_byte()?,
                action: b.read_short()?,
                accepted: b.read_boolean()?,
            }),
            0x33 => {
                let (x, y, z) = read_position(b)?;
                let mut lines: [String; 4] = Default::default();
                for line in &mut lines {
                    *line = json_text(&b.read_string(32767)?);
                }
                one(ServerPacket::UpdateSign { x, y, z, lines })
            }
            0x34 => {
                let map_id = b.read_var_int()?;
                let scale = b.read_byte()?;
                let n = b.read_var_int()?;
                let mut icons = vec![1u8];
                for _ in 0..n.max(0) {
                    icons.push(read_ubyte(b)?);
                    icons.push(read_ubyte(b)?);
                    icons.push(read_ubyte(b)?);
                }
                let mut out = vec![ServerPacket::Maps {
                    map_id,
                    data: vec![2, scale as u8],
                }];
                if n > 0 {
                    out.push(ServerPacket::Maps {
                        map_id,
                        data: icons,
                    });
                }
                let columns = read_ubyte(b)? as usize;
                if columns > 0 {
                    let rows = read_ubyte(b)? as usize;
                    let x = read_ubyte(b)? as usize;
                    let z = read_ubyte(b)?;
                    let len = b.read_var_int()?;
                    let colors = b.read_bytes(len.max(0) as usize)?;
                    for c in 0..columns {
                        let mut data = vec![0, (x + c) as u8, z];
                        for r in 0..rows {
                            data.push(*colors.get(c + r * columns).unwrap_or(&0));
                        }
                        out.push(ServerPacket::Maps { map_id, data });
                    }
                }
                Ok(out)
            }
            0x35 => {
                let (x, y, z) = read_position(b)?;
                let action = read_ubyte(b)?;
                let nbt = read_nbt(b)?;
                one(ServerPacket::UpdateTileEntity {
                    x,
                    y,
                    z,
                    action,
                    nbt,
                })
            }
            0x36 => {
                let (x, y, z) = read_position(b)?;
                one(ServerPacket::SignEditorOpen { x, y, z })
            }
            0x37 => {
                let n = b.read_var_int()?;
                let mut entries = Vec::new();
                for _ in 0..n.max(0) {
                    entries.push((b.read_string(32767)?, b.read_var_int()?));
                }
                one(ServerPacket::Statistics { entries })
            }
            0x38 => self.player_list(b),
            0x39 => {
                let flags = b.read_byte()?;
                one(ServerPacket::PlayerAbilities {
                    invulnerable: flags & 1 != 0,
                    flying: flags & 2 != 0,
                    allow_flying: flags & 4 != 0,
                    creative: flags & 8 != 0,
                    fly_speed: b.read_float()?,
                    walk_speed: b.read_float()?,
                })
            }
            0x3A => {
                let n = b.read_var_int()?;
                let mut matches = Vec::new();
                for _ in 0..n.max(0) {
                    matches.push(b.read_string(32767)?);
                }
                one(ServerPacket::TabComplete { matches })
            }
            0x3B => {
                let name = b.read_string(16)?;
                let action = b.read_byte()?;
                let display_name = if action == 0 || action == 2 {
                    let d = b.read_string(32)?;
                    let _kind = b.read_string(16)?;
                    d
                } else {
                    String::new()
                };
                one(ServerPacket::ScoreboardObjective {
                    name,
                    display_name,
                    action,
                })
            }
            0x3C => {
                let player = b.read_string(40)?;
                let action = b.read_byte()?;
                let objective = b.read_string(16)?;
                let value = if action != 1 { b.read_var_int()? } else { 0 };
                one(ServerPacket::UpdateScore {
                    player,
                    action,
                    objective: if action != 1 {
                        objective
                    } else {
                        String::new()
                    },
                    value,
                })
            }
            0x3D => one(ServerPacket::DisplayScoreboard {
                position: b.read_byte()?,
                objective: b.read_string(16)?,
            }),
            0x3E => {
                let name = b.read_string(16)?;
                let mode = b.read_byte()?;
                let (mut display_name, mut prefix, mut suffix, mut friendly_flags) =
                    (String::new(), String::new(), String::new(), 0);
                if mode == 0 || mode == 2 {
                    display_name = b.read_string(32)?;
                    prefix = b.read_string(16)?;
                    suffix = b.read_string(16)?;
                    friendly_flags = b.read_byte()?;
                    let _name_tags = b.read_string(32)?;
                    let _color = b.read_byte()?;
                }
                let mut players = Vec::new();
                if mode == 0 || mode == 3 || mode == 4 {
                    let n = b.read_var_int()?;
                    for _ in 0..n.max(0) {
                        players.push(b.read_string(40)?);
                    }
                }
                one(ServerPacket::Teams {
                    name,
                    mode,
                    display_name,
                    prefix,
                    suffix,
                    friendly_flags,
                    players,
                })
            }
            0x3F => {
                let channel = b.read_string(20)?;
                let mut data = b.read_bytes(b.remaining())?;
                if string_channel(&channel) {
                    let mut d = PacketBuffer::from_bytes(data.clone());
                    if let Ok(text) = d.read_string(32767) {
                        data = text.into_bytes();
                    }
                }
                one(ServerPacket::CustomPayload { channel, data })
            }
            0x40 => one(ServerPacket::Disconnect {
                json: b.read_string(32767)?,
            }),
            0x46 => {
                self.set_threshold(b.read_var_int()?);
                Ok(vec![])
            }
            // `S45PacketTitle`: 1.7.10 has no title, so the title and the
            // subtitle go to chat, where messages like "/login" are seen.
            0x45 => {
                let action = b.read_var_int()?;
                let json = if (0..=1).contains(&action) {
                    b.read_string(32767)?
                } else {
                    b.set_read_pos(b.len());
                    return Ok(vec![]);
                };
                if json_text(&json).trim().is_empty() {
                    return Ok(vec![]);
                }
                one(ServerPacket::Chat { json })
            }
            // `S48PacketResourcePackSend`: servers that wait for the answer
            // hold the player in place until it comes. Answer as a 1.8
            // client that took the pack: accepted, then loaded.
            0x48 => {
                let _url = b.read_string(32767)?;
                let hash = b.read_string(40)?;
                for status in [3, 0] {
                    let mut r = PacketBuffer::new();
                    r.write_string(&hash)?;
                    r.write_var_int(status);
                    self.reply(0x19, r);
                }
                Ok(vec![])
            }
            // Server difficulty, combat event, camera, world border, tab
            // header/footer, entity NBT.
            0x41..=0x49 => {
                b.set_read_pos(b.len());
                Ok(vec![])
            }
            other => Err(bad(format!("unknown 1.8 packet {other:#x}"))),
        }
    }

    /// `S38PacketPlayerListItem` (1.8): rows keyed by UUID with an action.
    fn player_list(&self, b: &mut PacketBuffer) -> Result<Vec<ServerPacket>, PlayError> {
        let action = b.read_var_int()?;
        let n = b.read_var_int()?;
        let mut out = Vec::new();
        let mut st = self.state();
        let row = |name: &str, online: bool, ping: i16| ServerPacket::PlayerListItem {
            name: name.to_string(),
            online,
            ping,
        };
        for _ in 0..n.max(0) {
            let uuid = b.read_uuid()?;
            match action {
                0 => {
                    let name = b.read_string(16)?;
                    let np = b.read_var_int()?;
                    let mut properties = Vec::new();
                    for _ in 0..np.max(0) {
                        let pname = b.read_string(32767)?;
                        let value = b.read_string(32767)?;
                        let signature = if b.read_boolean()? {
                            b.read_string(32767)?
                        } else {
                            String::new()
                        };
                        properties.push((pname, value, signature));
                    }
                    let _gamemode = b.read_var_int()?;
                    let ping = b.read_var_int()?.clamp(0, i32::from(i16::MAX)) as i16;
                    let display = if b.read_boolean()? {
                        Some(json_text(&b.read_string(32767)?))
                    } else {
                        None
                    };
                    if let Some(old) = st.list.remove(&uuid) {
                        st.shown.remove(&old.shown);
                        out.push(row(&old.shown, false, 0));
                    }
                    let shown = display.unwrap_or_else(|| name.clone());
                    st.shown.insert(shown.clone());
                    out.push(row(&shown, true, ping));
                    st.list.insert(
                        uuid,
                        ListEntry {
                            name,
                            shown,
                            ping,
                            properties,
                        },
                    );
                }
                1 => {
                    let _gamemode = b.read_var_int()?;
                }
                2 => {
                    let ping = b.read_var_int()?.clamp(0, i32::from(i16::MAX)) as i16;
                    if let Some(e) = st.list.get_mut(&uuid) {
                        e.ping = ping;
                        out.push(row(&e.shown, true, ping));
                    }
                }
                3 => {
                    let display = if b.read_boolean()? {
                        Some(json_text(&b.read_string(32767)?))
                    } else {
                        None
                    };
                    let mut changed = None;
                    if let Some(e) = st.list.get_mut(&uuid) {
                        let shown = display.unwrap_or_else(|| e.name.clone());
                        if shown != e.shown {
                            changed = Some((
                                std::mem::replace(&mut e.shown, shown.clone()),
                                shown,
                                e.ping,
                            ));
                        }
                    }
                    if let Some((old, new, ping)) = changed {
                        st.shown.remove(&old);
                        st.shown.insert(new.clone());
                        out.push(row(&old, false, 0));
                        out.push(row(&new, true, ping));
                    }
                }
                4 => {
                    if let Some(old) = st.list.remove(&uuid) {
                        st.shown.remove(&old.shown);
                        out.push(row(&old.shown, false, 0));
                    }
                }
                other => return Err(bad(format!("player list action {other}"))),
            }
        }
        Ok(out)
    }

    /// Encode one packet the game sends as a 1.8 client writes it. `None`
    /// for one 1.8 has no use for.
    pub fn encode(&self, p: &ClientPacket) -> Result<Option<(i32, PacketBuffer)>, PlayError> {
        let out = self.encode_inner(p);
        if !matches!(p, ClientPacket::KeepAlive { .. } | ClientPacket::Player { on_ground: true }) {
            self.note(|| match &out {
                Ok(Some((id, _))) => format!("-> {id:#04x} {p:?}"),
                Ok(None) => format!("-> (dropped) {p:?}"),
                Err(e) => format!("-> ERROR {e} {p:?}"),
            });
        }
        out
    }

    fn encode_inner(&self, p: &ClientPacket) -> Result<Option<(i32, PacketBuffer)>, PlayError> {
        let mut b = PacketBuffer::new();
        let id = match p {
            ClientPacket::KeepAlive { id } => {
                b.write_var_int(*id);
                0x00
            }
            ClientPacket::Chat { message } => {
                let cut: String = message.chars().take(100).collect();
                b.write_string(&cut)?;
                0x01
            }
            ClientPacket::UseEntity { target_id, attack } => {
                b.write_var_int(*target_id);
                b.write_var_int(i32::from(*attack));
                0x02
            }
            ClientPacket::Player { on_ground } => {
                b.write_boolean(*on_ground);
                0x03
            }
            ClientPacket::PlayerPosition {
                x, y, z, on_ground, ..
            } => {
                self.state().pos = (*x, *y, *z);
                b.write_double(*x);
                b.write_double(*y);
                b.write_double(*z);
                b.write_boolean(*on_ground);
                0x04
            }
            ClientPacket::PlayerLook {
                yaw,
                pitch,
                on_ground,
            } => {
                self.state().look = (*yaw, *pitch);
                b.write_float(*yaw);
                b.write_float(*pitch);
                b.write_boolean(*on_ground);
                0x05
            }
            ClientPacket::PlayerPosLook {
                x,
                y,
                stance,
                z,
                yaw,
                pitch,
                on_ground,
            } => {
                self.state().look = (*yaw, *pitch);
                if *y == -999.0 && *stance == -999.0 {
                    // Riding: 1.8 sends only the look (and the input).
                    b.write_float(*yaw);
                    b.write_float(*pitch);
                    b.write_boolean(*on_ground);
                    0x05
                } else {
                    self.state().pos = (*x, *y, *z);
                    b.write_double(*x);
                    b.write_double(*y);
                    b.write_double(*z);
                    b.write_float(*yaw);
                    b.write_float(*pitch);
                    b.write_boolean(*on_ground);
                    0x06
                }
            }
            ClientPacket::PlayerDigging {
                status,
                x,
                y,
                z,
                face,
            } => {
                write_ubyte(&mut b, *status);
                write_position(&mut b, *x, *y, *z);
                write_ubyte(&mut b, *face);
                0x07
            }
            ClientPacket::PlayerBlockPlacement {
                x,
                y,
                z,
                direction,
                item,
                hit_x,
                hit_y,
                hit_z,
            } => {
                if *direction == 255 {
                    write_position(&mut b, -1, -1, -1);
                } else {
                    write_position(&mut b, *x, *y, *z);
                }
                write_ubyte(&mut b, *direction);
                write_slot(&mut b, item.as_ref())?;
                for h in [hit_x, hit_y, hit_z] {
                    b.write_byte((h * 16.0) as i32 as i8);
                }
                0x08
            }
            ClientPacket::HeldItemChange { slot } => {
                b.write_short(*slot);
                0x09
            }
            ClientPacket::Animation { .. } => 0x0A,
            ClientPacket::EntityAction {
                entity_id,
                action,
                jump_boost,
            } => {
                b.write_var_int(*entity_id);
                write_ubyte(&mut b, action.saturating_sub(1));
                b.write_var_int(*jump_boost);
                0x0B
            }
            ClientPacket::Input {
                strafe,
                forward,
                jump,
                sneak,
            } => {
                b.write_float(*strafe);
                b.write_float(*forward);
                write_ubyte(&mut b, u8::from(*jump) | (u8::from(*sneak) << 1));
                0x0C
            }
            ClientPacket::CloseWindow { window_id } => {
                write_ubyte(&mut b, *window_id);
                0x0D
            }
            ClientPacket::ClickWindow {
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
                0x0E
            }
            ClientPacket::ConfirmTransaction {
                window_id,
                action,
                accepted,
            } => {
                write_ubyte(&mut b, *window_id);
                b.write_short(*action);
                b.write_boolean(*accepted);
                0x0F
            }
            ClientPacket::CreativeInventoryAction { slot, item } => {
                b.write_short(*slot);
                write_slot(&mut b, item.as_ref())?;
                0x10
            }
            ClientPacket::EnchantItem {
                window_id,
                enchantment,
            } => {
                write_ubyte(&mut b, *window_id);
                write_ubyte(&mut b, *enchantment);
                0x11
            }
            ClientPacket::UpdateSign { x, y, z, lines } => {
                write_position(&mut b, *x, *y, *z);
                for line in lines {
                    b.write_string(&text_json(line))?;
                }
                0x12
            }
            ClientPacket::PlayerAbilities {
                invulnerable,
                flying,
                allow_flying,
                creative,
                fly_speed,
                walk_speed,
            } => {
                let flags = u8::from(*invulnerable)
                    | (u8::from(*flying) << 1)
                    | (u8::from(*allow_flying) << 2)
                    | (u8::from(*creative) << 3);
                write_ubyte(&mut b, flags);
                b.write_float(*fly_speed);
                b.write_float(*walk_speed);
                0x13
            }
            ClientPacket::TabComplete { text } => {
                b.write_string(text)?;
                b.write_boolean(false);
                0x14
            }
            ClientPacket::ClientSettings {
                locale,
                view_distance,
                chat_visibility,
                chat_colors,
                show_cape,
                ..
            } => {
                b.write_string(locale)?;
                write_ubyte(&mut b, *view_distance);
                write_ubyte(&mut b, *chat_visibility);
                b.write_boolean(*chat_colors);
                // Every skin layer, the cape as the setting says.
                write_ubyte(&mut b, 0x7E | u8::from(*show_cape));
                0x15
            }
            ClientPacket::ClientStatus { action } => {
                b.write_var_int(i32::from(*action));
                0x16
            }
            ClientPacket::CustomPayload { channel, data } => {
                b.write_string(channel)?;
                if string_channel(channel) {
                    // 1.7.10 sends these as bare bytes, 1.8 as a string with
                    // its VarInt length (a server would read "vanilla"'s
                    // `v` as a length of 118).
                    b.write_var_int(data.len() as i32);
                }
                b.write_bytes(data);
                0x17
            }
        };
        Ok(Some((id, b)))
    }
}

/// 1.8 metadata: as 1.7.10's, plus type 7 (three floats, a rotation),
/// which is `None` here. Slots are 1.8 slots.
fn read_metadata(b: &mut PacketBuffer) -> Result<Vec<(u8, Option<MetaValue>)>, PlayError> {
    let mut list = Vec::new();
    loop {
        let header = b.read_byte()?;
        if header == 127 {
            return Ok(list);
        }
        let header = header as u8;
        let index = header & 31;
        let value = match header >> 5 {
            0 => Some(MetaValue::Byte(b.read_byte()?)),
            1 => Some(MetaValue::Short(b.read_short()?)),
            2 => Some(MetaValue::Int(b.read_int()?)),
            3 => Some(MetaValue::Float(b.read_float()?)),
            4 => Some(MetaValue::String(b.read_string(32767)?)),
            5 => Some(MetaValue::Slot(read_slot(b)?)),
            6 => Some(MetaValue::Coords(
                b.read_int()?,
                b.read_int()?,
                b.read_int()?,
            )),
            7 => {
                b.read_float()?;
                b.read_float()?;
                b.read_float()?;
                None
            }
            _ => unreachable!(),
        };
        list.push((index, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip() {
        for (x, y, z) in [
            (0, 0, 0),
            (-1, -1, -1),
            (123, 64, -456),
            (-30_000_000, 255, 29_999_999),
        ] {
            assert_eq!(unpack_position(pack_position(x, y, z)), (x, y, z));
        }
    }

    #[test]
    fn compressed_frames_round_trip() {
        for threshold in [-1, 0, 256] {
            let mut payload = PacketBuffer::new();
            payload.write_bytes(&vec![7u8; 1000]);
            let mut wire = Vec::new();
            write_frame(&mut wire, 0x21, &payload, threshold).unwrap();
            let (id, b) = read_frame(&mut io::Cursor::new(wire), threshold).unwrap();
            assert_eq!(id, 0x21);
            assert_eq!(b.remaining(), 1000);
        }
    }

    #[test]
    fn a_chunk_becomes_the_1_7_layout() {
        // One section of stone (1:0) with a sea lantern at index 1, full
        // light, sky light, biome 4.
        let mut data = Vec::new();
        for i in 0..4096u16 {
            let state: u16 = if i == 1 { 169 << 4 } else { (1 << 4) | 3 };
            data.extend_from_slice(&state.to_le_bytes());
        }
        data.extend(std::iter::repeat_n(0xFFu8, 4096));
        data.extend(std::iter::repeat_n(4u8, 256));
        let mut b = PacketBuffer::new();
        b.write_int(2);
        b.write_int(-3);
        b.write_boolean(true);
        b.write_short(1);
        b.write_var_int(data.len() as i32);
        b.write_bytes(&data);
        let t = Translator::new();
        let p = t.decode(0x21, b).unwrap();
        let [ServerPacket::ChunkData(c)] = &p[..] else {
            panic!("{p:?}")
        };
        assert_eq!((c.x, c.z, c.primary), (2, -3, 1));
        assert_eq!(c.data.len(), 12288 + 256);
        assert_eq!(c.data[0], 1);
        assert_eq!(c.data[1], 89);
        // Granite (meta 3) became plain stone.
        assert_eq!(c.data[4096], 0);
        assert_eq!(c.data[4096 + 2048], 0xFF);
        // Biomes straight after the light, as `fillChunk` reads them.
        assert_eq!(c.data[10240], 4);
    }

    #[test]
    fn spawned_players_take_their_name_from_the_list() {
        let t = Translator::new();
        let uuid = Uuid::from_u128(0x1234);
        let mut b = PacketBuffer::new();
        b.write_var_int(0);
        b.write_var_int(1);
        b.write_uuid(&uuid);
        b.write_string("Steve").unwrap();
        b.write_var_int(0);
        b.write_var_int(0);
        b.write_var_int(42);
        b.write_boolean(false);
        let rows = t.decode(0x38, b).unwrap();
        assert_eq!(
            rows,
            vec![ServerPacket::PlayerListItem {
                name: "Steve".into(),
                online: true,
                ping: 42
            }]
        );
        let mut b = PacketBuffer::new();
        b.write_var_int(7);
        b.write_uuid(&uuid);
        for v in [32, 64 * 32, 0] {
            b.write_int(v);
        }
        b.write_byte(0);
        b.write_byte(0);
        b.write_short(0);
        b.write_byte(127);
        let p = t.decode(0x0C, b).unwrap();
        let [
            ServerPacket::SpawnPlayer {
                name, entity_id, ..
            },
        ] = &p[..]
        else {
            panic!("{p:?}")
        };
        assert_eq!((name.as_str(), *entity_id), ("Steve", 7));
    }

    #[test]
    fn relative_teleports_add_to_the_last_position() {
        let t = Translator::new();
        t.encode(&ClientPacket::PlayerPosition {
            x: 10.0,
            y: 64.0,
            stance: 65.62,
            z: -5.0,
            on_ground: true,
        })
        .unwrap();
        let mut b = PacketBuffer::new();
        for v in [1.0, 0.0, 2.0] {
            b.write_double(v);
        }
        b.write_float(0.0);
        b.write_float(0.0);
        b.write_byte(0x07);
        let p = t.decode(0x08, b).unwrap();
        let [ServerPacket::PlayerPosLook { x, y, z, .. }] = p[..] else {
            panic!("{p:?}")
        };
        assert_eq!((x, z), (11.0, -3.0));
        assert_eq!(y - f64::from(1.62f32), 64.0);
    }

    #[test]
    fn client_packets_take_the_1_8_layout() {
        let t = Translator::new();
        let (id, b) = t
            .encode(&ClientPacket::PlayerDigging {
                status: 0,
                x: 1,
                y: 2,
                z: 3,
                face: 1,
            })
            .unwrap()
            .unwrap();
        assert_eq!((id, b.len()), (0x07, 10));
        let (id, b) = t
            .encode(&ClientPacket::Animation {
                entity_id: 5,
                kind: 1,
            })
            .unwrap()
            .unwrap();
        assert_eq!((id, b.len()), (0x0A, 0));
        let (id, mut b) = t
            .encode(&ClientPacket::EntityAction {
                entity_id: 5,
                action: 4,
                jump_boost: 0,
            })
            .unwrap()
            .unwrap();
        assert_eq!(id, 0x0B);
        b.read_var_int().unwrap();
        assert_eq!(b.read_byte().unwrap(), 3);
    }

    #[test]
    fn the_brand_goes_out_as_a_1_8_string() {
        let t = Translator::new();
        let (id, mut b) = t
            .encode(&ClientPacket::CustomPayload {
                channel: "MC|Brand".into(),
                data: b"vanilla".to_vec(),
            })
            .unwrap()
            .unwrap();
        assert_eq!(id, 0x17);
        assert_eq!(b.read_string(20).unwrap(), "MC|Brand");
        assert_eq!(b.read_string(100).unwrap(), "vanilla");
        assert_eq!(b.remaining(), 0);
    }

    #[test]
    fn armor_stands_become_invisible_name_holders() {
        let t = Translator::new();
        let mut b = PacketBuffer::new();
        b.write_var_int(9);
        b.write_byte(78);
        for v in [0, 0, 0] {
            b.write_int(v);
        }
        b.write_byte(0);
        b.write_byte(0);
        b.write_int(0);
        let p = t.decode(0x0E, b).unwrap();
        assert!(matches!(p[..], [ServerPacket::SpawnMob { kind: 30, .. }]));
        let mut b = PacketBuffer::new();
        b.write_var_int(9);
        b.write_byte((4 << 5) | 2);
        b.write_string("§aHello").unwrap();
        b.write_byte(3);
        b.write_byte(1);
        b.write_byte((7 << 5) | 11);
        for _ in 0..3 {
            b.write_float(0.0);
        }
        b.write_byte(127);
        let p = t.decode(0x1C, b).unwrap();
        let [ServerPacket::EntityMetadata { metadata, .. }] = &p[..] else {
            panic!("{p:?}")
        };
        assert_eq!(
            metadata,
            &vec![
                WatchedObject {
                    index: 10,
                    value: MetaValue::String("§aHello".into())
                },
                WatchedObject {
                    index: 11,
                    value: MetaValue::Byte(1)
                },
            ]
        );
    }

    #[test]
    fn resource_packs_are_answered_and_titles_shown() {
        let t = Translator::new();
        let mut b = PacketBuffer::new();
        b.write_string("http://pack").unwrap();
        b.write_string("abc").unwrap();
        assert!(t.decode(0x48, b).unwrap().is_empty());
        let replies = t.take_replies();
        assert_eq!(replies.len(), 2);
        let mut r = replies[0].1.clone();
        assert_eq!(replies[0].0, 0x19);
        assert_eq!(r.read_string(40).unwrap(), "abc");
        assert_eq!(r.read_var_int().unwrap(), 3);
        assert!(t.take_replies().is_empty());

        let mut b = PacketBuffer::new();
        b.write_var_int(0);
        b.write_string("{\"text\":\"/login\"}").unwrap();
        let p = t.decode(0x45, b).unwrap();
        assert!(matches!(p[..], [ServerPacket::Chat { .. }]));
    }

    #[test]
    fn an_empty_full_column_unloads_the_chunk() {
        let t = Translator::new();
        let mut b = PacketBuffer::new();
        b.write_int(3);
        b.write_int(-4);
        b.write_boolean(true);
        b.write_short(0);
        b.write_var_int(0);
        let p = t.decode(0x21, b).unwrap();
        let [ServerPacket::ChunkData(ref c)] = p[..] else {
            panic!("{p:?}")
        };
        assert!(c.is_unload());
    }
}
