//! Port of `net.minecraft.world.chunk.Chunk`.
//!
//! A 16×256×16 column: sixteen optional [`ExtendedBlockStorage`] sections, a
//! height map, a precipitation height map, a biome array, and the per-chunk
//! entity / tile-entity data.
//!
//! # What lives here and what does not
//!
//! Everything vanilla computes from the chunk's own data is ported here:
//! block and metadata access, `setBlock` (`func_150807_a`), height map and
//! initial skylight generation, `relightBlock`, precipitation height, light
//! queries and `fillChunk` (the `S21`/`S26` network payload decoder).
//!
//! Vanilla's `Chunk` also calls back into `World` — to propagate light into
//! neighbouring chunks, mark render regions dirty and fire block callbacks.
//! The chunk cannot see its neighbours, so those calls are recorded as
//! [`ChunkEvent`]s which the owning world drains with
//! [`Chunk::drain_events`]. The order and arguments of the events match the
//! order in which vanilla makes the calls.
//!
//! Entities, tile entities and scheduled ticks are kept as their raw NBT
//! compounds until the entity / tile-entity systems are ported, so loading
//! and re-saving a chunk is lossless.

use crate::error::{WorldError, WorldResult};
use crate::nibble::NibbleArray;
use crate::section::{BlockProperties, ExtendedBlockStorage, SECTION_VOLUME};
use mc_nbt::NbtCompound;
use std::collections::BTreeMap;
use std::sync::Arc;

/// `EnumSkyBlock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LightType {
    /// Default value 15.
    Sky,
    /// Default value 0.
    Block,
}

impl LightType {
    /// `EnumSkyBlock.defaultLightValue`.
    pub const fn default_value(self) -> u8 {
        match self {
            LightType::Sky => 15,
            LightType::Block => 0,
        }
    }
}

/// A call vanilla's `Chunk` makes into `World`, recorded for the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkEvent {
    /// `World.markBlocksDirtyVertical(x, z, y1, y2)` (world coordinates).
    MarkBlocksDirtyVertical { x: i32, z: i32, y1: i32, y2: i32 },
    /// `Chunk.updateSkylightNeighborHeight(x, z, y_min, y_max)` — run
    /// `World.updateLightByType(Sky, x, y, z)` for `y` in `y_min..y_max`, if
    /// the surrounding chunks exist (world coordinates).
    SkylightColumn {
        x: i32,
        z: i32,
        y_min: i32,
        y_max: i32,
    },
    /// The block at a world position changed and its tile entity (if any) was
    /// removed — vanilla's client-side `World.removeTileEntity` call.
    TileEntityRemoved { x: i32, y: i32, z: i32 },
}

/// Number of sections in a chunk.
pub const SECTIONS: usize = 16;

/// A 16×256×16 chunk column.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// `xPosition`
    pub x: i32,
    /// `zPosition`
    pub z: i32,
    has_sky: bool,
    /// Shared copy-on-write: a copy of the chunk (a mesher's or
    /// population's snapshot) costs a reference per section, and a write
    /// copies a section only while such a copy still holds it.
    sections: [Option<Arc<ExtendedBlockStorage>>; SECTIONS],
    /// `blockBiomeArray` — 255 means "not yet computed".
    biomes: [u8; 256],
    /// `heightMap` — index `z << 4 | x`.
    pub height_map: [i32; 256],
    /// `precipitationHeightMap` — `-999` means "not yet computed".
    precipitation_height_map: [i32; 256],
    update_skylight_columns: [bool; 256],
    is_gap_lighting_updated: bool,
    /// `heightMapMinimum`
    pub height_map_minimum: i32,
    pub is_terrain_populated: bool,
    pub is_light_populated: bool,
    pub is_modified: bool,
    pub has_entities: bool,
    pub is_chunk_loaded: bool,
    pub last_save_time: i64,
    pub inhabited_time: i64,
    /// Raw entity compounds (`Entities`), awaiting the entity system.
    pub entities: Vec<NbtCompound>,
    /// Raw tile-entity compounds keyed by world position (`TileEntities`).
    pub tile_entities: BTreeMap<(i32, i32, i32), NbtCompound>,
    /// Raw scheduled-tick compounds (`TileTicks`).
    pub tile_ticks: Vec<NbtCompound>,
    events: Vec<ChunkEvent>,
}

/// Two section slots hold the same data (the same shared section, or equal
/// ones).
fn same_section(
    a: &Option<Arc<ExtendedBlockStorage>>,
    b: &Option<Arc<ExtendedBlockStorage>>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || **a == **b,
        _ => false,
    }
}

/// One part of a chunk [`Chunk::merge`] takes from the changed copy.
enum Edit {
    Section(usize),
    Biome(usize),
    Height(usize),
    Precipitation(usize),
    SkylightColumn(usize),
    GapLighting,
    HeightMinimum,
    TerrainPopulated,
    LightPopulated,
    TileEntity((i32, i32, i32)),
}

/// The three-way merge of `after`'s changes from `before` into `here`:
/// `edit` gets every part `after` changed that `here` doesn't already
/// match; `ok` turns false where `here` changed that part too.
fn merge3(here: &Chunk, before: &Chunk, after: &Chunk, edit: &mut dyn FnMut(Edit), ok: &mut bool) {
    fn part<T: PartialEq + ?Sized>(
        here: &T,
        before: &T,
        after: &T,
        e: Edit,
        edit: &mut dyn FnMut(Edit),
        ok: &mut bool,
    ) {
        if after == before || here == after {
            return;
        }
        if here == before {
            edit(e);
        } else {
            *ok = false;
        }
    }
    for i in 0..SECTIONS {
        let (h, b, a) = (&here.sections[i], &before.sections[i], &after.sections[i]);
        if same_section(a, b) || same_section(h, a) {
            continue;
        }
        if same_section(h, b) {
            edit(Edit::Section(i));
        } else {
            *ok = false;
        }
    }
    for i in 0..256 {
        part(
            &here.biomes[i],
            &before.biomes[i],
            &after.biomes[i],
            Edit::Biome(i),
            edit,
            ok,
        );
        part(
            &here.height_map[i],
            &before.height_map[i],
            &after.height_map[i],
            Edit::Height(i),
            edit,
            ok,
        );
        part(
            &here.precipitation_height_map[i],
            &before.precipitation_height_map[i],
            &after.precipitation_height_map[i],
            Edit::Precipitation(i),
            edit,
            ok,
        );
        part(
            &here.update_skylight_columns[i],
            &before.update_skylight_columns[i],
            &after.update_skylight_columns[i],
            Edit::SkylightColumn(i),
            edit,
            ok,
        );
    }
    part(
        &here.is_gap_lighting_updated,
        &before.is_gap_lighting_updated,
        &after.is_gap_lighting_updated,
        Edit::GapLighting,
        edit,
        ok,
    );
    part(
        &here.height_map_minimum,
        &before.height_map_minimum,
        &after.height_map_minimum,
        Edit::HeightMinimum,
        edit,
        ok,
    );
    part(
        &here.is_terrain_populated,
        &before.is_terrain_populated,
        &after.is_terrain_populated,
        Edit::TerrainPopulated,
        edit,
        ok,
    );
    part(
        &here.is_light_populated,
        &before.is_light_populated,
        &after.is_light_populated,
        Edit::LightPopulated,
        edit,
        ok,
    );
    let keys: std::collections::BTreeSet<(i32, i32, i32)> = before
        .tile_entities
        .keys()
        .chain(after.tile_entities.keys())
        .copied()
        .collect();
    for k in keys {
        part(
            &here.tile_entities.get(&k),
            &before.tile_entities.get(&k),
            &after.tile_entities.get(&k),
            Edit::TileEntity(k),
            edit,
            ok,
        );
    }
}

#[inline]
fn col(x: usize, z: usize) -> usize {
    (z << 4) | x
}

impl Chunk {
    /// `Chunk(World, int, int)`. `has_sky` is `!world.provider.hasNoSky`.
    pub fn new(x: i32, z: i32, has_sky: bool) -> Self {
        Self {
            x,
            z,
            has_sky,
            sections: Default::default(),
            biomes: [0xFF; 256],
            height_map: [0; 256],
            precipitation_height_map: [-999; 256],
            update_skylight_columns: [false; 256],
            is_gap_lighting_updated: false,
            height_map_minimum: 0,
            is_terrain_populated: false,
            is_light_populated: false,
            is_modified: false,
            has_entities: false,
            is_chunk_loaded: false,
            last_save_time: 0,
            inhabited_time: 0,
            entities: Vec::new(),
            tile_entities: BTreeMap::new(),
            tile_ticks: Vec::new(),
            events: Vec::new(),
        }
    }

    /// A copy of the blocks, light, height maps and biomes, without the
    /// entities, tile entities, scheduled ticks and pending events: what a
    /// chunk renderer reads, for meshing on another thread.
    pub fn clone_terrain(&self) -> Self {
        Self {
            x: self.x,
            z: self.z,
            has_sky: self.has_sky,
            sections: self.sections.clone(),
            biomes: self.biomes,
            height_map: self.height_map,
            precipitation_height_map: self.precipitation_height_map,
            update_skylight_columns: self.update_skylight_columns,
            is_gap_lighting_updated: self.is_gap_lighting_updated,
            height_map_minimum: self.height_map_minimum,
            is_terrain_populated: self.is_terrain_populated,
            is_light_populated: self.is_light_populated,
            is_modified: self.is_modified,
            has_entities: self.has_entities,
            is_chunk_loaded: self.is_chunk_loaded,
            last_save_time: self.last_save_time,
            inhabited_time: self.inhabited_time,
            entities: Vec::new(),
            tile_entities: BTreeMap::new(),
            tile_ticks: Vec::new(),
            events: Vec::new(),
        }
    }

    /// [`Chunk::clone_terrain`] with the tile entities: what population
    /// reads and writes.
    pub fn clone_blocks(&self) -> Self {
        let mut c = self.clone_terrain();
        c.tile_entities = self.tile_entities.clone();
        c
    }

    /// Whether the blocks, light, column data, tile entities or population
    /// flags differ from `other`'s (what [`Chunk::merge`] brings in).
    pub fn blocks_differ(&self, other: &Chunk) -> bool {
        (0..SECTIONS).any(|i| !same_section(&self.sections[i], &other.sections[i]))
            || self.biomes != other.biomes
            || self.height_map != other.height_map
            || self.precipitation_height_map != other.precipitation_height_map
            || self.update_skylight_columns != other.update_skylight_columns
            || self.is_gap_lighting_updated != other.is_gap_lighting_updated
            || self.height_map_minimum != other.height_map_minimum
            || self.is_terrain_populated != other.is_terrain_populated
            || self.is_light_populated != other.is_light_populated
            || self.tile_entities != other.tile_entities
    }

    /// Whether [`Chunk::merge`] can bring in what `after` changed from
    /// `before`: every section, column entry, tile entity and flag it
    /// changed is unchanged here since `before`, or already as in `after`.
    pub fn can_merge(&self, before: &Chunk, after: &Chunk) -> bool {
        let mut ok = true;
        merge3(self, before, after, &mut |_| {}, &mut ok);
        ok
    }

    /// Bring in what `after` changed from `before` — a copy of this chunk
    /// changed elsewhere, such as population run on a snapshot while this
    /// chunk stayed in the world. All or nothing: false, and no change,
    /// where [`Chunk::can_merge`] is false.
    pub fn merge(&mut self, before: &Chunk, after: &Chunk) -> bool {
        if !self.can_merge(before, after) {
            return false;
        }
        let mut edits: Vec<Edit> = Vec::new();
        let mut ok = true;
        merge3(self, before, after, &mut |e| edits.push(e), &mut ok);
        let changed = !edits.is_empty();
        for e in edits {
            match e {
                Edit::Section(i) => self.sections[i] = after.sections[i].clone(),
                Edit::Biome(i) => self.biomes[i] = after.biomes[i],
                Edit::Height(i) => self.height_map[i] = after.height_map[i],
                Edit::Precipitation(i) => {
                    self.precipitation_height_map[i] = after.precipitation_height_map[i]
                }
                Edit::SkylightColumn(i) => {
                    self.update_skylight_columns[i] = after.update_skylight_columns[i]
                }
                Edit::GapLighting => self.is_gap_lighting_updated = after.is_gap_lighting_updated,
                Edit::HeightMinimum => self.height_map_minimum = after.height_map_minimum,
                Edit::TerrainPopulated => self.is_terrain_populated = after.is_terrain_populated,
                Edit::LightPopulated => self.is_light_populated = after.is_light_populated,
                Edit::TileEntity(pos) => match after.tile_entities.get(&pos) {
                    Some(t) => {
                        self.tile_entities.insert(pos, t.clone());
                    }
                    None => {
                        self.tile_entities.remove(&pos);
                    }
                },
            }
        }
        if changed {
            self.is_modified = true;
        }
        true
    }

    /// `Chunk(World, Block[], byte[], int, int)` — build from a generator's
    /// flat `[x][z][y]` id/metadata arrays (`index = x * h * 16 | z * h | y`).
    pub fn from_generated<P: BlockProperties>(
        x: i32,
        z: i32,
        has_sky: bool,
        ids: &[u32],
        meta: Option<&[u8]>,
        props: &P,
    ) -> Self {
        let mut c = Self::new(x, z, has_sky);
        let height = ids.len() / 256;
        for bx in 0..16 {
            for bz in 0..16 {
                for by in 0..height {
                    let i = (bx * height * 16) | (bz * height) | by;
                    let id = ids[i];
                    if !props.is_air(id) {
                        let s = by >> 4;
                        let sec = Arc::make_mut(c.sections[s].get_or_insert_with(|| {
                            Arc::new(ExtendedBlockStorage::new((s << 4) as i32, has_sky))
                        }));
                        sec.set_block_id(bx, by & 15, bz, id, props);
                        if let Some(m) = meta {
                            sec.set_metadata(bx, by & 15, bz, m[i]);
                        }
                    }
                }
            }
        }
        c
    }

    pub fn has_sky(&self) -> bool {
        self.has_sky
    }

    /// `isAtLocation`
    pub fn is_at_location(&self, x: i32, z: i32) -> bool {
        self.x == x && self.z == z
    }

    /// `getHeightValue`
    pub fn height_value(&self, x: usize, z: usize) -> i32 {
        self.height_map[col(x, z)]
    }

    /// `getTopFilledSegment`
    pub fn top_filled_segment(&self) -> i32 {
        self.sections
            .iter()
            .rev()
            .flatten()
            .map(|s| s.y_location())
            .next()
            .unwrap_or(0)
    }

    pub fn sections(&self) -> &[Option<Arc<ExtendedBlockStorage>>; SECTIONS] {
        &self.sections
    }

    pub fn section(&self, index: usize) -> Option<&ExtendedBlockStorage> {
        self.sections.get(index)?.as_deref()
    }

    pub fn section_mut(&mut self, index: usize) -> Option<&mut ExtendedBlockStorage> {
        self.sections.get_mut(index)?.as_mut().map(Arc::make_mut)
    }

    /// `setStorageArrays` for one slot.
    pub fn set_section(
        &mut self,
        index: usize,
        section: Option<ExtendedBlockStorage>,
    ) -> WorldResult<()> {
        if index >= SECTIONS {
            return Err(WorldError::BadSectionIndex(index as i32));
        }
        self.sections[index] = section.map(Arc::new);
        Ok(())
    }

    /// `getBiomeArray`
    pub fn biomes(&self) -> &[u8; 256] {
        &self.biomes
    }

    /// `setBiomeArray`
    pub fn set_biomes(&mut self, biomes: [u8; 256]) {
        self.biomes = biomes;
    }

    /// Raw biome id at a column; `255` if not computed. Vanilla's
    /// `getBiomeGenForWorldCoords` fills 255 from the world's biome
    /// generator — that lives with the generator, see `set_biome`.
    pub fn biome(&self, x: usize, z: usize) -> u8 {
        self.biomes[col(x, z)]
    }

    pub fn set_biome(&mut self, x: usize, z: usize, id: u8) {
        self.biomes[col(x, z)] = id;
    }

    /// `func_150810_a` — the block id at chunk-local coordinates. Positions
    /// outside `0..256` vertically are air.
    pub fn block(&self, x: usize, y: i32, z: usize) -> u32 {
        if !(0..256).contains(&y) {
            return 0;
        }
        match &self.sections[(y >> 4) as usize] {
            Some(s) => s.get_block_id(x, (y & 15) as usize, z),
            None => 0,
        }
    }

    /// `getBlockMetadata`
    pub fn metadata(&self, x: usize, y: i32, z: usize) -> u8 {
        if !(0..256).contains(&y) {
            return 0;
        }
        match &self.sections[(y >> 4) as usize] {
            Some(s) => s.get_metadata(x, (y & 15) as usize, z),
            None => 0,
        }
    }

    /// `func_150808_b` — light opacity of the block at a position.
    pub fn light_opacity<P: BlockProperties>(&self, x: usize, y: i32, z: usize, props: &P) -> i32 {
        props.light_opacity(self.block(x, y, z)) as i32
    }

    /// `generateHeightMap`
    pub fn generate_height_map<P: BlockProperties>(&mut self, props: &P) {
        let top = self.top_filled_segment();
        self.height_map_minimum = i32::MAX;
        for x in 0..16 {
            for z in 0..16 {
                self.precipitation_height_map[x + (z << 4)] = -999;
                let mut y = top + 16 - 1;
                while y > 0 {
                    if props.light_opacity(self.block(x, y - 1, z)) == 0 {
                        y -= 1;
                        continue;
                    }
                    self.height_map[col(x, z)] = y;
                    if y < self.height_map_minimum {
                        self.height_map_minimum = y;
                    }
                    break;
                }
            }
        }
        self.is_modified = true;
    }

    /// `generateSkylightMap`
    pub fn generate_skylight_map<P: BlockProperties>(&mut self, props: &P) {
        let top = self.top_filled_segment();
        self.height_map_minimum = i32::MAX;
        for x in 0..16 {
            for z in 0..16 {
                self.precipitation_height_map[x + (z << 4)] = -999;
                let mut y = top + 16 - 1;
                while y > 0 {
                    if self.light_opacity(x, y - 1, z, props) == 0 {
                        y -= 1;
                        continue;
                    }
                    self.height_map[col(x, z)] = y;
                    if y < self.height_map_minimum {
                        self.height_map_minimum = y;
                    }
                    break;
                }

                if self.has_sky {
                    let mut light = 15;
                    let mut by = top + 16 - 1;
                    loop {
                        let mut opacity = self.light_opacity(x, by, z, props);
                        if opacity == 0 && light != 15 {
                            opacity = 1;
                        }
                        light -= opacity;
                        if light > 0
                            && let Some(s) = self.sections[(by >> 4) as usize]
                                .as_mut()
                                .map(Arc::make_mut)
                        {
                            s.set_sky_light(x, (by & 15) as usize, z, light as u8);
                            // World.func_147479_m: render update. The
                            // owner remeshes the whole chunk after a
                            // skylight regeneration, so it is not
                            // recorded per block.
                        }
                        by -= 1;
                        if !(by > 0 && light > 0) {
                            break;
                        }
                    }
                }
            }
        }
        self.is_modified = true;
    }

    /// `propagateSkylightOcclusion`
    fn propagate_skylight_occlusion(&mut self, x: usize, z: usize) {
        self.update_skylight_columns[x + z * 16] = true;
        self.is_gap_lighting_updated = true;
    }

    /// Whether `recheckGaps` has columns to process.
    pub fn is_gap_lighting_updated(&self) -> bool {
        self.is_gap_lighting_updated
    }

    /// The first half of `recheckGaps`: take the columns that need their
    /// skylight neighbours rechecked (chunk-local `(x, z)`). The world then
    /// performs the neighbour comparison, which needs other chunks.
    pub fn take_gap_columns(&mut self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for x in 0..16 {
            for z in 0..16 {
                if std::mem::take(&mut self.update_skylight_columns[x + z * 16]) {
                    out.push((x, z));
                }
            }
        }
        self.is_gap_lighting_updated = false;
        out
    }

    fn world_x(&self, x: usize) -> i32 {
        self.x * 16 + x as i32
    }

    fn world_z(&self, z: usize) -> i32 {
        self.z * 16 + z as i32
    }

    /// `updateSkylightNeighborHeight`, recorded for the world.
    fn update_skylight_neighbor_height(&mut self, x: i32, z: i32, y_min: i32, y_max: i32) {
        if y_max > y_min {
            self.events
                .push(ChunkEvent::SkylightColumn { x, z, y_min, y_max });
            self.is_modified = true;
        }
    }

    /// `relightBlock`
    fn relight_block<P: BlockProperties>(&mut self, x: usize, y: i32, z: usize, props: &P) {
        let old = self.height_map[col(x, z)] & 255;
        let mut new = old.max(y);
        while new > 0 && self.light_opacity(x, new - 1, z, props) == 0 {
            new -= 1;
        }
        if new == old {
            return;
        }

        let (wx, wz) = (self.world_x(x), self.world_z(z));
        self.events.push(ChunkEvent::MarkBlocksDirtyVertical {
            x: wx,
            z: wz,
            y1: new,
            y2: old,
        });
        self.height_map[col(x, z)] = new;

        if self.has_sky {
            if new < old {
                for by in new..old {
                    if let Some(s) = self.sections[(by >> 4) as usize]
                        .as_mut()
                        .map(Arc::make_mut)
                    {
                        s.set_sky_light(x, (by & 15) as usize, z, 15);
                    }
                }
            } else {
                for by in old..new {
                    if let Some(s) = self.sections[(by >> 4) as usize]
                        .as_mut()
                        .map(Arc::make_mut)
                    {
                        s.set_sky_light(x, (by & 15) as usize, z, 0);
                    }
                }
            }

            let mut light = 15;
            let mut by = new;
            while by > 0 && light > 0 {
                by -= 1;
                let mut opacity = self.light_opacity(x, by, z, props);
                if opacity == 0 {
                    opacity = 1;
                }
                light = (light - opacity).max(0);
                if let Some(s) = self.sections[(by >> 4) as usize]
                    .as_mut()
                    .map(Arc::make_mut)
                {
                    s.set_sky_light(x, (by & 15) as usize, z, light as u8);
                }
            }
        }

        let h = self.height_map[col(x, z)];
        let (lo, hi) = if h < old { (h, old) } else { (old, h) };
        if h < self.height_map_minimum {
            self.height_map_minimum = h;
        }

        if self.has_sky {
            self.update_skylight_neighbor_height(wx - 1, wz, lo, hi);
            self.update_skylight_neighbor_height(wx + 1, wz, lo, hi);
            self.update_skylight_neighbor_height(wx, wz - 1, lo, hi);
            self.update_skylight_neighbor_height(wx, wz + 1, lo, hi);
            self.update_skylight_neighbor_height(wx, wz, lo, hi);
        }
        self.is_modified = true;
    }

    /// `func_150807_a` — set block and metadata. Returns whether anything
    /// changed.
    ///
    /// The server-only callbacks (`onBlockPreDestroy`, `breakBlock`,
    /// `onBlockAdded`) belong to block behaviour and are invoked by the
    /// world after this returns `true`.
    pub fn set_block<P: BlockProperties>(
        &mut self,
        x: usize,
        y: i32,
        z: usize,
        id: u32,
        meta: u8,
        props: &P,
    ) -> bool {
        if !(0..256).contains(&y) {
            return false;
        }
        let ci = col(x, z);
        if y >= self.precipitation_height_map[ci] - 1 {
            self.precipitation_height_map[ci] = -999;
        }

        let height = self.height_map[ci];
        let old_id = self.block(x, y, z);
        let old_meta = self.metadata(x, y, z);
        if old_id == id && old_meta == meta {
            return false;
        }

        let s = (y >> 4) as usize;
        let mut created_above_height = false;
        if self.sections[s].is_none() {
            if props.is_air(id) {
                return false;
            }
            self.sections[s] = Some(Arc::new(ExtendedBlockStorage::new(
                (s << 4) as i32,
                self.has_sky,
            )));
            created_above_height = y >= height;
        }

        let sec = Arc::make_mut(self.sections[s].as_mut().expect("section exists"));
        sec.set_block_id(x, (y & 15) as usize, z, id, props);

        if props.has_tile_entity(old_id) && old_id != id {
            let pos = (self.world_x(x), y, self.world_z(z));
            if self.tile_entities.remove(&pos).is_some() {
                self.events.push(ChunkEvent::TileEntityRemoved {
                    x: pos.0,
                    y: pos.1,
                    z: pos.2,
                });
            }
        }

        let sec = Arc::make_mut(self.sections[s].as_mut().expect("section exists"));
        sec.set_metadata(x, (y & 15) as usize, z, meta);

        if created_above_height {
            self.generate_skylight_map(props);
        } else {
            let new_op = props.light_opacity(id) as i32;
            let old_op = props.light_opacity(old_id) as i32;
            if new_op > 0 {
                if y >= height {
                    self.relight_block(x, y + 1, z, props);
                }
            } else if y == height - 1 {
                self.relight_block(x, y, z, props);
            }

            if new_op != old_op
                && (new_op < old_op
                    || self.saved_light_value(LightType::Sky, x, y, z) > 0
                    || self.saved_light_value(LightType::Block, x, y, z) > 0)
            {
                self.propagate_skylight_occlusion(x, z);
            }
        }

        self.is_modified = true;
        true
    }

    /// `setBlockMetadata`
    pub fn set_metadata(&mut self, x: usize, y: i32, z: usize, meta: u8) -> bool {
        if !(0..256).contains(&y) {
            return false;
        }
        let Some(slot) = &mut self.sections[(y >> 4) as usize] else {
            return false;
        };
        if slot.get_metadata(x, (y & 15) as usize, z) == meta {
            return false;
        }
        self.is_modified = true;
        Arc::make_mut(slot).set_metadata(x, (y & 15) as usize, z, meta);
        true
    }

    /// `canBlockSeeTheSky`
    pub fn can_block_see_the_sky(&self, x: usize, y: i32, z: usize) -> bool {
        y >= self.height_map[col(x, z)]
    }

    /// `getSavedLightValue`
    pub fn saved_light_value(&self, ty: LightType, x: usize, y: i32, z: usize) -> u8 {
        let sec = if (0..256).contains(&y) {
            self.sections[(y >> 4) as usize].as_deref()
        } else {
            None
        };
        match sec {
            None => {
                if self.can_block_see_the_sky(x, y, z) {
                    ty.default_value()
                } else {
                    0
                }
            }
            Some(s) => match ty {
                LightType::Sky => {
                    if self.has_sky {
                        s.get_sky_light(x, (y & 15) as usize, z).unwrap_or(0)
                    } else {
                        0
                    }
                }
                LightType::Block => s.get_block_light(x, (y & 15) as usize, z),
            },
        }
    }

    /// `setLightValue`
    pub fn set_light_value<P: BlockProperties>(
        &mut self,
        ty: LightType,
        x: usize,
        y: i32,
        z: usize,
        value: u8,
        props: &P,
    ) {
        if !(0..256).contains(&y) {
            return;
        }
        let s = (y >> 4) as usize;
        if self.sections[s].is_none() {
            self.sections[s] = Some(Arc::new(ExtendedBlockStorage::new(
                (s << 4) as i32,
                self.has_sky,
            )));
            self.generate_skylight_map(props);
        }
        self.is_modified = true;
        let has_sky = self.has_sky;
        let slot = self.sections[s].as_mut().expect("section exists");
        let ly = (y & 15) as usize;
        // Writing the value already stored changes nothing; don't copy a
        // shared section for it.
        let unchanged = match ty {
            LightType::Sky => !has_sky || slot.get_sky_light(x, ly, z).is_none_or(|v| v == value),
            LightType::Block => slot.get_block_light(x, ly, z) == value,
        };
        if unchanged {
            return;
        }
        let sec = Arc::make_mut(slot);
        match ty {
            LightType::Sky => sec.set_sky_light(x, ly, z, value),
            LightType::Block => sec.set_block_light(x, ly, z, value),
        }
    }

    /// `getBlockLightValue` — combined light, with `skylight_subtracted`
    /// (the world's day/night darkening) applied to the sky component.
    pub fn block_light_value(&self, x: usize, y: i32, z: usize, skylight_subtracted: i32) -> i32 {
        let sec = if (0..256).contains(&y) {
            self.sections[(y >> 4) as usize].as_deref()
        } else {
            None
        };
        match sec {
            None => {
                let d = LightType::Sky.default_value() as i32;
                if self.has_sky && skylight_subtracted < d {
                    d - skylight_subtracted
                } else {
                    0
                }
            }
            Some(s) => {
                let sky = if self.has_sky {
                    s.get_sky_light(x, (y & 15) as usize, z).unwrap_or(0) as i32
                } else {
                    0
                };
                let sky = sky - skylight_subtracted;
                let block = s.get_block_light(x, (y & 15) as usize, z) as i32;
                block.max(sky)
            }
        }
    }

    /// `getPrecipitationHeight`
    pub fn precipitation_height<P: BlockProperties>(
        &mut self,
        x: usize,
        z: usize,
        props: &P,
    ) -> i32 {
        let i = x | (z << 4);
        let mut h = self.precipitation_height_map[i];
        if h == -999 {
            let mut y = self.top_filled_segment() + 15;
            h = -1;
            while y > 0 && h == -1 {
                if props.stops_precipitation(self.block(x, y, z)) {
                    h = y + 1;
                } else {
                    y -= 1;
                }
            }
            self.precipitation_height_map[i] = h;
        }
        h
    }

    /// `getAreLevelsEmpty`
    pub fn are_levels_empty(&self, y1: i32, y2: i32) -> bool {
        let y1 = y1.max(0);
        let y2 = y2.min(255);
        let mut y = y1;
        while y <= y2 {
            if let Some(s) = &self.sections[(y >> 4) as usize]
                && !s.is_empty()
            {
                return false;
            }
            y += 16;
        }
        true
    }

    /// `needsSaving`
    pub fn needs_saving(&self, all: bool, total_world_time: i64) -> bool {
        if all {
            if self.has_entities && total_world_time != self.last_save_time {
                return true;
            }
        } else if self.has_entities && total_world_time >= self.last_save_time + 600 {
            return true;
        }
        self.is_modified
    }

    /// `fillChunk` — apply an `S21PacketChunkData` / `S26PacketMapChunkBulk`
    /// payload. `primary` is the section bitmask, `add` the MSB bitmask and
    /// `full` the "ground-up continuous" flag (biomes follow, missing
    /// sections are cleared).
    ///
    /// Vanilla trusts the payload length; a short payload throws inside
    /// `System.arraycopy`. Here it is an error and the chunk is left in a
    /// partially-updated state exactly as vanilla's exception would.
    pub fn fill_chunk<P: BlockProperties>(
        &mut self,
        data: &[u8],
        primary: u16,
        add: u16,
        full: bool,
        props: &P,
    ) -> WorldResult<()> {
        let mut pos = 0usize;
        let mut take = |n: usize| -> WorldResult<&[u8]> {
            let end = pos + n;
            if end > data.len() {
                return Err(WorldError::InvalidArrayLength {
                    field: "chunk payload",
                    expected: end,
                    found: data.len(),
                });
            }
            let s = &data[pos..end];
            pos = end;
            Ok(s)
        };
        let has_sky = self.has_sky;
        let half = SECTION_VOLUME / 2;

        for i in 0..SECTIONS {
            if primary & (1 << i) != 0 {
                let sec = Arc::make_mut(self.sections[i].get_or_insert_with(|| {
                    Arc::new(ExtendedBlockStorage::new((i << 4) as i32, has_sky))
                }));
                sec.block_lsb_mut().copy_from_slice(take(SECTION_VOLUME)?);
            } else if full {
                self.sections[i] = None;
            }
        }
        for i in 0..SECTIONS {
            if primary & (1 << i) != 0
                && let Some(sec) = self.sections[i].as_mut().map(Arc::make_mut)
            {
                *sec.metadata_mut() = NibbleArray::from_bytes(take(half)?.to_vec(), 4);
            }
        }
        for i in 0..SECTIONS {
            if primary & (1 << i) != 0
                && let Some(sec) = self.sections[i].as_mut().map(Arc::make_mut)
            {
                *sec.block_light_mut() = NibbleArray::from_bytes(take(half)?.to_vec(), 4);
            }
        }
        if has_sky {
            for i in 0..SECTIONS {
                if primary & (1 << i) != 0
                    && let Some(sec) = self.sections[i].as_mut().map(Arc::make_mut)
                {
                    let bytes = take(half)?.to_vec();
                    if let Some(sky) = sec.sky_light_mut() {
                        *sky = NibbleArray::from_bytes(bytes, 4);
                    }
                }
            }
        }
        for i in 0..SECTIONS {
            if add & (1 << i) != 0 {
                match self.sections[i].as_mut().map(Arc::make_mut) {
                    None => {
                        take(half)?;
                    }
                    Some(sec) => {
                        let bytes = take(half)?.to_vec();
                        *sec.create_block_msb_array() = NibbleArray::from_bytes(bytes, 4);
                    }
                }
            } else if full && let Some(sec) = self.sections[i].as_mut().map(Arc::make_mut) {
                sec.clear_msb_array();
            }
        }
        if full {
            self.biomes.copy_from_slice(take(256)?);
        }

        for i in 0..SECTIONS {
            if primary & (1 << i) != 0
                && let Some(sec) = self.sections[i].as_mut().map(Arc::make_mut)
            {
                sec.remove_invalid_blocks(props);
            }
        }

        self.is_light_populated = true;
        self.is_terrain_populated = true;
        self.generate_height_map(props);
        Ok(())
    }

    /// The events vanilla would have sent to `World`, in call order.
    pub fn drain_events(&mut self) -> Vec<ChunkEvent> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::section::DefaultBlockProperties;

    /// Air, stone (1), glass (20, opacity 0), water (9, opacity 3),
    /// chest (54, tile entity).
    struct Props;
    impl BlockProperties for Props {
        fn is_air(&self, id: u32) -> bool {
            id == 0
        }
        fn ticks_randomly(&self, _: u32) -> bool {
            false
        }
        fn light_opacity(&self, id: u32) -> u8 {
            match id {
                0 | 20 => 0,
                9 => 3,
                54 => 0,
                _ => 255,
            }
        }
        fn has_tile_entity(&self, id: u32) -> bool {
            id == 54
        }
    }

    #[test]
    fn new_chunk_defaults() {
        let c = Chunk::new(3, -4, true);
        assert!(c.is_at_location(3, -4));
        assert_eq!(c.biome(0, 0), 255);
        assert_eq!(c.block(0, 0, 0), 0);
        assert_eq!(c.top_filled_segment(), 0);
        assert!(c.are_levels_empty(0, 255));
    }

    #[test]
    fn set_block_creates_sections_and_reads_back() {
        let mut c = Chunk::new(0, 0, true);
        assert!(c.set_block(1, 70, 2, 1, 0, &Props));
        assert_eq!(c.block(1, 70, 2), 1);
        assert!(c.section(4).is_some());
        assert_eq!(c.top_filled_segment(), 64);
        // Same block again — no change.
        assert!(!c.set_block(1, 70, 2, 1, 0, &Props));
        // Air into an empty section does nothing.
        assert!(!c.set_block(0, 200, 0, 0, 0, &Props));
        assert!(c.section(12).is_none());
        // Out of range.
        assert!(!c.set_block(0, 256, 0, 1, 0, &Props));
        assert_eq!(c.block(0, -1, 0), 0);
    }

    #[test]
    fn metadata_is_stored() {
        let mut c = Chunk::new(0, 0, true);
        c.set_block(0, 5, 0, 35, 14, &Props);
        assert_eq!(c.metadata(0, 5, 0), 14);
        assert!(c.set_metadata(0, 5, 0, 3));
        assert!(!c.set_metadata(0, 5, 0, 3));
        assert_eq!(c.metadata(0, 5, 0), 3);
        assert!(!c.set_metadata(0, 100, 0, 3), "no section");
    }

    fn ground(c: &mut Chunk, h: i32) {
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..h {
                    c.set_block(x, y, z, 1, 0, &Props);
                }
            }
        }
    }

    #[test]
    fn height_map_and_skylight() {
        let mut c = Chunk::new(0, 0, true);
        ground(&mut c, 10);
        c.generate_skylight_map(&Props);
        assert_eq!(c.height_value(0, 0), 10);
        assert_eq!(c.height_map_minimum, 10);
        assert_eq!(c.saved_light_value(LightType::Sky, 0, 10, 0), 15);
        assert_eq!(c.saved_light_value(LightType::Sky, 0, 9, 0), 0);
        assert!(c.can_block_see_the_sky(0, 10, 0));
        assert!(!c.can_block_see_the_sky(0, 9, 0));
    }

    #[test]
    fn transparent_blocks_attenuate_skylight_by_one() {
        let mut c = Chunk::new(0, 0, true);
        ground(&mut c, 4);
        // Column of water at x=0,z=0 from y=4..8 (opacity 3).
        for y in 4..8 {
            c.set_block(0, y, 0, 9, 0, &Props);
        }
        c.generate_skylight_map(&Props);
        assert_eq!(c.height_value(0, 0), 8);
        // 15 above, then −3 per water block.
        assert_eq!(c.saved_light_value(LightType::Sky, 0, 8, 0), 15);
        assert_eq!(c.saved_light_value(LightType::Sky, 0, 7, 0), 12);
        assert_eq!(c.saved_light_value(LightType::Sky, 0, 4, 0), 3);
        // Air below the top attenuates by 1 once light < 15.
        let mut d = Chunk::new(0, 0, true);
        d.set_block(0, 1, 0, 20, 0, &Props); // glass, opacity 0
        d.set_block(0, 10, 0, 9, 0, &Props);
        d.generate_skylight_map(&Props);
        assert_eq!(d.saved_light_value(LightType::Sky, 0, 9, 0), 11);
        assert_eq!(d.saved_light_value(LightType::Sky, 0, 8, 0), 10);
    }

    #[test]
    fn placing_above_height_raises_it_and_emits_events() {
        let mut c = Chunk::new(2, 3, true);
        ground(&mut c, 10);
        c.generate_skylight_map(&Props);
        c.drain_events();
        c.set_block(5, 12, 6, 1, 0, &Props);
        assert_eq!(c.height_value(5, 6), 13);
        // Chunk-local relight darkens the newly covered column; the light that
        // leaks in sideways comes from the world processing `SkylightColumn`.
        assert_eq!(c.saved_light_value(LightType::Sky, 5, 11, 6), 0);
        let ev = c.drain_events();
        assert_eq!(
            ev[0],
            ChunkEvent::MarkBlocksDirtyVertical {
                x: 37,
                z: 54,
                y1: 13,
                y2: 10
            }
        );
        assert!(ev.contains(&ChunkEvent::SkylightColumn {
            x: 36,
            z: 54,
            y_min: 10,
            y_max: 13
        }));
        assert_eq!(ev.len(), 6);
    }

    #[test]
    fn removing_the_top_block_lowers_height() {
        let mut c = Chunk::new(0, 0, true);
        ground(&mut c, 10);
        c.generate_skylight_map(&Props);
        c.set_block(0, 9, 0, 0, 0, &Props);
        assert_eq!(c.height_value(0, 0), 9);
        assert_eq!(c.saved_light_value(LightType::Sky, 0, 9, 0), 15);
    }

    #[test]
    fn opacity_change_flags_gap_column() {
        let mut c = Chunk::new(0, 0, true);
        ground(&mut c, 10);
        c.generate_skylight_map(&Props);
        // Remove a buried block: opacity decreases.
        c.set_block(3, 2, 4, 0, 0, &Props);
        assert!(c.is_gap_lighting_updated());
        assert_eq!(c.take_gap_columns(), vec![(3, 4)]);
        assert!(!c.is_gap_lighting_updated());
    }

    #[test]
    fn replacing_tile_entity_block_drops_its_data() {
        let mut c = Chunk::new(1, 0, true);
        c.set_block(0, 5, 0, 54, 0, &Props);
        c.tile_entities.insert((16, 5, 0), NbtCompound::new());
        c.set_block(0, 5, 0, 1, 0, &Props);
        assert!(c.tile_entities.is_empty());
        assert!(
            c.drain_events()
                .contains(&ChunkEvent::TileEntityRemoved { x: 16, y: 5, z: 0 })
        );
    }

    #[test]
    fn block_light_value_combines_sky_and_block() {
        let mut c = Chunk::new(0, 0, true);
        c.set_block(0, 0, 0, 1, 0, &Props);
        c.set_light_value(LightType::Sky, 0, 3, 0, 12, &Props);
        c.set_light_value(LightType::Block, 0, 3, 0, 7, &Props);
        assert_eq!(c.block_light_value(0, 3, 0, 0), 12);
        assert_eq!(c.block_light_value(0, 3, 0, 8), 7);
        // Empty section: sky default minus subtraction.
        assert_eq!(c.block_light_value(0, 100, 0, 4), 11);
        let nether = Chunk::new(0, 0, false);
        assert_eq!(nether.block_light_value(0, 100, 0, 0), 0);
    }

    #[test]
    fn copies_share_sections_until_written() {
        let mut c = Chunk::new(0, 0, true);
        ground(&mut c, 7);
        let copy = c.clone_blocks();
        assert!(Arc::ptr_eq(
            c.sections()[0].as_ref().unwrap(),
            copy.sections()[0].as_ref().unwrap()
        ));
        c.set_block(1, 2, 3, 20, 0, &Props);
        assert_eq!(copy.block(1, 2, 3), 1, "the copy keeps its blocks");
        assert_eq!(c.block(1, 2, 3), 20);
        assert!(!Arc::ptr_eq(
            c.sections()[0].as_ref().unwrap(),
            copy.sections()[0].as_ref().unwrap()
        ));
    }

    #[test]
    fn merge_brings_in_changes_made_to_a_copy() {
        let mut here = Chunk::new(0, 0, true);
        ground(&mut here, 20);
        let before = here.clone_blocks();
        let mut after = before.clone_blocks();
        after.set_block(4, 5, 4, 54, 0, &Props);
        after.tile_entities.insert((4, 5, 4), NbtCompound::new());
        after.is_terrain_populated = true;
        // Meanwhile the world changes a section the copy didn't.
        here.set_block(8, 18, 8, 20, 0, &Props);
        here.is_modified = false;

        assert!(here.can_merge(&before, &after));
        assert!(here.merge(&before, &after));
        assert_eq!(here.block(4, 5, 4), 54);
        assert_eq!(here.block(8, 18, 8), 20, "its own change stays");
        assert!(here.tile_entities.contains_key(&(4, 5, 4)));
        assert!(here.is_terrain_populated && here.is_modified);
        // The copy's section is taken over, not copied.
        assert!(Arc::ptr_eq(
            here.sections()[0].as_ref().unwrap(),
            after.sections()[0].as_ref().unwrap()
        ));
    }

    #[test]
    fn merge_refuses_a_section_changed_on_both_sides() {
        let mut here = Chunk::new(0, 0, true);
        ground(&mut here, 7);
        let before = here.clone_blocks();
        let mut after = before.clone_blocks();
        after.set_block(1, 2, 1, 20, 0, &Props);
        after.is_terrain_populated = true;
        here.set_block(8, 3, 8, 20, 0, &Props);
        let kept = here.clone_blocks();

        assert!(!here.can_merge(&before, &after));
        assert!(!here.merge(&before, &after));
        assert!(!here.blocks_differ(&kept), "nothing was merged");
        assert!(!here.is_terrain_populated);
    }

    #[test]
    fn precipitation_height() {
        let mut c = Chunk::new(0, 0, true);
        ground(&mut c, 7);
        assert_eq!(c.precipitation_height(0, 0, &Props), 7);
        c.set_block(0, 20, 0, 1, 0, &Props);
        assert_eq!(
            c.precipitation_height(0, 0, &Props),
            21,
            "cache invalidated by set_block"
        );
    }

    #[test]
    fn are_levels_empty_ranges() {
        let mut c = Chunk::new(0, 0, true);
        c.set_block(0, 40, 0, 1, 0, &Props);
        assert!(c.are_levels_empty(0, 31));
        assert!(!c.are_levels_empty(32, 47));
        assert!(c.are_levels_empty(48, 400));
    }

    /// Build an S21 payload the way `S21PacketChunkData.func_149269_a` does.
    fn payload(c: &Chunk, full: bool) -> (Vec<u8>, u16, u16) {
        let mut out = Vec::new();
        let mut primary = 0u16;
        let mut add = 0u16;
        for (i, s) in c.sections().iter().enumerate() {
            if let Some(s) = s
                && (!full || !s.is_empty())
            {
                primary |= 1 << i;
                if s.block_msb_array().is_some() {
                    add |= 1 << i;
                }
            }
        }
        let secs: Vec<_> = (0..16)
            .filter(|i| primary & (1 << i) != 0)
            .map(|i| c.section(i).unwrap())
            .collect();
        for s in &secs {
            out.extend_from_slice(s.block_lsb_array());
        }
        for s in &secs {
            out.extend_from_slice(s.metadata_array().as_bytes());
        }
        for s in &secs {
            out.extend_from_slice(s.block_light_array().as_bytes());
        }
        for s in &secs {
            out.extend_from_slice(s.sky_light_array().unwrap().as_bytes());
        }
        for i in 0..16 {
            if add & (1 << i) != 0 {
                out.extend_from_slice(c.section(i).unwrap().block_msb_array().unwrap().as_bytes());
            }
        }
        if full {
            out.extend_from_slice(c.biomes());
        }
        (out, primary, add)
    }

    #[test]
    fn fill_chunk_roundtrip() {
        let mut src = Chunk::new(0, 0, true);
        ground(&mut src, 20);
        src.set_block(4, 100, 4, 300, 5, &DefaultBlockProperties);
        src.set_biome(1, 1, 4);
        src.generate_skylight_map(&Props);
        let (data, primary, add) = payload(&src, true);
        assert_eq!(primary, 0b100_0011);
        assert_eq!(add, 0b100_0000);

        let mut dst = Chunk::new(0, 0, true);
        // Pre-existing data in a section the packet omits must be cleared.
        dst.set_block(0, 200, 0, 1, 0, &Props);
        dst.fill_chunk(&data, primary, add, true, &Props).unwrap();
        assert_eq!(dst.block(4, 100, 4), 300);
        assert_eq!(dst.metadata(4, 100, 4), 5);
        assert_eq!(dst.block(0, 19, 0), 1);
        assert_eq!(dst.block(0, 200, 0), 0);
        assert_eq!(dst.biome(1, 1), 4);
        assert_eq!(dst.height_value(0, 0), 20);
        assert_eq!(dst.saved_light_value(LightType::Sky, 0, 20, 0), 15);
        assert!(dst.is_terrain_populated && dst.is_light_populated);
        assert_eq!(dst.section(0).unwrap().block_ref_count(), 4096);
    }

    #[test]
    fn fill_chunk_rejects_short_payload() {
        let mut c = Chunk::new(0, 0, true);
        assert!(c.fill_chunk(&[0; 100], 1, 0, true, &Props).is_err());
    }

    #[test]
    fn from_generated_layout() {
        let mut ids = vec![0u32; 16 * 16 * 128];
        // index = x * 128 * 16 | z * 128 | y
        ids[(3 * 128 * 16) | (5 * 128) | 64] = 1;
        let c = Chunk::from_generated(0, 0, true, &ids, None, &Props);
        assert_eq!(c.block(3, 64, 5), 1);
        assert_eq!(c.block(5, 64, 3), 0);
    }

    #[test]
    fn needs_saving_rules() {
        let mut c = Chunk::new(0, 0, true);
        assert!(!c.needs_saving(false, 0));
        c.has_entities = true;
        c.last_save_time = 100;
        assert!(!c.needs_saving(false, 699));
        assert!(c.needs_saving(false, 700));
        assert!(c.needs_saving(true, 101));
        c.is_modified = true;
        assert!(c.needs_saving(false, 0));
    }
}
