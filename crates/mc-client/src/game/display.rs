//! The blocks' display ticks (`WorldClient.doVoidFogParticles`,
//! `Block.randomDisplayTick`): flames and smoke over torches and lit
//! furnaces, fire's smoke, redstone dust, portal swirls, lava sparks and
//! drips, motes in water and near the void, the enchanting glyphs, and the
//! sounds of fire, flowing water, lava and portals.

use super::Game;
use crate::entity::particle::{MiscFx, NearPlayer, SpawnCtx};
use crate::entity::{Entity, fresh_seed};
use mc_core::{JavaRandom, MathHelper};
use mc_world::block::place::{does_block_have_solid_top_surface, fire_can_catch};

/// `BlockTorch`: how far up and out a torch's tip is from the middle of
/// its block (`0.22F`, `0.27F`).
const TORCH_UP: f64 = 0.219_999_998_807_907_1;
const TORCH_OUT: f64 = 0.270_000_010_728_836_06;

/// `BlockRedstoneRepeater.field_149973_b`: where the movable torch stands
/// for each delay.
const REPEATER_TORCH: [f64; 4] = [-0.0625, 0.0625, 0.1875, 0.3125];

/// `(float)v + f`, widened as Java widens a float expression to double.
fn at(v: i32, f: f32) -> f64 {
    (v as f32 + f) as f64
}

impl Game {
    /// `RenderGlobal.doSpawnParticle` (`World.spawnParticle` on the
    /// client): whether a particle was made.
    pub(super) fn spawn_particle(&mut self, name: &str, pos: [f64; 3], motion: [f64; 3]) -> bool {
        let e = &self.entity.e;
        let mut ctx = SpawnCtx {
            world: &self.world,
            camera: [e.pos_x, e.pos_y, e.pos_z],
            setting: self.rain_settings.particles,
            fx: self.fx_settings,
            rand: &mut self.client_rand,
            players: &[],
        };
        self.effects.spawn(&mut ctx, name, pos, motion)
    }

    /// `doSpawnParticle` handing a `particles.png` particle it made to `f`
    /// with `World.rand`, as `RenderGlobal.playAuxSFX` tints the swirls of
    /// a splash potion.
    pub(super) fn spawn_misc_particle(
        &mut self,
        name: &str,
        pos: [f64; 3],
        motion: [f64; 3],
        f: impl FnOnce(&mut MiscFx, &mut JavaRandom),
    ) {
        let e = &self.entity.e;
        let mut ctx = SpawnCtx {
            world: &self.world,
            camera: [e.pos_x, e.pos_y, e.pos_z],
            setting: self.rain_settings.particles,
            fx: self.fx_settings,
            rand: &mut self.client_rand,
            players: &[],
        };
        if let Some(p) = self.effects.spawn_misc(&mut ctx, name, pos, motion) {
            f(p, &mut self.rand);
        }
    }

    /// `effectRenderer.addEffect(new EntityCrit2FX(theWorld, entity, name,
    /// multiplier))` for the entity `id`, if the world has it.
    pub(super) fn add_crit_emitter(&mut self, id: i32, name: &'static str, multiplier: f32) {
        let Some(target) = self.crit_target(id) else {
            return;
        };
        let e = &self.entity.e;
        let mut ctx = SpawnCtx {
            world: &self.world,
            camera: [e.pos_x, e.pos_y, e.pos_z],
            setting: self.rain_settings.particles,
            fx: self.fx_settings,
            rand: &mut self.client_rand,
            players: &[],
        };
        self.effects
            .add_crit_emitter(&mut ctx, id, target, name, multiplier);
    }

    /// `EffectRenderer.updateEffects`, with what the particles spawn as
    /// they update going through `doSpawnParticle`. The critical-hit
    /// emitters follow their entities while the world has them.
    pub(super) fn update_effects(&mut self) {
        for i in 0..self.effects.emitters.len() {
            let id = self.effects.emitters[i].entity_id;
            if let Some(target) = self.crit_target(id) {
                self.effects.emitters[i].target = target;
            }
        }
        // theWorld.playerEntities: the local player first.
        let near = |e: &Entity| NearPlayer {
            pos: [e.pos_x, e.pos_y, e.pos_z],
            min_y: e.bounding_box.min_y,
            motion_y: e.motion_y,
        };
        let players: Vec<NearPlayer> = std::iter::once(near(&self.entity.e))
            .chain(self.players.iter().map(|p| near(&p.e)))
            .collect();
        let e = &self.entity.e;
        let mut ctx = SpawnCtx {
            world: &self.world,
            camera: [e.pos_x, e.pos_y, e.pos_z],
            setting: self.rain_settings.particles,
            fx: self.fx_settings,
            rand: &mut self.client_rand,
            players: &players,
        };
        self.effects.update(&mut ctx);
    }

    /// `WorldProvider.getWorldHasVoidParticles`: a world that isn't flat,
    /// with a sky (the overworld; a server's Nether and End have none).
    pub fn world_has_void_particles(&self) -> bool {
        match &self.remote {
            Some(r) => r.dimension == 0 && !r.level_type.eq_ignore_ascii_case("flat"),
            None => !self.flat_world,
        }
    }

    /// `WorldProvider.getVoidFogYFactor`: the height (as a fraction of
    /// 256) below which the fog colour darkens, 1 for flat worlds.
    pub fn void_fog_y_factor(&self) -> f64 {
        if self.is_flat_world() { 1.0 } else { 0.031_25 }
    }

    /// `World.getHorizon`: the height the sky's lower plane sits at and
    /// below which the void shows, 0 in a flat world, else 63.
    pub fn horizon(&self) -> f64 {
        if self.is_flat_world() { 0.0 } else { 63.0 }
    }

    /// The horizon as the sky is drawn: [`Game::horizon`] moved by the
    /// Time Changer's "Horizon Y Level".
    pub fn sky_horizon(&self) -> f64 {
        self.horizon() + self.horizon_offset
    }

    /// The time of day as the client shows it (the sky, the light, the sun
    /// and moon, the clock): the Time Changer's, else the world's.
    pub fn sky_time(&self) -> i64 {
        self.visual_day_time.unwrap_or(self.day_time)
    }

    /// The world's terrain type is `WorldType.FLAT`.
    fn is_flat_world(&self) -> bool {
        match &self.remote {
            Some(r) => r.level_type.eq_ignore_ascii_case("flat"),
            None => self.flat_world,
        }
    }

    /// `WorldClient.doVoidFogParticles` at the player's block, after the
    /// world's tick: a thousand random blocks within 16 each tick (the
    /// client world's `rand`), air low down showing the void's dust and
    /// the rest their `randomDisplayTick` (a fresh `Random` each tick).
    pub(super) fn animate_tick(&mut self) {
        let e = &self.entity.e;
        let (px, py, pz) = (
            MathHelper::floor_double(e.pos_x),
            MathHelper::floor_double(e.pos_y),
            MathHelper::floor_double(e.pos_z),
        );
        let void = self.world_has_void_particles();
        let mut rand = JavaRandom::new(fresh_seed());
        for _ in 0..1000 {
            let r = &mut self.client_rand;
            let x = px + r.next_int_bounded(16) - r.next_int_bounded(16);
            let y = py + r.next_int_bounded(16) - r.next_int_bounded(16);
            let z = pz + r.next_int_bounded(16) - r.next_int_bounded(16);
            if self.world.def(x, y, z).is_none() {
                if self.client_rand.next_int_bounded(8) > y && void {
                    let r = &mut self.client_rand;
                    let p = [
                        at(x, r.next_float()),
                        at(y, r.next_float()),
                        at(z, r.next_float()),
                    ];
                    self.spawn_particle("depthsuspend", p, [0.0; 3]);
                }
            } else {
                self.random_display_tick(x, y, z, &mut rand);
            }
        }
    }

    /// `Block.randomDisplayTick` of the block at `(x, y, z)`.
    pub(super) fn random_display_tick(&mut self, x: i32, y: i32, z: i32, rand: &mut JavaRandom) {
        let Some(def) = self.world.def(x, y, z) else {
            return;
        };
        let meta = self.world.metadata(x, y, z);
        match def.name {
            "torch" => self.torch_display(x, y, z, meta),
            "redstone_torch" => self.redstone_torch_display(x, y, z, meta, rand),
            "lit_furnace" => self.furnace_display(x, y, z, meta, rand),
            "fire" => self.fire_display(x, y, z, rand),
            "water" | "flowing_water" => self.liquid_display(x, y, z, meta, false, rand),
            "lava" | "flowing_lava" => self.liquid_display(x, y, z, meta, true, rand),
            "leaves" | "leaves2" => self.leaves_display(x, y, z, rand),
            "redstone_wire" => self.redstone_wire_display(x, y, z, meta, rand),
            "powered_repeater" => self.repeater_display(x, y, z, meta, rand),
            "lit_redstone_ore" => self.redstone_ore_sparkle(x, y, z),
            "portal" => self.portal_display(x, y, z, rand),
            "mycelium" => {
                if rand.next_int_bounded(10) == 0 {
                    let p = [
                        at(x, rand.next_float()),
                        at(y, 1.1),
                        at(z, rand.next_float()),
                    ];
                    self.spawn_particle("townaura", p, [0.0; 3]);
                }
            }
            "ender_chest" => self.ender_chest_display(x, y, z, rand),
            "enchanting_table" => self.enchanting_table_display(x, y, z, rand),
            "end_portal" => {
                let p = [
                    at(x, rand.next_float()),
                    at(y, 0.8),
                    at(z, rand.next_float()),
                ];
                self.spawn_particle("smoke", p, [0.0; 3]);
            }
            "brewing_stand" => {
                let px = (x as f32 + 0.4 + rand.next_float() * 0.2) as f64;
                let py = (y as f32 + 0.7 + rand.next_float() * 0.3) as f64;
                let pz = (z as f32 + 0.4 + rand.next_float() * 0.2) as f64;
                self.spawn_particle("smoke", [px, py, pz], [0.0; 3]);
            }
            // BlockStairs passes it to its model block, and no stair's
            // model block has one.
            _ => {}
        }
    }

    /// Where `BlockTorch` and `BlockRedstoneTorch` put their particles: at
    /// the tip, which leans out from the wall a torch hangs on.
    fn torch_tip(meta: u8, (x, y, z): (f64, f64, f64)) -> [f64; 3] {
        match meta {
            1 => [x - TORCH_OUT, y + TORCH_UP, z],
            2 => [x + TORCH_OUT, y + TORCH_UP, z],
            3 => [x, y + TORCH_UP, z - TORCH_OUT],
            4 => [x, y + TORCH_UP, z + TORCH_OUT],
            _ => [x, y, z],
        }
    }

    /// `BlockTorch.randomDisplayTick`: smoke and a flame at the tip.
    fn torch_display(&mut self, x: i32, y: i32, z: i32, meta: u8) {
        let p = Self::torch_tip(meta, (at(x, 0.5), at(y, 0.7), at(z, 0.5)));
        self.spawn_particle("smoke", p, [0.0; 3]);
        self.spawn_particle("flame", p, [0.0; 3]);
    }

    /// `BlockRedstoneTorch.randomDisplayTick`: a speck of dust about the
    /// tip of a lit one.
    fn redstone_torch_display(&mut self, x: i32, y: i32, z: i32, meta: u8, rand: &mut JavaRandom) {
        let mut jitter = |v: i32, f: f32| at(v, f) + (rand.next_float() - 0.5) as f64 * 0.2;
        let centre = (jitter(x, 0.5), jitter(y, 0.7), jitter(z, 0.5));
        let p = Self::torch_tip(meta, centre);
        self.spawn_particle("reddust", p, [0.0; 3]);
    }

    /// `BlockFurnace.randomDisplayTick` of a lit furnace: smoke and a
    /// flame in front of its mouth.
    fn furnace_display(&mut self, x: i32, y: i32, z: i32, meta: u8, rand: &mut JavaRandom) {
        let cx = x as f32 + 0.5;
        let cy = y as f32 + 0.0 + rand.next_float() * 6.0 / 16.0;
        let cz = z as f32 + 0.5;
        let out = 0.52f32;
        let along = rand.next_float() * 0.6 - 0.3;
        let p = match meta {
            4 => [cx - out, cy, cz + along],
            5 => [cx + out, cy, cz + along],
            2 => [cx + along, cy, cz - out],
            3 => [cx + along, cy, cz + out],
            _ => return,
        };
        let p = p.map(|v| v as f64);
        self.spawn_particle("smoke", p, [0.0; 3]);
        self.spawn_particle("flame", p, [0.0; 3]);
    }

    /// `BlockFire.randomDisplayTick`: its crackle now and then, and large
    /// smoke — over the whole block when it burns on something, else from
    /// the flammable blocks around it.
    fn fire_display(&mut self, x: i32, y: i32, z: i32, rand: &mut JavaRandom) {
        if rand.next_int_bounded(24) == 0 {
            let volume = 1.0 + rand.next_float();
            let pitch = rand.next_float() * 0.7 + 0.3;
            self.events.sound(
                "fire.fire",
                at(x, 0.5),
                at(y, 0.5),
                at(z, 0.5),
                volume,
                pitch,
            );
        }
        let w = &self.world;
        if !does_block_have_solid_top_surface(w, x, y - 1, z) && !fire_can_catch(w, x, y - 1, z) {
            // Two puffs at each side that burns, just inside it.
            let sides = [
                fire_can_catch(w, x - 1, y, z),
                fire_can_catch(w, x + 1, y, z),
                fire_can_catch(w, x, y, z - 1),
                fire_can_catch(w, x, y, z + 1),
                fire_can_catch(w, x, y + 1, z),
            ];
            for (side, burns) in sides.into_iter().enumerate() {
                if !burns {
                    continue;
                }
                for _ in 0..2 {
                    let p = match side {
                        0 => [
                            x as f32 + rand.next_float() * 0.1,
                            y as f32 + rand.next_float(),
                            z as f32 + rand.next_float(),
                        ],
                        1 => [
                            (x + 1) as f32 - rand.next_float() * 0.1,
                            y as f32 + rand.next_float(),
                            z as f32 + rand.next_float(),
                        ],
                        2 => [
                            x as f32 + rand.next_float(),
                            y as f32 + rand.next_float(),
                            z as f32 + rand.next_float() * 0.1,
                        ],
                        3 => [
                            x as f32 + rand.next_float(),
                            y as f32 + rand.next_float(),
                            (z + 1) as f32 - rand.next_float() * 0.1,
                        ],
                        _ => [
                            x as f32 + rand.next_float(),
                            (y + 1) as f32 - rand.next_float() * 0.1,
                            z as f32 + rand.next_float(),
                        ],
                    };
                    self.spawn_particle("largesmoke", p.map(|v| v as f64), [0.0; 3]);
                }
            }
        } else {
            for _ in 0..3 {
                let p = [
                    x as f32 + rand.next_float(),
                    y as f32 + rand.next_float() * 0.5 + 0.5,
                    z as f32 + rand.next_float(),
                ];
                self.spawn_particle("largesmoke", p.map(|v| v as f64), [0.0; 3]);
            }
        }
    }

    /// `BlockLiquid.randomDisplayTick`: motes in still water and the
    /// trickle of flowing water; lava's sparks, pops and rumble under open
    /// air; and either dripping through the ceiling it rests on.
    #[allow(clippy::too_many_arguments)]
    fn liquid_display(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        meta: u8,
        lava: bool,
        rand: &mut JavaRandom,
    ) {
        let meta = meta as i32;
        if !lava {
            if rand.next_int_bounded(10) == 0 && (meta <= 0 || meta >= 8) {
                let p = [
                    at(x, rand.next_float()),
                    at(y, rand.next_float()),
                    at(z, rand.next_float()),
                ];
                self.spawn_particle("suspended", p, [0.0; 3]);
            }
            // A loop over the sides that would spawn splashes runs zero
            // times.
            if rand.next_int_bounded(64) == 0 && meta > 0 && meta < 8 {
                let volume = rand.next_float() * 0.25 + 0.75;
                let pitch = rand.next_float() * 1.0 + 0.5;
                self.events.sound(
                    "liquid.water",
                    at(x, 0.5),
                    at(y, 0.5),
                    at(z, 0.5),
                    volume,
                    pitch,
                );
            }
        }
        // Lava under air (`getMaterial() == air && !isOpaqueCube()`).
        if lava && self.world.def(x, y + 1, z).is_none() {
            if rand.next_int_bounded(100) == 0 {
                let px = at(x, rand.next_float());
                // field_149756_F: the block's maxY, 1.
                let py = y as f64 + 1.0;
                let pz = at(z, rand.next_float());
                self.spawn_particle("lava", [px, py, pz], [0.0; 3]);
                let volume = 0.2 + rand.next_float() * 0.2;
                let pitch = 0.9 + rand.next_float() * 0.15;
                self.events
                    .sound("liquid.lavapop", px, py, pz, volume, pitch);
            }
            if rand.next_int_bounded(200) == 0 {
                let volume = 0.2 + rand.next_float() * 0.2;
                let pitch = 0.9 + rand.next_float() * 0.15;
                self.events
                    .sound("liquid.lava", x as f64, y as f64, z as f64, volume, pitch);
            }
        }
        if rand.next_int_bounded(10) == 0
            && does_block_have_solid_top_surface(&self.world, x, y - 1, z)
            && !self
                .world
                .def(x, y - 2, z)
                .is_some_and(|d| d.material.blocks_movement)
        {
            let px = at(x, rand.next_float());
            let py = y as f64 - 1.05;
            let pz = at(z, rand.next_float());
            let name = if lava { "dripLava" } else { "dripWater" };
            self.spawn_particle(name, [px, py, pz], [0.0; 3]);
        }
    }

    /// `BlockLeaves.randomDisplayTick`: in the rain, leaves under the open
    /// sky drip from their underside.
    fn leaves_display(&mut self, x: i32, y: i32, z: i32, rand: &mut JavaRandom) {
        let raining = self.weather.is_raining();
        if self.world.can_lightning_strike_at(x, y + 1, z, raining)
            && !does_block_have_solid_top_surface(&self.world, x, y - 1, z)
            && rand.next_int_bounded(15) == 1
        {
            let px = at(x, rand.next_float());
            let py = y as f64 - 0.05;
            let pz = at(z, rand.next_float());
            self.spawn_particle("dripWater", [px, py, pz], [0.0; 3]);
        }
    }

    /// `BlockRedstoneWire.randomDisplayTick`: powered dust gives off specks
    /// as bright as its power.
    fn redstone_wire_display(&mut self, x: i32, y: i32, z: i32, meta: u8, rand: &mut JavaRandom) {
        if meta == 0 {
            return;
        }
        let px = x as f64 + 0.5 + (rand.next_float() as f64 - 0.5) * 0.2;
        let py = at(y, 0.0625);
        let pz = z as f64 + 0.5 + (rand.next_float() as f64 - 0.5) * 0.2;
        let f = meta as f32 / 15.0;
        let red = f * 0.6 + 0.4;
        let green = (f * f * 0.7 - 0.5).max(0.0);
        let blue = (f * f * 0.6 - 0.7).max(0.0);
        self.spawn_particle(
            "reddust",
            [px, py, pz],
            [red as f64, green as f64, blue as f64],
        );
    }

    /// `BlockRedstoneRepeater.randomDisplayTick` of a powered repeater: a
    /// speck at one of its two torches.
    fn repeater_display(&mut self, x: i32, y: i32, z: i32, meta: u8, rand: &mut JavaRandom) {
        let dir = meta & 3;
        let mut jitter = |v: i32, f: f32| at(v, f) + (rand.next_float() - 0.5) as f64 * 0.2;
        let (px, py, pz) = (jitter(x, 0.5), jitter(y, 0.4), jitter(z, 0.5));
        let (mut dx, mut dz) = (0.0, 0.0);
        if rand.next_int_bounded(2) == 0 {
            // The fixed torch at the back.
            match dir {
                0 => dz = -0.3125,
                1 => dx = 0.3125,
                2 => dz = 0.3125,
                _ => dx = -0.3125,
            }
        } else {
            let t = REPEATER_TORCH[((meta & 12) >> 2) as usize];
            match dir {
                0 => dz = t,
                1 => dx = -t,
                2 => dz = -t,
                _ => dx = t,
            }
        }
        self.spawn_particle("reddust", [px + dx, py, pz + dz], [0.0; 3]);
    }

    /// `BlockRedstoneOre.func_150186_m`: six specks on the faces that are
    /// not covered, from the world's own `rand`. (`py < 0`, not `< y`, is
    /// vanilla's.)
    pub(super) fn redstone_ore_sparkle(&mut self, x: i32, y: i32, z: i32) {
        let d = 0.0625;
        for i in 0..6 {
            let r = &mut self.client_rand;
            let mut px = at(x, r.next_float());
            let mut py = at(y, r.next_float());
            let mut pz = at(z, r.next_float());
            let open = |dx: i32, dy: i32, dz: i32| {
                !self
                    .world
                    .def(x + dx, y + dy, z + dz)
                    .is_some_and(|b| b.opaque_cube)
            };
            match i {
                0 if open(0, 1, 0) => py = (y + 1) as f64 + d,
                1 if open(0, -1, 0) => py = y as f64 - d,
                2 if open(0, 0, 1) => pz = (z + 1) as f64 + d,
                3 if open(0, 0, -1) => pz = z as f64 - d,
                4 if open(1, 0, 0) => px = (x + 1) as f64 + d,
                5 if open(-1, 0, 0) => px = x as f64 - d,
                _ => {}
            }
            if px < x as f64
                || px > (x + 1) as f64
                || py < 0.0
                || py > (y + 1) as f64
                || pz < z as f64
                || pz > (z + 1) as f64
            {
                self.spawn_particle("reddust", [px, py, pz], [0.0; 3]);
            }
        }
    }

    /// `BlockPortal.randomDisplayTick`: its hum now and then, and four
    /// specks drawn in from either face.
    fn portal_display(&mut self, x: i32, y: i32, z: i32, rand: &mut JavaRandom) {
        if rand.next_int_bounded(100) == 0 {
            let pitch = rand.next_float() * 0.4 + 0.8;
            self.events.sound(
                "portal.portal",
                x as f64 + 0.5,
                y as f64 + 0.5,
                z as f64 + 0.5,
                0.5,
                pitch,
            );
        }
        let portal = |w: &crate::world_view::ClientWorld, x: i32| {
            w.def(x, y, z).is_some_and(|d| d.name == "portal")
        };
        // A portal running along X has its faces on the Z sides.
        let along_x = portal(&self.world, x - 1) || portal(&self.world, x + 1);
        for _ in 0..4 {
            let mut px = at(x, rand.next_float());
            let py = at(y, rand.next_float());
            let mut pz = at(z, rand.next_float());
            let s = rand.next_int_bounded(2) * 2 - 1;
            let mut vx = (rand.next_float() as f64 - 0.5) * 0.5;
            let vy = (rand.next_float() as f64 - 0.5) * 0.5;
            let mut vz = (rand.next_float() as f64 - 0.5) * 0.5;
            if !along_x {
                px = x as f64 + 0.5 + 0.25 * s as f64;
                vx = (rand.next_float() * 2.0 * s as f32) as f64;
            } else {
                pz = z as f64 + 0.5 + 0.25 * s as f64;
                vz = (rand.next_float() * 2.0 * s as f32) as f64;
            }
            self.spawn_particle("portal", [px, py, pz], [vx, vy, vz]);
        }
    }

    /// `BlockEnderChest.randomDisplayTick`: three portal specks drawn in
    /// at its corners.
    fn ender_chest_display(&mut self, x: i32, y: i32, z: i32, rand: &mut JavaRandom) {
        for _ in 0..3 {
            // The x and z drawn here are overwritten below.
            rand.next_float();
            let py = at(y, rand.next_float());
            rand.next_float();
            let sx = rand.next_int_bounded(2) * 2 - 1;
            let sz = rand.next_int_bounded(2) * 2 - 1;
            rand.next_float();
            let vy = (rand.next_float() as f64 - 0.5) * 0.125;
            rand.next_float();
            let pz = z as f64 + 0.5 + 0.25 * sz as f64;
            let vz = (rand.next_float() * 1.0 * sz as f32) as f64;
            let px = x as f64 + 0.5 + 0.25 * sx as f64;
            let vx = (rand.next_float() * 1.0 * sx as f32) as f64;
            self.spawn_particle("portal", [px, py, pz], [vx, vy, vz]);
        }
    }

    /// `BlockEnchantmentTable.randomDisplayTick`: now and then a glyph
    /// flies from each bookshelf two blocks out (on the table's level or
    /// one up) with nothing between.
    fn enchanting_table_display(&mut self, x: i32, y: i32, z: i32, rand: &mut JavaRandom) {
        const BOOKSHELF: u16 = 47;
        for bx in x - 2..=x + 2 {
            let mut bz = z - 2;
            while bz <= z + 2 {
                // The ring two out: past the inner columns' middle.
                if bx > x - 2 && bx < x + 2 && bz == z - 1 {
                    bz = z + 2;
                }
                if rand.next_int_bounded(16) == 0 {
                    for by in y..=y + 1 {
                        if self.world.block(bx, by, bz) != BOOKSHELF {
                            continue;
                        }
                        // Java's division truncates towards zero.
                        let between = self.world.block((bx - x) / 2 + x, by, (bz - z) / 2 + z);
                        if between != 0 {
                            break;
                        }
                        let motion = [
                            ((bx - x) as f32 + rand.next_float()) as f64 - 0.5,
                            ((by - y) as f32 - rand.next_float() - 1.0) as f64,
                            ((bz - z) as f32 + rand.next_float()) as f64 - 0.5,
                        ];
                        let p = [x as f64 + 0.5, y as f64 + 2.0, z as f64 + 0.5];
                        self.spawn_particle("enchantmenttable", p, motion);
                    }
                }
                bz += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::WorldEvent;
    use crate::entity::particle::{FxSettings, MiscKind};
    use crate::entity::player::PlayerEntity;
    use crate::player::{GameType, PlayerState};
    use crate::world_view::ClientWorld;
    use mc_world::Chunk;
    use mc_world::block::{VanillaBlocks, block_by_name};

    /// A game with a stone floor at y 63 and the player standing on it.
    fn game() -> Game {
        let mut world = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        for x in 0..16 {
            for z in 0..16 {
                c.set_block(x, 63, z, 1, 0, &VanillaBlocks);
            }
        }
        c.generate_skylight_map(&VanillaBlocks);
        world.insert(c);
        let mut entity = PlayerEntity::new();
        entity.place(8.5, 64.0, 8.5, 0.0, 90.0);
        Game::new(world, PlayerState::new(GameType::Survival), entity, 0, 0)
    }

    /// Sets a block as it stands, without its callbacks.
    fn set(g: &mut Game, x: i32, y: i32, z: i32, name: &str, meta: u8) {
        let id = block_by_name(name).map_or(0, |b| b.id);
        g.world.set_block(x, y, z, id, meta);
    }

    fn kinds(g: &Game) -> Vec<MiscKind> {
        g.effects.misc.iter().map(|p| p.kind).collect()
    }

    #[test]
    fn a_torch_on_a_wall_smokes_and_burns_at_its_tip() {
        let mut g = game();
        set(&mut g, 8, 65, 8, "torch", 1);
        let mut rand = JavaRandom::new(1);
        g.random_display_tick(8, 65, 8, &mut rand);
        assert_eq!(kinds(&g), [MiscKind::Smoke, MiscKind::Flame]);
        let p = &g.effects.misc[1].e;
        // Leaning out from a wall on its west: towards -X, up 0.22 (from
        // `(float)y + 0.7F`).
        assert_eq!(p.pos_x, 8.5 - TORCH_OUT);
        assert_eq!(p.pos_y, (65.0f32 + 0.7) as f64 + TORCH_UP);
        assert!((p.pos_y - 65.92).abs() < 1e-5);
        assert_eq!(p.pos_z, 8.5);
    }

    #[test]
    fn a_lit_furnace_flames_at_its_front_only() {
        let mut g = game();
        set(&mut g, 8, 64, 8, "lit_furnace", 3);
        set(&mut g, 9, 64, 8, "furnace", 3);
        let mut rand = JavaRandom::new(1);
        for _ in 0..10 {
            g.random_display_tick(8, 64, 8, &mut rand);
            g.random_display_tick(9, 64, 8, &mut rand);
        }
        assert_eq!(g.effects.misc.len(), 20, "smoke and a flame each time");
        for p in g.effects.misc.iter().filter(|p| p.kind == MiscKind::Flame) {
            // Meta 3 faces +Z: 0.52 out from the middle.
            assert!((p.e.pos_z - 9.02).abs() < 1e-5);
            assert!((8.2..=8.8).contains(&p.e.pos_x));
            assert!((64.0..64.375).contains(&p.e.pos_y));
        }
    }

    #[test]
    fn redstone_dust_and_torches_give_off_red_specks_when_powered() {
        let mut g = game();
        set(&mut g, 8, 64, 8, "redstone_wire", 0);
        set(&mut g, 9, 64, 8, "redstone_wire", 15);
        set(&mut g, 10, 64, 8, "redstone_torch", 5);
        set(&mut g, 11, 64, 8, "unlit_redstone_torch", 5);
        set(&mut g, 12, 64, 8, "powered_repeater", 0);
        set(&mut g, 13, 64, 8, "unpowered_repeater", 0);
        let mut rand = JavaRandom::new(1);
        for x in 8..14 {
            g.random_display_tick(x, 64, 8, &mut rand);
        }
        assert_eq!(kinds(&g), [MiscKind::Reddust; 3]);
        let wire = &g.effects.misc[0];
        assert!(
            wire.color[0] > 0.48 && wire.color[1] > 0.0,
            "full power is orange"
        );
        assert!((wire.e.pos_y - 64.0625).abs() < 1e-6);
    }

    #[test]
    fn lit_redstone_ore_sparkles_on_its_open_faces() {
        let mut g = game();
        set(&mut g, 8, 64, 8, "lit_redstone_ore", 0);
        // Covered on all sides but the top.
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            set(&mut g, 8 + dx, 64, 8 + dz, "stone", 0);
        }
        let mut rand = JavaRandom::new(1);
        g.random_display_tick(8, 64, 8, &mut rand);
        // The top face and (vanilla's `py < 0`) not the stone below.
        assert_eq!(g.effects.misc.len(), 1);
        assert!((g.effects.misc[0].e.pos_y - 65.0625).abs() < 1e-9);
        set(&mut g, 8, 64, 8, "redstone_ore", 0);
        g.random_display_tick(8, 64, 8, &mut rand);
        assert_eq!(g.effects.misc.len(), 1, "unlit ore is dark");
    }

    #[test]
    fn fire_smokes_and_crackles() {
        let mut g = game();
        set(&mut g, 8, 64, 8, "fire", 0);
        let mut rand = JavaRandom::new(1);
        for _ in 0..100 {
            g.random_display_tick(8, 64, 8, &mut rand);
        }
        assert_eq!(g.effects.misc.len(), 300, "three puffs on solid ground");
        assert!(
            g.effects
                .misc
                .iter()
                .all(|p| p.kind == MiscKind::Smoke && (64.5..65.0).contains(&p.e.pos_y))
        );
        let crackles = g
            .events
            .0
            .iter()
            .filter(|e| matches!(e, WorldEvent::Sound { name, .. } if name == "fire.fire"))
            .count();
        assert!(crackles > 0 && crackles < 15, "one in 24: {crackles}");
        // Hanging off a log in mid-air: smoke just inside the log's side.
        g.effects.clear();
        set(&mut g, 8, 70, 8, "fire", 0);
        set(&mut g, 9, 70, 8, "log", 0);
        g.random_display_tick(8, 70, 8, &mut rand);
        assert_eq!(g.effects.misc.len(), 2);
        assert!(g.effects.misc.iter().all(|p| p.e.pos_x > 8.9 - 1e-6));
    }

    #[test]
    fn water_holds_motes_and_drips_through_its_floor() {
        let mut g = game();
        // Water resting on the stone, with air under the stone.
        set(&mut g, 8, 64, 8, "water", 0);
        set(&mut g, 8, 62, 8, "air", 0);
        set(&mut g, 8, 61, 8, "air", 0);
        g.entity.e.set_position(8.5, 62.0, 8.5);
        let mut rand = JavaRandom::new(1);
        for _ in 0..200 {
            g.random_display_tick(8, 64, 8, &mut rand);
        }
        let ks = kinds(&g);
        let motes = ks.iter().filter(|k| **k == MiscKind::Suspend).count();
        let drips = ks.iter().filter(|k| **k == MiscKind::DripWater).count();
        assert!(motes > 5 && drips > 5, "{motes} motes, {drips} drips");
        for p in g
            .effects
            .misc
            .iter()
            .filter(|p| p.kind == MiscKind::DripWater)
        {
            assert!((p.e.pos_y - 62.95).abs() < 1e-9, "under the stone");
        }
        // Flowing water makes no motes but trickles audibly.
        g.effects.clear();
        set(&mut g, 8, 64, 8, "flowing_water", 3);
        for _ in 0..500 {
            g.random_display_tick(8, 64, 8, &mut rand);
        }
        assert!(!kinds(&g).contains(&MiscKind::Suspend));
        assert!(
            g.events
                .0
                .iter()
                .any(|e| matches!(e, WorldEvent::Sound { name, .. } if name == "liquid.water"))
        );
    }

    #[test]
    fn lava_under_the_sky_pops_and_rumbles() {
        let mut g = game();
        set(&mut g, 8, 64, 8, "lava", 0);
        let mut rand = JavaRandom::new(1);
        for _ in 0..1000 {
            g.random_display_tick(8, 64, 8, &mut rand);
        }
        let sparks = kinds(&g).iter().filter(|k| **k == MiscKind::Lava).count();
        assert!((3..25).contains(&sparks), "one in 100: {sparks}");
        let sound = |name: &str| {
            g.events
                .0
                .iter()
                .any(|e| matches!(e, WorldEvent::Sound { name: n, .. } if n == name))
        };
        assert!(sound("liquid.lavapop") && sound("liquid.lava"));
        // Covered over: nothing.
        g.effects.clear();
        set(&mut g, 8, 65, 8, "stone", 0);
        for _ in 0..1000 {
            g.random_display_tick(8, 64, 8, &mut rand);
        }
        assert!(!kinds(&g).contains(&MiscKind::Lava));
    }

    #[test]
    fn leaves_drip_only_in_the_rain() {
        let mut g = game();
        set(&mut g, 8, 70, 8, "leaves", 0);
        let mut rand = JavaRandom::new(1);
        for _ in 0..300 {
            g.random_display_tick(8, 70, 8, &mut rand);
        }
        assert!(g.effects.misc.is_empty());
        g.weather = crate::weather::WeatherState::new(crate::level::WeatherClock {
            raining: true,
            ..Default::default()
        });
        g.entity.e.set_position(8.5, 68.0, 8.5);
        for _ in 0..300 {
            g.random_display_tick(8, 70, 8, &mut rand);
        }
        assert!(!g.effects.misc.is_empty());
        assert!(kinds(&g).iter().all(|k| *k == MiscKind::DripWater));
    }

    #[test]
    fn a_portal_swirls_from_its_faces() {
        let mut g = game();
        // A portal running along X: its faces look along Z.
        for x in 7..=9 {
            set(&mut g, x, 65, 8, "portal", 1);
        }
        let mut rand = JavaRandom::new(1);
        g.random_display_tick(8, 65, 8, &mut rand);
        assert_eq!(kinds(&g), [MiscKind::Portal; 4]);
        for p in &g.effects.misc {
            let off = (p.origin[2] - 8.5).abs();
            assert!((off - 0.25).abs() < 1e-9, "a quarter out on a face");
        }
    }

    #[test]
    fn an_enchanting_table_draws_glyphs_from_open_bookshelves() {
        let mut g = game();
        set(&mut g, 8, 64, 8, "enchanting_table", 0);
        set(&mut g, 10, 64, 8, "bookshelf", 0);
        let mut rand = JavaRandom::new(1);
        for _ in 0..200 {
            g.random_display_tick(8, 64, 8, &mut rand);
        }
        assert!(!g.effects.misc.is_empty());
        for p in &g.effects.misc {
            assert_eq!(p.kind, MiscKind::Enchantment);
            assert_eq!(p.origin, [8.5, 66.0, 8.5], "above the table");
            assert!(p.e.motion_x > 1.0, "from the shelf on +X");
        }
        // Blocked by a block between them.
        g.effects.clear();
        set(&mut g, 9, 64, 8, "stone", 0);
        for _ in 0..200 {
            g.random_display_tick(8, 64, 8, &mut rand);
        }
        assert!(g.effects.misc.is_empty());
    }

    #[test]
    fn the_void_shows_its_dust_low_down_except_in_flat_worlds() {
        let mut g = game();
        g.entity.e.set_position(8.5, 2.0, 8.5);
        for _ in 0..5 {
            g.animate_tick();
        }
        assert!(kinds(&g).contains(&MiscKind::Aura));
        g.effects.clear();
        g.flat_world = true;
        for _ in 0..5 {
            g.animate_tick();
        }
        assert!(g.effects.misc.is_empty());
        // Nor high up, nor with OptiFine's void particles off.
        g.flat_world = false;
        g.entity.e.set_position(8.5, 100.0, 8.5);
        g.animate_tick();
        assert!(g.effects.misc.is_empty());
        g.entity.e.set_position(8.5, 2.0, 8.5);
        g.fx_settings = FxSettings {
            void: false,
            ..FxSettings::default()
        };
        g.animate_tick();
        assert!(g.effects.misc.is_empty());
    }

    #[test]
    fn display_ticks_reach_blocks_around_the_player() {
        let mut g = game();
        g.client_rand = JavaRandom::new(1);
        set(&mut g, 10, 64, 10, "torch", 5);
        g.entity.e.set_position(8.5, 64.0, 8.5);
        // Each tick tries a thousand blocks, each axis off by the difference
        // of two `nextInt(16)`: two blocks out on X and Z that is
        // 14·16·14 / 256³ a try, about 37 visits in 200 ticks.
        let mut flames = 0;
        for _ in 0..200 {
            g.animate_tick();
            flames += kinds(&g).iter().filter(|k| **k == MiscKind::Flame).count();
            g.effects.clear();
        }
        assert!((20..60).contains(&flames), "{flames} flames");
    }
}
