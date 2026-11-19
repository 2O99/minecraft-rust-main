//! `ScreenShotHelper.saveScreenshot` as CheatBreaker has it (F2): the
//! frame goes to `screenshots/<yyyy-MM-dd_HH.mm.ss>.png` in the game
//! directory, written off the game thread, then the chat says "Saved
//! screenshot" with "[Open]" and "[Copy]" after it.
//!
//! CheatBreaker's "[Upload]" sent the picture to imgur; the port leaves it
//! out.

use mc_protocol::chat::{ClickAction, ClickEvent, Component, HoverAction, HoverEvent, Style};
use std::path::{Path, PathBuf};

/// `getTimestampedPNGFileForDirectory`: `stamp.png`, else `stamp_2.png`,
/// `stamp_3.png`… whichever does not exist yet.
pub fn file_for(dir: &Path, stamp: &str) -> PathBuf {
    let mut i = 1;
    loop {
        let name = if i == 1 {
            format!("{stamp}.png")
        } else {
            format!("{stamp}_{i}.png")
        };
        let file = dir.join(name);
        if !file.exists() {
            return file;
        }
        i += 1;
    }
}

/// `new SimpleDateFormat("yyyy-MM-dd_HH.mm.ss").format(new Date())`.
pub fn stamp_now() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H.%M.%S").to_string()
}

/// Write `rgba` (`w`×`h`, top row first) as a PNG in `game_dir/screenshots`,
/// on a thread of its own; `done` gets the file, or why it failed.
pub fn save(
    rgba: Vec<u8>,
    (w, h): (u32, u32),
    game_dir: &Path,
    done: std::sync::mpsc::Sender<Result<PathBuf, String>>,
) {
    let dir = game_dir.join("screenshots");
    let stamp = stamp_now();
    std::thread::spawn(move || {
        let result = (|| {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let file = file_for(&dir, &stamp);
            // A BufferedImage of TYPE_INT_RGB: no alpha.
            let rgb: Vec<u8> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            image::save_buffer(&file, &rgb, w, h, image::ExtendedColorType::Rgb8)
                .map_err(|e| e.to_string())?;
            Ok(file)
        })();
        let _ = done.send(result);
    });
}

/// The screenshot settings of CheatBreaker's global settings.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// "Send Message".
    pub send_message: bool,
    /// "Compact Options": "[OPN]" and "[CPY]".
    pub compact: bool,
    /// "Show Open Option", "Show Copy Option".
    pub open: bool,
    pub copy: bool,
    /// "Copy Screenshot Automatically".
    pub copy_automatically: bool,
}

/// The chat message for a saved `file`: "Saved screenshot" (or "Saved and
/// copied screenshot"), underlined, with its options after it.
pub fn message(file: &Path, o: &Options) -> Component {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let option = |text: String, action: ClickAction, value: String, hover: Component| {
        let mut c = Component::text(text);
        c.style.click = Some(ClickEvent { action, value });
        c.style.hover = Some(HoverEvent {
            action: HoverAction::ShowText,
            value: Box::new(hover),
        });
        c
    };
    let mut saved = Component::text(if o.copy_automatically {
        "Saved and copied screenshot"
    } else {
        "Saved screenshot"
    });
    saved.style = Style {
        underlined: Some(true),
        ..Style::default()
    };
    if o.open {
        let path = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        saved.extra.push(option(
            format!(
                "\u{a7}6\u{a7}l{}",
                if o.compact { " [OPN]" } else { " [Open]" }
            ),
            ClickAction::OpenFile,
            path.to_string_lossy().into_owned(),
            Component::text(name.clone()),
        ));
    }
    if o.copy {
        saved.extra.push(option(
            format!(
                "\u{a7}9\u{a7}l{}",
                if o.compact { " [CPY]" } else { " [Copy]" }
            ),
            ClickAction::CopyScreenshot,
            name,
            Component::text("Copy the screenshot"),
        ));
    }
    saved
}

/// The "[Copy]" option: the screenshot `name` in `game_dir/screenshots`
/// put on the clipboard as a file, as Explorer copies one.
pub fn copy(game_dir: &Path, name: &str) -> bool {
    let file = game_dir.join("screenshots").join(name);
    let file = std::path::absolute(&file).unwrap_or(file);
    crate::clipboard::set_file(&file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = std::env::temp_dir().join(format!("mcrs-shots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = file_for(&dir, "2026-11-18_10.00.00");
        assert_eq!(first, dir.join("2026-11-18_10.00.00.png"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(
            file_for(&dir, "2026-11-18_10.00.00"),
            dir.join("2026-11-18_10.00.00_2.png")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_message_has_the_options_asked_for() {
        let o = Options {
            send_message: true,
            compact: false,
            open: true,
            copy: true,
            copy_automatically: false,
        };
        let m = message(Path::new("shots/a.png"), &o);
        assert_eq!(m.extra.len(), 2);
        assert_eq!(
            m.extra[1].style.click,
            Some(ClickEvent {
                action: ClickAction::CopyScreenshot,
                value: "a.png".into()
            })
        );
        let compact = message(
            Path::new("a.png"),
            &Options {
                compact: true,
                open: false,
                ..o
            },
        );
        assert_eq!(compact.extra.len(), 1);
        assert!(matches!(&compact.extra[0].content,
            mc_protocol::chat::Content::Text(t) if t.ends_with(" [CPY]")));
    }
}
