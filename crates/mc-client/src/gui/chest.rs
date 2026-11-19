//! `ContainerChest` and `GuiChest`: a chest's screen.
//!
//! The container is [`ContainerPlayer::chest`] (the shared
//! `Container.slotClick` port, with `ContainerChest`'s slots and
//! `transferStackInSlot`). The chest's stacks are the player's
//! [`PlayerState::chest`] while the window is open, so a server's `S2F` /
//! `S30` for the window reach them; a single-player game keeps them in step
//! with the chests' tile entities. Closing the screen throws the cursor
//! stack out and tells the game, which closes the chest
//! (`closeInventory`).

use super::container::{ContainerInput, ContainerView, Keys};
use super::inventory::{ContainerPlayer, draw_slot, hovering_text};
use super::items::{render_item, render_overlay_text, tooltip_lines};
use super::widgets::{View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::player::{ContainerAction, PlayerState};
use mc_item::ItemStack;

const BACKGROUND: &str = "minecraft/textures/gui/container/generic_54.png";
/// `GuiContainer.xSize`
const X_SIZE: i32 = 176;
/// `drawGuiContainerForegroundLayer`'s text colour.
const TITLE_COLOR: u32 = 0x404040;

/// `GuiChest`
pub struct GuiChest {
    view: View,
    pub container: ContainerPlayer,
    /// `field_147018_x`: the chest's rows.
    rows: i32,
    /// `GuiContainer`'s clicks, drags and keys.
    input: ContainerInput,
    /// `updateScreen` closed the screen.
    pending: Option<Action>,
}

impl GuiChest {
    /// `new GuiChest(inventory, chestInventory)` for the window the chest
    /// opened (`openContainer.windowId`), `rows` rows of 9.
    pub fn new(window_id: u8, rows: usize) -> Self {
        GuiChest {
            view: View::default(),
            container: ContainerPlayer::chest(window_id, rows),
            rows: rows as i32,
            input: ContainerInput::default(),
            pending: None,
        }
    }

    /// `ySize`: 222 for six rows, 18 less for each row fewer.
    fn y_size(&self) -> i32 {
        222 - 108 + self.rows * 18
    }

    fn origin(&self) -> (i32, i32) {
        (
            (self.view.width - X_SIZE) / 2,
            (self.view.height - self.y_size()) / 2,
        )
    }

    /// Runs `f` on the input state with this screen and the player, as
    /// `GuiContainer` works on `this` and `mc.thePlayer`.
    fn with_input(
        &mut self,
        ctx: &mut Ctx,
        f: impl FnOnce(&mut ContainerInput, &mut Self, &mut PlayerState, &Keys),
    ) {
        let keys = Keys::of(ctx);
        let Some(p) = ctx.player.as_deref_mut() else {
            return;
        };
        let mut input = std::mem::take(&mut self.input);
        f(&mut input, self, p, &keys);
        self.input = input;
    }

    /// `EntityClientPlayerMP.closeScreen`: `C0D` for the window, then
    /// `displayGuiScreen(null)`.
    fn close_screen(&self, p: &mut PlayerState) -> Action {
        p.container_actions.push(ContainerAction::Close {
            window_id: self.container.window_id,
        });
        Action::CloseAll
    }
}

impl ContainerView for GuiChest {
    fn slot_count(&self) -> usize {
        self.container.slots.len()
    }

    fn slot_at(&self, mx: i32, my: i32) -> Option<usize> {
        let (gx, gy) = self.origin();
        self.container.slots.iter().position(|s| {
            let (x, y) = (gx + s.x, gy + s.y);
            mx >= x - 1 && mx < x + 16 + 1 && my >= y - 1 && my < y + 16 + 1
        })
    }

    fn outside(&self, mx: i32, my: i32) -> bool {
        let (gx, gy) = self.origin();
        mx < gx || my < gy || mx >= gx + X_SIZE || my >= gy + self.y_size()
    }

    fn slot_stack<'a>(&'a self, p: &'a PlayerState, i: usize) -> Option<&'a ItemStack> {
        self.container.stack(p, i)
    }

    fn is_item_valid(&self, i: usize, held: &ItemStack) -> bool {
        self.container.slots[i].accepts(held)
    }

    fn can_drag_into_slot(&self, _i: usize) -> bool {
        true
    }

    fn slot_limit(&self, i: usize) -> i32 {
        self.container.slots[i].limit()
    }

    fn can_merge_slot(&self, i: usize) -> bool {
        self.container.can_merge_slot(i)
    }

    fn same_inventory(&self, a: usize, b: usize) -> bool {
        self.container.slots[a].at.inventory() == self.container.slots[b].at.inventory()
    }

    /// `PlayerControllerMP.windowClick`: the click, then its report.
    fn handle_mouse_click(
        &mut self,
        p: &mut PlayerState,
        slot: Option<usize>,
        slot_id: i16,
        button: u32,
        mode: u8,
    ) {
        let id = slot.map_or(slot_id, |i| i as i16);
        let item = self.container.slot_click(p, id, button, mode);
        p.container_actions.push(ContainerAction::Click {
            window_id: self.container.window_id,
            slot: id,
            button: button as u8,
            mode,
            item,
        });
    }
}

impl Screen for GuiChest {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        // GuiContainer.updateScreen: a dead player's screen closes.
        if self.pending.is_some() {
            return;
        }
        if let Some(p) = ctx.player.as_deref_mut()
            && p.health <= 0.0
        {
            self.pending = Some(self.close_screen(p));
        }
    }

    fn take_action(&mut self) -> Action {
        self.pending.take().unwrap_or(Action::None)
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        // mouseClickMove: a drag takes in the slots the pointer crosses.
        if let Some(p) = ctx.player.as_deref() {
            let mut input = std::mem::take(&mut self.input);
            input.frame_mouse(self, p, mouse, mx, my);
            self.input = input;
        }
        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        // drawGuiContainerBackgroundLayer: the chest's rows with the top
        // edge, then the inventory part of the texture under them.
        let (gx, gy) = self.origin();
        let top = (self.rows * 18 + 17) as f32;
        let bg = ctx.texture(BACKGROUND);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.bind(bg);
        l.textured_modal(gx as f32, gy as f32, 0.0, 0.0, X_SIZE as f32, top);
        l.textured_modal(gx as f32, gy as f32 + top, 0.0, 126.0, X_SIZE as f32, 96.0);

        let Some(p) = ctx.player.take() else {
            super::cb_menu::merge(&mut ui.list, l);
            return;
        };
        let hovered = self.slot_at(mx, my);
        let mut input = std::mem::take(&mut self.input);
        input.hover = hovered;
        for i in 0..self.container.slots.len() {
            let s = self.container.slots[i];
            let (x, y) = ((gx + s.x) as f32, (gy + s.y) as f32);
            let look = input.slot_look(self, p, i);
            draw_slot(&mut l, ctx, look, self.container.stack(p, i), s.armor, x, y);
            if hovered == Some(i) {
                l.gradient_rect(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF, 0x80FF_FFFF);
            }
        }
        // drawGuiContainerForegroundLayer: the chest's name (its own as it
        // is, else translated), then the inventory's.
        let title = match &p.chest {
            Some(c) if c.custom_title => c.title.clone(),
            Some(c) => ctx.tr(&c.title),
            None => String::new(),
        };
        let inventory = ctx.tr("container.inventory");
        let font = &ctx.fonts.vanilla;
        font.draw(
            &mut l,
            &title,
            (gx + 8) as f32,
            (gy + 6) as f32,
            TITLE_COLOR,
        );
        font.draw(
            &mut l,
            &inventory,
            (gx + 8) as f32,
            (gy + self.y_size() - 96 + 2) as f32,
            TITLE_COLOR,
        );
        if let Some((c, text)) = input.cursor_look(p) {
            let (x, y) = ((mx - 8) as f32, (my - 8) as f32);
            render_item(&mut l, ctx, &c, x, y);
            render_overlay_text(&mut l, ctx, &c, x, y, text.as_deref());
        } else if let Some(st) = hovered
            // Pack Tweaks' "Show Inventory Tooltips" (GuiContainer.drawScreen).
            .filter(|_| ctx.cb.pack_tweaks().container_tooltips())
            .and_then(|i| self.container.stack(p, i))
        {
            let lines = tooltip_lines(ctx, st);
            hovering_text(&mut l, ctx, &lines, mx, my, w, h);
        }
        self.input = input;
        ctx.player = Some(p);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        self.input.pressed_at(mouse);
        self.with_input(ctx, |input, gui, p, keys| {
            input.mouse_clicked(gui, p, keys, mx, my, button)
        });
        Action::None
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        // GuiContainer.mouseMovedOrUp: CheatBreaker's ClickEvent.
        ctx.cb.mouse_pressed(button as i32, ctx.now);
        let (mx, my) = self.view.mouse(ctx, mouse);
        self.with_input(ctx, |input, gui, p, keys| {
            input.mouse_released(gui, p, keys, mx, my, button)
        });
        Action::None
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, _ch: Option<char>) -> Action {
        let code = ctx.key_code;
        if key == Key::Escape || code == Keys::of(ctx).inventory {
            return match ctx.player.as_deref_mut() {
                Some(p) => self.close_screen(p),
                None => Action::CloseAll,
            };
        }
        self.with_input(ctx, |input, gui, p, keys| {
            input.key_typed(gui, p, keys, code)
        });
        Action::None
    }

    fn pauses_game(&self) -> bool {
        false
    }

    fn is_container(&self) -> bool {
        true
    }

    fn removed(&mut self, ctx: &mut Ctx) {
        if let Some(p) = ctx.player.as_deref_mut() {
            let thrown = self.container.close(p);
            p.thrown.extend(thrown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::inventory::SlotRef;
    use crate::player::{ChestWindow, GameType};
    use mc_item::item_by_name;

    fn stack(name: &str, n: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), n, 0)
    }

    /// A survival player with a chest's window `id` of `rows` rows open.
    fn at_chest(id: u8, rows: usize) -> PlayerState {
        let mut p = PlayerState::new(GameType::Survival);
        p.chest = Some(ChestWindow {
            window_id: id,
            title: "container.chest".into(),
            items: vec![None; rows * 9],
            ..Default::default()
        });
        p
    }

    fn items(p: &mut PlayerState) -> &mut Vec<Option<ItemStack>> {
        &mut p.chest.as_mut().unwrap().items
    }

    #[test]
    fn slots_match_container_chest() {
        let c = ContainerPlayer::chest(1, 3);
        assert_eq!(c.slots.len(), 63);
        let at = |i: usize| (c.slots[i].at, c.slots[i].x, c.slots[i].y);
        assert_eq!(at(0), (SlotRef::Chest(0), 8, 18));
        assert_eq!(at(26), (SlotRef::Chest(26), 152, 54));
        assert_eq!(at(27), (SlotRef::Player(9), 8, 85));
        assert_eq!(at(53), (SlotRef::Player(35), 152, 121));
        assert_eq!(at(54), (SlotRef::Player(0), 8, 143));
        // A double chest: six rows, the inventory 54 lower.
        let c = ContainerPlayer::chest(1, 6);
        assert_eq!(c.slots.len(), 90);
        let at = |i: usize| (c.slots[i].at, c.slots[i].x, c.slots[i].y);
        assert_eq!(at(53), (SlotRef::Chest(53), 152, 108));
        assert_eq!(at(54), (SlotRef::Player(9), 8, 139));
        assert_eq!(at(81), (SlotRef::Player(0), 8, 197));
        let g = GuiChest::new(1, 6);
        assert_eq!(g.y_size(), 222);
        assert_eq!(GuiChest::new(1, 3).y_size(), 168);
    }

    #[test]
    fn clicks_move_stacks_in_and_out_of_the_chest() {
        let mut c = ContainerPlayer::chest(1, 3);
        let mut p = at_chest(1, 3);
        items(&mut p)[4] = Some(stack("diamond", 5));
        // Picked up from the chest, put down in the hotbar.
        assert_eq!(
            c.slot_click(&mut p, 4, 0, 0),
            Some(stack("diamond", 5)),
            "windowClick reports the slot's stack"
        );
        assert!(items(&mut p)[4].is_none());
        c.slot_click(&mut p, 54, 0, 0);
        assert_eq!(p.inventory.main[0], Some(stack("diamond", 5)));
        // Half a stack back in with a right click.
        p.inventory.main[3] = Some(stack("cobblestone", 10));
        c.slot_click(&mut p, 57, 1, 0);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 5);
        c.slot_click(&mut p, 0, 0, 0);
        assert_eq!(items(&mut p)[0], Some(stack("cobblestone", 5)));
    }

    #[test]
    fn shift_clicks_follow_container_chest() {
        let mut c = ContainerPlayer::chest(1, 3);
        let mut p = at_chest(1, 3);
        // From the chest to the end of the hotbar first, onto a stack of
        // its kind before that.
        items(&mut p)[0] = Some(stack("dirt", 10));
        let moved = c.slot_click(&mut p, 0, 0, 1);
        assert_eq!(moved, Some(stack("dirt", 10)));
        assert_eq!(p.inventory.main[8], Some(stack("dirt", 10)));
        items(&mut p)[1] = Some(stack("dirt", 60));
        c.slot_click(&mut p, 1, 0, 1);
        assert_eq!(p.inventory.main[8].as_ref().unwrap().size, 64);
        assert_eq!(p.inventory.main[7].as_ref().unwrap().size, 6);
        // From the inventory or the hotbar to the first free chest slot.
        c.slot_click(&mut p, 62, 0, 1);
        assert_eq!(items(&mut p)[0], Some(stack("dirt", 64)));
        assert!(p.inventory.main[8].is_none());
        // A full chest takes nothing more.
        for k in 1..27 {
            items(&mut p)[k] = Some(stack("stone", 64));
        }
        items(&mut p)[0] = Some(stack("stone", 64));
        assert_eq!(c.slot_click(&mut p, 61, 0, 1), None);
        assert_eq!(p.inventory.main[7].as_ref().unwrap().size, 6);
    }

    #[test]
    fn closing_throws_the_cursor_and_keeps_the_chest() {
        let mut c = ContainerPlayer::chest(3, 3);
        let mut p = at_chest(3, 3);
        items(&mut p)[2] = Some(stack("apple", 1));
        p.inventory.cursor = Some(stack("stick", 2));
        let thrown = c.close(&mut p);
        assert_eq!(thrown, [stack("stick", 2)]);
        // The window stays for the game to close the chest.
        assert_eq!(p.open_window_id(), 3);
        assert_eq!(items(&mut p)[2], Some(stack("apple", 1)));
        // A window replaced already is left alone, and takes no clicks.
        let mut old = ContainerPlayer::chest(2, 3);
        p.inventory.cursor = Some(stack("stick", 1));
        assert!(old.close(&mut p).is_empty());
        assert!(old.slot_click(&mut p, 2, 0, 0).is_none());
        assert!(p.inventory.cursor.is_some());
    }

    fn keys(now: i64) -> Keys {
        Keys {
            shift: false,
            ctrl: false,
            now,
            pick: -98,
            drop: 16,
            inventory: 18,
            hotbar: [2, 3, 4, 5, 6, 7, 8, 9, 10],
        }
    }

    #[test]
    fn clicks_go_to_the_chests_window() {
        let mut g = GuiChest::new(9, 6);
        g.view.width = X_SIZE;
        g.view.height = g.y_size();
        let mut p = at_chest(9, 6);
        p.inventory.main[0] = Some(stack("planks", 1));
        let mut input = ContainerInput::default();
        // The first hotbar slot (8, 197), then the chest's last slot
        // (152, 108).
        input.mouse_clicked(&mut g, &mut p, &keys(0), 9, 198, 0);
        input.mouse_released(&mut g, &mut p, &keys(50), 9, 198, 0);
        input.mouse_clicked(&mut g, &mut p, &keys(1000), 153, 109, 0);
        input.mouse_released(&mut g, &mut p, &keys(1050), 153, 109, 0);
        let clicks: Vec<_> = p
            .container_actions
            .iter()
            .map(|a| match a {
                ContainerAction::Click {
                    window_id,
                    slot,
                    button,
                    mode,
                    ..
                } => (*window_id, *slot, *button, *mode),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(clicks, [(9, 81, 0, 0), (9, 53, 0, 0)]);
        assert_eq!(items(&mut p)[53], Some(stack("planks", 1)));
        // Escape: C0D for window 9.
        p.container_actions.clear();
        assert!(matches!(g.close_screen(&mut p), Action::CloseAll));
        assert_eq!(
            p.container_actions,
            [ContainerAction::Close { window_id: 9 }]
        );
    }
}
