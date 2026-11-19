//! `BlockFire` on the server world: a new fire lighting a portal in an
//! obsidian frame or waiting for its first update (`onBlockAdded`); the
//! update itself (`updateTick`, scheduled every 30 to 39 ticks and run by
//! random ticks too), in which a fire ages, goes out in the rain or with
//! nothing to burn, burns the blocks beside it away or into more fire
//! (`func_149841_a`) and spreads into the air around blocks that burn; and
//! the fires a lightning bolt starts (`EntityLightningBolt`).
//!
//! The flammability table is [`place::fire_info`] (`func_149843_e`).
//! TNT that catches fire burns away: `BlockTNT.onBlockDestroyedByPlayer`
//! would prime it, and `EntityTNTPrimed` isn't ported.

use super::Game;
use crate::entity::lightning::LightningBolt;
use mc_world::biome::biome_or_default;
use mc_world::block::place;

/// `Blocks.fire`
pub(super) const FIRE: u16 = 51;
const NETHERRACK: u16 = 87;
/// `BlockFire.func_149738_a`: its tick rate.
const FIRE_TICK_RATE: i32 = 30;

impl Game {
    /// `BlockFire.onBlockAdded`: in an empty obsidian frame the fire lights
    /// a portal (`BlockPortal.func_150000_e`; this port's single-player
    /// world is the overworld, where portals light). Otherwise a fire with
    /// neither a solid top below nor anything beside it that burns goes
    /// out, and one that stays is updated in 30 to 39 ticks.
    pub(super) fn fire_added(&mut self, x: i32, y: i32, z: i32) {
        if let Some(portal) = place::light_portal(&self.world, x, y, z) {
            for b in portal {
                self.set_block_flags(b.x, b.y, b.z, b.id, b.meta, 2);
            }
            return;
        }
        if !place::fire_can_place(&self.world, x, y, z) {
            self.set_block(x, y, z, 0, 0);
        } else {
            let delay = FIRE_TICK_RATE + self.rand.next_int_bounded(10);
            self.schedule_block(x, y, z, FIRE, delay as i64);
        }
    }

    /// `BlockFire.updateTick`, with `World.rand` (game rule `doFireTick`).
    ///
    /// A fire on netherrack burns for ever. Any other goes out in the rain
    /// (rain reaching it or a block beside it); else it ages (metadata, up
    /// to 15), is updated again in 30 to 39 ticks, and with nothing around
    /// it that burns goes out once its age passes 3 (at once without a
    /// solid top below), or at age 15 one time in four when what is below
    /// doesn't burn. A fire that goes on tries to catch the six blocks
    /// beside it and to spread into the air of the 3 × 3 × 6 blocks around
    /// it (from one below to four above), less likely upwards, likelier
    /// near blocks that encourage fire and at higher difficulty, half as
    /// likely in humid biomes.
    pub(super) fn fire_tick(&mut self, x: i32, y: i32, z: i32) {
        if !self.do_fire_tick {
            return;
        }
        let infinite = self.world.block(x, y - 1, z) == NETHERRACK;
        // Gone, and the rest of the update still runs over the air.
        if !place::fire_can_place(&self.world, x, y, z) {
            self.set_block(x, y, z, 0, 0);
        }
        let raining = self.weather.is_raining();
        let rained_on =
            |g: &Game, x: i32, z: i32| g.world.can_lightning_strike_at(x, y, z, raining);
        if !infinite
            && raining
            && (rained_on(self, x, z)
                || rained_on(self, x - 1, z)
                || rained_on(self, x + 1, z)
                || rained_on(self, x, z - 1)
                || rained_on(self, x, z + 1))
        {
            self.set_block(x, y, z, 0, 0);
            return;
        }
        let age = self.world.metadata(x, y, z) as i32;
        if age < 15 {
            let older = age + self.rand.next_int_bounded(3) / 2;
            self.set_metadata_flags(x, y, z, older as u8, 4);
        }
        let delay = FIRE_TICK_RATE + self.rand.next_int_bounded(10);
        self.schedule_block(x, y, z, FIRE, delay as i64);
        if !infinite && !place::fire_can_neighbor_burn(&self.world, x, y, z) {
            if !place::does_block_have_solid_top_surface(&self.world, x, y - 1, z) || age > 3 {
                self.set_block(x, y, z, 0, 0);
            }
        } else if !infinite
            && !place::fire_can_catch(&self.world, x, y - 1, z)
            && age == 15
            && self.rand.next_int_bounded(4) == 0
        {
            self.set_block(x, y, z, 0, 0);
        } else {
            self.fire_spread(x, y, z, age, raining);
        }
    }

    /// The end of `BlockFire.updateTick`: the six blocks beside the fire
    /// may catch (one above or below less likely), then the air around it.
    fn fire_spread(&mut self, x: i32, y: i32, z: i32, age: i32, raining: bool) {
        // World.isBlockHighHumidity
        let humid = biome_or_default(self.world.biome_id(x, z)).rainfall > 0.85;
        let damp = if humid { -50 } else { 0 };
        self.catch_fire(x + 1, y, z, 300 + damp, age, raining);
        self.catch_fire(x - 1, y, z, 300 + damp, age, raining);
        self.catch_fire(x, y - 1, z, 250 + damp, age, raining);
        self.catch_fire(x, y + 1, z, 250 + damp, age, raining);
        self.catch_fire(x, y, z - 1, 300 + damp, age, raining);
        self.catch_fire(x, y, z + 1, 300 + damp, age, raining);
        let difficulty = self.env.difficulty as i32;
        let rained_on =
            |g: &Game, x: i32, y: i32, z: i32| g.world.can_lightning_strike_at(x, y, z, raining);
        for px in x - 1..=x + 1 {
            for pz in z - 1..=z + 1 {
                for py in y - 1..=y + 4 {
                    if px == x && py == y && pz == z {
                        continue;
                    }
                    let chance = 100 + (py - (y + 1)).max(0) * 100;
                    let encouragement = self.fire_encouragement(px, py, pz);
                    if encouragement <= 0 {
                        continue;
                    }
                    let mut spread = (encouragement + 40 + difficulty * 7) / (age + 30);
                    if humid {
                        spread /= 2;
                    }
                    // Vanilla looks for rain west of the column at the
                    // fire's own z.
                    if spread > 0
                        && self.rand.next_int_bounded(chance) <= spread
                        && !rained_on(self, px, py, pz)
                        && !rained_on(self, px - 1, py, z)
                        && !rained_on(self, px + 1, py, pz)
                        && !rained_on(self, px, py, pz - 1)
                        && !rained_on(self, px, py, pz + 1)
                    {
                        let new_age = (age + self.rand.next_int_bounded(5) / 4).min(15);
                        self.set_block(px, py, pz, FIRE, new_age as u8);
                    }
                }
            }
        }
    }

    /// `BlockFire.func_149841_a`: the block at the position catches with
    /// its flammability out of `chance`, then becomes fire (unless rain
    /// reaches it) less often the older the fire is, else burns away.
    fn catch_fire(&mut self, x: i32, y: i32, z: i32, chance: i32, age: i32, raining: bool) {
        let flammability = place::fire_info(self.world.block(x, y, z)).1;
        if self.rand.next_int_bounded(chance) >= flammability {
            return;
        }
        if self.rand.next_int_bounded(age + 10) < 5
            && !self.world.can_lightning_strike_at(x, y, z, raining)
        {
            let new_age = (age + self.rand.next_int_bounded(5) / 4).min(15);
            self.set_block(x, y, z, FIRE, new_age as u8);
        } else {
            self.set_block(x, y, z, 0, 0);
        }
    }

    /// `BlockFire.func_149845_m`: for an air block, the most any block
    /// beside it encourages fire (`func_149846_a`); 0 for any other.
    fn fire_encouragement(&self, x: i32, y: i32, z: i32) -> i32 {
        if !self.is_air_block(x, y, z) {
            return 0;
        }
        [
            (1, 0, 0),
            (-1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ]
        .into_iter()
        .map(|(dx, dy, dz)| place::fire_info(self.world.block(x + dx, y + dy, z + dz)).0)
        .fold(0, i32::max)
    }

    /// Fire set where a bolt strikes (`EntityLightningBolt`'s constructor,
    /// and each flicker after the first at the bolt itself): game rule
    /// `doFireTick`, the chunks 10 blocks around loaded, and air that fire
    /// can stand in. `spots` are the bolt's block and, from its
    /// constructor, four around it, which need Normal or Hard difficulty.
    pub(super) fn bolt_fire(&mut self, at: (i32, i32, i32), spots: &[(i32, i32, i32)]) {
        let (x, y, z) = at;
        if !self.do_fire_tick || !self.world.do_chunks_near_chunk_exist(x, y, z, 10) {
            return;
        }
        for &(x, y, z) in spots {
            if self.is_air_block(x, y, z) && place::fire_can_place(&self.world, x, y, z) {
                self.set_block(x, y, z, FIRE, 0);
            }
        }
    }

    /// `new EntityLightningBolt(world, x, y, z)` on the server world: the
    /// bolt, and on Normal or Hard difficulty the fire it starts at its
    /// block and four blocks drawn around it from its own random.
    pub(super) fn strike_lightning(&mut self, x: i32, y: i32, z: i32) {
        let mut bolt = LightningBolt::new(x as f64, y as f64, z as f64);
        if self.do_fire_tick
            && self.env.difficulty >= 2
            && self.world.do_chunks_near_chunk_exist(x, y, z, 10)
        {
            let mut spots = vec![(x, y, z)];
            spots.extend(bolt.fire_spots());
            self.bolt_fire((x, y, z), &spots);
        }
        self.bolts.push(bolt);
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
    const PLANKS: u16 = 5;
    const LAVA: u16 = 11;
    const LOG: u16 = 17;
    const OBSIDIAN: u16 = 49;
    const PORTAL: u16 = 90;
    const CARPET: u16 = 171;

    /// A survival game at noon on stone up to y = 63 (chunks −2 to 2) on
    /// Normal difficulty, the player at (8.5, 64, 8.5), `World.rand`
    /// seeded.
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
        g.env.difficulty = 2;
        g.rand = JavaRandom::new(1);
        // The random ticks' positions too, so a run is the same every time.
        g.update_lcg = 0;
        g
    }

    /// How many of the block `id` a box holds.
    fn count(
        g: &Game,
        id: u16,
        xs: RangeInclusive<i32>,
        ys: RangeInclusive<i32>,
        zs: RangeInclusive<i32>,
    ) -> usize {
        let mut n = 0;
        for x in xs {
            for y in ys.clone() {
                for z in zs.clone() {
                    n += (g.world.block(x, y, z) == id) as usize;
                }
            }
        }
        n
    }

    #[test]
    fn fire_stays_on_a_solid_top_or_beside_what_burns() {
        let mut g = game();
        // In the air with nothing around it: out at once.
        g.set_block(4, 70, 4, FIRE, 0);
        assert_eq!(g.world.block(4, 70, 4), 0);
        // On stone it stays, its first update 30 to 39 ticks away.
        g.set_block(4, 64, 4, FIRE, 0);
        assert_eq!(g.world.block(4, 64, 4), FIRE);
        let now = g.total_time;
        assert!(g.ticks.take_due(now + 29).is_empty());
        let due = g.ticks.take_due(now + 39);
        assert_eq!(
            due.iter()
                .map(|e| (e.x, e.y, e.z, e.block))
                .collect::<Vec<_>>(),
            [(4, 64, 4, FIRE)]
        );
        // Beside a log, in the air.
        g.set_block(10, 70, 4, LOG, 0);
        g.set_block(11, 70, 4, FIRE, 0);
        assert_eq!(g.world.block(11, 70, 4), FIRE);
        // Without the log it goes (onNeighborBlockChange).
        g.set_block(10, 70, 4, 0, 0);
        assert_eq!(g.world.block(11, 70, 4), 0);
    }

    #[test]
    fn fire_on_stone_burns_out_and_on_netherrack_for_ever() {
        let mut g = game();
        g.set_block(4, 64, 4, FIRE, 0);
        let mut updates = 0;
        while g.world.block(4, 64, 4) == FIRE {
            g.fire_tick(4, 64, 4);
            updates += 1;
            assert!(updates < 200);
        }
        // Each update ages it by nextInt(3) / 2; it goes out once it is
        // past 3.
        assert!(updates >= 5, "{updates}");
        // Netherrack's fire ages to 15 and burns on.
        g.set_block(6, 63, 4, NETHERRACK, 0);
        g.set_block(6, 64, 4, FIRE, 0);
        for _ in 0..200 {
            g.fire_tick(6, 64, 4);
        }
        assert_eq!(
            (g.world.block(6, 64, 4), g.world.metadata(6, 64, 4)),
            (FIRE, 15)
        );
        // doFireTick off: nothing changes.
        g.set_block(10, 64, 4, FIRE, 0);
        g.do_fire_tick = false;
        for _ in 0..200 {
            g.fire_tick(10, 64, 4);
        }
        assert_eq!(
            (g.world.block(10, 64, 4), g.world.metadata(10, 64, 4)),
            (FIRE, 0)
        );
    }

    #[test]
    fn rain_puts_out_fire_it_reaches() {
        let mut g = game();
        g.weather.rain_strength = 1.0;
        assert!(g.weather.is_raining());
        g.set_block(4, 64, 4, FIRE, 0);
        g.fire_tick(4, 64, 4);
        assert_eq!(g.world.block(4, 64, 4), 0);
        // Under a roof over it and the blocks beside it, it burns on.
        for x in 9..=11 {
            for z in 3..=5 {
                g.set_block(x, 66, z, STONE, 0);
            }
        }
        g.set_block(10, 64, 4, FIRE, 0);
        g.fire_tick(10, 64, 4);
        assert_eq!(g.world.block(10, 64, 4), FIRE);
        // Rain beside it is enough.
        g.set_block(9, 66, 4, 0, 0);
        g.fire_tick(10, 64, 4);
        assert_eq!(g.world.block(10, 64, 4), 0);
        // So is netherrack's fire in the rain, for ever.
        g.set_block(16, 63, 4, NETHERRACK, 0);
        g.set_block(16, 64, 4, FIRE, 0);
        g.fire_tick(16, 64, 4);
        assert_eq!(g.world.block(16, 64, 4), FIRE);
    }

    #[test]
    fn a_block_that_catches_becomes_fire_or_burns_away() {
        let mut g = game();
        for x in 12..32 {
            g.set_block(x, 64, 4, LOG, 0);
        }
        // Out of 1 every log catches; a new fire (age 0) leaves fire one
        // time in two (nextInt(10) < 5), air otherwise.
        for x in 12..32 {
            g.catch_fire(x, 64, 4, 1, 0, false);
        }
        let (fire, air) = (
            count(&g, FIRE, 12..=31, 64..=64, 4..=4),
            count(&g, 0, 12..=31, 64..=64, 4..=4),
        );
        assert_eq!(fire + air, 20);
        assert!(fire >= 5 && air >= 5, "{fire} fires, {air} gone");
        // Stone never catches.
        g.catch_fire(4, 63, 4, 1, 0, false);
        assert_eq!(g.world.block(4, 63, 4), STONE);
        // What the rain reaches burns away instead: carpet lets it through.
        // (A log keeps the rain off its own block, the one vanilla looks at,
        // and still turns to fire in the rain.)
        g.weather.rain_strength = 1.0;
        for x in 12..32 {
            g.set_block(x, 64, 8, CARPET, 0);
            g.catch_fire(x, 64, 8, 1, 0, true);
        }
        assert_eq!(count(&g, 0, 12..=31, 64..=64, 8..=8), 20);
        for x in 12..32 {
            g.set_block(x, 64, 12, LOG, 0);
            g.catch_fire(x, 64, 12, 1, 0, true);
        }
        assert!(count(&g, FIRE, 12..=31, 64..=64, 12..=12) > 0);
    }

    #[test]
    fn fire_spreads_over_planks_and_burns_them_away() {
        let mut g = game();
        for x in 12..=20 {
            for z in 0..=8 {
                g.set_block(x, 63, z, PLANKS, 0);
            }
        }
        g.set_block(16, 64, 4, FIRE, 0);
        let mut most = 0;
        for _ in 0..3000 {
            g.tick(&TickInput::default());
            most = most.max(count(&g, FIRE, 12..=20, 63..=65, 0..=8));
        }
        // In 2½ minutes (seeded: 21 fires at most, 57 of the 81 planks
        // burned).
        let planks = count(&g, PLANKS, 12..=20, 63..=63, 0..=8);
        assert!(most >= 6, "at most {most} fires at once");
        assert!(planks <= 60, "{planks} planks left");
        // It never left the planks for the stone around them.
        assert_eq!(count(&g, FIRE, 0..=11, 64..=64, 0..=8), 0);
    }

    #[test]
    fn still_lava_sets_fire_beside_planks() {
        let mut g = game();
        // Set straight into the world: a neighbour change would set the
        // still lava flowing.
        g.world.set_block(4, 63, 4, LAVA, 0);
        for _ in 0..200 {
            g.update_tick(4, 63, 4, LAVA);
        }
        assert_eq!(count(&g, FIRE, 0..=8, 64..=66, 0..=8), 0, "nothing to burn");
        for (x, z) in [(3, 4), (5, 4), (4, 3), (4, 5)] {
            g.world.set_block(x, 63, z, PLANKS, 0);
        }
        for _ in 0..200 {
            g.update_tick(4, 63, 4, LAVA);
        }
        assert!(count(&g, FIRE, 0..=8, 64..=66, 0..=8) > 0);
    }

    #[test]
    fn fire_lights_a_portal_in_an_obsidian_frame() {
        let mut g = game();
        // A frame along X, 2 × 3 inside, without its corners.
        for x in 4..=5 {
            g.world.set_block(x, 64, 4, OBSIDIAN, 0);
            g.world.set_block(x, 68, 4, OBSIDIAN, 0);
        }
        for y in 65..=67 {
            g.world.set_block(3, y, 4, OBSIDIAN, 0);
            g.world.set_block(6, y, 4, OBSIDIAN, 0);
        }
        g.set_block(4, 65, 4, FIRE, 0);
        for x in 4..=5 {
            for y in 65..=67 {
                assert_eq!(
                    (g.world.block(x, y, 4), g.world.metadata(x, y, 4)),
                    (PORTAL, 1),
                    "{x}, {y}"
                );
            }
        }
        // Along Z: metadata 2.
        for z in 10..=11 {
            g.world.set_block(12, 64, z, OBSIDIAN, 0);
            g.world.set_block(12, 68, z, OBSIDIAN, 0);
        }
        for y in 65..=67 {
            g.world.set_block(12, y, 9, OBSIDIAN, 0);
            g.world.set_block(12, y, 12, OBSIDIAN, 0);
        }
        g.set_block(12, 66, 11, FIRE, 0);
        assert_eq!(count(&g, PORTAL, 12..=12, 65..=67, 10..=11), 6);
        assert_eq!(g.world.metadata(12, 65, 10), 2);
        // A frame with a gap stays empty; the fire stands on the obsidian.
        for x in 20..=21 {
            g.world.set_block(x, 64, 4, OBSIDIAN, 0);
        }
        for y in 65..=67 {
            g.world.set_block(19, y, 4, OBSIDIAN, 0);
            g.world.set_block(22, y, 4, OBSIDIAN, 0);
        }
        g.set_block(20, 65, 4, FIRE, 0);
        assert_eq!(g.world.block(20, 65, 4), FIRE);
        assert_eq!(count(&g, PORTAL, 20..=21, 65..=67, 4..=4), 0);
    }

    #[test]
    fn lightning_sets_fire_where_it_strikes() {
        let mut g = game();
        g.strike_lightning(20, 64, 4);
        assert_eq!(g.world.block(20, 64, 4), FIRE);
        assert_eq!(g.bolts.len(), 1);
        // On Peaceful the strike sets none, but the bolt's flickers do.
        let mut p = game();
        p.env.difficulty = 0;
        p.strike_lightning(20, 64, 4);
        assert_eq!(p.world.block(20, 64, 4), 0);
        while !p.bolts.is_empty() {
            p.update_bolts();
        }
        assert_eq!(p.world.block(20, 64, 4), FIRE);
        assert_eq!(count(&p, FIRE, 19..=21, 63..=65, 3..=5), 1);
        // doFireTick off: none at all.
        let mut q = game();
        q.do_fire_tick = false;
        q.strike_lightning(20, 64, 4);
        while !q.bolts.is_empty() {
            q.update_bolts();
        }
        assert_eq!(count(&q, FIRE, 19..=21, 63..=65, 3..=5), 0);
    }
}
