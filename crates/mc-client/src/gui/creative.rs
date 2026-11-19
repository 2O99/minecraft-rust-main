//! `GuiContainerCreative`: the creative inventory, with its twelve tabs,
//! the scrolling item grid, the search tab and the inventory tab (the
//! survival slots plus the destroy-item slot).
//!
//! Mouse and keys go through `GuiContainer`'s handling
//! ([`ContainerInput`]) to `func_146984_a`, which edits the inventory on
//! the spot and tells a server of each slot of the player's container it
//! changed (`sendSlotPacket`) and of each stack it threw
//! (`sendPacketDropItem`).

use super::container::{ContainerInput, ContainerView, Keys};
use super::inventory::{
    ContainerPlayer, GuiInventory, draw_active_effects, draw_entity_on_screen, draw_slot,
    hovering_text, init_effect_list, split, window_left,
};
use super::items::{
    SHOW_MODIFIERS, render_item, render_overlay, render_overlay_text, tooltip_lines,
};
use super::widgets::{TextField, View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::player::{ContainerAction, GameType, PlayerState};
use mc_item::creative::{self, CreativeTab, INVENTORY_TAB, SEARCH_TAB, TABS};
use mc_item::{ItemStack, enchantment, tooltip};
use mc_render::DrawList;
use std::sync::atomic::{AtomicU8, Ordering};

const TAB_TEXTURE: &str = "minecraft/textures/gui/container/creative_inventory/tabs.png";
const X_SIZE: i32 = 195;
const Y_SIZE: i32 = 136;
/// The item tabs' list slots (`field_147060_v`); `ContainerCreative`'s
/// hotbar row follows them as slots 45–53.
const LIST: usize = 45;
/// The inventory tab's destroy-item slot (`field_147064_C`), after the
/// survival container's 45.
const BIN: usize = 45;
/// `Slot.inventory` of the list's slots (and of the bin, which is a slot
/// of the same `InventoryBasic`); the others use `SlotRef::inventory`.
const LIST_INVENTORY: u8 = 3;

/// `field_147058_w`: the selected tab survives closing the screen.
static SELECTED: AtomicU8 = AtomicU8::new(0);

/// `initGui`'s search field: fifteen characters, white, no box, hidden
/// until the search tab is chosen.
fn search_field(x: i32, y: i32, h: i32) -> TextField {
    let mut f = TextField::new(x, y, 89, h);
    f.max_length = 15;
    f.background = false;
    f.visible = false;
    f.text_color = 0xFF_FFFF;
    f
}

/// `dropPlayerItemWithRandomChoice` (which `EntityClientPlayerMP` never
/// spawns) then `sendPacketDropItem`: the server, or the single-player
/// game in its place, throws the stack when told (slot −1).
fn drop_creative(p: &mut PlayerState, stack: ItemStack) {
    p.container_actions.push(ContainerAction::Creative {
        slot: -1,
        item: Some(stack),
    });
}

pub struct GuiContainerCreative {
    view: View,
    tab: u8,
    /// `field_147067_x`: 0 at the top of the list, 1 at the bottom.
    scroll: f32,
    /// `ContainerCreative.field_148330_a`
    items: Vec<ItemStack>,
    /// `field_147062_A`
    search: TextField,
    /// `field_147057_D`: a slot was clicked since the search text was edited.
    clicked: bool,
    /// `field_147066_y` / `field_147065_z`: dragging the scroll bar.
    scrolling: bool,
    was_down: bool,
    /// The survival container (`thePlayer.inventoryContainer`), laid out
    /// for the inventory tab.
    container: ContainerPlayer,
    /// `ContainerCreative`'s hotbar row.
    hotbar: ContainerPlayer,
    /// `GuiContainer`'s clicks, drags and keys.
    input: ContainerInput,
    /// `initGui` or `updateScreen` out of creative mode: the survival
    /// inventory takes this screen's place.
    pending: Option<Action>,
    /// `InventoryEffectRenderer.field_147045_u`: the effect list shows.
    effects_shown: bool,
    /// The last `initGui` moved the window right for the effect list.
    shifted: bool,
}

impl Default for GuiContainerCreative {
    fn default() -> Self {
        Self::new()
    }
}

impl GuiContainerCreative {
    pub fn new() -> Self {
        let mut container = ContainerPlayer::new();
        // CreativeCrafting listens while the screen is open.
        container.listening = true;
        // func_147050_b: the survival slots rearranged for the tab.
        for (i, s) in container.slots.iter_mut().enumerate() {
            if (5..9).contains(&i) {
                let k = i as i32 - 5;
                s.x = 9 + k / 2 * 54;
                s.y = 6 + k % 2 * 27;
            } else if i < 5 {
                (s.x, s.y) = (-2000, -2000);
            } else {
                let k = i as i32 - 9;
                s.x = 9 + k % 9 * 18;
                s.y = if i >= 36 { 112 } else { 54 + k / 9 * 18 };
            }
        }
        GuiContainerCreative {
            view: View::default(),
            tab: SELECTED.load(Ordering::Relaxed).min(11),
            scroll: 0.0,
            items: Vec::new(),
            search: search_field(0, 0, 9),
            clicked: false,
            scrolling: false,
            was_down: false,
            container,
            hotbar: ContainerPlayer::creative_hotbar(),
            input: ContainerInput::default(),
            pending: None,
            effects_shown: false,
            shifted: false,
        }
    }

    fn origin(&self) -> (i32, i32) {
        (
            window_left(self.view.width, X_SIZE, self.shifted),
            (self.view.height - Y_SIZE) / 2,
        )
    }

    fn tab_def(&self) -> &'static CreativeTab {
        &TABS[self.tab as usize]
    }

    fn inventory_tab(&self) -> bool {
        self.tab == INVENTORY_TAB
    }

    /// `func_147050_b`: select a tab and fill its list.
    fn select(&mut self, ctx: &Ctx, tab: u8) {
        self.tab = tab;
        SELECTED.store(tab, Ordering::Relaxed);
        self.input.drag_slots.clear();
        self.items = creative::tab_items(tab);
        let search = tab == SEARCH_TAB;
        self.search.visible = search;
        self.search.focused = search;
        if search {
            self.search.set_text("");
            self.refilter(ctx);
        }
        self.scroll = 0.0;
    }

    /// `func_147053_i`: every item with a tooltip line that contains the
    /// search text.
    fn refilter(&mut self, ctx: &Ctx) {
        let needle = self.search.text.to_lowercase();
        let advanced = ctx.settings.advanced_item_tooltips;
        self.items = creative::searchable_items()
            .into_iter()
            .filter(|s| {
                tooltip::tooltip(s, ctx.i18n, advanced, SHOW_MODIFIERS)
                    .iter()
                    .any(|l| l.to_lowercase().contains(&needle))
            })
            .collect();
        self.scroll = 0.0;
    }

    /// `func_147055_p` (`func_148328_e`)
    fn can_scroll(&self) -> bool {
        self.tab != INVENTORY_TAB && self.tab_def().scrolls && self.items.len() > 45
    }

    /// `func_148329_a`: the first list row shown.
    fn first_row(&self) -> usize {
        let rows = self.items.len() as i32 / 9 - 5 + 1;
        ((self.scroll * rows as f32) as f64 + 0.5).max(0.0) as usize
    }

    fn grid_stack(&self, i: usize) -> Option<&ItemStack> {
        self.items.get(i + self.first_row() * 9)
    }

    /// The tab's top-left corner relative to the window (`func_147049_a`).
    fn tab_hit_origin(t: &CreativeTab) -> (i32, i32) {
        let col = t.column();
        let x = if col == 5 {
            X_SIZE - 28 + 2
        } else {
            28 * col + if col > 0 { col } else { 0 }
        };
        let y = if t.first_row() { -32 } else { Y_SIZE };
        (x, y)
    }

    fn tab_at(&self, mx: i32, my: i32) -> Option<u8> {
        let (gx, gy) = self.origin();
        let (rx, ry) = (mx - gx, my - gy);
        TABS.iter().find_map(|t| {
            let (x, y) = Self::tab_hit_origin(t);
            (rx >= x && rx <= x + 28 && ry >= y && ry <= y + 32).then_some(t.index)
        })
    }

    /// A slot's place in the window (`xDisplayPosition`,
    /// `yDisplayPosition`).
    fn slot_pos(&self, i: usize) -> (i32, i32) {
        if self.inventory_tab() {
            if i == BIN {
                (173, 112)
            } else {
                let s = &self.container.slots[i];
                (s.x, s.y)
            }
        } else if i < LIST {
            (9 + (i % 9) as i32 * 18, 18 + (i / 9) as i32 * 18)
        } else {
            let s = &self.hotbar.slots[i - LIST];
            (s.x, s.y)
        }
    }

    /// `Slot.inventory`
    fn owner(&self, i: usize) -> u8 {
        if self.inventory_tab() {
            if i == BIN {
                LIST_INVENTORY
            } else {
                self.container.slots[i].at.inventory()
            }
        } else if i < LIST {
            LIST_INVENTORY
        } else {
            0
        }
    }

    /// Runs `f` on the input state with this screen and the player, as
    /// `GuiContainer` works on `this` and `mc.thePlayer`.
    fn with_input<R>(
        &mut self,
        ctx: &mut Ctx,
        f: impl FnOnce(&mut ContainerInput, &mut Self, &mut PlayerState, &Keys) -> R,
    ) -> Option<R> {
        let keys = Keys::of(ctx);
        let p = ctx.player.as_deref_mut()?;
        let mut input = std::mem::take(&mut self.input);
        let r = f(&mut input, self, p, &keys);
        self.input = input;
        Some(r)
    }

    /// `func_146984_a` on a slot of the list (`field_147060_v`): copies
    /// of its stack, never the stack itself.
    fn list_click(&mut self, p: &mut PlayerState, i: usize, button: u32, mode: u8, shift: bool) {
        let item = self.grid_stack(i).cloned();
        match mode {
            2 => {
                // A number key: a full stack into that hotbar slot.
                if let (Some(mut s), true) = (item, button < 9) {
                    s.size = s.max_stack();
                    p.inventory.main[button as usize] = Some(s);
                    self.container.detect_and_send_changes(p, true);
                }
                return;
            }
            3 => {
                if let (None, Some(mut s)) = (&p.inventory.cursor, item) {
                    s.size = s.max_stack();
                    p.inventory.cursor = Some(s);
                }
                return;
            }
            4 => {
                if let Some(mut s) = item {
                    s.size = if button == 0 { 1 } else { s.max_stack() };
                    drop_creative(p, s);
                }
                return;
            }
            _ => {}
        }
        let cursor = &mut p.inventory.cursor;
        match (cursor.as_mut(), item) {
            (Some(c), Some(s)) if c.is_item_equal(&s) => {
                if button == 0 {
                    if shift {
                        c.size = c.max_stack();
                    } else if c.size < c.max_stack() {
                        c.size += 1;
                    }
                } else if c.size <= 1 {
                    *cursor = None;
                } else {
                    c.size -= 1;
                }
            }
            (None, Some(mut s)) => {
                if shift {
                    s.size = s.max_stack();
                }
                *cursor = Some(s);
            }
            _ => *cursor = None,
        }
    }

    /// `func_146984_a` on the inventory tab: the bin, the drop key, and
    /// otherwise the survival container's own `slotClick`, every change of
    /// which goes to the server (`detectAndSendChanges`).
    fn inventory_click(
        &mut self,
        p: &mut PlayerState,
        slot: Option<usize>,
        slot_id: i16,
        button: u32,
        mode: u8,
    ) {
        let filled = slot.filter(|&i| i < BIN && self.container.stack(p, i).is_some());
        if slot == Some(BIN) {
            p.inventory.cursor = None;
        } else if let (4, Some(i)) = (mode, filled) {
            let max = self.container.stack(p, i).map_or(1, ItemStack::max_stack);
            let n = if button == 0 { 1 } else { max };
            if let Some(s) = self.container.decr_stack_size(p, i, n) {
                drop_creative(p, s);
            }
        } else if mode == 4 && p.inventory.cursor.is_some() {
            if let Some(c) = p.inventory.cursor.take() {
                drop_creative(p, c);
            }
        } else {
            let id = slot.map_or(slot_id, |i| i as i16);
            self.container.slot_click(p, id, button, mode);
            self.container.detect_and_send_changes(p, true);
        }
    }

    /// `func_147051_a`: a tab button and its icon.
    fn draw_tab(&self, l: &mut DrawList, ctx: &mut Ctx, t: &CreativeTab) {
        let selected = t.index == self.tab;
        let (gx, gy) = self.origin();
        let col = t.column();
        let u = col * 28;
        let mut v = if selected { 32 } else { 0 };
        let mut x = gx + 28 * col;
        let mut y = gy;
        if col == 5 {
            x = gx + X_SIZE - 28;
        } else if col > 0 {
            x += col;
        }
        if t.first_row() {
            y -= 28;
        } else {
            v += 64;
            y += Y_SIZE - 4;
        }
        let tex = ctx.texture(TAB_TEXTURE);
        l.bind(tex);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.textured_modal(x as f32, y as f32, u as f32, v as f32, 28.0, 32.0);
        if let Some(icon) = t.icon_stack() {
            let ix = (x + 6) as f32;
            let iy = (y + 8 + if t.first_row() { 1 } else { -1 }) as f32;
            render_item(l, ctx, &icon, ix, iy);
            render_overlay(l, ctx, &icon, ix, iy);
        }
    }

    /// `GuiContainerCreative.renderToolTip`: on the search tab the item's
    /// tab (an enchanted book's from its one enchantment) goes under the
    /// name.
    fn tooltip_lines(&self, ctx: &Ctx, s: &ItemStack) -> Vec<String> {
        if self.tab != SEARCH_TAB {
            return tooltip_lines(ctx, s);
        }
        let mut lines = tooltip::tooltip(
            s,
            ctx.i18n,
            ctx.settings.advanced_item_tooltips,
            SHOW_MODIFIERS,
        );
        let mut tab = s.item.creative_tab;
        if tab.is_none()
            && s.item.name == "enchanted_book"
            && let [(id, _)] = enchantment::enchantments(s)[..]
            && let Some(e) = enchantment::by_id(id as i32)
        {
            tab = TABS
                .iter()
                .find(|t| creative::tab_enchantment_types(t.index).contains(&e.kind))
                .map(|t| t.index);
        }
        if let Some(t) = tab {
            let label = format!("§l§9{}", ctx.tr(&TABS[t as usize].translation_key()));
            lines.insert(lines.len().min(1), label);
        }
        tooltip::colored_tooltip(s, lines)
    }

    /// `GuiContainer.keyTyped`: Escape or the inventory key closes the
    /// screen (`closeScreen`); the others act on the slot under the
    /// pointer.
    fn container_key(&mut self, ctx: &mut Ctx, key: Key, code: i32) -> Action {
        if key == Key::Escape || code == Keys::of(ctx).inventory {
            if let Some(p) = ctx.player.as_deref_mut() {
                // C0DPacketCloseWindow, then closeScreenNoPacket: the
                // cursor stack is gone.
                p.container_actions
                    .push(ContainerAction::Close { window_id: 0 });
                p.inventory.cursor = None;
            }
            return Action::CloseAll;
        }
        self.with_input(ctx, |input, gui, p, keys| {
            input.key_typed(gui, p, keys, code)
        });
        Action::None
    }

    /// `isInCreativeMode`, or no player to ask.
    fn creative_mode(ctx: &Ctx) -> bool {
        ctx.player
            .as_deref()
            .is_none_or(|p| p.game_type == GameType::Creative)
    }
}

impl ContainerView for GuiContainerCreative {
    fn slot_count(&self) -> usize {
        if self.inventory_tab() {
            BIN + 1
        } else {
            LIST + 9
        }
    }

    fn slot_at(&self, mx: i32, my: i32) -> Option<usize> {
        let (gx, gy) = self.origin();
        let (rx, ry) = (mx - gx, my - gy);
        (0..self.slot_count()).find(|&i| {
            let (x, y) = self.slot_pos(i);
            rx >= x - 1 && rx < x + 16 + 1 && ry >= y - 1 && ry < y + 16 + 1
        })
    }

    fn outside(&self, mx: i32, my: i32) -> bool {
        let (gx, gy) = self.origin();
        mx < gx || my < gy || mx >= gx + X_SIZE || my >= gy + Y_SIZE
    }

    fn slot_stack<'a>(&'a self, p: &'a PlayerState, i: usize) -> Option<&'a ItemStack> {
        if self.inventory_tab() {
            if i == BIN {
                None
            } else {
                self.container.stack(p, i)
            }
        } else if i < LIST {
            self.grid_stack(i)
        } else {
            self.hotbar.stack(p, i - LIST)
        }
    }

    fn is_item_valid(&self, i: usize, held: &ItemStack) -> bool {
        !self.inventory_tab() || i == BIN || self.container.slots[i].accepts(held)
    }

    /// `ContainerCreative.canDragIntoSlot`
    fn can_drag_into_slot(&self, i: usize) -> bool {
        let (x, y) = self.slot_pos(i);
        let player = self.owner(i) == 0;
        player || (y > 90 && x <= 162)
    }

    fn slot_limit(&self, i: usize) -> i32 {
        if self.inventory_tab() && i != BIN {
            self.container.slots[i].limit()
        } else {
            mc_item::inventory::STACK_LIMIT
        }
    }

    /// `ContainerCreative.func_94530_a`: below the list.
    fn can_merge_slot(&self, i: usize) -> bool {
        self.slot_pos(i).1 > 90
    }

    fn same_inventory(&self, a: usize, b: usize) -> bool {
        self.owner(a) == self.owner(b)
    }

    /// `func_146984_a`
    fn handle_mouse_click(
        &mut self,
        p: &mut PlayerState,
        slot: Option<usize>,
        slot_id: i16,
        button: u32,
        mode: u8,
    ) {
        self.clicked = true;
        let shift = mode == 1;
        let mode = if slot_id == -999 && mode == 0 {
            4
        } else {
            mode
        };
        if slot.is_none() && !self.inventory_tab() && mode != 5 {
            // Off the slots of an item tab: the cursor stack (button 0) or
            // one of its items (button 1) is thrown.
            if let Some(c) = p.inventory.cursor.as_mut() {
                if button == 0 {
                    if let Some(c) = p.inventory.cursor.take() {
                        drop_creative(p, c);
                    }
                } else if button == 1 {
                    let one = split(c, 1);
                    if c.size == 0 {
                        p.inventory.cursor = None;
                    }
                    drop_creative(p, one);
                }
            }
            return;
        }
        if self.inventory_tab() && slot == Some(BIN) && shift {
            // Shift on the bin: every slot of the player's container is
            // emptied, the server told first.
            for i in 0..BIN {
                p.container_actions.push(ContainerAction::Creative {
                    slot: i as i16,
                    item: None,
                });
            }
            p.inventory.main = std::array::from_fn(|_| None);
            p.inventory.armor = Default::default();
            p.craft = Default::default();
            p.craft_result = None;
            return;
        }
        if self.inventory_tab() {
            self.inventory_click(p, slot, slot_id, button, mode);
            return;
        }
        match slot {
            Some(i) if mode != 5 && i < LIST => self.list_click(p, i, button, mode, shift),
            _ => {
                // ContainerCreative.slotClick, then the hotbar slots for the
                // server: all nine after a third-stage button, else the
                // clicked one.
                let id = slot.map_or(slot_id, |i| i as i16);
                self.hotbar.slot_click(p, id, button, mode);
                if button & 3 == 2 {
                    for k in 0..9 {
                        p.container_actions.push(ContainerAction::Creative {
                            slot: 36 + k as i16,
                            item: p.inventory.main[k].clone(),
                        });
                    }
                } else if let Some(i) = slot {
                    let item = self.slot_stack(p, i).cloned();
                    p.container_actions.push(ContainerAction::Creative {
                        slot: i as i16 - 9,
                        item,
                    });
                }
            }
        }
    }
}

impl Screen for GuiContainerCreative {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        if !Self::creative_mode(ctx) {
            self.pending = Some(Action::Replace(Box::new(GuiInventory::new())));
            return;
        }
        // InventoryEffectRenderer.initGui
        self.shifted = init_effect_list(ctx.cb, ctx.player.as_deref(), &mut self.effects_shown);
        let (gx, gy) = self.origin();
        self.search = search_field(gx + 82, gy + 6, ctx.fonts.vanilla.font_height);
        let tab = self.tab;
        self.select(ctx, tab);
        // addCraftingToCrafters: the slots that changed since the player's
        // container was last looked at go to the server.
        if let Some(p) = ctx.player.as_deref_mut() {
            self.container.detect_and_send_changes(p, true);
        }
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        // updateScreen: out of creative mode, the survival inventory.
        if !Self::creative_mode(ctx) && self.pending.is_none() {
            self.pending = Some(Action::Replace(Box::new(GuiInventory::new())));
        }
    }

    fn take_action(&mut self) -> Action {
        self.pending.take().unwrap_or(Action::None)
    }

    fn draw(&mut self, ui: &mut Ui, mouse: (f32, f32)) {
        let ctx = &mut *ui.ctx;
        let (mx, my) = self.view.mouse(ctx, mouse);
        let (gx, gy) = self.origin();
        // The scroll bar follows a held mouse.
        let down = ctx.mouse_down[0];
        let (bx0, by0) = (gx + 175, gy + 18);
        let (bx1, by1) = (bx0 + 14, by0 + 112);
        if !self.was_down && down && mx >= bx0 && my >= by0 && mx < bx1 && my < by1 {
            self.scrolling = self.can_scroll();
        }
        if !down {
            self.scrolling = false;
        }
        self.was_down = down;
        if self.scrolling {
            self.scroll = (((my - by0) as f32 - 7.5) / ((by1 - by0) as f32 - 15.0)).clamp(0.0, 1.0);
        }
        // mouseClickMove: a drag takes in the slots the pointer crosses.
        if let Some(p) = ctx.player.as_deref() {
            let mut input = std::mem::take(&mut self.input);
            input.frame_mouse(self, p, mouse, mx, my);
            self.input = input;
        }

        let mut l = self.view.list(ctx);
        let (w, h) = (self.view.width, self.view.height);
        default_background(&mut l, ctx, w, h);
        // func_146976_a: the other tabs, the window, the search field, the
        // scroll bar, the selected tab.
        for t in TABS.iter().filter(|t| t.index != self.tab) {
            self.draw_tab(&mut l, ctx, t);
        }
        let tab = self.tab_def();
        let bg = ctx.texture(&format!(
            "minecraft/textures/gui/container/creative_inventory/tab_{}",
            tab.background
        ));
        l.bind(bg);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.textured_modal(gx as f32, gy as f32, 0.0, 0.0, X_SIZE as f32, Y_SIZE as f32);
        self.search.draw(&mut l, &ctx.fonts.vanilla);
        if tab.scrolls {
            let tex = ctx.texture(TAB_TEXTURE);
            l.bind(tex);
            l.set_color(1.0, 1.0, 1.0, 1.0);
            let u = if self.can_scroll() { 232.0 } else { 244.0 };
            let y = by0 + ((by1 - by0 - 17) as f32 * self.scroll) as i32;
            l.textured_modal(bx0 as f32, y as f32, u, 0.0, 12.0, 15.0);
        }
        self.draw_tab(&mut l, ctx, tab);

        let Some(p) = ctx.player.take() else {
            super::cb_menu::merge(&mut ui.list, l);
            return;
        };
        if self.inventory_tab() {
            // The player on the inventory tab.
            let (ex, ey) = (gx + 43, gy + 45);
            draw_entity_on_screen(
                &mut l,
                ctx,
                p,
                (ex, ey),
                20.0,
                ((ex - mx) as f32, (ey - 30 - my) as f32),
            );
        }
        // The slots (the crafting ones lie off-screen on the inventory
        // tab), the one under the pointer highlighted.
        let hovered = self.slot_at(mx, my);
        let mut input = std::mem::take(&mut self.input);
        input.hover = hovered;
        let first = if self.inventory_tab() { 5 } else { 0 };
        for i in first..self.slot_count() {
            let (sx, sy) = self.slot_pos(i);
            let (x, y) = ((gx + sx) as f32, (gy + sy) as f32);
            let look = input.slot_look(self, p, i);
            let armor = if self.inventory_tab() && i != BIN {
                self.container.slots[i].armor
            } else {
                None
            };
            draw_slot(&mut l, ctx, look, self.slot_stack(p, i), armor, x, y);
            if hovered == Some(i) {
                l.gradient_rect(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF, 0x80FF_FFFF);
            }
        }
        // func_146979_b: the tab's title.
        if tab.title {
            let title = ctx.tr(&tab.translation_key());
            ctx.fonts
                .vanilla
                .draw(&mut l, &title, (gx + 8) as f32, (gy + 6) as f32, 0x404040);
        }
        if let Some((c, text)) = input.cursor_look(p) {
            let (x, y) = ((mx - 8) as f32, (my - 8) as f32);
            render_item(&mut l, ctx, &c, x, y);
            render_overlay_text(&mut l, ctx, &c, x, y, text.as_deref());
        } else if let Some(st) = hovered
            // Pack Tweaks' "Show Inventory Tooltips" (GuiContainer.drawScreen).
            .filter(|_| ctx.cb.pack_tweaks().container_tooltips())
            .and_then(|i| self.slot_stack(p, i))
        {
            let lines = self.tooltip_lines(ctx, st);
            hovering_text(&mut l, ctx, &lines, mx, my, w, h);
        }
        self.input = input;
        // InventoryEffectRenderer.drawScreen: the effects.
        if self.effects_shown {
            draw_active_effects(&mut l, ctx, p, gx, gy);
        }
        // drawScreen: the name of the tab under the pointer (func_147052_b)…
        let (rx, ry) = (mx - gx, my - gy);
        let over = |x: i32, y: i32, w: i32, h: i32| {
            rx >= x - 1 && rx < x + w + 1 && ry >= y - 1 && ry < y + h + 1
        };
        if let Some(def) = TABS.iter().find(|t| {
            let (tx, ty) = Self::tab_hit_origin(t);
            over(tx + 3, ty + 3, 23, 27)
        }) {
            let lines = vec![ctx.tr(&def.translation_key())];
            hovering_text(&mut l, ctx, &lines, mx, my, w, h);
        }
        // …and the bin's.
        if self.inventory_tab() && over(173, 112, 16, 16) {
            let lines = vec![ctx.tr("inventory.binSlot")];
            hovering_text(&mut l, ctx, &lines, mx, my, w, h);
        }
        ctx.player = Some(p);
        super::cb_menu::merge(&mut ui.list, l);
    }

    fn mouse_clicked(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        // A press on a tab waits for its release.
        if button == 0 && self.tab_at(mx, my).is_some() {
            return Action::None;
        }
        self.input.pressed_at(mouse);
        self.with_input(ctx, |input, gui, p, keys| {
            input.mouse_clicked(gui, p, keys, mx, my, button)
        });
        Action::None
    }

    fn mouse_released(&mut self, ctx: &mut Ctx, mouse: (f32, f32), button: u32) -> Action {
        let (mx, my) = self.view.mouse(ctx, mouse);
        if button == 0
            && let Some(t) = self.tab_at(mx, my)
        {
            self.select(ctx, t);
            return Action::None;
        }
        // super.mouseMovedOrUp: CheatBreaker's ClickEvent.
        ctx.cb.mouse_pressed(button as i32, ctx.now);
        self.with_input(ctx, |input, gui, p, keys| {
            input.mouse_released(gui, p, keys, mx, my, button)
        });
        Action::None
    }

    fn mouse_scrolled(&mut self, _ctx: &mut Ctx, delta: f32) {
        if delta == 0.0 || !self.can_scroll() {
            return;
        }
        let rows = self.items.len() as i32 / 9 - 5 + 1;
        self.scroll = (self.scroll - delta.signum() / rows as f32).clamp(0.0, 1.0);
    }

    fn key_typed(&mut self, ctx: &mut Ctx, key: Key, ch: Option<char>) -> Action {
        let code = ctx.key_code;
        if self.tab != SEARCH_TAB {
            // The chat key opens the search tab.
            let chat = crate::keys::KEY_BINDINGS
                .iter()
                .find(|k| k.description == "key.chat")
                .map_or(i32::MIN, |k| k.code(ctx.settings));
            if code == chat {
                self.select(ctx, SEARCH_TAB);
                return Action::None;
            }
            return self.container_key(ctx, key, code);
        }
        if self.clicked {
            self.clicked = false;
            self.search.set_text("");
        }
        // func_146983_a: the number keys first, then the search field.
        let hotbar = self.with_input(ctx, |input, gui, p, keys| {
            input.hotbar_keys(gui, p, keys, code)
        });
        if hotbar == Some(true) {
            return Action::None;
        }
        if self.search.key(ctx, key, ch) {
            self.refilter(ctx);
            return Action::None;
        }
        self.container_key(ctx, key, code)
    }

    fn pauses_game(&self) -> bool {
        false
    }

    fn creative_items_tab(&self) -> bool {
        self.tab != INVENTORY_TAB
    }

    fn is_container(&self) -> bool {
        true
    }

    fn removed(&mut self, ctx: &mut Ctx) {
        // ContainerCreative.onContainerClosed: the client throws nothing
        // (joinEntityItemWithWorld), so the cursor stack is simply gone; the
        // survival container's crafting grid empties.
        if let Some(p) = ctx.player.as_deref_mut() {
            p.inventory.cursor = None;
            let thrown = self.container.close(p);
            p.thrown.extend(thrown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::container::drag_button;
    use mc_item::item_by_name;

    fn gui(tab: u8) -> GuiContainerCreative {
        let mut g = GuiContainerCreative::new();
        g.tab = tab;
        g.items = creative::tab_items(tab);
        g
    }

    fn creative() -> PlayerState {
        PlayerState::new(GameType::Creative)
    }

    fn reports(p: &PlayerState) -> Vec<(i16, Option<i32>)> {
        p.container_actions
            .iter()
            .filter_map(|a| match a {
                ContainerAction::Creative { slot, item } => {
                    Some((*slot, item.as_ref().map(|s| s.size)))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn clicking_the_list_takes_one_or_a_stack() {
        let mut g = gui(0);
        let mut p = creative();
        g.handle_mouse_click(&mut p, Some(0), 0, 0, 0);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 1);
        g.handle_mouse_click(&mut p, Some(0), 0, 0, 0);
        assert_eq!(
            p.inventory.cursor.as_ref().unwrap().size,
            2,
            "same item adds one"
        );
        g.handle_mouse_click(&mut p, Some(0), 0, 0, 1);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 64, "shift fills");
        g.handle_mouse_click(&mut p, Some(0), 0, 1, 0);
        assert_eq!(
            p.inventory.cursor.as_ref().unwrap().size,
            63,
            "right takes one off"
        );
        g.handle_mouse_click(&mut p, Some(3), 3, 0, 0);
        assert!(
            p.inventory.cursor.is_none(),
            "another item deletes the held stack"
        );
        assert!(reports(&p).is_empty(), "the list is not the player's");
        assert!(g.clicked);
    }

    #[test]
    fn number_keys_fill_the_hotbar_and_report_it() {
        let mut g = gui(0);
        let mut p = creative();
        g.handle_mouse_click(&mut p, Some(0), 0, 4, 2);
        assert_eq!(p.inventory.main[4].as_ref().unwrap().size, 64);
        assert_eq!(reports(&p), [(40, Some(64))], "detectAndSendChanges");
        // Clicking the hotbar row is ContainerCreative.slotClick; the
        // clicked slot (45 + k) is reported as the player's 36 + k.
        g.handle_mouse_click(&mut p, Some(LIST + 4), (LIST + 4) as i16, 0, 0);
        assert!(p.inventory.main[4].is_none() && p.inventory.cursor.is_some());
        assert_eq!(reports(&p)[1], (40, None));
        // A third-stage button reports the whole row.
        g.handle_mouse_click(&mut p, Some(LIST + 7), (LIST + 7) as i16, 2, 0);
        assert_eq!(reports(&p).len(), 2 + 9);
    }

    #[test]
    fn throwing_from_an_item_tab_tells_the_server() {
        let mut g = gui(0);
        let mut p = creative();
        g.handle_mouse_click(&mut p, Some(0), 0, 0, 1);
        // Outside the window: one item with the right button (−999 click
        // mode 0 becomes 4), then the rest; between slots too.
        g.handle_mouse_click(&mut p, None, -999, 1, 0);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 63);
        g.handle_mouse_click(&mut p, None, -1, 0, 0);
        assert!(p.inventory.cursor.is_none());
        assert_eq!(reports(&p), [(-1, Some(1)), (-1, Some(63))]);
        assert!(p.thrown.is_empty(), "the server throws them");
        // The drop key over the list throws a copy.
        g.handle_mouse_click(&mut p, Some(5), 5, 1, 4);
        assert_eq!(reports(&p)[2], (-1, Some(64)));
    }

    #[test]
    fn the_inventory_tab_reports_every_change() {
        let mut g = gui(INVENTORY_TAB);
        let mut p = creative();
        p.inventory.main[9] = Some(ItemStack::new(item_by_name("stone").unwrap(), 5, 0));
        // The first look sends what the server may not know.
        g.container.detect_and_send_changes(&mut p, true);
        assert_eq!(reports(&p), [(9, Some(5))]);
        // Pick the stack up and put it in the hotbar.
        g.handle_mouse_click(&mut p, Some(9), 0, 0, 0);
        g.handle_mouse_click(&mut p, Some(36), 0, 0, 0);
        assert_eq!(reports(&p)[1..], [(9, None), (36, Some(5))]);
        // The drop key: one item, unreported in the slot.
        g.handle_mouse_click(&mut p, Some(36), 0, 0, 4);
        assert_eq!(p.inventory.main[0].as_ref().unwrap().size, 4);
        assert_eq!(*reports(&p).last().unwrap(), (-1, Some(1)));
        // The bin deletes the cursor stack; with shift, everything.
        p.inventory.cursor = Some(ItemStack::new(item_by_name("dirt").unwrap(), 3, 0));
        g.handle_mouse_click(&mut p, Some(BIN), 0, 0, 0);
        assert!(p.inventory.cursor.is_none());
        g.handle_mouse_click(&mut p, Some(BIN), 0, 0, 1);
        assert!(p.inventory.main.iter().all(Option::is_none));
        let cleared = reports(&p).iter().filter(|r| r.1.is_none()).count();
        assert_eq!(cleared, 1 + 45);
    }

    #[test]
    fn dragging_spreads_over_the_hotbar() {
        let mut g = gui(0);
        let mut p = creative();
        p.inventory.cursor = Some(ItemStack::new(item_by_name("dirt").unwrap(), 10, 0));
        assert!(!g.can_drag_into_slot(0), "not into the list");
        assert!(g.can_drag_into_slot(LIST));
        g.handle_mouse_click(&mut p, None, -999, drag_button(0, 0), 5);
        g.handle_mouse_click(&mut p, Some(LIST), LIST as i16, drag_button(1, 0), 5);
        g.handle_mouse_click(
            &mut p,
            Some(LIST + 1),
            (LIST + 1) as i16,
            drag_button(1, 0),
            5,
        );
        g.handle_mouse_click(&mut p, None, -999, drag_button(2, 0), 5);
        assert_eq!(p.inventory.main[0].as_ref().unwrap().size, 5);
        assert_eq!(p.inventory.main[1].as_ref().unwrap().size, 5);
        assert!(p.inventory.cursor.is_none());
        assert_eq!(reports(&p).len(), 2 + 9, "each slot, then the row");
    }

    #[test]
    fn scrolling_moves_by_rows() {
        let mut g = gui(0);
        assert!(g.can_scroll());
        assert_eq!(g.first_row(), 0);
        g.scroll = 1.0;
        let rows = g.items.len() / 9 - 5 + 1;
        assert_eq!(g.first_row(), rows);
        assert!(g.grid_stack(0).is_some());
    }

    #[test]
    fn inventory_tab_layout() {
        let g = gui(INVENTORY_TAB);
        assert_eq!(g.slot_pos(5), (9, 6));
        assert_eq!(g.slot_pos(8), (63, 33));
        assert_eq!(g.slot_pos(9), (9, 54));
        assert_eq!(g.slot_pos(36), (9, 112));
        assert_eq!(g.slot_pos(BIN), (173, 112));
        assert!(g.can_merge_slot(36) && !g.can_merge_slot(9), "y > 90");
        assert!(g.same_inventory(5, 36) && !g.same_inventory(36, BIN));
    }
}
