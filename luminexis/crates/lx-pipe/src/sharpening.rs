//! Lightroom-style sharpening at the RGBA-layout Lab stage boundary.

use lx_op_sharpen::capture;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sharpening {
    pub amount: f32,
    pub radius: f32,
    pub detail: f32,
    pub masking: f32,
}

impl Default for Sharpening {
    fn default() -> Self {
        Self {
            amount: 0.0,
            radius: 1.0,
            detail: 0.0,
            masking: 0.0,
        }
    }
}

/// Each preview is a neutral Lab image at the input resolution.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Output {
    #[default]
    Image,
    Amount,
    Radius,
    Detail,
    Masking,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Committed {
    pub(crate) usm: lx_op_sharpen::Params,
    pub(crate) capture: capture::SharpenOptions,
    pub(crate) detail: f32,
    pub(crate) masking: f32,
}

impl Sharpening {
    pub(crate) fn commit(self, scale: f32) -> Committed {
        fn bounded(value: f32, min: f32, max: f32, default: f32) -> f32 {
            if value.is_finite() {
                value.clamp(min, max)
            } else {
                default
            }
        }
        let radius = bounded(self.radius, 0.5, 3.0, 1.0);
        Committed {
            usm: lx_op_sharpen::Params {
                radius,
                amount: bounded(self.amount, 0.0, 150.0, 0.0) / 100.0,
                threshold: lx_op_sharpen::Params::default().threshold,
            },
            capture: capture::SharpenOptions {
                radius: capture::Radius::Fixed(radius * scale),
                contrast: capture::Threshold::Fixed(0.0),
                ..Default::default()
            },
            detail: bounded(self.detail, 0.0, 100.0, 0.0) / 100.0,
            masking: bounded(self.masking, 0.0, 100.0, 0.0) / 100.0,
        }
    }

    /// Render the selected output. Supply an optional Scharr plane already
    /// registered to these pixels, or derive it from this frame's luminance.
    /// `scale` is processing pixels per full-resolution image pixel.
    pub fn render(
        self,
        lab: &[f32],
        width: usize,
        height: usize,
        scale: f32,
        output: Output,
        scharr: Option<&[f32]>,
    ) -> Vec<f32> {
        validate(lab, width, height, scale, scharr);
        let p = self.commit(scale);
        if output == Output::Image && p.usm.amount == 0.0 {
            return lab.to_vec();
        }
        let mask = if p.usm.amount != 0.0 || output == Output::Masking {
            p.mask(lab, width, height, scharr)
        } else {
            None
        };
        let usm = p.needs_usm(output).then(|| {
            let mut sharpened = lab.to_vec();
            lx_op_sharpen::process(
                &lx_op_sharpen::commit(&p.usm),
                lab,
                width,
                height,
                scale,
                1.0,
                &mut sharpened,
            );
            sharpened
        });
        if output == Output::Image && p.detail == 0.0 && p.masking == 0.0 {
            return usm.expect("nonzero Amount requests unsharp mask");
        }
        let rl = p.needs_capture(output).then(|| {
            let mut image = capture::WorkingImage {
                width,
                height,
                data: lab
                    .chunks_exact(4)
                    .flat_map(|px| [linear_luminance(px[0]); 3])
                    .collect(),
            };
            capture::sharpen(&mut image, &p.capture, None, f32::INFINITY);
            image
                .data
                .chunks_exact(3)
                .map(|px| capture::l_star(rec2020_luminance(px)))
                .collect::<Vec<_>>()
        });
        p.compose(lab, output, usm.as_deref(), rl.as_deref(), mask.as_deref())
    }
}

pub(crate) fn validate(lab: &[f32], w: usize, h: usize, scale: f32, scharr: Option<&[f32]>) {
    assert!(
        w > 0 && h > 0 && w.checked_mul(h).and_then(|n| n.checked_mul(4)) == Some(lab.len()),
        "expected a nonempty Lab frame"
    );
    assert!(
        scale.is_finite() && scale > 0.0,
        "expected a positive processing scale"
    );
    assert!(
        scharr.is_none_or(|g| g.len() == lab.len() / 4),
        "Scharr dimensions differ from Lab"
    );
}

pub(crate) fn linear_luminance(lstar: f32) -> f32 {
    let f = (lstar + 16.0) / 116.0;
    if lstar > 8.0 {
        (f * f) * f
    } else {
        (f - 16.0 / 116.0) / 7.787
    }
}

pub(crate) fn rec2020_luminance(p: &[f32]) -> f32 {
    capture::LUMA[0] * p[0] + capture::LUMA[1] * p[1] + capture::LUMA[2] * p[2]
}

impl Committed {
    pub(crate) fn needs_usm(self, output: Output) -> bool {
        self.usm.amount != 0.0
            && (output == Output::Radius || (output != Output::Masking && self.detail != 1.0))
    }

    pub(crate) fn needs_capture(self, output: Output) -> bool {
        self.usm.amount != 0.0
            && self.detail != 0.0
            && matches!(output, Output::Image | Output::Amount | Output::Detail)
    }

    pub(crate) fn mask(
        self,
        lab: &[f32],
        w: usize,
        h: usize,
        scharr: Option<&[f32]>,
    ) -> Option<Vec<f32>> {
        if self.masking == 0.0 {
            return None;
        }
        let local;
        let gradient = match scharr {
            Some(gradient) => gradient,
            None => {
                local = scharr_luminance(lab, w, h);
                &local
            }
        };
        let threshold = 0.005 * (self.masking * self.masking);
        let inverse = (16.0f64 / f64::from(threshold).max(1e-7)) as f32;
        let response: Vec<_> = gradient
            .iter()
            .map(|&g| {
                let exponent = 16.0 - inverse * g;
                let bits =
                    (0x3f800000 as f32 + exponent * ((0x402df854 - 0x3f800000) as f32)) as i32;
                1.0 / (1.0 + f32::from_bits(bits.max(0) as u32))
            })
            .collect();
        let mut mask = lx_op_demosaic_xtrans::smooth_detail_mask(&response, w, h);
        let weight = (4.0 * self.masking).min(1.0);
        if weight < 1.0 {
            mask.iter_mut().for_each(|m| *m = 1.0 + weight * (*m - 1.0));
        }
        Some(mask)
    }

    pub(crate) fn compose(
        self,
        lab: &[f32],
        output: Output,
        usm: Option<&[f32]>,
        rl: Option<&[f32]>,
        mask: Option<&[f32]>,
    ) -> Vec<f32> {
        let mut result = lab.to_vec();
        for (i, pixel) in result.chunks_exact_mut(4).enumerate() {
            let original = pixel[0];
            let unsharp = usm.map_or(original, |u| u[4 * i]);
            let m = mask.map_or(1.0, |m| m[i]);
            let sharpened = match rl {
                None => unsharp,
                Some(rl) => {
                    let capture = if self.usm.amount == 1.0 {
                        rl[i]
                    } else {
                        original + self.usm.amount * (rl[i] - original)
                    };
                    if self.detail == 1.0 {
                        capture
                    } else {
                        unsharp + self.detail * (capture - unsharp)
                    }
                }
            };
            let masked = if m == 1.0 || sharpened.to_bits() == original.to_bits() {
                sharpened
            } else if m == 0.0 {
                original
            } else {
                original + m * (sharpened - original)
            };
            pixel[0] = match output {
                Output::Image => masked,
                Output::Amount => masked.clamp(0.0, 100.0),
                Output::Radius => (4.0 * m * (unsharp - original).abs()).min(100.0),
                Output::Detail => (4.0 * (masked - original).abs()).min(100.0),
                Output::Masking => 100.0 * m,
            };
            if output != Output::Image {
                pixel[1..3].fill(0.0);
            }
        }
        result
    }
}

fn scharr_luminance(lab: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut gradient = vec![0.0; w * h];
    if w < 3 || h < 3 {
        return gradient;
    }
    let luma: Vec<_> = lab
        .chunks_exact(4)
        .map(|p| linear_luminance(p[0]).max(0.0).sqrt())
        .collect();
    for (y, row) in gradient.chunks_exact_mut(w).enumerate() {
        for (x, value) in row.iter_mut().enumerate() {
            let i = y.clamp(1, h - 2) * w + x.clamp(1, w - 2);
            let (nw, ne, sw, se) = (
                luma[i - w - 1],
                luma[i - w + 1],
                luma[i + w - 1],
                luma[i + w + 1],
            );
            let gx = (47.0 / 255.0) * ((nw + sw) - (ne + se))
                + (162.0 / 255.0) * (luma[i - 1] - luma[i + 1]);
            let gy = (47.0 / 255.0) * ((nw + ne) - (sw + se))
                + (162.0 / 255.0) * (luma[i - w] - luma[i + w]);
            *value =
                (((f64::from(gx).powi(2) + f64::from(gy).powi(2)).sqrt() as f32) / 16.0).min(1.0);
        }
    }
    gradient
}
