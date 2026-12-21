// SPDX-License-Identifier: BSD-3-Clause AND (LGPL-2.1-only OR CDDL-1.0)
// Derived from src/x3f/x3f_utils_patched.cpp and src/x3f/x3f_parse_process.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).
// Copyright (c) 2010, Roland Karlsson (roland@proxel.se). See LICENSE.X3F.

use super::{word, EncodedImage, X3fSizes};
use crate::Error::{self, InvalidX3f};

#[derive(Default)]
struct Node {
    branch: [Option<usize>; 2],
    value: i32,
}

#[derive(Default)]
struct Bits<'a> {
    data: &'a [u8],
    position: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Result<usize, Error> {
        let byte = *self.data.get(self.position / 8).ok_or(InvalidX3f)?;
        let bit = (byte >> (7 - self.position % 8)) & 1;
        self.position += 1;
        Ok(usize::from(bit))
    }
}

struct Huffman(Vec<Node>);

struct TrueBits<'a> {
    rest: &'a [u8],
    value: u64,
    available: u32,
}

impl TrueBits<'_> {
    #[inline]
    fn fill(&mut self, count: u32) -> Result<(), Error> {
        if self.available < count {
            if self.available <= 16 {
                if let Some((bytes, rest)) = self.rest.split_first_chunk::<2>() {
                    self.rest = rest;
                    self.value = (self.value << 16) | u64::from(u16::from_be_bytes(*bytes));
                    self.available += 16;
                }
            }
            while self.available < count {
                let (&byte, rest) = self.rest.split_first().ok_or(InvalidX3f)?;
                self.rest = rest;
                self.value = (self.value << 8) | u64::from(byte);
                self.available += 8;
            }
        }
        Ok(())
    }

    #[inline]
    fn peek(&self, count: u32) -> u32 {
        (self.value >> (self.available - count)) as u32 & ((1 << count) - 1)
    }

    #[inline]
    fn read(&mut self, count: u32) -> Result<u32, Error> {
        self.fill(count)?;
        let value = self.peek(count);
        self.available -= count;
        Ok(value)
    }
}

#[derive(Clone, Copy)]
struct TrueCode {
    length: u32,
    count: u32,
}

impl TrueCode {
    fn table(tree: &Huffman) -> [Self; 256] {
        std::array::from_fn(|prefix| {
            let mut node = &tree.0[0];
            let mut length = 0;
            while node.branch != [None; 2] {
                length += 1;
                let Some(next) = node.branch[(prefix >> (8 - length)) & 1] else {
                    return Self { length, count: 0 };
                };
                node = &tree.0[next];
            }
            Self {
                length,
                count: node.value as u32,
            }
        })
    }
}

impl Huffman {
    fn new() -> Self {
        Self(vec![Node::default()])
    }

    fn insert(&mut self, code: u32, length: u32, value: i32) {
        let mut index = 0;
        for shift in (0..length).rev() {
            let bit = ((code >> shift) & 1) as usize;
            index = if let Some(next) = self.0[index].branch[bit] {
                next
            } else {
                let next = self.0.len();
                self.0[index].branch[bit] = Some(next);
                self.0.push(Node::default());
                next
            };
        }
        self.0[index].value = value;
    }

    fn read(&self, bits: &mut Bits<'_>) -> Result<Option<i32>, Error> {
        let mut node = &self.0[0];
        while node.branch != [None; 2] {
            let Some(next) = node.branch[bits.bit()?] else {
                return Ok(None);
            };
            node = &self.0[next];
        }
        Ok(Some(node.value))
    }
}

fn short(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let value = bytes
        .get(offset..)
        .and_then(|bytes| bytes.first_chunk::<2>())
        .ok_or(InvalidX3f)?;
    Ok(u16::from_le_bytes(*value))
}

fn allocate(image: EncodedImage<'_>) -> Result<Vec<[u16; 3]>, Error> {
    let count = image.width.checked_mul(image.height).ok_or(InvalidX3f)?;
    if count > (1024 * 1024 * 1024) / 6 {
        return Err(InvalidX3f);
    }
    let mut result = Vec::new();
    result.try_reserve_exact(count).map_err(|_| InvalidX3f)?;
    result.resize(count, [0; 3]);
    Ok(result)
}

pub(super) fn legacy(image: EncodedImage<'_>) -> Result<Vec<[u16; 3]>, Error> {
    let (mapping, data) = image.data.split_at_checked(2048).ok_or(InvalidX3f)?;
    let mapping: Vec<_> = mapping
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    let mut output = allocate(image)?;
    if image.stride != 0 {
        for (y, out) in output.chunks_exact_mut(image.width).enumerate() {
            let mut acc = [0_u16; 3];
            let start = y.checked_mul(image.stride).ok_or(InvalidX3f)?;
            let row = data
                .get(start..)
                .and_then(|bytes| bytes.get(..image.width * 4))
                .ok_or(InvalidX3f)?;
            for (dst, &packed) in out.iter_mut().zip(row.as_chunks::<4>().0) {
                let packed = u32::from_le_bytes(packed);
                for channel in 0..3 {
                    let index = (packed >> (10 * channel)) & 0x3ff;
                    acc[channel] = acc[channel].wrapping_add(mapping[index as usize]);
                    dst[channel] = (acc[channel] as i16).max(0) as u16;
                }
            }
        }
        return Ok(output);
    }
    let (codes, tail) = data.split_at_checked(4096).ok_or(InvalidX3f)?;
    let (compressed, rows) = tail
        .split_at_checked(tail.len().checked_sub(image.height * 4).ok_or(InvalidX3f)?)
        .ok_or(InvalidX3f)?;
    let mut tree = Huffman::new();
    for (&packed, &value) in codes.as_chunks::<4>().0.iter().zip(&mapping) {
        let packed = u32::from_le_bytes(packed);
        if packed != 0 {
            tree.insert(packed & 0x07ff_ffff, packed >> 27, i32::from(value));
        }
    }

    let mut decode = |offset: i16| -> Result<i16, Error> {
        let mut minimum = 0;
        for (out, &start) in output
            .chunks_exact_mut(image.width)
            .zip(rows.as_chunks::<4>().0)
        {
            let mut bits = Bits {
                data: compressed
                    .get(u32::from_le_bytes(start) as usize..)
                    .ok_or(InvalidX3f)?,
                position: 0,
            };
            let mut acc = [offset; 3];
            for dst in out {
                for channel in 0..3 {
                    let delta = tree.read(&mut bits)?.ok_or(InvalidX3f)?;
                    acc[channel] = acc[channel].wrapping_add(delta as i16);
                    minimum = minimum.min(acc[channel]);
                    dst[channel] = acc[channel].max(0) as u16;
                }
            }
        }
        Ok(minimum)
    };
    let minimum = decode(0)?;
    if minimum < 0 {
        decode(minimum.wrapping_neg())?;
    }
    Ok(output)
}

pub(super) fn true_image(
    image: EncodedImage<'_>,
    geometry: X3fSizes,
    black: u32,
) -> Result<Vec<[u16; 3]>, Error> {
    let quattro = matches!(image.format, 0x10023 | 0x10025 | 0x10027 | 0x10029);
    let mut planes = [(image.width, image.height); 3];
    let mut input = image.data;
    if quattro {
        for (i, plane) in planes.iter_mut().enumerate() {
            *plane = (
                usize::from(short(input, i * 4)?),
                usize::from(short(input, i * 4 + 2)?),
            );
        }
        input = &input[12..];
    }
    let split = quattro && planes[0].1 == image.height / 2;
    if !split && planes[0].1 != image.height {
        return Err(InvalidX3f);
    }
    let seeds = [short(input, 0)?, short(input, 2)?, short(input, 4)?];
    input = input.get(8..).ok_or(InvalidX3f)?;
    let mut tree = Huffman::new();
    let mut value = 0;
    loop {
        let (&[length, code], rest) = input.split_first_chunk::<2>().ok_or(InvalidX3f)?;
        input = rest;
        match length {
            0 => break,
            1..=8 if value < 32 => {
                tree.insert(u32::from(code >> (8 - length)), u32::from(length), value)
            }
            _ => return Err(InvalidX3f),
        }
        value += 1;
    }
    if quattro {
        input = input.get(4..).ok_or(InvalidX3f)?;
    }
    let sizes = [
        word(input, 0)? as usize,
        word(input, 4)? as usize,
        word(input, 8)? as usize,
    ];
    input = &input[12..];
    let lookup = TrueCode::table(&tree);
    let mut result = allocate(image)?;
    let mut offset = 0;
    for (channel, (columns, rows)) in planes.into_iter().enumerate() {
        let subsampled = split && channel < 2;
        let area = if subsampled {
            planes[0]
        } else if split {
            planes[2]
        } else {
            (image.width, image.height)
        };
        if rows != area.1 || columns < area.0 || columns > 64000 {
            return Err(InvalidX3f);
        }
        let data = input
            .get(offset..)
            .and_then(|tail| tail.get(..sizes[channel]))
            .ok_or(InvalidX3f)?;
        let mut bits = TrueBits {
            rest: data,
            value: 0,
            available: 0,
        };
        let step = if subsampled { 2 } else { 1 };
        decode_plane(
            &mut bits,
            &lookup,
            (columns, rows),
            seeds[channel],
            |x, y, value| {
                if x < area.0 && x * step < image.width && y * step < image.height {
                    result[y * step * image.width + x * step][channel] = value;
                }
            },
        )?;
        offset += sizes[channel].next_multiple_of(16);
    }

    if quattro {
        match (image.width, image.height) {
            (5888, 3672) => interpolate_dp_af(&mut result, geometry, black, 32, 8, 2),
            (2944, 1836) => interpolate_dp_af(&mut result, geometry, black, 16, 4, 1),
            (5888, 3776) => {
                interpolate_sd_af(&mut result, geometry, [216, 464, 5887, 3312], [16, 32], 2)
            }
            (6656, 4480) => {
                interpolate_sd_af(&mut result, geometry, [232, 592, 6655, 3920], [16, 32], 2)
            }
            (3328, 2240) => {
                interpolate_sd_af(&mut result, geometry, [116, 296, 3327, 2200], [8, 16], 1)
            }
            (5504, 3680) => {
                interpolate_sd_af(&mut result, geometry, [8, 192, 5503, 3185], [16, 32], 2)
            }
            (2752, 1840) => {
                interpolate_sd_af(&mut result, geometry, [4, 96, 2751, 1800], [8, 16], 1)
            }
            (2944, 1888) => {
                interpolate_sd_af(&mut result, geometry, [108, 232, 2943, 1656], [8, 16], 1)
            }
            _ => {}
        }
    }
    if split {
        // Preserve the row start and loop bounds from x3f_dpq_interpolate_rg.
        for y in 2..(image.height / 2).saturating_sub(2) {
            for x in 0..(image.width / 2).saturating_sub(4) {
                let index = y * 2 * image.width + x * 2;
                let [r, g, _] = result[index];
                for target in [index + 1, index + image.width, index + image.width + 1] {
                    result[target][..2].copy_from_slice(&[r, g]);
                }
            }
        }
    }
    Ok(result)
}

fn interpolate_dp_af(
    pixels: &mut [[u16; 3]],
    sizes: X3fSizes,
    black: u32,
    xstep: usize,
    ystep: usize,
    scale: usize,
) {
    let stride = sizes.raw_width;
    let black = black as u16;
    for y in (0..(sizes.top + sizes.height).min(sizes.raw_height - scale)).step_by(ystep) {
        if y < sizes.top.max(scale) {
            continue;
        }
        for x in (0..(sizes.left + sizes.width).min(stride - scale)).step_by(xstep) {
            if x < sizes.left.max(scale) {
                continue;
            }
            let index = y * stride + x;
            let center = pixels[index];
            let near = [
                index - scale * stride,
                index + scale * stride,
                index - scale,
                index + scale,
            ]
            .map(|i| pixels[i])
            .into_iter()
            .min_by_key(|pixel| pixel[2].abs_diff(center[2]))
            .unwrap();
            for channel in 0..2 {
                let local = u32::from(center[channel].saturating_sub(black));
                let value = if center[2] < black + 16 || near[2] < black + 16 {
                    f64::from(4 * local + u32::from(black))
                } else {
                    let multiplier = f32::from(near[2] - black) / f32::from(center[2] - black);
                    let neighbor = f32::from(near[channel].saturating_sub(black));
                    let scaled_neighbor = neighbor * multiplier + f32::from(black);
                    (f64::from(scaled_neighbor) + (f64::from(local) * 3.75 + f64::from(black)))
                        / 2.0
                };
                pixels[index][channel] = value.min(16383.0) as u16;
            }
        }
    }
}

fn interpolate_sd_af(
    pixels: &mut [[u16; 3]],
    sizes: X3fSizes,
    [left, top, right, bottom]: [usize; 4],
    [xstep, ystep]: [usize; 2],
    scale: usize,
) {
    let stride = sizes.raw_width;
    let end_y = (bottom + 1)
        .min(sizes.top + sizes.height)
        .min(sizes.raw_height - scale);
    let end_x = right.min(sizes.left + sizes.width).min(stride - scale);
    for y in (top..end_y).step_by(ystep) {
        for x in (left..end_x).step_by(xstep) {
            let index = y * stride + x;
            let above = index - scale * stride;
            let below = index + scale * stride;
            let neighbors = [
                above - scale,
                above,
                above + scale,
                below - scale,
                below,
                below + scale,
                index - scale,
                index + scale,
            ];
            for channel in 0..2 {
                let sum: u32 = neighbors
                    .iter()
                    .map(|&i| u32::from(pixels[i][channel]))
                    .sum();
                pixels[index][channel] = (sum / 8) as u16;
            }
            if scale == 2 {
                for (center, source) in [(index, index - stride), (index + stride, below)] {
                    let sum: u32 = [
                        source - scale,
                        source,
                        source + scale,
                        center - scale,
                        center + scale,
                    ]
                    .iter()
                    .map(|&i| u32::from(pixels[i][2]))
                    .sum();
                    pixels[center + 1][2] = (sum / 5) as u16;
                }
            }
        }
    }
}

fn decode_plane(
    bits: &mut TrueBits<'_>,
    lookup: &[TrueCode; 256],
    (columns, rows): (usize, usize),
    seed: u16,
    mut store: impl FnMut(usize, usize, u16),
) -> Result<(), Error> {
    let mut starts = [[i32::from(seed); 2]; 2];
    for y in 0..rows {
        let initial = &mut starts[y & 1];
        let mut predictors = *initial;
        for x in 0..columns {
            // Zero-pad the lookup alone near EOF. The consumption check still
            // requires every bit belonging to the selected code.
            let _ = bits.fill(8);
            let prefix = if bits.available >= 8 {
                bits.peek(8)
            } else {
                bits.peek(bits.available) << (8 - bits.available)
            };
            let TrueCode { length, count } = lookup[prefix as usize];
            bits.available = bits.available.checked_sub(length).ok_or(InvalidX3f)?;
            let mut value = 0;
            if count != 0 {
                value = bits.read(count)? as i32;
                let mask = ((1u32 << count) - 1) as i32;
                value -= ((value >> (count - 1)) - 1) & mask;
            }
            let predictor = &mut predictors[x & 1];
            *predictor = predictor.wrapping_add(value);
            if x < 2 {
                initial[x] = *predictor;
            }
            store(x, y, *predictor as u16);
        }
    }
    Ok(())
}
