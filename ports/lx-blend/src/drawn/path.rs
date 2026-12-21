// SPDX-License-Identifier: GPL-3.0-or-later
//! Polygon fill and falloff from a sampled closed path in blend-stage coordinates.

use super::{RasterError, grid, stroke};
use crate::Roi;

#[path = "path_stored.rs"]
mod stored;
pub use stored::{Knot, SampledPath, sample_stored};

#[derive(Clone, Copy, Debug)]
pub enum Border {
    Point([f32; 2]),
    /// Use this sample's border in place of skipped borders, then resume there.
    SkipTo(usize),
    /// Use the previous border for the remaining center samples.
    End,
}

/// Sampled path with control pairs omitted. Skip indices are relative to these slices.
pub struct Outline<'a> {
    pub centers: &'a [[f32; 2]],
    pub borders: &'a [Border],
}

impl Outline<'_> {
    pub fn rasterize_full(&self) -> Result<(Roi, Vec<f32>), RasterError> {
        self.validate()?;
        let roi = stroke::padded_bounds(self.bounds())?;
        let mut output = vec![0.0; roi.area().ok_or(RasterError::InvalidGeometry)?];
        fill_full(self.centers, roi, &mut output);
        self.falloff(roi, &mut output, false)?;
        Ok((roi, output))
    }

    /// Write the closed path and its feather into a zero-initialized ROI plane.
    pub fn rasterize_roi(&self, roi: Roi, output: &mut [f32]) -> Result<(), RasterError> {
        grid::validate_plane(roi, output)?;
        let prepared = self.prepare_roi(roi)?;
        if prepared.fill {
            output.fill(1.0);
        }
        if let Some((points, bounds)) = prepared.polygon {
            fill_roi(&points, bounds, roi, output);
        }
        for (center, border) in prepared.radials {
            falloff_segment(center, border, roi, output, true)?;
        }
        Ok(())
    }

    /// Clip closed-path geometry and resolve border skip indices for ROI rasterization.
    pub fn prepare_roi(&self, roi: Roi) -> Result<RoiPath, RasterError> {
        if !grid::valid_roi(roi) {
            return Err(RasterError::InvalidGeometry);
        }
        self.validate()?;
        let mut prepared = RoiPath::default();
        if roi.width == 0 || roi.height == 0 {
            return Ok(prepared);
        }
        let centers: Vec<_> = self
            .centers
            .iter()
            .map(|&p| stroke::local(p, roi))
            .collect();
        let mut borders = self.borders.to_vec();
        let mut index = 0;
        while let Some(border) = borders.get_mut(index) {
            match *border {
                Border::Point(point) => *border = Border::Point(stroke::local(point, roi)),
                Border::SkipTo(next) => {
                    index = next;
                    continue;
                }
                Border::End => break,
            }
            index += 1;
        }
        let local = Outline {
            centers: &centers,
            borders: &borders,
        };
        if local
            .centers
            .iter()
            .flatten()
            .any(|&v| !stroke::valid_coord(v))
            || local
                .border_points()
                .flatten()
                .any(|v| !stroke::valid_coord(v))
        {
            return Err(RasterError::InvalidGeometry);
        }
        let [width, height] = [roi.width as i32, roi.height as i32];
        let interior = |x: f32, y: f32| {
            x > 1.0 && y > 1.0 && x < (width - 2) as f32 && y < (height - 2) as f32
        };
        let center_inside = centers.iter().any(|&[x, y]| interior(x.trunc(), y.trunc()));
        let mut encircles = false;
        if !center_inside {
            let mut last = -9999;
            for &[x, y] in &centers {
                let y = y as i32;
                if y != last && y == height / 2 && x > (width / 2) as f32 {
                    encircles = !encircles;
                }
                last = y;
            }
        }
        if !center_inside && !encircles && !local.border_points().any(|[x, y]| interior(x, y)) {
            return Ok(prepared);
        }
        if center_inside && !encircles {
            let mut clipped = centers.clone();
            if crop(&mut clipped, width, height) {
                prepared.polygon = Some((clipped, local.bounds()));
            } else {
                encircles = true;
            }
        }
        prepared.fill = encircles;
        if !encircles {
            local.visit_falloff(true, |center, border| {
                checked_length_squared(center, border)?;
                prepared.radials.push((center, border));
                Ok(())
            })?;
        }
        Ok(prepared)
    }

    fn validate(&self) -> Result<(), RasterError> {
        if self.centers.len() < 3
            || self.centers.len() != self.borders.len()
            || self
                .centers
                .iter()
                .flatten()
                .any(|&v| !stroke::valid_coord(v))
            || self
                .borders
                .iter()
                .enumerate()
                .any(|(i, border)| match *border {
                    Border::Point(p) => !p.into_iter().all(stroke::valid_coord),
                    Border::SkipTo(next) => next <= i || next >= self.borders.len(),
                    Border::End => i == 0,
                })
        {
            return Err(RasterError::InvalidGeometry);
        }
        Ok(())
    }

    fn border_points(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        let mut index = 0;
        std::iter::from_fn(move || {
            loop {
                match *self.borders.get(index)? {
                    Border::Point(point) => {
                        index += 1;
                        return Some(point);
                    }
                    Border::SkipTo(next) => index = next,
                    Border::End => return None,
                }
            }
        })
    }

    fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        grid::bounds(self.border_points().chain(self.centers.iter().copied()))
    }

    fn falloff(&self, roi: Roi, output: &mut [f32], tiled: bool) -> Result<(), RasterError> {
        self.visit_falloff(tiled, |center, border| {
            falloff_segment(center, border, roi, output, tiled)
        })
    }

    fn visit_falloff(
        &self,
        tiled: bool,
        mut visit: impl FnMut([i32; 2], [i32; 2]) -> Result<(), RasterError>,
    ) -> Result<(), RasterError> {
        let mut next = None;
        let mut last = ([-100; 2], [-100; 2]);
        for (i, &[x, y]) in self.centers.iter().enumerate() {
            let p0 = if tiled {
                [(x + 0.5).floor() as i32, y.ceil() as i32]
            } else {
                [x as i32, y as i32]
            };
            let mut border = self.borders[next.unwrap_or(i)];
            if next == Some(i) {
                next = None;
            }
            let p1 = loop {
                match border {
                    Border::Point(point) => break point.map(|v| v as i32),
                    Border::SkipTo(resume) => {
                        next = Some(resume);
                        border = self.borders[resume];
                    }
                    Border::End if i > 0 => match self.borders[i - 1] {
                        Border::Point(point) => {
                            next = Some(i - 1);
                            break point.map(|v| v as i32);
                        }
                        _ => return Err(RasterError::InvalidGeometry),
                    },
                    Border::End => return Err(RasterError::InvalidGeometry),
                }
            };
            if last != (p0, p1) {
                visit(p0, p1)?;
                last = (p0, p1);
            }
        }
        Ok(())
    }
}

/// Clipped polygon and radial segments. All coordinates are in ROI pixels.
#[derive(Default)]
pub struct RoiPath {
    pub fill: bool,
    pub polygon: Option<(Vec<[f32; 2]>, ([f32; 2], [f32; 2]))>,
    pub radials: Vec<([i32; 2], [i32; 2])>,
}

fn fill_full(centers: &[[f32; 2]], roi: Roi, output: &mut [f32]) {
    let count = centers.len();
    let [mut last_x, mut last_y] = centers[count - 1].map(|v| v as i32);
    let mut earlier_y = centers[count - 2][1] as i32;
    let mut changed_direction = false;
    let at = |x, y| stroke::index(roi, x - roi.x, y - roi.y);
    for step in 0..2 * count {
        let [x, y] = centers[step % count].map(|v| v as i32);
        if y == last_y {
            continue;
        }
        let mut mark = |xx, yy| {
            if let Some(i) = at(xx, yy) {
                output[i] = 1.0;
            }
        };
        let gap = y - last_y;
        if gap < -1 {
            let inverse = 1.0 / (-gap) as f32;
            for j in y + 1..last_y {
                let nx =
                    ((i64::from(j - y) * i64::from(last_x - x)) as f32 * inverse + x as f32) as i32;
                mark(nx, j);
            }
            earlier_y = y + 2;
            last_y = y + 1;
        } else if gap > 1 {
            let inverse = 1.0 / gap as f32;
            for j in last_y + 1..y {
                let nx = ((i64::from(j - last_y) * i64::from(x - last_x)) as f32 * inverse
                    + last_x as f32) as i32;
                mark(nx, j);
            }
            earlier_y = y - 2;
            last_y = y - 1;
        }
        if i64::from(last_y - earlier_y) * i64::from(last_y - y) > 0 {
            mark(last_x + 1, last_y);
            changed_direction = true;
        }
        if let Some(i) = at(x, y) {
            if changed_direction && step < count && output[i] > 0.0 {
                if let Some(adjacent) = at(if x > roi.x { x - 1 } else { x + 1 }, y) {
                    output[adjacent] = 1.0;
                }
            } else {
                output[i] = 1.0;
                if step < count {
                    changed_direction = false;
                }
            }
        }
        earlier_y = last_y;
        last_y = y;
        last_x = x;
        if step >= count {
            break;
        }
    }
    for row in output.chunks_exact_mut(roi.width) {
        fill_row(row);
    }
}

fn crop(points: &mut [[f32; 2]], width: i32, height: i32) -> bool {
    let Some(start) = points.iter().position(|&[x, y]| {
        x >= 1.0 && y >= 1.0 && x <= (width - 2) as f32 && y <= (height - 1) as f32
    }) else {
        return false;
    };
    let count = points.len();
    for (axis, bound, lower) in [
        (0, 0.0, true),
        (0, (width - 1) as f32, false),
        (1, 0.0, true),
        (1, height as f32, false),
    ] {
        let other = 1 - axis;
        let mut exit = None;
        for k in 0..count {
            let value = points[(k + start) % count][axis];
            if if lower { value < bound } else { value > bound } {
                exit.get_or_insert(k);
            } else if let Some(left) = exit.take() {
                let n = k - left;
                let first = points[(left - 1 + start) % count][other];
                let last = points[(k + start) % count][other];
                let delta = if n == 1 {
                    0.0
                } else {
                    (last - first) / (n - 1) as f32
                };
                for i in 0..n {
                    let point = &mut points[(i + left + start) % count];
                    point[axis] = bound;
                    point[other] = first + i as f32 * delta;
                }
            }
        }
    }
    true
}

fn fill_roi(points: &[[f32; 2]], (min, max): ([f32; 2], [f32; 2]), roi: Roi, output: &mut [f32]) {
    let mut previous = points[points.len() - 1];
    for &point in points {
        let ([xa, ya], [xb, yb]) = if previous[1] > point[1] {
            (point, previous)
        } else {
            (previous, point)
        };
        previous = point;
        let slope = (xa - xb) / (ya - yb);
        for y in (ya.ceil() as i32).max(0)..(yb.ceil() as i32).min(roi.height as i32) {
            let crossing = xa + slope * (y as f32 - ya);
            let floor = crossing.floor();
            let x = floor as i32 + i32::from(floor + 0.5 <= crossing);
            if let Some(index) = stroke::index(roi, x, y) {
                output[index] = 1.0 - output[index];
            }
        }
    }
    let x_start = (min[0].max(0.0) as usize).min(roi.width);
    let x_end = ((max[0] as i64 + 1).max(0) as usize).min(roi.width);
    let y_start = min[1].max(0.0) as usize;
    let y_end = ((max[1] as i64 + 1).max(0) as usize).min(roi.height);
    if x_start < x_end {
        for y in y_start..y_end {
            fill_row(&mut output[y * roi.width + x_start..y * roi.width + x_end]);
        }
    }
}

fn fill_row(row: &mut [f32]) {
    let mut inside = false;
    for value in row {
        if *value == 1.0 {
            inside = !inside;
        }
        if inside {
            *value = 1.0;
        }
    }
}

fn falloff_segment(
    [x, y]: [i32; 2],
    [bx, by]: [i32; 2],
    roi: Roi,
    output: &mut [f32],
    tiled: bool,
) -> Result<(), RasterError> {
    let (dx, dy) = (bx - x, by - y);
    let (lx, ly) = (dx as f32, dy as f32);
    let squared = if tiled {
        checked_length_squared([x, y], [bx, by])? as f32
    } else {
        lx * lx + ly * ly
    };
    let length = (squared.sqrt() + 1.0) as i32;
    let inverse = 1.0 / length as f32;
    let (step_x, step_y) = (lx * inverse, ly * inverse);
    let (x, y, pad_x, pad_y) = if tiled {
        (
            x,
            y,
            if dx < 0 { -1 } else { 1 },
            if dy < 0 { -1 } else { 1 },
        )
    } else {
        (x - roi.x, y - roi.y, -1, -1)
    };
    for i in 0..length {
        let xx = x + (i as f32 * step_x) as i32;
        let yy = y + (i as f32 * step_y) as i32;
        let weight = 1.0 - i as f32 * inverse;
        stroke::stamp(output, roi, xx, yy, weight);
        stroke::stamp(output, roi, xx + pad_x, yy, weight);
        stroke::stamp(output, roi, xx, yy + pad_y, weight);
    }
    Ok(())
}

fn checked_length_squared([x, y]: [i32; 2], [bx, by]: [i32; 2]) -> Result<i32, RasterError> {
    let dx = i64::from(bx) - i64::from(x);
    let dy = i64::from(by) - i64::from(y);
    i32::try_from(dx * dx + dy * dy).map_err(|_| RasterError::InvalidGeometry)
}
