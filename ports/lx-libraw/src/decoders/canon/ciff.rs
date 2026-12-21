// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/ciff.cpp and src/decoders/decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

#[path = "ciff_tables.rs"]
mod tables;

use crate::decoders::dng::lossless_jpeg::{Bits, Huffman};
use crate::metadata::ExifColorSpace;
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

#[derive(Default)]
struct SensorInfo<'a> {
    width: usize,
    height: usize,
    table: usize,
    model: &'a [u8],
}

pub(super) fn identify(data: &[u8]) -> Result<(usize, usize, usize, &[u8]), Error> {
    let (heap, order) = heap(data)?;
    let mut sensor = SensorInfo::default();
    directory(
        heap,
        order,
        &mut |kind, _, bytes| {
            match kind {
                0x080a => {
                    let make = text(bytes, 63);
                    sensor.model = text(bytes.get(make.len() + 1..).unwrap_or_default(), 63);
                }
                0x1031 => {
                    let bytes = bytes.get(..6).ok_or(InvalidRawImage)?;
                    sensor.width = usize::from(order.u16(&bytes[2..]));
                    sensor.height = usize::from(order.u16(&bytes[4..]));
                }
                0x1835 => {
                    let bytes = bytes.get(..4).ok_or(InvalidRawImage)?;
                    sensor.table = (order.u32(bytes) as usize).min(2);
                }
                _ => {}
            }
            Ok(())
        },
        &mut 0,
    )?;
    if sensor.width == 0 || sensor.height == 0 {
        return Err(InvalidRawImage);
    }
    Ok((sensor.width, sensor.height, sensor.table, sensor.model))
}

/// Selected CIFF metadata as stored in Canon CRW directory records.
#[derive(Debug, Default)]
pub struct CiffMetadata {
    pub artist: Vec<u8>,
    pub firmware: Vec<u8>,
    pub body_serial: String,
    pub iso_speed: f32,
    pub shutter: f32,
    pub aperture: f32,
    pub focal_len: f32,
    pub flash_used: f32,
    pub canon_ev: f32,
    pub shot_order: u32,
    pub color_space: Option<ExifColorSpace>,
}

impl CiffMetadata {
    pub fn read(data: &[u8]) -> Result<Self, Error> {
        if data.get(6..14) != Some(b"HEAPCCDR") {
            return Err(Error::UnsupportedFormat);
        }
        let (heap, order) = heap(data)?;
        let mut metadata = Self::default();
        let mut d30 = false;
        directory(
            heap,
            order,
            &mut |kind, value, bytes| {
                let word = |offset| {
                    bytes
                        .get(offset..)
                        .and_then(|tail| tail.get(..2))
                        .map(|word| order.u16(word))
                        .ok_or(InvalidRawImage)
                };
                let float = |offset| {
                    bytes
                        .get(offset..)
                        .and_then(|tail| tail.get(..4))
                        .map(|word| f32::from_bits(order.u32(word)))
                        .ok_or(InvalidRawImage)
                };
                match kind {
                    0x080a => {
                        let make = text(bytes, 63);
                        d30 = text(bytes.get(make.len() + 1..).unwrap_or_default(), 63)
                            == b"Canon EOS D30";
                    }
                    0x080b => {
                        let firmware = text(bytes, (value as usize).min(128).saturating_sub(1));
                        let firmware = if firmware
                            .get(..16)
                            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"Firmware Version"))
                        {
                            &firmware[16..]
                        } else {
                            firmware
                        };
                        metadata.firmware = firmware.trim_ascii().to_vec();
                    }
                    0x0810 => metadata.artist = text(bytes, 63).to_vec(),
                    0x102a => {
                        metadata.iso_speed =
                            power((i32::from(word(2)?) + i32::from(word(4)?)) as f32 / 32. - 5.)
                                * 100.;
                        metadata.aperture = match word(8)? {
                            0xffe0 | 0x7fff => 0.,
                            aperture => power(f32::from(aperture) / 64.),
                        };
                        let shutter = power(-f32::from(word(10)? as i16) / 32.);
                        metadata.shutter = if shutter > 1e6 {
                            f32::from(word(48)?) / 10.
                        } else {
                            shutter
                        };
                    }
                    0x10b4 => metadata.color_space = Some(read_color_space(bytes, order)?),
                    0x1818 => {
                        metadata.shutter = power(-float(4)?);
                        metadata.aperture = power(float(8)? / 2.);
                    }
                    0x501c => metadata.iso_speed = (value & 0xffff) as f32,
                    0x5029 => {
                        metadata.focal_len = (value as i32 >> 16) as f32;
                        if value & 0xffff == 2 {
                            metadata.focal_len *= 1. / 32.;
                        }
                    }
                    0x580b => {
                        let value = value as i32;
                        metadata.body_serial = if d30 {
                            format!("{:x}-{:05}", value >> 16, value & 0xffff)
                        } else {
                            value.to_string()
                        };
                    }
                    0x5813 => metadata.flash_used = f32::from_bits(value),
                    0x5814 => metadata.canon_ev = f32::from_bits(value),
                    0x5817 => metadata.shot_order = value,
                    _ => {}
                }
                Ok(())
            },
            &mut 0,
        )?;
        Ok(metadata)
    }
}

fn text(bytes: &[u8], limit: usize) -> &[u8] {
    let bytes = &bytes[..bytes.len().min(limit)];
    &bytes[..bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len())]
}

fn power(exponent: f32) -> f32 {
    if exponent.abs() > 64. {
        0.
    } else {
        2.0f32.powf(exponent)
    }
}

fn read_color_space(bytes: &[u8], order: Order) -> Result<ExifColorSpace, Error> {
    Ok(match order.u16(bytes.get(..2).ok_or(InvalidRawImage)?) {
        1 => ExifColorSpace::Srgb,
        2 => ExifColorSpace::AdobeRgb,
        _ => ExifColorSpace::Unknown,
    })
}

fn heap(data: &[u8]) -> Result<(&[u8], Order), Error> {
    let order = match data.get(..2) {
        Some(b"II") => Order::Little,
        Some(b"MM") => Order::Big,
        _ => return Err(InvalidRawImage),
    };
    let start = order.u32(data.get(2..6).ok_or(InvalidRawImage)?) as usize;
    Ok((data.get(start..).ok_or(InvalidRawImage)?, order))
}

fn directory<'a>(
    data: &'a [u8],
    order: Order,
    visit: &mut impl FnMut(u16, u32, &'a [u8]) -> Result<(), Error>,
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
        let value = order.u32(&record[2..]);
        let start = order.u32(&record[6..]) as usize;
        if ((kind >> 8) + 8) | 8 == 0x38 {
            let child = data
                .get(start..)
                .and_then(|tail| tail.get(..value as usize))
                .ok_or(InvalidRawImage)?;
            directory(child, order, visit, directories)?;
        }
        visit(kind, value, data.get(start..).unwrap_or_default())?;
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
