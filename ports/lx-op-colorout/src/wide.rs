//! Eight pixels at a time. Each function repeats its scalar twin in `lib.rs`
//! operation by operation, so every lane returns the same bits.

use crate::{LUT_SAMPLES, Piece};
use lx_vmath::lanes::*;

/// The inverse Lab curve. As a closure it could stay a call of its own, outside
/// AVX2 code, where every operator is a call too.
#[inline(always)]
fn inverse(v: F) -> F {
    const KAPPA: f32 = 24389.0 / 27.0;
    pick(v.gt(f(0.20689655172413796)), (v * v) * v, (116.0 * v + -16.0) * (1.0f32 / KAPPA))
}

/// `lab_to_linear_rgb`.
#[inline(always)]
fn linear([l, a, b, _]: [F; 4], m: &[[f32; 4]; 3]) -> [F; 4] {
    let y = (l + 16.0) * (1.0f32 / 116.0);
    let x = (a + 0.0) * (1.0f32 / 500.0) + y;
    let z = (b + 0.0) * (-1.0f32 / 200.0) + y;
    let (x, y, z) = (0.9642 * inverse(x), 1.0 * inverse(y + y * 0.0), 0.8249 * inverse(z));
    let [r, g, b] = each3!(r => m[0][r] * x + m[1][r] * y + m[2][r] * z);
    [r, g, b, m[0][3] * x + m[1][3] * y + m[2][3] * z]
}

/// `lerp_lut` below one and `eval_exp` from there on.
#[inline(always)]
fn curve(lut: &[f32; LUT_SAMPLES], coeff: &[f32; 3], v: F) -> F {
    let below = v.lt(f(1.0));
    // Lanes at or above one read the first entry and are replaced.
    let z = pick(below, max(v, f(0.0)), f(0.0));
    let at = z * (LUT_SAMPLES as f32 - 1.0);
    let whole = at.trunc();
    let part = at - whole;
    let (low, high) = pairs(lut, whole);
    let inside = low * (1.0 - part) + high * part;
    if below.all() { return inside; }
    pick(below, inside, coeff[1] * (v * coeff[0]).powf(coeff[2]))
}

/// The matrix branches of `process` on the leading groups of eight.
///
/// # Safety
/// The processor must have AVX2 and FMA.
#[target_feature(enable = "avx2,fma")]
pub unsafe fn render(piece: &Piece, m: &[[f32; 4]; 3], curves: bool, src: &[f32], dst: &mut [f32]) -> usize {
    let luts: [Option<&[f32; LUT_SAMPLES]>; 3] =
        std::array::from_fn(|c| piece.lut[c].as_ref().filter(|_| curves).and_then(|lut| lut.first_chunk()));
    groups(src, dst, |lab| {
        let mut rgb = linear(lab, m);
        for c in 0..3 {
            if let Some(lut) = luts[c] { rgb[c] = curve(lut, &piece.unbounded[c], rgb[c]); }
        }
        rgb
    })
}

/// `lab_to_linear` on the leading groups of eight.
///
/// # Safety
/// The processor must have AVX2 and FMA.
#[target_feature(enable = "avx2,fma")]
pub unsafe fn working(m: &[[f32; 4]; 3], src: &[f32], dst: &mut [f32]) -> usize {
    groups(src, dst, |lab| {
        let [r, g, b, _] = linear(lab, m);
        [r, g, b, lab[3]]
    })
}
