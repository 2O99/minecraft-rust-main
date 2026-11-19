//! Port of `net.minecraft.util.Vec3`.
//!
//! Vanilla `Vec3` uses `double` components and a thread-local pool
//! (`Vec3Pool`). The pool exists purely to reduce GC pressure; in Rust a
//! plain value type has no such cost, so it is deliberately **not** ported.
//! What *is* preserved is the exact arithmetic and rotation semantics.

use std::ops::{Add, Mul, Sub};

/// Epsilon used by `getIntermediateWith*Value` to reject rays that are
/// near-parallel to the axis being solved for.
///
/// Vanilla uses `1.0000000116860974E-7`, which is the f64 nearest to the
/// float 1e-7. Using a literal `1e-7` instead would change ray/box
/// intersection results for near-degenerate rays.
pub const INTERMEDIATE_EPSILON: f64 = 1.000_000_011_686_097_4e-7;

/// A 3-component double-precision vector.
///
/// Ported from `net.minecraft.util.Vec3`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// `Vec3.createVectorHelper`
    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// `Vec3.squareDistanceTo`
    #[inline]
    pub fn square_distance_to(&self, other: Vec3) -> f64 {
        let dx = other.x - self.x;
        let dy = other.y - self.y;
        let dz = other.z - self.z;
        dx * dx + dy * dy + dz * dz
    }

    /// `Vec3.distanceTo`
    #[inline]
    pub fn distance_to(&self, other: Vec3) -> f64 {
        self.square_distance_to(other).sqrt()
    }

    /// `Vec3.lengthVector`
    #[inline]
    pub fn length(&self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }

    /// `Vec3.normalize` — returns a unit vector.
    ///
    /// Vanilla returns `Vec3Pool` zero-vector when length < 1e-4 to avoid
    /// NaN; that guard is preserved because it changes behaviour for
    /// degenerate inputs.
    #[inline]
    pub fn normalize(&self) -> Vec3 {
        let len = self.length();
        if len < 1.0e-4 {
            Vec3::ZERO
        } else {
            Vec3::new(self.x / len, self.y / len, self.z / len)
        }
    }

    /// `Vec3.dotProduct`
    #[inline]
    pub fn dot(&self, other: Vec3) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    /// `Vec3.crossProduct`
    #[inline]
    pub fn cross(&self, other: Vec3) -> Vec3 {
        Vec3::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// `Vec3.addVector`
    #[inline]
    pub fn add_vector(&self, x: f64, y: f64, z: f64) -> Vec3 {
        Vec3::new(self.x + x, self.y + y, self.z + z)
    }

    /// `Vec3.subtract`
    #[inline]
    pub fn subtract(&self, other: Vec3) -> Vec3 {
        Vec3::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }

    /// `Vec3.getIntermediateWithXValue` — point where the segment
    /// `self..other` crosses the plane `x = x`.
    ///
    /// Vanilla divides by zero here (producing ±Inf) rather than guarding;
    /// IEEE-754 division reproduces that exactly, so no special case is added.
    #[inline]
    pub fn intermediate_with_x(&self, other: Vec3, x: f64) -> Option<Vec3> {
        let dx = other.x - self.x;
        if dx * dx < INTERMEDIATE_EPSILON {
            return None;
        }
        let t = (x - self.x) / dx;
        if t < 0.0 || t > 1.0 {
            None
        } else {
            Some(self.lerp(other, t))
        }
    }

    /// `Vec3.getIntermediateWithYValue`
    #[inline]
    pub fn intermediate_with_y(&self, other: Vec3, y: f64) -> Option<Vec3> {
        let dy = other.y - self.y;
        if dy * dy < INTERMEDIATE_EPSILON {
            return None;
        }
        let t = (y - self.y) / dy;
        if t < 0.0 || t > 1.0 {
            None
        } else {
            Some(self.lerp(other, t))
        }
    }

    /// `Vec3.getIntermediateWithZValue`
    #[inline]
    pub fn intermediate_with_z(&self, other: Vec3, z: f64) -> Option<Vec3> {
        let dz = other.z - self.z;
        if dz * dz < INTERMEDIATE_EPSILON {
            return None;
        }
        let t = (z - self.z) / dz;
        if t < 0.0 || t > 1.0 {
            None
        } else {
            Some(self.lerp(other, t))
        }
    }

    #[inline]
    fn lerp(&self, other: Vec3, t: f64) -> Vec3 {
        Vec3::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
            self.z + (other.z - self.z) * t,
        )
    }

    /// `Vec3.rotateAroundX`
    #[inline]
    pub fn rotate_around_x(&self, angle: f32) -> Vec3 {
        use crate::math::MathHelper;
        let (s, c) = (MathHelper::sin(angle), MathHelper::cos(angle));
        let (sy, cy) = (self.y * s as f64, self.y * c as f64);
        let (sz, cz) = (self.z * s as f64, self.z * c as f64);
        Vec3::new(self.x, cy + sz, cz - sy)
    }

    /// `Vec3.rotateAroundY`
    #[inline]
    pub fn rotate_around_y(&self, angle: f32) -> Vec3 {
        use crate::math::MathHelper;
        let (s, c) = (MathHelper::sin(angle), MathHelper::cos(angle));
        let (sx, cx) = (self.x * s as f64, self.x * c as f64);
        let (sz, cz) = (self.z * s as f64, self.z * c as f64);
        Vec3::new(cx + sz, self.y, cz - sx)
    }

    /// `Vec3.rotateAroundZ`
    #[inline]
    pub fn rotate_around_z(&self, angle: f32) -> Vec3 {
        use crate::math::MathHelper;
        let (s, c) = (MathHelper::sin(angle), MathHelper::cos(angle));
        let (sx, cx) = (self.x * s as f64, self.x * c as f64);
        let (sy, cy) = (self.y * s as f64, self.y * c as f64);
        Vec3::new(cx - sy, sx + cy, self.z)
    }

    /// `Vec3.flat` — drop the vertical component. Used by vanilla for
    /// horizontal-only reach/distance checks.
    #[inline]
    pub fn flat(self) -> Vec3 {
        Vec3::new(self.x, 0.0, self.z)
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    #[inline]
    fn add(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    #[inline]
    fn sub(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;
    #[inline]
    fn mul(self, rhs: f64) -> Vec3 {
        Vec3::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_and_normalize() {
        let v = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(v.length(), 5.0);
        let n = v.normalize();
        assert!((n.length() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn degenerate_normalize_returns_zero() {
        // Vanilla guards length < 1e-4 to avoid NaN.
        assert_eq!(Vec3::new(0.0, 1e-8, 0.0).normalize(), Vec3::ZERO);
    }

    #[test]
    fn distance_is_symmetric() {
        let a = Vec3::new(1.0, 2.0, 3.0);
        let b = Vec3::new(-4.0, 6.0, 0.5);
        assert!((a.distance_to(b) - b.distance_to(a)).abs() < 1e-12);
    }

    #[test]
    fn cross_product_orthogonal_to_both() {
        let a = Vec3::new(1.0, 0.0, 0.0);
        let b = Vec3::new(0.0, 1.0, 0.0);
        let c = a.cross(b);
        assert_eq!(c, Vec3::new(0.0, 0.0, 1.0));
        assert!(a.dot(c).abs() < 1e-12);
        assert!(b.dot(c).abs() < 1e-12);
    }

    #[test]
    fn cross_product_is_anticommutative() {
        let a = Vec3::new(1.5, -2.25, 3.75);
        let b = Vec3::new(-0.5, 4.0, 1.25);
        assert_eq!(a.cross(b), b.cross(a) * -1.0);
    }

    #[test]
    fn intermediate_with_x_on_unit_ray() {
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(2.0, 2.0, 2.0);
        let p = a.intermediate_with_x(b, 1.0).unwrap();
        assert!((p.y - 1.0).abs() < 1e-12);
        assert!((p.z - 1.0).abs() < 1e-12);
    }

    #[test]
    fn intermediate_outside_segment_is_none() {
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(1.0, 1.0, 1.0);
        assert!(a.intermediate_with_x(b, 5.0).is_none());
        assert!(a.intermediate_with_y(b, -1.0).is_none());
    }

    #[test]
    fn intermediate_parallel_axis_is_none() {
        // Ray lies in the plane y = 1, so crossing y = 5 never happens.
        let a = Vec3::new(0.0, 1.0, 0.0);
        let b = Vec3::new(5.0, 1.0, 0.0);
        assert!(a.intermediate_with_y(b, 5.0).is_none());
    }

    #[test]
    fn rotate_around_y_preserves_length_and_y() {
        use std::f64::consts::FRAC_PI_2;
        let v = Vec3::new(1.0, 7.0, 0.0);
        let r = v.rotate_around_y(FRAC_PI_2 as f32);
        assert!((r.length() - v.length()).abs() < 1e-5);
        assert!((r.y - 7.0).abs() < 1e-9);
    }

    #[test]
    fn rotate_around_x_maps_y_to_z() {
        use std::f64::consts::FRAC_PI_2;
        let v = Vec3::new(0.0, 1.0, 0.0);
        let r = v.rotate_around_x(FRAC_PI_2 as f32);
        // Vanilla rotateAroundX: y' = y*cos + z*sin, z' = z*cos - y*sin
        assert!((r.y - 0.0).abs() < 1e-6);
        assert!((r.z + 1.0).abs() < 1e-6);
    }
}
