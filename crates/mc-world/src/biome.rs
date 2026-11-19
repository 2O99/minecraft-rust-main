//! The biome registry — port of `BiomeGenBase`'s static table and the
//! colour-related overrides of its subclasses.
//!
//! Only the data that is not tied to terrain decoration lives here: id,
//! name, map colour, temperature, rainfall, height range, snow/rain flags,
//! and the grass/foliage/water/sky colour rules. Decorators and spawn lists
//! belong to world generation and entities.

use crate::noise::PerlinNoise;
use mc_core::JavaRandom;
use std::sync::OnceLock;

/// How a biome computes its grass and foliage colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorRule {
    /// `BiomeGenBase`: colormap lookup from temperature and rainfall.
    Colormap,
    /// `BiomeGenSwamp`: noise-chosen grass, fixed foliage.
    Swamp,
    /// `BiomeGenMesa`: fixed grass 0x90814D and foliage 0x9E814D.
    Mesa,
    /// `BiomeGenForest` type 3 (Roofed Forest): darkened grass.
    RoofedForest,
}

/// One biome (`BiomeGenBase`).
#[derive(Debug, Clone, PartialEq)]
pub struct Biome {
    pub id: u8,
    pub name: &'static str,
    /// Map colour (`BiomeGenBase.color`).
    pub color: u32,
    pub temperature: f32,
    pub rainfall: f32,
    pub min_height: f32,
    pub max_height: f32,
    pub enable_snow: bool,
    pub enable_rain: bool,
    /// `waterColorMultiplier`.
    pub water_color: u32,
    pub color_rule: ColorRule,
    /// For `BiomeGenMutated` variants: the parent biome. Their colour
    /// methods delegate to the parent and, due to a vanilla bug, pass the
    /// `y` coordinate in place of `z`.
    pub mutated_from: Option<u8>,
}

/// A 256×256 colour map (`ColorizerGrass` / `ColorizerFoliage` buffers),
/// row-major, `0xRRGGBB`.
#[derive(Debug, Clone)]
pub struct Colormap {
    pixels: Vec<u32>,
}

impl Colormap {
    /// Wrap a 256×256 buffer. Returns `None` for any other size.
    pub fn new(pixels: Vec<u32>) -> Option<Self> {
        (pixels.len() == 65536).then_some(Self { pixels })
    }

    /// `ColorizerGrass.getGrassColor(temperature, rainfall)`.
    pub fn get(&self, temperature: f64, rainfall: f64) -> u32 {
        let rainfall = rainfall * temperature;
        let i = ((1.0 - temperature) * 255.0) as i32;
        let j = ((1.0 - rainfall) * 255.0) as i32;
        self.pixels[((j << 8 | i) & 0xFFFF) as usize]
    }
}

struct Height(f32, f32);

const DEFAULT: Height = Height(0.1, 0.2);
const RIVER: Height = Height(-0.5, 0.0);
const OCEAN: Height = Height(-1.0, 0.1);
const DEEP_OCEAN: Height = Height(-1.8, 0.1);
const LOW_PLAINS: Height = Height(0.125, 0.05);
const TAIGA: Height = Height(0.2, 0.2);
const MID_HILLS: Height = Height(0.45, 0.3);
const HIGH_PLATEAU: Height = Height(1.5, 0.025);
const HIGH_HILLS: Height = Height(1.0, 0.5);
const SHORES: Height = Height(0.0, 0.025);
const ROCKY: Height = Height(0.1, 0.8);
const LOW_ISLANDS: Height = Height(0.2, 0.3);
const SWAMP: Height = Height(-0.2, 0.1);
/// `field_150603_i.func_150775_a()`: (min × 0.8, max × 0.6).
const HIGH_HILLS_ATTENUATED: Height = Height(1.0 * 0.8, 0.5 * 0.6);

#[allow(clippy::too_many_arguments)]
const fn b(
    id: u8,
    name: &'static str,
    color: u32,
    t: f32,
    r: f32,
    h: Height,
    snow: bool,
    rain: bool,
    rule: ColorRule,
) -> Biome {
    Biome {
        id,
        name,
        color,
        temperature: t,
        rainfall: r,
        min_height: h.0,
        max_height: h.1,
        enable_snow: snow,
        enable_rain: rain,
        water_color: 0xFFFFFF,
        color_rule: rule,
        mutated_from: None,
    }
}

use ColorRule::*;

/// Biomes 0–39, in `BiomeGenBase` declaration order.
const BASE: [Biome; 40] = [
    b(0, "Ocean", 112, 0.5, 0.5, OCEAN, false, true, Colormap),
    b(
        // BiomeGenPlains' constructor sets the low-plains height.
        1, "Plains", 9286496, 0.8, 0.4, LOW_PLAINS, false, true, Colormap,
    ),
    b(
        2, "Desert", 16421912, 2.0, 0.0, LOW_PLAINS, false, false, Colormap,
    ),
    b(
        3,
        "Extreme Hills",
        6316128,
        0.2,
        0.3,
        HIGH_HILLS,
        false,
        true,
        Colormap,
    ),
    b(
        4, "Forest", 353825, 0.7, 0.8, DEFAULT, false, true, Colormap,
    ),
    b(5, "Taiga", 747097, 0.25, 0.8, TAIGA, false, true, Colormap),
    Biome {
        water_color: 14745518,
        ..b(6, "Swampland", 522674, 0.8, 0.9, SWAMP, false, true, Swamp)
    },
    b(7, "River", 255, 0.5, 0.5, RIVER, false, true, Colormap),
    b(
        8, "Hell", 16711680, 2.0, 0.0, DEFAULT, false, false, Colormap,
    ),
    b(9, "Sky", 8421631, 0.5, 0.5, DEFAULT, false, false, Colormap),
    b(
        10,
        "FrozenOcean",
        9474208,
        0.0,
        0.5,
        OCEAN,
        true,
        true,
        Colormap,
    ),
    b(
        11,
        "FrozenRiver",
        10526975,
        0.0,
        0.5,
        RIVER,
        true,
        true,
        Colormap,
    ),
    b(
        12,
        "Ice Plains",
        16777215,
        0.0,
        0.5,
        LOW_PLAINS,
        true,
        true,
        Colormap,
    ),
    b(
        13,
        "Ice Mountains",
        10526880,
        0.0,
        0.5,
        MID_HILLS,
        true,
        true,
        Colormap,
    ),
    b(
        14,
        "MushroomIsland",
        16711935,
        0.9,
        1.0,
        LOW_ISLANDS,
        false,
        true,
        Colormap,
    ),
    b(
        15,
        "MushroomIslandShore",
        10486015,
        0.9,
        1.0,
        SHORES,
        false,
        true,
        Colormap,
    ),
    b(
        16, "Beach", 16440917, 0.8, 0.4, SHORES, false, true, Colormap,
    ),
    b(
        17,
        "DesertHills",
        13786898,
        2.0,
        0.0,
        MID_HILLS,
        false,
        false,
        Colormap,
    ),
    b(
        18,
        "ForestHills",
        2250012,
        0.7,
        0.8,
        MID_HILLS,
        false,
        true,
        Colormap,
    ),
    b(
        19,
        "TaigaHills",
        1456435,
        0.25,
        0.8,
        MID_HILLS,
        false,
        true,
        Colormap,
    ),
    b(
        20,
        "Extreme Hills Edge",
        7501978,
        0.2,
        0.3,
        HIGH_HILLS_ATTENUATED,
        false,
        true,
        Colormap,
    ),
    b(
        21, "Jungle", 5470985, 0.95, 0.9, DEFAULT, false, true, Colormap,
    ),
    b(
        22,
        "JungleHills",
        2900485,
        0.95,
        0.9,
        MID_HILLS,
        false,
        true,
        Colormap,
    ),
    b(
        23,
        "JungleEdge",
        6458135,
        0.95,
        0.8,
        DEFAULT,
        false,
        true,
        Colormap,
    ),
    b(
        24,
        "Deep Ocean",
        48,
        0.5,
        0.5,
        DEEP_OCEAN,
        false,
        true,
        Colormap,
    ),
    b(
        25,
        "Stone Beach",
        10658436,
        0.2,
        0.3,
        ROCKY,
        false,
        true,
        Colormap,
    ),
    b(
        26,
        "Cold Beach",
        16445632,
        0.05,
        0.3,
        SHORES,
        true,
        true,
        Colormap,
    ),
    b(
        27,
        "Birch Forest",
        3175492,
        0.6,
        0.6,
        DEFAULT,
        false,
        true,
        Colormap,
    ),
    b(
        28,
        "Birch Forest Hills",
        2055986,
        0.6,
        0.6,
        MID_HILLS,
        false,
        true,
        Colormap,
    ),
    b(
        29,
        "Roofed Forest",
        4215066,
        0.7,
        0.8,
        DEFAULT,
        false,
        true,
        RoofedForest,
    ),
    b(
        30,
        "Cold Taiga",
        3233098,
        -0.5,
        0.4,
        TAIGA,
        true,
        true,
        Colormap,
    ),
    b(
        31,
        "Cold Taiga Hills",
        2375478,
        -0.5,
        0.4,
        MID_HILLS,
        true,
        true,
        Colormap,
    ),
    b(
        32,
        "Mega Taiga",
        5858897,
        0.3,
        0.8,
        TAIGA,
        false,
        true,
        Colormap,
    ),
    b(
        33,
        "Mega Taiga Hills",
        4542270,
        0.3,
        0.8,
        MID_HILLS,
        false,
        true,
        Colormap,
    ),
    b(
        34,
        "Extreme Hills+",
        5271632,
        0.2,
        0.3,
        HIGH_HILLS,
        false,
        true,
        Colormap,
    ),
    b(
        35, "Savanna", 12431967, 1.2, 0.0, LOW_PLAINS, false, false, Colormap,
    ),
    b(
        36,
        "Savanna Plateau",
        10984804,
        1.0,
        0.0,
        HIGH_PLATEAU,
        false,
        false,
        Colormap,
    ),
    b(37, "Mesa", 14238997, 2.0, 0.0, DEFAULT, false, false, Mesa),
    b(
        38,
        "Mesa Plateau F",
        11573093,
        2.0,
        0.0,
        HIGH_PLATEAU,
        false,
        false,
        Mesa,
    ),
    b(
        39,
        "Mesa Plateau",
        13274213,
        2.0,
        0.0,
        HIGH_PLATEAU,
        false,
        false,
        Mesa,
    ),
];

/// `BiomeGenMutated` with the default rules: parent + 128, name + " M",
/// height +0.1/+0.2, colours delegated to the parent.
fn mutated(parent: &Biome) -> Biome {
    Biome {
        id: parent.id + 128,
        name: leak(format!("{} M", parent.name)),
        min_height: parent.min_height + 0.1,
        max_height: parent.max_height + 0.2,
        mutated_from: Some(parent.id),
        ..parent.clone()
    }
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn build_registry() -> Vec<Option<Biome>> {
    let mut list: Vec<Option<Biome>> = vec![None; 256];
    for biome in BASE.iter() {
        list[biome.id as usize] = Some(biome.clone());
    }
    let base = |id: u8| BASE[id as usize].clone();
    // The `func_150566_k` calls of the static initializer, in order.
    let mutations: Vec<Biome> = vec![
        // BiomeGenPlains: a fresh plains, not a BiomeGenMutated.
        Biome {
            id: 129,
            name: "Sunflower Plains",
            ..base(1)
        },
        mutated(&base(2)),
        // BiomeGenForest: Flower Forest is a fresh forest (type 1).
        Biome {
            id: 132,
            name: "Flower Forest",
            color: 6976549,
            max_height: base(4).max_height + 0.2,
            ..base(4)
        },
        mutated(&base(5)),
        mutated(&base(6)),
        // BiomeGenSnow: Ice Plains Spikes.
        Biome {
            id: 140,
            name: "Ice Plains Spikes",
            color: 13828095,
            // func_150570_a(+0.1, +0.1), then overwritten with +0.3 / +0.4.
            min_height: base(12).min_height + 0.3,
            max_height: base(12).max_height + 0.4,
            ..base(12)
        },
        mutated(&base(21)),
        mutated(&base(23)),
        mutated(&base(30)),
        // BiomeGenSavanna.Mutated: warmer, much taller.
        Biome {
            temperature: (base(35).temperature + 1.0) * 0.5,
            min_height: base(35).min_height * 0.5 + 0.3,
            max_height: base(35).max_height * 0.5 + 1.2,
            ..mutated(&base(35))
        },
        Biome {
            temperature: (base(36).temperature + 1.0) * 0.5,
            min_height: base(36).min_height * 0.5 + 0.3,
            max_height: base(36).max_height * 0.5 + 1.2,
            ..mutated(&base(36))
        },
        // BiomeGenMesa: fresh mesas, not BiomeGenMutated.
        Biome {
            id: 165,
            name: "Mesa (Bryce)",
            min_height: DEFAULT.0,
            max_height: DEFAULT.1,
            ..base(37)
        },
        Biome {
            id: 166,
            name: "Mesa Plateau F M",
            min_height: MID_HILLS.0,
            max_height: MID_HILLS.1,
            ..base(38)
        },
        Biome {
            id: 167,
            name: "Mesa Plateau M",
            min_height: MID_HILLS.0,
            max_height: MID_HILLS.1,
            ..base(39)
        },
        mutated(&base(27)),
        mutated(&base(28)),
        mutated(&base(29)),
        // BiomeGenTaiga: Mega Spruce Taiga is a fresh taiga (type 2).
        Biome {
            id: 160,
            name: "Mega Spruce Taiga",
            temperature: 0.25,
            rainfall: 0.8,
            ..base(32)
        },
        // BiomeGenHills.func_150633_b: same heights as the parent.
        Biome {
            min_height: base(3).min_height,
            max_height: base(3).max_height,
            mutated_from: None,
            ..mutated(&base(3))
        },
        Biome {
            min_height: base(34).min_height,
            max_height: base(34).max_height,
            mutated_from: None,
            ..mutated(&base(34))
        },
    ];
    for m in mutations {
        let id = m.id as usize;
        list[id] = Some(m);
    }
    // `biomeList[161] = biomeList[160]`: Mega Taiga Hills M is the same
    // object as Mega Spruce Taiga (and so reports id 160).
    list[161] = list[160].clone();
    list
}

fn registry() -> &'static [Option<Biome>] {
    static REG: OnceLock<Vec<Option<Biome>>> = OnceLock::new();
    REG.get_or_init(build_registry)
}

/// `BiomeGenBase.getBiome(id)`; `None` for unregistered ids.
pub fn biome_by_id(id: u8) -> Option<&'static Biome> {
    registry()[id as usize].as_ref()
}

/// Every registered biome id (index into the 256-entry table).
pub fn registered_ids() -> impl Iterator<Item = u8> {
    (0..=255u8).filter(|&i| biome_by_id(i).is_some())
}

/// The biome used for an unregistered or uncomputed (255) id. Vanilla's
/// `Chunk.getBiomeGenForWorldCoords` asks the world generator then; for an
/// already-generated chunk the client falls back to plains, which is what
/// `WorldChunkManager` reports for an unknown id in 1.7.10's client chunk
/// manager (`BiomeGenBase.plains` from `WorldChunkManagerHell`).
pub fn biome_or_default(id: u8) -> &'static Biome {
    biome_by_id(id).unwrap_or_else(|| biome_by_id(1).expect("plains"))
}

fn temperature_noise() -> &'static PerlinNoise {
    static N: OnceLock<PerlinNoise> = OnceLock::new();
    N.get_or_init(|| PerlinNoise::new(&mut JavaRandom::new(1234), 1))
}

pub(crate) fn grass_noise() -> &'static PerlinNoise {
    static N: OnceLock<PerlinNoise> = OnceLock::new();
    N.get_or_init(|| PerlinNoise::new(&mut JavaRandom::new(2345), 1))
}

impl Biome {
    /// `getFloatTemperature(x, y, z)`: cooler with altitude above y=64.
    pub fn temperature_at(&self, x: i32, y: i32, z: i32) -> f32 {
        if y > 64 {
            let n = temperature_noise().sample(x as f64 / 8.0, z as f64 / 8.0) as f32 * 4.0;
            self.temperature - (n + y as f32 - 64.0) * 0.05 / 30.0
        } else {
            self.temperature
        }
    }

    /// `canSpawnLightningBolt`: rain (not snow) falls here.
    pub fn can_spawn_lightning_bolt(&self) -> bool {
        !self.enable_snow && self.enable_rain
    }

    /// `getBiomeGrassColor(x, y, z)`.
    pub fn grass_color(&self, x: i32, y: i32, z: i32, grass: &Colormap) -> u32 {
        if let Some(parent) = self.mutated_from.and_then(biome_by_id) {
            // BiomeGenMutated passes (x, y, y).
            return parent.grass_color(x, y, y, grass);
        }
        match self.color_rule {
            ColorRule::Swamp => {
                let n = grass_noise().sample(x as f64 * 0.0225, z as f64 * 0.0225);
                if n < -0.1 { 5011004 } else { 6975545 }
            }
            ColorRule::Mesa => 9470285,
            ColorRule::Colormap | ColorRule::RoofedForest => {
                let t = self.temperature_at(x, y, z).clamp(0.0, 1.0) as f64;
                let r = self.rainfall.clamp(0.0, 1.0) as f64;
                let c = grass.get(t, r);
                if self.color_rule == ColorRule::RoofedForest {
                    ((c & 0xFEFEFE) + 2634762) >> 1
                } else {
                    c
                }
            }
        }
    }

    /// `getBiomeFoliageColor(x, y, z)`.
    pub fn foliage_color(&self, x: i32, y: i32, z: i32, foliage: &Colormap) -> u32 {
        if let Some(parent) = self.mutated_from.and_then(biome_by_id) {
            return parent.foliage_color(x, y, y, foliage);
        }
        match self.color_rule {
            ColorRule::Swamp => 6975545,
            ColorRule::Mesa => 10387789,
            _ => {
                let t = self.temperature_at(x, y, z).clamp(0.0, 1.0) as f64;
                let r = self.rainfall.clamp(0.0, 1.0) as f64;
                foliage.get(t, r)
            }
        }
    }

    /// `getSkyColorByTemp(temperature)` (the End overrides this to black).
    pub fn sky_color(&self) -> u32 {
        if self.id == 9 {
            return 0;
        }
        let t = (self.temperature / 3.0).clamp(-1.0, 1.0);
        hsb_to_rgb(0.622_222_24 - t * 0.05, 0.5 + t * 0.1, 1.0)
    }
}

/// `java.awt.Color.HSBtoRGB` without the alpha byte.
pub fn hsb_to_rgb(hue: f32, saturation: f32, brightness: f32) -> u32 {
    let (r, g, b);
    if saturation == 0.0 {
        let v = (brightness * 255.0 + 0.5) as u32;
        r = v;
        g = v;
        b = v;
    } else {
        let h = (hue - hue.floor()) * 6.0;
        let f = h - h.floor();
        let p = brightness * (1.0 - saturation);
        let q = brightness * (1.0 - saturation * f);
        let t = brightness * (1.0 - saturation * (1.0 - f));
        let (rf, gf, bf) = match h as i32 {
            0 => (brightness, t, p),
            1 => (q, brightness, p),
            2 => (p, brightness, t),
            3 => (p, q, brightness),
            4 => (t, p, brightness),
            _ => (brightness, p, q),
        };
        r = (rf * 255.0 + 0.5) as u32;
        g = (gf * 255.0 + 0.5) as u32;
        b = (bf * 255.0 + 0.5) as u32;
    }
    (r << 16) | (g << 8) | b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient() -> Colormap {
        // Encode (x, y) so lookups can be checked exactly.
        Colormap::new((0..65536u32).map(|i| ((i & 255) << 8) | (i >> 8)).collect()).unwrap()
    }

    #[test]
    fn registry_has_the_vanilla_ids() {
        let ids: Vec<u8> = registered_ids().collect();
        assert_eq!(ids.len(), 40 + 21, "40 base biomes and 21 mutation slots");
        assert_eq!(biome_by_id(1).unwrap().name, "Plains");
        assert_eq!(biome_by_id(129).unwrap().name, "Sunflower Plains");
        assert_eq!(biome_by_id(132).unwrap().name, "Flower Forest");
        assert_eq!(biome_by_id(140).unwrap().name, "Ice Plains Spikes");
        assert_eq!(biome_by_id(134).unwrap().name, "Swampland M");
        assert_eq!(biome_by_id(165).unwrap().name, "Mesa (Bryce)");
        assert_eq!(biome_by_id(161).unwrap().id, 160, "161 aliases 160");
        assert!(biome_by_id(40).is_none());
        assert!(biome_by_id(128).is_none(), "ocean has no mutation");
    }

    #[test]
    fn mutated_biomes_inherit_climate() {
        let d = biome_by_id(130).unwrap();
        assert_eq!((d.temperature, d.rainfall), (2.0, 0.0));
        assert!(!d.enable_rain);
        let s = biome_by_id(163).unwrap();
        assert_eq!(s.temperature, (1.2 + 1.0) * 0.5);
        assert_eq!(biome_by_id(134).unwrap().water_color, 14745518);
    }

    #[test]
    fn colormap_lookup_matches_colorizer() {
        let m = gradient();
        // Plains: t 0.8, r 0.4. (1 - 0.8) * 255 is 50.99… in f64, so i = 50.
        let c = m.get(0.8, 0.4);
        assert_eq!(c >> 8, 50);
        assert_eq!(c & 255, ((1.0f64 - 0.4 * 0.8) * 255.0) as u32);
    }

    #[test]
    fn fixed_colours() {
        let m = gradient();
        assert_eq!(biome_by_id(37).unwrap().grass_color(0, 64, 0, &m), 9470285);
        assert_eq!(
            biome_by_id(166).unwrap().foliage_color(0, 64, 0, &m),
            10387789
        );
        assert_eq!(biome_by_id(6).unwrap().foliage_color(0, 64, 0, &m), 6975545);
        let swamp = biome_by_id(6).unwrap().grass_color(100, 64, 100, &m);
        assert!(swamp == 5011004 || swamp == 6975545);
    }

    #[test]
    fn temperature_drops_with_altitude() {
        let p = biome_by_id(1).unwrap();
        assert_eq!(p.temperature_at(0, 64, 0), 0.8);
        assert!(p.temperature_at(0, 200, 0) < 0.8);
    }

    #[test]
    fn plains_sky_colour() {
        // HSB(0.6089, 0.5267, 1.0) for temperature 0.8.
        let c = biome_by_id(1).unwrap().sky_color();
        let (r, g, b) = (c >> 16, (c >> 8) & 255, c & 255);
        assert_eq!(b, 255);
        assert!(r < g && g < b, "{r} {g} {b}");
    }

    #[test]
    fn hsb_matches_java_awt() {
        assert_eq!(hsb_to_rgb(0.0, 1.0, 1.0), 0xFF0000);
        assert_eq!(hsb_to_rgb(1.0 / 3.0, 1.0, 1.0), 0x00FF00);
        assert_eq!(hsb_to_rgb(0.0, 0.0, 0.5), 0x808080);
    }
}
