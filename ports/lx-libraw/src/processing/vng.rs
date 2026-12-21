// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/demosaic/misc_demosaic.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{bilinear_bayer, BayerCfa, Error, Image};

const TERMS: [([isize; 2], [isize; 2], u32, u8); 64] = [
    ([-2, -2], [0, -1], 0, 0x01),
    ([-2, -2], [0, 0], 1, 0x01),
    ([-2, -1], [-1, 0], 0, 0x01),
    ([-2, -1], [0, -1], 0, 0x02),
    ([-2, -1], [0, 0], 0, 0x03),
    ([-2, -1], [0, 1], 1, 0x01),
    ([-2, 0], [0, -1], 0, 0x06),
    ([-2, 0], [0, 0], 1, 0x02),
    ([-2, 0], [0, 1], 0, 0x03),
    ([-2, 1], [-1, 0], 0, 0x04),
    ([-2, 1], [0, -1], 1, 0x04),
    ([-2, 1], [0, 0], 0, 0x06),
    ([-2, 1], [0, 1], 0, 0x02),
    ([-2, 2], [0, 0], 1, 0x04),
    ([-2, 2], [0, 1], 0, 0x04),
    ([-1, -2], [-1, 0], 0, 0x80),
    ([-1, -2], [0, -1], 0, 0x01),
    ([-1, -2], [1, -1], 0, 0x01),
    ([-1, -2], [1, 0], 1, 0x01),
    ([-1, -1], [-1, 1], 0, 0x88),
    ([-1, -1], [1, -2], 0, 0x40),
    ([-1, -1], [1, -1], 0, 0x22),
    ([-1, -1], [1, 0], 0, 0x33),
    ([-1, -1], [1, 1], 1, 0x11),
    ([-1, 0], [-1, 2], 0, 0x08),
    ([-1, 0], [0, -1], 0, 0x44),
    ([-1, 0], [0, 1], 0, 0x11),
    ([-1, 0], [1, -2], 1, 0x40),
    ([-1, 0], [1, -1], 0, 0x66),
    ([-1, 0], [1, 0], 1, 0x22),
    ([-1, 0], [1, 1], 0, 0x33),
    ([-1, 0], [1, 2], 1, 0x10),
    ([-1, 1], [1, -1], 1, 0x44),
    ([-1, 1], [1, 0], 0, 0x66),
    ([-1, 1], [1, 1], 0, 0x22),
    ([-1, 1], [1, 2], 0, 0x10),
    ([-1, 2], [0, 1], 0, 0x04),
    ([-1, 2], [1, 0], 1, 0x04),
    ([-1, 2], [1, 1], 0, 0x04),
    ([0, -2], [0, 0], 1, 0x80),
    ([0, -1], [0, 1], 1, 0x88),
    ([0, -1], [1, -2], 0, 0x40),
    ([0, -1], [1, 0], 0, 0x11),
    ([0, -1], [2, -2], 0, 0x40),
    ([0, -1], [2, -1], 0, 0x20),
    ([0, -1], [2, 0], 0, 0x30),
    ([0, -1], [2, 1], 1, 0x10),
    ([0, 0], [0, 2], 1, 0x08),
    ([0, 0], [2, -2], 1, 0x40),
    ([0, 0], [2, -1], 0, 0x60),
    ([0, 0], [2, 0], 1, 0x20),
    ([0, 0], [2, 1], 0, 0x30),
    ([0, 0], [2, 2], 1, 0x10),
    ([0, 1], [1, 0], 0, 0x44),
    ([0, 1], [1, 2], 0, 0x10),
    ([0, 1], [2, -1], 1, 0x40),
    ([0, 1], [2, 0], 0, 0x60),
    ([0, 1], [2, 1], 0, 0x20),
    ([0, 1], [2, 2], 0, 0x10),
    ([1, -2], [1, 0], 0, 0x80),
    ([1, -1], [1, 1], 0, 0x88),
    ([1, 0], [1, 2], 0, 0x08),
    ([1, 0], [2, -1], 0, 0x40),
    ([1, 0], [2, 1], 0, 0x10),
];

const NEIGHBORS: [[isize; 2]; 8] = [
    [-1, -1],
    [-1, 0],
    [-1, 1],
    [0, 1],
    [1, 1],
    [1, 0],
    [1, -1],
    [0, -1],
];

struct Gradient {
    first: isize,
    second: isize,
    channel: usize,
    shift: u32,
    mask: u8,
}

/// Variable Number of Gradients interpolation for ordinary Bayer CFA patterns.
pub fn vng_bayer(image: &mut Image, cfa: BayerCfa) -> Result<(), Error> {
    bilinear_bayer(image, cfa)?;
    let (width, height) = (image.width, image.height);
    if width < 5 || height < 5 {
        return Ok(());
    }
    let offset = |[y, x]: [isize; 2]| y * width as isize + x;
    let phases: [_; 16] = std::array::from_fn(|phase| {
        let (row, col) = (phase / 2, phase % 2);
        let channel = |[y, x]: [isize; 2]| {
            cfa.channel(row.wrapping_add_signed(y), col.wrapping_add_signed(x))
        };
        let center = channel([0, 0]);
        let gradients = TERMS
            .iter()
            .filter_map(|&(first, second, shift, mask)| {
                let color = channel(first);
                let diagonal = if channel([0, 1]) == color && channel([1, 0]) == color {
                    2
                } else {
                    1
                };
                (channel(second) == color
                    && (first[0].abs_diff(second[0]) != diagonal
                        || first[1].abs_diff(second[1]) != diagonal))
                    .then(|| Gradient {
                        first: offset(first),
                        second: offset(second),
                        channel: color,
                        shift,
                        mask,
                    })
            })
            .collect::<Vec<_>>();
        let neighbors = NEIGHBORS.map(|step| {
            let twice = step.map(|n| 2 * n);
            (
                offset(step),
                (channel(step) != center && channel(twice) == center).then(|| offset(twice)),
            )
        });
        (center, gradients, neighbors)
    });
    let mut rows = [0, 1, 2].map(|_| vec![[0; 4]; width - 4]);
    for row in 2..height - 2 {
        for col in 2..width - 2 {
            let index = row * width + col;
            let at = |offset| image.pixels[index.wrapping_add_signed(offset)];
            let pixel = at(0);
            let (center, terms, neighbors) = &phases[(row & 7) * 2 + (col & 1)];
            let mut gradients = [0; 8];
            for term in terms {
                let difference =
                    i32::from(at(term.first)[term.channel].abs_diff(at(term.second)[term.channel]))
                        << term.shift;
                let mut mask = term.mask;
                while mask != 0 {
                    gradients[mask.trailing_zeros() as usize] += difference;
                    mask &= mask - 1;
                }
            }
            let output = &mut rows[row % 3][col - 2];
            let maximum = gradients.into_iter().max().unwrap();
            if maximum == 0 {
                *output = pixel;
                continue;
            }
            let threshold = gradients.into_iter().min().unwrap() + (maximum >> 1);
            let mut sum = [0; 4];
            let mut count = 0;
            for ((step, twice), gradient) in neighbors.iter().zip(gradients) {
                if gradient <= threshold {
                    let mut base = at(*step).map(i32::from);
                    if let Some(twice) = twice {
                        base[*center] =
                            (i32::from(pixel[*center]) + i32::from(at(*twice)[*center])) >> 1;
                    }
                    for (total, value) in sum.iter_mut().zip(base) {
                        *total += value;
                    }
                    count += 1;
                }
            }
            for channel in 0..cfa.colors {
                let value = i32::from(pixel[*center]) + (sum[channel] - sum[*center]) / count;
                output[channel] = value.clamp(0, 65535) as u16;
            }
        }
        if row >= 4 {
            let start = (row - 2) * width + 2;
            image.pixels[start..start + width - 4].copy_from_slice(&rows[(row - 2) % 3]);
        }
    }
    for row in (height - 4).max(2)..height - 2 {
        let start = row * width + 2;
        image.pixels[start..start + width - 4].copy_from_slice(&rows[row % 3]);
    }
    Ok(())
}
