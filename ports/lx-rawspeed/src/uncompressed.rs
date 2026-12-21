// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/UncompressedDecompressor and common/FloatingPoint.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::adt::Rectangle;
use crate::bitstreams::{BitOrder, BitPump};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::{ByteStream, Endianness};
use crate::{Error, Result};

pub struct Uncompressed<'a, 'image> {
    input: ByteStream<'a>,
    image: &'image mut RawImage,
    tile: Rectangle,
    pitch: u32,
    bits: u8,
    order: BitOrder,
    skip: u32,
}

impl<'a, 'image> Uncompressed<'a, 'image> {
    pub fn new(
        mut input: ByteStream<'a>,
        image: &'image mut RawImage,
        tile: Rectangle,
        pitch: i32,
        bits: u8,
        order: BitOrder,
    ) -> Result<Self> {
        let total = (tile.dimensions.y as u32)
            .checked_mul(pitch as u32)
            .ok_or_else(|| Error::io("Integer overflow when calculating stream length"))?;
        let input = input.get_stream(total)?;
        if !tile.dimensions.has_positive_area() {
            return Err(decoder_error("Empty tile."));
        }
        if pitch < 1 {
            return Err(decoder_error("Input pitch is non-positive"));
        }
        if order == BitOrder::Jpeg {
            return Err(decoder_error("JPEG bit order not supported."));
        }
        let cpp = image.cpp();
        if !(1..=3).contains(&cpp) {
            return Err(decoder_error(format!(
                "Unsupported number of components per pixel: {cpp}"
            )));
        }
        if !(1..=32).contains(&bits) || (bits > 16 && image.data_type() == RawImageType::U16) {
            return Err(decoder_error("Unsupported bit depth"));
        }
        let width = tile.dimensions.x as u64;
        let pixel_bits = width * cpp as u64 * u64::from(bits);
        if !pixel_bits.is_multiple_of(8) {
            return Err(decoder_error(format!("Bad combination of cpp ({cpp}), bps ({bits}) and width ({width}), the pitch is {pixel_bits} bits, which is not a multiple of 8 (1 byte)")));
        }
        let pixel_bytes = pixel_bits / 8;
        if (pitch as u64) < pixel_bytes {
            return Err(decoder_error(
                "Specified pitch is smaller than minimally-required pitch",
            ));
        }
        if tile.position.y < 0 || tile.position.y > image.dimensions.y {
            return Err(decoder_error("Invalid y offset"));
        }
        if tile.position.x < 0
            || i64::from(tile.position.x) + i64::from(tile.dimensions.x)
                > i64::from(image.dimensions.x)
        {
            return Err(decoder_error("Invalid x offset"));
        }
        Ok(Self {
            input,
            image,
            tile,
            pitch: pitch as u32,
            bits,
            order,
            skip: pitch as u32 - pixel_bytes as u32,
        })
    }

    pub fn read(&mut self) -> Result<()> {
        let y = self.tile.position.y as usize;
        let rows = (self.image.dimensions.y as usize - y).min(self.tile.dimensions.y as usize);
        let cpp = self.image.cpp();
        let width = self.tile.dimensions.x as usize * cpp;
        let offset_x = self.tile.position.x as usize;
        if self.image.data_type() == RawImageType::F32 {
            if self.bits == 32 {
                for row in y..y + rows {
                    let bytes = self.input.get_bytes(self.pitch)?;
                    let start = offset_x * cpp;
                    let out = &mut self.image.f32_row_mut(row, false)?[start..start + width];
                    for (sample, bytes) in out.iter_mut().zip(bytes.as_chunks::<4>().0) {
                        *sample = f32::from_le_bytes(*bytes);
                    }
                }
                return Ok(());
            }
            if !matches!(self.bits, 16 | 24) || !matches!(self.order, BitOrder::Msb | BitOrder::Lsb)
            {
                return Err(decoder_error(format!(
                    "Unsupported floating-point input bitwidth/bit packing: {} / {}",
                    self.bits, self.order as u8
                )));
            }
            let mut pump = BitPump::new(self.input.remaining_bytes(), self.order)?;
            for row in y..y + rows {
                // RawSpeed's packed-float path uses an offset in samples.
                let out = &mut self.image.f32_row_mut(row, false)?[offset_x..offset_x + width];
                for sample in out {
                    let bits = pump.get(self.bits)?;
                    *sample = f32::from_bits(extend_float(bits, self.bits));
                }
                pump.skip(8 * self.skip as usize)?;
            }
        } else if self.bits == 16 && self.order == BitOrder::Lsb {
            for row in y..y + rows {
                let bytes = self.input.get_bytes(self.pitch)?;
                let start = offset_x * cpp;
                let out = &mut self.image.u16_row_mut(row, false)?[start..start + width];
                for (sample, bytes) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
                    *sample = u16::from_le_bytes(*bytes);
                }
            }
        } else if matches!(self.order, BitOrder::Msb | BitOrder::Lsb)
            && (matches!(self.bits, 8 | 10 | 12 | 14)
                || self.bits == 16 && self.order == BitOrder::Msb)
        {
            let input = self.input.remaining_bytes();
            if input.len() < 4 {
                return Err(Error::io("Bit stream size is smaller than MaxProcessBytes"));
            }
            // Packed byte rows have no shared bit or predictor state. Use
            // disjoint output bands for large full-width allocations.
            if width * rows >= 1_048_576
                && offset_x == 0
                && width == self.image.dimensions.x as usize * cpp
                && self.image.is_allocated()
                && self.image.dimensions == self.image.uncropped_dimensions()
            {
                let workers = crate::decoders::worker_count(rows);
                if workers > 1 {
                    let stride = self.image.pitch() / 2;
                    let input_pitch = self.pitch as usize;
                    let output =
                        &mut self.image.u16_storage_mut()?[y * stride..(y + rows) * stride];
                    let input = &input[..rows * input_pitch];
                    let rows_per_worker = rows.div_ceil(workers);
                    let bits = self.bits;
                    let order = self.order;
                    std::thread::scope(|scope| {
                        for (source, destination) in input
                            .chunks(rows_per_worker * input_pitch)
                            .zip(output.chunks_mut(rows_per_worker * stride))
                        {
                            scope.spawn(move || {
                                for (bytes, row) in source
                                    .chunks_exact(input_pitch)
                                    .zip(destination.chunks_exact_mut(stride))
                                {
                                    unpack_row(bits, order, bytes, &mut row[..width]);
                                }
                            });
                        }
                    });
                    return Ok(());
                }
            }
            for (row, bytes) in (y..y + rows).zip(input.chunks_exact(self.pitch as usize)) {
                // Match the packed-integer branch's upstream column-zero origin.
                let output = &mut self.image.u16_row_mut(row, false)?[..width];
                unpack_row(self.bits, self.order, bytes, output);
            }
        } else {
            let mut pump = BitPump::new(self.input.remaining_bytes(), self.order)?;
            for row in y..y + rows {
                // The packed-integer branch starts at column zero upstream.
                for sample in &mut self.image.u16_row_mut(row, false)?[..width] {
                    *sample = pump.get(self.bits)? as u16;
                }
                pump.skip(8 * self.skip as usize)?;
            }
        }
        Ok(())
    }

    pub fn decode_8bit(&mut self, uncorrected: bool) -> Result<()> {
        let (width, height) = self.tile_size();
        let mut random = 0;
        for (y, row) in self.packed_rows(width, height)?.enumerate() {
            for (x, &value) in row.iter().enumerate() {
                let mut value = u16::from(value);
                if !uncorrected {
                    if let Some(table) = &self.image.lookup {
                        value = table.lookup(value, &mut random);
                    }
                }
                self.image.u16_row_mut(y, false)?[x] = value;
            }
        }
        Ok(())
    }

    pub fn decode_12bit_with_control(&mut self, order: Endianness) -> Result<()> {
        let (width, height) = self.tile_size();
        if width % 2 != 0 {
            return Err(Error::io("Bad image width"));
        }
        let little = little_endian(order)?;
        let pitch = 3 * width / 2 + (width + 2) / 10;
        for (y, row) in self.packed_rows(pitch, height)?.enumerate() {
            let out = self.image.u16_row_mut(y, false)?;
            for (pair, samples) in out[..width as usize]
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .enumerate()
            {
                let index = 3 * pair + pair / 5;
                let [a, b, c] = row[index..index + 3].try_into().unwrap();
                let (a, b, c) = (u16::from(a), u16::from(b), u16::from(c));
                *samples.first_mut().unwrap() = if little {
                    ((b & 15) << 8) | a
                } else {
                    (a << 4) | (b >> 4)
                };
                samples[1] = if little {
                    (c << 4) | (b >> 4)
                } else {
                    ((b & 15) << 8) | c
                };
            }
        }
        self.input.skip(self.input.remaining())?;
        Ok(())
    }

    pub fn decode_12bit_left_aligned(&mut self, order: Endianness) -> Result<()> {
        let (width, height) = self.tile_size();
        let little = little_endian(order)?;
        for (y, row) in self.packed_rows(2 * width, height)?.enumerate() {
            let out = self.image.u16_row_mut(y, false)?;
            for (sample, pair) in out[..width as usize].iter_mut().zip(row.as_chunks::<2>().0) {
                let bytes = *pair;
                *sample = if little {
                    u16::from_le_bytes(bytes)
                } else {
                    u16::from_be_bytes(bytes)
                } >> 4;
            }
        }
        Ok(())
    }

    fn tile_size(&self) -> (u32, u32) {
        (self.tile.dimensions.x as u32, self.tile.dimensions.y as u32)
    }

    fn packed_rows(&mut self, pitch: u32, height: u32) -> Result<std::slice::ChunksExact<'a, u8>> {
        let rows = self.input.remaining() / pitch;
        if rows == 0 {
            return Err(Error::io(
                "Not enough data to decode a single line. Image file truncated.",
            ));
        }
        if rows < height {
            return Err(Error::new(
                crate::ErrorKind::Io,
                format!("Image truncated, only {rows} of {height} lines found"),
            ));
        }
        Ok(self
            .input
            .get_bytes(pitch * height)?
            .chunks_exact(pitch as usize))
    }
}

fn unpack_row(bits: u8, order: BitOrder, bytes: &[u8], output: &mut [u16]) {
    match (bits, order) {
        (8, _) => {
            for (sample, &byte) in output.iter_mut().zip(bytes) {
                *sample = u16::from(byte);
            }
        }
        (10, BitOrder::Msb) => unpack_four::<10, 5, true>(bytes, output),
        (10, BitOrder::Lsb) => unpack_four::<10, 5, false>(bytes, output),
        (12, BitOrder::Msb) => {
            for (samples, &[a, b, c]) in output
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(bytes.as_chunks::<3>().0)
            {
                *samples = [
                    u16::from(a) << 4 | u16::from(b >> 4),
                    u16::from(b & 15) << 8 | u16::from(c),
                ];
            }
        }
        (12, BitOrder::Lsb) => {
            for (samples, &[a, b, c]) in output
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(bytes.as_chunks::<3>().0)
            {
                *samples = [
                    u16::from(b & 15) << 8 | u16::from(a),
                    u16::from(c) << 4 | u16::from(b >> 4),
                ];
            }
        }
        (14, BitOrder::Msb) => unpack_four::<14, 7, true>(bytes, output),
        (14, BitOrder::Lsb) => unpack_four::<14, 7, false>(bytes, output),
        (16, BitOrder::Msb) => {
            for (sample, pair) in output.iter_mut().zip(bytes.as_chunks::<2>().0) {
                *sample = u16::from_be_bytes(*pair);
            }
        }
        _ => unreachable!(),
    }
}

#[inline]
fn unpack_four<const BITS: usize, const BYTES: usize, const MSB: bool>(
    bytes: &[u8],
    output: &mut [u16],
) {
    let mask = (1 << BITS) - 1;
    for (samples, group) in output
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(bytes.as_chunks::<BYTES>().0)
    {
        let mut word = [0; 8];
        let bits = if MSB {
            word[8 - BYTES..].copy_from_slice(group);
            u64::from_be_bytes(word)
        } else {
            word[..BYTES].copy_from_slice(group);
            u64::from_le_bytes(word)
        };
        *samples = std::array::from_fn(|i| {
            let shift = BITS * if MSB { 3 - i } else { i };
            ((bits >> shift) & mask) as u16
        });
    }
}

fn little_endian(order: Endianness) -> Result<bool> {
    match order {
        Endianness::Little => Ok(true),
        Endianness::Big => Ok(false),
        Endianness::Unknown => Err(Error::io("Unknown byte order")),
    }
}

pub fn extend_float(bits: u32, width: u8) -> u32 {
    let (fraction_size, exponent_size, bias) = match width {
        16 => (10, 5, 15),
        24 => (16, 7, 63),
        _ => return bits,
    };
    let sign = ((bits >> (width - 1)) & 1) << 31;
    let exponent_mask = (1 << exponent_size) - 1;
    let exponent = (bits >> fraction_size) & exponent_mask;
    let fraction = (bits & ((1 << fraction_size) - 1)) << (23 - fraction_size);
    let (exponent, fraction) = match (exponent, fraction) {
        (0, 0) => (0, 0),
        (0, fraction) => {
            let shift = fraction.leading_zeros() - 8;
            (
                1 + 127 - bias - shift,
                (fraction << shift) & ((1 << 23) - 1),
            )
        }
        (e, fraction) if e == exponent_mask => (255, fraction),
        (e, fraction) => (e + 127 - bias, fraction),
    };
    sign | (exponent << 23) | fraction
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;
    use crate::bitstreams::BitWriter;
    use crate::io::Buffer;

    #[test]
    fn integer_packing_skips_row_padding_in_all_orders() {
        for order in [
            BitOrder::Lsb,
            BitOrder::Msb,
            BitOrder::Msb16,
            BitOrder::Msb32,
        ] {
            let mut writer = BitWriter::new(order);
            for row in [[1, 0xabc], [0x123, 0xfff]] {
                for value in row {
                    writer.put(value, 12).unwrap();
                }
                writer.put(0xff, 8).unwrap();
            }
            let bytes = writer.finish();
            let stream = ByteStream::new(Buffer::new(&bytes).unwrap(), Endianness::Little);
            let mut image = RawImage::new(RawImageType::U16);
            image.dimensions = Point::new(2, 2);
            image.create_data().unwrap();
            let tile = Rectangle::new(Point::default(), image.dimensions);
            Uncompressed::new(stream, &mut image, tile, 4, 12, order)
                .unwrap()
                .read()
                .unwrap();
            assert_eq!(image.u16_row(0, false).unwrap(), [1, 0xabc]);
            assert_eq!(image.u16_row(1, false).unwrap(), [0x123, 0xfff]);
        }
    }

    #[test]
    fn ten_and_fourteen_bit_rows_keep_samples_and_skip_padding() {
        for (bits, pitch) in [(10, 6), (14, 8)] {
            let rows = [
                [1, 0x12, 0x2a, 1 << (bits - 1)],
                [0, 1, (1 << bits) - 1, 0x24],
            ];
            for order in [BitOrder::Lsb, BitOrder::Msb] {
                let mut writer = BitWriter::new(order);
                for row in rows {
                    for value in row {
                        writer.put(u32::from(value), bits).unwrap();
                    }
                    writer.put(0xff, 8).unwrap();
                }
                let bytes = writer.finish();
                let stream = ByteStream::new(Buffer::new(&bytes).unwrap(), Endianness::Little);
                let mut image = RawImage::new(RawImageType::U16);
                image.dimensions = Point::new(4, 2);
                image.create_data().unwrap();
                let tile = Rectangle::new(Point::default(), image.dimensions);
                Uncompressed::new(stream, &mut image, tile, pitch, bits, order)
                    .unwrap()
                    .read()
                    .unwrap();
                for (y, row) in rows.iter().enumerate() {
                    assert_eq!(image.u16_row(y, false).unwrap(), row);
                }
            }
        }
    }

    #[test]
    fn narrow_floats_keep_subnormal_sign_and_nan_payload_bits() {
        assert_eq!(extend_float(1, 16), 0x33800000);
        assert_eq!(extend_float(1, 24), 0x18800000);
        assert_eq!(extend_float(0x8000, 16), 0x80000000);
        assert_eq!(extend_float(0xff1234, 24), 0xff891a00);
    }
}
