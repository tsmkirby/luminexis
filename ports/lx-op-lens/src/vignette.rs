// SPDX-License-Identifier: GPL-3.0-or-later

use lx_par::par_bands_mut;

use crate::{copy_words, sample_count, ProcessError, Roi};

const LUT_SIZE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VignetteParams {
    pub strength: f32,
    pub radius: f32,
    pub steepness: f32,
}

impl Default for VignetteParams {
    fn default() -> Self {
        Self {
            strength: 0.0,
            radius: 0.5,
            steepness: 0.5,
        }
    }
}

pub(crate) struct VignetteSpline {
    hash: u64,
    values: [f32; LUT_SIZE],
}

impl Default for VignetteSpline {
    fn default() -> Self {
        Self {
            hash: 0,
            values: [0.0; LUT_SIZE],
        }
    }
}

impl VignetteSpline {
    pub(crate) fn values(&self) -> &[f32] {
        &self.values
    }

    pub fn update(&mut self, params: VignetteParams) {
        let hash = params
            .radius
            .to_le_bytes()
            .into_iter()
            .chain(params.steepness.to_le_bytes())
            .fold(5381u64, |hash, byte| {
                hash.wrapping_mul(33) ^ u64::from(byte)
            });
        if self.hash == hash {
            return;
        }
        self.hash = hash;
        let v = f64::from(params.steepness);
        let b = 1.0 + f64::from(params.radius) * 10.0;
        let multiplier = -v / b.tanh();
        for (i, value) in self.values.iter_mut().enumerate() {
            let radius = i as f64 * (1.0 / (LUT_SIZE - 1) as f64);
            *value = (v + multiplier * (b * (1.0 - radius)).tanh()) as f32;
        }
    }

    pub fn apply(
        &self,
        params: VignetteParams,
        dimensions: [i32; 2],
        roi: Roi,
        input: &[f32],
        mask: bool,
    ) -> Result<Vec<f32>, ProcessError> {
        let n = sample_count(roi, 4)?;
        let input = input.get(..n).ok_or(ProcessError::BufferTooShort)?;
        let mut output = vec![0.0; n];
        let [cx, cy] = dimensions.map(|dim| (0.5 * roi.scale) * dim as f32);
        let normalizer = 1.0 / cx.hypot(cy);
        let strength = 2.0 * params.strength;
        let stride = roi.width as usize * 4;
        par_bands_mut(&mut output, stride, 16, |first, band| {
            for (index, output_row) in band.chunks_exact_mut(stride).enumerate() {
                let y = first + index;
                let input_row = &input[y * stride..(y + 1) * stride];
                let dy = (roi.y + y as i32) as f32 - cy;
                for (x, (source, target)) in input_row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(output_row.as_chunks_mut::<4>().0.iter_mut())
                    .enumerate()
                {
                    let dx = (roi.x + x as i32) as f32 - cx;
                    let radius = dx.hypot(dy) * normalizer;
                    let value = (strength * self.sample(radius)).max(0.0);
                    for c in 0..3 {
                        target[c] = (1.0 + value) * source[c];
                    }
                    target[3] = if mask { value } else { source[3] };
                }
            }
        });
        Ok(output)
    }

    pub(crate) fn sample(&self, radius: f32) -> f32 {
        if radius >= 1.0 {
            return self.values[LUT_SIZE - 1];
        }
        let phase = radius * (LUT_SIZE - 1) as f32;
        let first = phase as usize;
        let base = self.values[first];
        base + (self.values[first + 1] - base) * (phase - phase.trunc())
    }
}

pub(crate) fn copy_roi(
    input: &[f32],
    roi_in: Roi,
    output: &mut [f32],
    roi_out: Roi,
    channels: usize,
) -> Result<(), ProcessError> {
    let input = input
        .get(..sample_count(roi_in, channels)?)
        .ok_or(ProcessError::BufferTooShort)?;
    let output = output
        .get_mut(..sample_count(roi_out, channels)?)
        .ok_or(ProcessError::BufferTooShort)?;
    if (roi_in.width, roi_in.height) == (roi_out.width, roi_out.height) {
        return copy_words(input, output, output.len());
    }
    let dx = roi_out.x - roi_in.x;
    let dy = roi_out.y - roi_in.y;
    for (y, row) in output
        .chunks_exact_mut(roi_out.width as usize * channels)
        .enumerate()
    {
        let iy = y as i32 + dy;
        for (x, pixel) in row.chunks_exact_mut(channels).enumerate() {
            let ix = x as i32 + dx;
            if ix >= 0 && ix < roi_in.width && iy >= 0 && iy < roi_in.height {
                let first = (iy as usize * roi_in.width as usize + ix as usize) * channels;
                pixel.copy_from_slice(&input[first..first + channels]);
            } else {
                pixel.fill(0.0);
            }
        }
    }
    Ok(())
}
