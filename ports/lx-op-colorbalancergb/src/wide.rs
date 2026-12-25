//! Eight pixels at a time through the default (darktable UCS) path.
//!
//! Each function repeats its scalar twin in `lib.rs` and `color.rs`, operation
//! by operation and in the same order, so every lane returns the same bits.
//! A branch becomes a choice between both results. The alpha lane is left out:
//! the padded matrices make it zero on every pixel.

use crate::color::*;
use crate::math::*;
use crate::Pipe;
use lx_vmath::lanes::*;
use std::arch::x86_64::*;

type V = [F; 3];

#[inline(always)]
fn clipneg(v: V) -> V { v.map(|v| max(v, f(0.0))) }
/// `scalar_product` with one constant side.
#[inline(always)]
fn dot(a: V, b: Pix) -> F { (a[0] * b[0] + a[2] * b[2]) + a[1] * b[1] }

#[inline(always)]
fn lms_to_yrg(lms: V) -> V {
    let y = 0.68990272 * lms[0] + 0.34832189 * lms[1];
    let a = lms[0] + lms[1] + lms[2];
    let none = a.eq(f(0.0));
    let reciprocal = pick(none, f(0.0), 1.0 / a);
    let rgb = apply(&LMS_TO_FILMLIGHT_RGB_TRANS, lms.map(|v| pick(none, f(0.0), v * reciprocal)));
    [y, rgb[0], rgb[1]]
}

#[inline(always)]
fn yrg_to_lms([y, r, g]: V) -> V {
    let lms = apply(&FILMLIGHT_RGB_TO_LMS_TRANS, [r, g, 1.0 - (r + g)]);
    let denom = 0.68990272 * lms[0] + 0.34832189 * lms[1];
    let a = pick(denom.eq(f(0.0)), f(0.0), y / denom);
    lms.map(|v| v * a)
}

#[inline(always)]
fn gamut_check(c: F, cos_h: F, sin_h: F) -> F {
    let (r, g) = (cos_h * c, sin_h * c);
    let mut max_c = c;
    max_c = pick(r.lt(f(-D65_R)), fmin(-D65_R / cos_h, max_c), max_c);
    max_c = pick(g.lt(f(-D65_G)), fmin(-D65_G / sin_h, max_c), max_c);
    const EDGE: f32 = 2.37264573574066162109375e-1;
    pick((r + g).gt(f(EDGE)), fmin(EDGE / (cos_h + sin_h), max_c), max_c)
}

/// `vector_powf` for one channel.
#[inline(always)]
fn poly_pow(x: F, power: f32) -> F {
    unsafe {
        let bits = _mm256_castps_si256(x.0);
        let mant = F(_mm256_castsi256_ps(_mm256_or_si256(
            _mm256_and_si256(bits, _mm256_set1_epi32(0x007f_ffff)), _mm256_set1_epi32(0x3f80_0000))));
        let exp = _mm256_srli_epi32::<23>(_mm256_and_si256(bits, _mm256_set1_epi32(0x7f80_0000)));
        let exp = F(_mm256_cvtepi32_ps(_mm256_sub_epi32(exp, _mm256_set1_epi32(127))));
        let logmant = (((0.0596515482674574969533 * mant - 0.465725644288844778798) * mant
            + 1.48116647521213171641) * mant - 2.52074962577807006663) * mant + 2.8882704548164776201;
        let log = (logmant * (mant - 1.0) + exp) * power;
        let x = max(min(log, f(129.0)), f(-126.99999));
        const NEAREST: i32 = _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC;
        let whole = F(_mm256_round_ps::<NEAREST>((x - 0.5).0));
        let part = x - whole;
        let scale = _mm256_slli_epi32::<23>(_mm256_add_epi32(_mm256_set1_epi32(127), _mm256_cvttps_epi32(whole.0)));
        F(_mm256_castsi256_ps(scale))
            * ((((1.3534167e-2 * part + 5.2011464e-2) * part + 2.4144275e-1) * part + 6.9300383e-1) * part
                + 1.0000026)
    }
}

/// `opacity_masks`
#[inline(always)]
fn masks(x: F, pipe: &Pipe<'_>) -> (V, V) {
    let d = pipe.d;
    let offset = x - d.mask_grey_fulcrum;
    let norm = offset / d.mask_grey_fulcrum;
    let alpha = 1.0 / (1.0 + (norm * d.shadows_weight).exp());
    let beta = 1.0 / (1.0 + (-norm * d.highlights_weight).exp());
    let (alpha_comp, beta_comp) = (1.0 - alpha, 1.0 - beta);
    let gamma_exp = (offset * (d.mask_grey_fulcrum - x) * (d.midtones_weight * 0.25)).exp() * 8.0;
    let both = alpha_comp * beta_comp;
    let gamma = both * both * gamma_exp;
    ([alpha, gamma, beta], [alpha_comp, 1.0 - gamma, beta_comp])
}

/// `pixel_front`
#[inline(always)]
fn front(rgb: V, pipe: &Pipe<'_>) -> (V, V) {
    let d = pipe.d;
    let yrg = lms_to_yrg(apply(&pipe.input_t, clipneg(rgb)));
    let (r, g) = (yrg[1] - D65_R, yrg[2] - D65_G);
    let mut c = hypot(g, r);
    let some = c.ne(f(0.0));
    let (cos_h, sin_h) = (pick(some, r / c, f(1.0)), pick(some, g / c, f(0.0)));
    let y = max(yrg[0], f(0.0));

    let (opacities, comp) = if pipe.masks_idle {
        ([f(0.0); 3], [f(1.0); 3])
    } else {
        masks(y.powf(crate::MASK_GAMMA), pipe)
    };
    let (cos_h, sin_h) = (pipe.hue_r00 * cos_h + pipe.hue_r01 * sin_h, pipe.hue_r10 * cos_h + pipe.hue_r11 * sin_h);

    let boost = d.chroma_global
        + ((opacities[0] * d.chroma[0] + opacities[2] * d.chroma[2]) + opacities[1] * d.chroma[1]);
    let vibrance = if pipe.vibrance_idle { f(0.0) } else { d.vibrance * (1.0 - c.powf(d.vibrance.abs())) };
    c = c * max(1.0 + (vibrance + boost), f(0.0));
    c = gamut_check(c, cos_h, sin_h);

    let lms = yrg_to_lms([y, c * cos_h + D65_R, c * sin_h + D65_G]);
    let mut rgb = apply(&LMS_TO_FILMLIGHT_RGB_TRANS, lms);
    for i in 0..3 {
        let v = rgb[i] + d.global[i];
        let v = v * (comp[2] * (comp[0] + opacities[0] * d.shadows[i]) + opacities[2] * d.highlights[i]);
        let sign = pick(v.lt(f(0.0)), f(-1.0), f(1.0));
        rgb[i] = poly_pow(v.abs() / d.white_fulcrum, d.midtones[i]) * sign * d.white_fulcrum;
    }

    let mut yrg = lms_to_yrg(apply(&FILMLIGHT_RGB_TO_LMS_TRANS, rgb));
    let y_mid = max(yrg[0] / d.white_fulcrum, f(0.0));
    let y = (if pipe.midtones_y_one { y_mid } else { y_mid.powf(d.midtones_y) }) * d.white_fulcrum;
    let y = y / d.grey_fulcrum;
    yrg[0] = d.grey_fulcrum * if pipe.contrast_one { y } else { y.powf(d.contrast) };
    (apply(&LMS_2006_D65_TO_XYZ_D65_TRANS, yrg_to_lms(yrg)), opacities)
}

/// The divisor kept away from zero in both UCS chromaticity transforms.
#[inline(always)]
fn away_from_zero(v: F) -> F { pick(v.ge(f(0.0)), max(f(FLT_MIN), v), min(f(-FLT_MIN), v)) }

/// `xyy_to_dt_ucs_hcb`
#[inline(always)]
fn xyy_to_hcb(xyy: V, l_white: f32) -> V {
    let mut uvd = [f(0.0); 3];
    for c in 0..3 { uvd[c] = UV_X[c] * xyy[0] + UV_Y[c] * xyy[1] + UV_OFFSETS[c]; }
    let div = away_from_zero(uvd[2]);
    let star = |c: usize| {
        let v = uvd[c] / div;
        UV_FACTORS[c] * v / (v.abs() + UV_HALF[c])
    };
    let s = [star(0), star(1)];
    let uv = [-1.124983854323892 * s[0] - 0.980483721769325 * s[1],
              1.86323315098672 * s[0] + 1.971853092390862 * s[1]];
    let y_hat = xyy[2].powf(0.631651345306265);
    let l_star = UCS_L_STAR_RANGE * y_hat / (y_hat + 1.12426773749357);
    let m2 = uv[1] * uv[1] + uv[0] * uv[0];
    let reciprocal = 1.0 / l_white;
    let chroma = (reciprocal * 15.93299388885498)
        * (l_star.powf(0.6523997783660889) * m2.powf(0.6007556915283203));
    let brightness = l_star * ((chroma.powf(1.3365422487258911) + 1.0) * reciprocal);
    [atan2(uv[1], uv[0]), chroma, brightness]
}

/// `soft_clip`
#[inline(always)]
fn soft_clip(x: F, soft: F, hard: F) -> F {
    let norm = hard - soft;
    pick(x.gt(soft), soft + (1.0 - (-(x - soft) / norm).exp()) * norm, x)
}

/// `lookup_gamut`
#[inline(always)]
fn lookup(lut: &[f32; LUT_ELEM], hue: F) -> F {
    let x = (hue + M_PI_F) * 81.4873275756836;
    let (before, after) = (x.floor(), x.ceil());
    unsafe {
        let ring = _mm256_set1_epi32(LUT_ELEM as i32 - 1);
        let i = _mm256_and_si256(_mm256_cvttps_epi32(before.0), ring);
        let j = _mm256_and_si256(_mm256_cvttps_epi32(after.0), ring);
        // The mask keeps every index inside the 512 entries.
        let y = F(_mm256_i32gather_ps::<4>(lut.as_ptr(), i));
        let next = F(_mm256_i32gather_ps::<4>(lut.as_ptr(), j));
        pick(F(_mm256_castsi256_ps(_mm256_cmpeq_epi32(i, j))), y, y + (x - before) * (next - y))
    }
}

/// `dt_ucs_jch_to_xyz`
#[inline(always)]
fn jch_to_xyz(jch: V, l_white: f32) -> V {
    let l = jch[0] * l_white;
    let l_star = pick(l.ge(f(0.0)), pick(l.le(f(UCS_L_STAR_UPPER)), l, f(UCS_L_STAR_UPPER)), f(0.0));
    let black = l_star.eq(f(0.0));
    // Black lanes are replaced below. One keeps them away from a pole.
    let m = ((jch[1] * (l_white * 0.06276284158229828)) * pick(black, f(1.0), l_star).powf(-0.6523997783660889))
        .powf(0.8322850678616855);
    let m = pick(black, f(0.0), m);
    let (u, v) = (m * jch[2].each(f32::cos), m * jch[2].each(f32::sin));
    let star = [-5.037522385190711 * u - 2.504856328185843 * v, 4.760029407436461 * u + 2.874012963239247 * v];
    let uv = |c: usize| -UV_HALF[c] * star[c] / (star[c].abs() - UV_FACTORS[c]);
    let (u, v) = (uv(0), uv(1));
    let row = |c: usize| XY_U[c] * u + XY_V[c] * v + XY_OFFSETS[c];
    let xyd = [row(0), row(1), row(2)];
    let div = away_from_zero(xyd[2]);
    let (x, y, xy_sum) = (xyd[0] / div, xyd[1] / div, (xyd[0] + xyd[1]) / div);
    let light = (1.12426773749357 * l_star / (UCS_L_STAR_RANGE - l_star)).powf(1.5831518565279648);
    let bad = y.eq(f(0.0));
    [light * x / y, light, light * (1.0 - xy_sum) / y].map(|v| pick(bad, f(0.0), v))
}

/// The darktable UCS half of `pixel_perceptual`.
#[inline(always)]
fn perceptual(xyz: V, opacities: V, pipe: &Pipe<'_>) -> V {
    let d = pipe.d;
    let xyz = clipneg(xyz);
    let sum = xyz[0] + xyz[1] + xyz[2];
    let some = sum.gt(f(0.0));
    let xyy = [pick(some, xyz[0] / sum, f(d65_x())), pick(some, xyz[1] / sum, f(d65_y())), xyz[1]];
    let hcb = xyy_to_hcb(xyy, pipe.l_white);
    let radius = hypot(hcb[1], hcb[2]);
    let some = radius.gt(f(0.0));
    let (sin_t, cos_t) = (pick(some, hcb[1] / radius, f(0.0)), pick(some, hcb[2] / radius, f(0.0)));
    let p = max(f(FLT_MIN), hcb[1]);
    let w = sin_t * hcb[1] + cos_t * hcb[2];
    let saturation = dot(opacities, d.saturation);
    let a = pick((d.saturation_global + saturation).gt(f(-1.0)), (1.0 + d.saturation_global) + saturation, f(0.0));
    let b = max((1.0 + d.brilliance_global) + dot(opacities, d.brilliance), f(0.0));
    let max_a = hypot(p, w) / p;
    let a = soft_clip(a, 0.5 * max_a, max_a);
    let p_prime = (a - 1.0) * p;
    let w_prime = ((p * p) * (1.0 - a * a) + w * w).sqrt() * b;
    let c = max(cos_t * p_prime + sin_t * w_prime, f(0.0));
    let bright = max((-sin_t) * p_prime + cos_t * w_prime, f(0.0));
    let j = bright / (c.powf(1.33654221029386) + 1.0);

    let max_colorfulness = lookup(&pipe.gamut, hcb[0]);
    let max_chroma = ((1.0 / pipe.l_white) * 15.93299388885498)
        * ((j * pipe.l_white).powf(0.6523997524738018) * max_colorfulness.powf(0.6007556915283203));
    let edge = j * (max_chroma.powf(1.33654221029386) + 1.0);
    let edge = pick(edge.gt(f(0.0)), max_chroma / edge, f(0.0));
    let s = soft_clip(pick(bright.gt(f(0.0)), c / bright, f(0.0)), 0.8 * edge, edge);
    let chroma = s * bright;
    jch_to_xyz([bright / (chroma.powf(1.33654221029386) + 1.0), chroma, hcb[0]], pipe.l_white)
}

/// Whether [`render`] covers this grade on this machine.
#[inline]
pub fn covers(pipe: &Pipe<'_>) -> bool {
    pipe.d.saturation_formula == crate::SaturationFormula::DtUcs && lx_vmath::available()
}

/// Grade the leading whole groups of eight RGBA pixels and return how many
/// floats they take. The caller grades the rest.
///
/// # Safety
/// The processor must have AVX2 and FMA.
#[target_feature(enable = "avx2,fma")]
pub unsafe fn render(src: &[f32], dst: &mut [f32], pipe: &Pipe<'_>) -> usize {
    groups(src, dst, |[r, g, b, _]| {
        let (xyz, opacities) = front([r, g, b], pipe);
        let [r, g, b] = clipneg(apply(&pipe.output_t, perceptual(xyz, opacities, pipe)));
        [r, g, b, f(0.0)]
    })
}
