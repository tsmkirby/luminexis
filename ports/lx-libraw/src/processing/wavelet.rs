// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/postprocessing/postprocessing_aux.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{validate_image, BayerCfa, Error, Image, InvalidRawImage};

#[derive(Clone, Copy)]
pub struct WaveletLevels {
    pub maximum: u32,
    pub black: u32,
    pub channel_black: [u32; 4],
}

/// Denoise a raw2image raster before scaling. Active dimensions are in sensor coordinates.
pub fn wavelet_denoise(
    image: &mut Image,
    cfa: BayerCfa,
    active: (usize, usize),
    shrink: bool,
    threshold: f32,
    pre_mul: [f32; 4],
    levels: &mut WaveletLevels,
) -> Result<(), Error> {
    validate_image(image)?;
    let (width, height) = (image.width, image.height);
    if width < 65 || height < 65 {
        return Ok(());
    }
    let shift = usize::from(shrink);
    if !threshold.is_finite()
        || threshold < 0.
        || levels.maximum == 0
        || !(1..=4).contains(&cfa.colors)
        || (width, height) != (active.0.div_ceil(1 << shift), active.1.div_ceil(1 << shift))
    {
        return Err(InvalidRawImage);
    }
    let scale = levels.maximum.leading_zeros().saturating_sub(16);
    levels.maximum <<= scale;
    levels.black <<= scale;
    for black in &mut levels.channel_black {
        *black <<= scale;
    }
    let count = width * height;
    let mut accum = vec![0.; count];
    let mut low = vec![0.; count];
    let mut next = vec![0.; count];
    let mut scratch = vec![0.; height];
    let join_green = cfa.filters != 0 && cfa.colors == 3;
    let channels = cfa.colors + usize::from(join_green);
    const NOISE: [f32; 5] = [0.8002, 0.2735, 0.1202, 0.0585, 0.0291];
    for c in 0..channels {
        for (value, p) in low.iter_mut().zip(&image.pixels) {
            *value = (256. * f64::from(u32::from(p[c]) << scale).sqrt()) as f32;
        }
        accum.fill(0.);
        for (level, noise) in NOISE.into_iter().enumerate() {
            let radius = 1 << level;
            for (input, output) in low.chunks_exact(width).zip(next.chunks_exact_mut(width)) {
                for (i, value) in output.iter_mut().enumerate() {
                    *value = hat(input, i, radius, 1, width);
                }
            }
            for col in 0..width {
                for (i, value) in scratch.iter_mut().enumerate() {
                    *value = hat(&next[col..], i, radius, width, height);
                }
                for (row, &value) in scratch.iter().enumerate() {
                    next[row * width + col] = value;
                }
            }
            let limit = threshold * noise;
            for ((total, &before), &after) in accum.iter_mut().zip(&low).zip(&next) {
                *total += soft_threshold(before - after, limit);
            }
            std::mem::swap(&mut low, &mut next);
        }
        for ((pixel, &detail), &base) in image.pixels.iter_mut().zip(&accum).zip(&low) {
            let value = detail + base;
            pixel[c] = (value * value * (1. / 65536.)) as u16;
        }
    }
    if join_green {
        balance_green(
            image,
            cfa,
            active,
            shift,
            threshold,
            pre_mul,
            levels.channel_black,
        );
    }
    Ok(())
}

fn hat(input: &[f32], pos: usize, radius: usize, stride: usize, size: usize) -> f32 {
    let left = pos.abs_diff(radius);
    let right = if pos + radius < size {
        pos + radius
    } else {
        2 * size - 2 - pos - radius
    };
    let (center, left, right) = (
        2. * input[pos * stride],
        input[left * stride],
        input[right * stride],
    );
    // The archive adds the two neighbours first in the interior and in the
    // packed lanes of the strided edge loops.
    let interior = pos >= radius && pos + radius < size;
    let value = if interior || (stride != 1 && radius != 1) {
        (left + right) + center
    } else if stride == 1 && pos < radius {
        (center + right) + left
    } else {
        (center + left) + right
    };
    value * 0.25
}

fn soft_threshold(value: f32, cutoff: f32) -> f32 {
    if value < -cutoff {
        value + cutoff
    } else if value > cutoff {
        value - cutoff
    } else {
        0.
    }
}

fn balance_green(
    image: &mut Image,
    cfa: BayerCfa,
    (width, height): (usize, usize),
    shift: usize,
    threshold: f32,
    pre_mul: [f32; 4],
    black: [u32; 4],
) {
    let channel = [cfa.channel(0, 0) | 1, cfa.channel(1, 0) | 1];
    let gains = [0, 1].map(|p| {
        (0.125 * f64::from(pre_mul[channel[1 - p]]) / f64::from(pre_mul[channel[p]])) as f32
    });
    let black = channel.map(|c| black[c] as i32);
    let mut window = [0, 1, 2].map(|_| vec![0u16; width]);
    let stride = image.width;
    let index = |row, col| (row >> shift) * stride + (col >> shift);
    let load = |buffer: &mut [u16], image: &Image, row: usize| {
        for col in ((cfa.channel(row, 1) & 1)..width).step_by(2) {
            buffer[col] = image.pixels[index(row, col)][cfa.channel(row, col)];
        }
    };
    load(&mut window[0], image, 0);
    load(&mut window[1], image, 1);
    for row in 1..height - 1 {
        load(&mut window[(row + 1) % 3], image, row + 1);
        let read = |r: usize, c: usize| i32::from(window[r % 3][c]);
        let parity = row & 1;
        for col in ((cfa.channel(row, 0) & 1) + 1..width - 1).step_by(2) {
            let diagonal = read(row - 1, col - 1)
                + read(row - 1, col + 1)
                + read(row + 1, col - 1)
                + read(row + 1, col + 1);
            let weighted = (diagonal - black[1 - parity] * 4) as f32 * gains[parity];
            let mean =
                (f64::from(weighted) + f64::from(read(row, col) + black[parity]) * 0.5) as f32;
            let mean = mean.max(0.);
            let average = mean.sqrt();
            let pixel = &mut image.pixels[index(row, col)][cfa.channel(row, col)];
            let diff = (f64::from(*pixel).sqrt() - f64::from(average)) as f32;
            let cutoff = threshold * (1. / 512.);
            let square = if diff < -cutoff {
                let sample = (average + cutoff) + diff;
                sample * sample
            } else if diff > cutoff {
                let sample = (average - cutoff) + diff;
                sample * sample
            } else {
                // The shipped in-band path uses the mean directly, eliding sqrt(mean)^2.
                mean
            };
            *pixel = (f64::from(square) + 0.5) as u16;
        }
    }
}
