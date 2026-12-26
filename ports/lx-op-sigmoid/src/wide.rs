//! Eight pixels at a time. Each function repeats its scalar twin in `lib.rs`
//! operation by operation, so every lane returns the same bits. A branch
//! becomes a choice between both results.

use crate::{Data, Mat, ONE_THIRD};
use lx_vmath::lanes::*;

type V = [F; 3];

/// `sigmoid`
#[inline(always)]
fn curve(value: F, d: &Data) -> F {
    let film = (d.film_fog + fmax(value, f(0.0))).powf(d.film_power);
    let paper = d.white_target * (film / (d.paper_exposure + film)).powf(d.paper_power);
    pick(paper.eq(paper), paper, f(d.white_target))
}

/// `desaturate`
#[inline(always)]
fn desaturate(px: V) -> V {
    let avg = fmax(((px[0] + px[1]) + px[2]) * ONE_THIRD, f(0.0));
    let least = fmin(fmin(px[0], px[1]), px[2]);
    let factor = pick(least.lt(f(0.0)), -avg / (least - avg), f(1.0));
    each3!(v in px => avg + factor * (v - avg))
}

/// `channel_order` as masks: which lanes have channel 0 or 1 as the smallest,
/// the middle and the largest. The rest have channel 2.
struct Order { lo: [F; 2], mid: [F; 2], hi: [F; 2] }

#[inline(always)]
fn order(v: V) -> Order {
    let (a, b) = (v[0].ge(v[1]), v[1].gt(v[2]));
    let all = f(0.0).eq(f(0.0));
    let left = a.without(b);
    let lo1_hi2 = left.and(v[2].gt(v[0]));
    let left = left.without(v[2].gt(v[0]));
    let lo1_hi0 = left.and(v[2].gt(v[1]));
    let lo2_hi0 = a.without(lo1_hi2.or(lo1_hi0));
    let rest = all.without(a);
    let lo2_hi1 = rest.and(v[0].ge(v[2]));
    let rest = rest.without(v[0].ge(v[2]));
    let lo0_hi2 = rest.and(v[2].gt(v[1]));
    let lo0_hi1 = rest.without(v[2].gt(v[1]));
    Order {
        lo: [lo0_hi2.or(lo0_hi1), lo1_hi2.or(lo1_hi0)],
        mid: [lo1_hi2.or(lo2_hi1), lo2_hi0.or(lo0_hi2)],
        hi: [lo2_hi0.or(lo1_hi0), lo2_hi1.or(lo0_hi1)],
    }
}

#[inline(always)]
fn at(which: &[F; 2], v: V) -> F { pick(which[0], v[0], pick(which[1], v[1], v[2])) }

/// The lanes in which `which` names channel `c`.
#[inline(always)]
fn is(which: &[F; 2], c: usize) -> F {
    if c < 2 { which[c] } else { f(0.0).eq(f(0.0)).without(which[0].or(which[1])) }
}

/// `preserve_hue`
#[inline(always)]
fn preserve_hue(input: V, pc: V, h: f32) -> V {
    let by = order(input);
    let (in_lo, in_mid, in_hi) = (at(&by.lo, input), at(&by.mid, input), at(&by.hi, input));
    let (lo, mid, hi) = (at(&by.lo, pc), at(&by.mid, pc), at(&by.hi, pc));
    let chroma = in_hi - in_lo;
    let m = pick(chroma.ne(f(0.0)), (in_mid - in_lo) / chroma, f(0.0));
    let full = lo + (hi - lo) * m;
    let naive = (1.0 - h) * mid + h * full;
    let energy = (pc[0] + pc[1]) + pc[2];
    let naive_energy = (lo + hi) + naive;
    let sum = in_lo + in_mid;
    let blend = pick(sum.ne(f(0.0)), (2.0 * in_lo) / sum, f(0.0));
    let target = blend * energy + (1.0 - blend) * naive_energy;
    let below = naive.le(mid);

    let first = ((1.0 - h) * mid + h * (m * hi + (1.0 - m) * (target - hi))) / (1.0 + h * (1.0 - m));
    let second = ((1.0 - h) * mid + h * (lo * (1.0 - m) + m * (target - lo))) / (1.0 + h * m);
    let out_lo = pick(below, (target - hi) - first, lo);
    let out_mid = pick(below, first, second);
    let out_hi = pick(below, hi, (target - lo) - second);
    each3!(c => pick(is(&by.lo, c), out_lo, pick(is(&by.mid, c), out_mid, out_hi)))
}

/// `rgb_ratio_values`
#[inline(always)]
fn rgb_ratio(d: &Data, rgb: V) -> V {
    let luma = ((rgb[0] + rgb[1]) + rgb[2]) * ONE_THIRD;
    let mapped = curve(luma, d);
    // The f64 literal 1e-9 lies between 1e-9f32 and the f32 after it.
    let some = luma.gt(f(1e-9));
    let s = mapped / luma;
    let pre = each3!(v in rgb => pick(some, s * v, mapped));
    let by = order(pre);
    let (least, most) = (at(&by.lo, pre), at(&by.hi, pre));
    let epsilon = 1e-6f64 as f32;
    let white = (d.white_target - mapped) / (most + (epsilon - mapped));
    let black = (d.black_target - mapped) / (least + (-epsilon - mapped));
    let border = fmin(white, black);
    let mapping = (mapped - least) / (mapped + epsilon);
    let adj = 1.0 / ((mapping * border) + epsilon);
    let hyper = ((mapping + mapping) / (f32::from_bits(0x3f80_0008) - (mapping * mapping))) * adj;
    let z = ((hyper * hyper) + 1.0).sqrt();
    let factor = (hyper / (z + 1.0)) * border;
    each3!(v in pre => mapped + factor * (v - mapped))
}

/// Per-channel mode on the leading groups of eight pixels. Returns their floats.
///
/// # Safety
/// The processor must have AVX2 and FMA.
#[target_feature(enable = "avx2,fma")]
pub unsafe fn per_channel(d: &Data, m: &(Mat, Mat, Mat), src: &[f32], dst: &mut [f32]) -> usize {
    groups(src, dst, |[r, g, b, a]| {
        let rendering = apply(&m.1, desaturate(apply(&m.0, [r, g, b])));
        let pc = each3!(v in rendering => curve(v, d));
        let [r, g, b] = apply(&m.2, preserve_hue(rendering, pc, d.hue_preservation));
        [r, g, b, a]
    })
}

/// RGB ratio mode on the leading groups of eight pixels. Returns their floats.
///
/// # Safety
/// The processor must have AVX2 and FMA.
#[target_feature(enable = "avx2,fma")]
pub unsafe fn ratio(d: &Data, src: &[f32], dst: &mut [f32]) -> usize {
    groups(src, dst, |[r, g, b, a]| {
        let [r, g, b] = rgb_ratio(d, desaturate([r, g, b]));
        [r, g, b, a]
    })
}
