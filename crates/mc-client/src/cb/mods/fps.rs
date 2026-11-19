//! `ModuleFPS`: `Minecraft.debugFPS`, and with "Show Minimum FPS" the
//! lowest rate of the last second (OptiFine's `Config.getFpsMin` over
//! `Minecraft.frameTimer`).

use super::simple::{self, Exclusion, Java, Kind, View};
use crate::cb::module::Module;
use crate::cb::setting::{Level, Setting, Settings};
use std::any::Any;
use std::cell::{Cell, RefCell};

pub const SHOW_MINIMUM_FPS: &str = "Show Minimum FPS";

/// `FrameTimer`'s ring size.
const FRAMES: usize = 240;

/// `net.minecraft.util.FrameTimer`: the nanoseconds of the last 240
/// frames.
#[derive(Debug, Clone)]
pub struct FrameTimer {
    frames: [i64; FRAMES],
    last_index: usize,
    counter: usize,
    index: usize,
}

impl Default for FrameTimer {
    fn default() -> Self {
        FrameTimer {
            frames: [0; FRAMES],
            last_index: 0,
            counter: 0,
            index: 0,
        }
    }
}

impl FrameTimer {
    /// `addFrame`.
    pub fn add_frame(&mut self, running_time: i64) {
        self.frames[self.index] = running_time;
        self.index += 1;
        if self.index == FRAMES {
            self.index = 0;
        }
        if self.counter < FRAMES {
            self.last_index = 0;
            self.counter += 1;
        } else {
            self.last_index = (self.index + 1) % FRAMES;
        }
    }

    /// `Config.getFpsMin`'s count once `Minecraft.debug` changed: the
    /// slowest frame of the last second (walking back from the newest, at
    /// least as slow as `debug_fps` makes a frame), as a rate. `last` is
    /// the answer when no frame was added since the oldest.
    pub fn fps_min(&self, debug_fps: i32, last: i32) -> i32 {
        let (i, j) = (self.index, self.last_index);
        if i == j {
            return last;
        }
        let k = debug_fps.max(1);
        let mut slowest = (1.0 / k as f64 * 1.0e9) as i64;
        let mut total = 0i64;
        let back = |k: usize| (k + FRAMES - 1) % FRAMES;
        let mut k1 = back(i);
        while k1 != j && (total as f64) < 1.0e9 {
            let frame = self.frames[k1];
            if frame > slowest {
                slowest = frame;
            }
            total += frame;
            k1 = back(k1);
        }
        (1.0 / (slowest as f64 / 1.0e9)) as i32
    }
}

thread_local! {
    /// `Minecraft.frameTimer`.
    static TIMER: RefCell<FrameTimer> = RefCell::new(FrameTimer::default());
    /// When the last frame ended (`Minecraft.startNanoTime`).
    static LAST_FRAME: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    /// How many times `Minecraft.debug` was rebuilt, and the count
    /// `Config.getFpsMin` last answered at (`mcDebugLast`) with its answer
    /// (`fpsMinLast`).
    static DEBUG: Cell<u64> = const { Cell::new(0) };
    static FPS_MIN: Cell<(Option<u64>, i32)> = const { Cell::new((None, 0)) };
}

/// `frameTimer.addFrame(k - startNanoTime)` after a frame is drawn.
pub fn frame_rendered() {
    let now = std::time::Instant::now();
    let last = LAST_FRAME.with(|c| c.replace(Some(now)));
    if let Some(last) = last {
        let ns = now.duration_since(last).as_nanos() as i64;
        TIMER.with(|t| t.borrow_mut().add_frame(ns));
    }
}

/// `Minecraft.debug` was rebuilt with a new `debugFPS`.
pub fn debug_updated() {
    DEBUG.with(|c| c.set(c.get() + 1));
}

/// `Config.getFpsMin`: worked out again only once `Minecraft.debug`
/// changed.
pub fn fps_min(debug_fps: u32) -> i32 {
    let debug = DEBUG.with(|c| c.get());
    let (seen, last) = FPS_MIN.with(|c| c.get());
    if seen == Some(debug) {
        return last;
    }
    let min = TIMER.with(|t| t.borrow().fps_min(debug_fps as i32, last));
    FPS_MIN.with(|c| c.set((Some(debug), min)));
    min
}

/// The FPS mod's own state: none.
pub struct Fps;

impl Fps {
    /// `getPreviewString`.
    fn text(s: &Settings, v: &View<'_>) -> String {
        let fps = v.info.fps;
        if s.bool(SHOW_MINIMUM_FPS) {
            format!("{fps}/{}", fps_min(fps))
        } else {
            fps.to_string()
        }
    }
}

impl Kind for Fps {
    fn extra_settings(&self, m: &mut Module) {
        m.push(Setting::new(SHOW_MINIMUM_FPS, false).level(Level::Simple));
    }

    fn exclusion(&self) -> Exclusion {
        Exclusion {
            min: 0,
            def: 1000,
            max: 3000,
        }
    }

    fn value(&mut self, s: &Settings, v: &View<'_>) -> Java<Option<String>> {
        if simple::excluded(s, v.info.fps as i32) {
            return Ok(None);
        }
        Ok(Some(Fps::text(s, v)))
    }

    fn label(&mut self, _s: &Settings, _v: &View<'_>) -> Java<String> {
        Ok("FPS".into())
    }

    fn preview_string(&mut self, s: &Settings, v: &View<'_>) -> String {
        Fps::text(s, v)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// `new ModuleFPS()`.
pub fn module() -> Module {
    let mut m = simple::module_with_preview(super::FPS, "[144 FPS]", Fps);
    m.description = "Displays your frames per second.";
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cb::hud::HudInfo;
    use crate::cb::mods::simple::tests::{base_names, names, view};
    use crate::cb::setting::Value;

    #[test]
    fn settings_match_the_java_constructor() {
        let m = module();
        assert_eq!(names(&m), base_names(&[SHOW_MINIMUM_FPS], &[], &[]));
        let s = &m.settings;
        assert_eq!(s.get(SHOW_MINIMUM_FPS).value, Value::Bool(false));
        assert_eq!(s.get(SHOW_MINIMUM_FPS).level, Some(Level::Simple));
        assert_eq!(s.get(simple::HIDDEN_VALUE).value, Value::Int(1000));
        assert_eq!(
            (
                s.get(simple::HIDDEN_VALUE).min.clone(),
                s.get(simple::HIDDEN_VALUE).max.clone()
            ),
            (Some(Value::Int(0)), Some(Value::Int(3000)))
        );
        assert!(s.bool(simple::SHOW_BACKGROUND));
        assert_eq!(m.description, "Displays your frames per second.");
        assert_eq!(
            m.preview,
            crate::cb::module::Preview::Label {
                text: "[144 FPS]".into(),
                size: 1.5
            }
        );
    }

    #[test]
    fn value_and_exclusion() {
        let mut m = module();
        let info = HudInfo {
            fps: 144,
            ..Default::default()
        };
        let v = view(&info);
        let mut fps = Fps;
        assert_eq!(fps.value(&m.settings, &v), Ok(Some("144".into())));
        m.settings.get_mut(simple::HIDE_VALUE).value = "Below".into();
        assert_eq!(fps.value(&m.settings, &v), Ok(None), "144 < 1000");
        m.settings.get_mut(simple::HIDE_VALUE).value = "Above".into();
        assert_eq!(fps.value(&m.settings, &v), Ok(Some("144".into())));
        assert_eq!(fps.preview_string(&m.settings, &v), "144");
    }

    #[test]
    fn frame_timer_minimum() {
        let mut t = FrameTimer::default();
        assert_eq!(t.fps_min(60, 7), 7, "no frame yet");
        // 100 frames of 10 ms and one of 25 ms: the slowest is 40 fps.
        for _ in 0..100 {
            t.add_frame(10_000_000);
        }
        t.add_frame(25_000_000);
        assert_eq!(t.fps_min(100, 0), 40);
        // Frames faster than debugFPS says count as 1/debugFPS.
        let mut t = FrameTimer::default();
        for _ in 0..10 {
            t.add_frame(1_000_000);
        }
        assert_eq!(t.fps_min(50, 0), 50);
        assert_eq!(t.fps_min(0, 0), 1, "debugFPS 0 counts as 1");
        // Only the last second counts: a slow frame more than a second
        // back is not seen.
        let mut t = FrameTimer::default();
        t.add_frame(10_000_000);
        t.add_frame(500_000_000);
        for _ in 0..120 {
            t.add_frame(10_000_000);
        }
        assert_eq!(t.fps_min(100, 0), 100, "10 ms × 100 reaches 1 s first");
        let mut t = FrameTimer::default();
        t.add_frame(10_000_000);
        t.add_frame(500_000_000);
        for _ in 0..50 {
            t.add_frame(10_000_000);
        }
        assert_eq!(t.fps_min(100, 0), 2);
        // Until the ring is full the oldest slot (lastIndex 0) is never
        // read.
        let mut t = FrameTimer::default();
        t.add_frame(500_000_000);
        t.add_frame(10_000_000);
        assert_eq!(t.fps_min(100, 0), 100);
        // A full ring: lastIndex follows index.
        let mut t = FrameTimer::default();
        for _ in 0..FRAMES + 5 {
            t.add_frame(20_000_000);
        }
        assert_eq!((t.index, t.last_index), (5, 6));
        assert_eq!(t.fps_min(50, 0), 50);
    }

    #[test]
    fn fps_min_waits_for_the_debug_string() {
        TIMER.with(|t| *t.borrow_mut() = FrameTimer::default());
        DEBUG.with(|c| c.set(0));
        FPS_MIN.with(|c| c.set((None, 0)));
        TIMER.with(|t| t.borrow_mut().add_frame(50_000_000));
        TIMER.with(|t| t.borrow_mut().add_frame(50_000_000));
        let first = fps_min(60);
        assert_eq!(first, 20);
        // A slower frame is not seen until Minecraft.debug changes.
        TIMER.with(|t| t.borrow_mut().add_frame(100_000_000));
        assert_eq!(fps_min(60), 20);
        debug_updated();
        assert_eq!(fps_min(60), 10);
    }
}
