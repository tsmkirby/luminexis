// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/masks/gradient.c.

use super::{
    PointTransform, RasterError,
    grid::{bounds, grid_points, roi_step, sample_grid, valid_roi, validate_plane},
};
use crate::Roi;

#[cfg_attr(not(target_os = "windows"), link(name = "m"))]
unsafe extern "C" {
    fn erff(value: f32) -> f32;
}

#[derive(Clone, Copy, Debug)]
pub struct Gradient {
    pub anchor: [f32; 2],
    pub rotation_degrees: f32,
    pub compression: f32,
    pub curvature: f32,
    pub sigmoidal: bool,
}

/// The native point-transform and ramp preparation shared with GPU producers.
pub struct GradientGrid {
    pub step: usize,
    pub columns: usize,
    pub points: Vec<[f32; 2]>,
    pub ramp: GradientRamp,
}

pub struct GradientRamp {
    pub sin: f32,
    pub cos: f32,
    pub offset: [f32; 2],
    pub inverse_diagonal: f32,
    pub diagonal: f32,
    pub curvature: f32,
    pub cutoff: f32,
    pub lut_zero: i32,
    pub lut: Vec<f32>,
}

impl Gradient {
    /// Prepare the backtransformed ROI grid and the shipped linear/erf ramp.
    pub fn prepare_roi(
        self,
        image_size: [u32; 2],
        roi: Roi,
        transform: &impl PointTransform,
    ) -> Result<GradientGrid, RasterError> {
        if !valid_roi(roi) || roi.width == 0 || roi.height == 0 {
            return Err(RasterError::InvalidGeometry);
        }
        let step = roi_step(roi.scale);
        let right = roi.width.div_ceil(step);
        let bottom = roi.height.div_ceil(step);
        let ramp = self.prepare_ramp(image_size)?;
        let points = grid_points(roi, transform, step, [0, 0], [right, bottom])?;
        Ok(GradientGrid {
            step,
            columns: right + 1,
            points,
            ramp,
        })
    }

    /// Render the full gradient at its unscaled stage registration.
    pub fn rasterize(
        self,
        image_size: [u32; 2],
        transform: &impl PointTransform,
    ) -> Result<(Roi, Vec<f32>), RasterError> {
        let [w, h] = image_size.map(|size| size as f32);
        let mut corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
        if !transform.forward(&mut corners) {
            return Err(RasterError::TransformFailed);
        }
        // The shipped bounding loop uses the gradient's three control points.
        let ([xmin, ymin], [xmax, ymax]) = bounds(corners.into_iter().take(3));
        let roi = Roi {
            x: xmin as i32,
            y: ymin as i32,
            width: (xmax - xmin) as usize,
            height: (ymax - ymin) as usize,
            scale: 1.0,
        };
        let mut output = vec![0.0; roi.area().ok_or(RasterError::InvalidGeometry)?];
        self.fill(image_size, roi, transform, &mut output, 8)?;
        Ok((roi, output))
    }

    /// Render a tightly packed gradient at a scaled stage ROI.
    pub fn rasterize_roi(
        self,
        image_size: [u32; 2],
        roi: Roi,
        transform: &impl PointTransform,
        output: &mut [f32],
    ) -> Result<(), RasterError> {
        self.fill(image_size, roi, transform, output, roi_step(roi.scale))
    }

    fn fill(
        self,
        image_size: [u32; 2],
        roi: Roi,
        transform: &impl PointTransform,
        output: &mut [f32],
        grid: usize,
    ) -> Result<(), RasterError> {
        validate_plane(roi, output)?;
        if output.is_empty() {
            self.validate(image_size)?;
            return Ok(());
        }
        let ramp = self.prepare_ramp(image_size)?;
        sample_grid(
            roi,
            transform,
            output,
            grid,
            [0, 0],
            [roi.width.div_ceil(grid), roi.height.div_ceil(grid)],
            |point| ramp.sample(point),
        )
    }

    fn validate(self, [w, h]: [u32; 2]) -> Result<(), RasterError> {
        if w == 0
            || h == 0
            || !self.anchor.into_iter().all(f32::is_finite)
            || !self.rotation_degrees.is_finite()
            || !self.compression.is_finite()
            || !self.curvature.is_finite()
        {
            return Err(RasterError::InvalidGeometry);
        }
        Ok(())
    }

    fn prepare_ramp(self, image_size: [u32; 2]) -> Result<GradientRamp, RasterError> {
        self.validate(image_size)?;
        let [w, h] = image_size.map(|size| size as f32);
        let diagonal = w.hypot(h);
        let scale = 1.0 / diagonal;
        let compression = self.compression.max(0.001);
        let cutoff = 4.0 * compression;
        let lut_max = ((compression * diagonal) * 4.0).ceil();
        if lut_max >= (i32::MAX / 2 - 1) as f32 {
            return Err(RasterError::InvalidGeometry);
        }
        let lut_max = lut_max as i32;
        // The shipped scalar sigmoid loop divides the scales directly.
        let lut_step = if self.sigmoidal {
            scale / compression
        } else {
            (1.0 / compression) * scale
        };
        let lut: Vec<_> = (-lut_max..=lut_max + 1)
            .map(|index| {
                let argument = index as f32 * lut_step;
                let ramp = if self.sigmoidal {
                    // The platform C math library supplies the same entry point as darktable.
                    unsafe { erff(argument) }
                } else {
                    argument
                };
                (0.5 * (ramp + 1.0)).clamp(0.0, 1.0)
            })
            .collect();
        let (sin, cos) =
            (-self.rotation_degrees * (std::f32::consts::PI * (1.0 / 180.0))).sin_cos();
        let [ax, ay] = [self.anchor[0] * w, self.anchor[1] * h];
        let offset_x = cos * ax + sin * ay;
        let offset_y = sin * ax - cos * ay;
        Ok(GradientRamp {
            sin,
            cos,
            offset: [offset_x, offset_y],
            inverse_diagonal: scale,
            diagonal,
            curvature: self.curvature,
            cutoff,
            lut_zero: lut_max,
            lut,
        })
    }
}

impl GradientRamp {
    fn sample(&self, [x, y]: [f32; 2]) -> f32 {
        let [offset_x, offset_y] = self.offset;
        let tangent = ((self.cos * x - offset_x) + self.sin * y) * self.inverse_diagonal;
        let normal = ((self.sin * x - offset_y) - self.cos * y) * self.inverse_diagonal;
        let distance = normal - self.curvature * (tangent * tangent);
        if distance <= -self.cutoff {
            return 0.0;
        }
        if distance >= self.cutoff {
            return 1.0;
        }
        let index = distance * self.diagonal;
        let low = index as i32;
        let high = (index + 1.0) as i32;
        let fraction = index - low as f32;
        let complement = (1.0 - index) + low as f32;
        self.lut[(self.lut_zero + low) as usize] * complement
            + self.lut[(self.lut_zero + high) as usize] * fraction
    }
}
