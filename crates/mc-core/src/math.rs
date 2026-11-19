//! Port of `net.minecraft.util.MathHelper`.
//!
//! Fidelity notes:
//!
//! - `sin`/`cos` are table lookups with 65536 entries, matching vanilla's
//!   `SIN_TABLE`. Vanilla's values are observable: entity motion, projectile
//!   trajectories and bow aim all depend on them, so the table is generated
//!   with the exact same formula rather than delegating to `f32::sin`.
//! - `floor_*` deliberately differs from Rust's `as i32` cast for negative
//!   values. Vanilla does `(int)par0` then subtracts 1 when the value is below
//!   the truncated result. Using a cast alone would shift block placement and
//!   collision resolution by one block in negative coordinates.
//! - `sqrt_double` returns `f32`, not `f64`, exactly as vanilla does. That
//!   precision loss is part of vanilla movement.

use std::f32::consts::PI;
use std::sync::OnceLock;

/// De Bruijn B(2,5) lookup table, identical to vanilla's
/// `multiplyDeBruijnBitPosition`.
const DE_BRUIJN_BIT_POSITION: [i32; 32] = [
    0, 1, 28, 2, 29, 14, 24, 3, 30, 22, 20, 15, 25, 17, 4, 8, 31, 27, 13, 23, 21, 19, 16, 7, 26,
    12, 18, 6, 11, 5, 10, 9,
];

const SIN_TABLE_LEN: usize = 65536;
const SIN_TABLE_FAST_LEN: usize = 4096;

struct TrigTables {
    sin: Box<[f32; SIN_TABLE_LEN]>,
    sin_fast: Box<[f32; SIN_TABLE_FAST_LEN]>,
}

fn build_tables() -> TrigTables {
    let mut sin = Box::new([0.0f32; SIN_TABLE_LEN]);
    for (i, slot) in sin.iter_mut().enumerate() {
        // (float)Math.sin((double)i * Math.PI * 2.0D / 65536.0D)
        let angle = (i as f64) * std::f64::consts::PI * 2.0 / 65536.0;
        *slot = angle.sin() as f32;
    }

    let mut sin_fast = Box::new([0.0f32; SIN_TABLE_FAST_LEN]);
    for (i, slot) in sin_fast.iter_mut().enumerate() {
        // (float)Math.sin((((float)i + 0.5F) / 4096.0F * (PI * 2F)) as double)
        let angle = (((i as f32) + 0.5) / 4096.0 * (PI * 2.0)) as f64;
        *slot = angle.sin() as f32;
    }

    // Vanilla overwrites the four cardinal angles after building the table,
    // snapping each to sin(exact degrees→radians) rather than the table value.
    // Reproduced verbatim.
    for i in (0..360).step_by(90) {
        let idx = (((i as f32) * 11.377_778) as i32 & 4095) as usize;
        let radians = (i as f32) * 0.017_453_292;
        sin_fast[idx] = (radians as f64).sin() as f32;
    }

    TrigTables { sin, sin_fast }
}

static TABLES: OnceLock<TrigTables> = OnceLock::new();

#[inline]
fn tables() -> &'static TrigTables {
    TABLES.get_or_init(build_tables)
}

/// Vanilla `MathHelper.fastMath` toggle. When true, `sin`/`cos` use the
/// coarse 4096-entry table. Exposed so OptiFast-style settings can be honoured.
static FAST_MATH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ported from `net.minecraft.util.MathHelper`.
pub struct MathHelper;

impl MathHelper {
    pub const PI: f32 = PI;
    pub const PI2: f32 = PI * 2.0;
    pub const PI_D2: f32 = PI / 2.0;
    pub const DEG_TO_RAD: f32 = 0.017_453_292;

    /// Set the `fastMath` flag, mirroring vanilla's runtime toggle.
    pub fn set_fast_math(enabled: bool) {
        FAST_MATH.store(enabled, std::sync::atomic::Ordering::Relaxed);
    }

    #[inline]
    pub fn fast_math() -> bool {
        FAST_MATH.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// `MathHelper.sin` — table lookup, not `f32::sin`.
    #[inline]
    pub fn sin(angle: f32) -> f32 {
        let t = tables();
        if Self::fast_math() {
            t.sin_fast[((angle * 651.898_6) as i32 & 4095) as usize]
        } else {
            t.sin[((angle * 10430.378) as i32 & 65535) as usize]
        }
    }

    /// `MathHelper.cos` — `sin` with a quarter-turn offset.
    #[inline]
    pub fn cos(angle: f32) -> f32 {
        let t = tables();
        if Self::fast_math() {
            t.sin_fast[(((angle + PI / 2.0) * 651.898_6) as i32 & 4095) as usize]
        } else {
            t.sin[((angle * 10430.378 + 16384.0) as i32 & 65535) as usize]
        }
    }

    /// `MathHelper.sqrt_float`
    #[inline]
    pub fn sqrt_float(v: f32) -> f32 {
        (v as f64).sqrt() as f32
    }

    /// `MathHelper.sqrt_double` — note the `f32` return, as in vanilla.
    #[inline]
    pub fn sqrt_double(v: f64) -> f32 {
        v.sqrt() as f32
    }

    /// `MathHelper.floor_float`
    #[inline]
    pub fn floor_float(v: f32) -> i32 {
        let i = v as i32;
        if v < i as f32 { i - 1 } else { i }
    }

    /// `MathHelper.floor_double`
    #[inline]
    pub fn floor_double(v: f64) -> i32 {
        let i = v as i32;
        if v < i as f64 { i - 1 } else { i }
    }

    /// `MathHelper.floor_double_long`
    #[inline]
    pub fn floor_double_long(v: f64) -> i64 {
        let i = v as i64;
        if v < i as f64 { i - 1 } else { i }
    }

    /// `MathHelper.truncateDoubleToInt` — `(int)(v + 1024.0) - 1024`.
    #[inline]
    pub fn truncate_double_to_int(v: f64) -> i32 {
        (v + 1024.0) as i32 - 1024
    }

    /// `MathHelper.abs`
    #[inline]
    pub fn abs(v: f32) -> f32 {
        if v >= 0.0 { v } else { -v }
    }

    /// `MathHelper.abs_int`
    #[inline]
    pub fn abs_int(v: i32) -> i32 {
        if v >= 0 { v } else { -v }
    }

    /// `MathHelper.ceiling_float_int`
    #[inline]
    pub fn ceiling_float_int(v: f32) -> i32 {
        let i = v as i32;
        if v > i as f32 { i + 1 } else { i }
    }

    /// `MathHelper.ceiling_double_int`
    #[inline]
    pub fn ceiling_double_int(v: f64) -> i32 {
        let i = v as i32;
        if v > i as f64 { i + 1 } else { i }
    }

    /// `MathHelper.clamp_int`
    #[inline]
    pub fn clamp_int(v: i32, lo: i32, hi: i32) -> i32 {
        if v < lo {
            lo
        } else if v > hi {
            hi
        } else {
            v
        }
    }

    /// `MathHelper.clamp_float`
    #[inline]
    pub fn clamp_float(v: f32, lo: f32, hi: f32) -> f32 {
        if v < lo {
            lo
        } else if v > hi {
            hi
        } else {
            v
        }
    }

    /// `MathHelper.clamp_double`
    #[inline]
    pub fn clamp_double(v: f64, lo: f64, hi: f64) -> f64 {
        if v < lo {
            lo
        } else if v > hi {
            hi
        } else {
            v
        }
    }

    /// `MathHelper.abs_max`
    #[inline]
    pub fn abs_max(a: f64, b: f64) -> f64 {
        let a = a.abs();
        let b = b.abs();
        if a > b { a } else { b }
    }

    /// `MathHelper.bucketInt` — floor-division bucketing.
    #[inline]
    pub fn bucket_int(v: i32, size: i32) -> i32 {
        if v < 0 {
            -((-v - 1) / size) - 1
        } else {
            v / size
        }
    }

    /// `MathHelper.wrapAngleTo180_float`
    #[inline]
    pub fn wrap_angle_to_180_float(v: f32) -> f32 {
        let mut v = v % 360.0;
        if v >= 180.0 {
            v -= 360.0;
        }
        if v < -180.0 {
            v += 360.0;
        }
        v
    }

    /// `MathHelper.wrapAngleTo180_double`
    #[inline]
    pub fn wrap_angle_to_180_double(v: f64) -> f64 {
        let mut v = v % 360.0;
        if v >= 180.0 {
            v -= 360.0;
        }
        if v < -180.0 {
            v += 360.0;
        }
        v
    }

    /// `MathHelper.normalizeAngle`
    #[inline]
    pub fn normalize_angle(v: i32, modulus: i32) -> i32 {
        (v % modulus + modulus) % modulus
    }

    /// `MathHelper.average`
    pub fn average(values: &[i64]) -> f64 {
        if values.is_empty() {
            return 0.0;
        }
        let sum: i64 = values.iter().sum();
        sum as f64 / values.len() as f64
    }

    /// `MathHelper.roundUpToPowerOfTwo`
    #[inline]
    pub const fn round_up_to_power_of_two(v: i32) -> i32 {
        let mut v = v - 1;
        v |= v >> 1;
        v |= v >> 2;
        v |= v >> 4;
        v |= v >> 8;
        v |= v >> 16;
        v + 1
    }

    /// `MathHelper.isPowerOfTwo` (private in vanilla, exposed for chunk/texture sizing)
    #[inline]
    pub const fn is_power_of_two(v: i32) -> bool {
        v != 0 && (v & (v - 1)) == 0
    }

    /// `MathHelper.calculateLogBaseTwo` — floor of base-2 log.
    #[inline]
    pub fn calculate_log_base_two(v: i32) -> i32 {
        let normalized = if Self::is_power_of_two(v) {
            v
        } else {
            Self::round_up_to_power_of_two(v)
        };
        let idx = (((normalized as i64) * 125_613_361) >> 27) as i32 & 31;
        DE_BRUIJN_BIT_POSITION[idx as usize] - if Self::is_power_of_two(v) { 0 } else { 1 }
    }

    /// `MathHelper.func_154354_b` — round up to the next multiple, sign-aware.
    #[inline]
    pub fn round_up_to_multiple(v: i32, multiple: i32) -> i32 {
        if multiple == 0 {
            return 0;
        }
        let multiple = if v < 0 { -multiple } else { multiple };
        let rem = v % multiple;
        if rem == 0 { v } else { v + multiple - rem }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference values computed with the same formula Java uses, to pin the
    /// table generation independently of the implementation.
    fn java_sin(i: usize) -> f32 {
        ((i as f64) * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32
    }

    #[test]
    fn sin_table_matches_java_formula() {
        for i in [0usize, 1, 100, 4096, 16384, 32768, 49152, 65535] {
            assert_eq!(tables().sin[i], java_sin(i), "SIN_TABLE[{i}]");
        }
    }

    #[test]
    fn sin_zero_and_quadrants() {
        let e = 1e-5;
        assert!(MathHelper::sin(0.0).abs() < e);
        assert!((MathHelper::sin(PI / 2.0) - 1.0).abs() < e);
        assert!(MathHelper::sin(PI).abs() < e);
        assert!((MathHelper::sin(PI * 1.5) + 1.0).abs() < e);
    }

    #[test]
    fn cos_is_sin_shifted() {
        for a in [0.0f32, 0.5, 1.0, 2.0, 3.0, -1.0] {
            let d = (MathHelper::cos(a) - MathHelper::sin(a + PI / 2.0)).abs();
            assert!(d < 1e-4, "cos({a}) vs sin({a}+pi/2), diff={d}");
        }
    }

    #[test]
    fn sin_agrees_with_std_within_table_error() {
        // Table quantisation error is bounded by one table step.
        for a in [0.1f32, 0.7, 1.9, 4.2, 6.0, -2.5] {
            let d = (MathHelper::sin(a) - a.sin()).abs();
            assert!(
                d < 1e-3,
                "sin({a}) table={} std={}",
                MathHelper::sin(a),
                a.sin()
            );
        }
    }

    #[test]
    fn floor_differs_from_cast_on_negatives() {
        // The single most common source of off-by-one block bugs.
        assert_eq!(MathHelper::floor_double(-0.5), -1);
        assert_eq!((-0.5f64) as i32, 0);
        assert_eq!(MathHelper::floor_double(-1.0), -1);
        assert_eq!(MathHelper::floor_double(2.9), 2);
        assert_eq!(MathHelper::floor_double(3.0), 3);
        assert_eq!(MathHelper::floor_float(-0.1), -1);
        assert_eq!(MathHelper::floor_float(0.0), 0);
    }

    #[test]
    fn floor_double_long_matches_floor_double() {
        // Restricted to the i32 range: `floor_double` returns i32 and would
        // saturate beyond it, so comparing the two is only meaningful here.
        for v in [-3.7f64, -0.2, 0.0, 5.99, 1e9, -1e9] {
            assert_eq!(
                MathHelper::floor_double_long(v),
                MathHelper::floor_double(v) as i64
            );
        }
    }

    #[test]
    fn floor_double_long_handles_values_beyond_i32() {
        // The long variant exists precisely for this case.
        assert_eq!(MathHelper::floor_double_long(1e12), 1_000_000_000_000);
    }

    #[test]
    fn truncate_double_to_int_matches_vanilla() {
        assert_eq!(MathHelper::truncate_double_to_int(0.0), 0);
        assert_eq!(MathHelper::truncate_double_to_int(5.9), 5);
        // Note the surprising result: the +1024 offset shifts truncation, so
        // -5.9 truncates to -6, not -5. This is vanilla behaviour, not a bug.
        assert_eq!(MathHelper::truncate_double_to_int(-5.9), -6);
        assert_eq!(MathHelper::truncate_double_to_int(-6.0), -6);
    }

    #[test]
    fn sqrt_double_truncates_to_f32() {
        assert_eq!(MathHelper::sqrt_double(2.0), 2.0f64.sqrt() as f32);
        assert_eq!(MathHelper::sqrt_float(9.0), 3.0);
    }

    #[test]
    fn clamp_family() {
        assert_eq!(MathHelper::clamp_int(5, 0, 10), 5);
        assert_eq!(MathHelper::clamp_int(-1, 0, 10), 0);
        assert_eq!(MathHelper::clamp_int(11, 0, 10), 10);
        assert_eq!(MathHelper::clamp_float(1.5, 0.0, 1.0), 1.0);
        assert_eq!(MathHelper::clamp_double(-2.0, -1.0, 1.0), -1.0);
    }

    #[test]
    fn bucket_int_is_floor_division() {
        assert_eq!(MathHelper::bucket_int(0, 16), 0);
        assert_eq!(MathHelper::bucket_int(16, 16), 1);
        assert_eq!(MathHelper::bucket_int(15, 16), 0);
        // Critical for negative chunk coordinates.
        assert_eq!(MathHelper::bucket_int(-1, 16), -1);
        assert_eq!(MathHelper::bucket_int(-16, 16), -1);
        assert_eq!(MathHelper::bucket_int(-17, 16), -2);
    }

    #[test]
    fn bucket_int_matches_chunk_coords() {
        for x in -100i32..100 {
            assert_eq!(MathHelper::bucket_int(x, 16), x.div_euclid(16));
        }
    }

    #[test]
    fn wrap_angle_maps_into_range() {
        for a in [-720.0f32, -181.0, -180.0, 0.0, 180.0, 181.0, 720.0, 1000.0] {
            let w = MathHelper::wrap_angle_to_180_float(a);
            assert!((-180.0..180.0).contains(&w), "wrap({a}) = {w}");
        }
        assert_eq!(MathHelper::wrap_angle_to_180_float(0.0), 0.0);
        assert_eq!(MathHelper::wrap_angle_to_180_float(360.0), 0.0);
        assert_eq!(MathHelper::wrap_angle_to_180_double(190.0), -170.0);
    }

    #[test]
    fn power_of_two_helpers() {
        assert!(MathHelper::is_power_of_two(16));
        assert!(MathHelper::is_power_of_two(1));
        assert!(!MathHelper::is_power_of_two(0));
        assert!(!MathHelper::is_power_of_two(12));

        assert_eq!(MathHelper::round_up_to_power_of_two(16), 16);
        assert_eq!(MathHelper::round_up_to_power_of_two(17), 32);
        assert_eq!(MathHelper::round_up_to_power_of_two(1), 1);
    }

    #[test]
    fn log_base_two_is_highest_set_bit() {
        for (v, expected) in [
            (1, 0),
            (2, 1),
            (4, 2),
            (16, 4),
            (256, 8),
            (5, 2),
            (7, 2),
            (100, 6),
        ] {
            assert_eq!(MathHelper::calculate_log_base_two(v), expected, "log2({v})");
        }
    }

    #[test]
    fn abs_max_picks_largest_magnitude() {
        assert_eq!(MathHelper::abs_max(-7.0, 3.0), 7.0);
        assert_eq!(MathHelper::abs_max(2.0, -5.0), 5.0);
    }

    #[test]
    fn round_up_to_multiple_is_sign_aware() {
        assert_eq!(MathHelper::round_up_to_multiple(0, 5), 0);
        assert_eq!(MathHelper::round_up_to_multiple(7, 5), 10);
        assert_eq!(MathHelper::round_up_to_multiple(10, 5), 10);
        assert_eq!(MathHelper::round_up_to_multiple(-7, 5), -10);
    }

    #[test]
    fn average_of_slice() {
        assert_eq!(MathHelper::average(&[1, 2, 3, 4]), 2.5);
        assert_eq!(MathHelper::average(&[]), 0.0);
    }

    #[test]
    fn normalize_angle_is_always_non_negative() {
        for v in [-7i32, -1, 0, 1, 7] {
            let n = MathHelper::normalize_angle(v, 4);
            assert!((0..4).contains(&n), "normalize({v}) = {n}");
        }
    }

    #[test]
    fn fast_math_toggle_changes_path() {
        MathHelper::set_fast_math(false);
        let precise = MathHelper::sin(1.0);
        MathHelper::set_fast_math(true);
        let fast = MathHelper::sin(1.0);
        MathHelper::set_fast_math(false);
        assert!((precise - fast).abs() > 0.0, "the two tables should differ");
    }
}
