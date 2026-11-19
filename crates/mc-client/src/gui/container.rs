//! `GuiContainer`'s mouse and key handling, shared by the container
//! screens. Every click becomes a `handleMouseClick(slot, slotId, button,
//! mode)` call, the unit `PlayerControllerMP.windowClick` (or the creative
//! screen) reports to a server: mode 0 click, 1 shift-click, 2 number key,
//! 3 pick-block, 4 drop, 5 the three stages of a drag-spread, 6 a
//! double-click collecting into the cursor stack.

use super::Ctx;
use crate::player::PlayerState;
use mc_item::ItemStack;

/// `ItemStack.areItemStacksEqual`: count, item, damage and tag.
pub fn stacks_equal(a: Option<&ItemStack>, b: Option<&ItemStack>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.size == b.size && a.item.id == b.item.id && a.damage == b.damage && a.tags_equal(b)
        }
        _ => false,
    }
}

/// `Container.func_94527_a(slot, stack, true)`: the slot is empty or
/// holds the same item (whatever its count).
pub fn can_add_to_slot(slot: Option<&ItemStack>, held: &ItemStack) -> bool {
    match slot {
        None => true,
        Some(s) => held.is_item_equal(s) && held.tags_equal(s) && s.size <= held.max_stack(),
    }
}

/// `Container.func_94525_a`: the count a slot holding `have` ends with
/// when `held` items are spread over `count` slots, evenly (`mode` 0) or
/// one each (1). Not yet capped to the stack or slot limit.
pub fn spread_size(count: usize, mode: u32, held: i32, have: i32) -> i32 {
    let share = match mode {
        0 => (held as f32 / count.max(1) as f32).floor() as i32,
        1 => 1,
        _ => held,
    };
    share + have
}

/// `Container.func_94534_d`: the button of a drag stage.
pub fn drag_button(stage: u32, mode: u32) -> u32 {
    (stage & 3) | ((mode & 3) << 2)
}

/// The key codes `GuiContainer` checks (`GameSettings` bindings) and the
/// modifier state of the moment.
#[derive(Debug, Clone, Copy)]
pub struct Keys {
    pub shift: bool,
    pub ctrl: bool,
    /// `Minecraft.getSystemTime`
    pub now: i64,
    pub pick: i32,
    pub drop: i32,
    pub inventory: i32,
    pub hotbar: [i32; 9],
}

impl Keys {
    pub fn of(ctx: &Ctx) -> Keys {
        let code = |desc: &str| {
            crate::keys::KEY_BINDINGS
                .iter()
                .find(|k| k.description == desc)
                .map_or(i32::MIN, |k| k.code(ctx.settings))
        };
        Keys {
            shift: ctx.shift,
            ctrl: ctx.ctrl,
            now: ctx.now,
            pick: code("key.pickItem"),
            drop: code("key.drop"),
            inventory: code("key.inventory"),
            hotbar: std::array::from_fn(|i| code(&format!("key.hotbar.{}", i + 1))),
        }
    }
}

/// The container a screen shows, as `GuiContainer` sees it. Slots are
/// numbered as the Java container numbers them (`Slot.slotNumber`).
pub trait ContainerView {
    fn slot_count(&self) -> usize;
    /// `getSlotAtPosition`
    fn slot_at(&self, mx: i32, my: i32) -> Option<usize>;
    /// Outside the window: vanilla's slot −999.
    fn outside(&self, mx: i32, my: i32) -> bool;
    fn slot_stack<'a>(&'a self, p: &'a PlayerState, i: usize) -> Option<&'a ItemStack>;
    /// `Slot.isItemValid`
    fn is_item_valid(&self, i: usize, held: &ItemStack) -> bool;
    /// `Container.canDragIntoSlot`
    fn can_drag_into_slot(&self, i: usize) -> bool;
    /// `Slot.getSlotStackLimit`
    fn slot_limit(&self, i: usize) -> i32;
    /// `Container.func_94530_a(null, slot)`: a double-click here collects.
    fn can_merge_slot(&self, i: usize) -> bool;
    /// `a.inventory == b.inventory`
    fn same_inventory(&self, a: usize, b: usize) -> bool;
    /// `handleMouseClick`: `slot` is the slot object (`None` for −999 or a
    /// click between slots), `slot_id` the number sent.
    fn handle_mouse_click(
        &mut self,
        p: &mut PlayerState,
        slot: Option<usize>,
        slot_id: i16,
        button: u32,
        mode: u8,
    );
}

/// How `func_146977_a` draws a slot while a drag is under way.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotLook {
    /// The slot's own stack.
    Normal,
    /// Nothing: the only slot of a drag.
    Hidden,
    /// The count the drag would leave there, over a white square, with the
    /// capped count in yellow.
    Preview(ItemStack, Option<String>),
}

/// `GuiContainer`'s input state.
#[derive(Debug, Clone, Default)]
pub struct ContainerInput {
    /// `field_147007_t` / `field_146988_G`: a drag with the cursor stack
    /// under way, started with this button.
    pub dragging: Option<u32>,
    /// `field_146987_F`: 0 spreads evenly, 1 one item each.
    drag_mode: u32,
    /// `field_147008_s`
    pub drag_slots: Vec<usize>,
    /// `field_146995_H`: the press was the click; its release does nothing.
    ignore_release: bool,
    /// `field_146993_M`
    double_click: bool,
    /// `field_146998_K` / `field_146997_J` / `field_146992_L`: the last
    /// press, for double-clicks.
    last_slot: Option<usize>,
    last_click: i64,
    last_button: u32,
    /// `field_146994_N`: the stack under the last shift-click.
    shift_stack: Option<ItemStack>,
    /// `field_146996_I`: what the cursor keeps after the drag.
    pub remaining: i32,
    /// `field_147006_u` (`theSlot`): the slot under the pointer at the
    /// last frame.
    pub hover: Option<usize>,
    /// Where the pointer was (display pixels) at the last press or frame:
    /// `mouseClickMove` only comes with motion.
    last_mouse: (f32, f32),
}

fn slot_id_at<V: ContainerView>(v: &V, mx: i32, my: i32) -> (Option<usize>, i16) {
    let slot = v.slot_at(mx, my);
    let id = if v.outside(mx, my) {
        -999
    } else {
        slot.map_or(-1, |i| i as i16)
    };
    (slot, id)
}

impl ContainerInput {
    /// `mouseClicked`
    pub fn mouse_clicked<V: ContainerView>(
        &mut self,
        v: &mut V,
        p: &mut PlayerState,
        k: &Keys,
        mx: i32,
        my: i32,
        button: u32,
    ) {
        // func_146983_a(button - 100): a hotbar key bound to this button.
        self.hotbar_keys(v, p, k, button as i32 - 100);
        let pick = button as i32 == k.pick + 100;
        let (slot, id) = slot_id_at(v, mx, my);
        self.double_click =
            self.last_slot == slot && k.now - self.last_click < 250 && self.last_button == button;
        self.ignore_release = false;
        if (button <= 1 || pick) && id != -1 && self.dragging.is_none() {
            if p.inventory.cursor.is_none() {
                if pick {
                    v.handle_mouse_click(p, slot, id, button, 3);
                } else {
                    let shift = id != -999 && k.shift;
                    let mode = if shift {
                        self.shift_stack = slot.and_then(|i| v.slot_stack(p, i).cloned());
                        1
                    } else if id == -999 {
                        4
                    } else {
                        0
                    };
                    v.handle_mouse_click(p, slot, id, button, mode);
                }
                self.ignore_release = true;
            } else {
                self.dragging = Some(button);
                self.drag_slots.clear();
                if button <= 1 {
                    self.drag_mode = button;
                }
            }
        }
        self.last_slot = slot;
        self.last_click = k.now;
        self.last_button = button;
    }

    /// Notes the pointer's position at a press (display pixels).
    pub fn pressed_at(&mut self, raw: (f32, f32)) {
        self.last_mouse = raw;
    }

    /// A frame's pointer: `mouseClickMove` if it moved since the last
    /// frame or press (`GuiScreen.handleMouseInput` calls it for motion
    /// events only, so a click held still is no drag).
    pub fn frame_mouse<V: ContainerView>(
        &mut self,
        v: &V,
        p: &PlayerState,
        raw: (f32, f32),
        mx: i32,
        my: i32,
    ) {
        if raw != self.last_mouse {
            self.last_mouse = raw;
            self.mouse_moved(v, p, mx, my);
        }
    }

    /// `mouseClickMove`: a drag takes in the slots it crosses while the
    /// cursor stack has items for them.
    pub fn mouse_moved<V: ContainerView>(&mut self, v: &V, p: &PlayerState, mx: i32, my: i32) {
        if self.dragging.is_none() {
            return;
        }
        let (Some(i), Some(held)) = (v.slot_at(mx, my), p.inventory.cursor.as_ref()) else {
            return;
        };
        if held.size as usize > self.drag_slots.len()
            && can_add_to_slot(v.slot_stack(p, i), held)
            && v.is_item_valid(i, held)
            && v.can_drag_into_slot(i)
        {
            if !self.drag_slots.contains(&i) {
                self.drag_slots.push(i);
            }
            self.update_remaining(v, p);
        }
    }

    /// `mouseMovedOrUp` for a released button.
    pub fn mouse_released<V: ContainerView>(
        &mut self,
        v: &mut V,
        p: &mut PlayerState,
        k: &Keys,
        mx: i32,
        my: i32,
        button: u32,
    ) {
        let (slot, id) = slot_id_at(v, mx, my);
        let collect = slot.filter(|&i| button == 0 && v.can_merge_slot(i));
        if let (true, Some(s)) = (self.double_click, collect) {
            if k.shift {
                // Shift-double-click: every stack like the one first
                // shift-clicked moves, from the same inventory.
                if let Some(first) = self.shift_stack.clone() {
                    for j in 0..v.slot_count() {
                        let like = v
                            .slot_stack(p, j)
                            .is_some_and(|st| can_add_to_slot(Some(st), &first));
                        if like && v.same_inventory(j, s) {
                            v.handle_mouse_click(p, Some(j), j as i16, button, 1);
                        }
                    }
                }
            } else {
                v.handle_mouse_click(p, slot, id, button, 6);
            }
            self.double_click = false;
            self.last_click = 0;
        } else {
            if self.dragging.is_some_and(|b| b != button) {
                self.dragging = None;
                self.drag_slots.clear();
                self.ignore_release = true;
                return;
            }
            if self.ignore_release {
                self.ignore_release = false;
                return;
            }
            if self.dragging.is_some() && !self.drag_slots.is_empty() {
                let m = self.drag_mode;
                v.handle_mouse_click(p, None, -999, drag_button(0, m), 5);
                for j in self.drag_slots.clone() {
                    v.handle_mouse_click(p, Some(j), j as i16, drag_button(1, m), 5);
                }
                v.handle_mouse_click(p, None, -999, drag_button(2, m), 5);
            } else if p.inventory.cursor.is_some() {
                if button as i32 == k.pick + 100 {
                    v.handle_mouse_click(p, slot, id, button, 3);
                } else {
                    let shift = id != -999 && k.shift;
                    if shift {
                        self.shift_stack = slot.and_then(|i| v.slot_stack(p, i).cloned());
                    }
                    v.handle_mouse_click(p, slot, id, button, if shift { 1 } else { 0 });
                }
            }
        }
        if p.inventory.cursor.is_none() {
            self.last_click = 0;
        }
        self.dragging = None;
    }

    /// `keyTyped` after the closing keys: the number keys swap the slot
    /// under the pointer with the hotbar, the pick-block key clones it,
    /// the drop key throws one item of it (the whole stack with Ctrl).
    pub fn key_typed<V: ContainerView>(
        &mut self,
        v: &mut V,
        p: &mut PlayerState,
        k: &Keys,
        code: i32,
    ) {
        self.hotbar_keys(v, p, k, code);
        if let Some(i) = self.hover.filter(|&i| v.slot_stack(p, i).is_some()) {
            if code == k.pick {
                v.handle_mouse_click(p, Some(i), i as i16, 0, 3);
            } else if code == k.drop {
                v.handle_mouse_click(p, Some(i), i as i16, if k.ctrl { 1 } else { 0 }, 4);
            }
        }
    }

    /// `func_146983_a` (`checkHotbarKeys`): true if `code` was a hotbar
    /// key acting on the slot under the pointer.
    pub fn hotbar_keys<V: ContainerView>(
        &mut self,
        v: &mut V,
        p: &mut PlayerState,
        k: &Keys,
        code: i32,
    ) -> bool {
        if p.inventory.cursor.is_some() {
            return false;
        }
        let Some(i) = self.hover else {
            return false;
        };
        match k.hotbar.iter().position(|&c| c == code) {
            Some(j) => {
                v.handle_mouse_click(p, Some(i), i as i16, j as u32, 2);
                true
            }
            None => false,
        }
    }

    /// `func_146980_g`: what the cursor would keep after the drag.
    fn update_remaining<V: ContainerView>(&mut self, v: &V, p: &PlayerState) {
        let Some(held) = p.inventory.cursor.as_ref() else {
            return;
        };
        if self.dragging.is_none() {
            return;
        }
        self.remaining = held.size;
        let count = self.drag_slots.len();
        for &i in &self.drag_slots {
            let have = v.slot_stack(p, i).map_or(0, |s| s.size);
            let n = spread_size(count, self.drag_mode, held.size, have)
                .min(held.max_stack())
                .min(v.slot_limit(i));
            self.remaining -= n - have;
        }
    }

    /// `func_146977_a`'s drag preview for slot `i`; a slot the cursor
    /// stack no longer fits leaves the drag.
    pub fn slot_look<V: ContainerView>(&mut self, v: &V, p: &PlayerState, i: usize) -> SlotLook {
        let Some(held) = p.inventory.cursor.as_ref() else {
            return SlotLook::Normal;
        };
        if self.dragging.is_none() || !self.drag_slots.contains(&i) {
            return SlotLook::Normal;
        }
        if self.drag_slots.len() == 1 {
            return SlotLook::Hidden;
        }
        let have = v.slot_stack(p, i);
        if can_add_to_slot(have, held) && v.can_drag_into_slot(i) {
            let mut s = held.clone();
            s.size = spread_size(
                self.drag_slots.len(),
                self.drag_mode,
                held.size,
                have.map_or(0, |s| s.size),
            );
            let mut text = None;
            if s.size > s.max_stack() {
                text = Some(format!("\u{a7}e{}", s.max_stack()));
                s.size = s.max_stack();
            }
            let limit = v.slot_limit(i);
            if s.size > limit {
                text = Some(format!("\u{a7}e{limit}"));
                s.size = limit;
            }
            SlotLook::Preview(s, text)
        } else {
            self.drag_slots.retain(|&j| j != i);
            self.update_remaining(v, p);
            SlotLook::Normal
        }
    }

    /// The cursor stack as `drawScreen` shows it: during a drag over more
    /// than one slot, what it would keep ("0" in yellow when nothing).
    pub fn cursor_look(&self, p: &PlayerState) -> Option<(ItemStack, Option<String>)> {
        let held = p.inventory.cursor.as_ref()?;
        let mut s = held.clone();
        let mut text = None;
        if self.dragging.is_some() && self.drag_slots.len() > 1 {
            s.size = self.remaining;
            if s.size == 0 {
                text = Some("\u{a7}e0".to_string());
            }
        }
        Some((s, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_item::item_by_name;

    #[test]
    fn spread_helpers_match_container() {
        assert_eq!(drag_button(0, 1), 4);
        assert_eq!(drag_button(2, 1), 6);
        assert_eq!(drag_button(1, 0), 1);
        assert_eq!(spread_size(3, 0, 10, 2), 5);
        assert_eq!(spread_size(3, 1, 10, 2), 3);
        let dirt = |n| ItemStack::new(item_by_name("dirt").unwrap(), n, 0);
        assert!(can_add_to_slot(None, &dirt(1)));
        assert!(
            can_add_to_slot(Some(&dirt(64)), &dirt(1)),
            "a full stack still counts"
        );
        let stone = ItemStack::new(item_by_name("stone").unwrap(), 1, 0);
        assert!(!can_add_to_slot(Some(&stone), &dirt(1)));
        assert!(stacks_equal(Some(&dirt(3)), Some(&dirt(3))));
        assert!(!stacks_equal(Some(&dirt(3)), Some(&dirt(4))));
        assert!(!stacks_equal(None, Some(&dirt(4))));
    }
}
