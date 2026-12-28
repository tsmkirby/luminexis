/*
  This file is part of darktable,
  Copyright (C) 2016-2025 darktable developers.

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
/*----------------------------------------------------------------------------

LSD - Line Segment Detector on digital images

This code is part of the following publication and was subject
to peer review:

  "LSD: a Line Segment Detector" by Rafael Grompone von Gioi,
  Jeremie Jakubowicz, Jean-Michel Morel, and Gregory Randall,
  Image Processing On Line, 2012. DOI:10.5201/ipol.2012.gjmr-lsd
  http://dx.doi.org/10.5201/ipol.2012.gjmr-lsd

Copyright (c) 2007-2011 rafael grompone von gioi <grompone@gmail.com>

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU Affero General Public License as
published by the Free Software Foundation, either version 3 of the
License, or (at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
GNU Affero General Public License for more details.

You should have received a copy of the GNU Affero General Public License
along with this program. If not, see <http://www.gnu.org/licenses/>.

----------------------------------------------------------------------------*/
//! LSD 1.6 as configured by ashift.c. Fixed scale, no enhancement.
use crate::Line;
use lx_par::par_bands_mut;
use std::f64::consts::{FRAC_PI_8 as PREC, PI, TAU};

const SCALE: f64 = 0.99;
type Point = [f64; 2];
fn distance([x, y]: Point, [a, b]: Point) -> f64 {
    ((x - a) * (x - a) + (y - b) * (y - b)).sqrt()
}
fn diff(a: f64, b: f64) -> f64 {
    let d = a - b;
    if d > PI {
        d - TAU
    } else if d <= -PI {
        d + TAU
    } else {
        d
    }
}
fn aligned(a: f64, b: f64, tol: f64) -> bool {
    let d = (a - b).abs();
    d <= tol || (d > 1.5 * PI && (d - TAU).abs() <= tol)
}
fn taps(i: usize, n: usize) -> [(usize, f64); 7] {
    // The shipped gaussian_kernel shares reciprocal sigma and tap sum
    // (0x4b83, 0x4bd7). Sampling multiplies by reciprocal scale at 0xba25.
    let x = i as f64 * (1. / SCALE);
    let center = (x + 0.5).floor();
    let mean = 3. + x - center;
    let mut weights = std::array::from_fn(|k| {
        let z = (k as f64 - mean) * (1. / (0.6 / SCALE));
        let j = (center as isize + k as isize - 3).rem_euclid(2 * n as isize) as usize;
        (j.min(2 * n - 1 - j), (-0.5 * z * z).exp())
    });
    let sum: f64 = weights.iter().map(|p| p.1).sum();
    for t in &mut weights {
        t.1 *= 1. / sum;
    }
    weights
}
fn sample(gray: &[f64], width: usize, height: usize, w: usize, h: usize) -> Vec<f64> {
    let table: Vec<_> = (0..w).map(|x| taps(x, width)).collect();
    let mut tmp = vec![0.; w * height];
    par_bands_mut(&mut tmp, w, 4, |y, band| {
        for (j, row) in band.chunks_exact_mut(w).enumerate() {
            let src = &gray[(y + j) * width..];
            for (pixel, k) in row.iter_mut().zip(&table) {
                *pixel = k.iter().map(|&(i, a)| src[i] * a).sum();
            }
        }
    });
    let mut out = vec![0.; w * h];
    par_bands_mut(&mut out, w, 4, |y, band| {
        for (j, row) in band.chunks_exact_mut(w).enumerate() {
            for (i, a) in taps(y + j, height) {
                for (dst, &src) in row.iter_mut().zip(&tmp[i * w..]) {
                    *dst += src * a;
                }
            }
        }
    });
    out
}

#[derive(Clone, Copy)]
struct Rect {
    a: Point,
    b: Point,
    theta: f64,
    dx: f64,
    dy: f64,
    width: f64,
    p: f64,
}
impl Rect {
    fn dense(self, n: usize) -> bool {
        n as f64 / (distance(self.a, self.b) * self.width) >= 0.7
    }
}
struct Field {
    w: usize,
    h: usize,
    grad: Vec<(f64, f64)>,
    log_nt: f64,
}
impl Field {
    fn point(&self, i: usize) -> Point {
        [(i % self.w) as f64, (i / self.w) as f64]
    }
    fn grow(&self, seed: usize, used: &mut [bool], reg: &mut Vec<usize>, tol: f64) -> f64 {
        reg.clear();
        reg.push(seed);
        used[seed] = true;
        let mut angle = self.grad[seed].1;
        let (mut sy, mut sx) = angle.sin_cos();
        let mut k = 0;
        while k < reg.len() {
            let (x, y) = (reg[k] % self.w, reg[k] / self.w);
            for u in x.saturating_sub(1)..=(x + 1).min(self.w - 1) {
                for v in y.saturating_sub(1)..=(y + 1).min(self.h - 1) {
                    let i = u + v * self.w;
                    let a = self.grad[i].1;
                    if !used[i] && aligned(angle, a, tol) {
                        used[i] = true;
                        reg.push(i);
                        sx += a.cos();
                        sy += a.sin();
                        angle = sy.atan2(sx);
                    }
                }
            }
            k += 1;
        }
        angle
    }
    fn rectangle(&self, reg: &[usize], angle: f64) -> Rect {
        // region2rect.constprop.0 (0x5e60 and 0x61xx): the shipped
        // vector reductions add points 0+2 and 1+3 in separate lanes.
        // A one-bit shift of a corner can include another pixel in NFA.
        let moments = |value: &dyn Fn(usize) -> [f64; 3]| {
            let mut lanes = [[0.; 3]; 2];
            let mut groups = reg.chunks_exact(4);
            for group in &mut groups {
                for j in 0..2 {
                    let a = value(group[j]);
                    let b = value(group[j + 2]);
                    for k in 0..3 {
                        lanes[j][k] += a[k] + b[k];
                    }
                }
            }
            let mut sum: [f64; 3] = std::array::from_fn(|i| lanes[0][i] + lanes[1][i]);
            for &i in groups.remainder() {
                let a = value(i);
                for k in 0..3 {
                    sum[k] += a[k];
                }
            }
            sum
        };
        let [sx, sy, s] = moments(&|i| {
            let [u, v] = self.point(i);
            let g = self.grad[i].0;
            [u * g, v * g, g]
        });
        let (x, y) = (sx / s, sy / s);
        let [xx, yy, xy] = moments(&|i| {
            let [u, v] = self.point(i);
            let g = self.grad[i].0;
            [
                (v - y) * (v - y) * g,
                (u - x) * (u - x) * g,
                (x - u) * (v - y) * g,
            ]
        });
        let lambda = 0.5 * (xx + yy - ((xx - yy) * (xx - yy) + 4. * xy * xy).sqrt());
        let mut theta = if xx.abs() > yy.abs() {
            (lambda - xx).atan2(xy)
        } else {
            xy.atan2(lambda - yy)
        };
        if diff(theta, angle).abs() > PREC {
            theta += PI;
        }
        let (dy, dx) = theta.sin_cos();
        let (mut lo, mut hi, mut left, mut right) = (0f64, 0f64, 0f64, 0f64);
        for &i in reg {
            let [u, v] = self.point(i);
            let l = (u - x) * dx + (v - y) * dy;
            let a = -(u - x) * dy + (v - y) * dx;
            lo = lo.min(l);
            hi = hi.max(l);
            left = left.min(a);
            right = right.max(a);
        }
        Rect {
            a: [x + lo * dx, y + lo * dy],
            b: [x + hi * dx, y + hi * dy],
            theta,
            dx,
            dy,
            width: (right - left).max(1.),
            p: 0.125,
        }
    }
    fn refine(&self, reg: &mut Vec<usize>, used: &mut [bool], angle: f64) -> Option<Rect> {
        let mut r = self.rectangle(reg, angle);
        if r.dense(reg.len()) {
            return Some(r);
        }
        let seed = reg[0];
        let center = self.point(seed);
        let (mut sum, mut sq, mut n) = (0., 0., 0.);
        for &i in reg.iter() {
            used[i] = false;
            if distance(center, self.point(i)) < r.width {
                let d = diff(self.grad[i].1, self.grad[seed].1);
                sum += d;
                sq += d * d;
                n += 1.;
            }
        }
        let mean = sum / n;
        let tau = 2. * ((sq - 2. * mean * sum) / n + mean * mean).sqrt();
        let a = self.grow(seed, used, reg, tau);
        if reg.len() < 2 {
            return None;
        }
        r = self.rectangle(reg, a);
        let mut radius = distance(center, r.a).max(distance(center, r.b));
        while !r.dense(reg.len()) {
            radius *= 0.75;
            let mut k = 0;
            while k < reg.len() {
                if distance(center, self.point(reg[k])) > radius {
                    used[reg.swap_remove(k)] = false;
                } else {
                    k += 1;
                }
            }
            if reg.len() < 2 {
                return None;
            }
            r = self.rectangle(reg, a);
        }
        Some(r)
    }
    fn score(&self, r: Rect) -> f64 {
        let [x, y] = r.a;
        let [u, v] = r.b;
        let a = r.dy * r.width / 2.;
        let b = r.dx * r.width / 2.;
        let mut corners = [
            [x - a, y + b],
            [u - a, v + b],
            [u + a, v - b],
            [x + a, y - b],
        ];
        corners.rotate_left(if x < u && y <= v {
            0
        } else if x >= u && y < v {
            1
        } else if x > u && y >= v {
            2
        } else {
            3
        });
        let [start, top, end, bottom] = corners;
        let mut n = 0;
        let mut k = 0;
        for col in (start[0].ceil() as i32).max(0)..=(end[0].floor() as i32).min(self.w as i32 - 1)
        {
            let x = col as f64;
            let edge = |mid: Point, low: bool| {
                let ([a, b], [c, d]) = if x < mid[0] { (start, mid) } else { (mid, end) };
                if (a - c).abs() <= 100. * f64::EPSILON * a.abs().max(c.abs()) {
                    if low {
                        b.min(d)
                    } else {
                        b.max(d)
                    }
                } else {
                    b + (x - a) * (d - b) / (c - a)
                }
            };
            for row in (edge(bottom, true).ceil() as i32).max(0)
                ..=(edge(top, false).floor() as i32).min(self.h as i32 - 1)
            {
                n += 1;
                if aligned(
                    r.theta,
                    self.grad[row as usize * self.w + col as usize].1,
                    r.p * PI,
                ) {
                    k += 1;
                }
            }
        }
        nfa(n, k, r.p, self.log_nt)
    }
    fn improve(&self, mut best: Rect) -> Option<Rect> {
        let mut score = self.score(best);
        for pass in 0..5 {
            if score > 0. {
                break;
            }
            let mut r = best;
            for _ in 0..5 {
                if pass == 0 || pass == 4 {
                    r.p *= 0.5;
                } else {
                    if r.width < 1. {
                        break;
                    }
                    r.width -= 0.5;
                    let offset = match pass {
                        2 => 0.25,
                        3 => -0.25,
                        _ => 0.,
                    };
                    for pt in [&mut r.a, &mut r.b] {
                        pt[0] -= r.dy * offset;
                        pt[1] += r.dx * offset;
                    }
                }
                let s = self.score(r);
                if s > score {
                    best = r;
                    score = s;
                }
            }
        }
        (score > 0.).then_some(best)
    }
}
fn gamma(x: f64) -> f64 {
    if x > 15. {
        return 0.918938533204673 + (x - 0.5) * x.ln() - x
            + 0.5 * x * (x * (1. / x).sinh() + 1. / (810. * x.powi(6))).ln();
    }
    let mut a = (x + 0.5) * (x + 5.5).ln() - (x + 5.5);
    let mut b = 0.;
    for (i, c) in [
        75122.633153,
        80916.6278952,
        36308.2951477,
        8687.24529705,
        1168.92649479,
        83.8676043424,
        2.50662827511,
    ]
    .into_iter()
    .enumerate()
    {
        a -= (x + i as f64).ln();
        b += c * x.powi(i as i32);
    }
    a + b.ln()
}
fn nfa(n: usize, k: usize, p: f64, nt: f64) -> f64 {
    if k == 0 {
        return -nt;
    }
    if k == n {
        return -nt - n as f64 * p.log10();
    }
    let log = gamma(n as f64 + 1.) - gamma(k as f64 + 1.) - gamma((n - k) as f64 + 1.)
        + k as f64 * p.ln()
        + (n - k) as f64 * (1. - p).ln();
    let mut term = log.exp();
    if term == 0. {
        return if k as f64 > n as f64 * p {
            -log / std::f64::consts::LN_10 - nt
        } else {
            -nt
        };
    }
    let mut tail = term;
    for i in k + 1..=n {
        let bin = (n - i + 1) as f64 * (1. / i as f64);
        let ratio = bin * (p / (1. - p));
        term *= ratio;
        tail += term;
        if bin < 1.
            && term * ((1. - ratio.powf((n - i + 1) as f64)) / (1. - ratio) - 1.)
                < 0.1 * (-tail.log10() - nt).abs() * tail
        {
            break;
        }
    }
    -tail.log10() - nt
}

/// Grayscale in the detector's 0..256 units, before any warp or user crop.
pub fn detect(gray: &[f64], width: usize, height: usize) -> Vec<Line> {
    if width < 3
        || height < 3
        || width.checked_mul(height) != Some(gray.len())
        || gray.len() > 4096 * 4096
    {
        return vec![];
    }
    let w = (width as f64 * SCALE).ceil() as usize;
    let h = (height as f64 * SCALE).ceil() as usize;
    let image = sample(gray, width, height, w, h);
    let mut grad = vec![(0., f64::NAN); w * h];
    let threshold = 2. / PREC.sin();
    par_bands_mut(&mut grad[..w * (h - 1)], w, 4, |y, band| {
        for (j, row) in band.chunks_exact_mut(w).enumerate() {
            for (x, dst) in row[..w - 1].iter_mut().enumerate() {
                let i = (y + j) * w + x;
                let a = image[i + w + 1] - image[i];
                let b = image[i + 1] - image[i + w];
                let gx = a + b;
                let gy = a - b;
                let g = ((gx * gx + gy * gy) / 4.).sqrt();
                if g > threshold && g.is_finite() {
                    *dst = (g, gx.atan2(-gy));
                }
            }
        }
    });
    drop(image);
    let max = grad.iter().map(|p| p.0).fold(0., f64::max);
    if max == 0. {
        return vec![];
    }
    let mut bins = vec![Vec::new(); 1024];
    for x in 0..w - 1 {
        for y in 0..h - 1 {
            let i = y * w + x;
            let g = grad[i].0;
            if g > 0. {
                bins[((g * 1024. / max) as usize).min(1023)].push(i);
            }
        }
    }
    let log_nt = 2.5 * ((w as f64).log10() + (h as f64).log10()) + 11f64.log10();
    let min_size = (-log_nt / 0.125f64.log10()) as usize;
    let field = Field { w, h, grad, log_nt };
    let mut used = vec![false; w * h];
    let mut reg = Vec::new();
    let mut lines = Vec::new();
    for i in bins.into_iter().rev().flatten() {
        if used[i] {
            continue;
        }
        let angle = field.grow(i, &mut used, &mut reg, PREC);
        if reg.len() < min_size.max(2) {
            continue;
        }
        let Some(r) = field
            .refine(&mut reg, &mut used, angle)
            .and_then(|r| field.improve(r))
        else {
            continue;
        };
        let point = |p: Point| p.map(|x| ((x + 0.5) / SCALE) as f32);
        let [x, y] = point(r.a);
        let [u, v] = point(r.b);
        let border = |a: f32, b: f32, n: usize| {
            (a - b).abs() < 1. && (a.max(b) < 2. || a.min(b) > n as f32 - 3.)
        };
        if border(x, u, width) || border(y, v, height) {
            continue;
        }
        let angle = ((v - y).atan2(u - x).to_degrees().abs() - 90.).abs();
        if let Some(mut line) = Line::guide([x, y], [u, v], angle < 30.) {
            line.relevant = line.length > 5. && (angle < 30. || angle > 60.);
            line.selected = line.relevant;
            line.width = (r.width / SCALE) as f32;
            line.weight = ((line.length * line.width) as f64 * r.p) as f32;
            lines.push(line);
        }
    }
    lines
}

/// Anti-alias the analysis preview before the stock detector. At shallow
/// angles pixel stair steps otherwise split a long edge into short treads.
pub fn structure(gray: &[f64], w: usize, h: usize) -> Vec<Line> {
    if w < 5 || h < 5 || w.checked_mul(h) != Some(gray.len()) || gray.len() > 4096 * 4096 {
        return vec![];
    }
    let mut tmp = vec![0.; gray.len()];
    let mut smooth = vec![0.; gray.len()];
    let blur = |a: f64, b: f64, c: f64, d: f64, e: f64| ((a + e) + 4. * (b + d) + 6. * c) / 16.;
    par_bands_mut(&mut tmp, w, 4, |row, band| {
        for (y, out) in band.chunks_exact_mut(w).enumerate() {
            let input = &gray[(row + y) * w..][..w];
            out.copy_from_slice(input);
            for (dst, p) in out[2..w - 2].iter_mut().zip(input.windows(5)) {
                *dst = blur(p[0], p[1], p[2], p[3], p[4]);
            }
        }
    });
    par_bands_mut(&mut smooth, w, 4, |row, band| {
        for (y, out) in band.chunks_exact_mut(w).enumerate() {
            let i = (row + y) * w;
            if row + y < 2 || row + y >= h - 2 {
                out.copy_from_slice(&tmp[i..i + w]);
                continue;
            }
            for (x, dst) in out.iter_mut().enumerate() {
                let j = i + x;
                *dst = blur(
                    tmp[j - 2 * w],
                    tmp[j - w],
                    tmp[j],
                    tmp[j + w],
                    tmp[j + 2 * w],
                );
            }
        }
    });
    drop(tmp);
    let mut lines = detect(&smooth, w, h);
    crate::select(&mut lines, w as i32, h as i32);
    lines
}
