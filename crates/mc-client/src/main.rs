//! Minecraft 1.7.10 — native Rust client.
//!
//! ```text
//! mc-client [--gameDir dir] [--assetsDir dir] [--assetIndex name]
//!           [--username name] [--world <save dir> | --server host[:port]]
//!           [--radius N] [--pos x,y,z] [--rot yaw,pitch] [--size WxH]
//!           [--screenshot out.png [--delay ms] [--wait ms] [--mouse x,y]
//!            [--click x,y | --key NAME | --hold NAME,ms]...]
//! ```
//!
//! Without `--world` the client starts on the CheatBreaker title screen
//! (connecting to `--server` at once, as the reference client's
//! `--server`/`--port` arguments do).
//! With it, a 1.7.10 Anvil save is opened read-only and played: the local
//! player walks, mines and builds in it (`mc_client::game`), the chunks
//! around it are meshed with the ported `RenderBlocks`, and the entities,
//! the hand and the block outline are drawn as `EntityRenderer` does.
//!
//! `--screenshot` renders offscreen, writes a PNG and exits; it is how the
//! renderer and the screens are verified without a person at the screen.
//! The clock is simulated: `--delay` milliseconds of ticks pass before the
//! inputs, `--mouse` sets the cursor, each `--click` is a left click
//! followed by 500 ms, each `--key` a key press, and `--hold NAME,ms` holds
//! a key (or `LMB`/`RMB`/`MMB`) down for that long.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glam::Vec3;
use mc_client::assets::Assets;
use mc_client::audio::{Audio, SoundCategory};
use mc_client::entity::WorldEvent;
use mc_client::entity::particle::FxSettings;
use mc_client::entity::player::{EYE_HEIGHT, InputState, PlayerEntity};
use mc_client::frame_profile::{self as profile, Span};
use mc_client::game::{Game, JoinGame, Remote, TickInput, UiRequest};
use mc_client::gui::cb_menu::MainMenu;
use mc_client::gui::chat::{ChatOptions, GuiChat};
use mc_client::gui::chest::GuiChest;
use mc_client::gui::crafting::GuiCrafting;
use mc_client::gui::creative::GuiContainerCreative;
use mc_client::gui::dispenser::GuiDispenser;
use mc_client::gui::download_terrain::GuiDownloadTerrain;
use mc_client::gui::furnace::GuiFurnace;
use mc_client::gui::game_over::GuiGameOver;
use mc_client::gui::hud::{GuiIngame, HudWorld};
use mc_client::gui::ingame_menu::IngameMenu;
use mc_client::gui::inventory::GuiInventory;
use mc_client::gui::items::ItemIcons;
use mc_client::gui::multiplayer::{Connecting, Disconnected, Multiplayer};
use mc_client::gui::{Action, Ctx, Fonts, Gpu, Key, Pass, Screen, Textures, Ui};
use mc_client::i18n::I18n;
use mc_client::level::{EntityMotion, LevelInfo, NewWorld, PlayerPos, Progress, WeatherClock};
use mc_client::net::Connection;
use mc_client::player::{GameType, PlayerState};
use mc_client::render::custom_sky::CustomSky;
use mc_client::render::fog::{self, FogOptions, FogType};
use mc_client::render::sky::{Clouds, SkyOptions};
use mc_client::render::{self, RenderCtx, SceneOpts};
use mc_client::servers::ServerData;
use mc_client::settings::GameSettings;
use mc_client::skins::{GameProfile, Owner, SkinManager};
use mc_client::texture_animation::{self, CustomAnimations, ItemSpriteWorld};
use mc_client::weather::{RainSettings, WeatherState};
use mc_client::workers::{self, Pool};
use mc_client::world_stream::ChunkStream;
use mc_client::world_view::ClientWorld;
use mc_protocol::chat::Component;
use mc_protocol::play::ClientPacket;
use mc_render::atlas::{AtlasAnimations, AtlasSource, TextureAtlas};
use mc_render::backend::{ChunkBuffer, DrawChunk, Renderer, WorldParams};
use mc_render::mesh::{ChunkMesher, ChunkMeshes};
use mc_render::textures::all_icon_names;
use mc_render::{DrawList, Filter, Fog, GuiRenderer, TessRenderer, TextureId};
use mc_world::biome::biome_or_default;
use mc_world::celestial::{self, Weather};
use mc_world::r#gen::WorldGenerator;
use std::collections::{HashMap, HashSet};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

/// Command-line options.
#[derive(Debug, Clone)]
struct Options {
    world: Option<PathBuf>,
    /// `--save`: the `--world` save is written back when it closes, as one
    /// opened from the menu (otherwise it is only read).
    save: bool,
    /// `--server host[:port]`: `GuiConnecting` over the title screen.
    server: Option<String>,
    /// Chunk radius to load and draw; the options' render distance when
    /// not given.
    radius: Option<i32>,
    pos: Option<Vec3>,
    rot: Option<(f32, f32)>,
    size: (u32, u32),
    screenshot: Option<PathBuf>,
    time: Option<i64>,
    game_dir: PathBuf,
    /// `--assetsDir` and `--assetIndex` (`Main`): the launcher's asset
    /// directory and the index in it. Without a directory the launcher's
    /// usual one is searched for.
    assets_dir: Option<PathBuf>,
    asset_index: String,
    username: String,
    /// `--uuid`, `--accessToken` and `--userType` (`Main`): the session a
    /// launcher hands over.
    uuid: Option<String>,
    access_token: Option<String>,
    user_type: String,
    /// A session was given on the command line; otherwise the account
    /// last played as is used.
    session_given: bool,
    delay_ms: i64,
    /// Real milliseconds to keep rendering after the clicks (for screens
    /// waiting on network threads).
    wait_ms: u64,
    mouse: Option<(f32, f32)>,
    /// `--click`, `--key` and `--hold` events, in order.
    inputs: Vec<CaptureInput>,
    /// `--skin-fixtures dir`: the skin manager reads `<dir>/<host>/<path>`
    /// for each URL instead of going online.
    skin_fixtures: Option<PathBuf>,
    /// `--cpuProfile auto|x3d|intel|default` (the launcher's "CPU
    /// Optimization"); none is `default`, which changes nothing.
    cpu_profile: mc_client::cpu_profile::CpuProfile,
    /// `--maxMemory <MB>` (the launcher's "Memory (RAM)"); see
    /// `mc_client::memory`.
    max_memory_mb: Option<u64>,
}

/// A key or mouse button held in capture mode.
#[derive(Debug, Clone, Copy)]
enum Held {
    Key(KeyCode),
    Mouse(u32),
}

/// A simulated input event for capture mode.
#[derive(Debug, Clone)]
enum CaptureInput {
    /// Characters typed into the open screen, one key event each.
    Type(String),
    Click(f32, f32),
    Key(KeyCode),
    Hold(Held, i64),
    /// Pressed and kept down through the screenshot (or a `--release`).
    Press(Held),
    /// Let go of a `--press`.
    Release(Held),
    /// The pointer moves there (display pixels), buttons as they are.
    Move(f32, f32),
    /// The player turns to this yaw and pitch, as the mouse would turn
    /// them (`--rot` only applies when a saved world loads; a server
    /// decides where a joining player looks).
    Look(f32, f32),
}

/// `--key` names: the LWJGL `KEY_*` names of the keys capture mode needs.
fn capture_key(name: &str) -> Option<KeyCode> {
    Some(match name {
        "ESCAPE" => KeyCode::Escape,
        "RETURN" => KeyCode::Enter,
        "BACK" => KeyCode::Backspace,
        "TAB" => KeyCode::Tab,
        "SPACE" => KeyCode::Space,
        "UP" => KeyCode::ArrowUp,
        "DOWN" => KeyCode::ArrowDown,
        "LEFT" => KeyCode::ArrowLeft,
        "RIGHT" => KeyCode::ArrowRight,
        "LSHIFT" => KeyCode::ShiftLeft,
        "RSHIFT" => KeyCode::ShiftRight,
        "LCONTROL" => KeyCode::ControlLeft,
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F5" => KeyCode::F5,
        "F11" => KeyCode::F11,
        "W" => KeyCode::KeyW,
        "A" => KeyCode::KeyA,
        "S" => KeyCode::KeyS,
        "D" => KeyCode::KeyD,
        "Q" => KeyCode::KeyQ,
        "E" => KeyCode::KeyE,
        "T" => KeyCode::KeyT,
        "B" => KeyCode::KeyB,
        "C" => KeyCode::KeyC,
        "1" => KeyCode::Digit1,
        "2" => KeyCode::Digit2,
        "3" => KeyCode::Digit3,
        "4" => KeyCode::Digit4,
        "5" => KeyCode::Digit5,
        "6" => KeyCode::Digit6,
        "7" => KeyCode::Digit7,
        "8" => KeyCode::Digit8,
        "9" => KeyCode::Digit9,
        _ => return None,
    })
}

/// `--hold` names: a `--key` name or a mouse button.
fn capture_held(name: &str) -> Option<Held> {
    Some(match name {
        "LMB" => Held::Mouse(0),
        "RMB" => Held::Mouse(1),
        "MMB" => Held::Mouse(2),
        k => Held::Key(capture_key(k)?),
    })
}

impl Options {
    fn parse() -> Result<Self, String> {
        let mut o = Options {
            world: None,
            save: false,
            server: None,
            radius: None,
            pos: None,
            rot: None,
            size: (854, 480),
            screenshot: None,
            time: None,
            game_dir: mc_client::default_game_dir(),
            assets_dir: None,
            asset_index: "1.7.10".into(),
            username: format!(
                "Player{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() % 1000)
            ),
            uuid: None,
            access_token: None,
            user_type: "legacy".into(),
            session_given: false,
            delay_ms: 2000,
            wait_ms: 0,
            mouse: None,
            inputs: Vec::new(),
            skin_fixtures: None,
            cpu_profile: mc_client::cpu_profile::CpuProfile::Default,
            max_memory_mb: None,
        };
        let mut args = std::env::args().skip(1);
        let floats = |s: String, n: usize| -> Result<Vec<f32>, String> {
            let v: Result<Vec<f32>, _> = s.split(',').map(|p| p.trim().parse::<f32>()).collect();
            match v {
                Ok(v) if v.len() == n => Ok(v),
                _ => Err(format!("expected {n} comma-separated numbers, got `{s}`")),
            }
        };
        while let Some(a) = args.next() {
            let mut val = || args.next().ok_or_else(|| format!("{a} needs a value"));
            match a.as_str() {
                "--world" => o.world = Some(val()?.into()),
                "--save" => o.save = true,
                "--server" => o.server = Some(val()?),
                "--radius" => o.radius = Some(val()?.parse().map_err(|_| "bad --radius")?),
                "--pos" => {
                    let v = floats(val()?, 3)?;
                    o.pos = Some(Vec3::new(v[0], v[1], v[2]));
                }
                "--rot" => {
                    let v = floats(val()?, 2)?;
                    o.rot = Some((v[0], v[1]));
                }
                "--size" => {
                    let s = val()?;
                    let (w, h) = s.split_once('x').ok_or("--size is WxH")?;
                    o.size = (
                        w.parse().map_err(|_| "bad width")?,
                        h.parse().map_err(|_| "bad height")?,
                    );
                }
                "--screenshot" => o.screenshot = Some(val()?.into()),
                "--time" => o.time = Some(val()?.parse().map_err(|_| "bad --time")?),
                "--gameDir" => o.game_dir = val()?.into(),
                "--assetsDir" => o.assets_dir = Some(val()?.into()),
                "--assetIndex" => o.asset_index = val()?,
                "--username" => {
                    o.username = val()?;
                    o.session_given = true;
                }
                "--uuid" => {
                    o.uuid = Some(val()?);
                    o.session_given = true;
                }
                "--accessToken" => {
                    o.access_token = Some(val()?);
                    o.session_given = true;
                }
                "--userType" => o.user_type = val()?,
                "--delay" => o.delay_ms = val()?.parse().map_err(|_| "bad --delay")?,
                "--wait" => o.wait_ms = val()?.parse().map_err(|_| "bad --wait")?,
                "--mouse" => {
                    let v = floats(val()?, 2)?;
                    o.mouse = Some((v[0], v[1]));
                }
                "--click" => {
                    let v = floats(val()?, 2)?;
                    o.inputs.push(CaptureInput::Click(v[0], v[1]));
                }
                "--key" => {
                    let k = val()?;
                    let code = capture_key(&k).ok_or_else(|| format!("unknown --key `{k}`"))?;
                    o.inputs.push(CaptureInput::Key(code));
                }
                "--hold" => {
                    let v = val()?;
                    let (name, ms) = v.split_once(',').ok_or("--hold is NAME,ms")?;
                    let held =
                        capture_held(name).ok_or_else(|| format!("unknown --hold `{name}`"))?;
                    let ms = ms.parse().map_err(|_| "bad --hold time")?;
                    o.inputs.push(CaptureInput::Hold(held, ms));
                }
                "--press" => {
                    let name = val()?;
                    let held =
                        capture_held(&name).ok_or_else(|| format!("unknown --press `{name}`"))?;
                    o.inputs.push(CaptureInput::Press(held));
                }
                "--release" => {
                    let name = val()?;
                    let held =
                        capture_held(&name).ok_or_else(|| format!("unknown --release `{name}`"))?;
                    o.inputs.push(CaptureInput::Release(held));
                }
                "--move" => {
                    let v = floats(val()?, 2)?;
                    o.inputs.push(CaptureInput::Move(v[0], v[1]));
                }
                "--type" => o.inputs.push(CaptureInput::Type(val()?)),
                "--look" => {
                    let v = floats(val()?, 2)?;
                    o.inputs.push(CaptureInput::Look(v[0], v[1]));
                }
                "--skin-fixtures" => o.skin_fixtures = Some(val()?.into()),
                "--cpuProfile" => {
                    let v = val()?;
                    o.cpu_profile = mc_client::cpu_profile::CpuProfile::parse(&v)
                        .ok_or_else(|| format!("unknown --cpuProfile `{v}`"))?;
                }
                "--maxMemory" => {
                    let v = val()?;
                    o.max_memory_mb = Some(
                        mc_client::memory::parse_mb(&v)
                            .ok_or_else(|| format!("bad --maxMemory `{v}` (megabytes)"))?,
                    );
                }
                "--help" | "-h" => {
                    return Err("usage: mc-client [--gameDir dir] [--assetsDir dir] \
                                [--assetIndex name] [--username name] \
                                [--uuid id] [--accessToken token] [--userType type] \
                                [--world <dir> [--save] | --server host[:port]] [--radius N] \
                                [--pos x,y,z] [--rot yaw,pitch] [--size WxH] [--time ticks] \
                                [--skin-fixtures dir] [--cpuProfile auto|x3d|intel|default] \
                                [--maxMemory MB] \
                                [--screenshot out.png [--delay ms] [--wait ms] [--mouse x,y] \
                                [--click x,y | --key NAME | --hold NAME,ms | --press NAME \
                                | --release NAME | --move x,y | --type TEXT \
                                | --look yaw,pitch]...]"
                        .into());
                }
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        Ok(o)
    }
}

/// GPU buffers for one chunk column.
struct ChunkGpu {
    pos: (i32, i32),
    solid: Option<ChunkBuffer>,
    translucent: Option<ChunkBuffer>,
    /// The blocks whose tile entity is drawn by a renderer of its own,
    /// in world coordinates (`WorldRenderer.tileEntityRenderers`).
    special: Vec<(i32, i32, i32)>,
}

/// Everything loaded for a world.
struct Session {
    dir: PathBuf,
    info: Option<LevelInfo>,
    /// The save's chunks; a server's world has none (its chunks arrive as
    /// packets).
    stream: Option<ChunkStream>,
    /// Saves player position and generated chunks on close.
    writable: bool,
    chunks: HashMap<(i32, i32), ChunkGpu>,
    /// Loaded chunks whose mesh is missing or stale.
    dirty: HashSet<(i32, i32)>,
    /// The world, `mc.thePlayer` and the entities around it.
    game: Game,
}

impl Session {
    /// The chunk the player stands in.
    fn player_chunk(&self) -> (i32, i32) {
        let e = &self.game.entity.e;
        ((e.pos_x.floor() as i32) >> 4, (e.pos_z.floor() as i32) >> 4)
    }

    /// `WorldInfo.isHardcoreModeEnabled`: the save's, or what the server
    /// said in `S01PacketJoinGame`.
    fn hardcore(&self) -> bool {
        match &self.game.remote {
            Some(r) => r.hardcore,
            None => self.info.as_ref().is_some_and(|i| i.hardcore),
        }
    }
}

/// A chunk to mesh off the game thread: a copy of it and its neighbours
/// ([`ClientWorld::mesh_snapshot`]), with the options and atlas to mesh it
/// with.
struct MeshJob {
    pos: (i32, i32),
    epoch: u64,
    world: ClientWorld,
    mesher: ChunkMesher,
    atlas: Arc<TextureAtlas>,
}

/// A finished [`MeshJob`].
struct MeshDone {
    pos: (i32, i32),
    epoch: u64,
    meshes: ChunkMeshes,
}

/// `RenderBlocks` over one [`MeshJob`], on a mesh worker.
fn mesh_job(job: MeshJob) -> MeshDone {
    let _t = profile::start(Span::Mesh);
    let meshes = job
        .mesher
        .mesh(&job.world.view(job.pos.0, job.pos.1, &job.atlas));
    MeshDone {
        pos: job.pos,
        epoch: job.epoch,
        meshes,
    }
}

/// Milliseconds per frame the game thread may spend copying dirty chunks
/// for the mesh workers.
const MESH_QUEUE_BUDGET_MS: f32 = 2.0;

/// `GameSettings.Options.FRAMERATE_LIMIT.getValueMax()`: 260 means
/// unlimited.
const FRAMERATE_MAX: u32 = 260;

/// How long a fullscreen window may be unfocused before it is minimised.
const UNFOCUS_GRACE: Duration = Duration::from_millis(400);

struct App {
    opts: Options,
    assets: Option<Assets>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer<'static>>,
    /// Draws the entities, the outline, particles and the hand.
    tess: Option<TessRenderer>,
    /// Shared with the mesh workers.
    atlas: Option<Arc<TextureAtlas>>,
    /// The block atlas's animated textures (`TextureMap.listAnimatedSprites`).
    atlas_animations: AtlasAnimations,
    /// OptiFine's custom animations (`TextureAnimations`).
    custom_animations: CustomAnimations,
    /// The block atlas as a GUI texture for item icons, with the inventory
    /// grass and foliage tints.
    item_atlas: Option<(TextureId, u32, u32)>,
    /// The options the chunk meshes were built with, and the Mipmap Levels
    /// the atlas was uploaded with: changing one rebuilds them.
    applied_mesher: Option<ChunkMesher>,
    applied_mipmaps: u32,
    /// OptiFine's custom sky layers (`CustomSky.worldSkyLayers`), and the
    /// Custom Sky option they were read with (`None`: to be read again).
    custom_sky: CustomSky,
    applied_custom_sky: Option<bool>,
    session: Option<Session>,
    /// LWJGL codes of the keys and mouse buttons (−100 + button) held.
    keys_down: HashSet<i32>,
    /// `Keyboard.isKeyDown`: the LWJGL codes of the keys held, whatever
    /// the screen (Key Strokes reads them).
    raw_keys: HashSet<i32>,
    /// `KeyBinding.pressTime`: presses not yet handled by a tick.
    presses: HashMap<i32, u32>,
    /// `GameSettings.thirdPersonView` (F5).
    third_person: u8,
    /// CheatBreaker's `ModuleDragToLook` and `ModuleSnapLook`.
    drag_to_look: mc_client::cb::perspective::DragToLook,
    snap_look: mc_client::cb::perspective::SnapLook,
    /// `GameSettings.smoothCamera` and the renderer's easing of it.
    smooth_camera: mc_client::mouse::SmoothCamera,
    /// `GameSettings.hideGUI` (F1).
    hide_gui: bool,
    /// `GameSettings.showDebugInfo` (F3).
    show_debug: bool,
    /// The renderers and entities the last frame drew, for the debug
    /// screen (counted only while it shows).
    debug_renders: mc_client::gui::debug_overlay::Renders,
    debug_entities: mc_client::gui::debug_overlay::Entities,
    /// `WorldRenderer.chunksUpdated`: the meshes uploaded this second, and
    /// in the last whole one.
    chunk_updates: u32,
    last_chunk_updates: u32,
    /// F2 was pressed: the next frame drawn is saved (`keyBindScreenshot`).
    screenshot_due: bool,
    /// Screenshots written off the game thread, back for the chat.
    screenshots_saved: (
        std::sync::mpsc::Sender<ScreenshotSaved>,
        std::sync::mpsc::Receiver<ScreenshotSaved>,
    ),
    audio: Audio,
    last_frame: Instant,
    /// `Mouse.isGrabbed`: the mouse turns the player.
    cursor_locked: bool,
    /// The grabbed mouse's motion not yet turned into look (`Mouse.getDX`,
    /// `getDY`), y down.
    look_motion: (f64, f64),
    /// This frame's share of it, as `MouseHelper.deltaX` / `deltaY` keep it
    /// for the HUD (the Keymod's circle).
    frame_mouse: (f64, f64),
    /// OptiFine's `Config.zoomMode`, and the smooth camera's setting from
    /// before the zoom turned it on.
    zoom: bool,
    zoom_saved_smooth: bool,
    /// Counts texture ticks, for "Lower Animation Ticks".
    animation_tick: u32,
    /// The grabbed cursor's moves (LWJGL's `WindowsMouse`, `mouse.rs`).
    cursor_motion: mc_client::mouse::CursorMotion,
    /// The look follows the cursor, as LWJGL's does on Windows, rather than
    /// the device's raw motion.
    look_from_cursor: bool,
    /// LWJGL's blank cursor for a grabbed mouse
    /// (`WindowsMouse.createBlankCursor`).
    blank_cursor: Option<winit::window::CustomCursor>,
    /// Whether the event loop was last told to take the devices' raw
    /// input, which only the look's device motion needs (`win_input.rs`).
    device_events: Option<bool>,
    /// The look the log last named: from raw input or from the cursor.
    look_logged: Option<bool>,
    /// When the last frame ended, for `MCRS_PROFILE`'s time between frames.
    frame_end: Option<Instant>,
    frames: u32,
    fps_timer: Instant,
    /// `Minecraft.debugFPS`: frames in the last whole second.
    fps: u32,
    /// `Display.isActive`: the window has the focus.
    focused: bool,
    /// `Minecraft.fullscreen`: the display covers the screen (F11).
    fullscreen: bool,
    /// `Minecraft.currentlyBorderless`: the fullscreen display is
    /// CheatBreaker's borderless window.
    currently_borderless: bool,
    /// When the fullscreen window lost the focus, until it is minimised:
    /// a focus that comes back within [`UNFOCUS_GRACE`] (a display mode
    /// switch, an overlay or a notification popping up) keeps it.
    unfocused_since: Option<Instant>,
    /// The Zans Minimap's last image and when it was drawn.
    minimap: Option<(mc_client::cb::mods::minimap::SharedMap, Instant)>,
    /// When the display last went in or out of fullscreen.
    fullscreen_toggled: Option<Instant>,
    /// LWJGL's display modes, which a fullscreen display switches between
    /// on Windows; elsewhere (no desktop mode) the window system's own
    /// fullscreen is used.
    display: mc_client::display::Display,
    /// The `fullscreen` option and the "Borderless Fullscreen" setting as
    /// last seen: changing one acts on the display, as
    /// `GameSettings.setOptionValue(USE_FULLSCREEN)` and the setting's
    /// `onChange` do.
    seen_fullscreen_options: (bool, bool),
    /// CheatBreaker's `EntityRenderer.chunkLoadTimer` ("Slow chunk
    /// loading").
    chunk_load_timer: f32,
    exit_code: i32,
    gui: Option<GuiRenderer>,
    fonts: Option<Fonts>,
    textures: Textures,
    /// `Minecraft.currentScreen` and the screens it was opened from.
    screens: Vec<Box<dyn Screen>>,
    /// A server that logged the player in, until its `S01PacketJoinGame`
    /// (`GuiConnecting.updateScreen` processing the connection).
    pending: Option<Box<Remote>>,
    /// `GlobalSettings.isDebug` (`/cb debug`).
    debug: bool,
    settings: GameSettings,
    sounds: Vec<String>,
    /// Cursor position in display pixels.
    mouse: (f32, f32),
    /// Wall-clock milliseconds, or the simulated clock in capture mode.
    clock_ms: i64,
    simulated_clock: bool,
    /// `mc.ingameGUI`, which outlives the worlds: the chat keeps its lines
    /// from one to the next (CheatBreaker's Chat mod can clear them).
    hud: GuiIngame,
    tick_accumulator: f32,
    quit: bool,
    i18n: I18n,
    mouse_down: [bool; 3],
    /// `Keyboard.getEventKey` of the key being handled.
    key_code: i32,
    modifiers: winit::keyboard::ModifiersState,
    /// `Minecraft.session`: who the player is to servers.
    user: mc_client::session::Session,
    /// The accounts signed in with Microsoft (`mc-client-accounts.json`).
    accounts: Arc<Mutex<mc_client::accounts::AccountStore>>,
    /// `Minecraft.func_152342_ad()`: players' skins and capes.
    skins: SkinManager,
    /// Downloaded images waiting for the GPU.
    skin_images: Vec<mc_client::skins::Image>,
    /// CheatBreaker's mods, global settings and profiles.
    cb: mc_client::cb::Cb,
    /// When `MCRS_PROFILE`'s last line was printed.
    profile_report: Instant,
    /// The threads that mesh dirty chunks (`WorldRenderer.updateRenderer`).
    meshers: Pool<MeshJob, MeshDone>,
    /// Chunks handed to `meshers` and not back yet.
    meshing: HashSet<(i32, i32)>,
    /// Bumped when the world is closed, so meshes of the old one are
    /// dropped when they come back.
    mesh_epoch: u64,
}

/// `System.currentTimeMillis`.
fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The keys screens use, from a winit key code.
fn screen_key(code: KeyCode) -> Key {
    match code {
        KeyCode::Escape => Key::Escape,
        KeyCode::Enter | KeyCode::NumpadEnter => Key::Enter,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Tab => Key::Tab,
        KeyCode::ArrowLeft => Key::Left,
        KeyCode::ArrowRight => Key::Right,
        KeyCode::ArrowUp => Key::Up,
        KeyCode::ArrowDown => Key::Down,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::F11 => Key::F11,
        _ => Key::Other,
    }
}

/// The video mode a fullscreen display takes on `monitor`: the desktop's
/// (`Minecraft.updateDisplayMode`), or the `ofFullscreenMode` one
/// (`of_options::fullscreen_mode`). `None` when the monitor lists no mode
/// of that size.
fn exclusive_mode(
    monitor: &winit::monitor::MonitorHandle,
    of_fullscreen_mode: &str,
) -> Option<winit::monitor::VideoModeHandle> {
    use mc_client::of_options::{DisplayMode, fullscreen_mode};
    use winit::monitor::VideoModeHandle;
    let mode_of = |v: &VideoModeHandle| DisplayMode {
        width: v.size().width,
        height: v.size().height,
        bpp: v.bit_depth(),
        refresh_mhz: v.refresh_rate_millihertz(),
    };
    let modes: Vec<VideoModeHandle> = monitor.video_modes().collect();
    let available: Vec<DisplayMode> = modes.iter().map(mode_of).collect();
    // Display.getDesktopDisplayMode: the monitor as it is now.
    let size = monitor.size();
    let desktop = DisplayMode {
        width: size.width,
        height: size.height,
        bpp: 32,
        refresh_mhz: monitor.refresh_rate_millihertz().unwrap_or(0),
    };
    let want = fullscreen_mode(&available, desktop, of_fullscreen_mode);
    let same_size =
        |v: &&VideoModeHandle| v.size().width == want.width && v.size().height == want.height;
    modes
        .iter()
        .find(|v| mode_of(v) == want)
        .or_else(|| {
            modes
                .iter()
                .filter(same_size)
                .find(|v| v.refresh_rate_millihertz() == want.refresh_mhz)
        })
        .or_else(|| {
            modes
                .iter()
                .filter(same_size)
                .max_by_key(|v| (v.bit_depth(), v.refresh_rate_millihertz()))
        })
        .cloned()
}

/// Split borrows of the app into a screen context.
macro_rules! ctx {
    ($app:expr) => {{
        let app = &mut *$app;
        let in_world = app.session.is_some();
        let items = match (app.atlas.as_ref(), app.item_atlas) {
            (Some(atlas), Some((texture, grass, foliage))) => Some(ItemIcons {
                atlas,
                texture,
                grass,
                foliage,
            }),
            _ => None,
        };
        let hide_stuck_arrows = app.cb.global.bool(mc_client::cb::global::HIDE_STUCK_ARROWS);
        let player_pose = app.session.as_ref().map(|s| {
            mc_client::render::player::PlayerPose::of(&s.game, 1.0)
                .hiding_stuck_arrows(hide_stuck_arrows)
        });
        let show_capes = app.settings.of_bool("ofShowCapes");
        let player_look = app
            .session
            .as_ref()
            .map(|s| mc_client::render::player::PlayerLook::of(&s.game, show_capes));
        let player = app.session.as_mut().map(|s| &mut s.game.player);
        let chat = Some(&mut app.hud.chat);
        match (
            app.renderer.as_ref(),
            app.gui.as_mut(),
            app.fonts.as_ref(),
            app.assets.as_ref(),
        ) {
            (Some(r), Some(gui), Some(fonts), Some(assets)) => Some((
                Ctx {
                    gpu: Gpu {
                        device: &r.device,
                        queue: &r.queue,
                        gui,
                    },
                    assets,
                    textures: &mut app.textures,
                    fonts,
                    sounds: &mut app.sounds,
                    now: app.clock_ms,
                    settings: &mut app.settings,
                    display: r.size(),
                    session: &app.user,
                    accounts: &app.accounts,
                    game_dir: &app.opts.game_dir,
                    i18n: &app.i18n,
                    mouse_down: app.mouse_down,
                    key_code: app.key_code,
                    ctrl: app.modifiers.control_key(),
                    shift: app.modifiers.shift_key(),
                    keys_held: &app.raw_keys,
                    in_world,
                    items,
                    player,
                    player_pose,
                    player_look,
                    chat,
                    cb: &mut app.cb,
                    fps: app.fps,
                    update_counter: app.hud.update_counter,
                },
                &mut app.screens,
            )),
            _ => None,
        }
    }};
}

/// `Entity.readFromNBT`'s movement fields of the saved player.
fn read_entity_motion(entity: &mut PlayerEntity, c: &mc_nbt::NbtCompound) {
    if let Some(m) = c.get_list("Motion") {
        let v = |i| m.get(i).and_then(mc_nbt::NbtTag::as_double).unwrap_or(0.0);
        // `Entity.readFromNBT` drops motion above 10 blocks a tick.
        let clamp = |d: f64| if d.abs() > 10.0 { 0.0 } else { d };
        entity.e.motion_x = clamp(v(0));
        entity.e.motion_y = clamp(v(1));
        entity.e.motion_z = clamp(v(2));
    }
    entity.e.fall_distance = c.get_float("FallDistance").unwrap_or(0.0);
    entity.e.fire = c.get_short("Fire").map_or(0, i32::from);
    entity.e.on_ground = c.get_bool("OnGround").unwrap_or(false);
}

impl App {
    fn new(opts: Options) -> Self {
        let mut settings = GameSettings::load(&opts.game_dir);
        // CheatBreaker.initialize: the mods, then loadProfiles and
        // ConfigManager.read (global.cfg's CheatBreaker key bindings win
        // over options.txt's).
        let mut cb = mc_client::cb::Cb::new(&opts.game_dir);
        // ModuleChat's constructor reads the chat options.
        cb.read_chat_options(&settings);
        cb.load();
        cb.apply_keys_to(&mut settings);
        let accounts = mc_client::accounts::AccountStore::load(&opts.game_dir);
        // `Main`: the launcher's session; without one, the account last
        // played as, else an offline player.
        let user = match accounts.active_account() {
            Some(a) if !opts.session_given => a.session(),
            _ => mc_client::session::Session::new(
                opts.username.clone(),
                opts.uuid.clone(),
                opts.access_token.clone(),
                opts.user_type.clone(),
            ),
        };
        // new SkinManager(textureManager, new File(fileAssets, "skins"),
        // sessionService)
        let asset_index = match &opts.assets_dir {
            Some(dir) => mc_client::assets::AssetIndex::load(dir, &opts.asset_index),
            None => mc_client::assets::AssetIndex::discover(&opts.asset_index),
        };
        let skin_cache = opts.game_dir.join("assets").join("skins");
        let skins = match &opts.skin_fixtures {
            Some(dir) => SkinManager::new(
                skin_cache,
                Arc::new(mc_client::skins::DirFetch(dir.clone())),
                user.profile_id(),
            ),
            None => match mc_client::http::Client::new() {
                Ok(client) => SkinManager::new(skin_cache, Arc::new(client), user.profile_id()),
                Err(e) => {
                    tracing::warn!("No HTTP client for skins: {e}");
                    SkinManager::offline(skin_cache)
                }
            },
        };
        Self {
            user,
            accounts: Arc::new(Mutex::new(accounts)),
            skins,
            skin_images: Vec::new(),
            cb,
            gui: None,
            fonts: None,
            textures: Textures::default(),
            screens: Vec::new(),
            pending: None,
            debug: false,
            settings,
            sounds: Vec::new(),
            mouse: (0.0, 0.0),
            clock_ms: wall_ms(),
            simulated_clock: false,
            hud: GuiIngame::default(),
            tick_accumulator: 0.0,
            quit: false,
            i18n: I18n::default(),
            mouse_down: [false; 3],
            key_code: 0,
            modifiers: Default::default(),
            opts,
            assets: Assets::discover().map(|a| a.with_index(asset_index)),
            window: None,
            renderer: None,
            tess: None,
            atlas: None,
            item_atlas: None,
            atlas_animations: AtlasAnimations::default(),
            custom_animations: CustomAnimations::default(),
            applied_mesher: None,
            applied_mipmaps: 0,
            custom_sky: CustomSky::default(),
            applied_custom_sky: None,
            session: None,
            keys_down: HashSet::new(),
            raw_keys: HashSet::new(),
            presses: HashMap::new(),
            third_person: 0,
            drag_to_look: Default::default(),
            snap_look: Default::default(),
            smooth_camera: Default::default(),
            hide_gui: false,
            show_debug: false,
            debug_renders: Default::default(),
            debug_entities: Default::default(),
            chunk_updates: 0,
            last_chunk_updates: 0,
            screenshot_due: false,
            screenshots_saved: std::sync::mpsc::channel(),
            audio: Audio::default(),
            last_frame: Instant::now(),
            cursor_locked: false,
            look_motion: (0.0, 0.0),
            frame_mouse: (0.0, 0.0),
            zoom: false,
            zoom_saved_smooth: false,
            animation_tick: 0,
            cursor_motion: Default::default(),
            look_from_cursor: false,
            blank_cursor: None,
            device_events: None,
            look_logged: None,
            frame_end: None,
            frames: 0,
            fps_timer: Instant::now(),
            fps: 0,
            focused: true,
            fullscreen: false,
            currently_borderless: false,
            unfocused_since: None,
            minimap: None,
            fullscreen_toggled: None,
            display: mc_client::display::Display::new(),
            seen_fullscreen_options: (false, false),
            chunk_load_timer: 0.0,
            exit_code: 0,
            profile_report: Instant::now(),
            meshers: Pool::new("chunk-mesh", workers::worker_count(), mesh_job),
            meshing: HashSet::new(),
            mesh_epoch: 0,
        }
    }

    /// The chunk radius loaded and drawn (`renderDistanceChunks`).
    fn radius(&self) -> i32 {
        self.opts
            .radius
            .unwrap_or(self.settings.render_distance as i32)
            .max(2)
    }

    fn build_atlas(&self) -> TextureAtlas {
        let Some(assets) = &self.assets else {
            eprintln!("error: original assets not found (set MC_ASSETS to an `assets` directory)");
            return TextureAtlas::empty_placeholder();
        };
        let names: Vec<String> = all_icon_names().into_iter().map(String::from).collect();
        // Through `Assets::read`, so the selected resource packs apply; an
        // animated texture brings its `.mcmeta` animation.
        let built = TextureAtlas::build_from(&names, |name| {
            let resource = format!("minecraft/textures/blocks/{name}.png");
            let png = assets.read(&resource).ok()?;
            let animation = assets
                .metadata(&resource)
                .map_or(Ok(None), |m| texture_animation::animation_metadata(&m));
            Some(AtlasSource {
                path: PathBuf::from(resource),
                png,
                animation,
            })
        });
        match built {
            Ok(a) => {
                let missing: Vec<_> = names.iter().filter(|n| a.find_tile(n).is_none()).collect();
                println!(
                    "atlas: {} tiles, {}x{} px, tile {} px{}",
                    a.len(),
                    a.width(),
                    a.height(),
                    a.tile_size,
                    if missing.is_empty() {
                        String::new()
                    } else {
                        format!(", missing {missing:?}")
                    }
                );
                a
            }
            Err(e) => {
                eprintln!("error: failed to build the block atlas: {e}");
                TextureAtlas::empty_placeholder()
            }
        }
    }

    /// Open a save: read `level.dat`, place the player, load or generate
    /// the chunks around it and mesh them. A `writable` world saves the
    /// player and generated chunks when it is closed.
    fn open_world(&mut self, dir: PathBuf, writable: bool) -> Result<(), String> {
        let started = Instant::now();
        let info = match LevelInfo::read(&dir) {
            Ok(i) => Some(i),
            Err(e) => {
                eprintln!("warning: {e}; using defaults");
                None
            }
        };
        let generator = info.as_ref().map(|i| {
            WorldGenerator::new(
                i.seed,
                &i.generator,
                i.generator_version,
                &i.generator_options,
            )
        });
        let mut stream = ChunkStream::new(&dir, generator, writable);
        let mut world = self.new_client_world();

        // The player: --pos (the eyes), else the saved player (its feet),
        // else a new player at the spawn point.
        let (mut x, mut feet_y, mut z, mut yaw, mut pitch) = (0.5, 64.0, 0.5, 0.0f32, 0.0f32);
        let saved = info.as_ref().and_then(|i| i.player);
        if let Some(p) = self.opts.pos {
            (x, feet_y, z) = (p.x as f64, (p.y - 1.62) as f64, p.z as f64);
            if let Some(s) = saved {
                (yaw, pitch) = (s.yaw, s.pitch);
            }
        } else if let Some(p) = saved {
            (x, feet_y, z, yaw, pitch) = (p.x, p.y, p.z, p.yaw, p.pitch);
        } else if let Some(i) = &info {
            let (sx, sy, sz) = Self::new_player_position(&mut stream, &mut world, i);
            (x, feet_y, z) = (sx as f64 + 0.5, sy as f64, sz as f64 + 0.5);
        }
        if let Some(r) = self.opts.rot {
            (yaw, pitch) = r;
        }

        let (ccx, ccz) = ((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);
        let r = self.radius();
        // Screenshots need the whole view at once; otherwise load the
        // nearest chunks now and stream the rest in while playing. One ring
        // beyond the drawn radius so edge chunks cull against neighbours.
        let now_radius = if self.opts.screenshot.is_some() {
            r + 1
        } else {
            r.min(3)
        };
        for cz in ccz - now_radius..=ccz + now_radius {
            for cx in ccx - now_radius..=ccx + now_radius {
                stream.load_now(&mut world, cx, cz);
            }
        }
        println!(
            "world `{}`: {} chunks ready (around chunk {ccx},{ccz}){}",
            info.as_ref().map_or("?", |i| i.name.as_str()),
            world.len(),
            if stream.generates() {
                ""
            } else {
                ", no generator"
            }
        );
        if world.is_empty() {
            return Err(format!(
                "no chunks found near the player in {}",
                dir.display()
            ));
        }
        // If the player ended up inside the ground (an explicit --pos in a
        // column, say), lift it above the terrain.
        let (bx, bz) = (x.floor() as i32, z.floor() as i32);
        if world.block(bx, (feet_y + 0.5).floor() as i32, bz) != 0
            && let Some(top) = world.top_block(bx, bz)
        {
            feet_y = top as f64 + 1.0;
        }

        let dirty = world
            .positions()
            .filter(|&(cx, cz)| (cx - ccx).abs() <= r && (cz - ccz).abs() <= r)
            .collect();
        let world_game_type = GameType::from_id(info.as_ref().map_or(0, |i| i.game_type));
        let player_nbt = info.as_ref().and_then(|i| i.player_nbt.as_ref());
        let player = match player_nbt {
            Some(c) => PlayerState::read_nbt(c, world_game_type),
            None => PlayerState::new(world_game_type),
        };
        let mut entity = PlayerEntity::new();
        entity.place(x, feet_y, z, yaw, pitch);
        if let (Some(c), None) = (player_nbt, self.opts.pos) {
            read_entity_motion(&mut entity, c);
        }
        // `PlayerCapabilities.isFlying` from the save keeps a flying player
        // in the air.
        let (total_time, day_time) = info
            .as_ref()
            .map_or((0, 6000), |i| (i.total_time, i.day_time));
        let mut game = Game::new(
            world,
            player,
            entity,
            total_time,
            self.opts.time.unwrap_or(day_time),
        );
        game.username = self.user.username.clone();
        if let Some(i) = &info {
            game.env.keep_inventory = i.game_rule("keepInventory");
            game.env.natural_regeneration = i.game_rule("naturalRegeneration");
            game.daylight_cycle = i.game_rule("doDaylightCycle") && self.opts.time.is_none();
            game.do_tile_drops = i.game_rule("doTileDrops");
            game.do_fire_tick = i.game_rule("doFireTick");
            game.weather = WeatherState::new(WeatherClock {
                raining: i.raining,
                rain_time: i.rain_time,
                thundering: i.thundering,
                thunder_time: i.thunder_time,
            });
        }
        game.env.difficulty = self.settings.difficulty;
        game.rain_settings = self.rain_settings();
        game.fx_settings = self.fx_settings();
        // WorldType.FLAT (`WorldType.parseWorldType` ignores case).
        game.flat_world = info
            .as_ref()
            .is_some_and(|i| i.generator.eq_ignore_ascii_case("flat"));
        // The chunks read so far hand their `TileTicks` over.
        let loaded: Vec<(i32, i32)> = game.world.positions().collect();
        for (cx, cz) in loaded {
            game.load_chunk_ticks(cx, cz);
        }
        self.session = Some(Session {
            dir,
            info,
            stream: Some(stream),
            writable,
            chunks: HashMap::new(),
            dirty,
            game,
        });
        self.keys_down.clear();
        self.presses.clear();
        // Mesh what was loaded before the first frame.
        self.applied_mesher = Some(Self::mesher_for(&self.settings, &self.cb));
        let meshed = self.mesh_all_now();
        println!(
            "meshed {meshed} chunks in {:.2}s",
            started.elapsed().as_secs_f32()
        );
        self.update_world_params(0.0);
        Ok(())
    }

    /// An empty `WorldClient` with the grass and foliage colour maps.
    fn new_client_world(&self) -> ClientWorld {
        let mut world = ClientWorld::new();
        if let Some(a) = &self.assets {
            match (a.colormap("grass"), a.colormap("foliage")) {
                (Ok(g), Ok(f)) => world.set_colormaps(g, f),
                (g, f) => eprintln!(
                    "warning: colormaps unavailable: {:?} {:?}",
                    g.err(),
                    f.err()
                ),
            }
        }
        world
    }

    /// `C15PacketClientSettings` from the options
    /// (`GameSettings.sendSettingsToServer`).
    fn client_settings(&self) -> ClientPacket {
        let s = &self.settings;
        ClientPacket::ClientSettings {
            locale: s.language.clone(),
            view_distance: s.render_distance.min(255) as u8,
            chat_visibility: s.chat_visibility as u8,
            chat_colors: s.chat_colors,
            difficulty: s.difficulty as u8,
            show_cape: s.show_cape,
        }
    }

    /// `NetHandlerPlayClient.handleJoinGame` for the server `GuiConnecting`
    /// logged in to: its world replaces whatever was loaded.
    fn join_server(&mut self, remote: Remote, join: JoinGame) {
        self.close_world();
        let started = Instant::now();
        println!(
            "joined {} as {} (entity {}, {:?}, dimension {})",
            remote.server.ip, remote.username, join.entity_id, join.game_type, join.dimension
        );
        let colormaps = self.new_client_world();
        let mut game = Game::new_remote(&colormaps, remote, join, self.client_settings());
        game.username = self.user.username.clone();
        game.rain_settings = self.rain_settings();
        game.fx_settings = self.fx_settings();
        self.session = Some(Session {
            dir: PathBuf::new(),
            info: None,
            stream: None,
            writable: false,
            chunks: HashMap::new(),
            dirty: HashSet::new(),
            game,
        });
        self.keys_down.clear();
        self.presses.clear();
        // The download screen replaces GuiConnecting.
        self.handle_ui_requests();
        self.update_world_params(0.0);
        tracing::debug!("world client ready in {:?}", started.elapsed());
    }

    /// `GuiConnecting.updateScreen` once logged in: wait for the server's
    /// `S01PacketJoinGame`, or for the connection to end
    /// (`NetHandlerPlayClient.onDisconnect`).
    fn poll_pending_join(&mut self) {
        let Some(remote) = self.pending.as_mut() else {
            return;
        };
        // GuiConnecting's Cancel closes the channel ("Aborted").
        if !self.screens.last().is_some_and(|s| s.is_connecting()) {
            remote.close(Component::text("Aborted"));
            self.pending = None;
            return;
        }
        match remote.await_join() {
            Ok(None) => {}
            Ok(Some(join)) => {
                if let Some(remote) = self.pending.take() {
                    self.join_server(*remote, join);
                }
            }
            Err(reason) => {
                let server = remote.server.clone();
                self.pending = None;
                self.show_disconnected(*reason, Some(server));
            }
        }
    }

    /// `displayGuiScreen(new GuiDisconnected(guiScreenServer,
    /// "disconnect.lost", reason))` over the server list.
    fn show_disconnected(&mut self, reason: Component, server: Option<ServerData>) {
        println!(
            "disconnected: {}",
            reason.unformatted_text(&|k| self.i18n.template(k))
        );
        while !self.screens.is_empty() {
            self.pop_screen();
        }
        self.push_screen(Box::new(MainMenu::new()));
        self.push_screen(Box::new(Multiplayer::new()));
        self.push_screen(Box::new(Disconnected::new(
            "disconnect.lost",
            reason,
            server,
        )));
        self.after_screen_change();
    }

    /// `NetHandlerPlayClient.onDisconnect`: the world goes
    /// (`loadWorld(null)`, nothing saved) and the reason shows.
    fn connection_lost(&mut self, reason: Component) {
        let server = self
            .session
            .as_ref()
            .and_then(|s| s.game.remote.as_ref())
            .map(|r| r.server.clone());
        self.audio.stop_all();
        self.session = None;
        self.show_disconnected(reason, server);
    }

    /// What the network asked of the screens and the chat.
    fn handle_ui_requests(&mut self) {
        loop {
            let Some(s) = self.session.as_mut() else {
                return;
            };
            if s.game.ui.is_empty() {
                return;
            }
            for request in std::mem::take(&mut s.game.ui) {
                match request {
                    UiRequest::Chat(c) => self.print_chat(&c),
                    UiRequest::HandleChat(c) => self.handle_chat(&c),
                    UiRequest::TabComplete(matches) => {
                        if let Some((mut ctx, screens)) = ctx!(self)
                            && let Some(top) = screens.last_mut()
                        {
                            top.tab_completions(&mut ctx, &matches);
                        }
                    }
                    UiRequest::DownloadTerrain => {
                        let server = self
                            .session
                            .as_ref()
                            .and_then(|s| s.game.remote.as_ref())
                            .map(|r| r.server.clone())
                            .unwrap_or_else(|| ServerData::new("", ""));
                        while !self.screens.is_empty() {
                            self.pop_screen();
                        }
                        self.push_screen(Box::new(GuiDownloadTerrain::new(server)));
                        self.after_screen_change();
                    }
                    UiRequest::CloseScreen => self.apply(Action::CloseAll),
                    UiRequest::OpenWorkbench(window_id) => {
                        // displayGuiScreen(new GuiCrafting(...)): the screen
                        // showing closes first.
                        while !self.screens.is_empty() {
                            self.pop_screen();
                        }
                        self.push_screen(Box::new(GuiCrafting::new(window_id)));
                        self.after_screen_change();
                    }
                    UiRequest::OpenChest(window_id) => {
                        // displayGuiScreen(new GuiChest(...)), as many rows
                        // as the window has slots.
                        let rows = self
                            .session
                            .as_ref()
                            .and_then(|s| s.game.player.chest.as_ref())
                            .map_or(3, |c| c.rows());
                        while !self.screens.is_empty() {
                            self.pop_screen();
                        }
                        self.push_screen(Box::new(GuiChest::new(window_id, rows)));
                        self.after_screen_change();
                    }
                    UiRequest::OpenFurnace(window_id) => {
                        // displayGuiScreen(new GuiFurnace(...))
                        while !self.screens.is_empty() {
                            self.pop_screen();
                        }
                        self.push_screen(Box::new(GuiFurnace::new(window_id)));
                        self.after_screen_change();
                    }
                    UiRequest::OpenDispenser(window_id) => {
                        // displayGuiScreen(new GuiDispenser(...))
                        while !self.screens.is_empty() {
                            self.pop_screen();
                        }
                        self.push_screen(Box::new(GuiDispenser::new(window_id)));
                        self.after_screen_change();
                    }
                    UiRequest::CloseGameOver => {
                        if self.screens.last().is_some_and(|s| s.is_game_over()) {
                            self.apply(Action::CloseAll);
                        }
                    }
                    UiRequest::ToggleDebug => {
                        self.debug = !self.debug;
                        self.update_title();
                        // "§c[C§fB§c] §r" + "§7Debug: <isDebug>"
                        let mut c = Component::text("\u{a7}c[C\u{a7}fB\u{a7}c] \u{a7}r");
                        c.extra
                            .push(Component::text(format!("\u{a7}7Debug: {}", self.debug)));
                        self.print_chat(&c);
                    }
                    UiRequest::Disconnected(reason) => {
                        self.connection_lost(reason);
                        return;
                    }
                }
            }
        }
    }

    /// `GuiNewChat.printChatMessage`
    fn print_chat(&mut self, c: &Component) {
        let open = self.screens.last().is_some_and(|s| s.is_chat());
        let Some(fonts) = self.fonts.as_ref() else {
            return;
        };
        let i18n = &self.i18n;
        self.hud.chat.print(
            c,
            0,
            self.hud.update_counter,
            &fonts.vanilla,
            &ChatOptions::new(&self.settings, &self.cb),
            &|k| i18n.template(k),
            open,
        );
    }

    /// `NetHandlerPlayClient.handleChat`: CheatBreaker's Chat mod dings for
    /// a message holding the player's name, then the chat prints it.
    fn handle_chat(&mut self, c: &Component) {
        let text = c.unformatted_text(&|k| self.i18n.template(k));
        let dings = mc_client::cb::mods::chat::ding(
            &mut self.cb,
            &text,
            &self.user.username,
            self.clock_ms,
        );
        if dings {
            self.audio.play_client("message", 1.0);
        }
        self.print_chat(c);
        // The 600 Client's MiniFeast: an announced mini-feast gets its
        // predicted spot, printed under the announcement.
        if let Some(line) = mc_client::cb::mods::minifeast::on_chat(&self.cb.modules, &text) {
            self.print_chat(&Component::text(line));
        }
    }

    /// `ingameGUI.getChatGUI().func_146245_b()` when CheatBreaker's Chat
    /// mod asked for it (its sizes changed, it was turned on or off, or
    /// another profile was read).
    fn refresh_chat(&mut self) {
        if !std::mem::take(&mut self.cb.chat_refresh) {
            return;
        }
        let Some(fonts) = self.fonts.as_ref() else {
            return;
        };
        let i18n = &self.i18n;
        self.hud.chat.refresh(
            &fonts.vanilla,
            &ChatOptions::new(&self.settings, &self.cb),
            &|k| i18n.template(k),
        );
    }

    /// `displayGuiScreen(new VanillaMenu())`'s part for CheatBreaker's Chat
    /// mod: on with "Clear Chat on Relog", the chat forgets everything
    /// (`func_146231_a`).
    fn clear_chat_on_relog(&mut self) {
        let clears = self.cb.module(mc_client::cb::mods::CHAT).is_some_and(|m| {
            m.enabled && m.settings.bool(mc_client::cb::mods::chat::CLEAR_ON_RELOG)
        });
        if clears {
            self.hud.chat.clear();
        }
    }

    /// `Display.setTitle`.
    fn update_title(&self) {
        let Some(w) = &self.window else {
            return;
        };
        let title = if self.debug {
            format!(
                "Minecraft 1.7.10 - {} Build (mc-client)",
                env!("CARGO_PKG_VERSION")
            )
        } else {
            "Minecraft 1.7.10".to_string()
        };
        w.set_title(&title);
    }

    /// `EntityPlayerMP`'s constructor: a random point within 10 blocks of
    /// the spawn (not in adventure mode), on `getTopSolidOrLiquidBlock`,
    /// raised while it collides.
    fn new_player_position(
        stream: &mut ChunkStream,
        world: &mut ClientWorld,
        info: &LevelInfo,
    ) -> (i32, i32, i32) {
        let (mut x, mut y, mut z) = info.spawn;
        if info.game_type != 2 {
            let seed = wall_ms() ^ 0x5DEE_CE66;
            let mut rand = mc_core::JavaRandom::new(seed);
            let fuzz = 10; // max(5, spawnProtection 16 - 6)
            x += rand.next_int_bounded(fuzz * 2) - fuzz;
            z += rand.next_int_bounded(fuzz * 2) - fuzz;
            if stream.load_now(world, x >> 4, z >> 4) {
                y = world.top_solid_or_liquid(x, z);
            }
        }
        let solid = |w: &ClientWorld, y: i32| {
            let id = w.block(x, y, z);
            mc_world::block::block_by_id(id).is_some_and(|b| id != 0 && b.material.blocks_movement)
        };
        while y < 255 && (solid(world, y) || solid(world, y + 1)) {
            y += 1;
        }
        (x, y, z)
    }

    /// `ServerConfigurationManager.respawnPlayer` from the death screen: a
    /// new player near the world spawn.
    fn respawn(&mut self) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let (x, y, z) = match (&s.info, s.stream.as_mut()) {
            (Some(i), Some(stream)) => Self::new_player_position(stream, &mut s.game.world, i),
            _ => {
                let top = s.game.world.top_block(0, 0).map_or(64, |t| t + 1);
                (0, top, 0)
            }
        };
        // `ingameGUI` outlives the player entity.
        s.game.respawn_at(x as f64 + 0.5, y as f64, z as f64 + 0.5);
    }

    /// The chunk mesher for the options: `RenderBlocks.fancyGrass`
    /// (`Config.isGrassFancy() || Config.isBetterGrassFancy()`), smooth
    /// lighting and its level, the leaves' graphics level
    /// (`Config.isTreesFancy()`), and CheatBreaker's Clear Glass from the
    /// active profile.
    fn mesher_for(s: &GameSettings, cb: &mc_client::cb::Cb) -> ChunkMesher {
        let fancy_or = |key: &str| match s.of_int(key) {
            0 => s.fancy_graphics,
            v => v == 2,
        };
        ChunkMesher {
            fancy_graphics: fancy_or("ofGrass") || s.of_int("ofBetterGrass") == 2,
            ambient_occlusion: s.ambient_occlusion,
            ao_level: s.of_float("ofAoLevel"),
            fancy_leaves: fancy_or("ofTrees"),
            clear_glass: mc_render::ClearGlass::from_setting(cb.clear_glass()),
            ..ChunkMesher::default()
        }
    }

    /// What `GameSettings.setOptionValue` reloads: every chunk renderer
    /// (`RenderGlobal.loadRenderers`) when an option the meshes depend on
    /// changed (Clear Glass's `onChange` and its resource-pack button do the
    /// same), and the block atlas when Mipmap Levels did.
    fn apply_graphics_options(&mut self) {
        let mesher = Self::mesher_for(&self.settings, &self.cb);
        if self.applied_mesher.is_some_and(|m| m != mesher)
            && let Some(s) = self.session.as_mut()
        {
            let loaded: Vec<_> = s.chunks.keys().copied().collect();
            s.dirty.extend(loaded);
        }
        self.applied_mesher = Some(mesher);
        let levels = self.settings.mipmap_levels;
        if levels != self.applied_mipmaps
            && let (Some(r), Some(atlas)) = (self.renderer.as_mut(), self.atlas.as_ref())
        {
            r.set_atlas(atlas, levels);
            // The animated textures' frames over the new upload.
            for cell in self.atlas_animations.shown() {
                r.update_atlas_cell(&cell);
            }
            self.applied_mipmaps = levels;
        }
        self.apply_custom_sky();
    }

    /// `CustomSky.update`, which switching Custom Sky runs and so does
    /// every resource reload (`TextureUtils.resourcesReloaded`): the packs'
    /// layers with Custom Sky on, none with it off. Their textures are
    /// loaded with them (`TextureUtils.getTexture`), not when a layer first
    /// fades in.
    fn apply_custom_sky(&mut self) {
        let on = self.settings.of_bool("ofCustomSky");
        if self.applied_custom_sky == Some(on) {
            return;
        }
        let (Some(r), Some(gui), Some(assets)) = (
            self.renderer.as_ref(),
            self.gui.as_mut(),
            self.assets.as_ref(),
        ) else {
            return;
        };
        self.custom_sky = if on {
            CustomSky::load(assets)
        } else {
            CustomSky::default()
        };
        let mut gpu = Gpu {
            device: &r.device,
            queue: &r.queue,
            gui,
        };
        for texture in self.custom_sky.textures() {
            self.textures.get_sized(&mut gpu, assets, texture);
        }
        self.applied_custom_sky = Some(on);
    }

    /// Upload a mesh a worker finished, unless its chunk left the world or
    /// the view meanwhile. Returns whether it was uploaded.
    fn upload_mesh(&mut self, done: MeshDone) -> bool {
        // A job of a closed world was already forgotten.
        if done.epoch != self.mesh_epoch {
            return false;
        }
        self.meshing.remove(&done.pos);
        let r = self.radius();
        let (Some(session), Some(renderer)) = (self.session.as_mut(), self.renderer.as_mut())
        else {
            return false;
        };
        let pos = done.pos;
        let (ccx, ccz) = session.player_chunk();
        if !session.game.world.contains(pos.0, pos.1)
            || (pos.0 - ccx).abs() > r
            || (pos.1 - ccz).abs() > r
        {
            return false;
        }
        let _t = profile::start(Span::Upload);
        let m = done.meshes;
        session.chunks.insert(
            pos,
            ChunkGpu {
                pos,
                solid: renderer.upload_chunk(&m.solid),
                translucent: renderer.upload_chunk(&m.translucent),
                special: m
                    .special
                    .iter()
                    .map(|&[x, y, z]| (pos.0 * 16 + x, y, pos.1 * 16 + z))
                    .collect(),
            },
        );
        true
    }

    /// `RenderGlobal.updateRenderers`, with the meshing itself on the
    /// workers: the meshes they finished are uploaded, then dirty chunks,
    /// nearest first, are copied and handed to them, for at most
    /// `budget_ms` of copying and never one chunk twice at once (a chunk
    /// dirtied again meanwhile waits for its mesh to come back). Returns
    /// how many meshes were uploaded.
    fn update_meshes(&mut self, budget_ms: f32) -> usize {
        let mut uploaded = 0;
        while let Some(done) = self.meshers.try_recv() {
            uploaded += usize::from(self.upload_mesh(done));
        }
        self.chunk_updates += uploaded as u32;
        let (Some(session), Some(atlas)) = (self.session.as_mut(), self.atlas.as_ref()) else {
            return uploaded;
        };
        if budget_ms <= 0.0 || session.dirty.is_empty() {
            return uploaded;
        }
        let _t = profile::start(Span::MeshQueue);
        let (ccx, ccz) = session.player_chunk();
        let mut order: Vec<(i32, i32)> = session
            .dirty
            .iter()
            .copied()
            .filter(|p| !self.meshing.contains(p))
            // The integrated server sends a chunk once it's populated.
            .filter(|&(x, z)| {
                !session
                    .stream
                    .as_ref()
                    .is_some_and(|st| st.awaits_population(&session.game.world, x, z))
            })
            .collect();
        order.sort_by_key(|&(x, z)| (x - ccx).pow(2) + (z - ccz).pow(2));
        // The FPS Boost's "Multithreaded Chunk Loading": off, one chunk at a time.
        let cap = if mc_client::cb::global::multithreaded_chunk_loading(&self.cb.global) {
            self.meshers.threads() * 2
        } else {
            1
        };
        let mesher = Self::mesher_for(&self.settings, &self.cb);
        let started = Instant::now();
        for pos in order {
            if self.meshing.len() >= cap || started.elapsed().as_secs_f32() * 1000.0 >= budget_ms {
                break;
            }
            session.dirty.remove(&pos);
            if !session.game.world.contains(pos.0, pos.1) {
                continue;
            }
            let job = MeshJob {
                pos,
                epoch: self.mesh_epoch,
                world: session.game.world.mesh_snapshot(pos.0, pos.1),
                mesher,
                atlas: Arc::clone(atlas),
            };
            if self.meshers.send(job) {
                self.meshing.insert(pos);
            }
        }
        uploaded
    }

    /// Mesh every dirty chunk before going on (a world just opened, the
    /// options or the atlas just changed). Returns how many were meshed.
    fn mesh_all_now(&mut self) -> usize {
        let mut n = 0;
        loop {
            n += self.update_meshes(f32::INFINITY);
            if self.meshing.is_empty() {
                // Nothing left, or nothing a worker could take.
                return n;
            }
            match self.meshers.recv_timeout(Duration::from_secs(30)) {
                Some(done) => n += usize::from(self.upload_mesh(done)),
                None => return n,
            }
        }
    }

    /// Stream chunks around the player (`ChunkProviderServer` loading and
    /// unloading, `RenderGlobal` marking renderers for update).
    fn stream_chunks(&mut self) {
        self.apply_graphics_options();
        let r = self.radius();
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let (ccx, ccz) = s.player_chunk();
        let time = s.game.total_time;
        // A server's chunks come and go as packets (`S21PacketChunkData`).
        if let Some(stream) = s.stream.as_mut() {
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Stream);
            let u = stream.update(
                &mut s.game.world,
                ccx,
                ccz,
                r + 1,
                4,
                time,
                Some(&s.game.ticks),
            );
            // `AnvilChunkLoader.loadEntities`: their saved block updates
            // (and those population left) join the world's.
            for &(x, z) in u.added.iter().chain(&u.changed) {
                s.game.load_chunk_ticks(x, z);
            }
            for (x, z) in u.added {
                for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let p = (x + dx, z + dz);
                    if (dx, dz) == (0, 0) || s.chunks.contains_key(&p) {
                        s.dirty.insert(p);
                    }
                }
            }
            for p in u.changed {
                if s.chunks.contains_key(&p) {
                    s.dirty.insert(p);
                }
            }
            for p in u.removed {
                s.chunks.remove(&p);
                s.dirty.remove(&p);
            }
        }
        // Blocks the game changed (`WorldRenderer.markDirty`).
        for p in s.game.world.take_dirty() {
            if s.chunks.contains_key(&p) {
                s.dirty.insert(p);
            }
        }
        // Drop meshes that left the view or the world, and queue chunks
        // that entered it.
        let world = &s.game.world;
        s.chunks.retain(|&(x, z), _| {
            (x - ccx).abs() <= r && (z - ccz).abs() <= r && world.contains(x, z)
        });
        s.dirty
            .retain(|&(x, z)| (x - ccx).abs() <= r && (z - ccz).abs() <= r);
        for z in ccz - r..=ccz + r {
            for x in ccx - r..=ccx + r {
                if !s.chunks.contains_key(&(x, z))
                    && !self.meshing.contains(&(x, z))
                    && s.game.world.contains(x, z)
                {
                    s.dirty.insert((x, z));
                }
            }
        }
        // EntityRenderer.renderWorld's "updatechunks", skipped on the
        // frames CheatBreaker's "Slow chunk loading" holds back (finished
        // meshes are still uploaded).
        let update =
            mc_client::cb::global::chunk_load_frame(&self.cb.global, &mut self.chunk_load_timer);
        self.update_meshes(if update { MESH_QUEUE_BUDGET_MS } else { 0.0 });
    }

    /// Leave the world: save the player and the chunks generated here
    /// (`MinecraftServer.stopServer` → `saveAllWorlds`).
    fn close_world(&mut self) {
        self.audio.stop_all();
        let Some(mut s) = self.session.take() else {
            return;
        };
        // Meshes still being built belong to this world.
        self.mesh_epoch += 1;
        self.meshing.clear();
        // WorldClient.sendQuittingDisconnectingPacket: a server keeps its
        // own world.
        s.game.quit();
        if !s.writable {
            return;
        }
        let Some(stream) = s.stream.as_mut() else {
            return;
        };
        let (total_time, day_time) = (s.game.total_time, s.game.day_time);
        let saved = stream.save_all(&mut s.game.world, total_time, Some(&s.game.ticks));
        let (x, y, z) = s.game.entity.feet();
        let e = &s.game.entity.e;
        let progress = Progress {
            player: PlayerPos {
                x,
                y,
                z,
                yaw: e.rotation_yaw,
                pitch: e.rotation_pitch,
                dimension: 0,
            },
            state: Some(&s.game.player),
            total_time,
            day_time,
            now_ms: wall_ms(),
            motion: Some(EntityMotion {
                motion: [e.motion_x, e.motion_y, e.motion_z],
                on_ground: e.on_ground,
                fall_distance: e.fall_distance,
                fire: e.fire as i16,
            }),
            weather: Some(s.game.weather.clock),
        };
        match mc_client::level::save_progress(&s.dir, &progress) {
            Ok(()) => println!(
                "saved `{}`: {saved} chunks, player at ({:.1}, {:.1}, {:.1})",
                s.dir.display(),
                progress.player.x,
                progress.player.y,
                progress.player.z
            ),
            Err(e) => eprintln!("error: couldn't save {}: {e}", s.dir.display()),
        }
    }

    /// `GuiCreateWorld` → `launchIntegratedServer`: choose the spawn,
    /// write the save and open it.
    fn create_world(&mut self, w: &NewWorld) -> Result<PathBuf, String> {
        let saves = mc_client::saves::saves_dir(&self.opts.game_dir);
        let started = Instant::now();
        let generator = WorldGenerator::new(
            w.seed,
            &w.generator,
            w.generator_version(),
            &w.generator_options,
        );
        let spawn = generator.find_spawn();
        if w.bonus_chest {
            eprintln!("warning: the bonus chest is not ported yet; the world has none");
        }
        let dir = mc_client::level::create_world(&saves, w, spawn, wall_ms())
            .map_err(|e| format!("couldn't create {}: {e}", w.folder))?;
        println!(
            "created world `{}` in {} (seed {}, {}), spawn {spawn:?} in {:.2}s",
            w.name,
            dir.display(),
            w.seed,
            w.generator,
            started.elapsed().as_secs_f32()
        );
        Ok(dir)
    }

    /// The world's weather (`World.getRainStrength`,
    /// `getWeightedThunderStrength`) and a lightning flash
    /// (`lastLightningBolt`).
    fn weather(s: &Session, partial: f32) -> Weather {
        let bolt = s.game.last_lightning_bolt;
        Weather {
            rain: s.game.weather.rain(),
            thunder: s.game.weather.thunder(),
            lightning: if bolt > 0 { bolt as f32 - partial } else { 0.0 },
        }
    }

    /// The options rain is drawn with (`Config.isRainFancy`, `isRainSplash`,
    /// `isRainOff`, `particleSetting`).
    fn rain_settings(&self) -> RainSettings {
        RainSettings::new(
            self.settings.of_int("ofRain"),
            self.settings.fancy_graphics,
            self.settings.of_bool("ofRainSplash"),
            self.settings.particles,
        )
    }

    /// OptiFine's particle switches (`Config.isAnimatedFlame` …).
    fn fx_settings(&self) -> FxSettings {
        let s = &self.settings;
        FxSettings {
            flame: s.of_bool("ofAnimatedFlame"),
            smoke: s.of_bool("ofAnimatedSmoke"),
            redstone: s.of_bool("ofAnimatedRedstone"),
            portal: s.of_bool("ofPortalParticles"),
            dripping: s.of_bool("ofDrippingWaterLava"),
            void: s.of_bool("ofVoidParticles"),
            water: s.of_bool("ofWaterParticles"),
            potion: s.of_bool("ofPotionParticles"),
            explosion: s.of_bool("ofAnimatedExplosion"),
        }
    }

    /// OptiFine's fog options (`Config.isFogFancy`, `getFogStart`, …).
    fn fog_options(&self) -> FogOptions {
        let s = &self.settings;
        FogOptions {
            fog_type: FogType::from_option(s.of_int("ofFogType")),
            start: s.of_float("ofFogStart"),
            depth_fog: s.of_bool("ofDepthFog"),
            clear_water: s.of_bool("ofClearWater"),
        }
    }

    /// The frame's render settings for `render::build_scene`.
    fn scene_opts(&self, partial: f32, target: (u32, u32), fog: Option<Fog>) -> SceneOpts {
        let render_distance = self.radius();
        SceneOpts {
            partial,
            third_person: self.third_person,
            fov: self.settings.fov,
            dynamic_fov: self.settings.of_bool("ofDynamicFov"),
            view_bobbing: self.settings.view_bobbing,
            render_distance,
            far_plane: fog::far_plane(render_distance, self.fog_options().fog_type),
            the_end: self.session.as_ref().is_some_and(|s| s.game.is_the_end()),
            fancy_graphics: self.settings.fancy_graphics,
            mesher: Self::mesher_for(&self.settings, &self.cb),
            hide_gui: self.hide_gui,
            target,
            fog,
            zoom: self.zoom,
            entity_distance: mc_client::cb::global::entity_distance(&self.cb.global),
            tile_entity_distance: mc_client::cb::global::tile_entity_distance(&self.cb.global),
            hide_moving_arrows: self
                .cb
                .global
                .bool(mc_client::cb::global::HIDE_MOVING_ARROWS),
            hide_grounded_arrows: self
                .cb
                .global
                .bool(mc_client::cb::global::HIDE_GROUNDED_ARROWS),
            hide_stuck_arrows: self
                .cb
                .global
                .bool(mc_client::cb::global::HIDE_STUCK_ARROWS),
            entity_shadows: self.cb.global.bool(mc_client::cb::global::ENTITY_SHADOWS),
            fire_on_entities: self.cb.fire_on_entities(),
            pack_tweaks: self.cb.pack_tweaks(),
            sky: self.sky_options(),
            perspective: self.cb.perspective(),
            free_look: self.drag_to_look.enabled.then_some(self.drag_to_look.look),
            nametag: mc_client::cb::mods::nametag::NametagStyle::of(
                self.cb.module(mc_client::cb::mods::NAMETAG),
            ),
            block_overlay: mc_client::cb::mods::block_overlay::BlockOverlay::of(
                self.cb.module(mc_client::cb::mods::BLOCK_OVERLAY),
            ),
            hitbox: mc_client::cb::mods::hitbox::Hitbox::of(
                self.cb.module(mc_client::cb::mods::HITBOX),
            ),
        }
    }

    /// OptiFine's sky switches (`Config.isSkyEnabled`, `isSunMoonEnabled`,
    /// `isStarsEnabled`, `isCloudsOff` / `isCloudsFancy`, `ofCloudsHeight`)
    /// and `GameSettings.shouldRenderClouds`.
    fn sky_options(&self) -> SkyOptions {
        let s = &self.settings;
        SkyOptions {
            sky: s.of_bool("ofSky"),
            sun_moon: s.of_bool("ofSunMoon"),
            stars: s.of_bool("ofStars"),
            clouds: Clouds::from_option(s.of_int("ofClouds"), s.fancy_graphics),
            should_render_clouds: s.clouds && self.radius() >= 4,
            clouds_height: s.of_float("ofCloudsHeight"),
        }
    }

    /// Fog colour and fog, the sky and sun brightness from the world time
    /// (`updateFogColor`, `setupFog`), and `World.skylightSubtracted` for
    /// the game.
    fn update_world_params(&mut self, partial: f32) {
        let render_distance = self.radius();
        let gamma = mc_client::cb::global::gamma(&self.cb.global, self.settings.gamma);
        let fullbright = mc_client::cb::global::fullbright(&self.cb.global);
        let fog_options = self.fog_options();
        let opts = self.scene_opts(partial, (854, 480), None);
        let bottom_sky_layer = mc_client::cb::global::show_bottom_sky_layer(
            &self.cb.global,
            self.settings.of_bool("ofCustomSky") && self.custom_sky.is_loaded(),
        );
        let (Some(s), Some(r)) = (self.session.as_mut(), self.renderer.as_mut()) else {
            return;
        };
        // CheatBreaker's World.updateLightByType: no light updates under
        // Fullbright.
        s.game.world.skip_light_updates = fullbright;
        let weather = Self::weather(s, partial);
        let angle = celestial::celestial_angle(s.game.sky_time(), partial);
        s.game.env.skylight_subtracted = celestial::skylight_subtracted(angle, weather);
        // The camera, for what the eye is in (getBlockAtEntityViewpoint).
        let cam = render::camera::setup(&s.game, &opts, 854.0 / 480.0);
        let fog_state = fog::fog_state(&s.game, cam.view.modelview, partial);
        let fog = fog::setup(&fog_options, &fog_state, render_distance);
        let e = &s.game.entity.e;
        let biome = biome_or_default(
            s.game
                .world
                .biome_id(e.pos_x.floor() as i32, e.pos_z.floor() as i32),
        );
        // Entity.getLook(partial).x for the sunrise tint.
        let yaw = e.rotation_yaw.to_radians();
        let pitch = e.rotation_pitch.to_radians();
        let look_x = -yaw.sin() * pitch.cos();
        let base = celestial::fog_color(angle, biome.sky_color(), weather, look_x, render_distance);
        let g = &s.game;
        let brightness = g.fog_color2 + (g.fog_color1 - g.fog_color2) * partial;
        // renderSky's planes: the overworld's, drawn while it runs at all
        // (Sky, Sun & Moon or Stars on); the planes above and at the
        // horizon under Sky alone.
        let sky = opts.sky;
        let surface = render::sky::is_surface_world(g);
        r.world = WorldParams {
            sky_void: surface && sky.any(),
            sky_top: surface && sky.sky,
            sky_bottom: surface && sky.sky && bottom_sky_layer,
            short_render_distance: render_distance <= 4,
            fog_color: fog::finish_fog_color(base, &fog_options, &fog_state, brightness),
            fog: fog.world,
            sky_fog: fog.sky,
            fog_radial: fog.radial,
            sun_brightness: celestial::sun_brightness(angle, weather),
            gamma,
            sky_color: celestial::sky_color(angle, biome.sky_color(), weather),
            above_horizon: (e.pos_y - g.sky_horizon()) as f32,
            lightning_flash: s.game.last_lightning_bolt > 0,
            night_vision: fog_state.night_vision.unwrap_or(0.0),
        };
    }

    /// `Config.isVignetteEnabled`, which `fancyGraphics` is for the
    /// overlay: OptiFine's Vignette Fancy, or Default with fancy graphics.
    fn vignette_enabled(&self) -> bool {
        match self.settings.of_int("ofVignette") {
            1 => false,
            2 => true,
            _ => self.settings.fancy_graphics,
        }
    }

    /// The world state the HUD shows: hardcore hearts and the air bar.
    fn hud_world(&self) -> HudWorld {
        let Some(s) = &self.session else {
            return HudWorld::default();
        };
        HudWorld {
            hardcore: s.hardcore(),
            eyes_in_water: s.game.entity.e.is_inside_of_material(
                &s.game.world,
                "water",
                EYE_HEIGHT,
            ),
            hurt_resistant_time: s.game.client_hurt_resistant_time,
            chat_open: self.screens.last().is_some_and(|s| s.is_chat()),
            fancy_graphics: self.vignette_enabled(),
            first_person: self.third_person == 0,
            // Entity.getBrightness: the provider's lightBrightnessTable
            // (the Nether's starts at 0.1) at the player's light.
            brightness: mc_render::light_brightness(
                s.game.entity.light_level(&s.game.world, &s.game.env),
                if s.game.is_hell() { 0.1 } else { 0.0 },
            ),
        }
    }

    /// What CheatBreaker's HUD mods read from the game this frame.
    fn cb_hud_info(&self) -> mc_client::cb::hud::HudInfo {
        let top = self.screens.last();
        let mut info = mc_client::cb::hud::HudInfo {
            fps: self.fps,
            chat_open: top.is_some_and(|s| s.is_chat()),
            editor_open: top.is_some_and(|s| s.is_hud_editor()),
            layout_editor_open: top.is_some_and(|s| s.is_layout_editor()),
            module_place_open: top.is_some_and(|s| s.is_module_place()),
            screen_open: top.is_some(),
            container_open: top.is_some_and(|s| s.is_container()),
            keys_held: self.raw_keys.clone(),
            mouse_held: self.mouse_down,
            mouse_delta: [self.frame_mouse.0 as f32, self.frame_mouse.1 as f32],
            forward_pressed: self.is_down("key.forward"),
            player_list_key: self.is_down("key.playerlist"),
            username: self.user.username.clone(),
            resource_packs: self.settings.resource_packs.clone(),
            ..Default::default()
        };
        if let Some(s) = &self.session {
            let p = &s.game.entity;
            info.server = s.game.remote.as_ref().map(|r| r.server.ip.clone());
            info.server_icon = s.game.remote.as_ref().and_then(|r| r.server.icon.clone());
            info.pos = [p.e.pos_x, p.e.pos_y, p.e.pos_z];
            info.yaw = p.e.rotation_yaw;
            info.pitch = p.e.rotation_pitch;
            info.sprinting = p.is_sprinting();
            info.sneaking = p.is_sneaking();
            info.flying = s.game.player.abilities.flying;
            info.integrated_server = s.game.remote.is_none();
            let (bx, bz) = (p.e.pos_x.floor() as i32, p.e.pos_z.floor() as i32);
            info.biome = s.game.world.chunk(bx >> 4, bz >> 4).map(|c| {
                mc_world::biome::biome_or_default(c.biome((bx & 15) as usize, (bz & 15) as usize))
                    .name
            });
            (info.player_info, info.max_players) = s.game.player_info_list();
            info.boss = s
                .game
                .remote
                .as_ref()
                .and_then(|r| r.bosses.last().map(|b| (b.name.clone(), b.health_scale())));
            info.pearls_thrown = s.game.pearls_thrown;
            info.xp_level = s.game.player.xp_level;
            info.minimap = self.minimap.as_ref().map(|(m, _)| m.clone());
            info.others = s
                .game
                .players
                .iter()
                .map(|p| (p.name.clone(), [p.e.pos_x, p.e.pos_y, p.e.pos_z]))
                .collect();
        }
        info
    }

    fn draw_list(&self) -> Vec<DrawChunk<'_>> {
        self.session.as_ref().map_or_else(Vec::new, |s| {
            s.chunks
                .values()
                .map(|c| DrawChunk {
                    pos: c.pos,
                    solid: c.solid.as_ref(),
                    translucent: c.translucent.as_ref(),
                })
                .collect()
        })
    }

    /// Create the GUI renderer and load the CheatBreaker fonts.
    fn init_gui(&mut self) -> Result<(), String> {
        let r = self.renderer.as_ref().ok_or("no renderer")?;
        let assets = self
            .assets
            .as_ref()
            .ok_or("original assets not found (set MC_ASSETS)")?;
        let mut gui = GuiRenderer::new(&r.device, &r.queue, r.format());
        let started = Instant::now();
        let fonts = Fonts::load(
            assets,
            &mut Gpu {
                device: &r.device,
                queue: &r.queue,
                gui: &mut gui,
            },
            false,
        )
        .map_err(|e| e.to_string())?;
        self.i18n = I18n::load(assets, &self.settings.language);
        let mut fonts = fonts;
        fonts.vanilla.unicode = self.i18n.unicode || self.settings.force_unicode_font;
        println!(
            "gui: fonts loaded in {:.2}s",
            started.elapsed().as_secs_f32()
        );
        self.tess = Some(TessRenderer::new(&r.device, r.format(), &gui));
        self.gui = Some(gui);
        self.fonts = Some(fonts);
        Ok(())
    }

    /// Upload the block atlas for item icons (`TextureMap.locationBlocksTexture`
    /// bound by `RenderItem`) and read the inventory tints.
    fn upload_item_atlas(&mut self) {
        let (Some(r), Some(gui), Some(atlas)) = (
            self.renderer.as_ref(),
            self.gui.as_mut(),
            self.atlas.as_ref(),
        ) else {
            return;
        };
        if let Some((old, _, _)) = self.item_atlas.take() {
            gui.delete(old);
        }
        let tex = gui.create_texture(
            &r.device,
            &r.queue,
            atlas.width(),
            atlas.height(),
            &atlas.pixels,
            Filter::Nearest,
        );
        let tint = |name: &str, default: u32| {
            self.assets
                .as_ref()
                .and_then(|a| a.colormap(name).ok())
                .map_or(default, |c| c.get(0.5, 1.0) & 0xFF_FFFF)
        };
        let grass = tint("grass", 0x48B518);
        let foliage = tint("foliage", 0x48B518);
        self.item_atlas = Some((tex, grass, foliage));
    }

    /// `Minecraft.refreshResources` for the parts that depend on the
    /// options: translations and the unicode font flag.
    fn refresh_resources(&mut self) {
        if let Some(assets) = self.assets.as_ref() {
            self.i18n = I18n::load(assets, &self.settings.language);
        }
        let unicode = self.i18n.unicode || self.settings.force_unicode_font;
        if let Some(f) = self.fonts.as_mut() {
            f.vanilla.unicode = unicode;
        }
        if let Err(e) = self.settings.save(&self.opts.game_dir) {
            eprintln!("could not save options: {e}");
        }
        if let Some((mut ctx, screens)) = ctx!(self) {
            for s in screens.iter_mut() {
                s.init(&mut ctx);
            }
        }
    }

    /// `Minecraft.refreshResources` after the resource pack selection
    /// changed: layer the packs over the default resources, then reload
    /// the textures, fonts, sounds and block atlas and rebuild the chunk
    /// meshes.
    fn apply_resource_packs(&mut self) {
        let packs =
            mc_client::resource_packs::sources(&self.opts.game_dir, &self.settings.resource_packs);
        println!("resource packs: {:?}", self.settings.resource_packs);
        if let Some(a) = self.assets.as_mut() {
            a.set_packs(packs);
        }
        self.audio.reload(self.assets.as_ref());
        if let Some(gui) = self.gui.as_mut() {
            self.textures.clear(gui);
        }
        if let Some(a) = self.assets.as_ref() {
            self.textures.start_preload(a);
        }
        if let (Some(r), Some(gui), Some(assets)) = (
            self.renderer.as_ref(),
            self.gui.as_mut(),
            self.assets.as_ref(),
        ) {
            let unicode = self.fonts.as_ref().is_some_and(|f| f.vanilla.unicode);
            match Fonts::load(
                assets,
                &mut Gpu {
                    device: &r.device,
                    queue: &r.queue,
                    gui,
                },
                unicode,
            ) {
                Ok(mut f) => {
                    f.vanilla.unicode = unicode;
                    self.fonts = Some(f);
                }
                Err(e) => eprintln!("warning: could not reload fonts: {e}"),
            }
        }
        if self.renderer.is_some() {
            let mut atlas = self.build_atlas();
            if let Some(r) = self.renderer.as_mut() {
                r.set_atlas(&atlas, self.settings.mipmap_levels);
                self.applied_mipmaps = self.settings.mipmap_levels;
            }
            self.atlas_animations = atlas.take_animations();
            self.atlas = Some(Arc::new(atlas));
            self.upload_item_atlas();
            self.remesh();
        }
        self.applied_custom_sky = None;
        self.apply_custom_sky();
        self.load_texture_animations();
        self.refresh_resources();
    }

    /// `TextureAnimations.update` and `TextureUtils.update` on a resource
    /// reload: the packs' custom animations, and the clock and compass,
    /// which turn from the start whether drawn or not (`iconClock`,
    /// `iconCompass`).
    fn load_texture_animations(&mut self) {
        let (Some(r), Some(gui), Some(assets)) = (
            self.renderer.as_ref(),
            self.gui.as_mut(),
            self.assets.as_ref(),
        ) else {
            return;
        };
        self.custom_animations = CustomAnimations::load(assets, self.settings.anaglyph);
        if !self.custom_animations.is_empty() {
            println!(
                "custom texture animations: {}",
                self.custom_animations.len()
            );
        }
        let mut gpu = Gpu {
            device: &r.device,
            queue: &r.queue,
            gui,
        };
        for item in ["clock", "compass"] {
            self.textures.get_sized(
                &mut gpu,
                assets,
                &format!("minecraft/textures/items/{item}.png"),
            );
        }
    }

    /// `TextureManager.tick`: the block atlas's animated textures
    /// (`TextureMap.updateAnimations`), the item textures' with the clock
    /// and compass, and OptiFine's custom animations
    /// (`TextureAnimations.updateCustomAnimations`).
    fn tick_textures(&mut self) {
        // The FPS Boost's "Lower Animation Ticks": every other tick skipped.
        if mc_client::cb::global::lower_animation_ticks(&self.cb.global) {
            self.animation_tick = self.animation_tick.wrapping_add(1);
            if self.animation_tick & 1 != 0 {
                return;
            }
        }
        let settings = &self.settings;
        if let Some(r) = self.renderer.as_ref() {
            let cells = self
                .atlas_animations
                .tick(|name| texture_animation::terrain_animation_active(name, settings));
            for cell in &cells {
                r.update_atlas_cell(cell);
                // The copy items and entities are drawn with.
                if let (Some(gui), Some((texture, _, _))) = (self.gui.as_ref(), self.item_atlas) {
                    gui.update_texture_region(
                        &r.queue,
                        texture,
                        cell.x,
                        cell.y,
                        cell.size,
                        cell.size,
                        cell.pixels,
                    );
                }
            }
        }
        let world = self.session.as_ref().map(|s| {
            let g = &s.game;
            let e = &g.entity.e;
            // World.getSpawnPoint: what the server sent, else the save's.
            let spawn = match &g.remote {
                Some(r) => (r.spawn.0, r.spawn.2),
                None => s.info.as_ref().map_or((8, 8), |i| (i.spawn.0, i.spawn.2)),
            };
            ItemSpriteWorld {
                celestial_angle: celestial::celestial_angle(g.sky_time(), 1.0),
                surface: render::sky::is_surface_world(g),
                spawn,
                pos: (e.pos_x, e.pos_z),
                yaw: e.rotation_yaw,
            }
        });
        self.textures
            .tick_item_sprites(settings.of_bool("ofAnimatedItems"), world.as_ref());
        if settings.of_bool("ofAnimatedTextures")
            && !self.custom_animations.is_empty()
            && let (Some(r), Some(gui), Some(assets)) = (
                self.renderer.as_ref(),
                self.gui.as_mut(),
                self.assets.as_ref(),
            )
        {
            let mut gpu = Gpu {
                device: &r.device,
                queue: &r.queue,
                gui,
            };
            self.custom_animations
                .tick(&mut gpu, &mut self.textures, assets);
        }
    }

    /// Mesh every loaded chunk again (`RenderGlobal.loadRenderers`).
    fn remesh(&mut self) {
        if let Some(s) = self.session.as_mut() {
            let loaded: Vec<_> = s.chunks.keys().copied().collect();
            s.dirty.extend(loaded);
        }
        self.mesh_all_now();
    }

    /// `displayGuiScreen` for a new screen on top of the stack.
    fn push_screen(&mut self, mut screen: Box<dyn Screen>) {
        if let Some((mut ctx, screens)) = ctx!(self) {
            screen.init(&mut ctx);
            // CheatBreaker's GuiScreen.blurGui: a screen opened over the
            // game (`mc.lastScreen == null`) fades its background in again.
            if screens.is_empty() {
                mc_client::gui::widgets::restart_blur_colors(ctx.now);
            }
            screens.push(screen);
        }
    }

    fn pop_screen(&mut self) {
        if let Some((mut ctx, screens)) = ctx!(self) {
            if let Some(mut s) = screens.pop() {
                s.removed(&mut ctx);
            }
            // Re-initialise the screen we return to, as displayGuiScreen does.
            if let Some(top) = screens.last_mut() {
                top.init(&mut ctx);
            }
        }
    }

    fn apply(&mut self, action: Action) {
        // The whitelist: an account not on it plays neither a world nor a
        // server.
        let plays = match &action {
            Action::Open(s) => s.is_connecting(),
            Action::LoadWorld(_)
            | Action::CreateWorld(_)
            | Action::Connect(_)
            | Action::JoinServer(_) => true,
            _ => false,
        };
        if plays && let Some(why) = self.cb.whitelist.refusal(&self.user.username) {
            self.close_world();
            while !self.screens.is_empty() {
                self.pop_screen();
            }
            self.push_screen(Box::new(MainMenu::new()));
            self.push_screen(Box::new(Disconnected::new(
                "Whitelist",
                Component::text(why),
                None,
            )));
            return;
        }
        match action {
            Action::None => {}
            Action::Open(s) => {
                // GuiConnecting's constructor: mc.loadWorld(null).
                if s.is_connecting() {
                    self.close_world();
                }
                self.push_screen(s)
            }
            Action::Replace(mut s) => {
                if s.is_connecting() {
                    self.close_world();
                }
                if let Some((mut ctx, screens)) = ctx!(self) {
                    if let Some(mut old) = screens.pop() {
                        old.removed(&mut ctx);
                    }
                    // `mc.lastScreen` is the replaced screen: no blurGui
                    // restart.
                    s.init(&mut ctx);
                    screens.push(s);
                }
            }
            Action::Back => {
                self.pop_screen();
                // Back to the title screen without a world: Java's
                // `displayGuiScreen(null)`, or the `VanillaMenu` that the
                // server list after a lost connection returns to.
                if self.session.is_none() && self.screens.last().is_none_or(|s| s.is_main_menu()) {
                    self.clear_chat_on_relog();
                }
                if self.screens.is_empty() && self.session.is_none() {
                    self.push_screen(Box::new(MainMenu::new()));
                }
            }
            Action::CloseAll => {
                while !self.screens.is_empty() {
                    self.pop_screen();
                }
                if self.session.is_none() {
                    // `displayGuiScreen(new VanillaMenu())`.
                    self.clear_chat_on_relog();
                    self.push_screen(Box::new(MainMenu::new()));
                }
            }
            Action::LoadWorld(dir) => {
                self.close_world();
                if let Err(e) = self.open_world(dir, true) {
                    eprintln!("error: {e}");
                } else {
                    self.apply(Action::CloseAll);
                }
            }
            Action::CreateWorld(w) => {
                self.close_world();
                match self
                    .create_world(&w)
                    .and_then(|dir| self.open_world(dir, true))
                {
                    Ok(()) => self.apply(Action::CloseAll),
                    Err(e) => {
                        eprintln!("error: {e}");
                        self.apply(Action::CloseAll);
                    }
                }
            }
            Action::Connect(server) => {
                // GuiConnecting over the title screen, the world gone.
                self.close_world();
                while !self.screens.is_empty() {
                    self.pop_screen();
                }
                self.push_screen(Box::new(MainMenu::new()));
                self.push_screen(Box::new(Connecting::new(*server)));
            }
            Action::JoinServer(j) => {
                // NetHandlerLoginClient.handleLoginSuccess: the connection
                // is in the PLAY state, GuiConnecting still showing.
                let j = *j;
                let server = j.server.clone();
                if let mc_client::net::Wire::V47(t) = &j.wire {
                    t.set_log(&self.opts.game_dir.join("v47-debug.log"));
                }
                match Connection::with_wire(j.stream, j.ciphers, j.wire) {
                    Ok(conn) => {
                        self.pending = Some(Box::new(Remote::new(conn, j.server, j.name, j.uuid)))
                    }
                    Err(e) => self.apply(Action::Replace(Box::new(Disconnected::new(
                        "connect.failed",
                        Component::translate(
                            "disconnect.genericReason",
                            vec![Component::text(format!("Internal Exception: {e}"))],
                        ),
                        Some(server),
                    )))),
                }
            }
            Action::Disconnect => {
                self.close_world();
                self.apply(Action::CloseAll);
            }
            Action::Quit => {
                self.close_world();
                self.quit = true;
            }
            Action::Respawn => {
                // EntityClientPlayerMP.respawnPlayer:
                // C16PacketClientStatus(PERFORM_RESPAWN); a server answers
                // with S07PacketRespawn.
                if self.is_remote() {
                    if let Some(s) = &self.session {
                        s.game.send(ClientPacket::ClientStatus { action: 0 });
                    }
                } else {
                    self.respawn();
                }
                self.apply(Action::CloseAll);
            }
            Action::RefreshResources => self.refresh_resources(),
            Action::SetSession(session) => {
                // Minecraft.setSession; a saved account is played as again
                // on the next start.
                if let Some(id) = session.profile_id() {
                    let mut store = self.accounts.lock().unwrap_or_else(|e| e.into_inner());
                    if store.get(&id).is_some() && store.active.as_deref() != Some(id.as_str()) {
                        store.active = Some(id);
                        if let Err(e) = store.save() {
                            tracing::warn!("Could not save the accounts: {e}");
                        }
                    }
                }
                println!("Session: {}", session.username);
                self.skins.set_session_id(session.profile_id());
                self.user = session;
                if let Some((mut ctx, screens)) = ctx!(self) {
                    for s in screens.iter_mut() {
                        s.init(&mut ctx);
                    }
                }
            }
            Action::ApplyResourcePacks => {
                self.pop_screen();
                self.apply_resource_packs();
            }
            Action::SetLanguage(code) => {
                self.settings.language = code;
                self.refresh_resources();
            }
            Action::Confirm(result, id) => self.confirm(result, id, None),
            Action::Reply(result, id, data) => self.confirm(result, id, Some(data)),
        }
        self.after_screen_change();
    }

    /// Close a dialog and report its answer to the screen below.
    fn confirm(&mut self, result: bool, id: i32, data: Option<Box<dyn std::any::Any>>) {
        if let Some((mut ctx, screens)) = ctx!(self)
            && let Some(mut dialog) = screens.pop()
        {
            dialog.removed(&mut ctx);
        }
        let next = ctx!(self).and_then(|(mut ctx, screens)| {
            screens.last_mut().map(|top| {
                let a = match data {
                    Some(d) => top.reply(&mut ctx, result, id, d),
                    None => top.confirm(&mut ctx, result, id),
                };
                top.init(&mut ctx);
                a
            })
        });
        if let Some(a) = next {
            self.apply(a);
        }
    }

    /// The LWJGL code a key binding is set to.
    fn binding(&self, desc: &str) -> i32 {
        mc_client::keys::KEY_BINDINGS
            .iter()
            .find(|k| k.description == desc)
            .map_or(0, |k| k.code(&self.settings))
    }

    /// `KeyBinding.getIsKeyPressed`
    fn is_down(&self, desc: &str) -> bool {
        let code = self.binding(desc);
        code != 0 && self.keys_down.contains(&code)
    }

    /// `KeyBinding.isPressed`, drained: the presses since the last tick.
    fn take_presses(&mut self, desc: &str) -> u32 {
        let code = self.binding(desc);
        self.presses.remove(&code).unwrap_or(0)
    }

    /// `KeyBinding.isPressed`: one press since the last tick, taken.
    fn take_press(&mut self, desc: &str) -> bool {
        let code = self.binding(desc);
        match self.presses.get_mut(&code) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        }
    }

    /// The Perspective mod's looks (`ModuleDragToLook`, `ModuleSnapLook`):
    /// their `TickEvent` handlers end a held look once its key is up, or a
    /// toggled one on its key's next press; then `runTickKeyboard` starts
    /// them from the presses left, while no screen is open.
    fn tick_looks(&mut self) {
        use mc_client::cb::perspective::{KEY_BACK_LOOK, KEY_DRAG_TO_LOOK, KEY_FRONT_LOOK, Look};
        let p = self.cb.perspective();
        if self.drag_to_look.enabled {
            let end = if p.toggle_drag_to_look {
                self.take_press(KEY_DRAG_TO_LOOK)
            } else {
                !self.is_down(KEY_DRAG_TO_LOOK)
            };
            if end {
                self.drag_to_look.end(&mut self.third_person);
            }
        }
        if self.snap_look.enabled {
            let end = if self.snap_look.toggled(&p) {
                self.take_press(KEY_BACK_LOOK) || self.take_press(KEY_FRONT_LOOK)
            } else {
                !self.is_down(KEY_BACK_LOOK) && !self.is_down(KEY_FRONT_LOOK)
            };
            if end {
                self.snap_look.end(&mut self.third_person);
            }
        }
        if !self.screens.is_empty() {
            return;
        }
        let Some(s) = self.session.as_ref() else {
            return;
        };
        let e = &s.game.entity.e;
        let player = Look {
            yaw: e.rotation_yaw,
            prev_yaw: e.prev_rotation_yaw,
            pitch: e.rotation_pitch,
            prev_pitch: e.prev_rotation_pitch,
        };
        while self.take_press(KEY_DRAG_TO_LOOK) {
            self.drag_to_look.toggle(&p, player, &mut self.third_person);
        }
        while self.take_press(KEY_BACK_LOOK) {
            self.snap_look.toggle(&p, 1, &mut self.third_person);
        }
        while self.take_press(KEY_FRONT_LOOK) {
            self.snap_look.toggle(&p, 2, &mut self.third_person);
        }
    }

    /// Whether the world is a server's (`!isIntegratedServerRunning()`
    /// with a world loaded).
    fn is_remote(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.game.is_remote())
    }

    /// Whether the game has the input (`currentScreen == null &&
    /// inGameHasFocus`).
    fn in_game_focus(&self) -> bool {
        self.screens.is_empty() && (self.cursor_locked || self.simulated_clock)
    }

    /// The keys and buttons of one tick (`Minecraft.runTick`'s key handling
    /// and `MovementInputFromOptions`).
    fn tick_input(&mut self) -> TickInput {
        let focus = self.in_game_focus();
        let keys = InputState {
            forward: self.is_down("key.forward"),
            back: self.is_down("key.back"),
            left: self.is_down("key.left"),
            right: self.is_down("key.right"),
            jump: self.is_down("key.jump"),
            sneak: self.is_down("key.sneak"),
            sprint: self.is_down("key.sprint"),
        };
        TickInput {
            keys,
            attack_held: self.is_down("key.attack"),
            use_held: self.is_down("key.use"),
            attack_presses: self.take_presses("key.attack"),
            use_presses: self.take_presses("key.use"),
            pick_presses: self.take_presses("key.pickItem"),
            drop_presses: self.take_presses("key.drop"),
            drop_stack: self.modifiers.control_key(),
            focus,
        }
    }

    /// `Minecraft.runTick`: the screen's `updateScreen`, then the world
    /// while the game is not paused.
    fn run_tick(&mut self) {
        // Taken off the whitelist while playing: back to the title screen.
        if self.session.is_some()
            && self.cb.whitelist.verdict(&self.user.username)
                == mc_client::cb::whitelist::Verdict::Denied
        {
            self.apply(Action::LoadWorld(std::path::PathBuf::new()));
            return;
        }
        self.poll_pending_join();
        // CheatBreaker's TickEvent, before the screen's input and update.
        self.cb_tick();
        // An emote is seen from the front, and the view comes back after.
        self.cb
            .cosmetics
            .tick(self.clock_ms, &mut self.third_person);
        // Shared with the other players of the port.
        let worn = self.cb.cosmetics.worn.clone();
        self.cb
            .cosmetics_sync
            .publish(&self.user.username, &worn, self.clock_ms);
        self.tick_looks();
        if let Some((mut ctx, screens)) = ctx!(self)
            && let Some(top) = screens.last_mut()
        {
            top.tick(&mut ctx);
        }
        let packets = self
            .screens
            .last_mut()
            .map(|s| s.take_packets())
            .unwrap_or_default();
        if let Some(s) = &self.session {
            for p in packets {
                s.game.send(p);
            }
        }
        // Sound volumes follow the options (`SoundHandler.setSoundLevel`).
        for (name, &v) in &self.settings.sound_levels {
            if let Some(c) = SoundCategory::from_name(name) {
                self.audio.set_volume(c, v);
            }
        }
        self.audio.tick();
        // isGamePaused: only a single-player game stops for a screen.
        let remote = self.is_remote();
        let paused = !remote && self.screens.last().is_some_and(|s| s.pauses_game());
        // TextureManager.tick, menus included, but not while paused.
        if !paused {
            self.tick_textures();
        }
        if paused {
            if let Some(s) = self.session.as_mut() {
                s.game.tick_paused();
                self.play_world_events();
            }
            return;
        }
        if self.session.is_none() {
            return;
        }
        let input = self.tick_input();
        let difficulty = self.settings.difficulty;
        let rain_settings = self.rain_settings();
        let fov_options = self.cb.perspective().fov_options();
        // EntityRenderer.updateRenderer: the smooth camera's step.
        self.smooth_camera.tick(self.settings.mouse_sensitivity);
        let fx_settings = self.fx_settings();
        let settings = self.client_settings();
        let username = self.user.username.clone();
        let creative_items_tab = self.screens.last().is_some_and(|s| s.creative_items_tab());
        let view_distance = self.radius();
        let Some(s) = self.session.as_mut() else {
            return;
        };
        s.game.rain_settings = rain_settings;
        s.game.fov_options = fov_options;
        s.game.fx_settings = fx_settings;
        // IntegratedServer.tick: the server's view distance follows
        // renderDistanceChunks.
        s.game.view_distance = view_distance;
        // GameSettings.saveOptions → sendSettingsToServer.
        s.game.send_settings(settings);
        s.game.creative_items_tab = creative_items_tab;
        // Lines typed into GuiChat (EntityClientPlayerMP.sendChatMessage).
        for line in std::mem::take(&mut s.game.player.sent_chat) {
            if s.game.send_chat(&line, &username) {
                // `chatMod.dingCooldown.add(System.currentTimeMillis())`.
                mc_client::cb::mods::chat::sent(&mut self.cb, self.clock_ms);
            }
        }
        // What GuiChat asked completions for (C14PacketTabComplete).
        if let Some(text) = s.game.player.tab_complete.take() {
            s.game.tab_complete(&text, &username);
        }
        // What the inventory screens did (PlayerControllerMP.windowClick).
        s.game.drain_container_actions();
        // Stacks thrown out of the inventory screens.
        for stack in std::mem::take(&mut s.game.player.thrown) {
            s.game.throw_item(stack);
        }
        if !remote {
            s.game.env.difficulty = difficulty;
        }
        s.game.tick(&input);
        self.hud.tick(&s.game.player);
        self.play_world_events();
        self.handle_ui_requests();
        let Some(s) = self.session.as_ref() else {
            return;
        };
        // displayGuiScreen(null) with a dead player opens GuiGameOver.
        if s.game.player.health <= 0.0 && self.screens.is_empty() {
            let hardcore = s.hardcore();
            let singleplayer = !s.game.is_remote();
            self.push_screen(Box::new(GuiGameOver::new(hardcore, singleplayer)));
            self.after_screen_change();
        }
    }

    /// CheatBreaker's `TickEvent`, and the state its settings' conditions
    /// and the particle code read.
    fn cb_tick(&mut self) {
        self.cb.env.sky_enabled = self.settings.of_bool("ofSky");
        // renderVignette moves an amplified vignette's maximum up to its
        // minimum, while it is drawn.
        if self.vignette_enabled() && self.session.is_some() {
            self.cb.fix_vignette_range();
        }
        self.cb.env.debug_user = mc_client::cb::global::is_debug_user(&self.user.player_id);
        self.cb.sync_keys_from(&self.settings);
        let server = self
            .session
            .as_ref()
            .and_then(|s| s.game.remote.as_ref())
            .map(|r| r.server.ip.clone());
        let info = self.cb_hud_info();
        let mut cx = mc_client::cb::TickCtx {
            now_ms: self.clock_ms,
            server: server.as_deref(),
            info: &info,
            settings: &self.settings,
            game_dir: &self.opts.game_dir,
        };
        self.cb.tick(&mut cx);
        let particles = self.cb.particles();
        mc_client::cb::particles::publish(&particles);
        let hit_fix = self
            .cb
            .module(mc_client::cb::mods::HIT_FIX)
            .is_some_and(|m| m.enabled);
        mc_client::cb::mods::hit_fix::publish(hit_fix);
        // The Time Changer: the time the sky and the light show.
        let daylight = self.session.as_ref().is_some_and(|s| s.game.daylight_cycle);
        let (sky_time, horizon) = mc_client::cb::mods::time_changer::tick(&mut self.cb, daylight);
        let env = mc_client::cb::mods::environment_changer::Environment::of(
            self.cb.module(mc_client::cb::mods::ENVIRONMENT_CHANGER),
        );
        if let Some(s) = self.session.as_mut() {
            s.game.effects.cb = particles;
            s.game.visual_day_time = sky_time;
            s.game.horizon_offset = horizon;
            // The Environment Changer's weather.
            s.game.weather.forced = env.forced;
            s.game.weather.snow = env.snow;
        }
    }

    /// HitFix's drain of the server's packets outside a tick
    /// ([`Game::drain_packets`]), and what their handlers do at once in
    /// Java: the sounds they play and the screens they open.
    fn drain_packets(&mut self) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        if s.game.drain_packets() {
            self.play_world_events();
            self.handle_ui_requests();
        }
    }

    /// The sounds the world played since the last call
    /// (`WorldClient.playSound` and the sound packets).
    fn play_world_events(&mut self) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        for ev in s.game.events.0.drain(..) {
            if let WorldEvent::Sound {
                name,
                pos,
                volume,
                pitch,
            } = ev
            {
                let p = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
                self.audio.play_at(&name, p, volume, pitch);
            }
        }
    }

    /// Advance the clock and run the ticks due (`Timer.updateTimer`: at most
    /// ten per frame, the rest dropped).
    fn advance(&mut self, dt_ms: f32) {
        if self.simulated_clock {
            self.clock_ms += dt_ms as i64;
        } else {
            self.clock_ms = wall_ms();
        }
        self.tick_accumulator += dt_ms;
        // GlobalSettings.hitFix, read once a frame as runGameLoop reads it.
        let hit_fix = self.cb.global.bool(mc_client::cb::global::HIT_FIX);
        let mut ticks = 0;
        while self.tick_accumulator >= 50.0 && ticks < 10 {
            self.tick_accumulator -= 50.0;
            ticks += 1;
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Tick);
            // HitFix: what came in is handled before the tick's physics
            // (ClientTickEvent START).
            if hit_fix {
                self.drain_packets();
            }
            self.run_tick();
        }
        self.tick_accumulator %= 50.0;
        // HitFix: and on the frames between ticks (RenderTickEvent START).
        if hit_fix {
            self.drain_packets();
        }
        self.update_skins();
        self.stream_chunks();
        self.play_sounds();
        self.sync_fullscreen_options();
    }

    /// The skin manager's side of the frame: the players made since the
    /// last one go to it (`AbstractClientPlayer`'s constructor), and the
    /// tasks it scheduled on the game thread run (`runGameLoop`): finished
    /// images are uploaded and their players called back.
    fn update_skins(&mut self) {
        // AbstractClientPlayer's constructor: the CheatBreaker cape (not
        // ported) or else, with "Show OptiFine Capes", OptiFine's.
        let optifine_capes = self
            .cb
            .global
            .bool(mc_client::cb::global::SHOW_OPTIFINE_CAPES);
        if let Some(s) = self.session.as_mut() {
            for request in std::mem::take(&mut s.game.skin_requests) {
                let (owner, profile) = match request {
                    mc_client::game::SkinRequest::Local => (
                        Owner::Local,
                        // Session.func_148256_e(): no properties.
                        GameProfile {
                            id: self.user.profile_id(),
                            name: self.user.username.clone(),
                            properties: Vec::new(),
                        },
                    ),
                    mc_client::game::SkinRequest::Other { entity_id, profile } => (
                        Owner::Player {
                            entity_id,
                            name: profile.name.clone(),
                        },
                        profile,
                    ),
                };
                self.skins.player_created(owner, profile, optifine_capes);
            }
        }
        let (found, images) = self.skins.poll();
        self.skin_images.extend(images);
        if !self.skin_images.is_empty()
            && let (Some(r), Some(gui)) = (self.renderer.as_ref(), self.gui.as_mut())
        {
            let mut gpu = Gpu {
                device: &r.device,
                queue: &r.queue,
                gui,
            };
            for i in self.skin_images.drain(..) {
                let (w, h) = i.image.dimensions();
                self.textures
                    .set_dynamic(&mut gpu, &i.location, w, h, i.image.as_raw());
            }
        }
        if let Some(s) = self.session.as_mut() {
            for f in &found {
                s.game.set_player_texture(f);
            }
        }
    }

    /// The GUI sounds requested by screens.
    fn play_sounds(&mut self) {
        for s in self.sounds.drain(..) {
            self.audio.play_ui(&s, 1.0);
        }
    }

    /// A key event: to the open screen (`keyTyped`), else to the key
    /// bindings (`KeyBinding.setKeyBindState`) and the in-game keys.
    /// `repeat` is `Keyboard.isRepeatEvent`.
    fn key_event(&mut self, code: Option<KeyCode>, pressed: bool, ch: Option<char>, repeat: bool) {
        let lwjgl = code.map_or(0, mc_client::keys::lwjgl_code);
        // Keyboard.isKeyDown, whatever the screen.
        if lwjgl != 0 {
            if pressed {
                self.raw_keys.insert(lwjgl);
            } else {
                self.raw_keys.remove(&lwjgl);
            }
        }
        if !self.screens.is_empty() {
            if pressed {
                self.key_code = lwjgl;
                let key = code.map_or(Key::Other, screen_key);
                let action = ctx!(self).and_then(|(mut ctx, screens)| {
                    screens
                        .last_mut()
                        .map(|top| top.key_typed(&mut ctx, key, ch))
                });
                if let Some(a) = action {
                    self.apply(a);
                }
                self.after_screen_change();
                // GuiScreen.handleKeyboardInput, after keyTyped.
                self.display_keys(lwjgl, repeat);
            } else {
                self.keys_down.remove(&lwjgl);
            }
            return;
        }
        if lwjgl == 0 {
            return;
        }
        self.binding_event(lwjgl, pressed);
        if !pressed {
            return;
        }
        // Minecraft.runTick, before the in-game keys.
        self.display_keys(lwjgl, repeat);
        // CheatBreaker's KeyboardEvent: the mods' toggle key bindings.
        if let Some(s) = self.session.as_mut() {
            self.cb.key_pressed(lwjgl);
            // The Auto Text mod's lines go out as typed chat.
            let lines = mc_client::cb::mods::auto_text::take(&mut self.cb);
            s.game.player.sent_chat.extend(lines);
        }
        if lwjgl == 1 {
            // Minecraft.runTick: Escape → displayInGameMenu.
            self.display_ingame_menu();
            return;
        }
        if self.session.is_none() {
            return;
        }
        // F1 toggles hideGUI.
        if lwjgl == 59 {
            self.hide_gui = !self.hide_gui;
        }
        if !repeat {
            self.debug_keys(lwjgl);
        }
        let bound = |app: &App, desc: &str| app.binding(desc) == lwjgl;
        // keyBindTogglePerspective: first person → behind → in front.
        if bound(self, "key.togglePerspective") {
            self.third_person = (self.third_person + 1) % 3;
        }
        // keyBindSmoothCamera: the cinematic camera.
        if bound(self, "key.smoothCamera") {
            self.smooth_camera.on = !self.smooth_camera.on;
        }
        // Minecraft.runTick: keyBindsHotbar and keyBindInventory.
        if let Some(n) = (0..9).find(|n| bound(self, &format!("key.hotbar.{}", n + 1))) {
            if let Some(s) = self.session.as_mut() {
                s.game.player.inventory.current = n;
            }
            return;
        }
        if bound(self, "key.inventory") {
            // C16PacketClientStatus(OPEN_INVENTORY_ACHIEVEMENT), then
            // GuiInventory, which is the creative inventory in creative
            // mode.
            if let Some(s) = &self.session {
                s.game.send(ClientPacket::ClientStatus { action: 2 });
            }
            let creative = self
                .session
                .as_ref()
                .is_some_and(|s| s.game.player.creative());
            if creative {
                self.push_screen(Box::new(GuiContainerCreative::new()));
            } else {
                self.push_screen(Box::new(GuiInventory::new()));
            }
            self.after_screen_change();
            return;
        }
        // keyBindChat and keyBindCommand, unless the chat is hidden.
        let chat_shown = self.settings.chat_visibility != 2;
        if chat_shown && bound(self, "key.chat") {
            self.push_screen(Box::new(GuiChat::new("")));
            self.after_screen_change();
        } else if chat_shown && bound(self, "key.command") {
            self.push_screen(Box::new(GuiChat::new("/")));
            self.after_screen_change();
        }
        // CheatBreaker's Emote key (B) opens the emote wheel.
        if bound(self, "Emote") {
            self.push_screen(Box::new(mc_client::gui::cosmetics::EmoteWheel::new()));
            self.after_screen_change();
        }
        // Minecraft.runTick: CheatBreaker's keyBindOpenMenu (Right Shift)
        // opens HudLayoutEditorGui.
        if bound(self, "Open Menu") {
            use mc_client::gui::hud_editor::editor::{HudLayoutEditorGui, open_menu_pressed};
            if open_menu_pressed(&mut self.cb) {
                self.push_screen(Box::new(HudLayoutEditorGui::new()));
                self.after_screen_change();
            }
        }
    }

    /// `Minecraft.runTick`'s debug keys, with no screen open: F3 shows or
    /// hides the debug screen; with F3 held, T or S reload the resources,
    /// A meshes the chunks again, H turns the advanced tooltips and P the
    /// pause on lost focus on or off.
    fn debug_keys(&mut self, code: i32) {
        const F3: i32 = 61;
        if self.raw_keys.contains(&F3) {
            match code {
                20 | 31 => self.refresh_resources(),
                30 => self.remesh(),
                35 | 25 => {
                    if code == 35 {
                        self.settings.advanced_item_tooltips =
                            !self.settings.advanced_item_tooltips;
                    } else {
                        self.settings.pause_on_lost_focus = !self.settings.pause_on_lost_focus;
                    }
                    if let Err(e) = self.settings.save(&self.opts.game_dir) {
                        eprintln!("could not save options: {e}");
                    }
                }
                _ => {}
            }
        }
        if code == F3 {
            self.show_debug = !self.show_debug;
        }
    }

    /// The Zans Minimap's image: drawn again when the player crosses into
    /// another block (at most every 100 ms), each second for the blocks
    /// that change, and when its size changes; dropped while the mod is
    /// off.
    fn update_minimap(&mut self) {
        use mc_client::cb::mods::minimap;
        let wanted = minimap::wanted_radius(self.cb.module(mc_client::cb::mods::MINIMAP));
        let (Some(radius), Some(s)) = (wanted, self.session.as_ref()) else {
            self.minimap = None;
            return;
        };
        let e = &s.game.entity.e;
        let center = (e.pos_x.floor() as i32, e.pos_z.floor() as i32);
        let due = match &self.minimap {
            None => true,
            Some((img, at)) => {
                let age = at.elapsed();
                img.radius != radius
                    || age >= Duration::from_secs(1)
                    || (img.center != center && age >= Duration::from_millis(100))
            }
        };
        if !due {
            return;
        }
        let generation = self.minimap.as_ref().map_or(0, |(m, _)| m.generation + 1);
        let img = minimap::render_map(&s.game.world, center.0, center.1, radius, generation);
        self.minimap = Some((std::sync::Arc::new(img), Instant::now()));
    }

    /// The world's post pass this frame (the motion blur, Color Saturation
    /// and Container Blur), `None` when it changes nothing.
    fn post_params(&self, height: u32) -> Option<mc_render::motion_blur::PostParams> {
        use mc_client::cb::mods;
        let blur = self.motion_blur();
        let p = mc_render::motion_blur::PostParams {
            phosphor: blur.map(|b| b.phosphor),
            old: blur.is_some_and(|b| b.old),
            color: mods::color_saturation::color(self.cb.module(mods::COLOR_SATURATION))
                .unwrap_or([0.0, 1.0, 1.0, 1.0]),
            blur: mods::container_blur::radius(
                self.cb.module(mods::CONTAINER_BLUR),
                self.screens.last().is_some_and(|s| s.is_container()),
                height,
            ),
        };
        (self.session.is_some() && p.is_active()).then_some(p)
    }

    /// The motion blur this frame is drawn with, if any.
    fn motion_blur(&self) -> Option<mc_client::cb::motion_blur::MotionBlur> {
        let top = self.screens.last();
        mc_client::cb::motion_blur::active(
            self.cb.motion_blur(),
            self.session.is_some(),
            top.is_some(),
            top.is_some_and(|s| s.is_hud_editor()),
            self.cb.global.bool(mc_client::cb::global::GUI_BLUR),
        )
    }

    /// What the debug screen shows this frame.
    fn debug_info(&self) -> Option<mc_client::gui::debug_overlay::DebugInfo> {
        use mc_client::gui::debug_overlay::{Column, DebugInfo};
        let s = self.session.as_ref()?;
        let g = &s.game;
        let e = &g.entity.e;
        let world = &g.world;
        let (x, y, z) = (
            e.pos_x.floor() as i32,
            e.pos_y.floor() as i32,
            e.pos_z.floor() as i32,
        );
        // blockExists: a loaded column, within the height.
        let column = (0..256)
            .contains(&y)
            .then(|| world.chunk(x >> 4, z >> 4))
            .flatten()
            .map(|c| Column {
                top: c.top_filled_segment() + 15,
                biome: mc_world::biome::biome_or_default(
                    c.biome((x & 15) as usize, (z & 15) as usize),
                )
                .name,
                block_light: world.saved_light_value(mc_world::LightType::Block, x, y, z),
                sky_light: world.saved_light_value(mc_world::LightType::Sky, x, y, z),
                raw_light: world.block_light_value(x, y, z, 0),
            });
        let (memory_used, memory_allocated, memory_max) =
            mc_client::cb::mods::memory_usage::debug_memory();
        let fx = &g.effects;
        Some(DebugInfo {
            fps: self.fps,
            chunk_updates: self.last_chunk_updates,
            renders: self.debug_renders,
            entities: self.debug_entities,
            particles: fx.misc.len() + fx.digging.len() + fx.items.len(),
            loaded_entities: self.debug_entities.total,
            chunks: world.len(),
            memory_used,
            memory_allocated,
            memory_max,
            pos: [e.pos_x, e.bounding_box.min_y, e.pos_z],
            // posY: the client player's is its eyes' (yOffset 1.62).
            eyes_y: e.pos_y,
            yaw: e.rotation_yaw,
            column,
            walk_speed: g.player.abilities.walk_speed,
            fly_speed: g.player.abilities.fly_speed,
            on_ground: e.on_ground,
            height: world.height_value(x, z),
            shader: self.motion_blur().map(|b| b.name()),
            cpu: Self::cpu_line().to_string(),
            display: self.renderer.as_ref().map_or((0, 0), |r| r.size()),
            gpu_vendor: self.renderer.as_ref().map_or(String::new(), |r| {
                gpu_vendor(r.adapter_info.vendor, &r.adapter_info.driver)
            }),
            gpu: self
                .renderer
                .as_ref()
                .map_or(String::new(), |r| r.adapter_info.name.clone()),
            gpu_api: self.renderer.as_ref().map_or(String::new(), |r| {
                let a = &r.adapter_info;
                format!("{:?} {} {}", a.backend, a.driver, a.driver_info)
                    .trim()
                    .to_string()
            }),
        })
    }

    /// `OpenGlHelper.getCpu`: the logical processors and the CPU's name,
    /// read once.
    fn cpu_line() -> &'static str {
        static CPU: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        CPU.get_or_init(|| {
            let t = mc_client::cpu_profile::detect();
            let n = std::thread::available_parallelism().map_or(t.cpus.len(), |n| n.get());
            format!("{n}x {}", t.brand.trim())
        })
    }

    /// `KeyBinding.setKeyBindState` and `onTick` for a key or button.
    fn binding_event(&mut self, code: i32, pressed: bool) {
        if pressed {
            if self.keys_down.insert(code) {
                *self.presses.entry(code).or_default() += 1;
            }
        } else {
            self.keys_down.remove(&code);
        }
    }

    /// `Minecraft.func_152348_aa`: on a key's first press, whatever the
    /// screen, the fullscreen key (F11) toggles the display and the
    /// screenshot key (F2) saves the next frame; the press `GuiControls`
    /// has just bound to a key binding is left alone.
    fn display_keys(&mut self, code: i32, repeat: bool) {
        if code == 0 || repeat {
            return;
        }
        let just_bound = self
            .screens
            .last()
            .and_then(|s| s.key_bound_at())
            .is_some_and(|t| t > self.clock_ms - 20);
        if just_bound {
            return;
        }
        if code == self.binding("key.fullscreen") {
            self.toggle_fullscreen();
        } else if code == self.binding("key.screenshot") {
            self.screenshot_due = true;
            // CheatBreaker: "Make Shutter Sound".
            if self.cb.global.bool("Make Shutter Sound") {
                self.audio.play_client("shutter", 1.0);
            }
        }
    }

    /// The screenshot frame: drawn offscreen (the screen keeps the last
    /// frame a moment longer) and written off the game thread.
    fn take_screenshot(&mut self) {
        let size = self.renderer.as_ref().map(|r| r.size());
        match (self.render_frame(true), size) {
            (Ok(Some(pixels)), Some(size)) => mc_client::screenshot::save(
                pixels,
                size,
                &self.opts.game_dir,
                self.screenshots_saved.0.clone(),
            ),
            (Err(e), _) => eprintln!("Couldn't save screenshot: {e}"),
            _ => {}
        }
    }

    /// A screenshot written: CheatBreaker's chat message, and the copy
    /// "Copy Screenshot Automatically" asks for.
    fn screenshots_written(&mut self) {
        while let Ok(result) = self.screenshots_saved.1.try_recv() {
            let file = match result {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("Couldn't save screenshot: {e}");
                    continue;
                }
            };
            let g = &self.cb.global;
            let o = mc_client::screenshot::Options {
                send_message: g.bool("Send Message"),
                compact: g.bool("Compact Options"),
                open: g.bool("Show Open Option"),
                copy: g.bool("Show Copy Option"),
                copy_automatically: g.bool("Copy Screenshot Automatically"),
            };
            if o.copy_automatically
                && let Some(name) = file.file_name()
            {
                mc_client::screenshot::copy(&self.opts.game_dir, &name.to_string_lossy());
            }
            if o.send_message {
                let m = mc_client::screenshot::message(&file, &o);
                self.print_chat(&m);
            }
        }
    }

    /// A fullscreen display still unfocused [`UNFOCUS_GRACE`] after it
    /// lost the focus (and not just after it went fullscreen): CheatBreaker's
    /// "Unfullscreen when Unfocused" leaves fullscreen, otherwise LWJGL
    /// minimises it and gives the desktop its own mode back
    /// (`WindowsDisplay.appActivate`); the borderless window is not a
    /// fullscreen one to LWJGL unless an `ofFullscreenMode` was switched to.
    fn leave_unfocused_fullscreen(&mut self) {
        let Some(since) = self.unfocused_since else {
            return;
        };
        if self.focused || !self.fullscreen {
            self.unfocused_since = None;
            return;
        }
        let settling = self
            .fullscreen_toggled
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));
        if since.elapsed() < UNFOCUS_GRACE || settling {
            return;
        }
        self.unfocused_since = None;
        use mc_client::cb::global::UNFULLSCREEN_WHEN_UNFOCUSED;
        if self.cb.global.bool(UNFULLSCREEN_WHEN_UNFOCUSED) {
            self.toggle_fullscreen();
        } else if self.display.is_fullscreen() {
            // Only a display switched to another mode (an OptiFine
            // "Fullscreen Mode") is minimised, for the desktop to get its
            // own mode back; at the desktop's size the window stays.
            if let Some(w) = &self.window {
                w.set_minimized(true);
            }
            self.display.deactivate();
        }
    }

    /// `Minecraft.toggleFullscreen`. Fullscreen is the primary display in
    /// its desktop mode, or in the `ofFullscreenMode` one OptiFine's
    /// `Config.checkDisplayMode` switches to; with CheatBreaker's
    /// "Borderless Fullscreen" it is a borderless window the size of the
    /// screen instead. On Windows the mode is switched as LWJGL switches it
    /// (`enter_display_mode`) and the window covers the screen in it.
    /// Leaving it gives the window its launch size back
    /// (`tempDisplayWidth`, `tempDisplayHeight`).
    fn toggle_fullscreen(&mut self) {
        self.fullscreen_toggled = Some(Instant::now());
        self.unfocused_since = None;
        use winit::dpi::{PhysicalPosition, PhysicalSize};
        use winit::window::Fullscreen;
        let Some(window) = self.window.clone() else {
            return;
        };
        self.fullscreen = !self.fullscreen;
        // LWJGL's display, and GraphicsEnvironment.getDefaultScreenDevice.
        let monitor = window
            .primary_monitor()
            .or_else(|| window.current_monitor());
        if self.fullscreen {
            self.currently_borderless = self
                .cb
                .global
                .bool(mc_client::cb::global::BORDERLESS_FULLSCREEN);
            let exclusive = match (self.display.desktop, &monitor) {
                (Some(desktop), _) => {
                    self.enter_display_mode(desktop);
                    None
                }
                (None, Some(m)) if !self.currently_borderless => {
                    exclusive_mode(m, &self.settings.of_fullscreen_mode)
                }
                _ => None,
            };
            // Asked again after a switch: the monitor's bounds (and maybe
            // its handle) change with its mode.
            let monitor = if self.display.is_fullscreen() {
                window.primary_monitor().or(monitor)
            } else {
                monitor
            };
            window.set_fullscreen(Some(match exclusive {
                Some(mode) => Fullscreen::Exclusive(mode),
                None => Fullscreen::Borderless(monitor.clone()),
            }));
        } else {
            // Display.getWidth and getHeight, still the screen's.
            let screen = window.inner_size();
            // Display.setDisplayMode(new DisplayMode(tempDisplayWidth,
            // tempDisplayHeight)): the desktop's own mode back
            // (resetDisplayMode), and a new window of the launch size.
            let switched = self.display.is_fullscreen();
            self.display.leave();
            let monitor = if switched {
                window.primary_monitor().or(monitor)
            } else {
                monitor
            };
            window.set_fullscreen(None);
            window.set_maximized(false);
            let (w, h) = self.opts.size;
            let _ = window.request_inner_size(PhysicalSize::new(w.max(1), h.max(1)));
            if self.currently_borderless {
                // Display.setLocation(Display.getWidth() / 4,
                // Display.getHeight() / 4).
                let origin = monitor
                    .as_ref()
                    .map_or(PhysicalPosition::new(0, 0), |m| m.position());
                window.set_outer_position(PhysicalPosition::new(
                    origin.x + screen.width as i32 / 4,
                    origin.y + screen.height as i32 / 4,
                ));
            }
            self.currently_borderless = false;
        }
        // resize(displayWidth, displayHeight), or updateFramebufferSize
        // without a screen.
        let size = window.inner_size();
        self.resized(size.width, size.height);
        // Display.setVSyncEnabled(gameSettings.enableVsync).
        let vsync = self.settings.vsync;
        let whole_frames = self.cb.global.bool(mc_client::cb::global::WHOLE_FRAMES);
        if let Some(r) = self.renderer.as_mut() {
            r.set_vsync(vsync, whole_frames);
        }
        println!(
            "display: {} {}x{}",
            match (self.fullscreen, self.currently_borderless) {
                (false, _) => "windowed",
                (true, false) => "fullscreen",
                (true, true) => "borderless fullscreen",
            },
            size.width,
            size.height
        );
    }

    /// The display's mode as fullscreen begins, switched as LWJGL switches
    /// it on Windows: `Minecraft.updateDisplayMode`'s desktop mode, which
    /// `Display.setFullscreen(true)` switches to (not for CheatBreaker's
    /// borderless window, a windowed one to LWJGL), then the
    /// `ofFullscreenMode` one OptiFine's `Config.checkDisplayMode`
    /// switches to when its size differs. That one failing sets the option
    /// back to "Default" and saves it, as `checkDisplayMode` does.
    fn enter_display_mode(&mut self, desktop: mc_client::of_options::DisplayMode) {
        // The desktop's own mode needs no switch: the window just covers
        // the screen, and a lost focus leaves it where it is.
        let want = mc_client::of_options::fullscreen_mode(
            &self.display.available,
            desktop,
            &self.settings.of_fullscreen_mode,
        );
        if want != desktop
            && let Err(code) = self.display.switch(want)
        {
            eprintln!(
                "failed to set display mode {}x{} ({code})",
                want.width, want.height
            );
            self.settings.of_fullscreen_mode = "Default".into();
            if let Err(e) = self.settings.save_of(&self.opts.game_dir) {
                eprintln!("could not save options: {e}");
            }
        }
    }

    /// `Minecraft.resize`: a new display size reaches the renderer and the
    /// current screen (`setWorldAndResolution` → `initGui`).
    fn resized(&mut self, width: u32, height: u32) {
        if let Some(r) = self.renderer.as_mut() {
            r.resize(width, height);
        }
        if let Some((mut ctx, screens)) = ctx!(self)
            && let Some(top) = screens.last_mut()
        {
            top.init(&mut ctx);
        }
    }

    /// `GameSettings.setOptionValue(USE_FULLSCREEN)`: the video option
    /// toggles the display when it no longer matches it. CheatBreaker's
    /// "Borderless Fullscreen" `onChange`: changed in the HUD editor while
    /// fullscreen, the display is left and entered again in the new kind.
    fn sync_fullscreen_options(&mut self) {
        let now = (
            self.settings.fullscreen,
            self.cb
                .global
                .bool(mc_client::cb::global::BORDERLESS_FULLSCREEN),
        );
        let seen = std::mem::replace(&mut self.seen_fullscreen_options, now);
        if now.0 != seen.0 && self.fullscreen != now.0 {
            self.toggle_fullscreen();
        }
        let in_editor = self.screens.last().is_some_and(|s| s.is_layout_editor());
        if now.1 != seen.1 && self.fullscreen && in_editor {
            self.toggle_fullscreen();
            self.toggle_fullscreen();
        }
    }

    /// `Minecraft.displayInGameMenu`: only with a world and no screen. A
    /// single-player game (never opened to LAN here) also holds every sound
    /// that plays (`SoundHandler.pauseSounds`).
    fn display_ingame_menu(&mut self) {
        if self.session.is_some() && self.screens.is_empty() {
            let singleplayer = !self.is_remote();
            self.push_screen(Box::new(IngameMenu::new(singleplayer)));
            if singleplayer {
                self.audio.pause_all();
            }
            self.after_screen_change();
        }
    }

    /// `displayGuiScreen`'s focus handling: a screen over a world releases
    /// the mouse and the keys (`setIngameNotInFocus`,
    /// `KeyBinding.unPressAllKeys`); closing the last one lets the sounds
    /// the pause menu held go on (`SoundHandler.resumeSounds`) and grabs
    /// the mouse again (`setIngameFocus`).
    fn after_screen_change(&mut self) {
        // Without a world (a lost connection, say) the mouse is free.
        let focus = self.session.is_some() && self.screens.is_empty();
        if focus == self.cursor_locked {
            return;
        }
        if focus {
            self.audio.resume_all();
        }
        self.keys_down.clear();
        self.presses.clear();
        if focus {
            self.grab_mouse();
        } else {
            self.ungrab_mouse();
        }
    }

    /// `MouseHelper.grabMouseCursor` (`Mouse.setGrabbed(true)`). On Windows,
    /// as LWJGL does there, the cursor is clipped to the window, given a
    /// blank image and put in the middle; the look then follows its moves
    /// (`mouse.rs`). winit's own hiding would pin it to the middle pixel
    /// and leave no moves to follow. Elsewhere the cursor is locked and the
    /// look takes the device's motion.
    fn grab_mouse(&mut self) {
        self.cursor_locked = true;
        self.look_motion = (0.0, 0.0);
        self.cursor_motion.forget();
        let Some(w) = &self.window else { return };
        // Raw Mouse Input: the device's own motion (Windows' raw input)
        // rather than the cursor's, as on the other systems.
        let raw = self.cb.global.bool(mc_client::cb::global::RAW_MOUSE_INPUT);
        self.look_from_cursor = cfg!(windows)
            && !raw
            && self.blank_cursor.is_some()
            && w.set_cursor_grab(CursorGrabMode::Confined).is_ok();
        if self.look_from_cursor {
            self.show_grabbed_cursor();
            // grab(true) centres the cursor straight away.
            self.read_cursor_motion();
        } else {
            let _ = w
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined));
            w.set_cursor_visible(false);
        }
        mc_client::win_input::set_mouse_mode(true, !self.look_from_cursor);
        if self.look_logged != Some(self.look_from_cursor) {
            self.look_logged = Some(self.look_from_cursor);
            println!(
                "mouse: the look follows {}",
                if self.look_from_cursor {
                    "the cursor"
                } else {
                    "the device (raw input)"
                }
            );
        }
    }

    /// `MouseHelper.ungrabMouseCursor`: the cursor goes to the middle of the
    /// window (`mouse::release_point`) and is let go. Only while the window
    /// is in the foreground: LWJGL also moves it when the pause menu opens
    /// for a window that has lost the focus, onto whatever the player went
    /// to.
    fn ungrab_mouse(&mut self) {
        self.cursor_locked = false;
        self.look_motion = (0.0, 0.0);
        self.cursor_motion.forget();
        mc_client::win_input::set_mouse_mode(false, false);
        let Some(w) = &self.window else { return };
        let foreground = if cfg!(windows) {
            mc_client::mouse::cursor_in_foreground(w).is_some()
        } else {
            self.focused
        };
        if foreground {
            let size = w.inner_size();
            let (x, y) = mc_client::mouse::release_point(size.width, size.height);
            if w.set_cursor_position(winit::dpi::PhysicalPosition::new(x, y))
                .is_ok()
            {
                self.mouse = (x as f32, y as f32);
            }
        }
        let _ = w.set_cursor_grab(CursorGrabMode::None);
        w.set_cursor_visible(true);
        if self.look_from_cursor {
            w.set_cursor(winit::window::CursorIcon::Default);
        }
    }

    /// `WindowsDisplay.updateCursor`: a grabbed cursor is blank while the
    /// window has the focus, and the usual arrow while it has not.
    fn show_grabbed_cursor(&self) {
        if !(self.cursor_locked && self.look_from_cursor) {
            return;
        }
        if let (Some(w), Some(blank)) = (&self.window, &self.blank_cursor) {
            if self.focused {
                w.set_cursor(blank.clone());
            } else {
                w.set_cursor(winit::window::CursorIcon::Default);
            }
        }
    }

    /// `WindowsMouse.handleMouseMoved` for the grabbed cursor, then
    /// `centerCursor`. In the background the cursor is not the game's, and
    /// the next sight of it in the foreground only centres it.
    fn read_cursor_motion(&mut self) {
        let Some(w) = &self.window else { return };
        let Some(pos) = mc_client::mouse::cursor_in_foreground(w) else {
            self.cursor_motion.forget();
            return;
        };
        if let Some((dx, dy)) = self.cursor_motion.moved(pos) {
            self.look_motion.0 += f64::from(dx);
            self.look_motion.1 += f64::from(dy);
        }
        let size = w.inner_size();
        let centre = mc_client::mouse::centre(size.width, size.height);
        if self.cursor_motion.needs_centring(centre) {
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Recentre);
            if w.set_cursor_position(winit::dpi::PhysicalPosition::new(centre.0, centre.1))
                .is_ok()
            {
                self.cursor_motion.put(centre);
            }
        }
    }

    /// `EntityRenderer.updateCameraAndRender`'s `MouseHelper.mouseXYChange`:
    /// once a frame, the grabbed mouse's motion since the last frame turns
    /// the player, with the game focused and the window active.
    fn apply_mouse_look(&mut self) {
        if self.cursor_locked && self.look_from_cursor {
            self.read_cursor_motion();
        }
        // Raw Mouse Input on Windows: the reports read off the queue
        // (`win_input.rs`).
        let (rx, ry) = mc_client::win_input::take_raw_motion();
        if self.cursor_locked && !self.look_from_cursor && self.focused {
            self.look_motion.0 += rx;
            self.look_motion.1 += ry;
        }
        let (dx, dy) = std::mem::take(&mut self.look_motion);
        self.frame_mouse = if self.focused && self.in_game_focus() {
            (dx, dy)
        } else {
            (0.0, 0.0)
        };
        self.update_zoom();
        // updateCameraAndRender turns the look every frame the game has
        // the focus, still mouse or not (the smooth camera keeps easing).
        if self.focused {
            self.mouse_look(dx, dy);
        }
    }

    /// OptiFine's getFOVModifier, once a frame: the zoom key held with no
    /// screen open zooms and turns the smooth camera on; let go, the smooth
    /// camera is as it was and its filters start over.
    fn update_zoom(&mut self) {
        let held = self.screens.is_empty() && self.is_down("of.key.zoom");
        if held == self.zoom {
            return;
        }
        self.zoom = held;
        let on = if held {
            self.zoom_saved_smooth = self.smooth_camera.on;
            true
        } else {
            self.zoom_saved_smooth
        };
        let mut fresh = mc_client::mouse::SmoothCamera::default();
        fresh.on = on;
        self.smooth_camera = fresh;
    }

    fn click(&mut self, button: u32) {
        let mouse = self.mouse;
        let action = ctx!(self).and_then(|(mut ctx, screens)| {
            screens
                .last_mut()
                .map(|top| top.mouse_clicked(&mut ctx, mouse, button))
        });
        if let Some(a) = action {
            self.apply(a);
        }
        self.after_screen_change();
        self.play_sounds();
    }

    fn release(&mut self, button: u32) {
        let mouse = self.mouse;
        let action = ctx!(self).and_then(|(mut ctx, screens)| {
            screens
                .last_mut()
                .map(|top| top.mouse_released(&mut ctx, mouse, button))
        });
        if let Some(a) = action {
            self.apply(a);
        }
    }

    /// A mouse button: to the open screen, else to the key bindings (the
    /// first click into the window only grabs the mouse, as
    /// `setIngameFocus` does).
    fn mouse_button(&mut self, b: u32, pressed: bool) {
        if b < 3 {
            self.mouse_down[b as usize] = pressed;
        }
        if !self.screens.is_empty() {
            if pressed {
                self.click(b);
            } else {
                self.release(b);
                self.keys_down.remove(&(b as i32 - 100));
            }
            return;
        }
        if pressed && !self.in_game_focus() {
            self.grab_mouse();
            return;
        }
        // CheatBreaker's ClickEvent: the mods' mouse key bindings and the
        // click counters.
        if pressed && self.session.is_some() {
            self.cb.mouse_pressed(b as i32, self.clock_ms);
            // A left click stops the emote playing.
            if b == 0
                && let Some(view) = self.cb.cosmetics.stop()
            {
                self.third_person = view;
            }
        }
        self.binding_event(b as i32 - 100, pressed);
    }

    /// `EntityRenderer.updateCameraAndRender`'s mouse look:
    /// `setAngles(dx·f, dy·f·invert)` with f = (sensitivity·0.6 + 0.2)³·8.
    fn mouse_look(&mut self, dx: f64, dy: f64) {
        if !self.in_game_focus() {
            return;
        }
        let f = self.settings.mouse_sensitivity * 0.6 + 0.2;
        let k = f * f * f * 8.0;
        let invert = if self.settings.invert_mouse {
            -1.0
        } else {
            1.0
        };
        // LWJGL's deltaY grows upwards; winit's downwards.
        let (mut x, mut y) = (dx as f32 * k, -dy as f32 * k);
        if self.smooth_camera.on {
            (x, y) = self.smooth_camera.frame(x, y, self.tick_accumulator / 50.0);
        }
        // Drag to Look takes the mouse from the player while it is on.
        if self.drag_to_look.enabled {
            let p = self.cb.perspective();
            self.drag_to_look.set_angles(x, y * invert, &p);
        } else if let Some(s) = self.session.as_mut() {
            s.game.entity.e.set_angles(x, y * invert);
        }
    }

    /// CheatBreaker's `Minecraft.getLimitFramerate`: "Main Menu FPS" on
    /// the title screens; in game "Unfocused FPS" while the window is in
    /// the background with "Limit When Game is Unfocused", else "Maximum
    /// FPS" with "Use Custom FPS Limiter", else the options' limit.
    fn limit_framerate(&self) -> u32 {
        use mc_client::cb::global::*;
        let g = &self.cb.global;
        let limit = if self.session.is_none() && !self.screens.is_empty() {
            g.int(MAIN_MENU_FPS)
        } else if self.focused || !g.bool(LIMIT_WHEN_UNFOCUSED) {
            if g.bool(USE_CUSTOM_FPS_LIMITER) {
                g.int(MAXIMUM_FPS)
            } else {
                self.settings.max_fps as i32
            }
        } else {
            g.int(UNFOCUSED_FPS)
        };
        limit.max(1) as u32
    }

    /// The frame rate `runGameLoop` ends with `Display.sync` at, if any:
    /// a limit below the maximum (`isFramerateLimitBelowMax`), the custom
    /// limiter, the unfocused limit or a title screen.
    fn frame_limit(&self) -> Option<u32> {
        use mc_client::cb::global::*;
        let g = &self.cb.global;
        let limit = self.limit_framerate();
        let sync = limit < FRAMERATE_MAX
            || g.bool(USE_CUSTOM_FPS_LIMITER)
            || (!self.focused && g.bool(LIMIT_WHEN_UNFOCUSED))
            || (self.session.is_none() && !self.screens.is_empty());
        sync.then_some(limit)
    }

    /// The world: terrain, entities, the translucent pass and the hand, in
    /// `EntityRenderer.renderWorld`'s order.
    /// The world's part of a frame, up to recording it: the scene built,
    /// its vertices and the frame's uniforms written. Recorded by
    /// [`record_world`] into the pass the HUD shares.
    fn prepare_world_frame(
        &mut self,
        size: (u32, u32),
        list: &[DrawChunk<'static>],
        partial: f32,
    ) -> Option<WorldFrame> {
        let opts = self.renderer.as_ref().map(|r| {
            let w = &r.world;
            let fog = w.fog.map(|mode| Fog {
                color: w.fog_color,
                mode,
                radial: w.fog_radial,
            });
            self.scene_opts(partial, size, fog)
        });
        let (
            Some(opts),
            Some(s),
            Some(r),
            Some(gui),
            Some(assets),
            Some(atlas),
            Some((atlas_texture, grass, foliage)),
            Some(tess),
        ) = (
            opts,
            self.session.as_mut(),
            self.renderer.as_mut(),
            self.gui.as_mut(),
            self.assets.as_ref(),
            self.atlas.as_ref(),
            self.item_atlas,
            self.tess.as_mut(),
        )
        else {
            return None;
        };
        // getMouseOver(partial) each frame.
        s.game.update_mouse_over(partial);
        // The listener follows the player's eyes.
        let e = &s.game.entity.e;
        let pd = partial as f64;
        let eye = [
            (e.prev_pos_x + (e.pos_x - e.prev_pos_x) * pd) as f32,
            (e.prev_pos_y + (e.pos_y - e.prev_pos_y) * pd) as f32 + EYE_HEIGHT,
            (e.prev_pos_z + (e.pos_z - e.prev_pos_z) * pd) as f32,
        ];
        let yaw = e.prev_rotation_yaw + (e.rotation_yaw - e.prev_rotation_yaw) * partial;
        let pitch = e.prev_rotation_pitch + (e.rotation_pitch - e.prev_rotation_pitch) * partial;
        self.audio.set_listener(eye, yaw, pitch);

        let scene = {
            let mut rc = RenderCtx {
                gpu: Gpu {
                    device: &r.device,
                    queue: &r.queue,
                    gui,
                },
                assets,
                textures: &mut self.textures,
                atlas,
                atlas_texture,
                grass,
                foliage,
                sun_brightness: r.world.sun_brightness,
                gamma: r.world.gamma,
                sky_flash: r.world.lightning_flash,
                night_vision: r.world.night_vision,
                now_ms: self.clock_ms,
                font: self.fonts.as_ref().map(|f| &f.vanilla),
                show_capes: self.settings.of_bool("ofShowCapes"),
                glint: self.cb.glint(),
                hit_color: self.cb.hit_color(),
                cosmetics: self.cb.cosmetics.worn.clone(),
                others: self.cb.cosmetics_sync.others(self.clock_ms),
            };
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Scene);
            let tile_entities: Vec<(i32, i32, i32)> = s
                .chunks
                .values()
                .flat_map(|c| c.special.iter().copied())
                .collect();
            render::build_scene(
                &s.game,
                &mut rc,
                &opts,
                &tile_entities,
                &mut self.custom_sky,
            )
        };
        r.world.above_horizon = scene.above_horizon;
        // RenderGlobal.clipRenderersByFrustum: columns out of view aren't
        // drawn.
        let frustum = mc_render::Frustum::new(&scene.view);
        let visible: Vec<DrawChunk> = list
            .iter()
            .filter(|c| frustum.sees_column(c.pos.0, c.pos.1))
            .copied()
            .collect();
        if self.show_debug {
            let drawn = visible
                .iter()
                .filter(|c| c.solid.is_some() || c.translucent.is_some())
                .count();
            self.debug_renders = mc_client::gui::debug_overlay::Renders {
                rendered: drawn,
                loaded: list.len(),
                clipped: list.len() - visible.len(),
                skipping: visible.len() - drawn,
            };
            let (rendered, total) =
                render::entity_counts(&s.game, &frustum, scene.view.origin, opts.third_person != 0);
            self.debug_entities = mc_client::gui::debug_overlay::Entities { rendered, total };
        }
        // Every vertex is written now; the draws are recorded in one render
        // pass with the HUD's (see `record_world`).
        let prep = r.prepare_world(&scene.view, atlas, &visible);
        let sky = tess.prepare(&r.device, &scene.sky);
        let clouds_below = tess.prepare(&r.device, &scene.clouds_below);
        let world = tess.prepare(&r.device, &scene.world);
        let clouds_above = tess.prepare(&r.device, &scene.clouds_above);
        let hand = tess
            .prepare(&r.device, &scene.hand)
            .map(|d| (tess.prepare_depth_clear(), d));
        tess.upload(&r.device, &r.queue);
        Some(WorldFrame {
            scene,
            visible,
            prep,
            sky,
            clouds_below,
            world,
            clouds_above,
            hand,
        })
    }

    /// One pass of Minecraft.runGameLoop: the ticks due, then the frame
    /// (unless `draw` is false: a minimised window).
    fn run_frame(&mut self, event_loop: &ActiveEventLoop, draw: bool) {
        let started = Instant::now();
        if let Some(end) = self.frame_end {
            mc_client::frame_profile::record(
                mc_client::frame_profile::Span::Pump,
                started.duration_since(end),
            );
        }
        let dt = started.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = started;
        self.advance(dt * 1000.0);
        self.apply_mouse_look();
        self.update_world_params(self.tick_accumulator / 50.0);
        if draw && std::mem::take(&mut self.screenshot_due) {
            self.take_screenshot();
        } else if draw && let Err(e) = self.render_frame(false) {
            eprintln!("render error: {e}");
        }
        self.screenshots_written();
        if self.quit {
            event_loop.exit();
            return;
        }
        // Display.sync(limitFramerate) below the maximum.
        if let Some(limit) = self.frame_limit() {
            let target = started + Duration::from_secs_f64(1.0 / limit as f64);
            loop {
                let now = Instant::now();
                if now >= target {
                    break;
                }
                if target - now > Duration::from_millis(2) {
                    std::thread::sleep(Duration::from_millis(1));
                } else {
                    std::thread::yield_now();
                }
            }
        }
        mc_client::frame_profile::record(mc_client::frame_profile::Span::Frame, started.elapsed());
        if mc_client::frame_profile::enabled() {
            let chunks = self.session.as_ref().map_or(0, |s| s.chunks.len());
            mc_client::frame_profile::report(
                &mut self.profile_report,
                &format!("{chunks} chunk meshes"),
            );
        }
        // Minecraft.debugFPS: the frames of each whole second.
        self.frames += 1;
        let elapsed = self.fps_timer.elapsed().as_secs_f32();
        if elapsed >= 1.0 {
            self.fps = (self.frames as f32 / elapsed).round() as u32;
            self.frames = 0;
            self.last_chunk_updates = std::mem::take(&mut self.chunk_updates);
            self.fps_timer = Instant::now();
        }
        if mc_client::frame_profile::enabled() {
            self.frame_end = Some(Instant::now());
        }
    }

    /// Render one frame (world, then the HUD and the current screen).
    /// Captures return the pixels.
    fn render_frame(&mut self, capture: bool) -> Result<Option<Vec<u8>>, String> {
        self.update_minimap();
        // The Nick Hider: the font draws the account's name as the nick.
        mc_render::font::set_name_filter(mc_client::cb::mods::nick_hider::replacement(
            self.cb.module(mc_client::cb::mods::NICK_HIDER),
            &self.user.username,
        ));
        let list = self.draw_list();
        // The chunk list borrows `self.session`'s chunk buffers, which
        // nothing below replaces.
        let list: Vec<DrawChunk<'static>> = unsafe { std::mem::transmute(list) };
        let vsync = self.settings.vsync;
        let blur = self.post_params(self.renderer.as_ref().map_or(480, |r| r.size().1));
        // A display mode switch (fullscreen at another resolution) resizes
        // the window before its Resized event arrives: the surface follows
        // the window now, as a surface of the old size is refused.
        let window_size = self
            .window
            .as_ref()
            .map(|w| w.inner_size())
            .filter(|s| s.width > 0 && s.height > 0);
        if let (false, Some(size), Some(r)) = (capture, window_size, self.renderer.as_ref())
            && r.size() != (size.width, size.height)
        {
            self.resized(size.width, size.height);
        }
        let whole_frames = self.cb.global.bool(mc_client::cb::global::WHOLE_FRAMES);
        let renderer = self.renderer.as_mut().ok_or("no renderer")?;
        // Display.setVSyncEnabled when the option changes.
        renderer.set_vsync(vsync, whole_frames);
        renderer.set_motion_blur(blur.is_some());
        let mut frame = if capture {
            renderer.begin_capture()
        } else {
            // The input this frame is drawn from is at most a frame older
            // than the one the GPU is on (none with VSync).
            {
                let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Gpu);
                renderer.wait_for_gpu(if vsync { 0 } else { 1 });
            }
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Acquire);
            renderer.begin_frame().map_err(|e| e.to_string())?
        };
        // The frame's vertex data starts over at the front of its buffers.
        if let Some(t) = self.tess.as_mut() {
            t.start_frame();
        }
        if let Some(g) = self.gui.as_ref() {
            g.start_frame();
        }
        let partial = self.tick_accumulator / 50.0;
        let world = if self.session.is_some() {
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::World);
            self.prepare_world_frame(frame.size(), &list, partial)
        } else {
            renderer.clear(&mut frame, [0.0, 0.0, 0.0]);
            None
        };
        let gui_timer = mc_client::frame_profile::start(mc_client::frame_profile::Span::Gui);
        let mouse = self.mouse;
        let (w, h) = frame.size();
        // GuiIngame.renderGameOverlay, under any open screen (hidden by F1
        // while no screen is open).
        let hud_world = self.hud_world();
        let mut cb_info = self.cb_hud_info();
        let debug = if self.show_debug {
            self.debug_info()
        } else {
            None
        };
        cb_info.show_debug = self.show_debug;
        let show_hud = !self.hide_gui || !self.screens.is_empty();
        self.refresh_chat();
        let mut hud = self
            .session
            .is_some()
            .then(|| std::mem::take(&mut self.hud));
        // theWorld.getScoreboard(), which the tab list adds scores to.
        let mut scoreboard = self.session.as_mut().map(|s| s.game.take_scoreboard());
        let mut hud_list = None;
        if let (Some(g), true, Some((mut ctx, screens))) = (hud.as_mut(), show_hud, ctx!(self))
            && let (Some(p), Some(board)) = (ctx.player.take(), scoreboard.as_mut())
        {
            let res = ctx.resolution();
            let mut l = DrawList::new(w, h, res.width_f as f32, res.height_f as f32);
            // GuiNewChat draws nothing while the HUD editor's "?"
            // button is under the mouse.
            let gui_mouse = res.mouse(w, h, mouse.0, mouse.1);
            cb_info.hides_chat = screens.last().is_some_and(|s| s.hides_chat(gui_mouse));
            g.draw(&mut l, &mut ctx, p, hud_world, partial);
            if let Some(d) = &debug {
                mc_client::gui::debug_overlay::draw(
                    &mut l,
                    &ctx.fonts.vanilla,
                    res.width as i32,
                    d,
                );
            }
            // CheatBreaker's PreviewDrawEvent / GuiDrawBypassDebugEvent
            // / GuiDrawEvent, under the chat (the Chat mod's on the
            // HUD among them).
            mc_client::cb::hud::draw(
                &mut l,
                &mut ctx,
                Some(&*p),
                &cb_info,
                board,
                Some(&mut g.chat),
                g.update_counter,
            );
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.set_blend(mc_render::Blend::Alpha);
            l.set_scissor(None);
            if !cb_info.hides_chat {
                g.draw_chat(&mut l, &mut ctx, hud_world);
            }
            g.draw_player_list(&mut l, &mut ctx, &cb_info, board);
            hud_list = Some(l);
        }
        if let Some(g) = hud {
            self.hud = g;
        }
        if let (Some(s), Some(board)) = (self.session.as_mut(), scoreboard) {
            s.game.put_scoreboard(board);
        }
        let mut recorded = None;
        if let Some((mut ctx, screens)) = ctx!(self)
            && let Some((top, below)) = screens.split_last_mut()
        {
            let mut ui = Ui {
                ctx: &mut ctx,
                list: DrawList::new(w, h, w as f32, h as f32),
                passes: Vec::new(),
                partial: 0.0,
            };
            // A dialog over the HUD editor draws the editor first
            // (`parent.drawScreen` in ProfileCreatorGui and
            // InputFieldElementPromptGui).
            if top.draws_parent()
                && let Some(parent) = below.last_mut()
            {
                parent.draw_under(&mut ui, mouse, &**top);
            }
            top.draw(&mut ui, mouse);
            recorded = Some((ui.passes, ui.list));
        }
        let renderer = self.renderer.as_mut().ok_or("no renderer")?;
        // The world, then the HUD over it, in one render pass; with the
        // motion blur, the world, the blur, then the HUD.
        if let (Some(w), Some(gui), Some(tess), Some(b)) =
            (&world, self.gui.as_ref(), self.tess.as_ref(), blur)
        {
            record_world(renderer, tess, gui, &mut frame, w, None);
            renderer.record_motion_blur(&mut frame, &b);
            if let Some(l) = &hud_list {
                gui.draw(
                    &renderer.device,
                    &renderer.queue,
                    &mut frame.encoder,
                    &frame.view,
                    l,
                    None,
                );
            }
        } else if let (Some(w), Some(gui), Some(tess)) =
            (&world, self.gui.as_mut(), self.tess.as_ref())
        {
            if let Some(l) = &hud_list {
                gui.prepare_in_pass(&renderer.device, &renderer.queue, l);
            }
            record_world(renderer, tess, gui, &mut frame, w, hud_list.as_ref());
        } else if let (Some(l), Some(gui)) = (&hud_list, self.gui.as_ref()) {
            gui.draw(
                &renderer.device,
                &renderer.queue,
                &mut frame.encoder,
                &frame.view,
                l,
                None,
            );
        }
        if let (Some((passes, list)), Some(gui)) = (recorded, self.gui.as_ref()) {
            for pass in &passes {
                match pass {
                    Pass::Draw {
                        target,
                        list,
                        clear,
                    } => {
                        if let Some(view) = gui.target_view(*target) {
                            gui.draw(
                                &renderer.device,
                                &renderer.queue,
                                &mut frame.encoder,
                                view,
                                list,
                                *clear,
                            );
                        }
                    }
                    Pass::Copy { src, dst } => gui.copy(&mut frame.encoder, *src, *dst),
                }
            }
            gui.draw(
                &renderer.device,
                &renderer.queue,
                &mut frame.encoder,
                &frame.view,
                &list,
                None,
            );
        }
        drop(gui_timer);
        let submitted = {
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Submit);
            renderer.submit(frame)
        };
        let out = {
            let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Present);
            submitted.present()
        };
        self.load_font_pages();
        let pending = self.screens.last_mut().map(|s| s.take_action());
        if let Some(a) = pending {
            self.apply(a);
        }
        Ok(out)
    }

    /// Upload the Unicode glyph pages the vanilla font asked for.
    fn load_font_pages(&mut self) {
        let Some(fonts) = self.fonts.as_ref() else {
            return;
        };
        let pages = fonts.vanilla.take_requested_pages();
        if pages.is_empty() {
            return;
        }
        if let Some((mut ctx, _)) = ctx!(self) {
            for p in pages {
                let tex = ctx.texture(&format!("minecraft/textures/font/unicode_page_{p:02x}.png"));
                ctx.fonts.vanilla.set_page(p, tex);
            }
        }
    }

    /// `MCRS_BENCH_MS` (a development aid, not part of the game): after a
    /// capture's inputs, frames as fast as they come on the real clock for
    /// `ms`, the player carried `speed` blocks a second along +x as if
    /// flying, for `MCRS_PROFILE` to time.
    fn bench(&mut self, ms: u64, speed: f64) {
        use mc_client::frame_profile::{Span, record, report};
        self.simulated_clock = false;
        if speed != 0.0
            && let Some(s) = self.session.as_mut()
        {
            s.game.player.abilities.flying = true;
        }
        let end = Instant::now() + Duration::from_millis(ms);
        let mut last = Instant::now();
        let mut frames = 0u64;
        while Instant::now() < end {
            let started = Instant::now();
            let dt = started.duration_since(last).as_secs_f32();
            last = started;
            if speed != 0.0
                && let Some(s) = self.session.as_mut()
            {
                let e = &mut s.game.entity.e;
                let (x, y, z) = (e.pos_x + speed * dt as f64, e.pos_y, e.pos_z);
                e.set_position(x, y, z);
            }
            self.advance(dt * 1000.0);
            self.update_world_params(self.tick_accumulator / 50.0);
            if let Err(e) = self.render_frame(false) {
                eprintln!("bench: {e}");
                break;
            }
            frames += 1;
            record(Span::Frame, started.elapsed());
            let (chunks, loaded) = self
                .session
                .as_ref()
                .map_or((0, 0), |s| (s.chunks.len(), s.game.world.len()));
            report(
                &mut self.profile_report,
                &format!("{chunks} meshes, {loaded} chunks loaded"),
            );
        }
        println!(
            "bench: {frames} frames in {ms} ms ({:.0} fps)",
            frames as f64 * 1000.0 / ms as f64
        );
        self.simulated_clock = true;
    }

    /// One simulated frame of `ms` milliseconds in capture mode.
    fn capture_step(&mut self, ms: f32) {
        self.advance(ms);
        self.update_zoom();
        let partial = self.tick_accumulator / 50.0;
        self.update_world_params(partial);
        if std::mem::take(&mut self.screenshot_due) {
            self.take_screenshot();
        } else if let Err(e) = self.render_frame(true) {
            eprintln!("frame: {e}");
        }
        self.screenshots_written();
    }

    /// A capture-mode key event; Shift and Control also change the
    /// modifier state, as `ModifiersChanged` does for real keys.
    fn capture_key_event(&mut self, k: KeyCode, down: bool) {
        let m = match k {
            KeyCode::ShiftLeft | KeyCode::ShiftRight => {
                Some(winit::keyboard::ModifiersState::SHIFT)
            }
            KeyCode::ControlLeft | KeyCode::ControlRight => {
                Some(winit::keyboard::ModifiersState::CONTROL)
            }
            _ => None,
        };
        if let Some(m) = m {
            self.modifiers.set(m, down);
        }
        self.key_event(Some(k), down, None, false);
    }

    fn capture_held(&mut self, held: Held, down: bool) {
        match held {
            Held::Key(k) => self.capture_key_event(k, down),
            Held::Mouse(b) => self.mouse_button(b, down),
        }
    }
    /// Capture mode: simulate `--delay`, the inputs, then save.
    fn capture(&mut self, path: &PathBuf) -> Result<(), String> {
        self.simulated_clock = true;
        if let Some(m) = self.opts.mouse {
            self.mouse = m;
        }
        let step = 50.0;
        // A server runs on its own clock: against one, simulated time
        // passes in real time.
        let realtime = self.opts.server.is_some();
        // Frames are rendered (and discarded) as time passes, because some
        // screens react to input while drawing, as GuiSlot does.
        let run = |app: &mut App, ms: i64| {
            let mut t = 0;
            while t < ms {
                let started = Instant::now();
                app.capture_step(step);
                t += step as i64;
                if realtime {
                    let spent = started.elapsed();
                    if let Some(rest) = Duration::from_millis(step as u64).checked_sub(spent) {
                        std::thread::sleep(rest);
                    }
                }
            }
        };
        run(self, self.opts.delay_ms);
        for input in self.opts.inputs.clone() {
            match input {
                CaptureInput::Click(x, y) => {
                    self.mouse = (x, y);
                    self.mouse_button(0, true);
                    self.mouse_button(0, false);
                    run(self, 500);
                }
                CaptureInput::Key(k) => {
                    self.capture_key_event(k, true);
                    self.capture_key_event(k, false);
                    run(self, 500);
                }
                CaptureInput::Hold(held, ms) => {
                    self.capture_held(held, true);
                    run(self, ms);
                    self.capture_held(held, false);
                }
                CaptureInput::Press(held) => self.capture_held(held, true),
                CaptureInput::Release(held) => {
                    self.capture_held(held, false);
                    run(self, 500);
                }
                CaptureInput::Move(x, y) => {
                    self.mouse = (x, y);
                    run(self, 200);
                }
                CaptureInput::Look(yaw, pitch) => {
                    if let Some(s) = self.session.as_mut() {
                        let e = &mut s.game.entity.e;
                        (e.rotation_yaw, e.prev_rotation_yaw) = (yaw, yaw);
                        (e.rotation_pitch, e.prev_rotation_pitch) = (pitch, pitch);
                    }
                    run(self, 200);
                }
                CaptureInput::Type(text) => {
                    for c in text.chars() {
                        self.key_event(None, true, Some(c), false);
                        self.key_event(None, false, None, false);
                    }
                    run(self, 500);
                }
            }
        }
        if let Some(m) = self.opts.mouse {
            self.mouse = m;
        }
        let env = |name: &str| std::env::var(name).ok();
        if let Some(ms) = env("MCRS_BENCH_MS").and_then(|v| v.parse::<u64>().ok()) {
            let speed = env("MCRS_BENCH_MOVE").and_then(|v| v.parse::<f64>().ok());
            self.bench(ms, speed.unwrap_or(0.0));
        }
        if realtime {
            run(self, self.opts.wait_ms as i64);
        } else {
            let until = Instant::now() + Duration::from_millis(self.opts.wait_ms);
            while Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
                run(self, 50);
            }
        }
        if let Some(m) = self.opts.mouse {
            self.mouse = m;
        }
        self.update_world_params(self.tick_accumulator / 50.0);
        let pixels = self
            .render_frame(true)?
            .ok_or("capture returned no pixels")?;
        let (w, h) = self.renderer.as_ref().ok_or("no renderer")?.size();
        image::save_buffer(path, &pixels, w, h, image::ExtendedColorType::Rgba8)
            .map_err(|e| e.to_string())?;
        match &self.session {
            Some(s) => {
                let e = &s.game.entity.e;
                println!(
                    "screenshot: {} ({w}x{h}), player at ({:.2}, {:.2}, {:.2}) yaw {:.0} pitch {:.0}, \
                     {} screen(s) open, {} item(s), {} other player(s), {} chunk(s), view {}, \
                     {} particle(s)",
                    path.display(),
                    e.pos_x,
                    e.pos_y,
                    e.pos_z,
                    e.rotation_yaw,
                    e.rotation_pitch,
                    self.screens.len(),
                    s.game.items.len(),
                    s.game.players.len(),
                    s.game.world.len(),
                    self.third_person,
                    s.game.effects.misc.len()
                        + s.game.effects.digging.len()
                        + s.game.effects.items.len()
                );
            }
            None => println!(
                "screenshot: {} ({w}x{h}), {} screen(s) open",
                path.display(),
                self.screens.len()
            ),
        }
        Ok(())
    }
}

/// A screenshot's file once written, or why it could not be.
type ScreenshotSaved = Result<PathBuf, String>;

/// A frame's world, built and uploaded, waiting to be recorded.
struct WorldFrame {
    scene: render::Scene,
    /// The chunk columns in the camera's view.
    visible: Vec<DrawChunk<'static>>,
    prep: mc_render::backend::WorldPrep,
    sky: Option<mc_render::TessDraw>,
    clouds_below: Option<mc_render::TessDraw>,
    world: Option<mc_render::TessDraw>,
    clouds_above: Option<mc_render::TessDraw>,
    /// The depth clear before the hand, and the hand.
    hand: Option<(mc_render::TessDraw, mc_render::TessDraw)>,
}

/// `EntityRenderer.renderWorld` and `GuiIngame.renderGameOverlay` in one
/// render pass: each pass costs wgpu two command buffers, their barriers
/// and a begin and end, and the sky, the clouds, the terrain, the entities,
/// the hand and the HUD each had theirs (about a seventh of a frame at
/// 2500 fps).
///
/// renderSky's upper plane, sun, moon and stars, then the void and the
/// plane at the horizon; the clouds below 128; the terrain and what stands
/// in it; the clouds above; glClear(GL_DEPTH_BUFFER_BIT) and the hand;
/// then the HUD.
fn record_world(
    r: &Renderer,
    tess: &TessRenderer,
    gui: &mc_render::GuiRenderer,
    frame: &mut mc_render::backend::Frame,
    w: &WorldFrame,
    hud: Option<&DrawList>,
) {
    let s = &w.scene;
    let mut pass = r.begin_world_pass(frame);
    r.record_sky_top(&mut pass);
    if let Some(d) = w.sky {
        tess.record(&mut pass, &s.sky, d, gui);
    }
    r.record_sky_bottom(&mut pass);
    if let Some(d) = w.clouds_below {
        tess.record(&mut pass, &s.clouds_below, d, gui);
    }
    r.record_solid(&mut pass, &w.prep, &w.visible);
    if let Some(d) = w.world {
        tess.record(&mut pass, &s.world, d, gui);
    }
    r.record_translucent(&mut pass, &w.prep, &w.visible);
    if let Some(d) = w.clouds_above {
        tess.record(&mut pass, &s.clouds_above, d, gui);
    }
    // Nothing after the hand reads the depth, so with no hand there is
    // nothing to clear.
    if let Some((clear, d)) = w.hand {
        tess.record_depth_clear(&mut pass, clear, gui);
        tess.record(&mut pass, &s.hand, d, gui);
    }
    if let Some(l) = hud {
        gui.record_in_pass(&mut pass, l);
    }
}

/// One of vanilla's window icons (`Minecraft.startGame`'s
/// `Display.setIcon`: `icons/icon_16x16.png` and `icons/icon_32x32.png` from
/// the default resources), or `None` when the assets lack it.
/// `GL_VENDOR` as the drivers name themselves, from the PCI vendor id.
fn gpu_vendor(vendor: u32, driver: &str) -> String {
    match vendor {
        0x10DE => "NVIDIA Corporation".into(),
        0x1002 | 0x1022 => "ATI Technologies Inc.".into(),
        0x8086 => "Intel".into(),
        _ if !driver.is_empty() => driver.into(),
        _ => "Unknown".into(),
    }
}

/// The window's icon: the launcher's (the face from its background),
/// carried in the executable.
fn akeno_icon() -> Option<winit::window::Icon> {
    const ICON: &[u8] = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory_with_format(ICON, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    winit::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn window_icon(assets: Option<&Assets>, resource: &str) -> Option<winit::window::Icon> {
    let bytes = assets?.read_default(resource).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let (w, h) = image.dimensions();
    winit::window::Icon::from_rgba(image.into_raw(), w, h).ok()
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (w, h) = self.opts.size;
        let assets = self.assets.as_ref();
        let attrs = Window::default_attributes()
            .with_title("Minecraft 1.7.10")
            .with_inner_size(winit::dpi::PhysicalSize::new(w, h))
            .with_visible(self.opts.screenshot.is_none())
            .with_window_icon(akeno_icon().or_else(|| window_icon(assets, "icons/icon_16x16.png")));
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs.with_taskbar_icon(
                akeno_icon().or_else(|| window_icon(assets, "icons/icon_32x32.png")),
            )
        };
        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("failed to create window"),
        );
        let size = window.inner_size();
        // SAFETY: the window is held in `self.window` (an `Arc`) for the whole
        // life of the renderer, and the renderer is dropped first (field
        // order in `exiting`).
        let window_ref: &'static Window = unsafe { &*(Arc::as_ptr(&window)) };
        let mut renderer = pollster::block_on(Renderer::new(
            window_ref,
            size.width.max(1),
            size.height.max(1),
            self.settings.vsync,
            self.cb.global.bool(mc_client::cb::global::WHOLE_FRAMES),
        ))
        .expect("failed to initialise the renderer");
        println!(
            "display: {:?} on {}, vsync {} ({:?}), frame limit {}",
            renderer.adapter_info.backend,
            renderer.adapter_info.name,
            if renderer.vsync() { "on" } else { "off" },
            renderer.present_mode(),
            match self.settings.max_fps {
                l if l >= FRAMERATE_MAX => "unlimited".to_string(),
                l => format!("{l} fps"),
            }
        );
        if let Some(a) = self.assets.as_mut() {
            a.set_packs(mc_client::resource_packs::sources(
                &self.opts.game_dir,
                &self.settings.resource_packs,
            ));
        }
        if let Some(a) = self.assets.as_ref() {
            self.textures.start_preload(a);
        }
        if self.opts.screenshot.is_none() {
            self.audio = Audio::new(self.assets.as_ref());
        }
        let mut atlas = self.build_atlas();
        renderer.set_atlas(&atlas, self.settings.mipmap_levels);
        self.applied_mipmaps = self.settings.mipmap_levels;
        self.atlas_animations = atlas.take_animations();
        {
            // GuiShaders' "OpenGL: version, vendor, renderer" line, for the
            // adapter this renderer actually uses.
            let i = &renderer.adapter_info;
            let driver = if i.driver_info.is_empty() {
                &i.driver
            } else {
                &i.driver_info
            };
            mc_client::shaders::set_gpu_info(format!(
                "{:?}: {}, {}, {}",
                i.backend,
                driver,
                mc_client::shaders::vendor_name(i.vendor),
                i.name
            ));
        }
        self.renderer = Some(renderer);
        self.atlas = Some(Arc::new(atlas));
        // WindowsMouse.createBlankCursor: transparent, at the system's
        // cursor size.
        self.blank_cursor =
            winit::window::CustomCursor::from_rgba(vec![0; 32 * 32 * 4], 32, 32, 0, 0)
                .ok()
                .map(|c| event_loop.create_custom_cursor(c));
        // Config.getDisplayModeNames: the sizes LWJGL lists, or the window
        // system's where it lists none.
        let sizes: Vec<(u32, u32)> = if self.display.desktop.is_some() {
            let modes = self.display.available.iter();
            modes.map(|m| (m.width, m.height)).collect()
        } else {
            window.current_monitor().map_or_else(Vec::new, |m| {
                let modes = m.video_modes();
                modes.map(|v| (v.size().width, v.size().height)).collect()
            })
        };
        mc_client::of_options::set_display_modes(sizes);
        self.window = Some(window);

        if let Err(e) = self.init_gui() {
            eprintln!("error: {e}");
            self.exit_code = 1;
            event_loop.exit();
            return;
        }
        self.upload_item_atlas();
        // The resources' first load (TextureUtils.resourcesReloaded).
        self.apply_custom_sky();
        self.load_texture_animations();

        match self.opts.world.clone() {
            Some(dir) => {
                // A save named on the command line is only read (chunks
                // generated for it stay in memory), unless --save asks for
                // it to be written back.
                if let Err(e) = self.open_world(dir, self.opts.save) {
                    eprintln!("error: {e}");
                    self.exit_code = 1;
                    event_loop.exit();
                    return;
                }
            }
            // Minecraft.startGame: the title screen, or GuiConnecting over
            // it for --server.
            None => {
                self.push_screen(Box::new(MainMenu::new()));
                if let Some(addr) = self.opts.server.clone() {
                    self.push_screen(Box::new(Connecting::new(ServerData::new("", addr))));
                }
            }
        }

        // Minecraft.startGame: fullscreen when the option says so (not
        // for a capture, which keeps its --size).
        self.seen_fullscreen_options = (
            self.settings.fullscreen,
            self.cb
                .global
                .bool(mc_client::cb::global::BORDERLESS_FULLSCREEN),
        );
        if self.settings.fullscreen && !self.fullscreen && self.opts.screenshot.is_none() {
            self.toggle_fullscreen();
        }

        if let Some(path) = self.opts.screenshot.clone() {
            if let Err(e) = self.capture(&path) {
                eprintln!("error: screenshot failed: {e}");
                self.exit_code = 1;
            }
            event_loop.exit();
            return;
        }
        // Minecraft.runGameLoop runs frame after frame, handling the
        // window's messages in Display.update (PeekMessage). A frame per
        // RedrawRequested would cost each one a RedrawWindow and a WM_PAINT
        // through DispatchMessage and DefWindowProc (BeginPaint/EndPaint):
        // about a tenth of a frame at 2500 fps. So the loop polls and each
        // frame runs once the messages are handled (`about_to_wait`).
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = &self.window else {
            return;
        };
        // A minimised window has nothing to show: the game goes on (ticks,
        // the connection) without drawing, a frame each few milliseconds.
        let minimized = window.is_minimized() == Some(true);
        self.leave_unfocused_fullscreen();
        // On Windows, the devices' raw input only while the look takes their
        // motion: a fast mouse's reports otherwise fill the time between
        // frames (`win_input.rs`). Elsewhere as winit has it (on X11 a
        // change would only be taken up at the next change of focus).
        let device_events = !cfg!(windows) || (self.cursor_locked && !self.look_from_cursor);
        if self.device_events != Some(device_events) {
            self.device_events = Some(device_events);
            event_loop.listen_device_events(if device_events {
                winit::event_loop::DeviceEvents::WhenFocused
            } else {
                winit::event_loop::DeviceEvents::Never
            });
        }
        self.run_frame(event_loop, !minimized);
        event_loop.set_control_flow(if minimized {
            winit::event_loop::ControlFlow::wait_duration(Duration::from_millis(5))
        } else {
            winit::event_loop::ControlFlow::Poll
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Input);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => self.resized(size.width, size.height),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = (position.x as f32, position.y as f32);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => (p.y / 40.0) as f32,
                };
                if self.screens.is_empty() {
                    // Minecraft.runTick: the wheel changes the hotbar slot.
                    if let Some(s) = self.session.as_mut()
                        && d != 0.0
                    {
                        s.game
                            .player
                            .inventory
                            .change_current_item(d.signum() as i32);
                    }
                } else if let Some((mut ctx, screens)) = ctx!(self)
                    && let Some(top) = screens.last_mut()
                {
                    top.mouse_scrolled(&mut ctx, d);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.repeat && self.screens.is_empty() {
                    return;
                }
                let code = match event.physical_key {
                    PhysicalKey::Code(c) => Some(c),
                    _ => None,
                };
                let ch = event
                    .text
                    .as_ref()
                    .and_then(|t| t.chars().next())
                    .filter(|c| !c.is_control());
                self.key_event(code, event.state == ElementState::Pressed, ch, event.repeat);
            }
            WindowEvent::Focused(true) => {
                self.focused = true;
                self.unfocused_since = None;
                // WindowsDisplay.appActivate(true): a fullscreen display
                // takes its mode again (restoreDisplayMode).
                self.display.activate();
                self.show_grabbed_cursor();
            }
            WindowEvent::Focused(false) => {
                self.focused = false;
                self.show_grabbed_cursor();
                self.keys_down.clear();
                // LWJGL releases every key when the window loses focus.
                self.raw_keys.clear();
                // Minecraft.runGameLoop: `pauseOnLostFocus` opens the menu.
                if self.settings.pause_on_lost_focus {
                    self.display_ingame_menu();
                }
                // runGameLoop: CheatBreaker's "Unfullscreen when
                // Unfocused". Otherwise LWJGL minimises a fullscreen
                // display that loses the focus and gives the desktop its
                // own mode back (`WindowsDisplay.appActivate`); the
                // borderless window is not a fullscreen one to LWJGL unless
                // an `ofFullscreenMode` was switched to.
                // Both wait a moment: a focus that only blinks away
                // (Windows switching the display mode, an overlay) leaves
                // the game as it was.
                if self.fullscreen {
                    self.unfocused_since = Some(Instant::now());
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => return,
                };
                self.mouse_button(b, state == ElementState::Pressed);
            }
            // Frames run from `about_to_wait`, one after another.
            WindowEvent::RedrawRequested => {}
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _el: &ActiveEventLoop,
        _id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        let _t = mc_client::frame_profile::start(mc_client::frame_profile::Span::Input);
        // Where the look can't follow the cursor: the device's motion, for
        // the next frame's look.
        if let DeviceEvent::MouseMotion { delta } = event
            && self.cursor_locked
            && !self.look_from_cursor
            && self.focused
        {
            self.look_motion.0 += delta.0;
            self.look_motion.1 += delta.1;
        }
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        self.close_world();
        // The renderer borrows the window: drop it first.
        self.session = None;
        self.screens.clear();
        self.tess = None;
        self.gui = None;
        self.renderer = None;
    }
}

/// A crash leaves `crash-reports/crash-<time>-client.txt` in the game
/// folder (the game has no console when started from the launcher), with
/// what went wrong and where.
fn install_crash_report(game_dir: &std::path::Path) {
    let dir = game_dir.join("crash-reports");
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let thread = std::thread::current();
        let text = format!(
            "---- Minecraft Crash Report (native client) ----\n\n\
             Time (unix): {secs}\nThread: {}\n\n{info}\n\n{}\n",
            thread.name().unwrap_or("?"),
            std::backtrace::Backtrace::force_capture(),
        );
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join(format!("crash-{secs}-client.txt")), text);
    }));
}

fn main() {
    tracing_subscriber::fmt::init();
    mc_client::frame_profile::init();
    let opts = match Options::parse() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    // Before any other thread starts: the process's CPU Sets are the
    // default of every thread created after, and this is the game thread.
    mc_client::cpu_profile::install(opts.cpu_profile);
    mc_client::memory::install(opts.max_memory_mb);
    install_crash_report(&opts.game_dir);
    // On Windows the mouse's messages go through `win_input::hook` first.
    #[cfg(windows)]
    let event_loop = {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        EventLoop::builder()
            .with_msg_hook(mc_client::win_input::hook)
            .build()
    };
    #[cfg(not(windows))]
    let event_loop = EventLoop::new();
    let event_loop = event_loop.expect("failed to create event loop");
    let mut app = App::new(opts);
    event_loop.run_app(&mut app).expect("event loop failed");
    // Minecraft.shutdownMinecraftApplet: CheatBreaker's config.
    app.cb.sync_keys_from(&app.settings);
    app.cb.write_config();
    let code = app.exit_code;
    drop(app);
    std::process::exit(code);
}
