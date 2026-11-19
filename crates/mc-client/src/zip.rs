//! A small read-only ZIP reader for resource packs (`FileResourcePack`
//! uses `java.util.zip.ZipFile`): the central directory, and stored or
//! deflated entries. ZIP64 and encryption are not supported, as packs do
//! not use them.

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy)]
struct Entry {
    method: u16,
    compressed: u32,
    size: u32,
    local_offset: u32,
}

/// An open archive, held in memory.
#[derive(Debug)]
pub struct ZipArchive {
    data: Vec<u8>,
    entries: HashMap<String, Entry>,
    names: Vec<String>,
}

fn u16_at(d: &[u8], i: usize) -> Option<u16> {
    d.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(d: &[u8], i: usize) -> Option<u32> {
    d.get(i..i + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

impl ZipArchive {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::from_bytes(std::fs::read(path)?)
    }

    pub fn from_bytes(data: Vec<u8>) -> io::Result<Self> {
        let eocd = Eocd::find(&data)?;
        let (entries, names) = parse_directory(&data, eocd.offset as usize, eocd.count)?;
        Ok(ZipArchive {
            data,
            entries,
            names,
        })
    }

    /// Entry names in central-directory order.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// `ZipFile.getEntry(name) != null`.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// The uncompressed bytes of `name`.
    pub fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let e = self
            .entries
            .get(name)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, name.to_string()))?;
        let lo = e.local_offset as usize;
        if u32_at(&self.data, lo) != Some(0x0403_4b50) {
            return Err(bad("bad local header"));
        }
        let n = u16_at(&self.data, lo + 26).ok_or_else(|| bad("truncated"))? as usize;
        let x = u16_at(&self.data, lo + 28).ok_or_else(|| bad("truncated"))? as usize;
        let start = lo + 30 + n + x;
        let raw = self
            .data
            .get(start..start + e.compressed as usize)
            .ok_or_else(|| bad("truncated entry"))?;
        decode(e, raw)
    }
}

/// The end-of-central-directory record: how many entries, and where the
/// central directory is and how long.
struct Eocd {
    count: usize,
    size: u32,
    offset: u32,
}

impl Eocd {
    /// The record in `tail`, the last bytes of an archive (it is in the
    /// last 64 KiB + 22).
    fn find(tail: &[u8]) -> io::Result<Eocd> {
        let min = tail.len().saturating_sub(0xFFFF + 22);
        let at = (min..=tail.len().saturating_sub(22))
            .rev()
            .find(|&i| u32_at(tail, i) == Some(0x0605_4b50))
            .ok_or_else(|| bad("not a zip file"))?;
        Ok(Eocd {
            count: u16_at(tail, at + 10).ok_or_else(|| bad("truncated"))? as usize,
            size: u32_at(tail, at + 12).ok_or_else(|| bad("truncated"))?,
            offset: u32_at(tail, at + 16).ok_or_else(|| bad("truncated"))?,
        })
    }
}

/// The `count` central-directory records from `start` in `d`.
fn parse_directory(
    d: &[u8],
    start: usize,
    count: usize,
) -> io::Result<(HashMap<String, Entry>, Vec<String>)> {
    let mut entries = HashMap::with_capacity(count);
    let mut names = Vec::with_capacity(count);
    let mut p = start;
    for _ in 0..count {
        if u32_at(d, p) != Some(0x0201_4b50) {
            return Err(bad("bad central directory"));
        }
        let field = |o: usize| u16_at(d, p + o).ok_or_else(|| bad("truncated"));
        let method = field(10)?;
        let compressed = u32_at(d, p + 20).ok_or_else(|| bad("truncated"))?;
        let size = u32_at(d, p + 24).ok_or_else(|| bad("truncated"))?;
        let (n, x, c) = (
            field(28)? as usize,
            field(30)? as usize,
            field(32)? as usize,
        );
        let local_offset = u32_at(d, p + 42).ok_or_else(|| bad("truncated"))?;
        let name = d.get(p + 46..p + 46 + n).ok_or_else(|| bad("truncated"))?;
        let name = String::from_utf8_lossy(name).into_owned();
        names.push(name.clone());
        entries.insert(
            name,
            Entry {
                method,
                compressed,
                size,
                local_offset,
            },
        );
        p += 46 + n + x + c;
    }
    Ok((entries, names))
}

/// Inflate (or copy) an entry's stored bytes.
fn decode(e: &Entry, raw: &[u8]) -> io::Result<Vec<u8>> {
    match e.method {
        0 => Ok(raw.to_vec()),
        8 => {
            let mut out = Vec::with_capacity(e.size as usize);
            flate2::read::DeflateDecoder::new(raw).read_to_end(&mut out)?;
            Ok(out)
        }
        m => Err(bad(&format!("unsupported compression method {m}"))),
    }
}

/// Some entries of an archive on disk, read without loading it: the end
/// of the file, its central directory, then each wanted entry by seeking to
/// it. What listing many packs needs (`pack.mcmeta` and `pack.png` of
/// each), where [`ZipArchive::open`] would read every pack whole.
///
/// `Err` when the file is not a ZIP; for each wanted name, `None` when the
/// archive has no such entry, `Some(Err)` when it has one that cannot be
/// read.
pub fn read_entries(path: &Path, wanted: &[&str]) -> io::Result<Vec<Option<io::Result<Vec<u8>>>>> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let tail_len = len.min(0xFFFF + 22);
    let tail_start = len - tail_len;
    f.seek(SeekFrom::Start(tail_start))?;
    let mut tail = vec![0; tail_len as usize];
    f.read_exact(&mut tail)?;
    let eocd = Eocd::find(&tail)?;
    // The central directory, from the tail when it is there already.
    let cd_end = eocd.offset as u64 + eocd.size as u64;
    if cd_end > len {
        return Err(bad("truncated"));
    }
    let directory = if eocd.offset as u64 >= tail_start {
        let from = (eocd.offset as u64 - tail_start) as usize;
        tail[from..from + eocd.size as usize].to_vec()
    } else {
        f.seek(SeekFrom::Start(eocd.offset as u64))?;
        let mut cd = vec![0; eocd.size as usize];
        f.read_exact(&mut cd)?;
        cd
    };
    let (entries, _) = parse_directory(&directory, 0, eocd.count)?;
    let mut read_one = |e: &Entry| -> io::Result<Vec<u8>> {
        f.seek(SeekFrom::Start(e.local_offset as u64))?;
        let mut header = [0u8; 30];
        f.read_exact(&mut header)?;
        if u32_at(&header, 0) != Some(0x0403_4b50) {
            return Err(bad("bad local header"));
        }
        let n = u16_at(&header, 26).unwrap_or(0) as i64;
        let x = u16_at(&header, 28).unwrap_or(0) as i64;
        f.seek(SeekFrom::Current(n + x))?;
        let end = e.local_offset as u64 + 30 + (n + x) as u64 + e.compressed as u64;
        if end > len {
            return Err(bad("truncated entry"));
        }
        let mut raw = vec![0; e.compressed as usize];
        f.read_exact(&mut raw)?;
        decode(e, &raw)
    };
    Ok(wanted
        .iter()
        .map(|w| entries.get(*w).map(&mut read_one))
        .collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// Build a zip with one stored and one deflated entry per item.
    pub fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (i, (name, body)) in files.iter().enumerate() {
            let deflate = i % 2 == 1;
            let data = if deflate {
                let mut e =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(body).unwrap();
                e.finish().unwrap()
            } else {
                body.to_vec()
            };
            let method: u16 = if deflate { 8 } else { 0 };
            let offset = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0]);
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 8]); // time, date, crc
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 8]);
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(body.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn reads_stored_and_deflated_entries() {
        let z = ZipArchive::from_bytes(make_zip(&[
            ("pack.mcmeta", b"{\"pack\":{}}"),
            ("assets/minecraft/a.txt", b"hello hello hello hello"),
        ]))
        .unwrap();
        assert_eq!(z.names(), ["pack.mcmeta", "assets/minecraft/a.txt"]);
        assert!(z.contains("pack.mcmeta"));
        assert_eq!(z.read("pack.mcmeta").unwrap(), b"{\"pack\":{}}");
        assert_eq!(
            z.read("assets/minecraft/a.txt").unwrap(),
            b"hello hello hello hello"
        );
        assert!(z.read("missing").is_err());

        // The same entries read from disk, without loading the archive;
        // a big entry in front (stored) puts the central directory beyond
        // the tail the reader starts with.
        let big = vec![7u8; 200_000];
        let bytes = make_zip(&[
            ("big.bin", &big),
            ("pack.mcmeta", b"{\"pack\":{}}"),
            ("pack.png", b"not really a png"),
        ]);
        let path = std::env::temp_dir().join(format!("mc-zip-read-{}.zip", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let got = read_entries(&path, &["pack.mcmeta", "pack.png", "absent"]).unwrap();
        assert_eq!(got[0].as_ref().unwrap().as_ref().unwrap(), b"{\"pack\":{}}");
        assert_eq!(
            got[1].as_ref().unwrap().as_ref().unwrap(),
            b"not really a png"
        );
        assert!(got[2].is_none());
        let got = read_entries(&path, &["big.bin"]).unwrap();
        assert_eq!(got[0].as_ref().unwrap().as_ref().unwrap(), &big);
        std::fs::write(&path, b"nope").unwrap();
        assert!(read_entries(&path, &["pack.mcmeta"]).is_err());
        let _ = std::fs::remove_file(&path);
        assert!(ZipArchive::from_bytes(b"not a zip".to_vec()).is_err());
    }
}
