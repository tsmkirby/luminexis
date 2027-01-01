// SPDX-License-Identifier: GPL-3.0-or-later
// Port of GreyCard 0.14.1 retouch by Jess Olmstead and contributors.
//! Clone and heal: a region of the picture replaced from another
//! part of it. Clone copies the source under a soft edge. Heal keeps
//! the source's texture and gives it the destination's color and
//! light, the classic frequency separation, with the destination's
//! low frequencies taken from outside the region so the blemish being
//! removed does not color its own replacement.

/// Premultiplied linear camera RGB deltas in binary16, relative to As Shot.
#[derive(Clone)]
pub struct Fill {
    pub key: [u8; 32],
    pub gains: [f32; 3],
    pub rect: Rect,
    pub rgb: std::sync::Arc<[u16]>,
}
impl std::fmt::Debug for Fill {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fill")
            .field("key", &self.key)
            .field("rect", &self.rect)
            .field("gains", &self.gains)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Fill {
    fn eq(&self, b: &Self) -> bool {
        self.key == b.key && self.rect == b.rect && self.gains == b.gains
    }
}
mod edit;
mod window;
pub use window::{Rect, Replay};
#[cfg(test)]
mod tests;
pub use edit::{Method, Patch, Pos, Retouch, Stroke};

/// Linear RGBA, with alpha or the auxiliary fourth lane left intact.
pub struct Image<'a> {
    pub w: usize,
    pub h: usize,
    pub data: &'a mut [f32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Clone,
    Heal,
}

/// A destination: a window of the picture, each pixel's coverage (0
/// to 1, the region itself with its soft edge) and the ring just
/// outside it that says what the region's surroundings look like.
#[derive(Debug, Clone)]
pub struct Region {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub cover: Vec<f32>,
    pub ring: Vec<f32>,
}

impl Region {
    /// The region's own size, in pixels: the extent of its coverage.
    pub fn radius(&self) -> f32 {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.cover[y * self.width + x] > 0.0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        if x0 == usize::MAX {
            return 1.0;
        }
        ((x1 - x0).max(y1 - y0) as f32 / 2.0).max(1.0)
    }
}

/// Where to take the source from: the offset whose surroundings match
/// the region's ring best, from candidates on two rings around it.
pub fn find_source(image: &Image, region: &Region) -> (i32, i32) {
    scores(image, region)
        .into_iter()
        .fold(((0, 0), f32::INFINITY), |best, candidate| {
            if candidate.1 < best.1 {
                candidate
            } else {
                best
            }
        })
        .0
}

fn scores(image: &Image, region: &Region) -> Vec<((i32, i32), f32)> {
    let r = region.radius();
    let mut candidates = Vec::with_capacity(32);
    for &scale in &[2.2f32, 3.2] {
        for k in 0..16 {
            let angle = k as f32 * std::f32::consts::TAU / 16.0;
            let offset = (
                (angle.cos() * r * scale).round() as i32,
                (angle.sin() * r * scale).round() as i32,
            );
            if !inside(image, region, offset) {
                continue;
            }
            candidates.push((offset, f32::INFINITY));
        }
    }
    // Scores are independent. Keep both the pixel sum and tie breaking in source order.
    let threshold = if region.cover.len() > 4096 { 1 } else { 32 };
    lx_par::par_bands_mut(&mut candidates, 1, threshold, |_, batch| {
        for (offset, score) in batch {
            *score = ring_score(image, region, *offset);
        }
    });
    candidates
}

fn inside(image: &Image, region: &Region, offset: (i32, i32)) -> bool {
    let x0 = region.x as i32 + offset.0;
    let y0 = region.y as i32 + offset.1;
    x0 >= 0
        && y0 >= 0
        && x0 + region.width as i32 <= image.w as i32
        && y0 + region.height as i32 <= image.h as i32
}

/// The mean squared difference over the ring between the picture and
/// the picture shifted by `offset`.
fn ring_score(image: &Image, region: &Region, offset: (i32, i32)) -> f32 {
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for y in 0..region.height {
        for x in 0..region.width {
            let w = region.ring[y * region.width + x];
            if w <= 0.0 {
                continue;
            }
            let d = pixel(image, region.x + x, region.y + y);
            let s = pixel(
                image,
                (region.x as i32 + x as i32 + offset.0) as usize,
                (region.y as i32 + y as i32 + offset.1) as usize,
            );
            sum += w * ((d[0] - s[0]).powi(2) + (d[1] - s[1]).powi(2) + (d[2] - s[2]).powi(2));
            weight += w;
        }
    }
    if weight > 0.0 {
        sum / weight
    } else {
        f32::INFINITY
    }
}

fn pixel(image: &Image, x: usize, y: usize) -> [f32; 3] {
    let x = x.min(image.w - 1);
    let y = y.min(image.h - 1);
    let i = (y * image.w + x) * 4;
    [image.data[i], image.data[i + 1], image.data[i + 2]]
}

/// Replace the region from the picture `offset` away, by `method`, at
/// `opacity`.
pub fn apply(
    image: &mut Image,
    region: &Region,
    offset: (i32, i32),
    method: Operation,
    opacity: f32,
) {
    Scratch::default().apply(image, region, offset, method, opacity);
}

/// Retain one patch's planes across strokes and drag steps.
#[derive(Default)]
pub struct Scratch {
    src: Vec<f32>,
    low: Vec<f32>,
    dst: Vec<f32>,
    weight: Vec<f32>,
    rows: Vec<f32>,
}

impl Scratch {
    pub fn apply(
        &mut self,
        image: &mut Image,
        region: &Region,
        offset: (i32, i32),
        method: Operation,
        opacity: f32,
    ) {
        let (w, h) = (region.width, region.height);
        let Self {
            src,
            low,
            dst,
            weight,
            rows,
        } = self;
        src.resize(w * h * 3, 0.);
        // Snapshot before any writes, including when source and destination overlap.
        lx_par::par_bands_mut(src, 3 * w, (32768 / w).max(1), |first, band| {
            for (y, row) in band.chunks_exact_mut(3 * w).enumerate() {
                let sy = ((region.y + first + y) as i32)
                    .saturating_add(offset.1)
                    .max(0) as usize;
                for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let sx = ((region.x + x) as i32).saturating_add(offset.0).max(0) as usize;
                    p.copy_from_slice(&pixel(image, sx, sy));
                }
            }
        });
        if method == Operation::Heal {
            let sigma = (region.radius() / 2.).max(1.5);
            let r = (((4. * sigma * sigma + 1.).sqrt() - 1.) / 2.)
                .round()
                .max(1.) as usize;
            low.clone_from(src);
            rows.resize(src.len(), 0.);
            dst.resize(src.len(), 0.);
            weight.resize(w * h, 0.);
            for (i, v) in weight.iter_mut().enumerate() {
                *v = 1. - region.cover[i];
            }
            lx_par::par_bands_mut(dst, 3 * w, (32768 / w).max(1), |first, band| {
                for (y, row) in band.chunks_exact_mut(w * 3).enumerate() {
                    let start = ((region.y + first + y) * image.w + region.x) * 4;
                    for (x, p) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let a = weight[(first + y) * w + x];
                        for c in 0..3 {
                            p[c] = image.data[start + 4 * x + c] * a;
                        }
                    }
                }
            });
            blur(low, rows, w, h, 3, r);
            blur(dst, rows, w, h, 3, r);
            blur(weight, &mut rows[..w * h], w, h, 1, r);
            lx_par::par_bands_mut(src, 3, 32768, |first, band| {
                let n = band.len() / 3;
                combine(
                    band,
                    &low[first * 3..(first + n) * 3],
                    &dst[first * 3..(first + n) * 3],
                    &weight[first..first + n],
                );
            });
        }
        apply_replacement(image, region, src, opacity);
    }
}

fn combine(src: &mut [f32], low: &[f32], dst: &[f32], weight: &[f32]) {
    let at = 0;
    #[cfg(target_arch = "x86_64")]
    let at = if lx_vmath::available() {
        // SAFETY: runtime feature check, slices checked in wide.
        unsafe { wide(src, low, dst, weight) }
    } else {
        at
    };
    for i in at..src.len() {
        src[i] = src[i] - low[i] + dst[i] / weight[i / 3].max(1e-6);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn wide(src: &mut [f32], low: &[f32], dst: &[f32], weight: &[f32]) -> usize {
    use lx_vmath::lanes::*;
    use std::arch::x86_64::*;
    assert_eq!(src.len(), low.len());
    assert_eq!(src.len(), dst.len());
    assert_eq!(src.len(), 3 * weight.len());
    // Eight consecutive RGB triples occupy three interleaved vectors.
    let idx = [
        _mm256_setr_epi32(0, 0, 0, 1, 1, 1, 2, 2),
        _mm256_setr_epi32(2, 3, 3, 3, 4, 4, 4, 5),
        _mm256_setr_epi32(5, 5, 6, 6, 6, 7, 7, 7),
    ];
    for i in (0..src.len() / 24).map(|k| k * 24) {
        // SAFETY: each iteration consumes 24 RGB floats and eight weights.
        unsafe {
            let m = _mm256_max_ps(
                _mm256_loadu_ps(weight.as_ptr().add(i / 3)),
                _mm256_set1_ps(1e-6),
            );
            lx_vmath::each3!(c=>{
                let j=i+8*c;
                let s=F(_mm256_loadu_ps(src.as_ptr().add(j)));
                let l=F(_mm256_loadu_ps(low.as_ptr().add(j)));
                let d=F(_mm256_loadu_ps(dst.as_ptr().add(j)));
                let v=s-l+d/F(_mm256_permutevar8x32_ps(m,idx[c]));
                _mm256_storeu_ps(src.as_mut_ptr().add(j),v.0)
            });
        }
    }
    src.len() / 24 * 24
}
/// Blend `replacement`, the region's window in the picture's own
/// values, into the picture under the coverage at `opacity`. Its
/// values may be kept in any element that widens to f32 exactly: a
/// fill kept at half precision is blended from where it is kept, with
/// no copy, to the bit as its values widened first would be.
pub fn apply_replacement<T: Copy>(
    image: &mut Image,
    region: &Region,
    replacement: &[T],
    opacity: f32,
) where
    f32: From<T>,
{
    let w = region.width;
    for y in 0..region.height {
        for x in 0..w {
            let a = (region.cover[y * w + x] * opacity).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let i = ((region.y + y) * image.w + region.x + x) * 4;
            let j = (y * w + x) * 3;
            for c in 0..3 {
                image.data[i + c] += (f32::from(replacement[j + c]) - image.data[i + c]) * a;
            }
        }
    }
}

fn blur(data: &mut [f32], rows: &mut [f32], w: usize, h: usize, ch: usize, r: usize) {
    for _ in 0..3 {
        box_pass(data, rows, w, h, ch, r);
    }
}

/// How many floats of a row the column pass of [`box_pass`] takes at
/// once: each strip's rows are read and written whole.
const STRIP: usize = 128;

/// One box blur of `data` in place, rows then columns, `ch` channels,
/// window clamped at the edges, `scratch` (as long as `data`) holding
/// the rows' pass: each output the mean of its window, taken as the
/// difference of two running sums. Rows are summed one per task; the
/// columns a strip of [`STRIP`] floats at a time, down the rows in
/// order, keeping only the running sums the window still reaches. Every
/// sum adds the same values in the same order as one column summed
/// alone, so the result is that one's to the bit (the tests'
/// `box_pass_plain`, the pass as it was).
fn box_pass(data: &mut [f32], scratch: &mut [f32], w: usize, h: usize, ch: usize, r: usize) {
    let stride = w * ch;
    if stride == 0 || h == 0 {
        return;
    }
    let parallel = w * h > 192 * 192;
    lx_par::par_bands_mut(
        scratch,
        stride,
        if parallel { 1 } else { h },
        |first, band| {
            let mut sum = vec![0.0f32; stride + ch];
            for (y, out) in band.chunks_exact_mut(stride).enumerate() {
                let from = (first + y) * stride;
                let row = &data[from..from + stride];
                for i in 0..stride {
                    sum[i + ch] = sum[i] + row[i];
                }
                for x in 0..w {
                    let a = x.saturating_sub(r);
                    let b = (x + r + 1).min(w);
                    let count = (b - a) as f32;
                    for c in 0..ch {
                        out[x * ch + c] = (sum[b * ch + c] - sum[a * ch + c]) / count;
                    }
                }
            }
        },
    );
    // Each strip of whole pixels: its piece of every row of `data`,
    // written by that strip's task alone.
    let sw = (STRIP / ch).max(1) * ch;
    let mut strips: Vec<Vec<&mut [f32]>> = (0..stride.div_ceil(sw))
        .map(|_| Vec::with_capacity(h))
        .collect();
    for row in data.chunks_mut(stride) {
        for (k, piece) in row.chunks_mut(sw).enumerate() {
            strips[k].push(piece);
        }
    }
    // The running sums from row a to row b, b - a at most 2r + 1: a
    // ring of 2r + 2 of them, or every one for a short picture.
    let held = (h + 1).min(2 * r + 2);
    let scratch = &*scratch;
    let min_strips = if parallel { 1 } else { strips.len() };
    lx_par::par_bands_mut(&mut strips, 1, min_strips, |first, batch| {
        let mut ring = Vec::new();
        for (i, out) in batch.iter_mut().enumerate() {
            let k = first + i;
            let x0 = k * sw;
            let n = out[0].len();
            ring.clear();
            ring.resize(held * n, 0.0);
            // The sums at rows 0 to `made` are made, row i's in slot
            // i % held.
            let mut made = 0;
            for (y, piece) in out.iter_mut().enumerate() {
                let a = y.saturating_sub(r);
                let b = (y + r + 1).min(h);
                while made < b {
                    let row = &scratch[made * stride + x0..made * stride + x0 + n];
                    let (from, to) = ((made % held) * n, ((made + 1) % held) * n);
                    for j in 0..n {
                        ring[to + j] = ring[from + j] + row[j];
                    }
                    made += 1;
                }
                let count = (b - a) as f32;
                let (sa, sb) = ((a % held) * n, (b % held) * n);
                for (j, o) in piece.iter_mut().enumerate() {
                    *o = (ring[sb + j] - ring[sa + j]) / count;
                }
            }
        }
    });
}

const RING: f32 = 1.7;

struct InPixels {
    pts: Vec<(f32, f32)>,
    r: f32,
    inner: f32,
    window: (usize, usize, usize, usize),
    on: bool,
}
fn layout<'a>(
    strokes: impl IntoIterator<Item = (&'a [Pos], f32)>,
    feather: f32,
    w: usize,
    h: usize,
) -> Option<(Rect, Vec<InPixels>)> {
    if w == 0 || h == 0 || !feather.is_finite() {
        return None;
    }
    let scale = w as f32;
    let feather = feather.clamp(0., 1.);
    let strokes: Vec<InPixels> = strokes
        .into_iter()
        .filter(|(points, radius)| {
            !points.is_empty()
                && radius.is_finite()
                && points.iter().flatten().all(|p| p.is_finite())
        })
        .map(|(points, radius)| {
            let r = (radius * scale).max(0.5);
            let pts: Vec<(f32, f32)> = points
                .iter()
                .map(|p| (p[0] * scale, p[1] * scale))
                .collect();
            let reach = r * RING + 1.0;
            let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
            for &(x, y) in &pts {
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
            }
            let window = (
                (lo.0 - reach).floor().max(0.0) as usize,
                (lo.1 - reach).floor().max(0.0) as usize,
                ((hi.0 + reach).ceil() as usize).saturating_add(1).min(w),
                ((hi.1 + reach).ceil() as usize).saturating_add(1).min(h),
            );
            let on = hi.0 + reach >= 0.0
                && hi.1 + reach >= 0.0
                && lo.0 - reach < w as f32
                && lo.1 - reach < h as f32;
            InPixels {
                pts,
                r,
                inner: r * (1.0 - feather).max(0.02),
                window,
                on,
            }
        })
        .collect();
    // A stroke off the picture reaches none of it and does not
    // widen the window; when none is on it, the first stroke's
    // window stands, as it always did.
    let mut kept = strokes;
    if kept.iter().any(|s| s.on) {
        kept.retain(|s| s.on);
    } else {
        kept.truncate(1);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for s in &kept {
        x0 = x0.min(s.window.0);
        y0 = y0.min(s.window.1);
        x1 = x1.max(s.window.2);
        y1 = y1.max(s.window.3);
    }
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    Some((
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        },
        kept,
    ))
}

fn region<'a>(
    strokes: impl IntoIterator<Item = (&'a [Pos], f32)>,
    feather: f32,
    w: usize,
    h: usize,
) -> Option<Region> {
    let (
        Rect {
            x: x0,
            y: y0,
            w: rw,
            h: rh,
        },
        kept,
    ) = layout(strokes, feather, w, h)?;
    let (x1, y1) = (x0 + rw, y0 + rh);
    // Each stroke measured over its own window only, and merged:
    // past its ring a stroke gives a pixel no cover and no ring,
    // so this is the union over the whole window, at a cost of
    // each stroke's own area rather than every stroke's on every
    // pixel.
    let mut cover = vec![0.0f32; rw * rh];
    let mut inside = vec![false; rw * rh];
    let mut near = vec![false; rw * rh];
    for s in &kept {
        let (sx0, sy0, sx1, sy1) = s.window;
        let (sx0, sy0, sx1, sy1) = (sx0.max(x0), sy0.max(y0), sx1.min(x1), sy1.min(y1));
        if sx0 >= sx1 || sy0 >= sy1 {
            continue;
        }
        measure_stroke(&s.pts, s.r * RING, (sx0, sy0, sx1, sy1), |x, y, d| {
            let i = (y - y0) * rw + (x - x0);
            cover[i] = cover[i].max(1.0 - smoothstep(s.inner, s.r, d));
            inside[i] |= d <= s.r;
            near[i] |= d <= s.r * RING;
        });
    }
    let ring = inside
        .iter()
        .zip(&near)
        .map(|(&inside, &near)| if !inside && near { 1.0 } else { 0.0 })
        .collect();
    Some(Region {
        x: x0,
        y: y0,
        width: rw,
        height: rh,
        cover,
        ring,
    })
}

/// The rows [`measure_stroke`] measures together: its buffer is a band
/// of them as wide as the segments reaching the band, not the stroke's
/// whole window.
const BAND: usize = 64;

/// Each pixel of `window` (x0, y0, x1, y1, in pixels) within `ring` of
/// the polyline `pts` given to `each` with its distance, which is
/// GreyCard's distance_to_polyline's to the bit; a pixel no segment comes near
/// is not given, and a pixel given may be given a distance past `ring`.
/// A region reads a pixel past `ring` as no cover and no ring, so those
/// left out change nothing.
///
/// Each segment is measured only over its own capsule's box, the
/// segment grown by `ring` and a margin, so the cost is the sum of the
/// segments' boxes, not the stroke's box times its points. The least of
/// the squared distances is kept and its root taken last: the root is
/// correctly rounded and never decreasing, so the root of the least is
/// the least of the roots, bit for bit, and a least over any order is
/// the same least. Rows are taken a band at a time, the buffer the
/// width the band's segments reach.
fn measure_stroke(
    pts: &[(f32, f32)],
    ring: f32,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    mut each: impl FnMut(usize, usize, f32),
) {
    // A pixel past a segment's box is further from the segment than
    // `ring` by the margin: two pixels, and the rounding of points far
    // off the picture, so no rounding brings a skipped segment within
    // `ring` (notes, "A stroke's region in the stroke's own time").
    let far = pts
        .iter()
        .fold(0.0f32, |m, &(x, y)| m.max(x.abs()).max(y.abs()));
    let reach = ring + 2.0 + far * f32::EPSILON * 64.0;
    let span = |lo: f32, hi: f32, a: usize, b: usize| {
        // Pixel centers at n + 0.5 within [lo, hi].
        let first = (lo - 0.5).floor().max(a as f32).min(b as f32);
        let last = ((hi - 0.5).ceil() + 1.0).max(a as f32).min(b as f32);
        (first as usize, last as usize)
    };
    // Each segment, as GreyCard's distance_to_polyline walks them (the last
    // point one of no length), and its box on the window.
    struct Segment {
        a: (f32, f32),
        e: (f32, f32),
        len2: f32,
        xs: (usize, usize),
        ys: (usize, usize),
    }
    let segments: Vec<Segment> = pts
        .iter()
        .enumerate()
        .map(|(i, &a)| {
            let b = pts.get(i + 1).copied().unwrap_or(a);
            let e = (b.0 - a.0, b.1 - a.1);
            Segment {
                a,
                e,
                len2: e.0 * e.0 + e.1 * e.1,
                xs: span(a.0.min(b.0) - reach, a.0.max(b.0) + reach, x0, x1),
                ys: span(a.1.min(b.1) - reach, a.1.max(b.1) + reach, y0, y1),
            }
        })
        .filter(|s| s.xs.0 < s.xs.1 && s.ys.0 < s.ys.1)
        .collect();
    let mut least: Vec<f32> = Vec::new();
    let mut band = y0;
    while band < y1 {
        let end = (band + BAND).min(y1);
        let here = || {
            segments
                .iter()
                .filter(move |s| s.ys.0 < end && s.ys.1 > band)
        };
        let (bx0, bx1) = here().fold((usize::MAX, 0), |(lo, hi), s| {
            (lo.min(s.xs.0), hi.max(s.xs.1))
        });
        if bx0 >= bx1 {
            band = end;
            continue;
        }
        let w = bx1 - bx0;
        least.clear();
        least.resize(w * (end - band), f32::MAX);
        for s in here() {
            let (ys0, ys1) = (s.ys.0.max(band), s.ys.1.min(end));
            let (a, (ex, ey), len2) = (s.a, s.e, s.len2);
            for y in ys0..ys1 {
                let row = (y - band) * w;
                let py = y as f32 + 0.5;
                for x in s.xs.0..s.xs.1 {
                    let p = (x as f32 + 0.5, py);
                    // As GreyCard's distance_to_polyline has it, short of the root.
                    let t = if len2 > 0.0 {
                        (((p.0 - a.0) * ex + (p.1 - a.1) * ey) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (qx, qy) = (a.0 + ex * t, a.1 + ey * t);
                    let d2 = (p.0 - qx).powi(2) + (p.1 - qy).powi(2);
                    let at = &mut least[row + x - bx0];
                    *at = at.min(d2);
                }
            }
        }
        for y in band..end {
            for x in bx0..bx1 {
                let d2 = least[(y - band) * w + x - bx0];
                if d2 != f32::MAX {
                    each(x, y, d2.sqrt());
                }
            }
        }
        band = end;
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x < a { 0.0 } else { 1.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
