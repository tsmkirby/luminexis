// SPDX-License-Identifier: GPL-3.0-or-later
//! Global displacement model. See cacorrect.c:161–242 and 655–835.

#[derive(Clone, Copy, Default)]
pub(super) struct Vote {
    pub shift: [f32; 4], // red vertical, red horizontal, blue vertical, blue horizontal
    pub weight: f32,
}

#[derive(Default)]
pub(super) struct Statistics {
    moments: [[f32; 3]; 4],
    linear: bool,
}

pub(super) struct Model {
    coeff: [[f64; 16]; 4],
    order: usize,
}

impl Model {
    pub fn at(&self, row: usize, col: usize) -> [f32; 4] {
        let mut result = [0f32; 4];
        let mut y = 1f32;
        for i in 0..self.order {
            let mut x = y;
            for j in 0..self.order {
                for (v, c) in result.iter_mut().zip(&self.coeff) {
                    *v = (*v as f64 + x as f64 * c[i * self.order + j]) as f32;
                }
                x *= col as f32;
            }
            y *= row as f32;
        }
        result.map(|v| v.clamp(-3.99, 3.99))
    }
}

impl Statistics {
    pub fn fit(&mut self, votes: &mut [Vote], w: usize, h: usize) -> Option<Model> {
        for y in 1..h - 1 {
            for v in &votes[y * w + 1..(y + 1) * w - 1] {
                for (m, s) in self.moments.iter_mut().zip(v.shift) {
                    if s.abs() < 2. {
                        m[0] += s;
                        m[1] += s * s;
                        m[2] += 1.;
                    }
                }
            }
            votes[y * w].shift = votes[y * w + 2].shift;
            votes[y * w + w - 1].shift = votes[y * w + w - 3].shift;
        }
        for x in 0..w {
            votes[x].shift = votes[2 * w + x].shift;
            votes[(h - 1) * w + x].shift = votes[(h - 3) * w + x].shift;
        }
        if self.moments.iter().any(|m| m[2] == 0.) {
            return None;
        }
        let limit = self
            .moments
            .map(|[sum, sq, n]| 4. * (sq / n - (sum / n) * (sum / n)));
        let mut matrix = [[0f64; 256]; 2];
        let mut coeff = [[0f64; 16]; 4];
        let mut accepted = [0; 2];
        let order = if self.linear { 2 } else { 4 };
        let n = order * order;
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                let k = y * w + x;
                let mut median = [0.; 4];
                for (d, m) in median.iter_mut().enumerate() {
                    let mut p: [f32; 9] =
                        std::array::from_fn(|i| votes[k - w - 1 + i / 3 * w + i % 3].shift[d]);
                    p.select_nth_unstable_by(4, f32::total_cmp);
                    *m = p[4];
                }
                let mut powers = [1f64; 16];
                for i in 1..n {
                    powers[i] = if i % order == 0 {
                        powers[i - order] * y as f64
                    } else {
                        powers[i - 1] * x as f64
                    };
                }
                let weight = votes[k].weight as f64;
                for c in 0..2 {
                    let d = 2 * c;
                    if (d..d + 2).any(|j| median[j] * median[j] > limit[j]) {
                        continue;
                    }
                    accepted[c] += 1;
                    for i in 0..n {
                        for j in 0..n {
                            matrix[c][i * n + j] += powers[i] * powers[j] * weight;
                        }
                        for j in d..d + 2 {
                            coeff[j][i] += powers[i] * weight * median[j] as f64;
                        }
                    }
                }
            }
        }
        let blocks = accepted[0].min(accepted[1]);
        if blocks < 10 {
            return None;
        }
        // The source changes the stride only after accumulating the normal equations.
        self.linear |= blocks < 32;
        let order = if self.linear { 2 } else { 4 };
        for (d, b) in coeff.iter_mut().enumerate() {
            solve(matrix[d / 2], b, order * order)?;
        }
        Some(Model { coeff, order })
    }
}

fn solve(mut a: [f64; 256], b: &mut [f64; 16], n: usize) -> Option<()> {
    for k in 0..n - 1 {
        let mut max = a[k * n + k].abs();
        let mut m = k;
        for i in k + 1..n {
            if max < a[i * n + k].abs() {
                max = a[i * n + k]; // signed in the original
                m = i;
            }
        }
        for i in k..n {
            a.swap(k * n + i, m * n + i);
        }
        b.swap(k, m);
        if a[k * n + k] == 0. {
            return None;
        }
        for j in k + 1..n {
            let f = -a[j * n + k] / a[k * n + k];
            for i in k..n {
                a[j * n + i] += f * a[k * n + i];
            }
            b[j] += f * b[k];
        }
    }
    for k in (0..n).rev() {
        for i in k + 1..n {
            b[k] -= a[k * n + i] * b[i];
        }
        b[k] /= a[k * n + k];
        if !b[k].is_finite() {
            return None;
        }
    }
    Some(())
}
