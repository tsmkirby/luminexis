//! The runtime's algorithms on 256-bit vectors. All functions need AVX2 and FMA.

use crate::tables::{UCRT_EXP, UCRT_LOG_LN, UCRT_LOG_REC};
use std::arch::x86_64::*;

const NEAREST: i32 = _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC;

/// `2^(n/64) * e^r` for `p = n * ln(2)/64 + r`. `near` lanes take the
/// runtime's unfused form, which `powf` uses for bases close to one.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn exp_core(p: __m256d, near: Option<__m256d>) -> __m128 {
    let set = |v: f64| _mm256_set1_pd(v);
    let (half, one, sixth) = (set(0.5), set(1.0), set(1.0 / 6.0));
    let step = set(0.010830424696249145);
    let whole = _mm256_round_pd::<NEAREST>(_mm256_mul_pd(p, set(92.33248261689366)));
    let n = _mm256_cvtpd_epi32(whole);
    let exponent = _mm_add_epi32(_mm_srai_epi32::<6>(n), _mm_set1_epi32(127));
    let scale = _mm256_cvtps_pd(_mm_castsi128_ps(_mm_slli_epi32::<23>(exponent)));
    // SAFETY: the index is masked to the 64 table entries.
    let table = unsafe { _mm256_i32gather_pd::<8>(UCRT_EXP.as_ptr(), _mm_and_si128(n, _mm_set1_epi32(63))) };
    let r = _mm256_fnmadd_pd(whole, step, p);
    let e = _mm256_mul_pd(r, _mm256_fmadd_pd(r, _mm256_fmadd_pd(r, sixth, half), one));
    let fused = _mm256_mul_pd(_mm256_fmadd_pd(table, e, table), scale);
    let Some(near) = near else { return _mm256_cvtpd_ps(fused) };
    let r = _mm256_sub_pd(p, _mm256_mul_pd(whole, step));
    let e = _mm256_add_pd(r, _mm256_mul_pd(_mm256_mul_pd(r, r), _mm256_add_pd(half, _mm256_mul_pd(r, sixth))));
    let plain = _mm256_mul_pd(_mm256_add_pd(_mm256_mul_pd(table, e), table), scale);
    _mm256_cvtpd_ps(_mm256_blendv_pd(fused, plain, near))
}

/// Lanes whose exponent leaves the range the runtime handles with tables.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn outside(p: __m256d) -> i32 {
    let low = _mm256_cmp_pd::<_CMP_NGE_UQ>(p, _mm256_set1_pd(-86.0));
    let high = _mm256_cmp_pd::<_CMP_NLE_UQ>(p, _mm256_set1_pd(88.0));
    _mm256_movemask_pd(_mm256_or_pd(low, high))
}

/// The logarithm of four positive normal bases as `powf` takes it, and the
/// lanes close to one if there are any.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn ln4(x: __m128) -> (__m256d, Option<__m256d>) {
    let set = |v: f64| _mm256_set1_pd(v);
    let (half, one) = (set(0.5), set(1.0));
    let bits = _mm_castps_si128(x);

    // Bases within 1/16 of one: a series in d / (d + 2).
    let d = _mm256_sub_pd(_mm256_cvtps_pd(x), one);
    let near = _mm256_cmp_pd::<_CMP_LT_OQ>(_mm256_andnot_pd(set(-0.0), d), set(0.0625));

    // Every other base: a 256-step table of reciprocals and logarithms.
    let fraction = _mm_and_si128(bits, _mm_set1_epi32(0x007f_ffff));
    let k = _mm_srli_epi32::<15>(_mm_add_epi32(fraction, _mm_set1_epi32(0x4000)));
    let f = _mm256_cvtps_pd(_mm_castsi128_ps(_mm_or_si128(fraction, _mm_set1_epi32(0x3f00_0000))));
    let knot = _mm256_add_pd(half, _mm256_mul_pd(_mm256_cvtepi32_pd(k), set(0.001953125)));
    // SAFETY: k is at most 256 and both tables hold 257 entries.
    let (reciprocal, ln_knot) = unsafe {
        (_mm256_i32gather_pd::<8>(UCRT_LOG_REC.as_ptr(), k), _mm256_i32gather_pd::<8>(UCRT_LOG_LN.as_ptr(), k))
    };
    let r = _mm256_mul_pd(_mm256_sub_pd(knot, f), reciprocal);
    let tail = _mm256_mul_pd(r, _mm256_fmadd_pd(r, _mm256_fmadd_pd(r, set(1.0 / 3.0), half), one));
    let e = _mm256_cvtepi32_pd(_mm_sub_epi32(_mm_srli_epi32::<23>(bits), _mm_set1_epi32(127)));
    let mut ln = _mm256_sub_pd(_mm256_add_pd(_mm256_mul_pd(e, set(0.693_147_180_559_945_3)), ln_knot), tail);

    let any_near = _mm256_movemask_pd(near) != 0;
    if any_near {
        let t = _mm256_div_pd(d, _mm256_add_pd(d, set(2.0)));
        let u = _mm256_mul_pd(set(2.0), t);
        let u2 = _mm256_mul_pd(u, u);
        let u3 = _mm256_mul_pd(u, u2);
        let u7 = _mm256_mul_pd(_mm256_mul_pd(u2, u2), u3);
        let a = _mm256_mul_pd(_mm256_add_pd(set(0.08333333333333179),
            _mm256_mul_pd(set(0.012500000003771751), u2)), u3);
        let b = _mm256_mul_pd(_mm256_add_pd(set(0.0022321399879194482),
            _mm256_mul_pd(set(0.0004348877777076146), u2)), u7);
        let series = _mm256_add_pd(d, _mm256_sub_pd(_mm256_add_pd(a, b), _mm256_mul_pd(d, t)));
        ln = _mm256_blendv_pd(ln, series, near);
    }
    (ln, any_near.then_some(near))
}

/// Four lanes of `powf` from the logarithm, and the lanes left out.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn pow4((ln, near): (__m256d, Option<__m256d>), y: __m256d) -> (__m128, i32) {
    let p = _mm256_mul_pd(y, ln);
    (exp_core(p, near), outside(p))
}

#[inline]
#[target_feature(enable = "avx2,fma")]
pub(crate) fn halves(x: __m256) -> (__m128, __m128) {
    (_mm256_castps256_ps128(x), _mm256_extractf128_ps::<1>(x))
}

#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
pub(crate) fn runtime_lanes(x: __m256, done: __m256, lanes: i32, mut f: impl FnMut(f32) -> f32) -> __m256 {
    let (mut from, mut to) = ([0.0_f32; 8], [0.0_f32; 8]);
    // SAFETY: both arrays hold eight floats.
    unsafe {
        _mm256_storeu_ps(from.as_mut_ptr(), x);
        _mm256_storeu_ps(to.as_mut_ptr(), done);
        for lane in 0..8 {
            if lanes >> lane & 1 == 1 {
                to[lane] = f(from[lane]);
            }
        }
        _mm256_loadu_ps(to.as_ptr())
    }
}

/// `f32::powf` on each lane, for one exponent.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn powf(x: __m256, y: f32) -> __m256 {
    if y == 1.0 {
        return x;
    }
    let bits = _mm256_castps_si256(x);
    let below = _mm256_cmpgt_epi32(_mm256_set1_epi32(0x0080_0000), bits);
    let above = _mm256_cmpgt_epi32(bits, _mm256_set1_epi32(0x7f7f_ffff));
    let mut left = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_or_si256(below, above)));
    if y == 0.0 || !y.is_finite() {
        left = 0xff;
    }
    let exponent = _mm256_set1_pd(f64::from(y));
    let (low, high) = halves(x);
    let ((low, out_low), (high, out_high)) = (pow4(ln4(low), exponent), pow4(ln4(high), exponent));
    let mut done = _mm256_set_m128(high, low);
    left |= out_low | out_high << 4;
    if left != 0 {
        if y > 0.0 && y.is_finite() {
            // Black pixels are common. A positive power of +0 is +0.
            let zero = _mm256_castsi256_ps(_mm256_cmpeq_epi32(bits, _mm256_setzero_si256()));
            done = _mm256_andnot_ps(zero, done);
            left &= !_mm256_movemask_ps(zero);
        }
        if left != 0 {
            return runtime_lanes(x, done, left, |v| v.powf(y));
        }
    }
    done
}

/// [`powf`] with a positive exponent and with the same one below zero. The
/// logarithm is half of the work and serves both.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn powf_both(x: __m256, y: f32) -> (__m256, __m256) {
    let bits = _mm256_castps_si256(x);
    let below = _mm256_cmpgt_epi32(_mm256_set1_epi32(0x0080_0000), bits);
    let above = _mm256_cmpgt_epi32(bits, _mm256_set1_epi32(0x7f7f_ffff));
    let special = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_or_si256(below, above)));
    let (low, high) = halves(x);
    let (low, high) = (ln4(low), ln4(high));
    let (up, down) = (_mm256_set1_pd(f64::from(y)), _mm256_set1_pd(-f64::from(y)));
    let ((up_low, out0), (up_high, out1)) = (pow4(low, up), pow4(high, up));
    let ((down_low, out2), (down_high, out3)) = (pow4(low, down), pow4(high, down));
    if special | out0 | out1 | out2 | out3 != 0 || !(y > 0.0 && y.is_finite() && y != 1.0) {
        return (powf(x, y), powf(x, -y));
    }
    (_mm256_set_m128(up_high, up_low), _mm256_set_m128(down_high, down_low))
}

/// `f32::exp` on each lane.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn exp(x: __m256) -> __m256 {
    let (low, high) = halves(x);
    let (low, high) = (_mm256_cvtps_pd(low), _mm256_cvtps_pd(high));
    let done = _mm256_set_m128(exp_core(high, None), exp_core(low, None));
    let left = outside(low) | outside(high) << 4;
    if left != 0 {
        return runtime_lanes(x, done, left, f32::exp);
    }
    done
}

/// `f32::hypot` on each lane: the f64 square root of the exact squares' sum.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn hypot(x: __m256, y: __m256) -> __m256 {
    let half = |x: __m128, y: __m128| {
        let (x, y) = (_mm256_cvtps_pd(x), _mm256_cvtps_pd(y));
        _mm256_cvtpd_ps(_mm256_sqrt_pd(_mm256_add_pd(_mm256_mul_pd(x, x), _mm256_mul_pd(y, y))))
    };
    let ((x0, x1), (y0, y1)) = (halves(x), halves(y));
    let done = _mm256_set_m128(half(x1, y1), half(x0, y0));
    let unordered = _mm256_movemask_ps(_mm256_cmp_ps::<_CMP_UNORD_Q>(done, done));
    if unordered != 0 {
        // The runtime decides which NaN to return, and hypot(inf, NaN) is inf.
        let mut other = [0.0_f32; 8];
        // SAFETY: the array holds eight floats.
        unsafe { _mm256_storeu_ps(other.as_mut_ptr(), y) };
        let mut lanes = (0..8).filter(|lane| unordered >> lane & 1 == 1);
        return runtime_lanes(x, done, unordered, |x| x.hypot(other[lanes.next().unwrap_or(0)]));
    }
    done
}

/// `cbrtf` on each lane: a rational first guess and one Newton-like step in f32.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn cbrt(x: __m256) -> __m256 {
    let set = |v: f32| _mm256_set1_ps(v);
    let bit = |v: u32| _mm256_set1_ps(f32::from_bits(v));
    let int = |v: i32| _mm256_set1_epi32(v);
    let bits = _mm256_castps_si256(x);
    let below = _mm256_cmpgt_epi32(int(0x0080_0000), bits);
    let above = _mm256_cmpgt_epi32(bits, int(0x7f7f_ffff));
    let left = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_or_si256(below, above)));

    // x = m * 8^q with m in (1/8, 1], and q = ceil(e / 3).
    let e = _mm256_sub_epi32(_mm256_srai_epi32::<23>(bits), int(126));
    let q = _mm256_srai_epi32::<17>(_mm256_mullo_epi32(_mm256_add_epi32(e, int(302)), int(43691)));
    let q = _mm256_sub_epi32(q, int(100));
    let triple = _mm256_add_epi32(q, _mm256_add_epi32(q, q));
    let exponent = _mm256_slli_epi32::<23>(_mm256_sub_epi32(_mm256_add_epi32(int(126), e), triple));
    let m = _mm256_castsi256_ps(_mm256_or_si256(_mm256_and_si256(bits, int(0x007f_ffff)), exponent));

    let a = _mm256_add_ps(_mm256_mul_ps(m, bit(0x3e79_a416)), bit(0x3f75_4413));
    let c = _mm256_add_ps(_mm256_mul_ps(a, m), bit(0x3da1_a0cf));
    let guess = _mm256_div_ps(c, _mm256_add_ps(m, bit(0x3e8f_2a5a)));
    let d = _mm256_add_ps(_mm256_mul_ps(guess, guess), _mm256_div_ps(_mm256_mul_ps(set(0.5), m), guess));
    let r = _mm256_mul_ps(_mm256_add_ps(guess, _mm256_div_ps(_mm256_mul_ps(set(1.5), m), d)), set(0.5));
    let done = _mm256_castsi256_ps(_mm256_add_epi32(_mm256_castps_si256(r), _mm256_slli_epi32::<23>(q)));
    if left != 0 {
        return runtime_lanes(x, done, left, f32::cbrt);
    }
    done
}

/// Compare with this machine's runtime, once per process.
#[target_feature(enable = "avx2,fma")]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn matches_runtime() -> bool {
    let load = |v: &[f32; 8]| unsafe { _mm256_loadu_ps(v.as_ptr()) };
    let same = |got: __m256, want: [f32; 8]| {
        let equal = _mm256_cmpeq_epi32(_mm256_castps_si256(got), _mm256_castps_si256(load(&want)));
        _mm256_movemask_epi8(equal) == -1
    };
    crate::tables::HARD_POW.iter().all(|&(y, x)| {
        let (y, x) = (f32::from_bits(y), x.map(f32::from_bits));
        same(powf(load(&x), y), x.map(|x| x.powf(y)))
    }) && crate::tables::HARD_EXP.iter().all(|x| {
        let x = x.map(f32::from_bits);
        same(exp(load(&x)), x.map(f32::exp))
    }) && (0..64_u32).all(|i| {
        let at = |k: u32| std::array::from_fn(|lane| {
            let seed = (i * 16 + lane as u32 * 2 + k).wrapping_mul(0x9e37_79b9);
            f32::from_bits(0x3a00_0000 + (seed >> 5))
        });
        let (x, y): ([f32; 8], [f32; 8]) = (at(0), at(1));
        same(hypot(load(&x), load(&y)), std::array::from_fn(|lane| x[lane].hypot(y[lane])))
            && same(cbrt(load(&x)), x.map(f32::cbrt))
    })
}
