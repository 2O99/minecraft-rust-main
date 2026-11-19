//! Load every chunk of a 1.7.10 save, read-only, and print a summary.
//!
//! ```text
//! cargo run -p mc-world --release --example inspect_world -- <world dir>
//! ```
//!
//! With a second argument, every chunk is also saved into a new world at
//! that path, reloaded, and compared section by section.
//!
//! Exits non-zero if any stored chunk fails to parse. Used to validate the
//! Anvil loader against real saves; it never writes to the world.

use mc_world::DefaultBlockProperties;
use mc_world::anvil::{AnvilChunkLoader, LoadedChunk};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn main() {
    let dir: PathBuf = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .expect("usage: inspect_world <world dir>");
    let region_dir = dir.join("region");
    let mut loader = AnvilChunkLoader::open_read_only(&dir, true);
    let out_dir = std::env::args_os().nth(2).map(PathBuf::from);
    let mut writer = out_dir.as_ref().map(|d| AnvilChunkLoader::new(d, true));
    let mut mismatches = 0usize;
    let mut saved = Vec::new();

    let mut regions = Vec::new();
    for e in std::fs::read_dir(&region_dir).expect("region directory") {
        let name = e.unwrap().file_name().into_string().unwrap();
        let parts: Vec<&str> = name.split('.').collect();
        if parts.len() == 4
            && parts[0] == "r"
            && parts[3] == "mca"
            && let (Ok(rx), Ok(rz)) = (parts[1].parse::<i32>(), parts[2].parse::<i32>())
        {
            regions.push((rx, rz));
        }
    }
    regions.sort();

    let (mut loaded, mut relocated, mut skipped, mut failed) = (0, 0, 0, 0);
    let mut histogram: BTreeMap<u32, u64> = BTreeMap::new();
    let (mut entities, mut tiles, mut max_height) = (0usize, 0usize, 0i32);

    for (rx, rz) in &regions {
        for lz in 0..32 {
            for lx in 0..32 {
                let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
                let chunk = match loader.load_chunk(cx, cz, &DefaultBlockProperties) {
                    Ok(None) => continue,
                    Ok(Some(LoadedChunk::Loaded(c))) => {
                        loaded += 1;
                        c
                    }
                    Ok(Some(LoadedChunk::Relocated { chunk, .. })) => {
                        relocated += 1;
                        chunk
                    }
                    Ok(Some(LoadedChunk::Skipped(r))) => {
                        skipped += 1;
                        eprintln!("skipped ({cx}, {cz}): {r:?}");
                        continue;
                    }
                    Err(e) => {
                        failed += 1;
                        eprintln!("FAILED ({cx}, {cz}): {e}");
                        continue;
                    }
                };
                if let Some(w) = writer.as_mut() {
                    let mut copy = chunk.clone();
                    w.save_chunk(&mut copy, 0).expect("save");
                    saved.push(chunk.clone());
                }
                entities += chunk.entities.len();
                tiles += chunk.tile_entities.len();
                for s in chunk.sections().iter().flatten() {
                    for y in 0..16 {
                        for z in 0..16 {
                            for x in 0..16 {
                                *histogram.entry(s.get_block_id(x, y, z)).or_default() += 1;
                            }
                        }
                    }
                }
                max_height = max_height.max(*chunk.height_map.iter().max().unwrap_or(&0));
            }
        }
    }

    println!("world:      {}", dir.display());
    println!("regions:    {}", regions.len());
    println!(
        "chunks:     {loaded} loaded, {relocated} relocated, {skipped} skipped, {failed} failed"
    );
    println!("entities:   {entities}");
    println!("tile ents:  {tiles}");
    println!("max height: {max_height}");
    let mut top: Vec<_> = histogram.iter().filter(|(id, _)| **id != 0).collect();
    top.sort_by(|a, b| b.1.cmp(a.1));
    println!("top block ids (excluding air):");
    for (id, n) in top.iter().take(12) {
        println!("  {id:>4}: {n}");
    }
    if let (Some(mut w), Some(d)) = (writer.take(), out_dir) {
        w.flush();
        let mut r = AnvilChunkLoader::open_read_only(&d, true);
        for orig in &saved {
            let back = match r.load_chunk(orig.x, orig.z, &DefaultBlockProperties) {
                Ok(Some(LoadedChunk::Loaded(c))) => c,
                other => {
                    mismatches += 1;
                    eprintln!("roundtrip ({}, {}): {other:?}", orig.x, orig.z);
                    continue;
                }
            };
            let same = orig.sections() == back.sections()
                && orig.height_map == back.height_map
                && orig.biomes() == back.biomes()
                && orig.entities == back.entities
                && orig.tile_entities == back.tile_entities
                && orig.tile_ticks == back.tile_ticks;
            if !same {
                mismatches += 1;
                eprintln!("roundtrip mismatch at ({}, {})", orig.x, orig.z);
            }
        }
        println!(
            "roundtrip:  {} chunks, {mismatches} mismatches",
            saved.len()
        );
    }
    if failed > 0 || mismatches > 0 {
        std::process::exit(1);
    }
}
