//! Shared raw buffers for pixel-independent ColorEqual loops.
//!
//! Each worker writes a disjoint index range. The IIR Gaussian keeps that
//! contract by column or row: one worker owns one column (or one row) and
//! walks it in the serial recurrence order.

pub(crate) struct SyncBuf {
    ptr: *mut f32,
    len: usize,
}

unsafe impl Sync for SyncBuf {}
unsafe impl Send for SyncBuf {}

impl SyncBuf {
    pub(crate) fn from_mut(buf: &mut [f32]) -> Self {
        Self { ptr: buf.as_mut_ptr(), len: buf.len() }
    }

    /// SAFETY: the caller writes only indices that no other worker writes.
    pub(crate) unsafe fn write(&self) -> &mut [f32] {
        std::slice::from_raw_parts_mut(self.ptr, self.len)
    }

    /// SAFETY: used only while no worker is writing this buffer.
    pub(crate) unsafe fn read(&self) -> &[f32] {
        std::slice::from_raw_parts(self.ptr, self.len)
    }
}
