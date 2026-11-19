//! `ContainerWorkbench` and `GuiCrafting`: the crafting table's screen.
//!
//! The container is [`ContainerPlayer::workbench`] (the shared
//! `Container.slotClick` port, with `ContainerWorkbench`'s slots and
//! `transferStackInSlot`). Its 3×3 grid and result are the player's
//! [`PlayerState::workbench`] while the window is open, so a server's
//! `S2F` / `S30` for the window reach them as they reach `openContainer`.
//! Closing the screen throws the cursor stack and the grid out
//! (`onContainerClosed`).

use super::container::{ContainerInput, ContainerView, Keys};
use super::inventory::{ContainerPlayer, draw_slot, hovering_text};
use super::items::{render_item, render_overlay_text, tooltip_lines};
use super::widgets::{View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::player::{ContainerAction, PlayerState};
use mc_item::ItemStack;

const BACKGROUND: &str = "minecraft/textures/gui/container/crafting_table.png";
/// `GuiContainer.xSize` / `ySize`.
const X_SIZE: i32 = 176;
const Y_SIZE: i32 = 166;
/// `drawGuiContainerForegroundLayer`'s text colour.
const TITLE_COLOR: u32 = 0x404040;

/// `GuiCrafting`
pub struct GuiCrafting {
    view: View,
    pub container: ContainerPlayer,
    /// `GuiContainer`'s clicks, drags and keys.
    input: ContainerInput,
    /// `updateScreen` closed the screen.
    pending: Option<Action>,
}

impl GuiCrafting {
    /// `new GuiCrafting(inventory, world, x, y, z)` for the window the
    /// table opened (`openContainer.windowId`).
    pub fn new(window_id: u8) -> Self {
        GuiCrafting {
            view: View::default(),
            container: ContainerPlayer::workbench(window_id),
            input: ContainerInput::default(),
            pending: None,
        }
    }

    fn origin(&self) -> (i32, i32) {
        (
            (self.view.width - X_SIZE) / 2,
            (self.view.height - Y_SIZE) / 2,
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

impl ContainerView for GuiCrafting {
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
        mx < gx || my < gy || mx >= gx + X_SIZE || my >= gy + Y_SIZE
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

impl Screen for GuiCrafting {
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
        // drawGuiContainerBackgroundLayer
        let (gx, gy) = self.origin();
        let bg = ctx.texture(BACKGROUND);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.bind(bg);
        l.textured_modal(gx as f32, gy as f32, 0.0, 0.0, X_SIZE as f32, Y_SIZE as f32);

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
        // drawGuiContainerForegroundLayer
        let crafting = ctx.tr("container.crafting");
        let inventory = ctx.tr("container.inventory");
        let font = &ctx.fonts.vanilla;
        font.draw(
            &mut l,
            &crafting,
            (gx + 28) as f32,
            (gy + 6) as f32,
            TITLE_COLOR,
        );
        font.draw(
            &mut l,
            &inventory,
            (gx + 8) as f32,
            (gy + Y_SIZE - 96 + 2) as f32,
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
    use crate::player::{GameType, Workbench};
    use mc_item::item_by_name;

    fn stack(name: &str, n: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), n, 0)
    }

    /// A survival player with a table's window `id` open.
    fn at_table(id: u8) -> PlayerState {
        let mut p = PlayerState::new(GameType::Survival);
        p.workbench = Some(Workbench {
            window_id: id,
            ..Default::default()
        });
        p
    }

    fn table(p: &PlayerState) -> &Workbench {
        p.workbench.as_ref().unwrap()
    }

    fn grid(p: &mut PlayerState) -> &mut [Option<ItemStack>; 9] {
        &mut p.workbench.as_mut().unwrap().grid
    }

    #[test]
    fn slots_match_container_workbench() {
        let c = ContainerPlayer::workbench(1);
        assert_eq!(c.slots.len(), 46);
        let at = |i: usize| (c.slots[i].at, c.slots[i].x, c.slots[i].y);
        assert_eq!(at(0), (SlotRef::TableResult, 124, 35));
        assert_eq!(at(1), (SlotRef::Table(0), 30, 17));
        assert_eq!(at(6), (SlotRef::Table(5), 66, 35));
        assert_eq!(at(9), (SlotRef::Table(8), 66, 53));
        assert_eq!(at(10), (SlotRef::Player(9), 8, 84));
        assert_eq!(at(36), (SlotRef::Player(35), 152, 120));
        assert_eq!(at(37), (SlotRef::Player(0), 8, 142));
        assert_eq!(at(45), (SlotRef::Player(8), 152, 142));
    }

    #[test]
    fn the_table_crafts_three_by_three_recipes() {
        let mut c = ContainerPlayer::workbench(1);
        let mut p = at_table(1);
        // A stone pickaxe: cobblestone across the top, sticks down the
        // middle, each put in with a right click.
        p.inventory.cursor = Some(stack("cobblestone", 3));
        for slot in [1, 2, 3] {
            c.slot_click(&mut p, slot, 1, 0);
        }
        // Three in a row are six cobblestone slabs on their own.
        let slabs = table(&p).result.clone().unwrap();
        assert_eq!(
            (slabs.item.name, slabs.size, slabs.damage),
            ("stone_slab", 6, 3)
        );
        p.inventory.cursor = Some(stack("stick", 2));
        for slot in [5, 8] {
            c.slot_click(&mut p, slot, 1, 0);
        }
        let result = table(&p).result.clone().unwrap();
        assert_eq!(result.item.name, "stone_pickaxe");
        let reported = c.slot_click(&mut p, 0, 0, 0);
        assert_eq!(reported, Some(result), "windowClick reports the result");
        assert_eq!(
            p.inventory.cursor.as_ref().unwrap().item.name,
            "stone_pickaxe"
        );
        assert!(table(&p).grid.iter().all(Option::is_none), "used up");
        assert!(table(&p).result.is_none());
    }

    #[test]
    fn shift_clicks_follow_container_workbench() {
        let mut c = ContainerPlayer::workbench(1);
        let mut p = at_table(1);
        // The result goes to the hotbar from its end, again and again
        // while the grid still makes it (retrySlotClick).
        grid(&mut p)[8] = Some(stack("log", 2));
        p.on_workbench_changed();
        let moved = c.slot_click(&mut p, 0, 0, 1).unwrap();
        assert_eq!((moved.item.name, moved.size), ("planks", 4));
        assert_eq!(p.inventory.main[8].as_ref().unwrap().size, 8);
        assert!(table(&p).grid[8].is_none() && table(&p).result.is_none());
        // The inventory goes to the hotbar, the hotbar to the inventory.
        p.inventory.main[20] = Some(stack("dirt", 5));
        c.slot_click(&mut p, 21, 0, 1);
        assert_eq!(p.inventory.main[0].as_ref().unwrap().item.name, "dirt");
        c.slot_click(&mut p, 37, 0, 1);
        assert_eq!(p.inventory.main[9].as_ref().unwrap().item.name, "dirt");
        // A grid slot goes to the inventory or the hotbar, onto a stack of
        // its kind first; the result follows the emptied grid.
        grid(&mut p)[4] = Some(stack("planks", 2));
        p.on_workbench_changed();
        assert_eq!(
            table(&p).result.as_ref().unwrap().item.name,
            "wooden_button"
        );
        c.slot_click(&mut p, 5, 0, 1);
        assert_eq!(p.inventory.main[8].as_ref().unwrap().size, 10);
        assert!(table(&p).grid[4].is_none() && table(&p).result.is_none());
    }

    #[test]
    fn a_cake_gives_the_buckets_back() {
        let mut c = ContainerPlayer::workbench(1);
        let mut p = at_table(1);
        let names = [
            "milk_bucket",
            "milk_bucket",
            "milk_bucket",
            "sugar",
            "egg",
            "sugar",
            "wheat",
            "wheat",
            "wheat",
        ];
        for (k, name) in names.iter().enumerate() {
            grid(&mut p)[k] = Some(stack(name, 1));
        }
        p.on_workbench_changed();
        assert_eq!(table(&p).result.as_ref().unwrap().item.name, "cake");
        c.slot_click(&mut p, 0, 0, 0);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().item.name, "cake");
        let buckets = p.inventory.main[0].as_ref().unwrap();
        assert_eq!((buckets.item.name, buckets.size), ("bucket", 3));
        assert!(table(&p).grid.iter().all(Option::is_none));
    }

    #[test]
    fn closing_throws_the_cursor_and_the_grid() {
        let mut c = ContainerPlayer::workbench(1);
        let mut p = at_table(1);
        grid(&mut p)[0] = Some(stack("stone", 2));
        grid(&mut p)[7] = Some(stack("planks", 1));
        p.inventory.cursor = Some(stack("stick", 1));
        let thrown = c.close(&mut p);
        let names: Vec<_> = thrown.iter().map(|s| s.item.name).collect();
        assert_eq!(names, ["stick", "stone", "planks"]);
        assert!(p.workbench.is_none() && p.inventory.cursor.is_none());
        assert_eq!(p.open_window_id(), 0, "openContainer = inventoryContainer");
    }

    #[test]
    fn a_window_closed_already_is_left_alone() {
        // The server opened window 2 before this screen went.
        let mut c = ContainerPlayer::workbench(1);
        let mut p = at_table(2);
        grid(&mut p)[0] = Some(stack("stone", 2));
        p.inventory.cursor = Some(stack("stick", 1));
        assert!(c.close(&mut p).is_empty());
        assert!(table(&p).grid[0].is_some() && p.inventory.cursor.is_some());
        // Its clicks do nothing either.
        assert!(c.slot_click(&mut p, 1, 0, 0).is_none());
        assert_eq!(table(&p).grid[0].as_ref().unwrap().size, 2);
        // Nor does the inventory screen that a table's window replaced.
        let mut inventory = ContainerPlayer::new();
        p.craft[0] = Some(stack("dirt", 1));
        assert!(inventory.close(&mut p).is_empty());
        assert!(p.workbench.is_some() && p.craft[0].is_some());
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
    fn clicks_go_to_the_tables_window() {
        let mut g = GuiCrafting::new(7);
        g.view.width = X_SIZE;
        g.view.height = Y_SIZE;
        let mut p = at_table(7);
        p.inventory.main[0] = Some(stack("planks", 1));
        let mut input = ContainerInput::default();
        // The first hotbar slot (8, 142), then the grid's centre (48, 35).
        input.mouse_clicked(&mut g, &mut p, &keys(0), 9, 143, 0);
        input.mouse_released(&mut g, &mut p, &keys(50), 9, 143, 0);
        input.mouse_clicked(&mut g, &mut p, &keys(1000), 49, 36, 0);
        input.mouse_released(&mut g, &mut p, &keys(1050), 49, 36, 0);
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
        assert_eq!(clicks, [(7, 37, 0, 0), (7, 5, 0, 0)]);
        assert_eq!(
            table(&p).result.as_ref().unwrap().item.name,
            "wooden_button"
        );
        // Escape: C0D for window 7.
        p.container_actions.clear();
        assert!(matches!(g.close_screen(&mut p), Action::CloseAll));
        assert_eq!(
            p.container_actions,
            [ContainerAction::Close { window_id: 7 }]
        );
    }
}
