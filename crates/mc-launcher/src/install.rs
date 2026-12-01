//! Putting the game in place, and starting it.
//!
//! The launcher's own files go in the install root
//! (`%APPDATA%\.cheatbreaker-rs`). The game's go in the game directory, the
//! client's `--gameDir`: `%APPDATA%\.minecraft`, the one Mojang's launcher
//! and the Java client use, so the options, worlds, resource packs, servers
//! and CheatBreaker profiles are the same in both clients.
//!
//! ```text
//! <install root>
//!   client\javaw.exe              the native client, from the launcher
//!   client\assets\minecraft\...   the jar's resources: Mojang's jar with
//!                                 CheatBreaker's resources over it
//!   client\pack.png               the jar's own (DefaultResourcePack's icon)
//!   client\installed.json         which client and resources are there
//!   launcher.json                 the launcher's settings
//! <game directory>
//!   assets\indexes\1.7.10.json    Mojang's asset index (--assetsDir) ...
//!   assets\objects\xx\<sha1>      ... and its objects: sounds, music, languages
//!   logs\client.log               the client's output
//!   mc-client-accounts.json       the accounts signed in with
//!   options.txt, saves\, ...      the game's own files
//! ```
//!
//! Mojang's files are never carried by the launcher. They come from Mojang's
//! servers, or from the player's own `.minecraft` when it already has them,
//! and every one is checked against the SHA-1 Mojang publishes for it. In
//! the game directory they are where Mojang's launcher keeps them, so one
//! copy serves both launchers.

use crate::payload::{self, Payload};
use crate::sha1_hex;
use crate::zip::Zip;
pub use mc_client::cpu_profile::CpuProfile;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

/// A file Mojang publishes, with its checksum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// Where it can be fetched, tried in turn.
    pub urls: Vec<String>,
    pub sha1: String,
    pub size: u64,
}

/// The files of one game version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    /// The client jar (`downloads.client`).
    pub jar: Remote,
    /// The asset index (`assetIndex`) and its id (`--assetIndex`).
    pub index: Remote,
    pub index_id: String,
    /// What the index's objects come to (`assetIndex.totalSize`).
    pub objects_size: u64,
    /// Where objects are fetched from, by hash.
    pub objects_url: String,
}

impl Game {
    /// 1.7.10, from its version JSON.
    pub fn v1_7_10() -> Game {
        let jar = "v1/objects/e80d9b3bf5085002218d4be59e668bac718abbc6/client.jar";
        let index = "v1/packages/1863782e33ce7b584fc45b037325a1964e095d3e/1.7.10.json";
        Game {
            jar: Remote {
                urls: vec![
                    format!("https://launcher.mojang.com/{jar}"),
                    format!("https://piston-data.mojang.com/{jar}"),
                ],
                sha1: "e80d9b3bf5085002218d4be59e668bac718abbc6".into(),
                size: 5_256_245,
            },
            index: Remote {
                urls: vec![
                    format!("https://launchermeta.mojang.com/{index}"),
                    format!("https://piston-meta.mojang.com/{index}"),
                ],
                sha1: "1863782e33ce7b584fc45b037325a1964e095d3e".into(),
                size: 72_996,
            },
            index_id: "1.7.10".into(),
            objects_size: 112_396_854,
            objects_url: "https://resources.download.minecraft.net".into(),
        }
    }
}

/// Where everything goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// The install root: the client and the resources the launcher carries.
    pub root: PathBuf,
    /// The client's `--gameDir`, with Mojang's assets in its `assets`.
    pub game_dir: PathBuf,
}

impl Layout {
    /// Everything in one directory.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Layout {
            game_dir: root.clone(),
            root,
        }
    }

    /// The launcher's files in `root`, the game's in `game_dir`.
    pub fn with_game_dir(root: impl Into<PathBuf>, game_dir: impl Into<PathBuf>) -> Self {
        Layout {
            root: root.into(),
            game_dir: game_dir.into(),
        }
    }

    /// The layout `--root` and `--gameDir` ask for: by default the install
    /// root and the Java client's game directory
    /// ([`mc_client::default_game_dir`], `%APPDATA%\.minecraft`). A root
    /// given alone keeps the game there too.
    pub fn from_args(root: Option<PathBuf>, game_dir: Option<PathBuf>) -> Self {
        match (root, game_dir) {
            (Some(root), None) => Layout::new(root),
            (root, game_dir) => Layout::with_game_dir(
                root.unwrap_or_else(Layout::default_root),
                game_dir.unwrap_or_else(mc_client::default_game_dir),
            ),
        }
    }

    /// `%APPDATA%\.cheatbreaker-rs`, or `~/.cheatbreaker-rs` without one.
    pub fn default_root() -> PathBuf {
        std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".cheatbreaker-rs")
    }

    pub fn client_dir(&self) -> PathBuf {
        self.root.join("client")
    }

    /// The client as installed. On Windows it is named `javaw.exe`, the
    /// Java client's process name, which tools that pick Minecraft out by
    /// its process (ExitLag and the like) look for.
    pub fn client_exe(&self) -> PathBuf {
        self.client_dir().join(if cfg!(windows) {
            "javaw.exe"
        } else {
            "mc-client"
        })
    }

    /// The jar's resources, which the client reads as `MC_ASSETS`.
    pub fn resources(&self) -> PathBuf {
        self.client_dir().join("assets")
    }

    /// Mojang's asset directory (`--assetsDir`).
    pub fn assets(&self) -> PathBuf {
        self.game_dir.join("assets")
    }

    pub fn index_file(&self, id: &str) -> PathBuf {
        self.assets().join("indexes").join(format!("{id}.json"))
    }

    pub fn object(&self, hash: &str) -> PathBuf {
        self.assets().join("objects").join(&hash[..2]).join(hash)
    }

    pub fn logs(&self) -> PathBuf {
        self.game_dir.join("logs")
    }

    fn stamp(&self) -> PathBuf {
        self.client_dir().join("installed.json")
    }
}

/// Launchers before this one kept the game's files in the install root,
/// the signed-in accounts among them. When the game directory is another,
/// the accounts move there the first time, unless it has its own already.
/// True when they moved.
pub fn carry_accounts(layout: &Layout) -> io::Result<bool> {
    let file = mc_client::accounts::FILE;
    let (from, to) = (layout.root.join(file), layout.game_dir.join(file));
    if layout.root == layout.game_dir || to.exists() || !from.is_file() {
        return Ok(false);
    }
    std::fs::create_dir_all(&layout.game_dir)?;
    if std::fs::rename(&from, &to).is_err() {
        // Another volume: copied; the old file no longer counts once the
        // game directory has one.
        std::fs::copy(&from, &to)?;
        let _ = std::fs::remove_file(&from);
    }
    Ok(true)
}

/// `%APPDATA%\.minecraft`, where Mojang's launcher keeps the same files.
pub fn vanilla_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join(".minecraft");
    dir.is_dir().then_some(dir)
}

/// Where the client and CheatBreaker's resources come from.
pub trait Source: Send + Sync {
    /// The client executable.
    fn client(&self) -> io::Result<Vec<u8>>;
    /// Names this build of the client (its SHA-1).
    fn client_id(&self) -> String;
    /// CheatBreaker's resources, as paths beside the jar's (`assets/...`,
    /// `pack.png`).
    fn resources(&self) -> Vec<String>;
    fn read_resource(&self, path: &str) -> io::Result<Vec<u8>>;
    /// Names this set of resources.
    fn resources_id(&self) -> String;
}

/// Resources of the reference tree the launcher leaves out: Mojang's own
/// asset index and the Realms library's files, which the client does not
/// read.
pub fn is_carried(path: &str) -> bool {
    !(path.starts_with("assets/indexes/") || path.starts_with("assets/realms/"))
}

impl Source for Payload {
    fn client(&self) -> io::Result<Vec<u8>> {
        self.read_path(payload::CLIENT)
    }

    fn client_id(&self) -> String {
        self.get(payload::CLIENT)
            .map(|e| e.sha1.clone())
            .unwrap_or_default()
    }

    fn resources(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter_map(|e| e.path.strip_prefix(payload::RESOURCES))
            .map(str::to_string)
            .collect()
    }

    fn read_resource(&self, path: &str) -> io::Result<Vec<u8>> {
        self.read_path(&format!("{}{path}", payload::RESOURCES))
    }

    fn resources_id(&self) -> String {
        self.info["resources"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// For development: a built client and the reference tree's resources
/// (`src/main/resources`), all of them.
#[derive(Debug, Clone)]
pub struct DevSource {
    pub client: PathBuf,
    pub resources: PathBuf,
}

/// Every file under `dir`, as `/`-separated paths below it.
pub fn walk(dir: &Path) -> Vec<String> {
    fn go(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = format!("{prefix}{name}");
            match e.file_type() {
                Ok(t) if t.is_dir() => go(&e.path(), &format!("{path}/"), out),
                Ok(_) => out.push(path),
                Err(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    go(dir, "", &mut out);
    out
}

impl Source for DevSource {
    fn client(&self) -> io::Result<Vec<u8>> {
        std::fs::read(&self.client)
    }

    fn client_id(&self) -> String {
        std::fs::read(&self.client)
            .map(|b| sha1_hex(&b))
            .unwrap_or_default()
    }

    fn resources(&self) -> Vec<String> {
        let mut out: Vec<String> = walk(&self.resources.join("assets"))
            .into_iter()
            .map(|p| format!("assets/{p}"))
            .filter(|p| is_carried(p))
            .collect();
        if self.resources.join("pack.png").is_file() {
            out.push("pack.png".into());
        }
        out
    }

    fn read_resource(&self, path: &str) -> io::Result<Vec<u8>> {
        std::fs::read(self.resources.join(path))
    }

    fn resources_id(&self) -> String {
        let mut list = String::new();
        for p in self.resources() {
            let meta = std::fs::metadata(self.resources.join(&p));
            let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let time = meta
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            list.push_str(&format!("{p}:{len}:{time}\n"));
        }
        format!("dev-{}", sha1_hex(list.as_bytes()))
    }
}

/// Fetching a URL's bytes.
pub trait Fetch: Sync {
    fn get(&self, url: &str) -> io::Result<Vec<u8>>;
}

/// Over HTTPS, with the client's WinHTTP client.
pub struct Http(mc_client::http::Client);

impl Http {
    pub fn new() -> io::Result<Self> {
        Ok(Http(mc_client::http::Client::new()?))
    }
}

impl Fetch for Http {
    fn get(&self, url: &str) -> io::Result<Vec<u8>> {
        let (status, body) = self.0.get_bytes(url)?;
        if status == 200 {
            Ok(body)
        } else {
            Err(io::Error::other(format!("HTTP {status}")))
        }
    }
}

/// Which part of the install is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Checking,
    /// Unpacking the client.
    Client,
    /// Fetching and unpacking Mojang's jar.
    Jar,
    /// Unpacking CheatBreaker's resources (progress in files).
    Resources,
    /// The asset index.
    Index,
    /// Sounds, music and languages (progress in bytes).
    Objects,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Stage(Stage),
    Progress { done: u64, total: u64 },
}

/// Why the install stopped.
#[derive(Debug)]
pub enum Error {
    /// A file could not be fetched: which, and why.
    Download(String, String),
    /// A file is not what Mojang published.
    Corrupt(String),
    /// The client is running, so it cannot be replaced.
    GameRunning,
    /// The disk refused: the path, and the error.
    Disk(PathBuf, io::Error),
    /// The launcher's own files are damaged.
    Payload(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Download(what, why) => write!(f, "could not download {what}: {why}"),
            Error::Corrupt(what) => write!(f, "{what} is damaged"),
            Error::GameRunning => f.write_str("the game is running"),
            Error::Disk(path, e) => write!(f, "{}: {e}", path.display()),
            Error::Payload(e) => write!(f, "the launcher's files are damaged: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// How to install.
pub struct Options<'a> {
    pub game: &'a Game,
    /// Check every file's contents, not only that it is there.
    pub repair: bool,
    /// A `.minecraft` to copy Mojang's files from when it has them.
    pub vanilla: Option<PathBuf>,
    pub fetch: &'a dyn Fetch,
    /// Downloads at once.
    pub threads: usize,
}

/// What is in `client\`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Stamp {
    client: String,
    jar: String,
    resources: String,
}

impl Stamp {
    fn load(layout: &Layout) -> Stamp {
        let Ok(text) = std::fs::read(layout.stamp()) else {
            return Stamp::default();
        };
        let v: Value = serde_json::from_slice(&text).unwrap_or(Value::Null);
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        Stamp {
            client: s("client"),
            jar: s("jar"),
            resources: s("resources"),
        }
    }

    fn save(&self, layout: &Layout) -> Result<(), Error> {
        let v = json!({ "client": self.client, "jar": self.jar, "resources": self.resources });
        write_file(&layout.stamp(), v.to_string().as_bytes())
    }
}

/// `rel` under `base`, refusing paths that would leave it.
fn under(base: &Path, rel: &str) -> Result<PathBuf, Error> {
    let bad = rel.is_empty()
        || rel
            .split('/')
            .any(|c| c.is_empty() || c == "." || c == ".." || c.contains([':', '\\']));
    if bad {
        return Err(Error::Payload(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad path {rel}"),
        )));
    }
    Ok(base.join(rel))
}

/// Write through a temporary file, so a half-written file is never left
/// under the real name.
fn write_file(path: &Path, data: &[u8]) -> Result<(), Error> {
    let disk = |e| Error::Disk(path.to_path_buf(), e);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(disk)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    std::fs::write(&part, data).map_err(disk)?;
    std::fs::rename(&part, path).map_err(disk)
}

/// Put a new client in place. A running client cannot be overwritten, but
/// Windows lets it be renamed, so the old one is moved aside and removed
/// the next time.
fn write_client(path: &Path, data: &[u8]) -> Result<(), Error> {
    let old = path.with_extension("old.exe");
    let _ = std::fs::remove_file(&old);
    match write_file(path, data) {
        Err(Error::Disk(_, e)) if e.kind() == io::ErrorKind::PermissionDenied => {
            std::fs::rename(path, &old).map_err(|_| Error::GameRunning)?;
            write_file(path, data)
        }
        r => r,
    }
}

fn remove_dir(dir: &Path) -> Result<(), Error> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(Error::Disk(dir.to_path_buf(), e)),
        _ => Ok(()),
    }
}

/// A Mojang file: from `local` when it is there and right, otherwise
/// downloaded (three tries per URL) and checked.
fn obtain(
    opts: &Options,
    remote: &Remote,
    local: Option<PathBuf>,
    what: &str,
) -> Result<Vec<u8>, Error> {
    let right = |b: &[u8]| b.len() as u64 == remote.size && sha1_hex(b) == remote.sha1;
    if let Some(bytes) = local.and_then(|p| std::fs::read(p).ok())
        && right(&bytes)
    {
        return Ok(bytes);
    }
    let mut why = String::from("no address");
    for url in &remote.urls {
        for attempt in 0..3u64 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(400 * attempt));
            }
            match opts.fetch.get(url) {
                Ok(bytes) if right(&bytes) => return Ok(bytes),
                Ok(_) => why = "it did not match Mojang's checksum".into(),
                Err(e) => why = e.to_string(),
            }
        }
    }
    Err(Error::Download(what.to_string(), why))
}

/// The objects an index lists: hash and size, each hash once.
fn objects_of(index: &[u8]) -> Result<Vec<(String, u64)>, Error> {
    let corrupt = || Error::Corrupt("the asset index".into());
    let v: Value = serde_json::from_slice(index).map_err(|_| corrupt())?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for o in v["objects"].as_object().ok_or_else(corrupt)?.values() {
        let (Some(hash), Some(size)) = (o["hash"].as_str(), o["size"].as_u64()) else {
            return Err(corrupt());
        };
        let hash = hash.to_ascii_lowercase();
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(corrupt());
        }
        if seen.insert(hash.clone()) {
            out.push((hash, size));
        }
    }
    Ok(out)
}

/// The objects not yet in place (with `repair`, also those whose contents
/// are wrong).
fn missing_objects(layout: &Layout, objects: &[(String, u64)], repair: bool) -> Vec<(String, u64)> {
    objects
        .iter()
        .filter(|(hash, size)| {
            let path = layout.object(hash);
            match std::fs::metadata(&path) {
                Ok(m) if m.len() == *size => {
                    repair && std::fs::read(&path).map_or(true, |b| sha1_hex(&b) != *hash)
                }
                _ => true,
            }
        })
        .cloned()
        .collect()
}

/// Fetch `missing` into place on `opts.threads` threads.
fn fetch_objects(
    layout: &Layout,
    missing: &[(String, u64)],
    opts: &Options,
    report: &(dyn Fn(Event) + Sync),
) -> Result<(), Error> {
    let total: u64 = missing.iter().map(|(_, size)| size).sum();
    report(Event::Progress { done: 0, total });
    let next = AtomicUsize::new(0);
    let done = AtomicU64::new(0);
    let stop = AtomicBool::new(false);
    let failure: Mutex<Option<Error>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..opts.threads.max(1) {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let Some((hash, size)) = missing.get(next.fetch_add(1, Ordering::Relaxed))
                    else {
                        break;
                    };
                    let remote = Remote {
                        urls: vec![format!("{}/{}/{hash}", opts.game.objects_url, &hash[..2])],
                        sha1: hash.clone(),
                        size: *size,
                    };
                    let local = opts
                        .vanilla
                        .as_ref()
                        .map(|v| v.join("assets").join("objects").join(&hash[..2]).join(hash));
                    let result = obtain(opts, &remote, local, "a sound or language file")
                        .and_then(|bytes| write_file(&layout.object(hash), &bytes));
                    match result {
                        Ok(()) => {
                            let d = done.fetch_add(*size, Ordering::Relaxed) + size;
                            report(Event::Progress { done: d, total });
                        }
                        Err(e) => {
                            stop.store(true, Ordering::Relaxed);
                            let mut slot = failure.lock().unwrap_or_else(|p| p.into_inner());
                            slot.get_or_insert(e);
                        }
                    }
                }
            });
        }
    });
    match failure.into_inner().unwrap_or_else(|p| p.into_inner()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Put everything in place: the client, the jar's resources with
/// CheatBreaker's over them, and Mojang's asset index and objects. What is
/// already there and right is left alone.
pub fn install(
    layout: &Layout,
    source: &dyn Source,
    opts: &Options,
    report: &(dyn Fn(Event) + Sync),
) -> Result<(), Error> {
    report(Event::Stage(Stage::Checking));
    let game = opts.game;
    let mut stamp = Stamp::load(layout);

    let client_id = source.client_id();
    if opts.repair || stamp.client != client_id || !layout.client_exe().is_file() {
        report(Event::Stage(Stage::Client));
        let bytes = source.client().map_err(Error::Payload)?;
        write_client(&layout.client_exe(), &bytes)?;
        stamp.client = client_id;
        stamp.save(layout)?;
    }

    let resources_id = source.resources_id();
    if opts.repair
        || stamp.jar != game.jar.sha1
        || stamp.resources != resources_id
        || !layout.resources().join("minecraft").is_dir()
    {
        report(Event::Stage(Stage::Jar));
        let local = opts
            .vanilla
            .as_ref()
            .map(|v| v.join("versions").join("1.7.10").join("1.7.10.jar"));
        let jar = obtain(opts, &game.jar, local, "the game (client.jar)")?;
        // From scratch, so nothing the jar or CheatBreaker no longer has
        // stays behind.
        stamp.jar.clear();
        stamp.resources.clear();
        stamp.save(layout)?;
        remove_dir(&layout.resources())?;
        let zip = Zip::parse(&jar).map_err(|_| Error::Corrupt("client.jar".into()))?;
        for e in &zip.entries {
            if e.is_dir() || !(e.name.starts_with("assets/") || e.name == "pack.png") {
                continue;
            }
            let data = zip
                .read(e)
                .map_err(|_| Error::Corrupt("client.jar".into()))?;
            write_file(&under(&layout.client_dir(), &e.name)?, &data)?;
        }
        report(Event::Stage(Stage::Resources));
        let files = source.resources();
        let total = files.len() as u64;
        for (i, path) in files.iter().enumerate() {
            let data = source.read_resource(path).map_err(Error::Payload)?;
            write_file(&under(&layout.client_dir(), path)?, &data)?;
            report(Event::Progress {
                done: i as u64 + 1,
                total,
            });
        }
        stamp.jar = game.jar.sha1.clone();
        stamp.resources = resources_id;
        stamp.save(layout)?;
    }

    report(Event::Stage(Stage::Index));
    let index_file = layout.index_file(&game.index_id);
    let index = match std::fs::read(&index_file) {
        Ok(bytes) if sha1_hex(&bytes) == game.index.sha1 => bytes,
        _ => {
            let local = opts.vanilla.as_ref().map(|v| {
                v.join("assets")
                    .join("indexes")
                    .join(format!("{}.json", game.index_id))
            });
            let bytes = obtain(opts, &game.index, local, "the asset index")?;
            write_file(&index_file, &bytes)?;
            bytes
        }
    };

    report(Event::Stage(Stage::Checking));
    let objects = objects_of(&index)?;
    let missing = missing_objects(layout, &objects, opts.repair);
    report(Event::Stage(Stage::Objects));
    fetch_objects(layout, &missing, opts, report)
}

/// How far from playable the install is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    /// Everything is in place.
    pub ready: bool,
    /// About how much would be downloaded (less when a `.minecraft` has
    /// some of it).
    pub download: u64,
}

/// A quick look (sizes, not contents) at what [`install`] would do.
pub fn summary(layout: &Layout, source: &dyn Source, game: &Game) -> Summary {
    let stamp = Stamp::load(layout);
    let mut ready = stamp.client == source.client_id()
        && layout.client_exe().is_file()
        && stamp.resources == source.resources_id();
    let mut download = 0;
    if stamp.jar != game.jar.sha1 || !layout.resources().join("minecraft").is_dir() {
        ready = false;
        download += game.jar.size;
    }
    let index = std::fs::read(layout.index_file(&game.index_id))
        .ok()
        .filter(|b| sha1_hex(b) == game.index.sha1);
    match index.as_deref().map(objects_of) {
        Some(Ok(objects)) => {
            let missing = missing_objects(layout, &objects, false);
            ready &= missing.is_empty();
            download += missing.iter().map(|(_, size)| size).sum::<u64>();
        }
        _ => {
            ready = false;
            download += game.index.size + game.objects_size;
        }
    }
    Summary { ready, download }
}

/// The client on `layout`'s files, as Mojang's launcher starts a game: in
/// the game directory, with `--gameDir`, `--assetsDir` and `--assetIndex`,
/// and the settings' CPU profile (`--cpuProfile`) and memory in megabytes
/// (`--maxMemory`, see `mc_client::memory`). The jar's resources come
/// through `MC_ASSETS`.
pub fn command(layout: &Layout, game: &Game, cpu: CpuProfile, memory_mb: u64) -> Command {
    let mut cmd = Command::new(layout.client_exe());
    cmd.current_dir(&layout.game_dir)
        .arg("--gameDir")
        .arg(&layout.game_dir)
        .arg("--assetsDir")
        .arg(layout.assets())
        .arg("--assetIndex")
        .arg(&game.index_id)
        .arg("--cpuProfile")
        .arg(cpu.as_str())
        .arg("--maxMemory")
        .arg(memory_mb.to_string())
        .env("MC_ASSETS", layout.resources())
        // Plain text in the log: the client's log colours it otherwise.
        .env("NO_COLOR", "1");
    cmd
}

/// Start the client ([`command`]) without a console window, its output
/// going to `logs\client.log` in the game directory. The session is the
/// one its account file names as last played.
pub fn launch(layout: &Layout, game: &Game, cpu: CpuProfile, memory_mb: u64) -> io::Result<Child> {
    let logs = layout.logs();
    std::fs::create_dir_all(&logs)?;
    let log = std::fs::File::create(logs.join("client.log"))?;
    let mut cmd = command(layout, game, cpu, memory_mb);
    cmd.stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
}

/// The last `lines` lines of the client's log.
pub fn log_tail(layout: &Layout, lines: usize) -> String {
    let text = std::fs::read(layout.logs().join("client.log"))
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let all: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Serves fixed bytes by URL, counting requests.
    struct Fake {
        files: HashMap<String, Vec<u8>>,
        requests: AtomicUsize,
    }

    impl Fetch for Fake {
        fn get(&self, url: &str) -> io::Result<Vec<u8>> {
            self.requests.fetch_add(1, Ordering::Relaxed);
            self.files
                .get(url)
                .cloned()
                .ok_or_else(|| io::Error::other("HTTP 404"))
        }
    }

    struct Carried;

    impl Source for Carried {
        fn client(&self) -> io::Result<Vec<u8>> {
            Ok(b"client v1".to_vec())
        }
        fn client_id(&self) -> String {
            sha1_hex(b"client v1")
        }
        fn resources(&self) -> Vec<String> {
            vec![
                "assets/minecraft/client/logo.png".into(),
                "assets/minecraft/lang/en_US.lang".into(),
            ]
        }
        fn read_resource(&self, path: &str) -> io::Result<Vec<u8>> {
            Ok(format!("cheatbreaker {path}").into_bytes())
        }
        fn resources_id(&self) -> String {
            "r1".into()
        }
    }

    /// A stored-only ZIP of `files`.
    fn jar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let header = out.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&header.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn remote(url: &str, data: &[u8]) -> Remote {
        Remote {
            urls: vec![url.to_string()],
            sha1: sha1_hex(data),
            size: data.len() as u64,
        }
    }

    fn setup(tag: &str) -> (PathBuf, Game, Fake) {
        let root = std::env::temp_dir().join(format!("cb-install-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let jar_bytes = jar(&[
            ("assets/minecraft/lang/en_US.lang", b"vanilla"),
            ("assets/minecraft/textures/blocks/stone.png", b"stone"),
            ("pack.png", b"pack"),
            ("net/minecraft/client/Minecraft.class", b"code"),
        ]);
        let sound = b"ogg data".to_vec();
        let music = b"more ogg data".to_vec();
        let index = json!({ "objects": {
            "minecraft/sounds/a.ogg": { "hash": sha1_hex(&sound), "size": sound.len() },
            "minecraft/music/b.ogg": { "hash": sha1_hex(&music), "size": music.len() },
            "minecraft/sounds/same.ogg": { "hash": sha1_hex(&sound), "size": sound.len() },
        }})
        .to_string()
        .into_bytes();
        let game = Game {
            jar: remote("https://mojang/client.jar", &jar_bytes),
            index: remote("https://mojang/index.json", &index),
            index_id: "1.7.10".into(),
            objects_size: (sound.len() + music.len()) as u64,
            objects_url: "https://res".into(),
        };
        let object_url = |d: &[u8]| {
            let h = sha1_hex(d);
            format!("https://res/{}/{h}", &h[..2])
        };
        let mut files = HashMap::new();
        files.insert("https://mojang/client.jar".to_string(), jar_bytes);
        files.insert("https://mojang/index.json".to_string(), index);
        files.insert(object_url(&sound), sound);
        files.insert(object_url(&music), music);
        let fake = Fake {
            files,
            requests: AtomicUsize::new(0),
        };
        (root, game, fake)
    }

    #[test]
    fn installs_everything_then_leaves_it_alone() {
        let (root, game, fake) = setup("fresh");
        let layout = Layout::new(&root);
        let opts = Options {
            game: &game,
            repair: false,
            vanilla: None,
            fetch: &fake,
            threads: 3,
        };
        assert!(!summary(&layout, &Carried, &game).ready);
        let events = Mutex::new(Vec::new());
        install(&layout, &Carried, &opts, &|e| {
            events.lock().unwrap().push(e)
        })
        .unwrap();

        assert_eq!(std::fs::read(layout.client_exe()).unwrap(), b"client v1");
        let res = layout.resources();
        // CheatBreaker's file wins over the jar's; the jar's others are there.
        assert_eq!(
            std::fs::read(res.join("minecraft/lang/en_US.lang")).unwrap(),
            b"cheatbreaker assets/minecraft/lang/en_US.lang"
        );
        assert_eq!(
            std::fs::read(res.join("minecraft/textures/blocks/stone.png")).unwrap(),
            b"stone"
        );
        assert_eq!(
            std::fs::read(layout.client_dir().join("pack.png")).unwrap(),
            b"pack"
        );
        assert!(
            !layout.client_dir().join("net").exists(),
            "only resources come out of the jar"
        );
        assert_eq!(
            std::fs::read(layout.object(&sha1_hex(b"ogg data"))).unwrap(),
            b"ogg data"
        );
        assert!(layout.index_file("1.7.10").is_file());
        let events = events.into_inner().unwrap();
        assert!(events.contains(&Event::Stage(Stage::Objects)));
        assert!(events.contains(&Event::Progress {
            done: 21,
            total: 21
        }));
        // Two objects (one shared by two names), the jar and the index.
        assert_eq!(fake.requests.load(Ordering::Relaxed), 4);

        let s = summary(&layout, &Carried, &game);
        assert!(s.ready, "{s:?}");
        assert_eq!(s.download, 0);
        install(&layout, &Carried, &opts, &|_| {}).unwrap();
        assert_eq!(
            fake.requests.load(Ordering::Relaxed),
            4,
            "nothing fetched again"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn repair_replaces_a_damaged_object_and_copies_from_minecraft() {
        let (root, game, fake) = setup("repair");
        let layout = Layout::new(root.join("game"));
        // A .minecraft that already has the jar.
        let vanilla = root.join("minecraft");
        let jar_path = vanilla.join("versions/1.7.10/1.7.10.jar");
        std::fs::create_dir_all(jar_path.parent().unwrap()).unwrap();
        std::fs::write(&jar_path, &fake.files["https://mojang/client.jar"]).unwrap();
        let mut opts = Options {
            game: &game,
            repair: false,
            vanilla: Some(vanilla),
            fetch: &fake,
            threads: 2,
        };
        install(&layout, &Carried, &opts, &|_| {}).unwrap();
        assert_eq!(
            fake.requests.load(Ordering::Relaxed),
            3,
            "the jar was copied, not fetched"
        );

        let sound = layout.object(&sha1_hex(b"ogg data"));
        std::fs::write(&sound, b"bad data").unwrap(); // same length, wrong contents
        install(&layout, &Carried, &opts, &|_| {}).unwrap();
        assert_eq!(
            std::fs::read(&sound).unwrap(),
            b"bad data",
            "a quick check only sees sizes"
        );
        opts.repair = true;
        install(&layout, &Carried, &opts, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&sound).unwrap(), b"ogg data");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The launcher's files in the install root; Mojang's in the game
    /// directory, where the client starts.
    #[test]
    fn the_game_directory_gets_mojangs_files_and_the_client_runs_there() {
        let (root, game, fake) = setup("gamedir");
        let layout = Layout::with_game_dir(root.join("cb"), root.join("minecraft"));
        let opts = Options {
            game: &game,
            repair: false,
            vanilla: None,
            fetch: &fake,
            threads: 2,
        };
        install(&layout, &Carried, &opts, &|_| {}).unwrap();
        let exe = layout.client_exe();
        assert!(exe.is_file() && exe.starts_with(root.join("cb")));
        assert!(
            layout
                .resources()
                .join("minecraft/textures/blocks/stone.png")
                .is_file()
        );
        assert!(layout.resources().starts_with(root.join("cb")));
        let gd = root.join("minecraft");
        assert!(gd.join("assets/indexes/1.7.10.json").is_file());
        let h = sha1_hex(b"ogg data");
        assert!(gd.join("assets/objects").join(&h[..2]).join(&h).is_file());
        assert!(!root.join("cb/assets").exists());
        let names: Vec<_> = std::fs::read_dir(&gd)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["assets"], "nothing of the launcher's there");
        assert!(summary(&layout, &Carried, &game).ready);

        let cmd = command(&layout, &game, CpuProfile::IntelHybrid, 4096);
        assert_eq!(cmd.get_program(), exe.as_os_str());
        assert_eq!(cmd.get_current_dir(), Some(gd.as_path()));
        let assets = gd.join("assets");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(
            args,
            [
                std::ffi::OsStr::new("--gameDir"),
                gd.as_os_str(),
                std::ffi::OsStr::new("--assetsDir"),
                assets.as_os_str(),
                std::ffi::OsStr::new("--assetIndex"),
                std::ffi::OsStr::new("1.7.10"),
                std::ffi::OsStr::new("--cpuProfile"),
                std::ffi::OsStr::new("intel"),
                std::ffi::OsStr::new("--maxMemory"),
                std::ffi::OsStr::new("4096"),
            ]
        );
        let resources = layout.resources();
        let mc_assets = cmd
            .get_envs()
            .find(|(k, _)| k.to_str() == Some("MC_ASSETS"))
            .and_then(|(_, v)| v);
        assert_eq!(mc_assets, Some(resources.as_os_str()));
        assert_eq!(layout.logs(), gd.join("logs"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_game_directory_is_minecraft_unless_a_root_comes_alone() {
        let d = Layout::from_args(None, None);
        assert_eq!(d.root, Layout::default_root());
        assert_eq!(d.game_dir, mc_client::default_game_dir());
        assert!(d.game_dir.ends_with(".minecraft") || cfg!(target_os = "macos"));
        assert_eq!(Layout::from_args(Some("x".into()), None), Layout::new("x"));
        assert_eq!(
            Layout::from_args(None, Some("mc".into())),
            Layout::with_game_dir(Layout::default_root(), "mc")
        );
        assert_eq!(
            Layout::from_args(Some("x".into()), Some("mc".into())),
            Layout::with_game_dir("x", "mc")
        );
    }

    #[test]
    fn the_accounts_move_to_the_game_directory_once() {
        let base = std::env::temp_dir().join(format!("cb-install-accounts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let layout = Layout::with_game_dir(base.join("cb"), base.join("minecraft"));
        let file = mc_client::accounts::FILE;
        assert!(!carry_accounts(&layout).unwrap(), "nothing to carry");
        std::fs::create_dir_all(&layout.root).unwrap();
        std::fs::write(layout.root.join(file), b"old").unwrap();
        assert!(carry_accounts(&layout).unwrap());
        assert_eq!(std::fs::read(layout.game_dir.join(file)).unwrap(), b"old");
        assert!(!layout.root.join(file).exists());
        // The game directory's own file is never replaced.
        std::fs::write(layout.root.join(file), b"older").unwrap();
        assert!(!carry_accounts(&layout).unwrap());
        assert_eq!(std::fs::read(layout.game_dir.join(file)).unwrap(), b"old");
        // One directory for both: nothing to do.
        assert!(!carry_accounts(&Layout::new(&layout.root)).unwrap());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_failed_download_says_what_failed() {
        let (root, game, mut fake) = setup("fail");
        fake.files.retain(|url, _| !url.starts_with("https://res/"));
        let layout = Layout::new(&root);
        let opts = Options {
            game: &game,
            repair: false,
            vanilla: None,
            fetch: &fake,
            threads: 2,
        };
        match install(&layout, &Carried, &opts, &|_| {}) {
            Err(Error::Download(what, why)) => {
                assert_eq!(what, "a sound or language file");
                assert!(why.contains("404"), "{why}");
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn paths_cannot_leave_the_install() {
        let base = Path::new("base");
        assert!(under(base, "assets/minecraft/x.png").is_ok());
        for bad in ["../x", "assets/../../x", "C:/x", "a//b", "a\\b", ""] {
            assert!(under(base, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_realms_files_and_mojangs_index_are_not_carried() {
        assert!(is_carried("assets/minecraft/client/logo_108.png"));
        assert!(is_carried("pack.png"));
        assert!(!is_carried("assets/indexes/1.7.10.json"));
        assert!(!is_carried("assets/realms/textures/x.png"));
    }
}
