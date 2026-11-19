//! Physics: axis-aligned bounding boxes and the entity movement resolver.
//!
//! Ported from `net.minecraft.util.AxisAlignedBB` and
//! `net.minecraft.entity.Entity.moveEntity`.
//!
//! # Why this is subtle
//!
//! Vanilla's collision resolution is not a generic swept-AABB solver. It is a
//! specific sequence of operations whose *order* and *failure modes* are
//! observable in gameplay:
//!
//! 1. Y is resolved first, then X, then Z. A player walking into a corner
//!    behaves differently than under any other ordering.
//! 2. On any axis where movement was clipped, the remaining axes are **zeroed**
//!    when `field_70135_K` (a `noClip`-ish flag) is false. That "sticky wall"
//!    behaviour is why sliding along a wall stops your forward motion.
//! 3. Step-up is attempted only when the horizontal movement was clipped, and
//!    it is *reverted* unless it actually gained distance.
//! 4. `onGround` is `dy_original != dy_resolved && dy_original < 0.0` — i.e.
//!    you are grounded only if you were moving **downward**.
//!
//! Rewriting this as a "cleaner" solver would change jump timing, step
//! behaviour, and 1.7.10-specific movement tech. It is ported as-is.

pub mod aabb;
pub mod movement;

pub use aabb::AxisAlignedBB;
pub use movement::{MoveFlags, MoveResult};

/// The epsilon used by `Vec3.getIntermediateWith*Value` to reject
/// near-axis-parallel rays.
///
/// Value is exactly `1.0000000116860974E-7` from vanilla.
pub const INTERMEDIATE_EPSILON: f64 = 1.000_000_011_686_097_4e-7;
