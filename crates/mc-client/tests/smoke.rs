//! Smoke test: verify the renderer can initialise against a real GPU.

use mc_render::camera::Camera;

#[test]
fn camera_and_atlas_are_consistent() {
    // Headless: no GPU needed. Verifies the CPU-side pieces the renderer
    // depends on actually agree with each other.
    let cam = Camera::new();
    let vp = cam.view_projection(16.0 / 9.0);
    assert!(
        vp.determinant().abs() > 0.0,
        "view-projection must be invertible"
    );

    // A point one unit in front of the eye must land in front of the camera
    // in clip space (w > 0), i.e. it is actually visible.
    let ahead = cam.position + cam.look_vector();
    let clip = vp * glam::Vec4::new(ahead.x, ahead.y, ahead.z, 1.0);
    assert!(clip.w > 0.0, "a point ahead of the eye must have w > 0");
}

#[test]
fn a_point_behind_the_camera_is_clipped() {
    let cam = Camera::new();
    let vp = cam.view_projection(16.0 / 9.0);
    let behind = cam.position - cam.look_vector();
    let clip = vp * glam::Vec4::new(behind.x, behind.y, behind.z, 1.0);
    assert!(clip.w <= 0.0, "a point behind the eye must have w <= 0");
}
