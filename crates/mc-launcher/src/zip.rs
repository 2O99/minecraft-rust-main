//! Reading the game's jar: the entries of a ZIP archive, stored or
//! deflated (all a Minecraft jar uses). No ZIP64: the jar is a few MB.

use flate2::read::DeflateDecoder;
use std::io::{self, Read};

/// One file in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    method: u16,
    compressed: u64,
    pub size: u64,
    header: u64,
}

impl ZipEntry {
    pub fn is_dir(&self) -> bool {
        self.name.ends_with('/')
    }
}

/// An archive in memory.
pub struct Zip<'a> {
    data: &'a [u8],
    pub entries: Vec<ZipEntry>,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("bad jar: {what}"))
}

fn u16_at(d: &[u8], at: usize) -> io::Result<u16> {
    d.get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| bad("truncated"))
}

fn u32_at(d: &[u8], at: usize) -> io::Result<u32> {
    d.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| bad("truncated"))
}

impl<'a> Zip<'a> {
    /// List the entries from the central directory.
    pub fn parse(data: &'a [u8]) -> io::Result<Self> {
        // The end of central directory record: 22 bytes and a comment of
        // up to 65535.
        let last = data.len().checked_sub(22).ok_or_else(|| bad("too short"))?;
        let first = last.saturating_sub(65_535);
        let eocd = (first..=last)
            .rev()
            .find(|&i| data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
            .ok_or_else(|| bad("no end of central directory"))?;
        let count = u16_at(data, eocd + 10)? as usize;
        let mut at = u32_at(data, eocd + 16)? as usize;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if u32_at(data, at)? != 0x0201_4b50 {
                return Err(bad("central directory"));
            }
            let name_len = u16_at(data, at + 28)? as usize;
            let extra_len = u16_at(data, at + 30)? as usize;
            let comment_len = u16_at(data, at + 32)? as usize;
            let name = data
                .get(at + 46..at + 46 + name_len)
                .ok_or_else(|| bad("name"))?;
            entries.push(ZipEntry {
                name: String::from_utf8_lossy(name).into_owned(),
                method: u16_at(data, at + 10)?,
                compressed: u64::from(u32_at(data, at + 20)?),
                size: u64::from(u32_at(data, at + 24)?),
                header: u64::from(u32_at(data, at + 42)?),
            });
            at += 46 + name_len + extra_len + comment_len;
        }
        Ok(Zip { data, entries })
    }

    /// An entry's bytes.
    pub fn read(&self, e: &ZipEntry) -> io::Result<Vec<u8>> {
        let at = e.header as usize;
        if u32_at(self.data, at)? != 0x0403_4b50 {
            return Err(bad("local header"));
        }
        let start =
            at + 30 + u16_at(self.data, at + 26)? as usize + u16_at(self.data, at + 28)? as usize;
        let raw = self
            .data
            .get(start..start + e.compressed as usize)
            .ok_or_else(|| bad("entry data"))?;
        let out = match e.method {
            0 => raw.to_vec(),
            8 => {
                let mut out = Vec::with_capacity(e.size as usize);
                DeflateDecoder::new(raw).read_to_end(&mut out)?;
                out
            }
            m => return Err(bad(&format!("compression method {m}"))),
        };
        if out.len() as u64 != e.size {
            return Err(bad(&e.name));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use std::io::Write;

    /// A two-entry archive: one stored, one deflated.
    fn sample() -> Vec<u8> {
        let files: [(&str, &[u8], u16); 2] = [
            ("pack.png", b"stored bytes", 0),
            ("assets/minecraft/a.txt", b"deflated deflated deflated", 8),
        ];
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data, method) in files {
            let packed = if method == 8 {
                let mut e = DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(data).unwrap();
                e.finish().unwrap()
            } else {
                data.to_vec()
            };
            let header = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0]);
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 8]); // time, date, crc
            out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&[0; 8]);
            central.extend_from_slice(&(packed.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]); // extra, comment, disk, attributes
            central.extend_from_slice(&header.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn reads_stored_and_deflated_entries() {
        let data = sample();
        let zip = Zip::parse(&data).unwrap();
        let names: Vec<&str> = zip.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["pack.png", "assets/minecraft/a.txt"]);
        assert_eq!(zip.read(&zip.entries[0]).unwrap(), b"stored bytes");
        assert_eq!(
            zip.read(&zip.entries[1]).unwrap(),
            b"deflated deflated deflated"
        );
    }

    #[test]
    fn rejects_what_is_not_an_archive() {
        assert!(Zip::parse(b"not a zip at all, just some bytes here").is_err());
    }
}
