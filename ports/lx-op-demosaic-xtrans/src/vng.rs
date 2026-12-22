// Transcribed from darktable vng.c, GPL-3.0-or-later.
use crate::{fc, XTrans};

const NEIGHBORS: [(i32, i32); 8] = [
    (-1, -1),
    (-1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
    (1, 0),
    (1, -1),
    (0, -1),
];

struct GradientTerm {
    first: i32,
    second: i32,
    color: usize,
    weight: f32,
    directions: u8,
}

struct Phase {
    color: usize,
    terms: Vec<GradientTerm>,
    neighbors: [i32; 8],
    same_color: [i32; 8],
}

impl Phase {
    fn new(sampled: impl Fn(i32, i32) -> usize, width: i32) -> Self {
        let color = sampled(0, 0);
        let mut terms = Vec::new();
        for [y1, x1, y2, x2, weight, directions] in TERMS {
            let color = sampled(y1, x1);
            if sampled(y2, x2) != color {
                continue;
            }
            let diag = if sampled(0, 1) == color && sampled(1, 0) == color {
                2
            } else {
                1
            };
            if (y1 - y2).abs() == diag && (x1 - x2).abs() == diag {
                continue;
            }
            terms.push(GradientTerm {
                first: y1 * width + x1,
                second: y2 * width + x2,
                color,
                weight: weight as f32,
                directions: directions as u8,
            });
        }
        let neighbors = NEIGHBORS.map(|(y, x)| y * width + x);
        let same_color = NEIGHBORS.map(|(y, x)| {
            if sampled(y, x) != color && sampled(2 * y, 2 * x) == color {
                2 * (y * width + x)
            } else {
                0
            }
        });
        Self {
            color,
            terms,
            neighbors,
            same_color,
        }
    }

    fn interpolate<const COLORS: usize>(&self, linear: &[[f32; COLORS]], p: i32) -> [f32; COLORS] {
        let pixel = |delta| linear[(p + delta) as usize];
        let center = pixel(0);
        let mut gradients = [0.0; 8];
        for term in &self.terms {
            let diff = (pixel(term.first)[term.color] - pixel(term.second)[term.color]).abs()
                * term.weight;
            let mut dirs = term.directions;
            while dirs != 0 {
                gradients[dirs.trailing_zeros() as usize] += diff;
                dirs &= dirs - 1;
            }
        }
        let (min, max) = gradients.iter().fold((f32::MAX, 0.0f32), |(min, max), &g| {
            (min.min(g), max.max(g))
        });
        if max == 0.0 {
            return center;
        }
        let threshold = min + max * 0.5;
        let mut sum = [0.0; COLORS];
        let mut count = 0;
        for (d, gradient) in gradients.into_iter().enumerate() {
            if gradient <= threshold {
                let mut neighbor = pixel(self.neighbors[d]);
                let same = self.same_color[d];
                if same != 0 {
                    neighbor[self.color] = (center[self.color] + pixel(same)[self.color]) * 0.5;
                }
                for c in 0..COLORS {
                    sum[c] += neighbor[c];
                }
                count += 1;
            }
        }
        // The shipped worker divides once and multiplies each color difference.
        let scale = 1.0 / count as f32;
        std::array::from_fn(|c| {
            let sampled = center[self.color];
            if c == self.color {
                sampled
            } else {
                sampled + (sum[c] - sum[self.color]) * scale
            }
        })
    }
}

// vng.c:20–131. The outer edge uses unweighted neighbors.
pub(super) fn linear_pixel(
    input: &[f32],
    width: i32,
    height: i32,
    pattern: &XTrans,
    row: i32,
    col: i32,
) -> [f32; 3] {
    let edge = row == 0 || row == height - 1 || col == 0 || col == width - 1;
    let color = fc(pattern, row, col);
    let mut sum = [0.0; 3];
    let mut count = [0; 3];
    for y in -1..=1 {
        for x in -1..=1 {
            if !(0..height).contains(&(row + y)) || !(0..width).contains(&(col + x)) {
                continue;
            }
            let c = fc(pattern, row + y, col + x);
            if !edge && c == color {
                continue;
            }
            let weight = if edge {
                1
            } else {
                1 << (i32::from(y == 0) + i32::from(x == 0))
            };
            sum[c] += input[((row + y) * width + col + x) as usize].max(0.0) * weight as f32;
            count[c] += weight;
        }
    }
    let center = input[(row * width + col) as usize].max(0.0);
    std::array::from_fn(|c| {
        if c == color || (edge && count[c] == 0) {
            center
        } else {
            (sum[c] / count[c] as f32).max(0.0)
        }
    })
}

struct LinearPhase {
    color: usize,
    neighbors: [Vec<(i32, f32)>; 3],
    weights: [f32; 3],
}

pub(super) struct LinearInterpolation<'a, const BOX: bool> {
    pattern: &'a XTrans,
    width: i32,
    height: i32,
    phases: [[LinearPhase; 6]; 6],
}

impl<'a, const BOX: bool> LinearInterpolation<'a, BOX> {
    pub(super) fn new(pattern: &'a XTrans, width: i32, height: i32) -> Self {
        let phases = std::array::from_fn(|row| {
            std::array::from_fn(|col| {
                let color = pattern[row][col] as usize;
                let mut neighbors = std::array::from_fn(|_| Vec::new());
                let mut weights = [0.0; 3];
                for y in -1..=1 {
                    for x in -1..=1 {
                        let c = fc(pattern, row as i32 + y, col as i32 + x);
                        if BOX || c != color {
                            let weight = if !BOX && (y == 0 || x == 0) { 2.0 } else { 1.0 };
                            neighbors[c].push((y * width + x, weight));
                            weights[c] += weight;
                        }
                    }
                }
                LinearPhase {
                    color,
                    neighbors,
                    weights,
                }
            })
        });
        Self {
            pattern,
            width,
            height,
            phases,
        }
    }

    pub(super) fn pixel(&self, input: &[f32], row: i32, col: i32) -> [f32; 3] {
        if row == 0 || row == self.height - 1 || col == 0 || col == self.width - 1 {
            if BOX {
                let mut sums = [0.0; 3];
                let mut counts = [0; 3];
                for y in (row - 1).max(0)..=(row + 1).min(self.height - 1) {
                    for x in (col - 1).max(0)..=(col + 1).min(self.width - 1) {
                        let c = fc(self.pattern, y, x);
                        sums[c] += input[(y * self.width + x) as usize].max(0.0);
                        counts[c] += 1;
                    }
                }
                return std::array::from_fn(|c| sums[c] * box_reciprocal(counts[c]));
            }
            return linear_pixel(input, self.width, self.height, self.pattern, row, col);
        }
        let p = row * self.width + col;
        let phase = &self.phases[row as usize % 6][col as usize % 6];
        std::array::from_fn(|c| {
            if !BOX && c == phase.color {
                input[p as usize].max(0.0)
            } else {
                let sum = phase.neighbors[c]
                    .iter()
                    .fold(0.0, |sum, &(offset, weight)| {
                        sum + input[(p + offset) as usize].max(0.0) * weight
                    });
                if BOX {
                    sum * box_reciprocal(phase.weights[c] as usize)
                } else {
                    (sum / phase.weights[c]).max(0.0)
                }
            }
        })
    }
}

fn box_reciprocal(count: usize) -> f32 {
    // demosaic_box3._omp_fn.0:0x1cea uses rcpps with the Newton step
    // 2*r - (count*r)*r. The RCD Intel table supplies r for integer counts 1..=9.
    // A color absent from a clipped window uses the same scale as count one.
    const RECIP: [u32; 10] = [
        0x3f7fffff, 0x3f7fffff, 0x3effffff, 0x3eaaaaaa, 0x3e7fffff, 0x3e4ccccc, 0x3e2aaaaa,
        0x3e124924, 0x3dffffff, 0x3de38e38,
    ];
    f32::from_bits(RECIP[count])
}

/// Full-resolution X-Trans VNG. The CFA matrix is phased to the image origin.
/// Width and height must be at least 24. The fourth lane is set to zero.
pub fn vng(out: &mut [f32], input: &[f32], width: usize, height: usize, pattern: &XTrans) {
    assert!(width >= 24 && height >= 24);
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), width * height * 4);
    let (w, h) = (width as i32, height as i32);
    let interpolate = LinearInterpolation::<false>::new(pattern, w, h);
    let phases: [[Phase; 6]; 6] = std::array::from_fn(|y| {
        std::array::from_fn(|x| Phase::new(|dy, dx| fc(pattern, y as i32 + dy, x as i32 + dx), w))
    });
    // Each band owns its output and reads its own linear pixels with a two-row halo.
    const BAND_ROWS: usize = 32;
    let row_size = width * 4;
    let render = |start: usize, band: &mut [f32]| {
        let start = start as i32;
        let end = start + (band.len() / row_size) as i32;
        let first = (start - 2).max(0);
        let last = (end + 2).min(h);
        let mut linear = Vec::with_capacity((last - first) as usize * width);
        for row in first..last {
            for col in 0..w {
                linear.push(interpolate.pixel(input, row, col));
            }
        }
        for (y, line) in band.chunks_exact_mut(row_size).enumerate() {
            let row = start + y as i32;
            for (x, out) in line.chunks_exact_mut(4).enumerate() {
                let col = x as i32;
                let p = (row - first) * w + col;
                let result = if (2..h - 2).contains(&row) && (2..w - 2).contains(&col) {
                    phases[row as usize % 6][x % 6].interpolate(&linear, p)
                } else {
                    linear[p as usize]
                };
                for (dst, value) in out[..3].iter_mut().zip(result) {
                    *dst = value.max(0.0);
                }
                out[3] = 0.0;
            }
        }
    };
    let band_size = row_size * BAND_ROWS;
    let complete = out.len() / band_size;
    let (full, tail) = out.split_at_mut(complete * band_size);
    lx_par::par_bands_mut(full, band_size, 1, |start, bands| {
        for (index, band) in bands.chunks_exact_mut(band_size).enumerate() {
            render((start + index) * BAND_ROWS, band);
        }
    });
    if !tail.is_empty() {
        render(complete * BAND_ROWS, tail);
    }
}

/// Bayer VNG with the two green photosite phases kept separate until output.
/// `linear_only` selects the low-detail input of darktable's dual demosaic.
/// The filter word must encode regular Bayer with both greens in lane 1.
pub fn vng_bayer(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    filters: u32,
    linear_only: bool,
) {
    let filters4 = filters | if filters & 3 == 1 { 0x03030303 } else { 0x0c0c0c0c };
    vng_bayer_planes(out, input, width, height, filters4, linear_only, true);
}

/// Keep the original four CFA planes for the CYGM camera conversion.
pub fn vng_four_color_bayer(
    out: &mut [f32], input: &[f32], width: usize, height: usize, filters: u32,
) {
    vng_bayer_planes(out, input, width, height, filters, false, false);
}

fn vng_bayer_planes(
    out: &mut [f32], input: &[f32], width: usize, height: usize, filters4: u32,
    linear_only: bool, mix_greens: bool,
) {
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), input.len() * 4);
    let color = |y: i32, x: i32| ((filters4 >> ((((y * 2) & 14) + (x & 1)) * 2)) & 3) as usize;
    let (w, h) = (width as i32, height as i32);
    let mut linear = vec![[0.0; 4]; input.len()];
    lx_par::par_bands_mut(&mut linear, width, 8, |start, band| {
        for (y, row) in band.chunks_exact_mut(width).enumerate() {
            let y = (start + y) as i32;
            for (x, pixel) in row.iter_mut().enumerate() {
                let x = x as i32;
                let center = color(y, x);
                let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
                let mut sum = [0.0; 4];
                let mut weight = [0; 4];
                for yy in (y - 1).max(0)..=(y + 1).min(h - 1) {
                    for xx in (x - 1).max(0)..=(x + 1).min(w - 1) {
                        let c = color(yy, xx);
                        if c != center {
                            let k = if !edge && (yy == y || xx == x) { 2 } else { 1 };
                            sum[c] += input[(yy * w + xx) as usize].max(0.0) * k as f32;
                            weight[c] += k;
                        }
                    }
                }
                let sampled = input[(y * w + x) as usize].max(0.0);
                *pixel = std::array::from_fn(|c| {
                    if weight[c] == 0 { sampled } else { sum[c] / weight[c] as f32 }
                });
            }
        }
    });
    let phases: [[Phase; 2]; 8] = std::array::from_fn(|y| {
        std::array::from_fn(|x| Phase::new(|dy, dx| color(y as i32 + dy, x as i32 + dx), w))
    });
    lx_par::par_bands_mut(out, width * 4, 8, |start, band| {
        for (y, row) in band.chunks_exact_mut(width * 4).enumerate() {
            let y = (start + y) as i32;
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let index = y * w + x as i32;
                let [r, g1, b, g2] = if !linear_only && (2..h - 2).contains(&y)
                    && (2..w - 2).contains(&(x as i32))
                {
                    phases[y as usize % 8][x % 2].interpolate(&linear, index)
                } else {
                    linear[index as usize]
                };
                let planes = if mix_greens { [r, 0.5 * (g1 + g2), b, 0.0] } else { [r, g1, b, g2] };
                pixel.copy_from_slice(&planes.map(|value| value.max(0.0)));
            }
        }
    });
}

// Ordered gradient terms from vng.c:151?167.
const TERMS: [[i32; 6]; 64] = [
    [-2, -2, 0, -1, 1, 0x01],
    [-2, -2, 0, 0, 2, 0x01],
    [-2, -1, -1, 0, 1, 0x01],
    [-2, -1, 0, -1, 1, 0x02],
    [-2, -1, 0, 0, 1, 0x03],
    [-2, -1, 0, 1, 2, 0x01],
    [-2, 0, 0, -1, 1, 0x06],
    [-2, 0, 0, 0, 2, 0x02],
    [-2, 0, 0, 1, 1, 0x03],
    [-2, 1, -1, 0, 1, 0x04],
    [-2, 1, 0, -1, 2, 0x04],
    [-2, 1, 0, 0, 1, 0x06],
    [-2, 1, 0, 1, 1, 0x02],
    [-2, 2, 0, 0, 2, 0x04],
    [-2, 2, 0, 1, 1, 0x04],
    [-1, -2, -1, 0, 1, 0x80],
    [-1, -2, 0, -1, 1, 0x01],
    [-1, -2, 1, -1, 1, 0x01],
    [-1, -2, 1, 0, 2, 0x01],
    [-1, -1, -1, 1, 1, 0x88],
    [-1, -1, 1, -2, 1, 0x40],
    [-1, -1, 1, -1, 1, 0x22],
    [-1, -1, 1, 0, 1, 0x33],
    [-1, -1, 1, 1, 2, 0x11],
    [-1, 0, -1, 2, 1, 0x08],
    [-1, 0, 0, -1, 1, 0x44],
    [-1, 0, 0, 1, 1, 0x11],
    [-1, 0, 1, -2, 2, 0x40],
    [-1, 0, 1, -1, 1, 0x66],
    [-1, 0, 1, 0, 2, 0x22],
    [-1, 0, 1, 1, 1, 0x33],
    [-1, 0, 1, 2, 2, 0x10],
    [-1, 1, 1, -1, 2, 0x44],
    [-1, 1, 1, 0, 1, 0x66],
    [-1, 1, 1, 1, 1, 0x22],
    [-1, 1, 1, 2, 1, 0x10],
    [-1, 2, 0, 1, 1, 0x04],
    [-1, 2, 1, 0, 2, 0x04],
    [-1, 2, 1, 1, 1, 0x04],
    [0, -2, 0, 0, 2, 0x80],
    [0, -1, 0, 1, 2, 0x88],
    [0, -1, 1, -2, 1, 0x40],
    [0, -1, 1, 0, 1, 0x11],
    [0, -1, 2, -2, 1, 0x40],
    [0, -1, 2, -1, 1, 0x20],
    [0, -1, 2, 0, 1, 0x30],
    [0, -1, 2, 1, 2, 0x10],
    [0, 0, 0, 2, 2, 0x08],
    [0, 0, 2, -2, 2, 0x40],
    [0, 0, 2, -1, 1, 0x60],
    [0, 0, 2, 0, 2, 0x20],
    [0, 0, 2, 1, 1, 0x30],
    [0, 0, 2, 2, 2, 0x10],
    [0, 1, 1, 0, 1, 0x44],
    [0, 1, 1, 2, 1, 0x10],
    [0, 1, 2, -1, 2, 0x40],
    [0, 1, 2, 0, 1, 0x60],
    [0, 1, 2, 1, 1, 0x20],
    [0, 1, 2, 2, 1, 0x10],
    [1, -2, 1, 0, 1, 0x80],
    [1, -1, 1, 1, 1, 0x88],
    [1, 0, 1, 2, 1, 0x08],
    [1, 0, 2, -1, 1, 0x40],
    [1, 0, 2, 1, 1, 0x10],
];
