/*
  This file is part of darktable,
  Copyright (C) 2016-2026 darktable developers.

  darktable is free software: you can redistribute it and/or modify
  it under the terms of the GNU General Public License as published by
  the Free Software Foundation, either version 3 of the License, or
  (at your option) any later version.

  darktable is distributed in the hope that it will be useful,
  but WITHOUT ANY WARRANTY; without even the implied warranty of
  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
  GNU General Public License for more details.

  You should have received a copy of the GNU General Public License
  along with darktable.  If not, see <http://www.gnu.org/licenses/>.
*/
//! ashift.c guide construction, outlier rejection and nmsfit. See CREDITS.md.
use super::{bounds, project, Data, Roi};

type V = [f32; 3];
fn normal(v: V, xy: bool) -> V {
    let len = (v[0] * v[0] + v[1] * v[1] + if xy { 0. } else { v[2] * v[2] }).sqrt();
    let f = if len > 0. { 1. / len } else { 1. };
    v.map(|x| x * f)
}
fn cross([a, b, c]: V, [d, e, f]: V) -> V {
    normal([b * f - c * e, c * d - a * f, a * e - b * d], false)
}

#[derive(Debug, Clone, Copy)]
pub struct Line {
    pub start: [f32; 2],
    pub end: [f32; 2],
    pub length: f32,
    pub width: f32,
    pub weight: f32,
    pub vertical: bool,
    pub relevant: bool,
    pub selected: bool,
    pub coefficients: V,
}
impl Line {
    pub fn guide(start: [f32; 2], end: [f32; 2], vertical: bool) -> Option<Self> {
        let [x, y] = start;
        let [u, v] = end;
        let length = ((x - u) * (x - u) + (y - v) * (y - v)).sqrt();
        (length.is_finite() && length > 0.).then(|| Self {
            start,
            end,
            length,
            width: 1.,
            weight: 1.,
            vertical,
            relevant: true,
            selected: true,
            // The plugin calls hypotf at 0xcd26 after the first normalization.
            coefficients: {
                let l = cross([x, y, 1.], [u, v, 1.]);
                let n = l[0].hypot(l[1]);
                if n > 0. {
                    l.map(|v| v * (1. / n))
                } else {
                    l
                }
            },
        })
    }
}

/// A local UCRT sequence. No global srand, even when analyses overlap.
pub fn select(lines: &mut [Line], w: i32, h: i32) {
    let mut seed = 0x623u32;
    for vertical in [true, false] {
        let mut ids: Vec<_> = lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| (l.vertical == vertical && l.relevant).then_some(i))
            .collect();
        let n = ids.len();
        for &i in &ids {
            lines[i].selected = false;
        }
        if n < 3 {
            continue;
        }
        let total: f32 = ids.iter().map(|&i| lines[i].weight).sum();
        let mut perm: Vec<_> = (0..=n).collect();
        let mut p = 1;
        let mut best = 0.;
        let mut winners = Vec::new();
        let mut good = Vec::with_capacity(n);
        let (mut eps, mut step) = (0.01f32, 1f64);
        let (mut eliminated, mut valid) = (0usize, 0usize);
        let runs = if n > 5 {
            400
        } else {
            (1..=n).product::<usize>()
        };
        for r in 0..250 + runs {
            if n > 5 || r < 250 {
                for i in 0..n {
                    seed = seed.wrapping_mul(214013).wrapping_add(2531011);
                    ids.swap(i, i + ((seed >> 16) & 32767) as usize % (n - i));
                }
            } else if p < n {
                perm[p] -= 1;
                ids.swap(p, if p % 2 == 1 { perm[p] } else { 0 });
                p = 1;
                while perm[p] == 0 {
                    perm[p] = p;
                    p += 1;
                }
            }
            let v = cross(lines[ids[0]].coefficients, lines[ids[1]].coefficients);
            if v != [0.; 3]
                && !(v[2] != 0.
                    && (0.0..=w as f32).contains(&(v[0] / v[2]))
                    && (0.0..=h as f32).contains(&(v[1] / v[2])))
            {
                let v = normal(v, false);
                good.clear();
                good.extend_from_slice(&ids[..2]);
                let mut score = 0.;
                for &i in &ids[2..] {
                    let l = lines[i];
                    let [x, y, z] = l.coefficients;
                    let d = (v[0] * x + v[1] * y + v[2] * z).abs();
                    if d < eps {
                        good.push(i);
                        score += 0.33 / n as f32
                            + 0.33 * l.weight / total
                            + 0.33 * (1. - d / eps) * n as f32 * l.weight / total;
                    } else {
                        eliminated += 1;
                    }
                }
                valid += 1;
                if r >= 250 && score > best {
                    winners.clone_from(&good);
                    best = score;
                }
            }
            if r < 250 && r % 50 == 49 && valid > 0 {
                let ratio = 100. * eliminated as f32 / (n * valid) as f32;
                if ratio != 60. {
                    eps = 10f32.powf(
                        ((eps as f64).log10() + if ratio < 60. { -step } else { step }) as f32,
                    );
                }
                step *= 0.5;
                eliminated = 0;
                valid = 0;
            }
        }
        for i in winners {
            lines[i].selected = true;
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Fit {
    Level,
    Upright,
    Verticals,
    Horizontals,
    Both,
    BothShear,
}
impl Data {
    pub fn fit(self, w: i32, h: i32, lines: &[Line], mode: Fit) -> Option<Self> {
        use Fit::*;
        if w < 2 || h < 2 {
            return None;
        }
        let dirs = [
            !matches!(mode, Upright | Verticals),
            !matches!(mode, Level | Horizontals),
        ];
        let active = [
            true,
            matches!(mode, Verticals | Both | BothShear),
            matches!(mode, Horizontals | Both | BothShear),
            matches!(mode, BothShear),
        ];
        let mut counts = [0usize; 2];
        let lines: Vec<_> = lines
            .iter()
            .filter(|l| l.relevant && l.selected && dirs[l.vertical as usize])
            .collect();
        for l in &lines {
            counts[l.vertical as usize] += 1;
        }
        if (0..2).any(|i| dirs[i] && counts[i] < 2) {
            return None;
        }
        let initial = [
            self.rotation,
            self.lens_shift_v,
            self.lens_shift_h,
            self.shear,
        ];
        let ranges = [180., 2., 2., 0.5];
        let mut params = Vec::new();
        for i in 0..4 {
            if active[i] {
                let p = ((initial[i] as f64 + ranges[i]) / (2. * ranges[i])).clamp(1e-6, 1. - 1e-6);
                params.push(2. * (2. * p - 1.).atanh());
            }
        }
        let unpack = |p: &[f64]| {
            let mut it = p.iter();
            let mut vals = initial;
            for i in 0..4 {
                if active[i] {
                    vals[i] =
                        ((1. + (0.5 * it.next().unwrap()).tanh()) * ranges[i] - ranges[i]) as f32;
                }
            }
            let [rotation, lens_shift_v, lens_shift_h, shear] = vals;
            Self {
                rotation,
                lens_shift_v,
                lens_shift_h,
                shear,
                ..self
            }
        };
        let iter = crate::simplex::minimize(&mut params, 1e-3, 1., 400, None, |p| {
            let m = unpack(p).homography(w, h);
            let transform = |[x, y]: [f32; 2]| m.map(|r| r[0] * x + r[1] * y + r[2]);
            let mut sum = [0f64; 2];
            let mut weights = [0f64; 2];
            for l in &lines {
                let i = l.vertical as usize;
                let s = normal(cross(transform(l.start), transform(l.end)), true)[i];
                sum[i] += (s * s * l.weight) as f64;
                weights[i] += l.weight as f64;
            }
            for i in 0..2 {
                if weights[i] > 0. {
                    sum[i] = sum[i] / weights[i] * counts[i] as f64 / lines.len() as f64;
                }
            }
            (1. - (1. - sum[1]) * (1. - sum[0])).sqrt() * 1e6
        });
        if iter >= 400 {
            return None;
        }
        let data = unpack(&params);
        let m = data.homography(w, h);
        let [x, u, y, v] = bounds(Roi::new(0, 0, w, h, 1.), |p| project(&m, p));
        ((u - x) * (v - y) <= 4. * w as f32 * h as f32).then_some(data)
    }
}
