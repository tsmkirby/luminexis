// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/masks/ellipse.c.

use super::{
    PointTransform, RasterError, ShapeGrid,
    grid::{prepare_shape_grid, rasterize_full, valid_roi, validate_plane},
};
use crate::Roi;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[derive(Clone, Copy, Debug)]
pub struct Ellipse {
    pub center: [f32; 2],
    pub radii: [f32; 2],
    pub rotation_degrees: f32,
    pub feather: f32,
    pub proportional_feather: bool,
}

struct Geometry {
    center: [f32; 2],
    radii: [f32; 2],
    outer: [f32; 2],
    angle: f32,
}

impl Ellipse {
    fn geometry(self, [width, height]: [u32; 2], sort_axes: bool) -> Result<Geometry, RasterError> {
        if width == 0
            || height == 0
            || !self.rotation_degrees.is_finite()
            || !self.center.into_iter().all(f32::is_finite)
            || !self.radii.into_iter().all(|r| r.is_finite() && r >= 0.0)
            || !self.feather.is_finite()
            || self.feather < 0.0
        {
            return Err(RasterError::InvalidGeometry);
        }
        let min_dim = width.min(height) as f32;
        let mut radii = self.radii.map(|r| r * min_dim);
        let mut outer = self.radii.map(|r| {
            let r = if self.proportional_feather {
                r * (1.0 + self.feather)
            } else {
                r + self.feather
            };
            r * min_dim
        });
        if outer[0] + outer[1] >= i32::MAX as f32 / TAU {
            return Err(RasterError::InvalidGeometry);
        }
        let mut rotation = self.rotation_degrees;
        if sort_axes && radii[0] < radii[1] {
            radii.swap(0, 1);
            outer.swap(0, 1);
            rotation -= 90.0;
        }
        Ok(Geometry {
            center: [
                self.center[0] * width as f32,
                self.center[1] * height as f32,
            ],
            radii,
            outer,
            // GCC multiplies the stored float pi by the rounded reciprocal of 180.
            angle: rotation * (PI * (1.0 / 180.0)),
        })
    }

    /// Render the unscaled bounding plane.
    pub fn rasterize(
        self,
        image_size: [u32; 2],
        transform: &impl PointTransform,
    ) -> Result<(Roi, Vec<f32>), RasterError> {
        let g = self.geometry(image_size, true)?;
        let [x, y] = g.center;
        let [a, b] = g.outer;
        let (sa, ca) = g.angle.sin_cos();
        let (sb, cb) = (g.angle - FRAC_PI_2).sin_cos();
        let count = ((PI * (a + b)) * perimeter_correction(a, b)) as usize;
        let mut outline = Vec::with_capacity(count + 5);
        outline.extend([
            [x, y],
            [x + a * ca, y + a * sa],
            [x - a * ca, y - a * sa],
            [x + b * cb, y + b * sb],
            [x - b * cb, y - b * sb],
        ]);
        let step = TAU / count as f32;
        for n in 0..count {
            let (s, c) = (n as f32 * step).sin_cos();
            outline.push([
                x + (a * ca) * c - (b * sa) * s,
                y + (a * sa) * c + (b * ca) * s,
            ]);
        }
        if !transform.forward(&mut outline) {
            return Err(RasterError::TransformFailed);
        }
        rasterize_full(transform, &outline[1..], g.sampler())
    }

    /// Render within the ellipse's padded ROI grid. The caller supplies any background values.
    pub fn rasterize_roi(
        self,
        image_size: [u32; 2],
        roi: Roi,
        transform: &impl PointTransform,
        output: &mut [f32],
    ) -> Result<(), RasterError> {
        validate_plane(roi, output)?;
        let (grid, coefficients) = self.prepare_roi(image_size, roi, transform)?;
        if let Some(grid) = grid {
            grid.rasterize(roi, output, ellipse_sampler(coefficients));
        }
        Ok(())
    }

    /// Prepare clipped sampling points, squared radii and rotation coefficients.
    pub fn prepare_roi(
        self,
        image_size: [u32; 2],
        roi: Roi,
        transform: &impl PointTransform,
    ) -> Result<(Option<ShapeGrid>, [f32; 8]), RasterError> {
        let g = self.geometry(image_size, false)?;
        if !valid_roi(roi) {
            return Err(RasterError::InvalidGeometry);
        }
        let coefficients = g.coefficients();
        if roi.width == 0 || roi.height == 0 {
            return Ok((None, coefficients));
        }
        let [x, y] = g.center;
        let [a, b] = g.outer;
        let (sa, ca) = g.angle.sin_cos();
        let perimeter =
            (std::f64::consts::PI * f64::from(a + b)) * f64::from(perimeter_correction(a, b));
        let count = (perimeter as usize).min(360);
        if count == 0 {
            return Ok((None, coefficients));
        }
        let step = TAU / count as f32;
        let mut outline: Vec<_> = (0..count)
            .map(|n| {
                let (s, c) = (n as f32 * step).sin_cos();
                [
                    x + (a * ca) * c - (b * sa) * s,
                    y + (a * sa) * c + (b * ca) * s,
                ]
            })
            .collect();
        if !transform.forward(&mut outline) {
            return Err(RasterError::TransformFailed);
        }
        Ok((prepare_shape_grid(roi, transform, outline)?, coefficients))
    }
}

impl Geometry {
    fn sampler(&self) -> impl Fn([f32; 2]) -> f32 + Sync + use<> {
        ellipse_sampler(self.coefficients())
    }

    fn coefficients(&self) -> [f32; 8] {
        let [x, y] = self.center;
        let [a, b] = self.radii.map(|v| v * v);
        let [ta, tb] = self.outer.map(|v| v * v);
        let (sa, ca) = self.angle.sin_cos();
        [x, y, a, b, ta, tb, sa, ca]
    }
}

fn ellipse_sampler([x, y, a, b, ta, tb, sa, ca]: [f32; 8]) -> impl Fn([f32; 2]) -> f32 + Sync {
    move |[px, py]| {
        let dx = px - x;
        let dy = py - y;
        let l2 = dx * dx + dy * dy;
        let l = l2.sqrt();
        let (nx, ny) = if l2 == 0.0 {
            (0.0, 1.0)
        } else {
            (dx / l, dy / l)
        };
        let rx = nx * ca + ny * sa;
        let ry = ny * ca - nx * sa;
        let cos2 = rx * rx;
        let sin2 = ry * ry;
        let inner = (a * b) / (a * sin2 + b * cos2);
        let outer = (ta * tb) / (ta * sin2 + tb * cos2);
        let f = ((outer - l2) / (outer - inner)).max(0.0).min(1.0);
        f * f
    }
}

fn perimeter_correction(a: f32, b: f32) -> f32 {
    let lambda = (a - b) / (a + b);
    let factor = 3.0 * (lambda * lambda);
    1.0 + factor / (10.0 + (4.0 - factor).sqrt())
}
