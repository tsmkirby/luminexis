// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/{Mef,Dcr,Dcs,Kdc,Erf,Sti,Threefr}Decoder.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2023 Roman Lebedev

use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::common::{RawImage, RawImageType};
use crate::decoders::{
    decoder_error, prepare_simple_tiff, AbstractTiffDecoder, DecoderInput, DecoderState, Family,
    RawDecoder, Registration,
};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::lookup::TableLookup;
use crate::metadata::{CameraMetadata, CfaColor, ColorFilterArray};
use crate::tiff::{TiffEntry, TiffIfd, TiffTag, TiffType};
use crate::uncompressed::Uncompressed;
use crate::{ErrorKind, Result};

mod hasselblad;
mod kodak;

macro_rules! tiff_family {
    ($module:ident, $family:ident, $make:literal) => {
        pub(in crate::decoders) mod $module {
            use super::*;

            pub(in crate::decoders) const REGISTRATION: Registration = Registration {
                family: Family::$family,
                check_tiff: Some(|root, _| Ok(root.camera_id()?.0 == $make)),
                construct: |input| {
                    let DecoderInput::Tiff(root, file) = input else {
                        return Err(decoder_error("Expected TIFF decoder input"));
                    };
                    Ok(Box::new(OtherTiff {
                        base: AbstractTiffDecoder::new(root, file),
                        family: Family::$family,
                    }))
                },
            };
        }
    };
}

tiff_family!(mef, Mef, "Mamiya-OP Co.,Ltd.");
tiff_family!(dcr, Dcr, "Kodak");
tiff_family!(dcs, Dcs, "KODAK");
tiff_family!(kdc, Kdc, "EASTMAN KODAK COMPANY");
tiff_family!(erf, Erf, "SEIKO EPSON CORP.");
tiff_family!(sti, Sti, "Sinar AG");
tiff_family!(threefr, Threefr, "Hasselblad");

struct OtherTiff<'a> {
    base: AbstractTiffDecoder<'a>,
    family: Family,
}

pub(in crate::decoders) fn unpack(
    data: Buffer<'_>,
    image: &mut RawImage,
    dim: Point,
    pitch: i32,
    depth: u8,
    order: BitOrder,
) -> Result<()> {
    image.dimensions = dim;
    let tile = Rectangle::new(Point::default(), dim);
    let input = ByteStream::new(data, Endianness::Little);
    let length = (dim.y as u32)
        .checked_mul(pitch as u32)
        .ok_or_else(|| crate::Error::io("Integer overflow when calculating stream length"))?;
    input.peek_bytes(length)?;
    image.create_data()?;
    Uncompressed::new(input, image, tile, pitch, depth, order)?.read()
}

fn validate_dimensions(dim: Point, max: Point, alignment: Point) -> Result<()> {
    if !dim.has_positive_area()
        || dim.x > max.x
        || dim.y > max.y
        || dim.x % alignment.x != 0
        || dim.y % alignment.y != 0
    {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({}; {})",
            dim.x, dim.y
        )));
    }
    Ok(())
}

fn dimensions(raw: &TiffIfd<'_>) -> Result<Point> {
    Ok(Point::new(
        raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)? as i32,
        raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)? as i32,
    ))
}

fn curve(entry: Option<&TiffEntry<'_>>, sizes: &[u32]) -> Result<Vec<u16>> {
    let entry = entry
        .filter(|entry| entry.kind == TiffType::Short && sizes.contains(&entry.count))
        .ok_or_else(|| decoder_error("Couldn't find the linearization table"))?;
    (0..entry.count).map(|i| entry.get_u16(i)).collect()
}

impl OtherTiff<'_> {
    fn decode_simple(&mut self) -> Result<()> {
        let max = match self.family {
            Family::Mef => Point::new(4016, 5344),
            Family::Dcr => Point::new(4516, 3012),
            Family::Dcs => Point::new(3072, 2048),
            Family::Erf => Point::new(3040, 2024),
            _ => unreachable!(),
        };
        let (raw, dim, data) = prepare_simple_tiff(&self.base, |dim| {
            validate_dimensions(dim, max, Point::new(1, 1))
        })?;
        let compression = if self.family == Family::Dcr {
            raw.entry(TiffTag::COMPRESSION)?.get_u32(0)?
        } else {
            0
        };
        let data = if matches!(self.family, Family::Mef | Family::Dcr) {
            self.base
                .file
                .tail(raw.entry(TiffTag::STRIPOFFSETS)?.get_u32(0)?)?
        } else {
            data
        };
        let ifd = &self.base.root.ifd;
        let image = &mut self.base.state.image;
        let uncorrected = self.base.state.options.uncorrected_raw_values;
        image.dimensions = dim;

        match self.family {
            Family::Mef => unpack(data, image, dim, 12 * dim.x / 8, 12, BitOrder::Msb),
            Family::Dcr => {
                if compression != 65000 {
                    return Err(decoder_error(format!(
                        "Unsupported compression {compression}"
                    )));
                }
                let private = kodak::private_ifd(ifd, TiffTag::KODAK_IFD)?;
                let values = curve(private.entry(TiffTag::KODAK_LINEARIZATION), &[1024, 4096])?;
                let table = TableLookup::new(&values, !uncorrected)?;
                if let Some(blob) = private.entry(TiffTag(0x03fd)).filter(|e| e.count == 72) {
                    let mut wb = [0.0; 4];
                    for (i, value) in wb[..3].iter_mut().enumerate() {
                        let multiplier = blob.get_u16(20 + i as u32)?;
                        if multiplier == 0 {
                            return Err(decoder_error("WB coefficient is zero!"));
                        }
                        *value = 2048.0 / f32::from(multiplier);
                    }
                    image.metadata.white_balance = Some(wb);
                }
                validate_u16_mosaic(image)?;
                validate_dimensions(dim, max, Point::new(4, 1))?;
                let depth = values.len().ilog2();
                let result =
                    kodak::decompress(data, image, depth, (!uncorrected).then_some(&table));
                image.lookup = uncorrected.then_some(table);
                result
            }
            Family::Dcs => {
                let values = curve(ifd.entry_recursive(TiffTag::GRAYRESPONSECURVE), &[256])?;
                image.lookup = Some(TableLookup::new(&values, !uncorrected)?);
                let result = (|| {
                    let tile = Rectangle::new(Point::default(), dim);
                    let input = ByteStream::new(data, Endianness::Little);
                    image.create_data()?;
                    Uncompressed::new(input, image, tile, dim.x, 8, BitOrder::Lsb)?
                        .decode_8bit(uncorrected)
                })();
                if !uncorrected {
                    image.lookup = None;
                }
                result
            }
            Family::Erf => {
                let tile = Rectangle::new(Point::default(), dim);
                let input = ByteStream::new(data, Endianness::Little);
                let pitch = 12 * dim.x / 8 + (dim.x + 2) / 10;
                image.create_data()?;
                Uncompressed::new(input, image, tile, pitch, 12, BitOrder::Msb)?
                    .decode_12bit_with_control(Endianness::Big)
            }
            _ => unreachable!(),
        }
    }

    fn decode_kdc(&mut self) -> Result<()> {
        let ifd = &self.base.root.ifd;
        let compression = ifd
            .entry_recursive(TiffTag::COMPRESSION)
            .ok_or_else(|| decoder_error("Couldn't find compression setting"))?
            .get_u32(0)?;
        if compression != 7 {
            return Err(decoder_error(format!(
                "Unsupported compression {compression}"
            )));
        }
        let private = kodak::private_ifd(ifd, TiffTag::KODAK_IFD2)?;
        let (Some(width), Some(height)) = (
            private.entry(TiffTag::KODAK_KDC_SENSOR_WIDTH),
            private.entry(TiffTag::KODAK_KDC_SENSOR_HEIGHT),
        ) else {
            return Err(decoder_error("Unable to retrieve image size"));
        };
        let dim = Point::new(width.get_u32(0)? as i32, height.get_u32(0)? as i32);
        self.base.state.image.dimensions = dim;
        validate_dimensions(dim, Point::new(4304, 3221), Point::new(1, 1))?;

        let offsets = ifd
            .entry_recursive(TiffTag::KODAK_KDC_OFFSET)
            .filter(|entry| entry.count >= 13)
            .ok_or_else(|| decoder_error("Couldn't find the KDC offset"))?;
        let mut offset = offsets
            .get_u32(4)?
            .checked_add(offsets.get_u32(12)?)
            .ok_or_else(|| decoder_error("Offset is too large."))?;
        if self.base.state.hints.get("easyshare_offset_hack").is_some() {
            offset = if offset < 0x15000 { 0x15000 } else { 0x17000 };
        }
        let data = self.base.file.tail(offset)?;
        unpack(
            data,
            &mut self.base.state.image,
            dim,
            12 * dim.x / 8,
            12,
            BitOrder::Msb,
        )
    }

    fn decode_medium_format(&mut self) -> Result<()> {
        let (offsets, counts, index, max, alignment, order) = if self.family == Family::Sti {
            (
                TiffTag::TILEOFFSETS,
                TiffTag::TILEBYTECOUNTS,
                0,
                Point::new(4992, 6668),
                Point::new(2, 2),
                BitOrder::Msb,
            )
        } else {
            (
                TiffTag::STRIPOFFSETS,
                TiffTag::STRIPBYTECOUNTS,
                1,
                Point::new(12000, 8842),
                Point::new(2, 1),
                BitOrder::Lsb,
            )
        };
        let raw = self.base.root.ifd.ifd_with_tag(offsets, index)?;
        let dim = dimensions(raw)?;
        let compression = raw.entry(TiffTag::COMPRESSION)?.get_u32(0)?;
        let image = &mut self.base.state.image;
        image.dimensions = dim;
        match compression {
            1 => {
                validate_u16_mosaic(image)?;
                validate_dimensions(dim, max, alignment)?;
                let offset = raw.entry(offsets)?.get_u32(0)?;
                let count = raw.entry(counts)?.get_u32(0)?;
                let data = self.base.file.subview(offset, count)?;
                unpack(data, image, dim, 2 * dim.x, 16, order)
            }
            7 if self.family == Family::Threefr => {
                let offset = raw.entry(offsets)?.get_u32(0)?;
                let data = self.base.file.tail(offset)?;
                validate_u16_mosaic(image)?;
                validate_dimensions(dim, max, alignment)?;
                hasselblad::decode(data, image)
            }
            _ => Err(decoder_error("Unexpected compression type.")),
        }
    }

    fn metadata_kdc(&mut self) -> Result<()> {
        let ifd = &self.base.root.ifd;
        let image = &mut self.base.state.image;
        if ifd.entry_recursive(TiffTag::KODAK_IFD2).is_some() {
            let result = (|| {
                let private = kodak::private_ifd(ifd, TiffTag::KODAK_IFD2)?;
                if let Some(wb) = private
                    .entry(TiffTag::KODAK_KDC_WB)
                    .filter(|e| e.count == 3)
                {
                    let get = |i| {
                        wb.get_float(i).map_err(|mut error| {
                            if error.kind == ErrorKind::TiffParser {
                                // The archive retains the originating C++ signature in this warning.
                                error.message = format!(
                                    "float rawspeed::TiffEntry::getFloat(uint32_t) const, line 265: {}",
                                    error.message
                                );
                            }
                            error
                        })
                    };
                    image.metadata.white_balance = Some([get(0)?, get(1)?, get(2)?, 0.0]);
                }
                Ok::<(), crate::Error>(())
            })();
            if let Err(error) = result {
                if error.kind != ErrorKind::TiffParser {
                    return Err(error);
                }
                image.errors.push(error.message);
            }
        }
        if let Some(wb) = ifd
            .entry_recursive(TiffTag::KODAKWB)
            .filter(|e| matches!(e.count, 734 | 1502))
        {
            let red = u16::from_be_bytes([wb.get_byte(148)?, wb.get_byte(149)?]);
            let blue = u16::from_be_bytes([wb.get_byte(150)?, wb.get_byte(151)?]);
            image.metadata.white_balance =
                Some([f32::from(red) / 256.0, 1.0, f32::from(blue) / 256.0, 0.0]);
        }
        Ok(())
    }

    fn metadata_threefr(&mut self) -> Result<()> {
        let ifd = &self.base.root.ifd;
        let image = &mut self.base.state.image;
        if let Some(level) = ifd
            .entry_recursive(TiffTag::BLACKLEVEL)
            .filter(|e| e.count == 1)
        {
            image.black_level = level.get_float(0)? as i32;
        }
        if let Some(level) = ifd
            .entry_recursive(TiffTag::WHITELEVEL)
            .filter(|e| e.count == 1)
        {
            image.white_point = Some(level.get_float(0)? as i32);
        }
        if let Some(neutral) = ifd
            .entry_recursive(TiffTag::ASSHOTNEUTRAL)
            .filter(|e| e.count == 3)
        {
            let mut wb = [0.0; 4];
            for (i, coefficient) in wb[..3].iter_mut().enumerate() {
                let divisor = neutral.get_float(i as u32)?;
                if divisor == 0.0 {
                    return Err(decoder_error("Can not decode WB, multiplier is zero/"));
                }
                *coefficient = 1.0 / divisor;
            }
            image.metadata.white_balance = Some(wb);
        }
        Ok(())
    }
}

fn validate_u16_mosaic(image: &RawImage) -> Result<()> {
    if image.data_type() != RawImageType::U16 || image.cpp() != 1 {
        return Err(decoder_error("Unexpected component count / data type"));
    }
    Ok(())
}

impl RawDecoder for OtherTiff<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.base.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        self.base.check_support(db, 0)
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        match self.family {
            Family::Mef | Family::Dcr | Family::Dcs | Family::Erf => self.decode_simple(),
            Family::Kdc => self.decode_kdc(),
            Family::Sti | Family::Threefr => self.decode_medium_format(),
            _ => unreachable!(),
        }
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let image = &mut self.base.state.image;
        if self.family == Family::Threefr {
            use CfaColor::{Blue, Green, Red};
            image.cfa =
                ColorFilterArray::with_colors(Point::new(2, 2), &[Red, Green, Green, Blue])?;
        }
        let full = Rectangle::new(Point::default(), image.dimensions);
        self.base.set_metadata(db, "", 0, full)?;
        match self.family {
            Family::Kdc => self.metadata_kdc(),
            Family::Threefr => self.metadata_threefr(),
            Family::Erf => {
                if let Some(wb) = self
                    .base
                    .root
                    .ifd
                    .entry_recursive(TiffTag::EPSONWB)
                    .filter(|e| e.count == 256)
                {
                    self.base.state.image.metadata.white_balance = Some([
                        f32::from(wb.get_u16(24)?) * 508.0 * 1.078 / 65536.0,
                        1.0,
                        f32::from(wb.get_u16(25)?) * 382.0 * 1.173 / 65536.0,
                        0.0,
                    ]);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
