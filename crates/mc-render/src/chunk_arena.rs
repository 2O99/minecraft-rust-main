//! Every chunk mesh in two shared GPU buffers (vertices and indices).
//!
//! Each column used to get two buffers of its own: uploading one meant two
//! buffer creations, and drawing the terrain switched vertex and index
//! buffers for every column in view, twice a frame. Here a mesh is a range
//! of the shared buffers, so the terrain is drawn with the buffers bound
//! once, and (where the GPU allows it) with one indirect call for all of it
//! ([`crate::backend::Renderer::record_solid`]).

use crate::mesh::BlockVertex;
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
    /// Where each section's indices end ([`crate::mesh::ChunkMesh::sections`]);
    /// all zero when unknown.
    pub(crate) sections: [u32; 16],
    freed: Freed,
}

impl ChunkBuffer {
    /// The index ranges (relative to [`first_index`](Self::first_index))
    /// of the sections `visible` keeps, runs of neighbours merged into one.
    /// Without section ends, the whole mesh.
    pub(crate) fn visible_runs(
        &self,
        mut visible: impl FnMut(i32) -> bool,
        mut out: impl FnMut(Range<u32>),
    ) {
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
        vertices: &[BlockVertex],
        indices: &[u32],
        sections: [u32; 16],
    ) -> Option<ChunkBuffer> {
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
            sections,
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
            freed: Arc::default(),
        };
        let runs = |keep: &dyn Fn(i32) -> bool| {
            let mut v = Vec::new();
            b.visible_runs(keep, |r| v.push(r));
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
            freed: Arc::default(),
        };
        let mut v = Vec::new();
        whole.visible_runs(|_| false, |r| v.push(r));
        assert_eq!(v, vec![0..24]);
    }
}
