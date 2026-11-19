//! Port of `net.minecraft.world.chunk.storage.ExtendedBlockStorage`.
//!
//! A 16×16×16 chunk section. Block ids are stored split across two arrays:
//! the low byte in a `u8` array and, only when needed, the high nibble in a
//! [`NibbleArray`]. That split is why 1.7.10 supports 4096 block ids while
//! still writing compact 1-byte-per-block data for vanilla worlds.
//!
//! # Reference counting
//!
//! Vanilla tracks `blockRefCount` and `tickRefCount` so it can skip empty
//! sections entirely. The counts are maintained on every write, and an
//! incorrect count causes invisible-but-present chunks, so they are ported
//! exactly.

use crate::nibble::NibbleArray;

/// Number of blocks in a 16×16×16 section.
pub const SECTION_VOLUME: usize = 16 * 16 * 16;

/// A 16×16×16 chunk section.
///
/// Ported from `net.minecraft.world.chunk.storage.ExtendedBlockStorage`.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtendedBlockStorage {
    /// The section's Y base, in world block coordinates (`yBase >> 4` is the
    /// index within the chunk).
    pub y_base: i32,
    block_lsb: Vec<u8>,
    /// Lazily allocated: only exists once a block id above 255 is stored.
    block_msb: Option<NibbleArray>,
    metadata: NibbleArray,
    block_light: NibbleArray,
    /// `None` in dimensions without skylight (the Nether and the End).
    sky_light: Option<NibbleArray>,
    block_ref_count: i32,
    tick_ref_count: i32,
}

/// Describes whether a block occupies space and whether it ticks randomly.
///
/// Vanilla consults `Block` objects for these. This trait keeps the section
/// independent of the block registry so it can be tested standalone.
pub trait BlockProperties {
    fn is_air(&self, id: u32) -> bool;
    fn ticks_randomly(&self, id: u32) -> bool;

    /// `Block.getLightOpacity` (0–255). Default: air is transparent, every
    /// other block fully opaque — the value vanilla uses for solid cubes.
    fn light_opacity(&self, id: u32) -> u8 {
        if self.is_air(id) { 0 } else { 255 }
    }

    /// `material.blocksMovement() || material.isLiquid()`, used by
    /// `Chunk.getPrecipitationHeight`. Default: everything but air.
    fn stops_precipitation(&self, id: u32) -> bool {
        !self.is_air(id)
    }

    /// `block instanceof ITileEntityProvider`. Default: none.
    fn has_tile_entity(&self, _id: u32) -> bool {
        false
    }
}

fn check_len(field: &'static str, expected: usize, found: usize) -> Result<(), crate::WorldError> {
    if expected == found {
        Ok(())
    } else {
        Err(crate::WorldError::InvalidArrayLength {
            field,
            expected,
            found,
        })
    }
}

/// A minimal [`BlockProperties`] where only id 0 is air and nothing ticks.
pub struct DefaultBlockProperties;

impl BlockProperties for DefaultBlockProperties {
    #[inline]
    fn is_air(&self, id: u32) -> bool {
        id == 0
    }
    #[inline]
    fn ticks_randomly(&self, _id: u32) -> bool {
        false
    }
}

impl ExtendedBlockStorage {
    /// Create an empty section at the given Y base.
    ///
    /// `has_skylight` is false for the Nether and the End.
    pub fn new(y_base: i32, has_skylight: bool) -> Self {
        Self {
            y_base,
            block_lsb: vec![0u8; SECTION_VOLUME],
            block_msb: None,
            metadata: NibbleArray::new(SECTION_VOLUME, 4),
            block_light: NibbleArray::new(SECTION_VOLUME, 4),
            sky_light: if has_skylight {
                Some(NibbleArray::new(SECTION_VOLUME, 4))
            } else {
                None
            },
            block_ref_count: 0,
            tick_ref_count: 0,
        }
    }

    /// `ExtendedBlockStorage.getYLocation`
    #[inline]
    pub fn y_location(&self) -> i32 {
        self.y_base
    }

    /// `ExtendedBlockStorage.isEmpty`
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.block_ref_count == 0
    }

    /// `ExtendedBlockStorage.getNeedsRandomTick`
    #[inline]
    pub fn needs_random_tick(&self) -> bool {
        self.tick_ref_count > 0
    }

    /// Non-air block count.
    #[inline]
    pub fn block_ref_count(&self) -> i32 {
        self.block_ref_count
    }

    /// `ExtendedBlockStorage.func_150819_a` — read the extended block id.
    #[inline]
    pub fn get_block_id(&self, x: usize, y: usize, z: usize) -> u32 {
        let lsb = self.block_lsb[(y << 8) | (z << 4) | x] as u32;
        match &self.block_msb {
            Some(msb) => lsb | ((msb.get(x, y, z) as u32) << 8),
            None => lsb,
        }
    }

    /// `ExtendedBlockStorage.func_150818_a` — write the extended block id.
    pub fn set_block_id<P: BlockProperties>(
        &mut self,
        x: usize,
        y: usize,
        z: usize,
        id: u32,
        props: &P,
    ) {
        let old = self.get_block_id(x, y, z);

        if !props.is_air(old) {
            self.block_ref_count -= 1;
            if props.ticks_randomly(old) {
                self.tick_ref_count -= 1;
            }
        }
        if !props.is_air(id) {
            self.block_ref_count += 1;
            if props.ticks_randomly(id) {
                self.tick_ref_count += 1;
            }
        }

        self.block_lsb[(y << 8) | (z << 4) | x] = (id & 0xFF) as u8;

        if id > 255 {
            let msb = self
                .block_msb
                .get_or_insert_with(|| NibbleArray::new(SECTION_VOLUME, 4));
            msb.set(x, y, z, ((id & 0xF00) >> 8) as u8);
        } else if let Some(msb) = &mut self.block_msb {
            // Must clear the high bits, otherwise stale MSB data resurfaces.
            msb.set(x, y, z, 0);
        }
    }

    /// `ExtendedBlockStorage.getExtBlockMetadata`
    #[inline]
    pub fn get_metadata(&self, x: usize, y: usize, z: usize) -> u8 {
        self.metadata.get(x, y, z)
    }

    /// `ExtendedBlockStorage.setExtBlockMetadata`
    #[inline]
    pub fn set_metadata(&mut self, x: usize, y: usize, z: usize, value: u8) {
        self.metadata.set(x, y, z, value);
    }

    /// `ExtendedBlockStorage.getExtBlocklightValue`
    #[inline]
    pub fn get_block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        self.block_light.get(x, y, z)
    }

    /// `ExtendedBlockStorage.setExtBlocklightValue`
    #[inline]
    pub fn set_block_light(&mut self, x: usize, y: usize, z: usize, value: u8) {
        self.block_light.set(x, y, z, value);
    }

    /// `ExtendedBlockStorage.getExtSkylightValue` — `None` without skylight.
    #[inline]
    pub fn get_sky_light(&self, x: usize, y: usize, z: usize) -> Option<u8> {
        self.sky_light.as_ref().map(|s| s.get(x, y, z))
    }

    /// `ExtendedBlockStorage.setExtSkylightValue` — no-op without skylight.
    #[inline]
    pub fn set_sky_light(&mut self, x: usize, y: usize, z: usize, value: u8) {
        if let Some(s) = self.sky_light.as_mut() {
            s.set(x, y, z, value);
        }
    }

    pub fn has_sky_light(&self) -> bool {
        self.sky_light.is_some()
    }

    /// `ExtendedBlockStorage.getBlockLSBArray`
    pub fn block_lsb_array(&self) -> &[u8] {
        &self.block_lsb
    }

    /// `ExtendedBlockStorage.getBlockMSBArray`
    pub fn block_msb_array(&self) -> Option<&NibbleArray> {
        self.block_msb.as_ref()
    }

    pub fn metadata_array(&self) -> &NibbleArray {
        &self.metadata
    }

    pub fn block_light_array(&self) -> &NibbleArray {
        &self.block_light
    }

    pub fn sky_light_array(&self) -> Option<&NibbleArray> {
        self.sky_light.as_ref()
    }

    /// `ExtendedBlockStorage.clearMSBArray` — drop the high-nibble array.
    pub fn clear_msb_array(&mut self) {
        self.block_msb = None;
    }

    /// `ExtendedBlockStorage.createBlockMSBArray` — allocate (or return) the
    /// high-nibble array.
    pub fn create_block_msb_array(&mut self) -> &mut NibbleArray {
        self.block_msb
            .get_or_insert_with(|| NibbleArray::new(SECTION_VOLUME, 4))
    }

    /// Mutable view of the low-byte block id array (used by `Chunk.fillChunk`,
    /// which copies network data straight into it).
    pub fn block_lsb_mut(&mut self) -> &mut [u8] {
        &mut self.block_lsb
    }

    pub fn metadata_mut(&mut self) -> &mut NibbleArray {
        &mut self.metadata
    }

    pub fn block_light_mut(&mut self) -> &mut NibbleArray {
        &mut self.block_light
    }

    pub fn sky_light_mut(&mut self) -> Option<&mut NibbleArray> {
        self.sky_light.as_mut()
    }

    /// `ExtendedBlockStorage.setBlockLSBArray`.
    ///
    /// Vanilla stores whatever array it is given and later throws
    /// `ArrayIndexOutOfBoundsException` on a short one. Here the length is
    /// checked up front so a corrupt save becomes an error, not a panic.
    pub fn set_block_lsb_array(&mut self, data: Vec<u8>) -> Result<(), crate::WorldError> {
        check_len("Blocks", SECTION_VOLUME, data.len())?;
        self.block_lsb = data;
        Ok(())
    }

    /// `ExtendedBlockStorage.setBlockMSBArray`.
    pub fn set_block_msb_array(
        &mut self,
        data: Option<NibbleArray>,
    ) -> Result<(), crate::WorldError> {
        if let Some(d) = &data {
            check_len("Add", SECTION_VOLUME / 2, d.as_bytes().len())?;
        }
        self.block_msb = data;
        Ok(())
    }

    /// `ExtendedBlockStorage.setBlockMetadataArray`.
    pub fn set_metadata_array(&mut self, data: NibbleArray) -> Result<(), crate::WorldError> {
        check_len("Data", SECTION_VOLUME / 2, data.as_bytes().len())?;
        self.metadata = data;
        Ok(())
    }

    /// `ExtendedBlockStorage.setBlocklightArray`.
    pub fn set_block_light_array(&mut self, data: NibbleArray) -> Result<(), crate::WorldError> {
        check_len("BlockLight", SECTION_VOLUME / 2, data.as_bytes().len())?;
        self.block_light = data;
        Ok(())
    }

    /// `ExtendedBlockStorage.setSkylightArray`.
    pub fn set_sky_light_array(&mut self, data: NibbleArray) -> Result<(), crate::WorldError> {
        check_len("SkyLight", SECTION_VOLUME / 2, data.as_bytes().len())?;
        self.sky_light = Some(data);
        Ok(())
    }

    /// `ExtendedBlockStorage.removeInvalidBlocks`
    ///
    /// Rescans and recomputes both reference counts from scratch. Vanilla calls
    /// this after loading a section from disk, because the stored counts may
    /// disagree with the actual contents of a hand-edited or corrupted save.
    pub fn remove_invalid_blocks<P: BlockProperties>(&mut self, props: &P) {
        self.block_ref_count = 0;
        self.tick_ref_count = 0;
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let id = self.get_block_id(x, y, z);
                    if !props.is_air(id) {
                        self.block_ref_count += 1;
                        if props.ticks_randomly(id) {
                            self.tick_ref_count += 1;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section() -> ExtendedBlockStorage {
        ExtendedBlockStorage::new(0, true)
    }

    #[test]
    fn new_section_is_empty() {
        let s = section();
        assert!(s.is_empty());
        assert_eq!(s.block_ref_count(), 0);
        assert_eq!(s.block_lsb_array().len(), SECTION_VOLUME);
    }

    #[test]
    fn block_id_roundtrip_low_ids() {
        let mut s = section();
        let p = DefaultBlockProperties;
        s.set_block_id(1, 2, 3, 42, &p);
        assert_eq!(s.get_block_id(1, 2, 3), 42);
    }

    #[test]
    fn extended_ids_use_the_msb_nibble() {
        let mut s = section();
        let p = DefaultBlockProperties;
        s.set_block_id(0, 0, 0, 300, &p);
        assert_eq!(s.get_block_id(0, 0, 0), 300);
        assert!(s.block_msb_array().is_some());

        // LSB holds the low byte.
        assert_eq!(s.block_lsb_array()[0], 300u32 as u8);
    }

    #[test]
    fn maximum_extended_id_is_4095() {
        let mut s = section();
        let p = DefaultBlockProperties;
        s.set_block_id(5, 5, 5, 4095, &p);
        assert_eq!(s.get_block_id(5, 5, 5), 4095);
    }

    #[test]
    fn msb_is_cleared_when_lowering_to_a_small_id() {
        let mut s = section();
        let p = DefaultBlockProperties;
        s.set_block_id(0, 0, 0, 300, &p);
        assert_eq!(s.get_block_id(0, 0, 0), 300);
        // Now store a small id; the stale high nibble must be cleared.
        s.set_block_id(0, 0, 0, 5, &p);
        assert_eq!(s.get_block_id(0, 0, 0), 5, "stale MSB would give 261");
    }

    #[test]
    fn ref_count_tracks_non_air_blocks() {
        let mut s = section();
        let p = DefaultBlockProperties;
        assert!(s.is_empty());
        s.set_block_id(0, 0, 0, 1, &p);
        assert_eq!(s.block_ref_count(), 1);
        assert!(!s.is_empty());
        s.set_block_id(1, 0, 0, 2, &p);
        assert_eq!(s.block_ref_count(), 2);
        // Overwriting a non-air block does not change the count.
        s.set_block_id(1, 0, 0, 3, &p);
        assert_eq!(s.block_ref_count(), 2);
        // Setting to air decrements.
        s.set_block_id(0, 0, 0, 0, &p);
        assert_eq!(s.block_ref_count(), 1);
        s.set_block_id(1, 0, 0, 0, &p);
        assert_eq!(s.block_ref_count(), 0);
        assert!(s.is_empty());
    }

    #[test]
    fn ref_count_survives_id_changes_across_air_boundary() {
        let mut s = section();
        let p = DefaultBlockProperties;
        s.set_block_id(0, 0, 0, 1, &p);
        s.set_block_id(0, 0, 0, 0, &p);
        s.set_block_id(0, 0, 0, 1, &p);
        assert_eq!(s.block_ref_count(), 1);
    }

    #[test]
    fn tick_ref_count_follows_the_property() {
        struct Ticker;
        impl BlockProperties for Ticker {
            fn is_air(&self, id: u32) -> bool {
                id == 0
            }
            fn ticks_randomly(&self, id: u32) -> bool {
                id == 7
            }
        }
        let mut s = section();
        let p = Ticker;
        s.set_block_id(0, 0, 0, 7, &p);
        assert!(s.needs_random_tick());
        s.set_block_id(0, 0, 0, 8, &p);
        assert!(!s.needs_random_tick());
    }

    #[test]
    fn remove_invalid_blocks_recomputes_counts() {
        let mut s = section();
        let p = DefaultBlockProperties;
        s.set_block_id(0, 0, 0, 1, &p);
        s.set_block_id(1, 0, 0, 1, &p);
        // Corrupt the counts directly, then rescan.
        s.block_ref_count = 999;
        s.tick_ref_count = 999;
        s.remove_invalid_blocks(&p);
        assert_eq!(s.block_ref_count(), 2);
        assert_eq!(s.tick_ref_count, 0);
    }

    #[test]
    fn metadata_roundtrip() {
        let mut s = section();
        for v in 0..16u8 {
            s.set_metadata(3, 3, 3, v);
            assert_eq!(s.get_metadata(3, 3, 3), v);
        }
    }

    #[test]
    fn light_arrays_roundtrip() {
        let mut s = section();
        s.set_block_light(1, 2, 3, 9);
        assert_eq!(s.get_block_light(1, 2, 3), 9);
        s.set_sky_light(1, 2, 3, 15);
        assert_eq!(s.get_sky_light(1, 2, 3), Some(15));
    }

    #[test]
    fn nether_section_has_no_skylight() {
        let s = ExtendedBlockStorage::new(0, false);
        assert!(!s.has_sky_light());
        assert_eq!(s.get_sky_light(0, 0, 0), None);
        let mut s = s;
        // Setting must be a silent no-op, not a panic.
        s.set_sky_light(0, 0, 0, 15);
        assert_eq!(s.get_sky_light(0, 0, 0), None);
    }

    #[test]
    fn y_location_matches_base() {
        let s = ExtendedBlockStorage::new(64, true);
        assert_eq!(s.y_location(), 64);
    }

    #[test]
    fn clear_msb_drops_the_array() {
        let mut s = section();
        let p = DefaultBlockProperties;
        s.set_block_id(0, 0, 0, 300, &p);
        assert!(s.block_msb_array().is_some());
        s.clear_msb_array();
        assert!(s.block_msb_array().is_none());
        assert_eq!(s.get_block_id(0, 0, 0), 44); // low byte only
    }

    #[test]
    fn all_4096_slots_are_addressable() {
        let mut s = section();
        let p = DefaultBlockProperties;
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    s.set_block_id(x, y, z, (x + y * 16 + z * 256) as u32 % 4096, &p);
                }
            }
        }
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let expected = (x + y * 16 + z * 256) as u32 % 4096;
                    assert_eq!(s.get_block_id(x, y, z), expected, "at {x},{y},{z}");
                }
            }
        }
    }
}
