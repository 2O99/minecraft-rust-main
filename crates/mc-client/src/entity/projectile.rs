//! Projectiles as a client world holds them: `EntityThrowable` (snowballs,
//! eggs, ender pearls, splash potions and bottles o' enchanting),
//! `EntityArrow` and `EntityFishHook`.
//!
//! A server spawns them (`S0EPacketSpawnObject`) and removes them; in
//! between they fly on by themselves from the positions and velocities it
//! sends. What they hit is the server's to decide — on a client world the
//! thrown items only look for blocks, and an arrow striking another player
//! vanishes here because `EntityOtherPlayerMP.attackEntityFrom` says yes.

use super::{Entity, Events, MoveOpts};
use crate::world_view::ClientWorld;
use mc_core::{MathHelper, Vec3};
use mc_physics::AxisAlignedBB;
use mc_world::block::shape::{self, BlockHit};
use std::f64::consts::PI;

/// An entity a projectile can strike on a client world: the players and
/// falling blocks (`canBeCollidedWith`), with what `attackEntityFrom`
/// answers there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub id: i32,
    pub bounding_box: AxisAlignedBB,
    /// `attackEntityFrom` returns true: `EntityOtherPlayerMP` always does,
    /// `EntityClientPlayerMP` and falling blocks never do.
    pub takes_hits: bool,
    /// `instanceof EntityPlayer`
    pub player: bool,
    /// `capabilities.disableDamage`: a player in creative mode.
    pub damage_disabled: bool,
}

/// What `World.updateEntityWithOptionalForce` does before `onUpdate`.
fn world_tick(e: &mut Entity) {
    e.last_tick_pos_x = e.pos_x;
    e.last_tick_pos_y = e.pos_y;
    e.last_tick_pos_z = e.pos_z;
    e.prev_rotation_yaw = e.rotation_yaw;
    e.prev_rotation_pitch = e.rotation_pitch;
    e.ticks_existed += 1;
}

/// `Entity.onEntityUpdate` on a client world, for an entity that neither
/// sprints nor rides. (The splash's sound, like every sound an entity
/// plays on a client world, is for the caller to drop.)
fn base_tick(e: &mut Entity, world: &ClientWorld, events: &mut Events) {
    e.prev_distance_walked_modified = e.distance_walked_modified;
    e.prev_pos_x = e.pos_x;
    e.prev_pos_y = e.pos_y;
    e.prev_pos_z = e.pos_z;
    e.prev_rotation_pitch = e.rotation_pitch;
    e.prev_rotation_yaw = e.rotation_yaw;
    e.handle_water_movement(world, true, "game.neutral.swim.splash", events);
    // `if (worldObj.isClient) fire = 0`
    e.fire = 0;
    if e.handle_lava_movement(world) {
        // setOnFireFromLava: attackEntityFrom does nothing to these, and the
        // fire is put out again next tick.
        e.fire = e.fire.max(15 * 20);
        e.fall_distance *= 0.5;
    }
    if e.pos_y < -64.0 {
        // kill()
        e.is_dead = true;
    }
    e.first_update = false;
}

/// The yaw and pitch of a heading, in degrees (`Math.atan2` of the motion,
/// the horizontal speed through `MathHelper.sqrt_double`'s float).
fn heading(x: f64, y: f64, z: f64) -> (f32, f32) {
    let horizontal = MathHelper::sqrt_double(x * x + z * z);
    (
        (x.atan2(z) * 180.0 / PI) as f32,
        (y.atan2(horizontal as f64) * 180.0 / PI) as f32,
    )
}

/// The turn every projectile makes towards its heading: `prevRotation*`
/// unwound to within 180° of the new angles, then a fifth of the way.
fn ease_rotation(e: &mut Entity) {
    while e.rotation_pitch - e.prev_rotation_pitch < -180.0 {
        e.prev_rotation_pitch -= 360.0;
    }
    while e.rotation_pitch - e.prev_rotation_pitch >= 180.0 {
        e.prev_rotation_pitch += 360.0;
    }
    while e.rotation_yaw - e.prev_rotation_yaw < -180.0 {
        e.prev_rotation_yaw -= 360.0;
    }
    while e.rotation_yaw - e.prev_rotation_yaw >= 180.0 {
        e.prev_rotation_yaw += 360.0;
    }
    e.rotation_pitch = e.prev_rotation_pitch + (e.rotation_pitch - e.prev_rotation_pitch) * 0.2;
    e.rotation_yaw = e.prev_rotation_yaw + (e.rotation_yaw - e.prev_rotation_yaw) * 0.2;
}

/// Turn to face the heading of the velocity, as `setVelocity` does for
/// projectiles whose rotation was never set.
fn face_velocity(e: &mut Entity) -> bool {
    if e.prev_rotation_pitch == 0.0 && e.prev_rotation_yaw == 0.0 {
        let (yaw, pitch) = heading(e.motion_x, e.motion_y, e.motion_z);
        e.rotation_yaw = yaw;
        e.prev_rotation_yaw = yaw;
        e.rotation_pitch = pitch;
        e.prev_rotation_pitch = pitch;
        return true;
    }
    false
}

/// The four bubbles a projectile under water trails.
fn bubbles(e: &Entity, events: &mut Events) {
    for _ in 0..4 {
        let f = 0.25f32 as f64;
        events.particle(
            "bubble",
            [
                e.pos_x - e.motion_x * f,
                e.pos_y - e.motion_y * f,
                e.pos_z - e.motion_z * f,
            ],
            [e.motion_x, e.motion_y, e.motion_z],
        );
    }
}

/// The entity the segment `start → end` comes nearest through, among the
/// targets inside `region` (`getEntitiesWithinAABBExcludingEntity`, each
/// box grown by 0.3 for `calculateIntercept`); `skip` is left out.
fn struck_target(
    targets: &[Target],
    region: &AxisAlignedBB,
    start: Vec3,
    end: Vec3,
    skip: Option<i32>,
) -> Option<Target> {
    let mut best = None;
    let mut best_distance = 0.0;
    for t in targets {
        if Some(t.id) == skip || !t.bounding_box.intersects_with(region) {
            continue;
        }
        let grown = t
            .bounding_box
            .expand(0.3f32 as f64, 0.3f32 as f64, 0.3f32 as f64);
        if let Some((hit, _)) = grown.calculate_intercept(start, end) {
            let d = start.distance_to(hit);
            if d < best_distance || best_distance == 0.0 {
                best = Some(*t);
                best_distance = d;
            }
        }
    }
    best
}

/// What a thrown item is: the `EntityThrowable` subclass, which item
/// `RenderSnowball` draws for it, and how fast it falls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThrownKind {
    /// `EntitySnowball` (object type 61)
    Snowball,
    /// `EntityEgg` (62)
    Egg,
    /// `EntityEnderPearl` (65)
    EnderPearl,
    /// `EntityPotion` (73), with the damage value of its potion.
    Potion(i32),
    /// `EntityExpBottle` (75)
    ExpBottle,
}

impl ThrownKind {
    /// `getGravityVelocity`. (CheatBreaker's Potion Abuse module, which
    /// changes a potion's, is not ported.)
    pub fn gravity(self) -> f32 {
        match self {
            ThrownKind::Potion(_) => 0.05,
            ThrownKind::ExpBottle => 0.07,
            _ => 0.03,
        }
    }

    /// The item icon `RenderSnowball` draws (`getIconFromDamage`; a
    /// potion's is its splash bottle, `RenderSnowball(potionitem, 16384)`).
    pub fn icon(self) -> &'static str {
        match self {
            ThrownKind::Snowball => "snowball",
            ThrownKind::Egg => "egg",
            ThrownKind::EnderPearl => "ender_pearl",
            ThrownKind::Potion(_) => "potion_bottle_splash",
            ThrownKind::ExpBottle => "experience_bottle",
        }
    }
}

/// `EntityThrowable` on a client world.
#[derive(Debug, Clone)]
pub struct Throwable {
    pub e: Entity,
    pub kind: ThrownKind,
    /// `throwableShake`
    pub shake: i32,
    /// `ticksInAir`
    ticks_in_air: i32,
}

impl Throwable {
    /// `EntityThrowable(World, x, y, z)`: a quarter-block box, centred on
    /// the position.
    pub fn new(x: f64, y: f64, z: f64, kind: ThrownKind) -> Self {
        let mut e = Entity::new();
        e.set_size(0.25, 0.25);
        e.set_position(x, y, z);
        e.y_offset = 0.0;
        // RenderManager.renderEntityStatic: lastTickPos = pos before the
        // first tick.
        e.last_tick_pos_x = x;
        e.last_tick_pos_y = y;
        e.last_tick_pos_z = z;
        Throwable {
            e,
            kind,
            shake: 0,
            ticks_in_air: 0,
        }
    }

    /// `setVelocity`: the first velocity also turns it to its heading.
    pub fn set_velocity(&mut self, x: f64, y: f64, z: f64) {
        self.e.motion_x = x;
        self.e.motion_y = y;
        self.e.motion_z = z;
        face_velocity(&mut self.e);
    }

    /// `EntityThrowable.onUpdate` on a client world.
    pub fn on_update(&mut self, world: &ClientWorld, events: &mut Events) {
        let e = &mut self.e;
        world_tick(e);
        base_tick(e, world, events);
        if self.shake > 0 {
            self.shake -= 1;
        }
        // inGround is only ever read from NBT: a client's never lands.
        self.ticks_in_air += 1;
        let start = Vec3::new(e.pos_x, e.pos_y, e.pos_z);
        let end = Vec3::new(
            e.pos_x + e.motion_x,
            e.pos_y + e.motion_y,
            e.pos_z + e.motion_z,
        );
        // World.rayTraceBlocks; the entities in the way are only looked for
        // on a server.
        if let Some(hit) = shape::ray_trace_blocks(world, start, end, false, false, false) {
            // A portal (setInPortal) only takes it anywhere on a server.
            if world.block(hit.x, hit.y, hit.z) != 90 {
                self.on_impact(events);
            }
        }
        let e = &mut self.e;
        e.pos_x += e.motion_x;
        e.pos_y += e.motion_y;
        e.pos_z += e.motion_z;
        let (yaw, pitch) = heading(e.motion_x, e.motion_y, e.motion_z);
        e.rotation_yaw = yaw;
        e.rotation_pitch = pitch;
        ease_rotation(e);
        let mut drag = 0.99f32;
        let gravity = self.kind.gravity();
        if e.in_water {
            bubbles(e, events);
            drag = 0.8;
        }
        e.motion_x *= drag as f64;
        e.motion_y *= drag as f64;
        e.motion_z *= drag as f64;
        e.motion_y -= gravity as f64;
        let (x, y, z) = (e.pos_x, e.pos_y, e.pos_z);
        e.set_position(x, y, z);
    }

    /// `onImpact` on a client world: only the particles. (A server removes
    /// it and plays the splash, `playAuxSFX(2002)`, for the bottles.)
    fn on_impact(&mut self, events: &mut Events) {
        let e = &mut self.e;
        match self.kind {
            ThrownKind::Snowball | ThrownKind::Egg => {
                for _ in 0..8 {
                    events.particle("snowballpoof", [e.pos_x, e.pos_y, e.pos_z], [0.0; 3]);
                }
            }
            ThrownKind::EnderPearl => {
                for _ in 0..32 {
                    let y = e.pos_y + e.rand.next_double() * 2.0;
                    let vx = e.rand.next_gaussian();
                    let vz = e.rand.next_gaussian();
                    events.particle("portal", [e.pos_x, y, e.pos_z], [vx, 0.0, vz]);
                }
            }
            ThrownKind::Potion(_) | ThrownKind::ExpBottle => {}
        }
    }
}

/// What an arrow struck this tick.
enum Struck {
    Entity(Target),
    Block(BlockHit),
}

/// `EntityArrow` on a client world.
#[derive(Debug, Clone)]
pub struct Arrow {
    pub e: Entity,
    /// `shootingEntity`: the living entity a server named, by id.
    pub shooter: Option<i32>,
    /// `field_145791_d` …: the block it last stuck in.
    tile: (i32, i32, i32),
    /// `field_145790_g` (`null` until it sticks somewhere) and `inData`.
    in_tile: Option<u16>,
    in_data: u8,
    /// `inGround`
    pub in_ground: bool,
    /// `arrowShake`: the quiver after it sticks.
    pub shake: i32,
    ticks_in_ground: i32,
    ticks_in_air: i32,
    /// `getIsCritical`: bit 1 of watched byte 16.
    pub critical: bool,
}

impl Arrow {
    /// `EntityArrow.damage`, which a server never sends.
    const DAMAGE: f64 = 2.0;

    /// `EntityArrow(World, x, y, z)`: a half-block box.
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        let mut e = Entity::new();
        e.set_size(0.5, 0.5);
        e.set_position(x, y, z);
        e.y_offset = 0.0;
        e.last_tick_pos_x = x;
        e.last_tick_pos_y = y;
        e.last_tick_pos_z = z;
        Arrow {
            e,
            shooter: None,
            tile: (-1, -1, -1),
            in_tile: None,
            in_data: 0,
            in_ground: false,
            shake: 0,
            ticks_in_ground: 0,
            ticks_in_air: 0,
            critical: false,
        }
    }

    /// `setVelocity`: the first velocity also turns it to its heading.
    pub fn set_velocity(&mut self, x: f64, y: f64, z: f64) {
        let e = &mut self.e;
        e.motion_x = x;
        e.motion_y = y;
        e.motion_z = z;
        if face_velocity(e) {
            let (px, py, pz, yaw, pitch) =
                (e.pos_x, e.pos_y, e.pos_z, e.rotation_yaw, e.rotation_pitch);
            e.set_location_and_angles(px, py, pz, yaw, pitch);
            self.ticks_in_ground = 0;
        }
    }

    /// `setPositionAndRotation2`: straight there, without being lifted out
    /// of blocks.
    pub fn set_position_and_rotation2(&mut self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) {
        self.e.set_position(x, y, z);
        self.e.set_rotation(yaw, pitch);
    }

    /// `EntityArrow.onUpdate` on a client world.
    pub fn on_update(&mut self, world: &ClientWorld, targets: &[Target], events: &mut Events) {
        let e = &mut self.e;
        world_tick(e);
        base_tick(e, world, events);
        face_velocity(e);
        let (tx, ty, tz) = self.tile;
        let block = world.block(tx, ty, tz);
        if block != 0 {
            let pos = Vec3::new(e.pos_x, e.pos_y, e.pos_z);
            if shape::collision_box(world, tx, ty, tz).is_some_and(|bb| bb.is_vec_inside(pos)) {
                self.in_ground = true;
            }
        }
        if self.shake > 0 {
            self.shake -= 1;
        }
        if self.in_ground {
            let meta = world.metadata(tx, ty, tz);
            if Some(block) == self.in_tile && meta == self.in_data {
                self.ticks_in_ground += 1;
                if self.ticks_in_ground == 1200 {
                    e.is_dead = true;
                }
            } else {
                self.in_ground = false;
                e.motion_x *= (e.rand.next_float() * 0.2) as f64;
                e.motion_y *= (e.rand.next_float() * 0.2) as f64;
                e.motion_z *= (e.rand.next_float() * 0.2) as f64;
                self.ticks_in_ground = 0;
                self.ticks_in_air = 0;
            }
            return;
        }

        self.ticks_in_air += 1;
        let start = Vec3::new(e.pos_x, e.pos_y, e.pos_z);
        let mut end = Vec3::new(
            e.pos_x + e.motion_x,
            e.pos_y + e.motion_y,
            e.pos_z + e.motion_z,
        );
        let block_hit = shape::ray_trace_blocks(world, start, end, false, true, false);
        if let Some(h) = &block_hit {
            end = h.pos;
        }
        let region = e
            .bounding_box
            .add_coord(e.motion_x, e.motion_y, e.motion_z)
            .expand(1.0, 1.0, 1.0);
        let skip = self.shooter.filter(|_| self.ticks_in_air < 5);
        let mut struck = match struck_target(targets, &region, start, end, skip) {
            Some(t) => Some(Struck::Entity(t)),
            None => block_hit.map(Struck::Block),
        };
        // A player who can't be hurt lets it through. (`canAttackPlayer`
        // also asks the scoreboard's teams, which a client doesn't keep.)
        if let Some(Struck::Entity(t)) = &struck
            && t.player
            && t.damage_disabled
        {
            struck = None;
        }
        match struck {
            Some(Struck::Entity(t)) => {
                let speed = MathHelper::sqrt_double(
                    e.motion_x * e.motion_x + e.motion_y * e.motion_y + e.motion_z * e.motion_z,
                );
                let damage = MathHelper::ceiling_double_int(speed as f64 * Self::DAMAGE);
                if self.critical {
                    // The damage itself is the server's.
                    let _ = e.rand.next_int_bounded(damage / 2 + 2);
                }
                if t.takes_hits {
                    // Another player: the arrow count, knockback and
                    // enchantments are the server's, and random.bowhit is
                    // silent here but still draws its pitch.
                    let _ = e.rand.next_float();
                    e.is_dead = true;
                } else {
                    e.motion_x *= -0.100_000_001_490_116_12;
                    e.motion_y *= -0.100_000_001_490_116_12;
                    e.motion_z *= -0.100_000_001_490_116_12;
                    e.rotation_yaw += 180.0;
                    e.prev_rotation_yaw += 180.0;
                    self.ticks_in_air = 0;
                }
            }
            Some(Struck::Block(h)) => {
                self.tile = (h.x, h.y, h.z);
                self.in_tile = Some(world.block(h.x, h.y, h.z));
                self.in_data = world.metadata(h.x, h.y, h.z);
                e.motion_x = (h.pos.x - e.pos_x) as f32 as f64;
                e.motion_y = (h.pos.y - e.pos_y) as f32 as f64;
                e.motion_z = (h.pos.z - e.pos_z) as f32 as f64;
                let length = MathHelper::sqrt_double(
                    e.motion_x * e.motion_x + e.motion_y * e.motion_y + e.motion_z * e.motion_z,
                ) as f64;
                e.pos_x -= e.motion_x / length * 0.050_000_000_745_058_06;
                e.pos_y -= e.motion_y / length * 0.050_000_000_745_058_06;
                e.pos_z -= e.motion_z / length * 0.050_000_000_745_058_06;
                // random.bowhit
                let _ = e.rand.next_float();
                self.in_ground = true;
                self.shake = 7;
                self.critical = false;
            }
            None => {}
        }
        if self.critical {
            for i in 0..4 {
                let k = i as f64;
                events.particle(
                    "crit",
                    [
                        e.pos_x + e.motion_x * k / 4.0,
                        e.pos_y + e.motion_y * k / 4.0,
                        e.pos_z + e.motion_z * k / 4.0,
                    ],
                    [-e.motion_x, -e.motion_y + 0.2, -e.motion_z],
                );
            }
        }
        e.pos_x += e.motion_x;
        e.pos_y += e.motion_y;
        e.pos_z += e.motion_z;
        let (yaw, pitch) = heading(e.motion_x, e.motion_y, e.motion_z);
        e.rotation_yaw = yaw;
        e.rotation_pitch = pitch;
        ease_rotation(e);
        let mut drag = 0.99f32;
        let gravity = 0.05f32;
        if e.in_water {
            bubbles(e, events);
            drag = 0.8;
        }
        // isWet → extinguish: a client's fire is out already.
        e.motion_x *= drag as f64;
        e.motion_y *= drag as f64;
        e.motion_z *= drag as f64;
        e.motion_y -= gravity as f64;
        let (x, y, z) = (e.pos_x, e.pos_y, e.pos_z);
        e.set_position(x, y, z);
        e.do_block_collisions(world, false);
    }
}

/// `EntityFishHook` on a client world.
#[derive(Debug, Clone)]
pub struct FishHook {
    pub e: Entity,
    /// `field_146042_b`: the player holding the rod, by id.
    pub angler: i32,
    /// `field_146051_au`: it struck a block last tick.
    in_ground: bool,
    /// `field_146044_a`
    shake: i32,
    /// `field_146047_aw`
    ticks_in_air: i32,
    /// `field_146055_aB`: the ticks left to reach the position a server
    /// sent (`field_146056_aC` …, with its rotation).
    increments: i32,
    target: [f64; 3],
    target_yaw: f64,
    target_pitch: f64,
    /// `field_146061_aH` …: the velocity a server last sent.
    velocity: [f64; 3],
    /// `field_146043_c`: the entity it caught, which a server pulls.
    pub caught: Option<i32>,
}

impl FishHook {
    /// `EntityFishHook(World, x, y, z, EntityPlayer)`
    pub fn new(x: f64, y: f64, z: f64, angler: i32) -> Self {
        let mut e = Entity::new();
        e.set_size(0.25, 0.25);
        e.set_position(x, y, z);
        e.last_tick_pos_x = x;
        e.last_tick_pos_y = y;
        e.last_tick_pos_z = z;
        FishHook {
            e,
            angler,
            in_ground: false,
            shake: 0,
            ticks_in_air: 0,
            increments: 0,
            target: [0.0; 3],
            target_yaw: 0.0,
            target_pitch: 0.0,
            velocity: [0.0; 3],
            caught: None,
        }
    }

    /// `setVelocity`: kept, and restored with each position from now on.
    pub fn set_velocity(&mut self, x: f64, y: f64, z: f64) {
        self.velocity = [x, y, z];
        self.e.motion_x = x;
        self.e.motion_y = y;
        self.e.motion_z = z;
    }

    /// `setPositionAndRotation2`: reached over `increments` ticks.
    pub fn set_position_and_rotation2(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        increments: i32,
    ) {
        self.target = [x, y, z];
        self.target_yaw = yaw as f64;
        self.target_pitch = pitch as f64;
        self.increments = increments;
        self.e.motion_x = self.velocity[0];
        self.e.motion_y = self.velocity[1];
        self.e.motion_z = self.velocity[2];
    }

    /// `EntityFishHook.onUpdate` on a client world. (Whether the rod is
    /// still held, the bites, splashes and wakes are the server's.)
    pub fn on_update(&mut self, world: &ClientWorld, targets: &[Target], events: &mut Events) {
        let e = &mut self.e;
        world_tick(e);
        base_tick(e, world, events);
        if self.increments > 0 {
            let n = self.increments as f64;
            let x = e.pos_x + (self.target[0] - e.pos_x) / n;
            let y = e.pos_y + (self.target[1] - e.pos_y) / n;
            let z = e.pos_z + (self.target[2] - e.pos_z) / n;
            let turn =
                MathHelper::wrap_angle_to_180_double(self.target_yaw - e.rotation_yaw as f64);
            e.rotation_yaw = (e.rotation_yaw as f64 + turn / n) as f32;
            e.rotation_pitch = (e.rotation_pitch as f64
                + (self.target_pitch - e.rotation_pitch as f64) / n)
                as f32;
            self.increments -= 1;
            e.set_position(x, y, z);
            let (yaw, pitch) = (e.rotation_yaw, e.rotation_pitch);
            e.set_rotation(yaw, pitch);
            return;
        }
        if self.shake > 0 {
            self.shake -= 1;
        }
        if self.in_ground {
            // The block it is in (`field_146046_j`) is only read from NBT,
            // so on a client it never matches and the hook comes loose.
            self.in_ground = false;
            e.motion_x *= (e.rand.next_float() * 0.2) as f64;
            e.motion_y *= (e.rand.next_float() * 0.2) as f64;
            e.motion_z *= (e.rand.next_float() * 0.2) as f64;
            self.ticks_in_air = 0;
        } else {
            self.ticks_in_air += 1;
        }
        let start = Vec3::new(e.pos_x, e.pos_y, e.pos_z);
        let mut end = Vec3::new(
            e.pos_x + e.motion_x,
            e.pos_y + e.motion_y,
            e.pos_z + e.motion_z,
        );
        let block_hit = shape::ray_trace_blocks(world, start, end, false, false, false);
        if let Some(h) = &block_hit {
            end = h.pos;
        }
        let region = e
            .bounding_box
            .add_coord(e.motion_x, e.motion_y, e.motion_z)
            .expand(1.0, 1.0, 1.0);
        let skip = (self.ticks_in_air < 5).then_some(self.angler);
        match struck_target(targets, &region, start, end, skip) {
            // attackEntityFrom(causeThrownDamage, 0): only another player's
            // says yes, and the hook takes hold of it.
            Some(t) => {
                if t.takes_hits {
                    self.caught = Some(t.id);
                }
            }
            None if block_hit.is_some() => self.in_ground = true,
            None => {}
        }
        if self.in_ground {
            return;
        }
        let (mx, my, mz) = (e.motion_x, e.motion_y, e.motion_z);
        let opts = MoveOpts {
            can_trigger_walking: true,
            ..MoveOpts::default()
        };
        e.move_entity(world, mx, my, mz, opts);
        let (yaw, pitch) = heading(e.motion_x, e.motion_y, e.motion_z);
        e.rotation_yaw = yaw;
        e.rotation_pitch = pitch;
        ease_rotation(e);
        let mut drag = 0.92f32;
        if e.on_ground || e.is_collided_horizontally {
            drag = 0.5;
        }
        // How much of the box is under water, in fifths.
        let bb = e.bounding_box;
        let mut water = 0.0f64;
        for i in 0..5 {
            let y0 = bb.min_y + (bb.max_y - bb.min_y) * i as f64 / 5.0 - 0.125 + 0.125;
            let y1 = bb.min_y + (bb.max_y - bb.min_y) * (i + 1) as f64 / 5.0 - 0.125 + 0.125;
            let slice = AxisAlignedBB::new(bb.min_x, y0, bb.min_z, bb.max_x, y1, bb.max_z);
            if world.is_aabb_in_material(&slice, "water") {
                water += 1.0 / 5.0;
            }
        }
        e.motion_y += 0.039_999_999_105_930_33 * (water * 2.0 - 1.0);
        if water > 0.0 {
            drag = (drag as f64 * 0.9) as f32;
            e.motion_y *= 0.8;
        }
        e.motion_x *= drag as f64;
        e.motion_y *= drag as f64;
        e.motion_z *= drag as f64;
        let (x, y, z) = (e.pos_x, e.pos_y, e.pos_z);
        e.set_position(x, y, z);
    }
}

/// Any projectile, kept in the order the server spawned them.
#[derive(Debug, Clone)]
pub enum Projectile {
    Thrown(Throwable),
    Arrow(Arrow),
    FishHook(FishHook),
}

impl Projectile {
    pub fn entity(&self) -> &Entity {
        match self {
            Projectile::Thrown(t) => &t.e,
            Projectile::Arrow(a) => &a.e,
            Projectile::FishHook(h) => &h.e,
        }
    }

    pub fn entity_mut(&mut self) -> &mut Entity {
        match self {
            Projectile::Thrown(t) => &mut t.e,
            Projectile::Arrow(a) => &mut a.e,
            Projectile::FishHook(h) => &mut h.e,
        }
    }

    /// `setVelocity` (`S12PacketEntityVelocity`).
    pub fn set_velocity(&mut self, x: f64, y: f64, z: f64) {
        match self {
            Projectile::Thrown(t) => t.set_velocity(x, y, z),
            Projectile::Arrow(a) => a.set_velocity(x, y, z),
            Projectile::FishHook(h) => h.set_velocity(x, y, z),
        }
    }

    /// `setPositionAndRotation2(x, y, z, yaw, pitch, 3)`: a position the
    /// server sent.
    #[allow(clippy::too_many_arguments)]
    pub fn set_position_and_rotation2(
        &mut self,
        world: &ClientWorld,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) {
        match self {
            Projectile::Thrown(t) => t.e.set_position_and_rotation2(world, x, y, z, yaw, pitch),
            Projectile::Arrow(a) => a.set_position_and_rotation2(x, y, z, yaw, pitch),
            Projectile::FishHook(h) => h.set_position_and_rotation2(x, y, z, yaw, pitch, 3),
        }
    }

    /// `onUpdate`
    pub fn on_update(&mut self, world: &ClientWorld, targets: &[Target], events: &mut Events) {
        match self {
            Projectile::Thrown(t) => t.on_update(world, events),
            Projectile::Arrow(a) => a.on_update(world, targets, events),
            Projectile::FishHook(h) => h.on_update(world, targets, events),
        }
    }

    /// `isInRangeToRenderDist(distanceSq)`: 64 blocks for thrown items
    /// and hooks (their override: four times a quarter-block box, times
    /// 64), 320 for arrows (`renderDistanceWeight` 10).
    pub fn in_render_range(&self, distance_sq: f64) -> bool {
        let bb = &self.entity().bounding_box;
        let edge = ((bb.max_x - bb.min_x) + (bb.max_y - bb.min_y) + (bb.max_z - bb.min_z)) / 3.0;
        let range = match self {
            Projectile::Arrow(_) => edge * 64.0 * 10.0,
            _ => edge * 4.0 * 64.0,
        };
        distance_sq < range * range
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::WorldEvent;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    /// Stone up to y = 60 under a 2×2 chunk area.
    fn ground() -> ClientWorld {
        let mut w = ClientWorld::new();
        for cx in 0..2 {
            for cz in 0..2 {
                let mut c = Chunk::new(cx, cz, true);
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..=60 {
                            c.set_block(x, y, z, 1, 0, &VanillaBlocks);
                        }
                    }
                }
                c.generate_skylight_map(&VanillaBlocks);
                w.insert(c);
            }
        }
        w
    }

    #[test]
    fn thrown_potions_fall_faster_than_snowballs() {
        let w = ground();
        let mut potion = Throwable::new(8.0, 80.0, 8.0, ThrownKind::Potion(16421));
        let mut snowball = Throwable::new(8.0, 80.0, 8.0, ThrownKind::Snowball);
        let mut events = Events::default();
        for t in [&mut potion, &mut snowball] {
            t.set_velocity(0.5, 0.0, 0.0);
            t.on_update(&w, &mut events);
        }
        // One tick: pos += motion, then motion × 0.99 − gravity.
        assert!((potion.e.pos_x - 8.5).abs() < 1e-9);
        assert!((potion.e.motion_y - -0.05f32 as f64).abs() < 1e-9);
        assert!((snowball.e.motion_y - -0.03f32 as f64).abs() < 1e-9);
        // setVelocity faced it east; the update eases towards the heading.
        assert_eq!(potion.e.rotation_yaw, 90.0);
        assert!(events.0.is_empty());
    }

    #[test]
    fn pearls_burst_into_portal_particles_where_they_land() {
        let w = ground();
        let mut pearl = Throwable::new(8.0, 61.2, 8.0, ThrownKind::EnderPearl);
        pearl.set_velocity(0.0, -0.5, 0.0);
        let mut events = Events::default();
        pearl.on_update(&w, &mut events);
        let portal = events
            .0
            .iter()
            .filter(|ev| matches!(ev, WorldEvent::Particle { name, .. } if name == "portal"))
            .count();
        assert_eq!(portal, 32);
        // Only a server removes it.
        assert!(!pearl.e.is_dead);
    }

    #[test]
    fn arrows_stick_in_blocks_and_quiver() {
        let w = ground();
        let mut arrow = Arrow::new(8.0, 62.0, 8.0);
        arrow.set_velocity(0.0, -1.5, 0.0);
        assert_eq!(arrow.e.rotation_pitch, -90.0);
        let mut events = Events::default();
        arrow.on_update(&w, &[], &mut events);
        assert!(arrow.in_ground);
        assert_eq!(arrow.shake, 7);
        // Pulled back 0.05 from where it struck the stone's top.
        assert!((arrow.e.pos_y - 61.05).abs() < 1e-6, "{}", arrow.e.pos_y);
        let y = arrow.e.pos_y;
        for _ in 0..10 {
            arrow.on_update(&w, &[], &mut events);
        }
        assert!(arrow.in_ground);
        assert_eq!(arrow.e.pos_y, y);
        assert_eq!(arrow.shake, 0);
    }

    #[test]
    fn critical_arrows_trail_crit_particles() {
        let w = ground();
        let mut arrow = Arrow::new(8.0, 70.0, 8.0);
        arrow.critical = true;
        arrow.set_velocity(1.0, 0.0, 0.0);
        let mut events = Events::default();
        arrow.on_update(&w, &[], &mut events);
        let crits = events
            .0
            .iter()
            .filter(|ev| matches!(ev, WorldEvent::Particle { name, .. } if name == "crit"))
            .count();
        assert_eq!(crits, 4);
    }

    #[test]
    fn arrows_vanish_into_other_players_and_bounce_off_the_local_one() {
        let w = ground();
        let body = |x: f64| AxisAlignedBB::new(x - 0.3, 69.0, 7.7, x + 0.3, 70.8, 8.3);
        let other = Target {
            id: 7,
            bounding_box: body(9.0),
            takes_hits: true,
            player: true,
            damage_disabled: false,
        };
        let mut arrow = Arrow::new(8.0, 70.0, 8.0);
        arrow.set_velocity(1.5, 0.0, 0.0);
        arrow.on_update(&w, &[other], &mut Events::default());
        assert!(arrow.e.is_dead);

        let local = Target {
            takes_hits: false,
            ..other
        };
        let mut arrow = Arrow::new(8.0, 70.0, 8.0);
        arrow.set_velocity(1.5, 0.0, 0.0);
        arrow.on_update(&w, &[local], &mut Events::default());
        assert!(!arrow.e.is_dead);
        assert!(arrow.e.motion_x < 0.0, "turned back");

        // Its shooter is left alone for the first four ticks.
        let mut arrow = Arrow::new(8.0, 70.0, 8.0);
        arrow.shooter = Some(7);
        arrow.set_velocity(1.5, 0.0, 0.0);
        arrow.on_update(&w, &[other], &mut Events::default());
        assert!(!arrow.e.is_dead);
    }

    #[test]
    fn hooks_glide_to_the_position_a_server_sends() {
        let w = ground();
        let mut hook = FishHook::new(8.0, 70.0, 8.0, 1);
        hook.set_velocity(0.3, 0.0, 0.0);
        hook.set_position_and_rotation2(11.0, 70.0, 8.0, 0.0, 0.0, 3);
        let mut events = Events::default();
        hook.on_update(&w, &[], &mut events);
        assert!((hook.e.pos_x - 9.0).abs() < 1e-9);
        hook.on_update(&w, &[], &mut events);
        hook.on_update(&w, &[], &mut events);
        assert!((hook.e.pos_x - 11.0).abs() < 1e-9);
        // Then it flies on by itself, and falls.
        hook.on_update(&w, &[], &mut events);
        assert!(hook.e.pos_x > 11.0);
        assert!(hook.e.motion_y < 0.0);
    }

    #[test]
    fn render_ranges_follow_each_class() {
        let at = |p: Projectile, d: f64| p.in_render_range(d * d);
        let thrown = || Projectile::Thrown(Throwable::new(0.0, 0.0, 0.0, ThrownKind::Snowball));
        let arrow = || Projectile::Arrow(Arrow::new(0.0, 0.0, 0.0));
        assert!(at(thrown(), 63.9));
        assert!(!at(thrown(), 64.1));
        assert!(at(arrow(), 319.9));
        assert!(!at(arrow(), 320.1));
    }
}
