//! `BlockLiquid`, `BlockDynamicLiquid` and `BlockStaticLiquid`: water and
//! lava flowing, settling, hardening where they meet and lava setting
//! fire, over any world that applies block changes the way `World` does
//! ([`LiquidWorld`]) — the live game's and population's.
//!
//! The overworld only: in the Nether lava ticks every 10 ticks and thins
//! out by one level a block, not two (`hasNoSky`, `isHellWorld`).

use super::generated;
use super::{BLOCKS, Material, block_by_id};
use mc_core::JavaRandom;

pub const FLOWING_WATER: u16 = 8;
pub const WATER: u16 = 9;
pub const FLOWING_LAVA: u16 = 10;
pub const LAVA: u16 = 11;

const STONE: u16 = 1;
const COBBLESTONE: u16 = 4;
const OBSIDIAN: u16 = 49;
const FIRE: u16 = 51;
const STANDING_SIGN: u16 = 63;
const WOODEN_DOOR: u16 = 64;
const LADDER: u16 = 65;
const IRON_DOOR: u16 = 71;
const REEDS: u16 = 83;

/// `World.setBlock` flags: notify the neighbours, send to the clients.
const NOTIFY: u32 = 1;
const SEND: u32 = 2;

/// `BlockDynamicLiquid`'s fields. Vanilla keeps one object per liquid, and
/// `func_149808_o` returns its array, which a nested tick (population's
/// immediate updates) overwrites while the caller still reads it.
#[derive(Debug, Default, Clone, Copy)]
pub struct LiquidScratch {
    adjacent_sources: i32,
    flow: [bool; 4],
    cost: [i32; 4],
}

/// What the liquid blocks do to the world they tick in.
pub trait LiquidWorld {
    /// `World.getBlock` (air outside the world).
    fn block(&mut self, x: i32, y: i32, z: i32) -> u16;
    /// `World.getBlockMetadata`
    fn meta(&mut self, x: i32, y: i32, z: i32) -> u8;
    /// `World.setBlock(x, y, z, block, meta, flags)`, with the block
    /// callbacks it runs.
    fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool;
    /// `World.setBlockMetadataWithNotify`
    fn set_meta(&mut self, x: i32, y: i32, z: i32, meta: u8, flags: u32) -> bool;
    /// `World.notifyBlocksOfNeighborChange`
    fn notify_neighbors(&mut self, x: i32, y: i32, z: i32);
    /// `World.scheduleBlockUpdate`
    fn schedule(&mut self, x: i32, y: i32, z: i32, id: u16, delay: i32);
    /// `Block.dropBlockAsItem(world, x, y, z, meta, 0)` of a block a flow
    /// washes away.
    fn drop_block_as_item(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8);
    /// `BlockLiquid.func_149799_m`: `random.fizz` (its pitch from
    /// `World.rand`) and eight `largesmoke` particles.
    fn fizz(&mut self, x: i32, y: i32, z: i32);
    /// `World.rand`
    fn rand(&mut self) -> &mut JavaRandom;
    /// The fields of `Blocks.flowing_water` (`false`) or `flowing_lava`.
    fn scratch(&mut self, lava: bool) -> &mut LiquidScratch;
}

fn material(id: u16) -> &'static Material {
    block_by_id(id).unwrap_or(&BLOCKS[0]).material
}

fn is_water_material(id: u16) -> bool {
    std::ptr::eq(material(id), &generated::WATER)
}

fn is_lava_material(id: u16) -> bool {
    std::ptr::eq(material(id), &generated::LAVA)
}

fn same_liquid(id: u16, lava: bool) -> bool {
    if lava {
        is_lava_material(id)
    } else {
        is_water_material(id)
    }
}

/// The four liquid blocks.
pub fn is_liquid(id: u16) -> bool {
    matches!(id, FLOWING_WATER | WATER | FLOWING_LAVA | LAVA)
}

/// `BlockDynamicLiquid`: `flowing_water`, `flowing_lava`.
pub fn is_flowing(id: u16) -> bool {
    matches!(id, FLOWING_WATER | FLOWING_LAVA)
}

/// `BlockStaticLiquid`: `water`, `lava`.
pub fn is_still(id: u16) -> bool {
    matches!(id, WATER | LAVA)
}

/// `BlockLiquid.func_149738_a` (`tickRate`) in the overworld: 5 for water,
/// 30 for lava.
pub fn tick_rate(id: u16) -> i32 {
    if is_water_material(id) {
        5
    } else if is_lava_material(id) {
        30
    } else {
        0
    }
}

/// `func_149804_e`: the liquid level, or −1 for another material.
fn level<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, lava: bool) -> i32 {
    let b = w.block(x, y, z);
    if same_liquid(b, lava) {
        w.meta(x, y, z) as i32
    } else {
        -1
    }
}

/// `func_149807_p`: the block stops a flow.
fn blocks_flow<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32) -> bool {
    let b = w.block(x, y, z);
    matches!(b, WOODEN_DOOR | IRON_DOOR | STANDING_SIGN | LADDER | REEDS)
        || std::ptr::eq(material(b), &generated::PORTAL)
        || material(b).blocks_movement
}

/// `func_149809_q`: a flow can replace the block.
fn can_flow_into<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, lava: bool) -> bool {
    let b = w.block(x, y, z);
    !same_liquid(b, lava) && !is_lava_material(b) && !blocks_flow(w, x, y, z)
}

/// `func_149810_a`: the lowest level beside, counting the sources.
fn smallest_neighbor<W: LiquidWorld + ?Sized>(
    w: &mut W,
    x: i32,
    y: i32,
    z: i32,
    cur: i32,
    lava: bool,
) -> i32 {
    let mut l = level(w, x, y, z, lava);
    if l < 0 {
        return cur;
    }
    if l == 0 {
        w.scratch(lava).adjacent_sources += 1;
    }
    if l >= 8 {
        l = 0;
    }
    if cur >= 0 && l >= cur { cur } else { l }
}

/// `func_149813_h`: flow into a block, washing it away.
fn flow_into<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, level: i32, id: u16) {
    let lava = is_lava_material(id);
    if !can_flow_into(w, x, y, z, lava) {
        return;
    }
    let b = w.block(x, y, z);
    if lava {
        w.fizz(x, y, z);
    } else {
        let m = w.meta(x, y, z);
        w.drop_block_as_item(x, y, z, b, m);
    }
    w.set_block(x, y, z, id, level as u8, NOTIFY | SEND);
}

/// `func_149812_c`: how far a flow from side `from` is from a way down,
/// up to four blocks; 1000 for none.
fn flow_cost<W: LiquidWorld + ?Sized>(
    w: &mut W,
    x: i32,
    y: i32,
    z: i32,
    depth: i32,
    from: usize,
    lava: bool,
) -> i32 {
    let mut best = 1000;
    for d in 0..4usize {
        if (d == 0 && from == 1)
            || (d == 1 && from == 0)
            || (d == 2 && from == 3)
            || (d == 3 && from == 2)
        {
            continue;
        }
        let (nx, nz) = side(x, z, d);
        if blocks_flow(w, nx, y, nz) {
            continue;
        }
        let b = w.block(nx, y, nz);
        if same_liquid(b, lava) && w.meta(nx, y, nz) == 0 {
            continue;
        }
        if !blocks_flow(w, nx, y - 1, nz) {
            return depth;
        }
        if depth < 4 {
            let c = flow_cost(w, nx, y, nz, depth + 1, d, lava);
            if c < best {
                best = c;
            }
        }
    }
    best
}

/// −x, +x, −z, +z.
fn side(x: i32, z: i32, d: usize) -> (i32, i32) {
    match d {
        0 => (x - 1, z),
        1 => (x + 1, z),
        2 => (x, z - 1),
        _ => (x, z + 1),
    }
}

/// `func_149808_o`: the sides nearest a way down, written to the shared
/// array.
fn flow_directions<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, lava: bool) {
    for d in 0..4usize {
        w.scratch(lava).cost[d] = 1000;
        let (nx, nz) = side(x, z, d);
        if blocks_flow(w, nx, y, nz) {
            continue;
        }
        let b = w.block(nx, y, nz);
        if same_liquid(b, lava) && w.meta(nx, y, nz) == 0 {
            continue;
        }
        let c = if blocks_flow(w, nx, y - 1, nz) {
            flow_cost(w, nx, y, nz, 1, d, lava)
        } else {
            0
        };
        w.scratch(lava).cost[d] = c;
    }
    let s = w.scratch(lava);
    let min = *s.cost.iter().min().expect("four sides");
    for d in 0..4 {
        s.flow[d] = s.cost[d] == min;
    }
}

/// `BlockDynamicLiquid.updateTick`. `rand` stands in for the `World.rand`
/// a scheduled tick passes (population's `WorldGenLiquids` ticks with its
/// own random); the ticks it schedules use `World.rand` either way.
pub fn flowing_tick<W: LiquidWorld + ?Sized>(
    w: &mut W,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    rand: Option<&mut JavaRandom>,
) {
    let lava = is_lava_material(id);
    let mut level_now = level(w, x, y, z, lava);
    let decay = if lava { 2 } else { 1 };
    let mut rate = tick_rate(id);
    if level_now > 0 {
        w.scratch(lava).adjacent_sources = 0;
        let mut m = -100;
        m = smallest_neighbor(w, x - 1, y, z, m, lava);
        m = smallest_neighbor(w, x + 1, y, z, m, lava);
        m = smallest_neighbor(w, x, y, z - 1, m, lava);
        m = smallest_neighbor(w, x, y, z + 1, m, lava);
        let mut next = m + decay;
        if next >= 8 || m < 0 {
            next = -1;
        }
        let above = level(w, x, y + 1, z, lava);
        if above >= 0 {
            next = if above >= 8 { above } else { above + 8 };
        }
        if w.scratch(lava).adjacent_sources >= 2 && !lava {
            let below = w.block(x, y - 1, z);
            if material(below).solid || (is_water_material(below) && w.meta(x, y - 1, z) == 0) {
                next = 0;
            }
        }
        if lava && level_now < 8 && next < 8 && next > level_now && {
            let roll = match rand {
                Some(r) => r.next_int_bounded(4),
                None => w.rand().next_int_bounded(4),
            };
            roll != 0
        } {
            rate *= 4;
        }
        if next == level_now {
            make_static(w, x, y, z, id);
        } else {
            level_now = next;
            if next < 0 {
                w.set_block(x, y, z, 0, 0, NOTIFY | SEND);
            } else {
                w.set_meta(x, y, z, next as u8, SEND);
                w.schedule(x, y, z, id, rate);
                w.notify_neighbors(x, y, z);
            }
        }
    } else {
        make_static(w, x, y, z, id);
    }

    if can_flow_into(w, x, y - 1, z, lava) {
        if lava && is_water_material(w.block(x, y - 1, z)) {
            w.set_block(x, y - 1, z, STONE, 0, NOTIFY | SEND);
            w.fizz(x, y - 1, z);
            return;
        }
        let l = if level_now >= 8 {
            level_now
        } else {
            level_now + 8
        };
        flow_into(w, x, y - 1, z, l, id);
    } else if level_now >= 0 && (level_now == 0 || blocks_flow(w, x, y - 1, z)) {
        flow_directions(w, x, y, z, lava);
        let mut spread = level_now + decay;
        if level_now >= 8 {
            spread = 1;
        }
        if spread >= 8 {
            return;
        }
        // The shared array is read afresh each time, as vanilla does.
        for d in 0..4 {
            if w.scratch(lava).flow[d] {
                let (nx, nz) = side(x, z, d);
                flow_into(w, nx, y, nz, spread, id);
            }
        }
    }
}

/// `func_149811_n`: become the still liquid.
fn make_static<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, id: u16) {
    let meta = w.meta(x, y, z);
    w.set_block(x, y, z, id + 1, meta, SEND);
}

/// What `BlockLiquid.func_149805_n` does to the liquid `id` at a position:
/// lava touching water on a side or above hardens into obsidian (a source)
/// or cobblestone (level 4 or less) — `Some(Some(block))` — and fizzes;
/// thinner lava only fizzes (`Some(None)`). `None` for anything else.
pub fn mix_result<W: LiquidWorld + ?Sized>(
    w: &mut W,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
) -> Option<Option<u16>> {
    if w.block(x, y, z) != id || !is_lava_material(id) {
        return None;
    }
    let touching = is_water_material(w.block(x, y, z - 1))
        || is_water_material(w.block(x, y, z + 1))
        || is_water_material(w.block(x - 1, y, z))
        || is_water_material(w.block(x + 1, y, z))
        || is_water_material(w.block(x, y + 1, z));
    if !touching {
        return None;
    }
    Some(match w.meta(x, y, z) {
        0 => Some(OBSIDIAN),
        1..=4 => Some(COBBLESTONE),
        _ => None,
    })
}

/// `BlockLiquid.func_149805_n`: lava touching water hardens, with a fizz.
pub fn mix<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, id: u16) {
    if let Some(into) = mix_result(w, x, y, z, id) {
        if let Some(b) = into {
            w.set_block(x, y, z, b, 0, NOTIFY | SEND);
        }
        w.fizz(x, y, z);
    }
}

/// `BlockLiquid.onBlockAdded`, and `BlockDynamicLiquid`'s: a flowing
/// liquid that is still there after mixing schedules its first tick.
pub fn on_block_added<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, id: u16) {
    mix(w, x, y, z, id);
    if is_flowing(id) && w.block(x, y, z) == id {
        w.schedule(x, y, z, id, tick_rate(id));
    }
}

/// `BlockLiquid.onNeighborBlockChange`, and `BlockStaticLiquid`'s: a still
/// liquid that is still there after mixing starts flowing again.
pub fn on_neighbor_change<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, id: u16) {
    mix(w, x, y, z, id);
    if is_still(id) && w.block(x, y, z) == id {
        set_not_stationary(w, x, y, z, id);
    }
}

/// `BlockStaticLiquid.setNotStationary`: become the flowing liquid, without
/// telling the neighbours, and tick.
pub fn set_not_stationary<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32, id: u16) {
    let meta = w.meta(x, y, z);
    w.set_block(x, y, z, id - 1, meta, SEND);
    w.schedule(x, y, z, id - 1, tick_rate(id - 1));
}

/// `BlockStaticLiquid.updateTick` of still lava (its random tick): up to
/// two steps up and around, setting fire to air beside something that
/// burns; with no steps, fire on top of burnable blocks beside it.
pub fn still_lava_tick<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32) {
    let (mut x, mut y, mut z) = (x, y, z);
    let steps = w.rand().next_int_bounded(3);
    for _ in 0..steps {
        x += w.rand().next_int_bounded(3) - 1;
        y += 1;
        z += w.rand().next_int_bounded(3) - 1;
        let b = w.block(x, y, z);
        if std::ptr::eq(material(b), &generated::AIR) {
            if flammable(w, x - 1, y, z)
                || flammable(w, x + 1, y, z)
                || flammable(w, x, y, z - 1)
                || flammable(w, x, y, z + 1)
                || flammable(w, x, y - 1, z)
                || flammable(w, x, y + 1, z)
            {
                w.set_block(x, y, z, FIRE, 0, NOTIFY | SEND);
                return;
            }
        } else if material(b).blocks_movement {
            return;
        }
    }
    if steps == 0 {
        let (x0, z0) = (x, z);
        for _ in 0..3 {
            x = x0 + w.rand().next_int_bounded(3) - 1;
            z = z0 + w.rand().next_int_bounded(3) - 1;
            let above = w.block(x, y + 1, z);
            if std::ptr::eq(material(above), &generated::AIR) && flammable(w, x, y, z) {
                w.set_block(x, y + 1, z, FIRE, 0, NOTIFY | SEND);
            }
        }
    }
}

/// `BlockStaticLiquid.isFlammable`: the material burns.
fn flammable<W: LiquidWorld + ?Sized>(w: &mut W, x: i32, y: i32, z: i32) -> bool {
    material(w.block(x, y, z)).burning
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Blocks in a map over a stone floor at y = 0; changes run the liquid
    /// callbacks the way `World.setBlock` does, ticks wait in a list.
    struct TestWorld {
        blocks: HashMap<(i32, i32, i32), (u16, u8)>,
        ticks: Vec<(i32, i32, i32, u16, i32)>,
        fizzes: Vec<(i32, i32, i32)>,
        drops: Vec<u16>,
        rand: JavaRandom,
        scratch: [LiquidScratch; 2],
    }

    impl TestWorld {
        fn new() -> Self {
            TestWorld {
                blocks: HashMap::new(),
                ticks: Vec::new(),
                fizzes: Vec::new(),
                drops: Vec::new(),
                rand: JavaRandom::new(1),
                scratch: Default::default(),
            }
        }

        fn put(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) {
            self.blocks.insert((x, y, z), (id, meta));
        }

        /// Run the due ticks until none are left (at most `max` rounds).
        fn run(&mut self, max: usize) {
            for _ in 0..max {
                let due = std::mem::take(&mut self.ticks);
                if due.is_empty() {
                    return;
                }
                for (x, y, z, id, _) in due {
                    if self.block(x, y, z) == id && is_flowing(id) {
                        flowing_tick(self, x, y, z, id, None);
                    }
                }
            }
        }
    }

    impl LiquidWorld for TestWorld {
        fn block(&mut self, x: i32, y: i32, z: i32) -> u16 {
            if y <= 0 {
                return STONE;
            }
            self.blocks.get(&(x, y, z)).map_or(0, |b| b.0)
        }
        fn meta(&mut self, x: i32, y: i32, z: i32) -> u8 {
            self.blocks.get(&(x, y, z)).map_or(0, |b| b.1)
        }
        fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool {
            let old = self.blocks.get(&(x, y, z)).copied().unwrap_or((0, 0));
            if old == (id, meta) {
                return false;
            }
            if id == 0 {
                self.blocks.remove(&(x, y, z));
            } else {
                self.blocks.insert((x, y, z), (id, meta));
            }
            if is_liquid(id) {
                on_block_added(self, x, y, z, id);
            }
            if flags & NOTIFY != 0 {
                self.notify_neighbors(x, y, z);
            }
            true
        }
        fn set_meta(&mut self, x: i32, y: i32, z: i32, meta: u8, flags: u32) -> bool {
            let id = self.block(x, y, z);
            self.blocks.insert((x, y, z), (id, meta));
            if flags & NOTIFY != 0 {
                self.notify_neighbors(x, y, z);
            }
            true
        }
        fn notify_neighbors(&mut self, x: i32, y: i32, z: i32) {
            for (dx, dy, dz) in [
                (-1, 0, 0),
                (1, 0, 0),
                (0, -1, 0),
                (0, 1, 0),
                (0, 0, -1),
                (0, 0, 1),
            ] {
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                let id = self.block(nx, ny, nz);
                if is_liquid(id) {
                    on_neighbor_change(self, nx, ny, nz, id);
                }
            }
        }
        fn schedule(&mut self, x: i32, y: i32, z: i32, id: u16, delay: i32) {
            if !self
                .ticks
                .iter()
                .any(|t| (t.0, t.1, t.2, t.3) == (x, y, z, id))
            {
                self.ticks.push((x, y, z, id, delay));
            }
        }
        fn drop_block_as_item(&mut self, _x: i32, _y: i32, _z: i32, id: u16, _meta: u8) {
            if id != 0 {
                self.drops.push(id);
            }
        }
        fn fizz(&mut self, x: i32, y: i32, z: i32) {
            self.fizzes.push((x, y, z));
        }
        fn rand(&mut self) -> &mut JavaRandom {
            &mut self.rand
        }
        fn scratch(&mut self, lava: bool) -> &mut LiquidScratch {
            &mut self.scratch[lava as usize]
        }
    }

    #[test]
    fn a_water_source_on_flat_ground_spreads_seven_blocks_and_settles() {
        let mut w = TestWorld::new();
        w.set_block(0, 1, 0, FLOWING_WATER, 0, 3);
        w.run(100);
        // Levels 1..7 along each axis, nothing beyond.
        for d in 1..=7 {
            assert_eq!(w.block(d, 1, 0), WATER, "x = {d}");
            assert_eq!(w.meta(d, 1, 0), d as u8, "x = {d}");
            assert_eq!(w.meta(0, 1, -d), d as u8, "z = -{d}");
        }
        assert_eq!(w.block(8, 1, 0), 0);
        assert_eq!(w.block(0, 1, 0), WATER);
        // A diamond: |dx| + |dz| <= 7.
        assert_eq!(w.meta(3, 1, 4), 7);
        assert_eq!(w.block(4, 1, 4), 0);
    }

    #[test]
    fn water_heads_for_the_nearest_way_down() {
        let mut w = TestWorld::new();
        // A hole two blocks east: water only spreads that way.
        for x in -10..=10 {
            for z in -10..=10 {
                w.put(x, 1, z, STONE, 0);
            }
        }
        w.blocks.remove(&(2, 1, 0));
        w.set_block(0, 2, 0, FLOWING_WATER, 0, 3);
        w.run(1);
        assert_eq!(w.block(1, 2, 0), FLOWING_WATER);
        assert_eq!(w.block(-1, 2, 0), 0);
        assert_eq!(w.block(0, 2, 1), 0);
    }

    #[test]
    fn two_sources_make_a_third_between_them() {
        let mut w = TestWorld::new();
        w.put(0, 1, 0, WATER, 0);
        w.put(2, 1, 0, WATER, 0);
        w.set_block(1, 1, 0, FLOWING_WATER, 1, 3);
        w.run(10);
        assert_eq!(w.block(1, 1, 0), WATER);
        assert_eq!(w.meta(1, 1, 0), 0, "an infinite source");
    }

    #[test]
    fn lava_meeting_water_hardens_and_fizzes() {
        let mut w = TestWorld::new();
        w.put(0, 1, 0, LAVA, 0);
        w.put(3, 1, 0, LAVA, 3);
        w.put(6, 1, 0, LAVA, 6);
        for x in [1, 4, 7] {
            w.set_block(x, 1, 0, WATER, 0, 3);
        }
        assert_eq!(w.block(0, 1, 0), OBSIDIAN);
        assert_eq!(w.block(3, 1, 0), COBBLESTONE);
        // Thin lava only fizzes, then starts flowing — and the flowing
        // lava's own `onBlockAdded` mixes, so fizzes, again.
        assert_eq!(w.block(6, 1, 0), FLOWING_LAVA);
        assert_eq!(w.fizzes, vec![(0, 1, 0), (3, 1, 0), (6, 1, 0), (6, 1, 0)]);
    }

    #[test]
    fn lava_flowing_onto_water_makes_stone() {
        let mut w = TestWorld::new();
        w.put(0, 1, 0, WATER, 0);
        w.set_block(0, 2, 0, FLOWING_LAVA, 0, 3);
        w.run(1);
        assert_eq!(w.block(0, 1, 0), STONE);
        assert_eq!(w.fizzes, vec![(0, 1, 0)]);
    }

    #[test]
    fn water_washes_away_what_it_flows_into() {
        let mut w = TestWorld::new();
        let torch = 50;
        w.put(1, 1, 0, torch, 5);
        w.set_block(0, 1, 0, FLOWING_WATER, 0, 3);
        w.run(1);
        assert_eq!(w.block(1, 1, 0), FLOWING_WATER);
        assert_eq!(w.drops, vec![torch]);
    }

    #[test]
    fn a_still_liquid_starts_flowing_when_a_neighbour_changes() {
        let mut w = TestWorld::new();
        w.put(0, 1, 0, WATER, 0);
        w.put(1, 1, 0, STONE, 0);
        w.set_block(1, 1, 0, 0, 0, 3);
        assert_eq!(w.block(0, 1, 0), FLOWING_WATER);
        assert_eq!(w.ticks, vec![(0, 1, 0, FLOWING_WATER, 5)]);
    }

    #[test]
    fn tick_rates_are_five_for_water_and_thirty_for_lava() {
        assert_eq!(tick_rate(FLOWING_WATER), 5);
        assert_eq!(tick_rate(WATER), 5);
        assert_eq!(tick_rate(FLOWING_LAVA), 30);
        assert_eq!(tick_rate(LAVA), 30);
        assert_eq!(tick_rate(STONE), 0);
    }
}
