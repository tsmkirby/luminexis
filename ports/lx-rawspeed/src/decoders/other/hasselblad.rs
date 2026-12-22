// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/{HasselbladLJpegDecoder,HasselbladDecompressor}.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017 Axel Waggershauser
// Copyright (C) 2023 Roman Lebedev

use crate::bitstreams::{BitOrder, BitPump};
use crate::codes::DecodeMode;
use crate::common::RawImage;
use crate::decoders::decoder_error;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::ljpeg::{self, JpegMarker};
use crate::Result;

pub(super) fn decode(data: Buffer<'_>, image: &mut RawImage) -> Result<()> {
    let input = ByteStream::new(data, Endianness::Little);
    image.create_data()?;
    // Hasselblad allows an implicit EOI after the first complete scan.
    ljpeg::decode_markers(
        input,
        image,
        DecodeMode::Value,
        true,
        |scan, data, image| {
            if scan.restart_mcus != 0 {
                return Err(decoder_error("Non-zero restart interval not supported."));
            }
            if scan.frame.size != image.dimensions {
                return Err(decoder_error("LJPEG frame does not match EXIF dimensions"));
            }
            let table = scan.table(0)?.huffman_lut();
            validate_difference_lengths(input, scan.frame.components[0].table)?;
            let mut pump = BitPump::new(data, BitOrder::Msb32)?;
            let initial = i32::from(scan.initial_predictor());
            let width = image.dimensions.x as usize;
            let height = image.dimensions.y as usize;
            let stride = image.pitch() / 2;
            let pixels = image.u16_storage_mut()?;
            for y in 0..height {
                let mut first = initial;
                let mut second = initial;
                let row = &mut pixels[y * stride..y * stride + width];
                for pair in row.as_chunks_mut::<2>().0 {
                    pump.fill_huffman_msb32_wide()?;
                    let first_len = table.decode_cached(&mut pump)? as u8;
                    if pump.fill_level() < 32 {
                        pump.fill_huffman_msb32()?;
                    }
                    let second_len = table.decode_cached(&mut pump)? as u8;
                    let bits = first_len + second_len;
                    if bits != 0 {
                        pump.fill_32()?;
                        let (a, b) = pump.get_filled_msb_pair(first_len, second_len);
                        first += difference(a as i32, first_len);
                        second += difference(b as i32, second_len);
                    }
                    *pair = [first as u16, second as u16];
                }
            }
            Ok(pump.stream_position() as u32)
        },
    )
}

// Value-mode prefix decoders accept arbitrary symbols. In this scan, only
// the first component's table must contain valid difference lengths.
fn validate_difference_lengths(mut input: ByteStream<'_>, selected: usize) -> Result<()> {
    input.set_byte_order(Endianness::Big);
    input.skip(2)?;
    loop {
        let marker = JpegMarker::advance(&mut input, true)?;
        if marker == JpegMarker::SOS {
            return Err(decoder_error("Missing Hasselblad Huffman table"));
        }
        let length = u32::from(input.get::<u16>()?);
        let mut segment = input.get_stream(length - 2)?;
        if marker != JpegMarker::DHT {
            continue;
        }
        while segment.remaining() != 0 {
            let table = usize::from(segment.get::<u8>()? & 15);
            let count = segment.get_bytes(16)?.iter().map(|&n| u32::from(n)).sum();
            let symbols = segment.get_bytes(count)?;
            if table == selected {
                if let Some(len) = symbols.iter().find(|&&len| len > 16) {
                    return Err(decoder_error(format!(
                        "Corrupt Huffman code: difference length {len} longer than 16"
                    )));
                }
                return Ok(());
            }
        }
    }
}

#[inline]
fn difference(value: i32, len: u8) -> i32 {
    let limit = 1 << len;
    if value == 65535 {
        -32768
    } else {
        value - if value * 2 < limit { limit - 1 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;
    use crate::common::RawImageType;

    #[test]
    fn paired_differences_reset_each_row_and_accept_implicit_eoi() {
        let bytes = [
            0xff, 0xd8, 0xff, 0xc4, 0, 23, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
            2, 16, 0xff, 0xc3, 0, 11, 16, 0, 2, 0, 4, 1, 1, 0x11, 0, 0xff, 0xda, 0, 8, 1, 1, 0x10,
            8, 0, 0, 0xf9, 0xff, 0xe7, 0xb4, 0, 0, 0, 0xd0,
        ];
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(4, 2);
        decode(Buffer::new(&bytes).unwrap(), &mut image).unwrap();
        assert_eq!(
            &image.u16_row(0, false).unwrap()[..4],
            &[32769, 32765, 1, 32765]
        );
        assert_eq!(
            &image.u16_row(1, false).unwrap()[..4],
            &[32768, 32768, 32769, 32767]
        );
    }
}
