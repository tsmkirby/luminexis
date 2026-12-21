// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/kodak_decoders.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{Order, TiffTag};
use crate::Error::{self, InvalidRawImage};

pub(super) fn decode(
    mut data: &[u8],
    order: Order,
    width: usize,
    height: usize,
    curve: Option<TiffTag<'_>>,
) -> Result<Vec<u16>, Error> {
    let mut pixels = Vec::with_capacity(width * height);
    for _ in 0..height {
        for start in (0..width).step_by(256) {
            let len = (width - start).min(256);
            let mut block = [0; 264];
            let absolute =
                decode_block(&mut data, order, &mut block[..len.next_multiple_of(8)], len)?;
            let mut pred = [0; 2];
            for (i, &sample) in block[..len].iter().enumerate() {
                let index = if absolute {
                    sample
                } else {
                    pred[i % 2] += sample;
                    pred[i % 2]
                };
                let index = usize::try_from(index).map_err(|_| InvalidRawImage)?;
                if index >= 65535 {
                    return Err(InvalidRawImage);
                }
                let value = match curve.filter(|tag| tag.count != 0) {
                    Some(tag) => tag.word(index.min(tag.count - 1)).ok_or(InvalidRawImage)?,
                    None => index as u16,
                };
                if value > 4095 {
                    return Err(InvalidRawImage);
                }
                pixels.push(value);
            }
        }
    }
    Ok(pixels)
}

fn decode_block(
    data: &mut &[u8],
    order: Order,
    out: &mut [i32],
    len: usize,
) -> Result<bool, Error> {
    let count = len.next_multiple_of(4);
    let (lengths, stream) = data.split_at_checked(count / 2).ok_or(InvalidRawImage)?;
    if lengths.iter().any(|byte| byte & 15 > 12 || byte >> 4 > 12) {
        for block in out.as_chunks_mut::<8>().0 {
            let (raw, tail) = data.split_first_chunk::<12>().ok_or(InvalidRawImage)?;
            *data = tail;
            for (i, word) in raw.as_chunks::<2>().0.iter().enumerate() {
                let word = order.u16(word);
                block[i % 2] |= i32::from(word >> 12) << (8 - 4 * (i / 2));
                block[i + 2] = i32::from(word & 0xfff);
            }
        }
        return Ok(true);
    }
    *data = stream;
    let mut buffer = 0u64;
    let mut available = 0;
    if count % 8 == 4 {
        let (first, tail) = data.split_first_chunk::<2>().ok_or(InvalidRawImage)?;
        *data = tail;
        buffer = u64::from(u16::from_be_bytes(*first));
        available = 16;
    }
    for (i, diff) in out[..count].iter_mut().enumerate() {
        let length = u32::from((lengths[i / 2] >> (4 * (i % 2))) & 15);
        if available < length {
            let (&[a, b, c, d], tail) = data.split_first_chunk::<4>().ok_or(InvalidRawImage)?;
            *data = tail;
            buffer |= u64::from(u32::from_be_bytes([c, d, a, b])) << available;
            available += 32;
        }
        let mask = (1 << length) - 1;
        let mut value = (buffer & mask) as i32;
        buffer >>= length;
        available -= length;
        if length != 0 && value < 1 << (length - 1) {
            value -= mask as i32;
        }
        *diff = value;
    }
    Ok(false)
}
