//! Player skins and capes.
//!
//! What CheatBreaker's `AbstractClientPlayer` constructor starts for every
//! player, the client player included:
//!
//! - `SkinManager.func_152790_a`: on the manager's executor, authlib's
//!   `YggdrasilMinecraftSessionService.getTextures` reads the profile's
//!   `textures` property (for another player only when the session
//!   service's signature over it holds); the client player's own profile
//!   has none, so it is fetched (`fillProfileProperties`, unsigned). Back on
//!   the game thread (`Minecraft.func_152344_a`), `func_152789_a` gives the
//!   skin, then the cape, a texture `skins/<hash>`: a
//!   `ThreadDownloadImageData` read from the `assets/skins` cache or
//!   downloaded on a thread of its own, the skin through
//!   `ImageBufferDownload`.
//! - OptiFine's `CapeUtils.downloadCape` (`GlobalSettings.showOptifineCapes`):
//!   `capeof/<name>` from `s.optifine.net`, through `CapeImageBuffer`.
//!
//! A finished texture calls its player back (`func_152121_a`,
//! `setLocationOfCape`); the game drains those, and the images to upload,
//! with [`SkinManager::poll`] each frame. CheatBreaker's own capes and
//! wings come from its WebSocket, which is not ported.

use crate::gui::chat::strip_formatting;
use image::RgbaImage;
use mc_protocol::crypt::RsaPublicKey;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// `yggdrasil_session_pubkey.der` from authlib 1.5.21: the key the session
/// service signs the `textures` property with.
pub const SESSION_PUBLIC_KEY: &[u8] = include_bytes!("yggdrasil_session_pubkey.der");

/// `YggdrasilMinecraftSessionService.WHITELISTED_DOMAINS`
const WHITELISTED_DOMAINS: [&str; 2] = [".minecraft.net", ".mojang.com"];

/// `YggdrasilMinecraftSessionService.BASE_URL + "profile/"`
const PROFILE_URL: &str = "https://sessionserver.mojang.com/session/minecraft/profile/";

/// Where `CapeUtils.downloadCape` looks for a player's cape.
const OPTIFINE_CAPES_URL: &str = "http://s.optifine.net/capes/";

/// How long `insecureProfiles` keeps a fetched profile
/// (`expireAfterWrite(6, HOURS)`).
const PROFILE_CACHE_TIME: Duration = Duration::from_secs(6 * 60 * 60);

/// `MinecraftProfileTexture.Type`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureType {
    Skin,
    Cape,
}

/// `com.mojang.authlib.properties.Property`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    pub value: String,
    pub signature: Option<String>,
}

/// `GameProfile`: the id as 32 lowercase hex digits (none when it is not a
/// UUID), the name, and the properties in the order they came
/// (`PropertyMap` is a `LinkedHashMultimap`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GameProfile {
    pub id: Option<String>,
    pub name: String,
    pub properties: Vec<Property>,
}

/// What `getTextures` returns: the URL of each texture type, and whether
/// the payload also named a type this authlib does not know (Gson reads
/// it as a `null` key, which still makes the map non-empty).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileTextures {
    pub skin: Option<String>,
    pub cape: Option<String>,
    pub unknown: bool,
}

impl ProfileTextures {
    /// `Map.isEmpty`
    pub fn is_empty(&self) -> bool {
        self.skin.is_none() && self.cape.is_none() && !self.unknown
    }
}

/// Why `getTextures` gave nothing back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TexturesError {
    /// `InsecureTextureException`: no signature, or one that does not hold.
    /// `SkinManager` catches it and goes on with no textures.
    Insecure(&'static str),
    /// An exception nothing catches (a `null` URL or one with no host): the
    /// executor's task ends there.
    Aborted,
}

/// `Base64.decodeBase64` (commons-codec): the standard and the URL-safe
/// alphabet, anything else skipped, the first `=` ending the data.
pub fn decode_base64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 2);
    let (mut acc, mut n) = (0u32, 0);
    for &b in s.as_bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = acc << 6 | v as u32;
        n += 1;
        if n == 4 {
            out.extend_from_slice(&[(acc >> 16) as u8, (acc >> 8) as u8, acc as u8]);
            acc = 0;
            n = 0;
        }
    }
    // The bits left over at the end: 12 make a byte, 18 make two.
    match n {
        2 => out.push((acc >> 4) as u8),
        3 => out.extend_from_slice(&[(acc >> 10) as u8, (acc >> 2) as u8]),
        _ => {}
    }
    out
}

/// `FilenameUtils.getBaseName`: the last path segment without its
/// extension (`MinecraftProfileTexture.getHash`).
pub fn base_name(path: &str) -> &str {
    let name = match path.rfind(['/', '\\']) {
        Some(i) => &path[i + 1..],
        None => path,
    };
    match name.rfind('.') {
        Some(i) => &name[..i],
        None => name,
    }
}

/// `new URI(url).getHost()` for a `scheme://authority/…` URL.
fn url_host(url: &str) -> Option<&str> {
    let (_, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match host.rfind(':') {
        Some(i) if !host.ends_with(']') => &host[..i],
        _ => host,
    };
    (!host.is_empty()).then_some(host)
}

/// `isWhitelistedDomain`: `None` where vanilla throws (no host).
fn is_whitelisted_domain(url: &str) -> Option<bool> {
    let host = url_host(url)?;
    Some(WHITELISTED_DOMAINS.iter().any(|d| host.ends_with(d)))
}

/// `YggdrasilMinecraftSessionService.getTextures(profile, requireSecure)`:
/// the first `textures` property, its signature checked with `verify`
/// (`Property.isSignatureValid`) when `require_secure`, decoded from
/// base64 JSON, every URL on a whitelisted domain.
pub fn get_textures(
    profile: &GameProfile,
    require_secure: bool,
    verify: &dyn Fn(&str, &[u8]) -> bool,
) -> Result<ProfileTextures, TexturesError> {
    let Some(property) = profile.properties.iter().find(|p| p.name == "textures") else {
        return Ok(ProfileTextures::default());
    };
    if require_secure {
        let Some(signature) = &property.signature else {
            tracing::error!("Signature is missing from textures payload");
            return Err(TexturesError::Insecure(
                "Signature is missing from textures payload",
            ));
        };
        if !verify(&property.value, &decode_base64(signature)) {
            tracing::error!("Textures payload has been tampered with (signature invalid)");
            return Err(TexturesError::Insecure(
                "Textures payload has been tampered with (signature invalid)",
            ));
        }
    }
    let json = String::from_utf8_lossy(&decode_base64(&property.value)).into_owned();
    if json.trim().is_empty() {
        // Gson reads nothing as a null payload, and getTextures() on it
        // throws.
        return Err(TexturesError::Aborted);
    }
    let undecodable = || {
        tracing::error!("Could not decode textures payload");
        Ok(ProfileTextures::default())
    };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(&json) else {
        return undecodable();
    };
    let textures = match payload.get("textures") {
        None | Some(serde_json::Value::Null) => return Ok(ProfileTextures::default()),
        Some(serde_json::Value::Object(map)) => map,
        Some(_) => return undecodable(),
    };
    let mut out = ProfileTextures::default();
    let mut urls = Vec::new();
    for (kind, texture) in textures {
        let url = match texture {
            serde_json::Value::Object(t) => match t.get("url") {
                None | Some(serde_json::Value::Null) => None,
                Some(serde_json::Value::String(u)) => Some(u.clone()),
                Some(_) => return undecodable(),
            },
            serde_json::Value::Null => None,
            _ => return undecodable(),
        };
        let slot = match kind.as_str() {
            "SKIN" => &mut out.skin,
            "CAPE" => &mut out.cape,
            _ => {
                // An unknown type is a `null` key; a second one is Gson's
                // "duplicate key".
                if out.unknown {
                    return undecodable();
                }
                out.unknown = true;
                urls.push(url);
                continue;
            }
        };
        *slot = url.clone();
        urls.push(url);
    }
    for url in urls {
        // A null URL throws in `new URI`.
        let url = url.ok_or(TexturesError::Aborted)?;
        if !is_whitelisted_domain(&url).ok_or(TexturesError::Aborted)? {
            tracing::error!("Textures payload has been tampered with (non-whitelisted domain)");
            return Ok(ProfileTextures::default());
        }
    }
    Ok(out)
}

/// `PropertyMap.Serializer.deserialize`: an array of `{name, value,
/// signature?}` objects, or the old object of name → array of values.
fn read_properties(json: &serde_json::Value) -> Vec<Property> {
    let mut out = Vec::new();
    match json {
        serde_json::Value::Object(map) => {
            for (name, values) in map {
                if let serde_json::Value::Array(values) = values {
                    for v in values {
                        out.push(Property {
                            name: name.clone(),
                            value: json_string(v),
                            signature: None,
                        });
                    }
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                if let serde_json::Value::Object(o) = item {
                    let field = |k: &str| o.get(k).map(json_string);
                    if let (Some(name), Some(value)) = (field("name"), field("value")) {
                        out.push(Property {
                            name,
                            value,
                            signature: field("signature"),
                        });
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// `JsonElement.getAsString`
fn json_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Where `ThreadDownloadImageData` and the session service are read from.
pub trait Fetch: Send + Sync {
    /// One GET: the status and the body.
    fn get(&self, url: &str) -> io::Result<(u16, Vec<u8>)>;
}

impl Fetch for crate::http::Client {
    fn get(&self, url: &str) -> io::Result<(u16, Vec<u8>)> {
        self.get_bytes(url)
    }
}

/// Answers from files instead of the network: `<dir>/<host>/<path>`
/// (the query left off), 404 where there is none. Capture mode's
/// `--skin-fixtures` uses it to run the whole path without going online.
pub struct DirFetch(pub PathBuf);

impl Fetch for DirFetch {
    fn get(&self, url: &str) -> io::Result<(u16, Vec<u8>)> {
        let (_, rest) = url
            .split_once("://")
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bad URL"))?;
        let rest = rest.split(['?', '#']).next().unwrap_or("");
        let mut path = self.0.clone();
        for part in rest.split('/').filter(|p| !p.is_empty() && *p != "..") {
            path.push(part);
        }
        match std::fs::read(&path) {
            Ok(body) => Ok((200, body)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((404, Vec::new())),
            Err(e) => Err(e),
        }
    }
}

/// A fetcher that never reaches anything (no HTTP client could be made).
struct Offline;

impl Fetch for Offline {
    fn get(&self, _url: &str) -> io::Result<(u16, Vec<u8>)> {
        Err(io::Error::new(
            io::ErrorKind::NotConnected,
            "no HTTP client",
        ))
    }
}

/// How often a profile is asked for again when the session service says
/// "too many requests" (it answers for one profile about every half
/// minute), and how long to wait each time, so the player's own skin is not
/// lost to Steve's.
const PROFILE_RETRIES: u32 = 3;
const PROFILE_RETRY_WAIT: Duration = Duration::from_secs(15);

/// One GET of a profile, asked again while the service answers 429.
fn fetch_profile(fetch: &dyn Fetch, url: &str) -> io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        let (status, body) = fetch.get(url)?;
        if status != 429 || tries == PROFILE_RETRIES {
            return Ok(body);
        }
        tries += 1;
        tracing::info!("The session service is busy; asking for {url} again soon");
        std::thread::sleep(PROFILE_RETRY_WAIT);
    }
}

/// `fillGameProfile(profile, false)`: the profile as the session service
/// has it, properties unsigned (`?unsigned=true`); the profile unchanged
/// when there is no answer, an error, or no such profile.
fn fill_profile_properties(profile: &GameProfile, fetch: &dyn Fetch) -> GameProfile {
    let Some(id) = &profile.id else {
        return profile.clone();
    };
    // The title screen's account list may have just looked the profile up:
    // the session service would refuse to answer again so soon.
    let known = crate::session::undashed_uuid(id).and_then(|u| crate::heads::known_profile(&u));
    let body = match known {
        Some(body) => body,
        None => match fetch_profile(fetch, &format!("{PROFILE_URL}{id}?unsigned=true")) {
            Ok(body) => body,
            Err(e) => {
                tracing::warn!(
                    "Couldn't look up profile properties for {}: {e}",
                    profile.name
                );
                return profile.clone();
            }
        },
    };
    let text = String::from_utf8_lossy(&body);
    if text.trim().is_empty() {
        tracing::debug!(
            "Couldn't fetch profile properties for {} as the profile does not exist",
            profile.name
        );
        return profile.clone();
    }
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        tracing::warn!("Couldn't look up profile properties for {}", profile.name);
        return profile.clone();
    };
    if json
        .get("error")
        .and_then(|e| e.as_str())
        .is_some_and(|e| !e.trim().is_empty())
    {
        tracing::warn!("Couldn't look up profile properties for {}", profile.name);
        return profile.clone();
    }
    GameProfile {
        id: json
            .get("id")
            .and_then(|v| v.as_str())
            .and_then(crate::session::undashed_uuid),
        name: json
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        properties: json
            .get("properties")
            .map(read_properties)
            .unwrap_or_default(),
    }
}

// --- Images -----------------------------------------------------------------

/// Java2D's `mul8table[a][b]`: `a·b/255`, rounded the way `AlphaMath.c`
/// builds it.
fn mul8(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        return 0;
    }
    let inc = (a as u32) << 16 | (a as u32) << 8 | a as u32;
    ((inc + (1 << 23) + inc * (b as u32 - 1)) >> 24) as u8
}

/// Java2D's `div8table[a][b]`: `b·255/a`, at most 255.
fn div8(a: u8, b: u8) -> u8 {
    if b >= a {
        return 255;
    }
    let inc = ((0xffu32 << 24) + a as u32 / 2) / a as u32;
    (((1u32 << 23) + inc * b as u32) >> 24) as u8
}

/// `Graphics.drawImage(src, 0, 0, null)` onto a cleared `TYPE_INT_ARGB`
/// image: source-over onto nothing keeps an opaque pixel, leaves a clear
/// one at 0 (its colour too), and a translucent one goes through the
/// premultiplied tables.
fn draw_onto_clear(dst: &mut RgbaImage, src: &RgbaImage) {
    let w = dst.width().min(src.width());
    let h = dst.height().min(src.height());
    for y in 0..h {
        for x in 0..w {
            let [r, g, b, a] = src.get_pixel(x, y).0;
            let px = match a {
                0 => continue,
                255 => [r, g, b, a],
                _ => [
                    div8(a, mul8(a, r)),
                    div8(a, mul8(a, g)),
                    div8(a, mul8(a, b)),
                    a,
                ],
            };
            dst.put_pixel(x, y, image::Rgba(px));
        }
    }
}

/// `ImageBufferDownload.parseUserSkin`: the skin on a 64×32 canvas (a
/// larger one, doubled until it fits, unless it is 64 wide and 32 or 64
/// high, which is cut to 64×32), the head and body made opaque and the hat
/// layer cleared if nothing in it was transparent (an image saved without
/// alpha).
pub fn parse_user_skin(src: &RgbaImage) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let (mut w, mut h) = (64u32, 32u32);
    if sw != 64 || sh != 32 && sh != 64 {
        while w < sw || h < sh {
            w *= 2;
            h *= 2;
        }
    }
    let mut img = RgbaImage::new(w, h);
    draw_onto_clear(&mut img, src);
    set_area_opaque(&mut img, 0, 0, w / 2, h / 2);
    set_area_transparent(&mut img, w / 2, 0, w, h);
    set_area_opaque(&mut img, 0, h / 2, w, h);
    img
}

/// `setAreaOpaque`
fn set_area_opaque(img: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) {
    for x in x0..x1 {
        for y in y0..y1 {
            img.get_pixel_mut(x, y).0[3] = 255;
        }
    }
}

/// `setAreaTransparent`: only when no pixel of the area is below half
/// alpha (`hasTransparency`).
fn set_area_transparent(img: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) {
    for x in x0..x1 {
        for y in y0..y1 {
            if img.get_pixel(x, y).0[3] < 128 {
                return;
            }
        }
    }
    for x in x0..x1 {
        for y in y0..y1 {
            img.get_pixel_mut(x, y).0[3] = 0;
        }
    }
}

/// `CapeUtils.parseCape`: the cape on a 64×32 canvas, doubled until it
/// covers the image.
pub fn parse_cape(src: &RgbaImage) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let (mut w, mut h) = (64u32, 32u32);
    while w < sw || h < sh {
        w *= 2;
        h *= 2;
    }
    let mut img = RgbaImage::new(w, h);
    draw_onto_clear(&mut img, src);
    img
}

/// `ImageIO.read`: `None` when no reader knows the format, an error when
/// the image is broken.
fn read_image(bytes: &[u8]) -> Result<Option<RgbaImage>, String> {
    let Ok(format) = image::guess_format(bytes) else {
        return Ok(None);
    };
    image::load_from_memory_with_format(bytes, format)
        .map(|i| Some(i.to_rgba8()))
        .map_err(|e| e.to_string())
}

// --- SkinManager --------------------------------------------------------------

/// The player a texture calls back: the `SkinAvailableCallback` or
/// `CapeImageBuffer` holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The client player.
    Local,
    /// Another player, by entity id and name.
    Player { entity_id: i32, name: String },
}

/// Which of the player's textures a callback sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// `locationSkin`
    Skin,
    /// `locationCape`: the profile's cape.
    Cape,
    /// `locationOfCape`: OptiFine's cape.
    OptifineCape,
}

/// A callback: the texture `owner` now draws its `slot` with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub owner: Owner,
    pub slot: Slot,
    pub location: String,
}

/// An image for the texture at `location`, to upload
/// (`ThreadDownloadImageData.func_147640_e` on the first bind).
pub struct Image {
    pub location: String,
    pub image: RgbaImage,
}

/// `ThreadDownloadImageData.imageFound`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Download {
    Loading,
    Found,
    Missing,
}

/// What the executor and the download threads hand back to the game
/// thread.
enum Message {
    /// `func_152790_a`'s task scheduled on the game thread.
    Textures {
        owner: Owner,
        textures: ProfileTextures,
    },
    /// A download ended. `image` is the image `func_147641_a` was given and
    /// `callback` whom it called back (none when it was never reached).
    Downloaded {
        location: String,
        image: Option<RgbaImage>,
        callback: Option<(Owner, Slot)>,
    },
}

/// `func_152790_a(profile, owner, requireSecure)` for the executor.
struct Lookup {
    owner: Owner,
    profile: GameProfile,
    require_secure: bool,
}

/// What a download thread fetches and how it treats the image.
enum Kind {
    /// A `SkinManager` texture: kept in the cache file, a skin through
    /// `ImageBufferDownload`.
    Profile { slot: Slot, file: Option<PathBuf> },
    /// An OptiFine cape: no cache file, `CapeImageBuffer` (an image no
    /// reader knows ends the thread with an exception).
    OptifineCape,
}

static DOWNLOADERS: AtomicUsize = AtomicUsize::new(0);

/// `SkinManager` with the texture manager's view of its textures.
pub struct SkinManager {
    /// `field_152796_d`: `<assets>/skins`.
    cache_dir: PathBuf,
    fetch: Arc<dyn Fetch>,
    /// `Minecraft.getSession().func_148256_e().getId()`, undashed.
    session_id: Arc<Mutex<Option<String>>>,
    /// The textures `TextureManager.mapTextureObjects` holds by location.
    textures: HashMap<String, Download>,
    lookups: Sender<Lookup>,
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    /// Callbacks and images since the last [`SkinManager::poll`].
    callbacks: Vec<Found>,
    ready: Vec<Image>,
}

impl SkinManager {
    /// `new SkinManager(textureManager, new File(fileAssets, "skins"),
    /// sessionService)`, its executor started.
    pub fn new(cache_dir: PathBuf, fetch: Arc<dyn Fetch>, session_id: Option<String>) -> Self {
        let (sender, receiver) = channel();
        let (lookups, jobs) = channel::<Lookup>();
        let session_id = Arc::new(Mutex::new(session_id));
        let key = RsaPublicKey::from_der(SESSION_PUBLIC_KEY).ok();
        {
            let fetch = Arc::clone(&fetch);
            let sender = sender.clone();
            let session_id = Arc::clone(&session_id);
            let spawned = std::thread::Builder::new()
                .name("Skin Manager".into())
                .spawn(move || executor(jobs, sender, fetch, session_id, key));
            if let Err(e) = spawned {
                tracing::warn!("Couldn't start the skin manager: {e}");
            }
        }
        SkinManager {
            cache_dir,
            fetch,
            session_id,
            textures: HashMap::new(),
            lookups,
            sender,
            receiver,
            callbacks: Vec::new(),
            ready: Vec::new(),
        }
    }

    /// A manager with no network: textures come only from the cache.
    pub fn offline(cache_dir: PathBuf) -> Self {
        Self::new(cache_dir, Arc::new(Offline), None)
    }

    /// `Minecraft.setSession`: the profile whose textures are fetched when
    /// its payload has none.
    pub fn set_session_id(&self, id: Option<String>) {
        *self.session_id.lock().unwrap_or_else(|e| e.into_inner()) = id;
    }

    /// The `AbstractClientPlayer` constructor: the profile's textures
    /// (`func_152790_a(profile, this, true)`) unless the name is empty, then
    /// OptiFine's cape when `optifine_capes`
    /// (`GlobalSettings.showOptifineCapes`).
    pub fn player_created(&mut self, owner: Owner, profile: GameProfile, optifine_capes: bool) {
        let name = profile.name.clone();
        if !name.is_empty() {
            let _ = self.lookups.send(Lookup {
                owner: owner.clone(),
                profile,
                require_secure: true,
            });
        }
        if optifine_capes {
            self.download_optifine_cape(owner, &name);
        }
    }

    /// `CapeUtils.downloadCape`: `capeof/<name>` once a download found it,
    /// nothing more once one did not, else a download of its own.
    fn download_optifine_cape(&mut self, owner: Owner, name: &str) {
        // getNameClear
        let name = strip_formatting(name);
        if name.is_empty() || name.contains('\0') {
            return;
        }
        let url = format!("{OPTIFINE_CAPES_URL}{name}.png");
        let location = format!("capeof/{}", base_name(&url));
        match self.textures.get(&location) {
            Some(Download::Found) => {
                self.found(owner, Slot::OptifineCape, location);
                return;
            }
            Some(Download::Missing) => return,
            _ => {}
        }
        self.textures.insert(location.clone(), Download::Loading);
        self.spawn_download(url, location, Kind::OptifineCape, owner, Slot::OptifineCape);
    }

    /// `func_152789_a`: the texture `skins/<hash>`, the owner called back at
    /// once when the texture manager has it, else read from the cache file
    /// or downloaded. `false` where vanilla's task throws (a hash shorter
    /// than two characters), which ends it.
    fn load_profile_texture(&mut self, url: &str, slot: Slot, owner: Owner) -> bool {
        let hash = base_name(url);
        let location = format!("skins/{hash}");
        if self.textures.contains_key(&location) {
            self.found(owner, slot, location);
            return true;
        }
        let Some(prefix) = hash.get(..2) else {
            return false;
        };
        let file = self.cache_dir.join(prefix).join(hash);
        self.textures.insert(location.clone(), Download::Loading);
        // ThreadDownloadImageData.loadTexture: a cached file is read here,
        // on the game thread.
        if file.is_file() {
            match std::fs::read(&file)
                .map_err(|e| e.to_string())
                .and_then(|bytes| read_image(&bytes))
            {
                Ok(image) => {
                    let image = image.map(|i| process(slot, &i));
                    self.finish(location, image, Some((owner, slot)));
                    return true;
                }
                Err(e) => tracing::error!("Couldn't load skin {}: {e}", file.display()),
            }
        }
        self.spawn_download(
            url.to_string(),
            location,
            Kind::Profile {
                slot,
                file: Some(file),
            },
            owner,
            slot,
        );
        true
    }

    /// `func_152433_a`: a "Texture Downloader #n" thread.
    fn spawn_download(&self, url: String, location: String, kind: Kind, owner: Owner, slot: Slot) {
        let fetch = Arc::clone(&self.fetch);
        let sender = self.sender.clone();
        let n = DOWNLOADERS.fetch_add(1, Ordering::Relaxed) + 1;
        let spawned = std::thread::Builder::new()
            .name(format!("Texture Downloader #{n}"))
            .spawn(move || {
                let (image, reached) = download(&*fetch, &url, &kind);
                let _ = sender.send(Message::Downloaded {
                    location,
                    image,
                    callback: reached.then_some((owner, slot)),
                });
            });
        if let Err(e) = spawned {
            tracing::error!("Couldn't download http texture: {e}");
        }
    }

    /// `func_147641_a` and `loadingFinished`: the image kept, `imageFound`
    /// set, the owner called back.
    fn finish(
        &mut self,
        location: String,
        image: Option<RgbaImage>,
        callback: Option<(Owner, Slot)>,
    ) {
        self.textures.insert(
            location.clone(),
            if image.is_some() {
                Download::Found
            } else {
                Download::Missing
            },
        );
        if let Some(image) = image {
            self.ready.push(Image {
                location: location.clone(),
                image,
            });
        }
        if let Some((owner, slot)) = callback {
            self.found(owner, slot, location);
        }
    }

    fn found(&mut self, owner: Owner, slot: Slot, location: String) {
        self.callbacks.push(Found {
            owner,
            slot,
            location,
        });
    }

    /// The game thread's turn (`Minecraft.runGameLoop` running the
    /// scheduled tasks): the textures found since the last call and the
    /// images to upload.
    pub fn poll(&mut self) -> (Vec<Found>, Vec<Image>) {
        while let Ok(m) = self.receiver.try_recv() {
            match m {
                Message::Textures { owner, textures } => {
                    if let Some(url) = &textures.skin
                        && !self.load_profile_texture(url, Slot::Skin, owner.clone())
                    {
                        continue;
                    }
                    if let Some(url) = &textures.cape {
                        self.load_profile_texture(url, Slot::Cape, owner);
                    }
                }
                Message::Downloaded {
                    location,
                    image,
                    callback,
                } => self.finish(location, image, callback),
            }
        }
        (
            std::mem::take(&mut self.callbacks),
            std::mem::take(&mut self.ready),
        )
    }
}

/// The skin through `ImageBufferDownload`; a cape as it is.
fn process(slot: Slot, image: &RgbaImage) -> RgbaImage {
    match slot {
        Slot::Skin => parse_user_skin(image),
        _ => image.clone(),
    }
}

/// A download thread's work: the image handed to `func_147641_a`, and
/// whether it was reached (an answer outside 2xx, a failure, or for an
/// OptiFine cape an image no reader knows, never reach it).
fn download(fetch: &dyn Fetch, url: &str, kind: &Kind) -> (Option<RgbaImage>, bool) {
    tracing::debug!("Downloading http texture from {url}");
    let body = match fetch.get(url) {
        Ok((status, body)) if status / 100 == 2 => body,
        Ok(_) => return (None, false),
        Err(e) => {
            tracing::error!("Couldn't download http texture: {e}");
            return (None, false);
        }
    };
    match kind {
        Kind::Profile { slot, file } => {
            // FileUtils.copyInputStreamToFile, then ImageIO.read of the file.
            if let Some(file) = file
                && let Err(e) = write_cache_file(file, &body)
            {
                tracing::error!("Couldn't download http texture: {e}");
                return (None, false);
            }
            match read_image(&body) {
                Ok(image) => (image.map(|i| process(*slot, &i)), true),
                Err(e) => {
                    tracing::error!("Couldn't download http texture: {e}");
                    (None, false)
                }
            }
        }
        Kind::OptifineCape => match read_image(&body) {
            Ok(Some(image)) => (Some(parse_cape(&image)), true),
            Ok(None) => (None, false),
            Err(e) => {
                tracing::error!("Couldn't download http texture: {e}");
                (None, false)
            }
        },
    }
}

/// `FileUtils.copyInputStreamToFile`: the parent folders made first.
fn write_cache_file(file: &Path, body: &[u8]) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, body)
}

/// The executor (`ThreadPoolExecutor(0, 2, …)` over an unbounded queue: one
/// thread, the lookups in turn) running `func_152790_a`'s task.
fn executor(
    jobs: Receiver<Lookup>,
    sender: Sender<Message>,
    fetch: Arc<dyn Fetch>,
    session_id: Arc<Mutex<Option<String>>>,
    key: Option<RsaPublicKey>,
) {
    let verify = |value: &str, signature: &[u8]| {
        key.as_ref()
            .is_some_and(|k| k.verify_sha1_with_rsa(value.as_bytes(), signature))
    };
    // insecureProfiles, by GameProfile (id and name).
    let mut filled: HashMap<(Option<String>, String), (Instant, GameProfile)> = HashMap::new();
    while let Ok(job) = jobs.recv() {
        let mut textures = match get_textures(&job.profile, job.require_secure, &verify) {
            Ok(t) => t,
            Err(TexturesError::Insecure(_)) => ProfileTextures::default(),
            Err(TexturesError::Aborted) => continue,
        };
        if textures.is_empty() {
            let session = session_id.lock().unwrap_or_else(|e| e.into_inner()).clone();
            // getId().equals(...) on a profile with no id throws.
            let Some(id) = &job.profile.id else {
                continue;
            };
            if session.as_ref() == Some(id) {
                let k = (job.profile.id.clone(), job.profile.name.clone());
                let profile = match filled.get(&k) {
                    Some((at, p)) if at.elapsed() < PROFILE_CACHE_TIME => p.clone(),
                    _ => {
                        let p = fill_profile_properties(&job.profile, &*fetch);
                        filled.insert(k, (Instant::now(), p.clone()));
                        p
                    }
                };
                textures = match get_textures(&profile, false, &verify) {
                    Ok(t) => t,
                    Err(TexturesError::Insecure(_)) => ProfileTextures::default(),
                    Err(TexturesError::Aborted) => continue,
                };
            }
        }
        if sender
            .send(Message::Textures {
                owner: job.owner,
                textures,
            })
            .is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_base64(data: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in data.chunks(3) {
            let n = c
                .iter()
                .enumerate()
                .fold(0u32, |a, (i, &b)| a | (b as u32) << (16 - 8 * i));
            for i in 0..4 {
                if i <= c.len() {
                    s.push(T[(n >> (18 - 6 * i)) as usize & 63] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_fn(w, h, |x, y| image::Rgba(f(x, y)));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mc-skins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn textures_property(payload: &str, signature: Option<&str>) -> Property {
        Property {
            name: "textures".into(),
            value: encode_base64(payload.as_bytes()),
            signature: signature.map(str::to_string),
        }
    }

    const SKIN_URL: &str = "http://textures.minecraft.net/texture/aa11bb22";
    const CAPE_URL: &str = "http://textures.minecraft.net/texture/cc33dd44";
    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn payload(skin: &str, cape: &str) -> String {
        format!(
            r#"{{"timestamp":1,"profileName":"Tester","textures":{{"SKIN":{{"url":"{skin}"}},"CAPE":{{"url":"{cape}"}}}}}}"#
        )
    }

    #[test]
    fn base64_reads_both_alphabets_and_skips_the_rest() {
        assert_eq!(decode_base64("TWFu"), b"Man");
        assert_eq!(decode_base64("TWE="), b"Ma");
        assert_eq!(decode_base64("TQ=="), b"M");
        assert_eq!(decode_base64("TW\r\nFu"), b"Man");
        assert_eq!(decode_base64("+/8="), [0xfb, 0xff]);
        assert_eq!(decode_base64("-_8"), [0xfb, 0xff]);
        // Six bits left over make nothing; the first `=` ends the data.
        assert_eq!(decode_base64("TWFuT"), b"Man");
        assert_eq!(decode_base64("TQ==TWFu"), b"M");
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(decode_base64(&encode_base64(&all)), all);
    }

    #[test]
    fn hashes_and_hosts_come_from_the_url() {
        assert_eq!(base_name(SKIN_URL), "aa11bb22");
        assert_eq!(base_name("http://s.optifine.net/capes/Notch.png"), "Notch");
        assert_eq!(base_name("a/b.c.d"), "b.c");
        assert_eq!(base_name("plain"), "plain");
        assert_eq!(is_whitelisted_domain(SKIN_URL), Some(true));
        assert_eq!(
            is_whitelisted_domain("https://a.mojang.com:443/x?y"),
            Some(true)
        );
        assert_eq!(
            is_whitelisted_domain("http://user@x.minecraft.net/"),
            Some(true)
        );
        assert_eq!(
            is_whitelisted_domain("http://evilminecraft.net/x"),
            Some(false)
        );
        assert_eq!(
            is_whitelisted_domain("http://minecraft.net.evil.com/x"),
            Some(false)
        );
        assert_eq!(is_whitelisted_domain("no host"), None);
        assert_eq!(is_whitelisted_domain("http:///x"), None);
    }

    #[test]
    fn the_session_key_is_mojangs() {
        let key = RsaPublicKey::from_der(SESSION_PUBLIC_KEY).unwrap();
        assert_eq!(format!("{key:?}"), "RsaPublicKey(4096 bits)");
        assert!(!key.verify_sha1_with_rsa(b"textures", &[0x42; 512]));
    }

    #[test]
    fn textures_need_a_signature_that_holds_when_asked() {
        let never = |_: &str, _: &[u8]| false;
        let profile = |p: Property| GameProfile {
            id: Some(ID.into()),
            name: "Tester".into(),
            properties: vec![p],
        };
        let json = payload(SKIN_URL, CAPE_URL);
        let want = ProfileTextures {
            skin: Some(SKIN_URL.into()),
            cape: Some(CAPE_URL.into()),
            unknown: false,
        };
        // No textures at all: nothing, secure or not.
        let bare = GameProfile::default();
        assert_eq!(
            get_textures(&bare, true, &never),
            Ok(ProfileTextures::default())
        );
        // Unsigned.
        let unsigned = profile(textures_property(&json, None));
        assert!(matches!(
            get_textures(&unsigned, true, &never),
            Err(TexturesError::Insecure(_))
        ));
        assert_eq!(get_textures(&unsigned, false, &never), Ok(want.clone()));
        // Signed: the check gets the value and the decoded signature.
        let signed = profile(textures_property(&json, Some(&encode_base64(b"sig!"))));
        assert!(matches!(
            get_textures(&signed, true, &never),
            Err(TexturesError::Insecure(_))
        ));
        let value = signed.properties[0].value.clone();
        let check = move |v: &str, s: &[u8]| v == value && s == b"sig!";
        assert_eq!(get_textures(&signed, true, &check), Ok(want));
        // A URL off the whitelist empties the lot.
        let evil = payload(SKIN_URL, "http://evil.com/cape");
        let evil = profile(textures_property(&evil, None));
        assert_eq!(
            get_textures(&evil, false, &never),
            Ok(ProfileTextures::default())
        );
        // Not JSON, or not the payload's shape: nothing.
        for bad in [
            "{",
            "[1]",
            r#"{"textures":5}"#,
            r#"{"textures":{"SKIN":7}}"#,
        ] {
            let p = profile(textures_property(bad, None));
            assert_eq!(
                get_textures(&p, false, &never),
                Ok(ProfileTextures::default()),
                "{bad}"
            );
        }
        let none = profile(textures_property(r#"{"timestamp":1}"#, None));
        assert_eq!(
            get_textures(&none, false, &never),
            Ok(ProfileTextures::default())
        );
        // What throws in authlib ends the lookup: an empty payload, a
        // texture with no URL, a URL with no host.
        for aborts in [
            "",
            r#"{"textures":{"SKIN":null}}"#,
            r#"{"textures":{"SKIN":{}}}"#,
            r#"{"textures":{"SKIN":{"url":"nowhere"}}}"#,
        ] {
            let p = profile(textures_property(aborts, None));
            assert_eq!(
                get_textures(&p, false, &never),
                Err(TexturesError::Aborted),
                "{aborts}"
            );
        }
        // A type this authlib does not know still counts.
        let other = r#"{"textures":{"ELYTRA":{"url":"http://textures.minecraft.net/texture/ee"}}}"#;
        let p = profile(textures_property(other, None));
        let t = get_textures(&p, false, &never).unwrap();
        assert!(t.unknown && !t.is_empty() && t.skin.is_none());
        // Only the first `textures` property is read.
        let mut two = profile(textures_property(&json, None));
        two.properties.insert(0, textures_property("{", None));
        assert_eq!(
            get_textures(&two, false, &never),
            Ok(ProfileTextures::default())
        );
    }

    #[test]
    fn profiles_read_both_property_shapes() {
        let array = serde_json::json!([
            {"name": "textures", "value": "v", "signature": "s"},
            {"name": "other", "value": "w"},
        ]);
        assert_eq!(
            read_properties(&array),
            vec![
                Property {
                    name: "textures".into(),
                    value: "v".into(),
                    signature: Some("s".into()),
                },
                Property {
                    name: "other".into(),
                    value: "w".into(),
                    signature: None,
                },
            ]
        );
        let object = serde_json::json!({"textures": ["a", "b"]});
        assert_eq!(read_properties(&object).len(), 2);
    }

    #[test]
    fn skins_are_cut_to_64_by_32_and_an_opaque_hat_is_cleared() {
        // A 64×64 skin keeps its top half; everything starts opaque red.
        let red = |_, _| [200, 10, 10, 255];
        let src = image::load_from_memory(&png(64, 64, red))
            .unwrap()
            .to_rgba8();
        let skin = parse_user_skin(&src);
        assert_eq!(skin.dimensions(), (64, 32));
        // The hat (right half of the top) had no transparency: cleared,
        // its colour kept.
        assert_eq!(skin.get_pixel(40, 4).0, [200, 10, 10, 0]);
        assert_eq!(skin.get_pixel(4, 4).0, [200, 10, 10, 255]);
        assert_eq!(skin.get_pixel(40, 20).0, [200, 10, 10, 255]);

        // A hat with a hole keeps its pixels; a hole in the head turns
        // black.
        let holes = |x, y| {
            if (x, y) == (33, 1) || (x, y) == (1, 1) {
                [0, 0, 0, 0]
            } else {
                [10, 200, 10, 255]
            }
        };
        let src = image::load_from_memory(&png(64, 32, holes))
            .unwrap()
            .to_rgba8();
        let skin = parse_user_skin(&src);
        assert_eq!(skin.get_pixel(40, 4).0, [10, 200, 10, 255]);
        assert_eq!(skin.get_pixel(33, 1).0, [0, 0, 0, 0]);
        assert_eq!(skin.get_pixel(1, 1).0, [0, 0, 0, 255]);

        // Larger skins double the canvas until it fits.
        let src = RgbaImage::from_pixel(128, 64, image::Rgba([1, 2, 3, 255]));
        assert_eq!(parse_user_skin(&src).dimensions(), (128, 64));
        let src = RgbaImage::from_pixel(65, 10, image::Rgba([1, 2, 3, 255]));
        assert_eq!(parse_user_skin(&src).dimensions(), (128, 64));
    }

    #[test]
    fn translucent_pixels_go_through_java2ds_tables() {
        assert_eq!(mul8(255, 7), 7);
        assert_eq!(mul8(3, 7), 0);
        assert_eq!(mul8(128, 255), 128);
        assert_eq!(div8(3, 0), 0);
        assert_eq!(div8(128, 64), 128);
        assert_eq!(div8(10, 20), 255);
        // A pixel drawn onto a cleared ARGB image comes back through
        // premultiplied alpha.
        let src = RgbaImage::from_pixel(1, 1, image::Rgba([7, 200, 255, 3]));
        let mut dst = RgbaImage::new(1, 1);
        draw_onto_clear(&mut dst, &src);
        let [_, g, b, a] = dst.get_pixel(0, 0).0;
        assert_eq!((g, b, a), (div8(3, mul8(3, 200)), 255, 3));
        assert_eq!(dst.get_pixel(0, 0).0[0], div8(3, mul8(3, 7)));
    }

    #[test]
    fn capes_get_a_canvas_twice_as_wide_as_high() {
        let src = RgbaImage::from_pixel(46, 22, image::Rgba([9, 9, 9, 255]));
        let cape = parse_cape(&src);
        assert_eq!(cape.dimensions(), (64, 32));
        assert_eq!(cape.get_pixel(45, 21).0, [9, 9, 9, 255]);
        assert_eq!(cape.get_pixel(50, 25).0, [0, 0, 0, 0]);
        let src = RgbaImage::from_pixel(92, 44, image::Rgba([9, 9, 9, 255]));
        assert_eq!(parse_cape(&src).dimensions(), (128, 64));
    }

    #[test]
    fn fixtures_answer_from_a_folder_by_host_and_path() {
        let dir = temp_dir("fixtures");
        let file = dir
            .join("textures.minecraft.net")
            .join("texture")
            .join("aa");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"png").unwrap();
        let f = DirFetch(dir.clone());
        assert_eq!(
            f.get("http://textures.minecraft.net/texture/aa").unwrap(),
            (200, b"png".to_vec())
        );
        assert_eq!(
            f.get("http://textures.minecraft.net/texture/aa?x=1")
                .unwrap()
                .0,
            200
        );
        assert_eq!(
            f.get("http://textures.minecraft.net/texture/bb").unwrap().0,
            404
        );
        // No climbing out of the folder: `..` is left out.
        assert_eq!(
            f.get("http://textures.minecraft.net/../texture/aa")
                .unwrap()
                .0,
            200
        );
        assert_eq!(f.get("http://../../aa").unwrap().0, 404);
        assert!(f.get("not a url").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Fixed answers by URL, and what was asked for.
    #[derive(Default)]
    struct Fake {
        answers: HashMap<String, (u16, Vec<u8>)>,
        asked: Mutex<Vec<String>>,
    }

    impl Fetch for Fake {
        fn get(&self, url: &str) -> io::Result<(u16, Vec<u8>)> {
            self.asked.lock().unwrap().push(url.to_string());
            Ok(self.answers.get(url).cloned().unwrap_or((404, Vec::new())))
        }
    }

    impl Fake {
        fn times(&self, url: &str) -> usize {
            self.asked
                .lock()
                .unwrap()
                .iter()
                .filter(|u| *u == url)
                .count()
        }
    }

    /// Polls until `want` callbacks came (or ten seconds went by), then a
    /// little longer for strays.
    fn settle(m: &mut SkinManager, want: usize) -> (Vec<Found>, Vec<Image>) {
        let (mut found, mut images) = (Vec::new(), Vec::new());
        let deadline = Instant::now() + Duration::from_secs(10);
        while found.len() < want && Instant::now() < deadline {
            let (f, i) = m.poll();
            found.extend(f);
            images.extend(i);
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(150));
        let (f, i) = m.poll();
        found.extend(f);
        images.extend(i);
        (found, images)
    }

    fn local_profile() -> GameProfile {
        GameProfile {
            id: Some(ID.into()),
            name: "Tester".into(),
            properties: Vec::new(),
        }
    }

    fn profile_answer() -> (u16, Vec<u8>) {
        let value = encode_base64(payload(SKIN_URL, CAPE_URL).as_bytes());
        let body = format!(
            r#"{{"id":"{ID}","name":"Tester","properties":[{{"name":"textures","value":"{value}"}}]}}"#
        );
        (200, body.into_bytes())
    }

    /// The title screen's account list looked the profile up a moment ago:
    /// the session service, which would refuse a second look so soon, is
    /// not asked again.
    #[test]
    fn a_profile_just_looked_up_is_not_asked_for_again() {
        let id = "fedcba9876543210fedcba9876543210";
        let value = encode_base64(payload(SKIN_URL, CAPE_URL).as_bytes());
        let body = format!(
            r#"{{"id":"{id}","name":"Other","properties":[{{"name":"textures","value":"{value}"}}]}}"#
        );
        crate::heads::remember_profile(id, body.into_bytes());
        let fake = Fake::default();
        let profile = GameProfile {
            id: Some(id.into()),
            name: "Other".into(),
            properties: Vec::new(),
        };
        let filled = fill_profile_properties(&profile, &fake);
        assert!(filled.properties.iter().any(|p| p.name == "textures"));
        assert_eq!(fake.times(&format!("{PROFILE_URL}{id}?unsigned=true")), 0);
    }

    #[test]
    fn the_client_player_looks_its_own_profile_up() {
        let dir = temp_dir("local");
        let profile_url = format!("{PROFILE_URL}{ID}?unsigned=true");
        let mut fake = Fake::default();
        fake.answers.insert(profile_url.clone(), profile_answer());
        fake.answers
            .insert(SKIN_URL.into(), (200, png(64, 64, |_, _| [1, 2, 3, 255])));
        fake.answers
            .insert(CAPE_URL.into(), (200, png(64, 32, |_, _| [4, 5, 6, 255])));
        let fake = Arc::new(fake);
        let mut m = SkinManager::new(dir.clone(), fake.clone(), Some(ID.into()));
        m.player_created(Owner::Local, local_profile(), true);
        let (found, images) = settle(&mut m, 2);
        let skin = Found {
            owner: Owner::Local,
            slot: Slot::Skin,
            location: "skins/aa11bb22".into(),
        };
        let cape = Found {
            owner: Owner::Local,
            slot: Slot::Cape,
            location: "skins/cc33dd44".into(),
        };
        assert!(found.contains(&skin) && found.contains(&cape), "{found:?}");
        // OptiFine has no cape for the name.
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(fake.times("http://s.optifine.net/capes/Tester.png"), 1);
        let dims: HashMap<_, _> = images
            .iter()
            .map(|i| (i.location.as_str(), i.image.dimensions()))
            .collect();
        assert_eq!(dims["skins/aa11bb22"], (64, 32));
        assert_eq!(dims["skins/cc33dd44"], (64, 32));
        assert!(dir.join("aa").join("aa11bb22").is_file());
        assert!(dir.join("cc").join("cc33dd44").is_file());

        // Again: the textures are there, the profile is remembered and the
        // missing OptiFine cape is not asked for again.
        m.player_created(Owner::Local, local_profile(), true);
        let (found, images) = settle(&mut m, 2);
        assert_eq!(found.len(), 2);
        assert!(images.is_empty());
        assert_eq!(fake.times(&profile_url), 1);
        assert_eq!(fake.times(SKIN_URL), 1);
        assert_eq!(fake.times("http://s.optifine.net/capes/Tester.png"), 1);

        // A new manager reads the cached files instead of downloading.
        let mut fresh = Fake::default();
        fresh.answers.insert(profile_url.clone(), profile_answer());
        let fresh = Arc::new(fresh);
        let mut m = SkinManager::new(dir.clone(), fresh.clone(), Some(ID.into()));
        m.player_created(Owner::Local, local_profile(), false);
        let (found, images) = settle(&mut m, 2);
        assert_eq!(found.len(), 2);
        assert_eq!(images.len(), 2);
        assert_eq!(fresh.times(SKIN_URL), 0);

        // Offline (no session id), nothing is looked up.
        let mut m = SkinManager::new(dir.clone(), fresh.clone(), None);
        m.player_created(Owner::Local, local_profile(), false);
        let (found, _) = settle(&mut m, 0);
        assert!(found.is_empty());
        assert_eq!(fresh.times(&profile_url), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_players_need_signed_textures_and_get_optifine_capes() {
        let dir = temp_dir("other");
        let mut fake = Fake::default();
        fake.answers.insert(
            "http://s.optifine.net/capes/Other.png".into(),
            (200, png(46, 22, |_, _| [7, 7, 7, 255])),
        );
        fake.answers
            .insert(SKIN_URL.into(), (200, b"not an image".to_vec()));
        let fake = Arc::new(fake);
        let mut m = SkinManager::new(dir.clone(), fake.clone(), Some(ID.into()));
        let owner = Owner::Player {
            entity_id: 5,
            name: "Other".into(),
        };
        // Signed with something the session key does not hold for.
        let profile = GameProfile {
            id: Some("ffffffffffffffffffffffffffffffff".into()),
            name: "Other".into(),
            properties: vec![textures_property(
                &payload(SKIN_URL, CAPE_URL),
                Some(&encode_base64(&[1; 512])),
            )],
        };
        m.player_created(owner.clone(), profile.clone(), true);
        let (found, images) = settle(&mut m, 1);
        assert_eq!(
            found,
            vec![Found {
                owner: owner.clone(),
                slot: Slot::OptifineCape,
                location: "capeof/Other".into(),
            }]
        );
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].image.dimensions(), (64, 32));
        assert_eq!(fake.times(SKIN_URL), 0);

        // Another player of that name gets the cape at once; with OptiFine
        // capes off, none.
        let second = Owner::Player {
            entity_id: 6,
            name: "Other".into(),
        };
        m.player_created(second.clone(), profile.clone(), true);
        let (found, _) = settle(&mut m, 1);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].owner, second);
        m.player_created(second, profile, false);
        let (found, _) = settle(&mut m, 0);
        assert!(found.is_empty());
        assert_eq!(fake.times("http://s.optifine.net/capes/Other.png"), 1);

        // A player with no name is not looked up.
        let nameless = GameProfile {
            id: Some(ID.into()),
            name: String::new(),
            properties: Vec::new(),
        };
        m.player_created(Owner::Local, nameless, true);
        let (found, images) = settle(&mut m, 0);
        assert!(found.is_empty(), "{found:?}");
        assert!(images.is_empty());
        // A texture that is not an image still calls back, with nothing
        // to upload (the player keeps steve's look).
        assert!(m.load_profile_texture(SKIN_URL, Slot::Skin, Owner::Local));
        let (found, images) = settle(&mut m, 1);
        assert_eq!(found.len(), 1);
        assert!(images.is_empty());
        // A hash shorter than two characters stops the task.
        assert!(!m.load_profile_texture(
            "http://textures.minecraft.net/texture/a",
            Slot::Skin,
            Owner::Local
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
