//! Entities (`net.minecraft.entity`).
//!
//! [`Entity`] holds the state and the methods of `net.minecraft.entity.Entity`
//! that every entity shares: position, motion, the bounding box, the move
//! resolver (`moveEntity`, on top of `mc_physics`), water and lava checks.
//! Java dispatches the per-class parts through virtual methods; here
//! `move_entity` returns a [`MoveReport`] and each entity type applies its
//! own `updateFallState`, step sounds and block-contact effects.

pub mod attributes;
pub mod effects;
pub mod falling;
pub mod hologram;
pub mod item;
pub mod lightning;
pub mod other_player;
pub mod particle;
pub mod player;
pub mod projectile;

use crate::world_view::{ClientWorld, is_material};
use mc_core::{JavaRandom, MathHelper};
use mc_physics::AxisAlignedBB;
use mc_physics::movement::{CollidingBoxes, CollisionSource, MoveFlags, move_entity};
use mc_world::block::shape;

/// Something an entity asks of the world while it updates
/// (`World.playSoundAtEntity`, `World.spawnParticle`, …). The game loop
/// carries the requests out after the tick.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldEvent {
    /// `World.playSound(x, y, z, name, volume, pitch)`.
    Sound {
        name: String,
        pos: [f64; 3],
        volume: f32,
        pitch: f32,
    },
    /// `World.spawnParticle(name, x, y, z, vx, vy, vz)`.
    Particle {
        name: String,
        pos: [f64; 3],
        motion: [f64; 3],
    },
}

/// A queue of [`WorldEvent`]s.
#[derive(Debug, Default)]
pub struct Events(pub Vec<WorldEvent>);

impl Events {
    /// `Entity.playSound` / `World.playSound`.
    pub fn sound(&mut self, name: &str, x: f64, y: f64, z: f64, volume: f32, pitch: f32) {
        self.0.push(WorldEvent::Sound {
            name: name.to_string(),
            pos: [x, y, z],
            volume,
            pitch,
        });
    }

    /// `World.spawnParticle`.
    pub fn particle(&mut self, name: &str, pos: [f64; 3], motion: [f64; 3]) {
        self.0.push(WorldEvent::Particle {
            name: name.to_string(),
            pos,
            motion,
        });
    }
}

/// `EntityLivingBase.onDeathUpdate` as `deathTime` reaches 20: twenty
/// puffs of smoke about the body, which then goes.
pub fn death_puffs(e: &mut Entity, events: &mut Events) {
    for _ in 0..20 {
        let r = &mut e.rand;
        let motion = [
            r.next_gaussian() * 0.02,
            r.next_gaussian() * 0.02,
            r.next_gaussian() * 0.02,
        ];
        let (w, h) = (e.width, e.height);
        let x = e.pos_x + (r.next_float() * w * 2.0) as f64 - w as f64;
        let y = e.pos_y + (r.next_float() * h) as f64;
        let z = e.pos_z + (r.next_float() * w * 2.0) as f64 - w as f64;
        events.particle("explode", [x, y, z], motion);
    }
}

/// The end of `EntityLivingBase.updatePotionEffects`: now and then a swirl
/// in the colour of the active effects (`DataWatcher` 7), faint when they
/// all come from a beacon (8), and rarely while invisible.
pub fn potion_swirl(
    e: &mut Entity,
    color: i32,
    ambient: bool,
    invisible: bool,
    events: &mut Events,
) {
    if color <= 0 {
        return;
    }
    let r = &mut e.rand;
    let mut show = if invisible {
        r.next_int_bounded(15) == 0
    } else {
        r.next_boolean()
    };
    if ambient {
        // `&=` evaluates both sides.
        show &= r.next_int_bounded(5) == 0;
    }
    if !show {
        return;
    }
    let channel = |shift: i32| ((color >> shift) & 255) as f64 / 255.0;
    let x = e.pos_x + (e.rand.next_double() - 0.5) * e.width as f64;
    let y = e.pos_y + e.rand.next_double() * e.height as f64 - e.y_offset as f64;
    let z = e.pos_z + (e.rand.next_double() - 0.5) * e.width as f64;
    let name = if ambient {
        "mobSpellAmbient"
    } else {
        "mobSpell"
    };
    events.particle(name, [x, y, z], [channel(16), channel(8), channel(0)]);
}

/// The textures an `AbstractClientPlayer` is drawn with, as the skin
/// manager calls them back (`func_152121_a`, `setLocationOfCape`): the
/// texture locations of [`crate::skins`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlayerTextures {
    /// `locationSkin`
    pub skin: Option<String>,
    /// `locationCape`: the profile's cape.
    pub cape: Option<String>,
    /// `locationOfCape`: OptiFine's cape (CheatBreaker's own capes, which
    /// also go here, are not ported).
    pub of_cape: Option<String>,
}

impl PlayerTextures {
    /// `func_152123_o`: the player has a skin of its own.
    pub fn has_skin(&self) -> bool {
        self.skin.is_some()
    }

    /// `getLocationCape`: none while capes are hidden (`ofShowCapes`), else
    /// OptiFine's cape before the profile's. `func_152122_n` is whether
    /// there is one.
    pub fn cape(&self, show_capes: bool) -> Option<&str> {
        if !show_capes {
            return None;
        }
        self.of_cape.as_deref().or(self.cape.as_deref())
    }
}

/// `EntityPlayer.field_71091_bM`…`field_71085_bR`: the point that trails
/// the player a quarter of the way each tick, which the cape swings
/// towards.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CapeChase {
    pub prev: [f64; 3],
    pub cur: [f64; 3],
}

impl CapeChase {
    /// The end of `EntityPlayer.onUpdate`: more than ten blocks behind on an
    /// axis, the point jumps to the player first, and still moves on by a
    /// quarter of the distance it was behind.
    #[allow(clippy::needless_range_loop)] // the three axes, as Java spells them out
    pub fn update(&mut self, pos: [f64; 3]) {
        self.prev = self.cur;
        for i in 0..3 {
            let d = pos[i] - self.cur[i];
            if !(-10.0..=10.0).contains(&d) {
                self.prev[i] = pos[i];
                self.cur[i] = pos[i];
            }
            self.cur[i] += d * 0.25;
        }
    }

    /// Where the point is `partial` of the way through the tick.
    pub fn at(&self, partial: f64) -> [f64; 3] {
        [0, 1, 2].map(|i| self.prev[i] + (self.cur[i] - self.prev[i]) * partial)
    }
}

/// `EntityPlayer.getHideCape`: `DataWatcher` 16 bit 1, which the server
/// sets from the options' "Show Cape" (`C15PacketClientSettings`).
pub fn hides_cape(player_flags: u8) -> bool {
    player_flags & 1 << 1 != 0
}

/// `EntityPlayer.setHideCape(1, hide)` on `DataWatcher` 16.
pub fn set_hide_cape(player_flags: u8, hide: bool) -> u8 {
    if hide {
        player_flags | 1 << 1
    } else {
        player_flags & !(1 << 1)
    }
}

/// `World.getCollidingBoundingBoxes(entity, box)` for the block boxes.
pub struct WorldCollision<'a>(pub &'a ClientWorld);

impl CollisionSource for WorldCollision<'_> {
    fn collect_colliding_boxes(&self, query: &AxisAlignedBB, out: &mut CollidingBoxes) {
        shape::colliding_boxes(self.0, query, out);
    }
}

/// The per-class switches `Entity.moveEntity` consults.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MoveOpts {
    /// `this instanceof EntityPlayer` (the sneak ledge check).
    pub is_player: bool,
    /// `isSneaking()`
    pub sneaking: bool,
    /// `canTriggerWalking()`
    pub can_trigger_walking: bool,
    /// `EntityPlayer.setInWeb` ignores webs while flying.
    pub ignore_web: bool,
}

/// What `Entity.moveEntity` would have dispatched to virtual methods.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MoveReport {
    /// `updateFallState(dy, onGround)`: the resolved vertical movement.
    pub dy: f64,
    /// `func_145780_a(x, y, z, block)`: the block a step sound is due for.
    pub step: Option<(i32, i32, i32, u16)>,
    /// The swim sound's volume, when one is due.
    pub swim: Option<f32>,
    /// `BlockCactus.onEntityCollidedWithBlock` was reached.
    pub touched_cactus: bool,
    /// `World.func_147470_e`: the box touches fire or lava.
    pub in_fire: bool,
    /// The entity was not already wet when it touched fire.
    pub was_wet: bool,
}

/// `net.minecraft.entity.Entity`.
#[derive(Debug, Clone)]
pub struct Entity {
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub prev_pos_x: f64,
    pub prev_pos_y: f64,
    pub prev_pos_z: f64,
    pub last_tick_pos_x: f64,
    pub last_tick_pos_y: f64,
    pub last_tick_pos_z: f64,
    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,
    pub rotation_yaw: f32,
    pub rotation_pitch: f32,
    pub prev_rotation_yaw: f32,
    pub prev_rotation_pitch: f32,
    pub bounding_box: AxisAlignedBB,
    pub on_ground: bool,
    pub is_collided_horizontally: bool,
    pub is_collided_vertically: bool,
    pub is_collided: bool,
    pub is_dead: bool,
    pub y_offset: f32,
    pub width: f32,
    pub height: f32,
    pub prev_distance_walked_modified: f32,
    pub distance_walked_modified: f32,
    pub distance_walked_on_step_modified: f32,
    pub fall_distance: f32,
    next_step_distance: i32,
    pub y_size: f32,
    pub step_height: f32,
    pub no_clip: bool,
    pub ticks_existed: i32,
    /// `fire`: ticks left burning (negative while fire resistant).
    pub fire: i32,
    pub fire_resistance: i32,
    /// `DataWatcher` 0 (`getFlag`) as a server sent it, for the entities
    /// with no field of their own for it (items, falling blocks,
    /// projectiles); the players keep it in `OtherPlayer::flags` and the
    /// client player's `watched_flags`, which their classes read more of.
    pub flags: u8,
    pub in_water: bool,
    pub is_in_web: bool,
    pub first_update: bool,
    pub rand: JavaRandom,
    /// `entityId`: unique in the world; a server's entities take the ids
    /// it sends (`setEntityId`).
    pub entity_id: i32,
    /// `serverPosX/Y/Z`: the position a server last sent, in 1/32 blocks.
    pub server_pos: [i32; 3],
}

/// `Entity.nextEntityID`
static NEXT_ENTITY_ID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

impl Default for Entity {
    fn default() -> Self {
        Self::new()
    }
}

/// `new Random()`: a seed that differs per call.
pub fn fresh_seed() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    static UNIQUIFIER: AtomicI64 = AtomicI64::new(8_682_522_807_148_012);
    let u = UNIQUIFIER.fetch_add(0x9E37_79B9_7F4A_7C15u64 as i64, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64);
    u ^ t
}

impl Entity {
    /// `Entity(World)`
    pub fn new() -> Self {
        Entity {
            pos_x: 0.0,
            pos_y: 0.0,
            pos_z: 0.0,
            prev_pos_x: 0.0,
            prev_pos_y: 0.0,
            prev_pos_z: 0.0,
            last_tick_pos_x: 0.0,
            last_tick_pos_y: 0.0,
            last_tick_pos_z: 0.0,
            motion_x: 0.0,
            motion_y: 0.0,
            motion_z: 0.0,
            rotation_yaw: 0.0,
            rotation_pitch: 0.0,
            prev_rotation_yaw: 0.0,
            prev_rotation_pitch: 0.0,
            bounding_box: AxisAlignedBB::new(0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            is_dead: false,
            y_offset: 0.0,
            width: 0.6,
            height: 1.8,
            prev_distance_walked_modified: 0.0,
            distance_walked_modified: 0.0,
            distance_walked_on_step_modified: 0.0,
            fall_distance: 0.0,
            next_step_distance: 1,
            y_size: 0.0,
            step_height: 0.0,
            no_clip: false,
            ticks_existed: 0,
            fire: 0,
            fire_resistance: 1,
            flags: 0,
            in_water: false,
            is_in_web: false,
            first_update: true,
            rand: JavaRandom::new(fresh_seed()),
            entity_id: NEXT_ENTITY_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            server_pos: [0; 3],
        }
    }

    /// `setRotation`
    pub fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.rotation_yaw = yaw % 360.0;
        self.rotation_pitch = pitch % 360.0;
    }

    /// `setPositionAndRotation`: placed without interpolation from the
    /// last position.
    pub fn set_position_and_rotation(&mut self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) {
        self.pos_x = x;
        self.prev_pos_x = x;
        self.pos_y = y;
        self.prev_pos_y = y;
        self.pos_z = z;
        self.prev_pos_z = z;
        self.rotation_yaw = yaw;
        self.prev_rotation_yaw = yaw;
        self.rotation_pitch = pitch;
        self.prev_rotation_pitch = pitch;
        self.y_size = 0.0;
        let d = (self.prev_rotation_yaw - yaw) as f64;
        if d < -180.0 {
            self.prev_rotation_yaw += 360.0;
        }
        if d >= 180.0 {
            self.prev_rotation_yaw -= 360.0;
        }
        self.set_position(x, y, z);
        self.set_rotation(yaw, pitch);
    }

    /// `Entity.setPositionAndRotation2(x, y, z, yaw, pitch, increments)`:
    /// a position the server sent, raised onto the top of any block box it
    /// would be inside.
    pub fn set_position_and_rotation2(
        &mut self,
        world: &ClientWorld,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    ) {
        self.set_position(x, y, z);
        self.set_rotation(yaw, pitch);
        let query = self.bounding_box.contract(0.031_25, 0.0, 0.031_25);
        let mut boxes = CollidingBoxes::new();
        shape::colliding_boxes(world, &query, &mut boxes);
        if !boxes.is_empty() {
            let top = boxes.iter().fold(0.0f64, |m, b| m.max(b.max_y));
            let y = y + top - self.bounding_box.min_y;
            self.set_position(x, y, z);
        }
    }

    /// `setVelocity`: the motion a server sent.
    pub fn set_velocity(&mut self, x: f64, y: f64, z: f64) {
        self.motion_x = x;
        self.motion_y = y;
        self.motion_z = z;
    }

    /// `setSize`
    pub fn set_size(&mut self, width: f32, height: f32) {
        if width != self.width || height != self.height {
            self.width = width;
            self.height = height;
            self.bounding_box.max_x = self.bounding_box.min_x + self.width as f64;
            self.bounding_box.max_z = self.bounding_box.min_z + self.width as f64;
            self.bounding_box.max_y = self.bounding_box.min_y + self.height as f64;
        }
    }

    /// `setPosition`
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        let half = (self.width / 2.0) as f64;
        let h = self.height as f64;
        let base = y - self.y_offset as f64 + self.y_size as f64;
        self.bounding_box
            .set_bounds(x - half, base, z - half, x + half, base + h, z + half);
    }

    /// `setLocationAndAngles`
    pub fn set_location_and_angles(&mut self, x: f64, y: f64, z: f64, yaw: f32, pitch: f32) {
        self.pos_x = x;
        self.prev_pos_x = x;
        self.last_tick_pos_x = x;
        let y = y + self.y_offset as f64;
        self.pos_y = y;
        self.prev_pos_y = y;
        self.last_tick_pos_y = y;
        self.pos_z = z;
        self.prev_pos_z = z;
        self.last_tick_pos_z = z;
        self.rotation_yaw = yaw;
        self.rotation_pitch = pitch;
        self.set_position(x, y, z);
    }

    /// `setAngles`: the mouse turns the entity; `prevRotation*` move along
    /// so the turn is not interpolated.
    pub fn set_angles(&mut self, yaw: f32, pitch: f32) {
        let old_pitch = self.rotation_pitch;
        let old_yaw = self.rotation_yaw;
        self.rotation_yaw = (self.rotation_yaw as f64 + yaw as f64 * 0.15) as f32;
        self.rotation_pitch = (self.rotation_pitch as f64 - pitch as f64 * 0.15) as f32;
        self.rotation_pitch = self.rotation_pitch.clamp(-90.0, 90.0);
        self.prev_rotation_pitch += self.rotation_pitch - old_pitch;
        self.prev_rotation_yaw += self.rotation_yaw - old_yaw;
    }

    /// The feet position: `boundingBox.minY`.
    pub fn feet_y(&self) -> f64 {
        self.bounding_box.min_y
    }

    /// `moveFlying(strafe, forward, friction)`
    pub fn move_flying(&mut self, mut strafe: f32, mut forward: f32, friction: f32) {
        let mut d = strafe * strafe + forward * forward;
        if d >= 1.0e-4 {
            d = MathHelper::sqrt_float(d);
            if d < 1.0 {
                d = 1.0;
            }
            d = friction / d;
            strafe *= d;
            forward *= d;
            let sin = MathHelper::sin(self.rotation_yaw * std::f32::consts::PI / 180.0);
            let cos = MathHelper::cos(self.rotation_yaw * std::f32::consts::PI / 180.0);
            self.motion_x += (strafe * cos - forward * sin) as f64;
            self.motion_z += (forward * cos + strafe * sin) as f64;
        }
    }

    /// `moveEntity(x, y, z)`. The caller applies the [`MoveReport`].
    pub fn move_entity(
        &mut self,
        world: &ClientWorld,
        dx: f64,
        dy: f64,
        dz: f64,
        opts: MoveOpts,
    ) -> MoveReport {
        let mut report = MoveReport::default();
        if self.no_clip {
            self.bounding_box.offset(dx, dy, dz);
            self.pos_x = (self.bounding_box.min_x + self.bounding_box.max_x) / 2.0;
            self.pos_y = self.bounding_box.min_y + self.y_offset as f64 - self.y_size as f64;
            self.pos_z = (self.bounding_box.min_z + self.bounding_box.max_z) / 2.0;
            return report;
        }
        let (start_x, start_y, start_z) = (self.pos_x, self.pos_y, self.pos_z);
        let sneaking = self.on_ground && opts.sneaking && opts.is_player;
        let mut flags = MoveFlags {
            no_clip: false,
            on_ground: self.on_ground,
            step_height: self.step_height,
            y_size: self.y_size,
            y_offset: self.y_offset,
            is_in_web: self.is_in_web,
            is_sneaking: opts.sneaking,
            is_player: opts.is_player,
            field_70135_k: true,
            motion_x: self.motion_x,
            motion_y: self.motion_y,
            motion_z: self.motion_z,
        };
        let r = move_entity(
            &mut flags,
            &mut self.bounding_box,
            dx,
            dy,
            dz,
            &WorldCollision(world),
        );
        self.y_size = flags.y_size;
        self.is_in_web = flags.is_in_web;
        self.pos_x = (self.bounding_box.min_x + self.bounding_box.max_x) / 2.0;
        self.pos_y = self.bounding_box.min_y + self.y_offset as f64 - self.y_size as f64;
        self.pos_z = (self.bounding_box.min_z + self.bounding_box.max_z) / 2.0;
        self.is_collided_horizontally = r.collided_horizontally;
        self.is_collided_vertically = r.collided_vertically;
        self.on_ground = r.on_ground;
        self.is_collided = r.collided;
        report.dy = r.dy;
        self.motion_x = flags.motion_x;
        self.motion_y = flags.motion_y;
        self.motion_z = flags.motion_z;

        let mx = self.pos_x - start_x;
        let mut my = self.pos_y - start_y;
        let mz = self.pos_z - start_z;

        if opts.can_trigger_walking && !sneaking {
            let bx = MathHelper::floor_double(self.pos_x);
            let by = MathHelper::floor_double(
                self.pos_y - 0.200_000_002_980_232_24 - self.y_offset as f64,
            );
            let bz = MathHelper::floor_double(self.pos_z);
            let mut block = world.block(bx, by, bz);
            // Fences, walls and fence gates: step on the block below.
            let below_type = world.def(bx, by - 1, bz).map_or(-1, |d| d.render_type);
            if below_type == 11 || below_type == 32 || below_type == 21 {
                block = world.block(bx, by - 1, bz);
            }
            // Blocks.ladder
            if block != 65 {
                my = 0.0;
            }
            self.distance_walked_modified = (self.distance_walked_modified as f64
                + MathHelper::sqrt_double(mx * mx + mz * mz) as f64 * 0.6)
                as f32;
            self.distance_walked_on_step_modified = (self.distance_walked_on_step_modified as f64
                + MathHelper::sqrt_double(mx * mx + my * my + mz * mz) as f64 * 0.6)
                as f32;
            if self.distance_walked_on_step_modified > self.next_step_distance as f32 && block != 0
            {
                self.next_step_distance = self.distance_walked_on_step_modified as i32 + 1;
                if self.in_water {
                    let mut v = MathHelper::sqrt_double(
                        self.motion_x * self.motion_x * 0.200_000_002_980_232_24
                            + self.motion_y * self.motion_y
                            + self.motion_z * self.motion_z * 0.200_000_002_980_232_24,
                    ) * 0.35;
                    if v > 1.0 {
                        v = 1.0;
                    }
                    report.swim = Some(v);
                }
                report.step = Some((bx, by, bz, block));
            }
        }

        report.touched_cactus = self.do_block_collisions(world, opts.ignore_web);

        report.was_wet = self.in_water;
        report.in_fire = world.is_fire_in_bb(&self.bounding_box.contract(0.001, 0.001, 0.001));
        report
    }

    /// `func_145775_I`: `Block.onEntityCollidedWithBlock` for the blocks
    /// inside the box — webs catch the entity (unless `ignore_web`), soul
    /// sand slows it. Returns whether a cactus was among them.
    pub fn do_block_collisions(&mut self, world: &ClientWorld, ignore_web: bool) -> bool {
        let mut cactus = false;
        let x0 = MathHelper::floor_double(self.bounding_box.min_x + 0.001);
        let y0 = MathHelper::floor_double(self.bounding_box.min_y + 0.001);
        let z0 = MathHelper::floor_double(self.bounding_box.min_z + 0.001);
        let x1 = MathHelper::floor_double(self.bounding_box.max_x - 0.001);
        let y1 = MathHelper::floor_double(self.bounding_box.max_y - 0.001);
        let z1 = MathHelper::floor_double(self.bounding_box.max_z - 0.001);
        if world.check_chunks_exist(x0, y0, z0, x1, y1, z1) {
            for x in x0..=x1 {
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        match world.block(x, y, z) {
                            // BlockWeb: Entity.setInWeb
                            30 if !ignore_web => {
                                self.is_in_web = true;
                                self.fall_distance = 0.0;
                            }
                            // BlockSoulSand
                            88 => {
                                self.motion_x *= 0.4;
                                self.motion_z *= 0.4;
                            }
                            // BlockCactus
                            81 => cactus = true,
                            _ => {}
                        }
                    }
                }
            }
        }
        cactus
    }

    /// `isOffsetPositionInLiquid`
    pub fn is_offset_position_in_liquid(
        &self,
        world: &ClientWorld,
        dx: f64,
        dy: f64,
        dz: f64,
    ) -> bool {
        let bb = self.bounding_box.offset_box(dx, dy, dz);
        let mut boxes = CollidingBoxes::new();
        shape::colliding_boxes(world, &bb, &mut boxes);
        boxes.is_empty() && !world.is_any_liquid(&bb)
    }

    /// `isInsideOfMaterial(material)` for an entity whose eyes are
    /// `eye_height` above `posY`.
    pub fn is_inside_of_material(
        &self,
        world: &ClientWorld,
        material: &str,
        eye_height: f32,
    ) -> bool {
        let eye = self.pos_y + eye_height as f64;
        let x = MathHelper::floor_double(self.pos_x);
        let y = MathHelper::floor_float(MathHelper::floor_double(eye) as f32);
        let z = MathHelper::floor_double(self.pos_z);
        if is_material(world.def(x, y, z), material) {
            let fill = shape::liquid_height_percent(world.metadata(x, y, z)) - 0.111_111_11;
            let surface = (y + 1) as f32 - fill;
            eye < surface as f64
        } else {
            false
        }
    }

    /// `handleLavaMovement`: whether the entity is in lava.
    pub fn handle_lava_movement(&self, world: &ClientWorld) -> bool {
        world.is_material_in_bb(
            &self.bounding_box.expand(
                -0.100_000_001_490_116_12,
                -0.400_000_005_960_464_5,
                -0.100_000_001_490_116_12,
            ),
            "lava",
        )
    }

    /// `handleWaterMovement`: updates `inWater`, applies the current's push
    /// (when `pushed`) and reports the splash on entering.
    pub fn handle_water_movement(
        &mut self,
        world: &ClientWorld,
        pushed: bool,
        splash_sound: &str,
        events: &mut Events,
    ) -> bool {
        let bb = self
            .bounding_box
            .expand(0.0, -0.400_000_005_960_464_5, 0.0)
            .contract(0.001, 0.001, 0.001);
        let (inside, flow) = world.handle_material_acceleration(&bb, "water");
        if pushed && flow.length() > 0.0 {
            self.motion_x += flow.x * 0.014;
            self.motion_y += flow.y * 0.014;
            self.motion_z += flow.z * 0.014;
        }
        if inside {
            if !self.in_water && !self.first_update {
                let mut v = MathHelper::sqrt_double(
                    self.motion_x * self.motion_x * 0.200_000_002_980_232_24
                        + self.motion_y * self.motion_y
                        + self.motion_z * self.motion_z * 0.200_000_002_980_232_24,
                ) * 0.2;
                if v > 1.0 {
                    v = 1.0;
                }
                let pitch = 1.0 + (self.rand.next_float() - self.rand.next_float()) * 0.4;
                events.sound(
                    splash_sound,
                    self.pos_x,
                    self.pos_y - self.y_offset as f64,
                    self.pos_z,
                    v,
                    pitch,
                );
                let surface = MathHelper::floor_double(self.bounding_box.min_y) as f32;
                let n = 1.0 + self.width * 20.0;
                let mut i = 0;
                while (i as f32) < n {
                    let ox = (self.rand.next_float() * 2.0 - 1.0) * self.width;
                    let oz = (self.rand.next_float() * 2.0 - 1.0) * self.width;
                    let vy = self.motion_y - (self.rand.next_float() * 0.2) as f64;
                    events.particle(
                        "bubble",
                        [
                            self.pos_x + ox as f64,
                            (surface + 1.0) as f64,
                            self.pos_z + oz as f64,
                        ],
                        [self.motion_x, vy, self.motion_z],
                    );
                    i += 1;
                }
                let mut i = 0;
                while (i as f32) < n {
                    let ox = (self.rand.next_float() * 2.0 - 1.0) * self.width;
                    let oz = (self.rand.next_float() * 2.0 - 1.0) * self.width;
                    events.particle(
                        "splash",
                        [
                            self.pos_x + ox as f64,
                            (surface + 1.0) as f64,
                            self.pos_z + oz as f64,
                        ],
                        [self.motion_x, self.motion_y, self.motion_z],
                    );
                    i += 1;
                }
            }
            self.fall_distance = 0.0;
            self.in_water = true;
            self.fire = 0;
        } else {
            self.in_water = false;
        }
        self.in_water
    }

    /// `func_145771_j`: push the entity out of the block it is stuck in.
    /// Returns whether it was inside one.
    pub fn push_out_of_blocks(&mut self, world: &ClientWorld, x: f64, y: f64, z: f64) -> bool {
        let bx = MathHelper::floor_double(x);
        let by = MathHelper::floor_double(y);
        let bz = MathHelper::floor_double(z);
        let fx = x - bx as f64;
        let fy = y - by as f64;
        let fz = z - bz as f64;
        // World.func_147461_a: the full-cube boxes inside the entity's box.
        let mut boxes = CollidingBoxes::new();
        shape::colliding_boxes(world, &self.bounding_box, &mut boxes);
        // World.func_147469_q → Block.isBlockNormalCube.
        let cube = |x: i32, y: i32, z: i32| {
            world
                .def(x, y, z)
                .is_some_and(|d| d.material.blocks_movement && d.render_as_normal)
        };
        if boxes.is_empty() && !cube(bx, by, bz) {
            return false;
        }
        let west = !cube(bx - 1, by, bz);
        let east = !cube(bx + 1, by, bz);
        let up = !cube(bx, by + 1, bz);
        let north = !cube(bx, by, bz - 1);
        let south = !cube(bx, by, bz + 1);
        let mut side = 3;
        let mut best = 9999.0;
        if west && fx < best {
            best = fx;
            side = 0;
        }
        if east && 1.0 - fx < best {
            best = 1.0 - fx;
            side = 1;
        }
        if up && 1.0 - fy < best {
            best = 1.0 - fy;
            side = 3;
        }
        if north && fz < best {
            best = fz;
            side = 4;
        }
        if south && 1.0 - fz < best {
            side = 5;
        }
        let speed = (self.rand.next_float() * 0.2 + 0.1) as f64;
        match side {
            0 => self.motion_x = -speed,
            1 => self.motion_x = speed,
            3 => self.motion_y = speed,
            4 => self.motion_z = -speed,
            5 => self.motion_z = speed,
            _ => {}
        }
        true
    }

    /// `isWet`: in water, or out in the rain at `posY` or `posY + height`.
    pub fn is_wet(&self, world: &ClientWorld, raining: bool) -> bool {
        let x = MathHelper::floor_double(self.pos_x);
        let z = MathHelper::floor_double(self.pos_z);
        self.in_water
            || world.can_lightning_strike_at(x, MathHelper::floor_double(self.pos_y), z, raining)
            || world.can_lightning_strike_at(
                x,
                MathHelper::floor_double(self.pos_y + self.height as f64),
                z,
                raining,
            )
    }

    /// The position interpolated between the previous tick and this one
    /// (`lastTickPos + (pos − lastTickPos) × partial`).
    pub fn render_pos(&self, partial: f32) -> [f64; 3] {
        let p = partial as f64;
        [
            self.last_tick_pos_x + (self.pos_x - self.last_tick_pos_x) * p,
            self.last_tick_pos_y + (self.pos_y - self.last_tick_pos_y) * p,
            self.last_tick_pos_z + (self.pos_z - self.last_tick_pos_z) * p,
        ]
    }

    /// `isBurning`: its own fire, or on a server's world the server's word
    /// (flag 0). None of the entities with no field of their own for the
    /// flag is `isImmuneToFire`.
    pub fn is_burning(&self) -> bool {
        self.fire > 0 || self.flags & other_player::FLAG_BURNING != 0
    }

    /// `getBrightnessForRender`: the `(block, sky)` light the entity is
    /// drawn with.
    pub fn light_for_render(&self, world: &ClientWorld) -> (u8, u8) {
        let x = MathHelper::floor_double(self.pos_x);
        let z = MathHelper::floor_double(self.pos_z);
        if world.contains(x >> 4, z >> 4) {
            let h = (self.bounding_box.max_y - self.bounding_box.min_y) * 0.66;
            let y = MathHelper::floor_double(self.pos_y - self.y_offset as f64 + h);
            world.light_for_render(x, y, z)
        } else {
            (0, 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capes_point_trails_a_quarter_of_the_way() {
        let mut c = CapeChase::default();
        c.cur = [0.0, 64.0, 0.0];
        c.prev = c.cur;
        c.update([1.0, 64.0, 0.0]);
        assert_eq!(c.prev, [0.0, 64.0, 0.0]);
        assert_eq!(c.cur, [0.25, 64.0, 0.0]);
        assert_eq!(c.at(0.5), [0.125, 64.0, 0.0]);
        c.update([1.0, 64.0, 0.0]);
        assert_eq!(c.cur[0], 0.25 + 0.75 * 0.25);
    }

    #[test]
    fn far_behind_it_jumps_to_the_player_and_still_moves_on() {
        // A new player far from the origin: the point overshoots, then
        // jumps back and forth until it is within ten blocks.
        let mut c = CapeChase::default();
        c.update([100.0, 70.0, -5.0]);
        assert_eq!(c.prev, [100.0, 70.0, 0.0]);
        assert_eq!(c.cur, [125.0, 87.5, -1.25]);
        c.update([100.0, 70.0, -5.0]);
        assert_eq!(c.prev, [100.0, 70.0, -1.25]);
        assert_eq!(c.cur, [93.75, 65.625, -1.25 + (-5.0 + 1.25) * 0.25]);
        c.update([100.0, 70.0, -5.0]);
        assert_eq!(c.prev[0], 93.75, "within ten: no jump");
        assert_eq!(c.cur[0], 93.75 + 6.25 * 0.25);
    }

    #[test]
    fn the_hide_cape_bit_is_bit_one() {
        assert!(!hides_cape(0));
        assert!(hides_cape(2));
        assert!(!hides_cape(1 | 4));
        assert_eq!(set_hide_cape(5, true), 7);
        assert_eq!(set_hide_cape(7, false), 5);
    }

    #[test]
    fn optifines_cape_comes_before_the_profiles() {
        let mut t = PlayerTextures::default();
        assert!(t.cape(true).is_none() && !t.has_skin());
        t.cape = Some("skins/c".into());
        assert_eq!(t.cape(true), Some("skins/c"));
        t.of_cape = Some("capeof/x".into());
        assert_eq!(t.cape(true), Some("capeof/x"));
        assert_eq!(t.cape(false), None);
    }
}
