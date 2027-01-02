//! Eight-lane `powf`, `expf`, `cbrtf` and `hypotf` that return exactly what the Windows
//! C runtime returns.
//!
//! The ported kernels call the C runtime for these, because darktable does, and
//! their results are fixed to the last bit. The runtime evaluates them in f64
//! with table lookups (`cbrtf` in f32). [`avx2`] repeats those steps on vectors. A lane outside
//! the range the tables cover goes to the runtime itself.
//!
//! Use [`avx2`] only when [`available`] says so. It is false on processors
//! without AVX2 and FMA (the runtime takes another path there), on other
//! systems, and when this machine's runtime disagrees with the vectors on
//! inputs that tell the known algorithm apart from any other.

#[cfg(target_arch = "x86_64")]
mod tables;
#[cfg(target_arch = "x86_64")]
pub mod avx2;
#[cfg(target_arch = "x86_64")]
pub mod angles;
#[cfg(target_arch = "x86_64")]
pub mod lanes;
#[doc(hidden)]
pub mod testing;

/// Copy past the processor's caches. For results larger than the caches: a plain
/// store reads every line of the destination before it writes it.
pub fn stream_copy(src: &[f32], dst: &mut [f32]) {
    assert_eq!(src.len(), dst.len());
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        // SAFETY: `align_to_mut` gives four-lane blocks at the alignment the store needs,
        // and `head + i * 4 + 4` stays inside `src`, which is as long as `dst`. SSE is part of x86-64.
        unsafe {
            let (first, blocks, last) = dst.align_to_mut::<__m128>();
            let (head, tail) = (first.len(), src.len() - last.len());
            first.copy_from_slice(&src[..head]);
            last.copy_from_slice(&src[tail..]);
            for (i, block) in blocks.iter_mut().enumerate() {
                _mm_stream_ps((block as *mut __m128).cast(), _mm_loadu_ps(src.as_ptr().add(head + i * 4)));
            }
            _mm_sfence();
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    dst.copy_from_slice(src);
}

/// Whether [`avx2`] may be called and reproduces this machine's C runtime.
#[inline]
pub fn available() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *OK.get_or_init(|| {
            is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
                // SAFETY: both features were detected above.
                && unsafe { avx2::matches_runtime() }
        })
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        false
    }
}

/// Whether [`mod@angles`] may be used too and reproduces this machine's C runtime.
#[inline]
pub fn angles() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        // SAFETY: `available` detected both features.
        *OK.get_or_init(|| available() && unsafe { angles::match_runtime() })
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        false
    }
}
