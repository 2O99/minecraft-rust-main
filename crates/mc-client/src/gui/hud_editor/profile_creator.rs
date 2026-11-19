//! `ProfileCreatorGui`: the box a profile is named in, over the HUD
//! editor. "Add new profile" copies the current profile under the new
//! name and makes it active; the pencil on a profile renames its file.

use super::Panel;
use super::prompt::{click_field, draw_box, label_at};
use super::settings::java_equals_ignore_case;
use crate::cb::{Cb, Profile};
use crate::gui::cb_menu::merge;
use crate::gui::fade::jc;
use crate::gui::widgets::{TextField, View, default_background};
use crate::gui::{Action, Ctx, Key, Screen, Ui};
use std::io;
use std::path::Path;

/// `name.matches("([a-zA-Z0-9-_ \\]\\[]+)")`: letters, digits, `-`, `_`,
/// spaces and square brackets.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ' ' | ']' | '['))
}

/// `Files.copy(from, to)` then `Files.delete(from)`: the copy refuses an
/// existing target, and does nothing when both name the same file (a
/// change of case on Windows), which the delete then removes.
pub fn move_profile_file(from: &Path, to: &Path) -> io::Result<()> {
    let same = match (std::fs::canonicalize(from), std::fs::canonicalize(to)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !same {
        if to.exists() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        std::fs::copy(from, to)?;
    }
    std::fs::remove_file(from)
}

/// What Enter does with the name typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The red line under the box.
    Error(&'static str),
    /// Nothing (the profile being renamed has no file).
    Stay,
    /// Back to the editor's profiles.
    Done,
}

pub const TOO_SHORT: &str = "\u{a7}cName must be at least 3 characters long.";
pub const IN_USE: &str = "\u{a7}cThat name is already in use.";
pub const ILLEGAL: &str = "\u{a7}cIllegal characters in name.";
pub const NOT_SAVED: &str = "\u{a7}cCould not save profile.";

/// `keyTyped` for Enter: check the name, then rename `profile` or create a
/// profile.
pub fn submit(cb: &mut Cb, profile: Option<usize>, name: &str) -> Outcome {
    if name.encode_utf16().count() < 3 {
        return Outcome::Error(TOO_SHORT);
    }
    if java_equals_ignore_case(name, "default") {
        return Outcome::Error(IN_USE);
    }
    if !valid_name(name) {
        return Outcome::Error(ILLEGAL);
    }
    if let Some(p) = profile.filter(|&p| !cb.profiles[p].not_editable) {
        let file = cb.profile_path(&cb.profiles[p].name);
        let file2 = cb.profile_path(name);
        if !file.exists() {
            return Outcome::Stay;
        }
        return match move_profile_file(&file, &file2) {
            Ok(()) => {
                cb.profiles[p].name = name.to_string();
                Outcome::Done
            }
            Err(e) => {
                tracing::error!("couldn't rename profile: {e}");
                Outcome::Error(NOT_SAVED)
            }
        };
    }
    let taken = cb
        .profiles
        .iter()
        .any(|p| java_equals_ignore_case(&p.name.to_lowercase(), name));
    if taken {
        return Outcome::Error(IN_USE);
    }
    if let Some(active) = cb.active_profile().map(|p| p.name.clone()) {
        cb.write_profile(&active);
    }
    cb.profiles.push(Profile::new(name, false));
    cb.active = Some(cb.profiles.len() - 1);
    cb.write_profile(name);
    Outcome::Done
}

/// `ProfileCreatorGui`.
pub struct ProfileCreatorGui {
    view: View,
    scale: f32,
    /// The profile being renamed (`profile`), an index into
    /// `Cb::profiles`; none to create one.
    profile: Option<usize>,
    field: TextField,
    /// `errorString`.
    error: String,
    /// `showGui`: the first `initGui` builds the field, a second one (a
    /// resize) goes back to the editor.
    show_gui: bool,
    close: bool,
}

impl ProfileCreatorGui {
    /// `new ProfileCreatorGui(editor, list, highlightColor, scale)`.
    pub fn new(scale: f32) -> Self {
        ProfileCreatorGui {
            view: View::default(),
            scale,
            profile: None,
            field: TextField::new(0, 0, 140, 10),
            error: String::new(),
            show_gui: true,
            close: false,
        }
    }

    /// `new ProfileCreatorGui(profile, editor, list, highlightColor,
    /// scale)`: rename `profile`.
    pub fn rename(profile: usize, scale: f32) -> Self {
        ProfileCreatorGui {
            profile: Some(profile),
            ..Self::new(scale)
        }
    }

    /// `displayGuiScreen(editor)` with the profiles panel open.
    fn back_to_profiles(ctx: &mut Ctx) -> Action {
        ctx.cb.reopen_editor = Some(Panel::Profiles);
        Action::Back
    }
}

impl Screen for ProfileCreatorGui {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        if !self.show_gui {
            ctx.cb.reopen_editor = Some(Panel::Profiles);
            self.close = true;
            return;
        }
        self.show_gui = false;
        let (w, h) = (self.view.width, self.view.height);
        self.field = TextField::new(w / 2 - 70, h / 2 - 6, 140, 10);
        if let Some(p) = self.profile {
            let name = ctx.cb.profiles[p].name.clone();
            self.field.set_text(&name);
        }
        self.field.focused = true;
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.field.tick();
    }

    fn draw(&mut self, ui: &mut Ui, _mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        draw_box(&mut l, w, h);
        l.push();
        l.scale(self.scale, self.scale, self.scale);
        let (x, y) = label_at(w, h, self.scale);
        let font = &ctx.fonts.ubuntu_medium_16;
        font.draw(&mut l, "Profile Name: ", x, y, 0x6F00_0000);
        let n3 = (w as f32 / self.scale) as i32;
        let n4 = (h as f32 / self.scale) as i32;
        font.draw(
            &mut l,
            &self.error,
            (n3 / 2) as f32 - 72.0 / self.scale,
            (n4 / 2) as f32 + 8.0 / self.scale,
            jc(-1358954496),
        );
        l.pop();
        self.field.draw(&mut l, &ctx.fonts.vanilla);
        merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        click_field(&mut self.field, ctx, mx, my, button);
        Action::None
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        match ctx.key_code {
            1 => Self::back_to_profiles(ctx),
            28 => {
                let name = self.field.text.clone();
                match submit(ctx.cb, self.profile, &name) {
                    Outcome::Error(e) => {
                        self.error = e.to_string();
                        Action::None
                    }
                    Outcome::Stay => Action::None,
                    Outcome::Done => {
                        ctx.cb.profiles_changed = true;
                        Self::back_to_profiles(ctx)
                    }
                }
            }
            _ => {
                self.field.key(ctx, key, ch);
                Action::None
            }
        }
    }

    fn take_action(&mut self) -> Action {
        if std::mem::take(&mut self.close) {
            Action::Back
        } else {
            Action::None
        }
    }

    fn is_hud_editor(&self) -> bool {
        true
    }

    fn draws_parent(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cb(tag: &str) -> (Cb, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("cb-profile-creator-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cb = Cb::new(&dir);
        cb.load();
        (cb, dir)
    }

    #[test]
    fn names_follow_the_java_pattern() {
        assert!(valid_name("My Profile [1]"));
        assert!(valid_name("a-b_c"));
        assert!(!valid_name("a.b"));
        assert!(!valid_name("caf\u{e9}"));
        assert!(!valid_name(""));
    }

    #[test]
    fn short_reserved_and_illegal_names_are_refused() {
        let (mut cb, dir) = temp_cb("refuse");
        assert_eq!(submit(&mut cb, None, "ab"), Outcome::Error(TOO_SHORT));
        assert_eq!(submit(&mut cb, None, "DeFaUlT"), Outcome::Error(IN_USE));
        assert_eq!(submit(&mut cb, None, "a/b/c"), Outcome::Error(ILLEGAL));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn creating_copies_the_profile_and_makes_it_active() {
        let (mut cb, dir) = temp_cb("create");
        assert_eq!(
            cb.active_profile().map(|p| p.name.as_str()),
            Some("default")
        );
        assert_eq!(submit(&mut cb, None, "PvP"), Outcome::Done);
        assert_eq!(cb.active_profile().map(|p| p.name.as_str()), Some("PvP"));
        assert!(cb.profile_path("PvP").exists());
        // Taken whatever the case.
        assert_eq!(submit(&mut cb, None, "pvp"), Outcome::Error(IN_USE));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn renaming_moves_the_file() {
        let (mut cb, dir) = temp_cb("rename");
        assert_eq!(submit(&mut cb, None, "First"), Outcome::Done);
        let p = cb.active.unwrap();
        assert_eq!(submit(&mut cb, Some(p), "Second"), Outcome::Done);
        assert_eq!(cb.profiles[p].name, "Second");
        assert!(cb.profile_path("Second").exists());
        assert!(!cb.profile_path("First").exists());
        // An existing file is not replaced.
        assert_eq!(submit(&mut cb, None, "Third"), Outcome::Done);
        let third = cb.active.unwrap();
        assert_eq!(
            submit(&mut cb, Some(third), "Second"),
            Outcome::Error(NOT_SAVED)
        );
        // A profile without a file stays as it is.
        std::fs::remove_file(cb.profile_path("Third")).unwrap();
        assert_eq!(submit(&mut cb, Some(third), "Fourth"), Outcome::Stay);
        assert_eq!(cb.profiles[third].name, "Third");
        let _ = std::fs::remove_dir_all(dir);
    }
}
