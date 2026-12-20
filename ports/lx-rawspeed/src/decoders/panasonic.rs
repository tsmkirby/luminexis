// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from darktable 5.6.2 RawSpeed decoders/Rw2Decoder.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014 Pedro Côrte-Real

#[path = "pana_bits.rs"]
mod pana_bits;
#[path = "pana_v8.rs"]
mod pana_v8;

use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::decoders::{
    decoder_error, AbstractTiffDecoder, DecoderInput, DecoderState, Family, RawDecoder,
    Registration,
};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::{CameraMetadata, CfaColor, ColorFilterArray};
use crate::tiff::{TiffIfd, TiffRoot, TiffTag, TiffType};
use crate::uncompressed::Uncompressed;
use crate::Result;

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Rw2,
    check_tiff: Some(check_tiff),
    construct,
};

fn check_tiff(root: &TiffRoot<'_>, _: Buffer<'_>) -> Result<bool> {
    let (make, _) = root.camera_id()?;
    Ok(matches!(
        make.as_ref(),
        "Panasonic" | "LEICA" | "LEICA CAMERA AG"
    ))
}

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    match input {
        DecoderInput::Tiff(root, file) => Ok(Box::new(Rw2Decoder {
            base: AbstractTiffDecoder::new(root, file),
        })),
        _ => Err(decoder_error("Invalid Panasonic decoder input")),
    }
}

struct Rw2Decoder<'a> {
    base: AbstractTiffDecoder<'a>,
}

fn offset_tag(root: &TiffRoot<'_>) -> TiffTag {
    if root
        .ifd
        .entry_recursive(TiffTag::PANASONIC_STRIPOFFSET)
        .is_some()
    {
        TiffTag::PANASONIC_STRIPOFFSET
    } else {
        TiffTag::STRIPOFFSETS
    }
}

fn short(raw: &TiffIfd<'_>, tag: TiffTag) -> Result<u16> {
    raw.entry(tag)?.get_u16(0)
}

fn shorts<const N: usize>(raw: &TiffIfd<'_>, tags: [TiffTag; N]) -> Result<Option<[u16; N]>> {
    if tags.iter().any(|&tag| raw.entry(tag).is_err()) {
        return Ok(None);
    }
    let mut values = [0; N];
    for (value, tag) in values.iter_mut().zip(tags) {
        *value = short(raw, tag)?;
    }
    Ok(Some(values))
}

fn parse_cfa(root: &TiffRoot<'_>) -> Result<ColorFilterArray> {
    use CfaColor::{Blue, Green, Red};
    let entry = root
        .ifd
        .entry_recursive(TiffTag::PANASONIC_CFAPATTERN)
        .ok_or_else(|| decoder_error("No PANASONIC_CFAPATTERN entry found!"))?;
    if entry.kind != TiffType::Short || entry.count != 1 {
        return Err(decoder_error(format!(
            "Bad PANASONIC_CFAPATTERN entry (type {}, count {}).",
            entry.kind as u16, entry.count
        )));
    }
    let colors = match entry.get_u16(0)? {
        1 => [Red, Green, Green, Blue],
        2 => [Green, Red, Blue, Green],
        3 => [Green, Blue, Red, Green],
        4 => [Blue, Green, Green, Red],
        value => return Err(decoder_error(format!("Unexpected CFA pattern: {value}"))),
    };
    ColorFilterArray::with_colors(Point::new(2, 2), &colors)
}

fn guess_mode(state: &DecoderState) -> &'static str {
    if !state.image.is_allocated() {
        return "";
    }
    let dim = state.image.dimensions;
    let ratio = dim.x as f32 / dim.y as f32;
    let mut mode = "16:9";
    let mut distance = (ratio - 16.0 / 9.0).abs();
    for (candidate, candidate_ratio) in [("3:2", 3.0 / 2.0), ("4:3", 4.0 / 3.0), ("1:1", 1.0)] {
        let next = (ratio - candidate_ratio).abs();
        if next < distance {
            distance = next;
            mode = candidate;
        }
    }
    mode
}

fn vendor_crop(raw: &TiffIfd<'_>) -> Result<Rectangle> {
    let [left, top, right, bottom] = shorts(
        raw,
        [
            TiffTag::PANASONIC_SENSORLEFTBORDER,
            TiffTag::PANASONIC_SENSORTOPBORDER,
            TiffTag::PANASONIC_SENSORRIGHTBORDER,
            TiffTag::PANASONIC_SENSORBOTTOMBORDER,
        ],
    )?
    .ok_or_else(|| {
        decoder_error("Cannot figure out vendor crop. Required entries were not found: 5, 4, 7, 6")
    })?;
    Ok(Rectangle::new(
        Point::new(left.into(), top.into()),
        Point::new(
            right.wrapping_sub(left).into(),
            bottom.wrapping_sub(top).into(),
        ),
    ))
}

fn decode_old(state: &mut DecoderState, data: Buffer<'_>, zero_is_bad: bool) -> Result<()> {
    let dim = state.image.dimensions;
    let size = data.len();
    let pixels = (dim.x * dim.y) as u32;
    let (pitch, depth) = if size >= pixels * 2 {
        (2 * dim.x, 16)
    } else if size >= pixels * 3 / 2 {
        (12 * dim.x / 8 + (dim.x + 2) / 10, 12)
    } else {
        return pana_bits::v4(&mut state.image, data.bytes(), 0, zero_is_bad);
    };
    let stream = ByteStream::new(data, Endianness::Little);
    let tile = Rectangle::new(Point::default(), dim);
    state.image.create_data()?;
    let mut decoder =
        Uncompressed::new(stream, &mut state.image, tile, pitch, depth, BitOrder::Lsb)?;

    if depth == 16 {
        decoder.decode_12bit_left_aligned(Endianness::Little)
    } else {
        decoder.decode_12bit_with_control(Endianness::Little)
    }
}

impl RawDecoder for Rw2Decoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.base.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.base.root.camera_id()?;
        let state = &mut self.base.state;
        let mode = guess_mode(state);
        if !state.check_camera_supported(db, &make, &model, mode, 3)? {
            state.check_camera_supported(db, &make, &model, "", 3)?;
        }
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let AbstractTiffDecoder { root, file, state } = &mut self.base;
        let tag = offset_tag(root);
        let raw = root.ifd.ifd_with_tag(tag, 0)?;
        let dim = Point::new(
            short(raw, TiffTag::PANASONIC_WIDTH)?.into(),
            short(raw, TiffTag::PANASONIC_HEIGHT)?.into(),
        );
        let old = tag == TiffTag::STRIPOFFSETS;
        if old && (!dim.has_positive_area() || dim.x > 4330 || dim.y > 2751) {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({}; {})",
                dim.x, dim.y
            )));
        }
        let offsets = raw.entry(tag)?;
        if offsets.count != 1 {
            return Err(decoder_error(format!(
                "Multiple Strips found: {}",
                offsets.count
            )));
        }
        let offset = offsets.get_u32(0)?;
        if old && !file.is_valid(offset, 1) {
            return Err(decoder_error("Invalid image data offset, cannot decode."));
        }
        state.image.dimensions = dim;
        let data = file.tail(offset)?;
        let zero_is_bad = state.hints.get("zero_is_not_bad").is_none();
        if old {
            return decode_old(state, data, zero_is_bad);
        }
        let depth = raw
            .entry(TiffTag::PANASONIC_BITSPERSAMPLE)
            .ok()
            .map(|entry| entry.get_u16(0))
            .transpose()?
            .unwrap_or(12);
        let version = short(raw, TiffTag::PANASONIC_RAWFORMAT)?;
        match version {
            4 => pana_bits::v4(
                &mut state.image,
                data.bytes(),
                pana_bits::SPLIT,
                zero_is_bad,
            ),
            5 => pana_bits::v5(&mut state.image, data.bytes(), depth),
            6 => pana_bits::v6(&mut state.image, data.bytes(), depth),
            7 => pana_bits::v7(&mut state.image, data.bytes(), depth),
            8 if depth <= 16 => {
                state.image.cfa = parse_cfa(root)?;
                if state.image.cfa.colors()
                    != [
                        CfaColor::Red,
                        CfaColor::Green,
                        CfaColor::Green,
                        CfaColor::Blue,
                    ]
                {
                    return Err(decoder_error("Unexpected CFA, only RGGB is supported"));
                }
                pana_v8::decode(&mut state.image, *file, raw)
            }
            8 => Err(decoder_error(format!(
                "Version 8: unexpected bits per sample: {depth}"
            ))),
            _ => Err(decoder_error(format!("Version {version} is unsupported"))),
        }
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let AbstractTiffDecoder { root, state, .. } = &mut self.base;
        state.image.cfa = parse_cfa(root)?;
        let (make, model) = root.camera_id()?;
        let mode = guess_mode(state);
        let iso = root
            .ifd
            .entry_recursive(TiffTag::PANASONIC_ISO_SPEED)
            .map(|entry| entry.get_u32(0))
            .transpose()?
            .unwrap_or(0) as i32;
        let lookup_mode = if state.check_camera_supported(db, &make, &model, mode, 3)? {
            mode
        } else {
            state.image.metadata.mode = mode.to_owned();
            ""
        };
        let tag = offset_tag(root);
        let raw = root.ifd.ifd_with_tag(tag, 0)?;
        let crop = match db.camera(&make, &model, lookup_mode) {
            Some(camera) if state.options.apply_crop && camera.crop.is_none() => vendor_crop(raw)?,
            _ => Rectangle::new(Point::default(), state.image.dimensions),
        };
        state.set_metadata(db, &make, &model, lookup_mode, iso, crop)?;
        let image = &mut state.image;

        if let Some([red, green, blue]) = shorts(
            raw,
            [
                TiffTag::PANASONIC_BLACKLEVEL_RED,
                TiffTag::PANASONIC_BLACKLEVEL_GREEN,
                TiffTag::PANASONIC_BLACKLEVEL_BLUE,
            ],
        )? {
            let offset =
                if tag == TiffTag::STRIPOFFSETS || short(raw, TiffTag::PANASONIC_RAWFORMAT)? <= 4 {
                    15
                } else {
                    0
                };
            let mut levels = [0; 4];
            for (index, level) in levels.iter_mut().enumerate() {
                let color = image.cfa.color_at(index as i32 % 2, index as i32 / 2)?;
                *level = offset
                    + i32::from(match color {
                        CfaColor::Red => red,
                        CfaColor::Green => green,
                        CfaColor::Blue => blue,
                        _ => return Err(decoder_error(format!("Unexpected CFA color {color:?}"))),
                    });
            }
            image.black_level_separate = Some(levels);
        }

        if let Some([red, green, blue]) = shorts(
            raw,
            [
                TiffTag::PANASONIC_WHITEBALANCE_S2R,
                TiffTag::PANASONIC_WHITEBALANCE_S2G,
                TiffTag::PANASONIC_WHITEBALANCE_S2B,
            ],
        )? {
            image.metadata.white_balance = Some([red.into(), green.into(), blue.into(), 0.0]);
        } else if let Some([red, blue]) = shorts(
            raw,
            [
                TiffTag::PANASONIC_WHITEBALANCE_SR,
                TiffTag::PANASONIC_WHITEBALANCE_SB,
            ],
        )? {
            image.metadata.white_balance = Some([red.into(), 256.0, blue.into(), 0.0]);
        }
        Ok(())
    }
}
