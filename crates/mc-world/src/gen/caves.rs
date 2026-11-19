//! `MapGenBase`, `MapGenCaves` and `MapGenRavine`: tunnels and ravines
//! carved into a chunk from every source chunk within 8 chunks.

use super::ChunkBuffer;
use super::biome_class::blocks::*;
use mc_core::{JavaRandom, MathHelper};
use std::f32::consts::PI;

const RANGE: i32 = 8;

/// `MapGenBase.func_151539_a`: seed a random per source chunk and call
/// `carve` for each.
fn for_each_source(
    world_seed: i64,
    cx: i32,
    cz: i32,
    mut carve: impl FnMut(&mut JavaRandom, i32, i32),
) {
    let mut r = JavaRandom::new(world_seed);
    let a = r.next_long();
    let b = r.next_long();
    for sx in cx - RANGE..=cx + RANGE {
        for sz in cz - RANGE..=cz + RANGE {
            let s = (sx as i64).wrapping_mul(a) ^ (sz as i64).wrapping_mul(b) ^ world_seed;
            r.set_seed(s);
            carve(&mut r, sx, sz);
        }
    }
}

/// What a carver needs from the chunk being generated.
pub struct CarveTarget<'a> {
    pub cx: i32,
    pub cz: i32,
    pub buf: &'a mut ChunkBuffer,
    /// `getBiomeGenForCoords(x, z).topBlock` for a column (local x, z).
    pub top_block: &'a dyn Fn(usize, usize) -> u16,
}

#[derive(Clone, Copy)]
struct Tunnel {
    x: f64,
    y: f64,
    z: f64,
    width: f32,
    yaw: f32,
    pitch: f32,
    start: i32,
    end: i32,
    y_scale: f64,
}

#[inline]
fn floor(v: f64) -> i32 {
    MathHelper::floor_double(v)
}

/// The carving box of one step, or `None` if it misses the chunk.
#[allow(clippy::too_many_arguments)]
fn bounds(t: &Tunnel, cx: i32, cz: i32, hr: f64, vr: f64) -> (i32, i32, i32, i32, i32, i32) {
    let x0 = (floor(t.x - hr) - cx * 16 - 1).max(0);
    let x1 = (floor(t.x + hr) - cx * 16 + 1).min(16);
    let y0 = (floor(t.y - vr) - 1).max(1);
    let y1 = (floor(t.y + vr) + 1).min(248);
    let z0 = (floor(t.z - hr) - cz * 16 - 1).max(0);
    let z1 = (floor(t.z + hr) - cz * 16 + 1).min(16);
    (x0, x1, y0, y1, z0, z1)
}

/// The water scan both carvers do before carving (including vanilla's
/// skip of interior columns' middles).
fn touches_water(buf: &ChunkBuffer, b: (i32, i32, i32, i32, i32, i32)) -> bool {
    let (x0, x1, y0, y1, z0, z1) = b;
    for x in x0..x1 {
        for z in z0..z1 {
            let mut y = y1 + 1;
            while y >= y0 - 1 {
                if (0..256).contains(&y) {
                    let id = buf.ids[(((x * 16 + z) * 256) + y) as usize];
                    if id == FLOWING_WATER || id == WATER {
                        return true;
                    }
                    if y != y0 - 1 && x != x0 && x != x1 - 1 && z != z0 && z != z1 - 1 {
                        y = y0;
                    }
                }
                y -= 1;
            }
        }
    }
    false
}

/// Carve one box. `inside(dx, dy, dz, y)` decides each block; `lava` is
/// the block placed below y = 10. Vanilla's index starts one block above
/// the tested `y`, which this keeps.
#[allow(clippy::too_many_arguments)]
fn carve_box(
    t: &mut CarveTarget,
    tun: &Tunnel,
    hr: f64,
    vr: f64,
    b: (i32, i32, i32, i32, i32, i32),
    lava: u16,
    inside: impl Fn(f64, f64, f64, i32) -> bool,
) {
    let (x0, x1, y0, y1, z0, z1) = b;
    for x in x0..x1 {
        let dx = ((x + t.cx * 16) as f64 + 0.5 - tun.x) / hr;
        for z in z0..z1 {
            let dz = ((z + t.cz * 16) as f64 + 0.5 - tun.z) / hr;
            let mut idx = ((x * 16 + z) * 256 + y1) as usize;
            let mut grass = false;
            if dx * dx + dz * dz < 1.0 {
                let mut y = y1 - 1;
                while y >= y0 {
                    let dy = (y as f64 + 0.5 - tun.y) / vr;
                    if inside(dx, dy, dz, y) {
                        let id = t.buf.ids[idx];
                        if id == GRASS {
                            grass = true;
                        }
                        if id == STONE || id == DIRT || id == GRASS {
                            if y < 10 {
                                t.buf.ids[idx] = lava;
                            } else {
                                t.buf.ids[idx] = AIR;
                                if grass && t.buf.ids[idx - 1] == DIRT {
                                    t.buf.ids[idx - 1] = (t.top_block)(x as usize, z as usize);
                                }
                            }
                        }
                    }
                    idx -= 1;
                    y -= 1;
                }
            }
        }
    }
}

/// Advance a tunnel's position by one step.
fn advance(t: &mut Tunnel) {
    let c = MathHelper::cos(t.pitch);
    let s = MathHelper::sin(t.pitch);
    t.x += (MathHelper::cos(t.yaw) * c) as f64;
    t.y += s as f64;
    t.z += (MathHelper::sin(t.yaw) * c) as f64;
}

/// `1.5 + sin(step * PI / end) * width` (float math, then widened).
fn radius(t: &Tunnel) -> f64 {
    1.5 + (MathHelper::sin(t.start as f32 * PI / t.end as f32) * t.width * 1.0) as f64
}

/// `MapGenCaves.func_151541_a`.
fn cave_tunnel(target: &mut CarveTarget, seed: i64, mut t: Tunnel) {
    let ox = (target.cx * 16 + 8) as f64;
    let oz = (target.cz * 16 + 8) as f64;
    let mut yaw_v = 0.0f32;
    let mut pitch_v = 0.0f32;
    let mut r = JavaRandom::new(seed);
    if t.end <= 0 {
        let n = RANGE * 16 - 16;
        t.end = n - r.next_int_bounded(n / 4);
    }
    let mut room = false;
    if t.start == -1 {
        t.start = t.end / 2;
        room = true;
    }
    let branch = r.next_int_bounded(t.end / 2) + t.end / 4;
    let steep = r.next_int_bounded(6) == 0;
    while t.start < t.end {
        let hr = radius(&t);
        let vr = hr * t.y_scale;
        advance(&mut t);
        t.pitch *= if steep { 0.92 } else { 0.7 };
        t.pitch += pitch_v * 0.1;
        t.yaw += yaw_v * 0.1;
        pitch_v *= 0.9;
        yaw_v *= 0.75;
        let (a, b, c) = (r.next_float(), r.next_float(), r.next_float());
        pitch_v += (a - b) * c * 2.0;
        let (a, b, c) = (r.next_float(), r.next_float(), r.next_float());
        yaw_v += (a - b) * c * 4.0;
        if !room && t.start == branch && t.width > 1.0 && t.end > 0 {
            for side in [-1.0f32, 1.0] {
                let s = r.next_long();
                let w = r.next_float() * 0.5 + 0.5;
                cave_tunnel(
                    target,
                    s,
                    Tunnel {
                        width: w,
                        yaw: t.yaw + side * (PI / 2.0),
                        pitch: t.pitch / 3.0,
                        y_scale: 1.0,
                        ..t
                    },
                );
            }
            return;
        }
        if room || r.next_int_bounded(4) != 0 {
            let dx = t.x - ox;
            let dz = t.z - oz;
            let left = (t.end - t.start) as f64;
            let reach = (t.width + 2.0 + 16.0) as f64;
            if dx * dx + dz * dz - left * left > reach * reach {
                return;
            }
            if t.x >= ox - 16.0 - hr * 2.0
                && t.z >= oz - 16.0 - hr * 2.0
                && t.x <= ox + 16.0 + hr * 2.0
                && t.z <= oz + 16.0 + hr * 2.0
            {
                let b = bounds(&t, target.cx, target.cz, hr, vr);
                if !touches_water(target.buf, b) {
                    carve_box(target, &t, hr, vr, b, LAVA, |dx, dy, dz, _| {
                        dy > -0.7 && dx * dx + dy * dy + dz * dz < 1.0
                    });
                    if room {
                        break;
                    }
                }
            }
        }
        t.start += 1;
    }
}

/// `MapGenCaves.func_151538_a`.
fn caves_from(target: &mut CarveTarget, r: &mut JavaRandom, sx: i32, sz: i32) {
    let a = r.next_int_bounded(15) + 1;
    let b = r.next_int_bounded(a) + 1;
    let mut n = r.next_int_bounded(b);
    if r.next_int_bounded(7) != 0 {
        n = 0;
    }
    for _ in 0..n {
        let x = (sx * 16 + r.next_int_bounded(16)) as f64;
        let h = r.next_int_bounded(120) + 8;
        let y = r.next_int_bounded(h) as f64;
        let z = (sz * 16 + r.next_int_bounded(16)) as f64;
        let mut k = 1;
        if r.next_int_bounded(4) == 0 {
            let s = r.next_long();
            let width = 1.0 + r.next_float() * 6.0;
            cave_tunnel(
                target,
                s,
                Tunnel {
                    x,
                    y,
                    z,
                    width,
                    yaw: 0.0,
                    pitch: 0.0,
                    start: -1,
                    end: -1,
                    y_scale: 0.5,
                },
            );
            k += r.next_int_bounded(4);
        }
        for _ in 0..k {
            let yaw = r.next_float() * PI * 2.0;
            let pitch = (r.next_float() - 0.5) * 2.0 / 8.0;
            let mut width = r.next_float() * 2.0 + r.next_float();
            if r.next_int_bounded(10) == 0 {
                width *= r.next_float() * r.next_float() * 3.0 + 1.0;
            }
            let s = r.next_long();
            cave_tunnel(
                target,
                s,
                Tunnel {
                    x,
                    y,
                    z,
                    width,
                    yaw,
                    pitch,
                    start: 0,
                    end: 0,
                    y_scale: 1.0,
                },
            );
        }
    }
}

/// `MapGenRavine.func_151540_a`.
fn ravine(target: &mut CarveTarget, seed: i64, mut t: Tunnel) {
    let mut r = JavaRandom::new(seed);
    let ox = (target.cx * 16 + 8) as f64;
    let oz = (target.cz * 16 + 8) as f64;
    let mut yaw_v = 0.0f32;
    let mut pitch_v = 0.0f32;
    if t.end <= 0 {
        let n = RANGE * 16 - 16;
        t.end = n - r.next_int_bounded(n / 4);
    }
    let mut single = false;
    if t.start == -1 {
        t.start = t.end / 2;
        single = true;
    }
    let mut widths = [0f32; 256];
    let mut f = 1.0f32;
    for (i, w) in widths.iter_mut().enumerate() {
        if i == 0 || r.next_int_bounded(3) == 0 {
            f = 1.0 + r.next_float() * r.next_float() * 1.0;
        }
        *w = f * f;
    }
    while t.start < t.end {
        let mut hr = radius(&t);
        let mut vr = hr * t.y_scale;
        hr *= r.next_float() as f64 * 0.25 + 0.75;
        vr *= r.next_float() as f64 * 0.25 + 0.75;
        advance(&mut t);
        t.pitch *= 0.7;
        t.pitch += pitch_v * 0.05;
        t.yaw += yaw_v * 0.05;
        pitch_v *= 0.8;
        yaw_v *= 0.5;
        let (a, b, c) = (r.next_float(), r.next_float(), r.next_float());
        pitch_v += (a - b) * c * 2.0;
        let (a, b, c) = (r.next_float(), r.next_float(), r.next_float());
        yaw_v += (a - b) * c * 4.0;
        if single || r.next_int_bounded(4) != 0 {
            let dx = t.x - ox;
            let dz = t.z - oz;
            let left = (t.end - t.start) as f64;
            let reach = (t.width + 2.0 + 16.0) as f64;
            if dx * dx + dz * dz - left * left > reach * reach {
                return;
            }
            if t.x >= ox - 16.0 - hr * 2.0
                && t.z >= oz - 16.0 - hr * 2.0
                && t.x <= ox + 16.0 + hr * 2.0
                && t.z <= oz + 16.0 + hr * 2.0
            {
                let b = bounds(&t, target.cx, target.cz, hr, vr);
                if !touches_water(target.buf, b) {
                    carve_box(target, &t, hr, vr, b, FLOWING_LAVA, |dx, dy, dz, y| {
                        (dx * dx + dz * dz) * widths[y as usize] as f64 + dy * dy / 6.0 < 1.0
                    });
                    if single {
                        break;
                    }
                }
            }
        }
        t.start += 1;
    }
}

/// `MapGenRavine.func_151538_a`.
fn ravines_from(target: &mut CarveTarget, r: &mut JavaRandom, sx: i32, sz: i32) {
    if r.next_int_bounded(50) != 0 {
        return;
    }
    let x = (sx * 16 + r.next_int_bounded(16)) as f64;
    let h = r.next_int_bounded(40) + 8;
    let y = (r.next_int_bounded(h) + 20) as f64;
    let z = (sz * 16 + r.next_int_bounded(16)) as f64;
    let yaw = r.next_float() * PI * 2.0;
    let pitch = (r.next_float() - 0.5) * 2.0 / 8.0;
    let width = (r.next_float() * 2.0 + r.next_float()) * 2.0;
    let s = r.next_long();
    ravine(
        target,
        s,
        Tunnel {
            x,
            y,
            z,
            width,
            yaw,
            pitch,
            start: 0,
            end: 0,
            y_scale: 3.0,
        },
    );
}

/// Run `MapGenCaves` then `MapGenRavine` on a chunk.
pub fn carve(world_seed: i64, target: &mut CarveTarget) {
    let (cx, cz) = (target.cx, target.cz);
    for_each_source(world_seed, cx, cz, |r, sx, sz| {
        caves_from(target, r, sx, sz)
    });
    for_each_source(world_seed, cx, cz, |r, sx, sz| {
        ravines_from(target, r, sx, sz)
    });
}
