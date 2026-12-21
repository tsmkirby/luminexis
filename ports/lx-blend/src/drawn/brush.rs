// SPDX-License-Identifier: GPL-3.0-or-later
//! Rasterization of sampled brush outlines, in the blend stage's unscaled coordinates.

use super::{RasterError, grid};
use crate::Roi;

mod stored;
pub use stored::{Knot, sample_stored};

/// One pair of transformed outline samples and its interpolated stroke payload.
/// Pass only the sampled outline, omitting the three control pairs per knot.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub center: [f32; 2],
    pub border: [f32; 2],
    pub hardness: f32,
    pub density: f32,
}

pub fn rasterize_full(samples: &[Sample]) -> Result<(Roi, Vec<f32>), RasterError> {
    validate(samples)?;
    let bounds = grid::bounds(samples.iter().flat_map(|s| [s.center, s.border]));
    let roi = super::stroke::padded_bounds(bounds)?;
    let mut output = vec![0.0; roi.area().ok_or(RasterError::InvalidGeometry)?];
    for sample in samples {
        let [x, y] = sample.center.map(|v| v as i32);
        let [bx, by] = sample.border.map(|v| v as i32);
        let delta = [bx - x, by - y];
        let length = length(delta)?;
        let solid = (length as f32 * sample.hardness) as i32;
        let inverse = 1.0 / length as f32;
        let inverse_soft = 1.0 / (length - solid) as f32;
        let [step_x, step_y] = delta.map(|v| v as f32 * inverse);
        for i in 0..length {
            let xx = x - roi.x + (i as f32 * step_x) as i32;
            let yy = y - roi.y + (i as f32 * step_y) as i32;
            let weight = if i <= solid {
                sample.density
            } else {
                let ratio = (i - solid) as f32 * inverse_soft;
                (f64::from(sample.density) * (1.0 - f64::from(ratio))) as f32
            };
            super::stroke::stamp(&mut output, roi, xx, yy, weight);
            super::stroke::stamp(&mut output, roi, xx - 1, yy, weight);
            super::stroke::stamp(&mut output, roi, xx, yy - 1, weight);
        }
    }
    Ok((roi, output))
}

/// Merge the brush stamp into the caller's ROI plane. Start with zeros for a new mask.
pub fn rasterize_roi(samples: &[Sample], roi: Roi, output: &mut [f32]) -> Result<(), RasterError> {
    grid::validate_plane(roi, output)?;
    visit_roi_segments(samples, roi, |segment| {
        let width = roi.width as i32;
        let height = roi.height as i32;
        let [step_x, step_y] = segment.step;
        let dx = if step_x <= 0.0 { -1 } else { 1 };
        let dy = if step_y <= 0.0 { -1 } else { 1 };
        let [mut fx, mut fy] = segment.center.map(|v| v as f32);
        let mut weight = segment.density;
        for i in 0..segment.length {
            let (xx, yy) = (fx as i32, fy as i32);
            fx += step_x;
            fy += step_y;
            if i > segment.solid {
                weight -= segment.decrement;
            }
            if (0..width).contains(&xx) && (0..height).contains(&yy) {
                super::stroke::stamp(output, roi, xx, yy, weight);
                super::stroke::stamp(output, roi, xx + dx, yy, weight);
                super::stroke::stamp(output, roi, xx, yy + dy, weight);
            }
        }
    })
}

/// One radial brush stamp after ROI registration and clipping.
pub struct RoiSegment {
    pub center: [i32; 2],
    pub step: [f32; 2],
    pub length: i32,
    pub solid: i32,
    pub density: f32,
    pub decrement: f32,
}

/// Prepare the radial segments in sample order for the CPU or GPU rasterizer.
pub fn visit_roi_segments(
    samples: &[Sample],
    roi: Roi,
    mut visit: impl FnMut(RoiSegment),
) -> Result<(), RasterError> {
    if !grid::valid_roi(roi) {
        return Err(RasterError::InvalidGeometry);
    }
    validate(samples)?;
    let width = roi.width as i32;
    let height = roi.height as i32;
    for sample in samples {
        let center = super::stroke::local(sample.center, roi);
        let border = super::stroke::local(sample.border, roi);
        if !center
            .into_iter()
            .chain(border)
            .all(super::stroke::valid_coord)
        {
            return Err(RasterError::InvalidGeometry);
        }
        let [x, y] = center.map(|v| v as i32);
        let [bx, by] = border.map(|v| v as i32);
        if x.max(bx) < 0 || x.min(bx) >= width || y.max(by) < 0 || y.min(by) >= height {
            continue;
        }
        let delta = [bx - x, by - y];
        let length = length(delta)?;
        let solid = (length as f32 * sample.hardness) as i32;
        visit(RoiSegment {
            center: [x, y],
            step: delta.map(|v| v as f32 / length as f32),
            length,
            solid,
            density: sample.density,
            decrement: sample.density / (length - solid) as f32,
        });
    }
    Ok(())
}

fn validate(samples: &[Sample]) -> Result<(), RasterError> {
    if samples.is_empty()
        || samples.iter().any(|s| {
            !s.center
                .into_iter()
                .chain(s.border)
                .all(super::stroke::valid_coord)
                || !(0.0..=1.0).contains(&s.hardness)
                || !(0.0..=1.0).contains(&s.density)
        })
    {
        return Err(RasterError::InvalidGeometry);
    }
    Ok(())
}

fn length([x, y]: [i32; 2]) -> Result<i32, RasterError> {
    let squared = i64::from(x) * i64::from(x) + i64::from(y) * i64::from(y);
    let squared = i32::try_from(squared).map_err(|_| RasterError::InvalidGeometry)?;
    Ok((f64::from(squared).sqrt() + 1.0) as i32)
}
