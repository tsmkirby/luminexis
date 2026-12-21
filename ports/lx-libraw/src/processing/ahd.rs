// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/demosaic/ahd_demosaic.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{
    border_interpolate, rgb::XYZ_RGB, validate_image, BayerCfa, Error, Image, InvalidRawImage,
};

const TILE: usize = 512;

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
    let mut mosaic = Vec::with_capacity(image.pixels.len());
    for (y, row) in image.pixels.chunks_exact(width).enumerate() {
        let channels = [cfa.channel(y, 0), cfa.channel(y, 1)];
        mosaic.extend(
            row.iter()
                .enumerate()
                .map(|(x, pixel)| pixel[channels[x & 1]]),
        );
    }
    let lab = Lab::new(rgb_cam);
    let band = TILE - 6;
    let bands = (height - 10).div_ceil(band);
    let worker_bands = bands.div_ceil(workers.clamp(1, bands));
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
    if worker_bands == bands {
        fill(output, 0);
    } else {
        std::thread::scope(|scope| {
            for (i, rows) in output.chunks_mut(width * band * worker_bands).enumerate() {
                scope.spawn(move || fill(rows, i * worker_bands));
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

    let w = width as isize;
    let adjacent = [-1, 1, -w, w];
    let mut homo = vec![[0u8; 2]; width * height];
    for y in 2..height - 2 {
        for x in 2..width - 2 {
            let i = y * width + x;
            let [(l0, ab0), (l1, ab1)] = cie.each_ref().map(|pixels| {
                let diff = adjacent.map(|d| {
                    let [l, a, b] = std::array::from_fn(|c| {
                        i32::from(pixels[i][c]) - i32::from(pixels[i.wrapping_add_signed(d)][c])
                    });
                    (
                        l.unsigned_abs(),
                        a.unsigned_abs()
                            .wrapping_pow(2)
                            .wrapping_add(b.unsigned_abs().wrapping_pow(2)),
                    )
                });
                (diff.map(|d| d.0), diff.map(|d| d.1))
            });
            let l_max = l0[0].max(l0[1]).min(l1[2].max(l1[3]));
            let ab_max = ab0[0].max(ab0[1]).min(ab1[2].max(ab1[3]));
            homo[i] = [(l0, ab0), (l1, ab1)].map(|(l, ab)| {
                l.into_iter()
                    .zip(ab)
                    .filter(|&(l, ab)| l <= l_max && ab <= ab_max)
                    .count() as u8
            });
        }
    }
    for y in 3..height - 3 {
        for x in 3..width - 3 {
            let i = y * width + x;
            let mut sum = [0u8; 2];
            for line in [i - width, i, i + width] {
                for &[a, b] in &homo[line - 1..=line + 1] {
                    sum[0] += a;
                    sum[1] += b;
                }
            }
            let output = if sum[0] == sum[1] {
                std::array::from_fn(|c| {
                    ((u32::from(rgb[0][i][c]) + u32::from(rgb[1][i][c])) >> 1) as u16
                })
            } else {
                rgb[usize::from(sum[1] > sum[0])][i]
            };
            output_rows[(y - 3) * stride + left + x][..3].copy_from_slice(&output);
        }
    }
}
