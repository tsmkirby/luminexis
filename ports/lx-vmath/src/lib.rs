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
pub mod lanes;
#[doc(hidden)]
pub mod testing;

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
