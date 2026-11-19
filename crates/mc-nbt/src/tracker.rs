//! Port of `net.minecraft.nbt.NBTSizeTracker`.
//!
//! Guards against malicious or corrupt NBT payloads that would otherwise
//! cause enormous allocations.

use crate::error::{NbtError, NbtResult};

/// Tracks the approximate in-memory size of NBT being read.
///
/// Vanilla accumulates `bits / 8` and compares against the configured budget.
/// The bookkeeping is byte-oriented rather than exact, and that is what makes
/// the limit stable across JVM versions — so it is preserved as-is.
#[derive(Debug, Clone)]
pub struct NbtSizeTracker {
    max: u64,
    current: u64,
}

impl NbtSizeTracker {
    /// Create a tracker with an explicit budget in bytes.
    pub fn new(max: u64) -> Self {
        Self { max, current: 0 }
    }

    /// Vanilla's `NBTSizeTracker.field_152451_a` — a tracker that never trips.
    pub fn unlimited() -> Self {
        Self {
            max: u64::MAX,
            current: 0,
        }
    }

    /// The budget used for network-borne NBT: 2 MiB.
    ///
    /// From `PacketBuffer.readNBTTagCompoundFromBuffer`, which constructs
    /// `new NBTSizeTracker(2097152L)`.
    pub fn network() -> Self {
        Self::new(2_097_152)
    }

    /// `NBTSizeTracker.func_152450_a` — charge `bits / 8` bytes.
    ///
    /// Uses saturating addition: a hostile payload can request charges that
    /// would overflow `u64`, and wrapping would let the total fall back below
    /// the budget and bypass the limit entirely.
    pub fn track(&mut self, bits: u64) -> NbtResult<()> {
        self.current = self.current.saturating_add(bits / 8);
        if self.current > self.max {
            Err(NbtError::TooLarge {
                tried: self.current,
                max: self.max,
            })
        } else {
            Ok(())
        }
    }

    pub fn current(&self) -> u64 {
        self.current
    }

    pub fn max(&self) -> u64 {
        self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlimited_never_trips() {
        let mut t = NbtSizeTracker::unlimited();
        for _ in 0..10_000 {
            t.track(u64::MAX / 1000).unwrap();
        }
    }

    #[test]
    fn saturating_add_prevents_overflow_bypass() {
        // A payload charging u64::MAX twice must still trip a bounded tracker
        // rather than wrapping past the budget.
        let mut t = NbtSizeTracker::new(1000);
        t.track(8 * 500).unwrap();
        assert!(t.track(u64::MAX).is_err());
        assert!(t.track(u64::MAX).is_err());
        assert!(t.current() > 1000, "must stay over budget, not wrap around");
    }

    #[test]
    fn budget_is_enforced_after_accumulating() {
        let mut t = NbtSizeTracker::new(10);
        t.track(80).unwrap(); // 10 bytes
        assert_eq!(t.current(), 10);
        assert!(t.track(16).is_err()); // would exceed
    }

    #[test]
    fn network_budget_is_two_mebibytes() {
        assert_eq!(NbtSizeTracker::network().max(), 2_097_152);
    }

    #[test]
    fn sub_byte_charges_round_down() {
        let mut t = NbtSizeTracker::new(100);
        t.track(7).unwrap(); // 7/8 = 0 bytes
        assert_eq!(t.current(), 0);
    }
}
