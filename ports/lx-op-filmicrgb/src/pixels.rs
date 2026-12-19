//! `process` (filmicrgb.c:2083-2222) and everything it reaches on the CPU:
//! the clipped-pixel mask, the noise inpainting, the `à trous` wavelet
//! reconstruction, the five colour sciences and the modern gamut mapping.
//!
//! Where `-O3 -ffast-math` rescheduled the C the comment gives the source
//! expression, the emitted form and the RVA of the evidence.

use crate::color::{
    gamut_mapping_with_scalar_hue, matrix_luminance, prepare_matrices, rgb_to_ych,
    rgb_to_ych_with_scalar_hue, Profile,
};
use crate::crt;
use crate::{clamp_glib, clampf, clip01, clip_simd, filmic_spline, fmaxabs, mn, mx, sqf};
use crate::{
    method, Data, COLORSSCIENCE_V1, COLORSSCIENCE_V2, COLORSSCIENCE_V3, COLORSSCIENCE_V4,
    COLORSSCIENCE_V5, MAX_NUM_SCALES, METHOD_EUCLIDEAN_NORM_V1, METHOD_NONE, NOISE_GAUSSIAN,
    NOISE_POISSONIAN, NORM_MIN,
};

const INVERSE_SQRT_3: f32 = 0.5773502691896258;
const DT_2PI_F: f32 = 6.28318530717958647693;
const BSPLINE_FSIZE: usize = 5;

pub const RECONSTRUCT_RGB: i32 = 0;
pub const RECONSTRUCT_RATIOS: i32 = 1;

/// `dt_vector_round` (math.h:515-526): `_mm_cvtps_epi32` then `_mm_cvtepi32_ps`
/// on SSE2, i.e. round-half-to-even.
#[inline]
fn vector_round(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use core::arch::x86_64::{_mm_cvtepi32_ps, _mm_cvtps_epi32, _mm_cvtss_f32, _mm_set_ss};
        unsafe {
            let i = _mm_cvtps_epi32(_mm_set_ss(x));
            _mm_cvtss_f32(_mm_cvtepi32_ps(i))
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        x.round_ties_even()
    }
}

/// `dt_vector_log2` (math.h:528-566) with `LOG_POLY_DEGREE` 5. The DLL inlines
/// it as `pand 0x007fffff`, `por 0x3f800000`, `psrld 23`, `cvtdq2ps` minus
/// 127.0f and the Horner chain (`filmic_split_v1._omp_fn.0+0x3F9`..`+0x42F`,
/// constants at .rdata 0x2a520e6d0..0x2a520e740).
#[inline]
fn vector_log2(x: f32) -> f32 {
    let bits = x.to_bits();
    let mant = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    let exp = (((bits & 0x7f80_0000) >> 23) as i32 - 127) as f32;
    // `dt_vector_log2`'s degree-5 minimax fit, in the emitted Horner order.
    let logmant = (0.0596515482674574969533f32 * mant - 0.465725644288844778798) * mant
        + 1.48116647521213171641;
    let logmant = logmant * mant - 2.52074962577807006663;
    let logmant = logmant * mant + 2.8882704548164776201;
    (logmant * (mant - 1.0)) + exp
}

/// `dt_vector_exp2` (math.h:589-642) with `EXP_POLY_DEGREE` 4: clamp to
/// [-126.99999, 129], round `x-0.5`, build the exponent bits, degree-4 Horner.
#[inline]
fn vector_exp2(input: f32) -> f32 {
    let x = if input < 129.0 { input } else { 129.0 };
    let x = if x > -126.99999 { x } else { -126.99999 };
    let ipart = vector_round(x - 0.5);
    let fpart = x - ipart;
    let expipart = f32::from_bits((((127 + ipart as i32) as u32) << 23) & 0xffff_ffff);
    let expfpart = (((1.3534167e-2f32 * fpart + 5.2011464e-2) * fpart + 2.4144275e-1) * fpart
        + 6.9300383e-1)
        * fpart
        + 1.0000026;
    expipart * expfpart
}

/// `dt_vector_powf` (math.h:654-664): `x**p == 2**(log2(x)*p)`.
#[inline]
fn vector_pow(x: f32, power: f32) -> f32 {
    vector_exp2(vector_log2(x) * power)
}

/// `dt_vector_clip` (math.h:732-738) is `_mm_max_ps(v, 0)` then
/// `_mm_min_ps(v, 1)`, so a NaN lands on 1 (`filmic_split_v1._omp_fn.0+0x609`).
#[inline]
fn vector_clip(x: f32) -> f32 {
    let a = if x > 0.0 { x } else { 0.0 };
    if a < 1.0 {
        a
    } else {
        1.0
    }
}

/// `pixel_rgb_norm_power` (filmicrgb.c:826-844).
#[inline]
fn pixel_rgb_norm_power(px: &[f32]) -> f32 {
    let mut numerator = 0.0f32;
    let mut denominator = 0.0f32;
    for c in 0..3 {
        let v = px[c].abs();
        let s = v * v;
        let p = s * v;
        numerator += p;
        denominator += s;
    }
    numerator / crt::fmax(denominator, 1e-12)
}

/// `get_pixel_norm` (filmicrgb.c:846-886), RVA 0x0e40.
#[inline]
fn get_pixel_norm(px: &[f32], variant: i32, work: Option<&Profile>) -> f32 {
    match variant {
        method::MAX_RGB => mx(mx(px[0], px[1]), px[2]),
        method::LUMINANCE => matrix_luminance(work, px),
        method::POWER_NORM => pixel_rgb_norm_power(px),
        method::EUCLIDEAN_NORM_V1 => (sqf(px[0]) + sqf(px[1]) + sqf(px[2])).sqrt(),
        method::EUCLIDEAN_NORM_V2 => (sqf(px[0]) + sqf(px[1]) + sqf(px[2])).sqrt() * INVERSE_SQRT_3,
        _ => matrix_luminance(work, px),
    }
}

/// `log_tonemapping_v1` (filmicrgb.c:888-892). `-ffast-math` turns `x/grey`
/// into `x * (1/grey)` and `/dynamic_range` into `* (1/range)`, both hoisted
/// (`filmic_split_v1._omp_fn.0+0x2B5` `divss`, `+0x2C5`/`+0x2E4` `mulss`).
#[inline]
fn log_tonemapping_v1(x: f32, inv_grey: f32, black: f32, inv_range: f32) -> f32 {
    let t = (crt::log2(mx(x, NORM_MIN) * inv_grey) - black) * inv_range;
    clamp_glib(t, NORM_MIN, 1.0)
}

/// `log_tonemapping_v2_1ch` (filmicrgb.c:896-901) as gcc emits it for a single
/// scalar call. The 3-channel `log_tonemapping_v2` hoists `1/grey` and
/// `1/dynamic_range` (`filmic_v5._omp_fn.0+0xBCF4` `divss`, `+0xBD49` `divss`,
/// then `mulps`). This one does not: `log2f(x / grey)` and
/// `(log - black) / dynamic_range` are both `divss`
/// (`filmic_v5._omp_fn.0+0xC25E` and `+0xC27B`,
/// `filmic_chroma_v4._omp_fn.0+0x7A8` and `+0x7B7`,
/// `filmic_chroma_v1._omp_fn.0+0x274` and `+0x28A`).
#[inline]
fn log_tonemapping_v2_1ch(x: f32, grey: f32, black: f32, dynamic_range: f32) -> f32 {
    clip_simd((crt::log2(x / grey) - black) / dynamic_range)
}

/// `log_tonemapping_v1` in the chroma loop, where the same source is a single
/// scalar call and gcc leaves both divisions in place
/// (`filmic_chroma_v1._omp_fn.0+0x274` `divss` by grey, `+0x28A` `divss` by
/// the range). The split loop hoists the reciprocals; see [`log_tonemapping_v1`].
#[inline]
fn log_tonemapping_v1_div(x: f32, grey: f32, black: f32, dynamic_range: f32) -> f32 {
    let t = (crt::log2(mx(x, NORM_MIN) / grey) - black) / dynamic_range;
    clamp_glib(t, NORM_MIN, 1.0)
}

/// `log_tonemapping_v2` (filmicrgb.c:903-924), which cannot use
/// `dt_vector_log2` (its result "is enough different to make some integration
/// tests fail"), so it is three scalar `log2f` calls.
#[inline]
fn log_tonemapping_v2(x: &[f32; 3], inv_grey: f32, black: f32, inv_range: f32) -> [f32; 3] {
    let mut o = [0.0f32; 3];
    for c in 0..3 {
        o[c] = clip_simd((crt::log2(x[c] * inv_grey) - black) * inv_range);
    }
    o
}

/// `exp_tonemapping_v2` (filmicrgb.c:926-932).
#[inline]
fn exp_tonemapping_v2(x: f32, grey: f32, black: f32, dynamic_range: f32) -> f32 {
    grey * crt::exp2(dynamic_range * x + black)
}

/// `filmic_desaturate_v1` (filmicrgb.c:1001-1010).
#[inline]
fn filmic_desaturate_v1(x: f32, sigma_toe: f32, sigma_shoulder: f32, saturation: f32) -> f32 {
    let radius_toe = x;
    let radius_shoulder = 1.0 - x;
    let key_toe = crt::exp(((-0.5 * radius_toe) * radius_toe) / sigma_toe);
    let key_shoulder = crt::exp(((-0.5 * radius_shoulder) * radius_shoulder) / sigma_shoulder);
    1.0 - clip_simd((key_toe + key_shoulder) / saturation)
}

/// `filmic_desaturate_v2` (filmicrgb.c:1013-1024). `sat2 = 0.5f/sqrtf(sat)` is
/// `rsqrtss` + one Newton step (`filmic_split_v2_v3._omp_fn.0+0x21B`..`+0x21D`);
/// `(s - (k_t+k_s)*s)` is factored to `(1 - (k_t+k_s)) * s` (`+0x2AC`).
#[inline]
fn filmic_desaturate_v2(x: f32, sigma_toe: f32, sigma_shoulder: f32, saturation: f32) -> f32 {
    let radius_toe = x;
    let radius_shoulder = 1.0 - x;
    let sat2 = crate::rsqrt_newton(saturation) * 0.5;
    let key_toe = crt::exp((-(radius_toe * radius_toe) / sigma_toe) * sat2);
    let key_shoulder = crt::exp((-(radius_shoulder * radius_shoulder) / sigma_shoulder) * sat2);
    (1.0 - (key_toe + key_shoulder)) * saturation
}

/// `linear_saturation` (filmicrgb.c:1027-1031).
#[inline]
fn linear_saturation(x: f32, luminance: f32, saturation: f32) -> f32 {
    luminance + saturation * (x - luminance)
}

// --- clipped-pixel mask (filmicrgb.c:1038-1068), RVA 0x0370 ---

/// Returns the per-pixel weights and the count of pixels with `argument < 4`.
/// `clamp_simd(1/(1+exp2(argument)))` is kept as the bare quotient: `exp2f` is
/// non-negative, so it is already in (0,1] and the compiler drops both clamps
/// (`mask_clipped_pixels._omp_fn.0+0xEF`..`+0x11B`).
pub fn mask_clipped_pixels(
    input: &[f32],
    normalize: f32,
    feathering: f32,
    width: usize,
    height: usize,
) -> (Vec<f32>, i32) {
    let n = width * height;
    let mut mask = vec![0.0f32; n];
    let clipped = lx_par::par_bands_mut_count(&mut mask, 1, 1_024, |start, band| {
        let mut clipped = 0usize;
        for (local, weight) in band.iter_mut().enumerate() {
            let i = start + local;
            let k = 4 * i;
            let pix_max = (sqf(input[k]) + sqf(input[k + 1]) + sqf(input[k + 2])).sqrt();
            let argument = -pix_max * normalize + feathering;
            *weight = 1.0 / (1.0 + crt::exp2(argument));
            clipped += usize::from(argument < 4.0);
        }
        clipped
    });
    (mask, clipped as i32)
}

// --- noise (develop/noise_generator.h) ---

#[inline]
fn splitmix32(seed: u64) -> u32 {
    let mut result = (seed ^ (seed >> 33)).wrapping_mul(0x62a9_d9ed_7997_05f5);
    result = (result ^ (result >> 28)).wrapping_mul(0xcb24_d0a5_c88c_35b3);
    (result >> 32) as u32
}

#[inline]
fn rol32(x: u32, k: u32) -> u32 {
    (x << k) | (x >> (32 - k))
}

/// `xoshiro128plus` (noise_generator.h:48-66): 24 bits of the sum, scaled by
/// 2^-24.
#[inline]
fn xoshiro128plus(state: &mut [u32; 4]) -> f32 {
    let result = state[0].wrapping_add(state[3]);
    let t = state[1] << 9;
    state[2] ^= state[0];
    state[3] ^= state[1];
    state[1] ^= state[2];
    state[0] ^= state[3];
    state[2] ^= t;
    state[3] = rol32(state[3], 11);
    (result >> 8) as f32 * f32::from_bits(0x3380_0000)
}

fn uniform_noise_simd(mu: &[f32; 4], sigma: &[f32; 4], state: &mut [u32; 4], out: &mut [f32; 4]) {
    // `dt_aligned_pixel_t noise = { xoshiro, xoshiro, xoshiro }` zero-fills the
    // fourth lane, and `for_each_channel` still visits it.
    let noise = [
        xoshiro128plus(state),
        xoshiro128plus(state),
        xoshiro128plus(state),
        0.0,
    ];
    for c in 0..4 {
        out[c] = mu[c] + 2.0 * (noise[c] - 0.5) * sigma[c];
    }
}

fn gaussian_noise_simd(
    mu: &[f32; 4],
    sigma: &[f32; 4],
    flip: &[bool; 4],
    state: &mut [u32; 4],
    out: &mut [f32; 4],
) {
    let mut u1 = [0.0f32; 4];
    let mut u2 = [0.0f32; 4];
    for c in 0..3 {
        u1[c] = crt::fmax(xoshiro128plus(state), crate::FLT_MIN);
    }
    for c in 0..3 {
        u2[c] = xoshiro128plus(state);
    }
    let mut noise = [0.0f32; 4];
    for c in 0..4 {
        let s = (-2.0 * crt::log(u1[c])).sqrt();
        noise[c] = if flip[c] {
            s * crt::cos(DT_2PI_F * u2[c])
        } else {
            s * crt::sin(DT_2PI_F * u2[c])
        };
    }
    for c in 0..4 {
        out[c] = noise[c] * sigma[c] + mu[c];
    }
}

// real.asm aa4-ac8: zero-masked RSQRTPS and grouped Newton sqrt.
fn packed_sqrt(t: f32) -> f32 {
    if t == 0.0 {
        return 0.0;
    }
    let r = crate::rsqrt_table::rsqrt(t);
    let tr = t * r;
    (tr * r - 3.0) * (tr * -0.5)
}

fn poisson_noise_simd(
    mu: &[f32; 4],
    sigma: &[f32; 4],
    flip: &[bool; 4],
    state: &mut [u32; 4],
    out: &mut [f32; 4],
) {
    let mut u1 = [0.0f32; 4];
    let mut u2 = [0.0f32; 4];
    for c in 0..3 {
        u1[c] = crt::fmax(xoshiro128plus(state), crate::FLT_MIN);
        u2[c] = xoshiro128plus(state);
    }
    let mut noise = [0.0f32; 4];
    for c in 0..4 {
        let s = (-2.0 * crt::log(u1[c])).sqrt();
        noise[c] = if flip[c] {
            s * crt::cos(DT_2PI_F * u2[c])
        } else {
            s * crt::sin(DT_2PI_F * u2[c])
        };
    }
    let mut r = [0.0f32; 4];
    for c in 0..4 {
        r[c] = noise[c] * sigma[c] + 2.0 * packed_sqrt(crt::fmax(mu[c] + (3.0 / 8.0), 0.0));
        out[c] = (r[c] * r[c] - sigma[c] * sigma[c]) / 4.0 - (3.0 / 8.0);
    }
}

/// `dt_noise_generator_simd` (noise_generator.h:232-267).
fn noise_generator_simd(
    distribution: i32,
    mu: &[f32; 4],
    sigma: &[f32; 4],
    flip: &[bool; 4],
    state: &mut [u32; 4],
    out: &mut [f32; 4],
) {
    match distribution {
        NOISE_GAUSSIAN => gaussian_noise_simd(mu, sigma, flip, state, out),
        NOISE_POISSONIAN => poisson_noise_simd(mu, sigma, flip, state, out),
        _ => uniform_noise_simd(mu, sigma, state, out),
    }
}

/// `inpaint_noise` (filmicrgb.c:1072-1115), RVA 0x0590. Seeding uses the
/// **local** ROI coordinates, so a crop re-seeds its overlapping pixels.
pub fn inpaint_noise(
    input: &[f32],
    mask: &[f32],
    noise_level: f32,
    threshold: f32,
    distribution: i32,
    width: usize,
    height: usize,
) -> Vec<f32> {
    let mut out = vec![0.0f32; width * height * 4];
    // `sigma[c] = pix_in[c]*noise_level/threshold` is `pix * (noise/threshold)`
    // after `-ffast-math` (`inpaint_noise._omp_fn.0+0x67` `divss`, `+0x11F`).
    // Shipped GIMPLE 770, 966-971 hoists reciprocal before multiplying noise.
    let level_over_threshold = noise_level * (1.0 / threshold);
    lx_par::par_bands_mut(&mut out, width * 4, 1_024, |start_row, band| {
        for (local_row, row) in band.chunks_exact_mut(width * 4).enumerate() {
            let i = start_row + local_row;
            for j in 0..width {
                let mut state = [
                    splitmix32((j + 1) as u64),
                    splitmix32(((j + 1) * (i + 3)) as u64),
                    splitmix32(1337),
                    splitmix32(666),
                ];
                xoshiro128plus(&mut state);
                xoshiro128plus(&mut state);
                xoshiro128plus(&mut state);
                xoshiro128plus(&mut state);
                let idx = i * width + j;
                let index = idx * 4;
                let weight = mask[idx];
                let pix_in = [
                    input[index],
                    input[index + 1],
                    input[index + 2],
                    input[index + 3],
                ];
                let mut noise = [0.0f32; 4];
                let mut sigma = [0.0f32; 4];
                let flip = [true, false, true, false];
                for c in 0..4 {
                    sigma[c] = pix_in[c] * level_over_threshold;
                }
                noise_generator_simd(distribution, &pix_in, &sigma, &flip, &mut state, &mut noise);
                for c in 0..4 {
                    row[j * 4 + c] = mx(pix_in[c] * (1.0 - weight) + weight * noise[c], 0.0);
                }
            }
        }
    });
    out
}

// --- wavelet reconstruction (filmicrgb.c:1034-1388, common/bspline.h) ---

/// `dwt_interleave_rows` (dwt.h:87-98).
/// `sparse_scalar_product` (bspline.h:69-103). The taps are
/// `{1/16, 4/16, 6/16, 4/16, 1/16}` (.rdata 0x2574 = 0.0625, 0x2430 = 0.25,
/// 0x2410 = 0.375). `-ffast-math` does not use one tree for both passes.
///
/// Vertical (`blur_2D_Bspline._omp_fn.0+0x287`):
/// `((near_above*0.25 + far_above*0.0625) + far_below*0.0625) + (near_below*0.25 + center*0.375)`.
/// Horizontal (`+0x330`):
/// `((far_right*0.0625 + near_right*0.25) + center*0.375) + (near_left*0.25 + far_left*0.0625)`.
/// `idx` is `[far_lo, near_lo, center, near_hi, far_hi]`.
#[inline]
fn bspline_accum(
    buf: &[f32],
    idx: [usize; BSPLINE_FSIZE],
    c: usize,
    clip_neg: bool,
    horizontal: bool,
) -> f32 {
    const EDGE: f32 = 0.0625;
    const NEAR: f32 = 0.25;
    const MID: f32 = 0.375;
    let e0 = buf[idx[0] + c] * EDGE;
    let n0 = buf[idx[1] + c] * NEAR;
    let mid = buf[idx[2] + c] * MID;
    let n1 = buf[idx[3] + c] * NEAR;
    let e1 = buf[idx[4] + c] * EDGE;
    let v = if horizontal {
        ((e1 + n1) + mid) + (n0 + e0)
    } else {
        ((n0 + e0) + e1) + (n1 + mid)
    };
    if clip_neg {
        if v > 0.0 {
            v
        } else {
            0.0
        }
    } else {
        v
    }
}

/// `blur_2D_Bspline` (bspline.h:142-176): a vertical then a horizontal five-tap
/// convolution at stride `mult`, edges clamped, negatives clipped after each
/// pass when asked. Rows are visited in `dwt_interleave_rows` order, which does
/// not change the result because each row writes only its own scanline.
fn blur_2d_bspline(
    input: &[f32],
    out: &mut [f32],
    width: usize,
    height: usize,
    mult: usize,
    clip_neg: bool,
) {
    let m = mult as i64;
    // Vertical taps clamp to the last row (`bspline.h:113-116`); horizontal taps
    // clamp to the last column (`bspline.h:131-135`). Those limits differ.
    let down = |v: i64| if v < 0 { 0usize } else { v as usize };
    let up_row = |v: i64| {
        let h = height as i64 - 1;
        if v > h {
            h as usize
        } else {
            v as usize
        }
    };
    let up_col = |v: i64| {
        let w = width as i64 - 1;
        if v > w {
            w as usize
        } else {
            v as usize
        }
    };
    lx_par::par_bands_mut(out, width * 4, 1, |start_row, band| {
        // One scratch row per worker band, reused for each output row.
        let mut temp = vec![0.0f32; width * 4];
        for (local_row, dst_row) in band.chunks_exact_mut(width * 4).enumerate() {
            let row = start_row + local_row;
            // The original scan order permutes which physical row is visited next,
            // but each row's taps use its physical index and write that same row.
            let i = row;
            let ii = i as i64;
            let rows = [
                4 * width * down(ii - 2 * m),
                4 * width * down(ii - m),
                4 * width * i,
                4 * width * up_row(ii + m),
                4 * width * up_row(ii + 2 * m),
            ];
            for j in 0..width {
                let base = j * 4;
                for c in 0..4 {
                    let idx = [
                        rows[0] + base,
                        rows[1] + base,
                        rows[2] + base,
                        rows[3] + base,
                        rows[4] + base,
                    ];
                    temp[base + c] = bspline_accum(input, idx, c, clip_neg, false);
                }
            }
            for j in 0..width {
                let jj = j as i64;
                let cols = [
                    4 * down(jj - 2 * m),
                    4 * down(jj - m),
                    4 * j,
                    4 * up_col(jj + m),
                    4 * up_col(jj + 2 * m),
                ];
                for c in 0..4 {
                    dst_row[j * 4 + c] = bspline_accum(&temp, cols, c, clip_neg, true);
                }
            }
        }
    });
}

/// `init_reconstruct` (filmicrgb.c:1240-1257).
fn init_reconstruct(input: &[f32], mask: &[f32], reconstructed: &mut [f32], _n: usize) {
    lx_par::par_bands_mut(reconstructed, 4, 1_024, |start, dst| {
        for (p, out) in dst.chunks_exact_mut(4).enumerate() {
            let k = start + p;
            for c in 0..4 {
                out[c] = mx(input[4 * k + c] * (1.0 - mask[k]), 0.0);
            }
        }
    });
}

/// `wavelets_reconstruct_RGB` (filmicrgb.c:1117-1168), RVA 0x5ea0.
#[allow(clippy::too_many_arguments)]
fn wavelets_reconstruct_rgb(
    hf: &[f32],
    lf: &[f32],
    texture: &[f32],
    mask: &[f32],
    reconstructed: &mut [f32],
    _n: usize,
    gamma: f32,
    gamma_comp: f32,
    beta: f32,
    beta_comp: f32,
    delta: f32,
    s: usize,
    scales: usize,
) {
    // `1/3` is the .rdata constant 0x3eaaaaab. gcc premultiplies it into the
    // grey weights (`wavelets_reconstruct_RGB._omp_fn.0+0x1F4`, `+0x304`).
    let inv3 = 1.0 / 3.0;
    let grey_k = gamma_comp * inv3;
    let resid_k = beta_comp * inv3;
    lx_par::par_bands_mut(reconstructed, 4, 1_024, |start, band| {
        for (p, dst) in band.chunks_exact_mut(4).enumerate() {
            let k = start + p;
            let alpha = mask[k];
            let hfc = &hf[k * 4..k * 4 + 4];
            let lfc = &lf[k * 4..k * 4 + 4];
            let ttc = &texture[k * 4..k * 4 + 4];
            let grey_texture = fmaxabs(fmaxabs(ttc[0], ttc[1]), ttc[2]);
            // `(HF[1] + HF[0]) + HF[2]` (`+0x1F3`..`+0x1F7`).
            let grey_details = ((hfc[1] + hfc[0]) + hfc[2]) * grey_k;
            let grey_hf = (grey_details + gamma * grey_texture) * beta_comp;
            let grey_residual = if s == scales - 1 {
                ((lfc[0] + lfc[1]) + lfc[2]) * resid_k
            } else {
                0.0
            };
            for c in 0..4 {
                // `(gamma*TT + gamma_comp*HF)*beta + grey_HF` (`+0x200`..`+0x223`).
                let details = (gamma * ttc[c] + gamma_comp * hfc[c]) * beta + grey_hf;
                let residual = if s == scales - 1 {
                    grey_residual + lfc[c] * beta
                } else {
                    0.0
                };
                // `(details*delta + residual)*alpha` is added onto the accumulator
                // as `update + reconstructed` (`+0x246` `mulps`, `+0x267` `addps`).
                let update = (details * delta + residual) * alpha;
                dst[c] = update + dst[c];
            }
        }
    });
}

/// `wavelets_reconstruct_ratios` (filmicrgb.c:1170-1237), RVA 0x5c00.
#[allow(clippy::too_many_arguments)]
fn wavelets_reconstruct_ratios(
    hf: &[f32],
    lf: &[f32],
    texture: &[f32],
    mask: &[f32],
    reconstructed: &mut [f32],
    _n: usize,
    gamma: f32,
    gamma_comp: f32,
    _beta: f32,
    _beta_comp: f32,
    delta: f32,
    s: usize,
    scales: usize,
) {
    // Same `1/3`, premultiplied the other way (`+0x183` `mulss` of the
    // constant by `gamma_comp`). The channel sum is `HF[2] + (HF[0] + HF[1])`
    // (`+0x1D9`).
    let grey_k = (1.0 / 3.0) * gamma_comp;
    lx_par::par_bands_mut(reconstructed, 4, 1_024, |start, band| {
        for (p, dst) in band.chunks_exact_mut(4).enumerate() {
            let k = start + p;
            let alpha = mask[k];
            let hfc = &hf[k * 4..k * 4 + 4];
            let lfc = &lf[k * 4..k * 4 + 4];
            let ttc = &texture[k * 4..k * 4 + 4];
            let grey_texture = fmaxabs(fmaxabs(ttc[0], ttc[1]), ttc[2]);
            let grey_details = (hfc[2] + (hfc[0] + hfc[1])) * grey_k;
            let grey_hf = grey_details + gamma * grey_texture;
            for c in 0..4 {
                // `((gamma_comp*HF + gamma*TT) + grey_HF) * 0.5` (`+0x27C`..`+0x284`).
                let details = ((gamma_comp * hfc[c] + gamma * ttc[c]) + grey_hf) * 0.5;
                let residual = if s == scales - 1 { lfc[c] } else { 0.0 };
                let update = (details * delta + residual) * alpha;
                dst[c] = update + dst[c];
            }
        }
    });
}

/// `get_scales` (filmicrgb.c:1259-1275). `size` is the f32 max of the full
/// buffer extents cast to `size_t`.
pub fn get_scales(roi_scale: f32, iscale: f32, buf_w: u32, buf_h: u32) -> i32 {
    let scale = roi_scale / iscale;
    let size = mx(buf_h as f32 * iscale, buf_w as f32 * iscale) as usize;
    let arg = (2.0 * size as f32 * scale / (((BSPLINE_FSIZE - 1) * BSPLINE_FSIZE) as f32)) - 1.0;
    let scales = crt::log2(arg).floor();
    clamp_glib(scales, 1.0, MAX_NUM_SCALES as f32) as i32
}

/// `reconstruct_highlights` (filmicrgb.c:1277-1388). The CPU path always has
/// enough memory for a ROI this size, so the `success` gate is not modelled.
pub fn reconstruct_highlights(
    input: &[f32],
    mask: &[f32],
    reconstructed: &mut [f32],
    variant: i32,
    data: &Data,
    scales: i32,
    width: usize,
    height: usize,
) {
    let n = width * height;
    let mut lf_even = vec![0.0f32; 4 * n];
    let mut lf_odd = vec![0.0f32; 4 * n];
    let mut hf_rgb = vec![0.0f32; 4 * n];

    init_reconstruct(input, mask, reconstructed, n);

    let gamma = data.reconstruct_structure_vs_texture;
    let gamma_comp = 1.0 - data.reconstruct_structure_vs_texture;
    let beta = data.reconstruct_grey_vs_color;
    let beta_comp = 1.0 - data.reconstruct_grey_vs_color;
    let delta = data.reconstruct_bloom_vs_details;

    for s in 0..scales as usize {
        let mult = 1usize << s;
        // Buffer swap (`filmicrgb.c:1334-1354`): `detail` is the scale input,
        // `LF` the low-pass destination, and the third buffer holds the raw HF.
        if s == 0 {
            blur_2d_bspline(input, &mut lf_odd, width, height, mult, true);
            lx_par::par_bands_mut(&mut lf_even, 1, 4_096, |start, dst| {
                for (p, out) in dst.iter_mut().enumerate() {
                    *out = input[start + p] - lf_odd[start + p];
                }
            });
            blur_2d_bspline(&lf_even, &mut hf_rgb, width, height, 1, true);
            if variant == RECONSTRUCT_RGB {
                wavelets_reconstruct_rgb(
                    &hf_rgb,
                    &lf_odd,
                    &lf_even,
                    mask,
                    reconstructed,
                    n,
                    gamma,
                    gamma_comp,
                    beta,
                    beta_comp,
                    delta,
                    s,
                    scales as usize,
                );
            } else {
                wavelets_reconstruct_ratios(
                    &hf_rgb,
                    &lf_odd,
                    &lf_even,
                    mask,
                    reconstructed,
                    n,
                    gamma,
                    gamma_comp,
                    beta,
                    beta_comp,
                    delta,
                    s,
                    scales as usize,
                );
            }
        } else if s % 2 != 0 {
            blur_2d_bspline(&lf_odd, &mut lf_even, width, height, mult, true);
            lx_par::par_bands_mut(&mut lf_odd, 1, 4_096, |start, dst| {
                for (p, out) in dst.iter_mut().enumerate() {
                    *out -= lf_even[start + p];
                }
            });
            blur_2d_bspline(&lf_odd, &mut hf_rgb, width, height, 1, true);
            if variant == RECONSTRUCT_RGB {
                wavelets_reconstruct_rgb(
                    &hf_rgb,
                    &lf_even,
                    &lf_odd,
                    mask,
                    reconstructed,
                    n,
                    gamma,
                    gamma_comp,
                    beta,
                    beta_comp,
                    delta,
                    s,
                    scales as usize,
                );
            } else {
                wavelets_reconstruct_ratios(
                    &hf_rgb,
                    &lf_even,
                    &lf_odd,
                    mask,
                    reconstructed,
                    n,
                    gamma,
                    gamma_comp,
                    beta,
                    beta_comp,
                    delta,
                    s,
                    scales as usize,
                );
            }
        } else {
            blur_2d_bspline(&lf_even, &mut lf_odd, width, height, mult, true);
            lx_par::par_bands_mut(&mut lf_even, 1, 4_096, |start, dst| {
                for (p, out) in dst.iter_mut().enumerate() {
                    *out -= lf_odd[start + p];
                }
            });
            blur_2d_bspline(&lf_even, &mut hf_rgb, width, height, 1, true);
            if variant == RECONSTRUCT_RGB {
                wavelets_reconstruct_rgb(
                    &hf_rgb,
                    &lf_odd,
                    &lf_even,
                    mask,
                    reconstructed,
                    n,
                    gamma,
                    gamma_comp,
                    beta,
                    beta_comp,
                    delta,
                    s,
                    scales as usize,
                );
            } else {
                wavelets_reconstruct_ratios(
                    &hf_rgb,
                    &lf_odd,
                    &lf_even,
                    mask,
                    reconstructed,
                    n,
                    gamma,
                    gamma_comp,
                    beta,
                    beta_comp,
                    delta,
                    s,
                    scales as usize,
                );
            }
        }
    }
}

/// `compute_ratios` (filmicrgb.c:2024-2043), RVA 0x25d0.
fn compute_ratios(
    input: &[f32],
    norms: &mut [f32],
    ratios: &mut [f32],
    work: Option<&Profile>,
    variant: i32,
    _n: usize,
) {
    lx_par::par_pixels2_mut(norms, ratios, 1_024, |start, norm_band, ratio_band| {
        for (p, (norm_out, ratio)) in norm_band
            .iter_mut()
            .zip(ratio_band.chunks_exact_mut(4))
            .enumerate()
        {
            let k = start + p;
            let px = [
                input[4 * k],
                input[4 * k + 1],
                input[4 * k + 2],
                input[4 * k + 3],
            ];
            let norm = mx(get_pixel_norm(&px, variant, work), NORM_MIN);
            *norm_out = norm;
            // `1/norm` then multiply, the same lowering as the tone-mapping ratios
            // (`filmic_chroma_v1._omp_fn.0+0x242` `divss`, `+0x24C` `mulps`).
            let inv_norm = 1.0 / norm;
            for c in 0..4 {
                ratio[c] = px[c] * inv_norm;
            }
        }
    });
}

/// `restore_ratios` (filmicrgb.c:2046-2057), RVA 0x2870.
fn restore_ratios(ratios: &mut [f32], norms: &[f32], _n: usize) {
    lx_par::par_bands_mut(ratios, 4, 1_024, |start, band| {
        for (p, px) in band.chunks_exact_mut(4).enumerate() {
            let k = start + p;
            for c in 0..4 {
                px[c] = clip_simd(px[c]) * norms[k];
            }
        }
    });
}

// --- the five colour sciences ---

#[inline]
fn split_spline(x: f32, s: &crate::Spline, c: usize) -> f32 {
    if c < 2
        && s.curve_type[0] == crate::CURVE_RATIONAL
        && s.curve_type[1] == crate::CURVE_POLY_4
        && x < s.latitude_min
    {
        let xi = s.latitude_min - x;
        let rat = xi * (xi * s.m2[0] + 1.0);
        s.m4[0] - (s.m1[0] * rat) * crate::rcp_newton(rat + s.m3[0])
    } else {
        filmic_spline(x, s)
    }
}

/// `filmic_split_v1` (filmicrgb.c:1391-1433), RVA 0x7530.
fn filmic_split_v1(
    input: &[f32],
    out: &mut [f32],
    work: Option<&Profile>,
    d: &Data,
    n: usize,
    inv_grey: f32,
    inv_range: f32,
) {
    for k in 0..n {
        let pix = &input[k * 4..k * 4 + 4];
        let mut temp = [0.0f32; 4];
        for c in 0..3 {
            // GIMPLE 14292 and real.asm 6760-6793 use packed RCP for R/G.
            let range = if c < 2 {
                crate::rcp_newton(d.dynamic_range)
            } else {
                inv_range
            };
            temp[c] = log_tonemapping_v1(pix[c], inv_grey, d.black_source, range);
        }
        // GIMPLE 15900-15909, 16230-16237 and real.asm 674e, 67f6-680b:
        // the linear luminance retains the scalar red log and adds R+B before G.
        let lum = if work.is_some_and(|p| p.nonlinearlut != 0) {
            matrix_luminance(work, &temp)
        } else {
            let red = log_tonemapping_v1(pix[0], inv_grey, d.black_source, inv_range);
            let coefficients =
                work.map_or([0.2225045, 0.7168786, 0.0606169, 0.0], |p| p.matrix_in[1]);
            (coefficients[0] * red + coefficients[2] * temp[2]) + coefficients[1] * temp[1]
        };
        let desat = filmic_desaturate_v1(lum, d.sigma_toe, d.sigma_shoulder, d.saturation);
        let mut pix_out = [0.0f32; 4];
        for c in 0..3 {
            pix_out[c] = split_spline(linear_saturation(temp[c], lum, desat), &d.spline, c);
        }
        for c in 0..4 {
            pix_out[c] = vector_clip(pix_out[c]);
        }
        for c in 0..4 {
            pix_out[c] = vector_pow(pix_out[c], d.output_power);
        }
        out[k * 4..k * 4 + 4].copy_from_slice(&pix_out);
    }
}

/// `filmic_split_v2_v3` (filmicrgb.c:1436-1481), RVA 0x88c0. The source says
/// "DO NOT REPLACE THE FOLLOWING BY DT_OMP_FOR_SIMD"; the emitted code keeps
/// three scalar `log2f` calls and one scalar `powf` per channel.
fn filmic_split_v2_v3(
    input: &[f32],
    out: &mut [f32],
    work: Option<&Profile>,
    d: &Data,
    n: usize,
    inv_grey: f32,
    inv_range: f32,
) {
    for k in 0..n {
        let pix = &input[k * 4..k * 4 + 4];
        let mut temp = [0.0f32; 3];
        for c in 0..3 {
            temp[c] = mx(pix[c], NORM_MIN);
        }
        let mapped = log_tonemapping_v2(&temp, inv_grey, d.black_source, inv_range);
        let temp4 = [mapped[0], mapped[1], mapped[2], 0.0];
        let lum = matrix_luminance(work, &temp4);
        let desat = filmic_desaturate_v2(lum, d.sigma_toe, d.sigma_shoulder, d.saturation);
        let mut pix_out = [0.0f32; 4];
        for c in 0..3 {
            pix_out[c] = split_spline(linear_saturation(mapped[c], lum, desat), &d.spline, c);
        }
        for c in 0..4 {
            pix_out[c] = vector_clip(pix_out[c]);
        }
        for c in 0..4 {
            pix_out[c] = vector_pow(pix_out[c], d.output_power);
        }
        out[k * 4..k * 4 + 4].copy_from_slice(&pix_out);
    }
}

/// `filmic_chroma_v1` (filmicrgb.c:1484-1537), RVA 0xb870.
fn filmic_chroma_v1(
    input: &[f32],
    out: &mut [f32],
    work: Option<&Profile>,
    d: &Data,
    variant: i32,
    n: usize,
    _inv_grey: f32,
    _inv_range: f32,
) {
    for k in 0..n {
        let pix = &input[k * 4..k * 4 + 4];
        let mut ratios = [0.0f32; 4];
        let mut norm = mx(get_pixel_norm(pix, variant, work), NORM_MIN);
        let inv_norm = 1.0 / norm;
        for c in 0..4 {
            ratios[c] = pix[c] * inv_norm;
        }
        let min_ratios = mn(mn(ratios[0], ratios[1]), ratios[2]);
        if min_ratios < 0.0 {
            for c in 0..4 {
                ratios[c] -= min_ratios;
            }
        }
        norm = log_tonemapping_v1_div(norm, d.grey_source, d.black_source, d.dynamic_range);
        let desat = filmic_desaturate_v1(norm, d.sigma_toe, d.sigma_shoulder, d.saturation);
        for c in 0..4 {
            ratios[c] *= norm;
        }
        let lum = matrix_luminance(work, &ratios);
        for c in 0..4 {
            ratios[c] = linear_saturation(ratios[c], lum, desat) * (1.0 / norm);
        }
        norm = crt::pow(clip_simd(filmic_spline(norm, &d.spline)), d.output_power);
        let mut pix_out = [0.0f32; 4];
        for c in 0..4 {
            pix_out[c] = ratios[c] * norm;
        }
        out[k * 4..k * 4 + 4].copy_from_slice(&pix_out);
    }
}

/// `filmic_chroma_v2_v3` (filmicrgb.c:1540-1611), RVA 0xb2f0.
fn filmic_chroma_v2_v3(
    input: &[f32],
    out: &mut [f32],
    work: Option<&Profile>,
    d: &Data,
    variant: i32,
    n: usize,
    colourscience: i32,
    _inv_grey: f32,
    _inv_range: f32,
) {
    for k in 0..n {
        let pix = &input[k * 4..k * 4 + 4];
        let mut norm = mx(get_pixel_norm(pix, variant, work), NORM_MIN);
        let mut ratios = [0.0f32; 4];
        let inv_norm = 1.0 / norm;
        for c in 0..4 {
            ratios[c] = pix[c] * inv_norm;
        }
        let min_ratios = mn(mn(ratios[0], ratios[1]), ratios[2]);
        if min_ratios < 0.0 {
            for c in 0..4 {
                ratios[c] -= min_ratios;
            }
        }
        norm = log_tonemapping_v2_1ch(norm, d.grey_source, d.black_source, d.dynamic_range);
        let desat = filmic_desaturate_v2(norm, d.sigma_toe, d.sigma_shoulder, d.saturation);
        norm = crt::pow(clip01(filmic_spline(norm, &d.spline)), d.output_power);
        for c in 0..4 {
            ratios[c] = mx(ratios[c] + (1.0 - ratios[c]) * (1.0 - desat), 0.0);
        }
        if colourscience == COLORSSCIENCE_V3 {
            norm /= mx(get_pixel_norm(&ratios, variant, work), NORM_MIN);
        }
        let mut pix_out = [0.0f32; 4];
        for c in 0..4 {
            pix_out[c] = ratios[c] * norm;
        }
        let max_pix = mx(mx(pix_out[0], pix_out[1]), pix_out[2]);
        if max_pix > 1.0 {
            for c in 0..4 {
                ratios[c] = crt::fmax(ratios[c] + (1.0 - max_pix), 0.0);
                pix_out[c] = clip01(ratios[c] * norm);
            }
        }
        out[k * 4..k * 4 + 4].copy_from_slice(&pix_out);
    }
}

/// `RGB_tone_mapping_v4` (filmicrgb.c:1816-1837).
#[inline]
fn rgb_tone_mapping_v4(
    pix_in: &[f32; 4],
    d: &Data,
    display_white: f32,
    inv_grey: f32,
    inv_range: f32,
) -> [f32; 4] {
    let mapped = log_tonemapping_v2(
        &[pix_in[0], pix_in[1], pix_in[2]],
        inv_grey,
        d.black_source,
        inv_range,
    );
    let mut out = [0.0f32; 4];
    for c in 0..3 {
        out[c] = split_spline(mapped[c], &d.spline, c);
    }
    for c in 0..4 {
        out[c] = if out[c].is_nan() {
            0.0
        } else {
            clamp_glib(out[c], 0.0, display_white)
        };
    }
    for c in 0..4 {
        out[c] = vector_pow(out[c], d.output_power);
    }
    out
}

/// `norm_tone_mapping_v4` (filmicrgb.c:1777-1813).
#[allow(clippy::too_many_arguments)]
fn norm_tone_mapping_v4(
    pix_in: &[f32; 4],
    variant: i32,
    work: Option<&Profile>,
    d: &Data,
    norm_min: f32,
    norm_max: f32,
    display_black: f32,
    display_white: f32,
    _inv_grey: f32,
    _inv_range: f32,
) -> [f32; 4] {
    let mut norm = clampf(get_pixel_norm(pix_in, variant, work), norm_min, norm_max);
    // `1/norm` once, then `pixel * recip` (`filmic_v5._omp_fn.0+0xC25A` `divss`,
    // `+0xC267` `mulps`). `pixel / norm` is a different rounding.
    let inv_norm = 1.0 / norm;
    let mut ratios = [0.0f32; 4];
    for c in 0..4 {
        ratios[c] = pix_in[c] * inv_norm;
    }
    norm = log_tonemapping_v2_1ch(norm, d.grey_source, d.black_source, d.dynamic_range);
    let mapped = filmic_spline(norm, &d.spline);
    norm = crt::pow(
        if mapped.is_nan() {
            display_white
        } else {
            clamp_glib(mapped, display_black, display_white)
        },
        d.output_power,
    );
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        out[c] = ratios[c] * norm;
    }
    out
}

/// `filmic_chroma_v4` (filmicrgb.c:1839-1890), RVA 0xc040.
fn filmic_chroma_v4(
    input: &[f32],
    out: &mut [f32],
    work: Option<&Profile>,
    export: Option<&Profile>,
    d: &Data,
    variant: i32,
    n: usize,
    display_black: f32,
    display_white: f32,
    inv_grey: f32,
    inv_range: f32,
) {
    let m = prepare_matrices(work, export);
    let norm_min = exp_tonemapping_v2(0.0, d.grey_source, d.black_source, d.dynamic_range);
    let norm_max = exp_tonemapping_v2(1.0, d.grey_source, d.black_source, d.dynamic_range);
    for k in 0..n {
        let pix_in = [
            input[k * 4],
            input[k * 4 + 1],
            input[k * 4 + 2],
            input[k * 4 + 3],
        ];
        let mut pix_out = norm_tone_mapping_v4(
            &pix_in,
            variant,
            work,
            d,
            norm_min,
            norm_max,
            display_black,
            display_white,
            inv_grey,
            inv_range,
        );
        let (ych_orig, scalar_hue) = rgb_to_ych_with_scalar_hue(&pix_in, &m.input_matrix_trans);
        let mut ych_final = rgb_to_ych(&pix_out, &m.input_matrix_trans);
        gamut_mapping_with_scalar_hue(
            &mut ych_final,
            &ych_orig,
            &mut pix_out,
            &m,
            display_black,
            display_white,
            d.saturation,
            scalar_hue,
        );
        out[k * 4..k * 4 + 4].copy_from_slice(&pix_out);
    }
}

/// `filmic_split_v4` (filmicrgb.c:1892-1943), RVA 0x9b40.
fn filmic_split_v4(
    input: &[f32],
    out: &mut [f32],
    work: Option<&Profile>,
    export: Option<&Profile>,
    d: &Data,
    n: usize,
    display_black: f32,
    display_white: f32,
    inv_grey: f32,
    inv_range: f32,
) {
    let m = prepare_matrices(work, export);
    for k in 0..n {
        let pix_in = [
            input[k * 4],
            input[k * 4 + 1],
            input[k * 4 + 2],
            input[k * 4 + 3],
        ];
        let mut pix_out = rgb_tone_mapping_v4(&pix_in, d, display_white, inv_grey, inv_range);
        let (ych_orig, scalar_hue) = rgb_to_ych_with_scalar_hue(&pix_in, &m.input_matrix_trans);
        let mut ych_final = rgb_to_ych(&pix_out, &m.input_matrix_trans);
        ych_final[1] = mn(ych_orig[1], ych_final[1]);
        gamut_mapping_with_scalar_hue(
            &mut ych_final,
            &ych_orig,
            &mut pix_out,
            &m,
            display_black,
            display_white,
            d.saturation,
            scalar_hue,
        );
        out[k * 4..k * 4 + 4].copy_from_slice(&pix_out);
    }
}

/// `filmic_v5` (filmicrgb.c:1946-2004), RVA 0xcb70.
fn filmic_v5(
    input: &[f32],
    out: &mut [f32],
    work: Option<&Profile>,
    export: Option<&Profile>,
    d: &Data,
    n: usize,
    display_black: f32,
    display_white: f32,
    inv_grey: f32,
    inv_range: f32,
) {
    let m = prepare_matrices(work, export);
    let norm_min = exp_tonemapping_v2(0.0, d.grey_source, d.black_source, d.dynamic_range);
    let norm_max = exp_tonemapping_v2(1.0, d.grey_source, d.black_source, d.dynamic_range);
    for k in 0..n {
        let pix_in = [
            input[k * 4],
            input[k * 4 + 1],
            input[k * 4 + 2],
            input[k * 4 + 3],
        ];
        let naive = rgb_tone_mapping_v4(&pix_in, d, display_white, inv_grey, inv_range);
        let max_rgb = norm_tone_mapping_v4(
            &pix_in,
            method::MAX_RGB,
            work,
            d,
            norm_min,
            norm_max,
            display_black,
            display_white,
            inv_grey,
            inv_range,
        );
        let mut pix_out = [0.0f32; 4];
        for c in 0..4 {
            // `(0.5+sat)*max_rgb` first, then add `(0.5-sat)*naive`
            // (`filmic_v5._omp_fn.0+0xAC7` `mulps`, `+0xAE1` `addps`).
            pix_out[c] = (0.5 + d.saturation) * max_rgb[c] + (0.5 - d.saturation) * naive[c];
        }
        let (ych_orig, scalar_hue) = rgb_to_ych_with_scalar_hue(&pix_in, &m.input_matrix_trans);
        let mut ych_final = rgb_to_ych(&pix_out, &m.input_matrix_trans);
        ych_final[1] = crt::fmin(ych_orig[1], ych_final[1]);
        gamut_mapping_with_scalar_hue(
            &mut ych_final,
            &ych_orig,
            &mut pix_out,
            &m,
            display_black,
            display_white,
            0.0,
            scalar_hue,
        );
        out[k * 4..k * 4 + 4].copy_from_slice(&pix_out);
    }
}

// --- process (filmicrgb.c:2083-2222), RVA 0x2480 ---

/// Intermediate values of the v6/v7 path for one pixel, for the oracle test's
/// diagnostics. Not used by [`process`].
pub fn debug_v5_pixel(
    d: &Data,
    work: Option<&Profile>,
    export: Option<&Profile>,
    px: &[f32; 4],
    display_black: f32,
    display_white: f32,
) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let inv_grey = 1.0 / d.grey_source;
    let inv_range = 1.0 / d.dynamic_range;
    let naive = rgb_tone_mapping_v4(px, d, display_white, inv_grey, inv_range);
    let norm_min = exp_tonemapping_v2(0.0, d.grey_source, d.black_source, d.dynamic_range);
    let norm_max = exp_tonemapping_v2(1.0, d.grey_source, d.black_source, d.dynamic_range);
    let max_rgb = norm_tone_mapping_v4(
        px,
        method::MAX_RGB,
        work,
        d,
        norm_min,
        norm_max,
        display_black,
        display_white,
        inv_grey,
        inv_range,
    );
    let mut pix_out = [0.0f32; 4];
    for c in 0..4 {
        pix_out[c] = (0.5 + d.saturation) * max_rgb[c] + (0.5 - d.saturation) * naive[c];
    }
    let m = prepare_matrices(work, export);
    let ych_orig = rgb_to_ych(px, &m.input_matrix_trans);
    (pix_out, ych_orig, naive, max_rgb)
}

/// The pipeline state `process` reads. `roi_*` and `iscale` come from the
/// `dt_iop_roi_t` pair and the piece; the profile pointers are the ones
/// `dt_ioppr_get_pipe_work_profile_info` / `_output_profile_info` return.
pub struct Ctx<'a> {
    pub roi_width: usize,
    pub roi_height: usize,
    pub roi_scale: f32,
    pub iscale: f32,
    pub buf_w: u32,
    pub buf_h: u32,
    pub fast_pipe: bool,
    pub work: Option<&'a Profile>,
    pub export: Option<&'a Profile>,
}

/// `process` on `pixels` RGBA f32 pixels. `out` receives channels 0-2; lane 3
/// is left at whatever the caller passed in (the CPU path has no final alpha
/// copy, and the split paths start the fourth slot at zero).
pub fn process(d: &Data, ctx: &Ctx, input: &[f32], pixels: usize, out: &mut [f32]) {
    let n = pixels * 4;
    if input.len() < n || out.len() < n {
        return;
    }
    let width = ctx.roi_width;
    let height = ctx.roi_height;
    // `scale = fmaxf(piece->iscale / roi_in->scale, 1.f)` (`+0x37F`).
    let scale = crt::fmax(ctx.iscale / ctx.roi_scale, 1.0);

    // `recover_highlights = data->enable_highlight_reconstruction &&
    // mask_clipped_pixels(...)`, where the function returns `clipped > 9`.
    let run_fast = ctx.fast_pipe;
    let mut tone_input: Option<Vec<f32>> = None;
    if d.enable_highlight_reconstruction != 0 {
        let (mask, clipped) =
            mask_clipped_pixels(input, d.normalize, d.reconstruct_feather, width, height);
        // The GUI mask view returns early; no capture has a GUI, so the only
        // consumers left are the reconstruction and the tone map.
        if !run_fast && clipped > 9 {
            let inpainted = inpaint_noise(
                input,
                &mask,
                d.noise_level / scale,
                d.reconstruct_threshold,
                d.noise_distribution,
                width,
                height,
            );
            let scales = get_scales(ctx.roi_scale, ctx.iscale, ctx.buf_w, ctx.buf_h);
            let mut recon = vec![0.0f32; n];
            reconstruct_highlights(
                &inpainted,
                &mask,
                &mut recon,
                RECONSTRUCT_RGB,
                d,
                scales,
                width,
                height,
            );
            if d.high_quality_reconstruction > 0 {
                let mut norms = vec![0.0f32; width * height];
                let mut ratios = vec![0.0f32; n];
                for _ in 0..d.high_quality_reconstruction {
                    compute_ratios(
                        &recon,
                        &mut norms,
                        &mut ratios,
                        ctx.work,
                        METHOD_EUCLIDEAN_NORM_V1,
                        width * height,
                    );
                    reconstruct_highlights(
                        &ratios,
                        &mask,
                        &mut recon,
                        RECONSTRUCT_RATIOS,
                        d,
                        scales,
                        width,
                        height,
                    );
                    // `restore_ratios(reconstructed, norms, ...)`
                    // (filmicrgb.c:2170) — the accumulator, not `ratios`.
                    restore_ratios(&mut recon, &norms, width * height);
                }
            }
            tone_input = Some(recon);
        }
    }
    let inbuf: &[f32] = tone_input.as_deref().unwrap_or(input);

    // `powf(spline.y[4], output_power)` and `powf(spline.y[0], output_power)`.
    let white_display = crt::pow(d.spline.y[4], d.output_power);
    let black_display = crt::pow(d.spline.y[0], d.output_power);

    // Both old sciences hoist `1/grey_source` and `1/dynamic_range`
    // (`filmic_split_v1._omp_fn.0+0x2AD`/`+0x2B5`, `+0x2C1`/`+0x2C9`).
    let inv_grey = 1.0 / d.grey_source;
    let inv_range = 1.0 / d.dynamic_range;

    // The reconstruction above is a full-frame, neighborhood-dependent pass.
    // Once `inbuf` is fixed, each tone-mapping pixel is independent. Preserve
    // every existing per-pixel operation and split only the output into bands.
    lx_par::par_bands_mut(&mut out[..n], 4, 1_024, |i0, band| {
        let start = i0 * 4;
        let band_input = &inbuf[start..start + band.len()];
        let band_pixels = band.len() / 4;
        if d.version == COLORSSCIENCE_V5 {
            filmic_v5(
                band_input,
                band,
                ctx.work,
                ctx.export,
                d,
                band_pixels,
                black_display,
                white_display,
                inv_grey,
                inv_range,
            );
        } else if d.preserve_color == METHOD_NONE {
            match d.version {
                COLORSSCIENCE_V1 => filmic_split_v1(
                    band_input,
                    band,
                    ctx.work,
                    d,
                    band_pixels,
                    inv_grey,
                    inv_range,
                ),
                COLORSSCIENCE_V2 | COLORSSCIENCE_V3 => filmic_split_v2_v3(
                    band_input,
                    band,
                    ctx.work,
                    d,
                    band_pixels,
                    inv_grey,
                    inv_range,
                ),
                COLORSSCIENCE_V4 => filmic_split_v4(
                    band_input,
                    band,
                    ctx.work,
                    ctx.export,
                    d,
                    band_pixels,
                    black_display,
                    white_display,
                    inv_grey,
                    inv_range,
                ),
                _ => {}
            }
        } else {
            match d.version {
                COLORSSCIENCE_V1 => filmic_chroma_v1(
                    band_input,
                    band,
                    ctx.work,
                    d,
                    d.preserve_color,
                    band_pixels,
                    inv_grey,
                    inv_range,
                ),
                COLORSSCIENCE_V2 | COLORSSCIENCE_V3 => filmic_chroma_v2_v3(
                    band_input,
                    band,
                    ctx.work,
                    d,
                    d.preserve_color,
                    band_pixels,
                    d.version,
                    inv_grey,
                    inv_range,
                ),
                COLORSSCIENCE_V4 => filmic_chroma_v4(
                    band_input,
                    band,
                    ctx.work,
                    ctx.export,
                    d,
                    d.preserve_color,
                    band_pixels,
                    black_display,
                    white_display,
                    inv_grey,
                    inv_range,
                ),
                _ => {}
            }
        }
    });
}
