//! Shared raw buffers for pixel-independent ColorEqual loops.
//!
//! Each worker writes a disjoint index range. The IIR Gaussian keeps that
//! contract by column or row: one worker owns one column (or one row) and
//! walks it in the serial recurrence order.

pub(crate) struct SyncBuf<'a>(&'a [std::cell::UnsafeCell<f32>]);

// All access requires the caller to own the indexed element for the pass.
unsafe impl Sync for SyncBuf<'_> {}

impl<'a> SyncBuf<'a> {
    pub(crate) fn from_mut(buf: &'a mut [f32]) -> Self {
        // SAFETY: UnsafeCell has the same layout as f32. The exclusive borrow
        // of the original slice lasts for the lifetime of this view.
        Self(unsafe { &*(buf as *mut [f32] as *const [std::cell::UnsafeCell<f32>]) })
    }

    /// The start of the buffer, for passes that own whole blocks of it.
    pub(crate) fn ptr(&self) -> *mut f32 { self.0.as_ptr() as *mut f32 }

    /// SAFETY: no other access to this element while the reference is live.
    pub(crate) unsafe fn at(&self, index: usize) -> &mut f32 {
        unsafe { &mut *self.0[index].get() }
    }
}

/// Buffers of one `process` call. Mapping fresh memory for each filter step
/// took longer than most of the steps, so a finished buffer is used again.
pub struct Scratch {
    capacity: usize,
    free: Vec<Vec<f32>>,
}

impl Scratch {
    /// `capacity` is the largest length that will be asked for.
    pub fn new(capacity: usize) -> Self {
        Self { capacity, free: Vec::new() }
    }

    /// `len` values left over from earlier use. The caller overwrites them all.
    pub fn take(&mut self, len: usize) -> Vec<f32> {
        let mut buf = self.free.pop().unwrap_or_else(|| vec![0.0; self.capacity.max(len)]);
        buf.resize(len, 0.0);
        buf
    }

    pub fn give(&mut self, buf: Vec<f32>) {
        self.free.push(buf);
    }
}
