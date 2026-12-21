// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's TIFF dispatch, Nikon maker notes and RAW loaders.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

pub use super::Sensor;

mod compressed;
mod packed14;
mod process;
mod sraw;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    Packed,
    Unpacked,
    Compressed,
    SmallRaw,
    PaddedPacked,
    StripedPacked,
    Packed14,
    HighEfficiency,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Packed => "packed_load_raw()",
            Self::Unpacked => "unpacked_load_raw()",
            Self::Compressed => "nikon_load_raw()",
            Self::SmallRaw => "nikon_load_sraw()",
            Self::PaddedPacked => "nikon_load_padded_packed_raw()",
            Self::StripedPacked => "nikon_load_striped_packed_raw()",
            Self::Packed14 => "nikon_14bit_load_raw()",
            Self::HighEfficiency => "nikon_he_load_raw()",
        }
    }
}

/// Default-shot Nikon TIFF sensor decoding.
pub struct Nikon<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    data: &'a [u8],
    order: Order,
    offset: usize,
    packing: Packing,
    word_shift: u8,
    compressed: Option<compressed::Parameters>,
    decoded_rows: usize,
    strips: Option<(usize, TiffTag<'a>)>,
    packed14_channels: usize,
    model: &'a [u8],
    precision: usize,
    cfa: Option<TiffTag<'a>>,
}

#[derive(Clone, Copy)]
enum Packing {
    Msb,
    MsbInterlaced,
    MsbWithControl,
    LittleWords,
    LittleWordsWithControl,
}

fn tag<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|entry| entry.id == id).copied()
}

fn number(tags: &[TiffTag<'_>], id: u16) -> Option<usize> {
    tag(tags, id)?.unsigned(0)
}

fn nikon_curve<'a>(
    data: &'a [u8],
    order: Order,
    tags: &[TiffTag<'a>],
) -> Result<Option<&'a [u8]>, Error> {
    let Some(exif) = number(tags, 34665) else {
        return Ok(None);
    };
    for entry in TiffDirectory::at(data, order, exif)?.0.tags() {
        if let Some((base, notes)) = nikon_note_directory(data, order, entry?)? {
            let mut curve = None;
            for entry in notes.tags() {
                let entry = entry?;
                if matches!(entry.id, 0x8c | 0x96) {
                    // LibRaw follows offsets into the stream, even beyond the declared maker note.
                    curve = entry.offset.and_then(|offset| base.get(offset..));
                }
            }
            if curve.is_some() {
                return Ok(curve);
            }
        }
    }
    Ok(None)
}

fn nikon_note_directory<'a>(
    data: &'a [u8],
    order: Order,
    note: TiffTag<'a>,
) -> Result<Option<(&'a [u8], TiffDirectory<'a>)>, Error> {
    if note.id != 37500 {
        return Ok(None);
    }
    let first = note.offset.ok_or(InvalidRawImage)?;
    if note.bytes.starts_with(b"Nikon\0") {
        if note.bytes.get(6) != Some(&2) {
            return Ok(None);
        }
        let payload = data.get(first + 10..).ok_or(InvalidRawImage)?;
        let (note_order, directory) = TiffDirectory::header(payload)?;
        Ok(Some((
            payload,
            TiffDirectory::at(payload, note_order, directory)?.0,
        )))
    } else {
        Ok(Some((data, TiffDirectory::at(data, order, first)?.0)))
    }
}

impl<'a> Nikon<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, first) = TiffDirectory::header(data)?;
        let directories = image_directories(data, order, first)?;
        let mut root = None;
        let mut raw = None;
        let mut best = 0;
        let mut best_precision = 0;
        for directory in &directories {
            let tags = directory.tags().collect::<Result<Vec<_>, _>>()?;
            if root.is_none() {
                let make = tag(&tags, 271).ok_or(UnsupportedFormat)?.bytes;
                if !make
                    .get(..5)
                    .is_some_and(|make| make.eq_ignore_ascii_case(b"Nikon"))
                    || tag(&tags, 50706).is_some()
                {
                    return Err(UnsupportedFormat);
                }
                root = Some(tags.clone());
            }
            let width = number(&tags, 256).unwrap_or(0);
            let height = number(&tags, 257).unwrap_or(0);
            let precision = number(&tags, 258).unwrap_or(0);
            let compression = number(&tags, 259).unwrap_or(0);
            let samples =
                number(&tags, 277).or_else(|| tag(&tags, 258).map(|entry| entry.count & 7));
            if !(1..=65535).contains(&width)
                || !(1..=65535).contains(&height)
                || precision > 32
                || samples.unwrap_or(0) > 12
                || (compression == 6 && samples == Some(3))
            {
                continue;
            }
            // apply_tiff uses unsigned 32-bit pixel/bit counts for ranking.
            let area = (width * height) as u32;
            let rank = if best_precision == 0 {
                area
            } else {
                area.wrapping_mul(precision as u32)
            };
            if rank > best {
                best_precision = precision;
                best = area.wrapping_mul(precision.max(1) as u32);
                raw = Some((width, height, precision, compression, tags));
            }
        }
        let root = root.ok_or(UnsupportedFormat)?;
        let (mut width, height, precision, compression, tags) = raw.ok_or(UnsupportedFormat)?;
        if !matches!(precision, 12 | 14 | 16) {
            return Err(UnsupportedFormat);
        }
        let model = tag(&root, 272).map_or(&[][..], |entry| entry.bytes);
        let model = model.split(|&byte| byte == 0).next().unwrap_or_default();
        let normalized = model
            .strip_prefix(b"NIKON ")
            .unwrap_or(model)
            .trim_ascii_end();
        let offsets = tag(&tags, 273).ok_or(InvalidRawImage)?;
        let offset = offsets.unsigned(0).ok_or(InvalidRawImage)?;
        let counts = tag(&tags, 279).ok_or(InvalidRawImage)?;
        let bytes = counts.unsigned(0).ok_or(InvalidRawImage)?;
        let rows = number(&tags, 278).unwrap_or(0);
        let strips = (offsets.kind == 4
            && counts.kind == 4
            && offsets.count == counts.count
            && (2..16384).contains(&offsets.count)
            && rows != 0)
            .then_some((rows, offsets));
        let striped_packed = strips.is_some_and(|(rows, _)| {
            (0..counts.count - 1).all(|index| {
                counts
                    .unsigned(index)
                    .is_some_and(|count| count as u64 * 2 == rows as u64 * width as u64 * 3)
            })
        });
        let area = width * height;
        let mut packing = Packing::Msb;
        let mut word_order = order;
        let mut word_shift = 0;
        let mut decoded_rows = height;
        let mut compressed = None;
        let packed14_channels = if normalized.starts_with(b"Z") || normalized == b"D6" {
            [3, 1]
                .into_iter()
                .find(|&channels| packed14::stride(width, channels) * height == bytes)
                .unwrap_or(0)
        } else {
            0
        };
        if number(&tags, 262) != Some(32803) && packed14_channels != 3 {
            return Err(UnsupportedFormat);
        }
        let decoder = match compression {
            0 | 1 | 34713 if packed14_channels != 0 => Decoder::Packed14,
            0 | 1 if normalized == b"COOLPIX A1000" && area * 2 == bytes => Decoder::Unpacked,
            0 | 1 | 34713 if normalized == b"E5700" && precision == 12 && area * 3 == bytes * 2 => {
                packing = Packing::MsbInterlaced;
                Decoder::Packed
            }
            0 | 1 if bytes * 5 == area * 8 => {
                packing = Packing::LittleWordsWithControl;
                Decoder::Packed
            }
            0 | 1 if precision == 12 => Decoder::Packed,
            0 | 1 => Decoder::Unpacked,
            34713 if width.div_ceil(10) * 16 * height == bytes => {
                packing = Packing::MsbWithControl;
                if normalized == b"D100" {
                    width += 6;
                }
                Decoder::Packed
            }
            34713 if area * 3 == bytes * 2 && precision == 12 => {
                if model.starts_with(b"N") {
                    packing = Packing::LittleWords;
                }
                Decoder::Packed
            }
            34713 if area * 3 == bytes => Decoder::SmallRaw,
            34713 if area * 2 == bytes => {
                word_order = Order::Big;
                if width != 4032
                    || !matches!(
                        normalized,
                        b"COOLPIX P7700" | b"COOLPIX P7800" | b"COOLPIX P340"
                    )
                {
                    word_shift = 4;
                }
                Decoder::Unpacked
            }
            34713 if precision == 12 && striped_packed => Decoder::StripedPacked,
            34713
                if precision == 12
                    && strips.is_none()
                    && (width * 3 / 2).next_multiple_of(16) * height == bytes =>
            {
                Decoder::PaddedPacked
            }
            34713
                if strips.is_none()
                    && offset != 0
                    && matches!(normalized, b"Z 9" | b"Z 8" | b"Z f" | b"Z6_3")
                    && data
                        .get(offset..)
                        .is_some_and(|payload| payload.starts_with(&[0xff, 0x10, 0xff, 0x50])) =>
            {
                Decoder::HighEfficiency
            }
            34713 if matches!(precision, 12 | 14) => {
                let curve = nikon_curve(data, order, &root)?.ok_or(UnsupportedFormat)?;
                compressed = Some(compressed::Parameters::read(curve, order, precision)?);
                if normalized.starts_with(b"1 ") {
                    decoded_rows = height.checked_sub(2).ok_or(InvalidRawImage)?;
                }
                Decoder::Compressed
            }
            _ => return Err(UnsupportedFormat),
        };
        let pixel_bytes = if decoder == Decoder::SmallRaw || packed14_channels == 3 {
            8
        } else {
            2
        };
        if !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || width * (height + 8) * pixel_bytes > 2048 * 1024 * 1024
        {
            return Err(InvalidRawImage);
        }
        Ok(Self {
            width,
            height,
            decoder,
            data,
            order: word_order,
            offset,
            packing,
            word_shift,
            compressed,
            decoded_rows,
            strips,
            packed14_channels,
            model: normalized,
            precision,
            cfa: tag(&tags, 33422),
        })
    }

    pub fn unpack(&self) -> Result<Sensor, Error> {
        self.unpack_with_workers(1)
    }

    pub fn unpack_with_workers(&self, workers: usize) -> Result<Sensor, Error> {
        let data = self.data.get(self.offset..).ok_or(InvalidRawImage)?;
        let count = self.width * self.height;
        let pixels = match self.decoder {
            Decoder::HighEfficiency => return Err(UnsupportedFormat),
            Decoder::Packed => packed(data, self.width, self.height, self.packing)?,
            Decoder::PaddedPacked => padded_packed(data, self.width, self.height)?,
            Decoder::StripedPacked => {
                let (rows, offsets) = self.strips.ok_or(InvalidRawImage)?;
                striped_packed(self.data, self.width, self.height, rows, offsets)?
            }
            Decoder::Packed14 => {
                return packed14::decode(data, self.width, self.height, self.packed14_channels)
            }
            Decoder::Unpacked => data
                .get(..count * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|word| self.order.u16(word) >> self.word_shift)
                .collect(),
            Decoder::Compressed => self.compressed.as_ref().ok_or(InvalidRawImage)?.decode(
                data,
                self.width,
                self.height,
                self.decoded_rows,
            )?,
            Decoder::SmallRaw => {
                return sraw::decode(data, self.width, self.height, workers).map(Sensor::Color4)
            }
        };
        Ok(Sensor::Mosaic(pixels))
    }
}

fn padded_packed(data: &[u8], width: usize, height: usize) -> Result<Vec<u16>, Error> {
    let stride = (width * 3 / 2).next_multiple_of(16);
    if !(2000..=64000).contains(&stride) {
        return Err(InvalidRawImage);
    }
    let data = data.get(..stride * height).ok_or(InvalidRawImage)?;
    let mut pixels = vec![0; width * height];
    for (row, output) in data
        .chunks_exact(stride)
        .zip(pixels.chunks_exact_mut(width))
    {
        for (&[a, b, c], pair) in row
            .as_chunks::<3>()
            .0
            .iter()
            .zip(output.as_chunks_mut::<2>().0)
        {
            pair[0] = u16::from(b & 15) << 8 | u16::from(a);
            pair[1] = u16::from(c) << 4 | u16::from(b >> 4);
        }
    }
    Ok(pixels)
}

fn striped_packed(
    data: &[u8],
    width: usize,
    height: usize,
    rows: usize,
    offsets: TiffTag<'_>,
) -> Result<Vec<u16>, Error> {
    let mut pixels = vec![0; width * height];
    let mut buffer = 0u64;
    let mut remaining = 0i32;
    let mut input = &[][..];
    for (row, output) in pixels.chunks_exact_mut(width).enumerate() {
        if row.is_multiple_of(rows) {
            let strip = row / rows;
            if strip == offsets.count {
                break;
            }
            let offset = offsets.unsigned(strip).ok_or(InvalidRawImage)?;
            input = data.get(offset..).ok_or(InvalidRawImage)?;
        }
        for pixel in output {
            remaining -= 12;
            if remaining < 0 {
                let (word, tail) = input.split_first_chunk::<4>().ok_or(InvalidRawImage)?;
                input = tail;
                buffer = (buffer << 32) | u64::from(u32::from_le_bytes(*word));
                remaining += 32;
            }
            *pixel = ((buffer >> remaining) & 0xfff) as u16;
        }
        remaining += (width * 12 % 8) as i32;
    }
    Ok(pixels)
}

fn packed(data: &[u8], width: usize, height: usize, packing: Packing) -> Result<Vec<u16>, Error> {
    if !width.is_multiple_of(2) {
        return Err(UnsupportedFormat);
    }
    if matches!(packing, Packing::Msb | Packing::MsbInterlaced) {
        let pixels = super::packed_msb12(data, width * height)?;
        if matches!(packing, Packing::Msb) {
            return Ok(pixels);
        }
        let mut raster = vec![0; pixels.len()];
        let half = height.div_ceil(2);
        for (index, line) in pixels.chunks_exact(width).enumerate() {
            let row = index % half * 2 + index / half;
            raster[row * width..(row + 1) * width].copy_from_slice(line);
        }
        return Ok(raster);
    }
    let controls = matches!(
        packing,
        Packing::MsbWithControl | Packing::LittleWordsWithControl
    );
    let little_words = matches!(
        packing,
        Packing::LittleWords | Packing::LittleWordsWithControl
    );
    let row_size = width * 3 / 2 + if controls { width / 10 } else { 0 };
    let data = data.get(..row_size * height).ok_or(InvalidRawImage)?;
    let mut output = Vec::with_capacity(width * height);
    for row in data.chunks_exact(row_size) {
        let groups = if controls { 16 } else { row_size };
        for group in row.chunks(groups) {
            for &[a, b, c] in group.as_chunks::<3>().0 {
                // Flags 80 and 81 reverse both the three-byte word and
                // the output order of the two samples.
                let pair = if little_words {
                    [
                        u16::from(b & 15) << 8 | u16::from(a),
                        u16::from(c) << 4 | u16::from(b >> 4),
                    ]
                } else {
                    [
                        u16::from(a) << 4 | u16::from(b >> 4),
                        u16::from(b & 15) << 8 | u16::from(c),
                    ]
                };
                output.extend(pair);
            }
        }
    }
    Ok(output)
}
