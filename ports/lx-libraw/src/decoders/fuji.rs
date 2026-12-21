// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's RAF identification, TIFF dispatch and Fuji loaders.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::metadata::TiffMetadata;
use crate::processing::BayerCfa;
use crate::tiff::{Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

mod compressed;
mod process;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    Unpacked,
    Packed12,
    Packed14,
    Compressed,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Unpacked => "unpacked_load_raw()",
            Self::Packed12 => "packed_load_raw()",
            Self::Packed14 => "fuji_14bit_load_raw()",
            Self::Compressed => "fuji_compressed_load_raw()",
        }
    }
}

/// Default-shot Fujifilm RAF sensor decoding.
pub struct Raf<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    payload: &'a [u8],
    order: Order,
    packing: usize,
    compressed: Option<compressed::Frame<'a>>,
    model: &'a [u8],
    raf_sizes: Option<&'a [u8]>,
    black_pattern: Option<TiffTag<'a>>,
    bayer: Option<BayerCfa>,
    xtrans: Option<[u8; 36]>,
    rotated_layout: Option<bool>,
    active_size: Option<(usize, usize)>,
    inset_origin: Option<(usize, usize)>,
    inset_size: Option<(usize, usize)>,
    raf_black: [u16; 4],
}

fn big_long(data: &[u8], offset: usize) -> Result<usize, Error> {
    let bytes = data
        .get(offset..)
        .and_then(<[u8]>::first_chunk::<4>)
        .ok_or(InvalidRawImage)?;
    Ok(u32::from_be_bytes(*bytes) as usize)
}

impl<'a> Raf<'a> {
    /// Read the standard TIFF and EXIF fields embedded in the RAF preview.
    pub fn standard_tiff_metadata(data: &[u8]) -> Result<TiffMetadata, Error> {
        if !data.starts_with(b"FUJIFILM") {
            return Err(UnsupportedFormat);
        }
        let thumbnail = big_long(data, 84)?;
        let tiff = data.get(thumbnail + 12..).ok_or(InvalidRawImage)?;
        TiffMetadata::read(tiff)
    }

    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        if !data.starts_with(b"FUJIFILM") {
            return Err(UnsupportedFormat);
        }
        let thumb = big_long(data, 84)?;
        let meta = big_long(data, 92)?;
        let raw = big_long(data, 100)?;
        let mut size = big_long(data, 104)?;
        let (mut width, mut height) = (0, 0);
        let mut layout = false;
        let mut xtrans = None;
        let mut raf_sizes = None;
        let mut rotated_layout = None;
        let mut active_size = None;
        let mut inset_origin = None;
        let mut inset_size = None;
        let mut raf_black = [0; 4];
        let model = data
            .get(28..60)
            .ok_or(InvalidRawImage)?
            .split(|&byte| byte == 0)
            .next()
            .unwrap_or_default()
            .trim_ascii_end();
        let count = big_long(data, meta)?;
        if count > 255 {
            return Err(InvalidRawImage);
        }
        let mut metadata = &data[meta + 4..];
        for _ in 0..count {
            let (header, tail) = metadata.split_first_chunk::<4>().ok_or(InvalidRawImage)?;
            let tag = Order::Big.u16(header);
            let length = usize::from(Order::Big.u16(&header[2..]));
            let (value, rest) = tail.split_at_checked(length).ok_or(InvalidRawImage)?;
            metadata = rest;
            match tag {
                0x0100 if length >= 4 => {
                    height = usize::from(Order::Big.u16(value));
                    width = usize::from(Order::Big.u16(&value[2..]));
                }
                0x0110 | 0x0111 if length >= 4 && width != 0 => {
                    let pair = (
                        usize::from(Order::Big.u16(&value[2..])),
                        usize::from(Order::Big.u16(value)),
                    );
                    if tag == 0x0110 {
                        inset_origin = Some(pair);
                    } else {
                        inset_size = Some(pair);
                    }
                }
                0x0121 if length >= 4 => {
                    let height = usize::from(Order::Big.u16(value));
                    let width = usize::from(Order::Big.u16(&value[2..]));
                    active_size = Some((width, height));
                }
                0x0130 if length >= 2 => {
                    layout = value[0] & 128 != 0;
                    rotated_layout = (value[1] & 8 == 0).then_some(layout);
                }
                0x0131 if length >= 36 => {
                    xtrans = Some(std::array::from_fn(|index| value[35 - index].min(2)));
                }
                0xc000 if length > 20000 => raf_sizes = Some(value),
                0x4000 if matches!(length, 8 | 16) => {
                    for (target, index) in raf_black.iter_mut().zip([1, 0, 3, 2]) {
                        let first = Order::Big.u16(&value[index * 2..]);
                        *target = if length == 8 {
                            first
                        } else {
                            let second = Order::Big.u16(&value[8 + index * 2..]);
                            ((u32::from(first) + u32::from(second)) / 2) as u16
                        };
                    }
                }
                _ => {}
            }
        }

        let preview = data.get(thumb + 12..).ok_or(InvalidRawImage)?;
        let raw_section = data.get(raw..).ok_or(InvalidRawImage)?;
        let mut order = TiffDirectory::header(preview)?.0;
        let mut offset = 0;
        let mut packing = 0;
        let mut decoder = Decoder::Unpacked;
        let mut black_pattern = None;
        let mut bayer = xtrans
            .is_none()
            .then(|| BayerCfa::from_pattern(&[0, 1, 1, 2]).unwrap());
        if let Ok((raw_order, directory)) = TiffDirectory::header(raw_section) {
            order = raw_order;
            let root = TiffDirectory::at(raw_section, order, directory)?.0;
            let root = root.tags().collect::<Result<Vec<_>, _>>()?;
            let raw_ifd = root
                .iter()
                .find(|tag| tag.id == 0xf000)
                .and_then(|tag| tag.long(0).map(|offset| offset as usize));
            let tags = match raw_ifd {
                Some(pointer) => TiffDirectory::at(raw_section, order, pointer)?
                    .0
                    .tags()
                    .collect::<Result<Vec<_>, _>>()?,
                None => root,
            };
            let number = |id| tags.iter().rev().find(|tag| tag.id == id)?.unsigned(0);
            black_pattern = tags.iter().rev().find(|tag| tag.id == 0xf00a).copied();
            if let Some(pattern) = tags.iter().rev().find(|tag| tag.id == 33422) {
                bayer = BayerCfa::from_pattern(pattern.bytes);
            }
            width = number(0xf001).or_else(|| number(256)).unwrap_or(width);
            height = number(0xf002).or_else(|| number(257)).unwrap_or(height);
            offset = number(0xf007)
                .or_else(|| number(273))
                .ok_or(InvalidRawImage)?;
            size = number(0xf008)
                .or_else(|| number(279))
                .ok_or(InvalidRawImage)?;
            if let Some(value) = number(0xf006) {
                if number(0xf003).is_some_and(|bits| bits == 12) {
                    packing = if value == 0 { 80 } else { 24 };
                    decoder = Decoder::Packed12;
                }
            }
        }
        if layout && thumb > 120 && big_long(data, 120)? != 0 {
            width *= 2;
        }
        if !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || (width as u64 * height as u64 * 2) > 2048 * 1024 * 1024
        {
            return Err(InvalidRawImage);
        }
        let payload = raw_section
            .get(offset..)
            .and_then(|bytes| bytes.get(..size))
            .ok_or(InvalidRawImage)?;
        let mut compressed = None;
        if decoder == Decoder::Unpacked && size != width * height * 2 {
            if size == width * height * 7 / 4 {
                decoder = Decoder::Packed14;
            } else {
                let frame = compressed::Frame::open(payload, xtrans, bayer)?;
                width = frame.width;
                height = frame.height;
                compressed = Some(frame);
                decoder = Decoder::Compressed;
            }
        }
        Ok(Self {
            width,
            height,
            decoder,
            payload,
            order,
            packing,
            compressed,
            model,
            raf_sizes,
            black_pattern,
            bayer,
            xtrans,
            rotated_layout,
            active_size,
            inset_origin,
            inset_size,
            raf_black,
        })
    }

    pub fn unpack_with_workers(&self, workers: usize) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        match self.decoder {
            Decoder::Unpacked => Ok(self.payload[..count * 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| self.order.u16(bytes))
                .collect()),
            Decoder::Packed12 => unpack_12(self.payload, self.width, self.height, self.packing),
            Decoder::Packed14 => unpack_14(self.payload, self.width, self.height),
            Decoder::Compressed => self
                .compressed
                .as_ref()
                .ok_or(InvalidRawImage)?
                .unpack(workers),
        }
    }
}

fn unpack_12(data: &[u8], width: usize, height: usize, flags: usize) -> Result<Vec<u16>, Error> {
    let stride = width * 12 / 8;
    let data = data.get(..stride * height).ok_or(InvalidRawImage)?;
    if !width.is_multiple_of(2) {
        return Err(UnsupportedFormat);
    }
    if flags == 80 {
        let mut pixels = Vec::with_capacity(width * height);
        for &[a, b, c] in data.as_chunks::<3>().0 {
            pixels.extend([
                u16::from(a) | u16::from(b & 15) << 8,
                u16::from(c) << 4 | u16::from(b >> 4),
            ]);
        }
        return Ok(pixels);
    }
    let mut pixels = Vec::with_capacity(width * height);
    let mut words = data.as_chunks::<4>().0.iter();
    let (mut bits, mut available) = (0u64, 0);
    for _ in 0..width * height {
        if available < 12 {
            let word = words.next().ok_or(InvalidRawImage)?;
            bits = (bits << 32) | u64::from(u32::from_le_bytes(*word));
            available += 32;
        }
        available -= 12;
        pixels.push((bits >> available) as u16 & 4095);
    }
    Ok(pixels)
}

fn unpack_14(data: &[u8], width: usize, height: usize) -> Result<Vec<u16>, Error> {
    if !width.is_multiple_of(4) {
        return Err(UnsupportedFormat);
    }
    let mut output = Vec::with_capacity(width * height);
    for row in data.chunks_exact(width * 7 / 4) {
        let groups = row.as_chunks::<4>();
        let bytes = groups
            .0
            .iter()
            .flat_map(|word| word.iter().rev().copied())
            .chain(groups.1.iter().copied());
        let (mut buffer, mut available) = (0u32, 0);
        for byte in bytes {
            buffer = (buffer << 8) | u32::from(byte);
            available += 8;
            if available >= 14 {
                available -= 14;
                output.push((buffer >> available) as u16 & 16383);
            }
        }
    }
    Ok(output)
}
