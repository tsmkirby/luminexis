// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/postprocessing/mem_image.cpp, src/utils/curves.cpp,
// and src/write/file_write.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

//! Export of processed LibRaw rasters and unpacked thumbnails.

use std::io::{self, Write};

use crate::{processing::RgbHistogram, raw2image::Image, Error};

mod tiff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageKind {
    Bitmap,
    Jpeg,
    H265,
    JpegXl,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MemoryImage {
    pub kind: ImageKind,
    pub width: u16,
    pub height: u16,
    pub colors: u8,
    pub bits: u8,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct OutputOptions {
    pub colors: u8,
    pub bits: u8,
    pub flip: u8,
    pub gamma: [f64; 2],
    pub bright: f32,
    pub auto_bright_threshold: f32,
    pub no_auto_bright: bool,
    pub highlight: i32,
    pub fuji_width: bool,
}

impl Default for OutputOptions {
    fn default() -> Self {
        Self {
            colors: 3,
            bits: 8,
            flip: 0,
            gamma: [0.45, 4.5],
            bright: 1.,
            auto_bright_threshold: 0.01,
            no_auto_bright: false,
            highlight: 0,
            fuji_width: false,
        }
    }
}

#[derive(Debug)]
pub struct ExportMetadata<'a> {
    pub description: &'a str,
    pub make: &'a str,
    pub model: &'a str,
    pub artist: &'a str,
    pub shutter: f32,
    pub aperture: f32,
    pub focal_length: f32,
    pub iso: f32,
    pub timestamp: i64,
    /// The local-time EXIF date corresponding to `timestamp`, as YYYY:MM:DD HH:MM:SS.
    pub local_date: &'a [u8; 19],
    pub color_description: &'a str,
    /// LibRaw's packed GPS words, when available.
    pub gps: Option<&'a [u32; 32]>,
}

impl Default for ExportMetadata<'_> {
    fn default() -> Self {
        Self {
            description: "",
            make: "",
            model: "",
            artist: "",
            shutter: 0.,
            aperture: 0.,
            focal_length: 0.,
            iso: 0.,
            timestamp: 0,
            local_date: b"1970:01:01 00:00:00",
            color_description: "RGBG",
            gps: None,
        }
    }
}

pub enum ImageFile<'a> {
    Netpbm {
        include_metadata: bool,
    },
    /// Optional complete ICC profile, including its four-byte declared size.
    Tiff {
        icc_profile: &'a [u8],
    },
}

/// Apply the export curve and orientation to a processed raster. Sixteen-bit
/// memory samples use the host byte order, as in LibRaw.
pub fn dcraw_make_mem_image(
    image: &Image,
    histogram: &RgbHistogram,
    options: OutputOptions,
) -> Result<MemoryImage, Error> {
    let raster = Raster::new(image, histogram, options)?;
    let mut output = MemoryImage {
        kind: ImageKind::Bitmap,
        width: raster.width as u16,
        height: raster.height as u16,
        colors: options.colors,
        bits: options.bits,
        data: Vec::new(),
    };
    output
        .data
        .try_reserve_exact(raster.size)
        .map_err(|_| Error::InvalidRawImage)?;
    output.data.resize(raster.size, 0);
    raster.copy_memory(&mut output.data, raster.row_bytes() as isize, false)?;
    Ok(output)
}

/// Apply the export curve and orientation to caller-owned memory. A negative
/// stride places the first logical row at the highest row offset in `output`.
/// Row padding is retained, and 16-bit samples use native byte order.
pub fn copy_mem_image(
    image: &Image,
    histogram: &RgbHistogram,
    options: OutputOptions,
    output: &mut [u8],
    stride: isize,
    bgr: bool,
) -> Result<(), Error> {
    Raster::new(image, histogram, options)?.copy_memory(output, stride, bgr)
}

/// Copy an unpacked thumbnail into the memory result used by LibRaw.
pub fn dcraw_make_mem_thumb(
    kind: ImageKind,
    data: &[u8],
    dimensions: (u16, u16),
    colors: u8,
    flip: u8,
    metadata: &ExportMetadata<'_>,
) -> Result<MemoryImage, Error> {
    if !(64..=512 * 1024 * 1024).contains(&data.len()) || flip > 7 {
        return Err(Error::InvalidRawImage);
    }
    let mut result = MemoryImage {
        kind,
        width: 0,
        height: 0,
        colors: 0,
        bits: 0,
        data: Vec::new(),
    };
    match kind {
        ImageKind::Bitmap => {
            (result.width, result.height) = dimensions;
            result.colors = if (1..=3).contains(&colors) { colors } else { 3 };
            result.bits = 8;
            result.data.extend_from_slice(data);
        }
        ImageKind::Jpeg => {
            write_jpeg_thumbnail(&mut result.data, data, flip, metadata)
                .map_err(|_| Error::InvalidRawImage)?;
        }
        ImageKind::H265 | ImageKind::JpegXl => result.data.extend_from_slice(data),
    }
    Ok(result)
}

/// Write an unpacked thumbnail as JPEG, JPEG XL, grayscale PGM, or RGB PPM.
pub fn dcraw_thumb_writer(
    mut output: impl Write,
    kind: ImageKind,
    data: &[u8],
    dimensions: (u16, u16),
    colors: u8,
    flip: u8,
    metadata: &ExportMetadata<'_>,
) -> io::Result<()> {
    match kind {
        ImageKind::Jpeg if data.len() >= 2 && flip <= 7 => {
            write_jpeg_thumbnail(&mut output, data, flip, metadata)
        }
        ImageKind::Jpeg => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid JPEG thumbnail",
        )),
        ImageKind::JpegXl => output.write_all(data),
        ImageKind::Bitmap => {
            let magic = if colors == 1 { "P5" } else { "P6" };
            let (width, height) = dimensions;
            write!(output, "{magic}\n{width} {height}\n255\n")?;
            output.write_all(data)
        }
        ImageKind::H265 => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unsupported thumbnail format",
        )),
    }
}

fn write_jpeg_thumbnail(
    output: &mut impl Write,
    data: &[u8],
    flip: u8,
    metadata: &ExportMetadata<'_>,
) -> io::Result<()> {
    output.write_all(b"\xff\xd8")?;
    if data.get(6..11) != Some(b"Exif\0") {
        output.write_all(b"\xff\xe1")?;
        output.write_all(&((8 + tiff::HEADER_SIZE) as u16).to_be_bytes())?;
        output.write_all(b"Exif\0\0")?;
        output.write_all(&tiff::header(metadata, flip, None))?;
    }
    output.write_all(&data[2..])
}

/// Write the processed raster as PGM, PPM, PAM, or baseline little-endian TIFF.
pub fn dcraw_ppm_tiff_writer(
    mut output: impl Write,
    image: &Image,
    histogram: &RgbHistogram,
    options: OutputOptions,
    metadata: &ExportMetadata<'_>,
    format: ImageFile<'_>,
) -> io::Result<()> {
    let raster = Raster::new(image, histogram, options)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let endian = match format {
        ImageFile::Netpbm { include_metadata } => {
            netpbm_header(&mut output, &raster, metadata, include_metadata)?;
            Endian::Big
        }
        ImageFile::Tiff { icc_profile } => {
            let profile_size = if icc_profile.is_empty() {
                0
            } else {
                let size = icc_profile
                    .first_chunk::<4>()
                    .copied()
                    .map(u32::from_be_bytes);
                size.filter(|&n| n >= 4 && n as usize == icc_profile.len())
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidInput, "invalid ICC size")
                    })?
            };
            if tiff::HEADER_SIZE
                .checked_add(profile_size as usize)
                .and_then(|offset| offset.checked_add(raster.size))
                .is_none_or(|end| end > u32::MAX as usize)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "TIFF exceeds 32-bit offsets",
                ));
            }
            output.write_all(&tiff::header(
                metadata,
                options.flip,
                Some((&raster, profile_size)),
            ))?;
            output.write_all(icc_profile)?;
            Endian::Little
        }
    };
    let mut row = Vec::with_capacity(raster.row_bytes());
    for y in 0..raster.height {
        raster.row(y, endian, false, &mut row);
        output.write_all(&row)?;
    }
    Ok(())
}

fn netpbm_header(
    output: &mut impl Write,
    raster: &Raster<'_>,
    meta: &ExportMetadata<'_>,
    include_metadata: bool,
) -> io::Result<()> {
    let (width, height, colors) = (raster.width, raster.height, raster.options.colors);
    let max = (1u32 << raster.options.bits) - 1;
    if colors == 4 {
        writeln!(output, "P7")?;
    } else {
        writeln!(output, "P{}", colors / 2 + 5)?;
    }
    if include_metadata {
        write!(
            output,
            "# EXPTIME={:.5}\n# TIMESTAMP={}\n# ISOSPEED={}\n# APERTURE={:.1}\n# FOCALLEN={:.1}\n# MAKE={}\n# MODEL={}\n",
            meta.shutter, meta.timestamp, meta.iso as i32, meta.aperture, meta.focal_length,
            meta.make, meta.model,
        )?;
    }
    if colors == 4 {
        write!(
            output,
            "WIDTH {width}\nHEIGHT {height}\nDEPTH {colors}\nMAXVAL {max}\nTUPLTYPE {}\nENDHDR\n",
            meta.color_description
        )
    } else {
        write!(output, "{width} {height}\n{max}\n")
    }
}

#[derive(Clone, Copy)]
enum Endian {
    Native,
    Big,
    Little,
}

struct Raster<'a> {
    image: &'a Image,
    options: OutputOptions,
    width: usize,
    height: usize,
    size: usize,
    curve: Vec<u16>,
}

impl<'a> Raster<'a> {
    fn new(
        image: &'a Image,
        histogram: &RgbHistogram,
        options: OutputOptions,
    ) -> Result<Self, Error> {
        let (width, height) = (image.width, image.height);
        if width > u16::MAX as usize
            || height > u16::MAX as usize
            || width.checked_mul(height) != Some(image.pixels.len())
            || image.pixels.is_empty()
            || !(1..=4).contains(&options.colors)
            || !matches!(options.bits, 8 | 16)
            || options.flip > 7
            || !options.bright.is_finite()
            || options.bright <= 0.
            || histogram.iter().any(|bins| bins.len() != 8192)
        {
            return Err(Error::InvalidRawImage);
        }
        let size = image
            .pixels
            .len()
            .checked_mul(usize::from(options.colors) * usize::from(options.bits / 8))
            .filter(|&n| n <= u32::MAX as usize)
            .ok_or(Error::InvalidRawImage)?;
        let mut white = 8192;
        if options.highlight & !2 == 0 && !options.no_auto_bright {
            let mut percent = (image.pixels.len() as f32 * options.auto_bright_threshold) as i64;
            if options.fuji_width {
                percent /= 2;
            }
            white = histogram[..usize::from(options.colors)]
                .iter()
                .map(|bins| {
                    let mut total = 0i64;
                    (33..8192)
                        .rev()
                        .find(|&bin| {
                            total += i64::from(bins[bin]);
                            total > percent
                        })
                        .unwrap_or(32)
                })
                .max()
                .unwrap();
        }
        let limit = (((white << 3) as f32) / options.bright) as i32;
        let (width, height) = if options.flip & 4 == 0 {
            (width, height)
        } else {
            (height, width)
        };
        let curve = gamma_curve(options.gamma, limit, 65536, false);
        Ok(Self {
            image,
            options,
            width,
            height,
            size,
            curve,
        })
    }

    fn row_bytes(&self) -> usize {
        self.size / self.height
    }

    fn copy_memory(&self, output: &mut [u8], stride: isize, bgr: bool) -> Result<(), Error> {
        let pitch = stride.unsigned_abs();
        let row_bytes = self.row_bytes();
        if pitch < row_bytes
            || (self.height - 1)
                .checked_mul(pitch)
                .and_then(|start| start.checked_add(row_bytes))
                .is_none_or(|length| length > output.len())
        {
            return Err(Error::InvalidRawImage);
        }
        let mut row = Vec::with_capacity(row_bytes);
        for y in 0..self.height {
            let start = if stride < 0 { self.height - 1 - y } else { y } * pitch;
            self.row(y, Endian::Native, bgr, &mut row);
            output[start..start + row_bytes].copy_from_slice(&row);
        }
        Ok(())
    }

    fn row(&self, y: usize, endian: Endian, bgr: bool, bytes: &mut Vec<u8>) {
        bytes.clear();
        for x in 0..self.width {
            let (mut row, mut col) = if self.options.flip & 4 == 0 {
                (y, x)
            } else {
                (x, y)
            };
            if self.options.flip & 2 != 0 {
                row = self.image.height - 1 - row;
            }
            if self.options.flip & 1 != 0 {
                col = self.image.width - 1 - col;
            }
            let pixel = self.image.pixels[row * self.image.width + col];
            let colors = usize::from(self.options.colors);
            for index in 0..colors {
                let sample = pixel[if bgr { colors - 1 - index } else { index }];
                let value = self.curve[usize::from(sample)];
                if self.options.bits == 8 {
                    bytes.push((value >> 8) as u8);
                } else {
                    bytes.extend_from_slice(&match endian {
                        Endian::Native => value.to_ne_bytes(),
                        Endian::Big => value.to_be_bytes(),
                        Endian::Little => value.to_le_bytes(),
                    });
                }
            }
        }
    }
}

pub(crate) fn gamma_curve(
    [power, slope]: [f64; 2],
    limit: i32,
    entries: i32,
    inverse: bool,
) -> Vec<u16> {
    let mut bounds = [0., 0.];
    bounds[usize::from(slope >= 1.)] = 1.;
    let (mut transition, mut breakpoint, mut offset) = (0., 0., 0.);
    if slope != 0. && (slope - 1.) * (power - 1.) <= 0. {
        for _ in 0..48 {
            transition = (bounds[0] + bounds[1]) * 0.5;
            let choose = if power != 0. {
                ((transition / slope).powf(-power) - 1.) / power - 1. / transition > -1.
            } else {
                transition / (1. - 1. / transition).exp() < slope
            };
            bounds[usize::from(choose)] = transition;
        }
        breakpoint = transition / slope;
        if power != 0. {
            offset = transition * (1. / power - 1.);
        }
    }
    let reciprocal_limit = 1. / f64::from(limit);
    (0..entries)
        .map(|i| {
            let r = f64::from(i) * reciprocal_limit;
            if r < 1. {
                let mapped = if inverse {
                    if r < transition {
                        r / slope
                    } else if power != 0. {
                        ((r + offset) / (1. + offset)).powf(1. / power)
                    } else {
                        ((r - 1.) / transition).exp()
                    }
                } else if r < breakpoint {
                    r * slope
                } else if power != 0. {
                    r.powf(power) * (1. + offset) - offset
                } else {
                    r.ln() * transition + 1.
                };
                (65536. * mapped) as i32 as u16
            } else {
                65535
            }
        })
        .collect()
}
