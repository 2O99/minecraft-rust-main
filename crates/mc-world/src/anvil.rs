//! Port of `net.minecraft.world.chunk.storage.AnvilChunkLoader`.
//!
//! Converts between [`Chunk`] and the Anvil chunk NBT layout:
//!
//! ```text
//! root
//! └─ Level
//!    ├─ V: byte = 1            ├─ Sections: list<compound>
//!    ├─ xPos, zPos: int        │   ├─ Y: byte
//!    ├─ LastUpdate: long       │   ├─ Blocks: byte[4096]
//!    ├─ HeightMap: int[256]    │   ├─ Add: byte[2048]  (optional)
//!    ├─ TerrainPopulated: byte │   ├─ Data, BlockLight, SkyLight: byte[2048]
//!    ├─ LightPopulated: byte   ├─ Biomes: byte[256]
//!    ├─ InhabitedTime: long    ├─ Entities, TileEntities: list<compound>
//!    └─ TileTicks: list<compound> (optional)
//! ```
//!
//! Saves are written as vanilla writes them, through `ThreadedFileIOBase`:
//! the caller builds a chunk's NBT and queues it, and a writer thread
//! compresses it and stores it in its region file. Queued chunks are read
//! back from the queue until they are on disk.

use crate::chunk::{Chunk, SECTIONS};
use crate::error::{WorldError, WorldResult};
use crate::nibble::NibbleArray;
use crate::region::{RegionFileCache, compress_chunk_nbt};
use crate::section::{BlockProperties, ExtendedBlockStorage};
use mc_nbt::{NbtCompound, NbtList, NbtTag};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const TAG_BYTE_ARRAY: u8 = 7;
const TAG_LIST: u8 = 9;
const TAG_COMPOUND: u8 = 10;

fn has_type(c: &NbtCompound, key: &str, ty: u8) -> bool {
    c.get(key).map(|t| t.type_id() == ty).unwrap_or(false)
}

/// `getTagList(key, 10)` — compounds of a list, or nothing if the list is
/// missing or of another element type (vanilla returns an empty list then).
fn compound_list<'a>(
    c: &'a NbtCompound,
    key: &str,
) -> impl Iterator<Item = &'a NbtCompound> + use<'a> {
    c.get_list(key)
        .filter(|l| l.element_type() == TAG_COMPOUND || l.is_empty())
        .into_iter()
        .flat_map(|l| l.iter())
        .filter_map(|t| t.as_compound())
}

fn byte_array(c: &NbtCompound, x: i32, z: i32, key: &'static str) -> WorldResult<Vec<u8>> {
    c.get_byte_array(key)
        .map(|b| b.to_vec())
        .ok_or(WorldError::MissingTag { x, z, tag: key })
}

fn list_of(items: impl IntoIterator<Item = NbtCompound>) -> NbtList {
    let mut l = NbtList::new();
    for c in items {
        l.push(NbtTag::Compound(c))
            .expect("homogeneous compound list");
    }
    l
}

/// `writeChunkToNBT` — the `Level` compound for a chunk.
pub fn write_chunk_to_nbt(chunk: &Chunk, total_world_time: i64) -> NbtCompound {
    let mut level = NbtCompound::new();
    level.put_byte("V", 1);
    level.put_int("xPos", chunk.x);
    level.put_int("zPos", chunk.z);
    level.put_long("LastUpdate", total_world_time);
    level.put_int_array("HeightMap", chunk.height_map.to_vec());
    level.put_bool("TerrainPopulated", chunk.is_terrain_populated);
    level.put_bool("LightPopulated", chunk.is_light_populated);
    level.put_long("InhabitedTime", chunk.inhabited_time);

    let mut sections = NbtList::new();
    for s in chunk.sections().iter().flatten() {
        let mut t = NbtCompound::new();
        t.put_byte("Y", ((s.y_location() >> 4) & 255) as i8);
        t.put_byte_array("Blocks", s.block_lsb_array().to_vec());
        if let Some(msb) = s.block_msb_array() {
            t.put_byte_array("Add", msb.as_bytes().to_vec());
        }
        t.put_byte_array("Data", s.metadata_array().as_bytes().to_vec());
        t.put_byte_array("BlockLight", s.block_light_array().as_bytes().to_vec());
        match (chunk.has_sky(), s.sky_light_array()) {
            (true, Some(sky)) => t.put_byte_array("SkyLight", sky.as_bytes().to_vec()),
            _ => t.put_byte_array("SkyLight", vec![0; s.block_light_array().as_bytes().len()]),
        }
        sections.push(NbtTag::Compound(t)).expect("compound list");
    }
    level.put_list("Sections", sections);
    level.put_byte_array("Biomes", chunk.biomes().to_vec());
    level.put_list("Entities", list_of(chunk.entities.iter().cloned()));
    level.put_list(
        "TileEntities",
        list_of(chunk.tile_entities.values().cloned()),
    );
    if !chunk.tile_ticks.is_empty() {
        level.put_list("TileTicks", list_of(chunk.tile_ticks.iter().cloned()));
    }
    level
}

/// `readChunkFromNBT` — build a chunk from a `Level` compound.
pub fn read_chunk_from_nbt<P: BlockProperties>(
    level: &NbtCompound,
    has_sky: bool,
    props: &P,
) -> WorldResult<Chunk> {
    let x = level.get_int("xPos").unwrap_or(0);
    let z = level.get_int("zPos").unwrap_or(0);
    let mut chunk = Chunk::new(x, z, has_sky);

    let mut height_ok = false;
    if let Some(h) = level.get_int_array("HeightMap")
        && h.len() == 256
    {
        chunk.height_map.copy_from_slice(h);
        height_ok = true;
    }
    chunk.is_terrain_populated = level.get_bool("TerrainPopulated").unwrap_or(false);
    chunk.is_light_populated = level.get_bool("LightPopulated").unwrap_or(false);
    chunk.inhabited_time = level.get_long("InhabitedTime").unwrap_or(0);

    for t in compound_list(level, "Sections") {
        let y = t.get_byte("Y").unwrap_or(0) as i32;
        if !(0..SECTIONS as i32).contains(&y) {
            // Vanilla would throw ArrayIndexOutOfBounds; reject the chunk.
            return Err(WorldError::BadSectionIndex(y));
        }
        let mut s = ExtendedBlockStorage::new(y << 4, has_sky);
        s.set_block_lsb_array(byte_array(t, x, z, "Blocks")?)?;
        if has_type(t, "Add", TAG_BYTE_ARRAY) {
            s.set_block_msb_array(Some(NibbleArray::from_bytes(
                byte_array(t, x, z, "Add")?,
                4,
            )))?;
        }
        s.set_metadata_array(NibbleArray::from_bytes(byte_array(t, x, z, "Data")?, 4))?;
        s.set_block_light_array(NibbleArray::from_bytes(
            byte_array(t, x, z, "BlockLight")?,
            4,
        ))?;
        if has_sky {
            s.set_sky_light_array(NibbleArray::from_bytes(byte_array(t, x, z, "SkyLight")?, 4))?;
        }
        s.remove_invalid_blocks(props);
        chunk.set_section(y as usize, Some(s))?;
    }

    if has_type(level, "Biomes", TAG_BYTE_ARRAY) {
        let b = level.get_byte_array("Biomes").unwrap_or_default();
        if b.len() == 256 {
            let mut arr = [0u8; 256];
            arr.copy_from_slice(b);
            chunk.set_biomes(arr);
        }
    }

    chunk.entities = compound_list(level, "Entities").cloned().collect();
    chunk.has_entities = !chunk.entities.is_empty();

    for te in compound_list(level, "TileEntities") {
        let pos = (
            te.get_int("x").unwrap_or(0),
            te.get_int("y").unwrap_or(0),
            te.get_int("z").unwrap_or(0),
        );
        chunk.tile_entities.insert(pos, te.clone());
    }

    if has_type(level, "TileTicks", TAG_LIST) {
        chunk.tile_ticks = compound_list(level, "TileTicks").cloned().collect();
    }

    if !height_ok {
        // A missing or malformed height map would crash vanilla on first
        // use; recompute it instead.
        chunk.generate_height_map(props);
    }
    chunk.is_modified = false;
    Ok(chunk)
}

/// Why a stored chunk was skipped (vanilla logs these and returns `null`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    MissingLevel,
    MissingSections,
}

/// Outcome of loading a chunk.
#[derive(Debug)]
pub enum LoadedChunk {
    Loaded(Chunk),
    /// Stored at a different location than its region slot — vanilla
    /// relocates it and logs an error. The chunk is already relocated.
    Relocated {
        chunk: Chunk,
        stored_x: i32,
        stored_z: i32,
    },
    Skipped(SkipReason),
}

/// A chunk waiting to be written: its position and root compound.
type Pending = ((i32, i32), Arc<NbtCompound>);

/// What a loader shares with its writer thread (`AnvilChunkLoader`'s
/// `syncLockObject`, and the region files).
#[derive(Debug)]
struct Shared {
    cache: RegionFileCache,
    /// `chunksToRemove`: chunks queued to be written, oldest first.
    queue: VecDeque<Pending>,
    /// The chunk the writer is compressing and storing. Vanilla drops a
    /// chunk from the pending list before writing it, so a read meanwhile
    /// finds the old copy on disk; here it stays readable until stored.
    writing: Option<Pending>,
    /// The loader is going: write what is queued, then stop.
    closing: bool,
}

impl Shared {
    /// The newest copy of `pos` not yet on disk.
    fn pending(&self, pos: (i32, i32)) -> Option<Arc<NbtCompound>> {
        self.queue
            .iter()
            .rev()
            .chain(self.writing.iter())
            .find(|(p, _)| *p == pos)
            .map(|(_, nbt)| Arc::clone(nbt))
    }

    fn idle(&self) -> bool {
        self.queue.is_empty() && self.writing.is_none()
    }
}

#[derive(Debug)]
struct Io {
    shared: Mutex<Shared>,
    /// Signalled when a chunk is queued or stored, and on closing.
    changed: Condvar,
}

impl Io {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `ThreadedFileIOBase`'s thread for one loader: writes the queued chunks
/// in order, until the loader is closing and the queue is empty.
fn write_queued(io: &Io, dir: &Path) {
    let mut s = io.lock();
    loop {
        if let Some(next) = s.queue.pop_front() {
            s.writing = Some(next.clone());
            drop(s);
            let ((cx, cz), nbt) = next;
            let compressed = compress_chunk_nbt(&nbt);
            s = io.lock();
            let stored =
                compressed.and_then(|data| s.cache.write_chunk_compressed(dir, cx, cz, &data));
            if let Err(e) = stored {
                // `writeNextIO` prints the exception and goes on.
                eprintln!("couldn't save chunk {cx},{cz}: {e}");
            }
            s.writing = None;
            io.changed.notify_all();
        } else if s.closing {
            return;
        } else {
            s = io.changed.wait(s).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Port of `AnvilChunkLoader`.
#[derive(Debug)]
pub struct AnvilChunkLoader {
    dir: PathBuf,
    has_sky: bool,
    read_only: bool,
    io: Arc<Io>,
    /// The writer thread, started by the first save.
    writer: Option<std::thread::JoinHandle<()>>,
}

impl AnvilChunkLoader {
    /// `dir` is the dimension's save directory (the one containing
    /// `region/`). `has_sky` is `!provider.hasNoSky`.
    pub fn new(dir: impl AsRef<Path>, has_sky: bool) -> Self {
        Self::with_cache(dir, has_sky, RegionFileCache::new(), false)
    }

    /// A loader that never writes: region files are opened read-only and
    /// [`Self::save_chunk`] fails with [`WorldError::ReadOnly`].
    pub fn open_read_only(dir: impl AsRef<Path>, has_sky: bool) -> Self {
        Self::with_cache(dir, has_sky, RegionFileCache::read_only(), true)
    }

    fn with_cache(
        dir: impl AsRef<Path>,
        has_sky: bool,
        cache: RegionFileCache,
        read_only: bool,
    ) -> Self {
        Self {
            dir: dir.as_ref().to_path_buf(),
            has_sky,
            read_only,
            io: Arc::new(Io {
                shared: Mutex::new(Shared {
                    cache,
                    queue: VecDeque::new(),
                    writing: None,
                    closing: false,
                }),
                changed: Condvar::new(),
            }),
            writer: None,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// `loadChunk` + `checkedReadChunkFromNBT`. `Ok(None)` when the chunk
    /// was never saved. A chunk still waiting to be written is read from
    /// the queue.
    pub fn load_chunk<P: BlockProperties>(
        &mut self,
        cx: i32,
        cz: i32,
        props: &P,
    ) -> WorldResult<Option<LoadedChunk>> {
        let root = {
            let mut s = self.io.lock();
            match s.pending((cx, cz)) {
                Some(nbt) => Some(NbtCompound::clone(&nbt)),
                None => s.cache.read_chunk_nbt(&self.dir, cx, cz)?,
            }
        };
        let Some(root) = root else {
            return Ok(None);
        };
        Ok(Some(self.checked_read(cx, cz, root, props)?))
    }

    /// Whether the save holds chunk `(cx, cz)`, or will once the queue is
    /// written. A region file that can't be opened counts as holding it, so
    /// nothing is generated in its place.
    pub fn is_chunk_saved(&mut self, cx: i32, cz: i32) -> bool {
        let mut s = self.io.lock();
        s.pending((cx, cz)).is_some() || s.cache.is_chunk_saved(&self.dir, cx, cz).unwrap_or(true)
    }

    fn checked_read<P: BlockProperties>(
        &self,
        cx: i32,
        cz: i32,
        root: NbtCompound,
        props: &P,
    ) -> WorldResult<LoadedChunk> {
        let Some(level) = root
            .get_compound("Level")
            .filter(|_| has_type(&root, "Level", TAG_COMPOUND))
        else {
            return Ok(LoadedChunk::Skipped(SkipReason::MissingLevel));
        };
        if !has_type(level, "Sections", TAG_LIST) {
            return Ok(LoadedChunk::Skipped(SkipReason::MissingSections));
        }
        let chunk = read_chunk_from_nbt(level, self.has_sky, props)?;
        if chunk.is_at_location(cx, cz) {
            return Ok(LoadedChunk::Loaded(chunk));
        }
        // Vanilla writes the corrected position into the *root* compound
        // (not `Level`) and re-reads `Level`, so the re-read chunk still has
        // the stored coordinates. That is a vanilla bug; this port relocates
        // the chunk properly.
        let (stored_x, stored_z) = (chunk.x, chunk.z);
        let mut level = level.clone();
        level.put_int("xPos", cx);
        level.put_int("zPos", cz);
        let chunk = read_chunk_from_nbt(&level, self.has_sky, props)?;
        Ok(LoadedChunk::Relocated {
            chunk,
            stored_x,
            stored_z,
        })
    }

    /// `saveChunk`: the chunk's NBT is built here and queued for the
    /// writer thread.
    pub fn save_chunk(&mut self, chunk: &mut Chunk, total_world_time: i64) -> WorldResult<()> {
        if self.read_only {
            return Err(WorldError::ReadOnly);
        }
        let mut root = NbtCompound::new();
        root.put_compound("Level", write_chunk_to_nbt(chunk, total_world_time));
        self.queue((chunk.x, chunk.z), root);
        chunk.has_entities = !chunk.entities.is_empty();
        chunk.last_save_time = total_world_time;
        chunk.is_modified = false;
        Ok(())
    }

    /// `addChunkToPending`: a chunk already queued is replaced where it
    /// stands, otherwise it joins the end of the queue.
    fn queue(&mut self, pos: (i32, i32), root: NbtCompound) {
        let root = Arc::new(root);
        {
            let mut s = self.io.lock();
            match s.queue.iter_mut().find(|(p, _)| *p == pos) {
                Some(queued) => queued.1 = root,
                None => s.queue.push_back((pos, root)),
            }
        }
        self.io.changed.notify_all();
        if self.writer.is_none() {
            let io = Arc::clone(&self.io);
            let dir = self.dir.clone();
            self.writer = std::thread::Builder::new()
                .name("chunk-io".into())
                .spawn(move || write_queued(&io, &dir))
                .ok();
        }
        if self.writer.is_none() {
            // No thread to be had: write here.
            write_here(&self.io, &self.dir);
        }
    }

    /// `ThreadedFileIOBase.waitForFinish`: wait until every queued chunk is
    /// on disk.
    pub fn wait_for_writes(&mut self) {
        let mut s = self.io.lock();
        while !s.idle() {
            if self.writer.as_ref().is_none_or(|w| w.is_finished()) {
                // The writer is gone: write what's left here.
                drop(s);
                write_here(&self.io, &self.dir);
                s = self.io.lock();
                continue;
            }
            s = self
                .io
                .changed
                .wait_timeout(s, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// `saveExtraData`: wait for the writes, then
    /// `RegionFileCache.clearRegionFileReferences`.
    pub fn flush(&mut self) {
        self.wait_for_writes();
        self.io.lock().cache.clear();
    }
}

/// Write everything queued on the calling thread.
fn write_here(io: &Io, dir: &Path) {
    let closing = std::mem::replace(&mut io.lock().closing, true);
    write_queued(io, dir);
    io.lock().closing = closing;
}

impl Drop for AnvilChunkLoader {
    /// Everything queued is written before the loader goes, as the server
    /// waits for `ThreadedFileIOBase` when it stops.
    fn drop(&mut self) {
        self.io.lock().closing = true;
        self.io.changed.notify_all();
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
        // Left over only if the writer stopped early.
        write_queued(&self.io, &self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::section::DefaultBlockProperties;

    fn temp_dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("mc-world-anvil-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample() -> Chunk {
        let p = DefaultBlockProperties;
        let mut c = Chunk::new(-3, 7, true);
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..5 {
                    c.set_block(x, y, z, 1, 0, &p);
                }
            }
        }
        c.set_block(2, 60, 3, 1000, 9, &p);
        c.set_biome(0, 0, 21);
        c.generate_skylight_map(&p);
        c.is_terrain_populated = true;
        c.inhabited_time = 1234;
        let mut e = NbtCompound::new();
        e.put_string("id", "Pig");
        c.entities.push(e);
        let mut te = NbtCompound::new();
        te.put_string("id", "Chest");
        te.put_int("x", -46);
        te.put_int("y", 4);
        te.put_int("z", 115);
        c.tile_entities.insert((-46, 4, 115), te);
        c
    }

    #[test]
    fn nbt_roundtrip_preserves_everything() {
        let c = sample();
        let level = write_chunk_to_nbt(&c, 99);
        assert_eq!(level.get_byte("V"), Some(1));
        assert_eq!(level.get_long("LastUpdate"), Some(99));
        let back = read_chunk_from_nbt(&level, true, &DefaultBlockProperties).unwrap();
        assert_eq!((back.x, back.z), (-3, 7));
        assert_eq!(back.block(2, 60, 3), 1000);
        assert_eq!(back.metadata(2, 60, 3), 9);
        assert_eq!(back.block(15, 4, 15), 1);
        assert_eq!(back.biome(0, 0), 21);
        assert_eq!(back.height_map, c.height_map);
        assert!(back.is_terrain_populated);
        assert_eq!(back.inhabited_time, 1234);
        assert_eq!(back.entities.len(), 1);
        assert!(back.has_entities);
        assert!(back.tile_entities.contains_key(&(-46, 4, 115)));
        for i in 0..16 {
            assert_eq!(back.section(i).is_some(), c.section(i).is_some());
            if let (Some(a), Some(b)) = (back.section(i), c.section(i)) {
                assert_eq!(a.sky_light_array(), b.sky_light_array());
                assert_eq!(a.block_ref_count(), b.block_ref_count());
            }
        }
        // Re-serialising gives an identical compound.
        assert_eq!(write_chunk_to_nbt(&back, 99), level);
    }

    #[test]
    fn nether_sections_write_zero_skylight() {
        let mut c = Chunk::new(0, 0, false);
        c.set_block(0, 0, 0, 1, 0, &DefaultBlockProperties);
        let level = write_chunk_to_nbt(&c, 0);
        let s = level
            .get_list("Sections")
            .unwrap()
            .get(0)
            .unwrap()
            .as_compound()
            .unwrap();
        assert_eq!(s.get_byte_array("SkyLight").unwrap(), &[0u8; 2048][..]);
        let back = read_chunk_from_nbt(&level, false, &DefaultBlockProperties).unwrap();
        assert!(back.section(0).unwrap().sky_light_array().is_none());
    }

    #[test]
    fn save_and_load_through_region_files() {
        let d = temp_dir("io");
        let mut loader = AnvilChunkLoader::new(&d, true);
        let mut c = sample();
        c.is_modified = true;
        loader.save_chunk(&mut c, 5).unwrap();
        assert!(!c.is_modified);
        loader.flush();
        assert!(d.join("region").join("r.-1.0.mca").exists());

        let mut loader = AnvilChunkLoader::new(&d, true);
        match loader.load_chunk(-3, 7, &DefaultBlockProperties).unwrap() {
            Some(LoadedChunk::Loaded(back)) => {
                assert_eq!(back.block(2, 60, 3), 1000);
                assert!(!back.is_modified);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(
            loader
                .load_chunk(0, 0, &DefaultBlockProperties)
                .unwrap()
                .is_none()
        );
    }

    /// A loader's queue and writer: chunks saved are readable at once,
    /// counted as saved, and all on disk for the next loader once this one
    /// is gone, the last save of a chunk winning.
    #[test]
    fn queued_saves_read_back_and_reach_the_disk() {
        let p = DefaultBlockProperties;
        let d = temp_dir("queue");
        let mut loader = AnvilChunkLoader::new(&d, true);
        for i in 0..64 {
            let mut c = Chunk::new(i % 8, i / 8, true);
            c.set_block(1, 1, 1, 1, 0, &p);
            c.set_block(2, 2, 2, 1 + i as u32 % 100, 0, &p);
            loader.save_chunk(&mut c, 1).unwrap();
            assert!(loader.is_chunk_saved(i % 8, i / 8));
            match loader.load_chunk(i % 8, i / 8, &p).unwrap() {
                Some(LoadedChunk::Loaded(back)) => {
                    assert_eq!(back.block(2, 2, 2), 1 + i as u32 % 100)
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        // Saved again: the second copy is the one kept.
        let mut c = Chunk::new(3, 3, true);
        c.set_block(5, 5, 5, 4, 0, &p);
        loader.save_chunk(&mut c, 2).unwrap();
        assert!(!loader.is_chunk_saved(100, 100));
        drop(loader);

        let mut loader = AnvilChunkLoader::open_read_only(&d, true);
        for i in 0..64 {
            let back = match loader.load_chunk(i % 8, i / 8, &p).unwrap() {
                Some(LoadedChunk::Loaded(back)) => back,
                other => panic!("unexpected {other:?}"),
            };
            if (i % 8, i / 8) == (3, 3) {
                assert_eq!(back.block(5, 5, 5), 4);
                assert_eq!(back.block(2, 2, 2), 0);
            } else {
                assert_eq!(back.block(2, 2, 2), 1 + i as u32 % 100);
            }
        }
        let mut c = Chunk::new(0, 0, true);
        assert!(matches!(
            loader.save_chunk(&mut c, 3),
            Err(WorldError::ReadOnly)
        ));
    }

    #[test]
    fn the_newest_queued_copy_is_the_one_read() {
        let old = Arc::new(NbtCompound::new());
        let mut new = NbtCompound::new();
        new.put_int("v", 2);
        let new = Arc::new(new);
        let mut s = Shared {
            cache: RegionFileCache::new(),
            queue: VecDeque::from([((1, 1), Arc::clone(&new))]),
            writing: Some(((1, 1), Arc::clone(&old))),
            closing: false,
        };
        assert!(Arc::ptr_eq(&s.pending((1, 1)).unwrap(), &new));
        assert!(s.pending((1, 2)).is_none());
        s.queue.clear();
        assert!(Arc::ptr_eq(&s.pending((1, 1)).unwrap(), &old));
        assert!(!s.idle());
    }

    #[test]
    fn checked_read_skips_and_relocates() {
        let loader = AnvilChunkLoader::new(temp_dir("checked"), true);
        let p = DefaultBlockProperties;
        let r = loader.checked_read(0, 0, NbtCompound::new(), &p).unwrap();
        assert!(matches!(r, LoadedChunk::Skipped(SkipReason::MissingLevel)));

        let mut root = NbtCompound::new();
        root.put_compound("Level", NbtCompound::new());
        let r = loader.checked_read(0, 0, root, &p).unwrap();
        assert!(matches!(
            r,
            LoadedChunk::Skipped(SkipReason::MissingSections)
        ));

        let mut root = NbtCompound::new();
        root.put_compound("Level", write_chunk_to_nbt(&sample(), 0));
        match loader.checked_read(1, 1, root, &p).unwrap() {
            LoadedChunk::Relocated {
                chunk,
                stored_x,
                stored_z,
            } => {
                assert_eq!((stored_x, stored_z), (-3, 7));
                assert_eq!((chunk.x, chunk.z), (1, 1));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn malformed_sections_are_errors_not_panics() {
        let mut level = write_chunk_to_nbt(&sample(), 0);
        let mut bad = NbtCompound::new();
        bad.put_byte("Y", 0);
        bad.put_byte_array("Blocks", vec![0; 10]);
        let mut l = NbtList::new();
        l.push(NbtTag::Compound(bad)).unwrap();
        level.put_list("Sections", l);
        assert!(read_chunk_from_nbt(&level, true, &DefaultBlockProperties).is_err());

        let mut bad = NbtCompound::new();
        bad.put_byte("Y", 16);
        let mut l = NbtList::new();
        l.push(NbtTag::Compound(bad)).unwrap();
        level.put_list("Sections", l);
        assert!(matches!(
            read_chunk_from_nbt(&level, true, &DefaultBlockProperties),
            Err(WorldError::BadSectionIndex(16))
        ));
    }

    #[test]
    fn missing_height_map_is_regenerated() {
        let mut level = write_chunk_to_nbt(&sample(), 0);
        level.remove("HeightMap");
        let back = read_chunk_from_nbt(&level, true, &DefaultBlockProperties).unwrap();
        assert_eq!(back.height_value(0, 0), 5);
        assert_eq!(back.height_value(2, 3), 61);
    }
}
