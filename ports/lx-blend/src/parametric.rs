// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/blends/blendif_{lab,rgb_hsl,rgb_jzczhz}.c.

use crate::{
    BlendError, ColorSpace, Roi,
    color::registered_crop,
    ranges::{Parameters, Range},
};

/// Policy for refining a form plane with parametric channel selection.
#[derive(Clone, Copy, Debug)]
pub struct MaskSettings {
    pub opacity_percent: f32,
    pub conditional: bool,
    pub inclusive: bool,
    pub invert: bool,
}

pub(crate) fn make_mask(
    input: &[f32],
    input_roi: Roi,
    processed: &[f32],
    output_roi: Roi,
    form: &mut [f32],
    params: &Parameters,
    settings: MaskSettings,
    space: ColorSpace,
    channels: u32,
    evaluate: Option<impl Fn(&[f32], u32, u32, &[Range], f32) -> f32 + Sync>,
) -> Result<(), BlendError> {
    if output_roi.area() != Some(form.len()) {
        return Err(BlendError::BufferSize);
    }
    let (x_offset, y_offset) =
        registered_crop(input.len(), input_roi, processed.len(), output_roi)?;
    if form.is_empty() {
        return Ok(());
    }
    let active = params.flags & channels;
    let polarities = (params.flags >> 16) ^ if settings.inclusive { channels } else { 0 };
    let cancels = polarities & !active & channels != 0;
    if !settings.conditional || (active == 0 && !cancels) {
        crate::raw::prepare_mask(form, settings.opacity_percent, settings.invert);
        return Ok(());
    }
    let opacity = (settings.opacity_percent * 0.01).clamp(0.0, 1.0);
    if cancels || active == 0 {
        form.fill(if settings.inclusive ^ settings.invert {
            opacity
        } else {
            0.0
        });
        return Ok(());
    }
    let Some(evaluate) = evaluate else {
        return Ok(());
    };

    let ranges = params.prepare(space);
    let width = output_roi.width;
    lx_par::par_bands_mut(form, width, 16_384 / width, |first_row, band| {
        for (row, weights) in band.chunks_exact_mut(width).enumerate() {
            let row = row + first_row;
            let input_start = ((row + y_offset) * input_roi.width + x_offset) * 4;
            let output_start = row * width * 4;
            for (x, weight) in weights.iter_mut().enumerate() {
                let src = input_start + x * 4;
                let dst = output_start + x * 4;
                let selected = evaluate(&input[src..src + 3], active, polarities, &ranges, 1.0);
                let selected = evaluate(
                    &processed[dst..dst + 3],
                    active >> 4,
                    polarities >> 4,
                    &ranges[4..],
                    selected,
                );
                let form = if settings.inclusive {
                    1.0 - *weight
                } else {
                    *weight
                };
                if settings.inclusive && settings.invert {
                    *weight = flush(flush(opacity * selected) * form);
                } else {
                    let combined = flush(form * selected);
                    let complement = settings.inclusive ^ settings.invert;
                    *weight = flush(opacity * if complement { 1.0 - combined } else { combined });
                }
            }
        }
    });
    Ok(())
}

pub(crate) fn flush(value: f32) -> f32 {
    if value.is_subnormal() {
        0.0f32.copysign(value)
    } else {
        value
    }
}
