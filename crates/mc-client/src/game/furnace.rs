//! Furnaces on the world a game plays on: `BlockFurnace` and
//! `TileEntityFurnace`.
//!
//! A furnace's tile entity is kept in its chunk the way
//! `TileEntityFurnace.writeToNBT` saves it (`Items` with their `Slot` 0–2,
//! `BurnTime`, `CookTime` and `CustomName`). Once the game has looked at
//! it, it is also a [`Furnace`] in [`Game::furnaces`]: the object vanilla
//! keeps, which also knows how long the fuel burning lasts in all
//! (`currentItemBurnTime`, which is never saved). Every change is written
//! back to the chunk at once, so a save or an unload finds it there.
//!
//! The window a furnace opens copies its slots and progress into
//! [`PlayerState::furnace`](crate::player::PlayerState::furnace): a
//! single-player game writes what the screen did into the furnace before
//! each tick and shows the furnace as it is after it.

use super::chest::{items_nbt, scatter_items};
use super::{Game, UiRequest};
use crate::player::FurnaceWindow;
use mc_core::MathHelper;
use mc_item::ItemStack;
use mc_item::crafting::container_item;
use mc_item::smelting::{item_burn_time, smelting_experience, smelting_result};
use mc_nbt::{NbtCompound, NbtList, NbtTag};
use mc_world::block::{block_by_id, place};

/// `TileEntityFurnace.getSizeInventory`
pub const FURNACE_SIZE: usize = 3;
/// The ticks an item cooks for before it smelts.
const COOK_TIME: i32 = 200;
/// `Blocks.furnace` and `Blocks.lit_furnace`.
const FURNACE: u16 = 61;
const LIT_FURNACE: u16 = 62;

/// `BlockFurnace`: a furnace, burning or not.
pub fn is_furnace(id: u16) -> bool {
    block_by_id(id).is_some_and(|d| d.class == "BlockFurnace")
}

/// `TileEntityFurnace`
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Furnace {
    /// `field_145957_n`: what smelts (0), the fuel (1), the output (2).
    pub items: [Option<ItemStack>; FURNACE_SIZE],
    /// `furnaceBurnTime`: ticks the fuel still burns.
    pub burn_time: i32,
    /// `currentItemBurnTime`: how long that fuel burns in all.
    pub item_burn_time: i32,
    /// `furnaceCookTime`: ticks the item has cooked.
    pub cook_time: i32,
    /// `field_145958_o`: a name of its own (an anvil's or a named stack's).
    pub name: Option<String>,
}

/// What one [`Furnace::update`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FurnaceUpdate {
    /// What the tile entity saves changed.
    pub changed: bool,
    /// `markDirty`: fuel was lit, an item smelted or the furnace went on or
    /// out.
    pub dirty: bool,
    /// `BlockFurnace.func_149931_a`: the furnace started (`true`) or
    /// stopped burning.
    pub lit: Option<bool>,
}

impl Furnace {
    /// `readFromNBT`: the fuel's full burn time is not saved, so it is that
    /// of the fuel now in its slot.
    pub fn read_nbt(te: &NbtCompound) -> Self {
        let mut items: [Option<ItemStack>; FURNACE_SIZE] = Default::default();
        if let Some(list) = te.get_list("Items") {
            for t in list.iter() {
                let NbtTag::Compound(c) = t else { continue };
                let slot = c.get_byte("Slot").unwrap_or(0);
                if (0..FURNACE_SIZE as i8).contains(&slot) {
                    items[slot as usize] = ItemStack::from_nbt(c);
                }
            }
        }
        let item_burn_time = items[1].as_ref().map_or(0, item_burn_time);
        Furnace {
            burn_time: te.get_short("BurnTime").unwrap_or(0) as i32,
            cook_time: te.get_short("CookTime").unwrap_or(0) as i32,
            item_burn_time,
            name: te
                .get_string("CustomName")
                .filter(|n| !n.is_empty())
                .map(str::to_owned),
            items,
        }
    }

    /// `writeToNBT`, past the `TileEntity` part (`id`, `x`, `y`, `z`).
    pub fn write_nbt(&self, te: &mut NbtCompound) {
        te.put_short("BurnTime", self.burn_time as i16);
        te.put_short("CookTime", self.cook_time as i16);
        te.put_list("Items", items_nbt(&self.items));
        if let Some(name) = &self.name {
            te.put_string("CustomName", name);
        }
    }

    /// `func_145950_i` (`isBurning`)
    pub fn is_burning(&self) -> bool {
        self.burn_time > 0
    }

    /// `func_145948_k` (`canSmelt`): something that smelts, and room in the
    /// output for what it makes.
    fn can_smelt(&self) -> bool {
        let Some(result) = self.items[0].as_ref().and_then(smelting_result) else {
            return false;
        };
        match &self.items[2] {
            None => true,
            Some(out) => {
                out.is_item_equal(&result)
                    && ((out.size < 64 && out.size < out.max_stack())
                        || out.size < result.max_stack())
            }
        }
    }

    /// `func_145949_j` (`smeltItem`): one item of the input becomes one of
    /// the output.
    fn smelt_item(&mut self) {
        if !self.can_smelt() {
            return;
        }
        let Some(result) = self.items[0].as_ref().and_then(smelting_result) else {
            return;
        };
        if let Some(out) = self.items[2].as_mut() {
            if out.item.id == result.item.id {
                out.size += 1;
            }
        } else {
            self.items[2] = Some(result);
        }
        if let Some(input) = self.items[0].as_mut() {
            input.size -= 1;
            if input.size <= 0 {
                self.items[0] = None;
            }
        }
    }

    /// `updateEntity` on a server's world: the fuel burns down; while
    /// something can smelt, burnt-out fuel is replaced from the fuel slot
    /// (a lava bucket leaves its bucket) and the item cooks, smelting after
    /// 200 ticks; a furnace that cannot go on loses its progress.
    pub fn update(&mut self) -> FurnaceUpdate {
        let was_burning = self.burn_time > 0;
        let cook_time = self.cook_time;
        let mut dirty = false;
        if self.burn_time > 0 {
            self.burn_time -= 1;
        }
        if self.burn_time != 0 || (self.items[1].is_some() && self.items[0].is_some()) {
            if self.burn_time == 0 && self.can_smelt() {
                self.burn_time = self.items[1].as_ref().map_or(0, item_burn_time);
                self.item_burn_time = self.burn_time;
                if self.burn_time > 0 {
                    dirty = true;
                    if let Some(fuel) = self.items[1].as_mut() {
                        fuel.size -= 1;
                        if fuel.size == 0 {
                            let left = container_item(fuel.item).map(|c| ItemStack::new(c, 1, 0));
                            self.items[1] = left;
                        }
                    }
                }
            }
            if self.is_burning() && self.can_smelt() {
                self.cook_time += 1;
                if self.cook_time == COOK_TIME {
                    self.cook_time = 0;
                    self.smelt_item();
                    dirty = true;
                }
            } else {
                self.cook_time = 0;
            }
        }
        let burning = self.burn_time > 0;
        let lit = (was_burning != burning).then_some(burning);
        dirty |= lit.is_some();
        FurnaceUpdate {
            changed: was_burning || dirty || self.cook_time != cook_time,
            dirty,
            lit,
        }
    }
}

/// The NBT of a new `TileEntityFurnace` as `writeToNBT` saves it.
fn new_furnace_tile_entity(x: i32, y: i32, z: i32) -> NbtCompound {
    let mut t = NbtCompound::new();
    t.put_string("id", "Furnace");
    t.put_int("x", x);
    t.put_int("y", y);
    t.put_int("z", z);
    t.put_short("BurnTime", 0);
    t.put_short("CookTime", 0);
    t.put_list("Items", NbtList::new());
    t
}

/// `EntityXPOrb.getXPSplit`: the largest orb value up to `xp`.
pub fn xp_split(xp: i32) -> i32 {
    const SPLITS: [i32; 10] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3];
    SPLITS.into_iter().find(|&s| xp >= s).unwrap_or(1)
}

impl Game {
    /// `World.getTileEntity` of a furnace: the live tile entity, read from
    /// the chunk (made there first if the chunk has none yet,
    /// `Chunk.func_150806_e`) the first time it is wanted. `None` where no
    /// furnace is.
    pub(super) fn furnace_at(&mut self, x: i32, y: i32, z: i32) -> Option<&mut Furnace> {
        if !is_furnace(self.world.block(x, y, z)) {
            return None;
        }
        if !self.furnaces.contains_key(&(x, y, z)) {
            let chunk = self.world.chunk_mut(x >> 4, z >> 4)?;
            let te = chunk
                .tile_entities
                .entry((x, y, z))
                .or_insert_with(|| new_furnace_tile_entity(x, y, z));
            self.furnaces.insert((x, y, z), Furnace::read_nbt(te));
        }
        self.furnaces.get_mut(&(x, y, z))
    }

    /// Writes a live furnace back into its chunk; with `dirty`
    /// (`TileEntity.markDirty`) the chunk is saved again.
    fn store_furnace(&mut self, (x, y, z): (i32, i32, i32), dirty: bool) {
        let Some(f) = self.furnaces.get(&(x, y, z)) else {
            return;
        };
        let Some(chunk) = self.world.chunk_mut(x >> 4, z >> 4) else {
            return;
        };
        let te = chunk
            .tile_entities
            .entry((x, y, z))
            .or_insert_with(|| new_furnace_tile_entity(x, y, z));
        f.write_nbt(te);
        if dirty {
            chunk.is_modified = true;
        }
    }

    /// `BlockFurnace.onBlockAdded` (`func_149930_e`, flags 2): the furnace
    /// turns its back to the opaque blocks around it. Its tile entity
    /// follows (`Chunk.func_150807_a`).
    pub(super) fn furnace_added(&mut self, x: i32, y: i32, z: i32) {
        let facing = place::furnace_facing(&self.world, x, y, z);
        self.set_metadata_flags(x, y, z, facing, 2);
        if let Some(chunk) = self.world.chunk_mut(x >> 4, z >> 4) {
            chunk
                .tile_entities
                .entry((x, y, z))
                .or_insert_with(|| new_furnace_tile_entity(x, y, z));
        }
    }

    /// `BlockFurnace.onBlockPlacedBy` for a stack with a display name: the
    /// furnace takes it (`func_145951_a`).
    pub(super) fn name_furnace(&mut self, x: i32, y: i32, z: i32, name: &str) {
        if let Some(f) = self.furnace_at(x, y, z) {
            f.name = Some(name.to_owned());
            self.store_furnace((x, y, z), false);
        }
    }

    /// The stacks `BlockFurnace.breakBlock` scatters when the furnace at a
    /// position gives way to the block `id`, taken before the change
    /// removes its tile entity (`BlockContainer.breakBlock`). While a
    /// furnace only goes on or out (`field_149934_M`) nothing spills and it
    /// keeps its tile entity. An open window's stacks are put back into the
    /// furnace first; the window is left empty, as vanilla's scattering uses
    /// its stacks up, until it closes on the next tick. (The comparators
    /// that would hear of it, `func_147453_f`, are not ported.)
    pub(super) fn furnace_spill(&mut self, x: i32, y: i32, z: i32, id: u16) -> Vec<ItemStack> {
        let old = self.world.block(x, y, z);
        if old == id || !is_furnace(old) || self.furnace_switching {
            return Vec::new();
        }
        self.sync_open_furnace();
        if let Some(w) = self.player.furnace.as_mut()
            && w.pos == Some((x, y, z))
        {
            w.items = Default::default();
        }
        let furnace = match self.furnaces.remove(&(x, y, z)) {
            Some(f) => Some(f),
            None => self
                .world
                .chunk(x >> 4, z >> 4)
                .and_then(|c| c.tile_entities.get(&(x, y, z)))
                .map(Furnace::read_nbt),
        };
        furnace.map_or_else(Vec::new, |f| f.items.into_iter().flatten().collect())
    }

    /// `BlockFurnace.breakBlock`'s scattering, with the block's own
    /// `Random` (`field_149933_a`).
    pub(super) fn scatter_furnace_items(&mut self, x: i32, y: i32, z: i32, stacks: Vec<ItemStack>) {
        let items = scatter_items(&mut self.furnace_rand, x, y, z, stacks);
        self.items.extend(items);
    }

    /// `BlockFurnace.func_149931_a`: a furnace that starts or stops burning
    /// is set again as `lit_furnace` or `furnace` (flags 3: it lights up or
    /// goes dark, and the neighbours hear of it), then put back as it faced
    /// (flags 2) with the tile entity it had.
    fn set_furnace_lit(&mut self, lit: bool, x: i32, y: i32, z: i32) {
        let meta = self.world.metadata(x, y, z);
        let saved = self
            .world
            .chunk(x >> 4, z >> 4)
            .and_then(|c| c.tile_entities.get(&(x, y, z)))
            .cloned();
        self.furnace_switching = true;
        self.set_block(x, y, z, if lit { LIT_FURNACE } else { FURNACE }, 0);
        self.furnace_switching = false;
        self.set_metadata_flags(x, y, z, meta, 2);
        // var6.validate(); setTileEntity(x, y, z, var6)
        if let (Some(te), Some(chunk)) = (saved, self.world.chunk_mut(x >> 4, z >> 4)) {
            chunk.tile_entities.insert((x, y, z), te);
        }
        self.store_furnace((x, y, z), true);
    }

    /// `TileEntityFurnace.updateEntity` for every furnace with a tile
    /// entity in the loaded chunks, in the order of their positions (the
    /// tile entities after the entities, `World.updateEntities`). The live
    /// furnaces whose tile entity went (with the block or the chunk) are
    /// forgotten, and the open window shows its furnace as it is now.
    pub(super) fn tick_furnaces(&mut self) {
        let mut found = Vec::new();
        for (cx, cz) in self.world.positions() {
            let Some(c) = self.world.chunk(cx, cz) else {
                continue;
            };
            for (&pos, te) in &c.tile_entities {
                if te.get_string("id") == Some("Furnace") {
                    found.push(pos);
                }
            }
        }
        found.sort_unstable();
        self.furnaces
            .retain(|pos, _| found.binary_search(pos).is_ok());
        for pos @ (x, y, z) in found {
            let Some(f) = self.furnace_at(x, y, z) else {
                continue;
            };
            let u = f.update();
            if u.changed {
                self.store_furnace(pos, u.dirty);
            }
            if let Some(lit) = u.lit {
                self.set_furnace_lit(lit, x, y, z);
            }
        }
        self.refresh_furnace_window();
    }

    /// The open furnace window as its furnace is now
    /// (`ContainerFurnace.detectAndSendChanges` and the progress bars).
    fn refresh_furnace_window(&mut self) {
        let Some(w) = self.player.furnace.as_mut() else {
            return;
        };
        let Some(f) = w.pos.and_then(|p| self.furnaces.get(&p)) else {
            return;
        };
        w.items = f.items.clone();
        w.cook_time = f.cook_time;
        w.burn_time = f.burn_time;
        w.item_burn_time = f.item_burn_time;
    }

    /// `EntityPlayerMP.func_146101_a` (`displayGUIFurnace`): the next window
    /// id (`getNextWindowId`), then the window (`S2D` → `GuiFurnace`, `S30`
    /// and the progress bars) over the furnace at `x, y, z`.
    pub(super) fn display_gui_furnace(&mut self, x: i32, y: i32, z: i32) {
        let Some(f) = self.furnace_at(x, y, z).cloned() else {
            return;
        };
        self.current_window_id = self.current_window_id % 100 + 1;
        let window_id = self.current_window_id;
        self.player.furnace = Some(FurnaceWindow {
            window_id,
            title: f
                .name
                .clone()
                .unwrap_or_else(|| "container.furnace".to_owned()),
            custom_title: f.name.is_some(),
            items: f.items,
            cook_time: f.cook_time,
            burn_time: f.burn_time,
            item_burn_time: f.item_burn_time,
            taken: 0,
            pos: Some((x, y, z)),
        });
        self.ui.push(UiRequest::OpenFurnace(window_id));
    }

    /// A single-player game's furnace window into its furnace: the slots of
    /// `ContainerFurnace` are the tile entity's own in vanilla, and a slot
    /// that changed marks it dirty (`Slot.onSlotChanged`).
    pub(super) fn sync_open_furnace(&mut self) {
        if self.is_remote() {
            return;
        }
        let Some(w) = self.player.furnace.as_ref() else {
            return;
        };
        let Some((x, y, z)) = w.pos else {
            return;
        };
        let items = w.items.clone();
        let Some(f) = self.furnace_at(x, y, z) else {
            return;
        };
        if f.items != items {
            f.items = items;
            self.store_furnace((x, y, z), true);
        }
    }

    /// `ContainerFurnace.onContainerClosed` after the screen of window
    /// `window_id` closed (`C0D`): its stacks stay in the furnace.
    pub(super) fn close_furnace(&mut self, window_id: u8) {
        if self
            .player
            .furnace
            .as_ref()
            .is_some_and(|f| f.window_id == window_id)
        {
            self.sync_open_furnace();
            self.player.furnace = None;
        }
    }

    /// `ContainerFurnace.canInteractWith` → `isUseableByPlayer`: the
    /// furnace's tile entity still there and the player's feet within 8
    /// blocks of its centre.
    pub(super) fn can_use_furnace_window(&self, w: &FurnaceWindow) -> bool {
        let Some((x, y, z)) = w.pos else {
            return true;
        };
        let there = is_furnace(self.world.block(x, y, z))
            && self
                .world
                .chunk(x >> 4, z >> 4)
                .is_some_and(|c| c.tile_entities.contains_key(&(x, y, z)));
        let e = &self.entity.e;
        let (dx, dy, dz) = (
            e.pos_x - (x as f64 + 0.5),
            e.pos_y - e.y_offset as f64 - (y as f64 + 0.5),
            e.pos_z - (z as f64 + 0.5),
        );
        there && dx * dx + dy * dy + dz * dz <= 64.0
    }

    /// `SlotFurnace.onCrafting` on a server's world: `n` items of a
    /// furnace's output are worth `n` times their recipe's experience,
    /// whose fraction is paid on a `Math.random` roll, in orbs
    /// (`EntityXPOrb.getXPSplit`).
    pub(super) fn pay_smelting_xp(&mut self, stack: &ItemStack, n: i32) {
        let xp = smelting_experience(stack);
        let mut total = n;
        if xp == 0.0 {
            total = 0;
        } else if xp < 1.0 {
            let worth = n as f32 * xp;
            let mut paid = MathHelper::floor_float(worth);
            if paid < MathHelper::ceiling_float_int(worth)
                && (self.math_random.next_double() as f32) < worth - paid as f32
            {
                paid += 1;
            }
            total = paid;
        }
        self.add_experience_orbs(total);
    }

    /// Experience spawned as orbs (`EntityXPOrb.getXPSplit` parts). Orbs are
    /// not ported: each is credited as the player would collect it
    /// (`addExperience` per orb).
    pub(super) fn add_experience_orbs(&mut self, mut xp: i32) {
        while xp > 0 {
            let orb = xp_split(xp);
            xp -= orb;
            self.add_experience(orb);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{GameType, PlayerState};
    use crate::world_view::ClientWorld;
    use mc_item::item_by_name;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    /// A survival game on stone up to y = 63, the player at (8.5, 64, 8.5).
    fn game() -> Game {
        let mut world = ClientWorld::new();
        for cx in -1..=1 {
            for cz in -1..=1 {
                let mut c = Chunk::new(cx, cz, true);
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 60..64 {
                            c.set_block(x, y, z, 1, 0, &VanillaBlocks);
                        }
                    }
                }
                c.generate_skylight_map(&VanillaBlocks);
                world.insert(c);
            }
        }
        let player = PlayerState::new(GameType::Survival);
        let mut entity = crate::entity::player::PlayerEntity::new();
        entity.place(8.5, 64.0, 8.5, 0.0, 90.0);
        Game::new(world, player, entity, 0, 0)
    }

    fn stack(name: &str, n: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), n, 0)
    }

    fn te(g: &Game, x: i32, y: i32, z: i32) -> NbtCompound {
        g.world.chunk(x >> 4, z >> 4).unwrap().tile_entities[&(x, y, z)].clone()
    }

    #[test]
    fn a_furnace_set_turns_and_gets_its_tile_entity() {
        let mut g = game();
        // Stone to the north: its back to the wall, facing south.
        g.set_block(8, 64, 3, 1, 0);
        g.set_block(8, 64, 4, FURNACE, 0);
        assert_eq!(g.world.metadata(8, 64, 4), 3);
        g.set_block(9, 64, 6, 1, 0);
        g.set_block(8, 64, 6, FURNACE, 0);
        assert_eq!(g.world.metadata(8, 64, 6), 4, "back to the east wall");
        let t = te(&g, 8, 64, 4);
        assert_eq!(t.get_string("id"), Some("Furnace"));
        assert_eq!(t.get_int("z"), Some(4));
        assert_eq!(t.get_short("BurnTime"), Some(0));
        assert!(t.get_list("Items").is_some_and(NbtList::is_empty));
        // A named stack names it; the name is saved.
        g.name_furnace(8, 64, 4, "Smeltery");
        assert_eq!(te(&g, 8, 64, 4).get_string("CustomName"), Some("Smeltery"));
        g.display_gui_furnace(8, 64, 4);
        let w = g.player.furnace.as_ref().unwrap();
        assert_eq!((w.title.as_str(), w.custom_title), ("Smeltery", true));
        assert_eq!(g.ui, [UiRequest::OpenFurnace(1)]);
    }

    #[test]
    fn fuel_burns_and_items_smelt() {
        let mut f = Furnace {
            items: [Some(stack("iron_ore", 2)), Some(stack("coal", 1)), None],
            ..Default::default()
        };
        // The first tick lights the coal (using it up) and starts cooking.
        let u = f.update();
        assert_eq!(
            u,
            FurnaceUpdate {
                changed: true,
                dirty: true,
                lit: Some(true)
            }
        );
        assert_eq!(
            (f.burn_time, f.item_burn_time, f.cook_time),
            (1600, 1600, 1)
        );
        assert!(f.items[1].is_none());
        for _ in 0..198 {
            assert_eq!(f.update().lit, None);
        }
        assert_eq!(f.cook_time, 199);
        assert!(f.items[2].is_none());
        // The 200th tick smelts one.
        let u = f.update();
        assert!(u.dirty);
        assert_eq!(f.cook_time, 0);
        assert_eq!(f.items[0], Some(stack("iron_ore", 1)));
        assert_eq!(f.items[2], Some(stack("iron_ingot", 1)));
        assert_eq!(f.burn_time, 1600 - 199);
        for _ in 0..200 {
            f.update();
        }
        assert!(f.items[0].is_none());
        assert_eq!(f.items[2], Some(stack("iron_ingot", 2)));
        // Nothing left to smelt: it burns on without progress, then goes out.
        let left = f.burn_time;
        for _ in 0..left - 1 {
            assert_eq!(f.update().lit, None);
        }
        assert_eq!(f.update().lit, Some(false));
        assert_eq!(f.burn_time, 0);
        assert_eq!(f.update(), FurnaceUpdate::default(), "an idle furnace");
    }

    #[test]
    fn a_lava_bucket_leaves_its_bucket_and_full_output_stops_smelting() {
        let mut f = Furnace {
            items: [
                Some(stack("cobblestone", 1)),
                Some(stack("lava_bucket", 1)),
                None,
            ],
            ..Default::default()
        };
        f.update();
        assert_eq!(f.items[1], Some(stack("bucket", 1)));
        assert_eq!(f.burn_time, 20000);
        // A full stack of stone, or another item, in the output.
        let mut full = Furnace {
            items: [
                Some(stack("cobblestone", 1)),
                Some(stack("coal", 1)),
                Some(stack("stone", 64)),
            ],
            ..Default::default()
        };
        assert_eq!(full.update(), FurnaceUpdate::default());
        assert_eq!(full.items[1], Some(stack("coal", 1)), "nothing lit");
        full.items[2] = Some(stack("dirt", 1));
        assert_eq!(full.update(), FurnaceUpdate::default());
        // Something that doesn't smelt lights nothing either.
        let mut dirt = Furnace {
            items: [Some(stack("dirt", 1)), Some(stack("coal", 1)), None],
            ..Default::default()
        };
        assert_eq!(dirt.update(), FurnaceUpdate::default());
        // Progress is lost while the fuel can't burn on.
        let mut stuck = Furnace {
            items: [Some(stack("sand", 1)), Some(stack("dirt", 1)), None],
            cook_time: 50,
            ..Default::default()
        };
        let u = stuck.update();
        assert_eq!((stuck.cook_time, stuck.item_burn_time), (0, 0));
        assert!(u.changed && !u.dirty);
    }

    #[test]
    fn the_nbt_round_trips_without_the_fuels_full_burn_time() {
        let f = Furnace {
            items: [None, Some(stack("coal", 3)), Some(stack("glass", 9))],
            burn_time: 77,
            item_burn_time: 16000,
            cook_time: 12,
            name: Some("Kiln".into()),
        };
        let mut t = new_furnace_tile_entity(1, 2, 3);
        f.write_nbt(&mut t);
        let back = Furnace::read_nbt(&t);
        assert_eq!(back.items, f.items);
        assert_eq!((back.burn_time, back.cook_time), (77, 12));
        assert_eq!(back.name.as_deref(), Some("Kiln"));
        assert_eq!(back.item_burn_time, 1600, "the coal in the fuel slot");
        assert_eq!(t.get_list("Items").map(NbtList::len), Some(2));
    }

    #[test]
    fn a_burning_furnace_lights_up_and_keeps_its_tile_entity() {
        let mut g = game();
        g.set_block(8, 64, 4, FURNACE, 0);
        g.set_metadata_flags(8, 64, 4, 5, 2);
        let f = g.furnace_at(8, 64, 4).unwrap();
        f.items = [Some(stack("sand", 4)), Some(stack("planks", 2)), None];
        g.store_furnace((8, 64, 4), true);
        g.tick_furnaces();
        assert_eq!(g.world.block(8, 64, 4), LIT_FURNACE);
        assert_eq!(g.world.metadata(8, 64, 4), 5, "still facing east");
        let t = te(&g, 8, 64, 4);
        assert_eq!(t.get_short("BurnTime"), Some(300));
        assert_eq!(t.get_short("CookTime"), Some(1));
        let f = Furnace::read_nbt(&t);
        assert_eq!(f.items[1], Some(stack("planks", 1)));
        assert_eq!(g.furnaces[&(8, 64, 4)].item_burn_time, 300);
        assert!(g.items.is_empty(), "nothing spilled");
        assert_eq!(
            g.world.light_for_render(8, 65, 4).0,
            12,
            "lit_furnace glows"
        );
        // Out of fuel and sand it goes dark again, facing as it did.
        let f = g.furnace_at(8, 64, 4).unwrap();
        f.items = [None, None, None];
        f.burn_time = 1;
        g.tick_furnaces();
        assert_eq!(g.world.block(8, 64, 4), FURNACE);
        assert_eq!(g.world.metadata(8, 64, 4), 5);
    }

    #[test]
    fn breaking_a_furnace_spills_what_it_holds() {
        let mut g = game();
        g.set_block(8, 64, 4, FURNACE, 0);
        let f = g.furnace_at(8, 64, 4).unwrap();
        f.items = [
            Some(stack("iron_ore", 40)),
            Some(stack("coal", 3)),
            Some(stack("iron_ingot", 5)),
        ];
        g.store_furnace((8, 64, 4), true);
        g.set_block(8, 64, 4, 0, 0);
        assert!(g.furnaces.is_empty());
        assert!(
            !g.world
                .chunk(0, 0)
                .unwrap()
                .tile_entities
                .contains_key(&(8, 64, 4))
        );
        let total: i32 = g.items.iter().map(|i| i.stack.size).sum();
        assert_eq!(total, 48);
        for i in &g.items {
            assert!((1..=30).contains(&i.stack.size));
            assert!((8.0..9.0).contains(&i.e.pos_x) && (4.0..5.0).contains(&i.e.pos_z));
        }
    }

    #[test]
    fn the_window_and_the_furnace_keep_in_step() {
        let mut g = game();
        g.set_block(8, 64, 4, FURNACE, 0);
        g.display_gui_furnace(8, 64, 4);
        // What the screen put in reaches the furnace, which then smelts.
        let w = g.player.furnace.as_mut().unwrap();
        w.items[0] = Some(stack("potato", 1));
        w.items[1] = Some(stack("stick", 1));
        g.sync_open_furnace();
        assert_eq!(
            Furnace::read_nbt(&te(&g, 8, 64, 4)).items[0],
            Some(stack("potato", 1))
        );
        assert!(g.world.chunk(0, 0).unwrap().is_modified);
        g.tick_furnaces();
        let w = g.player.furnace.as_ref().unwrap();
        assert_eq!((w.burn_time, w.item_burn_time, w.cook_time), (100, 100, 1));
        assert!(w.items[1].is_none(), "the stick burns");
        assert!(w.is_burning());
        // Out of reach, the window can't be used.
        let w = g.player.furnace.clone().unwrap();
        assert!(g.can_use_furnace_window(&w));
        g.entity.place(30.5, 64.0, 8.5, 0.0, 0.0);
        assert!(!g.can_use_furnace_window(&w));
        // Closing keeps the stacks in the furnace.
        g.close_furnace(1);
        assert!(g.player.furnace.is_none());
        assert_eq!(g.furnaces[&(8, 64, 4)].items[0], Some(stack("potato", 1)));
    }

    #[test]
    fn taking_output_pays_its_experience() {
        assert_eq!(
            [1, 2, 3, 6, 7, 16, 17, 2476, 2477, 99999].map(xp_split),
            [1, 1, 3, 3, 7, 7, 17, 1237, 2477, 2477]
        );
        let mut g = game();
        // Gold is worth 1.0 an ingot: no roll.
        g.pay_smelting_xp(&stack("gold_ingot", 1), 5);
        assert_eq!(g.player.xp_total, 5);
        // 4 × 0.35 = 1.4: one, or two on a roll.
        g.pay_smelting_xp(&stack("cooked_beef", 1), 4);
        assert!((6..=7).contains(&g.player.xp_total));
        let before = g.player.xp_total;
        g.pay_smelting_xp(&stack("dirt", 1), 64);
        assert_eq!(g.player.xp_total, before, "no recipe makes dirt");
        // Over many pickups the fraction averages out.
        let mut g = game();
        for _ in 0..1000 {
            g.pay_smelting_xp(&stack("stone", 1), 1);
        }
        assert!(
            (60..=140).contains(&g.player.xp_total),
            "{}",
            g.player.xp_total
        );
    }
}
