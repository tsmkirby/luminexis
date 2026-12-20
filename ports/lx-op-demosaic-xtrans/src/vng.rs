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
    fn new(pattern: &XTrans, row: i32, col: i32, width: i32) -> Self {
        let sampled = |y, x| fc(pattern, row + y, col + x);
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

    fn interpolate(&self, linear: &[[f32; 3]], p: i32) -> [f32; 3] {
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
        let mut sum = [0.0; 3];
        let mut count = 0;
        for (d, gradient) in gradients.into_iter().enumerate() {
            if gradient <= threshold {
                let mut neighbor = pixel(self.neighbors[d]);
                let same = self.same_color[d];
                if same != 0 {
                    neighbor[self.color] = (center[self.color] + pixel(same)[self.color]) * 0.5;
                }
                for c in 0..3 {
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
                (sampled + (sum[c] - sum[self.color]) * scale).max(0.0)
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

/// Full-resolution X-Trans VNG. The CFA matrix is phased to the image origin.
/// Width and height must be at least 24. The fourth lane is set to zero.
pub fn vng(out: &mut [f32], input: &[f32], width: usize, height: usize, pattern: &XTrans) {
    assert!(width >= 24 && height >= 24);
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), width * height * 4);
    let (w, h) = (width as i32, height as i32);
    let phases: [[Phase; 6]; 6] = std::array::from_fn(|y| {
        std::array::from_fn(|x| Phase::new(pattern, y as i32, x as i32, w))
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
                linear.push(linear_pixel(input, w, h, pattern, row, col));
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
                out[..3].copy_from_slice(&result);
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
