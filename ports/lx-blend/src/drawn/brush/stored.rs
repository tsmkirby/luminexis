// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/masks/brush.c.

use super::{RasterError, Sample};
use crate::drawn::{PointTransform, stroke::valid_coord};
use std::f32::consts::{PI, TAU};

const INVALID: [f32; 2] = [-f32::MAX; 2];

/// Stored brush control points. Pressure is already applied to size, density or hardness.
#[derive(Clone, Copy, Debug)]
pub struct Knot {
    pub corner: [f32; 2],
    pub incoming: [f32; 2],
    pub outgoing: [f32; 2],
    pub border: [f32; 2],
    pub density: f32,
    pub hardness: f32,
}

#[derive(Clone, Copy)]
struct Segment {
    controls: [[f32; 2]; 4],
    radius: [f32; 2],
    hardness: [f32; 2],
    density: [f32; 2],
}

#[derive(Clone, Copy)]
struct Edge {
    center: [f32; 2],
    border: [f32; 2],
}

/// Sample stored knots in unscaled blend-stage coordinates.
pub fn sample_stored(
    knots: &[Knot],
    image_size: [u32; 2],
    transform: &impl PointTransform,
) -> Result<Vec<Sample>, RasterError> {
    if knots.len() < 2 || image_size.contains(&0) {
        return Err(RasterError::InvalidGeometry);
    }
    let [width, height] = image_size.map(|v| v as f32);
    let min = width.min(height);
    let scale = |[x, y]: [f32; 2]| [x * width, y * height];
    let knots: Vec<_> = knots
        .iter()
        .map(|k| Knot {
            corner: scale(k.corner),
            incoming: scale(k.incoming),
            outgoing: scale(k.outgoing),
            border: k.border.map(|v| v * min),
            ..*k
        })
        .collect();
    if knots.iter().any(|k| {
        !k.corner
            .into_iter()
            .chain(k.incoming)
            .chain(k.outgoing)
            .all(valid_coord)
            || k.border.into_iter().any(|r| r < 0.0 || !valid_coord(r))
            || !(0.0..=1.0).contains(&k.hardness)
            || !(0.0..=1.0).contains(&k.density)
    }) {
        return Err(RasterError::InvalidGeometry);
    }
    let count = knots.len();
    let cursor = |n: usize| {
        let n = n % (2 * count);
        if n < count { n } else { 2 * count - n - 1 }
    };
    let mut samples = Vec::<Sample>::new();
    let mut clockwise = true;
    let mut start_stamp = false;
    for n in 0..2 * count {
        let (i, j, k) = (cursor(n), cursor(n + 1), cursor(n + 2));
        let segment = Segment::new(knots[i], knots[j], clockwise);
        let [hardness, density] = [segment.hardness[0], segment.density[0]];
        if (hardness - segment.hardness[1]).abs() > 0.05
            || (density - segment.density[1]).abs() > 0.05
            || (start_stamp && n == 2 * count - 1)
        {
            if n == 0 {
                start_stamp = true;
            } else {
                let last = *samples.last().ok_or(RasterError::InvalidGeometry)?;
                add_arc(
                    &mut samples,
                    last.center,
                    last.border,
                    Arc::Full,
                    hardness,
                    density,
                )?;
            }
        }
        let cap = i == j;
        if n > 0 && (segment.radius[0] - segment.radius[1]).abs() > 0.0001 {
            add_cap(&mut samples, hardness, density)?;
        }
        if cap {
            add_cap(&mut samples, hardness, density)?;
            clockwise = !clockwise;
            continue;
        }
        let mut start = segment.sample(0.0);
        let mut end = segment.sample(1.0);
        let mut last = segment.subdivide(0.0, 1.0, &mut start, &mut end, &mut samples)?;
        if last.border == INVALID {
            let previous = samples
                .len()
                .checked_sub(2)
                .map_or([0.0; 2], |i| samples[i].border);
            let tail = samples.last_mut().unwrap();
            if tail.border == INVALID {
                tail.border = previous;
            }
            last.border = tail.border;
        }
        samples.push(last);
        if count >= 3 {
            let next = Segment::new(knots[j], knots[k], clockwise);
            let mut border = next.edge(0.0, next.radius[0]).border;
            if border == INVALID {
                border = next.edge(0.0001, next.radius[0]).border;
            }
            if border != INVALID && (0..2).any(|c| (border[c] - last.border[c]).abs() > 1.0) {
                // Both traversal signs are nonzero when passed to the C gap function.
                add_arc(
                    &mut samples,
                    last.center,
                    last.border,
                    Arc::Turn(border),
                    last.hardness,
                    last.density,
                )?;
            }
        }
    }
    let mut centers: Vec<_> = samples.iter().map(|sample| sample.center).collect();
    let mut borders: Vec<_> = samples.iter().map(|sample| sample.border).collect();
    if !transform.forward(&mut centers) || !transform.forward(&mut borders) {
        return Err(RasterError::TransformFailed);
    }
    for ((sample, center), border) in samples.iter_mut().zip(centers).zip(borders) {
        sample.center = center;
        sample.border = border;
    }
    Ok(samples)
}

impl Segment {
    fn new(a: Knot, b: Knot, clockwise: bool) -> Self {
        let (outgoing, incoming) = if clockwise {
            (a.outgoing, b.incoming)
        } else {
            (a.incoming, b.outgoing)
        };
        Self {
            controls: [a.corner, outgoing, incoming, b.corner],
            radius: [a.border[1], b.border[0]],
            hardness: [a.hardness, b.hardness],
            density: [a.density, b.density],
        }
    }

    fn sample(self, t: f64) -> Edge {
        let [a, b] = self.radius;
        let radius = f64::from(a) + (t * t) * (f64::from(b - a) * (3.0 - t * 2.0));
        self.edge(t as f32, radius as f32)
    }

    fn edge(self, t: f32, radius: f32) -> Edge {
        let ti = 1.0 - t;
        let ti2 = ti * ti;
        let t2 = t * t;
        let mix = t * ti;
        let ti3 = ti * 3.0;
        let [a, b, c, d] = [ti * ti2, mix * ti3, t2 * ti3, t * t2];
        let [p, q, r, s] = self.controls;
        let center = std::array::from_fn(|i| (p[i] * a + q[i] * b) + (r[i] * c + s[i] * d));
        let mix = 2.0 * mix;
        let [a, b, c, d] = [3.0 * ti2, 3.0 * (ti2 - mix), 3.0 * (mix - t2), 3.0 * t2];
        let [dx, dy] = std::array::from_fn(|i| (q[i] * b - p[i] * a) + (r[i] * c + s[i] * d));
        let border = if dx == 0.0 && dy == 0.0 {
            INVALID
        } else {
            let inverse = 1.0 / dx.hypot(dy);
            [
                center[0] + (dy * radius) * inverse,
                center[1] - (dx * radius) * inverse,
            ]
        };
        Edge { center, border }
    }

    fn subdivide(
        self,
        lo: f64,
        hi: f64,
        start: &mut Edge,
        end: &mut Edge,
        samples: &mut Vec<Sample>,
    ) -> Result<Sample, RasterError> {
        let truncate =
            |point: [f32; 2]| point.map(|v| if v == -f32::MAX { i32::MIN } else { v as i32 });
        if hi - lo >= f64::from(0.0001f32)
            && (truncate(start.center) != truncate(end.center)
                || truncate(start.border) != truncate(end.border))
        {
            let mid = (lo + hi) * 0.5;
            let mut midpoint = self.sample(mid);
            let left = self.subdivide(lo, mid, start, &mut midpoint, samples)?;
            return self.subdivide(
                mid,
                hi,
                &mut Edge {
                    center: left.center,
                    border: left.border,
                },
                end,
                samples,
            );
        }
        if end.border == INVALID {
            end.border = start.border;
        } else if start.border == INVALID {
            start.border = end.border;
        }
        let interpolate = |[a, b]: [f32; 2]| (f64::from(a) + hi * f64::from(b - a)) as f32;
        let last = Sample {
            center: end.center,
            border: end.border,
            hardness: interpolate(self.hardness),
            density: interpolate(self.density),
        };
        let [a, b] = [truncate(start.border), truncate(end.border)];
        if (0..2).any(|i| a[i].wrapping_sub(b[i]).unsigned_abs() > 2)
            && start.border != INVALID
            && end.border != INVALID
        {
            add_arc(
                samples,
                end.center,
                start.border,
                Arc::Shortest(end.border),
                last.hardness,
                last.density,
            )?;
        }
        samples.push(last);
        Ok(last)
    }
}

fn add_cap(samples: &mut Vec<Sample>, hardness: f32, density: f32) -> Result<(), RasterError> {
    let last = *samples.last().ok_or(RasterError::InvalidGeometry)?;
    let opposite = std::array::from_fn(|c| 2.0 * last.center[c] - last.border[c]);
    add_arc(
        samples,
        last.center,
        last.border,
        Arc::Turn(opposite),
        hardness,
        density,
    )
}

enum Arc {
    Full,
    Turn([f32; 2]),
    Shortest([f32; 2]),
}

fn add_arc(
    samples: &mut Vec<Sample>,
    center: [f32; 2],
    border: [f32; 2],
    arc: Arc,
    hardness: f32,
    density: f32,
) -> Result<(), RasterError> {
    let polar = |[x, y]: [f32; 2]| {
        let dx = x - center[0];
        let dy = y - center[1];
        (dy.atan2(dx), dy.hypot(dx))
    };
    let (mut first, radius) = polar(border);
    let (delta, end_radius, length) = match arc {
        Arc::Full => (
            TAU,
            radius,
            (std::f64::consts::TAU * f64::from(radius)) as usize,
        ),
        Arc::Shortest(next) => {
            let (end, end_radius) = polar(next);
            first = (first + TAU) % TAU;
            let mut delta = (end + TAU) % TAU - first;
            if delta.abs() > PI {
                delta -= TAU.copysign(delta);
            }
            (
                delta,
                end_radius,
                (delta.abs() * radius.max(end_radius)) as usize,
            )
        }
        Arc::Turn(next) => {
            let (mut end, end_radius) = polar(next);
            if end < first {
                end += TAU;
            }
            let delta = end - first;
            (
                delta,
                end_radius,
                (delta.abs() * radius.max(end_radius)) as usize,
            )
        }
    };
    if length < 2 {
        return Ok(());
    }
    samples
        .try_reserve(length - 1)
        .map_err(|_| RasterError::InvalidGeometry)?;
    let angle_step = delta / length as f32;
    let radius_step = (end_radius - radius) / length as f32;
    let mut angle = first + angle_step;
    let mut radius = radius + radius_step;
    for _ in 1..length {
        let (sin, cos) = angle.sin_cos();
        let border = [center[0] + radius * cos, center[1] + radius * sin];
        samples.push(Sample {
            center,
            border,
            hardness,
            density,
        });
        radius += radius_step;
        angle += angle_step;
    }
    Ok(())
}
