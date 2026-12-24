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
        let [amount, radius, detail, masking] = lx_core::SHARPENING_DEFAULTS;
        Self { amount, radius, detail, masking }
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

impl Sharpening {
    /// CPU counterpart of the mapped linear Rec.2020 preview. Export uses
    /// scale 1 before resizing. The Lab stage can also accept a registered
    /// Scharr plane when the caller operates at the native Lab boundary.
    pub fn render_rec2020(
        self,
        image: &lx_core::ImageF32,
        scale: f32,
        output: Output,
    ) -> lx_core::ImageF32 {
        if self.amount == 0.0 && output == Output::Image {
            return image.clone();
        }
        let (w, h) = (image.w as usize, image.h as usize);
        let data = if w * h > 16_000_000 {
            self.render_bands(&image.data, w, h, scale, output)
        } else {
            self.render_rows(&image.data, w, h, scale, output)
        };
        lx_core::ImageF32 { w: image.w, h: image.h, channels: 4, data }
    }

    fn render_bands(self, src: &[f32], w: usize, h: usize, scale: f32, output: Output) -> Vec<f32> {
        // Preserve the 32-row early-stop phase and real top/bottom edges.
        // One block covers USM, Scharr + smoothing and capture dependencies.
        const ROWS: usize = 1024;
        let stride = w * 4;
        let mut out = Vec::with_capacity(src.len());
        for y in (0..h).step_by(ROWS) {
            let top = y.saturating_sub(capture::BLOCK);
            let end = (y + ROWS).min(h);
            let bottom = (end + capture::BLOCK).min(h);
            let band = self.render_rows(&src[top * stride..bottom * stride], w, bottom - top, scale, output);
            out.extend_from_slice(&band[(y - top) * stride..(end - top) * stride]);
        }
        out
    }

    fn render_rows(self, src: &[f32], w: usize, h: usize, scale: f32, output: Output) -> Vec<f32> {
        use lx_op_filmicrgb::color::LIN_REC2020;
        const WHITE: [f32; 3] = [0.9642, 1.0, 0.8249];
        const KAPPA: f32 = 24389.0 / 27.0;
        fn matrix(rows: &[[f32; 4]; 4], rgb: &[f32]) -> [f32; 3] {
            std::array::from_fn(|i| {
                let r = rows[i];
                (r[0] * rgb[0] + r[1] * rgb[1]) + r[2] * rgb[2]
            })
        }
        fn inverse(v: f32) -> f32 {
            if v > 6.0 / 29.0 { v * v * v } else { (116.0 * v - 16.0) / KAPPA }
        }
        let mut lab = vec![0.0; src.len()];
        lx_par::par_bands_mut(&mut lab, 4, 4096, |start, band| {
            for (p, q) in src[start * 4..][..band.len()].chunks_exact(4)
                .zip(band.chunks_exact_mut(4))
            {
                let xyz = matrix(&LIN_REC2020.matrix_in, p);
                let [x, y, z] = std::array::from_fn(|i| {
                    let v = xyz[i] / WHITE[i];
                    if v <= 216.0 / 24389.0 { (KAPPA * v + 16.0) / 116.0 } else { v.cbrt() }
                });
                q.copy_from_slice(&[116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z), p[3]]);
            }
        });
        let mut data = self.render(&lab, w, h, scale, output, None);
        lx_par::par_bands_mut(&mut data, 4, 4096, |_, band| {
            for p in band.chunks_exact_mut(4) {
                let y = (p[0] + 16.0) / 116.0;
                let rgb = if output == Output::Image {
                    let xyz = [inverse(y + p[1] / 500.0) * WHITE[0], inverse(y),
                        inverse(y - p[2] / 200.0) * WHITE[2]];
                    matrix(&LIN_REC2020.matrix_out, &xyz)
                } else {
                    [inverse(y); 3]
                };
                p[..3].copy_from_slice(&rgb);
            }
        });
        data
    }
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
        let defaults = Self::default();
        let radius = bounded(self.radius, 0.5, 3.0, defaults.radius);
        Committed {
            usm: lx_op_sharpen::Params {
                radius,
                amount: bounded(self.amount, 0.0, 150.0, defaults.amount) / 100.0,
                threshold: lx_op_sharpen::Params::default().threshold,
            },
            capture: capture::SharpenOptions {
                // A narrow PSF isolates the finest available detail. With
                // three taps, two RL iterations fit inside the five-pixel halo.
                radius: capture::Radius::Fixed((0.55 * scale).clamp(0.4, 0.59)),
                iterations: 2,
                contrast: capture::Threshold::Fixed(0.0),
                ..Default::default()
            },
            detail: bounded(self.detail, 0.0, 100.0, defaults.detail) / 100.0,
            masking: bounded(self.masking, 0.0, 100.0, defaults.masking) / 100.0,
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
            // The USM kernel leaves interior alpha untouched. Composition
            // restores it from Lab, but the direct USM return needs it now.
            let direct = output == Output::Image && p.detail == 0.0 && p.masking == 0.0;
            let mut sharpened = if direct { lab.to_vec() } else { vec![0.0; lab.len()] };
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
        let capture = p.needs_capture(output).then(|| {
            debug_assert!(p.capture.stop_early && p.capture.iterations == 2);
            p.capture.kernel(None).try_into().expect("three-tap capture kernel")
        });
        p.compose(
            lab,
            width,
            height,
            output,
            usm,
            capture,
            mask.as_deref(),
        )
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

fn linear_luminance(lstar: f32) -> f32 {
    let f = (lstar + 16.0) * (1.0 / 116.0);
    if lstar > 8.0 {
        (f * f) * f
    } else {
        (f - 16.0 / 116.0) * (1.0 / 7.787)
    }
}

fn capture_input(lstar: f32, pedestal: f32) -> f32 {
    let y = linear_luminance(lstar);
    let [r, g, b] = capture::LUMA;
    (r * y + g * y + b * y).max(0.0) + pedestal
}

impl Committed {
    pub(crate) fn needs_usm(self, output: Output) -> bool {
        self.usm.amount != 0.0 && output != Output::Masking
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
        let inverse = self.mask_inverse();
        let response = if let Some(gradient) = scharr {
            let mut response = vec![0.0; gradient.len()];
            lx_par::par_bands_mut(&mut response, 1, 4096, |i0, band| {
                for (i, dst) in band.iter_mut().enumerate() {
                    *dst = mask_response(gradient[i0 + i], inverse);
                }
            });
            response
        } else {
            scharr_response(lab, w, h, inverse)
        };
        let mut mask = lx_op_demosaic_xtrans::smooth_detail_mask(&response, w, h);
        let weight = (4.0 * self.masking).min(1.0);
        if weight < 1.0 {
            mask.iter_mut().for_each(|m| *m = 1.0 + weight * (*m - 1.0));
        }
        Some(mask)
    }

    pub(crate) fn mask_inverse(self) -> f32 {
        let threshold = 0.005 * (self.masking * self.masking);
        (16.0f64 / f64::from(threshold).max(1e-7)) as f32
    }

    fn compose(
        self,
        lab: &[f32],
        width: usize,
        height: usize,
        output: Output,
        usm: Option<Vec<f32>>,
        capture: Option<[f32; 3]>,
        mask: Option<&[f32]>,
    ) -> Vec<f32> {
        let has_usm = usm.is_some();
        let mut result = usm.unwrap_or_else(|| vec![0.0; lab.len()]);
        let pedestal = self.capture.pedestal();
        let row = width * 4;
        let mut bands: Vec<_> = result.chunks_mut(row * capture::BLOCK).collect();
        lx_par::par_bands_mut(&mut bands, 1, 1, |first, jobs| {
            for (offset, band) in jobs.iter_mut().enumerate() {
                let y0 = (first + offset) * capture::BLOCK;
                let rows = band.len() / row;
                for x0 in (0..width).step_by(capture::BLOCK) {
                    let cols = capture::BLOCK.min(width - x0);
                    let skip = output == Output::Image && mask.is_some_and(|m| {
                        (0..rows).all(|dy| {
                            let at = (y0 + dy) * width + x0;
                            m[at..at + cols].iter().all(|&v| v == 0.0)
                        })
                    });
                    if skip {
                        for dy in 0..rows {
                            let at = dy * row + x0 * 4;
                            let src = y0 * row + at;
                            band[at..at + cols * 4].copy_from_slice(&lab[src..src + cols * 4]);
                        }
                        continue;
                    }
                    let mut write = |dx: usize, dy: usize, pair: Option<(f32, f32)>| {
                        let i = (y0 + dy) * width + x0 + dx;
                        let at = dy * row + (x0 + dx) * 4;
                        let pixel = &mut band[at..at + 4];
                        let original = lab[4 * i];
                        let unsharp = if has_usm { pixel[0] } else { original };
                        pixel[1..].copy_from_slice(&lab[4 * i + 1..4 * i + 4]);
                        let m = mask.map_or(1.0, |m| m[i]);
                        let sharpened = pair.map_or(unsharp, |(start, end)| {
                            let (x, y) = (x0 + dx, y0 + dy);
                            let at = |x, y| lab[4 * (y * width + x)];
                            let fine = ((original - at(x.saturating_sub(1), y))
                                + (original - at((x + 1).min(width - 1), y)))
                                + ((original - at(x, y.saturating_sub(1)))
                                    + (original - at(x, (y + 1).min(height - 1))));
                            let gain = 0.25 + (2.0 * (end / start - 1.0).abs()).min(0.75);
                            unsharp + (self.detail * self.usm.amount) * ((0.25 * fine) * gain)
                        });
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
                    };
                    if let Some(k) = capture {
                        capture::develop_block(width, height, x0, y0, k, pedestal,
                            |i| capture_input(lab[i * 4], pedestal),
                            |x, y, a, b| write(x, y, Some((a, b))));
                    } else {
                        for y in 0..rows {
                            for x in 0..cols { write(x, y, None); }
                        }
                    }
                }
            }
        });
        result
    }
}

#[inline]
fn mask_response(g: f32, inverse: f32) -> f32 {
    let exponent = 16.0 - inverse * g.clamp(0.0, 1.0);
    let bits = (0x3f800000 as f32 + exponent * ((0x402df854 - 0x3f800000) as f32)) as i32;
    1.0 / (1.0 + f32::from_bits(bits.max(0) as u32))
}

fn scharr_response(lab: &[f32], w: usize, h: usize, inverse: f32) -> Vec<f32> {
    let mut gradient = vec![0.0; w * h];
    if w < 3 || h < 3 {
        gradient.fill(mask_response(0.0, inverse));
        return gradient;
    }
    let mut luma = vec![0.0; w * h];
    lx_par::par_bands_mut(&mut luma, 1, 4_096, |i0, band| {
        for (i, dst) in band.iter_mut().enumerate() {
            *dst = linear_luminance(lab[(i0 + i) * 4]).max(0.0).sqrt();
        }
    });
    lx_par::par_bands_mut(&mut gradient, w, 4, |y0, band| {
        for (local, row) in band.chunks_exact_mut(w).enumerate() {
            let y = y0 + local;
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
                *value = mask_response(((gx * gx + gy * gy).sqrt() * (1.0 / 16.0)).min(1.0), inverse);
            }
        }
    });
    gradient
}

#[test]
fn compose_reuses_usm_luminance_but_restores_lab_and_alpha() {
    let controls = Sharpening::default().commit(1.0);
    let lab = [50.0, -3.0, 2.0, 0.75, 60.0, 5.0, 6.0, 0.25];
    let usm = vec![51.0, 0.0, 0.0, 0.0, 59.0, 0.0, 0.0, 0.0];
    let result = controls.compose(&lab, 2, 1, Output::Image, Some(usm), None, Some(&[1.0, 0.0]));
    assert_eq!(result, [51.0, -3.0, 2.0, 0.75, 60.0, 5.0, 6.0, 0.25]);
}

#[test]
fn sharpen_bands_preserve_partial_blocks_and_seams() {
    let (w, h) = (73, 2113);
    let src: Vec<_> = (0..w * h * 4).map(|i| ((i * 5917) % 997) as f32 / 997.0).collect();
    let edit = Sharpening { radius: 3.0, ..Default::default() };
    for mode in [Output::Image, Output::Masking, Output::Detail] {
        let full = edit.render_rows(&src, w, h, 1.0, mode);
        let bands = edit.render_bands(&src, w, h, 1.0, mode);
        assert_eq!(bands.len(), full.len());
        assert!(bands.iter().zip(full).all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}
