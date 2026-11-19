//! Port of `net.minecraft.entity.Entity.moveEntity`.
//!
//! This is the single most behaviour-critical routine in the whole port: jump
//! height, step-up, wall sliding, and every 1.7.10 movement tech derive from
//! its exact ordering. It is transcribed rather than redesigned.

use crate::aabb::AxisAlignedBB;
use smallvec::SmallVec;

/// A collection of obstacle boxes returned by a collision query.
///
/// Vanilla materialises an `ArrayList` per query, three or more times per
/// entity per tick. `SmallVec` keeps the common cases (0–8 boxes) off the heap.
pub type CollidingBoxes = SmallVec<[AxisAlignedBB; 8]>;

/// Supplies the obstacle boxes intersecting a query box.
///
/// Ported from `World.getCollidingBoundingBoxes(Entity, AxisAlignedBB)`. The
/// entity argument exists in vanilla so blocks can react to *which* entity is
/// colliding; that filtering is the caller's responsibility here.
pub trait CollisionSource {
    /// Append every obstacle box intersecting `query` into `out`.
    fn collect_colliding_boxes(&self, query: &AxisAlignedBB, out: &mut CollidingBoxes);
}

/// An empty world: no obstacles. Useful for tests and for entity-only movement.
pub struct EmptyWorld;

impl CollisionSource for EmptyWorld {
    #[inline]
    fn collect_colliding_boxes(&self, _query: &AxisAlignedBB, _out: &mut CollidingBoxes) {}
}

/// A fixed set of obstacles, ignoring the query box.
///
/// Intended for tests and for precomputed static geometry.
pub struct StaticObstacles {
    boxes: Vec<AxisAlignedBB>,
}

impl StaticObstacles {
    pub fn new(boxes: Vec<AxisAlignedBB>) -> Self {
        Self { boxes }
    }
}

impl CollisionSource for StaticObstacles {
    fn collect_colliding_boxes(&self, query: &AxisAlignedBB, out: &mut CollidingBoxes) {
        for b in &self.boxes {
            if b.intersects_with(query) {
                out.push(*b);
            }
        }
    }
}

/// Mutable entity state consumed and updated by [`move_entity`].
///
/// These are the `Entity` fields that `moveEntity` reads or writes. Keeping
/// them in one struct keeps the resolver independent of the entity type, so it
/// can be unit-tested without constructing a world.
#[derive(Debug, Clone, PartialEq)]
pub struct MoveFlags {
    /// `Entity.noClip` — bypass collision entirely.
    pub no_clip: bool,
    /// `Entity.onGround` before the move; updated after.
    pub on_ground: bool,
    /// `Entity.stepHeight`.
    pub step_height: f32,
    /// `Entity.ySize`; scaled by 0.4 at the start of a colliding move.
    pub y_size: f32,
    /// `Entity.yOffset`, used to recover `posY` from the box.
    pub y_offset: f32,
    /// `Entity.isInWeb`; consumed (set false) by the move.
    pub is_in_web: bool,
    /// `Entity.isSneaking()`.
    pub is_sneaking: bool,
    /// True when the moving entity is an `EntityPlayer`. Vanilla applies the
    /// sneak ledge-check only to players.
    pub is_player: bool,
    /// `Entity.field_70135_K`.
    ///
    /// Audited: this flag is set to `true` in the `Entity` constructor and is
    /// **never assigned anywhere else** in this source. Every use in
    /// `moveEntity` is `!field_70135_K`, so those "zero out all remaining
    /// movement" branches are unreachable in this build. The field is kept,
    /// with its initial value, so the transcription stays exact and so a
    /// subclass that mutates it still behaves correctly.
    pub field_70135_k: bool,
    /// `Entity.motionX/Y/Z`, zeroed on the axes that were clipped.
    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,
}

impl Default for MoveFlags {
    fn default() -> Self {
        Self {
            no_clip: false,
            on_ground: false,
            step_height: 0.0,
            y_size: 0.0,
            y_offset: 0.0,
            is_in_web: false,
            is_sneaking: false,
            is_player: false,
            field_70135_k: true,
            motion_x: 0.0,
            motion_y: 0.0,
            motion_z: 0.0,
        }
    }
}

/// Outcome of a [`move_entity`] call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoveResult {
    /// Resolved displacement actually applied, per axis.
    pub dx: f64,
    pub dy: f64,
    pub dz: f64,
    /// `Entity.isCollidedHorizontally`
    pub collided_horizontally: bool,
    /// `Entity.isCollidedVertically`
    pub collided_vertically: bool,
    /// `Entity.isCollided`
    pub collided: bool,
    /// `Entity.onGround` after the move.
    pub on_ground: bool,
    /// Horizontal distance travelled, for step-sound bookkeeping.
    pub distance_walked: f64,
}

/// The web slowdown constants from `moveEntity`.
const WEB_HORIZONTAL_FACTOR: f64 = 0.25;
const WEB_VERTICAL_FACTOR: f64 = 0.050_000_000_745_058_06;

/// The fixed increment used by the player sneak ledge-check.
const SNEAK_STEP: f64 = 0.05;

/// Resolve an entity movement against the world's collision boxes.
///
/// Ported from `net.minecraft.entity.Entity.moveEntity`. `bb` is updated in
/// place; `flags` is updated in place. The returned [`MoveResult`] reports the
/// resolved displacement and the resulting collision state.
///
/// `pos_x/pos_y/pos_z` are the entity's position before the move and are
/// returned through `result` as the distance actually walked.
pub fn move_entity(
    flags: &mut MoveFlags,
    bb: &mut AxisAlignedBB,
    mut dx: f64,
    mut dy: f64,
    mut dz: f64,
    world: &impl CollisionSource,
) -> MoveResult {
    if flags.no_clip {
        bb.offset(dx, dy, dz);
        return MoveResult {
            dx,
            dy,
            dz,
            collided_horizontally: false,
            collided_vertically: false,
            collided: false,
            on_ground: false,
            distance_walked: (dx * dx + dz * dz).sqrt(),
        };
    }

    flags.y_size *= 0.4f32;

    if flags.is_in_web {
        flags.is_in_web = false;
        dx *= WEB_HORIZONTAL_FACTOR;
        dy *= WEB_VERTICAL_FACTOR;
        dz *= WEB_HORIZONTAL_FACTOR;
        flags.motion_x = 0.0;
        flags.motion_y = 0.0;
        flags.motion_z = 0.0;
    }

    let mut orig_dx = dx;
    let orig_dy = dy;
    let mut orig_dz = dz;

    let bb_before = bb.copy();
    let sneaking = flags.on_ground && flags.is_sneaking && flags.is_player;

    let mut boxes: CollidingBoxes = SmallVec::new();

    if sneaking {
        // Ledge check: nibble the horizontal movement toward zero while the
        // box one block *below* the destination stays clear. This is what
        // stops a sneaking player from walking off a ledge.
        while dx != 0.0 {
            let probe = bb.offset_box(dx, -1.0, 0.0);
            boxes.clear();
            world.collect_colliding_boxes(&probe, &mut boxes);
            if !boxes.is_empty() {
                break;
            }
            if (-SNEAK_STEP..SNEAK_STEP).contains(&dx) {
                dx = 0.0;
            } else if dx > 0.0 {
                dx -= SNEAK_STEP;
            } else {
                dx += SNEAK_STEP;
            }
        }

        while dz != 0.0 {
            let probe = bb.offset_box(0.0, -1.0, dz);
            boxes.clear();
            world.collect_colliding_boxes(&probe, &mut boxes);
            if !boxes.is_empty() {
                break;
            }
            if (-SNEAK_STEP..SNEAK_STEP).contains(&dz) {
                dz = 0.0;
            } else if dz > 0.0 {
                dz -= SNEAK_STEP;
            } else {
                dz += SNEAK_STEP;
            }
        }

        while dx != 0.0 && dz != 0.0 {
            let probe = bb.offset_box(dx, -1.0, dz);
            boxes.clear();
            world.collect_colliding_boxes(&probe, &mut boxes);
            if !boxes.is_empty() {
                break;
            }
            if (-SNEAK_STEP..SNEAK_STEP).contains(&dx) {
                dx = 0.0;
            } else if dx > 0.0 {
                dx -= SNEAK_STEP;
            } else {
                dx += SNEAK_STEP;
            }
            if (-SNEAK_STEP..SNEAK_STEP).contains(&dz) {
                dz = 0.0;
            } else if dz > 0.0 {
                dz -= SNEAK_STEP;
            } else {
                dz += SNEAK_STEP;
            }
        }

        // Vanilla's loops assign `var13 = dx` / `var17 = dz` as they go: the
        // movement the ledge check removed is not "blocked" movement, so it
        // must neither count as a horizontal collision nor be given back by
        // the step-up attempt below.
        orig_dx = dx;
        orig_dz = dz;
    }

    // --- Main resolution: Y first, then X, then Z. ---

    let query = bb.add_coord(dx, dy, dz);
    boxes.clear();
    world.collect_colliding_boxes(&query, &mut boxes);

    for obstacle in &boxes {
        dy = obstacle.calculate_y_offset(bb, dy);
    }
    bb.offset(0.0, dy, 0.0);
    if !flags.field_70135_k && orig_dy != dy {
        dz = 0.0;
        dy = 0.0;
        dx = 0.0;
    }

    let on_ground_or_fell = flags.on_ground || (orig_dy != dy && orig_dy < 0.0);

    for obstacle in &boxes {
        dx = obstacle.calculate_x_offset(bb, dx);
    }
    bb.offset(dx, 0.0, 0.0);
    if !flags.field_70135_k && orig_dx != dx {
        dz = 0.0;
        dy = 0.0;
        dx = 0.0;
    }

    for obstacle in &boxes {
        dz = obstacle.calculate_z_offset(bb, dz);
    }
    bb.offset(0.0, 0.0, dz);
    if !flags.field_70135_k && orig_dz != dz {
        dz = 0.0;
        dy = 0.0;
        dx = 0.0;
    }

    // --- Step-up attempt. ---
    //
    // Only tried when horizontal movement was actually clipped, and reverted
    // unless it gains horizontal distance.
    let step_height = flags.step_height as f64;
    if flags.step_height > 0.0
        && on_ground_or_fell
        && (sneaking || flags.y_size < 0.05)
        && (orig_dx != dx || orig_dz != dz)
    {
        let saved_dx = dx;
        let saved_dy = dy;
        let saved_dz = dz;

        dx = orig_dx;
        dy = step_height;
        dz = orig_dz;

        let bb_after_main = bb.copy();
        bb.set_bb(&bb_before);

        let query = bb.add_coord(orig_dx, dy, orig_dz);
        boxes.clear();
        world.collect_colliding_boxes(&query, &mut boxes);

        for obstacle in &boxes {
            dy = obstacle.calculate_y_offset(bb, dy);
        }
        bb.offset(0.0, dy, 0.0);
        if !flags.field_70135_k && orig_dy != dy {
            dz = 0.0;
            dy = 0.0;
            dx = 0.0;
        }

        for obstacle in &boxes {
            dx = obstacle.calculate_x_offset(bb, dx);
        }
        bb.offset(dx, 0.0, 0.0);
        if !flags.field_70135_k && orig_dx != dx {
            dz = 0.0;
            dy = 0.0;
            dx = 0.0;
        }

        for obstacle in &boxes {
            dz = obstacle.calculate_z_offset(bb, dz);
        }
        bb.offset(0.0, 0.0, dz);
        if !flags.field_70135_k && orig_dz != dz {
            dz = 0.0;
            dy = 0.0;
            dx = 0.0;
        }

        if !flags.field_70135_k && orig_dy != dy {
            dz = 0.0;
            dy = 0.0;
            dx = 0.0;
        } else {
            // Settle back down onto whatever we stepped over.
            dy = -step_height;
            for obstacle in &boxes {
                dy = obstacle.calculate_y_offset(bb, dy);
            }
            bb.offset(0.0, dy, 0.0);
        }

        if saved_dx * saved_dx + saved_dz * saved_dz >= dx * dx + dz * dz {
            // Stepping gained nothing; undo it.
            dx = saved_dx;
            dy = saved_dy;
            dz = saved_dz;
            bb.set_bb(&bb_after_main);
        }
    }

    // --- Post-move state. ---

    let collided_horizontally = orig_dx != dx || orig_dz != dz;
    let collided_vertically = orig_dy != dy;
    let on_ground = orig_dy != dy && orig_dy < 0.0;

    flags.on_ground = on_ground;
    if orig_dx != dx {
        flags.motion_x = 0.0;
    }
    if orig_dy != dy {
        flags.motion_y = 0.0;
    }
    if orig_dz != dz {
        flags.motion_z = 0.0;
    }

    MoveResult {
        dx,
        dy,
        dz,
        collided_horizontally,
        collided_vertically,
        collided: collided_horizontally || collided_vertically,
        on_ground,
        distance_walked: (dx * dx + dz * dz).sqrt(),
    }
}

/// Recover `posY` from a resolved bounding box.
///
/// `posY = bb.minY + yOffset - ySize`, using the already-scaled `ySize`.
#[inline]
pub fn pos_y_from_box(bb: &AxisAlignedBB, flags: &MoveFlags) -> f64 {
    bb.min_y + flags.y_offset as f64 - flags.y_size as f64
}

/// Recover `posX` / `posZ` from a resolved bounding box (box centre).
#[inline]
pub fn pos_x_from_box(bb: &AxisAlignedBB) -> f64 {
    (bb.min_x + bb.max_x) / 2.0
}

#[inline]
pub fn pos_z_from_box(bb: &AxisAlignedBB) -> f64 {
    (bb.min_z + bb.max_z) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 0.6×1.8 player-sized box standing on the floor at y=0.
    fn player_box() -> AxisAlignedBB {
        AxisAlignedBB::from_position_and_size(0.0, 0.0, 0.0, 0.6, 1.8)
    }

    fn player_flags() -> MoveFlags {
        MoveFlags {
            step_height: 0.5,
            y_offset: 0.0,
            ..Default::default()
        }
    }

    #[test]
    fn free_movement_is_unimpeded() {
        let mut bb = player_box();
        let mut flags = player_flags();
        let r = move_entity(&mut flags, &mut bb, 1.0, 0.0, 0.0, &EmptyWorld);
        assert_eq!(r.dx, 1.0);
        assert!(!r.collided_horizontally);
        assert!(!r.on_ground);
    }

    #[test]
    fn noclip_bypasses_obstacles() {
        let obstacles =
            StaticObstacles::new(vec![AxisAlignedBB::new(0.5, 0.0, -1.0, 1.5, 2.0, 1.0)]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            no_clip: true,
            ..player_flags()
        };
        let r = move_entity(&mut flags, &mut bb, 1.0, 0.0, 0.0, &obstacles);
        assert_eq!(r.dx, 1.0);
        assert!(!r.collided);
        assert_eq!(bb.min_x, 0.7); // moved the full amount
    }

    #[test]
    fn wall_stops_horizontal_motion() {
        let wall = AxisAlignedBB::new(1.0, 0.0, -5.0, 2.0, 3.0, 5.0);
        let obstacles = StaticObstacles::new(vec![wall]);
        let mut bb = player_box();
        let mut flags = player_flags();

        // Box right edge is at 0.3; wall starts at 1.0 → can move 0.7.
        let r = move_entity(&mut flags, &mut bb, 1.0, 0.0, 0.0, &obstacles);
        assert!((r.dx - 0.7).abs() < 1e-9, "dx = {}", r.dx);
        assert!(r.collided_horizontally);
        assert!((bb.max_x - 1.0).abs() < 1e-9, "flush against wall");
    }

    #[test]
    fn clipped_axis_zeroes_motion() {
        let wall = AxisAlignedBB::new(1.0, 0.0, -5.0, 2.0, 3.0, 5.0);
        let obstacles = StaticObstacles::new(vec![wall]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            motion_x: 5.0,
            ..player_flags()
        };
        move_entity(&mut flags, &mut bb, 1.0, 0.0, 0.0, &obstacles);
        assert_eq!(flags.motion_x, 0.0, "motionX must be zeroed when clipped");
    }

    #[test]
    fn unclipped_axis_keeps_motion() {
        let mut bb = player_box();
        let mut flags = MoveFlags {
            motion_x: 5.0,
            ..player_flags()
        };
        move_entity(&mut flags, &mut bb, 1.0, 0.0, 0.0, &EmptyWorld);
        assert_eq!(flags.motion_x, 5.0);
    }

    #[test]
    fn falling_onto_floor_sets_on_ground() {
        let floor = AxisAlignedBB::new(-5.0, -1.0, -5.0, 5.0, 0.0, 5.0);
        let obstacles = StaticObstacles::new(vec![floor]);
        let mut bb = player_box();
        let mut flags = player_flags();

        let r = move_entity(&mut flags, &mut bb, 0.0, -0.5, 0.0, &obstacles);
        assert!(r.on_ground, "moving down and being stopped means grounded");
        assert!(r.collided_vertically);
        assert!((bb.min_y - 0.0).abs() < 1e-9, "rests exactly on the floor");
    }

    #[test]
    fn moving_up_does_not_set_on_ground() {
        let ceiling = AxisAlignedBB::new(-5.0, 2.0, -5.0, 5.0, 3.0, 5.0);
        let obstacles = StaticObstacles::new(vec![ceiling]);
        let mut bb = player_box();
        let mut flags = player_flags();
        let r = move_entity(&mut flags, &mut bb, 0.0, 0.5, 0.0, &obstacles);
        assert!(!r.on_ground, "onGround requires downward motion");
        assert!(r.collided_vertically);
    }

    #[test]
    fn falling_freely_does_not_set_on_ground() {
        let mut bb = player_box();
        let mut flags = player_flags();
        let r = move_entity(&mut flags, &mut bb, 0.0, -0.5, 0.0, &EmptyWorld);
        assert!(!r.on_ground);
        assert!(!r.collided_vertically);
    }

    #[test]
    fn y_size_is_scaled_by_zero_point_four() {
        let mut bb = player_box();
        let mut flags = MoveFlags {
            y_size: 1.0,
            ..player_flags()
        };
        move_entity(&mut flags, &mut bb, 0.0, 0.0, 0.0, &EmptyWorld);
        assert!((flags.y_size - 0.4).abs() < 1e-6);
    }

    #[test]
    fn web_slows_movement_and_clears_flag() {
        let mut bb = player_box();
        let mut flags = MoveFlags {
            is_in_web: true,
            motion_x: 1.0,
            motion_y: 1.0,
            motion_z: 1.0,
            ..player_flags()
        };
        let r = move_entity(&mut flags, &mut bb, 1.0, 1.0, 1.0, &EmptyWorld);
        assert!(!flags.is_in_web, "isInWeb is consumed by the move");
        assert!((r.dx - 0.25).abs() < 1e-9);
        assert!((r.dz - 0.25).abs() < 1e-9);
        assert_eq!(flags.motion_x, 0.0);
        assert_eq!(flags.motion_y, 0.0);
        assert_eq!(flags.motion_z, 0.0);
    }

    #[test]
    fn web_vertical_factor_is_the_odd_float() {
        let mut bb = player_box();
        let mut flags = MoveFlags {
            is_in_web: true,
            ..player_flags()
        };
        let r = move_entity(&mut flags, &mut bb, 0.0, 1.0, 0.0, &EmptyWorld);
        assert!((r.dy - WEB_VERTICAL_FACTOR).abs() < 1e-15);
    }

    #[test]
    fn step_up_climbs_a_single_block() {
        // A 0.5-high step, matching the player's stepHeight, starting at x >= 1.
        // The player box spans x -0.3..0.3, so it must first travel 0.7 to
        // touch the step face at x = 1.0.
        let step = AxisAlignedBB::new(1.0, 0.0, -5.0, 5.0, 0.5, 5.0);
        let obstacles = StaticObstacles::new(vec![step]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            on_ground: true,
            ..player_flags()
        };

        let r = move_entity(&mut flags, &mut bb, 0.9, -0.1, 0.0, &obstacles);
        // Stepping up means we end on top of the step.
        assert!((bb.min_y - 0.5).abs() < 1e-6, "min_y = {}", bb.min_y);
        assert!(
            r.dx > 0.7,
            "should have climbed past the face: dx = {}",
            r.dx
        );
    }

    #[test]
    fn step_up_is_reverted_when_it_gains_nothing() {
        // A floor to stand on, plus a tall wall the entity cannot step over.
        let floor = AxisAlignedBB::new(-5.0, -1.0, -5.0, 5.0, 0.0, 5.0);
        let wall = AxisAlignedBB::new(1.0, 0.0, -5.0, 2.0, 5.0, 5.0);
        let obstacles = StaticObstacles::new(vec![floor, wall]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            on_ground: true,
            ..player_flags()
        };

        move_entity(&mut flags, &mut bb, 1.0, -0.1, 0.0, &obstacles);
        assert!(
            bb.min_y.abs() < 1e-6,
            "must stay on the ground: {}",
            bb.min_y
        );
        assert!(
            (bb.max_x - 1.0).abs() < 1e-6,
            "must stay flush against the wall"
        );
    }

    #[test]
    fn no_step_up_when_step_height_is_zero() {
        let floor = AxisAlignedBB::new(-5.0, -1.0, -5.0, 5.0, 0.0, 5.0);
        let step = AxisAlignedBB::new(1.0, 0.0, -5.0, 5.0, 1.0, 5.0);
        let obstacles = StaticObstacles::new(vec![floor, step]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            on_ground: true,
            step_height: 0.0,
            ..player_flags()
        };
        // dx = 0.5 is not enough to reach the step face at x = 1.0 from 0.3,
        // so the entity just slides forward and stays on the floor.
        move_entity(&mut flags, &mut bb, 0.5, -0.1, 0.0, &obstacles);
        assert!(bb.min_y.abs() < 1e-6, "min_y = {}", bb.min_y);
        assert!((bb.max_x - 0.8).abs() < 1e-6, "max_x = {}", bb.max_x);

        // Push far enough to reach the face: now it is blocked and cannot climb.
        let mut bb = player_box();
        let mut flags = MoveFlags {
            on_ground: true,
            step_height: 0.0,
            ..player_flags()
        };
        move_entity(&mut flags, &mut bb, 2.0, -0.1, 0.0, &obstacles);
        assert!(
            (bb.max_x - 1.0).abs() < 1e-6,
            "must be stopped by the step: max_x = {}",
            bb.max_x
        );
        assert!(
            bb.min_y.abs() < 1e-6,
            "must not climb: min_y = {}",
            bb.min_y
        );
    }

    /// Run the ledge scenario and return the resolved X displacement.
    ///
    /// The floor ends at x = 0, so moving forward walks off into empty space.
    /// `step_height` is set to 0 to isolate the sneak ledge check from the
    /// step-up path, which would otherwise re-expand the movement.
    fn ledge_scenario(is_player: bool, is_sneaking: bool) -> f64 {
        let floor = AxisAlignedBB::new(-5.0, -1.0, -5.0, 0.0, 0.0, 5.0);
        let obstacles = StaticObstacles::new(vec![floor]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            on_ground: true,
            is_sneaking,
            is_player,
            step_height: 0.0,
            ..Default::default()
        };
        move_entity(&mut flags, &mut bb, 0.4, -0.1, 0.0, &obstacles).dx
    }

    #[test]
    fn sneaking_player_does_not_walk_off_ledge() {
        let sneaking = ledge_scenario(true, true);
        let walking = ledge_scenario(true, false);
        // Sneaking must strictly limit travel compared with walking.
        assert!(sneaking < walking, "sneaking={sneaking} walking={walking}");
        // 0.4 is reduced in 0.05 steps while the box below stays supported;
        // the last supported position is 0.25.
        assert!((sneaking - 0.25).abs() < 1e-9, "dx = {sneaking}");
    }

    #[test]
    fn sneak_ledge_check_survives_the_step_up_attempt() {
        // With the player's real step height the reduced movement must not
        // be treated as a collision (which would re-run the move with the
        // original displacement and walk off the ledge).
        let floor = AxisAlignedBB::new(-5.0, -1.0, -5.0, 0.0, 0.0, 5.0);
        let obstacles = StaticObstacles::new(vec![floor]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            on_ground: true,
            is_sneaking: true,
            is_player: true,
            step_height: 0.5,
            ..Default::default()
        };
        let r = move_entity(&mut flags, &mut bb, 0.4, -0.1, 0.0, &obstacles);
        assert!((r.dx - 0.25).abs() < 1e-9, "dx = {}", r.dx);
        assert!(!r.collided_horizontally, "the ledge is not a wall");
        assert!(r.on_ground);
    }

    #[test]
    fn non_player_ignores_sneak_ledge_check() {
        // is_player = false disables the ledge check entirely, so sneaking and
        // walking must produce identical results.
        let sneaking = ledge_scenario(false, true);
        let walking = ledge_scenario(false, false);
        assert!((sneaking - walking).abs() < 1e-12);
        assert!((sneaking - 0.4).abs() < 1e-9, "dx = {sneaking}");
    }

    #[test]
    fn sneak_ledge_check_requires_on_ground() {
        let floor = AxisAlignedBB::new(-5.0, -1.0, -5.0, 0.0, 0.0, 5.0);
        let obstacles = StaticObstacles::new(vec![floor]);
        let mut bb = player_box();
        let mut flags = MoveFlags {
            on_ground: false, // airborne
            is_sneaking: true,
            is_player: true,
            step_height: 0.0,
            ..Default::default()
        };
        let r = move_entity(&mut flags, &mut bb, 0.4, -0.1, 0.0, &obstacles);
        // Airborne sneaking is not ledge-checked.
        assert!((r.dx - 0.4).abs() < 1e-9, "dx = {}", r.dx);
    }

    #[test]
    fn position_helpers_recover_pos_from_box() {
        let bb = AxisAlignedBB::from_position_and_size(5.0, 10.0, -3.0, 0.6, 1.8);
        assert!((pos_x_from_box(&bb) - 5.0).abs() < 1e-12);
        assert!((pos_z_from_box(&bb) + 3.0).abs() < 1e-12);
        // posY = bb.minY + yOffset - ySize. The f32→f64 widening of the two
        // offsets means an exact bit comparison is not appropriate here.
        let flags = MoveFlags {
            y_offset: 1.62,
            y_size: 0.4,
            ..Default::default()
        };
        let expected = 10.0 + 1.62f32 as f64 - 0.4f32 as f64;
        assert!((pos_y_from_box(&bb, &flags) - expected).abs() < 1e-6);
    }

    #[test]
    fn empty_world_produces_no_collisions() {
        let mut out = CollidingBoxes::new();
        EmptyWorld.collect_colliding_boxes(&player_box(), &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn static_obstacles_filters_by_intersection() {
        let obstacles = StaticObstacles::new(vec![
            AxisAlignedBB::new(0.0, 0.0, 0.0, 1.0, 1.0, 1.0),
            AxisAlignedBB::new(100.0, 0.0, 0.0, 101.0, 1.0, 1.0),
        ]);
        let mut out = CollidingBoxes::new();
        obstacles.collect_colliding_boxes(&player_box(), &mut out);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn repeated_moves_are_stable_on_the_ground() {
        // Simulate standing still on a floor for several ticks: the box must
        // not drift.
        let floor = AxisAlignedBB::new(-5.0, -1.0, -5.0, 5.0, 0.0, 5.0);
        let obstacles = StaticObstacles::new(vec![floor]);
        let mut bb = player_box();
        let mut flags = player_flags();
        for _ in 0..20 {
            flags.on_ground = true;
            let r = move_entity(&mut flags, &mut bb, 0.0, -0.08, 0.0, &obstacles);
            assert!(r.on_ground);
        }
        assert!(
            (bb.min_y - 0.0).abs() < 1e-9,
            "no drift: min_y = {}",
            bb.min_y
        );
    }

    #[test]
    fn diagonal_movement_into_corner_is_blocked_on_both_axes() {
        let obstacles = StaticObstacles::new(vec![
            AxisAlignedBB::new(1.0, 0.0, -5.0, 2.0, 3.0, 5.0), // wall +X
            AxisAlignedBB::new(-5.0, 0.0, 1.0, 5.0, 3.0, 2.0), // wall +Z
        ]);
        let mut bb = player_box();
        let mut flags = player_flags();
        let r = move_entity(&mut flags, &mut bb, 1.0, 0.0, 1.0, &obstacles);
        assert!(r.collided_horizontally);
        assert!((bb.max_x - 1.0).abs() < 1e-9);
        assert!((bb.max_z - 1.0).abs() < 1e-9);
    }
}
