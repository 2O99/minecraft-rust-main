//! LWJGL 2's display modes on Windows (`org.lwjgl.opengl.WindowsDisplay`
//! and its natives), which `Minecraft.toggleFullscreen` and OptiFine's
//! `Config.checkDisplayMode` go through: the desktop's mode as the game
//! starts (`Display.getDesktopDisplayMode`), the modes the display offers
//! (`Display.getAvailableDisplayModes`), and the fullscreen display's
//! switch into a mode and back (`switchDisplayMode`, `resetDisplayMode`,
//! and the pair `appActivate` makes as the window loses and regains the
//! focus).
//!
//! A switch asks `ChangeDisplaySettings` for the mode's size, bits per
//! pixel and refresh rate alone (`nSwitchDisplayMode`). Everything else
//! stays as the driver has it: the GPU's scaling of a stretched
//! resolution, the exact timing of a fractional refresh rate (the call
//! counts whole hertz), and a switch into the desktop's own mode changes
//! nothing. (winit's exclusive fullscreen hands over the whole mode it
//! enumerated instead, its scaling included, and for the first of the
//! modes that share a whole-hertz rate.)
//!
//! Elsewhere there is no desktop mode here and the window system's own
//! fullscreen is used (main.rs).

use crate::of_options::DisplayMode;

/// LWJGL's display: the modes it read at start-up, and the one its
/// fullscreen display switched to.
#[derive(Debug, Default)]
pub struct Display {
    /// `Display.getDesktopDisplayMode`: the primary display's mode as the
    /// game started. `None` where the window system's own fullscreen is
    /// used instead.
    pub desktop: Option<DisplayMode>,
    /// `Display.getAvailableDisplayModes`: the modes the primary display
    /// lists, indexed (8-bit) ones left out, each once.
    pub available: Vec<DisplayMode>,
    /// `Display.current_mode` while `Display.isFullscreen()`: the mode the
    /// fullscreen display switched to.
    fullscreen: Option<DisplayMode>,
    /// `WindowsDisplay.mode_set`: the switch holds (not while the window
    /// is away).
    mode_set: bool,
}

impl Display {
    /// The display as LWJGL finds it when the game starts.
    pub fn new() -> Self {
        Display {
            desktop: imp::desktop_mode(),
            available: imp::available_modes(),
            fullscreen: None,
            mode_set: false,
        }
    }

    /// `Display.isFullscreen()`: the display is in a mode of its own.
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen.is_some()
    }

    /// `switchDisplayMode`: into `mode`. On failure (the error is
    /// `ChangeDisplaySettings`' code, where LWJGL throws) the display
    /// keeps the mode it had.
    pub fn switch(&mut self, mode: DisplayMode) -> Result<(), i32> {
        imp::switch_mode(mode)?;
        self.fullscreen = Some(mode);
        self.mode_set = true;
        Ok(())
    }

    /// `Display.setDisplayMode` with a windowed mode: the desktop's mode
    /// back (`resetDisplayMode`), and the display is no longer fullscreen.
    pub fn leave(&mut self) {
        self.deactivate();
        self.fullscreen = None;
    }

    /// `appActivate(false)`: while the window is away the desktop has its
    /// own mode back (`resetDisplayMode`).
    pub fn deactivate(&mut self) {
        if std::mem::take(&mut self.mode_set) {
            imp::reset_mode();
        }
    }

    /// `appActivate(true)`: a fullscreen display takes its mode again
    /// (`restoreDisplayMode`).
    pub fn activate(&mut self) {
        if let (Some(mode), false) = (self.fullscreen, self.mode_set) {
            self.mode_set = true;
            if let Err(code) = imp::switch_mode(mode) {
                eprintln!("Failed to restore display mode ({code})");
            }
        }
    }
}

impl Drop for Display {
    /// `Display.destroy`: the desktop's mode back.
    fn drop(&mut self) {
        self.deactivate();
    }
}

#[cfg(windows)]
mod imp {
    use super::DisplayMode;
    use windows_sys::Win32::Graphics::Gdi::{
        CDS_FULLSCREEN, ChangeDisplaySettingsW, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL,
        DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS,
        EnumDisplaySettingsW,
    };

    /// `ZeroMemory` and `dmSize`.
    fn blank() -> DEVMODEW {
        // SAFETY: DEVMODEW is plain data, for which all zeroes is valid.
        let mut dm: DEVMODEW = unsafe { std::mem::zeroed() };
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        dm
    }

    /// `createDisplayMode`
    fn mode_of(dm: &DEVMODEW) -> DisplayMode {
        DisplayMode {
            width: dm.dmPelsWidth,
            height: dm.dmPelsHeight,
            bpp: dm.dmBitsPerPel as u16,
            refresh_mhz: dm.dmDisplayFrequency.saturating_mul(1000),
        }
    }

    /// `EnumDisplaySettings` on the primary display (no device name).
    fn enum_mode(index: u32) -> Option<DEVMODEW> {
        let mut dm = blank();
        // SAFETY: `dm` is a DEVMODEW whose `dmSize` says so.
        (unsafe { EnumDisplaySettingsW(std::ptr::null(), index, &mut dm) } != 0).then_some(dm)
    }

    /// `nGetCurrentDisplayMode`
    pub fn desktop_mode() -> Option<DisplayMode> {
        enum_mode(ENUM_CURRENT_SETTINGS).map(|dm| mode_of(&dm))
    }

    /// `nGetAvailableDisplayModes` ("filter out indexed modes"), and the
    /// set `Display.getAvailableDisplayModes` drops the repeats with.
    pub fn available_modes() -> Vec<DisplayMode> {
        let mut modes = Vec::new();
        let mut index = 0;
        while let Some(dm) = enum_mode(index) {
            index += 1;
            let mode = mode_of(&dm);
            if dm.dmBitsPerPel > 8 && !modes.contains(&mode) {
                modes.push(mode);
            }
        }
        modes
    }

    /// The mode `nSwitchDisplayMode` asks for: its size, bits per pixel
    /// and (when known) refresh rate, nothing else.
    pub(super) fn request(mode: DisplayMode) -> DEVMODEW {
        let mut dm = blank();
        dm.dmBitsPerPel = mode.bpp as u32;
        dm.dmPelsWidth = mode.width;
        dm.dmPelsHeight = mode.height;
        dm.dmDisplayFrequency = mode.refresh_mhz / 1000;
        dm.dmFields = DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT;
        if dm.dmDisplayFrequency != 0 {
            dm.dmFields |= DM_DISPLAYFREQUENCY;
        }
        dm
    }

    /// `nSwitchDisplayMode`
    pub fn switch_mode(mode: DisplayMode) -> Result<(), i32> {
        let dm = request(mode);
        // SAFETY: a filled DEVMODEW; CDS_FULLSCREEN keeps the change out
        // of the registry.
        let code = unsafe { ChangeDisplaySettingsW(&dm, CDS_FULLSCREEN) };
        if code == DISP_CHANGE_SUCCESSFUL {
            Ok(())
        } else {
            Err(code)
        }
    }

    /// `switch_mode` as a dry run (`CDS_TEST`): the driver says whether it
    /// would take the mode, and nothing changes.
    #[cfg(test)]
    pub fn try_mode(mode: DisplayMode) -> i32 {
        use windows_sys::Win32::Graphics::Gdi::CDS_TEST;
        let dm = request(mode);
        // SAFETY: a filled DEVMODEW; CDS_TEST only asks.
        unsafe { ChangeDisplaySettingsW(&dm, CDS_TEST) }
    }

    /// `nResetDisplayMode`: the registry's mode.
    pub fn reset_mode() {
        // SAFETY: no mode and no flags ask for the registry's mode.
        unsafe {
            ChangeDisplaySettingsW(std::ptr::null(), 0);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::DisplayMode;

    pub fn desktop_mode() -> Option<DisplayMode> {
        None
    }

    pub fn available_modes() -> Vec<DisplayMode> {
        Vec::new()
    }

    /// `DISP_CHANGE_FAILED`: there is no switch of LWJGL's here.
    pub fn switch_mode(_: DisplayMode) -> Result<(), i32> {
        Err(-1)
    }

    pub fn reset_mode() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No switch, nothing to reset or restore: a windowed display never
    /// touches the desktop's mode.
    #[test]
    fn a_display_that_never_switched_leaves_the_desktop_alone() {
        let mut d = Display::default();
        d.deactivate();
        d.activate();
        d.leave();
        assert!(!d.is_fullscreen() && !d.mode_set);
    }

    #[cfg(windows)]
    #[test]
    fn a_switch_asks_for_the_size_depth_and_rate_alone() {
        use windows_sys::Win32::Graphics::Gdi::{
            DM_BITSPERPEL, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
        };
        let mode = DisplayMode {
            width: 1440,
            height: 1080,
            bpp: 32,
            refresh_mhz: 239_000,
        };
        let dm = imp::request(mode);
        // No scaling (DM_DISPLAYFIXEDOUTPUT), flags or position: those
        // stay the driver's.
        assert_eq!(
            dm.dmFields,
            DM_BITSPERPEL | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY
        );
        assert_eq!(
            (
                dm.dmPelsWidth,
                dm.dmPelsHeight,
                dm.dmBitsPerPel,
                dm.dmDisplayFrequency
            ),
            (1440, 1080, 32, 239)
        );
        let dm = imp::request(DisplayMode {
            refresh_mhz: 0,
            ..mode
        });
        assert_eq!(dm.dmFields & DM_DISPLAYFREQUENCY, 0);
    }

    /// Reading the modes changes nothing; a machine with a display has one
    /// of its own and lists some.
    #[cfg(windows)]
    #[test]
    fn the_desktop_mode_and_the_listed_ones_read_back() {
        if let Some(desktop) = imp::desktop_mode() {
            assert!(desktop.width > 0 && desktop.height > 0);
            let modes = imp::available_modes();
            assert!(modes.iter().all(|m| m.bpp > 8));
            let mut distinct = modes.clone();
            distinct.sort_by_key(|m| (m.width, m.height, m.bpp, m.refresh_mhz));
            distinct.dedup();
            assert_eq!(distinct.len(), modes.len());
        }
    }

    /// The desktop's own mode, asked for as `nSwitchDisplayMode` asks
    /// ("Default"), is one the driver takes (a dry run: nothing changes).
    #[cfg(windows)]
    #[test]
    fn the_driver_would_take_the_desktop_mode() {
        if let Some(desktop) = imp::desktop_mode() {
            assert_eq!(imp::try_mode(desktop), 0, "DISP_CHANGE_SUCCESSFUL");
        }
    }
}
