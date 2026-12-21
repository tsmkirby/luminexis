// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed IiqDecoder and PhaseOneDecompressor.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2017-2019 Roman Lebedev
// Copyright (C) 2019 Robert Bridge

mod calibration;

use super::{
    decoder_error, AbstractTiffDecoder, DecoderInput, DecoderState, Family, RawDecoder,
    Registration,
};
use crate::adt::{Point, Rectangle};
use crate::bitstreams::{BitOrder, BitPump};
use crate::common::{RawImage, RawImageType};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::CameraMetadata;
use crate::Result;

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Iiq,
    check_tiff: Some(|root, file| {
        let (make, _) = root.camera_id()?;
        Ok(has_magic(file)? && matches!(make.as_ref(), "Phase One A/S" | "Phase One" | "Leaf"))
    }),
    construct,
};

pub(super) fn has_magic(file: Buffer<'_>) -> Result<bool> {
    Ok(file.subview(8, 4)?.bytes() == b"IIII")
}

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("Invalid IIQ decoder input"));
    };
    Ok(Box::new(IiqDecoder {
        tiff: AbstractTiffDecoder::new(root, file),
        black: 0,
    }))
}

struct IiqDecoder<'a> {
    tiff: AbstractTiffDecoder<'a>,
    black: u32,
}

impl RawDecoder for IiqDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.tiff.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        self.tiff.check_support(db, 0)?;
        let (make, model) = self.tiff.root.camera_id()?;
        let camera = db
            .camera(&make, &model, &self.tiff.state.image.metadata.mode)
            .ok_or_else(|| decoder_error(format!("Couldn't find camera {make} {model}")))?;
        self.tiff.state.image.cfa = camera.cfa.clone();
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let mut file = ByteStream::new(self.tiff.file.tail(8)?, Endianness::Little);
        file.skip(8)?;
        let directory = file.get::<u32>()?;
        let mut tags = file.tail_stream(directory)?;
        let count = tags.get::<u32>()?;
        tags.skip(4)?;
        let mut tags = bound_records(tags, count, 16)?;
        let (mut width, mut height, mut split_row, mut split_col) = (0, 0, 0, 0);
        let (mut format_seen, mut raw, mut offsets, mut wb, mut corrections) =
            (false, None, None, None, None);
        for _ in 0..count {
            let tag = tags.get::<u32>()?;
            tags.skip(4)?;
            let length = tags.get::<u32>()?;
            let value = tags.get::<u32>()?;
            match tag {
                0x107 => wb = Some(file.substream(value, length)?),
                0x108 => width = value,
                0x109 => height = value,
                0x10e => {
                    if format_seen {
                        return Err(decoder_error("Duplicate RawFormat tag."));
                    }
                    if value != 3 {
                        return Err(decoder_error(format!("Unsupported RawFormat: {value}")));
                    }
                    format_seen = true;
                }
                0x10f => raw = Some(file.buffer().subview(value, length)?),
                0x110 => corrections = Some(file.tail_stream(value)?),
                0x21c => offsets = Some(file.substream(value, length)?),
                0x21d => self.black = value >> 2,
                0x222 => split_col = value,
                0x224 => split_row = value,
                _ => {}
            }
        }
        if !(1..=11976).contains(&width) || !(1..=8854).contains(&height) {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({width}; {height})"
            )));
        }
        if !format_seen {
            return Err(decoder_error("Unspecified RawFormat"));
        }
        let raw = raw.ok_or_else(|| decoder_error("No raw data found"))?;
        if split_col > width || split_row > height {
            return Err(decoder_error(format!(
                "Invalid sensor quadrant split values ({split_row}, {split_col})"
            )));
        }
        let offsets = offsets
            .ok_or_else(|| decoder_error("No row offsets found"))?
            .peek_stream(height * 4)?;
        let rows = super::srw::slice_rows(offsets, raw, height as usize, true)?;
        let image = &mut self.tiff.state.image;
        image.dimensions = Point::new(width as i32, height as i32);
        decompress(image, &rows)?;
        if self.tiff.state.options.iiq_quadrant_multipliers {
            if let Some(corrections) = corrections.filter(|stream| stream.remaining() != 0) {
                calibration::apply(
                    image,
                    corrections,
                    split_row as usize,
                    split_col as usize,
                    self.black,
                )?;
            }
        }
        let mut wb = wb.ok_or_else(|| decoder_error("No white balance found"))?;
        image.metadata.white_balance = Some([wb.get()?, wb.get()?, wb.get()?, 0.0]);
        Ok(())
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let crop = Rectangle::new(Point::default(), self.tiff.state.image.dimensions);
        self.tiff.set_metadata(db, "", 0, crop)?;
        if self.black != 0 {
            self.tiff.state.image.black_level = self.black as i32;
        }
        Ok(())
    }
}

fn bound_records(stream: ByteStream<'_>, count: u32, width: u32) -> Result<ByteStream<'_>> {
    let size = count
        .checked_mul(width)
        .ok_or_else(|| decoder_error("IIQ entry table size overflow"))?;
    stream.peek_stream(size)
}

fn decompress(image: &mut RawImage, rows: &[&[u8]]) -> Result<()> {
    let width = image.dimensions.x as usize;
    if image.data_type() != RawImageType::U16 || image.cpp() != 1 || image.bpp() != 2 {
        return Err(decoder_error("Unexpected component count / data type"));
    }
    if width % 2 != 0 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({width}; {})",
            image.dimensions.y
        )));
    }
    image.create_data()?;
    let workers = std::env::var("OMP_NUM_THREADS")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, rows.len());
    let stride = image.pitch() / 2;
    let output = image.u16_storage_mut()?;
    let decode_rows = |input: &[&[u8]], output: &mut [u16]| {
        let mut errors = Vec::new();
        for (bytes, row) in input.iter().zip(output.chunks_exact_mut(stride)) {
            if let Err(error) = decompress_row(bytes, &mut row[..width]) {
                errors.push(error.message);
            }
        }
        errors
    };
    let errors = if workers == 1 {
        decode_rows(rows, output)
    } else {
        let chunk = rows.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let workers: Vec<_> = rows
                .chunks(chunk)
                .zip(output.chunks_mut(chunk * stride))
                .map(|(input, output)| scope.spawn(move || decode_rows(input, output)))
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().expect("IIQ row worker panicked"))
                .collect::<Vec<_>>()
        })
    };
    for error in errors {
        image.errors.push(error);
    }
    if let Some(error) = image.errors.first_if_at_least(1) {
        return Err(decoder_error(format!(
            "Too many errors encountered. Giving up. First Error:\n{error}"
        )));
    }
    Ok(())
}

fn decompress_row(bytes: &[u8], output: &mut [u16]) -> Result<()> {
    const LENGTHS: [u8; 10] = [8, 7, 6, 9, 11, 10, 5, 12, 14, 13];
    let mut pump = BitPump::new(bytes, BitOrder::Msb32)?;
    let mut lengths = [0; 2];
    let mut pred = [0; 2];
    let full_blocks = output.len() & !7;
    for (x, pixel) in output.iter_mut().enumerate() {
        pump.fill(32)?;
        if x >= full_blocks {
            lengths = [14; 2];
        } else if x % 8 == 0 {
            for length in &mut lengths {
                let mut zeros = 0;
                while zeros < 5 && pump.get_no_fill(1)? == 0 {
                    zeros += 1;
                }
                if x == 0 && zeros < 5 {
                    return Err(decoder_error(
                        "Can not initialize lengths. Data is corrupt.",
                    ));
                }
                if zeros != 0 {
                    *length = LENGTHS[2 * (zeros - 1) + pump.get_no_fill(1)? as usize];
                }
            }
        }
        let length = lengths[x & 1];
        let p = &mut pred[x & 1];
        if length == 14 {
            *p = pump.get_no_fill(16)? as i32;
        } else {
            *p += pump.get_no_fill(length)? as i32 + 1 - (1 << (length - 1));
        }
        *pixel = *p as u16;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitstreams::BitWriter;

    #[test]
    fn first_group_requires_both_full_length_codes() {
        // A short code terminator after one zero is forbidden in the first group.
        let mut bits = BitWriter::new(BitOrder::Msb32);
        bits.put(0b010011, 6).unwrap();
        bits.put(0, 32).unwrap();
        assert!(decompress_row(&bits.finish(), &mut [0; 8]).is_err());
    }

    #[test]
    fn length_reuse_and_literal_tail_keep_even_and_odd_predictors() {
        let mut bits = BitWriter::new(BitOrder::Msb32);
        bits.put(0b000001_000001, 12).unwrap();
        for i in 0..16 {
            if i == 8 {
                bits.put(0b11, 2).unwrap();
            }
            bits.put(if i % 2 == 0 { 4096 } else { 4093 }, 13).unwrap();
        }
        bits.put(0xabcd, 16).unwrap();
        bits.put(0x1234, 16).unwrap();
        let mut output = [0; 18];
        decompress_row(&bits.finish(), &mut output).unwrap();
        assert_eq!(
            output,
            [
                1, 65534, 2, 65532, 3, 65530, 4, 65528, 5, 65526, 6, 65524, 7, 65522, 8, 65520,
                0xabcd, 0x1234,
            ]
        );
    }

    #[test]
    fn failed_rows_are_recorded_and_do_not_stop_other_strips() {
        let mut bits = BitWriter::new(BitOrder::Msb32);
        bits.put(0, 12).unwrap();
        for pixel in 0..8 {
            bits.put(100 + pixel, 16).unwrap();
        }
        let valid = bits.finish();
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(8, 2);
        assert!(decompress(&mut image, &[&[255; 4], &valid]).is_err());
        assert_eq!(image.errors.snapshot().len(), 1);
        assert_eq!(image.u16_row(0, false).unwrap(), [0; 8]);
        assert_eq!(
            image.u16_row(1, false).unwrap(),
            [100, 101, 102, 103, 104, 105, 106, 107]
        );
    }
}
