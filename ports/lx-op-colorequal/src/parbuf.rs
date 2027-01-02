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

/// Working memory of the filters, for one call or for the steps of a drag.
/// Mapping fresh memory for each filter step took longer than most of the
/// steps, so a finished buffer is used again.
#[derive(Default)]
pub struct Scratch {
    pixels: usize,
    capacity: usize,
    /// Buffers of one, two and four values per pixel.
    free: [Vec<Vec<f32>>; 3],
}

impl Scratch {
    pub fn new(pixels: usize) -> Self {
        Self { pixels, capacity: pixels, free: Default::default() }
    }

    /// Make this fit pictures of another size.
    pub fn resize(&mut self, pixels: usize) {
        if self.pixels != pixels {
            *self = Self::new(pixels);
        }
    }

    /// Edge tiles still use the same three allocation sizes as interior tiles.
    pub fn tile(&mut self, pixels: usize, capacity: usize) {
        if self.capacity < capacity {
            *self = Self::new(capacity);
        }
        self.pixels = pixels;
    }

    /// `len` values left over from earlier use. The caller overwrites them all.
    pub fn take(&mut self, len: usize) -> Vec<f32> {
        let Some(class) = (0..3).find(|class| len <= self.pixels << class) else {
            return vec![0.0; len];
        };
        let mut buf = self.free[class].pop().unwrap_or_else(|| vec![0.0; self.capacity << class]);
        // SAFETY: `give` only keeps buffers made above, with all of their
        // capacity initialised. Filling the grown part again would be serial
        // work over most of a picture.
        unsafe { buf.set_len(len) };
        buf
    }

    /// Return a buffer that [`Self::take`] made. Others are dropped.
    pub fn give(&mut self, buf: Vec<f32>) {
        if let Some(class) = (0..3).find(|class| buf.capacity() == self.capacity << class) {
            self.free[class].push(buf);
        }
    }
}
