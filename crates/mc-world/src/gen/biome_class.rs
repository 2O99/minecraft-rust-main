//! Generation-side biome facts that `BiomeGenBase` encodes through Java
//! class identity: which class each biome is (used by `GenLayer`'s biome
//! equality), its temperature category, and its terrain-surface rule.

use crate::biome::{Biome, biome_by_id};

/// The Java class of a biome (`func_150562_l`). `BiomeGenMutated` reports
/// its parent's class, so mutated ids map to the parent's class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiomeClass {
    Ocean,
    Plains,
    Desert,
    Hills,
    Forest,
    Taiga,
    Swamp,
    River,
    Hell,
    End,
    Snow,
    Mushroom,
    Beach,
    Jungle,
    StoneBeach,
    Savanna,
    Mesa,
}

use BiomeClass as C;

/// Classes of ids 0–39, from `BiomeGenBase`'s static initializer.
const BASE_CLASS: [BiomeClass; 40] = [
    C::Ocean,      // 0 ocean
    C::Plains,     // 1 plains
    C::Desert,     // 2 desert
    C::Hills,      // 3 extreme hills
    C::Forest,     // 4 forest
    C::Taiga,      // 5 taiga
    C::Swamp,      // 6 swampland
    C::River,      // 7 river
    C::Hell,       // 8 hell
    C::End,        // 9 sky
    C::Ocean,      // 10 frozen ocean
    C::River,      // 11 frozen river
    C::Snow,       // 12 ice plains
    C::Snow,       // 13 ice mountains
    C::Mushroom,   // 14 mushroom island
    C::Mushroom,   // 15 mushroom island shore
    C::Beach,      // 16 beach
    C::Desert,     // 17 desert hills
    C::Forest,     // 18 forest hills
    C::Taiga,      // 19 taiga hills
    C::Hills,      // 20 extreme hills edge
    C::Jungle,     // 21 jungle
    C::Jungle,     // 22 jungle hills
    C::Jungle,     // 23 jungle edge
    C::Ocean,      // 24 deep ocean
    C::StoneBeach, // 25 stone beach
    C::Beach,      // 26 cold beach
    C::Forest,     // 27 birch forest
    C::Forest,     // 28 birch forest hills
    C::Forest,     // 29 roofed forest
    C::Taiga,      // 30 cold taiga
    C::Taiga,      // 31 cold taiga hills
    C::Taiga,      // 32 mega taiga
    C::Taiga,      // 33 mega taiga hills
    C::Hills,      // 34 extreme hills+
    C::Savanna,    // 35 savanna
    C::Savanna,    // 36 savanna plateau
    C::Mesa,       // 37 mesa
    C::Mesa,       // 38 mesa plateau F
    C::Mesa,       // 39 mesa plateau
];

/// `BiomeGenBase.TempCategory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempCategory {
    Ocean,
    Cold,
    Medium,
    Warm,
}

/// `BiomeGenBase.func_150568_d(id)` for a layer value: out-of-range ids
/// fall back to ocean (vanilla logs a warning), unregistered ids are
/// `None`. Returns the registry object.
pub fn lookup(id: i32) -> Option<&'static Biome> {
    if !(0..=255).contains(&id) {
        return biome_by_id(0);
    }
    biome_by_id(id as u8)
}

/// The class of a registered biome. Every mutation in the registry derives
/// from base id `id - 128` and either is a `BiomeGenMutated` (delegating to
/// the parent's class) or a fresh instance of the parent's class.
pub fn class_of(b: &Biome) -> BiomeClass {
    BASE_CLASS[(b.id & 127) as usize]
}

/// `func_150561_m`. Oceans report `OCEAN`; `BiomeGenMutated` delegates to
/// its parent; everything else buckets its temperature.
pub fn temp_category(b: &Biome) -> TempCategory {
    if class_of(b) == C::Ocean {
        return TempCategory::Ocean;
    }
    let t = match b.mutated_from {
        Some(p) => biome_by_id(p).map_or(b.temperature, |p| p.temperature),
        None => b.temperature,
    };
    if (t as f64) < 0.2 {
        TempCategory::Cold
    } else if (t as f64) < 1.0 {
        TempCategory::Medium
    } else {
        TempCategory::Warm
    }
}

/// `GenLayer.func_151616_a`: whether two layer biome ids count as "the
/// same biome" (equal ids, both mesa plateaus, or the same Java class).
pub fn biomes_equal(a: i32, b: i32) -> bool {
    if a == b {
        return true;
    }
    if a == 38 || a == 39 {
        return b == 38 || b == 39;
    }
    match (lookup(a), lookup(b)) {
        (Some(x), Some(y)) => x.id == y.id || class_of(x) == class_of(y),
        _ => false,
    }
}

/// `GenLayer.func_151618_b`: ocean, deep ocean or frozen ocean.
pub fn is_ocean(id: i32) -> bool {
    id == 0 || id == 24 || id == 10
}

/// Block ids used by the generator.
pub mod blocks {
    pub const AIR: u16 = 0;
    pub const STONE: u16 = 1;
    pub const GRASS: u16 = 2;
    pub const DIRT: u16 = 3;
    pub const BEDROCK: u16 = 7;
    pub const FLOWING_WATER: u16 = 8;
    pub const WATER: u16 = 9;
    pub const FLOWING_LAVA: u16 = 10;
    pub const LAVA: u16 = 11;
    pub const SAND: u16 = 12;
    pub const GRAVEL: u16 = 13;
    pub const SANDSTONE: u16 = 24;
    pub const SNOW_LAYER: u16 = 78;
    pub const ICE: u16 = 79;
    pub const SNOW: u16 = 80;
    pub const MYCELIUM: u16 = 110;
    pub const WATERLILY: u16 = 111;
    pub const STAINED_HARDENED_CLAY: u16 = 159;
    pub const HARDENED_CLAY: u16 = 172;
}

/// How a biome builds its surface (`func_150573_a`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// `func_150560_b` with fixed top (id, meta) and filler blocks.
    Plain { top: u16, top_meta: u8, filler: u16 },
    /// `BiomeGenHills` with its `field_150638_aH` variant (0 normal,
    /// 1 edge/plus, 2 mutated).
    Hills(u8),
    /// `BiomeGenTaiga` types 1 and 2 (mega taiga): podzol / coarse dirt.
    MegaTaiga,
    /// `BiomeGenSavanna.Mutated`.
    SavannaMutated,
    /// `BiomeGenSwamp`: noise-chosen water pools.
    Swamp,
    /// `BiomeGenMesa(bryce, forest)`.
    Mesa { bryce: bool, forest: bool },
}

/// The surface rule of the biome object at `b`. `BiomeGenMutated`
/// delegates `func_150573_a` to its parent; `BiomeGenSavanna.Mutated`
/// overrides it.
pub fn surface_of(b: &Biome) -> Surface {
    use blocks::*;
    let id = b.id;
    if id == 163 || id == 164 {
        return Surface::SavannaMutated;
    }
    if let Some(p) = b.mutated_from
        && let Some(p) = biome_by_id(p)
    {
        return surface_of(p);
    }
    let plain = |top, filler| Surface::Plain {
        top,
        top_meta: 0,
        filler,
    };
    match id {
        3 => Surface::Hills(0),
        20 | 34 => Surface::Hills(1),
        131 | 162 => Surface::Hills(2),
        32 | 33 | 160 => Surface::MegaTaiga,
        6 => Surface::Swamp,
        37 | 39 | 167 => Surface::Mesa {
            bryce: false,
            forest: false,
        },
        38 | 166 => Surface::Mesa {
            bryce: false,
            forest: true,
        },
        165 => Surface::Mesa {
            bryce: true,
            forest: false,
        },
        2 | 17 | 16 | 26 => plain(SAND, SAND),
        9 => plain(DIRT, DIRT),
        14 | 15 => plain(MYCELIUM, DIRT),
        25 => plain(STONE, STONE),
        140 => plain(SNOW, DIRT),
        _ => plain(GRASS, DIRT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(id: u8) -> &'static Biome {
        biome_by_id(id).unwrap()
    }

    #[test]
    fn equality_follows_java_classes() {
        assert!(biomes_equal(21, 149)); // jungle vs jungle M (mutated)
        assert!(biomes_equal(4, 132)); // forest vs flower forest
        assert!(biomes_equal(3, 20)); // hills family
        assert!(!biomes_equal(1, 4));
        assert!(biomes_equal(38, 39));
        assert!(!biomes_equal(38, 37)); // mesa plateau only matches plateaus
        assert!(biomes_equal(37, 38)); // ...but mesa matches by class
        assert!(!biomes_equal(1, 50)); // unregistered
        assert!(biomes_equal(-5, 0)); // out of range → ocean
    }

    #[test]
    fn temperature_categories() {
        assert_eq!(temp_category(b(24)), TempCategory::Ocean);
        assert_eq!(temp_category(b(12)), TempCategory::Cold);
        assert_eq!(temp_category(b(1)), TempCategory::Medium);
        assert_eq!(temp_category(b(2)), TempCategory::Warm);
        // Savanna M is warmer itself but delegates to savanna.
        assert_eq!(temp_category(b(163)), TempCategory::Warm);
    }

    #[test]
    fn surfaces() {
        assert_eq!(surface_of(b(134)), Surface::Swamp); // swamp M → parent
        assert_eq!(surface_of(b(163)), Surface::SavannaMutated);
        assert_eq!(surface_of(b(161)), Surface::MegaTaiga);
        assert_eq!(surface_of(b(131)), Surface::Hills(2));
        assert!(matches!(
            surface_of(b(130)),
            Surface::Plain {
                top: blocks::SAND,
                ..
            }
        ));
    }
}
