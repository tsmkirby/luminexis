// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/misc_parsers.cpp and src/decoders/smal.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

#[derive(Clone, Copy)]
pub(super) enum Smal {
    V6 { offset: usize },
    V9 { base: u32 },
}

impl Smal {
    pub(super) fn identify(data: &[u8]) -> Option<(Self, usize, usize)> {
        if !(64..25_000_000).contains(&data.len()) || matches!(data.get(..2), Some(b"II" | b"MM")) {
            return None;
        }
        let order = Order::Little;
        let (version, size_at, geometry_at) = match data[2] {
            6 => (
                Self::V6 {
                    offset: usize::from(order.u16(&data[16..])),
                },
                8,
                12,
            ),
            9 => (
                Self::V9 {
                    base: order.u32(&data[7..]),
                },
                3,
                11,
            ),
            _ => return None,
        };
        if order.u32(&data[size_at..]) as usize != data.len() {
            return None;
        }
        let height = usize::from(order.u16(&data[geometry_at..]));
        let width = usize::from(order.u16(&data[geometry_at + 2..]));
        Some((version, width, height))
    }

    pub(super) fn decoder_name(self) -> &'static str {
        match self {
            Self::V6 { .. } => "smal_v6_load_raw()",
            Self::V9 { .. } => "smal_v9_load_raw()",
        }
    }

    pub(super) fn unpack(
        self,
        data: &[u8],
        width: usize,
        height: usize,
    ) -> Result<Vec<u16>, Error> {
        let mut pixels = vec![0; width * height];
        match self {
            Self::V6 { offset } => {
                let count = pixels.len();
                decode_segment(
                    data,
                    &mut pixels,
                    width,
                    0,
                    (0, offset),
                    (count, i32::MAX as usize),
                )?;
            }
            Self::V9 { base } => {
                let header = data.first_chunk::<92>().ok_or(InvalidRawImage)?;
                let order = Order::Little;
                let at = order.u32(&header[67..]) as usize;
                let count = usize::from(header[71]);
                let flags = header[78];
                let table = data
                    .get(at..)
                    .and_then(|x| x.get(..count * 8))
                    .ok_or(InvalidRawImage)?;
                let segments: Vec<_> = table
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|entry| {
                        (
                            order.u32(entry) as usize,
                            base.wrapping_add(order.u32(&entry[4..])) as usize,
                        )
                    })
                    .chain(std::iter::once((
                        pixels.len(),
                        base.wrapping_add(order.u32(&header[88..])) as usize,
                    )))
                    .collect();
                for pair in segments.windows(2) {
                    decode_segment(data, &mut pixels, width, flags, pair[0], pair[1])?;
                }
                if flags != 0 {
                    fill_holes(&mut pixels, width, height, flags);
                }
            }
        }
        Ok(pixels)
    }
}

struct Bits<'a> {
    data: &'a [u8],
    position: usize,
    buffer: u32,
    available: i32,
}

impl Bits<'_> {
    fn read(&mut self, count: i32) -> Result<u16, Error> {
        if count < 0 {
            self.buffer = 0;
            self.available = 0;
        }
        if count <= 0 {
            return Ok(0);
        }
        while self.available < count {
            let byte = *self.data.get(self.position).ok_or(InvalidRawImage)?;
            self.buffer = self.buffer << 8 | u32::from(byte);
            self.position += 1;
            self.available += 8;
        }
        self.available -= count;
        Ok(((self.buffer >> self.available) & ((1 << count) - 1)) as u16)
    }
}

fn hole(flags: u8, row: usize, height: usize) -> bool {
    flags >> (row.wrapping_sub(height) & 7) & 1 != 0
}

fn decode_segment(
    data: &[u8],
    pixels: &mut [u16],
    width: usize,
    flags: u8,
    start: (usize, usize),
    end: (usize, usize),
) -> Result<(), Error> {
    let height = pixels.len() / width;
    let mut bits = Bits {
        data,
        position: start.1 + 1,
        buffer: 0,
        available: 0,
    };
    let mut hist = [
        [7, 7, 0, 0, 63, 55, 47, 39, 31, 23, 15, 7, 0],
        [7, 7, 0, 0, 63, 55, 47, 39, 31, 23, 15, 7, 0],
        [3, 3, 0, 0, 63, 47, 31, 15, 0, 0, 0, 0, 0],
    ];
    let (mut high, mut carry, mut nbits) = (255, 0, 8);
    let (mut code, mut range) = (0u16, 0u16);
    let mut predictors = [0u8; 2];
    let mut pixel = start.0;
    while pixel < end.0.min(pixels.len()) {
        let mut symbols = [0; 3];
        for (hist, symbol) in hist.iter_mut().zip(&mut symbols) {
            let suffix = bits.read(nbits)?;
            code = (u32::from(code) << nbits | u32::from(suffix)) as u16;
            if carry < 0 {
                nbits += carry + 1;
                carry = (nbits - 1).min(0);
            }
            nbits -= 1;
            while nbits >= 0 && (code >> nbits) & 0xff != 0xff {
                nbits -= 1;
            }
            if nbits > 0 {
                let bit = 1 << (nbits - 1);
                code = ((code & (bit - 1)) << 1)
                    | (code.wrapping_add((code & bit) << 1) & (u16::MAX << nbits));
            }
            if nbits >= 0 {
                code = code.wrapping_add(bits.read(1)?);
                carry = nbits - 8;
            }
            let quantum = high >> 4;
            let distance = code.wrapping_sub(range).wrapping_add(1);
            let count = (i32::from(distance) * 4 - 1) / quantum;
            let bin = (0..=hist[0] as usize)
                .find(|&bin| hist[bin + 5] <= count)
                .ok_or(InvalidRawImage)?;
            let low = (hist[bin + 5] * quantum) >> 2;
            if bin != 0 {
                high = (hist[bin + 4] * quantum) >> 2;
            }
            high -= low;
            if high <= 0 {
                return Err(InvalidRawImage);
            }
            nbits = 0;
            while high << nbits < 128 {
                nbits += 1;
            }
            range = range.wrapping_add(low as u16) << nbits;
            high <<= nbits;

            let previous = hist[1] as usize;
            let mut next = previous;
            hist[2] += 1;
            if hist[2] > hist[3] {
                next = (next + 1) & hist[0] as usize;
                hist[3] = (hist[next + 4] - hist[next + 5]) >> 2;
                hist[2] = 1;
            }
            if hist[previous + 4] - hist[previous + 5] > 1 {
                if bin < previous {
                    for value in &mut hist[bin + 5..previous + 5] {
                        *value -= 1;
                    }
                } else if next <= bin {
                    for value in &mut hist[previous + 5..bin + 5] {
                        *value += 1;
                    }
                }
            }
            hist[1] = next as i32;
            *symbol = bin as u8;
        }
        let mut diff = symbols[2] << 5 | symbols[1] << 2 | (symbols[0] & 3);
        if symbols[0] & 4 != 0 {
            diff = if diff == 0 { 0x80 } else { diff.wrapping_neg() };
        }
        if bits.position + 12 >= end.1 {
            diff = 0;
        }
        let predictor = &mut predictors[pixel & 1];
        *predictor = predictor.wrapping_add(diff);
        pixels[pixel] = u16::from(*predictor);
        pixel += if pixel & 1 == 0 && hole(flags, pixel / width, height) {
            3
        } else {
            1
        };
    }
    Ok(())
}

fn median4(mut values: [u16; 4]) -> u16 {
    values.sort_unstable();
    (values[1] + values[2]) / 2
}

fn fill_holes(pixels: &mut [u16], width: usize, height: usize, flags: u8) {
    for row in 2..height - 2 {
        if !hole(flags, row, height) {
            continue;
        }
        let start = row * width;
        for col in (1..width - 1).step_by(4) {
            let at = start + col;
            pixels[at] = median4([
                pixels[at - width - 1],
                pixels[at - width + 1],
                pixels[at + width - 1],
                pixels[at + width + 1],
            ]);
        }
        for col in (2..width - 2).step_by(4) {
            let at = start + col;
            let left = pixels[at - 2];
            let right = pixels[at + 2];
            pixels[at] = if hole(flags, row - 2, height) || hole(flags, row + 2, height) {
                (left + right) / 2
            } else {
                median4([left, right, pixels[at - 2 * width], pixels[at + 2 * width]])
            };
        }
    }
}
