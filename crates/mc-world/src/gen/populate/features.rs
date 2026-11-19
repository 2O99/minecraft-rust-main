//! The non-tree `WorldGenerator`s of `net.minecraft.world.gen.feature`.

use super::ids::*;
use super::loot;
use super::trees::{TreeWorld, set};
use super::world::{
    ChunkSource, GenWorld, NOTIFY, SEND, is_air, is_lava_material, is_leaves_material,
    is_opaque_ctor, material,
};
use crate::chunk::LightType;
use mc_core::{JavaRandom, MathHelper};

/// `WorldGenerator.func_150516_a`: flags 3 with `doBlockNotify`, else 2.
pub fn place<S: ChunkSource>(
    w: &mut GenWorld<S>,
    notify: bool,
    x: i32,
    y: i32,
    z: i32,
    id: u16,
    meta: u8,
) {
    let flags = if notify { NOTIFY | SEND } else { SEND };
    w.set_block(x, y, z, id, meta, flags);
}

fn scatter(r: &mut JavaRandom, x: i32, y: i32, z: i32, h: i32, v: i32) -> (i32, i32, i32) {
    let px = x + r.next_int_bounded(h) - r.next_int_bounded(h);
    let py = y + r.next_int_bounded(v) - r.next_int_bounded(v);
    let pz = z + r.next_int_bounded(h) - r.next_int_bounded(h);
    (px, py, pz)
}

/// `WorldGenFlowers` (also used for mushrooms).
pub fn flowers<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    id: u16,
    meta: u8,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    for _ in 0..64 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if w.is_air_block(px, py, pz) && w.bush_can_stay(px, py, pz, id) {
            w.set_block(px, py, pz, id, meta, SEND);
        }
    }
    true
}

/// Step down through air and leaves (`WorldGenTallGrass`, `WorldGenDeadBush`).
fn ground<S: ChunkSource>(w: &mut GenWorld<S>, x: i32, mut y: i32, z: i32) -> i32 {
    loop {
        let b = w.block(x, y, z);
        if (is_air(b) || is_leaves_material(b)) && y > 0 {
            y -= 1;
        } else {
            return y;
        }
    }
}

/// `WorldGenTallGrass`
pub fn tall_grass<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    meta: u8,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let y = ground(w, x, y, z);
    for _ in 0..128 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if w.is_air_block(px, py, pz) && w.bush_can_stay(px, py, pz, TALLGRASS) {
            w.set_block(px, py, pz, TALLGRASS, meta, SEND);
        }
    }
    true
}

/// `WorldGenDeadBush`
pub fn dead_bush<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let y = ground(w, x, y, z);
    for _ in 0..4 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if w.is_air_block(px, py, pz) && w.bush_can_stay(px, py, pz, DEADBUSH) {
            w.set_block(px, py, pz, DEADBUSH, 0, SEND);
        }
    }
    true
}

/// `WorldGenWaterlily`
pub fn waterlily<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    for _ in 0..10 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if w.is_air_block(px, py, pz) && w.bush_can_place(px, py, pz, WATERLILY) {
            w.set_block(px, py, pz, WATERLILY, 0, SEND);
        }
    }
    true
}

fn water_beside_below<S: ChunkSource>(w: &mut GenWorld<S>, x: i32, y: i32, z: i32) -> bool {
    use super::world::is_water_material as wm;
    wm(w.block(x - 1, y - 1, z))
        || wm(w.block(x + 1, y - 1, z))
        || wm(w.block(x, y - 1, z - 1))
        || wm(w.block(x, y - 1, z + 1))
}

/// `WorldGenReed`
pub fn reed<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    for _ in 0..20 {
        let px = x + r.next_int_bounded(4) - r.next_int_bounded(4);
        let pz = z + r.next_int_bounded(4) - r.next_int_bounded(4);
        if w.is_air_block(px, y, pz) && water_beside_below(w, px, y, pz) {
            let bound = r.next_int_bounded(3) + 1;
            let h = 2 + r.next_int_bounded(bound);
            for i in 0..h {
                if w.reed_can_stay(px, y + i, pz) {
                    w.set_block(px, y + i, pz, REEDS, 0, SEND);
                }
            }
        }
    }
    true
}

/// `WorldGenPumpkin`
pub fn pumpkin<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    for _ in 0..64 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if w.is_air_block(px, py, pz)
            && w.block(px, py - 1, pz) == GRASS
            && material(w.block(px, py, pz)).replaceable
            && w.solid_top_surface(px, py - 1, pz)
        {
            let meta = r.next_int_bounded(4) as u8;
            w.set_block(px, py, pz, PUMPKIN, meta, SEND);
        }
    }
    true
}

/// `WorldGenCactus`
pub fn cactus<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    for _ in 0..10 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if w.is_air_block(px, py, pz) {
            let bound = r.next_int_bounded(3) + 1;
            let h = 1 + r.next_int_bounded(bound);
            for i in 0..h {
                if w.cactus_can_stay(px, py + i, pz) {
                    w.set_block(px, py + i, pz, CACTUS, 0, SEND);
                }
            }
        }
    }
    true
}

/// `WorldGenMelon`
pub fn melon<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    for _ in 0..64 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if material(w.block(px, py, pz)).replaceable && w.block(px, py - 1, pz) == GRASS {
            w.set_block(px, py, pz, MELON_BLOCK, 0, SEND);
        }
    }
    true
}

/// `WorldGenVines`
pub fn vines<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    mut y: i32,
    z: i32,
) -> bool {
    let (ox, oz) = (x, z);
    let (mut x, mut z) = (x, z);
    while y < 128 {
        if w.is_air_block(x, y, z) {
            // Sides 2..5 and the vine metadata bit for each
            // (`1 << facingToDirection[oppositeSide[side]]`).
            for (side, bit) in [(2, 1u8), (3, 4), (4, 8), (5, 2)] {
                let (sx, sz) = match side {
                    2 => (x, z + 1),
                    3 => (x, z - 1),
                    4 => (x + 1, z),
                    _ => (x - 1, z),
                };
                if GenWorld::<S>::vine_support(w.block(sx, y, sz)) {
                    w.set_block(x, y, z, VINE, bit, SEND);
                    break;
                }
            }
        } else {
            x = ox + r.next_int_bounded(4) - r.next_int_bounded(4);
            z = oz + r.next_int_bounded(4) - r.next_int_bounded(4);
        }
        y += 1;
    }
    true
}

/// `WorldGenDoublePlant` of `kind` (`func_150548_a`).
pub fn double_plant<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    kind: u8,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let mut placed = false;
    for _ in 0..64 {
        let (px, py, pz) = scatter(r, x, y, z, 8, 4);
        if w.is_air_block(px, py, pz) && w.bush_can_place(px, py, pz, DOUBLE_PLANT) {
            // func_149889_c
            w.set_block(px, py, pz, DOUBLE_PLANT, kind, SEND);
            w.set_block(px, py + 1, pz, DOUBLE_PLANT, 8, SEND);
            placed = true;
        }
    }
    placed
}

/// `WorldGenSand` (sand or gravel discs under water).
pub fn sand_disc<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    id: u16,
    radius: i32,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    if !super::world::is_water_material(w.block(x, y, z)) {
        return false;
    }
    let rr = r.next_int_bounded(radius - 2) + 2;
    for px in x - rr..=x + rr {
        for pz in z - rr..=z + rr {
            let (dx, dz) = (px - x, pz - z);
            if dx * dx + dz * dz <= rr * rr {
                for py in y - 2..=y + 2 {
                    let b = w.block(px, py, pz);
                    if b == DIRT || b == GRASS {
                        w.set_block(px, py, pz, id, 0, SEND);
                    }
                }
            }
        }
    }
    true
}

/// `WorldGenClay`
pub fn clay_disc<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    size: i32,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    if !super::world::is_water_material(w.block(x, y, z)) {
        return false;
    }
    let rr = r.next_int_bounded(size - 2) + 2;
    for px in x - rr..=x + rr {
        for pz in z - rr..=z + rr {
            let (dx, dz) = (px - x, pz - z);
            if dx * dx + dz * dz <= rr * rr {
                for py in y - 1..=y + 1 {
                    let b = w.block(px, py, pz);
                    if b == DIRT || b == CLAY {
                        w.set_block(px, py, pz, CLAY, 0, SEND);
                    }
                }
            }
        }
    }
    true
}

/// `WorldGenMinable` replacing `target`.
#[allow(clippy::too_many_arguments)]
pub fn minable<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    id: u16,
    count: i32,
    target: u16,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let n = count as f32;
    let angle = r.next_float() * std::f32::consts::PI;
    let x1 = ((x + 8) as f32 + MathHelper::sin(angle) * n / 8.0) as f64;
    let x2 = ((x + 8) as f32 - MathHelper::sin(angle) * n / 8.0) as f64;
    let z1 = ((z + 8) as f32 + MathHelper::cos(angle) * n / 8.0) as f64;
    let z2 = ((z + 8) as f32 - MathHelper::cos(angle) * n / 8.0) as f64;
    let y1 = (y + r.next_int_bounded(3) - 2) as f64;
    let y2 = (y + r.next_int_bounded(3) - 2) as f64;
    let nd = count as f64;
    for i in 0..=count {
        let cx = x1 + (x2 - x1) * i as f64 / nd;
        let cy = y1 + (y2 - y1) * i as f64 / nd;
        let cz = z1 + (z2 - z1) * i as f64 / nd;
        let size = r.next_double() * nd / 16.0;
        let s = (MathHelper::sin(i as f32 * std::f32::consts::PI / n) + 1.0) as f64;
        let hd = s * size + 1.0;
        let vd = s * size + 1.0;
        let x0 = MathHelper::floor_double(cx - hd / 2.0);
        let y0 = MathHelper::floor_double(cy - vd / 2.0);
        let z0 = MathHelper::floor_double(cz - hd / 2.0);
        let xe = MathHelper::floor_double(cx + hd / 2.0);
        let ye = MathHelper::floor_double(cy + vd / 2.0);
        let ze = MathHelper::floor_double(cz + hd / 2.0);
        for px in x0..=xe {
            let fx = (px as f64 + 0.5 - cx) / (hd / 2.0);
            if fx * fx < 1.0 {
                for py in y0..=ye {
                    let fy = (py as f64 + 0.5 - cy) / (vd / 2.0);
                    if fx * fx + fy * fy < 1.0 {
                        for pz in z0..=ze {
                            let fz = (pz as f64 + 0.5 - cz) / (hd / 2.0);
                            if fx * fx + fy * fy + fz * fz < 1.0 && w.block(px, py, pz) == target {
                                w.set_block(px, py, pz, id, 0, SEND);
                            }
                        }
                    }
                }
            }
        }
    }
    true
}

/// `WorldGenLiquids` — a spring in a stone wall, flowed out at once.
pub fn spring<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    id: u16,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    if w.block(x, y + 1, z) != STONE || w.block(x, y - 1, z) != STONE {
        return false;
    }
    let here = w.block(x, y, z);
    if !is_air(here) && here != STONE {
        return false;
    }
    let sides = [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)];
    let mut stone = 0;
    for &(sx, sz) in &sides {
        if w.block(sx, y, sz) == STONE {
            stone += 1;
        }
    }
    let mut air = 0;
    for &(sx, sz) in &sides {
        if w.is_air_block(sx, y, sz) {
            air += 1;
        }
    }
    if stone == 3 && air == 1 {
        w.set_block(x, y, z, id, 0, SEND);
        w.immediate = true;
        w.flowing_liquid_tick_with(x, y, z, id, r);
        w.immediate = false;
    }
    true
}

/// `WorldGenLakes`
pub fn lake<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    id: u16,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let (x, z) = (x - 8, z - 8);
    let mut y = y;
    while y > 5 && w.is_air_block(x, y, z) {
        y -= 1;
    }
    if y <= 4 {
        return false;
    }
    y -= 4;
    let mut shape = [false; 2048];
    let idx = |a: i32, b: i32, c: i32| ((a * 16 + b) * 8 + c) as usize;
    let blobs = r.next_int_bounded(4) + 4;
    for _ in 0..blobs {
        let sx = r.next_double() * 6.0 + 3.0;
        let sy = r.next_double() * 4.0 + 2.0;
        let sz = r.next_double() * 6.0 + 3.0;
        let cx = r.next_double() * (16.0 - sx - 2.0) + 1.0 + sx / 2.0;
        let cy = r.next_double() * (8.0 - sy - 4.0) + 2.0 + sy / 2.0;
        let cz = r.next_double() * (16.0 - sz - 2.0) + 1.0 + sz / 2.0;
        for a in 1..15 {
            for b in 1..15 {
                for c in 1..7 {
                    let dx = (a as f64 - cx) / (sx / 2.0);
                    let dy = (c as f64 - cy) / (sy / 2.0);
                    let dz = (b as f64 - cz) / (sz / 2.0);
                    if dx * dx + dy * dy + dz * dz < 1.0 {
                        shape[idx(a, b, c)] = true;
                    }
                }
            }
        }
    }
    let edge = |s: &[bool; 2048], a: i32, b: i32, c: i32| {
        !s[idx(a, b, c)]
            && ((a < 15 && s[idx(a + 1, b, c)])
                || (a > 0 && s[idx(a - 1, b, c)])
                || (b < 15 && s[idx(a, b + 1, c)])
                || (b > 0 && s[idx(a, b - 1, c)])
                || (c < 7 && s[idx(a, b, c + 1)])
                || (c > 0 && s[idx(a, b, c - 1)]))
    };
    for a in 0..16 {
        for b in 0..16 {
            for c in 0..8 {
                if edge(&shape, a, b, c) {
                    let blk = w.block(x + a, y + c, z + b);
                    let m = material(blk);
                    if c >= 4 && m.liquid {
                        return false;
                    }
                    if c < 4 && !m.solid && blk != id {
                        return false;
                    }
                }
            }
        }
    }
    for a in 0..16 {
        for b in 0..16 {
            for c in 0..8 {
                if shape[idx(a, b, c)] {
                    let blk = if c >= 4 { AIR } else { id };
                    w.set_block(x + a, y + c, z + b, blk, 0, SEND);
                }
            }
        }
    }
    for a in 0..16 {
        for b in 0..16 {
            for c in 4..8 {
                if shape[idx(a, b, c)]
                    && w.block(x + a, y + c - 1, z + b) == DIRT
                    && w.saved_light(LightType::Sky, x + a, y + c, z + b) > 0
                {
                    let biome = w.biome_id(x + a, z + b);
                    let top = if matches!(biome, 14 | 15) {
                        MYCELIUM
                    } else {
                        GRASS
                    };
                    w.set_block(x + a, y + c - 1, z + b, top, 0, SEND);
                }
            }
        }
    }
    if is_lava_material(id) {
        for a in 0..16 {
            for b in 0..16 {
                for c in 0..8 {
                    if edge(&shape, a, b, c)
                        && (c < 4 || r.next_int_bounded(2) != 0)
                        && material(w.block(x + a, y + c, z + b)).solid
                    {
                        w.set_block(x + a, y + c, z + b, STONE, 0, SEND);
                    }
                }
            }
        }
    }
    if super::world::is_water_material(id) {
        for a in 0..16 {
            for b in 0..16 {
                if w.freezable(x + a, y + 4, z + b) {
                    w.set_block(x + a, y + 4, z + b, ICE, 0, SEND);
                }
            }
        }
    }
    true
}

/// `WorldGenDungeons`
pub fn dungeon<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let h = 3;
    let rx = r.next_int_bounded(2) + 2;
    let rz = r.next_int_bounded(2) + 2;
    let mut openings = 0;
    for px in x - rx - 1..=x + rx + 1 {
        for py in y - 1..=y + h + 1 {
            for pz in z - rz - 1..=z + rz + 1 {
                let solid = material(w.block(px, py, pz)).solid;
                if py == y - 1 && !solid {
                    return false;
                }
                if py == y + h + 1 && !solid {
                    return false;
                }
                if (px == x - rx - 1 || px == x + rx + 1 || pz == z - rz - 1 || pz == z + rz + 1)
                    && py == y
                    && w.is_air_block(px, py, pz)
                    && w.is_air_block(px, py + 1, pz)
                {
                    openings += 1;
                }
            }
        }
    }
    if !(1..=5).contains(&openings) {
        return false;
    }
    for px in x - rx - 1..=x + rx + 1 {
        let mut py = y + h;
        while py >= y - 1 {
            for pz in z - rz - 1..=z + rz + 1 {
                let wall = px == x - rx - 1
                    || py == y - 1
                    || pz == z - rz - 1
                    || px == x + rx + 1
                    || py == y + h + 1
                    || pz == z + rz + 1;
                if !wall || (py >= 0 && !material(w.block(px, py - 1, pz)).solid) {
                    w.set_air(px, py, pz);
                } else if material(w.block(px, py, pz)).solid {
                    if py == y - 1 && r.next_int_bounded(4) != 0 {
                        w.set_block(px, py, pz, MOSSY_COBBLESTONE, 0, SEND);
                    } else {
                        w.set_block(px, py, pz, COBBLESTONE, 0, SEND);
                    }
                }
            }
            py -= 1;
        }
    }
    for _ in 0..2 {
        for _ in 0..3 {
            let cx = x + r.next_int_bounded(rx * 2 + 1) - rx;
            let cz = z + r.next_int_bounded(rz * 2 + 1) - rz;
            if w.is_air_block(cx, y, cz) {
                let mut walls = 0;
                for (sx, sz) in [(cx - 1, cz), (cx + 1, cz), (cx, cz - 1), (cx, cz + 1)] {
                    if material(w.block(sx, y, sz)).solid {
                        walls += 1;
                    }
                }
                if walls == 1 {
                    w.set_block(cx, y, cz, CHEST, 0, SEND);
                    let items = loot::dungeon_chest(r);
                    if let Some(te) = w.tile_entity_mut(cx, y, cz) {
                        te.put_list("Items", items);
                    }
                    break;
                }
            }
        }
    }
    w.set_block(x, y, z, MOB_SPAWNER, 0, SEND);
    let mob = match r.next_int_bounded(4) {
        0 => "Skeleton",
        3 => "Spider",
        _ => "Zombie",
    };
    if let Some(te) = w.tile_entity_mut(x, y, z) {
        loot::spawner_nbt(te, mob);
    }
    true
}

/// `WorldGenDesertWells`
pub fn desert_well<S: ChunkSource>(w: &mut GenWorld<S>, x: i32, y: i32, z: i32) -> bool {
    let mut y = y;
    while w.is_air_block(x, y, z) && y > 2 {
        y -= 1;
    }
    if w.block(x, y, z) != SAND {
        return false;
    }
    for dx in -2..=2 {
        for dz in -2..=2 {
            if w.is_air_block(x + dx, y - 1, z + dz) && w.is_air_block(x + dx, y - 2, z + dz) {
                return false;
            }
        }
    }
    for dy in -1..=0 {
        for dx in -2..=2 {
            for dz in -2..=2 {
                w.set_block(x + dx, y + dy, z + dz, SANDSTONE, 0, SEND);
            }
        }
    }
    for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
        w.set_block(x + dx, y, z + dz, FLOWING_WATER, 0, SEND);
    }
    for dx in -2..=2 {
        for dz in -2..=2 {
            if dx == -2 || dx == 2 || dz == -2 || dz == 2 {
                w.set_block(x + dx, y + 1, z + dz, SANDSTONE, 0, SEND);
            }
        }
    }
    for (dx, dz) in [(2, 0), (-2, 0), (0, 2), (0, -2)] {
        w.set_block(x + dx, y + 1, z + dz, STONE_SLAB, 1, SEND);
    }
    for dx in -1..=1 {
        for dz in -1..=1 {
            if dx == 0 && dz == 0 {
                w.set_block(x, y + 4, z, SANDSTONE, 0, SEND);
            } else {
                w.set_block(x + dx, y + 4, z + dz, STONE_SLAB, 1, SEND);
            }
        }
    }
    for dy in 1..=3 {
        for (dx, dz) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
            w.set_block(x + dx, y + dy, z + dz, SANDSTONE, 0, SEND);
        }
    }
    true
}

fn spike_replaceable(b: u16) -> bool {
    is_air(b) || b == DIRT || b == SNOW || b == ICE
}

/// `WorldGenIceSpike`
pub fn ice_spike<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let mut y = y;
    while w.is_air_block(x, y, z) && y > 2 {
        y -= 1;
    }
    if w.block(x, y, z) != SNOW {
        return false;
    }
    y += r.next_int_bounded(4);
    let height = r.next_int_bounded(4) + 7;
    let width = height / 4 + r.next_int_bounded(2);
    if width > 1 && r.next_int_bounded(60) == 0 {
        y += 10 + r.next_int_bounded(30);
    }
    for i in 0..height {
        let f = (1.0 - i as f32 / height as f32) * width as f32;
        let rad = MathHelper::ceiling_float_int(f);
        for dx in -rad..=rad {
            let ax = dx.abs() as f32 - 0.25;
            for dz in -rad..=rad {
                let az = dz.abs() as f32 - 0.25;
                let inside = (dx == 0 && dz == 0) || ax * ax + az * az <= f * f;
                if inside
                    && ((dx != -rad && dx != rad && dz != -rad && dz != rad)
                        || r.next_float() <= 0.75)
                {
                    if spike_replaceable(w.block(x + dx, y + i, z + dz)) {
                        w.set_block(x + dx, y + i, z + dz, PACKED_ICE, 0, SEND);
                    }
                    if i != 0 && rad > 1 && spike_replaceable(w.block(x + dx, y - i, z + dz)) {
                        w.set_block(x + dx, y - i, z + dz, PACKED_ICE, 0, SEND);
                    }
                }
            }
        }
    }
    let base = (width - 1).clamp(0, 1);
    for dx in -base..=base {
        for dz in -base..=base {
            let mut py = y - 1;
            let mut run = 50;
            if dx.abs() == 1 && dz.abs() == 1 {
                run = r.next_int_bounded(5);
            }
            while py > 50 {
                let b = w.block(x + dx, py, z + dz);
                if !(spike_replaceable(b) || b == PACKED_ICE) {
                    break;
                }
                w.set_block(x + dx, py, z + dz, PACKED_ICE, 0, SEND);
                py -= 1;
                run -= 1;
                if run <= 0 {
                    py -= r.next_int_bounded(5) + 1;
                    run = r.next_int_bounded(5);
                }
            }
        }
    }
    true
}

/// `WorldGenIcePath`
pub fn ice_path<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    size: i32,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let mut y = y;
    while w.is_air_block(x, y, z) && y > 2 {
        y -= 1;
    }
    if w.block(x, y, z) != SNOW {
        return false;
    }
    let rr = r.next_int_bounded(size - 2) + 2;
    for px in x - rr..=x + rr {
        for pz in z - rr..=z + rr {
            let (dx, dz) = (px - x, pz - z);
            if dx * dx + dz * dz <= rr * rr {
                for py in y - 1..=y + 1 {
                    let b = w.block(px, py, pz);
                    if b == DIRT || b == SNOW || b == ICE {
                        w.set_block(px, py, pz, PACKED_ICE, 0, SEND);
                    }
                }
            }
        }
    }
    true
}

/// `WorldGenBlockBlob` (the mossy boulders of mega taiga).
pub fn block_blob<S: ChunkSource>(
    w: &mut GenWorld<S>,
    r: &mut JavaRandom,
    id: u16,
    size: i32,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let (mut x, mut y, mut z) = (x, y, z);
    while y > 3 {
        if !w.is_air_block(x, y - 1, z) {
            let b = w.block(x, y - 1, z);
            if b == GRASS || b == DIRT || b == STONE {
                break;
            }
        }
        y -= 1;
    }
    if y <= 3 {
        return false;
    }
    let s = size;
    let mut i = 0;
    while s >= 0 && i < 3 {
        let ex = s + r.next_int_bounded(2);
        let ey = s + r.next_int_bounded(2);
        let ez = s + r.next_int_bounded(2);
        let rad = (ex + ey + ez) as f32 * 0.333 + 0.5;
        for px in x - ex..=x + ex {
            for pz in z - ez..=z + ez {
                for py in y - ey..=y + ey {
                    let fx = (px - x) as f32;
                    let fz = (pz - z) as f32;
                    let fy = (py - y) as f32;
                    if fx * fx + fz * fz + fy * fy <= rad * rad {
                        w.set_block(px, py, pz, id, 0, 4);
                    }
                }
            }
        }
        x += -(s + 1) + r.next_int_bounded(2 + s * 2);
        z += -(s + 1) + r.next_int_bounded(2 + s * 2);
        y -= r.next_int_bounded(2);
        i += 1;
    }
    true
}

/// `WorldGenBigMushroom`: `kind` −1 picks brown or red. The decorators'
/// (`new WorldGenBigMushroom()`) set their blocks with flags 2; bone meal's
/// (`new WorldGenBigMushroom(type)`, in the game's world) with flags 3 —
/// see [`TreeWorld::notifies`].
pub fn big_mushroom<W: TreeWorld>(
    w: &mut W,
    r: &mut JavaRandom,
    kind: i32,
    x: i32,
    y: i32,
    z: i32,
) -> bool {
    let mut t = r.next_int_bounded(2);
    if kind >= 0 {
        t = kind;
    }
    let h = r.next_int_bounded(3) + 4;
    if !(y >= 1 && y + h + 1 < 256) {
        return false;
    }
    let mut ok = true;
    for py in y..=y + 1 + h {
        let rad = if py <= y + 3 { 0 } else { 3 };
        let mut px = x - rad;
        while px <= x + rad && ok {
            let mut pz = z - rad;
            while pz <= z + rad && ok {
                if (0..256).contains(&py) {
                    let b = w.block(px, py, pz);
                    if !is_air(b) && !is_leaves_material(b) {
                        ok = false;
                    }
                } else {
                    ok = false;
                }
                pz += 1;
            }
            px += 1;
        }
    }
    if !ok {
        return false;
    }
    let soil = w.block(x, y - 1, z);
    if soil != DIRT && soil != GRASS && soil != MYCELIUM {
        return false;
    }
    let block = BROWN_MUSHROOM_BLOCK + t as u16;
    let top = y + h;
    let start = if t == 1 { y + h - 3 } else { y + h };
    for py in start..=top {
        let mut rad = 1;
        if py < top {
            rad += 1;
        }
        if t == 0 {
            rad = 3;
        }
        for px in x - rad..=x + rad {
            for pz in z - rad..=z + rad {
                let mut m = 5;
                if px == x - rad {
                    m -= 1;
                }
                if px == x + rad {
                    m += 1;
                }
                if pz == z - rad {
                    m -= 3;
                }
                if pz == z + rad {
                    m += 3;
                }
                if t == 0 || py < top {
                    if (px == x - rad || px == x + rad) && (pz == z - rad || pz == z + rad) {
                        continue;
                    }
                    if px == x - (rad - 1) && pz == z - rad {
                        m = 1;
                    }
                    if px == x - rad && pz == z - (rad - 1) {
                        m = 1;
                    }
                    if px == x + (rad - 1) && pz == z - rad {
                        m = 3;
                    }
                    if px == x + rad && pz == z - (rad - 1) {
                        m = 3;
                    }
                    if px == x - (rad - 1) && pz == z + rad {
                        m = 7;
                    }
                    if px == x - rad && pz == z + (rad - 1) {
                        m = 7;
                    }
                    if px == x + (rad - 1) && pz == z + rad {
                        m = 9;
                    }
                    if px == x + rad && pz == z + (rad - 1) {
                        m = 9;
                    }
                }
                if m == 5 && py < top {
                    m = 0;
                }
                // Vanilla compares `y >= y + h - 1`, which never holds.
                if (m != 0 || y >= y + h - 1) && !is_opaque_ctor(w.block(px, py, pz)) {
                    set(w, px, py, pz, block, m as u8);
                }
            }
        }
    }
    for i in 0..h {
        if !is_opaque_ctor(w.block(x, y + i, z)) {
            set(w, x, y + i, z, block, 10);
        }
    }
    true
}
