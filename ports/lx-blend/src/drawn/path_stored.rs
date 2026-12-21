// SPDX-License-Identifier: GPL-3.0-or-later
// Based on darktable develop/masks/path.c.

use super::{Border, Outline, RasterError};
use crate::drawn::{PointTransform, stroke::valid_coord};

const INVALID: [f32; 2] = [-f32::MAX; 2];

/// Stored closed Bézier path geometry in normalized image coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Knot {
    pub corner: [f32; 2],
    pub incoming: [f32; 2],
    pub outgoing: [f32; 2],
    pub border: [f32; 2],
}

pub struct SampledPath {
    centers: Vec<[f32; 2]>,
    borders: Vec<Border>,
}

impl SampledPath {
    pub fn outline(&self) -> Outline<'_> {
        Outline {
            centers: &self.centers,
            borders: &self.borders,
        }
    }
}

#[derive(Clone, Copy)]
struct Curve {
    controls: [[f32; 2]; 4],
    radius: [f32; 2],
}

#[derive(Clone, Copy)]
struct Edge {
    center: [f32; 2],
    border: [f32; 2],
}

pub fn sample_stored(
    knots: &[Knot],
    image_size: [u32; 2],
    transform: &impl PointTransform,
) -> Result<SampledPath, RasterError> {
    if knots.len() < 3 || image_size.contains(&0) {
        return Err(RasterError::InvalidGeometry);
    }
    let clockwise = knots
        .iter()
        .zip(knots.iter().cycle().skip(1))
        .map(|(a, b)| (b.corner[0] - a.corner[0]) * (b.corner[1] + a.corner[1]))
        .sum::<f32>()
        < 0.0;
    let [w, h] = image_size.map(|v| v as f32);
    let radius = if clockwise { w.min(h) } else { -w.min(h) };
    let scale = |[x, y]: [f32; 2]| [x * w, y * h];
    let knots: Vec<_> = knots
        .iter()
        .map(|k| Knot {
            corner: scale(k.corner),
            incoming: scale(k.incoming),
            outgoing: scale(k.outgoing),
            border: k.border.map(|r| r * radius),
        })
        .collect();
    if knots.iter().any(|k| {
        !k.corner
            .into_iter()
            .chain(k.incoming)
            .chain(k.outgoing)
            .chain(k.border)
            .all(valid_coord)
    }) {
        return Err(RasterError::InvalidGeometry);
    }
    let curves: Vec<_> = knots
        .iter()
        .zip(knots.iter().cycle().skip(1))
        .map(|(a, b)| Curve {
            controls: [a.corner, a.outgoing, b.incoming, b.corner],
            radius: [a.border[1], b.border[0]],
        })
        .collect();
    let first = knots.len() * 3;
    let mut centers = vec![[0.0; 2]; first];
    let mut borders = vec![[0.0; 2]; first];
    let mut arcs = Vec::new();
    for (i, (&curve, next)) in curves.iter().zip(curves.iter().cycle().skip(1)).enumerate() {
        let first_on_curve = borders.len();
        let start = curve.at(0.0);
        let mut end = curve.at(1.0);
        curve.subdivide(0.0, 1.0, start, end, &mut centers, &mut borders);
        if end.border == INVALID {
            let previous = borders[borders.len() - 2];
            let last = borders.last_mut().unwrap();
            if *last == INVALID {
                *last = previous;
            }
            end.border = *last;
        }
        centers.push(end.center);
        borders.push(end.border);
        borders[i * 3] = borders[first_on_curve];
        let next_border = next.edge(0.00001, next.radius[0]).border;
        if (0..2).any(|c| (next_border[c] - end.border[c]).abs() > 1.0) {
            arc(
                end,
                next_border,
                clockwise,
                &mut centers,
                &mut borders,
                &mut arcs,
            )?;
        }
    }
    let intersections = intersections(&mut borders, first, &arcs)?;
    if !transform.forward(&mut centers[first..]) || !transform.forward(&mut borders[first..]) {
        return Err(RasterError::TransformFailed);
    }
    let mut borders: Vec<_> = borders.drain(first..).map(Border::Point).collect();
    for [start, end] in intersections {
        if start <= end {
            borders[start - first] = Border::SkipTo(end - first);
        } else {
            if end > first {
                let end = end - first;
                borders[0] = Border::SkipTo(match borders[0] {
                    Border::SkipTo(previous) => end.max(previous),
                    _ => end,
                });
            }
            borders[start - first] = Border::End;
        }
    }
    Ok(SampledPath {
        centers: centers.split_off(first),
        borders,
    })
}

impl Curve {
    fn center(self, t: f32) -> [f32; 2] {
        let ti = 1.0 - t;
        let ti2 = ti * ti;
        let t2 = t * t;
        let [a, b, c, d] = [ti * ti2, ti2 * (t * 3.0), (ti * t2) * 3.0, t * t2];
        let [p, q, r, s] = self.controls;
        std::array::from_fn(|i| (p[i] * a + q[i] * b) + (r[i] * c + s[i] * d))
    }

    fn at(self, t: f32) -> Edge {
        let [a, b] = self.radius;
        let radius = f64::from(a) + f64::from((t * t) * (b - a)) * (3.0 - 2.0 * f64::from(t));
        self.edge(t, radius as f32)
    }

    fn edge(self, t: f32, radius: f32) -> Edge {
        let center = self.center(t);
        let [p, q, r, s] = self.controls.map(|point| point.map(f64::from));
        let td = f64::from(t);
        let ti = 1.0 - td;
        let ti2 = ti * ti;
        let t2 = td * td;
        let mix = ti * (td * 2.0);
        let [a, b, c, d] = [3.0 * ti2, 3.0 * (ti2 - mix), 3.0 * (mix - t2), 3.0 * t2];
        let [mut dx, mut dy] =
            std::array::from_fn(|i| (q[i] * b - p[i] * a) + (r[i] * c + s[i] * d));
        if dx == 0.0 && dy == 0.0 {
            let ahead = td <= 0.9;
            let other = self.center(if ahead { t + 0.1 } else { t - 0.1 });
            [dx, dy] = std::array::from_fn(|i| {
                let delta = f64::from(other[i]) - f64::from(center[i]);
                if ahead { delta } else { -delta }
            });
        }
        let border = if dx == 0.0 && dy == 0.0 {
            INVALID
        } else {
            let l = 1.0 / (dx * dx + dy * dy).sqrt();
            let r = f64::from(radius);
            [
                (f64::from(center[0]) + (r * dy) * l) as f32,
                (f64::from(center[1]) - (r * dx) * l) as f32,
            ]
        };
        Edge { center, border }
    }

    fn subdivide(
        self,
        lo: f64,
        hi: f64,
        start: Edge,
        end: Edge,
        centers: &mut Vec<[f32; 2]>,
        borders: &mut Vec<[f32; 2]>,
    ) {
        let pixel = |p: [f32; 2]| p.map(|v| if v == -f32::MAX { i32::MIN } else { v as i32 });
        if hi - lo < 0.0001
            || (pixel(start.center) == pixel(end.center)
                && pixel(start.border) == pixel(end.border))
        {
            centers.push(end.center);
            borders.push(end.border);
        } else {
            let mid = (lo + hi) * 0.5;
            let point = self.at(mid as f32);
            self.subdivide(lo, mid, start, point, centers, borders);
            self.subdivide(mid, hi, point, end, centers, borders);
        }
    }
}

fn arc(
    start: Edge,
    end: [f32; 2],
    clockwise: bool,
    centers: &mut Vec<[f32; 2]>,
    borders: &mut Vec<[f32; 2]>,
    arcs: &mut Vec<[usize; 2]>,
) -> Result<(), RasterError> {
    if start.border == INVALID || end == INVALID || start.center == INVALID {
        return Ok(());
    }
    let polar = |point: [f32; 2]| {
        let x = point[0] - start.center[0];
        let y = point[1] - start.center[1];
        (f64::from(y.atan2(x)), y.hypot(x))
    };
    let (mut a, r) = polar(start.border);
    let (mut b, s) = polar(end);
    if b < a && clockwise {
        b += std::f64::consts::TAU;
    }
    if b > a && !clockwise {
        a += std::f64::consts::TAU;
    }
    let distance = (b - a).abs() * f64::from(r.max(s));
    if !(2.0..=f64::from(i32::MAX / 4)).contains(&distance) {
        return Ok(());
    }
    let count = distance as usize;
    let step = ((b - a) / count as f64) as f32;
    let radius_step = (s - r) / count as f32;
    let mut angle = (a + f64::from(step)) as f32;
    let mut radius = r + radius_step;
    arcs.push([centers.len(), centers.len() + 2 * (count - 1)]);
    centers
        .try_reserve(count - 1)
        .map_err(|_| RasterError::InvalidGeometry)?;
    borders
        .try_reserve(count - 1)
        .map_err(|_| RasterError::InvalidGeometry)?;
    for _ in 1..count {
        let (sin, cos) = angle.sin_cos();
        centers.push(start.center);
        borders.push([
            start.center[0] + radius * cos,
            start.center[1] + radius * sin,
        ]);
        radius += radius_step;
        angle += step;
    }
    Ok(())
}

fn intersections(
    borders: &mut [[f32; 2]],
    first: usize,
    arcs: &[[usize; 2]],
) -> Result<Vec<[usize; 2]>, RasterError> {
    let mut extrema = [0; 4];
    let mut bounds = [i32::MAX, i32::MIN, i32::MAX, i32::MIN];
    for index in first..borders.len() {
        if borders[index].contains(&-f32::MAX) {
            borders[index] = borders[index - 1];
        }
        for lane in 0..4 {
            let point = borders[index][lane / 2];
            if !valid_coord(point) {
                return Err(RasterError::InvalidGeometry);
            }
            let bound = bounds[lane] as f32;
            if (lane % 2 == 0 && bound > point) || (lane % 2 == 1 && bound < point) {
                bounds[lane] = point as i32;
                extrema[lane] = index;
            }
        }
    }
    let [xmin, xmax, ymin, ymax] = bounds;
    let [left, top] = [xmin - 1, ymin - 1];
    let width = (i64::from(xmax) + 1 - i64::from(left)) as usize;
    let height = (i64::from(ymax) + 1 - i64::from(top)) as usize;
    let area = width
        .checked_mul(height)
        .ok_or(RasterError::InvalidGeometry)?;
    if area < 10 {
        return Ok(Vec::new());
    }
    let count = borders.len() - first;
    let pivot = extrema[1];
    let order = |i| if i < pivot { i + count } else { i };
    let extrema = extrema.map(order);
    let last = pivot + count - 1;
    let mut visited = Vec::new();
    visited
        .try_reserve_exact(area)
        .map_err(|_| RasterError::InvalidGeometry)?;
    visited.resize(area, 0usize);
    let mut cuts: Vec<[usize; 2]> = Vec::new();
    let mut prev = borders[pivot - 1].map(|v| v as i32);
    let mut pixels = Vec::new();
    for index in (pivot..borders.len()).chain(first..pivot) {
        if cuts.len() >= first / 3 * 4 {
            break;
        }
        let current = borders[index].map(|v| v as i32);
        fill_pixels(prev, current, &mut pixels);
        for &pixel in pixels.iter().rev() {
            let [x, y] = pixel;
            let flat =
                (i64::from(y) - i64::from(top)) * width as i64 + (i64::from(x) - i64::from(left));
            let Ok(flat) = usize::try_from(flat) else {
                return Ok(cuts);
            };
            if flat >= area {
                return Ok(cuts);
            }
            if pixel == prev {
                visited[flat] = index;
                continue;
            }
            prev = pixel;
            let neighbors = [
                visited[flat],
                if x > left { visited[flat - 1] } else { 0 },
                if y > top { visited[flat - width] } else { 0 },
            ];
            for candidate in neighbors {
                if candidate == index || candidate == index - 1 {
                    continue;
                }
                if candidate == 0 {
                    visited[flat] = index;
                    continue;
                }
                let [start, end] = [order(candidate), order(index)];
                if start >= end || !cuttable(start, end, extrema, arcs) {
                    continue;
                }
                let mut next = [candidate, index];
                let mut lower = pivot;
                let mut overlap = false;
                for (i, &[a, b]) in cuts.iter().enumerate() {
                    let [a, b] = [order(a), order(b)];
                    if (a..=b).contains(&start) {
                        overlap = true;
                        break;
                    }
                    if start < a && b < end {
                        optimize(borders, first, pivot, &mut next, [[pivot, a], [b, end]]);
                        cuts.truncate(i);
                        cuts.push(next);
                        overlap = true;
                        break;
                    }
                    lower = b;
                }
                if !overlap && (cuts.is_empty() || lower < start) {
                    optimize(
                        borders,
                        first,
                        pivot,
                        &mut next,
                        [[lower, last], [pivot, end]],
                    );
                    cuts.push(next);
                }
            }
        }
    }
    Ok(cuts)
}

fn fill_pixels([px, py]: [i32; 2], [x, y]: [i32; 2], pixels: &mut Vec<[i32; 2]>) {
    pixels.clear();
    pixels.push([x, y]);
    let delta = x - px;
    if delta.unsigned_abs() <= 1 {
        return;
    }
    let step = delta.signum();
    let mut j = x - step;
    while j != px {
        let interp = ((i64::from(j - px) * i64::from(y - py)) as f32 / delta as f32) + py as f32;
        pixels.push([j, interp as i32]);
        j -= step;
    }
}

fn cuttable(start: usize, end: usize, extrema: [usize; 4], arcs: &[[usize; 2]]) -> bool {
    let len: f32 = arcs
        .iter()
        .map(|&[a, b]| end.min(b).saturating_sub(start.max(a)) as f32)
        .sum();
    len / (end - start) as f32 > 0.5 || extrema.into_iter().all(|e| e <= start || e >= end)
}

fn optimize(
    borders: &[[f32; 2]],
    first: usize,
    pivot: usize,
    pair: &mut [usize; 2],
    limit: [[usize; 2]; 2],
) {
    let count = borders.len() - first;
    let order = |i| if i < pivot { i + count } else { i };
    if order(pair[0]) + 42 > order(pair[1]) {
        return;
    }
    let dist = |a: usize, b: usize| {
        let [x, y] = std::array::from_fn(|i| borders[a][i] - borders[b][i]);
        x * x + y * y
    };
    for _ in 0..20 {
        let previous = *pair;
        for i in 0..2 {
            let base = pair[i];
            let fixed = pair[1 - i];
            let wrap = |idx: usize| if idx >= borders.len() { first } else { idx };
            let mut closest = base;
            let mut minimum = dist(base, fixed);
            for candidate in [wrap(base - 1), wrap(base + 1)] {
                let distance = dist(candidate, fixed);
                if distance < minimum {
                    minimum = distance;
                    closest = candidate;
                }
            }
            if (base >= pivot) == (closest >= pivot)
                && (limit[i][0]..=limit[i][1]).contains(&order(closest))
            {
                pair[i] = closest;
            }
        }
        if previous == *pair {
            break;
        }
    }
}
