//! Eight pixels at a time. Each function repeats its scalar twin in `lib.rs`
//! operation by operation, so every lane returns the same bits.

use crate::Piece;
use lx_vmath::lanes::*;

type V = [F; 3];

/// `mul_rows` with `Sum::Fast`: `(b + a) + c`
#[inline(always)]
fn fast(m: &[f32; 16], v: V) -> V {
    each3!(r => (m[r * 4 + 1] * v[1] + m[r * 4] * v[0]) + m[r * 4 + 2] * v[2])
}

/// `mul_rows` with `Sum::Blue` and `Sum::BlueClip`: `(c + b) + a`
#[inline(always)]
fn blue_last(m: &[f32; 16], v: V) -> V {
    each3!(r => (m[r * 4 + 2] * v[2] + m[r * 4 + 1] * v[1]) + m[r * 4] * v[0])
}

/// `xyz_to_lab`. The fourth lane of Lab is always zero.
#[inline(always)]
fn lab(xyz: V) -> [F; 4] {
    const D50_INV: [u32; 3] = [0x3f84_c0a6, 0x3f80_0000, 0x3f9b_2b9b];
    let epsilon = f(f32::from_bits(0x3c11_1aa7));
    let kappa = f32::from_bits(0x4461_d2f7);
    let [x, y, z]: V = each3!(i => {
        let v = xyz[i] * f32::from_bits(D50_INV[i]);
        let above = v.gt(epsilon);
        pick(above, pick(above, v, f(1.0)).cbrt(), (kappa * v + 16.0) * (1.0f32 / 116.0))
    });
    [116.0 * (y - 0.0) - 16.0, 500.0 * (x - y) - 0.0, -200.0 * (z - y) - 0.0, f(0.0)]
}

/// `clip4`
#[inline(always)]
fn clip(v: V) -> V { each3!(v in v => min(max(v, f(0.0)), f(1.0))) }

/// `apply_blue_mapping`
#[inline(always)]
fn blue_mapping([r, g, b]: V) -> V {
    let sum = (r + g) + b;
    let share = b / sum;
    let t = ((share - 0.5) * f32::from_bits(0x3e61_47ae)) * min(sum + sum, f(1.0));
    let moved = sum.gt(f(0.0)).and(share.gt(f(0.5)));
    [r, pick(moved, g + t, g), pick(moved, b - t, b)]
}

/// `pixel` without a camera curve, on the leading groups of eight.
///
/// # Safety
/// The processor must have AVX2 and FMA.
#[target_feature(enable = "avx2,fma")]
pub unsafe fn camera(p: &Piece, corr: [f32; 4], blue: bool, clipping: bool, src: &[f32], dst: &mut [f32]) -> usize {
    groups(src, dst, |[r, g, b, _]| {
        let cam = if blue { blue_mapping([r, g, b]) } else { [r * corr[0], g * corr[1], b * corr[2]] };
        // Choosing between the two functions first would make them pointers, which are not inlined.
        let first = if clipping { &p.nmatrix } else { &p.cmatrix };
        let rgb = if blue { blue_last(first, cam) } else { fast(first, cam) };
        lab(if clipping { fast(&p.lmatrix, clip(rgb)) } else { rgb })
    })
}

/// `linear_rgb_to_lab` on the leading groups of eight.
///
/// # Safety
/// The processor must have AVX2 and FMA.
#[target_feature(enable = "avx2,fma")]
pub unsafe fn working(rows: &[f32; 16], src: &[f32], dst: &mut [f32]) -> usize {
    groups(src, dst, |[r, g, b, _]| lab(fast(rows, [r, g, b])))
}
