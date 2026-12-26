//! Eight pixels at a time. Each function repeats its scalar twin in `lib.rs`
//! operation by operation, so every lane returns the same bits. A branch
//! becomes a choice between both results. Full Bradford is not covered.
//!
//! `crt::max` against a literal zero gives +0 for -0: the compiler turns that
//! `fmaxf` into `maxps`, and the oracle agrees. `max` below is `maxps`. Against
//! a computed value the runtime decides, and `fmax` follows it.

use crate::*;
use lx_vmath::lanes::*;

type V = [F; 3];

#[inline(always)]
fn dot(a: V, b: &[f32; 4]) -> F { (a[2] * b[2] + a[0] * b[0]) + a[1] * b[1] }

/// `max_nan` at zero, when clipping is on.
#[inline(always)]
fn floored(v: V, clip: bool) -> V { if clip { each3!(v in v => max(v, f(0.0))) } else { v } }

/// One coordinate moved toward the white point, never past it.
#[inline(always)]
fn toward(uv: F, delta: F, correction: F, white: f32) -> F {
    let moved = correction * delta + uv;
    let white = f(white);
    pick(uv.gt(white), fmax(moved, white), fmin(moved, white))
}

/// `gamut_mapping`
#[inline(always)]
fn gamut(input: V, compression: f32, clip: bool) -> V {
    let sum = input[0] + input[1] + input[2];
    let light = input[1];
    let some = sum.gt(f(0.0));
    let x = pick(some, input[0] / sum, f(D50_XY[0]));
    let y = pick(some, input[1] / sum, f(D50_XY[1]));
    let den = -2.0 * x + 12.0 * y + 3.0;
    let uv = [4.0 * x / den, 9.0 * y / den];
    let delta = [D50_UV[0] - uv[0], D50_UV[1] - uv[1]];
    let distance = (delta[0] * delta[0] + delta[1] * delta[1]) * light;
    let correction = if compression == 0.0 { f(0.0) } else { distance.powf(compression) };
    let u = toward(uv[0], delta[0], correction, D50_UV[0]);
    let v = toward(uv[1], delta[1], correction, D50_UV[1]);
    let den = (6.0 * u + 12.0) - 16.0 * v;
    let (mut x, mut y) = ((9.0 * u) / den, (4.0 * v) / den);
    if clip {
        (x, y) = (max(x, f(0.0)), max(y, f(0.0)));
    }
    y = fmax(y, f(NORM_MIN));
    let scale = x + y;
    let over = scale.ge(f(1.0));
    (x, y) = (pick(over, x / scale, x), pick(over, y / scale, y));
    let bad = y.eq(f(0.0));
    each3!(v in [(x * light) / y, light, ((1.0 - (x + y)) * light) / y] => pick(bad, f(0.0), v))
}

/// `luma_chroma`. Its norm and average are at least `NORM_MIN`, even for NaN,
/// so its pass-through branch never runs.
#[inline(always)]
fn luma_chroma(input: V, saturation: &[f32; 4], lightness: &[f32; 4], version: Version) -> V {
    let least = f(NORM_MIN);
    let mut norm = fmax(((input[2] * input[2] + input[1] * input[1]) + input[0] * input[0]).sqrt(), least);
    let avg = fmax(((input[1] + input[2]) + input[0]) * ONE_THIRD, least);
    let mix = dot(input, lightness);
    let v3 = version == Version::V3;
    let scale = if v3 { SQRT3 / norm } else { 1.0 / norm };
    let out = each3!(v in input => v * scale);
    if v3 { norm = norm * INVERSE_SQRT_3; }
    let ratio = if version == Version::V1 {
        let mut sum = f(0.0);
        for c in 0..3 {
            let d = 1.0 - out[c];
            sum = sum + d * d * saturation[c];
        }
        sum
    } else {
        dot(out, saturation) * ONE_THIRD
    };
    let out = each3!(v in out => {
        let floor = pick(v.lt(f(0.0)), v, f(0.0));
        fmax((1.0 - v) * ratio + v, floor)
    });
    if v3 {
        let length = fmax((out[2] * out[2] + (out[1] * out[1] + out[0] * out[0])).sqrt(), least);
        norm = (norm * SQRT3) / length;
    }
    norm = norm * max(1.0 + mix / avg, f(0.0));
    each3!(v in out => v * norm)
}

#[inline(always)]
fn matrices(kind: Adaptation) -> Option<(Matrix, Matrix)> {
    const BRADFORD: (Matrix, Matrix) =
        (colormatrix_transpose(&XYZ_TO_BRADFORD_LMS), colormatrix_transpose(&BRADFORD_LMS_TO_XYZ));
    const CAT16: (Matrix, Matrix) =
        (colormatrix_transpose(&XYZ_TO_CAT16_LMS), colormatrix_transpose(&CAT16_LMS_TO_XYZ));
    match kind {
        Adaptation::FullBradford | Adaptation::LinearBradford => Some(BRADFORD),
        Adaptation::Cat16 => Some(CAT16),
        _ => None,
    }
}

/// `adapt`
#[inline(always)]
fn adapt(v: V, m: &LoopMatrices, piece: &Piece) -> V {
    let white = &piece.illuminant;
    match m.kind {
        Adaptation::LinearBradford => {
            const D50_LMS: [f32; 3] = [0.996078, 1.020646, 0.818155];
            let lms = apply(&m.rgb_to_lms_t, v);
            each3!(c => D50_LMS[c] * (lms[c] / white[c]))
        }
        Adaptation::Cat16 => {
            const D50_LMS: [f32; 3] = [0.994535, 1.000997, 0.833036];
            let lms = apply(&m.rgb_to_lms_t, v);
            each3!(c => lms[c] * D50_LMS[c] / white[c])
        }
        Adaptation::Xyz => {
            const D50_XYZ: [f32; 3] = [0.9642119944211994, 1.0, 0.8251882845188288];
            let xyz = apply(&m.rgb_to_xyz_t, v);
            each3!(c => xyz[c] * D50_XYZ[c] / white[c])
        }
        _ => v,
    }
}

/// `pixel` on the leading groups of eight. Returns their floats.
///
/// # Safety
/// The processor must have AVX2 and FMA, and the adaptation must not be full Bradford.
#[target_feature(enable = "avx2,fma")]
pub(crate) unsafe fn render(piece: &Piece, m: &LoopMatrices, src: &[f32], dst: &mut [f32]) -> usize {
    let clip = piece.clip;
    let lms = matrices(m.kind);
    let plain = lms.is_none() && m.kind != Adaptation::Xyz;
    groups(src, dst, |[r, g, b, a]| {
        let v = each3!(v in [r, g, b] => fmax(v, f(if clip { 0.0 } else { -f32::MAX })));
        let xyz = floored(apply(&m.mix_to_xyz_t, adapt(v, m, piece)), clip);
        let mapped = gamut(xyz, piece.gamut, clip);
        let basis = if let Some((to_lms, _)) = &lms {
            apply(to_lms, mapped)
        } else if plain {
            apply(&m.xyz_to_rgb_t, mapped)
        } else {
            mapped
        };
        let graded = floored(luma_chroma(floored(basis, clip), &piece.saturation, &piece.lightness, piece.version), clip);
        if piece.apply_grey {
            let grey = max(dot(graded, &piece.grey), f(0.0));
            return [grey, grey, grey, a];
        }
        let xyz = if let Some((_, to_xyz)) = &lms {
            apply(to_xyz, graded)
        } else if plain {
            apply(&m.rgb_to_xyz_t, graded)
        } else {
            graded
        };
        let xyz = floored(xyz, clip);
        let t = &m.xyz_to_rgb_t;
        let rgb = each3!(r => t[0][r] * xyz[0] + (t[1][r] * xyz[1] + t[2][r] * xyz[2]));
        let [r, g, b] = floored(rgb, clip);
        [r, g, b, a]
    })
}
