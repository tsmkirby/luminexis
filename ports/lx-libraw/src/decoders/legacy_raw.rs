// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/{tiff,identify,mediumformat,misc_parsers}.cpp
// and src/decoders/{generic,load_mfbacks}.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

mod kodak;
mod medium_format;
mod process;
pub use kodak::KodakColor;
pub use medium_format::{Imacon, SinarFourShot};
pub use process::LegacyProcessing;

use super::dng::lossless_jpeg::Image;
use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

enum Loader<'a> {
    Words(&'a [u8], Order),
    Packed(&'a [u8], bool),
    KodakDc120(&'a [u8]),
    KodakJpeg(&'a [u8]),
    KodakRadc(&'a [u8], bool),
    Kodak262(&'a [u8], usize, Option<TiffTag<'a>>),
    Kodak65000(&'a [u8], Order, Option<TiffTag<'a>>),
    LeafJpeg(Image<'a>, bool),
    LeafTiles(&'a [u8], Order, TiffTag<'a>, usize),
    Hasselblad(Image<'a>),
}

/// Single-plane TIFF sensor data from Leaf, Hasselblad, Kodak, Epson or Sinar.
pub struct LegacyRaw<'a> {
    pub width: usize,
    pub height: usize,
    loader: Loader<'a>,
    source: &'a [u8],
}

impl<'a> LegacyRaw<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        if data.starts_with(b"PWAD") {
            return Self::open_sinar_ia(data);
        }
        let (order, root) = TiffDirectory::header(data)?;
        let directories = image_directories(data, order, root)?;
        let root_tags = tags(directories.first().ok_or(UnsupportedFormat)?)?;
        let make = field(&root_tags, 271).map_or(&[][..], |tag| tag.bytes);
        let model = field(&root_tags, 272).map_or(&[][..], |tag| tag.bytes);
        let maker = if make.starts_with(b"Hasselblad") {
            Maker::Hasselblad
        } else if make.starts_with(b"SEIKO EPSON") || make.starts_with(b"EPSON") {
            Maker::Epson
        } else if make.starts_with(b"Sinar") {
            Maker::Sinar
        } else if make.starts_with(b"Kodak") || make.starts_with(b"EASTMAN KODAK") {
            Maker::Kodak
        } else if make.starts_with(b"Leaf") || field(&root_tags, 0x8606).is_some() {
            Maker::Leaf
        } else {
            return Err(UnsupportedFormat);
        };

        let mut kodak_curve = None;
        if matches!(maker, Maker::Kodak) {
            let offset = match model.split(|&byte| byte == 0).next() {
                Some(b"DC40") => Some(1152),
                Some(b"DC50") => Some(19712),
                _ => None,
            };
            if let Some(offset) = offset {
                let cbpp = field(&root_tags, 0x9102).and_then(|tag| tag.unsigned(0));
                return Ok(Self {
                    width: 768,
                    height: 512,
                    source: data,
                    loader: Loader::KodakRadc(
                        data.get(offset..).ok_or(InvalidRawImage)?,
                        cbpp == Some(243),
                    ),
                });
            }
            if let Some(private) = field(&root_tags, 0xfe00).or_else(|| field(&root_tags, 0x8290)) {
                let (camera, _) = TiffDirectory::at(
                    data,
                    order,
                    private.long(0).ok_or(InvalidRawImage)? as usize,
                )?;
                let camera = tags(&camera)?;
                kodak_curve = field(&camera, 0x090d);
                if let (Some(width), Some(height)) = (
                    field(&camera, 0xfa13).and_then(|tag| tag.unsigned(0)),
                    field(&camera, 0xfa14).and_then(|tag| tag.unsigned(0)),
                ) {
                    for directory in &directories {
                        let fields = tags(directory)?;
                        if let Some(stream) = field(&fields, 0xfd04) {
                            return open_kdc(data, order, model, width, height, stream);
                        }
                    }
                }
            }
        }

        for directory in directories {
            let tags = tags(&directory)?;
            let value = |ids: &[u16]| -> Option<usize> {
                tags.iter()
                    .rev()
                    .filter(|tag| ids.contains(&tag.id))
                    .find_map(|tag| tag.unsigned(0))
            };
            let span = |at| data.get(at..).ok_or(InvalidRawImage);
            let (Some(width), Some(height)) = (value(&[2, 256]), value(&[3, 257])) else {
                continue;
            };
            if !(1..=65535).contains(&width)
                || !(1..=65535).contains(&height)
                || value(&[254]).unwrap_or(0) != 0
                || value(&[277]).unwrap_or(1) != 1
            {
                continue;
            }
            let precision = value(&[258]);
            let compression = value(&[259]);
            let offset = value(&[273, 324]);
            if matches!(maker, Maker::Kodak)
                && model.split(|&byte| byte == 0).next() == Some(b"DC120")
            {
                let stream = offset.ok_or(InvalidRawImage)?;
                let payload = span(stream)?;
                let loader = if compression == Some(7) {
                    let length = value(&[279]).ok_or(InvalidRawImage)?;
                    Loader::KodakJpeg(payload.get(..length).ok_or(InvalidRawImage)?)
                } else {
                    Loader::KodakDc120(payload)
                };
                return Ok(Self {
                    width: 848,
                    height: 976,
                    source: data,
                    loader,
                });
            }
            let (width, loader) = match (maker, compression, precision, offset) {
                (Maker::Hasselblad, Some(6 | 7 | 99), Some(16), Some(at)) => {
                    (width, Loader::Hasselblad(Image::open(span(at)?, 0)?))
                }
                (Maker::Hasselblad | Maker::Sinar, Some(1), Some(16), Some(at)) => {
                    (width, Loader::Words(span(at)?, order))
                }
                (Maker::Leaf, Some(comp), Some(16), Some(at)) => {
                    let packet = field(&tags, 0x8606).or_else(|| field(&root_tags, 0x8606));
                    let mut meta = LeafPackets::default();
                    if let Some(packet) = packet {
                        meta.read(packet.bytes, order, 0)?;
                    }
                    if meta.planes > 1 {
                        return Err(UnsupportedFormat);
                    }
                    if let Some(lines) = value(&[323]).filter(|&lines| lines != 0 && lines < height)
                    {
                        let tiles = field(&tags, 324).ok_or(InvalidRawImage)?;
                        let tile_width = value(&[322])
                            .filter(|&n| (1..=65535).contains(&n))
                            .ok_or(InvalidRawImage)?;
                        (tile_width, Loader::LeafTiles(data, order, tiles, lines))
                    } else if matches!(comp, 6 | 7 | 99) {
                        (
                            width,
                            Loader::LeafJpeg(Image::open(span(at)?, 0)?, meta.rows & 1 != 0),
                        )
                    } else if comp == 1 {
                        (width, Loader::Words(span(at)?, order))
                    } else {
                        continue;
                    }
                }
                (Maker::Epson, Some(1 | 32769), Some(12), Some(at)) => {
                    let controls = value(&[279]) == Some(width * height * 8 / 5);
                    (width, Loader::Packed(span(at)?, controls))
                }
                (Maker::Kodak, Some(262), _, Some(at)) => {
                    let curve = kodak_curve
                        .or_else(|| field(&tags, 50712))
                        .or_else(|| field(&root_tags, 50712));
                    (width, Loader::Kodak262(data, at, curve))
                }
                (Maker::Kodak, Some(65000), Some(12), Some(at))
                    if !matches!(value(&[262]), Some(2 | 6)) =>
                {
                    let curve = kodak_curve
                        .or_else(|| field(&tags, 50712))
                        .or_else(|| field(&root_tags, 50712));
                    (width, Loader::Kodak65000(span(at)?, order, curve))
                }
                _ => continue,
            };
            return Ok(Self {
                width,
                height,
                loader,
                source: data,
            });
        }
        Err(UnsupportedFormat)
    }

    fn open_sinar_ia(data: &'a [u8]) -> Result<Self, Error> {
        let order = Order::Little;
        let head = data.get(..12).ok_or(InvalidRawImage)?;
        let count = order.u32(&head[4..]) as usize;
        if !(1..=8192).contains(&count) {
            return Err(InvalidRawImage);
        }
        let table = order.u32(&head[8..]) as usize;
        let entries = data
            .get(table..)
            .and_then(|tail| tail.get(..16 * count))
            .ok_or(InvalidRawImage)?;
        let mut meta = None;
        let mut raw = None;
        for record in entries.as_chunks::<16>().0 {
            let at = order.u32(record) as usize;
            match &record[8..12] {
                b"META" => meta = data.get(at..),
                b"RAW0" => raw = data.get(at..),
                _ => {}
            }
        }
        let shape = meta
            .and_then(|meta| meta.get(84..88))
            .ok_or(InvalidRawImage)?;
        let width = usize::from(order.u16(shape));
        let height = usize::from(order.u16(&shape[2..]));
        if width == 0 || height == 0 {
            return Err(InvalidRawImage);
        }
        let loader = Loader::Words(raw.ok_or(InvalidRawImage)?, order);
        Ok(Self {
            width,
            height,
            loader,
            source: data,
        })
    }

    pub fn decoder_name(&self) -> &'static str {
        match self.loader {
            Loader::Words(..) => "unpacked_load_raw()",
            Loader::Packed(..) => "packed_load_raw()",
            Loader::KodakDc120(..) => "kodak_dc120_load_raw()",
            Loader::KodakJpeg(..) => "kodak_jpeg_load_raw()",
            Loader::KodakRadc(..) => "kodak_radc_load_raw()",
            Loader::Kodak262(..) => "kodak_262_load_raw()",
            Loader::Kodak65000(..) => "kodak_65000_load_raw()",
            Loader::LeafJpeg(..) => "lossless_jpeg_load_raw()",
            Loader::LeafTiles(..) => "leaf_hdr_load_raw()",
            Loader::Hasselblad(..) => "hasselblad_load_raw()",
        }
    }

    pub fn unpack(self) -> Result<Vec<u16>, Error> {
        let Self {
            width,
            height,
            loader,
            ..
        } = self;
        match loader {
            Loader::Words(data, order) => words(data, order, width * height),
            Loader::Packed(data, true) => packed_control(data, width, height),
            Loader::Packed(data, false) => super::packed_msb12(data, width * height),
            Loader::KodakDc120(data) => kodak::decode_dc120(data, width, height),
            Loader::KodakJpeg(data) => kodak::decode_dc120_jpeg(data, width, height),
            Loader::KodakRadc(data, six_bits) => super::radc::unpack(data, width, height, six_bits),
            Loader::Kodak262(data, offset, curve) => {
                kodak::decode_262(data, offset, width, height, curve)
            }
            Loader::Kodak65000(data, order, curve) => {
                kodak::decode(data, order, width, height, curve)
            }
            Loader::LeafJpeg(mut jpeg, interlaced) => {
                let mut pixels = vec![0; width * height];
                if jpeg.row_len() != width || jpeg.dimensions().1 != height {
                    return Err(InvalidRawImage);
                }
                for row in 0..height {
                    let target = if interlaced && row % 2 == 1 {
                        height - 1 - row / 2
                    } else if interlaced {
                        row / 2
                    } else {
                        row
                    };
                    let data = jpeg.next_row()?.ok_or(InvalidRawImage)?;
                    pixels[target * width..(target + 1) * width].copy_from_slice(data);
                }
                Ok(pixels)
            }
            Loader::LeafTiles(data, order, offsets, lines) => {
                let mut output = Vec::with_capacity(width * height);
                for (tile, row) in (0..height).step_by(lines).enumerate() {
                    let offset = offsets.long(tile).ok_or(InvalidRawImage)? as usize;
                    let data = data.get(offset..).ok_or(InvalidRawImage)?;
                    let count = width * lines.min(height - row);
                    let data = data.get(..count * 2).ok_or(InvalidRawImage)?;
                    output.extend(data.as_chunks::<2>().0.iter().map(|word| order.u16(word)));
                }
                Ok(output)
            }
            Loader::Hasselblad(jpeg) => unpack_hasselblad(jpeg, width, height),
        }
    }
}

#[derive(Clone, Copy)]
enum Maker {
    Hasselblad,
    Epson,
    Leaf,
    Kodak,
    Sinar,
}

fn tags<'a>(directory: &TiffDirectory<'a>) -> Result<Vec<TiffTag<'a>>, Error> {
    directory.tags().collect()
}

fn field<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|tag| tag.id == id).copied()
}

fn words(data: &[u8], order: Order, count: usize) -> Result<Vec<u16>, Error> {
    let data = data.get(..count * 2).ok_or(InvalidRawImage)?;
    Ok(data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|word| order.u16(word))
        .collect())
}

fn packed_control(data: &[u8], width: usize, height: usize) -> Result<Vec<u16>, Error> {
    if !width.is_multiple_of(10) {
        return Err(InvalidRawImage);
    }
    let data = data.get(..width * height * 8 / 5).ok_or(InvalidRawImage)?;
    let mut pixels = Vec::with_capacity(width * height);
    for block in data.as_chunks::<16>().0 {
        for &[hi, mid, lo] in block[..15].as_chunks::<3>().0 {
            pixels.push((u16::from(hi) << 4) | u16::from(mid >> 4));
            pixels.push((u16::from(mid & 15) << 8) | u16::from(lo));
        }
    }
    Ok(pixels)
}

fn open_kdc<'a>(
    data: &'a [u8],
    order: Order,
    model: &[u8],
    width: usize,
    height: usize,
    stream: TiffTag<'_>,
) -> Result<LegacyRaw<'a>, Error> {
    if stream.count < 13
        || stream.bytes.len() < 52
        || !(1..=65535).contains(&width)
        || !(1..=65534).contains(&height)
        || !width.is_multiple_of(2)
    {
        return Err(InvalidRawImage);
    }
    let mut at = order.u32(&stream.bytes[16..]) as usize + order.u32(&stream.bytes[48..]) as usize;
    if model
        .windows(9)
        .any(|s| s.eq_ignore_ascii_case(b"EasyShare"))
    {
        at = if at < 0x15000 { 0x15000 } else { 0x17000 };
    }
    let payload = data.get(at..).ok_or(InvalidRawImage)?;
    Ok(LegacyRaw {
        width,
        height: height.next_multiple_of(2),
        loader: Loader::Packed(payload, false),
        source: data,
    })
}

#[derive(Default)]
struct LeafPackets {
    planes: u32,
    rows: u32,
    back_type: Option<u32>,
}

impl LeafPackets {
    fn read(&mut self, mut data: &[u8], order: Order, depth: usize) -> Result<(), Error> {
        if depth > 64 {
            return Err(InvalidRawImage);
        }
        while data.starts_with(b"PKTS") {
            let (header, tail) = data.split_first_chunk::<52>().ok_or(InvalidRawImage)?;
            let size = order.u32(&header[48..]) as usize;
            let (packet, rest) = tail.split_at_checked(size).ok_or(InvalidRawImage)?;
            let name = header[8..48].split(|&byte| byte == 0).next();
            match name {
                Some(b"CaptProf_number_of_planes") => {
                    let bytes = packet.split(|&byte| byte == 0).next().unwrap_or_default();
                    self.planes = std::str::from_utf8(bytes)
                        .ok()
                        .and_then(|planes| planes.trim().parse().ok())
                        .ok_or(InvalidRawImage)?;
                }
                Some(b"Rows_data") => {
                    self.rows = order.u32(packet.first_chunk::<4>().ok_or(InvalidRawImage)?)
                }
                Some(b"ShootObj_back_type") => {
                    let value = packet.split(|&byte| byte == 0).next().unwrap_or_default();
                    self.back_type = std::str::from_utf8(value)
                        .ok()
                        .and_then(|value| value.trim().parse().ok());
                }
                _ => {}
            }
            self.read(packet, order, depth + 1)?;
            data = rest;
        }
        Ok(())
    }
}

fn unpack_hasselblad(jpeg: Image<'_>, width: usize, height: usize) -> Result<Vec<u16>, Error> {
    if jpeg.components() != 1 || !width.is_multiple_of(2) {
        return Err(UnsupportedFormat);
    }
    let (mut bits, table, predictor) = jpeg.into_word_scan();
    let mut pixels = Vec::with_capacity(width * height);
    let mut history = [vec![0i32; width], vec![0i32; width]];
    for row in 0..height {
        let above = &mut history[row % 2];
        let mut left = [0x8000i32; 2];
        let mut diagonal = [0; 2];
        for col in (0..width).step_by(2) {
            let lengths = [table.symbol(&mut bits)?, table.symbol(&mut bits)?];
            for (c, length) in lengths.into_iter().enumerate() {
                if length > 16 {
                    return Err(InvalidRawImage);
                }
                let x = col + c;
                let mut diff = bits.read(u32::from(length))? as i32;
                if length != 0 && diff < (1 << (length - 1)) {
                    diff -= (1 << length) - 1;
                }
                if diff == 65535 {
                    diff = -32768;
                }
                let old = above[x];
                if col != 0 && row > 1 && predictor == 11 {
                    left[c] += old / 2 - diagonal[c] / 2;
                }
                left[c] += diff;
                diagonal[c] = old;
                above[x] = left[c];
                pixels.push(left[c] as u16);
            }
        }
    }
    Ok(pixels)
}
