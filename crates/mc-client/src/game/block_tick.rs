//! `Block.updateTick` of the blocks that grow, spread, melt and decay —
//! what a random tick (`WorldServer.func_147456_g`) does to grass and
//! mycelium, ice and snow, leaves, saplings, crops and their farmland,
//! stems, nether wart, cocoa, reeds, cactus, mushrooms, vines and the other
//! plants — and the marks `BlockLeaves.breakBlock` and `BlockLog.breakBlock`
//! leave for leaves to decay by.
//!
//! The light these blocks look at is the server world's:
//! `World.getBlockLightValue` darkens the sky light by the
//! `skylightSubtracted` of the tick ([`Game::server_skylight_subtracted`]).
//!
//! Bone meal (`IGrowable`) grows the same blocks with the same steps
//! ([`Game::fertilize`]).

use super::Game;
use crate::world_view::is_material;
use mc_world::LightType;
use mc_world::block::{block_by_id, drops, place};
use mc_world::r#gen::populate::trees::{BigTree, Tree, TreeWorld};
use mc_world::r#gen::populate::{features, flower};

const GRASS: u16 = 2;
const DIRT: u16 = 3;
const SAPLING: u16 = 6;
/// `Blocks.water`: still water.
const WATER: u16 = 9;
const LOG: u16 = 17;
const LEAVES: u16 = 18;
const TALLGRASS: u16 = 31;
const BROWN_MUSHROOM: u16 = 39;
const WHEAT: u16 = 59;
const FARMLAND: u16 = 60;
const PUMPKIN: u16 = 86;
const MELON_BLOCK: u16 = 103;
const PUMPKIN_STEM: u16 = 104;
const MELON_STEM: u16 = 105;
const VINE: u16 = 106;
const CARROTS: u16 = 141;
const POTATOES: u16 = 142;
const LEAVES2: u16 = 161;
const LOG2: u16 = 162;
const DOUBLE_PLANT: u16 = 175;

/// `Direction.offsetX` / `offsetZ` (south, west, north, east).
const DIR_X: [i32; 4] = [0, -1, 0, 1];
const DIR_Z: [i32; 4] = [1, 0, -1, 0];

/// `Direction.facingToDirection`
const FACING_TO_DIRECTION: [usize; 6] = [0, 0, 2, 0, 1, 3];

/// `World.isAirBlock` for a block id (unknown ids are air, as
/// `Block.getBlockById` answers).
fn is_air(id: u16) -> bool {
    block_by_id(id).is_none_or(|d| d.material.name == "air")
}

/// `BlockVine.func_150093_a` for a block id.
fn vine_support(id: u16) -> bool {
    block_by_id(id).is_some_and(place::vine_support)
}

/// The game's world as a sapling's tree (`BlockSapling.func_149878_d`) or
/// bone meal's big mushroom (`BlockMushroom.func_149884_c`) grows in it.
struct GrowthWorld<'a> {
    game: &'a mut Game,
    /// `WorldGenerator.doBlockNotify`
    notify: bool,
}

impl TreeWorld for GrowthWorld<'_> {
    fn block(&mut self, x: i32, y: i32, z: i32) -> u16 {
        self.game.world.block(x, y, z)
    }

    fn is_air_block(&mut self, x: i32, y: i32, z: i32) -> bool {
        is_air(self.game.world.block(x, y, z))
    }

    fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool {
        self.game.set_block_flags(x, y, z, id, meta, flags as u8)
    }

    fn notifies(&self) -> bool {
        self.notify
    }
}

impl Game {
    /// `World.getBlockLightValue` on the server world.
    fn server_light(&self, x: i32, y: i32, z: i32) -> i32 {
        self.world
            .block_light_value(x, y, z, self.server_skylight_subtracted)
    }

    /// `World.isAirBlock`
    pub(super) fn is_air_block(&self, x: i32, y: i32, z: i32) -> bool {
        is_air(self.world.block(x, y, z))
    }

    /// `Block.updateTick` of the blocks this module ports; `false` for any
    /// other block.
    pub(super) fn plant_update_tick(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        let Some(def) = block_by_id(id) else {
            return false;
        };
        match def.class {
            "BlockGrass" | "BlockMycelium" => self.grass_tick(x, y, z, id),
            "BlockIce" => self.ice_tick(x, y, z, id),
            "BlockSnow" | "BlockSnowBlock" => self.snow_tick(x, y, z, id),
            "BlockOldLeaf" | "BlockNewLeaf" => self.leaves_tick(x, y, z, id),
            "BlockSapling" => self.sapling_tick(x, y, z),
            "BlockCrops" | "BlockCarrot" | "BlockPotato" => self.crops_tick(x, y, z, id),
            "BlockFarmland" => self.farmland_tick(x, y, z),
            "BlockStem" => self.stem_tick(x, y, z, id),
            "BlockNetherWart" => self.nether_wart_tick(x, y, z),
            "BlockCocoa" => self.cocoa_tick(x, y, z),
            "BlockMushroom" => self.mushroom_tick(x, y, z, id),
            "BlockReed" => self.reed_tick(x, y, z, id),
            "BlockCactus" => self.cactus_tick(x, y, z, id),
            "BlockVine" => self.vine_tick(x, y, z),
            // BlockBush.updateTick
            "BlockFlower" | "BlockTallGrass" | "BlockDeadBush" | "BlockLilyPad"
            | "BlockDoublePlant" => self.check_and_drop(x, y, z),
            _ => return false,
        }
        true
    }

    /// The support test of the block's `onNeighborBlockChange`, made now —
    /// for plants `BlockBush.func_149855_e`: one that can't stay drops and
    /// leaves air (flags 2).
    fn check_and_drop(&mut self, x: i32, y: i32, z: i32) {
        for step in self.on_neighbor_block_change(x, y, z) {
            if let Some((x, y, z)) = self.apply_neighbor_step(step) {
                self.notify_neighbors(x, y, z);
            }
        }
    }

    // --- Grass, ice and snow ------------------------------------------------

    /// `BlockGrass.updateTick` and `BlockMycelium.updateTick`: in light
    /// below 4 under a block that lets little light through (opacity above
    /// 2) it turns to dirt; in light 9 or more it spreads to four random
    /// spots around it, onto plain dirt with light 4 or more above and
    /// nothing above that lets little light through.
    fn grass_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let opacity = |g: &Game, x: i32, y: i32, z: i32| {
            g.world.def(x, y, z).map_or(0, |d| d.light_opacity as i32)
        };
        if self.server_light(x, y + 1, z) < 4 && opacity(self, x, y + 1, z) > 2 {
            self.set_block(x, y, z, DIRT, 0);
        } else if self.server_light(x, y + 1, z) >= 9 {
            for _ in 0..4 {
                let tx = x + self.rand.next_int_bounded(3) - 1;
                let ty = y + self.rand.next_int_bounded(5) - 3;
                let tz = z + self.rand.next_int_bounded(3) - 1;
                if self.world.block(tx, ty, tz) == DIRT
                    && self.world.metadata(tx, ty, tz) == 0
                    && self.server_light(tx, ty + 1, tz) >= 4
                    && opacity(self, tx, ty + 1, tz) <= 2
                {
                    self.set_block(tx, ty, tz, id, 0);
                }
            }
        }
    }

    /// `BlockIce.updateTick`: in block light above 11 less the ice's own
    /// opacity (3), it melts into water — in the Nether it is just gone.
    fn ice_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let opacity = block_by_id(id).map_or(0, |d| d.light_opacity as i32);
        if self.world.saved_light_value(LightType::Block, x, y, z) <= 11 - opacity {
            return;
        }
        if self.is_hell() {
            self.set_block(x, y, z, 0, 0);
            return;
        }
        let meta = self.world.metadata(x, y, z);
        self.drop_block(x, y, z, id, meta);
        self.set_block(x, y, z, WATER, 0);
    }

    /// `BlockSnow.updateTick` and `BlockSnowBlock.updateTick`: in block
    /// light above 11 the snow melts away (a snow block leaves its four
    /// snowballs).
    fn snow_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if self.world.saved_light_value(LightType::Block, x, y, z) > 11 {
            let meta = self.world.metadata(x, y, z);
            self.drop_block(x, y, z, id, meta);
            self.set_block(x, y, z, 0, 0);
        }
    }

    // --- Leaves -------------------------------------------------------------

    /// `BlockLeaves.breakBlock` and `BlockLog.breakBlock` of the block `old`
    /// that a change at `(x, y, z)` replaced: the leaves within 1 of a leaf,
    /// or 4 of a log, are marked to look for a log (metadata bit 8, flags
    /// 4), if the chunks around are loaded. (Marking a marked leaf again
    /// changes nothing.) Vanilla writes the new block's metadata after
    /// `breakBlock`, so the position itself keeps the metadata it was set
    /// with.
    pub(super) fn mark_leaves_around(&mut self, x: i32, y: i32, z: i32, old: u16) {
        let r = match old {
            LEAVES | LEAVES2 => 1,
            LOG | LOG2 => 4,
            _ => return,
        };
        let edge = r + 1;
        if !self.world.check_chunks_exist(
            x - edge,
            y - edge,
            z - edge,
            x + edge,
            y + edge,
            z + edge,
        ) {
            return;
        }
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    let (px, py, pz) = (x + dx, y + dy, z + dz);
                    if (dx, dy, dz) == (0, 0, 0)
                        || !is_material(self.world.def(px, py, pz), "leaves")
                    {
                        continue;
                    }
                    let meta = self.world.metadata(px, py, pz);
                    if meta & 8 == 0 {
                        self.set_metadata_flags(px, py, pz, meta | 8, 4);
                    }
                }
            }
        }
    }

    /// `BlockLeaves.updateTick`: marked leaves (bit 8) that no player placed
    /// (bit 4) look for a log up to 4 steps away through other leaves.
    /// Leaves that find one are unmarked; the others decay
    /// (`func_150126_e`: they drop what leaves drop and turn to air, which
    /// marks the leaves around them).
    ///
    /// Each kind of leaves keeps the distances in an array of its own
    /// (`field_150128_a`), which is not refilled while the chunks within 5
    /// aren't all loaded: the leaf then goes by the last distance it held.
    fn leaves_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        const N: usize = 11;
        let meta = self.world.metadata(x, y, z);
        if meta & 8 == 0 || meta & 4 != 0 {
            return;
        }
        let kind = usize::from(id == LEAVES2);
        if self
            .world
            .check_chunks_exist(x - 5, y - 5, z - 5, x + 5, y + 5, z + 5)
        {
            // The 9×9×9 cube around the leaf, in a border no pass reaches.
            let at = |dx: i32, dy: i32, dz: i32| {
                ((dx + 5) as usize * N + (dy + 5) as usize) * N + (dz + 5) as usize
            };
            let mut dist = [0i32; N * N * N];
            for dx in -4..=4 {
                for dy in -4..=4 {
                    for dz in -4..=4 {
                        let b = self.world.block(x + dx, y + dy, z + dz);
                        dist[at(dx, dy, dz)] = if b == LOG || b == LOG2 {
                            0
                        } else if is_material(block_by_id(b), "leaves") {
                            -2
                        } else {
                            -1
                        };
                    }
                }
            }
            for pass in 1..=4 {
                for dx in -4..=4 {
                    for dy in -4..=4 {
                        for dz in -4..=4 {
                            if dist[at(dx, dy, dz)] != pass - 1 {
                                continue;
                            }
                            for (ox, oy, oz) in [
                                (-1, 0, 0),
                                (1, 0, 0),
                                (0, -1, 0),
                                (0, 1, 0),
                                (0, 0, -1),
                                (0, 0, 1),
                            ] {
                                let n = at(dx + ox, dy + oy, dz + oz);
                                if dist[n] == -2 {
                                    dist[n] = pass;
                                }
                            }
                        }
                    }
                }
            }
            self.leaves_distance[kind] = dist[at(0, 0, 0)];
        }
        if self.leaves_distance[kind] >= 0 {
            self.set_metadata_flags(x, y, z, meta & !8, 4);
        } else {
            self.drop_block(x, y, z, id, meta);
            self.set_block(x, y, z, 0, 0);
        }
    }

    // --- Saplings -----------------------------------------------------------

    /// `BlockSapling.updateTick`
    fn sapling_tick(&mut self, x: i32, y: i32, z: i32) {
        self.check_and_drop(x, y, z);
        if self.server_light(x, y + 1, z) >= 9 && self.rand.next_int_bounded(7) == 0 {
            self.grow_sapling(x, y, z);
        }
    }

    /// `BlockSapling.func_149879_c`: a sapling's first step marks it
    /// (metadata bit 8), the next grows its tree.
    pub(super) fn grow_sapling(&mut self, x: i32, y: i32, z: i32) {
        let meta = self.world.metadata(x, y, z);
        if meta & 8 == 0 {
            self.set_metadata_flags(x, y, z, meta | 8, 4);
        } else {
            self.grow_tree(x, y, z);
        }
    }

    /// `BlockSapling.func_149880_a` for the four saplings of a 2×2 square:
    /// the offset of the first square of saplings of `kind` holding
    /// `(x, y, z)`, trying the corners in vanilla's order.
    fn sapling_square(&self, x: i32, y: i32, z: i32, kind: u8) -> Option<(i32, i32)> {
        let is = |px: i32, pz: i32| {
            self.world.block(px, y, pz) == SAPLING && self.world.metadata(px, y, pz) & 7 == kind
        };
        for dx in [0, -1] {
            for dz in [0, -1] {
                let (sx, sz) = (x + dx, z + dz);
                if is(sx, sz) && is(sx + 1, sz) && is(sx, sz + 1) && is(sx + 1, sz + 1) {
                    return Some((dx, dz));
                }
            }
        }
        None
    }

    /// `BlockSapling.func_149878_d`: the tree of the sapling's kind — a
    /// giant one from a 2×2 square of spruce, jungle or dark oak saplings,
    /// which dark oak needs — grows from it, the saplings set to air first
    /// (flags 4) and back if the tree finds no room.
    fn grow_tree(&mut self, x: i32, y: i32, z: i32) {
        let kind = self.world.metadata(x, y, z) & 7;
        let mut tree = if self.rand.next_int_bounded(10) == 0 {
            Tree::Big(0)
        } else {
            Tree::OAK
        };
        // WorldGenMegaPineTree is the one sapling tree made with
        // doBlockNotify false.
        let mut notify = true;
        let mut square = None;
        match kind {
            1 => {
                square = self.sapling_square(x, y, z, 1);
                tree = if square.is_some() {
                    notify = false;
                    Tree::MegaPine {
                        tall: self.rand.next_boolean(),
                    }
                } else {
                    Tree::Taiga2
                };
            }
            2 => tree = Tree::Birch { tall: false },
            3 => {
                square = self.sapling_square(x, y, z, 3);
                tree = if square.is_some() {
                    Tree::MegaJungle {
                        base: 10,
                        extra: 20,
                        wood: 3,
                        leaves: 3,
                    }
                } else {
                    Tree::Oak {
                        min_height: 4 + self.rand.next_int_bounded(7),
                        wood: 3,
                        leaves: 3,
                        vines: false,
                    }
                };
            }
            4 => tree = Tree::Savanna,
            5 => {
                square = self.sapling_square(x, y, z, 5);
                if square.is_none() {
                    return;
                }
                tree = Tree::Canopy;
            }
            _ => {}
        }
        let (dx, dz) = square.unwrap_or((0, 0));
        let saplings: &[(i32, i32)] = if square.is_some() {
            &[(0, 0), (1, 0), (0, 1), (1, 1)]
        } else {
            &[(0, 0)]
        };
        for &(ox, oz) in saplings {
            self.set_block_flags(x + dx + ox, y, z + dz + oz, 0, 0, 4);
        }
        // The generator draws from World.rand. The block callbacks its
        // changes may set off (a cactus beside new leaves breaking) draw
        // from a copy of it, as one random can't be lent to both.
        let mut rand = self.rand.clone();
        let grown = tree.generate(
            &mut GrowthWorld { game: self, notify },
            &mut BigTree::default(),
            &mut rand,
            x + dx,
            y,
            z + dz,
        );
        self.rand = rand;
        if !grown {
            for &(ox, oz) in saplings {
                self.set_block_flags(x + dx + ox, y, z + dz + oz, SAPLING, kind, 4);
            }
        }
    }

    // --- Crops, farmland and stems -------------------------------------------

    /// `BlockCrops.func_149864_n` (`BlockStem.func_149875_n` is the same): 1,
    /// plus 1 for the farmland below (3 if it is wet) and a quarter of that
    /// for each farmland block around it; halved where the same plant grows
    /// on a diagonal or in two crossing rows.
    fn growth_rate(&self, x: i32, y: i32, z: i32, id: u16) -> f32 {
        let is = |dx: i32, dz: i32| self.world.block(x + dx, y, z + dz) == id;
        let row_x = is(-1, 0) || is(1, 0);
        let row_z = is(0, -1) || is(0, 1);
        let diagonal = is(-1, -1) || is(1, -1) || is(1, 1) || is(-1, 1);
        let mut rate = 1.0f32;
        for px in x - 1..=x + 1 {
            for pz in z - 1..=z + 1 {
                let mut soil = 0.0f32;
                if self.world.block(px, y - 1, pz) == FARMLAND {
                    soil = 1.0;
                    if self.world.metadata(px, y - 1, pz) > 0 {
                        soil = 3.0;
                    }
                }
                if px != x || pz != z {
                    soil /= 4.0;
                }
                rate += soil;
            }
        }
        if diagonal || row_x && row_z {
            rate /= 2.0;
        }
        rate
    }

    /// `BlockCrops.updateTick` (wheat, carrots and potatoes): the plant
    /// test, then in light 9 or more a 1 in `25 / rate + 1` chance to grow
    /// a stage (of 8).
    fn crops_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        self.check_and_drop(x, y, z);
        if self.server_light(x, y + 1, z) < 9 {
            return;
        }
        let meta = self.world.metadata(x, y, z);
        if meta < 7 {
            let rate = self.growth_rate(x, y, z, id);
            if self.rand.next_int_bounded((25.0 / rate) as i32 + 1) == 0 {
                self.set_metadata_flags(x, y, z, meta + 1, 2);
            }
        }
    }

    /// `BlockFarmland.updateTick`: with water within 4 across and 1 up, or
    /// rain falling on it, the farmland is wet (metadata 7); otherwise it
    /// dries a step at a time, and dry farmland with no crop on it turns to
    /// dirt.
    fn farmland_tick(&mut self, x: i32, y: i32, z: i32) {
        let raining = self.weather.is_raining();
        let wet = self.water_near_farmland(x, y, z)
            || self.world.can_lightning_strike_at(x, y + 1, z, raining);
        if wet {
            self.set_metadata_flags(x, y, z, 7, 2);
            return;
        }
        let meta = self.world.metadata(x, y, z);
        if meta > 0 {
            self.set_metadata_flags(x, y, z, meta - 1, 2);
        } else if !matches!(
            self.world.block(x, y + 1, z),
            WHEAT | MELON_STEM | PUMPKIN_STEM | POTATOES | CARROTS
        ) {
            // func_149822_e found no crop.
            self.set_block(x, y, z, DIRT, 0);
        }
    }

    /// `BlockFarmland.func_149821_m`: water within 4 across, at the
    /// farmland's level or one above.
    fn water_near_farmland(&self, x: i32, y: i32, z: i32) -> bool {
        (x - 4..=x + 4).any(|px| {
            (y..=y + 1).any(|py| {
                (z - 4..=z + 4).any(|pz| is_material(self.world.def(px, py, pz), "water"))
            })
        })
    }

    /// `BlockStem.updateTick`: the plant test, then in light 9 or more a 1
    /// in `25 / rate + 1` chance to grow a stage, or once grown to put a
    /// pumpkin or melon on a free side over farmland, dirt or grass, unless
    /// one is already beside it.
    fn stem_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        self.check_and_drop(x, y, z);
        if self.server_light(x, y + 1, z) < 9 {
            return;
        }
        let rate = self.growth_rate(x, y, z, id);
        if self.rand.next_int_bounded((25.0 / rate) as i32 + 1) != 0 {
            return;
        }
        let meta = self.world.metadata(x, y, z);
        if meta < 7 {
            self.set_metadata_flags(x, y, z, meta + 1, 2);
            return;
        }
        // field_149877_a
        let fruit = if id == PUMPKIN_STEM {
            PUMPKIN
        } else {
            MELON_BLOCK
        };
        if [(-1, 0), (1, 0), (0, -1), (0, 1)]
            .iter()
            .any(|&(dx, dz)| self.world.block(x + dx, y, z + dz) == fruit)
        {
            return;
        }
        let (fx, fz) = match self.rand.next_int_bounded(4) {
            0 => (x - 1, z),
            1 => (x + 1, z),
            2 => (x, z - 1),
            _ => (x, z + 1),
        };
        let soil = self.world.block(fx, y - 1, fz);
        if self.is_air_block(fx, y, fz) && matches!(soil, FARMLAND | DIRT | GRASS) {
            self.set_block(fx, y, fz, fruit, 0);
        }
    }

    /// `BlockNetherWart.updateTick`: a 1 in 10 chance to grow a stage (of
    /// 4), then the plant test.
    fn nether_wart_tick(&mut self, x: i32, y: i32, z: i32) {
        let meta = self.world.metadata(x, y, z);
        if meta < 3 && self.rand.next_int_bounded(10) == 0 {
            self.set_metadata_flags(x, y, z, meta + 1, 2);
        }
        self.check_and_drop(x, y, z);
    }

    /// `BlockCocoa.updateTick`: a pod off its jungle log drops; one on it
    /// has a 1 in 5 chance to grow a stage (of 3).
    fn cocoa_tick(&mut self, x: i32, y: i32, z: i32) {
        if !place::can_block_stay(&self.world, x, y, z) {
            self.check_and_drop(x, y, z);
        } else if self.rand.next_int_bounded(5) == 0 {
            let meta = self.world.metadata(x, y, z);
            // func_149987_c
            let age = (meta & 12) >> 2;
            if age < 2 {
                self.set_metadata_flags(x, y, z, (age + 1) << 2 | meta & 3, 2);
            }
        }
    }

    // --- Mushrooms, reeds, cactus and vines -----------------------------------

    /// `BlockMushroom.canBlockStay`, with the light it asks for.
    pub(super) fn mushroom_can_stay(&self, x: i32, y: i32, z: i32) -> bool {
        place::mushroom_can_stay(
            &self.world,
            x,
            y,
            z,
            self.world.full_block_light_value(x, y, z),
        )
    }

    /// `BlockMushroom.updateTick`: a 1 in 25 chance to spread, unless there
    /// are five of the same mushroom within 4 across and 1 up or down. The
    /// new one goes up to five random hops away, where a mushroom can stay.
    fn mushroom_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if self.rand.next_int_bounded(25) != 0 {
            return;
        }
        let mut left = 5;
        for px in x - 4..=x + 4 {
            for pz in z - 4..=z + 4 {
                for py in y - 1..=y + 1 {
                    if self.world.block(px, py, pz) == id {
                        left -= 1;
                        if left <= 0 {
                            return;
                        }
                    }
                }
            }
        }
        let (mut x, mut y, mut z) = (x, y, z);
        let hop = |g: &mut Game, x: i32, y: i32, z: i32| {
            let nx = x + g.rand.next_int_bounded(3) - 1;
            let ny = y + g.rand.next_int_bounded(2) - g.rand.next_int_bounded(2);
            let nz = z + g.rand.next_int_bounded(3) - 1;
            (nx, ny, nz)
        };
        let (mut nx, mut ny, mut nz) = hop(self, x, y, z);
        for _ in 0..4 {
            if self.is_air_block(nx, ny, nz) && self.mushroom_can_stay(nx, ny, nz) {
                (x, y, z) = (nx, ny, nz);
            }
            (nx, ny, nz) = hop(self, x, y, z);
        }
        if self.is_air_block(nx, ny, nz) && self.mushroom_can_stay(nx, ny, nz) {
            self.set_block_flags(nx, ny, nz, id, 0, 2);
        }
    }

    /// `BlockReed.updateTick`: reeds that stand on reeds or can stay
    /// (`func_150170_e` drops the others) grow.
    fn reed_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if self.world.block(x, y - 1, z) == id || self.reed_stays(x, y, z) {
            self.grow_column(x, y, z, id);
        }
    }

    /// `BlockReed.func_150170_e`: reeds that can't stay drop and leave air.
    fn reed_stays(&mut self, x: i32, y: i32, z: i32) -> bool {
        if place::can_block_stay(&self.world, x, y, z) {
            return true;
        }
        let (id, meta) = (self.world.block(x, y, z), self.world.metadata(x, y, z));
        self.drop_block(x, y, z, id, meta);
        self.set_block(x, y, z, 0, 0);
        false
    }

    /// `BlockCactus.updateTick`
    fn cactus_tick(&mut self, x: i32, y: i32, z: i32, id: u16) {
        if self.grow_column(x, y, z, id) {
            // this.onNeighborBlockChange for the new block: it breaks if
            // something is beside it.
            self.check_and_drop(x, y + 1, z);
        }
    }

    /// The growth reeds and cactus share: under air, in a column of fewer
    /// than three, the age (metadata) counts up to 15; then the block above
    /// grows and the age starts over. Returns whether a block grew.
    fn grow_column(&mut self, x: i32, y: i32, z: i32, id: u16) -> bool {
        if !self.is_air_block(x, y + 1, z) {
            return false;
        }
        let mut height = 1;
        while self.world.block(x, y - height, z) == id {
            height += 1;
        }
        if height >= 3 {
            return false;
        }
        let meta = self.world.metadata(x, y, z);
        if meta == 15 {
            self.set_block(x, y + 1, z, id, 0);
            self.set_metadata_flags(x, y, z, 0, 4);
            true
        } else {
            self.set_metadata_flags(x, y, z, meta + 1, 4);
            false
        }
    }

    /// `BlockVine.updateTick`: a 1 in 4 chance to spread in a random
    /// direction — up onto the sides that have a block to hang on, around a
    /// corner or onto a block beside it, or down — unless there are five
    /// vines within 4 across and 1 up or down (only growing down and
    /// taking a side of the block it is on are left then).
    fn vine_tick(&mut self, x: i32, y: i32, z: i32) {
        if self.rand.next_int_bounded(4) != 0 {
            return;
        }
        let mut crowded = false;
        let mut left = 5;
        'count: for px in x - 4..=x + 4 {
            for pz in z - 4..=z + 4 {
                for py in y - 1..=y + 1 {
                    if self.world.block(px, py, pz) == VINE {
                        left -= 1;
                        if left <= 0 {
                            crowded = true;
                            break 'count;
                        }
                    }
                }
            }
        }
        let meta = self.world.metadata(x, y, z) as i32;
        let facing = self.rand.next_int_bounded(6) as usize;
        let dir = FACING_TO_DIRECTION[facing];
        if facing == 1 && y < 255 && self.is_air_block(x, y + 1, z) {
            if crowded {
                return;
            }
            let mut sides = self.rand.next_int_bounded(16) & meta;
            if sides > 0 {
                for d in 0..4 {
                    if !vine_support(self.world.block(x + DIR_X[d], y + 1, z + DIR_Z[d])) {
                        sides &= !(1 << d);
                    }
                }
                if sides > 0 {
                    self.set_block_flags(x, y + 1, z, VINE, sides as u8, 2);
                }
            }
        } else if (2..=5).contains(&facing) && meta & (1 << dir) == 0 {
            if crowded {
                return;
            }
            let (ax, az) = (x + DIR_X[dir], z + DIR_Z[dir]);
            match self.world.def(ax, y, az) {
                beside if beside.is_none_or(|d| d.material.name == "air") => {
                    let cw = (dir + 1) & 3;
                    let ccw = (dir + 3) & 3;
                    let block = |g: &Game, x: i32, z: i32| g.world.block(x, y, z);
                    let toward = (dir + 2) & 3;
                    if meta & (1 << cw) != 0
                        && vine_support(block(self, ax + DIR_X[cw], az + DIR_Z[cw]))
                    {
                        self.set_block_flags(ax, y, az, VINE, 1 << cw, 2);
                    } else if meta & (1 << ccw) != 0
                        && vine_support(block(self, ax + DIR_X[ccw], az + DIR_Z[ccw]))
                    {
                        self.set_block_flags(ax, y, az, VINE, 1 << ccw, 2);
                    } else if meta & (1 << cw) != 0
                        && self.is_air_block(ax + DIR_X[cw], y, az + DIR_Z[cw])
                        && vine_support(block(self, x + DIR_X[cw], z + DIR_Z[cw]))
                    {
                        self.set_block_flags(
                            ax + DIR_X[cw],
                            y,
                            az + DIR_Z[cw],
                            VINE,
                            1 << toward,
                            2,
                        );
                    } else if meta & (1 << ccw) != 0
                        && self.is_air_block(ax + DIR_X[ccw], y, az + DIR_Z[ccw])
                        && vine_support(block(self, x + DIR_X[ccw], z + DIR_Z[ccw]))
                    {
                        self.set_block_flags(
                            ax + DIR_X[ccw],
                            y,
                            az + DIR_Z[ccw],
                            VINE,
                            1 << toward,
                            2,
                        );
                    } else if vine_support(self.world.block(ax, y + 1, az)) {
                        self.set_block_flags(ax, y, az, VINE, 0, 2);
                    }
                }
                Some(d) if d.material.opaque && d.render_as_normal => {
                    self.set_metadata_flags(x, y, z, (meta | 1 << dir) as u8, 2);
                }
                _ => {}
            }
        } else if y > 1 {
            let below = self.world.block(x, y - 1, z);
            if is_air(below) {
                let sides = self.rand.next_int_bounded(16) & meta;
                if sides > 0 {
                    self.set_block_flags(x, y - 1, z, VINE, sides as u8, 2);
                }
            } else if below == VINE {
                let sides = self.rand.next_int_bounded(16) & meta;
                let below_meta = self.world.metadata(x, y - 1, z) as i32;
                if below_meta != below_meta | sides {
                    self.set_metadata_flags(x, y - 1, z, (below_meta | sides) as u8, 2);
                }
            }
        }
    }

    // --- Bone meal ------------------------------------------------------------

    /// `ItemDye.func_150919_a` on the server world, for a block that takes
    /// bone meal ([`place::can_fertilize`]): `IGrowable.func_149852_a`, the
    /// chance it does anything, then `func_149853_b`, the growth — both
    /// with `World.rand`.
    pub(super) fn fertilize(&mut self, x: i32, y: i32, z: i32) {
        let id = self.world.block(x, y, z);
        let Some(def) = block_by_id(id) else {
            return;
        };
        let meta = self.world.metadata(x, y, z);
        match def.class {
            // 45 %, then func_149879_c: the mark, or the tree.
            "BlockSapling" => {
                if (self.rand.next_float() as f64) < 0.45 {
                    self.grow_sapling(x, y, z);
                }
            }
            // BlockCrops.func_149863_m, BlockStem.func_149874_m: two to five
            // stages (getRandomIntegerInRange(rand, 2, 5)), up to grown.
            "BlockCrops" | "BlockCarrot" | "BlockPotato" | "BlockStem" => {
                let stage = (meta as i32 + self.rand.next_int_bounded(4) + 2).min(7);
                self.set_metadata_flags(x, y, z, stage as u8, 2);
            }
            "BlockCocoa" => {
                let age = (meta & 12) >> 2;
                self.set_metadata_flags(x, y, z, (age + 1) << 2 | meta & 3, 2);
            }
            "BlockGrass" => self.grass_bone_meal(x, y, z),
            // 40 %, then func_149884_c.
            "BlockMushroom" => {
                if (self.rand.next_float() as f64) < 0.4 {
                    self.grow_big_mushroom(x, y, z, id);
                }
            }
            // A fern grows into a large fern, grass into double tall grass,
            // set as BlockDoublePlant.func_149889_c does (flags 2).
            "BlockTallGrass" => {
                let kind = if meta == 2 { 3 } else { 2 };
                if place::can_place_block_at(&self.world, DOUBLE_PLANT, x, y, z) {
                    self.set_block_flags(x, y, z, DOUBLE_PLANT, kind, 2);
                    self.set_block_flags(x, y + 1, z, DOUBLE_PLANT, 8, 2);
                }
            }
            // A double flower drops a copy of itself (dropBlockAsItem_do;
            // func_149885_e: the top half goes by the bottom's kind).
            "BlockDoublePlant" => {
                let kind = if meta & 8 == 0 {
                    meta & 7
                } else {
                    self.world.metadata(x, y - 1, z) & 7
                };
                if self.do_tile_drops {
                    let at = drops::drop_position(x, y, z, &mut self.rand);
                    let harvest = drops::Harvest {
                        drops: vec![drops::BlockDrop {
                            item: DOUBLE_PLANT,
                            count: 1,
                            damage: kind as i32,
                        }],
                        ..Default::default()
                    };
                    self.spawn_harvest(x, y, z, (harvest, vec![at]));
                }
            }
            _ => {}
        }
    }

    /// `BlockGrass.func_149853_b`: 128 tries, the n-th a random walk of
    /// `n / 16` steps from the block above, each step onto a block over
    /// grass that isn't a normal cube. Where a whole walk ends in air, tall
    /// grass grows 7 times in 8, else the biome's flower
    /// (`func_150572_a`) — where it can stay (flags 3).
    fn grass_bone_meal(&mut self, x: i32, y: i32, z: i32) {
        for n in 0..128 {
            let (mut px, mut py, mut pz) = (x, y + 1, z);
            let mut walked = true;
            for _ in 0..n / 16 {
                px += self.rand.next_int_bounded(3) - 1;
                py += (self.rand.next_int_bounded(3) - 1) * self.rand.next_int_bounded(3) / 2;
                pz += self.rand.next_int_bounded(3) - 1;
                if self.world.block(px, py - 1, pz) != GRASS
                    || place::is_block_normal_cube(&self.world, px, py, pz)
                {
                    walked = false;
                    break;
                }
            }
            if !walked || !self.is_air_block(px, py, pz) {
                continue;
            }
            let (block, meta) = if self.rand.next_int_bounded(8) != 0 {
                (TALLGRASS, 1)
            } else {
                flower(self.world.biome_id(px, pz), &mut self.rand, px, pz)
            };
            if place::can_block_stay_as(&self.world, block, px, py, pz) {
                self.set_block(px, py, pz, block, meta);
            }
        }
    }

    /// `BlockMushroom.func_149884_c`: the mushroom makes way for a big
    /// mushroom of its colour (`new WorldGenBigMushroom(type)`, which
    /// notifies) and comes back if that finds no room.
    fn grow_big_mushroom(&mut self, x: i32, y: i32, z: i32, id: u16) {
        let meta = self.world.metadata(x, y, z);
        self.set_block(x, y, z, 0, 0);
        let kind = if id == BROWN_MUSHROOM { 0 } else { 1 };
        // As for trees: the generator draws from World.rand, the callbacks
        // of its changes from a copy.
        let mut rand = self.rand.clone();
        let grown = features::big_mushroom(
            &mut GrowthWorld {
                game: self,
                notify: true,
            },
            &mut rand,
            kind,
            x,
            y,
            z,
        );
        self.rand = rand;
        if !grown {
            self.set_block_flags(x, y, z, id, meta, 3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::player::PlayerEntity;
    use crate::game::TickInput;
    use crate::player::{GameType, PlayerState};
    use crate::world_view::ClientWorld;
    use mc_core::JavaRandom;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;
    use std::ops::RangeInclusive;

    const STONE: u16 = 1;
    const SAND: u16 = 12;
    const GLASS: u16 = 20;
    const YELLOW_FLOWER: u16 = 37;
    const RED_FLOWER: u16 = 38;
    const RED_MUSHROOM: u16 = 40;
    const SNOW_LAYER: u16 = 78;
    const ICE: u16 = 79;
    const CACTUS: u16 = 81;
    const REEDS: u16 = 83;
    const SOUL_SAND: u16 = 88;
    const GLOWSTONE: u16 = 89;
    const BROWN_MUSHROOM_BLOCK: u16 = 99;
    const MYCELIUM: u16 = 110;
    const NETHER_WART: u16 = 115;
    const COCOA: u16 = 127;

    /// A survival game at noon on stone up to y = 63 (chunks −2 to 2), the
    /// player at (8.5, 64, 8.5), `World.rand` seeded.
    fn game() -> Game {
        let mut world = ClientWorld::new();
        for cx in -2..=2 {
            for cz in -2..=2 {
                let mut c = Chunk::new(cx, cz, true);
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 60..64 {
                            c.set_block(x, y, z, STONE as u32, 0, &VanillaBlocks);
                        }
                    }
                }
                c.generate_skylight_map(&VanillaBlocks);
                world.insert(c);
            }
        }
        let mut entity = PlayerEntity::new();
        entity.place(8.5, 64.0, 8.5, 0.0, 90.0);
        let mut g = Game::new(world, PlayerState::new(GameType::Survival), entity, 0, 6000);
        assert_eq!(g.server_skylight_subtracted, 0, "noon");
        g.rand = JavaRandom::new(1);
        g
    }

    /// How many of the block `id` a layer holds.
    fn count(g: &Game, id: u16, xs: RangeInclusive<i32>, y: i32, zs: RangeInclusive<i32>) -> usize {
        xs.flat_map(|x| zs.clone().map(move |z| (x, z)))
            .filter(|&(x, z)| g.world.block(x, y, z) == id)
            .count()
    }

    /// How many of an item lie on the ground.
    fn dropped(g: &Game, name: &str) -> i32 {
        g.items
            .iter()
            .filter(|i| i.stack.item.name == name)
            .map(|i| i.stack.size)
            .sum()
    }

    #[test]
    fn grass_spreads_onto_lit_dirt_and_dies_under_stone() {
        let mut g = game();
        for x in 3..=5 {
            for z in 3..=5 {
                g.set_block(x, 63, z, DIRT, 0);
            }
        }
        // Coarse dirt (metadata 1) takes no grass.
        g.set_block(5, 63, 5, DIRT, 1);
        g.set_block(4, 63, 4, GRASS, 0);
        for _ in 0..100 {
            g.update_tick(4, 63, 4, GRASS);
        }
        assert!(count(&g, GRASS, 3..=5, 63, 3..=5) > 2);
        assert_eq!(
            (g.world.block(5, 63, 5), g.world.metadata(5, 63, 5)),
            (DIRT, 1)
        );
        // Glass lets the light through, stone doesn't.
        g.set_block(4, 64, 4, GLASS, 0);
        g.update_tick(4, 63, 4, GRASS);
        assert_eq!(g.world.block(4, 63, 4), GRASS);
        g.set_block(4, 64, 4, STONE, 0);
        g.update_tick(4, 63, 4, GRASS);
        assert_eq!(g.world.block(4, 63, 4), DIRT);
    }

    #[test]
    fn ice_and_snow_melt_beside_a_light() {
        let mut g = game();
        g.set_block(4, 64, 4, ICE, 0);
        g.set_block(6, 64, 4, SNOW_LAYER, 0);
        // Daylight doesn't count, only block light.
        g.update_tick(4, 64, 4, ICE);
        g.update_tick(6, 64, 4, SNOW_LAYER);
        assert_eq!(g.world.block(4, 64, 4), ICE);
        assert_eq!(g.world.block(6, 64, 4), SNOW_LAYER);
        g.set_block(5, 64, 4, GLOWSTONE, 0);
        // 15 less the ice's opacity of 3: above 11 − 3.
        assert_eq!(g.world.saved_light_value(LightType::Block, 4, 64, 4), 12);
        g.update_tick(4, 64, 4, ICE);
        g.update_tick(6, 64, 4, SNOW_LAYER);
        assert_eq!(g.world.block(4, 64, 4), WATER);
        assert_eq!(g.world.block(6, 64, 4), 0);
        assert!(g.items.is_empty(), "neither drops anything");
    }

    #[test]
    fn leaves_cut_off_from_their_log_decay() {
        let mut g = game();
        for y in 64..=66 {
            g.set_block(4, y, 4, LOG, 0);
        }
        for x in 5..=9 {
            g.set_block(x, 66, 4, LEAVES, 0);
        }
        g.set_block(10, 66, 4, LOG, 0);
        // Placed by a player: never decays.
        g.set_block(4, 67, 4, LEAVES, 4);
        for y in 64..=66 {
            g.set_block(4, y, 4, 0, 0);
        }
        // The broken trunk marked the leaves within 4 of it.
        let metas: Vec<u8> = (5..=9).map(|x| g.world.metadata(x, 66, 4)).collect();
        assert_eq!(metas, [8, 8, 8, 8, 0]);
        assert_eq!(g.world.metadata(4, 67, 4), 12);
        // Five steps from the other log the leaf decays...
        g.update_tick(5, 66, 4, LEAVES);
        assert_eq!(g.world.block(5, 66, 4), 0);
        // ...four steps away it stays, unmarked.
        g.update_tick(6, 66, 4, LEAVES);
        assert_eq!(
            (g.world.block(6, 66, 4), g.world.metadata(6, 66, 4)),
            (LEAVES, 0)
        );
        g.update_tick(4, 67, 4, LEAVES);
        assert_eq!(
            (g.world.block(4, 67, 4), g.world.metadata(4, 67, 4)),
            (LEAVES, 12)
        );
    }

    #[test]
    fn a_sapling_grows_its_tree_on_the_second_step() {
        let mut g = game();
        g.set_block(4, 63, 4, DIRT, 0);
        g.set_block(4, 64, 4, SAPLING, 2);
        g.grow_sapling(4, 64, 4);
        assert_eq!(
            (g.world.block(4, 64, 4), g.world.metadata(4, 64, 4)),
            (SAPLING, 10)
        );
        g.grow_sapling(4, 64, 4);
        // A birch: birch logs (metadata 2) and leaves.
        assert_eq!(
            (g.world.block(4, 64, 4), g.world.metadata(4, 64, 4)),
            (LOG, 2)
        );
        assert_eq!(g.world.block(4, 63, 4), DIRT);
        let leaves: usize = (64..80).map(|y| count(&g, LEAVES, 2..=6, y, 2..=6)).sum();
        assert!(leaves > 10, "{leaves} leaves");

        // No room under stone: the sapling comes back, unmarked.
        g.set_block(10, 63, 4, DIRT, 0);
        g.set_block(10, 64, 4, SAPLING, 0);
        g.set_block(10, 66, 4, STONE, 0);
        g.grow_sapling(10, 64, 4);
        g.grow_sapling(10, 64, 4);
        assert_eq!(
            (g.world.block(10, 64, 4), g.world.metadata(10, 64, 4)),
            (SAPLING, 0)
        );
    }

    #[test]
    fn dark_oak_needs_four_saplings() {
        let mut g = game();
        for (x, z) in [(4, 4), (5, 4), (4, 5), (5, 5)] {
            g.set_block(x, 63, z, DIRT, 0);
        }
        g.set_block(4, 64, 4, SAPLING, 5);
        g.grow_sapling(4, 64, 4);
        g.grow_sapling(4, 64, 4);
        assert_eq!(
            (g.world.block(4, 64, 4), g.world.metadata(4, 64, 4)),
            (SAPLING, 13)
        );
        for (x, z) in [(5, 4), (4, 5), (5, 5)] {
            g.set_block(x, 64, z, SAPLING, 5);
        }
        // The square is found from its far corner too.
        g.grow_sapling(5, 64, 5);
        g.grow_sapling(5, 64, 5);
        for (x, z) in [(4, 4), (5, 4), (4, 5), (5, 5)] {
            assert_eq!(
                (g.world.block(x, 64, z), g.world.metadata(x, 64, z)),
                (LOG2, 1)
            );
        }
    }

    #[test]
    fn wheat_grows_in_the_light_at_its_farmland_rate() {
        let mut g = game();
        for x in 3..=5 {
            for z in 3..=5 {
                g.set_block(x, 63, z, FARMLAND, 7);
            }
        }
        g.set_block(4, 64, 4, WHEAT, 0);
        // 1, 3 for the wet farmland below and ¾ for each one around.
        assert_eq!(g.growth_rate(4, 64, 4, WHEAT), 10.0);
        g.set_block(3, 64, 4, WHEAT, 0);
        assert_eq!(g.growth_rate(4, 64, 4, WHEAT), 10.0, "one row");
        g.set_block(4, 64, 3, WHEAT, 0);
        assert_eq!(g.growth_rate(4, 64, 4, WHEAT), 5.0, "crossing rows");
        for _ in 0..300 {
            g.update_tick(4, 64, 4, WHEAT);
        }
        assert_eq!(g.world.metadata(4, 64, 4), 7);
        // In the dark it stays as it is.
        g.set_block(5, 64, 5, WHEAT, 0);
        g.set_block(5, 65, 5, STONE, 0);
        for _ in 0..300 {
            g.update_tick(5, 64, 5, WHEAT);
        }
        assert_eq!(g.world.metadata(5, 64, 5), 0);
        // Off its farmland it drops its seeds.
        g.world.set_block(3, 63, 4, DIRT, 0);
        g.update_tick(3, 64, 4, WHEAT);
        assert_eq!(g.world.block(3, 64, 4), 0);
        assert_eq!(dropped(&g, "wheat_seeds"), 1);
    }

    #[test]
    fn farmland_dries_out_away_from_water() {
        let mut g = game();
        g.set_block(4, 63, 4, FARMLAND, 2);
        g.update_tick(4, 63, 4, FARMLAND);
        assert_eq!(g.world.metadata(4, 63, 4), 1);
        g.update_tick(4, 63, 4, FARMLAND);
        assert_eq!(g.world.metadata(4, 63, 4), 0);
        g.update_tick(4, 63, 4, FARMLAND);
        assert_eq!(g.world.block(4, 63, 4), DIRT);
        // A crop keeps dry farmland.
        g.set_block(6, 63, 4, FARMLAND, 0);
        g.set_block(6, 64, 4, CARROTS, 0);
        g.update_tick(6, 63, 4, FARMLAND);
        assert_eq!(
            (g.world.block(6, 63, 4), g.world.metadata(6, 63, 4)),
            (FARMLAND, 0)
        );
        // Water four blocks off wets it.
        g.set_block(10, 63, 4, WATER, 0);
        g.update_tick(6, 63, 4, FARMLAND);
        assert_eq!(g.world.metadata(6, 63, 4), 7);
    }

    #[test]
    fn reeds_grow_three_high_and_drop_without_water() {
        let mut g = game();
        g.set_block(4, 63, 4, SAND, 0);
        g.set_block(5, 63, 4, WATER, 0);
        g.set_block(4, 64, 4, REEDS, 0);
        for _ in 0..15 {
            g.update_tick(4, 64, 4, REEDS);
        }
        assert_eq!(
            (g.world.metadata(4, 64, 4), g.world.block(4, 65, 4)),
            (15, 0)
        );
        g.update_tick(4, 64, 4, REEDS);
        assert_eq!(
            (g.world.metadata(4, 64, 4), g.world.block(4, 65, 4)),
            (0, REEDS)
        );
        for _ in 0..100 {
            for y in 64..=67 {
                if g.world.block(4, y, 4) == REEDS {
                    g.update_tick(4, y, 4, REEDS);
                }
            }
        }
        let column: Vec<u16> = (64..=67).map(|y| g.world.block(4, y, 4)).collect();
        assert_eq!(column, [REEDS, REEDS, REEDS, 0]);
        // Without the water the bottom one drops on its next tick, and the
        // ones above with it.
        g.set_block(5, 63, 4, STONE, 0);
        assert_eq!(g.world.block(4, 64, 4), REEDS);
        g.update_tick(4, 64, 4, REEDS);
        let column: Vec<u16> = (64..=66).map(|y| g.world.block(4, y, 4)).collect();
        assert_eq!(column, [0, 0, 0]);
        assert_eq!(dropped(&g, "reeds"), 3);
    }

    #[test]
    fn a_cactus_growing_beside_a_block_breaks_off() {
        let mut g = game();
        g.set_block(4, 63, 4, SAND, 0);
        g.set_block(4, 64, 4, CACTUS, 0);
        g.set_block(5, 65, 4, STONE, 0);
        for _ in 0..16 {
            g.update_tick(4, 64, 4, CACTUS);
        }
        assert_eq!(g.world.metadata(4, 64, 4), 0);
        assert_eq!(g.world.block(4, 65, 4), 0);
        assert_eq!(dropped(&g, "cactus"), 1);
        assert_eq!(g.world.block(4, 64, 4), CACTUS);
    }

    #[test]
    fn a_grown_melon_stem_puts_one_melon_beside_it() {
        let mut g = game();
        for x in 3..=5 {
            for z in 3..=5 {
                g.set_block(x, 63, z, DIRT, 0);
            }
        }
        g.set_block(4, 63, 4, FARMLAND, 0);
        g.set_block(4, 64, 4, MELON_STEM, 7);
        assert_eq!(g.growth_rate(4, 64, 4, MELON_STEM), 2.0);
        for _ in 0..2000 {
            g.update_tick(4, 64, 4, MELON_STEM);
        }
        assert_eq!(count(&g, MELON_BLOCK, 3..=5, 64, 3..=5), 1);
        assert_eq!(g.world.block(4, 64, 4), MELON_STEM);
    }

    #[test]
    fn mushrooms_spread_over_mycelium_and_drop_in_bright_light() {
        let mut g = game();
        for x in 2..=6 {
            for z in 2..=6 {
                g.set_block(x, 63, z, MYCELIUM, 0);
            }
        }
        g.set_block(4, 64, 4, BROWN_MUSHROOM, 0);
        for _ in 0..5000 {
            g.update_tick(4, 64, 4, BROWN_MUSHROOM);
        }
        // Spreading stops at five within 4.
        assert_eq!(count(&g, BROWN_MUSHROOM, 0..=8, 64, 0..=8), 5);
        // On stone in daylight a mushroom can't stay: the next change
        // beside it drops it.
        g.world.set_block(12, 64, 12, BROWN_MUSHROOM, 0);
        g.set_block(13, 64, 12, STONE, 0);
        assert_eq!(g.world.block(12, 64, 12), 0);
        assert_eq!(dropped(&g, "brown_mushroom"), 1);
    }

    #[test]
    fn a_vine_grows_down_its_wall() {
        let mut g = game();
        for y in 64..=70 {
            g.set_block(4, y, 5, STONE, 0);
        }
        // Hanging on the block to its south.
        g.set_block(4, 70, 4, VINE, 1);
        for _ in 0..400 {
            g.update_tick(4, 70, 4, VINE);
        }
        assert_eq!(
            (g.world.block(4, 69, 4), g.world.metadata(4, 69, 4)),
            (VINE, 1)
        );
        // Nothing to hang on above it: it never grows up.
        assert_eq!(g.world.block(4, 71, 4), 0);
    }

    #[test]
    fn nether_wart_and_cocoa_ripen() {
        let mut g = game();
        g.set_block(4, 63, 4, SOUL_SAND, 0);
        g.set_block(4, 64, 4, NETHER_WART, 0);
        for _ in 0..500 {
            g.update_tick(4, 64, 4, NETHER_WART);
        }
        assert_eq!(g.world.metadata(4, 64, 4), 3);
        // A pod facing south onto a jungle log.
        g.set_block(6, 64, 5, LOG, 3);
        g.set_block(6, 64, 4, COCOA, 0);
        for _ in 0..500 {
            g.update_tick(6, 64, 4, COCOA);
        }
        assert_eq!(g.world.metadata(6, 64, 4), 8);
        // Its log gone, the ripe pod drops three beans on its tick.
        g.world.set_block(6, 64, 5, 0, 0);
        g.update_tick(6, 64, 4, COCOA);
        assert_eq!(g.world.block(6, 64, 4), 0);
        assert_eq!(dropped(&g, "dye"), 3);
    }

    #[test]
    fn a_flower_on_stone_drops_on_its_tick() {
        let mut g = game();
        g.world.set_block(4, 64, 4, YELLOW_FLOWER, 0);
        g.update_tick(4, 64, 4, YELLOW_FLOWER);
        assert_eq!(g.world.block(4, 64, 4), 0);
        assert_eq!(dropped(&g, "yellow_flower"), 1);
    }

    #[test]
    fn the_server_sky_darkens_at_night() {
        let mut g = game();
        g.day_time = 18000;
        g.tick(&TickInput::default());
        assert_eq!(g.server_skylight_subtracted, 11);
        // Wheat in the open stops growing; wheat by a light goes on.
        g.set_block(2, 63, 12, FARMLAND, 7);
        g.set_block(2, 64, 12, WHEAT, 0);
        g.set_block(12, 63, 2, FARMLAND, 7);
        g.set_block(12, 64, 2, WHEAT, 0);
        g.set_block(12, 65, 3, GLOWSTONE, 0);
        for _ in 0..300 {
            g.update_tick(2, 64, 12, WHEAT);
            g.update_tick(12, 64, 2, WHEAT);
        }
        assert_eq!(g.world.metadata(2, 64, 12), 0);
        assert_eq!(g.world.metadata(12, 64, 2), 7);
        g.day_time = 6000;
        g.tick(&TickInput::default());
        assert_eq!(g.server_skylight_subtracted, 0);
    }

    #[test]
    fn block_ticks_reach_as_far_as_the_view_distance() {
        let mut g = game();
        // Dry farmland with nothing on it two chunks east of the player,
        // which a random tick turns to dirt.
        for x in 32..48 {
            for z in 0..16 {
                g.world.set_block(x, 63, z, FARMLAND, 0);
            }
        }
        g.view_distance = 1;
        for _ in 0..200 {
            g.tick_blocks();
        }
        assert_eq!(count(&g, FARMLAND, 32..=47, 63, 0..=15), 256);
        g.view_distance = 2;
        for _ in 0..200 {
            g.tick_blocks();
        }
        assert!(count(&g, FARMLAND, 32..=47, 63, 0..=15) < 256);
    }

    // --- Bone meal ----------------------------------------------------------

    #[test]
    fn bone_meal_grows_crops_two_to_five_stages() {
        let mut g = game();
        let mut stages = std::collections::BTreeSet::new();
        for x in 12..24 {
            for z in 0..12 {
                g.set_block(x, 63, z, FARMLAND, 7);
                g.set_block(x, 64, z, WHEAT, 0);
                g.fertilize(x, 64, z);
                stages.insert(g.world.metadata(x, 64, z));
            }
        }
        // MathHelper.getRandomIntegerInRange(rand, 2, 5)
        assert_eq!(stages.into_iter().collect::<Vec<_>>(), [2, 3, 4, 5]);
        // Never past grown, the stems as the crops.
        g.set_block(12, 64, 0, CARROTS, 6);
        g.fertilize(12, 64, 0);
        assert_eq!(g.world.metadata(12, 64, 0), 7);
        g.set_block(13, 64, 0, MELON_STEM, 5);
        g.fertilize(13, 64, 0);
        assert_eq!(g.world.metadata(13, 64, 0), 7);
        assert!(!place::can_fertilize(&g.world, 13, 64, 0));
        g.set_block(14, 64, 0, PUMPKIN_STEM, 0);
        g.fertilize(14, 64, 0);
        assert!((2..=5).contains(&g.world.metadata(14, 64, 0)));
        // A cocoa pod ages a step at a time, facing as it did, until ripe.
        g.set_block(5, 64, 4, LOG, 3);
        g.set_block(6, 64, 4, COCOA, 1);
        g.fertilize(6, 64, 4);
        assert_eq!(g.world.metadata(6, 64, 4), 5);
        g.fertilize(6, 64, 4);
        assert_eq!(g.world.metadata(6, 64, 4), 9);
        assert!(!place::can_fertilize(&g.world, 6, 64, 4));
        assert!(g.items.is_empty());
    }

    #[test]
    fn bone_meal_moves_a_sapling_on_45_times_in_100() {
        let mut g = game();
        for x in 12..22 {
            for z in 0..10 {
                g.set_block(x, 63, z, DIRT, 0);
                g.set_block(x, 64, z, SAPLING, 0);
            }
        }
        // One float a try, compared as a double: below 0.45 marks the
        // sapling.
        let mut r = g.rand.clone();
        let expected = (0..100).filter(|_| (r.next_float() as f64) < 0.45).count();
        for x in 12..22 {
            for z in 0..10 {
                g.fertilize(x, 64, z);
            }
        }
        assert_eq!(count(&g, SAPLING, 12..=21, 64, 0..=9), 100);
        let marked = (12..22)
            .flat_map(|x| (0..10).map(move |z| (x, z)))
            .filter(|&(x, z)| g.world.metadata(x, 64, z) == 8)
            .count();
        assert_eq!(marked, expected);
        assert!((30..60).contains(&marked), "{marked}");
        // A marked one grows its tree the next time the chance comes up.
        g.set_block(4, 63, 4, DIRT, 0);
        g.set_block(4, 64, 4, SAPLING, 8);
        for _ in 0..50 {
            if g.world.block(4, 64, 4) != SAPLING {
                break;
            }
            g.fertilize(4, 64, 4);
        }
        assert_eq!(
            (g.world.block(4, 64, 4), g.world.metadata(4, 64, 4)),
            (LOG, 0)
        );
    }

    #[test]
    fn bone_meal_turns_tall_grass_into_a_double_plant() {
        let mut g = game();
        for x in 2..=6 {
            g.set_block(x, 63, 4, DIRT, 0);
        }
        g.set_block(2, 64, 4, TALLGRASS, 1);
        g.set_block(4, 64, 4, TALLGRASS, 2);
        g.fertilize(2, 64, 4);
        g.fertilize(4, 64, 4);
        // Double tall grass from grass, a large fern from a fern.
        let plant = |g: &Game, x: i32| {
            [64, 65].map(|y| (g.world.block(x, y, 4), g.world.metadata(x, y, 4)))
        };
        assert_eq!(plant(&g, 2), [(DOUBLE_PLANT, 2), (DOUBLE_PLANT, 8)]);
        assert_eq!(plant(&g, 4), [(DOUBLE_PLANT, 3), (DOUBLE_PLANT, 8)]);
        assert!(!place::can_fertilize(&g.world, 2, 65, 4));
        // No room above: it stays as it is.
        g.set_block(6, 64, 4, TALLGRASS, 1);
        g.set_block(6, 65, 4, STONE, 0);
        g.fertilize(6, 64, 4);
        assert_eq!(plant(&g, 6), [(TALLGRASS, 1), (STONE, 0)]);
        assert!(g.items.is_empty());
    }

    #[test]
    fn bone_meal_on_a_double_flower_drops_a_copy_of_it() {
        let mut g = game();
        g.set_block(4, 63, 4, DIRT, 0);
        // A rose bush.
        g.set_block(4, 64, 4, DOUBLE_PLANT, 4);
        g.set_block(4, 65, 4, DOUBLE_PLANT, 8);
        // The top half goes by the bottom's kind.
        g.fertilize(4, 65, 4);
        g.fertilize(4, 64, 4);
        let drops: Vec<(&str, i32, i32)> = g
            .items
            .iter()
            .map(|i| (i.stack.item.name, i.stack.size, i.stack.damage))
            .collect();
        assert_eq!(drops, [("double_plant", 1, 4), ("double_plant", 1, 4)]);
        assert_eq!(g.world.block(4, 65, 4), DOUBLE_PLANT, "the flower stays");
        // doTileDrops off: nothing.
        g.do_tile_drops = false;
        g.fertilize(4, 64, 4);
        assert_eq!(g.items.len(), 2);
    }

    #[test]
    fn bone_meal_on_grass_grows_tall_grass_and_flowers_around() {
        let mut g = game();
        for x in 12..=28 {
            for z in -8..=8 {
                g.set_block(x, 63, z, GRASS, 0);
            }
        }
        g.fertilize(20, 63, 0);
        // The first 16 tries are the block above.
        assert_ne!(g.world.block(20, 64, 0), 0);
        let mut grown = 0;
        for x in 12..=28 {
            for z in -8..=8 {
                match (g.world.block(x, 64, z), g.world.metadata(x, 64, z)) {
                    (0, _) => continue,
                    (TALLGRASS, 1) | (YELLOW_FLOWER, 0) | (RED_FLOWER, _) => grown += 1,
                    other => panic!("{other:?} at {x}, {z}"),
                }
                // Seven steps at most.
                assert!((x - 20).abs() <= 7 && z.abs() <= 7, "{x}, {z}");
            }
        }
        assert!(grown > 10, "{grown}");
        // Nothing grows a block up or down: the walks stay over grass.
        assert_eq!(count(&g, TALLGRASS, 12..=28, 65, -8..=8), 0);
        // Mycelium takes none.
        g.set_block(4, 63, 4, MYCELIUM, 0);
        assert!(!place::can_fertilize(&g.world, 4, 63, 4));
    }

    #[test]
    fn bone_meal_grows_a_big_mushroom_where_it_has_room() {
        let mut g = game();
        g.set_block(4, 63, 4, MYCELIUM, 0);
        g.set_block(4, 64, 4, BROWN_MUSHROOM, 0);
        for _ in 0..50 {
            if g.world.block(4, 64, 4) != BROWN_MUSHROOM {
                break;
            }
            g.fertilize(4, 64, 4);
        }
        // The stem of a huge brown mushroom (metadata 10), four to six
        // high, under its flat cap: 7 × 7 less the corners.
        assert_eq!(
            (g.world.block(4, 64, 4), g.world.metadata(4, 64, 4)),
            (BROWN_MUSHROOM_BLOCK, 10)
        );
        let top = (64..=70)
            .find(|&y| g.world.metadata(4, y, 4) != 10)
            .unwrap();
        assert!((68..=70).contains(&top), "{top}");
        assert_eq!(count(&g, BROWN_MUSHROOM_BLOCK, 1..=7, top, 1..=7), 45);
        assert_eq!(g.world.metadata(4, top, 4), 5);
        assert_eq!(g.world.block(1, top, 1), 0);
        assert_eq!(count(&g, BROWN_MUSHROOM_BLOCK, 0..=8, top + 1, 0..=8), 0);
        // Under a roof it comes back as it was, each time.
        g.set_block(10, 63, 4, MYCELIUM, 0);
        g.set_block(10, 64, 4, RED_MUSHROOM, 0);
        g.set_block(10, 66, 4, STONE, 0);
        for _ in 0..20 {
            g.fertilize(10, 64, 4);
            assert_eq!(g.world.block(10, 64, 4), RED_MUSHROOM);
        }
        // So it does on stone.
        g.set_block(12, 64, 4, RED_MUSHROOM, 0);
        for _ in 0..20 {
            g.fertilize(12, 64, 4);
        }
        assert_eq!(g.world.block(12, 64, 4), RED_MUSHROOM);
        assert!(g.items.is_empty());
    }
}
