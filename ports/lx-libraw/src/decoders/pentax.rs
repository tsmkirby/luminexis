// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw TIFF dispatch, Pentax maker notes and decoders_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    Packed,
    Unpacked,
    Compressed,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Packed => "packed_load_raw()",
            Self::Unpacked => "unpacked_load_raw()",
            Self::Compressed => "pentax_load_raw()",
        }
    }
}

/// Default-shot Pentax PEF sensor decoding.
pub struct Pef<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    payload: &'a [u8],
    order: Order,
    precision: usize,
    table: Option<[u16; 4096]>,
}

fn tag<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|entry| entry.id == id).copied()
}

impl<'a> Pef<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, first) = TiffDirectory::header(data)?;
        let directories = image_directories(data, order, first)?;
        let mut root = None;
        let mut best_precision = 0;
        let mut rank = 0u32;
        let mut selected = None;
        for directory in &directories {
            let tags = directory.tags().collect::<Result<Vec<_>, _>>()?;
            let number = |id| tag(&tags, id)?.unsigned(0);
            if root.is_none() {
                let make = tag(&tags, 271).ok_or(UnsupportedFormat)?.bytes;
                let model = tag(&tags, 272).ok_or(UnsupportedFormat)?.bytes;
                let pentax = make
                    .get(..6)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"PENTAX"));
                let samsung = make
                    .get(..7)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"SAMSUNG"))
                    && (model.starts_with(b"GX-1L") || model.starts_with(b"GX-1S"));
                if !pentax && !samsung {
                    return Err(UnsupportedFormat);
                }
                root = Some(tags.clone());
            }
            if tag(&tags, 50706).is_some() {
                return Err(UnsupportedFormat);
            }
            let width = number(256).unwrap_or(0);
            let height = number(257).unwrap_or(0);
            let precision = number(258).unwrap_or(0);
            let compression = number(259).unwrap_or(0);
            let samples = number(277)
                .or_else(|| tag(&tags, 258).map(|entry| entry.count & 7))
                .unwrap_or(0);
            if !(1..=65535).contains(&width)
                || !(1..=65535).contains(&height)
                || precision > 32
                || samples > 12
                || (compression == 6 && samples == 3)
            {
                continue;
            }
            let pixels = (width * height) as u32;
            let candidate = if best_precision == 0 {
                pixels
            } else {
                pixels.wrapping_mul(precision as u32)
            };
            if candidate > rank {
                best_precision = precision;
                rank = pixels.wrapping_mul((precision as u32).max(1));
                selected = Some((width, height, precision, compression, samples, tags));
            }
        }
        let (width, height, precision, compression, samples, tags) =
            selected.ok_or(UnsupportedFormat)?;
        if samples != 1
            || !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || (width as u64 * height as u64 * 2) > 2048 * 1024 * 1024
        {
            return Err(UnsupportedFormat);
        }
        let root = root.ok_or(UnsupportedFormat)?;
        let ist_d = tag(&root, 272).is_some_and(|entry| {
            let model = entry
                .bytes
                .split(|&byte| byte == 0)
                .next()
                .unwrap_or_default()
                .trim_ascii_end();
            matches!(model, b"PENTAX *ist D" | b"*ist D")
        });
        let decoder = match (compression, precision) {
            (65535, 12 | 14) => Decoder::Compressed,
            (0 | 1 | 32773, 12) if ist_d => Decoder::Unpacked,
            (0 | 1 | 32773, 12) if width.is_multiple_of(2) => Decoder::Packed,
            (0 | 1 | 32773, 14 | 16) => Decoder::Unpacked,
            _ => return Err(UnsupportedFormat),
        };
        let offset = tag(&tags, 273)
            .and_then(|entry| entry.unsigned(0))
            .ok_or(InvalidRawImage)?;
        let payload = data.get(offset..).ok_or(InvalidRawImage)?;
        let table = if decoder == Decoder::Compressed {
            Some(read_table(data, order, &root)?)
        } else {
            None
        };
        Ok(Self {
            width,
            height,
            decoder,
            payload,
            order,
            precision,
            table,
        })
    }

    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        match self.decoder {
            Decoder::Packed => super::packed_msb12(self.payload, count),
            Decoder::Unpacked => Ok(self
                .payload
                .get(..count * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|word| self.order.u16(word))
                .collect()),
            Decoder::Compressed => self.unpack_compressed(),
        }
    }

    fn unpack_compressed(&self) -> Result<Vec<u16>, Error> {
        let table = self.table.as_ref().ok_or(InvalidRawImage)?;
        let mut scan = Bits {
            data: self.payload,
            buffer: 0,
            available: 0,
        };
        let mut out = Vec::with_capacity(self.width * self.height);
        let mut vertical = [[0u16; 2]; 2];
        for row in 0..self.height {
            let mut horizontal = vertical[row & 1];
            for col in 0..self.width {
                let key = scan.peek(12);
                let len = u32::from(table[key] >> 8);
                let category = u32::from(table[key] & 255);
                if len == 0 || len > scan.available {
                    return Err(InvalidRawImage);
                }
                scan.available -= len;
                let diff = if category == 0 {
                    0
                } else {
                    let value = scan.peek(category) as i32;
                    if scan.available < category {
                        return Err(InvalidRawImage);
                    }
                    scan.available -= category;
                    if value < (1 << (category - 1)) {
                        value + 1 - (1 << category)
                    } else {
                        value
                    }
                };
                let value = horizontal[col & 1].wrapping_add(diff as u16);
                if value >> self.precision != 0 {
                    return Err(InvalidRawImage);
                }
                horizontal[col & 1] = value;
                if col < 2 {
                    vertical[row & 1][col] = value;
                }
                out.push(value);
            }
        }
        Ok(out)
    }
}

fn read_table(data: &[u8], order: Order, root: &[TiffTag<'_>]) -> Result<[u16; 4096], Error> {
    let exif = tag(root, 34665)
        .and_then(|entry| entry.unsigned(0))
        .ok_or(InvalidRawImage)?;
    let exif = TiffDirectory::at(data, order, exif)?
        .0
        .tags()
        .collect::<Result<Vec<_>, _>>()?;
    let note = tag(&exif, 37500).ok_or(InvalidRawImage)?;
    let offset = note.offset.ok_or(InvalidRawImage)?;
    let (base, first) = if note.bytes.starts_with(b"PENTAX \0") {
        (&data[offset..], 10)
    } else if note.bytes.starts_with(b"AOC\0") {
        (data, offset + 6)
    } else {
        return Err(UnsupportedFormat);
    };
    let note_order = match base.get(first - 2..first) {
        Some(b"II") => Order::Little,
        Some(b"MM") => Order::Big,
        _ => order,
    };
    let dirs = TiffDirectory::at(base, note_order, first)?
        .0
        .tags()
        .collect::<Result<Vec<_>, _>>()?;
    let lut = tag(&dirs, 0x220).ok_or(InvalidRawImage)?.bytes;
    let depth = (usize::from(order.u16(lut.get(..2).ok_or(InvalidRawImage)?)) + 12) & 15;
    let codes = lut
        .get(14..14 + 2 * depth)
        .ok_or(InvalidRawImage)?
        .as_chunks::<2>()
        .0;
    let lengths = lut
        .get(14 + 2 * depth..14 + 3 * depth)
        .ok_or(InvalidRawImage)?;
    let mut table = [0; 4096];
    for (category, (&length, code)) in lengths.iter().zip(codes).enumerate() {
        if !(1..=12).contains(&length) {
            return Err(InvalidRawImage);
        }
        let start = usize::from(order.u16(code));
        let end = (start + (4096 >> length) - 1) & 4095;
        if start <= end {
            table[start..=end].fill(u16::from(length) << 8 | category as u16);
        }
    }
    Ok(table)
}

struct Bits<'a> {
    data: &'a [u8],
    buffer: u64,
    available: u32,
}

impl Bits<'_> {
    #[inline]
    fn peek(&mut self, count: u32) -> usize {
        if self.available < count {
            if let Some((word, rest)) = self.data.split_first_chunk::<4>() {
                self.buffer = (self.buffer << 32) | u64::from(u32::from_be_bytes(*word));
                self.available += 32;
                self.data = rest;
            } else {
                for &byte in self.data {
                    self.buffer = (self.buffer << 8) | u64::from(byte);
                    self.available += 8;
                }
                self.data = &[];
            }
        }
        if self.available == 0 {
            return 0;
        }
        ((self.buffer << (64 - self.available)) >> (64 - count)) as usize
    }
}
