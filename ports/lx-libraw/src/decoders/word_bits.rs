// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/load_mfbacks.cpp, ph1_bithuff.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

pub(super) struct WordBits<'a> {
    remaining: &'a [u8],
    order: Order,
    cache: u64,
    available: u32,
    fetched: usize,
}

impl<'a> WordBits<'a> {
    pub(super) fn new(remaining: &'a [u8], order: Order) -> Self {
        Self {
            remaining,
            order,
            cache: 0,
            available: 0,
            fetched: 0,
        }
    }

    pub(super) fn fetched(&self) -> usize {
        self.fetched
    }

    #[inline]
    pub(super) fn peek(&mut self, count: u32) -> Result<u32, Error> {
        if count == 0 {
            return Ok(0);
        }
        if self.available < count {
            let (word, tail) = self
                .remaining
                .split_first_chunk::<4>()
                .ok_or(InvalidRawImage)?;
            self.cache = (self.cache << 32) | u64::from(self.order.u32(word));
            self.remaining = tail;
            self.available += 32;
            self.fetched += 4;
        }
        Ok(((self.cache >> (self.available - count)) & ((1u64 << count) - 1)) as u32)
    }

    pub(super) fn consume(&mut self, count: u32) {
        self.available -= count;
    }

    #[inline]
    pub(super) fn read(&mut self, count: u32) -> Result<u32, Error> {
        let value = self.peek(count)?;
        self.consume(count);
        Ok(value)
    }

    pub(super) fn signed(&mut self, count: u32) -> Result<i32, Error> {
        if count == 0 {
            return Ok(0);
        }
        let sign = 1 << (count - 1);
        Ok((self.read(count)? as i32 ^ sign) - sign)
    }
}
