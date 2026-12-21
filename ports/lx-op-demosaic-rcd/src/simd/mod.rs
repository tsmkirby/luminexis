//! Packed RCD and LMMSE tile passes. Vector lanes represent sites in increasing column order.

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod sse_rcp;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod x86;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) use x86::Kernel;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) use x86::{lmmse_estimate_row, lmmse_low_pass_row};

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
#[derive(Clone, Copy)]
pub(crate) struct Kernel;

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
impl Kernel {
    pub(crate) fn detect() -> Option<Self> {
        None
    }

    pub(crate) fn reciprocal(self, value: f32) -> f32 {
        crate::lmmse::refine_reciprocal(value)
    }
}
