//! The world population writes into: `World.setBlock` and friends over a
//! set of chunks, with the block callbacks vanilla runs on the server
//! while a chunk is decorated (`breakBlock`, `onBlockAdded`,
//! `onNeighborBlockChange`, scheduled ticks run immediately inside
//! `WorldGenLiquids`).
//!
//! Lighting is chunk-local: `Chunk.func_150807_a` relights its own
//! column, but `World.updateLightByType` (the flood fill across blocks and
//! chunks) isn't run. The oracle disables it too.

use super::ids::*;
use crate::block::VanillaBlocks;
use crate::block::liquid::{self, LiquidScratch, LiquidWorld};
use crate::block::{BLOCKS, BlockDef, Material, block_by_id};
use crate::chunk::{Chunk, LightType};
use mc_core::JavaRandom;
use mc_nbt::NbtCompound;
use std::collections::HashSet;

/// Where population finds chunks. Every chunk "exists": asking for one that
/// isn't loaded generates its terrain (vanilla's `provideChunk` without
/// populating it).
pub trait ChunkSource {
    fn chunk_mut(&mut self, cx: i32, cz: i32) -> &mut Chunk;
}

/// `World.setBlock` flags.
pub const NOTIFY: u32 = 1;
pub const SEND: u32 = 2;

/// A block update scheduled while not in immediate mode, saved as the
/// chunk's `TileTicks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PendingTick {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block: u16,
    pub delay: i32,
}

pub struct GenWorld<'a, S: ChunkSource> {
    src: &'a mut S,
    /// `World.rand`, consumed by block callbacks (item drops, fizz sounds,
    /// lava flow, scheduled ticks).
    pub rand: JavaRandom,
    /// `World.scheduledUpdatesAreImmediate`.
    pub immediate: bool,
    /// `BlockFalling.fallInstantly`.
    pub fall_instantly: bool,
    pending: Vec<PendingTick>,
    pending_set: HashSet<(i32, i32, i32, u16)>,
    liquids: [LiquidScratch; 2],
}

/// The registry entry for `id`; unknown ids are air (`getBlockById`).
pub fn def(id: u16) -> &'static BlockDef {
    block_by_id(id).unwrap_or(&BLOCKS[0])
}

pub fn material(id: u16) -> &'static Material {
    def(id).material
}

/// `Block.func_149730_j` — the constructor's `isOpaqueCube()`. Leaves are
/// opaque there (`field_150121_P` starts false); the table holds the fancy
/// graphics value.
pub fn is_opaque_ctor(id: u16) -> bool {
    id == LEAVES || id == LEAVES2 || def(id).opaque_cube
}

/// `Block.isOpaqueCube()` on a server that never set the leaves' graphics
/// level.
pub fn is_opaque_cube(id: u16) -> bool {
    is_opaque_ctor(id)
}

pub fn is_air(id: u16) -> bool {
    std::ptr::eq(material(id), &crate::block::generated::AIR)
}

pub fn is_leaves_material(id: u16) -> bool {
    std::ptr::eq(material(id), &crate::block::generated::LEAVES)
}

pub fn is_water_material(id: u16) -> bool {
    std::ptr::eq(material(id), &crate::block::generated::WATER)
}

pub fn is_lava_material(id: u16) -> bool {
    std::ptr::eq(material(id), &crate::block::generated::LAVA)
}

impl<'a, S: ChunkSource> GenWorld<'a, S> {
    pub fn new(src: &'a mut S, world_rand_seed: i64) -> Self {
        GenWorld {
            src,
            rand: JavaRandom::new(world_rand_seed),
            immediate: false,
            fall_instantly: false,
            pending: Vec::new(),
            pending_set: HashSet::new(),
            liquids: [LiquidScratch::default(); 2],
        }
    }

    pub fn chunk(&mut self, cx: i32, cz: i32) -> &mut Chunk {
        self.src.chunk_mut(cx, cz)
    }

    /// Ticks scheduled so far (not run), in scheduling order.
    pub fn take_pending(&mut self) -> Vec<PendingTick> {
        self.pending_set.clear();
        std::mem::take(&mut self.pending)
    }

    // --- reads -----------------------------------------------------------

    pub fn block(&mut self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..256).contains(&y) {
            return AIR;
        }
        self.chunk(x >> 4, z >> 4)
            .block((x & 15) as usize, y, (z & 15) as usize) as u16
    }

    pub fn meta(&mut self, x: i32, y: i32, z: i32) -> u8 {
        if !(0..256).contains(&y) {
            return 0;
        }
        self.chunk(x >> 4, z >> 4)
            .metadata((x & 15) as usize, y, (z & 15) as usize)
    }

    pub fn is_air_block(&mut self, x: i32, y: i32, z: i32) -> bool {
        is_air(self.block(x, y, z))
    }

    /// `getHeightValue`
    pub fn height(&mut self, x: i32, z: i32) -> i32 {
        self.chunk(x >> 4, z >> 4)
            .height_value((x & 15) as usize, (z & 15) as usize)
    }

    /// `getTopSolidOrLiquidBlock`
    pub fn top_solid_or_liquid(&mut self, x: i32, z: i32) -> i32 {
        let c = self.chunk(x >> 4, z >> 4);
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let mut y = c.top_filled_segment() + 15;
        while y > 0 {
            let id = c.block(lx, y, lz) as u16;
            let m = material(id);
            if m.blocks_movement && !std::ptr::eq(m, &crate::block::generated::LEAVES) {
                return y + 1;
            }
            y -= 1;
        }
        -1
    }

    /// `getPrecipitationHeight`
    pub fn precipitation_height(&mut self, x: i32, z: i32) -> i32 {
        self.chunk(x >> 4, z >> 4).precipitation_height(
            (x & 15) as usize,
            (z & 15) as usize,
            &VanillaBlocks,
        )
    }

    /// `getSavedLightValue`
    pub fn saved_light(&mut self, ty: LightType, x: i32, y: i32, z: i32) -> i32 {
        let y = y.clamp(0, 255);
        self.chunk(x >> 4, z >> 4)
            .saved_light_value(ty, (x & 15) as usize, y, (z & 15) as usize) as i32
    }

    /// `getFullBlockLightValue`
    pub fn full_light(&mut self, x: i32, y: i32, z: i32) -> i32 {
        if y < 0 {
            return 0;
        }
        let y = y.min(255);
        self.chunk(x >> 4, z >> 4)
            .block_light_value((x & 15) as usize, y, (z & 15) as usize, 0)
    }

    /// The chunk's stored biome id at a block column.
    pub fn biome_id(&mut self, x: i32, z: i32) -> u8 {
        self.chunk(x >> 4, z >> 4)
            .biome((x & 15) as usize, (z & 15) as usize)
    }

    /// `World.doesBlockHaveSolidTopSurface`
    pub fn solid_top_surface(&mut self, x: i32, y: i32, z: i32) -> bool {
        let id = self.block(x, y, z);
        let meta = self.meta(x, y, z);
        let d = def(id);
        if d.material.opaque && d.render_as_normal {
            return true;
        }
        match d.class {
            "BlockStairs" => meta & 4 == 4,
            "BlockStoneSlab" | "BlockWoodSlab" => meta & 8 == 8,
            "BlockHopper" => true,
            "BlockSnow" => meta & 7 == 7,
            _ => false,
        }
    }

    /// `getBiomeGenForCoords(x, z).getFloatTemperature(x, y, z)`
    pub fn temperature(&mut self, x: i32, y: i32, z: i32) -> f32 {
        let id = self.biome_id(x, z);
        crate::biome::biome_or_default(id).temperature_at(x, y, z)
    }

    /// `World.isBlockFreezable` (`canBlockFreeze(x, y, z, false)`).
    pub fn freezable(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.temperature(x, y, z) > 0.15 {
            return false;
        }
        if (0..256).contains(&y) && self.saved_light(LightType::Block, x, y, z) < 10 {
            let b = self.block(x, y, z);
            return (b == WATER || b == FLOWING_WATER) && self.meta(x, y, z) == 0;
        }
        false
    }

    /// `World.func_147478_e(x, y, z, true)`: snow can settle here.
    pub fn can_snow_at(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.temperature(x, y, z) > 0.15 {
            return false;
        }
        if (0..256).contains(&y) && self.saved_light(LightType::Block, x, y, z) < 10 {
            let b = self.block(x, y, z);
            return is_air(b) && self.snow_can_place(x, y, z);
        }
        false
    }

    // --- writes ----------------------------------------------------------

    /// `setBlock(x, y, z, block, meta, flags)`.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool {
        if !(0..256).contains(&y) {
            return false;
        }
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        let c = self.chunk(x >> 4, z >> 4);
        let old = c.block(lx, y, lz) as u16;
        let old_meta = c.metadata(lx, y, lz);
        let changed = c.set_block(lx, y, lz, id as u32, meta, &VanillaBlocks);
        // The light the chunk asks the world to spread isn't spread.
        c.drain_events();
        if !changed {
            return false;
        }
        self.break_block(x, y, z, old, old_meta);
        self.on_block_added(x, y, z, id);
        if def(id).tile_entity {
            self.create_tile_entity(x, y, z, id);
        }
        if flags & NOTIFY != 0 {
            self.notify_neighbors(x, y, z);
        }
        true
    }

    /// `setBlock(x, y, z, block)`: metadata 0, flags 3.
    pub fn set_block_default(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        self.set_block(x, y, z, id, 0, NOTIFY | SEND)
    }

    /// `setBlockToAir`
    pub fn set_air(&mut self, x: i32, y: i32, z: i32) -> bool {
        self.set_block(x, y, z, AIR, 0, NOTIFY | SEND)
    }

    /// `setBlockMetadataWithNotify`
    pub fn set_meta(&mut self, x: i32, y: i32, z: i32, meta: u8, flags: u32) -> bool {
        if !(0..256).contains(&y) {
            return false;
        }
        let c = self.chunk(x >> 4, z >> 4);
        let changed = c.set_metadata((x & 15) as usize, y, (z & 15) as usize, meta);
        if changed && flags & NOTIFY != 0 {
            self.notify_neighbors(x, y, z);
        }
        changed
    }

    /// `notifyBlocksOfNeighborChange`
    pub fn notify_neighbors(&mut self, x: i32, y: i32, z: i32) {
        self.neighbor_changed(x - 1, y, z);
        self.neighbor_changed(x + 1, y, z);
        self.neighbor_changed(x, y - 1, z);
        self.neighbor_changed(x, y + 1, z);
        self.neighbor_changed(x, y, z - 1);
        self.neighbor_changed(x, y, z + 1);
    }

    /// `World.func_147480_a` — break a block, dropping it.
    pub fn destroy_block(&mut self, x: i32, y: i32, z: i32, drop: bool) -> bool {
        let id = self.block(x, y, z);
        if is_air(id) {
            return false;
        }
        let meta = self.meta(x, y, z);
        if drop {
            self.drop_block_as_item(id, meta);
        }
        self.set_block(x, y, z, AIR, 0, NOTIFY | SEND)
    }

    /// `scheduleBlockUpdate` on a `WorldServer`.
    pub fn schedule(&mut self, x: i32, y: i32, z: i32, id: u16, delay: i32) {
        if self.immediate && !is_air(id) {
            // `checkChunksExist` over ±8 only fails off the height range.
            if y + 8 >= 0 && y - 8 < 256 {
                let now = self.block(x, y, z);
                if !is_air(now) && now == id {
                    self.update_tick(x, y, z, id);
                }
            }
            return;
        }
        if (0..256).contains(&y) && self.pending_set.insert((x, y, z, id)) {
            self.pending.push(PendingTick {
                x,
                y,
                z,
                block: id,
                delay,
            });
        }
    }

    fn create_tile_entity(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let name = match id {
            CHEST => "Chest",
            MOB_SPAWNER => "MobSpawner",
            _ => return,
        };
        let c = self.chunk(x >> 4, z >> 4);
        c.tile_entities.entry((x, y, z)).or_insert_with(|| {
            let mut t = NbtCompound::new();
            t.put_string("id", name);
            t.put_int("x", x);
            t.put_int("y", y);
            t.put_int("z", z);
            t
        });
    }

    /// The tile entity's NBT at a position.
    pub fn tile_entity_mut(&mut self, x: i32, y: i32, z: i32) -> Option<&mut NbtCompound> {
        self.chunk(x >> 4, z >> 4).tile_entities.get_mut(&(x, y, z))
    }

    // --- block callbacks ---------------------------------------------------

    /// `Block.breakBlock` of the replaced block. Vanilla runs it before the
    /// new metadata is written, so any write it makes to the position
    /// itself is overwritten; those are skipped here.
    fn break_block(&mut self, x: i32, y: i32, z: i32, old: u16, _old_meta: u8) {
        let r = match old {
            LEAVES | LEAVES2 => 1,
            LOG | LOG2 => 4,
            _ => return,
        };
        let only_undecayed = r == 4;
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let (px, py, pz) = (x + dx, y + dy, z + dz);
                    if is_leaves_material(self.block(px, py, pz)) {
                        let m = self.meta(px, py, pz);
                        if !only_undecayed || m & 8 == 0 {
                            self.set_meta(px, py, pz, m | 8, 4);
                        }
                    }
                }
            }
        }
    }

    fn on_block_added(&mut self, x: i32, y: i32, z: i32, id: u16) {
        match id {
            FLOWING_WATER | FLOWING_LAVA | WATER | LAVA => {
                liquid::on_block_added(self, x, y, z, id)
            }
            SAND | GRAVEL => self.schedule(x, y, z, id, 2),
            CHEST => self.chest_added(x, y, z),
            PUMPKIN | LIT_PUMPKIN => self.pumpkin_added(x, y, z),
            _ => {}
        }
    }

    fn neighbor_changed(&mut self, x: i32, y: i32, z: i32) {
        let id = self.block(x, y, z);
        match id {
            FLOWING_WATER | FLOWING_LAVA | WATER | LAVA => {
                liquid::on_neighbor_change(self, x, y, z, id)
            }
            SAND | GRAVEL => self.schedule(x, y, z, id, 2),
            SAPLING | TALLGRASS | DEADBUSH | YELLOW_FLOWER | RED_FLOWER | BROWN_MUSHROOM
            | RED_MUSHROOM | WATERLILY | DOUBLE_PLANT | WHEAT | CARROTS | POTATOES => {
                self.bush_check(x, y, z, id)
            }
            REEDS => {
                if !self.reed_can_stay(x, y, z) {
                    let meta = self.meta(x, y, z);
                    self.drop_block_as_item(id, meta);
                    self.set_air(x, y, z);
                }
            }
            CACTUS => {
                if !self.cactus_can_stay(x, y, z) {
                    self.destroy_block(x, y, z, true);
                }
            }
            VINE => {
                if !self.vine_update_sides(x, y, z) {
                    let meta = self.meta(x, y, z);
                    self.drop_block_as_item(id, meta);
                    self.set_air(x, y, z);
                }
            }
            SNOW_LAYER => {
                if !self.snow_can_place(x, y, z) {
                    let meta = self.meta(x, y, z);
                    self.drop_block_as_item(id, meta);
                    self.set_air(x, y, z);
                }
            }
            COCOA if !self.cocoa_can_stay(x, y, z) => {
                let meta = self.meta(x, y, z);
                self.drop_block_as_item(id, meta);
                self.set_block(x, y, z, AIR, 0, SEND);
            }
            _ => {}
        }
    }

    fn update_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        match id {
            FLOWING_WATER | FLOWING_LAVA => liquid::flowing_tick(self, x, y, z, id, None),
            SAND | GRAVEL => self.fall(x, y, z, id),
            // Only liquids and falling blocks schedule themselves while a
            // chunk is populated; plants and static liquids never do.
            _ => {}
        }
    }

    // --- item drops ----------------------------------------------------------

    /// `Block.dropBlockAsItem(world, x, y, z, meta, 0)`: only its use of
    /// `World.rand` (the item entities aren't spawned).
    pub fn drop_block_as_item(&mut self, id: u16, meta: u8) {
        let spawn = |w: &mut Self| {
            // dropBlockAsItem_do: three nextFloat for the entity position.
            w.rand.next_float();
            w.rand.next_float();
            w.rand.next_float();
        };
        match id {
            AIR => {}
            COCOA => {
                let n = if (meta & 12) >> 2 >= 2 { 3 } else { 1 };
                for _ in 0..n {
                    spawn(self);
                }
            }
            LEAVES | LEAVES2 => {
                // Sapling 1 in 20 (1 in 40 for jungle), apple 1 in 200 for oak.
                let chance = if id == LEAVES && meta & 3 == 3 {
                    40
                } else {
                    20
                };
                if self.rand.next_int_bounded(chance) == 0 {
                    spawn(self);
                }
                let oak = (id == LEAVES && meta & 3 == 0) || (id == LEAVES2 && meta & 3 == 1);
                if oak && self.rand.next_int_bounded(200) == 0 {
                    spawn(self);
                }
            }
            _ => {
                let count = match id {
                    TALLGRASS => 1 + self.rand.next_int_bounded(1),
                    VINE | SNOW_LAYER => 0,
                    MELON_BLOCK => {
                        (3 + self.rand.next_int_bounded(5) + self.rand.next_int_bounded(1)).min(9)
                    }
                    WATER | LAVA | FLOWING_WATER | FLOWING_LAVA => 0,
                    _ => 1,
                };
                for _ in 0..count {
                    self.rand.next_float();
                    let item = match id {
                        TALLGRASS => self.rand.next_int_bounded(8) == 0,
                        DEADBUSH => false,
                        DOUBLE_PLANT => meta & 8 == 0 && !matches!(meta & 7, 2 | 3),
                        _ => true,
                    };
                    if item {
                        spawn(self);
                    }
                }
            }
        }
    }

    // --- plants ----------------------------------------------------------------

    /// `BlockBush.func_149854_a` for each bush subclass.
    pub fn bush_soil(id: u16, below: u16) -> bool {
        match id {
            DEADBUSH => matches!(below, SAND | HARDENED_CLAY | STAINED_HARDENED_CLAY | DIRT),
            WATERLILY => below == WATER,
            WHEAT | CARROTS | POTATOES => below == FARMLAND,
            // BlockMushroom.func_149854_a: any block opaque at construction.
            BROWN_MUSHROOM | RED_MUSHROOM => is_opaque_ctor(below),
            _ => matches!(below, GRASS | DIRT | FARMLAND),
        }
    }

    /// `canBlockStay` of a bush.
    pub fn bush_can_stay(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        match id {
            BROWN_MUSHROOM | RED_MUSHROOM => {
                if !(0..256).contains(&y) {
                    return false;
                }
                let below = self.block(x, y - 1, z);
                below == MYCELIUM
                    || (below == DIRT && self.meta(x, y - 1, z) == 2)
                    || (self.full_light(x, y, z) < 13 && Self::bush_soil(id, below))
            }
            WATERLILY => {
                (0..256).contains(&y)
                    && is_water_material(self.block(x, y - 1, z))
                    && self.meta(x, y - 1, z) == 0
            }
            DOUBLE_PLANT => {
                let meta = self.meta(x, y, z);
                if meta & 8 != 0 {
                    self.block(x, y - 1, z) == DOUBLE_PLANT
                } else {
                    self.block(x, y + 1, z) == DOUBLE_PLANT
                        && Self::bush_soil(id, self.block(x, y - 1, z))
                }
            }
            _ => {
                let below = self.block(x, y - 1, z);
                Self::bush_soil(id, below)
            }
        }
    }

    /// `canPlaceBlockAt` of a bush (flowers, grass, mushrooms, lily pads,
    /// dead bushes, double plants).
    pub fn bush_can_place(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        let replaceable = material(self.block(x, y, z)).replaceable;
        match id {
            BROWN_MUSHROOM | RED_MUSHROOM => replaceable && self.bush_can_stay(x, y, z, id),
            DOUBLE_PLANT => {
                replaceable
                    && Self::bush_soil(id, self.block(x, y - 1, z))
                    && self.is_air_block(x, y + 1, z)
            }
            _ => replaceable && Self::bush_soil(id, self.block(x, y - 1, z)),
        }
    }

    /// `BlockBush.func_149855_e` / `BlockDoublePlant.func_149855_e`.
    fn bush_check(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if self.bush_can_stay(x, y, z, id) {
            return;
        }
        let meta = self.meta(x, y, z);
        if id == DOUBLE_PLANT {
            if meta & 8 == 0 {
                self.drop_block_as_item(id, meta);
                if self.block(x, y + 1, z) == DOUBLE_PLANT {
                    self.set_block(x, y + 1, z, AIR, 0, SEND);
                }
            }
        } else {
            self.drop_block_as_item(id, meta);
        }
        self.set_block(x, y, z, AIR, 0, SEND);
    }

    /// `BlockReed.canPlaceBlockAt` (= `canBlockStay`).
    pub fn reed_can_stay(&mut self, x: i32, y: i32, z: i32) -> bool {
        let below = self.block(x, y - 1, z);
        below == REEDS
            || (matches!(below, GRASS | DIRT | SAND)
                && (is_water_material(self.block(x - 1, y - 1, z))
                    || is_water_material(self.block(x + 1, y - 1, z))
                    || is_water_material(self.block(x, y - 1, z - 1))
                    || is_water_material(self.block(x, y - 1, z + 1))))
    }

    /// `BlockCactus.canBlockStay`
    pub fn cactus_can_stay(&mut self, x: i32, y: i32, z: i32) -> bool {
        for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            if material(self.block(x + dx, y, z + dz)).solid {
                return false;
            }
        }
        matches!(self.block(x, y - 1, z), CACTUS | SAND)
    }

    /// `BlockSnow.canPlaceBlockAt`
    pub fn snow_can_place(&mut self, x: i32, y: i32, z: i32) -> bool {
        let below = self.block(x, y - 1, z);
        below != ICE
            && below != PACKED_ICE
            && (is_leaves_material(below)
                || (below == SNOW_LAYER && self.meta(x, y - 1, z) & 7 == 7)
                || (is_opaque_cube(below) && material(below).blocks_movement))
    }

    /// `BlockVine.func_150093_a`
    pub fn vine_support(id: u16) -> bool {
        let d = def(id);
        d.render_as_normal && d.material.blocks_movement
    }

    /// `BlockVine.func_150094_e`: drop unsupported sides; false if the vine
    /// can't stay at all.
    fn vine_update_sides(&mut self, x: i32, y: i32, z: i32) -> bool {
        const DX: [i32; 4] = [0, -1, 0, 1];
        const DZ: [i32; 4] = [1, 0, -1, 0];
        let meta = self.meta(x, y, z);
        let mut sides = meta;
        if meta > 0 {
            for d in 0..4 {
                let bit = 1u8 << d;
                if meta & bit != 0
                    && !Self::vine_support(self.block(x + DX[d], y, z + DZ[d]))
                    && (self.block(x, y + 1, z) != VINE || self.meta(x, y + 1, z) & bit == 0)
                {
                    sides &= !bit;
                }
            }
        }
        if sides == 0 && !Self::vine_support(self.block(x, y + 1, z)) {
            return false;
        }
        if sides != meta {
            self.set_meta(x, y, z, sides, SEND);
        }
        true
    }

    /// `BlockCocoa.canBlockStay`
    fn cocoa_can_stay(&mut self, x: i32, y: i32, z: i32) -> bool {
        const DX: [i32; 4] = [0, -1, 0, 1];
        const DZ: [i32; 4] = [1, 0, -1, 0];
        let d = (self.meta(x, y, z) & 3) as usize;
        let (ax, az) = (x + DX[d], z + DZ[d]);
        self.block(ax, y, az) == LOG && self.meta(ax, y, az) & 3 == 3
    }

    // --- chest, pumpkin --------------------------------------------------------

    fn chest_added(&mut self, x: i32, y: i32, z: i32) {
        self.chest_facing(x, y, z);
        let n = self.block(x, y, z - 1);
        let s = self.block(x, y, z + 1);
        let w = self.block(x - 1, y, z);
        let e = self.block(x + 1, y, z);
        if n == CHEST {
            self.chest_facing(x, y, z - 1);
        }
        if s == CHEST {
            self.chest_facing(x, y, z + 1);
        }
        if w == CHEST {
            self.chest_facing(x - 1, y, z);
        }
        if e == CHEST {
            self.chest_facing(x + 1, y, z);
        }
    }

    /// `BlockChest.func_149954_e`
    fn chest_facing(&mut self, x: i32, y: i32, z: i32) {
        let n = self.block(x, y, z - 1);
        let s = self.block(x, y, z + 1);
        let w = self.block(x - 1, y, z);
        let e = self.block(x + 1, y, z);
        let op = is_opaque_ctor;
        let facing;
        if n != CHEST && s != CHEST {
            if w != CHEST && e != CHEST {
                let mut f = 3;
                if op(n) && !op(s) {
                    f = 3;
                }
                if op(s) && !op(n) {
                    f = 2;
                }
                if op(w) && !op(e) {
                    f = 5;
                }
                if op(e) && !op(w) {
                    f = 4;
                }
                facing = f;
            } else {
                let ox = if w == CHEST { x - 1 } else { x + 1 };
                let a = self.block(ox, y, z - 1);
                let b = self.block(ox, y, z + 1);
                let mut f = 3;
                if self.meta(ox, y, z) == 2 {
                    f = 2;
                }
                if (op(n) || op(a)) && !op(s) && !op(b) {
                    f = 3;
                }
                if (op(s) || op(b)) && !op(n) && !op(a) {
                    f = 2;
                }
                facing = f;
            }
        } else {
            let oz = if n == CHEST { z - 1 } else { z + 1 };
            let a = self.block(x - 1, y, oz);
            let b = self.block(x + 1, y, oz);
            let mut f = 5;
            if self.meta(x, y, oz) == 4 {
                f = 4;
            }
            if (op(w) || op(a)) && !op(e) && !op(b) {
                f = 5;
            }
            if (op(e) || op(b)) && !op(w) && !op(a) {
                f = 4;
            }
            facing = f;
        }
        self.set_meta(x, y, z, facing, NOTIFY | SEND);
    }

    /// `BlockPumpkin.onBlockAdded`: the snow golem and iron golem patterns
    /// (the golems themselves aren't spawned).
    fn pumpkin_added(&mut self, x: i32, y: i32, z: i32) {
        if self.block(x, y - 1, z) == SNOW && self.block(x, y - 2, z) == SNOW {
            for dy in 0..3 {
                self.set_block(x, y - dy, z, AIR, 0, SEND);
            }
            for dy in 0..3 {
                self.notify_neighbors(x, y - dy, z);
            }
            for _ in 0..120 * 3 {
                self.rand.next_double();
            }
        } else if self.block(x, y - 1, z) == IRON_BLOCK && self.block(x, y - 2, z) == IRON_BLOCK {
            let along_x = self.block(x - 1, y - 1, z) == IRON_BLOCK
                && self.block(x + 1, y - 1, z) == IRON_BLOCK;
            let along_z = self.block(x, y - 1, z - 1) == IRON_BLOCK
                && self.block(x, y - 1, z + 1) == IRON_BLOCK;
            if along_x || along_z {
                let arms: [(i32, i32); 2] = if along_x {
                    [(x - 1, z), (x + 1, z)]
                } else {
                    [(x, z - 1), (x, z + 1)]
                };
                for dy in 0..3 {
                    self.set_block(x, y - dy, z, AIR, 0, SEND);
                }
                for (ax, az) in arms {
                    self.set_block(ax, y - 1, az, AIR, 0, SEND);
                }
                for _ in 0..120 * 3 {
                    self.rand.next_double();
                }
                for dy in 0..3 {
                    self.notify_neighbors(x, y - dy, z);
                }
                for (ax, az) in arms {
                    self.notify_neighbors(ax, y - 1, az);
                }
            }
        }
    }

    // --- falling blocks ----------------------------------------------------

    /// `BlockFalling.func_149831_e`
    fn can_fall_into(&mut self, x: i32, y: i32, z: i32) -> bool {
        let id = self.block(x, y, z);
        is_air(id) || id == FIRE || is_water_material(id) || is_lava_material(id)
    }

    /// `BlockFalling.func_149830_m`. Without `fallInstantly` vanilla spawns
    /// a falling-block entity; entities aren't simulated during generation,
    /// so the block stays put then (it's left for the save's ticks).
    fn fall(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if !(self.can_fall_into(x, y - 1, z) && y >= 0) {
            return;
        }
        if !self.fall_instantly {
            return;
        }
        self.set_air(x, y, z);
        let mut y = y;
        while self.can_fall_into(x, y - 1, z) && y > 0 {
            y -= 1;
        }
        if y > 0 {
            self.set_block_default(x, y, z, id);
        }
    }

    // --- liquids -------------------------------------------------------------

    /// `BlockDynamicLiquid.updateTick` called directly with the
    /// generator's random (`WorldGenLiquids`); the ticks it schedules use
    /// `World.rand`.
    pub fn flowing_liquid_tick_with(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        r: &mut JavaRandom,
    ) {
        liquid::flowing_tick(self, x, y, z, id, Some(r));
    }
}

/// The liquids' callbacks over population's world: their drops only roll
/// `World.rand`, and the fizz only rolls its pitch.
impl<S: ChunkSource> LiquidWorld for GenWorld<'_, S> {
    fn block(&mut self, x: i32, y: i32, z: i32) -> u16 {
        GenWorld::block(self, x, y, z)
    }

    fn meta(&mut self, x: i32, y: i32, z: i32) -> u8 {
        GenWorld::meta(self, x, y, z)
    }

    fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool {
        GenWorld::set_block(self, x, y, z, id, meta, flags)
    }

    fn set_meta(&mut self, x: i32, y: i32, z: i32, meta: u8, flags: u32) -> bool {
        GenWorld::set_meta(self, x, y, z, meta, flags)
    }

    fn notify_neighbors(&mut self, x: i32, y: i32, z: i32) {
        GenWorld::notify_neighbors(self, x, y, z)
    }

    fn schedule(&mut self, x: i32, y: i32, z: i32, id: u16, delay: i32) {
        GenWorld::schedule(self, x, y, z, id, delay)
    }

    fn drop_block_as_item(&mut self, _x: i32, _y: i32, _z: i32, id: u16, meta: u8) {
        GenWorld::drop_block_as_item(self, id, meta)
    }

    /// `BlockLiquid.func_149799_m`: the sound's pitch.
    fn fizz(&mut self, _x: i32, _y: i32, _z: i32) {
        self.rand.next_float();
        self.rand.next_float();
    }

    fn rand(&mut self) -> &mut JavaRandom {
        &mut self.rand
    }

    fn scratch(&mut self, lava: bool) -> &mut LiquidScratch {
        &mut self.liquids[lava as usize]
    }
}

/// `BlockLiquid.func_149738_a` in the overworld.
pub fn liquid_tick_rate(id: u16) -> i32 {
    liquid::tick_rate(id)
}
