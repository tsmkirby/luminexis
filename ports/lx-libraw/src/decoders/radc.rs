// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/kodak_decoders.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::dng::lossless_jpeg::Bits;
use crate::Error::{self, InvalidRawImage};

const CODES: &[(u8, i8)] = &[
    (1, 1),
    (2, 3),
    (3, 4),
    (4, 2),
    (5, 7),
    (6, 5),
    (7, 6),
    (7, 8),
    (1, 0),
    (2, 1),
    (3, 3),
    (4, 4),
    (5, 2),
    (6, 7),
    (7, 6),
    (8, 5),
    (8, 8),
    (2, 1),
    (2, 3),
    (3, 0),
    (3, 2),
    (3, 4),
    (4, 6),
    (5, 5),
    (6, 7),
    (6, 8),
    (2, 0),
    (2, 1),
    (2, 3),
    (3, 2),
    (4, 4),
    (5, 6),
    (6, 7),
    (7, 5),
    (7, 8),
    (2, 1),
    (2, 4),
    (3, 0),
    (3, 2),
    (3, 3),
    (4, 7),
    (5, 5),
    (6, 6),
    (6, 8),
    (2, 3),
    (3, 1),
    (3, 2),
    (3, 4),
    (3, 5),
    (3, 6),
    (4, 7),
    (5, 0),
    (5, 8),
    (2, 3),
    (2, 6),
    (3, 0),
    (3, 1),
    (4, 4),
    (4, 5),
    (4, 7),
    (5, 2),
    (5, 8),
    (2, 4),
    (2, 7),
    (3, 3),
    (3, 6),
    (4, 1),
    (4, 2),
    (4, 5),
    (5, 0),
    (5, 8),
    (2, 6),
    (3, 1),
    (3, 3),
    (3, 5),
    (3, 7),
    (3, 8),
    (4, 0),
    (5, 2),
    (5, 4),
    (2, 0),
    (2, 1),
    (3, 2),
    (3, 3),
    (4, 4),
    (4, 5),
    (5, 6),
    (5, 7),
    (4, 8),
    (1, 0),
    (2, 2),
    (2, -2),
    (1, -3),
    (1, 3),
    (2, -17),
    (2, -5),
    (2, 5),
    (2, 17),
    (2, -7),
    (2, 2),
    (2, 9),
    (2, 18),
    (2, -18),
    (2, -9),
    (2, -2),
    (2, 7),
    (2, -28),
    (2, 28),
    (3, -49),
    (3, -9),
    (3, 9),
    (4, 49),
    (5, -79),
    (5, 79),
    (2, -1),
    (2, 13),
    (2, 26),
    (3, 39),
    (4, -16),
    (5, 55),
    (6, -37),
    (6, 76),
    (2, -26),
    (2, -13),
    (2, 1),
    (3, -39),
    (4, 16),
    (5, -55),
    (6, -76),
    (6, 37),
];

type History = [[i16; 386]; 3];

fn predict(history: &History, channel: usize, y: usize, x: usize) -> i32 {
    let above = i32::from(history[y - 1][x]);
    let right = i32::from(history[y][x + 1]);
    if channel == 0 {
        (i32::from(history[y - 1][x + 1]) + 2 * above + right) / 4
    } else {
        (above + right) / 2
    }
}

fn token(bits: &mut Bits<'_>, codes: &[(u8, i8)], tree: usize) -> Result<i32, Error> {
    let (length, value) = codes[tree * 256 + bits.peek_padded(8) as usize];
    bits.read(u32::from(length))?;
    Ok(i32::from(value))
}

fn decode_rows(
    bits: &mut Bits<'_>,
    codes: &[(u8, i8)],
    history: &mut History,
    channel: usize,
    half_width: usize,
    multiplier: i32,
    literal_shift: u32,
) -> Result<(), Error> {
    history[1][half_width] = (multiplier << 7) as i16;
    history[2][half_width] = (multiplier << 7) as i16;
    let mut column = half_width;
    let mut tree = 1;
    while column > 0 {
        tree = token(bits, codes, tree)? as usize;
        if tree != 0 {
            column -= 2;
            for y in 1..=2 {
                for x in (column..column + 2).rev() {
                    let sample = if tree == 8 {
                        let code = bits.read(8 - literal_shift)? << literal_shift;
                        (code | 1 << (literal_shift - 1)) as i32 * multiplier
                    } else {
                        token(bits, codes, tree + 10)? * 16 + predict(history, channel, y, x)
                    };
                    history[y][x] = sample as i16;
                }
            }
        } else {
            loop {
                let repetitions = if column > 2 {
                    token(bits, codes, 9)? + 1
                } else {
                    1
                };
                for repetition in 0..repetitions.min(8) {
                    if column == 0 {
                        break;
                    }
                    column -= 2;
                    for y in 1..=2 {
                        for x in (column..column + 2).rev() {
                            history[y][x] = predict(history, channel, y, x) as i16;
                        }
                    }
                    if repetition & 1 != 0 {
                        let step = (token(bits, codes, 10)? * 16) as i16;
                        for row in &mut history[1..] {
                            for value in &mut row[column..column + 2] {
                                *value = value.wrapping_add(step);
                            }
                        }
                    }
                }
                if repetitions != 9 {
                    break;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn unpack(
    data: &[u8],
    width: usize,
    height: usize,
    six_bits: bool,
) -> Result<Vec<u16>, Error> {
    if width == 0
        || height == 0
        || width > 768
        || height > 512
        || !width.is_multiple_of(4)
        || !height.is_multiple_of(4)
    {
        return Err(InvalidRawImage);
    }
    let mut pixels = vec![0u16; width * height];
    let mut history = [[[2048i16; 386]; 3]; 3];
    let mut last = [16; 3];
    let mut bits = Bits::new_unstuffed(data);
    let codes: Vec<_> = CODES
        .iter()
        .flat_map(|&(len, value)| std::iter::repeat_n((len, value), 256 >> len))
        .collect();
    let points = [
        (0, 0),
        (1280, 1344),
        (2320, 3616),
        (3328, 8000),
        (4095, 16383),
        (65535, 16383),
    ];
    let mut curve = vec![0u16; 65536];
    for pair in points.windows(2) {
        let [(start, base), (end, limit)] = [pair[0], pair[1]];
        // The shipped loop hoists a float reciprocal and adds base + 0.5 once.
        let slope = (1.0f32 / (end - start) as f32) * (limit - base) as f32;
        let intercept = base as f32 + 0.5;
        for (offset, sample) in curve[start..=end].iter_mut().enumerate() {
            *sample = (offset as f32 * slope + intercept) as u16;
        }
    }
    for rows in pixels.chunks_exact_mut(4 * width) {
        let multipliers = [
            bits.read(6)? as i32,
            bits.read(6)? as i32,
            bits.read(6)? as i32,
        ];
        if multipliers.contains(&0) {
            return Err(InvalidRawImage);
        }
        for (channel, (history, multiplier)) in history.iter_mut().zip(multipliers).enumerate() {
            let scale = ((0x1000000 / last[channel] + 0x7ff) >> 12) * multiplier;
            let shift = if scale > 65564 { 10 } else { 12 };
            let rounding = (1 << (shift - 1)) - 1;
            let scale = i64::from(scale << (12 - shift));
            for sample in history.iter_mut().flatten() {
                *sample =
                    (((i64::from(*sample) * scale + rounding).min(0x7fff_ffff)) >> shift) as i16;
            }
            last[channel] = multiplier;
            let green = channel == 0;
            for pass in 0..(1 + usize::from(green)) {
                decode_rows(
                    &mut bits,
                    &codes,
                    history,
                    channel,
                    width / 2,
                    multiplier,
                    if six_bits { 2 } else { 3 },
                )?;
                for (y, line) in history[1..].iter().enumerate() {
                    let (row, phase) = if green {
                        (pass * 2 + y, y)
                    } else {
                        (y * 2 + channel - 1, 2 - channel)
                    };
                    for (x, &sample) in line[..width / 2].iter().enumerate() {
                        rows[row * width + x * 2 + phase] =
                            ((i32::from(sample) * 16 / multiplier).max(0)) as u16;
                    }
                }
                let start = usize::from(green);
                let previous = history[2];
                history[0][start..].copy_from_slice(&previous[..386 - start]);
            }
        }
        for (y, row) in rows.chunks_exact_mut(width).enumerate() {
            for x in ((y + 1) & 1..width).step_by(2) {
                let left = if x == 0 { 1 } else { x - 1 };
                let right = if x + 1 == width { x - 1 } else { x + 1 };
                row[x] = ((i32::from(row[x]) - 2048) * 2
                    + (i32::from(row[left]) + i32::from(row[right])) / 2)
                    .max(0) as u16;
            }
        }
    }
    for sample in &mut pixels {
        *sample = curve[usize::from(*sample)];
    }
    Ok(pixels)
}
