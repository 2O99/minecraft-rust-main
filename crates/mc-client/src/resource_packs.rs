//! Resource packs: `ResourcePackRepository` and its `Entry`,
//! `FolderResourcePack` / `FileResourcePack`, and CheatBreaker's pack
//! folders (`ResourcePacksFolder`, `PackUtils`).
//!
//! A pack is a `.zip` or a folder holding `pack.mcmeta`; its resources
//! live under `assets/`. Folders without `pack.mcmeta` inside
//! `resourcepacks` are CheatBreaker pack folders and may nest.
//!
//! Listing packs reads only what the list shows: one `stat` per file (from
//! the directory listing), and of a ZIP its directory, `pack.mcmeta` and
//! `pack.png`, kept until the file changes. The packs in use are opened
//! whole ([`PackSource`]), as their textures are read from them.

use crate::zip::ZipArchive;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

/// `ResourcePackRepository.dirResourcepacks`.
pub fn packs_dir(game_dir: &Path) -> PathBuf {
    game_dir.join("resourcepacks")
}

/// An opened pack (`IResourcePack`).
#[derive(Debug, Clone)]
pub enum PackSource {
    Folder(PathBuf),
    Zip(Arc<ZipArchive>),
}

impl PackSource {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        if path.is_dir() {
            Ok(PackSource::Folder(path.to_path_buf()))
        } else {
            Ok(PackSource::Zip(Arc::new(ZipArchive::open(path)?)))
        }
    }

    /// A file by its path inside the pack (`pack.mcmeta`,
    /// `assets/minecraft/…`).
    pub fn read(&self, inner: &str) -> Option<Vec<u8>> {
        match self {
            PackSource::Folder(dir) => std::fs::read(dir.join(inner)).ok(),
            PackSource::Zip(z) => z.read(inner).ok(),
        }
    }

    pub fn has(&self, inner: &str) -> bool {
        match self {
            PackSource::Folder(dir) => dir.join(inner).is_file(),
            PackSource::Zip(z) => z.contains(inner),
        }
    }

    /// `ResUtils.collectFiles` for this pack: the files under
    /// `assets/minecraft/`, by their path below it, that start with
    /// `prefix` and end with `suffix`.
    pub fn collect_files(&self, prefix: &str, suffix: &str) -> Vec<String> {
        const ASSETS: &str = "assets/minecraft/";
        let keep = |p: &str| p.starts_with(prefix) && p.ends_with(suffix);
        match self {
            PackSource::Zip(z) => z
                .names()
                .iter()
                .filter_map(|n| n.strip_prefix(ASSETS))
                .filter(|n| keep(n))
                .map(str::to_string)
                .collect(),
            PackSource::Folder(dir) => {
                let mut out = Vec::new();
                let mut dirs = vec![(dir.join(ASSETS), String::new())];
                while let Some((d, rel)) = dirs.pop() {
                    let Ok(entries) = std::fs::read_dir(&d) else {
                        continue;
                    };
                    for e in entries.flatten() {
                        let name = format!("{rel}{}", e.file_name().to_string_lossy());
                        let path = e.path();
                        if path.is_dir() {
                            dirs.push((path, format!("{name}/")));
                        } else if path.is_file() && keep(&name) {
                            out.push(name);
                        }
                    }
                }
                out.sort();
                out
            }
        }
    }
}

/// A file in a packs folder and what one `stat` says of it (on Windows
/// the directory listing carries it, so listing costs no call per file).
#[derive(Debug, Clone)]
struct Listed {
    path: PathBuf,
    name: String,
    is_dir: bool,
    is_file: bool,
    len: u64,
    /// Milliseconds since the epoch (`File.lastModified`).
    modified: u128,
}

impl Listed {
    fn stat(path: &Path) -> Option<Listed> {
        let m = std::fs::metadata(path).ok()?;
        Some(Listed::new(path.to_path_buf(), &m))
    }

    fn new(path: PathBuf, m: &std::fs::Metadata) -> Listed {
        Listed {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            is_dir: m.is_dir(),
            is_file: m.is_file(),
            len: m.len(),
            modified: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis()),
            path,
        }
    }

    /// A folder holding `pack.mcmeta` (one more `stat`, for folders only).
    fn is_pack_folder(&self) -> bool {
        self.is_dir && self.path.join("pack.mcmeta").is_file()
    }
}

/// `File.listFiles`, sorted by name as the Windows file system lists them,
/// with each file's `stat`.
fn list(dir: &Path) -> Vec<Listed> {
    let mut v: Vec<Listed> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    // A link is followed, as File.isFile / isDirectory do.
                    let m = match e.metadata() {
                        Ok(m) if m.file_type().is_symlink() => std::fs::metadata(e.path()).ok()?,
                        Ok(m) => m,
                        Err(_) => return None,
                    };
                    Some(Listed::new(e.path(), &m))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_cached_key(|l| l.name.to_lowercase());
    v
}

/// `PackUtils.isResourcePack`: a `.zip` with a `pack.mcmeta` entry, or a
/// folder with a `pack.mcmeta` file.
pub fn is_resource_pack(path: &Path) -> bool {
    Listed::stat(path).is_some_and(|l| pack_meta(&l).is_some())
}

/// `PackUtils.isResourcePackDirectory`: a folder that is not a pack.
pub fn is_pack_directory(path: &Path) -> bool {
    path.is_dir() && !path.join("pack.mcmeta").is_file()
}

/// What a pack shows in the list: its description and `pack.png`.
#[derive(Debug)]
struct PackMeta {
    description: String,
    icon: Option<Arc<[u8]>>,
}

/// A ZIP's metadata as last read, while its size and modification time
/// stay the same; `None` for a ZIP that is not a pack.
struct Cached {
    len: u64,
    modified: u128,
    meta: Option<Arc<PackMeta>>,
}

/// The metadata of the ZIPs listed so far, so that listing the packs
/// again (every time the screen opens, and whenever the folder changes)
/// opens only the packs that are new or changed. Shared by the threads
/// that list packs.
fn zip_cache() -> &'static Mutex<HashMap<PathBuf, Cached>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Cached>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

const INVALID_MCMETA: &str = "§cInvalid pack.mcmeta (or missing 'pack' section)";

/// `isResourcePack` and `createEntry`'s reads: the pack's description
/// and icon, or `None` when it is not a pack. A ZIP is read in place
/// ([`crate::zip::read_entries`]: its directory and the two files, not the
/// whole archive), once per version of the file.
fn pack_meta(l: &Listed) -> Option<Arc<PackMeta>> {
    let describe = |mcmeta: Option<Vec<u8>>| {
        mcmeta
            .and_then(|b| description(&String::from_utf8_lossy(&b)))
            .unwrap_or_else(|| INVALID_MCMETA.into())
    };
    if l.is_dir {
        let mcmeta = l.path.join("pack.mcmeta");
        if !mcmeta.is_file() {
            return None;
        }
        return Some(Arc::new(PackMeta {
            description: describe(std::fs::read(mcmeta).ok()),
            icon: std::fs::read(l.path.join("pack.png")).ok().map(Arc::from),
        }));
    }
    if !(l.is_file && l.name.ends_with(".zip")) {
        return None;
    }
    if let Some(c) = zip_cache().lock().ok()?.get(&l.path)
        && c.len == l.len
        && c.modified == l.modified
    {
        return c.meta.clone();
    }
    let meta = match crate::zip::read_entries(&l.path, &["pack.mcmeta", "pack.png"]) {
        Ok(mut found) => {
            let icon = found.pop().flatten().and_then(Result::ok);
            found.pop().flatten().map(|mcmeta| {
                Arc::new(PackMeta {
                    description: describe(mcmeta.ok()),
                    icon: icon.map(Arc::from),
                })
            })
        }
        Err(_) => None,
    };
    if let Ok(mut cache) = zip_cache().lock() {
        cache.insert(
            l.path.clone(),
            Cached {
                len: l.len,
                modified: l.modified,
                meta: meta.clone(),
            },
        );
    }
    meta
}

/// `ResourcePackRepository.Entry`, with its metadata read
/// (`updateResourcePack`). Cheap to clone: the icon is shared.
#[derive(Debug, Clone)]
pub struct Entry {
    pub file: PathBuf,
    /// `getResourcePackName`: the file name.
    pub name: String,
    /// `getTexturePackDescription`, with `§` formatting codes.
    pub description: String,
    /// `pack.png`, if the pack has one (otherwise the default pack's icon
    /// is shown).
    pub icon: Option<Arc<[u8]>>,
    /// `toString`: `name:folder|zip:lastModified`, used for equality.
    key: String,
}

impl PartialEq for Entry {
    fn eq(&self, o: &Self) -> bool {
        self.key == o.key
    }
}

impl Entry {
    /// `PackUtils.createEntry` for a file `isResourcePack` accepts; `None`
    /// for any other.
    pub fn new(file: &Path) -> Option<Entry> {
        Entry::from_listed(&Listed::stat(file)?)
    }

    fn from_listed(l: &Listed) -> Option<Entry> {
        let meta = pack_meta(l)?;
        let kind = if l.is_dir { "folder" } else { "zip" };
        Some(Entry {
            file: l.path.clone(),
            key: format!("{}:{kind}:{}", l.name, l.modified),
            name: l.name.clone(),
            description: meta.description.clone(),
            icon: meta.icon.clone(),
        })
    }

    /// `toString`, which tells two versions of a file apart.
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn source(&self) -> std::io::Result<PackSource> {
        PackSource::open(&self.file)
    }
}

/// `PackMetadataSection`'s description as formatted text, or `None`
/// when `pack.mcmeta` has no `pack` section.
fn description(mcmeta: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(mcmeta).ok()?;
    let d = v.get("pack")?.get("description")?;
    let c = mc_protocol::chat::Component::from_json(d).ok()?;
    Some(c.formatted_text(&|_| None))
}

/// `updateRepositoryEntriesAll`'s filter: a `.zip`, or a folder with
/// `pack.mcmeta`.
fn top_level_candidate(l: &Listed) -> bool {
    (l.is_file && l.name.ends_with(".zip")) || l.is_pack_folder()
}

/// `ResourcePackRepository.updateRepositoryEntriesAll`: the packs directly
/// inside `resourcepacks`.
pub fn scan(dir: &Path) -> Vec<Entry> {
    list(dir)
        .iter()
        .filter(|l| top_level_candidate(l))
        .filter_map(Entry::from_listed)
        .collect()
}

/// `ResourcePacksFolder`: a folder of packs inside `resourcepacks`. Its
/// first sub-folder is always the "Back to …" entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub name: String,
    pub entries: Vec<Entry>,
    pub folders: Vec<Folder>,
}

impl Folder {
    /// `parent` is the name of the folder this one is inside (`None` at
    /// the top level).
    pub fn new(dir: &Path, parent: Option<&str>) -> Folder {
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut f = Folder {
            folders: vec![Folder::back(parent)],
            entries: Vec::new(),
            name,
        };
        for l in list(dir) {
            // A pack (a folder with pack.mcmeta, or a ZIP with it), else a
            // folder of packs.
            if let Some(e) = Entry::from_listed(&l) {
                f.entries.push(e);
            } else if l.is_dir && !l.is_pack_folder() {
                let sub = Folder::new(&l.path, Some(&f.name));
                f.folders.push(sub);
            }
        }
        f
    }

    fn back(parent: Option<&str>) -> Folder {
        Folder {
            name: format!("Back to {}", parent.unwrap_or("Main Folder")),
            entries: Vec::new(),
            folders: Vec::new(),
        }
    }

    /// Every pack in this folder and below.
    pub fn all_entries(&self) -> Vec<&Entry> {
        let mut v: Vec<&Entry> = self.entries.iter().collect();
        for f in &self.folders {
            v.extend(f.all_entries());
        }
        v
    }
}

/// `GuiResourcePacks.refreshPackFolders`: the pack folders directly inside
/// `resourcepacks`.
pub fn scan_folders(dir: &Path) -> Vec<Folder> {
    list(dir)
        .iter()
        .filter(|l| l.is_dir && !l.is_pack_folder())
        .map(|l| Folder::new(&l.path, None))
        .collect()
}

/// `ResourcePackManager.onInit`: the selected packs (`resourcePacks` in
/// `options.txt`, lowest priority first) found at the top level or in any
/// pack folder, the first found by name as the repository and the folders
/// list them. Only the folders are listed: the packs found are the only
/// ones read.
pub fn resolve(game_dir: &Path, names: &[String]) -> Vec<Entry> {
    let dir = packs_dir(game_dir);
    let top = list(&dir);
    let mut folders: Option<Vec<Listed>> = None;
    names
        .iter()
        .filter_map(|n| {
            top.iter()
                .find(|l| &l.name == n && top_level_candidate(l))
                .and_then(Entry::from_listed)
                .or_else(|| {
                    let folders = folders.get_or_insert_with(|| {
                        top.iter()
                            .filter(|l| l.is_dir && !l.is_pack_folder())
                            .cloned()
                            .collect()
                    });
                    folders.iter().find_map(|f| find_in_folder(&f.path, n))
                })
        })
        .collect()
}

/// The pack named `name` in `dir` or below it, in `Folder::all_entries`
/// order: the folder's own packs, then its folders'.
fn find_in_folder(dir: &Path, name: &str) -> Option<Entry> {
    let files = list(dir);
    if let Some(e) = files
        .iter()
        .find(|l| l.name == name)
        .and_then(Entry::from_listed)
    {
        return Some(e);
    }
    files
        .iter()
        .filter(|l| l.is_dir && !l.is_pack_folder())
        .find_map(|l| find_in_folder(&l.path, name))
}

/// The selected packs among packs already listed, as [`resolve`] finds
/// them.
pub fn resolve_in(top: &[Entry], folders: &[Folder], names: &[String]) -> Vec<Entry> {
    names
        .iter()
        .filter_map(|n| {
            top.iter()
                .find(|e| &e.name == n)
                .or_else(|| {
                    folders
                        .iter()
                        .flat_map(|f| f.all_entries())
                        .find(|e| &e.name == n)
                })
                .cloned()
        })
        .collect()
}

/// Everything the resource pack screen lists: the top-level packs, the
/// pack folders and the selected packs among them.
#[derive(Debug, Clone, Default)]
pub struct Repository {
    pub all: Vec<Entry>,
    pub folders: Vec<Folder>,
    /// Lowest priority first, as `names` were.
    pub selected: Vec<Entry>,
}

impl Repository {
    /// Every pack listed, the top level's first.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.all
            .iter()
            .chain(self.folders.iter().flat_map(|f| f.all_entries()))
    }
}

/// One pass over `resourcepacks` for the screen ([`scan`],
/// [`scan_folders`], [`resolve_in`]), dropping cached metadata of the
/// ZIPs no longer there.
pub fn scan_all(dir: &Path, names: &[String]) -> Repository {
    let all = scan(dir);
    let folders = scan_folders(dir);
    let selected = resolve_in(&all, &folders, names);
    let repo = Repository {
        all,
        folders,
        selected,
    };
    let seen: HashSet<&Path> = repo.entries().map(|e| e.file.as_path()).collect();
    if let Ok(mut cache) = zip_cache().lock() {
        cache.retain(|p, _| seen.contains(p.as_path()) || p.exists());
    }
    repo
}

/// The selected packs opened for reading, highest priority first (the
/// order [`crate::assets::Assets::set_packs`] wants).
pub fn sources(game_dir: &Path, names: &[String]) -> Vec<PackSource> {
    resolve(game_dir, names)
        .iter()
        .rev()
        .filter_map(|e| match e.source() {
            Ok(s) => Some(s),
            Err(err) => {
                tracing::warn!("could not open resource pack {}: {err}", e.name);
                None
            }
        })
        .collect()
}

/// A cheap fingerprint of everything under `resourcepacks` that
/// `ResourcePacksWatcher` would report (packs and pack folders, with
/// their modification times and sizes).
pub fn fingerprint(dir: &Path) -> Vec<(PathBuf, u128)> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u128)>) {
        for l in list(dir) {
            let pack_dir = l.is_pack_folder();
            if l.is_dir && !pack_dir {
                out.push((l.path.clone(), l.modified));
                walk(&l.path, out);
            } else if pack_dir || l.path.extension().is_some_and(|e| e == "zip") {
                // The size too: a pack rewritten within the same
                // millisecond is still seen.
                out.push((l.path, l.modified ^ ((l.len as u128) << 64)));
            }
        }
    }
    walk(dir, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zip::tests::make_zip;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-packs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn folder_pack(dir: &Path, desc: &str) {
        std::fs::create_dir_all(dir.join("assets/minecraft/textures")).unwrap();
        std::fs::write(
            dir.join("pack.mcmeta"),
            format!("{{\"pack\":{{\"pack_format\":1,\"description\":{desc}}}}}"),
        )
        .unwrap();
    }

    #[test]
    fn scans_packs_folders_and_descriptions() {
        let gd = temp_dir("scan");
        let d = packs_dir(&gd);
        folder_pack(&d.join("Faithful"), "\"32x §ablocks\"");
        std::fs::write(
            d.join("zipped.zip"),
            make_zip(&[
                (
                    "pack.mcmeta",
                    br#"{"pack":{"description":{"text":"Hi","color":"red"}}}"#,
                ),
                ("assets/minecraft/textures/x.png", b"png"),
            ]),
        )
        .unwrap();
        std::fs::write(d.join("broken.zip"), b"nope").unwrap();
        folder_pack(&d.join("PvP/Sub/Inner"), "\"deep\"");
        std::fs::write(d.join("PvP/nometa.zip"), make_zip(&[("x", b"")])).unwrap();
        folder_pack(&d.join("PvP/Bare"), "1");
        std::fs::write(d.join("PvP/Bare/pack.mcmeta"), "{}").unwrap();

        let top = scan(&d);
        let names: Vec<_> = top.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Faithful", "zipped.zip"]);
        assert_eq!(top[0].description, "32x §ablocks§r");
        assert_eq!(top[1].description, "§cHi§r");
        assert!(top[0].icon.is_none());

        let folders = scan_folders(&d);
        assert_eq!(folders.len(), 1);
        let pvp = &folders[0];
        assert_eq!(pvp.name, "PvP");
        assert_eq!(pvp.folders[0].name, "Back to Main Folder");
        assert_eq!(pvp.entries.len(), 1, "only Bare is a pack");
        assert!(pvp.entries[0].description.starts_with("§cInvalid"));
        let sub = &pvp.folders[1];
        assert_eq!(sub.folders[0].name, "Back to PvP");
        assert_eq!(sub.entries[0].name, "Inner");

        let r = resolve(&gd, &["Inner".into(), "zipped.zip".into(), "gone".into()]);
        let names: Vec<_> = r.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Inner", "zipped.zip"]);
        let src = r[1].source().unwrap();
        assert_eq!(src.read("assets/minecraft/textures/x.png").unwrap(), b"png");
        assert!(fingerprint(&d).len() >= 5);

        // The screen's single pass finds the same, and the same selection.
        let names = ["Inner".to_string(), "zipped.zip".into(), "gone".into()];
        let repo = scan_all(&d, &names);
        assert_eq!(repo.all, top);
        assert_eq!(repo.folders, folders);
        assert_eq!(repo.selected, r);
        assert_eq!(repo.entries().count(), 4);
        let _ = std::fs::remove_dir_all(&gd);
    }

    fn zip_pack(path: &Path, desc: &str, icon: Option<&[u8]>, filler: usize) {
        let mcmeta = format!("{{\"pack\":{{\"pack_format\":1,\"description\":\"{desc}\"}}}}");
        let filler = vec![b'x'; filler];
        let mut files: Vec<(&str, &[u8])> = vec![
            ("assets/minecraft/textures/blocks/stone.png", &filler),
            ("pack.mcmeta", mcmeta.as_bytes()),
        ];
        if let Some(icon) = icon {
            files.push(("pack.png", icon));
        }
        std::fs::write(path, make_zip(&files)).unwrap();
    }

    #[test]
    fn a_changed_pack_is_read_again_and_the_others_come_from_the_cache() {
        let gd = temp_dir("cache");
        let d = packs_dir(&gd);
        std::fs::create_dir_all(&d).unwrap();
        for i in 0..5 {
            zip_pack(
                &d.join(format!("p{i}.zip")),
                &format!("v1 {i}"),
                Some(b"icon"),
                1000,
            );
        }
        let first = scan(&d);
        assert_eq!(first.len(), 5);
        assert!(
            first
                .iter()
                .all(|e| e.icon.as_deref() == Some(&b"icon"[..]))
        );
        // Same files: the same shared icons, read once.
        let again = scan(&d);
        assert!(Arc::ptr_eq(
            again[0].icon.as_ref().unwrap(),
            first[0].icon.as_ref().unwrap()
        ));
        // A rewritten pack (another size) is read again.
        zip_pack(&d.join("p2.zip"), "version two", None, 2000);
        let after = scan(&d);
        assert_eq!(after[2].description, "version two§r");
        assert!(after[2].icon.is_none());
        assert_eq!(after[1].description, "v1 1§r");
        assert!(Arc::ptr_eq(
            after[1].icon.as_ref().unwrap(),
            first[1].icon.as_ref().unwrap()
        ));
        // Gone from the folder, gone from the cache.
        std::fs::remove_file(d.join("p4.zip")).unwrap();
        let repo = scan_all(&d, &[]);
        assert_eq!(repo.all.len(), 4);
        let cache = zip_cache().lock().unwrap();
        assert!(!cache.contains_key(&d.join("p4.zip")));
        drop(cache);
        let _ = std::fs::remove_dir_all(&gd);
    }

    /// Listing 10 to 220 packs of 1 MiB, cold (as the first time the
    /// screen opens) and from the cache, against reading each pack whole
    /// twice as listing did before. Prints the times:
    /// `cargo test -p mc-client --lib many_packs -- --ignored --nocapture`.
    #[test]
    #[ignore = "writes 220 MiB of packs; a benchmark"]
    fn many_packs_list_fast() {
        let gd = temp_dir("many");
        let d = packs_dir(&gd);
        std::fs::create_dir_all(&d).unwrap();
        let png = {
            let img = image::RgbaImage::from_pixel(128, 128, image::Rgba([200, 30, 30, 255]));
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let mut made = 0;
        for n in [10, 50, 100, 220] {
            while made < n {
                zip_pack(
                    &d.join(format!("Pack {made:03}.zip")),
                    "a pack",
                    Some(&png),
                    1 << 20,
                );
                made += 1;
            }
            zip_cache().lock().unwrap().clear();
            let t = std::time::Instant::now();
            let repo = scan_all(&d, &["Pack 003.zip".to_string()]);
            let cold = t.elapsed();
            let t = std::time::Instant::now();
            let warm_repo = scan_all(&d, &["Pack 003.zip".to_string()]);
            let warm = t.elapsed();
            let t = std::time::Instant::now();
            for e in &repo.all {
                for _ in 0..2 {
                    let z = ZipArchive::open(&e.file).unwrap();
                    assert!(z.contains("pack.mcmeta"));
                }
            }
            let whole = t.elapsed();
            assert_eq!(repo.all.len(), n);
            assert_eq!(warm_repo.selected.len(), 1);
            assert!(repo.all.iter().all(|e| e.icon.is_some()));
            println!(
                "{n:>3} packs: cold {:>7.1} ms, cached {:>6.1} ms, reading whole x2 {:>8.1} ms",
                cold.as_secs_f64() * 1e3,
                warm.as_secs_f64() * 1e3,
                whole.as_secs_f64() * 1e3
            );
        }
        let _ = std::fs::remove_dir_all(&gd);
    }
}
