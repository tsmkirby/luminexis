// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/demosaic/ahd_demosaic.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{
    border_interpolate, rgb::XYZ_RGB, validate_image, BayerCfa, Error, Image, InvalidRawImage,
};
use crate::lifecycle::{Progress, Stage};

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
    ahd_with_progress(image, cfa, rgb_cam, workers, &mut Progress::default())
}

pub(super) fn ahd_with_progress(
    image: &mut Image,
    cfa: BayerCfa,
    rgb_cam: [[f32; 4]; 3],
    workers: usize,
    progress: &mut Progress<'_>,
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
            let (pairs, tail) = row.as_chunks::<2>();
            let (out, last) = samples.as_chunks_mut::<2>();
            for ([even, odd], [a, b]) in pairs.iter().zip(out) {
                *a = even[channels[0]];
                *b = odd[channels[1]];
            }
            if let ([pixel], [sample]) = (tail, last) {
                *sample = pixel[channels[0]];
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
    let serial_progress = workers <= 1 && progress.has_callback();
    let workers = workers.clamp(1, bands);
    let fill = |output: &mut [[u16; 4]], first_band, scratch: &mut TileScratch| {
        for (i, rows) in output.chunks_mut(width * band).enumerate() {
            let top = 2 + (first_band + i) * band;
            for left in (2..width - 8).step_by(band) {
                let tile = (TILE.min(width - left - 2), TILE.min(height - top - 2));
                scratch.interpolate(&mosaic, rows, width, cfa, &lab, ((left, top), tile));
            }
        }
    };
    let output = &mut image.pixels[5 * width..(height - 5) * width];
    if serial_progress {
        // LibRaw's callback coordinates follow its 512-pixel tiles. Native
        // interpolation uses smaller bands and publishes the same pixels.
        let mut next_callback = 0;
        let mut scratch = TileScratch::default();
        for (index, rows) in output.chunks_mut(width * band).enumerate() {
            if next_callback < (index + 1) * band && next_callback < height - 7 {
                progress.notify(
                    Stage::Interpolate,
                    next_callback as i32,
                    (height - 7) as i32,
                )?;
                next_callback += 512 - 6;
            }
            fill(rows, index, &mut scratch);
        }
        if next_callback < height - 7 {
            progress.notify(
                Stage::Interpolate,
                next_callback as i32,
                (height - 7) as i32,
            )?;
        }
    } else if workers == 1 {
        fill(output, 0, &mut TileScratch::default());
    } else {
        let jobs = std::sync::Mutex::new(output.chunks_mut(width * band).enumerate());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let jobs = &jobs;
                scope.spawn(move || {
                    let mut scratch = TileScratch::default();
                    loop {
                        let job = jobs.lock().unwrap().next();
                        let Some((band, rows)) = job else { break };
                        fill(rows, band, &mut scratch);
                    }
                });
            }
        });
    }
    Ok(())
}

pub(super) struct Lab {
    transfer: &'static [(f32, i16)],
    columns: [[f32; 3]; 3],
}

impl Lab {
    pub(super) fn new(rgb_cam: [[f32; 4]; 3]) -> Self {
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

    pub(super) fn convert(&self, rgb: [u16; 3]) -> [i16; 3] {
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

#[derive(Default)]
struct TileScratch {
    rgb: [Vec<[u16; 3]>; 2],
    cie: [Vec<[i16; 3]>; 2],
    chroma_delta: Vec<i32>,
    homo: Vec<i8>,
    upper: Vec<[(u32, u32); 2]>,
    columns: Vec<i8>,
}

impl TileScratch {
    fn interpolate(
        &mut self,
        mosaic: &[u16],
        output_rows: &mut [[u16; 4]],
        stride: usize,
        cfa: BayerCfa,
        lab: &Lab,
        ((left, top), (width, height)): ((usize, usize), (usize, usize)),
    ) {
        let Self {
            rgb,
            cie,
            chroma_delta,
            homo,
            upper,
            columns,
        } = self;
        chroma_delta.resize(width * height, 0);
        let color = |y, x| cfa.channel(top + y, left + x);
        let directions = [1, stride as isize];
        for ((candidate, cie), step) in rgb.iter_mut().zip(cie.iter_mut()).zip(directions) {
            candidate.resize(width * height, [0; 3]);
            cie.resize(width * height, [0; 3]);
            for (y, row) in chroma_delta.chunks_exact_mut(width).enumerate() {
                let start = (top + y) * stride + left;
                let [outer_left, previous, center, next, outer_right] =
                    [-2 * step, -step, 0, step, 2 * step].map(|delta| {
                        let index = start.wrapping_add_signed(delta);
                        &mosaic[index..index + width]
                    });
                let phase = usize::from(color(y, 0) == 1);
                for x in (phase..width).step_by(2) {
                    let (a, b) = (i32::from(previous[x]), i32::from(next[x]));
                    let measured = i32::from(center[x]);
                    let green = (2 * (a + measured + b)
                        - i32::from(outer_left[x])
                        - i32::from(outer_right[x]))
                        >> 2;
                    row[x] = measured - green.clamp(a.min(b), a.max(b));
                }
            }
            for y in 1..height - 1 {
                let start = (top + y) * stride + left;
                let center = &mosaic[start..start + width];
                let offset = y * width;
                let [above, delta, below] =
                    [offset - width, offset, offset + width].map(|i| &chroma_delta[i..i + width]);
                let row = &mut candidate[offset..offset + width];
                let out = &mut cie[offset..offset + width];
                let phase = usize::from(color(y, 0) == 1);
                if color(y, phase) == 0 {
                    chroma_row::<0, 2>(center, [above, delta, below], phase, row, out, lab);
                } else {
                    chroma_row::<2, 0>(center, [above, delta, below], phase, row, out, lab);
                }
            }
        }

        // The combine pass only needs the difference of the two homogeneity sums.
        homo.resize(width * height, 0);
        let measure = |i, j| {
            [
                difference(cie[0][i], cie[0][j]),
                difference(cie[1][i], cie[1][j]),
            ]
        };
        upper.clear();
        upper.extend((2..width - 2).map(|x| measure(width + x, 2 * width + x)));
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
        columns.resize(width - 4, 0);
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
}

fn chroma_row<const CHROMA: usize, const OPPOSITE: usize>(
    mosaic: &[u16],
    [above, delta, below]: [&[i32]; 3],
    phase: usize,
    row: &mut [[u16; 3]],
    cie: &mut [[i16; 3]],
    lab: &Lab,
) {
    let clip = |value: i32| value.clamp(0, 65535) as u16;
    let neighbours = above.windows(3).zip(delta.windows(3)).zip(below.windows(3));
    for ((((above, delta), below), (&measured, pixel)), (offset, lab_pixel)) in neighbours
        .zip(mosaic[1..].iter().zip(&mut row[1..]))
        .zip(cie[1..].iter_mut().enumerate())
    {
        let measured_i32 = i32::from(measured);
        if offset & 1 == phase {
            pixel[CHROMA] = clip(measured_i32 + ((delta[0] + delta[2]) >> 1));
            pixel[OPPOSITE] = clip(measured_i32 + ((above[1] + below[1]) >> 1));
            pixel[1] = measured;
        } else {
            let green = measured_i32 - delta[1];
            pixel[CHROMA] = measured;
            pixel[OPPOSITE] = clip(green + ((above[0] + above[2] + below[0] + below[2] + 1) >> 2));
            pixel[1] = green as u16;
        }
        *lab_pixel = lab.convert(*pixel);
    }
}

fn difference(a: [i16; 3], b: [i16; 3]) -> (u32, u32) {
    let [l, a, b] = std::array::from_fn(|i| i32::from(a[i]) - i32::from(b[i]));
    (
        l.unsigned_abs(),
        a.wrapping_mul(a).wrapping_add(b.wrapping_mul(b)) as u32,
    )
}
