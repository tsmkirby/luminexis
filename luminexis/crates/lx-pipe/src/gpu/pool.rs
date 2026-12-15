//! GPU buffers kept and reused by exact size and usage.
//!
//! A slider does not allocate. A new working-image size does: the previous
//! buffers go back to the idle list and are dropped, so the resident total is
//! the frame that is actually on the device.

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    bytes: u64,
    usage: u32,
}

struct Idle {
    key: Key,
    buffer: wgpu::Buffer,
}

pub struct Pool {
    idle: Vec<Idle>,
    /// Bytes of buffers still alive (held by the pipe or waiting idle).
    allocated: u64,
    peak: u64,
}

/// A full-float image a stage reads and a later stage, or a readback, copies.
pub const IMAGE: wgpu::BufferUsages =
    wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_DST).union(wgpu::BufferUsages::COPY_SRC);

impl Pool {
    pub fn new() -> Self {
        Self { idle: Vec::new(), allocated: 0, peak: 0 }
    }

    pub fn alloc(&mut self, device: &wgpu::Device, label: &str, bytes: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let key = Key { bytes, usage: usage.bits() };
        if let Some(i) = self.idle.iter().position(|slot| slot.key == key) {
            return self.idle.swap_remove(i).buffer;
        }
        self.allocated += bytes;
        self.peak = self.peak.max(self.allocated);
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes,
            usage,
            mapped_at_creation: false,
        })
    }

    pub fn recycle(&mut self, buffer: wgpu::Buffer, bytes: u64, usage: wgpu::BufferUsages) {
        self.idle.push(Idle {
            key: Key { bytes, usage: usage.bits() },
            buffer,
        });
    }

    /// Destroy idle buffers. Held buffers stay, and stay in [`Self::allocated`].
    pub fn drop_idle(&mut self) {
        let idle_bytes: u64 = self.idle.iter().map(|slot| slot.key.bytes).sum();
        self.idle.clear();
        self.allocated = self.allocated.saturating_sub(idle_bytes);
    }

    pub fn allocated(&self) -> u64 {
        self.allocated
    }

    pub fn peak(&self) -> u64 {
        self.peak
    }
}

impl Default for Pool {
    fn default() -> Self {
        Self::new()
    }
}
