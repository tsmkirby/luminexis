// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/fp_dng.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{select_directory, unsigned};
use crate::tiff::{Order, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};
use flate2::{Decompress, FlushDecompress, Status};

const MAX_BYTES: usize = 2048 * 1024 * 1024;

/// Uncompressed or Deflate-compressed floating-point DNG sensor data.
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
    deflate: Option<Deflate<'a>>,
    white_level: u32,
}

struct Deflate<'a> {
    byte_counts: TiffTag<'a>,
    predictor_stride: usize,
    predicted_bytes: usize,
}

pub struct FloatRaster {
    /// Interleaved float samples in sensor order.
    pub samples: Vec<f32>,
    /// Maximum measured by the loader, including padding at the right tile edge.
    pub maximum: f32,
}

pub struct IntegerRaster {
    pub samples: Vec<u16>,
    pub maximum: u32,
    pub float_maximum: f32,
    /// LibRaw's `fnorm` is zero when normalization is unnecessary.
    pub normalization: f32,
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
        let compression = integer(259).unwrap_or(0);
        if !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || integer(339) != Some(3)
            || !matches!(compression, 0 | 1 | 8)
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
        let deflate = if compression == 8 {
            let factor = match integer(317) {
                Some(34894) => 2,
                Some(34895) => 4,
                _ => 1,
            };
            let byte_counts = tag(if offsets.id == 324 { 325 } else { 279 })
                .filter(|tag| tag.count >= blocks)
                .ok_or(InvalidRawImage)?;
            Some(Deflate {
                byte_counts,
                predictor_stride: factor * channels,
                predicted_bytes: (block_width / factor) * factor * channels * (precision / 8),
            })
        } else {
            None
        };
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
            deflate,
            // The final DNG identification pass supplies a bit-depth-derived
            // white point. The shipped x86-64 shift uses the low five bits.
            white_level: integer(50717)
                .filter(|&value| value != 0)
                .map_or((1u32 << (precision & 31)) - 1, |value| value as u32),
        })
    }

    pub fn decoder_name(&self) -> &'static str {
        if self.deflate.is_some() {
            "deflate_dng_load_raw()"
        } else {
            "uncompressed_fp_dng_load_raw()"
        }
    }

    /// Read integer samples using the default LibRaw float normalization.
    pub fn unpack_integer(&self) -> Result<IntegerRaster, Error> {
        let FloatRaster { samples, maximum } = self.unpack()?;
        let limit = archive_max(archive_max(self.white_level as f32, maximum), 1.);
        let (maximum_u16, normalization, multiplier) = if !(4096. ..=32767.).contains(&limit) {
            let multiplier = 16383. / limit;
            (16383, multiplier, multiplier)
        } else {
            (self.white_level, 0., 1.)
        };
        let mut integer = Vec::new();
        integer
            .try_reserve_exact(samples.len())
            .map_err(|_| InvalidRawImage)?;
        integer.extend(
            samples
                .into_iter()
                .map(|value| (archive_max(value, 0.) * multiplier) as u16),
        );
        Ok(IntegerRaster {
            samples: integer,
            maximum: maximum_u16,
            float_maximum: maximum,
            normalization,
        })
    }

    pub fn unpack(&self) -> Result<FloatRaster, Error> {
        let count = self
            .width
            .checked_mul(self.height)
            .and_then(|size| size.checked_mul(self.channels))
            .ok_or(InvalidRawImage)?;
        if count > MAX_BYTES / 4
            || (self.deflate.is_none() && count > self.data.len() / self.bytes_per_sample)
        {
            return Err(InvalidRawImage);
        }
        let mut samples = Vec::new();
        samples
            .try_reserve_exact(count)
            .map_err(|_| InvalidRawImage)?;
        samples.resize(count, 0.0);
        let mut maximum = 0.0;
        let words = self.block_width * self.channels;
        let stride = words * self.bytes_per_sample;
        let mut decompressed = Vec::new();
        let mut inflater = Decompress::new(true);
        let mut block = 0;
        for top in (0..self.height).step_by(self.block_height) {
            for left in (0..self.width).step_by(self.block_width) {
                let offset = unsigned(self.offsets, block).ok_or(InvalidRawImage)?;
                let rows = self.block_height.min(self.height - top);
                let columns = self.block_width.min(self.width - left) * self.channels;
                let tail = self.data.get(offset..).ok_or(InvalidRawImage)?;
                if let Some(deflate) = &self.deflate {
                    let size = unsigned(deflate.byte_counts, block).ok_or(InvalidRawImage)?;
                    let input = tail.get(..size).ok_or(InvalidRawImage)?;
                    // The archive inflates after one scratch row and expands
                    // each reconstructed row into the space before its input.
                    let row_bytes = 4 * words;
                    let capacity = row_bytes
                        .checked_mul(self.block_height + 1)
                        .filter(|&size| size <= MAX_BYTES)
                        .ok_or(InvalidRawImage)?;
                    decompressed
                        .try_reserve_exact(capacity - decompressed.len())
                        .map_err(|_| InvalidRawImage)?;
                    decompressed.resize(capacity, 0);
                    inflater.reset(true);
                    if !matches!(
                        inflater.decompress(
                            input,
                            &mut decompressed[row_bytes..],
                            FlushDecompress::Finish
                        ),
                        Ok(Status::StreamEnd)
                    ) || inflater.total_out() < (rows * stride) as u64
                    {
                        return Err(InvalidRawImage);
                    }
                    for row in 0..rows {
                        let offset = row * stride;
                        let (scratch, input) = decompressed[offset..].split_at_mut(row_bytes);
                        let start = ((top + row) * self.width + left) * self.channels;
                        let row_max = deflate.expand_row(
                            scratch,
                            input,
                            self.bytes_per_sample,
                            &mut samples[start..start + columns],
                        );
                        maximum = archive_max(maximum, row_max);
                    }
                } else {
                    let bytes = tail.get(..rows * stride).ok_or(InvalidRawImage)?;
                    for (row, input) in bytes.chunks_exact(stride).enumerate() {
                        let start = ((top + row) * self.width + left) * self.channels;
                        let mut chunk_max = 0.0;
                        for i in 0..words {
                            let column = sample_position(i, words, self.bytes_per_sample);
                            let offset = column * self.bytes_per_sample;
                            let word = &input[offset..offset + self.bytes_per_sample];
                            let sample = expand(word, self.order);
                            chunk_max = archive_max(chunk_max, sample);
                            if column < columns {
                                samples[start + column] = sample;
                            }
                        }
                        maximum = archive_max(maximum, chunk_max);
                    }
                }
                block += 1;
            }
        }
        Ok(FloatRaster { samples, maximum })
    }
}

impl Deflate<'_> {
    fn expand_row(
        &self,
        scratch: &mut [u8],
        input: &mut [u8],
        bytes: usize,
        output: &mut [f32],
    ) -> f32 {
        for i in self.predictor_stride..self.predicted_bytes {
            input[i] = input[i].wrapping_add(input[i - self.predictor_stride]);
        }
        let predicted_words = self.predicted_bytes / bytes;
        for (column, word) in scratch[..self.predicted_bytes]
            .chunks_exact_mut(bytes)
            .enumerate()
        {
            for (i, out) in word.iter_mut().enumerate() {
                let plane = if bytes == 3 { i } else { bytes - 1 - i };
                *out = input[plane * predicted_words + column];
            }
        }
        let words = scratch.len() / 4;
        let order = if bytes == 3 {
            Order::Big
        } else {
            Order::Little
        };
        let mut maximum = 0.;
        for i in 0..words {
            let column = sample_position(i, words, bytes);
            let offset = column * bytes;
            let sample = expand(&scratch[offset..offset + bytes], order);
            scratch[column * 4..column * 4 + 4].copy_from_slice(&sample.to_le_bytes());
            maximum = archive_max(maximum, sample);
            if let Some(value) = output.get_mut(column) {
                *value = sample;
            }
        }
        maximum
    }
}

fn sample_position(i: usize, words: usize, bytes: usize) -> usize {
    // The narrow encodings expand backwards in place. Float32 scans forward.
    if bytes == 4 {
        i
    } else {
        words - 1 - i
    }
}

fn expand(word: &[u8], order: Order) -> f32 {
    let bits = match word.len() {
        2 => expand_small(u32::from(order.u16(word)), 5, 10, 15),
        3 => {
            let bits = match order {
                Order::Little => u32::from_le_bytes([word[0], word[1], word[2], 0]),
                Order::Big => u32::from_be_bytes([0, word[0], word[1], word[2]]),
            };
            expand_small(bits, 7, 16, 63)
        }
        _ => order.u32(word),
    };
    f32::from_bits(bits)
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
