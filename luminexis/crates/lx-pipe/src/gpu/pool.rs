//! GPU buffers kept and reused by exact size and usage.
//!
//! A slider does not allocate. A new working-image size does: idle buffers of
//! the previous size are destroyed, and the device is polled, before the new
//! size is created. A budget evicts idle buffers (largest first) when the next
//! allocation would pass it. Exact-size reuse is still free.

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
    /// Idle buffers are evicted to stay under this. `u64::MAX` does not cap.
    budget: u64,
    /// A buffer was dropped. The next create must poll the device first.
    needs_poll: bool,
}

/// A full-float image a stage reads and a later stage, or a readback, copies.
pub const IMAGE: wgpu::BufferUsages =
    wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_DST).union(wgpu::BufferUsages::COPY_SRC);

impl Pool {
    pub fn new() -> Self {
        Self { idle: Vec::new(), allocated: 0, peak: 0, budget: u64::MAX, needs_poll: false }
    }

    pub fn set_budget(&mut self, bytes: u64) {
        self.budget = bytes;
        self.evict_until(0);
    }

    /// True when a buffer was dropped since the last poll. Clears the flag.
    pub fn poll_if_dropped(&mut self) -> bool {
        let wait = self.needs_poll;
        self.needs_poll = false;
        wait
    }

    pub fn budget(&self) -> u64 {
        self.budget
    }

    /// Drop idle buffers that must go before a buffer of `bytes` is created.
    /// Returns whether the device should be polled before that create, so the
    /// freed memory is gone before the new allocation.
    pub fn prepare(&mut self, bytes: u64, usage: wgpu::BufferUsages) -> bool {
        let key = Key { bytes, usage: usage.bits() };
        if self.idle.iter().any(|slot| slot.key == key) {
            return false;
        }
        self.evict_foreign(bytes);
        self.evict_until(bytes);
        let wait = self.needs_poll;
        self.needs_poll = false;
        wait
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
        self.evict_until(0);
    }

    /// Destroy idle buffers. Held buffers stay, and stay in [`Self::allocated`].
    pub fn drop_idle(&mut self) {
        let idle_bytes: u64 = self.idle.iter().map(|slot| slot.key.bytes).sum();
        self.idle.clear();
        self.release(idle_bytes);
    }

    pub fn allocated(&self) -> u64 {
        self.allocated
    }

    pub fn idle_bytes(&self) -> u64 {
        self.idle.iter().map(|slot| slot.key.bytes).sum()
    }

    /// Bytes of buffers the pipe is holding. Idle scratch is not included.
    pub fn steady(&self) -> u64 {
        self.allocated.saturating_sub(self.idle_bytes())
    }

    pub fn peak(&self) -> u64 {
        self.peak
    }

    /// The next measurements' peak starts at the bytes alive right now.
    pub fn reset_peak(&mut self) {
        self.peak = self.allocated;
    }

    fn evict_foreign(&mut self, bytes: u64) {
        let mut kept = Vec::new();
        let mut freed = 0u64;
        for slot in self.idle.drain(..) {
            if slot.key.bytes == bytes {
                kept.push(slot);
            } else {
                freed += slot.key.bytes;
            }
        }
        self.idle = kept;
        self.release(freed);
    }

    /// Drop the largest idle buffers until `allocated + incoming` fits the budget.
    fn evict_until(&mut self, incoming: u64) {
        if self.budget == u64::MAX {
            return;
        }
        while self.allocated.saturating_add(incoming) > self.budget {
            let Some(big) = self.idle.iter().enumerate().max_by_key(|(_, slot)| slot.key.bytes) else {
                break;
            };
            let i = big.0;
            let slot = self.idle.swap_remove(i);
            self.release(slot.key.bytes);
        }
    }

    /// Drop a buffer the caller is destroying. Idle reuse does not apply.
    pub fn destroy(&mut self, bytes: u64) {
        self.release(bytes);
    }

    fn release(&mut self, bytes: u64) {
        if bytes == 0 {
            return;
        }
        self.allocated = self.allocated.saturating_sub(bytes);
        self.needs_poll = true;
    }
}

impl Default for Pool {
    fn default() -> Self {
        Self::new()
    }
}
