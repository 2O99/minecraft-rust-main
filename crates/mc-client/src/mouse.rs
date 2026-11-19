//! LWJGL 2.9.1's grabbed mouse on Windows (`WindowsMouse`,
//! `WindowsDisplay`), which Minecraft 1.7.10's look reads through
//! `MouseHelper.mouseXYChange`.
//!
//! LWJGL takes the look from the cursor, not from the device. While the
//! mouse is grabbed:
//! - the cursor is clipped to the window and shown as a blank image;
//! - each `WM_MOUSEMOVE` adds how far the cursor moved from where it last
//!   was (`WindowsMouse.handleMouseMoved`);
//! - the cursor is put back in the middle of the client area
//!   (`WindowsDisplay.centerCursor`), but only while the window is in the
//!   foreground.
//!
//! So the look turns as far as the cursor would move, with the system's
//! pointer speed and "Enhance pointer precision" in it. The device's raw
//! counts have neither. LWJGL handles the messages in `Display.update`, once
//! a frame; the client reads the cursor once a frame as well, just before
//! the look uses it.

use winit::window::Window;

/// Where the cursor is in the window's client area, in pixels from the top
/// left. `None` unless the window is in the foreground
/// (`centerCursor` leaves a background window's cursor alone), and always
/// `None` off Windows, where the look takes the device's own motion.
pub fn cursor_in_foreground(window: &Window) -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT};
        use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        let hwnd = handle.hwnd.get() as HWND;
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: `hwnd` is the handle of a window that is alive (`window`
        // is borrowed), and `p` is a POINT the calls may write.
        let found = unsafe {
            GetForegroundWindow() == hwnd
                && GetCursorPos(&mut p) != 0
                && ScreenToClient(hwnd, &mut p) != 0
        };
        found.then_some((p.x, p.y))
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// The middle of a client area of `width`×`height` pixels, as
/// `centerCursor` puts the cursor there: ((left + right) / 2,
/// (top + bottom) / 2).
pub fn centre(width: u32, height: u32) -> (i32, i32) {
    ((width / 2) as i32, (height / 2) as i32)
}

/// Where `MouseHelper.ungrabMouseCursor` leaves the cursor, from the top
/// left. `Mouse.setCursorPosition(width / 2, height / 2)` counts y up from
/// the bottom row, and `setGrabbed(false)` moves the cursor there
/// (`WindowsDisplay.setCursorPosition`: row `bottom - 1 - y`).
pub fn release_point(width: u32, height: u32) -> (i32, i32) {
    (
        (width / 2) as i32,
        height.saturating_sub(1).saturating_sub(height / 2) as i32,
    )
}

/// The grabbed cursor's motion, as `WindowsMouse` adds it up.
#[derive(Debug, Default)]
pub struct CursorMotion {
    /// `last_x`/`last_y`: where the cursor last was or was put back.
    /// `None` until it is seen in the foreground.
    last: Option<(i32, i32)>,
}

impl CursorMotion {
    /// Start over: the next position seen only centres the cursor
    /// (a fresh grab, or the window back from the background).
    pub fn forget(&mut self) {
        self.last = None;
    }

    /// The cursor was put at `pos` (`centerCursor`'s `setMousePosition`).
    pub fn put(&mut self, pos: (i32, i32)) {
        self.last = Some(pos);
    }

    /// `handleMouseMoved` for a cursor now at `pos`: the move since the last
    /// position, if any. The cursor then goes back to the middle; the caller
    /// moves it and calls [`CursorMotion::put`].
    pub fn moved(&mut self, pos: (i32, i32)) -> Option<(i32, i32)> {
        let delta = self
            .last
            .map(|(x, y)| (pos.0 - x, pos.1 - y))
            .filter(|&d| d != (0, 0));
        if self.last.is_none() || delta.is_some() {
            self.last = Some(pos);
        }
        delta
    }

    /// Whether the cursor needs to go back to `centre` after a sight.
    pub fn needs_centring(&self, centre: (i32, i32)) -> bool {
        self.last != Some(centre)
    }
}

/// `net.minecraft.util.MouseFilter`: the smooth camera's easing of one
/// axis.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MouseFilter {
    /// `field_76336_a`: all the motion asked for.
    asked: f32,
    /// `field_76334_b`: all the motion given out.
    given: f32,
    /// `field_76335_c`: the last step, smoothed.
    last: f32,
}

impl MouseFilter {
    /// `smooth(motion, factor)`: the step to take this tick.
    pub fn smooth(&mut self, motion: f32, factor: f32) -> f32 {
        self.asked += motion;
        let mut step = (self.asked - self.given) * factor;
        self.last += (step - self.last) * 0.5;
        if step > 0.0 && step > self.last || step < 0.0 && step < self.last {
            step = self.last;
        }
        self.given += step;
        step
    }
}

/// `GameSettings.smoothCamera` (the cinematic camera, its key unbound by
/// default) and the `EntityRenderer` state that eases the look with it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SmoothCamera {
    /// `gameSettings.smoothCamera`
    pub on: bool,
    /// `smoothCamYaw`, `smoothCamPitch`: the motion since the last tick.
    yaw: f32,
    pitch: f32,
    /// `smoothCamFilterX`, `smoothCamFilterY`: this tick's step.
    filter_x: f32,
    filter_y: f32,
    /// `smoothCamPartialTicks`
    partial_ticks: f32,
    /// `mouseFilterXAxis`, `mouseFilterYAxis`
    x_axis: MouseFilter,
    y_axis: MouseFilter,
}

impl SmoothCamera {
    /// `updateRenderer`, each tick: the step the next ticks' frames turn
    /// by, eased towards the motion asked for. `sensitivity` is
    /// `mouseSensitivity`.
    pub fn tick(&mut self, sensitivity: f32) {
        if !self.on {
            return;
        }
        let f = sensitivity * 0.6 + 0.2;
        let k = f * f * f * 8.0;
        self.filter_x = self.x_axis.smooth(self.yaw, 0.05 * k);
        self.filter_y = self.y_axis.smooth(self.pitch, 0.05 * k);
        self.partial_ticks = 0.0;
        self.yaw = 0.0;
        self.pitch = 0.0;
    }

    /// `updateCameraAndRender`'s look with the smooth camera: the frame's
    /// motion (`deltaX × k`, `deltaY × k`) is saved for the tick, and the
    /// look turns by the tick's step times the part of a tick since the
    /// last frame.
    pub fn frame(&mut self, x: f32, y: f32, partial: f32) -> (f32, f32) {
        self.yaw += x;
        self.pitch += y;
        let f = partial - self.partial_ticks;
        self.partial_ticks = partial;
        (self.filter_x * f, self.filter_y * f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `MouseFilter.smooth` eases in: the first step is half the factor's
    /// share, and a held motion is given out over the following ticks.
    #[test]
    fn the_smooth_camera_eases_the_look() {
        let mut f = MouseFilter::default();
        assert_eq!(f.smooth(10.0, 0.5), 2.5);
        let mut total = 2.5;
        for _ in 0..40 {
            total += f.smooth(0.0, 0.5);
        }
        assert!((total - 10.0).abs() < 0.01, "{total}");

        let mut c = SmoothCamera {
            on: true,
            ..SmoothCamera::default()
        };
        // Nothing turns before a tick has eased what was asked.
        assert_eq!(c.frame(100.0, -40.0, 0.5), (0.0, 0.0));
        c.tick(0.5);
        let k = 0.5f32 * 0.6 + 0.2;
        let k = k * k * k * 8.0;
        let step = 100.0 * 0.05 * k * 0.5;
        let (x, y) = c.frame(0.0, 0.0, 0.5);
        assert!((x - step * 0.5).abs() < 1e-5 && y < 0.0, "{x} {y}");
        // The rest of the tick turns the rest of the step.
        let (x, _) = c.frame(0.0, 0.0, 1.0);
        assert!((x - step * 0.5).abs() < 1e-5);
        // Off, a tick leaves it as it was.
        c.on = false;
        let before = c;
        c.tick(0.5);
        assert_eq!(c, before);
    }

    #[test]
    fn the_first_sight_only_sets_the_reference() {
        let mut m = CursorMotion::default();
        assert_eq!(m.moved((300, 200)), None);
        assert!(m.needs_centring((427, 240)));
        m.put((427, 240));
        assert!(!m.needs_centring((427, 240)));
    }

    #[test]
    fn moves_count_from_the_centre_the_cursor_was_put_back_to() {
        let mut m = CursorMotion::default();
        m.put((427, 240));
        assert_eq!(m.moved((430, 238)), Some((3, -2)));
        m.put((427, 240));
        // The same move again is a new move, not a repeat of the last.
        assert_eq!(m.moved((430, 238)), Some((3, -2)));
        m.put((427, 240));
        assert_eq!(m.moved((427, 240)), None);
        assert!(!m.needs_centring((427, 240)));
    }

    #[test]
    fn a_cursor_that_cannot_be_put_back_counts_from_where_it_is() {
        let mut m = CursorMotion::default();
        m.put((427, 240));
        assert_eq!(m.moved((440, 240)), Some((13, 0)));
        // Not put back: the next move counts from 440.
        assert_eq!(m.moved((445, 240)), Some((5, 0)));
        m.forget();
        assert_eq!(m.moved((10, 10)), None);
    }

    #[test]
    fn centre_and_release_point_as_lwjgl() {
        assert_eq!(centre(854, 480), (427, 240));
        assert_eq!(centre(855, 481), (427, 240));
        // Display.getHeight() / 2 = 240, from the bottom: row 480 - 1 - 240.
        assert_eq!(release_point(854, 480), (427, 239));
        assert_eq!(release_point(855, 481), (427, 240));
        assert_eq!(release_point(0, 0), (0, 0));
    }
}
