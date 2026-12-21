// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/postprocessing/postprocessing_utils{,_dcrdefs}.cpp
// and src/tables/colorconst.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{validate_image, Error, Image, InvalidRawImage};

pub(super) const XYZ_RGB: [[f64; 3]; 3] = [
    [0.4124564, 0.3575761, 0.1804375],
    [0.2126729, 0.7151522, 0.0721750],
    [0.0193339, 0.1191920, 0.9503041],
];

// Three-channel calibration from src/utils/utils_dcraw.cpp.
pub(crate) fn camera_coefficients(
    cam_xyz: [[f32; 3]; 4],
    pre_mul: &mut [f32; 4],
    rgb_cam: &mut [[f32; 4]; 3],
) {
    camera_coefficients_f64(cam_xyz.map(|row| row.map(f64::from)), pre_mul, rgb_cam);
}

pub(crate) fn camera_coefficients_f64(
    cam_xyz: [[f64; 3]; 4],
    pre_mul: &mut [f32; 4],
    rgb_cam: &mut [[f32; 4]; 3],
) {
    camera_coefficients_for_colors::<3>(cam_xyz, pre_mul, rgb_cam);
}

pub(crate) fn camera_coefficients_for_colors<const COLORS: usize>(
    cam_xyz: [[f64; 3]; 4],
    pre_mul: &mut [f32; 4],
    rgb_cam: &mut [[f32; 4]; 3],
) {
    let mut cam_rgb = [[0.0; 3]; COLORS];
    for (i, row) in cam_rgb.iter_mut().enumerate() {
        for (j, value) in row.iter_mut().enumerate() {
            for (k, xyz) in XYZ_RGB.iter().enumerate() {
                *value += cam_xyz[i][k] * xyz[j];
            }
        }
        let sum = row.iter().sum::<f64>();
        if sum > 0.00001 {
            pre_mul[i] = (1.0 / sum) as f32;
            for value in row {
                *value /= sum;
            }
        } else {
            *row = [0.0; 3];
            pre_mul[i] = 1.;
        }
    }
    let inverse = pseudoinverse(cam_rgb);
    for (i, row) in rgb_cam.iter_mut().enumerate() {
        for (value, column) in row.iter_mut().zip(inverse) {
            *value = column[i] as f32;
        }
    }
}

fn pseudoinverse<const ROWS: usize>(input: [[f64; 3]; ROWS]) -> [[f64; 3]; ROWS] {
    let mut work = [[0.0; 6]; 3];
    for (i, row) in work.iter_mut().enumerate() {
        row[i + 3] = 1.0;
        for (j, value) in row[..3].iter_mut().enumerate() {
            for sample in input {
                *value += sample[i] * sample[j];
            }
        }
    }
    for i in 0..3 {
        let pivot = work[i][i];
        if pivot.abs() > f64::from(0.00001_f32) {
            for value in &mut work[i] {
                *value /= pivot;
            }
        }
        let normalized = work[i];
        for (k, row) in work.iter_mut().enumerate() {
            if k != i {
                let scale = row[i];
                for (value, coefficient) in row.iter_mut().zip(normalized) {
                    *value -= coefficient * scale;
                }
            }
        }
    }
    std::array::from_fn(|i| {
        std::array::from_fn(|j| work[j][3..].iter().zip(input[i]).map(|(a, b)| a * b).sum())
    })
}

const OUTPUT: [[[f64; 3]; 3]; 8] = [
    [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
    [
        [0.715146, 0.284856, 0.],
        [0., 1., 0.],
        [0., 0.041166, 0.958839],
    ],
    [
        [0.593087, 0.404710, 0.002206],
        [0.095413, 0.843149, 0.061439],
        [0.011621, 0.069091, 0.919288],
    ],
    [
        [0.529317, 0.330092, 0.140588],
        [0.098368, 0.873465, 0.028169],
        [0.016879, 0.117663, 0.865457],
    ],
    XYZ_RGB,
    [
        [0.43968015, 0.38295299, 0.17736686],
        [0.08978964, 0.81343316, 0.09677734],
        [0.01754827, 0.11156156, 0.87089017],
    ],
    [
        [0.822488, 0.177511, 0.],
        [0.033200, 0.966800, 0.],
        [0.017089, 0.072411, 0.910499],
    ],
    [
        [0.627452, 0.329249, 0.043299],
        [0.069109, 0.919531, 0.011360],
        [0.016398, 0.088030, 0.895572],
    ],
];

pub type RgbHistogram = [Vec<u32>; 4];

/// Transform linear pixels into a LibRaw output colour space and build its histogram.
/// Output codes 1 through 8 select sRGB, Adobe RGB, Wide Gamut, ProPhoto, XYZ,
/// ACES, DCI-P3 D65, and Rec. 2020. Other codes retain the input samples.
pub fn convert_to_rgb(
    image: &mut Image,
    colors: &mut usize,
    rgb_cam: [[f32; 4]; 3],
    output_color: i32,
    raw_color: &mut bool,
) -> Result<RgbHistogram, Error> {
    convert_to_rgb_with_workers(image, colors, rgb_cam, output_color, raw_color, 1)
}

pub(crate) fn convert_to_rgb_with_workers(
    image: &mut Image,
    colors: &mut usize,
    rgb_cam: [[f32; 4]; 3],
    output_color: i32,
    raw_color: &mut bool,
    workers: usize,
) -> Result<RgbHistogram, Error> {
    validate_image(image)?;
    if !(1..=4).contains(colors) {
        return Err(InvalidRawImage);
    }
    let empty_histogram = || std::array::from_fn(|_| vec![0; 8192]);
    *raw_color |= *colors == 1 || !(1..=8).contains(&output_color);
    let channels = *colors;
    if !*raw_color && channels == 2 {
        return Ok(empty_histogram());
    }
    let matrix = (!*raw_color).then(|| {
        OUTPUT[output_color as usize - 1].map(|row| {
            std::array::from_fn::<_, 4, _>(|channel| {
                (0..3)
                    .map(|k| (row[k] * f64::from(rgb_cam[k][channel])) as f32)
                    .sum::<f32>()
            })
        })
    });
    let process = |pixels: &mut [[u16; 4]]| {
        let mut histogram: RgbHistogram = empty_histogram();
        if let (3, Some(matrix)) = (channels, matrix) {
            let [red, green, blue, _] = &mut histogram;
            for chunk in pixels.chunks_mut(1024) {
                for [r, g, b, _] in &mut *chunk {
                    let [in_r, in_g, in_b] = [*r, *g, *b].map(f32::from);
                    let output = |[mr, mg, mb, _]: [f32; 4]| {
                        // The three-colour loop sums exactly three products left to right.
                        ((mr * in_r + mg * in_g) + mb * in_b) as u16
                    };
                    *r = output(matrix[0]);
                    *g = output(matrix[1]);
                    *b = output(matrix[2]);
                }
                for &[r, g, b, _] in chunk.iter() {
                    red[usize::from(r >> 3)] += 1;
                    green[usize::from(g >> 3)] += 1;
                    blue[usize::from(b >> 3)] += 1;
                }
            }
            return histogram;
        }
        for pixel in pixels {
            if let Some(matrix) = matrix {
                let input = pixel.map(f32::from);
                for (value, row) in pixel.iter_mut().zip(matrix) {
                    let [r, g, b, g2] = std::array::from_fn(|c| row[c] * input[c]);
                    // The shipped four-channel loop folds the high lanes into the low lanes.
                    *value = ((r + b) + (g + g2)) as u16;
                }
            }
            for channel in 0..channels {
                histogram[channel][usize::from(pixel[channel] >> 3)] += 1;
            }
        }
        histogram
    };
    let workers = workers.clamp(1, image.pixels.len().div_ceil(65536).max(1));
    let histogram = if workers == 1 {
        process(&mut image.pixels)
    } else {
        std::thread::scope(|scope| {
            let chunk_size = image.pixels.len().div_ceil(workers);
            let jobs: Vec<_> = image
                .pixels
                .chunks_mut(chunk_size)
                .map(|chunk| scope.spawn(move || process(chunk)))
                .collect();
            let mut histogram = empty_histogram();
            for job in jobs {
                for (total, local) in histogram.iter_mut().zip(job.join().unwrap()) {
                    for (bin, count) in total.iter_mut().zip(local) {
                        *bin += count;
                    }
                }
            }
            histogram
        })
    };
    if *colors == 4 && output_color != 0 {
        *colors = 3;
    }
    Ok(histogram)
}
