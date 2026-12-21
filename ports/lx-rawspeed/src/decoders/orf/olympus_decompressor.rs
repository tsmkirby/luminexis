// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/OlympusDecompressor.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2017-2024 Roman Lebedev

use crate::bitstreams::{BitOrder, BitPump};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::ByteStream;
use crate::Result;

#[derive(Clone, Copy, Default)]
struct DifferenceDecoder {
    magnitude: i32,
    correction: i32,
    small_count: i32,
}

impl DifferenceDecoder {
    fn difference(&mut self, bits: &mut BitPump<'_>) -> Result<i32> {
        bits.fill_32()?;
        // Large magnitudes reset small_count, so widths above 14 always lose
        // two bits here. The escape always has a positive high-bit count.
        let bias = if self.small_count < 3 { 2 } else { 0 };
        let active = u16::BITS - (self.magnitude as u16).leading_zeros();
        let low_count = (active as i32 - bias).max(2 + bias) as u8;

        let prefix = bits.peek_filled_msb(15);
        let sign = -((prefix >> 14) as i32);
        let low = ((prefix >> 12) & 3) as i32;
        let zeros = ((prefix & 4095) as u16).leading_zeros() as u8 - 4;
        let high = if zeros != 12 {
            bits.skip_filled_msb(zeros + 4);
            u32::from(zeros)
        } else {
            bits.skip_filled_msb(15);
            let high_count = 15 - low_count;
            let high = bits.peek_filled_msb(high_count);
            bits.skip_filled_msb(1 + high_count);
            high
        };
        let remainder = bits.peek_filled_msb(low_count);
        bits.skip_filled_msb(low_count);
        self.magnitude = ((high << low_count) | remainder) as i32;
        let diff = (self.magnitude ^ sign) + self.correction;
        self.correction = (diff * 3 + self.correction) >> 5;
        self.small_count = if self.magnitude > 16 {
            0
        } else {
            self.small_count + 1
        };
        Ok((diff * 4) | low)
    }
}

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
    let mut bits = BitPump::new(input.remaining_bytes(), BitOrder::Msb)?;
    let width = dim.x as usize;
    let stride = image.pitch() / 2;
    // Each CFA lane depends on samples two columns and two rows back.
    let pixels = image.u16_storage_mut()?;
    for row in pixels.chunks_exact_mut(stride).take(2) {
        let mut carry = [DifferenceDecoder::default(); 2];
        let mut left = [0i32; 2];
        for pair in row[..width].as_chunks_mut::<2>().0 {
            for c in 0..2 {
                pair[c] = (left[c] + carry[c].difference(&mut bits)?) as u16;
                left[c] = i32::from(pair[c]);
            }
        }
    }
    for y in 2..dim.y as usize {
        let (previous, current) = pixels.split_at_mut(y * stride);
        let above = &previous[(y - 2) * stride..][..width];
        let row = &mut current[..width];
        let mut carry = [DifferenceDecoder::default(); 2];
        let mut left = [0i32; 2];
        let mut northwest = [0i32; 2];
        for (group, (pair, above_pair)) in row
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(above.as_chunks::<2>().0)
            .enumerate()
        {
            for c in 0..2 {
                let up = i32::from(above_pair[c]);
                let pred = if group == 0 {
                    up
                } else {
                    predict(left[c], up, northwest[c])
                };
                pair[c] = (pred + carry[c].difference(&mut bits)?) as u16;
                left[c] = i32::from(pair[c]);
                northwest[c] = up;
            }
        }
    }
    Ok(())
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
