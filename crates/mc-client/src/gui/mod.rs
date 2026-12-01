//! Screens (`GuiScreen`) and the shared GUI context.
//!
//! A screen receives input in display pixels and draws into a
//! [`DrawList`] each frame. Effects that need offscreen rendering (the
//! panorama) add [`Pass`]es that the application runs before the screen's
//! own list. Navigation is expressed as an [`Action`] the application
//! applies to its screen stack (`Minecraft.displayGuiScreen`).

pub mod cb_menu;
pub mod chat;
pub mod chest;
pub mod container;
pub mod controls;
pub mod cosmetics;
pub mod crafting;
pub mod create_world;
pub mod creative;
pub mod debug_overlay;
pub mod dispenser;
pub mod download_terrain;
pub mod elements;
pub mod fade;
pub mod furnace;
pub mod game_over;
pub mod hud;
pub mod hud_editor;
pub mod ingame_menu;
pub mod inventory;
pub mod items;
pub mod login;
pub mod multiplayer;
pub mod optifine;
pub mod options_screens;
pub mod panorama;
pub mod render_util;
pub mod resource_packs;
pub mod screens;
pub mod select_world;
pub mod shaders;
pub mod widgets;

use crate::assets::Assets;
use mc_render::{CbFont, DrawList, Filter, GuiRenderer, TextureId, VanillaFont};
use std::collections::HashMap;
use std::path::PathBuf;

/// `ScaledResolution`: the vanilla GUI scale for a display size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScaledResolution {
    pub scale_factor: u32,
    pub width: u32,
    pub height: u32,
    pub width_f: f64,
    pub height_f: f64,
}

impl ScaledResolution {
    /// `gui_scale` is the `guiScale` option (0 = auto).
    pub fn new(display_w: u32, display_h: u32, gui_scale: u32, unicode: bool) -> Self {
        let mut sf = 1;
        let limit = if gui_scale == 0 { 1000 } else { gui_scale };
        while sf < limit && display_w / (sf + 1) >= 320 && display_h / (sf + 1) >= 240 {
            sf += 1;
        }
        if unicode && sf % 2 != 0 && sf != 1 {
            sf -= 1;
        }
        let wf = display_w as f64 / sf as f64;
        let hf = display_h as f64 / sf as f64;
        ScaledResolution {
            scale_factor: sf,
            width: wf.ceil() as u32,
            height: hf.ceil() as u32,
            width_f: wf,
            height_f: hf,
        }
    }

    /// Mouse position in scaled units, as `GuiScreen.handleMouseInput`
    /// computes it (integer division, y flipped from LWJGL's bottom-up).
    pub fn mouse(&self, display_w: u32, display_h: u32, px: f32, py: f32) -> (i32, i32) {
        let x = (px.max(0.0) as i64 * self.width as i64 / display_w.max(1) as i64) as i32;
        let gl_y = display_h as i64 - py.max(0.0) as i64 - 1;
        let y =
            self.height as i32 - (gl_y * self.height as i64 / display_h.max(1) as i64) as i32 - 1;
        (x, y)
    }

    /// `AbstractGui.getScaleFactor`: CheatBreaker screens draw in units of
    /// two display pixels whatever the GUI scale (for scales 1–4).
    pub fn cb_scale(&self) -> f32 {
        let s = match self.scale_factor {
            1 => 0.5,
            2 => 1.0,
            3 => 1.5,
            4 => 2.0,
            _ => 1.0,
        };
        1.0 / s
    }
}

/// The fonts CheatBreaker loads in `CheatBreaker.loadFonts`.
pub struct Fonts {
    pub play_bold_22: CbFont,
    pub play_regular_22: CbFont,
    pub play_regular_18: CbFont,
    pub play_regular_14: CbFont,
    pub play_regular_12: CbFont,
    pub play_regular_16: CbFont,
    pub play_bold_18: CbFont,
    pub ubuntu_medium_16: CbFont,
    pub ubuntu_medium_14: CbFont,
    pub roboto_regular_13: CbFont,
    pub roboto_bold_14: CbFont,
    pub roboto_regular_24: CbFont,
    /// `Minecraft.fontRenderer`.
    pub vanilla: VanillaFont,
}

#[derive(Debug, thiserror::Error)]
pub enum GuiError {
    #[error("font {0}: {1}")]
    Font(String, String),
}

/// Load `textures/font/ascii.png` and `font/glyph_sizes.bin`.
pub fn load_vanilla_font(
    assets: &Assets,
    gpu: &mut Gpu,
    unicode: bool,
) -> Result<VanillaFont, GuiError> {
    let res = "minecraft/textures/font/ascii.png";
    let img = assets
        .image(res)
        .map_err(|e| GuiError::Font(res.into(), e.to_string()))?;
    let sizes = assets
        .read("minecraft/font/glyph_sizes.bin")
        .map_err(|e| GuiError::Font("minecraft/font/glyph_sizes.bin".into(), e.to_string()))?;
    let mut f = VanillaFont::new(img.as_raw(), img.width(), img.height(), &sizes, unicode);
    f.ascii_texture = gpu.gui.create_texture(
        gpu.device,
        gpu.queue,
        img.width(),
        img.height(),
        img.as_raw(),
        Filter::Nearest,
    );
    Ok(f)
}

impl Fonts {
    pub fn load(assets: &Assets, gpu: &mut Gpu, unicode: bool) -> Result<Self, GuiError> {
        let vanilla = load_vanilla_font(assets, gpu, unicode)?;
        let mut cache: HashMap<&str, Vec<u8>> = HashMap::new();
        let mut font = |name: &'static str, size: f32| -> Result<CbFont, GuiError> {
            let res = format!("minecraft/client/font/{name}");
            if !cache.contains_key(name) {
                let bytes = assets
                    .read(&res)
                    .map_err(|e| GuiError::Font(res.clone(), e.to_string()))?;
                cache.insert(name, bytes);
            }
            let mut f = CbFont::new(&cache[name], size)
                .map_err(|e| GuiError::Font(res.clone(), e.to_string()))?;
            for (i, sheet) in f.sheets.iter().enumerate() {
                f.textures[i] = gpu.gui.create_texture(
                    gpu.device,
                    gpu.queue,
                    sheet.width,
                    sheet.height,
                    &sheet.rgba,
                    Filter::Nearest,
                );
            }
            Ok(f)
        };
        Ok(Fonts {
            play_bold_22: font("Play-Bold.ttf", 22.0)?,
            play_regular_22: font("Play-Regular.ttf", 22.0)?,
            play_regular_18: font("Play-Regular.ttf", 18.0)?,
            play_regular_14: font("Play-Regular.ttf", 14.0)?,
            play_regular_12: font("Play-Regular.ttf", 12.0)?,
            play_regular_16: font("Play-Regular.ttf", 16.0)?,
            play_bold_18: font("Play-Bold.ttf", 18.0)?,
            ubuntu_medium_16: font("Ubuntu-M.ttf", 16.0)?,
            ubuntu_medium_14: font("Ubuntu-M.ttf", 14.0)?,
            roboto_regular_13: font("Roboto-Regular.ttf", 13.0)?,
            roboto_bold_14: font("Roboto-Bold.ttf", 14.0)?,
            roboto_regular_24: font("Roboto-Regular.ttf", 24.0)?,
            vanilla,
        })
    }
}

/// GPU handles for creating textures from a screen.
pub struct Gpu<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub gui: &'a mut GuiRenderer,
}

/// `TextureManager`: resource path → texture, loaded on first use.
#[derive(Default)]
pub struct Textures {
    map: HashMap<String, (TextureId, u32, u32)>,
    missing: Option<TextureId>,
    /// Textures made from images the game produced rather than read from
    /// the resource packs (downloaded skins and capes), by location.
    dynamic: HashMap<String, (TextureId, u32, u32)>,
    /// The item textures that animate (the items atlas's animated sprites).
    item_sprites: crate::texture_animation::ItemSprites,
    /// The texels seen of each item texture, for the slabs drawn from it.
    opaque: HashMap<TextureId, std::sync::Arc<crate::render::items::OpaqueSpans>>,
    /// Textures read and decoded ahead of their first use.
    preload: Preload,
}

/// The textures [`Textures::start_preload`] reads ahead, by directory, the
/// most wanted in a fight first.
const PRELOAD_DIRS: [&str; 4] = [
    "minecraft/textures/items/",
    "minecraft/textures/models/armor/",
    "minecraft/textures/particle/",
    "minecraft/textures/misc/",
];

/// How much decoded RGBA [`Textures::start_preload`] holds at most (a 512x
/// pack's items alone would take 300 MB).
const PRELOAD_BUDGET: usize = 256 << 20;

/// Textures read from the packs and decoded on a thread of their own, for
/// [`Textures::get_sized`] to take: the first time one is drawn (a sword in
/// a player's hand, a splash potion's particles in a fight) then costs its
/// upload rather than unzipping and decoding a PNG during the frame.
#[derive(Default)]
struct Preload {
    ready: std::sync::Arc<std::sync::Mutex<HashMap<String, Preloaded>>>,
    /// Raised to stop the thread reading for packs no longer in use.
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// A texture [`Preload`] decoded: its image, its `.mcmeta`, and for an
/// item texture the texels seen.
struct Preloaded {
    image: image::RgbaImage,
    meta: Option<Vec<u8>>,
    spans: Option<crate::render::items::OpaqueSpans>,
}

impl Preload {
    fn take(&self, resource: &str) -> Option<Preloaded> {
        self.ready.lock().ok()?.remove(resource)
    }

    fn stop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        *self = Preload::default();
    }
}

/// What [`Textures::get_sized`] needs of an item texture beyond its image:
/// the texels seen, where its slabs can be cut to them.
fn item_spans(
    resource: &str,
    image: &image::RgbaImage,
    blur: bool,
) -> Option<crate::render::items::OpaqueSpans> {
    if blur || !resource.contains("/textures/items/") {
        return None;
    }
    let (w, h) = image.dimensions();
    crate::render::items::OpaqueSpans::new(w, h, image.as_raw())
}

/// The textures of `PRELOAD_DIRS` in the packs and the default resources,
/// in that order of directories, each resource once.
fn preload_list(assets: &Assets) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in PRELOAD_DIRS {
        let inner = dir.strip_prefix("minecraft/").unwrap_or(dir);
        let mut here: Vec<String> = assets
            .packs()
            .iter()
            .flat_map(|p| p.collect_files(inner, ".png"))
            .map(|f| format!("minecraft/{f}"))
            .chain(assets.list(dir).into_iter().filter(|f| f.ends_with(".png")))
            .collect();
        here.sort_by_key(|r| (!fight_texture(r), r.clone()));
        for r in here {
            if seen.insert(r.clone()) {
                out.push(r);
            }
        }
    }
    out
}

/// Whether `resource` is among the textures seen first in a fight.
fn fight_texture(resource: &str) -> bool {
    let name = resource.rsplit('/').next().unwrap_or(resource);
    [
        "sword",
        "potion",
        "bow",
        "arrow",
        "apple",
        "pearl",
        "fishing",
        "beef",
        "porkchop",
        "bread",
        "carrot",
        "potato",
        "diamond_",
        "iron_",
        "chainmail",
        "gold",
        "leather",
        "particles",
        "glint",
    ]
    .iter()
    .any(|k| name.contains(k))
}

impl Textures {
    /// Forget every loaded texture (`TextureManager.onResourceManagerReload`
    /// after the resource packs change), freeing the GPU copies. Downloaded
    /// images stay: reloading a `ThreadDownloadImageData` keeps its image.
    pub fn clear(&mut self, gui: &mut GuiRenderer) {
        for (_, (id, _, _)) in self.map.drain() {
            if Some(id) != self.missing {
                gui.delete(id);
            }
        }
        self.item_sprites.clear();
        self.opaque.clear();
        self.preload.stop();
    }

    /// Read and decode the item, armour, particle and misc textures of the
    /// resource packs in use (and the default ones) on a thread of their
    /// own, up to [`PRELOAD_BUDGET`], for [`Self::get_sized`] to take. A
    /// preload for other packs stops.
    pub fn start_preload(&mut self, assets: &Assets) {
        self.preload.stop();
        let ready = self.preload.ready.clone();
        let stop = self.preload.stop.clone();
        let assets = assets.clone();
        let spawned = std::thread::Builder::new()
            .name("texture preload".into())
            .spawn(move || {
                let start = std::time::Instant::now();
                let mut bytes = 0usize;
                let mut count = 0usize;
                for resource in preload_list(&assets) {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) || bytes > PRELOAD_BUDGET {
                        break;
                    }
                    let Ok(image) = assets.image(&resource) else {
                        continue;
                    };
                    let meta = assets.metadata(&resource);
                    let blur = meta.as_deref().is_some_and(|m| texture_metadata(m).0);
                    let spans = item_spans(&resource, &image, blur);
                    bytes += image.as_raw().len();
                    count += 1;
                    let Ok(mut ready) = ready.lock() else {
                        break;
                    };
                    ready.insert(resource, Preloaded { image, meta, spans });
                }
                tracing::info!(
                    "preloaded {count} textures ({} MB) in {:.0?}",
                    bytes >> 20,
                    start.elapsed()
                );
            });
        if let Err(e) = spawned {
            tracing::warn!("texture preload: {e}");
        }
    }

    /// The texels seen of item texture `id` ([`crate::render::items::OpaqueSpans`]),
    /// where known: the texture is sampled texel by texel (no blur), and
    /// `MCRS_NO_ITEM_TRIM` is not set.
    pub fn opaque_spans(
        &self,
        id: TextureId,
    ) -> Option<std::sync::Arc<crate::render::items::OpaqueSpans>> {
        static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *OFF.get_or_init(|| std::env::var_os("MCRS_NO_ITEM_TRIM").is_some()) {
            return None;
        }
        self.opaque.get(&id).cloned()
    }

    /// The part of an item texture to draw, `[u0, v0, u1, v1]`: the frame of
    /// its strip it is on, the top one for a strip that does not animate.
    pub fn frame_uv(&self, resource: &str, w: u32, h: u32) -> [f32; 4] {
        if w == 0 || h <= w {
            return [0.0, 0.0, 1.0, 1.0];
        }
        let step = w as f32 / h as f32;
        let frame = self.item_sprites.frame(resource) as f32;
        [0.0, frame * step, 1.0, (frame + 1.0) * step]
    }

    /// `TextureMap.updateAnimations` for the items atlas: the clock, the
    /// compass and, with OptiFine's Animated Items, the rest.
    pub fn tick_item_sprites(
        &mut self,
        animated_items: bool,
        world: Option<&crate::texture_animation::ItemSpriteWorld>,
    ) {
        self.item_sprites.tick(animated_items, world);
    }

    /// The texture at `location` from an RGBA image (the upload of a
    /// `ThreadDownloadImageData` on its first bind), replacing any there.
    pub fn set_dynamic(&mut self, gpu: &mut Gpu, location: &str, w: u32, h: u32, rgba: &[u8]) {
        let id = gpu
            .gui
            .create_texture(gpu.device, gpu.queue, w, h, rgba, Filter::Nearest);
        if let Some((old, _, _)) = self.dynamic.insert(location.to_string(), (id, w, h)) {
            gpu.gui.delete(old);
        }
    }

    /// The texture [`Textures::set_dynamic`] made for `location`.
    pub fn dynamic(&self, location: &str) -> Option<TextureId> {
        self.dynamic.get(location).map(|t| t.0)
    }

    /// The texture for `resource` (e.g. `minecraft/client/logo_42.png`), or
    /// vanilla's magenta/black missing texture.
    pub fn get(&mut self, gpu: &mut Gpu, assets: &Assets, resource: &str) -> TextureId {
        self.get_sized(gpu, assets, resource).0
    }

    pub fn get_sized(
        &mut self,
        gpu: &mut Gpu,
        assets: &Assets,
        resource: &str,
    ) -> (TextureId, u32, u32) {
        if let Some(t) = self.map.get(resource) {
            return *t;
        }
        crate::frame_profile::note(|| format!("texture:{resource}"));
        let loaded = match self.preload.take(resource) {
            Some(p) => Ok((p.image, p.meta, Some(p.spans))),
            None => assets
                .image(resource)
                .map(|img| (img, assets.metadata(resource), None)),
        };
        let t = match loaded {
            Ok((img, meta, spans)) => {
                let (w, h) = img.dimensions();
                // An item texture that animates plays its strip.
                self.item_sprites.register(resource, w, h, meta.as_deref());
                // SimpleTexture.loadTexture: the "texture" metadata section.
                let (blur, clamp) = meta.as_deref().map_or((false, false), texture_metadata);
                let filter = if blur {
                    Filter::Linear
                } else {
                    Filter::Nearest
                };
                let id = gpu
                    .gui
                    .create_texture(gpu.device, gpu.queue, w, h, img.as_raw(), filter);
                if clamp {
                    gpu.gui.set_clamp(gpu.device, id, true);
                }
                if let Some(spans) = spans.unwrap_or_else(|| item_spans(resource, &img, blur)) {
                    self.opaque.insert(id, std::sync::Arc::new(spans));
                }
                (id, w, h)
            }
            Err(e) => {
                tracing::warn!("{e}");
                (self.missing(gpu), 16, 16)
            }
        };
        self.map.insert(resource.to_string(), t);
        t
    }

    /// `resource` with each colour channel squared (`c · c / 255`) and its
    /// alpha kept: what `GL_SRC_COLOR, GL_ONE` adds of it, for drawing that
    /// blends by the destination alpha instead (the enchantment glint on
    /// the inventory's player model).
    pub fn squared(&mut self, gpu: &mut Gpu, assets: &Assets, resource: &str) -> TextureId {
        let key = format!("{resource}#squared");
        if let Some(t) = self.map.get(&key) {
            return t.0;
        }
        let t = match assets.image(resource) {
            Ok(mut img) => {
                for p in img.pixels_mut() {
                    for c in &mut p.0[..3] {
                        *c = ((*c as u32 * *c as u32 + 127) / 255) as u8;
                    }
                }
                let (w, h) = img.dimensions();
                let meta = assets.metadata(resource);
                let (blur, clamp) = meta.as_deref().map_or((false, false), texture_metadata);
                let filter = if blur {
                    Filter::Linear
                } else {
                    Filter::Nearest
                };
                let id = gpu
                    .gui
                    .create_texture(gpu.device, gpu.queue, w, h, img.as_raw(), filter);
                if clamp {
                    gpu.gui.set_clamp(gpu.device, id, true);
                }
                (id, w, h)
            }
            Err(e) => {
                tracing::warn!("{e}");
                (self.missing(gpu), 16, 16)
            }
        };
        self.map.insert(key, t);
        t.0
    }

    /// `TextureUtil.missingTexture`: 16×16, magenta and black quarters.
    fn missing(&mut self, gpu: &mut Gpu) -> TextureId {
        if let Some(t) = self.missing {
            return t;
        }
        let mut px = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16 {
            for x in 0..16 {
                let magenta = (x < 8) ^ (y < 8);
                px.extend_from_slice(if magenta {
                    &[248, 0, 248, 255]
                } else {
                    &[0, 0, 0, 255]
                });
            }
        }
        let t = gpu
            .gui
            .create_texture(gpu.device, gpu.queue, 16, 16, &px, Filter::Nearest);
        self.missing = Some(t);
        t
    }
}

/// `TextureMetadataSectionSerializer`: `(blur, clamp)` from the "texture"
/// section of a `.mcmeta`, both false when missing. A file that does not
/// parse counts as having no section, as `SimpleTexture` logs the error and
/// carries on.
pub fn texture_metadata(mcmeta: &[u8]) -> (bool, bool) {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(mcmeta) else {
        return (false, false);
    };
    let Some(section) = v.get("texture").and_then(|s| s.as_object()) else {
        return (false, false);
    };
    let flag = |k: &str| section.get(k).and_then(|b| b.as_bool()).unwrap_or(false);
    (flag("blur"), flag("clamp"))
}

/// Everything a screen may use outside drawing.
pub struct Ctx<'a> {
    pub gpu: Gpu<'a>,
    pub assets: &'a Assets,
    pub textures: &'a mut Textures,
    pub fonts: &'a Fonts,
    /// Sounds requested this frame (`SoundHandler.playSound`), by event.
    pub sounds: &'a mut Vec<String>,
    /// Milliseconds since the epoch (`System.currentTimeMillis`).
    pub now: i64,
    pub settings: &'a mut crate::settings::GameSettings,
    /// The display size in pixels.
    pub display: (u32, u32),
    /// `mc.getSession()`.
    pub session: &'a crate::session::Session,
    /// The accounts the port has signed in with.
    pub accounts: &'a std::sync::Arc<std::sync::Mutex<crate::accounts::AccountStore>>,
    /// `.minecraft` (saves, options, servers).
    pub game_dir: &'a std::path::Path,
    /// `I18n`.
    pub i18n: &'a crate::i18n::I18n,
    /// `Mouse.isButtonDown` for buttons 0–2.
    pub mouse_down: [bool; 3],
    /// The LWJGL code of the key in `key_typed` (`Keyboard.getEventKey`).
    pub key_code: i32,
    /// Ctrl and Shift held (`GuiScreen.isCtrlKeyDown` / `isShiftKeyDown`).
    pub ctrl: bool,
    pub shift: bool,
    /// The LWJGL codes of the keys held down (`Keyboard.isKeyDown`),
    /// whatever the screen.
    pub keys_held: &'a std::collections::HashSet<i32>,
    /// Whether a world is loaded (`mc.theWorld != null`).
    pub in_world: bool,
    /// The block atlas for item icons, once the renderer has one.
    pub items: Option<items::ItemIcons<'a>>,
    /// `mc.thePlayer`, while a world is loaded.
    pub player: Option<&'a mut crate::player::PlayerState>,
    /// How `mc.thePlayer` stands at partial tick 1, for the model the
    /// inventory screens draw.
    pub player_pose: Option<crate::render::player::PlayerPose>,
    /// Its skin and cape (with `Config.isShowCapes`).
    pub player_look: Option<crate::render::player::PlayerLook>,
    /// `ingameGUI.getChatGUI()`, while a world is loaded.
    pub chat: Option<&'a mut chat::GuiNewChat>,
    /// CheatBreaker's mods, global settings and profiles.
    pub cb: &'a mut crate::cb::Cb,
    /// `Minecraft.debugFPS`.
    pub fps: u32,
    /// `ingameGUI.getUpdateCounter()`, which stamps new chat lines.
    pub update_counter: i32,
}

impl Ctx<'_> {
    pub fn texture(&mut self, resource: &str) -> TextureId {
        self.textures.get(&mut self.gpu, self.assets, resource)
    }

    pub fn texture_sized(&mut self, resource: &str) -> (TextureId, u32, u32) {
        self.textures
            .get_sized(&mut self.gpu, self.assets, resource)
    }

    /// `PositionedSoundRecord.func_147674_a(new ResourceLocation(name), 1)`.
    pub fn play(&mut self, sound: &str) {
        self.sounds.push(sound.to_string());
    }

    /// `I18n.format(key)`.
    pub fn tr(&self, key: &str) -> String {
        self.i18n.tr(key)
    }

    pub fn resolution(&self) -> ScaledResolution {
        ScaledResolution::new(
            self.display.0,
            self.display.1,
            self.settings.gui_scale,
            self.fonts.vanilla.unicode,
        )
    }
}

/// Offscreen work recorded by a screen, run before its draw list.
/// A handful are made per frame, so the unboxed `DrawList` costs nothing.
#[allow(clippy::large_enum_variant)]
pub enum Pass {
    /// Draw `list` into render target `target`.
    Draw {
        target: TextureId,
        list: DrawList,
        clear: Option<[f32; 4]>,
    },
    /// `glCopyTexSubImage2D` from one render target to another.
    Copy { src: TextureId, dst: TextureId },
}

/// One frame of drawing.
pub struct Ui<'a, 'b> {
    pub ctx: &'b mut Ctx<'a>,
    pub list: DrawList,
    pub passes: Vec<Pass>,
    pub partial: f32,
}

/// Keys screens react to (`Keyboard.KEY_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
    Backspace,
    Delete,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    F11,
    Other,
}

/// What the application should do after an event.
pub enum Action {
    None,
    /// `displayGuiScreen(new X(this))`: push a screen.
    Open(Box<dyn Screen>),
    /// Replace the current screen (e.g. switching main menu style).
    Replace(Box<dyn Screen>),
    /// `displayGuiScreen(parent)`: go back.
    Back,
    /// `displayGuiScreen(null)`: close every screen; without a world
    /// this opens a fresh title screen.
    CloseAll,
    /// Start a singleplayer world from its save directory.
    LoadWorld(PathBuf),
    /// `launchIntegratedServer` for a new world: create its save, then
    /// load it.
    CreateWorld(Box<crate::level::NewWorld>),
    /// `new GuiConnecting(parent, mc, server)`: leave the world
    /// (`loadWorld(null)`) and connect to a server.
    Connect(Box<crate::servers::ServerData>),
    /// `GuiConnecting` logged in: play on the server
    /// (`NetHandlerPlayClient` takes over the connection).
    JoinServer(Box<multiplayer::Joined>),
    /// Disconnect and return to the title screen.
    Disconnect,
    /// `GuiYesNoCallback.confirmClicked(result, id)`: close this dialog and
    /// report to the screen below it.
    Confirm(bool, i32),
    /// Like `Confirm`, with a value the dialog produced (the edited
    /// `ServerData` of the add-server dialog, say).
    Reply(bool, i32, Box<dyn std::any::Any>),
    /// `Minecraft.shutdown`.
    Quit,
    /// `EntityClientPlayerMP.respawnPlayer` from the death screen, then
    /// `displayGuiScreen(null)`.
    Respawn,
    /// `refreshResources` after a language or unicode-font change: reload
    /// the translations, update the font's unicode flag, save the options
    /// and re-initialise the open screens.
    RefreshResources,
    /// `GuiLanguage`: select a language, then refresh resources.
    SetLanguage(String),
    /// `GuiResourcePacks` Done with a changed selection: go back, save the
    /// options and reload the resources with the new packs.
    ApplyResourcePacks,
    /// `Minecraft.setSession`: play as another account from now on.
    SetSession(crate::session::Session),
}

/// `GuiScreen`.
pub trait Screen {
    /// `initGui`, called on open and on every resize.
    fn init(&mut self, _ctx: &mut Ctx) {}
    /// `updateScreen`, 20 times a second.
    fn tick(&mut self, _ctx: &mut Ctx) {}
    /// `drawScreen`; the mouse is in display pixels.
    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32));
    fn mouse_clicked(&mut self, _ctx: &mut Ctx, _mouse: (f32, f32), _button: u32) -> Action {
        Action::None
    }
    fn mouse_released(&mut self, _ctx: &mut Ctx, _mouse: (f32, f32), _button: u32) -> Action {
        Action::None
    }
    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, _delta: f32) {}
    /// `keyTyped`. The default handles Escape as vanilla does:
    /// `displayGuiScreen(null)`, which closes every screen (and shows the
    /// title screen again when no world is loaded).
    fn key_typed(&mut self, _ctx: &mut Ctx, key: Key, _ch: Option<char>) -> Action {
        if key == Key::Escape {
            Action::CloseAll
        } else {
            Action::None
        }
    }
    /// `doesGuiPauseGame`.
    fn pauses_game(&self) -> bool {
        true
    }
    /// An action decided while drawing (GuiSlot reports clicks from
    /// `drawScreen`); polled by the application after each frame.
    fn take_action(&mut self) -> Action {
        Action::None
    }
    /// `confirmClicked` from a dialog opened by this screen.
    fn confirm(&mut self, _ctx: &mut Ctx, _result: bool, _id: i32) -> Action {
        Action::None
    }
    /// `confirmClicked` with the dialog's result value.
    fn reply(
        &mut self,
        ctx: &mut Ctx,
        result: bool,
        id: i32,
        _data: Box<dyn std::any::Any>,
    ) -> Action {
        self.confirm(ctx, result, id)
    }
    /// `onGuiClosed`: the screen is leaving the stack for good.
    fn removed(&mut self, _ctx: &mut Ctx) {}
    /// Whether this is a title screen (closing it is not allowed).
    fn is_main_menu(&self) -> bool {
        false
    }
    /// `NetHandlerPlayClient.handleTabComplete`: the server's completions,
    /// which only `GuiChat` takes (`func_146406_a`).
    fn tab_completions(&mut self, _ctx: &mut Ctx, _matches: &[String]) {}
    /// `currentScreen instanceof GuiChat` (`GuiNewChat.getChatOpen`).
    fn is_chat(&self) -> bool {
        false
    }
    /// `currentScreen instanceof HudLayoutEditorGui || ModulePlaceGui ||
    /// ProfileCreatorGui`: the HUD mods draw their previews.
    fn is_hud_editor(&self) -> bool {
        false
    }
    /// `currentScreen instanceof HudLayoutEditorGui` alone.
    fn is_layout_editor(&self) -> bool {
        false
    }
    /// `currentScreen instanceof ModulePlaceGui`.
    fn is_module_place(&self) -> bool {
        false
    }
    /// `GuiNewChat.drawChat` draws nothing: the HUD editor's "?" button is
    /// under the mouse (in GUI units).
    fn hides_chat(&self, _mouse: (i32, i32)) -> bool {
        false
    }
    /// The screen draws the one below it first, as the Java screens that
    /// call `parent.drawScreen` do (`ProfileCreatorGui` and
    /// `InputFieldElementPromptGui` over the HUD editor).
    fn draws_parent(&self) -> bool {
        false
    }
    /// `drawScreen` called by the screen above this one (see
    /// [`Screen::draws_parent`]): `mc.currentScreen` is `over`.
    fn draw_under(&mut self, ui: &mut Ui, mouse: (f32, f32), _over: &dyn Screen) {
        self.draw(ui, mouse);
    }
    /// `currentScreen instanceof GuiContainer`.
    fn is_container(&self) -> bool {
        false
    }
    /// `GuiControls.field_152177_g`: when (`Minecraft.getSystemTime`) the
    /// screen last bound a key, so `Minecraft.func_152348_aa` leaves that
    /// press alone. `None` for every screen but `GuiControls`.
    fn key_bound_at(&self) -> Option<i64> {
        None
    }
    /// `currentScreen instanceof GuiGameOver`
    fn is_game_over(&self) -> bool {
        false
    }
    /// `GuiConnecting` waiting for the server: it owns the connection
    /// until `S01PacketJoinGame` arrives.
    fn is_connecting(&self) -> bool {
        false
    }
    /// `currentScreen instanceof GuiContainerCreative` showing a tab other
    /// than the survival inventory (`NetHandlerPlayClient.handleSetSlot`
    /// leaves the player's container alone then).
    fn creative_items_tab(&self) -> bool {
        false
    }
    /// The packets `NetHandlerPlayClient.addToSendQueue` got from this
    /// screen since the last call.
    fn take_packets(&mut self) -> Vec<mc_protocol::play::ClientPacket> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_resolution_matches_vanilla() {
        let r = ScaledResolution::new(854, 480, 0, false);
        assert_eq!((r.scale_factor, r.width, r.height), (2, 427, 240));
        let r = ScaledResolution::new(1920, 1080, 0, false);
        assert_eq!((r.scale_factor, r.width, r.height), (4, 480, 270));
        let r = ScaledResolution::new(1920, 1080, 2, false);
        assert_eq!(r.scale_factor, 2);
        let r = ScaledResolution::new(1280, 720, 0, true);
        assert_eq!(r.scale_factor, 2, "unicode forces an even scale");
        let r = ScaledResolution::new(300, 200, 0, false);
        assert_eq!(r.scale_factor, 1);
    }

    #[test]
    fn cb_scale_is_two_display_pixels() {
        for (w, h) in [(854, 480), (1920, 1080), (1280, 960), (640, 480)] {
            let r = ScaledResolution::new(w, h, 0, false);
            let cb = r.width as f32 / r.cb_scale();
            assert!((cb - w as f32 / 2.0).abs() <= 1.0, "{w}: {cb}");
        }
    }

    #[test]
    fn mouse_maps_to_scaled_units() {
        let r = ScaledResolution::new(854, 480, 0, false);
        assert_eq!(r.mouse(854, 480, 0.0, 0.0), (0, 0));
        assert_eq!(r.mouse(854, 480, 853.0, 479.0), (426, 239));
        assert_eq!(r.mouse(854, 480, 427.0, 240.0), (213, 120));
    }

    #[test]
    fn textures_are_preloaded_fight_ones_first() {
        let root = std::env::temp_dir().join(format!("mcrs-preload-{}", std::process::id()));
        let png = |path: &str, alpha: u8| {
            let p = root.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            let mut img = image::RgbaImage::new(2, 2);
            img.put_pixel(1, 0, image::Rgba([9, 9, 9, alpha]));
            img.save(p).unwrap();
        };
        png("minecraft/textures/items/apple_core.png", 255);
        png("minecraft/textures/items/blaze_rod.png", 255);
        png("minecraft/textures/items/diamond_sword.png", 255);
        png("minecraft/textures/particle/particles.png", 0);
        png("minecraft/textures/blocks/stone.png", 255);
        let assets = Assets::new(&root).unwrap();
        assert_eq!(
            preload_list(&assets),
            [
                "minecraft/textures/items/apple_core.png",
                "minecraft/textures/items/diamond_sword.png",
                "minecraft/textures/items/blaze_rod.png",
                "minecraft/textures/particle/particles.png",
            ]
        );
        let mut textures = Textures::default();
        textures.start_preload(&assets);
        let sword = "minecraft/textures/items/diamond_sword.png";
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let p = loop {
            if let Some(p) = textures.preload.take(sword) {
                break p;
            }
            assert!(std::time::Instant::now() < deadline, "never preloaded");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(p.image.dimensions(), (2, 2));
        // An item: the texels seen, the one at column 1, row 0.
        let spans = p.spans.expect("an item's spans");
        assert_eq!(spans.frames(), 1);
        // Taken once.
        assert!(textures.preload.take(sword).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn texture_metadata_reads_blur_and_clamp() {
        // textures/misc/shadow.png.mcmeta and vignette.png.mcmeta
        let shadow = br#"{ "texture": { "clamp": true } }"#;
        let vignette = br#"{ "texture": { "blur": true } }"#;
        assert_eq!(super::texture_metadata(shadow), (false, true));
        assert_eq!(super::texture_metadata(vignette), (true, false));
        assert_eq!(
            super::texture_metadata(br#"{ "animation": {} }"#),
            (false, false)
        );
        assert_eq!(super::texture_metadata(b"not json"), (false, false));
    }
}
