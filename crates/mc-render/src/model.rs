//! Entity models (`net.minecraft.client.model`): `ModelBox`,
//! `TexturedQuad`, `ModelRenderer`, `ModelBiped` and `ModelChest`.
//!
//! Vanilla compiles each `ModelRenderer` into a display list and positions
//! it with the GL matrix stack; here the boxes are emitted through [`Tess`]
//! under the same transforms.

use crate::tess::Tess;
use glam::{Mat3, Mat4, Vec3};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::f32::consts::PI;

/// One face of a model box as `render` would draw it, under a transform:
/// its corners, texture coordinates and normal. For drawing without a
/// depth buffer (an item in a GUI slot), where the caller culls and sorts
/// the faces itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelFace {
    pub pos: [Vec3; 4],
    pub uv: [[f32; 2]; 4],
    /// Unit length, under the transform's normal matrix.
    pub normal: Vec3,
}

/// `PositionTextureVertex`
#[derive(Debug, Clone, Copy, PartialEq)]
struct Vertex {
    pos: Vec3,
    uv: [f32; 2],
}

/// `TexturedQuad`
#[derive(Debug, Clone, Copy, PartialEq)]
struct TexturedQuad {
    v: [Vertex; 4],
}

impl TexturedQuad {
    /// `TexturedQuad(vertices, u1, v1, u2, v2, textureWidth, textureHeight)`
    fn new(p: [Vec3; 4], u1: i32, v1: i32, u2: i32, v2: i32, tw: f32, th: f32) -> Self {
        let uv = [
            [u2 as f32 / tw, v1 as f32 / th],
            [u1 as f32 / tw, v1 as f32 / th],
            [u1 as f32 / tw, v2 as f32 / th],
            [u2 as f32 / tw, v2 as f32 / th],
        ];
        TexturedQuad {
            v: [0, 1, 2, 3].map(|i| Vertex {
                pos: p[i],
                uv: uv[i],
            }),
        }
    }

    /// `flipFace`
    fn flip(&mut self) {
        self.v.reverse();
    }

    /// The normal `draw` gives the quad.
    fn normal(&self) -> Vec3 {
        // Vec3.subtract(other) is `other − this`.
        let a = self.v[0].pos - self.v[1].pos;
        let b = self.v[2].pos - self.v[1].pos;
        b.cross(a).normalize_or_zero()
    }

    /// `draw(tessellator, scale)`
    fn draw(&self, t: &mut Tess, scale: f32) {
        let n = self.normal();
        t.set_normal(n.x, n.y, n.z);
        t.quad(
            [0, 1, 2, 3].map(|i| self.v[i].pos * scale),
            [0, 1, 2, 3].map(|i| self.v[i].uv),
        );
    }

    /// What `draw` would emit under the transform `m`.
    fn face(&self, m: Mat4, scale: f32) -> ModelFace {
        let normal_m = Mat3::from_mat4(m).inverse().transpose();
        ModelFace {
            pos: self.v.map(|v| m.transform_point3(v.pos * scale)),
            uv: self.v.map(|v| v.uv),
            normal: (normal_m * self.normal()).normalize_or_zero(),
        }
    }
}

/// `ModelBox`
#[derive(Debug, Clone, PartialEq)]
pub struct ModelBox {
    quads: [TexturedQuad; 6],
    /// `posX1`, `posY1`, `posZ1`
    pub min: [f32; 3],
    /// `posX2`, `posY2`, `posZ2`
    pub max: [f32; 3],
}

impl ModelBox {
    /// `ModelBox(renderer, texU, texV, x, y, z, dx, dy, dz, inflate)`
    #[allow(clippy::too_many_arguments)]
    fn new(
        tex_u: i32,
        tex_v: i32,
        tw: f32,
        th: f32,
        mirror: bool,
        x: f32,
        y: f32,
        z: f32,
        dx: i32,
        dy: i32,
        dz: i32,
        inflate: f32,
    ) -> Self {
        let min = [x, y, z];
        let max = [x + dx as f32, y + dy as f32, z + dz as f32];
        let (mut x1, y1, z1) = (x - inflate, y - inflate, z - inflate);
        let mut x2 = x + dx as f32 + inflate;
        let y2 = y + dy as f32 + inflate;
        let z2 = z + dz as f32 + inflate;
        if mirror {
            std::mem::swap(&mut x1, &mut x2);
        }
        let v0 = Vec3::new(x1, y1, z1);
        let v1 = Vec3::new(x2, y1, z1);
        let v2 = Vec3::new(x2, y2, z1);
        let v3 = Vec3::new(x1, y2, z1);
        let v4 = Vec3::new(x1, y1, z2);
        let v5 = Vec3::new(x2, y1, z2);
        let v6 = Vec3::new(x2, y2, z2);
        let v7 = Vec3::new(x1, y2, z2);
        let (u, v) = (tex_u, tex_v);
        let q = |p, u1, v1, u2, v2| TexturedQuad::new(p, u1, v1, u2, v2, tw, th);
        let mut quads = [
            q(
                [v5, v1, v2, v6],
                u + dz + dx,
                v + dz,
                u + dz + dx + dz,
                v + dz + dy,
            ),
            q([v0, v4, v7, v3], u, v + dz, u + dz, v + dz + dy),
            q([v5, v4, v0, v1], u + dz, v, u + dz + dx, v + dz),
            q([v2, v3, v7, v6], u + dz + dx, v + dz, u + dz + dx + dx, v),
            q([v1, v0, v3, v2], u + dz, v + dz, u + dz + dx, v + dz + dy),
            q(
                [v4, v5, v6, v7],
                u + dz + dx + dz,
                v + dz,
                u + dz + dx + dz + dx,
                v + dz + dy,
            ),
        ];
        if mirror {
            for quad in &mut quads {
                quad.flip();
            }
        }
        ModelBox { quads, min, max }
    }

    fn render(&self, t: &mut Tess, scale: f32) {
        for q in &self.quads {
            q.draw(t, scale);
        }
    }
}

/// `ModelRenderer`
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRenderer {
    texture_width: f32,
    texture_height: f32,
    texture_offset: (i32, i32),
    /// `rotationPointX/Y/Z`
    pub rotation_point: [f32; 3],
    /// `rotateAngleX/Y/Z`, radians.
    pub rotate_angle: [f32; 3],
    pub mirror: bool,
    pub show_model: bool,
    pub is_hidden: bool,
    /// Its boxes: one for nearly every part, kept inline so that a model
    /// is copied without allocating (a biped is built several times a
    /// frame for each player in view: its body and armor).
    pub cubes: SmallVec<[ModelBox; 1]>,
}

impl ModelRenderer {
    /// `ModelRenderer(model, texOffX, texOffY)` for a model whose texture
    /// is `tw × th`.
    pub fn new(tw: i32, th: i32, tex_u: i32, tex_v: i32) -> Self {
        ModelRenderer {
            texture_width: tw as f32,
            texture_height: th as f32,
            texture_offset: (tex_u, tex_v),
            rotation_point: [0.0; 3],
            rotate_angle: [0.0; 3],
            mirror: false,
            show_model: true,
            is_hidden: false,
            cubes: SmallVec::new(),
        }
    }

    /// `addBox(x, y, z, dx, dy, dz, inflate)`
    #[allow(clippy::too_many_arguments)]
    pub fn add_box(&mut self, x: f32, y: f32, z: f32, dx: i32, dy: i32, dz: i32, inflate: f32) {
        self.cubes.push(ModelBox::new(
            self.texture_offset.0,
            self.texture_offset.1,
            self.texture_width,
            self.texture_height,
            self.mirror,
            x,
            y,
            z,
            dx,
            dy,
            dz,
            inflate,
        ));
    }

    /// `setTextureOffset(u, v)` for the boxes added after it (what
    /// `ModelBase.setTextureOffset(name, u, v)` and the named `addBox` do).
    pub fn set_texture_offset(&mut self, u: i32, v: i32) {
        self.texture_offset = (u, v);
    }

    /// `setRotationPoint`
    pub fn set_rotation_point(&mut self, x: f32, y: f32, z: f32) {
        self.rotation_point = [x, y, z];
    }

    fn draw_cubes(&self, t: &mut Tess, scale: f32) {
        for c in &self.cubes {
            c.render(t, scale);
        }
    }

    /// `render(scale)`
    pub fn render(&self, t: &mut Tess, scale: f32) {
        if self.is_hidden || !self.show_model {
            return;
        }
        let [rx, ry, rz] = self.rotate_angle;
        let [px, py, pz] = self.rotation_point;
        if rx == 0.0 && ry == 0.0 && rz == 0.0 {
            if px == 0.0 && py == 0.0 && pz == 0.0 {
                self.draw_cubes(t, scale);
            } else {
                t.translate(px * scale, py * scale, pz * scale);
                self.draw_cubes(t, scale);
                t.translate(-px * scale, -py * scale, -pz * scale);
            }
        } else {
            t.push();
            t.translate(px * scale, py * scale, pz * scale);
            if rz != 0.0 {
                t.rotate(rz * (180.0 / PI), 0.0, 0.0, 1.0);
            }
            if ry != 0.0 {
                t.rotate(ry * (180.0 / PI), 0.0, 1.0, 0.0);
            }
            if rx != 0.0 {
                t.rotate(rx * (180.0 / PI), 1.0, 0.0, 0.0);
            }
            self.draw_cubes(t, scale);
            t.pop();
        }
    }

    /// The faces `render(scale)` draws under the transform `m`: the
    /// part's rotation point and angles applied the way `render` applies
    /// them.
    pub fn faces(&self, m: Mat4, scale: f32, out: &mut Vec<ModelFace>) {
        if self.is_hidden || !self.show_model {
            return;
        }
        let [rx, ry, rz] = self.rotate_angle;
        let [px, py, pz] = self.rotation_point;
        let mut m = m * Mat4::from_translation(Vec3::new(px, py, pz) * scale);
        if rz != 0.0 {
            m *= Mat4::from_rotation_z(rz);
        }
        if ry != 0.0 {
            m *= Mat4::from_rotation_y(ry);
        }
        if rx != 0.0 {
            m *= Mat4::from_rotation_x(rx);
        }
        for c in &self.cubes {
            out.extend(c.quads.iter().map(|q| q.face(m, scale)));
        }
    }

    /// `postRender(scale)`: apply the part's transform, for attaching
    /// things to it (the held item).
    pub fn post_render(&self, t: &mut Tess, scale: f32) {
        if self.is_hidden || !self.show_model {
            return;
        }
        let [rx, ry, rz] = self.rotate_angle;
        let [px, py, pz] = self.rotation_point;
        if rx == 0.0 && ry == 0.0 && rz == 0.0 {
            if px != 0.0 || py != 0.0 || pz != 0.0 {
                t.translate(px * scale, py * scale, pz * scale);
            }
        } else {
            t.translate(px * scale, py * scale, pz * scale);
            if rz != 0.0 {
                t.rotate(rz * (180.0 / PI), 0.0, 0.0, 1.0);
            }
            if ry != 0.0 {
                t.rotate(ry * (180.0 / PI), 0.0, 1.0, 0.0);
            }
            if rx != 0.0 {
                t.rotate(rx * (180.0 / PI), 1.0, 0.0, 0.0);
            }
        }
    }
}

/// `ModelBiped`: the player, zombie and skeleton body, and armor.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelBiped {
    pub head: ModelRenderer,
    pub headwear: ModelRenderer,
    pub body: ModelRenderer,
    pub right_arm: ModelRenderer,
    pub left_arm: ModelRenderer,
    pub right_leg: ModelRenderer,
    pub left_leg: ModelRenderer,
    /// `bipedEars`: deadmau5's.
    pub ears: ModelRenderer,
    /// `bipedCloak`: the cape.
    pub cloak: ModelRenderer,
    /// `heldItemLeft` / `heldItemRight`: 0 empty, 1 holding, 3 blocking.
    pub held_item_left: i32,
    pub held_item_right: i32,
    pub is_sneak: bool,
    pub aimed_bow: bool,
    /// `ModelBase.onGround`: the arm swing progress, 0–1.
    pub on_ground: f32,
    /// `ModelBase.isRiding`
    pub is_riding: bool,
}

impl Default for ModelBiped {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl ModelBiped {
    /// `ModelBiped(inflate)`: a 64×32 texture and no vertical offset.
    pub fn new(inflate: f32) -> Self {
        Self::with_texture(inflate, 0.0, 64, 32)
    }

    /// `ModelBiped(inflate, yOffset, textureWidth, textureHeight)`
    ///
    /// The boxes are worked out once for each set of arguments; later
    /// models are copies of that one (each player in view needs one for
    /// the body and one for each armor piece, every frame).
    pub fn with_texture(inflate: f32, y: f32, tw: i32, th: i32) -> Self {
        type Key = (u32, u32, i32, i32);
        thread_local! {
            static BUILT: RefCell<Vec<(Key, ModelBiped)>> = const { RefCell::new(Vec::new()) };
        }
        let key = (inflate.to_bits(), y.to_bits(), tw, th);
        BUILT.with_borrow_mut(|built| {
            if let Some((_, m)) = built.iter().find(|(k, _)| *k == key) {
                return m.clone();
            }
            let m = Self::build(inflate, y, tw, th);
            built.push((key, m.clone()));
            m
        })
    }

    fn build(inflate: f32, y: f32, tw: i32, th: i32) -> Self {
        let mut cloak = ModelRenderer::new(tw, th, 0, 0);
        cloak.add_box(-5.0, 0.0, -1.0, 10, 16, 1, inflate);
        let mut ears = ModelRenderer::new(tw, th, 24, 0);
        ears.add_box(-3.0, -6.0, -1.0, 6, 6, 1, inflate);
        let mut head = ModelRenderer::new(tw, th, 0, 0);
        head.add_box(-4.0, -8.0, -4.0, 8, 8, 8, inflate);
        head.set_rotation_point(0.0, y, 0.0);
        let mut headwear = ModelRenderer::new(tw, th, 32, 0);
        headwear.add_box(-4.0, -8.0, -4.0, 8, 8, 8, inflate + 0.5);
        headwear.set_rotation_point(0.0, y, 0.0);
        let mut body = ModelRenderer::new(tw, th, 16, 16);
        body.add_box(-4.0, 0.0, -2.0, 8, 12, 4, inflate);
        body.set_rotation_point(0.0, y, 0.0);
        let mut right_arm = ModelRenderer::new(tw, th, 40, 16);
        right_arm.add_box(-3.0, -2.0, -2.0, 4, 12, 4, inflate);
        right_arm.set_rotation_point(-5.0, 2.0 + y, 0.0);
        let mut left_arm = ModelRenderer::new(tw, th, 40, 16);
        left_arm.mirror = true;
        left_arm.add_box(-1.0, -2.0, -2.0, 4, 12, 4, inflate);
        left_arm.set_rotation_point(5.0, 2.0 + y, 0.0);
        let mut right_leg = ModelRenderer::new(tw, th, 0, 16);
        right_leg.add_box(-2.0, 0.0, -2.0, 4, 12, 4, inflate);
        right_leg.set_rotation_point(-1.9, 12.0 + y, 0.0);
        let mut left_leg = ModelRenderer::new(tw, th, 0, 16);
        left_leg.mirror = true;
        left_leg.add_box(-2.0, 0.0, -2.0, 4, 12, 4, inflate);
        left_leg.set_rotation_point(1.9, 12.0 + y, 0.0);
        ModelBiped {
            head,
            headwear,
            body,
            right_arm,
            left_arm,
            right_leg,
            left_leg,
            ears,
            cloak,
            held_item_left: 0,
            held_item_right: 0,
            is_sneak: false,
            aimed_bow: false,
            on_ground: 0.0,
            is_riding: false,
        }
    }

    /// `ModelBase.boxList`: the renderers in the order the constructor
    /// made them, which `getRandomModelBox` picks from.
    pub fn box_list(&self) -> [&ModelRenderer; 9] {
        [
            &self.cloak,
            &self.ears,
            &self.head,
            &self.headwear,
            &self.body,
            &self.right_arm,
            &self.left_arm,
            &self.right_leg,
            &self.left_leg,
        ]
    }

    /// `renderEars(scale)`: the ears turned with the head, about the
    /// model's origin.
    pub fn render_ears(&mut self, t: &mut Tess, scale: f32) {
        self.ears.rotate_angle[1] = self.head.rotate_angle[1];
        self.ears.rotate_angle[0] = self.head.rotate_angle[0];
        self.ears.rotation_point[0] = 0.0;
        self.ears.rotation_point[1] = 0.0;
        self.ears.render(t, scale);
    }

    /// `renderCloak(scale)`
    pub fn render_cloak(&self, t: &mut Tess, scale: f32) {
        self.cloak.render(t, scale);
    }

    /// `setRotationAngles(limbSwing, limbSwingAmount, ageInTicks,
    /// headYaw, headPitch, scale, entity)`
    pub fn set_rotation_angles(
        &mut self,
        limb_swing: f32,
        limb_swing_amount: f32,
        age: f32,
        head_yaw: f32,
        head_pitch: f32,
    ) {
        let (sin, cos) = (mc_core::MathHelper::sin, mc_core::MathHelper::cos);
        self.head.rotate_angle[1] = head_yaw / (180.0 / PI);
        self.head.rotate_angle[0] = head_pitch / (180.0 / PI);
        self.headwear.rotate_angle[1] = self.head.rotate_angle[1];
        self.headwear.rotate_angle[0] = self.head.rotate_angle[0];
        self.right_arm.rotate_angle[0] =
            cos(limb_swing * 0.6662 + PI) * 2.0 * limb_swing_amount * 0.5;
        self.left_arm.rotate_angle[0] = cos(limb_swing * 0.6662) * 2.0 * limb_swing_amount * 0.5;
        self.right_arm.rotate_angle[2] = 0.0;
        self.left_arm.rotate_angle[2] = 0.0;
        self.right_leg.rotate_angle[0] = cos(limb_swing * 0.6662) * 1.4 * limb_swing_amount;
        self.left_leg.rotate_angle[0] = cos(limb_swing * 0.6662 + PI) * 1.4 * limb_swing_amount;
        self.right_leg.rotate_angle[1] = 0.0;
        self.left_leg.rotate_angle[1] = 0.0;

        if self.is_riding {
            self.right_arm.rotate_angle[0] += -(PI / 5.0);
            self.left_arm.rotate_angle[0] += -(PI / 5.0);
            self.right_leg.rotate_angle[0] = -(PI * 2.0 / 5.0);
            self.left_leg.rotate_angle[0] = -(PI * 2.0 / 5.0);
            self.right_leg.rotate_angle[1] = PI / 10.0;
            self.left_leg.rotate_angle[1] = -(PI / 10.0);
        }
        if self.held_item_left != 0 {
            self.left_arm.rotate_angle[0] =
                self.left_arm.rotate_angle[0] * 0.5 - (PI / 10.0) * self.held_item_left as f32;
        }
        if self.held_item_right != 0 {
            self.right_arm.rotate_angle[0] =
                self.right_arm.rotate_angle[0] * 0.5 - (PI / 10.0) * self.held_item_right as f32;
        }
        self.right_arm.rotate_angle[1] = 0.0;
        self.left_arm.rotate_angle[1] = 0.0;

        if self.on_ground > -9990.0 {
            let mut f = self.on_ground;
            self.body.rotate_angle[1] = sin(mc_core::MathHelper::sqrt_float(f) * PI * 2.0) * 0.2;
            self.right_arm.rotation_point[2] = sin(self.body.rotate_angle[1]) * 5.0;
            self.right_arm.rotation_point[0] = -cos(self.body.rotate_angle[1]) * 5.0;
            self.left_arm.rotation_point[2] = -sin(self.body.rotate_angle[1]) * 5.0;
            self.left_arm.rotation_point[0] = cos(self.body.rotate_angle[1]) * 5.0;
            self.right_arm.rotate_angle[1] += self.body.rotate_angle[1];
            self.left_arm.rotate_angle[1] += self.body.rotate_angle[1];
            self.left_arm.rotate_angle[0] += self.body.rotate_angle[1];
            f = 1.0 - self.on_ground;
            f *= f;
            f *= f;
            f = 1.0 - f;
            let g = sin(f * PI);
            let h = sin(self.on_ground * PI) * -(self.head.rotate_angle[0] - 0.7) * 0.75;
            self.right_arm.rotate_angle[0] =
                (self.right_arm.rotate_angle[0] as f64 - (g as f64 * 1.2 + h as f64)) as f32;
            self.right_arm.rotate_angle[1] += self.body.rotate_angle[1] * 2.0;
            self.right_arm.rotate_angle[2] = sin(self.on_ground * PI) * -0.4;
        }

        if self.is_sneak {
            self.body.rotate_angle[0] = 0.5;
            self.right_arm.rotate_angle[0] += 0.4;
            self.left_arm.rotate_angle[0] += 0.4;
            self.right_leg.rotation_point[2] = 4.0;
            self.left_leg.rotation_point[2] = 4.0;
            self.right_leg.rotation_point[1] = 9.0;
            self.left_leg.rotation_point[1] = 9.0;
            self.head.rotation_point[1] = 1.0;
            self.headwear.rotation_point[1] = 1.0;
        } else {
            self.body.rotate_angle[0] = 0.0;
            self.right_leg.rotation_point[2] = 0.1;
            self.left_leg.rotation_point[2] = 0.1;
            self.right_leg.rotation_point[1] = 12.0;
            self.left_leg.rotation_point[1] = 12.0;
            self.head.rotation_point[1] = 0.0;
            self.headwear.rotation_point[1] = 0.0;
        }

        self.right_arm.rotate_angle[2] += cos(age * 0.09) * 0.05 + 0.05;
        self.left_arm.rotate_angle[2] -= cos(age * 0.09) * 0.05 + 0.05;
        self.right_arm.rotate_angle[0] += sin(age * 0.067) * 0.05;
        self.left_arm.rotate_angle[0] -= sin(age * 0.067) * 0.05;

        if self.aimed_bow {
            self.right_arm.rotate_angle[2] = 0.0;
            self.left_arm.rotate_angle[2] = 0.0;
            self.right_arm.rotate_angle[1] = -0.1 + self.head.rotate_angle[1];
            self.left_arm.rotate_angle[1] = 0.1 + self.head.rotate_angle[1] + 0.4;
            self.right_arm.rotate_angle[0] = -(PI / 2.0) + self.head.rotate_angle[0];
            self.left_arm.rotate_angle[0] = -(PI / 2.0) + self.head.rotate_angle[0];
            self.right_arm.rotate_angle[2] += cos(age * 0.09) * 0.05 + 0.05;
            self.left_arm.rotate_angle[2] -= cos(age * 0.09) * 0.05 + 0.05;
            self.right_arm.rotate_angle[0] += sin(age * 0.067) * 0.05;
            self.left_arm.rotate_angle[0] -= sin(age * 0.067) * 0.05;
        }
    }

    /// `render(entity, limbSwing, limbSwingAmount, ageInTicks, headYaw,
    /// headPitch, scale)`
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        t: &mut Tess,
        limb_swing: f32,
        limb_swing_amount: f32,
        age: f32,
        head_yaw: f32,
        head_pitch: f32,
        scale: f32,
    ) {
        self.set_rotation_angles(limb_swing, limb_swing_amount, age, head_yaw, head_pitch);
        self.render_parts(t, scale);
    }

    /// The parts in vanilla's order, with the angles already set.
    pub fn render_parts(&self, t: &mut Tess, scale: f32) {
        self.head.render(t, scale);
        self.body.render(t, scale);
        self.right_arm.render(t, scale);
        self.left_arm.render(t, scale);
        self.right_leg.render(t, scale);
        self.left_leg.render(t, scale);
        self.headwear.render(t, scale);
    }
}

/// `ModelChest` and `ModelLargeChest`: the chest's lid, its knob and the
/// box below.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelChest {
    /// `chestLid`
    pub lid: ModelRenderer,
    /// `chestKnob`
    pub knob: ModelRenderer,
    /// `chestBelow`
    pub below: ModelRenderer,
}

impl Default for ModelChest {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelChest {
    /// `ModelChest()`: one chest, on a 64×64 texture.
    pub fn new() -> Self {
        Self::with_width(64, 14, 8.0)
    }

    /// `ModelLargeChest()`: a pair of chests, on a 128×64 texture.
    pub fn large() -> Self {
        Self::with_width(128, 30, 16.0)
    }

    fn with_width(tw: i32, width: i32, knob_x: f32) -> Self {
        let mut lid = ModelRenderer::new(tw, 64, 0, 0);
        lid.add_box(0.0, -5.0, -14.0, width, 5, 14, 0.0);
        lid.set_rotation_point(1.0, 7.0, 15.0);
        let mut knob = ModelRenderer::new(tw, 64, 0, 0);
        knob.add_box(-1.0, -2.0, -15.0, 2, 4, 1, 0.0);
        knob.set_rotation_point(knob_x, 7.0, 15.0);
        let mut below = ModelRenderer::new(tw, 64, 0, 19);
        below.add_box(0.0, 0.0, 0.0, width, 10, 14, 0.0);
        below.set_rotation_point(1.0, 6.0, 1.0);
        ModelChest { lid, knob, below }
    }

    /// `renderAll()`: the knob turns with the lid.
    pub fn render_all(&mut self, t: &mut Tess) {
        self.knob.rotate_angle[0] = self.lid.rotate_angle[0];
        self.lid.render(t, 0.0625);
        self.knob.render(t, 0.0625);
        self.below.render(t, 0.0625);
    }

    /// The faces `renderAll()` draws under the transform `m`, in its order.
    pub fn faces(&mut self, m: Mat4) -> Vec<ModelFace> {
        self.knob.rotate_angle[0] = self.lid.rotate_angle[0];
        let mut out = Vec::with_capacity(18);
        self.lid.faces(m, 0.0625, &mut out);
        self.knob.faces(m, 0.0625, &mut out);
        self.below.faces(m, 0.0625, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_biped_is_built_once_and_copied_after() {
        for inflate in [0.0, 0.5, 1.0] {
            let fresh = ModelBiped::build(inflate, 0.0, 64, 32);
            assert_eq!(ModelBiped::new(inflate), fresh);
            assert_eq!(ModelBiped::new(inflate), fresh);
        }
        // A copy changed by its user leaves the next one as built.
        let mut posed = ModelBiped::new(0.0);
        posed.head.show_model = false;
        posed.set_rotation_angles(1.0, 0.5, 3.0, 20.0, 10.0);
        assert_eq!(ModelBiped::new(0.0), ModelBiped::build(0.0, 0.0, 64, 32));
    }

    use super::*;

    #[test]
    fn chest_models_follow_the_texture_layout() {
        let small = ModelChest::new();
        assert_eq!(small.lid.cubes[0].min, [0.0, -5.0, -14.0]);
        assert_eq!(small.lid.cubes[0].max, [14.0, 0.0, 0.0]);
        assert_eq!(small.below.cubes[0].max, [14.0, 10.0, 14.0]);
        assert_eq!(small.knob.rotation_point, [8.0, 7.0, 15.0]);
        // The box below starts at v 19: its front (−Z) face covers texels
        // 14..28 × 33..43 of the 64×64 texture.
        let front = &small.below.cubes[0].quads[4];
        let us: Vec<f32> = front.v.iter().map(|v| v.uv[0] * 64.0).collect();
        let vs: Vec<f32> = front.v.iter().map(|v| v.uv[1] * 64.0).collect();
        assert_eq!(us, vec![28.0, 14.0, 14.0, 28.0]);
        assert_eq!(vs, vec![33.0, 33.0, 43.0, 43.0]);

        let large = ModelChest::large();
        assert_eq!(large.lid.cubes[0].max, [30.0, 0.0, 0.0]);
        assert_eq!(large.below.cubes[0].max, [30.0, 10.0, 14.0]);
        assert_eq!(large.knob.rotation_point, [16.0, 7.0, 15.0]);
        // 128 texels wide: the large lid's top face ends at u 44.
        let top = &large.lid.cubes[0].quads[2];
        let max_u = top.v.iter().map(|v| v.uv[0] * 128.0).fold(0.0, f32::max);
        assert_eq!(max_u, 44.0);
    }

    #[test]
    fn the_knob_turns_with_the_lid() {
        let mut m = ModelChest::new();
        m.lid.rotate_angle[0] = -PI / 2.0;
        let mut t = Tess::new(64, 64);
        m.render_all(&mut t);
        assert_eq!(m.knob.rotate_angle[0], -PI / 2.0);
        assert_eq!(t.vertices.len(), 3 * 6 * 6);
        // Shut, the knob juts out in front (−Z) of the chest; opened all
        // the way it stands above the lid's hinge at the back.
        let knob = &t.vertices[36..72];
        let min_z = knob.iter().map(|v| v.position[2]).fold(f32::MAX, f32::min);
        assert!((min_z - 13.0 / 16.0).abs() < 1e-5, "knob reaches z {min_z}");
        m.lid.rotate_angle[0] = 0.0;
        let mut t = Tess::new(64, 64);
        m.render_all(&mut t);
        let knob = &t.vertices[36..72];
        let min_z = knob.iter().map(|v| v.position[2]).fold(f32::MAX, f32::min);
        assert_eq!(min_z, 0.0);
    }

    #[test]
    fn model_faces_match_what_render_draws() {
        let mut m = ModelChest::large();
        m.lid.rotate_angle[0] = -0.7;
        let mut t = Tess::new(64, 64);
        m.render_all(&mut t);
        let faces = m.faces(Mat4::IDENTITY);
        assert_eq!(faces.len() * 6, t.vertices.len());
        for (f, v) in faces.iter().zip(t.vertices.chunks(6)) {
            for (i, k) in [0, 1, 2, 5].into_iter().enumerate() {
                let p = Vec3::from_slice(&v[k].position[..3]);
                assert!((p - f.pos[i]).length() < 1e-5, "{p} vs {}", f.pos[i]);
                assert_eq!(v[k].uv, f.uv[i]);
            }
            assert!((f.normal.length() - 1.0).abs() < 1e-5);
        }
        // The box below is untouched by the lid: its top face looks up
        // (−Y in model space).
        let below_top = &faces[2 * 6 + 2];
        assert!((below_top.normal - Vec3::NEG_Y).length() < 1e-5);
    }

    #[test]
    fn head_box_maps_the_skin_layout() {
        let m = ModelBiped::new(0.0);
        let head = &m.head.cubes[0];
        assert_eq!(head.min, [-4.0, -8.0, -4.0]);
        assert_eq!(head.max, [4.0, 0.0, 4.0]);
        // quadList[4] is the front (−Z) face: texels 8..16 × 8..16 of 64×32.
        let front = &head.quads[4];
        let us: Vec<f32> = front.v.iter().map(|v| v.uv[0] * 64.0).collect();
        let vs: Vec<f32> = front.v.iter().map(|v| v.uv[1] * 32.0).collect();
        assert_eq!(us, vec![16.0, 8.0, 8.0, 16.0]);
        assert_eq!(vs, vec![8.0, 8.0, 16.0, 16.0]);
        assert!(front.v.iter().all(|v| v.pos.z == -4.0));
    }

    #[test]
    fn mirrored_boxes_swap_x_and_flip_faces() {
        let m = ModelBiped::new(0.0);
        let right = &m.right_arm.cubes[0];
        let left = &m.left_arm.cubes[0];
        // The left arm is the right arm mirrored: its first quad's vertices
        // run in the opposite order.
        assert_ne!(right.quads[0].v[0].pos.x, left.quads[0].v[3].pos.x);
        assert_eq!(left.min, [-1.0, -2.0, -2.0]);
        assert_eq!(left.max, [3.0, 10.0, 2.0]);
    }

    #[test]
    fn idle_pose_only_sways_the_arms() {
        let mut m = ModelBiped::new(0.0);
        m.set_rotation_angles(0.0, 0.0, 0.0, 0.0, 0.0);
        assert_eq!(m.right_leg.rotate_angle, [0.0; 3]);
        // cos(0) × 0.05 + 0.05 = 0.1 of sway at age 0.
        assert!((m.right_arm.rotate_angle[2] - 0.1).abs() < 1e-3);
        assert!((m.left_arm.rotate_angle[2] + 0.1).abs() < 1e-3);
        assert_eq!(m.right_leg.rotation_point, [-1.9, 12.0, 0.1]);
    }

    #[test]
    fn walking_swings_opposite_limbs() {
        let mut m = ModelBiped::new(0.0);
        m.set_rotation_angles(1.0, 1.0, 0.0, 0.0, 0.0);
        let (ra, la) = (m.right_arm.rotate_angle[0], m.left_arm.rotate_angle[0]);
        let (rl, ll) = (m.right_leg.rotate_angle[0], m.left_leg.rotate_angle[0]);
        assert!(ra * la < 0.0, "arms oppose: {ra} {la}");
        assert!(rl * ll < 0.0, "legs oppose: {rl} {ll}");
        assert!(ra * rl < 0.0, "right arm opposes right leg");
    }

    #[test]
    fn sneaking_bends_the_body_and_moves_the_legs() {
        let mut m = ModelBiped::new(0.0);
        m.is_sneak = true;
        m.set_rotation_angles(0.0, 0.0, 0.0, 0.0, 0.0);
        assert_eq!(m.body.rotate_angle[0], 0.5);
        assert_eq!(m.right_leg.rotation_point[1], 9.0);
        assert_eq!(m.head.rotation_point[1], 1.0);
    }

    #[test]
    fn a_biped_draws_seven_boxes() {
        let mut m = ModelBiped::new(0.0);
        let mut t = Tess::new(64, 64);
        m.render(&mut t, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0625);
        assert_eq!(t.vertices.len(), 7 * 6 * 6);
    }
}
