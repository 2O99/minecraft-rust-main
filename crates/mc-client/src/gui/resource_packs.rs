//! CheatBreaker's resource pack manager (`GuiResourcePacks`, which
//! replaces vanilla's `GuiScreenResourcePacks`): available packs and pack
//! folders on the left, the selected packs (top = highest priority) on the
//! right, a search bar, and the pack tweak buttons.
//!
//! CheatBreaker's "Resource Pack Settings" (`GlobalSettings`, read from
//! `ctx.cb.global` whenever the screen handles an event, as Java reads
//! them where it uses them) shape it: "Wide Pack Menu" (both lists share
//! the screen's width), "Transparent background" (the container
//! background over a world; the Background button toggles it), the list
//! background colour, pack and folder icons, pack descriptions, folder
//! information, the search bar, the sort order and smooth scrolling.
//!
//! The packs are listed off the render thread: while the screen is open a
//! worker ([`PackWorker`]) lists `resourcepacks` (the metadata of
//! unchanged ZIPs comes from a cache), watches it once a second as
//! `ResourcePacksWatcher` does, and decodes the pack icons, which the
//! screen uploads a few at a time; until a pack's icon arrives it shows the
//! default one. The screen never waits on the disk.

use super::options_screens::{Clicked, Control, Controls};
use super::widgets::{TextField, View, dirt_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::cb::setting::{Settings, Value};
use crate::cb::{Cb, Owner, global};
use crate::resource_packs::{self, Entry, Folder, Repository};
use mc_render::{DrawList, Filter, TextureId};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const RESOURCE_PACKS: &str = "minecraft/textures/gui/resource_packs.png";
const FOLDER_ICON: &str = "minecraft/client/icons/folder.png";

const FOLDER_BUTTON: i32 = 0;
const DONE: i32 = 2;
const CLEAR_GLASS: i32 = 100;
const RED_STRING: i32 = 101;
const BACKGROUND: i32 = 102;

/// Both lists' slot height.
const SLOT_HEIGHT: i32 = 36;
/// The room the available list leaves for the search bar below it
/// (`searchForPacks` always leaves it).
const SEARCH_BAR_ROOM: i32 = 26;

/// `GuiScrollingList.scrollCache`: how far a smooth scroll moves on each
/// frame after a wheel notch (doubled, in the notch's direction).
const SCROLL_CACHE: [f64; 23] = [
    5.088448,
    4.809692672,
    3.4292885120000003,
    3.268147903999999,
    2.697228288,
    2.019487744,
    1.8882322560000002,
    1.6936698879999996,
    1.4352491520000008,
    1.2045501440000006,
    0.7097322879999997,
    0.5842770560000003,
    0.5043583360000001,
    0.37950342400000014,
    0.282300416,
    0.21170873600000029,
    0.09733600000000031,
    0.08991539199999998,
    0.06209913599999961,
    0.030371328000000197,
    0.01452678400000007,
    0.006229504000000219,
    0.0017279999999999518,
];

/// `StringUtils.stripControlCodes`: the text without its formatting codes
/// (`(?i)§[0-9A-FK-OR]`; any other `§` stays).
pub fn strip_codes(s: &str) -> String {
    let is_code =
        |n: &char| matches!(n.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r');
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '§' && it.peek().is_some_and(is_code) {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// What `ENTRY_COMPARATOR` and `FOLDER_COMPARATOR` compare: the name
/// stripped of codes and trimmed as `String.trim` does (every character up
/// to U+0020), as `String.compareToIgnoreCase` sees it: UTF-16 units, each
/// through `Character.toUpperCase` then `Character.toLowerCase`.
fn sort_key(name: &str) -> Vec<u16> {
    strip_codes(name)
        .trim_matches(|c: char| c <= ' ')
        .encode_utf16()
        .map(fold_case)
        .collect()
}

/// `Character.toLowerCase(Character.toUpperCase(unit))`. Java's mappings
/// are the one-character ones: a character whose full uppercase is longer
/// (ß → SS) has none and stays as it is; surrogates have no case.
fn fold_case(unit: u16) -> u16 {
    let Some(c) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    let mut up = c.to_uppercase();
    let upper = match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    };
    let lower = upper.to_lowercase().next().unwrap_or(upper);
    u16::try_from(u32::from(lower)).unwrap_or(unit)
}

/// "Sort Method" (`packSortMethod`), as `sortAvailableEntries` and
/// `sortPackFolders` read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortMethod {
    /// "A-Z": by name, ignoring case.
    AToZ,
    /// "Z-A": the same comparator, `reversed()`.
    ZToA,
    /// Any other value: the lists stay as they are.
    Unsorted,
}

impl SortMethod {
    fn from_setting(value: &str) -> Self {
        match value {
            "A-Z" => SortMethod::AToZ,
            "Z-A" => SortMethod::ZToA,
            _ => SortMethod::Unsorted,
        }
    }
}

/// `List.sort` with the name comparator or its `reversed()`. Both sorts
/// are stable, so names that compare equal keep their order from Z to A
/// too (it is not the A–Z order backwards).
fn sort_by_name<T>(list: &mut [T], method: SortMethod, name: fn(&T) -> &str) {
    match method {
        SortMethod::AToZ => list.sort_by_cached_key(|x| sort_key(name(x))),
        SortMethod::ZToA => list.sort_by_cached_key(|x| std::cmp::Reverse(sort_key(name(x)))),
        SortMethod::Unsorted => {}
    }
}

/// `sortAvailableEntries`.
fn sort_entries(list: &mut [Entry], method: SortMethod) {
    sort_by_name(list, method, |e| e.name.as_str());
}

/// `sortPackFolders`.
fn sort_folders(list: &mut [Folder], method: SortMethod) {
    sort_by_name(list, method, |f| f.name.as_str());
}

/// CheatBreaker's "Resource Pack Settings" (`GlobalSettings`), as this
/// screen reads them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PackSettings {
    /// "Wide Pack Menu" (`widePackMenu`).
    wide: bool,
    /// "Transparent background" (`transparentBackground`): over a world,
    /// the container background instead of the dirt.
    transparent_background: bool,
    /// "Show Pack Folder Information" (`packFolderInfo`): a folder's
    /// subfolder and pack counts.
    folder_info: bool,
    /// "Show Pack Folder Icons" (`packFolderIcons`).
    folder_icons: bool,
    /// "Show Pack Icons" (`packIcons`).
    pack_icons: bool,
    /// "Show Pack Descriptions" (`packDescriptions`).
    descriptions: bool,
    /// "Show Search Bar" (`packSearchBar`).
    search_bar: bool,
    /// "Sort Method" (`packSortMethod`).
    sort: SortMethod,
    /// "Smooth Scrolling" (`packSmoothScrolling`).
    smooth_scrolling: bool,
    /// "List Background color" (`packListBackgroundColor.getColorValue`).
    list_background: u32,
}

impl PackSettings {
    fn read(settings: &Settings) -> Self {
        PackSettings {
            wide: settings.bool(global::WIDE_PACK_MENU),
            transparent_background: settings.bool(global::TRANSPARENT_BACKGROUND),
            folder_info: settings.bool(global::PACK_FOLDER_INFO),
            folder_icons: settings.bool(global::PACK_FOLDER_ICONS),
            pack_icons: settings.bool(global::PACK_ICONS),
            descriptions: settings.bool(global::PACK_DESCRIPTIONS),
            search_bar: settings.bool(global::PACK_SEARCH_BAR),
            sort: SortMethod::from_setting(settings.str(global::PACK_SORT_METHOD)),
            smooth_scrolling: settings.bool(global::PACK_SMOOTH_SCROLLING),
            list_background: settings.color(global::PACK_LIST_BACKGROUND) as u32,
        }
    }

    /// `setAvailablePacks`' `searchBarHeight`: the room under the
    /// available list, a thin margin without the search bar.
    fn search_bar_room(&self) -> i32 {
        if self.search_bar { SEARCH_BAR_ROOM } else { 4 }
    }
}

/// Where `GuiResourcePacks` puts its parts on a `width`×`height` screen,
/// with or without "Wide Pack Menu". Rectangles are `[x, y, w, h]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    width: i32,
    height: i32,
    wide: bool,
}

impl Layout {
    /// The available list (`setAvailablePacks`, `searchForPacks`), `room`
    /// units higher than the bottom area.
    fn available(&self, room: i32) -> [i32; 4] {
        let (w, h) = (self.width, self.height);
        if self.wide {
            [10, 32, (w - 30) / 2, h - 80 - room]
        } else {
            [w / 2 - 204, 32, 200, h - 80 - room]
        }
    }

    /// Whether the wide menu is wide enough (`width / 2 > 338`) for a
    /// taller selected list and the Background button beside Red String.
    fn roomy(&self) -> bool {
        self.wide && self.width / 2 > 338
    }

    /// The selected list (`initGui`).
    fn selected(&self) -> [i32; 4] {
        let (w, h) = (self.width, self.height);
        let list_width = (w - 30) / 2;
        let list_height = h - 80 - 46;
        let x = if self.wide {
            w - list_width - 12
        } else {
            w / 2 + 4
        };
        let width = if self.wide { list_width + 2 } else { 200 };
        let extra = if self.roomy() { 20 } else { 0 };
        [x, 32, width, list_height + extra]
    }

    /// The Done button, under the selected list's left edge.
    fn done(&self) -> [i32; 4] {
        [self.selected()[0], self.height - 48, 200, 20]
    }

    /// The Background button: above the tweak buttons, or beside Red
    /// String when [`Layout::roomy`].
    fn background(&self) -> [i32; 4] {
        if self.roomy() {
            [self.width / 2 + 204, self.height - 71, 138, 20]
        } else {
            [self.width / 2 + 4, self.height - 91, 200, 20]
        }
    }

    /// The search bar.
    fn search(&self) -> [i32; 4] {
        let (w, h) = (self.width, self.height);
        if self.wide {
            [10, h - 70, (w - 30) / 2, 18]
        } else {
            [w / 2 - 204, h - 70, 200, 18]
        }
    }

    /// Where "Search..." is written in the empty search bar.
    fn search_hint_x(&self) -> i32 {
        if self.wide { 14 } else { self.width / 2 - 200 }
    }

    /// The centres of the texts over an empty available and selected
    /// list.
    fn empty_text_x(&self) -> (i32, i32) {
        let w = self.width;
        if self.wide {
            (w / 4, w / 2 + w / 4)
        } else {
            (w / 2 - 100, w / 2 + 100)
        }
    }
}

/// `GuiUtils.trimString`: drop ".zip", then cut to `width` with "...".
fn trim_string(ctx: &Ctx, text: &str, width: i32) -> String {
    let f = &ctx.fonts.vanilla;
    let text = text.strip_suffix(".zip").unwrap_or(text);
    if f.string_width(text) > width {
        format!(
            "{}...",
            f.trim_to_width(text, width - f.string_width("..."), false)
        )
    } else {
        text.to_string()
    }
}

/// `GuiScrollingList`: the scroll state and geometry of one list.
#[derive(Debug, Clone)]
struct ScrollList {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    list_width: i32,
    slot_height: i32,
    title: String,
    selected_index: Option<usize>,
    initial_click_y: f32,
    scroll_factor: f32,
    scroll: f32,
    hovering: bool,
    last_click_time: i64,
    /// `scrollIndex`: the smooth scroll's next step in [`SCROLL_CACHE`].
    scroll_index: Option<usize>,
    /// `scrollDirection`: 1 down, -1 up.
    scroll_direction: i32,
}

impl ScrollList {
    fn new([x, y, width, height]: [i32; 4], slot_height: i32, title: String) -> Self {
        ScrollList {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
            list_width: width,
            slot_height,
            title,
            selected_index: None,
            initial_click_y: -2.0,
            scroll_factor: 1.0,
            scroll: 0.0,
            hovering: false,
            last_click_time: 0,
            scroll_index: None,
            scroll_direction: 0,
        }
    }

    fn content_height(&self, size: usize) -> i32 {
        size as i32 * self.slot_height
    }

    fn slot_right(&self) -> i32 {
        self.left + self.list_width - 6 - 1
    }

    /// The input half of `draw`: a press on a slot, a drag, or the scroll
    /// bar while button 0 is `down` (`Mouse.isButtonDown(0)`); otherwise a
    /// step of the smooth scroll. `now` is `System.currentTimeMillis`.
    /// Returns the clicked slot and whether it was a double click.
    fn input(
        &mut self,
        down: bool,
        now: i64,
        size: usize,
        mx: i32,
        my: i32,
        pressed: bool,
    ) -> Option<(usize, bool)> {
        self.hovering = self.left <= mx
            && mx <= self.left + self.list_width
            && self.top <= my
            && my <= self.bottom;
        let bar_right = self.left + self.list_width;
        let bar_left = bar_right - 6;
        let view = self.bottom - self.top;
        let mut clicked = None;
        if down || pressed {
            if self.initial_click_y == -1.0 || pressed {
                if self.hovering {
                    let rel = my - self.top + self.scroll as i32 - 4;
                    let idx = rel / self.slot_height;
                    if rel >= 0 && (idx as usize) < size && mx <= self.slot_right() {
                        let i = idx as usize;
                        let double =
                            self.selected_index == Some(i) && now - self.last_click_time < 500;
                        clicked = Some((i, double));
                        self.selected_index = if self.selected_index == Some(i) {
                            None
                        } else {
                            Some(i)
                        };
                        self.last_click_time = now;
                    }
                    if bar_left <= mx && mx <= bar_right {
                        self.scroll_factor = -1.0;
                        let height = (self.content_height(size) - view - 4).max(1);
                        let thumb = (((view * view) as f32
                            / self.content_height(size).max(1) as f32)
                            as i32)
                            .max(32)
                            .min(view - 8);
                        self.scroll_factor /= (view - thumb) as f32 / height as f32;
                    } else {
                        self.scroll_factor = 1.0;
                    }
                    self.initial_click_y = my as f32;
                } else {
                    self.initial_click_y = -2.0;
                }
            } else if self.initial_click_y >= 0.0 {
                self.scroll -= (my as f32 - self.initial_click_y) * self.scroll_factor;
                self.initial_click_y = my as f32;
            }
        } else {
            self.smooth_step();
            self.initial_click_y = -1.0;
        }
        self.apply_limits(size);
        clicked
    }

    /// One frame of a smooth scroll: `scrollCache[scrollIndex]`, doubled,
    /// in the wheel's direction (added as a double, kept as a float).
    fn smooth_step(&mut self) {
        if let Some(i) = self.scroll_index {
            self.scroll = (f64::from(self.scroll)
                + SCROLL_CACHE[i] * f64::from(self.scroll_direction) * 2.0)
                as f32;
            self.scroll_index = (i + 1 < SCROLL_CACHE.len()).then_some(i + 1);
        }
    }

    fn apply_limits(&mut self, size: usize) {
        let mut h = self.content_height(size) - (self.bottom - self.top - 4);
        if h < 0 {
            h /= 2;
        }
        if self.scroll > h as f32 {
            self.scroll = h as f32;
        }
        if self.scroll < 0.0 {
            self.scroll = 0.0;
        }
    }

    /// `handleMouseInput`: a wheel notch over the list scrolls half a
    /// slot, or with "Smooth Scrolling" (re)starts the smooth scroll that
    /// the next frames step through.
    fn wheel(&mut self, delta: f32, smooth: bool) {
        if self.hovering && delta != 0.0 {
            let d = if delta > 0.0 { -1 } else { 1 };
            if smooth {
                self.scroll_direction = d;
                self.scroll_index = Some(0);
            } else {
                self.scroll += (d * self.slot_height / 2) as f32;
            }
        }
    }

    /// Slot tops, for drawing.
    fn slot_top(&self, i: usize) -> i32 {
        self.top + 2 - self.scroll as i32 + i as i32 * self.slot_height
    }

    fn hovered(&self, i: usize, mx: i32, my: i32) -> bool {
        let t = self.slot_top(i);
        self.left <= mx
            && mx < self.slot_right()
            && t - 2 <= my
            && my < t + self.slot_height - 4 + 2
    }

    /// The frame of the list after the slots: scroll bar and shadows.
    fn draw_frame(&self, l: &mut DrawList, size: usize) {
        let bar_right = self.left + self.list_width;
        let bar_left = bar_right - 6;
        let view = self.bottom - self.top;
        let extra = self.content_height(size) - view - 4;
        if extra > 0 {
            let h = (view * view / self.content_height(size))
                .max(32)
                .min(view - 8);
            let t = (self.scroll as i32 * (view - h) / extra + self.top).max(self.top);
            l.rect(
                bar_left as f32,
                t as f32,
                bar_right as f32,
                (t + h) as f32,
                0xFFC0_C0C0,
            );
        }
        let (x1, x2) = (self.left as f32, bar_right as f32);
        l.gradient_rect(
            x1,
            self.top as f32,
            x2,
            (self.top + 5) as f32,
            0xFF00_0000,
            0,
        );
        l.gradient_rect(
            x1,
            (self.bottom - 5) as f32,
            x2,
            self.bottom as f32,
            0,
            0xFF00_0000,
        );
    }

    /// `startMCScaledScissorBox(left, top + 1, right, bottom)`.
    fn scissor(&self, scale: u32) -> [u32; 4] {
        let s = scale as i32;
        [
            (self.left * s).max(0) as u32,
            ((self.top + 1) * s).max(0) as u32,
            ((self.right - self.left) * s).max(0) as u32,
            ((self.bottom - self.top - 1) * s).max(0) as u32,
        ]
    }
}

/// `GuiResourcePacksSelected.Action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Up,
    Down,
    Back,
}

/// What the left list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Showing {
    /// The top level: packs, then pack folders.
    Main,
    /// A pack folder, by index path from the top-level folders.
    Folder(Vec<usize>),
    /// Search results (no folders).
    Search,
}

/// The Background button's text for "Transparent background".
fn background_label(transparent: bool) -> String {
    format!(
        "Background: {}",
        if transparent { "TRANSPARENT" } else { "NORMAL" }
    )
}

/// A pack icon decoded by the worker, ready to upload.
struct DecodedIcon {
    file: PathBuf,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// What the worker sends the screen.
enum WorkerMsg {
    /// The packs, the first time and whenever the folder changed.
    Repository(Repository),
    Icon(DecodedIcon),
}

/// The thread that lists the packs, watches the folder and decodes the
/// icons while the screen is open. Dropping it stops the thread (at once
/// while it waits, after the icon at hand while it decodes).
struct PackWorker {
    rx: mpsc::Receiver<WorkerMsg>,
    _stop: mpsc::Sender<()>,
}

/// The largest icon kept: the list draws them 32 units wide (64 pixels at
/// GUI scale 2), so a bigger `pack.png` is scaled down (nearest, as it is
/// drawn) to save its texture memory and upload.
const MAX_ICON: u32 = 256;

/// Time the screen spends uploading icons in one frame.
const ICON_UPLOAD_BUDGET: Duration = Duration::from_millis(2);

impl PackWorker {
    fn spawn(dir: PathBuf, names: Vec<String>) -> Option<PackWorker> {
        let (tx, rx) = mpsc::channel();
        let (stop, stopped) = mpsc::channel();
        std::thread::Builder::new()
            .name("resource-pack-list".into())
            .spawn(move || Self::run(&dir, &names, &tx, &stopped))
            .map_err(|e| tracing::warn!("could not start the resource pack list: {e}"))
            .ok()?;
        Some(PackWorker { rx, _stop: stop })
    }

    fn run(
        dir: &std::path::Path,
        names: &[String],
        tx: &mpsc::Sender<WorkerMsg>,
        stopped: &mpsc::Receiver<()>,
    ) {
        let open = || matches!(stopped.try_recv(), Err(mpsc::TryRecvError::Empty));
        let mut last = None;
        // The packs (by `toString`) whose icons were sent.
        let mut sent: HashSet<String> = HashSet::new();
        loop {
            let now = resource_packs::fingerprint(dir);
            if last.as_ref() != Some(&now) {
                let repo = resource_packs::scan_all(dir, names);
                let icons: Vec<_> = repo
                    .entries()
                    .filter(|e| !sent.contains(e.key()))
                    .filter_map(|e| Some((e.file.clone(), e.key().to_string(), e.icon.clone()?)))
                    .collect();
                if tx.send(WorkerMsg::Repository(repo)).is_err() {
                    return;
                }
                for (file, key, png) in icons {
                    if !open() {
                        return;
                    }
                    sent.insert(key);
                    if let Some(icon) = decode_icon(file, &png)
                        && tx.send(WorkerMsg::Icon(icon)).is_err()
                    {
                        return;
                    }
                }
                last = Some(now);
            }
            // ResourcePacksWatcher: once a second.
            match stopped.recv_timeout(Duration::from_secs(1)) {
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                _ => return,
            }
        }
    }
}

/// `new DynamicTexture(ImageIO.read(pack.png))`'s pixels, no bigger than
/// [`MAX_ICON`].
fn decode_icon(file: PathBuf, png: &[u8]) -> Option<DecodedIcon> {
    let mut img = image::load_from_memory(png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    if w > MAX_ICON || h > MAX_ICON {
        let k = MAX_ICON as f32 / w.max(h) as f32;
        let (nw, nh) = (
            ((w as f32 * k) as u32).max(1),
            ((h as f32 * k) as u32).max(1),
        );
        img = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Nearest);
    }
    let (width, height) = img.dimensions();
    (width > 0 && height > 0).then(|| DecodedIcon {
        file,
        width,
        height,
        rgba: img.into_raw(),
    })
}

/// `GuiResourcePacks`.
pub struct ResourcePacksScreen {
    view: View,
    /// The "Resource Pack Settings", read again for every event.
    pack_settings: PackSettings,
    /// `packsRepo.getRepositoryEntriesAll`.
    all: Vec<Entry>,
    initial_selected: Vec<Entry>,
    selected: Vec<Entry>,
    available: Vec<Entry>,
    searched: Vec<Entry>,
    folders: Vec<Folder>,
    showing: Showing,
    /// `activePackFolder`: the folder `availableEntries` comes from.
    base_folder: Option<Vec<usize>>,
    available_list: ScrollList,
    selected_list: ScrollList,
    move_action: Move,
    search: TextField,
    controls: Controls,
    pending_click: Option<(i32, i32)>,
    icons: HashMap<std::path::PathBuf, TextureId>,
    default_icon: Option<TextureId>,
    /// Whether `default_icon` was created here (not a cached texture).
    default_icon_owned: bool,
    /// Lists the packs, watches the folder and decodes icons.
    worker: Option<PackWorker>,
    /// Icons decoded and not yet uploaded.
    pending_icons: VecDeque<DecodedIcon>,
    /// The worker's first listing has arrived (the selection is known).
    loaded: bool,
    initialised: bool,
}

impl ResourcePacksScreen {
    /// The constructor. The selected packs (reversed, top first) and the
    /// repository come from the worker it starts.
    pub fn new(ctx: &Ctx) -> Self {
        let dir = resource_packs::packs_dir(ctx.game_dir);
        if !dir.is_dir() {
            let _ = std::fs::create_dir_all(&dir);
        }
        ResourcePacksScreen {
            view: View::default(),
            pack_settings: PackSettings::read(&ctx.cb.global),
            all: Vec::new(),
            initial_selected: Vec::new(),
            selected: Vec::new(),
            available: Vec::new(),
            searched: Vec::new(),
            folders: Vec::new(),
            showing: Showing::Main,
            base_folder: None,
            available_list: ScrollList::new([0; 4], SLOT_HEIGHT, String::new()),
            selected_list: ScrollList::new([0; 4], SLOT_HEIGHT, String::new()),
            move_action: Move::Back,
            search: TextField::new(0, 0, 0, 0),
            controls: Controls::default(),
            pending_click: None,
            icons: HashMap::new(),
            default_icon: None,
            default_icon_owned: false,
            worker: PackWorker::spawn(dir, ctx.settings.resource_packs.clone()),
            pending_icons: VecDeque::new(),
            loaded: false,
            initialised: false,
        }
    }

    /// Take what the worker sent: the latest listing, and icons to upload.
    fn poll_worker(&mut self, ctx: &Ctx) {
        let Some(w) = &self.worker else {
            return;
        };
        let mut latest = None;
        while let Ok(msg) = w.rx.try_recv() {
            match msg {
                WorkerMsg::Repository(r) => latest = Some(r),
                WorkerMsg::Icon(i) => self.pending_icons.push_back(i),
            }
        }
        if let Some(repo) = latest {
            self.apply_repository(ctx, repo);
        }
    }

    /// A listing from the worker. The first gives the selection as the
    /// constructor read it; later ones are `ResourcePacksWatcher`'s:
    /// `packsRepo.updateRepositoryEntriesAll`, `refreshPackFolders` and
    /// `setAvailablePacks(null)`, the selection kept.
    fn apply_repository(&mut self, ctx: &Ctx, repo: Repository) {
        self.read_settings(ctx);
        let first = !self.loaded;
        if first {
            let mut selected = repo.selected;
            selected.reverse();
            self.initial_selected = selected.clone();
            self.selected = selected;
            self.loaded = true;
        }
        self.all = repo.all;
        self.folders = repo.folders;
        sort_folders(&mut self.folders, self.pack_settings.sort);
        if first && self.is_searching() {
            // Typed before the packs arrived: search them now.
            let q = self.search.text.to_lowercase();
            self.search_for(&q);
        } else {
            self.set_available(None);
        }
    }

    /// Upload decoded icons for up to [`ICON_UPLOAD_BUDGET`] of this frame
    /// (one at least), replacing an older version's.
    fn upload_icons(&mut self, ctx: &mut Ctx) {
        let start = Instant::now();
        while let Some(icon) = self.pending_icons.pop_front() {
            let gpu = &mut ctx.gpu;
            let t = gpu.gui.create_texture(
                gpu.device,
                gpu.queue,
                icon.width,
                icon.height,
                &icon.rgba,
                Filter::Nearest,
            );
            if let Some(old) = self.icons.insert(icon.file, t)
                && Some(old) != self.default_icon
            {
                ctx.gpu.gui.delete(old);
            }
            if start.elapsed() >= ICON_UPLOAD_BUDGET {
                break;
            }
        }
    }

    /// Read the "Resource Pack Settings" again.
    fn read_settings(&mut self, ctx: &Ctx) {
        self.pack_settings = PackSettings::read(&ctx.cb.global);
    }

    fn layout(&self) -> Layout {
        Layout {
            width: self.view.width,
            height: self.view.height,
            wide: self.pack_settings.wide,
        }
    }

    fn folder_at(&self, path: &[usize]) -> Option<&Folder> {
        let mut f = self.folders.get(*path.first()?)?;
        for i in &path[1..] {
            f = f.folders.get(*i)?;
        }
        Some(f)
    }

    fn folder_at_mut(&mut self, path: &[usize]) -> Option<&mut Folder> {
        let mut f = self.folders.get_mut(*path.first()?)?;
        for i in &path[1..] {
            f = f.folders.get_mut(*i)?;
        }
        Some(f)
    }

    /// The left list's packs and folders.
    fn shown(&self) -> (&[Entry], &[Folder]) {
        match &self.showing {
            Showing::Main => (&self.available, &self.folders),
            Showing::Folder(p) => self
                .folder_at(p)
                .map_or((&[][..], &[][..]), |f| (&f.entries[..], &f.folders[..])),
            Showing::Search => (&self.searched, &[]),
        }
    }

    fn shown_entries_mut(&mut self) -> Option<&mut Vec<Entry>> {
        match self.showing.clone() {
            Showing::Main => Some(&mut self.available),
            Showing::Folder(p) => self.folder_at_mut(&p).map(|f| &mut f.entries),
            Showing::Search => Some(&mut self.searched),
        }
    }

    fn list_size(&self) -> usize {
        let (e, f) = self.shown();
        e.len() + f.len()
    }

    /// `setAvailablePacks`: the list leaves room for the search bar only
    /// with "Show Search Bar", which also decides whether the top level
    /// shows the bar.
    fn set_available(&mut self, folder: Option<Vec<usize>>) {
        let s = self.pack_settings;
        self.base_folder = folder.clone();
        match folder {
            None => {
                self.search.visible = s.search_bar;
                self.available = self
                    .all
                    .iter()
                    .filter(|e| !self.selected.contains(e))
                    .cloned()
                    .collect();
                sort_entries(&mut self.available, s.sort);
                self.showing = Showing::Main;
            }
            Some(p) => {
                if let Some(f) = self.folder_at_mut(&p) {
                    sort_entries(&mut f.entries, s.sort);
                }
                self.showing = Showing::Folder(p);
            }
        }
        self.available_list = ScrollList::new(
            self.layout().available(s.search_bar_room()),
            SLOT_HEIGHT,
            self.available_list.title.clone(),
        );
    }

    /// `addSelectedEntry`.
    fn add_selected(&mut self, e: &Entry) -> bool {
        if self.selected.contains(e) {
            return false;
        }
        self.selected.insert(0, e.clone());
        true
    }

    /// `addSearchedPack`: no two results with the same name.
    fn add_searched(&mut self, e: &Entry) {
        if !self.searched.iter().any(|s| s.name == e.name) {
            self.searched.push(e.clone());
            sort_entries(&mut self.searched, self.pack_settings.sort);
        }
    }

    fn is_searching(&self) -> bool {
        !self.search.text.is_empty()
    }

    /// `searchForPacks`.
    fn search_for(&mut self, query: &str) {
        if query.is_empty() {
            self.set_available(None);
            return;
        }
        self.searched.clear();
        let matches = |e: &Entry| {
            strip_codes(&e.name).to_lowercase().contains(query)
                || strip_codes(&e.description).to_lowercase().contains(query)
        };
        let base: &[Entry] = match &self.base_folder {
            None => &self.available,
            Some(p) => self.folder_at(p).map_or(&[][..], |f| &f.entries[..]),
        };
        let found: Vec<Entry> = base.iter().filter(|e| matches(e)).cloned().collect();
        let in_folders: Vec<Entry> = self
            .folders
            .iter()
            .flat_map(|f| f.all_entries())
            .filter(|e| matches(e))
            .cloned()
            .collect();
        for e in found.iter().chain(&in_folders) {
            self.add_searched(e);
        }
        self.showing = Showing::Search;
        self.available_list = ScrollList::new(
            self.layout().available(SEARCH_BAR_ROOM),
            SLOT_HEIGHT,
            self.available_list.title.clone(),
        );
        sort_entries(&mut self.searched, self.pack_settings.sort);
    }

    /// `GuiResourcePacksAvailable.onClick`.
    fn click_available(&mut self, i: usize) {
        let (entries, folders) = self.shown();
        let nf = folders.len();
        if i < nf && self.showing != Showing::Search {
            // onClickResourcePackDirectory(folder, back = index 0).
            let next = match &self.showing {
                Showing::Folder(p) if i == 0 => {
                    let name = &folders[0].name;
                    if name == "Back to Main Folder" || p.len() <= 1 {
                        None
                    } else {
                        Some(p[..p.len() - 1].to_vec())
                    }
                }
                Showing::Folder(p) => Some([&p[..], &[i]].concat()),
                _ => Some(vec![i]),
            };
            self.set_available(next);
        } else if self.showing == Showing::Search || i >= nf {
            let idx = if self.showing == Showing::Search {
                i
            } else {
                i - nf
            };
            let Some(e) = entries.get(idx).cloned() else {
                return;
            };
            if self.add_selected(&e)
                && let Some(list) = self.shown_entries_mut()
            {
                list.retain(|x| x != &e);
            }
        }
    }

    /// `GuiResourcePacksSelected.onClick`.
    fn click_selected(&mut self, i: usize) {
        if i >= self.selected.len() {
            return;
        }
        match self.move_action {
            Move::Up if i >= 1 => self.selected.swap(i, i - 1),
            Move::Down if i + 1 < self.selected.len() => self.selected.swap(i, i + 1),
            Move::Up | Move::Down => {}
            Move::Back => {
                let e = self.selected.remove(i);
                self.refresh_entry(&e);
            }
        }
    }

    /// `refreshEntry`: put a deselected pack back where it lives.
    fn refresh_entry(&mut self, e: &Entry) {
        let parent = e.file.parent().map(|p| p.to_path_buf());
        let in_root = self.all.contains(e);
        let sort = self.pack_settings.sort;
        if in_root {
            if self.is_searching() {
                self.add_searched(e);
            } else if !self.available.contains(e) && self.base_folder.is_none() {
                self.available.push(e.clone());
                sort_entries(&mut self.available, sort);
            }
            return;
        }
        let Some(dir_name) = parent
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
        else {
            return;
        };
        let searching = self.is_searching();
        let mut add_search = false;
        fn walk(
            f: &mut Folder,
            dir: &str,
            e: &Entry,
            searching: bool,
            sort: SortMethod,
            add_search: &mut bool,
        ) {
            if f.name == dir {
                if searching {
                    *add_search |= f.entries.contains(e);
                } else {
                    if !f.entries.contains(e) {
                        f.entries.push(e.clone());
                    }
                    sort_entries(&mut f.entries, sort);
                }
            } else {
                for sub in &mut f.folders {
                    walk(sub, dir, e, searching, sort, add_search);
                }
            }
        }
        for f in &mut self.folders {
            walk(f, &dir_name, e, searching, sort, &mut add_search);
        }
        if add_search {
            self.add_searched(e);
        }
    }

    /// The pack's icon once the worker decoded it and it was uploaded;
    /// the default pack's until then, and for a pack without one.
    fn icon(&mut self, ctx: &mut Ctx, e: &Entry) -> TextureId {
        match self.icons.get(&e.file) {
            Some(t) => *t,
            None => self.default_icon(ctx),
        }
    }

    /// `DefaultResourcePack.getPackImage`: the jar's `pack.png`.
    fn default_icon(&mut self, ctx: &mut Ctx) -> TextureId {
        if let Some(t) = self.default_icon {
            return t;
        }
        let img = ctx
            .assets
            .read_default("../pack.png")
            .ok()
            .and_then(|b| image::load_from_memory(&b).ok())
            .map(|i| i.to_rgba8());
        let t = match img {
            Some(img) => {
                self.default_icon_owned = true;
                let gpu = &mut ctx.gpu;
                gpu.gui.create_texture(
                    gpu.device,
                    gpu.queue,
                    img.width(),
                    img.height(),
                    img.as_raw(),
                    Filter::Nearest,
                )
            }
            None => ctx.texture("minecraft/textures/misc/unknown_pack.png"),
        };
        self.default_icon = Some(t);
        t
    }

    /// `GuiResourcePacksList.drawSlot` for a pack: the icon with "Show
    /// Pack Icons" (the text moves to the slot's edge without it), the
    /// name, and two lines of description with "Show Pack Descriptions".
    fn draw_entry(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        e: &Entry,
        left: i32,
        top: i32,
        list_width: i32,
    ) {
        let s = self.pack_settings;
        if s.pack_icons {
            let icon = self.icon(ctx, e);
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.bind(icon);
            l.textured_sized(
                (left + 2) as f32,
                (top + 1) as f32,
                0.0,
                0.0,
                32.0,
                32.0,
                32.0,
                32.0,
            );
            l.bind(TextureId::WHITE);
        }
        let x = (left + if s.pack_icons { 36 } else { 2 }) as f32;
        let f = &ctx.fonts.vanilla;
        let name = trim_string(ctx, &e.name, list_width - 46);
        f.draw_with_shadow(l, &name, x, (top + 2) as f32, 0xFFFFFF);
        if !s.descriptions {
            return;
        }
        let lines = f.wrap(&e.description, list_width - 46);
        for (i, line) in lines.iter().enumerate().take(2) {
            let text = if i == 1 && lines.len() > 2 {
                trim_string(ctx, line, list_width - 46)
            } else {
                line.clone()
            };
            f.draw_with_shadow(l, &text, x, (top + 13 + 10 * i as i32) as f32, 0xAAAAAA);
        }
    }

    /// `drawResourcePackDirectory`: the folder icon with "Show Pack Folder
    /// Icons" (the text moves to the slot's edge without it), the name,
    /// and with "Show Pack Folder Information" its subfolder and pack
    /// counts.
    fn draw_folder(
        l: &mut DrawList,
        ctx: &mut Ctx,
        folder: &Folder,
        left: i32,
        top: i32,
        list_width: i32,
        s: PackSettings,
    ) {
        if s.folder_icons {
            let icon = ctx.texture(FOLDER_ICON);
            l.set_color(1.0, 1.0, 1.0, 1.0);
            l.bind(icon);
            l.textured_sized(
                (left + 2) as f32,
                (top + 3) as f32,
                0.0,
                0.0,
                32.0,
                32.0,
                32.0,
                32.0,
            );
            l.bind(TextureId::WHITE);
        }
        let x = (left + if s.folder_icons { 36 } else { 2 }) as f32;
        let name = trim_string(ctx, &folder.name, list_width - 46);
        let f = &ctx.fonts.vanilla;
        f.draw_with_shadow(l, &name, x, (top + 2) as f32, 0xFFFFFF);
        let subs = folder.folders.len() as i32 - 1;
        if subs != -1 && s.folder_info {
            let mut y = (top + 13) as f32;
            if subs != 0 {
                let t = format!(
                    "{subs} {}",
                    if subs == 1 { "Subfolder" } else { "Subfolders" }
                );
                f.draw_with_shadow(l, &trim_string(ctx, &t, list_width - 46), x, y, 0xAAAAAA);
                y += 10.0;
            }
            let n = folder.entries.len();
            if n != 0 {
                let t = format!("{n} {}", if n == 1 { "Pack" } else { "Packs" });
                f.draw_with_shadow(l, &trim_string(ctx, &t, list_width - 46), x, y, 0xAAAAAA);
            }
        }
    }

    /// The Clear Glass and Red String buttons' texts, from Pack Tweaks'
    /// "Clear Glass" (as the profile spells it) and "Colored String".
    fn tweak_labels(cb: &Cb) -> [(i32, String); 2] {
        [
            (CLEAR_GLASS, format!("Clear Glass: {}", cb.clear_glass())),
            (
                RED_STRING,
                format!(
                    "Red String: {}",
                    if cb.colored_string() { "ON" } else { "OFF" }
                ),
            ),
        ]
    }

    fn set_label(&mut self, id: i32, text: String) {
        if let Some(c) = self.controls.0.iter_mut().find(|c| c.id() == id) {
            c.button_mut().text = text;
        }
    }

    fn action(&mut self, ctx: &mut Ctx, id: i32) -> Action {
        match id {
            FOLDER_BUTTON => {
                super::shaders::open_folder(&resource_packs::packs_dir(ctx.game_dir));
                Action::None
            }
            DONE => {
                if self.initial_selected != self.selected {
                    ctx.settings.resource_packs =
                        self.selected.iter().rev().map(|e| e.name.clone()).collect();
                    Action::ApplyResourcePacks
                } else {
                    Action::Back
                }
            }
            CLEAR_GLASS | RED_STRING => {
                // Pack Tweaks' settings, in the profile (on the default
                // profile the change starts a new one). The chunks are
                // meshed again (`loadRenderers`) once the mesher sees a new
                // Clear Glass.
                if id == CLEAR_GLASS {
                    ctx.cb.cycle_clear_glass();
                } else {
                    ctx.cb.toggle_colored_string();
                }
                for (bid, text) in Self::tweak_labels(ctx.cb) {
                    self.set_label(bid, text);
                }
                Action::None
            }
            BACKGROUND => {
                // `transparentBackground.setValue(!transparentBackground)`:
                // global.cfg keeps it, and on the default profile the
                // change starts a new profile, as every `setValue` does.
                let transparent = !ctx.cb.global.bool(global::TRANSPARENT_BACKGROUND);
                self.set_label(BACKGROUND, background_label(transparent));
                if let Some(i) = ctx.cb.global.index(global::TRANSPARENT_BACKGROUND) {
                    ctx.cb.set_value(Owner::Global, i, Value::Bool(transparent));
                }
                self.pack_settings.transparent_background = transparent;
                Action::None
            }
            _ => Action::None,
        }
    }
}

impl Screen for ResourcePacksScreen {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        self.read_settings(ctx);
        let layout = self.layout();
        let (w, h) = (self.view.width, self.view.height);
        self.available_list.title = ctx.tr("resourcePack.available.title");
        let folder = match &self.showing {
            Showing::Folder(p) => Some(p.clone()),
            _ => None,
        };
        if !self.initialised || !matches!(self.showing, Showing::Search) {
            self.set_available(folder);
        } else {
            // The search results stay (with the text, below): lay their
            // list out for this size as `searchForPacks` does.
            self.available_list = ScrollList::new(
                layout.available(SEARCH_BAR_ROOM),
                SLOT_HEIGHT,
                self.available_list.title.clone(),
            );
        }
        self.initialised = true;
        self.selected_list = ScrollList::new(
            layout.selected(),
            SLOT_HEIGHT,
            ctx.tr("resourcePack.selected.title"),
        );
        let [glass, string] = Self::tweak_labels(ctx.cb);
        let [dx, dy, dw, dh] = layout.done();
        let [bx, by, bw, bh] = layout.background();
        self.controls = Controls(vec![
            Control::button(
                FOLDER_BUTTON,
                w / 2 - 154,
                h - 48,
                150,
                20,
                ctx.tr("resourcePack.openFolder"),
            ),
            Control::button(DONE, dx, dy, dw, dh, ctx.tr("gui.done")),
            Control::button(glass.0, w / 2 + 4, h - 71, 114, 20, glass.1),
            Control::button(string.0, w / 2 + 118, h - 71, 86, 20, string.1),
            Control::button(
                BACKGROUND,
                bx,
                by,
                bw,
                bh,
                background_label(self.pack_settings.transparent_background),
            ),
        ]);
        let text = std::mem::take(&mut self.search.text);
        let [sx, sy, sw, sh] = layout.search();
        self.search = TextField::new(sx, sy, sw, sh);
        self.search.set_text(&text);
        // `activePackFolder == null && packSearchBar`.
        self.search.visible =
            !matches!(self.showing, Showing::Folder(_)) && self.pack_settings.search_bar;
    }

    /// `updateScreen`: the search cursor, and what the worker (the folder
    /// watcher) found.
    fn tick(&mut self, ctx: &mut Ctx) {
        self.search.tick();
        self.poll_worker(ctx);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        self.poll_worker(ctx);
        self.upload_icons(ctx);
        self.read_settings(ctx);
        let s = self.pack_settings;
        let layout = self.layout();
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        if ctx.in_world && s.transparent_background {
            super::widgets::default_background(&mut l, ctx, w, h);
        } else {
            dirt_background(&mut l, ctx, w, h, 0);
        }
        let pressed = self.pending_click.take().is_some();
        let scale = self.view.scale();

        // The available list.
        let size = self.list_size();
        let al = self.available_list.clone();
        l.rect(
            al.left as f32,
            al.top as f32,
            al.right as f32,
            al.bottom as f32,
            s.list_background,
        );
        let clicked = self
            .available_list
            .input(ctx.mouse_down[0], ctx.now, size, mx, my, pressed);
        let al = self.available_list.clone();
        l.set_scissor(Some(al.scissor(scale)));
        let nf = if self.showing == Showing::Search {
            0
        } else {
            self.shown().1.len()
        };
        for i in 0..size {
            let top = al.slot_top(i);
            if al.hovered(i, mx, my) {
                l.rect(
                    al.left as f32,
                    (top - 1) as f32,
                    (al.slot_right() + 1) as f32,
                    (top + 32 + 3) as f32,
                    0x80C0_C0C0,
                );
            }
            if i < nf {
                let folder = self.shown().1[i].clone();
                Self::draw_folder(&mut l, ctx, &folder, al.left, top, al.list_width, s);
            } else if let Some(e) = self.shown().0.get(i - nf).cloned() {
                self.draw_entry(&mut l, ctx, &e, al.left, top, al.list_width);
            }
        }
        l.set_scissor(None);
        al.draw_frame(&mut l, size);
        if let Some((i, _)) = clicked {
            self.click_available(i);
        }

        // The selected list.
        let n = self.selected.len();
        let sl = self.selected_list.clone();
        l.rect(
            sl.left as f32,
            sl.top as f32,
            sl.right as f32,
            sl.bottom as f32,
            s.list_background,
        );
        let clicked = self
            .selected_list
            .input(ctx.mouse_down[0], ctx.now, n, mx, my, pressed);
        let sl = self.selected_list.clone();
        l.set_scissor(Some(sl.scissor(scale)));
        let arrows = ctx.texture(RESOURCE_PACKS);
        for i in 0..n {
            let top = sl.slot_top(i);
            let right = sl.slot_right();
            let hovered = sl.hovered(i, mx, my);
            if hovered {
                l.rect(
                    sl.left as f32,
                    (top - 1) as f32,
                    (right + 1) as f32,
                    (top + 32 + 3) as f32,
                    0x80C0_C0C0,
                );
            }
            let e = self.selected[i].clone();
            self.draw_entry(&mut l, ctx, &e, sl.left, top, sl.list_width);
            if !hovered {
                continue;
            }
            // The move arrows and the action a click will take.
            let mut blit = |u: f32, v: f32| {
                l.set_color(1.0, 1.0, 1.0, 1.0);
                l.bind(arrows);
                l.textured_sized(
                    (right - 40) as f32,
                    top as f32,
                    u,
                    v,
                    32.0,
                    32.0,
                    256.0,
                    256.0,
                );
                l.bind(TextureId::WHITE);
            };
            if right - 40 <= mx && mx < right {
                if top <= my && my < top + 32 / 2 - 2 {
                    if i == 0 {
                        if self.move_action == Move::Down {
                            self.move_action = Move::Back;
                        }
                    } else {
                        self.move_action = Move::Up;
                        blit(96.0, 32.0);
                    }
                    if i != n - 1 {
                        blit(64.0, 0.0);
                    }
                } else {
                    if i != 0 {
                        blit(96.0, 0.0);
                    }
                    if i == n - 1 {
                        if self.move_action == Move::Up {
                            self.move_action = Move::Back;
                        }
                    } else {
                        self.move_action = Move::Down;
                        blit(64.0, 32.0);
                    }
                }
            } else {
                self.move_action = Move::Back;
                if i != 0 {
                    blit(96.0, 0.0);
                }
                if i != n - 1 {
                    blit(64.0, 0.0);
                }
            }
        }
        l.set_scissor(None);
        sl.draw_frame(&mut l, n);
        if let Some((i, _)) = clicked {
            self.click_selected(i);
        }

        let f = &ctx.fonts.vanilla;
        let (available_x, selected_x) = layout.empty_text_x();
        // `availablePacks.entries.isEmpty()`: the packs, not the folders.
        if self.shown().0.is_empty() {
            let text = if self.is_searching() && self.searched.is_empty() {
                "No resource packs found."
            } else {
                ""
            };
            f.draw_centered(&mut l, &format!("§7§o{text}"), available_x, 60, 0xFFFFFF);
        }
        if self.selected.is_empty() {
            f.draw_centered(
                &mut l,
                "§7§oSelect resource packs.",
                selected_x,
                60,
                0xFFFFFF,
            );
        }
        let sl = &self.selected_list;
        f.draw_centered(
            &mut l,
            &sl.title,
            sl.left + sl.list_width / 2,
            sl.top - 14,
            0xFFFFFF,
        );
        let al = &self.available_list;
        f.draw_centered(
            &mut l,
            &al.title,
            al.left + al.list_width / 2,
            al.top - 14,
            0xFFFFFF,
        );
        f.draw_centered(
            &mut l,
            &ctx.tr("resourcePack.folderInfo"),
            w / 2 - 77,
            h - 26,
            8_421_504,
        );
        self.controls.draw(&mut l, ctx, mx, my);
        self.search.draw(&mut l, &ctx.fonts.vanilla);
        if self.search.visible && !self.search.focused && self.search.text.is_empty() {
            ctx.fonts.vanilla.draw_with_shadow(
                &mut l,
                "§7§oSearch...",
                layout.search_hint_x() as f32,
                (h - 65) as f32,
                0xFFFFFF,
            );
        }
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if button == 0 {
            if let Some(Clicked::Button(id)) = self.controls.click(ctx, mx, my, 1) {
                return self.action(ctx, id);
            }
            self.pending_click = Some((mx, my));
        }
        if self.search.visible {
            self.search.mouse_clicked(&ctx.fonts.vanilla, mx, my);
        }
        Action::None
    }

    /// `handleMouseInput`: the wheel, for the list under the mouse.
    fn mouse_scrolled(&mut self, ctx: &mut Ctx, delta: f32) {
        self.read_settings(ctx);
        let smooth = self.pack_settings.smooth_scrolling;
        self.available_list.wheel(delta, smooth);
        self.selected_list.wheel(delta, smooth);
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        if key == Key::Escape {
            return Action::CloseAll;
        }
        if self.search.key(ctx, key, ch) {
            self.read_settings(ctx);
            let q = self.search.text.to_lowercase();
            self.search_for(&q);
        }
        Action::None
    }

    fn removed(&mut self, ctx: &mut Ctx) {
        // Stops the worker; icons it decoded go unused.
        self.worker = None;
        self.pending_icons.clear();
        for (_, t) in self.icons.drain() {
            if Some(t) != self.default_icon {
                ctx.gpu.gui.delete(t);
            }
        }
        if let Some(t) = self.default_icon.take()
            && self.default_icon_owned
        {
            ctx.gpu.gui.delete(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 200, 10, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn big_icons_are_scaled_down_and_bad_ones_skipped() {
        let i = decode_icon("a".into(), &png(64, 64)).unwrap();
        assert_eq!((i.width, i.height, i.rgba.len()), (64, 64, 64 * 64 * 4));
        let i = decode_icon("b".into(), &png(1024, 512)).unwrap();
        assert_eq!((i.width, i.height), (256, 128));
        assert!(decode_icon("c".into(), b"not a png").is_none());
    }

    /// The worker lists the packs off the screen's thread, sends their
    /// icons one by one, lists again when the folder changes, and stops
    /// when dropped.
    #[test]
    fn the_worker_lists_watches_and_stops() {
        use crate::zip::tests::make_zip;
        let gd = std::env::temp_dir().join(format!("mc-pack-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&gd);
        let dir = resource_packs::packs_dir(&gd);
        std::fs::create_dir_all(dir.join("Folder")).unwrap();
        let icon = png(16, 16);
        let pack = |with_icon: bool| {
            let mut files: Vec<(&str, &[u8])> =
                vec![("pack.mcmeta", br#"{"pack":{"description":"x"}}"#)];
            if with_icon {
                files.push(("pack.png", &icon));
            }
            make_zip(&files)
        };
        for i in 0..30 {
            std::fs::write(dir.join(format!("p{i:02}.zip")), pack(i % 3 != 0)).unwrap();
        }
        std::fs::write(dir.join("Folder/inner.zip"), pack(true)).unwrap();
        let names = vec!["inner.zip".to_string(), "p01.zip".to_string()];
        let w = PackWorker::spawn(dir.clone(), names).unwrap();
        let recv = || w.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let WorkerMsg::Repository(repo) = recv() else {
            panic!("the listing comes first");
        };
        assert_eq!(repo.all.len(), 30);
        assert_eq!(repo.folders[0].entries[0].name, "inner.zip");
        let selected: Vec<_> = repo.selected.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(selected, ["inner.zip", "p01.zip"]);
        // 20 top-level packs and the folder's have icons, in list order.
        let mut icons = Vec::new();
        for _ in 0..21 {
            match recv() {
                WorkerMsg::Icon(i) => icons.push(i.file),
                WorkerMsg::Repository(_) => panic!("no change yet"),
            }
        }
        assert_eq!(icons[0], dir.join("p01.zip"));
        assert_eq!(icons[20], dir.join("Folder/inner.zip"));

        // A new pack: listed again within the watcher's second, and only
        // its icon is sent.
        std::fs::write(dir.join("new.zip"), pack(true)).unwrap();
        let WorkerMsg::Repository(repo) = recv() else {
            panic!("a new listing");
        };
        assert_eq!(repo.all.len(), 31);
        let WorkerMsg::Icon(i) = recv() else {
            panic!("the new icon");
        };
        assert_eq!(i.file, dir.join("new.zip"));
        assert!(w.rx.recv_timeout(Duration::from_millis(1500)).is_err());

        // Dropping the stop side ends the thread: its sender goes away.
        let PackWorker { rx, _stop } = w;
        drop(_stop);
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => assert!(Instant::now() < end, "the worker did not stop"),
            }
        }
        let _ = std::fs::remove_dir_all(&gd);
    }

    fn folders(names: &[&str]) -> Vec<Folder> {
        names
            .iter()
            .map(|n| Folder {
                name: n.to_string(),
                entries: Vec::new(),
                folders: Vec::new(),
            })
            .collect()
    }

    fn names(list: &[Folder]) -> Vec<&str> {
        list.iter().map(|f| f.name.as_str()).collect()
    }

    #[test]
    fn codes_are_stripped_and_names_sort_ignoring_case() {
        assert_eq!(strip_codes("§aGreen §lBold"), "Green Bold");
        // Only real codes go; any other `§` stays.
        assert_eq!(strip_codes("§x§Ka§"), "§xa§");
        assert!(sort_key(" §cbeta") > sort_key("Alpha"));
        assert_eq!(sort_key("ABC"), sort_key("abc"));
        // `String.trim` drops control characters as well as spaces.
        assert_eq!(sort_key("\u{1}abc\t"), sort_key("abc"));
        // `Character.toUpperCase('ß')` is 'ß' (no "SS"), above 's'.
        assert!(sort_key("ss") < sort_key("ß"));
        // UTF-16 units: a surrogate pair sorts before U+E000 and up.
        assert!(sort_key("\u{1F525}") < sort_key("\u{FF21}"));
    }

    #[test]
    fn sort_method_orders_both_ways_and_keeps_ties_in_order() {
        let input = ["beta", "Alpha", "§cGamma", "alpha", "Beta"];
        let mut list = folders(&input);
        sort_folders(&mut list, SortMethod::from_setting("A-Z"));
        assert_eq!(names(&list), ["Alpha", "alpha", "beta", "Beta", "§cGamma"]);
        // `ENTRY_COMPARATOR.reversed()` with a stable sort: equal names
        // keep their order, so this is not the A–Z list backwards.
        let mut list = folders(&input);
        sort_folders(&mut list, SortMethod::from_setting("Z-A"));
        assert_eq!(names(&list), ["§cGamma", "beta", "Beta", "Alpha", "alpha"]);
        let mut list = folders(&input);
        sort_folders(&mut list, SortMethod::from_setting("Newest"));
        assert_eq!(names(&list), input);
    }

    #[test]
    fn settings_are_read_from_the_global_settings() {
        let mut g = global::settings();
        let s = PackSettings::read(&g);
        assert!(!s.wide && !s.transparent_background && !s.smooth_scrolling);
        assert!(s.folder_info && s.folder_icons && s.pack_icons);
        assert!(s.descriptions && s.search_bar);
        assert_eq!(s.sort, SortMethod::AToZ);
        assert_eq!(s.list_background, 0x8000_0000);
        assert_eq!(s.search_bar_room(), 26);
        g.get_mut(global::PACK_SEARCH_BAR).value = false.into();
        g.get_mut(global::PACK_SORT_METHOD).value = "Z-A".into();
        g.get_mut(global::PACK_LIST_BACKGROUND).value = Value::Int(0x4020_3040);
        let s = PackSettings::read(&g);
        assert_eq!(s.search_bar_room(), 4);
        assert_eq!(s.sort, SortMethod::ZToA);
        assert_eq!(s.list_background, 0x4020_3040);
        assert_eq!(background_label(true), "Background: TRANSPARENT");
        assert_eq!(background_label(false), "Background: NORMAL");
    }

    #[test]
    fn narrow_layout() {
        // 854×480 at GUI scale 2.
        let l = Layout {
            width: 427,
            height: 240,
            wide: false,
        };
        assert_eq!(l.available(26), [9, 32, 200, 134]);
        assert_eq!(l.available(4), [9, 32, 200, 156]);
        assert_eq!(l.selected(), [217, 32, 200, 114]);
        assert_eq!(l.done(), [217, 192, 200, 20]);
        assert_eq!(l.background(), [217, 149, 200, 20]);
        assert_eq!(l.search(), [9, 170, 200, 18]);
        assert_eq!(l.search_hint_x(), 13);
        assert_eq!(l.empty_text_x(), (113, 313));
        let l = Layout {
            width: 960,
            height: 540,
            wide: false,
        };
        assert_eq!(l.selected(), [484, 32, 200, 414]);
        assert_eq!(l.background(), [484, 449, 200, 20]);
    }

    #[test]
    fn wide_layout() {
        // Half the width is not over 338: the narrow Background button and
        // selected list height.
        let l = Layout {
            width: 427,
            height: 240,
            wide: true,
        };
        assert_eq!(l.available(26), [10, 32, 198, 134]);
        assert_eq!(l.selected(), [217, 32, 200, 114]);
        assert_eq!(l.done(), [217, 192, 200, 20]);
        assert_eq!(l.background(), [217, 149, 200, 20]);
        assert_eq!(l.search(), [10, 170, 198, 18]);
        assert_eq!(l.search_hint_x(), 14);
        assert_eq!(l.empty_text_x(), (106, 319));
        // 1920×1080 at GUI scale 2: the selected list grows by 20 and the
        // Background button sits beside Red String.
        let l = Layout {
            width: 960,
            height: 540,
            wide: true,
        };
        assert_eq!(l.available(26), [10, 32, 465, 434]);
        assert_eq!(l.available(4), [10, 32, 465, 456]);
        assert_eq!(l.selected(), [483, 32, 467, 434]);
        assert_eq!(l.done(), [483, 492, 200, 20]);
        assert_eq!(l.background(), [684, 469, 138, 20]);
        assert_eq!(l.search(), [10, 470, 465, 18]);
        assert_eq!(l.search_hint_x(), 14);
        assert_eq!(l.empty_text_x(), (240, 720));
    }

    #[test]
    fn wheel_scrolls_half_a_slot_or_smoothly() {
        // 20 slots (720 units) in a 100-unit list, the mouse over it.
        let size = 20;
        let frame = |list: &mut ScrollList| list.input(false, 0, size, 50, 80, false);
        let mut list = ScrollList::new([0, 32, 200, 100], SLOT_HEIGHT, String::new());
        frame(&mut list);
        assert!(list.hovering);
        list.wheel(-1.0, false);
        assert_eq!(list.scroll, 18.0);
        list.wheel(1.0, false);
        assert_eq!(list.scroll, 0.0);

        // A notch down: nothing moves until the next frame, then one cache
        // step (doubled) a frame, 23 frames in all.
        list.wheel(-1.0, true);
        assert_eq!(list.scroll, 0.0);
        let mut expected = 0.0f32;
        for step in SCROLL_CACHE {
            frame(&mut list);
            expected = (f64::from(expected) + step * 2.0) as f32;
            assert_eq!(list.scroll, expected);
        }
        assert!((list.scroll - 61.016_16).abs() < 1e-3);
        assert_eq!(list.scroll_index, None);
        frame(&mut list);
        assert_eq!(list.scroll, expected);

        // A held button pauses it; up past the top stops at 0.
        list.scroll = 10.0;
        list.wheel(1.0, true);
        list.input(true, 0, size, 300, 80, false);
        assert_eq!((list.scroll, list.scroll_index), (10.0, Some(0)));
        frame(&mut list);
        assert_eq!((list.scroll, list.scroll_index), (0.0, Some(1)));

        // Not over the list: the wheel does nothing.
        list.input(false, 0, size, 300, 80, false);
        list.scroll_index = None;
        list.wheel(-1.0, true);
        list.wheel(-1.0, false);
        assert_eq!((list.scroll, list.scroll_index), (0.0, None));
    }
}
