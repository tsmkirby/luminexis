//! Scope the x86 denormal mode to the calling thread.

const FLUSH_DENORMALS: u32 = 0x8040;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[must_use]
pub struct FloatMode(u32, std::marker::PhantomData<*mut ()>);

impl FloatMode {
    /// Enable flush-to-zero and denormals-are-zero until the guard drops.
    pub fn enter() -> Self {
        Self::with_denormals(FLUSH_DENORMALS)
    }

    pub(crate) fn denormals() -> u32 {
        Self::read() & FLUSH_DENORMALS
    }

    pub(crate) fn flushed_denormals() -> u32 {
        FLUSH_DENORMALS
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
impl FloatMode {
    fn read() -> u32 {
        let mut previous = 0u32;
        unsafe {
            std::arch::asm!("stmxcsr [{ptr}]", ptr = in(reg) &mut previous, options(nostack, preserves_flags));
        }
        previous
    }

    pub(crate) fn with_denormals(denormals: u32) -> Self {
        let previous = Self::read();
        let mode = (previous & !FLUSH_DENORMALS) | denormals;
        if mode != previous {
            unsafe {
                std::arch::asm!("ldmxcsr [{ptr}]", ptr = in(reg) &mode, options(nostack, preserves_flags));
            }
        }
        Self(previous, std::marker::PhantomData)
    }
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
impl Drop for FloatMode {
    fn drop(&mut self) {
        unsafe {
            std::arch::asm!("ldmxcsr [{ptr}]", ptr = in(reg) &self.0, options(nostack, preserves_flags));
        }
    }
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
#[must_use]
pub struct FloatMode;
#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
impl FloatMode {
    fn read() -> u32 {
        0
    }

    pub(crate) fn with_denormals(_: u32) -> Self {
        Self
    }
}
