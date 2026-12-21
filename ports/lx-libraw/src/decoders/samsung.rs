// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/{tiff,identify}.cpp and
// src/decoders/{decoders_dcraw,decoders_libraw,generic}.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::word_bits::WordBits;
use crate::tiff::{image_directories, Order, TiffDirectory};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

#[derive(Clone, Copy)]
enum Loader {
    Words(Order),
    Strips(usize),
    Huffman,
    Adaptive,
}

/// Default-shot Samsung SRW sensor raster.
pub struct Srw<'a> {
    pub width: usize,
    pub height: usize,
    data: &'a [u8],
    offset: usize,
    precision: u32,
    loader: Loader,
}

impl<'a> Srw<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, root) = TiffDirectory::header(data)?;
        let directories = image_directories(data, order, root)?;
        let mut samsung = false;
        let mut ex1 = false;
        let mut selected = None;
        for directory in directories {
            let tags = directory.tags().collect::<Result<Vec<_>, _>>()?;
            let tag = |id| tags.iter().rev().find(|tag| tag.id == id);
            if let Some(make) = tag(271) {
                samsung |= make
                    .bytes
                    .get(..7)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"Samsung"));
            }
            if let Some(model) = tag(272) {
                ex1 |= model
                    .bytes
                    .split(|&byte| byte == 0)
                    .next()
                    .is_some_and(|name| name.trim_ascii_end() == b"EX1");
            }
            let value = |id| tag(id).and_then(|tag| tag.unsigned(0));
            let (Some(width), Some(height), Some(precision), Some(offset)) =
                (value(256), value(257), value(258), value(273))
            else {
                continue;
            };
            if !(1..=32768).contains(&width) || !(1..=32768).contains(&height) {
                continue;
            }
            let strips = value(0xa010);
            let loader = match (value(259), strips, precision) {
                (Some(0x8002), Some(table), _) => Loader::Strips(table),
                (Some(0x8004), Some(_), _) => Loader::Huffman,
                (Some(0x8005), Some(_), _) => Loader::Adaptive,
                (Some(0 | 1 | 0x8001 | 0x8002 | 0x8003 | 0x8005), _, 14 | 16)
                    if value(279) == Some(width * height * 2) =>
                {
                    Loader::Words(order)
                }
                _ => continue,
            };
            if selected
                .as_ref()
                .is_none_or(|image: &Self| width * height > image.width * image.height)
            {
                selected = Some(Self {
                    width,
                    height,
                    data,
                    offset,
                    precision: precision as u32,
                    loader,
                });
            }
        }
        let mut image = selected.filter(|_| samsung).ok_or(UnsupportedFormat)?;
        if ex1 && matches!(image.loader, Loader::Words(_)) {
            image.loader = Loader::Words(Order::Little);
        }
        Ok(image)
    }

    pub fn decoder_name(&self) -> &'static str {
        match self.loader {
            Loader::Words(_) => "unpacked_load_raw()",
            Loader::Strips(_) => "samsung_load_raw()",
            Loader::Huffman => "samsung2_load_raw()",
            Loader::Adaptive => "samsung3_load_raw()",
        }
    }

    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        let data = self.data.get(self.offset..).ok_or(InvalidRawImage)?;
        match self.loader {
            Loader::Words(order) => Ok(data
                .get(..2 * self.width * self.height)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|word| order.u16(word))
                .collect()),
            Loader::Strips(table) => self.unpack_strips(data, table),
            Loader::Huffman => self.unpack_huffman(data),
            Loader::Adaptive => self.unpack_adaptive(data),
        }
    }

    fn unpack_strips(&self, data: &[u8], table: usize) -> Result<Vec<u16>, Error> {
        let offsets = self
            .data
            .get(table..)
            .and_then(|tail| tail.get(..self.height * 4))
            .ok_or(InvalidRawImage)?;
        let size = self.width * self.height;
        let mut pixels = vec![0; size + self.width * 7];
        for (row, at) in offsets.as_chunks::<4>().0.iter().enumerate() {
            let offset = u32::from_le_bytes(*at) as usize;
            let mut bits = WordBits::new(data.get(offset..).ok_or(InvalidRawImage)?, Order::Little);
            let mut lengths = [if row < 2 { 7u32 } else { 4 }; 4];
            for col in (0..self.width).step_by(16) {
                let vertical = bits.read(1)? != 0;
                let ops = bits.read(8)?;
                for (i, length) in lengths.iter_mut().enumerate() {
                    *length = match ops >> (6 - 2 * i) & 3 {
                        0 => *length,
                        1 => *length + 1,
                        2 => length.checked_sub(1).ok_or(InvalidRawImage)?,
                        _ => bits.read(4)?,
                    };
                    if *length > 16 {
                        return Err(InvalidRawImage);
                    }
                }
                for parity in 0..2 {
                    for c in (parity..16).step_by(2) {
                        let pred = if vertical {
                            let above = row.checked_sub(1 + parity).ok_or(InvalidRawImage)?;
                            pixels[above * self.width + col + c]
                        } else if col == 0 {
                            128
                        } else {
                            pixels[row * self.width + col - 2 + parity]
                        };
                        let diff = bits.signed(lengths[parity * 2 + c / 8])?;
                        pixels[row * self.width + col + c] = (i32::from(pred) + diff) as u16;
                    }
                }
            }
        }
        for row in (0..self.height - 1).step_by(2) {
            for col in (0..self.width - 1).step_by(2) {
                pixels.swap(row * self.width + col + 1, (row + 1) * self.width + col);
            }
        }
        pixels.truncate(size);
        Ok(pixels)
    }

    fn unpack_huffman(&self, data: &[u8]) -> Result<Vec<u16>, Error> {
        const CODES: [u16; 14] = [
            0x304, 0x307, 0x206, 0x205, 0x403, 0x600, 0x709, 0x80a, 0x90b, 0xa0c, 0xa0d, 0x501,
            0x408, 0x402,
        ];
        let mut lookup = [0u16; 1024];
        let mut start = 0;
        for code in CODES {
            let next = start + (1024 >> (code >> 8));
            lookup[start..next].fill(code);
            start = next;
        }
        let mut bits = super::dng::lossless_jpeg::Bits::new_unstuffed(data);
        let mut vertical = [[0u16; 2]; 2];
        let mut pixels = Vec::with_capacity(self.width * self.height);
        for row in 0..self.height {
            let mut horizontal = vertical[row & 1];
            for col in 0..self.width {
                let code = lookup[bits.peek_padded(10) as usize];
                bits.read(u32::from(code >> 8))?;
                let length = u32::from(code & 255);
                let mut diff = bits.read(length)? as i32;
                if length != 0 && diff < 1 << (length - 1) {
                    diff -= (1 << length) - 1;
                }
                let sample = &mut horizontal[col & 1];
                *sample = (i32::from(*sample) + diff) as u16;
                if u32::from(*sample) >= 1u32.checked_shl(self.precision).ok_or(InvalidRawImage)? {
                    return Err(InvalidRawImage);
                }
                if col < 2 {
                    vertical[row & 1][col] = *sample;
                }
                pixels.push(*sample);
            }
        }
        Ok(pixels)
    }

    fn unpack_adaptive(&self, data: &[u8]) -> Result<Vec<u16>, Error> {
        if self.width < 646 || self.height < 436 {
            return Err(InvalidRawImage);
        }
        let mut header = WordBits::new(data, Order::Little);
        header.read(20)?;
        let depth = header.read(4)? + 1;
        header.read(8)?;
        for _ in 0..3 {
            header.read(16)?;
        }
        header.read(4)?;
        let flags = header.read(4)?;
        header.read(26)?;
        let initial = header.read(14)? as u16;
        let maximum = (1 << depth) - 1;
        let mut offset = header.fetched();
        let mut pixels = vec![0; self.width * self.height];
        for row in 0..self.height {
            offset = offset.next_multiple_of(16);
            let mut bits = WordBits::new(data.get(offset..).ok_or(InvalidRawImage)?, Order::Little);
            let mut motion = 7;
            let mut scale = 0;
            let mut history = [[if row < 2 { 7u32 } else { 4 }; 2]; 3];
            let row_start = row * self.width;
            for col in (0..self.width / 16 * 16).step_by(16) {
                if flags & 4 == 0 && col % 64 == 0 {
                    match bits.read(2)? {
                        0 => {}
                        1 => scale -= 2,
                        2 => scale += 2,
                        _ => scale = bits.read(12)? as i32,
                    }
                }
                if flags & 2 != 0 {
                    motion = if bits.read(1)? != 0 { 3 } else { 7 };
                } else if bits.read(1)? == 0 {
                    motion = bits.read(3)? as usize;
                }

                let mut prediction = [initial; 16];
                if motion == 7 {
                    if col != 0 {
                        let pair = row_start + col - 2;
                        for (i, sample) in prediction.iter_mut().enumerate() {
                            *sample = pixels[pair + i % 2];
                        }
                    }
                } else {
                    const OFFSETS: [isize; 7] = [-4, -2, -2, 0, 0, 2, 4];
                    if row < 2 {
                        return Err(InvalidRawImage);
                    }
                    for (i, sample) in prediction.iter_mut().enumerate() {
                        let parity = (row + i) % 2;
                        let base = (row - 1 - parity) * self.width + col + i;
                        let offset =
                            OFFSETS[motion] + (1 - parity) as isize * (1 - 2 * (i % 2) as isize);
                        let index = base.checked_add_signed(offset).ok_or(InvalidRawImage)?;
                        let first = *pixels.get(index).ok_or(InvalidRawImage)?;
                        *sample = if matches!(motion, 2 | 4) {
                            let other = *pixels.get(index + 2).ok_or(InvalidRawImage)?;
                            (u32::from(first) + u32::from(other)).div_ceil(2) as u16
                        } else {
                            first
                        };
                    }
                }

                let mut lengths = [0; 4];
                if flags & 1 != 0 || bits.read(1)? == 0 {
                    let modes = bits.read(8)?;
                    for (i, length) in lengths.iter_mut().enumerate() {
                        let color = if row % 2 == 1 { i / 2 } else { (i / 2 + 2) % 3 };
                        let [previous, latest] = history[color];
                        *length = match modes >> (6 - 2 * i) & 3 {
                            0 => previous,
                            1 => previous + 1,
                            2 => previous.checked_sub(1).ok_or(InvalidRawImage)?,
                            _ => bits.read(4)?,
                        };
                        if *length > depth + 1 {
                            return Err(InvalidRawImage);
                        }
                        history[color] = [latest, *length];
                    }
                }

                for i in 0..16 {
                    let delta = bits.signed(lengths[i / 4])? * (scale * 2 + 1) + scale;
                    let channel = (i / 8) ^ (row % 2);
                    let x = i % 8 * 2 + channel;
                    pixels[row_start + col + x] =
                        (i32::from(prediction[x]) + delta).clamp(0, maximum) as u16;
                }
            }
            offset += bits.fetched();
        }
        Ok(pixels)
    }
}
