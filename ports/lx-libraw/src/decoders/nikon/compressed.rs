// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

const TREES: [[u8; 32]; 6] = [
    [
        0, 1, 5, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0, 5, 4, 3, 6, 2, 7, 1, 0, 8, 9, 11, 10, 12,
        0, 0, 0,
    ],
    [
        0, 1, 5, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0, 0x39, 0x5a, 0x38, 0x27, 0x16, 5, 4, 3, 2,
        1, 0, 11, 12, 12, 0, 0,
    ],
    [
        0, 1, 4, 2, 3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 4, 6, 3, 7, 2, 8, 1, 9, 0, 10, 11, 12,
        0, 0, 0,
    ],
    [
        0, 1, 4, 3, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0, 5, 6, 4, 7, 8, 3, 9, 2, 1, 0, 10, 11, 12,
        13, 14, 0,
    ],
    [
        0, 1, 5, 1, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 8, 0x5c, 0x4b, 0x3a, 0x29, 7, 6, 5, 4, 3,
        2, 1, 0, 13, 14, 0,
    ],
    [
        0, 1, 4, 2, 2, 3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 7, 6, 8, 5, 9, 4, 10, 3, 11, 12, 2, 0, 1,
        13, 14, 0,
    ],
];

struct Huffman {
    width: u32,
    table: Vec<[u8; 2]>,
}

impl Huffman {
    fn new(tree: &[u8; 32]) -> Self {
        let (counts, symbols) = tree.split_at(16);
        let width = counts.iter().rposition(|&count| count != 0).unwrap() + 1;
        let mut table = vec![[0; 2]; 1 << width];
        let mut code = 0;
        let mut symbols = symbols.iter();
        for (index, &count) in counts[..width].iter().enumerate() {
            let length = index + 1;
            let span = 1 << (width - length);
            for _ in 0..count {
                table[code..code + span].fill([length as u8, *symbols.next().unwrap()]);
                code += span;
            }
        }
        Self {
            width: width as u32,
            table,
        }
    }

    #[inline]
    fn difference(&self, bits: &mut Bits<'_>) -> Result<i32, Error> {
        bits.fill(self.width);
        let [consumed, symbol] = self.table[bits.peek_padded(self.width)];
        if consumed == 0 || u32::from(consumed) > bits.available {
            return Err(InvalidRawImage);
        }
        bits.available -= u32::from(consumed);
        let length = u32::from(symbol & 15);
        let shift = u32::from(symbol >> 4);
        let residual = bits.read(length - shift)?;
        let mut difference = (((residual << 1) + 1) << shift) >> 1;
        if length != 0 && difference & (1 << (length - 1)) == 0 {
            difference -= (1 << length) - i32::from(shift == 0);
        }
        Ok(difference)
    }
}

struct Bits<'a> {
    data: &'a [u8],
    buffer: u64,
    available: u32,
}

impl Bits<'_> {
    #[inline]
    fn fill(&mut self, width: u32) {
        if self.available >= width {
            return;
        }
        if let Some((word, remaining)) = self.data.split_first_chunk::<4>() {
            self.buffer = (self.buffer << 32) | u64::from(u32::from_be_bytes(*word));
            self.available += 32;
            self.data = remaining;
            return;
        }
        while self.available < width {
            let Some((&byte, remaining)) = self.data.split_first() else {
                break;
            };
            self.buffer = (self.buffer << 8) | u64::from(byte);
            self.available += 8;
            self.data = remaining;
        }
    }

    #[inline]
    fn peek_padded(&self, width: u32) -> usize {
        // getbithuff zero-extends the final lookup without consuming extra bits.
        if self.available == 0 {
            return 0;
        }
        let aligned = self.buffer << (64 - self.available);
        (aligned >> (64 - width)) as usize
    }

    #[inline]
    fn read(&mut self, width: u32) -> Result<i32, Error> {
        if width == 0 {
            return Ok(0);
        }
        self.fill(width);
        if width > self.available {
            return Err(InvalidRawImage);
        }
        let value = self.peek_padded(width) as i32;
        self.available -= width;
        Ok(value)
    }
}

pub(super) struct Parameters {
    predictors: [[u16; 2]; 2],
    tree: usize,
    split: usize,
    maximum: usize,
    curve: Vec<u16>,
}

impl Parameters {
    pub(super) fn read(metadata: &[u8], order: Order, precision: usize) -> Result<Self, Error> {
        let &[major, minor] = metadata.first_chunk::<2>().ok_or(InvalidRawImage)?;
        let mut offset = if major == 0x49 || minor == 0x58 {
            2112
        } else {
            2
        };
        let word_at = |pos| {
            metadata
                .get(pos..pos + 2)
                .map(|bytes| order.u16(bytes))
                .ok_or(InvalidRawImage)
        };
        let mut word = || {
            let value = word_at(offset)?;
            offset += 2;
            Ok(value)
        };
        let predictors = [[word()?, word()?], [word()?, word()?]];
        let count = usize::from(word()?);
        let full_range = 1 << precision;
        let mut maximum = full_range;
        let mut step = if count > 1 {
            full_range / (count - 1)
        } else {
            full_range
        };
        let has_split = major == 0x44 && matches!(minor, 0x20 | 0x40);
        let split = if has_split {
            usize::from(word_at(562)?)
        } else {
            0
        };
        if has_split && minor == 0x40 {
            maximum /= 4;
        }
        let mut curve: Vec<_> = (0..=u16::MAX).collect();
        if major == 0x44 && (minor == 0x20 || (minor == 0x40 && step > 3)) && step > 0 {
            if minor == 0x40 {
                step /= 4;
            }
            for index in 0..count {
                curve[index * step] = word()?;
            }
            for index in 0..maximum {
                let remainder = index % step;
                let lower = index - remainder;
                curve[index] = ((usize::from(curve[lower]) * (step - remainder)
                    + usize::from(curve[lower + step]) * remainder)
                    / step) as u16;
            }
        } else if major != 0x46 && count <= 0x4001 {
            for point in &mut curve[..count] {
                *point = word()?;
            }
        }
        while maximum > 2 && curve[maximum - 2] == curve[maximum - 1] {
            maximum -= 1;
        }
        let tree = usize::from(major == 0x46) * 2 + usize::from(precision == 14) * 3;
        Ok(Self {
            predictors,
            tree,
            split,
            maximum,
            curve,
        })
    }

    pub(super) fn decode(
        &self,
        data: &[u8],
        width: usize,
        height: usize,
        decoded_rows: usize,
    ) -> Result<Vec<u16>, Error> {
        let mut bits = Bits {
            data,
            buffer: 0,
            available: 0,
        };
        let mut table = Huffman::new(&TREES[self.tree]);
        let mut vertical = self.predictors;
        let mut minimum = 0;
        let mut maximum = self.maximum;
        let mut pixels = vec![0; width * height];
        for (row, output) in pixels
            .chunks_exact_mut(width)
            .take(decoded_rows)
            .enumerate()
        {
            if self.split != 0 && row == self.split {
                table = Huffman::new(&TREES[self.tree + 1]);
                minimum = 16;
                maximum += 32;
            }
            let horizontal = &mut vertical[row & 1];
            for (col, value) in output.iter_mut().take(2).enumerate() {
                let prediction = horizontal[col].wrapping_add(table.difference(&mut bits)? as u16);
                horizontal[col] = prediction;
                *value = self.sample(prediction, minimum, maximum)?;
            }
            let mut horizontal = *horizontal;
            for (col, value) in output.iter_mut().enumerate().skip(2) {
                let prediction =
                    horizontal[col & 1].wrapping_add(table.difference(&mut bits)? as u16);
                horizontal[col & 1] = prediction;
                *value = self.sample(prediction, minimum, maximum)?;
            }
        }
        Ok(pixels)
    }

    #[inline]
    fn sample(&self, predictor: u16, minimum: u16, maximum: usize) -> Result<u16, Error> {
        if usize::from(predictor.wrapping_add(minimum)) >= maximum {
            return Err(InvalidRawImage);
        }
        Ok(self.curve[(predictor as i16).clamp(0, 0x3fff) as usize])
    }
}
