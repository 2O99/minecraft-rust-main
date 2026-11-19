//! `net.minecraft.entity.player.InventoryPlayer`

use crate::stack::ItemStack;
use mc_nbt::{NbtCompound, NbtList, NbtTag};

/// Slots in the main inventory; the first nine are the hotbar.
pub const MAIN_SIZE: usize = 36;
/// `getHotbarSize`
pub const HOTBAR_SIZE: usize = 9;
/// `getInventoryStackLimit`
pub const STACK_LIMIT: i32 = 64;

/// The player's 36 main slots, 4 armor slots, the selected hotbar slot and
/// the stack held on the cursor (`getItemStack`).
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryPlayer {
    pub main: [Option<ItemStack>; MAIN_SIZE],
    /// Boots (0) to helmet (3), as `armorInventory` is indexed.
    pub armor: [Option<ItemStack>; 4],
    /// `currentItem`, 0–8.
    pub current: usize,
    /// The stack the mouse carries in a container screen.
    pub cursor: Option<ItemStack>,
    /// `inventoryChanged`
    pub changed: bool,
}

impl Default for InventoryPlayer {
    fn default() -> Self {
        InventoryPlayer {
            main: std::array::from_fn(|_| None),
            armor: Default::default(),
            current: 0,
            cursor: None,
            changed: false,
        }
    }
}

impl InventoryPlayer {
    pub fn new() -> Self {
        Self::default()
    }

    /// `getCurrentItem`
    pub fn current_item(&self) -> Option<&ItemStack> {
        self.main.get(self.current).and_then(Option::as_ref)
    }

    /// `changeCurrentItem`: the mouse wheel moves the selection by one,
    /// wrapping around the hotbar (a positive delta moves left).
    pub fn change_current_item(&mut self, delta: i32) {
        let d = delta.signum();
        let mut c = self.current as i32 - d;
        while c < 0 {
            c += HOTBAR_SIZE as i32;
        }
        while c >= HOTBAR_SIZE as i32 {
            c -= HOTBAR_SIZE as i32;
        }
        self.current = c as usize;
    }

    /// `getFirstEmptyStack`
    pub fn first_empty(&self) -> Option<usize> {
        self.main.iter().position(Option::is_none)
    }

    /// `storeItemStack`: a slot that can take more of `stack`.
    fn store_slot(&self, stack: &ItemStack) -> Option<usize> {
        self.main.iter().position(|s| {
            s.as_ref().is_some_and(|s| {
                s.item.id == stack.item.id
                    && s.is_stackable()
                    && s.size < s.max_stack()
                    && s.size < STACK_LIMIT
                    && (!s.has_subtypes() || s.damage == stack.damage)
                    && s.tags_equal(stack)
            })
        })
    }

    /// `storePartialItemStack`: what is left of `stack` after one slot.
    fn store_partial(&mut self, stack: &ItemStack) -> i32 {
        let size = stack.size;
        if stack.max_stack() == 1 {
            let Some(slot) = self.first_empty() else {
                return size;
            };
            self.main[slot] = Some(stack.clone());
            return 0;
        }
        let Some(slot) = self.store_slot(stack).or_else(|| self.first_empty()) else {
            return size;
        };
        let target = self.main[slot].get_or_insert_with(|| {
            let mut s = ItemStack::new(stack.item, 0, stack.damage);
            s.tag = stack.tag.clone();
            s
        });
        let mut n = size;
        if n > target.max_stack() - target.size {
            n = target.max_stack() - target.size;
        }
        if n > STACK_LIMIT - target.size {
            n = STACK_LIMIT - target.size;
        }
        if n == 0 {
            return size;
        }
        target.size += n;
        target.animations_to_go = 5;
        size - n
    }

    /// `addItemStackToInventory`: moves what fits out of `stack` (whose
    /// size drops accordingly). Creative players absorb everything.
    pub fn add_item_stack(&mut self, stack: &mut ItemStack, creative: bool) -> bool {
        if stack.size == 0 {
            return false;
        }
        if stack.is_damaged() {
            if let Some(slot) = self.first_empty() {
                let mut s = stack.clone();
                s.animations_to_go = 5;
                self.main[slot] = Some(s);
                stack.size = 0;
                return true;
            }
            if creative {
                stack.size = 0;
                return true;
            }
            return false;
        }
        let mut before;
        loop {
            before = stack.size;
            stack.size = self.store_partial(stack);
            if !(stack.size > 0 && stack.size < before) {
                break;
            }
        }
        if stack.size == before && creative {
            stack.size = 0;
            return true;
        }
        stack.size < before
    }

    /// `getSizeInventory`: 36 main + 4 armor.
    pub fn size(&self) -> usize {
        MAIN_SIZE + 4
    }

    /// `getStackInSlot` (main slots 0–35, armor 36–39).
    pub fn slot(&self, i: usize) -> Option<&ItemStack> {
        if i < MAIN_SIZE {
            self.main[i].as_ref()
        } else {
            self.armor.get(i - MAIN_SIZE).and_then(Option::as_ref)
        }
    }

    pub fn slot_mut(&mut self, i: usize) -> &mut Option<ItemStack> {
        if i < MAIN_SIZE {
            &mut self.main[i]
        } else {
            &mut self.armor[i - MAIN_SIZE]
        }
    }

    /// `decrStackSize`
    pub fn decr_stack_size(&mut self, i: usize, n: i32) -> Option<ItemStack> {
        let slot = self.slot_mut(i);
        let s = slot.as_mut()?;
        if s.size <= n {
            return slot.take();
        }
        let mut out = s.clone();
        out.size = n;
        s.size -= n;
        if s.size == 0 {
            *slot = None;
        }
        Some(out)
    }

    /// `func_146029_c` / `func_146024_c`: the main slot holding an item
    /// (of a given damage value when `damage` is set).
    fn find_item(&self, item: u16, damage: Option<i32>) -> Option<usize> {
        self.main.iter().position(|s| {
            s.as_ref()
                .is_some_and(|s| s.item.id == item && damage.is_none_or(|d| s.damage == d))
        })
    }

    /// `func_146030_a(item, damage, hasSubtypes, creative)`: the pick-block
    /// key. Selects the hotbar slot holding the item; in creative mode an
    /// item that is not on the hotbar is put into the hand.
    pub fn pick_item(
        &mut self,
        item: &'static crate::ItemDef,
        damage: i32,
        has_subtypes: bool,
        creative: bool,
    ) {
        let held = self.current_item().cloned();
        let found = self.find_item(item.id, has_subtypes.then_some(damage));
        match found {
            Some(slot) if slot < HOTBAR_SIZE => self.current = slot,
            _ if creative => {
                if let Some(empty) = self.first_empty().filter(|&s| s < HOTBAR_SIZE) {
                    self.current = empty;
                }
                // func_70439_a
                if let Some(held) = held {
                    // An enchantable tool in hand is never replaced.
                    let enchantable = held.max_stack() == 1 && held.item.is_damageable();
                    if enchantable
                        && self.find_item(held.item.id, Some(held.damage)) == Some(self.current)
                    {
                        return;
                    }
                }
                match self.find_item(item.id, Some(damage)) {
                    Some(slot) => {
                        let size = self.main[slot].as_ref().map_or(1, |s| s.size);
                        self.main[slot] = self.main[self.current].take();
                        self.main[self.current] = Some(ItemStack::new(item, size, damage));
                    }
                    None => self.main[self.current] = Some(ItemStack::new(item, 1, damage)),
                }
            }
            _ => {}
        }
    }

    /// `dropAllItems`: empties the inventory, returning what it held.
    pub fn take_all_items(&mut self) -> Vec<ItemStack> {
        self.main
            .iter_mut()
            .chain(self.armor.iter_mut())
            .filter_map(Option::take)
            .collect()
    }

    /// `getTotalArmorValue`
    pub fn total_armor_value(&self) -> i32 {
        self.armor
            .iter()
            .flatten()
            .filter_map(|s| s.item.armor)
            .map(|(_, v)| v as i32)
            .sum()
    }

    /// `decrementAnimations` (the pick-up bob only).
    pub fn decrement_animations(&mut self) {
        for s in self.main.iter_mut().flatten() {
            if s.animations_to_go > 0 {
                s.animations_to_go -= 1;
            }
        }
    }

    /// `writeToNBT`: main slots as `Slot` 0–35, armor as 100–103.
    pub fn write_nbt(&self) -> NbtList {
        let mut list = NbtList::new();
        let slots = self
            .main
            .iter()
            .enumerate()
            .chain(self.armor.iter().enumerate().map(|(i, s)| (i + 100, s)));
        for (slot, s) in slots {
            if let Some(s) = s {
                let mut c = NbtCompound::new();
                c.put_byte("Slot", slot as u8 as i8);
                s.write_nbt(&mut c);
                let _ = list.push_compound(c);
            }
        }
        list
    }

    /// `readFromNBT`: stacks of unknown items are dropped, as vanilla's
    /// `loadItemStackFromNBT` returns null for them.
    pub fn read_nbt(&mut self, list: &NbtList) {
        self.main = std::array::from_fn(|_| None);
        self.armor = Default::default();
        for t in list.iter() {
            let NbtTag::Compound(c) = t else { continue };
            let slot = c.get_byte("Slot").unwrap_or(0) as u8 as usize;
            let Some(s) = ItemStack::from_nbt(c) else {
                continue;
            };
            if slot < MAIN_SIZE {
                self.main[slot] = Some(s);
            } else if (100..104).contains(&slot) {
                self.armor[slot - 100] = Some(s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_by_name;

    fn stack(name: &str, n: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), n, 0)
    }

    #[test]
    fn adding_fills_existing_stacks_then_empty_slots() {
        let mut inv = InventoryPlayer::new();
        inv.main[3] = Some(stack("cobblestone", 60));
        let mut s = stack("cobblestone", 10);
        assert!(inv.add_item_stack(&mut s, false));
        assert_eq!(s.size, 0);
        assert_eq!(inv.main[3].as_ref().unwrap().size, 64);
        assert_eq!(inv.main[0].as_ref().unwrap().size, 6);
        assert_eq!(inv.main[0].as_ref().unwrap().animations_to_go, 5);
    }

    #[test]
    fn unstackables_take_one_slot_each_and_a_full_inventory_refuses() {
        let mut inv = InventoryPlayer::new();
        for i in 0..MAIN_SIZE {
            inv.main[i] = Some(stack("dirt", 64));
        }
        let mut s = stack("iron_sword", 1);
        assert!(!inv.add_item_stack(&mut s, false));
        assert_eq!(s.size, 1);
        assert!(inv.add_item_stack(&mut s, true), "creative swallows it");
        assert_eq!(s.size, 0);
        inv.main[5] = None;
        let mut s = stack("iron_sword", 1);
        assert!(inv.add_item_stack(&mut s, false));
        assert_eq!(inv.main[5].as_ref().unwrap().item.name, "iron_sword");
    }

    #[test]
    fn scrolling_wraps_around_the_hotbar() {
        let mut inv = InventoryPlayer::new();
        inv.change_current_item(1);
        assert_eq!(inv.current, 8);
        inv.change_current_item(-5);
        assert_eq!(inv.current, 0);
    }

    #[test]
    fn nbt_round_trip_with_armor() {
        let mut inv = InventoryPlayer::new();
        inv.main[0] = Some(stack("stone", 12));
        inv.main[35] = Some(stack("apple", 3));
        inv.armor[3] = Some(stack("diamond_helmet", 1));
        inv.armor[2] = Some(stack("iron_chestplate", 1));
        let list = inv.write_nbt();
        let mut back = InventoryPlayer::new();
        back.read_nbt(&list);
        assert_eq!(back.main, inv.main);
        assert_eq!(back.armor, inv.armor);
        assert_eq!(back.total_armor_value(), 3 + 6);
    }

    #[test]
    fn splitting_a_stack() {
        let mut inv = InventoryPlayer::new();
        inv.main[2] = Some(stack("stone", 10));
        let half = inv.decr_stack_size(2, 4).unwrap();
        assert_eq!((half.size, inv.main[2].as_ref().unwrap().size), (4, 6));
        assert_eq!(inv.decr_stack_size(2, 6).unwrap().size, 6);
        assert!(inv.main[2].is_none());
    }
}
