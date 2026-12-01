//! Chunk meshing — port of `net.minecraft.client.renderer.RenderBlocks`.
//!
//! # Face conventions
//!
//! Vanilla numbers the six faces 0–5, with offsets from
//! `net.minecraft.util.Facing`:
//!
//! | Side | Direction | Offset |
//! |---|---|---|
//! | 0 | −Y (bottom) | `(0, -1, 0)` |
//! | 1 | +Y (top) | `(0, 1, 0)` |
//! | 2 | −Z (north) | `(0, 0, -1)` |
//! | 3 | +Z (south) | `(0, 0, 1)` |
//! | 4 | −X (west) | `(-1, 0, 0)` |
//! | 5 | +X (east) | `(1, 0, 0)` |
//!
//! # What is ported
//!
//! `renderBlockByRenderType`:
//!
//! - `renderStandardBlockWithColorMultiplier` (Smooth Lighting off, or a
//!   block that gives off light): face shading 0.5 / 1.0 / 0.8 / 0.6, the
//!   brightness of the neighbour a face points at (or the block's own when
//!   the face is inset), `useNeighborBrightness` for slabs, stairs and
//!   farmland, biome colour multipliers, and the fancy grass side overlay.
//! - `renderStandardBlockWithAmbientOcclusion` and its `Partial` variant
//!   (Smooth Lighting Minimum / Maximum): per-corner brightness averaged over
//!   the four blocks around each corner and the corner shade of OptiFine's
//!   `ofAoLevel`, including 1.7's reading of the corner blocks one layer out
//!   and OptiFine's flat `simpleAO` for glass. See [`ao_face`].
//! - Fast leaves (`BlockLeaves.setGraphicsLevel`): opaque cubes with the
//!   `_opaque` textures.
//! - CheatBreaker's Pack Tweaks "Clear Glass" ([`ClearGlass`]), which
//!   `renderBlockByRenderType` checks before drawing anything.
//! - `Block.shouldSideBeRendered` with block bounds, plus the
//!   `BlockBreakable` (glass, ice, portal) and `BlockLiquid` overrides.
//! - Render types 0 (cube, with per-block bounds), 1 (crossed squares,
//!   including the tall-grass position jitter), 2 (torch), 4 (liquid, with
//!   vanilla's corner-height averaging), 5 (redstone wire), 6 (crops), 7 (door),
//!   8 (ladder), 9 (rail), 10 (stairs), 11 (fence), 13 (cactus), 18/41 (panes),
//!   19 (stem), 20 (vine), 21 (fence gate), 23 (lily pad), 31/39 (pillars),
//!   32 (wall), 40 (double plant).
//!
//! The remaining special renderers (brewing stand, cauldron interior,
//! anvil, hopper, tripwire, beacon, flower pot, piston arm, and the
//! tile-entity models drawn by `TileEntitySpecialRenderer`) are drawn as their
//! collision boxes. See `docs/COMPATIBILITY.md`.

use crate::textures::{Tint, block_icon, leaves_opaque_icon, tint_for};
use mc_core::MathHelper;
use mc_world::block::access::BlockAccess;
use mc_world::block::{BlockDef, block_by_id, shape};

/// Vanilla face offsets, indexed by side. From `Facing.offsetsXYZForSide`.
pub const FACE_OFFSETS: [(i32, i32, i32); 6] = [
    (0, -1, 0), // 0: -Y
    (0, 1, 0),  // 1: +Y
    (0, 0, -1), // 2: -Z
    (0, 0, 1),  // 3: +Z
    (-1, 0, 0), // 4: -X
    (1, 0, 0),  // 5: +X
];

/// The four corner positions of each face, in counter-clockwise order when
/// viewed from outside the cube. Each corner is in unit-cube space.
///
/// Winding matters: with back-face culling enabled, a face wound the wrong way
/// is invisible. So does the diagonal: a quad is drawn as the triangles
/// 0-1-2 and 0-2-3, and every face splits along the same diagonal as the
/// `GL_QUADS` of `RenderBlocks.renderFace*`, which smooth lighting's
/// per-corner colours make visible.
pub const FACE_CORNERS: [[[f32; 3]; 4]; 6] = [
    // 0: -Y (bottom), viewed from below
    [
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
    ],
    // 1: +Y (top), viewed from above
    [
        [0.0, 1.0, 0.0],
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, 1.0, 0.0],
    ],
    // 2: -Z (north)
    [
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ],
    // 3: +Z (south)
    [
        [0.0, 1.0, 1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
    ],
    // 4: -X (west)
    [
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [0.0, 1.0, 0.0],
    ],
    // 5: +X (east)
    [
        [1.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 1.0, 1.0],
    ],
];

/// `RenderBlocks` face brightness multipliers (flat lighting).
pub const FACE_SHADE: [f32; 6] = [0.5, 1.0, 0.8, 0.8, 0.6, 0.6];

/// A single vertex of the chunk mesh.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlockVertex {
    /// Local position within the chunk, in blocks.
    pub position: [f32; 3],
    /// UV within the tile, 0–1.
    pub uv: [f32; 2],
    /// Atlas tile index.
    pub tile: u32,
    /// The brightness `Tessellator.setBrightness` takes: block light in the
    /// low 16 bits and sky light in the high 16, each a level × 16 (0–240).
    /// Smooth lighting's averages fall between levels, which the lightmap
    /// blends as vanilla's `GL_LINEAR` lightmap texture does.
    pub light: u32,
    /// Vertex colour `r | g << 8 | b << 16 | a << 24`: biome tint × face
    /// shade (× the corner's shade under smooth lighting).
    pub color: u32,
}

/// `World.getLightBrightnessForSkyBlocks`' brightness for a light pair
/// packed `block | sky << 4`: `sky << 20 | block << 4`.
pub fn brightness(packed: u32) -> u32 {
    (packed & 15) << 4 | ((packed >> 4) & 15) << 20
}

/// A triangulated mesh.
#[derive(Debug, Clone, Default)]
pub struct ChunkMesh {
    pub vertices: Vec<BlockVertex>,
    pub indices: Vec<u32>,
    /// For a column [`ChunkMesher::mesh`] made: where each 16-block
    /// section's indices end (the blocks are walked from the bottom up), so
    /// that a section out of view can be left out as vanilla's render
    /// chunks are. All zero for other meshes, and once the quads are
    /// grouped by the way they face ([`Self::facings`]).
    pub sections: [u32; 16],
    /// A column's solid quads grouped by the way they face, each group's by
    /// section ([`ChunkMesh::group_by_facing`]).
    pub facings: Option<Box<Facings>>,
}

/// The groups [`ChunkMesh::group_by_facing`] sorts quads into: one for each
/// side, in [`FACE_OFFSETS`]' order, holding the quads that lie in a plane
/// facing that way, and a last one for the rest (plants, which are
/// double-sided, torches, the slopes of flowing liquids).
pub const FACE_GROUPS: usize = 7;

/// How far behind the plane of a quad the eye has to be for the quad to be
/// left out of a frame: well clear of the rounding in the eye's position,
/// and of the quads seen edge on, which draw nothing either way.
pub const FACING_MARGIN: f32 = 1.0 / 256.0;

/// A column's solid quads by the way they face ([`FACE_GROUPS`]), each
/// group's by section. Seen from the eye, a quad of a side faces away when
/// the eye is behind its plane, and back-face culling drops it, but only
/// after the GPU has transformed its four vertices: grouped like this, a
/// frame leaves such quads out of its draws (about half of the terrain's,
/// from most places).
#[derive(Debug, Clone, PartialEq)]
pub struct Facings {
    /// Where group `g`'s quads of section `s` start in the indices
    /// (`starts[g][s]`); `starts[g][16]` is where the group ends.
    pub starts: [[u32; 17]; FACE_GROUPS],
    /// For each side and section, the plane of the quads facing that way
    /// that is the easiest to see: the lowest of the quads facing up, the
    /// highest of those facing down, and so on. Behind it, the eye sees
    /// none of them. Infinite where there are none.
    pub planes: [[f32; 16]; 6],
}

impl Facings {
    /// Whether some quad of `side` (in [`FACE_OFFSETS`]' order; any
    /// other group always) in section `s` faces `eye`, in the mesh's own
    /// coordinates.
    pub fn seen_from(&self, group: usize, s: usize, eye: [f32; 3]) -> bool {
        let Some(&plane) = self.planes.get(group).map(|p| &p[s]) else {
            return true;
        };
        let (axis, towards_plus) = SIDE_AXES[group];
        if towards_plus {
            eye[axis] > plane - FACING_MARGIN
        } else {
            eye[axis] < plane + FACING_MARGIN
        }
    }
}

/// The axis each side lies across, and whether it faces towards its plus
/// end.
const SIDE_AXES: [(usize, bool); 6] = [
    (1, false),
    (1, true),
    (2, false),
    (2, true),
    (0, false),
    (0, true),
];

/// The group of a triangle pair, `None` for the last group (see
/// [`FACE_GROUPS`]): the side whose plane both triangles lie in, facing
/// the same way (they face the way their corners turn anticlockwise, as
/// [`FACE_CORNERS`] does), with that plane.
fn quad_facing(vertices: &[BlockVertex], quad: &[u32]) -> Option<(usize, f32)> {
    let corner = |i: usize| vertices.get(quad[i] as usize).map(|v| v.position);
    let corners: [[f32; 3]; 6] = [
        corner(0)?,
        corner(1)?,
        corner(2)?,
        corner(3)?,
        corner(4)?,
        corner(5)?,
    ];
    let axis = (0..3).find(|&a| corners.iter().all(|c| c[a] == corners[0][a]))?;
    // Both triangles' turn about the axis (their normals lie along it).
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let turn = |t: &[[f32; 3]]| {
        let (a, b, c) = (t[0], t[1], t[2]);
        (b[u] - a[u]) * (c[v] - a[v]) - (b[v] - a[v]) * (c[u] - a[u])
    };
    let (t1, t2) = (turn(&corners[0..3]), turn(&corners[3..6]));
    let towards_plus = if t1 >= 0.0 && t2 >= 0.0 && t1 + t2 > 0.0 {
        true
    } else if t1 <= 0.0 && t2 <= 0.0 && t1 + t2 < 0.0 {
        false
    } else {
        return None;
    };
    let side = SIDE_AXES.iter().position(|&s| s == (axis, towards_plus))?;
    Some((side, corners[0][axis]))
}

impl ChunkMesh {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Number of quads (each quad is two triangles).
    pub fn quad_count(&self) -> usize {
        self.triangle_count() / 2
    }

    /// A flat-lit quad: one light pair (`block | sky << 4`) and colour for
    /// all four corners.
    fn push_quad(
        &mut self,
        corners: [[f32; 3]; 4],
        uvs: [[f32; 2]; 4],
        tile: u32,
        light: u32,
        color: u32,
    ) {
        self.push_quad_lit(corners, uvs, tile, [brightness(light); 4], [color; 4]);
    }

    /// A quad whose corners have their own brightness and colour.
    fn push_quad_lit(
        &mut self,
        corners: [[f32; 3]; 4],
        uvs: [[f32; 2]; 4],
        tile: u32,
        light: [u32; 4],
        color: [u32; 4],
    ) {
        let base = self.vertices.len() as u32;
        for i in 0..4 {
            self.vertices.push(BlockVertex {
                position: corners[i],
                uv: uvs[i],
                tile,
                light: light[i],
                color: color[i],
            });
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Order a column's quads (as [`ChunkMesher::mesh`] made them, in
    /// sections) by the way they face, into [`Self::facings`]. Within a
    /// group the quads keep their order: the fancy grass side overlay
    /// still comes after the side it lies on.
    pub fn group_by_facing(&mut self) {
        let n = self.indices.len();
        if n == 0
            || !n.is_multiple_of(6)
            || self.sections[15] as usize != n
            || self.facings.is_some()
        {
            return;
        }
        // Each quad's group and section, in order.
        let mut quads: Vec<(u8, u8)> = Vec::with_capacity(n / 6);
        let mut planes = [[0.0f32; 16]; 6];
        for (side, p) in planes.iter_mut().enumerate() {
            let towards_plus = SIDE_AXES[side].1;
            *p = [if towards_plus {
                f32::INFINITY
            } else {
                f32::NEG_INFINITY
            }; 16];
        }
        let mut count = [[0u32; 16]; FACE_GROUPS];
        let mut start = 0usize;
        for (s, &end) in self.sections.iter().enumerate() {
            for quad in self.indices[start..end as usize].chunks_exact(6) {
                let group = match quad_facing(&self.vertices, quad) {
                    Some((side, plane)) => {
                        let p = &mut planes[side][s];
                        *p = if SIDE_AXES[side].1 {
                            p.min(plane)
                        } else {
                            p.max(plane)
                        };
                        side
                    }
                    None => FACE_GROUPS - 1,
                };
                count[group][s] += 6;
                quads.push((group as u8, s as u8));
            }
            start = end as usize;
        }
        let mut starts = [[0u32; 17]; FACE_GROUPS];
        let mut at = 0u32;
        for (g, c) in count.iter().enumerate() {
            for s in 0..16 {
                starts[g][s] = at;
                at += c[s];
            }
            starts[g][16] = at;
        }
        let mut next = starts;
        let mut grouped = vec![0u32; n];
        for (quad, &(g, s)) in self.indices.chunks_exact(6).zip(&quads) {
            let at = &mut next[g as usize][s as usize];
            grouped[*at as usize..*at as usize + 6].copy_from_slice(quad);
            *at += 6;
        }
        self.indices = grouped;
        self.sections = [0; 16];
        self.facings = Some(Box::new(Facings { starts, planes }));
    }
}

/// The two render passes of a chunk (`getRenderBlockPass` 0 and 1).
#[derive(Debug, Clone, Default)]
pub struct ChunkMeshes {
    /// Pass 0: opaque and alpha-tested geometry.
    pub solid: ChunkMesh,
    /// Pass 1: alpha-blended geometry (water, ice, stained glass, portals).
    pub translucent: ChunkMesh,
    /// `WorldRenderer.tileEntityRenderers`: the chunk-local positions of
    /// the blocks whose tile entity a `TileEntitySpecialRenderer` draws, in
    /// the order the chunk is walked.
    pub special: Vec<[i32; 3]>,
}

impl ChunkMeshes {
    /// No geometry in either pass (tile entities drawn on their own may
    /// still be there).
    pub fn is_empty(&self) -> bool {
        self.solid.is_empty() && self.translucent.is_empty()
    }

    pub fn quad_count(&self) -> usize {
        self.solid.quad_count() + self.translucent.quad_count()
    }
}

/// Which biome colour a face needs from the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiomeColor {
    Grass,
    Foliage,
    Water,
}

/// Supplies block, light and biome data for meshing.
///
/// Coordinates are chunk-local and may fall outside `0..16` horizontally or
/// `0..256` vertically when sampling neighbours; out-of-range positions must
/// return a sensible value (air, full sky light), not panic.
pub trait MeshSource {
    fn block_at(&self, x: i32, y: i32, z: i32) -> u16;
    fn meta_at(&self, _x: i32, _y: i32, _z: i32) -> u8 {
        0
    }
    /// Packed block and sky light at a position, `block | sky << 4`.
    fn light_at(&self, x: i32, y: i32, z: i32) -> u32;
    /// The atlas tile holding the texture `name`.
    fn tile(&self, name: &str) -> Option<u32>;
    /// The biome colour multiplier at a position, `0xRRGGBB`, already
    /// averaged over the 3×3 neighbourhood as `BlockGrass.colorMultiplier`
    /// does.
    fn biome_color(&self, _kind: BiomeColor, _x: i32, _y: i32, _z: i32) -> u32 {
        0xFFFFFF
    }
}

/// Builds chunk meshes from a [`MeshSource`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChunkMesher {
    /// `RenderBlocks.renderAllFaces`: emit every face regardless of
    /// neighbours.
    pub render_all_faces: bool,
    /// `RenderBlocks.fancyGrass` (with OptiFine `Config.isGrassFancy() ||
    /// Config.isBetterGrassFancy()`): draws the tinted grass side overlay.
    pub fancy_graphics: bool,
    /// `GameSettings.ambientOcclusion`: 0 flat lighting, 1 smooth lighting
    /// (Minimum), 2 Maximum, which also interpolates the corners of the
    /// sides of boxes smaller than a block (`partialRenderBounds`).
    pub ambient_occlusion: u32,
    /// OptiFine's `ofAoLevel` (0–1): how dark smooth lighting makes the
    /// corners beside solid blocks (`aoLightValueOpaque = 1 − level × 0.8`).
    pub ao_level: f32,
    /// `Config.isTreesFancy()`, given to `BlockLeaves.setGraphicsLevel`:
    /// see-through leaves; otherwise leaves are opaque cubes with the
    /// `_opaque` textures.
    pub fancy_leaves: bool,
    /// CheatBreaker's "Clear Glass", which `renderBlockByRenderType` reads
    /// whether Pack Tweaks is on or not: the glass it clears draws nothing,
    /// but is still there for its neighbours' `shouldSideBeRendered`.
    pub clear_glass: ClearGlass,
}

impl Default for ChunkMesher {
    fn default() -> Self {
        Self {
            render_all_faces: false,
            fancy_graphics: true,
            ambient_occlusion: 0,
            ao_level: 1.0,
            fancy_leaves: true,
            clear_glass: ClearGlass::Off,
        }
    }
}

/// CheatBreaker's Pack Tweaks "Clear Glass" (`ModulePackTweaks.clearGlass`):
/// the glass `RenderBlocks.renderBlockByRenderType` returns from before
/// drawing it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ClearGlass {
    /// "OFF", the default: all glass is drawn.
    #[default]
    Off,
    /// "REGULAR": `BlockGlass` is not drawn.
    Regular,
    /// "ALL": nor is `BlockStainedGlass`. Panes are drawn either way.
    All,
}

impl ClearGlass {
    /// The setting's value as `renderBlockByRenderType` compares it, with
    /// `String.equals`: only "REGULAR" and "ALL" as the choices spell them
    /// clear anything (not a profile's "regular", which `ConfigManager`
    /// accepts and keeps).
    pub fn from_setting(value: &str) -> Self {
        match value {
            "REGULAR" => ClearGlass::Regular,
            "ALL" => ClearGlass::All,
            _ => ClearGlass::Off,
        }
    }

    /// Whether `renderBlockByRenderType` returns before drawing a block:
    /// `instanceof BlockGlass` (glass) for either, `instanceof
    /// BlockStainedGlass` (stained glass) for "ALL". No block class extends
    /// either.
    fn hides(self, def: &BlockDef) -> bool {
        match self {
            ClearGlass::Off => false,
            ClearGlass::Regular => def.class == "BlockGlass",
            ClearGlass::All => matches!(def.class, "BlockGlass" | "BlockStainedGlass"),
        }
    }
}

/// An axis-aligned box in block-local space: `[x0, y0, z0, x1, y1, z1]`.
pub type Bounds = [f32; 6];

const FULL: Bounds = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

fn pack_color(rgb: u32, shade: f32) -> u32 {
    let r = ((rgb >> 16) & 255) as f32 * shade;
    let g = ((rgb >> 8) & 255) as f32 * shade;
    let b = (rgb & 255) as f32 * shade;
    (r as u32).min(255) | ((g as u32).min(255) << 8) | ((b as u32).min(255) << 16) | (255 << 24)
}

/// `Tessellator.setColorOpaque_F`: each channel × 255, truncated and
/// clamped to 0–255.
fn pack_rgb_f(c: [f32; 3]) -> u32 {
    let ch = |v: f32| ((v * 255.0) as i32).clamp(0, 255) as u32;
    ch(c[0]) | ch(c[1]) << 8 | ch(c[2]) << 16 | 255 << 24
}

/// A colour multiplier `0xRRGGBB` as `RenderBlocks` takes it: each channel
/// / 255.
fn rgb_f(rgb: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((rgb >> s) & 255) as f32 / 255.0)
}

fn def_of(id: u16) -> Option<&'static BlockDef> {
    block_by_id(id).filter(|d| d.id != 0)
}

fn is_opaque(id: u16) -> bool {
    block_by_id(id).is_some_and(|d| d.opaque_cube)
}

/// `leaves` and `leaves2`, whose `isOpaqueCube` follows the graphics level.
fn is_leaves(id: u16) -> bool {
    matches!(id, 18 | 161)
}

/// Whether `renderBlockByRenderType` draws the boxes of a block the cuboid
/// path draws through `renderStandardBlock`, which smooth lighting applies
/// to. Doors, beds, panes, cocoa and tripwire light their faces themselves.
fn uses_standard_block(def: &BlockDef) -> bool {
    !matches!(def.render_type, 7 | 14 | 18 | 28 | 30 | 41)
}

/// `RenderBlocks.getAoBrightness`: the average of a corner's four
/// brightnesses, with any of the first three that is 0 (inside a solid
/// block) replaced by the face's own.
fn ao_brightness(a: u32, b: u32, c: u32, own: u32) -> u32 {
    let f = |v: u32| if v == 0 { own } else { v };
    (f(a) + f(b) + f(c) + own) >> 2 & 0xFF00FF
}

/// `RenderBlocks.mixAoBrightness`: per light, the weighted sum of four
/// brightnesses, truncated.
fn mix_ao_brightness(b: [u32; 4], w: [f64; 4]) -> u32 {
    let ch = |shift: u32| {
        let s: f64 = (0..4).map(|i| ((b[i] >> shift) & 255) as f64 * w[i]).sum();
        (s as i32 & 255) as u32
    };
    ch(16) << 16 | ch(0)
}

/// The two axes in the plane of each face: the first is the one whose edge
/// stands in for a corner the light can't reach round (x on the y and z
/// faces, z on the x faces, as in `RenderBlocks`).
const AO_AXES: [[(i32, i32, i32); 2]; 6] = [
    [(1, 0, 0), (0, 0, 1)],
    [(1, 0, 0), (0, 0, 1)],
    [(1, 0, 0), (0, 1, 0)],
    [(1, 0, 0), (0, 1, 0)],
    [(0, 0, 1), (0, 1, 0)],
    [(0, 0, 1), (0, 1, 0)],
];

/// The coordinate (0 x, 1 y, 2 z) of each [`AO_AXES`] axis.
const AO_AXIS_INDEX: [[usize; 2]; 6] = [[0, 2], [0, 2], [0, 1], [0, 1], [2, 1], [2, 1]];

/// `Material.isOpaque()`.
fn material_opaque(def: &BlockDef) -> bool {
    !def.material.translucent && def.material.blocks_movement
}

/// `Block.getUseNeighborBrightness`.
fn uses_neighbor_brightness(def: &BlockDef) -> bool {
    matches!(def.name, "stone_slab" | "wooden_slab" | "farmland") || def.class == "BlockStairs"
}

/// Whether `face` of `b` lies on the block boundary.
fn on_boundary(b: &Bounds, side: usize) -> bool {
    match side {
        0 => b[1] <= 0.0,
        1 => b[4] >= 1.0,
        2 => b[2] <= 0.0,
        3 => b[5] >= 1.0,
        4 => b[0] <= 0.0,
        _ => b[3] >= 1.0,
    }
}

/// The corners of face `side` of box `b`, counter-clockwise from outside.
fn box_face(b: &Bounds, side: usize) -> [[f32; 3]; 4] {
    FACE_CORNERS[side].map(|c| {
        [
            b[0] + c[0] * (b[3] - b[0]),
            b[1] + c[1] * (b[4] - b[1]),
            b[2] + c[2] * (b[5] - b[2]),
        ]
    })
}

/// Texture coordinates for a box corner: the texture is laid out so that it
/// reads left-to-right for a viewer facing the face, matching `RenderBlocks`'
/// `renderFace*` use of the block bounds.
fn face_uv(side: usize, p: [f32; 3]) -> [f32; 2] {
    let [x, y, z] = p;
    match side {
        0 | 1 => [x, z],
        2 => [1.0 - x, 1.0 - y],
        3 => [x, 1.0 - y],
        4 => [z, 1.0 - y],
        _ => [1.0 - z, 1.0 - y],
    }
}

fn offset(corners: [[f32; 3]; 4], x: i32, y: i32, z: i32) -> [[f32; 3]; 4] {
    corners.map(|c| [c[0] + x as f32, c[1] + y as f32, c[2] + z as f32])
}

/// Reverse a quad's winding so it faces the other way.
fn flip(c: [[f32; 3]; 4], uv: [[f32; 2]; 4]) -> ([[f32; 3]; 4], [[f32; 2]; 4]) {
    ([c[3], c[2], c[1], c[0]], [uv[3], uv[2], uv[1], uv[0]])
}

const UV_FULL: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

/// The mesher's view of the world as a [`BlockAccess`], for the block
/// functions it shares with the game (`BlockLiquid.func_149800_f`).
struct Access<'a, S: MeshSource>(&'a S);

impl<S: MeshSource> BlockAccess for Access<'_, S> {
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16 {
        self.0.block_at(x, y, z)
    }

    fn block_meta(&self, x: i32, y: i32, z: i32) -> u8 {
        self.0.meta_at(x, y, z)
    }
}

/// Per-block state while meshing one block.
struct Ctx<'a, S: MeshSource> {
    src: &'a S,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
    def: &'static BlockDef,
    /// Leaves are drawn fast (`!Config.isTreesFancy()`).
    fast_leaves: bool,
}

impl<S: MeshSource> Ctx<'_, S> {
    fn at(&self, dx: i32, dy: i32, dz: i32) -> u16 {
        self.src.block_at(self.x + dx, self.y + dy, self.z + dz)
    }

    /// `Block.isOpaqueCube`, with fast leaves opaque
    /// (`BlockLeaves.isOpaqueCube`).
    fn opaque(&self, id: u16) -> bool {
        is_opaque(id) || (self.fast_leaves && is_leaves(id))
    }

    /// OptiFine's `RenderBlocks.getAmbientOcclusionLightValue`: how much the
    /// block at a position darkens the smooth-lit corners beside it. It asks
    /// `isBlockNormalCube`, so leaves, ice and glowstone darken too.
    fn ao_value(&self, x: i32, y: i32, z: i32, opaque: f32) -> f32 {
        if block_by_id(self.src.block_at(x, y, z)).is_some_and(|d| d.is_block_normal_cube()) {
            opaque
        } else {
            1.0
        }
    }

    /// `Block.getCanBlockGrass` of the block at a position: true for the
    /// materials light passes (`MaterialTransparent`, `MaterialLogic`,
    /// `MaterialPortal`).
    fn light_passes(&self, x: i32, y: i32, z: i32) -> bool {
        block_by_id(self.src.block_at(x, y, z)).is_none_or(|d| !d.material.can_block_grass)
    }

    /// `Block.getMixedBrightnessForBlock` at a position as vanilla's
    /// brightness int.
    fn brightness(&self, x: i32, y: i32, z: i32) -> u32 {
        brightness(self.mixed_light(x, y, z))
    }

    fn meta_rel(&self, dx: i32, dy: i32, dz: i32) -> u8 {
        self.src.meta_at(self.x + dx, self.y + dy, self.z + dz)
    }

    /// `Block.getMixedBrightnessForBlock` at an absolute chunk-local position.
    fn mixed_light(&self, x: i32, y: i32, z: i32) -> u32 {
        let packed = self.sky_block_light(x, y, z);
        // `getLightBrightnessForSkyBlocks(..., block.getLightValue())`: the
        // block-light component is at least the rendered block's emission.
        let blk = (packed & 15).max(self.def.light_value as u32);
        blk | (packed & 0xF0)
    }

    /// `BlockLiquid.getBlockBrightness`: per light type, the brighter of a
    /// position and the one above it.
    fn liquid_light(&self, x: i32, y: i32, z: i32) -> u32 {
        let a = self.sky_block_light(x, y, z);
        let b = self.sky_block_light(x, y + 1, z);
        (a & 15).max(b & 15) | (a & 0xF0).max(b & 0xF0)
    }

    /// `World.getLightBrightnessForSkyBlocks(x, y, z, 0)`, packed
    /// `block | sky << 4`.
    fn sky_block_light(&self, x: i32, y: i32, z: i32) -> u32 {
        match def_of(self.src.block_at(x, y, z)) {
            Some(d) if uses_neighbor_brightness(d) => {
                // World.getSkyBlockTypeBrightness: the maximum of the five
                // neighbours above and around, per light type.
                let mut sky = 0;
                let mut blk = 0;
                for (dx, dy, dz) in [(0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)] {
                    let l = self.src.light_at(x + dx, y + dy, z + dz);
                    blk = blk.max(l & 15);
                    sky = sky.max((l >> 4) & 15);
                }
                blk | sky << 4
            }
            _ => self.src.light_at(x, y, z),
        }
    }

    fn own_light(&self) -> u32 {
        self.mixed_light(self.x, self.y, self.z)
    }

    fn tile_named(&self, name: &str) -> u32 {
        self.src.tile(name).unwrap_or(0)
    }

    fn icon(&self, side: usize) -> u32 {
        if self.fast_leaves
            && let Some(n) = leaves_opaque_icon(self.def, self.meta)
        {
            return self.tile_named(n);
        }
        block_icon(self.def, self.meta, side as u8)
            .map(|n| self.tile_named(n))
            .unwrap_or(0)
    }

    /// `Block.colorMultiplier` for a face.
    fn tint(&self, side: usize) -> u32 {
        let (x, y, z) = (self.x, self.y, self.z);
        match tint_for(self.def, self.meta, side as u8) {
            Tint::None => 0xFFFFFF,
            Tint::Grass => self.src.biome_color(BiomeColor::Grass, x, y, z),
            Tint::Foliage => self.src.biome_color(BiomeColor::Foliage, x, y, z),
            Tint::Water => self.src.biome_color(BiomeColor::Water, x, y, z),
            Tint::Pine => 0x619961,
            Tint::Birch => 0x80A755,
            Tint::LilyPad => 0x208030,
            Tint::Stem => {
                let m = self.meta as u32 & 7;
                (m * 32) << 16 | (255 - m * 8) << 8 | (m * 4)
            }
        }
    }

    /// `Block.shouldSideBeRendered` for a face of box `b`.
    fn should_render(&self, b: &Bounds, side: usize, all: bool) -> bool {
        if all || !on_boundary(b, side) {
            return true;
        }
        let (dx, dy, dz) = FACE_OFFSETS[side];
        let n = self.at(dx, dy, dz);
        // BlockBreakable: glass-like blocks hide faces against themselves;
        // stained glass only against the same colour.
        if matches!(self.def.name, "glass" | "ice" | "portal" | "stained_glass") && n == self.id {
            return self.def.name == "stained_glass" && self.meta_rel(dx, dy, dz) != self.meta;
        }
        // BlockSnow and the top of half slabs are always drawn.
        if self.def.name == "snow_layer" && side == 1 {
            return true;
        }
        // BlockLeavesBase: fast leaves hide their faces against each other,
        // which `opaque` covers.
        !self.opaque(n)
    }
}

/// `TileEntityRendererDispatcher.hasSpecialRenderer` for the tile entity
/// of a block: signs, mob spawners, moving pistons, chests, ender chests,
/// enchantment tables, end portals, beacons and skulls.
pub fn has_special_renderer(def: &BlockDef) -> bool {
    matches!(
        def.class,
        "BlockSign"
            | "BlockMobSpawner"
            | "BlockPistonMoving"
            | "BlockChest"
            | "BlockEnderChest"
            | "BlockEnchantmentTable"
            | "BlockEndPortal"
            | "BlockBeacon"
            | "BlockSkull"
    )
}

fn pick_mesh<'m>(out: &'m mut ChunkMeshes, def: &BlockDef) -> &'m mut ChunkMesh {
    if def.render_pass == 1 {
        &mut out.translucent
    } else {
        &mut out.solid
    }
}

impl ChunkMesher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mesh one chunk (16×256×16).
    pub fn mesh<S: MeshSource>(&self, src: &S) -> ChunkMeshes {
        let mut out = ChunkMeshes::default();
        for y in 0..256 {
            for z in 0..16 {
                for x in 0..16 {
                    let id = src.block_at(x, y, z);
                    let Some(def) = def_of(id) else { continue };
                    if has_special_renderer(def) {
                        out.special.push([x, y, z]);
                    }
                    if def.render_type < 0 {
                        continue;
                    }
                    let ctx = Ctx {
                        src,
                        x,
                        y,
                        z,
                        id,
                        meta: src.meta_at(x, y, z),
                        def,
                        fast_leaves: !self.fancy_leaves,
                    };
                    self.mesh_block(&mut out, &ctx);
                }
            }
            if y % 16 == 15 {
                let s = (y / 16) as usize;
                out.solid.sections[s] = out.solid.indices.len() as u32;
                out.translucent.sections[s] = out.translucent.indices.len() as u32;
            }
        }
        // The translucent quads keep the order they are blended in.
        out.solid.group_by_facing();
        out
    }

    /// `RenderBlocks.renderBlockByRenderType` for the single block at a
    /// chunk-local position of `src`: the geometry
    /// `renderBlockUsingTexture` draws the block-damage overlay on. The
    /// caller substitutes the override texture for each vertex's tile.
    pub fn mesh_block_at<S: MeshSource>(&self, src: &S, x: i32, y: i32, z: i32) -> ChunkMeshes {
        let mut out = ChunkMeshes::default();
        let id = src.block_at(x, y, z);
        if let Some(def) = def_of(id).filter(|d| d.render_type >= 0) {
            let ctx = Ctx {
                src,
                x,
                y,
                z,
                id,
                meta: src.meta_at(x, y, z),
                def,
                fast_leaves: !self.fancy_leaves,
            };
            self.mesh_block(&mut out, &ctx);
        }
        out
    }

    fn mesh_block<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        // CheatBreaker: cleared glass returns before anything is drawn.
        if self.clear_glass.hides(c.def) {
            return;
        }
        match c.def.render_type {
            1 | 3 | 40 => self.cross(out, c, 1.0),
            19 => {
                let h = ((c.meta & 7) as f32 * 2.0 + 2.0) / 16.0;
                self.cross(out, c, h)
            }
            2 => self.torch(out, c),
            4 => self.liquid(out, c),
            5 => self.flat(out, c, 1.0 / 64.0, false),
            6 => self.crops(out, c),
            8 | 20 => self.wall_plane(out, c),
            9 => self.rail(out, c),
            23 => self.flat(out, c, 1.0 / 64.0, true),
            13 => self.cactus(out, c),
            28 => self.cocoa(out, c),
            // Chests: only their tile entity's renderer draws them.
            22 => {}
            _ => {
                for b in shape(c) {
                    self.cuboid(out, c, &b);
                }
            }
        }
    }

    /// `renderStandardBlock` for one box: smooth lighting when it is on and
    /// the block gives off no light, otherwise
    /// `renderStandardBlockWithColorMultiplier`.
    fn cuboid<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>, b: &Bounds) {
        if self.ambient_occlusion != 0 && c.def.light_value == 0 && uses_standard_block(c.def) {
            self.cuboid_ao(out, c, b);
            return;
        }
        let grass_snowed = c.def.name == "grass" && matches!(c.at(0, 1, 0), 78 | 80);
        for side in 0..6 {
            if !c.should_render(b, side, self.render_all_faces) {
                continue;
            }
            let light = if on_boundary(b, side) {
                let (dx, dy, dz) = FACE_OFFSETS[side];
                c.mixed_light(c.x + dx, c.y + dy, c.z + dz)
            } else {
                c.own_light()
            };
            let corners = box_face(b, side);
            let uvs = corners.map(|p| face_uv(side, p));
            let pos = offset(corners, c.x, c.y, c.z);
            let shade = FACE_SHADE[side];
            let tile = if grass_snowed && side > 1 {
                c.tile_named("grass_side_snowed")
            } else {
                c.icon(side)
            };
            let mesh = pick_mesh(out, c.def);
            mesh.push_quad(pos, uvs, tile, light, pack_color(c.tint(side), shade));
            // Fancy grass: the tinted overlay drawn over the untinted side.
            if c.def.name == "grass" && side > 1 && self.fancy_graphics && !grass_snowed {
                let tint = c.src.biome_color(BiomeColor::Grass, c.x, c.y, c.z);
                let overlay = c.tile_named("grass_side_overlay");
                mesh.push_quad(pos, uvs, overlay, light, pack_color(tint, shade));
            }
        }
    }

    /// `renderStandardBlockWithAmbientOcclusion`, or its `Partial` variant
    /// when smooth lighting is at Maximum and the box is smaller than the
    /// block (`partialRenderBounds`), for one box.
    fn cuboid_ao<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>, b: &Bounds) {
        let partial = self.ambient_occlusion >= 2
            && (b[0] > 0.0 || b[3] < 1.0 || b[1] > 0.0 || b[4] < 1.0 || b[2] > 0.0 || b[5] < 1.0);
        // OptiFine lights glass flat (`simpleAO`), in the full-box method.
        let simple = !partial && c.id == 20;
        let opaque = 1.0 - self.ao_level * 0.8;
        let grass_snowed = c.def.name == "grass" && matches!(c.at(0, 1, 0), 78 | 80);
        for (side, shade) in FACE_SHADE.into_iter().enumerate() {
            if !c.should_render(b, side, self.render_all_faces) {
                continue;
            }
            let lit = ao_face(c, b, side, partial, simple, opaque);
            let corners = box_face(b, side);
            let uvs = corners.map(|p| face_uv(side, p));
            let pos = offset(corners, c.x, c.y, c.z);
            // The colour multiplier (grass only on top, `var13`), times the
            // side's light level except on top, then each corner's shade.
            let tint = rgb_f(c.tint(side));
            let face = if side == 1 {
                tint
            } else {
                tint.map(|t| t * shade)
            };
            let shaded = lit.map(|(ao, _)| face.map(|f| f * ao));
            let lights = lit.map(|(_, l)| l);
            let tile = if grass_snowed && side > 1 {
                c.tile_named("grass_side_snowed")
            } else {
                c.icon(side)
            };
            let mesh = pick_mesh(out, c.def);
            mesh.push_quad_lit(pos, uvs, tile, lights, shaded.map(pack_rgb_f));
            // Fancy grass: the overlay in the shaded colours times the tint.
            if c.def.name == "grass" && side > 1 && self.fancy_graphics && !grass_snowed {
                let g = rgb_f(c.src.biome_color(BiomeColor::Grass, c.x, c.y, c.z));
                let colors = shaded.map(|s| pack_rgb_f([s[0] * g[0], s[1] * g[1], s[2] * g[2]]));
                let overlay = c.tile_named("grass_side_overlay");
                mesh.push_quad_lit(pos, uvs, overlay, lights, colors);
            }
        }
    }

    /// Emit a double-sided quad (vanilla draws both windings for plants).
    #[allow(clippy::too_many_arguments)] // mirrors the Java signature
    fn double_quad<S: MeshSource>(
        &self,
        mesh: &mut ChunkMesh,
        c: &Ctx<S>,
        corners: [[f32; 3]; 4],
        uvs: [[f32; 2]; 4],
        tile: u32,
        light: u32,
        color: u32,
    ) {
        let pos = offset(corners, c.x, c.y, c.z);
        mesh.push_quad(pos, uvs, tile, light, color);
        let (p, u) = flip(pos, uvs);
        mesh.push_quad(p, u, tile, light, color);
    }

    /// `renderCrossedSquares` / `drawCrossedSquares` (height `h` for stems).
    fn cross<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>, h: f32) {
        let (mut ox, mut oy, mut oz) = (0.0f32, 0.0f32, 0.0f32);
        if c.def.name == "tallgrass" {
            // RenderBlocks.renderCrossedSquares: per-position jitter.
            let mut l = ((c.x as i64).wrapping_mul(3129871))
                ^ (c.z as i64).wrapping_mul(116129781)
                ^ c.y as i64;
            l = l
                .wrapping_mul(l)
                .wrapping_mul(42317861)
                .wrapping_add(l.wrapping_mul(11));
            ox = (((l >> 16) & 15) as f32 / 15.0 - 0.5) * 0.5;
            oy = (((l >> 20) & 15) as f32 / 15.0 - 1.0) * 0.2;
            oz = (((l >> 24) & 15) as f32 / 15.0 - 0.5) * 0.5;
        }
        let tile = c.icon(2);
        let color = pack_color(c.tint(2), 1.0);
        let light = c.own_light();
        let d = 0.45f32;
        let (x0, x1, z0, z1) = (0.5 - d + ox, 0.5 + d + ox, 0.5 - d + oz, 0.5 + d + oz);
        let (y0, y1) = (oy, oy + h);
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 1.0 - h], [0.0, 1.0 - h]];
        let mesh = pick_mesh(out, c.def);
        let a = [[x0, y0, z0], [x1, y0, z1], [x1, y1, z1], [x0, y1, z0]];
        let b = [[x0, y0, z1], [x1, y0, z0], [x1, y1, z0], [x0, y1, z1]];
        self.double_quad(mesh, c, a, uvs, tile, light, color);
        self.double_quad(mesh, c, b, uvs, tile, light, color);
    }

    /// `renderBlockCropsImpl`: four planes in a `#`, sunk by 1/16.
    fn crops<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        let tile = c.icon(2);
        let color = pack_color(c.tint(2), 1.0);
        let light = c.own_light();
        let (y0, y1) = (-1.0 / 16.0, 15.0 / 16.0);
        let mesh = pick_mesh(out, c.def);
        for p in [0.25f32, 0.75] {
            let a = [[p, y0, 0.0], [p, y0, 1.0], [p, y1, 1.0], [p, y1, 0.0]];
            let b = [[0.0, y0, p], [1.0, y0, p], [1.0, y1, p], [0.0, y1, p]];
            self.double_quad(mesh, c, a, UV_FULL, tile, light, color);
            self.double_quad(mesh, c, b, UV_FULL, tile, light, color);
        }
    }

    /// `renderBlockTorch` / `renderTorchAtAngle`.
    fn torch<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        let (bx, by, bz, lx, lz) = match c.meta {
            1 => (-0.1, 0.2, 0.0, -0.4, 0.0),
            2 => (0.1, 0.2, 0.0, 0.4, 0.0),
            3 => (0.0, 0.2, -0.1, 0.0, -0.4),
            4 => (0.0, 0.2, 0.1, 0.0, 0.4),
            _ => (0.0, 0.0, 0.0, 0.0, 0.0),
        };
        let tile = c.icon(0);
        let light = c.own_light();
        let color = pack_color(0xFFFFFF, 1.0);
        let mesh = pick_mesh(out, c.def);
        let (cx, cz) = (0.5 + bx, 0.5 + bz);
        let e = 1.0 / 16.0;
        let top = |x: f32, z: f32| [x, by + 1.0, z];
        let bot = |x: f32, z: f32| [x + lx, by, z + lz];
        // Four full-width planes, 1/16 from the centre.
        let faces = [
            [
                bot(cx - e, cz - 0.5),
                bot(cx - e, cz + 0.5),
                top(cx - e, cz + 0.5),
                top(cx - e, cz - 0.5),
            ],
            [
                bot(cx + e, cz + 0.5),
                bot(cx + e, cz - 0.5),
                top(cx + e, cz - 0.5),
                top(cx + e, cz + 0.5),
            ],
            [
                bot(cx + 0.5, cz - e),
                bot(cx - 0.5, cz - e),
                top(cx - 0.5, cz - e),
                top(cx + 0.5, cz - e),
            ],
            [
                bot(cx - 0.5, cz + e),
                bot(cx + 0.5, cz + e),
                top(cx + 0.5, cz + e),
                top(cx - 0.5, cz + e),
            ],
        ];
        for f in faces {
            let p = offset(f, c.x, c.y, c.z);
            mesh.push_quad(p, UV_FULL, tile, light, color);
        }
        // The top cap: a 2×2 texel square of the texture at y = 10/16.
        let t = 0.625f32;
        let (tx, tz) = (cx + lx * (1.0 - t), cz + lz * (1.0 - t));
        let y = by + t;
        let cap = [
            [tx - e, y, tz - e],
            [tx - e, y, tz + e],
            [tx + e, y, tz + e],
            [tx + e, y, tz - e],
        ];
        let uv = [
            [7.0 / 16.0, 6.0 / 16.0],
            [7.0 / 16.0, 8.0 / 16.0],
            [9.0 / 16.0, 8.0 / 16.0],
            [9.0 / 16.0, 6.0 / 16.0],
        ];
        mesh.push_quad(offset(cap, c.x, c.y, c.z), uv, tile, light, color);
    }

    /// `RenderBlocks.renderBlockCocoa`: the pod, a box whose sides show the
    /// pod's picture in the right of the texture and whose top and bottom
    /// show its top-left corner, and the stem, a crossed plane joining it
    /// to the log. Flat lit, unshaded.
    fn cocoa<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        let dir = c.meta & 3;
        let age = ((c.meta & 12) >> 2).min(2) as f32;
        let tile = c.icon(0);
        let light = c.own_light();
        let color = pack_color(0xFFFFFF, 1.0);
        let mesh = pick_mesh(out, c.def);
        let w = 4.0 + age * 2.0;
        let h = 5.0 + age * 2.0;
        let t = |v: f32| v / 16.0;
        // Sides: u 15-w..15, v 4..4+h.
        let (u0, u1, v0, v1) = (t(15.0 - w), t(15.0), t(4.0), t(4.0 + h));
        let (ox, oz) = match dir {
            0 => (8.0 - w / 2.0, 15.0 - w),
            1 => (1.0, 8.0 - w / 2.0),
            2 => (8.0 - w / 2.0, 1.0),
            _ => (15.0 - w, 8.0 - w / 2.0),
        };
        let (x0, x1) = (t(ox), t(ox + w));
        let (y0, y1) = (t(12.0 - h), 0.75);
        let (z0, z1) = (t(oz), t(oz + w));
        let side_uv = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
        let sides = [
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
            [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        ];
        for f in sides {
            mesh.push_quad(offset(f, c.x, c.y, c.z), side_uv, tile, light, color);
        }
        // Top and bottom: u and v 0..w (one texel less once ripe).
        let s = t(if age >= 2.0 { w - 1.0 } else { w });
        let top = [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]];
        let top_uv = [[0.0, s], [s, s], [s, 0.0], [0.0, 0.0]];
        mesh.push_quad(offset(top, c.x, c.y, c.z), top_uv, tile, light, color);
        let bottom = [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]];
        let bottom_uv = [[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]];
        mesh.push_quad(offset(bottom, c.x, c.y, c.z), bottom_uv, tile, light, color);
        // The stem: u 12..16, v 0..4, a plane from the pod's top to the log.
        let (mut su0, mut su1) = (t(12.0), t(16.0));
        let (sv0, sv1) = (0.0, t(4.0));
        let (sx, sz) = match dir {
            0 => (8.0, 12.0),
            1 => (0.0, 8.0),
            2 => (8.0, 0.0),
            _ => (12.0, 8.0),
        };
        if dir == 0 || dir == 3 {
            std::mem::swap(&mut su0, &mut su1);
        }
        let (x0, x1) = (t(sx), t(sx + 4.0));
        let (y0, y1) = (0.75, 1.0);
        let (z0, z1) = (t(sz), t(sz + 4.0));
        let (corners, uv) = if dir == 0 || dir == 2 {
            (
                [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
                [[su1, sv1], [su0, sv1], [su0, sv0], [su1, sv0]],
            )
        } else {
            (
                [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
                [[su0, sv1], [su1, sv1], [su1, sv0], [su0, sv0]],
            )
        };
        self.double_quad(mesh, c, corners, uv, tile, light, color);
    }

    /// A flat quad lying just above the floor (redstone wire, lily pads).
    fn flat<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>, y: f32, both: bool) {
        let tile = c.icon(1);
        let rgb = if c.def.name == "redstone_wire" {
            // BlockRedstoneWire.colorMultiplier.
            let f = c.meta as f32 / 15.0;
            let r = if c.meta == 0 { 0.3 } else { f * 0.6 + 0.4 };
            let g = (f * f * 0.7 - 0.5).max(0.0);
            let b = (f * f * 0.6 - 0.7).max(0.0);
            ((r * 255.0) as u32) << 16 | ((g * 255.0) as u32) << 8 | (b * 255.0) as u32
        } else {
            c.tint(1)
        };
        let color = pack_color(rgb, 1.0);
        let light = c.own_light();
        let q = [[0.0, y, 0.0], [0.0, y, 1.0], [1.0, y, 1.0], [1.0, y, 0.0]];
        let uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let mesh = pick_mesh(out, c.def);
        if both {
            self.double_quad(mesh, c, q, uv, tile, light, color);
        } else {
            mesh.push_quad(offset(q, c.x, c.y, c.z), uv, tile, light, color);
        }
    }

    /// Ladders (`renderBlockLadder`) and vines (`renderBlockVine`): planes
    /// 1/20 of a block from the supporting face, drawn from both sides.
    fn wall_plane<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        let f = 0.05f32;
        let tile = c.icon(2);
        let light = c.own_light();
        let color = pack_color(c.tint(2), 1.0);
        let mut planes: Vec<[[f32; 3]; 4]> = Vec::new();
        let zp = |z: f32| [[0.0, 0.0, z], [1.0, 0.0, z], [1.0, 1.0, z], [0.0, 1.0, z]];
        let xp = |x: f32| [[x, 0.0, 1.0], [x, 0.0, 0.0], [x, 1.0, 0.0], [x, 1.0, 1.0]];
        if c.def.name == "ladder" {
            planes.push(match c.meta {
                2 => zp(1.0 - f),
                3 => zp(f),
                4 => xp(1.0 - f),
                _ => xp(f),
            });
        } else {
            let m = c.meta;
            if m & 1 != 0 {
                planes.push(zp(1.0 - f));
            }
            if m & 2 != 0 {
                planes.push(xp(f));
            }
            if m & 4 != 0 {
                planes.push(zp(f));
            }
            if m & 8 != 0 {
                planes.push(xp(1.0 - f));
            }
            if m == 0 || is_opaque(c.at(0, 1, 0)) {
                let y = 1.0 - f;
                planes.push([[0.0, y, 0.0], [0.0, y, 1.0], [1.0, y, 1.0], [1.0, y, 0.0]]);
            }
        }
        let mesh = pick_mesh(out, c.def);
        for p in planes {
            self.double_quad(mesh, c, p, UV_FULL, tile, light, color);
        }
    }

    /// `renderBlockMinecartTrack`: a quad 1/16 above the floor, raised on
    /// one edge for ascending rails, with the texture turned to the track.
    fn rail<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        let tile = c.icon(1);
        let light = c.own_light();
        let color = pack_color(0xFFFFFF, 1.0);
        // Powered/detector/activator rails keep bit 8 for state.
        let shape = if c.def.name == "rail" {
            c.meta
        } else {
            c.meta & 7
        };
        let y = 1.0 / 16.0;
        // Corner heights: (x0z0, x0z1, x1z1, x1z0).
        let mut h = [y; 4];
        match shape {
            2 => {
                h[2] += 1.0;
                h[3] += 1.0
            }
            3 => {
                h[0] += 1.0;
                h[1] += 1.0
            }
            4 => {
                h[0] += 1.0;
                h[3] += 1.0
            }
            5 => {
                h[1] += 1.0;
                h[2] += 1.0
            }
            _ => {}
        }
        let q = [
            [0.0, h[0], 0.0],
            [0.0, h[1], 1.0],
            [1.0, h[2], 1.0],
            [1.0, h[3], 0.0],
        ];
        // Texture runs north–south by default; rotate a quarter turn per step.
        let base = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let turns = match shape {
            1..=3 => 1,
            6 => 0,
            7 => 1,
            8 => 2,
            9 => 3,
            _ => 0,
        };
        let mut uv = base;
        uv.rotate_left(turns);
        let mesh = pick_mesh(out, c.def);
        self.double_quad(mesh, c, q, uv, tile, light, color);
    }

    /// `renderBlockCactus`: full top and bottom, sides inset by 1/16.
    fn cactus<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        let e = 1.0 / 16.0;
        for side in 0..6 {
            if side <= 1 && !c.should_render(&FULL, side, self.render_all_faces) {
                continue;
            }
            let light = if side <= 1 {
                let (dx, dy, dz) = FACE_OFFSETS[side];
                c.mixed_light(c.x + dx, c.y + dy, c.z + dz)
            } else {
                c.own_light()
            };
            let mut corners = FACE_CORNERS[side];
            let (dx, _, dz) = FACE_OFFSETS[side];
            for p in corners.iter_mut() {
                p[0] -= dx as f32 * e;
                p[2] -= dz as f32 * e;
            }
            let uvs = FACE_CORNERS[side].map(|p| face_uv(side, p));
            let mesh = pick_mesh(out, c.def);
            mesh.push_quad(
                offset(corners, c.x, c.y, c.z),
                uvs,
                c.icon(side),
                light,
                pack_color(0xFFFFFF, FACE_SHADE[side]),
            );
        }
    }

    /// `RenderBlocks.renderBlockFluids`.
    fn liquid<S: MeshSource>(&self, out: &mut ChunkMeshes, c: &Ctx<S>) {
        let water = c.def.material.name == "water";
        let same = |id: u16| def_of(id).is_some_and(|d| std::ptr::eq(d.material, c.def.material));
        let tint = if water {
            c.src.biome_color(BiomeColor::Water, c.x, c.y, c.z)
        } else {
            0xFFFFFF
        };
        // BlockLiquid.getLiquidHeightPercent: 1/9 per level, falling = 0.
        let pct = |meta: u8| {
            let m = if meta >= 8 { 0 } else { meta };
            (m as f32 + 1.0) / 9.0
        };
        // RenderBlocks.getFluidHeight for the corner at (x, z).
        let corner = |x: i32, z: i32| -> f32 {
            let mut weight = 0;
            let mut sum = 0.0f32;
            for i in 0..4 {
                let xx = x - (i & 1);
                let zz = z - ((i >> 1) & 1);
                if same(c.src.block_at(xx, c.y + 1, zz)) {
                    return 1.0;
                }
                let n = c.src.block_at(xx, c.y, zz);
                if same(n) {
                    let m = c.src.meta_at(xx, c.y, zz);
                    if m >= 8 || m == 0 {
                        sum += pct(m) * 10.0;
                        weight += 10;
                    }
                    sum += pct(m);
                    weight += 1;
                } else if !def_of(n).is_some_and(|d| d.material.solid) {
                    sum += 1.0;
                    weight += 1;
                }
            }
            1.0 - sum / weight as f32
        };
        let (x, z) = (c.x, c.z);
        // Heights at (x0z0, x0z1, x1z1, x1z0).
        let h = [
            corner(x, z),
            corner(x, z + 1),
            corner(x + 1, z + 1),
            corner(x + 1, z),
        ];
        let still = c.tile_named(if water { "water_still" } else { "lava_still" });
        let flow = c.tile_named(if water { "water_flow" } else { "lava_flow" });
        let mesh = pick_mesh(out, c.def);
        let sides_visible = |side: usize| {
            let (dx, dy, dz) = FACE_OFFSETS[side];
            let n = c.at(dx, dy, dz);
            !same(n) && (side == 1 || !c.opaque(n))
        };
        // The faces sit 0.001 inside the block.
        let e = 0.001;
        if self.render_all_faces || sides_visible(1) {
            // BlockLiquid.func_149802_a: a flowing surface shows the flow
            // texture turned the way the liquid runs, a still one the still
            // texture.
            let dir = shape::liquid_flow_vector(&Access(c.src), c.x, c.y, c.z);
            let (tile, uv) = if dir.x == 0.0 && dir.z == 0.0 {
                (still, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]])
            } else {
                let angle = (dir.z.atan2(dir.x) - std::f64::consts::FRAC_PI_2) as f32;
                let s = MathHelper::sin(angle) * 0.25;
                let k = MathHelper::cos(angle) * 0.25;
                // getInterpolatedU/V(8 + d·16) of the 16 units across an icon.
                let t = |d: f32| (8.0 + d * 16.0) / 16.0;
                (
                    flow,
                    [
                        [t(-k - s), t(-k + s)],
                        [t(-k + s), t(k + s)],
                        [t(k + s), t(k - s)],
                        [t(k - s), t(-k - s)],
                    ],
                )
            };
            let q = [
                [0.0, h[0] - e, 0.0],
                [0.0, h[1] - e, 1.0],
                [1.0, h[2] - e, 1.0],
                [1.0, h[3] - e, 0.0],
            ];
            // Both windings: the surface shows from under it too.
            self.double_quad(
                mesh,
                c,
                q,
                uv,
                tile,
                c.liquid_light(c.x, c.y, c.z),
                pack_color(tint, 1.0),
            );
        }
        if self.render_all_faces || sides_visible(0) {
            let q = box_face(&[0.0, e, 0.0, 1.0, 1.0, 1.0], 0);
            let uv = q.map(|p| face_uv(0, p));
            mesh.push_quad(
                offset(q, c.x, c.y, c.z),
                uv,
                still,
                c.liquid_light(c.x, c.y - 1, c.z),
                pack_color(tint, 0.5),
            );
        }
        // North, south, west, east, each from the corner whose u is 0 to the
        // one whose u is 8: the upper-left quarter of the flow texture (flow
        // textures have twice the resolution), cut off at the surface.
        let sides: [(usize, usize, usize); 4] = [(2, 0, 3), (3, 2, 1), (4, 1, 0), (5, 3, 2)];
        let xz = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        for (side, a, b) in sides {
            if !(self.render_all_faces || sides_visible(side)) {
                continue;
            }
            let (dx, _, dz) = FACE_OFFSETS[side];
            let inset = |p: [f32; 2]| [p[0] - dx as f32 * e, p[1] - dz as f32 * e];
            let (pa, pb) = (inset(xz[a]), inset(xz[b]));
            let q = [
                [pa[0], h[a], pa[1]],
                [pb[0], h[b], pb[1]],
                [pb[0], 0.0, pb[1]],
                [pa[0], 0.0, pa[1]],
            ];
            let uv = [
                [0.0, (1.0 - h[a]) * 0.5],
                [0.5, (1.0 - h[b]) * 0.5],
                [0.5, 0.5],
                [0.0, 0.5],
            ];
            let shade = if side < 4 { 0.8 } else { 0.6 };
            self.double_quad(
                mesh,
                c,
                q,
                uv,
                flow,
                c.liquid_light(c.x + dx, c.y, c.z + dz),
                pack_color(tint, shade),
            );
        }
    }
}

/// One face of `renderStandardBlockWithAmbientOcclusion[Partial]`: each
/// vertex's shade (the factor its colour is multiplied by) and brightness,
/// in [`box_face`] order.
///
/// Each corner of the face averages four blocks of the layer the face
/// looks into (the block's own layer for an inset face): the block in
/// front, the two along the edges and the one diagonally out, which is
/// replaced by the first edge's when neither edge lets light round.
/// Vanilla 1.7 tests the edges for that one layer further out than it
/// reads them. Shades come from `getAmbientOcclusionLightValue` (dark for
/// a solid cube), brightnesses from `getAoBrightness`. Vanilla writes the
/// six faces out longhand; taking each vertex's corner from the direction
/// it lies in gives the same values. On the sides of a smaller box at
/// Maximum (`partial`) each vertex instead mixes the four corners by where
/// it lies on the face (`mixAoBrightness`); the top and bottom don't.
fn ao_face<S: MeshSource>(
    c: &Ctx<S>,
    b: &Bounds,
    side: usize,
    partial: bool,
    simple: bool,
    opaque: f32,
) -> [(f32, u32); 4] {
    let (fx, fy, fz) = FACE_OFFSETS[side];
    let [u, v] = AO_AXES[side];
    let on_edge = on_boundary(b, side);
    let (lx, ly, lz) = if on_edge {
        (c.x + fx, c.y + fy, c.z + fz)
    } else {
        (c.x, c.y, c.z)
    };
    let at = |du: i32, dv: i32| {
        (
            lx + u.0 * du + v.0 * dv,
            ly + u.1 * du + v.1 * dv,
            lz + u.2 * du + v.2 * dv,
        )
    };
    let sample = |(x, y, z): (i32, i32, i32)| (c.ao_value(x, y, z, opaque), c.brightness(x, y, z));
    let passes = |(x, y, z): (i32, i32, i32)| c.light_passes(x + fx, y + fy, z + fz);
    let edge_u = [-1, 1].map(|d| sample(at(d, 0)));
    let edge_v = [-1, 1].map(|d| sample(at(0, d)));
    let open_u = [-1, 1].map(|d| passes(at(d, 0)));
    let open_v = [-1, 1].map(|d| passes(at(0, d)));
    let (nx, ny, nz) = (c.x + fx, c.y + fy, c.z + fz);
    let center_ao = c.ao_value(nx, ny, nz, opaque);
    let center = if on_edge || !c.opaque(c.src.block_at(nx, ny, nz)) {
        c.brightness(nx, ny, nz)
    } else {
        c.brightness(c.x, c.y, c.z)
    };
    // Per corner, [u side][v side], 0 the negative one.
    let mut ao = [[center_ao; 2]; 2];
    let mut light = [[center; 2]; 2];
    if !simple {
        for i in 0..2 {
            for j in 0..2 {
                let corner = if open_u[i] || open_v[j] {
                    sample(at(i as i32 * 2 - 1, j as i32 * 2 - 1))
                } else {
                    edge_u[i]
                };
                ao[i][j] = (edge_u[i].0 + corner.0 + center_ao + edge_v[j].0) / 4.0;
                light[i][j] = ao_brightness(edge_u[i].1, corner.1, edge_v[j].1, center);
            }
        }
    }
    let [ui, vi] = AO_AXIS_INDEX[side];
    FACE_CORNERS[side].map(|k| {
        let (i, j) = ((k[ui] > 0.5) as usize, (k[vi] > 0.5) as usize);
        if !partial || side < 2 {
            return (ao[i][j], light[i][j]);
        }
        let s = b[ui + 3 * i] as f64;
        let t = b[vi + 3 * j] as f64;
        let w = [(1.0 - s) * (1.0 - t), (1.0 - s) * t, s * (1.0 - t), s * t];
        let a = [ao[0][0], ao[0][1], ao[1][0], ao[1][1]];
        let shade = (0..4).map(|n| a[n] as f64 * w[n]).sum::<f64>() as f32;
        let l = [light[0][0], light[0][1], light[1][0], light[1][1]];
        (shade, mix_ao_brightness(l, w))
    })
}

/// `Block.setBlockBoundsBasedOnState` for the blocks the cuboid path draws,
/// as one or more boxes.
fn shape<S: MeshSource>(c: &Ctx<S>) -> Vec<Bounds> {
    let m = c.meta;
    let px = |v: f32| v / 16.0;
    match c.def.name {
        "stone_slab" | "wooden_slab" => {
            if m & 8 != 0 {
                vec![[0.0, 0.5, 0.0, 1.0, 1.0, 1.0]]
            } else {
                vec![[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]
            }
        }
        "snow_layer" => vec![[0.0, 0.0, 0.0, 1.0, px(((m & 7) as f32 + 1.0) * 2.0), 1.0]],
        "carpet" => vec![[0.0, 0.0, 0.0, 1.0, px(1.0), 1.0]],
        "farmland" | "soul_sand" if c.def.name == "farmland" => {
            vec![[0.0, 0.0, 0.0, 1.0, px(15.0), 1.0]]
        }
        "enchanting_table" => vec![[0.0, 0.0, 0.0, 1.0, 0.75, 1.0]],
        "end_portal_frame" => vec![[0.0, 0.0, 0.0, 1.0, px(13.0), 1.0]],
        "daylight_detector" => vec![[0.0, 0.0, 0.0, 1.0, 0.375, 1.0]],
        "bed" => vec![[0.0, 0.0, 0.0, 1.0, px(9.0), 1.0]],
        "cake" => vec![[
            px(1.0 + m as f32 * 2.0),
            0.0,
            px(1.0),
            px(15.0),
            0.5,
            px(15.0),
        ]],
        "unpowered_repeater"
        | "powered_repeater"
        | "unpowered_comparator"
        | "powered_comparator" => {
            vec![[0.0, 0.0, 0.0, 1.0, px(2.0), 1.0]]
        }
        "stone_pressure_plate"
        | "wooden_pressure_plate"
        | "light_weighted_pressure_plate"
        | "heavy_weighted_pressure_plate" => {
            let h = if m > 0 { px(0.5) } else { px(1.0) };
            vec![[px(1.0), 0.0, px(1.0), px(15.0), h, px(15.0)]]
        }
        "stone_button" | "wooden_button" => {
            let d = if m & 8 != 0 { px(1.0) } else { px(2.0) };
            let (y0, y1, a0, a1) = (px(6.0), px(10.0), px(5.0), px(11.0));
            vec![match m & 7 {
                1 => [0.0, y0, a0, d, y1, a1],
                2 => [1.0 - d, y0, a0, 1.0, y1, a1],
                3 => [a0, y0, 0.0, a1, y1, d],
                // 600 Client's floor and ceiling buttons.
                5 => [a0, 0.0, y0, a1, d, y1],
                0 => [a0, 1.0 - d, y0, a1, 1.0, y1],
                _ => [a0, y0, 1.0 - d, a1, y1, 1.0],
            }]
        }
        "trapdoor" => {
            let t = px(3.0);
            if m & 4 != 0 {
                vec![match m & 3 {
                    0 => [0.0, 0.0, 1.0 - t, 1.0, 1.0, 1.0],
                    1 => [0.0, 0.0, 0.0, 1.0, 1.0, t],
                    2 => [1.0 - t, 0.0, 0.0, 1.0, 1.0, 1.0],
                    _ => [0.0, 0.0, 0.0, t, 1.0, 1.0],
                }]
            } else if m & 8 != 0 {
                vec![[0.0, 1.0 - t, 0.0, 1.0, 1.0, 1.0]]
            } else {
                vec![[0.0, 0.0, 0.0, 1.0, t, 1.0]]
            }
        }
        "flower_pot" => vec![[px(5.0), 0.0, px(5.0), px(11.0), px(6.0), px(11.0)]],
        "dragon_egg" => vec![[px(1.0), 0.0, px(1.0), px(15.0), 1.0, px(15.0)]],
        "brewing_stand" => vec![
            [px(7.0), 0.0, px(7.0), px(9.0), px(14.0), px(9.0)],
            [0.0, 0.0, 0.0, 1.0, px(2.0), 1.0],
        ],
        "hopper" => vec![
            [0.0, px(10.0), 0.0, 1.0, 1.0, 1.0],
            [px(4.0), px(4.0), px(4.0), px(12.0), px(10.0), px(12.0)],
            [px(6.0), 0.0, px(6.0), px(10.0), px(4.0), px(10.0)],
        ],
        "cauldron" => {
            let w = px(2.0);
            vec![
                [0.0, px(3.0), 0.0, 1.0, px(4.0), 1.0],
                [0.0, 0.0, 0.0, w, 1.0, 1.0],
                [1.0 - w, 0.0, 0.0, 1.0, 1.0, 1.0],
                [w, 0.0, 0.0, 1.0 - w, 1.0, w],
                [w, 0.0, 1.0 - w, 1.0 - w, 1.0, 1.0],
            ]
        }
        "anvil" => {
            if m & 1 == 0 {
                vec![[px(2.0), 0.0, 0.0, px(14.0), 1.0, 1.0]]
            } else {
                vec![[0.0, 0.0, px(2.0), 1.0, 1.0, px(14.0)]]
            }
        }
        "lever" => vec![match m & 7 {
            1 => [0.0, px(4.0), px(5.0), px(3.0), px(12.0), px(11.0)],
            2 => [px(13.0), px(4.0), px(5.0), 1.0, px(12.0), px(11.0)],
            3 => [px(5.0), px(4.0), 0.0, px(11.0), px(12.0), px(3.0)],
            4 => [px(5.0), px(4.0), px(13.0), px(11.0), px(12.0), 1.0],
            5 | 6 => [px(4.0), 0.0, px(4.0), px(12.0), px(3.0), px(12.0)],
            _ => [px(4.0), px(13.0), px(4.0), px(12.0), 1.0, px(12.0)],
        }],
        "tripwire_hook" => vec![match m & 3 {
            0 => [px(6.0), px(2.0), px(14.0), px(10.0), px(10.0), 1.0],
            1 => [0.0, px(2.0), px(6.0), px(2.0), px(10.0), px(10.0)],
            2 => [px(6.0), px(2.0), 0.0, px(10.0), px(10.0), px(2.0)],
            _ => [px(14.0), px(2.0), px(6.0), 1.0, px(10.0), px(10.0)],
        }],
        "tripwire" => vec![[0.0, px(1.0), 0.0, 1.0, px(1.5), 1.0]],
        "cocoa" => {
            let age = (m >> 2) as f32;
            let w = 4.0 + age * 2.0;
            let h = 5.0 + age * 2.0;
            let (a, b) = (px(8.0 - w / 2.0), px(8.0 + w / 2.0));
            let (y0, y1) = (px(12.0 - h), px(12.0));
            vec![match m & 3 {
                0 => [a, y0, px(15.0) - px(w), b, y1, px(15.0)],
                1 => [px(1.0), y0, a, px(1.0) + px(w), y1, b],
                2 => [a, y0, px(1.0), b, y1, px(1.0) + px(w)],
                _ => [px(15.0) - px(w), y0, a, px(15.0), y1, b],
            }]
        }
        "piston" | "sticky_piston" if m & 8 != 0 => {
            let t = px(4.0);
            vec![match m & 7 {
                0 => [0.0, t, 0.0, 1.0, 1.0, 1.0],
                1 => [0.0, 0.0, 0.0, 1.0, 1.0 - t, 1.0],
                2 => [0.0, 0.0, t, 1.0, 1.0, 1.0],
                3 => [0.0, 0.0, 0.0, 1.0, 1.0, 1.0 - t],
                4 => [t, 0.0, 0.0, 1.0, 1.0, 1.0],
                _ => [0.0, 0.0, 0.0, 1.0 - t, 1.0, 1.0],
            }]
        }
        "piston_head" => {
            let t = px(4.0);
            let (r0, r1) = (px(6.0), px(10.0));
            match m & 7 {
                0 => vec![[0.0, 0.0, 0.0, 1.0, t, 1.0], [r0, t, r0, r1, 1.0, r1]],
                1 => vec![
                    [0.0, 1.0 - t, 0.0, 1.0, 1.0, 1.0],
                    [r0, 0.0, r0, r1, 1.0 - t, r1],
                ],
                2 => vec![[0.0, 0.0, 0.0, 1.0, 1.0, t], [r0, r0, t, r1, r1, 1.0]],
                3 => vec![
                    [0.0, 0.0, 1.0 - t, 1.0, 1.0, 1.0],
                    [r0, r0, 0.0, r1, r1, 1.0 - t],
                ],
                4 => vec![[0.0, 0.0, 0.0, t, 1.0, 1.0], [t, r0, r0, 1.0, r1, r1]],
                _ => vec![
                    [1.0 - t, 0.0, 0.0, 1.0, 1.0, 1.0],
                    [0.0, r0, r0, 1.0 - t, r1, r1],
                ],
            }
        }
        _ => match c.def.render_type {
            7 => vec![door_bounds(c)],
            10 => stairs(m),
            11 => fence(c),
            18 | 41 => pane(c),
            21 => fence_gate(m),
            32 => wall(c),
            _ => vec![FULL],
        },
    }
}

/// `BlockStairs.func_150146_f` + `func_150147_e`: the half slab and the
/// raised quarter (straight stairs; corner shapes use the same two boxes).
fn stairs(m: u8) -> Vec<Bounds> {
    let upside = m & 4 != 0;
    let slab = if upside {
        [0.0, 0.5, 0.0, 1.0, 1.0, 1.0]
    } else {
        [0.0, 0.0, 0.0, 1.0, 0.5, 1.0]
    };
    let (y0, y1) = if upside { (0.0, 0.5) } else { (0.5, 1.0) };
    let step = match m & 3 {
        0 => [0.5, y0, 0.0, 1.0, y1, 1.0],
        1 => [0.0, y0, 0.0, 0.5, y1, 1.0],
        2 => [0.0, y0, 0.5, 1.0, y1, 1.0],
        _ => [0.0, y0, 0.0, 1.0, y1, 0.5],
    };
    vec![slab, step]
}

/// `BlockDoor.func_150011_b` for the combined metadata of both halves.
fn door_bounds<S: MeshSource>(c: &Ctx<S>) -> Bounds {
    let top = c.meta & 8 != 0;
    let (lower, upper) = if top {
        (c.meta_rel(0, -1, 0), c.meta)
    } else {
        (c.meta, c.meta_rel(0, 1, 0))
    };
    let full = (lower & 7) | if top { 8 } else { 0 } | if upper & 1 != 0 { 16 } else { 0 };
    let dir = full & 3;
    let open = full & 4 != 0;
    let hinge = full & 16 != 0;
    let f = 3.0 / 16.0;
    let west = [0.0, 0.0, 0.0, f, 1.0, 1.0];
    let east = [1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0];
    let north = [0.0, 0.0, 0.0, 1.0, 1.0, f];
    let south = [0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0];
    match (dir, open, hinge) {
        (0, false, _) => west,
        (0, true, false) => north,
        (0, true, true) => south,
        (1, false, _) => north,
        (1, true, false) => east,
        (1, true, true) => west,
        (2, false, _) => east,
        (2, true, false) => south,
        (2, true, true) => north,
        (_, false, _) => south,
        (_, true, false) => west,
        (_, true, true) => east,
    }
}

/// `BlockFence.canConnectFenceTo`.
fn fence_connects(own: u16, n: u16) -> bool {
    if n == own || n == 107 {
        return true;
    }
    def_of(n).is_some_and(|d| {
        material_opaque(d) && d.render_as_normal && d.material.name != "field_151572_C"
    })
}

/// `renderBlockFence`: a post plus two rails toward each connection.
fn fence<S: MeshSource>(c: &Ctx<S>) -> Vec<Bounds> {
    let px = |v: f32| v / 16.0;
    let mut v = vec![[px(6.0), 0.0, px(6.0), px(10.0), 1.0, px(10.0)]];
    let w = fence_connects(c.id, c.at(-1, 0, 0));
    let e = fence_connects(c.id, c.at(1, 0, 0));
    let n = fence_connects(c.id, c.at(0, 0, -1));
    let s = fence_connects(c.id, c.at(0, 0, 1));
    for (y0, y1) in [(px(12.0), px(15.0)), (px(6.0), px(9.0))] {
        if w || e {
            let x0 = if w { 0.0 } else { px(7.0) };
            let x1 = if e { 1.0 } else { px(9.0) };
            v.push([x0, y0, px(7.0), x1, y1, px(9.0)]);
        }
        if n || s {
            let z0 = if n { 0.0 } else { px(7.0) };
            let z1 = if s { 1.0 } else { px(9.0) };
            v.push([px(7.0), y0, z0, px(9.0), y1, z1]);
        }
    }
    v
}

/// `renderBlockWall` with `BlockWall.canConnectWallTo`.
fn wall<S: MeshSource>(c: &Ctx<S>) -> Vec<Bounds> {
    let connects = |n: u16| fence_connects(c.id, n);
    let w = connects(c.at(-1, 0, 0));
    let e = connects(c.at(1, 0, 0));
    let n = connects(c.at(0, 0, -1));
    let s = connects(c.at(0, 0, 1));
    let straight = ((w && e && !n && !s) || (n && s && !w && !e)) && c.at(0, 1, 0) == 0;
    let h = 13.0 / 16.0;
    let mut v = Vec::new();
    if !straight {
        v.push([0.25, 0.0, 0.25, 0.75, 1.0, 0.75]);
    }
    let (a, b) = (5.0 / 16.0, 11.0 / 16.0);
    if w || e {
        let x0 = if w { 0.0 } else { 0.25 };
        let x1 = if e { 1.0 } else { 0.75 };
        v.push([x0, 0.0, a, x1, h, b]);
    }
    if n || s {
        let z0 = if n { 0.0 } else { 0.25 };
        let z1 = if s { 1.0 } else { 0.75 };
        v.push([a, 0.0, z0, b, h, z1]);
    }
    v
}

/// `BlockPane.canPaneConnectTo`.
fn pane_connects(own: u16, n: u16) -> bool {
    n == own || is_opaque(n) || matches!(n, 20 | 95 | 102 | 160 | 101)
}

/// `renderBlockPane` (both glass and iron bars): 2/16-thick arms toward
/// each connection; an isolated pane is a full `+`.
fn pane<S: MeshSource>(c: &Ctx<S>) -> Vec<Bounds> {
    let (a, b) = (7.0 / 16.0, 9.0 / 16.0);
    let mut w = pane_connects(c.id, c.at(-1, 0, 0));
    let mut e = pane_connects(c.id, c.at(1, 0, 0));
    let mut n = pane_connects(c.id, c.at(0, 0, -1));
    let mut s = pane_connects(c.id, c.at(0, 0, 1));
    if !(w || e || n || s) {
        w = true;
        e = true;
        n = true;
        s = true;
    }
    let mut v = Vec::new();
    if w || e {
        let x0 = if w { 0.0 } else { a };
        let x1 = if e { 1.0 } else { b };
        v.push([x0, 0.0, a, x1, 1.0, b]);
    }
    if n || s {
        let z0 = if n { 0.0 } else { a };
        let z1 = if s { 1.0 } else { b };
        v.push([a, 0.0, z0, b, 1.0, z1]);
    }
    v
}

/// `renderBlockFenceGate`: posts at each end, with the bars when closed.
fn fence_gate(m: u8) -> Vec<Bounds> {
    let px = |v: f32| v / 16.0;
    let along_x = matches!(m & 3, 0 | 2);
    let open = m & 4 != 0;
    let mut v = Vec::new();
    let (y0, y1) = (px(5.0), 1.0);
    if along_x {
        v.push([0.0, y0, px(7.0), px(2.0), y1, px(9.0)]);
        v.push([px(14.0), y0, px(7.0), 1.0, y1, px(9.0)]);
        if !open {
            v.push([px(2.0), px(6.0), px(7.0), px(14.0), px(9.0), px(9.0)]);
            v.push([px(2.0), px(12.0), px(7.0), px(14.0), px(15.0), px(9.0)]);
        }
    } else {
        v.push([px(7.0), y0, 0.0, px(9.0), y1, px(2.0)]);
        v.push([px(7.0), y0, px(14.0), px(9.0), y1, 1.0]);
        if !open {
            v.push([px(7.0), px(6.0), px(2.0), px(9.0), px(9.0), px(14.0)]);
            v.push([px(7.0), px(12.0), px(2.0), px(9.0), px(15.0), px(14.0)]);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A minimal synthetic world for testing the mesher.
    #[derive(Default)]
    struct TestWorld {
        blocks: HashMap<(i32, i32, i32), (u16, u8)>,
    }

    impl TestWorld {
        fn new() -> Self {
            Self::default()
        }
        fn set(&mut self, x: i32, y: i32, z: i32, id: u16) {
            self.blocks.insert((x, y, z), (id, 0));
        }
        fn set_meta(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) {
            self.blocks.insert((x, y, z), (id, meta));
        }
    }

    impl MeshSource for TestWorld {
        fn block_at(&self, x: i32, y: i32, z: i32) -> u16 {
            self.blocks.get(&(x, y, z)).map_or(0, |b| b.0)
        }
        fn meta_at(&self, x: i32, y: i32, z: i32) -> u8 {
            self.blocks.get(&(x, y, z)).map_or(0, |b| b.1)
        }
        fn light_at(&self, x: i32, y: i32, z: i32) -> u32 {
            if is_opaque(self.block_at(x, y, z)) {
                return 0;
            }
            // Full sky light; for block light a stand-in for the light
            // engine: a block's own emission, or a neighbour's less one.
            let emit = |x: i32, y: i32, z: i32| {
                block_by_id(self.block_at(x, y, z)).map_or(0, |d| d.light_value as u32)
            };
            let mut blk = emit(x, y, z);
            for (dx, dy, dz) in [
                (1, 0, 0),
                (-1, 0, 0),
                (0, 1, 0),
                (0, -1, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                blk = blk.max(emit(x + dx, y + dy, z + dz).saturating_sub(1));
            }
            0xF0 | blk
        }
        fn tile(&self, name: &str) -> Option<u32> {
            Some(name.len() as u32)
        }
    }

    fn mesh(w: &TestWorld) -> ChunkMeshes {
        ChunkMesher::new().mesh(w)
    }

    #[test]
    fn empty_world_produces_no_geometry() {
        assert!(mesh(&TestWorld::new()).is_empty());
    }

    #[test]
    fn isolated_block_emits_all_six_faces() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        let m = mesh(&w);
        assert_eq!(m.solid.quad_count(), 6);
        assert_eq!(m.solid.vertices.len(), 24);
        assert!(m.translucent.is_empty());
        assert!(m.special.is_empty());
    }

    #[test]
    fn chests_are_left_to_their_tile_entity_renderer() {
        let mut w = TestWorld::new();
        w.set_meta(3, 64, 5, 54, 2); // chest
        w.set_meta(4, 64, 5, 54, 2);
        w.set_meta(9, 70, 1, 130, 3); // ender chest
        w.set(2, 64, 2, 146); // trapped chest
        w.set(1, 64, 1, 63); // standing sign: render type −1, yet listed
        w.set(0, 64, 0, 52); // mob spawner: a cube, and listed
        let m = mesh(&w);
        // Only the spawner's cube is meshed.
        assert_eq!(m.solid.quad_count(), 6);
        assert_eq!(
            m.special,
            vec![
                [0, 64, 0],
                [1, 64, 1],
                [2, 64, 2],
                [3, 64, 5],
                [4, 64, 5],
                [9, 70, 1]
            ]
        );
        let at = ChunkMesher::new().mesh_block_at(&w, 3, 64, 5);
        assert!(at.is_empty(), "no damage overlay on a chest");
    }

    #[test]
    fn interior_faces_are_culled() {
        let mut w = TestWorld::new();
        for y in 63..66 {
            for z in 7..10 {
                for x in 7..10 {
                    w.set(x, y, z, 1);
                }
            }
        }
        assert_eq!(mesh(&w).solid.quad_count(), 54);
    }

    #[test]
    fn shared_faces_between_neighbours_are_drawn_once() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        w.set(9, 64, 8, 1);
        assert_eq!(mesh(&w).solid.quad_count(), 10);
    }

    #[test]
    fn non_opaque_neighbour_does_not_cull() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        w.set(9, 64, 8, 20); // glass
        let m = mesh(&w);
        // Stone: 6 faces. Glass: 5 (its face against stone is culled).
        assert_eq!(m.solid.quad_count(), 11);
    }

    #[test]
    fn glass_hides_faces_against_glass() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 20);
        w.set(9, 64, 8, 20);
        assert_eq!(mesh(&w).solid.quad_count(), 10);
    }

    #[test]
    fn stained_glass_is_translucent_and_culls_only_same_colour() {
        let mut w = TestWorld::new();
        w.set_meta(8, 64, 8, 95, 1);
        w.set_meta(9, 64, 8, 95, 1);
        assert_eq!(mesh(&w).translucent.quad_count(), 10);
        w.set_meta(9, 64, 8, 95, 2);
        assert_eq!(mesh(&w).translucent.quad_count(), 12);
    }

    #[test]
    fn clear_glass_leaves_the_glass_it_clears_undrawn() {
        let mesher = |clear_glass| ChunkMesher {
            clear_glass,
            ..ChunkMesher::default()
        };
        // renderBlockByRenderType: BlockGlass for "REGULAR" and "ALL",
        // BlockStainedGlass for "ALL" only, never the panes.
        for (id, meta, regular, all) in [
            (20, 0, false, false), // glass
            (95, 3, true, false),  // stained glass
            (102, 0, true, true),  // glass pane
            (160, 3, true, true),  // stained glass pane
        ] {
            let mut w = TestWorld::new();
            w.set_meta(8, 64, 8, id, meta);
            let drawn = |c| !mesher(c).mesh(&w).is_empty();
            assert!(drawn(ClearGlass::Off), "block {id}");
            assert_eq!(drawn(ClearGlass::Regular), regular, "block {id}");
            assert_eq!(drawn(ClearGlass::All), all, "block {id}");
            // renderBlockUsingTexture goes through it too: no cracks.
            let at = mesher(ClearGlass::All).mesh_block_at(&w, 8, 64, 8);
            assert_eq!(!at.is_empty(), all, "block {id}");
        }
        // The cleared glass is still there for its neighbours: the stone
        // keeps its face against it, the stained glass its face too.
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        w.set(9, 64, 8, 20);
        w.set_meta(10, 64, 8, 95, 3);
        let m = mesher(ClearGlass::Regular).mesh(&w);
        assert_eq!(m.solid.quad_count(), 6);
        assert_eq!(m.translucent.quad_count(), 6);
        assert_ne!(mesher(ClearGlass::Regular), ChunkMesher::default());
    }

    #[test]
    fn clear_glass_compares_the_value_as_written() {
        assert_eq!(ClearGlass::from_setting("REGULAR"), ClearGlass::Regular);
        assert_eq!(ClearGlass::from_setting("ALL"), ClearGlass::All);
        // `String.equals`: a profile's "regular" or "All" clears nothing.
        for v in ["OFF", "regular", "All", "NO", ""] {
            assert_eq!(ClearGlass::from_setting(v), ClearGlass::Off, "{v:?}");
        }
    }

    #[test]
    fn render_all_faces_disables_culling() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        w.set(9, 64, 8, 1);
        let m = ChunkMesher {
            render_all_faces: true,
            ..ChunkMesher::default()
        }
        .mesh(&w);
        assert_eq!(m.solid.quad_count(), 12);
    }

    #[test]
    fn face_shading_matches_render_blocks() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        let m = mesh(&w);
        let shades: Vec<u32> = m
            .solid
            .vertices
            .chunks(4)
            .map(|q| q[0].color & 255)
            .collect();
        assert_eq!(shades, vec![127, 255, 204, 204, 153, 153]);
    }

    #[test]
    fn faces_take_light_from_the_neighbour_they_face() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        let m = mesh(&w);
        assert!(m.solid.vertices.iter().all(|v| v.light == 240 << 16));
    }

    #[test]
    fn slab_top_is_inset_and_lit_from_neighbours() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 44); // stone slab, bottom half
        let m = mesh(&w);
        assert_eq!(m.solid.quad_count(), 6);
        let top = &m.solid.vertices[4..8];
        assert!(top.iter().all(|v| v.position[1] == 64.5));
        // The slab's own light is 0 (it is opaque to light), but
        // useNeighborBrightness takes the brightest neighbour.
        assert!(top.iter().all(|v| v.light == 240 << 16));
        // A full block on top hides neither the inset slab top nor its own
        // bottom (the slab is not an opaque cube).
        w.set(8, 65, 8, 1);
        assert_eq!(mesh(&w).solid.quad_count(), 6 + 6);
    }

    #[test]
    fn grass_sides_get_a_tinted_overlay() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 2);
        assert_eq!(mesh(&w).solid.quad_count(), 6 + 4);
        w.set(8, 65, 8, 78); // snow layer: snowed sides, no overlay
        let m = mesh(&w);
        assert_eq!(m.solid.quad_count(), 5 + 6);
    }

    #[test]
    fn plants_are_two_double_sided_planes() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 37); // dandelion
        assert_eq!(mesh(&w).solid.quad_count(), 4);
    }

    #[test]
    fn stairs_are_two_boxes() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 53);
        let m = mesh(&w);
        assert_eq!(m.solid.quad_count(), 12);
    }

    #[test]
    fn still_water_is_translucent_and_slightly_lowered() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 9);
        let m = mesh(&w);
        assert!(m.solid.is_empty());
        // The surface and the sides are drawn from both sides, the bottom
        // from below only.
        assert_eq!(m.translucent.quad_count(), 2 + 4 * 2 + 1);
        let top = &m.translucent.vertices[0..4];
        // A lone source block: corner height 1 - (1/9·10 + 1/9 + 3)/(11 + 3).
        let expect = 1.0 - (10.0 / 9.0 + 1.0 / 9.0 + 3.0) / 14.0 - 0.001;
        for v in top {
            assert!(
                (v.position[1] - 64.0 - expect).abs() < 1e-5,
                "{}",
                v.position[1]
            );
        }
    }

    #[test]
    fn water_faces_against_water_are_hidden() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 9);
        w.set(9, 64, 8, 9);
        w.set(8, 65, 8, 9);
        let m = mesh(&w);
        // Lower-left: top hidden (water above) and east hidden.
        // Lower-right: west hidden. Upper: bottom hidden. The surface and
        // the sides are two quads each, the bottom one.
        assert_eq!(
            m.translucent.quad_count(),
            (1 + 3 * 2) + (2 + 1 + 3 * 2) + (2 + 4 * 2)
        );
    }

    #[test]
    fn lava_is_solid_pass_and_lit_like_block_liquid() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 11);
        let m = mesh(&w);
        assert!(m.translucent.is_empty());
        // BlockLiquid.getBlockBrightness: the brighter of a position and the
        // one above, with no floor at the lava's own emission. The surface
        // (both windings) and the bottom have the lava's stored 15, the
        // sides their neighbour's 14.
        let light: Vec<u32> = m
            .solid
            .vertices
            .iter()
            .map(|v| (v.light & 0xFFFF) / 16)
            .collect();
        assert_eq!(light.len(), (2 + 1 + 4 * 2) * 4);
        assert!(light[..12].iter().all(|&l| l == 15));
        assert!(light[12..].iter().all(|&l| l == 14));
    }

    #[test]
    fn flowing_water_turns_the_flow_texture_down_its_slope() {
        let mut w = TestWorld::new();
        // A source with a level-1 flow east of it: the flow runs +x.
        w.set(8, 64, 8, 9);
        w.set_meta(9, 64, 8, 8, 1);
        let m = mesh(&w);
        let flow_tile = TestWorld::new().tile("water_flow").unwrap();
        let still_tile = TestWorld::new().tile("water_still").unwrap();
        // The source's surface is still; the flow's uses the flow texture
        // turned a quarter: atan2(0, 1) − π/2.
        let tops: Vec<&[BlockVertex]> = m.translucent.vertices.chunks(4).collect();
        assert!(tops.iter().any(|q| q[0].tile == still_tile));
        let flowing = tops
            .iter()
            .find(|q| {
                q[0].tile == flow_tile
                    && q.iter()
                        .all(|v| v.position[0] >= 9.0 && v.position[1] > 64.0)
            })
            .expect("a flow-textured surface on the flowing block");
        for v in flowing.iter() {
            assert!((0.24..=0.76).contains(&v.uv[0]) && (0.24..=0.76).contains(&v.uv[1]));
        }
    }

    #[test]
    fn fence_connects_to_neighbours() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 85);
        let alone = mesh(&w).solid.quad_count();
        assert_eq!(alone, 6, "a lone post");
        w.set(9, 64, 8, 85);
        let joined = mesh(&w).solid.quad_count();
        assert!(joined > alone * 2);
    }

    #[test]
    fn unrendered_blocks_emit_nothing() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 63); // standing sign: tile-entity model only
        assert!(mesh(&w).is_empty());
    }

    #[test]
    fn out_of_range_sampling_does_not_panic() {
        let mut w = TestWorld::new();
        w.set(0, 0, 0, 1);
        w.set(15, 255, 15, 9);
        assert!(!mesh(&w).is_empty());
    }

    #[test]
    fn face_offsets_match_vanilla_facing() {
        assert_eq!(FACE_OFFSETS[0], (0, -1, 0));
        assert_eq!(FACE_OFFSETS[1], (0, 1, 0));
        assert_eq!(FACE_OFFSETS[2], (0, 0, -1));
        assert_eq!(FACE_OFFSETS[3], (0, 0, 1));
        assert_eq!(FACE_OFFSETS[4], (-1, 0, 0));
        assert_eq!(FACE_OFFSETS[5], (1, 0, 0));
    }

    #[test]
    fn faces_point_outward() {
        // The cross product of the first two edges must point along the
        // face normal (counter-clockwise seen from outside).
        for (side, c) in FACE_CORNERS.iter().enumerate() {
            let e1 = [c[1][0] - c[0][0], c[1][1] - c[0][1], c[1][2] - c[0][2]];
            let e2 = [c[2][0] - c[0][0], c[2][1] - c[0][1], c[2][2] - c[0][2]];
            let n = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let (dx, dy, dz) = FACE_OFFSETS[side];
            assert!(
                n[0] * dx as f32 + n[1] * dy as f32 + n[2] * dz as f32 > 0.0,
                "side {side}"
            );
        }
    }

    #[test]
    fn quad_indices_are_in_range() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        w.set(9, 64, 8, 31);
        let m = mesh(&w);
        let n = m.solid.vertices.len() as u32;
        assert!(m.solid.indices.iter().all(|i| *i < n));
    }

    #[test]
    fn a_cube_has_one_quad_in_each_sides_group() {
        let mut w = TestWorld::new();
        w.set(3, 70, 5, 1);
        let m = mesh(&w);
        let f = m.solid.facings.as_deref().expect("grouped by facing");
        let s = 70 / 16;
        for side in 0..6 {
            assert_eq!(f.starts[side][s + 1] - f.starts[side][s], 6, "side {side}");
        }
        assert_eq!(f.starts[6][16], f.starts[6][0], "nothing else");
        assert_eq!(f.starts[6][16] as usize, m.solid.indices.len());
        assert_eq!(f.planes[0][s], 70.0);
        assert_eq!(f.planes[1][s], 71.0);
        assert_eq!(f.planes[2][s], 5.0);
        assert_eq!(f.planes[3][s], 6.0);
        assert_eq!(f.planes[4][s], 3.0);
        assert_eq!(f.planes[5][s], 4.0);
        for (side, &(axis, _)) in SIDE_AXES.iter().enumerate() {
            let at = f.starts[side][s] as usize;
            for &i in &m.solid.indices[at..at + 6] {
                let p = m.solid.vertices[i as usize].position[axis];
                assert_eq!(p, f.planes[side][s], "side {side}");
            }
        }
        assert_eq!(m.solid.sections, [0; 16], "section ends no longer hold");
    }

    #[test]
    fn plants_and_overlays_keep_their_place() {
        let mut w = TestWorld::new();
        // Grass with its fancy side overlays, a flower on it, stone above.
        w.set(8, 64, 8, 2);
        w.set(8, 65, 8, 38);
        w.set(8, 80, 8, 1);
        let mut m = ChunkMesher::new();
        m.fancy_graphics = true;
        let m = m.mesh(&w);
        let f = m.solid.facings.as_deref().expect("grouped by facing");
        // The flower's crossed quads are their own group, section 4.
        assert_eq!(f.starts[6][5] - f.starts[6][4], 4 * 6);
        // Every quad is still there, once.
        let mut quads: Vec<[u32; 6]> = m
            .solid
            .indices
            .chunks_exact(6)
            .map(|q| q.try_into().unwrap())
            .collect();
        let n = quads.len();
        quads.sort();
        quads.dedup();
        assert_eq!(quads.len(), n);
        // A side's overlay comes after the side it lies on (same plane, same
        // group), as it was drawn.
        let s = 4;
        let at = f.starts[2][s] as usize;
        let end = f.starts[2][s + 1] as usize;
        let side: Vec<u32> = m.solid.indices[at..end].to_vec();
        assert_eq!(side.len(), 2 * 6, "the north side and its overlay");
        assert!(side[0] < side[6], "the side's vertices come first");
    }

    /// The signed area of a triangle on the screen of `view`: positive for
    /// one the GPU draws (anticlockwise, `FrontFace::Ccw`), negative for one
    /// it culls.
    fn screen_turn(view: &crate::backend::View, tri: [[f32; 3]; 3]) -> f32 {
        let m = view.projection * view.modelview;
        let p = tri.map(|c| {
            let rel = glam::DVec3::from(c.map(f64::from)) - view.origin;
            let clip = m * rel.as_vec3().extend(1.0);
            assert!(clip.w > 0.0, "in front of the eye");
            glam::Vec2::new(clip.x, clip.y) / clip.w
        });
        (p[1] - p[0]).perp_dot(p[2] - p[0])
    }

    #[test]
    fn faces_left_out_are_those_the_gpu_culls() {
        let mut w = TestWorld::new();
        w.set(5, 64, 5, 1);
        let m = mesh(&w);
        let f = m.solid.facings.as_deref().expect("grouped by facing");
        let centre = glam::Vec3::new(5.5, 64.5, 5.5);
        let mut left_out = 0;
        let steps: Vec<f32> = (-12..=12)
            .map(|i| i as f32 * 0.25)
            .chain([1.0 / 512.0, -1.0 / 512.0, 0.5 + 1.0 / 128.0])
            .collect();
        for &dx in &steps {
            for &dy in &steps {
                for &dz in &steps {
                    let eye = centre + glam::Vec3::new(dx, dy, dz) * 2.0;
                    let look = centre - eye;
                    if look.abs().max_element() < 1.5 {
                        continue; // too close to see the whole cube
                    }
                    let d = look.normalize();
                    let mut c = crate::camera::Camera::new();
                    c.position = eye;
                    c.pitch = (-d.y).asin().to_degrees();
                    c.yaw = (-d.x).atan2(d.z).to_degrees();
                    let view = crate::backend::View::from_camera(&c, 1.0);
                    let e = eye.to_array();
                    for side in 0..6 {
                        if f.seen_from(side, 4, e) {
                            continue;
                        }
                        left_out += 1;
                        let at = f.starts[side][4] as usize;
                        for tri in m.solid.indices[at..at + 6].chunks_exact(3) {
                            let t = [0, 1, 2].map(|k| m.solid.vertices[tri[k] as usize].position);
                            let turn = screen_turn(&view, t);
                            assert!(turn <= 0.0, "side {side} from {eye}: {turn}");
                        }
                    }
                }
            }
        }
        assert!(left_out > 1000, "{left_out}");
    }

    #[test]
    fn vertices_are_bytemuck_pod() {
        fn assert_pod<T: bytemuck::Pod>() {}
        assert_pod::<BlockVertex>();
        assert_eq!(std::mem::size_of::<BlockVertex>(), 32);
    }

    #[test]
    fn quads_split_along_vanillas_diagonal() {
        // The first and third vertex of each RenderBlocks.renderFace* quad.
        let vanilla = [
            ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            ([1.0, 1.0, 1.0], [0.0, 1.0, 0.0]),
            ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            ([0.0, 1.0, 1.0], [1.0, 0.0, 1.0]),
            ([0.0, 1.0, 1.0], [0.0, 0.0, 0.0]),
            ([1.0, 0.0, 1.0], [1.0, 1.0, 0.0]),
        ];
        for (side, (a, b)) in vanilla.into_iter().enumerate() {
            let c = FACE_CORNERS[side];
            assert!(
                (c[0] == a && c[2] == b) || (c[0] == b && c[2] == a),
                "side {side}"
            );
        }
    }

    fn ao_mesher(level: u32) -> ChunkMesher {
        ChunkMesher {
            ambient_occlusion: level,
            ..ChunkMesher::default()
        }
    }

    /// The quad of `m` lying in the plane `axis = value` inside block `b`.
    fn quad_at(m: &ChunkMesh, axis: usize, value: f32, b: [i32; 3]) -> Vec<BlockVertex> {
        m.vertices
            .chunks(4)
            .find(|q| {
                q.iter().all(|v| {
                    v.position[axis] == value
                        && (0..3).all(|k| {
                            k == axis || (b[k] as f32..=b[k] as f32 + 1.0).contains(&v.position[k])
                        })
                })
            })
            .expect("no such face")
            .to_vec()
    }

    #[test]
    fn smooth_lighting_darkens_the_corners_beside_solid_blocks() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        w.set(9, 65, 8, 1);
        let top = quad_at(&ao_mesher(2).mesh(&w).solid, 1, 65.0, [8, 64, 8]);
        for v in &top {
            // (stone 0.2 + three times air 1.0) / 4 on the east side.
            let expect = if v.position[0] == 9.0 { 204 } else { 255 };
            assert_eq!(v.color & 255, expect, "{:?}", v.position);
            assert_eq!(v.light, 240 << 16, "the stone's 0 takes the face's own");
        }
        // ofAoLevel 0 leaves the corners light.
        let none = ChunkMesher {
            ao_level: 0.0,
            ..ao_mesher(2)
        };
        let top = quad_at(&none.mesh(&w).solid, 1, 65.0, [8, 64, 8]);
        assert!(top.iter().all(|v| v.color & 255 == 255));
        // Flat lighting leaves the face even.
        let flat = quad_at(&mesh(&w).solid, 1, 65.0, [8, 64, 8]);
        assert!(flat.iter().all(|v| v.color & 255 == 255));
    }

    #[test]
    fn smooth_lighting_darkens_beside_leaves_and_ice_but_not_glass() {
        // RenderBlocks asks isBlockNormalCube: a material that blocks
        // movement, rendered as a normal block, translucent or not.
        for (id, expect) in [(18, 204), (79, 204), (89, 204), (20, 255), (44, 255)] {
            let mut w = TestWorld::new();
            w.set(8, 64, 8, 1);
            w.set(9, 65, 8, id);
            let top = quad_at(&ao_mesher(2).mesh(&w).solid, 1, 65.0, [8, 64, 8]);
            let v = top.iter().find(|v| v.position[0] == 9.0).unwrap();
            assert_eq!(v.color & 255, expect, "block {id}");
        }
    }

    #[test]
    fn smooth_lighting_averages_the_brightness_round_each_corner() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        // Glowstone: block light 14 beside it at (9, 65, 8).
        w.set(10, 65, 8, 89);
        let top = quad_at(&ao_mesher(2).mesh(&w).solid, 1, 65.0, [8, 64, 8]);
        for v in &top {
            let block = if v.position[0] == 9.0 { 14 * 16 / 4 } else { 0 };
            assert_eq!(v.light, 240 << 16 | block, "{:?}", v.position);
        }
    }

    #[test]
    fn corners_are_read_unless_the_layer_beyond_both_edges_is_solid() {
        // RenderBlocks 1.7 tests the blocks one layer further out than the
        // edges it averages.
        let corner = |w: &TestWorld| {
            let top = quad_at(&ao_mesher(2).mesh(w).solid, 1, 65.0, [8, 64, 8]);
            let v = top
                .iter()
                .find(|v| v.position[0] == 9.0 && v.position[2] == 9.0);
            v.unwrap().color & 255
        };
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 1);
        w.set(9, 65, 9, 1);
        assert_eq!(corner(&w), 204, "the diagonal block darkens the corner");
        w.set(9, 66, 8, 1);
        w.set(8, 66, 9, 1);
        assert_eq!(
            corner(&w),
            255,
            "solid beyond both edges: the edge stands in"
        );
    }

    #[test]
    fn maximum_smooth_lighting_interpolates_the_sides_of_smaller_boxes() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 44); // a bottom stone slab
        w.set(8, 65, 7, 1); // above the block its north face looks at
        let north = |level: u32| -> Vec<(f32, f32)> {
            let q = quad_at(&ao_mesher(level).mesh(&w).solid, 2, 8.0, [8, 64, 8]);
            q.iter()
                .map(|v| (v.position[1], (v.color & 255) as f32))
                .collect()
        };
        // Maximum: the top vertices sit halfway up the corners' shades.
        for (y, c) in north(2) {
            let want = if y == 64.5 { 0.8 * 0.9 } else { 0.8 } * 255.0;
            assert!((c - want).abs() <= 1.0, "{y}: {c}");
        }
        // Minimum: each vertex takes its corner's.
        for (y, c) in north(1) {
            let want = if y == 64.5 { 0.8 * 0.8 } else { 0.8 } * 255.0;
            assert!((c - want).abs() <= 1.0, "{y}: {c}");
        }
    }

    #[test]
    fn glass_and_light_sources_stay_flat_lit() {
        for id in [20, 89] {
            let mut w = TestWorld::new();
            w.set(8, 64, 8, id);
            w.set(9, 65, 8, 1);
            let top = quad_at(&ao_mesher(2).mesh(&w).solid, 1, 65.0, [8, 64, 8]);
            assert!(top.iter().all(|v| v.color & 255 == 255), "block {id}");
        }
    }

    #[test]
    fn fast_leaves_are_opaque_cubes() {
        let mut w = TestWorld::new();
        w.set(8, 64, 8, 18);
        w.set(9, 64, 8, 18);
        w.set(10, 64, 8, 1);
        // Fancy: the leaves show their faces against each other, and the
        // stone its face against them.
        assert_eq!(mesh(&w).solid.quad_count(), 6 + 5 + 6);
        let fast = ChunkMesher {
            fancy_leaves: false,
            ..ChunkMesher::default()
        }
        .mesh(&w)
        .solid;
        assert_eq!(fast.quad_count(), 5 + 4 + 5);
        let opaque = TestWorld::new().tile("leaves_oak_opaque").unwrap();
        let leaf_quads = fast.vertices.chunks(4).filter(|q| q[0].position[0] < 10.0);
        assert!(leaf_quads.into_iter().all(|q| q[0].tile == opaque));
    }
}
