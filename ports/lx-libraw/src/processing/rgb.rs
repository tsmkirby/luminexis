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
    validate_image(image)?;
    if !(1..=4).contains(colors) {
        return Err(InvalidRawImage);
    }
    let mut histogram = std::array::from_fn(|_| vec![0; 8192]);
    *raw_color |= *colors == 1 || !(1..=8).contains(&output_color);
    if !*raw_color {
        if *colors == 2 {
            return Ok(histogram);
        }
        let matrix = OUTPUT[output_color as usize - 1].map(|row| {
            std::array::from_fn::<_, 4, _>(|channel| {
                (0..3)
                    .map(|k| (row[k] * f64::from(rgb_cam[k][channel])) as f32)
                    .sum::<f32>()
            })
        });
        for pixel in &mut image.pixels {
            let input = pixel.map(f32::from);
            for (value, row) in pixel.iter_mut().zip(matrix) {
                let [r, g, b, g2] = std::array::from_fn(|c| row[c] * input[c]);
                // The shipped four-channel loop folds the high SIMD lanes into the low lanes.
                let sum = if *colors == 4 {
                    (r + b) + (g + g2)
                } else {
                    (r + g) + b
                };
                *value = sum as u16;
            }
        }
    }
    for pixel in &image.pixels {
        for channel in 0..*colors {
            histogram[channel][usize::from(pixel[channel] >> 3)] += 1;
        }
    }
    if *colors == 4 && output_color != 0 {
        *colors = 3;
    }
    Ok(histogram)
}
