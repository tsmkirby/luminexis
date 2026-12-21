//! The noise model, and how it is estimated from the frame itself.
//!
//! A sensor's noise at a level `x` (levels normalized, before white
//! balance) has variance `a * x + b`: the `a` term is photon shot noise,
//! amplified by the ISO gain; the `b` term is read noise. darktable ships a
//! database of `a` and `b` per camera and ISO, measured from test shots.
//! greycard does not have that database yet, and there is no ISO on
//! the incoming mosaic, so the model is measured from the frame:
//! this estimator is ours, not a port.
//!
//! The frame is cut into 16x16 blocks. In each block, per filter color,
//! the residual of every sample against the mean of its four same-color
//! neighbors two pixels away is squared and averaged: for white noise
//! that is 1.25 times the variance, and texture only adds to it. On
//! X-Trans, whose sites of a color sit at no one offset, the residual is
//! against every same-color site in the 5x5, weighted to be exact on a
//! plane ([`crate::sites::planar_weights`]), and each squared residual
//! is divided by its own `1 + sum w^2`: 1.2 at a red or blue site (five
//! neighbors), 1.06 to 1.08 at a green one (twelve to sixteen). Blocks
//! are binned by mean level, evenly in the square root of the level so
//! the shadows get as many bins as the highlights, and in each bin the
//! quietest quarter of the blocks is taken as the noise-only population,
//! corrected for the bias that picking the quietest quarter introduces.
//! A weighted straight line through the bins is the model. Clipped blocks
//! are left out.
//!
//! What this cannot tell apart is fine, uniform texture at the noise's
//! scale, foliage at a distance say, from noise; a textured frame with no
//! flat area at some level overstates the noise there. Where the bins
//! climb with level as texture does, the line is held under the quiet
//! ones ([`under_quiet_bins`]), which takes back most of that, not all.
//! The database, when it comes, replaces the estimate rather than the
//! interface.

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::raw::CfaPattern;
use crate::sites::{Phases, Tap, linear, of_color, planar_weights};

pub use crate::raw::is_bayer;

/// Variance as a straight line in level, per RGB channel.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NoiseModel {
    /// Shot noise: variance per unit of level.
    pub a: [f32; 3],
    /// Read noise: variance at zero level.
    pub b: [f32; 3],
}

impl NoiseModel {
    /// The variance of channel `c` at `level`.
    pub fn variance(&self, c: usize, level: f32) -> f32 {
        (self.a[c] * level + self.b[c]).max(0.0)
    }

    /// The standard deviation of channel `c` at `level`.
    pub fn sigma(&self, c: usize, level: f32) -> f32 {
        self.variance(c, level).sqrt()
    }

    /// The model of the same data after each channel is multiplied by a
    /// gain: a level `y = g x` has variance `g^2 (a x + b) = g a y + g^2 b`.
    pub fn after_gains(&self, gains: [f32; 3]) -> NoiseModel {
        let mut out = *self;
        for (c, g) in gains.into_iter().enumerate() {
            out.a[c] = g * self.a[c];
            out.b[c] = g * g * self.b[c];
        }
        out
    }

    /// True when no channel has measurable noise.
    pub fn is_silent(&self) -> bool {
        (0..3).all(|c| self.sigma(c, MID_GREY) < SILENT_SIGMA)
    }
}

/// The level the estimate is summarized at.
pub const MID_GREY: f32 = 0.18;
/// Below this standard deviation at mid grey a channel counts as clean.
pub const SILENT_SIGMA: f32 = 1e-5;

/// An estimated model and how much evidence it rests on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseEstimate {
    pub model: NoiseModel,
    /// Unclipped blocks that went into each channel's line.
    pub blocks: [usize; 3],
    /// Level bins with enough blocks to vote, per channel.
    pub bins: [usize; 3],
}

impl NoiseEstimate {
    /// One model for all three channels: each channel's line weighted
    /// by the blocks it rests on. A monochrome plane measured as a
    /// mosaic measures one noise three times.
    pub fn pooled(&self) -> NoiseEstimate {
        let total: usize = self.blocks.iter().sum();
        if total == 0 {
            return *self;
        }
        let mean =
            |v: [f32; 3]| (0..3).map(|c| v[c] * self.blocks[c] as f32).sum::<f32>() / total as f32;
        NoiseEstimate {
            model: NoiseModel {
                a: [mean(self.model.a); 3],
                b: [mean(self.model.b); 3],
            },
            blocks: [total; 3],
            bins: [self.bins.iter().copied().max().unwrap_or(0); 3],
        }
    }
}

const BLOCK: usize = 16;
/// Per channel, per level bin: each block's (mean level, noise variance,
/// samples).
type Bins = [Vec<Vec<(f32, f32, usize)>>; 3];
const BINS: usize = 32;
/// Blocks a bin needs before its quietest quarter means anything.
const MIN_BLOCKS_PER_BIN: usize = 8;
/// Same-color samples a block needs to be counted.
const MIN_SAMPLES: usize = 32;
/// A sample at or above this is clipped; its block is left out.
const CLIP: f32 = 0.98;
/// The residual against four neighbors has 1 + 4/16 of the variance.
const RESIDUAL_GAIN: f32 = 1.25;

/// Whether [`estimate_noise`] reads this pattern: 2x2 Bayer or X-Trans.
pub fn measures(pattern: &CfaPattern) -> bool {
    is_bayer(pattern) || pattern.is_xtrans()
}

/// Estimate the noise model of a Bayer or an X-Trans mosaic. `samples`
/// are levels normalized to 0..1, before white balance. A frame with no
/// unclipped blocks gives a silent model, not an error. A channel whose
/// levels show no shot noise takes the others' ([`share_shot_noise`]).
pub fn estimate_noise(
    samples: &[f32],
    width: usize,
    height: usize,
    pattern: &CfaPattern,
) -> Result<NoiseEstimate> {
    fit_mosaic(samples, width, height, pattern).map(|(fit, levels)| share_shot_noise(fit, levels))
}

/// The least fraction of the sensor's slope a channel's may read
/// ([`share_shot_noise`]): a slope of half another's is still a star
/// stabilized within sqrt(2) of it, since the transform runs as
/// `2 sqrt(x / a)`.
const SHOT_FLOOR: f32 = 0.5;

/// A channel whose fit found no shot noise, or under [`SHOT_FLOOR`] of
/// the other two's (their mean, weighted by blocks: its levels sat too
/// close together, or too near black, to show a slope, as a night
/// sky's blue does), is raised to that floor of the block-weighted
/// mean slope of the channels above it. Before white balance every
/// photosite has the one conversion gain, so the slope is the
/// sensor's, not the color's. The raise is continuous: a channel just
/// under the floor is raised by a sliver, and one at or above it keeps
/// its line to the bit. Two channels under it leave the third alone to
/// say the slope; a model with no slope anywhere (a clean frame) is
/// left as it is. A channel with no bins at all takes the whole mean
/// slope and the read noise of those above.
///
/// Its read noise gives back what the raise adds at its own mean level,
/// `levels[c]`, so its variance there stays what its blocks measured,
/// but never below zero: where the blocks measured less than the raised
/// slope alone gives there, the channel reads noisier than it was
/// measured, which near black costs a little more smoothing and
/// nothing else. (The level is every bin's, weighted by blocks, not
/// only those the line kept: the line's kept bins are not handed out.)
///
/// Left near zero, the variance-stabilizing transform is linear for
/// that channel and a bright point in it stabilizes ten times past any
/// other: a star, to the learned denoiser, is then far outside anything
/// it was trained on.
fn share_shot_noise(mut estimate: NoiseEstimate, levels: [f32; 3]) -> NoiseEstimate {
    let weight = |c: usize| estimate.blocks[c].max(1) as f64;
    let a = estimate.model.a;
    let others = |c: usize| {
        let (o1, o2) = ((c + 1) % 3, (c + 2) % 3);
        ((a[o1] as f64 * weight(o1) + a[o2] as f64 * weight(o2)) / (weight(o1) + weight(o2))) as f32
    };
    let weak: Vec<bool> = (0..3).map(|c| a[c] < SHOT_FLOOR * others(c)).collect();
    if !weak.contains(&true) || !weak.contains(&false) {
        return estimate;
    }
    // The mean of the channels above the floor: with both others above
    // it, that is `others(c)`, so a channel crossing the floor moves
    // its slope by nothing.
    let sound: Vec<usize> = (0..3).filter(|&c| !weak[c]).collect();
    let total: f64 = sound.iter().map(|&c| weight(c)).sum();
    let mean =
        |v: [f32; 3]| (sound.iter().map(|&c| v[c] as f64 * weight(c)).sum::<f64>() / total) as f32;
    let (shared_a, shared_b) = (mean(a), mean(estimate.model.b));
    for c in (0..3).filter(|&c| weak[c]) {
        if estimate.bins[c] == 0 {
            estimate.model.a[c] = shared_a;
            estimate.model.b[c] = shared_b;
            continue;
        }
        let raised = a[c].max(SHOT_FLOOR * shared_a);
        estimate.model.b[c] = (estimate.model.b[c] - (raised - a[c]) * levels[c]).max(0.0);
        estimate.model.a[c] = raised;
    }
    estimate
}

/// [`estimate_noise`]'s fit, each channel's line as its bins drew it,
/// and each channel's mean level there ([`fit_bins_at`]).
fn fit_mosaic(
    samples: &[f32],
    width: usize,
    height: usize,
    pattern: &CfaPattern,
) -> Result<(NoiseEstimate, [f32; 3])> {
    if !measures(pattern) {
        return Err(Error::Unsupported(format!(
            "noise estimation needs a 2x2 Bayer or an X-Trans pattern, got {pattern}"
        )));
    }
    if width < BLOCK + 4 || height < BLOCK + 4 {
        let silent = NoiseEstimate {
            model: NoiseModel::default(),
            blocks: [0; 3],
            bins: [0; 3],
        };
        return Ok((silent, [0.0; 3]));
    }
    let at = |i: usize| samples[i];
    let rows = if is_bayer(pattern) {
        block_rows(samples, width, height, pattern, |i, v| {
            let neighbors = (at(i - 2) + at(i + 2) + at(i - 2 * width) + at(i + 2 * width)) * 0.25;
            let r = v - neighbors;
            r * r
        })
    } else {
        // Each site's taps, and the factor that puts its squared
        // residual on the scale the blocks divide by.
        let table = Phases::build(pattern, |y, x| {
            let color = pattern.color_at(y, x).rgb_index().expect("X-Trans is RGB");
            let offsets = of_color(pattern, y, x, color, 2);
            let weights = planar_weights(&offsets).expect("X-Trans sites span a plane");
            let gain = 1.0 + weights.iter().map(|w| w * w).sum::<f32>();
            let taps: Vec<Tap> = offsets
                .iter()
                .zip(weights)
                .map(|(&(dy, dx), w)| (dy, dx, w))
                .collect();
            (linear(&taps, width), RESIDUAL_GAIN / gain)
        });
        block_rows(samples, width, height, pattern, |i, v| {
            let (taps, scale) = table.at(i / width, i % width);
            let neighbors: f32 = taps
                .iter()
                .map(|&(o, w)| w * at((i as isize + o) as usize))
                .sum();
            let r = v - neighbors;
            r * r * scale
        })
    };
    Ok(fit_bins_at(rows))
}

const QUIET_FLOOR: f32 = 16.0;

/// Per row of blocks, each channel's bins and its count of blocks.
type BlockRows = Vec<(Bins, [usize; 3])>;

/// Per channel, per bin: (mean level, noise variance estimate) per
/// block. Block rows in parallel, each with its own bins.
/// `residual(i, v)` is the squared residual of the sample `v` at index
/// `i` against its same-color neighbors, on the scale where white noise
/// reads [`RESIDUAL_GAIN`] times its variance; it reads up to two sites
/// out either way.
fn block_rows(
    samples: &[f32],
    width: usize,
    height: usize,
    pattern: &CfaPattern,
    residual: impl Fn(usize, f32) -> f32 + Sync,
) -> BlockRows {
    let block_rows: Vec<usize> = (2..height - 2 - BLOCK + 1).step_by(BLOCK).collect();
    block_rows
        .par_iter()
        .map(|&by| {
            let mut bins: Bins = std::array::from_fn(|_| vec![Vec::new(); BINS]);
            let mut blocks = [0usize; 3];
            for bx in (2..width - 2 - BLOCK + 1).step_by(BLOCK) {
                let mut sum = [0.0f64; 3];
                let mut sq = [0.0f64; 3];
                let mut n = [0usize; 3];
                let mut clipped = false;
                'block: for y in by..by + BLOCK {
                    for x in bx..bx + BLOCK {
                        let i = y * width + x;
                        let v = samples[i];
                        if v >= CLIP {
                            clipped = true;
                            break 'block;
                        }
                        let c = pattern
                            .color_at(y, x)
                            .rgb_index()
                            .expect("measured patterns are RGB");
                        sum[c] += v as f64;
                        sq[c] += residual(i, v) as f64;
                        n[c] += 1;
                    }
                }
                if clipped {
                    continue;
                }
                for c in 0..3 {
                    if n[c] < MIN_SAMPLES {
                        continue;
                    }
                    let mean = (sum[c] / n[c] as f64) as f32;
                    let var = (sq[c] / n[c] as f64) as f32 / RESIDUAL_GAIN;
                    let bin = ((mean.max(0.0).sqrt() * BINS as f32) as usize).min(BINS - 1);
                    bins[c][bin].push((mean, var, n[c]));
                    blocks[c] += 1;
                }
            }
            (bins, blocks)
        })
        .collect()
}

/// A bin whose quiet variance is past this many times the line is
/// texture, not grain, and is left out of a weighted fit.
const TEXTURE_BIN: f64 = 3.0;
/// A weighted fit's first weights treat no bin as quieter
/// than the bins' median over this.
const START_FLOOR: f64 = 16.0;

fn fit_bins_at(rows: BlockRows) -> (NoiseEstimate, [f32; 3]) {
    let mut levels = [0f32; 3];
    let mut model = NoiseModel::default();
    let mut blocks = [0usize; 3];
    let mut bins_used = [0usize; 3];
    let mut bins: Bins = std::array::from_fn(|_| vec![Vec::new(); BINS]);
    for (row_bins, row_blocks) in rows {
        for c in 0..3 {
            blocks[c] += row_blocks[c];
            for (bin, more) in bins[c].iter_mut().zip(row_bins[c].iter()) {
                bin.extend_from_slice(more);
            }
        }
    }

    for c in 0..3 {
        // Per bin: its quiet blocks' mean level and variance, and how
        // many blocks it holds.
        let mut points = Vec::new();
        for bin in bins[c].iter_mut() {
            if bin.len() < MIN_BLOCKS_PER_BIN {
                continue;
            }
            bin.sort_by(|a, b| a.1.total_cmp(&b.1));
            let quiet = &bin[..(bin.len() / 4).max(2)];
            let count = quiet.len() as f64;
            let mean = quiet.iter().map(|q| q.0 as f64).sum::<f64>() / count;
            let var = quiet.iter().map(|q| q.1 as f64).sum::<f64>() / count;
            let n = quiet.iter().map(|q| q.2).sum::<usize>() as f64 / count;
            // The quietest quarter of unbiased variance estimates with
            // relative spread sqrt(2/n) averages 1 - 1.271 sqrt(2/n) of
            // the truth (the mean of a normal's lowest quartile).
            let bias = 1.0 - 1.271 * (2.0 / n).sqrt();
            points.push((mean, var / bias.max(0.5), bin.len() as f64));
        }
        bins_used[c] = points.len();
        if points.is_empty() {
            continue;
        }
        let weight: f64 = points.iter().map(|p| p.2).sum();
        levels[c] = (points.iter().map(|p| p.0 * p.2).sum::<f64>() / weight) as f32;
        let (a, b) = mosaic_line(&points);
        model.a[c] = a as f32;
        model.b[c] = b as f32;
    }

    (
        NoiseEstimate {
            model,
            blocks,
            bins: bins_used,
        },
        levels,
    )
}

/// Least squares of variance on level through `points`, each (level,
/// variance, weight), held to a slope and a foot of 0 or more.
fn weighted_line(points: &[(f64, f64, f64)]) -> (f64, f64) {
    let (mut sw, mut swx, mut swy, mut swxx, mut swxy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for &(x, y, w) in points {
        sw += w;
        swx += w * x;
        swy += w * y;
        swxx += w * x * x;
        swxy += w * x * y;
    }
    if sw <= 0.0 {
        return (0.0, 0.0);
    }
    let det = sw * swxx - swx * swx;
    let (mut a, mut b) = if points.len() >= 2 && det.abs() > 1e-18 {
        (
            (sw * swxy - swx * swy) / det,
            (swxx * swy - swx * swxy) / det,
        )
    } else {
        (0.0, swy / sw)
    };
    if a < 0.0 {
        a = 0.0;
        b = swy / sw;
    }
    if b < 0.0 {
        b = 0.0;
        a = if swxx > 0.0 { swxy / swxx } else { 0.0 };
    }
    (a, b)
}

/// weighted's line through `points`: [`line_by`] at the
/// second power, the variance squared.
fn mosaic_line(points: &[(f64, f64, f64)]) -> (f64, f64) {
    let (mut a, mut b) = line_by(points, 1);
    let mut kept = points.to_vec();
    for _ in 0..3 {
        let clear: Vec<_> = points
            .iter()
            .copied()
            .filter(|&(x, _, _)| x * x >= a * x + b)
            .collect();
        if clear.len() < 2 || clear == kept {
            break;
        }
        (a, b) = line_by(&clear, 1);
        kept = clear;
    }
    under_quiet_bins(points, a, b)
}

/// A bin whose level is this many of the line's sigmas clear of black
/// can bound the line ([`under_quiet_bins`]): its noise is not cut
/// short by the clamp at zero.
const BOUND_CLEAR: f64 = 3.0;
/// The blocks a bin needs to bound the line: a quarter of them, its
/// quiet ones, read its variance to a few percent.
const BOUND_BLOCKS: f64 = 32.0;
/// How far over a bounding bin's quiet variance the line may pass:
/// the scatter of that variance and of its bias correction.
const BOUND_SLACK: f64 = 0.10;
/// How far variance over level may climb across the upper half of the
/// bins, relative to its mean there, before those bins are taken for
/// texture ([`climb`]).
const TEXTURE_CLIMB: f64 = 0.3;
/// The least share of the free line's slope a held line keeps where
/// one under the bounds can: shot noise is never none, and texture was
/// seen raising a frame's slope 5.3 times at most, so a line held
/// under an eighth of it is the bounding bins' own fault (a flat run
/// of read-noise shadows).
const BOUND_SLOPE_FLOOR: f64 = 0.125;

/// `(a, b)`, the line through `points` (each level, variance, blocks,
/// in order of level), held under its quiet bins when its bins climb
/// as texture does.
///
/// Noise over level, `a + b / x`, cannot rise with the level; texture
/// of a fixed contrast adds `t x^2` to the variance and rises with it.
/// A frame that is texture at every level above its shadows (rock,
/// foliage, a sensor with no low-pass filter) has bins whose quietest
/// quarter climbs from the shadows to the highlights, and its line,
/// drawn through them all, read 1.8 to 2.2 times the grain its own
/// shadows show. Texture only adds to a bin's quiet variance, so a bin
/// clear of black, with enough blocks to read it, bounds the line from
/// above.
///
/// A bracket's crushed shadows read quieter than its grain too, from
/// the black's own handling, and a bound there would hold the line to
/// a third of it (`a_dense_black_background_does_not_draw_the_line`).
/// Those frames' bins step up out of the shadows and run flat above,
/// so the bound is drawn only where the upper half of the bins still
/// climbs past [`TEXTURE_CLIMB`]: the line nearest the bins, weighted
/// as [`Line::Mosaic`]'s first round, that passes no bounding bin by
/// more than [`BOUND_SLACK`].
fn under_quiet_bins(points: &[(f64, f64, f64)], a: f64, b: f64) -> (f64, f64) {
    let line = |a: f64, b: f64, x: f64| a * x + b;
    let clear = |&&(x, _, _): &&(f64, f64, f64)| x >= BOUND_CLEAR * line(a, b, x).max(0.0).sqrt();
    let clear_points: Vec<_> = points.iter().filter(clear).copied().collect();
    if climb(&clear_points) <= TEXTURE_CLIMB {
        return (a, b);
    }
    let bounds: Vec<(f64, f64)> = clear_points
        .iter()
        .filter(|&&(_, _, n)| n >= BOUND_BLOCKS)
        .map(|&(x, y, _)| (x, y * (1.0 + BOUND_SLACK)))
        .collect();
    let under = |a: f64, b: f64| {
        a >= 0.0
            && b >= 0.0
            && bounds
                .iter()
                .all(|&(x, y)| line(a, b, x) <= y * (1.0 + 1e-9))
    };
    if bounds.is_empty() || under(a, b) {
        return (a, b);
    }
    // Shot noise is never none: the slope stays at least a share of the
    // free line's, which texture only ever raised.
    let floor = a * BOUND_SLOPE_FLOOR;
    // The constrained least squares: its answer is the free line, or
    // a line through one bound fitted on its slope, or one through two,
    // or one at the floor. Judged on the bins the free line kept clear
    // of black, as `mosaic_line` drew it: the crushed ones, quiet from
    // the clamp, are not the noise.
    let weighted: Vec<_> = points
        .iter()
        .filter(|&&(x, _, _)| x * x >= line(a, b, x))
        .map(|&(x, y, n)| (x, y, n / y.max(1e-30)))
        .collect();
    let error = |a: f64, b: f64| -> f64 {
        weighted
            .iter()
            .map(|&(x, y, w)| w * (y - line(a, b, x)).powi(2))
            .sum()
    };
    let at_floor = bounds
        .iter()
        .map(|&(x, y)| y - floor * x)
        .fold(f64::INFINITY, f64::min);
    let mut lines = vec![(floor, at_floor)];
    for &(xi, yi) in &bounds {
        let (num, den) = weighted.iter().fold((0.0, 0.0), |(num, den), &(x, y, w)| {
            (num + w * (x - xi) * (y - yi), den + w * (x - xi) * (x - xi))
        });
        let slope = if den > 0.0 { (num / den).max(0.0) } else { 0.0 };
        if yi - slope * xi >= 0.0 {
            lines.push((slope, yi - slope * xi));
        }
        lines.push((yi / xi, 0.0));
    }
    for (i, &(x1, y1)) in bounds.iter().enumerate() {
        for &(x2, y2) in &bounds[i + 1..] {
            let slope = (y2 - y1) / (x2 - x1);
            lines.push((slope, y1 - slope * x1));
        }
    }
    // Above the floor if any line is; else the nearest with a slope,
    // which the line through the quietest bound and zero always is.
    let nearest = |keep: &dyn Fn(f64, f64) -> bool| {
        lines
            .iter()
            .copied()
            .filter(|&(a2, b2)| (a2 > 0.0 || a <= 0.0) && under(a2, b2) && keep(a2, b2))
            .min_by(|p, q| error(p.0, p.1).total_cmp(&error(q.0, q.1)))
    };
    nearest(&|a2, _| a2 >= floor)
        .or_else(|| nearest(&|_, _| true))
        .unwrap_or((a, b))
}

/// How far variance over level climbs across the upper half of
/// `points` (each level, variance, blocks, in order of level),
/// relative to its mean there: the slope of a line through it,
/// weighted by blocks, times the half's span of levels. Noise reads 0
/// or under; texture of a fixed contrast, the half's span over its mean
/// level and more.
fn climb(points: &[(f64, f64, f64)]) -> f64 {
    if points.len() < 4 {
        return 0.0;
    }
    let upper = &points[points.len() / 2..];
    let (mut sw, mut sx, mut sr, mut sxx, mut sxr) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for &(x, y, n) in upper {
        let r = y / x;
        sw += n;
        sx += n * x;
        sr += n * r;
        sxx += n * x * x;
        sxr += n * x * r;
    }
    let det = sw * sxx - sx * sx;
    if det <= 0.0 || sr <= 0.0 {
        return 0.0;
    }
    let slope = (sw * sxr - sx * sr) / det;
    let span = upper[upper.len() - 1].0 - upper[0].0;
    slope * span / (sr / sw)
}

/// The line through `points`, each (level, variance, blocks), weighted
/// by the blocks over the variance to `power`: first by the bin's own
/// variance, a bin far under the others counted as no quieter than
/// [`START_FLOOR`] under their median, then by the line's, a few times
/// over or until the bins kept stop changing, without the bins past
/// [`TEXTURE_BIN`] times the line or under it over [`QUIET_FLOOR`]:
/// crushed or clipped shadows, which relative error would let hold the
/// line's foot down. The weights are scaled to a mean of 1, which moves
/// no line, so the test for a line through one level reads as it does
/// weighted by blocks.
fn line_by(points: &[(f64, f64, f64)], power: i32) -> (f64, f64) {
    const TINY: f64 = 1e-30;
    let weigh = |mut p: Vec<(f64, f64, f64)>| {
        let mean = p.iter().map(|q| q.2).sum::<f64>() / p.len().max(1) as f64;
        if mean > 0.0 {
            for q in &mut p {
                q.2 /= mean;
            }
        }
        p
    };
    // A bin far under the others, smooth where the rest have grain,
    // weighs no more at first than one at [`START_FLOOR`] under their
    // median (the upper one, for an even count).
    let mut ys: Vec<f64> = points.iter().map(|p| p.1).collect();
    ys.sort_by(f64::total_cmp);
    let low = (ys[ys.len() / 2] / START_FLOOR).max(TINY);
    let first = weigh(
        points
            .iter()
            .map(|&(x, y, n)| (x, y, n / y.max(low).powi(power)))
            .collect(),
    );
    let (mut a, mut b) = weighted_line(&first);
    let mut was: Vec<bool> = Vec::new();
    for _ in 0..4 {
        let at = |x: f64| (a * x + b).max(TINY);
        let keep: Vec<bool> = points
            .iter()
            .map(|&(x, y, _)| y <= TEXTURE_BIN * at(x) && y * f64::from(QUIET_FLOOR) >= at(x))
            .collect();
        if keep == was || !keep.contains(&true) {
            break;
        }
        let kept: Vec<_> = points
            .iter()
            .zip(&keep)
            .filter(|(_, k)| **k)
            .map(|(&(x, y, n), _)| (x, y, n / at(x).powi(power)))
            .collect();
        (a, b) = weighted_line(&weigh(kept));
        was = keep;
    }
    (a, b)
}

/// One channel's transform, arranged so a model with `a` near or at zero
/// (read noise only) stays finite in single precision.
///
/// The generalized Anscombe transform is `2 sqrt(x/a + 3/8 + b/a^2)`;
/// shifted to be zero at `x = 0` and multiplied through by `a` it is
/// `2x / (sqrt(a x + s0^2) + s0)` with `s0 = sqrt(3a^2/8 + b)`, which is
/// `x / sqrt(b)` when `a` is zero. The shift changes nothing the
/// wavelets see.
///
/// Public because the learned denoiser (in `greycard-ai`) sees and
/// predicts values in this space, with the same closed forms.
///
/// **After a demosaic.** A demosaiced pixel is mostly made of its
/// neighbors, so it keeps only a share `k` of the model's variance
/// (the kept variance): 0.5 to 0.65 on a Bayer frame's flat areas.
/// Its transform is then the one for the model times `k`, scaled by
/// `sqrt k` so the denoisers see the same values as before, which
/// comes to the same form with `s0 = sqrt(3 k a^2 / 8 + b)`; and its
/// unbiased inverse is that model's, which corrects for `k` of the
/// noise ([`Vst::inverse`]). Correcting for all of it, as the plain
/// transform does, lifts every level, the shadows most: at a sigma of
/// 0.05 at mid grey, 1% there and a fifth at a level of 0.01.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vst {
    a: f32,
    s0: f32,
    /// The share of the model's variance the sample kept.
    k: f32,
}

/// How near the unbiased inverse's pole, `a d + 2 s0` as a share of
/// `a`, it gives way to the algebraic inverse ([`Vst::inverse`]): a
/// stop against an infinity or a NaN, not against the large values
/// just past it. The shader's `POLE_REACH`.
pub const POLE_REACH: f32 = 1.0 / 1024.0;

impl Vst {
    pub fn new(a: f32, b: f32) -> Self {
        Self::demosaiced(a, b, 1.0)
    }

    /// The transform for samples that kept `k` of the model's variance
    /// (the struct's notes); [`Vst::new`] is `k` at 1, to the bit.
    pub fn demosaiced(a: f32, b: f32, k: f32) -> Self {
        Self {
            a,
            s0: (3.0 / 8.0 * a * a * k + b).sqrt(),
            k,
        }
    }

    /// The shot noise this transform is for.
    pub fn a(&self) -> f32 {
        self.a
    }

    /// `sqrt(3 k a^2 / 8 + b)`, the shift the transform is written with.
    pub fn s0(&self) -> f32 {
        self.s0
    }

    /// The share of the model's variance the samples kept.
    pub fn kept(&self) -> f32 {
        self.k
    }

    /// The model's read noise, `b`, from the shift.
    pub fn b(&self) -> f32 {
        self.s0 * self.s0 - 3.0 / 8.0 * self.a * self.a * self.k
    }

    /// The transform of channel `c` of a model.
    pub fn of(model: &NoiseModel, c: usize) -> Self {
        Self::new(model.a[c], model.b[c])
    }

    #[inline]
    pub fn forward(&self, x: f32) -> f32 {
        2.0 * x / ((self.a * x + self.s0 * self.s0).max(0.0).sqrt() + self.s0)
    }

    /// The algebraic inverse, `a d^2 / 4 + d s0`: exact for a value that
    /// is the transform of a clean signal, which is what a denoiser
    /// trained against transformed clean targets estimates. For the
    /// transform of a noisy sample use [`Vst::inverse`], which takes
    /// the noise's bias out.
    #[inline]
    pub fn inverse_clean(&self, d: f32) -> f32 {
        self.a * d * d / 4.0 + d * self.s0
    }

    /// The closed-form unbiased inverse (Mäkitalo and Foi), in terms of
    /// the shifted value `d`: with `D = d + 2 s0 / a` the inverse is
    /// `a (D^2/4 + c1/D - c2/D^2 + c3/D^3 - 1/8 - b/a^2)`, and `a/D` is
    /// `a^2 / (a d + 2 s0)`, finite for every `a`. For samples that
    /// kept `k` of the variance it is the model-times-`k` inverse of
    /// `d / sqrt k`: the same algebraic part, and the series' terms,
    /// `a/4` and the ones in `r = a/D`, with `k a` for `a` and
    /// `sqrt(k) r` for `r`.
    ///
    /// The series has a pole where `a d + 2 s0` is zero, at
    /// `d = -2 s0 / a`, the transform of `-s0^2 / a`, and means nothing
    /// past it; with `a` and `b` both zero it is `0 / 0`. At or past it
    /// we take the algebraic inverse, which meets the floor of
    /// [`Vst::forward`]'s range there.
    ///
    /// Short of it the series runs away with its cube, and a `D` under
    /// 1e-13 of `a` overflows to an infinity or a NaN. Within
    /// [`POLE_REACH`] of `a` we take the algebraic inverse too, which
    /// stops those. It is a stop and not a cure: just past the reach
    /// the series is still huge (about 8e8 `a` at `a / 1024`, some
    /// hundreds of `a` at `a / 10`), as it always was; reaching further
    /// would change values that are finite, and is a process change.
    /// The develop hands the denoise nothing below zero, whose
    /// transform is at least zero, where `D` is at least `2 s0`, over
    /// `1.2 a` with `b` at or over zero; only a denoised value can come
    /// near.
    #[inline]
    pub fn inverse(&self, d: f32) -> f32 {
        let (a, s0) = (self.a, self.s0);
        let sqrt_3_2 = 1.5f32.sqrt();
        let below = a * d + 2.0 * s0;
        if below <= a * POLE_REACH {
            return self.inverse_clean(d);
        }
        // At `k` 1 both products are exact, so the plain transform's
        // inverse is the same to the bit.
        let r = a / below * self.k.sqrt();
        let ka = self.k * a;
        a * d * d / 4.0
            + d * s0
            + ka / 4.0
            + ka * (0.25 * sqrt_3_2 * r - 11.0 / 8.0 * r * r + 5.0 / 8.0 * sqrt_3_2 * r * r * r)
    }
}
