// SPDX-License-Identifier: GPL-3.0-or-later
// From GreyCard v0.14.1, capture sharpening and its numerical helpers.

//! Capture sharpening: Richardson–Lucy deconvolution of the luminance
//! under a Gaussian point spread, blended in by local contrast so that
//! flat areas keep their noise as it was, with the point spread's
//! width measured on the mosaic.
//!
//! A port of RawTherapee's capture sharpening: `CaptureDeconvSharpening`
//! and `calcRadiusBayer` in `rtengine/capturesharpening.cc` and
//! `buildBlendMask`, `calcContrastThreshold` and `calcBlendFactor` in
//! `rtengine/rt_algo.cc`, copyright 2019 Ingo Weyrich, GPL-3.0-or-later.
//! Differences: the Gaussian is applied as two one-dimensional passes,
//! which its truncated square kernel is exactly; tiles at the picture's
//! edge clamp their reads so every pixel is sharpened; the clip mask is
//! taken on the working image; and units are the working space's
//! (luminance relative to one, L* out of a hundred) rather than
//! RawTherapee's scaled integers, with the thresholds converted. And
//! the deconvolution runs on the luminance clipped at zero and raised
//! by [`BLACK_PEDESTAL`], the channels scaled about the pedestal's
//! negative and the early stop's floor read under the pedestal
//! ([`stop_floor`]): RawTherapee divides camera values that are never
//! negative, but the working image is after the camera matrix, where
//! the noise at black goes below zero, and there Richardson–Lucy and
//! the division by the old luminance both blew single pixels up into
//! full-brightness colored dots. And what is flat (the L* that the
//! automatic threshold and the blend mask read) can be read off a
//! guide, the picture before the Detail section's Texture, Clarity,
//! and Structure, while the deconvolution runs on the picture after
//! them: RawTherapee's capture sharpening runs on the demosaiced raw,
//! before any local contrast, so the grain those lift never reaches
//! its threshold; ours runs after them, and without the guide Texture
//! lifted the flattest patch's grain until the threshold fell to zero
//! and the grain was sharpened as detail.
//!
//! The pieces marked as shared (`LUMA`, `BLACK_PEDESTAL`,
//! `FLOOR_PEDESTAL`, `stop_floor`, `l_star`, `contrast`,
//! `blend_factor`, `kernel`, `tile_for`, `border_for`, `tile_index`,
//! `contrast_threshold` and the tile constants) are public so that a
//! GPU implementation reads the same numbers this reference does; a
//! difference between the two is then rounding, not a constant.

use rayon::prelude::*;

/// Row-major interleaved linear Rec.2020 RGB.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkingImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

/// Luminance weights of the working space, Rec.2020. Shared.
pub const LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];

/// What the deconvolution adds to the luminance, clipped at zero,
/// before it starts, relative to white at one. Shared.
///
/// The working image is after the camera matrix, so the noise at
/// black goes below zero. Richardson–Lucy divides by its blurred
/// estimate and multiplies by the ratio: on a luminance that is noise
/// about zero the divisor crosses zero, the ratio runs to hundreds and
/// changes sign, and the estimate with it; and the channels were then
/// scaled by the sharpened luminance over an old one of a ten
/// thousandth or less. At ISO 10000 the two together made hundreds of
/// isolated magenta, blue and white dots in the blacks, one pixel at a
/// time. On a luminance that is never under the pedestal the ratios
/// stay near one, and the channels are scaled about the pedestal's
/// negative, `(c + k) · new / old − k`, so a factor never meets a
/// luminance smaller than the pedestal.
///
/// Small, because under it the sharpen changes character: the
/// deconvolution there is nearer linear than Richardson–Lucy's
/// multiplicative steps, which go slowly in the dark, and a channel's
/// change there is nearer an equal step in every channel than a gain.
/// At a thousandth of white the frame that showed the dots shows none,
/// and no pixel in its blacks rises by a hundredth of white, at the
/// editor's settings and at the panel's strongest; it stays so with
/// the pedestal at a thirtieth of that frame's noise at black, so a
/// frame many times noisier is covered too, and the pedestal need not
/// follow the noise. A base-ISO frame's pixels well above the pedestal
/// move by under a level of 255 at the 99.9th percentile.
pub const BLACK_PEDESTAL: f32 = 0.001;

/// The narrowest and widest point spread the deconvolution will assume,
/// in pixels of standard deviation; RawTherapee's range.
pub const MIN_RADIUS: f32 = 0.4;
pub const MAX_RADIUS: f32 = 2.0;
/// The width assumed when the mosaic cannot say: a frame with no edge
/// above the dark limit and clear of the clip, or a mosaic neither
/// Bayer nor X-Trans. RawTherapee's default, and about what the
/// measurement reads on sharp Bayer frames (0.73 to 0.74 on two ISO
/// 125 and 200 frames), so a frame that cannot be measured is
/// sharpened as a typical one is.
pub const DEFAULT_RADIUS: f32 = 0.75;
/// The Richardson–Lucy iterations by default: at twenty, fine random
/// texture (wool, a knit, dry brush) is lifted four to five times and
/// reads crunchy at 400% on either mosaic; at ten, about three times.
pub const DEFAULT_ITERATIONS: usize = 10;

/// The point spread's standard deviation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Radius {
    /// Measured on the mosaic from its sharpest point.
    Auto,
    Fixed(f32),
}

/// The local contrast below which a pixel is left alone, in
/// RawTherapee's units: a fraction, 0 to 2, its panel's 0 to 200
/// percent over a hundred, and ours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Threshold {
    /// Set from the flattest patch in the picture, so that its noise
    /// falls under it.
    Auto,
    Fixed(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharpenOptions {
    pub radius: Radius,
    /// Richardson–Lucy iterations; more is sharper and, past a point,
    /// haloed.
    pub iterations: usize,
    pub contrast: Threshold,
    /// Stop a patch's iterations when any pixel's luminance in it drops
    /// under half its blended start, before a halo goes dark.
    pub stop_early: bool,
    /// Deconvolve only the tiles this part of the picture touches,
    /// every other left as it was; none for the whole picture.
    pub part: Option<Part>,
    /// What the picture's levels are multiplied by to read as the
    /// scene was exposed: what the threshold's and the blend's L* and
    /// the pedestal are taken at. One for every file but a merge of
    /// ours with headroom, which stores its samples that many times
    /// under its reference frame's ([`SharpenOptions::at_headroom`]);
    /// read at its own levels, a merge's shadows were taken for darker
    /// than its reference's and sharpened less.
    pub level_scale: f32,
    /// The picture's pixels a unit of a fixed radius: a camera merge's
    /// pixels a photosite (`raw::Shot::pixels_per_site`), whose lens
    /// blur is that much wider in pixels than the single frame's; one
    /// for every other frame. A measured radius is the picture's own
    /// and takes none of it.
    pub pixels_per_site: f32,
}

impl SharpenOptions {
    /// These options on a frame of `pixels_per_site` pixels a
    /// photosite: a camera merge's scale, one for any other frame,
    /// which keeps the options as they are.
    pub fn at_pixels_per_site(self, pixels_per_site: f32) -> Self {
        Self {
            pixels_per_site,
            ..self
        }
    }

    /// The point spread the deconvolution assumes, in the picture's
    /// pixels, `measured` the mosaic's own when it could be measured.
    /// Auto takes the measurement, or [`DEFAULT_RADIUS`], held to
    /// [`MIN_RADIUS`]..[`MAX_RADIUS`]. A fixed radius is in the
    /// sensor's pixels: held to the range there, so a merge reaches as
    /// far as its single frame does, and never under [`MIN_RADIUS`] of
    /// the picture's; on a frame of one pixel a photosite, the radius
    /// held to the range. Shared.
    pub fn sigma(&self, measured: Option<f32>) -> f32 {
        match self.radius {
            Radius::Auto => measured
                .unwrap_or(DEFAULT_RADIUS)
                .clamp(MIN_RADIUS, MAX_RADIUS),
            Radius::Fixed(r) => {
                let s = self.pixels_per_site;
                (r * s).clamp(MIN_RADIUS, MAX_RADIUS * s)
            }
        }
    }

    /// The deconvolution's kernel at [`Self::sigma`]. A fixed radius's
    /// reaches as many sigmas as its single frame's: [`kernel`]'s
    /// half-width at the radius in the sensor's pixels, times the
    /// pixels a photosite, rounded up, so a merge's spread is truncated
    /// where its single frame's is and never sooner. On a frame of one
    /// pixel a photosite, and for Auto, [`kernel`] itself. Shared.
    pub fn kernel(&self, measured: Option<f32>) -> Vec<f32> {
        let sigma = self.sigma(measured);
        match self.radius {
            Radius::Fixed(r) if self.pixels_per_site != 1.0 => {
                let s = self.pixels_per_site;
                let half = (half_for(r.clamp(MIN_RADIUS / s, MAX_RADIUS)) as f32 * s).ceil();
                kernel_of(sigma, (half as usize).min(MOST_HALF))
            }
            _ => kernel(sigma),
        }
    }

    /// These options on a file whose samples are `stops` under the
    /// scene's exposure: a merge's headroom, zero for any other file,
    /// which keeps the options as they are.
    pub fn at_headroom(self, stops: f32) -> Self {
        Self {
            level_scale: stops.exp2(),
            ..self
        }
    }

    /// The pedestal in the picture's own levels: [`BLACK_PEDESTAL`] at
    /// the exposed scale. Shared.
    pub fn pedestal(&self) -> f32 {
        BLACK_PEDESTAL / self.level_scale
    }
}

impl Default for SharpenOptions {
    fn default() -> Self {
        Self {
            radius: Radius::Auto,
            iterations: DEFAULT_ITERATIONS,
            contrast: Threshold::Auto,
            stop_early: true,
            part: None,
            level_scale: 1.0,
            pixels_per_site: 1.0,
        }
    }
}

/// A rectangle of the picture, pixels, its far ends exclusive: what a
/// sharpen deconvolves when a view shows only so much of the picture.
///
/// The deconvolution works in tiles that read only their own padded
/// square of the luminance and the blend mask, so a tile the part
/// touches is the whole picture's sharpen of that tile, to the bit.
/// The luminance, the clip mask, the threshold, and the blend mask are
/// still the whole picture's, and so are the stats. Every tile the part
/// misses is left unsharpened. Shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Part {
    /// The columns and the rows (bands) of `tile`-pixel tiles of a
    /// `w` by `h` picture that the part touches: none for a part off
    /// the picture or of no area.
    pub fn tiles(
        &self,
        w: usize,
        h: usize,
        tile: usize,
    ) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let (x1, y1) = (self.x1.min(w), self.y1.min(h));
        if self.x0 >= x1 || self.y0 >= y1 {
            return (0..0, 0..0);
        }
        (
            self.x0 / tile..x1.div_ceil(tile),
            self.y0 / tile..y1.div_ceil(tile),
        )
    }

    /// Whether the part touches every tile of a `w` by `h` picture, so
    /// that it is the whole picture's sharpen.
    pub fn covers(&self, w: usize, h: usize, tile: usize) -> bool {
        let (cols, bands) = self.tiles(w, h, tile);
        cols == (0..w.div_ceil(tile)) && bands == (0..h.div_ceil(tile))
    }
}

/// What a sharpen did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SharpenStats {
    /// The point spread deconvolved, in the picture's pixels
    /// ([`SharpenOptions::sigma`]).
    pub radius: f32,
    /// The contrast threshold used; zero means everything unclipped.
    pub threshold: f32,
    /// Mean of the blend mask: how much of the picture was sharpened.
    pub blend_mean: f32,
    /// Pixels excluded as clipped, as a fraction.
    pub clipped: f32,
    pub iterations: usize,
}

/// Sharpen the working image in place. `measured` is the mosaic's own
/// point spread when it could be measured; `clip_level` is the value at
/// or above which a channel counts as clipped, and its neighborhood is
/// left alone.
pub fn sharpen(
    image: &mut WorkingImage,
    options: &SharpenOptions,
    measured: Option<f32>,
    clip_level: f32,
) -> SharpenStats {
    sharpen_with_mask(image, None, options, measured, clip_level).0
}

/// [`sharpen`], and the blend mask it worked under: one plane, a
/// value in 0 to 1 a pixel, how far the sharpen went in there; zero
/// where the picture was flat or clipped. For showing where it acts.
///
/// `guide`, a picture of `image`'s size, is what the sharpen reads
/// what is flat from, in place of `image` (see [`deconvolved`]); the
/// deconvolution and the clip mask stay `image`'s.
pub fn sharpen_with_mask(
    image: &mut WorkingImage,
    guide: Option<&WorkingImage>,
    options: &SharpenOptions,
    measured: Option<f32>,
    clip_level: f32,
) -> (SharpenStats, Vec<f32>) {
    let mut run = move || {
        let d = deconvolved(image, guide, options, measured, clip_level);
        scale(image, &d.luminance, &d.sharpened, d.pedestal);
        (d.stats, d.blend)
    };
    // Respect a caller's existing Rayon pool, otherwise use the same worker
    // setting as the native USM. LX_THREADS=1 also works after pool startup.
    if lx_par::threads() == 1 && rayon::current_thread_index().is_none() {
        static SINGLE: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
        return SINGLE
            .get_or_init(|| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(1)
                    .build()
                    .expect("capture sharpening worker")
            })
            .install(run);
    }
    run()
}

struct Deconvolved {
    stats: SharpenStats,
    blend: Vec<f32>,
    /// The luminance on its pedestal, before and after.
    luminance: Vec<f32>,
    sharpened: Vec<f32>,
    /// The pedestal they are on, in the picture's levels.
    pedestal: f32,
}

fn deconvolved(
    image: &WorkingImage,
    guide: Option<&WorkingImage>,
    options: &SharpenOptions,
    measured: Option<f32>,
    clip_level: f32,
) -> Deconvolved {
    let radius = options.sigma(measured);
    let (w, h) = (image.width, image.height);
    let n = w * h;

    // Luminance on its pedestal, which is what the deconvolution works
    // on; the L* of the luminance itself, which is what the threshold
    // and the blend read; and the clip mask. The L* is the guide's
    // when there is one: what is flat is decided there, the rest here.
    if let Some(g) = guide {
        assert_eq!(
            (g.width, g.height),
            (w, h),
            "a guide of another size than the picture"
        );
    }
    let k = options.pedestal();
    let e = options.level_scale;
    let mut luminance = vec![0f32; n];
    let mut lstar = vec![0f32; n];
    let mut clip = vec![1f32; n];
    let reads = guide.unwrap_or(image);
    luminance
        .par_iter_mut()
        .zip(lstar.par_iter_mut())
        .zip(clip.par_iter_mut())
        .zip(image.data.par_chunks(3))
        .zip(reads.data.par_chunks(3))
        .for_each(|((((y, l), c), px), at)| {
            let raw = LUMA[0] * px[0] + LUMA[1] * px[1] + LUMA[2] * px[2];
            *y = raw.max(0.0) + k;
            *l = l_star((LUMA[0] * at[0] + LUMA[1] * at[1] + LUMA[2] * at[2]) * e);
            if px[0] >= clip_level || px[1] >= clip_level || px[2] >= clip_level {
                *c = 0.0;
            }
        });
    let clipped = 1.0 - mean(&clip);
    dilate_zeros(&mut clip, w, h, 2);

    let threshold = match options.contrast {
        Threshold::Fixed(t) => t.max(0.0),
        Threshold::Auto => auto_threshold(&lstar, w, h),
    };
    let blend = blend_mask(&lstar, &clip, w, h, threshold);
    let blend_mean = mean(&blend);

    let sharpened = deconvolve(&luminance, &blend, w, h, &options.kernel(measured), options);
    Deconvolved {
        stats: SharpenStats {
            radius,
            threshold,
            blend_mean,
            clipped,
            iterations: options.iterations,
        },
        blend,
        luminance,
        sharpened,
        pedestal: k,
    }
}

/// Every channel scaled about the pedestal's negative: a gain, so a
/// color keeps its ratios, wherever the pedestal is small beside the
/// channel, and an equal step in each channel where it is not. A
/// channel under the pedestal's negative stays there, scaled away from
/// it by a factor that the pedestal keeps near one.
fn scale(image: &mut WorkingImage, luminance: &[f32], sharpened: &[f32], k: f32) {
    image
        .data
        .par_chunks_mut(3)
        .zip(luminance.par_iter())
        .zip(sharpened.par_iter())
        .for_each(|((px, &old), &new)| {
            let factor = new / old;
            px[0] = (px[0] + k) * factor - k;
            px[1] = (px[1] + k) * factor - k;
            px[2] = (px[2] + k) * factor - k;
        });
}

/// The mean of a plane, summed in double so a large picture does not
/// saturate a single-precision total, and in a fixed order so a busy
/// machine gets the same threshold out of it.
fn mean(plane: &[f32]) -> f32 {
    (sum_f64(plane, |&v| v as f64) / plane.len() as f64) as f32
}

/// CIE L* of a luminance relative to white at one. Shared.
pub fn l_star(y: f32) -> f32 {
    let f = if y > 0.008856 {
        y.max(0.0).cbrt()
    } else {
        7.787 * y + 16.0 / 116.0
    };
    116.0 * f - 16.0
}

/// Local contrast as RawTherapee measures it: the root of the summed
/// squares of the central differences at one and two pixels, in L*,
/// over sixteen. Shared.
#[inline]
pub fn contrast(l: &[f32], w: usize, x: usize, y: usize) -> f32 {
    let at = |xx: usize, yy: usize| l[yy * w + xx];
    let dx1 = at(x + 1, y) - at(x - 1, y);
    let dy1 = at(x, y + 1) - at(x, y - 1);
    let dx2 = at(x + 2, y) - at(x - 2, y);
    let dy2 = at(x, y + 2) - at(x, y - 2);
    (dx1 * dx1 + dy1 * dy1 + dx2 * dx2 + dy2 * dy2).sqrt() * 0.0625
}

/// RawTherapee's sigmoid: half at the threshold, near one at twice it.
/// Shared.
#[inline]
pub fn blend_factor(contrast: f32, threshold: f32) -> f32 {
    let x = -16.0 + (16.0 / threshold) * contrast;
    0.5 * (1.0 + x / (1.0 + x * x).sqrt())
}

/// The blur that softens the blend mask's edges, in pixels of sigma.
/// Shared.
pub const BLEND_BLUR_SIGMA: f32 = 2.0;

/// The blend mask: the clip mask times the sigmoid of local contrast,
/// blurred so its edges are soft. A zero threshold blends everything
/// unclipped in full.
fn blend_mask(lstar: &[f32], clip: &[f32], w: usize, h: usize, threshold: f32) -> Vec<f32> {
    if threshold <= 0.0 || w < 5 || h < 5 {
        return clip.to_vec();
    }
    let mut blend = vec![0f32; w * h];
    blend.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let yy = y.clamp(2, h - 3);
        for (x, b) in row.iter_mut().enumerate() {
            let xx = x.clamp(2, w - 3);
            *b = clip[y * w + x] * blend_factor(contrast(lstar, w, xx, yy), threshold);
        }
    });
    gaussian_blur(&mut blend, w, h, BLEND_BLUR_SIGMA);
    blend
}

/// Widen the zeros of a mask by `by` pixels each way.
fn dilate_zeros(mask: &mut [f32], w: usize, h: usize, by: usize) {
    let source = mask.to_vec();
    mask.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, m) in row.iter_mut().enumerate() {
            if *m == 0.0 {
                continue;
            }
            let y0 = y.saturating_sub(by);
            let y1 = (y + by).min(h - 1);
            let x0 = x.saturating_sub(by);
            let x1 = (x + by).min(w - 1);
            'search: for yy in y0..=y1 {
                for xx in x0..=x1 {
                    if source[yy * w + xx] == 0.0 {
                        *m = 0.0;
                        break 'search;
                    }
                }
            }
        }
    });
}

// RawTherapee's tile statistics are in L* times 327.68; these are the
// same limits in L*. All shared.
/// A tile whose mean L* is under this is too dark to read noise from.
pub const MIN_TILE_L: f32 = 2000.0 / 327.68;
/// A tile whose mean L* is over this is too bright to read noise from.
pub const MAX_TILE_L: f32 = 20000.0 / 327.68;
/// A tile whose variance over its mean is under this is suspiciously
/// flat (a blown or a black patch) and does not count.
pub const MIN_TILE_VARIANCE: f32 = 0.5 / 327.68;
/// The coarse pass takes its flattest tile when its index is at most
/// this; otherwise the fine pass runs.
pub const FLAT_ENOUGH: f32 = 1.0 / 327.68;
/// The fine pass takes its flattest tile when its index is at most
/// this; otherwise the threshold is zero.
pub const FLAT_ENOUGH_SECOND_PASS: f32 = 8.0 / 327.68;
/// The automatic threshold's coarse first pass: tiles of this side on
/// a grid of the same step. Shared.
pub const COARSE_TILE: usize = 80;
/// The finer second pass's tile. Shared.
pub const FINE_TILE: usize = 40;
/// The step of the second pass's grid, and how far around its best
/// tile every offset is then tried. Shared.
pub const FINE_SKIP: usize = FINE_TILE / 4;

/// The variance-over-mean of a tile of L*, or infinity when the tile
/// is too dark, too bright or suspiciously flat. Shared.
pub fn tile_index(lstar: &[f32], w: usize, x0: usize, y0: usize, size: usize) -> f32 {
    let n = (size * size) as f32;
    let mut sum = 0.0f32;
    for y in y0..y0 + size {
        sum += lstar[y * w + x0..y * w + x0 + size].iter().sum::<f32>();
    }
    let avg = sum / n;
    if !(MIN_TILE_L..=MAX_TILE_L).contains(&avg) {
        return f32::INFINITY;
    }
    let mut var = 0.0f32;
    for y in y0..y0 + size {
        var += lstar[y * w + x0..y * w + x0 + size]
            .iter()
            .map(|v| (v - avg) * (v - avg))
            .sum::<f32>();
    }
    let index = var / (n * avg);
    if index < MIN_TILE_VARIANCE {
        f32::INFINITY
    } else {
        index
    }
}

/// The flattest tile among those at `origins`, by index, when any
/// qualifies.
fn flattest(
    lstar: &[f32],
    w: usize,
    size: usize,
    origins: &[(usize, usize)],
) -> Option<((usize, usize), f32)> {
    origins
        .par_iter()
        .map(|&(x, y)| ((x, y), tile_index(lstar, w, x, y, size)))
        .filter(|(_, v)| v.is_finite())
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// RawTherapee's automatic contrast threshold: find the flattest patch
/// of the picture in two passes (coarse tiles of 80, then tiles of 40
/// on a finer grid and around the best), and set the threshold so that
/// at most one pixel in a hundred of that patch would be sharpened.
/// Zero when no patch is flat enough to trust.
fn auto_threshold(lstar: &[f32], w: usize, h: usize) -> f32 {
    let grid = |size: usize, skip: usize, trim: usize| -> Vec<(usize, usize)> {
        let nx = (w / skip).saturating_sub(trim);
        let ny = (h / skip).saturating_sub(trim);
        (0..ny)
            .flat_map(|j| (0..nx).map(move |i| (i * skip, j * skip)))
            .filter(|&(x, y)| x + size <= w && y + size <= h)
            .collect()
    };
    // First pass: coarse.
    let size = COARSE_TILE;
    if let Some(((x, y), index)) = flattest(lstar, w, size, &grid(size, size, 0))
        && index <= FLAT_ENOUGH
    {
        return contrast_threshold(lstar, w, x, y, size);
    }
    // Second pass: finer, then every offset around the best.
    let size = FINE_TILE;
    let skip = FINE_SKIP;
    let Some(((bx, by), _)) = flattest(lstar, w, size, &grid(size, skip, 3)) else {
        return 0.0;
    };
    let x0 = bx.saturating_sub(skip);
    let y0 = by.saturating_sub(skip);
    let x1 = (bx + skip).min(w.saturating_sub(size));
    let y1 = (by + skip).min(h.saturating_sub(size));
    let around: Vec<(usize, usize)> = (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
        .collect();
    match flattest(lstar, w, size, &around) {
        Some(((x, y), index)) if index <= FLAT_ENOUGH_SECOND_PASS => {
            contrast_threshold(lstar, w, x, y, size)
        }
        _ => 0.0,
    }
}

/// The smallest threshold, in hundredths, at which the sigmoid over a
/// tile's contrasts sums to at most one percent of its pixels. Reads
/// the tile alone, so a copy of it with `w = size` gives the same
/// answer. Shared.
pub fn contrast_threshold(lstar: &[f32], w: usize, x0: usize, y0: usize, size: usize) -> f32 {
    let inner = size - 4;
    let contrasts: Vec<f32> = (y0 + 2..y0 + size - 2)
        .flat_map(|y| (x0 + 2..x0 + size - 2).map(move |x| contrast(lstar, w, x, y)))
        .collect();
    let limit = (inner * inner) as f32 / 100.0;
    let mut c = 1;
    while c < 100 {
        let t = c as f32 / 100.0;
        let sum: f32 = contrasts.iter().map(|&v| blend_factor(v, t)).sum();
        if sum <= limit {
            break;
        }
        c += 1;
    }
    c as f32 / 100.0
}

/// A truncated Gaussian, one dimension, normalized. RawTherapee's
/// kernel sizes by sigma. Shared.
pub fn kernel(sigma: f32) -> Vec<f32> {
    kernel_of(sigma, half_for(sigma))
}

/// The half-width RawTherapee's kernel takes at `sigma`, in taps: at
/// most [`HALF_CAP`].
fn half_for(sigma: f32) -> usize {
    if sigma < 0.6 {
        1
    } else if sigma <= 0.84 {
        2
    } else if sigma <= 1.15 {
        3
    } else if sigma <= 1.5 {
        4
    } else {
        HALF_CAP
    }
}

/// The widest half-width [`kernel`] takes, at a sigma of 1.5 and over.
pub const HALF_CAP: usize = 6;

/// The widest half-width any sharpen takes: [`HALF_CAP`] on a frame
/// of two pixels a photosite. What the GPU's
/// tiles are sized to reach. Shared.
pub const MOST_HALF: usize = 12;

const _: () = assert!(MOST_HALF as f32 >= HALF_CAP as f32 * 2.0);

/// [`kernel`] at `sigma`, `half` taps each side.
fn kernel_of(sigma: f32, half: usize) -> Vec<f32> {
    let half = half as i32;
    let mut k: Vec<f32> = (-half..=half)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    k
}

/// The square worked on at a time. A tile carries a border of context
/// it computes and throws away, so a wider tile wastes less: at 32 the
/// deconvolution computed 1.7 pixels for every one it kept, at 128 it
/// is 1.16. Shared.
pub const TILE: usize = 128;

/// The grain at which a tile decides it has gone far enough: the old
/// tile, so that one dark halo does not stop the iterations over a
/// whole wide tile. `TILE` is a multiple of it, so these blocks sit on
/// the same grid whatever the tile. Shared.
pub const BLOCK: usize = 32;

/// A block whose blend never reaches this is left as it is. Shared.
pub const SETTLED_BLEND: f32 = 0.01;

/// Rows of tiles are what the work is handed round in, so a short
/// picture — a downsized export's output sharpening — takes a narrower
/// tile rather than leaving most of the machine idle. Halving keeps
/// the tile a multiple of `BLOCK`, and it depends on the picture and
/// not on the machine, so the answer is the same on any of them.
/// Shared.
pub fn tile_for(h: usize) -> usize {
    let mut tile = TILE;
    while tile > BLOCK && h.div_ceil(tile) < 32 {
        tile /= 2;
    }
    tile
}

/// How much of the pedestal the early stop's floor keeps under a
/// pixel; see [`stop_floor`]. Shared.
pub const FLOOR_PEDESTAL: f32 = 0.9;

/// The estimate under which a pixel stops its block's iterations, for
/// a start of `luminance` on the pedestal and a blend of `blend`.
///
/// RawTherapee's rule is half the blended start. Here it is read
/// nearly on the luminance rather than on the pedestal under it: where
/// the blend is full, a pixel stops its block when its estimate's
/// luminance falls under half its start less a tenth of the pedestal;
/// where the blend is nothing it stops nothing, as before. Taken on
/// the pedestal whole, half of it would come off the floor too, and a
/// pixel at black would have to fall half the pedestal under black:
/// the deconvolution on a pedestal, nearer linear in the dark than it
/// was, then left two thirds more dark halos on a base-ISO frame than
/// before, and moved the frame's export twice as much. Held to the
/// luminance exactly, a pixel resting at black (a flat patch whose
/// luminance is under zero, its estimate the pedestal to the last few
/// bits) would sit on its floor, and which side of it is the rounding:
/// the viewport and the export could stop a block an iteration apart.
/// A tenth of the pedestal is far past any rounding and leaves a
/// quarter more halos than before. Shared.
#[inline]
pub fn stop_floor(luminance: f32, blend: f32, pedestal: f32) -> f32 {
    ((luminance - pedestal) * 0.5 + pedestal * FLOOR_PEDESTAL) * blend
}

/// Richardson–Lucy on the luminance, in tiles with a border, each
/// blended into the old luminance by the mask.
fn deconvolve(
    luminance: &[f32],
    blend: &[f32],
    w: usize,
    h: usize,
    k: &[f32],
    options: &SharpenOptions,
) -> Vec<f32> {
    deconvolve_in_tiles(luminance, blend, w, h, k, options, tile_for(h))
}

/// Fixed three-tap, two-iteration full-blend path used by Develop.
/// Keep the original block-wide stopping decision, including partial edges.
/// Four radius-one blurs can reach at most four samples outside the
/// block. Shrink the valid rectangle after each blur, never changing the
/// 32x32 early-stop population or the order of the three tap sums.
pub fn develop_block(
    w: usize, h: usize, x0: usize, y0: usize, taps: [f32; 3], pedestal: f32,
    sample: impl Fn(usize) -> f32, mut emit: impl FnMut(usize, usize, f32, f32),
) {
    const B: usize = 4;
    const N: usize = BLOCK + 2 * B;
    type Plane = [[f32; N]; N];
    let mut original = [[0.0; N]; N];
    let mut tmp = [[0.0; N]; N];
    let mut ratio = [[0.0; N]; N];
    let cols = BLOCK.min(w - x0);
    let rows = BLOCK.min(h - y0);
    for (y, row) in original.iter_mut().enumerate() {
        let sy = (y0 + y).saturating_sub(B).min(h - 1);
        for (x, v) in row.iter_mut().enumerate() {
            *v = sample(sy * w + (x0 + x).saturating_sub(B).min(w - 1));
        }
    }
    let mut estimate = original;
    #[inline(always)]
    fn horizontal(src: &Plane, dst: &mut Plane, [a, b, c]: [f32; 3], edge: usize) {
        for y in edge - 1..N - edge + 1 {
            let (s, d) = (&src[y], &mut dst[y]);
            for x in edge..N - edge {
                d[x] = (a * s[x - 1] + b * s[x]) + c * s[x + 1];
            }
        }
    }
    let [a, b, c] = taps;
    for iteration in 0..2 {
        let edge = 2 * iteration + 1;
        horizontal(&estimate, &mut tmp, taps, edge);
        for y in edge..N - edge {
            let (u, v, z) = (&tmp[y - 1], &tmp[y], &tmp[y + 1]);
            for x in edge..N - edge {
                let blur = (a * u[x] + b * v[x]) + c * z[x];
                ratio[y][x] = original[y][x] / blur.max(1e-6);
            }
        }
        let edge = edge + 1;
        horizontal(&ratio, &mut tmp, taps, edge);
        for y in edge..N - edge {
            let (u, v, z) = (&tmp[y - 1], &tmp[y], &tmp[y + 1]);
            for x in edge..N - edge {
                estimate[y][x] *= (a * u[x] + b * v[x]) + c * z[x];
            }
        }
        if iteration == 0 && (B..B + rows).any(|y| (B..B + cols).any(|x|
            estimate[y][x] - stop_floor(original[y][x], 1.0, pedestal) < 0.0))
        {
            break;
        }
    }
    for y in 0..rows {
        for x in 0..cols {
            let start = original[y + B][x + B];
            emit(x, y, start, start + (estimate[y + B][x + B] - start));
        }
    }
}

#[test]
fn develop_blocks_match_generic_full_blend_including_partial_edges() {
    let (w, h) = (77, 65);
    let input: Vec<_> = (0..w * h).map(|i| ((i * 137) % 293) as f32 / 293.0 + 0.001).collect();
    for radius in [0.4, 0.55] {
        let options = SharpenOptions { iterations: 2, radius: Radius::Fixed(radius), ..Default::default() };
        let k = options.kernel(None);
        let expected = deconvolve_full_blend(&input, w, h, &k, &options);
        let mut result = vec![0.0; w * h];
        for y in (0..h).step_by(BLOCK) {
            for x in (0..w).step_by(BLOCK) {
                develop_block(w, h, x, y, k.as_slice().try_into().unwrap(), options.pedestal(),
                    |i| input[i], |dx, dy, _, v| result[(y + dy) * w + x + dx] = v);
            }
        }
        assert_eq!(result, expected);
    }
}

/// Full-weight capture deconvolution for a short, fixed-kernel stage.
/// The caller supplies pedestal-adjusted luminance. A single stop block
/// per tile lets the GPU keep the working set in workgroup memory.
pub fn deconvolve_full_blend(
    luminance: &[f32],
    w: usize,
    h: usize,
    k: &[f32],
    options: &SharpenOptions,
) -> Vec<f32> {
    deconvolve_in_tiles(luminance, &vec![1.0; w * h], w, h, k, options, BLOCK)
}

/// [`deconvolve`] with the tile named, for the test that the tiling
/// does not decide the answer.
fn deconvolve_in_tiles(
    luminance: &[f32],
    blend: &[f32],
    w: usize,
    h: usize,
    k: &[f32],
    options: &SharpenOptions,
    tile: usize,
) -> Vec<f32> {
    let half = k.len() / 2;
    let border = border_for(half, options.iterations);
    let full = tile + 2 * border;
    let pedestal = options.pedestal();
    let mut out = luminance.to_vec();
    // The tiles worked: every one, or those the part touches.
    let (cols, bands) = match options.part {
        Some(part) => part.tiles(w, h, tile),
        None => (0..w.div_ceil(tile), 0..h.div_ceil(tile)),
    };
    out.par_chunks_mut(w * tile)
        .enumerate()
        .filter(|(band, _)| bands.contains(band))
        .for_each(|(band, rows)| {
            let y0 = band * tile;
            let rows_here = rows.len() / w;
            let mut estimate = vec![0f32; full * full];
            let mut original = vec![0f32; full * full];
            let mut ratio = vec![0f32; full * full];
            let mut scratch = vec![0f32; full * full];
            let mut floor = vec![0f32; tile * tile];
            let mut settled = Vec::new();
            let down = rows_here.div_ceil(BLOCK);
            for x0 in (0..w)
                .step_by(tile)
                .filter(|x0| cols.contains(&(x0 / tile)))
            {
                let cols_here = tile.min(w - x0);
                let across = cols_here.div_ceil(BLOCK);
                // The rows and columns a block covers, and the floor
                // under which its iterations stop.
                let rows_of = |j: usize| j * BLOCK..((j + 1) * BLOCK).min(rows_here);
                let cols_of = |i: usize| i * BLOCK..((i + 1) * BLOCK).min(cols_here);
                // Anything to do in each block of the tile?
                settled.clear();
                settled.resize(across * down, false);
                let mut left = 0;
                for j in 0..down {
                    for i in 0..across {
                        let mut max_blend = 0.0f32;
                        for ty in rows_of(j) {
                            for tx in cols_of(i) {
                                let b = blend[(y0 + ty) * w + x0 + tx];
                                max_blend = max_blend.max(b);
                                floor[ty * tile + tx] =
                                    stop_floor(luminance[(y0 + ty) * w + x0 + tx], b, pedestal);
                            }
                        }
                        if max_blend < SETTLED_BLEND {
                            settled[j * across + i] = true;
                        } else {
                            left += 1;
                        }
                    }
                }
                if left == 0 {
                    continue;
                }
                // Blend a block's share of the estimate into the answer.
                let commit = |rows: &mut [f32], estimate: &[f32], i: usize, j: usize| {
                    for ty in rows_of(j) {
                        for tx in cols_of(i) {
                            let at = ty * w + x0 + tx;
                            let b = blend[(y0 + ty) * w + x0 + tx];
                            let new = estimate[(ty + border) * full + tx + border];
                            rows[at] += b * (new - rows[at]);
                        }
                    }
                };
                // Fill the tile and its border, clamped at the picture's edge.
                for ty in 0..full {
                    let sy = (y0 + ty).saturating_sub(border).min(h - 1);
                    for tx in 0..full {
                        let sx = (x0 + tx).saturating_sub(border).min(w - 1);
                        let v = luminance[sy * w + sx];
                        original[ty * full + tx] = v;
                        estimate[ty * full + tx] = v;
                    }
                }
                for iteration in 0..options.iterations {
                    // ratio = original / blur(estimate); estimate *= blur(ratio).
                    blur_rows(&estimate, &mut scratch, full, k);
                    blur_columns(&scratch, &mut ratio, full, k);
                    for i in 0..full * full {
                        ratio[i] = original[i] / ratio[i].max(1e-6);
                    }
                    blur_rows(&ratio, &mut scratch, full, k);
                    blur_columns(&scratch, &mut ratio, full, k);
                    for i in 0..full * full {
                        estimate[i] *= ratio[i];
                    }
                    if options.stop_early && iteration + 1 < options.iterations {
                        for j in 0..down {
                            for i in 0..across {
                                if settled[j * across + i] {
                                    continue;
                                }
                                let cols = cols_of(i);
                                let mut stop = false;
                                for ty in rows_of(j) {
                                    let at = (ty + border) * full + border + cols.start;
                                    let here = &estimate[at..at + cols.len()];
                                    let under =
                                        &floor[ty * tile + cols.start..ty * tile + cols.end];
                                    // A minimum, not a search for the
                                    // first one under: the row vectorizes,
                                    // and a block this size seldom stops.
                                    let worst = here
                                        .iter()
                                        .zip(under)
                                        .fold(f32::INFINITY, |m, (e, f)| m.min(e - f));
                                    if worst < 0.0 {
                                        stop = true;
                                        break;
                                    }
                                }
                                if stop {
                                    commit(rows, &estimate, i, j);
                                    settled[j * across + i] = true;
                                    left -= 1;
                                }
                            }
                        }
                        if left == 0 {
                            break;
                        }
                    }
                }
                for j in 0..down {
                    for i in 0..across {
                        if !settled[j * across + i] {
                            commit(rows, &estimate, i, j);
                        }
                    }
                }
            }
        });
    out
}

/// The context a tile carries around its edge for `half` taps each
/// side of the kernel and this many iterations: RawTherapee's sizes,
/// and past [`HALF_CAP`] (a merge's kernel) its 8 scaled with the
/// half-width, so a merge's tile carries as many of its sigmas of
/// context as its single frame's. Shared.
pub fn border_for(half: usize, iterations: usize) -> usize {
    if half <= 3 {
        if iterations <= 30 { 5 } else { 7 }
    } else if half <= HALF_CAP {
        8
    } else {
        (8 * half).div_ceil(HALF_CAP)
    }
}

/// The widest border [`border_for`] gives: a tile's at [`MOST_HALF`].
/// Shared.
pub const MOST_BORDER: usize = (8 * MOST_HALF).div_ceil(HALF_CAP);

/// One pass of a separable blur over a square tile, along its rows,
/// reads clamped at the edge.
fn blur_rows(src: &[f32], out: &mut [f32], size: usize, k: &[f32]) {
    let half = k.len() / 2;
    for (row, orow) in src.chunks_exact(size).zip(out.chunks_exact_mut(size)) {
        let clamped = |x: usize| {
            let mut acc = 0.0;
            for (i, &kv) in k.iter().enumerate() {
                let sx = (x + i).saturating_sub(half).min(size - 1);
                acc += kv * row[sx];
            }
            acc
        };
        let lo = half.min(size);
        let hi = size.saturating_sub(half).max(lo);
        for (x, o) in orow.iter_mut().enumerate().take(lo) {
            *o = clamped(x);
        }
        for (o, win) in orow[lo..hi].iter_mut().zip(row.windows(k.len())) {
            *o = k.iter().zip(win).map(|(a, b)| a * b).sum();
        }
        for (x, o) in orow.iter_mut().enumerate().skip(hi) {
            *o = clamped(x);
        }
    }
}

/// The other pass, down the columns: each output row is a weighted sum
/// of whole source rows.
fn blur_columns(src: &[f32], out: &mut [f32], size: usize, k: &[f32]) {
    let half = k.len() / 2;
    for (y, orow) in out.chunks_exact_mut(size).enumerate() {
        orow.fill(0.0);
        for (i, &kv) in k.iter().enumerate() {
            let sy = (y + i).saturating_sub(half).min(size - 1);
            let srow = &src[sy * size..(sy + 1) * size];
            for (o, s) in orow.iter_mut().zip(srow) {
                *o += kv * s;
            }
        }
    }
}

/// The taps of [`gaussian_blur`]'s kernel at `sigma`, from the center
/// out, normalized: three sigmas of them past the center. The capture mask uses sigma two.
pub fn blur_kernel(sigma: f32) -> Vec<f32> {
    let radius = (3.0 * sigma).ceil() as usize;
    let mut kernel: Vec<f32> = (0..=radius)
        .map(|i| (-(i as f32 * i as f32) / (2.0 * sigma * sigma)).exp())
        .collect();
    let norm = kernel[0] + 2.0 * kernel[1..].iter().sum::<f32>();
    for k in &mut kernel {
        *k /= norm;
    }
    kernel
}

/// Separable Gaussian blur, edges clamped.
pub(crate) fn gaussian_blur(data: &mut [f32], width: usize, height: usize, sigma: f32) {
    let kernel = blur_kernel(sigma);
    let radius = kernel.len() - 1;
    let taps = |i: isize, n: usize| i.clamp(0, n as isize - 1) as usize;

    // Both passes take the taps in the same order as a clamped index
    // would, so the sums are to the bit what the plain loop gave; what
    // changes is that the interior of a row never clamps, and the column
    // pass walks whole rows instead of a column at a time.
    let clamped = |src: &[f32], x: usize| {
        let mut acc = kernel[0] * src[x];
        for (k, &w) in kernel.iter().enumerate().skip(1) {
            let k = k as isize;
            acc += w * (src[taps(x as isize - k, width)] + src[taps(x as isize + k, width)]);
        }
        acc
    };

    let mut tmp = vec![0.0f32; width * height];
    tmp.par_chunks_mut(width)
        .zip(data.par_chunks(width))
        .for_each(|(dst, src)| {
            own_row(dst, |dst| {
                if width < 2 * radius + 1 {
                    for (x, d) in dst.iter_mut().enumerate() {
                        *d = clamped(src, x);
                    }
                    return;
                }
                for (x, d) in dst.iter_mut().enumerate().take(radius) {
                    *d = clamped(src, x);
                }
                for (d, win) in dst[radius..width - radius]
                    .iter_mut()
                    .zip(src.windows(2 * radius + 1))
                {
                    let mut acc = kernel[0] * win[radius];
                    for (k, &w) in kernel.iter().enumerate().skip(1) {
                        acc += w * (win[radius - k] + win[radius + k]);
                    }
                    *d = acc;
                }
                for (x, d) in dst.iter_mut().enumerate().skip(width - radius) {
                    *d = clamped(src, x);
                }
            })
        });
    data.par_chunks_mut(width).enumerate().for_each(|(y, dst)| {
        own_row(dst, |dst| {
            let row = |i: isize| {
                let r = taps(i, height);
                &tmp[r * width..r * width + width]
            };
            for (d, s) in dst.iter_mut().zip(row(y as isize)) {
                *d = kernel[0] * s;
            }
            for (k, &w) in kernel.iter().enumerate().skip(1) {
                let (above, below) = (row(y as isize - k as isize), row(y as isize + k as isize));
                for ((d, a), b) in dst.iter_mut().zip(above).zip(below) {
                    *d += w * (a + b);
                }
            }
        })
    });
}

#[inline(never)]
pub(crate) fn own_row<T, R>(row: &mut [T], f: impl FnOnce(&mut [T]) -> R) -> R {
    f(row)
}

/// Values a piece of a plane's sum. Large enough that a piece is worth
/// a task and the pieces' own sums are few (some 700 for a 45 MP
/// plane), small enough that a plane of a few megapixels still spreads
/// over the threads. Fixed, never taken from the thread count, since
/// where the pieces end is what the sum's last bit depends on.
pub const CHUNK: usize = 1 << 16;

/// The parts, folded into `init` in index order however the threads
/// made them. The order is fixed by the parts, so the result is.
pub fn in_order<P, A>(
    parts: impl IndexedParallelIterator<Item = P>,
    init: A,
    add: impl FnMut(A, P) -> A,
) -> A
where
    P: Send,
{
    parts.collect::<Vec<P>>().into_iter().fold(init, add)
}

/// The sum of `term` over `values` in double: pieces of [`CHUNK`]
/// summed in parallel, each in order, and the pieces' sums in order.
pub fn sum_f64<T: Sync>(values: &[T], term: impl Fn(&T) -> f64 + Sync) -> f64 {
    in_order(
        values
            .par_chunks(CHUNK)
            .map(|piece| piece.iter().map(&term).sum::<f64>()),
        0.0,
        |total, piece| total + piece,
    )
}
