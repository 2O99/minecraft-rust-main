//! Bit-exact port of `java.util.Random`.
//!
//! World generation, biome noise and almost every gameplay roll in vanilla
//! seed a `java.util.Random`; reproducing its 48-bit LCG exactly is what makes
//! a seed produce the same world as the original.

const MULTIPLIER: i64 = 0x5DEE_CE66D;
const ADDEND: i64 = 0xB;
const MASK: i64 = (1 << 48) - 1;

/// `java.util.Random`.
#[derive(Debug, Clone)]
pub struct JavaRandom {
    seed: i64,
    next_gaussian: Option<f64>,
}

impl JavaRandom {
    /// `new Random(seed)`.
    pub fn new(seed: i64) -> Self {
        Self {
            seed: (seed ^ MULTIPLIER) & MASK,
            next_gaussian: None,
        }
    }

    /// The scrambled 48-bit state (`Random.seed`), for tracing.
    pub fn state(&self) -> i64 {
        self.seed
    }

    /// `setSeed(seed)`; also clears the cached Gaussian, as Java does.
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = (seed ^ MULTIPLIER) & MASK;
        self.next_gaussian = None;
    }

    /// `next(bits)`.
    pub fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND)) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// `nextInt()`.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    /// `nextInt(bound)`. Panics when `bound <= 0`, like Java's
    /// `IllegalArgumentException`.
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        // `(bound & -bound) == bound`: a power of two (bound is positive).
        if (bound as u32).is_power_of_two() {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }

    /// `nextLong()`.
    pub fn next_long(&mut self) -> i64 {
        ((self.next(32) as i64) << 32).wrapping_add(self.next(32) as i64)
    }

    /// `nextBoolean()`.
    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    /// `nextFloat()`.
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }

    /// `nextDouble()`.
    pub fn next_double(&mut self) -> f64 {
        (((self.next(26) as i64) << 27) + self.next(27) as i64) as f64 * (1.0 / (1i64 << 53) as f64)
    }

    /// `nextGaussian()` (polar method, with Java's cached second value).
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.next_gaussian.take() {
            return g;
        }
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                // Java uses StrictMath; for these inputs `ln`/`sqrt` agree.
                let m = (-2.0 * s.ln() / s).sqrt();
                self.next_gaussian = Some(v2 * m);
                return v1 * m;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference values produced by OpenJDK's java.util.Random.
    #[test]
    fn next_int_matches_java() {
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_int(), -1155484576);
        assert_eq!(r.next_int(), -723955400);
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int_bounded(10), 0);
        assert_eq!(r.next_int_bounded(10), 3);
        assert_eq!(r.next_int_bounded(256), 174);
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_int_bounded(7), 5, "non-power-of-two path");
        assert_eq!(r.next_int_bounded(1000), 948);
        assert_eq!(r.next_int_bounded(3), 1);
    }

    #[test]
    fn next_long_and_double_match_java() {
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_long(), -4962768465676381896);
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_double(), 0.730967787376657);
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_float(), 0.73096776);
        let mut r = JavaRandom::new(0);
        assert!(r.next_boolean());
    }

    #[test]
    fn gaussian_matches_java() {
        let mut r = JavaRandom::new(0);
        assert!((r.next_gaussian() - 0.8025330637390305).abs() < 1e-15);
        assert!((r.next_gaussian() - -0.9015460884175122).abs() < 1e-15);
    }

    #[test]
    fn set_seed_resets_state() {
        let mut a = JavaRandom::new(7);
        a.next_int();
        a.set_seed(7);
        let mut b = JavaRandom::new(7);
        assert_eq!(a.next_long(), b.next_long());
    }
}
