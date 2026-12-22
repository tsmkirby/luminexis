// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/OlympusDecompressor.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2017-2024 Roman Lebedev

use crate::adt::zero_padded_load;
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::ByteStream;
use crate::{Error, Result};

const LEADING_ZEROS: [u8; 4096] = {
    let mut table = [0; 4096];
    let mut value = 0;
    while value < table.len() {
        table[value] = (value as u16).leading_zeros() as u8 - 4;
        value += 1;
    }
    table
};

#[derive(Clone, Copy, Default)]
struct Carry {
    magnitude: i32,
    correction: i32,
    small_count: i32,
}

#[inline(always)]
fn refill(input: &[u8], position: &mut usize, cache: &mut u64, fill: &mut u32, overflow: &mut bool) {
    if *fill >= 32 {
        return;
    }
    let word = if *position + 4 <= input.len() {
        #[allow(unsafe_code)]
        unsafe {
            u32::from_be_bytes(
                input
                    .as_ptr()
                    .add(*position)
                    .cast::<[u8; 4]>()
                    .read_unaligned(),
            )
        }
    } else {
        *overflow |= *position > input.len().saturating_add(8);
        u32::from_be_bytes(zero_padded_load(input, *position))
    };
    *cache |= u64::from(word) << (32 - *fill);
    *fill += 32;
    *position += 4;
}

#[inline(always)]
fn next_difference(
    input: &[u8],
    position: &mut usize,
    cache: &mut u64,
    fill: &mut u32,
    overflow: &mut bool,
    carry: &mut Carry,
) -> i32 {
    refill(input, position, cache, fill, overflow);
    let bias = if carry.small_count < 3 { 2 } else { 0 };
    let magnitude = carry.magnitude as u16;
    let active = if magnitude == 0 {
        0
    } else {
        16 - magnitude.leading_zeros()
    };
    let low_count = (active as i32 - bias).max(2 + bias) as u32;
    let prefix = (*cache >> 49) as u32;
    let sign = -((prefix >> 14) as i32);
    let low = ((prefix >> 12) & 3) as i32;
    #[allow(unsafe_code)]
    let zeros = unsafe { *LEADING_ZEROS.get_unchecked((prefix & 4095) as usize) };
    let high = if zeros != 12 {
        let used = u32::from(zeros) + 4;
        *cache <<= used;
        *fill -= used;
        u32::from(zeros)
    } else {
        *cache <<= 15;
        *fill -= 15;
        refill(input, position, cache, fill, overflow);
        let high_count = 15 - low_count;
        let high = if high_count == 0 {
            0
        } else {
            (*cache >> (64 - high_count)) as u32
        };
        *cache <<= 1 + high_count;
        *fill -= 1 + high_count;
        high
    };
    if *fill < low_count {
        refill(input, position, cache, fill, overflow);
    }
    let remainder = (*cache >> (64 - low_count)) as u32;
    *cache <<= low_count;
    *fill -= low_count;
    carry.magnitude = ((high << low_count) | remainder) as i32;
    let diff = (carry.magnitude ^ sign) + carry.correction;
    carry.correction = (diff * 3 + carry.correction) >> 5;
    carry.small_count = if carry.magnitude > 16 {
        0
    } else {
        carry.small_count + 1
    };
    (diff * 4) | low
}

#[inline(always)]
fn predict(left: i32, up: i32, northwest: i32) -> i32 {
    let left_delta = left - northwest;
    let up_delta = up - northwest;
    if (left_delta ^ up_delta) < 0 && left_delta != 0 && up_delta != 0 {
        if left_delta.abs() > 32 || up_delta.abs() > 32 {
            left + up_delta
        } else {
            (left + up) >> 1
        }
    } else if left_delta.abs() > up_delta.abs() {
        left
    } else {
        up
    }
}

#[inline(always)]
fn store(pixel_ptr: *mut u16, index: usize, sample: u16) {
    #[allow(unsafe_code)]
    unsafe {
        *pixel_ptr.add(index) = sample;
    }
}

#[inline(always)]
fn load(pixel_ptr: *mut u16, index: usize) -> i32 {
    #[allow(unsafe_code)]
    i32::from(unsafe { *pixel_ptr.add(index) })
}

pub(super) fn decompress(input: ByteStream<'_>, image: &mut RawImage) -> Result<()> {
    if image.cpp() != 1 || image.data_type() != RawImageType::U16 || image.bpp() != 2 {
        return Err(decoder_error("Unexpected component count / data type"));
    }
    let dim = image.dimensions;
    if !dim.has_positive_area() || dim.x % 2 != 0 || dim.y % 2 != 0 || dim.x > 10400 || dim.y > 7792
    {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({}; {})",
            dim.x, dim.y
        )));
    }
    image.create_data()?;
    let bytes = input.remaining_bytes();
    if bytes.len() < 4 {
        return Err(Error::io("Bit stream size is smaller than MaxProcessBytes"));
    }
    let width = dim.x as usize;
    let height = dim.y as usize;
    let stride = image.pitch() / 2;
    let pixels = image.u16_storage_mut()?;
    let pixel_ptr = pixels.as_mut_ptr();
    let mut position = 0usize;
    let mut cache = 0u64;
    let mut fill = 0u32;
    let mut overflow = false;

    for y in 0..2.min(height) {
        let mut carry0 = Carry::default();
        let mut carry1 = Carry::default();
        let mut left0 = 0i32;
        let mut left1 = 0i32;
        let mut x = 0;
        while x < width {
            let sample0 = (left0
                + next_difference(
                    bytes,
                    &mut position,
                    &mut cache,
                    &mut fill,
                    &mut overflow,
                    &mut carry0,
                )) as u16;
            store(pixel_ptr, y * stride + x, sample0);
            left0 = i32::from(sample0);
            let sample1 = (left1
                + next_difference(
                    bytes,
                    &mut position,
                    &mut cache,
                    &mut fill,
                    &mut overflow,
                    &mut carry1,
                )) as u16;
            store(pixel_ptr, y * stride + x + 1, sample1);
            left1 = i32::from(sample1);
            x += 2;
        }
    }

    for y in 2..height {
        let mut carry0 = Carry::default();
        let mut carry1 = Carry::default();
        let up0 = load(pixel_ptr, (y - 2) * stride);
        let sample0 = (up0
            + next_difference(
                bytes,
                &mut position,
                &mut cache,
                &mut fill,
                &mut overflow,
                &mut carry0,
            )) as u16;
        store(pixel_ptr, y * stride, sample0);
        let up1 = load(pixel_ptr, (y - 2) * stride + 1);
        let sample1 = (up1
            + next_difference(
                bytes,
                &mut position,
                &mut cache,
                &mut fill,
                &mut overflow,
                &mut carry1,
            )) as u16;
        store(pixel_ptr, y * stride + 1, sample1);
        let mut left0 = i32::from(sample0);
        let mut left1 = i32::from(sample1);
        let mut northwest0 = up0;
        let mut northwest1 = up1;
        let mut x = 2;
        while x < width {
            let index = y * stride + x;
            let up0 = load(pixel_ptr, index - 2 * stride);
            let pred0 = predict(left0, up0, northwest0);
            let sample0 = (pred0
                + next_difference(
                    bytes,
                    &mut position,
                    &mut cache,
                    &mut fill,
                    &mut overflow,
                    &mut carry0,
                )) as u16;
            store(pixel_ptr, index, sample0);
            left0 = i32::from(sample0);
            northwest0 = up0;
            let up1 = load(pixel_ptr, index - 2 * stride + 1);
            let pred1 = predict(left1, up1, northwest1);
            let sample1 = (pred1
                + next_difference(
                    bytes,
                    &mut position,
                    &mut cache,
                    &mut fill,
                    &mut overflow,
                    &mut carry1,
                )) as u16;
            store(pixel_ptr, index + 1, sample1);
            left1 = i32::from(sample1);
            northwest1 = up1;
            x += 2;
        }
    }

    if overflow {
        Err(Error::io("Buffer overflow read in BitStreamer"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;
    use crate::ErrorKind;

    #[test]
    fn rejects_non_mosaic_storage_before_allocating() {
        let mut image = RawImage::new(RawImageType::U16);
        image.set_cpp(2).unwrap();
        image.dimensions = Point::new(2, 2);
        assert_eq!(
            decompress(ByteStream::default(), &mut image)
                .unwrap_err()
                .kind,
            ErrorKind::RawDecoder
        );
        assert!(!image.is_allocated());
    }
}
