//! `GuiScreen.getClipboardString` / `setClipboardString`: the system
//! clipboard's text, which Java reaches through AWT
//! (`Toolkit.getSystemClipboard`, `DataFlavor.stringFlavor`).
//!
//! Windows' clipboard is used directly. Elsewhere the desktop's own tools
//! do it: `pbcopy` / `pbpaste` on macOS, `wl-copy` / `wl-paste` or `xclip`
//! on Linux. Java swallows every failure, and so does this: a clipboard
//! that can't be read reads as "".

/// `getClipboardString`: the clipboard's text, or "".
pub fn get() -> String {
    imp::get().unwrap_or_default()
}

/// `setClipboardString`: put `s` on the clipboard, if it can be had.
pub fn set(s: &str) {
    if !imp::set(s) {
        tracing::debug!("could not set the clipboard");
    }
}

/// Put `file` on the clipboard as a file (AWT's `javaFileListFlavor`), to
/// be pasted where files are. Only on Windows.
pub fn set_file(file: &std::path::Path) -> bool {
    imp::set_file(file)
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };

    /// `CF_UNICODETEXT`: UTF-16, ending in a 0.
    const CF_UNICODETEXT: u32 = 13;

    /// The clipboard, open while this lives. Opening fails while another
    /// program holds it.
    struct Open;

    impl Open {
        fn new() -> Option<Self> {
            // SAFETY: no owner window is needed to read or replace the
            // text; `Drop` closes it again.
            (unsafe { OpenClipboard(std::ptr::null_mut()) } != 0).then_some(Open)
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: opened by `Open::new`.
            unsafe {
                CloseClipboard();
            }
        }
    }

    pub fn get() -> Option<String> {
        let _open = Open::new()?;
        // SAFETY: the clipboard is open; the handle it gives stays valid
        // until it is closed, and is read only within its `GlobalSize`.
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                return None;
            }
            let h = GetClipboardData(CF_UNICODETEXT);
            if h.is_null() {
                return None;
            }
            let p = GlobalLock(h) as *const u16;
            if p.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
            let len = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            let s = String::from_utf16_lossy(&units[..len]);
            GlobalUnlock(h);
            Some(s)
        }
    }

    pub fn set(s: &str) -> bool {
        let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        let Some(_open) = Open::new() else {
            return false;
        };
        // SAFETY: the clipboard is open; the block is as large as what is
        // copied into it, and belongs to the clipboard once it takes it.
        unsafe {
            if EmptyClipboard() == 0 {
                return false;
            }
            let h = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
            if h.is_null() {
                return false;
            }
            let p = GlobalLock(h) as *mut u16;
            if p.is_null() {
                GlobalFree(h);
                return false;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            GlobalUnlock(h);
            if SetClipboardData(CF_UNICODETEXT, h).is_null() {
                GlobalFree(h);
                return false;
            }
            true
        }
    }

    /// `CF_HDROP`: a `DROPFILES` header, then the paths in UTF-16, each
    /// ending in a 0, and one more 0.
    const CF_HDROP: u32 = 15;

    /// `DROPFILES`.
    #[repr(C)]
    struct DropFiles {
        /// Where the paths start, from the header's start.
        p_files: u32,
        pt: [i32; 2],
        f_nc: i32,
        f_wide: i32,
    }

    pub fn set_file(file: &std::path::Path) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0, 0]).collect();
        let header = std::mem::size_of::<DropFiles>();
        let Some(_open) = Open::new() else {
            return false;
        };
        // SAFETY: the clipboard is open; the block holds the header and
        // the paths, and belongs to the clipboard once it takes it.
        unsafe {
            if EmptyClipboard() == 0 {
                return false;
            }
            let h = GlobalAlloc(GMEM_MOVEABLE, header + wide.len() * 2);
            if h.is_null() {
                return false;
            }
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                GlobalFree(h);
                return false;
            }
            (p as *mut DropFiles).write_unaligned(DropFiles {
                p_files: header as u32,
                pt: [0, 0],
                f_nc: 0,
                f_wide: 1,
            });
            std::ptr::copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                p.add(header),
                wide.len() * 2,
            );
            GlobalUnlock(h);
            if SetClipboardData(CF_HDROP, h).is_null() {
                GlobalFree(h);
                return false;
            }
            true
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io::Write;
    use std::process::{Command, Stdio};

    /// The commands that read the clipboard, the first that runs wins.
    const READ: &[&[&str]] = if cfg!(target_os = "macos") {
        &[&["pbpaste"]]
    } else {
        &[
            &["wl-paste", "--no-newline"],
            &["xclip", "-selection", "clipboard", "-o"],
        ]
    };

    /// The commands that write it.
    const WRITE: &[&[&str]] = if cfg!(target_os = "macos") {
        &[&["pbcopy"]]
    } else {
        &[&["wl-copy"], &["xclip", "-selection", "clipboard"]]
    };

    pub fn get() -> Option<String> {
        READ.iter().find_map(|cmd| {
            let out = Command::new(cmd[0])
                .args(&cmd[1..])
                .stderr(Stdio::null())
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
        })
    }

    pub fn set_file(_file: &std::path::Path) -> bool {
        false
    }

    pub fn set(s: &str) -> bool {
        WRITE.iter().any(|cmd| {
            let Ok(mut child) = Command::new(cmd[0])
                .args(&cmd[1..])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return false;
            };
            let written = child
                .stdin
                .take()
                .is_some_and(|mut stdin| stdin.write_all(s.as_bytes()).is_ok());
            child.wait().is_ok_and(|status| status.success()) && written
        })
    }
}
