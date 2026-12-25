//! The first and the last pixel loop of `process`, eight pixels at a time. The
//! formulas are those of [`crate::ucs`], operation by operation, so the bits
//! are the same. The scalar loops remain for the rest of a band, for other
//! processors and as the reference of the tests.

use crate::crt::{DT_2PI_F, FLT_MIN, LUT_ELEM, M_PI_F, NORM_MIN};
use crate::ucs::*;
use lx_vmath::lanes::*;
use std::arch::x86_64::*;

const _: () = assert!(LUT_ELEM.is_power_of_two() && DT_2PI_F > M_PI_F);

#[inline(always)]
fn dot(v: [F; 3], row: &[f32; 4]) -> F { (v[0] * row[0] + v[2] * row[2]) + v[1] * row[1] }

#[inline(always)]
fn clampf(a: F, mn: f32, mx: f32) -> F { pick(a.ge(f(mn)), pick(a.le(f(mx)), a, f(mx)), f(mn)) }

#[inline(always)]
fn safe_div(v: F) -> F { pick(v.ge(f(0.0)), max(f(FLT_MIN), v), min(f(-FLT_MIN), v)) }

/// Saturation, UV and L* of whole groups of eight pixels. Returns the pixels done.
///
/// SAFETY: requires [`lx_vmath::available`].
#[target_feature(enable = "avx2,fma")]
pub unsafe fn enter(src: &[f32], matrix: &[[f32; 4]; 4], saturation: &mut [f32], uv: &mut [f32], l: &mut [f32]) -> usize {
    let d65 = [0.31271f64 as f32, 0.32902f64 as f32];
    let groups = src.len() / 32;
    let outputs = saturation.chunks_exact_mut(8).zip(uv.chunks_exact_mut(16)).zip(l.chunks_exact_mut(8));
    for (pixels, ((saturation, uv), l)) in src.chunks_exact(32).zip(outputs) {
        let [r, g, b, _] = load(pixels.try_into().unwrap());
        let dmin = fmin(fmin(r, g), b);
        let dmax = fmax(fmax(r, g), b);
        let delta = dmax - dmin;
        let sat = pick(dmax.gt(f(NORM_MIN)).and(delta.gt(f(NORM_MIN))), delta / dmax, f(0.0));
        let [x, y, z] = [0, 1, 2].map(|i| max(dot([r, g, b], &matrix[i]), f(0.0)));
        let sum = (x + y) + z;
        let some = sum.gt(f(0.0));
        let (cx, cy) = (pick(some, x / sum, f(d65[0])), pick(some, y / sum, f(d65[1])));
        let uvd = |c: usize| (X_FACTORS[c] * cx + Y_FACTORS[c] * cy) + OFFSETS[c];
        let div = safe_div(uvd(2));
        let star = |c: usize| {
            let v = uvd(c) / div;
            UV_FACTORS[c] * v / (v.abs() + UV_HALF[c])
        };
        let (us, vs) = (star(0), star(1));
        let u = -1.124983854323892 * us - 0.980483721769325 * vs;
        let v = 1.86323315098672 * us + 1.971853092390862 * vs;
        let y_hat = y.powf(Y_EXP);
        let l_star = L_RANGE * y_hat / (y_hat + Y_OFF);
        // SAFETY: the chunks hold 8, 16 and 8 values.
        unsafe {
            _mm256_storeu_ps(saturation.as_mut_ptr(), sat.0);
            _mm256_storeu_ps(l.as_mut_ptr(), l_star.0);
            let (low, high) = (_mm256_unpacklo_ps(u.0, v.0), _mm256_unpackhi_ps(u.0, v.0));
            _mm256_storeu_ps(uv.as_mut_ptr(), _mm256_permute2f128_ps::<0x20>(low, high));
            _mm256_storeu_ps(uv.as_mut_ptr().add(8), _mm256_permute2f128_ps::<0x31>(low, high));
        }
    }
    groups * 8
}

#[inline(always)]
fn wide_lookup(lut: &[f32; LUT_ELEM], hue: F) -> F {
    let x_test = (hue + M_PI_F) * 81.48732757568359375;
    if !x_test.abs().lt(f(1.0e6)).all() {
        return hue.each(|hue| lookup(lut, hue));
    }
    let x_prev = x_test.floor();
    // SAFETY: the mask keeps every index inside the table.
    unsafe {
        let wrap = _mm256_set1_epi32(LUT_ELEM as i32 - 1);
        let xi = _mm256_and_si256(_mm256_cvttps_epi32(x_prev.0), wrap);
        let xii = _mm256_and_si256(_mm256_cvttps_epi32(x_test.ceil().0), wrap);
        let y_prev = F(_mm256_i32gather_ps::<4>(lut.as_ptr(), xi));
        let y_next = F(_mm256_i32gather_ps::<4>(lut.as_ptr(), xii));
        let same = F(_mm256_castsi256_ps(_mm256_cmpeq_epi32(xi, xii)));
        y_prev + pick(same, f(0.0), (x_test - x_prev) * (y_next - y_prev))
    }
}

/// Corrections, gamut mapping and the way back to RGB for whole groups of
/// eight pixels. `pixels` holds HSB and alpha. Returns the pixels done.
///
/// SAFETY: requires [`lx_vmath::available`].
#[target_feature(enable = "avx2,fma")]
pub unsafe fn leave(
    pixels: &mut [f32], corrections: &[f32], brightness: &[f32], gamut: &[f32; LUT_ELEM], white: f32, matrix: &[[f32; 4]; 4],
) -> usize {
    let groups = pixels.len() / 32;
    for ((pixels, corr), bright) in
        pixels.chunks_exact_mut(32).zip(corrections.chunks_exact(16)).zip(brightness.chunks_exact(8))
    {
        let pixels: &mut [f32; 32] = pixels.try_into().unwrap();
        let [h, s, b, alpha] = load(pixels);
        // SAFETY: the chunks hold 16 and 8 values.
        let (hue_shift, sat_factor, bright) = unsafe {
            let (p, q) = (_mm256_loadu_ps(corr.as_ptr()), _mm256_loadu_ps(corr.as_ptr().add(8)));
            let (low, high) = (_mm256_permute2f128_ps::<0x20>(p, q), _mm256_permute2f128_ps::<0x31>(p, q));
            (F(_mm256_shuffle_ps::<0x88>(low, high)), F(_mm256_shuffle_ps::<0xdd>(low, high)), F(_mm256_loadu_ps(bright.as_ptr())))
        };
        let h = h + hue_shift;
        let s = s * (1.0 + 2.0 * (sat_factor - 1.0));
        let b = b * (1.0 + 8.0 * bright);
        let s = pick(f(0.0).gt(s), f(0.0), s);
        let b = pick(f(0.0).gt(b), f(0.0), b);

        // gamut_map
        let j = b / ((s * b).powf(HK) + 1.0);
        let colorfulness = wide_lookup(gamut, h);
        let chroma = (CHROMA_SCALE / white) * ((j * white).powf(L_EXP) * colorfulness.powf(M_EXP));
        let bound = j * (chroma.powf(HK) + 1.0);
        let hard = pick(bound.gt(f(0.0)), chroma / bound, f(0.0));
        let soft = 0.8 * hard;
        let norm = hard - soft;
        let s = pick(s.gt(soft), soft + (1.0 - (-(s - soft) / norm).exp()) * norm, s);

        // hsb_to_xyz
        let c = s * b;
        let j = b / (c.powf(HK) + 1.0);
        let l_star = clampf(j * white, 0.0, L_LIMIT);
        let m = (((white * (1.0 / CHROMA_SCALE)) * c) * l_star.powf(-L_EXP)).powf(M_INV);
        let m = pick(l_star.ne(f(0.0)), m, f(0.0));
        let u = m * h.each(crate::crt::cos);
        let v = m * h.each(crate::crt::sin);
        let star = [
            -5.037522385190711 * u - 2.504856328185843 * v,
            4.760029407436461 * u + 2.874012963239247 * v,
        ];
        let uv = |c: usize| -UV_HALF[c] * star[c] / (star[c].abs() - UV_FACTORS[c]);
        let (u, v) = (uv(0), uv(1));
        let xyd = |c: usize| (U_FACTORS[c] * u + V_FACTORS[c] * v) + XYD_OFFSETS[c];
        let (x, y) = (xyd(0), xyd(1));
        let div = safe_div(xyd(2));
        let cy = y / div;
        let luminance = (Y_OFF * l_star / (L_RANGE - l_star)).powf(Y_INV);
        let none = cy.eq(f(0.0));
        let xyz = [
            pick(none, f(0.0), (x / div) * luminance / cy),
            pick(none, f(0.0), luminance),
            pick(none, f(0.0), (1.0 - ((y + x) / div)) * luminance / cy),
        ];
        store([dot(xyz, &matrix[0]), dot(xyz, &matrix[1]), dot(xyz, &matrix[2]), alpha], pixels);
    }
    groups * 8
}
