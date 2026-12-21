// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/{tiff,identify}.cpp and src/decoders/load_mfbacks.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{field, tags, words};
use crate::decoders::Sensor;
use crate::tiff::{image_directories, Order, TiffDirectory};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

/// Imacon private TIFF raster, in mosaic or full RGB form.
pub struct Imacon<'a> {
    pub width: usize,
    pub height: usize,
    stream: &'a [u8],
    order: Order,
    rgb: bool,
}

impl<'a> Imacon<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, root) = TiffDirectory::header(data)?;
        let mut stream = None;
        for directory in image_directories(data, order, root)? {
            for tag in directory.tags() {
                let tag = tag?;
                match tag.id {
                    0xb4c3 => stream = Some(tag.bytes),
                    0xb4c2 | 0xb4c7 => {
                        if let Some(stream) = stream {
                            let skip = if tag.id == 0xb4c7 { 38 } else { 0 };
                            return Self::from_private_tags(
                                order,
                                stream,
                                tag.bytes.get(skip..).ok_or(InvalidRawImage)?,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        Err(UnsupportedFormat)
    }

    fn from_private_tags(order: Order, stream: &'a [u8], info: &[u8]) -> Result<Self, Error> {
        let info = info.get(..244).ok_or(InvalidRawImage)?;
        let raw_width = order.u32(&info[40..]) as usize;
        let raw_height = order.u32(&info[44..]) as usize;
        let horizontal = (order.u32(&info[48..]) & 7) + (order.u32(&info[52..]) & 7);
        let vertical = (order.u32(&info[56..]) & 7) + (order.u32(&info[60..]) & 7);
        let mut width = raw_width
            .checked_sub(horizontal as usize)
            .ok_or(InvalidRawImage)?;
        let mut height = raw_height
            .checked_sub(vertical as usize)
            .ok_or(InvalidRawImage)?;
        if !(22..=64000).contains(&raw_width) || !(22..=64000).contains(&raw_height) {
            return Err(InvalidRawImage);
        }
        let mut rgb = raw_width == 7262 && stream.len() == 234_317_952;
        if rgb {
            (width, height) = (7216, 5412);
        }
        if width * height * 6 == stream.len() {
            if order.u16(&info[242..]) >> 7 & 1 != 0 {
                (width, height) = (height, width);
            }
            rgb = true;
        }
        if !rgb {
            (width, height) = (raw_width, raw_height);
        }
        Ok(Self {
            width,
            height,
            stream,
            order,
            rgb,
        })
    }

    pub fn decoder_name(&self) -> &'static str {
        if self.rgb {
            "imacon_full_load_raw()"
        } else {
            "unpacked_load_raw()"
        }
    }

    pub fn unpack(&self) -> Result<Sensor, Error> {
        let count = self.width * self.height;
        if self.rgb {
            let stream = self.stream.get(..count * 6).ok_or(InvalidRawImage)?;
            let pixels = stream
                .as_chunks::<6>()
                .0
                .iter()
                .map(|pixel| {
                    [
                        self.order.u16(pixel),
                        self.order.u16(&pixel[2..]),
                        self.order.u16(&pixel[4..]),
                        0,
                    ]
                })
                .collect();
            Ok(Sensor::Color4(pixels))
        } else {
            Ok(Sensor::Mosaic(words(self.stream, self.order, count)?))
        }
    }
}

/// Four Sinar TIFF exposures and their pixel-shift composite.
pub struct SinarFourShot<'a> {
    pub width: usize,
    pub height: usize,
    data: &'a [u8],
    order: Order,
    offsets: [usize; 4],
}

impl<'a> SinarFourShot<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (order, root) = TiffDirectory::header(data)?;
        let (root_directory, _) = TiffDirectory::at(data, order, root)?;
        let root_tags = tags(&root_directory)?;
        if !field(&root_tags, 271).is_some_and(|tag| tag.bytes.starts_with(b"Sinar")) {
            return Err(UnsupportedFormat);
        }
        for directory in image_directories(data, order, root)? {
            let tags = tags(&directory)?;
            let Some(offsets) = field(&tags, 324).filter(|tag| tag.kind == 4 && tag.count == 4)
            else {
                continue;
            };
            let geometry = |id| {
                field(&tags, id)
                    .and_then(|tag| tag.unsigned(0))
                    .filter(|n| (22..=64000).contains(n))
                    .ok_or(InvalidRawImage)
            };
            if field(&tags, 258).and_then(|tag| tag.unsigned(0)) != Some(16)
                || field(&tags, 259).and_then(|tag| tag.unsigned(0)) != Some(1)
            {
                return Err(UnsupportedFormat);
            }
            return Ok(Self {
                width: geometry(256)?,
                height: geometry(257)?,
                data,
                order,
                offsets: std::array::from_fn(|i| offsets.long(i).unwrap() as usize),
            });
        }
        Err(UnsupportedFormat)
    }

    pub fn decoder_name(&self) -> &'static str {
        "sinar_4shot_load_raw()"
    }

    pub fn unpack(&self, shot: u32) -> Result<Sensor, Error> {
        let count = self.width * self.height;
        let plane = |index| -> Result<&[u8], Error> {
            let start = self.offsets[index];
            self.data
                .get(start..)
                .and_then(|data| data.get(..count * 2))
                .ok_or(InvalidRawImage)
        };
        if shot != 0 {
            return Ok(Sensor::Mosaic(words(
                plane(shot.min(4) as usize - 1)?,
                self.order,
                count,
            )?));
        }
        let mut image = vec![[0; 4]; count];
        for shot in 0..4 {
            let pixels = plane(shot)?.as_chunks::<2>().0;
            let top = shot >> 1;
            let left = shot & 1;
            for row in top..self.height {
                for col in left..self.width {
                    let channel = ((row & 1) * 3) ^ (1 - (col & 1));
                    image[(row - top) * self.width + col - left][channel] =
                        self.order.u16(&pixels[row * self.width + col]);
                }
            }
        }
        Ok(Sensor::Color4(image))
    }
}
