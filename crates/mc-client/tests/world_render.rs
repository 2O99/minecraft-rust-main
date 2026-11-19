//! Integration: Anvil chunk data → client world → mesher → GPU-ready buffers.
//!
//! These exercise the seams between crates that the unit tests inside each
//! crate cannot cover: `mc-world` produces block, metadata and light data,
//! `mc-client` adapts it across chunk borders, `mc-render` turns it into
//! geometry, and the result must satisfy the GPU upload constraints.
//!
//! Set `MC_TEST_WORLD` to a 1.7.10 save directory to also mesh a real world.

use mc_client::world_view::ClientWorld;
use mc_render::TextureAtlas;
use mc_render::mesh::{BlockVertex, ChunkMesher, ChunkMeshes};
use mc_world::Chunk;
use mc_world::anvil::AnvilChunkLoader;
use mc_world::block::VanillaBlocks;

/// A 3×3-chunk landscape: stone, dirt, grass, a pond and a glass pillar.
fn landscape() -> ClientWorld {
    let mut w = ClientWorld::new();
    for cz in -1..=1 {
        for cx in -1..=1 {
            let mut c = Chunk::new(cx, cz, true);
            for x in 0..16 {
                for z in 0..16 {
                    for y in 0..60 {
                        c.set_block(x, y, z, 1, 0, &VanillaBlocks);
                    }
                    for y in 60..63 {
                        c.set_block(x, y, z, 3, 0, &VanillaBlocks);
                    }
                    c.set_block(x, 63, z, 2, 0, &VanillaBlocks);
                }
            }
            if (cx, cz) == (0, 0) {
                for x in 4..8 {
                    for z in 4..8 {
                        c.set_block(x, 63, z, 9, 0, &VanillaBlocks);
                    }
                }
                for y in 64..68 {
                    c.set_block(10, y, 10, 20, 0, &VanillaBlocks);
                }
                c.set_block(12, 64, 3, 37, 0, &VanillaBlocks); // dandelion
                c.set_block(13, 64, 3, 44, 0, &VanillaBlocks); // slab
            }
            c.generate_skylight_map(&VanillaBlocks);
            w.insert(c);
        }
    }
    w
}

fn mesh_centre(all_faces: bool) -> ChunkMeshes {
    let w = landscape();
    let atlas = TextureAtlas::empty_placeholder();
    ChunkMesher {
        render_all_faces: all_faces,
        ..ChunkMesher::default()
    }
    .mesh(&w.view(0, 0, &atlas))
}

fn all_vertices(m: &ChunkMeshes) -> impl Iterator<Item = &BlockVertex> {
    m.solid.vertices.iter().chain(m.translucent.vertices.iter())
}

#[test]
fn meshing_a_landscape_produces_both_passes() {
    let m = mesh_centre(false);
    assert!(!m.solid.is_empty());
    assert!(!m.translucent.is_empty(), "the pond is drawn in pass 1");
    assert_eq!(m.solid.indices.len(), m.solid.quad_count() * 6);
}

#[test]
fn mesh_indices_are_within_bounds() {
    let m = mesh_centre(false);
    for mesh in [&m.solid, &m.translucent] {
        let n = mesh.vertices.len() as u32;
        assert!(mesh.indices.iter().all(|i| *i < n));
    }
}

#[test]
fn chunk_borders_cull_against_loaded_neighbours() {
    // The terrain is continuous across chunks, so no side faces of the
    // buried stone appear on the chunk edges.
    let m = mesh_centre(false);
    let edge_faces = m
        .solid
        .vertices
        .chunks(4)
        .filter(|q| q.iter().all(|v| v.position[0] == 0.0) && q[0].position[1] < 60.0)
        .count();
    assert_eq!(edge_faces, 0);
}

#[test]
fn mesh_is_deterministic_across_runs() {
    let a = mesh_centre(false);
    let b = mesh_centre(false);
    assert_eq!(a.solid.indices, b.solid.indices);
    assert_eq!(a.solid.vertices, b.solid.vertices);
    assert_eq!(a.translucent.vertices, b.translucent.vertices);
}

#[test]
fn geometry_stays_near_the_chunk_volume() {
    let m = mesh_centre(false);
    for v in all_vertices(&m) {
        let [x, y, z] = v.position;
        assert!((-0.5..=16.5).contains(&x), "x = {x}");
        assert!((-0.5..=256.0).contains(&y), "y = {y}");
        assert!((-0.5..=16.5).contains(&z), "z = {z}");
    }
}

#[test]
fn culled_mesh_is_substantially_smaller_than_unculled() {
    let culled = mesh_centre(false).quad_count();
    let all = mesh_centre(true).quad_count();
    let ratio = culled as f64 / all as f64;
    assert!(ratio < 0.05, "culling removed too little: {culled} / {all}");
}

#[test]
fn surface_is_sky_lit_and_shaded() {
    let m = mesh_centre(false);
    let tops: Vec<_> = m
        .solid
        .vertices
        .chunks(4)
        .filter(|q| q.iter().all(|v| v.position[1] == 64.0))
        .collect();
    assert!(!tops.is_empty());
    assert!(
        tops.iter().all(|q| q[0].light >> 16 == 240),
        "grass tops see the sky"
    );
}

#[test]
fn vertices_are_gpu_uploadable() {
    let m = mesh_centre(false);
    let bytes = bytemuck::cast_slice::<_, u8>(&m.solid.vertices);
    assert_eq!(
        bytes.len(),
        m.solid.vertices.len() * std::mem::size_of::<BlockVertex>()
    );
}

#[test]
fn mesh_stats_are_mutually_consistent() {
    let m = mesh_centre(false);
    for mesh in [&m.solid, &m.translucent] {
        assert_eq!(mesh.indices.len(), mesh.quad_count() * 6);
        assert_eq!(mesh.vertices.len(), mesh.quad_count() * 4);
    }
}

/// Mesh every chunk of a real save near its spawn.
#[test]
fn meshes_a_real_world_when_available() {
    let Some(dir) = std::env::var_os("MC_TEST_WORLD") else {
        eprintln!("skipping: MC_TEST_WORLD not set");
        return;
    };
    let mut loader = AnvilChunkLoader::open_read_only(&dir, true);
    let mut w = ClientWorld::new();
    let stats = w.load_area(&mut loader, 0, 0, 4);
    assert_eq!(stats.failed, 0);
    let atlas = TextureAtlas::empty_placeholder();
    let mut quads = 0;
    for (cx, cz) in w.positions().collect::<Vec<_>>() {
        quads += ChunkMesher::new()
            .mesh(&w.view(cx, cz, &atlas))
            .quad_count();
    }
    eprintln!("{} chunks, {quads} quads", w.len());
}
