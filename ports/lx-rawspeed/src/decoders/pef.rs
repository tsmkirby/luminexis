// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from RawSpeed decoders/PefDecoder.cpp and decoders/PefDecoder.h.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2015 Pedro Côrte-Real

use super::{
    decode_uncompressed_strips, decoder_error, AbstractTiffDecoder, DecoderInput, DecoderState,
    Family, RawDecoder, Registration,
};
use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::io::Buffer;
use crate::metadata::{CameraMetadata, CfaColor, ColorFilterArray};
use crate::tiff::{TiffRoot, TiffTag, TiffType};
use crate::Result;

mod decompress;
use decompress::PentaxDecompressor;

const PENTAX_BLACK: TiffTag = TiffTag(0x0200);
const PENTAX_WHITE_BALANCE: TiffTag = TiffTag(0x0201);
const PENTAX_HUFFMAN: TiffTag = TiffTag(0x0220);

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Pef,
    check_tiff: Some(is_pef),
    construct,
};

fn is_pef(root: &TiffRoot<'_>, _: Buffer<'_>) -> Result<bool> {
    let (make, _) = root.camera_id()?;
    Ok(matches!(
        make.as_ref(),
        "PENTAX Corporation" | "RICOH IMAGING COMPANY, LTD." | "PENTAX" | "SAMSUNG TECHWIN"
    ))
}

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("Invalid PEF decoder input"));
    };
    Ok(Box::new(PefDecoder(AbstractTiffDecoder::new(root, file))))
}

struct PefDecoder<'a>(AbstractTiffDecoder<'a>);

impl RawDecoder for PefDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.0.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        self.0.check_support(db, 3)
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let AbstractTiffDecoder { root, file, state } = &mut self.0;
        let raw = root.ifd.ifd_with_tag(TiffTag::STRIPOFFSETS, 0)?;
        let image = &mut state.image;
        match raw.entry(TiffTag::COMPRESSION)?.get_u32(0)? {
            1 | 32773 => return decode_uncompressed_strips(*file, raw, image, BitOrder::Msb),
            65535 => {}
            _ => return Err(decoder_error("Unsupported compression")),
        }

        if let Ok(photo) = raw.entry(TiffTag::PHOTOMETRICINTERPRETATION) {
            image.is_cfa = photo.get_u16(0)? != 34892;
        }
        let offsets = raw.entry(TiffTag::STRIPOFFSETS)?;
        let counts = raw.entry(TiffTag::STRIPBYTECOUNTS)?;
        if offsets.count != 1 {
            return Err(decoder_error(format!(
                "Multiple Strips found: {}",
                offsets.count
            )));
        }
        if counts.count != offsets.count {
            return Err(decoder_error(format!(
                "Byte count number does not match strip size: count:{}, strips:{} ",
                counts.count, offsets.count
            )));
        }
        let data = file.subview(offsets.get_u32(0)?, counts.get_u32(0)?)?;
        let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        image.dimensions = Point::new(width as i32, height as i32);
        let table = root.ifd.entry_recursive(PENTAX_HUFFMAN);
        if table.is_some_and(|entry| entry.kind != TiffType::Undefined) {
            return Err(decoder_error("Unknown Huffman table type."));
        }
        let codec = PentaxDecompressor::new(image, table.map(|entry| entry.data()))?;
        image.create_data()?;
        codec.decompress(image, data.bytes())
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        use CfaColor::{Blue, Green, Red};
        let decoder = &mut self.0;
        let image = &mut decoder.state.image;
        image.cfa = ColorFilterArray::with_colors(Point::new(2, 2), &[Red, Green, Green, Blue])?;
        let iso = decoder
            .root
            .ifd
            .entry_recursive(TiffTag::ISOSPEEDRATINGS)
            .map_or(Ok(0), |entry| entry.get_u32(0))? as i32;
        let default_crop = Rectangle::new(Point::default(), image.dimensions);
        decoder.set_metadata(db, "", iso, default_crop)?;

        let image = &mut decoder.state.image;
        if let Some(black) = decoder.root.ifd.entry_recursive(PENTAX_BLACK) {
            if black.count == 4 {
                let levels = image.black_level_separate.get_or_insert([0; 4]);
                for (index, level) in levels.iter_mut().enumerate() {
                    *level = black.get_u32(index as u32)? as i32;
                }
            }
        }
        if let Some(wb) = decoder.root.ifd.entry_recursive(PENTAX_WHITE_BALANCE) {
            if wb.count == 4 {
                image.metadata.white_balance = Some([
                    wb.get_u32(0)? as f32,
                    wb.get_u32(1)? as f32,
                    wb.get_u32(3)? as f32,
                    0.0,
                ]);
            }
        }
        Ok(())
    }
}
