//! UCRT math, the four imports `libtoneequal.dll` tail-calls, plus the SSE comparisons it uses.
//!
//! `objdump -p libtoneequal.dll` lists, from `api-ms-win-crt-math-l1-1-0.dll`, exactly
//! `exp2f`, `expf`, `log2f`, `powf`, and — hidden in the same table — `cbrtf`, which
//! `luminance_mask._omp_fn.6` calls directly. Everything else the module needs is either an SSE
//! instruction or inlined:
//!
//! - `sqrtf` is `sqrtss`, which is correctly rounded, so Rust's `f32::sqrt` is the same value;
//! - `fabsf` is `andps 0x7fffffff`;
//! - `fminf`/`fmaxf` are `minss`/`maxss`, whose unordered-result rule (return the second
//!   operand) is *not* `f32::min`/`f32::max`, so [`minss`]/[`maxss`] spell it out;
//! - `floorf` in `quantize` is inlined as truncate-then-step-down; it lives in
//!   `guided.rs` because only the filters use it, and the filters are compiled from source.
//!
//! `expf`, `exp2f`, `log2f` and `powf` are called straight out of UCRT: Rust's `f32::exp`
//! is a different polynomial and does not agree to the last bit, which the correction LUT would
//! notice (it sums eight of them into a gain that is later rounded to a LUT index).

#[link(name = "ucrt")]
unsafe extern "C" {
    #[link_name = "expf"]
    fn c_expf(x: f32) -> f32;
    #[link_name = "exp2f"]
    fn c_exp2f(x: f32) -> f32;
    #[link_name = "log2f"]
    fn c_log2f(x: f32) -> f32;
    #[link_name = "powf"]
    fn c_powf(x: f32, y: f32) -> f32;
    #[link_name = "cbrtf"]
    fn c_cbrtf(x: f32) -> f32;
}

#[inline]
pub fn exp(x: f32) -> f32 {
    unsafe { c_expf(x) }
}
#[inline]
pub fn exp2(x: f32) -> f32 {
    unsafe { c_exp2f(x) }
}
#[inline]
pub fn log2(x: f32) -> f32 {
    unsafe { c_log2f(x) }
}
#[inline]
pub fn pow(x: f32, y: f32) -> f32 {
    unsafe { c_powf(x, y) }
}
#[inline]
pub fn cbrt(x: f32) -> f32 {
    unsafe { c_cbrtf(x) }
}

/// `minss dst, src`: `dst < src ? dst : src`, so an unordered pair yields `src`.
///
/// Every call site in the module has the *bound* as `src` (`minss 4.0f`, `minss 0.0f`), which
/// is why a NaN value is replaced by its upper bound rather than propagating.
#[inline]
pub fn minss(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

/// `maxss dst, src`: `dst > src ? dst : src`, so an unordered pair yields `src`.
#[inline]
pub fn maxss(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

/// `fabsf` as `andps 0x7fffffff`.
#[inline]
pub fn fabs(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff)
}
