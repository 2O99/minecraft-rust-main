//! The launcher's window: a software canvas, text, and the few things it
//! asks of Windows.

pub mod canvas;
pub mod text;
#[cfg(windows)]
pub mod win;

/// The same on other systems: nothing to show, nothing to open.
#[cfg(not(windows))]
pub mod win {
    pub fn present(_hwnd: isize, _w: usize, _h: usize, _px: &[u32]) {}
    pub fn copy_text(_hwnd: isize, _text: &str) -> bool {
        false
    }
    pub fn open(target: &str) {
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
    pub fn locale() -> String {
        std::env::var("LANG").unwrap_or_default().replace('_', "-")
    }
    pub fn error_box(title: &str, text: &str) {
        eprintln!("{title}: {text}");
    }
}
