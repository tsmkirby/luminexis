// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{BlendError, BlendMode, MaskPlane, Roi};

pub(crate) fn blend_rows(
    input: &[f32],
    input_roi: Roi,
    output: &mut [f32],
    output_roi: Roi,
    mask: MaskPlane<'_>,
    mode: BlendMode,
    inherit_mask_display: bool,
    apply: impl Fn(&mut [f32], [f32; 4], [f32; 4], f32, usize) + Sync,
) -> Result<(), BlendError> {
    let (x_offset, y_offset) = registered_crop(input.len(), input_roi, output.len(), output_roi)?;
    if output_roi != mask.roi {
        return Err(BlendError::IncompatibleRoi);
    }

    if output.is_empty() {
        return Ok(());
    }
    let width = output_roi.width;
    let row_samples = width * 4;
    lx_par::par_bands_mut(output, row_samples, 16_384 / width, |start, rows| {
        for (row, output_row) in rows.chunks_exact_mut(row_samples).enumerate() {
            let y = start + row;
            let source = ((y + y_offset) * input_roi.width + x_offset) * 4;
            let input_row = &input[source..source + row_samples];
            let weights = &mask.weights[y * width..(y + 1) * width];
            for (x, ((out, original), &weight)) in output_row
                .chunks_exact_mut(4)
                .zip(input_row.chunks_exact(4))
                .zip(weights)
                .enumerate()
            {
                let original: [f32; 4] = original.try_into().unwrap();
                let processed: [f32; 4] = (&*out).try_into().unwrap();
                let (a, b) = if mode.reversed() {
                    (processed, original)
                } else {
                    (original, processed)
                };
                apply(out, a, b, weight, x);
                out[3] = if inherit_mask_display {
                    original[3]
                } else {
                    weight
                };
            }
        }
    });
    Ok(())
}
pub(crate) fn registered_crop(
    input_samples: usize,
    input_roi: Roi,
    output_samples: usize,
    output_roi: Roi,
) -> Result<(usize, usize), BlendError> {
    let samples = |roi: Roi| roi.area()?.checked_mul(4);
    if samples(input_roi) != Some(input_samples) || samples(output_roi) != Some(output_samples) {
        return Err(BlendError::BufferSize);
    }
    input_roi
        .offset_of(output_roi)
        .ok_or(BlendError::IncompatibleRoi)
}
