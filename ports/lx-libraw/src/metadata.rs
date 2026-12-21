// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/tiff.cpp and src/metadata/exif_gps.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

//! LibRaw's standard EXIF colour-space, lens and parsed GPS fields.

use crate::tiff::{Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidAtom};

pub use crate::decoders::canon::ciff::CiffMetadata;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum ExifColorSpace {
    Srgb = 1,
    AdobeRgb = 2,
    #[default]
    Unknown = 255,
}

#[derive(Debug, Default)]
pub struct ParsedGps {
    pub latitude: [f32; 3],
    pub longitude: [f32; 3],
    pub timestamp: [f32; 3],
    pub altitude: f32,
    pub altitude_ref: u8,
    pub latitude_ref: u8,
    pub longitude_ref: u8,
    pub status: u8,
    pub parsed: bool,
}

#[derive(Debug, Default)]
pub struct TiffMetadata {
    pub exif_color_space: ExifColorSpace,
    pub gps: ParsedGps,
    pub lens: ExifLens,
}

#[derive(Debug, Default)]
pub struct LensSpecification {
    pub minimum_focal_length: f32,
    pub maximum_focal_length: f32,
    pub maximum_aperture_at_minimum_focal_length: f32,
    pub maximum_aperture_at_maximum_focal_length: f32,
}

impl LensSpecification {
    fn from_tag(tag: TiffTag<'_>) -> Option<Self> {
        Some(Self {
            minimum_focal_length: tag.real(0)? as f32,
            maximum_focal_length: tag.real(1)? as f32,
            maximum_aperture_at_minimum_focal_length: tag.real(2)? as f32,
            maximum_aperture_at_maximum_focal_length: tag.real(3)? as f32,
        })
    }
}

/// Standard TIFF and EXIF lens fields, before camera-specific overrides.
#[derive(Debug, Default)]
pub struct ExifLens {
    pub specification: LensSpecification,
    pub dng_specification: LensSpecification,
    pub make: Vec<u8>,
    pub model: Vec<u8>,
    pub serial: Vec<u8>,
    pub focal_length_in_35mm_format: u16,
    pub maximum_aperture: f32,
}

impl ExifLens {
    fn read(&mut self, tag: TiffTag<'_>, exif: bool) {
        fn text(bytes: &[u8], placeholder: bool) -> Vec<u8> {
            // stread always terminates the last byte in the bounded C buffer.
            let length = bytes.len().min(128).saturating_sub(1);
            let text = bytes[..length]
                .split(|&b| b == 0)
                .next()
                .unwrap_or_default();
            if placeholder && text.starts_with(b"----") {
                Vec::new()
            } else {
                text.to_vec()
            }
        }

        match tag.id {
            0xa432 | 0xc630 => {
                if let Some(specification) = LensSpecification::from_tag(tag) {
                    if exif && tag.id == 0xc630 {
                        self.dng_specification = specification;
                    } else {
                        self.specification = specification;
                    }
                }
            }
            0xa433 => self.make = text(tag.bytes, false),
            0xa434 => self.model = text(tag.bytes, true),
            0xa435 => self.serial = text(tag.bytes, exif),
            0xa405 => self.focal_length_in_35mm_format = tag.word(0).unwrap_or_default(),
            0x9205 => {
                if let Some(value) = tag.real(0) {
                    let exponent = value as f32 * 0.5;
                    self.maximum_aperture = if exponent.abs() > 64. {
                        0.
                    } else {
                        2.0f32.powf(exponent)
                    };
                }
            }
            _ => {}
        }
    }
}

impl TiffMetadata {
    /// Read standard fields from a classic TIFF or Canon CIFF container in directory order.
    pub fn read(data: &[u8]) -> Result<Self, Error> {
        if data.get(6..14) == Some(b"HEAPCCDR") {
            crate::decoders::canon::Canon::open(data)?;
            return Ok(Self::default());
        }
        let (order, next) = match data.get(..4) {
            Some(b"IIRO" | b"MMOR" | b"IIRS" | b"MMSR") => crate::decoders::olympus::header(data)?,
            _ => match TiffDirectory::header(data) {
                Ok(header) => header,
                Err(_) if crate::decoders::canon::Canon::open(data).is_ok() => {
                    // Canon's recognized headerless dumps have no TIFF or CIFF metadata.
                    return Ok(Self::default());
                }
                Err(error) => return Err(error),
            },
        };
        let mut next = next;
        let mut metadata = Self::default();
        let mut visited = Vec::new();
        while next != 0 && visited.len() < 10 {
            next = metadata.visit(data, order, next, &mut visited)?;
        }
        Ok(metadata)
    }

    fn visit(
        &mut self,
        data: &[u8],
        order: Order,
        offset: usize,
        visited: &mut Vec<usize>,
    ) -> Result<usize, Error> {
        if offset < 8 || visited.contains(&offset) {
            return Err(InvalidAtom);
        }
        let (directory, rest) = TiffDirectory::at(data, order, offset)?;
        visited.push(offset);
        for tag in directory.tags() {
            let tag = tag?;
            match tag.id {
                330 => {
                    for index in 0..tag.count.min(1000) {
                        if visited.len() == 10 {
                            break;
                        }
                        self.visit(
                            data,
                            order,
                            tag.long(index).ok_or(InvalidAtom)? as usize,
                            visited,
                        )?;
                    }
                }
                0x8769 => self.read_exif(data, order, tag)?,
                0x8825 => self.gps.read(subdirectory(data, order, tag)?)?,
                _ => self.lens.read(tag, false),
            }
        }
        Ok(order.u32(rest.first_chunk::<4>().ok_or(InvalidAtom)?) as usize)
    }

    fn read_exif(&mut self, data: &[u8], order: Order, pointer: TiffTag<'_>) -> Result<(), Error> {
        self.read_exif_directory(data, order, subdirectory(data, order, pointer)?)
    }

    pub(crate) fn read_cr3_exif(&mut self, data: &[u8]) -> Result<(), Error> {
        let (order, _) = TiffDirectory::header(data)?;
        self.read_exif_directory(data, order, TiffDirectory::from_cr3(data)?)
    }

    fn read_exif_directory(
        &mut self,
        data: &[u8],
        order: Order,
        directory: TiffDirectory<'_>,
    ) -> Result<(), Error> {
        for tag in directory.tags() {
            let tag = tag?;
            self.lens.read(tag, true);
            match tag.id {
                0xa001 => match tag.word(0) {
                    Some(1) if self.exif_color_space == ExifColorSpace::Unknown => {
                        self.exif_color_space = ExifColorSpace::Srgb
                    }
                    Some(2) => self.exif_color_space = ExifColorSpace::AdobeRgb,
                    _ => {}
                },
                0xa005 => {
                    // The optional Interop IFD can point into unrelated data.
                    // LibRaw skips unreadable entries and keeps the enclosing EXIF fields.
                    if let Ok(directory) = subdirectory(data, order, tag) {
                        for interop in directory.tags().flatten().filter(|entry| entry.id == 1) {
                            if interop.bytes.starts_with(b"R03") {
                                self.exif_color_space = ExifColorSpace::AdobeRgb;
                            } else if interop.bytes.starts_with(b"R98")
                                && self.exif_color_space == ExifColorSpace::Unknown
                            {
                                self.exif_color_space = ExifColorSpace::Srgb;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl ParsedGps {
    pub(crate) fn read(&mut self, directory: TiffDirectory<'_>) -> Result<(), Error> {
        if directory.is_empty() || directory.len() > 40 {
            return Ok(());
        }
        self.parsed = true;
        for tag in directory.tags() {
            let tag = tag?;
            if tag.count > 1024 {
                continue;
            }
            let byte = || tag.bytes.first().copied().unwrap_or(0);
            let real = |index| tag.real(index).unwrap_or(0.0) as f32;
            match tag.id {
                1 => self.latitude_ref = byte(),
                2 if tag.count == 3 => self.latitude = std::array::from_fn(real),
                3 => self.longitude_ref = byte(),
                4 if tag.count == 3 => self.longitude = std::array::from_fn(real),
                5 => self.altitude_ref = byte(),
                6 => self.altitude = real(0),
                7 if tag.count == 3 => self.timestamp = std::array::from_fn(real),
                9 => self.status = byte(),
                _ => {}
            }
        }
        Ok(())
    }
}

fn subdirectory<'a>(
    data: &'a [u8],
    order: Order,
    tag: TiffTag<'_>,
) -> Result<TiffDirectory<'a>, Error> {
    TiffDirectory::at(data, order, tag.long(0).ok_or(InvalidAtom)? as usize)
        .map(|(directory, _)| directory)
}
