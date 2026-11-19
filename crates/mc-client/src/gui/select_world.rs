//! `GuiSelectWorld`, `GuiYesNo` and `GuiRenameWorld`.

use super::widgets::{Button, SlotList, SlotSource, TextField, View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::saves::{self, SaveSummary};
use mc_render::DrawList;

/// Draw a screen's buttons (`GuiScreen.drawScreen`).
pub fn draw_buttons(l: &mut DrawList, ctx: &mut Ctx, buttons: &[Button], mx: i32, my: i32) {
    for b in buttons {
        b.draw(l, ctx, mx, my);
    }
}

/// `GuiScreen.mouseClicked` for buttons: the first pressed button, after
/// playing the click sound.
pub fn pressed_button(
    ctx: &mut Ctx,
    buttons: &[Button],
    mx: i32,
    my: i32,
    button: u32,
) -> Option<i32> {
    if button != 0 {
        return None;
    }
    let b = buttons.iter().find(|b| b.pressed(mx, my))?;
    ctx.play("gui.button.press");
    Some(b.id)
}

struct WorldList<'a> {
    saves: &'a [SaveSummary],
    selected: Option<usize>,
    world: String,
    conversion: String,
    modes: [String; 3],
    hardcore: String,
    cheats: String,
}

impl SlotSource for WorldList<'_> {
    fn size(&self) -> usize {
        self.saves.len()
    }

    fn is_selected(&self, i: usize) -> bool {
        self.selected == Some(i)
    }

    fn draw_slot(
        &mut self,
        l: &mut DrawList,
        ctx: &mut Ctx,
        i: usize,
        x: i32,
        y: i32,
        _h: i32,
        _mx: i32,
        _my: i32,
    ) {
        let s = &self.saves[i];
        let name = if s.display_name.is_empty() {
            format!("{} {}", self.world, i + 1)
        } else {
            s.display_name.clone()
        };
        let detail = format!("{} ({})", s.file_name, saves::format_date(s.last_played));
        let mode = if s.requires_conversion {
            format!("{} ", self.conversion)
        } else {
            let mut m = self
                .modes
                .get(s.game_type as usize)
                .cloned()
                .unwrap_or_default();
            if s.hardcore {
                m = format!("\u{a7}4{}\u{a7}r", self.hardcore);
            }
            if s.cheats {
                m = format!("{m}, {}", self.cheats);
            }
            m
        };
        let f = &ctx.fonts.vanilla;
        f.draw_with_shadow(l, &name, (x + 2) as f32, (y + 1) as f32, 0xFFFFFF);
        f.draw_with_shadow(l, &detail, (x + 2) as f32, (y + 12) as f32, 0x808080);
        f.draw_with_shadow(l, &mode, (x + 2) as f32, (y + 22) as f32, 0x808080);
    }
}

/// `GuiSelectWorld`.
pub struct SelectWorld {
    view: View,
    saves: Vec<SaveSummary>,
    selected: Option<usize>,
    list: SlotList,
    buttons: Vec<Button>,
    title: String,
    /// `field_146643_x`: a delete confirmation is open.
    deleting: bool,
    loading: bool,
    /// A double click seen while drawing, started on the next event.
    pending_play: Option<usize>,
    saves_dir: std::path::PathBuf,
}

impl SelectWorld {
    pub fn new() -> Self {
        SelectWorld {
            view: View::default(),
            saves: Vec::new(),
            selected: None,
            list: SlotList::new(0, 0, 0, 0, 36),
            buttons: Vec::new(),
            title: String::new(),
            deleting: false,
            loading: false,
            pending_play: None,
            saves_dir: Default::default(),
        }
    }

    fn refresh(&mut self, ctx: &Ctx) {
        self.saves = saves::list_saves(&saves::saves_dir(ctx.game_dir));
        self.selected = None;
    }

    fn display_name(&self, ctx: &Ctx, i: usize) -> String {
        match self.saves.get(i) {
            Some(s) if !s.display_name.is_empty() => s.display_name.clone(),
            _ => format!("{} {}", ctx.tr("selectWorld.world"), i + 1),
        }
    }

    fn set_selection(&mut self, i: Option<usize>) {
        self.selected = i.filter(|i| *i < self.saves.len());
        let ok = self.selected.is_some();
        for b in &mut self.buttons {
            if matches!(b.id, 1 | 2 | 6 | 7) {
                b.enabled = ok;
            }
        }
    }

    /// `func_146615_e`: start the world.
    fn play(&mut self, i: usize) -> Action {
        if self.loading {
            return Action::None;
        }
        let Some(s) = self.saves.get(i) else {
            return Action::None;
        };
        self.loading = true;
        Action::LoadWorld(self.saves_dir.join(&s.file_name))
    }

    fn action(&mut self, ctx: &mut Ctx, id: i32) -> Action {
        match (id, self.selected) {
            (2, Some(i)) => {
                self.deleting = true;
                let name = self.display_name(ctx, i);
                Action::Open(Box::new(YesNo::new(
                    ctx.tr("selectWorld.deleteQuestion"),
                    format!("'{name}' {}", ctx.tr("selectWorld.deleteWarning")),
                    ctx.tr("selectWorld.deleteButton"),
                    ctx.tr("gui.cancel"),
                    i as i32,
                )))
            }
            (1, Some(i)) => self.play(i),
            (3, _) => super::screens::create_world(None),
            (6, Some(i)) => {
                Action::Open(Box::new(RenameWorld::new(self.saves[i].file_name.clone())))
            }
            (7, Some(i)) => super::screens::create_world(Some(self.saves[i].file_name.clone())),
            (0, _) => Action::Back,
            _ => Action::None,
        }
    }
}

impl Default for SelectWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for SelectWorld {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.title = ctx.tr("selectWorld.title");
        self.saves_dir = saves::saves_dir(ctx.game_dir);
        let selected = self.selected;
        self.refresh(ctx);
        let scroll = self.list.amount_scrolled;
        self.list = SlotList::new(w, h, 32, h - 64, 36);
        self.list.amount_scrolled = scroll;
        self.buttons = vec![
            Button::new(
                1,
                w / 2 - 154,
                h - 52,
                150,
                20,
                ctx.tr("selectWorld.select"),
            ),
            Button::new(3, w / 2 + 4, h - 52, 150, 20, ctx.tr("selectWorld.create")),
            Button::new(6, w / 2 - 154, h - 28, 72, 20, ctx.tr("selectWorld.rename")),
            Button::new(2, w / 2 - 76, h - 28, 72, 20, ctx.tr("selectWorld.delete")),
            Button::new(7, w / 2 + 4, h - 28, 72, 20, ctx.tr("selectWorld.recreate")),
            Button::new(0, w / 2 + 82, h - 28, 72, 20, ctx.tr("gui.cancel")),
        ];
        // Re-selecting after a rename keeps the row (vanilla clears it).
        self.set_selection(selected.filter(|_| false));
        self.loading = false;
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        let mut src = WorldList {
            saves: &self.saves,
            selected: self.selected,
            world: ctx.tr("selectWorld.world"),
            conversion: ctx.tr("selectWorld.conversion"),
            modes: [
                ctx.tr("gameMode.survival"),
                ctx.tr("gameMode.creative"),
                ctx.tr("gameMode.adventure"),
            ],
            hardcore: ctx.tr("gameMode.hardcore"),
            cheats: ctx.tr("selectWorld.cheats"),
        };
        let clicked = self.list.draw(&mut l, ctx, &mut src, mx, my);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &self.title, w / 2, 20, 0xFFFFFF);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
        if let Some(c) = clicked {
            self.set_selection(Some(c.index));
            if c.double {
                // A double click starts the world; the action is applied on
                // the next click event, as the list reports it from draw.
                self.pending_play = Some(c.index);
            }
        }
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if let Some(id) = pressed_button(ctx, &self.buttons, mx, my, button) {
            return self.action(ctx, id);
        }
        if button == 0 {
            self.list.click(mx, my);
        }
        Action::None
    }

    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, delta: f32) {
        self.list.scroll(delta);
    }

    fn confirm(&mut self, ctx: &mut Ctx, result: bool, id: i32) -> Action {
        if self.deleting {
            self.deleting = false;
            if result {
                if let Some(s) = self.saves.get(id as usize)
                    && let Err(e) =
                        saves::delete_world(&saves::saves_dir(ctx.game_dir), &s.file_name)
                {
                    tracing::error!("couldn't delete world {}: {e}", s.file_name);
                }
                self.refresh(ctx);
            }
        }
        Action::None
    }

    fn take_action(&mut self) -> Action {
        match self.pending_play.take() {
            Some(i) => self.play(i),
            None => Action::None,
        }
    }
}

/// `GuiYesNo`.
pub struct YesNo {
    view: View,
    line1: String,
    line2: String,
    yes: String,
    no: String,
    id: i32,
    buttons: Vec<Button>,
}

impl YesNo {
    pub fn new(line1: String, line2: String, yes: String, no: String, id: i32) -> Self {
        YesNo {
            view: View::default(),
            line1,
            line2,
            yes,
            no,
            id,
            buttons: Vec::new(),
        }
    }
}

impl Screen for YesNo {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        // GuiOptionButton: 150 × 20.
        self.buttons = vec![
            Button::new(0, w / 2 - 155, h / 6 + 96, 150, 20, self.yes.clone()),
            Button::new(1, w / 2 - 155 + 160, h / 6 + 96, 150, 20, self.no.clone()),
        ];
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &self.line1, w / 2, 70, 0xFFFFFF);
        ctx.fonts
            .vanilla
            .draw_centered(&mut l, &self.line2, w / 2, 90, 0xFFFFFF);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(id) => Action::Confirm(id == 0, self.id),
            None => Action::None,
        }
    }
}

/// `GuiRenameWorld`.
pub struct RenameWorld {
    view: View,
    file_name: String,
    field: TextField,
    buttons: Vec<Button>,
    initialised: bool,
}

impl RenameWorld {
    pub fn new(file_name: String) -> Self {
        RenameWorld {
            view: View::default(),
            file_name,
            field: TextField::new(0, 0, 200, 20),
            buttons: Vec::new(),
            initialised: false,
        }
    }

    fn rename(&mut self, ctx: &mut Ctx) -> Action {
        let name = self.field.text.trim().to_string();
        if let Err(e) = saves::rename_world(&saves::saves_dir(ctx.game_dir), &self.file_name, &name)
        {
            tracing::error!("couldn't rename world {}: {e}", self.file_name);
        }
        Action::Back
    }
}

impl Screen for RenameWorld {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        let (w, h) = (self.view.width, self.view.height);
        self.buttons = vec![
            Button::wide(
                0,
                w / 2 - 100,
                h / 4 + 96 + 12,
                ctx.tr("selectWorld.renameButton"),
            ),
            Button::wide(1, w / 2 - 100, h / 4 + 120 + 12, ctx.tr("gui.cancel")),
        ];
        let text = if self.initialised {
            self.field.text.clone()
        } else {
            crate::level::LevelInfo::read(&saves::saves_dir(ctx.game_dir).join(&self.file_name))
                .map(|i| i.name)
                .unwrap_or_default()
        };
        self.initialised = true;
        self.field = TextField::new(w / 2 - 100, 60, 200, 20);
        self.field.focused = true;
        self.field.set_text(&text);
        self.buttons[0].enabled = !self.field.text.trim().is_empty();
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        self.field.tick();
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let mut l = self.view.list(ctx);
        let w = self.view.width;
        default_background(&mut l, ctx, w, self.view.height);
        let f = &ctx.fonts.vanilla;
        f.draw_centered(
            &mut l,
            &ctx.tr("selectWorld.renameTitle"),
            w / 2,
            20,
            0xFFFFFF,
        );
        f.draw_with_shadow(
            &mut l,
            &ctx.tr("selectWorld.enterName"),
            (w / 2 - 100) as f32,
            47.0,
            10_526_880,
        );
        self.field.draw(&mut l, f);
        draw_buttons(&mut l, ctx, &self.buttons, mx, my);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        let action = match pressed_button(ctx, &self.buttons, mx, my, button) {
            Some(0) => self.rename(ctx),
            Some(1) => Action::Back,
            _ => Action::None,
        };
        self.field.mouse_clicked(&ctx.fonts.vanilla, mx, my);
        action
    }

    /// Escape is ignored here, as in vanilla (the screen overrides
    /// `keyTyped` without calling the default).
    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        self.field.key(ctx, key, ch);
        self.buttons[0].enabled = !self.field.text.trim().is_empty();
        if key == Key::Enter && self.buttons[0].enabled {
            return self.rename(ctx);
        }
        Action::None
    }
}
