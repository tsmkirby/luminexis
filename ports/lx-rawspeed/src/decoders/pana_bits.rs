// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from RawSpeed's PanasonicV4 through PanasonicV7 decompressors.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014 Pedro Côrte-Real
// Copyright (C) 2017-2020 Roman Lebedev
// Copyright (C) 2018 Alexey Danilchenko and Stefan Hoffmeister
// Copyright (C) 2019, 2022 LibRaw LLC
// Copyright (C) 2022 Jordan Neumeyer

use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::{Error, Result};

const PACKET_BYTES: usize = 16;
const SECTION_BYTES: usize = 0x4000;
pub(super) const SPLIT: usize = 0x1ff8;

fn dimensions(image: &RawImage, packet_pixels: usize) -> Result<(usize, usize)> {
    if image.cpp() != 1 || image.data_type() != RawImageType::U16 {
        return Err(decoder_error("Unexpected component count / data type"));
    }
    let dim = image.dimensions;
    if !dim.has_positive_area() || dim.x as usize % packet_pixels != 0 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({}; {})",
            dim.x, dim.y
        )));
    }
    Ok((dim.x as usize, dim.y as usize))
}

fn decode_image_rows<T: Send>(
    image: &mut RawImage,
    decode: impl Fn(usize, &mut [u16]) -> T + Sync,
) -> Result<Vec<T>> {
    let width = image.dimensions.x as usize;
    let height = image.dimensions.y as usize;
    let stride = image.pitch() / 2;
    let workers = crate::decoders::worker_count(height);
    let output = image.u16_storage_mut()?;
    let decode = &decode;
    let decode_batch = |start, batch: &mut [u16]| {
        batch
            .chunks_exact_mut(stride)
            .enumerate()
            .map(|(row, pixels)| decode(start + row, &mut pixels[..width]))
            .collect::<Vec<_>>()
    };
    if workers == 1 {
        return Ok(decode_batch(0, output));
    }
    let rows_per_worker = height.div_ceil(workers);
    let mut batches: Vec<_> = output.chunks_mut(rows_per_worker * stride).collect();
    Ok(crate::pool::map_mut(&mut batches, workers, |index, batch| {
        decode_batch(index * rows_per_worker, batch)
    })
    .into_iter()
    .flatten()
    .collect())
}

fn linearize_sections(data: &[u8], split: usize) -> std::borrow::Cow<'_, [u8]> {
    if split == 0 {
        return std::borrow::Cow::Borrowed(data);
    }
    let mut linear = vec![0; data.len()];
    for (source, destination) in data
        .chunks_exact(SECTION_BYTES)
        .zip(linear.chunks_exact_mut(SECTION_BYTES))
    {
        destination[..SECTION_BYTES - split].copy_from_slice(&source[split..]);
        destination[SECTION_BYTES - split..].copy_from_slice(&source[..split]);
    }
    std::borrow::Cow::Owned(linear)
}

fn packet_at(data: &[u8], index: usize) -> &[u8] {
    let start = index * PACKET_BYTES;
    &data[start..start + PACKET_BYTES]
}

pub(super) fn v4(image: &mut RawImage, data: &[u8], split: usize, zero_is_bad: bool) -> Result<()> {
    if zero_is_bad {
        v4_decode::<true>(image, data, split)
    } else {
        v4_decode::<false>(image, data, split)
    }
}

fn v4_decode<const ZERO_IS_BAD: bool>(
    image: &mut RawImage,
    data: &[u8],
    split: usize,
) -> Result<()> {
    const PIXELS: usize = 14;
    let (width, height) = dimensions(image, PIXELS)?;
    let bytes = width * height / PIXELS * PACKET_BYTES;
    let required = if split == 0 {
        bytes
    } else {
        bytes.next_multiple_of(SECTION_BYTES)
    };
    let input = data
        .get(..required)
        .ok_or_else(|| Error::io("Truncated Panasonic V4 data"))?;
    image.create_data()?;
    let height = image.dimensions.y as usize;
    let stride = image.pitch() / 2;
    let packets_per_row = width / PIXELS;
    let workers = crate::decoders::worker_count(height);
    let output = image.u16_storage_mut()?;
    let decode_batch = |start: usize, batch: &mut [u16]| {
        let mut zeros = Vec::new();
        for (row, samples) in batch.chunks_exact_mut(stride).enumerate() {
            let y = start + row;
            for (column, out) in samples[..width].chunks_exact_mut(PIXELS).enumerate() {
                v4_packet(load_packet(input, y * packets_per_row + column, split), out);
                if ZERO_IS_BAD {
                    for (pixel, &sample) in out.iter().enumerate() {
                        if sample == 0 {
                            zeros.push(((y as u32) << 16) | (column * PIXELS + pixel) as u32);
                        }
                    }
                }
            }
        }
        zeros
    };
    let zeros = if workers == 1 {
        decode_batch(0, output)
    } else {
        let rows_per_worker = height.div_ceil(workers);
        let mut batches: Vec<_> = output.chunks_mut(rows_per_worker * stride).collect();
        crate::pool::map_mut(&mut batches, workers, |index, batch| {
            decode_batch(index * rows_per_worker, batch)
        })
        .into_iter()
        .flatten()
        .collect()
    };
    image.bad_pixel_positions.extend(zeros);
    Ok(())
}

#[inline(always)]
fn load_packet(data: &[u8], index: usize, split: usize) -> u128 {
    let start = index * PACKET_BYTES;
    if split == 0 {
        return load_u128(data, start);
    }
    let section = start / SECTION_BYTES * SECTION_BYTES;
    let physical = (start % SECTION_BYTES + split) % SECTION_BYTES;
    if physical + PACKET_BYTES <= SECTION_BYTES {
        return load_u128(data, section + physical);
    }
    let first = SECTION_BYTES - physical;
    let mut packet = [0; PACKET_BYTES];
    packet[..first].copy_from_slice(&data[section + physical..section + SECTION_BYTES]);
    packet[first..].copy_from_slice(&data[section..section + PACKET_BYTES - first]);
    u128::from_le_bytes(packet)
}

#[inline(always)]
fn load_u128(data: &[u8], start: usize) -> u128 {
    #[allow(unsafe_code)]
    unsafe {
        u128::from_le(data.as_ptr().add(start).cast::<u128>().read_unaligned())
    }
}

#[inline(always)]
fn v4_packet(mut bits: u128, output: &mut [u16]) {
    // The upstream byte index XOR walks each 16-byte packet in reverse,
    // starting with the high bits in byte 15.
    let mut read = |count: u32| {
        let value = (bits >> (128 - count)) as i32;
        bits <<= count;
        value
    };
    let mut predictor = [0i32; 2];
    let mut nonzero = [0i32; 2];
    let mut shift = 0;
    macro_rules! sample {
        ($pixel:expr) => {{
            let lane = $pixel & 1;
            if $pixel % 3 == 2 {
                shift = 4 >> (3 - read(2));
            }
            if nonzero[lane] != 0 {
                let delta = read(8);
                if delta != 0 {
                    predictor[lane] -= 0x80 << shift;
                    if predictor[lane] < 0 || shift == 4 {
                        predictor[lane] &= (1 << shift) - 1;
                    }
                    predictor[lane] += delta << shift;
                }
            } else {
                nonzero[lane] = read(8);
                if nonzero[lane] != 0 || $pixel > 11 {
                    predictor[lane] = (nonzero[lane] << 4) | read(4);
                }
            }
            output[$pixel] = predictor[lane] as u16;
        }};
    }
    sample!(0);
    sample!(1);
    sample!(2);
    sample!(3);
    sample!(4);
    sample!(5);
    sample!(6);
    sample!(7);
    sample!(8);
    sample!(9);
    sample!(10);
    sample!(11);
    sample!(12);
    sample!(13);
}

pub(super) fn v5(image: &mut RawImage, data: &[u8], depth: u16) -> Result<()> {
    match depth {
        12 => v5_packets::<12, 10>(image, data),
        14 => v5_packets::<14, 9>(image, data),
        _ => Err(decoder_error(format!("Unsupported bps: {depth}"))),
    }
}

fn v5_packets<const DEPTH: u32, const PIXELS: usize>(
    image: &mut RawImage,
    data: &[u8],
) -> Result<()> {
    let (width, height) = dimensions(image, PIXELS)?;
    let packet_count = width * height / PIXELS;
    let required = (packet_count * PACKET_BYTES).next_multiple_of(SECTION_BYTES);
    let input = data.get(..required).ok_or_else(insufficient_blocks)?;
    let linear = linearize_sections(input, SPLIT);
    let packets = linear.as_ref();
    image.create_data()?;
    decode_image_rows(image, |row, samples| {
        for (column, out) in samples.chunks_exact_mut(PIXELS).enumerate() {
            unpack::<DEPTH>(
                packet_at(packets, row * (width / PIXELS) + column)
                    .try_into()
                    .unwrap(),
                out,
            );
        }
    })?;
    Ok(())
}

fn unpack<const DEPTH: u32>(packet: &[u8; PACKET_BYTES], output: &mut [u16]) {
    let mut bits = u128::from_le_bytes(*packet);
    for sample in output {
        *sample = (bits & ((1 << DEPTH) - 1)) as u16;
        bits >>= DEPTH;
    }
}

fn insufficient_blocks() -> Error {
    decoder_error("Insufficient count of input blocks for a given image")
}

pub(super) fn v6(image: &mut RawImage, data: &[u8], depth: u16) -> Result<()> {
    match depth {
        12 => decode_rows::<14>(image, data, v6_packet::<12>),
        14 => decode_rows::<11>(image, data, v6_packet::<14>),
        _ => Err(decoder_error(format!(
            "Version 6: unexpected bits per sample: {depth}"
        ))),
    }
}

pub(super) fn v7(image: &mut RawImage, data: &[u8], depth: u16) -> Result<()> {
    if depth != 14 {
        return Err(decoder_error(format!(
            "Version 7: unexpected bits per sample: {depth}"
        )));
    }
    decode_rows::<9>(image, data, unpack::<14>)
}

fn decode_rows<const PIXELS: usize>(
    image: &mut RawImage,
    data: &[u8],
    decode_packet: impl Fn(&[u8; PACKET_BYTES], &mut [u16]) + Sync,
) -> Result<()> {
    let (width, height) = dimensions(image, PIXELS)?;
    let row_bytes = width / PIXELS * PACKET_BYTES;
    let input = data
        .get(..row_bytes * height)
        .ok_or_else(insufficient_blocks)?;
    image.create_data()?;
    decode_image_rows(image, |row, output| {
        let source = &input[row * row_bytes..(row + 1) * row_bytes];
        for (packet, samples) in source
            .as_chunks::<PACKET_BYTES>()
            .0
            .iter()
            .zip(output.chunks_exact_mut(PIXELS))
        {
            decode_packet(packet, samples);
        }
    })?;
    Ok(())
}

fn v6_packet<const DEPTH: u32>(packet: &[u8; PACKET_BYTES], output: &mut [u16]) {
    // V6 stores the entire sequence of fields in reverse order in the block.
    let mut bits = u128::from_le_bytes(*packet);
    let mut read = |count| {
        let value = (bits >> (128 - count)) as u16;
        bits <<= count;
        value
    };
    let mut seen = [false; 2];
    let mut previous = [0u16; 2];
    let mut shift = 0;
    let mut base = 0;
    let residual_bits = DEPTH - 4;
    let base_unit = 1 << (DEPTH - 5);
    for (pixel, sample) in output.iter_mut().enumerate() {
        let lane = pixel % 2;
        if pixel % 3 == 2 {
            shift = read(2);
            if shift == 3 {
                shift = 4;
            }
            base = base_unit << shift;
        }
        let mut value = read(if pixel < 2 { DEPTH } else { residual_bits });
        if seen[lane] {
            value <<= shift;
            if shift < 4 {
                value = value.wrapping_add(previous[lane].saturating_sub(base));
            }
            previous[lane] = value;
        } else if value != 0 {
            seen[lane] = true;
            previous[lane] = value;
        } else {
            value = previous[lane];
        }
        let adjusted = u32::from(value).wrapping_sub(15);
        *sample = if adjusted < (1 << (DEPTH + 2)) {
            // Upstream outputs the extended range before applying its fallback.
            adjusted as u16
        } else {
            0
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;

    #[test]
    fn v4_zero_positions_respect_camera_hint() {
        let data = [0; PACKET_BYTES];
        for zero_is_bad in [false, true] {
            let mut image = RawImage::new(RawImageType::U16);
            image.dimensions = Point::new(14, 1);
            v4(&mut image, &data, 0, zero_is_bad).unwrap();
            assert_eq!(image.u16_row(0, false).unwrap(), &[0; 14]);
            let expected = if zero_is_bad {
                (0..14).collect()
            } else {
                Vec::new()
            };
            assert_eq!(image.bad_pixel_positions, expected);
        }
    }
}
