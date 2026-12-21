// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/dng.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{select_directory, unsigned};
use crate::output::gamma_curve;
use crate::tiff::TiffTag;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

/// 8-bit, three-component lossy JPEG LinearRaw DNG.
pub struct LossyDng<'a> {
    pub width: usize,
    pub height: usize,
    data: &'a [u8],
    offsets: TiffTag<'a>,
    lengths: TiffTag<'a>,
    tile_width: usize,
    tile_height: usize,
    opcodes: Option<TiffTag<'a>>,
}

impl<'a> LossyDng<'a> {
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
        if integer(259) != Some(34892)
            || integer(262) != Some(34892)
            || integer(258) != Some(8)
            || integer(277) != Some(3)
            || integer(284).unwrap_or(1) != 1
            || !matches!(integer(339).unwrap_or(1), 0 | 1)
        {
            return Err(UnsupportedFormat);
        }
        let width = integer(256)
            .filter(|w| (22..=64000).contains(w))
            .ok_or(UnsupportedFormat)?;
        let height = integer(257)
            .filter(|h| (22..=64000).contains(h))
            .ok_or(UnsupportedFormat)?;
        let (offsets, lengths, tile_width, tile_height) = if let Some(offsets) = tag(324) {
            let lengths = tag(325).ok_or(InvalidRawImage)?;
            if offsets.count > 1 {
                let w = integer(322).filter(|&w| w != 0).ok_or(InvalidRawImage)?;
                let h = integer(323).filter(|&h| h != 0).ok_or(InvalidRawImage)?;
                (offsets, lengths, w, h)
            } else {
                (offsets, lengths, width, height)
            }
        } else {
            let offsets = tag(273).ok_or(InvalidRawImage)?;
            if offsets.count != 1 {
                return Err(UnsupportedFormat);
            }
            (offsets, tag(279).ok_or(InvalidRawImage)?, width, height)
        };
        let tiles = width.div_ceil(tile_width) * height.div_ceil(tile_height);
        if tiles > offsets.count || tiles > lengths.count {
            return Err(InvalidRawImage);
        }
        Ok(Self {
            width,
            height,
            data,
            offsets,
            lengths,
            tile_width,
            tile_height,
            opcodes: tag(51009),
        })
    }

    pub fn unpack(&self) -> Result<Vec<[u16; 4]>, Error> {
        let curves = if let Some(tag) = self.opcodes {
            polynomial_curves(tag.bytes)?
        } else {
            let table = gamma_curve([1. / 2.4, 12.92], 255, 256, true);
            [table.as_slice().try_into().map_err(|_| InvalidRawImage)?; 3]
        };
        let count = self
            .width
            .checked_mul(self.height)
            .filter(|&n| n <= 256 * 1024 * 1024)
            .ok_or(InvalidRawImage)?;
        let mut raster = Vec::new();
        raster
            .try_reserve_exact(count)
            .map_err(|_| InvalidRawImage)?;
        raster.resize(count, [0; 4]);
        let mut index = 0;
        for top in (0..self.height).step_by(self.tile_height) {
            for left in (0..self.width).step_by(self.tile_width) {
                let offset = unsigned(self.offsets, index).ok_or(InvalidRawImage)?;
                let size = unsigned(self.lengths, index).ok_or(InvalidRawImage)?;
                index += 1;
                let input = self
                    .data
                    .get(offset..)
                    .and_then(|tail| tail.get(..size))
                    .ok_or(InvalidRawImage)?;
                let image = lx_jpeg::decode(
                    input,
                    lx_jpeg::DecodeOptions {
                        max_samples: self
                            .tile_width
                            .saturating_mul(self.tile_height)
                            .saturating_mul(3)
                            .min(256 * 1024 * 1024),
                        ..Default::default()
                    },
                )
                .map_err(|_| InvalidRawImage)?;
                if image.precision != 8 || image.components != 3 {
                    return Err(InvalidRawImage);
                }
                let width = image.width as usize;
                let rows = (image.height as usize).min(self.height - top);
                let columns = width.min(self.width - left);
                for (y, row) in image.samples.chunks_exact(width * 3).take(rows).enumerate() {
                    let start = (top + y) * self.width + left;
                    for (rgb, pixel) in row
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .zip(&mut raster[start..start + columns])
                    {
                        for channel in 0..3 {
                            pixel[channel] = curves[channel][usize::from(rgb[channel])];
                        }
                    }
                }
            }
        }
        Ok(raster)
    }
}

fn read_u32(input: &[u8], offset: usize) -> Result<u32, Error> {
    let bytes = input
        .get(offset..)
        .and_then(|tail| tail.first_chunk())
        .ok_or(InvalidRawImage)?;
    Ok(u32::from_be_bytes(*bytes))
}

fn polynomial_curves(mut input: &[u8]) -> Result<[[u16; 256]; 3], Error> {
    let count = read_u32(input, 0)?;
    input = &input[4..];
    let mut curves = [None; 3];
    for _ in 0..count {
        let id = read_u32(input, 0)?;
        let bytes = read_u32(input, 12)? as usize;
        input = &input[16..];
        let (payload, next) = input.split_at_checked(bytes).ok_or(InvalidRawImage)?;
        input = next;
        if id != 8 {
            continue;
        }
        let channel = read_u32(payload, 16)? as usize;
        let degree = read_u32(payload, 32)? as usize;
        if channel >= 3 || degree > 8 {
            return Err(UnsupportedFormat);
        }
        let data = payload
            .get(36..36 + (degree + 1) * 8)
            .ok_or(InvalidRawImage)?;
        let mut coefficients = [0.; 9];
        for (out, bytes) in coefficients.iter_mut().zip(data.as_chunks::<8>().0) {
            *out = f64::from_be_bytes(*bytes);
        }
        curves[channel] = Some(std::array::from_fn(|i| {
            let x = i as f64 * (1. / 255.);
            let value = coefficients[..=degree]
                .iter()
                .enumerate()
                .map(|(power, &coefficient)| coefficient * x.powf(power as f64))
                .sum::<f64>();
            (value * 65535.) as i32 as u16
        }));
    }
    let [Some(red), Some(green), Some(blue)] = curves else {
        return Err(UnsupportedFormat);
    };
    Ok([red, green, blue])
}
