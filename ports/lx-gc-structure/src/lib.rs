// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from GreyCard 0.14.1 by Jess Olmstead and contributors.
//! Structure on interleaved, scene-linear Rec.2020 RGBA. Alpha is preserved.
use rayon::prelude::*;
pub const LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];
pub const MID_GREY: f32 = 0.18;
pub const FLOOR: f32 = 1e-6;
pub const TEXTURE_RADIUS_FRACTION: f32 = 1.0 / 2000.0;
pub const MIN_TEXTURE_RADIUS: usize = 2;
pub const CLARITY_RADIUS_FRACTION: f32 = 1.0 / 40.0;
pub const MIN_CLARITY_RADIUS: usize = 8;
pub const STRUCTURE_RADIUS_FRACTION: f32 = 1.0 / 12.0;
pub const MIN_STRUCTURE_RADIUS: usize = 24;
pub const STRUCTURE_COARSE_FROM_RADIUS: usize = 256;
pub const STRUCTURE_COARSE_STEP: usize = 16;
pub const COARSE_FROM_RADIUS: usize = 64;
pub const COARSE_STEP: usize = 4;
pub const CLARITY_EPSILON: f32 = 0.25;
pub const STRUCTURE_EPSILON: f32 = 0.05;
pub const STRUCTURE_GAIN: f32 = 1.5;
pub const STRUCTURE_KNEE: f32 = 0.3;
pub const CLARITY_SHADOW_FADE: (f32, f32) = (-8.0, -5.5);
pub const CLARITY_HIGHLIGHT_FADE: (f32, f32) = (1.5, 2.5);
pub const CLIP_FADE: f32 = 0.75;
pub fn radii(width: usize, height: usize) -> (usize, usize) {
    let long = width.max(height) as f32;
    let texture = ((long * TEXTURE_RADIUS_FRACTION).round() as usize).max(MIN_TEXTURE_RADIUS);
    let clarity = ((long * CLARITY_RADIUS_FRACTION).round() as usize).max(MIN_CLARITY_RADIUS);
    (texture, clarity)
}

/// Structure's radius for a picture of this size, a fraction of the
/// long edge as the other two are.
pub fn structure_radius(width: usize, height: usize) -> usize {
    let long = width.max(height) as f32;
    ((long * STRUCTURE_RADIUS_FRACTION).round() as usize).max(MIN_STRUCTURE_RADIUS)
}

/// The step of the grid Structure's guided filter takes its
/// coefficients on, at its radius: the exact filter under
/// [`COARSE_FROM_RADIUS`], Clarity's step under
/// [`STRUCTURE_COARSE_FROM_RADIUS`], and the coarser one from it.
pub fn structure_step(structure_radius: usize) -> usize {
    if structure_radius >= STRUCTURE_COARSE_FROM_RADIUS {
        STRUCTURE_COARSE_STEP
    } else {
        clarity_step(structure_radius)
    }
}
#[inline]
pub fn structure_band(top: f32, base: f32) -> f32 {
    let x = midtone_weight(base) * (top - base);
    STRUCTURE_KNEE * (x / STRUCTURE_KNEE).clamp(-9.0, 9.0).tanh()
}
pub fn clarity_step(clarity_radius: usize) -> usize {
    if clarity_radius >= COARSE_FROM_RADIUS {
        COARSE_STEP
    } else {
        1
    }
}
/// The fade toward the clip the op puts its gain under, at a pixel
/// whose brightest channel is `brightest`: one well under the clip,
/// nothing at it. What a mask's bands are put on under at the finish.
#[inline]
pub fn clip_fade(brightest: f32, clip_level: f32) -> f32 {
    if clip_level.is_finite() {
        1.0 - smoothstep(clip_level * CLIP_FADE, clip_level, brightest)
    } else {
        1.0
    }
}
#[inline]
fn midtone_weight(stops: f32) -> f32 {
    smoothstep(CLARITY_SHADOW_FADE.0, CLARITY_SHADOW_FADE.1, stops)
        * (1.0 - smoothstep(CLARITY_HIGHLIGHT_FADE.0, CLARITY_HIGHLIGHT_FADE.1, stops))
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Grid {
    slope: Vec<f32>,
    intercept: Vec<f32>,
    step: usize,
}
impl Grid {
    fn new(
        input: &[f32],
        width: usize,
        height: usize,
        radius: usize,
        epsilon: f32,
        step: usize,
    ) -> Self {
        if step == 1 {
            let mut intercept = vec![0.; input.len()];
            let mut slope = vec![0.; input.len()];
            let mut work = vec![0.; input.len()];
            let (a, b, tmp) = (&mut intercept, &mut slope, &mut work);
            // a: the mean; b: the mean of the squares.
            a.copy_from_slice(input);
            box_mean(a, tmp, width, height, radius);
            b.par_iter_mut()
                .zip(input.par_iter())
                .for_each(|(sq, &v)| *sq = v * v);
            box_mean(b, tmp, width, height, radius);
            // b: the slope; a: the intercept.
            b.par_iter_mut()
                .zip(a.par_iter_mut())
                .for_each(|(sq, mean)| {
                    let var = (*sq - *mean * *mean).max(0.0);
                    let slope = var / (var + epsilon);
                    *sq = slope;
                    *mean -= slope * *mean;
                });
            // Each averaged over the windows, then the answer.
            box_mean(b, tmp, width, height, radius);
            box_mean(a, tmp, width, height, radius);
            return Self {
                slope,
                intercept,
                step,
            };
        }
        let (cw, ch) = (width.div_ceil(step), height.div_ceil(step));
        let r = coarse_radius(radius, step);
        // Each block's sums and its share of a full block's pixels,
        // all over a full block's count: a full block's sums are its
        // means and its share one.
        let area = (step * step) as f32;
        let mut mean = vec![0.0f32; cw * ch];
        let mut sq = vec![0.0f32; cw * ch];
        let mut share = vec![0.0f32; cw * ch];
        mean.par_chunks_mut(cw)
            .zip(sq.par_chunks_mut(cw))
            .zip(share.par_chunks_mut(cw))
            .enumerate()
            .for_each(|(by, ((mean, sq), share))| {
                let (y0, y1) = (by * step, ((by + 1) * step).min(height));
                for row in input[y0 * width..y1 * width].chunks_exact(width) {
                    for ((m, q), block) in mean.iter_mut().zip(sq.iter_mut()).zip(row.chunks(step))
                    {
                        for &v in block {
                            *m += v;
                            *q += v * v;
                        }
                    }
                }
                for (bx, ((m, q), c)) in mean.iter_mut().zip(sq.iter_mut()).zip(share).enumerate() {
                    *m /= area;
                    *q /= area;
                    *c = ((y1 - y0) * step.min(width - bx * step)) as f32 / area;
                }
            });
        // A window's pixels as a share of its blocks: what each box
        // mean over the grid is divided by to be a mean over pixels.
        let mut tmp = vec![0.0f32; cw * ch];
        let mut held = share.clone();
        box_mean(&mut held, &mut tmp, cw, ch, r);
        // The filter's first stages on the grid, as the exact one has
        // them: sq the slope, mean the intercept, each averaged.
        box_mean(&mut mean, &mut tmp, cw, ch, r);
        box_mean(&mut sq, &mut tmp, cw, ch, r);
        sq.par_iter_mut()
            .zip(mean.par_iter_mut())
            .zip(held.par_iter().zip(share.par_iter()))
            .for_each(|((sq, mean), (&held, &share))| {
                let (m, q) = (*mean / held, *sq / held);
                let var = (q - m * m).max(0.0);
                let slope = var / (var + epsilon);
                *sq = slope * share;
                *mean = (m - slope * m) * share;
            });
        box_mean(&mut sq, &mut tmp, cw, ch, r);
        box_mean(&mut mean, &mut tmp, cw, ch, r);
        sq.par_iter_mut()
            .zip(mean.par_iter_mut())
            .zip(held.par_iter())
            .for_each(|((slope, intercept), &held)| {
                *slope /= held;
                *intercept /= held;
            });
        Self {
            slope: sq,
            intercept: mean,
            step,
        }
    }

    fn evaluate(
        &self,
        input: &[f32],
        output: &mut [f32],
        whole: [usize; 2],
        origin: [usize; 2],
        width: usize,
    ) {
        let [x, y] = origin;
        let [w, h] = whole;
        let step = self.step;
        let cw = w.div_ceil(step);
        let (sq, mean) = (&self.slope, &self.intercept);
        let across = bilinear_taps(w, step);
        let down = bilinear_taps(h, step);
        let across = &across[x..x + width];
        let down = &down[y..];
        output
            .par_chunks_mut(width)
            .zip(input.par_chunks(width))
            .zip(down.par_iter())
            .for_each_init(
                || (vec![0.0f32; cw], vec![0.0f32; cw]),
                |(slope, intercept), ((out, row), &(j0, j1, t))| {
                    let lerp = |dst: &mut [f32], grid: &[f32]| {
                        let (g0, g1) =
                            (&grid[j0 * cw..(j0 + 1) * cw], &grid[j1 * cw..(j1 + 1) * cw]);
                        for ((d, &a), &b) in dst.iter_mut().zip(g0).zip(g1) {
                            *d = a + t * (b - a);
                        }
                    };
                    lerp(slope, sq);
                    lerp(intercept, mean);
                    for ((o, &v), &(i0, i1, t)) in out.iter_mut().zip(row).zip(across) {
                        let a = slope[i0] + t * (slope[i1] - slope[i0]);
                        let b = intercept[i0] + t * (intercept[i1] - intercept[i0]);
                        *o = a * v + b;
                    }
                },
            );
    }
}

/// The radius in blocks of `step` whose window, `(2r + 1) * step`
/// pixels across, is nearest the full-size window of `2 * radius + 1`:
/// 37 blocks for 150 pixels at a step of four, 300 pixels against 301.
pub fn coarse_radius(radius: usize, step: usize) -> usize {
    (((2 * radius + 1) as f32 / step as f32 - 1.0) / 2.0)
        .max(0.0)
        .round() as usize
}

/// For each of `len` pixels along an axis, the two blocks of `step`
/// whose centers it lies between and how far it is from the first to
/// the second, clamped to the first and the last block's centers. A
/// last block cut short by the edge has its center in the middle of
/// what is inside.
fn bilinear_taps(len: usize, step: usize) -> Vec<(usize, usize, f32)> {
    let blocks = len.div_ceil(step);
    let center = |b: usize| (b * step) as f32 + (step.min(len - b * step) - 1) as f32 / 2.0;
    let mut b = 0;
    (0..len)
        .map(|x| {
            let x = x as f32;
            while b + 1 < blocks && center(b + 1) <= x {
                b += 1;
            }
            if b + 1 == blocks || x <= center(b) {
                (b, b, 0.0)
            } else {
                (b, b + 1, (x - center(b)) / (center(b + 1) - center(b)))
            }
        })
        .collect()
}

/// The mean over a window of `radius` each way, in place, the window
/// cut at the picture's edge and the mean taken over what is inside:
/// two passes of running sums, so the cost is the same at any radius.
/// The row pass reads `data` and writes `tmp`, the column pass reads
/// `tmp` and writes `data`, so no third plane is needed.
fn box_mean(data: &mut [f32], tmp: &mut [f32], w: usize, h: usize, r: usize) {
    // Along the rows.
    tmp.par_chunks_mut(w)
        .zip(data.par_chunks(w))
        .for_each(|(out, row)| {
            let r = r.min(w.saturating_sub(1));
            let mut sum: f32 = row[..=r].iter().sum();
            let mut count = r + 1;
            for x in 0..w {
                out[x] = sum / count as f32;
                if x + r + 1 < w {
                    sum += row[x + r + 1];
                    count += 1;
                }
                if x >= r {
                    sum -= row[x - r];
                    count -= 1;
                }
            }
        });
    // Down the columns, in bands of rows: each band sums its first
    // window whole, then slides. A band is as tall as the window at
    // least, so the first sum costs no more than the sliding does.
    let r = r.min(h.saturating_sub(1));
    let band = (2 * r + 1).max(64).min(h);
    data.par_chunks_mut(band * w)
        .enumerate()
        .for_each(|(i, out)| {
            let y0 = i * band;
            let rows = out.len() / w;
            let row = |y: usize| &tmp[y * w..(y + 1) * w];
            let mut sum = vec![0.0f32; w];
            let top = y0.saturating_sub(r);
            let bottom = (y0 + r).min(h - 1);
            for y in top..=bottom {
                for (s, v) in sum.iter_mut().zip(row(y)) {
                    *s += v;
                }
            }
            let mut count = bottom + 1 - top;
            for (j, out_row) in out.chunks_exact_mut(w).enumerate() {
                let y = y0 + j;
                let scale = 1.0 / count as f32;
                for (o, s) in out_row.iter_mut().zip(&sum) {
                    *o = s * scale;
                }
                if j + 1 == rows {
                    break;
                }
                if y + r + 1 < h {
                    for (s, v) in sum.iter_mut().zip(row(y + r + 1)) {
                        *s += v;
                    }
                    count += 1;
                }
                if y >= r {
                    for (s, v) in sum.iter_mut().zip(row(y - r)) {
                        *s -= v;
                    }
                    count -= 1;
                }
            }
        });
}

/// Both grids refer to the same picture origin, including partial edge cells.
pub struct Guidance {
    whole: [usize; 2],
    fine: usize,
    exposure: f32,
    clarity: Grid,
    structure: Grid,
}

fn low_pass(input: &[f32], w: usize, h: usize, fine: usize, exposure: f32) -> (Vec<f32>, Vec<f32>) {
    assert!(w > 0 && h > 0 && input.len() == 4 * w * h);
    let mut log: Vec<_> = input
        .par_chunks_exact(4)
        .map(|px| {
            let y = LUMA[0] * px[0] + LUMA[1] * px[1] + LUMA[2] * px[2];
            ((y / exposure).max(FLOOR) / MID_GREY).log2()
        })
        .collect();
    let mut tmp = vec![0.; w * h];
    for _ in 0..2 {
        box_mean(&mut log, &mut tmp, w, h, fine);
    }
    (log, tmp)
}

impl Guidance {
    pub fn prepare(input: &[f32], w: usize, h: usize) -> (Self, Bases) {
        Self::prepare_at(input, w, h, w.max(h), 1.)
    }

    /// User crops keep the radii of the original develop at the same scale.
    /// `exposure` is a gain the input already has and GreyCard's would not. The
    /// clip level given to [`Bases::apply`] has to include it as well.
    pub fn prepare_at(input: &[f32], w: usize, h: usize, long: usize, exposure: f32) -> (Self, Bases) {
        let (fine, c) = radii(long, 0);
        let (mut base, mut top) = low_pass(input, w, h, fine, exposure);
        let clarity = Grid::new(&base, w, h, c, CLARITY_EPSILON, clarity_step(c));
        clarity.evaluate(&base, &mut top, [w, h], [0, 0], w);
        let r = structure_radius(long, 0);
        let structure = Grid::new(&top, w, h, r, STRUCTURE_EPSILON, structure_step(r));
        structure.evaluate(&top, &mut base, [w, h], [0, 0], w);
        (
            Self {
                whole: [w, h],
                fine,
                exposure,
                clarity,
                structure,
            },
            Bases { top, base },
        )
    }
    /// Supply twice the fine radius around the published rectangle.
    pub fn window(&self, input: &[f32], origin: [usize; 2], w: usize, h: usize) -> Bases {
        let fine = self.fine;
        let (mut base, mut top) = low_pass(input, w, h, fine, self.exposure);
        self.clarity
            .evaluate(&base, &mut top, self.whole, origin, w);
        self.structure
            .evaluate(&top, &mut base, self.whole, origin, w);
        Bases { top, base }
    }
}
pub struct Bases {
    top: Vec<f32>,
    base: Vec<f32>,
}
impl Bases {
    pub fn new(input: &[f32], w: usize, h: usize) -> Self {
        Guidance::prepare(input, w, h).1
    }
    pub fn apply(&self, pixels: &mut [f32], amount: f32, clip_level: f32) {
        self.apply_with_gain(pixels, amount, clip_level, 1.);
    }

    pub fn apply_with_gain(&self, pixels: &mut [f32], amount: f32, clip_level: f32, exposure: f32) {
        assert_eq!(pixels.len(), self.top.len() * 4);
        if amount == 0. {
            return;
        }
        let k = amount.clamp(-1., 1.) * STRUCTURE_GAIN;
        lx_par::par_bands_mut(pixels, 4, 1024, |first, part| {
            let top = &self.top[first..];
            let base = &self.base[first..];
            #[cfg(target_arch = "x86_64")]
            let done = if lx_vmath::available() {
                // SAFETY: runtime feature detection covers AVX2 and FMA.
                unsafe { wide(part, top, base, k, clip_level, exposure) }
            } else {
                0
            };
            #[cfg(not(target_arch = "x86_64"))]
            let done = 0;
            for (i, px) in part.chunks_exact_mut(4).enumerate().skip(done) {
                let clip = clip_fade(px[0].max(px[1]).max(px[2]), clip_level);
                let gain = (clip * k * structure_band(top[i], base[i])).exp2() * exposure;
                for c in &mut px[..3] {
                    *c *= gain;
                }
            }
        });
    }
}

#[test]
fn step_edge() {
    let (w, h) = (1200, 24);
    let input: Vec<_> = (0..w * h)
        .flat_map(|i| {
            [if i % w < w / 2 {
                MID_GREY / 8.
            } else {
                MID_GREY
            }; 4]
        })
        .collect();
    let bases = Bases::new(&input, w, h);
    for amount in [-1., 1.] {
        let mut out = input.clone();
        bases.apply(&mut out, amount, f32::INFINITY);
        let worst = out
            .iter()
            .zip(&input)
            .map(|(a, b)| (a / b).log2().abs())
            .fold(0., f32::max);
        eprintln!("edge {amount}: {worst} stops");
        assert!(worst < 0.09);
    }
}

#[test]
fn grid_on_odd_windows() {
    let (w, h) = (3173, 215);
    let rgba: Vec<_> = (0..w * h)
        .flat_map(|i| {
            let x = i % w;
            let y = i / w;
            let v =
                0.12 + (x as f32 / 113.).sin() * 0.05 + ((x * 151 + y * 109) % 83) as f32 / 1000.;
            [v, v * 0.8, v * 1.1, 1.]
        })
        .collect();
    let (guide, bases) = Guidance::prepare(&rgba, w, h);
    let mut out = rgba.clone();
    bases.apply(&mut out, 1., 1.);
    for [x, y] in [[0, 0], [w - 321, h - 131], [1333, 49], [9, 17]] {
        let mut local: Vec<_> = (y..y + 131)
            .flat_map(|j| rgba[4 * (j * w + x)..4 * (j * w + x + 321)].iter().copied())
            .collect();
        guide
            .window(&local, [x, y], 321, 131)
            .apply(&mut local, 1., 1.);
        let mut max = 0f32;
        for j in 4..127 {
            for i in 4..317 {
                for c in 0..4 {
                    max = max.max(
                        (local[4 * (j * 321 + i) + c] - out[4 * ((j + y) * w + i + x) + c]).abs(),
                    );
                }
            }
        }
        eprintln!("window {x},{y} peak {max}");
        assert!(max <= 1e-5);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn wide(pixels: &mut [f32], top: &[f32], base: &[f32], k: f32, clip: f32, ev: f32) -> usize {
    use lx_vmath::lanes::*;
    use std::arch::x86_64::_mm256_loadu_ps;
    #[inline(always)]
    fn fade(x: F, a: f32, b: f32) -> F {
        let t = min(f(1.), max(f(0.), (x - a) / (b - a)));
        t * t * (3. - 2. * t)
    }
    let count = pixels.len() / 32;
    assert!(top.len() >= count * 8 && base.len() >= count * 8);
    for (i, chunk) in pixels.as_chunks_mut::<32>().0.iter_mut().enumerate() {
        let rgb = load(chunk);
        // SAFETY: both regions hold count groups of eight.
        let u = F(unsafe { _mm256_loadu_ps(top.as_ptr().add(i * 8)) });
        let b = F(unsafe { _mm256_loadu_ps(base.as_ptr().add(i * 8)) });
        let weight = fade(b, -8., -5.5) * (1. - fade(b, 1.5, 2.5));
        let t = weight * (u - b) / STRUCTURE_KNEE;
        let band = STRUCTURE_KNEE * min(f(9.), max(f(-9.), t)).each(f32::tanh);
        let fade = if clip.is_finite() {
            1. - fade(fmax(fmax(rgb[0], rgb[1]), rgb[2]), clip * CLIP_FADE, clip)
        } else {
            f(1.)
        };
        let gain = (fade * k * band).each(f32::exp2) * ev;
        let [r, g, b] = each3!(c=>rgb[c]*gain);
        store([r, g, b, rgb[3]], chunk);
    }
    count * 8
}

#[test]
fn eight_match_individual_pixels() {
    let bases = Bases {
        top: vec![-7., -6., -5., 0., 1., 2., 3., -0.],
        base: vec![-7.5, -6.1, -5.2, -0.1, 1.2, 1.85, 2.8, 0.],
    };
    let mut pixels: Vec<_> = (0..8)
        .flat_map(|i| {
            [
                i as f32 * 0.125,
                -0.,
                if i == 3 { f32::NAN } else { 0.45 },
                1.,
            ]
        })
        .collect();
    let mut expected = pixels.clone();
    for (i, px) in expected.chunks_exact_mut(4).enumerate() {
        Bases {
            top: vec![bases.top[i]],
            base: vec![bases.base[i]],
        }
        .apply(px, 0.6, 1.);
    }
    bases.apply(&mut pixels, 0.6, 1.);
    for (a, b) in pixels.iter().zip(expected) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn measure_half_resolution_guidance() {
    // Same input pixels, with only the guide replaced. Doubling the cell
    // pitch places the centres of the half-size blocks on the source grid.
    let (w, h) = (4096, 256);
    let mut seed = 42u32;
    let input: Vec<_> = (0..w * h)
        .flat_map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let y = 0.22
                + 0.12 * ((i % w) as f32 / 104.).sin()
                + 0.12 * (seed as f32 / u32::MAX as f32 - 0.5);
            [y, y, y, 1.]
        })
        .collect();
    let small: Vec<_> = (0..w * h / 4)
        .flat_map(|i| {
            let n = (i / (w / 2) * 2 * w + (i % (w / 2)) * 2) * 4;
            let y = (input[n] + input[n + 4] + input[n + w * 4] + input[n + w * 4 + 4]) * 0.25;
            [y, y, y, 1.]
        })
        .collect();
    let (mut reduced, _) = Guidance::prepare(&small, w / 2, h / 2);
    reduced.whole = [w, h];
    reduced.fine = radii(w, h).0;
    reduced.clarity.step *= 2;
    reduced.structure.step *= 2;
    let mut a = input.clone();
    let mut b = input.clone();
    Bases::new(&input, w, h).apply(&mut a, 1., 1.);
    reduced.window(&input, [0, 0], w, h).apply(&mut b, 1., 1.);
    let peak = a
        .iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0., f32::max);
    eprintln!("half-size guidance on full source: max {peak}");
    assert!(peak.is_finite());
}
