// SPDX-License-Identifier: BSD-3-Clause AND (LGPL-2.1-only OR CDDL-1.0)
// Derived from src/x3f/x3f_parse_process.cpp, src/x3f/x3f_utils_patched.cpp,
// and the Foveon geometry table in src/utils/open.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).
// Copyright (c) 2010, Roland Karlsson (roland@proxel.se). See LICENSE.X3F.

mod entropy;
mod models;
mod properties;

pub use properties::{CameraFormat, LensMount, X3fMetadata};

use crate::processing::{
    camera_coefficients, convert_to_rgb_with_workers, default_scale_gains, scale_without_black,
    RgbHistogram,
};
use crate::raw2image::Image;
use crate::Error::{self, InvalidX3f};
use std::borrow::Cow;

const RAW_FORMATS: [u32; 8] = [
    0x30005, 0x30006, 0x3001e, 0x1001e, 0x10023, 0x10025, 0x10027, 0x10029,
];
const JPEG: u32 = 0x20012;
const PLAIN: u32 = 0x20003;

#[derive(Debug, Clone, Copy)]
struct Section<'a> {
    offset: u32,
    bytes: &'a [u8],
}

#[derive(Debug, Clone, Copy)]
struct EncodedImage<'a> {
    format: u32,
    width: usize,
    height: usize,
    stride: usize,
    data: &'a [u8],
}

impl<'a> EncodedImage<'a> {
    fn read(section: Section<'a>) -> Result<Self, Error> {
        let data = section.bytes;
        Ok(Self {
            format: word(data, 8)?
                .wrapping_shl(16)
                .wrapping_add(word(data, 12)?),
            width: word(data, 16)? as usize,
            height: word(data, 20)? as usize,
            stride: word(data, 24)? as usize,
            data: &data[28..],
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct X3fSizes {
    pub raw_width: usize,
    pub raw_height: usize,
    pub width: usize,
    pub height: usize,
    pub left: usize,
    pub top: usize,
    pub pitch_bytes: usize,
    pub flip: i32,
}

#[derive(Debug)]
pub struct X3f<'a> {
    pub version: u32,
    pub make: String,
    pub model: String,
    pub sizes: X3fSizes,
    pub black: u32,
    pub maximum: u32,
    pub properties: Vec<(String, String)>,
    pub camf: Option<CamfBlock<'a>>,
    raw: EncodedImage<'a>,
    preview: Option<EncodedImage<'a>>,
}

#[derive(Debug)]
pub struct CamfBlock<'a> {
    pub offset: u32,
    pub kind: u32,
    pub parameters: [u32; 4],
    pub payload: &'a [u8],
}

#[derive(Debug)]
pub struct X3fPreview<'a> {
    pub jpeg: bool,
    pub width: usize,
    pub height: usize,
    pub bytes: Cow<'a, [u8]>,
}

#[derive(Debug)]
pub struct X3fRaw {
    pub sizes: X3fSizes,
    pub pixels: Vec<[u16; 3]>,
}

impl<'a> X3f<'a> {
    pub fn metadata(&self) -> X3fMetadata {
        X3fMetadata::read(&self.properties, &self.make, &self.model)
    }

    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        if !data.starts_with(b"FOVb") {
            return Err(Error::UnsupportedFormat);
        }
        let version = word(data, 4)?;
        let degrees = match version {
            ..0x40000 => word(data, 36)?,
            0x40000..0x50000 => word(data, 48)?,
            _ => 0,
        } as i32;
        let flip = if !(-89..=89).contains(&degrees) {
            match (i64::from(degrees) + 3600) % 360 {
                270 => 5,
                180 => 3,
                90 => 6,
                _ => degrees,
            }
        } else {
            degrees
        };
        let offset = word(data, data.len().checked_sub(4).ok_or(InvalidX3f)?)? as usize;
        let directory = data.get(offset..).ok_or(InvalidX3f)?;
        let count = word(directory, 8)? as usize;
        if !directory.starts_with(b"SECd") || count > 50 {
            return Err(InvalidX3f);
        }
        let mut images = Vec::new();
        let mut properties = None;
        let mut camf = None;
        for entry in directory
            .get(12..12 + count * 12)
            .ok_or(InvalidX3f)?
            .as_chunks::<12>()
            .0
        {
            let offset = word(entry, 0)?;
            let len = word(entry, 4)? as usize;
            let bytes = data
                .get(offset as usize..)
                .and_then(|tail| tail.get(..len))
                .ok_or(InvalidX3f)?;
            let section = Section { offset, bytes };
            match bytes.get(..4) {
                Some(b"SECi") => images.push(EncodedImage::read(section)?),
                Some(b"SECp") if properties.is_none() => {
                    properties = Some(read_properties(section)?)
                }
                Some(b"SECc") if camf.is_none() => {
                    camf = Some(CamfBlock {
                        offset: section.offset,
                        kind: word(bytes, 8)?,
                        parameters: [
                            word(bytes, 12)?,
                            word(bytes, 16)?,
                            word(bytes, 20)?,
                            word(bytes, 24)?,
                        ],
                        payload: &bytes[28..],
                    });
                }
                _ => {}
            }
        }
        let find_image = |format| images.iter().find(|image| image.format == format).copied();
        let raw = RAW_FORMATS
            .into_iter()
            .find_map(find_image)
            .ok_or(Error::UnsupportedFormat)?;
        let preview = [JPEG, PLAIN].into_iter().find_map(find_image);
        if !(22..=64000).contains(&raw.width) || !(22..=64000).contains(&raw.height) {
            return Err(InvalidX3f);
        }
        let (make, model) = if let Some(properties) = &properties {
            let property = |key| {
                properties
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value.trim())
            };
            let make = property("CAMMANUF").unwrap_or_default();
            if make.is_empty() {
                return Err(Error::UnsupportedFormat);
            }
            let model = property("CAMMODEL").unwrap_or_default();
            let model = if model
                .get(..make.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(make))
            {
                model[make.len()..].strip_prefix(' ').unwrap_or(model)
            } else {
                model
            };
            (
                if make.eq_ignore_ascii_case("Sigma") {
                    "Sigma".to_owned()
                } else {
                    make.to_owned()
                },
                model.to_owned(),
            )
        } else {
            (
                "Sigma".to_owned(),
                quattro_model(data, raw.width, raw.height)?,
            )
        };
        let mode = models::GEOMETRY.iter().find(|entry| {
            make.eq_ignore_ascii_case(entry.0)
                && model.eq_ignore_ascii_case(entry.1)
                && entry.2[..2] == [raw.width, raw.height]
        });
        let [_, _, maximum, left, top, width, height] = mode.map(|entry| entry.2).unwrap_or([
            raw.width,
            raw.height,
            if properties.is_some() { 16383 } else { 4095 },
            0,
            0,
            raw.width,
            raw.height,
        ]);
        let black = models::BLACK_LEVELS
            .iter()
            .find(|(prefix, _)| {
                make == "Sigma"
                    && model
                        .as_bytes()
                        .get(..prefix.len())
                        .is_some_and(|name| name.eq_ignore_ascii_case(prefix.as_bytes()))
            })
            .map_or(0, |(_, level)| *level);

        Ok(Self {
            version,
            make,
            model,
            raw,
            preview,
            camf,
            black,
            maximum: maximum as u32,
            sizes: X3fSizes {
                raw_width: raw.width,
                raw_height: raw.height,
                width,
                height,
                left,
                top,
                pitch_bytes: raw.width * 6,
                flip,
            },
            properties: properties.unwrap_or_default(),
        })
    }

    /// Decode the selected three-channel sensor image.
    pub fn unpack(&self) -> Result<X3fRaw, Error> {
        let mut pixels = if matches!(self.raw.format, 0x30005 | 0x30006) {
            entropy::legacy(self.raw)?
        } else {
            entropy::true_image(self.raw, self.sizes, self.black)?
        };
        if self.make.eq_ignore_ascii_case("Polaroid") && self.model.eq_ignore_ascii_case("x530") {
            for pixel in &mut pixels {
                pixel.swap(0, 2);
            }
        }
        Ok(X3fRaw {
            sizes: self.sizes,
            pixels,
        })
    }

    pub fn preview(&self) -> Result<Option<X3fPreview<'a>>, Error> {
        let Some(image) = self.preview else {
            return Ok(None);
        };
        if image.data.len() < 2048 {
            return Ok(None);
        }
        if image.data.len() > 512 * 1024 * 1024 {
            return Err(InvalidX3f);
        }
        let jpeg = image.format == JPEG;
        let bytes = if jpeg {
            Cow::Borrowed(image.data)
        } else {
            let active = image.width.checked_mul(3).ok_or(InvalidX3f)?;
            let size = active.checked_mul(image.height).ok_or(InvalidX3f)?;
            if !(64..=512 * 1024 * 1024).contains(&size)
                || size > image.data.len().saturating_mul(2)
                || image.stride < active
            {
                return Err(InvalidX3f);
            }
            let mut result = Vec::with_capacity(size);
            for row in 0..image.height {
                let start = row.checked_mul(image.stride).ok_or(InvalidX3f)?;
                result.extend_from_slice(
                    image
                        .data
                        .get(start..)
                        .and_then(|data| data.get(..active))
                        .ok_or(InvalidX3f)?,
                );
            }
            Cow::Owned(result)
        };
        Ok(Some(X3fPreview {
            jpeg,
            width: image.width,
            height: image.height,
            bytes,
        }))
    }

    /// Process the raster returned by this capture's `unpack` through its default linear sRGB conversion.
    pub fn process_srgb(
        &self,
        raw: &X3fRaw,
        workers: usize,
    ) -> Result<(Image, RgbHistogram), Error> {
        let mut image = raw.black_subtracted(self.black)?;
        let mut gains = [1., 1., 1., 0.];
        let mut rgb_cam = [[0.; 4]; 3];
        let matrix = if self.make == "Sigma" {
            models::SIGMA_MATRICES
                .iter()
                .find_map(|(prefix, coefficients)| {
                    self.model
                        .get(..prefix.len())
                        .filter(|model| model.eq_ignore_ascii_case(prefix))
                        .map(|_| coefficients)
                })
        } else if self.make.eq_ignore_ascii_case("Polaroid")
            && self.model.eq_ignore_ascii_case("x530")
        {
            Some(&models::X530_MATRIX)
        } else {
            None
        };
        if let Some(matrix) = matrix {
            let mut xyz = [[0.; 3]; 4];
            for (row, coefficients) in xyz.iter_mut().zip(matrix.as_chunks::<3>().0) {
                *row = coefficients.map(|value| f32::from(value) * 0.0001);
            }
            camera_coefficients(xyz, &mut gains, &mut rgb_cam);
        }
        let gains = default_scale_gains(gains, self.maximum.wrapping_sub(self.black));
        scale_without_black(&mut image.pixels, gains, workers);
        let histogram = convert_to_rgb_with_workers(
            &mut image,
            &mut 3,
            rgb_cam,
            1,
            &mut matrix.is_none(),
            workers,
        )?;
        Ok((image, histogram))
    }
}

impl X3fRaw {
    pub fn raw2image(&self) -> Result<Image, Error> {
        let s = self.sizes;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(s.width * s.height)
            .map_err(|_| InvalidX3f)?;
        for row in s.top..s.top + s.height {
            let start = row * s.raw_width + s.left;
            let input = self.pixels.get(start..start + s.width).ok_or(InvalidX3f)?;
            pixels.extend(input.iter().map(|&[r, g, b]| [r, g, b, 0]));
        }
        Ok(Image {
            width: s.width,
            height: s.height,
            pixels,
        })
    }

    /// Process camera-space X3F pixels with automatic scaling disabled.
    /// Supply the scalar black level obtained from the X3F identification.
    pub fn process_camera_space(
        &self,
        black: u32,
        workers: usize,
    ) -> Result<(Image, RgbHistogram), Error> {
        let mut image = self.black_subtracted(black)?;
        let histogram =
            convert_to_rgb_with_workers(&mut image, &mut 3, [[0.; 4]; 3], 0, &mut true, workers)?;
        Ok((image, histogram))
    }

    fn black_subtracted(&self, black: u32) -> Result<Image, Error> {
        let mut image = self.raw2image()?;
        let black = u16::try_from(black).map_err(|_| InvalidX3f)?;
        for pixel in &mut image.pixels {
            for sample in pixel {
                let corrected = sample.saturating_sub(black);
                *sample = if corrected as i16 >= 0 { corrected } else { 0 };
            }
        }
        Ok(image)
    }
}

fn read_properties(section: Section<'_>) -> Result<Vec<(String, String)>, Error> {
    let count = word(section.bytes, 8)? as usize;
    let len = count.checked_mul(8).ok_or(InvalidX3f)?;
    let (entries, strings) = section
        .bytes
        .get(24..)
        .and_then(|data| data.split_at_checked(len))
        .ok_or(InvalidX3f)?;
    let text = |offset: u32| -> Result<String, Error> {
        let offset = (offset as usize).checked_mul(2).ok_or(InvalidX3f)?;
        let chars = strings
            .get(offset..)
            .filter(|s| s.len() >= 4)
            .ok_or(InvalidX3f)?;
        Ok(chars
            .as_chunks::<2>()
            .0
            .iter()
            .take(99)
            .map(|&bytes| u16::from_le_bytes(bytes))
            .take_while(|&word| word != 0)
            .map(|word| char::from(word as u8))
            .collect())
    };
    entries
        .as_chunks::<8>()
        .0
        .iter()
        .map(|entry| Ok((text(word(entry, 0)?)?, text(word(entry, 4)?)?)))
        .collect()
}

fn quattro_model(data: &[u8], width: usize, height: usize) -> Result<String, Error> {
    if !matches!(width, 5888 | 2944 | 6656 | 3328 | 5504 | 2752) {
        return Err(Error::UnsupportedFormat);
    }
    let header = &data[..data.len().min(2048)];
    if let Some(index) = header.windows(8).position(|chunk| chunk == b"SIGMA dp") {
        let digit = header
            .get(index + 8)
            .copied()
            .filter(u8::is_ascii_digit)
            .unwrap_or(b'2');
        return Ok(format!("dp{} Quattro", char::from(digit)));
    }
    if header.windows(12).any(|chunk| chunk == b"sd Quattro H")
        || matches!(width, 6656 | 3328 | 5504 | 2752)
    {
        return Ok("sd Quattro H".to_owned());
    }
    Ok(
        if header.windows(8).any(|chunk| chunk == b"sd Quatt") || matches!(height, 3776 | 1888) {
            "sd Quattro".to_owned()
        } else {
            "dp2 Quattro".to_owned()
        },
    )
}

fn word(data: &[u8], offset: usize) -> Result<u32, Error> {
    let bytes = data
        .get(offset..)
        .and_then(|data| data.first_chunk::<4>())
        .ok_or(InvalidX3f)?;
    Ok(u32::from_le_bytes(*bytes))
}
