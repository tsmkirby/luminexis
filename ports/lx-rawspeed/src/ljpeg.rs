// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/{AbstractLJpegDecoder,LJpegDecoder,
// LJpegDecompressor,JpegMarkers}. See NOTICE for the JPEG lineage.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use std::sync::Arc;

use crate::adt::{Point, Rectangle};
use crate::bitstreams::{BitOrder, BitPump};
use crate::codes::{CodeKind, DecodeMode, HuffmanLut, PrefixCode, PrefixDecoder};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::{Buffer, ByteStream, Endianness};
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegMarker(pub u8);

impl JpegMarker {
    pub const STUFF: Self = Self(0x00);
    pub const SOF0: Self = Self(0xc0);
    pub const SOF1: Self = Self(0xc1);
    pub const SOF2: Self = Self(0xc2);
    pub const SOF3: Self = Self(0xc3);
    pub const SOF5: Self = Self(0xc5);
    pub const SOF6: Self = Self(0xc6);
    pub const SOF7: Self = Self(0xc7);
    pub const JPG: Self = Self(0xc8);
    pub const SOF9: Self = Self(0xc9);
    pub const SOF10: Self = Self(0xca);
    pub const SOF11: Self = Self(0xcb);
    pub const SOF13: Self = Self(0xcd);
    pub const SOF14: Self = Self(0xce);
    pub const SOF15: Self = Self(0xcf);
    pub const DHT: Self = Self(0xc4);
    pub const DAC: Self = Self(0xcc);
    pub const RST0: Self = Self(0xd0);
    pub const RST1: Self = Self(0xd1);
    pub const RST2: Self = Self(0xd2);
    pub const RST3: Self = Self(0xd3);
    pub const RST4: Self = Self(0xd4);
    pub const RST5: Self = Self(0xd5);
    pub const RST6: Self = Self(0xd6);
    pub const RST7: Self = Self(0xd7);
    pub const SOI: Self = Self(0xd8);
    pub const EOI: Self = Self(0xd9);
    pub const SOS: Self = Self(0xda);
    pub const DQT: Self = Self(0xdb);
    pub const DNL: Self = Self(0xdc);
    pub const DRI: Self = Self(0xdd);
    pub const DHP: Self = Self(0xde);
    pub const EXP: Self = Self(0xdf);
    pub const APP0: Self = Self(0xe0);
    pub const APP1: Self = Self(0xe1);
    pub const APP2: Self = Self(0xe2);
    pub const APP3: Self = Self(0xe3);
    pub const APP4: Self = Self(0xe4);
    pub const APP5: Self = Self(0xe5);
    pub const APP6: Self = Self(0xe6);
    pub const APP7: Self = Self(0xe7);
    pub const APP8: Self = Self(0xe8);
    pub const APP9: Self = Self(0xe9);
    pub const APP10: Self = Self(0xea);
    pub const APP11: Self = Self(0xeb);
    pub const APP12: Self = Self(0xec);
    pub const APP13: Self = Self(0xed);
    pub const APP14: Self = Self(0xee);
    pub const APP15: Self = Self(0xef);
    pub const JPG0: Self = Self(0xf0);
    pub const JPG13: Self = Self(0xfd);
    pub const COM: Self = Self(0xfe);
    pub const TEM: Self = Self(0x01);
    pub const FILL: Self = Self(0xff);

    pub fn peek(stream: ByteStream<'_>) -> Result<Option<Self>> {
        let [prefix, code] = stream.peek_bytes(2)?.try_into().unwrap();
        Ok((prefix == 0xff && code != 0 && code != 0xff).then_some(Self(code)))
    }

    pub fn advance(stream: &mut ByteStream<'_>, skip_padding: bool) -> Result<Self> {
        while stream.remaining() >= 2 {
            if let Some(marker) = Self::peek(*stream)? {
                stream.skip(2)?;
                return Ok(marker);
            }
            if !skip_padding {
                break;
            }
            stream.skip(1)?;
        }
        Err(decoder_error(
            "(Noskip) Expected marker not found. Probably corrupt file.",
        ))
    }

    pub fn restart_number(self) -> Option<usize> {
        (0xd0..=0xd7)
            .contains(&self.0)
            .then(|| usize::from(self.0 - 0xd0))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Component {
    pub id: u8,
    pub sampling: Point,
    pub table: usize,
}

#[derive(Debug)]
pub struct Frame {
    pub precision: u8,
    pub size: Point,
    pub components: Vec<Component>,
}

pub struct Scan<'a> {
    pub frame: &'a Frame,
    pub predictor_mode: u8,
    pub point_transform: u8,
    pub restart_mcus: u16,
    pub tables: &'a [Option<Arc<PrefixDecoder>>; 4],
}

impl Scan<'_> {
    pub fn table(&self, component: usize) -> Result<&PrefixDecoder> {
        self.frame
            .components
            .get(component)
            .and_then(|info| self.tables[info.table].as_deref())
            .ok_or_else(|| decoder_error("Invalid Huffman table selection."))
    }

    pub fn initial_predictor(&self) -> u16 {
        1 << (self.frame.precision - self.point_transform - 1)
    }
}

/// The shared marker parser. Vendor subclasses supply their scan decoder.
/// The callback returns the number of entropy bytes consumed before the marker.
pub fn decode_markers(
    input: ByteStream<'_>,
    image: &mut RawImage,
    mode: DecodeMode,
    implicit_eoi: bool,
    mut decode_scan: impl FnMut(Scan<'_>, &[u8], &mut RawImage) -> Result<u32>,
) -> Result<()> {
    parse_markers(
        input,
        JpegLayout::from(&*image),
        mode,
        implicit_eoi,
        |scan, bytes| decode_scan(scan, bytes, image),
    )
}

#[derive(Clone, Copy)]
pub(crate) struct JpegLayout {
    dimensions: Point,
    cpp: usize,
    subsampling: Point,
}

impl From<&RawImage> for JpegLayout {
    fn from(image: &RawImage) -> Self {
        Self {
            dimensions: image.dimensions,
            cpp: image.cpp(),
            subsampling: image.metadata.subsampling,
        }
    }
}

fn parse_markers(
    mut input: ByteStream<'_>,
    layout: JpegLayout,
    mode: DecodeMode,
    implicit_eoi: bool,
    mut decode_scan: impl FnMut(Scan<'_>, &[u8]) -> Result<u32>,
) -> Result<()> {
    if !layout.dimensions.has_positive_area() {
        return Err(decoder_error("Image has zero size"));
    }
    input.set_byte_order(Endianness::Big);
    if JpegMarker::advance(&mut input, false)? != JpegMarker::SOI {
        return Err(decoder_error(
            "Image did not start with SOI. Probably not an LJPEG",
        ));
    }
    let mut tables: [Option<Arc<PrefixDecoder>>; 4] = Default::default();
    let mut codes = Vec::new();
    let mut frame = None;
    let mut saw_scan = false;
    let mut restart = None;
    let mut saw_dht = false;
    loop {
        let marker = JpegMarker::advance(&mut input, true)?;
        if marker == JpegMarker::EOI {
            break;
        }
        let length = u32::from(input.peek::<u16>(0)?);
        let mut segment = input.get_stream(length)?;
        segment.skip(2)?;
        match marker {
            JpegMarker::DHT => {
                if saw_scan {
                    return Err(decoder_error("Found second DHT marker after SOS"));
                }
                parse_dht(segment, mode, &mut tables, &mut codes)?;
                saw_dht = true;
            }
            JpegMarker::SOF3 => {
                if saw_scan {
                    return Err(decoder_error("Found second SOF marker after SOS"));
                }
                if frame.is_some() {
                    return Err(decoder_error("Found second SOF marker"));
                }
                frame = Some(parse_sof(segment, layout)?);
            }
            JpegMarker::SOS => {
                if saw_scan {
                    return Err(decoder_error("Found second SOS marker"));
                }
                if !saw_dht {
                    return Err(decoder_error("Did not find DHT marker before SOS."));
                }
                let frame = frame
                    .as_mut()
                    .ok_or_else(|| decoder_error("Did not find SOF marker before SOS."))?;
                let (predictor_mode, point_transform) = parse_sos(segment, frame, &tables)?;
                let scan = Scan {
                    frame,
                    predictor_mode,
                    point_transform,
                    restart_mcus: restart.unwrap_or(0),
                    tables: &tables,
                };
                let length = decode_scan(scan, input.remaining_bytes())?;
                input.skip(length)?;
                saw_scan = true;
                if implicit_eoi {
                    return Ok(());
                }
            }
            JpegMarker::DQT => return Err(decoder_error("Not a valid RAW file.")),
            JpegMarker::DRI => {
                if restart.is_some() {
                    return Err(decoder_error("Found second DRI marker"));
                }
                if segment.remaining() != 2 {
                    return Err(decoder_error("Invalid DRI header length."));
                }
                restart = Some(segment.get()?);
            }
            _ => {}
        }
    }
    if !saw_scan {
        return Err(decoder_error("Did not find SOS marker."));
    }
    Ok(())
}

fn parse_dht(
    mut data: ByteStream<'_>,
    mode: DecodeMode,
    tables: &mut [Option<Arc<PrefixDecoder>>; 4],
    cache: &mut Vec<(PrefixCode, Arc<PrefixDecoder>)>,
) -> Result<()> {
    while data.remaining() > 0 {
        let info = data.get::<u8>()?;
        if info >> 4 != 0 {
            return Err(decoder_error("Unsupported Table class."));
        }
        let index = usize::from(info & 15);
        let table = tables
            .get_mut(index)
            .ok_or_else(|| decoder_error("Invalid huffman table destination id."))?;
        if table.is_some() {
            return Err(decoder_error("Duplicate table definition"));
        }
        let counts = data.get_bytes(16)?;
        let count = PrefixCode::huffman_count(CodeKind::Baseline, counts)?;
        if count > 17 {
            return Err(decoder_error("Invalid DHT table."));
        }
        let values: Vec<_> = data
            .get_bytes(count as u32)?
            .iter()
            .map(|&byte| u32::from(byte))
            .collect();
        let code = PrefixCode::huffman(CodeKind::Baseline, counts, &values)?;
        let decoder = if let Some((_, decoder)) = cache.iter().find(|(cached, _)| *cached == code) {
            Arc::clone(decoder)
        } else {
            let decoder = Arc::new(PrefixDecoder::huffman(code.clone(), mode)?);
            cache.push((code, Arc::clone(&decoder)));
            decoder
        };
        *table = Some(decoder);
    }
    Ok(())
}

fn parse_sof(mut data: ByteStream<'_>, layout: JpegLayout) -> Result<Frame> {
    let precision = data.get::<u8>()?;
    let h = i32::from(data.get::<u16>()?);
    let w = i32::from(data.get::<u16>()?);
    let count = data.get::<u8>()?;
    if !(2..=16).contains(&precision) {
        return Err(decoder_error(format!("Invalid precision ({precision}).")));
    }
    if h == 0 || w == 0 {
        return Err(decoder_error("Frame width or height set to zero"));
    }
    if !(1..=4).contains(&count) {
        return Err(decoder_error("Only from 1 to 4 components are supported."));
    }
    if usize::from(count) < layout.cpp {
        return Err(decoder_error(
            "Component count should be no less than sample count",
        ));
    }
    if i32::from(count) > layout.dimensions.x {
        return Err(decoder_error(
            "Component count should be no greater than row length",
        ));
    }
    if data.remaining() != u32::from(count) * 3 {
        return Err(decoder_error("Header size mismatch."));
    }
    let mut components = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let id = data.get()?;
        let sampling = data.get::<u8>()?;
        let sampling = Point::new(i32::from(sampling >> 4), i32::from(sampling & 15));
        if !(1..=4).contains(&sampling.x) || !(1..=4).contains(&sampling.y) {
            return Err(decoder_error("Horizontal sampling factor is invalid."));
        }
        if data.get::<u8>()? != 0 {
            return Err(decoder_error("Quantized components not supported."));
        }
        components.push(Component {
            id,
            sampling,
            table: 0,
        });
    }
    if components[0].sampling != layout.subsampling {
        return Err(decoder_error(
            "LJpeg's subsampling does not match image's subsampling.",
        ));
    }
    Ok(Frame {
        precision,
        size: Point::new(w, h),
        components,
    })
}

fn parse_sos(
    mut data: ByteStream<'_>,
    frame: &mut Frame,
    tables: &[Option<Arc<PrefixDecoder>>; 4],
) -> Result<(u8, u8)> {
    if data.remaining() as usize != 1 + 2 * frame.components.len() + 3 {
        return Err(decoder_error("Invalid SOS header length."));
    }
    if usize::from(data.get::<u8>()?) != frame.components.len() {
        return Err(decoder_error("Component number mismatch."));
    }
    for _ in 0..frame.components.len() {
        let id = data.get::<u8>()?;
        let table = usize::from(data.get::<u8>()? >> 4);
        if !tables.get(table).is_some_and(Option::is_some) {
            return Err(decoder_error("Invalid Huffman table selection."));
        }
        frame
            .components
            .iter_mut()
            .rfind(|component| component.id == id)
            .ok_or_else(|| decoder_error("Invalid Component Selector"))?
            .table = table;
    }
    let predictor = data.get::<u8>()?;
    if predictor > 8 {
        return Err(decoder_error("Invalid predictor mode."));
    }
    if data.get::<u8>()? != 0 {
        return Err(decoder_error("Se/Ah not zero."));
    }
    let point = data.get::<u8>()?;
    if point > 15 {
        return Err(decoder_error("Invalid Point transform."));
    }
    if point != 0 {
        return Err(decoder_error("Point transform not supported."));
    }
    Ok((predictor, point))
}

pub fn decode(
    input: ByteStream<'_>,
    image: &mut RawImage,
    tile: Rectangle,
    maximum: Point,
    dng_bug_16: bool,
) -> Result<()> {
    check_image(image)?;
    check_tile(image, tile)?;
    if !tile.dimensions.has_positive_area() {
        return Ok(());
    }
    if maximum.x < tile.dimensions.x || maximum.y < tile.dimensions.y {
        return Err(decoder_error(
            "Requested tile is larger than tile's maximal dimensions",
        ));
    }
    decode_scan_with(
        input,
        JpegLayout::from(&*image),
        maximum,
        dng_bug_16,
        |frame, mcu, recipes, restart, bytes| {
            decompress(image, tile, frame, mcu, recipes, restart, bytes)
        },
    )
}

pub(crate) fn decode_tile_rows(
    input: ByteStream<'_>,
    layout: JpegLayout,
    size: Point,
    maximum: Point,
    dng_bug_16: bool,
    rows: &mut [&mut [u16]],
) -> Result<()> {
    decode_scan_with(
        input,
        layout,
        maximum,
        dng_bug_16,
        |frame, mcu, recipes, restart, bytes| {
            let width = check_scan(size, layout.cpp, frame, mcu, recipes, restart)?;
            decompress_rows(
                rows.iter_mut().map(|row| &mut **row),
                size.y as usize,
                width,
                frame,
                mcu,
                recipes,
                restart as usize,
                bytes,
            )
        },
    )
}

#[allow(dead_code)]
pub(crate) fn decode_tile_band(
    input: ByteStream<'_>,
    layout: JpegLayout,
    size: Point,
    maximum: Point,
    dng_bug_16: bool,
    dest: &mut [u16],
    stride: usize,
    first: usize,
    end: usize,
) -> Result<()> {
    decode_scan_with(
        input,
        layout,
        maximum,
        dng_bug_16,
        |frame, mcu, recipes, restart, bytes| {
            let width = check_scan(size, layout.cpp, frame, mcu, recipes, restart)?;
            decompress_rows(
                dest.chunks_exact_mut(stride).map(|row| &mut row[first..end]),
                size.y as usize,
                width,
                frame,
                mcu,
                recipes,
                restart as usize,
                bytes,
            )
        },
    )
}

fn decode_scan_with(
    input: ByteStream<'_>,
    layout: JpegLayout,
    maximum: Point,
    dng_bug_16: bool,
    mut decompress_scan: impl FnMut(Point, Point, &[(&PrefixDecoder, u16)], i32, &[u8]) -> Result<u32>,
) -> Result<()> {
    parse_markers(
        input,
        layout,
        DecodeMode::Difference { dng_bug_16 },
        false,
        |scan, input| {
            if scan.predictor_mode != 1 {
                return Err(decoder_error(format!(
                    "Unsupported predictor mode: {}",
                    scan.predictor_mode
                )));
            }
            if scan
                .frame
                .components
                .iter()
                .any(|component| component.sampling != Point::new(1, 1))
            {
                return Err(decoder_error("Unsupported subsampling"));
            }
            let width = maximum
                .x
                .checked_mul(layout.cpp as i32)
                .ok_or_else(|| decoder_error("Maximal output tile is too large"))?;
            let size = scan.frame.size;
            let count = scan.frame.components.len() as u64;
            if Point::new(width, maximum.y).area() != count * size.area() {
                return Err(decoder_error(
                    "LJpeg frame area does not match maximal tile area",
                ));
            }
            if width % size.x != 0 || maximum.y % size.y != 0 {
                return Err(decoder_error(
                    "Maximal output tile size is not a multiple of LJpeg frame size",
                ));
            }
            let mcu = Point::new(width / size.x, maximum.y / size.y);
            if mcu.area() != count {
                return Err(decoder_error(
                    "Unexpected MCU size, does not match LJpeg component count",
                ));
            }
            let restart = i32::from(scan.restart_mcus);
            let rows = if restart == 0 {
                size.y
            } else {
                if restart % size.x != 0 {
                    return Err(decoder_error(
                        "Restart interval is not a multiple of frame row size",
                    ));
                }
                restart / size.x
            };
            let predictors = (0..count as usize)
                .map(|c| Ok((scan.table(c)?, scan.initial_predictor())))
                .collect::<Result<Vec<_>>>()?;
            decompress_scan(size, mcu, &predictors, rows, input)
        },
    )
}

pub fn decompress(
    image: &mut RawImage,
    tile: Rectangle,
    frame: Point,
    mcu: Point,
    recipes: &[(&PrefixDecoder, u16)],
    restart_rows: i32,
    bytes: &[u8],
) -> Result<u32> {
    check_image(image)?;
    if !tile.dimensions.has_positive_area() {
        return Err(decoder_error("Tile has zero size"));
    }
    check_tile(image, tile)?;
    let width = check_scan(
        tile.dimensions,
        image.cpp(),
        frame,
        mcu,
        recipes,
        restart_rows,
    )?;
    let x_start = tile.position.x as usize * image.cpp();
    let y_start = tile.position.y as usize;
    let height = tile.dimensions.y as usize;
    let pitch = image.pitch() / 2;
    if !image.is_allocated()
        || y_start + height > image.uncropped_dimensions().y as usize
        || x_start + width > image.uncropped_dimensions().x as usize * image.cpp()
    {
        return Err(decoder_error("Row outside image"));
    }
    let rows = image.u16_storage_mut()?[y_start * pitch..(y_start + height) * pitch]
        .chunks_exact_mut(pitch)
        .map(|row| &mut row[x_start..x_start + width]);
    decompress_rows(
        rows,
        height,
        width,
        frame,
        mcu,
        recipes,
        restart_rows as usize,
        bytes,
    )
}

fn check_scan(
    size: Point,
    cpp: usize,
    frame: Point,
    mcu: Point,
    recipes: &[(&PrefixDecoder, u16)],
    restart_rows: i32,
) -> Result<usize> {
    if !frame.has_positive_area() {
        return Err(decoder_error("Frame has zero size"));
    }
    if !matches!((mcu.x, mcu.y), (1..=4, 1) | (2, 2)) {
        return Err(decoder_error(format!(
            "Unexpected MCU size: {{{}, {}}}",
            mcu.x, mcu.y
        )));
    }
    if recipes.len() != mcu.area() as usize {
        return Err(decoder_error("Must have exactly one recepie per component"));
    }
    if recipes
        .iter()
        .any(|(table, _)| !matches!(table.mode(), DecodeMode::Difference { .. }))
    {
        return Err(decoder_error(
            "Huffman table is not of a full decoding variety",
        ));
    }
    if restart_rows < 1 {
        return Err(decoder_error(
            "Number of rows per restart interval must be positives",
        ));
    }
    let frame_width = mcu
        .x
        .checked_mul(frame.x)
        .ok_or_else(|| decoder_error("LJpeg frame is too big"))?;
    let frame_height = mcu
        .y
        .checked_mul(frame.y)
        .ok_or_else(|| decoder_error("LJpeg frame is too big"))?;
    let width = size
        .x
        .checked_mul(cpp as i32)
        .ok_or_else(|| decoder_error("Img frame is too big"))?;
    if size.x < mcu.x || size.y < mcu.y {
        return Err(decoder_error(
            "Tile size is smaller than a single frame MCU",
        ));
    }
    if size.y % mcu.y != 0 {
        return Err(decoder_error(
            "Output row count is not a multiple of MCU row count",
        ));
    }
    if frame_width < width || frame_height < size.y {
        return Err(decoder_error(format!(
            "LJpeg frame ({frame_width}, {frame_height}) is smaller than expected ({width}, {})",
            size.y
        )));
    }
    Ok(width as usize)
}

fn decompress_rows<'a>(
    output: impl Iterator<Item = &'a mut [u16]>,
    height: usize,
    width: usize,
    frame: Point,
    mcu: Point,
    recipes: &[(&PrefixDecoder, u16)],
    restart_rows: usize,
    bytes: &[u8],
) -> Result<u32> {
    match (mcu.x, mcu.y) {
        (1, 1) => decompress_mcus::<1, 1>(
            output,
            height,
            width,
            frame,
            recipes.try_into().unwrap(),
            restart_rows,
            bytes,
        ),
        (2, 1) => decompress_mcus::<2, 2>(
            output,
            height,
            width,
            frame,
            recipes.try_into().unwrap(),
            restart_rows,
            bytes,
        ),
        (3, 1) => decompress_mcus::<3, 3>(
            output,
            height,
            width,
            frame,
            recipes.try_into().unwrap(),
            restart_rows,
            bytes,
        ),
        (4, 1) => decompress_mcus::<4, 4>(
            output,
            height,
            width,
            frame,
            recipes.try_into().unwrap(),
            restart_rows,
            bytes,
        ),
        (2, 2) => decompress_mcus::<2, 4>(
            output,
            height,
            width,
            frame,
            recipes.try_into().unwrap(),
            restart_rows,
            bytes,
        ),
        _ => unreachable!("validated MCU size"),
    }
}

fn decompress_mcus<'a, const WIDTH: usize, const COMPONENTS: usize>(
    mut output: impl Iterator<Item = &'a mut [u16]>,
    height: usize,
    width: usize,
    frame: Point,
    recipes: &[(&PrefixDecoder, u16); COMPONENTS],
    restart_rows: usize,
    bytes: &[u8],
) -> Result<u32> {
    let mut input = ByteStream::new(Buffer::new(bytes)?, Endianness::Little);
    let tile_rows = height / (COMPONENTS / WIDTH);
    let produced_mcus = width.div_ceil(WIDTH);
    let tables = recipes.map(|(table, _)| table.huffman_lut());
    let initial = recipes.map(|(_, predictor)| predictor);
    for (interval, first_row) in (0..tile_rows).step_by(restart_rows).enumerate() {
        if interval != 0 {
            let marker = JpegMarker::peek(input)?
                .ok_or_else(|| decoder_error("Jpeg marker not encountered"))?;
            let number = marker
                .restart_number()
                .ok_or_else(|| decoder_error("Not a restart marker!"))?;
            if number != (interval - 1) % 8 {
                return Err(decoder_error("Unexpected restart marker found"));
            }
            input.skip(2)?;
        }
        let mut pump = BitPump::new(input.remaining_bytes(), BitOrder::Jpeg)?;
        let mut first = initial;
        for _ in first_row..tile_rows.min(first_row + restart_rows) {
            let mut predictors = first;
            let (top, top_tail) = output
                .next()
                .expect("validated tile height")
                .as_chunks_mut::<WIDTH>();
            if WIDTH == COMPONENTS {
                let (head, rest) = top.split_first_mut().expect("validated tile width");
                decode_group(head, &tables, &mut predictors, &mut pump)?;
                first = predictors;
                for samples in rest {
                    decode_group(samples, &tables, &mut predictors, &mut pump)?;
                }
                if !top_tail.is_empty() {
                    decode_partial_group(top_tail, &tables, &mut predictors, &mut pump)?;
                }
            } else {
                let (bottom, bottom_tail) = output
                    .next()
                    .expect("validated tile height")
                    .as_chunks_mut::<WIDTH>();
                let (top_head, top_rest) = top.split_first_mut().expect("validated tile width");
                let (bottom_head, bottom_rest) =
                    bottom.split_first_mut().expect("validated tile width");
                decode_group(
                    top_head,
                    &tables[..WIDTH],
                    &mut predictors[..WIDTH],
                    &mut pump,
                )?;
                decode_group(
                    bottom_head,
                    &tables[WIDTH..],
                    &mut predictors[WIDTH..],
                    &mut pump,
                )?;
                first = predictors;
                for (top, bottom) in top_rest.iter_mut().zip(bottom_rest) {
                    decode_group(top, &tables[..WIDTH], &mut predictors[..WIDTH], &mut pump)?;
                    decode_group(
                        bottom,
                        &tables[WIDTH..],
                        &mut predictors[WIDTH..],
                        &mut pump,
                    )?;
                }
                if !top_tail.is_empty() {
                    decode_partial_group(
                        top_tail,
                        &tables[..WIDTH],
                        &mut predictors[..WIDTH],
                        &mut pump,
                    )?;
                    decode_partial_group(
                        bottom_tail,
                        &tables[WIDTH..],
                        &mut predictors[WIDTH..],
                        &mut pump,
                    )?;
                }
            }
            for _ in produced_mcus..frame.x as usize {
                for table in tables {
                    table.decode::<true>(&mut pump)?;
                }
            }
        }
        input.skip(pump.stream_position() as u32)?;
    }
    Ok(input.position())
}

#[inline(always)]
fn decode_group<const WIDTH: usize>(
    samples: &mut [u16; WIDTH],
    tables: &[HuffmanLut<'_>],
    predictors: &mut [u16],
    pump: &mut BitPump<'_>,
) -> Result<()> {
    for ((sample, predictor), table) in samples.iter_mut().zip(predictors).zip(tables) {
        pump.fill_huffman::<true>()?;
        *predictor = predictor.wrapping_add(table.decode_cached(pump)? as u16);
        *sample = *predictor;
    }
    Ok(())
}

#[inline(always)]
fn decode_partial_group(
    samples: &mut [u16],
    tables: &[HuffmanLut<'_>],
    predictors: &mut [u16],
    pump: &mut BitPump<'_>,
) -> Result<()> {
    for (index, (predictor, table)) in predictors.iter_mut().zip(tables).enumerate() {
        *predictor = predictor.wrapping_add(table.decode::<true>(pump)? as u16);
        if let Some(sample) = samples.get_mut(index) {
            *sample = *predictor;
        }
    }
    Ok(())
}

fn check_image(image: &RawImage) -> Result<()> {
    if image.data_type() != RawImageType::U16 {
        return Err(decoder_error("Unexpected data type (1)"));
    }
    if !(1..=3).contains(&image.cpp()) {
        return Err(decoder_error(format!(
            "Unexpected component count ({})",
            image.cpp()
        )));
    }
    if !image.dimensions.has_positive_area() {
        return Err(decoder_error("Image has zero size"));
    }
    Ok(())
}

fn check_tile(image: &RawImage, tile: Rectangle) -> Result<()> {
    let (p, d, img) = (tile.position, tile.dimensions, image.dimensions);
    if p.x < 0 || p.x >= img.x {
        return Err(decoder_error("X offset outside of image"));
    }
    if p.y < 0 || p.y >= img.y {
        return Err(decoder_error("Y offset outside of image"));
    }
    if d.x < 0 || d.x > img.x {
        return Err(decoder_error("Tile wider than image"));
    }
    if d.y < 0 || d.y > img.y {
        return Err(decoder_error("Tile taller than image"));
    }
    if d.x > img.x - p.x {
        return Err(decoder_error("Tile overflows image horizontally"));
    }
    if d.y > img.y - p.y {
        return Err(decoder_error("Tile overflows image vertically"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lossless_jpeg_predictor_one_with_row_restart() {
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xc4, 0, 21, 0, 2];
        jpeg.extend([0; 15]);
        jpeg.extend([0, 1]);
        jpeg.extend([0xff, 0xc3, 0, 11, 12, 0, 2, 0, 4, 1, 1, 0x11, 0]);
        jpeg.extend([0xff, 0xdd, 0, 4, 0, 4]);
        jpeg.extend([0xff, 0xda, 0, 8, 1, 1, 0, 1, 0, 0]);
        // Two 4-sample rows. Huffman 0 is diff 0, 1 is a one-bit diff.
        jpeg.extend([0b01110000, 0xff, 0xd0, 0b11010000, 0xff, 0xd9]);
        jpeg.extend([0; 5]);
        let stream = ByteStream::new(Buffer::new(&jpeg).unwrap(), Endianness::Little);
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(4, 2);
        image.create_data().unwrap();
        let tile = Rectangle::new(Point::default(), image.dimensions);
        decode(stream, &mut image, tile, tile.dimensions, false).unwrap();
        assert_eq!(image.u16_row(0, false).unwrap(), [2048, 2049, 2048, 2048]);
        assert_eq!(image.u16_row(1, false).unwrap(), [2049, 2049, 2048, 2048]);
    }
}
