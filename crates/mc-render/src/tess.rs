//! Immediate-mode world geometry: vanilla's `Tessellator` together with the
//! fixed-function state it draws under.
//!
//! Entities, held items, particles, the block outline and the block-damage
//! overlay are all drawn in vanilla by pushing vertices through the GL
//! matrix stack with lighting, the lightmap and fog applied per vertex.
//! [`Tess`] records the same calls: every vertex is transformed on the CPU
//! by the current modelview and projection, lit by the two
//! `RenderHelper.enableStandardItemLighting` lights, multiplied by the
//! lightmap colour and given its fog factor. Runs of triangles sharing a
//! texture and state become one [`TessCmd`] for [`TessRenderer`], which
//! draws them against the world's depth buffer.

use crate::gui::TextureId;
use crate::gui_backend::GuiRenderer;
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3, Vec4};
use std::collections::HashMap;

/// One vertex: clip-space position, texture coordinate, lit colour and the
/// fog colour with the fog factor in its alpha (1 = no fog).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct TessVertex {
    pub position: [f32; 4],
    pub uv: [f32; 2],
    pub color: u32,
    pub fog: u32,
}

/// `glBlendFunc` settings used by the world renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TessBlend {
    /// `GL_BLEND` disabled.
    #[default]
    None,
    /// `GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA`
    Alpha,
    /// `GL_DST_COLOR, GL_SRC_COLOR` (774, 768): the block-damage overlay,
    /// which darkens and lightens what is under it (and OptiFine's
    /// `overlay` sky blend).
    Crack,
    /// `GL_SRC_ALPHA, GL_ONE`: adds light (`RenderLightningBolt`).
    Additive,
    /// `GL_ONE_MINUS_DST_COLOR, GL_ZERO`: OptiFine's `subtract` sky blend
    /// (`Blender.setupBlend`).
    Subtract,
    /// `GL_DST_COLOR, GL_ONE_MINUS_SRC_ALPHA`: OptiFine's `multiply`.
    Multiply,
    /// `GL_ONE, GL_ONE`: OptiFine's `dodge`.
    Dodge,
    /// `GL_ZERO, GL_ONE_MINUS_SRC_COLOR`: OptiFine's `burn`.
    Burn,
    /// `GL_ONE, GL_ONE_MINUS_SRC_COLOR`: OptiFine's `screen`.
    Screen,
    /// `GL_SRC_COLOR, GL_ONE` (`OpenGlHelper.glBlendFunc(768, 1, 1, 0)`):
    /// the enchantment glint, its colour squared and added. Where vanilla
    /// sets it with `GL11.glBlendFunc` (dropped items, armor) only the
    /// alpha written differs, which nothing in the world reads.
    Glint,
}

/// `glAlphaFunc(GL_GREATER, ref)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AlphaTest {
    /// `GL_ALPHA_TEST` disabled.
    Off,
    /// Reference 0.1, the world default.
    #[default]
    Default,
    /// Reference 1/255 (particles and translucent models).
    Min,
}

/// The GL state a run of triangles is drawn under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TessState {
    pub blend: TessBlend,
    /// `GL_DEPTH_TEST`
    pub depth_test: bool,
    /// `glDepthMask`
    pub depth_write: bool,
    /// `GL_CULL_FACE`
    pub cull: bool,
    pub alpha_test: AlphaTest,
    /// `glPolygonOffset(-3, -3)` with `GL_POLYGON_OFFSET_FILL`.
    pub polygon_offset: bool,
    /// `glDepthFunc(GL_EQUAL)` instead of `GL_LEQUAL`.
    pub depth_equal: bool,
    /// `glColorMask(true, true, true, true)`; off, only depth is written
    /// (the first pass of `renderCloudsFancy`).
    pub color_write: bool,
}

impl Default for TessState {
    fn default() -> Self {
        TessState {
            blend: TessBlend::None,
            depth_test: true,
            depth_write: true,
            cull: true,
            alpha_test: AlphaTest::Default,
            polygon_offset: false,
            depth_equal: false,
            color_write: true,
        }
    }
}

impl TessState {
    /// The state as a pipeline sees it: without the depth test, depth
    /// writes and the depth function make no difference.
    fn pipeline_key(self) -> TessState {
        if self.depth_test {
            self
        } else {
            TessState {
                depth_write: false,
                depth_equal: false,
                ..self
            }
        }
    }
}

/// The states built when the renderer starts rather than when they are
/// first drawn: Direct3D 12 compiles a pipeline's shaders as it is created
/// (3–4 ms each on an RTX 5060), a hitch the first time a state turned up.
/// Every blend, depth, culling and alpha test combination, then cracks
/// (`drawBlockDamageTexture`), the hurt tint over a model, the depth-only
/// first pass of fancy clouds, the custom sky's blends (`renderSky`'s
/// state: no depth writes, no alpha test) and the enchantment glint over
/// items (depth writes on) and armor (off).
fn common_states() -> Vec<TessState> {
    let mut states = Vec::new();
    for blend in [
        TessBlend::None,
        TessBlend::Alpha,
        TessBlend::Crack,
        TessBlend::Additive,
    ] {
        for (depth_test, depth_write) in [(true, true), (true, false), (false, false)] {
            for cull in [true, false] {
                for alpha_test in [AlphaTest::Off, AlphaTest::Default, AlphaTest::Min] {
                    states.push(TessState {
                        blend,
                        depth_test,
                        depth_write,
                        cull,
                        alpha_test,
                        ..TessState::default()
                    });
                }
            }
        }
    }
    states.push(TessState {
        blend: TessBlend::Crack,
        depth_write: false,
        cull: false,
        polygon_offset: true,
        ..TessState::default()
    });
    for depth_write in [true, false] {
        states.push(TessState {
            blend: TessBlend::Alpha,
            depth_write,
            cull: false,
            alpha_test: AlphaTest::Off,
            depth_equal: true,
            ..TessState::default()
        });
    }
    states.push(TessState {
        blend: TessBlend::Alpha,
        cull: false,
        color_write: false,
        ..TessState::default()
    });
    for blend in [
        TessBlend::Subtract,
        TessBlend::Multiply,
        TessBlend::Dodge,
        TessBlend::Burn,
        TessBlend::Screen,
    ] {
        states.push(TessState {
            blend,
            depth_write: false,
            alpha_test: AlphaTest::Off,
            ..TessState::default()
        });
    }
    for depth_write in [true, false] {
        states.push(TessState {
            blend: TessBlend::Glint,
            depth_write,
            cull: false,
            depth_equal: true,
            ..TessState::default()
        });
    }
    states
}

/// A run of triangles drawn with one texture and one state.
#[derive(Debug, Clone, PartialEq)]
pub struct TessCmd {
    pub texture: TextureId,
    pub first: u32,
    pub count: u32,
    pub state: TessState,
}

/// `GL_FOG_MODE` with its parameters, as `EntityRenderer.setupFog` sets
/// them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FogMode {
    /// `GL_LINEAR` from `GL_FOG_START` to `GL_FOG_END`.
    Linear { start: f32, end: f32 },
    /// `GL_EXP` with `GL_FOG_DENSITY` (under water and lava).
    Exp { density: f32 },
}

impl FogMode {
    /// The fraction of a colour left at fog coordinate `d` (1 = no fog),
    /// clamped as GL clamps it.
    pub fn factor(self, d: f32) -> f32 {
        match self {
            FogMode::Linear { start, end } => {
                ((end - d) / (end - start).max(1.0e-4)).clamp(0.0, 1.0)
            }
            FogMode::Exp { density } => (-density * d).exp().clamp(0.0, 1.0),
        }
    }
}

/// `GL_FOG`: its colour, mode and `GL_FOG_DISTANCE_MODE_NV`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fog {
    pub color: [f32; 3],
    pub mode: FogMode,
    /// `GL_EYE_RADIAL_NV` (OptiFine's Fancy fog): the distance from the
    /// eye. Otherwise the depth along the view (`GL_EYE_PLANE_ABSOLUTE_NV`,
    /// Fast fog and GL's default).
    pub radial: bool,
}

impl Fog {
    /// The fog coordinate of an eye-space point.
    pub fn coordinate(&self, eye: Vec3) -> f32 {
        if self.radial {
            eye.length()
        } else {
            eye.z.abs()
        }
    }

    /// The fraction of the colour left at an eye-space point.
    pub fn factor(&self, eye: Vec3) -> f32 {
        self.mode.factor(self.coordinate(eye))
    }
}

/// `RenderHelper`'s two light directions (`field_82884_b`, `field_82885_c`).
pub fn standard_light_dirs() -> [Vec3; 2] {
    [
        Vec3::new(0.2, 1.0, -0.7).normalize(),
        Vec3::new(-0.2, 1.0, 0.7).normalize(),
    ]
}

fn pack(c: [f32; 4]) -> u32 {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    b(c[0]) | (b(c[1]) << 8) | (b(c[2]) << 16) | (b(c[3]) << 24)
}

/// A vertex's fog with `GL_FOG` off: no fog colour, factor 1.
const NO_FOG: u32 = 0xFF00_0000;

/// What [`Tess`] works out from its matrices, kept until they change:
/// rebuilding them for every quad cost more than the vertices themselves.
#[derive(Debug, Clone, Copy, Default)]
struct Derived {
    /// `projection × modelview`.
    mvp: Option<Mat4>,
    /// The normal matrix, `(M⁻¹)ᵀ` of the modelview's upper 3×3, with the
    /// length of `M⁻¹`'s third row (`GL_RESCALE_NORMAL`'s divisor).
    normal_matrix: Option<(Mat3, f32)>,
    /// The current normal in eye space, with the
    /// [`rescale_normal`](Tess::rescale_normal) it was worked out for.
    eye_normal: Option<(Vec3, bool)>,
}

/// Converts OpenGL clip space (z in −w..w) to wgpu's (z in 0..w).
const GL_TO_WGPU_Z: Mat4 = Mat4::from_cols(
    Vec4::new(1.0, 0.0, 0.0, 0.0),
    Vec4::new(0.0, 1.0, 0.0, 0.0),
    Vec4::new(0.0, 0.0, 0.5, 0.0),
    Vec4::new(0.0, 0.0, 0.5, 1.0),
);

thread_local! {
    static TESS_VERTICES: std::cell::RefCell<Vec<Vec<TessVertex>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static TESS_COMMANDS: std::cell::RefCell<Vec<Vec<TessCmd>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

impl Drop for Tess {
    fn drop(&mut self) {
        crate::pool::give(&TESS_VERTICES, std::mem::take(&mut self.vertices));
        crate::pool::give(&TESS_COMMANDS, std::mem::take(&mut self.commands));
    }
}

/// Records world geometry for one frame.
#[derive(Debug, Clone)]
pub struct Tess {
    pub vertices: Vec<TessVertex>,
    pub commands: Vec<TessCmd>,
    projection: Mat4,
    modelview: Mat4,
    stack: Vec<Mat4>,
    color: [f32; 4],
    texture: TextureId,
    pub state: TessState,
    /// The eye-space directions of `GL_LIGHT0` / `GL_LIGHT1`, while
    /// `GL_LIGHTING` is on.
    lighting: Option<[Vec3; 2]>,
    normal: Vec3,
    /// The lightmap colour (`OpenGlHelper.setLightmapTextureCoords`).
    brightness: [f32; 3],
    fog: Option<Fog>,
    /// Target size in pixels (for line widths).
    pub target: (u32, u32),
    /// When set, the eye-space normal of every quad and line in order, for
    /// a caller that sorts the geometry itself (lines get a zero normal).
    pub quad_normals: Option<Vec<Vec3>>,
    /// `GL_RESCALE_NORMAL` in place of normalizing: a normal keeps the
    /// length it was given relative to the modelview's scale (the short
    /// normals of `RenderArrow`).
    pub rescale_normal: bool,
    /// `glCullFace(GL_FRONT)` for a mirrored model: quads are wound the
    /// other way, so culling keeps the faces that point out of it.
    pub cull_front: bool,
    derived: Derived,
}

impl Tess {
    pub fn new(target_w: u32, target_h: u32) -> Self {
        Tess {
            vertices: crate::pool::take(&TESS_VERTICES),
            commands: crate::pool::take(&TESS_COMMANDS),
            projection: Mat4::IDENTITY,
            modelview: Mat4::IDENTITY,
            stack: Vec::new(),
            color: [1.0; 4],
            texture: TextureId::WHITE,
            state: TessState::default(),
            lighting: None,
            normal: Vec3::Z,
            brightness: [1.0; 3],
            fog: None,
            target: (target_w.max(1), target_h.max(1)),
            quad_normals: None,
            rescale_normal: false,
            cull_front: false,
            derived: Derived::default(),
        }
    }

    /// The modelview changed: everything worked out from it is stale.
    fn modelview_changed(&mut self) {
        self.derived = Derived::default();
    }

    /// `projection × modelview`, the transform of every vertex.
    fn mvp(&mut self) -> Mat4 {
        *self
            .derived
            .mvp
            .get_or_insert_with(|| self.projection * self.modelview)
    }

    /// The current normal in eye space: normalized (`GL_NORMALIZE`), or
    /// with [`rescale_normal`](Self::rescale_normal) scaled by
    /// `1 / |third row of M⁻¹|` as `GL_RESCALE_NORMAL` scales it.
    fn eye_normal(&mut self) -> Vec3 {
        if let Some((n, rescale)) = self.derived.eye_normal
            && rescale == self.rescale_normal
        {
            return n;
        }
        let (matrix, row_len) = *self.derived.normal_matrix.get_or_insert_with(|| {
            let inverse = Mat3::from_mat4(self.modelview).inverse();
            let row = Vec3::new(inverse.x_axis.z, inverse.y_axis.z, inverse.z_axis.z);
            (inverse.transpose(), row.length())
        });
        let n = matrix * self.normal;
        let n = if self.rescale_normal {
            if row_len > 0.0 { n / row_len } else { n }
        } else {
            n.normalize_or_zero()
        };
        self.derived.eye_normal = Some((n, self.rescale_normal));
        n
    }

    fn record_normal(&mut self, n: Vec3) {
        if let Some(normals) = self.quad_normals.as_mut() {
            normals.push(n);
        }
    }

    /// `gluPerspective(fovy, aspect, near, far)` as the projection.
    pub fn perspective(&mut self, fovy_deg: f32, aspect: f32, near: f32, far: f32) {
        self.projection =
            GL_TO_WGPU_Z * Mat4::perspective_rh_gl(fovy_deg.to_radians(), aspect, near, far);
        self.derived.mvp = None;
    }

    /// `glOrtho(left, right, bottom, top, near, far)` as the projection.
    pub fn ortho(&mut self, left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) {
        self.projection =
            GL_TO_WGPU_Z * Mat4::orthographic_rh_gl(left, right, bottom, top, near, far);
        self.derived.mvp = None;
    }

    /// The projection, in wgpu clip space.
    pub fn projection(&self) -> Mat4 {
        self.projection
    }

    /// `glLoadIdentity` on the modelview.
    pub fn load_identity(&mut self) {
        self.modelview = Mat4::IDENTITY;
        self.modelview_changed();
    }

    pub fn modelview(&self) -> Mat4 {
        self.modelview
    }

    pub fn set_modelview(&mut self, m: Mat4) {
        self.modelview = m;
        self.modelview_changed();
    }

    pub fn push(&mut self) {
        self.stack.push(self.modelview);
    }

    pub fn pop(&mut self) {
        if let Some(m) = self.stack.pop() {
            self.modelview = m;
            self.modelview_changed();
        }
    }

    pub fn translate(&mut self, x: f32, y: f32, z: f32) {
        self.modelview *= Mat4::from_translation(Vec3::new(x, y, z));
        // A translation leaves the upper 3×3, and so the normals, alone.
        self.derived.mvp = None;
    }

    pub fn scale(&mut self, x: f32, y: f32, z: f32) {
        self.modelview *= Mat4::from_scale(Vec3::new(x, y, z));
        self.modelview_changed();
    }

    /// `glRotatef(angle, x, y, z)`.
    pub fn rotate(&mut self, deg: f32, x: f32, y: f32, z: f32) {
        let axis = Vec3::new(x, y, z);
        if axis.length_squared() > 0.0 {
            self.modelview *= Mat4::from_axis_angle(axis.normalize(), deg.to_radians());
            self.modelview_changed();
        }
    }

    /// `glColor4f`
    pub fn set_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.color = [r, g, b, a];
    }

    pub fn color(&self) -> [f32; 4] {
        self.color
    }

    /// `bindTexture`; `TextureId::WHITE` stands for `GL_TEXTURE_2D` off.
    pub fn bind(&mut self, texture: TextureId) {
        self.texture = texture;
    }

    pub fn texture(&self) -> TextureId {
        self.texture
    }

    /// `RenderHelper.enableStandardItemLighting`: the light directions are
    /// fixed in eye space by the modelview current at the call, as
    /// `glLight(GL_POSITION)` does.
    pub fn enable_standard_item_lighting(&mut self) {
        let m = Mat3::from_mat4(self.modelview);
        let d = standard_light_dirs();
        self.lighting = Some([(m * d[0]).normalize(), (m * d[1]).normalize()]);
    }

    /// `RenderHelper.disableStandardItemLighting`
    pub fn disable_lighting(&mut self) {
        self.lighting = None;
    }

    pub fn lighting_enabled(&self) -> bool {
        self.lighting.is_some()
    }

    /// The current light directions (eye space), to restore after drawing
    /// something unlit: `glDisable(GL_LIGHTING)` … `glEnable(GL_LIGHTING)`
    /// keeps the lights where they were set.
    pub fn lighting(&self) -> Option<[Vec3; 2]> {
        self.lighting
    }

    pub fn set_lighting(&mut self, lighting: Option<[Vec3; 2]>) {
        self.lighting = lighting;
    }

    /// `glNormal3f` / `Tessellator.setNormal`
    pub fn set_normal(&mut self, x: f32, y: f32, z: f32) {
        let normal = Vec3::new(x, y, z);
        if normal != self.normal {
            self.normal = normal;
            self.derived.eye_normal = None;
        }
    }

    /// The lightmap colour multiplied into every vertex
    /// (`setLightmapTextureCoords` / `Tessellator.setBrightness`).
    pub fn set_brightness(&mut self, rgb: [f32; 3]) {
        self.brightness = rgb;
    }

    pub fn brightness(&self) -> [f32; 3] {
        self.brightness
    }

    /// `GL_FOG` parameters, or `None` for `glDisable(GL_FOG)`.
    pub fn set_fog(&mut self, fog: Option<Fog>) {
        self.fog = fog;
    }

    /// The vertex colour after `GL_LIGHTING` and the lightmap.
    fn shade(&mut self, color: [f32; 4]) -> [f32; 4] {
        let mut c = color;
        if let Some(lights) = self.lighting {
            // GL_NORMALIZE / GL_RESCALE_NORMAL: unit normals in eye space.
            let n = self.eye_normal();
            // Ambient 0.4 plus two diffuse lights of 0.6, clamped per channel.
            let k =
                (0.4 + 0.6 * n.dot(lights[0]).max(0.0) + 0.6 * n.dot(lights[1]).max(0.0)).min(1.0);
            c[0] *= k;
            c[1] *= k;
            c[2] *= k;
        }
        [
            c[0] * self.brightness[0],
            c[1] * self.brightness[1],
            c[2] * self.brightness[2],
            c[3],
        ]
    }

    /// One vertex through `mvp` (this [`mvp`](Self::mvp)), in a packed
    /// colour.
    #[inline]
    fn vertex(&self, mvp: Mat4, p: Vec3, uv: [f32; 2], color: u32) -> TessVertex {
        let p = p.extend(1.0);
        let fog = match self.fog {
            Some(f) => {
                let eye = self.modelview * p;
                pack([f.color[0], f.color[1], f.color[2], f.factor(eye.truncate())])
            }
            None => NO_FOG,
        };
        TessVertex {
            position: (mvp * p).to_array(),
            uv,
            color,
            fog,
        }
    }

    fn begin(&mut self, n: u32) {
        let first = self.vertices.len() as u32;
        if let Some(last) = self.commands.last_mut()
            && last.texture == self.texture
            && last.state == self.state
            && last.first + last.count == first
        {
            last.count += n;
            return;
        }
        self.commands.push(TessCmd {
            texture: self.texture,
            first,
            count: n,
            state: self.state,
        });
    }

    /// One quad in `GL_QUADS` vertex order, in the current colour.
    pub fn quad(&mut self, p: [Vec3; 4], uv: [[f32; 2]; 4]) {
        let c = pack(self.shade(self.color));
        let mvp = self.mvp();
        let v = [0, 1, 2, 3].map(|i| self.vertex(mvp, p[i], uv[i], c));
        if self.quad_normals.is_some() {
            let n = self.eye_normal();
            self.record_normal(n);
        }
        self.begin(6);
        if self.cull_front {
            self.vertices
                .extend_from_slice(&[v[0], v[2], v[1], v[0], v[3], v[2]]);
        } else {
            self.vertices
                .extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
        }
    }

    /// The quads of `range` (vertices recorded earlier) once more, in the
    /// current state, texture and colour, as they came out: their positions,
    /// texture coordinates and fog. Returns where the copies start, for
    /// [`Self::vertices`] edits such as a texture matrix.
    ///
    /// For a second pass over the same geometry (the enchantment glint over
    /// a model), which `GL_EQUAL` needs in the very same positions: the
    /// copies are those, without working them out again. Only without
    /// lighting, whose colour would depend on each quad's normal, and while
    /// no quad normals are kept; `None` otherwise, for the caller to draw
    /// the geometry again.
    pub fn replay_quads(&mut self, range: std::ops::Range<usize>) -> Option<usize> {
        if self.lighting.is_some()
            || self.quad_normals.is_some()
            || range.end > self.vertices.len()
            || range.start > range.end
        {
            return None;
        }
        let start = self.vertices.len();
        let c = pack(self.shade(self.color));
        self.begin((range.end - range.start) as u32);
        self.vertices.extend_from_within(range);
        for v in &mut self.vertices[start..] {
            v.color = c;
        }
        Some(start)
    }

    /// One quad with a colour per vertex, each multiplied by the current
    /// colour (`Tessellator.setColorRGBA_F` between vertices).
    pub fn quad_colored(&mut self, p: [Vec3; 4], uv: [[f32; 2]; 4], colors: [[f32; 4]; 4]) {
        let k = self.color;
        let c =
            colors.map(|c| pack(self.shade([c[0] * k[0], c[1] * k[1], c[2] * k[2], c[3] * k[3]])));
        let mvp = self.mvp();
        let v = [0, 1, 2, 3].map(|i| self.vertex(mvp, p[i], uv[i], c[i]));
        if self.quad_normals.is_some() {
            let n = self.eye_normal();
            self.record_normal(n);
        }
        self.begin(6);
        self.vertices
            .extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
    }

    /// One `GL_LINES` segment of `glLineWidth(width)` pixels, as a quad
    /// widened in screen space.
    pub fn line(&mut self, a: Vec3, b: Vec3, width: f32) {
        let mvp = self.mvp();
        let mut ca = mvp * a.extend(1.0);
        let mut cb = mvp * b.extend(1.0);
        // Clip against the near plane (w > 0).
        const NEAR_W: f32 = 1.0e-3;
        if ca.w < NEAR_W && cb.w < NEAR_W {
            return;
        }
        if ca.w < NEAR_W {
            let t = (NEAR_W - ca.w) / (cb.w - ca.w);
            ca += (cb - ca) * t;
        } else if cb.w < NEAR_W {
            let t = (NEAR_W - cb.w) / (ca.w - cb.w);
            cb += (ca - cb) * t;
        }
        let (w, h) = (self.target.0 as f32, self.target.1 as f32);
        let na = Vec3::new(ca.x / ca.w, ca.y / ca.w, 0.0);
        let nb = Vec3::new(cb.x / cb.w, cb.y / cb.w, 0.0);
        // Direction in pixels, then the perpendicular back in NDC.
        let d = Vec3::new((nb.x - na.x) * w, (nb.y - na.y) * h, 0.0);
        let len = d.length();
        if len < 1.0e-6 {
            return;
        }
        let px = Vec3::new(-d.y / len, d.x / len, 0.0) * (width * 0.5);
        let off = Vec3::new(px.x * 2.0 / w, px.y * 2.0 / h, 0.0);
        let color = pack(self.shade(self.color));
        // GL_FOG at each end.
        let fog_at = |p: Vec3| match self.fog {
            Some(f) => {
                let eye = (self.modelview * p.extend(1.0)).truncate();
                pack([f.color[0], f.color[1], f.color[2], f.factor(eye)])
            }
            None => NO_FOG,
        };
        let (fog_a, fog_b) = (fog_at(a), fog_at(b));
        let make = |c: Vec4, sign: f32, fog: u32| TessVertex {
            position: [c.x + off.x * sign * c.w, c.y + off.y * sign * c.w, c.z, c.w],
            uv: [0.0, 0.0],
            color,
            fog,
        };
        let v = [
            make(ca, -1.0, fog_a),
            make(ca, 1.0, fog_a),
            make(cb, 1.0, fog_b),
            make(cb, -1.0, fog_b),
        ];
        self.record_normal(Vec3::ZERO);
        // Lines are never culled.
        let saved = self.state.cull;
        self.state.cull = false;
        self.begin(6);
        self.state.cull = saved;
        self.vertices
            .extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }
}

/// The GPU side of [`Tess`]: pipelines per [`TessState`], sharing the GUI
/// renderer's texture registry.
pub struct TessRenderer {
    format: wgpu::TextureFormat,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    pipelines: HashMap<TessState, wgpu::RenderPipeline>,
    vertices: crate::frame_vertices::FrameVertices,
    /// `glClear(GL_DEPTH_BUFFER_BIT)` inside a pass: a triangle over the
    /// whole target at the far plane, writing depth 1 and no colour.
    depth_clear: wgpu::RenderPipeline,
    /// The vertices of the [`prepare`](Self::prepare)d draws, written to
    /// the GPU at once by [`upload`](Self::upload).
    staging: Vec<TessVertex>,
    /// Where the last [`upload`](Self::upload) put `staging` in
    /// `vertices`' buffer, in bytes.
    uploaded: Option<u64>,
}

/// A [`Tess`] made ready by [`TessRenderer::prepare`]: where its vertices
/// start in the frame's upload.
#[derive(Debug, Clone, Copy)]
pub struct TessDraw {
    first: u32,
}

impl TessRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, gui: &GuiRenderer) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tess shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("tess.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tess pipeline layout"),
            bind_group_layouts: &[gui.texture_layout()],
            push_constant_ranges: &[],
        });
        let depth_clear = Self::depth_clear_pipeline(device, format, &shader, &layout);
        let mut r = TessRenderer {
            format,
            shader,
            layout,
            pipelines: HashMap::new(),
            vertices: crate::frame_vertices::FrameVertices::new("tess vertices"),
            depth_clear,
            staging: Vec::new(),
            uploaded: None,
        };
        r.pipelines = r.build(device, common_states());
        r
    }

    fn depth_clear_pipeline(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
    ) -> wgpu::RenderPipeline {
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Unorm8x4, 3 => Unorm8x4
        ];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tess depth clear pipeline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TessVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &ATTRS,
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::empty(),
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        })
    }

    /// Ready `tess` to be recorded into a pass the caller holds: its
    /// pipelines made and its vertices added to the frame's upload. `None`
    /// when it has nothing to draw.
    pub fn prepare(&mut self, device: &wgpu::Device, tess: &Tess) -> Option<TessDraw> {
        if tess.vertices.is_empty() {
            return None;
        }
        for cmd in &tess.commands {
            let key = cmd.state.pipeline_key();
            if !self.pipelines.contains_key(&key) {
                let p = self.pipeline(device, key);
                self.pipelines.insert(key, p);
            }
        }
        let first = self.staging.len() as u32;
        self.staging.extend_from_slice(&tess.vertices);
        Some(TessDraw { first })
    }

    /// Ready a depth clear (see [`record_depth_clear`](Self::record_depth_clear)).
    pub fn prepare_depth_clear(&mut self) -> TessDraw {
        let first = self.staging.len() as u32;
        // One triangle covering clip space's [-1, 1] square, at z = w = 1.
        for [x, y] in [[-1.0, -1.0], [3.0, -1.0], [-1.0, 3.0]] {
            self.staging.push(TessVertex {
                position: [x, y, 1.0, 1.0],
                ..TessVertex::zeroed()
            });
        }
        TessDraw { first }
    }

    /// Write every prepared draw's vertices to the GPU in one go. Comes
    /// after the frame's [`prepare`](Self::prepare) calls and before they
    /// are recorded.
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.uploaded = (!self.staging.is_empty()).then(|| {
            self.vertices
                .push(device, queue, bytemuck::cast_slice(&self.staging))
                .start
        });
        self.staging.clear();
    }

    /// Record `tess`, [`prepare`](Self::prepare)d as `draw` and uploaded,
    /// into `pass` (over the frame's colour and the world's depth).
    pub fn record<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        tess: &Tess,
        draw: TessDraw,
        gui: &'a GuiRenderer,
    ) {
        let (Some(base), Some(vb)) = (self.uploaded, self.vertices.buffer()) else {
            return;
        };
        pass.set_vertex_buffer(0, vb.slice(base..));
        // A pipeline or texture is set only when it changes: a player in
        // armor switches between a handful of them dozens of times.
        let mut bound: Option<(TessState, TextureId)> = None;
        let mut pipeline: Option<&wgpu::RenderPipeline> = None;
        for cmd in &tess.commands {
            let key = cmd.state.pipeline_key();
            let (key_changed, texture_changed) = match bound {
                Some((k, t)) => (k != key, t != cmd.texture),
                None => (true, true),
            };
            if texture_changed {
                let Some(bind_group) = gui.texture_bind_group(cmd.texture) else {
                    continue;
                };
                pass.set_bind_group(0, bind_group, &[]);
            }
            if key_changed {
                pipeline = self.pipelines.get(&key);
                if let Some(p) = pipeline {
                    pass.set_pipeline(p);
                }
            }
            bound = Some((key, cmd.texture));
            if pipeline.is_none() {
                continue;
            }
            let first = draw.first + cmd.first;
            pass.draw(first..first + cmd.count, 0..1);
        }
    }

    /// `glClear(GL_DEPTH_BUFFER_BIT)` in `pass`: every depth back to 1.
    pub fn record_depth_clear<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        draw: TessDraw,
        gui: &'a GuiRenderer,
    ) {
        let (Some(base), Some(vb), Some(bind_group)) = (
            self.uploaded,
            self.vertices.buffer(),
            gui.texture_bind_group(TextureId::WHITE),
        ) else {
            return;
        };
        pass.set_vertex_buffer(0, vb.slice(base..));
        pass.set_pipeline(&self.depth_clear);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(draw.first..draw.first + 3, 0..1);
    }

    /// Pipelines for `states`, built on several threads at once.
    fn build(
        &self,
        device: &wgpu::Device,
        states: Vec<TessState>,
    ) -> HashMap<TessState, wgpu::RenderPipeline> {
        let keys: Vec<TessState> = states.into_iter().map(TessState::pipeline_key).collect();
        let pipelines = crate::build_in_parallel(&keys, |&k| self.pipeline(device, k));
        keys.into_iter().zip(pipelines).collect()
    }

    fn pipeline(&self, device: &wgpu::Device, s: TessState) -> wgpu::RenderPipeline {
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Unorm8x4, 3 => Unorm8x4
        ];
        let comp = |src, dst| wgpu::BlendComponent {
            src_factor: src,
            dst_factor: dst,
            operation: wgpu::BlendOperation::Add,
        };
        use wgpu::BlendFactor as F;
        let blend = match s.blend {
            TessBlend::None => None,
            TessBlend::Alpha => Some(wgpu::BlendState {
                color: comp(F::SrcAlpha, F::OneMinusSrcAlpha),
                alpha: comp(F::One, F::Zero),
            }),
            TessBlend::Crack => Some(wgpu::BlendState {
                color: comp(F::Dst, F::Src),
                alpha: comp(F::One, F::Zero),
            }),
            TessBlend::Additive => Some(wgpu::BlendState {
                color: comp(F::SrcAlpha, F::One),
                alpha: comp(F::SrcAlpha, F::One),
            }),
            // glBlendFunc: the same factors for the alpha.
            TessBlend::Subtract => Some(wgpu::BlendState {
                color: comp(F::OneMinusDst, F::Zero),
                alpha: comp(F::OneMinusDst, F::Zero),
            }),
            TessBlend::Multiply => Some(wgpu::BlendState {
                color: comp(F::Dst, F::OneMinusSrcAlpha),
                alpha: comp(F::Dst, F::OneMinusSrcAlpha),
            }),
            TessBlend::Dodge => Some(wgpu::BlendState {
                color: comp(F::One, F::One),
                alpha: comp(F::One, F::One),
            }),
            TessBlend::Burn => Some(wgpu::BlendState {
                color: comp(F::Zero, F::OneMinusSrc),
                alpha: comp(F::Zero, F::OneMinusSrc),
            }),
            TessBlend::Screen => Some(wgpu::BlendState {
                color: comp(F::One, F::OneMinusSrc),
                alpha: comp(F::One, F::OneMinusSrc),
            }),
            TessBlend::Glint => Some(wgpu::BlendState {
                color: comp(F::Src, F::One),
                alpha: comp(F::One, F::Zero),
            }),
        };
        let depth_compare = if !s.depth_test {
            wgpu::CompareFunction::Always
        } else if s.depth_equal {
            wgpu::CompareFunction::Equal
        } else {
            wgpu::CompareFunction::LessEqual
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tess pipeline"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: "vs_main",
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<TessVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &ATTRS,
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: match s.alpha_test {
                    AlphaTest::Off => "fs_main",
                    AlphaTest::Default => "fs_alpha_test",
                    AlphaTest::Min => "fs_alpha_min",
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.format,
                    blend,
                    write_mask: if s.color_write {
                        wgpu::ColorWrites::ALL
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: s.cull.then_some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: s.depth_write && s.depth_test,
                depth_compare,
                stencil: wgpu::StencilState::default(),
                bias: if s.polygon_offset {
                    wgpu::DepthBiasState {
                        constant: -3,
                        slope_scale: -3.0,
                        clamp: 0.0,
                    }
                } else {
                    wgpu::DepthBiasState::default()
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        })
    }

    /// Record `tess` into `color` against `depth`. With `clear_depth` the
    /// depth buffer is cleared first (`glClear(GL_DEPTH_BUFFER_BIT)` before
    /// the first-person hand).
    /// A new frame: its vertices go back to the start of the buffer.
    pub fn start_frame(&mut self) {
        self.vertices.start_frame();
        self.staging.clear();
        self.uploaded = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        tess: &Tess,
        gui: &GuiRenderer,
        clear_depth: bool,
    ) {
        if tess.vertices.is_empty() && !clear_depth {
            return;
        }
        for cmd in &tess.commands {
            let key = cmd.state.pipeline_key();
            if !self.pipelines.contains_key(&key) {
                let p = self.pipeline(device, key);
                self.pipelines.insert(key, p);
            }
        }
        let range = (!tess.vertices.is_empty()).then(|| {
            self.vertices
                .push(device, queue, bytemuck::cast_slice(&tess.vertices))
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tess pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: if clear_depth {
                        wgpu::LoadOp::Clear(1.0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        let (Some(range), Some(vb)) = (range, self.vertices.buffer()) else {
            return;
        };
        pass.set_vertex_buffer(0, vb.slice(range));
        for cmd in &tess.commands {
            let Some(bind_group) = gui.texture_bind_group(cmd.texture) else {
                continue;
            };
            pass.set_pipeline(&self.pipelines[&cmd.state.pipeline_key()]);
            pass.set_bind_group(0, bind_group, &[]);
            pass.draw(cmd.first..cmd.first + cmd.count, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replayed_quads_are_the_quads_drawn_again() {
        let quads = |t: &mut Tess| {
            for k in 0..3 {
                let z = k as f32 * 0.25;
                t.set_normal(0.0, 0.3, 1.0);
                t.quad(
                    [
                        Vec3::new(0.0, 0.0, z),
                        Vec3::new(1.0, 0.0, z),
                        Vec3::new(1.0, 1.0, z),
                        Vec3::new(0.0, 1.0, z),
                    ],
                    [[0.0, 0.5], [0.5, 0.5], [0.5, 0.0], [0.0, 0.0]],
                );
            }
        };
        let mut drawn = Tess::new(64, 64);
        drawn.translate(0.5, -2.0, -9.0);
        drawn.rotate(30.0, 0.0, 1.0, 0.0);
        let mut again = drawn.clone();
        // The first pass lit, the second not, in another colour.
        drawn.enable_standard_item_lighting();
        quads(&mut drawn);
        drawn.disable_lighting();
        drawn.set_color(0.5, 0.25, 0.8, 1.0);
        let replayed = drawn.replay_quads(0..drawn.vertices.len()).unwrap();
        again.enable_standard_item_lighting();
        quads(&mut again);
        again.disable_lighting();
        again.set_color(0.5, 0.25, 0.8, 1.0);
        let start = again.vertices.len();
        quads(&mut again);
        assert_eq!(replayed, start);
        assert_eq!(drawn.vertices, again.vertices);
        assert_eq!(drawn.commands.len(), again.commands.len());
        // Lit, the colours would differ quad by quad: drawn again instead.
        drawn.enable_standard_item_lighting();
        assert_eq!(drawn.replay_quads(0..6), None);
    }

    #[test]
    fn tess_vertex_is_32_bytes() {
        assert_eq!(std::mem::size_of::<TessVertex>(), 32);
    }

    #[test]
    fn states_without_the_depth_test_share_a_pipeline() {
        let a = TessState {
            depth_test: false,
            ..TessState::default()
        };
        let b = TessState {
            depth_test: false,
            depth_write: false,
            depth_equal: true,
            ..TessState::default()
        };
        assert_eq!(a.pipeline_key(), b.pipeline_key());
        let no_write = TessState {
            depth_write: false,
            ..TessState::default()
        };
        assert_ne!(TessState::default().pipeline_key(), no_write.pipeline_key());
    }

    #[test]
    fn the_states_built_up_front_are_distinct_and_include_the_default() {
        let states = common_states();
        let keys: std::collections::HashSet<TessState> =
            states.iter().map(|s| s.pipeline_key()).collect();
        assert_eq!(keys.len(), states.len());
        assert!(keys.contains(&TessState::default()));
    }

    #[test]
    fn tess_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("tess.wgsl")).expect("WGSL parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("WGSL validates");
    }

    #[test]
    fn same_state_quads_merge() {
        let mut t = Tess::new(100, 100);
        let p = [Vec3::ZERO, Vec3::X, Vec3::ONE, Vec3::Y];
        t.quad(p, [[0.0; 2]; 4]);
        t.quad(p, [[0.0; 2]; 4]);
        assert_eq!(t.commands.len(), 1);
        assert_eq!(t.commands[0].count, 12);
        t.state.blend = TessBlend::Alpha;
        t.quad(p, [[0.0; 2]; 4]);
        assert_eq!(t.commands.len(), 2);
    }

    #[test]
    fn lighting_shades_by_the_normal() {
        let mut t = Tess::new(100, 100);
        t.enable_standard_item_lighting();
        // Facing straight up: both lights contribute cos = 1/|(0.2,1,0.7)|.
        t.set_normal(0.0, 1.0, 0.0);
        let up = t.shade([1.0; 4])[0];
        t.set_normal(0.0, -1.0, 0.0);
        let down = t.shade([1.0; 4])[0];
        assert!((up - 1.0).abs() < 1e-6, "clamped to 1: {up}");
        assert!((down - 0.4).abs() < 1e-6, "ambient only: {down}");
        t.disable_lighting();
        assert_eq!(t.shade([0.5, 0.5, 0.5, 1.0])[0], 0.5);
    }

    #[test]
    fn brightness_multiplies_the_colour() {
        let mut t = Tess::new(100, 100);
        t.set_brightness([0.5, 0.25, 1.0]);
        assert_eq!(t.shade([1.0; 4]), [0.5, 0.25, 1.0, 1.0]);
    }

    #[test]
    fn fog_factor_follows_the_eye_distance() {
        let mut t = Tess::new(100, 100);
        t.perspective(70.0, 1.0, 0.05, 256.0);
        t.set_fog(Some(Fog {
            color: [1.0, 0.0, 0.0],
            mode: FogMode::Linear {
                start: 10.0,
                end: 20.0,
            },
            radial: true,
        }));
        let mvp = t.mvp();
        let white = pack([1.0; 4]);
        let near = t.vertex(mvp, Vec3::new(0.0, 0.0, -5.0), [0.0; 2], white);
        let mid = t.vertex(mvp, Vec3::new(0.0, 0.0, -15.0), [0.0; 2], white);
        let far = t.vertex(mvp, Vec3::new(0.0, 0.0, -30.0), [0.0; 2], white);
        assert_eq!(near.fog >> 24, 255);
        assert_eq!(mid.fog >> 24, 128);
        assert_eq!(far.fog >> 24, 0);
        assert_eq!(far.fog & 0xFF, 255, "fog colour red");
    }

    #[test]
    fn fast_fog_is_planar_and_fancy_fog_radial() {
        let linear = FogMode::Linear {
            start: 10.0,
            end: 20.0,
        };
        let fancy = Fog {
            color: [0.0; 3],
            mode: linear,
            radial: true,
        };
        let fast = Fog {
            radial: false,
            ..fancy
        };
        // 15 blocks to the side and 0 ahead: in the fog when it is radial,
        // clear when only the depth along the view counts.
        let side = Vec3::new(15.0, 0.0, 0.0);
        assert_eq!(fancy.factor(side), 0.5);
        assert_eq!(fast.factor(side), 1.0);
        let ahead = Vec3::new(0.0, 0.0, -15.0);
        assert_eq!(fast.factor(ahead), 0.5);
    }

    #[test]
    fn exp_fog_thins_with_the_density() {
        let water = FogMode::Exp { density: 0.1 };
        assert!((water.factor(10.0) - (-1.0f32).exp()).abs() < 1e-6);
        assert_eq!(water.factor(0.0), 1.0);
        let lava = FogMode::Exp { density: 2.0 };
        assert!(
            lava.factor(3.0) < 0.01,
            "lava hides everything past a block or two"
        );
    }

    #[test]
    fn no_fog_is_factor_one() {
        assert_eq!(NO_FOG, pack([0.0, 0.0, 0.0, 1.0]));
    }

    /// The cached transforms follow every change of the matrices and the
    /// normal: each quad comes out as it did when everything was worked
    /// out afresh for it.
    #[test]
    fn cached_transforms_follow_the_matrices() {
        fn fresh(t: &Tess, p: Vec3) -> ([f32; 4], Vec3) {
            let clip = t.projection * (t.modelview * p.extend(1.0));
            let inverse = Mat3::from_mat4(t.modelview).inverse();
            let n = (inverse.transpose() * t.normal).normalize_or_zero();
            (clip.to_array(), n)
        }
        let mut t = Tess::new(100, 100);
        t.perspective(70.0, 1.0, 0.05, 256.0);
        t.quad_normals = Some(Vec::new());
        let p = [Vec3::ZERO, Vec3::X, Vec3::ONE, Vec3::Y];
        let check = |t: &mut Tess| {
            t.quad(p, [[0.0; 2]; 4]);
            let (clip, n) = fresh(t, Vec3::X);
            let v = t.vertices[t.vertices.len() - 5].position;
            for k in 0..4 {
                let tolerance = 1e-5 * (1.0 + clip[k].abs());
                assert!((v[k] - clip[k]).abs() < tolerance, "{v:?} {clip:?}");
            }
            let got = *t.quad_normals.as_ref().unwrap().last().unwrap();
            assert!((got - n).length() < 1e-6, "{got} {n}");
        };
        check(&mut t);
        t.translate(1.0, 2.0, -5.0);
        check(&mut t);
        t.push();
        t.rotate(30.0, 0.0, 1.0, 0.0);
        t.set_normal(1.0, 0.0, 0.0);
        check(&mut t);
        t.scale(2.0, 0.5, 1.0);
        check(&mut t);
        t.pop();
        check(&mut t);
        t.set_normal(0.0, 1.0, 0.0);
        check(&mut t);
        t.set_modelview(Mat4::from_rotation_x(0.7));
        check(&mut t);
        t.ortho(0.0, 100.0, 100.0, 0.0, 1000.0, 3000.0);
        check(&mut t);
        t.load_identity();
        check(&mut t);
    }

    #[test]
    fn rescaled_normals_follow_the_switch() {
        let mut t = Tess::new(100, 100);
        t.enable_standard_item_lighting();
        t.scale(0.5, 0.5, 0.5);
        t.set_normal(0.0, 0.0, 1.0);
        let normalized = t.eye_normal();
        t.rescale_normal = true;
        let rescaled = t.eye_normal();
        assert!((normalized.length() - 1.0).abs() < 1e-6);
        assert!(
            (rescaled - normalized).length() < 1e-6,
            "a uniform scale is undone"
        );
        t.set_normal(0.0, 0.0, 0.5);
        assert!(
            (t.eye_normal().length() - 0.5).abs() < 1e-6,
            "keeps its length"
        );
        t.rescale_normal = false;
        assert!((t.eye_normal().length() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn lines_become_screen_space_quads() {
        let mut t = Tess::new(200, 100);
        t.perspective(70.0, 2.0, 0.05, 256.0);
        t.line(Vec3::new(-1.0, 0.0, -5.0), Vec3::new(1.0, 0.0, -5.0), 2.0);
        assert_eq!(t.vertices.len(), 6);
        // A horizontal line is widened vertically by one pixel each way.
        let ys: Vec<f32> = t
            .vertices
            .iter()
            .map(|v| v.position[1] / v.position[3])
            .collect();
        let (min, max) = ys
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &y| (a.min(y), b.max(y)));
        assert!(
            (max - min - 2.0 * 2.0 / 100.0).abs() < 1e-5,
            "{}",
            max - min
        );
        // Behind the camera: nothing.
        t.line(Vec3::new(0.0, 0.0, 5.0), Vec3::new(1.0, 0.0, 6.0), 2.0);
        assert_eq!(t.vertices.len(), 6);
    }
}
