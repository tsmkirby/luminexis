// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decoders/NefDecoder.cpp and decompressors/NikonDecompressor.cpp.
// Copyright (C) 2009-2014 Klaus Post

use std::mem::MaybeUninit;

use crate::adt::{Point, Rectangle};
use crate::bitstreams::{BitOrder, BitPump};
use crate::codes::{CodeKind, DecodeMode, HuffmanLut, PrefixCode, PrefixDecoder};
use crate::common::{RawImage, RawImageType};
use crate::decoders::{
    decoder_error, AbstractTiffDecoder, DecoderInput, DecoderState, Family, RawDecoder,
    Registration,
};
use crate::io::{Buffer, ByteStream, Endianness};
use crate::lookup::TableLookup;
use crate::metadata::{CameraMetadata, CfaColor, ColorFilterArray};
use crate::tiff::{TiffIfd, TiffRoot, TiffTag};
use crate::uncompressed::Uncompressed;
use crate::Result;

mod snef;
mod white_balance;

#[cfg(test)]
mod tests;

use snef::decode_snef;
use white_balance::read_white_balance;

const NIKON_TREES: [([u8; 16], &[u8]); 6] = [
    (
        [0, 1, 5, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0],
        &[5, 4, 3, 6, 2, 7, 1, 0, 8, 9, 11, 10, 12, 0],
    ),
    (
        [0, 1, 5, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0],
        &[0x39, 0x5a, 0x38, 0x27, 0x16, 5, 4, 3, 2, 1, 0, 11, 12, 12],
    ),
    (
        [0, 1, 4, 2, 3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        &[5, 4, 6, 3, 7, 2, 8, 1, 9, 0, 10, 11, 12],
    ),
    (
        [0, 1, 4, 3, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0, 0],
        &[5, 6, 4, 7, 8, 3, 9, 2, 1, 0, 10, 11, 12, 13, 14],
    ),
    (
        [0, 1, 5, 1, 1, 1, 1, 1, 1, 1, 2, 0, 0, 0, 0, 0],
        &[8, 0x5c, 0x4b, 0x3a, 0x29, 7, 6, 5, 4, 3, 2, 1, 0, 13, 14],
    ),
    (
        [0, 1, 4, 2, 2, 3, 1, 2, 0, 0, 0, 0, 0, 0, 0, 0],
        &[7, 6, 8, 5, 9, 4, 10, 3, 11, 12, 2, 0, 1, 13, 14],
    ),
];

pub(super) const REGISTRATION: Registration = Registration {
    family: Family::Nef,
    check_tiff: Some(check_tiff),
    construct,
};

fn check_tiff(root: &TiffRoot<'_>, _file: Buffer<'_>) -> Result<bool> {
    let (make, _) = root.camera_id()?;
    Ok(make == "NIKON CORPORATION" || make == "NIKON")
}

fn construct<'a>(input: DecoderInput<'a>) -> Result<Box<dyn RawDecoder + 'a>> {
    let DecoderInput::Tiff(root, file) = input else {
        return Err(decoder_error("Nikon decoder requires TIFF input"));
    };
    Ok(Box::new(NefDecoder {
        base: AbstractTiffDecoder::new(root, file),
    }))
}

fn decode_nikon_compressed(
    image: &mut RawImage,
    input: &[u8],
    mut metadata: ByteStream<'_>,
    bps: u32,
    uncorrected: bool,
) -> Result<()> {
    if image.cpp() != 1 || image.data_type() != RawImageType::U16 {
        return Err(decoder_error("Unexpected component count / data type"));
    }
    let dim = image.dimensions;
    if !dim.has_positive_area() || dim.x % 2 != 0 || dim.x > 8288 || dim.y > 5520 {
        return Err(decoder_error(format!(
            "Unexpected image dimensions found: ({}, {})",
            dim.x, dim.y
        )));
    }
    if !matches!(bps, 12 | 14) {
        return Err(decoder_error(format!("Invalid bpp found: {bps}")));
    }
    let v0 = u32::from(metadata.get::<u8>()?);
    let v1 = u32::from(metadata.get::<u8>()?);
    if v0 == 73 || v1 == 88 {
        metadata.skip(2110)?;
    }
    let p00 = metadata.get::<u16>()? as i32;
    let p10 = metadata.get::<u16>()? as i32;
    let p01 = metadata.get::<u16>()? as i32;
    let p11 = metadata.get::<u16>()? as i32;
    let mut p_up = [[p00, p01], [p10, p11]];
    let mut split = 0usize;
    let curve = nikon_curve(&mut metadata, bps, v0, v1, &mut split)?;
    if split >= image.dimensions.y as usize {
        split = 0;
    }
    let huff_select = (if v0 == 70 { 2 } else { 0 }) + (if bps == 14 { 3 } else { 0 });
    let lookup = TableLookup::new(&curve, !uncorrected)?;
    let mut pump = BitPump::new(input, BitOrder::Msb)?;
    let mut random = pump.peek(24)?;
    let end = dim.y as usize;
    let first_end = if split == 0 { end } else { split };
    let correction = lookup.dither_entries();
    let width = dim.x as usize;
    // The validated width is even. The two row ranges partition the image, and
    // each successful row decode writes both lanes of every pair.
    #[allow(unsafe_code)]
    unsafe {
        image.create_u16_data_with(|pixels, stride| {
            debug_assert_eq!(pixels.len(), stride * end);
            let mut output = pixels.chunks_exact_mut(stride);
            for (rows, table, las) in [
                (0..first_end, huff_select, false),
                (first_end..end, huff_select + 1, true),
            ] {
                if rows.is_empty() {
                    continue;
                }
                let (counts, values) = NIKON_TREES[table];
                let symbols: Vec<u32> = values.iter().copied().map(u32::from).collect();
                let code = PrefixCode::huffman(CodeKind::Baseline, &counts, &symbols)?;
                let mode = if las {
                    DecodeMode::Value
                } else {
                    DecodeMode::Difference { dng_bug_16: false }
                };
                let decoder = PrefixDecoder::huffman(code, mode)?;
                let lut = decoder.huffman_lut();
                for row in rows {
                    let pairs = output.next().expect("validated row count")[..width]
                        .as_chunks_mut::<2>()
                        .0;
                    let above = &mut p_up[row & 1];
                    match (las, correction) {
                        (false, Some(entries)) => decode_nikon_row::<false, true>(
                            pairs,
                            above,
                            lut,
                            &mut pump,
                            entries,
                            &mut random,
                        )?,
                        (true, Some(entries)) => decode_nikon_row::<true, true>(
                            pairs,
                            above,
                            lut,
                            &mut pump,
                            entries,
                            &mut random,
                        )?,
                        (false, None) => decode_nikon_row::<false, false>(
                            pairs,
                            above,
                            lut,
                            &mut pump,
                            &[],
                            &mut random,
                        )?,
                        (true, None) => decode_nikon_row::<true, false>(
                            pairs,
                            above,
                            lut,
                            &mut pump,
                            &[],
                            &mut random,
                        )?,
                    }
                }
            }
            debug_assert_eq!(output.len(), 0);
            Ok(())
        })?
    };
    image.lookup = uncorrected.then_some(lookup);
    Ok(())
}

fn decode_nikon_row<const LAS: bool, const DITHER: bool>(
    pairs: &mut [[MaybeUninit<u16>; 2]],
    above: &mut [i32; 2],
    lut: HuffmanLut<'_>,
    pump: &mut BitPump<'_>,
    entries: &[u32],
    random: &mut u32,
) -> Result<()> {
    let entries = DITHER.then(|| <&[u32; 65536]>::try_from(entries).expect("dither table"));
    let (first, rest) = pairs.split_first_mut().expect("validated row width");
    pump.fill_huffman_wide::<false>()?;
    first[0].write(decode_nikon_sample::<LAS>(
        &mut above[0],
        lut,
        pump,
        entries,
        random,
    )?);
    if pump.fill_level() < 32 {
        pump.fill_huffman::<false>()?;
    }
    first[1].write(decode_nikon_sample::<LAS>(
        &mut above[1],
        lut,
        pump,
        entries,
        random,
    )?);
    let mut predictors = *above;
    for pair in rest {
        pump.fill_huffman_wide::<false>()?;
        pair[0].write(decode_nikon_sample::<LAS>(
            &mut predictors[0],
            lut,
            pump,
            entries,
            random,
        )?);
        if pump.fill_level() < 32 {
            pump.fill_huffman::<false>()?;
        }
        pair[1].write(decode_nikon_sample::<LAS>(
            &mut predictors[1],
            lut,
            pump,
            entries,
            random,
        )?);
    }
    Ok(())
}

#[inline(always)]
fn decode_nikon_sample<const LAS: bool>(
    predictor: &mut i32,
    lut: HuffmanLut<'_>,
    pump: &mut BitPump<'_>,
    entries: Option<&[u32; 65536]>,
    random: &mut u32,
) -> Result<u16> {
    let value = lut.decode_cached(pump)?;
    let diff = if LAS {
        decode_las_difference(value as u8, pump)?
    } else {
        value
    };
    *predictor += diff;
    let value = (*predictor).clamp(0, 32767) as u16;
    Ok(entries.map_or(value, |table| {
        TableLookup::dither_sample(table, value, random)
    }))
}

fn decode_las_difference(symbol: u8, pump: &mut BitPump<'_>) -> Result<i32> {
    match symbol {
        0 => return Ok(0),
        16 => return Ok(-32768),
        _ => {}
    }
    let len = symbol & 15;
    let shift = symbol >> 4;
    let width = len - shift;
    let bits = if width == 0 {
        0
    } else {
        pump.get_msb(width)? as i32
    };
    let mut diff = (((bits << 1) + 1) << shift) >> 1;
    if diff & (1 << (len - 1)) == 0 {
        diff -= (1 << len) - i32::from(shift == 0);
    }
    Ok(diff)
}

fn nikon_curve(
    metadata: &mut ByteStream<'_>,
    bps: u32,
    v0: u32,
    v1: u32,
    split: &mut usize,
) -> Result<Vec<u16>> {
    let effective_bps = if v0 == 68 && v1 == 64 { bps - 2 } else { bps };
    let mut curve: Vec<u16> = (0..((1u32 << effective_bps & 0x7fff) + 1))
        .map(|v| v as u16)
        .collect();
    let csize = metadata.get::<u16>()? as usize;
    let step = if csize > 1 {
        curve.len() / (csize - 1)
    } else {
        0
    };
    if v0 == 68 && matches!(v1, 32 | 64) && step > 0 {
        if (csize - 1) * step != curve.len() - 1 {
            return Err(decoder_error("Bad curve segment count"));
        }
        for i in 0..csize {
            curve[i * step] = metadata.get::<u16>()?;
        }
        for i in 0..curve.len() - 1 {
            let rem = i % step;
            let a = i - rem;
            let b = a + step;
            curve[i] = (((step - rem) * curve[a] as usize + rem * curve[b] as usize) / step) as u16;
        }
        metadata.set_position(562)?;
        *split = metadata.get::<u16>()? as usize;
    } else if v0 != 70 {
        if csize == 0 || csize > 0x4001 {
            return Err(decoder_error("Don't know how to compute curve"));
        }
        return metadata.get_vec::<u16>(csize as u32);
    }
    curve.pop();
    Ok(curve)
}

struct NefDecoder<'a> {
    base: AbstractTiffDecoder<'a>,
}

impl NefDecoder<'_> {
    fn raw_ifd(&self) -> Result<&TiffIfd<'_>> {
        self.base.root.ifd.ifd_with_tag(TiffTag::CFAPATTERN, 0)
    }

    fn dimensions(raw: &TiffIfd<'_>) -> Result<Point> {
        Ok(Point::new(
            raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)? as i32,
            raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)? as i32,
        ))
    }

    fn bps(raw: &TiffIfd<'_>) -> Result<u32> {
        raw.entry(TiffTag::BITSPERSAMPLE)?.get_u32(0)
    }

    fn is_snef(raw: &TiffIfd<'_>) -> Result<bool> {
        let bytes = raw.entry(TiffTag::STRIPBYTECOUNTS)?.get_u32(0)?;
        let width = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let height = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        Ok(bytes % 3 == 0 && u64::from(bytes / 3) == u64::from(width) * u64::from(height))
    }

    fn is_uncompressed(raw: &TiffIfd<'_>) -> Result<bool> {
        let w = raw.entry(TiffTag::IMAGEWIDTH)?.get_u32(0)?;
        let h = raw.entry(TiffTag::IMAGELENGTH)?.get_u32(0)?;
        let bps = Self::bps(raw)?;
        if w == 0 || h == 0 || bps == 0 {
            return Ok(false);
        }
        let bytes = raw.entry(TiffTag::STRIPBYTECOUNTS)?.get_u32(0)? as u64;
        let pixels = u64::from(w) * u64::from(h);
        let available = bytes * 8 / u64::from(bps);
        if available < pixels {
            return Ok(false);
        }
        if available == pixels {
            return Ok(true);
        }
        let required = (u64::from(bps) * pixels).div_ceil(8);
        let padding = bytes.saturating_sub(required);
        Ok(padding % u64::from(h) == 0 && padding / u64::from(h) < 16)
    }

    fn mode(&self) -> Result<String> {
        let raw = self.base.largest_ifd(TiffTag::CFAPATTERN)?;
        let bps = Self::bps(raw)?;
        let compression = raw.entry(TiffTag::COMPRESSION)?.get_u32(0)?;
        if Self::is_snef(raw)? {
            return Ok("sNEF-uncompressed".to_owned());
        }
        Ok(format!(
            "{bps}bit-{}",
            if compression == 1 || Self::is_uncompressed(raw)? {
                "uncompressed"
            } else {
                "compressed"
            }
        ))
    }

    fn decode_d100_uncompressed(&mut self) -> Result<()> {
        let ifd = self.base.root.ifd.ifd_with_tag(TiffTag::STRIPOFFSETS, 1)?;
        let offset = ifd.entry(TiffTag::STRIPOFFSETS)?.get_u32(0)?;
        let bytes = self.base.file.tail(offset)?;
        if bytes.is_empty() {
            return Err(decoder_error("No input to decode!"));
        }
        let dim = Point::new(3040, 2024);
        let pitch = 12 * dim.x / 8 + (dim.x + 2) / 10;
        let image = &mut self.base.state.image;
        image.dimensions = dim;
        let tile = Rectangle::new(Point::default(), dim);
        // The shared constructor only needs the dimensions. Validate the stream
        // before allocating, as the vendored D100 path does.
        let input = ByteStream::new(bytes, Endianness::Little);
        input.peek_bytes((pitch * dim.y) as u32)?;
        image.create_data()?;
        Uncompressed::new(input, image, tile, pitch, 12, BitOrder::Msb)?
            .decode_12bit_with_control(Endianness::Big)
    }

    fn decode_uncompressed(&mut self) -> Result<()> {
        let raw = self.base.largest_ifd(TiffTag::CFAPATTERN)?;
        let dim = Self::dimensions(raw)?;
        let (w, h) = (dim.x as u32, dim.y as u32);
        let mut bps = Self::bps(raw)?;
        if w == 0 || h == 0 || w > 8288 || h > 5520 {
            return Err(decoder_error(format!(
                "Unexpected image dimensions found: ({w}; {h})"
            )));
        }
        let offsets = raw.entry(TiffTag::STRIPOFFSETS)?;
        let counts = raw.entry(TiffTag::STRIPBYTECOUNTS)?;
        let rows_per_strip = raw.entry(TiffTag::ROWSPERSTRIP)?.get_u32(0)?;
        if counts.count != offsets.count {
            return Err(decoder_error(format!(
                "Byte count number does not match strip size: count:{}, stips:{} ",
                counts.count, offsets.count
            )));
        }
        if rows_per_strip == 0 || rows_per_strip > h || h.div_ceil(rows_per_strip) != counts.count {
            return Err(decoder_error(format!(
                "Invalid y per slice {rows_per_strip} or strip count {} (height = {h})",
                counts.count
            )));
        }

        let mut strips = Vec::with_capacity(counts.count as usize);
        for i in 0..counts.count {
            let offset = offsets.get_u32(i)?;
            let size = counts.get_u32(i)?;
            if size == 0 {
                return Err(decoder_error(format!("Slice {i} is empty")));
            }
            if !self.base.file.is_valid(offset, size) {
                return Err(decoder_error("Slice offset/count invalid"));
            }
            let y = i * rows_per_strip;
            let rows = rows_per_strip.min(h - y);
            strips.push((self.base.file.subview(offset, size)?, y, rows));
        }
        if bps == 14 && w * strips[0].2 * 2 == strips[0].0.len() {
            bps = 16;
        }
        let state = &mut self.base.state;
        let image = &mut state.image;
        image.dimensions = dim;
        image.create_data()?;
        let bps = state.hints.int("real_bpp", bps as i32);
        if !matches!(bps, 12 | 14 | 16) {
            return Err(decoder_error(format!("Invalid bpp found: {bps}")));
        }
        let mangled = state.hints.get("coolpixmangled").is_some();
        let split = state.hints.get("coolpixsplit").is_some();
        let override_msb = state.hints.get("msb_override").is_some();
        let order = if (self.base.root.data.order == Endianness::Big) ^ override_msb {
            BitOrder::Msb
        } else {
            BitOrder::Lsb
        };
        for (strip, y, rows) in strips {
            let input = ByteStream::new(strip, Endianness::Little);
            let tile = Rectangle::new(Point::new(0, y as i32), Point::new(dim.x, rows as i32));
            let packed_pitch = dim.x * bps / 8;
            if mangled {
                Uncompressed::new(input, image, tile, packed_pitch, 12, BitOrder::Msb32)?.read()?;
            } else if split {
                read_coolpix_split(input, image, tile, packed_pitch)?;
            } else {
                if strip.len() % rows != 0 {
                    return Err(decoder_error("Inconsistent row size"));
                }
                Uncompressed::new(
                    input,
                    image,
                    tile,
                    (strip.len() / rows) as i32,
                    bps as u8,
                    order,
                )?
                .read()?;
            }
        }
        Ok(())
    }
}

fn read_coolpix_split(
    mut input: ByteStream<'_>,
    image: &mut RawImage,
    tile: Rectangle,
    pitch: i32,
) -> Result<()> {
    let dim = tile.dimensions;
    if dim.y % 2 != 0 {
        return Err(decoder_error("Odd number of rows"));
    }
    if dim.x % 8 != 0 {
        return Err(decoder_error("Column count isn't multiple of 8"));
    }
    if pitch != 3 * dim.x / 2 {
        return Err(decoder_error("Unexpected input pitch"));
    }
    let half = (dim.y / 2 * pitch) as u32;
    let mut even = BitPump::new(input.get_bytes(half)?, BitOrder::Msb)?;
    let mut odd = BitPump::new(input.get_bytes(half)?, BitOrder::Msb)?;
    // The vendored loop uses the slice height as its absolute end row.
    for (line, row) in (tile.position.y..dim.y).enumerate() {
        let pump = if line % 2 == 0 { &mut even } else { &mut odd };
        for sample in image.u16_row_mut(row as usize, false)? {
            *sample = pump.get(12)? as u16;
        }
    }
    Ok(())
}

impl RawDecoder for NefDecoder<'_> {
    fn state(&mut self) -> &mut DecoderState {
        &mut self.base.state
    }

    fn check_support_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.base.root.camera_id()?;
        let mode = self.mode()?;
        let raw = self.raw_ifd()?;
        let dim = Self::dimensions(raw)?;
        let extended = format!("{}x{}-{mode}", dim.x, dim.y);
        let selected = if db.camera(&make, &model, &extended).is_some() {
            extended.as_str()
        } else {
            mode.as_str()
        };
        self.base
            .state
            .check_camera_supported(db, &make, &model, selected, 5)?;
        Ok(())
    }

    fn decode_raw_internal(&mut self) -> Result<()> {
        let raw = self.raw_ifd()?;
        let compression = raw.entry(TiffTag::COMPRESSION)?.get_u32(0)?;
        let offsets = raw.entry(TiffTag::STRIPOFFSETS)?;
        let counts = raw.entry(TiffTag::STRIPBYTECOUNTS)?;
        let root = &self.base.root.ifd;
        let file = self.base.file;
        if root
            .entry_recursive(TiffTag::MODEL)
            .ok_or_else(|| crate::tiff::tiff_error("Missing Nikon model"))?
            .get_string()?
            == b"NIKON D100 "
        {
            let offset = offsets.get_u32(0)?;
            if !file.is_valid(offset, 1) {
                return Err(decoder_error("Image data outside of file."));
            }
            let test = file.subview(offset, 256)?.bytes();
            if (15..256).step_by(16).all(|i| test[i] == 0) {
                return self.decode_d100_uncompressed();
            }
        }

        if compression == 1
            || self.base.state.hints.get("force_uncompressed").is_some()
            || Self::is_uncompressed(raw)?
        {
            return self.decode_uncompressed();
        }
        if Self::is_snef(raw)? {
            let raw = self.base.largest_ifd(TiffTag::CFAPATTERN)?;
            let offset = raw.entry(TiffTag::STRIPOFFSETS)?.get_u32(0)?;
            let dim = Self::dimensions(raw)?;
            let wb = root.entry_recursive(TiffTag(12));
            return decode_snef(&mut self.base.state.image, dim, file, offset, wb);
        }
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
        let offset = offsets.get_u32(0)?;
        let size = counts.get_u32(0)?;
        if !file.is_valid(offset, size) {
            return Err(decoder_error(
                "Invalid strip byte count. File probably truncated.",
            ));
        }
        if compression != 34713 {
            return Err(decoder_error("Unsupported compression"));
        }

        let bps = Self::bps(raw)?;
        let dim = Self::dimensions(raw)?;
        let metadata = root
            .entry_recursive(TiffTag(0x0096))
            .or_else(|| root.entry_recursive(TiffTag(0x008c)))
            .ok_or_else(|| decoder_error("Missing linearization table."))?
            .data();
        let state = &mut self.base.state;
        state.image.dimensions = dim;
        decode_nikon_compressed(
            &mut state.image,
            file.subview(offset, size)?.bytes(),
            metadata,
            bps,
            state.options.uncorrected_raw_values,
        )
    }

    fn decode_metadata_internal(&mut self, db: &CameraMetadata) -> Result<()> {
        let (make, model) = self.base.root.camera_id()?;
        let root = &self.base.root.ifd;
        let iso = match root.entry_recursive(TiffTag::ISOSPEEDRATINGS) {
            Some(entry) => entry.get_u32(0)? as i32,
            None => 0,
        };
        let wb = read_white_balance(root)?;
        let mode = self.mode()?;
        let dim = Self::dimensions(self.raw_ifd()?)?;
        let extended = format!("{}x{}-{mode}", dim.x, dim.y);
        let selected = if db.camera(&make, &model, &extended).is_some() {
            extended.as_str()
        } else if db.camera(&make, &model, &mode).is_some() {
            mode.as_str()
        } else {
            ""
        };
        let black_levels = if let Some(levels) = root.entry_recursive(TiffTag::NIKON_BLACKLEVEL) {
            if levels.count != 4 {
                return Err(decoder_error(format!(
                    "BlackLevel has {} entries instead of 4",
                    levels.count
                )));
            }
            let bps = Self::bps(self.base.largest_ifd(TiffTag::CFAPATTERN)?)?;
            if !matches!(bps, 12 | 14) {
                return Err(decoder_error(format!("Bad bit per pixel: {bps}")));
            }
            let shift = 14 - bps;
            let values = [
                levels.get_u16(0)?,
                levels.get_u16(1)?,
                levels.get_u16(2)?,
                levels.get_u16(3)?,
            ];
            Some(values.map(|v| i32::from(v >> shift)))
        } else {
            None
        };
        let state = &mut self.base.state;
        let image = &mut state.image;
        image.cfa = ColorFilterArray::with_colors(
            Point::new(2, 2),
            &[
                CfaColor::Red,
                CfaColor::Green,
                CfaColor::Green,
                CfaColor::Blue,
            ],
        )?;
        if let Some(wb) = wb {
            image.metadata.white_balance = Some(wb);
        }
        if state.hints.get("nikon_wb_adjustment").is_some() {
            if let Some(wb) = &mut image.metadata.white_balance {
                wb[0] *= 256.0 / 527.0;
                wb[2] *= 256.0 / 317.0;
            }
        }
        if black_levels.is_some() {
            image.black_level_separate = black_levels;
        }
        let (white, black) = (image.white_point, image.black_level);
        let full = Rectangle::new(Point::default(), image.dimensions);
        state.set_metadata(db, &make, &model, selected, iso, full)?;
        if white.is_some() {
            state.image.white_point = white;
        }
        if black != -1 {
            state.image.black_level = black;
        }
        Ok(())
    }
}
