//! Falling sand, gravel and anvils
//! (`net.minecraft.entity.item.EntityFallingBlock`, `BlockFalling`).

use super::{Entity, MoveOpts};
use crate::world_view::{ClientWorld, is_material};
use mc_core::MathHelper;
use mc_world::block::block_by_id;

/// What a falling block asks of the world this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallingEvent {
    /// `World.setBlockToAir`: the block it started from.
    RemoveBlock { x: i32, y: i32, z: i32 },
    /// `World.setBlock`: it landed.
    PlaceBlock {
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: u8,
    },
    /// `entityDropItem`: it could not be placed and drops as an item.
    DropItem { id: u16, damage: i32 },
}

/// `BlockFalling.func_149831_e`: whether a falling block can fall into the
/// position (air, fire, water or lava).
pub fn can_fall_into(world: &ClientWorld, x: i32, y: i32, z: i32) -> bool {
    let id = world.block(x, y, z);
    if id == 0 || id == 51 {
        return true;
    }
    let def = world.def(x, y, z);
    is_material(def, "water") || is_material(def, "lava")
}

/// `Block.damageDropped` for the blocks that fall (sand keeps its variant;
/// anvils keep their damage level).
fn damage_dropped(id: u16, meta: u8) -> i32 {
    match id {
        // sand: red sand
        12 => meta as i32,
        // anvil: metadata >> 2
        145 => (meta >> 2) as i32,
        _ => 0,
    }
}

/// `EntityFallingBlock`
#[derive(Debug, Clone)]
pub struct FallingBlock {
    pub e: Entity,
    /// `field_145811_e`
    pub block: u16,
    /// `field_145814_a`
    pub meta: u8,
    /// `field_145812_b`: ticks fallen.
    pub time: i32,
    /// `worldObj.isClient`: a block a server sent, which only falls here;
    /// the server removes, lands and drops it.
    pub client: bool,
}

impl FallingBlock {
    /// `EntityFallingBlock(World, x, y, z, Block, meta)`
    pub fn new(x: f64, y: f64, z: f64, block: u16, meta: u8) -> Self {
        let mut e = Entity::new();
        e.set_size(0.98, 0.98);
        e.y_offset = e.height / 2.0;
        e.set_position(x, y, z);
        e.prev_pos_x = x;
        e.prev_pos_y = y;
        e.prev_pos_z = z;
        e.last_tick_pos_x = x;
        e.last_tick_pos_y = y;
        e.last_tick_pos_z = z;
        FallingBlock {
            e,
            block,
            meta,
            time: 0,
            client: false,
        }
    }

    /// `BlockFalling.func_149830_m`: the entity for the block at a
    /// position, when the block below lets it fall.
    pub fn from_block(world: &ClientWorld, x: i32, y: i32, z: i32) -> Option<Self> {
        if y < 0 || !can_fall_into(world, x, y - 1, z) {
            return None;
        }
        Some(Self::new(
            (x as f32 + 0.5) as f64,
            (y as f32 + 0.5) as f64,
            (z as f32 + 0.5) as f64,
            world.block(x, y, z),
            world.metadata(x, y, z),
        ))
    }

    /// `onUpdate`. Returns what the world must do.
    pub fn on_update(&mut self, world: &ClientWorld) -> Option<FallingEvent> {
        let e = &mut self.e;
        e.last_tick_pos_x = e.pos_x;
        e.last_tick_pos_y = e.pos_y;
        e.last_tick_pos_z = e.pos_z;
        e.ticks_existed += 1;
        if self.block == 0 {
            e.is_dead = true;
            return None;
        }
        e.prev_pos_x = e.pos_x;
        e.prev_pos_y = e.pos_y;
        e.prev_pos_z = e.pos_z;
        self.time += 1;
        e.motion_y -= 0.039_999_999_105_930_33;
        let (mx, my, mz) = (e.motion_x, e.motion_y, e.motion_z);
        e.move_entity(world, mx, my, mz, MoveOpts::default());
        e.motion_x *= 0.980_000_019_073_486_3;
        e.motion_y *= 0.980_000_019_073_486_3;
        e.motion_z *= 0.980_000_019_073_486_3;
        if self.client {
            return None;
        }

        let x = MathHelper::floor_double(e.pos_x);
        let y = MathHelper::floor_double(e.pos_y);
        let z = MathHelper::floor_double(e.pos_z);
        if self.time == 1 {
            if world.block(x, y, z) != self.block {
                e.is_dead = true;
                return None;
            }
            return Some(FallingEvent::RemoveBlock { x, y, z });
        }
        if e.on_ground {
            e.motion_x *= 0.699_999_988_079_071;
            e.motion_z *= 0.699_999_988_079_071;
            e.motion_y *= -0.5;
            // Blocks.piston_extension
            if world.block(x, y, z) != 36 {
                e.is_dead = true;
                // World.canPlaceEntityOnSide(block, x, y, z, true, 1, null, null)
                let existing = world.def(x, y, z);
                let replaceable = existing.is_none_or(|d| d.material.replaceable);
                let can_place =
                    (is_material(existing, "circuits") && self.block == 145) || replaceable;
                if can_place && !can_fall_into(world, x, y - 1, z) {
                    return Some(FallingEvent::PlaceBlock {
                        x,
                        y,
                        z,
                        id: self.block,
                        meta: self.meta,
                    });
                }
                return Some(FallingEvent::DropItem {
                    id: self.block,
                    damage: damage_dropped(self.block, self.meta),
                });
            }
        } else if self.time > 100 && (!(1..=256).contains(&y)) || self.time > 600 {
            e.is_dead = true;
            return Some(FallingEvent::DropItem {
                id: self.block,
                damage: damage_dropped(self.block, self.meta),
            });
        }
        None
    }

    /// The block's registry entry.
    pub fn def(&self) -> Option<&'static mc_world::block::BlockDef> {
        block_by_id(self.block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_world::Chunk;
    use mc_world::block::VanillaBlocks;

    #[test]
    fn sand_falls_and_lands() {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        for x in 0..16 {
            for z in 0..16 {
                c.set_block(x, 60, z, 1, 0, &VanillaBlocks);
            }
        }
        c.set_block(8, 66, 8, 12, 0, &VanillaBlocks);
        c.generate_skylight_map(&VanillaBlocks);
        w.insert(c);

        let mut f = FallingBlock::from_block(&w, 8, 66, 8).expect("air below");
        assert_eq!(
            f.on_update(&w),
            Some(FallingEvent::RemoveBlock { x: 8, y: 66, z: 8 })
        );
        w.set_block(8, 66, 8, 0, 0);
        let mut landed = None;
        for _ in 0..100 {
            if let Some(ev) = f.on_update(&w) {
                landed = Some(ev);
                break;
            }
        }
        assert_eq!(
            landed,
            Some(FallingEvent::PlaceBlock {
                x: 8,
                y: 61,
                z: 8,
                id: 12,
                meta: 0
            })
        );
        assert!(f.e.is_dead);
    }

    #[test]
    fn supported_blocks_do_not_fall() {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        c.set_block(8, 60, 8, 1, 0, &VanillaBlocks);
        c.set_block(8, 61, 8, 13, 0, &VanillaBlocks);
        w.insert(c);
        assert!(FallingBlock::from_block(&w, 8, 61, 8).is_none());
    }
}
