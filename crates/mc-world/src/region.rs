//! Port of `net.minecraft.world.chunk.storage.RegionFile` and `RegionFileCache`.
//!
//! An Anvil region file (`r.<rx>.<rz>.mca`) holds 32×32 chunks:
//!
//! ```text
//! 0x0000  1024 × u32 BE  location: (sector_offset << 8) | sector_count
//! 0x1000  1024 × u32 BE  last-write timestamp (seconds since the epoch)
//! 0x2000  4 KiB sectors  [u32 BE length][u8 compression][payload; length-1]
//! ```
//!
//! Compression 1 is gzip, 2 is zlib. Vanilla only ever *writes* zlib.
//!
//! # Deviations from vanilla (all deliberate)
//!
//! - Vanilla's constructor tries to pad a file whose length is not a
//!   multiple of 4096, but the file pointer is at offset 0 at that point, so
//!   it overwrites the start of the header instead of padding the end. This
//!   port pads the *end* of the file, which is what the code was meant to do.
//! - I/O errors are returned instead of being printed and swallowed.
//! - The sector-allocation algorithm, the `(len + 5) / 4096 + 1` sector count
//!   (which over-allocates by one sector at exact multiples) and the
//!   256-sector limit are transcribed exactly, so files written here are
//!   laid out byte-for-byte like vanilla's.

use crate::error::{WorldError, WorldResult};
use flate2::Compression;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::ZlibEncoder;
use mc_nbt::{NbtCompound, NbtSizeTracker};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const SECTOR_BYTES: usize = 4096;
const SECTOR_INTS: usize = 1024;

/// Compression byte for gzip payloads (read only).
pub const COMPRESSION_GZIP: u8 = 1;
/// Compression byte for zlib payloads (vanilla's write format).
pub const COMPRESSION_ZLIB: u8 = 2;

/// One open `.mca` file.
#[derive(Debug)]
pub struct RegionFile {
    path: PathBuf,
    file: File,
    offsets: Box<[u32; SECTOR_INTS]>,
    timestamps: Box<[u32; SECTOR_INTS]>,
    sector_free: Vec<bool>,
    /// `sizeDelta` — bytes appended since opening.
    size_delta: u64,
    read_only: bool,
}

fn out_of_bounds(x: i32, z: i32) -> bool {
    !(0..32).contains(&x) || !(0..32).contains(&z)
}

fn index(x: i32, z: i32) -> usize {
    (x + z * 32) as usize
}

fn now_seconds() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}

impl RegionFile {
    /// Open an existing region file without ever writing to it.
    ///
    /// Not in vanilla (which always opens `"rw"`). Used to view saves the
    /// client must not modify. A file shorter than the 8 KiB header is
    /// treated as empty; trailing partial sectors are ignored, not padded.
    pub fn open_read_only(path: impl AsRef<Path>) -> WorldResult<Self> {
        let path = path.as_ref().to_path_buf();
        let mut file = File::open(&path)?;
        let len = file.metadata()?.len();
        let mut offsets = Box::new([0u32; SECTOR_INTS]);
        let mut timestamps = Box::new([0u32; SECTOR_INTS]);
        let sector_count = (len / SECTOR_BYTES as u64) as usize;
        let mut sector_free = vec![true; sector_count.max(2)];
        sector_free[0] = false;
        sector_free[1] = false;
        if len >= (SECTOR_BYTES * 2) as u64 {
            let mut header = vec![0u8; SECTOR_BYTES * 2];
            file.read_exact(&mut header)?;
            Self::parse_header(&header, &mut offsets, &mut timestamps, &mut sector_free);
        }
        Ok(Self {
            path,
            file,
            offsets,
            timestamps,
            sector_free,
            size_delta: 0,
            read_only: true,
        })
    }

    fn parse_header(
        header: &[u8],
        offsets: &mut [u32; SECTOR_INTS],
        timestamps: &mut [u32; SECTOR_INTS],
        sector_free: &mut [bool],
    ) {
        for i in 0..SECTOR_INTS {
            let o = u32::from_be_bytes(header[i * 4..i * 4 + 4].try_into().unwrap());
            offsets[i] = o;
            let start = (o >> 8) as usize;
            let count = (o & 0xFF) as usize;
            if o != 0 && start + count <= sector_free.len() {
                for s in sector_free.iter_mut().skip(start).take(count) {
                    *s = false;
                }
            }
            let t = SECTOR_BYTES + i * 4;
            timestamps[i] = u32::from_be_bytes(header[t..t + 4].try_into().unwrap());
        }
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// `RegionFile(File)` — open or create a region file.
    pub fn open(path: impl AsRef<Path>) -> WorldResult<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;

        let mut size_delta = 0u64;
        let mut len = file.metadata()?.len();

        if len < (SECTOR_BYTES * 2) as u64 {
            // Vanilla checks `< 4096` and then writes 8192 bytes of header.
            // A file between 4096 and 8191 bytes would make vanilla read a
            // truncated timestamp table; treating it as fresh is equivalent
            // for any file vanilla itself could have produced.
            if len < SECTOR_BYTES as u64 {
                file.seek(SeekFrom::Start(0))?;
                file.write_all(&[0u8; SECTOR_BYTES * 2])?;
                size_delta += (SECTOR_BYTES * 2) as u64;
            } else {
                file.seek(SeekFrom::End(0))?;
                let pad = SECTOR_BYTES as u64 * 2 - len;
                file.write_all(&vec![0u8; pad as usize])?;
            }
            len = file.metadata()?.len();
        }

        let rem = len % SECTOR_BYTES as u64;
        if rem != 0 {
            file.seek(SeekFrom::End(0))?;
            file.write_all(&vec![0u8; (SECTOR_BYTES as u64 - rem) as usize])?;
            len = file.metadata()?.len();
        }

        let sector_count = (len / SECTOR_BYTES as u64) as usize;
        let mut sector_free = vec![true; sector_count];
        sector_free[0] = false;
        sector_free[1] = false;

        let mut header = vec![0u8; SECTOR_BYTES * 2];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut header)?;

        let mut offsets = Box::new([0u32; SECTOR_INTS]);
        let mut timestamps = Box::new([0u32; SECTOR_INTS]);
        Self::parse_header(&header, &mut offsets, &mut timestamps, &mut sector_free);

        Ok(Self {
            path,
            file,
            offsets,
            timestamps,
            sector_free,
            size_delta,
            read_only: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `func_76690_a` — bytes appended since the file was opened.
    pub fn size_delta(&self) -> u64 {
        self.size_delta
    }

    /// Number of 4 KiB sectors currently in the file.
    pub fn sector_count(&self) -> usize {
        self.sector_free.len()
    }

    /// `isChunkSaved`.
    pub fn is_chunk_saved(&self, x: i32, z: i32) -> bool {
        !out_of_bounds(x, z) && self.offsets[index(x, z)] != 0
    }

    /// Raw location entry for a chunk: `(sector_offset << 8) | sector_count`.
    pub fn offset(&self, x: i32, z: i32) -> u32 {
        if out_of_bounds(x, z) {
            0
        } else {
            self.offsets[index(x, z)]
        }
    }

    /// The last-write timestamp stored for a chunk.
    pub fn timestamp(&self, x: i32, z: i32) -> u32 {
        if out_of_bounds(x, z) {
            0
        } else {
            self.timestamps[index(x, z)]
        }
    }

    /// `getChunkDataInputStream`, fully read — the decompressed chunk bytes.
    ///
    /// Returns `Ok(None)` wherever vanilla returns `null`: out of bounds,
    /// never written, location past the end of the file, or a stored length
    /// that is non-positive or larger than the allotted sectors.
    pub fn read_chunk(&mut self, x: i32, z: i32) -> WorldResult<Option<Vec<u8>>> {
        if out_of_bounds(x, z) {
            return Ok(None);
        }
        let o = self.offsets[index(x, z)];
        if o == 0 {
            return Ok(None);
        }
        let start = (o >> 8) as usize;
        let count = (o & 0xFF) as usize;
        if start + count > self.sector_free.len() {
            return Ok(None);
        }

        self.file
            .seek(SeekFrom::Start((start * SECTOR_BYTES) as u64))?;
        let mut len_buf = [0u8; 4];
        self.file.read_exact(&mut len_buf)?;
        let length = i32::from_be_bytes(len_buf);
        if length > (SECTOR_BYTES * count) as i32 || length <= 0 {
            return Ok(None);
        }
        let mut kind = [0u8; 1];
        self.file.read_exact(&mut kind)?;
        let mut payload = vec![0u8; length as usize - 1];
        self.file.read_exact(&mut payload)?;

        let mut out = Vec::new();
        match kind[0] {
            COMPRESSION_GZIP => {
                GzDecoder::new(Cursor::new(payload)).read_to_end(&mut out)?;
            }
            COMPRESSION_ZLIB => {
                ZlibDecoder::new(Cursor::new(payload)).read_to_end(&mut out)?;
            }
            // Vanilla returns null for an unknown compression type.
            _ => return Ok(None),
        }
        Ok(Some(out))
    }

    /// Read and parse a chunk's root NBT compound.
    ///
    /// `AnvilChunkLoader.loadChunk` → `CompressedStreamTools.read`, which uses
    /// an unlimited size tracker.
    pub fn read_chunk_nbt(&mut self, x: i32, z: i32) -> WorldResult<Option<NbtCompound>> {
        match self.read_chunk(x, z)? {
            None => Ok(None),
            Some(bytes) => {
                let tag =
                    mc_nbt::read_root(&mut Cursor::new(bytes), &mut NbtSizeTracker::unlimited())?;
                Ok(Some(tag))
            }
        }
    }

    /// `getChunkDataOutputStream(...).close()` — zlib-compress `data` and
    /// store it.
    pub fn write_chunk(&mut self, x: i32, z: i32, data: &[u8]) -> WorldResult<()> {
        self.write_chunk_compressed(x, z, &compress(data)?)
    }

    /// Serialize `tag` and store it — `CompressedStreamTools.write` into the
    /// chunk output stream.
    pub fn write_chunk_nbt(&mut self, x: i32, z: i32, tag: &NbtCompound) -> WorldResult<()> {
        self.write_chunk_compressed(x, z, &compress_chunk_nbt(tag)?)
    }

    /// Store a chunk already serialized and compressed with
    /// [`compress_chunk_nbt`].
    pub fn write_chunk_compressed(&mut self, x: i32, z: i32, compressed: &[u8]) -> WorldResult<()> {
        if out_of_bounds(x, z) {
            return Err(WorldError::OutOfRegion { x, z });
        }
        if self.read_only {
            return Err(WorldError::ReadOnly);
        }
        self.write_compressed(x, z, compressed)
    }

    /// `RegionFile.write(int, int, byte[], int)` — sector allocation.
    fn write_compressed(&mut self, x: i32, z: i32, data: &[u8]) -> WorldResult<()> {
        if self.read_only {
            return Err(WorldError::ReadOnly);
        }
        let o = self.offsets[index(x, z)];
        let mut sector = (o >> 8) as usize;
        let current = (o & 0xFF) as usize;
        let needed = (data.len() + 5) / SECTOR_BYTES + 1;

        if needed >= 256 {
            // Vanilla silently drops the write; surface it instead.
            return Err(WorldError::ChunkTooLarge(data.len()));
        }

        if sector != 0 && current == needed {
            self.write_sector(sector, data)?;
        } else {
            for i in 0..current {
                if let Some(s) = self.sector_free.get_mut(sector + i) {
                    *s = true;
                }
            }

            // First-fit search, exactly as vanilla's loop.
            let mut run_start = self.sector_free.iter().position(|&f| f);
            let mut run_len = 0usize;
            if let Some(first) = run_start {
                for i in first..self.sector_free.len() {
                    if run_len != 0 {
                        if self.sector_free[i] {
                            run_len += 1;
                        } else {
                            run_len = 0;
                        }
                    } else if self.sector_free[i] {
                        run_start = Some(i);
                        run_len = 1;
                    }
                    if run_len >= needed {
                        break;
                    }
                }
            }

            if run_len >= needed {
                sector = run_start.unwrap_or(0);
                self.set_offset(x, z, ((sector as u32) << 8) | needed as u32)?;
                for i in 0..needed {
                    self.sector_free[sector + i] = false;
                }
                self.write_sector(sector, data)?;
            } else {
                self.file.seek(SeekFrom::End(0))?;
                sector = self.sector_free.len();
                let empty = [0u8; SECTOR_BYTES];
                for _ in 0..needed {
                    self.file.write_all(&empty)?;
                    self.sector_free.push(false);
                }
                self.size_delta += (SECTOR_BYTES * needed) as u64;
                self.write_sector(sector, data)?;
                self.set_offset(x, z, ((sector as u32) << 8) | needed as u32)?;
            }
        }

        self.set_timestamp(x, z, now_seconds())?;
        Ok(())
    }

    fn write_sector(&mut self, sector: usize, data: &[u8]) -> WorldResult<()> {
        self.file
            .seek(SeekFrom::Start((sector * SECTOR_BYTES) as u64))?;
        let mut buf = Vec::with_capacity(data.len() + 5);
        buf.extend_from_slice(&((data.len() + 1) as u32).to_be_bytes());
        buf.push(COMPRESSION_ZLIB);
        buf.extend_from_slice(data);
        self.file.write_all(&buf)?;
        Ok(())
    }

    fn set_offset(&mut self, x: i32, z: i32, value: u32) -> WorldResult<()> {
        let i = index(x, z);
        self.offsets[i] = value;
        self.file.seek(SeekFrom::Start((i * 4) as u64))?;
        self.file.write_all(&value.to_be_bytes())?;
        Ok(())
    }

    fn set_timestamp(&mut self, x: i32, z: i32, value: u32) -> WorldResult<()> {
        let i = index(x, z);
        self.timestamps[i] = value;
        self.file
            .seek(SeekFrom::Start((SECTOR_BYTES + i * 4) as u64))?;
        self.file.write_all(&value.to_be_bytes())?;
        Ok(())
    }

    /// Flush pending writes to disk.
    pub fn flush(&mut self) -> WorldResult<()> {
        if self.read_only {
            return Ok(());
        }
        self.file.flush()?;
        self.file.sync_data()?;
        Ok(())
    }
}

/// zlib, as `getChunkDataOutputStream` deflates a chunk.
fn compress(data: &[u8]) -> WorldResult<Vec<u8>> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data)?;
    Ok(enc.finish()?)
}

/// A chunk's root compound as a region file stores it: serialized, then
/// compressed. The slow part of a save, done apart from the file (on the
/// writer thread) so the file is held only to store the bytes.
pub fn compress_chunk_nbt(tag: &NbtCompound) -> WorldResult<Vec<u8>> {
    let mut raw = Vec::new();
    mc_nbt::write_root(tag, &mut raw)?;
    compress(&raw)
}

/// Port of `RegionFileCache`.
///
/// Vanilla keeps a static map of open region files and, once it holds 256,
/// closes *all* of them before opening the next. This is an owned value
/// rather than a global, but the eviction rule is identical.
#[derive(Debug, Default)]
pub struct RegionFileCache {
    open: HashMap<PathBuf, RegionFile>,
    read_only: bool,
}

/// Maximum number of simultaneously open region files.
pub const REGION_CACHE_LIMIT: usize = 256;

impl RegionFileCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// A cache whose files are opened with [`RegionFile::open_read_only`].
    pub fn read_only() -> Self {
        Self {
            open: HashMap::new(),
            read_only: true,
        }
    }

    /// Path of the region file holding chunk `(cx, cz)` under `world_dir`.
    pub fn region_path(world_dir: &Path, cx: i32, cz: i32) -> PathBuf {
        world_dir
            .join("region")
            .join(format!("r.{}.{}.mca", cx >> 5, cz >> 5))
    }

    /// `createOrLoadRegionFile`.
    pub fn region(&mut self, world_dir: &Path, cx: i32, cz: i32) -> WorldResult<&mut RegionFile> {
        let path = Self::region_path(world_dir, cx, cz);
        if !self.open.contains_key(&path) {
            if self.open.len() >= REGION_CACHE_LIMIT {
                self.clear();
            }
            let rf = if self.read_only {
                RegionFile::open_read_only(&path)?
            } else {
                RegionFile::open(&path)?
            };
            self.open.insert(path.clone(), rf);
        }
        Ok(self.open.get_mut(&path).expect("inserted above"))
    }

    /// `getChunkInputStream` + parse.
    pub fn read_chunk_nbt(
        &mut self,
        world_dir: &Path,
        cx: i32,
        cz: i32,
    ) -> WorldResult<Option<NbtCompound>> {
        let path = Self::region_path(world_dir, cx, cz);
        if !path.exists() && !self.open.contains_key(&path) {
            // Avoid creating empty region files just to read from them.
            return Ok(None);
        }
        self.region(world_dir, cx, cz)?
            .read_chunk_nbt(cx & 31, cz & 31)
    }

    /// `RegionFile.isChunkSaved` for chunk `(cx, cz)`, without creating a
    /// region file that isn't there.
    pub fn is_chunk_saved(&mut self, world_dir: &Path, cx: i32, cz: i32) -> WorldResult<bool> {
        let path = Self::region_path(world_dir, cx, cz);
        if !self.open.contains_key(&path) && !path.exists() {
            return Ok(false);
        }
        Ok(self
            .region(world_dir, cx, cz)?
            .is_chunk_saved(cx & 31, cz & 31))
    }

    /// `getChunkOutputStream` + write, of a chunk already compressed with
    /// [`compress_chunk_nbt`].
    pub fn write_chunk_compressed(
        &mut self,
        world_dir: &Path,
        cx: i32,
        cz: i32,
        compressed: &[u8],
    ) -> WorldResult<()> {
        self.region(world_dir, cx, cz)?
            .write_chunk_compressed(cx & 31, cz & 31, compressed)
    }

    /// `getChunkOutputStream` + write.
    pub fn write_chunk_nbt(
        &mut self,
        world_dir: &Path,
        cx: i32,
        cz: i32,
        tag: &NbtCompound,
    ) -> WorldResult<()> {
        self.region(world_dir, cx, cz)?
            .write_chunk_nbt(cx & 31, cz & 31, tag)
    }

    /// `clearRegionFileReferences` — close every open file.
    pub fn clear(&mut self) {
        for rf in self.open.values_mut() {
            let _ = rf.flush();
        }
        self.open.clear();
    }

    pub fn open_count(&self) -> usize {
        self.open.len()
    }
}

impl Drop for RegionFileCache {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("mc-world-region-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn new_file_has_8k_header() {
        let d = temp_dir("header");
        let p = d.join("r.0.0.mca");
        let rf = RegionFile::open(&p).unwrap();
        assert_eq!(rf.sector_count(), 2);
        assert_eq!(rf.size_delta(), 8192);
        drop(rf);
        assert_eq!(std::fs::metadata(&p).unwrap().len(), 8192);
    }

    #[test]
    fn write_then_read_roundtrip() {
        let d = temp_dir("roundtrip");
        let p = d.join("r.0.0.mca");
        let mut rf = RegionFile::open(&p).unwrap();
        let data: Vec<u8> = (0..20_000u32).map(|i| (i * 7 % 251) as u8).collect();
        rf.write_chunk(3, 4, &data).unwrap();
        assert!(rf.is_chunk_saved(3, 4));
        assert!(!rf.is_chunk_saved(4, 3));
        assert_eq!(rf.read_chunk(3, 4).unwrap().unwrap(), data);
        assert!(rf.timestamp(3, 4) > 0);
        drop(rf);

        // Survives reopening.
        let mut rf = RegionFile::open(&p).unwrap();
        assert_eq!(rf.read_chunk(3, 4).unwrap().unwrap(), data);
        assert_eq!(rf.read_chunk(0, 0).unwrap(), None);
    }

    #[test]
    fn out_of_bounds_reads_are_none_and_writes_error() {
        let d = temp_dir("oob");
        let mut rf = RegionFile::open(d.join("r.0.0.mca")).unwrap();
        assert_eq!(rf.read_chunk(32, 0).unwrap(), None);
        assert_eq!(rf.read_chunk(-1, 0).unwrap(), None);
        assert!(rf.write_chunk(0, 32, b"x").is_err());
    }

    #[test]
    fn sector_count_formula_matches_vanilla() {
        // (len + 5) / 4096 + 1 — a 1-byte payload takes one sector.
        let d = temp_dir("sectors");
        let mut rf = RegionFile::open(d.join("r.0.0.mca")).unwrap();
        rf.write_compressed(0, 0, &[1]).unwrap();
        assert_eq!(rf.offset(0, 0), (2 << 8) | 1);
        // 4091 + 5 = 4096 → 2 sectors (vanilla's over-allocation).
        rf.write_compressed(1, 0, &vec![0; 4091]).unwrap();
        assert_eq!(rf.offset(1, 0), (3 << 8) | 2);
        assert_eq!(rf.sector_count(), 5);
    }

    #[test]
    fn rewrite_same_size_stays_in_place() {
        let d = temp_dir("inplace");
        let mut rf = RegionFile::open(d.join("r.0.0.mca")).unwrap();
        rf.write_compressed(0, 0, &[1, 2, 3]).unwrap();
        let before = rf.offset(0, 0);
        rf.write_compressed(0, 0, &[4, 5, 6]).unwrap();
        assert_eq!(rf.offset(0, 0), before);
        assert_eq!(rf.sector_count(), 3);
    }

    #[test]
    fn growing_chunk_moves_and_frees_old_sectors() {
        let d = temp_dir("grow");
        let mut rf = RegionFile::open(d.join("r.0.0.mca")).unwrap();
        rf.write_compressed(0, 0, &[1]).unwrap(); // sector 2
        rf.write_compressed(1, 0, &[1]).unwrap(); // sector 3
        rf.write_compressed(0, 0, &vec![9; 5000]).unwrap(); // 2 sectors → appended at 4
        assert_eq!(rf.offset(0, 0), (4 << 8) | 2);
        // Sector 2 is free again: a one-sector chunk reuses it.
        rf.write_compressed(2, 0, &[1]).unwrap();
        assert_eq!(rf.offset(2, 0), (2 << 8) | 1);
    }

    #[test]
    fn oversized_chunk_is_rejected() {
        let d = temp_dir("huge");
        let mut rf = RegionFile::open(d.join("r.0.0.mca")).unwrap();
        let err = rf.write_compressed(0, 0, &vec![0; 256 * 4096]).unwrap_err();
        assert!(matches!(err, WorldError::ChunkTooLarge(_)));
    }

    #[test]
    fn reads_gzip_payloads() {
        use flate2::write::GzEncoder;
        let d = temp_dir("gzip");
        let p = d.join("r.0.0.mca");
        drop(RegionFile::open(&p).unwrap());
        // Hand-craft a gzip chunk at sector 2.
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"hello region").unwrap();
        let gz = enc.finish().unwrap();
        let mut f = OpenOptions::new().read(true).write(true).open(&p).unwrap();
        f.seek(SeekFrom::Start(0)).unwrap();
        f.write_all(&((2u32 << 8) | 1).to_be_bytes()).unwrap();
        f.seek(SeekFrom::Start(8192)).unwrap();
        f.write_all(&((gz.len() + 1) as u32).to_be_bytes()).unwrap();
        f.write_all(&[COMPRESSION_GZIP]).unwrap();
        f.write_all(&gz).unwrap();
        f.write_all(&vec![0; 4096 - gz.len() - 5]).unwrap();
        drop(f);
        let mut rf = RegionFile::open(&p).unwrap();
        assert_eq!(rf.read_chunk(0, 0).unwrap().unwrap(), b"hello region");
    }

    #[test]
    fn corrupt_location_past_eof_is_none() {
        let d = temp_dir("corrupt");
        let p = d.join("r.0.0.mca");
        drop(RegionFile::open(&p).unwrap());
        let mut f = OpenOptions::new().write(true).open(&p).unwrap();
        f.write_all(&((100u32 << 8) | 1).to_be_bytes()).unwrap();
        drop(f);
        let mut rf = RegionFile::open(&p).unwrap();
        assert_eq!(rf.read_chunk(0, 0).unwrap(), None);
    }

    #[test]
    fn unaligned_file_is_padded_at_the_end() {
        let d = temp_dir("unaligned");
        let p = d.join("r.0.0.mca");
        {
            let mut rf = RegionFile::open(&p).unwrap();
            rf.write_chunk(5, 5, b"payload").unwrap();
        }
        let mut f = OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(&[0xAA; 100]).unwrap();
        drop(f);
        let mut rf = RegionFile::open(&p).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().len() % 4096, 0);
        // Header intact (vanilla's bug would have zeroed the first 100 bytes
        // of the location table, but chunk (5,5) is at index 165 — check it).
        assert_eq!(rf.read_chunk(5, 5).unwrap().unwrap(), b"payload");
    }

    #[test]
    fn read_only_never_modifies_the_file() {
        let d = temp_dir("readonly");
        let p = d.join("r.0.0.mca");
        {
            let mut rf = RegionFile::open(&p).unwrap();
            rf.write_chunk(1, 1, b"data").unwrap();
        }
        let mut f = OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(&[7; 10]).unwrap();
        drop(f);
        let before = std::fs::read(&p).unwrap();
        let mut rf = RegionFile::open_read_only(&p).unwrap();
        assert!(rf.is_read_only());
        assert_eq!(rf.read_chunk(1, 1).unwrap().unwrap(), b"data");
        assert!(matches!(
            rf.write_chunk(1, 1, b"x"),
            Err(WorldError::ReadOnly)
        ));
        drop(rf);
        assert_eq!(std::fs::read(&p).unwrap(), before);
        assert!(RegionFile::open_read_only(d.join("missing.mca")).is_err());
    }

    #[test]
    fn cache_maps_chunks_to_region_files() {
        let d = temp_dir("cache");
        assert_eq!(
            RegionFileCache::region_path(&d, -1, 33),
            d.join("region").join("r.-1.1.mca")
        );
        let mut c = RegionFileCache::new();
        let mut tag = NbtCompound::new();
        tag.put_int("v", 42);
        c.write_chunk_nbt(&d, -1, 33, &tag).unwrap();
        assert_eq!(c.open_count(), 1);
        let back = c.read_chunk_nbt(&d, -1, 33).unwrap().unwrap();
        assert_eq!(back.get_int("v"), Some(42));
        // Missing regions are not created by reads.
        assert!(c.read_chunk_nbt(&d, 1000, 1000).unwrap().is_none());
        assert!(!RegionFileCache::region_path(&d, 1000, 1000).exists());
    }
}
