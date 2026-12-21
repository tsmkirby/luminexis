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
            for left in (2..width - 5).step_by(band) {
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
    transfer: Vec<f32>,
    matrix: [[f32; 3]; 3],
}

impl Lab {
    fn new(rgb_cam: [[f32; 4]; 3]) -> Self {
        let transfer = (0..65536)
            .map(|i| {
                let r = i as f32 * (1. / 65535.);
                if r > 0.008856 {
                    r.cbrt()
                } else {
                    7.787 * r + 16. / 116.
                }
            })
            .collect();
        let white = [0.95047f32, 1., 1.08883];
        let matrix = std::array::from_fn(|i| {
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
        Self { transfer, matrix }
    }

    fn convert(&self, rgb: [u16; 3]) -> [i16; 3] {
        let rgb = rgb.map(f32::from);
        let [x, y, z] = self.matrix.map(|row| {
            let value = (0..3).fold(0.5, |sum, c| sum + row[c] * rgb[c]);
            self.transfer[usize::from(value as u16)]
        });
        [
            (64. * (116. * y - 16.)) as i16,
            (32000. * (x - y)) as i16,
            (12800. * (y - z)) as i16,
        ]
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
        for y in 0..height {
            for x in 0..width {
                let c = color(y, x);
                if c == 1 {
                    continue;
                }
                let i = (top + y) * stride + left + x;
                let at = |d| i32::from(mosaic[i.wrapping_add_signed(d)]);
                let (previous, next) = (at(-step), at(step));
                let green = (2 * (previous + at(0) + next) - at(-2 * step) - at(2 * step)) >> 2;
                candidate[y * width + x][1] =
                    green.clamp(previous.min(next), previous.max(next)) as u16;
            }
        }
    }
    let mut cie = [0, 1].map(|_| vec![[0i16; 3]; width * height]);
    for (candidate, cie) in rgb.iter_mut().zip(&mut cie) {
        for y in 1..height - 1 {
            for x in 1..width - 1 {
                let i = (top + y) * stride + left + x;
                let j = y * width + x;
                let c = color(y, x);
                let at = |d| i32::from(mosaic[i.wrapping_add_signed(d)]);
                let green = |d| i32::from(candidate[j.wrapping_add_signed(d)][1]);
                let mut pixel = candidate[j];
                if c == 1 {
                    let vertical = color(y + 1, x);
                    for (neighbor, raw_step, tile_step) in [
                        (2 - vertical, 1, 1),
                        (vertical, stride as isize, width as isize),
                    ] {
                        let value = at(0)
                            + ((at(-raw_step) + at(raw_step)
                                - green(-tile_step)
                                - green(tile_step))
                                >> 1);
                        pixel[neighbor] = value.clamp(0, 65535) as u16;
                    }
                } else {
                    let s = stride as isize;
                    let w = width as isize;
                    let sum: i32 = [
                        (-s - 1, -w - 1),
                        (-s + 1, -w + 1),
                        (s - 1, w - 1),
                        (s + 1, w + 1),
                    ]
                    .into_iter()
                    .map(|(raw, tile)| at(raw) - green(tile))
                    .sum();
                    let value = green(0) + ((sum + 1) >> 2);
                    pixel[2 - c] = value.clamp(0, 65535) as u16;
                }
                pixel[c] = mosaic[i];
                candidate[j] = pixel;
                cie[j] = lab.convert(pixel);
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
    for y in 3..height - 3 {
        let output_row = &mut output_rows[(y - 3) * stride + left + 3..][..width - 6];
        for (x, pixel) in (3..width - 3).zip(output_row) {
            let i = y * width + x;
            let [above, center, below] = [i - width, i, i + width].map(|line| {
                let [a, b, c] = homo[line - 1..][..3].try_into().unwrap();
                a + b + c
            });
            let sum: i8 = above + center + below;
            let output = if sum == 0 {
                std::array::from_fn(|c| {
                    ((u32::from(rgb[0][i][c]) + u32::from(rgb[1][i][c])) >> 1) as u16
                })
            } else {
                rgb[usize::from(sum < 0)][i]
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
