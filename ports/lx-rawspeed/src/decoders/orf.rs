// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/OrfDecoder and tiff/{TiffIFD,TiffEntry}.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2017 Axel Waggershauser
// Copyright (C) 2017-2018 Roman Lebedev

mod olympus_decompressor;

use super::{
    decoder_error, AbstractTiffDecoder, DecoderInput, DecoderState, Family, RawDecoder,
    Registration,
};
use crate::adt::{Point, Rectangle};
use crate::bitstreams::{BitOrder, BitPump};
use crate::common::RawImage;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::{CameraMetadata, CfaColor};
use crate::tiff::{tiff_error, TiffEntry, TiffIfd, TiffRoot, TiffTag, TiffType};
use crate::uncompressed::Uncompressed;
use crate::{ErrorKind, Result};

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Orf,
    check_tiff: Some(is_orf),
    construct,
};

const WHITE_BALANCE: TiffTag = TiffTag(0x0100);
const BLACK_LEVELS: TiffTag = TiffTag(0x0600);
const VALID_BITS: TiffTag = TiffTag(0x0611);

fn is_orf(root: &TiffRoot<'_>, _: Buffer<'_>) -> Result<bool> {
    let (make, _) = root.camera_id()?;
    Ok(matches!(
        make.as_ref(),
        "OLYMPUS IMAGING CORP."
            | "OLYMPUS CORPORATION"
            | "OLYMPUS OPTICAL CO.,LTD"
            | "OM Digital Solutions"
    ))
}

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("ORF requires TIFF input"));
    };
    Ok(Box::new(OrfDecoder(AbstractTiffDecoder::new(root, file))))
}

struct OrfDecoder<'a>(AbstractTiffDecoder<'a>);

impl RawDecoder for OrfDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.0.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        self.0.check_support(db, 3)
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let decoder = &mut self.0;
        let root = &decoder.root.ifd;
        let raw = root.ifd_with_tag(TiffTag::STRIPOFFSETS, 0)?;
        if raw.entry(TiffTag::COMPRESSION)?.get_u32(0)? != 1 {
            return Err(decoder_error("Unsupported compression"));
        }
        let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        if width == 0 || height == 0 || width % 2 != 0 || width > 10400 || height > 7796 {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({width}; {height})"
            )));
        }
        let image = &mut decoder.state.image;
        image.dimensions = Point::new(width as i32, height as i32);

        let mut input = strip_span(decoder.file, raw)?;
        if decode_uncompressed(input, image, width, height)? {
            return Ok(());
        }
        let strips = raw.entry(TiffTag::STRIPOFFSETS)?.count;
        if strips != 1 {
            return Err(decoder_error(format!(
                "{strips} stripes, and not uncompressed. Unsupported."
            )));
        }
        let processing = image_processing(root)?;
        let bits = bits_per_pixel(processing.as_ref())?;
        input.skip(match bits {
            12 => 7,
            14 => 8,
            _ => {
                return Err(decoder_error(format!(
                    "{bits}-bit images are not supported currently."
                )))
            }
        })?;
        olympus_decompressor::decompress(input, image)
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let decoder = &mut self.0;
        decoder.state.image.white_point = Some(4095);
        let iso = decoder
            .root
            .ifd
            .entry_recursive(TiffTag::ISOSPEEDRATINGS)
            .map_or(Ok(0), |entry| entry.get_u32(0))? as i32;
        parse_cfa(&decoder.root.ifd, &mut decoder.state.image)?;
        let frame = Rectangle::new(Point::default(), decoder.state.image.dimensions);
        decoder.set_metadata(db, "", iso, frame)?;

        let root = &decoder.root.ifd;
        let image = &mut decoder.state.image;
        if let (Some(red), Some(blue)) = (
            root.entry_recursive(TiffTag::OLYMPUSREDMULTIPLIER),
            root.entry_recursive(TiffTag::OLYMPUSBLUEMULTIPLIER),
        ) {
            image.metadata.white_balance = Some([
                f32::from(red.get_u16(0)?),
                256.0,
                f32::from(blue.get_u16(0)?),
                0.0,
            ]);
        } else if let Some(processing) = image_processing(root)? {
            if let Ok(wb) = processing.entry(WHITE_BALANCE) {
                if matches!(wb.count, 2 | 4) {
                    image.metadata.white_balance =
                        Some([wb.get_float(0)?, 256.0, wb.get_float(1)?, 0.0]);
                }
            }
            if let Ok(black) = processing.entry(BLACK_LEVELS) {
                if black.count == 4 {
                    let mut levels = [0; 4];
                    for (i, level) in levels.iter_mut().enumerate() {
                        let index = match image.cfa.color_at((i & 1) as i32, (i >> 1) as i32)? {
                            CfaColor::Red => 0,
                            CfaColor::Green if i < 2 => 1,
                            CfaColor::Green => 2,
                            CfaColor::Blue => 3,
                            color => {
                                return Err(decoder_error(format!(
                                    "Unexpected CFA color: {}",
                                    color as u8
                                )))
                            }
                        };
                        *level = i32::from(black.get_u16(index)?);
                    }
                    let white = image
                        .white_point
                        .unwrap_or(4095)
                        .wrapping_sub(image.black_level.wrapping_sub(levels[0]));
                    let scale = if bits_per_pixel(Some(&processing))? == 14 {
                        4
                    } else {
                        1
                    };
                    image.white_point = Some(white.wrapping_mul(scale));
                    image.black_level = image.black_level.wrapping_mul(scale);
                    image.black_level_separate = Some(levels.map(|level| level * scale));
                }
            }
        }
        Ok(())
    }
}

fn strip_span<'a>(file: Buffer<'_>, raw: &TiffIfd<'a>) -> Result<ByteStream<'a>> {
    let offsets = raw.entry(TiffTag::STRIPOFFSETS)?;
    let counts = raw.entry(TiffTag::STRIPBYTECOUNTS)?;
    if counts.count != offsets.count {
        return Err(decoder_error(format!(
            "Byte count number does not match strip size: count:{}, strips:{} ",
            counts.count, offsets.count
        )));
    }
    let start = offsets.get_u32(0)?;
    let mut end = start;
    for i in 0..counts.count {
        let offset = offsets.get_u32(i)?;
        let count = counts.get_u32(i)?;
        if !file.is_valid(offset, count) {
            return Err(decoder_error("Truncated file"));
        }
        if count == 0 {
            return Err(decoder_error("Empty slice"));
        }
        if offset < end {
            return Err(decoder_error("Slices overlap"));
        }
        // Include padding between strips in the contiguous payload.
        end = offset + count;
    }
    ByteStream::new(offsets.root_data.buffer, offsets.root_data.order).substream(start, end - start)
}

fn decode_uncompressed(
    mut input: ByteStream<'_>,
    image: &mut RawImage,
    width: u32,
    height: u32,
) -> Result<bool> {
    let pitch = 12 * width / 8;
    let control_pitch = pitch + (width + 2) / 10;
    let size = input.remaining();
    let tile = Rectangle::new(Point::default(), image.dimensions);
    if size == height * control_pitch {
        image.create_data()?;
        Uncompressed::new(input, image, tile, control_pitch as i32, 12, BitOrder::Lsb)?
            .decode_12bit_with_control(Endianness::Little)?;
    } else if size == height * pitch {
        image.create_data()?;
        Uncompressed::new(input, image, tile, pitch as i32, 12, BitOrder::Msb32)?.read()?;
    } else if size == height * width * 2 {
        let order = input.byte_order();
        let bits = if order == Endianness::Little {
            BitOrder::Lsb
        } else {
            BitOrder::Msb
        };
        image.create_data()?;
        Uncompressed::new(input, image, tile, (width * 2) as i32, 16, bits)?
            .decode_12bit_left_aligned(order)?;
    } else if size > height * pitch {
        let even_rows = height.div_ceil(2);
        let even_size = even_rows * pitch;
        let even = input.get_bytes(even_size)?;
        input.skip(even_size.next_multiple_of(2048) - even_size)?;
        let odd = input.get_bytes((height - even_rows) * pitch)?;
        image.create_data()?;
        for (first_row, field) in [even, odd].into_iter().enumerate() {
            let mut pump = BitPump::new(field, BitOrder::Msb)?;
            for row in (first_row..height as usize).step_by(2) {
                for pixel in image.u16_row_mut(row, false)? {
                    *pixel = pump.get(12)? as u16;
                }
            }
        }
    } else {
        return Ok(false);
    }
    Ok(true)
}

fn parse_cfa(root: &TiffIfd<'_>, image: &mut RawImage) -> Result<()> {
    let cfa = root
        .entry_recursive(TiffTag::EXIFCFAPATTERN)
        .ok_or_else(|| decoder_error("No EXIFCFAPATTERN entry found!"))?;
    if cfa.kind != TiffType::Undefined || cfa.count != 8 {
        return Err(decoder_error(format!(
            "Bad EXIFCFAPATTERN entry (type {}, count {}).",
            cfa.kind as u16, cfa.count
        )));
    }
    let (width, height) = (cfa.get_u16(0)?, cfa.get_u16(1)?);
    if (width, height) != (2, 2) {
        return Err(decoder_error(format!("Bad CFA size: ({width}, {height})")));
    }
    image.cfa.set_size(Point::new(2, 2))?;
    for i in 0..4 {
        let color = match cfa.get_byte(4 + i)? {
            0 => CfaColor::Red,
            1 => CfaColor::Green,
            2 => CfaColor::Blue,
            value => return Err(decoder_error(format!("Unexpected CFA color: {value}"))),
        };
        image
            .cfa
            .set_color(Point::new((i & 1) as i32, (i >> 1) as i32), color)?;
    }
    Ok(())
}

fn bits_per_pixel(processing: Option<&TiffIfd<'_>>) -> Result<u16> {
    processing
        .and_then(|ifd| ifd.entry(VALID_BITS).ok())
        .map_or(Ok(12), |entry| entry.get_u16(0))
}

fn image_processing<'a>(root: &TiffIfd<'a>) -> Result<Option<TiffIfd<'a>>> {
    root.entry_recursive(TiffTag::OLYMPUSIMAGEPROCESSING)
        .map(read_processing_ifd)
        .transpose()
}

// The private tag points to a bare IFD. Its offsets remain relative to the
// containing maker note, and only its direct tags are used by OrfDecoder.
fn read_processing_ifd<'a>(pointer: &TiffEntry<'a>) -> Result<TiffIfd<'a>> {
    const TYPES: [(TiffType, u32); 14] = [
        (TiffType::None, 1),
        (TiffType::Byte, 1),
        (TiffType::Ascii, 1),
        (TiffType::Short, 2),
        (TiffType::Long, 4),
        (TiffType::Rational, 8),
        (TiffType::SByte, 1),
        (TiffType::Undefined, 1),
        (TiffType::SShort, 2),
        (TiffType::SLong, 4),
        (TiffType::SRational, 8),
        (TiffType::Float, 4),
        (TiffType::Double, 8),
        (TiffType::Offset, 4),
    ];
    let mut ifd = TiffIfd::default();
    let offset = pointer.get_u32(0)?;
    if offset == u32::MAX {
        return Ok(ifd);
    }
    let base = pointer.root_data;
    let mut data = ByteStream::new(base.buffer, base.order);
    data.set_position(offset)?;
    let entries = u32::from(data.get::<u16>()?);
    data.peek_bytes(12 * entries + 4)?;
    for _ in 0..entries {
        let tag = TiffTag(data.get()?);
        let type_id = data.get::<u16>()?;
        let &(kind, width) = TYPES.get(usize::from(type_id)).ok_or_else(|| {
            tiff_error(format!(
                "Error reading TIFF structure. Unknown Type 0x{type_id:x} encountered."
            ))
        })?;
        let count = data.get::<u32>()?;
        let size = count
            .checked_mul(width)
            .ok_or_else(|| tiff_error("integer overflow in size calculation."))?;
        let value_offset = if size <= 4 {
            let position = data.position();
            data.skip(4)?;
            position
        } else {
            data.get::<u32>()?
        };
        if matches!(tag, WHITE_BALANCE | BLACK_LEVELS | VALID_BITS) {
            let value = match data.substream(value_offset, size) {
                Err(error) if error.kind == ErrorKind::Io => continue,
                result => result?,
            };
            ifd.add(TiffEntry::from_stream(tag, kind, count, value, base)?);
        }
    }
    Ok(ifd)
}
