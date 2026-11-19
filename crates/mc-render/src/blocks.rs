//! The vanilla block registry, re-exported from [`mc_world::block`].
//!
//! The table used to be duplicated here with only names and textures; it now
//! lives in `mc-world` with every static property, generated from the Java
//! source by `tools/gen_blocks.py`.

pub use mc_world::block::{
    BLOCK_COUNT, BLOCKS, BlockDef, MAX_BLOCK_ID, Material, VanillaBlocks, block_by_id,
    block_by_name,
};
