// SPDX-License-Identifier: GPL-3.0-or-later
//! Scene-linear residual correction, darktable cacorrectrgb.c (2021–2024
//! darktable developers). Strength changes only the final artifact protection.
use lx_par::par_bands_mut;
type Pixel = [f32; 4];
const MIN: f32 = 1e-6;

#[derive(Clone, Copy, Debug)]
pub enum Mode {
    Standard,
    Darken,
    Brighten,
}

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub guide: usize,
    pub mode: Mode,
    pub radius: f32,
    pub refine: bool,
}
impl Default for Params {
    fn default() -> Self {
        Self {
            guide: 1,
            mode: Mode::Standard,
            radius: 5.,
            refine: false,
        }
    }
}

fn lines(data: &mut [Pixel], width: usize, f: impl Fn(usize, &mut [Pixel]) + Sync + Send) {
    par_bands_mut(data, width, 1, |start, band| {
        for (j, row) in band.chunks_exact_mut(width).enumerate() {
            f(start + j, row);
        }
    });
}

// common/gaussian.c order zero. The paired feedback association follows
// the shipped four-channel lowering documented in lx-op-colorequal/gauss.rs.
fn blur(data: &mut [Pixel], tmp: &mut Vec<Pixel>, w: usize, sigma: f32, positive: bool) {
    let h = data.len() / w;
    tmp.resize(data.len(), [0.; 4]);
    let alpha = 1.695 / sigma;
    let e = (-alpha).exp();
    let e2 = (-2. * alpha).exp();
    let (b1, b2) = (-2. * e, e2);
    let k = (1. - e) * (1. - e) / (-((-2. * alpha) * e) - e2 + 1.);
    let [a0, a1, a2, a3] = [k, k * ((alpha - 1.) * e), k * ((alpha + 1.) * e), -k * e2];
    let cp = (a0 + a1) / (b1 + (1. + b2));
    let cn = (a2 + a3) / (b1 + (1. + b2));
    let pass = |input: &[Pixel], out: &mut [Pixel], stride: usize| {
        let line = input.len() / stride;
        lines(out, line, |j, row| {
            let read = |i: usize| {
                let mut p = input[i * stride + j];
                if positive {
                    p = p.map(|v| v.max(0.));
                } else {
                    p[3] = p[3].max(0.);
                }
                p
            };
            let mut xp = read(0);
            let mut yp = xp.map(|x| x * cp);
            let mut yb = yp;
            for (i, p) in row.iter_mut().enumerate() {
                let x = read(i);
                for c in 0..4 {
                    p[c] = (a0 * x[c] - b1 * yp[c]) + (a1 * xp[c] - b2 * yb[c]);
                }
                xp = x;
                yb = yp;
                yp = *p;
            }
            let mut xn = read(line - 1);
            let mut xa = xn;
            let mut yn = xn.map(|x| x * cn);
            let mut ya = yn;
            for (i, p) in row.iter_mut().enumerate().rev() {
                let mut y = [0.; 4];
                for c in 0..4 {
                    y[c] = (a2 * xn[c] - b1 * yn[c]) + (a3 * xa[c] - b2 * ya[c]);
                    p[c] += y[c];
                }
                xa = xn;
                xn = read(i);
                ya = yn;
                yn = y;
            }
        });
    };
    pass(data, tmp, w);
    pass(tmp, data, h);
}

fn axis(i: usize, n: usize, m: usize) -> (usize, usize, f32, f32) {
    // GCC moves the reciprocal and input extent outside the loop and
    // associates the second weight as (x+1)-next (fast_guided_filter.h).
    let x = i as f32 * (n as f32 * (1. / m as f32));
    let a = (x as usize).min(n - 1);
    let b = (a + 1).min(n - 1);
    (a, b, b as f32 - x, x + 1. - b as f32)
}

// Build the bilinear weights in whole-image coordinates. Only the two
// indices become relative to the local allocation. At an artificial edge
// the caller supplies a halo for both recursive filters.
struct Grid {
    size: usize,
    start: usize,
    length: usize,
    reduced: usize,
    first: usize,
    count: usize,
}
impl Grid {
    fn new(size: usize, start: usize, length: usize, factor: f32) -> Self {
        assert!(start + length <= size && length > 0);
        let reduced = ((size as f32 / factor) as usize).max(1);
        let first = start * reduced / size;
        let end = ((start + length) * reduced).div_ceil(size);
        Self {
            size,
            start,
            length,
            reduced,
            first,
            count: end - first,
        }
    }
    fn down(&self, i: usize) -> (usize, usize, f32, f32) {
        let (a, b, u, v) = axis(i + self.first, self.size, self.reduced);
        let local = |x: usize| x.saturating_sub(self.start).min(self.length - 1);
        (local(a), local(b), u, v)
    }
    fn up(&self, i: usize) -> (usize, usize, f32, f32) {
        let (a, b, u, v) = axis(i + self.start, self.reduced, self.size);
        let local = |x: usize| x.saturating_sub(self.first).min(self.count - 1);
        (local(a), local(b), u, v)
    }
}

fn sample(
    data: &[Pixel],
    w: usize,
    x: (usize, usize, f32, f32),
    y: (usize, usize, f32, f32),
) -> Pixel {
    let (l, r, a, b) = x;
    let (t, d, u, v) = y;
    std::array::from_fn(|c| {
        v * (data[d * w + l][c] * a + data[d * w + r][c] * b)
            + u * (data[t * w + l][c] * a + data[t * w + r][c] * b)
    })
}

fn log(x: f32) -> f32 {
    x.max(MIN).log2()
}

fn refine_weight(p: Pixel, high: Pixel, low: Pixel, g: usize) -> f32 {
    let (pg, hg, lg) = (log(p[g]), log(high[g]), log(low[g]));
    let mut weight = 1.;
    for c in [(g + 1) % 3, (g + 2) % 3] {
        let (pc, hc, lc) = (log(p[c]), log(high[c]), log(low[c]));
        let (good, bad) = if (pg - lg).abs() < (pg - hg).abs() {
            (pg - lg - pc + lc, (pg - pc) - (lg - hc))
        } else {
            (pg - hg - pc + hc, (pg - pc) - (hg - lc))
        };
        weight *= (0.2 + 1. / good.abs().max(0.1)) / (0.2 + 1. / bad.abs().max(0.1));
    }
    weight
}

fn normalize(p: &mut Pixel, avg: Pixel, g: usize) {
    let w = p[3].max(0.01);
    p[g] /= w;
    for c in [(g + 1) % 3, (g + 2) % 3] {
        p[c] = (p[c] / w).exp2() * p[g];
    }
    if w < 0.05 {
        let t = (w - 0.01) / (0.05 - 0.01);
        for c in 0..3 {
            p[c] = t * p[c] + (1. - t) * avg[c];
        }
    }
}

/// A prepared frame is valid for one immutable input, dimensions, scale
/// and parameter set. Keep this around for a strength drag.
#[derive(Default)]
pub struct Prepared {
    corrected: Vec<Pixel>,
    comparison: Vec<Pixel>,
    temp: Vec<Pixel>,
    reduced: [Vec<Pixel>; 4],
    guide: usize,
}

impl Prepared {
    pub fn prepare(&mut self, input: &[Pixel], width: usize, scale: f32, params: Params) {
        self.prepare_region(
            input,
            width,
            scale,
            params,
            [0, 0, width, input.len() / width],
        );
    }

    /// Region is [left, top, whole width, whole height] in pixels of this scale.
    pub fn prepare_region(
        &mut self,
        input: &[Pixel],
        width: usize,
        scale: f32,
        params: Params,
        [left, top, full_w, full_h]: [usize; 4],
    ) {
        assert!(width > 0 && !input.is_empty() && input.len() % width == 0 && params.guide < 3);
        let height = input.len() / width;
        let g = params.guide;
        self.guide = g;
        let channels = [(g + 1) % 3, (g + 2) % 3];
        let scale = scale.min(1.);
        let sigma = (params.radius * scale).max(1.);
        let sigma2 = (params.radius * params.radius * scale).max(1.);
        let factor = sigma.min(3.);
        let gx = Grid::new(full_w, left, width, factor);
        let gy = Grid::new(full_h, top, height, factor);
        let (w, h) = (gx.count, gy.count);
        for plane in &mut self.reduced {
            plane.resize(w * h, [0.; 4]);
        }
        let [small, high, low, avg] = &mut self.reduced;
        lines(small, w, |j, row| {
            let y = gy.down(j);
            for (i, p) in row.iter_mut().enumerate() {
                *p = sample(input, width, gx.down(i), y);
            }
        });
        for second in [false, true] {
            if second && !params.refine {
                break;
            }
            let s = if params.refine && !second {
                sigma2 / factor
            } else {
                sigma / factor
            };
            lx_par::zip_chunks_mut(small, avg, 1024, |src, dst| dst.copy_from_slice(src));
            blur(avg, &mut self.temp, w, s, false);
            lx_par::zip_chunks2_mut(small, high, low, 1024, |src, hi, lo| {
                let start = (src.as_ptr() as usize - small.as_ptr() as usize)
                    / std::mem::size_of::<Pixel>();
                for (i, p) in src.iter().enumerate() {
                    let pg = p[g].max(MIN);
                    let average = avg[start + i][g];
                    let mut weight = if second {
                        refine_weight(*p, hi[i], lo[i], g)
                    } else {
                        1.
                    };
                    let diffs = channels.map(|c| {
                        if second {
                            log(p[c]) - log(pg)
                        } else {
                            (p[c].max(MIN) / pg).log2()
                        }
                    });
                    let distance = diffs[0].abs().max(diffs[1].abs());
                    if distance > 2. {
                        weight *= 2. / distance;
                    }
                    let mut v = [0.; 4];
                    for (c, d) in channels.into_iter().zip(diffs) {
                        v[c] = d * weight;
                    }
                    v[g] = if second { p[g].max(0.) } else { pg } * weight;
                    v[3] = weight;
                    let upper = if second {
                        log(pg) > log(average)
                    } else {
                        pg >= average
                    };
                    hi[i] = if upper { v } else { [0.; 4] };
                    lo[i] = if (second && !upper) || (!second && pg <= average) {
                        v
                    } else {
                        [0.; 4]
                    };
                }
            });
            for plane in [&mut *high, &mut *low] {
                blur(plane, &mut self.temp, w, s, false);
                lx_par::zip_chunks_mut(&avg, plane, 1024, |a, p| {
                    for (v, &mean) in p.iter_mut().zip(a) {
                        normalize(v, mean, g);
                    }
                });
            }
        }
        self.corrected.resize(input.len(), [0.; 4]);
        lines(&mut self.corrected, width, |j, row| {
            let y = gy.up(j);
            for (i, out) in row.iter_mut().enumerate() {
                let x = gx.up(i);
                let hi = sample(&high, w, x, y);
                let lo = sample(&low, w, x, y);
                let p = input[j * width + i];
                let (hg, lg) = (hi[g].max(MIN), lo[g].max(MIN));
                let pg = p[g].max(0.);
                let dist = log(hg) - log(lg);
                let mut wl = (log(hg) - log(pg.max(lg).min(hg))).abs() / dist.max(MIN);
                if dist < 0.25 {
                    let a = dist / 0.25;
                    wl = wl * a + 0.5 * (1. - a);
                }
                let wh = (1. - wl).max(0.);
                out[g] = pg;
                out[3] = p[3];
                for c in channels {
                    let adjusted = pg * ((lo[c] / lg).powf(wl) * (hi[c] / hg).powf(wh));
                    out[c] = match params.mode {
                        Mode::Standard => adjusted,
                        Mode::Darken => adjusted.min(p[c].max(0.)),
                        Mode::Brighten => adjusted.max(p[c].max(0.)),
                    };
                }
            }
        });
        // Do not pin four more full-sized planes on a large or radius-one
        // export. These are scratch only, never read by the amount pass.
        if w * h > 2_000_000 {
            self.reduced = Default::default();
        }
        self.comparison.resize(input.len(), [0.; 4]);
        let [a, b] = channels;
        lines(&mut self.comparison, width, |j, row| {
            for (i, p) in row.iter_mut().enumerate() {
                let k = j * width + i;
                let q = self.corrected[k];
                *p = [input[k][a], q[a], input[k][b], q[b]];
            }
        });
        blur(&mut self.comparison, &mut self.temp, width, sigma, true);
        // These log distances are invariant throughout an amount drag.
        // Keep both factors separate to preserve the plugin's rounding.
        par_bands_mut(&mut self.comparison, 1, 1024, |_, band| {
            for p in band {
                for c in [0, 2] {
                    p[c] = -(log(p[c + 1]) - log(p[c])).abs().max(0.01);
                }
            }
        });
    }

    pub fn render(&self, input: &[Pixel], output: &mut [Pixel], strength: f32) {
        assert_eq!(input.len(), self.corrected.len());
        assert_eq!(output.len(), input.len());
        self.render_range(input, output, strength, 0);
    }

    /// Only one rectangle, `[left, top, width, height]` inside the prepared frame.
    pub fn render_rect(
        &self,
        input: &[Pixel],
        width: usize,
        [x, y, w, h]: [usize; 4],
        output: &mut [Pixel],
        strength: f32,
    ) {
        assert!(input.len() == self.corrected.len() && output.len() == w * h);
        assert!(x + w <= width && (y + h) * width <= input.len());
        lines(output, w, |j, row| {
            self.span(input, row, strength, (y + j) * width + x);
        });
    }

    /// Prepare overlapping full-width bands. Only the interior reaches output.
    /// Both bilinear grids use absolute coordinates, including the last band.
    pub fn render_bands(
        &mut self,
        input: &[Pixel],
        output: &mut [Pixel],
        width: usize,
        params: Params,
        strength: f32,
        halo: usize,
    ) {
        assert_eq!(input.len(), output.len());
        let height = input.len() / width;
        assert_eq!(width * height, input.len());
        let rows = 768;
        for (index, dst) in output.chunks_mut(rows * width).enumerate() {
            let y = index * rows;
            let first = y.saturating_sub(halo) / 3 * 3;
            let end = (y + rows + halo).min(height);
            let region = &input[first * width..end * width];
            self.prepare_region(region, width, 1., params, [0, first, width, height]);
            self.render_range(region, dst, strength, (y - first) * width);
        }
    }

    fn render_range(&self, input: &[Pixel], output: &mut [Pixel], strength: f32, offset: usize) {
        par_bands_mut(output, 1, 1024, |start, band| {
            self.span(input, band, strength, start + offset);
        });
    }

    fn span(&self, input: &[Pixel], band: &mut [Pixel], strength: f32, start: usize) {
        let safety = 20f32.powf(1. - strength);
        let g = self.guide;
            #[cfg(not(target_arch = "x86_64"))]
            let done = 0;
            #[cfg(target_arch = "x86_64")]
            let mut done = 0;
            #[cfg(target_arch = "x86_64")]
            if lx_vmath::available() {
                // SAFETY: runtime feature check, all slices cover the same band.
                done = unsafe {
                    finish8(
                        &input[start..],
                        &self.corrected[start..],
                        &self.comparison[start..],
                        band,
                        safety,
                        g,
                    )
                };
            }
            for (j, p) in band.iter_mut().enumerate().skip(done) {
                let i = j + start;
                let b = self.comparison[i];
                let w = (b[0] * safety).exp() * (b[2] * safety).exp();
                *p = self.corrected[i];
                for c in [(g + 1) % 3, (g + 2) % 3] {
                    p[c] = (1. - w).max(0.) * input[i][c].max(0.) + w * p[c].max(0.);
                }
            }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn finish8(
    input: &[Pixel],
    corrected: &[Pixel],
    comparison: &[Pixel],
    output: &mut [Pixel],
    safety: f32,
    guide: usize,
) -> usize {
    use lx_vmath::lanes::{f, fmax, load, store};
    let mut i = 0;
    while i + 8 <= output.len() {
        let src = load(input[i..i + 8].as_flattened().try_into().unwrap());
        let mut dst = load(corrected[i..i + 8].as_flattened().try_into().unwrap());
        let b = load(comparison[i..i + 8].as_flattened().try_into().unwrap());
        let w = (b[0] * safety).exp() * (b[2] * safety).exp();
        let base = fmax(1. - w, f(0.));
        macro_rules! blend {
            ($c:literal) => {
                if guide != $c {
                    dst[$c] = base * fmax(src[$c], f(0.)) + w * fmax(dst[$c], f(0.));
                }
            };
        }
        blend!(0);
        blend!(1);
        blend!(2);
        store(dst, output[i..i + 8].as_flattened_mut().try_into().unwrap());
        i += 8;
    }
    i
}

#[cfg(all(test, target_arch = "x86_64"))]
#[test]
fn strength_lanes_match_scalar() {
    if !lx_vmath::available() {
        return;
    }
    let mut src = [[0.3, 0.2, 0.9, 1.]; 8];
    src[0][0] = -0.;
    src[1][1] = f32::NAN;
    let mut dst = [[0.1, 0.4, 1.2, 0.]; 8];
    dst[2][2] = -0.;
    dst[3][0] = f32::NAN;
    let distances: [Pixel; 8] = std::array::from_fn(|i| [-0.01 - i as f32, 0., -0.05, 0.]);
    for guide in 0..3 {
        let mut out = [[0.; 4]; 8];
        unsafe {
            finish8(&src, &dst, &distances, &mut out, 4.5, guide);
        }
        for i in 0..8 {
            let w = (distances[i][0] * 4.5).exp() * (distances[i][2] * 4.5).exp();
            for c in 0..4 {
                let v = if c == 3 || c == guide {
                    dst[i][c]
                } else {
                    (1. - w).max(0.) * src[i][c].max(0.) + w * dst[i][c].max(0.)
                };
                assert_eq!(out[i][c].to_bits(), v.to_bits());
            }
        }
    }
}
