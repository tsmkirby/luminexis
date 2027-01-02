//! The Mixer as one walk down a column strip.
//!
//! Each blur of [`crate::gauss`] forgets where it started: with a sigma of
//! one pixel nothing of it is left in an `f32` after 16 samples. So a stage
//! needs the whole picture neither above nor below. A strip moves through all
//! of them in bands of eight rows. The downward recursions simply go on from
//! band to band. The upward ones start some rows below the band they are
//! needed for, see [`blur`]. Every stage keeps the few bands that a later one still reads.
//!
//! The operations and their order are those of [`crate::walk`], one plane per
//! value and eight pixels at a time.

use crate::crt::{NORM_MIN, SATSIZE};
use crate::gauss;
use crate::ucs::*;
use crate::wide::{self, clampf};
use crate::Data;
use lx_vmath::lanes::*;
use std::arch::x86_64::*;

/// Rows of a band: the rows the horizontal recursions take at once.
const ROWS: usize = 8;
/// Inputs up to this size keep every value before the regressions far inside
/// the limit of the blurs, so only the regressions need it applied.
const LIMIT: f32 = 4096.0;
/// Equal values below each other that make a strip give up, see [`Outcome::Flat`].
const FLAT_ROWS: i32 = 8;

/// How a strip ended.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Outcome {
    Done,
    /// The input holds a value that the kernels do not cover.
    Range,
    /// Some column keeps its colour over [`FLAT_ROWS`] rows, as in a clipped sky
    /// or a border. A recursion over equal values stops at one of several
    /// neighbouring `f32`, depending on the side it comes from. There an
    /// upward recursion that starts nearby need not meet the one over the
    /// whole picture, and the regressions enlarge that last bit.
    Flat,
}

/// Numbers that are the same for every strip.
pub(crate) struct Plan<'a> {
    pub data: &'a Data,
    pub input_m: [[f32; 4]; 4],
    pub output_m: [[f32; 4]; 4],
    pub white: f32,
    pub sat_shift: f32,
    pub bright_shift: f32,
    pub gradient_amp: f32,
    pub weights: &'a [f32],
    edge: Blur,
    hue: Blur,
    guide: Blur,
    guide_sigma: f32,
}

#[derive(Clone, Copy)]
struct Blur {
    /// a0 a1 a2 a3 b1 b2 and the two starting factors.
    c: [f32; 8],
    /// Bands that an upward recursion starts early.
    bands: usize,
}

/// A stage looks at least 20 sigma ahead, in whole bands. Camera pictures take
/// the bits of the whole walk from 16 to 20 sigma on.
fn blur(sigma: f32) -> Blur {
    Blur { c: gauss::params(sigma), bands: ((20.0 * sigma / ROWS as f32).ceil() as usize).max(1) }
}

/// Whether [`strip`] covers every colour of these RGBA pixels.
pub(crate) fn covers(pixels: &[f32]) -> bool {
    pixels.chunks_exact(4).fold(true, |good, p| good & (p[0].abs() < LIMIT) & (p[1].abs() < LIMIT) & (p[2].abs() < LIMIT))
}

impl<'a> Plan<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        data: &'a Data, input_m: [[f32; 4]; 4], output_m: [[f32; 4]; 4], white: f32, sat_shift: f32, bright_shift: f32,
        gradient_amp: f32, weights: &'a [f32], sigmas: [f32; 3],
    ) -> Self {
        assert_eq!(weights.len(), 2 * SATSIZE as usize + 1);
        let [edge, mut hue, guide] = [blur(sigmas[0]), blur(sigmas[1]), blur(sigmas[2])];
        // The edges read one row below their band of the blurred saturation.
        hue.bands = hue.bands.max(edge.bands / 2 + 1);
        Self { data, input_m, output_m, white, sat_shift, bright_shift, gradient_amp, weights, edge, hue, guide, guide_sigma: sigmas[2] }
    }
}

/// A plane of which only the last few bands exist.
#[derive(Clone, Copy, Default)]
struct Ring {
    at: usize,
    bands: usize,
}

/// Where each plane lies in the working memory of a strip.
struct Layout {
    stride: usize,
    len: usize,
}

impl Layout {
    fn ring(&mut self, bands: usize) -> Ring {
        let at = self.len;
        self.len += bands * ROWS * self.stride;
        Ring { at, bands }
    }
    fn rings<const N: usize>(&mut self, bands: usize) -> [Ring; N] {
        let mut rings = [Ring::default(); N];
        for ring in &mut rings { *ring = self.ring(bands); }
        rings
    }
}

/// The first value of a row.
#[inline(always)]
fn row(base: *mut f32, ring: Ring, stride: usize, row: usize) -> *mut f32 {
    let slot = (row / ROWS) as u32 % ring.bands as u32;
    // SAFETY: inside the plane by construction.
    unsafe { base.add(ring.at + (slot as usize * ROWS + row % ROWS) * stride) }
}

#[inline(always)]
unsafe fn get(p: *const f32) -> F { F(unsafe { _mm256_loadu_ps(p) }) }
#[inline(always)]
unsafe fn put(p: *mut f32, v: F) { unsafe { _mm256_storeu_ps(p, v.0) } }

/// What a vertical recursion reads: a plane, or the product of two.
#[derive(Clone, Copy)]
struct Source(Ring, Option<Ring>);

/// One step of a recursion for a row: from the nearer and the farther input
/// and result. The association follows [`gauss`]'s `paired` and `grouped`.
#[inline(always)]
unsafe fn step<const GROUPED: bool>(x0: F, x1: F, y1: F, y2: F, c: [F; 4]) -> F {
    if GROUPED {
        (c[0] * x0 + c[1] * x1) - (c[2] * y1 + c[3] * y2)
    } else {
        (c[0] * x0 - c[2] * y1) + (c[1] * x1 - c[3] * y2)
    }
}

/// SAFETY: every pointer has `n` values rounded up to eight. `second` are the
/// other factors of the two inputs when `PRODUCT` is set.
#[target_feature(enable = "avx2")]
unsafe fn step_row<const GROUPED: bool, const PRODUCT: bool, const ADD: bool>(
    x: [*const f32; 2], second: [*const f32; 2], y: [*const f32; 2], out: *mut f32,
    before: *const f32, sum: *mut f32, c: [f32; 4], n: usize,
) {
    unsafe {
        let c = [f(c[0]), f(c[1]), f(c[2]), f(c[3])];
        let mut j = 0;
        while j < n {
            let (mut x0, mut x1) = (get(x[0].add(j)), get(x[1].add(j)));
            if PRODUCT {
                x0 = x0 * get(second[0].add(j));
                x1 = x1 * get(second[1].add(j));
            }
            let v = step::<GROUPED>(x0, x1, get(y[0].add(j)), get(y[1].add(j)), c);
            put(out.add(j), v);
            if ADD { put(sum.add(j), get(before.add(j)) + v); }
            j += 8;
        }
    }
}

#[target_feature(enable = "avx2")]
unsafe fn start_row<const PRODUCT: bool>(x: *const f32, second: *const f32, out: *mut f32, factor: f32, n: usize) {
    unsafe {
        let mut j = 0;
        while j < n {
            let mut v = get(x.add(j));
            if PRODUCT { v = v * get(second.add(j)); }
            put(out.add(j), v * factor);
            j += 8;
        }
    }
}

#[inline(always)]
unsafe fn transpose(r: [F; 8]) -> [F; 8] {
    unsafe {
        let [a, b, c, d, e, g, h, i] = r;
        let (t0, t1) = (_mm256_unpacklo_ps(a.0, b.0), _mm256_unpackhi_ps(a.0, b.0));
        let (t2, t3) = (_mm256_unpacklo_ps(c.0, d.0), _mm256_unpackhi_ps(c.0, d.0));
        let (t4, t5) = (_mm256_unpacklo_ps(e.0, g.0), _mm256_unpackhi_ps(e.0, g.0));
        let (t6, t7) = (_mm256_unpacklo_ps(h.0, i.0), _mm256_unpackhi_ps(h.0, i.0));
        let (s0, s1) = (_mm256_shuffle_ps::<0x44>(t0, t2), _mm256_shuffle_ps::<0xee>(t0, t2));
        let (s2, s3) = (_mm256_shuffle_ps::<0x44>(t1, t3), _mm256_shuffle_ps::<0xee>(t1, t3));
        let (s4, s5) = (_mm256_shuffle_ps::<0x44>(t4, t6), _mm256_shuffle_ps::<0xee>(t4, t6));
        let (s6, s7) = (_mm256_shuffle_ps::<0x44>(t5, t7), _mm256_shuffle_ps::<0xee>(t5, t7));
        [F(_mm256_permute2f128_ps::<0x20>(s0, s4)), F(_mm256_permute2f128_ps::<0x20>(s1, s5)),
         F(_mm256_permute2f128_ps::<0x20>(s2, s6)), F(_mm256_permute2f128_ps::<0x20>(s3, s7)),
         F(_mm256_permute2f128_ps::<0x31>(s0, s4)), F(_mm256_permute2f128_ps::<0x31>(s1, s5)),
         F(_mm256_permute2f128_ps::<0x31>(s2, s6)), F(_mm256_permute2f128_ps::<0x31>(s3, s7))]
    }
}

#[inline(always)]
unsafe fn column_block(p: *const f32, stride: usize) -> [F; 8] {
    unsafe {
        transpose([get(p), get(p.add(stride)), get(p.add(2 * stride)), get(p.add(3 * stride)),
            get(p.add(4 * stride)), get(p.add(5 * stride)), get(p.add(6 * stride)), get(p.add(7 * stride))])
    }
}

/// Both horizontal recursions over eight rows of `C` planes together, so that
/// the steps of one do not wait for each other. `GROUPED` has a bit for each
/// plane with that association.
///
/// SAFETY: every plane has eight rows of `n` values rounded up to eight, and
/// `buffer` holds `2 * 8 * C` values for each of them.
#[target_feature(enable = "avx2")]
unsafe fn rows<const C: usize, const GROUPED: u32, const LIMITED: bool>(
    from: [*const f32; C], to: [*mut f32; C], stride: usize, n: usize, c: &[f32; 8], buffer: *mut f32,
) {
    unsafe {
        let blocks = n.div_ceil(8);
        let (xs, ys) = (buffer, buffer.add(blocks * 64 * C));
        let forward = [f(c[0]), f(c[1]), f(c[4]), f(c[5])];
        let (mut x1, mut y1, mut y2) = ([f(0.0); C], [f(0.0); C], [f(0.0); C]);
        for block in 0..blocks {
            for k in 0..C {
                let columns = column_block(from[k].add(block * 8), stride);
                for i in 0..8 {
                    let v = if LIMITED { limit(columns[i]) } else { columns[i] };
                    put(xs.add(((block * 8 + i) * C + k) * 8), v);
                }
                if block == 0 {
                    x1[k] = get(xs.add(k * 8));
                    y1[k] = x1[k] * c[6];
                    y2[k] = y1[k];
                }
            }
            for i in block * 8..(block * 8 + 8).min(n) {
                for k in 0..C {
                    let x = get(xs.add((i * C + k) * 8));
                    let y = if GROUPED >> k & 1 == 1 {
                        step::<true>(x, x1[k], y1[k], y2[k], forward)
                    } else {
                        step::<false>(x, x1[k], y1[k], y2[k], forward)
                    };
                    put(ys.add((i * C + k) * 8), y);
                    x1[k] = x;
                    y2[k] = y1[k];
                    y1[k] = y;
                }
            }
        }
        let backward = [f(c[2]), f(c[3]), f(c[4]), f(c[5])];
        let mut x2 = [f(0.0); C];
        for k in 0..C {
            x1[k] = get(xs.add(((n - 1) * C + k) * 8));
            x2[k] = x1[k];
            y1[k] = x1[k] * c[7];
            y2[k] = y1[k];
        }
        for i in n..blocks * 8 {
            for k in 0..C { put(ys.add((i * C + k) * 8), f(0.0)); }
        }
        for block in (0..blocks).rev() {
            for i in (block * 8..(block * 8 + 8).min(n)).rev() {
                for k in 0..C {
                    let y = if GROUPED >> k & 1 == 1 {
                        step::<true>(x1[k], x2[k], y1[k], y2[k], backward)
                    } else {
                        step::<false>(x1[k], x2[k], y1[k], y2[k], backward)
                    };
                    let at = ys.add((i * C + k) * 8);
                    put(at, get(at) + y);
                    x2[k] = x1[k];
                    x1[k] = get(xs.add((i * C + k) * 8));
                    y2[k] = y1[k];
                    y1[k] = y;
                }
            }
            for k in 0..C {
                let at = ys.add((block * 8 * C + k) * 8);
                let step = C * 8;
                let r = transpose([get(at), get(at.add(step)), get(at.add(2 * step)), get(at.add(3 * step)),
                    get(at.add(4 * step)), get(at.add(5 * step)), get(at.add(6 * step)), get(at.add(7 * step))]);
                for i in 0..8 { put(to[k].add(block * 8 + i * stride), r[i]); }
            }
        }
    }
}

/// `CLAMPF` of the blurs: NaN becomes the lower limit.
#[inline(always)]
fn limit(v: F) -> F { min(max(v, f(-1.0e9)), f(1.0e9)) }

/// The logistic weight of a saturation, `lut::satweight`.
#[inline(always)]
unsafe fn weight(table: *const f32, sat: F) -> F {
    let sat = min(max(sat, f(-1.0)), f(1.0 - 1.0 / SATSIZE as f32));
    let at = SATSIZE as f32 * (1.0 + sat);
    let base = at.floor();
    // SAFETY: the limits above keep the index and the one after it inside, for NaN too.
    unsafe {
        let i = _mm256_cvttps_epi32(base.0);
        let (a, b) = (F(_mm256_i32gather_ps::<4>(table, i)), F(_mm256_i32gather_ps::<4>(table.add(1), i)));
        a + (at - base) * (b - a)
    }
}

/// The inverse of a covariance times the two right-hand sides. Zero where
/// the determinant is too small.
#[inline(always)]
fn solve(q: [F; 4], s: [F; 4], eps: f32) -> [F; 4] {
    let (s0, s3) = (s[0] + eps, s[3] + eps);
    let det = s0 * s3 - s[1] * s[2];
    let some = det.abs().gt(f(4.0 * f32::EPSILON));
    let reciprocal = 1.0 / det;
    let (i0, i1, i2, i3) = (s3 * reciprocal, -(s[1] * reciprocal), -(s[2] * reciprocal), s0 * reciprocal);
    [pick(some, q[0] * i0 + q[1] * i1, f(0.0)), pick(some, q[0] * i2 + q[1] * i3, f(0.0)),
     pick(some, q[2] * i0 + q[3] * i1, f(0.0)), pick(some, q[2] * i2 + q[3] * i3, f(0.0))]
}

/// A blur and the part of the strip it works on.
#[derive(Clone, Copy)]
struct Stage {
    blur: Blur,
    /// First row. Nothing above it exists for this stage.
    top: usize,
    /// First column, a multiple of eight, and the columns from there.
    left: usize,
    n: usize,
}

/// One strip and its planes.
struct Strip<'a> {
    plan: &'a Plan<'a>,
    base: *mut f32,
    stride: usize,
    height: usize,
    /// Results of the vertical recursions for one band, and room for the others.
    result: [Ring; 11],
    lines: [Ring; 1],
    buffer: Ring,
}

impl Strip<'_> {
    #[inline(always)]
    fn row(&self, ring: Ring, r: usize) -> *mut f32 { row(self.base, ring, self.stride, r) }

    /// A row from the first column of a stage on.
    #[inline(always)]
    fn at(&self, stage: &Stage, ring: Ring, r: usize) -> *mut f32 { self.row(ring, r).wrapping_add(stage.left) }

    /// Carry the downward recursion over the rows of a band.
    unsafe fn down(&self, band: usize, grouped: bool, source: Source, to: Ring, stage: &Stage) {
        unsafe {
            let c = [stage.blur.c[0], stage.blur.c[1], stage.blur.c[4], stage.blur.c[5]];
            let start = self.row(self.lines[0], 0);
            let second = |r: usize| source.1.map_or(std::ptr::null(), |p| self.at(stage, p, r) as *const f32);
            for r in band * ROWS..(band * ROWS + ROWS).min(self.height) {
                if r == stage.top {
                    let x = self.at(stage, source.0, r);
                    match source.1 {
                        Some(p) => start_row::<true>(x, self.at(stage, p, r), start, stage.blur.c[6], stage.n),
                        None => start_row::<false>(x, x, start, stage.blur.c[6], stage.n),
                    }
                }
                let before = r.max(stage.top + 1) - 1;
                let x = [self.at(stage, source.0, r) as *const f32, self.at(stage, source.0, before)];
                let y = [if r > stage.top { self.at(stage, to, r - 1) } else { start } as *const f32,
                    if r > stage.top + 1 { self.at(stage, to, r - 2) } else { start }];
                let (x2, out, none) = ([second(r), second(before)], self.at(stage, to, r), std::ptr::null_mut());
                match (grouped, source.1.is_some()) {
                    (false, false) => step_row::<false, false, false>(x, x2, y, out, none, none, c, stage.n),
                    (true, false) => step_row::<true, false, false>(x, x2, y, out, none, none, c, stage.n),
                    (false, true) => step_row::<false, true, false>(x, x2, y, out, none, none, c, stage.n),
                    (true, true) => step_row::<true, true, false>(x, x2, y, out, none, none, c, stage.n),
                }
            }
        }
    }

    /// Add the upward recursion to the rows of a band, into `result[to]`.
    unsafe fn up(&self, band: usize, grouped: bool, source: Source, from: Ring, to: usize, stage: &Stage) {
        unsafe {
            let c = [stage.blur.c[2], stage.blur.c[3], stage.blur.c[4], stage.blur.c[5]];
            let first = band * ROWS;
            let end = (first + ROWS).min(self.height);
            let last = (end - 1 + stage.blur.bands * ROWS).min(self.height - 1);
            // Three lines take turns as the newest result and the two before it.
            let line = |i: usize| self.row(self.lines[0], i % 3);
            let second = |r: usize| source.1.map_or(std::ptr::null(), |p| self.at(stage, p, r) as *const f32);
            let x = self.at(stage, source.0, last);
            for i in [last + 1, last + 2] {
                match source.1 {
                    Some(p) => start_row::<true>(x, self.at(stage, p, last), line(i), stage.blur.c[7], stage.n),
                    None => start_row::<false>(x, x, line(i), stage.blur.c[7], stage.n),
                }
            }
            for r in (first..=last).rev() {
                let (near, far) = ((r + 1).min(last), (r + 2).min(last));
                let x = [self.at(stage, source.0, near) as *const f32, self.at(stage, source.0, far)];
                let x2 = [second(near), second(far)];
                let y = [line(r + 1) as *const f32, line(r + 2)];
                let out = line(r);
                if r < end {
                    let (before, sum) = (self.at(stage, from, r) as *const f32, self.at(stage, self.result[to], r - first));
                    match (grouped, source.1.is_some()) {
                        (false, false) => step_row::<false, false, true>(x, x2, y, out, before, sum, c, stage.n),
                        (true, false) => step_row::<true, false, true>(x, x2, y, out, before, sum, c, stage.n),
                        (false, true) => step_row::<false, true, true>(x, x2, y, out, before, sum, c, stage.n),
                        (true, true) => step_row::<true, true, true>(x, x2, y, out, before, sum, c, stage.n),
                    }
                } else {
                    let none = std::ptr::null_mut();
                    match (grouped, source.1.is_some()) {
                        (false, false) => step_row::<false, false, false>(x, x2, y, out, none, none, c, stage.n),
                        (true, false) => step_row::<true, false, false>(x, x2, y, out, none, none, c, stage.n),
                        (false, true) => step_row::<false, true, false>(x, x2, y, out, none, none, c, stage.n),
                        (true, true) => step_row::<true, true, false>(x, x2, y, out, none, none, c, stage.n),
                    }
                }
            }
        }
    }

    /// The horizontal blur of `C` result planes from `first` on, in place.
    unsafe fn across<const C: usize, const GROUPED: u32, const LIMITED: bool>(&self, first: usize, stage: &Stage) {
        let mut planes = [std::ptr::null_mut(); C];
        let mut from = [std::ptr::null(); C];
        for k in 0..C {
            planes[k] = self.at(stage, self.result[first + k], 0);
            from[k] = planes[k] as *const f32;
        }
        unsafe { rows::<C, GROUPED, LIMITED>(from, planes, self.stride, stage.n, &stage.blur.c, self.row(self.buffer, 0)) }
    }

    unsafe fn across_to(&self, to: Ring, band: usize, stage: &Stage, limited: bool) {
        unsafe {
            let (from, to) = ([self.at(stage, self.result[0], 0) as *const f32], [self.at(stage, to, band * ROWS)]);
            let buffer = self.row(self.buffer, 0);
            if limited {
                rows::<1, 0, true>(from, to, self.stride, stage.n, &stage.blur.c, buffer);
            } else {
                rows::<1, 0, false>(from, to, self.stride, stage.n, &stage.blur.c, buffer);
            }
        }
    }
}

#[inline(always)]
unsafe fn same(now: F, before: *const f32) -> __m256i {
    unsafe { _mm256_cmpeq_epi32(_mm256_castps_si256(now.0), _mm256_castps_si256(_mm256_loadu_ps(before))) }
}

/// Saturation, UV and L* of one row. `above` is the same of the row before,
/// and `runs` counts how many rows each column has kept its values.
#[target_feature(enable = "avx2,fma")]
unsafe fn enter_row(
    input: *const f32, n: usize, m: &[[f32; 4]; 4], [sat, u, v, l]: [*mut f32; 4], above: [*const f32; 3], runs: *mut f32,
) -> Outcome {
    unsafe {
        let mut longest = _mm256_setzero_si256();
        let mut good = F(_mm256_castsi256_ps(_mm256_set1_epi32(-1)));
        let mut j = 0;
        while j < n {
            let mut last = [0.0f32; 32];
            let pixels = if j + 8 <= n {
                &*input.add(4 * j).cast::<[f32; 32]>()
            } else {
                for i in 0..8 {
                    std::ptr::copy_nonoverlapping(input.add(4 * (j + i).min(n - 1)), last.as_mut_ptr().add(4 * i), 4);
                }
                &last
            };
            let [r, g, b, _] = load(pixels);
            good = good.and(r.abs().lt(f(LIMIT))).and(g.abs().lt(f(LIMIT))).and(b.abs().lt(f(LIMIT)));
            let (s, us, vs, ls) = wide::enter8([r, g, b], m);
            put(sat.add(j), s);
            put(u.add(j), us);
            put(v.add(j), vs);
            put(l.add(j), ls);
            let colour = _mm256_and_si256(same(us, above[1].add(j)), same(vs, above[2].add(j)));
            let same = _mm256_or_si256(colour, same(s, above[0].add(j)));
            let run = _mm256_loadu_si256(runs.add(j).cast());
            let run = _mm256_and_si256(_mm256_sub_epi32(run, _mm256_set1_epi32(-1)), same);
            _mm256_storeu_si256(runs.add(j).cast(), run);
            longest = _mm256_max_epi32(longest, run);
            j += 8;
        }
        let flat = _mm256_cmpgt_epi32(longest, _mm256_set1_epi32(FLAT_ROWS - 2));
        if !good.all() {
            Outcome::Range
        } else if _mm256_movemask_epi8(flat) != 0 {
            Outcome::Flat
        } else {
            Outcome::Done
        }
    }
}

/// The regression of the colours on themselves. Writes b0 b1 a0 a1 a2 a3.
#[target_feature(enable = "avx2")]
unsafe fn solve_colour(uv: [*const f32; 2], cov: [*const f32; 3], out: [*mut f32; 6], eps: f32, n: usize) {
    unsafe {
        let mut j = 0;
        while j < n {
            let (u, v) = (get(uv[0].add(j)), get(uv[1].add(j)));
            let q1 = get(cov[1].add(j)) - u * v;
            let q = [get(cov[0].add(j)) - u * u, q1, q1, get(cov[2].add(j)) - v * v];
            let [a0, a1, a2, a3] = solve(q, q, eps);
            put(out[0].add(j), limit(u * (1.0 - a0) - a1 * v));
            put(out[1].add(j), limit(v - (a2 * u + a3 * v)));
            put(out[2].add(j), limit(a0));
            put(out[3].add(j), limit(a1));
            put(out[4].add(j), limit(a2));
            put(out[5].add(j), limit(a3));
            j += 8;
        }
    }
}

/// The regression of both corrections on the colours, in the same order.
#[target_feature(enable = "avx2")]
unsafe fn solve_guide(
    uv: [*const f32; 2], cov: [*const f32; 3], sat: *const f32, bright: *const f32, products: [*const f32; 4],
    out: [*mut f32; 6], eps: f32, n: usize,
) {
    unsafe {
        let mut j = 0;
        while j < n {
            let (u, v) = (get(uv[0].add(j)), get(uv[1].add(j)));
            let (sat, lum) = (get(sat.add(j)), get(bright.add(j)));
            let s1 = get(cov[1].add(j)) - u * v;
            let s = [get(cov[0].add(j)) - u * u, s1, s1, get(cov[2].add(j)) - v * v];
            let q = [get(products[0].add(j)) - u * sat, get(products[1].add(j)) - v * sat,
                get(products[2].add(j)) - u * lum, get(products[3].add(j)) - v * lum];
            let [a0, a1, a2, a3] = solve(q, s, eps);
            put(out[0].add(j), limit((sat - a1 * v) - a0 * u));
            put(out[1].add(j), limit(lum - (a2 * u + a3 * v)));
            put(out[2].add(j), limit(a0));
            put(out[3].add(j), limit(a1));
            put(out[4].add(j), limit(a2));
            put(out[5].add(j), limit(a3));
            j += 8;
        }
    }
}

/// The smoothed colours, HSB and the corrections they ask for. `ab` holds
/// b0 b1 a0 a1 a2 a3, `out` takes u v, H S B, and hue, saturation, brightness.
#[target_feature(enable = "avx2,fma")]
unsafe fn correct_row(plan: &Plan, uv: [*const f32; 2], sat: *const f32, l: *const f32, ab: [*const f32; 6], out: [*mut f32; 8], n: usize) {
    unsafe {
        let table = plan.weights.as_ptr();
        let recip = 1.0 / plan.white;
        let mut j = 0;
        while j < n {
            let (u, v) = (get(uv[0].add(j)), get(uv[1].add(j)));
            let (b0, b1) = (get(ab[0].add(j)), get(ab[1].add(j)));
            let (a0, a1, a2, a3) = (get(ab[2].add(j)), get(ab[3].add(j)), get(ab[4].add(j)), get(ab[5].add(j)));
            let delta0 = ((a0 * u + b0) - u) + a1 * v;
            let delta1 = ((a2 * u + b1) + a3 * v) - v;
            let w = weight(table, get(sat.add(j)) - plan.sat_shift);
            let (u, v) = (delta0 * w + u, delta1 * w + v);

            let l = get(l.add(j));
            let m2 = u * u + v * v;
            let c = (l.powf(L_EXP) * m2.powf(M_EXP)) * (recip * CHROMA_SCALE);
            let h = F(lx_vmath::angles::atan2(v.0, u.0));
            let b = (l * (1.0 + c.powf(HK))) * recip;
            let s = pick(b.gt(f(0.0)), c / b, f(0.0));
            let [hue, saturation, brightness] =
                wide::lookups([&plan.data.lut_hue, &plan.data.lut_saturation, &plan.data.lut_brightness], h);
            let coloured = c.gt(f(NORM_MIN));
            put(out[0].add(j), u);
            put(out[1].add(j), v);
            put(out[2].add(j), h);
            put(out[3].add(j), s);
            put(out[4].add(j), b);
            put(out[5].add(j), pick(coloured, hue, f(0.0)));
            put(out[6].add(j), pick(coloured, saturation, f(1.0)));
            put(out[7].add(j), pick(coloured, s * (brightness - 1.0), f(0.0)));
            j += 8;
        }
    }
}

/// The Scharr edges of the saturation around the middle row.
///
/// SAFETY: rows of `n >= 3` values, with room for eight more.
#[target_feature(enable = "avx2,fma")]
unsafe fn edge_row(sat: [*const f32; 3], amplitude: f32, out: *mut f32, n: usize) {
    unsafe {
        let (k, m) = (47.0 / 255.0, 162.0 / 255.0);
        let mut j = 1;
        while j < n - 1 {
            let (up, mid, low) = (sat[0].add(j), sat[1].add(j), sat[2].add(j));
            let (up0, up1, up2) = (get(up.sub(1)), get(up), get(up.add(1)));
            let (low0, low1, low2) = (get(low.sub(1)), get(low), get(low.add(1)));
            let gx = k * ((up0 + low0) - (up2 + low2)) + m * (get(mid.sub(1)) - get(mid.add(1)));
            let gy = k * ((up0 + up2) - (low0 + low2)) + m * (up1 - low1);
            let g = hypot(gx, gy) - 0.02;
            let g = pick(f(0.0).gt(g), f(0.0), g);
            put(out.add(j), limit(amplitude * (g * g)));
            j += 8;
        }
        *out = *out.add(1);
        *out.add(n - 1) = *out.add(n - 2);
    }
}

/// Apply the regression and go back to RGB, for `count` pixels from `first`.
#[target_feature(enable = "avx2,fma")]
#[allow(clippy::too_many_arguments)]
unsafe fn finish_row(
    plan: &Plan, uv: [*const f32; 2], hue: *const f32, sat: *const f32, edges: *const f32, hsb: [*const f32; 3],
    ab: [*const f32; 6], input: *const f32, output: *mut f32, first: usize, count: usize,
) {
    unsafe {
        let table = plan.weights.as_ptr();
        let mut i = 0;
        while i < count {
            let j = first + i;
            let (u, v) = (get(uv[0].add(j)), get(uv[1].add(j)));
            let (a0, a1, a2, a3) = (get(ab[2].add(j)), get(ab[3].add(j)), get(ab[4].add(j)), get(ab[5].add(j)));
            let cv0 = (a0 * u + a1 * v) + (get(ab[0].add(j)) - 1.0);
            let cv1 = (a2 * u + a3 * v) + get(ab[1].add(j));
            let edge = clampf(get(edges.add(j)), 0.0, 1.0);
            let sat = get(sat.add(j));
            let factor = 1.0 + cv0 * weight(table, sat - plan.sat_shift);
            let bright = (cv1 * (1.0 - edge)) * weight(table, sat - plan.bright_shift);
            let hsb = [get(hsb[0].add(j)), get(hsb[1].add(j)), get(hsb[2].add(j))];
            let rgb = wide::leave8(hsb, get(hue.add(j)), factor, bright, &plan.data.gamut_lut, plan.white, &plan.output_m);
            let (from, to) = (input.add(4 * i), output.add(4 * i));
            if i + 8 <= count {
                let [_, _, _, alpha] = load(&*from.cast::<[f32; 32]>());
                store([rgb[0], rgb[1], rgb[2], alpha], &mut *to.cast::<[f32; 32]>());
            } else {
                let mut last = [0.0f32; 32];
                store([rgb[0], rgb[1], rgb[2], f(0.0)], &mut last);
                for p in 0..count - i {
                    std::ptr::copy_nonoverlapping(last.as_ptr().add(4 * p), to.add(4 * p), 3);
                    *to.add(4 * p + 3) = *from.add(4 * p + 3);
                }
            }
            i += 8;
        }
    }
}

/// Mix one strip. `area` is its place with margins in the picture, `core` the
/// part of the picture to write. Anything but `Done` leaves it unfinished.
///
/// SAFETY: requires [`lx_vmath::angles`]. Both areas lie inside a picture of
/// `width` RGBA pixels per row, the strip has at least three rows and columns,
/// and nobody else touches the core of the output.
pub(crate) unsafe fn strip(
    plan: &Plan, memory: &mut Vec<f32>, input: *const f32, output: *mut f32, width: usize,
    area: [usize; 4], core: [usize; 4],
) -> Outcome {
    let [left, top, n, height] = area;
    let [core_x, core_y, core_w, core_h] = core;
    // Groups of eight may run past the end of a row, and the edges by a few more.
    let stride = n.next_multiple_of(8) + 8;
    let (ds, dh, dp) = (plan.edge.bands, plan.hue.bands, plan.guide.bands);
    // Bands from the corrections to the end.
    let rest = (2 * dp).max(ds);
    let mut layout = Layout { stride, len: 0 };
    let (lines, runs) = ([layout.ring(1)], layout.ring(1));
    let buffer = Ring { at: layout.len, bands: 1 };
    layout.len += 2 * 8 * 3 * stride;
    let result: [Ring; 11] = layout.rings(1);
    let [sat_in, sat_down] = layout.rings(ds + 1);
    let [u_in, v_in, u_down, v_down, uu_down, uv_down, vv_down, u_mean, v_mean] = layout.rings(dh + 1);
    let (ab_in, ab_down): ([Ring; 6], [Ring; 6]) = (layout.rings(dh + 1), layout.rings(dh + 1));
    let l = layout.ring(2 * dh + 1);
    let sat = layout.ring(2 * dh + rest - ds + 1);
    let [edge_in, edge_down] = layout.rings(ds + 1);
    let edges = layout.ring(rest - ds + 1);
    let hsb: [Ring; 3] = layout.rings(rest + 1);
    let [gu, gv, hue, satc, bright] = layout.rings(dp + 1);
    let [gu_mean, gv_mean, hue_mean] = layout.rings(rest - dp + 1);
    let guide_down: [Ring; 11] = layout.rings(dp + 1);
    let (gab_in, gab_down): ([Ring; 6], [Ring; 6]) = (layout.rings(rest - dp + 1), layout.rings(rest - dp + 1));
    if memory.len() < layout.len + 16 { memory.resize(layout.len + 16, 0.0); }
    let base = memory.as_mut_ptr();
    // SAFETY: 16 spare values leave room to start on a cache line.
    let base = unsafe { base.add(base.align_offset(64).min(16)) };
    let s = Strip { plan, base, stride, height, result, lines, buffer };
    let plan = s.plan;
    let whole = |blur| Stage { blur, top: 0, left: 0, n };
    let (edge, hue_stage) = (whole(plan.edge), whole(plan.hue));
    // The second regression is narrower than the first and needs less around
    // the core. At the border of the picture it starts where the strip does.
    let margin = (24.0 * plan.guide_sigma).ceil() as usize;
    let inside = |from: usize| from.saturating_sub(margin) / 8 * 8;
    let first = inside(core_x - left);
    let end = if left + n == width { n } else { (core_x - left + core_w + margin).min(n) };
    let inner = Stage { blur: plan.guide, top: inside(core_y - top), left: first, n: end - first };
    let eps = [plan.data.chroma_feathering, plan.data.param_feathering];

    let colour = [(Source(u_in, None), u_down, false), (Source(v_in, None), v_down, true),
        (Source(u_in, Some(u_in)), uu_down, false), (Source(u_in, Some(v_in)), uv_down, false),
        (Source(v_in, Some(v_in)), vv_down, false)];
    let d = guide_down;
    let guide = [(Source(gu, None), d[0], false), (Source(gv, None), d[1], true),
        (Source(gu, Some(gu)), d[2], false), (Source(gu, Some(gv)), d[3], false), (Source(gv, Some(gv)), d[4], false),
        (Source(hue, None), d[5], false), (Source(satc, None), d[6], true),
        (Source(gu, Some(satc)), d[7], false), (Source(gv, Some(satc)), d[8], false),
        (Source(gu, Some(bright)), d[9], false), (Source(gv, Some(bright)), d[10], false)];

    let bands = height.div_ceil(ROWS);
    let delay = 2 * dh + rest;
    // The bands that hold rows of the core.
    let wanted = (core_y - top) / ROWS..(core_y - top + core_h).div_ceil(ROWS);
    let p = |ring: Ring, r: usize| s.row(ring, r);
    let c = |ring: Ring, r: usize| s.row(ring, r) as *const f32;
    // The same rows from the first column of the second regression on.
    let g = |ring: Ring, r: usize| s.at(&inner, ring, r) as *const f32;
    let guided = inner.top / ROWS..bands;
    let band_rows = |band: usize| band * ROWS..(band * ROWS + ROWS).min(height);

    for k in 0..wanted.end + delay {
        // SAFETY: each plane keeps the bands that the stages below still read.
        unsafe {
            if k < bands {
                for r in band_rows(k) {
                    let from = input.add(4 * ((top + r) * width + left));
                    // No row above the first: zeros, which at most start a run one row early.
                    if r == 0 { std::slice::from_raw_parts_mut(p(runs, 0), 2 * stride).fill(0.0); }
                    let before = if r > 0 { [sat_in, u_in, v_in].map(|ring| c(ring, r - 1)) } else { [c(runs, 1); 3] };
                    let out = [sat_in, u_in, v_in, l].map(|ring| p(ring, r));
                    match enter_row(from, n, &plan.input_m, out, before, p(runs, 0)) {
                        Outcome::Done => {}
                        other => return other,
                    }
                }
                s.down(k, false, Source(sat_in, None), sat_down, &edge);
                for (source, to, grouped) in colour { s.down(k, grouped, source, to, &hue_stage); }
            }
            if let Some(band) = k.checked_sub(ds).filter(|&band| band < bands) {
                s.up(band, false, Source(sat_in, None), sat_down, 0, &edge);
                s.across_to(sat, band, &edge, false);
            }
            if let Some(band) = k.checked_sub(dh).filter(|&band| band < bands) {
                for (i, (source, from, grouped)) in colour.into_iter().enumerate() {
                    s.up(band, grouped, source, from, i, &hue_stage);
                }
                s.across::<3, 0b010, false>(0, &hue_stage);
                s.across::<2, 0, false>(3, &hue_stage);
                for r in band_rows(band) {
                    let t = [0, 1, 2, 3, 4].map(|i| c(result[i], r % ROWS));
                    solve_colour([t[0], t[1]], [t[2], t[3], t[4]], ab_in.map(|ring| p(ring, r)), eps[0], n);
                    std::ptr::copy_nonoverlapping(t[0], p(u_mean, r), stride);
                    std::ptr::copy_nonoverlapping(t[1], p(v_mean, r), stride);
                }
                for i in 0..6 { s.down(band, i == 1, Source(ab_in[i], None), ab_down[i], &hue_stage); }
            }
            if let Some(band) = k.checked_sub(2 * dh).filter(|&band| band < bands) {
                for r in band_rows(band) {
                    let middle = r.clamp(1, height - 2);
                    edge_row([c(sat, middle - 1), c(sat, middle), c(sat, middle + 1)], plan.gradient_amp, p(edge_in, r), n);
                }
                s.down(band, false, Source(edge_in, None), edge_down, &edge);
            }
            if let Some(band) = k.checked_sub(2 * dh).filter(|band| guided.contains(band)) {
                for i in 0..6 { s.up(band, i == 1, Source(ab_in[i], None), ab_down[i], i, &hue_stage); }
                s.across::<3, 0b010, true>(0, &hue_stage);
                s.across::<3, 0, true>(3, &hue_stage);
                for r in band_rows(band) {
                    let ab = [0, 1, 2, 3, 4, 5].map(|i| g(result[i], r % ROWS));
                    let out = [gu, gv, hsb[0], hsb[1], hsb[2], hue, satc, bright].map(|ring| s.at(&inner, ring, r));
                    correct_row(plan, [g(u_mean, r), g(v_mean, r)], g(sat, r), g(l, r), ab, out, inner.n);
                }
                for (source, to, grouped) in guide { s.down(band, grouped, source, to, &inner); }
            }
            if let Some(band) = k.checked_sub(2 * dh + ds).filter(|band| wanted.contains(band)) {
                s.up(band, false, Source(edge_in, None), edge_down, 0, &edge);
                s.across_to(edges, band, &edge, true);
            }
            if let Some(band) = k.checked_sub(2 * dh + dp).filter(|band| guided.contains(band)) {
                for (i, (source, from, grouped)) in guide.into_iter().enumerate() {
                    s.up(band, grouped, source, from, i, &inner);
                }
                s.across::<3, 0b010, false>(0, &inner);
                s.across::<3, 0, false>(3, &inner);
                s.across::<3, 0b001, false>(6, &inner);
                s.across::<2, 0, false>(9, &inner);
                for r in band_rows(band) {
                    let t = result.map(|ring| g(ring, r % ROWS));
                    solve_guide([t[0], t[1]], [t[2], t[3], t[4]], t[6], g(bright, r), [t[7], t[8], t[9], t[10]],
                        gab_in.map(|ring| s.at(&inner, ring, r)), eps[1], inner.n);
                    std::ptr::copy_nonoverlapping(t[0], s.at(&inner, gu_mean, r), inner.n.next_multiple_of(8));
                    std::ptr::copy_nonoverlapping(t[1], s.at(&inner, gv_mean, r), inner.n.next_multiple_of(8));
                    std::ptr::copy_nonoverlapping(t[5], s.at(&inner, hue_mean, r), inner.n.next_multiple_of(8));
                }
                for i in 0..6 { s.down(band, i == 1, Source(gab_in[i], None), gab_down[i], &inner); }
            }
            if let Some(band) = k.checked_sub(delay).filter(|band| wanted.contains(band)) {
                for i in 0..6 { s.up(band, i == 1, Source(gab_in[i], None), gab_down[i], i, &inner); }
                s.across::<3, 0b010, true>(0, &inner);
                s.across::<3, 0, true>(3, &inner);
                for r in band_rows(band) {
                    let y = top + r;
                    if y < core_y || y >= core_y + core_h { continue; }
                    let at = 4 * (y * width + core_x);
                    finish_row(plan, [c(gu_mean, r), c(gv_mean, r)], c(hue_mean, r), c(sat, r), c(edges, r),
                        hsb.map(|ring| c(ring, r)), [0, 1, 2, 3, 4, 5].map(|i| c(result[i], r % ROWS)),
                        input.add(at), output.add(at), core_x - left, core_w);
                }
            }
        }
    }
    Outcome::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{commit_single_thread_reference, process, Params, NODES, WORK_REC2020};
    use lx_vmath::testing::Random;

    fn plan<'a>(data: &'a Data, weights: &'a [f32], scale: f32) -> Plan<'a> { crate::tiles::plan(data, &WORK_REC2020, weights, scale) }

    fn data() -> Data {
        let mut p = Params {
            threshold: 0.024, smoothing_hue: 1.0, contrast: 0.0, white_level: 1.0, chroma_size: 1.5, param_size: 1.0,
            use_filter: 1, saturation: [1.0; NODES], hue: [0.0; NODES], brightness: [1.0; NODES], hue_shift: 0.0,
        };
        (p.saturation[0], p.hue[3], p.brightness[5]) = (1.4, -20.0, 0.7);
        commit_single_thread_reference(&p, Some(&WORK_REC2020))
    }

    /// One strip over a whole small picture is the walk of that picture. Old
    /// contents of the working memory must not show.
    #[test]
    fn a_strip_over_everything_is_the_walk() {
        if !lx_vmath::angles() { return; }
        let data = data();
        let weights = crate::lut::satweights(data.contrast);
        let mut random = Random::new(105);
        for (w, h) in [(3, 3), (3, 40), (40, 3), (8, 8), (9, 17), (61, 47), (64, 64), (123, 90)] {
            let input: Vec<f32> = (0..4 * w * h).map(|_| random.unit() * 1.2 - 0.1).collect();
            for scale in [0.1, 0.3, 0.45, 0.6, 0.8, 1.0] {
                let mut want = vec![0.0; input.len()];
                assert!(process(&data, Some(&WORK_REC2020), &input, &mut want, w as i32, h as i32, scale, false));
                let plan = plan(&data, &weights, scale);
                for fill in [0.0, f32::NAN, f32::INFINITY, 1.0e-41] {
                    let mut memory = vec![fill; 3_000_000];
                    let mut got = vec![7.0; input.len()];
                    let all = [0, 0, w, h];
                    // SAFETY: both areas are the whole picture.
                    let end = unsafe { strip(&plan, &mut memory, input.as_ptr(), got.as_mut_ptr(), w, all, all) };
                    assert_eq!(end, Outcome::Done);
                    for (i, (a, b)) in want.iter().zip(&got).enumerate() {
                        assert!(a.to_bits() == b.to_bits(), "{w}x{h} scale {scale} fill {fill} lane {i}: {a} vs {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_strip_reports_what_it_does_not_cover() {
        if !lx_vmath::angles() { return; }
        let data = data();
        let weights = crate::lut::satweights(data.contrast);
        let plan = plan(&data, &weights, 1.0);
        let (w, h) = (50, 40);
        let mut random = Random::new(6);
        let noise: Vec<f32> = (0..4 * w * h).map(|_| random.unit()).collect();
        let end = |input: &[f32]| {
            let all = [0, 0, w, h];
            let mut out = vec![0.0; input.len()];
            // SAFETY: both areas are the whole picture.
            unsafe { strip(&plan, &mut Vec::new(), input.as_ptr(), out.as_mut_ptr(), w, all, all) }
        };
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0e5, -1.0e5] {
            for at in [0, 4 * (w * h - 1) + 2, 4 * (w * 20 + 49) + 1] {
                let mut input = noise.clone();
                input[at] = bad;
                assert_eq!(end(&input), Outcome::Range, "{bad} at {at}");
                assert!(!covers(&input));
            }
        }
        // Alpha is only carried along.
        let mut input = noise.clone();
        input[4 * 77 + 3] = f32::NAN;
        assert_eq!(end(&input), Outcome::Done);
        for (rows, want) in [(7, Outcome::Done), (8, Outcome::Flat)] {
            let mut input = noise.clone();
            for y in 20..20 + rows { input[4 * (y * w + 49)..][..3].copy_from_slice(&[0.9, 0.8, 0.7]); }
            assert_eq!(end(&input), want, "{rows} equal rows");
        }
    }
}
