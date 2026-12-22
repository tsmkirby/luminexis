// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

#![allow(unsafe_code)]

use super::media::quantization::{predict_k, prediction, Bits, Cursor};
use crate::Error;
use Error::InvalidCrxMedia;

const RUN_BITS: [u32; 32] = [
    0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 9, 10, 11, 12, 13,
    14, 15,
];

pub(super) struct BandDecoder {
    bits: Bits,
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

#[inline(always)]
fn get(buf: &[i32], index: usize) -> i32 {
    debug_assert!(index < buf.len());
    // SAFETY: callers pass indices inside the width+2 line buffers allocated
    // in `BandDecoder::new`. Debug builds assert the bound.
    unsafe { *buf.get_unchecked(index) }
}

#[inline(always)]
fn set(buf: &mut [i32], index: usize, value: i32) {
    debug_assert!(index < buf.len());
    // SAFETY: same width+2 invariant as `get`.
    unsafe {
        *buf.get_unchecked_mut(index) = value;
    }
}

#[inline(always)]
fn fill_i32(buf: &mut [i32], start: usize, count: usize, value: i32) {
    debug_assert!(start + count <= buf.len());
    // SAFETY: `start + count` stays inside the line buffer; `count` is capped
    // by the remaining line length in the run decoder.
    unsafe {
        buf.get_unchecked_mut(start..start + count).fill(value);
    }
}

#[inline(always)]
fn get_k(buf: &[u32], index: usize) -> u32 {
    debug_assert!(index < buf.len());
    // SAFETY: `previous_k` is allocated with `width` entries for independent
    // bands, and callers index `0..width`.
    unsafe { *buf.get_unchecked(index) }
}

#[inline(always)]
fn set_k(buf: &mut [u32], index: usize, value: u32) {
    debug_assert!(index < buf.len());
    // SAFETY: same `previous_k` invariant as `get_k`.
    unsafe {
        *buf.get_unchecked_mut(index) = value;
    }
}

#[inline(always)]
fn fill_k(buf: &mut [u32], start: usize, count: usize, value: u32) {
    debug_assert!(start + count <= buf.len());
    // SAFETY: run lengths stay inside the remaining independent-band width.
    unsafe {
        buf.get_unchecked_mut(start..start + count).fill(value);
    }
}

impl BandDecoder {
    pub(super) fn new(data: &[u8], width: usize, predicted: bool, rounding: u8) -> Self {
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
        let mut cursor = self.bits.cursor();
        let code = cursor.rice(*k, 23, 8);
        let failed = cursor.failed();
        self.bits.commit(cursor);
        if failed {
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
        let mut cursor = self.bits.cursor();
        let result = if !self.predicted {
            self.independent_line(width, &mut cursor)
        } else if self.row == 0 {
            self.predicted_top(width, &mut cursor)
        } else if self.rounding == 0 {
            self.predicted_line_plain(width, &mut cursor)
        } else {
            self.predicted_line(width, &mut cursor)
        };
        let failed = cursor.failed();
        self.bits.commit(cursor);
        result?;
        if failed {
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
    fn run(&mut self, cursor: &mut Cursor, length: usize) -> Result<usize, Error> {
        if cursor.read(1) == 0 {
            return Ok(0);
        }
        let mut count = 1usize;
        while cursor.read(1) != 0 {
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
            count += cursor.read(bits) as usize;
        }
        self.run_index = self.run_index.saturating_sub(1);
        (count <= length).then_some(count).ok_or(InvalidCrxMedia)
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

    fn predicted_top(&mut self, width: usize, cursor: &mut Cursor) -> Result<(), Error> {
        let mut x = 1;
        while x <= width {
            let left = get(&self.line, x - 1);
            let mut predicted = left;
            if x < width && left.unsigned_abs() <= self.rounding as u32 {
                let count = self.run(cursor, width + 1 - x)?;
                fill_i32(&mut self.line, x, count, left);
                x += count;
                if x > width {
                    break;
                }
                predicted = 0;
            } else if x == width && self.rounding != 0 {
                // The rounded top line's final symbol uses the zero-initialized slot.
                predicted = 0;
            }
            let code = cursor.rice(self.k, 41, 21);
            let value = predicted.wrapping_add(self.residual(code));
            set(&mut self.line, x, value);
            self.k = predict_k(self.k, code).min(15);
            x += 1;
        }
        let tail = get(&self.line, width).wrapping_add(1);
        set(&mut self.line, width + 1, tail);
        Ok(())
    }

    fn predicted_line_plain(&mut self, width: usize, cursor: &mut Cursor) -> Result<(), Error> {
        set(&mut self.line, 0, get(&self.previous, 1));
        let mut x = 1;
        while x <= width {
            let left = get(&self.line, x - 1);
            let mut median = true;
            if x < width {
                let top = get(&self.previous, x);
                median = left != top || left != get(&self.previous, x + 1);
                if !median {
                    let count = self.run(cursor, width + 1 - x)?;
                    fill_i32(&mut self.line, x, count, left);
                    x += count;
                    if x > width {
                        break;
                    }
                }
            }
            let top = get(&self.previous, x);
            let corner = get(&self.previous, x - 1);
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
            let code = cursor.rice(self.k, 41, 21);
            set(&mut self.line, x, predicted.wrapping_add(signed(code)));
            let mut adaptation = code;
            if x < width {
                adaptation = code.wrapping_add(get(&self.previous, x + 1).abs_diff(top).wrapping_mul(2))
                    >> 1;
            }
            self.k = predict_k(self.k, adaptation).min(15);
            x += 1;
        }
        let tail = get(&self.line, width).wrapping_add(1);
        set(&mut self.line, width + 1, tail);
        Ok(())
    }

    fn predicted_line(&mut self, width: usize, cursor: &mut Cursor) -> Result<(), Error> {
        let rounded = self.rounding != 0;
        let mask = self.rounding as u32;
        let shift = i32::BITS - self.rounding.leading_zeros();
        let first = get(&self.previous, 1);
        if rounded {
            set(&mut self.previous, 0, first);
        }
        set(&mut self.line, 0, first);
        let mut reached = false;
        let mut x = 1;
        while x <= width {
            let left = get(&self.line, x - 1);
            let mut median = true;
            if x < width {
                let top = get(&self.previous, x);
                let top_delta = get(&self.previous, x + 1).wrapping_sub(top);
                median = if rounded {
                    let steep = top_delta.unsigned_abs() > mask;
                    let use_median =
                        steep || reached || get(&self.previous, x - 1).abs_diff(left) > mask;
                    reached = steep;
                    use_median
                } else {
                    left != top || left != get(&self.previous, x + 1)
                };
                if !median {
                    let count = self.run(cursor, width + 1 - x)?;
                    fill_i32(&mut self.line, x, count, left);
                    x += count;
                    if x > width {
                        break;
                    }
                    if rounded && x < width {
                        reached = get(&self.previous, x + 1).abs_diff(get(&self.previous, x)) > mask;
                    }
                }
            }
            let top = get(&self.previous, x);
            let corner = get(&self.previous, x - 1);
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
            let code = cursor.rice(self.k, 41, 21);
            let value = predicted.wrapping_add(self.residual(code));
            set(&mut self.line, x, value);
            let mut adaptation = code;
            if x < width {
                let next = get(&self.previous, x + 1);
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
        let tail = get(&self.line, width).wrapping_add(1);
        set(&mut self.line, width + 1, tail);
        Ok(())
    }

    fn independent_line(&mut self, width: usize, cursor: &mut Cursor) -> Result<(), Error> {
        let top = self.row == 0;
        let mut x = 1;
        while x <= width {
            let mut skip_zero = false;
            if x < width
                && get(&self.line, x - 1) == 0
                && (top || (get(&self.previous, x) | get(&self.previous, x + 1)) == 0)
            {
                let count = self.run(cursor, width + 1 - x)?;
                fill_i32(&mut self.line, x, count, 0);
                fill_k(&mut self.previous_k, x - 1, count, 0);
                x += count;
                if x > width {
                    break;
                }
                skip_zero = true;
            }
            let code = cursor.rice(self.k, 41, 21);
            set(&mut self.line, x, signed(code + u32::from(skip_zero)));
            let k = predict_k(self.k, code);
            self.k = if !top && x < width && get_k(&self.previous_k, x) > k + 1 {
                k + 1
            } else {
                k.min(15)
            };
            set_k(&mut self.previous_k, x - 1, self.k);
            x += 1;
        }
        set(&mut self.line, width + 1, 0);
        Ok(())
    }
}
