//! `GuiControls` with its `GuiKeyBindingList`.

use super::options_screens::{Clicked, Control, Controls, save};
use super::widgets::{Button, SlotList, SlotSource, View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::keys::{self, KEY_BINDINGS, KeyBinding};
use crate::options::Opt;
use mc_render::DrawList;

/// `GuiControls.field_146492_g`.
const OPTIONS: [Opt; 3] = [Opt::InvertMouse, Opt::Sensitivity, Opt::Touchscreen];

/// A row of `GuiKeyBindingList`.
#[derive(Debug, Clone)]
enum Row {
    /// `CategoryEntry`: the translated category.
    Category(String),
    /// `KeyEntry`: a binding and its translated description.
    Key(KeyBinding, String),
}

/// `GuiControls`.
pub struct ControlsScreen {
    view: View,
    rows: Vec<Row>,
    /// `field_148188_n`: the widest description.
    desc_width: i32,
    list: SlotList,
    controls: Controls,
    /// `field_146491_f`: the binding waiting for a key.
    selected: Option<KeyBinding>,
    /// `field_152177_g`: when a key press was last bound.
    bound_at: i64,
}

impl ControlsScreen {
    pub fn new() -> Self {
        ControlsScreen {
            view: View::default(),
            rows: Vec::new(),
            desc_width: 0,
            list: SlotList::new(0, 0, 0, 0, 20),
            controls: Controls::default(),
            selected: None,
            bound_at: 0,
        }
    }

    /// `GuiKeyBindingList`'s constructor: sorted bindings with a category
    /// row before each new category.
    fn build_rows(&mut self, ctx: &Ctx) {
        self.rows.clear();
        self.desc_width = 0;
        let mut last: Option<&str> = None;
        for k in keys::sorted(ctx.i18n) {
            if last != Some(k.category) {
                last = Some(k.category);
                self.rows.push(Row::Category(ctx.tr(k.category)));
            }
            let desc = ctx.tr(k.description);
            self.desc_width = self.desc_width.max(ctx.fonts.vanilla.string_width(&desc));
            self.rows.push(Row::Key(k, desc));
        }
    }

    /// Set the selected binding's code, save, and clear the selection
    /// (`setKeyCodeSave` + `resetKeyBindingArrayAndHash`).
    fn assign(&mut self, ctx: &mut Ctx, code: i32) {
        if let Some(k) = self.selected.take() {
            k.set_code(ctx.settings, code);
            save(ctx);
        }
    }

    fn all_default(ctx: &Ctx) -> bool {
        KEY_BINDINGS
            .iter()
            .all(|k| k.code(ctx.settings) == k.default)
    }
}

impl Default for ControlsScreen {
    fn default() -> Self {
        Self::new()
    }
}

/// The key button (`field_148280_d`) and reset button (`field_148281_e`)
/// of a key row at `(x, y)`.
fn row_buttons(ctx: &Ctx, k: &KeyBinding, x: i32, y: i32) -> (Button, Button) {
    let key = Button::new(0, x + 105, y, 75, 18, String::new());
    let mut reset = Button::new(0, x + 190, y, 50, 18, ctx.tr("controls.reset"));
    reset.enabled = k.code(ctx.settings) != k.default;
    (key, reset)
}

/// The key button's label (`KeyEntry.func_148279_a`).
fn key_label(ctx: &Ctx, k: &KeyBinding, selected: bool) -> String {
    let code = k.code(ctx.settings);
    let name = keys::display_string(code, ctx.i18n);
    let conflict = code != 0
        && KEY_BINDINGS
            .iter()
            .any(|o| o != k && o.code(ctx.settings) == code);
    if selected {
        format!("§f> §e{name}§f <")
    } else if conflict {
        format!("§c{name}")
    } else {
        name
    }
}

struct RowList<'a> {
    rows: &'a [Row],
    desc_width: i32,
    width: i32,
    selected: Option<KeyBinding>,
}

impl SlotSource for RowList<'_> {
    fn size(&self) -> usize {
        self.rows.len()
    }

    /// `GuiListExtended.isSelected` is always false.
    fn is_selected(&self, _index: usize) -> bool {
        false
    }

    fn draw_slot(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        i: usize,
        x: i32,
        y: i32,
        h: i32,
        mx: i32,
        my: i32,
    ) {
        let fh = 9;
        match &self.rows[i] {
            Row::Category(name) => {
                let f = &ctx.fonts.vanilla;
                let w = f.string_width(name);
                f.draw(
                    l,
                    name,
                    (self.width / 2 - w / 2) as f32,
                    (y + h - fh - 1) as f32,
                    0xFFFFFF,
                );
            }
            Row::Key(k, desc) => {
                ctx.fonts.vanilla.draw(
                    l,
                    desc,
                    (x + 90 - self.desc_width) as f32,
                    (y + h / 2 - fh / 2) as f32,
                    0xFFFFFF,
                );
                let (mut key, reset) = row_buttons(ctx, k, x, y);
                reset.draw(l, ctx, mx, my);
                key.text = key_label(ctx, k, self.selected == Some(*k));
                key.draw(l, ctx, mx, my);
            }
        }
    }
}

impl Screen for ControlsScreen {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.build_rows(ctx);
        let scroll = self.list.amount_scrolled;
        self.list = SlotList::new(w, h, 63, h - 32, 20);
        self.list.list_w = 220 + 32;
        self.list.bar_offset = 124 + 15;
        self.list.show_selection_box = false;
        self.list.amount_scrolled = scroll;
        let mut c = vec![
            Control::button(200, w / 2 - 155, h - 29, 150, 20, ctx.tr("gui.done")),
            Control::button(
                201,
                w / 2 - 155 + 160,
                h - 29,
                150,
                20,
                ctx.tr("controls.resetAll"),
            ),
        ];
        for (i, o) in OPTIONS.iter().enumerate() {
            let i = i as i32;
            c.push(Control::option(
                ctx,
                *o,
                w / 2 - 155 + i % 2 * 160,
                18 + 24 * (i >> 1),
            ));
        }
        self.controls = Controls(c);
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let mut src = RowList {
            rows: &self.rows,
            desc_width: self.desc_width,
            width: w,
            selected: self.selected,
        };
        self.list.draw(&mut l, ctx, &mut src, mx, my);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &ctx.tr("controls.title"), w / 2, 8, 0xFFFFFF);
        let defaults = Self::all_default(ctx);
        if let Some(b) = self.controls.get_mut(201) {
            b.enabled = !defaults;
        }
        self.controls.draw(&mut l, ctx, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if self.selected.is_some() {
            self.assign(ctx, -100 + button as i32);
            return Action::None;
        }
        if button != 0 {
            return Action::None;
        }
        // GuiListExtended.func_148179_a: the entry under the mouse takes
        // presses on its buttons, which stops the list from dragging.
        if let Some((i, rx, ry)) = self.list.entry_at(self.rows.len(), mx, my)
            && let Row::Key(k, _) = &self.rows[i]
        {
            let k = *k;
            let (key, reset) = row_buttons(ctx, &k, mx - rx, my - ry);
            if key.pressed(mx, my) {
                ctx.play("gui.button.press");
                self.selected = Some(k);
                self.list.enabled = false;
                return Action::None;
            }
            if reset.pressed(mx, my) {
                ctx.play("gui.button.press");
                k.set_code(ctx.settings, k.default);
                save(ctx);
                self.list.enabled = false;
                return Action::None;
            }
        }
        match self.controls.click(ctx, mx, my, 1) {
            Some(Clicked::Button(200)) => Action::Back,
            Some(Clicked::Button(201)) => {
                for k in &KEY_BINDINGS {
                    k.set_code(ctx.settings, k.default);
                }
                Action::None
            }
            Some(_) => Action::None,
            None => {
                self.list.click(mx, my);
                Action::None
            }
        }
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, _mouse: (f32, f32), button: u32) -> Action {
        if button == 0 {
            self.controls.release(ctx);
        }
        Action::None
    }

    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, delta: f32) {
        self.list.scroll(delta);
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, _ch: Option<char>) -> Action {
        if self.selected.is_some() {
            let code = if ctx.key_code == 1 { 0 } else { ctx.key_code };
            self.assign(ctx, code);
            self.bound_at = ctx.now;
            Action::None
        } else if key == Key::Escape {
            Action::CloseAll
        } else {
            Action::None
        }
    }

    fn key_bound_at(&self) -> Option<i64> {
        Some(self.bound_at)
    }
}
