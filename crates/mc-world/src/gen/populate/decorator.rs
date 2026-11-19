//! `BiomeDecorator.func_150513_a` and the biome `decorate` /
//! `func_150567_a` (tree) / grass / flower overrides of 1.7.10.

use super::features as f;
use super::ids::*;
use super::trees::{BigTree, Tree};
use super::world::{ChunkSource, GenWorld, SEND};
use crate::biome::grass_noise;
use mc_core::{JavaRandom, MathHelper};
use std::collections::HashMap;

/// Population state that vanilla keeps on the static biome objects.
#[derive(Debug, Default, Clone)]
pub struct PopulateState {
    /// `worldGeneratorBigTree`, one per biome object (keyed by its id).
    big_trees: HashMap<u8, BigTree>,
}

/// `BiomeDecorator`'s per-chunk counts.
#[derive(Debug, Clone, Copy)]
struct Counts {
    trees: i32,
    flowers: i32,
    grass: i32,
    dead_bush: i32,
    mushrooms: i32,
    reeds: i32,
    cacti: i32,
    sand: i32,
    sand2: i32,
    clay: i32,
    big_mushrooms: i32,
    lily: i32,
    lakes: bool,
}

const BASE: Counts = Counts {
    trees: 0,
    flowers: 2,
    grass: 1,
    dead_bush: 0,
    mushrooms: 0,
    reeds: 0,
    cacti: 0,
    sand: 1,
    sand2: 3,
    clay: 1,
    big_mushrooms: 0,
    lily: 0,
    lakes: true,
};

/// The class (and constructor arguments) of a biome object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Default,
    Plains {
        sunflowers: bool,
    },
    /// 0 normal, 1 flower forest, 2 birch, 3 roofed.
    Forest(u8),
    /// 0 normal, 1 mega taiga, 2 mega spruce.
    Taiga(u8),
    Jungle {
        edge: bool,
    },
    Savanna,
    SavannaMutated,
    Mesa {
        forest: bool,
    },
    Hills {
        edge: bool,
    },
    Swamp,
    Snow {
        spikes: bool,
    },
    Desert,
    Mushroom,
    NoTrees,
    /// `BiomeGenMutated`: the parent's decorator with this biome's
    /// callbacks, and the parent's tree selection.
    Mutated(u8),
    /// The birch `BiomeGenMutated`s (155, 156).
    BirchMutated(u8),
}

fn kind(id: u8) -> Kind {
    match id {
        1 => Kind::Plains { sunflowers: false },
        129 => Kind::Plains { sunflowers: true },
        4 | 18 => Kind::Forest(0),
        132 => Kind::Forest(1),
        27 | 28 => Kind::Forest(2),
        29 | 157 => Kind::Forest(3),
        5 | 19 | 30 | 31 => Kind::Taiga(0),
        32 | 33 => Kind::Taiga(1),
        160 | 161 => Kind::Taiga(2),
        21 | 22 => Kind::Jungle { edge: false },
        23 => Kind::Jungle { edge: true },
        35 | 36 => Kind::Savanna,
        163 | 164 => Kind::SavannaMutated,
        37 | 39 | 165 | 167 => Kind::Mesa { forest: false },
        38 | 166 => Kind::Mesa { forest: true },
        3 | 131 | 162 => Kind::Hills { edge: false },
        20 | 34 => Kind::Hills { edge: true },
        6 => Kind::Swamp,
        12 | 13 => Kind::Snow { spikes: false },
        140 => Kind::Snow { spikes: true },
        2 | 17 => Kind::Desert,
        14 | 15 => Kind::Mushroom,
        16 | 25 | 26 => Kind::NoTrees,
        130 | 133 | 134 | 149 | 151 | 158 => Kind::Mutated(id - 128),
        155 | 156 => Kind::BirchMutated(id - 128),
        _ => Kind::Default,
    }
}

/// The biome object whose code runs for `id`: 157 (roofed forest M)
/// calls its parent's `decorate` outright, so it acts as 29 throughout.
fn effective(id: u8) -> u8 {
    if id == 157 { 29 } else { id }
}

fn counts(id: u8) -> Counts {
    let mut c = BASE;
    match kind(id) {
        Kind::Default => {}
        Kind::Plains { .. } => {
            c.trees = -999;
            c.flowers = 4;
            c.grass = 10;
        }
        Kind::Forest(t) => {
            c.trees = 10;
            c.grass = 2;
            if t == 1 {
                c.trees = 6;
                c.flowers = 100;
                c.grass = 1;
            }
            if t == 3 {
                c.trees = -999;
            }
        }
        Kind::Taiga(t) => {
            c.trees = 10;
            if t == 1 || t == 2 {
                c.grass = 7;
                c.dead_bush = 1;
                c.mushrooms = 3;
            } else {
                c.grass = 1;
                c.mushrooms = 1;
            }
        }
        Kind::Jungle { edge } => {
            c.trees = if edge { 2 } else { 50 };
            c.grass = 25;
            c.flowers = 4;
        }
        Kind::Savanna => {
            c.trees = 1;
            c.flowers = 4;
            c.grass = 20;
        }
        Kind::SavannaMutated => {
            c.trees = 2;
            c.flowers = 2;
            c.grass = 5;
        }
        Kind::Mesa { forest } => {
            c.trees = if forest { 5 } else { -999 };
            c.dead_bush = 20;
            c.reeds = 3;
            c.cacti = 5;
            c.flowers = 0;
        }
        Kind::Hills { edge } => {
            if edge {
                c.trees = 3;
            }
        }
        Kind::Swamp => {
            c.trees = 2;
            c.flowers = 1;
            c.dead_bush = 1;
            c.mushrooms = 8;
            c.reeds = 10;
            c.clay = 1;
            c.lily = 4;
            c.sand2 = 0;
            c.sand = 0;
            c.grass = 5;
        }
        Kind::Snow { .. } => {}
        Kind::Desert => {
            c.trees = -999;
            c.dead_bush = 2;
            c.reeds = 50;
            c.cacti = 10;
        }
        Kind::Mushroom => {
            c.trees = -100;
            c.flowers = -100;
            c.grass = -100;
            c.mushrooms = 1;
            c.big_mushrooms = 1;
        }
        Kind::NoTrees => c.trees = -999,
        Kind::Mutated(p) | Kind::BirchMutated(p) => return counts(p),
    }
    c
}

/// `nextInt(n)`; vanilla would throw for `n <= 0`, which a generated
/// overworld column (bedrock at y 0) never produces.
fn ri(r: &mut JavaRandom, n: i32) -> i32 {
    if n <= 0 { 0 } else { r.next_int_bounded(n) }
}

/// `BiomeGenBase.func_150567_a` and its overrides.
fn select_tree(id: u8, r: &mut JavaRandom) -> Tree {
    let base = |r: &mut JavaRandom, owner: u8| {
        if r.next_int_bounded(10) == 0 {
            Tree::Big(owner)
        } else {
            Tree::OAK
        }
    };
    match kind(id) {
        Kind::Forest(t) => {
            if t == 3 && r.next_int_bounded(3) > 0 {
                Tree::Canopy
            } else if t != 2 && r.next_int_bounded(5) != 0 {
                Tree::OAK
            } else {
                Tree::Birch { tall: false }
            }
        }
        Kind::Taiga(t) => {
            if (t == 1 || t == 2) && r.next_int_bounded(3) == 0 {
                if t != 2 && r.next_int_bounded(13) != 0 {
                    Tree::MegaPine { tall: false }
                } else {
                    Tree::MegaPine { tall: true }
                }
            } else if r.next_int_bounded(3) == 0 {
                Tree::Taiga1
            } else {
                Tree::Taiga2
            }
        }
        Kind::Jungle { edge } => {
            if r.next_int_bounded(10) == 0 {
                Tree::Big(id)
            } else if r.next_int_bounded(2) == 0 {
                Tree::Shrub { wood: 3, leaves: 0 }
            } else if !edge && r.next_int_bounded(3) == 0 {
                Tree::MegaJungle {
                    base: 10,
                    extra: 20,
                    wood: 3,
                    leaves: 3,
                }
            } else {
                Tree::Oak {
                    min_height: 4 + r.next_int_bounded(7),
                    wood: 3,
                    leaves: 3,
                    vines: true,
                }
            }
        }
        Kind::Savanna => {
            if r.next_int_bounded(5) > 0 {
                Tree::Savanna
            } else {
                Tree::OAK
            }
        }
        Kind::SavannaMutated => select_tree(id - 128, r),
        Kind::Mesa { .. } => Tree::OAK,
        Kind::Hills { .. } => {
            if r.next_int_bounded(3) > 0 {
                Tree::Taiga2
            } else {
                base(r, id)
            }
        }
        Kind::Swamp => Tree::Swamp,
        Kind::Snow { .. } => Tree::Taiga2,
        Kind::Mutated(p) => select_tree(p, r),
        Kind::BirchMutated(_) => Tree::Birch {
            tall: r.next_boolean(),
        },
        Kind::Default | Kind::Plains { .. } | Kind::Desert | Kind::Mushroom | Kind::NoTrees => {
            base(r, id)
        }
    }
}

/// `getRandomWorldGenForGrass`: the tall grass metadata.
fn grass_meta(id: u8, r: &mut JavaRandom) -> u8 {
    match kind(id) {
        Kind::Taiga(_) if r.next_int_bounded(5) > 0 => 2,
        Kind::Jungle { .. } if r.next_int_bounded(4) == 0 => 2,
        _ => 1,
    }
}

/// `BlockFlower.field_149859_a` (red flower metadata by name index).
const HOUSTONIA: u8 = 3;
const OXEYE_DAISY: u8 = 8;

/// `BiomeGenBase.func_150572_a` of the biome `id`: the flower block and
/// metadata the decorators and bone meal on grass put at `(x, z)`.
pub fn flower(id: u8, r: &mut JavaRandom, x: i32, z: i32) -> (u16, u8) {
    let base = |r: &mut JavaRandom| {
        if r.next_int_bounded(3) > 0 {
            (YELLOW_FLOWER, 0)
        } else {
            (RED_FLOWER, 0)
        }
    };
    match kind(id) {
        Kind::Plains { .. } => {
            let n = grass_noise().sample(x as f64 / 200.0, z as f64 / 200.0);
            if n < -0.8 {
                (RED_FLOWER, 4 + r.next_int_bounded(4) as u8)
            } else if r.next_int_bounded(3) > 0 {
                match r.next_int_bounded(3) {
                    0 => (RED_FLOWER, 0),
                    1 => (RED_FLOWER, HOUSTONIA),
                    _ => (RED_FLOWER, OXEYE_DAISY),
                }
            } else {
                (YELLOW_FLOWER, 0)
            }
        }
        Kind::Forest(1) => {
            let n = grass_noise().sample(x as f64 / 48.0, z as f64 / 48.0);
            let d = MathHelper::clamp_double((1.0 + n) / 2.0, 0.0, 0.9999);
            let mut i = (d * 9.0) as u8;
            if i == 1 {
                i = 0;
            }
            (RED_FLOWER, i)
        }
        Kind::Swamp => (RED_FLOWER, 1),
        _ => base(r),
    }
}

impl PopulateState {
    pub fn new() -> Self {
        Self::default()
    }

    fn grow_tree<S: ChunkSource>(
        &mut self,
        w: &mut GenWorld<S>,
        r: &mut JavaRandom,
        tree: Tree,
        x: i32,
        y: i32,
        z: i32,
    ) {
        let big = match tree {
            Tree::Big(owner) => {
                let b = self.big_trees.entry(owner).or_default();
                b.set_scale(1.0, 1.0, 1.0);
                b
            }
            _ => self.big_trees.entry(u8::MAX).or_default(),
        };
        if tree.generate(w, big, r, x, y, z) {
            tree.after(w, r, x, y, z);
        }
    }

    /// `BiomeGenBase.decorate` for the biome object `id`.
    pub(super) fn decorate<S: ChunkSource>(
        &mut self,
        w: &mut GenWorld<S>,
        r: &mut JavaRandom,
        id: u8,
        k: i32,
        l: i32,
    ) {
        let id = effective(id);
        let mut c = counts(id);
        let x8 = |r: &mut JavaRandom| k + r.next_int_bounded(16) + 8;
        let z8 = |r: &mut JavaRandom| l + r.next_int_bounded(16) + 8;
        match kind(id) {
            Kind::Plains { sunflowers } => {
                let n = grass_noise().sample((k + 8) as f64 / 200.0, (l + 8) as f64 / 200.0);
                if n < -0.8 {
                    c.flowers = 15;
                    c.grass = 5;
                } else {
                    c.flowers = 4;
                    c.grass = 10;
                    for _ in 0..7 {
                        let x = x8(r);
                        let z = z8(r);
                        let h = w.height(x, z);
                        let y = ri(r, h + 32);
                        f::double_plant(w, r, 2, x, y, z);
                    }
                }
                if sunflowers {
                    for _ in 0..10 {
                        let x = x8(r);
                        let z = z8(r);
                        let h = w.height(x, z);
                        let y = ri(r, h + 32);
                        f::double_plant(w, r, 0, x, y, z);
                    }
                }
                self.decorate_chunk(w, r, id, c, k, l);
            }
            Kind::Forest(t) => {
                if t == 3 {
                    for i in 0..4 {
                        for j in 0..4 {
                            let x = k + i * 4 + 1 + 8 + r.next_int_bounded(3);
                            let z = l + j * 4 + 1 + 8 + r.next_int_bounded(3);
                            let y = w.height(x, z);
                            if r.next_int_bounded(20) == 0 {
                                f::big_mushroom(w, r, -1, x, y, z);
                            } else {
                                let tree = select_tree(id, r);
                                self.grow_tree(w, r, tree, x, y, z);
                            }
                        }
                    }
                }
                let mut v = r.next_int_bounded(5) - 3;
                if t == 1 {
                    v += 2;
                }
                for _ in 0..v {
                    let kind = match r.next_int_bounded(3) {
                        0 => 1,
                        1 => 4,
                        _ => 5,
                    };
                    for _ in 0..5 {
                        let x = x8(r);
                        let z = z8(r);
                        let h = w.height(x, z);
                        let y = ri(r, h + 32);
                        if f::double_plant(w, r, kind, x, y, z) {
                            break;
                        }
                    }
                }
                self.decorate_chunk(w, r, id, c, k, l);
            }
            Kind::Taiga(t) => {
                if t == 1 || t == 2 {
                    let n = r.next_int_bounded(3);
                    for _ in 0..n {
                        let x = x8(r);
                        let z = z8(r);
                        let y = w.height(x, z);
                        f::block_blob(w, r, MOSSY_COBBLESTONE, 0, x, y, z);
                    }
                }
                for _ in 0..7 {
                    let x = x8(r);
                    let z = z8(r);
                    let h = w.height(x, z);
                    let y = ri(r, h + 32);
                    f::double_plant(w, r, 3, x, y, z);
                }
                self.decorate_chunk(w, r, id, c, k, l);
            }
            Kind::Jungle { .. } => {
                self.decorate_chunk(w, r, id, c, k, l);
                let x = x8(r);
                let z = z8(r);
                let h = w.height(x, z);
                let y = ri(r, h * 2);
                f::melon(w, r, x, y, z);
                for _ in 0..50 {
                    let x = x8(r);
                    let z = z8(r);
                    f::vines(w, r, x, 128, z);
                }
            }
            Kind::Savanna => {
                for _ in 0..7 {
                    let x = x8(r);
                    let z = z8(r);
                    let h = w.height(x, z);
                    let y = ri(r, h + 32);
                    f::double_plant(w, r, 2, x, y, z);
                }
                self.decorate_chunk(w, r, id, c, k, l);
            }
            Kind::Hills { .. } => {
                self.decorate_chunk(w, r, id, c, k, l);
                let n = 3 + r.next_int_bounded(6);
                for _ in 0..n {
                    let x = k + r.next_int_bounded(16);
                    let y = r.next_int_bounded(28) + 4;
                    let z = l + r.next_int_bounded(16);
                    if w.block(x, y, z) == STONE {
                        w.set_block(x, y, z, EMERALD_ORE, 0, SEND);
                    }
                }
                for _ in 0..7 {
                    let x = k + r.next_int_bounded(16);
                    let y = r.next_int_bounded(64);
                    let z = l + r.next_int_bounded(16);
                    f::minable(w, r, MONSTER_EGG, 8, STONE, x, y, z);
                }
            }
            Kind::Snow { spikes } => {
                if spikes {
                    for _ in 0..3 {
                        let x = x8(r);
                        let z = z8(r);
                        let y = w.height(x, z);
                        f::ice_spike(w, r, x, y, z);
                    }
                    for _ in 0..2 {
                        let x = x8(r);
                        let z = z8(r);
                        let y = w.height(x, z);
                        f::ice_path(w, r, 4, x, y, z);
                    }
                }
                self.decorate_chunk(w, r, id, c, k, l);
            }
            Kind::Desert => {
                self.decorate_chunk(w, r, id, c, k, l);
                if r.next_int_bounded(1000) == 0 {
                    let x = x8(r);
                    let z = z8(r);
                    let y = w.height(x, z) + 1;
                    f::desert_well(w, x, y, z);
                }
            }
            _ => self.decorate_chunk(w, r, id, c, k, l),
        }
    }

    /// `BiomeDecorator.func_150513_a` with `biome` = the object `id`.
    fn decorate_chunk<S: ChunkSource>(
        &mut self,
        w: &mut GenWorld<S>,
        r: &mut JavaRandom,
        id: u8,
        c: Counts,
        k: i32,
        l: i32,
    ) {
        let x8 = |r: &mut JavaRandom| k + r.next_int_bounded(16) + 8;
        let z8 = |r: &mut JavaRandom| l + r.next_int_bounded(16) + 8;

        // generateOres
        let ores: [(u16, i32, i32, i32, i32); 7] = [
            (DIRT, 32, 20, 0, 256),
            (GRAVEL, 32, 10, 0, 256),
            (COAL_ORE, 16, 20, 0, 128),
            (IRON_ORE, 8, 20, 0, 64),
            (GOLD_ORE, 8, 2, 0, 32),
            (REDSTONE_ORE, 7, 8, 0, 16),
            (DIAMOND_ORE, 7, 1, 0, 16),
        ];
        for (ore, size, count, min, max) in ores {
            for _ in 0..count {
                let x = k + r.next_int_bounded(16);
                let y = r.next_int_bounded(max - min) + min;
                let z = l + r.next_int_bounded(16);
                f::minable(w, r, ore, size, STONE, x, y, z);
            }
        }
        {
            let x = k + r.next_int_bounded(16);
            let y = r.next_int_bounded(16) + r.next_int_bounded(16);
            let z = l + r.next_int_bounded(16);
            f::minable(w, r, LAPIS_ORE, 6, STONE, x, y, z);
        }

        for _ in 0..c.sand2 {
            let x = x8(r);
            let z = z8(r);
            let y = w.top_solid_or_liquid(x, z);
            f::sand_disc(w, r, SAND, 7, x, y, z);
        }
        for _ in 0..c.clay {
            let x = x8(r);
            let z = z8(r);
            let y = w.top_solid_or_liquid(x, z);
            f::clay_disc(w, r, 4, x, y, z);
        }
        for _ in 0..c.sand {
            let x = x8(r);
            let z = z8(r);
            let y = w.top_solid_or_liquid(x, z);
            f::sand_disc(w, r, GRAVEL, 6, x, y, z);
        }

        let mut trees = c.trees;
        if r.next_int_bounded(10) == 0 {
            trees += 1;
        }
        for _ in 0..trees {
            let x = x8(r);
            let z = z8(r);
            let y = w.height(x, z);
            let tree = select_tree(id, r);
            self.grow_tree(w, r, tree, x, y, z);
        }

        for _ in 0..c.big_mushrooms {
            let x = x8(r);
            let z = z8(r);
            let y = w.height(x, z);
            f::big_mushroom(w, r, -1, x, y, z);
        }

        for _ in 0..c.flowers {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h + 32);
            let (block, meta) = flower(id, r, x, z);
            f::flowers(w, r, block, meta, x, y, z);
        }

        for _ in 0..c.grass {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h * 2);
            let meta = grass_meta(id, r);
            f::tall_grass(w, r, meta, x, y, z);
        }

        for _ in 0..c.dead_bush {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h * 2);
            f::dead_bush(w, r, x, y, z);
        }

        for _ in 0..c.lily {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let mut y = ri(r, h * 2);
            while y > 0 && w.is_air_block(x, y - 1, z) {
                y -= 1;
            }
            f::waterlily(w, r, x, y, z);
        }

        for _ in 0..c.mushrooms {
            if r.next_int_bounded(4) == 0 {
                let x = x8(r);
                let z = z8(r);
                let y = w.height(x, z);
                f::flowers(w, r, BROWN_MUSHROOM, 0, x, y, z);
            }
            if r.next_int_bounded(8) == 0 {
                let x = x8(r);
                let z = z8(r);
                let h = w.height(x, z);
                let y = ri(r, h * 2);
                f::flowers(w, r, RED_MUSHROOM, 0, x, y, z);
            }
        }
        if r.next_int_bounded(4) == 0 {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h * 2);
            f::flowers(w, r, BROWN_MUSHROOM, 0, x, y, z);
        }
        if r.next_int_bounded(8) == 0 {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h * 2);
            f::flowers(w, r, RED_MUSHROOM, 0, x, y, z);
        }

        for _ in 0..c.reeds + 10 {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h * 2);
            f::reed(w, r, x, y, z);
        }

        if r.next_int_bounded(32) == 0 {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h * 2);
            f::pumpkin(w, r, x, y, z);
        }

        for _ in 0..c.cacti {
            let x = x8(r);
            let z = z8(r);
            let h = w.height(x, z);
            let y = ri(r, h * 2);
            f::cactus(w, r, x, y, z);
        }

        if c.lakes {
            for _ in 0..50 {
                let x = x8(r);
                let n = r.next_int_bounded(248) + 8;
                let y = r.next_int_bounded(n);
                let z = z8(r);
                f::spring(w, r, FLOWING_WATER, x, y, z);
            }
            for _ in 0..20 {
                let x = x8(r);
                let n = r.next_int_bounded(240) + 8;
                let n = r.next_int_bounded(n) + 8;
                let y = r.next_int_bounded(n);
                let z = z8(r);
                f::spring(w, r, FLOWING_LAVA, x, y, z);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutated_biomes_take_their_parents_counts() {
        assert_eq!(counts(149).trees, 50);
        assert_eq!(counts(134).lily, 4);
        assert_eq!(counts(163).trees, 2);
        assert_eq!(counts(157).trees, -999);
    }

    #[test]
    fn swamp_flowers_are_blue_orchids() {
        let mut r = JavaRandom::new(1);
        assert_eq!(flower(6, &mut r, 0, 0), (RED_FLOWER, 1));
    }
}
