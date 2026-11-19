//! Dropped items (`net.minecraft.entity.item.EntityItem`).

use super::{Entity, Events, MoveOpts};
use crate::world_view::{ClientWorld, is_material};
use mc_core::MathHelper;
use mc_item::ItemStack;
use mc_world::block::block_by_id;

/// `EntityItem`
#[derive(Debug, Clone)]
pub struct ItemEntity {
    pub e: Entity,
    /// `getEntityItem`
    pub stack: ItemStack,
    /// Ticks lived; the item despawns at 6000.
    pub age: i32,
    pub delay_before_can_pickup: i32,
    health: i32,
    /// A random phase for the bobbing and spinning.
    pub hover_start: f32,
    /// `worldObj.isClient`: an item a server sent, which only moves here;
    /// the server burns it, merges it and lets it despawn.
    pub client: bool,
}

impl ItemEntity {
    /// `EntityItem(World, x, y, z, ItemStack)`
    pub fn new(x: f64, y: f64, z: f64, stack: ItemStack) -> Self {
        let mut e = Entity::new();
        let hover_start = (e.rand.next_double() * std::f64::consts::PI * 2.0) as f32;
        e.set_size(0.25, 0.25);
        e.y_offset = e.height / 2.0;
        e.set_position(x, y, z);
        e.last_tick_pos_x = x;
        e.last_tick_pos_y = y;
        e.last_tick_pos_z = z;
        e.prev_pos_x = x;
        e.prev_pos_y = y;
        e.prev_pos_z = z;
        e.rotation_yaw = (e.rand.next_double() * 360.0) as f32;
        e.motion_x = (e.rand.next_double() * 0.200_000_002_980_232_24 - 0.100_000_001_490_116_12)
            as f32 as f64;
        e.motion_y = 0.200_000_002_980_232_24;
        e.motion_z = (e.rand.next_double() * 0.200_000_002_980_232_24 - 0.100_000_001_490_116_12)
            as f32 as f64;
        ItemEntity {
            e,
            stack,
            age: 0,
            delay_before_can_pickup: 0,
            health: 5,
            hover_start,
            client: false,
        }
    }

    /// `EntityItem(World, x, y, z)` on a client world (`S0EPacketSpawnObject`
    /// type 2). It has no stack until the entity's metadata arrives, and
    /// `getEntityItem` shows stone meanwhile.
    pub fn new_client(x: f64, y: f64, z: f64) -> Self {
        let stone = mc_item::item_by_id(1).expect("stone");
        let mut item = Self::new(x, y, z, ItemStack::new(stone, 1, 0));
        item.client = true;
        item
    }

    /// `Entity.onStruckByLightning`: `dealFireDamage(5)`, which destroys the
    /// item, and alight for 8 seconds.
    pub fn on_struck_by_lightning(&mut self) {
        self.attack(5.0);
        self.e.fire += 1;
        if self.e.fire == 0 {
            self.e.fire = 8 * 20;
        }
    }

    /// `attackEntityFrom`: fire, lava and cactus destroy items.
    fn attack(&mut self, amount: f32) {
        self.health = (self.health as f32 - amount) as i32;
        if self.health <= 0 {
            self.e.is_dead = true;
        }
    }

    /// `onUpdate`
    pub fn on_update(&mut self, world: &ClientWorld, raining: bool, events: &mut Events) {
        let e = &mut self.e;
        e.last_tick_pos_x = e.pos_x;
        e.last_tick_pos_y = e.pos_y;
        e.last_tick_pos_z = e.pos_z;
        e.ticks_existed += 1;

        // Entity.onEntityUpdate
        e.prev_distance_walked_modified = e.distance_walked_modified;
        e.prev_pos_x = e.pos_x;
        e.prev_pos_y = e.pos_y;
        e.prev_pos_z = e.pos_z;
        e.prev_rotation_pitch = e.rotation_pitch;
        e.prev_rotation_yaw = e.rotation_yaw;
        // EntityItem.handleWaterMovement: only the current's push.
        let (_, flow) = world.handle_material_acceleration(&e.bounding_box, "water");
        if flow.length() > 0.0 {
            e.motion_x += flow.x * 0.014;
            e.motion_y += flow.y * 0.014;
            e.motion_z += flow.z * 0.014;
        }
        if self.client {
            e.fire = 0;
        } else if e.fire > 0 {
            let burn = e.fire % 20 == 0;
            e.fire -= 1;
            if burn {
                self.attack(1.0);
            }
        }
        let e = &mut self.e;
        if e.handle_lava_movement(world) {
            e.fire = e.fire.max(15 * 20);
            e.fall_distance *= 0.5;
            self.attack(4.0);
        }
        let e = &mut self.e;
        if e.pos_y < -64.0 {
            e.is_dead = true;
        }
        e.first_update = false;

        if self.delay_before_can_pickup > 0 {
            self.delay_before_can_pickup -= 1;
        }
        e.prev_pos_x = e.pos_x;
        e.prev_pos_y = e.pos_y;
        e.prev_pos_z = e.pos_z;
        e.motion_y -= 0.039_999_999_105_930_33;
        let (x, z) = (e.pos_x, e.pos_z);
        let mid = (e.bounding_box.min_y + e.bounding_box.max_y) / 2.0;
        e.no_clip = e.push_out_of_blocks(world, x, mid, z);
        let (mx, my, mz) = (e.motion_x, e.motion_y, e.motion_z);
        let report = e.move_entity(world, mx, my, mz, MoveOpts::default());
        if !e.no_clip {
            // Entity.updateFallState; items take no fall damage.
            if e.on_ground {
                e.fall_distance = 0.0;
            } else if report.dy < 0.0 {
                e.fall_distance = (e.fall_distance as f64 - report.dy) as f32;
            }
            let wet = e.is_wet(world, raining);
            if report.in_fire {
                if !wet {
                    e.fire += 1;
                    if e.fire == 0 {
                        e.fire = 8 * 20;
                    }
                }
                // dealFireDamage
                self.attack(1.0);
            } else if e.fire <= 0 {
                e.fire = -e.fire_resistance;
            }
            if report.touched_cactus {
                self.attack(1.0);
            }
        }
        let e = &mut self.e;

        let moved = e.prev_pos_x as i32 != e.pos_x as i32
            || e.prev_pos_y as i32 != e.pos_y as i32
            || e.prev_pos_z as i32 != e.pos_z as i32;
        if moved || e.ticks_existed % 25 == 0 {
            let (bx, by, bz) = (
                MathHelper::floor_double(e.pos_x),
                MathHelper::floor_double(e.pos_y),
                MathHelper::floor_double(e.pos_z),
            );
            if is_material(world.def(bx, by, bz), "lava") {
                e.motion_y = 0.200_000_002_980_232_24;
                e.motion_x = ((e.rand.next_float() - e.rand.next_float()) * 0.2) as f64;
                e.motion_z = ((e.rand.next_float() - e.rand.next_float()) * 0.2) as f64;
                let pitch = 2.0 + e.rand.next_float() * 0.4;
                // playSound goes through World.playSoundAtEntity, which a
                // client world leaves to the server.
                if !self.client {
                    events.sound(
                        "random.fizz",
                        e.pos_x,
                        e.pos_y - e.y_offset as f64,
                        e.pos_z,
                        0.4,
                        pitch,
                    );
                }
            }
        }

        let mut friction = 0.98f32;
        if e.on_ground {
            let below = world.block(
                MathHelper::floor_double(e.pos_x),
                MathHelper::floor_double(e.bounding_box.min_y) - 1,
                MathHelper::floor_double(e.pos_z),
            );
            friction = block_by_id(below).map_or(0.6, |d| d.slipperiness) * 0.98;
        }
        e.motion_x *= friction as f64;
        e.motion_y *= 0.980_000_019_073_486_3;
        e.motion_z *= friction as f64;
        if e.on_ground {
            e.motion_y *= -0.5;
        }
        self.age += 1;
        if !self.client && self.age >= 6000 {
            self.e.is_dead = true;
        }
    }

    /// Whether `searchForOtherItemsNearby` should run this tick.
    pub fn wants_merge(&self) -> bool {
        let e = &self.e;
        e.prev_pos_x as i32 != e.pos_x as i32
            || e.prev_pos_y as i32 != e.pos_y as i32
            || e.prev_pos_z as i32 != e.pos_z as i32
            || e.ticks_existed % 25 == 0
    }

    /// `combineItems`: merge this stack into `other` when they match.
    /// Returns whether this entity was absorbed.
    pub fn combine_items(&mut self, other: &mut ItemEntity) -> bool {
        if self.e.is_dead || other.e.is_dead {
            return false;
        }
        let (a, b) = (&self.stack, &other.stack);
        if b.item.id != a.item.id || !a.tags_equal(b) {
            return false;
        }
        if b.has_subtypes() && b.damage != a.damage {
            return false;
        }
        if b.size < a.size {
            return other.combine_items(self);
        }
        if b.size + a.size > b.max_stack() {
            return false;
        }
        other.stack.size += self.stack.size;
        other.delay_before_can_pickup = other
            .delay_before_can_pickup
            .max(self.delay_before_can_pickup);
        other.age = other.age.min(self.age);
        self.e.is_dead = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_item::item_by_name;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    fn floor() -> ClientWorld {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        for x in 0..16 {
            for z in 0..16 {
                c.set_block(x, 63, z, 1, 0, &VanillaBlocks);
            }
        }
        c.generate_skylight_map(&VanillaBlocks);
        w.insert(c);
        w
    }

    fn stack(n: i32) -> ItemStack {
        ItemStack::new(item_by_name("cobblestone").unwrap(), n, 0)
    }

    #[test]
    fn items_fall_and_come_to_rest() {
        let w = floor();
        let mut item = ItemEntity::new(8.5, 66.0, 8.5, stack(1));
        let mut ev = Events::default();
        for _ in 0..100 {
            item.on_update(&w, false, &mut ev);
        }
        assert!(!item.e.is_dead);
        assert!((item.e.bounding_box.min_y - 64.0).abs() < 0.01);
        assert_eq!(item.age, 100);
    }

    #[test]
    fn items_despawn_after_five_minutes() {
        let w = floor();
        let mut item = ItemEntity::new(8.5, 64.2, 8.5, stack(1));
        let mut ev = Events::default();
        for _ in 0..6000 {
            item.on_update(&w, false, &mut ev);
        }
        assert!(item.e.is_dead);
    }

    #[test]
    fn matching_stacks_merge_into_the_larger() {
        let mut a = ItemEntity::new(0.0, 0.0, 0.0, stack(3));
        let mut b = ItemEntity::new(0.0, 0.0, 0.0, stack(10));
        assert!(a.combine_items(&mut b));
        assert!(a.e.is_dead);
        assert_eq!(b.stack.size, 13);
        // A full stack does not take more.
        let mut c = ItemEntity::new(0.0, 0.0, 0.0, stack(60));
        assert!(!c.combine_items(&mut b));
    }
}
