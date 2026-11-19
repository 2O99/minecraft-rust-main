//! Port of `net.minecraft.world.chunk.NibbleArray`.
//!
//! A packed array of 4-bit values. Used for block metadata, block light,
//! skylight, and the high bits of extended block ids.
//!
//! # Index layout
//!
//! The index is `y << (depth_bits + 4) | z << depth_bits | x`, with
//! `depth_bits = 4` for 16×16×16 sections — i.e. `y << 8 | z << 4 | x`.
//! Two consecutive indices share one byte, low nibble first.

/// A packed array of 4-bit values.
///
/// Ported from `net.minecraft.world.chunk.NibbleArray`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NibbleArray {
    data: Vec<u8>,
    depth_bits: u32,
    depth_bits_plus_four: u32,
}

impl NibbleArray {
    /// Allocate a zeroed array covering `size` logical entries (i.e. `size/2` bytes).
    pub fn new(size: usize, depth_bits: u32) -> Self {
        Self {
            data: vec![0u8; size >> 1],
            depth_bits,
            depth_bits_plus_four: depth_bits + 4,
        }
    }

    /// Wrap an existing byte buffer.
    pub fn from_bytes(data: Vec<u8>, depth_bits: u32) -> Self {
        Self {
            data,
            depth_bits,
            depth_bits_plus_four: depth_bits + 4,
        }
    }

    /// The number of logical (4-bit) entries.
    pub fn len(&self) -> usize {
        self.data.len() * 2
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }

    /// `NibbleArray.get`
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        let index = (y << self.depth_bits_plus_four) | (z << self.depth_bits) | x;
        let byte_index = index >> 1;
        let is_high = index & 1;
        if is_high == 0 {
            self.data[byte_index] & 0x0F
        } else {
            (self.data[byte_index] >> 4) & 0x0F
        }
    }

    /// `NibbleArray.set`
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, value: u8) {
        let index = (y << self.depth_bits_plus_four) | (z << self.depth_bits) | x;
        let byte_index = index >> 1;
        let is_high = index & 1;
        let value = value & 0x0F;
        if is_high == 0 {
            self.data[byte_index] = (self.data[byte_index] & 0xF0) | value;
        } else {
            self.data[byte_index] = (self.data[byte_index] & 0x0F) | (value << 4);
        }
    }

    /// Fill every entry with the same value.
    pub fn fill(&mut self, value: u8) {
        let v = value & 0x0F;
        self.data.fill(v | (v << 4));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_is_half_the_entry_count() {
        let a = NibbleArray::new(4096, 4);
        assert_eq!(a.data.len(), 2048);
        assert_eq!(a.len(), 4096);
    }

    #[test]
    fn set_and_get_roundtrip() {
        let mut a = NibbleArray::new(4096, 4);
        for v in 0..16u8 {
            a.set(3, 5, 7, v);
            assert_eq!(a.get(3, 5, 7), v);
        }
    }

    #[test]
    fn low_and_high_nibbles_are_independent() {
        let mut a = NibbleArray::new(4096, 4);
        a.set(0, 0, 0, 0xA); // even index → low nibble
        a.set(1, 0, 0, 0xB); // odd index  → high nibble
        assert_eq!(a.get(0, 0, 0), 0xA);
        assert_eq!(a.get(1, 0, 0), 0xB);
        assert_eq!(a.data[0], 0xBA);
    }

    #[test]
    fn values_are_masked_to_four_bits() {
        let mut a = NibbleArray::new(4096, 4);
        a.set(0, 0, 0, 0xFF);
        assert_eq!(a.get(0, 0, 0), 0xF);
    }

    #[test]
    fn index_layout_is_y_shl8_z_shl4_x() {
        // Verify against the documented layout for depth_bits = 4.
        let mut a = NibbleArray::new(4096, 4);
        // y=1,z=0,x=0 → index 256 → byte 128, low nibble.
        a.set(0, 1, 0, 1);
        assert_eq!(a.data[128], 0x01);
        // z=1,y=0,x=0 → index 16 → byte 8, low nibble.
        a.set(0, 0, 1, 2);
        assert_eq!(a.data[8], 0x02);
    }

    #[test]
    fn all_4096_positions_are_independent() {
        let mut a = NibbleArray::new(4096, 4);
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let v = ((x + y * 3 + z * 7) % 16) as u8;
                    a.set(x, y, z, v);
                }
            }
        }
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let expected = ((x + y * 3 + z * 7) % 16) as u8;
                    assert_eq!(a.get(x, y, z), expected, "at {x},{y},{z}");
                }
            }
        }
    }

    #[test]
    fn fill_sets_every_nibble() {
        let mut a = NibbleArray::new(4096, 4);
        a.fill(0xF);
        assert!(a.data.iter().all(|&b| b == 0xFF));
        assert_eq!(a.get(15, 15, 15), 0xF);
    }

    #[test]
    fn from_bytes_preserves_data() {
        let bytes = vec![0xABu8; 2048];
        let a = NibbleArray::from_bytes(bytes.clone(), 4);
        assert_eq!(a.as_bytes(), &bytes[..]);
        assert_eq!(a.get(0, 0, 0), 0xB); // low nibble of 0xAB
        assert_eq!(a.get(1, 0, 0), 0xA); // high nibble of 0xAB
    }

    #[test]
    fn into_bytes_roundtrip() {
        let mut a = NibbleArray::new(4096, 4);
        a.set(0, 0, 0, 5);
        let bytes = a.into_bytes();
        assert_eq!(bytes[0], 0x05);
    }
}
