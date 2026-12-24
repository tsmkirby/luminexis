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

    /// SAFETY: no other access to this element while the reference is live.
    pub(crate) unsafe fn at(&self, index: usize) -> &mut f32 {
        unsafe { &mut *self.0[index].get() }
    }
}
