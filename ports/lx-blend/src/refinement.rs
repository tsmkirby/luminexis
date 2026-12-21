// SPDX-License-Identifier: GPL-3.0-or-later
//! CPU mask refinement in the mask's registered coordinate system.

use crate::{BlendError, MaskPlane, Roi};
use lx_par::par_bands_mut;

mod guided;
pub use guided::guided_feather;

#[cfg_attr(not(target_os = "windows"), link(name = "m"))]
unsafe extern "C" {
    fn expf(x: f32) -> f32;
}

fn exp(x: f32) -> f32 {
    // Match the C runtime used by the shipped object.
    unsafe { expf(x) }
}

/// Apply the contrast and brightness curve to coverage with opacity already applied.
pub fn tone_curve(mask: &mut [f32], contrast: f32, brightness: f32, opacity_percent: f32) {
    let opacity = (opacity_percent * 0.01).clamp(0.0, 1.0);
    if opacity <= 1e-4 || (contrast.abs() < 0.01 && brightness.abs() < 0.01) {
        return;
    }
    let e = exp(3.0 * contrast);
    let scale = (1.0 / opacity) * 2.0;
    let brightness_scale = 1.0 / (1.0 - brightness.abs());
    let epsilon = 16.0 * f32::EPSILON;
    par_bands_mut(mask, 1, 16_384, |_, band| {
        for value in band {
            let curved = if brightness.abs() >= 1.0 {
                let high = if brightness >= 1.0 {
                    *value > epsilon
                } else {
                    *value >= 1.0 - epsilon
                };
                let x = (if high { e } else { -e }) * (1.0 / e);
                (x + 1.0) * 0.5
            } else {
                let adjusted = (brightness - 1.0 + *value * scale) * brightness_scale;
                let x = if brightness > 0.0 {
                    adjusted.min(1.0)
                } else {
                    adjusted.max(-1.0)
                };
                ((e * x / (1.0 + (e - 1.0) * x.abs())) + 1.0) * 0.5
            };
            *value = if f64::from(curved) > 1e-6 {
                curved.min(1.0) * opacity
            } else {
                0.0
            };
        }
    });
}

/// Blur a prepared mask using the same scale, bounds and order as the CPU blend pipe.
pub fn blur(mask: &mut [f32], roi: Roi, radius: f32, input_scale: f32) -> Result<(), BlendError> {
    MaskPlane::new(roi, mask)?;
    if mask.is_empty() || radius <= 0.1 {
        return Ok(());
    }
    let sigma = radius * roi.scale / input_scale;
    if !sigma.is_finite() || sigma <= 0.0 {
        return Err(BlendError::IncompatibleRoi);
    }
    let gaussian = Gaussian::new(sigma);
    let mut columns = vec![0.0; mask.len()];
    let mut filtered_columns = vec![0.0; mask.len()];

    transpose(mask, &mut columns, roi.width, roi.height);
    gaussian.scan(&columns, &mut filtered_columns, roi.height);
    transpose(&filtered_columns, &mut columns, roi.height, roi.width);
    gaussian.scan(&columns, mask, roi.width);
    Ok(())
}

fn transpose(input: &[f32], output: &mut [f32], width: usize, height: usize) {
    par_bands_mut(output, height, 16, |start, band| {
        for (x, column) in (start..).zip(band.chunks_exact_mut(height)) {
            for (y, sample) in column.iter_mut().enumerate() {
                *sample = input[y * width + x];
            }
        }
    });
}

struct Gaussian {
    input: [f32; 4],
    feedback: [f32; 2],
    start: [f32; 2],
}

impl Gaussian {
    fn new(sigma: f32) -> Self {
        let alpha = 1.695 / sigma;
        let ema = exp(-alpha);
        let ema2 = exp(-2.0 * alpha);
        let b1 = -2.0 * ema;
        let k = (1.0 - ema) * (1.0 - ema) / (-((-2.0 * alpha) * ema) - ema2 + 1.0);
        let a = [
            k,
            k * ((alpha - 1.0) * ema),
            k * ((alpha + 1.0) * ema),
            -k * ema2,
        ];
        let denominator = b1 + (1.0 + ema2);
        Self {
            input: a,
            feedback: [b1, ema2],
            start: [(a[0] + a[1]) / denominator, (a[2] + a[3]) / denominator],
        }
    }

    fn scan(&self, input: &[f32], output: &mut [f32], len: usize) {
        let [a0, a1, a2, a3] = self.input;
        let [b1, b2] = self.feedback;
        par_bands_mut(output, len, 8, |start, band| {
            let source = &input[start * len..start * len + band.len()];
            for (src, dst) in source.chunks_exact(len).zip(band.chunks_exact_mut(len)) {
                let mut previous_input = src[0].clamp(0.0, 1.0);
                let mut previous = previous_input * self.start[0];
                let mut older = previous;
                for (&sample, out) in src.iter().zip(dst.iter_mut()) {
                    let sample = sample.clamp(0.0, 1.0);
                    let value = (a0 * sample - b1 * previous) + (a1 * previous_input - b2 * older);
                    *out = value;
                    previous_input = sample;
                    older = previous;
                    previous = value;
                }

                let mut next_input = src[len - 1].clamp(0.0, 1.0);
                let mut later_input = next_input;
                let mut next = next_input * self.start[1];
                let mut later = next;
                for (&sample, out) in src.iter().zip(dst.iter_mut()).rev() {
                    let value = (a2 * next_input - b1 * next) + (a3 * later_input - b2 * later);
                    *out += value;
                    later_input = next_input;
                    next_input = sample.clamp(0.0, 1.0);
                    later = next;
                    next = value;
                }
            }
        });
    }
}

/// Compute the details source from the registered packed camera RGBA. Pass the
/// temperature gains only when the producer has applied them in RAW mode.
pub fn scharr(
    input: &[[f32; 4]],
    roi: Roi,
    temperature: Option<[f32; 3]>,
) -> Result<Vec<f32>, BlendError> {
    if roi.area() != Some(input.len()) {
        return Err(BlendError::BufferSize);
    }
    let (width, height) = (roi.width, roi.height);
    if width < 3 || height < 3 {
        return Err(BlendError::IncompatibleRoi);
    }
    let [wr, wg, wb] = temperature.map_or([1.0; 3], |gain| gain.map(|v| 1.0 / v));
    let mut luminance = vec![0.0; input.len()];
    par_bands_mut(&mut luminance, 1, 16_384, |start, band| {
        for (out, &[r, g, b, _]) in band.iter_mut().zip(&input[start..]) {
            let sum = ((r * wr).max(0.0) + (g * wg).max(0.0)) + (b * wb).max(0.0);
            *out = (sum * (1.0 / 3.0)).sqrt();
        }
    });
    let mut output = vec![0.0; input.len()];
    par_bands_mut(&mut output, width, 8, |start, band| {
        for (y, row) in (start..).zip(band.chunks_exact_mut(width)) {
            let y = y.clamp(1, height - 2);
            for (x, out) in row.iter_mut().enumerate() {
                let center = y * width + x.clamp(1, width - 2);
                let nw = luminance[center - width - 1];
                let ne = luminance[center - width + 1];
                let sw = luminance[center + width - 1];
                let se = luminance[center + width + 1];
                let gx = (luminance[center - 1] - luminance[center + 1]) * (162.0 / 255.0)
                    + ((nw + sw) - (ne + se)) * (47.0 / 255.0);
                let gy = (luminance[center - width] - luminance[center + width]) * (162.0 / 255.0)
                    + ((nw + ne) - (sw + se)) * (47.0 / 255.0);
                *out = (gx.hypot(gy) * 0.0625).clamp(0.0, 1.0);
            }
        }
    });
    Ok(output)
}

/// Convert the details control to darktable's threshold and selection polarity.
pub fn detail_threshold(level: f32) -> Option<(f32, bool)> {
    if level.abs() <= 1e-6 {
        return None;
    }
    let detail = level > 0.0;
    let threshold = 0.005
        * if detail {
            level * level
        } else {
            1.0 - level.abs().sqrt()
        };
    Some((threshold, detail))
}

/// Convert the producer's Scharr plane to coverage, before the fixed sigma-two
/// blur and distortion. A zero details setting bypasses the whole operation.
pub fn detail_response(scharr: MaskPlane<'_>, level: f32) -> Option<Vec<f32>> {
    let (threshold, detail) = detail_threshold(level)?;
    let gain = if f64::from(threshold) > 1e-7 {
        (16.0f64 / f64::from(threshold)) as f32
    } else {
        1.6e8
    };
    let mut output = vec![0.0; scharr.weights().len()];
    par_bands_mut(&mut output, 1, 16_384, |start, band| {
        for (out, &gradient) in band.iter_mut().zip(&scharr.weights()[start..]) {
            let x = 16.0 - gain * gradient;
            let bits = ((x * 11_401_300.0 + 1_065_353_216.0) as i32).max(0);
            let blend = (1.0 / (1.0 + f32::from_bits(bits as u32))).clamp(0.0, 1.0);
            *out = if detail { blend } else { 1.0 - blend };
        }
    });
    Some(output)
}

/// Apply registered, already filtered detail coverage to the current mask.
pub fn apply_detail(mask: &mut [f32], roi: Roi, detail: MaskPlane<'_>) -> Result<(), BlendError> {
    MaskPlane::new(roi, mask)?;
    if roi != detail.roi() {
        return Err(BlendError::IncompatibleRoi);
    }
    par_bands_mut(mask, 1, 16_384, |start, band| {
        for (out, &detail) in band.iter_mut().zip(&detail.weights()[start..]) {
            *out *= detail.clamp(0.0, 1.0);
        }
    });
    Ok(())
}

/// Build the thresholded detail mask at its source registration. Pass this
/// plane through the geometry callbacks before applying it to the blend mask.
pub fn detail_mask(scharr: MaskPlane<'_>, level: f32) -> Option<Vec<f32>> {
    let roi = scharr.roi();
    let response = detail_response(scharr, level)?;
    Some(lx_op_demosaic_xtrans::smooth_detail_mask(
        &response, roi.width, roi.height,
    ))
}

/// The source of guidance and its order relative to mask blur.
#[derive(Clone, Copy)]
pub enum FeatherGuide {
    InputBeforeBlur,
    OutputBeforeBlur,
    InputAfterBlur,
    OutputAfterBlur,
}

#[derive(Clone, Copy)]
pub struct PostRefinement {
    pub feather_radius: f32,
    pub feather_guide: FeatherGuide,
    pub feather_version: u32,
    pub blur_radius: f32,
    pub contrast: f32,
    pub brightness: f32,
    pub opacity_percent: f32,
}

/// Images before and after the module process, in the blend colorspace. Output
/// is tightly packed at the mask ROI. Input can cover a larger region.
pub struct RefinementImages<'a> {
    pub input: &'a [f32],
    pub input_roi: Roi,
    pub output: &'a [f32],
    pub channels: usize,
    pub space: crate::ColorSpace,
}

impl PostRefinement {
    /// Refine a nonuniform prepared mask, after details, parametric evaluation
    /// and opacity. Pass no images for a single-channel blend.
    pub fn apply(
        self,
        mask: &mut [f32],
        roi: Roi,
        input_scale: f32,
        images: Option<RefinementImages<'_>>,
    ) -> Result<(), BlendError> {
        MaskPlane::new(roi, mask)?;
        let feather = self.feather_radius > 0.1 && images.as_ref().is_some_and(|i| i.channels >= 3);
        if feather {
            let images = images.expect("feather requires a color guide");
            let guide = self.select_guide(roi, &images)?;
            let radius = 2.0 * self.feather_radius * (roi.scale / input_scale) + 0.5;
            if !radius.is_finite() || input_scale <= 0.0 || radius as usize > i32::MAX as usize / 3
            {
                return Err(BlendError::IncompatibleRoi);
            }
            let (weight, eps) = match (images.space, self.feather_version) {
                (crate::ColorSpace::Lab, _) => (1.0, 1.0),
                (_, 0) => (100.0, 1.0),
                _ => (10.0, 0.5),
            };
            let before = matches!(
                self.feather_guide,
                FeatherGuide::InputBeforeBlur | FeatherGuide::OutputBeforeBlur
            );
            if !before {
                blur(mask, roi, self.blur_radius, input_scale)?;
            }
            let result = guided_feather(
                MaskPlane::new(roi, mask)?,
                &guide,
                images.channels,
                (radius as usize).max(1),
                weight,
                eps,
            )?;
            mask.copy_from_slice(&result);
            if before {
                blur(mask, roi, self.blur_radius, input_scale)?;
            }
        } else {
            blur(mask, roi, self.blur_radius, input_scale)?;
        }
        tone_curve(mask, self.contrast, self.brightness, self.opacity_percent);
        Ok(())
    }

    fn select_guide<'a>(
        self,
        roi: Roi,
        images: &RefinementImages<'a>,
    ) -> Result<std::borrow::Cow<'a, [f32]>, BlendError> {
        use std::borrow::Cow;
        let output_len = roi.area().and_then(|n| n.checked_mul(images.channels));
        if matches!(
            self.feather_guide,
            FeatherGuide::OutputBeforeBlur | FeatherGuide::OutputAfterBlur
        ) {
            if output_len != Some(images.output.len()) {
                return Err(BlendError::BufferSize);
            }
            return Ok(Cow::Borrowed(images.output));
        }
        let input = images.input_roi;
        if input.area().and_then(|n| n.checked_mul(images.channels)) != Some(images.input.len()) {
            return Err(BlendError::BufferSize);
        }
        if (input.width, input.height) == (roi.width, roi.height) {
            return Ok(Cow::Borrowed(images.input));
        }
        let (x, y) = input.offset_of(roi).ok_or(BlendError::IncompatibleRoi)?;
        let mut guide = Vec::with_capacity(output_len.ok_or(BlendError::BufferSize)?);
        let stride = input.width * images.channels;
        let span = roi.width * images.channels;
        for row in y..y + roi.height {
            let offset = row * stride + x * images.channels;
            guide.extend_from_slice(&images.input[offset..offset + span]);
        }
        Ok(Cow::Owned(guide))
    }
}
