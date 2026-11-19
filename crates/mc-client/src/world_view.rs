//! The client's loaded chunks (`ChunkProviderClient` / `WorldClient`), and
//! the adapter that hands one chunk plus its neighbours to the mesher.

use mc_core::{MathHelper, Vec3};
use mc_physics::AxisAlignedBB;
use mc_render::TextureAtlas;
use mc_render::mesh::{BiomeColor, MeshSource};
use mc_world::BlockProperties;
use mc_world::anvil::{AnvilChunkLoader, LoadedChunk};
use mc_world::biome::{Colormap, biome_or_default};
use mc_world::block::{BlockAccess, BlockDef, VanillaBlocks, block_by_id, shape};
use mc_world::{Chunk, ChunkEvent, LightType};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Which world object a [`ClientWorld`] is, as Java's `!=` on `World`
/// objects tells them apart: every world made (a dimension change makes a
/// new `WorldClient`) gets its own, for OptiFine's per-world state
/// (`CustomSkyLayer.lastWorld`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorldId(u64);

impl Default for WorldId {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        WorldId(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Chunks held by the client.
#[derive(Default)]
pub struct ClientWorld {
    id: WorldId,
    /// Looked up for nearly every block read, so hashed with FxHash
    /// rather than the default SipHash.
    chunks: FxHashMap<(i32, i32), Chunk>,
    grass: Option<Arc<Colormap>>,
    foliage: Option<Arc<Colormap>>,
    /// Chunk columns whose blocks or light changed since the last
    /// [`ClientWorld::take_dirty`] (`RenderGlobal.markBlocksForUpdate`).
    dirty: FxHashSet<(i32, i32)>,
    /// `World.lightUpdateBlockList`
    light_queue: Vec<i32>,
    /// A server's world (`WorldClient`): its `ChunkProviderClient` answers
    /// `chunkExists` with `true` for every chunk, and one that has not
    /// arrived reads as the provider's `EmptyChunk` (air, no light). A
    /// single-player world is the integrated server's, where only loaded
    /// chunks exist.
    remote: bool,
    /// CheatBreaker's FPS boost with Fullbright: `updateLightByType` does
    /// nothing, on the client's world and the integrated server's alike
    /// (the lightmap is at full brightness whatever the light).
    pub skip_light_updates: bool,
}

impl BlockAccess for ClientWorld {
    fn block_id(&self, x: i32, y: i32, z: i32) -> u16 {
        self.block(x, y, z)
    }
    fn block_meta(&self, x: i32, y: i32, z: i32) -> u8 {
        self.metadata(x, y, z)
    }
    fn block_exists(&self, x: i32, z: i32) -> bool {
        self.contains(x >> 4, z >> 4)
    }
}

/// `Facing.offsetsXForSide` / `offsetsYForSide` / `offsetsZForSide`.
const FACING: [(i32, i32, i32); 6] = [
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, -1),
    (0, 0, 1),
    (-1, 0, 0),
    (1, 0, 0),
];

/// Whether a block's material is the named `Material` constant.
pub fn is_material(def: Option<&'static BlockDef>, name: &str) -> bool {
    def.is_some_and(|d| d.material.name == name)
}

/// Outcome of loading an area from disk.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LoadStats {
    pub loaded: usize,
    pub missing: usize,
    pub failed: usize,
}

impl ClientWorld {
    pub fn new() -> Self {
        Self::default()
    }

    /// Which world this is ([`WorldId`]).
    pub fn id(&self) -> WorldId {
        self.id
    }

    pub fn set_colormaps(&mut self, grass: Colormap, foliage: Colormap) {
        self.grass = Some(Arc::new(grass));
        self.foliage = Some(Arc::new(foliage));
    }

    /// The chunk at `(cx, cz)` and its loaded neighbours, copied with what
    /// the mesher reads of them (blocks, light, height maps, biomes) and
    /// this world's colours, for meshing on another thread. Positions
    /// outside them read as they do here for an unloaded chunk.
    pub fn mesh_snapshot(&self, cx: i32, cz: i32) -> ClientWorld {
        let mut chunks = FxHashMap::default();
        for dz in -1..=1 {
            for dx in -1..=1 {
                let p = (cx + dx, cz + dz);
                if let Some(c) = self.chunks.get(&p) {
                    chunks.insert(p, c.clone_terrain());
                }
            }
        }
        ClientWorld {
            chunks,
            grass: self.grass.clone(),
            foliage: self.foliage.clone(),
            remote: self.remote,
            skip_light_updates: self.skip_light_updates,
            ..Default::default()
        }
    }

    /// A world with no chunks that colours its blocks like this one (the
    /// new `WorldClient` a dimension change makes).
    pub fn emptied(&self) -> ClientWorld {
        ClientWorld {
            grass: self.grass.clone(),
            foliage: self.foliage.clone(),
            remote: self.remote,
            skip_light_updates: self.skip_light_updates,
            ..Default::default()
        }
    }

    /// This world as a server's (`WorldClient` with `ChunkProviderClient`),
    /// see [`ClientWorld::is_remote`].
    pub fn into_remote(mut self) -> ClientWorld {
        self.remote = true;
        self
    }

    /// Whether this is a server's world, where every chunk "exists"
    /// (`ChunkProviderClient.chunkExists`) and one not yet received reads as
    /// an `EmptyChunk`.
    pub fn is_remote(&self) -> bool {
        self.remote
    }

    /// `World.markBlockRangeForRenderUpdate` over a column and its
    /// neighbours, as `NetHandlerPlayClient.handleChunkData` asks for the
    /// 16×256×16 blocks of a chunk that arrived.
    pub fn mark_chunk_for_render_update(&mut self, cx: i32, cz: i32) {
        for dx in -1..=1 {
            for dz in -1..=1 {
                let p = (cx + dx, cz + dz);
                if self.chunks.contains_key(&p) {
                    self.dirty.insert(p);
                }
            }
        }
    }

    pub fn insert(&mut self, chunk: Chunk) {
        self.chunks.insert((chunk.x, chunk.z), chunk);
    }

    pub fn chunk(&self, cx: i32, cz: i32) -> Option<&Chunk> {
        self.chunks.get(&(cx, cz))
    }

    pub fn chunk_mut(&mut self, cx: i32, cz: i32) -> Option<&mut Chunk> {
        self.chunks.get_mut(&(cx, cz))
    }

    pub fn contains(&self, cx: i32, cz: i32) -> bool {
        self.chunks.contains_key(&(cx, cz))
    }

    /// `ChunkProviderClient.unloadChunk`.
    pub fn remove(&mut self, cx: i32, cz: i32) -> Option<Chunk> {
        self.chunks.remove(&(cx, cz))
    }

    /// `World.getTopSolidOrLiquidBlock`: one above the highest block whose
    /// material blocks movement and isn't leaves (`-1` when there is none
    /// or the chunk isn't loaded).
    pub fn top_solid_or_liquid(&self, x: i32, z: i32) -> i32 {
        let Some((c, lx, lz)) = self.locate(x, z) else {
            return -1;
        };
        let mut y = c.top_filled_segment() + 15;
        while y > 0 {
            let id = c.block(lx, y, lz) as u16;
            if let Some(b) = mc_world::block::block_by_id(id)
                && id != 0
                && b.material.blocks_movement
                && b.material.name != "leaves"
            {
                return y + 1;
            }
            y -= 1;
        }
        -1
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn positions(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.chunks.keys().copied()
    }

    /// Load every stored chunk within `radius` of `(cx, cz)`.
    pub fn load_area(
        &mut self,
        loader: &mut AnvilChunkLoader,
        cx: i32,
        cz: i32,
        radius: i32,
    ) -> LoadStats {
        let mut stats = LoadStats::default();
        for z in cz - radius..=cz + radius {
            for x in cx - radius..=cx + radius {
                if self.chunks.contains_key(&(x, z)) {
                    continue;
                }
                match loader.load_chunk(x, z, &VanillaBlocks) {
                    Ok(Some(LoadedChunk::Loaded(c)))
                    | Ok(Some(LoadedChunk::Relocated { chunk: c, .. })) => {
                        self.insert(c);
                        stats.loaded += 1;
                    }
                    Ok(Some(LoadedChunk::Skipped(_))) | Err(_) => stats.failed += 1,
                    Ok(None) => stats.missing += 1,
                }
            }
        }
        stats
    }

    fn locate(&self, x: i32, z: i32) -> Option<(&Chunk, usize, usize)> {
        let c = self.chunks.get(&(x >> 4, z >> 4))?;
        Some((c, (x & 15) as usize, (z & 15) as usize))
    }

    /// `World.getBlock` (air outside loaded chunks and the height range).
    pub fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        if !(0..256).contains(&y) {
            return 0;
        }
        self.locate(x, z)
            .map_or(0, |(c, lx, lz)| c.block(lx, y, lz) as u16)
    }

    pub fn metadata(&self, x: i32, y: i32, z: i32) -> u8 {
        if !(0..256).contains(&y) {
            return 0;
        }
        self.locate(x, z)
            .map_or(0, |(c, lx, lz)| c.metadata(lx, y, lz))
    }

    /// Packed `block | sky << 4` light. Above the world and in unloaded
    /// chunks the sky is fully lit; below it, dark.
    pub fn light(&self, x: i32, y: i32, z: i32) -> u32 {
        if y < 0 {
            return 0;
        }
        if y >= 256 {
            return 0xF0;
        }
        match self.locate(x, z) {
            Some((c, lx, lz)) => {
                let sky = c.saved_light_value(LightType::Sky, lx, y, lz) as u32;
                let blk = c.saved_light_value(LightType::Block, lx, y, lz) as u32;
                blk | sky << 4
            }
            None => 0xF0,
        }
    }

    /// The biome id at a column (plains for unloaded or uncomputed columns).
    pub fn biome_id(&self, x: i32, z: i32) -> u8 {
        self.locate(x, z).map_or(1, |(c, lx, lz)| c.biome(lx, lz))
    }

    /// `BlockGrass/BlockLeaves/BlockLiquid.colorMultiplier`: the 3×3
    /// average of the biome colour around `(x, z)`.
    pub fn biome_color(&self, kind: BiomeColor, x: i32, y: i32, z: i32) -> u32 {
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let biome = biome_or_default(self.biome_id(x + dx, z + dz));
                let c = match kind {
                    BiomeColor::Grass => self
                        .grass
                        .as_ref()
                        .map_or(0x7FB238, |m| biome.grass_color(x + dx, y, z + dz, m)),
                    BiomeColor::Foliage => self
                        .foliage
                        .as_ref()
                        .map_or(0x48B518, |m| biome.foliage_color(x + dx, y, z + dz, m)),
                    BiomeColor::Water => biome.water_color,
                };
                r += (c >> 16) & 255;
                g += (c >> 8) & 255;
                b += c & 255;
            }
        }
        (r / 9) << 16 | (g / 9) << 8 | (b / 9)
    }

    /// A mesher view of chunk `(cx, cz)`.
    pub fn view<'a>(&'a self, cx: i32, cz: i32, atlas: &'a TextureAtlas) -> ChunkView<'a> {
        ChunkView {
            world: self,
            ox: cx * 16,
            oz: cz * 16,
            atlas,
        }
    }

    /// The highest non-air block in a column, or `None`.
    pub fn top_block(&self, x: i32, z: i32) -> Option<i32> {
        (0..256).rev().find(|&y| self.block(x, y, z) != 0)
    }

    /// `World.getPrecipitationHeight`: one above the highest block that
    /// blocks movement or is a liquid, where rain and snow stop. −1 for an
    /// empty column or a chunk that is not loaded (`EmptyChunk`).
    ///
    /// `Chunk.getPrecipitationHeight` caches the value and forgets it when
    /// a block at or above it changes, so computing it afresh gives the
    /// same answer.
    pub fn precipitation_height(&self, x: i32, z: i32) -> i32 {
        let Some((c, lx, lz)) = self.locate(x, z) else {
            return -1;
        };
        let mut y = c.top_filled_segment() + 15;
        while y > 0 {
            if VanillaBlocks.stops_precipitation(c.block(lx, y, lz)) {
                return y + 1;
            }
            y -= 1;
        }
        -1
    }
}

/// Block changes, lighting and the `World` queries entities make.
impl ClientWorld {
    /// The registry entry of the block at a position (`None` for air).
    pub fn def(&self, x: i32, y: i32, z: i32) -> Option<&'static BlockDef> {
        match self.block(x, y, z) {
            0 => None,
            id => block_by_id(id),
        }
    }

    /// The chunk columns whose meshes are stale because blocks or light
    /// changed (`RenderGlobal.markBlockForUpdate`).
    pub fn take_dirty(&mut self) -> Vec<(i32, i32)> {
        self.dirty.drain().collect()
    }

    /// `World.markBlockForRenderUpdate(x, y, z)`: the block and its
    /// neighbours (`markBlocksForUpdate(x − 1 … x + 1)`).
    fn mark_block_for_render_update(&mut self, x: i32, z: i32) {
        for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let p = ((x + dx) >> 4, (z + dz) >> 4);
            if self.chunks.contains_key(&p) {
                self.dirty.insert(p);
            }
        }
    }

    /// `World.checkChunksExist` for the columns of a block range. In a
    /// server's world every chunk exists (`ChunkProviderClient.chunkExists`
    /// answers `true`), so only the height range can fail.
    pub fn check_chunks_exist(&self, x1: i32, y1: i32, z1: i32, x2: i32, y2: i32, z2: i32) -> bool {
        if y2 < 0 || y1 >= 256 {
            return false;
        }
        if self.remote {
            return true;
        }
        for cx in (x1 >> 4)..=(x2 >> 4) {
            for cz in (z1 >> 4)..=(z2 >> 4) {
                if !self.chunks.contains_key(&(cx, cz)) {
                    return false;
                }
            }
        }
        true
    }

    /// `World.doChunksNearChunkExist(x, y, z, radius)`.
    pub fn do_chunks_near_chunk_exist(&self, x: i32, y: i32, z: i32, r: i32) -> bool {
        self.check_chunks_exist(x - r, y - r, z - r, x + r, y + r, z + r)
    }

    /// `World.getHeightValue`: 0 for an unloaded column.
    pub fn height_value(&self, x: i32, z: i32) -> i32 {
        self.locate(x, z)
            .map_or(0, |(c, lx, lz)| c.height_value(lx, lz))
    }

    /// `World.getChunkHeightMapMinimum`
    fn chunk_height_map_minimum(&self, x: i32, z: i32) -> i32 {
        self.chunks
            .get(&(x >> 4, z >> 4))
            .map_or(0, |c| c.height_map_minimum)
    }

    /// `World.canBlockSeeTheSky` (false in an unloaded chunk, as
    /// `EmptyChunk` answers).
    pub fn can_block_see_the_sky(&self, x: i32, y: i32, z: i32) -> bool {
        self.locate(x, z)
            .is_some_and(|(c, lx, lz)| c.can_block_see_the_sky(lx, y, lz))
    }

    /// `World.canLightningStrikeAt`: rain reaches this block. It is raining
    /// (`isRaining`), the block sees the sky, nothing above it stops the
    /// rain, and the biome rains rather than snows here
    /// (`func_147478_e(x, y, z, false)`: not 0.15 or colder).
    pub fn can_lightning_strike_at(&self, x: i32, y: i32, z: i32, raining: bool) -> bool {
        if !raining || !self.can_block_see_the_sky(x, y, z) || self.precipitation_height(x, z) > y {
            return false;
        }
        let b = biome_or_default(self.biome_id(x, z));
        !b.enable_snow && b.temperature_at(x, y, z) > 0.15 && b.can_spawn_lightning_bolt()
    }

    /// `World.isBlockFreezableNaturally` (`canBlockFreezeBody(x, y, z,
    /// false)`): still water where the biome is 0.15 or colder at this
    /// height and the block light is under 10.
    pub fn is_block_freezable_naturally(&self, x: i32, y: i32, z: i32) -> bool {
        let biome = biome_or_default(self.biome_id(x, z));
        if biome.temperature_at(x, y, z) > 0.15 {
            return false;
        }
        (0..256).contains(&y)
            && self.saved_light_value(LightType::Block, x, y, z) < 10
            && matches!(self.block(x, y, z), 8 | 9)
            && self.metadata(x, y, z) == 0
    }

    /// `World.func_147478_e(x, y, z, true)`: snow can settle in this air
    /// block — the biome is 0.15 or colder here, the block light is under
    /// 10, and a snow layer could be placed (`BlockSnow.canPlaceBlockAt`).
    pub fn can_snow_at(&self, x: i32, y: i32, z: i32) -> bool {
        const SNOW_LAYER: u16 = 78;
        let biome = biome_or_default(self.biome_id(x, z));
        if biome.temperature_at(x, y, z) > 0.15 {
            return false;
        }
        (0..256).contains(&y)
            && self.saved_light_value(LightType::Block, x, y, z) < 10
            && self.block(x, y, z) == 0
            && mc_world::block::place::can_place_block_at(self, SNOW_LAYER, x, y, z)
    }

    /// `World.getSavedLightValue`: the stored light of one kind, with the
    /// kind's default in unloaded chunks (in a server's world the
    /// `EmptyChunk`'s 0).
    pub fn saved_light_value(&self, ty: LightType, x: i32, y: i32, z: i32) -> i32 {
        let y = y.clamp(0, 255);
        match self.locate(x, z) {
            Some((c, lx, lz)) => c.saved_light_value(ty, lx, y, lz) as i32,
            None if self.remote => 0,
            None => ty.default_value() as i32,
        }
    }

    /// `World.setLightValue`
    fn set_light_value(&mut self, ty: LightType, x: i32, y: i32, z: i32, value: i32) {
        if !(0..256).contains(&y) {
            return;
        }
        let Some(c) = self.chunks.get_mut(&(x >> 4, z >> 4)) else {
            return;
        };
        c.set_light_value(
            ty,
            (x & 15) as usize,
            y,
            (z & 15) as usize,
            value as u8,
            &VanillaBlocks,
        );
        self.mark_block_for_render_update(x, z);
    }

    /// `Block.getLightOpacity` / `getLightValue` of the block at a position.
    fn light_props(&self, x: i32, y: i32, z: i32) -> (i32, i32) {
        self.def(x, y, z)
            .map_or((0, 0), |d| (d.light_opacity as i32, d.light_value as i32))
    }

    /// `World.computeLightValue`
    fn compute_light_value(&self, x: i32, y: i32, z: i32, ty: LightType) -> i32 {
        if ty == LightType::Sky && self.can_block_see_the_sky(x, y, z) {
            return 15;
        }
        let (mut opacity, emitted) = self.light_props(x, y, z);
        let mut light = if ty == LightType::Sky { 0 } else { emitted };
        if opacity >= 15 && emitted > 0 {
            opacity = 1;
        }
        if opacity < 1 {
            opacity = 1;
        }
        if opacity >= 15 {
            return 0;
        }
        if light >= 14 {
            return light;
        }
        for (dx, dy, dz) in FACING {
            let v = self.saved_light_value(ty, x + dx, y + dy, z + dz) - opacity;
            if v > light {
                light = v;
            }
            if light >= 14 {
                return light;
            }
        }
        light
    }

    /// `World.updateLightByType`: re-propagate one kind of light around a
    /// changed block.
    pub fn update_light_by_type(&mut self, ty: LightType, x: i32, y: i32, z: i32) -> bool {
        if self.skip_light_updates {
            return true;
        }
        if !self.do_chunks_near_chunk_exist(x, y, z, 17) {
            return false;
        }
        const CAP: usize = 32768;
        let mut list = std::mem::take(&mut self.light_queue);
        list.clear();
        let mut head = 0usize;
        let saved = self.saved_light_value(ty, x, y, z);
        let computed = self.compute_light_value(x, y, z, ty);

        if computed > saved {
            list.push(133152);
        } else if computed < saved {
            list.push(133152 | saved << 18);
            while head < list.len() {
                let e = list[head];
                head += 1;
                let bx = (e & 63) - 32 + x;
                let by = (e >> 6 & 63) - 32 + y;
                let bz = (e >> 12 & 63) - 32 + z;
                let level = e >> 18 & 15;
                if self.saved_light_value(ty, bx, by, bz) == level {
                    self.set_light_value(ty, bx, by, bz, 0);
                    if level > 0 {
                        let dist = (bx - x).abs() + (by - y).abs() + (bz - z).abs();
                        if dist < 17 {
                            for (dx, dy, dz) in FACING {
                                let (nx, ny, nz) = (bx + dx, by + dy, bz + dz);
                                let opacity = self.light_props(nx, ny, nz).0.max(1);
                                let n = self.saved_light_value(ty, nx, ny, nz);
                                if n == level - opacity && list.len() < CAP {
                                    list.push(
                                        (nx - x + 32)
                                            | (ny - y + 32) << 6
                                            | (nz - z + 32) << 12
                                            | (level - opacity) << 18,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            head = 0;
        }

        while head < list.len() {
            let e = list[head];
            head += 1;
            let bx = (e & 63) - 32 + x;
            let by = (e >> 6 & 63) - 32 + y;
            let bz = (e >> 12 & 63) - 32 + z;
            let old = self.saved_light_value(ty, bx, by, bz);
            let new = self.compute_light_value(bx, by, bz, ty);
            if new != old {
                self.set_light_value(ty, bx, by, bz, new);
                if new > old {
                    let dist = (bx - x).abs() + (by - y).abs() + (bz - z).abs();
                    if dist < 17 && list.len() < CAP - 6 {
                        for (dx, dy, dz) in [
                            (-1, 0, 0),
                            (1, 0, 0),
                            (0, -1, 0),
                            (0, 1, 0),
                            (0, 0, -1),
                            (0, 0, 1),
                        ] {
                            let (nx, ny, nz) = (bx + dx, by + dy, bz + dz);
                            if self.saved_light_value(ty, nx, ny, nz) < new {
                                list.push(
                                    (nx - x + 32) + ((ny - y + 32) << 6) + ((nz - z + 32) << 12),
                                );
                            }
                        }
                    }
                }
            }
        }
        self.light_queue = list;
        true
    }

    /// The calls a `Chunk` made into its world while a block changed.
    fn apply_chunk_events(&mut self, events: Vec<ChunkEvent>) {
        for e in events {
            match e {
                ChunkEvent::MarkBlocksDirtyVertical { x, z, .. } => {
                    self.mark_block_for_render_update(x, z);
                }
                ChunkEvent::SkylightColumn { x, z, y_min, y_max } => {
                    self.update_skylight_neighbor_height(x, z, y_min, y_max)
                }
                ChunkEvent::TileEntityRemoved { .. } => {}
            }
        }
    }

    /// `Chunk.updateSkylightNeighborHeight`
    fn update_skylight_neighbor_height(&mut self, x: i32, z: i32, y_min: i32, y_max: i32) {
        if y_max > y_min && self.do_chunks_near_chunk_exist(x, 0, z, 16) {
            for y in y_min..y_max {
                self.update_light_by_type(LightType::Sky, x, y, z);
            }
        }
    }

    /// `Chunk.checkSkylightNeighborHeight`
    fn check_skylight_neighbor_height(&mut self, x: i32, z: i32, h: i32) {
        let height = self.height_value(x, z);
        if height > h {
            self.update_skylight_neighbor_height(x, z, h, height + 1);
        } else if height < h {
            self.update_skylight_neighbor_height(x, z, height, h + 1);
        }
    }

    /// `Chunk.recheckGaps`: sky light around columns whose height changed.
    fn recheck_gaps(&mut self, cx: i32, cz: i32) {
        if !self.do_chunks_near_chunk_exist(cx * 16 + 8, 0, cz * 16 + 8, 16) {
            return;
        }
        let Some(c) = self.chunks.get_mut(&(cx, cz)) else {
            return;
        };
        if !c.is_gap_lighting_updated() {
            return;
        }
        for (lx, lz) in c.take_gap_columns() {
            let h = self.height_value(cx * 16 + lx as i32, cz * 16 + lz as i32);
            let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
            let min = self
                .chunk_height_map_minimum(x - 1, z)
                .min(self.chunk_height_map_minimum(x + 1, z))
                .min(self.chunk_height_map_minimum(x, z - 1))
                .min(self.chunk_height_map_minimum(x, z + 1));
            self.check_skylight_neighbor_height(x, z, min);
            self.check_skylight_neighbor_height(x - 1, z, h);
            self.check_skylight_neighbor_height(x + 1, z, h);
            self.check_skylight_neighbor_height(x, z - 1, h);
            self.check_skylight_neighbor_height(x, z + 1, h);
        }
    }

    /// `World.setBlock(x, y, z, block, meta, 3)`: change the block, relight
    /// around it (`func_147451_t`) and queue the mesh updates. Returns
    /// whether the chunk changed.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: u16, meta: u8) -> bool {
        self.set_block_marking(x, y, z, id, meta, true)
    }

    /// [`Self::set_block`], re-rendering the changed block only when
    /// `render`: `setBlock`'s `markBlockForUpdate`, which needs flag 2 (and,
    /// on a client's world, no flag 4). On the integrated server that call
    /// is what sends the client the change (`S23PacketBlockChange`), so a
    /// change made without flag 2 — the leaves unmarking themselves after
    /// a decay check, a reed or cactus growing a stage — is never redrawn.
    pub fn set_block_marking(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        id: u16,
        meta: u8,
        render: bool,
    ) -> bool {
        if !(0..256).contains(&y) {
            return false;
        }
        let Some(c) = self.chunks.get_mut(&(x >> 4, z >> 4)) else {
            return false;
        };
        let changed = c.set_block(
            (x & 15) as usize,
            y,
            (z & 15) as usize,
            id as u32,
            meta,
            &VanillaBlocks,
        );
        let events = c.drain_events();
        self.apply_chunk_events(events);
        self.update_light_by_type(LightType::Sky, x, y, z);
        self.update_light_by_type(LightType::Block, x, y, z);
        if changed && render {
            self.mark_block_for_render_update(x, z);
        }
        // `Chunk.func_150804_b` runs this on the chunk's next tick.
        self.recheck_gaps(x >> 4, z >> 4);
        changed
    }

    /// `World.setBlockMetadataWithNotify(x, y, z, meta, 3)`.
    pub fn set_metadata(&mut self, x: i32, y: i32, z: i32, meta: u8) -> bool {
        let Some(c) = self.chunks.get_mut(&(x >> 4, z >> 4)) else {
            return false;
        };
        let changed = c.set_metadata((x & 15) as usize, y, (z & 15) as usize, meta);
        if changed {
            self.mark_block_for_render_update(x, z);
        }
        changed
    }

    /// `World.getLightBrightnessForSkyBlocks(x, y, z, 0)`: the `(block,
    /// sky)` light an entity at a position is drawn with, taking the
    /// brightest neighbour inside slabs and stairs (`func_149710_n`).
    pub fn light_for_render(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        let get = |ty: LightType| -> i32 {
            let y = y.max(0);
            if y >= 256 {
                return ty.default_value() as i32;
            }
            if !self.contains(x >> 4, z >> 4) {
                // A server's world reads its `EmptyChunk`.
                return if self.remote {
                    0
                } else {
                    ty.default_value() as i32
                };
            }
            // `Block.field_149783_u`, as `registerBlocks` computes it.
            let neighbor_brightness = self.def(x, y, z).is_some_and(|d| {
                d.render_type == 10
                    || matches!(d.class, "BlockStoneSlab" | "BlockWoodSlab")
                    || d.name == "farmland"
                    || !d.material.can_block_grass
                    || d.light_opacity == 0
            });
            if neighbor_brightness {
                [(0, 1, 0), (1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1)]
                    .iter()
                    .map(|&(dx, dy, dz)| self.saved_light_value(ty, x + dx, y + dy, z + dz))
                    .max()
                    .unwrap_or(0)
            } else {
                self.saved_light_value(ty, x, y, z)
            }
        };
        (get(LightType::Block) as u8, get(LightType::Sky) as u8)
    }

    /// `World.getFullBlockLightValue`: the larger of the stored sky and
    /// block light, without the night's darkening (0 below the world and
    /// in chunks that are not loaded, as in `EmptyChunk`).
    pub fn full_block_light_value(&self, x: i32, y: i32, z: i32) -> i32 {
        if y < 0 {
            return 0;
        }
        self.chunk(x >> 4, z >> 4).map_or(0, |c| {
            c.block_light_value((x & 15) as usize, y.min(255), (z & 15) as usize, 0)
        })
    }

    /// `World.getBlockLightValue(x, y, z)` with `skylightSubtracted`: the
    /// combined light level (0–15) that `Entity.getBrightness` looks up.
    pub fn block_light_value(&self, x: i32, y: i32, z: i32, skylight_subtracted: i32) -> i32 {
        if y < 0 {
            return 0;
        }
        let y = y.min(255);
        let (block, sky) = self.light_for_render(x, y, z);
        (block as i32).max(sky as i32 - skylight_subtracted).max(0)
    }

    /// `Block.colorMultiplier(world, x, y, z)`: the biome tint of a block
    /// (white for untinted blocks).
    pub fn color_multiplier(&self, def: &BlockDef, meta: u8, x: i32, y: i32, z: i32) -> u32 {
        use mc_render::textures::{Tint, tint_for};
        match tint_for(def, meta, 1) {
            Tint::None => 0xFF_FFFF,
            Tint::Grass => self.biome_color(BiomeColor::Grass, x, y, z),
            Tint::Foliage => self.biome_color(BiomeColor::Foliage, x, y, z),
            Tint::Pine => 0x61_9961,
            Tint::Birch => 0x80_A755,
            Tint::Water => self.biome_color(BiomeColor::Water, x, y, z),
            Tint::LilyPad => 0x20_8030,
            // BlockStem.getRenderColor
            Tint::Stem => {
                let m = meta as u32;
                (m * 32) << 16 | (255 - m * 8) << 8 | (m * 4)
            }
        }
    }

    /// `World.isAnyLiquid`
    pub fn is_any_liquid(&self, bb: &AxisAlignedBB) -> bool {
        let mut x0 = MathHelper::floor_double(bb.min_x);
        let x1 = MathHelper::floor_double(bb.max_x + 1.0);
        let mut y0 = MathHelper::floor_double(bb.min_y);
        let y1 = MathHelper::floor_double(bb.max_y + 1.0);
        let mut z0 = MathHelper::floor_double(bb.min_z);
        let z1 = MathHelper::floor_double(bb.max_z + 1.0);
        if bb.min_x < 0.0 {
            x0 -= 1;
        }
        if bb.min_y < 0.0 {
            y0 -= 1;
        }
        if bb.min_z < 0.0 {
            z0 -= 1;
        }
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    if self.def(x, y, z).is_some_and(|d| d.material.liquid) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `World.isMaterialInBB`
    pub fn is_material_in_bb(&self, bb: &AxisAlignedBB, material: &str) -> bool {
        let x0 = MathHelper::floor_double(bb.min_x);
        let x1 = MathHelper::floor_double(bb.max_x + 1.0);
        let y0 = MathHelper::floor_double(bb.min_y);
        let y1 = MathHelper::floor_double(bb.max_y + 1.0);
        let z0 = MathHelper::floor_double(bb.min_z);
        let z1 = MathHelper::floor_double(bb.max_z + 1.0);
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    if is_material(self.def(x, y, z), material) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `World.func_147470_e`: fire or lava inside the box.
    pub fn is_fire_in_bb(&self, bb: &AxisAlignedBB) -> bool {
        let x0 = MathHelper::floor_double(bb.min_x);
        let x1 = MathHelper::floor_double(bb.max_x + 1.0);
        let y0 = MathHelper::floor_double(bb.min_y);
        let y1 = MathHelper::floor_double(bb.max_y + 1.0);
        let z0 = MathHelper::floor_double(bb.min_z);
        let z1 = MathHelper::floor_double(bb.max_z + 1.0);
        if !self.check_chunks_exist(x0, y0, z0, x1, y1, z1) {
            return false;
        }
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    // Blocks.fire, flowing_lava, lava
                    if matches!(self.block(x, y, z), 51 | 10 | 11) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `World.handleMaterialAcceleration(bb, material, entity)`: whether
    /// the box touches the liquid, and the normalized push of its flow
    /// (zero when there is none); the caller adds `flow × 0.014` to the
    /// entity's motion.
    pub fn handle_material_acceleration(&self, bb: &AxisAlignedBB, material: &str) -> (bool, Vec3) {
        let x0 = MathHelper::floor_double(bb.min_x);
        let x1 = MathHelper::floor_double(bb.max_x + 1.0);
        let y0 = MathHelper::floor_double(bb.min_y);
        let y1 = MathHelper::floor_double(bb.max_y + 1.0);
        let z0 = MathHelper::floor_double(bb.min_z);
        let z1 = MathHelper::floor_double(bb.max_z + 1.0);
        let mut flow = Vec3::new(0.0, 0.0, 0.0);
        if !self.check_chunks_exist(x0, y0, z0, x1, y1, z1) {
            return (false, flow);
        }
        let mut inside = false;
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    if is_material(self.def(x, y, z), material) {
                        let surface = ((y + 1) as f32
                            - shape::liquid_height_percent(self.metadata(x, y, z)))
                            as f64;
                        if y1 as f64 >= surface {
                            inside = true;
                            flow = flow + shape::liquid_flow_vector(self, x, y, z);
                        }
                    }
                }
            }
        }
        if flow.length() > 0.0 {
            flow = flow.normalize();
        }
        (inside, flow)
    }

    /// `World.isAABBInMaterial`: a block of the material whose liquid
    /// surface (`y + 1 − meta / 8` below a full level) reaches the box's
    /// bottom.
    pub fn is_aabb_in_material(&self, bb: &AxisAlignedBB, material: &str) -> bool {
        let x0 = MathHelper::floor_double(bb.min_x);
        let x1 = MathHelper::floor_double(bb.max_x + 1.0);
        let y0 = MathHelper::floor_double(bb.min_y);
        let y1 = MathHelper::floor_double(bb.max_y + 1.0);
        let z0 = MathHelper::floor_double(bb.min_z);
        let z1 = MathHelper::floor_double(bb.max_z + 1.0);
        for x in x0..x1 {
            for y in y0..y1 {
                for z in z0..z1 {
                    if is_material(self.def(x, y, z), material) {
                        let meta = self.metadata(x, y, z);
                        let mut top = (y + 1) as f64;
                        if meta < 8 {
                            top = (y + 1) as f64 - meta as f64 / 8.0;
                        }
                        if top >= bb.min_y {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

/// One chunk, in chunk-local coordinates, with access to its neighbours.
pub struct ChunkView<'a> {
    world: &'a ClientWorld,
    ox: i32,
    oz: i32,
    atlas: &'a TextureAtlas,
}

impl MeshSource for ChunkView<'_> {
    fn block_at(&self, x: i32, y: i32, z: i32) -> u16 {
        self.world.block(self.ox + x, y, self.oz + z)
    }
    fn meta_at(&self, x: i32, y: i32, z: i32) -> u8 {
        self.world.metadata(self.ox + x, y, self.oz + z)
    }
    fn light_at(&self, x: i32, y: i32, z: i32) -> u32 {
        self.world.light(self.ox + x, y, self.oz + z)
    }
    fn tile(&self, name: &str) -> Option<u32> {
        self.atlas.find_tile(name)
    }
    fn biome_color(&self, kind: BiomeColor, x: i32, y: i32, z: i32) -> u32 {
        self.world.biome_color(kind, self.ox + x, y, self.oz + z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_render::ChunkMesher;

    fn world_with_column() -> ClientWorld {
        let mut w = ClientWorld::new();
        let mut c = Chunk::new(0, 0, true);
        for y in 0..64 {
            c.set_block(3, y, 4, 1, 0, &VanillaBlocks);
        }
        c.set_block(3, 64, 4, 2, 0, &VanillaBlocks);
        c.generate_skylight_map(&VanillaBlocks);
        w.insert(c);
        w
    }

    #[test]
    fn world_coordinates_map_into_chunks() {
        let w = world_with_column();
        assert_eq!(w.block(3, 10, 4), 1);
        assert_eq!(w.block(3, 64, 4), 2);
        assert_eq!(w.block(3, 65, 4), 0);
        assert_eq!(w.block(-13, 10, 4), 0, "unloaded chunk");
        assert_eq!(w.top_block(3, 4), Some(64));
    }

    #[test]
    fn sky_light_above_ground_is_full() {
        let w = world_with_column();
        assert_eq!(w.light(3, 65, 4) >> 4, 15);
        assert_eq!(w.light(3, 300, 4), 0xF0);
        assert_eq!(w.light(3, -1, 4), 0);
    }

    #[test]
    fn meshing_a_real_chunk_produces_visible_faces() {
        let w = world_with_column();
        let atlas = TextureAtlas::empty_placeholder();
        let mesh = ChunkMesher::new().mesh(&w.view(0, 0, &atlas));
        // A 1×1 column: four sides per block plus top and bottom, plus the
        // grass overlay on the top block's four sides.
        assert_eq!(mesh.solid.quad_count(), 65 * 4 + 2 + 4);
        // The top face is lit by the sky.
        assert!(mesh.solid.vertices.iter().any(|v| v.light >> 16 == 240));
    }

    #[test]
    fn biome_colour_defaults_without_colormaps() {
        let w = world_with_column();
        assert_eq!(w.biome_color(BiomeColor::Water, 3, 64, 4), 0xFFFFFF);
    }

    #[test]
    fn fullbright_skips_light_updates() {
        // A server's world, so the chunks around count as existing.
        let mut lit = world_with_column().into_remote();
        lit.set_block(3, 66, 4, 89, 0);
        assert_eq!(lit.saved_light_value(LightType::Block, 3, 67, 4), 14);
        // CheatBreaker's World.updateLightByType under Fullbright.
        let mut skipped = world_with_column().into_remote();
        skipped.skip_light_updates = true;
        skipped.set_block(3, 66, 4, 89, 0);
        assert_eq!(skipped.saved_light_value(LightType::Block, 3, 67, 4), 0);
        assert!(skipped.emptied().skip_light_updates);
    }
}
