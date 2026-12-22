// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed AbstractSamsungDecompressor and SamsungV0/V1/V2.
// Copyright (C) 2009-2010 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2017 Roman Lebedev

use crate::bitstreams::{BitOrder, BitPump};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::Result;

pub(super) fn validate_image(image: &RawImage) -> Result<()> {
    if image.cpp() != 1 || image.data_type() != RawImageType::U16 || image.bpp() != 2 {
        return Err(decoder_error("Unexpected component count / data type"));
    }
    Ok(())
}

fn bad_dimensions(width: i32, height: i32) -> crate::Error {
    decoder_error(format!(
        "Unexpected image dimensions found: ({width}; {height})"
    ))
}

#[inline]
fn signed(pump: &mut BitPump<'_>, length: u8) -> Result<i32> {
    if length == 0 {
        return Ok(0);
    }
    let shift = 32 - length;
    Ok(((pump.get_msb(length)? << shift) as i32) >> shift)
}

pub(super) fn decode_v0(
    image: &mut RawImage,
    offsets: ByteStream<'_>,
    input: Buffer<'_>,
) -> Result<()> {
    let (width, height) = (image.dimensions.x, image.dimensions.y);
    if !(16..=5546).contains(&width) || !(1..=3714).contains(&height) {
        return Err(bad_dimensions(width, height));
    }
    let (width, height) = (width as usize, height as usize);
    let rows = super::slice_rows(offsets, input, height, false)?;
    image.create_data()?;
    let stride = image.pitch() / 2;
    let out = image.u16_storage_mut()?;
    for (y, bytes) in rows.into_iter().enumerate() {
        let mut pump = BitPump::new(bytes, BitOrder::Msb32)?;
        let mut lengths = [if y < 2 { 7i32 } else { 4 }; 4];
        let row = y * stride;
        for x in (0..width).step_by(16) {
            pump.fill(32)?;
            let up = pump.get_no_fill(1)? != 0;
            let mut ops = [0; 4];
            for op in &mut ops {
                *op = pump.get_no_fill(2)?;
            }
            for (length, op) in lengths.iter_mut().zip(ops) {
                *length = match op {
                    1 => *length + 1,
                    2 => *length - 1,
                    3 => pump.get(4)? as i32,
                    _ => *length,
                };
                if !(0..=16).contains(length) {
                    return Err(decoder_error("Samsung V0 bit length out of bounds"));
                }
            }
            if up && (y < 2 || x + 16 >= width) {
                return Err(decoder_error("Invalid Samsung V0 upward prediction"));
            }
            for parity in 0..2 {
                let left = if x == 0 {
                    128
                } else {
                    out[row + x + parity - 2]
                };
                for c in (parity..16).step_by(2) {
                    let diff = signed(&mut pump, lengths[2 * parity + (c >> 3)] as u8)?;
                    if x + c < width {
                        let pred = if up {
                            out[row - (parity + 1) * stride + x + c]
                        } else {
                            left
                        };
                        out[row + x + c] = (i32::from(pred) + diff) as u16;
                    }
                }
            }
        }
    }
    for y in (0..height - 1).step_by(2) {
        for x in (0..width - 1).step_by(2) {
            out.swap(y * stride + x + 1, (y + 1) * stride + x);
        }
    }
    Ok(())
}

const V1_LENGTHS: [(u8, u8); 14] = [
    (3, 4),
    (3, 7),
    (2, 6),
    (2, 5),
    (4, 3),
    (6, 0),
    (7, 9),
    (8, 10),
    (9, 11),
    (10, 12),
    (10, 13),
    (5, 1),
    (4, 8),
    (4, 2),
];

pub(super) fn decode_v1(image: &mut RawImage, input: &[u8], bits: u32) -> Result<()> {
    let (width, height) = (image.dimensions.x, image.dimensions.y);
    if bits != 12 {
        return Err(decoder_error(format!("Unexpected bit per pixel ({bits})")));
    }
    if !(1..=5664).contains(&width)
        || !(1..=3714).contains(&height)
        || width % 32 != 0
        || height % 2 != 0
    {
        return Err(bad_dimensions(width, height));
    }
    image.create_data()?;
    let mut table = [(0, 0); 1024];
    let mut start = 0;
    for (prefix, length) in V1_LENGTHS {
        let end = start + (1024 >> prefix);
        table[start..end].fill((prefix, length));
        start = end;
    }
    let mut pump = BitPump::new(input, BitOrder::Msb)?;
    let stride = image.pitch() / 2;
    let out = image.u16_storage_mut()?;
    for y in 0..height as usize {
        let row = y * stride;
        let mut pred = [0; 2];
        if y >= 2 {
            pred = [
                out[row - 2 * stride].into(),
                out[row - 2 * stride + 1].into(),
            ];
        }
        for x in 0..width as usize {
            pump.fill(23)?;
            let (prefix, length) = table[pump.peek_no_fill(10)? as usize];
            pump.skip_no_fill(prefix)?;
            if length != 0 {
                let value = pump.get_no_fill(length)? as i32;
                pred[x & 1] += if value < 1 << (length - 1) {
                    value + 1 - (1 << length)
                } else {
                    value
                };
            }
            let value = pred[x & 1];
            if !(0..4096).contains(&value) {
                return Err(decoder_error("decoded value out of bounds"));
            }
            out[row + x] = value as u16;
        }
    }
    Ok(())
}

const SKIP: u32 = 1;
const MV: u32 = 2;
const QP: u32 = 4;

pub(super) fn decode_v2(image: &mut RawImage, input: Buffer<'_>, bits: u32) -> Result<()> {
    let mut data = ByteStream::new(input, Endianness::Little);
    let mut header = BitPump::new(data.get_bytes(16)?, BitOrder::Msb32)?;
    header.skip(20)?;
    let depth = header.get(4)? + 1;
    if depth != bits {
        return Err(decoder_error(format!(
            "Bit depth mismatch with container, {depth} vs {bits}"
        )));
    }
    header.skip(8)?;
    let width = header.get(16)? as i32;
    let height = header.get(16)? as i32;
    header.skip(20)?;
    let flags = header.get(4)?;
    if flags > SKIP | MV | QP {
        return Err(decoder_error(format!("Invalid opt flags {flags:x}")));
    }
    header.skip(26)?;
    let initial = header.get(14)? as u16;
    if !(16..=6496).contains(&width) || !(1..=4336).contains(&height) || width % 16 != 0 {
        return Err(bad_dimensions(width, height));
    }
    if image.dimensions.x != width || image.dimensions.y != height {
        return Err(decoder_error(
            "EXIF image dimensions do not match dimensions from raw header",
        ));
    }
    // Line alignment is relative to the start of the entropy data.
    let mut data = data.tail_stream(data.position())?;
    image.create_data()?;
    let stride = image.pitch() / 2;
    let out = image.u16_storage_mut()?;
    for y in 0..height {
        let padding = data.position().next_multiple_of(16) - data.position();
        data.skip(padding)?;
        let mut pump = BitPump::new(data.remaining_bytes(), BitOrder::Msb32)?;
        let mut line = V2Line {
            flags,
            depth,
            initial,
            motion: 7,
            scale: 0,
            lengths: [[if y < 2 { 7 } else { 4 }; 2]; 3],
        };
        let row = y as usize * stride;
        for x in (0..width).step_by(16) {
            let base = line.baseline(&mut pump, out, stride, width, y, x)?;
            let lengths = line.difference_lengths(&mut pump, y)?;
            let pixels = out[row + x as usize..].first_chunk_mut::<16>().unwrap();
            let pairs = pixels.as_chunks_mut::<2>().0;
            let base = base.as_chunks::<2>().0;
            let parity = y as usize & 1;
            let scale = line.scale * 2 + 1;
            let max_value = (1 << depth) - 1;
            let (first, second) = lengths.split_at(2);
            for (lane, lengths) in [(parity, first), (parity ^ 1, second)] {
                for ((dest, reference), &length) in pairs
                    .chunks_exact_mut(4)
                    .zip(base.chunks_exact(4))
                    .zip(lengths)
                {
                    if length == 0 {
                        for (pixel, base) in dest.iter_mut().zip(reference) {
                            pixel[lane] =
                                (i32::from(base[lane]) + line.scale).clamp(0, max_value) as u16;
                        }
                    } else if length <= 16 {
                        let shift = 32 - length;
                        for (out, bases) in dest
                            .as_chunks_mut::<2>()
                            .0
                            .iter_mut()
                            .zip(reference.as_chunks::<2>().0)
                        {
                            pump.fill_huffman_msb32()?;
                            let (first, second) = pump.get_filled_msb_pair(length, length);
                            let a = ((first << shift) as i32) >> shift;
                            let b = ((second << shift) as i32) >> shift;
                            out[0][lane] = (i32::from(bases[0][lane]) + a * scale + line.scale)
                                .clamp(0, max_value)
                                as u16;
                            out[1][lane] = (i32::from(bases[1][lane]) + b * scale + line.scale)
                                .clamp(0, max_value)
                                as u16;
                        }
                    } else {
                        for (pixel, base) in dest.iter_mut().zip(reference) {
                            let diff = signed(&mut pump, length)?;
                            pixel[lane] = (i32::from(base[lane]) + diff * scale + line.scale)
                                .clamp(0, max_value)
                                as u16;
                        }
                    }
                }
            }
        }
        data.skip(pump.stream_position() as u32)?;
    }
    Ok(())
}

struct V2Line {
    flags: u32,
    depth: u32,
    initial: u16,
    motion: usize,
    scale: i32,
    lengths: [[u8; 2]; 3],
}

impl V2Line {
    fn baseline(
        &mut self,
        pump: &mut BitPump<'_>,
        out: &[u16],
        stride: usize,
        width: i32,
        row: i32,
        col: i32,
    ) -> Result<[u16; 16]> {
        if self.flags & QP == 0 && col % 64 == 0 {
            self.scale = match pump.get(2)? {
                0 => self.scale,
                1 => self.scale - 2,
                2 => self.scale + 2,
                _ => pump.get(12)? as i32,
            };
        }
        if self.flags & MV != 0 {
            self.motion = if pump.get(1)? != 0 { 3 } else { 7 };
        } else if pump.get(1)? == 0 {
            self.motion = pump.get(3)? as usize;
        }
        if self.motion == 7 {
            if col == 0 {
                return Ok([self.initial; 16]);
            }
            let left = row as usize * stride + col as usize - 2;
            return Ok(std::array::from_fn(|i| out[left + (i & 1)]));
        }
        if row < 2 {
            return Err(decoder_error(
                "At start of image and motion isn't 7. File corrupted?",
            ));
        }
        let slide = [-4, -2, -2, 0, 0, 2, 4][self.motion];
        let average = matches!(self.motion, 2 | 4);
        // Both samples of an output pair reference the same column, on
        // different preceding rows. Row parity selects their order.
        let start = col + slide + 1 - (row & 1);
        let count = 15 + 2 * i32::from(average);
        if start < 0 || start + count > width {
            return Err(decoder_error(
                "Samsung V2 motion references a pixel outside the row",
            ));
        }
        let previous = |distance| {
            let offset = (row - distance) as usize * stride + start as usize;
            &out[offset..offset + count as usize]
        };
        let before = previous(1);
        let above = previous(2);
        let (even, odd) = if row & 1 == 0 {
            (before, above)
        } else {
            (above, before)
        };
        let mut base = [0; 16];
        for (i, pair) in base.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let x = 2 * i;
            *pair = if average {
                [
                    (u32::from(even[x]) + u32::from(even[x + 2])).div_ceil(2) as u16,
                    (u32::from(odd[x]) + u32::from(odd[x + 2])).div_ceil(2) as u16,
                ]
            } else {
                [even[x], odd[x]]
            };
        }
        Ok(base)
    }

    fn difference_lengths(&mut self, pump: &mut BitPump<'_>, row: i32) -> Result<[u8; 4]> {
        if self.flags & SKIP == 0 && pump.get(1)? != 0 {
            return Ok([0; 4]);
        }
        let mut flags = [0; 4];
        for flag in &mut flags {
            *flag = pump.get(2)?;
        }
        let mut result = [0; 4];
        for (i, (length, flag)) in result.iter_mut().zip(flags).enumerate() {
            let color = if row & 1 != 0 {
                i >> 1
            } else {
                ((i >> 1) + 2) % 3
            };
            let [old, recent] = self.lengths[color];
            *length = match flag {
                0 => old,
                1 => old + 1,
                2 => old
                    .checked_sub(1)
                    .ok_or_else(|| decoder_error("Difference bits underflow. File corrupted?"))?,
                _ => pump.get(4)? as u8,
            };
            self.lengths[color] = [recent, *length];
            if u32::from(*length) > self.depth + 1 {
                return Err(decoder_error(format!(
                    "Too many difference bits ({}). File corrupted?",
                    *length
                )));
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;
    use crate::bitstreams::BitWriter;

    #[test]
    fn v0_swaps_cfa_samples_and_consumes_an_incomplete_block() {
        let encode = |even, odd| {
            let mut bits = BitWriter::new(BitOrder::Msb32);
            bits.put(0xff, 9).unwrap(); // Horizontal with four explicit lengths.
            bits.put(0x2222, 16).unwrap();
            for block in 0..2 {
                if block != 0 {
                    bits.put(0, 9).unwrap();
                }
                for diff in [even; 8].into_iter().chain([odd; 8]) {
                    bits.put(diff, 2).unwrap();
                }
            }
            bits.finish()
        };
        let mut strip = encode(1, 3);
        let mut offsets = vec![0; 4];
        offsets.extend((strip.len() as u32).to_le_bytes());
        strip.extend(encode(0, 1));
        let offsets = ByteStream::new(Buffer::new(&offsets).unwrap(), Endianness::Little);
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(17, 2);
        decode_v0(&mut image, offsets, Buffer::new(&strip).unwrap()).unwrap();
        let first = image.u16_row(0, false).unwrap();
        let second = image.u16_row(1, false).unwrap();
        assert_eq!(&first[..16], [129, 128].repeat(8));
        assert_eq!(&second[..16], [127, 129].repeat(8));
        assert_eq!([first[16], second[16]], [130, 128]);
    }

    #[test]
    fn v1_extends_signed_differences_and_uses_the_first_pixels_two_rows_above() {
        let mut input = BitWriter::new(BitOrder::Msb);
        for _ in 0..4 {
            input.put(0b000_1000, 7).unwrap();
            input.put(0b000_1001, 7).unwrap();
            input.put(0b11011_0, 6).unwrap();
            input.put(0b1111_01, 6).unwrap();
            for _ in 4..32 {
                input.put(0b110100, 6).unwrap();
            }
        }
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(32, 4);
        decode_v1(&mut image, &input.finish(), 12).unwrap();
        assert_eq!(&image.u16_row(0, false).unwrap()[..6], [8, 9, 7, 7, 7, 7]);
        assert_eq!(
            &image.u16_row(2, false).unwrap()[..6],
            [16, 18, 15, 16, 15, 16]
        );
    }
}
