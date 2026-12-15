//! Packed RCD tile bodies. Every vector lane represents one site in increasing column order.

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod sse_rcp;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod x86;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) use x86::Kernel;

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
#[derive(Clone, Copy)]
pub(crate) struct Kernel;

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
impl Kernel {
    pub(crate) fn detect() -> Option<Self> {
        None
    }
}
