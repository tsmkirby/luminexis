// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/{identify,tiff,canon}.cpp and
// src/decoders/{decoders_dcraw,generic}.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

pub(crate) mod ciff;
mod process;
pub use process::CanonProcessing;

use super::dng::lossless_jpeg::Image;
use super::Sensor;
use crate::tiff::{Order, TiffDirectory};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

enum Loader<'a> {
    Lossless {
        jpeg: Image<'a>,
        slices: [usize; 3],
    },
    Reduced {
        jpeg: Image<'a>,
        slices: [usize; 3],
        stride: usize,
        rgb: ReducedColor,
    },
    Ciff {
        data: &'a [u8],
        table: usize,
    },
    Packed {
        data: &'a [u8],
        bits: usize,
    },
}

/// Canon default-shot sensor decode for CR2, CIFF CRW and CHDK packed dumps.
pub struct Canon<'a> {
    pub width: usize,
    pub height: usize,
    loader: Loader<'a>,
    model: &'a [u8],
}

impl<'a> Canon<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        if data.get(6..14) == Some(b"HEAPCCDR") {
            let (width, height, table, model) = ciff::identify(data)?;
            return Ok(Self {
                width,
                height,
                loader: Loader::Ciff { data, table },
                model,
            });
        }
        if data.get(8..12) == Some(b"CR\x02\0") {
            return Self::open_cr2(data);
        }
        // identify.cpp's Canon file-size entries for 16-bit little-endian packing.
        let (width, height, bits) = match data.len() {
            5_298_000 => (2400, 1766, 10),
            6_553_440 => (2664, 1968, 10),
            6_573_120 => (2672, 1968, 10),
            6_653_280 => (2672, 1992, 10),
            7_710_960 => (2888, 2136, 10),
            9_219_600 => (3152, 2340, 10),
            9_243_240 => (3152, 2346, 10),
            10_341_600 => (3336, 2480, 10),
            10_383_120 => (3344, 2484, 10),
            12_945_240 => (3736, 2772, 10),
            15_467_760 => (3720, 2772, 12),
            15_534_576 => (3728, 2778, 12),
            15_636_240 => (4104, 3048, 10),
            18_653_760 => (4080, 3048, 12),
            19_131_120 => (4168, 3060, 12),
            19_167_840 => (4176, 3060, 12),
            19_493_760 => (4160, 3124, 12),
            21_936_096 => (4464, 3276, 12),
            24_724_224 => (4704, 3504, 12),
            30_858_240 => (5248, 3920, 12),
            31_663_200 => (5344, 3950, 12),
            _ => return Err(UnsupportedFormat),
        };
        Ok(Self {
            width,
            height,
            loader: Loader::Packed { data, bits },
            model: &[],
        })
    }

    fn open_cr2(data: &'a [u8]) -> Result<Self, Error> {
        let (order, root) = TiffDirectory::header(data)?;
        let model = TiffDirectory::at(data, order, root)
            .ok()
            .and_then(|(directory, _)| {
                directory
                    .tags()
                    .filter_map(Result::ok)
                    .find(|tag| tag.id == 272)
                    .map(|tag| tag.bytes)
            })
            .unwrap_or_default();
        let model = model
            .split(|&byte| byte == 0)
            .next()
            .unwrap_or_default()
            .trim_ascii_end();
        let raw_offset = order.u32(data.get(12..16).ok_or(InvalidRawImage)?) as usize;
        let (raw, _) = TiffDirectory::at(data, order, raw_offset)?;
        let mut offset = None;
        let mut shape = [None; 2];
        let mut slices = [0; 3];
        for tag in raw.tags() {
            let tag = tag?;
            match tag.id {
                256 | 257 => shape[usize::from(tag.id - 256)] = tag.unsigned(0),
                273 => offset = tag.unsigned(0),
                0xc640 => {
                    for (i, slice) in slices.iter_mut().enumerate() {
                        *slice = usize::from(tag.word(i).ok_or(InvalidRawImage)?);
                    }
                }
                _ => {}
            }
        }
        if slices[0] != 0 && (slices[1] == 0 || slices[2] == 0) {
            return Err(InvalidRawImage);
        }
        let stream = data
            .get(offset.ok_or(InvalidRawImage)?..)
            .ok_or(InvalidRawImage)?;
        let (width, height, loader) = match Image::open(stream, 0) {
            Ok(jpeg) => {
                let (jpeg_width, jpeg_height) = jpeg.dimensions();
                let components = jpeg.components();
                let mut width = jpeg_width;
                let mut height = jpeg_height;
                if components.is_multiple_of(2) {
                    width *= components;
                }
                if width > 4 * height && components & 1 == 0 {
                    width /= 2;
                    height *= 2;
                }
                let width = shape[0].unwrap_or(width);
                let height = shape[1].unwrap_or(height);
                (width, height, Loader::Lossless { jpeg, slices })
            }
            Err(UnsupportedFormat) => {
                let jpeg = Image::open_canon_sraw(stream)?;
                let (jpeg_width, jpeg_height) = jpeg.dimensions();
                let stride = shape[0].unwrap_or(jpeg_width * 2);
                let mut width = match stride {
                    3344 => 3272,
                    3872 => 3866,
                    other => other,
                };
                let mut height = shape[1].unwrap_or(jpeg_height);
                let mut stride = stride;
                if height > width {
                    std::mem::swap(&mut height, &mut width);
                    stride = width;
                }
                if (width, height) == (7200, 3888) {
                    (width, height, stride) = (6480, 4320, 6480);
                }
                let rgb = ReducedColor::read(data, order, root, jpeg.components() - 3)?;
                (
                    width,
                    height,
                    Loader::Reduced {
                        jpeg,
                        slices,
                        stride,
                        rgb,
                    },
                )
            }
            Err(error) => return Err(error),
        };
        if width == 0 || height == 0 || width > 65535 || height > 65535 {
            return Err(InvalidRawImage);
        }
        Ok(Self {
            width,
            height,
            loader,
            model,
        })
    }

    pub fn decoder_name(&self) -> &'static str {
        match self.loader {
            Loader::Lossless { .. } => "lossless_jpeg_load_raw()",
            Loader::Reduced { .. } => "canon_sraw_load_raw()",
            Loader::Ciff { .. } => "canon_load_raw()",
            Loader::Packed { .. } => "packed_load_raw()",
        }
    }

    pub fn unpack(self) -> Result<Sensor, Error> {
        let Self {
            width,
            height,
            loader,
            ..
        } = self;
        Ok(match loader {
            Loader::Lossless { jpeg, slices } => {
                Sensor::Mosaic(mosaic(jpeg, slices, width, height)?)
            }
            Loader::Reduced {
                jpeg,
                slices,
                stride,
                rgb,
            } => Sensor::Color4(reduced(jpeg, slices, stride, width, height, rgb)?),
            Loader::Ciff { data, table } => {
                Sensor::Mosaic(ciff::unpack(data, width, height, table)?)
            }
            Loader::Packed { data, bits } => {
                Sensor::Mosaic(packed_words(data, width * height, bits)?)
            }
        })
    }
}

fn packed_words(data: &[u8], count: usize, bits: usize) -> Result<Vec<u16>, Error> {
    let mut words = data.as_chunks::<2>().0.iter();
    let mut pixels = Vec::with_capacity(count);
    let mask = (1 << bits) - 1;
    let mut buffer = 0u64;
    let mut available = 0;
    for _ in 0..count {
        if available < bits {
            let word = words.next().ok_or(InvalidRawImage)?;
            buffer = (buffer << 16) | u64::from(u16::from_le_bytes(*word));
            available += 16;
        }
        available -= bits;
        pixels.push(((buffer >> available) & mask) as u16);
    }
    Ok(pixels)
}

fn mosaic(
    mut jpeg: Image<'_>,
    [full, slice_width, last_width]: [usize; 3],
    width: usize,
    height: usize,
) -> Result<Vec<u16>, Error> {
    let mut pixels = vec![0; width * height];
    if width != 3984 {
        let mut slices = if full == 0 { 0 } else { full };
        let mut left = 0;
        let mut span = if full == 0 { width } else { slice_width };
        if (full != 0 && (slice_width * full + last_width > width || span == 0)) || height == 0 {
            return Err(InvalidRawImage);
        }
        let mut row = 0;
        let mut col = 0;
        while let Some(mut samples) = jpeg.next_row()? {
            while !samples.is_empty() {
                if row == height {
                    if slices == 0 {
                        return Ok(pixels);
                    }
                    slices -= 1;
                    left += span;
                    row = 0;
                    span = if slices == 0 { last_width } else { slice_width };
                }
                let n = (span - col).min(samples.len());
                let position = row * width + left + col;
                pixels[position..position + n].copy_from_slice(&samples[..n]);
                samples = &samples[n..];
                col += n;
                if col == span {
                    col = 0;
                    row += 1;
                }
            }
        }
        return Ok(pixels);
    }
    let slice_samples = slice_width * height;
    let mut index = 0;
    while let Some(samples) = jpeg.next_row()? {
        for &pixel in samples {
            let (row, col) = if full == 0 {
                (index / width, index % width)
            } else {
                let slice = (index / slice_samples).min(full);
                let local = index - slice * slice_samples;
                let span = if slice < full {
                    slice_width
                } else {
                    last_width
                };
                (local / span, slice * slice_width + local % span)
            };
            if row < height && col < width {
                let pos = row * width + col;
                if pos >= 2 {
                    pixels[pos - 2] = pixel;
                }
            }
            index += 1;
        }
    }
    Ok(pixels)
}

struct ReducedColor {
    multiplier: [i32; 3],
    hue: i32,
    matrix: bool,
    subtract_black: bool,
}

impl ReducedColor {
    fn read(data: &[u8], order: Order, root: usize, sampling: usize) -> Result<Self, Error> {
        fn find_long(directory: &TiffDirectory<'_>, id: u16) -> Result<usize, Error> {
            for tag in directory.tags() {
                let tag = tag?;
                if tag.id == id {
                    return tag
                        .long(0)
                        .map(|value| value as usize)
                        .ok_or(InvalidRawImage);
                }
            }
            Err(InvalidRawImage)
        }
        let (root, _) = TiffDirectory::at(data, order, root)?;
        let (exif, _) = TiffDirectory::at(data, order, find_long(&root, 34665)?)?;
        let maker_offset = exif
            .tags()
            .find_map(|tag| tag.ok().filter(|tag| tag.id == 37500)?.offset)
            .ok_or(InvalidRawImage)?;
        let (maker, _) = TiffDirectory::at(data, order, maker_offset)?;
        let id = find_long(&maker, 0x10)?;
        let mut firmware = 0;
        let mut multiplier = None;
        for tag in maker.tags() {
            // Unrelated Canon tags may point outside the TIFF payload.
            let Ok(tag) = tag else { continue };
            if tag.id == 7 {
                let version = tag.bytes.trim_ascii_end();
                let start = version
                    .iter()
                    .position(u8::is_ascii_digit)
                    .unwrap_or(version.len());
                let end = version
                    .iter()
                    .position(|&byte| byte == 0)
                    .unwrap_or(version.len());
                firmware = std::str::from_utf8(version.get(start..end).unwrap_or_default())
                    .unwrap_or_default()
                    .split('.')
                    .take(3)
                    .fold(0, |value, digit| {
                        value * 1000 + digit.parse::<u32>().unwrap_or(0).min(999)
                    });
            }
            if tag.id == 0x4001 {
                let word = match tag.count {
                    674 | 692 | 702 | 1227 | 1250 | 1251 | 1337 | 1338 | 1346 => 0x4e,
                    1273 | 1275 => 0x62,
                    1312 | 1313 | 1316 | 1506 => 0x7b,
                    1353 | 1560 | 1592 | 1602 => 0x80,
                    _ => return Err(UnsupportedFormat),
                };
                let coeff = |index: usize| tag.word(word + index).ok_or(InvalidRawImage);
                let [r, g, g2, b] = [coeff(0)?, coeff(1)?, coeff(2)?, coeff(3)?];
                let scale = f32::from(r.max(g).max(b).max(g2)) / 1024.0;
                multiplier =
                    Some([r, g, b].map(|coef| ((f32::from(coef) * scale) as u32 as u16).into()));
            }
        }
        let hue = if id >= 0x8000_0281 || (id == 0x8000_0218 && firmware > 1_000_006) {
            sampling << 1
        } else {
            (sampling + 1) << 2
        };
        Ok(Self {
            multiplier: multiplier.ok_or(InvalidRawImage)?,
            hue: hue as i32,
            matrix: matches!(
                id,
                0x8000_0218 | 0x8000_0250 | 0x8000_0261 | 0x8000_0281 | 0x8000_0287
            ),
            subtract_black: id < 0x8000_0218,
        })
    }

    fn convert(&self, pixel: [i16; 4]) -> [u16; 4] {
        let [mut y, mut cb, mut cr, _] = pixel.map(i32::from);
        let rgb = if self.matrix {
            cb = i32::from(((cb << 2) + self.hue) as i16);
            cr = i32::from(((cr << 2) + self.hue) as i16);
            [
                y + ((50 * cb + 22929 * cr) >> 14),
                y + ((-5640 * cb - 11751 * cr) >> 14),
                y + ((29040 * cb - 101 * cr) >> 14),
            ]
        } else {
            if self.subtract_black {
                y = i32::from((y - 512) as i16);
            }
            [y + cr, y + ((-778 * cb - (cr << 11)) >> 12), y + cb]
        };
        let [r, g, b] = std::array::from_fn(|c| {
            (rgb[c].wrapping_mul(self.multiplier[c]) >> 10).clamp(0, 32767) as u16
        });
        [r, g, b, 0]
    }
}

fn reduced(
    mut jpeg: Image<'_>,
    [full, slice_width, _]: [usize; 3],
    stride: usize,
    width: usize,
    height: usize,
    rgb: ReducedColor,
) -> Result<Vec<[u16; 4]>, Error> {
    let components = jpeg.components();
    let step = components / 2 - 1;
    if !width.is_multiple_of(2) || !height.is_multiple_of(step) {
        return Err(InvalidRawImage);
    }
    let mut pixels = vec![[0i16; 4]; width * height];
    let mut start = 0;
    let row_len = jpeg.row_len();
    let mut jcol = row_len;
    let mut samples = &[][..];
    for _ in 0..=full {
        let end = if full == 0 || start + slice_width * 2 / components >= stride {
            stride & !1
        } else {
            start + slice_width * 2 / components
        };
        if !end.is_multiple_of(2) {
            return Err(InvalidRawImage);
        }
        for row in (0..height).step_by(step) {
            for col in (start..end).step_by(2) {
                if jcol == row_len {
                    samples = jpeg.next_row()?.ok_or(InvalidRawImage)?;
                    jcol = 0;
                }
                let block = &samples[jcol..jcol + components];
                jcol += components;
                if col >= width {
                    continue;
                }
                let i = row * width + col;
                for (c, &y) in block[..components - 2].iter().enumerate() {
                    pixels[i + (c / 2) * width + c % 2][0] = y as i16;
                }
                pixels[i][1] = (block[components - 2] as i16).wrapping_sub(16384);
                pixels[i][2] = (block[components - 1] as i16).wrapping_sub(16384);
            }
        }
        start = end;
    }
    let average = |a: i16, b: i16| ((i32::from(a) + i32::from(b) + 1) >> 1) as i16;
    for row in 0..height {
        if step == 2 && row % 2 == 1 {
            for col in (0..width).step_by(2) {
                let i = row * width + col;
                for c in 1..3 {
                    let above = pixels[i - width][c];
                    pixels[i][c] = if row + 1 == height {
                        above
                    } else {
                        average(above, pixels[i + width][c])
                    };
                }
            }
        }
        for col in (1..width).step_by(2) {
            let i = row * width + col;
            for c in 1..3 {
                let left = pixels[i - 1][c];
                pixels[i][c] = if col + 1 == width {
                    left
                } else {
                    average(left, pixels[i + 1][c])
                };
            }
        }
    }
    Ok(pixels.into_iter().map(|pixel| rgb.convert(pixel)).collect())
}
