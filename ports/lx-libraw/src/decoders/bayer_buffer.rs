// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from the LibRaw open_bayer API and generic and Android loaders.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::vintage::unpack_raw10_group;
use crate::raw2image::{copy_bayer, BayerGeometry, Image};
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

/// Caller-supplied geometry and format parameters for a headerless Bayer buffer.
#[derive(Debug, Clone, Copy)]
pub struct BayerBufferOptions {
    pub width: u16,
    pub height: u16,
    pub left_margin: u16,
    pub top_margin: u16,
    pub right_margin: u16,
    pub bottom_margin: u16,
    pub processing_flags: u8,
    pub bayer_pattern: u8,
    pub unused_bits: u8,
    pub loader_flags: u8,
    pub black_level: u32,
}

/// Headerless sensor data opened with the LibRaw Bayer API parameters.
pub struct BayerBuffer<'a> {
    pub geometry: BayerGeometry,
    pub flip: u8,
    pub zero_is_bad: bool,
    pub white_level: u32,
    pub black_level: u32,
    data: &'a [u8],
    loader: Loader,
}

enum Loader {
    EightBit,
    LooseRaw10,
    TightRaw10,
    Packed { flags: u8, bits: u8 },
    Unpacked { order: Order, shift: u8 },
}

impl<'a> BayerBuffer<'a> {
    pub fn open(data: &'a [u8], options: BayerBufferOptions) -> Result<Self, Error> {
        let width = options
            .width
            .checked_sub(options.left_margin)
            .and_then(|width| width.checked_sub(options.right_margin))
            .filter(|&width| width != 0)
            .ok_or(InvalidRawImage)?;
        let height = options
            .height
            .checked_sub(options.top_margin)
            .and_then(|height| height.checked_sub(options.bottom_margin))
            .filter(|&height| height != 0)
            .ok_or(InvalidRawImage)?;
        let count = usize::from(options.width) * usize::from(options.height);
        if count as u64 * 2 > 2048 * 1024 * 1024 {
            return Err(InvalidRawImage);
        }
        let flags = options.loader_flags;
        let (loader, precision) = match (data.len() as u64 * 8) / count as u64 {
            8 => (Loader::EightBit, 8u8),
            10 if data.len() / usize::from(options.height) * 3
                >= usize::from(options.width) * 4 =>
            {
                (Loader::LooseRaw10, 10)
            }
            10 if flags & 1 != 0 => (Loader::TightRaw10, 10),
            bits @ (10 | 12) => (
                Loader::Packed {
                    flags: flags | 128,
                    bits: bits as u8,
                },
                bits as u8,
            ),
            16 => {
                let shift = (flags >> 1) & 7;
                let order = if flags & 1 == 0 {
                    Order::Little
                } else {
                    Order::Big
                };
                let precision = (16 - (flags >> 4))
                    .checked_sub(shift)
                    .ok_or(InvalidRawImage)?;
                (Loader::Unpacked { order, shift }, precision)
            }
            _ => return Err(UnsupportedFormat),
        };
        if precision == 0 || options.unused_bits >= precision {
            return Err(InvalidRawImage);
        }
        let mut filters = u32::from(options.bayer_pattern) * 0x0101_0101;
        filters |= ((filters >> 2 & 0x2222_2222) | (filters << 2 & 0x8888_8888)) & (filters << 1);
        Ok(Self {
            geometry: BayerGeometry {
                raw_width: options.width,
                raw_height: options.height,
                width,
                height,
                pitch_bytes: u32::from(options.width) * 2,
                left_margin: options.left_margin,
                top_margin: options.top_margin,
                filters,
            },
            flip: options.processing_flags >> 2,
            zero_is_bad: options.processing_flags & 2 != 0,
            white_level: (1 << precision) - (1 << options.unused_bits),
            black_level: options.black_level,
            data,
            loader,
        })
    }

    /// White point after the decoder's sample-width adjustment.
    pub fn unpacked_white_level(&self) -> u32 {
        if matches!(self.loader, Loader::EightBit) {
            255
        } else {
            self.white_level
        }
    }

    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        let width = usize::from(self.geometry.raw_width);
        let height = usize::from(self.geometry.raw_height);
        match self.loader {
            Loader::EightBit => Ok(self
                .data
                .get(..width * height)
                .ok_or(InvalidRawImage)?
                .iter()
                .copied()
                .map(u16::from)
                .collect()),
            Loader::Unpacked { order, shift } => {
                let words = self
                    .data
                    .get(..width * height * 2)
                    .ok_or(InvalidRawImage)?
                    .as_chunks::<2>()
                    .0;
                let pixels: Vec<_> = words.iter().map(|word| order.u16(word) >> shift).collect();
                if self.white_level < 65535 || shift != 0 {
                    let bits =
                        (u32::BITS - self.white_level.saturating_sub(1).leading_zeros()).max(1);
                    let top = usize::from(self.geometry.top_margin);
                    let left = usize::from(self.geometry.left_margin);
                    let active_width = usize::from(self.geometry.width);
                    let active_height = usize::from(self.geometry.height);
                    if pixels
                        .chunks_exact(width)
                        .skip(top)
                        .take(active_height)
                        .any(|row| {
                            row[left..left + active_width]
                                .iter()
                                .any(|&value| u32::from(value) >> bits != 0)
                        })
                    {
                        return Err(InvalidRawImage);
                    }
                }
                Ok(pixels)
            }
            Loader::Packed { flags, bits } => unpack_packed(self.data, self.geometry, flags, bits),
            Loader::TightRaw10 => unpack_android(
                self.data,
                height,
                width,
                width.div_ceil(4) * 5,
                (5 * width).div_ceil(32) * 8,
                |bytes, output| {
                    for group in bytes.as_chunks::<5>().0 {
                        output.extend(unpack_raw10_group(group));
                    }
                },
            ),
            Loader::LooseRaw10 => {
                let stride = width.div_ceil(6) * 8;
                unpack_android(self.data, height, width, stride, stride, |bytes, output| {
                    for group in bytes.as_chunks::<8>().0 {
                        let word = u64::from_le_bytes(*group);
                        output.extend((0..6).map(|index| ((word >> (index * 10)) & 1023) as u16));
                    }
                })
            }
        }
    }

    pub fn raw2image(
        &self,
        mosaic: &[u16],
        half_size: bool,
        workers: usize,
    ) -> Result<Image, Error> {
        copy_bayer(mosaic, self.geometry, half_size, workers)
    }
}

fn unpack_android(
    data: &[u8],
    height: usize,
    width: usize,
    used: usize,
    stride: usize,
    decode: impl Fn(&[u8], &mut Vec<u16>),
) -> Result<Vec<u16>, Error> {
    let data = data.get(..height * stride).ok_or(InvalidRawImage)?;
    if used > stride {
        return Err(InvalidRawImage);
    }
    let mut output = Vec::with_capacity(width * height);
    for row in data.chunks_exact(stride) {
        let start = output.len();
        decode(&row[..used], &mut output);
        output.truncate(start + width);
    }
    Ok(output)
}

fn unpack_packed(
    data: &[u8],
    geometry: BayerGeometry,
    flags: u8,
    bits: u8,
) -> Result<Vec<u16>, Error> {
    let width = usize::from(geometry.raw_width);
    let height = usize::from(geometry.raw_height);
    if !width.is_multiple_of(2) && flags & 64 != 0 {
        return Err(InvalidRawImage);
    }
    let mut output = vec![0; width * height];
    let mut stride = width * usize::from(bits) / 8;
    stride += stride & usize::from(flags >> 7);
    let row_padding = stride as i32 * 8 - width as i32 * i32::from(bits);
    let bite = 8 + u32::from(flags & 24);
    let half = height.div_ceil(2);
    let (mut position, mut available, mut word) = (0, 0i32, 0u64);
    for ordinal in 0..height {
        let row = if flags & 2 == 0 {
            ordinal
        } else {
            ordinal % half * 2 + ordinal / half
        };
        if row == 1 && flags & 6 == 6 {
            position = (data.len() >> 3) << 2;
            available = 0;
        }
        for col in 0..width {
            available -= i32::from(bits);
            while available < 0 {
                word <<= bite;
                for shift in (0..bite).step_by(8) {
                    word |= u64::from(*data.get(position).ok_or(InvalidRawImage)?) << shift;
                    position += 1;
                }
                available += bite as i32;
            }
            if available >= 64 {
                return Err(InvalidRawImage);
            }
            let mask = (1 << bits) - 1;
            output[row * width + (col ^ usize::from((flags >> 6) & 1))] =
                ((word >> available) & mask) as u16;
            if flags & 1 != 0 && col % 10 == 9 {
                let control = *data.get(position).ok_or(InvalidRawImage)?;
                if control != 0
                    && row < usize::from(geometry.height) + usize::from(geometry.top_margin)
                    && col < usize::from(geometry.width) + usize::from(geometry.left_margin)
                {
                    return Err(InvalidRawImage);
                }
                position += 1;
            }
        }
        available -= row_padding;
    }
    Ok(output)
}
