// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/RafDecoder.cpp and decompressors/FujiDecompressor.cpp.
// Copyright (C) 2009-2017 RawSpeed contributors (Klaus Post, Pedro Côrte-Real,
// Alexey Danilchenko, Alex Tutubalin, Uwe Müssel and Roman Lebedev).

use crate::adt::{Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::common::{RawImage, RawImageType};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::metadata::CameraMetadata;
use crate::tiff::{TiffRoot, TiffTag};
use crate::uncompressed::Uncompressed;
use crate::Result;

use super::{decoder_error, DecoderInput, DecoderState, Family, RawDecoder, Registration};

#[path = "fuji_decompressor.rs"]
mod fuji_decompressor;

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Raf,
    check_tiff: None,
    construct,
};

struct RafDecoder<'a> {
    root: TiffRoot<'a>,
    file: Buffer<'a>,
    state: DecoderState,
    width: u32,
    height: u32,
    alt_layout: bool,
    compressed: bool,
}

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("RAF decoder requires FIFF TIFF input"));
    };
    let raw = root.ifd.ifd_with_tag(TiffTag::FUJI_STRIPOFFSETS, 0)?;
    let (width, height) = dimensions(raw)?;
    if width == 0 || height == 0 || width > 11808 || height > 8754 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({width}; {height})"
        )));
    }
    let count = raw.entry(TiffTag::FUJI_STRIPBYTECOUNTS)?.get_u32(0)?;
    let bps = raw
        .entries()
        .find(|entry| entry.tag == TiffTag::FUJI_BITSPERSAMPLE)
        .map_or(Ok(12), |entry| entry.get_u32(0))?;
    let compressed = u64::from(count) * 8 / (u64::from(width) * u64::from(height)) < u64::from(bps);
    let alt_layout = raw
        .entries()
        .find(|entry| entry.tag == TiffTag::FUJI_LAYOUT)
        .map(|entry| entry.get_byte(0).map(|v| v >> 7 == 0))
        .transpose()?
        .unwrap_or(false);
    Ok(Box::new(RafDecoder {
        root,
        file,
        state: DecoderState::default(),
        width,
        height,
        alt_layout,
        compressed,
    }))
}

impl RafDecoder<'_> {
    fn raw_ifd(&self) -> Result<&crate::tiff::TiffIfd<'_>> {
        self.root.ifd.ifd_with_tag(TiffTag::FUJI_STRIPOFFSETS, 0)
    }

    fn vendor_crop(&self) -> Result<Rectangle> {
        let raw = self.root.ifd.ifd_with_tag(TiffTag::FUJI_RAFDATA, 0)?;
        let pos = raw.entry(TiffTag::FUJI_RAWIMAGECROPTOPLEFT)?;
        let dim = raw.entry(TiffTag::FUJI_RAWIMAGECROPPEDSIZE)?;
        Ok(Rectangle::new(
            Point::new(i32::from(pos.get_u16(1)?), i32::from(pos.get_u16(0)?)),
            Point::new(i32::from(dim.get_u16(1)?), i32::from(dim.get_u16(0)?)),
        ))
    }

    fn rotate_superccd(&mut self, mut crop: Rectangle) -> Result<()> {
        let rotate =
            self.state.hints.get("fuji_rotate").is_some() && self.state.options.fuji_rotate;
        if self.state.options.apply_crop {
            let double_width = self.state.hints.get("double_width_unpacked").is_some();
            let crop_width = if double_width {
                self.state.image.dimensions.x / 2
            } else {
                self.state.image.dimensions.x
            };
            if crop.dimensions.x <= 0 {
                crop.dimensions.x = crop_width - crop.position.x + crop.dimensions.x;
            } else if double_width {
                crop.dimensions.x /= 2;
            }
            if crop.dimensions.y <= 0 {
                crop.dimensions.y =
                    self.state.image.dimensions.y - crop.position.y + crop.dimensions.y;
            }
        }
        if !rotate || self.state.options.uncorrected_raw_values {
            if self.state.options.apply_crop {
                self.state.image.sub_frame(crop)?;
            }
            return Ok(());
        }
        let source = std::mem::replace(&mut self.state.image, RawImage::new(RawImageType::U16));
        let crop_size = if self.state.options.apply_crop {
            crop.dimensions
        } else {
            source.dimensions
        };
        let crop_pos = if self.state.options.apply_crop {
            crop.position
        } else {
            Point::default()
        };
        let alt = self.alt_layout;
        let rotated_size = if alt {
            crop_size.y + crop_size.x / 2
        } else {
            crop_size.x + crop_size.y / 2
        };
        let rotation_pos = if alt {
            crop_size.x / 2 - 1
        } else {
            crop_size.x - 1
        };
        let mut rotated = RawImage::new(RawImageType::U16);
        rotated.dimensions = Point::new(rotated_size, rotated_size - 1);
        rotated.cfa.clone_from(&source.cfa);
        rotated.metadata.clone_from(&source.metadata);
        rotated.metadata.fuji_rotation_pos = rotation_pos as u32;
        rotated.black_level = source.black_level;
        rotated.black_level_separate = source.black_level_separate;
        rotated.white_point = source.white_point;
        rotated.black_areas.clone_from(&source.black_areas);
        rotated.create_data()?;
        let stride = rotated.pitch() / size_of::<u16>();
        let output = rotated.u16_storage_mut()?;
        // Each source coordinate maps to a unique output coordinate. Tiling
        // keeps the strided destination writes close together in memory.
        const TILE: i32 = 32;
        for top in (0..crop_size.y).step_by(TILE as usize) {
            for left in (0..crop_size.x).step_by(TILE as usize) {
                let right = (left + TILE).min(crop_size.x);
                for y in top..(top + TILE).min(crop_size.y) {
                    let row = source.u16_row((crop_pos.y + y) as usize, false)?;
                    let samples = row
                        .get((crop_pos.x + left) as usize..(crop_pos.x + right) as usize)
                        .ok_or_else(|| decoder_error("Trying to read out of bounds"))?;
                    for (x, &value) in (left..right).zip(samples) {
                        let (h, w) = if alt {
                            (
                                rotated_size - (crop_size.y + 1 - y + (x >> 1)),
                                ((x + 1) >> 1) + y,
                            )
                        } else {
                            (crop_size.x - 1 - x + (y >> 1), ((y + 1) >> 1) + x)
                        };
                        if !(0..rotated_size - 1).contains(&h) || !(0..rotated_size).contains(&w) {
                            return Err(decoder_error("Trying to write out of bounds"));
                        }
                        output[h as usize * stride + w as usize] = value;
                    }
                }
            }
        }
        self.state.image = rotated;
        // Keep the source alive until all pixels have been copied.
        source.errors.take();
        Ok(())
    }

    fn entry_u32(&self, tag: TiffTag) -> Result<Option<u32>> {
        self.root
            .ifd
            .entry_recursive(tag)
            .map(|entry| entry.get_u32(0))
            .transpose()
    }
}

impl RawDecoder for RafDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.root.camera_id()?;
        if make != "FUJIFILM" {
            return Err(crate::parsers::fiff_error("Not a FUJIFILM RAF FIFF."));
        }
        if !self
            .state
            .check_camera_supported(db, &make, &model, "", 1)?
        {
            return Err(decoder_error("Unknown camera. Will not guess."));
        }
        if self.compressed {
            self.state.image.metadata.mode = "compressed".to_owned();
            let camera = db
                .camera(&make, &model, "compressed")
                .ok_or_else(|| decoder_error(format!("Couldn't find camera {make} {model}")))?;
            self.state.image.cfa.clone_from(&camera.cfa);
        }
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        if self.compressed {
            let raw = self.raw_ifd()?;
            let count = raw.entry(TiffTag::FUJI_STRIPBYTECOUNTS)?.get_u32(0)?;
            let offset = raw.entry(TiffTag::FUJI_STRIPOFFSETS)?.get_u32(0)?;
            let second = self
                .file
                .bytes()
                .get(0x64..0x68)
                .map(|bytes| u32::from_be_bytes(bytes.try_into().expect("four bytes")))
                .unwrap_or(0);
            let first = self
                .file
                .bytes()
                .get(0x54..0x58)
                .map(|bytes| u32::from_be_bytes(bytes.try_into().expect("four bytes")))
                .and_then(|first| first.checked_add(12))
                .unwrap_or(0);
            let has_embedded_tiff = self
                .file
                .bytes()
                .get(second as usize..second as usize + 4)
                .is_some_and(|magic| magic == b"II*\0" || magic == b"MM\0*");
            let base = if has_embedded_tiff { second } else { first };
            let absolute = base
                .checked_add(offset)
                .ok_or_else(|| decoder_error("RAF strip offset overflow"))?;
            let input = ByteStream::new(self.file.subview(absolute, count)?, self.root.data.order);
            self.state.image.dimensions = Point::new(self.width as i32, self.height as i32);
            self.state.image.create_data()?;
            return fuji_decompressor::decode(input, &mut self.state.image);
        }
        let raw = self.raw_ifd()?;
        let count_entry = raw.entry(TiffTag::FUJI_STRIPBYTECOUNTS)?;
        let count = count_entry.get_u32(0)?;
        let offset = raw.entry(TiffTag::FUJI_STRIPOFFSETS)?.get_u32(0)?;
        let mut bps = if u64::from(count) * 8 >= 32 * u64::from(self.width) * u64::from(self.height)
        {
            16
        } else if u64::from(count) * 8 >= 28 * u64::from(self.width) * u64::from(self.height) {
            14
        } else if u64::from(count) * 8 >= 24 * u64::from(self.width) * u64::from(self.height) {
            12
        } else if u64::from(count) * 8 >= 16 * u64::from(self.width) * u64::from(self.height) {
            16
        } else if u64::from(count) * 8 >= 14 * u64::from(self.width) * u64::from(self.height) {
            14
        } else if u64::from(count) * 8 >= 12 * u64::from(self.width) * u64::from(self.height) {
            12
        } else {
            return Err(decoder_error(format!(
                "Can not detect bitdepth. StripByteCounts = {count}, width = {}, height = {}",
                self.width, self.height
            )));
        };
        let double_width = self.state.hints.get("double_width_unpacked").is_some();
        let width = if double_width {
            self.width * 2
        } else {
            self.width
        };
        self.state.image.dimensions = Point::new(width as i32, self.height as i32);
        // In C++, TiffEntry retains the directory-specific root data. The Rust
        // shared TIFF API exposes only the first FIFF TIFF buffer, so recover the
        // second TIFF's base from the FIFF header for RAF's image strip.
        let second = self
            .file
            .bytes()
            .get(0x64..0x68)
            .map(|bytes| u32::from_be_bytes(bytes.try_into().expect("four bytes")))
            .unwrap_or(0);
        let first = self
            .file
            .bytes()
            .get(0x54..0x58)
            .map(|bytes| u32::from_be_bytes(bytes.try_into().expect("four bytes")))
            .and_then(|first| first.checked_add(12))
            .unwrap_or(0);
        let has_embedded_tiff = self
            .file
            .bytes()
            .get(second as usize..second as usize + 4)
            .is_some_and(|magic| magic == b"II*\0" || magic == b"MM\0*");
        let base = if has_embedded_tiff { second } else { first };
        let absolute = base
            .checked_add(offset)
            .ok_or_else(|| decoder_error("RAF strip offset overflow"))?;
        let input = self.file.subview(absolute, count)?;
        let input = ByteStream::new(input, self.root.data.order);
        self.state.image.create_data()?;
        if double_width {
            let dimensions = self.state.image.dimensions;
            Uncompressed::new(
                input,
                &mut self.state.image,
                Rectangle::new(Point::default(), dimensions),
                (4 * self.width) as i32,
                16,
                BitOrder::Lsb,
            )?
            .read()?;
        } else {
            let order = if self.root.data.order == Endianness::Big && cfg!(target_endian = "little")
            {
                bps = 16;
                BitOrder::Msb
            } else if self.state.hints.get("jpeg32_bitorder").is_some() {
                BitOrder::Msb32
            } else {
                BitOrder::Lsb
            };
            let dimensions = self.state.image.dimensions;
            Uncompressed::new(
                input,
                &mut self.state.image,
                Rectangle::new(Point::default(), dimensions),
                (self.width * u32::from(bps) / 8) as i32,
                bps,
                order,
            )?
            .read()?;
        }
        Ok(())
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let iso = self.entry_u32(TiffTag::ISOSPEEDRATINGS)?.unwrap_or(0) as i32;
        self.state.image.metadata.iso_speed = iso;
        let white_point = if let Some(bps) = self.entry_u32(TiffTag::FUJI_BITSPERSAMPLE)? {
            if bps > 16 {
                return Err(decoder_error(format!("Unexpected bit depth: {bps}")));
            }
            Some(((1u32 << bps) - 1) as i32)
        } else {
            self.state.image.white_point
        };
        let (make, model) = self.root.camera_id()?;
        let mode = self.state.image.metadata.mode.clone();
        let camera = db
            .camera(&make, &model, &mode)
            .ok_or_else(|| decoder_error("Couldn't find camera"))?;
        let crop = if self.state.options.apply_crop {
            camera.crop.map_or_else(|| self.vendor_crop(), Ok)?
        } else {
            Rectangle::new(Point::default(), self.state.image.dimensions)
        };
        let apply_crop = self.state.options.apply_crop;
        self.state.options.apply_crop = false;
        let metadata_result = self.state.set_metadata(db, &make, &model, &mode, iso, crop);
        self.state.options.apply_crop = apply_crop;
        metadata_result?;
        // RAF keeps the file's white point unless the XML supplies a positive one.
        // The generic metadata setter also copies zero XML levels.
        self.state.image.white_point = white_point;

        if let Some(black) = self.root.ifd.entry_recursive(TiffTag::FUJI_BLACKLEVEL) {
            if black.count == 4 {
                let mut levels = [0; 4];
                for (i, level) in levels.iter_mut().enumerate() {
                    *level = black.get_u32(i as u32)? as i32;
                }
                self.state.image.black_level_separate = Some(levels);
            } else if black.count == 36 {
                let mut levels = [0i32; 4];
                for y in 0..6 {
                    for x in 0..6 {
                        levels[2 * (y % 2) + (x % 2)] += black.get_u32((6 * y + x) as u32)? as i32;
                    }
                }
                for level in &mut levels {
                    *level /= 9;
                }
                self.state.image.black_level_separate = Some(levels);
            }
            if let Some(levels) = self.state.image.black_level_separate {
                self.state.image.black_level = (levels.iter().sum::<i32>() + 2) >> 2;
            }
        }
        if let Some(sensor) = camera.sensor_info(iso).filter(|sensor| sensor.white > 0) {
            self.state.image.black_level = sensor.black;
            self.state.image.white_point = Some(sensor.white);
        }
        if let Some(wb) = self.root.ifd.entry_recursive(TiffTag::FUJI_WB_GRBLEVELS) {
            if wb.count == 3 {
                self.state.image.metadata.white_balance =
                    Some([wb.get_float(1)?, wb.get_float(0)?, wb.get_float(2)?, 0.0]);
            }
        } else if let Some(wb) = self.root.ifd.entry_recursive(TiffTag::FUJIOLDWB) {
            if wb.count == 8 {
                self.state.image.metadata.white_balance =
                    Some([wb.get_float(1)?, wb.get_float(0)?, wb.get_float(3)?, 0.0]);
            }
        }
        self.rotate_superccd(crop)
    }
}

fn dimensions(raw: &crate::tiff::TiffIfd<'_>) -> Result<(u32, u32)> {
    if let (Ok(width), Ok(height)) = (
        raw.entry(TiffTag::FUJI_RAWIMAGEFULLWIDTH)
            .and_then(|e| e.get_u32(0)),
        raw.entry(TiffTag::FUJI_RAWIMAGEFULLHEIGHT)
            .and_then(|e| e.get_u32(0)),
    ) {
        return Ok((width, height));
    }
    if let Ok(size) = raw.entry(TiffTag::FUJI_RAWIMAGEFULLSIZE) {
        return Ok((u32::from(size.get_u16(1)?), u32::from(size.get_u16(0)?)));
    }
    Err(decoder_error("Unable to locate image size"))
}
