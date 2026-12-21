// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw metadata/tiff.cpp, utils/open.cpp and Panasonic RAW loaders.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

mod c8;
mod makernotes;
mod process;
pub use makernotes::PanasonicMakerNotes;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decoder {
    Predictor,
    C5,
    C6,
    C7,
    C8,
    Unpacked,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Predictor | Self::C5 => "panasonic_load_raw()",
            Self::C6 => "panasonicC6_load_raw()",
            Self::C7 => "panasonicC7_load_raw()",
            Self::C8 => "panasonicC8_load_raw()",
            Self::Unpacked => "unpacked_load_raw()",
        }
    }
}

/// Default-shot Panasonic RW2 and Leica RWL sensor decoding.
pub struct Rw2<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    order: Order,
    precision: usize,
    payload: &'a [u8],
    rotation: usize,
    c8: Option<c8::Frame<'a>>,
    tags: Vec<TiffTag<'a>>,
}

fn tag<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|entry| entry.id == id).copied()
}

impl<'a> Rw2<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, first) = TiffDirectory::header_with_magic(data, 0x55)?;
        let tags = TiffDirectory::at(data, order, first)?
            .0
            .tags()
            .collect::<Result<Vec<_>, _>>()?;
        let number = |id| tag(&tags, id)?.unsigned(0);
        if !tag(&tags, 1).is_some_and(|version| version.bytes.len() == 4) {
            return Err(UnsupportedFormat);
        }
        let width = number(2).ok_or(InvalidRawImage)?;
        let height = number(3).ok_or(InvalidRawImage)?;
        if !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || (width as u64 * height as u64 * 2) > 2048 * 1024 * 1024
        {
            return Err(InvalidRawImage);
        }
        let precision = number(10).unwrap_or(12);
        let modern_offset = number(280);
        let offset = modern_offset
            .or_else(|| number(273))
            .ok_or(InvalidRawImage)?;
        let payload = data.get(offset..).ok_or(InvalidRawImage)?;
        let bytes = number(279)
            .filter(|&size| size != 0)
            .unwrap_or(payload.len());
        let blocks =
            |samples| width.is_multiple_of(samples) && width / samples * height * 16 == bytes;
        let mut c8 = None;
        let decoder = match number(45).unwrap_or(0) {
            0..=4 if modern_offset.is_some() || payload.len() / (width * 8 / 7) == height => {
                Decoder::Predictor
            }
            0..=4 => Decoder::Unpacked,
            5 if matches!(precision, 12 | 14) => Decoder::C5,
            6 if (precision == 14 && blocks(11)) || (precision == 12 && blocks(14)) => Decoder::C6,
            7 if (precision == 14 && blocks(9)) || (precision == 12 && blocks(10)) => Decoder::C7,
            8 => {
                c8 = Some(c8::Frame::open(data, order, &tags, width, height)?);
                Decoder::C8
            }
            _ => return Err(UnsupportedFormat),
        };
        let rotation = if modern_offset.is_some() { 0x2008 } else { 0 };
        Ok(Self {
            width,
            height,
            decoder,
            order,
            precision,
            payload,
            rotation,
            c8,
            tags,
        })
    }

    pub fn unpack_with_workers(&self, workers: usize) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        match self.decoder {
            Decoder::Predictor => self.unpack_rotated(14, predict),
            Decoder::C5 => {
                let samples = if self.precision == 12 { 10 } else { 9 };
                self.unpack_rotated(samples, |page, output| packed(page, output, self.precision))
            }
            Decoder::C6 | Decoder::C7 => {
                let samples = match (self.decoder, self.precision) {
                    (Decoder::C6, 12) => 14,
                    (Decoder::C6, _) => 11,
                    (_, 12) => 10,
                    _ => 9,
                };
                // The archive reads only complete 16-row groups.
                let decoded = self.width * (self.height / 16 * 16);
                let payload = self
                    .payload
                    .get(..decoded / samples * 16)
                    .ok_or(InvalidRawImage)?;
                let mut output = vec![0; count];
                for (page, dest) in payload
                    .as_chunks::<16>()
                    .0
                    .iter()
                    .zip(output[..decoded].chunks_exact_mut(samples))
                {
                    if self.decoder == Decoder::C6 {
                        c6(page, dest, self.precision);
                    } else {
                        packed(page, dest, self.precision);
                    }
                }
                Ok(output)
            }
            Decoder::C8 => self.c8.as_ref().ok_or(InvalidRawImage)?.unpack(workers),
            Decoder::Unpacked => Ok(self
                .payload
                .get(..count * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| self.order.u16(bytes) >> 4)
                .collect()),
        }
    }

    fn unpack_rotated(
        &self,
        samples: usize,
        decode: impl Fn(&[u8; 16], &mut [u16]),
    ) -> Result<Vec<u16>, Error> {
        const WINDOW: usize = 0x4000;
        if !self.width.is_multiple_of(samples) {
            return Err(UnsupportedFormat);
        }
        let count = self.width * self.height;
        let mut output = vec![0; count];
        let mut dest = output.chunks_exact_mut(samples);
        let mut window = [0; WINDOW];
        for input in self.payload.chunks(WINDOW) {
            let head = input.len().min(WINDOW - self.rotation);
            window[self.rotation..self.rotation + head].copy_from_slice(&input[..head]);
            window[..input.len() - head].copy_from_slice(&input[head..]);
            for page in window.as_chunks::<16>().0 {
                let Some(block) = dest.next() else {
                    return Ok(output);
                };
                decode(page, block);
            }
        }
        if dest.len() != 0 {
            return Err(InvalidRawImage);
        }
        Ok(output)
    }
}

struct Page {
    word: u128,
    remaining: u32,
}

impl Page {
    fn new(bytes: &[u8; 16]) -> Self {
        Self {
            word: u128::from_le_bytes(*bytes),
            remaining: 128,
        }
    }

    #[inline]
    fn take(&mut self, count: u32) -> u32 {
        self.remaining -= count;
        (self.word >> self.remaining) as u32 & ((1 << count) - 1)
    }
}

fn predict(page: &[u8; 16], output: &mut [u16]) {
    let mut bits = Page::new(page);
    let mut pred = [0i32; 2];
    let mut nonzero = [false; 2];
    let mut shift = 0;
    for (i, sample) in output.iter_mut().enumerate() {
        if i % 3 == 2 {
            shift = 4 >> (3 - bits.take(2));
        }
        let parity = i & 1;
        let next = bits.take(8) as i32;
        if nonzero[parity] {
            if next != 0 {
                pred[parity] -= 128 << shift;
                if pred[parity] < 0 || shift == 4 {
                    pred[parity] &= (1 << shift) - 1;
                }
                pred[parity] += next << shift;
            }
        } else {
            nonzero[parity] = next != 0;
            if next != 0 || i > 11 {
                pred[parity] = next << 4 | bits.take(4) as i32;
            }
        }
        *sample = pred[parity] as u16;
    }
}

fn packed(page: &[u8; 16], output: &mut [u16], precision: usize) {
    let bits = u128::from_le_bytes(*page);
    let mask = (1 << precision) - 1;
    for (i, sample) in output.iter_mut().enumerate() {
        *sample = (bits >> (i * precision)) as u16 & mask;
    }
}

fn c6(page: &[u8; 16], output: &mut [u16], precision: usize) {
    let mut bits = Page::new(page);
    let precision = precision as u32;
    let mut initial = [false; 2];
    let mut nonzero = [0; 2];
    let mut shift = 0;
    let mut base = 0;
    for (i, sample) in output.iter_mut().enumerate() {
        if i % 3 == 2 {
            shift = bits.take(2);
            if shift == 3 {
                shift = 4;
            }
            base = 1 << (precision - 5 + shift);
        }
        let parity = i & 1;
        let mut value = bits.take(if i < 2 { precision } else { precision - 4 });
        if initial[parity] {
            value <<= shift;
            if base < 1 << (precision - 1) && nonzero[parity] > base {
                value += nonzero[parity] - base;
            }
            nonzero[parity] = value;
        } else {
            initial[parity] = value != 0;
            if value != 0 {
                nonzero[parity] = value;
            } else {
                value = nonzero[parity];
            }
        }
        let result = value.wrapping_sub(15);
        *sample = if result < 1 << (precision + 2) {
            result as u16
        } else if value < 15 {
            0
        } else {
            ((1 << precision) - 1) as u16
        };
    }
}
