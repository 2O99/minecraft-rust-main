//! Superflat worlds: `FlatGeneratorInfo`, `FlatLayerInfo` and
//! `ChunkProviderFlat`, with `WorldChunkManagerHell` for the single biome.
//!
//! Structures and decoration named in the preset (`village`, `decoration`,
//! `lake`, ...) are parsed and kept in the options string, but their
//! generators are not ported yet (see `docs/TODO.md`).

use super::ChunkBuffer;
use super::biome_class::{blocks::AIR, blocks::GRASS, lookup};
use crate::block::block_by_id;
use mc_core::JavaRandom;

/// `FlatLayerInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatLayer {
    pub count: i32,
    pub block: u16,
    pub meta: u8,
    pub min_y: i32,
}

impl FlatLayer {
    pub fn new(count: i32, block: u16, meta: u8) -> Self {
        FlatLayer {
            count,
            block,
            meta,
            min_y: 0,
        }
    }
}

impl std::fmt::Display for FlatLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.count > 1 {
            write!(f, "{}x", self.count)?;
        }
        write!(f, "{}", self.block)?;
        if self.meta > 0 {
            write!(f, ":{}", self.meta)?;
        }
        Ok(())
    }
}

/// A feature and its parameters (`worldFeatures`). Kept in insertion order;
/// vanilla's `HashMap` order only affects how `toString` lists them.
pub type Features = Vec<(String, Vec<(String, String)>)>;

/// `FlatGeneratorInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatGeneratorInfo {
    pub layers: Vec<FlatLayer>,
    pub biome: i32,
    pub features: Features,
}

/// Java's `String.split(regex)` without a limit drops trailing empty
/// strings (but keeps a lone empty string).
fn java_split(s: &str, sep: char) -> Vec<&str> {
    let mut v: Vec<&str> = s.split(sep).collect();
    while v.len() > 1 && v.last() == Some(&"") {
        v.pop();
    }
    v
}

/// `Integer.parseInt`: an optional sign and decimal digits.
fn parse_int(s: &str) -> Option<i32> {
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

impl Default for FlatGeneratorInfo {
    /// `getDefaultFlatGenerator`: bedrock, 2 dirt, grass; plains; village.
    fn default() -> Self {
        let mut g = FlatGeneratorInfo {
            layers: vec![
                FlatLayer::new(1, 7, 0),
                FlatLayer::new(2, 3, 0),
                FlatLayer::new(1, 2, 0),
            ],
            biome: 1,
            features: vec![("village".into(), Vec::new())],
        };
        g.update_min_y();
        g
    }
}

impl FlatGeneratorInfo {
    /// `func_82645_d`.
    pub fn update_min_y(&mut self) {
        let mut y = 0;
        for l in &mut self.layers {
            l.min_y = y;
            y += l.count;
        }
    }

    pub fn has_feature(&self, name: &str) -> bool {
        self.features.iter().any(|(k, _)| k == name)
    }

    /// `func_82646_a`.
    fn parse_layer(s: &str, min_y: i32) -> Option<FlatLayer> {
        let parts: Vec<&str> = s.splitn(2, 'x').collect();
        let mut count = 1;
        if parts.len() == 2 {
            count = parse_int(parts[0])?;
            if min_y + count >= 256 {
                count = 256 - min_y;
            }
            count = count.max(0);
        }
        let last: Vec<&str> = parts[parts.len() - 1].splitn(2, ':').collect();
        let mut id = parse_int(last[0])?;
        let mut meta = match last.get(1) {
            Some(m) => parse_int(m)?,
            None => 0,
        };
        // Block.getBlockById: unknown ids are air.
        let known = (1..=4095).contains(&id) && block_by_id(id as u16).is_some();
        if !known {
            id = 0;
            meta = 0;
        }
        if !(0..=15).contains(&meta) {
            meta = 0;
        }
        let mut l = FlatLayer::new(count, id as u16, meta as u8);
        l.min_y = min_y;
        Some(l)
    }

    /// `func_82652_b`.
    fn parse_layers(s: &str) -> Option<Vec<FlatLayer>> {
        if s.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        let mut y = 0;
        for part in java_split(s, ',') {
            let l = Self::parse_layer(part, y)?;
            y += l.count;
            out.push(l);
        }
        Some(out)
    }

    /// `createFlatGeneratorFromString`; `None` input means the default.
    pub fn parse(s: Option<&str>) -> Self {
        let Some(s) = s else {
            return Self::default();
        };
        let parts: Vec<&str> = s.split(';').collect();
        let version = if parts.len() == 1 {
            0
        } else {
            parse_int(parts[0]).unwrap_or(0)
        };
        if !(0..=2).contains(&version) {
            return Self::default();
        }
        let mut i = if parts.len() == 1 { 0 } else { 1 };
        let Some(layers) = Self::parse_layers(parts[i]).filter(|l| !l.is_empty()) else {
            return Self::default();
        };
        i += 1;
        let mut g = FlatGeneratorInfo {
            layers,
            biome: 1,
            features: Vec::new(),
        };
        g.update_min_y();
        if version > 0 && parts.len() > i {
            g.biome = parse_int(parts[i]).unwrap_or(1);
            i += 1;
        }
        if version > 0 && parts.len() > i {
            let lower = parts[i].to_lowercase();
            for f in java_split(&lower, ',') {
                let kv: Vec<&str> = f.splitn(2, '(').collect();
                if kv[0].is_empty() {
                    continue;
                }
                let mut params = Vec::new();
                if kv.len() > 1 && kv[1].ends_with(')') && kv[1].len() > 1 {
                    for p in kv[1][..kv[1].len() - 1].split(' ') {
                        let pv: Vec<&str> = p.splitn(2, '=').collect();
                        if pv.len() == 2 {
                            params.retain(|(k, _): &(String, String)| k != pv[0]);
                            params.push((pv[0].to_string(), pv[1].to_string()));
                        }
                    }
                }
                g.features.retain(|(k, _)| k != kv[0]);
                g.features.push((kv[0].to_string(), params));
            }
        } else {
            g.features.push(("village".into(), Vec::new()));
        }
        g
    }
}

impl std::fmt::Display for FlatGeneratorInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "2;")?;
        for (i, l) in self.layers.iter().enumerate() {
            if i > 0 {
                write!(f, ",")?;
            }
            write!(f, "{l}")?;
        }
        write!(f, ";{}", self.biome)?;
        if !self.features.is_empty() {
            write!(f, ";")?;
            for (i, (k, params)) in self.features.iter().enumerate() {
                if i > 0 {
                    write!(f, ",")?;
                }
                write!(f, "{}", k.to_lowercase())?;
                if !params.is_empty() {
                    write!(f, "(")?;
                    for (j, (pk, pv)) in params.iter().enumerate() {
                        if j > 0 {
                            write!(f, " ")?;
                        }
                        write!(f, "{pk}={pv}")?;
                    }
                    write!(f, ")")?;
                }
            }
        }
        Ok(())
    }
}

/// `ChunkProviderFlat` (block layers and the biome array).
#[derive(Debug, Clone)]
pub struct FlatGenerator {
    seed: i64,
    pub info: FlatGeneratorInfo,
    cached: [(u16, u8); 256],
    biome: u8,
}

impl FlatGenerator {
    /// `options` is `generatorOptions`; empty means the default preset
    /// (vanilla passes the empty string, which parses as no layers).
    pub fn new(seed: i64, options: &str) -> Self {
        let info = FlatGeneratorInfo::parse(Some(options));
        let mut cached = [(AIR, 0u8); 256];
        for l in &info.layers {
            for y in l.min_y..l.min_y + l.count {
                if (0..256).contains(&y) {
                    cached[y as usize] = (l.block, l.meta);
                }
            }
        }
        // WorldChunkManagerHell(func_150568_d(biome)): out-of-range ids are
        // ocean. Vanilla crashes on unregistered ids; they are ocean here.
        let biome = lookup(info.biome).map_or(0, |b| b.id);
        FlatGenerator {
            seed,
            info,
            cached,
            biome,
        }
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn biome(&self) -> u8 {
        self.biome
    }

    /// `provideChunk`, without the structure generators.
    pub fn generate(&self, _cx: i32, _cz: i32) -> (ChunkBuffer, [u8; 256]) {
        let mut buf = ChunkBuffer::new();
        for (y, &(id, meta)) in self.cached.iter().enumerate() {
            if id == AIR {
                continue;
            }
            for x in 0..16 {
                for z in 0..16 {
                    let i = ChunkBuffer::index(x, y, z);
                    buf.ids[i] = id;
                    buf.meta[i] = meta;
                }
            }
        }
        (buf, [self.biome; 256])
    }

    /// `WorldServer.createSpawnPosition` with `WorldChunkManagerHell`: a
    /// random point within 256 blocks when the biome may hold the spawn,
    /// then up to 1000 random steps looking for grass under the first air
    /// above y = 63. Y is `getAverageGroundLevel` (4).
    pub fn find_spawn(&self) -> (i32, i32, i32) {
        let mut rand = JavaRandom::new(self.seed);
        let (mut x, mut z) = (0, 0);
        if super::layer::SPAWN_BIOMES.contains(&self.biome) {
            x = -256 + rand.next_int_bounded(513);
            z = -256 + rand.next_int_bounded(513);
        }
        let top = {
            let mut y = 63;
            while y + 1 < 256 && self.cached[y + 1].0 != AIR {
                y += 1;
            }
            self.cached[y].0
        };
        // Every column is the same, so the walk either stops at once or
        // runs its 1000 steps.
        if top != GRASS {
            for _ in 0..1000 {
                x += rand.next_int_bounded(64) - rand.next_int_bounded(64);
                z += rand.next_int_bounded(64) - rand.next_int_bounded(64);
            }
        }
        (x, 4, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_preset_round_trips() {
        let g = FlatGeneratorInfo::parse(Some("2;7,2x3,2;1;village"));
        assert_eq!(g, FlatGeneratorInfo::default());
        assert_eq!(g.to_string(), "2;7,2x3,2;1;village");
        assert_eq!(g.layers[2].min_y, 3);
    }

    #[test]
    fn empty_and_invalid_strings_fall_back_to_the_default() {
        assert_eq!(
            FlatGeneratorInfo::parse(Some("")),
            FlatGeneratorInfo::default()
        );
        assert_eq!(
            FlatGeneratorInfo::parse(Some("3;7;1")),
            FlatGeneratorInfo::default()
        );
        assert_eq!(
            FlatGeneratorInfo::parse(Some("2;ax7;1")),
            FlatGeneratorInfo::default()
        );
    }

    #[test]
    fn parses_metadata_biomes_and_feature_parameters() {
        let g = FlatGeneratorInfo::parse(Some(
            "2;7,230x1,5x3,24:2;2;Village(size=3 distance=9),biome_1,decoration",
        ));
        assert_eq!(g.layers[1].count, 230);
        assert_eq!(
            g.layers[3],
            FlatLayer {
                count: 1,
                block: 24,
                meta: 2,
                min_y: 236
            }
        );
        assert_eq!(g.biome, 2);
        assert_eq!(g.features[0].0, "village");
        assert_eq!(g.features[0].1.len(), 2);
        assert!(g.has_feature("decoration"));
        assert_eq!(
            g.to_string(),
            "2;7,230x1,5x3,24:2;2;village(size=3 distance=9),biome_1,decoration"
        );
        // Layers stop at the build limit; unknown blocks become air.
        let g = FlatGeneratorInfo::parse(Some("2;250x1,20x3,999;1"));
        assert_eq!(g.layers[1].count, 6);
        assert_eq!(g.layers[2].block, 0);
        // Version 0 strings have no biome and always get a village.
        let g = FlatGeneratorInfo::parse(Some("7,3"));
        assert_eq!(g.biome, 1);
        assert!(g.has_feature("village"));
    }

    #[test]
    fn chunks_hold_the_layers_and_the_biome() {
        let g = FlatGenerator::new(5, "");
        let (buf, biomes) = g.generate(3, -2);
        assert_eq!(buf.get(0, 0, 0), (7, 0));
        assert_eq!(buf.get(15, 2, 7), (3, 0));
        assert_eq!(buf.get(4, 3, 9), (2, 0));
        assert_eq!(buf.get(4, 4, 9), (0, 0));
        assert!(biomes.iter().all(|&b| b == 1));
        let (_, y, _) = g.find_spawn();
        assert_eq!(y, 4);
    }
}
