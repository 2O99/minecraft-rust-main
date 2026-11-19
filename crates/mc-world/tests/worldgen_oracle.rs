//! Compares the Rust world generator with output dumped from the vanilla
//! 1.7.10 classes (a JDK test oracle, see `tests/data/gen/README.md`).

use mc_world::r#gen::{BiomeLayers, LayerWorldType, OverworldGenerator, OverworldType};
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

fn ints(b: &[u8]) -> Vec<i32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| i32::from_be_bytes(*c))
        .collect()
}

fn check_layers(seed: i64, name: &str, ty: LayerWorldType, x: i32, z: i32, w: usize, h: usize) {
    let all = ints(&data(&format!("layers_{name}.bin")));
    let (gen_biomes, idx) = all.split_at(w * h);
    let layers = BiomeLayers::new(seed, ty);
    let got = layers.biomes_for_generation(x, z, w, h);
    let bad = got.iter().zip(gen_biomes).filter(|(a, b)| a != b).count();
    assert_eq!(bad, 0, "genBiomes mismatches for seed {seed} {name}");
    let got = layers.biomes_at(x * 4, z * 4, w, h);
    let bad = got.iter().zip(idx).filter(|(a, b)| a != b).count();
    assert_eq!(bad, 0, "biomeIndexLayer mismatches for seed {seed} {name}");
}

#[test]
fn biome_layers_match_vanilla_default() {
    check_layers(
        12345,
        "12345_default",
        LayerWorldType::Default,
        -40,
        -40,
        80,
        80,
    );
}

#[test]
fn biome_layers_match_vanilla_large_biomes() {
    check_layers(
        -6984854390176336655,
        "-6984854390176336655_largeBiomes",
        LayerWorldType::LargeBiomes,
        100,
        -300,
        64,
        64,
    );
}

#[test]
fn biome_layers_match_vanilla_default_1_1() {
    check_layers(
        0,
        "0_default_1_1",
        LayerWorldType::Default11,
        -10,
        5,
        48,
        48,
    );
}

#[test]
fn biome_layers_match_vanilla_amplified() {
    check_layers(
        8675309,
        "8675309_amplified",
        LayerWorldType::Amplified,
        2000,
        2000,
        64,
        64,
    );
}

#[test]
fn biome_layers_match_vanilla_wide_area() {
    check_layers(42, "42_wide", LayerWorldType::Default, -150, -150, 300, 300);
}

/// Compare `provideChunk` output (biomes, block ids and metadata) for the
/// listed chunks, reporting the mismatch count per chunk.
fn check_chunks(seed: i64, name: &str, ty: OverworldType, chunks: &[(i32, i32)]) {
    let all = data(&format!("chunks_{seed}_{name}.bin"));
    let per = 256 + 65536 * 3;
    assert_eq!(all.len(), per * chunks.len(), "fixture size");
    let generator = OverworldGenerator::new(seed, ty);
    let mut report = Vec::new();
    for (k, &(cx, cz)) in chunks.iter().enumerate() {
        let want = &all[k * per..(k + 1) * per];
        let (buf, biomes) = generator.generate(cx, cz);
        let biome_bad = biomes
            .iter()
            .zip(&want[..256])
            .filter(|(a, b)| a != b)
            .count();
        let mut block_bad = 0;
        let mut first = None;
        let mut solid = 0;
        for y in 0..256 {
            for z in 0..16 {
                for x in 0..16 {
                    let o = 256 + ((y * 16 + z) * 16 + x) * 3;
                    let id = u16::from_be_bytes([want[o], want[o + 1]]);
                    let meta = want[o + 2];
                    if id != 0 {
                        solid += 1;
                    }
                    let (gid, gmeta) = buf.get(x, y, z);
                    // Metadata only matters where there is a block.
                    if gid != id || (id != 0 && gmeta != meta) {
                        block_bad += 1;
                        first.get_or_insert((x, y, z, id, meta, gid, gmeta));
                    }
                }
            }
        }
        assert!(solid > 1000, "fixture chunk ({cx},{cz}) looks empty");
        if biome_bad + block_bad > 0 {
            report.push(format!(
                "chunk ({cx},{cz}): {biome_bad} biome and {block_bad} block mismatches, first {first:?}"
            ));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn chunks_match_vanilla_default() {
    check_chunks(
        12345,
        "default",
        OverworldType::Default,
        &[(0, 0), (-22, -64), (-4, 56), (-1, -14), (14, -64), (7, -3)],
    );
}

#[test]
fn chunks_match_vanilla_mesa() {
    check_chunks(
        10,
        "default",
        OverworldType::Default,
        &[(-28, -64), (-13, -55), (-17, -64)],
    );
}

#[test]
fn chunks_match_vanilla_rare_biomes() {
    check_chunks(18, "default", OverworldType::Default, &[(-10, 35)]);
    check_chunks(6, "default", OverworldType::Default, &[(-35, 32)]);
    check_chunks(14, "default", OverworldType::Default, &[(56, -8)]);
}

#[test]
fn chunks_match_vanilla_world_types() {
    check_chunks(
        12345,
        "amplified",
        OverworldType::Amplified,
        &[(3, 3), (-1, -14)],
    );
    check_chunks(
        -6984854390176336655,
        "largeBiomes",
        OverworldType::LargeBiomes,
        &[(5, 5)],
    );
    check_chunks(0, "default_1_1", OverworldType::Default11, &[(2, -2)]);
}
