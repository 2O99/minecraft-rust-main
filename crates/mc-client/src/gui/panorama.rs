//! The blurred, slowly turning cube-map background of the main menu
//! (`GuiMainMenu.renderSkybox` as used by CheatBreaker's `MainMenuBase`).
//!
//! 1. The six faces are drawn 64 times into a 256×256 viewport from
//!    jittered eye positions with alpha `1/(i+1)`, a cheap box blur.
//! 2. Seven times, the viewport is copied into a linearly filtered texture
//!    and drawn back over itself three times with a horizontal offset.
//!    Because the copy is drawn with its axes swapped, successive passes
//!    blur alternately along both axes.
//! 3. The texture is stretched over the screen, cropped to the aspect.
//!
//! Textures copied from a framebuffer are addressed in GL's bottom-up
//! convention (`v = 0` is the bottom row); wgpu targets store the top row
//! first, so those lookups use `1 − v`.

use super::{Ctx, Pass};
use mc_render::{DrawList, Filter, TextureId};

pub const VIEWPORT: u32 = 256;

/// `rotationAngle`'s start value; incremented once per tick.
pub const START_ANGLE: i32 = 4100;

pub struct Panorama {
    faces: [TextureId; 6],
    viewport: TextureId,
    background: TextureId,
    /// `MainMenuBase.rotationAngle` (static in Java: shared by all menus).
    pub rotation: i32,
}

/// GL texture coordinate → wgpu, for textures filled from a framebuffer.
fn fb(u: f32, v: f32) -> [f32; 2] {
    [u, 1.0 - v]
}

impl Panorama {
    pub fn new(ctx: &mut Ctx, paths: [&str; 6]) -> Self {
        let faces = paths.map(|p| ctx.texture(p));
        let viewport =
            ctx.gpu
                .gui
                .create_target(ctx.gpu.device, VIEWPORT, VIEWPORT, Filter::Nearest);
        let background =
            ctx.gpu
                .gui
                .create_target(ctx.gpu.device, VIEWPORT, VIEWPORT, Filter::Linear);
        Panorama {
            faces,
            viewport,
            background,
            rotation: START_ANGLE,
        }
    }

    /// CheatBreaker's panorama (`client/panorama/0-5.png`).
    pub fn cheatbreaker(ctx: &mut Ctx) -> Self {
        Self::new(
            ctx,
            [
                "minecraft/client/panorama/0.png",
                "minecraft/client/panorama/1.png",
                "minecraft/client/panorama/2.png",
                "minecraft/client/panorama/3.png",
                "minecraft/client/panorama/4.png",
                "minecraft/client/panorama/5.png",
            ],
        )
    }

    /// Vanilla's (`textures/gui/title/background/panorama_0-5.png`).
    pub fn vanilla(ctx: &mut Ctx) -> Self {
        Self::new(
            ctx,
            [
                "minecraft/textures/gui/title/background/panorama_0.png",
                "minecraft/textures/gui/title/background/panorama_1.png",
                "minecraft/textures/gui/title/background/panorama_2.png",
                "minecraft/textures/gui/title/background/panorama_3.png",
                "minecraft/textures/gui/title/background/panorama_4.png",
                "minecraft/textures/gui/title/background/panorama_5.png",
            ],
        )
    }

    /// Free the render targets (the face textures stay cached).
    pub fn free(self, ctx: &mut Ctx) {
        ctx.gpu.gui.delete(self.viewport);
        ctx.gpu.gui.delete(self.background);
    }

    pub fn tick(&mut self) {
        self.rotation += 1;
    }

    /// Step 1: the jittered cube (`drawPanorama`).
    pub fn cube_list(&self, partial: f32) -> DrawList {
        let mut l = DrawList::new(VIEWPORT, VIEWPORT, 1.0, 1.0);
        l.perspective(120.0, 1.0, 0.05, 10.0);
        l.rotate(180.0, 1.0, 0.0, 0.0);
        l.rotate(90.0, 0.0, 0.0, 1.0);
        l.set_alpha_test(false);
        let angle = self.rotation as f32 + partial;
        let n = 8;
        for i in 0..n * n {
            l.push();
            let jx = ((i % n) as f32 / n as f32 - 0.5) / 64.0;
            let jy = ((i / n) as f32 / n as f32 - 0.5) / 64.0;
            l.translate(jx, jy, 0.0);
            l.rotate(
                mc_core::MathHelper::sin(angle / 400.0) * 25.0 + 20.0,
                1.0,
                0.0,
                0.0,
            );
            l.rotate(-angle * 0.392_405_06 * 0.254_838_7, 0.0, 1.0, 0.0);
            for (face, tex) in self.faces.iter().enumerate() {
                l.push();
                match face {
                    1 => l.rotate(90.0, 0.0, 1.0, 0.0),
                    2 => l.rotate(180.0, 0.0, 1.0, 0.0),
                    3 => l.rotate(-90.0, 0.0, 1.0, 0.0),
                    4 => l.rotate(90.0, 1.0, 0.0, 0.0),
                    5 => l.rotate(-90.0, 1.0, 0.0, 0.0),
                    _ => {}
                }
                l.bind(*tex);
                let a = (255 / (i + 1)) as f32 / 255.0;
                let c = [1.0, 1.0, 1.0, a];
                use glam::Vec3;
                l.quad3(
                    [
                        Vec3::new(-1.0, -1.0, 1.0),
                        Vec3::new(1.0, -1.0, 1.0),
                        Vec3::new(1.0, 1.0, 1.0),
                        Vec3::new(-1.0, 1.0, 1.0),
                    ],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    [c; 4],
                );
                l.pop();
            }
            l.pop();
            // glColorMask(true, true, true, false) after the first pass.
            l.set_write_alpha(false);
        }
        l
    }

    /// Step 2, one iteration (`rotateAndBlurSkybox`): draws `background`
    /// three times over the viewport. `w`, `h` are the screen's scaled size.
    pub fn blur_list(&self, w: f32, h: f32) -> DrawList {
        let mut l = DrawList::new(VIEWPORT, VIEWPORT, w, h);
        l.set_alpha_test(false);
        l.set_write_alpha(false);
        l.bind(self.background);
        let n = 3;
        for i in 0..n {
            let a = 1.0 / (i + 1) as f32;
            let o = (i - n / 2) as f32 / 256.0;
            l.quad(
                [[w, h], [w, 0.0], [0.0, 0.0], [0.0, h]],
                [
                    fb(0.0 + o, 1.0),
                    fb(1.0 + o, 1.0),
                    fb(1.0 + o, 0.0),
                    fb(0.0 + o, 0.0),
                ],
                [[1.0, 1.0, 1.0, a]; 4],
            );
        }
        l
    }

    /// Steps 1–2 as passes, then step 3 drawn into `screen`, whose
    /// coordinate space is `w × h` scaled units.
    pub fn render(
        &self,
        passes: &mut Vec<Pass>,
        screen: &mut DrawList,
        w: f32,
        h: f32,
        partial: f32,
    ) {
        passes.push(Pass::Draw {
            target: self.viewport,
            list: self.cube_list(partial),
            clear: Some([0.0, 0.0, 0.0, 1.0]),
        });
        for _ in 0..7 {
            passes.push(Pass::Copy {
                src: self.viewport,
                dst: self.background,
            });
            passes.push(Pass::Draw {
                target: self.viewport,
                list: self.blur_list(w, h),
                clear: None,
            });
        }
        // The last bound texture is the background copy taken before the
        // seventh blur draw; that is what the screen quad samples.
        let k = if w > h { 120.0 / w } else { 120.0 / h };
        let v6 = h * k / 256.0;
        let v7 = w * k / 256.0;
        screen.push();
        screen.set_alpha_test(false);
        screen.bind(self.background);
        screen.quad(
            [[0.0, h], [w, h], [w, 0.0], [0.0, 0.0]],
            [
                fb(0.5 - v6, 0.5 + v7),
                fb(0.5 - v6, 0.5 - v7),
                fb(0.5 + v6, 0.5 - v7),
                fb(0.5 + v6, 0.5 + v7),
            ],
            [[1.0; 4]; 4],
        );
        screen.bind(TextureId::WHITE);
        screen.set_alpha_test(true);
        screen.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy() -> Panorama {
        Panorama {
            faces: [
                TextureId(1),
                TextureId(2),
                TextureId(3),
                TextureId(4),
                TextureId(5),
                TextureId(6),
            ],
            viewport: TextureId(7),
            background: TextureId(8),
            rotation: START_ANGLE,
        }
    }

    #[test]
    fn cube_draws_64_jittered_passes_of_six_faces() {
        let l = dummy().cube_list(1.0);
        assert_eq!(l.vertices.len(), 64 * 6 * 6);
        // Only the first pass writes alpha.
        assert!(l.commands[0].write_alpha);
        assert!(l.commands.iter().skip(6).all(|c| !c.write_alpha));
        // Pass i has alpha 255/(i+1).
        assert_eq!(l.vertices[0].color >> 24, 255);
        assert_eq!(l.vertices[6 * 6].color >> 24, 127);
    }

    #[test]
    fn blur_covers_the_viewport_three_times() {
        let l = dummy().blur_list(427.0, 240.0);
        assert_eq!(l.vertices.len(), 18);
        for v in &l.vertices {
            assert!(v.position[0].abs() <= 1.0001 && v.position[1].abs() <= 1.0001);
        }
        assert_eq!(l.commands.len(), 1);
        assert!(!l.commands[0].write_alpha);
    }

    #[test]
    fn render_queues_one_cube_and_seven_blurs() {
        let p = dummy();
        let mut passes = Vec::new();
        let mut screen = DrawList::new(854, 480, 427.0, 240.0);
        p.render(&mut passes, &mut screen, 427.0, 240.0, 1.0);
        assert_eq!(passes.len(), 1 + 7 * 2);
        assert_eq!(screen.vertices.len(), 6);
        assert_eq!(screen.commands[0].texture, TextureId(8));
    }
}
