// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/fp_dng.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{select_directory, unsigned};
use crate::tiff::{Order, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

/// Uncompressed floating-point DNG with float-to-integer conversion disabled.
pub struct FloatDng<'a> {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    data: &'a [u8],
    order: Order,
    bytes_per_sample: usize,
    offsets: TiffTag<'a>,
    block_width: usize,
    block_height: usize,
}

pub struct FloatRaster {
    /// Interleaved float samples in sensor order.
    pub samples: Vec<f32>,
    /// Maximum measured by the loader, including padding at the right tile edge.
    pub maximum: f32,
}

impl<'a> FloatDng<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let directory = select_directory(data)?;
        let tag = |id| {
            directory
                .tags
                .iter()
                .rev()
                .find(|tag| tag.id == id)
                .copied()
        };
        let integer = |id| tag(id).and_then(|tag| unsigned(tag, 0));
        let width = integer(256).ok_or(InvalidRawImage)?;
        let height = integer(257).ok_or(InvalidRawImage)?;
        let channels = integer(277).unwrap_or(1);
        let precision = integer(258).ok_or(InvalidRawImage)?;
        if !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || integer(339) != Some(3)
            || !matches!(integer(259).unwrap_or(0), 0 | 1)
            || integer(284).unwrap_or(1) != 1
            || !matches!(precision, 16 | 24 | 32)
            || !matches!(channels, 1 | 3 | 4)
            || (integer(262) == Some(32803) && channels != 1)
        {
            return Err(UnsupportedFormat);
        }
        let (offsets, block_width, block_height) = if let Some(offsets) = tag(324) {
            let w = integer(322)
                .filter(|w| (1..=width).contains(w))
                .ok_or(InvalidRawImage)?;
            let h = integer(323)
                .filter(|h| (1..=height).contains(h))
                .ok_or(InvalidRawImage)?;
            if offsets.count == 1 {
                (offsets, width, height)
            } else {
                (offsets, w, h)
            }
        } else {
            let offsets = tag(273).ok_or(InvalidRawImage)?;
            let rows = if tag(279).is_some_and(|counts| counts.count != 0) {
                integer(278)
                    .filter(|rows| (1..height).contains(rows))
                    .unwrap_or(height)
            } else {
                height
            };
            (offsets, width, rows)
        };
        let blocks = width.div_ceil(block_width) * height.div_ceil(block_height);
        if blocks > 1_000_000 || blocks > offsets.count {
            return Err(InvalidRawImage);
        }
        Ok(Self {
            width,
            height,
            channels,
            data,
            order: directory.order,
            bytes_per_sample: precision / 8,
            offsets,
            block_width,
            block_height,
        })
    }

    pub fn unpack(&self) -> Result<FloatRaster, Error> {
        let count = self
            .width
            .checked_mul(self.height)
            .and_then(|size| size.checked_mul(self.channels))
            .ok_or(InvalidRawImage)?;
        if count > 2048 * 1024 * 1024 / 4 || count > self.data.len() / self.bytes_per_sample {
            return Err(InvalidRawImage);
        }
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(count)
            .map_err(|_| InvalidRawImage)?;
        samples.resize(count, 0.0);
        let mut maximum = 0.0;
        let stride = self.block_width * self.channels * self.bytes_per_sample;
        let mut block = 0;
        for top in (0..self.height).step_by(self.block_height) {
            for left in (0..self.width).step_by(self.block_width) {
                let offset = unsigned(self.offsets, block).ok_or(InvalidRawImage)?;
                block += 1;
                let rows = self.block_height.min(self.height - top);
                let columns = self.block_width.min(self.width - left) * self.channels;
                let bytes = self
                    .data
                    .get(offset..)
                    .and_then(|tail| tail.get(..rows * stride))
                    .ok_or(InvalidRawImage)?;
                for (row, input) in bytes.chunks_exact(stride).enumerate() {
                    let start = ((top + row) * self.width + left) * self.channels;
                    let mut chunk_max = 0.0;
                    let words = self.block_width * self.channels;
                    // LibRaw expands 16- and 24-bit values backwards in its
                    // scratch row, and scans 32-bit values forwards.
                    for i in 0..words {
                        let column = if self.bytes_per_sample == 4 {
                            i
                        } else {
                            words - 1 - i
                        };
                        let offset = column * self.bytes_per_sample;
                        let word = &input[offset..offset + self.bytes_per_sample];
                        let sample = self.expand(word);
                        chunk_max = archive_max(chunk_max, sample);
                        if column < columns {
                            samples[start + column] = sample;
                        }
                    }
                    maximum = archive_max(maximum, chunk_max);
                }
            }
        }
        Ok(FloatRaster { samples, maximum })
    }

    fn expand(&self, word: &[u8]) -> f32 {
        let bits = match self.bytes_per_sample {
            2 => expand_small(u32::from(self.order.u16(word)), 5, 10, 15),
            3 => {
                let bits = match self.order {
                    Order::Little => u32::from_le_bytes([word[0], word[1], word[2], 0]),
                    Order::Big => u32::from_be_bytes([0, word[0], word[1], word[2]]),
                };
                expand_small(bits, 7, 16, 63)
            }
            _ => self.order.u32(word),
        };
        f32::from_bits(bits)
    }
}

fn archive_max(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

fn expand_small(bits: u32, exponent_bits: u32, mantissa_bits: u32, bias: i32) -> u32 {
    let sign = (bits >> (exponent_bits + mantissa_bits)) << 31;
    let limit = (1 << exponent_bits) - 1;
    let leading = 1 << mantissa_bits;
    let mut exponent = ((bits >> mantissa_bits) & limit) as i32;
    let mut mantissa = bits & (leading - 1);
    if exponent == 0 {
        if mantissa == 0 {
            return sign;
        }
        let shift = mantissa.leading_zeros() - leading.leading_zeros();
        mantissa = (mantissa << shift) & (leading - 1);
        exponent = 1 - shift as i32;
    } else if exponent == limit as i32 {
        if mantissa != 0 {
            return 0;
        }
        exponent -= 1;
        mantissa = leading - 1;
    }
    sign | (((exponent + 127 - bias) as u32) << 23) | (mantissa << (23 - mantissa_bits))
}
