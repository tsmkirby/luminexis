// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/demosaic/ahd_demosaic.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{
    border_interpolate, rgb::XYZ_RGB, validate_image, BayerCfa, Error, Image, InvalidRawImage,
};

// Each output pixel uses a three-pixel halo. Smaller tiles keep both directional
// candidates and their CIELab values in cache while exposing more worker jobs.
const TILE: usize = 256;

/// Adaptive Homogeneity-Directed interpolation for three-colour Bayer after pre-interpolation.
pub fn ahd_bayer(
    image: &mut Image,
    cfa: BayerCfa,
    rgb_cam: [[f32; 4]; 3],
    workers: usize,
) -> Result<(), Error> {
    validate_image(image)?;
    cfa.validate()?;
    if !cfa.is_three_color_bayer() {
        return Err(InvalidRawImage);
    }
    border_interpolate(image, cfa, 5);
    if image.width <= 10 || image.height <= 10 {
        return Ok(());
    }
    let (width, height) = (image.width, image.height);
    // All neighbouring reads in the tile stages use the original CFA sample.
    // Copying that band-independent plane lets workers own disjoint output rows.
    let mut mosaic = vec![0; image.pixels.len()];
    let extract = |start: usize, source: &[[u16; 4]], plane: &mut [u16]| {
        for (offset, (row, samples)) in source
            .chunks_exact(width)
            .zip(plane.chunks_exact_mut(width))
            .enumerate()
        {
            let channels = [
                cfa.channel(start + offset, 0),
                cfa.channel(start + offset, 1),
            ];
            for (x, (pixel, sample)) in row.iter().zip(samples).enumerate() {
                *sample = pixel[channels[x & 1]];
            }
        }
    };
    let mosaic_workers = workers.clamp(1, mosaic.len().div_ceil(262144).max(1));
    if mosaic_workers == 1 {
        extract(0, &image.pixels, &mut mosaic);
    } else {
        let rows = height.div_ceil(mosaic_workers);
        std::thread::scope(|scope| {
            for (i, (source, plane)) in image
                .pixels
                .chunks(rows * width)
                .zip(mosaic.chunks_mut(rows * width))
                .enumerate()
            {
                scope.spawn(move || extract(i * rows, source, plane));
            }
        });
    }
    let lab = Lab::new(rgb_cam);
    let band = TILE - 6;
    let bands = (height - 10).div_ceil(band);
    let workers = workers.clamp(1, bands);
    let fill = |output: &mut [[u16; 4]], first_band| {
        for (i, rows) in output.chunks_mut(width * band).enumerate() {
            let top = 2 + (first_band + i) * band;
            for left in (2..width - 8).step_by(band) {
                let tile = (TILE.min(width - left - 2), TILE.min(height - top - 2));
                interpolate_tile(&mosaic, rows, width, cfa, &lab, (left, top), tile);
            }
        }
    };
    let output = &mut image.pixels[5 * width..(height - 5) * width];
    if workers == 1 {
        fill(output, 0);
    } else {
        let jobs = std::sync::Mutex::new(output.chunks_mut(width * band).enumerate());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let jobs = &jobs;
                scope.spawn(move || loop {
                    let job = jobs.lock().unwrap().next();
                    let Some((band, rows)) = job else { break };
                    fill(rows, band);
                });
            }
        });
    }
    Ok(())
}

struct Lab {
    transfer: &'static [(f32, i16)],
    columns: [[f32; 3]; 3],
}

impl Lab {
    fn new(rgb_cam: [[f32; 4]; 3]) -> Self {
        static TRANSFER: std::sync::OnceLock<Vec<(f32, i16)>> = std::sync::OnceLock::new();
        let transfer = TRANSFER.get_or_init(|| {
            (0..65536)
                .map(|i| {
                    let r = i as f32 * (1. / 65535.);
                    let value = if r > 0.008856 {
                        r.cbrt()
                    } else {
                        7.787 * r + 16. / 116.
                    };
                    (value, (64. * (116. * value - 16.)) as i16)
                })
                .collect()
        });
        let white = [0.95047f32, 1., 1.08883];
        let matrix: [[f32; 3]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                (0..3)
                    .map(|k| {
                        // The shipped CIELab loop divides once per row.
                        ((XYZ_RGB[i][k] * (1. / f64::from(white[i]))) * f64::from(rgb_cam[k][j]))
                            as f32
                    })
                    .sum()
            })
        });
        Self {
            transfer,
            columns: std::array::from_fn(|c| [matrix[0][c], matrix[1][c], matrix[2][c]]),
        }
    }

    fn convert(&self, rgb: [u16; 3]) -> [i16; 3] {
        let [(x, _), (y, l), (z, _)] = self.xyz_indices(rgb).map(|index| self.transfer[index]);
        [l, (32000. * (x - y)) as i16, (12800. * (y - z)) as i16]
    }

    fn xyz_indices(&self, rgb: [u16; 3]) -> [usize; 3] {
        let [r, g, b] = rgb.map(f32::from);
        let [red, green, blue] = self.columns;
        std::array::from_fn(|i| {
            usize::from(((0.5 + red[i] * r) + green[i] * g + blue[i] * b) as u16)
        })
    }
}

fn interpolate_tile(
    mosaic: &[u16],
    output_rows: &mut [[u16; 4]],
    stride: usize,
    cfa: BayerCfa,
    lab: &Lab,
    (left, top): (usize, usize),
    (width, height): (usize, usize),
) {
    let mut rgb = [0, 1].map(|_| vec![[0u16; 3]; width * height]);
    let color = |y, x| cfa.channel(top + y, left + x);
    let directions = [1, stride as isize];
    for (candidate, step) in rgb.iter_mut().zip(directions) {
        for (y, row) in candidate.chunks_exact_mut(width).enumerate() {
            let start = (top + y) * stride + left;
            let [outer_left, previous, center, next, outer_right] =
                [-2 * step, -step, 0, step, 2 * step].map(|delta| {
                    let index = start.wrapping_add_signed(delta);
                    &mosaic[index..index + width]
                });
            let phase = usize::from(color(y, 0) == 1);
            for x in (phase..width).step_by(2) {
                let (a, b) = (i32::from(previous[x]), i32::from(next[x]));
                let green = (2 * (a + i32::from(center[x]) + b)
                    - i32::from(outer_left[x])
                    - i32::from(outer_right[x]))
                    >> 2;
                row[x][1] = green.clamp(a.min(b), a.max(b)) as u16;
            }
        }
    }
    let mut cie = [0, 1].map(|_| vec![[0i16; 3]; width * height]);
    for (candidate, cie) in rgb.iter_mut().zip(&mut cie) {
        for y in 1..height - 1 {
            let start = (top + y) * stride + left;
            let north = &mosaic[start - stride..start - stride + width];
            let center = &mosaic[start..start + width];
            let south = &mosaic[start + stride..start + stride + width];
            let first = (y - 1) * width;
            let rows = &mut candidate[first..first + 3 * width];
            let (above, rows) = rows.split_at_mut(width);
            let (row, below) = rows.split_at_mut(width);
            let out = &mut cie[y * width..(y + 1) * width];
            let phase = usize::from(color(y, 0) == 1);
            let chroma = color(y, phase);
            for x in 1..width - 1 {
                let mut pixel = row[x];
                if x & 1 != phase {
                    let h = (i32::from(center[x - 1]) - i32::from(row[x - 1][1]))
                        + (i32::from(center[x + 1]) - i32::from(row[x + 1][1]));
                    let v = (i32::from(north[x]) - i32::from(above[x][1]))
                        + (i32::from(south[x]) - i32::from(below[x][1]));
                    let green = i32::from(center[x]);
                    pixel[chroma] = (green + (h >> 1)).clamp(0, 65535) as u16;
                    pixel[2 - chroma] = (green + (v >> 1)).clamp(0, 65535) as u16;
                    pixel[1] = center[x];
                } else {
                    let sum = (i32::from(north[x - 1]) - i32::from(above[x - 1][1]))
                        + (i32::from(north[x + 1]) - i32::from(above[x + 1][1]))
                        + (i32::from(south[x - 1]) - i32::from(below[x - 1][1]))
                        + (i32::from(south[x + 1]) - i32::from(below[x + 1][1]));
                    let value = i32::from(pixel[1]) + ((sum + 1) >> 2);
                    pixel[2 - chroma] = value.clamp(0, 65535) as u16;
                    pixel[chroma] = center[x];
                }
                row[x] = pixel;
                out[x] = lab.convert(pixel);
            }
        }
    }

    // The combine pass only needs the difference of the two homogeneity sums.
    let mut homo = vec![0i8; width * height];
    let measure = |i, j| {
        [
            difference(cie[0][i], cie[0][j]),
            difference(cie[1][i], cie[1][j]),
        ]
    };
    let mut upper: Vec<_> = (2..width - 2)
        .map(|x| measure(width + x, 2 * width + x))
        .collect();
    for y in 2..height - 2 {
        let start = y * width + 2;
        let mut left = measure(start - 1, start);
        for (x, up) in upper.iter_mut().enumerate() {
            let i = start + x;
            let right = measure(i, i + 1);
            let down = measure(i, i + width);
            let l_max = left[0].0.max(right[0].0).min(up[1].0.max(down[1].0));
            let ab_max = left[0].1.max(right[0].1).min(up[1].1.max(down[1].1));
            let qualifies = |(l, ab)| i8::from((l <= l_max) & (ab <= ab_max));
            let [horizontal, vertical] = [0, 1].map(|d| {
                qualifies(left[d]) + qualifies(right[d]) + qualifies(up[d]) + qualifies(down[d])
            });
            homo[i] = horizontal - vertical;
            left = right;
            *up = down;
        }
    }
    let mut columns = vec![0i8; width - 4];
    for y in 3..height - 3 {
        let start = y * width;
        let range = start + 3..start + width - 3;
        let output_row = &mut output_rows[(y - 3) * stride + left + 3..][..range.len()];
        let [above, center, below] =
            [start - width, start, start + width].map(|line| &homo[line + 2..line + width - 2]);
        for (((column, &above), &center), &below) in
            columns.iter_mut().zip(above).zip(center).zip(below)
        {
            *column = above + center + below;
        }
        let candidates = rgb[0][range.clone()].iter().zip(&rgb[1][range]);
        for ((window, (&horizontal, &vertical)), pixel) in
            columns.windows(3).zip(candidates).zip(output_row)
        {
            let sum = window[0] + window[1] + window[2];
            let output = if sum == 0 {
                std::array::from_fn(|c| {
                    ((u32::from(horizontal[c]) + u32::from(vertical[c])) >> 1) as u16
                })
            } else if sum > 0 {
                horizontal
            } else {
                vertical
            };
            pixel[..3].copy_from_slice(&output);
        }
    }
}

fn difference(a: [i16; 3], b: [i16; 3]) -> (u32, u32) {
    let [l, a, b] = std::array::from_fn(|i| i32::from(a[i]) - i32::from(b[i]));
    (
        l.unsigned_abs(),
        a.wrapping_mul(a).wrapping_add(b.wrapping_mul(b)) as u32,
    )
}
