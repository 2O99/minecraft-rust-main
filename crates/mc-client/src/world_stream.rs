//! Keeps the chunks around the player loaded: read from the save when it
//! has them, otherwise generated on worker threads (the integrated
//! server's `ChunkProviderServer.loadChunk` → `provideChunk`), and saved
//! back when they leave the view distance or the world is closed.
//!
//! Like `Chunk.populateChunk`, an overworld chunk is populated (trees,
//! ores, lakes, …) once it and its +x, +z and +x+z neighbours are loaded.

use crate::ticks::PendingTicks;
use crate::workers::Pool;
use crate::world_view::ClientWorld;
use mc_nbt::NbtCompound;
use mc_world::Chunk;
use mc_world::anvil::{AnvilChunkLoader, LoadedChunk};
use mc_world::block::VanillaBlocks;
use mc_world::r#gen::WorldGenerator;
use mc_world::r#gen::populate::{self, ChunkSource, GenWorld, PendingTick, PopulateState};
use rustc_hash::FxHashMap;
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Chunk loading and generation for one world.
pub struct ChunkStream {
    loader: AnvilChunkLoader,
    writable: bool,
    generator: Option<Arc<WorldGenerator>>,
    requests: Option<Sender<(i32, i32)>>,
    results: Receiver<Chunk>,
    workers: Vec<JoinHandle<()>>,
    /// Chunks sent to the workers and not back yet.
    in_flight: HashSet<(i32, i32)>,
    /// Chunks generated here that the save doesn't hold yet.
    unsaved: HashSet<(i32, i32)>,
    /// Stored chunks that couldn't be read (left absent, never generated
    /// over, so a damaged save isn't overwritten).
    failed: HashSet<(i32, i32)>,
    max_in_flight: usize,
    /// The biome objects' population state (vanilla keeps it static), as
    /// the last population left it.
    populate: PopulateState,
    /// Population's own thread, for an overworld generator.
    populator: Option<Pool<PopulateJob, PopulateDone>>,
    /// Chunks to populate once ready, in the order they came up.
    to_populate: VecDeque<(i32, i32)>,
    /// The population on that thread.
    populating: Option<Populating>,
    /// Times a chunk's population had to start over because the world
    /// changed under it.
    retries: FxHashMap<(i32, i32), u8>,
    /// Bumped by each population done on the calling thread: one on the
    /// population thread started from the state before it and is void.
    populate_epoch: u64,
}

/// The population on the population thread.
struct Populating {
    /// The loaded chunks it copied (kept loaded until it's back).
    square: Vec<(i32, i32)>,
}

/// How many chunks past a populated chunk and its +x/+z neighbours its
/// population is copied: features spill a few blocks past the 2×2, and the
/// liquid a spring pours (`scheduledUpdatesAreImmediate`) runs on down and
/// along cave floors, so the copies are the square `x − 2 ..= x + 3`,
/// `z − 2 ..= z + 3`. Reaching past it means doing it again on the game
/// thread.
const POPULATE_MARGIN: i32 = 2;

/// The chunks a population of `(x, z)` is run on.
fn population_square(x: i32, z: i32) -> impl Iterator<Item = (i32, i32)> {
    let m = POPULATE_MARGIN;
    (z - m..=z + 1 + m).flat_map(move |sz| (x - m..=x + 1 + m).map(move |sx| (sx, sz)))
}

/// `Chunk.populateChunk` for one chunk, run on copies of the chunks around
/// it ([`population_square`]).
struct PopulateJob {
    pos: (i32, i32),
    epoch: u64,
    seed: i64,
    state: PopulateState,
    /// The square's loaded chunks (their sections are shared until
    /// written).
    chunks: Vec<Chunk>,
    /// Square positions neither loaded nor saved: generated if reached.
    absent: Vec<(i32, i32)>,
    /// Square positions whose save couldn't be read: reaching one writes
    /// into a stand-in that is dropped, as on the calling thread.
    unreadable: Vec<(i32, i32)>,
}

struct PopulateDone {
    pos: (i32, i32),
    epoch: u64,
    /// The chunks population changed: as copied, and as it left them.
    changed: Vec<(Chunk, Chunk)>,
    /// Chunks generated on the way: as generated, and as population left
    /// them.
    generated: Vec<(Chunk, Chunk)>,
    ticks: Vec<PendingTick>,
    state: PopulateState,
    /// The first chunk it reached outside the square, or saved but not
    /// loaded: the calling thread does it again.
    escaped: Option<(i32, i32)>,
}

/// The copied square, on the population thread. Population reads mostly
/// within one chunk at a time, so the chunk handed out last is kept at hand
/// rather than looked up again.
struct SquareSource<'a> {
    chunks: Vec<Chunk>,
    index: FxHashMap<(i32, i32), usize>,
    last: Option<((i32, i32), usize)>,
    absent: &'a [(i32, i32)],
    unreadable: &'a [(i32, i32)],
    generator: &'a WorldGenerator,
    /// Chunks generated meanwhile, as generated.
    generated: Vec<Chunk>,
    escaped: Option<(i32, i32)>,
}

impl ChunkSource for SquareSource<'_> {
    fn chunk_mut(&mut self, cx: i32, cz: i32) -> &mut Chunk {
        let key = (cx, cz);
        if let Some((k, i)) = self.last
            && k == key
        {
            return &mut self.chunks[i];
        }
        let i = match self.index.get(&key) {
            Some(&i) => i,
            None => {
                let c = self.generator.chunk(cx, cz, &VanillaBlocks);
                if self.absent.contains(&key) {
                    self.generated.push(c.clone_blocks());
                } else if !self.unreadable.contains(&key) {
                    // Past the square, or in the save: the result is void,
                    // but population still needs a chunk to finish on.
                    self.escaped.get_or_insert(key);
                }
                self.chunks.push(c);
                self.index.insert(key, self.chunks.len() - 1);
                self.chunks.len() - 1
            }
        };
        self.last = Some((key, i));
        &mut self.chunks[i]
    }
}

/// `World.rand` for population's block callbacks.
fn world_rand(seed: i64, cx: i32, cz: i32) -> i64 {
    seed ^ ((cx as i64) << 32) ^ (cz as i64 & 0xffff_ffff)
}

/// The population thread's work.
fn populate_job(generator: &WorldGenerator, job: PopulateJob) -> PopulateDone {
    let before: Vec<Chunk> = job.chunks.iter().map(Chunk::clone_blocks).collect();
    let index = job
        .chunks
        .iter()
        .enumerate()
        .map(|(i, c)| ((c.x, c.z), i))
        .collect();
    let mut src = SquareSource {
        chunks: job.chunks,
        index,
        last: None,
        absent: &job.absent,
        unreadable: &job.unreadable,
        generator,
        generated: Vec::new(),
        escaped: None,
    };
    let mut state = job.state;
    let (cx, cz) = job.pos;
    // `func_150809_p` marks it before populating.
    src.chunk_mut(cx, cz).is_terrain_populated = true;
    let mut w = GenWorld::new(&mut src, world_rand(job.seed, cx, cz));
    populate::populate(&mut w, &mut state, job.seed, cx, cz);
    let ticks = w.take_pending();
    // The copies come first, in order, then the chunks generated.
    let mut slots: Vec<Option<Chunk>> = std::mem::take(&mut src.chunks)
        .into_iter()
        .map(Some)
        .collect();
    let changed = before
        .into_iter()
        .zip(slots.iter_mut())
        .filter_map(|(b, slot)| {
            let a = slot.take()?;
            a.blocks_differ(&b).then_some((b, a))
        })
        .collect();
    let generated = std::mem::take(&mut src.generated)
        .into_iter()
        .filter_map(|f| {
            let i = *src.index.get(&(f.x, f.z))?;
            Some((f, slots[i].take()?))
        })
        .collect();
    PopulateDone {
        pos: job.pos,
        epoch: job.epoch,
        changed,
        generated,
        ticks,
        state,
        escaped: src.escaped,
    }
}

/// Population's view of the loaded chunks on the calling thread: one it
/// reaches that isn't loaded is brought in as `provideChunk` →
/// `loadChunk` does, from the save if it's there, else generated.
struct PopulateSource<'a> {
    world: &'a mut ClientWorld,
    generator: &'a WorldGenerator,
    loader: &'a mut AnvilChunkLoader,
    failed: &'a mut HashSet<(i32, i32)>,
    /// Chunks brought in meanwhile: generated, and read from the save.
    generated: Vec<(i32, i32)>,
    read: Vec<(i32, i32)>,
    /// Stand-ins for chunks whose save can't be read, dropped afterwards
    /// so the save isn't overwritten.
    scratch: FxHashMap<(i32, i32), Chunk>,
}

impl ChunkSource for PopulateSource<'_> {
    fn chunk_mut(&mut self, cx: i32, cz: i32) -> &mut Chunk {
        let key = (cx, cz);
        if !self.scratch.is_empty() && self.scratch.contains_key(&key) {
            return self.scratch.get_mut(&key).expect("present");
        }
        if !self.world.contains(cx, cz) {
            let saved = if self.failed.contains(&key) {
                Err(())
            } else {
                match self.loader.load_chunk(cx, cz, &VanillaBlocks) {
                    Ok(Some(LoadedChunk::Loaded(c)))
                    | Ok(Some(LoadedChunk::Relocated { chunk: c, .. })) => Ok(Some(c)),
                    Ok(None) => Ok(None),
                    Ok(Some(LoadedChunk::Skipped(r))) => {
                        tracing::warn!("chunk {cx},{cz} skipped: {r:?}");
                        Err(())
                    }
                    Err(e) => {
                        tracing::warn!("chunk {cx},{cz} couldn't be read: {e}");
                        Err(())
                    }
                }
            };
            match saved {
                Ok(Some(c)) => {
                    self.world.insert(c);
                    self.read.push(key);
                }
                Ok(None) => {
                    self.world
                        .insert(self.generator.chunk(cx, cz, &VanillaBlocks));
                    self.generated.push(key);
                }
                Err(()) => {
                    self.failed.insert(key);
                    let c = self.generator.chunk(cx, cz, &VanillaBlocks);
                    return self.scratch.entry(key).or_insert(c);
                }
            }
        }
        self.world.chunk_mut(cx, cz).expect("loaded above")
    }
}

/// Liquids placed by population update each other recursively (as in
/// vanilla), deeper than a main thread's stack allows.
const POPULATE_STACK: usize = 128 << 20;

/// Times a population may start over before the calling thread does it.
const POPULATE_RETRIES: u8 = 2;

/// What [`ChunkStream::update`] changed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StreamUpdate {
    pub added: Vec<(i32, i32)>,
    pub removed: Vec<(i32, i32)>,
    /// Loaded chunks whose blocks changed (population).
    pub changed: Vec<(i32, i32)>,
}

/// `populateChunk`'s condition: loaded, not populated, and its +x, +z and
/// +x+z neighbours loaded.
fn ready(w: &ClientWorld, x: i32, z: i32) -> bool {
    w.chunk(x, z).is_some_and(|c| !c.is_terrain_populated)
        && w.contains(x + 1, z)
        && w.contains(x, z + 1)
        && w.contains(x + 1, z + 1)
}

/// The chunks a newly loaded one may let `populateChunk` populate: itself
/// and the three on its −x/−z side.
fn population_candidates(new: &[(i32, i32)]) -> impl Iterator<Item = (i32, i32)> + '_ {
    new.iter()
        .flat_map(|&(x, z)| [(0, 0), (-1, 0), (0, -1), (-1, -1)].map(|(dx, dz)| (x + dx, z + dz)))
}

impl ChunkStream {
    /// `writable` saves generated chunks into `region/`; a read-only
    /// stream keeps them in memory only.
    pub fn new(dir: &Path, generator: Option<WorldGenerator>, writable: bool) -> Self {
        let loader = if writable {
            AnvilChunkLoader::new(dir, true)
        } else {
            AnvilChunkLoader::open_read_only(dir, true)
        };
        let generator = generator.map(Arc::new);
        let (req_tx, req_rx) = mpsc::channel::<(i32, i32)>();
        let (res_tx, res_rx) = mpsc::channel::<Chunk>();
        let threads = crate::cpu_profile::worker_threads(
            std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1)),
        )
        .clamp(1, 6);
        let mut workers = Vec::new();
        if let Some(g) = &generator {
            let req_rx = Arc::new(Mutex::new(req_rx));
            for i in 0..threads {
                let (g, rx, tx) = (Arc::clone(g), Arc::clone(&req_rx), res_tx.clone());
                let spawned = std::thread::Builder::new()
                    .name(format!("chunk-gen-{i}"))
                    .spawn(move || {
                        crate::cpu_profile::on_worker_start();
                        loop {
                            let next = rx.lock().ok().and_then(|r| r.recv().ok());
                            let Some((cx, cz)) = next else { break };
                            if tx.send(g.chunk(cx, cz, &VanillaBlocks)).is_err() {
                                break;
                            }
                        }
                    });
                match spawned {
                    Ok(h) => workers.push(h),
                    Err(e) => tracing::error!("couldn't start a chunk generator thread: {e}"),
                }
            }
        }
        // One population at a time, in order: each starts from the biome
        // state the one before left.
        let populator = match generator.as_ref() {
            Some(g) if matches!(**g, WorldGenerator::Overworld(_)) => {
                let g = Arc::clone(g);
                let pool =
                    Pool::with_stack("chunk-populate", 1, Some(POPULATE_STACK), move |job| {
                        populate_job(&g, job)
                    });
                (pool.threads() > 0).then_some(pool)
            }
            _ => None,
        };
        ChunkStream {
            loader,
            writable,
            generator,
            requests: Some(req_tx),
            results: res_rx,
            max_in_flight: workers.len() * 3,
            workers,
            in_flight: HashSet::new(),
            unsaved: HashSet::new(),
            failed: HashSet::new(),
            populate: PopulateState::new(),
            populator,
            to_populate: VecDeque::new(),
            populating: None,
            retries: FxHashMap::default(),
            populate_epoch: 0,
        }
    }

    pub fn generates(&self) -> bool {
        self.generator.is_some()
    }

    fn read(&mut self, world: &mut ClientWorld, cx: i32, cz: i32) -> Option<bool> {
        let _t = crate::frame_profile::start(crate::frame_profile::Span::Read);
        match self.loader.load_chunk(cx, cz, &VanillaBlocks) {
            Ok(Some(LoadedChunk::Loaded(c)))
            | Ok(Some(LoadedChunk::Relocated { chunk: c, .. })) => {
                world.insert(c);
                Some(true)
            }
            Ok(Some(LoadedChunk::Skipped(r))) => {
                tracing::warn!("chunk {cx},{cz} skipped: {r:?}");
                self.failed.insert((cx, cz));
                Some(false)
            }
            Err(e) => {
                tracing::warn!("chunk {cx},{cz} couldn't be read: {e}");
                self.failed.insert((cx, cz));
                Some(false)
            }
            Ok(None) => None,
        }
    }

    /// Load or generate one chunk now, on this thread, populating what it
    /// makes ready.
    pub fn load_now(&mut self, world: &mut ClientWorld, cx: i32, cz: i32) -> bool {
        if world.contains(cx, cz) || self.failed.contains(&(cx, cz)) {
            return world.contains(cx, cz);
        }
        match self.read(world, cx, cz) {
            Some(ok) => ok,
            None => match &self.generator {
                Some(g) => {
                    world.insert(g.chunk(cx, cz, &VanillaBlocks));
                    self.unsaved.insert((cx, cz));
                    let mut out = StreamUpdate::default();
                    let queue = population_candidates(&[(cx, cz)]).collect();
                    self.populate_now(world, queue, &mut out);
                    true
                }
                None => false,
            },
        }
    }

    /// Whether chunk `(x, z)` is still to be populated. The integrated
    /// server sends a chunk once it's populated, so until then the player
    /// doesn't see it.
    pub fn awaits_population(&self, world: &ClientWorld, x: i32, z: i32) -> bool {
        self.populator.is_some()
            && world.chunk(x, z).is_some_and(|c| !c.is_terrain_populated)
            && [(x + 1, z), (x, z + 1), (x + 1, z + 1)]
                .iter()
                .all(|p| !self.failed.contains(p))
    }

    /// Bring the square of `radius` chunks around `(ccx, ccz)` in, nearest
    /// first: at most `max_reads` reads from disk and as many generation
    /// requests as the workers can queue. Chunks beyond `radius + 1` are
    /// saved (if generated here) and dropped.
    #[allow(clippy::too_many_arguments)] // RenderGlobal-style per-frame inputs
    pub fn update(
        &mut self,
        world: &mut ClientWorld,
        ccx: i32,
        ccz: i32,
        radius: i32,
        max_reads: usize,
        world_time: i64,
        ticks: Option<&PendingTicks>,
    ) -> StreamUpdate {
        let mut out = StreamUpdate::default();
        while let Ok(c) = self.results.try_recv() {
            let pos = (c.x, c.z);
            self.in_flight.remove(&pos);
            if (pos.0 - ccx).abs() > radius + 1 || (pos.1 - ccz).abs() > radius + 1 {
                // Out of range by now; keep it for next time only on disk.
                let mut c = c;
                self.save(&mut c, world_time, None);
                continue;
            }
            if !world.contains(pos.0, pos.1) {
                world.insert(c);
                self.unsaved.insert(pos);
                out.added.push(pos);
            }
        }

        let mut wanted: Vec<(i32, i32)> = Vec::new();
        for z in ccz - radius..=ccz + radius {
            for x in ccx - radius..=ccx + radius {
                if !world.contains(x, z)
                    && !self.in_flight.contains(&(x, z))
                    && !self.failed.contains(&(x, z))
                {
                    wanted.push((x, z));
                }
            }
        }
        wanted.sort_by_key(|&(x, z)| (x - ccx).pow(2) + (z - ccz).pow(2));
        let mut reads = 0;
        for (x, z) in wanted {
            if reads >= max_reads && self.in_flight.len() >= self.max_in_flight {
                break;
            }
            if reads < max_reads {
                reads += 1;
                match self.read(world, x, z) {
                    Some(true) => {
                        out.added.push((x, z));
                        continue;
                    }
                    Some(false) => continue,
                    None => {}
                }
            } else if self.generator.is_none() {
                break;
            }
            // Not in the save: generate it.
            if self.generator.is_some()
                && self.in_flight.len() < self.max_in_flight
                && let Some(tx) = &self.requests
                && tx.send((x, z)).is_ok()
            {
                self.in_flight.insert((x, z));
            }
        }

        let new = out.added.clone();
        if self.populator.is_some() {
            self.to_populate.extend(population_candidates(&new));
            self.run_population(world, &mut out);
        } else {
            self.populate_now(world, population_candidates(&new).collect(), &mut out);
        }

        // The square the population thread copied stays loaded until its
        // result is in.
        let keep: &[(i32, i32)] = self.populating.as_ref().map_or(&[], |p| &p.square);
        let far: Vec<(i32, i32)> = world
            .positions()
            .filter(|&(x, z)| (x - ccx).abs() > radius + 1 || (z - ccz).abs() > radius + 1)
            .filter(|p| !keep.contains(p))
            .collect();
        for (x, z) in far {
            if let Some(mut c) = world.remove(x, z) {
                if self.unsaved.remove(&(x, z)) || c.is_modified {
                    self.save(&mut c, world_time, ticks);
                }
                out.removed.push((x, z));
            }
        }
        out.changed.sort_unstable();
        out.changed.dedup();
        out
    }

    /// Take a finished population in, then hand the next ready chunk to the
    /// population thread.
    fn run_population(&mut self, world: &mut ClientWorld, out: &mut StreamUpdate) {
        let Some(pool) = &self.populator else {
            return;
        };
        if self.populating.is_some() {
            let Some(done) = pool.try_recv() else {
                return;
            };
            self.populating = None;
            self.finish_population(world, done, out);
        }
        while self.populating.is_none() {
            let Some((x, z)) = self.to_populate.pop_front() else {
                break;
            };
            if ready(world, x, z) {
                self.start_population(world, x, z);
            }
        }
    }

    /// Copy the square around `(x, z)` and send its population off.
    fn start_population(&mut self, world: &ClientWorld, x: i32, z: i32) {
        let seed = match self.generator.as_deref() {
            Some(WorldGenerator::Overworld(g)) => g.seed(),
            _ => return,
        };
        let mut job = PopulateJob {
            pos: (x, z),
            epoch: self.populate_epoch,
            seed,
            state: self.populate.clone(),
            chunks: Vec::with_capacity(((2 + 2 * POPULATE_MARGIN) as usize).pow(2)),
            absent: Vec::new(),
            unreadable: Vec::new(),
        };
        let mut square = Vec::with_capacity(job.chunks.capacity());
        for (sx, sz) in population_square(x, z) {
            if let Some(c) = world.chunk(sx, sz) {
                job.chunks.push(c.clone_blocks());
                square.push((sx, sz));
            } else if self.failed.contains(&(sx, sz)) {
                job.unreadable.push((sx, sz));
            } else if !self.loader.is_chunk_saved(sx, sz) {
                job.absent.push((sx, sz));
            }
        }
        if self.populator.as_ref().is_some_and(|p| p.send(job)) {
            self.populating = Some(Populating { square });
        }
    }

    /// Merge a population from the population thread into the world, or do
    /// it again: on this thread if it reached past its square, from the
    /// start if the world changed what it changed meanwhile.
    fn finish_population(
        &mut self,
        world: &mut ClientWorld,
        done: PopulateDone,
        out: &mut StreamUpdate,
    ) {
        let pos = done.pos;
        if done.epoch != self.populate_epoch {
            // A population on this thread moved the biome state on.
            self.to_populate.push_front(pos);
            return;
        }
        if let Some((ex, ez)) = done.escaped {
            crate::frame_profile::note(|| {
                let inside = population_square(pos.0, pos.1).any(|p| p == (ex, ez));
                format!("populate:escaped:{}", if inside { "saved" } else { "far" })
            });
            self.populate_now(world, vec![pos], out);
            return;
        }
        let fits = done
            .changed
            .iter()
            .all(|(b, a)| world.chunk(b.x, b.z).is_some_and(|c| c.can_merge(b, a)))
            && done
                .generated
                .iter()
                .all(|(f, a)| world.chunk(f.x, f.z).is_none_or(|c| c.can_merge(f, a)));
        if !fits {
            let tries = self.retries.entry(pos).or_default();
            *tries += 1;
            if *tries > POPULATE_RETRIES {
                crate::frame_profile::note(|| "populate:conflict".into());
                self.retries.remove(&pos);
                self.populate_now(world, vec![pos], out);
            } else {
                self.to_populate.push_front(pos);
            }
            return;
        }
        self.retries.remove(&pos);
        for (b, a) in &done.changed {
            if let Some(c) = world.chunk_mut(b.x, b.z) {
                c.merge(b, a);
                out.changed.push((b.x, b.z));
            }
        }
        let mut brought_in = Vec::new();
        for (f, a) in done.generated {
            let p = (a.x, a.z);
            match world.chunk_mut(p.0, p.1) {
                Some(c) => {
                    c.merge(&f, &a);
                    out.changed.push(p);
                }
                None => {
                    world.insert(a);
                    self.unsaved.insert(p);
                    out.added.push(p);
                    brought_in.push(p);
                }
            }
        }
        // `ChunkProviderServer.populate` → `setChunkModified`.
        if let Some(c) = world.chunk_mut(pos.0, pos.1) {
            c.is_modified = true;
        }
        store_ticks(world, &done.ticks);
        self.populate = done.state;
        self.to_populate.extend(population_candidates(&brought_in));
    }

    /// Finish every population that is ready, waiting for the population
    /// thread.
    pub fn finish_populating(&mut self, world: &mut ClientWorld) -> StreamUpdate {
        let mut out = StreamUpdate::default();
        loop {
            self.run_population(world, &mut out);
            if self.populating.is_none() {
                break;
            }
            let done = self
                .populator
                .as_ref()
                .and_then(|p| p.recv_timeout(std::time::Duration::from_secs(60)));
            let Some(done) = done else {
                break;
            };
            self.populating = None;
            self.finish_population(world, done, &mut out);
        }
        out.changed.sort_unstable();
        out.changed.dedup();
        out
    }

    /// `Chunk.populateChunk` on this thread for each chunk of `queue` that
    /// is ready, and for those the chunks it brings in make ready.
    fn populate_now(
        &mut self,
        world: &mut ClientWorld,
        queue: Vec<(i32, i32)>,
        out: &mut StreamUpdate,
    ) {
        let Some(generator) = self.generator.clone() else {
            return;
        };
        let WorldGenerator::Overworld(g) = &*generator else {
            // ChunkProviderFlat's lakes and decoration aren't ported.
            return;
        };
        if !queue.iter().any(|&(x, z)| ready(world, x, z)) {
            return;
        }
        let _t = crate::frame_profile::start(crate::frame_profile::Span::Populate);
        let seed = g.seed();
        let generator = &*generator;
        let ChunkStream {
            loader,
            failed,
            populate: state,
            ..
        } = self;
        let (populated, generated, read, ticks) = std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("chunk-populate".into())
                .stack_size(POPULATE_STACK)
                .spawn_scoped(scope, || {
                    let mut src = PopulateSource {
                        world: &mut *world,
                        generator,
                        loader,
                        failed,
                        generated: Vec::new(),
                        read: Vec::new(),
                        scratch: FxHashMap::default(),
                    };
                    let mut queue = queue;
                    let mut populated = Vec::new();
                    let (mut generated, mut read) = (Vec::new(), Vec::new());
                    let mut ticks = Vec::new();
                    while let Some((cx, cz)) = queue.pop() {
                        if !ready(src.world, cx, cz) {
                            continue;
                        }
                        // `func_150809_p` marks it before populating.
                        src.chunk_mut(cx, cz).is_terrain_populated = true;
                        let mut w = GenWorld::new(&mut src, world_rand(seed, cx, cz));
                        populate::populate(&mut w, state, seed, cx, cz);
                        ticks.extend(w.take_pending());
                        populated.push((cx, cz));
                        // Chunks it brought in get their own checks.
                        queue.extend(population_candidates(&src.generated));
                        queue.extend(population_candidates(&src.read));
                        generated.append(&mut src.generated);
                        read.append(&mut src.read);
                    }
                    (populated, generated, read, ticks)
                })
                .expect("couldn't start the population thread")
                .join()
                .expect("population panicked")
        });
        if populated.is_empty() {
            return;
        }
        self.populate_epoch += 1;
        store_ticks(world, &ticks);
        for (cx, cz) in populated {
            for p in [(cx, cz), (cx + 1, cz), (cx, cz + 1), (cx + 1, cz + 1)] {
                if let Some(c) = world.chunk_mut(p.0, p.1) {
                    c.is_modified = true;
                    out.changed.push(p);
                }
            }
        }
        for p in generated {
            self.unsaved.insert(p);
            out.added.push(p);
        }
        out.added.extend(read);
        out.changed.sort_unstable();
        out.changed.dedup();
    }

    /// `AnvilChunkLoader.saveChunk`. `ticks` are the world's pending block
    /// updates: those in and beside the chunk are saved as its `TileTicks`
    /// (`getPendingBlockUpdates`), after any it hasn't handed over yet.
    fn save(&mut self, c: &mut Chunk, world_time: i64, ticks: Option<&PendingTicks>) {
        self.unsaved.remove(&(c.x, c.z));
        if !self.writable {
            return;
        }
        let _t = crate::frame_profile::start(crate::frame_profile::Span::Save);
        let kept = c.tile_ticks.len();
        if let Some(t) = ticks {
            c.tile_ticks.extend(t.tile_ticks(c.x, c.z, world_time));
        }
        if let Err(e) = self.loader.save_chunk(c, world_time) {
            tracing::error!("couldn't save chunk {},{}: {e}", c.x, c.z);
        }
        c.tile_ticks.truncate(kept);
    }

    /// `saveAllChunks`: write every chunk generated or changed here.
    pub fn save_all(
        &mut self,
        world: &mut ClientWorld,
        world_time: i64,
        ticks: Option<&PendingTicks>,
    ) -> usize {
        let pending: Vec<(i32, i32)> = world
            .positions()
            .filter(|&(x, z)| {
                self.unsaved.contains(&(x, z)) || world.chunk(x, z).is_some_and(|c| c.is_modified)
            })
            .collect();
        for &(x, z) in &pending {
            if let Some(c) = world.chunk_mut(x, z) {
                self.save(c, world_time, ticks);
            }
        }
        self.loader.flush();
        pending.len()
    }
}

/// The scheduled ticks population left behind, saved like
/// `WorldServer.getPendingBlockUpdates` (`t` is the remaining delay).
fn store_ticks(world: &mut ClientWorld, ticks: &[PendingTick]) {
    for t in ticks {
        let Some(c) = world.chunk_mut(t.x >> 4, t.z >> 4) else {
            continue;
        };
        let mut n = NbtCompound::new();
        n.put_int("i", t.block as i32);
        n.put_int("x", t.x);
        n.put_int("y", t.y);
        n.put_int("z", t.z);
        n.put_int("t", t.delay);
        n.put_int("p", 0);
        c.tile_ticks.push(n);
    }
}

impl Drop for ChunkStream {
    fn drop(&mut self) {
        // Closing the request channel stops the workers.
        self.requests = None;
        while self.results.try_recv().is_ok() {}
        for w in self.workers.drain(..) {
            // A worker may be blocked sending; drain while joining.
            while !w.is_finished() {
                while self.results.try_recv().is_ok() {}
                std::thread::yield_now();
            }
            let _ = w.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_world::r#gen::WorldGenerator;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("mcrs-stream-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn settle(s: &mut ChunkStream, w: &mut ClientWorld, r: i32) {
        for _ in 0..2000 {
            s.update(w, 0, 0, r, 64, 0, None);
            if w.len() == ((2 * r + 1) * (2 * r + 1)) as usize {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("chunks never arrived ({} loaded)", w.len());
    }

    #[test]
    fn generates_saves_and_reloads_identical_chunks() {
        let dir = temp("gen");
        let world_gen = || Some(WorldGenerator::new(12345, "default", 1, ""));
        let mut world = ClientWorld::new();
        let mut s = ChunkStream::new(&dir, world_gen(), true);
        settle(&mut s, &mut world, 1);
        let before: Vec<u32> = (0..256).map(|y| world.block(5, y, 7) as u32).collect();
        assert_eq!(s.save_all(&mut world, 10, None), 9);
        drop(s);
        assert!(dir.join("region").join("r.0.0.mca").is_file());

        // A stream without a generator now finds every chunk on disk.
        let mut world = ClientWorld::new();
        let mut s = ChunkStream::new(&dir, None, false);
        let u = s.update(&mut world, 0, 0, 1, 64, 0, None);
        assert_eq!(u.added.len(), 9);
        let after: Vec<u32> = (0..256).map(|y| world.block(5, y, 7) as u32).collect();
        assert_eq!(before, after);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chunks_are_populated_once_their_neighbours_load() {
        let dir = temp("pop");
        let mut world = ClientWorld::new();
        let world_gen = WorldGenerator::new(12345, "default", 1, "");
        let mut s = ChunkStream::new(&dir, Some(world_gen), false);
        settle(&mut s, &mut world, 2);
        s.finish_populating(&mut world);
        // Every chunk whose +x/+z neighbours are loaded got populated.
        for z in -2..2 {
            for x in -2..2 {
                let c = world.chunk(x, z).unwrap();
                assert!(c.is_terrain_populated, "({x},{z})");
            }
        }
        assert!(!world.chunk(2, 2).unwrap().is_terrain_populated);
        // Ores aren't part of the terrain pass.
        let mut ores = 0;
        for x in -32..32 {
            for z in -32..32 {
                for y in 1..80 {
                    if matches!(world.block(x, y, z), 14 | 15 | 16 | 21 | 56 | 73) {
                        ores += 1;
                    }
                }
            }
        }
        assert!(ores > 50, "only {ores} ore blocks");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Population on the population thread, merged back, leaves the same
    /// chunks as population on the calling thread.
    #[test]
    fn populating_on_the_thread_matches_populating_here() {
        let world_gen = || WorldGenerator::new(12345, "default", 1, "");
        let g = world_gen();
        let (mut here, mut there) = (ClientWorld::new(), ClientWorld::new());
        for z in -2..=3 {
            for x in -2..=3 {
                here.insert(g.chunk(x, z, &VanillaBlocks));
                there.insert(g.chunk(x, z, &VanillaBlocks));
            }
        }
        let dir = temp("same");
        let mut a = ChunkStream::new(&dir, Some(world_gen()), false);
        let mut b = ChunkStream::new(&dir, Some(world_gen()), false);
        let mut out = StreamUpdate::default();
        for p in [(0, 0), (1, 0), (0, 1), (1, 1), (-1, 0), (0, -1)] {
            a.populate_now(&mut here, vec![p], &mut out);
            b.to_populate.push_back(p);
            b.finish_populating(&mut there);
        }
        assert_eq!(b.populate_epoch, 0, "every population was merged back");
        assert_eq!(here.len(), there.len());
        for (x, z) in here.positions().collect::<Vec<_>>() {
            let (c1, c2) = (here.chunk(x, z).unwrap(), there.chunk(x, z).unwrap());
            assert!(!c1.blocks_differ(c2), "chunk {x},{z}");
            assert_eq!(c1.tile_ticks, c2.tile_ticks, "chunk {x},{z}");
        }
        assert!(there.chunk(1, 1).unwrap().is_terrain_populated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `provideChunk` reads a saved chunk population reaches rather than
    /// generating it anew.
    #[test]
    fn population_reaching_a_saved_chunk_reads_it() {
        let dir = temp("reach");
        let world_gen = WorldGenerator::new(12345, "default", 1, "");
        let mut saved = world_gen.chunk(5, 5, &VanillaBlocks);
        saved.set_block(1, 200, 1, 1, 0, &VanillaBlocks);
        let mut loader = AnvilChunkLoader::new(&dir, true);
        loader.save_chunk(&mut saved, 0).unwrap();
        drop(loader);

        let mut s = ChunkStream::new(&dir, Some(world_gen), true);
        let generator = s.generator.clone().unwrap();
        let mut world = ClientWorld::new();
        let mut src = PopulateSource {
            world: &mut world,
            generator: &generator,
            loader: &mut s.loader,
            failed: &mut s.failed,
            generated: Vec::new(),
            read: Vec::new(),
            scratch: FxHashMap::default(),
        };
        assert_eq!(src.chunk_mut(5, 5).block(1, 200, 1), 1, "the saved chunk");
        src.chunk_mut(6, 5);
        assert_eq!(src.read, vec![(5, 5)]);
        assert_eq!(src.generated, vec![(6, 5)]);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn far_chunks_are_unloaded_and_read_only_streams_never_write() {
        let dir = temp("ro");
        let mut world = ClientWorld::new();
        let mut s = ChunkStream::new(&dir, Some(WorldGenerator::new(1, "flat", 0, "")), false);
        assert!(s.load_now(&mut world, 10, 10));
        let u = s.update(&mut world, 0, 0, 0, 4, 0, None);
        assert_eq!(u.removed, vec![(10, 10)]);
        assert!(!world.contains(10, 10));
        assert!(!dir.join("region").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
