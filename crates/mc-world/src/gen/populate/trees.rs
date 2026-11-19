//! The tree generators (`WorldGenAbstractTree` subclasses), for population
//! and for saplings. Decorator trees never notify neighbours
//! (`doBlockNotify` false), so every block is set with flags 2; most
//! saplings' trees do (see [`TreeWorld::notifies`]).

use super::ids::*;
use super::world::{
    ChunkSource, GenWorld, NOTIFY, SEND, is_air, is_leaves_material, is_opaque_ctor,
};
use mc_core::{JavaRandom, MathHelper};

/// What a tree generator reads and writes. Population grows its trees in a
/// [`GenWorld`]; a sapling grows one in the game's world
/// (`BlockSapling.func_149878_d`).
pub trait TreeWorld {
    /// `World.getBlock`
    fn block(&mut self, x: i32, y: i32, z: i32) -> u16;

    /// `World.isAirBlock`
    fn is_air_block(&mut self, x: i32, y: i32, z: i32) -> bool {
        is_air(self.block(x, y, z))
    }

    /// `World.setBlock(x, y, z, block, meta, flags)`
    fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool;

    /// Whether the generator was made with `doBlockNotify`, which makes
    /// `WorldGenerator.func_150516_a` set the tree's blocks with flags 3
    /// rather than 2.
    fn notifies(&self) -> bool {
        false
    }
}

impl<S: ChunkSource> TreeWorld for GenWorld<'_, S> {
    fn block(&mut self, x: i32, y: i32, z: i32) -> u16 {
        GenWorld::block(self, x, y, z)
    }

    fn is_air_block(&mut self, x: i32, y: i32, z: i32) -> bool {
        GenWorld::is_air_block(self, x, y, z)
    }

    fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8, flags: u32) -> bool {
        GenWorld::set_block(self, x, y, z, id, meta, flags)
    }
}

/// `Direction.offsetX` / `offsetZ` / `rotateOpposite`.
const DIR_X: [i32; 4] = [0, -1, 0, 1];
const DIR_Z: [i32; 4] = [1, 0, -1, 0];
const ROTATE_OPPOSITE: [usize; 4] = [2, 3, 0, 1];

/// `WorldGenerator.func_150516_a`
pub(super) fn set<W: TreeWorld>(w: &mut W, x: i32, y: i32, z: i32, id: u16, meta: u8) {
    let flags = if w.notifies() { NOTIFY | SEND } else { SEND };
    w.set_block(x, y, z, id, meta, flags);
}

/// `WorldGenAbstractTree.func_150523_a`: blocks a tree may grow through.
fn growable(b: u16) -> bool {
    is_air(b) || is_leaves_material(b) || matches!(b, GRASS | DIRT | LOG | LOG2 | SAPLING | VINE)
}

fn air_or_leaves(b: u16) -> bool {
    is_air(b) || is_leaves_material(b)
}

/// The clearance check most trees share: radius 0 at the base, 1 in
/// between and `top` for the last two layers.
fn clear<W: TreeWorld>(
    w: &mut W,
    x: i32,
    y: i32,
    z: i32,
    h: i32,
    top: i32,
    ok: impl Fn(u16, i32) -> bool,
) -> bool {
    let mut good = true;
    for py in y..=y + 1 + h {
        let mut r = 1;
        if py == y {
            r = 0;
        }
        if py >= y + 1 + h - 2 {
            r = top;
        }
        let mut px = x - r;
        while px <= x + r && good {
            let mut pz = z - r;
            while pz <= z + r && good {
                if (0..256).contains(&py) {
                    if !ok(w.block(px, py, pz), py) {
                        good = false;
                    }
                } else {
                    good = false;
                }
                pz += 1;
            }
            px += 1;
        }
    }
    good
}

/// `WorldGenBigTree`'s instance state. Vanilla keeps one per biome
/// object, and `heightLimit` sticks after its first tree (it's only
/// rolled while 0, and `validTreeLocation` can lower it).
#[derive(Debug, Clone)]
pub struct BigTree {
    rand: JavaRandom,
    height_limit: i32,
    height: i32,
    height_limit_limit: i32,
    leaf_distance_limit: i32,
    scale_width: f64,
    leaf_density: f64,
    base: [i32; 3],
    leaf_nodes: Vec<[i32; 4]>,
}

impl Default for BigTree {
    fn default() -> Self {
        BigTree {
            rand: JavaRandom::new(0),
            height_limit: 0,
            height: 0,
            height_limit_limit: 12,
            leaf_distance_limit: 4,
            scale_width: 1.0,
            leaf_density: 1.0,
            base: [0; 3],
            leaf_nodes: Vec::new(),
        }
    }
}

const OTHER_COORD_PAIRS: [usize; 6] = [2, 0, 0, 1, 2, 1];

impl BigTree {
    /// `setScale`
    pub fn set_scale(&mut self, h: f64, w: f64, d: f64) {
        self.height_limit_limit = (h * 12.0) as i32;
        if h > 0.5 {
            self.leaf_distance_limit = 5;
        }
        self.scale_width = w;
        self.leaf_density = d;
    }

    pub fn generate<W: TreeWorld>(
        &mut self,
        w: &mut W,
        r: &mut JavaRandom,
        x: i32,
        y: i32,
        z: i32,
    ) -> bool {
        let seed = r.next_long();
        self.rand.set_seed(seed);
        self.base = [x, y, z];
        if self.height_limit == 0 {
            self.height_limit = 5 + self.rand.next_int_bounded(self.height_limit_limit);
        }
        if !self.valid_location(w) {
            return false;
        }
        self.leaf_node_list(w);
        self.leaves(w);
        self.trunk(w);
        self.leaf_node_bases(w);
        true
    }

    fn leaf_node_list<W: TreeWorld>(&mut self, w: &mut W) {
        self.height = (self.height_limit as f64 * 0.618) as i32;
        if self.height >= self.height_limit {
            self.height = self.height_limit - 1;
        }
        let d = self.leaf_density * self.height_limit as f64 / 13.0;
        let per_layer = ((1.382 + d * d) as i32).max(1);
        let cap = (per_layer * self.height_limit) as usize;
        let mut nodes: Vec<[i32; 4]> = Vec::with_capacity(cap.max(1));
        let mut ly = self.base[1] + self.height_limit - self.leaf_distance_limit;
        let trunk_top = self.base[1] + self.height;
        let mut rel = ly - self.base[1];
        nodes.push([self.base[0], ly, self.base[2], trunk_top]);
        ly -= 1;
        while rel >= 0 {
            let size = self.layer_size(rel);
            if size < 0.0 {
                ly -= 1;
                rel -= 1;
                continue;
            }
            for _ in 0..per_layer {
                let dist = self.scale_width * size as f64 * (self.rand.next_float() as f64 + 0.328);
                let angle = self.rand.next_float() as f64 * 2.0 * std::f64::consts::PI;
                let nx = MathHelper::floor_double(dist * angle.sin() + self.base[0] as f64 + 0.5);
                let nz = MathHelper::floor_double(dist * angle.cos() + self.base[2] as f64 + 0.5);
                let node = [nx, ly, nz];
                let above = [nx, ly + self.leaf_distance_limit, nz];
                if self.check_line(w, node, above) == -1 {
                    let dx = (self.base[0] - node[0]).abs() as f64;
                    let dz = (self.base[2] - node[2]).abs() as f64;
                    let horiz = (dx * dx + dz * dz).sqrt();
                    let drop = horiz * 0.381;
                    let by = if node[1] as f64 - drop > trunk_top as f64 {
                        trunk_top
                    } else {
                        (node[1] as f64 - drop) as i32
                    };
                    let branch_base = [self.base[0], by, self.base[2]];
                    if self.check_line(w, branch_base, node) == -1 && nodes.len() < cap {
                        nodes.push([nx, ly, nz, by]);
                    }
                }
            }
            ly -= 1;
            rel -= 1;
        }
        self.leaf_nodes = nodes;
    }

    /// `func_150529_a`: a disc of `block` around an axis.
    fn cross_section<W: TreeWorld>(
        &self,
        w: &mut W,
        centre: [i32; 3],
        radius: f32,
        axis: usize,
        block: u16,
    ) {
        let r = (radius as f64 + 0.618) as i32;
        let a = OTHER_COORD_PAIRS[axis];
        let b = OTHER_COORD_PAIRS[axis + 3];
        let mut p = [0i32; 3];
        p[axis] = centre[axis];
        for i in -r..=r {
            p[a] = centre[a] + i;
            for j in -r..=r {
                let fi = (i.abs() as f64) + 0.5;
                let fj = (j.abs() as f64) + 0.5;
                if fi * fi + fj * fj > (radius * radius) as f64 {
                    continue;
                }
                p[b] = centre[b] + j;
                let blk = w.block(p[0], p[1], p[2]);
                if air_or_leaves(blk) {
                    set(w, p[0], p[1], p[2], block, 0);
                }
            }
        }
    }

    fn layer_size(&self, y: i32) -> f32 {
        if (y as f64) < (self.height_limit as f32) as f64 * 0.3 {
            return -1.618;
        }
        let half = self.height_limit as f32 / 2.0;
        let d = self.height_limit as f32 / 2.0 - y as f32;
        let mut s = if d == 0.0 {
            half
        } else if d.abs() >= half {
            0.0
        } else {
            let (h, dd) = (half.abs() as f64, d.abs() as f64);
            (h * h - dd * dd).sqrt() as f32
        };
        s *= 0.5;
        s
    }

    fn leaf_size(&self, y: i32) -> f32 {
        if y >= 0 && y < self.leaf_distance_limit {
            if y != 0 && y != self.leaf_distance_limit - 1 {
                3.0
            } else {
                2.0
            }
        } else {
            -1.0
        }
    }

    fn leaf_node<W: TreeWorld>(&self, w: &mut W, x: i32, y: i32, z: i32) {
        for py in y..y + self.leaf_distance_limit {
            let s = self.leaf_size(py - y);
            self.cross_section(w, [x, py, z], s, 1, LEAVES);
        }
    }

    /// `func_150530_a`: a line of logs, oriented along its main axis.
    fn place_line<W: TreeWorld>(&self, w: &mut W, from: [i32; 3], to: [i32; 3], block: u16) {
        let mut d = [0i32; 3];
        let mut major = 0;
        for i in 0..3 {
            d[i] = to[i] - from[i];
            if d[i].abs() > d[major].abs() {
                major = i;
            }
        }
        if d[major] == 0 {
            return;
        }
        let a = OTHER_COORD_PAIRS[major];
        let b = OTHER_COORD_PAIRS[major + 3];
        let step = if d[major] > 0 { 1 } else { -1 };
        let ra = d[a] as f64 / d[major] as f64;
        let rb = d[b] as f64 / d[major] as f64;
        let end = d[major] + step;
        let mut i = 0;
        while i != end {
            let mut p = [0i32; 3];
            p[major] = MathHelper::floor_double((from[major] + i) as f64 + 0.5);
            p[a] = MathHelper::floor_double(from[a] as f64 + i as f64 * ra + 0.5);
            p[b] = MathHelper::floor_double(from[b] as f64 + i as f64 * rb + 0.5);
            let dx = (p[0] - from[0]).abs();
            let dz = (p[2] - from[2]).abs();
            let m = dx.max(dz);
            let mut meta = 0;
            if m > 0 {
                if dx == m {
                    meta = 4;
                } else if dz == m {
                    meta = 8;
                }
            }
            set(w, p[0], p[1], p[2], block, meta);
            i += step;
        }
    }

    fn leaves<W: TreeWorld>(&self, w: &mut W) {
        for n in &self.leaf_nodes {
            self.leaf_node(w, n[0], n[1], n[2]);
        }
    }

    fn trunk<W: TreeWorld>(&self, w: &mut W) {
        let from = [self.base[0], self.base[1], self.base[2]];
        let to = [self.base[0], self.base[1] + self.height, self.base[2]];
        self.place_line(w, from, to, LOG);
    }

    fn leaf_node_bases<W: TreeWorld>(&self, w: &mut W) {
        let mut from = self.base;
        for n in &self.leaf_nodes {
            let to = [n[0], n[1], n[2]];
            from[1] = n[3];
            let rel = from[1] - self.base[1];
            if rel as f64 >= self.height_limit as f64 * 0.2 {
                self.place_line(w, from, to, LOG);
            }
        }
    }

    /// `checkBlockLine`: −1 if clear, else how far it got.
    fn check_line<W: TreeWorld>(&self, w: &mut W, from: [i32; 3], to: [i32; 3]) -> i32 {
        let mut d = [0i32; 3];
        let mut major = 0;
        for i in 0..3 {
            d[i] = to[i] - from[i];
            if d[i].abs() > d[major].abs() {
                major = i;
            }
        }
        if d[major] == 0 {
            return -1;
        }
        let a = OTHER_COORD_PAIRS[major];
        let b = OTHER_COORD_PAIRS[major + 3];
        let step = if d[major] > 0 { 1 } else { -1 };
        let ra = d[a] as f64 / d[major] as f64;
        let rb = d[b] as f64 / d[major] as f64;
        let end = d[major] + step;
        let mut i = 0;
        while i != end {
            let mut p = [0i32; 3];
            p[major] = from[major] + i;
            p[a] = MathHelper::floor_double(from[a] as f64 + i as f64 * ra);
            p[b] = MathHelper::floor_double(from[b] as f64 + i as f64 * rb);
            if !growable(w.block(p[0], p[1], p[2])) {
                break;
            }
            i += step;
        }
        if i == end { -1 } else { i.abs() }
    }

    fn valid_location<W: TreeWorld>(&mut self, w: &mut W) -> bool {
        let from = self.base;
        let to = [
            self.base[0],
            self.base[1] + self.height_limit - 1,
            self.base[2],
        ];
        let soil = w.block(self.base[0], self.base[1] - 1, self.base[2]);
        if soil != DIRT && soil != GRASS && soil != FARMLAND {
            return false;
        }
        match self.check_line(w, from, to) {
            -1 => true,
            n if n < 6 => false,
            n => {
                self.height_limit = n;
                true
            }
        }
    }
}

/// The tree a biome picked (`func_150567_a`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tree {
    /// `WorldGenTrees(false, minHeight, wood, leaves, vines)`.
    Oak {
        min_height: i32,
        wood: u8,
        leaves: u8,
        vines: bool,
    },
    /// `WorldGenForest(false, tall)` — birch.
    Birch {
        tall: bool,
    },
    Taiga1,
    Taiga2,
    /// `WorldGenShrub(wood, leaves)`
    Shrub {
        wood: u8,
        leaves: u8,
    },
    Swamp,
    /// `WorldGenMegaJungle(false, base, extra, wood, leaves)`
    MegaJungle {
        base: i32,
        extra: i32,
        wood: u8,
        leaves: u8,
    },
    /// `WorldGenMegaPineTree(false, tall)`
    MegaPine {
        tall: bool,
    },
    Savanna,
    Canopy,
    /// The `worldGeneratorBigTree` of this biome object (by id).
    Big(u8),
}

impl Tree {
    pub const OAK: Tree = Tree::Oak {
        min_height: 4,
        wood: 0,
        leaves: 0,
        vines: false,
    };

    /// `generate`
    pub fn generate<W: TreeWorld>(
        self,
        w: &mut W,
        big: &mut BigTree,
        r: &mut JavaRandom,
        x: i32,
        y: i32,
        z: i32,
    ) -> bool {
        match self {
            Tree::Oak {
                min_height,
                wood,
                leaves,
                vines,
            } => oak(w, r, min_height, wood, leaves, vines, x, y, z),
            Tree::Birch { tall } => birch(w, r, tall, x, y, z),
            Tree::Taiga1 => taiga1(w, r, x, y, z),
            Tree::Taiga2 => taiga2(w, r, x, y, z),
            Tree::Shrub { wood, leaves } => shrub(w, r, wood, leaves, x, y, z),
            Tree::Swamp => swamp(w, r, x, y, z),
            Tree::MegaJungle {
                base,
                extra,
                wood,
                leaves,
            } => mega_jungle(w, r, base, extra, wood, leaves, x, y, z),
            Tree::MegaPine { tall } => mega_pine(w, r, tall, x, y, z),
            Tree::Savanna => savanna(w, r, x, y, z),
            Tree::Canopy => canopy(w, r, x, y, z),
            Tree::Big(_) => big.generate(w, r, x, y, z),
        }
    }

    /// `func_150524_b`, run after a successful `generate`.
    pub fn after<W: TreeWorld>(self, w: &mut W, r: &mut JavaRandom, x: i32, y: i32, z: i32) {
        if let Tree::MegaPine { .. } = self {
            podzol(w, r, x, y, z);
        }
    }
}

/// `WorldGenTrees`
#[allow(clippy::too_many_arguments)]
fn oak<W: TreeWorld>(
    w: &mut W,
    r: &mut JavaRandom,
    min_h: i32,
    wood: u8,
    leaves: u8,
    vines: bool,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let h = r.next_int_bounded(3) + min_h;
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    if !clear(w, x, y, z, h, 2, |b, _| growable(b)) {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if !(matches!(soil, GRASS | DIRT | FARMLAND) && y < 256 - h - 1) {
        return false;
    }
    set(w, x, y - 1, z, DIRT, 0);
    for py in y - 3 + h..=y + h {
        let rel = py - (y + h);
        let rad = 1 - rel / 2;
        for px in x - rad..=x + rad {
            let dx = px - x;
            for pz in z - rad..=z + rad {
                let dz = pz - z;
                if dx.abs() != rad || dz.abs() != rad || (r.next_int_bounded(2) != 0 && rel != 0) {
                    let b = w.block(px, py, pz);
                    if air_or_leaves(b) {
                        set(w, px, py, pz, LEAVES, leaves);
                    }
                }
            }
        }
    }
    for i in 0..h {
        let b = w.block(x, y + i, z);
        if air_or_leaves(b) {
            set(w, x, y + i, z, LOG, wood);
            if vines && i > 0 {
                if r.next_int_bounded(3) > 0 && w.is_air_block(x - 1, y + i, z) {
                    set(w, x - 1, y + i, z, VINE, 8);
                }
                if r.next_int_bounded(3) > 0 && w.is_air_block(x + 1, y + i, z) {
                    set(w, x + 1, y + i, z, VINE, 2);
                }
                if r.next_int_bounded(3) > 0 && w.is_air_block(x, y + i, z - 1) {
                    set(w, x, y + i, z - 1, VINE, 1);
                }
                if r.next_int_bounded(3) > 0 && w.is_air_block(x, y + i, z + 1) {
                    set(w, x, y + i, z + 1, VINE, 4);
                }
            }
        }
    }
    if vines {
        for py in y - 3 + h..=y + h {
            let rel = py - (y + h);
            let rad = 2 - rel / 2;
            for px in x - rad..=x + rad {
                for pz in z - rad..=z + rad {
                    if is_leaves_material(w.block(px, py, pz)) {
                        if r.next_int_bounded(4) == 0 && is_air(w.block(px - 1, py, pz)) {
                            hanging_vine(w, px - 1, py, pz, 8);
                        }
                        if r.next_int_bounded(4) == 0 && is_air(w.block(px + 1, py, pz)) {
                            hanging_vine(w, px + 1, py, pz, 2);
                        }
                        if r.next_int_bounded(4) == 0 && is_air(w.block(px, py, pz - 1)) {
                            hanging_vine(w, px, py, pz - 1, 1);
                        }
                        if r.next_int_bounded(4) == 0 && is_air(w.block(px, py, pz + 1)) {
                            hanging_vine(w, px, py, pz + 1, 4);
                        }
                    }
                }
            }
        }
        if r.next_int_bounded(5) == 0 && h > 5 {
            for i in 0..2 {
                for (d, &o) in ROTATE_OPPOSITE.iter().enumerate() {
                    if r.next_int_bounded(4 - i) == 0 {
                        let age = r.next_int_bounded(3) as u8;
                        set(
                            w,
                            x + DIR_X[o],
                            y + h - 5 + i,
                            z + DIR_Z[o],
                            COCOA,
                            age << 2 | d as u8,
                        );
                    }
                }
            }
        }
    }
    true
}

/// `growVines` / `generateVines`: a vine and up to four more below it.
fn hanging_vine<W: TreeWorld>(w: &mut W, x: i32, y: i32, z: i32, meta: u8) {
    set(w, x, y, z, VINE, meta);
    let mut left = 4;
    let mut y = y;
    loop {
        y -= 1;
        if !is_air(w.block(x, y, z)) || left <= 0 {
            return;
        }
        set(w, x, y, z, VINE, meta);
        left -= 1;
    }
}

/// `WorldGenForest` (birch).
fn birch<W: TreeWorld>(w: &mut W, r: &mut JavaRandom, tall: bool, x: i32, y: i32, z: i32) -> bool {
    let mut h = r.next_int_bounded(3) + 5;
    if tall {
        h += r.next_int_bounded(7);
    }
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    if !clear(w, x, y, z, h, 2, |b, _| growable(b)) {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if !(matches!(soil, GRASS | DIRT | FARMLAND) && y < 256 - h - 1) {
        return false;
    }
    set(w, x, y - 1, z, DIRT, 0);
    for py in y - 3 + h..=y + h {
        let rel = py - (y + h);
        let rad = 1 - rel / 2;
        for px in x - rad..=x + rad {
            let dx = px - x;
            for pz in z - rad..=z + rad {
                let dz = pz - z;
                if (dx.abs() != rad || dz.abs() != rad || (r.next_int_bounded(2) != 0 && rel != 0))
                    && air_or_leaves(w.block(px, py, pz))
                {
                    set(w, px, py, pz, LEAVES, 2);
                }
            }
        }
    }
    for i in 0..h {
        if air_or_leaves(w.block(x, y + i, z)) {
            set(w, x, y + i, z, LOG, 2);
        }
    }
    true
}

/// The `Taiga1` / `Taiga2` clearance check: radius 0 below `bare`, then
/// `rad`; stops at the first blocked position.
#[allow(clippy::too_many_arguments)]
fn conifer_clear<W: TreeWorld>(
    w: &mut W,
    x: i32,
    y: i32,
    z: i32,
    h: i32,
    bare: i32,
    rad: i32,
    ok: fn(u16) -> bool,
) -> bool {
    let mut good = true;
    let mut py = y;
    while py <= y + 1 + h && good {
        let r = if py - y < bare { 0 } else { rad };
        let mut px = x - r;
        while px <= x + r && good {
            let mut pz = z - r;
            while pz <= z + r && good {
                if (0..256).contains(&py) {
                    if !ok(w.block(px, py, pz)) {
                        good = false;
                    }
                } else {
                    good = false;
                }
                pz += 1;
            }
            px += 1;
        }
        py += 1;
    }
    good
}

/// `WorldGenTaiga1`
fn taiga1<W: TreeWorld>(w: &mut W, r: &mut JavaRandom, x: i32, y: i32, z: i32) -> bool {
    let h = r.next_int_bounded(5) + 7;
    let bare = h - r.next_int_bounded(2) - 3;
    let crown = h - bare;
    let max_r = 1 + r.next_int_bounded(crown + 1);
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    if !conifer_clear(w, x, y, z, h, bare, max_r, growable) {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if !(matches!(soil, GRASS | DIRT) && y < 256 - h - 1) {
        return false;
    }
    set(w, x, y - 1, z, DIRT, 0);
    let mut rad = 0;
    let mut py = y + h;
    while py >= y + bare {
        for px in x - rad..=x + rad {
            let dx = px - x;
            for pz in z - rad..=z + rad {
                let dz = pz - z;
                if (dx.abs() != rad || dz.abs() != rad || rad <= 0)
                    && !is_opaque_ctor(w.block(px, py, pz))
                {
                    set(w, px, py, pz, LEAVES, 1);
                }
            }
        }
        if rad >= 1 && py == y + bare + 1 {
            rad -= 1;
        } else if rad < max_r {
            rad += 1;
        }
        py -= 1;
    }
    for i in 0..h - 1 {
        if air_or_leaves(w.block(x, y + i, z)) {
            set(w, x, y + i, z, LOG, 1);
        }
    }
    true
}

/// `WorldGenTaiga2`
fn taiga2<W: TreeWorld>(w: &mut W, r: &mut JavaRandom, x: i32, y: i32, z: i32) -> bool {
    let h = r.next_int_bounded(4) + 6;
    let bare = 1 + r.next_int_bounded(2);
    let crown = h - bare;
    let max_r = 2 + r.next_int_bounded(2);
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    if !conifer_clear(w, x, y, z, h, bare, max_r, air_or_leaves) {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if !(matches!(soil, GRASS | DIRT | FARMLAND) && y < 256 - h - 1) {
        return false;
    }
    set(w, x, y - 1, z, DIRT, 0);
    let mut rad = r.next_int_bounded(2);
    let mut limit = 1;
    let mut reset = 0;
    for i in 0..=crown {
        let py = y + h - i;
        for px in x - rad..=x + rad {
            let dx = px - x;
            for pz in z - rad..=z + rad {
                let dz = pz - z;
                if (dx.abs() != rad || dz.abs() != rad || rad <= 0)
                    && !is_opaque_ctor(w.block(px, py, pz))
                {
                    set(w, px, py, pz, LEAVES, 1);
                }
            }
        }
        if rad >= limit {
            rad = reset;
            reset = 1;
            limit += 1;
            if limit > max_r {
                limit = max_r;
            }
        } else {
            rad += 1;
        }
    }
    let cut = r.next_int_bounded(3);
    for i in 0..h - cut {
        if air_or_leaves(w.block(x, y + i, z)) {
            set(w, x, y + i, z, LOG, 1);
        }
    }
    true
}

/// `WorldGenShrub` (jungle bushes).
fn shrub<W: TreeWorld>(
    w: &mut W,
    r: &mut JavaRandom,
    wood: u8,
    leaves: u8,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let mut y = y;
    loop {
        let b = w.block(x, y, z);
        if air_or_leaves(b) && y > 0 {
            y -= 1;
        } else {
            break;
        }
    }
    let b = w.block(x, y, z);
    if b == DIRT || b == GRASS {
        y += 1;
        set(w, x, y, z, LOG, wood);
        for py in y..=y + 2 {
            let rel = py - y;
            let rad = 2 - rel;
            for px in x - rad..=x + rad {
                let dx = px - x;
                for pz in z - rad..=z + rad {
                    let dz = pz - z;
                    if (dx.abs() != rad || dz.abs() != rad || r.next_int_bounded(2) != 0)
                        && !is_opaque_ctor(w.block(px, py, pz))
                    {
                        set(w, px, py, pz, LEAVES, leaves);
                    }
                }
            }
        }
    }
    true
}

/// `WorldGenSwamp`
fn swamp<W: TreeWorld>(w: &mut W, r: &mut JavaRandom, x: i32, y: i32, z: i32) -> bool {
    let h = r.next_int_bounded(4) + 5;
    let mut y = y;
    while super::world::is_water_material(w.block(x, y - 1, z)) {
        y -= 1;
    }
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    let base = y;
    if !clear(w, x, y, z, h, 3, |b, py| {
        if air_or_leaves(b) {
            true
        } else if b != WATER && b != FLOWING_WATER {
            false
        } else {
            py <= base
        }
    }) {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if !(matches!(soil, GRASS | DIRT) && y < 256 - h - 1) {
        return false;
    }
    set(w, x, y - 1, z, DIRT, 0);
    for py in y - 3 + h..=y + h {
        let rel = py - (y + h);
        let rad = 2 - rel / 2;
        for px in x - rad..=x + rad {
            let dx = px - x;
            for pz in z - rad..=z + rad {
                let dz = pz - z;
                if (dx.abs() != rad || dz.abs() != rad || (r.next_int_bounded(2) != 0 && rel != 0))
                    && !is_opaque_ctor(w.block(px, py, pz))
                {
                    set(w, px, py, pz, LEAVES, 0);
                }
            }
        }
    }
    for i in 0..h {
        let b = w.block(x, y + i, z);
        if air_or_leaves(b) || b == FLOWING_WATER || b == WATER {
            set(w, x, y + i, z, LOG, 0);
        }
    }
    for py in y - 3 + h..=y + h {
        let rel = py - (y + h);
        let rad = 2 - rel / 2;
        for px in x - rad..=x + rad {
            for pz in z - rad..=z + rad {
                if is_leaves_material(w.block(px, py, pz)) {
                    if r.next_int_bounded(4) == 0 && is_air(w.block(px - 1, py, pz)) {
                        hanging_vine(w, px - 1, py, pz, 8);
                    }
                    if r.next_int_bounded(4) == 0 && is_air(w.block(px + 1, py, pz)) {
                        hanging_vine(w, px + 1, py, pz, 2);
                    }
                    if r.next_int_bounded(4) == 0 && is_air(w.block(px, py, pz - 1)) {
                        hanging_vine(w, px, py, pz - 1, 1);
                    }
                    if r.next_int_bounded(4) == 0 && is_air(w.block(px, py, pz + 1)) {
                        hanging_vine(w, px, py, pz + 1, 4);
                    }
                }
            }
        }
    }
    true
}

// --- huge trees -----------------------------------------------------------

/// `WorldGenHugeTrees.func_150533_a`
fn huge_height(r: &mut JavaRandom, base: i32, extra: i32) -> i32 {
    let mut h = r.next_int_bounded(3) + base;
    if extra > 1 {
        h += r.next_int_bounded(extra);
    }
    h
}

/// `func_150537_a`: room to grow, and dirt under all four trunk columns.
fn huge_can_grow<W: TreeWorld>(w: &mut W, x: i32, y: i32, z: i32, h: i32) -> bool {
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    let mut good = true;
    for py in y..=y + 1 + h {
        let mut rad = 2;
        if py == y {
            rad = 1;
        }
        if py >= y + 1 + h - 2 {
            rad = 2;
        }
        let mut px = x - rad;
        while px <= x + rad && good {
            let mut pz = z - rad;
            while pz <= z + rad && good {
                if (0..256).contains(&py) {
                    if !growable(w.block(px, py, pz)) {
                        good = false;
                    }
                } else {
                    good = false;
                }
                pz += 1;
            }
            px += 1;
        }
    }
    if !good {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if (soil == GRASS || soil == DIRT) && y >= 2 {
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            w.set_block(x + dx, y - 1, z + dz, DIRT, 0, SEND);
        }
        true
    } else {
        false
    }
}

/// `func_150535_a`: a 2×2-centred leaf disc.
fn huge_disc<W: TreeWorld>(w: &mut W, x: i32, y: i32, z: i32, rad: i32, leaves: u8) {
    let r2 = rad * rad;
    for px in x - rad..=x + rad + 1 {
        let dx = px - x;
        for pz in z - rad..=z + rad + 1 {
            let dz = pz - z;
            let (ex, ez) = (dx - 1, dz - 1);
            if (dx * dx + dz * dz <= r2
                || ex * ex + ez * ez <= r2
                || dx * dx + ez * ez <= r2
                || ex * ex + dz * dz <= r2)
                && air_or_leaves(w.block(px, y, pz))
            {
                set(w, px, y, pz, LEAVES, leaves);
            }
        }
    }
}

/// `func_150534_b`: a 1×1-centred leaf disc.
fn small_disc<W: TreeWorld>(w: &mut W, x: i32, y: i32, z: i32, rad: i32, leaves: u8) {
    let r2 = rad * rad;
    for px in x - rad..=x + rad {
        let dx = px - x;
        for pz in z - rad..=z + rad {
            let dz = pz - z;
            if dx * dx + dz * dz <= r2 && air_or_leaves(w.block(px, y, pz)) {
                set(w, px, y, pz, LEAVES, leaves);
            }
        }
    }
}

/// `WorldGenMegaJungle`
#[allow(clippy::too_many_arguments)]
fn mega_jungle<W: TreeWorld>(
    w: &mut W,
    r: &mut JavaRandom,
    base: i32,
    extra: i32,
    wood: u8,
    leaves: u8,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let h = huge_height(r, base, extra);
    if !huge_can_grow(w, x, y, z, h) {
        return false;
    }
    // func_150543_c
    let top = y + h;
    for py in top - 2..=top {
        let rel = py - top;
        huge_disc(w, x, py, z, 2 + 1 - rel, leaves);
    }
    let mut by = y + h - 2 - r.next_int_bounded(4);
    while by > y + h / 2 {
        let angle = r.next_float() * std::f32::consts::PI * 2.0;
        let mut bx = x + (0.5 + MathHelper::cos(angle) * 4.0) as i32;
        let mut bz = z + (0.5 + MathHelper::sin(angle) * 4.0) as i32;
        for i in 0..5 {
            bx = x + (1.5 + MathHelper::cos(angle) * i as f32) as i32;
            bz = z + (1.5 + MathHelper::sin(angle) * i as f32) as i32;
            set(w, bx, by - 3 + i / 2, bz, LOG, wood);
        }
        let n = 1 + r.next_int_bounded(2);
        for py in by - n..=by {
            let rel = py - by;
            small_disc(w, bx, py, bz, 1 - rel, leaves);
        }
        by -= 2 + r.next_int_bounded(4);
    }
    for i in 0..h {
        if air_or_leaves(w.block(x, y + i, z)) {
            set(w, x, y + i, z, LOG, wood);
            if i > 0 {
                if r.next_int_bounded(3) > 0 && w.is_air_block(x - 1, y + i, z) {
                    set(w, x - 1, y + i, z, VINE, 8);
                }
                if r.next_int_bounded(3) > 0 && w.is_air_block(x, y + i, z - 1) {
                    set(w, x, y + i, z - 1, VINE, 1);
                }
            }
        }
        if i < h - 1 {
            if air_or_leaves(w.block(x + 1, y + i, z)) {
                set(w, x + 1, y + i, z, LOG, wood);
                if i > 0 {
                    if r.next_int_bounded(3) > 0 && w.is_air_block(x + 2, y + i, z) {
                        set(w, x + 2, y + i, z, VINE, 2);
                    }
                    if r.next_int_bounded(3) > 0 && w.is_air_block(x + 1, y + i, z - 1) {
                        set(w, x + 1, y + i, z - 1, VINE, 1);
                    }
                }
            }
            if air_or_leaves(w.block(x + 1, y + i, z + 1)) {
                set(w, x + 1, y + i, z + 1, LOG, wood);
                if i > 0 {
                    if r.next_int_bounded(3) > 0 && w.is_air_block(x + 2, y + i, z + 1) {
                        set(w, x + 2, y + i, z + 1, VINE, 2);
                    }
                    if r.next_int_bounded(3) > 0 && w.is_air_block(x + 1, y + i, z + 2) {
                        set(w, x + 1, y + i, z + 2, VINE, 4);
                    }
                }
            }
            if air_or_leaves(w.block(x, y + i, z + 1)) {
                set(w, x, y + i, z + 1, LOG, wood);
                if i > 0 {
                    if r.next_int_bounded(3) > 0 && w.is_air_block(x - 1, y + i, z + 1) {
                        set(w, x - 1, y + i, z + 1, VINE, 8);
                    }
                    if r.next_int_bounded(3) > 0 && w.is_air_block(x, y + i, z + 2) {
                        set(w, x, y + i, z + 2, VINE, 4);
                    }
                }
            }
        }
    }
    true
}

/// `WorldGenMegaPineTree` (base 13, extra 15, spruce wood and leaves).
fn mega_pine<W: TreeWorld>(
    w: &mut W,
    r: &mut JavaRandom,
    tall: bool,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let h = huge_height(r, 13, 15);
    if !huge_can_grow(w, x, y, z, h) {
        return false;
    }
    // func_150541_c
    let top = y + h;
    let mut crown = r.next_int_bounded(5);
    crown += if tall { 13 } else { 3 };
    let mut prev = 0;
    for py in top - crown..=top {
        let d = top - py;
        let rad = MathHelper::floor_float(d as f32 / crown as f32 * 3.5);
        let bump = if d > 0 && rad == prev && py & 1 == 0 {
            1
        } else {
            0
        };
        huge_disc(w, x, py, z, rad + bump, 1);
        prev = rad;
    }
    for i in 0..h {
        if air_or_leaves(w.block(x, y + i, z)) {
            set(w, x, y + i, z, LOG, 1);
        }
        if i < h - 1 {
            for (dx, dz) in [(1, 0), (1, 1), (0, 1)] {
                if air_or_leaves(w.block(x + dx, y + i, z + dz)) {
                    set(w, x + dx, y + i, z + dz, LOG, 1);
                }
            }
        }
    }
    true
}

/// `WorldGenMegaPineTree.func_150524_b`: podzol around the trunk.
fn podzol<W: TreeWorld>(w: &mut W, r: &mut JavaRandom, x: i32, y: i32, z: i32) {
    podzol_patch(w, x - 1, y, z - 1);
    podzol_patch(w, x + 2, y, z - 1);
    podzol_patch(w, x - 1, y, z + 2);
    podzol_patch(w, x + 2, y, z + 2);
    for _ in 0..5 {
        let n = r.next_int_bounded(64);
        let (a, b) = (n % 8, n / 8);
        if a == 0 || a == 7 || b == 0 || b == 7 {
            podzol_patch(w, x - 3 + a, y, z - 3 + b);
        }
    }
}

fn podzol_patch<W: TreeWorld>(w: &mut W, x: i32, y: i32, z: i32) {
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            if dx.abs() != 2 || dz.abs() != 2 {
                podzol_column(w, x + dx, y, z + dz);
            }
        }
    }
}

fn podzol_column<W: TreeWorld>(w: &mut W, x: i32, y: i32, z: i32) {
    let mut py = y + 2;
    while py >= y - 3 {
        let b = w.block(x, py, z);
        if b == GRASS || b == DIRT {
            set(w, x, py, z, DIRT, 2);
            break;
        }
        if !is_air(b) && py < y {
            break;
        }
        py -= 1;
    }
}

/// `WorldGenSavannaTree` (acacia).
fn savanna<W: TreeWorld>(w: &mut W, r: &mut JavaRandom, x: i32, y: i32, z: i32) -> bool {
    let h = r.next_int_bounded(3) + r.next_int_bounded(3) + 5;
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    if !clear(w, x, y, z, h, 2, |b, _| growable(b)) {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if !(matches!(soil, GRASS | DIRT) && y < 256 - h - 1) {
        return false;
    }
    set(w, x, y - 1, z, DIRT, 0);
    let leaf = |w: &mut W, x: i32, y: i32, z: i32| {
        if air_or_leaves(w.block(x, y, z)) {
            set(w, x, y, z, LEAVES2, 0);
        }
    };
    let dir = r.next_int_bounded(4) as usize;
    let bend = h - r.next_int_bounded(4) - 1;
    let mut lean = 3 - r.next_int_bounded(3);
    let (mut tx, mut tz) = (x, z);
    let mut top = 0;
    for i in 0..h {
        let py = y + i;
        if i >= bend && lean > 0 {
            tx += DIR_X[dir];
            tz += DIR_Z[dir];
            lean -= 1;
        }
        if air_or_leaves(w.block(tx, py, tz)) {
            set(w, tx, py, tz, LOG2, 0);
            top = py;
        }
    }
    for dx in -1i32..=1 {
        for dz in -1i32..=1 {
            leaf(w, tx + dx, top + 1, tz + dz);
        }
    }
    leaf(w, tx + 2, top + 1, tz);
    leaf(w, tx - 2, top + 1, tz);
    leaf(w, tx, top + 1, tz + 2);
    leaf(w, tx, top + 1, tz - 2);
    for dx in -3i32..=3 {
        for dz in -3i32..=3 {
            if dx.abs() != 3 || dz.abs() != 3 {
                leaf(w, tx + dx, top, tz + dz);
            }
        }
    }
    let (mut tx, mut tz) = (x, z);
    let dir2 = r.next_int_bounded(4) as usize;
    if dir2 != dir {
        let start = bend - r.next_int_bounded(2) - 1;
        let mut len = 1 + r.next_int_bounded(3);
        let mut top = 0;
        let mut i = start;
        while i < h && len > 0 {
            if i >= 1 {
                let py = y + i;
                tx += DIR_X[dir2];
                tz += DIR_Z[dir2];
                if air_or_leaves(w.block(tx, py, tz)) {
                    set(w, tx, py, tz, LOG2, 0);
                    top = py;
                }
            }
            i += 1;
            len -= 1;
        }
        if top > 0 {
            for dx in -1i32..=1 {
                for dz in -1i32..=1 {
                    leaf(w, tx + dx, top + 1, tz + dz);
                }
            }
            for dx in -2i32..=2 {
                for dz in -2i32..=2 {
                    if dx.abs() != 2 || dz.abs() != 2 {
                        leaf(w, tx + dx, top, tz + dz);
                    }
                }
            }
        }
    }
    true
}

/// `WorldGenCanopyTree` (dark oak).
fn canopy<W: TreeWorld>(w: &mut W, r: &mut JavaRandom, x: i32, y: i32, z: i32) -> bool {
    let h = r.next_int_bounded(3) + r.next_int_bounded(2) + 6;
    if !(y >= 1 && y + h < 256) {
        return false;
    }
    if !clear(w, x, y, z, h, 2, |b, _| growable(b)) {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if !(matches!(soil, GRASS | DIRT) && y < 256 - h - 1) {
        return false;
    }
    for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
        set(w, x + dx, y - 1, z + dz, DIRT, 0);
    }
    let leaf = |w: &mut W, x: i32, y: i32, z: i32| {
        if is_air(w.block(x, y, z)) {
            set(w, x, y, z, LEAVES2, 1);
        }
    };
    let dir = r.next_int_bounded(4) as usize;
    let bend = h - r.next_int_bounded(4);
    let mut lean = 2 - r.next_int_bounded(3);
    let (mut tx, mut tz) = (x, z);
    let mut top = 0;
    for i in 0..h {
        let py = y + i;
        if i >= bend && lean > 0 {
            tx += DIR_X[dir];
            tz += DIR_Z[dir];
            lean -= 1;
        }
        if air_or_leaves(w.block(tx, py, tz)) {
            set(w, tx, py, tz, LOG2, 1);
            set(w, tx + 1, py, tz, LOG2, 1);
            set(w, tx, py, tz + 1, LOG2, 1);
            set(w, tx + 1, py, tz + 1, LOG2, 1);
            top = py;
        }
    }
    for a in -2i32..=0 {
        for b in -2i32..=0 {
            let dy = -1;
            leaf(w, tx + a, top + dy, tz + b);
            leaf(w, 1 + tx - a, top + dy, tz + b);
            leaf(w, tx + a, top + dy, 1 + tz - b);
            leaf(w, 1 + tx - a, top + dy, 1 + tz - b);
            if (a > -2 || b > -1) && (a != -1 || b != -2) {
                let dy = 1;
                leaf(w, tx + a, top + dy, tz + b);
                leaf(w, 1 + tx - a, top + dy, tz + b);
                leaf(w, tx + a, top + dy, 1 + tz - b);
                leaf(w, 1 + tx - a, top + dy, 1 + tz - b);
            }
        }
    }
    if r.next_boolean() {
        leaf(w, tx, top + 2, tz);
        leaf(w, tx + 1, top + 2, tz);
        leaf(w, tx + 1, top + 2, tz + 1);
        leaf(w, tx, top + 2, tz + 1);
    }
    for a in -3i32..=4 {
        for b in -3i32..=4 {
            if (a != -3 || b != -3)
                && (a != -3 || b != 4)
                && (a != 4 || b != -3)
                && (a != 4 || b != 4)
                && (a.abs() < 3 || b.abs() < 3)
            {
                leaf(w, tx + a, top, tz + b);
            }
        }
    }
    for a in -1i32..=2 {
        for b in -1i32..=2 {
            if (!(0..=1).contains(&a) || !(0..=1).contains(&b)) && r.next_int_bounded(3) <= 0 {
                let n = r.next_int_bounded(3) + 2;
                for i in 0..n {
                    set(w, x + a, top - i - 1, z + b, LOG2, 1);
                }
                for c in -1i32..=1 {
                    for d in -1i32..=1 {
                        leaf(w, tx + a + c, top, tz + b + d);
                    }
                }
                for c in -2i32..=2 {
                    for d in -2i32..=2 {
                        if c.abs() != 2 || d.abs() != 2 {
                            leaf(w, tx + a + c, top - 1, tz + b + d);
                        }
                    }
                }
            }
        }
    }
    true
}
