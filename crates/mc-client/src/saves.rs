//! The save directory (`AnvilSaveConverter` / `SaveFormatOld`): listing,
//! renaming and deleting worlds under `<gameDir>/saves`.

use crate::level::LevelInfo;
use mc_nbt::{NbtCompound, NbtTag};
use std::path::{Path, PathBuf};

/// `SaveFormatComparator`.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveSummary {
    pub file_name: String,
    pub display_name: String,
    pub last_played: i64,
    pub size_on_disk: i64,
    pub game_type: i32,
    pub requires_conversion: bool,
    pub hardcore: bool,
    pub cheats: bool,
}

/// The Anvil `version` tag.
pub const ANVIL_VERSION: i32 = 19133;

pub fn saves_dir(game_dir: &Path) -> PathBuf {
    game_dir.join("saves")
}

/// `getSaveList`, sorted by `SaveFormatComparator.compareTo` (most recently
/// played first, then by file name).
pub fn list_saves(saves: &Path) -> Vec<SaveSummary> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(saves) else {
        return out;
    };
    for e in rd.flatten() {
        if !e.path().is_dir() {
            continue;
        }
        let file_name = e.file_name().to_string_lossy().to_string();
        let info = LevelInfo::read(&e.path()).or_else(|_| read_old(&e.path()));
        if let Ok(i) = info {
            out.push(SaveSummary {
                file_name,
                display_name: i.name,
                last_played: i.last_played,
                size_on_disk: i.size_on_disk,
                game_type: i.game_type,
                requires_conversion: i.version != ANVIL_VERSION,
                hardcore: i.hardcore,
                cheats: i.allow_commands,
            });
        }
    }
    out.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    out
}

/// `level.dat_old`, used when `level.dat` is unreadable.
fn read_old(dir: &Path) -> Result<LevelInfo, crate::level::LevelError> {
    let bytes = std::fs::read(dir.join("level.dat_old"))?;
    let root = mc_nbt::read_compressed(&mut std::io::BufReader::new(&bytes[..]))?;
    LevelInfo::from_nbt(&root)
}

/// `deleteWorldDirectory`: remove the world's folder.
pub fn delete_world(saves: &Path, file_name: &str) -> std::io::Result<()> {
    let dir = saves.join(file_name);
    // Refuse anything that would leave the saves directory.
    if file_name.is_empty()
        || file_name.contains(['/', '\\'])
        || file_name == ".."
        || file_name == "."
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "bad world name",
        ));
    }
    std::fs::remove_dir_all(dir)
}

/// `renameWorld`: set `Data.LevelName` in `level.dat`.
pub fn rename_world(saves: &Path, file_name: &str, new_name: &str) -> std::io::Result<()> {
    let path = saves.join(file_name).join("level.dat");
    let bytes = std::fs::read(&path)?;
    let mut root = mc_nbt::read_compressed(&mut std::io::BufReader::new(&bytes[..]))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    let mut data = root
        .get("Data")
        .and_then(NbtTag::as_compound)
        .cloned()
        .unwrap_or_else(NbtCompound::new);
    data.put("LevelName", NbtTag::String(new_name.to_string()));
    root.put("Data", NbtTag::Compound(data));
    let mut out = Vec::new();
    mc_nbt::write_compressed(&root, &mut out).map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(&path, out)
}

/// `GuiCreateWorld.func_146314_g`: the save folder for a world name.
/// Characters a file name can't hold (`ChatAllowedCharacters
/// .allowedCharacters`, despite its name) become `_`, an empty name is
/// `World`, then [`unique_folder_name`].
pub fn folder_for_name(saves: &Path, name: &str) -> String {
    const ILLEGAL: [char; 15] = [
        '/', '\n', '\r', '\t', '\0', '\u{c}', '`', '?', '*', '\\', '<', '>', '|', '"', ':',
    ];
    let mut s: String = name
        .trim()
        .chars()
        .map(|c| if ILLEGAL.contains(&c) { '_' } else { c })
        .collect();
    if s.is_empty() {
        s = "World".into();
    }
    unique_folder_name(saves, &s)
}

/// `GuiCreateWorld.func_146317_a`: replace `.`, `/` and `"`, escape
/// reserved Windows device names, and append `-` while a save with that
/// folder exists (`getWorldInfo != null`: a `level.dat` or `level.dat_old`).
pub fn unique_folder_name(saves: &Path, name: &str) -> String {
    const RESERVED: [&str; 24] = [
        "CON", "COM", "PRN", "AUX", "CLOCK$", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5",
        "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7",
        "LPT8", "LPT9",
    ];
    let mut s: String = name
        .chars()
        .map(|c| if matches!(c, '.' | '/' | '"') { '_' } else { c })
        .collect();
    for r in RESERVED {
        if s.eq_ignore_ascii_case(r) {
            s = format!("_{s}_");
        }
    }
    let exists = |s: &str| {
        let d = saves.join(s);
        d.join("level.dat").is_file() || d.join("level.dat_old").is_file()
    };
    while exists(&s) {
        s.push('-');
    }
    s
}

/// `SimpleDateFormat()` for `en_US`: `M/d/yy h:mm a`, local time.
pub fn format_date(millis: i64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_millis_opt(millis).single() {
        Some(t) => t.format("%-m/%-d/%y %-I:%M %p").to_string(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_level(dir: &Path, name: &str, last: i64) {
        std::fs::create_dir_all(dir).unwrap();
        let mut data = NbtCompound::new();
        data.put("LevelName", NbtTag::String(name.into()));
        data.put("LastPlayed", NbtTag::Long(last));
        data.put("version", NbtTag::Int(ANVIL_VERSION));
        data.put("GameType", NbtTag::Int(1));
        let mut root = NbtCompound::new();
        root.put("Data", NbtTag::Compound(data));
        let mut out = Vec::new();
        mc_nbt::write_compressed(&root, &mut out).unwrap();
        std::fs::write(dir.join("level.dat"), out).unwrap();
    }

    #[test]
    fn lists_sorted_by_last_played_and_renames() {
        let saves = temp("list");
        write_level(&saves.join("a"), "Alpha", 100);
        write_level(&saves.join("b"), "Beta", 300);
        std::fs::create_dir_all(saves.join("junk")).unwrap();
        let l = list_saves(&saves);
        assert_eq!(l.len(), 2, "folders without level.dat are skipped");
        assert_eq!(l[0].file_name, "b");
        assert_eq!(l[0].game_type, 1);
        assert!(!l[0].requires_conversion);
        rename_world(&saves, "a", "Gamma").unwrap();
        assert_eq!(list_saves(&saves)[1].display_name, "Gamma");
        delete_world(&saves, "a").unwrap();
        assert_eq!(list_saves(&saves).len(), 1);
        assert!(delete_world(&saves, "..").is_err());
        let _ = std::fs::remove_dir_all(&saves);
    }

    #[test]
    fn folder_names_are_sanitised_and_unique() {
        let saves = temp("names");
        assert_eq!(folder_for_name(&saves, "  My:World? "), "My_World_");
        assert_eq!(folder_for_name(&saves, "   "), "World");
        assert_eq!(folder_for_name(&saves, "con"), "_con_");
        assert_eq!(folder_for_name(&saves, "lpt9"), "_lpt9_");
        assert_eq!(folder_for_name(&saves, "a.b\"c"), "a_b_c");
        // A folder without level.dat doesn't count as a save.
        std::fs::create_dir_all(saves.join("New World")).unwrap();
        assert_eq!(folder_for_name(&saves, "New World"), "New World");
        write_level(&saves.join("New World"), "x", 0);
        assert_eq!(folder_for_name(&saves, "New World"), "New World-");
        let _ = std::fs::remove_dir_all(&saves);
    }

    #[test]
    fn dates_use_the_short_us_pattern() {
        let s = format_date(0);
        assert!(
            s.contains('/') && (s.ends_with("AM") || s.ends_with("PM")),
            "{s}"
        );
    }
}
