//! Immediate-mode 2D (and projected 3D) geometry for screens.
//!
//! Vanilla draws its GUI through the fixed-function pipeline: `glOrtho`,
//! a matrix stack, `glColor`, `GL_BLEND`, `glColorMask` and the
//! `Tessellator`. [`DrawList`] records the same operations: every vertex is
//! transformed on the CPU by the current matrix into clip space, and runs of
//! triangles sharing a texture and state become one [`DrawCmd`] for the GPU
//! backend (`gui_backend`).
//!
//! Coordinates follow the calling screen's convention (y down). The
//! projection maps them to the target, exactly as `glOrtho(0, w, h, 0, ..)`.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};

/// A texture registered with the GUI backend. `TextureId::WHITE` is a 1×1
/// opaque white texture, used for untextured drawing (`GL_TEXTURE_2D` off).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TextureId(pub u32);

impl TextureId {
    pub const WHITE: TextureId = TextureId(0);
}

/// One GUI vertex: clip-space position, texture coordinate and RGBA8 colour.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GuiVertex {
    pub position: [f32; 4],
    pub uv: [f32; 2],
    pub color: u32,
}

/// Blend state for a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Blend {
    /// `glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA)` for colour; with
    /// `OpenGlHelper.glBlendFunc(770, 771, 1, 0)` the alpha channel is
    /// written as the source alpha.
    #[default]
    Alpha,
    /// Blending disabled: the source replaces the destination.
    Replace,
    /// `GL_ONE_MINUS_DST_COLOR, GL_ZERO`: inverts what is underneath when
    /// drawn in white (half of `GL_LOGIC_OP` `OR_REVERSE`, used by text
    /// selection highlights).
    Invert,
    /// `GL_ONE, GL_ONE`: additive.
    Additive,
    /// `GL_ONE_MINUS_DST_COLOR, GL_ONE_MINUS_SRC_COLOR`: the crosshair,
    /// which inverts the scene behind its white pixels.
    Crosshair,
    /// `GL_SRC_COLOR, GL_ONE_MINUS_SRC_COLOR`: CheatBreaker's Crosshair
    /// with the pack's crosshair and "Vanilla Blending" off.
    SrcColor,
    /// `OpenGlHelper.glBlendFunc(GL_ZERO, GL_ONE_MINUS_SRC_COLOR, 1, 0)`:
    /// darkens what is underneath by the source colour
    /// (`GuiIngame.renderVignette`).
    Darken,
    /// `OpenGlHelper.glBlendFunc(0, 0, 0, 0)` under
    /// `glColorMask(false, false, false, true)`: the destination alpha
    /// becomes 0 and its colour stays (`RenderItem.renderItemIntoGUI`
    /// before the passes of a multi-pass item).
    ClearAlpha,
    /// `OpenGlHelper.glBlendFunc(GL_DST_ALPHA, GL_ONE, GL_ZERO, GL_ZERO)`:
    /// adds the source as far as the destination alpha reaches, and
    /// leaves the alpha 0 (`RenderItem.renderGlint`).
    DstAlphaAdd,
    /// `OpenGlHelper.glBlendFunc(GL_ONE_MINUS_DST_ALPHA, GL_ONE, GL_ZERO,
    /// GL_ZERO)`: adds the source where the destination alpha is not
    /// (`renderGlint` with CheatBreaker's Shiny Pots).
    InvDstAlphaAdd,
    /// `GL_DST_ALPHA, GL_ONE` keeping the alpha: adds the source as far as
    /// the destination alpha reaches. It stands in for `GL_EQUAL` depth
    /// where a model is drawn without a depth buffer (the enchantment
    /// glint on the inventory's player model).
    MaskedAdd,
}

/// A run of triangles drawn with one texture and one state.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawCmd {
    pub texture: TextureId,
    pub first: u32,
    pub count: u32,
    pub blend: Blend,
    /// `glColorMask(r, g, b, alpha)`: whether alpha is written.
    pub write_alpha: bool,
    /// Scissor rectangle in target pixels (x, y, w, h), top-left origin.
    pub scissor: Option<[u32; 4]>,
    /// `GL_ALPHA_TEST` with `glAlphaFunc(GL_GREATER, 0.1)`.
    pub alpha_test: bool,
}

/// Unpack a Java ARGB `int` colour.
pub fn argb(c: u32) -> [f32; 4] {
    [
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
        ((c >> 24) & 255) as f32 / 255.0,
    ]
}

fn pack_rgba(c: [f32; 4]) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    b(c[0]) | (b(c[1]) << 8) | (b(c[2]) << 16) | (b(c[3]) << 24)
}

thread_local! {
    static GUI_VERTICES: std::cell::RefCell<Vec<Vec<GuiVertex>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static GUI_COMMANDS: std::cell::RefCell<Vec<Vec<DrawCmd>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl Drop for DrawList {
    fn drop(&mut self) {
        crate::pool::give(&GUI_VERTICES, std::mem::take(&mut self.vertices));
        crate::pool::give(&GUI_COMMANDS, std::mem::take(&mut self.commands));
    }
}

/// Records GUI geometry for one render target.
#[derive(Debug, Clone)]
pub struct DrawList {
    pub vertices: Vec<GuiVertex>,
    pub commands: Vec<DrawCmd>,
    projection: Mat4,
    stack: Vec<Mat4>,
    matrix: Mat4,
    color: [f32; 4],
    texture: TextureId,
    blend: Blend,
    write_alpha: bool,
    scissor: Option<[u32; 4]>,
    alpha_test: bool,
    /// Target size in pixels.
    pub target: (u32, u32),
    /// `projection × matrix`, until either changes.
    mvp: Option<Mat4>,
}

/// Converts OpenGL clip space (z in −w..w) to wgpu's (z in 0..w).
const GL_TO_WGPU_Z: Mat4 = Mat4::from_cols(
    Vec4::new(1.0, 0.0, 0.0, 0.0),
    Vec4::new(0.0, 1.0, 0.0, 0.0),
    Vec4::new(0.0, 0.0, 0.5, 0.0),
    Vec4::new(0.0, 0.0, 0.5, 1.0),
);

impl DrawList {
    /// A list for a `target_w × target_h` pixel target whose coordinate
    /// space is `width × height` units (`glOrtho(0, width, height, 0, ..)`).
    pub fn new(target_w: u32, target_h: u32, width: f32, height: f32) -> Self {
        let mut l = DrawList {
            vertices: crate::pool::take(&GUI_VERTICES),
            commands: crate::pool::take(&GUI_COMMANDS),
            projection: Mat4::IDENTITY,
            stack: Vec::new(),
            matrix: Mat4::IDENTITY,
            color: [1.0; 4],
            texture: TextureId::WHITE,
            blend: Blend::Alpha,
            write_alpha: true,
            scissor: None,
            alpha_test: true,
            target: (target_w, target_h),
            mvp: None,
        };
        l.ortho(width, height);
        l
    }

    /// `glOrtho(0, w, h, 0, -1, 1)` and an identity modelview.
    pub fn ortho(&mut self, width: f32, height: f32) {
        self.projection =
            GL_TO_WGPU_Z * Mat4::orthographic_rh_gl(0.0, width, height, 0.0, -3000.0, 3000.0);
        self.matrix = Mat4::IDENTITY;
        self.mvp = None;
    }

    /// `gluPerspective(fovy, aspect, near, far)` and an identity modelview.
    pub fn perspective(&mut self, fovy_deg: f32, aspect: f32, near: f32, far: f32) {
        self.projection =
            GL_TO_WGPU_Z * Mat4::perspective_rh_gl(fovy_deg.to_radians(), aspect, near, far);
        self.matrix = Mat4::IDENTITY;
        self.mvp = None;
    }

    pub fn push(&mut self) {
        self.stack.push(self.matrix);
    }

    pub fn pop(&mut self) {
        if let Some(m) = self.stack.pop() {
            self.matrix = m;
            self.mvp = None;
        }
    }

    pub fn translate(&mut self, x: f32, y: f32, z: f32) {
        self.matrix *= Mat4::from_translation(Vec3::new(x, y, z));
        self.mvp = None;
    }

    pub fn scale(&mut self, x: f32, y: f32, z: f32) {
        self.matrix *= Mat4::from_scale(Vec3::new(x, y, z));
        self.mvp = None;
    }

    /// `glRotatef(angle, x, y, z)`.
    pub fn rotate(&mut self, deg: f32, x: f32, y: f32, z: f32) {
        let axis = Vec3::new(x, y, z);
        if axis.length_squared() > 0.0 {
            self.matrix *= Mat4::from_axis_angle(axis.normalize(), deg.to_radians());
            self.mvp = None;
        }
    }

    pub fn matrix(&self) -> Mat4 {
        self.matrix
    }

    /// `glColor4f`.
    pub fn set_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.color = [r, g, b, a];
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// `bindTexture`; `TextureId::WHITE` stands for an untextured draw.
    pub fn bind(&mut self, texture: TextureId) {
        self.texture = texture;
    }

    pub fn set_blend(&mut self, blend: Blend) {
        self.blend = blend;
    }

    pub fn blend(&self) -> Blend {
        self.blend
    }

    /// `glColorMask(true, true, true, alpha)`.
    pub fn set_write_alpha(&mut self, alpha: bool) {
        self.write_alpha = alpha;
    }

    pub fn write_alpha(&self) -> bool {
        self.write_alpha
    }

    /// `GL_ALPHA_TEST` on (the GUI default) or off.
    pub fn set_alpha_test(&mut self, on: bool) {
        self.alpha_test = on;
    }

    pub fn alpha_test(&self) -> bool {
        self.alpha_test
    }

    /// Scissor in target pixels, or `None` to disable `GL_SCISSOR_TEST`.
    pub fn set_scissor(&mut self, rect: Option<[u32; 4]>) {
        self.scissor = rect;
    }

    /// `projection × matrix`, the transform of every vertex.
    fn mvp(&mut self) -> Mat4 {
        *self
            .mvp
            .get_or_insert_with(|| self.projection * self.matrix)
    }

    /// One vertex through `mvp` (this [`mvp`](Self::mvp)), in a packed
    /// colour.
    #[inline]
    fn vertex(mvp: Mat4, p: Vec3, uv: [f32; 2], color: u32) -> GuiVertex {
        GuiVertex {
            position: (mvp * p.extend(1.0)).to_array(),
            uv,
            color,
        }
    }

    fn begin(&mut self, n: u32) {
        let first = self.vertices.len() as u32;
        if let Some(last) = self.commands.last_mut()
            && last.texture == self.texture
            && last.blend == self.blend
            && last.write_alpha == self.write_alpha
            && last.scissor == self.scissor
            && last.alpha_test == self.alpha_test
            && last.first + last.count == first
        {
            last.count += n;
            return;
        }
        self.commands.push(DrawCmd {
            texture: self.texture,
            first,
            count: n,
            blend: self.blend,
            write_alpha: self.write_alpha,
            scissor: self.scissor,
            alpha_test: self.alpha_test,
        });
    }

    /// One quad (`GL_QUADS` order) with per-vertex UV and colour multiplied
    /// by the current colour.
    pub fn quad3(&mut self, p: [Vec3; 4], uv: [[f32; 2]; 4], colors: [[f32; 4]; 4]) {
        let c = self.color;
        let tint = |k: [f32; 4]| pack_rgba([k[0] * c[0], k[1] * c[1], k[2] * c[2], k[3] * c[3]]);
        // Text and rectangles give every corner the same colour.
        let colors = if colors[1..].iter().all(|k| *k == colors[0]) {
            [tint(colors[0]); 4]
        } else {
            colors.map(tint)
        };
        let mvp = self.mvp();
        let v = [0, 1, 2, 3].map(|i| Self::vertex(mvp, p[i], uv[i], colors[i]));
        self.begin(6);
        self.vertices
            .extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
    }

    /// A 2D quad with vertices in `GL_QUADS` order.
    pub fn quad(&mut self, p: [[f32; 2]; 4], uv: [[f32; 2]; 4], colors: [[f32; 4]; 4]) {
        self.quad3(p.map(|q| Vec3::new(q[0], q[1], 0.0)), uv, colors);
    }

    /// A convex polygon fan (`GL_POLYGON` / `GL_TRIANGLE_FAN`), untextured
    /// texture coordinates set to 0.
    pub fn polygon(&mut self, points: &[[f32; 2]]) {
        if points.len() < 3 {
            return;
        }
        let c = pack_rgba(self.color);
        let mvp = self.mvp();
        let verts: Vec<GuiVertex> = points
            .iter()
            .map(|p| Self::vertex(mvp, Vec3::new(p[0], p[1], 0.0), [0.0, 0.0], c))
            .collect();
        self.begin(((points.len() - 2) * 3) as u32);
        for i in 1..verts.len() - 1 {
            self.vertices
                .extend_from_slice(&[verts[0], verts[i], verts[i + 1]]);
        }
    }

    /// Triangles (`GL_TRIANGLES`), coloured by the current colour.
    pub fn triangles(&mut self, verts: &[([f32; 2], [f32; 2])]) {
        let n = verts.len() / 3 * 3;
        if n == 0 {
            return;
        }
        let c = pack_rgba(self.color);
        let mvp = self.mvp();
        let out: Vec<GuiVertex> = verts[..n]
            .iter()
            .map(|(p, uv)| Self::vertex(mvp, Vec3::new(p[0], p[1], 0.0), *uv, c))
            .collect();
        self.begin(n as u32);
        self.vertices.extend(out);
    }

    // --- Gui helpers --------------------------------------------------------

    /// `Gui.drawRect`: a flat ARGB rectangle (corners in any order).
    pub fn rect(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32) {
        let (l, r) = (x1.min(x2), x1.max(x2));
        let (t, b) = (y1.min(y2), y1.max(y2));
        let saved = (self.texture, self.color);
        self.texture = TextureId::WHITE;
        self.color = [1.0; 4];
        let c = argb(color);
        self.quad([[l, b], [r, b], [r, t], [l, t]], [[0.0; 2]; 4], [c; 4]);
        (self.texture, self.color) = saved;
    }

    /// `Gui.drawGradientRect`: `top` colour at y1, `bottom` colour at y2.
    pub fn gradient_rect(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, top: u32, bottom: u32) {
        // drawGradientRect turns GL_ALPHA_TEST off for its own quad.
        let saved = (self.texture, self.color, self.alpha_test);
        self.texture = TextureId::WHITE;
        self.color = [1.0; 4];
        self.alpha_test = false;
        let (t, b) = (argb(top), argb(bottom));
        self.quad(
            [[x2, y1], [x1, y1], [x1, y2], [x2, y2]],
            [[0.0; 2]; 4],
            [t, t, b, b],
        );
        (self.texture, self.color, self.alpha_test) = saved;
    }

    /// A textured rectangle with UVs `u1..u2`, `v1..v2` in the current colour.
    #[allow(clippy::too_many_arguments)] // Tessellator UV quad
    pub fn textured(&mut self, x: f32, y: f32, w: f32, h: f32, u1: f32, v1: f32, u2: f32, v2: f32) {
        self.quad(
            [[x, y + h], [x + w, y + h], [x + w, y], [x, y]],
            [[u1, v2], [u2, v2], [u2, v1], [u1, v1]],
            [[1.0; 4]; 4],
        );
    }

    /// `Gui.drawTexturedModalRect` on a 256×256 texture.
    pub fn textured_modal(&mut self, x: f32, y: f32, u: f32, v: f32, w: f32, h: f32) {
        let k = 1.0 / 256.0;
        self.textured(x, y, w, h, u * k, v * k, (u + w) * k, (v + h) * k);
    }

    /// `Gui.drawModalRectWithCustomSizedTexture`.
    #[allow(clippy::too_many_arguments)]
    pub fn textured_sized(
        &mut self,
        x: f32,
        y: f32,
        u: f32,
        v: f32,
        w: f32,
        h: f32,
        tw: f32,
        th: f32,
    ) {
        self.textured(x, y, w, h, u / tw, v / th, (u + w) / tw, (v + h) / th);
    }

    /// Project a point through the current matrices to target pixels.
    pub fn to_pixels(&self, x: f32, y: f32) -> (f32, f32) {
        let c = self.projection * self.matrix * Vec4::new(x, y, 0.0, 1.0);
        let (nx, ny) = (c.x / c.w, c.y / c.w);
        (
            (nx * 0.5 + 0.5) * self.target.0 as f32,
            (0.5 - ny * 0.5) * self.target.1 as f32,
        )
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// Drop all recorded geometry, keeping the projection.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.commands.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_unpacks_java_colours() {
        assert_eq!(argb(0xFFFFFFFF), [1.0; 4]);
        let c = argb(0x2F000000);
        assert_eq!(&c[..3], &[0.0; 3]);
        assert!((c[3] - 47.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn ortho_maps_corners_to_clip_space() {
        let mut l = DrawList::new(854, 480, 427.0, 240.0);
        l.rect(0.0, 0.0, 427.0, 240.0, 0xFF000000);
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4;
        let ps: Vec<_> = l
            .vertices
            .iter()
            .map(|v| (v.position[0], v.position[1]))
            .collect();
        assert!(
            ps.iter().any(|p| near(*p, (-1.0, 1.0))),
            "top-left is NDC (-1, 1): {ps:?}"
        );
        assert!(ps.iter().any(|p| near(*p, (1.0, -1.0))));
        assert!(near(l.to_pixels(427.0, 240.0), (854.0, 480.0)));
    }

    #[test]
    fn same_state_draws_merge_into_one_command() {
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        l.rect(0.0, 0.0, 1.0, 1.0, 0xFFFFFFFF);
        l.rect(2.0, 2.0, 3.0, 3.0, 0xFF00FF00);
        assert_eq!(l.commands.len(), 1);
        assert_eq!(l.commands[0].count, 12);
        l.bind(TextureId(3));
        l.textured(0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0);
        l.set_write_alpha(false);
        l.textured(0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0);
        assert_eq!(l.commands.len(), 3);
        assert_eq!(l.vertices.len(), 24);
    }

    #[test]
    fn matrix_stack_translates_and_restores() {
        let mut l = DrawList::new(100, 100, 100.0, 100.0);
        l.push();
        l.translate(10.0, 20.0, 0.0);
        l.scale(0.5, 0.5, 1.0);
        let near =
            |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3;
        assert!(near(l.to_pixels(20.0, 20.0), (20.0, 30.0)));
        l.pop();
        assert!(near(l.to_pixels(20.0, 20.0), (20.0, 20.0)));
    }

    #[test]
    fn colour_multiplies_vertex_colours() {
        let mut l = DrawList::new(10, 10, 10.0, 10.0);
        l.set_color(1.0, 1.0, 1.0, 0.5);
        l.bind(TextureId(1));
        l.textured(0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0);
        assert_eq!(l.vertices[0].color >> 24, 128);
        // drawRect ignores and restores the current colour.
        l.rect(0.0, 0.0, 1.0, 1.0, 0xFF0000FF);
        assert_eq!(l.vertices.last().unwrap().color, 0xFFFF0000);
        assert_eq!(l.color()[3], 0.5);
    }

    #[test]
    fn gradient_rect_colours_top_and_bottom() {
        let mut l = DrawList::new(10, 10, 10.0, 10.0);
        l.gradient_rect(0.0, 0.0, 10.0, 10.0, 0xFFFF0000, 0xFF0000FF);
        for v in &l.vertices {
            let top = v.position[1] > 0.0;
            assert_eq!(v.color, if top { 0xFF0000FF } else { 0xFFFF0000 });
        }
    }

    #[test]
    fn polygon_is_a_triangle_fan() {
        let mut l = DrawList::new(10, 10, 10.0, 10.0);
        l.polygon(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [-1.0, 0.5]]);
        assert_eq!(l.vertices.len(), 9);
    }

    #[test]
    fn perspective_projects_into_wgpu_depth_range() {
        let mut l = DrawList::new(256, 256, 256.0, 256.0);
        l.perspective(120.0, 1.0, 0.05, 10.0);
        l.bind(TextureId(1));
        l.quad3(
            [
                Vec3::new(-1.0, -1.0, -1.0),
                Vec3::new(1.0, -1.0, -1.0),
                Vec3::new(1.0, 1.0, -1.0),
                Vec3::new(-1.0, 1.0, -1.0),
            ],
            [[0.0; 2]; 4],
            [[1.0; 4]; 4],
        );
        for v in &l.vertices {
            let [_, _, z, w] = v.position;
            assert!(z >= 0.0 && z <= w, "z {z} w {w}");
        }
    }
}
