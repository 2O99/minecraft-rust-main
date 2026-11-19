//! `NoiseGeneratorSimplex` and `NoiseGeneratorPerlin` (the 2-D simplex
//! octave generator vanilla names "Perlin").
//!
//! Bit-exact ports: biome colouring (swamp grass, temperature falloff with
//! altitude) and terrain generation sample these with fixed seeds, so the
//! floating-point operations follow the Java order.

use mc_core::JavaRandom;

const GRAD3: [[i32; 3]; 12] = [
    [1, 1, 0],
    [-1, 1, 0],
    [1, -1, 0],
    [-1, -1, 0],
    [1, 0, 1],
    [-1, 0, 1],
    [1, 0, -1],
    [-1, 0, -1],
    [0, 1, 1],
    [0, -1, 1],
    [0, 1, -1],
    [0, -1, -1],
];

/// `NoiseGeneratorSimplex.field_151614_a` (`sqrt(3)`).
fn sqrt3() -> f64 {
    3.0f64.sqrt()
}

/// `NoiseGeneratorSimplex.func_151607_a` — a floor that maps exact
/// non-positive integers one lower (Java's quirk, preserved).
fn fast_floor(v: f64) -> i32 {
    if v > 0.0 { v as i32 } else { v as i32 - 1 }
}

fn dot(g: &[i32; 3], x: f64, y: f64) -> f64 {
    g[0] as f64 * x + g[1] as f64 * y
}

/// `NoiseGeneratorSimplex`.
#[derive(Debug, Clone)]
pub struct SimplexNoise {
    perm: [i32; 512],
    pub x_offset: f64,
    pub y_offset: f64,
    pub z_offset: f64,
}

impl SimplexNoise {
    pub fn new(rand: &mut JavaRandom) -> Self {
        let x_offset = rand.next_double() * 256.0;
        let y_offset = rand.next_double() * 256.0;
        let z_offset = rand.next_double() * 256.0;
        let mut perm = [0i32; 512];
        for (i, p) in perm.iter_mut().take(256).enumerate() {
            *p = i as i32;
        }
        for i in 0..256 {
            let j = rand.next_int_bounded(256 - i as i32) as usize + i;
            perm.swap(i, j);
            perm[i + 256] = perm[i];
        }
        Self {
            perm,
            x_offset,
            y_offset,
            z_offset,
        }
    }

    fn corners(&self, x: f64, y: f64) -> f64 {
        let s = sqrt3();
        let f2 = 0.5 * (s - 1.0);
        let g2 = (3.0 - s) / 6.0;
        let skew = (x + y) * f2;
        let i = fast_floor(x + skew);
        let j = fast_floor(y + skew);
        let t = (i + j) as f64 * g2;
        let x0 = x - (i as f64 - t);
        let y0 = y - (j as f64 - t);
        let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
        let x1 = x0 - i1 as f64 + g2;
        let y1 = y0 - j1 as f64 + g2;
        let x2 = x0 - 1.0 + 2.0 * g2;
        let y2 = y0 - 1.0 + 2.0 * g2;
        let ii = (i & 255) as usize;
        let jj = (j & 255) as usize;
        let p = &self.perm;
        let gi0 = (p[ii + p[jj] as usize] % 12) as usize;
        let gi1 = (p[ii + i1 + p[jj + j1] as usize] % 12) as usize;
        let gi2 = (p[ii + 1 + p[jj + 1] as usize] % 12) as usize;
        let corner = |tx: f64, ty: f64, g: usize| {
            let mut t = 0.5 - tx * tx - ty * ty;
            if t < 0.0 {
                0.0
            } else {
                t *= t;
                t * t * dot(&GRAD3[g], tx, ty)
            }
        };
        70.0 * (corner(x0, y0, gi0) + corner(x1, y1, gi1) + corner(x2, y2, gi2))
    }

    /// `func_151605_a(x, y)` — one sample, without the generator offsets.
    pub fn sample(&self, x: f64, y: f64) -> f64 {
        self.corners(x, y)
    }

    /// `func_151606_a` — adds `noise * amplitude` over a `w × h` grid.
    #[allow(clippy::too_many_arguments)]
    pub fn add_grid(
        &self,
        out: &mut [f64],
        x: f64,
        z: f64,
        w: usize,
        h: usize,
        sx: f64,
        sz: f64,
        amplitude: f64,
    ) {
        let mut k = 0;
        for zi in 0..h {
            let zz = (z + zi as f64) * sz + self.y_offset;
            for xi in 0..w {
                let xx = (x + xi as f64) * sx + self.x_offset;
                out[k] += self.corners(xx, zz) * amplitude;
                k += 1;
            }
        }
    }
}

/// `NoiseGeneratorPerlin`: octaves of [`SimplexNoise`].
#[derive(Debug, Clone)]
pub struct PerlinNoise {
    octaves: Vec<SimplexNoise>,
}

impl PerlinNoise {
    pub fn new(rand: &mut JavaRandom, octaves: usize) -> Self {
        Self {
            octaves: (0..octaves).map(|_| SimplexNoise::new(rand)).collect(),
        }
    }

    /// `func_151601_a(x, z)`.
    pub fn sample(&self, x: f64, z: f64) -> f64 {
        let mut sum = 0.0;
        let mut scale = 1.0;
        for o in &self.octaves {
            sum += o.sample(x * scale, z * scale) / scale;
            scale /= 2.0;
        }
        sum
    }

    /// `func_151600_a` — a `w × h` grid with lacunarity `lac` and
    /// persistence `pers` (vanilla's `func_151599_a` passes 0.5).
    #[allow(clippy::too_many_arguments)]
    pub fn grid(
        &self,
        out: &mut Vec<f64>,
        x: f64,
        z: f64,
        w: usize,
        h: usize,
        sx: f64,
        sz: f64,
        lac: f64,
        pers: f64,
    ) {
        out.clear();
        out.resize(w * h, 0.0);
        let mut freq = 1.0;
        let mut amp = 1.0;
        for o in &self.octaves {
            o.add_grid(
                out,
                x,
                z,
                w,
                h,
                sx * freq * amp,
                sz * freq * amp,
                0.55 / amp,
            );
            freq *= lac;
            amp *= pers;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values from the original `NoiseGeneratorPerlin` compiled from the
    /// Java source with a JDK (a test oracle only; no JVM is involved at runtime).
    #[test]
    fn perlin_matches_java() {
        let n = PerlinNoise::new(&mut JavaRandom::new(2345), 1);
        let cases = [
            (0.0, 0.0, REF[0]),
            (10.5, -3.25, REF[1]),
            (-123.0 * 0.0225, 456.0 * 0.0225, REF[2]),
        ];
        for (x, z, want) in cases {
            assert_eq!(n.sample(x, z), want, "({x}, {z})");
        }
        let n = PerlinNoise::new(&mut JavaRandom::new(1234), 4);
        assert_eq!(n.sample(1.0 / 8.0, 7.0 / 8.0), REF[3]);
        let mut grid = Vec::new();
        n.grid(&mut grid, 3.0, 5.0, 4, 2, 0.0625, 0.0625, 1.0, 0.5);
        assert_eq!(grid[5], REF[4]);
    }

    const REF: [f64; 5] = [
        0.0,
        -0.6343260794339238,
        0.08838242364224057,
        1.160281616106454,
        -0.007104286089424816,
    ];
}
