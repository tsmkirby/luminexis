//! GPU buffers kept and reused by exact size and usage.
//!
//! Keep differently sized scratch planes across multi-pass operations. The
//! image graph drops idle buffers when its dimensions change, unless the
//! budget has room for two picture sizes. The budget evicts the longest
//! unused idle buffers when an allocation would exceed it.

use crate::gpu::allocation::CheckedBuffer as _;
use std::sync::{Arc, Mutex, Weak};

// A deferred reader may run on another thread or outlive the pipe. Only
// return its plane after the reader ran or was discarded without sampling.
type Returns = Mutex<Vec<wgpu::Buffer>>;
pub(super) struct Snapshot {
    pub buffer: wgpu::Buffer,
    returns: Weak<Returns>,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        if let Some(queue) = self.returns.upgrade() {
            queue.lock().unwrap().push(self.buffer.clone());
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    bytes: u64,
    usage: u32,
}

struct Idle {
    key: Key,
    buffer: wgpu::Buffer,
    /// The frame that used it last.
    frame: u64,
}

pub struct Pool {
    #[cfg(feature = "gpu-memory-test")]
    hard_limit: Option<u64>,
    pub(super) trace: bool,
    returns: Arc<Returns>,
    pub(super) detail: bool,
    pub(super) mixer_clarity: bool,
    // The two views advance independently. A fast zoomed drag can do
    // dozens of frames between two instrument refreshes.
    recent: [[Vec<Key>; 3]; 2],
    extent: [[u32; 2]; 2],
    last_detail: u64,
    idle: Vec<Idle>,
    /// Bytes of buffers still alive (held by the pipe or waiting idle).
    allocated: u64,
    peak: u64,
    /// Idle buffers are evicted to stay under this. `u64::MAX` does not cap.
    budget: u64,
    /// A buffer was dropped. The next create must poll the device first.
    needs_poll: bool,
    frame: u64,
}

/// Frames an idle buffer survives without use.
const KEEP_DETAIL_FRAMES: u64 = 16;

/// A full-float image a stage reads and a later stage, or a readback, copies.
pub const IMAGE: wgpu::BufferUsages =
    wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_DST).union(wgpu::BufferUsages::COPY_SRC);

impl Pool {
    pub fn new() -> Self {
        Self { trace: std::env::var_os("LX_PIPE_MEMORY").is_some(),
            #[cfg(feature = "gpu-memory-test")]
            hard_limit: super::device::test_card().map(|card| card - (1 << 30)),
            returns: Arc::default(), recent: Default::default(), extent: [[0; 2]; 2], detail: false, last_detail: 0,
            mixer_clarity: false,
            idle: Vec::new(), allocated: 0, peak: 0, budget: u64::MAX, needs_poll: false, frame: 0 }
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
        // Don't fill a large card with one-off sizes on the way through
        // zoom stops. Keep repeated working sets even above the soft mark.
        if self.frame != 0 && self.budget != u64::MAX {
            while self.allocated.saturating_add(bytes) > 2_900_000_000 {
                let victim = self.idle.iter().enumerate()
                    .filter(|(_, slot)| !self.recent.iter().enumerate().any(|(i, view)| {
                        if i != self.detail as usize {
                            view.iter().any(|keys| keys.contains(&slot.key))
                        } else {
                            view[1].contains(&slot.key) || view[2].contains(&slot.key)
                                || (slot.frame == self.frame && slot.key.bytes < 256 << 20)
                        }
                    }))
                    .max_by_key(|(_, slot)| (std::cmp::Reverse(slot.frame), slot.key.bytes));
                // A bigger scratch loan can have the same capacity as
                // several old planes. Under pressure keep the most recent
                // use, not every idle copy with that capacity. Back off if
                // both views are actively using the whole working set.
                let victim = victim.or_else(|| {
                    // At 45 MP the live Mixer alone crosses 4608 MiB.
                    // Evicting recent Fit and pyramid planes here makes the
                    // two views rebuild each other every instrument refresh.
                    // Cold sizes above and the device budget below still apply.
                    let soft = if self.mixer_clarity { 6144 } else { 4608 };
                    if self.allocated.saturating_add(bytes) <= soft << 20 { return None; }
                    self.idle.iter().enumerate()
                        .filter(|(_, slot)| slot.frame < self.frame || !self.recent.iter().any(|view|
                            view.iter().filter(|keys| keys.contains(&slot.key)).count() >= 2))
                        .max_by_key(|(_, slot)| (std::cmp::Reverse(slot.frame), slot.key.bytes))
                });
                let Some((i, _)) = victim else { break };
                let slot = self.idle.swap_remove(i);
                self.release(slot.key.bytes);
            }
        }
        self.evict_until(bytes);
        let wait = self.needs_poll;
        self.needs_poll = false;
        wait
    }

    pub fn alloc(&mut self, device: &wgpu::Device, label: &str, bytes: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let key = Key { bytes, usage: usage.bits() };
        self.remember(key);
        if let Some(i) = self.idle.iter().position(|slot| slot.key == key) {
            return self.idle.swap_remove(i).buffer;
        }
        #[cfg(feature = "gpu-memory-test")]
        if let Some(limit) = self.hard_limit {
            let requested = self.allocated.saturating_add(bytes);
            if requested > limit {
                eprintln!("lx-card OOM requested={requested} limit={limit} live={} idle={}", self.steady(), self.idle_bytes());
                super::allocation::stop(super::allocation::Failure::Memory, Some(label));
            }
        }
        let buffer = device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes,
            usage,
            mapped_at_creation: false,
        });
        self.allocated += bytes;
        self.peak = self.peak.max(self.allocated);
        buffer
    }

    /// The smallest idle buffer that holds `bytes`. The caller only reads and
    /// writes the leading `bytes`, and recycles the buffer at its own size.
    pub fn take_at_least(&mut self, bytes: u64, usage: wgpu::BufferUsages) -> Option<wgpu::Buffer> {
        let i = self.idle.iter().enumerate()
            .filter(|(_, slot)| slot.key.usage == usage.bits() && slot.key.bytes >= bytes)
            .min_by_key(|(_, slot)| slot.key.bytes)?.0;
        let slot = self.idle.swap_remove(i);
        self.remember(slot.key);
        Some(slot.buffer)
    }

    fn remember(&mut self, key: Key) {
        if self.frame != 0 {
            let keys = &mut self.recent[self.detail as usize][0];
            if !keys.contains(&key) { keys.push(key); }
        }
    }

    // The camera ROI changes before the graph's output extent does. Stop
    // protecting the previous zoom's planes before the new demosaic.
    pub(super) fn begin_extent(&mut self, width: u32, height: u32) {
        let i = self.detail as usize;
        if self.extent[i] != [width, height] {
            self.extent[i] = [width, height];
            self.recent[i][1].clear();
            self.recent[i][2].clear();
        }
    }

    pub fn recycle(&mut self, buffer: wgpu::Buffer, bytes: u64, usage: wgpu::BufferUsages) {
        self.idle.push(Idle {
            key: Key { bytes, usage: usage.bits() },
            buffer,
            frame: self.frame,
        });
        self.evict_until(0);
        if self.trace {
            eprintln!("lx-memory return {bytes} allocated={} idle={}", self.allocated, self.idle_bytes());
        }
    }

    /// A new frame starts. Buffers that no recent frame used go, so the planes
    /// of a zoomed view do not outlive a return to Fit for long.
    pub fn next_frame(&mut self) {
        self.frame += 1;
        if self.detail {
            self.last_detail = self.frame;
        } else if self.frame - self.last_detail > KEEP_DETAIL_FRAMES {
            for keys in &mut self.recent[1] { keys.clear(); }
        }
        let view = &mut self.recent[self.detail as usize];
        view.rotate_right(1);
        view[0].clear();
        let before = self.idle_bytes();
        self.idle.retain(|slot| slot.frame + 2 >= self.frame ||
            self.recent.iter().flatten().any(|keys| keys.contains(&slot.key)));
        self.release(before - self.idle_bytes());
        let mut returned = self.returns.lock().unwrap();
        for buffer in returned.drain(..) {
            let bytes = buffer.size();
            self.allocated += bytes;
            self.idle.push(Idle { key: Key { bytes, usage: IMAGE.bits() }, buffer, frame: self.frame });
        }
        drop(returned);
        self.evict_until(0);
        self.peak = self.peak.max(self.allocated);
    }

    pub(super) fn snapshot(&mut self, buffer: wgpu::Buffer) -> Snapshot {
        self.transfer_out(buffer.size());
        Snapshot { buffer, returns: Arc::downgrade(&self.returns) }
    }

    /// Whether a capped pool may hold the planes of two picture sizes at once.
    /// The small budget, meant for small or unknown cards, may not.
    pub fn roomy(&self) -> bool {
        self.budget >= crate::gpu::SMALL_BUDGET && self.budget != u64::MAX
    }

    /// Destroy idle buffers. Held buffers stay, and stay in [`Self::allocated`].
    pub fn drop_idle(&mut self) {
        self.returns.lock().unwrap().clear();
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

    /// Drop the longest unused idle buffers, the largest of them first, until `allocated + incoming` fits the budget.
    fn evict_until(&mut self, incoming: u64) {
        if self.budget == u64::MAX {
            return;
        }
        while self.allocated.saturating_add(incoming) > self.budget {
            let Some(big) = self.idle.iter().enumerate().max_by_key(|(_, slot)|
                (std::cmp::Reverse(slot.frame), slot.key.bytes)) else {
                break;
            };
            let i = big.0;
            let slot = self.idle.swap_remove(i);
            self.release(slot.key.bytes);
        }
    }

    /// Transfer a live allocation to an external cache. No buffer was
    /// destroyed, so this must not force a queue wait on the next alloc.
    pub(super) fn transfer_out(&mut self, bytes: u64) {
        self.allocated -= bytes;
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
