// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/JpegDecompressor.cpp.
// Copyright (C) 2009-2014 Klaus Post and 2017 Roman Lebedev.

use crate::{adt::Point, common::RawImage, decoders::decoder_error, Result};
use lx_jpeg::{DecodeOptions, ScanlineDecoder};

pub(super) fn decode(data: &[u8], image: &mut RawImage, origin: Point) -> Result<()> {
    let mut jpeg = ScanlineDecoder::new(data, DecodeOptions::default(), None)
        .map_err(|error| decoder_error(format!("JPEG decoder error: {error}")))?;
    let cpp = image.cpp();
    if jpeg.components() != cpp {
        return Err(decoder_error("Component count doesn't match"));
    }
    if jpeg.precision() > 8 {
        return Err(decoder_error(format!(
            "JPEG decoder error: Unsupported JPEG data precision {}",
            jpeg.precision()
        )));
    }

    let remaining = image.uncropped_dimensions() - origin;
    let copy_width = jpeg.width().min(remaining.x as usize) * cpp;
    let copy_height = jpeg.height().min(remaining.y as usize);
    let offset = origin.x as usize * cpp;
    let mut row = vec![0; jpeg.width() * cpp];
    for y in 0..jpeg.height() {
        if jpeg.read_scanlines(&mut row) != 1 {
            return Err(decoder_error("JPEG Error while decompressing image."));
        }
        if y < copy_height {
            let destination = image.u16_row_mut(origin.y as usize + y, false)?;
            destination[offset..offset + copy_width].copy_from_slice(&row[..copy_width]);
        }
    }
    Ok(())
}
