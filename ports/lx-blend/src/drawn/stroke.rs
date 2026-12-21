// SPDX-License-Identifier: GPL-3.0-or-later
use super::RasterError;
use crate::Roi;

pub(super) fn valid_coord(value: f32) -> bool {
    value.abs() <= (i32::MAX / 4) as f32
}

pub(super) fn padded_bounds((min, max): ([f32; 2], [f32; 2])) -> Result<Roi, RasterError> {
    if !min.into_iter().chain(max).all(valid_coord) || max[0] < min[0] || max[1] < min[1] {
        return Err(RasterError::InvalidGeometry);
    }
    Ok(Roi {
        x: (min[0] - 2.0) as i32,
        y: (min[1] - 2.0) as i32,
        width: (max[0] - min[0] + 4.0) as usize,
        height: (max[1] - min[1] + 4.0) as usize,
        scale: 1.0,
    })
}

pub(super) fn local([x, y]: [f32; 2], roi: Roi) -> [f32; 2] {
    [x * roi.scale - roi.x as f32, y * roi.scale - roi.y as f32]
}

pub(super) fn stamp(output: &mut [f32], roi: Roi, x: i32, y: i32, weight: f32) {
    if let Some(index) = index(roi, x, y) {
        output[index] = output[index].max(weight);
    }
}

pub(super) fn index(roi: Roi, x: i32, y: i32) -> Option<usize> {
    if (x as usize) < roi.width && (y as usize) < roi.height {
        Some(y as usize * roi.width + x as usize)
    } else {
        None
    }
}
