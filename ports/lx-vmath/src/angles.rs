//! `atan2f`, `sinf` and `cosf` of the runtime on 256-bit vectors. All
//! functions need AVX2 and FMA, and [`crate::angles`] says whether this
//! machine's runtime agrees with them.

use crate::avx2::{halves, runtime_lanes};
use crate::tables::UCRT_ATAN;
use std::arch::x86_64::*;

/// Four lanes of `atan2f(y, x)`: smaller over larger size, then the quadrant.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn atan4(y: __m128, x: __m128) -> __m128 {
    let set = |v: f64| _mm256_set1_pd(v);
    let sign = set(-0.0);
    let (y, x) = (_mm256_cvtps_pd(y), _mm256_cvtps_pd(x));
    let (ya, xa) = (_mm256_andnot_pd(sign, y), _mm256_andnot_pd(sign, x));
    let steep = _mm256_cmp_pd::<_CMP_GT_OQ>(ya, xa);
    let (low, high) = (_mm256_min_pd(ya, xa), _mm256_max_pd(ya, xa));
    let ratio = _mm256_div_pd(low, high);

    // Above 1/16: the nearest of 256 steps and a short series.
    let c256 = set(256.0);
    let i = _mm256_cvttpd_epi32(_mm256_fmadd_pd(ratio, c256, set(0.5)));
    let k = _mm_max_epi32(_mm_sub_epi32(i, _mm_set1_epi32(16)), _mm_setzero_si128());
    let k = _mm_min_epi32(k, _mm_set1_epi32(240));
    // SAFETY: the index is limited to the 241 entries.
    let knot = unsafe { _mm256_i32gather_pd::<8>(UCRT_ATAN.as_ptr(), k) };
    let i = _mm256_cvtepi32_pd(i);
    let s = _mm256_div_pd(
        _mm256_fmsub_pd(low, c256, _mm256_mul_pd(i, high)),
        _mm256_fmadd_pd(low, i, _mm256_mul_pd(high, c256)),
    );
    let cube = _mm256_mul_pd(_mm256_mul_pd(s, s), s);
    let mut angle = _mm256_fnmadd_pd(cube, set(0.33333333333224097), _mm256_add_pd(s, knot));

    // Up to 1/16: a longer series. Below 1e-4: the ratio itself.
    let flat = _mm256_cmp_pd::<_CMP_LE_OQ>(ratio, set(0.0625));
    if _mm256_movemask_pd(flat) != 0 {
        let t = _mm256_mul_pd(ratio, ratio);
        let c = _mm256_fnmadd_pd(t, set(0.1428571356180717), set(0.19999999999393223));
        let c = _mm256_fnmadd_pd(t, c, set(0.3333333333333317));
        let series = _mm256_fnmadd_pd(_mm256_mul_pd(t, ratio), c, ratio);
        let tiny = _mm256_cmp_pd::<_CMP_LT_OQ>(ratio, set(0.0001));
        angle = _mm256_blendv_pd(angle, _mm256_blendv_pd(series, ratio, tiny), flat);
    }
    angle = _mm256_blendv_pd(angle, _mm256_sub_pd(set(std::f64::consts::FRAC_PI_2), angle), steep);
    angle = _mm256_blendv_pd(angle, _mm256_sub_pd(set(std::f64::consts::PI), angle), x);
    _mm256_cvtpd_ps(_mm256_xor_pd(angle, _mm256_and_pd(y, sign)))
}

/// `f32::atan2` on each lane.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn atan2(y: __m256, x: __m256) -> __m256 {
    // The runtime treats zeros, infinities and very different exponents apart.
    let int = |v: i32| _mm256_set1_epi32(v);
    let exponent = |v: __m256| _mm256_and_si256(_mm256_srli_epi32::<23>(_mm256_castps_si256(v)), int(255));
    let (ey, ex) = (exponent(y), exponent(x));
    let bad = |e: __m256i| _mm256_or_si256(_mm256_cmpeq_epi32(e, int(0)), _mm256_cmpeq_epi32(e, int(255)));
    let gap = _mm256_sub_epi32(ey, ex);
    let wide = _mm256_or_si256(_mm256_cmpgt_epi32(gap, int(26)), _mm256_cmpgt_epi32(int(-13), gap));
    let left = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_or_si256(wide, _mm256_or_si256(bad(ey), bad(ex)))));
    let ((y0, y1), (x0, x1)) = (halves(y), halves(x));
    let done = _mm256_set_m128(atan4(y1, x1), atan4(y0, x0));
    if left != 0 {
        let mut other = [0.0_f32; 8];
        // SAFETY: the array holds eight floats.
        unsafe { _mm256_storeu_ps(other.as_mut_ptr(), x) };
        let mut lanes = (0..8).filter(|lane| left >> lane & 1 == 1);
        return runtime_lanes(y, done, left, |y| y.atan2(other[lanes.next().unwrap_or(0)]));
    }
    done
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn sin_cos4(x: __m128) -> (__m128, __m128) {
    let set = |v: f64| _mm256_set1_pd(v);
    let sign = set(-0.0);
    let x = _mm256_cvtps_pd(x);
    let size = _mm256_andnot_pd(sign, x);
    // Quarter turns. The runtime compares with the f32 next to pi / 4.
    let turns = _mm256_cvttpd_epi32(_mm256_fmadd_pd(size, set(0.6366197723675814), set(0.5)));
    let direct = _mm256_cmp_pd::<_CMP_LE_OQ>(size, set(std::f32::consts::FRAC_PI_4 as f64));
    let n = _mm256_andnot_pd(direct, _mm256_cvtepi32_pd(turns));
    let turns = _mm256_cvttpd_epi32(n);
    let r = _mm256_sub_pd(_mm256_fnmadd_pd(n, set(1.5707963267341256), size),
        _mm256_mul_pd(n, set(6.077100506506192e-11)));
    let s = _mm256_mul_pd(r, r);
    let p = _mm256_fmadd_pd(s, set(2.7557319223985893e-06), set(-0.0001984126984126984));
    let p = _mm256_fmadd_pd(p, s, set(0.008333333333333333));
    let p = _mm256_fmadd_pd(p, s, set(-0.16666666666666666));
    let sine = _mm256_fmadd_pd(p, _mm256_mul_pd(r, s), r);
    let q = _mm256_fmadd_pd(s, set(-2.755731922398589e-07), set(2.4801587301587298e-05));
    let q = _mm256_fmadd_pd(q, s, set(-0.0013888888888888887));
    let q = _mm256_fmadd_pd(q, s, set(0.041666666666666664));
    let cosine = _mm256_fmadd_pd(q, _mm256_mul_pd(s, s), _mm256_sub_pd(set(1.0), _mm256_mul_pd(s, set(0.5))));
    let turns = _mm256_cvtepi32_epi64(turns);
    let odd = _mm256_castsi256_pd(_mm256_slli_epi64::<63>(turns));
    let second = |v: __m256i| _mm256_and_pd(_mm256_castsi256_pd(_mm256_slli_epi64::<62>(v)), sign);
    let sine_sign = _mm256_xor_pd(second(turns), _mm256_and_pd(x, sign));
    let cosine_sign = second(_mm256_add_epi64(turns, _mm256_set1_epi64x(1)));
    (_mm256_cvtpd_ps(_mm256_xor_pd(_mm256_blendv_pd(sine, cosine, odd), sine_sign)),
     _mm256_cvtpd_ps(_mm256_xor_pd(_mm256_blendv_pd(cosine, sine, odd), cosine_sign)))
}

/// `f32::sin` and `f32::cos` on each lane.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn sin_cos(x: __m256) -> (__m256, __m256) {
    let size = _mm256_andnot_ps(_mm256_set1_ps(-0.0), x);
    // Below 2^-7 the runtime has shorter series. Huge angles are not worth a path.
    let fits = _mm256_and_ps(_mm256_cmp_ps::<_CMP_GE_OQ>(size, _mm256_set1_ps(0.0078125)),
        _mm256_cmp_ps::<_CMP_LT_OQ>(size, _mm256_set1_ps(65536.0)));
    let left = _mm256_movemask_ps(fits) ^ 0xff;
    let (x0, x1) = halves(x);
    let ((s0, c0), (s1, c1)) = (sin_cos4(x0), sin_cos4(x1));
    let (sine, cosine) = (_mm256_set_m128(s1, s0), _mm256_set_m128(c1, c0));
    if left != 0 {
        return (runtime_lanes(x, sine, left, f32::sin), runtime_lanes(x, cosine, left, f32::cos));
    }
    (sine, cosine)
}

/// Compare with this machine's runtime, once per process. A runtime with
/// other series rounds some of this many values differently.
#[target_feature(enable = "avx2,fma")]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn match_runtime() -> bool {
    // SAFETY: the arrays hold eight floats.
    let load = |v: &[f32; 8]| unsafe { _mm256_loadu_ps(v.as_ptr()) };
    let same = |got: __m256, want: [f32; 8]| {
        let equal = _mm256_cmpeq_epi32(_mm256_castps_si256(got), _mm256_castps_si256(load(&want)));
        _mm256_movemask_epi8(equal) == -1
    };
    (0..8192_u32).all(|i| {
        let at = |k: u32| std::array::from_fn(|lane| {
            let seed = (i * 16 + lane as u32 * 2 + k).wrapping_mul(0x9e37_79b9);
            (seed as f32 / u32::MAX as f32 - 0.5) * 7.0
        });
        let (x, y): ([f32; 8], [f32; 8]) = (at(0), at(1));
        let (sine, cosine) = sin_cos(load(&x));
        same(sine, x.map(f32::sin)) && same(cosine, x.map(f32::cos))
            && same(atan2(load(&y), load(&x)), std::array::from_fn(|lane| y[lane].atan2(x[lane])))
    })
}
