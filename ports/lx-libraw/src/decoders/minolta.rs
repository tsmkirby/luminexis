// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/minolta.cpp and src/metadata/identify.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{Order, TiffDirectory};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    Packed,
    Unpacked,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Packed => "packed_load_raw()",
            Self::Unpacked => "unpacked_load_raw()",
        }
    }
}

/// Default-shot Minolta MRW sensor decoding.
pub struct Mrw<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    payload: &'a [u8],
    tiff_metadata: &'a [u8],
}

impl<'a> Mrw<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let bytes = data.strip_prefix(b"\0MRM").ok_or(UnsupportedFormat)?;
        let length = u32::from_be_bytes(*bytes.first_chunk::<4>().ok_or(InvalidRawImage)?) as usize;
        let (directory, payload) = bytes[4..].split_at_checked(length).ok_or(InvalidRawImage)?;
        let mut blocks = directory;
        let mut prd = None;
        let mut minolta = false;
        let mut tiff_metadata = None;
        while !blocks.is_empty() {
            let (header, remaining) = blocks.split_first_chunk::<8>().ok_or(InvalidRawImage)?;
            let size = u32::from_be_bytes(header[4..].try_into().unwrap()) as usize;
            let (block, tail) = remaining.split_at_checked(size).ok_or(InvalidRawImage)?;
            match &header[..4] {
                b"\0PRD" => prd = Some(block.first_chunk::<24>().ok_or(InvalidRawImage)?),
                b"\0TTW" => {
                    tiff_metadata = Some(block);
                    let (order, first) = TiffDirectory::header(block)?;
                    let ifd = TiffDirectory::at(block, order, first)?.0;
                    for tag in ifd.tags() {
                        let tag = tag?;
                        if tag.id == 271 {
                            minolta = tag
                                .bytes
                                .get(..7)
                                .is_some_and(|make| make.eq_ignore_ascii_case(b"Minolta"))
                                || tag.bytes.get(..14).is_some_and(|make| {
                                    make.eq_ignore_ascii_case(b"Konica Minolta")
                                });
                        }
                    }
                }
                _ => {}
            }
            blocks = tail;
        }
        let prd = prd.ok_or(InvalidRawImage)?;
        if !minolta {
            return Err(UnsupportedFormat);
        }
        let height = usize::from(Order::Big.u16(&prd[8..]));
        let width = usize::from(Order::Big.u16(&prd[10..]));
        if !(22..=64000).contains(&width) || !(22..=64000).contains(&height) {
            return Err(InvalidRawImage);
        }
        let decoder = match prd[18] {
            0x52 => Decoder::Unpacked,
            0x59 if prd[17] == 12 && width.is_multiple_of(2) => Decoder::Packed,
            _ => return Err(UnsupportedFormat),
        };
        Ok(Self {
            width,
            height,
            decoder,
            payload,
            tiff_metadata: tiff_metadata.ok_or(InvalidRawImage)?,
        })
    }

    pub fn standard_tiff_metadata(&self) -> Result<crate::metadata::TiffMetadata, Error> {
        crate::metadata::TiffMetadata::read(self.tiff_metadata)
    }

    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        match self.decoder {
            Decoder::Unpacked => Ok(self
                .payload
                .get(..count * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&word| u16::from_be_bytes(word))
                .collect()),
            Decoder::Packed => super::packed_msb12(self.payload, count),
        }
    }
}
