//! Contrast equalizer from darktable 5.6.2 (iop/atrous.c, common/eaw.c
//! and common/curve_tools.c). Copyright darktable developers.
//! SPDX-License-Identifier: GPL-3.0-or-later

mod fused;
pub use fused::Scratch;
mod lightness;
pub use lightness::{process_lightness, process_uniform_l, LightnessScratch};

pub const BANDS: usize = 6;
const CURVES: usize = 5;
const MAX_SCALES: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub octaves: i32,
    pub x: [[f32; BANDS]; CURVES],
    pub y: [[f32; BANDS]; CURVES],
    pub mix: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            octaves: 3,
            x: [std::array::from_fn(|i| i as f32 / 5.0); CURVES],
            y: [
                [0.5; BANDS],
                [0.5; BANDS],
                [0.5; BANDS],
                [0.0; BANDS],
                [0.0; BANDS],
            ],
            mix: 1.0,
        }
    }
}

impl Params {
    pub fn from_history(version: u32, bytes: &[u8]) -> Option<Self> {
        if !matches!((version, bytes.len()), (1, 244) | (2, 248)) {
            return None;
        }
        let mut words = bytes
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let octaves = words.next()? as i32;
        let mut curves = || {
            std::array::from_fn(|_| std::array::from_fn(|_| f32::from_bits(words.next().unwrap())))
        };
        let x = curves();
        let y = curves();
        let mix = words.next().map_or(1.0, f32::from_bits);
        Some(Self { octaves, x, y, mix })
    }
}

struct Curve {
    x: [f32; BANDS],
    y: [f32; BANDS],
    tangent: Option<[f32; BANDS]>,
}

impl Curve {
    fn new(x: [f32; BANDS], y: [f32; BANDS]) -> Self {
        let tangent = x.windows(2).all(|w| w[1] > w[0]).then(|| {
            std::array::from_fn(|i: usize| {
                let a = i.saturating_sub(1);
                let b = (i + 1).min(BANDS - 1);
                (y[b] - y[a]) / (x[b] - x[a])
            })
        });
        Self { x, y, tangent }
    }

    fn sample(&self, t: f32) -> f32 {
        let Some(m) = self.tangent else { return 0.0 };
        let i = (0..BANDS - 2)
            .find(|&i| t < self.x[i + 1])
            .unwrap_or(BANDS - 2);
        let h = self.x[i + 1] - self.x[i];
        let d = (t - self.x[i]) / h;
        let d2 = d * d;
        let d3 = d * d2;
        let (d, d2, d3) = (f64::from(d), f64::from(d2), f64::from(d3));
        let h00 = (2.0 * d3 - 3.0 * d2 + 1.0) as f32;
        let h10 = (d + d3 - 2.0 * d2) as f32;
        let h01 = (-2.0 * d3 + 3.0 * d2) as f32;
        let h11 = (d3 - d2) as f32;
        // The shipped curve_tools object groups the endpoint and tangent terms.
        let value = (h10 * m[i] + h11 * m[i + 1]) * h + (h00 * self.y[i] + h01 * self.y[i + 1]);
        value.max(0.0).min(1.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Band {
    pub boost: [f32; 4],
    pub threshold: [f32; 4],
    pub sharpness: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub full_width: usize,
    pub full_height: usize,
    pub scale: f32,
    pub input_scale: f32,
}

#[cfg(target_os = "linux")]
fn log2(value: f32) -> f32 {
    value.log2()
}

#[cfg(not(target_os = "linux"))]
fn log2(value: f32) -> f32 {
    value.ln() * std::f32::consts::LOG2_E
}

pub fn bands(params: &Params, frame: Frame) -> Vec<Band> {
    let defaults = Params::default();
    let mix = |p: f32, default: f32| (p + (params.mix - 1.0) * (p - default)).max(0.0).min(1.0);
    let curves: [Curve; CURVES] = std::array::from_fn(|i| {
        Curve::new(
            std::array::from_fn(|j| mix(params.x[i][j], defaults.x[i][j])),
            std::array::from_fn(|j| mix(params.y[i][j], defaults.y[i][j])),
        )
    });
    let support =
        (frame.full_width.max(frame.full_height) as f32 * frame.input_scale * 0.2).min(513.0);
    let support_log = (support - 1.0) * 0.5;
    #[cfg(target_os = "linux")]
    let inverse_i0 = 1.0 / support_log.log2();
    #[cfg(not(target_os = "linux"))]
    let inverse_i0 = if support == 513.0 {
        1.0 / 8.0
    } else {
        // The shipped get_scales rounds the reciprocal of logf before
        // multiplying by ln(2). A single division changes the wavelet gains.
        (1.0 / support_log.ln()) * std::f32::consts::LN_2
    };
    let inverse_scale = (1.0 / frame.scale) * frame.input_scale;
    let roi_limit = (log2(frame.width.min(frame.height) as f32).floor() as i32).saturating_sub(2);
    let mut bands = Vec::with_capacity(MAX_SCALES);
    for i in 0..(roi_limit.max(0) as usize).min(MAX_SCALES) {
        let support_in = (2 * (2 << i) + 1) as f32 * inverse_scale;
        let i_in = log2((support_in - 1.0) * 0.5) - 0.5;
        // The s4 build uses a reciprocal hoisted out of the scale loop.
        let t = 1.0 - i_in * inverse_i0;
        if t < 0.0 {
            break;
        }
        let luma = 2.0 * curves[0].sample(t);
        let chroma = 2.0 * curves[1].sample(t);
        let power = 2.0_f32.powf(-7.0 * (1.0 - t));
        let tl = power * 10.0 * curves[3].sample(t);
        let tc = power * 20.0 * curves[4].sample(t);
        bands.push(Band {
            boost: [luma * luma, chroma * chroma, chroma * chroma, luma * luma],
            threshold: [tl, tc, tc, tl],
            sharpness: 0.0025 * curves[2].sample(t),
        });
    }
    bands
}

/// Approximate exponential used by the shipped CPU's four-lane EAW kernel.
/// The out-of-range conversion follows cvttps2dq on the shipped x86 build.
fn weight_exp(x: f32) -> f32 {
    let scaled = x * (0x402d_f854_i32 - 0x3f80_0000) as f32;
    let integer = if scaled >= -2147483648.0 && scaled < 2147483648.0 {
        scaled as i32
    } else {
        i32::MIN
    };
    f32::from_bits(integer.wrapping_add(0x3f80_0000).max(0) as u32)
}

pub fn process(input: &[f32], output: &mut [f32], params: &Params, frame: Frame) {
    process_with_scratch(input, output, params, frame, &mut Scratch::default());
}

/// Reuse the two coarse planes across consecutive calls.
pub fn process_with_scratch(
    input: &[f32],
    output: &mut [f32],
    params: &Params,
    frame: Frame,
    scratch: &mut Scratch,
) {
    fused::filter::<4>(input, output, params, frame, scratch, None);
}

#[cfg(test)]
fn decompose(
    center: [f32; 4],
    input: &[f32],
    frame: Frame,
    x: usize,
    y: usize,
    step: usize,
    sharp: f32,
) -> [f32; 4] {
    const TAP: [f32; 5] = [1.0, 4.0, 6.0, 4.0, 1.0];
    let mut sum = [0.0; 4];
    let mut weights = [0.0; 4];
    for (j, wy) in TAP.into_iter().enumerate() {
        let sy = (y + j * step)
            .saturating_sub(2 * step)
            .min(frame.height - 1);
        for (i, wx) in TAP.into_iter().enumerate() {
            let sx = (x + i * step).saturating_sub(2 * step).min(frame.width - 1);
            let p = &input[(sy * frame.width + sx) * 4..][..4];
            let sq: [f32; 4] = std::array::from_fn(|c| {
                let d = center[c] - p[c];
                d * d
            });
            let chroma_weight = weight_exp(-sharp * (sq[1] + sq[2]));
            let weight = [
                weight_exp((-0.5 * sharp) * (sq[0] + sq[0])),
                chroma_weight,
                chroma_weight,
                weight_exp(0.0 * (sq[3] + sq[3])),
            ];
            let tap = wy * wx * (1.0 / 256.0);
            for c in 0..4 {
                let w = tap * weight[c];
                weights[c] += w;
                sum[c] += w * p[c];
            }
        }
    }
    std::array::from_fn(|c| sum[c] / weights[c])
}

#[cfg(test)]
fn reference(input: &[f32], output: &mut [f32], params: &Params, frame: Frame) {
    assert_eq!(input.len(), frame.width * frame.height * 4);
    assert_eq!(input.len(), output.len());
    let bands = bands(params, frame);
    output.fill(0.0);
    let mut coarse = vec![0.0; input.len()];
    let mut previous = Vec::new();
    for (i, band) in bands.iter().enumerate() {
        let src = if i == 0 { input } else { &previous };
        lx_par::par_bands_mut(&mut coarse, frame.width * 4, 16, |row, rows| {
            for (j, dest) in rows.chunks_exact_mut(4).enumerate() {
                let x = j % frame.width;
                let y = row + j / frame.width;
                let center = src[(y * frame.width + x) * 4..][..4].try_into().unwrap();
                dest.copy_from_slice(&decompose(center, src, frame, x, y, 1 << i, band.sharpness));
            }
        });
        lx_par::par_bands_mut(output, 4, 1024, |start, pixels| {
            for (j, out) in pixels.chunks_exact_mut(4).enumerate() {
                let k = (start + j) * 4;
                for c in 0..4 {
                    let detail = src[k + c] - coarse[k + c];
                    let amount = (detail + band.threshold[c]).min(0.0)
                        + (detail - band.threshold[c]).max(0.0);
                    out[c] += band.boost[c] * amount;
                }
            }
        });
        std::mem::swap(&mut previous, &mut coarse);
        if i == 0 && bands.len() > 1 {
            coarse.resize(input.len(), 0.0);
        }
    }
    let residue = if bands.is_empty() { input } else { &previous };
    lx_par::par_bands_mut(output, 1, 4096, |start, values| {
        for (out, base) in values.iter_mut().zip(&residue[start..]) {
            *out += *base;
        }
    });
}

#[test]
fn fused_matches_scalar_by_bits() {
    let mut scratch = Scratch::default();
    let mut params = Params::default();
    params.y[0][2] = 0.7;
    params.y[1][4] = 0.2;
    params.y[3][3] = 0.1;
    params.y[4][5] = 0.25;
    for (width, height) in [(129, 101), (5, 3), (1, 1), (8, 8), (65, 64)] {
        let frame = Frame {
            width,
            height,
            full_width: 6032,
            full_height: 4032,
            scale: 1.,
            input_scale: 1.,
        };
        let mut input: Vec<_> = (0..width * height * 4)
            .map(|i| (i % 197) as f32 * 0.4 - 27.)
            .collect();
        input[0] = -0.;
        input[1] = f32::NAN;
        if width >= 8 {
            input[28] = f32::NAN;
            input[31] = -0.;
        }
        let mut expected = vec![0.; input.len()];
        reference(&input, &mut expected, &params, frame);
        let mut actual = vec![f32::NAN; input.len()];
        process_with_scratch(&input, &mut actual, &params, frame, &mut scratch);
        for (i, (a, b)) in actual.iter().zip(&expected).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "{width}x{height} sample {i}");
        }
    }
}
