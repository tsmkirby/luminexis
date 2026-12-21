// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/kodak_decoders.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::decoders::dng::lossless_jpeg::{difference, Bits, Huffman};
use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

#[derive(Clone, Copy)]
enum ColorPacking {
    Rgb65000,
    Ycbcr65000,
    C330 { skip_blocks: bool },
    C603,
}

/// Kodak full-colour TIFF and headerless YCbCr layouts.
pub struct KodakColor<'a> {
    pub width: usize,
    pub height: usize,
    order: Order,
    packing: ColorPacking,
    data: &'a [u8],
    curve: Option<TiffTag<'a>>,
}

impl<'a> KodakColor<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, root) = match TiffDirectory::header(data) {
            Ok(header) => header,
            Err(_) => {
                let (width, height, packing) = match data.len() {
                    2_247_168 | 3_370_752 => (
                        1216,
                        912,
                        ColorPacking::C330 {
                            skip_blocks: data.len() == 3_370_752,
                        },
                    ),
                    460_800 => (640, 480, ColorPacking::C603),
                    9_116_448 => (2848, 2134, ColorPacking::C603),
                    _ => return Err(UnsupportedFormat),
                };
                return Ok(Self {
                    width,
                    height,
                    order: Order::Little,
                    packing,
                    data,
                    curve: None,
                });
            }
        };
        let directories = image_directories(data, order, root)?;
        let root = super::tags(directories.first().ok_or(UnsupportedFormat)?)?;
        let make = super::field(&root, 271).ok_or(UnsupportedFormat)?.bytes;
        if !make.starts_with(b"Kodak") && !make.starts_with(b"EASTMAN KODAK") {
            return Err(UnsupportedFormat);
        }
        let mut selected = None;
        for directory in directories {
            let tags = super::tags(&directory)?;
            let field = |id| super::field(&tags, id);
            let value = |id| field(id).and_then(|tag| tag.unsigned(0));
            if value(259) != Some(65000) || value(254).unwrap_or(0) != 0 {
                continue;
            }
            let (Some(width), Some(height), Some(at), Some(photo @ (2 | 6))) =
                (value(256), value(257), value(273), value(262))
            else {
                continue;
            };
            let ycbcr = photo == 6;
            let (width, height) = if ycbcr {
                (width.next_multiple_of(2), height.next_multiple_of(2))
            } else {
                (width, height)
            };
            if !(22..=64000).contains(&width)
                || !(22..=64000).contains(&height)
                || width as u64 * height as u64 * 8 > 2048 * 1024 * 1024
            {
                return Err(InvalidRawImage);
            }
            if selected
                .as_ref()
                .is_none_or(|current: &Self| width * height > current.width * current.height)
            {
                selected = Some(Self {
                    width,
                    height,
                    order,
                    packing: if ycbcr {
                        ColorPacking::Ycbcr65000
                    } else {
                        ColorPacking::Rgb65000
                    },
                    data: data.get(at..).ok_or(InvalidRawImage)?,
                    curve: field(50712).or_else(|| super::field(&root, 50712)),
                });
            }
        }
        selected.ok_or(UnsupportedFormat)
    }

    pub fn decoder_name(&self) -> &'static str {
        match self.packing {
            ColorPacking::Rgb65000 => "kodak_rgb_load_raw()",
            ColorPacking::Ycbcr65000 => "kodak_ycbcr_load_raw()",
            ColorPacking::C330 { .. } | ColorPacking::C603 => "kodak_yrgb_load_raw()",
        }
    }

    pub fn unpack(&self) -> Result<Vec<[u16; 4]>, Error> {
        let ycbcr = match self.packing {
            ColorPacking::C330 { skip_blocks } => return self.unpack_8bit(Some(skip_blocks)),
            ColorPacking::C603 => return self.unpack_8bit(None),
            ColorPacking::Ycbcr65000 => true,
            ColorPacking::Rgb65000 => false,
        };
        let mut data = self.data;
        let mut output = vec![[0; 4]; self.width * self.height];
        let mut deltas = [0i32; 768];
        let (rows, cols) = if ycbcr { (2, 128) } else { (1, 256) };
        for y in (0..self.height).step_by(rows) {
            for x in (0..self.width).step_by(cols) {
                let width = (self.width - x).min(cols);
                let len = 3 * width;
                let block = &mut deltas[..len.next_multiple_of(8)];
                block.fill(0);
                let absolute = decode_block(&mut data, self.order, block, len)?;
                if ycbcr {
                    let (mut luma, mut cb, mut cr) = ([0; 2], 0, 0);
                    for (pair, samples) in block[..len].as_chunks::<6>().0.iter().enumerate() {
                        cb += samples[4];
                        cr += samples[5];
                        let green = -((cb + cr + 2) >> 2);
                        let chroma = [green + cr, green, green + cb];
                        for (row, predictor) in luma.iter_mut().enumerate() {
                            for col in 0..2 {
                                *predictor += samples[row * 2 + col];
                                if !(0..1024).contains(predictor) {
                                    return Err(InvalidRawImage);
                                }
                                let pixel =
                                    &mut output[(y + row) * self.width + x + 2 * pair + col];
                                for (slot, offset) in pixel.iter_mut().zip(chroma) {
                                    *slot = curve_sample(
                                        self.curve,
                                        (*predictor + offset).clamp(0, 4095) as usize,
                                    )?;
                                }
                            }
                        }
                    }
                } else {
                    let mut rgb = [0; 3];
                    let start = y * self.width + x;
                    for (pixel, samples) in output[start..start + width]
                        .iter_mut()
                        .zip(block[..len].as_chunks::<3>().0)
                    {
                        for (slot, (&delta, predictor)) in
                            pixel.iter_mut().zip(samples.iter().zip(&mut rgb))
                        {
                            let sample = if absolute {
                                delta
                            } else {
                                *predictor += delta;
                                *predictor
                            };
                            if !(0..4096).contains(&sample) {
                                return Err(InvalidRawImage);
                            }
                            *slot = sample as u16;
                        }
                    }
                }
            }
        }
        Ok(output)
    }

    fn unpack_8bit(&self, c330: Option<bool>) -> Result<Vec<[u16; 4]>, Error> {
        let curve = crate::output::gamma_curve([0., 3.875], 255, 256, true);
        let mut output = vec![[0; 4]; self.width * self.height];
        for (row, line) in output.chunks_exact_mut(self.width).enumerate() {
            let stripe = if let Some(skip) = c330 {
                const RAW_WIDTH: usize = 1232;
                let start = row * RAW_WIDTH * 2 + usize::from(skip) * (row / 32) * RAW_WIDTH * 32;
                self.data.get(start..start + RAW_WIDTH * 2)
            } else {
                let start = (row / 2) * self.width * 3;
                self.data.get(start..start + self.width * 3)
            }
            .ok_or(InvalidRawImage)?;
            for (col, pixel) in line.iter_mut().enumerate() {
                let (y, cb, cr) = if c330.is_some() {
                    let chroma = (col & !1) * 2;
                    (stripe[2 * col], stripe[chroma + 1], stripe[chroma + 3])
                } else {
                    let chroma = self.width + (col & !1);
                    (
                        stripe[(row & 1) * self.width * 2 + col],
                        stripe[chroma],
                        stripe[chroma + 1],
                    )
                };
                let cb = i32::from(cb) - 128;
                let cr = i32::from(cr) - 128;
                let green = i32::from(y) - ((cb + cr + 2) >> 2);
                for (sample, value) in pixel.iter_mut().zip([green + cr, green, green + cb]) {
                    *sample = curve[value.clamp(0, 255) as usize];
                }
            }
        }
        Ok(output)
    }
}

pub(super) fn decode_dc120(data: &[u8], width: usize, height: usize) -> Result<Vec<u16>, Error> {
    let stream = data.get(..width * height).ok_or(InvalidRawImage)?;
    let mut pixels = Vec::with_capacity(stream.len());
    for (y, row) in stream.chunks_exact(width).enumerate() {
        let phase = y & 3;
        let shift = (y * [162, 192, 187, 92][phase] + [0, 636, 424, 212][phase]) % width;
        let (left, right) = row.split_at(shift);
        pixels.extend(right.iter().chain(left).copied().map(u16::from));
    }
    Ok(pixels)
}

pub(super) fn decode_dc120_jpeg(
    data: &[u8],
    width: usize,
    height: usize,
) -> Result<Vec<u16>, Error> {
    let mut jpeg = data.to_vec();
    for pair in jpeg.as_chunks_mut::<2>().0 {
        pair.swap(0, 1);
    }
    let decoded = lx_jpeg::decode(
        &jpeg,
        lx_jpeg::DecodeOptions {
            max_blocks: width.div_ceil(8) * height.div_ceil(8) * 3,
            max_samples: width * height * 3 / 2,
            ..Default::default()
        },
    )
    .map_err(|_| InvalidRawImage)?;
    if decoded.width as usize != width
        || decoded.height as usize != height / 2
        || decoded.precision != 8
        || decoded.components != 3
        || decoded.samples.len() != width * height * 3 / 2
    {
        return Err(InvalidRawImage);
    }
    let mut pixels = vec![0; width * height];
    for (source, rows) in decoded
        .samples
        .chunks_exact(width * 3)
        .zip(pixels.chunks_exact_mut(width * 2))
    {
        let (upper, lower) = rows.split_at_mut(width);
        for ((&[r0, g0, b0, r1, g1, b1], upper), lower) in source
            .as_chunks::<6>()
            .0
            .iter()
            .zip(upper.as_chunks_mut::<2>().0)
            .zip(lower.as_chunks_mut::<2>().0)
        {
            *upper = [g0 << 1, r0 + r1];
            *lower = [b0 + b1, g1 << 1];
        }
    }
    Ok(pixels)
}

pub(super) fn decode_262(
    data: &[u8],
    offset: usize,
    width: usize,
    height: usize,
    curve: Option<TiffTag<'_>>,
) -> Result<Vec<u16>, Error> {
    const TREES: [[u8; 26]; 2] = [
        [
            0, 1, 5, 1, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9,
        ],
        [
            0, 3, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9,
        ],
    ];
    let trees = [
        Huffman::read(&mut TREES[0].as_slice())?,
        Huffman::read(&mut TREES[1].as_slice())?,
    ];
    let table = data
        .get(offset..)
        .and_then(|tail| tail.get(..4 * ((height + 63) >> 5)))
        .ok_or(InvalidRawImage)?;
    let mut pixels = Vec::with_capacity(width * height);
    let mut strip = vec![0; width * 32];
    let stride = width as isize;
    for (index, entry) in table
        .as_chunks::<4>()
        .0
        .iter()
        .take(height.div_ceil(32))
        .enumerate()
    {
        let start = Order::Big.u32(entry) as usize;
        let mut bits = Bits::new_unstuffed(data.get(start..).ok_or(InvalidRawImage)?);
        let rows = 32.min(height - index * 32);
        for y in 0..rows {
            for x in 0..width {
                let position = (y * width + x) as isize;
                let chess = (y + x) & 1;
                let (mut a, mut b) = if chess == 1 {
                    (position - 2, position - 2 * stride)
                } else {
                    (position - stride - 1, position - stride + 1)
                };
                if x <= chess {
                    a = -1;
                }
                if a < 0 {
                    a = b;
                }
                if b < 0 {
                    b = a;
                }
                if a < 0 && x > 1 {
                    a = position - 2;
                    b = a;
                }
                let predictor = if a < 0 {
                    0
                } else {
                    (strip[a as usize] + strip[b as usize]) >> 1
                };
                let sample = predictor + difference(&trees[chess], &mut bits, 0)?;
                if !(0..256).contains(&sample) {
                    return Err(InvalidRawImage);
                }
                strip[position as usize] = sample;
                pixels.push(curve_sample(curve, sample as usize)?);
            }
        }
    }
    Ok(pixels)
}

fn curve_sample(curve: Option<TiffTag<'_>>, index: usize) -> Result<u16, Error> {
    match curve.filter(|tag| tag.count != 0) {
        Some(tag) => tag.word(index.min(tag.count - 1)).ok_or(InvalidRawImage),
        None => Ok(index as u16),
    }
}

pub(super) fn decode(
    mut data: &[u8],
    order: Order,
    width: usize,
    height: usize,
    curve: Option<TiffTag<'_>>,
) -> Result<Vec<u16>, Error> {
    let mut pixels = Vec::with_capacity(width * height);
    for _ in 0..height {
        for start in (0..width).step_by(256) {
            let len = (width - start).min(256);
            let mut block = [0; 264];
            let absolute =
                decode_block(&mut data, order, &mut block[..len.next_multiple_of(8)], len)?;
            let mut pred = [0; 2];
            for (i, &sample) in block[..len].iter().enumerate() {
                let index = if absolute {
                    sample
                } else {
                    pred[i % 2] += sample;
                    pred[i % 2]
                };
                let index = usize::try_from(index).map_err(|_| InvalidRawImage)?;
                if index >= 65535 {
                    return Err(InvalidRawImage);
                }
                let value = curve_sample(curve, index)?;
                if value > 4095 {
                    return Err(InvalidRawImage);
                }
                pixels.push(value);
            }
        }
    }
    Ok(pixels)
}

fn decode_block(
    data: &mut &[u8],
    order: Order,
    out: &mut [i32],
    len: usize,
) -> Result<bool, Error> {
    let count = len.next_multiple_of(4);
    let (lengths, stream) = data.split_at_checked(count / 2).ok_or(InvalidRawImage)?;
    if lengths.iter().any(|byte| byte & 15 > 12 || byte >> 4 > 12) {
        for block in out.as_chunks_mut::<8>().0 {
            let (raw, tail) = data.split_first_chunk::<12>().ok_or(InvalidRawImage)?;
            *data = tail;
            for (i, word) in raw.as_chunks::<2>().0.iter().enumerate() {
                let word = order.u16(word);
                block[i % 2] |= i32::from(word >> 12) << (8 - 4 * (i / 2));
                block[i + 2] = i32::from(word & 0xfff);
            }
        }
        return Ok(true);
    }
    *data = stream;
    let mut buffer = 0u64;
    let mut available = 0;
    if count % 8 == 4 {
        let (first, tail) = data.split_first_chunk::<2>().ok_or(InvalidRawImage)?;
        *data = tail;
        buffer = u64::from(u16::from_be_bytes(*first));
        available = 16;
    }
    for (i, diff) in out[..count].iter_mut().enumerate() {
        let length = u32::from((lengths[i / 2] >> (4 * (i % 2))) & 15);
        if available < length {
            let (&[a, b, c, d], tail) = data.split_first_chunk::<4>().ok_or(InvalidRawImage)?;
            *data = tail;
            buffer |= u64::from(u32::from_be_bytes([c, d, a, b])) << available;
            available += 32;
        }
        let mask = (1 << length) - 1;
        let mut value = (buffer & mask) as i32;
        buffer >>= length;
        available -= length;
        if length != 0 && value < 1 << (length - 1) {
            value -= mask as i32;
        }
        *diff = value;
    }
    Ok(false)
}
