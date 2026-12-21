// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::Error;
use Error::InvalidCrxMedia;

#[derive(Debug)]
pub struct QuantizationStep {
    pub width: usize,
    pub height: usize,
    pub values: Vec<u32>,
}

pub(in crate::decoders::cr3) struct Bits<'a> {
    bytes: &'a [u8],
    pending: u64,
    count: u32,
}

impl Bits<'_> {
    fn fill(&mut self) -> Result<(), Error> {
        if let Some((word, rest)) = self.bytes.split_first_chunk::<4>() {
            self.pending = (self.pending << 32) | u64::from(u32::from_be_bytes(*word));
            self.bytes = rest;
            self.count += 32;
        } else {
            for &byte in self.bytes {
                self.pending = (self.pending << 8) | u64::from(byte);
                self.count += 8;
            }
            self.bytes = &[];
        }
        (self.count != 0).then_some(()).ok_or(InvalidCrxMedia)
    }

    #[inline]
    pub(in crate::decoders::cr3) fn read(&mut self, bits: u32) -> Result<u32, Error> {
        if self.count < bits {
            self.fill()?;
        }
        if self.count < bits {
            return Err(InvalidCrxMedia);
        }
        self.count -= bits;
        Ok((self.pending >> self.count) as u32 & ((1 << bits) - 1))
    }

    #[inline]
    fn unary(&mut self, escape: u32) -> Result<u32, Error> {
        let mut zeros = 0;
        loop {
            if self.count == 0 {
                self.fill()?;
            }
            let current = self.pending << (64 - self.count);
            let leading = current.leading_zeros();
            if leading < self.count {
                self.count -= leading + 1;
                return Ok(zeros + leading);
            }
            zeros = (zeros + self.count).min(escape);
            self.count = 0;
        }
    }

    #[inline]
    pub(in crate::decoders::cr3) fn rice(
        &mut self,
        k: u32,
        escape: u32,
        literal: u32,
    ) -> Result<u32, Error> {
        let unary = self.unary(escape)?;
        if unary >= escape {
            self.read(literal)
        } else if k == 0 {
            Ok(unary)
        } else {
            Ok((unary << k) | self.read(k)?)
        }
    }
}

impl<'a> Bits<'a> {
    pub(in crate::decoders::cr3) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pending: 0,
            count: 0,
        }
    }
}

#[inline]
pub(in crate::decoders::cr3) fn predict_k(k: u32, code: u32) -> u32 {
    let quotient = code >> k;
    k - u32::from(code < ((1 << k) >> 1)) + u32::from(quotient > 2) + u32::from(quotient > 5)
}

#[inline]
pub(in crate::decoders::cr3) fn prediction(
    left: i32,
    top: i32,
    horizontal: i32,
    vertical: i32,
) -> i32 {
    let sum = left.wrapping_add(horizontal);
    let index = (usize::from((vertical < 0) ^ (horizontal < 0)) << 1)
        | usize::from((left < top) ^ (horizontal < 0));
    [sum, sum, left, top][index]
}

fn decode_qp(bytes: &[u8], width: usize, height: usize) -> Result<Vec<i32>, Error> {
    let mut stream = Bits::new(bytes);
    let mut k = 0;
    let mut table = Vec::new();
    let mut previous = vec![0i32; width + 2];
    let mut line = vec![0i32; width + 2];
    for y in 0..height {
        line[0] = previous[1];
        let mut horizontal = previous[1] - previous[0];
        for x in 1..=width {
            let predicted = if y == 0 {
                line[x - 1]
            } else {
                prediction(
                    line[x - 1],
                    previous[x],
                    horizontal,
                    previous[x - 1] - line[x - 1],
                )
            };
            let qp = stream.rice(k, 23, 8)?;
            line[x] = predicted + (-((qp & 1) as i32) ^ (qp >> 1) as i32);
            let k_code = if y > 0 && x < width {
                horizontal = previous[x + 1] - previous[x];
                (qp + 2 * horizontal.unsigned_abs()) >> 1
            } else {
                qp
            };
            k = predict_k(k, k_code).min(7);
            table.push(line[x] + 4);
        }
        line[width + 1] = line[width] + 1;
        std::mem::swap(&mut previous, &mut line);
    }
    Ok(table)
}

pub(super) fn decode(
    bytes: &[u8],
    tile_width: u32,
    tile_height: u32,
    levels: u8,
) -> Result<Vec<QuantizationStep>, Error> {
    if !(1..=3).contains(&levels) {
        return Err(InvalidCrxMedia);
    }
    let width = tile_width.div_ceil(8) as usize;
    let qp_height = tile_height.div_ceil(2) as usize;
    let qp = decode_qp(bytes, width, qp_height)?;
    let bases = [0x28u32, 0x2d, 0x33, 0x39, 0x40, 0x48];
    let mut steps = Vec::with_capacity(usize::from(levels));
    for level in (0..levels).rev() {
        let span = 1usize << level;
        let height = qp_height.div_ceil(span);
        let mut values = Vec::with_capacity(width * height);
        for row in 0..height {
            for x in 0..width {
                let sum: i32 = (0..span)
                    .map(|dy| qp[(row * span + dy).min(qp_height - 1) * width + x])
                    .sum();
                let quant = sum / span as i32;
                let base = bases.get((quant % 6) as usize).ok_or(InvalidCrxMedia)?;
                let shift = quant / 6 - 6;
                let step = if shift >= 0 {
                    base.wrapping_shl(shift as u32)
                } else {
                    base.wrapping_shr((-shift) as u32)
                };
                values.push(step);
            }
        }
        steps.push(QuantizationStep {
            width,
            height,
            values,
        });
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_qp_has_one_step_and_edge_rows_at_each_level() {
        let steps = decode(&[0xff; 5], 22, 23, 3).unwrap();
        assert_eq!(
            steps.iter().map(|step| step.height).collect::<Vec<_>>(),
            [3, 6, 12]
        );
        for step in steps {
            assert_eq!(step.width, 3);
            assert_eq!(step.values, vec![1; 3 * step.height]);
        }
    }

    #[test]
    fn rejects_truncated_qp() {
        assert!(matches!(decode(&[0xff], 22, 22, 1), Err(InvalidCrxMedia)));
    }
}
