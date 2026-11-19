//! What the launcher asks of Windows directly: copying its pixels to the
//! window (GDI), the clipboard, opening links and folders, the user's
//! language and an error box.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, ReleaseDC, SetDIBitsToDevice,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW, SW_SHOWNORMAL};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Copy `px` (`w` × `h`, `0x00RRGGBB`, top row first) to the window.
pub fn present(hwnd: isize, w: usize, h: usize, px: &[u32]) {
    if w == 0 || h == 0 || px.len() < w * h {
        return;
    }
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        // Negative: the rows run top to bottom.
        biHeight: -(h as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..info.bmiHeader
    };
    // SAFETY: a window this process owns; the bitmap header describes `px`,
    // which outlives the synchronous call.
    unsafe {
        let hwnd = hwnd as HWND;
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return;
        }
        SetDIBitsToDevice(
            dc,
            0,
            0,
            w as u32,
            h as u32,
            0,
            0,
            0,
            h as u32,
            px.as_ptr() as *const c_void,
            &info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(hwnd, dc);
    }
}

/// Put `text` on the clipboard.
pub fn copy_text(hwnd: isize, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let data = wide(text);
    let bytes = data.len() * 2;
    // SAFETY: the clipboard is opened and closed here; the global block is
    // locked only while it is written and then belongs to the clipboard.
    unsafe {
        if OpenClipboard(hwnd as HWND) == 0 {
            return false;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        let mut ok = false;
        if !mem.is_null() {
            let p = GlobalLock(mem) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                GlobalUnlock(mem);
                ok = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
            }
        }
        CloseClipboard();
        ok
    }
}

/// Open a web address or a folder the way Explorer would.
pub fn open(target: &str) {
    let verb = wide("open");
    let file = wide(target);
    // SAFETY: null-terminated strings that outlive the call.
    unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

/// The user's language, such as `pt-BR`.
pub fn locale() -> String {
    let mut buf = [0u16; 85];
    // SAFETY: the buffer's length is passed with it.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize - 1])
}

/// A message box for errors before the window can show them.
pub fn error_box(title: &str, text: &str) {
    let (title, text) = (wide(title), wide(text));
    // SAFETY: null-terminated strings that outlive the call.
    unsafe {
        MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR);
    }
}
