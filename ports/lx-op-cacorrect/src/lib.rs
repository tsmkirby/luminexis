// SPDX-License-Identifier: GPL-3.0-or-later
//! Bayer correction from darktable 5.6.2 cacorrect.c (darktable developers,
//! Emil Martinec and Ingo Weyrich). See docs/ports/cacorrect.md.
mod fit;
pub mod rgb;
use fit::{Statistics, Vote};
use lx_par::{par_bands_mut, zip_chunks_mut};
use std::sync::Mutex;

const T: usize = 128;
const STEP: usize = 112;
const EPS: f32 = 1e-5;

/// The red site fixes the other three sites of an RGB Bayer cell.
#[derive(Clone, Copy, Debug)]
pub enum Bayer {
    Rggb,
    Grbg,
    Gbrg,
    Bggr,
}
impl Bayer {
    fn first(self, y: usize) -> usize {
        (self as usize ^ (self as usize >> 1) ^ y) & 1
    }
    fn channel(self, y: usize) -> usize {
        ((self as usize >> 1) ^ y) & 1
    }
}

struct Tile {
    x: usize,
    y: usize,
    cols: usize,
    rows: usize,
    cfa: Bayer,
}
impl Tile {
    fn new(x: usize, y: usize, w: usize, h: usize, cfa: Bayer) -> Self {
        Self {
            x,
            y,
            cols: (w + 16 - x).min(T),
            rows: (h + 16 - y).min(T),
            cfa,
        }
    }
    fn load(&self, src: &[f32], width: usize, dst: &mut [f32]) {
        let height = src.len() / width;
        fn reflect(u: usize, n: usize, corner: bool) -> usize {
            if u < 8 {
                if corner {
                    16 - u
                } else {
                    8 - u
                }
            } else if u >= n + 8 {
                2 * n + 6 - u
            } else {
                u - 8
            }
        }
        for y in 0..self.rows {
            let v = y + self.y;
            let edge = !(8..height + 8).contains(&v);
            let line = &mut dst[y * T..y * T + self.cols];
            if self.x >= 8 && self.x + self.cols <= width + 8 {
                let start = reflect(v, height, false) * width + self.x - 8;
                line.copy_from_slice(&src[start..start + self.cols]);
            } else {
                for (x, p) in line.iter_mut().enumerate() {
                    let u = x + self.x;
                    let corner = edge && !(8..width + 8).contains(&u);
                    *p = src[reflect(v, height, corner) * width + reflect(u, width, corner)];
                }
            }
        }
    }
    fn sites(&self, margin: usize, mut f: impl FnMut(usize, usize)) {
        for y in margin..self.rows - margin {
            let c = self.cfa.channel(y);
            for x in (margin + (self.cfa.first(y) ^ (margin & 1))..self.cols - margin).step_by(2) {
                f(y * T + x, c);
            }
        }
    }

    // The plugin uses FC(rr, cc) relative to the beginning of the reflected
    // border, even when the last row/column has odd phase. Account for the
    // separate, initially zero R/G/B planes before collapsing to a mosaic.
    fn border(&self, raw: &mut [f32], mut green: Option<&mut [f32]>, w: usize, h: usize) {
        let right = if w % 2 == 1 { w + 8 - self.x } else { T };
        let bottom = if h % 2 == 1 { h + 8 - self.y } else { T };
        if right >= self.cols && bottom >= self.rows {
            return;
        }
        for y in 0..self.rows {
            for x in (if y >= bottom { 0 } else { right })..self.cols {
                let i = y * T + x;
                let flip = (x >= right) ^ (y >= bottom);
                let is_green = self.cfa.first(y) != x % 2;
                if let Some(g) = green.as_deref_mut() {
                    g[i] = if is_green ^ flip { raw[i] } else { 0. };
                }
                if flip || !is_green {
                    raw[i] = 0.;
                }
            }
        }
    }
    fn detect(&self, raw: &[f32], g: &mut [f32], filters: &mut [[f32; 3]]) -> Vote {
        self.sites(3, |i, _| {
            let weight = |step: isize| {
                let at = |k: isize| raw[(i as isize + k * step) as usize];
                let s =
                    EPS + (at(1) - at(-1)).abs() + (raw[i] - at(2)).abs() + (at(1) - at(3)).abs();
                1. / (s * s)
            };
            let [u, d, l, r] = [-128, 128, -1, 1].map(weight);
            g[i] = (u * raw[i - T] + d * raw[i + T] + l * raw[i - 1] + r * raw[i + 1])
                / (u + d + l + r);
        });
        self.sites(4, |i, _| {
            for (dir, s) in [T, 1].into_iter().enumerate() {
                let low = |p: &[f32]| 0.25 * (2. * p[i] + p[i + 2 * s] + p[i - 2 * s]);
                let a = g[i] - raw[i];
                let b = g[i + 4 * s] - raw[i + 4 * s];
                let c = g[i - 4 * s] - raw[i - 4 * s];
                let high = ((a - b).abs() + (c - a).abs() - (c - b).abs()).abs();
                let (green, rb) = (low(g), low(raw));
                filters[(i & !1) + dir] = [high, EPS + (green - rb).abs(), green + rb];
            }
        });
        let mut coeff = [[0f32; 3]; 4];
        self.sites(8, |i, c| {
            let delta = raw[i] - g[i];
            for (dir, (s, t)) in [(T, 1), (1, T)].into_iter().enumerate() {
                let grad = 0.3125 * (g[i + s] - g[i - s])
                    + 0.09375 * (g[i + s + t] - g[i - s + t] + g[i + s - t] - g[i - s - t]);
                let j = (i & !1) + dir;
                let hi = (0.25 * filters[j][0]
                    + 0.125 * (filters[j + 2 * t][0] + filters[j - 2 * t][0]))
                    .abs();
                let [_, a, b] = filters[j - 2 * s];
                let [_, e, f] = filters[j + 2 * s];
                let w = hi * (b + f) / (EPS + 0.1 * (b + f) + a + e);
                let v = &mut coeff[c * 2 + dir];
                v[0] += w * delta * delta;
                v[1] += w * grad * delta;
                v[2] += w * grad * grad;
            }
        });
        let mut vote = Vote::default();
        for (s, [a, b, c]) in vote.shift.iter_mut().zip(coeff) {
            (*s, vote.weight) = if c > 1e-10 {
                (b / c, c / (EPS + a))
            } else {
                (17., 0.)
            };
        }
        vote
    }

    fn correct(
        &self,
        raw: &[f32],
        g: &[f32],
        buf: &mut [[f32; 3]],
        shift: [f32; 4],
        output: &mut [f32],
        w: usize,
    ) {
        fn mix(a: f32, b: f32, c: f32) -> f32 {
            a * (b - c) + c
        }
        let frac = shift.map(|s| s.fract().abs());
        let inner = shift.map(|s| s as isize);
        let outer = shift.map(|s| (s.signum() * s.abs().ceil()) as isize);
        self.sites(4, |i, c| {
            let v = c * 2;
            let h = v + 1;
            let horizontal = |row: isize| {
                let j = i as isize + row * T as isize;
                mix(
                    frac[h],
                    g[(j + outer[h]) as usize],
                    g[(j + inner[h]) as usize],
                )
            };
            let moved = mix(frac[v], horizontal(outer[v]), horizontal(inner[v]));
            buf[i] = [moved - raw[i], moved, 0.];
        });
        self.sites(8, |i, c| {
            let v = c * 2;
            let h = v + 1;
            let y = if shift[v] > 0. { i - 2 * T } else { i + 2 * T };
            let side = |k| if shift[h] > 0. { k - 2 } else { k + 2 };
            let horizontal = |k: usize| mix(frac[h] * 0.5, buf[side(k)][0], buf[k][0]);
            let mut delta = mix(frac[v] * 0.5, horizontal(y), horizontal(i));
            let old = g[i] - raw[i];
            let rb = g[i] - delta;
            if (rb - raw[i]).abs() >= 0.25 * (rb + raw[i]) {
                let mut num = 0.;
                let mut den = 0.;
                for j in [i, side(i), y, side(y)] {
                    let p = 1. / (EPS + (g[i] - buf[j][1]).abs());
                    num += p * buf[j][0];
                    den += p;
                }
                delta = num / den;
            }
            let result = if old * delta < 0. {
                g[i] - 0.5 * (old + delta)
            } else if old.abs() > delta.abs() {
                g[i] - delta
            } else {
                raw[i]
            };
            output[(i / T - 8) * w + self.x + i % T - 8] = result;
        });
    }
}

/// Retain the two scratch planes between calls. No allocation until enabled.
#[derive(Default)]
pub struct Scratch {
    green: Vec<f32>,
    next: Vec<f32>,
    tiles: Mutex<Vec<TileWork>>,
}

struct TileWork {
    raw: Vec<f32>,
    green: Vec<f32>,
    filters: Vec<[f32; 3]>,
}

impl Scratch {
    fn tile(tiles: &Mutex<Vec<TileWork>>) -> TileWork {
        tiles.lock().unwrap().pop().unwrap_or_else(|| TileWork {
            raw: vec![0.; T * T],
            green: vec![0.; T * T],
            filters: vec![[0.; 3]; T * T],
        })
    }
}

impl Scratch {
    /// Apply darktable's default two iterations to a complete Bayer frame.
    /// The caller supplies the maximum of the three processed maxima.
    pub fn correct(&mut self, pixels: &mut [f32], width: usize, cfa: Bayer, maximum: f32) {
        assert!(width > 0 && pixels.len() % width == 0);
        let height = pixels.len() / width;
        if width < 17 || height < 17 {
            return;
        }
        let scale = maximum.max(1.);
        let inv = 1. / scale;
        let nx = (width + 16) / STEP + 3;
        let ny = (height + 16) / STEP + 3;
        let pitch = width * STEP;
        let len = height.div_ceil(STEP) * pitch;
        self.green.resize(len, 0.);
        self.next.resize(len, 0.);
        let mut stats = Statistics::default();
        let mut grid = vec![Vote::default(); nx * ny];
        // The source starts at -8. A final tile with no interior records
        // invalid shifts (17), unlike the unvisited zero padding of the grid.
        for row in 0..(height + 8).div_ceil(STEP) {
            for col in 0..(width + 8).div_ceil(STEP) {
                grid[(row + 1) * nx + col + 1].shift = [17.; 4];
            }
        }
        let votes = Mutex::new(grid);
        if scale != 1. {
            par_bands_mut(pixels, width, 1, |_, p| {
                for v in p {
                    *v *= inv;
                }
            });
        }
        for _ in 0..2 {
            par_bands_mut(&mut self.green, pitch, 1, |start, band| {
                let TileWork { mut raw, green: mut g, mut filters } = Self::tile(&self.tiles);
                for (r, rows) in band.chunks_mut(pitch).enumerate() {
                    let y = (start + r) * STEP;
                    for x in (0..width).step_by(STEP) {
                        let tile = Tile::new(x, y, width, height, cfa);
                        tile.load(pixels, width, &mut raw);
                        g.copy_from_slice(&raw);
                        tile.sites(0, |i, _| g[i] = 0.);
                        tile.border(&mut raw, Some(&mut g), width, height);
                        let v = tile.detect(&raw, &mut g, &mut filters);
                        votes.lock().unwrap()[(start + r + 1) * nx + x / STEP + 1] = v;
                        for j in 0..tile.rows - 16 {
                            let n = tile.cols - 16;
                            rows[j * width + x..j * width + x + n]
                                .copy_from_slice(&g[(j + 8) * T + 8..(j + 8) * T + 8 + n]);
                        }
                    }
                }
                self.tiles.lock().unwrap().push(TileWork { raw, green: g, filters });
            });
            let Some(model) = stats.fit(&mut votes.lock().unwrap(), nx, ny) else {
                break;
            };
            par_bands_mut(&mut self.next, pitch, 1, |start, band| {
                let TileWork { mut raw, green: mut g, filters: mut buf } = Self::tile(&self.tiles);
                for (r, rows) in band.chunks_mut(pitch).enumerate() {
                    let y = (start + r) * STEP;
                    let end = width * (height - y).min(STEP);
                    rows[..end].copy_from_slice(&pixels[y * width..y * width + end]);
                    for x in (0..width).step_by(STEP) {
                        let tile = Tile::new(x, y, width, height, cfa);
                        tile.load(pixels, width, &mut raw);
                        tile.load(&self.green[..pixels.len()], width, &mut g);
                        tile.border(&mut raw, None, width, height);
                        tile.correct(
                            &raw,
                            &g,
                            &mut buf,
                            model.at(start + r + 1, x / STEP + 1),
                            rows,
                            width,
                        );
                    }
                }
                self.tiles.lock().unwrap().push(TileWork { raw, green: g, filters: buf });
            });
            zip_chunks_mut(&self.next, pixels, 16384, |a, b| b.copy_from_slice(a));
        }
        if scale != 1. {
            par_bands_mut(pixels, width, 1, |_, p| {
                for v in p {
                    *v *= scale;
                }
            });
        }
    }
}
