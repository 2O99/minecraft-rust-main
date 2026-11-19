//! `NoiseGeneratorImproved` (improved Perlin noise with vanilla's gradient
//! tables and permutation seeding) and `NoiseGeneratorOctaves`.

use mc_core::JavaRandom;

/// `field_152381_e`, also `field_152384_h` (the 2-D x gradient).
const GRAD_X: [f64; 16] = [
    1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0,
];
/// `field_152382_f`.
const GRAD_Y: [f64; 16] = [
    1.0, 1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0,
];
/// `field_152383_g`, also `field_152385_i` (the 2-D z gradient).
const GRAD_Z: [f64; 16] = [
    0.0, 0.0, 0.0, 0.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 0.0, 1.0, 0.0, -1.0,
];

#[inline]
fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn grad(h: i32, x: f64, y: f64, z: f64) -> f64 {
    let i = (h & 15) as usize;
    GRAD_X[i] * x + GRAD_Y[i] * y + GRAD_Z[i] * z
}

/// `func_76309_a`.
#[inline]
fn grad2(h: i32, x: f64, z: f64) -> f64 {
    let i = (h & 15) as usize;
    GRAD_X[i] * x + GRAD_Z[i] * z
}

/// `(int)d`, minus one if that rounded up (vanilla's inline floor).
#[inline]
fn floor_i(d: f64) -> i32 {
    let i = d as i32;
    if d < i as f64 { i - 1 } else { i }
}

/// `NoiseGeneratorImproved`.
#[derive(Debug, Clone)]
pub struct ImprovedNoise {
    perm: [i32; 512],
    pub x_coord: f64,
    pub y_coord: f64,
    pub z_coord: f64,
}

impl ImprovedNoise {
    pub fn new(rand: &mut JavaRandom) -> Self {
        let x_coord = rand.next_double() * 256.0;
        let y_coord = rand.next_double() * 256.0;
        let z_coord = rand.next_double() * 256.0;
        let mut perm = [0i32; 512];
        for (i, p) in perm.iter_mut().enumerate().take(256) {
            *p = i as i32;
        }
        for i in 0..256 {
            let j = (rand.next_int_bounded(256 - i as i32) + i as i32) as usize;
            perm.swap(i, j);
            perm[i + 256] = perm[i];
        }
        Self {
            perm,
            x_coord,
            y_coord,
            z_coord,
        }
    }

    #[inline]
    fn p(&self, i: i32) -> i32 {
        self.perm[i as usize]
    }

    /// `populateNoiseArray`: adds `noise / amp` into `out`, ordered x, then
    /// z, then y (with vanilla's 2-D path when `ys == 1`).
    #[allow(clippy::too_many_arguments)]
    pub fn populate(
        &self,
        out: &mut [f64],
        x0: f64,
        y0: f64,
        z0: f64,
        xs: usize,
        ys: usize,
        zs: usize,
        sx: f64,
        sy: f64,
        sz: f64,
        amp: f64,
    ) {
        let inv = 1.0 / amp;
        if ys == 1 {
            let mut idx = 0;
            for ix in 0..xs {
                let mut x = x0 + ix as f64 * sx + self.x_coord;
                let xi = floor_i(x);
                let xb = xi & 255;
                x -= xi as f64;
                let u = fade(x);
                for iz in 0..zs {
                    let mut z = z0 + iz as f64 * sz + self.z_coord;
                    let zi = floor_i(z);
                    let zb = zi & 255;
                    z -= zi as f64;
                    let w = fade(z);
                    let a = self.p(xb);
                    let aa = self.p(a) + zb;
                    let b = self.p(xb + 1);
                    let ba = self.p(b) + zb;
                    let l1 = lerp(
                        u,
                        grad2(self.p(aa), x, z),
                        grad(self.p(ba), x - 1.0, 0.0, z),
                    );
                    let l2 = lerp(
                        u,
                        grad(self.p(aa + 1), x, 0.0, z - 1.0),
                        grad(self.p(ba + 1), x - 1.0, 0.0, z - 1.0),
                    );
                    out[idx] += lerp(w, l1, l2) * inv;
                    idx += 1;
                }
            }
            return;
        }
        let mut idx = 0;
        let mut last_y = -1;
        let (mut l1, mut l2, mut l3, mut l4) = (0.0, 0.0, 0.0, 0.0);
        for ix in 0..xs {
            let mut x = x0 + ix as f64 * sx + self.x_coord;
            let xi = floor_i(x);
            let xb = xi & 255;
            x -= xi as f64;
            let u = fade(x);
            for iz in 0..zs {
                let mut z = z0 + iz as f64 * sz + self.z_coord;
                let zi = floor_i(z);
                let zb = zi & 255;
                z -= zi as f64;
                let w = fade(z);
                for iy in 0..ys {
                    let mut y = y0 + iy as f64 * sy + self.y_coord;
                    let yi = floor_i(y);
                    let yb = yi & 255;
                    y -= yi as f64;
                    let v = fade(y);
                    if iy == 0 || yb != last_y {
                        last_y = yb;
                        let a = self.p(xb) + yb;
                        let aa = self.p(a) + zb;
                        let ab = self.p(a + 1) + zb;
                        let b = self.p(xb + 1) + yb;
                        let ba = self.p(b) + zb;
                        let bb = self.p(b + 1) + zb;
                        l1 = lerp(
                            u,
                            grad(self.p(aa), x, y, z),
                            grad(self.p(ba), x - 1.0, y, z),
                        );
                        l2 = lerp(
                            u,
                            grad(self.p(ab), x, y - 1.0, z),
                            grad(self.p(bb), x - 1.0, y - 1.0, z),
                        );
                        l3 = lerp(
                            u,
                            grad(self.p(aa + 1), x, y, z - 1.0),
                            grad(self.p(ba + 1), x - 1.0, y, z - 1.0),
                        );
                        l4 = lerp(
                            u,
                            grad(self.p(ab + 1), x, y - 1.0, z - 1.0),
                            grad(self.p(bb + 1), x - 1.0, y - 1.0, z - 1.0),
                        );
                    }
                    let m1 = lerp(v, l1, l2);
                    let m2 = lerp(v, l3, l4);
                    out[idx] += lerp(w, m1, m2) * inv;
                    idx += 1;
                }
            }
        }
    }
}

/// `MathHelper.floor_double_long`.
#[inline]
fn floor_long(d: f64) -> i64 {
    let l = d as i64;
    if d < l as f64 { l - 1 } else { l }
}

/// `NoiseGeneratorOctaves`.
#[derive(Debug, Clone)]
pub struct OctaveNoise {
    octaves: Vec<ImprovedNoise>,
}

impl OctaveNoise {
    pub fn new(rand: &mut JavaRandom, octaves: usize) -> Self {
        Self {
            octaves: (0..octaves).map(|_| ImprovedNoise::new(rand)).collect(),
        }
    }

    /// `generateNoiseOctaves` (3-D): `out` is resized to `xs * ys * zs`
    /// and overwritten.
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        &self,
        out: &mut Vec<f64>,
        x: i32,
        y: i32,
        z: i32,
        xs: usize,
        ys: usize,
        zs: usize,
        sx: f64,
        sy: f64,
        sz: f64,
    ) {
        out.clear();
        out.resize(xs * ys * zs, 0.0);
        let mut amp = 1.0;
        for o in &self.octaves {
            let mut dx = x as f64 * amp * sx;
            let dy = y as f64 * amp * sy;
            let mut dz = z as f64 * amp * sz;
            let mut lx = floor_long(dx);
            let mut lz = floor_long(dz);
            dx -= lx as f64;
            dz -= lz as f64;
            lx %= 16_777_216;
            lz %= 16_777_216;
            dx += lx as f64;
            dz += lz as f64;
            o.populate(
                out,
                dx,
                dy,
                dz,
                xs,
                ys,
                zs,
                sx * amp,
                sy * amp,
                sz * amp,
                amp,
            );
            amp /= 2.0;
        }
    }

    /// The 2-D overload: `generateNoiseOctaves(out, x, 10, z, xs, 1, zs,
    /// sx, 1.0, sz)`.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_2d(
        &self,
        out: &mut Vec<f64>,
        x: i32,
        z: i32,
        xs: usize,
        zs: usize,
        sx: f64,
        sz: f64,
    ) {
        self.generate(out, x, 10, z, xs, 1, zs, sx, 1.0, sz);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permutation_is_a_permutation_and_deterministic() {
        let a = ImprovedNoise::new(&mut JavaRandom::new(42));
        let b = ImprovedNoise::new(&mut JavaRandom::new(42));
        let mut seen = [false; 256];
        for &p in &a.perm[..256] {
            seen[p as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
        assert_eq!(&a.perm[..256], &a.perm[256..]);
        assert_eq!(a.perm, b.perm);
        assert_eq!(a.x_coord, b.x_coord);
    }

    #[test]
    fn octave_noise_is_bounded_and_varies() {
        let n = OctaveNoise::new(&mut JavaRandom::new(1), 4);
        let mut out = Vec::new();
        n.generate(&mut out, 0, 0, 0, 5, 33, 5, 8.0, 4.0, 8.0);
        assert_eq!(out.len(), 5 * 33 * 5);
        assert!(out.iter().all(|v| v.is_finite() && v.abs() < 20.0));
        assert!(out.iter().any(|&v| (v - out[0]).abs() > 1e-6));
        let mut flat = Vec::new();
        n.generate_2d(&mut flat, 3, 4, 5, 5, 200.0, 200.0);
        assert_eq!(flat.len(), 25);
    }
}
