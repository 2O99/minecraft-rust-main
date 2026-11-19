//! The `GenLayer` biome pipeline (`net.minecraft.world.gen.layer`).
//!
//! Layers form a tree; each one asks its parent for a padded area and
//! transforms it. Every layer's seeds and random draws follow vanilla
//! exactly, so a world seed yields the same biome map as 1.7.10. Layers
//! are immutable after [`Layer::init_world_seed`]; the per-position
//! `chunkSeed` lives in a local [`Rng`], so a stack can be shared across
//! threads. Vanilla's `IntCache` is an allocation pool and is not needed.

use super::biome_class::{
    BiomeClass, TempCategory, biomes_equal, class_of, is_ocean, lookup, temp_category,
};

const MUL: i64 = 6_364_136_223_846_793_005;
const ADD: i64 = 1_442_695_040_888_963_407;

#[inline]
fn step(s: i64) -> i64 {
    s.wrapping_mul(s.wrapping_mul(MUL).wrapping_add(ADD))
}

/// The world type options that change biome generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerWorldType {
    Default,
    /// `DEFAULT_1_1`: the old warm-biome list.
    Default11,
    /// `LARGE_BIOMES`: biome size 6 instead of 4.
    LargeBiomes,
    /// `AMPLIFIED` (same layers as default).
    Amplified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EdgeMode {
    CoolWarm,
    HeatIce,
    Special,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Island,
    FuzzyZoom,
    Zoom,
    AddIsland,
    RemoveTooMuchOcean,
    AddSnow,
    Edge(EdgeMode),
    AddMushroomIsland,
    DeepOcean,
    RiverInit,
    Biome { old: bool },
    BiomeEdge,
    Hills,
    River,
    Smooth,
    RareBiome,
    Shore,
    RiverMix,
    VoronoiZoom,
}

/// `chunkSeed` state for one `getInts` position.
struct Rng {
    chunk: i64,
    world: i64,
}

impl Rng {
    /// `initChunkSeed`.
    fn new(world: i64, x: i64, z: i64) -> Self {
        let mut c = world;
        c = step(c).wrapping_add(x);
        c = step(c).wrapping_add(z);
        c = step(c).wrapping_add(x);
        c = step(c).wrapping_add(z);
        Rng { chunk: c, world }
    }

    /// `nextInt`.
    fn next_int(&mut self, n: i32) -> i32 {
        let mut r = ((self.chunk >> 24) % n as i64) as i32;
        if r < 0 {
            r += n;
        }
        self.chunk = step(self.chunk).wrapping_add(self.world);
        r
    }

    /// `func_151619_a`: one of the arguments at random.
    fn pick(&mut self, v: &[i32]) -> i32 {
        v[self.next_int(v.len() as i32) as usize]
    }

    /// `func_151617_b`: the majority of four, else a random one. The
    /// branches follow vanilla's order, which decides when `pick` (and its
    /// RNG step) runs.
    #[allow(clippy::if_same_then_else)]
    fn mode_or_random(&mut self, a: i32, b: i32, c: i32, d: i32) -> i32 {
        if b == c && c == d {
            b
        } else if a == b && a == c {
            a
        } else if a == b && a == d {
            a
        } else if a == c && a == d {
            a
        } else if a == b && c != d {
            a
        } else if a == c && b != d {
            a
        } else if a == d && b != c {
            a
        } else if b == c && a != d {
            b
        } else if b == d && a != c {
            b
        } else if c == d && a != b {
            c
        } else {
            self.pick(&[a, b, c, d])
        }
    }
}

/// One `GenLayer`.
#[derive(Debug, Clone)]
pub struct Layer {
    kind: Kind,
    base_seed: i64,
    world_seed: i64,
    parent: Option<Box<Layer>>,
    /// `GenLayerHills.field_151628_d` / `GenLayerRiverMix`'s river chain.
    parent2: Option<Box<Layer>>,
}

impl Layer {
    fn new(kind: Kind, seed: i64, parent: Option<Layer>) -> Self {
        let mut b = seed;
        for _ in 0..3 {
            b = step(b).wrapping_add(seed);
        }
        Layer {
            kind,
            base_seed: b,
            world_seed: 0,
            parent: parent.map(Box::new),
            parent2: None,
        }
    }

    fn with(kind: Kind, seed: i64, parent: Layer) -> Self {
        Self::new(kind, seed, Some(parent))
    }

    fn with2(kind: Kind, seed: i64, parent: Layer, parent2: Layer) -> Self {
        let mut l = Self::new(kind, seed, Some(parent));
        l.parent2 = Some(Box::new(parent2));
        l
    }

    /// `GenLayerZoom.magnify`.
    fn magnify(seed: i64, mut l: Layer, n: usize) -> Layer {
        for i in 0..n {
            l = Layer::with(Kind::Zoom, seed + i as i64, l);
        }
        l
    }

    /// `initWorldGenSeed`. Only `parent` recurses, except in `RiverMix`
    /// which initialises both chains. `GenLayerHills` does not initialise
    /// its river chain, so the two zoom layers vanilla creates for it keep
    /// a world seed of 0 (their shared `RiverInit` ancestor is initialised
    /// through the river chain); see [`Layer::init_hills_river`].
    pub fn init_world_seed(&mut self, seed: i64) {
        self.world_seed = seed;
        match self.kind {
            Kind::RiverMix => {
                if let Some(p) = &mut self.parent {
                    p.init_world_seed(seed);
                }
                if let Some(p) = &mut self.parent2 {
                    p.init_world_seed(seed);
                }
            }
            _ => {
                if let Some(p) = &mut self.parent {
                    p.init_world_seed(seed);
                }
                if self.kind == Kind::Hills
                    && let Some(p) = &mut self.parent2
                {
                    p.init_hills_river(seed);
                }
            }
        }
        let mut w = self.world_seed;
        for _ in 0..3 {
            w = step(w).wrapping_add(self.base_seed);
        }
        self.world_seed = w;
    }

    /// The zoom layers above `RiverInit` in the hills' river input are
    /// never initialised by vanilla; the `RiverInit` below them is.
    fn init_hills_river(&mut self, seed: i64) {
        if self.kind == Kind::Zoom {
            if let Some(p) = &mut self.parent {
                p.init_hills_river(seed);
            }
        } else {
            self.init_world_seed(seed);
        }
    }

    fn rng(&self, x: i32, z: i32) -> Rng {
        Rng::new(self.world_seed, x as i64, z as i64)
    }

    fn parent_ints(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        self.parent
            .as_ref()
            .expect("layer has a parent")
            .ints(x, z, w, h)
    }

    /// `getInts(x, z, w, h)`: a row-major `w × h` area.
    pub fn ints(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        match self.kind {
            Kind::Island => self.island(x, z, w, h),
            Kind::Zoom | Kind::FuzzyZoom => self.zoom(x, z, w, h),
            Kind::AddIsland => self.add_island(x, z, w, h),
            Kind::RemoveTooMuchOcean => self.cross(x, z, w, h, |r, c, n| {
                if c == 0 && n.iter().all(|&v| v == 0) && r.next_int(2) == 0 {
                    1
                } else {
                    c
                }
            }),
            Kind::AddSnow => self.cross(x, z, w, h, |r, c, _| {
                if c == 0 {
                    0
                } else {
                    match r.next_int(6) {
                        0 => 4,
                        1 => 3,
                        _ => 1,
                    }
                }
            }),
            Kind::Edge(EdgeMode::CoolWarm) => self.cross(x, z, w, h, |_, c, n| {
                if c == 1 && n.iter().any(|&v| v == 3 || v == 4) {
                    2
                } else {
                    c
                }
            }),
            Kind::Edge(EdgeMode::HeatIce) => self.cross_unseeded(x, z, w, h, |c, n| {
                if c == 4 && n.iter().any(|&v| v == 1 || v == 2) {
                    3
                } else {
                    c
                }
            }),
            Kind::Edge(EdgeMode::Special) => self.point(x, z, w, h, |r, v| {
                if v != 0 && r.next_int(13) == 0 {
                    v | (((1 + r.next_int(15)) << 8) & 3840)
                } else {
                    v
                }
            }),
            Kind::AddMushroomIsland => self.add_mushroom(x, z, w, h),
            Kind::DeepOcean => self.cross_unseeded(x, z, w, h, |c, n| {
                if c == 0 && n.iter().filter(|&&v| v == 0).count() > 3 {
                    24
                } else {
                    c
                }
            }),
            Kind::RiverInit => {
                self.point(
                    x,
                    z,
                    w,
                    h,
                    |r, v| {
                        if v > 0 { r.next_int(299_999) + 2 } else { 0 }
                    },
                )
            }
            Kind::Biome { old } => self.point(x, z, w, h, |r, v| biome(r, v, old)),
            Kind::BiomeEdge => self.cross(x, z, w, h, biome_edge),
            Kind::Hills => self.hills(x, z, w, h),
            Kind::River => self.river(x, z, w, h),
            Kind::Smooth => self.smooth(x, z, w, h),
            Kind::RareBiome => self.cross(x, z, w, h, |r, c, _| {
                if r.next_int(57) == 0 && c == 1 {
                    129
                } else {
                    c
                }
            }),
            Kind::Shore => self.cross(x, z, w, h, shore),
            Kind::RiverMix => self.river_mix(x, z, w, h),
            Kind::VoronoiZoom => self.voronoi(x, z, w, h),
        }
    }

    /// A seeded per-position transform with no neighbours.
    fn point(
        &self,
        x: i32,
        z: i32,
        w: usize,
        h: usize,
        f: impl Fn(&mut Rng, i32) -> i32,
    ) -> Vec<i32> {
        let p = self.parent_ints(x, z, w, h);
        let mut out = vec![0; w * h];
        for j in 0..h {
            for i in 0..w {
                let mut r = self.rng(x + i as i32, z + j as i32);
                out[i + j * w] = f(&mut r, p[i + j * w]);
            }
        }
        out
    }

    /// The padded "plus" neighbourhood shared by most layers: centre and
    /// `[north, east, west, south]`, seeded before the closure runs.
    fn cross(
        &self,
        x: i32,
        z: i32,
        w: usize,
        h: usize,
        f: impl Fn(&mut Rng, i32, [i32; 4]) -> i32,
    ) -> Vec<i32> {
        let pw = w + 2;
        let p = self.parent_ints(x - 1, z - 1, pw, h + 2);
        let mut out = vec![0; w * h];
        for j in 0..h {
            for i in 0..w {
                let c = p[i + 1 + (j + 1) * pw];
                let n = [
                    p[i + 1 + j * pw],
                    p[i + 2 + (j + 1) * pw],
                    p[i + (j + 1) * pw],
                    p[i + 1 + (j + 2) * pw],
                ];
                let mut r = self.rng(x + i as i32, z + j as i32);
                out[i + j * w] = f(&mut r, c, n);
            }
        }
        out
    }

    /// [`Layer::cross`] for layers that never draw a random number.
    fn cross_unseeded(
        &self,
        x: i32,
        z: i32,
        w: usize,
        h: usize,
        f: impl Fn(i32, [i32; 4]) -> i32,
    ) -> Vec<i32> {
        self.cross(x, z, w, h, |_, c, n| f(c, n))
    }

    fn island(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let mut out = vec![0; w * h];
        for j in 0..h {
            for i in 0..w {
                let mut r = self.rng(x + i as i32, z + j as i32);
                out[i + j * w] = (r.next_int(10) == 0) as i32;
            }
        }
        let (wi, hi) = (w as i32, h as i32);
        if x > -wi && x <= 0 && z > -hi && z <= 0 {
            out[(-x + -z * wi) as usize] = 1;
        }
        out
    }

    fn zoom(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let px = x >> 1;
        let pz = z >> 1;
        let pw = (w >> 1) + 2;
        let ph = (h >> 1) + 2;
        let p = self.parent_ints(px, pz, pw, ph);
        let zw = (pw - 1) << 1;
        let zh = (ph - 1) << 1;
        let mut buf = vec![0; zw * zh];
        let fuzzy = self.kind == Kind::FuzzyZoom;
        for j in 0..ph - 1 {
            let mut idx = (j << 1) * zw;
            let mut a = p[j * pw];
            let mut b = p[(j + 1) * pw];
            for i in 0..pw - 1 {
                let mut r = self.rng((i as i32 + px) << 1, (j as i32 + pz) << 1);
                let c = p[i + 1 + j * pw];
                let d = p[i + 1 + (j + 1) * pw];
                buf[idx] = a;
                buf[idx + zw] = r.pick(&[a, b]);
                idx += 1;
                buf[idx] = r.pick(&[a, c]);
                buf[idx + zw] = if fuzzy {
                    r.pick(&[a, c, b, d])
                } else {
                    r.mode_or_random(a, c, b, d)
                };
                idx += 1;
                a = c;
                b = d;
            }
        }
        let mut out = vec![0; w * h];
        for j in 0..h {
            let src = (j + (z & 1) as usize) * zw + (x & 1) as usize;
            out[j * w..j * w + w].copy_from_slice(&buf[src..src + w]);
        }
        out
    }

    /// The four diagonal neighbours and the centre.
    fn diagonals(p: &[i32], i: usize, j: usize, pw: usize) -> ([i32; 4], i32) {
        (
            [
                p[i + j * pw],
                p[i + 2 + j * pw],
                p[i + (j + 2) * pw],
                p[i + 2 + (j + 2) * pw],
            ],
            p[i + 1 + (j + 1) * pw],
        )
    }

    fn add_island(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let pw = w + 2;
        let p = self.parent_ints(x - 1, z - 1, pw, h + 2);
        let mut out = vec![0; w * h];
        for j in 0..h {
            for i in 0..w {
                let ([a, b, c, d], e) = Self::diagonals(&p, i, j, pw);
                let mut r = self.rng(x + i as i32, z + j as i32);
                out[i + j * w] = if e == 0 && (a != 0 || b != 0 || c != 0 || d != 0) {
                    let mut n = 1;
                    let mut v = 1;
                    for k in [a, b, c, d] {
                        if k != 0 {
                            let roll = r.next_int(n);
                            n += 1;
                            if roll == 0 {
                                v = k;
                            }
                        }
                    }
                    if r.next_int(3) == 0 {
                        v
                    } else if v == 4 {
                        4
                    } else {
                        0
                    }
                } else if e > 0 && (a == 0 || b == 0 || c == 0 || d == 0) {
                    if r.next_int(5) == 0 {
                        if e == 4 { 4 } else { 0 }
                    } else {
                        e
                    }
                } else {
                    e
                };
            }
        }
        out
    }

    fn add_mushroom(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let pw = w + 2;
        let p = self.parent_ints(x - 1, z - 1, pw, h + 2);
        let mut out = vec![0; w * h];
        for j in 0..h {
            for i in 0..w {
                let (d, e) = Self::diagonals(&p, i, j, pw);
                let mut r = self.rng(x + i as i32, z + j as i32);
                out[i + j * w] = if e == 0 && d.iter().all(|&v| v == 0) && r.next_int(100) == 0 {
                    14
                } else {
                    e
                };
            }
        }
        out
    }

    fn hills(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let pw = w + 2;
        let p = self.parent_ints(x - 1, z - 1, pw, h + 2);
        let rv = self
            .parent2
            .as_ref()
            .expect("hills has a river input")
            .ints(x - 1, z - 1, pw, h + 2);
        let mut out = vec![0; w * h];
        for j in 0..h {
            for i in 0..w {
                let mut r = self.rng(x + i as i32, z + j as i32);
                let c = p[i + 1 + (j + 1) * pw];
                let k = rv[i + 1 + (j + 1) * pw];
                let hilly = (k - 2) % 29 == 0;
                out[i + j * w] = if c != 0 && k >= 2 && (k - 2) % 29 == 1 && c < 128 {
                    if lookup(c + 128).is_some() {
                        c + 128
                    } else {
                        c
                    }
                } else if r.next_int(3) != 0 && !hilly {
                    c
                } else {
                    let mut m = match c {
                        2 => 17,
                        4 => 18,
                        27 => 28,
                        29 => 1,
                        5 => 19,
                        32 => 33,
                        30 => 31,
                        1 => {
                            if r.next_int(3) == 0 {
                                18
                            } else {
                                4
                            }
                        }
                        12 => 13,
                        21 => 22,
                        0 => 24,
                        3 => 34,
                        35 => 36,
                        _ if biomes_equal(c, 38) => 37,
                        24 if r.next_int(3) == 0 => {
                            if r.next_int(2) == 0 {
                                1
                            } else {
                                4
                            }
                        }
                        _ => c,
                    };
                    if hilly && m != c {
                        m = if lookup(m + 128).is_some() {
                            m + 128
                        } else {
                            c
                        };
                    }
                    if m == c {
                        c
                    } else {
                        let n = [
                            p[i + 1 + j * pw],
                            p[i + 2 + (j + 1) * pw],
                            p[i + (j + 1) * pw],
                            p[i + 1 + (j + 2) * pw],
                        ];
                        if n.iter().filter(|&&v| biomes_equal(v, c)).count() >= 3 {
                            m
                        } else {
                            c
                        }
                    }
                };
            }
        }
        out
    }

    fn river(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let f = |v: i32| if v >= 2 { 2 + (v & 1) } else { v };
        self.cross_unseeded(x, z, w, h, |c, n| {
            let c = f(c);
            if n.iter().all(|&v| f(v) == c) { -1 } else { 7 }
        })
    }

    fn smooth(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let pw = w + 2;
        let p = self.parent_ints(x - 1, z - 1, pw, h + 2);
        let mut out = vec![0; w * h];
        for j in 0..h {
            for i in 0..w {
                let west = p[i + (j + 1) * pw];
                let east = p[i + 2 + (j + 1) * pw];
                let north = p[i + 1 + j * pw];
                let south = p[i + 1 + (j + 2) * pw];
                let mut c = p[i + 1 + (j + 1) * pw];
                if west == east && north == south {
                    let mut r = self.rng(x + i as i32, z + j as i32);
                    c = if r.next_int(2) == 0 { west } else { north };
                } else {
                    if west == east {
                        c = west;
                    }
                    if north == south {
                        c = north;
                    }
                }
                out[i + j * w] = c;
            }
        }
        out
    }

    fn river_mix(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let b = self.parent_ints(x, z, w, h);
        let rv = self
            .parent2
            .as_ref()
            .expect("river mix has a river chain")
            .ints(x, z, w, h);
        b.iter()
            .zip(&rv)
            .map(|(&b, &r)| {
                if b == 0 || b == 24 || r != 7 {
                    b
                } else if b == 12 {
                    11
                } else if b == 14 || b == 15 {
                    15
                } else {
                    r & 255
                }
            })
            .collect()
    }

    fn voronoi(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        let x = x - 2;
        let z = z - 2;
        let px = x >> 2;
        let pz = z >> 2;
        let pw = (w >> 2) + 2;
        let ph = (h >> 2) + 2;
        let p = self.parent_ints(px, pz, pw, ph);
        let zw = (pw - 1) << 2;
        let zh = (ph - 1) << 2;
        let mut buf = vec![0; zw * zh];
        let jitter = |r: &mut Rng| (r.next_int(1024) as f64 / 1024.0 - 0.5) * 3.6;
        for j in 0..ph - 1 {
            let mut a = p[j * pw];
            let mut c = p[(j + 1) * pw];
            for i in 0..pw - 1 {
                let (ii, jj) = (i as i32 + px, j as i32 + pz);
                let mut r = self.rng(ii << 2, jj << 2);
                let ax = jitter(&mut r);
                let az = jitter(&mut r);
                let mut r = self.rng((ii + 1) << 2, jj << 2);
                let bx = jitter(&mut r) + 4.0;
                let bz = jitter(&mut r);
                let mut r = self.rng(ii << 2, (jj + 1) << 2);
                let cx = jitter(&mut r);
                let cz = jitter(&mut r) + 4.0;
                let mut r = self.rng((ii + 1) << 2, (jj + 1) << 2);
                let dx = jitter(&mut r) + 4.0;
                let dz = jitter(&mut r) + 4.0;
                let b = p[i + 1 + j * pw] & 255;
                let d = p[i + 1 + (j + 1) * pw] & 255;
                for ry in 0..4 {
                    let row = ((j << 2) + ry) * zw + (i << 2);
                    let fy = ry as f64;
                    for rx in 0..4 {
                        let idx = row + rx;
                        let fx = rx as f64;
                        let da = (fy - az) * (fy - az) + (fx - ax) * (fx - ax);
                        let db = (fy - bz) * (fy - bz) + (fx - bx) * (fx - bx);
                        let dc = (fy - cz) * (fy - cz) + (fx - cx) * (fx - cx);
                        let dd = (fy - dz) * (fy - dz) + (fx - dx) * (fx - dx);
                        buf[idx] = if da < db && da < dc && da < dd {
                            a
                        } else if db < da && db < dc && db < dd {
                            b
                        } else if dc < da && dc < db && dc < dd {
                            c
                        } else {
                            d
                        };
                    }
                }
                a = b;
                c = d;
            }
        }
        let mut out = vec![0; w * h];
        for j in 0..h {
            let src = (j + (z & 3) as usize) * zw + (x & 3) as usize;
            out[j * w..j * w + w].copy_from_slice(&buf[src..src + w]);
        }
        out
    }
}

/// `GenLayerBiome`: climate value (with special bits) → biome id.
fn biome(r: &mut Rng, v: i32, old: bool) -> i32 {
    const WARM: [i32; 6] = [2, 2, 2, 35, 35, 1];
    const WARM_OLD: [i32; 6] = [2, 4, 3, 6, 1, 5];
    const MEDIUM: [i32; 6] = [4, 29, 3, 1, 27, 6];
    const COLD: [i32; 4] = [4, 3, 5, 1];
    const ICE: [i32; 4] = [12, 12, 12, 30];
    let special = (v & 3840) >> 8;
    let v = v & !3840;
    if is_ocean(v) || v == 14 {
        return v;
    }
    match v {
        1 if special > 0 => {
            if r.next_int(3) == 0 {
                39
            } else {
                38
            }
        }
        1 => {
            let l: &[i32] = if old { &WARM_OLD } else { &WARM };
            r.pick(l)
        }
        2 if special > 0 => 21,
        2 => r.pick(&MEDIUM),
        3 if special > 0 => 32,
        3 => r.pick(&COLD),
        4 => r.pick(&ICE),
        _ => 14,
    }
}

/// `GenLayerBiomeEdge.func_151634_b`.
fn compatible(a: i32, b: i32) -> bool {
    if biomes_equal(a, b) {
        return true;
    }
    match (lookup(a), lookup(b)) {
        (Some(x), Some(y)) => {
            let (p, q) = (temp_category(x), temp_category(y));
            p == q || p == TempCategory::Medium || q == TempCategory::Medium
        }
        _ => false,
    }
}

/// `GenLayerBiomeEdge`.
fn biome_edge(_: &mut Rng, c: i32, n: [i32; 4]) -> i32 {
    // func_151636_a: extreme hills next to an incompatible climate.
    if biomes_equal(c, 3) {
        return if n.iter().all(|&v| compatible(v, 3)) {
            c
        } else {
            20
        };
    }
    // func_151635_b: plateau / mega taiga borders.
    for (from, to) in [(38, 37), (39, 37), (32, 5)] {
        if c == from {
            return if n.iter().all(|&v| biomes_equal(v, from)) {
                c
            } else {
                to
            };
        }
    }
    match c {
        2 if n.contains(&12) => 34,
        6 if n.iter().any(|&v| v == 2 || v == 30 || v == 12) => 1,
        6 if n.contains(&21) => 23,
        _ => c,
    }
}

/// `GenLayerShore.func_151631_c`.
fn jungle_compatible(v: i32) -> bool {
    lookup(v).is_some_and(|b| class_of(b) == BiomeClass::Jungle)
        || matches!(v, 23 | 21 | 22 | 4 | 5)
        || is_ocean(v)
}

/// `GenLayerShore`.
fn shore(_: &mut Rng, c: i32, n: [i32; 4]) -> i32 {
    let b = lookup(c);
    let near_ocean = n.iter().any(|&v| is_ocean(v));
    // func_151632_a: replace with `edge` when next to an ocean.
    let edge = |edge: i32| {
        if is_ocean(c) || !near_ocean { c } else { edge }
    };
    if c == 14 {
        if n.contains(&0) { 15 } else { c }
    } else if b.is_some_and(|b| class_of(b) == BiomeClass::Jungle) {
        if !n.iter().all(|&v| jungle_compatible(v)) {
            23
        } else if near_ocean {
            16
        } else {
            c
        }
    } else if c == 3 || c == 34 || c == 20 {
        edge(25)
    } else if b.is_some_and(|b| b.enable_snow) {
        edge(26)
    } else if c == 37 || c == 38 {
        if near_ocean
            || n.iter()
                .all(|&v| lookup(v).is_some_and(|b| class_of(b) == BiomeClass::Mesa))
        {
            c
        } else {
            2
        }
    } else if c != 0 && c != 24 && c != 7 && c != 6 {
        if near_ocean { 16 } else { c }
    } else {
        c
    }
}

/// The biome stack of one world: `initializeAllBiomeGenerators`.
#[derive(Debug, Clone)]
pub struct BiomeLayers {
    /// `genBiomes` (`GenLayerRiverMix`, 1:4 scale).
    pub gen_biomes: Layer,
    /// `biomeIndexLayer` (`GenLayerVoronoiZoom`, 1:1 scale).
    pub biome_index: Layer,
}

fn continents() -> Layer {
    use Kind::*;
    let mut l = Layer::new(Island, 1, None);
    l = Layer::with(FuzzyZoom, 2000, l);
    l = Layer::with(AddIsland, 1, l);
    l = Layer::with(Zoom, 2001, l);
    l = Layer::with(AddIsland, 2, l);
    l = Layer::with(AddIsland, 50, l);
    l = Layer::with(AddIsland, 70, l);
    l = Layer::with(RemoveTooMuchOcean, 2, l);
    l = Layer::with(AddSnow, 2, l);
    l = Layer::with(AddIsland, 3, l);
    l = Layer::with(Edge(EdgeMode::CoolWarm), 2, l);
    l = Layer::with(Edge(EdgeMode::HeatIce), 2, l);
    l = Layer::with(Edge(EdgeMode::Special), 3, l);
    l = Layer::with(Zoom, 2002, l);
    l = Layer::with(Zoom, 2003, l);
    l = Layer::with(AddIsland, 4, l);
    l = Layer::with(AddMushroomIsland, 5, l);
    l = Layer::with(DeepOcean, 4, l);
    Layer::magnify(1000, l, 0)
}

fn river_init() -> Layer {
    Layer::with(Kind::RiverInit, 100, Layer::magnify(1000, continents(), 0))
}

impl BiomeLayers {
    pub fn new(seed: i64, ty: LayerWorldType) -> Self {
        use Kind::*;
        let size = if ty == LayerWorldType::LargeBiomes {
            6
        } else {
            4
        };
        let old = ty == LayerWorldType::Default11;
        let biomes = Layer::with(Biome { old }, 200, continents());
        let biomes = Layer::with(BiomeEdge, 1000, Layer::magnify(1000, biomes, 2));
        let hills = Layer::with2(Hills, 1000, biomes, Layer::magnify(1000, river_init(), 2));
        let rivers = Layer::magnify(1000, Layer::magnify(1000, river_init(), 2), size);
        let rivers = Layer::with(Smooth, 1000, Layer::with(River, 1, rivers));
        let mut l = Layer::with(RareBiome, 1001, hills);
        for i in 0..size {
            l = Layer::with(Zoom, 1000 + i as i64, l);
            if i == 0 {
                l = Layer::with(AddIsland, 3, l);
            }
            if i == 1 {
                l = Layer::with(Shore, 1000, l);
            }
        }
        let l = Layer::with(Smooth, 1000, l);
        let mut mix = Layer::with2(RiverMix, 100, l, rivers);
        let mut voronoi = Layer::with(VoronoiZoom, 10, mix.clone());
        mix.init_world_seed(seed);
        voronoi.init_world_seed(seed);
        BiomeLayers {
            gen_biomes: mix,
            biome_index: voronoi,
        }
    }

    /// `WorldChunkManager.getBiomesForGeneration` as registry ids.
    pub fn biomes_for_generation(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        self.gen_biomes.ints(x, z, w, h)
    }

    /// `WorldChunkManager.getBiomeGenAt` (1:1 block scale).
    pub fn biomes_at(&self, x: i32, z: i32, w: usize, h: usize) -> Vec<i32> {
        self.biome_index.ints(x, z, w, h)
    }

    /// `WorldChunkManager.func_150795_a` (`findBiomePosition`): a random
    /// position within `radius` of (x, z) whose biome is in `allowed`.
    pub fn find_biome_position(
        &self,
        x: i32,
        z: i32,
        radius: i32,
        allowed: &[u8],
        rand: &mut mc_core::JavaRandom,
    ) -> Option<(i32, i32)> {
        let x0 = (x - radius) >> 2;
        let z0 = (z - radius) >> 2;
        let x1 = (x + radius) >> 2;
        let z1 = (z + radius) >> 2;
        let w = (x1 - x0 + 1) as usize;
        let h = (z1 - z0 + 1) as usize;
        let ints = self.gen_biomes.ints(x0, z0, w, h);
        let mut found = None;
        let mut count = 0;
        for (k, &id) in ints.iter().enumerate() {
            let bx = (x0 + (k % w) as i32) << 2;
            let bz = (z0 + (k / w) as i32) << 2;
            let ok = lookup(id).is_some_and(|b| allowed.contains(&b.id));
            if ok && (found.is_none() || rand.next_int_bounded(count + 1) == 0) {
                found = Some((bx, bz));
                count += 1;
            }
        }
        found
    }

    /// `areBiomesViable`.
    pub fn are_biomes_viable(&self, x: i32, z: i32, radius: i32, allowed: &[u8]) -> bool {
        let x0 = (x - radius) >> 2;
        let z0 = (z - radius) >> 2;
        let x1 = (x + radius) >> 2;
        let z1 = (z + radius) >> 2;
        let w = (x1 - x0 + 1) as usize;
        let h = (z1 - z0 + 1) as usize;
        self.gen_biomes
            .ints(x0, z0, w, h)
            .iter()
            .all(|&id| lookup(id).is_some_and(|b| allowed.contains(&b.id)))
    }
}

/// Map a layer value to the id stored in chunk biome arrays
/// (`biomeList[v].biomeID`; e.g. 161 is the same object as 160).
pub fn stored_biome_id(v: i32) -> u8 {
    lookup(v).map_or(0, |b| b.id)
}

/// `WorldChunkManager.biomesToSpawnIn`.
pub const SPAWN_BIOMES: [u8; 7] = [4, 1, 5, 19, 18, 21, 22];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_seed_mixing_matches_java() {
        // GenLayer(1L).baseSeed, computed by hand with Java long overflow.
        let l = Layer::new(Kind::Island, 1, None);
        let mut b: i64 = 1;
        for _ in 0..3 {
            b = b
                .wrapping_mul(b.wrapping_mul(MUL).wrapping_add(ADD))
                .wrapping_add(1);
        }
        assert_eq!(l.base_seed, b);
    }

    #[test]
    fn island_forces_land_at_origin() {
        let mut l = Layer::new(Kind::Island, 1, None);
        l.init_world_seed(0);
        let v = l.ints(-2, -2, 5, 5);
        assert_eq!(v[2 + 2 * 5], 1);
    }

    #[test]
    fn stack_is_deterministic() {
        let a = BiomeLayers::new(12345, LayerWorldType::Default);
        let b = BiomeLayers::new(12345, LayerWorldType::Default);
        assert_eq!(a.biomes_at(0, 0, 16, 16), b.biomes_at(0, 0, 16, 16));
        let all = a.biomes_for_generation(-64, -64, 128, 128);
        assert!(all.iter().all(|&v| lookup(v).is_some()));
    }
}
