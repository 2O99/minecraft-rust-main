//! Chests on the world a game plays on: `BlockChest`, `TileEntityChest` and
//! `InventoryLargeChest`.
//!
//! A chest's stacks live in its tile entity's NBT the way
//! `TileEntityChest.writeToNBT` saves them (`Items`, each with its `Slot`
//! 0–26, and `CustomName`). The window a chest opens copies them into
//! [`PlayerState::chest`](crate::player::PlayerState::chest); a
//! single-player game writes the window back into the tile entities every
//! tick it changed (`markDirty`), when it closes and before the world is
//! saved.
//!
//! The lid (`numPlayersUsing`, `lidAngle`, `prevLidAngle`) is kept for the
//! chests that are open or still moving, on a single-player world and on a
//! server's (`S24PacketBlockAction` event 1, which `receiveClientEvent`
//! takes).
//!
//! An ender chest (`BlockEnderChest`, `TileEntityEnderChest`) keeps no
//! stacks: it opens the player's own `InventoryEnderChest`
//! ([`PlayerState::ender_items`](crate::player::PlayerState::ender_items))
//! in a chest's window, and only its lid is its own.

use super::{Game, UiRequest};
use crate::entity::item::ItemEntity;
use crate::player::ChestWindow;
use mc_core::JavaRandom;
use mc_item::ItemStack;
use mc_nbt::{NbtCompound, NbtList, NbtTag};
use mc_physics::AxisAlignedBB;
use mc_world::block::{block_by_id, place};

/// `TileEntityChest.getSizeInventory`
pub const CHEST_SIZE: usize = 27;

/// A lid: `TileEntityChest`'s (or `TileEntityEnderChest`'s)
/// `numPlayersUsing`, `lidAngle`, `prevLidAngle` and `ticksSinceSync`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChestLid {
    pub players: i32,
    /// 0 shut, 1 open.
    pub angle: f32,
    pub prev_angle: f32,
    ticks: i32,
}

impl ChestLid {
    /// How far open the lid is `partial` ticks after the last tick, as
    /// `TileEntityChestRenderer` interpolates it.
    pub fn angle_at(&self, partial: f32) -> f32 {
        self.prev_angle + (self.angle - self.prev_angle) * partial
    }
}

/// `BlockChest`: a chest or a trapped chest.
pub fn is_chest(id: u16) -> bool {
    block_by_id(id).is_some_and(|d| d.class == "BlockChest")
}

/// `BlockEnderChest`
pub fn is_ender_chest(id: u16) -> bool {
    block_by_id(id).is_some_and(|d| d.class == "BlockEnderChest")
}

/// The blocks whose tile entity has a lid: chests, trapped chests and ender
/// chests.
pub fn has_lid(id: u16) -> bool {
    block_by_id(id).is_some_and(|d| matches!(d.class, "BlockChest" | "BlockEnderChest"))
}

/// The NBT of a new `TileEntityEnderChest`: `writeToNBT` saves only where
/// it is.
fn new_ender_chest_tile_entity(x: i32, y: i32, z: i32) -> NbtCompound {
    let mut t = NbtCompound::new();
    t.put_string("id", "EnderChest");
    t.put_int("x", x);
    t.put_int("y", y);
    t.put_int("z", z);
    t
}

/// The NBT of a new `TileEntityChest` as `writeToNBT` saves it.
fn new_chest_tile_entity(x: i32, y: i32, z: i32) -> NbtCompound {
    let mut t = NbtCompound::new();
    t.put_string("id", "Chest");
    t.put_int("x", x);
    t.put_int("y", y);
    t.put_int("z", z);
    t.put_list("Items", NbtList::new());
    t
}

/// `TileEntityChest.readFromNBT`: the 27 slots (stacks of unknown items
/// stay empty) and the name of its own, if it has one.
fn read_chest_nbt(te: &NbtCompound) -> (Vec<Option<ItemStack>>, Option<String>) {
    let mut items = vec![None; CHEST_SIZE];
    if let Some(list) = te.get_list("Items") {
        for t in list.iter() {
            let NbtTag::Compound(c) = t else { continue };
            let slot = c.get_byte("Slot").unwrap_or(0) as u8 as usize;
            if slot < CHEST_SIZE {
                items[slot] = ItemStack::from_nbt(c);
            }
        }
    }
    // isInventoryNameLocalized: a name that isn't empty.
    let name = te
        .get_string("CustomName")
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    (items, name)
}

/// `BlockChest.breakBlock` (and `BlockFurnace`'s): each stack leaves from a
/// random point in the block in parts of 10–30 items, tossed up, rolled on
/// the block's own `Random`.
pub(super) fn scatter_items(
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
    stacks: Vec<ItemStack>,
) -> Vec<ItemEntity> {
    let mut out = Vec::new();
    for stack in stacks {
        let fx = r.next_float() * 0.8 + 0.1;
        let fy = r.next_float() * 0.8 + 0.1;
        let fz = r.next_float() * 0.8 + 0.1;
        let mut left = stack.size;
        while left > 0 {
            let n = (r.next_int_bounded(21) + 10).min(left);
            left -= n;
            let mut part = ItemStack::new(stack.item, n, stack.damage);
            part.tag = stack.tag.clone();
            let mut e = ItemEntity::new(
                (x as f32 + fx) as f64,
                (y as f32 + fy) as f64,
                (z as f32 + fz) as f64,
                part,
            );
            let f = 0.05_f32;
            e.e.motion_x = (r.next_gaussian() as f32 * f) as f64;
            e.e.motion_y = (r.next_gaussian() as f32 * f + 0.2) as f64;
            e.e.motion_z = (r.next_gaussian() as f32 * f) as f64;
            out.push(e);
        }
    }
    out
}

/// `TileEntityChest.writeToNBT`'s `Items` (and `TileEntityFurnace`'s).
pub(super) fn items_nbt(items: &[Option<ItemStack>]) -> NbtList {
    let mut list = NbtList::new();
    for (slot, s) in items.iter().enumerate() {
        if let Some(s) = s {
            let mut c = NbtCompound::new();
            c.put_byte("Slot", slot as u8 as i8);
            s.write_nbt(&mut c);
            let _ = list.push_compound(c);
        }
    }
    list
}

impl Game {
    /// `World.getTileEntity` of a chest: its tile entity, made if the chunk
    /// has none yet (`Chunk.func_150806_e` → `createNewTileEntity`).
    fn chest_tile_entity(&mut self, x: i32, y: i32, z: i32) -> Option<&mut NbtCompound> {
        let chunk = self.world.chunk_mut(x >> 4, z >> 4)?;
        Some(
            chunk
                .tile_entities
                .entry((x, y, z))
                .or_insert_with(|| new_chest_tile_entity(x, y, z)),
        )
    }

    /// Writes `items` into the chest's tile entity; the chunk is saved
    /// again if they changed (`TileEntity.markDirty`).
    fn write_chest(&mut self, x: i32, y: i32, z: i32, items: &[Option<ItemStack>]) {
        let list = items_nbt(items);
        let Some(chunk) = self.world.chunk_mut(x >> 4, z >> 4) else {
            return;
        };
        let Some(te) = chunk.tile_entities.get_mut(&(x, y, z)) else {
            return;
        };
        if te.get_list("Items") != Some(&list) {
            te.put_list("Items", list);
            chunk.is_modified = true;
        }
    }

    /// `BlockChest.onBlockAdded` on the server's world: the chest, then
    /// each chest of its kind beside it, settles its facing
    /// (`func_149954_e`). The chest's tile entity follows
    /// (`Chunk.func_150807_a`).
    pub(super) fn chest_added(&mut self, x: i32, y: i32, z: i32, id: u16) {
        self.turn_chest(x, y, z);
        for (bx, bz) in [(x, z - 1), (x, z + 1), (x - 1, z), (x + 1, z)] {
            if self.world.block(bx, y, bz) == id {
                self.turn_chest(bx, y, bz);
            }
        }
        self.chest_tile_entity(x, y, z);
    }

    /// `BlockChest.func_149954_e`: `setBlockMetadataWithNotify(…, 3)`.
    fn turn_chest(&mut self, x: i32, y: i32, z: i32) {
        let facing = place::chest_facing(&self.world, x, y, z);
        self.set_metadata_flags(x, y, z, facing, 3);
    }

    /// `BlockChest.onBlockPlacedBy` for a stack with a display name: the
    /// chest takes it (`func_145976_a`).
    pub(super) fn name_chest(&mut self, x: i32, y: i32, z: i32, name: &str) {
        if let Some(te) = self.chest_tile_entity(x, y, z) {
            te.put_string("CustomName", name);
        }
    }

    /// The stacks `BlockChest.breakBlock` scatters when the chest at a
    /// position gives way to the block `id`, taken before the change
    /// removes its tile entity (`BlockContainer.breakBlock`). An open
    /// window's stacks are put back into the chest first; the slots the
    /// chest gave the window are left empty (vanilla's scattering uses
    /// the stacks up), until the window closes on the next tick.
    pub(super) fn chest_spill(&mut self, x: i32, y: i32, z: i32, id: u16) -> Vec<ItemStack> {
        let old = self.world.block(x, y, z);
        if old == id || !is_chest(old) {
            return Vec::new();
        }
        self.sync_open_chest();
        if let Some(c) = self.player.chest.as_mut()
            && let Some(k) = c.chests.iter().position(|&p| p == (x, y, z))
        {
            let to = ((k + 1) * CHEST_SIZE).min(c.items.len());
            let from = (k * CHEST_SIZE).min(to);
            c.items[from..to].fill(None);
        }
        let te = self
            .world
            .chunk(x >> 4, z >> 4)
            .and_then(|c| c.tile_entities.get(&(x, y, z)));
        match te {
            Some(te) => read_chest_nbt(te).0.into_iter().flatten().collect(),
            None => Vec::new(),
        }
    }

    /// `BlockChest.breakBlock`'s scattering, with the block's own `Random`
    /// (`field_149955_b`).
    pub(super) fn scatter_chest_items(&mut self, x: i32, y: i32, z: i32, stacks: Vec<ItemStack>) {
        let items = scatter_items(&mut self.chest_rand, x, y, z, stacks);
        self.items.extend(items);
    }

    /// `BlockChest.func_149951_m`: the chest's inventory, or its pair's
    /// (`InventoryLargeChest`, the −X or −Z chest first), as the positions
    /// of their tile entities. `None` while a normal cube on top of either
    /// chest keeps it shut. (No ocelots sit on chests: they are not
    /// ported.)
    pub(super) fn chest_inventory(&self, x: i32, y: i32, z: i32) -> Option<Vec<(i32, i32, i32)>> {
        let chest = self.world.block(x, y, z);
        let shut = |x: i32, z: i32| {
            self.world
                .def(x, y + 1, z)
                .is_some_and(|d| d.is_normal_cube())
        };
        if shut(x, z) {
            return None;
        }
        let beside = [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)];
        if beside
            .iter()
            .any(|&(bx, bz)| self.world.block(bx, y, bz) == chest && shut(bx, bz))
        {
            return None;
        }
        let mut parts = std::collections::VecDeque::from([(x, y, z)]);
        for (i, &(bx, bz)) in beside.iter().enumerate() {
            if self.world.block(bx, y, bz) == chest {
                if i % 2 == 0 {
                    parts.push_front((bx, y, bz));
                } else {
                    parts.push_back((bx, y, bz));
                }
            }
        }
        Some(parts.into())
    }

    /// `EntityPlayerMP.displayGUIChest`: another open container closes,
    /// the next window id (`getNextWindowId`), the window (`S2D` and `S30`
    /// → `GuiChest`) over the chests' stacks, and `new ContainerChest`
    /// opens them (`openInventory`).
    pub(super) fn display_gui_chest(&mut self, chests: Vec<(i32, i32, i32)>) {
        if self.player.open_window_id() != 0 {
            self.close_container();
        }
        self.current_window_id = self.current_window_id % 100 + 1;
        let window_id = self.current_window_id;
        let mut items = Vec::new();
        let mut name = None;
        for &(x, y, z) in &chests {
            let Some(te) = self.chest_tile_entity(x, y, z) else {
                items.extend(std::iter::repeat_n(None, CHEST_SIZE));
                continue;
            };
            let (slots, own) = read_chest_nbt(te);
            items.extend(slots);
            // InventoryLargeChest.getInventoryName: the first half with a
            // name of its own gives it.
            name = name.or(own);
        }
        let title = name.clone().unwrap_or_else(|| {
            if chests.len() > 1 {
                "container.chestDouble".to_owned()
            } else {
                "container.chest".to_owned()
            }
        });
        self.player.chest = Some(ChestWindow {
            window_id,
            title,
            custom_title: name.is_some(),
            items,
            chests: chests.clone(),
            ender_chest: None,
        });
        for (x, y, z) in chests {
            self.open_chest_lid(x, y, z);
        }
        self.ui.push(UiRequest::OpenChest(window_id));
    }

    /// `World.getTileEntity` of an ender chest: its tile entity, made if
    /// the chunk has none yet (`Chunk.func_150806_e` →
    /// `createNewTileEntity`). `None` where no ender chest is.
    fn ender_chest_tile_entity(&mut self, x: i32, y: i32, z: i32) -> Option<&mut NbtCompound> {
        if !is_ender_chest(self.world.block(x, y, z)) {
            return None;
        }
        let chunk = self.world.chunk_mut(x >> 4, z >> 4)?;
        Some(
            chunk
                .tile_entities
                .entry((x, y, z))
                .or_insert_with(|| new_ender_chest_tile_entity(x, y, z)),
        )
    }

    /// `Chunk.func_150807_a` for a new ender chest: its tile entity.
    /// (`BlockEnderChest` has no `onBlockAdded` of its own; its facing comes
    /// from `onBlockPlacedBy`.)
    pub(super) fn ender_chest_added(&mut self, x: i32, y: i32, z: i32) {
        self.ender_chest_tile_entity(x, y, z);
    }

    /// `BlockEnderChest.onBlockActivated` on the server's world: a normal
    /// cube on top keeps it shut; else the player's `InventoryEnderChest`,
    /// tied to this chest (`func_146031_a`), opens in a chest's window
    /// (`displayGUIChest`).
    pub(super) fn activate_ender_chest(&mut self, x: i32, y: i32, z: i32) {
        if self.ender_chest_tile_entity(x, y, z).is_none() {
            return;
        }
        if self
            .world
            .def(x, y + 1, z)
            .is_some_and(|d| d.is_normal_cube())
        {
            return;
        }
        if self.player.open_window_id() != 0 {
            self.close_container();
        }
        self.current_window_id = self.current_window_id % 100 + 1;
        let window_id = self.current_window_id;
        // InventoryBasic("container.enderchest", false, 27): never named.
        self.player.chest = Some(ChestWindow {
            window_id,
            title: "container.enderchest".to_owned(),
            custom_title: false,
            items: self.player.ender_items.to_vec(),
            chests: Vec::new(),
            ender_chest: Some((x, y, z)),
        });
        // openInventory → TileEntityEnderChest.func_145969_a: one more
        // player (the block event tells every world's tile entity). No
        // neighbour hears of it, unlike a chest.
        self.chest_lids.entry((x, y, z)).or_default().players += 1;
        self.ui.push(UiRequest::OpenChest(window_id));
    }

    /// `TileEntityChest.openInventory`: one more player, which the block
    /// event tells every world's tile entity (`receiveClientEvent(1, n)`),
    /// and the neighbours of the chest and of the block under it hear of
    /// it (a trapped chest's power).
    fn open_chest_lid(&mut self, x: i32, y: i32, z: i32) {
        let lid = self.chest_lids.entry((x, y, z)).or_default();
        lid.players = lid.players.max(0) + 1;
        self.notify_neighbors(x, y, z);
        self.notify_neighbors(x, y - 1, z);
    }

    /// `TileEntityChest.closeInventory`: one player fewer, and the
    /// neighbours hear of it (even where the chest has gone: the tile
    /// entity keeps the block it was made for). The block event reaches no
    /// tile entity where the chest has gone.
    fn close_chest_lid(&mut self, x: i32, y: i32, z: i32) {
        if is_chest(self.world.block(x, y, z)) {
            self.chest_lids.entry((x, y, z)).or_default().players -= 1;
        }
        self.notify_neighbors(x, y, z);
        self.notify_neighbors(x, y - 1, z);
    }

    /// The open window's stacks back into the chests whose tile entities
    /// are still there, or into the player's ender chest inventory, which
    /// stays whatever became of the ender chest.
    fn write_chest_window(&mut self, c: &ChestWindow) {
        for (k, &(x, y, z)) in c.chests.iter().enumerate() {
            let from = (k * CHEST_SIZE).min(c.items.len());
            let to = ((k + 1) * CHEST_SIZE).min(c.items.len());
            if is_chest(self.world.block(x, y, z)) {
                self.write_chest(x, y, z, &c.items[from..to]);
            }
        }
        if c.ender_chest.is_some() {
            for (slot, s) in self.player.ender_items.iter_mut().zip(&c.items) {
                slot.clone_from(s);
            }
        }
    }

    /// A single-player game's chest window into its chests (the slots of
    /// `ContainerChest` are the tile entities' own in vanilla, or the
    /// player's `InventoryEnderChest`).
    pub(super) fn sync_open_chest(&mut self) {
        if self.is_remote() {
            return;
        }
        if let Some(c) = self.player.chest.take() {
            self.write_chest_window(&c);
            self.player.chest = Some(c);
        }
    }

    /// `ContainerChest.onContainerClosed` after the screen of window
    /// `window_id` closed (`C0D`): its stacks stay in the chests, which
    /// close (`closeInventory`).
    pub(super) fn close_chest(&mut self, window_id: u8) {
        if self
            .player
            .chest
            .as_ref()
            .is_some_and(|c| c.window_id == window_id)
            && let Some(c) = self.player.chest.take()
        {
            self.close_chest_window(c);
        }
    }

    pub(super) fn close_chest_window(&mut self, c: ChestWindow) {
        self.write_chest_window(&c);
        for &(x, y, z) in &c.chests {
            self.close_chest_lid(x, y, z);
        }
        // InventoryEnderChest.closeInventory → func_145970_b: one player
        // fewer, on the ender chest still there.
        if let Some((x, y, z)) = c.ender_chest
            && is_ender_chest(self.world.block(x, y, z))
        {
            self.chest_lids.entry((x, y, z)).or_default().players -= 1;
        }
    }

    /// `ContainerChest.canInteractWith` → `isUseableByPlayer` of every
    /// chest of the window (and `InventoryEnderChest`'s, `func_145971_a`,
    /// of the ender chest it is tied to): its tile entity still there and
    /// the player's feet within 8 blocks of its centre.
    pub(super) fn can_use_chest_window(&self, c: &ChestWindow) -> bool {
        let e = &self.entity.e;
        let feet = e.pos_y - e.y_offset as f64;
        let usable = |(x, y, z): (i32, i32, i32), kind: fn(u16) -> bool| {
            let there = kind(self.world.block(x, y, z))
                && self
                    .world
                    .chunk(x >> 4, z >> 4)
                    .is_some_and(|ch| ch.tile_entities.contains_key(&(x, y, z)));
            let (dx, dy, dz) = (
                e.pos_x - (x as f64 + 0.5),
                feet - (y as f64 + 0.5),
                e.pos_z - (z as f64 + 0.5),
            );
            there && dx * dx + dy * dy + dz * dz <= 64.0
        };
        c.chests.iter().all(|&p| usable(p, is_chest))
            && c.ender_chest.is_none_or(|p| usable(p, is_ender_chest))
    }

    /// The server's recount of a chest's players (`updateEntity`, every 200
    /// ticks while some are counted): the players within 5 blocks of it
    /// whose `ContainerChest` holds it.
    fn players_using(&self, x: i32, y: i32, z: i32) -> i32 {
        let r = 5.0_f32;
        let area = AxisAlignedBB::new(
            (x as f32 - r) as f64,
            (y as f32 - r) as f64,
            (z as f32 - r) as f64,
            ((x + 1) as f32 + r) as f64,
            ((y + 1) as f32 + r) as f64,
            ((z + 1) as f32 + r) as f64,
        );
        let using = self
            .player
            .chest
            .as_ref()
            .is_some_and(|c| c.chests.contains(&(x, y, z)));
        (using && self.entity.e.bounding_box.intersects_with(&area)) as i32
    }

    /// `S24PacketBlockAction` event 1 for a chest or an ender chest on a
    /// server's world (`onBlockEventReceived` → `receiveClientEvent`): the
    /// number of players using it. The block there has to be the one the
    /// event is for.
    pub(super) fn chest_block_event(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block: i32,
        event: u8,
        param: u8,
    ) {
        let id = self.world.block(x, y, z);
        if event == 1 && id as i32 == block && has_lid(id) {
            self.chest_lids.entry((x, y, z)).or_default().players = param as i32;
        }
    }

    /// `TileEntityChest.updateEntity` (and `TileEntityEnderChest`'s) for
    /// the lids that are open or moving: a tenth further each tick toward
    /// open while players use it, else toward shut. The half on the −X or
    /// −Z side of a pair leaves the sounds to the other, which plays them
    /// at the middle of the pair (on the server's world: a client's world
    /// is silent, its server sends them).
    pub(super) fn tick_chest_lids(&mut self) {
        let remote = self.is_remote();
        let positions: Vec<(i32, i32, i32)> = self.chest_lids.keys().copied().collect();
        for (x, y, z) in positions {
            let id = self.world.block(x, y, z);
            if !has_lid(id) {
                self.chest_lids.remove(&(x, y, z));
                continue;
            }
            // func_145979_i: the chests of its kind beside it (an ender
            // chest pairs with none).
            let pairs = is_chest(id);
            let beside = |dx: i32, dz: i32| pairs && self.world.block(x + dx, y, z + dz) == id;
            let (z_neg, z_pos) = (beside(0, -1), beside(0, 1));
            let (x_neg, x_pos) = (beside(-1, 0), beside(1, 0));
            let Some(lid) = self.chest_lids.get_mut(&(x, y, z)) else {
                continue;
            };
            lid.ticks = lid.ticks.wrapping_add(1);
            let recount = !remote
                && pairs
                && lid.players != 0
                && lid.ticks.wrapping_add(x).wrapping_add(y).wrapping_add(z) % 200 == 0;
            if recount {
                let n = self.players_using(x, y, z);
                if let Some(lid) = self.chest_lids.get_mut(&(x, y, z)) {
                    lid.players = n;
                }
            }
            let Some(lid) = self.chest_lids.get_mut(&(x, y, z)) else {
                continue;
            };
            let mut sounds = Vec::new();
            lid.prev_angle = lid.angle;
            let leads = !z_neg && !x_neg;
            if lid.players > 0 && lid.angle == 0.0 && leads {
                sounds.push("random.chestopen");
            }
            if (lid.players == 0 && lid.angle > 0.0) || (lid.players > 0 && lid.angle < 1.0) {
                let was = lid.angle;
                if lid.players > 0 {
                    lid.angle += 0.1;
                } else {
                    lid.angle -= 0.1;
                }
                if lid.angle > 1.0 {
                    lid.angle = 1.0;
                }
                if lid.angle < 0.5 && was >= 0.5 && leads {
                    sounds.push("random.chestclosed");
                }
                if lid.angle < 0.0 {
                    lid.angle = 0.0;
                }
            }
            if lid.players <= 0 && lid.angle == 0.0 && lid.prev_angle == 0.0 {
                self.chest_lids.remove(&(x, y, z));
            }
            if remote {
                continue;
            }
            for name in sounds {
                let sx = x as f64 + 0.5 + if x_pos { 0.5 } else { 0.0 };
                let sz = z as f64 + 0.5 + if z_pos { 0.5 } else { 0.0 };
                let pitch = self.rand.next_float() * 0.1 + 0.9;
                self.events.sound(name, sx, y as f64 + 0.5, sz, 0.5, pitch);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::GameType;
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
        let player = crate::player::PlayerState::new(GameType::Survival);
        let mut entity = crate::entity::player::PlayerEntity::new();
        entity.place(8.5, 64.0, 8.5, 0.0, 90.0);
        Game::new(world, player, entity, 0, 0)
    }

    fn stack(name: &str, n: i32) -> ItemStack {
        ItemStack::new(item_by_name(name).unwrap(), n, 0)
    }

    const CHEST: u16 = 54;

    #[test]
    fn a_chest_set_turns_and_gets_its_tile_entity() {
        let mut g = game();
        // Stone to the east: its back to the wall, facing west.
        g.set_block(9, 64, 4, 1, 0);
        g.set_block(8, 64, 4, CHEST, 0);
        assert_eq!(g.world.metadata(8, 64, 4), 4);
        let te = &g.world.chunk(0, 0).unwrap().tile_entities[&(8, 64, 4)];
        assert_eq!(te.get_string("id"), Some("Chest"));
        assert_eq!(te.get_int("x"), Some(8));
        assert!(te.get_list("Items").is_some_and(NbtList::is_empty));
        // A second chest to the south pairs with it: both turn to the same
        // side, still west (the stone is behind the first half).
        g.set_block(8, 64, 5, CHEST, 0);
        assert_eq!(g.world.metadata(8, 64, 5), 4);
        assert_eq!(g.world.metadata(8, 64, 4), 4);
        // Without the stone the pair keeps the side the other half had.
        g.set_block(9, 64, 4, 0, 0);
        g.set_block(8, 64, 5, 0, 0);
        g.set_metadata_flags(8, 64, 4, 3, 3);
        g.set_block(8, 64, 5, CHEST, 0);
        assert_eq!(g.world.metadata(8, 64, 5), 5, "a Z pair faces east or west");
        assert_eq!(g.world.metadata(8, 64, 4), 5);
    }

    #[test]
    fn opening_a_pair_shows_both_chests_and_writes_them_back() {
        let mut g = game();
        g.set_block(8, 64, 4, CHEST, 0);
        g.set_block(9, 64, 4, CHEST, 0);
        g.write_chest(9, 64, 4, &[Some(stack("diamond", 3))]);
        // Clicked from either half, the -X chest comes first.
        let parts = g.chest_inventory(9, 64, 4).unwrap();
        assert_eq!(parts, [(8, 64, 4), (9, 64, 4)]);
        g.display_gui_chest(parts);
        assert_eq!(g.ui, [UiRequest::OpenChest(1)]);
        let c = g.player.chest.as_ref().unwrap();
        assert_eq!(
            (c.title.as_str(), c.custom_title),
            ("container.chestDouble", false)
        );
        assert_eq!(c.items.len(), 54);
        assert_eq!(c.items[27], Some(stack("diamond", 3)));
        assert_eq!(g.chest_lids[&(8, 64, 4)].players, 1);
        assert_eq!(g.chest_lids[&(9, 64, 4)].players, 1);
        // What the window does reaches the tile entities.
        let items = &mut g.player.chest.as_mut().unwrap().items;
        items[27] = None;
        items[0] = Some(stack("stick", 7));
        g.sync_open_chest();
        let te = |g: &Game, x| {
            read_chest_nbt(&g.world.chunk(0, 0).unwrap().tile_entities[&(x, 64, 4)]).0
        };
        assert_eq!(te(&g, 8)[0], Some(stack("stick", 7)));
        assert!(te(&g, 9).iter().all(Option::is_none));
        assert!(g.world.chunk(0, 0).unwrap().is_modified);
        // Closing it closes both chests.
        g.close_chest(1);
        assert!(g.player.chest.is_none());
        assert_eq!(g.chest_lids[&(8, 64, 4)].players, 0);
    }

    #[test]
    fn a_block_on_top_keeps_a_chest_shut() {
        let mut g = game();
        g.set_block(8, 64, 4, CHEST, 0);
        g.set_block(9, 64, 4, CHEST, 0);
        g.set_block(9, 65, 4, 1, 0);
        assert_eq!(
            g.chest_inventory(8, 64, 4),
            None,
            "the other half is covered"
        );
        // Glass or a slab is no normal cube.
        g.set_block(9, 65, 4, 20, 0);
        assert!(g.chest_inventory(8, 64, 4).is_some());
    }

    #[test]
    fn a_named_chest_shows_its_name() {
        let mut g = game();
        g.set_block(8, 64, 4, CHEST, 0);
        g.name_chest(8, 64, 4, "Loot");
        g.display_gui_chest(vec![(8, 64, 4)]);
        let c = g.player.chest.as_ref().unwrap();
        assert_eq!((c.title.as_str(), c.custom_title), ("Loot", true));
        assert_eq!(c.items.len(), 27);
    }

    #[test]
    fn breaking_a_chest_spills_what_it_holds() {
        let mut g = game();
        g.set_block(8, 64, 4, CHEST, 0);
        let mut tagged = stack("diamond_sword", 1);
        let mut tag = NbtCompound::new();
        tag.put_int("RepairCost", 3);
        tagged.tag = Some(tag);
        g.write_chest(
            8,
            64,
            4,
            &[Some(stack("cobblestone", 64)), None, Some(tagged.clone())],
        );
        g.set_block(8, 64, 4, 0, 0);
        assert!(
            !g.world
                .chunk(0, 0)
                .unwrap()
                .tile_entities
                .contains_key(&(8, 64, 4))
        );
        let total: i32 = g.items.iter().map(|i| i.stack.size).sum();
        assert_eq!(total, 65);
        // In parts of 10 to 30, from inside the block, tossed up.
        for i in &g.items {
            assert!((1..=30).contains(&i.stack.size));
            assert!((8.0..9.0).contains(&i.e.pos_x) && (4.0..5.0).contains(&i.e.pos_z));
            assert!(i.e.motion_y > 0.0);
            assert_eq!(i.delay_before_can_pickup, 0);
        }
        assert!(
            g.items.iter().any(|i| i.stack == tagged),
            "the tag goes along"
        );
    }

    #[test]
    fn the_lid_opens_and_shuts_with_sounds_from_the_leading_half() {
        let mut g = game();
        g.set_block(8, 64, 4, CHEST, 0);
        g.set_block(8, 64, 5, CHEST, 0);
        g.display_gui_chest(vec![(8, 64, 4), (8, 64, 5)]);
        g.events.0.clear();
        let sounds = |g: &mut Game| {
            g.events
                .0
                .drain(..)
                .filter_map(|e| match e {
                    crate::entity::WorldEvent::Sound { name, pos, .. } => Some((name, pos)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        g.tick_chest_lids();
        // One sound, from the -Z half, at the middle of the pair.
        let s = sounds(&mut g);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, "random.chestopen");
        assert_eq!(s[0].1, [8.5, 64.5, 5.0]);
        for _ in 0..12 {
            g.tick_chest_lids();
        }
        assert_eq!(g.chest_lids[&(8, 64, 4)].angle, 1.0);
        g.close_chest(1);
        let mut closed_at = None;
        for t in 0..12 {
            g.tick_chest_lids();
            if !sounds(&mut g).is_empty() {
                closed_at.get_or_insert(t);
            }
        }
        // 1.0 → 0.9 → 0.8 → 0.7 → 0.6 → 0.49999991 (floats): the fifth
        // tick down passes half way.
        assert_eq!(closed_at, Some(4));
        assert!(g.chest_lids.is_empty(), "shut lids are forgotten");
    }

    const ENDER_CHEST: u16 = 130;

    #[test]
    fn an_ender_chest_opens_the_players_own_inventory() {
        let mut g = game();
        g.set_block(8, 64, 4, ENDER_CHEST, 0);
        let te = &g.world.chunk(0, 0).unwrap().tile_entities[&(8, 64, 4)];
        assert_eq!(te.get_string("id"), Some("EnderChest"));
        assert_eq!(te.get_int("z"), Some(4));
        assert!(te.get_list("Items").is_none(), "it keeps no stacks");
        g.player.ender_items[5] = Some(stack("diamond", 2));
        g.activate_ender_chest(8, 64, 4);
        assert_eq!(g.ui, [UiRequest::OpenChest(1)]);
        let c = g.player.chest.as_ref().unwrap();
        assert_eq!(
            (c.title.as_str(), c.custom_title),
            ("container.enderchest", false)
        );
        assert_eq!(c.items.len(), 27);
        assert_eq!(c.items[5], Some(stack("diamond", 2)));
        assert_eq!(c.ender_chest, Some((8, 64, 4)));
        assert!(c.chests.is_empty());
        assert_eq!(g.chest_lids[&(8, 64, 4)].players, 1);
        // What the window does reaches the player's inventory.
        let items = &mut g.player.chest.as_mut().unwrap().items;
        items[5] = None;
        items[26] = Some(stack("stick", 3));
        g.sync_open_chest();
        assert_eq!(g.player.ender_items[5], None);
        assert_eq!(g.player.ender_items[26], Some(stack("stick", 3)));
        let te = &g.world.chunk(0, 0).unwrap().tile_entities[&(8, 64, 4)];
        assert!(te.get_list("Items").is_none());
        g.close_chest(1);
        assert!(g.player.chest.is_none());
        assert_eq!(g.chest_lids[&(8, 64, 4)].players, 0);
        // Any other ender chest opens on the same stacks.
        g.set_block(10, 64, 4, ENDER_CHEST, 0);
        g.activate_ender_chest(10, 64, 4);
        let c = g.player.chest.as_ref().unwrap();
        assert_eq!(c.window_id, 2);
        assert_eq!(c.items[26], Some(stack("stick", 3)));
        // The lid opens with the ender chest's sound, from its middle.
        g.events.0.clear();
        g.tick_chest_lids();
        let sound = g.events.0.iter().find_map(|e| match e {
            crate::entity::WorldEvent::Sound { name, pos, .. } => Some((name.clone(), *pos)),
            _ => None,
        });
        assert_eq!(
            sound,
            Some(("random.chestopen".to_owned(), [10.5, 64.5, 4.5]))
        );
    }

    #[test]
    fn a_block_on_top_keeps_an_ender_chest_shut() {
        let mut g = game();
        g.set_block(8, 64, 4, ENDER_CHEST, 0);
        g.set_block(8, 65, 4, 1, 0);
        g.activate_ender_chest(8, 64, 4);
        assert!(g.player.chest.is_none() && g.ui.is_empty());
        // Glass is no normal cube.
        g.set_block(8, 65, 4, 20, 0);
        g.activate_ender_chest(8, 64, 4);
        assert!(g.player.chest.is_some());
        // Nothing opens where no ender chest is.
        g.close_chest(1);
        g.activate_ender_chest(9, 64, 4);
        assert!(g.player.chest.is_none());
    }

    #[test]
    fn breaking_an_open_ender_chest_closes_its_window_and_spills_nothing() {
        let mut g = game();
        g.set_block(8, 64, 4, ENDER_CHEST, 0);
        g.activate_ender_chest(8, 64, 4);
        g.player.chest.as_mut().unwrap().items[0] = Some(stack("cobblestone", 64));
        assert!(g.can_use_chest_window(g.player.chest.as_ref().unwrap()));
        g.set_block(8, 64, 4, 0, 0);
        assert!(g.items.is_empty());
        assert!(!g.can_use_chest_window(g.player.chest.as_ref().unwrap()));
        g.check_open_container();
        assert!(g.player.chest.is_none());
        assert_eq!(g.ui.last(), Some(&UiRequest::CloseScreen));
        assert_eq!(g.player.ender_items[0], Some(stack("cobblestone", 64)));
        // The lid of the ender chest that went is forgotten.
        g.tick_chest_lids();
        assert!(!g.chest_lids.contains_key(&(8, 64, 4)));
    }

    #[test]
    fn a_servers_block_event_moves_the_lid() {
        let mut g = game();
        g.world.set_block(8, 64, 4, CHEST, 2);
        g.chest_block_event(8, 64, 4, CHEST as i32, 1, 2);
        assert_eq!(g.chest_lids[&(8, 64, 4)].players, 2);
        // An event for another block is dropped.
        g.chest_block_event(8, 64, 4, 146, 1, 1);
        assert_eq!(g.chest_lids[&(8, 64, 4)].players, 2);
        g.tick_chest_lids();
        assert!((g.chest_lids[&(8, 64, 4)].angle_at(0.5) - 0.05).abs() < 1e-6);
    }
}
