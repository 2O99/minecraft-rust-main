//! CheatBreaker's time-based animations (`ui/fading`).
//!
//! The Java classes read `System.currentTimeMillis()` themselves; here the
//! caller passes the current time in milliseconds, which keeps the
//! animations deterministic under test. The state machine (start, loop,
//! hover in/out, finished) is that of `AbstractFade`.

/// The easing curve (`FloatFade` and its subclasses).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    /// `FloatFade`: linear 0 → 1.
    Linear,
    /// `MinMaxFade`: ease in-out quadratic.
    MinMax,
    /// `CosineFade`: (cos((2t − 1)π) + 1) / 2, i.e. 0 → 1 → 0.
    Cosine,
    /// `ExponentialFade`: t(2 − t), ease-out quadratic.
    Exponential,
}

/// `AbstractFade`.
#[derive(Debug, Clone)]
pub struct Fade {
    curve: Curve,
    time: i64,
    duration: i64,
    running: bool,
    amount: f32,
    paused_at: i64,
    /// The value reported once the animation has finished (`color`).
    end_value: f32,
    loop_animation: bool,
    run_time: i32,
    run_length: i32,
    offset: i64,
    hovered: bool,
}

impl Fade {
    fn with(curve: Curve, duration: i64, end_value: f32) -> Self {
        Fade {
            curve,
            time: 0,
            duration: duration.max(1),
            running: true,
            amount: 0.0,
            paused_at: 0,
            end_value,
            loop_animation: false,
            run_time: 1,
            run_length: 1,
            offset: 0,
            hovered: false,
        }
    }

    /// `new FloatFade(duration)`.
    pub fn linear(duration: i64) -> Self {
        Self::with(Curve::Linear, duration, 1.0)
    }

    /// `new MinMaxFade(duration)`.
    pub fn min_max(duration: i64) -> Self {
        Self::with(Curve::MinMax, duration, 1.0)
    }

    /// `new CosineFade(duration)`: finishes at 0.
    pub fn cosine(duration: i64) -> Self {
        Self::with(Curve::Cosine, duration, 0.0)
    }

    /// `new ExponentialFade(duration)`.
    pub fn exponential(duration: i64) -> Self {
        Self::with(Curve::Exponential, duration, 1.0)
    }

    fn time_left(&self, now: i64) -> i64 {
        self.time + self.duration - self.offset - now
    }

    fn raw(&self, now: i64) -> f32 {
        (self.duration - self.time_left(now)) as f32 / self.duration as f32
    }

    /// `getValue` of the concrete fade.
    fn value(&self, now: i64) -> f32 {
        let f = self.raw(now);
        match self.curve {
            Curve::Linear => f,
            Curve::MinMax => {
                if (f as f64) < 0.255_813_947_814_809_5 * 1.954_545_497_894_287 {
                    2.0 * f * f
                } else {
                    -1.0 + (4.0 - 2.0 * f) * f
                }
            }
            Curve::Cosine => {
                let g = f * 2.0 - 1.0;
                (((g as f64) * std::f64::consts::PI).cos() + 1.0) as f32 / 2.0
            }
            Curve::Exponential => (f * (2.0 - f)).powf(1.0),
        }
    }

    pub fn start(&mut self, now: i64) {
        self.time = now;
        self.running = true;
        self.offset = 0;
    }

    /// `startAnimationFromStartOrEnd`: resume from progress `f`.
    pub fn start_from(&mut self, now: i64, f: f32) {
        self.time = now;
        self.offset = if f == 0.0 {
            0
        } else {
            (self.duration as f32 * (1.0 - f)) as i64
        };
        self.running = true;
    }

    /// `loopAnimation`.
    pub fn set_looping(&mut self) {
        self.loop_animation = true;
    }

    /// `isTimeNotAtZero`: has the animation ever been started?
    pub fn started(&self) -> bool {
        self.time != 0
    }

    /// `isOver`.
    pub fn is_over(&self, now: i64) -> bool {
        self.time_left(now) <= 0 && self.running
    }

    /// `isZeroOrLess` (misnamed in Java): started and still in progress.
    pub fn in_progress(&self, now: i64) -> bool {
        self.time != 0 && self.time_left(now) > 0
    }

    pub fn reset(&mut self) {
        self.time = 0;
        self.run_time = 1;
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered
    }

    fn finalized(&self, now: i64) -> f32 {
        if self.time == 0 {
            0.0
        } else if self.time_left(now) <= 0 {
            1.0
        } else {
            self.value(now)
        }
    }

    /// `inOutFade`: animates towards 1 while `hovering`, back to 0 after.
    pub fn in_out(&mut self, now: i64, hovering: bool) -> f32 {
        if hovering && !self.hovered {
            self.hovered = true;
            let f = self.finalized(now);
            self.start_from(now, f);
        } else if self.hovered && !hovering {
            self.hovered = false;
            let f = self.finalized(now);
            self.start_from(now, f);
        }
        if self.time == 0 {
            return 0.0;
        }
        let f = self.finalized(now);
        if self.hovered { f } else { 1.0 - f }
    }

    /// `getFadeAmount`.
    pub fn amount(&mut self, now: i64) -> f32 {
        if self.time == 0 {
            return 0.0;
        }
        if self.is_over(now) {
            if self.loop_animation || (self.run_length >= 1 && self.run_time < self.run_length) {
                self.start(now);
                self.run_time += 1;
            }
            return self.end_value;
        }
        if self.running {
            self.value(now)
        } else {
            self.amount
        }
    }

    /// Pause, remembering the progress.
    pub fn pause(&mut self, now: i64) {
        self.running = false;
        self.amount = self.value(now);
        self.paused_at = now - self.time;
    }

    pub fn resume(&mut self, now: i64) {
        self.time = now - self.paused_at;
        self.running = true;
    }
}

/// `ColorFade`: an ARGB colour easing between two states over 175 ms.
#[derive(Debug, Clone)]
pub struct ColorFade {
    fade: Fade,
    start: u32,
    end: u32,
    started: bool,
    from: u32,
    to: u32,
}

impl ColorFade {
    pub fn new(start: u32, end: u32) -> Self {
        Self::with_duration(175, start, end)
    }

    pub fn with_duration(duration: i64, start: u32, end: u32) -> Self {
        ColorFade {
            fade: Fade::exponential(duration),
            start,
            end,
            started: false,
            from: start,
            to: end,
        }
    }

    pub fn set_start(&mut self, c: u32) {
        self.start = c;
    }

    pub fn set_end(&mut self, c: u32) {
        self.end = c;
    }

    pub fn is_over(&self, now: i64) -> bool {
        self.fade.is_over(now)
    }

    /// `startAnimation`: replay the last change from the colour it eased
    /// from.
    pub fn restart(&mut self, now: i64) {
        self.fade.start(now);
    }

    /// `getColor(criteria)`: the end colour while `active`, the start
    /// colour otherwise, eased on every change.
    pub fn color(&mut self, now: i64, active: bool) -> u32 {
        let mut color = if active { self.end } else { self.start };
        if active && !self.started {
            self.started = true;
            self.from = self.start;
            self.to = self.end;
            self.fade.start(now);
        } else if self.started && !active {
            self.started = false;
            self.from = self.end;
            self.to = self.start;
            self.fade.start(now);
        }
        if self.fade.in_progress(now) {
            let f = self.fade.amount(now);
            let ch = |c: u32, s: u32| ((c >> s) & 255) as f32;
            let mix =
                |s: u32| (f * ch(self.to, s) + (1.0 - f) * ch(self.from, s)).abs() as u32 & 255;
            color = mix(24) << 24 | mix(16) << 16 | mix(8) << 8 | mix(0);
        }
        color
    }
}

/// A Java `int` colour literal (negative values are ARGB with the sign bit).
pub const fn jc(v: i32) -> u32 {
    v as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstarted_fades_report_zero() {
        let mut f = Fade::min_max(750);
        assert_eq!(f.amount(1000), 0.0);
        assert!(!f.started());
    }

    #[test]
    fn min_max_eases_in_and_out() {
        let mut f = Fade::min_max(1000);
        f.start(10_000);
        assert!((f.amount(10_250) - 0.125).abs() < 1e-6, "2t² at t = 0.25");
        assert!((f.amount(10_500) - 0.5).abs() < 1e-6);
        assert!((f.amount(10_750) - 0.875).abs() < 1e-6);
        assert_eq!(f.amount(11_000), 1.0);
        assert!(f.is_over(11_000));
    }

    #[test]
    fn cosine_rises_and_falls_and_loops() {
        let mut f = Fade::cosine(4000);
        f.start(1);
        f.set_looping();
        assert!(f.amount(1).abs() < 1e-6);
        assert!((f.amount(2001) - 1.0).abs() < 1e-6);
        // At the end it reports 0 and restarts.
        assert_eq!(f.amount(4001), 0.0);
        assert!(f.in_progress(4002));
        assert!((f.amount(6001) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn in_out_reverses_from_the_current_progress() {
        let mut f = Fade::linear(100);
        assert_eq!(f.in_out(1000, false), 0.0);
        assert!((f.in_out(1000, true)).abs() < 1e-6);
        assert!((f.in_out(1050, true) - 0.5).abs() < 1e-6);
        // Leaving halfway: starts back down from 0.5.
        assert!((f.in_out(1050, false) - 0.5).abs() < 0.02);
        assert_eq!(f.in_out(1200, false), 0.0);
    }

    #[test]
    fn colour_fade_eases_between_states() {
        let mut c = ColorFade::new(0xFF000000, 0xFFFFFFFF);
        assert_eq!(c.color(1000, false), 0xFF000000);
        let mid = c.color(1000, true);
        assert_eq!(mid, 0xFF000000, "starts from the old colour");
        let later = c.color(1087, true);
        let r = (later >> 16) & 255;
        assert!(
            r > 150 && r < 255,
            "ease-out passes the midpoint early: {r}"
        );
        assert_eq!(c.color(2000, true), 0xFFFFFFFF);
        assert_eq!(jc(-1), 0xFFFFFFFF);
        assert_eq!(jc(-16777216), 0xFF000000);
    }

    #[test]
    fn a_restarted_colour_fade_replays_its_change() {
        // GuiScreen.blurColor, restarted by blurGui each time a screen
        // opens over the game.
        let end = jc(-553648128);
        let mut c = ColorFade::new(0, end);
        assert_eq!(c.color(1000, true), 0);
        assert_eq!(c.color(1175, true), end);
        c.restart(2000);
        assert_eq!(c.color(2000, true), 0);
        let alpha = c.color(2087, true) >> 24;
        assert!(alpha > 0x80 && alpha < 0xDF, "{alpha:#x}");
        assert_eq!(c.color(2175, true), end);
    }
}
