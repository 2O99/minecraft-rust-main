//! The profiles panel: `ui.element.profile.ProfilesListElement` and its
//! rows, `ProfileElement`.
//!
//! Java's `loadProfiles` runs on a thread of its own; the port runs it
//! when the panel is next drawn or clicked, where it can add the profiles
//! it finds to [`Cb`].

use super::element::theme::*;
use super::element::{Bounds, ButtonElement, ElemCtx, Element, FontId, Scroll, ScrollPanel};
use super::profile_creator::ProfileCreatorGui;
use super::settings::{gui_rect_i, icon, java_equals_ignore_case, round_rect};
use super::{Request, timsort};
use crate::cb::{Cb, Profile};
use crate::gui::fade::jc;
use crate::gui::render_util::render_icon;
use mc_render::DrawList;

/// `highlightColor`.
const HIGHLIGHT: u32 = jc(-12418828);

/// Where the mouse is on a profile's row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Zones {
    /// The delete icon's column.
    pub delete: bool,
    /// The pencil's column (which overlaps the delete icon's).
    pub pencil: bool,
    /// The upper and lower halves of the arrows' column (the upper takes
    /// its edges).
    pub up: bool,
    pub down: bool,
}

impl Zones {
    pub fn at(b: &Bounds, mouse_x: i32, mouse_y: i32) -> Self {
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            scale: s,
            y_offset: yo,
        } = *b;
        let (mx, my) = (mouse_x as f32, mouse_y as f32);
        let rows = my > (y + yo) as f32 * s && my < (y + h + yo) as f32 * s;
        let arrows = mx > x as f32 * s && mx < (x + 12) as f32 * s;
        Zones {
            delete: mx > (x + w - 17) as f32 * s && mx < (x + w - 2) as f32 * s && rows,
            pencil: mx > (x + w - 30) as f32 * s && mx < (x + w - 13) as f32 * s && rows,
            up: arrows && my >= (y + yo) as f32 * s && my <= (y + h / 2 + yo) as f32 * s,
            down: arrows && my > (y + h / 2 + yo) as f32 * s && my < (y + h + yo) as f32 * s,
        }
    }
}

/// `ProfileElement`: a profile's row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProfileElement {
    pub b: Bounds,
    /// Indexes `Cb::profiles`.
    pub profile: usize,
    /// `animationSpeed`: the highlight's height, out of 75.
    pub animation: i32,
}

impl ProfileElement {
    pub fn new(profile: usize, scale: f32) -> Self {
        ProfileElement {
            b: Bounds::new(scale),
            profile,
            animation: 0,
        }
    }

    /// `isMouseInside`.
    fn is_mouse_inside(&self, cx: &ElemCtx, mouse_x: i32, mouse_y: i32) -> bool {
        cx.in_editor && self.b.contains(mouse_x, mouse_y)
    }

    /// `handleDrawElement`, for the row at `pos` of `len`.
    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        pos: usize,
        len: usize,
    ) {
        let Some(profile) = cx.ctx.cb.profiles.get(self.profile) else {
            return;
        };
        let not_editable = profile.not_editable;
        let name = profile.name.to_uppercase();
        let active = cx.ctx.cb.active == Some(self.profile);
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        let right = x + w - if not_editable { 0 } else { 30 };
        let sf = cx
            .ctx
            .cb
            .scale_factor(cx.ctx.settings.gui_scale, cx.ctx.resolution().scale_factor);
        let mx = mouse_x as f32;
        let hover = mx > (x + 12) as f32 / sf
            && mx < right as f32 / sf
            && self.is_mouse_inside(cx, mouse_x, mouse_y);
        let n3 = 75;
        let dark = cx.dark();
        gui_rect_i(
            l,
            x,
            y + h - 1,
            x + w,
            y + h,
            pick(dark, DARK_DULL_TEXT, LIGHT_DULL_TEXT),
        );
        if hover {
            if self.animation < n3 {
                let f = cx.fps_transition_speed(790.0);
                self.animation = ((self.animation as f32 + f) as i32).min(n3);
            }
        } else if self.animation > 0 {
            let f = cx.fps_transition_speed(790.0);
            self.animation = if self.animation as f32 - f < 0.0 {
                0
            } else {
                (self.animation as f32 - f) as i32
            };
        }
        if self.animation > 0 {
            let f = self.animation as f32 / n3 as f32 * 100.0;
            let top = (y as f32 + (h as f32 - h as f32 * f / 100.0)) as i32;
            gui_rect_i(l, x + 12, top, right, y + h, HIGHLIGHT);
        }
        let z = Zones::at(&self.b, mouse_x, mouse_y);
        let d = if dark { 1.0 } else { 0.0 };
        l.set_color(d, d, d, 0.35);
        let f3 = 2.5;
        let arrow = cx.ctx.texture(&icon("right.png"));
        if !not_editable {
            let mut up = false;
            let mut down = false;
            if pos != 0 && pos > 1 {
                up = true;
                l.push();
                if z.up {
                    l.set_color(d, d, d, 0.65);
                }
                l.translate((x + 6) as f32 - f3, y as f32 + 7.0, 0.0);
                l.rotate(-90.0, 0.0, 0.0, 1.0);
                render_icon(l, arrow, f3, -1.0, 0.0);
                l.pop();
                l.set_color(d, d, d, 0.35);
            }
            if pos != len - 1 {
                down = true;
                l.push();
                if z.down {
                    l.set_color(d, d, d, 0.65);
                }
                l.translate((x + 6) as f32 + f3, y as f32 + 7.0, 0.0);
                l.rotate(90.0, 0.0, 0.0, 1.0);
                render_icon(l, arrow, f3, 2.0, 0.0);
                l.pop();
            }
            if !up && !down {
                render_icon(l, arrow, 2.5, (x + 4) as f32, y as f32 + 6.0);
            }
        } else {
            render_icon(l, arrow, 2.5, (x + 4) as f32, y as f32 + 6.0);
        }
        let fonts = cx.ctx.fonts;
        let text2 = pick(dark, DARK_DULL_TEXT_2, LIGHT_DULL_TEXT_2);
        if active {
            fonts
                .play_bold_18
                .draw(l, &name, x as f32 + 16.0, (y + 3) as f32, text2);
            fonts.play_regular_14.draw(
                l,
                " (Active)",
                x as f32 + 17.0 + fonts.play_bold_18.string_width(&name) as f32,
                y as f32 + 4.0,
                pick(dark, DARK_DULL_TEXT_4, LIGHT_DULL_TEXT_4),
            );
        } else {
            fonts
                .play_regular_16
                .draw(l, &name, x as f32 + 16.0, y as f32 + 3.5, text2);
        }
        if !not_editable {
            let p = z.pencil;
            l.set_color(
                if p { 0.0 } else { 1.170_731_7 * 0.213_541_67 },
                if p { 0.0 } else { 0.101_648_346 * 2.459_459_5 },
                if p {
                    0.488_764_02 * 1.022_988_6
                } else {
                    0.564_705_9 * 0.442_708_3
                },
                0.567_567_6 * 1.145_238,
            );
            let pencil = cx.ctx.texture(&icon("pencil-64.png"));
            render_icon(
                l,
                pencil,
                5.0,
                (x + w - 26) as f32,
                y as f32 + 5.191_666_6 * 0.674_157_3,
            );
            let dl = z.delete;
            l.set_color(
                if dl {
                    1.418_181_8 * 0.564_102_6
                } else {
                    0.968_75 * 0.258_064_5
                },
                if dl { 0.0 } else { 0.175_531_92 * 1.424_242_4 },
                if dl { 0.0 } else { 15.250_001 * 0.016_393_442 },
                0.444_444_45 * 1.4625,
            );
            let delete = cx.ctx.texture(&icon("delete-64.png"));
            render_icon(
                l,
                delete,
                5.0,
                (x + w - 13) as f32,
                y as f32 + 0.765_306_1 * 4.573_333_3,
            );
        }
    }
}

/// A row for every profile, sorted by `loadProfiles`' comparator: a first
/// argument named "default" compares equal to anything, otherwise the
/// lower `index` goes first and anything else after. It breaks the
/// `Comparator` contract, so the order is the one TimSort leaves.
pub fn sorted_rows(cb: &Cb, scale: f32) -> Vec<ProfileElement> {
    let mut rows: Vec<ProfileElement> = (0..cb.profiles.len())
        .map(|p| ProfileElement::new(p, scale))
        .collect();
    let result = timsort::sort(&mut rows, |a, b| {
        let (a, b) = (&cb.profiles[a.profile], &cb.profiles[b.profile]);
        if java_equals_ignore_case(&a.name, "default") {
            0
        } else if a.index < b.index {
            -1
        } else {
            1
        }
    });
    // Java's loading thread would die here with the list as TimSort left
    // it.
    if let Err(e) = result {
        tracing::error!("couldn't sort the profiles: {e}");
    }
    rows
}

/// The first half of `loadProfiles`: every `.cfg` file in the profiles
/// folder that no profile is named after (by its exact name) becomes a
/// profile, in the order the folder lists them.
pub fn add_profile_files(cb: &mut Cb) {
    let Ok(dir) = std::fs::read_dir(cb.profiles_dir()) else {
        return;
    };
    for entry in dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".cfg") {
            continue;
        }
        if cb
            .profiles
            .iter()
            .any(|p| name == format!("{}.cfg", p.name))
        {
            continue;
        }
        cb.profiles
            .push(Profile::new(&name.replace(".cfg", ""), false));
    }
}

/// The arrows: profile `rows[r]` and the one at `other` change places,
/// and their `index`es say so.
pub fn swap_rows(cb: &mut Cb, rows: &mut [ProfileElement], r: usize, other: usize) {
    cb.profiles[rows[r].profile].index = other as i32;
    cb.profiles[rows[other].profile].index = r as i32;
    rows.swap(r, other);
}

/// The delete icon on `rows[r]`: the active profile gives way to the
/// first, then the file `profiles/<name in lower case>.cfg` is deleted
/// and, if it was, the profile and its row go.
pub fn delete_row(cb: &mut Cb, rows: &mut Vec<ProfileElement>, r: usize) {
    let p = rows[r].profile;
    if cb.active == Some(p) {
        cb.active = Some(0);
        let first = cb.profiles[0].name.clone();
        cb.read_profile(&first);
        // `keystrokesMod.updateKeyElements()`: Key Strokes lays its keys
        // out again whenever their layout changes.
    }
    let dir = cb.profiles_dir();
    // CheatBreaker throws when the folder can't be made.
    if !(dir.exists() || std::fs::create_dir_all(&dir).is_ok()) {
        return;
    }
    let file = dir.join(format!("{}.cfg", cb.profiles[p].name.to_lowercase()));
    if file.exists() && std::fs::remove_file(&file).is_ok() {
        cb.profiles.remove(p);
        if let Some(a) = cb.active.filter(|&a| a > p) {
            cb.active = Some(a - 1);
        }
        rows.remove(r);
        for row in rows.iter_mut().filter(|row| row.profile > p) {
            row.profile -= 1;
        }
    }
}

/// A click on another profile's row: the active one is saved, then the
/// profile is read and becomes active.
pub fn select_profile(cb: &mut Cb, p: usize) {
    if let Some(name) = cb.active_profile().map(|a| a.name.clone()) {
        cb.write_profile(&name);
    }
    cb.active = Some(p);
    let name = cb.profiles[p].name.clone();
    cb.read_profile(&name);
}

/// Whether the mouse is on "ADD NEW PROFILE", under the rows that end at
/// `scroll_height`.
fn add_hovered(b: &Bounds, sh: i32, sa: i32, mouse_x: i32, mouse_y: i32) -> bool {
    let Bounds {
        x,
        y,
        width: w,
        scale: s,
        ..
    } = *b;
    let (mx, my) = (mouse_x as f32, mouse_y as f32);
    mx > (x + w - 92) as f32 * s
        && mx < (x + w - 6) as f32 * s
        && my > (y + sh - 10 + sa) as f32 * s
        && my < (y + sh + 3 + sa) as f32 * s
}

/// `ProfilesListElement`.
pub struct ProfilesListElement {
    pub b: Bounds,
    pub scroll: Scroll,
    /// `profileList`, in the order shown.
    pub rows: Vec<ProfileElement>,
    /// `openProfilesFolderButton`.
    folder: ButtonElement,
    /// `loadProfiles` waits for the next draw or click.
    reload: bool,
}

impl ProfilesListElement {
    /// `new ProfilesListElement(scale, x, y, width, height)`.
    pub fn new(cb: &Cb, scale: f32, x: i32, y: i32, width: i32, height: i32) -> Self {
        let mut b = Bounds::new(scale);
        b.set_dimensions(x, y, width, height);
        let mut p = ProfilesListElement {
            b,
            scroll: Scroll::new(x, y),
            rows: Vec::new(),
            folder: ButtonElement::with_font(
                FontId::PlayBold18,
                None,
                "Open Profiles Folder",
                x + width - 120,
                y + height + 4,
                110,
                28,
                jc(-12418828),
                scale,
            ),
            reload: false,
        };
        p.load_profiles(cb);
        p
    }

    /// `loadProfiles`: the rows of the profiles known now; the profiles
    /// folder is read when the panel is next drawn or clicked.
    pub fn load_profiles(&mut self, cb: &Cb) {
        self.rows = sorted_rows(cb, self.b.scale);
        self.reload = true;
    }

    /// The rest of `loadProfiles`, if it is due.
    fn finish_loading(&mut self, cb: &mut Cb) {
        if std::mem::take(&mut self.reload) {
            add_profile_files(cb);
            self.rows = sorted_rows(cb, self.b.scale);
        }
    }

    /// `ProfileElement.handleMouseClick` for `rows[r]`.
    fn row_click(&mut self, cx: &mut ElemCtx, r: usize, mouse_x: i32, mouse_y: i32) {
        let p = self.rows[r].profile;
        let Some(editable) = cx.ctx.cb.profiles.get(p).map(|p| !p.not_editable) else {
            return;
        };
        let z = Zones::at(&self.rows[r].b, mouse_x, mouse_y);
        if editable && (z.up || z.down) {
            if z.up && r != 0 && r > 1 {
                cx.ctx.play("gui.button.press");
                swap_rows(cx.ctx.cb, &mut self.rows, r, r - 1);
            }
            if z.down && r != self.rows.len() - 1 {
                cx.ctx.play("gui.button.press");
                swap_rows(cx.ctx.cb, &mut self.rows, r, r + 1);
            }
        } else if editable && z.delete {
            cx.ctx.play("gui.button.press");
            delete_row(cx.ctx.cb, &mut self.rows, r);
        } else if editable && z.pencil {
            cx.ctx.play("gui.button.press");
            cx.request(Request::Open(Box::new(ProfileCreatorGui::rename(
                p,
                self.rows[r].b.scale,
            ))));
        } else if cx.ctx.cb.active != Some(p) {
            cx.ctx.play("gui.button.press");
            select_profile(cx.ctx.cb, p);
            // `ingameGUI.getChatGUI().func_146245_b()`: the chat wraps its
            // lines again, to the new profile's Chat mod.
            cx.ctx.cb.chat_refresh = true;
        }
    }
}

impl Element for ProfilesListElement {
    fn bounds(&self) -> &Bounds {
        &self.b
    }

    fn bounds_mut(&mut self) -> &mut Bounds {
        &mut self.b
    }

    fn draw(
        &mut self,
        l: &mut DrawList,
        cx: &mut ElemCtx,
        mouse_x: i32,
        mouse_y: i32,
        partial: f32,
    ) {
        let saved = l.color();
        self.finish_loading(cx.ctx.cb);
        let Bounds {
            x,
            y,
            width: w,
            height: h,
            ..
        } = self.b;
        let dark = cx.dark();
        round_rect(
            l,
            x as f64,
            y as f64,
            (x + w) as f64,
            (y + h + 2) as f64,
            8.0,
            pick(dark, DARK_BACKGROUND_4, LIGHT_BACKGROUND_4),
        );
        let inside = self.is_mouse_inside(cx, mouse_x, mouse_y);
        self.scroll.begin(l, &self.b, inside);
        self.scroll.scroll_height = 15;
        let len = self.rows.len();
        for (i, row) in self.rows.iter_mut().enumerate() {
            row.b
                .set_dimensions(x + 4, y + 4 + i as i32 * 18, w - 12, 18);
            row.b.y_offset = self.scroll.scroll_amount;
            row.draw(l, cx, mouse_x, mouse_y, i, len);
            self.scroll.scroll_height += row.b.height;
        }
        let sh = self.scroll.scroll_height;
        let hovering = add_hovered(&self.b, sh, self.scroll.scroll_amount, mouse_x, mouse_y);
        l.set_color(
            if hovering { 0.0 } else { 0.25 },
            if hovering { 0.8 } else { 0.25 },
            if hovering { 0.0 } else { 0.25 },
            0.65,
        );
        let plus = cx.ctx.texture(&icon("plus-64.png"));
        render_icon(l, plus, 3.5, (x + w - 15) as f32, (y + sh) as f32 - 6.5);
        let text = format!(
            "{}ADD NEW PROFILE",
            if hovering {
                "(COPIES CURRENT PROFILE) "
            } else {
                ""
            }
        );
        let font = &cx.ctx.fonts.ubuntu_medium_16;
        font.draw(
            l,
            &text,
            (x + w - 17 - font.string_width(&text)) as f32,
            (y + sh) as f32 - 7.5,
            if hovering {
                0x7F00_7F00
            } else {
                pick(dark, DARK_TEXT_6, LIGHT_TEXT_6)
            },
        );
        self.scroll.scroll_height += 10;
        self.folder.b.y_offset = self.scroll.scroll_amount;
        self.folder
            .set_dimensions(x + w - 130, y + self.scroll.scroll_height, 125, 20);
        self.folder.draw(l, cx, mouse_x, mouse_y, partial);
        self.scroll
            .end(l, &self.b, mouse_x, mouse_y, cx.ctx.mouse_down[0]);
        l.set_color(saved[0], saved[1], saved[2], saved[3]);
    }

    fn mouse_click(&mut self, cx: &mut ElemCtx, mouse_x: i32, mouse_y: i32, button: i32) {
        self.finish_loading(cx.ctx.cb);
        if self.folder.is_mouse_inside(cx, mouse_x, mouse_y) {
            cx.ctx.play("gui.button.press");
            // `Desktop.open` refuses a folder that is not there.
            let dir = cx.ctx.cb.profiles_dir();
            if dir.exists() {
                crate::gui::shaders::open_folder(&dir);
            }
            return;
        }
        if let Some(r) =
            (0..self.rows.len()).find(|&r| self.rows[r].is_mouse_inside(cx, mouse_x, mouse_y))
        {
            self.row_click(cx, r, mouse_x, mouse_y);
            return;
        }
        // The rows' height and the 10 under them.
        let sh = self.scroll.scroll_height - 10;
        if add_hovered(&self.b, sh, self.scroll.scroll_amount, mouse_x, mouse_y) {
            cx.ctx.play("gui.button.press");
            cx.request(Request::Open(Box::new(ProfileCreatorGui::new(
                self.b.scale,
            ))));
        }
        self.scroll.mouse_click(&self.b, mouse_x, mouse_y, button);
    }

    fn on_scroll(&mut self, n: i32) {
        self.scroll.wheel(&self.b, n);
    }
}

impl ScrollPanel for ProfilesListElement {
    fn scroll(&self) -> &Scroll {
        &self.scroll
    }

    fn scroll_mut(&mut self) -> &mut Scroll {
        &mut self.scroll
    }

    fn has_settings(&self, _cb: &Cb, _module: usize) -> bool {
        true
    }

    fn module_mouse_click(&mut self, _cx: &mut ElemCtx, _module: usize) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::hud_editor::profile_creator::{Outcome, submit};

    fn temp_cb(tag: &str) -> (Cb, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("cb-profiles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cb = Cb::new(&dir);
        cb.load();
        (cb, dir)
    }

    fn order(cb: &Cb, rows: &[ProfileElement]) -> Vec<String> {
        rows.iter()
            .map(|r| cb.profiles[r.profile].name.clone())
            .collect()
    }

    #[test]
    fn rows_sort_by_index_after_default() {
        let mut cb = Cb::new(std::path::Path::new("."));
        cb.profiles = vec![
            Profile::new("default", true),
            Profile::new("A", false),
            Profile::new("B", false),
        ];
        cb.profiles[1].index = 2;
        cb.profiles[2].index = 1;
        assert_eq!(order(&cb, &sorted_rows(&cb, 0.5)), ["default", "B", "A"]);
        // Equal indexes keep the order the profiles were found in.
        let names = ["default", "x", "y", "z"];
        cb.profiles = names
            .iter()
            .map(|n| Profile::new(n, *n == "default"))
            .collect();
        assert_eq!(order(&cb, &sorted_rows(&cb, 0.5)), names);
        // "default" compares equal to anything, so it stays where it is.
        cb.profiles = vec![Profile::new("A", false), Profile::new("default", true)];
        cb.profiles[0].index = 5;
        assert_eq!(order(&cb, &sorted_rows(&cb, 0.5)), ["A", "default"]);
    }

    #[test]
    fn profile_files_are_added_once() {
        let (mut cb, dir) = temp_cb("files");
        let pd = cb.profiles_dir();
        std::fs::create_dir_all(&pd).unwrap();
        cb.profiles.push(Profile::new("Known", false));
        for f in ["Known.cfg", "known.cfg.bak", "notes.txt", "pvp.cfg"] {
            std::fs::write(pd.join(f), b"").unwrap();
        }
        add_profile_files(&mut cb);
        let names: Vec<String> = cb.profiles.iter().map(|p| p.name.clone()).collect();
        assert_eq!(names.iter().filter(|n| *n == "Known").count(), 1);
        assert!(names.contains(&"pvp".to_string()));
        assert!(
            !names
                .iter()
                .any(|n| n.contains("notes") || n.contains("bak"))
        );
        add_profile_files(&mut cb);
        assert_eq!(cb.profiles.len(), names.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_arrows_swap_indexes() {
        let mut cb = Cb::new(std::path::Path::new("."));
        cb.profiles = vec![
            Profile::new("default", true),
            Profile::new("a", false),
            Profile::new("b", false),
        ];
        let mut rows = sorted_rows(&cb, 0.5);
        swap_rows(&mut cb, &mut rows, 2, 1);
        assert_eq!(order(&cb, &rows), ["default", "b", "a"]);
        assert_eq!((cb.profiles[1].index, cb.profiles[2].index), (2, 1));
        // The new indexes keep the order on the next load.
        assert_eq!(order(&cb, &sorted_rows(&cb, 0.5)), ["default", "b", "a"]);
    }

    #[test]
    fn deleting_removes_the_file_and_the_row() {
        let (mut cb, dir) = temp_cb("delete");
        assert_eq!(submit(&mut cb, None, "first"), Outcome::Done);
        assert_eq!(submit(&mut cb, None, "second"), Outcome::Done);
        let mut rows = sorted_rows(&cb, 0.5);
        assert_eq!(order(&cb, &rows), ["default", "first", "second"]);
        // Deleting a profile before the active one keeps it active.
        delete_row(&mut cb, &mut rows, 1);
        assert!(!cb.profile_path("first").exists());
        assert_eq!(order(&cb, &rows), ["default", "second"]);
        assert_eq!(cb.active_profile().map(|p| p.name.as_str()), Some("second"));
        assert_eq!(rows[1].profile, 1);
        // Deleting the active one goes back to "default".
        delete_row(&mut cb, &mut rows, 1);
        assert_eq!(cb.active, Some(0));
        assert_eq!(order(&cb, &rows), ["default"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_profile_without_its_file_stays() {
        let (mut cb, dir) = temp_cb("nofile");
        assert_eq!(submit(&mut cb, None, "kept"), Outcome::Done);
        std::fs::remove_file(cb.profile_path("kept")).unwrap();
        let mut rows = sorted_rows(&cb, 0.5);
        delete_row(&mut cb, &mut rows, 1);
        // The active profile still gave way.
        assert_eq!(cb.active, Some(0));
        assert_eq!(order(&cb, &rows), ["default", "kept"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn selecting_saves_the_active_profile_first() {
        let (mut cb, dir) = temp_cb("select");
        assert_eq!(submit(&mut cb, None, "mine"), Outcome::Done);
        let mine = cb.active.unwrap();
        let i = 0;
        let enabled = !cb.modules[i].enabled;
        cb.modules[i].enabled = enabled;
        select_profile(&mut cb, 0);
        assert_eq!(cb.modules[i].enabled, cb.modules[i].default_state);
        select_profile(&mut cb, mine);
        assert_eq!(cb.active, Some(mine));
        assert_eq!(cb.modules[i].enabled, enabled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn row_zones() {
        let mut b = Bounds::new(0.5);
        b.set_dimensions(100, 50, 200, 18);
        // The delete icon: 141.5 to 149 across, 25 to 34 down.
        assert!(Zones::at(&b, 145, 30).delete);
        assert!(!Zones::at(&b, 145, 30).pencil);
        // The pencil: 135 to 143.5; both under 141.5 to 143.5.
        assert_eq!(
            Zones::at(&b, 140, 30),
            Zones {
                pencil: true,
                ..Zones::default()
            }
        );
        let both = Zones::at(&b, 142, 30);
        assert!(both.delete && both.pencil);
        // The arrows: 50 to 56 across; the upper half takes 29.5.
        assert!(Zones::at(&b, 53, 25).up);
        assert!(Zones::at(&b, 53, 29).up);
        assert!(Zones::at(&b, 53, 30).down);
        assert!(!Zones::at(&b, 53, 34).down);
        b.y_offset = -10;
        assert!(Zones::at(&b, 53, 21).up);
        assert!(Zones::at(&b, 53, 26).down);
    }

    #[test]
    fn add_new_profile_is_under_the_rows() {
        let mut b = Bounds::new(1.0);
        b.set_dimensions(0, 0, 370, 200);
        // Three rows: 15 + 3 × 18.
        let sh = 69;
        assert!(add_hovered(&b, sh, 0, 300, 65));
        assert!(!add_hovered(&b, sh, 0, 300, 59));
        assert!(!add_hovered(&b, sh, 0, 278, 65));
        assert!(add_hovered(&b, sh, -20, 300, 45));
    }
}
