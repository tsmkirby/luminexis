// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/ciff.cpp and src/decoders/decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

#[path = "ciff_tables.rs"]
mod tables;

use crate::decoders::dng::lossless_jpeg::{Bits, Huffman};
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

#[derive(Default)]
struct SensorInfo {
    width: usize,
    height: usize,
    table: usize,
}

pub(super) fn identify(data: &[u8]) -> Result<(usize, usize, usize), Error> {
    let order = match data.get(..2) {
        Some(b"II") => Order::Little,
        Some(b"MM") => Order::Big,
        _ => return Err(InvalidRawImage),
    };
    let start = order.u32(data.get(2..6).ok_or(InvalidRawImage)?) as usize;
    let mut sensor = SensorInfo::default();
    directory(
        data.get(start..).ok_or(InvalidRawImage)?,
        order,
        &mut sensor,
        &mut 0,
    )?;
    if sensor.width == 0 || sensor.height == 0 {
        return Err(InvalidRawImage);
    }
    Ok((sensor.width, sensor.height, sensor.table))
}

fn directory(
    data: &[u8],
    order: Order,
    sensor: &mut SensorInfo,
    directories: &mut usize,
) -> Result<(), Error> {
    *directories += 1;
    if *directories > 127 {
        return Err(InvalidRawImage);
    }
    let (end, last) = data.split_last_chunk::<4>().ok_or(InvalidRawImage)?;
    let offset = order.u32(last) as usize;
    let (count, entries) = end
        .get(offset..)
        .and_then(|bytes| bytes.split_first_chunk::<2>())
        .ok_or(InvalidRawImage)?;
    let count = usize::from(order.u16(count));
    if count > 127 {
        return Err(InvalidRawImage);
    }
    let entries = entries.get(..count * 10).ok_or(InvalidRawImage)?;
    for record in entries.as_chunks::<10>().0 {
        let kind = order.u16(record);
        let size = order.u32(&record[2..]) as usize;
        let start = order.u32(&record[6..]) as usize;
        match kind {
            0x1031 => {
                let bytes = data
                    .get(start..)
                    .and_then(|tail| tail.get(..6))
                    .ok_or(InvalidRawImage)?;
                sensor.width = usize::from(order.u16(&bytes[2..]));
                sensor.height = usize::from(order.u16(&bytes[4..]));
            }
            0x1835 => {
                let bytes = data
                    .get(start..)
                    .and_then(|tail| tail.get(..4))
                    .ok_or(InvalidRawImage)?;
                sensor.table = (order.u32(bytes) as usize).min(2);
            }
            kind if ((kind >> 8) + 8) | 8 == 0x38 => {
                let child = data
                    .get(start..)
                    .and_then(|tail| tail.get(..size))
                    .ok_or(InvalidRawImage)?;
                directory(child, order, sensor, directories)?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn unpack(
    data: &[u8],
    width: usize,
    height: usize,
    table: usize,
) -> Result<Vec<u16>, Error> {
    let first = Huffman::read(&mut &tables::FIRST[table][..])?;
    let next = Huffman::read(&mut &tables::SECOND[table][..])?;
    let prefix = data.get(540..0x4000).ok_or(InvalidRawImage)?;
    let mut low_bits = true;
    for pair in prefix.windows(2) {
        if pair[0] == 0xff {
            low_bits = pair[1] != 0;
            if low_bits {
                break;
            }
        }
    }
    let count = width * height;
    let low_bytes = if low_bits { count / 4 } else { 0 };
    let mut bits = Bits::new(data.get(540 + low_bytes..).ok_or(InvalidRawImage)?);
    let mut output = vec![0; count];
    let mut carry = 0;
    let mut col = 0;
    let mut base = [512; 2];

    for band in output.chunks_mut(width * 8) {
        for block in band.as_chunks_mut::<64>().0 {
            let mut diff = [0; 64];
            let mut i = 0;
            while i < 64 {
                let symbol = if i == 0 { &first } else { &next }.symbol(&mut bits)?;
                if symbol == 0 && i != 0 {
                    break;
                }
                if symbol != 0xff {
                    i += usize::from(symbol >> 4);
                    let length = u32::from(symbol & 15);
                    if length != 0 {
                        let value = bits.read(length)? as i32;
                        if i < 64 {
                            diff[i] = if value < 1 << (length - 1) {
                                value - ((1 << length) - 1)
                            } else {
                                value
                            };
                        }
                    }
                }
                i += 1;
            }
            diff[0] += carry;
            carry = diff[0];
            for (i, (sample, delta)) in block.iter_mut().zip(diff).enumerate() {
                if col == 0 {
                    base = [512; 2];
                }
                base[i % 2] += delta;
                let value = base[i % 2];
                if !(0..1024).contains(&value) {
                    return Err(InvalidRawImage);
                }
                *sample = value as u16;
                col += 1;
                if col == width {
                    col = 0;
                }
            }
        }
    }
    if low_bits {
        let low = data.get(26..26 + low_bytes).ok_or(InvalidRawImage)?;
        for (group, &saved) in output.as_chunks_mut::<4>().0.iter_mut().zip(low) {
            for (i, value) in group.iter_mut().enumerate() {
                *value = (*value << 2) | u16::from((saved >> (2 * i)) & 3);
                if width == 2672 && *value < 512 {
                    *value += 2;
                }
            }
        }
    }
    Ok(output)
}
