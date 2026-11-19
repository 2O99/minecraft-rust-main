//! Port of `net.minecraft.util.AxisAlignedBB`.

use mc_core::vec::Vec3;

/// An axis-aligned bounding box.
///
/// Ported from `net.minecraft.util.AxisAlignedBB`.
///
/// Note the vanilla semantics: all `intersectsWith` / `isVecInside` tests are
/// **strict** (`>` and `<`), so boxes that merely touch do not intersect, and a
/// point exactly on a face is not "inside".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxisAlignedBB {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

impl AxisAlignedBB {
    /// `AxisAlignedBB.getBoundingBox`
    #[inline]
    pub const fn new(
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
    ) -> Self {
        Self {
            min_x,
            min_y,
            min_z,
            max_x,
            max_y,
            max_z,
        }
    }

    /// Build a box from a centre point and half-extents.
    ///
    /// This is the standard entity box constructor: vanilla builds entity boxes
    /// as `pos ± width/2`, `pos + height`.
    #[inline]
    pub fn from_position_and_size(x: f64, y: f64, z: f64, width: f64, height: f64) -> Self {
        let half = width / 2.0;
        Self::new(x - half, y, z - half, x + half, y + height, z + half)
    }

    /// `AxisAlignedBB.setBounds`
    #[inline]
    pub fn set_bounds(
        &mut self,
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
    ) -> &mut Self {
        self.min_x = min_x;
        self.min_y = min_y;
        self.min_z = min_z;
        self.max_x = max_x;
        self.max_y = max_y;
        self.max_z = max_z;
        self
    }

    /// `AxisAlignedBB.setBB`
    #[inline]
    pub fn set_bb(&mut self, other: &AxisAlignedBB) {
        *self = *other;
    }

    /// `AxisAlignedBB.addCoord` — extend the box in the direction of motion.
    ///
    /// Unlike [`Self::expand`], a zero component leaves that axis untouched,
    /// and a positive component only moves the max.
    #[inline]
    pub fn add_coord(&self, x: f64, y: f64, z: f64) -> AxisAlignedBB {
        let (mut min_x, mut min_y, mut min_z) = (self.min_x, self.min_y, self.min_z);
        let (mut max_x, mut max_y, mut max_z) = (self.max_x, self.max_y, self.max_z);

        if x < 0.0 {
            min_x += x;
        }
        if x > 0.0 {
            max_x += x;
        }
        if y < 0.0 {
            min_y += y;
        }
        if y > 0.0 {
            max_y += y;
        }
        if z < 0.0 {
            min_z += z;
        }
        if z > 0.0 {
            max_z += z;
        }

        AxisAlignedBB::new(min_x, min_y, min_z, max_x, max_y, max_z)
    }

    /// `AxisAlignedBB.expand`
    #[inline]
    pub fn expand(&self, x: f64, y: f64, z: f64) -> AxisAlignedBB {
        AxisAlignedBB::new(
            self.min_x - x,
            self.min_y - y,
            self.min_z - z,
            self.max_x + x,
            self.max_y + y,
            self.max_z + z,
        )
    }

    /// `AxisAlignedBB.contract`
    #[inline]
    pub fn contract(&self, x: f64, y: f64, z: f64) -> AxisAlignedBB {
        AxisAlignedBB::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x - x,
            self.max_y - y,
            self.max_z - z,
        )
    }

    /// `AxisAlignedBB.func_111270_a` — union of two boxes.
    #[inline]
    pub fn union(&self, other: &AxisAlignedBB) -> AxisAlignedBB {
        AxisAlignedBB::new(
            self.min_x.min(other.min_x),
            self.min_y.min(other.min_y),
            self.min_z.min(other.min_z),
            self.max_x.max(other.max_x),
            self.max_y.max(other.max_y),
            self.max_z.max(other.max_z),
        )
    }

    /// `AxisAlignedBB.getOffsetBoundingBox`
    #[inline]
    pub fn offset_box(&self, x: f64, y: f64, z: f64) -> AxisAlignedBB {
        AxisAlignedBB::new(
            self.min_x + x,
            self.min_y + y,
            self.min_z + z,
            self.max_x + x,
            self.max_y + y,
            self.max_z + z,
        )
    }

    /// `AxisAlignedBB.offset` — in-place translation.
    #[inline]
    pub fn offset(&mut self, x: f64, y: f64, z: f64) -> &mut Self {
        self.min_x += x;
        self.min_y += y;
        self.min_z += z;
        self.max_x += x;
        self.max_y += y;
        self.max_z += z;
        self
    }

    /// `AxisAlignedBB.copy`
    #[inline]
    pub fn copy(&self) -> AxisAlignedBB {
        *self
    }

    /// `AxisAlignedBB.intersectsWith` — strict overlap test.
    #[inline]
    pub fn intersects_with(&self, other: &AxisAlignedBB) -> bool {
        other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_y > self.min_y
            && other.min_y < self.max_y
            && other.max_z > self.min_z
            && other.min_z < self.max_z
    }

    /// `AxisAlignedBB.isVecInside` — strict containment test.
    #[inline]
    pub fn is_vec_inside(&self, v: Vec3) -> bool {
        v.x > self.min_x
            && v.x < self.max_x
            && v.y > self.min_y
            && v.y < self.max_y
            && v.z > self.min_z
            && v.z < self.max_z
    }

    /// `AxisAlignedBB.getAverageEdgeLength`
    #[inline]
    pub fn average_edge_length(&self) -> f64 {
        ((self.max_x - self.min_x) + (self.max_y - self.min_y) + (self.max_z - self.min_z)) / 3.0
    }

    /// Centre of the box.
    #[inline]
    pub fn center(&self) -> Vec3 {
        Vec3::new(
            (self.min_x + self.max_x) / 2.0,
            (self.min_y + self.max_y) / 2.0,
            (self.min_z + self.max_z) / 2.0,
        )
    }

    /// `AxisAlignedBB.calculateXOffset`
    ///
    /// `self` is the *obstacle*; `other` is the moving box. Returns the
    /// possibly-reduced X displacement.
    #[inline]
    pub fn calculate_x_offset(&self, other: &AxisAlignedBB, mut offset: f64) -> f64 {
        if other.max_y > self.min_y
            && other.min_y < self.max_y
            && other.max_z > self.min_z
            && other.min_z < self.max_z
        {
            if offset > 0.0 && other.max_x <= self.min_x {
                let d = self.min_x - other.max_x;
                if d < offset {
                    offset = d;
                }
            }
            if offset < 0.0 && other.min_x >= self.max_x {
                let d = self.max_x - other.min_x;
                if d > offset {
                    offset = d;
                }
            }
        }
        offset
    }

    /// `AxisAlignedBB.calculateYOffset`
    #[inline]
    pub fn calculate_y_offset(&self, other: &AxisAlignedBB, mut offset: f64) -> f64 {
        if other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_z > self.min_z
            && other.min_z < self.max_z
        {
            if offset > 0.0 && other.max_y <= self.min_y {
                let d = self.min_y - other.max_y;
                if d < offset {
                    offset = d;
                }
            }
            if offset < 0.0 && other.min_y >= self.max_y {
                let d = self.max_y - other.min_y;
                if d > offset {
                    offset = d;
                }
            }
        }
        offset
    }

    /// `AxisAlignedBB.calculateZOffset`
    #[inline]
    pub fn calculate_z_offset(&self, other: &AxisAlignedBB, mut offset: f64) -> f64 {
        if other.max_x > self.min_x
            && other.min_x < self.max_x
            && other.max_y > self.min_y
            && other.min_y < self.max_y
        {
            if offset > 0.0 && other.max_z <= self.min_z {
                let d = self.min_z - other.max_z;
                if d < offset {
                    offset = d;
                }
            }
            if offset < 0.0 && other.min_z >= self.max_z {
                let d = self.max_z - other.min_z;
                if d > offset {
                    offset = d;
                }
            }
        }
        offset
    }

    /// `AxisAlignedBB.calculateIntercept` — ray/box intersection.
    ///
    /// Returns the hit point and the index of the face hit, using vanilla's
    /// numbering: `0 = -Y, 1 = +Y, 2 = -Z, 3 = +Z, 4 = -X, 5 = +X`.
    pub fn calculate_intercept(&self, start: Vec3, end: Vec3) -> Option<(Vec3, u8)> {
        // Face candidates, in vanilla's evaluation order.
        let candidates: [(Option<Vec3>, u8); 6] = [
            (start.intermediate_with_x(end, self.min_x), 4),
            (start.intermediate_with_x(end, self.max_x), 5),
            (start.intermediate_with_y(end, self.min_y), 0),
            (start.intermediate_with_y(end, self.max_y), 1),
            (start.intermediate_with_z(end, self.min_z), 2),
            (start.intermediate_with_z(end, self.max_z), 3),
        ];

        // The two axes that must lie within the box for each candidate.
        let in_range: [fn(&AxisAlignedBB, Vec3) -> bool; 6] = [
            |b, v| b.is_vec_in_yz(v), // ±X faces
            |b, v| b.is_vec_in_yz(v),
            |b, v| b.is_vec_in_xz(v), // ±Y faces
            |b, v| b.is_vec_in_xz(v),
            |b, v| b.is_vec_in_xy(v), // ±Z faces
            |b, v| b.is_vec_in_xy(v),
        ];

        let mut best: Option<(Vec3, u8)> = None;
        for ((point, face), range_check) in candidates.iter().zip(in_range.iter()) {
            let Some(point) = *point else { continue };
            if !range_check(self, point) {
                continue;
            }
            if best.is_none()
                || start.square_distance_to(point) < start.square_distance_to(best.unwrap().0)
            {
                best = Some((point, *face));
            }
        }
        best
    }

    #[inline]
    fn is_vec_in_yz(&self, v: Vec3) -> bool {
        v.y >= self.min_y && v.y <= self.max_y && v.z >= self.min_z && v.z <= self.max_z
    }

    #[inline]
    fn is_vec_in_xz(&self, v: Vec3) -> bool {
        v.x >= self.min_x && v.x <= self.max_x && v.z >= self.min_z && v.z <= self.max_z
    }

    #[inline]
    fn is_vec_in_xy(&self, v: Vec3) -> bool {
        v.x >= self.min_x && v.x <= self.max_x && v.y >= self.min_y && v.y <= self.max_y
    }
}

impl std::fmt::Display for AxisAlignedBB {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "box[{}, {}, {} -> {}, {}, {}]",
            self.min_x, self.min_y, self.min_z, self.max_x, self.max_y, self.max_z
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNIT: AxisAlignedBB = AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);

    #[test]
    fn from_position_and_size_centres_on_xz() {
        let b = AxisAlignedBB::from_position_and_size(0.0, 5.0, 0.0, 0.6, 1.8);
        assert_eq!(b.min_x, -0.3);
        assert_eq!(b.max_x, 0.3);
        assert_eq!(b.min_y, 5.0);
        assert_eq!(b.max_y, 6.8);
        assert_eq!(b.min_z, -0.3);
        assert_eq!(b.max_z, 0.3);
    }

    #[test]
    fn intersection_is_strict() {
        // Touching boxes do NOT intersect in vanilla.
        let a = AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        let touching = AxisAlignedBB::new(1.0, 0.0, 0.0, 2.0, 1.0, 1.0);
        assert!(!a.intersects_with(&touching));

        let overlapping = AxisAlignedBB::new(0.5, 0.5, 0.5, 1.5, 1.5, 1.5);
        assert!(a.intersects_with(&overlapping));
    }

    #[test]
    fn intersection_is_symmetric() {
        let a = AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        let b = AxisAlignedBB::new(0.5, 0.5, 0.5, 1.5, 1.5, 1.5);
        assert_eq!(a.intersects_with(&b), b.intersects_with(&a));
    }

    #[test]
    fn separated_on_one_axis_does_not_intersect() {
        let a = AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        assert!(!a.intersects_with(&AxisAlignedBB::new(0.0, 5.0, 0.0, 1.0, 6.0, 1.0)));
        assert!(!a.intersects_with(&AxisAlignedBB::new(0.0, 0.0, 5.0, 1.0, 1.0, 6.0)));
    }

    #[test]
    fn is_vec_inside_is_strict() {
        assert!(UNIT.is_vec_inside(Vec3::new(0.5, 0.5, 0.5)));
        // Exactly on a face is NOT inside.
        assert!(!UNIT.is_vec_inside(Vec3::new(0.0, 0.5, 0.5)));
        assert!(!UNIT.is_vec_inside(Vec3::new(1.0, 0.5, 0.5)));
    }

    #[test]
    fn add_coord_extends_only_in_direction_of_motion() {
        // Positive X moves only max_x.
        let b = UNIT.add_coord(0.5, 0.0, 0.0);
        assert_eq!(b.min_x, 0.0);
        assert_eq!(b.max_x, 1.5);

        // Negative X moves only min_x.
        let b = UNIT.add_coord(-0.5, 0.0, 0.0);
        assert_eq!(b.min_x, -0.5);
        assert_eq!(b.max_x, 1.0);

        // Zero leaves the axis untouched — this is why addCoord != expand.
        let b = UNIT.add_coord(0.0, 0.0, 0.0);
        assert_eq!(b, UNIT);
    }

    #[test]
    fn expand_grows_on_both_sides() {
        let b = UNIT.expand(0.5, 0.0, 0.0);
        assert_eq!(b.min_x, -0.5);
        assert_eq!(b.max_x, 1.5);
        assert_eq!(b.min_y, 0.0);
    }

    #[test]
    fn contract_is_inverse_of_expand() {
        let b = UNIT.expand(0.25, 0.25, 0.25).contract(0.25, 0.25, 0.25);
        assert_eq!(b.min_x, UNIT.min_x);
        assert_eq!(b.max_x, UNIT.max_x);
    }

    #[test]
    fn union_contains_both() {
        let a = AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        let b = AxisAlignedBB::new(5.0, -3.0, 2.0, 6.0, 4.0, 3.0);
        let u = a.union(&b);
        assert_eq!(u, AxisAlignedBB::new(0.0, -3.0, 0.0, 6.0, 4.0, 3.0));
    }

    #[test]
    fn offset_box_translates() {
        let b = UNIT.offset_box(1.0, 2.0, 3.0);
        assert_eq!(b, AxisAlignedBB::new(1.0, 2.0, 3.0, 2.0, 3.0, 4.0));
    }

    #[test]
    fn offset_is_in_place() {
        let mut b = UNIT;
        b.offset(1.0, 0.0, 0.0);
        assert_eq!(b.min_x, 1.0);
        assert_eq!(b.max_x, 2.0);
    }

    #[test]
    fn y_offset_blocks_descent_onto_floor() {
        // Floor block at y = 0..1, entity falling from above.
        let floor = AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0);
        // Entity box would move down by 0.5 and end up at y = 0.75..1.75.
        let entity = AxisAlignedBB::new(0.0, 1.25, 0.0, 1.0, 2.25, 1.0);
        let result = floor.calculate_y_offset(&entity, -0.5);
        // The returned value is the *displacement*, so it is negative: the
        // entity may descend 0.25 and no further.
        assert_eq!(result, -0.25);
        // Applying it leaves the entity resting exactly on the floor.
        let moved = entity.offset_box(0.0, result, 0.0);
        assert_eq!(moved.min_y, floor.max_y);
    }

    #[test]
    fn y_offset_blocks_ascent_into_ceiling() {
        let ceiling = AxisAlignedBB::new(0.0, 2.0, 0.0, 1.0, 3.0, 1.0);
        let entity = AxisAlignedBB::new(0.0, 0.75, 0.0, 1.0, 1.75, 1.0);
        let result = ceiling.calculate_y_offset(&entity, 0.5);
        assert_eq!(result, 0.25);
        // Applying it leaves the entity flush with the ceiling underside.
        let moved = entity.offset_box(0.0, result, 0.0);
        assert_eq!(moved.max_y, ceiling.min_y);
    }

    #[test]
    fn y_offset_ignores_boxes_separated_on_x() {
        let obstacle = AxisAlignedBB::new(5.0, 0.0, 0.0, 6.0, 1.0, 1.0);
        let entity = AxisAlignedBB::new(0.0, 1.25, 0.0, 1.0, 2.25, 1.0);
        // No X overlap → no clipping.
        assert_eq!(obstacle.calculate_y_offset(&entity, -0.5), -0.5);
    }

    #[test]
    fn x_offset_blocks_horizontal_motion() {
        let wall = AxisAlignedBB::new(2.0, 0.0, 0.0, 3.0, 2.0, 1.0);
        let entity = AxisAlignedBB::new(0.5, 0.0, 0.0, 1.5, 1.0, 1.0);
        let result = wall.calculate_x_offset(&entity, 1.0);
        assert_eq!(result, 0.5); // stops flush against the wall at x=2
    }

    #[test]
    fn x_offset_no_y_overlap_means_passthrough() {
        let obstacle = AxisAlignedBB::new(2.0, 5.0, 0.0, 3.0, 6.0, 1.0);
        let entity = AxisAlignedBB::new(0.5, 0.0, 0.0, 1.5, 1.0, 1.0);
        assert_eq!(obstacle.calculate_x_offset(&entity, 1.0), 1.0);
    }

    #[test]
    fn z_offset_blocks_motion() {
        let wall = AxisAlignedBB::new(0.0, 0.0, 2.0, 1.0, 2.0, 3.0);
        let entity = AxisAlignedBB::new(0.0, 0.0, 0.5, 1.0, 1.0, 1.5);
        assert_eq!(wall.calculate_z_offset(&entity, 1.0), 0.5);
    }

    #[test]
    fn offsets_are_clamped_toward_zero_never_past() {
        // An offset must never be pushed past zero into the opposite sign.
        let obstacle = AxisAlignedBB::new(2.0, 0.0, 0.0, 3.0, 2.0, 1.0);
        let entity = AxisAlignedBB::new(0.5, 0.0, 0.0, 1.5, 1.0, 1.0);
        let result = obstacle.calculate_x_offset(&entity, 0.1);
        assert!((0.0..=0.1).contains(&result));
    }

    #[test]
    fn average_edge_length_of_cube() {
        assert_eq!(UNIT.average_edge_length(), 1.0);
        let b = AxisAlignedBB::new(0.0, 0.0, 0.0, 2.0, 2.0, 2.0);
        assert_eq!(b.average_edge_length(), 2.0);
    }

    #[test]
    fn center_of_box() {
        assert_eq!(UNIT.center(), Vec3::new(0.5, 0.5, 0.5));
    }

    #[test]
    fn intercept_hits_near_face() {
        let start = Vec3::new(-2.0, 0.5, 0.5);
        let end = Vec3::new(2.0, 0.5, 0.5);
        let (point, face) = UNIT.calculate_intercept(start, end).unwrap();
        assert_eq!(face, 4, "should hit the -X face");
        assert!((point.x - 0.0).abs() < 1e-9);
    }

    #[test]
    fn intercept_hits_far_face() {
        let start = Vec3::new(2.0, 0.5, 0.5);
        let end = Vec3::new(-2.0, 0.5, 0.5);
        let (_, face) = UNIT.calculate_intercept(start, end).unwrap();
        assert_eq!(face, 5, "should hit the +X face");
    }

    #[test]
    fn intercept_hits_top_when_looking_down() {
        let start = Vec3::new(0.5, 3.0, 0.5);
        let end = Vec3::new(0.5, -3.0, 0.5);
        let (_, face) = UNIT.calculate_intercept(start, end).unwrap();
        assert_eq!(face, 1, "should hit the +Y face");
    }

    #[test]
    fn intercept_misses_when_ray_passes_beside() {
        let start = Vec3::new(-2.0, 5.0, 0.5);
        let end = Vec3::new(2.0, 5.0, 0.5);
        assert!(UNIT.calculate_intercept(start, end).is_none());
    }

    #[test]
    fn intercept_from_inside_hits_exit_face() {
        let start = Vec3::new(0.5, 0.5, 0.5);
        let end = Vec3::new(5.0, 0.5, 0.5);
        let (_, face) = UNIT.calculate_intercept(start, end).unwrap();
        assert_eq!(face, 5);
    }

    #[test]
    fn display_matches_vanilla_format() {
        assert_eq!(format!("{UNIT}"), "box[0, 0, 0 -> 1, 1, 1]");
    }

    #[test]
    fn set_bb_copies_all_fields() {
        let mut a = UNIT;
        let b = AxisAlignedBB::new(9.0, 8.0, 7.0, 6.0, 5.0, 4.0);
        a.set_bb(&b);
        assert_eq!(a, b);
    }
}
