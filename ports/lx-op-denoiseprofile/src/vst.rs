// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{Committed, Pixel, RGB};

pub(crate) type Matrix = [[f32; 3]; 3];

pub(crate) enum Transform {
    Legacy {
        a: Pixel,
        forward_offset: Pixel,
        inverse_offset: Pixel,
    },
    Rgb {
        wb: Pixel,
        forward_denom: Pixel,
        inverse_denom: Pixel,
    },
    Yuv {
        wb: Pixel,
        to_yuv: Matrix,
        to_rgb: Matrix,
        forward_scale: Pixel,
        inverse_scale: Pixel,
    },
}

pub(crate) struct Vst {
    pub(crate) transform: Transform,
    pub(crate) exponent: Pixel,
    pub(crate) inverse_exponent: Pixel,
    pub(crate) b: f32,
    pub(crate) bias: f32,
}

impl Vst {
    pub(crate) fn new(
        d: &Committed,
        scale: f32,
        temperature: [f32; 3],
        maximum: Pixel,
        wavelets: bool,
    ) -> Self {
        let use_yuv = wavelets && d.wavelet_color_mode != RGB;
        let mean = (temperature[0] + temperature[1] + temperature[2]) / 3.0;
        let mut wb = if !d.fix_anscombe_and_nlmeans_norm {
            let rb = if wavelets { 2.0 } else { 1.0 };
            [
                rb * maximum[0],
                maximum[1],
                rb * maximum[2],
                0.0 * maximum[3],
            ]
        } else if mean == 0.0 {
            [1.0; 4]
        } else if d.wb_adaptive_anscombe {
            [temperature[0], temperature[1], temperature[2], mean]
        } else {
            [mean; 4]
        };
        let p: Pixel = std::array::from_fn(|c| {
            if c == 3 {
                0.0
            } else {
                let log = (scale / wb[c]).ln();
                if wavelets {
                    (f64::from(d.shadows) + 0.1 * f64::from(log)).max(0.0) as f32
                } else {
                    (d.shadows + 0.1 * log).max(0.0)
                }
            }
        });
        // The shipped wavelet caller multiplies strength by in_scale before
        // the Y0U0V0 factor (libdenoiseprofile.dll, 0x278b78e89–0x278b78e92).
        let strength = (d.strength * scale) * if use_yuv { 2.5 } else { 1.0 };
        let exponent = p.map(|v| 1.0 - v / 2.0);
        let inverse_exponent = exponent.map(|v| 1.0 / v);
        let a = d.coefficients.a[1];
        let b = d.coefficients.b[1];
        let compensate_p = 0.05 * (f32::from_bits(0x403fba14) * d.shadows).exp();
        let root_a = (a * compensate_p).sqrt();
        let denom = p.map(|v| (2.0 - v) * root_a);
        let transform = if !d.use_new_vst {
            wb = wb.map(|v| v * strength);
            let mut aa = wb.map(|v| a * v);
            if wavelets {
                aa[3] = 0.0;
            }
            let variance: Pixel = std::array::from_fn(|c| {
                if c == 3 {
                    0.0
                } else {
                    let ratio = (b * wb[c]) / aa[c];
                    ratio * ratio
                }
            });
            let mut forward_offset = variance.map(|v| v + 3.0 / 8.0);
            let mut inverse_offset = variance.map(|v| v + 1.0 / 8.0);
            forward_offset[3] = 0.0;
            inverse_offset[3] = 0.0;
            Transform::Legacy {
                a: aa,
                forward_offset,
                inverse_offset,
            }
        } else if use_yuv {
            let (mut to_yuv, mut to_rgb) = matrices(wb);
            for value in to_yuv.iter_mut().flatten() {
                *value *= 1.0 / strength;
            }
            for value in to_rgb.iter_mut().flatten() {
                *value *= strength;
            }
            Transform::Yuv {
                wb: wb.map(|v| v * strength),
                to_yuv,
                to_rgb,
                forward_scale: denom.map(|v| 2.0 / v),
                inverse_scale: denom.map(|v| v / 4.0),
            }
        } else {
            let mut forward_denom = denom;
            let mut inverse_denom = denom.map(|v| 4.0 / v);
            forward_denom[3] = 1.0;
            inverse_denom[3] = 1.0;
            Transform::Rgb {
                wb: wb.map(|v| v * strength),
                forward_denom,
                inverse_denom,
            }
        };
        Self {
            transform,
            exponent,
            inverse_exponent,
            b,
            bias: (f64::from(d.bias) - 0.5 * f64::from(scale.ln())) as f32,
        }
    }

    pub(crate) fn forward(&self, input: Pixel) -> Pixel {
        match &self.transform {
            Transform::Legacy {
                a, forward_offset, ..
            } => {
                std::array::from_fn(|c| 2.0 * (input[c] / a[c] + forward_offset[c]).max(0.0).sqrt())
            }
            Transform::Rgb {
                wb, forward_denom, ..
            } => std::array::from_fn(|c| {
                let scaled = (input[c] / wb[c] + self.b).max(0.0);
                2.0 * scaled.powf(self.exponent[c]) / forward_denom[c]
            }),
            Transform::Yuv {
                to_yuv,
                forward_scale,
                ..
            } => {
                let rgb = std::array::from_fn(|c| {
                    (input[c] + self.b).max(0.0).powf(self.exponent[c]) * forward_scale[c]
                });
                apply(to_yuv, rgb, true)
            }
        }
    }

    pub(crate) fn inverse(&self, pixel: Pixel) -> Pixel {
        match &self.transform {
            Transform::Legacy {
                a, inverse_offset, ..
            } => std::array::from_fn(|c| {
                let x = pixel[c];
                let x2 = x * x;
                let root = 1.5_f32.sqrt();
                if x < 0.5 {
                    0.0
                } else {
                    // The shipped backtransform worker groups the correction pairs.
                    let quadratic = (0.25 * root / x - inverse_offset[c]) + 0.25 * x2;
                    let correction = (5.0 / 8.0 * root) / (x * x2) - (11.0 / 8.0) / x2;
                    a[c] * (quadratic + correction)
                }
            }),
            Transform::Rgb {
                wb, inverse_denom, ..
            } => std::array::from_fn(|c| {
                let x = pixel[c].max(0.0);
                let z = (x + (x * x + self.bias).max(0.0).sqrt()) * (1.0 / inverse_denom[c]);
                wb[c] * (z.powf(self.inverse_exponent[c]) - self.b)
            }),
            Transform::Yuv {
                wb,
                to_rgb,
                inverse_scale,
                ..
            } => {
                let rgb = apply(to_rgb, pixel, false);
                std::array::from_fn(|c| {
                    let x = rgb[c].max(0.0);
                    let bias_wb = if c == 3 { 0.0 } else { self.bias * wb[c] };
                    let z = (x + (x * x + bias_wb).max(0.0).sqrt()) * inverse_scale[c];
                    z.powf(self.inverse_exponent[c]) - self.b
                })
            }
        }
    }
}

fn apply(matrix: &Matrix, pixel: Pixel, forward: bool) -> Pixel {
    let mut out = [0.0; 4];
    for (out, row) in out.iter_mut().zip(matrix) {
        let [r, g, b] = std::array::from_fn(|c| pixel[c] * row[c]);
        // The forward and inverse OpenMP workers use different add trees.
        *out = if forward { (b + g) + r } else { (g + r) + b };
    }
    out
}

fn inverse(m: &Matrix) -> Option<Matrix> {
    let [r, g, b] = *m;
    let adj = [
        [
            g[1] * b[2] - g[2] * b[1],
            -r[1] * b[2] + r[2] * b[1],
            r[1] * g[2] - r[2] * g[1],
        ],
        [
            -g[0] * b[2] + g[2] * b[0],
            r[0] * b[2] - r[2] * b[0],
            -r[0] * g[2] + r[2] * g[0],
        ],
        [
            g[0] * b[1] - g[1] * b[0],
            -r[0] * b[1] + r[1] * b[0],
            r[0] * g[1] - r[1] * g[0],
        ],
    ];
    let det = r[0] * adj[0][0] + r[1] * adj[1][0] + r[2] * adj[2][0];
    if det == 0.0 {
        return None;
    }
    Some(adj.map(|row| row.map(|v| (1.0 / det) * v)))
}

fn matrices(wb: Pixel) -> (Matrix, Matrix) {
    let [r, g, b, _] = wb;
    let sum_inv = (1.0 / r + 1.0 / g + 1.0 / b) * 3.0_f32.sqrt();
    let (r2, g2, b2) = (r * r, g * g, b * b);
    let inv_std_u = 1.0 / ((b2 + r2) * 0.25).sqrt();
    let inv_std_v = 1.0 / ((g2 * 0.25 + r2 * 0.0625) + b2 * 0.0625).sqrt();
    let mut forward = [
        [sum_inv / r, sum_inv / g, sum_inv / b],
        [0.5 * inv_std_u, 0.0 * inv_std_u, -0.5 * inv_std_u],
        [0.25 * inv_std_v, -0.5 * inv_std_v, 0.25 * inv_std_v],
    ];
    let reverse = inverse(&forward).unwrap_or_else(|| {
        let std_y = ((1.0 / 9.0) * (r * r + g * g + b * b)).sqrt();
        forward[0] = [1.0 / (3.0 * std_y); 3];
        inverse(&forward).unwrap_or([[0.0; 3]; 3])
    });
    (forward, reverse)
}
