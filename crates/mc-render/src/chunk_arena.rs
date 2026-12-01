//! Every chunk mesh in two shared GPU buffers (vertices and indices).
//!
//! Each column used to get two buffers of its own: uploading one meant two
//! buffer creations, and drawing the terrain switched vertex and index
//! buffers for every column in view, twice a frame. Here a mesh is a range
//! of the shared buffers, so the terrain is drawn with the buffers bound
//! once, and (where the GPU allows it) with one indirect call for all of it
//! ([`crate::backend::Renderer::record_solid`]).

use crate::mesh::{BlockVertex, ChunkMesh, FACE_GROUPS, Facings};
use std::ops::Range;
use std::sync::{Arc, Mutex};

/// The vertex and index ranges of the meshes dropped since the last upload.
type Freed = Arc<Mutex<Vec<(Range<u32>, Range<u32>)>>>;

/// The smallest buffers made: 8 MiB of vertices.
const MIN_VERTICES: u32 = 256 * 1024;
const MIN_INDICES: u32 = 384 * 1024;

/// One chunk pass's geometry in the arena. Dropping it gives its ranges
/// back (taken up again at the next upload).
#[derive(Debug)]
pub struct ChunkBuffer {
    /// The vertices, in [`BlockVertex`]es from the start of the buffer.
    pub(crate) vertices: Range<u32>,
    /// The first index, in indices from the start of the buffer.
    pub(crate) first_index: u32,
    pub index_count: u32,
    /// Where each section's indices end ([`ChunkMesh::sections`]); all zero
    /// when unknown.
    pub(crate) sections: [u32; 16],
    /// The quads grouped by the way they face ([`ChunkMesh::facings`]).
    pub(crate) facings: Option<Box<Facings>>,
    freed: Freed,
}

impl ChunkBuffer {
    /// The index ranges (relative to [`first_index`](Self::first_index))
    /// of the sections `visible` keeps, runs of neighbours merged into one,
    /// and of the quads grouped by facing ([`Facings`]), only those of the
    /// groups that face `eye` (in the mesh's coordinates) when it is given.
    /// Without section ends, the whole mesh.
    pub(crate) fn visible_runs(
        &self,
        mut visible: impl FnMut(i32) -> bool,
        eye: Option<[f32; 3]>,
        mut out: impl FnMut(Range<u32>),
    ) {
        if let Some(f) = &self.facings {
            // A section's frustum test, made once for all its groups.
            let mut seen: [Option<bool>; 16] = [None; 16];
            let mut run: Option<Range<u32>> = None;
            for g in 0..FACE_GROUPS {
                for (s, seen) in seen.iter_mut().enumerate() {
                    let (start, end) = (f.starts[g][s], f.starts[g][s + 1]);
                    if start == end
                        || !*seen.get_or_insert_with(|| visible(s as i32))
                        || !eye.is_none_or(|e| f.seen_from(g, s, e))
                    {
                        continue;
                    }
                    match &mut run {
                        Some(r) if r.end == start => r.end = end,
                        _ => {
                            if let Some(r) = run.take() {
                                out(r);
                            }
                            run = Some(start..end);
                        }
                    }
                }
            }
            if let Some(r) = run {
                out(r);
            }
            return;
        }
        if self.sections[15] != self.index_count {
            out(0..self.index_count);
            return;
        }
        let mut run: Option<Range<u32>> = None;
        let mut start = 0;
        for (sy, &end) in self.sections.iter().enumerate() {
            if end > start && visible(sy as i32) {
                match &mut run {
                    Some(r) if r.end == start => r.end = end,
                    _ => {
                        if let Some(r) = run.take() {
                            out(r);
                        }
                        run = Some(start..end);
                    }
                }
            }
            start = end;
        }
        if let Some(r) = run {
            out(r);
        }
    }
}

impl Drop for ChunkBuffer {
    fn drop(&mut self) {
        let indices = self.first_index..self.first_index + self.index_count;
        if let Ok(mut f) = self.freed.lock() {
            f.push((self.vertices.clone(), indices));
        }
    }
}

/// A GPU buffer handed out in ranges of elements.
struct Pool {
    label: &'static str,
    usage: wgpu::BufferUsages,
    /// Bytes per element.
    stride: u64,
    min: u32,
    buffer: Option<wgpu::Buffer>,
    capacity: u32,
    /// The free ranges, in order and never touching.
    free: Vec<Range<u32>>,
}

impl Pool {
    fn new(label: &'static str, usage: wgpu::BufferUsages, stride: u64, min: u32) -> Self {
        Pool {
            label,
            usage,
            stride,
            min,
            buffer: None,
            capacity: 0,
            free: Vec::new(),
        }
    }

    /// The first free range that fits `n`, taken.
    fn take(&mut self, n: u32) -> Option<u32> {
        let i = self.free.iter().position(|r| r.end - r.start >= n)?;
        let r = &mut self.free[i];
        let at = r.start;
        r.start += n;
        if r.start == r.end {
            self.free.remove(i);
        }
        Some(at)
    }

    fn give_back(&mut self, r: Range<u32>) {
        if r.start >= r.end {
            return;
        }
        let i = self.free.partition_point(|f| f.start < r.start);
        self.free.insert(i, r);
        // Join it to its neighbours.
        if i + 1 < self.free.len() && self.free[i].end == self.free[i + 1].start {
            self.free[i].end = self.free[i + 1].end;
            self.free.remove(i + 1);
        }
        if i > 0 && self.free[i - 1].end == self.free[i].start {
            self.free[i - 1].end = self.free[i].end;
            self.free.remove(i);
        }
    }

    /// `n` elements, the buffer grown (its contents copied over, so every
    /// range handed out stays where it is) when nothing free fits.
    fn alloc(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, n: u32) -> u32 {
        if let Some(at) = self.take(n) {
            return at;
        }
        let old = self.capacity;
        let capacity = (old.saturating_mul(2))
            .max(old.saturating_add(n))
            .max(self.min);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(self.label),
            size: capacity as u64 * self.stride,
            usage: self.usage | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        if let Some(previous) = &self.buffer {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("chunk arena growth"),
            });
            encoder.copy_buffer_to_buffer(previous, 0, &buffer, 0, old as u64 * self.stride);
            queue.submit([encoder.finish()]);
        }
        self.buffer = Some(buffer);
        self.capacity = capacity;
        self.give_back(old..capacity);
        self.take(n).expect("the buffer was grown to fit")
    }

    fn write(&self, queue: &wgpu::Queue, at: u32, bytes: &[u8]) {
        if let Some(b) = &self.buffer {
            queue.write_buffer(b, at as u64 * self.stride, bytes);
        }
    }
}

/// The chunk meshes' shared buffers.
pub struct ChunkArena {
    vertices: Pool,
    indices: Pool,
    freed: Freed,
}

impl Default for ChunkArena {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkArena {
    pub fn new() -> Self {
        ChunkArena {
            vertices: Pool::new(
                "chunk vertices",
                wgpu::BufferUsages::VERTEX,
                std::mem::size_of::<BlockVertex>() as u64,
                MIN_VERTICES,
            ),
            indices: Pool::new("chunk indices", wgpu::BufferUsages::INDEX, 4, MIN_INDICES),
            freed: Arc::default(),
        }
    }

    /// Put a mesh in the arena. `None` for an empty mesh.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &ChunkMesh,
    ) -> Option<ChunkBuffer> {
        let (vertices, indices) = (&mesh.vertices, &mesh.indices);
        if vertices.is_empty() || indices.is_empty() {
            return None;
        }
        self.reclaim();
        let nv = vertices.len() as u32;
        let ni = indices.len() as u32;
        let v = self.vertices.alloc(device, queue, nv);
        let i = self.indices.alloc(device, queue, ni);
        self.vertices
            .write(queue, v, bytemuck::cast_slice(vertices));
        self.indices.write(queue, i, bytemuck::cast_slice(indices));
        Some(ChunkBuffer {
            vertices: v..v + nv,
            first_index: i,
            index_count: ni,
            sections: mesh.sections,
            facings: mesh.facings.clone(),
            freed: self.freed.clone(),
        })
    }

    /// Take back the ranges of the meshes dropped since.
    fn reclaim(&mut self) {
        let freed = match self.freed.lock() {
            Ok(mut f) => std::mem::take(&mut *f),
            Err(_) => return,
        };
        for (v, i) in freed {
            self.vertices.give_back(v);
            self.indices.give_back(i);
        }
    }

    pub fn vertex_buffer(&self) -> Option<&wgpu::Buffer> {
        self.vertices.buffer.as_ref()
    }

    pub fn index_buffer(&self) -> Option<&wgpu::Buffer> {
        self.indices.buffer.as_ref()
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)] // ranges of elements
mod tests {
    use super::*;

    fn pool() -> Pool {
        let mut p = Pool::new("t", wgpu::BufferUsages::VERTEX, 4, 0);
        p.capacity = 100;
        p.free = vec![0..100];
        p
    }

    #[test]
    fn freed_ranges_are_joined_and_reused() {
        let mut p = pool();
        let a = p.take(10).unwrap();
        let b = p.take(20).unwrap();
        let c = p.take(30).unwrap();
        assert_eq!((a, b, c), (0, 10, 30));
        p.give_back(b..b + 20);
        assert_eq!(p.take(15), Some(10));
        p.give_back(10..25);
        p.give_back(a..a + 10);
        p.give_back(c..c + 30);
        assert_eq!(p.free, [0..100]);
        assert_eq!(p.take(101), None);
    }

    #[test]
    fn sections_in_view_are_drawn_in_runs() {
        let mut sections = [0; 16];
        // Sections 0–3 hold 6 indices each, the rest nothing.
        for (i, s) in sections.iter_mut().enumerate() {
            *s = (i.min(3) as u32 + 1) * 6;
        }
        let b = ChunkBuffer {
            vertices: 0..0,
            first_index: 0,
            index_count: 24,
            sections,
            facings: None,
            freed: Arc::default(),
        };
        let runs = |keep: &dyn Fn(i32) -> bool| {
            let mut v = Vec::new();
            b.visible_runs(keep, None, |r| v.push(r));
            v
        };
        assert_eq!(runs(&|_| true), vec![0..24]);
        assert_eq!(runs(&|s| s != 1), vec![0..6, 12..24]);
        assert_eq!(runs(&|s| s == 2), vec![12..18]);
        assert_eq!(runs(&|_| false), vec![]);
        // Without section ends the whole mesh is one run.
        let whole = ChunkBuffer {
            vertices: 0..0,
            first_index: 0,
            index_count: 24,
            sections: [0; 16],
            facings: None,
            freed: Arc::default(),
        };
        let mut v = Vec::new();
        whole.visible_runs(|_| false, None, |r| v.push(r));
        assert_eq!(v, vec![0..24]);
    }

    #[test]
    fn groups_facing_away_from_the_eye_are_left_out() {
        // Down in section 2, up in 2 and 3, west in 2, a plant in 3.
        let mut starts = [[0u32; 17]; FACE_GROUPS];
        let counts: [(usize, usize, u32); 5] =
            [(0, 2, 6), (1, 2, 6), (1, 3, 6), (4, 2, 6), (6, 3, 6)];
        let mut at = 0;
        for (g, group) in starts.iter_mut().enumerate() {
            for (s, start) in group.iter_mut().enumerate() {
                *start = at;
                at += counts
                    .iter()
                    .filter(|c| (c.0, c.1) == (g, s) && s < 16)
                    .map(|c| c.2)
                    .sum::<u32>();
            }
        }
        let mut planes = [[0.0f32; 16]; 6];
        planes[0][2] = 40.0;
        planes[1][2] = 41.0;
        planes[1][3] = 50.0;
        planes[4][2] = 3.0;
        let b = ChunkBuffer {
            vertices: 0..0,
            first_index: 0,
            index_count: 30,
            sections: [0; 16],
            facings: Some(Box::new(Facings { starts, planes })),
            freed: Arc::default(),
        };
        let runs = |keep: &dyn Fn(i32) -> bool, eye: Option<[f32; 3]>| {
            let mut v = Vec::new();
            b.visible_runs(keep, eye, |r| v.push(r));
            v
        };
        // Without an eye, all of it, in one run.
        assert_eq!(runs(&|_| true, None), vec![0..30]);
        // Above the up faces of section 2 only, east of the west face: the
        // up faces of section 2 and the plant.
        assert_eq!(runs(&|_| true, Some([8.0, 45.0, 8.0])), vec![6..12, 24..30]);
        // Below everything, west of the west face: down and west faces, and
        // the plant.
        assert_eq!(runs(&|_| true, Some([1.0, 20.0, 8.0])), vec![0..6, 18..30]);
        // Section 3 only.
        assert_eq!(runs(&|s| s == 3, None), vec![12..18, 24..30]);
        // Just behind a plane, within the margin, it is still drawn.
        assert_eq!(
            runs(&|s| s == 2, Some([3.002, 41.0 - 0.002, 8.0]))[..],
            [6..12, 18..24]
        );
    }
}
