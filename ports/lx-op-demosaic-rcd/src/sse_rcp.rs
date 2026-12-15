//! Narrow x86 SSE reciprocal access for the CPU RCD path.
//!
//! The only unsafe operations are the architecture intrinsics, with SSE guaranteed on x86_64
//! and runtime detected on 32-bit x86. A one-time exhaustive check of the reciprocal table's
//! exponent/mantissa bins decides whether the hardware instruction is safe to use on this CPU.

use std::sync::OnceLock;

static VERIFIED: OnceLock<bool> = OnceLock::new();

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn hardware_supported() -> bool {
    #[cfg(target_arch = "x86")]
    {
        std::is_x86_feature_detected!("sse")
    }
    #[cfg(target_arch = "x86_64")]
    {
        true
    }
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
fn hardware_supported() -> bool {
    false
}

#[cfg(target_arch = "x86")]
#[target_feature(enable = "sse")]
#[inline(always)]
unsafe fn rcp_ss(value: f32) -> f32 {
    use core::arch::x86::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
    _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(value)))
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn rcp_ss(value: f32) -> f32 {
    use core::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
    _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(value)))
}

fn verify() -> bool {
    if !hardware_supported() {
        return false;
    }
    // One representative from every positive normal exponent and every 11-bit mantissa bucket.
    // rcpps truncates to precisely these bits; varying lower bits cannot change its table entry.
    for exponent in 1..=254u32 {
        for mantissa in 0..2048u32 {
            let value = f32::from_bits((exponent << 23) | (mantissa << 12));
            // SAFETY: SSE availability was established above; x86_64 always provides SSE.
            let hardware = unsafe { rcp_ss(value) };
            if hardware.to_bits() != crate::rcp_table::rcpss_pos(value).to_bits() {
                return false;
            }
        }
    }
    true
}

/// Whether this CPU's SSE reciprocal estimate matches the shipped table in every table bin.
pub(crate) fn verified() -> bool {
    *VERIFIED.get_or_init(verify)
}

/// Get the hardware reciprocal estimate after the equivalence proof, or the portable table value.
#[inline(always)]
pub(crate) fn reciprocal(value: f32) -> f32 {
    if verified() {
        // SAFETY: `verified()` only succeeds after runtime SSE detection and exact table proof.
        unsafe { rcp_ss(value) }
    } else {
        crate::rcp_table::rcpss_pos(value)
    }
}
