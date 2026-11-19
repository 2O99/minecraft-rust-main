//! `ContainerDispenser` and `GuiDispenser`: a dispenser's or a dropper's
//! screen.
//!
//! The container is [`ContainerPlayer::dispenser`] (the shared
//! `Container.slotClick` port, with `ContainerDispenser`'s slots and
//! `transferStackInSlot`). The nine slots are the player's
//! [`PlayerState::dispenser`] while the window is open: a single-player
//! game keeps them in step with the tile entity, a server's `S2F` / `S30`
//! reach them. Closing the screen throws the cursor stack out and tells the
//! game.

use super::container::{ContainerInput, ContainerView, Keys};
use super::inventory::{ContainerPlayer, draw_slot, hovering_text};
use super::items::{render_item, render_overlay_text, tooltip_lines};
use super::widgets::{View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::player::{ContainerAction, PlayerState};
use mc_item::ItemStack;

/// `GuiDispenser.field_147088_v`, droppers' too.
const BACKGROUND: &str = "minecraft/textures/gui/container/dispenser.png";
/// `GuiContainer.xSize`
const X_SIZE: i32 = 176;
/// `GuiContainer.ySize`
const Y_SIZE: i32 = 166;
/// `drawGuiContainerForegroundLayer`'s text colour (4210752).
const TITLE_COLOR: u32 = 0x404040;

/// `GuiDispenser`
pub struct GuiDispenser {
    view: View,
    pub container: ContainerPlayer,
    /// `GuiContainer`'s clicks, drags and keys.
    input: ContainerInput,
    /// `updateScreen` closed the screen.
    pending: Option<Action>,
}

impl GuiDispenser {
    /// `new GuiDispenser(inventory, dispenser)` for the window the dispenser
    /// or dropper opened (`openContainer.windowId`).
    pub fn new(window_id: u8) -> Self {
        GuiDispenser {
            view: View::default(),
            container: ContainerPlayer::dispenser(window_id),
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

impl ContainerView for GuiDispenser {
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

impl Screen for GuiDispenser {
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
        // func_146976_a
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
        // func_146979_b: the dispenser's name (its own as it is, else
        // translated) centred, then the inventory's.
        let title = match &p.dispenser {
            Some(d) if d.custom_title => d.title.clone(),
            Some(d) => ctx.tr(&d.title),
            None => String::new(),
        };
        let inventory = ctx.tr("container.inventory");
        let font = &ctx.fonts.vanilla;
        let tx = X_SIZE / 2 - font.string_width(&title) / 2;
        font.draw(
            &mut l,
            &title,
            (gx + tx) as f32,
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
    use crate::player::{DispenserWindow, GameType};
    use mc_item::item_by_name;

    fn stack(name: &str, n: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), n, 0)
    }

    /// A survival player with a dispenser's window `id` open.
    fn at_dispenser(id: u8) -> PlayerState {
        let mut p = PlayerState::new(GameType::Survival);
        p.dispenser = Some(DispenserWindow {
            window_id: id,
            title: "container.dispenser".into(),
            ..Default::default()
        });
        p
    }

    fn items(p: &mut PlayerState) -> &mut [Option<ItemStack>; 9] {
        &mut p.dispenser.as_mut().unwrap().items
    }

    #[test]
    fn slots_match_container_dispenser() {
        let c = ContainerPlayer::dispenser(1);
        assert_eq!(c.slots.len(), 45);
        let at = |i: usize| (c.slots[i].at, c.slots[i].x, c.slots[i].y);
        assert_eq!(at(0), (SlotRef::Dispenser(0), 62, 17));
        assert_eq!(at(2), (SlotRef::Dispenser(2), 98, 17));
        assert_eq!(at(4), (SlotRef::Dispenser(4), 80, 35));
        assert_eq!(at(8), (SlotRef::Dispenser(8), 98, 53));
        assert_eq!(at(9), (SlotRef::Player(9), 8, 84));
        assert_eq!(at(35), (SlotRef::Player(35), 152, 120));
        assert_eq!(at(36), (SlotRef::Player(0), 8, 142));
        assert_eq!(at(44), (SlotRef::Player(8), 152, 142));
        // Plain slots: anything goes in, 64 at most, and a double-click
        // collects from them.
        assert!(c.slots[4].accepts(&stack("arrow", 1)));
        assert_eq!(c.slots[4].limit(), 64);
        assert!((0..45).all(|i| c.can_merge_slot(i)));
    }

    #[test]
    fn shift_clicks_follow_container_dispenser() {
        let mut c = ContainerPlayer::dispenser(1);
        let mut p = at_dispenser(1);
        // The inventory's stacks go to the dispenser, first slot first,
        // filling a stack of their kind before an empty slot.
        p.inventory.main[9] = Some(stack("arrow", 40));
        p.inventory.main[0] = Some(stack("arrow", 30));
        assert_eq!(c.slot_click(&mut p, 9, 0, 1), Some(stack("arrow", 40)));
        assert_eq!(items(&mut p)[0], Some(stack("arrow", 40)));
        c.slot_click(&mut p, 36, 0, 1);
        assert_eq!(items(&mut p)[0], Some(stack("arrow", 64)));
        assert_eq!(items(&mut p)[1], Some(stack("arrow", 6)));
        assert!(p.inventory.main[0].is_none() && p.inventory.main[9].is_none());
        // The dispenser's go to the end of the inventory, hotbar first.
        c.slot_click(&mut p, 1, 0, 1);
        assert_eq!(p.inventory.main[8], Some(stack("arrow", 6)));
        assert!(items(&mut p)[1].is_none());
        // A full dispenser takes nothing more.
        for k in 0..9 {
            items(&mut p)[k] = Some(stack("dirt", 64));
        }
        p.inventory.main[20] = Some(stack("stone", 3));
        assert_eq!(c.slot_click(&mut p, 20, 0, 1), None);
        assert_eq!(p.inventory.main[20], Some(stack("stone", 3)));
    }

    #[test]
    fn closing_throws_the_cursor_and_keeps_the_dispenser() {
        let mut c = ContainerPlayer::dispenser(3);
        let mut p = at_dispenser(3);
        items(&mut p)[4] = Some(stack("tnt", 2));
        p.inventory.cursor = Some(stack("stick", 2));
        assert_eq!(c.close(&mut p), [stack("stick", 2)]);
        assert_eq!(p.open_window_id(), 3);
        assert_eq!(items(&mut p)[4], Some(stack("tnt", 2)));
        // A window replaced already is left alone and takes no clicks.
        let mut old = ContainerPlayer::dispenser(2);
        assert!(old.slot_click(&mut p, 4, 0, 0).is_none());
        assert!(p.inventory.cursor.is_none());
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
    fn clicks_go_to_the_dispensers_window() {
        let mut g = GuiDispenser::new(9);
        g.view.width = X_SIZE;
        g.view.height = Y_SIZE;
        let mut p = at_dispenser(9);
        p.inventory.main[0] = Some(stack("snowball", 16));
        let mut input = ContainerInput::default();
        // The first hotbar slot (8, 142), then the middle slot (80, 35).
        input.mouse_clicked(&mut g, &mut p, &keys(0), 9, 143, 0);
        input.mouse_released(&mut g, &mut p, &keys(50), 9, 143, 0);
        input.mouse_clicked(&mut g, &mut p, &keys(1000), 81, 36, 0);
        input.mouse_released(&mut g, &mut p, &keys(1050), 81, 36, 0);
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
        assert_eq!(clicks, [(9, 36, 0, 0), (9, 4, 0, 0)]);
        assert_eq!(items(&mut p)[4], Some(stack("snowball", 16)));
        // Closing the screen closes the window (C0D).
        p.container_actions.clear();
        assert!(matches!(g.close_screen(&mut p), Action::CloseAll));
        assert_eq!(
            p.container_actions,
            [ContainerAction::Close { window_id: 9 }]
        );
    }
}
