//! `EntityLightningBolt`: a bolt striking during a thunderstorm.
//!
//! The integrated server and the client each keep a copy of a bolt in
//! vanilla: the server's plays the thunder, strikes what stands next to it
//! and starts fires; the client's draws it and lights the sky
//! (`World.lastLightningBolt`). This port runs one bolt for both; the game
//! sets its fires (`Game::strike_lightning`), from the positions
//! [`LightningBolt::fire_spots`] draws and at each flicker
//! ([`LightningBolt::flickered`]).

use super::{Events, fresh_seed};
use mc_core::JavaRandom;
use mc_physics::AxisAlignedBB;

/// One bolt (`EntityLightningBolt`, in `World.weatherEffects`).
#[derive(Debug, Clone)]
pub struct LightningBolt {
    /// `posX/Y/Z`: the block it strikes, at its north-west corner.
    pub pos: [f64; 3],
    /// `lightningState`: 2 when it strikes, then counting down. While it is
    /// 0 or more the bolt strikes and lights the sky; below 0 it waits to
    /// flicker again.
    pub lightning_state: i32,
    /// `boltVertex`: the seed of the bolt's shape, new on each flicker.
    pub bolt_vertex: i64,
    /// `boltLivingTime`: flickers left.
    bolt_living_time: i32,
    /// `Entity.rand`
    rand: JavaRandom,
    pub is_dead: bool,
    /// The last [`LightningBolt::on_update`] began a new flicker, which sets
    /// fire at the bolt on a server's world.
    pub flickered: bool,
}

impl LightningBolt {
    /// `EntityLightningBolt(World, x, y, z)`
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        let mut rand = JavaRandom::new(fresh_seed());
        let bolt_vertex = rand.next_long();
        let bolt_living_time = rand.next_int_bounded(3) + 1;
        LightningBolt {
            pos: [x, y, z],
            lightning_state: 2,
            bolt_vertex,
            bolt_living_time,
            rand,
            is_dead: false,
            flickered: false,
        }
    }

    /// The four blocks around the bolt's that its constructor sets on fire
    /// on a server's world (each within a block of it on every axis, drawn
    /// from the bolt's own random), when it does.
    pub fn fire_spots(&mut self) -> [(i32, i32, i32); 4] {
        let [x, y, z] = self.pos.map(|v| v.floor() as i32);
        std::array::from_fn(|_| {
            let sx = x + self.rand.next_int_bounded(3) - 1;
            let sy = y + self.rand.next_int_bounded(3) - 1;
            let sz = z + self.rand.next_int_bounded(3) - 1;
            (sx, sy, sz)
        })
    }

    /// `onUpdate`: the thunder on the first tick, then the flicker. Returns
    /// whether the bolt is lit this tick (`lightningState >= 0`), when it
    /// strikes what is in [`LightningBolt::strike_box`] and lights the sky.
    pub fn on_update(&mut self, events: &mut Events) -> bool {
        let [x, y, z] = self.pos;
        if self.lightning_state == 2 {
            let pitch = 0.8 + self.rand.next_float() * 0.2;
            events.sound("ambient.weather.thunder", x, y, z, 10000.0, pitch);
            let pitch = 0.5 + self.rand.next_float() * 0.2;
            events.sound("random.explode", x, y, z, 2.0, pitch);
        }
        self.flickered = false;
        self.lightning_state -= 1;
        if self.lightning_state < 0 {
            if self.bolt_living_time == 0 {
                self.is_dead = true;
            } else if self.lightning_state < -self.rand.next_int_bounded(10) {
                self.bolt_living_time -= 1;
                self.lightning_state = 1;
                self.bolt_vertex = self.rand.next_long();
                self.flickered = true;
            }
        }
        self.lightning_state >= 0
    }

    /// The box `onUpdate` strikes entities in: 3 blocks around the bolt's
    /// foot, 9 up.
    pub fn strike_box(&self) -> AxisAlignedBB {
        let [x, y, z] = self.pos;
        AxisAlignedBB {
            min_x: x - 3.0,
            min_y: y - 3.0,
            min_z: z - 3.0,
            max_x: x + 3.0,
            max_y: y + 6.0 + 3.0,
            max_z: z + 3.0,
        }
    }

    /// `Entity.isInRangeToRenderDist`: drawn within 64 blocks, the average
    /// edge of the bolt's default 0.6 × 1.8 × 0.6 box (exactly 1) times 64.
    pub fn in_range_to_render(&self, x: f64, y: f64, z: f64) -> bool {
        const RANGE: f64 = 64.0;
        let [bx, by, bz] = self.pos;
        let (dx, dy, dz) = (bx - x, by - y, bz - z);
        dx * dx + dy * dy + dz * dz < RANGE * RANGE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::WorldEvent;

    #[test]
    fn a_bolt_thunders_once_and_flickers_out() {
        let mut ev = Events::default();
        let mut b = LightningBolt::new(10.0, 64.0, 10.0);
        assert!(b.on_update(&mut ev), "lit on its first tick");
        let names: Vec<_> =
            ev.0.iter()
                .filter_map(|e| match e {
                    WorldEvent::Sound { name, .. } => Some(name.as_str()),
                    _ => None,
                })
                .collect();
        assert_eq!(names, ["ambient.weather.thunder", "random.explode"]);
        let mut lit = 1;
        for _ in 0..100 {
            if b.is_dead {
                break;
            }
            lit += b.on_update(&mut ev) as i32;
        }
        assert!(b.is_dead);
        assert_eq!(ev.0.len(), 2, "thunder only on the strike");
        // Lit at states 1 and 0 of the strike and of each of 1–3 flickers.
        assert!([4, 6, 8].contains(&lit), "{lit}");
    }
}
