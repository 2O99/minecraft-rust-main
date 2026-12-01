//! Development timing, not part of the game: with the `MCRS_PROFILE`
//! environment variable set, where each second's frames went is printed to
//! stdout (vanilla's counterpart is the profiler behind the F3 pie chart,
//! `Minecraft.mcProfiler`, which is not ported).
//!
//! Spans are recorded from any thread through atomics, so the chunk
//! workers can report their own time.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What a recorded stretch of time was spent on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// A whole frame: the ticks due, the drawing and the present.
    Frame,
    /// One `runTick`.
    Tick,
    /// `ChunkStream::update`: reads, generated chunks arriving, population,
    /// unloading.
    Stream,
    /// Population of newly loaded chunks (inside `Stream`).
    Populate,
    /// Chunks read from the save (inside `Stream`).
    Read,
    /// Chunks written to the save (inside `Stream`).
    Save,
    /// Snapshotting dirty chunks for the mesh workers, on the game thread.
    MeshQueue,
    /// Building one chunk's mesh (on a worker).
    Mesh,
    /// Uploading finished meshes to the GPU.
    Upload,
    /// The world pass: scene building and command encoding.
    World,
    /// Building the world's scene (inside `World`): entities, particles,
    /// the sky and the block overlays as triangles.
    Scene,
    /// The HUD and the open screen.
    Gui,
    /// Handing the frame's commands to the GPU.
    Submit,
    /// Presenting the frame.
    Present,
    /// Waiting for the next image to draw into.
    Acquire,
    /// Waiting for the GPU to finish the frames before the last
    /// (`Renderer::wait_for_gpu`).
    Gpu,
    /// Between one frame and the next: the window's messages handled by
    /// the event loop.
    Pump,
    /// The game's handling of one window or device event (inside `Pump`).
    Input,
    /// One message off the window's queue other than the mouse's, handed
    /// to the window (Windows; inside `Pump`).
    Message,
    /// One `WM_INPUT`: a raw report of the mouse or keyboard (Windows).
    RawInput,
    /// One `WM_MOUSEMOVE` (Windows).
    MouseMove,
    /// Putting the grabbed cursor back in the middle (`SetCursorPos`).
    Recentre,
}

const SPANS: usize = 22;

const NAMES: [&str; SPANS] = [
    "frame",
    "tick",
    "stream",
    "populate",
    "read",
    "save",
    "meshq",
    "mesh",
    "upload",
    "world",
    "scene",
    "gui",
    "submit",
    "present",
    "acquire",
    "gpu",
    "pump",
    "input",
    "msg",
    "wm_input",
    "wm_mousemove",
    "recentre",
];

static ON: AtomicBool = AtomicBool::new(false);

#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
static SUM_US: [AtomicU64; SPANS] = [ZERO; SPANS];
static MAX_US: [AtomicU64; SPANS] = [ZERO; SPANS];
static COUNT: [AtomicU64; SPANS] = [ZERO; SPANS];

/// Read `MCRS_PROFILE` once at start-up.
pub fn init() {
    ON.store(
        std::env::var_os("MCRS_PROFILE").is_some(),
        Ordering::Relaxed,
    );
}

/// Whether timings are being collected.
pub fn enabled() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Add `d` to `span`.
pub fn record(span: Span, d: Duration) {
    if !enabled() {
        return;
    }
    let i = span as usize;
    let us = d.as_micros().min(u64::MAX as u128) as u64;
    SUM_US[i].fetch_add(us, Ordering::Relaxed);
    MAX_US[i].fetch_max(us, Ordering::Relaxed);
    COUNT[i].fetch_add(1, Ordering::Relaxed);
}

/// A running span, recorded when dropped.
pub struct Timer {
    span: Span,
    started: Instant,
}

impl Drop for Timer {
    fn drop(&mut self) {
        record(self.span, self.started.elapsed());
    }
}

/// Time `span` until the returned guard is dropped (`None` when off).
pub fn start(span: Span) -> Option<Timer> {
    enabled().then(|| Timer {
        span,
        started: Instant::now(),
    })
}

static NOTES: std::sync::Mutex<Option<std::collections::HashMap<String, u64>>> =
    std::sync::Mutex::new(None);

/// Count one occurrence of `what` (the most frequent are printed with the
/// next report).
pub fn note(what: impl FnOnce() -> String) {
    if !enabled() {
        return;
    }
    if let Ok(mut n) = NOTES.lock() {
        *n.get_or_insert_with(Default::default)
            .entry(what())
            .or_default() += 1;
    }
}

/// Once at least a second has passed since `*last`, print the totals and
/// start over. `extra` is appended to the line.
pub fn report(last: &mut Instant, extra: &str) {
    if !enabled() {
        return;
    }
    let secs = last.elapsed().as_secs_f64();
    if secs < 1.0 {
        return;
    }
    *last = Instant::now();
    if let Some(notes) = NOTES.lock().ok().and_then(|mut n| n.take()) {
        let mut v: Vec<(String, u64)> = notes.into_iter().collect();
        v.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
        let top: Vec<String> = v.iter().take(12).map(|(k, n)| format!("{k}={n}")).collect();
        println!("notes: {}", top.join(" "));
    }
    let mut line = String::new();
    let frames = COUNT[Span::Frame as usize].load(Ordering::Relaxed);
    line.push_str(&format!("prof: {:.0} fps", frames as f64 / secs));
    for i in 0..SPANS {
        let n = COUNT[i].swap(0, Ordering::Relaxed);
        let sum = SUM_US[i].swap(0, Ordering::Relaxed);
        let max = MAX_US[i].swap(0, Ordering::Relaxed);
        if n == 0 {
            continue;
        }
        line.push_str(&format!(
            " | {} {}x avg {:.2} max {:.2} ({:.0}ms/s)",
            NAMES[i],
            n,
            sum as f64 / n as f64 / 1000.0,
            max as f64 / 1000.0,
            sum as f64 / 1000.0 / secs
        ));
    }
    if !extra.is_empty() {
        line.push_str(" | ");
        line.push_str(extra);
    }
    println!("{line}");
}
