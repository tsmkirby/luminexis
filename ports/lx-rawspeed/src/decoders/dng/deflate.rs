// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/DeflateDecompressor.cpp.
// Copyright (C) 2017 Vasily Khoroshchick.
// Floating-point byte differencing is MIT licensed, copyright 2014 Javier Celaya.

use crate::adt::{Point, Rectangle};
use crate::common::RawImage;
use crate::decoders::decoder_error;
use crate::uncompressed::extend_float;
use crate::Result;
use flate2::{Decompress, FlushDecompress, Status};

pub(super) fn decode(
    input: &[u8],
    image: &mut RawImage,
    tile: Rectangle,
    nominal: Point,
    bps: u8,
    predictor: u32,
) -> Result<()> {
    let cpp = image.cpp();
    let factor = cpp
        * match predictor {
            3 => 1,
            34894 => 2,
            34895 => 4,
            _ => {
                return Err(decoder_error(format!(
                    "Unsupported predictor {}",
                    predictor as i32
                )))
            }
        };
    let bytes_per_sample = usize::from(bps / 8);
    let width = nominal.x as usize * cpp;
    let pitch = width * bytes_per_sample;
    let capacity = pitch
        .checked_mul(nominal.y as usize)
        .ok_or_else(|| decoder_error("Deflate tile size overflow"))?;
    let used = pitch * tile.dimensions.y as usize;
    let mut data = Vec::new();
    data.try_reserve_exact(capacity)
        .map_err(|_| decoder_error("Could not allocate Deflate tile"))?;
    data.resize(capacity, 0);
    let mut inflater = Decompress::new(true);
    match inflater.decompress(input, &mut data, FlushDecompress::Finish) {
        Ok(Status::StreamEnd) if inflater.total_out() >= used as u64 => {}
        Ok(Status::StreamEnd) => return Err(decoder_error("Short Deflate tile")),
        Ok(_) => return Err(decoder_error("Deflate tile exceeds its expected size")),
        Err(_) => return Err(decoder_error("Invalid Deflate stream")),
    }

    let start = tile.position.x as usize * cpp;
    let end = start + tile.dimensions.x as usize * cpp;
    for (y, src) in data[..used].chunks_exact_mut(pitch).enumerate() {
        for i in factor..pitch {
            src[i] = src[i].wrapping_add(src[i - factor]);
        }
        let row = image.f32_row_mut(tile.position.y as usize + y, false)?;
        for (i, dst) in row[start..end].iter_mut().enumerate() {
            let mut bits = 0;
            for plane in 0..bytes_per_sample {
                bits = (bits << 8) | u32::from(src[plane * width + i]);
            }
            *dst = f32::from_bits(if bps == 32 {
                bits
            } else {
                extend_float(bits, bps)
            });
        }
    }
    Ok(())
}
