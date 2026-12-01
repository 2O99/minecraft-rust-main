//! The mouse's messages on Windows, kept from flooding the event loop.
//!
//! A gaming mouse reports 1000 to 8000 times a second. winit registers
//! every mouse and keyboard for raw input, so each report is a `WM_INPUT`
//! message, and the system no longer merges the `WM_MOUSEMOVE`s between
//! them into one. While the mouse moves, the event loop then handles
//! thousands of messages a second between two frames. In a fight on an
//! RTX 5060 that took up to a third of each second: 1500 to 2000 fps
//! against 2400 standing still, with each frame no slower.
//!
//! So:
//! - raw input is registered only while the look takes the device's own
//!   motion (the Raw Mouse Input option, and the systems other than
//!   Windows). The usual look on Windows reads the cursor once a frame
//!   (`mouse.rs`), as LWJGL's does, and needs none;
//! - while the look follows the cursor, `WM_MOUSEMOVE` is not handed to
//!   the window: the look reads the cursor itself, its blank image comes
//!   with `WM_SETCURSOR`, and the screens that follow the pointer only open
//!   with the mouse let go. With Raw Mouse Input the moves still go to
//!   winit, which hides the cursor once one has come inside the window
//!   (the cursor is held still then, so there are few);
//! - with Raw Mouse Input, each `WM_INPUT` from the mouse is read here and
//!   its motion added up for the next frame's look, rather than going
//!   through winit as three events.
//!
//! None of this changes what the look turns by: the cursor and the
//! device's counts are read as before.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

/// The game has the mouse (`Mouse.isGrabbed`).
static GRABBED: AtomicBool = AtomicBool::new(false);
/// The grabbed mouse's look takes the device's motion.
static RAW_LOOK: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Raw motion read by `hook` and not yet taken by the look.
    static RAW_MOTION: Cell<(f64, f64)> = const { Cell::new((0.0, 0.0)) };
}

/// How the game uses the mouse: `grabbed` while it turns the player,
/// `raw_look` while the look takes the device's own motion rather than the
/// cursor's.
pub fn set_mouse_mode(grabbed: bool, raw_look: bool) {
    GRABBED.store(grabbed, Ordering::Relaxed);
    RAW_LOOK.store(grabbed && raw_look, Ordering::Relaxed);
    RAW_MOTION.with(|m| m.set((0.0, 0.0)));
}

/// The raw motion `hook` has read since the last call: x to the right,
/// y down, in the device's counts.
pub fn take_raw_motion() -> (f64, f64) {
    RAW_MOTION.with(|m| m.replace((0.0, 0.0)))
}

// Only the hook (Windows) and the tests use these.
#[cfg_attr(not(windows), allow(dead_code))]
const WM_INPUT: u32 = 0x00FF;
#[cfg_attr(not(windows), allow(dead_code))]
const WM_MOUSEMOVE: u32 = 0x0200;

#[cfg(windows)]
const _: () = {
    assert!(WM_INPUT == windows_sys::Win32::UI::WindowsAndMessaging::WM_INPUT);
    assert!(WM_MOUSEMOVE == windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE);
};

/// What `hook` does with a message.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// To the window, as winit would.
    Dispatch,
    /// Nothing: nobody reads it.
    Drop,
    /// The mouse's motion read here.
    ReadRaw,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn action(message: u32, grabbed: bool, raw_look: bool) -> Action {
    match message {
        WM_MOUSEMOVE if grabbed && !raw_look => Action::Drop,
        WM_INPUT if grabbed && raw_look => Action::ReadRaw,
        _ => Action::Dispatch,
    }
}

/// winit's message hook (`EventLoopBuilderExtWindows::with_msg_hook`),
/// called with each message taken off the queue: `true` for one dealt with
/// here, which winit then leaves alone. With `MCRS_PROFILE` set, the rest
/// are handed to the window here too, so that their time is counted.
#[cfg(windows)]
pub fn hook(msg: *const std::ffi::c_void) -> bool {
    use crate::frame_profile::{self as profile, Span};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, TranslateMessage};

    // SAFETY: winit passes the MSG it has just taken off the queue.
    let msg = unsafe { &*msg.cast::<MSG>() };
    let _t = profile::start(match msg.message {
        WM_INPUT => Span::RawInput,
        WM_MOUSEMOVE => Span::MouseMove,
        _ => Span::Message,
    });
    let handled = match action(
        msg.message,
        GRABBED.load(Ordering::Relaxed),
        RAW_LOOK.load(Ordering::Relaxed),
    ) {
        Action::Dispatch => false,
        Action::Drop => true,
        Action::ReadRaw => read_raw_motion(msg),
    };
    if handled || !profile::enabled() {
        return handled;
    }
    // SAFETY: as winit itself does with the message.
    unsafe {
        TranslateMessage(msg);
        DispatchMessageW(msg);
    }
    true
}

/// A `WM_INPUT` from the mouse: its relative motion added to
/// [`RAW_MOTION`], and the report let go (`DefWindowProc`, as winit does).
/// `false` for anything else (a keyboard's report), left to winit.
#[cfg(windows)]
fn read_raw_motion(msg: &windows_sys::Win32::UI::WindowsAndMessaging::MSG) -> bool {
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTHEADER, RID_INPUT,
        RIM_TYPEMOUSE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW;

    let mut data = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    // SAFETY: `data` has room for `size` bytes, and the handle comes with
    // the message that is being handled.
    let read = unsafe {
        GetRawInputData(
            msg.lParam as HRAWINPUT,
            RID_INPUT,
            (&mut data as *mut RAWINPUT).cast(),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == 0 || read == u32::MAX || data.header.dwType != RIM_TYPEMOUSE {
        return false;
    }
    // SAFETY: the report is a mouse's (`dwType`).
    let mouse = unsafe { data.data.mouse };
    // An absolute position (a tablet, a remote desktop) is no motion.
    if mouse.usFlags & MOUSE_MOVE_ABSOLUTE == 0 {
        RAW_MOTION.with(|m| {
            let (x, y) = m.get();
            m.set((x + f64::from(mouse.lLastX), y + f64::from(mouse.lLastY)));
        });
    }
    // SAFETY: the message's own window and parameters.
    unsafe { DefWindowProcW(msg.hwnd, msg.message, msg.wParam, msg.lParam) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_messages_skip_the_window_only_while_the_game_has_the_mouse() {
        // Let go: everything reaches the window (the screens follow the
        // pointer).
        assert_eq!(action(WM_MOUSEMOVE, false, false), Action::Dispatch);
        assert_eq!(action(WM_INPUT, false, true), Action::Dispatch);
        // The look reads the cursor: moves are dropped.
        assert_eq!(action(WM_MOUSEMOVE, true, false), Action::Drop);
        assert_eq!(action(WM_INPUT, true, false), Action::Dispatch);
        // Raw Mouse Input: the reports are read here; the moves still go to
        // winit, which hides the cursor on the first.
        assert_eq!(action(WM_INPUT, true, true), Action::ReadRaw);
        assert_eq!(action(WM_MOUSEMOVE, true, true), Action::Dispatch);
        // Anything else (keys, clicks) as ever.
        assert_eq!(action(0x0100, true, true), Action::Dispatch);
        assert_eq!(action(0x0201, true, false), Action::Dispatch);
    }

    #[test]
    fn raw_motion_is_taken_once_and_cleared_by_a_new_mode() {
        set_mouse_mode(true, true);
        RAW_MOTION.with(|m| m.set((3.0, -2.0)));
        assert_eq!(take_raw_motion(), (3.0, -2.0));
        assert_eq!(take_raw_motion(), (0.0, 0.0));
        RAW_MOTION.with(|m| m.set((5.0, 5.0)));
        set_mouse_mode(false, true);
        assert_eq!(take_raw_motion(), (0.0, 0.0));
        assert!(!RAW_LOOK.load(Ordering::Relaxed));
    }
}
