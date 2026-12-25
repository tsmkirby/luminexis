use crate::{lmmse::RefinePass, rcd::{EPS, EPSSQ, W1, W2, W3, W4}};

#[cfg(target_arch = "x86")]
use core::arch::x86::*;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;
use core::ops::{Add, Div, Mul, Sub};

/// Construction checks SSE and the oracle's reciprocal table once, before tile work begins.
#[derive(Clone, Copy)]
pub(crate) struct Kernel(());

impl Kernel {
    pub(crate) fn detect() -> Option<Self> {
        super::sse_rcp::verified().then_some(Self(()))
    }

    #[inline]
    pub(crate) fn reciprocal(self, value: f32) -> f32 {
        // The verification covers normal values. Leave other values to
        // the same fallback as the scalar LMMSE kernel.
        if value.is_normal() && value > 0.0 {
            // SAFETY: creating a Kernel verifies SSE support and all oracle bins.
            let seed = unsafe { _mm_cvtss_f32(super::sse_rcp::packed(_mm_set_ss(value))) };
            crate::rcp_table::newton(value, seed)
        } else {
            crate::lmmse::refine_reciprocal(value)
        }
    }

    /// Run the four-site lowering, leaving the two-site and scalar groups to Rust.
    pub(crate) fn lmmse_refine_row(
        self, planes: &mut [Vec<f32>; 6], start: usize, span: usize, stride: usize,
        c: usize, phase: RefinePass,
    ) -> usize {
        let groups = span.saturating_sub(1) / 8;
        let reciprocal = |d: V| {
            // NaNs and subnormals use the scalar table fallback. Weights for
            // finite CFA input normally stay well inside the hardware range.
            // SAFETY: constructing Kernel verified SSE support.
            let all_normal = unsafe {
                let normal = _mm_cmpge_ps(d.0, _mm_set1_ps(f32::MIN_POSITIVE));
                let finite = _mm_cmplt_ps(d.0, _mm_set1_ps(f32::INFINITY));
                _mm_movemask_ps(_mm_and_ps(normal, finite)) == 0xf
            };
            if all_normal {
                V::splat(1.0).ratio(d)
            } else {
                let mut lanes = [0.0; 4];
                d.store(&mut lanes, 0);
                let lanes = lanes.map(|value| self.reciprocal(value));
                V::load(&lanes, 0)
            }
        };
        for i in (start..start + groups * 8).step_by(8) {
            let correction = |center: usize, across: usize, color: usize| {
                let g = |plane: usize, j| V::gather(&planes[plane], j);
                let dh = (g(across, i + 1) - g(across, i - 1)).abs();
                let dv = (g(across, i + stride) - g(across, i - stride)).abs();
                let center_value = g(center, i);
                let one = V::splat(1.0);
                let weight = |j, d| {
                    let near = (g(center, j) - center_value).abs();
                    reciprocal(if center == 1 { near + (d + one) } else { (near + d) + one })
                };
                let left = weight(i - 2, dh);
                let right = weight(i + 2, dh);
                let up = weight(i - 2 * stride, dv);
                let down = weight(i + 2 * stride, dv);
                let diff = |j| g(1, j) - g(color, j);
                let l = diff(i - 1) * left;
                let r = diff(i + 1) * right;
                let u = diff(i - stride) * up;
                let d = diff(i + stride) * down;
                if center == 1 {
                    ((l + u) + (r + d)) * reciprocal((left + up) + (right + down))
                } else {
                    ((l + r) + (u + d)) * reciprocal((left + right) + (up + down))
                }
            };
            match phase {
                RefinePass::Green => (V::gather(&planes[c], i) + correction(c, 1, c)).scatter(&mut planes[1], i),
                RefinePass::ChromaAtGreen => {
                    let g = V::gather(&planes[1], i);
                    let red = g - correction(1, 0, 0);
                    let blue = g - correction(1, 2, 2);
                    red.scatter(&mut planes[0], i);
                    blue.scatter(&mut planes[2], i);
                }
                RefinePass::Opposite => (V::gather(&planes[1], i) - correction(c, 1, 2 - c)).scatter(&mut planes[2 - c], i),
            }
        }
        groups * 4
    }
}

// Packed values are constructed only by the kernel, after SSE has been verified.
#[derive(Clone, Copy)]
struct V(__m128);

macro_rules! packed_op {
    ($trait:ident, $method:ident, $op:ident) => {
        impl $trait for V {
            type Output = Self;
            #[inline(always)]
            fn $method(self, rhs: Self) -> Self {
                // SAFETY: a V exists only inside the SSE kernel.
                Self(unsafe { $op(self.0, rhs.0) })
            }
        }
    };
}
packed_op!(Add, add, _mm_add_ps);
packed_op!(Sub, sub, _mm_sub_ps);
packed_op!(Mul, mul, _mm_mul_ps);
packed_op!(Div, div, _mm_div_ps);

/// Compute the complete eight-column groups where both Bayer phases use
/// the shipped four-site association. The unmatched phase at the tail is
/// handled together with the scalar tail.
pub(crate) fn lmmse_difference_row(
    cfa: &[f32],
    [horizontal, vertical]: [&mut [f32]; 2],
    start: usize,
    end: usize,
    stride: usize,
    green_first: bool,
) -> usize {
    if !is_x86_feature_detected!("sse") {
        return start;
    }
    let green = if green_first { V::lane_mask::<0b0101>() } else { V::lane_mask::<0b1010>() };
    let zero = V::splat(0.0);
    let one = V::splat(1.0);
    let half = V::splat(0.5);
    let quarter = V::splat(0.25);
    let end = start + (end - start - 2) / 8 * 8;
    for i in (start..end).step_by(4) {
        let at = |j| V::load(cfa, j);
        let center = at(i);
        let upper = at(i - stride - 1) + at(i - stride + 1);
        let lower = at(i + stride - 1) + at(i + stride + 1);
        let diagonal = (upper + lower) * V::splat(0.0625) + center * quarter;
        let difference = |step| {
            let near = at(i - step);
            let far = at(i + step);
            let outer = (at(i - 2 * step) + at(i + 2 * step)) * quarter;
            let inner = if step == stride { ((near + far) + center) * half }
                        else { ((center + far) + near) * half };
            let value = inner - outer;
            let highlights = V::less_than(V::splat(1.75) * (value * half + diagonal), center);
            let bounded = value.min(near).max(value.max(near).min(far));
            let rb = V::select(highlights, bounded, value.max(zero).min(one)) - center;
            let green_value = (outer - inner).max(V::splat(-1.0)).min(zero) + center;
            V::select(green, green_value, rb)
        };
        difference(1).store(horizontal, i);
        difference(stride).store(vertical, i);
    }
    end
}

/// Apply the same ordered median network to four adjacent windows.
pub(crate) fn lmmse_median_row(lines: [&[f32]; 3], dest: &mut [f32]) -> usize {
    let mut i = 1;
    if !is_x86_feature_detected!("sse") {
        return i;
    }
    while i + 4 < dest.len() {
        let samples = std::array::from_fn(|j| V::load(lines[j / 3], i + j % 3 - 1));
        let result = crate::lmmse::median_network(samples, V::min, V::max);
        result.store(dest, i);
        i += 4;
    }
    i
}

/// Apply the shipped nine-tap LMMSE low pass at four contiguous sites.
pub(crate) fn lmmse_low_pass_row(
    input: [&[f32]; 2],
    output: [&mut [f32]; 2],
    start: usize,
    end: usize,
    stride: usize,
) -> usize {
    if !is_x86_feature_detected!("sse") {
        return start;
    }
    let low_pass = |plane: &[f32], i, step| {
        let at = |offset| V::load(plane, offset);
        let center = at(i) * V::splat(0.204_163_7);
        let near = (at(i - step) + at(i + step)) * V::splat(0.180_173_83);
        let second = (at(i - 2 * step) + at(i + 2 * step)) * V::splat(0.123_831_55);
        let third = (at(i - 3 * step) + at(i + 3 * step)) * V::splat(0.066_282_25);
        let far = (at(i - 4 * step) + at(i + 4 * step)) * V::splat(0.027_630_553);
        (third + far) + ((near + second) + center)
    };
    let [horizontal, vertical] = input;
    let [low_h, low_v] = output;
    let mut i = start;
    while i + 4 <= end {
        low_pass(horizontal, i, 1).store(low_h, i);
        low_pass(vertical, i, stride).store(low_v, i);
        i += 4;
    }
    i
}

/// Estimate four independent red/blue sites per packed group. The arithmetic
/// within each lane follows the scalar LMMSE estimator's association.
pub(crate) fn lmmse_estimate_row(
    [horizontal, vertical, low_h, low_v]: [&[f32]; 4],
    interp: &mut [f32],
    start: usize,
    end: usize,
    stride: usize,
) -> usize {
    if !is_x86_feature_detected!("sse") {
        return start;
    }
    let estimate = |diff: &[f32], low: &[f32], i, step| {
        let first = i - 4 * step;
        let p: [V; 9] = std::array::from_fn(|j| V::gather(low, first + j * step));
        let mean = ((p[8] + (p[4] + p[5])) + ((p[6] + (p[0] + p[1])) + (p[7] + (p[2] + p[3]))))
            * V::splat(1.0 / 9.0);
        let variance = |v: [V; 9]| {
            let s = v.map(|x| x * x);
            ((s[7] + (s[0] + s[1])) + V::splat(1e-7))
                + ((s[6] + (s[2] + s[3])) + (s[8] + (s[4] + s[5])))
        };
        let signal = variance(p.map(|x| x - mean));
        let noise = variance(std::array::from_fn(|j| {
            p[j] - V::gather(diff, first + j * step)
        }));
        let denominator = signal + noise;
        (
            (signal * V::gather(diff, i) + noise * p[4]) / denominator,
            (signal * noise) / denominator,
        )
    };
    let mut i = start;
    // Gather reads one unused lane after the fourth red/blue site. Leave
    // that site in bounds even at the right edge of the last scratch row.
    while i + 7 < end {
        let (xh, vh) = estimate(horizontal, low_h, i, 1);
        let (xv, vv) = estimate(vertical, low_v, i, stride);
        ((xh * vv + vh * xv) / (vh + vv)).scatter(interp, i);
        i += 8;
    }
    i
}

impl V {
    #[inline(always)]
    fn splat(x: f32) -> Self {
        // SAFETY: only called by the SSE kernel.
        Self(unsafe { _mm_set1_ps(x) })
    }

    #[inline(always)]
    fn load(plane: &[f32], i: usize) -> Self {
        let lanes = &plane[i..][..4];
        // SAFETY: SSE was verified. The slice contains four readable floats.
        Self(unsafe { _mm_loadu_ps(lanes.as_ptr()) })
    }

    #[inline(always)]
    fn store(self, plane: &mut [f32], i: usize) {
        let lanes = &mut plane[i..][..4];
        // SAFETY: SSE was verified. The slice contains four writable floats.
        unsafe { _mm_storeu_ps(lanes.as_mut_ptr(), self.0) }
    }

    #[inline(always)]
    fn shuffle<const MASK: i32>(self, rhs: Self) -> Self {
        // SAFETY: a V exists only inside the SSE kernel.
        Self(unsafe { _mm_shuffle_ps::<MASK>(self.0, rhs.0) })
    }

    /// The GIMPLE permutations {0,2,4,6} and {1,3,5,7} in bb 112.
    #[inline(always)]
    fn split(plane: &[f32], i: usize) -> (Self, Self) {
        let a = Self::load(plane, i);
        let b = Self::load(plane, i + 4);
        (a.shuffle::<0x88>(b), a.shuffle::<0xdd>(b))
    }

    #[inline(always)]
    fn gather(plane: &[f32], i: usize) -> Self {
        Self::load(plane, i).shuffle::<0x88>(Self::load(plane, i + 4))
    }

    /// Store alternate sites while preserving the other Bayer phase. Only the two ends of
    /// a row may use scalar cleanup, so contiguous loads stay inside the tile.
    #[inline(always)]
    fn scatter(self, plane: &mut [f32], i: usize) {
        let (_, other) = Self::split(plane, i);
        // SAFETY: SSE was verified. Unpack interleaves values in two registers.
        let (lo, hi) = unsafe {
            (
                Self(_mm_unpacklo_ps(self.0, other.0)),
                Self(_mm_unpackhi_ps(self.0, other.0)),
            )
        };
        lo.store(plane, i);
        hi.store(plane, i + 4);
    }

    #[inline(always)]
    fn abs(self) -> Self {
        // SAFETY: a V exists only inside the SSE kernel.
        Self(unsafe { _mm_andnot_ps(_mm_set1_ps(-0.0), self.0) })
    }

    #[inline(always)]
    fn max(self, rhs: Self) -> Self {
        // SAFETY: a V exists only inside the SSE kernel.
        Self(unsafe { _mm_max_ps(self.0, rhs.0) })
    }

    #[inline(always)]
    fn min(self, rhs: Self) -> Self {
        // SAFETY: a V exists only inside the SSE kernel.
        Self(unsafe { _mm_min_ps(self.0, rhs.0) })
    }

    #[inline(always)]
    fn select(mask: Self, yes: Self, no: Self) -> Self {
        // SAFETY: a V exists only inside the SSE kernel.
        Self(unsafe { _mm_or_ps(_mm_and_ps(mask.0, yes.0), _mm_andnot_ps(mask.0, no.0)) })
    }

    #[inline(always)]
    fn less_than(self, rhs: Self) -> Self {
        // SAFETY: a V exists only inside the SSE kernel.
        Self(unsafe { _mm_cmplt_ps(self.0, rhs.0) })
    }

    #[inline(always)]
    fn lane_mask<const BITS: u8>() -> Self {
        let lane = |i: u32| {
            f32::from_bits(if BITS & (1u8 << i) != 0u8 {
                u32::MAX
            } else {
                0
            })
        };
        // SAFETY: only called by the SSE kernel.
        Self(unsafe { _mm_setr_ps(lane(0), lane(1), lane(2), lane(3)) })
    }

    #[inline(always)]
    fn ratio(self, d: Self) -> Self {
        // SAFETY: constructing Kernel verified this CPU's packed reciprocal table.
        let r = Self(unsafe { super::sse_rcp::packed(d.0) });
        self * ((r + r) - (d * r) * r)
    }
}

#[inline(always)]
fn div(a: V, b: V) -> V {
    #[cfg(feature = "recip")]
    {
        a * (V::splat(1.0) / b)
    }
    #[cfg(not(feature = "recip"))]
    {
        a / b
    }
}

#[inline(always)]
fn square(x: V) -> V {
    x * x
}

#[inline(always)]
fn hp7(m3: V, m2: V, m1: V, c: V, p1: V, p2: V, p3: V) -> V {
    (m3 + p3 - p1) + ((c * V::splat(6.0) - m1) - (p2 + m2) * V::splat(3.0))
}

/// bb 141 has four scalar trees feeding unpcklps/movlhps. Work across those same
/// columns with lane masks where the trees choose distinct operands.
#[inline(always)]
fn horizontal_hp(c: &[f32], i: usize) -> V {
    let m3 = V::load(c, i - 3);
    let m2 = V::load(c, i - 2);
    let m1 = V::load(c, i - 1);
    let centre = V::load(c, i) * V::splat(6.0);
    let p1 = V::load(c, i + 1);
    let p2 = V::load(c, i + 2);
    let p3 = V::load(c, i + 3);
    let scale = (p2 + m2) * V::splat(3.0);
    let outer = m3 + p3;

    let left = V::select(
        V::lane_mask::<0b1000>(),
        outer,
        V::select(V::lane_mask::<0b0001>(), p3, centre),
    ) - p1;
    let left = V::select(V::lane_mask::<0b0100>(), centre + outer, left);
    let right = V::select(V::lane_mask::<0b0100>(), (p1 + m1) + scale, m1 + scale);
    let right = V::select(V::lane_mask::<0b0010>(), m1, right);
    let sum = left - right;
    let low = sum + V::select(V::lane_mask::<0b0001>(), m3 + centre, outer - scale);
    let high = V::select(
        V::lane_mask::<0b0100>(),
        sum,
        left + ((centre - m1) - scale),
    );
    square(V::select(V::lane_mask::<0b0011>(), low, high))
}

impl Kernel {
    pub(crate) fn horizontal(
        self,
        c: &[f32],
        row: usize,
        body_cols: usize,
        out: &mut [f32],
    ) -> usize {
        for off in (0..body_cols).step_by(4) {
            horizontal_hp(c, row + off + 3).store(out, off);
        }
        body_cols
    }

    pub(crate) fn vertical(self, c: &[f32], row: usize, cols: usize, out: &mut [f32]) -> usize {
        let body = cols / 4 * 4;
        for off in (0..body).step_by(4) {
            let i = row + off + 4;
            let tap = |j| V::load(c, j);
            square(hp7(
                tap(i - W3),
                tap(i - W2),
                tap(i - W1),
                tap(i),
                tap(i + W1),
                tap(i + W2),
                tap(i + W3),
            ))
            .store(out, off);
        }
        body
    }

    pub(crate) fn vh(self, v: [&[f32]; 3], h: &[f32], out: &mut [f32]) -> usize {
        let body = out.len() / 4 * 4;
        for i in (0..body).step_by(4) {
            let eps = V::splat(EPSSQ);
            let vs = (V::load(v[2], i) + (V::load(v[1], i) + V::load(v[0], i))).max(eps);
            let hs = (V::load(h, i + 2) + (V::load(h, i + 1) + V::load(h, i))).max(eps);
            vs.ratio(vs + hs).store(out, i);
        }
        body
    }

    pub(crate) fn low_pass(self, c: &[f32], i: usize, body: usize, out: &mut [f32]) -> usize {
        for off in (0..body).step_by(4) {
            let j = i + off * 2;
            let (nw, n) = V::split(c, j - W1 - 1);
            let (sw, s) = V::split(c, j + W1 - 1);
            let (w, centre) = V::split(c, j - 1);
            let far = ((V::gather(c, j - W1 + 1) + nw) + (V::gather(c, j + W1 + 1) + sw))
                * V::splat(0.25);
            let near = ((s + n) + (V::gather(c, j + 1) + w)) * V::splat(0.5);
            ((far + near) + centre).store(out, i / 2 + off);
        }
        body
    }

    pub(crate) fn diagonal_hp(
        self,
        c: &[f32],
        i: usize,
        cells: usize,
        p: &mut [f32],
        q: &mut [f32],
    ) -> usize {
        let body = cells / 4 * 4;
        for off in (0..body).step_by(4) {
            let j = i + off * 2;
            let tap = |i| V::gather(c, i);
            let centre = tap(j);
            let p0 = hp7(
                tap(j - W3 - 3),
                tap(j - W2 - 2),
                tap(j - W1 - 1),
                centre,
                tap(j + W1 + 1),
                tap(j + W2 + 2),
                tap(j + W3 + 3),
            );
            let q0 = hp7(
                tap(j - W3 + 3),
                tap(j - W2 + 2),
                tap(j - W1 + 1),
                centre,
                tap(j + W1 - 1),
                tap(j + W2 - 2),
                tap(j + W3 - 3),
            );
            square(p0).store(p, i / 2 + off);
            square(q0).store(q, i / 2 + off);
        }
        body
    }

    pub(crate) fn pq(self, p: &[f32], q: &[f32], out: &mut [f32], i: usize, body: usize) -> usize {
        let upper = (i - W1 - 1) / 2;
        let lower = (i + W1 - 1) / 2;
        let mid = i / 2;
        for off in (0..body).step_by(4) {
            let eps = V::splat(EPSSQ);
            let p = ((V::load(p, upper + off) + V::load(p, mid + off))
                + V::load(p, lower + off + 1))
            .max(eps);
            let q = ((V::load(q, upper + off + 1) + V::load(q, mid + off))
                + V::load(q, lower + off))
            .max(eps);
            p.ratio(p + q).store(out, mid + off);
        }
        body
    }
}

#[inline(always)]
fn direction(centre: V, neighbours: V) -> V {
    let half = V::splat(0.5);
    let use_neighbours = (half - centre).abs().less_than((half - neighbours).abs());
    V::select(use_neighbours, neighbours, centre)
        .max(V::splat(0.0))
        .min(V::splat(1.0))
}

/// Check the outermost two taps once per group. Every gather below
/// reads eight adjacent floats. Inlining makes each relative offset a
/// constant within the checked window, including the diagonal corners.
#[inline(always)]
fn stencil<const R: usize>(plane: &[f32], i: usize) -> impl Fn(usize) -> V + Copy + '_ {
    let base = i - R;
    let window = &plane[base..][..2 * R + 8];
    move |j| V::gather(window, j - base)
}

#[inline(always)]
fn vh_direction(vh: &[f32], i: usize) -> V {
    let tap = stencil::<{ W1 + 1 }>(vh, i);
    let neighbours = ((tap(i - W1 - 1) + tap(i - W1 + 1)) + (tap(i + W1 + 1) + tap(i + W1 - 1)))
        * V::splat(0.25);
    direction(tap(i), neighbours)
}

#[inline(always)]
fn blend(d: V, h: V, v: V) -> V {
    d * (h - v) + v
}

/// bb 101 reduces the packed taps {t3,t4,t2,t1} as (lane0+lane2)+(lane1+lane3).
/// Transpose the reduction across sites, keeping both rounded pairs in the same order.
#[inline(always)]
fn grad4(t1: V, t2: V, t3: V, t4: V) -> V {
    ((t3.abs() + t2.abs()) + (t4.abs() + t1.abs())) + V::splat(EPS)
}

#[inline(always)]
fn grad3_pair(t1: V, t2: V, t3: V) -> V {
    (t3.abs() + t2.abs()) + (t1.abs() + V::splat(EPS))
}

#[inline(always)]
fn grad3_t2_out(t1: V, t2: V, t3: V) -> V {
    (t3.abs() + (t1.abs() + V::splat(EPS))) + t2.abs()
}

#[inline(always)]
fn grad3_t3_out(t1: V, t2: V, t3: V) -> V {
    (t2.abs() + (t1.abs() + V::splat(EPS))) + t3.abs()
}

impl Kernel {
    pub(crate) fn green(
        self,
        c: &[f32],
        lpf: &[f32],
        vh: &[f32],
        g: &mut [f32],
        start: usize,
        cells: usize,
    ) -> usize {
        let body = cells / 4 * 4;
        for i in (start..start + 2 * body).step_by(8) {
            let tap = stencil::<W4>(c, i);
            let centre = tap(i);
            let n = tap(i - W1);
            let s = tap(i + W1);
            let w = tap(i - 1);
            let e = tap(i + 1);
            let n2 = tap(i - W2);
            let s2 = tap(i + W2);
            let w2 = tap(i - 2);
            let e2 = tap(i + 2);
            let ng = grad4(n - s, centre - n2, n - tap(i - W3), n2 - tap(i - W4));
            let sg = grad4(s - n, centre - s2, s - tap(i + W3), s2 - tap(i + W4));
            let wg = grad4(w - e, centre - w2, w - tap(i - 3), w2 - tap(i - 4));
            let eg = grad4(e - w, centre - e2, e - tap(i + 3), e2 - tap(i + 4));

            let j = i / 2;
            let lp = V::load(lpf, j);
            let twice = lp + lp;
            let lp_eps = lp + V::splat(EPS);
            let ne = div(n * twice, lp_eps + V::load(lpf, j - W1));
            let se = div(s * twice, V::load(lpf, j + W1) + lp_eps);
            let we = div(w * twice, V::load(lpf, j - 1) + lp_eps);
            let ee = div(e * twice, V::load(lpf, j + 1) + lp_eps);
            let ve = div(sg * ne + ng * se, ng + sg);
            let he = div(wg * ee + eg * we, eg + wg);
            blend(vh_direction(vh, i), he, ve).scatter(g, i);
        }
        body
    }

    /// bb 72 and 74 pair the diagonal taps and give NW/SW and NE/SE distinct gradient trees.
    pub(crate) fn opposite(
        self,
        pq: &[f32],
        g: &[f32],
        plane: &mut [f32],
        start: usize,
        cells: usize,
    ) -> usize {
        let body = cells / 4 * 4;
        for i in (start..start + 2 * body).step_by(8) {
            let upper = (i - W1 - 1) / 2;
            let lower = (i + W1 - 1) / 2;
            let nb = ((V::load(pq, upper + 1) + V::load(pq, upper))
                + (V::load(pq, lower + 1) + V::load(pq, lower)))
                * V::splat(0.25);
            let disc = direction(V::load(pq, i / 2), nb);
            let tap = stencil::<{ W3 + 3 }>(plane, i);
            let green = stencil::<{ W2 + 2 }>(g, i);
            let nw = tap(i - W1 - 1);
            let ne = tap(i - W1 + 1);
            let sw = tap(i + W1 - 1);
            let se = tap(i + W1 + 1);
            let gc = green(i);
            let nwg = grad3_t2_out(nw - se, nw - tap(i - W3 - 3), gc - green(i - W2 - 2));
            let neg = grad3_pair(ne - sw, ne - tap(i - W3 + 3), gc - green(i - W2 + 2));
            let swg = grad3_t2_out(ne - sw, sw - tap(i + W3 - 3), gc - green(i + W2 - 2));
            let seg = grad3_pair(nw - se, se - tap(i + W3 + 3), gc - green(i + W2 + 2));
            let nwe = nw - green(i - W1 - 1);
            let nee = ne - green(i - W1 + 1);
            let swe = sw - green(i + W1 - 1);
            let see = se - green(i + W1 + 1);
            let p = div(nwg * see + seg * nwe, nwg + seg);
            let q = div(neg * swe + swg * nee, neg + swg);
            (gc + blend(disc, q, p)).scatter(plane, i);
        }
        body
    }

    /// bb 65 and 67 pair the direction taps and keep the west gradient's separate tree.
    pub(crate) fn at_green(
        self,
        vh: &[f32],
        g: &[f32],
        planes: [&mut [f32]; 2],
        start: usize,
        cells: usize,
    ) -> usize {
        let body = cells / 4 * 4;
        let [red, blue] = planes;
        for i in (start..start + 2 * body).step_by(8) {
            let green = stencil::<W2>(g, i);
            let gc = green(i);
            let disc = vh_direction(vh, i);
            let n1 = gc - green(i - W2);
            let s1 = gc - green(i + W2);
            let w1 = gc - green(i - 2);
            let e1 = gc - green(i + 2);
            let (gn, gs, gw, ge) = (green(i - W1), green(i + W1), green(i - 1), green(i + 1));
            for plane in [&mut *red, &mut *blue] {
                let tap = stencil::<W3>(plane, i);
                let (n, s, w, e) = (tap(i - W1), tap(i + W1), tap(i - 1), tap(i + 1));
                let sn = n - s;
                let ew = w - e;
                let ng = grad3_pair(n1, sn, n - tap(i - W3));
                let sg = grad3_pair(s1, sn, s - tap(i + W3));
                let wg = grad3_t3_out(w1, ew, w - tap(i - 3));
                let eg = grad3_pair(e1, ew, e - tap(i + 3));
                let (ne, se, we, ee) = (n - gn, s - gs, w - gw, e - ge);
                let v = div(ng * se + sg * ne, ng + sg);
                let h = div(eg * we + wg * ee, eg + wg);
                (gc + blend(disc, h, v)).scatter(plane, i);
            }
        }
        body
    }
}

impl Kernel {
    /// rcd.c:178 writes the same normalized sample to CFA and both row colours.
    pub(crate) fn populate(self, input: &[f32], outputs: [&mut [f32]; 3], scale: f32) -> usize {
        let [cfa, first, second] = outputs;
        let body = input.len() / 4 * 4;
        let zero = V::splat(0.0);
        let scale = V::splat(scale);
        for i in (0..body).step_by(4) {
            let v = V::load(input, i).max(zero) * scale;
            v.store(cfa, i);
            v.store(first, i);
            v.store(second, i);
        }
        body
    }

    /// rcd.c:376-380 interleaves the three scaled planes with a zero fourth lane.
    pub(crate) fn write(self, rgb: [&[f32]; 3], out: &mut [f32], scale: f32) -> usize {
        let body = out.len() / 16 * 4;
        let zero = V::splat(0.0);
        let scale = V::splat(scale);
        for i in (0..body).step_by(4) {
            let r = scale * V::load(rgb[0], i).max(zero);
            let g = scale * V::load(rgb[1], i).max(zero);
            let b = scale * V::load(rgb[2], i).max(zero);
            // SAFETY: Kernel construction verified SSE. These shuffles use registers only.
            let pixels = unsafe {
                let rg0 = _mm_unpacklo_ps(r.0, g.0);
                let rg1 = _mm_unpackhi_ps(r.0, g.0);
                let bz0 = _mm_unpacklo_ps(b.0, zero.0);
                let bz1 = _mm_unpackhi_ps(b.0, zero.0);
                [
                    V(_mm_movelh_ps(rg0, bz0)),
                    V(_mm_movehl_ps(bz0, rg0)),
                    V(_mm_movelh_ps(rg1, bz1)),
                    V(_mm_movehl_ps(bz1, rg1)),
                ]
            };
            for (j, pixel) in pixels.into_iter().enumerate() {
                pixel.store(out, (i + j) * 4);
            }
        }
        body
    }
}
