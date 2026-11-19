//! Dispensers and droppers on the world a game plays on: `BlockDispenser`,
//! `BlockDropper`, `TileEntityDispenser` and `TileEntityDropper`.
//!
//! A dispenser's nine stacks live in its tile entity's NBT the way
//! `TileEntityDispenser.writeToNBT` saves them (`Items`, each with its
//! `Slot` 0–8, and `CustomName`), under the id `Trap` (`Dropper` for a
//! dropper). The window one opens copies them into
//! [`PlayerState::dispenser`](crate::player::PlayerState::dispenser); a
//! single-player game writes the window back into the tile entity every
//! tick it changed (`markDirty`), when it closes and before the world is
//! saved.
//!
//! What a powered dispenser does (`func_149941_e`: a random stack is
//! dispensed by its `IBehaviorDispenseItem`, a dropper's into the inventory
//! in front of it) waits on redstone power, which is not ported.

use super::chest::{items_nbt, scatter_items};
use super::{Game, UiRequest};
use crate::player::DispenserWindow;
use mc_item::ItemStack;
use mc_nbt::{NbtCompound, NbtList, NbtTag};
use mc_world::block::{block_by_id, place};

/// `TileEntityDispenser.getSizeInventory`
pub const DISPENSER_SIZE: usize = 9;

/// `BlockDispenser`: a dispenser, or a dropper (`BlockDropper` is one).
pub fn is_dispenser(id: u16) -> bool {
    block_by_id(id).is_some_and(|d| matches!(d.class, "BlockDispenser" | "BlockDropper"))
}

/// `TileEntity.classToNameMap`: what `createNewTileEntity` makes for the
/// block, a `TileEntityDropper` for a dropper, else a
/// `TileEntityDispenser`.
fn tile_entity_id(block: u16) -> &'static str {
    if block_by_id(block).is_some_and(|d| d.class == "BlockDropper") {
        "Dropper"
    } else {
        "Trap"
    }
}

/// `TileEntityDispenser`
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dispenser {
    /// `field_146022_i`
    pub items: [Option<ItemStack>; DISPENSER_SIZE],
    /// `field_146020_a`: a name of its own. Unlike a chest's, an empty one
    /// counts (`isInventoryNameLocalized` only asks that there is one).
    pub name: Option<String>,
    /// A `TileEntityDropper`.
    pub dropper: bool,
}

impl Dispenser {
    /// `readFromNBT` (of the class the tile entity's `id` names): the nine
    /// slots (`Slot & 255`; stacks of unknown items stay empty) and the
    /// name, if `CustomName` is a string.
    pub fn read_nbt(te: &NbtCompound) -> Self {
        let mut items: [Option<ItemStack>; DISPENSER_SIZE] = Default::default();
        if let Some(list) = te.get_list("Items") {
            for t in list.iter() {
                let NbtTag::Compound(c) = t else { continue };
                let slot = c.get_byte("Slot").unwrap_or(0) as u8 as usize;
                if slot < DISPENSER_SIZE {
                    items[slot] = ItemStack::from_nbt(c);
                }
            }
        }
        Dispenser {
            items,
            name: te.get_string("CustomName").map(str::to_owned),
            dropper: te.get_string("id") == Some("Dropper"),
        }
    }

    /// `getInventoryName`: its own name, else `container.dispenser`
    /// (`container.dropper` for a `TileEntityDropper`).
    pub fn inventory_name(&self) -> String {
        match &self.name {
            Some(name) => name.clone(),
            None if self.dropper => "container.dropper".to_owned(),
            None => "container.dispenser".to_owned(),
        }
    }
}

/// The NBT of a new `TileEntityDispenser` (or `TileEntityDropper`) for the
/// block `block`, as `writeToNBT` saves it.
fn new_dispenser_tile_entity(block: u16, x: i32, y: i32, z: i32) -> NbtCompound {
    let mut t = NbtCompound::new();
    t.put_string("id", tile_entity_id(block));
    t.put_int("x", x);
    t.put_int("y", y);
    t.put_int("z", z);
    t.put_list("Items", NbtList::new());
    t
}

impl Game {
    /// `World.getTileEntity` of a dispenser or a dropper: its tile entity,
    /// made if the chunk has none yet (`Chunk.func_150806_e` →
    /// `createNewTileEntity`). `None` where no dispenser is.
    fn dispenser_tile_entity(&mut self, x: i32, y: i32, z: i32) -> Option<&mut NbtCompound> {
        let block = self.world.block(x, y, z);
        if !is_dispenser(block) {
            return None;
        }
        let chunk = self.world.chunk_mut(x >> 4, z >> 4)?;
        Some(
            chunk
                .tile_entities
                .entry((x, y, z))
                .or_insert_with(|| new_dispenser_tile_entity(block, x, y, z)),
        )
    }

    /// `BlockDispenser.onBlockAdded` (`func_149938_m`, flags 2): the
    /// dispenser turns its back to the opaque blocks around it, as a
    /// furnace does. Its tile entity follows (`Chunk.func_150807_a`).
    pub(super) fn dispenser_added(&mut self, x: i32, y: i32, z: i32) {
        let facing = place::furnace_facing(&self.world, x, y, z);
        self.set_metadata_flags(x, y, z, facing, 2);
        self.dispenser_tile_entity(x, y, z);
    }

    /// `BlockDispenser.onBlockPlacedBy` for a stack with a display name: the
    /// dispenser takes it (`func_146018_a`).
    pub(super) fn name_dispenser(&mut self, x: i32, y: i32, z: i32, name: &str) {
        if let Some(te) = self.dispenser_tile_entity(x, y, z) {
            te.put_string("CustomName", name);
        }
    }

    /// The stacks `BlockDispenser.breakBlock` scatters when the dispenser
    /// at a position gives way to the block `id`, taken before the change
    /// removes its tile entity (`BlockContainer.breakBlock`). An open
    /// window's stacks are put back into it first; the window is left
    /// empty, as vanilla's scattering uses its stacks up, until it closes
    /// on the next tick. (The comparators that would hear of it,
    /// `func_147453_f`, are not ported.)
    pub(super) fn dispenser_spill(&mut self, x: i32, y: i32, z: i32, id: u16) -> Vec<ItemStack> {
        let old = self.world.block(x, y, z);
        if old == id || !is_dispenser(old) {
            return Vec::new();
        }
        self.sync_open_dispenser();
        if let Some(w) = self.player.dispenser.as_mut()
            && w.pos == Some((x, y, z))
        {
            w.items = Default::default();
        }
        let te = self
            .world
            .chunk(x >> 4, z >> 4)
            .and_then(|c| c.tile_entities.get(&(x, y, z)));
        match te {
            Some(te) => Dispenser::read_nbt(te)
                .items
                .into_iter()
                .flatten()
                .collect(),
            None => Vec::new(),
        }
    }

    /// `BlockDispenser.breakBlock`'s scattering, with the block's own
    /// `Random` (`field_149942_b`).
    pub(super) fn scatter_dispenser_items(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        stacks: Vec<ItemStack>,
    ) {
        let items = scatter_items(&mut self.dispenser_rand, x, y, z, stacks);
        self.items.extend(items);
    }

    /// `EntityPlayerMP.func_146102_a` (`displayGUIDispenser`): the next
    /// window id (`getNextWindowId`), then the window (`S2D` type 3, or 10
    /// for a dropper, → `GuiDispenser`, and `S30`) over the dispenser at
    /// `x, y, z`.
    pub(super) fn display_gui_dispenser(&mut self, x: i32, y: i32, z: i32) {
        let Some(te) = self.dispenser_tile_entity(x, y, z) else {
            return;
        };
        let d = Dispenser::read_nbt(te);
        self.current_window_id = self.current_window_id % 100 + 1;
        let window_id = self.current_window_id;
        self.player.dispenser = Some(DispenserWindow {
            window_id,
            title: d.inventory_name(),
            custom_title: d.name.is_some(),
            items: d.items,
            pos: Some((x, y, z)),
        });
        self.ui.push(UiRequest::OpenDispenser(window_id));
    }

    /// A single-player game's dispenser window into its tile entity (the
    /// slots of `ContainerDispenser` are the tile entity's own in vanilla);
    /// a change saves the chunk again (`TileEntity.markDirty`).
    pub(super) fn sync_open_dispenser(&mut self) {
        if self.is_remote() {
            return;
        }
        let Some(w) = self.player.dispenser.as_ref() else {
            return;
        };
        let Some((x, y, z)) = w.pos else {
            return;
        };
        let list = items_nbt(&w.items);
        if !is_dispenser(self.world.block(x, y, z)) {
            return;
        }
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

    /// `ContainerDispenser.onContainerClosed` after the screen of window
    /// `window_id` closed (`C0D`): its stacks stay in the dispenser.
    pub(super) fn close_dispenser(&mut self, window_id: u8) {
        if self
            .player
            .dispenser
            .as_ref()
            .is_some_and(|d| d.window_id == window_id)
        {
            self.sync_open_dispenser();
            self.player.dispenser = None;
        }
    }

    /// `ContainerDispenser.canInteractWith` → `isUseableByPlayer`: the
    /// dispenser's tile entity still there and the player's feet within 8
    /// blocks of its centre.
    pub(super) fn can_use_dispenser_window(&self, w: &DispenserWindow) -> bool {
        let Some((x, y, z)) = w.pos else {
            return true;
        };
        let there = is_dispenser(self.world.block(x, y, z))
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::GameType;
    use crate::world_view::ClientWorld;
    use mc_item::item_by_name;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    /// `Blocks.dispenser` and `Blocks.dropper`.
    const DISPENSER: u16 = 23;
    const DROPPER: u16 = 158;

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

    fn te(g: &Game, x: i32, y: i32, z: i32) -> NbtCompound {
        g.world.chunk(x >> 4, z >> 4).unwrap().tile_entities[&(x, y, z)].clone()
    }

    fn put(g: &mut Game, x: i32, y: i32, z: i32, items: &[Option<ItemStack>]) {
        let list = items_nbt(items);
        g.dispenser_tile_entity(x, y, z)
            .unwrap()
            .put_list("Items", list);
    }

    #[test]
    fn a_dispenser_set_turns_and_gets_its_tile_entity() {
        let mut g = game();
        // Stone to the west: its back to the wall, facing east.
        g.set_block(7, 64, 4, 1, 0);
        g.set_block(8, 64, 4, DISPENSER, 0);
        assert_eq!(g.world.metadata(8, 64, 4), 5);
        let t = te(&g, 8, 64, 4);
        assert_eq!(t.get_string("id"), Some("Trap"));
        assert_eq!((t.get_int("x"), t.get_int("y")), (Some(8), Some(64)));
        assert!(t.get_list("Items").is_some_and(NbtList::is_empty));
        assert!(t.get_string("CustomName").is_none());
        // A dropper's tile entity is a TileEntityDropper.
        g.set_block(8, 64, 6, DROPPER, 0);
        assert_eq!(te(&g, 8, 64, 6).get_string("id"), Some("Dropper"));
        assert_eq!(g.world.metadata(8, 64, 6), 3, "nothing around: south");
        // A named stack names it; the name is saved.
        g.name_dispenser(8, 64, 4, "Arrows");
        assert_eq!(te(&g, 8, 64, 4).get_string("CustomName"), Some("Arrows"));
    }

    #[test]
    fn the_nbt_reads_like_tile_entity_dispenser() {
        let mut t = new_dispenser_tile_entity(DROPPER, 1, 2, 3);
        let items = [
            Some(stack("arrow", 12)),
            None,
            None,
            None,
            Some(stack("tnt", 1)),
        ];
        t.put_list("Items", items_nbt(&items));
        let d = Dispenser::read_nbt(&t);
        assert_eq!(d.items[0], Some(stack("arrow", 12)));
        assert_eq!(d.items[4], Some(stack("tnt", 1)));
        assert!(d.items[1].is_none() && d.items[8].is_none());
        assert_eq!(d.inventory_name(), "container.dropper");
        // An empty name is still a name of its own.
        t.put_string("CustomName", "");
        let d = Dispenser::read_nbt(&t);
        assert_eq!(d.name.as_deref(), Some(""));
        assert_eq!(d.inventory_name(), "");
        // A dispenser's default name.
        let t = new_dispenser_tile_entity(DISPENSER, 1, 2, 3);
        assert_eq!(
            Dispenser::read_nbt(&t).inventory_name(),
            "container.dispenser"
        );
    }

    #[test]
    fn the_window_and_the_dispenser_keep_in_step() {
        let mut g = game();
        g.set_block(8, 64, 4, DISPENSER, 0);
        put(&mut g, 8, 64, 4, &[None, None, Some(stack("arrow", 5))]);
        g.world.chunk_mut(0, 0).unwrap().is_modified = false;
        g.display_gui_dispenser(8, 64, 4);
        assert_eq!(g.ui, [UiRequest::OpenDispenser(1)]);
        let w = g.player.dispenser.as_ref().unwrap();
        assert_eq!(
            (w.window_id, w.title.as_str(), w.custom_title),
            (1, "container.dispenser", false)
        );
        assert_eq!(w.items[2], Some(stack("arrow", 5)));
        assert_eq!(g.player.open_window_id(), 1);
        // Nothing changed, nothing is written.
        g.sync_open_dispenser();
        assert!(!g.world.chunk(0, 0).unwrap().is_modified);
        // What the screen did reaches the tile entity.
        let w = g.player.dispenser.as_mut().unwrap();
        w.items[2] = None;
        w.items[8] = Some(stack("snowball", 16));
        g.sync_open_dispenser();
        let d = Dispenser::read_nbt(&te(&g, 8, 64, 4));
        assert!(d.items[2].is_none());
        assert_eq!(d.items[8], Some(stack("snowball", 16)));
        assert!(g.world.chunk(0, 0).unwrap().is_modified);
        // Out of reach, the window can't be used.
        let w = g.player.dispenser.clone().unwrap();
        assert!(g.can_use_dispenser_window(&w));
        g.entity.place(30.5, 64.0, 8.5, 0.0, 0.0);
        assert!(!g.can_use_dispenser_window(&w));
        // Another window id closes nothing; its own keeps the stacks.
        g.close_dispenser(2);
        assert!(g.player.dispenser.is_some());
        g.close_dispenser(1);
        assert!(g.player.dispenser.is_none());
        let d = Dispenser::read_nbt(&te(&g, 8, 64, 4));
        assert_eq!(d.items[8], Some(stack("snowball", 16)));
        // A named dropper shows its name; window ids count on.
        g.set_block(8, 64, 6, DROPPER, 0);
        g.name_dispenser(8, 64, 6, "Sorter");
        g.display_gui_dispenser(8, 64, 6);
        let w = g.player.dispenser.as_ref().unwrap();
        assert_eq!(
            (w.window_id, w.title.as_str(), w.custom_title),
            (2, "Sorter", true)
        );
    }

    #[test]
    fn breaking_a_dispenser_spills_what_it_holds() {
        let mut g = game();
        g.set_block(8, 64, 4, DROPPER, 0);
        let mut tagged = stack("bow", 1);
        let mut tag = NbtCompound::new();
        tag.put_int("RepairCost", 1);
        tagged.tag = Some(tag);
        put(
            &mut g,
            8,
            64,
            4,
            &[Some(stack("arrow", 64)), None, Some(tagged.clone())],
        );
        // The open window's stacks go back in first and are spilled too.
        g.display_gui_dispenser(8, 64, 4);
        g.player.dispenser.as_mut().unwrap().items[8] = Some(stack("dirt", 3));
        g.set_block(8, 64, 4, 0, 0);
        assert!(
            !g.world
                .chunk(0, 0)
                .unwrap()
                .tile_entities
                .contains_key(&(8, 64, 4))
        );
        let total: i32 = g.items.iter().map(|i| i.stack.size).sum();
        assert_eq!(total, 68);
        assert!(
            g.player
                .dispenser
                .as_ref()
                .unwrap()
                .items
                .iter()
                .all(Option::is_none)
        );
        // In parts of 10 to 30, from inside the block, tossed up.
        for i in &g.items {
            assert!((1..=30).contains(&i.stack.size));
            assert!((8.0..9.0).contains(&i.e.pos_x) && (4.0..5.0).contains(&i.e.pos_z));
            assert!(i.e.motion_y > 0.0);
        }
        assert!(
            g.items.iter().any(|i| i.stack == tagged),
            "the tag goes along"
        );
        // The window can't be used any more.
        let w = g.player.dispenser.clone().unwrap();
        assert!(!g.can_use_dispenser_window(&w));
    }

    #[test]
    fn a_dispenser_replaced_by_a_dropper_spills_and_starts_anew() {
        let mut g = game();
        g.set_block(8, 64, 4, DISPENSER, 0);
        put(&mut g, 8, 64, 4, &[Some(stack("arrow", 3))]);
        g.set_block(8, 64, 4, DROPPER, 0);
        assert_eq!(g.items.len(), 1);
        let t = te(&g, 8, 64, 4);
        assert_eq!(t.get_string("id"), Some("Dropper"));
        assert!(t.get_list("Items").is_some_and(NbtList::is_empty));
        // Only the metadata changing (the same block set again) spills
        // nothing and keeps the tile entity.
        put(&mut g, 8, 64, 4, &[Some(stack("arrow", 3))]);
        g.set_block(8, 64, 4, DROPPER, 2);
        assert_eq!(g.items.len(), 1);
        assert!(Dispenser::read_nbt(&te(&g, 8, 64, 4)).items[0].is_some());
    }
}
