// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/postprocessing/postprocessing_aux.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{validate_image, Error, Image, InvalidRawImage};

/// Apply the post-interpolation highlight stage using the resolved scale-colour gains.
pub fn process_highlights(
    image: &mut Image,
    colors: usize,
    pre_mul: [f32; 4],
    mode: i32,
    shrink: bool,
) -> Result<(), Error> {
    validate_image(image)?;
    if !(1..=4).contains(&colors) {
        return Err(InvalidRawImage);
    }
    match mode {
        2 if colors >= 3 => blend(image, colors, pre_mul),
        3.. => recover(image, colors, pre_mul, mode, shrink),
        _ => {}
    }
    Ok(())
}

fn blend(image: &mut Image, colors: usize, pre_mul: [f32; 4]) {
    const TRANSFORMS: [[[f32; 4]; 4]; 2] = [
        [
            [1., 1., 1., 0.],
            [1.7320508, -1.7320508, 0., 0.],
            [-1., -1., 2., 0.],
            [0.; 4],
        ],
        [
            [1., 1., 1., 1.],
            [1., -1., 1., -1.],
            [1., 1., -1., -1.],
            [1., -1., -1., 1.],
        ],
    ];
    const INVERSE_RGB: [[f32; 4]; 4] = [
        [1., 0.8660254, -0.5, 0.],
        [1., -0.8660254, -0.5, 0.],
        [1., 0., 1., 0.],
        [0.; 4],
    ];
    let transform = &TRANSFORMS[colors - 3];
    let inverse = if colors == 3 { &INVERSE_RGB } else { transform };
    let clip = pre_mul[..colors]
        .iter()
        .map(|gain| (65535. * gain) as i32)
        .min()
        .unwrap() as f32;
    for pixel in &mut image.pixels {
        let original = pixel.map(f32::from);
        if !original[..colors].iter().any(|&value| value > clip) {
            continue;
        }
        let [mut full, clipped] = [original, original.map(|value| value.min(clip))].map(|camera| {
            transform.map(|row| {
                (0..colors)
                    .map(|c| (row[c] * camera[c]) as i32 as f32)
                    .sum::<f32>()
            })
        });
        let energy = |lab: [f32; 4]| lab[1..colors].iter().map(|n| n * n).sum::<f32>();
        let ratio = (energy(clipped) / energy(full)).sqrt();
        for value in &mut full[1..colors] {
            *value *= ratio;
        }
        for (value, row) in pixel[..colors].iter_mut().zip(inverse) {
            let [l, a, b, extra] = std::array::from_fn(|c| row[c] * full[c]);
            // The archive reassociates four lanes and multiplies by the reciprocal.
            let camera = if colors == 4 {
                (l + b) + (a + extra)
            } else {
                (l + a) + b
            };
            *value = (camera * (1. / colors as f32)) as i32 as u16;
        }
    }
}

fn recover(image: &mut Image, colors: usize, pre_mul: [f32; 4], mode: i32, shrink: bool) {
    const NEIGHBORS: [(isize, isize); 8] = [
        (-1, -1),
        (-1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
        (1, 0),
        (1, -1),
        (0, -1),
    ];
    let saturation = pre_mul.map(|gain| (32000. * gain) as i32);
    if saturation[..colors].iter().any(|&value| value < 1) {
        return;
    }
    let mut reference = 0;
    for channel in 1..colors {
        if pre_mul[channel] > pre_mul[reference] {
            reference = channel;
        }
    }
    let cell = if shrink { 2 } else { 4 };
    let (width, height) = (image.width / cell, image.height / cell);
    let mut map = vec![0.0; width * height];
    let grow = 2.0f32.powi(4 - mode);
    for (channel, &sat) in saturation[..colors].iter().enumerate() {
        if channel == reference {
            continue;
        }
        map.fill(0.);
        for y in 0..height {
            for x in 0..width {
                let mut sum = 0;
                let mut weight = 0;
                let mut count = 0;
                for row in y * cell..(y + 1) * cell {
                    for col in x * cell..(x + 1) * cell {
                        let pixel = image.pixels[row * image.width + col];
                        if i32::from(pixel[channel]) / sat == 1 && pixel[reference] > 24000 {
                            sum += u32::from(pixel[channel]);
                            weight += u32::from(pixel[reference]);
                            count += 1;
                        }
                    }
                }
                if count == cell * cell {
                    map[y * width + x] = sum as f32 / weight as f32;
                }
            }
        }
        for _ in 0..(32. / grow) as i32 {
            let mut changed = false;
            for y in 0..height {
                for x in 0..width {
                    let index = y * width + x;
                    if map[index] != 0. {
                        continue;
                    }
                    let mut sum = 0.;
                    let mut count = 0;
                    for (direction, &(dy, dx)) in NEIGHBORS.iter().enumerate() {
                        let ny = y.wrapping_add_signed(dy);
                        let nx = x.wrapping_add_signed(dx);
                        if ny < height && nx < width && map[ny * width + nx] > 0. {
                            let weight = 1 + (direction & 1);
                            sum += weight as f32 * map[ny * width + nx];
                            count += weight;
                        }
                    }
                    if count > 3 {
                        map[index] = -(sum + grow) / (count as f32 + grow);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
            for value in &mut map {
                *value = value.abs();
            }
        }
        for (row, line) in image
            .pixels
            .chunks_exact_mut(image.width)
            .take(height * cell)
            .enumerate()
        {
            for (col, pixel) in line[..width * cell].iter_mut().enumerate() {
                let ratio = map[(row / cell) * width + col / cell];
                let ratio = if ratio == 0. { 1. } else { ratio };
                if i32::from(pixel[channel]) / sat > 1 {
                    let recovered = (f32::from(pixel[reference]) * ratio) as u16;
                    pixel[channel] = pixel[channel].max(recovered);
                }
            }
        }
    }
}
