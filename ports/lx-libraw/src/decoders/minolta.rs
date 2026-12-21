// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/minolta.cpp and src/metadata/identify.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::processing::{
    adobe_camera_coefficients, BayerCfa, BayerProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{BayerGeometry, Image};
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
    model: &'a [u8],
    pattern: u8,
    active_bits: u8,
}

impl<'a> Mrw<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let bytes = data.strip_prefix(b"\0MRM").ok_or(UnsupportedFormat)?;
        let length = u32::from_be_bytes(*bytes.first_chunk::<4>().ok_or(InvalidRawImage)?) as usize;
        let (directory, payload) = bytes[4..].split_at_checked(length).ok_or(InvalidRawImage)?;
        let mut blocks = directory;
        let mut prd = None;
        let mut minolta = false;
        let mut model = &[][..];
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
                        if tag.id == 272 {
                            model = tag
                                .bytes
                                .split(|&b| b == 0)
                                .next()
                                .unwrap_or_default()
                                .trim_ascii_end();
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
            model,
            pattern: prd[23],
            active_bits: prd[17],
        })
    }

    /// Process the supported Minolta Bayer layouts with default LibRaw settings.
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let (coefficients, white) = match self.model.to_ascii_uppercase().as_slice() {
            b"DIMAGE 5" => (
                [9117, -3063, -973, -7949, 15763, 2306, -2752, 3136, 8093],
                0xf7d,
            ),
            b"DIMAGE 7HI" => (
                [11555, -4064, -1256, -7903, 15633, 2409, -2811, 3320, 7358],
                0xf7d,
            ),
            b"DIMAGE 7I" => (
                [11050, -3791, -1199, -7875, 15585, 2434, -2797, 3359, 7560],
                0xf7d,
            ),
            b"DIMAGE 7" => (
                [9258, -2879, -1008, -8076, 15847, 2351, -2806, 3280, 7821],
                0xf7d,
            ),
            b"DIMAGE A1" => (
                [9274, -2548, -1167, -8220, 16324, 1943, -2273, 2721, 8340],
                0xf8b,
            ),
            b"DIMAGE A2" => (
                [9097, -2726, -1053, -8073, 15506, 2762, -966, 981, 7763],
                0xf8f,
            ),
            b"DIMAGE A200" if (1..=16).contains(&self.active_bits) => (
                [8560, -2487, -986, -8112, 15535, 2771, -1209, 1324, 7743],
                (1 << self.active_bits) - 1,
            ),
            b"DG-5D" | b"DYNAX 5D" | b"MAXXUM 5D" | b"ALPHA-5 DIGITAL" | b"ALPHA SWEET DIGITAL" => {
                (
                    [10284, -3283, -1086, -7957, 15762, 2316, -829, 882, 6644],
                    0xffb,
                )
            }
            b"DG-7D" | b"DYNAX 7D" | b"MAXXUM 7D" | b"ALPHA-7 DIGITAL" => (
                [10239, -3104, -1099, -8037, 15727, 2451, -927, 925, 6871],
                0xffb,
            ),
            _ => return Err(UnsupportedFormat),
        };
        let filters = match self.pattern {
            1 => 0xb4b4_b4b4,
            4 => 0x4b4b_4b4b,
            _ => return Err(UnsupportedFormat),
        };
        let (pre_mul, rgb_cam) = adobe_camera_coefficients(coefficients);
        BayerProcess {
            geometry: BayerGeometry {
                raw_width: self.width as u16,
                raw_height: self.height as u16,
                pitch_bytes: self.width as u32 * 2,
                width: self.width as u16,
                height: self.height as u16,
                left_margin: 0,
                top_margin: 0,
                filters,
            },
            pre_mul,
            rgb_cam,
            white,
            black: [0; 4],
            common: 0,
            repeat: None,
            raw_color: false,
            zero_is_bad: false,
        }
        .run(mosaic, mode, workers)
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
