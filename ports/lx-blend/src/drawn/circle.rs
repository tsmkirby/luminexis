// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/masks/circle.c.

use super::{
    PointTransform, RasterError, ShapeGrid,
    grid::{prepare_shape_grid, rasterize_full, valid_roi, validate_plane},
};
use crate::Roi;

#[derive(Clone, Copy, Debug)]
pub struct Circle {
    pub center: [f32; 2],
    pub radius: f32,
    pub feather: f32,
}

struct Geometry {
    center: [f32; 2],
    outer: f32,
    outer_squared: f32,
    inverse_falloff: f32,
}

impl Circle {
    fn geometry(self, [width, height]: [u32; 2]) -> Result<Geometry, RasterError> {
        if width == 0
            || height == 0
            || !self.center.into_iter().all(f32::is_finite)
            || !self.radius.is_finite()
            || self.radius < 0.0
            || !self.feather.is_finite()
            || self.feather < 0.0
        {
            return Err(RasterError::InvalidGeometry);
        }
        let min_dim = width.min(height) as f32;
        let radius = self.radius * min_dim;
        let outer = (self.radius + self.feather) * min_dim;
        let outer_squared = outer * outer;
        if !outer_squared.is_finite() || outer * std::f32::consts::TAU >= i32::MAX as f32 {
            return Err(RasterError::InvalidGeometry);
        }
        Ok(Geometry {
            center: [
                self.center[0] * width as f32,
                self.center[1] * height as f32,
            ],
            outer,
            outer_squared,
            inverse_falloff: 1.0 / (outer_squared - radius * radius),
        })
    }

    /// Render the unscaled bounding plane, with its origin in stage coordinates.
    pub fn rasterize(
        self,
        image_size: [u32; 2],
        transform: &impl PointTransform,
    ) -> Result<(Roi, Vec<f32>), RasterError> {
        let g = self.geometry(image_size)?;
        let [cx, cy] = g.center;
        let count = ((std::f32::consts::TAU * g.outer) as usize).max(10);
        let step = std::f32::consts::TAU / count as f32;
        let mut outline = Vec::with_capacity(count + 1);
        outline.push(g.center);
        for n in 0..count {
            let (sin, cos) = (n as f32 * step).sin_cos();
            outline.push([cx + g.outer * cos, cy + g.outer * sin]);
        }
        if !transform.forward(&mut outline) {
            return Err(RasterError::TransformFailed);
        }
        rasterize_full(transform, &outline[1..], |point| g.weight(point, false))
    }

    /// Render a tightly packed mask for the supplied scaled stage ROI.
    pub fn rasterize_roi(
        self,
        image_size: [u32; 2],
        roi: Roi,
        transform: &impl PointTransform,
        output: &mut [f32],
    ) -> Result<(), RasterError> {
        let g = self.geometry(image_size)?;
        validate_plane(roi, output)?;
        output.fill(0.0);
        if let Some(grid) = g.prepare_roi(roi, transform)? {
            grid.rasterize(roi, output, |point| g.weight(point, true));
        }
        Ok(())
    }

    /// Prepare clipped sampling points and the center, outer radius squared and inverse falloff.
    pub fn prepare_roi(
        self,
        image_size: [u32; 2],
        roi: Roi,
        transform: &impl PointTransform,
    ) -> Result<(Option<ShapeGrid>, [f32; 4]), RasterError> {
        let g = self.geometry(image_size)?;
        if !valid_roi(roi) {
            return Err(RasterError::InvalidGeometry);
        }
        let [cx, cy] = g.center;
        let coefficients = [cx, cy, g.outer_squared, g.inverse_falloff];
        Ok((g.prepare_roi(roi, transform)?, coefficients))
    }
}

impl Geometry {
    fn prepare_roi(
        &self,
        roi: Roi,
        transform: &impl PointTransform,
    ) -> Result<Option<ShapeGrid>, RasterError> {
        if roi.width == 0 || roi.height == 0 {
            return Ok(None);
        }
        let [cx, cy] = self.center;
        let count = (std::f32::consts::TAU * self.outer_squared).min(360.0) as usize;
        let count = count.next_multiple_of(8);
        if count == 0 {
            return Ok(None);
        }
        let step = std::f32::consts::TAU / count as f32;
        let mut outline = Vec::with_capacity(count);
        for n in 0..count / 8 {
            let (sin, cos) = (n as f32 * step).sin_cos();
            let x = self.outer * cos;
            let y = self.outer * sin;
            outline.extend([
                [cx + x, cy + y],
                [cx + x, cy - y],
                [cx - x, cy + y],
                [cx - x, cy - y],
                [cx + y, cy + x],
                [cx + y, cy - x],
                [cx - y, cy + x],
                [cx - y, cy - x],
            ]);
        }
        if !transform.forward(&mut outline) {
            return Err(RasterError::TransformFailed);
        }
        prepare_shape_grid(roi, transform, outline)
    }

    fn weight(&self, [x, y]: [f32; 2], grid_sample: bool) -> f32 {
        let dx = x - self.center[0];
        let dy = y - self.center[1];
        let excess = if grid_sample {
            (self.outer_squared - dx * dx) - dy * dy
        } else {
            self.outer_squared - (dx * dx + dy * dy)
        };
        let ratio = excess * self.inverse_falloff;
        let clipped = if grid_sample {
            ratio.clamp(0.0, 1.0)
        } else {
            ratio.max(0.0).min(1.0)
        };
        clipped * clipped
    }
}
