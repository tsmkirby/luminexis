//! CPU-specific reciprocal estimates are enabled only if every oracle table bin agrees.

#[cfg(target_arch = "x86")]
use core::arch::x86::*;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;
use std::sync::OnceLock;

/// # Safety
/// The caller must establish SSE support. For oracle parity it must also verify the table.
#[inline(always)]
pub(super) unsafe fn packed(value: __m128) -> __m128 {
    _mm_rcp_ps(value)
}

/// # Safety
/// The caller must establish SSE support.
#[target_feature(enable = "sse")]
unsafe fn verify() -> bool {
    // rcpps indexes the exponent and top 11 bits of the mantissa. Compare one
    // representative from each bin, including the largest normal exponents.
    for exponent in 1..=254 {
        for mantissa in (0..2048).step_by(4) {
            let input = core::array::from_fn::<_, 4, _>(|lane| {
                f32::from_bits((exponent << 23) | ((mantissa + lane as u32) << 12))
            });
            let mut result = [0.0; 4];
            _mm_storeu_ps(result.as_mut_ptr(), packed(_mm_loadu_ps(input.as_ptr())));
            if input
                .into_iter()
                .zip(result)
                .any(|(x, r)| r.to_bits() != crate::rcp_table::rcpss_pos(x).to_bits())
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn verified() -> bool {
    static VERIFIED: OnceLock<bool> = OnceLock::new();
    *VERIFIED.get_or_init(|| {
        // SAFETY: SSE is architectural on x86_64, and checked at runtime on x86.
        std::is_x86_feature_detected!("sse") && unsafe { verify() }
    })
}
