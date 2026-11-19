//! Compares `ChunkProviderGenerate.populate` with vanilla 1.7.10 output
//! (a JDK test oracle, see `tests/data/gen/README.md`): blocks, metadata,
//! chest and spawner tile entities and the scheduled ticks left behind.

use mc_nbt::{NbtCompound, NbtTag};
use mc_world::Chunk;
use mc_world::block::VanillaBlocks;
use mc_world::r#gen::populate::{self, ChunkSource, GenWorld, PopulateState};
use mc_world::r#gen::{OverworldGenerator, OverworldType};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::PathBuf;

fn data(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/gen")
        .join(format!("{name}.gz"));
    let raw = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&raw[..])
        .read_to_end(&mut out)
        .expect("gzip fixture");
    out
}

struct Source {
    generator: OverworldGenerator,
    chunks: HashMap<(i32, i32), Chunk>,
}

impl ChunkSource for Source {
    fn chunk_mut(&mut self, cx: i32, cz: i32) -> &mut Chunk {
        let generator = &self.generator;
        self.chunks.entry((cx, cz)).or_insert_with(|| {
            let (buf, biomes) = generator.generate(cx, cz);
            buf.into_chunk(cx, cz, biomes, &VanillaBlocks)
        })
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn i16(&mut self) -> i16 {
        i16::from_be_bytes(self.take(2).try_into().unwrap())
    }
    fn i32(&mut self) -> i32 {
        i32::from_be_bytes(self.take(4).try_into().unwrap())
    }
    fn utf(&mut self) -> String {
        let n = self.i16() as usize;
        String::from_utf8(self.take(n).to_vec()).unwrap()
    }
}

/// One chest stack: slot, id, count, damage, stored enchantments.
type Stack = (u8, i16, u8, i16, Vec<(i16, i16)>);

/// A tile entity reduced to what the oracle dumps.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tile {
    Chest(Vec<Stack>),
    Spawner(String),
    Other(String),
}

fn read_tile(r: &mut Reader) -> ((i32, i32, i32), Tile) {
    let pos = (r.i32(), r.i32(), r.i32());
    let kind = r.utf();
    let t = match kind.as_str() {
        "Chest" => {
            let n = r.i32();
            let mut items: Vec<Stack> = (0..n)
                .map(|_| {
                    let slot = r.u8();
                    let id = r.i16();
                    let count = r.u8();
                    let dmg = r.i16();
                    let e = r.i32();
                    let ench = (0..e).map(|_| (r.i16(), r.i16())).collect();
                    (slot, id, count, dmg, ench)
                })
                .collect();
            items.sort();
            Tile::Chest(items)
        }
        "MobSpawner" => Tile::Spawner(r.utf()),
        _ => Tile::Other(kind),
    };
    (pos, t)
}

fn rust_tile(t: &NbtCompound) -> Tile {
    match t.get_string("id") {
        Some("Chest") => {
            let mut items = Vec::new();
            for it in t.get_list("Items").into_iter().flat_map(|l| l.iter()) {
                let NbtTag::Compound(c) = it else { continue };
                let mut ench = Vec::new();
                let stored = c
                    .get_compound("tag")
                    .and_then(|t| t.get_list("StoredEnchantments"));
                for e in stored.into_iter().flat_map(|l| l.iter()) {
                    if let NbtTag::Compound(e) = e {
                        ench.push((e.get_short("id").unwrap(), e.get_short("lvl").unwrap()));
                    }
                }
                items.push((
                    c.get_byte("Slot").unwrap() as u8,
                    c.get_short("id").unwrap(),
                    c.get_byte("Count").unwrap() as u8,
                    c.get_short("Damage").unwrap(),
                    ench,
                ));
            }
            items.sort();
            Tile::Chest(items)
        }
        Some("MobSpawner") => Tile::Spawner(t.get_string("EntityId").unwrap_or("").to_string()),
        other => Tile::Other(other.unwrap_or("").to_string()),
    }
}

/// Populate chunks `cx0..cx0+n` × `cz0..cz0+n` (x outer) like the oracle,
/// then compare every chunk up to `+n` (population spills into +x/+z).
fn check(seed: i64, name: &str, ty: OverworldType, world_rand: i64, cx0: i32, cz0: i32, n: i32) {
    let raw = data(&format!("pop_{seed}_{name}.bin"));
    let mut src = Source {
        generator: OverworldGenerator::new(seed, ty),
        chunks: HashMap::new(),
    };
    let mut state = PopulateState::new();
    let mut w = GenWorld::new(&mut src, world_rand);
    for cx in cx0..cx0 + n {
        for cz in cz0..cz0 + n {
            populate::populate(&mut w, &mut state, seed, cx, cz);
        }
    }
    let pending = w.take_pending();
    if let Some(probe) = std::env::var_os("MC_POP_PROBE") {
        let v: Vec<i32> = probe
            .to_str()
            .unwrap()
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect();
        for p in v.chunks(3) {
            let (x, y, z) = (p[0], p[1], p[2]);
            eprintln!(
                "P {x} {y} {z} light {} sky {} below {} height {}",
                w.full_light(x, y, z),
                w.saved_light(mc_world::LightType::Sky, x, y, z),
                w.block(x, y - 1, z),
                w.height(x, z)
            );
        }
    }

    let mut r = Reader(&raw);
    let mut report = Vec::new();
    let mut kinds: BTreeMap<(u16, u8, u16, u8), usize> = BTreeMap::new();
    for cx in cx0..=cx0 + n {
        for cz in cz0..=cz0 + n {
            let blocks = r.take(65536 * 3).to_vec();
            let c = w.chunk(cx, cz);
            let mut bad = 0;
            let mut first = None;
            for y in 0..256usize {
                for z in 0..16usize {
                    for x in 0..16usize {
                        let o = ((y * 16 + z) * 16 + x) * 3;
                        let id = u16::from_be_bytes([blocks[o], blocks[o + 1]]);
                        let meta = blocks[o + 2];
                        let gid = c.block(x, y as i32, z) as u16;
                        let gmeta = c.metadata(x, y as i32, z);
                        if gid != id || (id != 0 && gmeta != meta) {
                            bad += 1;
                            let wx = cx * 16 + x as i32;
                            let wz = cz * 16 + z as i32;
                            first.get_or_insert((wx, y, wz, id, meta, gid, gmeta));
                            *kinds.entry((id, meta, gid, gmeta)).or_default() += 1;
                            if std::env::var_os("MC_POP_DUMP").is_some() {
                                eprintln!("M {wx} {y} {wz} {id}:{meta} {gid}:{gmeta}");
                            }
                        }
                    }
                }
            }
            let nt = r.i32();
            let want: BTreeMap<_, _> = (0..nt).map(|_| read_tile(&mut r)).collect();
            let got: BTreeMap<_, _> = c
                .tile_entities
                .iter()
                .map(|(p, t)| (*p, rust_tile(t)))
                .collect();
            if bad > 0 || want != got {
                report.push(format!(
                    "chunk ({cx},{cz}): {bad} block mismatches, first (x,y,z, want id,meta, got id,meta) {first:?}"
                ));
                if want != got {
                    report.push(format!("  want tiles {want:?}\n  got tiles  {got:?}"));
                }
            }
        }
    }
    let np = r.i32();
    let want_ticks: BTreeSet<(i32, i32, i32, i32)> = (0..np)
        .map(|_| {
            let t = (r.i32(), r.i32(), r.i32(), r.i32());
            r.i32();
            t
        })
        .collect();
    let got_ticks: BTreeSet<(i32, i32, i32, i32)> = pending
        .iter()
        .map(|p| (p.x, p.y, p.z, p.block as i32))
        .collect();
    if want_ticks != got_ticks {
        if std::env::var_os("MC_POP_DUMP").is_some() {
            eprintln!(
                "want ticks {:?}",
                want_ticks.iter().take(10).collect::<Vec<_>>()
            );
            eprintln!(
                "got ticks {:?}",
                got_ticks.iter().take(10).collect::<Vec<_>>()
            );
        }
        report.push(format!(
            "scheduled ticks differ: {} vanilla, {} rust, {} only vanilla, {} only rust",
            want_ticks.len(),
            got_ticks.len(),
            want_ticks.difference(&got_ticks).count(),
            got_ticks.difference(&want_ticks).count()
        ));
    }
    assert!(r.0.is_empty(), "fixture has trailing data");
    if !report.is_empty() {
        let mut top: Vec<_> = kinds.into_iter().collect();
        top.sort_by_key(|e| std::cmp::Reverse(e.1));
        top.truncate(12);
        panic!(
            "population differs from vanilla:\n{}\nmost common ((want id, meta, got id, meta), count): {top:?}",
            report.join("\n")
        );
    }
}

/// Liquid flow recurses deeply in immediate-update mode, as in vanilla.
fn on_big_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn population_matches_vanilla_12345() {
    on_big_stack(|| check(12345, "default", OverworldType::Default, 99, 0, 0, 4));
}

#[test]
fn population_matches_vanilla_one_chunk() {
    on_big_stack(|| check(12345, "one", OverworldType::Default, 99, 0, 0, 1));
}

/// One 2×2 population per biome family, in an area of that biome only.
/// (seed, fixture name, first chunk x, first chunk z)
const BIOME_SITES: &[(i64, &str, i32, i32)] = &[
    (12345, "plains", -31, -1),
    (12345, "desert", 46, -60),
    (12345, "hills", -9, 9),
    (12345, "forest", 18, -1),
    (12345, "taiga", 7, -10),
    (12345, "swamp", 22, 27),
    (12345, "ice", 305, -276),
    (12345, "mushroom", 332, 17),
    (12345, "jungle", 54, -115),
    (12345, "birch", -34, 23),
    (12345, "roofed", -42, 33),
    (12345, "megataiga", -4, 59),
    (12345, "savanna", 27, -49),
    (12345, "mesa", -14, 270),
    (12345, "mesaforest", -30, 288),
    (12345, "sunflower", 56, 45),
    (12345, "flowerforest", -74, 78),
    (12345, "swampm", -16, 38),
    (12345, "icespikes", 309, -232),
    (12345, "birchm", -81, 75),
    (12345, "savannam", 232, 215),
    (12345, "bryce", 381, 179),
    (1, "junglem", 72, -5),
    (1, "roofedm", -96, 190),
    (1, "megaspruce", -348, 333),
];

#[test]
fn population_matches_vanilla_in_every_biome_family() {
    on_big_stack(|| {
        let mut failed = Vec::new();
        let only = std::env::var("MC_POP_SITE").ok();
        for &(seed, name, cx, cz) in BIOME_SITES {
            if only.as_deref().is_some_and(|o| o != name) {
                continue;
            }
            let r = std::panic::catch_unwind(|| {
                check(seed, name, OverworldType::Default, 7, cx, cz, 2)
            });
            if let Err(e) = r {
                let msg = e.downcast_ref::<String>().cloned().unwrap_or_default();
                failed.push(format!("{name}: {msg}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n\n"));
    });
}
