//! Text files in the charset Java's `FileReader` and `FileWriter` use.
//!
//! `GameSettings` (`options.txt`, `optionsof.txt`), ShadersMod
//! (`optionsshaders.txt`) and CheatBreaker's `ConfigManager` read and write
//! their files through `FileReader` / `FileWriter`, which use the platform's
//! default charset (`file.encoding`). Java 8 takes it from the user's
//! locale: on Windows the locale's ANSI code page (windows-1252 for
//! English, Portuguese, Spanish and the other Western locales; `MS932`,
//! `GBK`, `Cp1251`, … elsewhere), on other systems the locale's charset,
//! which nowadays is UTF-8. Mojang's launcher starts the game without
//! `-Dfile.encoding`, so in a `.minecraft` the Java client also uses, a `§`
//! in a resource pack's name is the one byte `0xA7`. The port reads and
//! writes these files the same way, so either client reads what the other
//! wrote.
//!
//! One leniency when reading: a file that is valid UTF-8 is read as UTF-8.
//! Those are the files the port wrote before it followed the platform's
//! charset, and those of programs that write UTF-8; windows-1252 text with
//! anything beyond ASCII in it is practically never valid UTF-8.

use std::io;
use std::path::Path;
use std::sync::OnceLock;

/// A charset `FileReader` and `FileWriter` can be using.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Utf8,
    /// `Cp1252`.
    Windows1252,
    /// Another Windows code page, converted by Windows.
    CodePage(u32),
}

impl Charset {
    /// `Charset.defaultCharset()` as Java 8 sets it up: on Windows
    /// `getEncodingInternal(GetUserDefaultLCID())`, the user locale's ANSI
    /// code page (1252 when it can't be read, UTF-8 for a locale without
    /// one); UTF-8 elsewhere.
    pub fn platform() -> Charset {
        static PLATFORM: OnceLock<Charset> = OnceLock::new();
        *PLATFORM.get_or_init(|| {
            #[cfg(windows)]
            {
                Charset::of_code_page(win::user_code_page())
            }
            #[cfg(not(windows))]
            {
                Charset::Utf8
            }
        })
    }

    /// The charset of a Windows ANSI code page: 0 is a locale without one
    /// (Java's "UTF-8"), and Java 8 has no `Cp65001`, so it falls back to
    /// UTF-8 for that too.
    pub fn of_code_page(code_page: u32) -> Charset {
        match code_page {
            0 | 65001 => Charset::Utf8,
            1252 => Charset::Windows1252,
            n => Charset::CodePage(n),
        }
    }

    /// `new String(bytes, charset)`: what can't be decoded becomes U+FFFD.
    pub fn decode(self, bytes: &[u8]) -> String {
        match self {
            Charset::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Charset::Windows1252 => bytes.iter().map(|&b| cp1252_char(b)).collect(),
            Charset::CodePage(cp) => {
                #[cfg(windows)]
                if let Some(s) = win::decode(cp, bytes) {
                    return s;
                }
                let _ = cp;
                String::from_utf8_lossy(bytes).into_owned()
            }
        }
    }

    /// `String.getBytes(charset)`: what the charset lacks becomes `?`.
    pub fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Charset::Utf8 => text.as_bytes().to_vec(),
            Charset::Windows1252 => text.chars().map(cp1252_byte).collect(),
            Charset::CodePage(cp) => {
                #[cfg(windows)]
                if let Some(b) = win::encode(cp, text) {
                    return b;
                }
                let _ = cp;
                text.as_bytes().to_vec()
            }
        }
    }
}

/// windows-1252's `0x80`–`0x9F` (Java's `MS1252`); its other bytes are
/// Latin-1. The five it leaves undefined decode to U+FFFD.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}',
    '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
];

fn cp1252_char(b: u8) -> char {
    match b {
        0x80..=0x9F => CP1252_HIGH[usize::from(b - 0x80)],
        _ => char::from(b),
    }
}

fn cp1252_byte(c: char) -> u8 {
    match u32::from(c) {
        n @ (0..=0x7F | 0xA0..=0xFF) => n as u8,
        _ => CP1252_HIGH
            .iter()
            .position(|&h| h == c && h != '\u{FFFD}')
            .map_or(b'?', |i| 0x80 + i as u8),
    }
}

/// A file's bytes as text: as UTF-8 when they are valid UTF-8, otherwise in
/// `charset` (see the module's notes).
pub fn decode_file(bytes: &[u8], charset: Charset) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => charset.decode(bytes),
    }
}

/// `new FileReader(path)`, read to the end: the file's text in the
/// platform's charset, or as UTF-8 when it is valid UTF-8.
pub fn read(path: &Path) -> io::Result<String> {
    Ok(decode_file(&std::fs::read(path)?, Charset::platform()))
}

/// `new FileWriter(path)` writing `text`: in the platform's charset.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    std::fs::write(path, Charset::platform().encode(text))
}

#[cfg(windows)]
mod win {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Globalization::{
        GetLocaleInfoW, GetUserDefaultLCID, LOCALE_IDEFAULTANSICODEPAGE, LOCALE_RETURN_NUMBER,
        MultiByteToWideChar, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
    };

    /// The user locale's ANSI code page, 1252 when it can't be read.
    pub fn user_code_page() -> u32 {
        let mut cp: u32 = 0;
        // SAFETY: with LOCALE_RETURN_NUMBER the answer is one DWORD, which
        // fits the two WCHARs the buffer is said to hold.
        let n = unsafe {
            GetLocaleInfoW(
                GetUserDefaultLCID(),
                LOCALE_IDEFAULTANSICODEPAGE | LOCALE_RETURN_NUMBER,
                (&mut cp as *mut u32).cast::<u16>(),
                2,
            )
        };
        if n == 0 { 1252 } else { cp }
    }

    /// `bytes` in code page `cp`; none when Windows refuses.
    pub fn decode(cp: u32, bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() {
            return Some(String::new());
        }
        let len = i32::try_from(bytes.len()).ok()?;
        // SAFETY: the first call only measures; the second writes at most
        // the `n` units the buffer holds.
        unsafe {
            let n = MultiByteToWideChar(cp, 0, bytes.as_ptr(), len, null_mut(), 0);
            if n <= 0 {
                return None;
            }
            let mut wide = vec![0u16; n as usize];
            let n = MultiByteToWideChar(cp, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), n);
            if n <= 0 {
                return None;
            }
            wide.truncate(n as usize);
            Some(String::from_utf16_lossy(&wide))
        }
    }

    /// `text` in code page `cp`, `?` for what it lacks (no "best fit"
    /// look-alikes, as Java has none); none when Windows refuses.
    pub fn encode(cp: u32, text: &str) -> Option<Vec<u8>> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return Some(Vec::new());
        }
        let len = i32::try_from(wide.len()).ok()?;
        let question = b"?\0";
        // A few code pages take neither the flag nor a default character.
        for (flags, default) in [(WC_NO_BEST_FIT_CHARS, question.as_ptr()), (0, null())] {
            // SAFETY: as in `decode`; `default` is a NUL-terminated byte
            // string or null.
            unsafe {
                let n = WideCharToMultiByte(
                    cp,
                    flags,
                    wide.as_ptr(),
                    len,
                    null_mut(),
                    0,
                    default,
                    null_mut(),
                );
                if n <= 0 {
                    continue;
                }
                let mut out = vec![0u8; n as usize];
                let n = WideCharToMultiByte(
                    cp,
                    flags,
                    wide.as_ptr(),
                    len,
                    out.as_mut_ptr(),
                    n,
                    default,
                    null_mut(),
                );
                if n > 0 {
                    out.truncate(n as usize);
                    return Some(out);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_1252_decodes_as_java_does() {
        let cs = Charset::Windows1252;
        assert_eq!(cs.decode(b"key_key.attack:-100"), "key_key.attack:-100");
        assert_eq!(cs.decode(&[0xA7, b'c']), "§c");
        assert_eq!(cs.decode(&[0xE7, 0xE3, 0xC9]), "çãÉ");
        assert_eq!(cs.decode(&[0x80, 0x99, 0x9F]), "€™Ÿ");
        // The five bytes it leaves undefined.
        for b in [0x81, 0x8D, 0x8F, 0x90, 0x9D] {
            assert_eq!(cs.decode(&[b]), "\u{FFFD}", "{b:#x}");
        }
        // Every other byte comes back from what it decodes to.
        for b in 0..=255u8 {
            if ![0x81, 0x8D, 0x8F, 0x90, 0x9D].contains(&b) {
                assert_eq!(cs.encode(&cs.decode(&[b])), [b], "{b:#x}");
            }
        }
    }

    #[test]
    fn windows_1252_writes_question_marks_for_what_it_lacks() {
        let cs = Charset::Windows1252;
        assert_eq!(cs.encode("§cFaZe"), b"\xA7cFaZe");
        assert_eq!(cs.encode("Direção €"), b"Dire\xE7\xE3o \x80");
        // One `?` a character, an emoji's two UTF-16 units included.
        assert_eq!(cs.encode("★ PvP 😀"), b"? PvP ?");
        assert_eq!(cs.encode("\u{81}\u{FFFD}\u{100}"), b"???");
    }

    #[test]
    fn files_that_are_utf8_are_read_as_utf8() {
        let cs = Charset::Windows1252;
        // What the port wrote before, and what Java writes.
        assert_eq!(
            decode_file(b"resourcePacks:[\"\xC2\xA7cFaZe.zip\"]", cs),
            "resourcePacks:[\"§cFaZe.zip\"]"
        );
        assert_eq!(
            decode_file(b"resourcePacks:[\"\xA7cFaZe.zip\"]", cs),
            "resourcePacks:[\"§cFaZe.zip\"]"
        );
        assert_eq!(decode_file(b"lang:pt_BR", cs), "lang:pt_BR");
        assert_eq!(decode_file(b"", cs), "");
    }

    #[test]
    fn code_pages_name_their_charsets() {
        assert_eq!(Charset::of_code_page(1252), Charset::Windows1252);
        assert_eq!(Charset::of_code_page(0), Charset::Utf8);
        assert_eq!(Charset::of_code_page(65001), Charset::Utf8);
        assert_eq!(Charset::of_code_page(1251), Charset::CodePage(1251));
    }

    #[test]
    fn the_platform_charset_round_trips_the_section_sign() {
        let dir = std::env::temp_dir().join(format!("mc-client-charset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("options.txt");
        write(&file, "resourcePacks:[\"§cFaZe.zip\"]\n").unwrap();
        assert_eq!(
            std::fs::read(&file).unwrap(),
            Charset::platform().encode("resourcePacks:[\"§cFaZe.zip\"]\n")
        );
        assert_eq!(read(&file).unwrap(), "resourcePacks:[\"§cFaZe.zip\"]\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Other code pages go through Windows: Cyrillic and Japanese.
    #[cfg(windows)]
    #[test]
    fn other_code_pages_go_through_windows() {
        let ru = Charset::CodePage(1251);
        assert_eq!(ru.decode(&[0xC0, 0xC6]), "АЖ");
        assert_eq!(ru.encode("АЖ§"), [0xC0, 0xC6, 0xA7]);
        assert_eq!(ru.encode("中"), b"?");
        let ja = Charset::CodePage(932);
        assert_eq!(ja.encode("あ"), [0x82, 0xA0]);
        assert_eq!(ja.decode(&[0x82, 0xA0, b'a']), "あa");
    }
}
