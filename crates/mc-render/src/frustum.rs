//! `Frustrum` / `ClippingHelperImpl`: what the camera of a frame can see.
//!
//! `RenderGlobal.clipRenderersByFrustum` hides every render chunk whose box
//! is out of view; the chunks are drawn exactly as before, only the ones no
//! pixel of the frame could show are skipped.

use crate::backend::View;
use glam::{DVec3, Vec3, Vec4};

/// `ClippingHelperImpl`: the six planes of a frame's view volume, taken from
/// its projection × modelview (relative to the view's origin, as vanilla's
/// matrices are relative to `renderPosX/Y/Z`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frustum {
    planes: [Vec4; 6],
    origin: DVec3,
}

/// `WorldRenderer.setPosition`: a renderer's box is its blocks grown by 6
/// on every side.
const RENDERER_MARGIN: f64 = 6.0;

impl Frustum {
    pub fn new(view: &View) -> Self {
        let m = view.projection * view.modelview;
        let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
        // wgpu's clip space: −w ≤ x, y ≤ w and 0 ≤ z ≤ w.
        let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2].map(|p| {
            let len = p.truncate().length();
            if len > 0.0 { p / len } else { p }
        });
        Frustum {
            planes,
            origin: view.origin,
        }
    }

    /// `ClippingHelper.isBoxInFrustum`: false only when all eight corners
    /// of the box are behind one of the planes.
    pub fn intersects_box(&self, min: DVec3, max: DVec3) -> bool {
        let lo = (min - self.origin).as_vec3();
        let hi = (max - self.origin).as_vec3();
        self.planes.iter().all(|p| {
            // The corner furthest along the plane's normal.
            let corner = Vec3::new(
                if p.x > 0.0 { hi.x } else { lo.x },
                if p.y > 0.0 { hi.y } else { lo.y },
                if p.z > 0.0 { hi.z } else { lo.z },
            );
            p.truncate().dot(corner) + p.w > 0.0
        })
    }

    /// Whether the 16-block section `sy` of chunk column `(cx, cz)` can be
    /// in view: `WorldRenderer`'s box (its blocks grown by 6).
    pub fn sees_section(&self, cx: i32, sy: i32, cz: i32) -> bool {
        let (x, y, z) = (cx as f64 * 16.0, sy as f64 * 16.0, cz as f64 * 16.0);
        let m = RENDERER_MARGIN;
        self.intersects_box(
            DVec3::new(x - m, y - m, z - m),
            DVec3::new(x + 16.0 + m, y + 16.0 + m, z + 16.0 + m),
        )
    }

    /// Whether chunk column `(cx, cz)` can be in view: the box of its
    /// renderers, from the bottom of the world to the top.
    pub fn sees_column(&self, cx: i32, cz: i32) -> bool {
        let (x, z) = (cx as f64 * 16.0, cz as f64 * 16.0);
        let m = RENDERER_MARGIN;
        self.intersects_box(
            DVec3::new(x - m, -m, z - m),
            DVec3::new(x + 16.0 + m, 256.0 + m, z + 16.0 + m),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    /// At (8, 70, 8), looking south (+z), 70° vertical field of view, 16:9.
    fn frustum(yaw: f32, pitch: f32) -> Frustum {
        let mut c = Camera::new();
        c.position = Vec3::new(8.0, 70.0, 8.0);
        c.yaw = yaw;
        c.pitch = pitch;
        c.fov = 70.0;
        c.near = 0.05;
        c.far = 512.0;
        Frustum::new(&View::from_camera(&c, 16.0 / 9.0))
    }

    #[test]
    fn columns_ahead_are_seen_and_behind_are_not() {
        let f = frustum(0.0, 0.0);
        assert!(f.sees_column(0, 0), "the column the camera is in");
        assert!(f.sees_column(0, 3));
        assert!(f.sees_column(2, 3), "ahead and to the side");
        assert!(!f.sees_column(0, -4), "behind");
        assert!(!f.sees_column(10, 1), "far off to the side");
        assert!(!f.sees_column(-10, 1), "far off to the other side");
    }

    #[test]
    fn turning_round_swaps_them() {
        let f = frustum(180.0, 0.0);
        assert!(f.sees_column(0, -4));
        assert!(!f.sees_column(0, 3));
    }

    #[test]
    fn neighbours_stay_in_view_looking_straight_down() {
        let f = frustum(0.0, 90.0);
        for (x, z) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            assert!(f.sees_column(x, z), "({x},{z})");
        }
    }

    #[test]
    fn boxes_far_from_the_origin_stay_exact() {
        let mut c = Camera::new();
        c.position = Vec3::new(0.0, 70.0, 0.0);
        let mut view = View::from_camera(&c, 1.0);
        view.origin = DVec3::new(29_999_000.5, 70.0, -29_999_000.5);
        let f = Frustum::new(&view);
        let (cx, cz) = (29_999_000 >> 4, (-29_999_000 >> 4) + 2);
        assert!(f.sees_column(cx, cz));
        assert!(!f.sees_column(cx, cz - 4));
    }
}
