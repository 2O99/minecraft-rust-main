//! Rendering: texture atlas, block icons, chunk meshing and the wgpu backend.

pub mod atlas;
pub mod backend;
pub mod blocks;
pub mod camera;
pub mod chunk_arena;
pub mod cbfont;
pub mod font;
pub mod frame_vertices;
pub mod frustum;
pub mod gui;
pub mod gui_backend;
pub mod lightmap;
pub mod mesh;
pub mod model;
pub mod motion_blur;
mod pool;
pub mod tess;
pub mod textures;

/// `f` over `items` on several threads at once, the results in order: the
/// pipelines built at start-up, which Direct3D 12 compiles shaders for one
/// at a time (3–4 ms apiece).
pub(crate) fn build_in_parallel<T: Sync, R: Send>(
    items: &[T],
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let per_thread = items.len().div_ceil(threads).max(1);
    let f = &f;
    std::thread::scope(|scope| {
        let workers: Vec<_> = items
            .chunks(per_thread)
            .map(|part| scope.spawn(move || part.iter().map(f).collect::<Vec<R>>()))
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("pipeline thread"))
            .collect()
    })
}

pub use atlas::{AtlasError, TextureAtlas};
pub use backend::{
    ChunkBuffer, DrawChunk, Frame, RenderError, Renderer, Submitted, View, WorldParams,
};
pub use blocks::{BLOCKS, BlockDef, MAX_BLOCK_ID, block_by_id, block_by_name};
pub use cbfont::CbFont;
pub use font::VanillaFont;
pub use frustum::Frustum;
pub use gui::{Blend, DrawList, GuiVertex, TextureId, argb};
pub use gui_backend::{Filter, GuiRenderer};
pub use lightmap::{light_brightness, lightmap_rgb, lightmap_rgb_flash};
pub use mesh::{
    BiomeColor, BlockVertex, ChunkMesh, ChunkMesher, ChunkMeshes, ClearGlass, FACE_OFFSETS,
    MeshSource, has_special_renderer,
};
pub use model::{ModelBiped, ModelChest, ModelFace, ModelRenderer};
pub use tess::{
    AlphaTest, Fog, FogMode, Tess, TessBlend, TessCmd, TessDraw, TessRenderer, TessState,
    TessVertex,
};
