//! Dungeon loot: `WorldGenDungeons.field_111189_a`, the random enchanted
//! book (`EnchantmentHelper.buildEnchantmentList` on a book at level 30)
//! and `WeightedRandomChestContent.generateChestContents`.

use mc_core::JavaRandom;
use mc_nbt::{NbtCompound, NbtList};

/// One `WeightedRandomChestContent`: item id, damage, min, max, weight.
#[derive(Debug, Clone, Copy)]
struct Content {
    item: i16,
    min: i32,
    max: i32,
    weight: i32,
    max_stack: i32,
}

const fn c(item: i16, min: i32, max: i32, weight: i32, max_stack: i32) -> Content {
    Content {
        item,
        min,
        max,
        weight,
        max_stack,
    }
}

/// `WorldGenDungeons.field_111189_a`
const DUNGEON: [Content; 15] = [
    c(329, 1, 1, 10, 1),  // saddle
    c(265, 1, 4, 10, 64), // iron_ingot
    c(297, 1, 1, 10, 64), // bread
    c(296, 1, 4, 10, 64), // wheat
    c(289, 1, 4, 10, 64), // gunpowder
    c(287, 1, 4, 10, 64), // string
    c(325, 1, 1, 10, 16), // bucket
    c(322, 1, 1, 1, 64),  // golden_apple
    c(331, 1, 4, 10, 64), // redstone
    c(2256, 1, 1, 10, 1), // record_13
    c(2257, 1, 1, 10, 1), // record_cat
    c(421, 1, 1, 10, 64), // name_tag
    c(418, 1, 1, 2, 1),   // golden_horse_armor
    c(417, 1, 1, 5, 1),   // iron_horse_armor
    c(419, 1, 1, 1, 1),   // diamond_horse_armor
];

const ENCHANTED_BOOK: i16 = 403;

/// One `Enchantment` as far as `mapEnchantmentData` sees it.
#[derive(Debug, Clone, Copy)]
struct Ench {
    id: i16,
    weight: i32,
    max_level: i32,
}

const ENCHANTMENTS: [Ench; 24] = [
    Ench {
        id: 0,
        weight: 10,
        max_level: 4,
    },
    Ench {
        id: 1,
        weight: 5,
        max_level: 4,
    },
    Ench {
        id: 2,
        weight: 5,
        max_level: 4,
    },
    Ench {
        id: 3,
        weight: 2,
        max_level: 4,
    },
    Ench {
        id: 4,
        weight: 5,
        max_level: 4,
    },
    Ench {
        id: 5,
        weight: 2,
        max_level: 3,
    },
    Ench {
        id: 6,
        weight: 2,
        max_level: 1,
    },
    Ench {
        id: 7,
        weight: 1,
        max_level: 3,
    },
    Ench {
        id: 16,
        weight: 10,
        max_level: 5,
    },
    Ench {
        id: 17,
        weight: 5,
        max_level: 5,
    },
    Ench {
        id: 18,
        weight: 5,
        max_level: 5,
    },
    Ench {
        id: 19,
        weight: 5,
        max_level: 2,
    },
    Ench {
        id: 20,
        weight: 2,
        max_level: 2,
    },
    Ench {
        id: 21,
        weight: 2,
        max_level: 3,
    },
    Ench {
        id: 32,
        weight: 10,
        max_level: 5,
    },
    Ench {
        id: 33,
        weight: 1,
        max_level: 1,
    },
    Ench {
        id: 34,
        weight: 5,
        max_level: 3,
    },
    Ench {
        id: 35,
        weight: 2,
        max_level: 3,
    },
    Ench {
        id: 48,
        weight: 10,
        max_level: 5,
    },
    Ench {
        id: 49,
        weight: 2,
        max_level: 2,
    },
    Ench {
        id: 50,
        weight: 2,
        max_level: 1,
    },
    Ench {
        id: 51,
        weight: 1,
        max_level: 1,
    },
    Ench {
        id: 61,
        weight: 2,
        max_level: 3,
    },
    Ench {
        id: 62,
        weight: 2,
        max_level: 3,
    },
];

/// `Enchantment.getMinEnchantability` (the base class's is `1 + 10l`).
fn min_ench(id: i16, l: i32) -> i32 {
    const PROT_BASE: [i32; 5] = [1, 10, 5, 5, 3];
    const PROT_LEVEL: [i32; 5] = [11, 8, 6, 8, 6];
    const DMG_BASE: [i32; 3] = [1, 5, 5];
    const DMG_LEVEL: [i32; 3] = [11, 8, 8];
    match id {
        0..=4 => PROT_BASE[id as usize] + (l - 1) * PROT_LEVEL[id as usize],
        5 => 10 * l,
        6 => 1,
        7 => 10 + 20 * (l - 1),
        16..=18 => DMG_BASE[(id - 16) as usize] + (l - 1) * DMG_LEVEL[(id - 16) as usize],
        19 => 5 + 20 * (l - 1),
        20 => 10 + 20 * (l - 1),
        21 | 35 | 61 | 62 => 15 + (l - 1) * 9,
        32 => 1 + 10 * (l - 1),
        33 => 15,
        34 => 5 + (l - 1) * 8,
        48 => 1 + (l - 1) * 10,
        49 => 12 + (l - 1) * 20,
        50 | 51 => 20,
        _ => 1 + 10 * l,
    }
}

/// `Enchantment.getMaxEnchantability`
fn max_ench(id: i16, l: i32) -> i32 {
    const PROT_THRESHOLD: [i32; 5] = [20, 12, 10, 12, 15];
    let base_min = 1 + 10 * l;
    match id {
        0..=4 => min_ench(id, l) + PROT_THRESHOLD[id as usize],
        5 => min_ench(id, l) + 30,
        6 => min_ench(id, l) + 40,
        16..=18 => min_ench(id, l) + 20,
        48 => min_ench(id, l) + 15,
        49 => min_ench(id, l) + 25,
        50 | 51 => 50,
        7 | 19 | 20 | 21 | 32 | 33 | 34 | 35 | 61 | 62 => base_min + 50,
        _ => min_ench(id, l) + 5,
    }
}

/// `a.canApplyTogether(b)`
fn compatible(a: i16, b: i16) -> bool {
    match a {
        0..=4 if (0..=4).contains(&b) => a != b && (a == 2 || b == 2),
        16..=18 => !(16..=18).contains(&b),
        21 | 35 | 61 | 62 => a != b && b != 33,
        33 => a != b && b != 35,
        _ => a != b,
    }
}

/// `java.util.HashMap<Integer, _>` iteration order for these keys: by
/// bucket `key & (capacity - 1)`, then insertion order (ascending ids
/// here).
fn hash_order(map: &mut [(i16, i32)]) {
    let cap = match map.len() {
        0..=12 => 16,
        13..=24 => 32,
        _ => 64,
    };
    map.sort_by_key(|&(id, _)| ((id as i32) & (cap - 1), id));
}

fn pick(r: &mut JavaRandom, map: &[(i16, i32)]) -> Option<(i16, i32)> {
    let total: i32 = map.iter().map(|&(id, _)| weight(id)).sum();
    assert!(total > 0, "WeightedRandom.getRandomItem: no weight");
    let mut n = r.next_int_bounded(total);
    for &e in map {
        n -= weight(e.0);
        if n < 0 {
            return Some(e);
        }
    }
    None
}

fn weight(id: i16) -> i32 {
    ENCHANTMENTS
        .iter()
        .find(|e| e.id == id)
        .map_or(0, |e| e.weight)
}

/// `EnchantmentHelper.buildEnchantmentList(rand, book, level)`: the
/// (id, level) pairs in the order they're added.
pub fn book_enchantments(r: &mut JavaRandom, level: i32) -> Vec<(i16, i32)> {
    // Book enchantability 1, halved to 0.
    let e = 1 + r.next_int_bounded(1) + r.next_int_bounded(1);
    let base = e + level;
    let f = (r.next_float() + r.next_float() - 1.0) * 0.15;
    let lvl = ((base as f32 * (1.0 + f) + 0.5) as i32).max(1);

    // mapEnchantmentData: a book takes every enchantment.
    let mut map: Vec<(i16, i32)> = Vec::new();
    for en in &ENCHANTMENTS {
        for l in 1..=en.max_level {
            if lvl >= min_ench(en.id, l) && lvl <= max_ench(en.id, l) {
                match map.iter_mut().find(|(id, _)| *id == en.id) {
                    Some(slot) => slot.1 = l,
                    None => map.push((en.id, l)),
                }
            }
        }
    }
    if map.is_empty() {
        return Vec::new();
    }
    // The table only grows while filling, so its capacity is set by the
    // final size; removals later never reorder it.
    hash_order(&mut map);
    let mut chosen = Vec::new();
    let Some(first) = pick(r, &map) else {
        return chosen;
    };
    chosen.push(first);
    let mut v = lvl;
    while r.next_int_bounded(50) <= v {
        map.retain(|&(id, _)| chosen.iter().all(|&(c, _)| compatible(c, id)));
        if !map.is_empty()
            && let Some(next) = pick(r, &map)
        {
            chosen.push(next);
        }
        v >>= 1;
    }
    chosen
}

fn stack(slot: u8, item: i16, count: i32, tag: Option<NbtCompound>) -> NbtCompound {
    let mut s = NbtCompound::new();
    s.put_byte("Slot", slot as i8);
    s.put_short("id", item);
    s.put_byte("Count", count as i8);
    s.put_short("Damage", 0);
    if let Some(t) = tag {
        s.put_compound("tag", t);
    }
    s
}

/// The `Items` list of a dungeon chest.
pub fn dungeon_chest(r: &mut JavaRandom) -> NbtList {
    // func_92114_b: the book is rolled first.
    let enchants = book_enchantments(r, 30);
    let book_tag = if enchants.is_empty() {
        None
    } else {
        let mut list = NbtList::new();
        for (id, l) in &enchants {
            let mut e = NbtCompound::new();
            e.put_short("id", *id);
            e.put_short("lvl", *l as i16);
            list.push_compound(e).expect("compound list");
        }
        let mut t = NbtCompound::new();
        t.put_list("StoredEnchantments", list);
        Some(t)
    };
    let mut table: Vec<Content> = DUNGEON.to_vec();
    table.push(c(ENCHANTED_BOOK, 1, 1, 1, 1));
    let total: i32 = table.iter().map(|c| c.weight).sum();

    let mut slots: [Option<(i16, i32)>; 27] = [None; 27];
    for _ in 0..8 {
        let mut n = r.next_int_bounded(total);
        let mut picked = table[0];
        for c in &table {
            n -= c.weight;
            if n < 0 {
                picked = *c;
                break;
            }
        }
        let count = picked.min + r.next_int_bounded(picked.max - picked.min + 1);
        if picked.max_stack >= count {
            slots[r.next_int_bounded(27) as usize] = Some((picked.item, count));
        } else {
            for _ in 0..count {
                slots[r.next_int_bounded(27) as usize] = Some((picked.item, 1));
            }
        }
    }
    let mut items = NbtList::new();
    for (i, s) in slots.iter().enumerate() {
        if let Some((item, count)) = *s {
            let tag = if item == ENCHANTED_BOOK {
                book_tag.clone()
            } else {
                None
            };
            items
                .push_compound(stack(i as u8, item, count, tag))
                .expect("compound list");
        }
    }
    items
}

/// `TileEntityMobSpawner` / `MobSpawnerBaseLogic.writeToNBT` for a fresh
/// spawner of `mob`.
pub fn spawner_nbt(t: &mut NbtCompound, mob: &str) {
    t.put_string("EntityId", mob);
    t.put_short("Delay", 20);
    t.put_short("MinSpawnDelay", 200);
    t.put_short("MaxSpawnDelay", 800);
    t.put_short("SpawnCount", 4);
    t.put_short("MaxNearbyEntities", 6);
    t.put_short("RequiredPlayerRange", 16);
    t.put_short("SpawnRange", 4);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_kinds_combine_only_with_feather_falling() {
        assert!(!compatible(0, 1));
        assert!(compatible(0, 2));
        assert!(compatible(2, 4));
        assert!(!compatible(2, 2));
        assert!(!compatible(16, 17));
        assert!(!compatible(35, 33));
        assert!(!compatible(33, 35));
        assert!(compatible(33, 34));
    }

    #[test]
    fn chests_hold_at_most_eight_stacks() {
        let mut r = JavaRandom::new(7);
        for _ in 0..50 {
            let items = dungeon_chest(&mut r);
            assert!(items.len() <= 8 && !items.is_empty());
        }
    }
}
