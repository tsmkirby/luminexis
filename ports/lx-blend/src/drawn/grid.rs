// SPDX-License-Identifier: GPL-3.0-or-later
// Based on the full-area and ROI raster loops in darktable's circle.c and ellipse.c.

use super::{PointTransform, RasterError};
use crate::Roi;

pub(super) fn validate_plane(roi: Roi, output: &[f32]) -> Result<(), RasterError> {
    if roi.area() != Some(output.len()) || !valid_roi(roi) {
        return Err(RasterError::InvalidGeometry);
    }
    Ok(())
}

pub(super) fn valid_roi(roi: Roi) -> bool {
    roi.scale.is_finite()
        && roi.scale > 0.0
        && roi.width <= i32::MAX as usize - 4
        && roi.height <= i32::MAX as usize - 4
}

pub(super) fn rasterize_full(
    transform: &impl PointTransform,
    outline: &[[f32; 2]],
    weight_at: impl Fn([f32; 2]) -> f32 + Sync,
) -> Result<(Roi, Vec<f32>), RasterError> {
    let ([xmin, ymin], [xmax, ymax]) = bounds(outline.iter().copied());
    let roi = Roi {
        x: xmin as i32,
        y: ymin as i32,
        width: (xmax - xmin) as usize,
        height: (ymax - ymin) as usize,
        scale: 1.0,
    };
    let count = roi.area().ok_or(RasterError::InvalidGeometry)?;
    let mut samples = Vec::with_capacity(count);
    for y in 0..roi.height {
        for x in 0..roi.width {
            samples.push([roi.x as f32 + x as f32, roi.y as f32 + y as f32]);
        }
    }
    if !transform.backward(&mut samples) {
        return Err(RasterError::TransformFailed);
    }
    let mut output = vec![0.0; count];
    lx_par::par_bands_mut(&mut output, 1, 16_384, |start, band| {
        let input = &samples[start..start + band.len()];
        for (weight, &sample) in band.iter_mut().zip(input) {
            *weight = weight_at(sample);
        }
    });
    Ok((roi, output))
}

/// Clipped ROI sampling points in the input coordinate system.
pub struct ShapeGrid {
    pub points: Vec<[f32; 2]>,
    pub origin: [usize; 2],
    pub size: [usize; 2],
    pub step: usize,
}

pub(super) fn prepare_shape_grid(
    roi: Roi,
    transform: &impl PointTransform,
    outline: Vec<[f32; 2]>,
) -> Result<Option<ShapeGrid>, RasterError> {
    let ([xmin, ymin], [xmax, ymax]) = bounds(
        outline
            .into_iter()
            .filter(|[x, y]| x.is_normal() && y.is_normal()),
    );
    let scale = 1.0 / roi.scale;
    let grid = roi_step(roi.scale);
    let grid_extent = |lo: f32, hi: f32, offset: i32, length: usize| {
        let step = grid as i64;
        let end = length.div_ceil(grid) as i64;
        let lo = (lo / scale - offset as f32).floor() as i32 as i64 / step - 1;
        let hi = (hi / scale - offset as f32).ceil() as i32 as i64 / step + 2;
        (lo.clamp(0, end) as usize, hi.clamp(0, end) as usize)
    };
    let (left, right) = grid_extent(xmin, xmax, roi.x, roi.width);
    let (top, bottom) = grid_extent(ymin, ymax, roi.y, roi.height);
    if right <= left || bottom <= top {
        return Ok(None);
    }

    Ok(Some(ShapeGrid {
        points: grid_points(roi, transform, grid, [left, top], [right, bottom])?,
        origin: [left, top],
        size: [right - left + 1, bottom - top + 1],
        step: grid,
    }))
}

pub(super) fn roi_step(scale: f32) -> usize {
    (((10.0 * scale + 2.0) * (1.0 / 3.0)) as usize).clamp(1, 4)
}

pub(super) fn grid_points(
    roi: Roi,
    transform: &impl PointTransform,
    grid: usize,
    [left, top]: [usize; 2],
    [right, bottom]: [usize; 2],
) -> Result<Vec<[f32; 2]>, RasterError> {
    let scale = 1.0 / roi.scale;
    let columns = right - left + 1;
    let rows = bottom - top + 1;
    let count = columns
        .checked_mul(rows)
        .ok_or(RasterError::InvalidGeometry)?;
    let mut samples = Vec::with_capacity(count);
    for y in top..=bottom {
        for x in left..=right {
            samples.push([
                (roi.x as i64 + (x * grid) as i64) as f32 * scale,
                (roi.y as i64 + (y * grid) as i64) as f32 * scale,
            ]);
        }
    }
    if !transform.backward(&mut samples) {
        return Err(RasterError::TransformFailed);
    }
    Ok(samples)
}

pub(super) fn sample_grid(
    roi: Roi,
    transform: &impl PointTransform,
    output: &mut [f32],
    grid: usize,
    [left, top]: [usize; 2],
    [right, bottom]: [usize; 2],
    weight_at: impl Fn([f32; 2]) -> f32,
) -> Result<(), RasterError> {
    let samples = grid_points(roi, transform, grid, [left, top], [right, bottom])?;
    interpolate(
        roi,
        output,
        grid,
        [left, top],
        [right, bottom],
        samples,
        weight_at,
    );
    Ok(())
}

impl ShapeGrid {
    pub(super) fn rasterize(
        self,
        roi: Roi,
        output: &mut [f32],
        weight_at: impl Fn([f32; 2]) -> f32,
    ) {
        let [left, top] = self.origin;
        let [columns, rows] = self.size;
        interpolate(
            roi,
            output,
            self.step,
            self.origin,
            [left + columns - 1, top + rows - 1],
            self.points,
            weight_at,
        );
    }
}

fn interpolate(
    roi: Roi,
    output: &mut [f32],
    grid: usize,
    [left, top]: [usize; 2],
    [right, bottom]: [usize; 2],
    samples: Vec<[f32; 2]>,
    weight_at: impl Fn([f32; 2]) -> f32,
) {
    let columns = right - left + 1;
    let weights: Vec<_> = samples.into_iter().map(weight_at).collect();
    let end_x = roi.width.min(right * grid);
    let end_y = roi.height.min(bottom * grid);
    let inverse_grid_area = 1.0 / (grid * grid) as f32;
    lx_par::par_bands_mut(output, roi.width, 16_384 / roi.width, |start, band| {
        for (y, row) in (start..).zip(band.chunks_exact_mut(roi.width)) {
            if y < top * grid || y >= end_y {
                continue;
            }
            let y_weight = y % grid;
            let row_index = (y / grid - top) * columns;
            for (x, weight) in (left * grid..end_x).zip(&mut row[left * grid..end_x]) {
                let x_weight = x % grid;
                let i = row_index + x / grid - left;
                let row_mix =
                    |i| weights[i] * (grid - x_weight) as f32 + weights[i + 1] * x_weight as f32;
                let upper = row_mix(i) * (grid - y_weight) as f32;
                let lower = row_mix(i + columns) * y_weight as f32;
                *weight = (upper + lower) * inverse_grid_area;
            }
        }
    });
}

pub(super) fn bounds(points: impl Iterator<Item = [f32; 2]>) -> ([f32; 2], [f32; 2]) {
    let mut min = [f32::MAX; 2];
    let mut max = [f32::MIN_POSITIVE; 2];
    for [x, y] in points {
        min = [min[0].min(x), min[1].min(y)];
        max = [max[0].max(x), max[1].max(y)];
    }
    (min, max)
}
