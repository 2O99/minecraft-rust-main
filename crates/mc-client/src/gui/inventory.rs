//! `ContainerPlayer` and `GuiInventory`: the survival inventory screen.
//!
//! The slot logic is `Container.slotClick` (pick up, place, split, swap,
//! shift-click with `transferStackInSlot`, number-key swaps, pick-block,
//! dropping, the drag-to-spread "quick craft" and double-click
//! collecting) over the player's `InventoryPlayer`. Every click is
//! reported the way `PlayerControllerMP.windowClick` reports it, for a
//! server to repeat.
//!
//! The 2×2 crafting grid and its result live on the player
//! ([`PlayerState::craft`], as vanilla keeps them in
//! `EntityPlayer.inventoryContainer`); a grid slot that changes recomputes
//! the result (`onCraftMatrixChanged`), and taking the result uses up the
//! grid (`SlotCrafting.onPickupFromSlot`).
//!
//! Stacks thrown out of the window, and those the crafting grid and the
//! cursor hold when the screen closes, go to [`PlayerState::thrown`] for
//! the game to drop into the world.

use super::container::{
    ContainerInput, ContainerView, Keys, SlotLook, can_add_to_slot, spread_size, stacks_equal,
};
use super::items::{render_item, render_overlay_text, tooltip_lines};
use super::widgets::{View, default_background};
use super::{Action, Ctx, Key, Screen, Ui};
use crate::player::{ContainerAction, PlayerState};
use crate::render::RenderCtx;
use crate::render::player::render_model;
use glam::Vec3;
use mc_item::ItemStack;
use mc_item::smelting::{is_fuel, smelting_result};
use mc_render::{AlphaTest, Blend, DrawList, Tess, TessBlend, TessCmd, TessVertex, TextureId};

const BACKGROUND: &str = "minecraft/textures/gui/container/inventory.png";
const X_SIZE: i32 = 176;
const Y_SIZE: i32 = 166;

/// Where a container slot's stack lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotRef {
    /// `InventoryPlayer` index (0–35 main, 36–39 armor boots→helmet).
    Player(usize),
    /// The 2×2 crafting grid.
    Craft(usize),
    /// `SlotCrafting`
    CraftResult,
    /// The crafting table's 3×3 grid ([`PlayerState::workbench`]).
    Table(usize),
    /// The crafting table's `SlotCrafting`.
    TableResult,
    /// A slot of the open chest ([`PlayerState::chest`]).
    Chest(usize),
    /// A slot of the open furnace ([`PlayerState::furnace`]): what smelts
    /// (0), the fuel (1), the output (2, `SlotFurnace`).
    Furnace(usize),
    /// A slot of the open dispenser or dropper
    /// ([`PlayerState::dispenser`]), row by row.
    Dispenser(usize),
}

/// `SlotFurnace`: the furnace's output.
const FURNACE_OUTPUT: SlotRef = SlotRef::Furnace(2);

impl SlotRef {
    /// Which `IInventory` the slot belongs to (`Slot.inventory`).
    pub fn inventory(self) -> u8 {
        match self {
            SlotRef::Player(_) => 0,
            SlotRef::Craft(_) => 1,
            SlotRef::CraftResult => 2,
            SlotRef::Table(_) => 3,
            SlotRef::TableResult => 4,
            SlotRef::Chest(_) => 5,
            SlotRef::Furnace(_) => 6,
            SlotRef::Dispenser(_) => 7,
        }
    }

    /// A `SlotCrafting` (over an `InventoryCraftResult`).
    pub fn is_result(self) -> bool {
        matches!(self, SlotRef::CraftResult | SlotRef::TableResult)
    }
}

/// `InventoryCrafting.eventHandler.onCraftMatrixChanged` for a slot of
/// either grid.
fn grid_changed(p: &mut PlayerState, at: SlotRef) {
    match at {
        SlotRef::Craft(_) => p.on_craft_matrix_changed(),
        SlotRef::Table(_) => p.on_workbench_changed(),
        _ => {}
    }
}

/// `Slot`
#[derive(Debug, Clone, Copy)]
pub struct Slot {
    pub at: SlotRef,
    pub x: i32,
    pub y: i32,
    /// `SlotArmor`'s armor type (0 helmet … 3 boots).
    pub armor: Option<u8>,
}

impl Slot {
    /// `getSlotStackLimit`
    pub(crate) fn limit(&self) -> i32 {
        if self.armor.is_some() {
            1
        } else {
            mc_item::inventory::STACK_LIMIT
        }
    }

    /// `isItemValid`
    pub(crate) fn accepts(&self, s: &ItemStack) -> bool {
        match (self.at, self.armor) {
            (at, _) if at.is_result() || at == FURNACE_OUTPUT => false,
            (_, Some(t)) => {
                s.item.armor.is_some_and(|(at, _)| at == t)
                    || (t == 0 && (s.item.name == "pumpkin" || s.item.name == "lit_pumpkin"))
            }
            _ => true,
        }
    }
}

/// Which Java container a [`ContainerPlayer`] stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerKind {
    /// `ContainerPlayer`
    Player,
    /// The hotbar row of `GuiContainerCreative.ContainerCreative` (its
    /// slots 45–53): shift-clicking clears a slot, and a stack dropped
    /// from it is lost (the client "drops" it; no server hears of it).
    CreativeHotbar,
    /// `ContainerWorkbench`: a crafting table's result (0), 3×3 grid
    /// (1–9) and the player's inventory (10–36) and hotbar (37–45).
    Workbench,
    /// `ContainerChest`: the chest's rows of 9, then the player's
    /// inventory and hotbar.
    Chest,
    /// `ContainerFurnace`: the furnace's input (0), fuel (1) and output
    /// (2), then the player's inventory (3–29) and hotbar (30–38).
    Furnace,
    /// `ContainerDispenser`: a dispenser's or a dropper's nine slots (0–8),
    /// then the player's inventory (9–35) and hotbar (36–44).
    Dispenser,
}

/// `Container`'s drag-spread state: `field_94536_g` (0 idle, 1 taking
/// slots), `field_94535_f` (0 even split, 1 one each) and the slots
/// (`field_94537_h`).
#[derive(Debug, Clone, Default)]
struct DragState {
    stage: u32,
    mode: u32,
    slots: Vec<usize>,
}

/// `ContainerPlayer`: the slots over the player's inventory and crafting
/// grid (and, as [`ContainerKind`] says, the other containers built the
/// same way over the player).
#[derive(Debug, Clone)]
pub struct ContainerPlayer {
    pub slots: Vec<Slot>,
    pub kind: ContainerKind,
    /// The creative screen's `CreativeCrafting` is listening:
    /// `detectAndSendChanges` reports what changed.
    pub listening: bool,
    /// `windowId`: 0 for the player's own container.
    pub window_id: u8,
    /// The Java slot number of `slots[0]`.
    first_id: i16,
    drag: DragState,
}

impl Default for ContainerPlayer {
    fn default() -> Self {
        Self::new()
    }
}

fn same_kind(a: &ItemStack, b: &ItemStack) -> bool {
    a.item.id == b.item.id && (!a.has_subtypes() || a.damage == b.damage) && a.tags_equal(b)
}

/// `ItemStack.splitStack`
pub(crate) fn split(s: &mut ItemStack, n: i32) -> ItemStack {
    let mut out = s.clone();
    out.size = n;
    out.animations_to_go = 0;
    s.size -= n;
    out
}

impl ContainerPlayer {
    pub fn new() -> Self {
        let mut slots = vec![Slot {
            at: SlotRef::CraftResult,
            x: 144,
            y: 36,
            armor: None,
        }];
        for i in 0..2 {
            for j in 0..2 {
                slots.push(Slot {
                    at: SlotRef::Craft(j + i * 2),
                    x: 88 + j as i32 * 18,
                    y: 26 + i as i32 * 18,
                    armor: None,
                });
            }
        }
        for i in 0..4u8 {
            slots.push(Slot {
                at: SlotRef::Player(39 - i as usize),
                x: 8,
                y: 8 + i as i32 * 18,
                armor: Some(i),
            });
        }
        for i in 0..3 {
            for j in 0..9 {
                slots.push(Slot {
                    at: SlotRef::Player(j + (i + 1) * 9),
                    x: 8 + j as i32 * 18,
                    y: 84 + i as i32 * 18,
                    armor: None,
                });
            }
        }
        for j in 0..9 {
            slots.push(Slot {
                at: SlotRef::Player(j),
                x: 8 + j as i32 * 18,
                y: 142,
                armor: None,
            });
        }
        ContainerPlayer {
            slots,
            kind: ContainerKind::Player,
            listening: false,
            window_id: 0,
            first_id: 0,
            drag: DragState::default(),
        }
    }

    /// `ContainerCreative`'s hotbar row, slots 45–53.
    pub fn creative_hotbar() -> Self {
        let slots = (0..9)
            .map(|k| Slot {
                at: SlotRef::Player(k),
                x: 9 + k as i32 * 18,
                y: 112,
                armor: None,
            })
            .collect();
        ContainerPlayer {
            slots,
            kind: ContainerKind::CreativeHotbar,
            listening: false,
            window_id: 0,
            first_id: 45,
            drag: DragState::default(),
        }
    }

    /// `ContainerWorkbench` for the window [`PlayerState::workbench`]
    /// holds.
    pub fn workbench(window_id: u8) -> Self {
        let slot = |at, x, y| Slot {
            at,
            x,
            y,
            armor: None,
        };
        let mut slots = vec![slot(SlotRef::TableResult, 124, 35)];
        for i in 0..3 {
            for j in 0..3 {
                slots.push(slot(
                    SlotRef::Table(j + i * 3),
                    30 + j as i32 * 18,
                    17 + i as i32 * 18,
                ));
            }
        }
        for i in 0..3 {
            for j in 0..9 {
                slots.push(slot(
                    SlotRef::Player(j + i * 9 + 9),
                    8 + j as i32 * 18,
                    84 + i as i32 * 18,
                ));
            }
        }
        for j in 0..9 {
            slots.push(slot(SlotRef::Player(j), 8 + j as i32 * 18, 142));
        }
        ContainerPlayer {
            slots,
            kind: ContainerKind::Workbench,
            listening: false,
            window_id,
            first_id: 0,
            drag: DragState::default(),
        }
    }

    /// `ContainerChest` for the window [`PlayerState::chest`] holds:
    /// `rows` rows of the chest, the inventory and the hotbar, moved down
    /// by the rows past four.
    pub fn chest(window_id: u8, rows: usize) -> Self {
        let slot = |at, x, y| Slot {
            at,
            x,
            y,
            armor: None,
        };
        let shift = (rows as i32 - 4) * 18;
        let mut slots = Vec::new();
        for i in 0..rows {
            for j in 0..9 {
                slots.push(slot(
                    SlotRef::Chest(j + i * 9),
                    8 + j as i32 * 18,
                    18 + i as i32 * 18,
                ));
            }
        }
        for i in 0..3 {
            for j in 0..9 {
                slots.push(slot(
                    SlotRef::Player(j + i * 9 + 9),
                    8 + j as i32 * 18,
                    103 + i as i32 * 18 + shift,
                ));
            }
        }
        for j in 0..9 {
            slots.push(slot(SlotRef::Player(j), 8 + j as i32 * 18, 161 + shift));
        }
        ContainerPlayer {
            slots,
            kind: ContainerKind::Chest,
            listening: false,
            window_id,
            first_id: 0,
            drag: DragState::default(),
        }
    }

    /// `ContainerFurnace` for the window [`PlayerState::furnace`] holds.
    pub fn furnace(window_id: u8) -> Self {
        let slot = |at, x, y| Slot {
            at,
            x,
            y,
            armor: None,
        };
        let mut slots = vec![
            slot(SlotRef::Furnace(0), 56, 17),
            slot(SlotRef::Furnace(1), 56, 53),
            slot(FURNACE_OUTPUT, 116, 35),
        ];
        for i in 0..3 {
            for j in 0..9 {
                slots.push(slot(
                    SlotRef::Player(j + i * 9 + 9),
                    8 + j as i32 * 18,
                    84 + i as i32 * 18,
                ));
            }
        }
        for j in 0..9 {
            slots.push(slot(SlotRef::Player(j), 8 + j as i32 * 18, 142));
        }
        ContainerPlayer {
            slots,
            kind: ContainerKind::Furnace,
            listening: false,
            window_id,
            first_id: 0,
            drag: DragState::default(),
        }
    }

    /// `ContainerDispenser` for the window [`PlayerState::dispenser`]
    /// holds: the dispenser's 3×3 slots, the inventory and the hotbar.
    pub fn dispenser(window_id: u8) -> Self {
        let slot = |at, x, y| Slot {
            at,
            x,
            y,
            armor: None,
        };
        let mut slots = Vec::new();
        for i in 0..3 {
            for j in 0..3 {
                slots.push(slot(
                    SlotRef::Dispenser(j + i * 3),
                    62 + j as i32 * 18,
                    17 + i as i32 * 18,
                ));
            }
        }
        for i in 0..3 {
            for j in 0..9 {
                slots.push(slot(
                    SlotRef::Player(j + i * 9 + 9),
                    8 + j as i32 * 18,
                    84 + i as i32 * 18,
                ));
            }
        }
        for j in 0..9 {
            slots.push(slot(SlotRef::Player(j), 8 + j as i32 * 18, 142));
        }
        ContainerPlayer {
            slots,
            kind: ContainerKind::Dispenser,
            listening: false,
            window_id,
            first_id: 0,
            drag: DragState::default(),
        }
    }

    /// `Container.detectAndSendChanges` on the player's container: each
    /// slot that changed since the last look (`inventoryItemStacks`, kept
    /// in [`PlayerState::sent_slots`]) is noted and, with `send`, reported
    /// (`CreativeCrafting.sendSlotContents` → `sendSlotPacket`).
    pub fn detect_and_send_changes(&self, p: &mut PlayerState, send: bool) {
        if p.sent_slots.len() != self.slots.len() {
            p.sent_slots = vec![None; self.slots.len()];
        }
        for i in 0..self.slots.len() {
            if stacks_equal(p.sent_slots[i].as_ref(), self.stack(p, i)) {
                continue;
            }
            let copy = self.stack(p, i).cloned();
            p.sent_slots[i] = copy.clone();
            if send {
                p.container_actions.push(ContainerAction::Creative {
                    slot: i as i16,
                    item: copy,
                });
            }
        }
    }

    /// The slot a Java slot number names.
    fn index(&self, slot_id: i16) -> Option<usize> {
        let i = slot_id.checked_sub(self.first_id)?;
        usize::try_from(i).ok().filter(|&i| i < self.slots.len())
    }

    /// `Container.func_94530_a(stack, slot)`: whether a double-click
    /// collects from the slot (never a crafting output; a furnace's output
    /// is fair game).
    pub fn can_merge_slot(&self, i: usize) -> bool {
        match self.kind {
            ContainerKind::Player
            | ContainerKind::Workbench
            | ContainerKind::Chest
            | ContainerKind::Furnace
            | ContainerKind::Dispenser => !self.slots[i].at.is_result(),
            ContainerKind::CreativeHotbar => self.slots[i].y > 90,
        }
    }

    /// `SlotFurnace.decrStackSize` (and `onSlotChange` after a
    /// shift-click): `n` items left the furnace's output, to be paid for
    /// at the next pickup.
    fn count_taken(&self, p: &mut PlayerState, i: usize, n: i32) {
        if self.slots[i].at == FURNACE_OUTPUT {
            p.count_smelted(n);
        }
    }

    /// `Slot.decrStackSize`: up to `n` items out of slot `i` (the
    /// crafting output gives its whole stack; a crafting-grid slot
    /// recomputes the result).
    pub(crate) fn decr_stack_size(
        &self,
        p: &mut PlayerState,
        i: usize,
        n: i32,
    ) -> Option<ItemStack> {
        let at = self.slots[i].at;
        let size = self.stack(p, i)?.size;
        self.count_taken(p, i, n.min(size));
        let slot = self.stack_mut(p, i);
        let s = slot.as_mut()?;
        let out = if at.is_result() || s.size <= n {
            slot.take()
        } else {
            let out = split(s, n);
            if s.size == 0 {
                *slot = None;
            }
            Some(out)
        };
        grid_changed(p, at);
        out
    }

    /// `Slot.putStack`: a crafting-grid slot recomputes the result
    /// (`InventoryCrafting.setInventorySlotContents`).
    fn put_stack(&self, p: &mut PlayerState, i: usize, s: Option<ItemStack>) {
        *self.stack_mut(p, i) = s;
        grid_changed(p, self.slots[i].at);
    }

    /// `Slot.onPickupFromSlot` after `taken` was taken: from a crafting
    /// output it uses up the grid (`SlotCrafting`), from a furnace's output
    /// it pays for what left it (`SlotFurnace`); other slots do nothing
    /// more.
    fn on_pickup(&self, p: &mut PlayerState, i: usize, taken: &ItemStack) {
        match (self.slots[i].at, self.kind) {
            (SlotRef::CraftResult, ContainerKind::Player) => p.take_crafted(),
            (SlotRef::TableResult, ContainerKind::Workbench) => p.take_workbench_crafted(),
            (FURNACE_OUTPUT, ContainerKind::Furnace) => p.take_smelted(taken),
            _ => {}
        }
    }

    /// `EntityPlayer.dropPlayerItemWithRandomChoice` from inside the
    /// container: the game throws it (a server repeats the click and
    /// throws its own copy).
    fn drop(&self, p: &mut PlayerState, stack: ItemStack) {
        if self.kind != ContainerKind::CreativeHotbar && stack.size > 0 {
            p.thrown.push(stack);
        }
    }

    /// The stack slot `i` holds, written directly (no `Slot` callbacks).
    fn stack_mut<'a>(&self, p: &'a mut PlayerState, i: usize) -> &'a mut Option<ItemStack> {
        match self.slots[i].at {
            SlotRef::Player(k) => p.inventory.slot_mut(k),
            SlotRef::Craft(k) => &mut p.craft[k],
            SlotRef::CraftResult => &mut p.craft_result,
            SlotRef::Table(k) => &mut p.workbench.get_or_insert_with(Default::default).grid[k],
            SlotRef::TableResult => &mut p.workbench.get_or_insert_with(Default::default).result,
            SlotRef::Chest(k) => {
                let items = &mut p.chest.get_or_insert_with(Default::default).items;
                if items.len() <= k {
                    items.resize(k + 1, None);
                }
                &mut items[k]
            }
            SlotRef::Furnace(k) => &mut p.furnace.get_or_insert_with(Default::default).items[k],
            SlotRef::Dispenser(k) => &mut p.dispenser.get_or_insert_with(Default::default).items[k],
        }
    }

    /// `Slot.getStack`
    pub fn stack<'a>(&self, p: &'a PlayerState, i: usize) -> Option<&'a ItemStack> {
        match self.slots[i].at {
            SlotRef::Player(k) => p.inventory.slot(k),
            SlotRef::Craft(k) => p.craft[k].as_ref(),
            SlotRef::CraftResult => p.craft_result.as_ref(),
            SlotRef::Table(k) => p.workbench.as_ref()?.grid[k].as_ref(),
            SlotRef::TableResult => p.workbench.as_ref()?.result.as_ref(),
            SlotRef::Chest(k) => p.chest.as_ref()?.items.get(k)?.as_ref(),
            SlotRef::Furnace(k) => p.furnace.as_ref()?.items[k].as_ref(),
            SlotRef::Dispenser(k) => p.dispenser.as_ref()?.items[k].as_ref(),
        }
    }

    /// `mergeItemStack`: move `s` into slots `start..end`.
    fn merge(
        &self,
        p: &mut PlayerState,
        s: &mut ItemStack,
        start: usize,
        end: usize,
        reverse: bool,
    ) -> bool {
        let mut moved = false;
        let order: Vec<usize> = if reverse {
            (start..end).rev().collect()
        } else {
            (start..end).collect()
        };
        if s.is_stackable() {
            for &k in &order {
                if s.size <= 0 {
                    break;
                }
                let max = s.max_stack();
                if let Some(t) = self.stack_mut(p, k).as_mut()
                    && same_kind(s, t)
                {
                    let total = t.size + s.size;
                    if total <= max {
                        s.size = 0;
                        t.size = total;
                        moved = true;
                    } else if t.size < max {
                        s.size -= max - t.size;
                        t.size = max;
                        moved = true;
                    }
                }
            }
        }
        if s.size > 0 {
            for &k in &order {
                if self.stack(p, k).is_none() {
                    self.put_stack(p, k, Some(s.clone()));
                    s.size = 0;
                    moved = true;
                    break;
                }
            }
        }
        moved
    }

    /// `transferStackInSlot` of `ContainerPlayer`, `ContainerWorkbench`,
    /// `ContainerChest`, `ContainerFurnace` and `ContainerDispenser`.
    /// Shift-clicking a crafting output crafts once (what does not fit is
    /// lost, as in vanilla, since the result is recomputed from the used
    /// grid).
    fn transfer(&mut self, p: &mut PlayerState, i: usize) -> Option<ItemStack> {
        if self.kind == ContainerKind::CreativeHotbar {
            // ContainerCreative.transferStackInSlot: the slot empties.
            *self.stack_mut(p, i) = None;
            return None;
        }
        let mut s = self.stack_mut(p, i).take()?;
        let original = s.clone();
        let ok = if self.kind == ContainerKind::Furnace {
            // The furnace's slots to the inventory (the output to its end,
            // hotbar first); the inventory's to the input if it smelts, else
            // to the fuel slot if it burns, else between the inventory and
            // the hotbar.
            match i {
                2 => {
                    let ok = self.merge(p, &mut s, 3, 39, true);
                    // Slot.onSlotChange → SlotFurnace.onCrafting(stack, n)
                    self.count_taken(p, i, original.size - s.size);
                    ok
                }
                0 | 1 => self.merge(p, &mut s, 3, 39, false),
                _ if smelting_result(&s).is_some() => self.merge(p, &mut s, 0, 1, false),
                _ if is_fuel(&s) => self.merge(p, &mut s, 1, 2, false),
                3..=29 => self.merge(p, &mut s, 30, 39, false),
                _ => self.merge(p, &mut s, 3, 30, false),
            }
        } else if self.kind == ContainerKind::Chest {
            // The chest to the end of the inventory (hotbar first), the
            // inventory to the start of the chest.
            let chest = self.slots.len() - 36;
            if i < chest {
                self.merge(p, &mut s, chest, self.slots.len(), true)
            } else {
                self.merge(p, &mut s, 0, chest, false)
            }
        } else if self.kind == ContainerKind::Dispenser {
            // The dispenser to the end of the inventory (hotbar first), the
            // inventory to the dispenser.
            if i < 9 {
                self.merge(p, &mut s, 9, 45, true)
            } else {
                self.merge(p, &mut s, 0, 9, false)
            }
        } else if self.kind == ContainerKind::Workbench {
            match i {
                0 => self.merge(p, &mut s, 10, 46, true),
                10..=36 => self.merge(p, &mut s, 37, 46, false),
                37..=45 => self.merge(p, &mut s, 10, 37, false),
                _ => self.merge(p, &mut s, 10, 46, false),
            }
        } else {
            let armor_slot = s
                .item
                .armor
                .map(|(t, _)| 5 + t as usize)
                .filter(|&j| self.stack(p, j).is_none());
            match i {
                0 => self.merge(p, &mut s, 9, 45, true),
                1..=8 => self.merge(p, &mut s, 9, 45, false),
                _ if armor_slot.is_some() => {
                    let j = armor_slot.unwrap_or(5);
                    self.merge(p, &mut s, j, j + 1, false)
                }
                9..=35 => self.merge(p, &mut s, 36, 45, false),
                36..=44 => self.merge(p, &mut s, 9, 36, false),
                _ => self.merge(p, &mut s, 9, 45, false),
            }
        };
        if !ok {
            *self.stack_mut(p, i) = Some(s);
            return None;
        }
        // putStack(null) once emptied, else onSlotChanged.
        if s.size > 0 {
            *self.stack_mut(p, i) = Some(s.clone());
        } else {
            self.put_stack(p, i, None);
        }
        if s.size == original.size {
            return None;
        }
        self.on_pickup(p, i, &s);
        Some(original)
    }

    /// `Container.slotClick`, with `slot_id` the Java slot number (−999
    /// outside the window). Returns the stack `windowClick` reports: the
    /// clicked slot's stack before a click, the stack a shift-click moved,
    /// otherwise none.
    pub fn slot_click(
        &mut self,
        p: &mut PlayerState,
        slot_id: i16,
        button: u32,
        mode: u8,
    ) -> Option<ItemStack> {
        // A crafting table's, chest's, furnace's or dispenser's window the
        // server has closed takes no more clicks (its screen is about to
        // go).
        let window = matches!(
            self.kind,
            ContainerKind::Workbench
                | ContainerKind::Chest
                | ContainerKind::Furnace
                | ContainerKind::Dispenser
        );
        if window && p.open_window_id() != self.window_id {
            return None;
        }
        let slot = self.index(slot_id);
        if mode == 5 {
            self.drag_click(p, slot, button);
            return None;
        }
        if self.drag.stage != 0 {
            self.reset_drag();
            return None;
        }
        let creative = p.creative();
        match mode {
            0 | 1 if button <= 1 => {
                if slot_id == -999 {
                    // The cursor stack, or one item of it, is thrown.
                    if let Some(c) = p.inventory.cursor.as_mut() {
                        let thrown = if button == 0 {
                            p.inventory.cursor.take()
                        } else {
                            let one = split(c, 1);
                            if c.size == 0 {
                                p.inventory.cursor = None;
                            }
                            Some(one)
                        };
                        if let Some(t) = thrown {
                            self.drop(p, t);
                        }
                    }
                    return None;
                }
                let i = slot?;
                if mode == 1 {
                    // retrySlotClick while the same item keeps moving.
                    let first = self.transfer(p, i)?;
                    let mut moved = first.clone();
                    while self.stack(p, i).is_some_and(|s| s.item.id == moved.item.id) {
                        match self.transfer(p, i) {
                            Some(m) => moved = m,
                            None => break,
                        }
                    }
                    Some(first)
                } else {
                    let before = self.stack(p, i).cloned();
                    self.pick_or_place(p, i, button);
                    before
                }
            }
            2 if button < 9 => {
                if let Some(i) = slot {
                    self.swap_with_hotbar(p, i, button as usize);
                }
                None
            }
            3 if creative && p.inventory.cursor.is_none() && slot_id >= 0 => {
                // Pick-block in creative: a full stack of the slot's item.
                if let Some(mut s) = slot.and_then(|i| self.stack(p, i).cloned()) {
                    s.size = s.max_stack();
                    p.inventory.cursor = Some(s);
                }
                None
            }
            4 if p.inventory.cursor.is_none() && slot_id >= 0 => {
                // The drop key: one item, or the stack with Ctrl.
                let i = slot?;
                let size = self.stack(p, i)?.size;
                let n = if button == 0 { 1 } else { size };
                if let Some(t) = self.decr_stack_size(p, i, n) {
                    self.on_pickup(p, i, &t);
                    self.drop(p, t);
                }
                None
            }
            6 if slot_id >= 0 => {
                self.collect(p, slot, button);
                if self.kind == ContainerKind::Player {
                    let send = self.listening;
                    self.detect_and_send_changes(p, send);
                }
                None
            }
            _ => None,
        }
    }

    /// `slotClick` mode 6: a double-click with a stack on the cursor
    /// gathers more of it, first from partial stacks, then from full ones.
    fn collect(&mut self, p: &mut PlayerState, slot: Option<usize>, button: u32) {
        let Some(mut held) = p.inventory.cursor.take() else {
            return;
        };
        if slot.is_none_or(|i| self.stack(p, i).is_none()) {
            let n = self.slots.len();
            for pass in 0..2 {
                for step in 0..n {
                    if held.size >= held.max_stack() {
                        break;
                    }
                    let k = if button == 0 { step } else { n - 1 - step };
                    let Some(s) = self.stack(p, k) else {
                        continue;
                    };
                    if can_add_to_slot(Some(s), &held)
                        && self.can_merge_slot(k)
                        && (pass != 0 || s.size != s.max_stack())
                    {
                        let take = (held.max_stack() - held.size).min(s.size);
                        if let Some(part) = self.decr_stack_size(p, k, take) {
                            self.on_pickup(p, k, &part);
                        }
                        held.size += take;
                    }
                }
            }
        }
        p.inventory.cursor = Some(held);
    }

    /// `func_94533_d`
    fn reset_drag(&mut self) {
        self.drag.stage = 0;
        self.drag.slots.clear();
    }

    /// `slotClick` mode 5: the stages of a drag-spread (`button & 3`: 0
    /// begin, 1 add a slot, 2 spread), `button >> 2` the split.
    fn drag_click(&mut self, p: &mut PlayerState, slot: Option<usize>, button: u32) {
        let last = self.drag.stage;
        self.drag.stage = button & 3;
        if (last != 1 || self.drag.stage != 2) && last != self.drag.stage {
            self.reset_drag();
            return;
        }
        let Some(held) = p.inventory.cursor.clone() else {
            self.reset_drag();
            return;
        };
        match self.drag.stage {
            0 => {
                self.drag.mode = (button >> 2) & 3;
                if self.drag.mode <= 1 {
                    self.drag.stage = 1;
                    self.drag.slots.clear();
                } else {
                    self.reset_drag();
                }
            }
            1 => {
                if let Some(i) = slot
                    && can_add_to_slot(self.stack(p, i), &held)
                    && self.slots[i].accepts(&held)
                    && held.size as usize > self.drag.slots.len()
                    && !self.drag.slots.contains(&i)
                {
                    self.drag.slots.push(i);
                }
            }
            2 => {
                if !self.drag.slots.is_empty() {
                    let count = self.drag.slots.len();
                    let mut left = held.size;
                    for i in self.drag.slots.clone() {
                        if can_add_to_slot(self.stack(p, i), &held)
                            && self.slots[i].accepts(&held)
                            && held.size as usize >= count
                        {
                            let have = self.stack(p, i).map_or(0, |s| s.size);
                            let mut s = held.clone();
                            s.size = spread_size(count, self.drag.mode, held.size, have)
                                .min(s.max_stack())
                                .min(self.slots[i].limit());
                            left -= s.size - have;
                            self.put_stack(p, i, Some(s));
                        }
                    }
                    let mut rest = held;
                    rest.size = left;
                    p.inventory.cursor = (rest.size > 0).then_some(rest);
                }
                self.reset_drag();
            }
            _ => self.reset_drag(),
        }
    }

    fn pick_or_place(&mut self, p: &mut PlayerState, i: usize, button: u32) {
        let def = self.slots[i];
        let mut held = p.inventory.cursor.take();
        let slot = self.stack_mut(p, i);
        // `put`: putStack / decrStackSize reached the slot's inventory (a
        // crafting-grid slot then recomputes the result). `taken`:
        // onPickupFromSlot (the crafting output crafts), after `decrStackSize`
        // took `out` items.
        let mut put = false;
        let mut taken = false;
        let mut out = 0;
        match (slot.as_mut(), held.as_mut()) {
            (None, Some(h)) if def.accepts(h) => {
                let n = if button == 0 { h.size } else { 1 }.min(def.limit());
                if h.size >= n {
                    *slot = Some(split(h, n));
                    put = true;
                }
                if h.size == 0 {
                    held = None;
                }
            }
            (None, _) => {}
            (Some(s), None) => {
                let n = if button == 0 {
                    s.size
                } else {
                    (s.size + 1) / 2
                };
                out = n;
                if def.at.is_result() {
                    // InventoryCraftResult.decrStackSize: the whole stack.
                    held = slot.take();
                } else {
                    let part = split(s, n);
                    if s.size == 0 {
                        *slot = None;
                    }
                    held = Some(part);
                }
                put = true;
                taken = true;
            }
            (Some(s), Some(h)) if def.accepts(h) => {
                if s.item.id == h.item.id && s.damage == h.damage && s.tags_equal(h) {
                    let n = if button == 0 { h.size } else { 1 }
                        .min(def.limit() - s.size)
                        .min(h.max_stack() - s.size)
                        .max(0);
                    h.size -= n;
                    s.size += n;
                    if h.size == 0 {
                        held = None;
                    }
                } else if h.size <= def.limit() {
                    std::mem::swap(s, h);
                    put = true;
                }
            }
            (Some(s), Some(h)) => {
                // Taking more from an output slot onto a matching stack.
                if same_kind(s, h) && h.max_stack() > 1 {
                    let n = s.size;
                    if n > 0 && n + h.size <= h.max_stack() {
                        h.size += n;
                        *slot = None;
                        out = n;
                        put = true;
                        taken = true;
                    }
                }
            }
        }
        p.inventory.cursor = held;
        if put {
            grid_changed(p, def.at);
        }
        if taken {
            self.count_taken(p, i, out);
            if let Some(cursor) = p.inventory.cursor.clone() {
                self.on_pickup(p, i, &cursor);
            }
        }
    }

    fn swap_with_hotbar(&mut self, p: &mut PlayerState, i: usize, hot: usize) {
        if hot >= mc_item::inventory::HOTBAR_SIZE {
            return;
        }
        let def = self.slots[i];
        let in_player = matches!(def.at, SlotRef::Player(_));
        let h = p.inventory.main[hot].clone();
        let mut ok = h.as_ref().is_none_or(|h| in_player && def.accepts(h));
        if !ok {
            ok = p.inventory.first_empty().is_some();
        }
        let has = self.stack(p, i).is_some();
        if has && ok {
            let s = self.stack_mut(p, i).take();
            // decrStackSize(stack.stackSize)
            self.count_taken(p, i, s.as_ref().map_or(0, |s| s.size));
            p.inventory.main[hot] = s.clone();
            match h {
                Some(mut h) if !(in_player && def.accepts(&h)) => {
                    p.inventory.add_item_stack(&mut h, false);
                    self.put_stack(p, i, None);
                }
                h => self.put_stack(p, i, h),
            }
            if let Some(s) = s {
                self.on_pickup(p, i, &s);
            }
        } else if !has && let Some(hs) = h.filter(|h| def.accepts(h)) {
            p.inventory.main[hot] = None;
            self.put_stack(p, i, Some(hs));
        }
    }

    /// `onContainerClosed`: the cursor stack, then the crafting grid, are
    /// thrown out (`dropPlayerItemWithRandomChoice`). `ContainerPlayer`
    /// empties its result slot; `ContainerWorkbench` goes with its grid.
    /// `ContainerChest`, `ContainerFurnace` and `ContainerDispenser` keep
    /// the window for the game, which hears of the close from the screen's
    /// [`ContainerAction::Close`] (`closeInventory`; a single-player game
    /// puts the stacks back into the chest, the furnace or the dispenser).
    ///
    /// A container that is no longer the player's open one was closed
    /// already: by the window the server opened since (`handleOpenWindow`
    /// replaces the screen before the window's contents arrive), by the
    /// server's `S2E`, or by the table, chest, furnace or dispenser going
    /// away (`canInteractWith`).
    pub fn close(&mut self, p: &mut PlayerState) -> Vec<ItemStack> {
        if p.open_window_id() != self.window_id {
            return Vec::new();
        }
        let mut thrown: Vec<ItemStack> = p.inventory.cursor.take().into_iter().collect();
        match self.kind {
            ContainerKind::Workbench => {
                if let Some(w) = p.workbench.take() {
                    thrown.extend(w.grid.into_iter().flatten());
                }
            }
            ContainerKind::Chest | ContainerKind::Furnace | ContainerKind::Dispenser => {}
            ContainerKind::Player | ContainerKind::CreativeHotbar => {
                thrown.extend(p.craft.iter_mut().filter_map(Option::take));
                p.craft_result = None;
            }
        }
        thrown
    }
}

/// `SlotArmor.getBackgroundIconIndex`: the outline in an empty armor slot.
pub fn empty_armor_icon(l: &mut DrawList, ctx: &mut Ctx, armor: u8, x: f32, y: f32) {
    let kind = ["helmet", "chestplate", "leggings", "boots"][armor.min(3) as usize];
    let tex = ctx.texture(&format!(
        "minecraft/textures/items/empty_armor_slot_{kind}.png"
    ));
    l.bind(tex);
    l.set_color(1.0, 1.0, 1.0, 1.0);
    l.textured(x, y, 16.0, 16.0, 0.0, 0.0, 1.0, 1.0);
}

/// `GuiContainer.drawHoveringText`
pub fn hovering_text(
    l: &mut DrawList,
    ctx: &Ctx,
    lines: &[String],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    if lines.is_empty() {
        return;
    }
    let font = &ctx.fonts.vanilla;
    let width = lines
        .iter()
        .map(|s| font.string_width(s))
        .max()
        .unwrap_or(0);
    let mut x = x + 12;
    let mut y = y - 12;
    let mut height = 8;
    if lines.len() > 1 {
        height += 2 + (lines.len() as i32 - 1) * 10;
    }
    if x + width > w {
        x -= 28 + width;
    }
    if y + height + 6 > h {
        y = h - height - 6;
    }
    let (x0, y0, x1, y1) = (x as f32, y as f32, (x + width) as f32, (y + height) as f32);
    let bg = 0xF010_0010;
    l.gradient_rect(x0 - 3.0, y0 - 4.0, x1 + 3.0, y0 - 3.0, bg, bg);
    l.gradient_rect(x0 - 3.0, y1 + 3.0, x1 + 3.0, y1 + 4.0, bg, bg);
    l.gradient_rect(x0 - 3.0, y0 - 3.0, x1 + 3.0, y1 + 3.0, bg, bg);
    l.gradient_rect(x0 - 4.0, y0 - 3.0, x0 - 3.0, y1 + 3.0, bg, bg);
    l.gradient_rect(x1 + 3.0, y0 - 3.0, x1 + 4.0, y1 + 3.0, bg, bg);
    let (b0, b1) = (0x5050_00FF, 0x5028_007F);
    l.gradient_rect(
        x0 - 3.0,
        y0 - 3.0 + 1.0,
        x0 - 3.0 + 1.0,
        y1 + 3.0 - 1.0,
        b0,
        b1,
    );
    l.gradient_rect(x1 + 2.0, y0 - 3.0 + 1.0, x1 + 3.0, y1 + 3.0 - 1.0, b0, b1);
    l.gradient_rect(x0 - 3.0, y0 - 3.0, x1 + 3.0, y0 - 3.0 + 1.0, b0, b0);
    l.gradient_rect(x0 - 3.0, y1 + 2.0, x1 + 3.0, y1 + 3.0, b1, b1);
    let mut ty = y;
    for (i, line) in lines.iter().enumerate() {
        font.draw_with_shadow(l, line, x as f32, ty as f32, 0xFFFF_FFFF);
        if i == 0 {
            ty += 2;
        }
        ty += 10;
    }
}

/// `InventoryEffectRenderer.initGui`'s test: the player has effects as
/// the screen opens and the Potion Effects mod's "Show Potion info in
/// inventory" (or, while the mod is off, the global one) is on.
pub(crate) fn effect_list_shown(cb: &crate::cb::Cb, p: Option<&PlayerState>) -> bool {
    p.is_some_and(|p| !p.effects.is_empty())
        && crate::cb::mods::potion_effects::inventory_shows_effects(cb)
}

/// `InventoryEffectRenderer.initGui` after `GuiContainer.initGui`: sets
/// `shown` (`field_147045_u`, which stays set once set, through resizes)
/// when the list shows, and returns whether the window moves right for it
/// this time ("Potion info shifts inventory").
pub(crate) fn init_effect_list(
    cb: &crate::cb::Cb,
    p: Option<&PlayerState>,
    shown: &mut bool,
) -> bool {
    let now = effect_list_shown(cb, p);
    *shown |= now;
    now && cb.global.bool(crate::cb::global::SHIFT_POTION_INFO)
}

/// `GuiContainer.initGui`'s `guiLeft`, or `InventoryEffectRenderer`'s
/// when the window is `shifted` right to make room for the effect list.
pub(crate) fn window_left(width: i32, x_size: i32, shifted: bool) -> i32 {
    if shifted {
        160 + (width - x_size - 200) / 2
    } else {
        (width - x_size) / 2
    }
}

/// `InventoryEffectRenderer.func_147044_g`: the active effects down the
/// window's left side, each on `inventory.png`'s 140×32 panel with its
/// icon, its name and level, and the time it has left.
pub(crate) fn draw_active_effects(
    l: &mut DrawList,
    ctx: &mut Ctx,
    p: &PlayerState,
    gx: i32,
    gy: i32,
) {
    let effects = p.effects.ordered();
    if effects.is_empty() {
        return;
    }
    let x = gx - 124;
    let mut y = gy;
    let step = if effects.len() > 5 {
        132 / (effects.len() as i32 - 1)
    } else {
        33
    };
    let tex = ctx.texture(BACKGROUND);
    for e in &effects {
        let Some(potion) = e.potion() else {
            y += step;
            continue;
        };
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.bind(tex);
        l.textured_modal(x as f32, y as f32, 0.0, 166.0, 140.0, 32.0);
        if potion.has_status_icon() {
            let i = potion.icon as i32;
            let (u, v) = (i % 8 * 18, 198 + i / 8 * 18);
            l.textured_modal(
                (x + 6) as f32,
                (y + 7) as f32,
                u as f32,
                v as f32,
                18.0,
                18.0,
            );
        }
        let mut name = ctx.tr(potion.name);
        let level = match e.amplifier {
            1 => Some("enchantment.level.2"),
            2 => Some("enchantment.level.3"),
            3 => Some("enchantment.level.4"),
            _ => None,
        };
        if let Some(key) = level {
            name = format!("{name} {}", ctx.tr(key));
        }
        let font = &ctx.fonts.vanilla;
        font.draw_with_shadow(l, &name, (x + 28) as f32, (y + 6) as f32, 0xFF_FFFF);
        let time = mc_item::potion::duration_string(e);
        font.draw_with_shadow(l, &time, (x + 28) as f32, (y + 16) as f32, 8_355_711);
        y += step;
    }
}

/// `GuiInventory`
pub struct GuiInventory {
    view: View,
    pub container: ContainerPlayer,
    /// `GuiContainer`'s clicks, drags and keys.
    input: ContainerInput,
    /// `initGui` or `updateScreen` in creative mode: the creative
    /// inventory takes this screen's place.
    pending: Option<Action>,
    /// `InventoryEffectRenderer.field_147045_u`: the effect list shows.
    effects_shown: bool,
    /// The last `initGui` moved the window right for the effect list.
    shifted: bool,
}

impl Default for GuiInventory {
    fn default() -> Self {
        Self::new()
    }
}

impl GuiInventory {
    pub fn new() -> Self {
        GuiInventory {
            view: View::default(),
            container: ContainerPlayer::new(),
            input: ContainerInput::default(),
            pending: None,
            effects_shown: false,
            shifted: false,
        }
    }

    /// `playerController.isInCreativeMode()`
    fn creative_mode(ctx: &Ctx) -> bool {
        ctx.player
            .as_deref()
            .is_some_and(|p| p.game_type == crate::player::GameType::Creative)
    }

    /// `displayGuiScreen(new GuiContainerCreative(thePlayer))`
    fn switch_to_creative(&mut self, ctx: &Ctx) {
        if Self::creative_mode(ctx) && self.pending.is_none() {
            let creative = super::creative::GuiContainerCreative::new();
            self.pending = Some(Action::Replace(Box::new(creative)));
        }
    }

    fn origin(&self) -> (i32, i32) {
        (
            window_left(self.view.width, X_SIZE, self.shifted),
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
}

impl ContainerView for GuiInventory {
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

fn player<'a>(ctx: &'a mut Ctx) -> Option<&'a mut PlayerState> {
    ctx.player.as_deref_mut()
}

/// `GuiContainer.func_146977_a`: a slot's stack (or what a drag would
/// leave there, over a white square), or the empty armor outline.
pub(crate) fn draw_slot(
    l: &mut DrawList,
    ctx: &mut Ctx,
    look: SlotLook,
    stack: Option<&ItemStack>,
    armor: Option<u8>,
    x: f32,
    y: f32,
) {
    let (stack, text, preview) = match look {
        SlotLook::Hidden => return,
        SlotLook::Normal => (stack.cloned(), None, false),
        SlotLook::Preview(s, t) => (Some(s), t, true),
    };
    match stack {
        None => {
            if let Some(t) = armor {
                empty_armor_icon(l, ctx, t, x, y);
            }
        }
        Some(s) => {
            if preview {
                l.rect(x, y, x + 16.0, y + 16.0, 0x80FF_FFFF);
            }
            render_item(l, ctx, &s, x, y);
            render_overlay_text(l, ctx, &s, x, y, text.as_deref());
        }
    }
}

impl Screen for GuiInventory {
    fn init(&mut self, ctx: &mut Ctx) {
        self.view = View::new(ctx);
        self.switch_to_creative(ctx);
        if self.pending.is_none() {
            // InventoryEffectRenderer.initGui
            self.shifted = init_effect_list(ctx.cb, ctx.player.as_deref(), &mut self.effects_shown);
        }
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        // updateScreen (no GuiContainer.updateScreen death check here).
        self.switch_to_creative(ctx);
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
        let (gx, gy) = self.origin();
        let bg = ctx.texture(BACKGROUND);
        l.set_color(1.0, 1.0, 1.0, 1.0);
        l.bind(bg);
        // Pack Tweaks' "Transparent Inventory" leaves the window out.
        if ctx.cb.pack_tweaks().inventory_background() {
            l.textured_modal(gx as f32, gy as f32, 0.0, 0.0, X_SIZE as f32, Y_SIZE as f32);
        }
        // drawGuiContainerForegroundLayer
        let title = ctx.tr("container.crafting");
        ctx.fonts
            .vanilla
            .draw(&mut l, &title, (gx + 86) as f32, (gy + 16) as f32, 0x404040);

        let Some(p) = ctx.player.take() else {
            super::cb_menu::merge(&mut ui.list, l);
            return;
        };
        // drawGuiContainerBackgroundLayer: the player beside the armor.
        let (ex, ey) = (gx + 51, gy + 75);
        draw_entity_on_screen(
            &mut l,
            ctx,
            p,
            (ex, ey),
            30.0,
            ((ex - mx) as f32, (ey - 50 - my) as f32),
        );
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
        // InventoryEffectRenderer.drawScreen: the effects over everything.
        if self.effects_shown {
            draw_active_effects(&mut l, ctx, p, gx, gy);
        }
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
            // EntityClientPlayerMP.closeScreen: the server closes it too.
            if let Some(p) = player(ctx) {
                p.container_actions
                    .push(ContainerAction::Close { window_id: 0 });
            }
            return Action::CloseAll;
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
        if let Some(p) = player(ctx) {
            let thrown = self.container.close(p);
            p.thrown.extend(thrown);
        }
    }
}

/// `GuiInventory.func_147046_a`: the player model standing at `at` (its
/// feet), `scale` GUI units to a block, turned toward the pointer `look`
/// away from it. The model is drawn back to front into the GUI's list,
/// which has no depth buffer.
pub(crate) fn draw_entity_on_screen(
    l: &mut DrawList,
    ctx: &mut Ctx,
    player: &PlayerState,
    at: (i32, i32),
    scale: f32,
    look: (f32, f32),
) {
    let (Some(pose), Some(icons)) = (ctx.player_pose, ctx.items.as_ref()) else {
        return;
    };
    let pose = pose.facing_mouse(look.0, look.1);
    let player_look = ctx.player_look.clone().unwrap_or_default();
    let show_capes = ctx.settings.of_bool("ofShowCapes");
    let (atlas, atlas_texture, grass, foliage) =
        (icons.atlas, icons.texture, icons.grass, icons.foliage);
    let mut t = Tess::new(l.target.0, l.target.1);
    t.quad_normals = Some(Vec::new());
    t.translate(at.0 as f32, at.1 as f32, 50.0);
    t.scale(-scale, scale, scale);
    t.rotate(180.0, 0.0, 0.0, 1.0);
    t.rotate(135.0, 0.0, 1.0, 0.0);
    t.enable_standard_item_lighting();
    t.rotate(-135.0, 0.0, 1.0, 0.0);
    t.rotate(-(look.1 / 40.0).atan() * 20.0, 1.0, 0.0, 0.0);
    // translate(0, yOffset) cancels RenderPlayer.doRender's `y − yOffset`:
    // the feet stay at the anchor. The lightmap is at full brightness.
    let mut rc = RenderCtx {
        gpu: super::Gpu {
            device: ctx.gpu.device,
            queue: ctx.gpu.queue,
            gui: &mut *ctx.gpu.gui,
        },
        assets: ctx.assets,
        textures: &mut *ctx.textures,
        atlas,
        atlas_texture,
        grass,
        foliage,
        sun_brightness: 1.0,
        // CheatBreaker's GameSettings.getGamma: Fullbright with FPS Boost.
        gamma: crate::cb::global::gamma(&ctx.cb.global, ctx.settings.gamma),
        sky_flash: false,
        // The world's lightmap, night vision included (at the pose's
        // partial tick).
        night_vision: crate::render::fog::night_vision_brightness(player, 1.0).unwrap_or(0.0),
        now_ms: ctx.now,
        font: None,
        show_capes,
        glint: ctx.cb.glint(),
        hit_color: ctx.cb.hit_color(),
        cosmetics: ctx.cb.cosmetics.worn.clone(),
        others: Default::default(),
    };
    render_model(&mut t, &mut rc, player, &pose, &player_look);
    let glint = t
        .commands
        .iter()
        .any(|c| c.state.blend == TessBlend::Glint)
        .then(|| {
            rc.textures
                .squared(&mut rc.gpu, rc.assets, crate::cb::glint::TEXTURE)
        });
    draw_sorted(l, &t, glint);
}

/// The quads of `t` (in this list's coordinates) back to front. Quads
/// turned away from the viewer are left out: against vanilla's depth
/// buffer the faces in front of them hide them.
/// `glint` is the glint texture with its colours squared, for the
/// enchantment glint's faces: their `GL_EQUAL` depth test has no depth
/// buffer here, so each face a glint covers clears its alpha and writes its
/// own, and the glint (its colour squared, as `GL_SRC_COLOR, GL_ONE`
/// squares it) adds by that alpha.
fn draw_sorted(l: &mut DrawList, t: &Tess, glint: Option<TextureId>) {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Plain,
        /// A face the glint is drawn over.
        Glinted,
        Glint,
    }
    struct Face {
        depth: f32,
        texture: TextureId,
        alpha_test: bool,
        kind: Kind,
        p: [Vec3; 4],
        uv: [[f32; 2]; 4],
        c: [[f32; 4]; 4],
    }
    let unpack = |c: u32| [0, 8, 16, 24].map(|s| ((c >> s) & 255) as f32 / 255.0);
    // Each quad is the triangles v0 v1 v2, v0 v2 v3.
    let corners = |q: &[TessVertex; 6]| [q[0], q[1], q[2], q[5]];
    let key = |v: &[TessVertex; 4]| v.map(|v| v.position.map(f32::to_bits));
    let quads = |cmd: &TessCmd| {
        let range = cmd.first as usize..(cmd.first + cmd.count) as usize;
        t.vertices[range].as_chunks::<6>().0
    };
    let is_glint = |cmd: &TessCmd| cmd.state.blend == TessBlend::Glint;
    let glinted: std::collections::HashSet<_> = t
        .commands
        .iter()
        .filter(|cmd| is_glint(cmd))
        .flat_map(|cmd| quads(cmd).iter().map(|q| key(&corners(q))))
        .collect();
    let normals = t.quad_normals.as_deref().unwrap_or(&[]);
    let mut index = 0;
    let mut faces = Vec::new();
    for cmd in &t.commands {
        for q in quads(cmd) {
            let normal = normals.get(index).copied().unwrap_or(Vec3::ZERO);
            index += 1;
            if normal.z < 0.0 {
                continue;
            }
            let v = corners(q);
            let kind = if is_glint(cmd) {
                Kind::Glint
            } else if glinted.contains(&key(&v)) {
                Kind::Glinted
            } else {
                Kind::Plain
            };
            let p =
                v.map(|v| Vec3::new(v.position[0], v.position[1], v.position[2]) / v.position[3]);
            faces.push(Face {
                depth: (p[0].z + p[1].z + p[2].z + p[3].z) / 4.0,
                texture: cmd.texture,
                alpha_test: cmd.state.alpha_test != AlphaTest::Off,
                kind,
                p,
                uv: v.map(|v| v.uv),
                c: v.map(|v| unpack(v.color)),
            });
        }
    }
    // Nearer is larger z; a stable sort keeps a face before the tint or
    // glint drawn over it. Opaque faces pass through the GUI's alpha
    // blending unchanged.
    faces.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    let color = l.color();
    let write_alpha = l.write_alpha();
    l.set_color(1.0, 1.0, 1.0, 1.0);
    l.set_write_alpha(true);
    l.set_blend(Blend::Alpha);
    for f in faces {
        match f.kind {
            Kind::Glint => {
                let Some(texture) = glint else {
                    continue;
                };
                l.bind(texture);
                l.set_alpha_test(f.alpha_test);
                l.set_blend(Blend::MaskedAdd);
                let squared = f.c.map(|c| [c[0] * c[0], c[1] * c[1], c[2] * c[2], c[3]]);
                l.quad3(f.p, f.uv, squared);
                l.set_blend(Blend::Alpha);
                continue;
            }
            Kind::Glinted => {
                l.bind(TextureId::WHITE);
                l.set_alpha_test(false);
                l.set_blend(Blend::ClearAlpha);
                l.quad3(f.p, f.uv, f.c);
                l.set_blend(Blend::Alpha);
            }
            Kind::Plain => {}
        }
        l.bind(f.texture);
        l.set_alpha_test(f.alpha_test);
        l.quad3(f.p, f.uv, f.c);
    }
    l.set_alpha_test(true);
    l.set_write_alpha(write_alpha);
    l.set_color(color[0], color[1], color[2], color[3]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::GameType;
    use mc_item::item_by_name;

    fn stack(name: &str, n: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), n, 0)
    }

    fn survival() -> PlayerState {
        PlayerState::new(GameType::Survival)
    }

    #[test]
    fn the_models_glint_adds_only_over_its_face() {
        let p = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut t = Tess::new(64, 64);
        t.bind(TextureId(5));
        t.quad(p, uv);
        t.state.blend = TessBlend::Glint;
        t.state.depth_equal = true;
        t.bind(TextureId(6));
        t.set_color(1.0, 0.5, 1.0, 1.0);
        t.quad(p, uv);
        let mut l = DrawList::new(64, 64, 64.0, 64.0);
        draw_sorted(&mut l, &t, Some(TextureId(7)));
        // The face's alpha cleared, the face, then the glint by its alpha
        // in the squared texture.
        let drawn: Vec<(Blend, TextureId)> =
            l.commands.iter().map(|c| (c.blend, c.texture)).collect();
        assert_eq!(
            drawn,
            vec![
                (Blend::ClearAlpha, TextureId::WHITE),
                (Blend::Alpha, TextureId(5)),
                (Blend::MaskedAdd, TextureId(7)),
            ]
        );
        // Its colour squared, as GL_SRC_COLOR squares it.
        let c = l.vertices[l.commands[2].first as usize].color;
        assert_eq!(c & 0xFF, 255);
        assert!((62..=65).contains(&((c >> 8) & 0xFF)), "{c:08x}");
        // A face without a glint is drawn alone.
        let mut plain = Tess::new(64, 64);
        plain.bind(TextureId(5));
        plain.quad(p, uv);
        let mut l = DrawList::new(64, 64, 64.0, 64.0);
        draw_sorted(&mut l, &plain, None);
        assert_eq!(l.commands.len(), 1);
        assert_eq!(l.commands[0].blend, Blend::Alpha);
    }

    #[test]
    fn the_effect_list_and_its_shift_follow_the_settings() {
        let mut cb = crate::cb::Cb::new(std::path::Path::new("unused"));
        let mut p = survival();
        let mut shown = false;
        assert!(!init_effect_list(&cb, Some(&p), &mut shown) && !shown);
        p.effects.put(mc_item::potion::PotionEffect::new(1, 200, 0));
        assert!(!init_effect_list(&cb, Some(&p), &mut shown) && shown);
        cb.global
            .get_mut(crate::cb::global::SHIFT_POTION_INFO)
            .value = true.into();
        assert!(init_effect_list(&cb, Some(&p), &mut shown));
        assert_eq!(window_left(427, 176, true), 160 + (427 - 176 - 200) / 2);
        assert_eq!(window_left(427, 176, false), (427 - 176) / 2);
        // The Potion Effects mod, on, has its own switch (off by default);
        // a list once shown stays shown, unshifted, through a resize.
        let i = cb.module_index(crate::cb::mods::POTION_EFFECTS).unwrap();
        cb.modules[i].enabled = true;
        assert!(!init_effect_list(&cb, Some(&p), &mut shown) && shown);
        let mut fresh = false;
        assert!(!init_effect_list(&cb, Some(&p), &mut fresh) && !fresh);
    }

    #[test]
    fn slots_match_container_player() {
        let c = ContainerPlayer::new();
        assert_eq!(c.slots.len(), 45);
        assert_eq!((c.slots[0].x, c.slots[0].y), (144, 36));
        assert_eq!(c.slots[5].at, SlotRef::Player(39), "helmet first");
        assert_eq!(c.slots[9].at, SlotRef::Player(9));
        assert_eq!((c.slots[36].at, c.slots[36].y), (SlotRef::Player(0), 142));
    }

    #[test]
    fn pick_up_split_and_place() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.main[0] = Some(stack("cobblestone", 9));
        let reported = c.slot_click(&mut p, 36, 1, 0);
        assert_eq!(reported.unwrap().size, 9, "the slot as it was");
        assert_eq!(
            p.inventory.cursor.as_ref().unwrap().size,
            5,
            "right click takes the larger half"
        );
        assert_eq!(p.inventory.main[0].as_ref().unwrap().size, 4);
        assert!(c.slot_click(&mut p, 9, 1, 0).is_none(), "an empty slot");
        assert_eq!(
            p.inventory.main[9].as_ref().unwrap().size,
            1,
            "right click places one"
        );
        c.slot_click(&mut p, 36, 0, 0);
        assert!(p.inventory.cursor.is_none());
        assert_eq!(p.inventory.main[0].as_ref().unwrap().size, 8);
    }

    #[test]
    fn armor_slots_take_only_matching_armor() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.cursor = Some(stack("iron_boots", 1));
        c.slot_click(&mut p, 5, 0, 0);
        assert!(
            p.inventory.armor[3].is_none(),
            "boots don't go in the helmet slot"
        );
        c.slot_click(&mut p, 8, 0, 0);
        assert_eq!(
            p.inventory.armor[0].as_ref().unwrap().item.name,
            "iron_boots"
        );
    }

    #[test]
    fn shift_click_moves_between_sections() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.main[10] = Some(stack("stone", 20));
        p.inventory.main[2] = Some(stack("stone", 60));
        let moved = c.slot_click(&mut p, 10, 0, 1).unwrap();
        assert_eq!(moved.size, 20, "the stack before it moved");
        assert_eq!(p.inventory.main[2].as_ref().unwrap().size, 64);
        assert_eq!(p.inventory.main[0].as_ref().unwrap().size, 16);
        assert!(p.inventory.main[10].is_none());
        p.inventory.main[20] = Some(stack("diamond_chestplate", 1));
        c.slot_click(&mut p, 20, 0, 1);
        assert_eq!(
            p.inventory.armor[2].as_ref().unwrap().item.name,
            "diamond_chestplate"
        );
    }

    #[test]
    fn number_keys_swap_with_the_hotbar() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.main[15] = Some(stack("apple", 2));
        p.inventory.main[3] = Some(stack("bread", 1));
        assert!(c.slot_click(&mut p, 15, 3, 2).is_none());
        assert_eq!(p.inventory.main[3].as_ref().unwrap().item.name, "apple");
        assert_eq!(p.inventory.main[15].as_ref().unwrap().item.name, "bread");
    }

    #[test]
    fn dragging_spreads_in_three_stages() {
        use crate::gui::container::drag_button;
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.cursor = Some(stack("dirt", 10));
        p.inventory.main[11] = Some(stack("dirt", 64));
        c.slot_click(&mut p, -999, drag_button(0, 0), 5);
        for slot in [9, 10, 11] {
            c.slot_click(&mut p, slot, drag_button(1, 0), 5);
        }
        assert_eq!(p.inventory.main[9], None, "nothing moves before the end");
        c.slot_click(&mut p, -999, drag_button(2, 0), 5);
        assert_eq!(p.inventory.main[9].as_ref().unwrap().size, 3);
        assert_eq!(p.inventory.main[10].as_ref().unwrap().size, 3);
        assert_eq!(
            p.inventory.main[11].as_ref().unwrap().size,
            64,
            "a full stack counts in the split but takes nothing"
        );
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 4);
        // One each with the right button.
        c.slot_click(&mut p, -999, drag_button(0, 1), 5);
        c.slot_click(&mut p, 12, drag_button(1, 1), 5);
        c.slot_click(&mut p, 13, drag_button(1, 1), 5);
        c.slot_click(&mut p, -999, drag_button(2, 1), 5);
        assert_eq!(p.inventory.main[12].as_ref().unwrap().size, 1);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 2);
        // A stage out of order cancels the drag.
        c.slot_click(&mut p, 14, drag_button(1, 0), 5);
        c.slot_click(&mut p, -999, drag_button(2, 0), 5);
        assert!(p.inventory.main[14].is_none());
    }

    #[test]
    fn double_click_collects_partial_stacks_first() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.cursor = Some(stack("stick", 10));
        p.inventory.main[9] = Some(stack("stick", 64));
        p.inventory.main[10] = Some(stack("stick", 20));
        p.inventory.main[11] = Some(stack("apple", 5));
        c.slot_click(&mut p, 12, 0, 6);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 64);
        assert!(p.inventory.main[10].is_none(), "the partial stack first");
        assert_eq!(p.inventory.main[9].as_ref().unwrap().size, 30);
        assert_eq!(p.inventory.main[11].as_ref().unwrap().size, 5);
    }

    #[test]
    fn closing_throws_the_cursor_and_the_grid() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.craft[2] = Some(stack("planks", 4));
        p.on_craft_matrix_changed();
        assert_eq!(p.craft_result.as_ref().unwrap().item.name, "wooden_button");
        p.inventory.cursor = Some(stack("stick", 2));
        let thrown = c.close(&mut p);
        assert!(p.inventory.cursor.is_none() && p.craft.iter().all(Option::is_none));
        assert!(p.craft_result.is_none());
        let names: Vec<_> = thrown.iter().map(|s| s.item.name).collect();
        assert_eq!(names, ["stick", "planks"]);
        assert!(p.inventory.main.iter().all(Option::is_none));
    }

    fn log(n: i32) -> ItemStack {
        stack("log", n)
    }

    #[test]
    fn the_grid_crafts_into_the_result_slot() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.cursor = Some(log(2));
        // Right-click one log into the grid's first slot.
        c.slot_click(&mut p, 1, 1, 0);
        assert_eq!(p.craft[0].as_ref().unwrap().size, 1);
        let result = p.craft_result.clone().unwrap();
        assert_eq!((result.item.name, result.size), ("planks", 4));
        // Put the other log on it too, then take the planks.
        c.slot_click(&mut p, 1, 0, 0);
        let reported = c.slot_click(&mut p, 0, 0, 0);
        assert_eq!(reported, Some(result), "windowClick reports the result");
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 4);
        assert_eq!(p.craft[0].as_ref().unwrap().size, 1, "one log used");
        assert!(p.craft_result.is_some(), "the last log still makes planks");
        // A click on the result with planks in hand adds to them.
        c.slot_click(&mut p, 0, 0, 0);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 8);
        assert!(p.craft[0].is_none() && p.craft_result.is_none());
    }

    #[test]
    fn right_click_takes_the_whole_result() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.craft[3] = Some(log(1));
        p.on_craft_matrix_changed();
        c.slot_click(&mut p, 0, 1, 0);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 4);
        assert!(p.craft[3].is_none());
    }

    #[test]
    fn shift_click_crafts_until_the_grid_runs_out() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.craft[1] = Some(log(3));
        p.on_craft_matrix_changed();
        let moved = c.slot_click(&mut p, 0, 0, 1).unwrap();
        assert_eq!((moved.item.name, moved.size), ("planks", 4));
        // Into the hotbar from its end (mergeItemStack reversed).
        assert_eq!(p.inventory.main[8].as_ref().unwrap().size, 12);
        assert!(p.craft[1].is_none() && p.craft_result.is_none());
    }

    #[test]
    fn number_keys_and_the_drop_key_craft_too() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.craft[0] = Some(log(2));
        p.on_craft_matrix_changed();
        c.slot_click(&mut p, 0, 4, 2);
        assert_eq!(p.inventory.main[4].as_ref().unwrap().size, 4);
        assert_eq!(p.craft[0].as_ref().unwrap().size, 1);
        c.slot_click(&mut p, 0, 0, 4);
        assert_eq!(p.thrown.iter().map(|s| s.size).collect::<Vec<_>>(), [4]);
        assert!(p.craft[0].is_none() && p.craft_result.is_none());
    }

    #[test]
    fn grid_changes_recompute_the_result() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.main[9] = Some(stack("planks", 4));
        // Drag-spread four planks over the grid: a crafting table.
        p.inventory.cursor = p.inventory.main[9].take();
        c.slot_click(&mut p, -999, crate::gui::container::drag_button(0, 0), 5);
        for slot in 1..=4 {
            c.slot_click(&mut p, slot, crate::gui::container::drag_button(1, 0), 5);
        }
        c.slot_click(&mut p, -999, crate::gui::container::drag_button(2, 0), 5);
        assert_eq!(p.craft_result.as_ref().unwrap().item.name, "crafting_table");
        // Shift-clicking one out leaves three planks: no recipe.
        c.slot_click(&mut p, 3, 0, 1);
        assert!(p.craft_result.is_none());
        // Picking one up leaves two side by side: a pressure plate.
        c.slot_click(&mut p, 4, 0, 0);
        assert_eq!(
            p.craft_result.as_ref().unwrap().item.name,
            "wooden_pressure_plate"
        );
    }

    #[test]
    fn clicking_outside_and_the_drop_key_throw() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.cursor = Some(stack("dirt", 3));
        c.slot_click(&mut p, -999, 1, 0);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 2);
        c.slot_click(&mut p, -999, 0, 0);
        assert!(p.inventory.cursor.is_none());
        p.inventory.main[0] = Some(stack("sand", 5));
        c.slot_click(&mut p, 36, 0, 4);
        c.slot_click(&mut p, 36, 1, 4);
        assert!(p.inventory.main[0].is_none(), "Ctrl drops the rest");
        let sizes: Vec<_> = p.thrown.iter().map(|s| s.size).collect();
        assert_eq!(sizes, [1, 2, 1, 4]);
    }

    #[test]
    fn pick_block_clones_only_in_creative() {
        let mut c = ContainerPlayer::new();
        let mut p = survival();
        p.inventory.main[0] = Some(stack("stone", 1));
        c.slot_click(&mut p, 36, 2, 3);
        assert!(p.inventory.cursor.is_none());
        let mut p = PlayerState::new(GameType::Creative);
        p.inventory.main[0] = Some(stack("stone", 1));
        c.slot_click(&mut p, 36, 2, 3);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 64);
    }

    /// A screen whose window starts at (0, 0).
    fn screen() -> GuiInventory {
        let mut g = GuiInventory::new();
        g.view.width = X_SIZE;
        g.view.height = Y_SIZE;
        g
    }

    fn keys(now: i64, shift: bool) -> Keys {
        Keys {
            shift,
            ctrl: false,
            now,
            pick: -98,
            drop: 16,
            inventory: 18,
            hotbar: [2, 3, 4, 5, 6, 7, 8, 9, 10],
        }
    }

    fn clicks(p: &PlayerState) -> Vec<(i16, u8, u8)> {
        p.container_actions
            .iter()
            .filter_map(|a| match a {
                ContainerAction::Click {
                    slot, button, mode, ..
                } => Some((*slot, *button, *mode)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn mouse_input_reports_window_clicks() {
        let mut g = screen();
        let mut p = survival();
        let mut input = ContainerInput::default();
        p.inventory.main[9] = Some(stack("dirt", 10));
        // Slot 9 is at (8, 84), slots 10 and 11 beside it.
        input.mouse_clicked(&mut g, &mut p, &keys(0, false), 9, 85, 0);
        input.mouse_released(&mut g, &mut p, &keys(50, false), 9, 85, 0);
        assert_eq!(clicks(&p), [(9, 0, 0)], "the press is the click");
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 10);
        // A drag over two empty slots spreads the cursor stack.
        input.mouse_clicked(&mut g, &mut p, &keys(1000, false), 27, 85, 0);
        input.mouse_moved(&g, &p, 27, 85);
        input.mouse_moved(&g, &p, 45, 85);
        input.mouse_released(&mut g, &mut p, &keys(1100, false), 45, 85, 0);
        assert_eq!(
            clicks(&p)[1..],
            [(-999, 0, 5), (10, 1, 5), (11, 1, 5), (-999, 2, 5)]
        );
        assert_eq!(p.inventory.main[10].as_ref().unwrap().size, 5);
        assert!(p.inventory.cursor.is_none());
        // Outside the window with an empty cursor: a drop click on −999.
        input.mouse_clicked(&mut g, &mut p, &keys(5000, false), 300, 300, 0);
        assert_eq!(*clicks(&p).last().unwrap(), (-999, 0, 4));
    }

    #[test]
    fn double_click_reports_mode_six() {
        let mut g = screen();
        let mut p = survival();
        let mut input = ContainerInput::default();
        p.inventory.main[9] = Some(stack("stick", 5));
        p.inventory.main[20] = Some(stack("stick", 7));
        input.mouse_clicked(&mut g, &mut p, &keys(0, false), 9, 85, 0);
        input.mouse_released(&mut g, &mut p, &keys(40, false), 9, 85, 0);
        input.mouse_clicked(&mut g, &mut p, &keys(120, false), 9, 85, 0);
        input.mouse_released(&mut g, &mut p, &keys(160, false), 9, 85, 0);
        assert_eq!(clicks(&p), [(9, 0, 0), (9, 0, 6)]);
        assert_eq!(p.inventory.cursor.as_ref().unwrap().size, 12);
    }

    #[test]
    fn number_and_drop_keys_act_on_the_hovered_slot() {
        let mut g = screen();
        let mut p = survival();
        let mut input = ContainerInput::default();
        p.inventory.main[9] = Some(stack("stick", 5));
        input.hover = Some(9);
        input.key_typed(&mut g, &mut p, &keys(0, false), 4);
        assert_eq!(p.inventory.main[2].as_ref().unwrap().size, 5);
        input.hover = Some(38);
        input.key_typed(&mut g, &mut p, &keys(0, false), 16);
        assert_eq!(clicks(&p), [(9, 2, 2), (38, 0, 4)]);
        assert_eq!(p.inventory.main[2].as_ref().unwrap().size, 4);
    }
}
