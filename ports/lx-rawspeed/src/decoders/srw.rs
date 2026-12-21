// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed SrwDecoder and Samsung decompressors.
// Copyright (C) 2009-2010 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2017 Roman Lebedev

mod codecs;

use super::{
    decode_uncompressed_strips, decoder_error, AbstractTiffDecoder, DecoderInput, DecoderState,
    Family, RawDecoder, Registration,
};
use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::CameraMetadata;
use crate::tiff::{TiffRoot, TiffTag, TiffType};
use crate::Result;

const ROW_OFFSETS: TiffTag = TiffTag(40976);

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Srw,
    check_tiff: Some(|root, _| Ok(root.camera_id()?.0 == "SAMSUNG")),
    construct,
};

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("Invalid SRW decoder input"));
    };
    Ok(Box::new(SrwDecoder(AbstractTiffDecoder::new(root, file))))
}

struct SrwDecoder<'a>(AbstractTiffDecoder<'a>);

fn mode(root: &TiffRoot<'_>, db: &CameraMetadata, make: &str, model: &str) -> Result<String> {
    if let Some(bits) = root
        .ifd
        .ifds_with_tag(TiffTag::CFAPATTERN)
        .first()
        .and_then(|ifd| ifd.entry_recursive(TiffTag::BITSPERSAMPLE))
    {
        let mode = format!("{}bit", bits.get_u32(0)?);
        if db.camera(make, model, &mode).is_some() {
            return Ok(mode);
        }
    }
    Ok(String::new())
}

impl RawDecoder for SrwDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.0.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.0.root.camera_id()?;
        let mode = mode(&self.0.root, db, &make, &model)?;
        self.0
            .state
            .check_camera_supported(db, &make, &model, &mode, 3)?;
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let Self(decoder) = self;
        let raw = decoder.root.ifd.ifd_with_tag(TiffTag::STRIPOFFSETS, 0)?;
        let compression = raw.entry(TiffTag::COMPRESSION)?.get_u32(0)?;
        let bits = raw.entry(TiffTag::BITSPERSAMPLE)?.get_u32(0)?;
        let offsets = raw.entry(TiffTag::STRIPOFFSETS)?;
        if !matches!(bits, 12 | 14) {
            return Err(decoder_error("Unsupported bits per sample"));
        }
        if !matches!(compression, 32769 | 32770 | 32772 | 32773) {
            return Err(decoder_error("Unsupported compression"));
        }
        if offsets.count != 1 {
            return Err(decoder_error(format!(
                "Only one slice supported, found {}",
                offsets.count
            )));
        }
        let mislabeled = compression == 32770 && raw.entry(ROW_OFFSETS).is_err();
        let image = &mut decoder.state.image;
        if compression == 32769 || mislabeled {
            let msb = decoder
                .state
                .hints
                .bool("msb_override", mislabeled && bits == 12);
            let order = if msb { BitOrder::Msb } else { BitOrder::Lsb };
            return decode_uncompressed_strips(decoder.file, raw, image, order);
        }
        let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        image.dimensions = Point::new(width as i32, height as i32);
        let row_offsets = if compression == 32770 {
            let entry = raw.entry(ROW_OFFSETS)?;
            if entry.kind != TiffType::Long || entry.count != 1 {
                return Err(decoder_error("Entry 40976 is corrupt"));
            }
            let table = decoder.file.subview(
                entry.get_u32(0)?,
                height
                    .checked_mul(4)
                    .ok_or_else(|| decoder_error("Row offset table size overflow"))?,
            )?;
            Some(ByteStream::new(table, Endianness::Little))
        } else {
            None
        };
        let input = decoder.file.subview(
            offsets.get_u32(0)?,
            raw.entry(TiffTag::STRIPBYTECOUNTS)?.get_u32(0)?,
        )?;
        codecs::validate_image(image)?;
        match row_offsets {
            Some(rows) => codecs::decode_v0(image, rows, input),
            None if compression == 32772 => codecs::decode_v1(image, input.bytes(), bits),
            None => codecs::decode_v2(image, input, bits),
        }
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let Self(decoder) = self;
        let root = &decoder.root;
        let (make, model) = root.camera_id()?;
        let mode = mode(root, db, &make, &model)?;
        let iso = root
            .ifd
            .entry_recursive(TiffTag::ISOSPEEDRATINGS)
            .map_or(Ok(0), |entry| entry.get_u32(0))? as i32;
        let crop = Rectangle::new(Point::default(), decoder.state.image.dimensions);
        decoder
            .state
            .set_metadata(db, &make, &model, &mode, iso, crop)?;

        let levels = root
            .ifd
            .entry_recursive(TiffTag::SAMSUNG_WB_RGGBLEVELSUNCORRECTED);
        let black = root
            .ifd
            .entry_recursive(TiffTag::SAMSUNG_WB_RGGBLEVELSBLACK);
        if let (Some(levels), Some(black)) = (levels, black) {
            if levels.count == 4 && black.count == 4 {
                let mut wb = [0.0; 4];
                for (value, channel) in wb.iter_mut().zip([0, 1, 3]) {
                    *value = levels.get_float(channel)? - black.get_float(channel)?;
                }
                decoder.state.image.metadata.white_balance = Some(wb);
            }
        }
        Ok(())
    }
}

// V0 requires row order to match physical order. IIQ allows arbitrary row order.
pub(super) fn slice_rows<'a>(
    mut table: ByteStream<'_>,
    data: Buffer<'a>,
    height: usize,
    unordered: bool,
) -> Result<Vec<&'a [u8]>> {
    let mut offsets = Vec::with_capacity(height + 1);
    for row in 0..height {
        offsets.push((table.get::<u32>()?, row));
    }
    offsets.push((data.len(), height));
    if unordered {
        offsets.sort_unstable();
    }
    data.tail(offsets[0].0)?;
    let mut rows = vec![&[][..]; height];
    for pair in offsets.windows(2) {
        let [(start, row), (end, _)] = pair else {
            unreachable!()
        };
        if start >= end {
            let message = if unordered {
                "Two identical offsets found. Corrupt raw."
            } else {
                "Line offsets are out of sequence or slice is empty."
            };
            return Err(decoder_error(message));
        }
        let bytes = data.subview(*start, end - start)?.bytes();
        rows[*row] = bytes;
    }
    Ok(rows)
}
