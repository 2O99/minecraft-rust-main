//! `net.minecraft.world.IBlockAccess`: read access to blocks and metadata,
//! the part of `World` that block shape, drop and placement logic needs.

use super::{BlockDef, block_by_id};
use std::collections::HashMap;

/// Read-only block access (`IBlockAccess` / the block getters of `World`).
pub trait BlockAccess {
    /// `World.getBlock` as a numeric id: air (0) outside the loaded chunks
    /// and the 0..256 height range.
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16;

    /// `World.getBlockMetadata`: 0 where there is no block.
    fn block_meta(&self, x: i32, y: i32, z: i32) -> u8;

    /// `World.blockExists(x, 64, z)`: whether the column's chunk is loaded.
    fn block_exists(&self, _x: i32, _z: i32) -> bool {
        true
    }

    /// The registry entry of the block at a position (`None` for air and
    /// unregistered ids).
    fn block_def(&self, x: i32, y: i32, z: i32) -> Option<&'static BlockDef> {
        match self.block_id(x, y, z) {
            0 => None,
            id => block_by_id(id),
        }
    }
}

impl<T: BlockAccess + ?Sized> BlockAccess for &T {
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16 {
        (**self).block_id(x, y, z)
    }
    fn block_meta(&self, x: i32, y: i32, z: i32) -> u8 {
        (**self).block_meta(x, y, z)
    }
    fn block_exists(&self, x: i32, z: i32) -> bool {
        (**self).block_exists(x, z)
    }
}

/// A sparse in-memory world: every position not set is air. Used by tests
/// and by code that needs to evaluate block logic on a hypothetical world.
#[derive(Debug, Default, Clone)]
pub struct MapBlocks {
    blocks: HashMap<(i32, i32, i32), (u16, u8)>,
}

impl MapBlocks {
    pub fn new() -> Self {
        Self::default()
    }

    /// `World.setBlock(x, y, z, block, meta, flags)`.
    pub fn set(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) -> &mut Self {
        if id == 0 {
            self.blocks.remove(&(x, y, z));
        } else {
            self.blocks.insert((x, y, z), (id, meta));
        }
        self
    }

    /// Set a block by registry name (panics on an unknown name; test helper).
    pub fn set_named(&mut self, x: i32, y: i32, z: i32, name: &str, meta: u8) -> &mut Self {
        let id = super::block_by_name(name)
            .unwrap_or_else(|| panic!("unknown block `{name}`"))
            .id;
        self.set(x, y, z, id, meta)
    }
}

impl BlockAccess for MapBlocks {
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16 {
        self.blocks.get(&(x, y, z)).map_or(0, |b| b.0)
    }
    fn block_meta(&self, x: i32, y: i32, z: i32) -> u8 {
        self.blocks.get(&(x, y, z)).map_or(0, |b| b.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_blocks_default_to_air() {
        let mut w = MapBlocks::new();
        w.set_named(1, 2, 3, "stone", 0).set(4, 5, 6, 35, 14);
        assert_eq!(w.block_id(1, 2, 3), 1);
        assert_eq!(w.block_meta(4, 5, 6), 14);
        assert_eq!(w.block_id(0, 0, 0), 0);
        assert_eq!(w.block_def(4, 5, 6).unwrap().name, "wool");
        assert!(w.block_def(0, 0, 0).is_none());
        w.set(1, 2, 3, 0, 0);
        assert_eq!(w.block_id(1, 2, 3), 0);
    }
}
