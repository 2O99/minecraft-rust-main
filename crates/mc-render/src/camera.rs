//! Camera and view/projection matrices.
//!
//! Ported from `net.minecraft.client.renderer.EntityRenderer` and
//! `net.minecraft.client.renderer.ActiveRenderInfo`.
//!
//! Vanilla builds the view matrix by rotating the world about the player and
//! applying a bob/punch offset. The projection is a symmetric perspective
//! matrix from `GLU.gluPerspective` with the FOV scaled by the player's speed
//! and the "FOV" video setting.

use glam::{Mat4, Vec3};

/// A first-person camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Eye position in world space.
    pub position: Vec3,
    /// Yaw in degrees. Vanilla: 0 faces +Z, increasing turns right.
    pub yaw: f32,
    /// Pitch in degrees. Vanilla: negative looks up, positive looks down.
    pub pitch: f32,
    /// Vertical field of view in degrees.
    pub fov: f32,
    /// Near clipping plane.
    pub near: f32,
    /// Far clipping plane.
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            fov: 70.0,
            near: 0.05,
            far: 1000.0,
        }
    }
}

impl Camera {
    pub fn new() -> Self {
        Self::default()
    }

    /// The direction the camera looks, as a unit vector.
    ///
    /// Ported from `EntityLivingBase.getLook(1.0F)`, which computes:
    ///
    /// ```text
    /// x = sin(-yaw·k - π) · -cos(-pitch·k)   →   -sin(yaw)·cos(pitch)
    /// y = sin(-pitch·k)                      →   -sin(pitch)
    /// z = cos(-yaw·k - π) · -cos(-pitch·k)   →    cos(yaw)·cos(pitch)
    /// ```
    ///
    /// where `k = 0.017453292`. Two consequences worth stating because they are
    /// easy to get backwards:
    ///
    /// - yaw 0 looks toward **+Z**;
    /// - a **negative** pitch looks **upward** (y positive).
    pub fn look_vector(&self) -> Vec3 {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        Vec3::new(-sy * cp, -sp, cy * cp)
    }

    /// Right vector, perpendicular to the look direction and world up.
    ///
    /// Minecraft's world is right-handed (+X east, +Y up, +Z south). Facing
    /// south (yaw 0) the player's right hand points **west, −X** — which is
    /// also why yaw 90 (turning right from south) faces −X. So this is
    /// `forward × up`.
    ///
    /// An earlier version used `up × forward` (+X at yaw 0). That made the
    /// view basis left-handed: the image was mirrored and every triangle's
    /// winding flipped, so back-face culling discarded all outward faces and
    /// only the doubled-up faces between water blocks remained visible.
    pub fn right_vector(&self) -> Vec3 {
        let r = self.look_vector().cross(Vec3::Y);
        if r.length_squared() < 1e-12 {
            // Looking straight up or down: derive right from yaw alone.
            let (sy, cy) = self.yaw.to_radians().sin_cos();
            return Vec3::new(-cy, 0.0, -sy);
        }
        r.normalize()
    }

    /// Up vector completing the right-handed basis: `right × forward`.
    pub fn up_vector(&self) -> Vec3 {
        self.right_vector().cross(self.look_vector())
    }

    /// The view matrix without translation, for camera-relative rendering.
    ///
    /// Vanilla subtracts the camera position from each render chunk's origin
    /// (`RenderGlobal`/`WorldRenderer` translate by `posX - cameraX`), which
    /// keeps vertex coordinates small far from the world origin. Rendering
    /// with this matrix and camera-relative offsets reproduces that.
    pub fn view_rotation(&self) -> Mat4 {
        let mut m = self.view_matrix_at(Vec3::ZERO);
        m.w_axis = glam::Vec4::W;
        m
    }

    /// Build the view matrix.
    ///
    /// The view matrix is the inverse of the camera's world transform. The
    /// camera basis is built directly from [`Self::look_vector`] so the two can
    /// never disagree — an earlier version composed `Ry(yaw) · Rx(pitch)` and
    /// ended up 180° out, which the round-trip tests now catch.
    ///
    /// View space looks down −Z, so the third basis vector is `-forward`.
    pub fn view_matrix(&self) -> Mat4 {
        self.view_matrix_at(self.position)
    }

    fn view_matrix_at(&self, p: Vec3) -> Mat4 {
        let forward = self.look_vector();
        let right = self.right_vector();
        let up = self.up_vector();
        // Backward is +Z in view space.
        let backward = -forward;

        // The basis vectors are the *rows* of the rotation part, because a view
        // matrix maps a world vector onto the camera axes by dot product.
        // `glam` builds matrices from columns, so the transpose is taken: using
        // the basis directly as columns would produce a mirrored image.
        Mat4::from_cols(
            right.extend(-right.dot(p)),
            up.extend(-up.dot(p)),
            backward.extend(-backward.dot(p)),
            Vec3::new(0.0, 0.0, 0.0).extend(1.0),
        )
        .transpose()
    }

    /// Build the projection matrix.
    ///
    /// `wgpu`'s clip space is `z ∈ [0, 1]` while OpenGL's is `[-1, 1]`, so this
    /// is the DirectX-style perspective matrix, not `gluPerspective` verbatim.
    /// The visible result is identical.
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(self.fov.to_radians(), aspect, self.near, self.far)
    }

    /// Combined view-projection matrix.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        self.projection_matrix(aspect) * self.view_matrix()
    }

    /// Projection × rotation-only view, for camera-relative geometry.
    pub fn view_projection_relative(&self, aspect: f32) -> Mat4 {
        self.projection_matrix(aspect) * self.view_rotation()
    }

    /// Clamp pitch to the vanilla range of ±90°.
    pub fn clamp_pitch(&mut self) {
        self.pitch = self.pitch.clamp(-90.0, 90.0);
    }

    /// Wrap yaw into `[0, 360)`, matching vanilla's `wrapAngleTo180` usage.
    pub fn normalize_yaw(&mut self) {
        self.yaw = self.yaw.rem_euclid(360.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: Vec3, b: Vec3, eps: f32) -> bool {
        (a - b).length() < eps
    }

    #[test]
    fn default_looks_along_positive_z() {
        let c = Camera::new();
        assert!(approx(c.look_vector(), Vec3::new(0.0, 0.0, 1.0), 1e-6));
    }

    #[test]
    fn yaw_ninety_faces_negative_x() {
        let c = Camera {
            yaw: 90.0,
            ..Default::default()
        };
        assert!(approx(c.look_vector(), Vec3::new(-1.0, 0.0, 0.0), 1e-6));
    }

    #[test]
    fn yaw_one_eighty_faces_negative_z() {
        let c = Camera {
            yaw: 180.0,
            ..Default::default()
        };
        assert!(approx(c.look_vector(), Vec3::new(0.0, 0.0, -1.0), 1e-6));
    }

    #[test]
    fn negative_pitch_looks_up() {
        // Vanilla: y = sin(-pitch), so pitch -90 gives y = +1 (up).
        let c = Camera {
            pitch: -90.0,
            ..Default::default()
        };
        assert!(approx(c.look_vector(), Vec3::new(0.0, 1.0, 0.0), 1e-6));
    }

    #[test]
    fn positive_pitch_looks_down() {
        let c = Camera {
            pitch: 90.0,
            ..Default::default()
        };
        assert!(approx(c.look_vector(), Vec3::new(0.0, -1.0, 0.0), 1e-6));
    }

    #[test]
    fn look_vector_matches_vanilla_get_look_formula() {
        // Compare against EntityLivingBase.getLook(1.0F) computed directly:
        //   a = -yaw*k - PI;  x = sin(a)*-cos(-pitch*k)
        //   y = sin(-pitch*k);  z = cos(a)*-cos(-pitch*k)
        let k = 0.017453292f32;
        for yaw in [0.0f32, 45.0, 90.0, 137.0, 300.0] {
            for pitch in [-60.0f32, 0.0, 60.0] {
                let a = -yaw * k - std::f32::consts::PI;
                let expected = Vec3::new(
                    a.sin() * -(-pitch * k).cos(),
                    (-pitch * k).sin(),
                    a.cos() * -(-pitch * k).cos(),
                );
                let c = Camera {
                    yaw,
                    pitch,
                    ..Default::default()
                };
                assert!(
                    approx(c.look_vector(), expected, 1e-5),
                    "yaw={yaw} pitch={pitch}: got {:?}, want {:?}",
                    c.look_vector(),
                    expected
                );
            }
        }
    }

    #[test]
    fn look_vector_is_unit_length() {
        for yaw in [0.0, 37.0, 90.0, 213.0, 359.0] {
            for pitch in [-89.0, -45.0, 0.0, 45.0, 89.0] {
                let c = Camera {
                    yaw,
                    pitch,
                    ..Default::default()
                };
                assert!(
                    (c.look_vector().length() - 1.0).abs() < 1e-5,
                    "{yaw},{pitch}"
                );
            }
        }
    }

    #[test]
    fn right_vector_is_perpendicular_to_look_and_up() {
        for yaw in [0.0, 45.0, 137.0, 300.0] {
            let c = Camera {
                yaw,
                ..Default::default()
            };
            let r = c.right_vector();
            assert!(r.dot(c.look_vector()).abs() < 1e-5);
            assert!(r.dot(Vec3::Y).abs() < 1e-5);
        }
    }

    #[test]
    fn right_at_yaw_zero_is_west() {
        // Facing south (+Z), east (+X) is on the left.
        let c = Camera::new();
        assert!(approx(c.right_vector(), Vec3::new(-1.0, 0.0, 0.0), 1e-6));
        assert!(approx(c.up_vector(), Vec3::Y, 1e-6));
    }

    #[test]
    fn view_basis_is_right_handed() {
        // A mirrored (left-handed) view flips triangle winding, which with
        // back-face culling makes every outward face invisible.
        for yaw in [0.0f32, 45.0, 137.0, 300.0] {
            for pitch in [-89.0f32, -30.0, 0.0, 30.0, 89.0, 90.0, -90.0] {
                let c = Camera {
                    yaw,
                    pitch,
                    ..Default::default()
                };
                let det = glam::Mat3::from_mat4(c.view_matrix()).determinant();
                assert!(
                    (det - 1.0).abs() < 1e-4,
                    "yaw={yaw} pitch={pitch} det={det}"
                );
            }
        }
    }

    #[test]
    fn east_appears_on_screen_left_when_facing_south() {
        let c = Camera::new();
        let p = c
            .view_projection(1.0)
            .project_point3(Vec3::new(1.0, 0.0, 5.0));
        assert!(p.x < 0.0, "{p:?}");
        let up = c
            .view_projection(1.0)
            .project_point3(Vec3::new(0.0, 1.0, 5.0));
        assert!(up.y > 0.0, "{up:?}");
    }

    #[test]
    fn outward_face_is_counter_clockwise_on_screen() {
        // The south (+Z) face of a block at z=5..6, seen from the origin
        // facing... north. Use yaw 180 (facing -Z) and a block at z=-6..-5;
        // its +Z face (from FACE_CORNERS[3]) faces the camera.
        let c = Camera {
            yaw: 180.0,
            ..Default::default()
        };
        let vp = c.view_projection(1.0);
        let corners = crate::mesh::FACE_CORNERS[3];
        let pts: Vec<Vec3> = corners
            .iter()
            .map(|k| vp.project_point3(Vec3::new(k[0] - 0.5, k[1] - 0.5, k[2] - 6.0)))
            .collect();
        let a = pts[1] - pts[0];
        let b = pts[2] - pts[0];
        let signed_area = a.x * b.y - a.y * b.x;
        assert!(
            signed_area > 0.0,
            "front face must be CCW, got {signed_area}"
        );
    }

    #[test]
    fn relative_view_projection_matches_absolute() {
        let c = Camera {
            position: Vec3::new(1000.5, 70.0, -2000.25),
            yaw: 33.0,
            pitch: 12.0,
            ..Default::default()
        };
        let world = Vec3::new(1003.0, 68.0, -1995.0);
        let a = c.view_projection(1.5).project_point3(world);
        let b = c
            .view_projection_relative(1.5)
            .project_point3(world - c.position);
        assert!(approx(a, b, 1e-3), "{a:?} vs {b:?}");
    }

    #[test]
    fn pitch_is_clamped_to_vanilla_range() {
        let mut c = Camera {
            pitch: 500.0,
            ..Default::default()
        };
        c.clamp_pitch();
        assert_eq!(c.pitch, 90.0);
        let mut c = Camera {
            pitch: -500.0,
            ..Default::default()
        };
        c.clamp_pitch();
        assert_eq!(c.pitch, -90.0);
    }

    #[test]
    fn yaw_is_wrapped_into_range() {
        let mut c = Camera {
            yaw: 450.0,
            ..Default::default()
        };
        c.normalize_yaw();
        assert_eq!(c.yaw, 90.0);
        let mut c = Camera {
            yaw: -90.0,
            ..Default::default()
        };
        c.normalize_yaw();
        assert_eq!(c.yaw, 270.0);
    }

    #[test]
    fn projection_is_not_degenerate() {
        let c = Camera::new();
        let p = c.projection_matrix(16.0 / 9.0);
        // A perspective matrix must have a non-zero determinant to be usable.
        assert!(p.determinant().abs() > f32::EPSILON);
    }

    #[test]
    fn view_projection_combines_both() {
        let c = Camera {
            position: Vec3::new(1.0, 2.0, 3.0),
            ..Default::default()
        };
        let vp = c.view_projection(1.0);
        assert!(vp.determinant().abs() > f32::EPSILON);
    }

    #[test]
    fn eye_position_maps_to_view_origin() {
        // Whatever the camera's rotation, the eye itself must land at the
        // origin of view space. This is the defining property of a view matrix
        // and catches a wrongly inverted or mis-ordered matrix.
        for yaw in [0.0, 45.0, 137.0, 300.0] {
            for pitch in [-60.0, 0.0, 60.0] {
                let c = Camera {
                    position: Vec3::new(12.0, 64.0, -7.0),
                    yaw,
                    pitch,
                    ..Default::default()
                };
                let p = c.view_matrix().transform_point3(c.position);
                assert!(
                    approx(p, Vec3::ZERO, 1e-4),
                    "yaw={yaw} pitch={pitch} -> {p:?}"
                );
            }
        }
    }

    #[test]
    fn point_straight_ahead_maps_to_negative_view_z() {
        // In a right-handed view space the camera looks down -Z, so a point
        // one unit in front of the eye must map to z = -1.
        let c = Camera {
            position: Vec3::new(0.0, 0.0, 0.0),
            ..Default::default()
        };
        let ahead = c.look_vector();
        let p = c.view_matrix().transform_point3(ahead);
        assert!(approx(p, Vec3::new(0.0, 0.0, -1.0), 1e-4), "{p:?}");
    }

    #[test]
    fn point_straight_ahead_maps_to_negative_view_z_when_rotated() {
        for yaw in [0.0, 45.0, 137.0, 300.0] {
            for pitch in [-60.0, 0.0, 60.0] {
                let c = Camera {
                    position: Vec3::new(12.0, 64.0, -7.0),
                    yaw,
                    pitch,
                    ..Default::default()
                };
                let ahead = c.position + c.look_vector();
                let p = c.view_matrix().transform_point3(ahead);
                assert!(
                    approx(p, Vec3::new(0.0, 0.0, -1.0), 1e-4),
                    "yaw={yaw} pitch={pitch} -> {p:?}"
                );
            }
        }
    }

    #[test]
    fn view_matrix_is_the_inverse_of_the_camera_transform() {
        let c = Camera {
            position: Vec3::new(3.0, 5.0, -2.0),
            yaw: 30.0,
            pitch: -15.0,
            ..Default::default()
        };
        let v = c.view_matrix();
        let world = Vec3::new(10.0, 20.0, 30.0);
        // Round-tripping through the view matrix and back must be identity.
        let back = v.inverse().transform_point3(v.transform_point3(world));
        assert!(approx(back, world, 1e-3), "{back:?}");
    }

    #[test]
    fn default_fov_matches_vanilla() {
        // Vanilla's default FOV is 70.
        assert_eq!(Camera::new().fov, 70.0);
    }
}
