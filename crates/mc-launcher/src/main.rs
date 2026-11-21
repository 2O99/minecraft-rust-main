#![cfg_attr(windows, windows_subsystem = "windows")]
//! The CheatBreaker launcher.
//!
//! One window: a background picture and CheatBreaker's logo, a Play button that puts
//! what is missing in place and starts the client, the signed-in account
//! and a few settings. It is not part of the Java client (see the library's
//! documentation): it does for the native client what Mojang's launcher and
//! CheatBreaker's did for the Java one.
//!
//! `cb-launcher [--root dir] [--gameDir dir] [--lang pt-BR]`: the launcher's
//! files go in `--root` (`%APPDATA%\.cheatbreaker-rs`), the game's in
//! `--gameDir` (`%APPDATA%\.minecraft`, shared with the Java client); a
//! `--root` alone holds both. For development and testing:
//! `--install [--repair] [--no-download]` installs without a window, and
//! `--snapshot out.png [--scene name] [--scale f]` paints one frame to a
//! file.

mod signin;
mod strings;
mod ui;
mod view;

use mc_client::accounts::{self, Account, AccountStore};
use mc_client::auth::{AuthError, DeviceCode, Step};
use mc_client::memory;
use mc_launcher::install::{
    self, CpuProfile, DevSource, Fetch, Game, Http, Layout, Source, Stage, Summary,
};
use mc_launcher::payload::Payload;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use strings::Words;
use ui::canvas::{Canvas, Rect};
use ui::text::{self, Fonts};
use view::{Anim, Art, Hit, Images, Painter};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{CursorIcon, Window, WindowId};

/// About sixty frames a second while something moves.
const FRAME: Duration = Duration::from_millis(16);
/// The launcher's own settings, in the install root.
const SETTINGS: &str = "launcher.json";

/// What the launcher is doing.
pub enum Phase {
    Idle,
    /// Installing, checking the account or starting the game.
    Busy(Busy),
    /// The game is open and the launcher stayed.
    Running,
}

pub struct Busy {
    /// Repairing (everything checked), not playing.
    pub repair: bool,
    pub task: Task,
    /// Done and total, when the step counts.
    pub progress: Option<(u64, u64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Install(Stage),
    Account,
    Starting,
}

/// The colour of the line under the Play button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
    Busy,
    Plain,
}

pub enum Modal {
    None,
    Settings,
    /// The saved accounts, to play as another.
    Accounts,
    SignIn(SignIn),
}

/// The sign-in dialog.
pub struct SignIn {
    id: u64,
    cancel: Arc<AtomicBool>,
    /// Why it opened by itself.
    pub note: Option<&'static str>,
    pub code: Option<DeviceCode>,
    pub step: Option<Step>,
    pub error: Option<String>,
    /// The code went to the clipboard.
    pub copied: bool,
}

/// Everything the window shows.
pub struct State {
    pub words: &'static Words,
    pub phase: Phase,
    pub account: Option<Account>,
    /// The saved accounts (UUID and name), for the accounts dialog.
    pub accounts: Vec<(String, String)>,
    pub summary: Option<Summary>,
    pub error: Option<String>,
    pub note: Option<String>,
    pub modal: Modal,
    pub close_on_launch: bool,
    /// The game directory, shown and opened as the game's folder.
    pub game_dir: PathBuf,
    /// "CPU Optimization": what the game is started with.
    pub cpu_profile: CpuProfile,
    pub cpu: CpuInfo,
    /// "Memory (RAM)": what the game is started with (`--maxMemory`), in MB.
    pub memory_mb: u64,
    /// The physical memory, in MB, which bounds it.
    pub physical_mb: u64,
}

/// The processor, as the settings show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CpuInfo {
    /// Its name, with its P- and E-cores on a hybrid CPU.
    pub name: String,
    /// What "Automatic" picks on it.
    pub auto: CpuProfile,
}

impl CpuInfo {
    pub fn detect() -> CpuInfo {
        use mc_client::cpu_profile::{Topology, detect};
        let t = detect();
        let mut name = if t.brand.is_empty() {
            format!("{} threads", t.cpus.len())
        } else {
            t.brand.clone()
        };
        if t.is_hybrid() {
            let (p, e) = t.performance_split();
            let (p, e) = (Topology::cores(&p), Topology::cores(&e));
            name = format!("{name} ({p}P + {e}E)");
        }
        CpuInfo {
            name,
            auto: t.auto_profile(),
        }
    }
}

/// A profile's name in the settings.
pub fn cpu_profile_name(w: &Words, p: CpuProfile) -> &'static str {
    match p {
        CpuProfile::Auto => w.cpu_auto,
        CpuProfile::AmdX3d => w.cpu_x3d,
        CpuProfile::IntelHybrid => w.cpu_intel,
        CpuProfile::Default => w.cpu_default,
    }
}

/// The line under the Play button.
pub fn status(st: &State) -> (Tone, String) {
    let w = st.words;
    match &st.phase {
        Phase::Busy(b) => (Tone::Busy, busy_text(w, b)),
        Phase::Running => (Tone::Good, w.game_running.to_string()),
        Phase::Idle => {
            if let Some(e) = &st.error {
                (Tone::Bad, e.clone())
            } else if let Some(n) = &st.note {
                (Tone::Plain, n.clone())
            } else if st.account.is_none() {
                (Tone::Warn, w.need_sign_in.to_string())
            } else {
                match st.summary {
                    Some(s) if s.ready => (Tone::Good, w.ready.to_string()),
                    Some(s) if s.download >= 1_000_000 => {
                        let mb = format!("{:.0}", s.download as f64 / 1e6);
                        (Tone::Warn, w.first_time.replace("{}", &mb))
                    }
                    Some(_) => (Tone::Warn, w.install_needed.to_string()),
                    None => (Tone::Plain, w.stage_checking.to_string()),
                }
            }
        }
    }
}

fn busy_text(w: &Words, b: &Busy) -> String {
    let stage = match b.task {
        Task::Install(Stage::Checking) => w.stage_checking,
        Task::Install(Stage::Client) => w.stage_client,
        Task::Install(Stage::Jar) => w.stage_jar,
        Task::Install(Stage::Resources) => w.stage_resources,
        Task::Install(Stage::Index) => w.stage_index,
        Task::Install(Stage::Objects) => w.stage_objects,
        Task::Account => w.stage_account,
        Task::Starting => w.stage_starting,
    };
    match (b.task, b.progress) {
        (Task::Install(Stage::Objects), Some((done, total))) if total > 0 => format!(
            "{stage}  {} {} {} MB",
            view::mb(w, done),
            w.of,
            view::mb(w, total)
        ),
        _ => stage.to_string(),
    }
}

/// What the threads tell the window.
#[derive(Debug)]
pub enum Msg {
    Install(install::Event),
    Task(Task),
    /// The account has to sign in again before playing.
    NeedSignIn,
    /// The game started (and did not stop at once).
    Launched,
    /// The game closed, with its exit code.
    Exited(Option<i32>),
    Failed(String),
    Repaired,
    SignIn(u64, signin::Update),
    Face(String, Option<image::RgbaImage>),
    Summary(Summary),
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn install_error(w: &Words, e: &install::Error) -> String {
    match e {
        install::Error::Download(_, why) => format!("{} ({why})", w.err_download),
        install::Error::Corrupt(_) => w.err_corrupt.to_string(),
        install::Error::GameRunning => w.err_running.to_string(),
        install::Error::Disk(path, err) => format!("{}: {} ({err})", w.err_disk, path.display()),
        install::Error::Payload(_) => w.err_damaged.to_string(),
    }
}

fn auth_error(w: &Words, e: &AuthError) -> String {
    match e {
        AuthError::Network { .. } => w.signin_offline.to_string(),
        AuthError::Refused(m) if m.contains("does not own") => w.not_owned.to_string(),
        AuthError::Refused(m) if m.contains("expired") => w.signin_expired.to_string(),
        AuthError::Refused(m) => m.clone(),
    }
}

/// The game stopped with an error: its code, and the last thing it said.
fn crashed(w: &Words, code: Option<i32>, layout: &Layout) -> String {
    let code = code.map_or_else(|| "?".to_string(), |c| c.to_string());
    let mut text = w.crashed.replace("{}", &code);
    let last: String = install::log_tail(layout, 1).chars().take(160).collect();
    if !last.is_empty() {
        text.push_str(&format!(" ({last})"));
    }
    text
}

/// Never downloads: for testing an install from a `.minecraft` alone.
struct NoDownloads;

impl Fetch for NoDownloads {
    fn get(&self, url: &str) -> io::Result<Vec<u8>> {
        Err(io::Error::other(format!("downloads are off ({url})")))
    }
}

/// Install (or repair) everything.
fn put_in_place(
    layout: &Layout,
    game: &Game,
    source: &dyn Source,
    repair: bool,
    offline: bool,
    report: &(dyn Fn(install::Event) + Sync),
) -> Result<(), install::Error> {
    let http;
    let fetch: &dyn Fetch = if offline {
        &NoDownloads
    } else {
        http = Http::new().map_err(|e| install::Error::Download("HTTPS".into(), e.to_string()))?;
        &http
    };
    let opts = install::Options {
        game,
        repair,
        vanilla: install::vanilla_dir(),
        fetch,
        threads: 8,
    };
    install::install(layout, source, &opts, report)
}

/// A play (or a repair), on its own thread.
struct Job {
    send: EventLoopProxy<Msg>,
    words: &'static Words,
    layout: Layout,
    game: Game,
    source: Arc<dyn Source>,
    accounts: Arc<Mutex<AccountStore>>,
    repair: bool,
    launch: bool,
    cpu_profile: CpuProfile,
    memory_mb: u64,
    offline: bool,
}

fn run_job(job: Job) {
    let w = job.words;
    let send = |m: Msg| {
        let _ = job.send.send_event(m);
    };
    let progress = Mutex::new(job.send.clone());
    let report = move |e: install::Event| {
        let _ = lock(&progress).send_event(Msg::Install(e));
    };
    let installed = put_in_place(
        &job.layout,
        &job.game,
        &*job.source,
        job.repair,
        job.offline,
        &report,
    );
    if let Err(e) = installed {
        return send(Msg::Failed(install_error(w, &e)));
    }
    if !job.launch {
        return send(Msg::Repaired);
    }

    // The session: renewed when it has run out. Without a connection the
    // game still starts (singleplayer works; servers will say so).
    send(Msg::Task(Task::Account));
    let active = lock(&job.accounts).active.clone();
    let Some(uuid) = active else {
        return send(Msg::NeedSignIn);
    };
    if let Ok(http) = mc_client::http::Client::new() {
        let renewed = accounts::renew(&job.accounts, &uuid, &http, signin::now_ms());
        if let Err(AuthError::Refused(_)) = renewed {
            return send(Msg::NeedSignIn);
        }
    }

    send(Msg::Task(Task::Starting));
    let mut child = match install::launch(&job.layout, &job.game, job.cpu_profile, job.memory_mb) {
        Ok(c) => c,
        Err(e) => return send(Msg::Failed(format!("{}: {e}", w.err_start))),
    };
    // A client that cannot start at all stops within moments.
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) => {
                return send(match status.code() {
                    Some(0) => Msg::Exited(Some(0)),
                    code => Msg::Failed(crashed(w, code, &job.layout)),
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    send(Msg::Launched);
    let code = child.wait().ok().and_then(|s| s.code());
    send(Msg::Exited(code));
}

/// `launcher.json`, an empty object when missing or unreadable.
fn read_settings(root: &Path) -> serde_json::Value {
    std::fs::read(root.join(SETTINGS))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}))
}

/// One setting changed in `launcher.json`, the others kept.
fn save_setting(root: &Path, key: &str, value: serde_json::Value) {
    let mut settings = read_settings(root);
    settings[key] = value;
    let _ = std::fs::create_dir_all(root);
    let _ = std::fs::write(root.join(SETTINGS), settings.to_string());
}

fn load_close_on_launch(root: &Path) -> bool {
    read_settings(root)["closeOnLaunch"]
        .as_bool()
        .unwrap_or(true)
}

fn save_close_on_launch(root: &Path, on: bool) {
    save_setting(root, "closeOnLaunch", on.into());
}

/// "Automatic" until another is picked.
fn load_cpu_profile(root: &Path) -> CpuProfile {
    read_settings(root)["cpuProfile"]
        .as_str()
        .and_then(CpuProfile::parse)
        .unwrap_or(CpuProfile::Auto)
}

fn save_cpu_profile(root: &Path, p: CpuProfile) {
    save_setting(root, "cpuProfile", p.as_str().into());
}

/// "Memory (RAM)" in MB: the saved value kept in this machine's range, or a
/// quarter of the physical memory until one is picked.
fn load_memory(root: &Path, physical_mb: u64) -> u64 {
    read_settings(root)["memoryMb"]
        .as_u64()
        .map(|mb| memory::clamp(mb, physical_mb))
        .unwrap_or_else(|| memory::default_mb(physical_mb))
}

fn save_memory(root: &Path, mb: u64) {
    save_setting(root, "memoryMb", mb.into());
}

/// The window and what is drawn into it.
struct Win {
    window: Window,
    hwnd: isize,
    canvas: Canvas,
    scale: f32,
    images: Images,
    hits: Vec<(Hit, Rect)>,
    /// The pointer, in logical pixels.
    mouse: Option<(f32, f32)>,
    cursor: CursorIcon,
}

struct App {
    st: State,
    an: Anim,
    layout: Layout,
    game: Game,
    source: Arc<dyn Source>,
    accounts: Arc<Mutex<AccountStore>>,
    proxy: EventLoopProxy<Msg>,
    fonts: Fonts,
    art: Art,
    /// The account's face, once fetched.
    face: Option<image::RgbaImage>,
    /// Every saved account's face fetched so far, by UUID.
    faces: std::collections::HashMap<String, image::RgbaImage>,
    win: Option<Win>,
    sign_ins: u64,
    play_after_sign_in: bool,
    offline: bool,
    started: Instant,
    last_frame: Instant,
    next_frame: Instant,
    moving: bool,
}

impl App {
    #[allow(clippy::too_many_arguments)]
    fn new(
        proxy: EventLoopProxy<Msg>,
        words: &'static Words,
        layout: Layout,
        game: Game,
        source: Arc<dyn Source>,
        fonts: Fonts,
        art: Art,
        offline: bool,
    ) -> App {
        let _ = std::fs::create_dir_all(&layout.root);
        // The client reads the accounts from its game directory. Should
        // they fail to move there, the player signs in again.
        let _ = install::carry_accounts(&layout);
        let accounts = AccountStore::load(&layout.game_dir);
        let account = accounts.active_account().cloned();
        let physical_mb = memory::physical_mb();
        let now = Instant::now();
        let app = App {
            st: State {
                words,
                phase: Phase::Idle,
                account,
                accounts: Vec::new(),
                summary: None,
                error: None,
                note: None,
                modal: Modal::None,
                close_on_launch: load_close_on_launch(&layout.root),
                game_dir: layout.game_dir.clone(),
                cpu_profile: load_cpu_profile(&layout.root),
                cpu: CpuInfo::detect(),
                memory_mb: load_memory(&layout.root, physical_mb),
                physical_mb,
            },
            an: Anim::default(),
            layout,
            game,
            source,
            accounts: Arc::new(Mutex::new(accounts)),
            proxy,
            fonts,
            art,
            face: None,
            faces: std::collections::HashMap::new(),
            win: None,
            sign_ins: 0,
            play_after_sign_in: false,
            offline,
            started: now,
            last_frame: now,
            next_frame: now,
            moving: true,
        };
        app.refresh_summary();
        if let Some(a) = &app.st.account {
            app.fetch_face(a.uuid.clone());
        }
        app
    }

    fn refresh_summary(&self) {
        let proxy = self.proxy.clone();
        let (layout, game, source) = (self.layout.clone(), self.game.clone(), self.source.clone());
        std::thread::spawn(move || {
            let s = install::summary(&layout, &*source, &game);
            let _ = proxy.send_event(Msg::Summary(s));
        });
    }

    fn fetch_face(&self, uuid: String) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let face = signin::fetch_face(&uuid);
            let _ = proxy.send_event(Msg::Face(uuid, face));
        });
    }

    fn open_window(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("CheatBreaker")
            .with_inner_size(LogicalSize::new(f64::from(view::W), f64::from(view::H)))
            .with_resizable(false)
            .with_decorations(false)
            .with_visible(false);
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            use winit::window::Icon;
            // The executable's own icon (build.rs).
            attrs
                .with_window_icon(Icon::from_resource(1, None).ok())
                .with_taskbar_icon(Icon::from_resource(1, None).ok())
        };
        let window = el.create_window(attrs).map_err(|e| e.to_string())?;
        if let Some(m) = window.current_monitor() {
            let (ms, mp, ws) = (m.size(), m.position(), window.outer_size());
            let x = mp.x + (ms.width as i32 - ws.width as i32) / 2;
            let y = mp.y + (ms.height as i32 - ws.height as i32) / 2;
            window.set_outer_position(PhysicalPosition::new(x, y.max(mp.y)));
        }
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => 0,
        };
        let scale = window.scale_factor() as f32;
        let size = window.inner_size();
        let (w, h) = (size.width.max(1) as usize, size.height.max(1) as usize);
        let mut images = Images::new(&self.art, self.face.as_ref(), w, h, scale);
        for (uuid, f) in &self.faces {
            images.set_other(uuid, f, scale);
        }
        self.win = Some(Win {
            window,
            hwnd,
            canvas: Canvas::new(w, h),
            scale,
            images,
            hits: Vec::new(),
            mouse: None,
            cursor: CursorIcon::Default,
        });
        self.paint();
        if let Some(win) = &self.win {
            win.window.set_visible(true);
            win.window.request_redraw();
        }
        Ok(())
    }

    /// Match the canvas and pictures to the window's size and scale.
    fn rebuild(&mut self) {
        let Some(win) = &mut self.win else { return };
        let size = win.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return; // minimised
        }
        let scale = win.window.scale_factor() as f32;
        let (w, h) = (size.width as usize, size.height as usize);
        if (w, h) == (win.canvas.w, win.canvas.h) && scale == win.scale {
            return;
        }
        win.scale = scale;
        win.canvas = Canvas::new(w, h);
        win.images = Images::new(&self.art, self.face.as_ref(), w, h, scale);
        for (uuid, f) in &self.faces {
            win.images.set_other(uuid, f, scale);
        }
        win.window.request_redraw();
    }

    fn rebuild_face(&mut self) {
        if let Some(win) = &mut self.win {
            win.images
                .set_face(&self.art, self.face.as_ref(), win.scale);
        }
    }

    fn paint(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        self.an.time = now.duration_since(self.started).as_secs_f32();
        self.moving = self.an.step(dt, &self.st);
        let Some(win) = &mut self.win else { return };
        win.hits.clear();
        let mut p = Painter {
            c: &mut win.canvas,
            fonts: &mut self.fonts,
            s: win.scale,
            hits: &mut win.hits,
            fade: 1.0,
        };
        view::draw(&mut p, &self.st, &self.an, &win.images);
        ui::win::present(win.hwnd, win.canvas.w, win.canvas.h, &win.canvas.px);
        // What is under the pointer may have moved.
        let hovered = win.mouse.and_then(|(x, y)| view::hit_at(&win.hits, x, y));
        if hovered != self.an.hovered {
            self.an.hovered = hovered;
            self.moving = true;
        }
        self.update_cursor();
    }

    fn redraw(&self) {
        if let Some(win) = &self.win {
            win.window.request_redraw();
        }
    }

    fn update_cursor(&mut self) {
        let Some(win) = &mut self.win else { return };
        let want = if self.an.hovered.is_some_and(Hit::clickable) {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        };
        if want != win.cursor {
            win.cursor = want;
            win.window.set_cursor(want);
        }
    }

    fn pointer(&mut self, pos: Option<(f64, f64)>) {
        let Some(win) = &mut self.win else { return };
        let s = f64::from(win.scale);
        win.mouse = pos.map(|(x, y)| ((x / s) as f32, (y / s) as f32));
        let hovered = win.mouse.and_then(|(x, y)| view::hit_at(&win.hits, x, y));
        if hovered != self.an.hovered {
            self.an.hovered = hovered;
            win.window.request_redraw();
            self.update_cursor();
        }
    }

    fn button(&mut self, el: &ActiveEventLoop, state: ElementState) {
        match state {
            ElementState::Pressed => {
                self.an.pressed = self.an.hovered;
                if self.an.hovered == Some(Hit::Drag) {
                    self.an.pressed = None;
                    if let Some(win) = &self.win {
                        let _ = win.window.drag_window();
                    }
                }
            }
            ElementState::Released => {
                if let Some(h) = self.an.pressed.take()
                    && self.an.hovered == Some(h)
                {
                    self.click(el, h);
                }
            }
        }
        self.redraw();
    }

    fn key(&mut self, el: &ActiveEventLoop, event: &KeyEvent) {
        if event.state != ElementState::Pressed || event.repeat {
            return;
        }
        let action = match (&event.logical_key, &self.st.modal) {
            (Key::Named(NamedKey::Escape), Modal::Settings | Modal::Accounts) => {
                Some(Hit::ModalClose)
            }
            (Key::Named(NamedKey::Escape), Modal::SignIn(_)) => Some(Hit::Cancel),
            (Key::Named(NamedKey::Enter), Modal::None) => Some(Hit::Play),
            (Key::Named(NamedKey::Enter), Modal::SignIn(s)) if s.error.is_some() => {
                Some(Hit::Retry)
            }
            (Key::Named(NamedKey::Enter), Modal::SignIn(s)) if s.code.is_some() => {
                Some(Hit::CopyCode)
            }
            _ => None,
        };
        if let Some(h) = action {
            self.click(el, h);
            self.redraw();
        }
    }

    fn click(&mut self, el: &ActiveEventLoop, hit: Hit) {
        match hit {
            Hit::Close => self.quit(el),
            Hit::Minimize => {
                if let Some(win) = &self.win {
                    win.window.set_minimized(true);
                }
            }
            Hit::Play => self.play(),
            Hit::SignIn => {
                self.play_after_sign_in = false;
                self.start_sign_in(None);
            }
            Hit::SignOut => {
                self.sign_out();
                if matches!(self.st.modal, Modal::Accounts) {
                    self.open_accounts();
                }
            }
            Hit::Accounts => self.open_accounts(),
            Hit::Account(i) => {
                if let Some((uuid, _)) = self.st.accounts.get(usize::from(i)).cloned() {
                    self.switch_account(&uuid);
                }
            }
            Hit::AddAccount => {
                self.st.modal = Modal::None;
                self.play_after_sign_in = false;
                self.start_sign_in(None);
            }
            Hit::Settings => self.st.modal = Modal::Settings,
            Hit::Folder | Hit::OpenFolder => {
                let _ = std::fs::create_dir_all(&self.layout.game_dir);
                ui::win::open(&self.layout.game_dir.display().to_string());
            }
            Hit::Backdrop => {
                if matches!(self.st.modal, Modal::Settings | Modal::Accounts) {
                    self.close_modal();
                }
            }
            Hit::ModalClose | Hit::Cancel => self.close_modal(),
            Hit::CloseOnLaunch => {
                self.st.close_on_launch = !self.st.close_on_launch;
                save_close_on_launch(&self.layout.root, self.st.close_on_launch);
            }
            Hit::Cpu(i) => {
                if let Some(&p) = CpuProfile::ALL.get(usize::from(i)) {
                    self.st.cpu_profile = p;
                    save_cpu_profile(&self.layout.root, p);
                }
            }
            Hit::MemoryLess | Hit::MemoryMore => {
                let step = memory::STEP_MB as i64;
                let delta = if hit == Hit::MemoryLess { -step } else { step };
                let mb = (self.st.memory_mb as i64 + delta).max(0) as u64;
                let mb = memory::clamp(mb, self.st.physical_mb);
                if mb != self.st.memory_mb {
                    self.st.memory_mb = mb;
                    save_memory(&self.layout.root, mb);
                }
            }
            Hit::Repair => {
                self.close_modal();
                self.start_job(true, false);
            }
            Hit::CopyCode => self.copy_code(),
            Hit::Retry => {
                let note = match &self.st.modal {
                    Modal::SignIn(s) => s.note,
                    _ => None,
                };
                self.start_sign_in(note);
            }
            Hit::Drag | Hit::Panel => {}
        }
    }

    fn quit(&mut self, el: &ActiveEventLoop) {
        self.stop_sign_in();
        el.exit();
    }

    fn play(&mut self) {
        if !matches!(self.st.phase, Phase::Idle) {
            return;
        }
        if self.st.account.is_none() {
            self.play_after_sign_in = true;
            self.start_sign_in(None);
            return;
        }
        self.start_job(false, true);
    }

    fn start_job(&mut self, repair: bool, launch: bool) {
        if !matches!(self.st.phase, Phase::Idle) {
            return;
        }
        self.st.error = None;
        self.st.note = None;
        self.st.phase = Phase::Busy(Busy {
            repair,
            task: Task::Install(Stage::Checking),
            progress: None,
        });
        let job = Job {
            send: self.proxy.clone(),
            words: self.st.words,
            layout: self.layout.clone(),
            game: self.game.clone(),
            source: self.source.clone(),
            accounts: self.accounts.clone(),
            repair,
            launch,
            cpu_profile: self.st.cpu_profile,
            memory_mb: self.st.memory_mb,
            offline: self.offline,
        };
        std::thread::spawn(move || run_job(job));
    }

    fn start_sign_in(&mut self, note: Option<&'static str>) {
        self.stop_sign_in();
        self.sign_ins += 1;
        let id = self.sign_ins;
        let cancel = Arc::new(AtomicBool::new(false));
        let proxy = self.proxy.clone();
        signin::start(
            move |u| {
                let _ = proxy.send_event(Msg::SignIn(id, u));
            },
            cancel.clone(),
        );
        self.st.modal = Modal::SignIn(SignIn {
            id,
            cancel,
            note,
            code: None,
            step: None,
            error: None,
            copied: false,
        });
    }

    /// Stop the sign-in thread, if one is running.
    fn stop_sign_in(&mut self) {
        if let Modal::SignIn(s) = &self.st.modal {
            s.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn close_modal(&mut self) {
        self.stop_sign_in();
        self.st.modal = Modal::None;
        self.play_after_sign_in = false;
    }

    fn copy_code(&mut self) {
        let hwnd = self.win.as_ref().map_or(0, |w| w.hwnd);
        if let Modal::SignIn(s) = &mut self.st.modal
            && let Some(code) = &s.code
        {
            ui::win::copy_text(hwnd, &code.user_code);
            // Only Microsoft's page, never whatever else could be there.
            if code.verification_uri.starts_with("https://") {
                ui::win::open(&code.verification_uri);
            }
            s.copied = true;
        }
    }

    fn on_sign_in(&mut self, id: u64, update: signin::Update) {
        let w = self.st.words;
        let Modal::SignIn(s) = &mut self.st.modal else {
            return;
        };
        if s.id != id {
            return;
        }
        match update {
            signin::Update::Code(c) => s.code = Some(c),
            signin::Update::Step(step) => s.step = Some(step),
            signin::Update::Failed(e) => s.error = Some(auth_error(w, &e)),
            signin::Update::Expired => s.error = Some(w.signin_expired.to_string()),
            signin::Update::Done(account) => {
                self.st.modal = Modal::None;
                self.signed_in(*account);
            }
        }
    }

    fn signed_in(&mut self, account: Account) {
        {
            let mut store = lock(&self.accounts);
            store.put(account.clone());
            store.active = Some(account.uuid.clone());
            if let Err(e) = store.save() {
                self.st.error = Some(format!("{}: {e}", self.st.words.err_disk));
            }
        }
        self.face = None;
        self.rebuild_face();
        self.fetch_face(account.uuid.clone());
        self.st.account = Some(account);
        self.st.note = None;
        if std::mem::take(&mut self.play_after_sign_in) {
            self.play();
        }
    }

    /// The accounts dialog: the saved accounts, as the file has them now,
    /// and their faces fetched.
    fn open_accounts(&mut self) {
        self.st.accounts = lock(&self.accounts)
            .accounts
            .iter()
            .map(|a| (a.uuid.clone(), a.name.clone()))
            .collect();
        let missing: Vec<String> = self
            .st
            .accounts
            .iter()
            .map(|(uuid, _)| uuid.clone())
            .filter(|uuid| !self.faces.contains_key(uuid))
            .collect();
        for uuid in missing {
            self.fetch_face(uuid);
        }
        self.st.modal = Modal::Accounts;
    }

    /// Play as another saved account: it becomes the active one, for the
    /// launcher and for the game.
    fn switch_account(&mut self, uuid: &str) {
        if !matches!(self.st.phase, Phase::Idle) {
            return;
        }
        let account = {
            let mut store = lock(&self.accounts);
            let Some(account) = store.get(uuid).cloned() else {
                return;
            };
            store.active = Some(account.uuid.clone());
            if let Err(e) = store.save() {
                self.st.error = Some(format!("{}: {e}", self.st.words.err_disk));
            }
            account
        };
        self.face = self.faces.get(uuid).cloned();
        self.rebuild_face();
        if self.face.is_none() {
            self.fetch_face(account.uuid.clone());
        }
        self.st.account = Some(account);
        self.st.note = None;
        self.st.error = None;
        self.st.modal = Modal::None;
    }

    fn sign_out(&mut self) {
        let Some(account) = self.st.account.take() else {
            return;
        };
        {
            let mut store = lock(&self.accounts);
            store.accounts.retain(|a| a.uuid != account.uuid);
            store.active = None;
            let _ = store.save();
        }
        self.face = None;
        self.rebuild_face();
    }

    fn busy(&mut self, f: impl FnOnce(&mut Busy)) {
        if let Phase::Busy(b) = &mut self.st.phase {
            f(b);
        }
    }

    fn on_msg(&mut self, el: &ActiveEventLoop, msg: Msg) {
        let w = self.st.words;
        match msg {
            Msg::Install(install::Event::Stage(stage)) => self.busy(|b| {
                b.task = Task::Install(stage);
                b.progress = None;
            }),
            Msg::Install(install::Event::Progress { done, total }) => {
                self.busy(|b| b.progress = Some((done, total)));
            }
            Msg::Task(task) => self.busy(|b| {
                b.task = task;
                b.progress = None;
            }),
            Msg::NeedSignIn => {
                self.st.phase = Phase::Idle;
                self.play_after_sign_in = true;
                self.start_sign_in(Some(w.session_expired));
            }
            Msg::Launched => {
                if self.st.close_on_launch {
                    self.quit(el);
                } else {
                    self.st.phase = Phase::Running;
                }
            }
            Msg::Exited(code) => {
                self.st.phase = Phase::Idle;
                match code {
                    Some(0) | None => self.st.note = Some(w.game_closed.to_string()),
                    code => self.st.error = Some(crashed(w, code, &self.layout)),
                }
                self.refresh_summary();
            }
            Msg::Failed(text) => {
                self.st.phase = Phase::Idle;
                self.st.error = Some(text);
                self.refresh_summary();
            }
            Msg::Repaired => {
                self.st.phase = Phase::Idle;
                self.st.note = Some(w.repaired.to_string());
                self.refresh_summary();
            }
            Msg::SignIn(id, update) => self.on_sign_in(id, update),
            Msg::Face(uuid, face) => {
                if let Some(f) = &face {
                    self.faces.insert(uuid.clone(), f.clone());
                    if let Some(win) = &mut self.win {
                        win.images.set_other(&uuid, f, win.scale);
                    }
                }
                if self.st.account.as_ref().is_some_and(|a| a.uuid == uuid) {
                    self.face = face;
                    self.rebuild_face();
                }
            }
            Msg::Summary(s) => self.st.summary = Some(s),
        }
    }
}

impl ApplicationHandler<Msg> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_none()
            && let Err(e) = self.open_window(el)
        {
            ui::win::error_box("CheatBreaker", &e);
            el.exit();
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, msg: Msg) {
        self.on_msg(el, msg);
        self.redraw();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.quit(el),
            WindowEvent::RedrawRequested => self.paint(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.rebuild(),
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer(Some((position.x, position.y)))
            }
            WindowEvent::CursorLeft { .. } => self.pointer(None),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => self.button(el, state),
            WindowEvent::KeyboardInput { event, .. } => self.key(el, &event),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(win) = &self.win else { return };
        if !self.moving || win.window.is_minimized() == Some(true) {
            el.set_control_flow(ControlFlow::Wait);
            return;
        }
        let now = Instant::now();
        if now >= self.next_frame {
            self.next_frame = now + FRAME;
            win.window.request_redraw();
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

/// Where the client and CheatBreaker's resources come from: what this
/// executable carries, or (in development) the client built beside it and
/// the reference tree's resources.
fn find_source(words: &Words) -> Result<Arc<dyn Source>, String> {
    match Payload::of_current_exe() {
        Ok(Some(p)) => return Ok(Arc::new(p)),
        Ok(None) => {}
        Err(e) => return Err(format!("{} ({e})", words.err_damaged)),
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let client = exe.with_file_name(if cfg!(windows) {
        "mc-client.exe"
    } else {
        "mc-client"
    });
    let resources = std::env::var_os("CB_RESOURCES")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../Tellinq-CB-1.7.10/src/main/resources")
        });
    if resources.join("assets").is_dir() {
        Ok(Arc::new(DevSource { client, resources }))
    } else {
        Err(words.no_files.to_string())
    }
}

/// The window's background picture, carried in the executable itself (the
/// game's panorama stays the game's).
const BACKGROUND: &[u8] = include_bytes!("../assets/background.webp");

/// The fonts and pictures, from the resources.
fn load_art(source: &dyn Source) -> Result<(Fonts, Art), String> {
    let read = |p: &str| source.read_resource(p).map_err(|e| format!("{p}: {e}"));
    let mut files = Vec::new();
    for f in text::FILES {
        files.push(read(f)?);
    }
    let fonts = Fonts::new(files)?;
    let png = |p: &str| -> Result<image::RgbaImage, String> {
        image::load_from_memory_with_format(&read(p)?, image::ImageFormat::Png)
            .map(|i| i.to_rgba8())
            .map_err(|e| format!("{p}: {e}"))
    };
    let steve = png("assets/minecraft/client/defaults/steve.png")?;
    let art = Art {
        background: image::load_from_memory_with_format(BACKGROUND, image::ImageFormat::WebP)
            .map(|i| i.to_rgba8())
            .map_err(|e| format!("background: {e}"))?,
        logo: png("assets/minecraft/client/logo_red_circle.png")?,
        cog: png("assets/minecraft/client/icons/cog-64.png")?,
        folder: png("assets/minecraft/client/icons/folder.png")?,
        // CheatBreaker's default head is the face already, drawn 4× large.
        steve: signin::face_of(&steve).unwrap_or_else(|| {
            image::imageops::resize(&steve, 8, 8, image::imageops::FilterType::Nearest)
        }),
    };
    Ok((fonts, art))
}

/// `--install`: put everything in place without a window, saying how it
/// goes on the standard output; the exit code says whether it worked.
fn headless_install(
    layout: &Layout,
    game: &Game,
    source: &dyn Source,
    repair: bool,
    offline: bool,
) -> i32 {
    let last = Mutex::new(Instant::now());
    let report = |e: install::Event| match e {
        install::Event::Stage(s) => println!("{s:?}"),
        install::Event::Progress { done, total } => {
            let mut t = lock(&last);
            if done == total || t.elapsed() > Duration::from_millis(500) {
                *t = Instant::now();
                println!("  {done} / {total}");
            }
        }
    };
    let started = Instant::now();
    match put_in_place(layout, game, source, repair, offline, &report) {
        Ok(()) => {
            println!("installed in {:.1} s", started.elapsed().as_secs_f32());
            0
        }
        Err(e) => {
            println!("failed: {e}");
            1
        }
    }
}

/// `--snapshot`: one frame of a made-up scene, to a PNG.
fn snapshot(
    out: &Path,
    scene: &str,
    scale: f32,
    words: &'static Words,
    fonts: &mut Fonts,
    art: &Art,
) -> Result<(), String> {
    let player = Account {
        uuid: "0".repeat(32),
        name: "Steve".into(),
        access_token: String::new(),
        expires_at: 0,
        refresh_token: String::new(),
    };
    let mut st = State {
        words,
        phase: Phase::Idle,
        account: Some(player),
        accounts: Vec::new(),
        summary: Some(Summary {
            ready: true,
            download: 0,
        }),
        error: None,
        note: None,
        modal: Modal::None,
        close_on_launch: true,
        game_dir: mc_client::default_game_dir(),
        cpu_profile: CpuProfile::Auto,
        cpu: CpuInfo {
            name: "Intel(R) Core(TM) i5-14600KF (6P + 8E)".into(),
            auto: CpuProfile::IntelHybrid,
        },
        memory_mb: 4096,
        physical_mb: 32 * 1024,
    };
    let mut an = Anim::default();
    let busy = |task, progress| {
        Phase::Busy(Busy {
            repair: false,
            task,
            progress,
        })
    };
    let dialog = |code: Option<&str>, error: Option<String>| {
        Modal::SignIn(SignIn {
            id: 0,
            cancel: Arc::new(AtomicBool::new(false)),
            note: None,
            code: code.map(|c| DeviceCode {
                user_code: c.into(),
                device_code: String::new(),
                verification_uri: "https://www.microsoft.com/link".into(),
                interval: 5,
                expires_at: 0,
            }),
            step: None,
            error,
            copied: false,
        })
    };
    match scene {
        "idle" => {}
        "hover" => an.hovered = Some(Hit::Play),
        "first" => {
            st.account = None;
            st.summary = Some(Summary {
                ready: false,
                download: 117_700_000,
            });
        }
        "busy" => {
            st.phase = busy(
                Task::Install(Stage::Objects),
                Some((47_300_000, 112_400_000)),
            )
        }
        "jar" => st.phase = busy(Task::Install(Stage::Jar), None),
        "starting" => st.phase = busy(Task::Starting, None),
        "running" => st.phase = Phase::Running,
        "error" => st.error = Some(format!("{} (HTTP 503)", words.err_download)),
        "settings" => st.modal = Modal::Settings,
        "accounts" => {
            st.accounts = vec![
                ("0".repeat(32), "Steve".into()),
                ("1".repeat(32), "cinnox21".into()),
                ("2".repeat(32), "2O99".into()),
            ];
            st.modal = Modal::Accounts;
        }
        "signin" => {
            st.account = None;
            st.modal = dialog(Some("ABCD1234"), None);
        }
        "signin-wait" => {
            st.account = None;
            st.modal = dialog(None, None);
        }
        "signin-error" => {
            st.account = None;
            st.modal = dialog(None, Some(words.not_owned.to_string()));
        }
        other => return Err(format!("no scene {other}")),
    }
    an.settle(&st);
    an.time = 0.7;
    let (w, h) = (
        (view::W * scale).round() as usize,
        (view::H * scale).round() as usize,
    );
    let mut canvas = Canvas::new(w, h);
    let images = Images::new(art, None, w, h, scale);
    let mut hits = Vec::new();
    let mut p = Painter {
        c: &mut canvas,
        fonts,
        s: scale,
        hits: &mut hits,
        fade: 1.0,
    };
    view::draw(&mut p, &st, &an, &images);
    let mut img = image::RgbImage::new(w as u32, h as u32);
    for (i, px) in canvas.px.iter().enumerate() {
        let rgb = [(px >> 16) as u8, (px >> 8) as u8, *px as u8];
        img.put_pixel((i % w) as u32, (i / w) as u32, image::Rgb(rgb));
    }
    img.save(out).map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let has = |name: &str| args.iter().any(|a| a == name);
    let words = strings::pick(&arg("--lang").unwrap_or_else(ui::win::locale));
    // Without a window, errors go to the standard error, not a message box.
    let windowless = has("--snapshot") || has("--install");
    let fail = |e: &str| {
        if windowless {
            eprintln!("{e}");
        } else {
            ui::win::error_box("CheatBreaker", e);
        }
    };

    let source = match find_source(words) {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    let (mut fonts, art) = match load_art(&*source) {
        Ok(v) => v,
        Err(e) => return fail(&format!("{} ({e})", words.err_damaged)),
    };

    if let Some(out) = arg("--snapshot") {
        let scale = arg("--scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let scene = arg("--scene").unwrap_or_else(|| "idle".into());
        let done = snapshot(Path::new(&out), &scene, scale, words, &mut fonts, &art);
        if let Err(e) = &done {
            eprintln!("{e}");
        }
        std::process::exit(i32::from(done.is_err()));
    }

    let layout = Layout::from_args(
        arg("--root").map(PathBuf::from),
        arg("--gameDir").map(PathBuf::from),
    );
    let game = Game::v1_7_10();
    let offline = has("--no-download");
    if has("--install") {
        let code = headless_install(&layout, &game, &*source, has("--repair"), offline);
        std::process::exit(code);
    }

    let event_loop = match EventLoop::<Msg>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => return fail(&e.to_string()),
    };
    let proxy = event_loop.create_proxy();
    let mut app = App::new(proxy, words, layout, game, source, fonts, art, offline);
    if let Err(e) = event_loop.run_app(&mut app) {
        fail(&e.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(words: &'static Words) -> State {
        State {
            words,
            phase: Phase::Idle,
            account: None,
            accounts: Vec::new(),
            summary: None,
            error: None,
            note: None,
            modal: Modal::None,
            close_on_launch: true,
            game_dir: PathBuf::new(),
            cpu_profile: CpuProfile::Auto,
            cpu: CpuInfo {
                name: String::new(),
                auto: CpuProfile::Default,
            },
            memory_mb: 2048,
            physical_mb: 8192,
        }
    }

    fn steve() -> Account {
        Account {
            uuid: "0".repeat(32),
            name: "Steve".into(),
            access_token: String::new(),
            expires_at: 0,
            refresh_token: String::new(),
        }
    }

    #[test]
    fn the_status_line_puts_errors_first_then_the_account_then_the_install() {
        let mut st = state(&strings::EN);
        let need = strings::EN.need_sign_in.to_string();
        assert_eq!(status(&st), (Tone::Warn, need));
        st.account = Some(steve());
        st.summary = Some(Summary {
            ready: false,
            download: 117_700_000,
        });
        let first = "The launcher will download up to 118 MB of Minecraft.".to_string();
        assert_eq!(status(&st), (Tone::Warn, first));
        st.summary = Some(Summary {
            ready: true,
            download: 0,
        });
        assert_eq!(status(&st).0, Tone::Good);
        st.note = Some("closed".into());
        assert_eq!(status(&st), (Tone::Plain, "closed".to_string()));
        st.error = Some("broken".into());
        assert_eq!(status(&st), (Tone::Bad, "broken".to_string()));
    }

    #[test]
    fn downloads_count_megabytes_the_users_way() {
        let b = Busy {
            repair: false,
            task: Task::Install(Stage::Objects),
            progress: Some((47_300_000, 112_400_000)),
        };
        assert_eq!(
            busy_text(&strings::PT, &b),
            "Baixando sons, músicas e idiomas…  47,3 de 112,4 MB"
        );
        assert_eq!(
            busy_text(&strings::EN, &b),
            "Downloading sounds, music and languages…  47.3 of 112.4 MB"
        );
    }

    #[test]
    fn sign_in_failures_are_said_in_the_users_words() {
        let w = &strings::PT;
        let offline = AuthError::Network {
            service: "login.live.com",
            reason: "timed out".into(),
        };
        assert_eq!(auth_error(w, &offline), w.signin_offline);
        let not_owned = AuthError::Refused(
            "This Microsoft account does not own Minecraft: Java Edition.".into(),
        );
        assert_eq!(auth_error(w, &not_owned), w.not_owned);
        let expired = AuthError::Refused("The code expired before the sign-in finished.".into());
        assert_eq!(auth_error(w, &expired), w.signin_expired);
        let other = AuthError::Refused("Signing in failed: HTTP 500".into());
        assert_eq!(auth_error(w, &other), "Signing in failed: HTTP 500");
    }

    #[test]
    fn the_settings_are_saved_without_losing_each_other() {
        let root =
            std::env::temp_dir().join(format!("cb-launcher-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Nothing saved yet: close on launch, Automatic.
        assert!(load_close_on_launch(&root));
        assert_eq!(load_cpu_profile(&root), CpuProfile::Auto);
        save_cpu_profile(&root, CpuProfile::AmdX3d);
        save_close_on_launch(&root, false);
        assert!(!load_close_on_launch(&root));
        assert_eq!(load_cpu_profile(&root), CpuProfile::AmdX3d);
        save_cpu_profile(&root, CpuProfile::Default);
        assert!(!load_close_on_launch(&root), "kept");
        assert_eq!(load_cpu_profile(&root), CpuProfile::Default);
        // An older launcher's file, and an unknown profile.
        std::fs::write(root.join(SETTINGS), r#"{"closeOnLaunch":false}"#).unwrap();
        assert_eq!(load_cpu_profile(&root), CpuProfile::Auto);
        std::fs::write(root.join(SETTINGS), r#"{"cpuProfile":"turbo","x":1}"#).unwrap();
        assert_eq!(load_cpu_profile(&root), CpuProfile::Auto);
        save_cpu_profile(&root, CpuProfile::IntelHybrid);
        assert_eq!(read_settings(&root)["x"], 1, "unknown keys kept");
        // Memory: a quarter until picked, then kept in this machine's range.
        assert_eq!(load_memory(&root, 16 * 1024), 4096);
        save_memory(&root, 6144);
        assert_eq!(load_memory(&root, 16 * 1024), 6144);
        assert_eq!(load_memory(&root, 8 * 1024), 6144);
        assert_eq!(load_memory(&root, 4 * 1024), 2048, "a smaller PC");
        assert_eq!(read_settings(&root)["x"], 1, "still kept");
        std::fs::write(root.join(SETTINGS), "not json").unwrap();
        assert!(load_close_on_launch(&root));
        assert_eq!(load_memory(&root, 16 * 1024), 4096);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_cpu_profile_has_its_words() {
        for w in [&strings::PT, &strings::EN] {
            let names: Vec<_> = CpuProfile::ALL
                .into_iter()
                .map(|p| cpu_profile_name(w, p))
                .collect();
            assert_eq!(names.len(), 4);
            assert!(names.iter().all(|n| !n.is_empty()));
            assert!(w.cpu_auto_hint.contains("{}") && w.cpu_detected.contains("{}"));
        }
        // The buttons are numbered in that order.
        assert_eq!(CpuProfile::ALL[1], CpuProfile::AmdX3d);
        assert_eq!(CpuProfile::ALL[2], CpuProfile::IntelHybrid);
    }

    #[test]
    fn the_last_thing_drawn_is_the_one_pointed_at() {
        let hits = [
            (Hit::Drag, Rect::new(0.0, 0.0, 100.0, 40.0)),
            (Hit::Close, Rect::new(60.0, 0.0, 40.0, 40.0)),
        ];
        assert_eq!(view::hit_at(&hits, 70.0, 10.0), Some(Hit::Close));
        assert_eq!(view::hit_at(&hits, 10.0, 10.0), Some(Hit::Drag));
        assert_eq!(view::hit_at(&hits, 10.0, 50.0), None);
    }
}
