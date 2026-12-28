// SPDX-License-Identifier: GPL-3.0-or-later
use rayon::prelude::*;

use crate::{BANDS, Committed, NLM, NLM_AUTO, Pixel, RGB, WAVELETS, WAVELETS_AUTO, vst::Vst};

#[derive(Clone, Copy, Debug, Default)]
pub enum PipeKind {
    #[default]
    Export,
    Fast,
    Preview,
    Thumbnail,
    Canvas {
        late_scaling: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub width: usize,
    pub height: usize,
    pub full_width: usize,
    pub full_height: usize,
    pub roi_scale: f32,
    pub input_scale: f32,
    pub pipe: PipeKind,
    pub temperature: [f32; 3],
    pub processed_maximum: Pixel,
}

impl Geometry {
    pub fn full_frame(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            full_width: width,
            full_height: height,
            roi_scale: 1.0,
            input_scale: 1.0,
            pipe: PipeKind::Export,
            temperature: [0.0; 3],
            processed_maximum: [1.0; 4],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiling {
    pub overlap: usize,
    pub cpu_factor: f32,
    pub opencl_factor: f32,
}

/// The overlap and memory factors advertised by the darktable module.
pub fn tiling(d: &Committed, g: Geometry) -> Tiling {
    if matches!(d.mode, NLM | NLM_AUTO) {
        let scale = nlm_scale(g);
        let radius = (d.radius * scale).ceil() as usize;
        let search = (d.nbhood * scale).ceil();
        let k = f64::from(search);
        let scatter = (f64::from(d.scattering) * (k * k * k + 7.0 * k * k.sqrt()) / 6.0) as f32;
        Tiling {
            overlap: radius + search as usize + scatter.ceil() as usize,
            cpu_factor: 2.25,
            opencl_factor: 5.0,
        }
    } else {
        let bands = levels(g);
        Tiling {
            overlap: 1 << bands,
            cpu_factor: 5.0,
            opencl_factor: 3.5 + bands as f32,
        }
    }
}

fn nlm_scale(g: Geometry) -> f32 {
    (g.roi_scale.min(2.0) / g.input_scale.max(1.0)).min(1.0)
}

/// CPU denoise for equal input and output ROIs. Variance mode copies through
/// in headless operation. Wavelet statistics use a fixed reduction traversal.
pub fn process(d: &Committed, g: Geometry, input: &[Pixel], output: &mut [Pixel]) {
    assert_eq!(g.width.checked_mul(g.height), Some(input.len()));
    assert_eq!(input.len(), output.len());
    if input.is_empty() {
        return;
    }
    match d.mode {
        NLM | NLM_AUTO => nlm(d, g, input, output),
        WAVELETS | WAVELETS_AUTO => wavelets(d, g, input, output),
        _ => output.copy_from_slice(input),
    }
}

fn log2_dt(x: f32) -> f32 {
    x.ln() / 2_f32.ln()
}

pub(crate) fn levels(g: Geometry) -> usize {
    let in_scale = (g.roi_scale / g.input_scale).min(1.0);
    let supp0 = (g.full_height.max(g.full_width) as f32 * g.input_scale * 0.2)
        .min((2 * (2 << (BANDS - 1)) + 1) as f32);
    let i0 = log2_dt((supp0 - 1.0) * 0.5);
    (0..BANDS)
        .find(|&band| {
            let supp = (2 * (2 << band) + 1) as f32;
            let supp_in = supp * (1.0 / in_scale);
            let i_in = log2_dt((supp_in - 1.0) * 0.5) - 1.0;
            1.0 - (i_in + 0.5) / i0 < 0.0
        })
        .unwrap_or(BANDS)
}

fn wavelets(d: &Committed, g: Geometry, input: &[Pixel], output: &mut [Pixel]) {
    let bands = levels(g);
    if bands == 0 || g.width.min(g.height) < (1 << bands) {
        output.copy_from_slice(input);
        return;
    }
    let scale = (g.roi_scale / g.input_scale).min(1.0);
    let vst = Vst::new(d, scale, g.temperature, g.processed_maximum, true);
    let mut current: Vec<_> = input.par_iter().map(|&p| vst.forward(p)).collect();
    let mut coarse = vec![[0.0; 4]; input.len()];
    let mut detail = coarse.clone();
    output.fill([0.0; 4]);
    for band in 0..bands {
        let (variance, inv_variance) = band_variance(band);
        let stride = 1 << band;
        coarse
            .par_chunks_mut(g.width)
            .zip(detail.par_chunks_mut(g.width))
            .enumerate()
            .for_each(|(y, (coarse_row, detail_row))| {
                for (x, (coarse, detail)) in coarse_row.iter_mut().zip(detail_row).enumerate() {
                    let center = current[y * g.width + x];
                    *coarse = eaw_pixel(&current, g, x, y, stride, inv_variance);
                    *detail = std::array::from_fn(|c| center[c] - coarse[c]);
                }
            });
        // Visit the interleaved rows in serial oracle order. The sum does
        // not depend on how Rayon schedules the pixel loops.
        let mut sum = [0.0; 4];
        for start in 0..stride {
            for row in (start..g.height).step_by(stride) {
                for value in &detail[row * g.width..(row + 1) * g.width] {
                    for c in 0..4 {
                        sum[c] += value[c] * value[c];
                    }
                }
            }
        }
        let threshold = thresholds(d, bands - band - 1, variance, input.len(), sum);
        output
            .par_iter_mut()
            .zip(&detail)
            .for_each(|(out, detail)| {
                for c in 0..4 {
                    let amount =
                        (detail[c] + threshold[c]).min(0.0) + (detail[c] - threshold[c]).max(0.0);
                    out[c] += amount;
                }
            });
        std::mem::swap(&mut current, &mut coarse);
    }
    output
        .par_iter_mut()
        .zip(current)
        .for_each(|(out, coarse)| {
            *out = vst.inverse(std::array::from_fn(|c| out[c] + coarse[c]));
        });
}

fn eaw_pixel(
    input: &[Pixel],
    g: Geometry,
    x: usize,
    y: usize,
    stride: usize,
    inv_variance: f32,
) -> Pixel {
    let center = input[y * g.width + x];
    let kernel = [1.0, 4.0, 6.0, 4.0, 1.0];
    let indices = |position: usize, size: usize| {
        std::array::from_fn::<_, 5, _>(|tap| {
            (position as isize + (tap as isize - 2) * stride as isize).clamp(0, size as isize - 1)
                as usize
        })
    };
    let columns = indices(x, g.width);
    let rows = indices(y, g.height);
    let mut weight = 0.0;
    let mut sum = [0.0; 4];
    for (&y, ky) in rows.iter().zip(kernel) {
        let mut row_weights = [0.0; 5];
        let mut row_values = [[0.0; 4]; 5];
        for (tap, (&x, kx)) in columns.iter().zip(kernel).enumerate() {
            let neighbor = input[y * g.width + x];
            let dist = squared_difference(center, neighbor);
            let exponent = ((dist * inv_variance) * 0.02 - 9.0).max(0.0);
            let bits = (0x3f800000_u32 as f32 + exponent * -8388608.0) as u32;
            let w = (kx * ky / 256.0) * f32::from_bits(if bits >= 0x800000 { bits } else { 0 });
            // The shipped worker flushes subnormal products after applying
            // the filter coefficient. A zero weight times infinite alpha
            // propagates NaN through the coarse band.
            let w = if w < f32::MIN_POSITIVE { 0.0 } else { w };
            row_weights[tap] = w;
            row_values[tap] = neighbor.map(|v| w * v);
        }
        // The shipped worker unrolls each 5-tap row into pairs.
        let [a, b, c, d, e] = row_weights;
        weight += ((a + b) + e) + (c + d);
        for (channel, lane) in sum.iter_mut().enumerate() {
            let [a, b, c, d, e] = row_values.map(|v| v[channel]);
            *lane += (e + (a + b)) + (c + d);
        }
    }
    sum.map(|v| v / weight)
}

fn thresholds(d: &Committed, anchor: usize, variance: f32, count: usize, sum: Pixel) -> Pixel {
    let inv_count = 1.0 / (count as f32 - 1.0);
    let adjust = band_adjustment(d, anchor);
    std::array::from_fn(|c| {
        if c == 3 {
            return 0.0;
        }
        let std_x = (sum[c] * inv_count - variance).max(1.0e-6).sqrt();
        adjust[c] * variance / std_x
    })
}

pub(crate) fn band_variance(band: usize) -> (f32, f32) {
    // GCC folded powf(varf, band)^2 and its reciprocal into separate expf calls
    // with opposite constants in process_wavelets.
    let log_variance = f32::from_bits(0xbfa5f9b0) * band as f32;
    (log_variance.exp(), (-log_variance).exp())
}

pub(crate) fn band_adjustment(d: &Committed, anchor: usize) -> Pixel {
    let force_squared = |curve: usize| {
        let value = d.force[curve][anchor];
        value * value
    };
    std::array::from_fn(|c| {
        if c == 3 {
            0.0
        } else if d.wavelet_color_mode == RGB {
            (32.0 * (force_squared(0) * 4.0)) * force_squared(c + 1)
        } else {
            32.0 * force_squared(if c == 0 { 4 } else { 5 })
        }
    })
}

fn squared_channels(a: Pixel, b: Pixel) -> [f32; 3] {
    std::array::from_fn(|c| {
        let diff = a[c] - b[c];
        diff * diff
    })
}

fn squared_difference(a: Pixel, b: Pixel) -> f32 {
    let [r, g, b] = squared_channels(a, b);
    r + g + b
}

fn slice_height(height: usize) -> usize {
    if height % 60 == 0 {
        return 60;
    }
    let mut best_remainder = height % 60;
    let mut best_height = 60;
    for offset in 1..10 {
        for rows in [60 + offset, 60 - offset] {
            let remainder = height % rows;
            if remainder == 0 {
                return rows;
            }
            if remainder > best_remainder {
                best_remainder = remainder;
                best_height = rows;
            }
        }
    }
    best_height
}

fn slice_width(width: usize) -> usize {
    let mut chunk = 72;
    for _ in 0..2 {
        let remainder = width % chunk;
        if remainder < 36 && width % (chunk - 4) > remainder {
            chunk -= 4;
        } else {
            break;
        }
    }
    chunk
}

fn scatter(scale: f32, scattering: f32, primary: i32, other: i32) -> i32 {
    let abs = f64::from(primary.abs());
    (f64::from(scale)
        * ((abs * abs * abs + 7.0 * abs * f64::from(other.abs()).sqrt())
            * f64::from(primary.signum())
            * f64::from(scattering)
            / 6.0
            + f64::from(primary))) as i32
}

pub(crate) struct NlmSearch {
    pub scale: f32,
    pub radius: i32,
    pub offsets: Vec<[i32; 2]>,
    pub center: f32,
    pub center_norm: f32,
    pub sharpness: f32,
}

pub(crate) fn nlm_search(d: &Committed, g: Geometry) -> NlmSearch {
    let scale = nlm_scale(g);
    let radius = (d.radius * scale).ceil() as i32;
    let mut search = d.nbhood as i32;
    let mut scattering = d.scattering;
    let support = |k: i32| f64::from(k.pow(3)) + 7.0 * f64::from(k) * f64::from(k).sqrt();
    let max_offset = (support(search) * f64::from(scattering) / 6.0 + f64::from(search)) as i32;
    let reduced_search = match g.pipe {
        PipeKind::Fast | PipeKind::Preview | PipeKind::Thumbnail => search.min(3),
        PipeKind::Canvas {
            late_scaling: false,
        } => (search.min(4) as f32).max(search as f32 * scale) as i32,
        _ => search,
    };
    if matches!(
        g.pipe,
        PipeKind::Fast
            | PipeKind::Preview
            | PipeKind::Thumbnail
            | PipeKind::Canvas {
                late_scaling: false
            }
    ) && reduced_search > 0
    {
        search = reduced_search;
        scattering = (f64::from(max_offset - search) * 6.0 / support(search)) as f32;
    }
    let offsets = (-search..=search)
        .flat_map(|r| {
            (-search..=search).map(move |c| {
                [
                    scatter(scale, scattering, r, c),
                    scatter(scale, scattering, c, r),
                ]
            })
        })
        .collect();
    let diameter = 2 * radius + 1;
    let area = diameter as f32 * diameter as f32;
    let center = d.central_pixel_weight * scale;
    NlmSearch {
        scale,
        radius,
        offsets,
        center,
        center_norm: center * area,
        sharpness: if d.fix_anscombe_and_nlmeans_norm {
            0.045 / area
        } else {
            0.015 / diameter as f32
        },
    }
}

fn nlm(d: &Committed, g: Geometry, input: &[Pixel], output: &mut [Pixel]) {
    let search = nlm_search(d, g);
    let vst = Vst::new(d, search.scale, g.temperature, g.processed_maximum, false);
    let input: Vec<_> = input.par_iter().map(|&v| vst.forward(v)).collect();
    let filter = Nlm {
        input: &input,
        width: g.width as i32,
        height: g.height as i32,
        radius: search.radius,
        offsets: &search.offsets,
        center: search.center,
        center_norm: search.center_norm,
        sharpness: search.sharpness,
    };
    output
        .par_chunks_mut(slice_height(g.height) * g.width)
        .enumerate()
        .for_each(|(strip, buffer)| {
            let top = strip * slice_height(g.height);
            let bottom = top + buffer.len() / g.width;
            buffer.fill([0.0; 4]);
            let columns = slice_width(g.width);
            for left in (0..g.width).step_by(columns) {
                filter.accumulate(
                    buffer,
                    top as i32,
                    bottom as i32,
                    left as i32,
                    (left + columns).min(g.width) as i32,
                );
            }
            for value in buffer {
                for c in 0..4 {
                    value[c] /= value[3];
                }
                *value = vst.inverse(*value);
            }
        });
}

struct Nlm<'a> {
    input: &'a [Pixel],
    width: i32,
    height: i32,
    radius: i32,
    offsets: &'a [[i32; 2]],
    center: f32,
    center_norm: f32,
    sharpness: f32,
}

impl Nlm<'_> {
    fn accumulate(&self, buffer: &mut [Pixel], top: i32, bottom: i32, left: i32, right: i32) {
        let radius = self.radius;
        let scratch_start = left - radius - 1;
        let mut scratch = vec![0.0_f32; (right + radius - scratch_start) as usize];
        let column = |x| (x - scratch_start) as usize;
        let pixel = |y, x| self.input[(y * self.width + x) as usize];

        for &[dy, dx] in self.offsets {
            let row_min = top.max(0).max(-dy);
            let row_max = bottom.min(self.height - 0.max(dy));
            let col_min = left.max(-dx);
            let col_max = right.min(self.width - dx);
            if row_min >= row_max || col_min >= col_max {
                continue;
            }
            let row_top = row_min.max(radius).max(radius - dy);
            let row_bot = row_max.min(self.height - 1 - radius.max(radius + dy));
            let first_col = left - radius.min(left).min(left + dx);
            let last_col = right + radius.min(self.width - right).min(self.width - right - dx);
            let first_row = row_min - radius.min(row_min).min(row_min + dy);
            let last_row = row_min
                + radius
                    .min(self.height - 1 - row_min)
                    .min(self.height - 1 - row_min - dy);
            let diff = |y, x| squared_channels(pixel(y, x), pixel(y + dy, x + dx));
            scratch.fill(0.0);
            // In the shipped worker the blue term combines with the
            // rolling column total before the red and green pair is added.
            for x in first_col..last_col {
                for y in first_row..=last_row {
                    let [r, g, b] = diff(y, x);
                    let sum = &mut scratch[column(x)];
                    *sum = (r + g) + (b + *sum);
                }
            }
            for y in row_min..row_max {
                let initial =
                    &scratch[column(col_min - radius)..column((col_min + radius).min(col_max))];
                // The shipped SSE loop reduces (lane 0 + lane 2) and
                // (lane 1 + lane 3) before adding the scalar tail.
                let mut groups = initial.chunks_exact(4);
                let mut lanes = [0.0; 4];
                for group in &mut groups {
                    for (sum, &value) in lanes.iter_mut().zip(group) {
                        *sum += value;
                    }
                }
                let [a, b, c, d] = lanes;
                let mut distortion = (a + c) + (b + d);
                for &value in groups.remainder() {
                    distortion += value;
                }
                for x in col_min..col_max {
                    distortion += scratch[column(x + radius)] - scratch[column(x - radius - 1)];
                    let neighbor = pixel(y + dy, x + dx);
                    let exponent = if self.center < 0.0 {
                        distortion * self.sharpness
                    } else {
                        let [r, g, b] = squared_channels(pixel(y, x), neighbor);
                        // The shipped worker adds the blue contribution to distortion first.
                        let rg = r * self.center_norm + g * self.center_norm;
                        let bd = b * self.center_norm + distortion;
                        let dissimilarity = (bd + rg) / (1.0 + self.center);
                        (dissimilarity * self.sharpness - 2.0).max(0.0)
                    };
                    let bits = 0x3f800000_i32.wrapping_add((exponent * -8388608.0) as i32);
                    let weight = f32::from_bits(if bits >= 0x800000 { bits as u32 } else { 0 });
                    let out = &mut buffer[((y - top) * self.width + x) as usize];
                    for c in 0..3 {
                        out[c] += neighbor[c] * weight;
                    }
                    out[3] += weight;
                }
                for x in first_col..last_col {
                    if y < row_top.min(row_bot) {
                        let [r, g, b] = diff(y + 1 + radius, x);
                        let sum = &mut scratch[column(x)];
                        *sum = (r + g) + (b + *sum);
                    } else if y < row_bot {
                        let added = squared_channels(
                            pixel(y + 1 + radius, x),
                            pixel(y + 1 + radius + dy, x + dx),
                        );
                        let removed =
                            squared_channels(pixel(y - radius, x), pixel(y - radius + dy, x + dx));
                        let [r, g, b] = std::array::from_fn(|c| added[c] - removed[c]);
                        let sum = &mut scratch[column(x)];
                        *sum = (r + g) + (b + *sum);
                    } else if y >= row_top && y + 1 < row_max {
                        let [r, g, b] = diff(y - radius, x);
                        let sum = &mut scratch[column(x)];
                        *sum = (*sum - b) - (r + g);
                    }
                }
            }
        }
    }
}
mod preview;
pub use preview::{Statistics, WaveletWork};
