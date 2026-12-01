//! Vertex data written afresh every frame, kept in a buffer that lasts.

use std::ops::Range;

/// The smallest buffer made, in bytes.
const MIN_CAPACITY: u64 = 64 * 1024;

/// Vertex data written afresh every frame (the Tessellator's, the GUI's,
/// the chunk offsets). Each draw's data goes in after the last one's and
/// [`Self::start_frame`] goes back to the beginning, so a frame costs a
/// `write_buffer` per draw rather than a new buffer per draw.
///
/// wgpu runs a `write_buffer` after every command submitted before it, so a
/// frame's writes never land under the previous frame's draws, and within a
/// frame nothing is written twice. A buffer that fills up is replaced by
/// one twice the size; the full one lives on for the draws already
/// recorded from it.
pub struct FrameVertices {
    label: &'static str,
    usage: wgpu::BufferUsages,
    buffer: Option<wgpu::Buffer>,
    used: u64,
}

impl FrameVertices {
    pub fn new(label: &'static str) -> Self {
        Self::with_usage(label, wgpu::BufferUsages::VERTEX)
    }

    /// For data read some other way than as vertices (`INDIRECT` draws).
    pub fn with_usage(label: &'static str, usage: wgpu::BufferUsages) -> Self {
        FrameVertices {
            label,
            usage,
            buffer: None,
            used: 0,
        }
    }

    /// The next frame's data goes back to the start of the buffer.
    pub fn start_frame(&mut self) {
        self.used = 0;
    }

    /// Copy `data` in, returning the byte range it went to in
    /// [`Self::buffer`].
    pub fn push(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) -> Range<u64> {
        let len = data.len() as u64;
        // `write_buffer` takes whole words.
        let size = len.next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        let capacity = self.buffer.as_ref().map_or(0, wgpu::Buffer::size);
        if self.used + size > capacity {
            let capacity = (capacity * 2)
                .max(size)
                .max(MIN_CAPACITY)
                .next_power_of_two();
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: capacity,
                usage: self.usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.used = 0;
        }
        let buffer = self.buffer.as_ref().expect("made above");
        let start = self.used;
        if size == len {
            queue.write_buffer(buffer, start, data);
        } else {
            let mut padded = data.to_vec();
            padded.resize(size as usize, 0);
            queue.write_buffer(buffer, start, &padded);
        }
        self.used = start + size;
        start..start + len
    }

    /// The buffer the last [`Self::push`] wrote to.
    pub fn buffer(&self) -> Option<&wgpu::Buffer> {
        self.buffer.as_ref()
    }
}
