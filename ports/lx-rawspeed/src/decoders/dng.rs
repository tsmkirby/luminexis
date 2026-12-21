// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/DngDecoder.cpp and AbstractDngDecompressor.cpp.
// Copyright (C) 2009-2014 Klaus Post and 2017-2018 Roman Lebedev.

use super::{
    decoder_error, DecoderInput, DecoderOptions, DecoderState, Family, RawDecoder, Registration,
};
use crate::adt::{NonOverlappingRanges, Point, Rectangle};
use crate::bitstreams::BitOrder;
use crate::common::{RawImage, RawImageType};
use crate::dng_opcodes::DngOpcodes;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::lookup::TableLookup;
use crate::metadata::{BlackArea, CameraMetadata, CfaColor};
use crate::tiff::{tiff_error, TiffIfd, TiffRoot, TiffTag as Tag, TiffType};
use crate::{ljpeg, uncompressed::Uncompressed, ErrorKind, Result};

mod deflate;
mod vc5;
mod vc5_table;

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Dng,
    check_tiff: Some(|root, _| Ok(root.ifd.entry_recursive(Tag::DNGVERSION).is_some())),
    construct,
};

struct DngDecoder<'a> {
    root: TiffRoot<'a>,
    file: Buffer<'a>,
    state: DecoderState,
    fix_ljpeg: bool,
}

fn construct(input: DecoderInput<'_>) -> Result<Box<dyn RawDecoder + '_>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("Expected DNG TIFF input"));
    };
    let version = root
        .ifd
        .entry_recursive(Tag::DNGVERSION)
        .ok_or_else(|| decoder_error("DNG, but version tag is missing. Will not guess."))?
        .data()
        .peek_bytes(4)?;
    if version[0] != 1 {
        return Err(decoder_error(format!(
            "Not a supported DNG image format: v{}.{}.{}.{}",
            version[0], version[1], version[2], version[3]
        )));
    }
    let fix_ljpeg = version[1] < 1;
    Ok(Box::new(DngDecoder {
        root,
        file,
        state: DecoderState::default(),
        fix_ljpeg,
    }))
}

fn u32_tag(ifd: &TiffIfd<'_>, tag: Tag) -> Result<u32> {
    ifd.entry(tag)?.get_u32(0)
}

fn optional_u32(ifd: &TiffIfd<'_>, tag: Tag, default: u32) -> Result<u32> {
    ifd.entry(tag).map_or(Ok(default), |entry| entry.get_u32(0))
}

fn active_area(raw: &TiffIfd<'_>, size: Point) -> Result<Option<Rectangle>> {
    let Ok(entry) = raw.entry(Tag::ACTIVEAREA) else {
        return Ok(None);
    };
    if entry.count != 4 {
        return Err(decoder_error(format!(
            "active area has {} values instead of 4",
            entry.count
        )));
    }
    let top = entry.get_u32(0)? as i32;
    let left = entry.get_u32(1)? as i32;
    let bottom = entry.get_u32(2)? as i32;
    let right = entry.get_u32(3)? as i32;
    let bounds = Rectangle::new(Point::default(), size);
    if !bounds.contains_inclusive(Point::new(left, top))
        || !bounds.contains_inclusive(Point::new(right, bottom))
        || top > bottom
        || left > right
    {
        return Err(decoder_error("Active area rectangle outside image"));
    }
    Ok(Some(Rectangle::from_corners(
        Point::new(left, top),
        Point::new(right, bottom),
    )))
}

fn parse_cfa(image: &mut RawImage, raw: &TiffIfd<'_>) -> Result<()> {
    if let Ok(layout) = raw.entry(Tag::CFALAYOUT) {
        if layout.get_u16(0)? != 1 {
            return Err(decoder_error("Unsupported CFA Layout."));
        }
    }
    let dim = raw.entry(Tag::CFAREPEATPATTERNDIM)?;
    if dim.count != 2 {
        return Err(decoder_error("Couldn't read CFA pattern dimension"));
    }
    let pattern = raw.entry(Tag::CFAPATTERN)?;
    if pattern.count == 0 {
        return Err(decoder_error("CFA pattern is empty!"));
    }
    let size = Point::new(dim.get_u32(1)? as i32, dim.get_u32(0)? as i32);
    if !size.has_positive_area() || size.area() != u64::from(pattern.count) {
        return Err(decoder_error(
            "CFA pattern dimension and pattern count does not match",
        ));
    }
    image.cfa.set_size(size)?;
    let colors = [
        CfaColor::Red,
        CfaColor::Green,
        CfaColor::Blue,
        CfaColor::Cyan,
        CfaColor::Magenta,
        CfaColor::Yellow,
        CfaColor::White,
    ];
    for i in 0..pattern.count {
        let index = pattern.get_byte(i)?;
        let color = colors
            .get(index as usize)
            .ok_or_else(|| decoder_error(format!("Unsupported CFA Color: {index}")))?;
        image
            .cfa
            .set_color(Point::new(i as i32 % size.x, i as i32 / size.x), *color)?;
    }
    if let Some(area) = active_area(raw, image.dimensions)? {
        image.cfa.shift(Point::default() - area.position)?;
    }
    Ok(())
}

impl RawDecoder for DngDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        self.state.options.fail_on_unknown = false;
        let root = &self.root.ifd;
        if root.entry_recursive(Tag::MAKE).is_some() && root.entry_recursive(Tag::MODEL).is_some() {
            let (make, model) = self.root.camera_id()?;
            self.state
                .check_camera_supported(db, &make, &model, "dng", 0)?;
        } else if let Some(entry) = root.entry_recursive(Tag::UNIQUECAMERAMODEL) {
            let unique = String::from_utf8_lossy(entry.get_string()?);
            self.state
                .check_camera_supported(db, &unique, &unique, "dng", 0)?;
        }
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let candidates = self.root.ifd.ifds_with_tag(Tag::COMPRESSION);
        if candidates.is_empty() {
            return Err(decoder_error("No image data found"));
        }
        let mut selected = None;
        for raw in candidates {
            let compression = raw.entry(Tag::COMPRESSION)?.get_u16(0)?;
            let flags = match raw.entry(Tag::NEWSUBFILETYPE) {
                Ok(entry) if entry.is_int() => entry.get_u32(0)?,
                _ => 0,
            };
            if flags & 5 == 0 && matches!(compression, 1 | 7 | 8 | 9 | 0x884c) && selected.is_none()
            {
                selected = Some((raw, compression));
            }
        }
        let (raw, compression) = selected.ok_or_else(|| decoder_error("No RAW chunks found"))?;
        let bps = u32_tag(raw, Tag::BITSPERSAMPLE)?;
        if !(1..=32).contains(&bps) {
            return Err(decoder_error(format!(
                "Unsupported bit per sample count: {bps}."
            )));
        }
        let format = optional_u32(raw, Tag::SAMPLEFORMAT, 1)?;
        let data_type = match format {
            1 => RawImageType::U16,
            3 => RawImageType::F32,
            _ => {
                return Err(decoder_error(format!(
                    "Sample format {format} is not supported."
                )))
            }
        };
        let image = &mut self.state.image;
        *image = RawImage::new(data_type);
        image.is_cfa = raw.entry(Tag::PHOTOMETRICINTERPRETATION)?.get_u16(0)? == 32803;
        if format == 1 && bps > 16 {
            return Err(decoder_error(
                "Integer precision larger than 16 bits currently not supported.",
            ));
        }
        if format == 3 && !matches!(bps, 16 | 24 | 32) {
            return Err(decoder_error(
                "Floating point must be 16/24/32 bits per sample.",
            ));
        }
        image.dimensions = Point::new(
            u32_tag(raw, Tag::IMAGEWIDTH)? as i32,
            u32_tag(raw, Tag::IMAGELENGTH)? as i32,
        );
        if !image.dimensions.has_positive_area() {
            return Err(decoder_error("Image has zero size"));
        }
        if image.is_cfa {
            parse_cfa(image, raw)?;
        }
        image.set_cpp(u32_tag(raw, Tag::SAMPLESPERPIXEL)? as usize)?;
        if compression == 8 && format != 3 {
            return Err(decoder_error(
                "Only float format is supported for deflate-compressed data.",
            ));
        }
        if matches!(compression, 7 | 0x884c) && format != 1 {
            return Err(decoder_error(
                "Only 16 bit unsigned data supported for JPEG-compressed data.",
            ));
        }
        let predictor = optional_u32(raw, Tag::PREDICTOR, u32::MAX)?;
        image.white_point = Some(match raw.entry(Tag::WHITELEVEL) {
            Ok(entry) if entry.is_int() => entry.get_u32(0)? as i32,
            _ if format == 1 => (1 << bps) - 1,
            _ => 1,
        });
        let tiles = Tiles::read(raw, self.file, image.dimensions)?;
        image.create_data()?;
        tiles.decode(
            image,
            self.root.data.order,
            compression,
            bps as u8,
            predictor,
            self.fix_ljpeg,
        )?;
        handle_metadata(image, raw, self.state.options, compression)
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let image = &mut self.state.image;
        let root = &self.root.ifd;
        image.metadata.iso_speed = root
            .entry_recursive(Tag::ISOSPEEDRATINGS)
            .map_or(Ok(0), |entry| entry.get_u32(0))? as i32;
        let (make, model) = self.root.camera_id().unwrap_or_else(|error| {
            let warning = match error.message.as_str() {
                "Failed to find MAKE entry." => "rawspeed::TiffID rawspeed::TiffRootIFD::getID() const, line 331: Failed to find MAKE entry.",
                "Failed to find MODEL entry." => "rawspeed::TiffID rawspeed::TiffRootIFD::getID() const, line 333: Failed to find MODEL entry.",
                message => message,
            };
            image.errors.push(warning);
            Default::default()
        });
        let metadata = &mut image.metadata;
        metadata.make = make.to_string();
        metadata.model = model.to_string();
        if let Some(camera) = db
            .camera(&make, &model, "dng")
            .or_else(|| db.camera(&make, &model, ""))
            .or_else(|| db.camera_any_mode(&make, &model))
        {
            metadata.canonical_make.clone_from(&camera.canonical_make);
            metadata.canonical_model.clone_from(&camera.canonical_model);
            metadata.canonical_alias.clone_from(&camera.canonical_alias);
            metadata.canonical_id.clone_from(&camera.canonical_id);
        } else {
            metadata.canonical_make = make.to_string();
            metadata.canonical_model = model.to_string();
            metadata.canonical_alias = model.to_string();
            metadata.canonical_id = match root.entry_recursive(Tag::UNIQUECAMERAMODEL) {
                Some(entry) => String::from_utf8_lossy(entry.get_string()?).into_owned(),
                None => format!("{make} {model}"),
            };
        }

        for (illuminant, matrix) in [
            (Tag::CALIBRATIONILLUMINANT1, Tag::COLORMATRIX1),
            (Tag::CALIBRATIONILLUMINANT2, Tag::COLORMATRIX2),
        ] {
            if let Some(entry) = root.entry_recursive(illuminant) {
                if entry.get_u16(0)? == 21 {
                    if let Some(matrix) = root.entry_recursive(matrix) {
                        if matrix.count % 3 == 0 {
                            metadata.color_matrix = matrix.get_array(
                                matrix.count,
                                crate::tiff::TiffEntry::get_signed_rational,
                            )?;
                            if metadata.color_matrix.iter().any(|r| r.denominator == 0) {
                                metadata.color_matrix.clear();
                            }
                        }
                        break;
                    }
                }
            }
        }
        let inverse = |sample: f32| if sample > 0.0 { 1.0 / sample } else { 0.0 };
        if let Some(entry) = root.entry_recursive(Tag::ASSHOTNEUTRAL) {
            if entry.count == 3 {
                metadata.white_balance = Some([
                    inverse(entry.get_float(0)?),
                    inverse(entry.get_float(1)?),
                    inverse(entry.get_float(2)?),
                    0.0,
                ]);
            }
        } else if let Some(entry) = root.entry_recursive(Tag::ASSHOTWHITEXY) {
            if metadata.color_matrix.len() == 9 && entry.count == 2 {
                let x = entry.get_float(0)?;
                let y = entry.get_float(1)?;
                if y > 0.0 {
                    let xyz = [x / y, 1.0, (1.0 - x - y) / y];
                    let mut wb = [0.0; 4];
                    for (i, row) in metadata.color_matrix.as_chunks::<3>().0.iter().enumerate() {
                        let value = |j: usize| row[j].numerator as f32 / row[j].denominator as f32;
                        wb[i] = inverse(value(0) * xyz[0] + value(1) * xyz[1] + value(2) * xyz[2]);
                    }
                    metadata.white_balance = Some(wb);
                }
            }
        }
        Ok(())
    }
}

struct Tiles<'a> {
    size: Point,
    across: usize,
    data: Vec<Buffer<'a>>,
}

impl<'a> Tiles<'a> {
    fn read(raw: &TiffIfd<'_>, file: Buffer<'a>, image: Point) -> Result<Self> {
        let (width, height, offsets, counts) = if let Ok(offsets) = raw.entry(Tag::TILEOFFSETS) {
            (
                u32_tag(raw, Tag::TILEWIDTH)?,
                u32_tag(raw, Tag::TILELENGTH)?,
                offsets,
                raw.entry(Tag::TILEBYTECOUNTS)?,
            )
        } else {
            (
                image.x as u32,
                optional_u32(raw, Tag::ROWSPERSTRIP, image.y as u32)?,
                raw.entry(Tag::STRIPOFFSETS)?,
                raw.entry(Tag::STRIPBYTECOUNTS)?,
            )
        };
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(decoder_error("Invalid tile size"));
        }
        let across = (image.x as u32).div_ceil(width);
        let down = (image.y as u32).div_ceil(height);
        if offsets.count != counts.count
            || u64::from(across) * u64::from(down) != u64::from(counts.count)
        {
            return Err(decoder_error("Tile or strip count mismatch"));
        }
        let mut ranges = NonOverlappingRanges::default();
        let mut data = Vec::with_capacity(offsets.count as usize);
        for i in 0..offsets.count {
            let offset = offsets.get_u32(i)?;
            let count = counts.get_u32(i)?;
            if count == 0 {
                return Err(decoder_error(format!("Tile {i} is empty")));
            }
            let bytes = file.subview(offset, count)?;
            if !ranges.insert(offset as usize..offset as usize + count as usize) {
                return Err(tiff_error("Two tiles overlap. Raw corrupt!"));
            }
            data.push(bytes);
        }
        Ok(Self {
            size: Point::new(width as i32, height as i32),
            across: across as usize,
            data,
        })
    }

    fn decode(
        self,
        image: &mut RawImage,
        order: Endianness,
        compression: u16,
        bps: u8,
        predictor: u32,
        fix_ljpeg: bool,
    ) -> Result<()> {
        let workers = super::worker_count(self.data.len());
        if compression == 7 && workers > 1 && (1..=3).contains(&image.cpp()) {
            return self.decode_lossless_tiles(image, order, fix_ljpeg, workers);
        }
        for (i, data) in self.data.into_iter().enumerate() {
            let pos = Point::new(
                (i % self.across) as i32 * self.size.x,
                (i / self.across) as i32 * self.size.y,
            );
            let end = image.dimensions - pos;
            let tile = Rectangle::new(
                pos,
                Point::new(self.size.x.min(end.x), self.size.y.min(end.y)),
            );
            let stream = ByteStream::new(data, order);
            let result = match compression {
                1 => read_uncompressed(stream, image, tile, self.size.x, bps),
                7 => ljpeg::decode(stream, image, tile, self.size, fix_ljpeg),
                8 => deflate::decode(data.bytes(), image, tile, self.size, bps, predictor),
                9 => vc5::decode(stream, image, tile),
                0x884c => decode_lossy_jpeg(data.bytes(), image, pos),
                _ => Err(decoder_error(format!(
                    "DNG compression {compression} is not implemented"
                ))),
            };
            if let Err(error) = result {
                return Err(tile_error(error));
            }
        }
        Ok(())
    }

    fn decode_lossless_tiles(
        self,
        image: &mut RawImage,
        order: Endianness,
        fix_ljpeg: bool,
        workers: usize,
    ) -> Result<()> {
        let layout = ljpeg::JpegLayout::from(&*image);
        let cpp = image.cpp();
        let dim = image.dimensions;
        let stride = image.pitch() / 2;
        let mut output = image.u16_storage_mut()?.chunks_exact_mut(stride);
        let maximum = self.size;
        let mut jobs = Vec::with_capacity(self.data.len());
        // TIFF validation establishes a complete grid. Each job borrows only
        // its own samples, including tiles clipped by the right or bottom edge.
        for (band, inputs) in self.data.chunks(self.across).enumerate() {
            let height = maximum.y.min(dim.y - band as i32 * maximum.y);
            let first = jobs.len();
            for (column, &data) in inputs.iter().enumerate() {
                let width = maximum.x.min(dim.x - column as i32 * maximum.x);
                jobs.push((
                    data,
                    Point::new(width, height),
                    Vec::with_capacity(height as usize),
                ));
            }
            for mut row in output.by_ref().take(height as usize) {
                for (_, size, rows) in &mut jobs[first..] {
                    let (tile, rest) = row.split_at_mut(size.x as usize * cpp);
                    rows.push(tile);
                    row = rest;
                }
            }
        }

        let batch_size = jobs.len().div_ceil(workers);
        let first_error = std::thread::scope(|scope| {
            let handles: Vec<_> = jobs
                .chunks_mut(batch_size)
                .enumerate()
                .map(|(batch, jobs)| {
                    scope.spawn(move || {
                        for (i, (data, size, rows)) in jobs.iter_mut().enumerate() {
                            let input = ByteStream::new(*data, order);
                            if let Err(error) = ljpeg::decode_tile_rows(
                                input, layout, *size, maximum, fix_ljpeg, rows,
                            ) {
                                return Some((batch * batch_size + i, error));
                            }
                        }
                        None
                    })
                })
                .collect();
            handles
                .into_iter()
                .filter_map(|handle| handle.join().unwrap())
                .next()
        });
        if let Some((index, error)) = first_error {
            // Keep the same partially decoded image as serial dispatch on failure.
            for (_, _, rows) in &mut jobs[index + 1..] {
                for row in rows {
                    row.fill(0);
                }
            }
            return Err(tile_error(error));
        }
        Ok(())
    }
}

fn tile_error(error: crate::Error) -> crate::Error {
    decoder_error(format!(
        "Too many errors encountered. Giving up. First Error:\n{}",
        error.message
    ))
}

#[cfg(test)]
mod tile_tests {
    use super::*;

    fn zero_differences(precision: u8) -> Vec<u8> {
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xc4, 0, 20, 0, 1];
        jpeg.extend([0; 15]);
        jpeg.extend([0, 0xff, 0xc3, 0, 11, precision, 0, 2, 0, 4, 1, 1, 0x11, 0]);
        jpeg.extend([0xff, 0xda, 0, 8, 1, 1, 0, 1, 0, 0]);
        jpeg.extend([0, 0xff, 0xd9, 0, 0, 0, 0, 0]);
        jpeg
    }

    #[test]
    fn lossless_tiles_share_rows_and_clip_both_edges() {
        let inputs = [12, 13, 14, 15].map(zero_differences);
        let tiles = || Tiles {
            size: Point::new(4, 2),
            across: 2,
            data: inputs
                .iter()
                .map(|input| Buffer::new(input).unwrap())
                .collect(),
        };
        let image = || {
            let mut image = RawImage::new(RawImageType::U16);
            image.dimensions = Point::new(7, 3);
            image.create_data().unwrap();
            image
        };
        let order = Endianness::Little;
        let mut serial = image();
        let mut parallel = image();
        for (i, data) in tiles().data.into_iter().enumerate() {
            let position = Point::new(i as i32 % 2 * 4, i as i32 / 2 * 2);
            let size = Point::new(4.min(7 - position.x), 2.min(3 - position.y));
            ljpeg::decode(
                ByteStream::new(data, order),
                &mut serial,
                Rectangle::new(position, size),
                Point::new(4, 2),
                false,
            )
            .unwrap();
        }
        tiles()
            .decode_lossless_tiles(&mut parallel, order, false, 3)
            .unwrap();
        for row in 0..3 {
            assert_eq!(
                serial.u16_row(row, false).unwrap(),
                parallel.u16_row(row, false).unwrap()
            );
        }
        assert_eq!(
            parallel.u16_row(2, false).unwrap(),
            [8192, 8192, 8192, 8192, 16384, 16384, 16384]
        );
    }
}

// RawSpeed JpegDecompressor decodes to 8-bit interleaved samples, then
// widens them to u16 while clipping the slice to the uncropped image.
fn decode_lossy_jpeg(data: &[u8], image: &mut RawImage, origin: Point) -> Result<()> {
    let mut jpeg = lx_jpeg::ScanlineDecoder::new(data, lx_jpeg::DecodeOptions::default(), None)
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
    let width = jpeg.width().min(remaining.x as usize) * cpp;
    let height = jpeg.height().min(remaining.y as usize);
    let offset = origin.x as usize * cpp;
    let mut row = vec![0; jpeg.width() * cpp];
    for y in 0..height {
        if jpeg.read_scanlines(&mut row) != 1 {
            return Err(decoder_error("JPEG Error while decompressing image."));
        }
        let destination = image.u16_row_mut(origin.y as usize + y, false)?;
        destination[offset..offset + width].copy_from_slice(&row[..width]);
    }
    Ok(())
}

fn read_uncompressed(
    stream: ByteStream<'_>,
    image: &mut RawImage,
    tile: Rectangle,
    nominal_width: i32,
    bps: u8,
) -> Result<()> {
    let bits = nominal_width
        .checked_mul(image.cpp() as i32 * i32::from(bps))
        .ok_or_else(|| crate::Error::io("Integer overflow when calculating input pitch"))?;
    if bits % 8 != 0 {
        return Err(decoder_error("Input pitch is not a multiple of 8"));
    }
    let big = stream.byte_order() == Endianness::Big
        || (image.data_type() == RawImageType::U16 && !matches!(bps, 8 | 16 | 32));
    let order = if big { BitOrder::Msb } else { BitOrder::Lsb };
    Uncompressed::new(stream, image, tile, bits / 8, bps, order)?.read()
}

fn handle_metadata(
    image: &mut RawImage,
    raw: &TiffIfd<'_>,
    options: DecoderOptions,
    compression: u16,
) -> Result<()> {
    if let Some(area) = active_area(raw, image.dimensions)? {
        image.sub_frame(area)?;
    }
    if let (Ok(origin), Ok(size)) = (
        raw.entry(Tag::DEFAULTCROPORIGIN),
        raw.entry(Tag::DEFAULTCROPSIZE),
    ) {
        let pair = |entry: &crate::tiff::TiffEntry<'_>, description| -> Result<Point> {
            let read = |i| {
                let r = entry.get_rational(i)?;
                if r.denominator == 0 || r.numerator % r.denominator != 0 {
                    return Err(decoder_error(description));
                }
                Ok((r.numerator / r.denominator) as i32)
            };
            Ok(Point::new(read(0)?, read(1)?))
        };
        let within =
            |p: Point, limit: Point| (0..=limit.x).contains(&p.x) && (0..=limit.y).contains(&p.y);
        let mut pos = pair(origin, "Error decoding default crop origin")?;
        if !within(pos, image.dimensions) {
            pos = Point::default();
        }
        let mut dimensions = pair(size, "Error decoding default crop size")?;
        if !within(dimensions, image.dimensions - pos) {
            dimensions = image.dimensions - pos;
        }
        image.sub_frame(Rectangle::new(pos, dimensions))?;
    }
    if let Ok(entry) = raw.entry(Tag::DEFAULTSCALE) {
        let read = |index| -> Result<f64> {
            let r = entry.get_rational(index)?;
            if r.numerator == 0 || r.denominator == 0 {
                return Err(decoder_error("Error decoding default pixel scale"));
            }
            Ok(f64::from(r.numerator) / f64::from(r.denominator))
        };
        image.metadata.pixel_aspect_ratio = read(0)? / read(1)?;
    }
    if options.apply_stage1_dng_opcodes && raw.entry(Tag::OPCODELIST1).is_ok_and(|e| e.count > 0) {
        apply_opcodes(image, raw, Tag::OPCODELIST1)?;
    }
    if let Ok(entry) = raw.entry(Tag::LINEARIZATIONTABLE) {
        if entry.count > 0 {
            let table = entry.get_array(entry.count, crate::tiff::TiffEntry::get_u16)?;
            image.lookup = Some(TableLookup::new(&table, !options.uncorrected_raw_values)?);
            if !options.uncorrected_raw_values {
                if image.data_type() == RawImageType::U16 {
                    image.sixteen_bit_lookup()?;
                } else {
                    image.errors.push("virtual void rawspeed::RawImageDataFloat::doLookup(int, int), line 263: Float point lookup tables not implemented");
                }
                image.lookup = None;
            }
        }
    }
    set_black(image, raw)?;
    if compression == 0x884c
        && !options.uncorrected_raw_values
        && raw.entry(Tag::OPCODELIST2).is_ok()
    {
        image.scale_black_white()?;
        apply_opcodes(image, raw, Tag::OPCODELIST2)?;
        image.black_areas.clear();
        image.black_level = 0;
        image.black_level_separate = Some([0; 4]);
        image.white_point = Some(65535);
    }
    Ok(())
}

fn apply_opcodes(image: &mut RawImage, raw: &TiffIfd<'_>, tag: Tag) -> Result<()> {
    match DngOpcodes::parse(image, raw.entry(tag)?.data()).and_then(|ops| ops.apply(image)) {
        Err(error) if error.kind == ErrorKind::RawDecoder => {
            image.errors.push(error.message);
            Ok(())
        }
        result => result,
    }
}

fn set_black(image: &mut RawImage, raw: &TiffIfd<'_>) -> Result<()> {
    if let Ok(entry) = raw.entry(Tag::MASKEDAREAS) {
        if matches!(entry.kind, TiffType::Short | TiffType::Long) {
            let end = image.crop_offset() + image.dimensions;
            let full = image.uncropped_dimensions();
            for i in (0..entry.count / 4 * 4).step_by(4) {
                let top = entry.get_u32(i)?;
                let left = entry.get_u32(i + 1)?;
                let bottom = entry.get_u32(i + 2)?;
                let right = entry.get_u32(i + 3)?;
                if left >= right || top >= bottom || right > full.x as u32 || bottom > full.y as u32
                {
                    return Err(decoder_error("Bad masked area."));
                }
                if left <= image.crop_offset().x as u32 && right >= end.x as u32 {
                    image.black_areas.push(BlackArea {
                        offset: top,
                        size: bottom - top,
                        vertical: false,
                    });
                } else if top <= image.crop_offset().y as u32 && bottom >= end.y as u32 {
                    image.black_areas.push(BlackArea {
                        offset: left,
                        size: right - left,
                        vertical: true,
                    });
                }
            }
        }
        if !image.black_areas.is_empty() {
            return Ok(());
        }
    }

    image.black_level_separate = Some([0; 4]);
    let Ok(entry) = raw.entry(Tag::BLACKLEVEL) else {
        return Ok(());
    };
    let mut dim = Point::new(1, 1);
    if let Ok(repeat) = raw.entry(Tag::BLACKLEVELREPEATDIM) {
        dim = match repeat.count {
            2 => Point::new(repeat.get_u32(0)? as i32, repeat.get_u32(1)? as i32),
            1 if repeat.get_u32(0)? == 1 => Point::new(1, 1),
            _ => return Ok(()),
        };
    }
    if !dim.has_positive_area() || image.cpp() != 1 {
        return Ok(());
    }
    if u64::from(entry.count) < dim.area() {
        return Err(decoder_error("BLACKLEVEL entry is too small"));
    }
    let convert = |value: f32| -> Result<i32> {
        if f64::from(value) < f64::from(i32::MIN) || f64::from(value) > f64::from(i32::MAX) {
            return Err(decoder_error("Error decoding black level"));
        }
        Ok(value as i32)
    };
    let mut black = [0; 4];
    for (i, value) in black.iter_mut().enumerate() {
        let index = if dim.x < 2 || dim.y < 2 {
            0
        } else {
            i as u32 / 2 * dim.x as u32 + i as u32 % 2
        };
        *value = convert(entry.get_float(index)?)?;
    }
    for (tag, length, vertical) in [
        (Tag::BLACKLEVELDELTAV, image.dimensions.y, true),
        (Tag::BLACKLEVELDELTAH, image.dimensions.x, false),
    ] {
        if let Ok(entry) = raw.entry(tag) {
            if (entry.count as i32) < length {
                return Err(decoder_error("Black level delta array is too small"));
            }
            let mut sums = [0.0; 2];
            for i in 0..length as u32 {
                sums[i as usize & 1] += entry.get_float(i)?;
            }
            for (i, value) in black.iter_mut().enumerate() {
                let delta =
                    convert(sums[if vertical { i >> 1 } else { i & 1 }] / length as f32 * 2.0)?;
                *value = value.checked_add(delta).ok_or_else(|| {
                    decoder_error("Integer overflow when calculating black level")
                })?;
            }
        }
    }
    image.black_level_separate = Some(black);
    Ok(())
}
