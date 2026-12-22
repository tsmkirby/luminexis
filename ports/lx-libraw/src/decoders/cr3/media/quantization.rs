// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

#![allow(unsafe_code)]

use crate::Error;
use Error::InvalidCrxMedia;

/// Extra bytes after the real payload so a 64-bit load at `pos <= len` stays
/// inside the allocation. The decoder never consumes those pad bytes.
const PAD: usize = 16;

#[derive(Debug)]
pub struct QuantizationStep {
    pub width: usize,
    pub height: usize,
    pub values: Vec<u32>,
}

/// Owned copy of a CRX entropy payload with a trailing pad. Loads of four
/// bytes are proven in-bounds for every `pos` in `0..=len`.
pub(in crate::decoders::cr3) struct Bits {
    buf: Vec<u8>,
    len: usize,
    pos: usize,
    // Next bits live in the high end of this word, matching LibRaw.
    bit_data: u32,
    bits_left: i32,
    failed: bool,
}

/// Register-local view of [`Bits`]. The pointer stays valid for the lifetime of
/// the owning `Bits` buffer, which does not move while a line is decoded.
pub(in crate::decoders::cr3) struct Cursor {
    ptr: *const u8,
    len: usize,
    pos: usize,
    bit_data: u32,
    bits_left: i32,
    failed: bool,
}

#[inline(always)]
fn shl_keep(value: u32, shift: u32) -> u32 {
    value.checked_shl(shift).unwrap_or(0)
}

impl Bits {
    pub(in crate::decoders::cr3) fn new(bytes: &[u8]) -> Self {
        let mut buf = Vec::with_capacity(bytes.len() + PAD);
        buf.extend_from_slice(bytes);
        buf.resize(bytes.len() + PAD, 0);
        Self {
            len: bytes.len(),
            buf,
            pos: 0,
            bit_data: 0,
            bits_left: 0,
            failed: false,
        }
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn cursor(&mut self) -> Cursor {
        debug_assert!(self.buf.len() >= self.len + PAD);
        Cursor {
            ptr: self.buf.as_ptr(),
            len: self.len,
            pos: self.pos,
            bit_data: self.bit_data,
            bits_left: self.bits_left,
            failed: self.failed,
        }
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn commit(&mut self, cursor: Cursor) {
        self.pos = cursor.pos;
        self.bit_data = cursor.bit_data;
        self.bits_left = cursor.bits_left;
        self.failed = cursor.failed;
    }

    #[inline(always)]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(in crate::decoders::cr3) fn read(&mut self, bits: u32) -> u32 {
        let mut cursor = self.cursor();
        let value = cursor.read(bits);
        self.commit(cursor);
        value
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn rice(&mut self, k: u32, escape: u32, literal: u32) -> u32 {
        let mut cursor = self.cursor();
        let value = cursor.rice(k, escape, literal);
        self.commit(cursor);
        value
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn failed(&self) -> bool {
        self.failed
    }
}

impl Cursor {
    #[inline(always)]
    fn load_be32(&self) -> u32 {
        debug_assert!(self.pos + 4 <= self.len);
        // SAFETY: `Bits::new` allocated `len + PAD` bytes with `PAD >= 4`, and
        // the caller only takes this path when `pos + 4 <= len`. The pointer
        // therefore addresses four readable bytes inside the padded buffer.
        unsafe { u32::from_be(std::ptr::read_unaligned(self.ptr.add(self.pos) as *const u32)) }
    }

    #[inline(always)]
    fn load_byte(&self) -> u8 {
        debug_assert!(self.pos < self.len);
        // SAFETY: `pos < len` and the padded allocation holds `len` payload
        // bytes, so this byte is inside the buffer.
        unsafe { *self.ptr.add(self.pos) }
    }

    #[inline(always)]
    fn next_word(&mut self) -> Option<u32> {
        if self.pos + 4 <= self.len {
            let word = self.load_be32();
            self.pos += 4;
            Some(word)
        } else {
            None
        }
    }

    #[inline(always)]
    fn next_byte(&mut self) -> Option<u8> {
        if self.pos < self.len {
            let byte = self.load_byte();
            self.pos += 1;
            Some(byte)
        } else {
            None
        }
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn get_zeros(&mut self) -> u32 {
        if self.bit_data != 0 {
            let leading = self.bit_data.leading_zeros();
            self.bit_data = shl_keep(self.bit_data, leading + 1);
            self.bits_left -= (leading + 1) as i32;
            return leading;
        }
        let mut zeros = self.bits_left.max(0) as u32;
        loop {
            if let Some(word) = self.next_word() {
                if word != 0 {
                    let leading = word.leading_zeros();
                    self.bit_data = shl_keep(word, leading + 1);
                    self.bits_left = 31 - leading as i32;
                    return zeros + leading;
                }
                zeros += 32;
                continue;
            }
            break;
        }
        loop {
            let Some(byte) = self.next_byte() else {
                self.failed = true;
                return zeros;
            };
            if byte != 0 {
                let value = u32::from(byte);
                let non_zero = 31 - value.leading_zeros();
                // The byte sits in the low 8 bits. Shifting by 32-BSR consumes
                // the terminator and leaves the remaining bits at the top.
                self.bit_data = shl_keep(value, 32 - non_zero);
                self.bits_left = non_zero as i32;
                return zeros + 7 - non_zero;
            }
            zeros += 8;
        }
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn read(&mut self, bits: u32) -> u32 {
        if bits == 0 {
            return 0;
        }
        let mut bits_left = self.bits_left;
        let mut bit_data = self.bit_data;
        if bits_left < bits as i32 {
            if let Some(word) = self.next_word() {
                let take = bits as i32 - bits_left;
                self.bits_left = 32 - take;
                let result = ((word >> bits_left.max(0)) | bit_data) >> (32 - bits);
                self.bit_data = shl_keep(word, take as u32);
                return result;
            }
            loop {
                let Some(byte) = self.next_byte() else {
                    self.failed = true;
                    return 0;
                };
                bits_left += 8;
                bit_data |= u32::from(byte) << (32 - bits_left);
                if bits_left >= bits as i32 {
                    break;
                }
            }
        }
        self.bit_data = shl_keep(bit_data, bits);
        self.bits_left = bits_left - bits as i32;
        bit_data >> (32 - bits)
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn rice(&mut self, k: u32, escape: u32, literal: u32) -> u32 {
        let unary = self.get_zeros();
        if unary >= escape {
            self.read(literal)
        } else if k == 0 {
            unary
        } else {
            (unary << k) | self.read(k)
        }
    }

    #[inline(always)]
    pub(in crate::decoders::cr3) fn failed(&self) -> bool {
        self.failed
    }
}

/// Table-driven k adaptation for the common Rice codes. Index `[k][code]` for
/// `k < 16` and `code < 64`; larger codes fall back to the LibRaw arithmetic.
const K_ADAPT: [[u8; 64]; 16] = k_adapt_table();

const fn k_adapt_table() -> [[u8; 64]; 16] {
    let mut table = [[0u8; 64]; 16];
    let mut k = 0;
    while k < 16 {
        let mut code = 0;
        while code < 64 {
            table[k][code] = predict_k_arith(k as u32, code as u32) as u8;
            code += 1;
        }
        k += 1;
    }
    table
}

#[inline(always)]
const fn predict_k_arith(k: u32, code: u32) -> u32 {
    let quotient = code >> k;
    k - (code < ((1 << k) >> 1)) as u32 + (quotient > 2) as u32 + (quotient > 5) as u32
}

#[inline(always)]
pub(in crate::decoders::cr3) fn predict_k(k: u32, code: u32) -> u32 {
    if k < 16 && code < 64 {
        K_ADAPT[k as usize][code as usize] as u32
    } else {
        predict_k_arith(k, code)
    }
}

#[inline]
pub(in crate::decoders::cr3) fn prediction(
    left: i32,
    top: i32,
    horizontal: i32,
    vertical: i32,
) -> i32 {
    let symbols = [
        left.wrapping_add(horizontal),
        left.wrapping_add(horizontal),
        left,
        top,
    ];
    let index = usize::from(((vertical < 0) ^ (horizontal < 0)) as u8) << 1
        | usize::from(((left < top) ^ (horizontal < 0)) as u8);
    symbols[index]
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
            let qp = stream.rice(k, 23, 8);
            if stream.failed() {
                return Err(InvalidCrxMedia);
            }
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
    fn rice_escape_crosses_refill_and_keeps_the_next_bits() {
        let mut bytes = [0; 10];
        bytes[8] = 0b1010_1000;
        bytes[9] = 0b1011_0101;
        let mut stream = Bits::new(&bytes);
        let mut truncated = Bits::new(&bytes[..8]);
        let _ = truncated.rice(0, 23, 8);
        assert!(truncated.failed());
        assert_eq!(stream.rice(0, 23, 8), 81);
        assert_eq!(stream.read(7), 0b011_0101);
        assert!(!stream.failed());
    }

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
