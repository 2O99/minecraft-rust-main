//! The files the launcher carries, appended to its own executable: the
//! client and CheatBreaker's resources (everything in the reference tree's
//! resources that is not the same in Mojang's jar).
//!
//! The layout, at the end of the executable:
//!
//! ```text
//! [entry data, each raw DEFLATE] [index, JSON] [footer, 32 bytes]
//! footer: payload length (u64) | index offset (u64) | index length (u64) | "CBLPAK01"
//! ```
//!
//! Offsets are from the start of the payload, so the executable in front of
//! it can be any size. `cb-pack` writes it.

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The last eight bytes of a launcher that carries a payload.
pub const MAGIC: &[u8; 8] = b"CBLPAK01";
const FOOTER: u64 = 32;

/// Where the client is in the payload.
pub const CLIENT: &str = "client/mc-client.exe";
/// The prefix of the resources, which sit under it as they do beside the
/// game jar's (`assets/minecraft/...`, `pack.png`).
pub const RESOURCES: &str = "res/";

/// One file in the payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    /// Where its compressed bytes start, from the payload's start.
    pub offset: u64,
    /// Compressed length.
    pub len: u64,
    /// Length once inflated.
    pub size: u64,
    /// SHA-1 of the inflated bytes.
    pub sha1: String,
}

/// A payload found at the end of a file.
#[derive(Debug, Clone)]
pub struct Payload {
    file: PathBuf,
    base: u64,
    pub entries: Vec<Entry>,
    /// What `cb-pack` noted about the build (`overlay`: the resources' id).
    pub info: Value,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("damaged payload: {what}"),
    )
}

impl Payload {
    /// The payload at the end of `path`; `None` when the file has none.
    pub fn open(path: &Path) -> io::Result<Option<Payload>> {
        let mut f = File::open(path)?;
        let len = f.metadata()?.len();
        if len < FOOTER {
            return Ok(None);
        }
        f.seek(SeekFrom::Start(len - FOOTER))?;
        let mut foot = [0u8; FOOTER as usize];
        f.read_exact(&mut foot)?;
        if &foot[24..32] != MAGIC {
            return Ok(None);
        }
        let word = |i: usize| u64::from_le_bytes(foot[i..i + 8].try_into().expect("8 bytes"));
        let (total, index_offset, index_len) = (word(0), word(8), word(16));
        let end = index_offset
            .checked_add(index_len)
            .and_then(|end| end.checked_add(FOOTER));
        if total > len || !matches!(end, Some(end) if end <= total) {
            return Err(invalid("footer"));
        }
        let base = len - total;
        f.seek(SeekFrom::Start(base + index_offset))?;
        let mut index = vec![0u8; index_len as usize];
        f.read_exact(&mut index)?;
        let index: Value = serde_json::from_slice(&index).map_err(|_| invalid("index"))?;
        let mut entries = Vec::new();
        for e in index["entries"]
            .as_array()
            .ok_or_else(|| invalid("entries"))?
        {
            let num = |k: &str| e[k].as_u64().ok_or_else(|| invalid(k));
            let text = |k: &str| e[k].as_str().map(str::to_string).ok_or_else(|| invalid(k));
            let entry = Entry {
                path: text("path")?,
                offset: num("offset")?,
                len: num("len")?,
                size: num("size")?,
                sha1: text("sha1")?,
            };
            if entry.offset.saturating_add(entry.len) > index_offset {
                return Err(invalid("entry bounds"));
            }
            entries.push(entry);
        }
        Ok(Some(Payload {
            file: path.to_path_buf(),
            base,
            entries,
            info: index["info"].clone(),
        }))
    }

    /// The payload this program carries, if any.
    pub fn of_current_exe() -> io::Result<Option<Payload>> {
        Self::open(&std::env::current_exe()?)
    }

    pub fn get(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.path == path)
    }

    /// An entry's bytes, inflated and checked against its SHA-1.
    pub fn read(&self, e: &Entry) -> io::Result<Vec<u8>> {
        let mut f = File::open(&self.file)?;
        f.seek(SeekFrom::Start(self.base + e.offset))?;
        let mut out = Vec::with_capacity(e.size as usize);
        DeflateDecoder::new(f.take(e.len)).read_to_end(&mut out)?;
        if out.len() as u64 != e.size || crate::sha1_hex(&out) != e.sha1 {
            return Err(invalid(&e.path));
        }
        Ok(out)
    }

    /// Read `path`, or `NotFound`.
    pub fn read_path(&self, path: &str) -> io::Result<Vec<u8>> {
        let e = self
            .get(path)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, path.to_string()))?;
        self.read(e)
    }
}

/// Writes a payload after whatever `out` already holds.
pub struct Writer<W: Write> {
    out: W,
    written: u64,
    entries: Vec<Entry>,
}

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> Self {
        Writer {
            out,
            written: 0,
            entries: Vec::new(),
        }
    }

    /// Add a file, compressed.
    pub fn add(&mut self, path: &str, data: &[u8]) -> io::Result<()> {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
        enc.write_all(data)?;
        let packed = enc.finish()?;
        self.out.write_all(&packed)?;
        self.entries.push(Entry {
            path: path.to_string(),
            offset: self.written,
            len: packed.len() as u64,
            size: data.len() as u64,
            sha1: crate::sha1_hex(data),
        });
        self.written += packed.len() as u64;
        Ok(())
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Write the index and the footer.
    pub fn finish(mut self, info: Value) -> io::Result<W> {
        let entries: Vec<Value> = self
            .entries
            .iter()
            .map(|e| {
                json!({
                    "path": e.path, "offset": e.offset, "len": e.len,
                    "size": e.size, "sha1": e.sha1,
                })
            })
            .collect();
        let index = serde_json::to_vec(&json!({ "info": info, "entries": entries }))
            .map_err(io::Error::other)?;
        self.out.write_all(&index)?;
        let index_offset = self.written;
        let total = self.written + index.len() as u64 + FOOTER;
        self.out.write_all(&total.to_le_bytes())?;
        self.out.write_all(&index_offset.to_le_bytes())?;
        self.out.write_all(&(index.len() as u64).to_le_bytes())?;
        self.out.write_all(MAGIC)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_payload_after_an_executable_reads_back() {
        let dir = std::env::temp_dir().join(format!("cb-payload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("launcher.exe");
        let mut file = File::create(&path).unwrap();
        file.write_all(b"MZ pretend executable").unwrap();
        let mut w = Writer::new(file);
        w.add(CLIENT, &vec![7u8; 100_000]).unwrap();
        w.add("res/pack.png", b"png").unwrap();
        w.finish(json!({ "overlay": "x" })).unwrap();

        let p = Payload::open(&path).unwrap().expect("a payload");
        assert_eq!(p.entries.len(), 2);
        assert_eq!(p.info["overlay"], "x");
        assert_eq!(p.read_path(CLIENT).unwrap(), vec![7u8; 100_000]);
        assert_eq!(p.read_path("res/pack.png").unwrap(), b"png");
        assert!(p.read_path("missing").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_plain_file_has_no_payload() {
        let dir = std::env::temp_dir().join(format!("cb-nopayload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plain.exe");
        std::fs::write(&path, vec![0u8; 100]).unwrap();
        assert!(Payload::open(&path).unwrap().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
