// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::media::quantization::{predict_k, prediction, Bits};
use crate::Error;
use Error::InvalidCrxMedia;

const RUN_BITS: [u32; 32] = [
    0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12, 13,
    14, 15,
];

pub(super) struct BandDecoder<'a> {
    bits: Bits<'a>,
    k: u32,
    run_index: usize,
    previous: Vec<i32>,
    line: Vec<i32>,
    previous_k: Vec<u32>,
    row: usize,
    predicted: bool,
    rounding: i32,
}

#[inline(always)]
fn signed(code: u32) -> i32 {
    -((code & 1) as i32) ^ (code >> 1) as i32
}

impl<'a> BandDecoder<'a> {
    pub(super) fn new(data: &'a [u8], width: usize, predicted: bool, rounding: u8) -> Self {
        Self {
            bits: Bits::new(data),
            k: 0,
            run_index: 0,
            previous: vec![0; width + 2],
            line: vec![0; width + 2],
            previous_k: vec![0; if predicted { 0 } else { width }],
            row: 0,
            predicted,
            rounding: i32::from(rounding),
        }
    }

    pub(super) fn update_quantizer(&mut self, q: &mut i32, k: &mut u32) -> Result<(), Error> {
        let code = self.bits.rice(*k, 23, 8);
        if self.bits.failed() {
            return Err(InvalidCrxMedia);
        }
        *q += signed(code);
        *k = predict_k(*k, code);
        if *k > 7 {
            return Err(InvalidCrxMedia);
        }
        Ok(())
    }

    pub(super) fn next_line(&mut self) -> Result<&[i32], Error> {
        let width = self.line.len() - 2;
        if !self.predicted {
            self.independent_line(width)?;
        } else if self.row == 0 {
            self.predicted_top(width)?;
        } else if self.rounding == 0 {
            self.predicted_line_plain(width)?;
        } else {
            self.predicted_line(width)?;
        }
        if self.bits.failed() {
            return Err(InvalidCrxMedia);
        }
        self.row += 1;
        std::mem::swap(&mut self.previous, &mut self.line);
        self.previous
            .get(1..=width)
            .ok_or(InvalidCrxMedia)
    }

    pub(super) fn decoded_line(&self) -> &[i32] {
        let width = self.previous.len() - 2;
        &self.previous[1..=width]
    }

    pub(super) fn scale_uniform(&mut self, scale: i32) {
        let width = self.previous.len() - 2;
        for slot in &mut self.previous[1..=width] {
            *slot = slot.wrapping_mul(scale);
        }
    }

    pub(super) fn scale_row(&mut self, scales: &[i32]) {
        let width = self.previous.len() - 2;
        for (slot, &scale) in self.previous[1..=width].iter_mut().zip(scales) {
            *slot = slot.wrapping_mul(scale);
        }
    }

    #[inline(always)]
    fn run(&mut self, length: usize) -> Result<usize, Error> {
        if self.bits.read(1) == 0 {
            return Ok(0);
        }
        let mut count = 1usize;
        while self.bits.read(1) != 0 {
            count += 1 << RUN_BITS[self.run_index];
            if count > length {
                return Ok(length);
            }
            self.run_index = (self.run_index + 1).min(31);
            if count == length {
                return Ok(length);
            }
        }
        let bits = RUN_BITS[self.run_index];
        if bits != 0 {
            count += self.bits.read(bits) as usize;
        }
        self.run_index = self.run_index.saturating_sub(1);
        (count <= length).then_some(count).ok_or(InvalidCrxMedia)
    }

    #[inline(always)]
    fn code(&mut self) -> u32 {
        self.bits.rice(self.k, 41, 21)
    }

    #[inline(always)]
    fn residual(&self, code: u32) -> i32 {
        let value = signed(code);
        if self.rounding == 0 {
            value
        } else {
            2 * self.rounding * value + (value >> 31)
        }
    }

    fn predicted_top(&mut self, width: usize) -> Result<(), Error> {
        let mut x = 1;
        while x <= width {
            let left = self.line[x - 1];
            let mut predicted = left;
            if x < width && left.unsigned_abs() <= self.rounding as u32 {
                let count = self.run(width + 1 - x)?;
                self.line[x..x + count].fill(left);
                x += count;
                if x > width {
                    break;
                }
                predicted = 0;
            } else if x == width && self.rounding != 0 {
                // The rounded top line's final symbol uses the zero-initialized slot.
                predicted = 0;
            }
            let code = self.code();
            self.line[x] = predicted.wrapping_add(self.residual(code));
            self.k = predict_k(self.k, code).min(15);
            x += 1;
        }
        self.line[width + 1] = self.line[width].wrapping_add(1);
        Ok(())
    }

    fn predicted_line_plain(&mut self, width: usize) -> Result<(), Error> {
        self.line[0] = self.previous[1];
        let mut x = 1;
        while x <= width {
            let left = self.line[x - 1];
            let mut median = true;
            if x < width {
                let top = self.previous[x];
                median = left != top || left != self.previous[x + 1];
                if !median {
                    let count = self.run(width + 1 - x)?;
                    self.line[x..x + count].fill(left);
                    x += count;
                    if x > width {
                        break;
                    }
                }
            }
            let top = self.previous[x];
            let corner = self.previous[x - 1];
            let predicted = if median {
                prediction(
                    left,
                    top,
                    top.wrapping_sub(corner),
                    corner.wrapping_sub(left),
                )
            } else {
                top
            };
            let code = self.code();
            self.line[x] = predicted.wrapping_add(signed(code));
            let mut adaptation = code;
            if x < width {
                adaptation = code.wrapping_add(self.previous[x + 1].abs_diff(top).wrapping_mul(2)) >> 1;
            }
            self.k = predict_k(self.k, adaptation).min(15);
            x += 1;
        }
        self.line[width + 1] = self.line[width].wrapping_add(1);
        Ok(())
    }

    fn predicted_line(&mut self, width: usize) -> Result<(), Error> {
        let rounded = self.rounding != 0;
        let mask = self.rounding as u32;
        let shift = i32::BITS - self.rounding.leading_zeros();
        if rounded {
            self.previous[0] = self.previous[1];
        }
        self.line[0] = self.previous[1];
        let mut reached = false;
        let mut x = 1;
        while x <= width {
            let left = self.line[x - 1];
            let mut median = true;
            if x < width {
                let top = self.previous[x];
                let top_delta = self.previous[x + 1].wrapping_sub(top);
                median = if rounded {
                    let steep = top_delta.unsigned_abs() > mask;
                    let use_median = steep || reached || self.previous[x - 1].abs_diff(left) > mask;
                    reached = steep;
                    use_median
                } else {
                    left != top || left != self.previous[x + 1]
                };
                if !median {
                    let count = self.run(width + 1 - x)?;
                    self.line[x..x + count].fill(left);
                    x += count;
                    if x > width {
                        break;
                    }
                    if rounded && x < width {
                        reached = self.previous[x + 1].abs_diff(self.previous[x]) > mask;
                    }
                }
            }
            let top = self.previous[x];
            let corner = self.previous[x - 1];
            let predicted = if median {
                prediction(
                    left,
                    top,
                    top.wrapping_sub(corner),
                    corner.wrapping_sub(left),
                )
            } else {
                top
            };
            let code = self.code();
            self.line[x] = predicted.wrapping_add(self.residual(code));
            let mut adaptation = code;
            if x < width {
                let next = self.previous[x + 1];
                let gradient = if !rounded {
                    next.abs_diff(top)
                } else if next > top {
                    (next.abs_diff(top).wrapping_add(mask - 1)) >> shift
                } else {
                    (next.abs_diff(top).wrapping_add(mask)) >> shift
                };
                adaptation = code.wrapping_add(gradient.wrapping_mul(2)) >> 1;
            }
            self.k = predict_k(self.k, adaptation).min(15);
            x += 1;
        }
        self.line[width + 1] = self.line[width].wrapping_add(1);
        Ok(())
    }

    fn independent_line(&mut self, width: usize) -> Result<(), Error> {
        let top = self.row == 0;
        let mut x = 1;
        while x <= width {
            let mut skip_zero = false;
            if x < width
                && self.line[x - 1] == 0
                && (top || (self.previous[x] | self.previous[x + 1]) == 0)
            {
                let count = self.run(width + 1 - x)?;
                self.line[x..x + count].fill(0);
                self.previous_k[x - 1..x - 1 + count].fill(0);
                x += count;
                if x > width {
                    break;
                }
                skip_zero = true;
            }
            let code = self.code();
            self.line[x] = signed(code + u32::from(skip_zero));
            let k = predict_k(self.k, code);
            self.k = if !top && x < width && self.previous_k[x] > k + 1 {
                k + 1
            } else {
                k.min(15)
            };
            self.previous_k[x - 1] = self.k;
            x += 1;
        }
        self.line[width + 1] = 0;
        Ok(())
    }
}
