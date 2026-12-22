// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed bitstreams/BitStream*, BitStreamer* and BitVacuumer*.
// Copyright (C) 2017 Axel Waggershauser
// Copyright (C) 2017-2025 Roman Lebedev

use crate::adt::zero_padded_load;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitOrder {
    Lsb,
    Msb,
    Msb16,
    Msb32,
    Jpeg,
}

impl BitOrder {
    fn max_process_bytes(self) -> usize {
        if self == Self::Jpeg {
            8
        } else {
            4
        }
    }

    fn step(self) -> Option<usize> {
        match self {
            Self::Lsb | Self::Msb => Some(1),
            Self::Msb16 => Some(2),
            Self::Msb32 => Some(4),
            Self::Jpeg => None,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Cache {
    bits: u64,
    fill: u8,
}

fn mask(bits: u8) -> u64 {
    u64::MAX.checked_shr(u32::from(64 - bits)).unwrap_or(0)
}

impl Cache {
    fn push(&mut self, order: BitOrder, bits: u32, count: u8) {
        if order == BitOrder::Lsb {
            self.bits |= u64::from(bits) << self.fill;
        } else if count != 0 {
            // Match RawSpeed's MSB cache: the next bit is always at the top.
            self.bits |= u64::from(bits) << (64 - self.fill - count);
        }
        self.fill += count;
    }

    fn peek(self, order: BitOrder, count: u8) -> u32 {
        if order == BitOrder::Lsb {
            (self.bits & mask(count)) as u32
        } else {
            (self.bits >> (64 - count)) as u32
        }
    }

    fn skip(&mut self, order: BitOrder, count: u8) {
        if order == BitOrder::Lsb {
            self.bits >>= count;
        } else {
            self.bits <<= count;
        }
        self.fill -= count;
    }
}

/// Forward sequential RawSpeed pump. Refills use zero padding and allow the
/// same bounded read-ahead beyond the end of the input as the vendored pump.
#[derive(Debug, Clone)]
pub struct BitPump<'a> {
    input: &'a [u8],
    order: BitOrder,
    cache: Cache,
    position: usize,
    jpeg_marker: Option<usize>,
}

impl<'a> BitPump<'a> {
    pub fn new(input: &'a [u8], order: BitOrder) -> Result<Self> {
        if input.len() < order.max_process_bytes() {
            return Err(Error::io("Bit stream size is smaller than MaxProcessBytes"));
        }
        Ok(Self {
            input,
            order,
            cache: Cache::default(),
            position: 0,
            jpeg_marker: None,
        })
    }

    pub fn order(&self) -> BitOrder {
        self.order
    }

    pub fn input_position(&self) -> usize {
        self.position
    }

    pub fn stream_position(&self) -> usize {
        if self.order == BitOrder::Jpeg {
            return self.jpeg_marker.unwrap_or(self.position);
        }
        self.position - usize::from(self.cache.fill / 8)
    }

    pub fn remaining_size(&self) -> i64 {
        self.input.len() as i64 - self.position as i64
    }

    pub fn fill_level(&self) -> u8 {
        self.cache.fill
    }

    /// For a fixed-size bit order, return the aligned byte position and the
    /// number of bits to skip within that chunk.
    pub fn byte_stream_position(&self) -> Option<(usize, u8)> {
        let step = self.order.step()?;
        let backtrack = step * usize::from(self.cache.fill).div_ceil(8 * step);
        Some((
            self.position - backtrack,
            (8 * backtrack) as u8 - self.cache.fill,
        ))
    }

    pub fn reload(&mut self) -> Result<()> {
        let (position, skip) = self
            .byte_stream_position()
            .ok_or_else(|| Error::io("JPEG bit streams have variable-size chunks"))?;
        let mut replacement = Self::new(self.input, self.order)?;
        replacement.position = position;
        replacement.fill(32)?;
        replacement.skip_no_fill(skip)?;
        *self = replacement;
        Ok(())
    }

    #[inline]
    pub fn fill(&mut self, count: u8) -> Result<()> {
        if !(1..=32).contains(&count) {
            return Err(Error::io("Invalid bit width"));
        }
        if self.cache.fill >= count {
            return Ok(());
        }
        self.refill()
    }

    #[inline]
    pub(crate) fn fill_32(&mut self) -> Result<()> {
        if self.cache.fill >= 32 {
            return Ok(());
        }
        self.refill()
    }

    #[inline(always)]
    #[allow(unsafe_code)]
    pub(crate) fn fill_huffman<const JPEG: bool>(&mut self) -> Result<()> {
        debug_assert_eq!(
            self.order,
            if JPEG { BitOrder::Jpeg } else { BitOrder::Msb }
        );
        if self.cache.fill < 32 {
            let lookahead = if JPEG { 8 } else { 4 };
            // A pump can advance only a few bytes beyond its input, and a
            // slice's length is at most isize::MAX.
            if self.position + lookahead > self.input.len() {
                return self.refill_tail();
            }
            // The end check covers the four-byte word and the eight-byte JPEG
            // escape window before either load.
            let start = unsafe { self.input.as_ptr().add(self.position) };
            let word = unsafe { start.cast::<u32>().read_unaligned() }.to_be();
            if JPEG && jpeg_has_escape(word) {
                self.fill_jpeg_escaped(unsafe { start.cast::<[u8; 8]>().read() });
            } else {
                self.push_msb_word(word);
                self.position += 4;
            }
        }
        Ok(())
    }

    /// Fill at least 32 bits from an Msb32 stream without the generic refill path.
    #[inline(always)]
    #[allow(unsafe_code)]
    pub(crate) fn fill_huffman_msb32(&mut self) -> Result<()> {
        debug_assert_eq!(self.order, BitOrder::Msb32);
        if self.cache.fill < 32 {
            if self.position + 4 > self.input.len() {
                return self.refill_tail();
            }
            let start = unsafe { self.input.as_ptr().add(self.position) };
            // Msb32 consumes the high bit of each little-endian 32-bit word.
            let word = unsafe { start.cast::<u32>().read_unaligned() };
            self.push_msb_word(word);
            self.position += 4;
        }
        Ok(())
    }

    /// Keep up to 64 bits so a two-sample group can decode after one fill.
    #[inline(always)]
    pub(crate) fn fill_huffman_wide<const JPEG: bool>(&mut self) -> Result<()> {
        debug_assert!(!JPEG);
        while self.cache.fill <= 32 {
            let before = self.cache.fill;
            self.fill_huffman::<JPEG>()?;
            if self.cache.fill <= before {
                break;
            }
        }
        Ok(())
    }

    /// Keep up to 64 Msb32 bits so a Hasselblad pair can decode after one fill.
    #[inline(always)]
    pub(crate) fn fill_huffman_msb32_wide(&mut self) -> Result<()> {
        while self.cache.fill <= 32 {
            let before = self.cache.fill;
            self.fill_huffman_msb32()?;
            if self.cache.fill <= before {
                break;
            }
        }
        Ok(())
    }

    #[inline]
    fn refill(&mut self) -> Result<()> {
        if let Some(tail) = self.input.get(self.position..) {
            if self.order == BitOrder::Jpeg {
                if let Some(bytes) = tail.first_chunk::<8>() {
                    self.fill_jpeg(*bytes);
                    return Ok(());
                }
            } else if let Some(bytes) = tail.first_chunk::<4>() {
                self.fill_fixed(*bytes);
                return Ok(());
            }
        }
        self.refill_tail()
    }

    #[cold]
    fn refill_tail(&mut self) -> Result<()> {
        if self.position
            > self
                .input
                .len()
                .saturating_add(2 * self.order.max_process_bytes())
        {
            return Err(buffer_overflow());
        }
        if self.order == BitOrder::Jpeg {
            self.fill_jpeg(zero_padded_load(self.input, self.position));
        } else {
            self.fill_fixed(zero_padded_load(self.input, self.position));
        }
        Ok(())
    }

    #[inline]
    fn fill_fixed(&mut self, bytes: [u8; 4]) {
        let bits = match self.order {
            BitOrder::Lsb | BitOrder::Msb32 => u32::from_le_bytes(bytes),
            BitOrder::Msb | BitOrder::Jpeg => u32::from_be_bytes(bytes),
            BitOrder::Msb16 => u32::from_be_bytes([bytes[1], bytes[0], bytes[3], bytes[2]]),
        };
        if self.order == BitOrder::Lsb {
            self.cache.bits |= u64::from(bits) << self.cache.fill;
            self.cache.fill += 32;
        } else {
            self.push_msb_word(bits);
        }
        self.position += 4;
    }

    #[inline]
    fn push_msb_word(&mut self, word: u32) {
        self.cache.bits |= u64::from(word) << (32 - self.cache.fill);
        self.cache.fill += 32;
    }

    #[inline]
    pub(crate) fn peek_filled_msb(&self, count: u8) -> u32 {
        debug_assert!(self.order != BitOrder::Lsb && (1..=32).contains(&count));
        debug_assert!(count <= self.cache.fill);
        (self.cache.bits >> (64 - count)) as u32
    }

    #[inline]
    pub(crate) fn skip_filled_msb(&mut self, count: u8) {
        debug_assert!(self.order != BitOrder::Lsb && count <= self.cache.fill);
        self.cache.bits <<= count;
        self.cache.fill -= count;
    }

    #[inline]
    pub(crate) fn get_filled_msb(&mut self, count: u8) -> u32 {
        let bits = self.peek_filled_msb(count);
        self.skip_filled_msb(count);
        bits
    }

    /// JPEG extend for an already-filled, nonzero residual width.
    #[inline(always)]
    pub(crate) fn get_filled_difference(&mut self, count: u8) -> i32 {
        debug_assert!((1..=16).contains(&count));
        let sign = (self.cache.bits as i64 >> 63) as i32;
        let value = self.get_filled_msb(count) as i32;
        value + ((1 - (1 << count)) & !sign)
    }

    #[inline]
    pub(crate) fn get_filled_msb_pair(&mut self, first: u8, second: u8) -> (u32, u32) {
        let total = first + second;
        debug_assert!(first <= 16 && second <= 16 && total <= self.cache.fill);
        let word = self.cache.bits >> 32;
        let a = word >> (32 - first);
        let b = (word << first) as u32;
        self.skip_filled_msb(total);
        (a as u32, (u64::from(b) >> (32 - second)) as u32)
    }

    /// Read a nonzero width validated by the codec on an MSB stream.
    #[inline]
    pub(crate) fn get_msb(&mut self, count: u8) -> Result<u32> {
        debug_assert!(self.order != BitOrder::Lsb && (1..=32).contains(&count));
        if self.cache.fill < count {
            self.refill()?;
        }
        Ok(self.get_filled_msb(count))
    }

    /// Consume zero bits and their terminator, up to the codec's bit limit.
    #[inline]
    pub(crate) fn read_filled_msb_unary(&mut self, limit: u8) -> u8 {
        let prefix = self.peek_filled_msb(limit) << (32 - limit);
        let zeros = (prefix.leading_zeros() as u8).min(limit);
        self.skip_filled_msb((zeros + 1).min(limit));
        zeros
    }

    pub(crate) fn read_msb_unary(&mut self) -> Result<i32> {
        let mut zeros = 0;
        loop {
            self.fill_32()?;
            let leading = self.peek_filled_msb(32).leading_zeros() as u8;
            zeros += i32::from(leading);
            if leading < 32 {
                self.skip_filled_msb(leading + 1);
                return Ok(zeros);
            }
            self.skip_filled_msb(32);
        }
    }

    #[inline]
    fn fill_jpeg(&mut self, bytes: [u8; 8]) {
        let word = u32::from_be_bytes(*bytes.first_chunk::<4>().unwrap());
        if !jpeg_has_escape(word) {
            self.push_msb_word(word);
            self.position += 4;
            return;
        }
        self.fill_jpeg_escaped(bytes);
    }

    #[cold]
    fn fill_jpeg_escaped(&mut self, bytes: [u8; 8]) {
        let mut consumed = 0;
        for i in 0..4 {
            let byte = bytes[consumed];
            if byte == 0xff && bytes[consumed + 1] != 0 {
                self.jpeg_marker = Some(self.position + consumed);
                // The unread low end of the cache is already zero-padded.
                self.cache.fill = 64;
                self.position = self.input.len() + 4 - i;
                return;
            }
            self.cache.push(self.order, u32::from(byte), 8);
            consumed += if byte == 0xff { 2 } else { 1 };
        }
        self.position += consumed;
    }

    pub fn peek_no_fill(&self, count: u8) -> Result<u32> {
        if count == 0 || count > 32 || count > self.cache.fill {
            return Err(Error::io("Insufficient bits in cache"));
        }
        Ok(self.cache.peek(self.order, count))
    }

    pub fn skip_no_fill(&mut self, count: u8) -> Result<()> {
        if count > 32 || count > self.cache.fill {
            return Err(Error::io("Insufficient bits in cache"));
        }
        self.cache.skip(self.order, count);
        Ok(())
    }

    #[inline]
    pub fn get_no_fill(&mut self, count: u8) -> Result<u32> {
        let bits = self.peek_no_fill(count)?;
        self.cache.skip(self.order, count);
        Ok(bits)
    }

    pub fn peek(&mut self, count: u8) -> Result<u32> {
        self.fill(count)?;
        self.peek_no_fill(count)
    }

    #[inline]
    pub fn get(&mut self, count: u8) -> Result<u32> {
        self.fill(count)?;
        self.get_no_fill(count)
    }

    pub fn skip(&mut self, mut count: usize) -> Result<()> {
        while count != 0 {
            let step = count.min(32) as u8;
            self.fill(step)?;
            self.cache.skip(self.order, step);
            count -= usize::from(step);
        }
        Ok(())
    }
}

#[inline]
fn jpeg_has_escape(word: u32) -> bool {
    // Inverting maps FF to zero for the byte-wide zero test.
    (!word).wrapping_sub(0x0101_0101) & word & 0x8080_8080 != 0
}

#[cold]
fn buffer_overflow() -> Error {
    Error::io("Buffer overflow read in BitStreamer")
}

/// Writes RawSpeed's four-byte chunks, padding the final chunk with zeros.
#[derive(Debug)]
pub struct BitWriter {
    order: BitOrder,
    cache: Cache,
    output: Vec<u8>,
}

impl BitWriter {
    pub fn new(order: BitOrder) -> Self {
        Self {
            order,
            cache: Cache::default(),
            output: Vec::new(),
        }
    }

    pub fn order(&self) -> BitOrder {
        self.order
    }

    pub fn put(&mut self, bits: u32, count: u8) -> Result<()> {
        if count > 32 || u64::from(bits) > mask(count) {
            return Err(Error::io("Invalid bit width or value"));
        }
        self.cache.push(self.order, bits, count);
        if self.cache.fill >= 32 {
            self.drain();
        }
        Ok(())
    }

    pub fn finish(mut self) -> Vec<u8> {
        if self.cache.fill != 0 {
            self.cache.push(self.order, 0, 32 - self.cache.fill);
            self.drain();
        }
        self.output
    }

    fn drain(&mut self) {
        let chunk = self.cache.peek(self.order, 32);
        self.cache.skip(self.order, 32);
        let mut bytes = match self.order {
            BitOrder::Lsb | BitOrder::Msb32 => chunk.to_le_bytes(),
            _ => chunk.to_be_bytes(),
        };
        if self.order == BitOrder::Msb16 {
            bytes.swap(0, 1);
            bytes.swap(2, 3);
        }
        for byte in bytes {
            self.output.push(byte);
            if self.order == BitOrder::Jpeg && byte == 0xff {
                self.output.push(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_orders_and_reload_across_refill_boundaries() {
        let data = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0];
        for (order, expected) in [
            (BitOrder::Lsb, 0x78563412),
            (BitOrder::Msb, 0x12345678),
            (BitOrder::Msb16, 0x34127856),
            (BitOrder::Msb32, 0x78563412),
        ] {
            let mut stream = BitPump::new(&data, order).unwrap();
            assert_eq!(stream.peek(32).unwrap(), expected);
            stream.skip(23).unwrap();
            let mut reloaded = stream.clone();
            reloaded.reload().unwrap();
            assert_eq!(stream.get(29).unwrap(), reloaded.get(29).unwrap());
            let mut writer = BitWriter::new(order);
            writer.put(expected, 32).unwrap();
            assert_eq!(writer.finish(), data[..4]);
        }
    }

    #[test]
    fn jpeg_stuffing_and_marker_position() {
        let mut stream = BitPump::new(
            &[0x12, 0xff, 0, 0x34, 0xff, 0xd9, 0x56, 0x78],
            BitOrder::Jpeg,
        )
        .unwrap();
        assert_eq!(stream.get(32).unwrap(), 0x12ff3400);
        assert_eq!(stream.get(32).unwrap(), 0);
        assert_eq!(stream.stream_position(), 4);
        assert_eq!(stream.input_position(), 9);
        let mut writer = BitWriter::new(BitOrder::Jpeg);
        writer.put(0x12ff34, 24).unwrap();
        assert_eq!(writer.finish(), [0x12, 0xff, 0, 0x34, 0]);

        let mut stream = BitPump::new(
            &[0xff, 0, 0xff, 0, 0xff, 0, 0xff, 0, 0xfe, 0x01, 0x00, 0x80],
            BitOrder::Jpeg,
        )
        .unwrap();
        assert_eq!(stream.get(32).unwrap(), u32::MAX);
        assert_eq!(stream.input_position(), 8);
        assert_eq!(stream.get(32).unwrap(), 0xfe01_0080);
        assert_eq!(stream.input_position(), 12);
    }

    #[test]
    fn zero_padding_has_a_bounded_refill_window() {
        assert!(BitPump::new(&[0; 3], BitOrder::Msb).is_err());
        let mut stream = BitPump::new(&[0xff; 4], BitOrder::Msb).unwrap();
        assert_eq!(stream.get(32).unwrap(), u32::MAX);
        for _ in 0..3 {
            assert_eq!(stream.get(32).unwrap(), 0);
        }
        assert!(stream.get(1).is_err());
    }
}
