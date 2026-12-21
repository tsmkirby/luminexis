// Derived from libjpeg-turbo 3.2.1 rdbmp.c, wrbmp.c, rdppm.c, wrppm.c and cmyk.h.
// See LICENSE.md and README.ijg.

use std::{io, path::Path};

use crate::{ColorSpace, ErrorKind, JfifHeader, Result};

use super::{invalid, PackedImage};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ImagePrecision {
    #[default]
    Bits8,
    Bits12,
    Bits16,
}

impl ImagePrecision {
    fn storage_bits(self) -> u8 {
        match self {
            Self::Bits8 => 8,
            Self::Bits12 => 12,
            Self::Bits16 => 16,
        }
    }

    fn sample_bits(self, override_bits: Option<u8>) -> u8 {
        let maximum = self.storage_bits();
        let minimum = if maximum == 8 { 2 } else { maximum - 3 };
        override_bits
            .filter(|bits| (minimum..=maximum).contains(bits))
            .unwrap_or(maximum)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageFileFormat {
    Bmp,
    /// Binary PGM for grayscale input and binary PPM for color input.
    Netpbm,
}

#[derive(Clone, Copy, Debug)]
pub struct ImageLoadOptions {
    pub precision: ImagePrecision,
    pub sample_bits: Option<u8>,
    /// Default selects a layout based on the file.
    pub color: ColorSpace,
    /// Row alignment in samples, rounded to the next row stride.
    pub alignment: usize,
    pub bottom_up: bool,
    pub max_samples: usize,
}

impl Default for ImageLoadOptions {
    fn default() -> Self {
        Self {
            precision: ImagePrecision::Bits8,
            sample_bits: None,
            color: ColorSpace::Default,
            alignment: 1,
            bottom_up: false,
            max_samples: 256 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ImageSaveOptions {
    pub precision: ImagePrecision,
    pub sample_bits: Option<u8>,
    pub bottom_up: bool,
    /// Windows BMP preserves density in dots per centimeter.
    pub density: JfifHeader,
}

#[derive(Debug)]
pub struct LoadedImage {
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
    pub color: ColorSpace,
    pub precision: u8,
    /// Samples in the requested row order. Stride padding is zeroed.
    pub samples: Vec<u16>,
    pub density: Option<JfifHeader>,
}

fn malformed() -> crate::Error {
    invalid(ErrorKind::InvalidFrame)
}

fn limit() -> crate::Error {
    invalid(ErrorKind::ResourceLimit)
}

fn bad_color() -> crate::Error {
    invalid(ErrorKind::UnsupportedColorConversion)
}

fn channels(color: ColorSpace) -> Result<usize> {
    match color {
        ColorSpace::Gray => Ok(1),
        ColorSpace::Cmyk => Ok(4),
        _ => color.rgb_layout().map(|(_, n)| n).ok_or_else(bad_color),
    }
}

fn storage(
    width: usize,
    height: usize,
    color: ColorSpace,
    bits: u8,
    options: ImageLoadOptions,
) -> Result<LoadedImage> {
    crate::encoder::validate_dimensions(width, height)?;
    if !options.alignment.is_power_of_two() {
        return Err(malformed());
    }
    let pitch = (width * channels(color)?)
        .checked_next_multiple_of(options.alignment)
        .ok_or_else(limit)?;
    let length = pitch
        .checked_mul(height)
        .filter(|&n| n <= options.max_samples)
        .ok_or_else(limit)?;
    let mut samples = Vec::new();
    samples.try_reserve_exact(length).map_err(|_| limit())?;
    samples.resize(length, 0);
    Ok(LoadedImage {
        width,
        height,
        pitch,
        color,
        precision: bits,
        samples,
        density: None,
    })
}

fn pack_pixel(rgb: [u16; 3], alpha: u16, maximum: u16, color: ColorSpace, out: &mut [u16]) {
    if color == ColorSpace::Gray {
        out[0] = rgb[0];
    } else if color == ColorSpace::Cmyk {
        let max = f64::from(maximum);
        let cmy = rgb.map(|sample| 1.0 - f64::from(sample) / max);
        let k = cmy[0].min(cmy[1]).min(cmy[2]);
        for (out, value) in out.iter_mut().zip(cmy) {
            let value = if k == 1.0 {
                0.0
            } else {
                (value - k) / (1.0 - k)
            };
            *out = (max - value * max + 0.5) as u16;
        }
        out[3] = (max - k * max + 0.5) as u16;
    } else {
        let (order, _) = color.rgb_layout().unwrap();
        let extra = if matches!(
            color,
            ColorSpace::Rgbx | ColorSpace::Bgrx | ColorSpace::Xbgr | ColorSpace::Xrgb
        ) {
            0
        } else {
            alpha
        };
        let values = [rgb[0], rgb[1], rgb[2], extra];
        for (out, index) in out.iter_mut().zip(order) {
            *out = values[index];
        }
    }
}

fn unpack_pixel<T: Copy + Into<u16>>(samples: &[T], color: ColorSpace, maximum: u16) -> [u16; 3] {
    match color {
        ColorSpace::Gray => [samples[0].into(); 3],
        ColorSpace::Cmyk => std::array::from_fn(|i| {
            let numerator = u64::from(samples[i].into()) * u64::from(samples[3].into());
            ((numerator + u64::from(maximum / 2)) / u64::from(maximum)) as u16
        }),
        _ => {
            let (order, _) = color.rgb_input_layout().unwrap();
            std::array::from_fn(|i| samples[order[i]].into())
        }
    }
}

fn row_index(row: usize, height: usize, invert: bool) -> usize {
    if invert {
        height - row - 1
    } else {
        row
    }
}

/// Load an uncompressed Windows/OS2 BMP or a text or binary PPM/PGM image.
/// The file signature determines the format.
pub fn load_image(bytes: &[u8], options: ImageLoadOptions) -> Result<LoadedImage> {
    match bytes.first() {
        Some(b'P') => load_netpbm(bytes, options),
        Some(b'B') if options.precision == ImagePrecision::Bits8 => load_bmp(bytes, options),
        Some(b'B') => Err(invalid(ErrorKind::UnsupportedPrecision)),
        _ => Err(invalid(ErrorKind::UnsupportedProcess)),
    }
}

fn next_char(input: &mut &[u8]) -> Option<u8> {
    let (ch, rest) = input.split_first()?;
    *input = rest;
    if *ch != b'#' {
        return Some(*ch);
    }
    let newline = input.iter().position(|&b| b == b'\n')?;
    *input = &input[newline + 1..];
    Some(b'\n')
}

fn netpbm_integer(input: &mut &[u8], maximum: u32) -> Result<u32> {
    let first = loop {
        let ch = next_char(input).ok_or_else(|| invalid(ErrorKind::Truncated))?;
        if !matches!(ch, b' ' | b'\t' | b'\r' | b'\n') {
            break ch;
        }
    };
    if !first.is_ascii_digit() {
        return Err(malformed());
    }
    let mut value = u32::from(first - b'0');
    while let Some(ch @ b'0'..=b'9') = next_char(input) {
        value = value * 10 + u32::from(ch - b'0');
        if value > maximum {
            return Err(malformed());
        }
    }
    Ok(value)
}

fn load_netpbm(bytes: &[u8], options: ImageLoadOptions) -> Result<LoadedImage> {
    let (gray, binary) = match bytes.get(1) {
        Some(b'2') => (true, false),
        Some(b'3') => (false, false),
        Some(b'5') => (true, true),
        Some(b'6') => (false, true),
        _ => return Err(malformed()),
    };
    let mut input = &bytes[2..];
    let width = netpbm_integer(&mut input, 65535)? as usize;
    let height = netpbm_integer(&mut input, 65535)? as usize;
    let maximum = netpbm_integer(&mut input, 65535)?;
    if maximum == 0 {
        return Err(malformed());
    }
    let color = match (gray, options.color) {
        (true, ColorSpace::Default | ColorSpace::Rgb) => ColorSpace::Gray,
        (false, ColorSpace::Default) => ColorSpace::ExtRgb,
        (false, ColorSpace::Gray) => return Err(bad_color()),
        (_, color) => color,
    };
    let bits = options.precision.sample_bits(options.sample_bits);
    let mut image = storage(width, height, color, bits, options)?;
    let destination_max = (1u32 << bits) - 1;
    let mut next_sample = || {
        let sample = if !binary {
            netpbm_integer(&mut input, maximum)?
        } else if maximum > 255 {
            let (sample, rest) = input
                .split_first_chunk::<2>()
                .ok_or_else(|| invalid(ErrorKind::Truncated))?;
            input = rest;
            u32::from(u16::from_be_bytes(*sample))
        } else {
            let (&sample, rest) = input
                .split_first()
                .ok_or_else(|| invalid(ErrorKind::Truncated))?;
            input = rest;
            u32::from(sample)
        };
        if sample > maximum {
            if binary && maximum <= 255 {
                return Ok(0);
            }
            return Err(malformed());
        }
        Ok(((sample * destination_max + maximum / 2) / maximum) as u16)
    };
    let n = channels(color)?;
    for row in 0..height {
        let start = row_index(row, height, options.bottom_up) * image.pitch;
        for dst in image.samples[start..start + width * n].chunks_exact_mut(n) {
            let first = next_sample()?;
            let rgb = if gray {
                [first; 3]
            } else {
                [first, next_sample()?, next_sample()?]
            };
            pack_pixel(
                rgb,
                destination_max as u16,
                destination_max as u16,
                color,
                dst,
            );
        }
    }
    Ok(image)
}

fn load_bmp(bytes: &[u8], options: ImageLoadOptions) -> Result<LoadedImage> {
    if !bytes.starts_with(b"BM") {
        return Err(malformed());
    }
    let word = |pos: usize| -> Result<u16> {
        Ok(u16::from_le_bytes(
            bytes
                .get(pos..pos + 2)
                .ok_or_else(malformed)?
                .try_into()
                .unwrap(),
        ))
    };
    let long = |pos: usize| -> Result<u32> {
        Ok(u32::from_le_bytes(
            bytes
                .get(pos..pos + 4)
                .ok_or_else(malformed)?
                .try_into()
                .unwrap(),
        ))
    };
    let offset = long(10)? as usize;
    let header = long(14)? as usize;
    let (width, height, planes, depth, entries, entry_size, density) = match header {
        12 => (
            u32::from(word(18)?),
            u32::from(word(20)?),
            word(22)?,
            word(24)?,
            256,
            3,
            None,
        ),
        40 | 64 => {
            if long(30)? != 0 {
                return Err(invalid(ErrorKind::UnsupportedProcess));
            }
            let [x, y] = [long(38)? as i32, long(42)? as i32];
            let density = (x >= 100 && y >= 100).then(|| JfifHeader {
                density_unit: 2,
                density: [(x / 100) as u16, (y / 100) as u16],
                ..JfifHeader::default()
            });
            let entries = long(46)?;
            (
                long(18)?,
                long(22)?,
                word(26)?,
                word(28)?,
                if (entries as i32) <= 0 {
                    256
                } else {
                    entries as usize
                },
                4,
                density,
            )
        }
        _ => return Err(malformed()),
    };
    let (width, height) = (width as usize, height as usize);
    if planes != 1 || !matches!(depth, 8 | 24 | 32) || offset < 14 + header {
        return Err(malformed());
    }
    let palette = if depth == 8 {
        if entries > 256 {
            return Err(malformed());
        }
        let end = 14 + header + entries * entry_size;
        if end > offset {
            return Err(malformed());
        }
        bytes.get(14 + header..end).ok_or_else(malformed)?
    } else {
        &[]
    };
    let gray = depth == 8
        && palette
            .chunks_exact(entry_size)
            .all(|e| e[0] == e[1] && e[1] == e[2]);
    let color = match (options.color, depth, gray) {
        (ColorSpace::Default | ColorSpace::Rgb, 8, true) => ColorSpace::Gray,
        (ColorSpace::Gray, _, false) => return Err(bad_color()),
        (ColorSpace::Default, 8, _) => ColorSpace::ExtRgb,
        (ColorSpace::Default, 24, _) => ColorSpace::Bgr,
        (ColorSpace::Default, 32, _) => ColorSpace::Bgra,
        (color, _, _) => color,
    };
    let mut image = storage(width, height, color, 8, options)?;
    image.density = density;
    let pixel_size = usize::from(depth / 8);
    let disk_pitch = (width * pixel_size).next_multiple_of(4);
    let length = disk_pitch
        .checked_mul(height)
        .and_then(|n| n.checked_add(offset))
        .ok_or_else(limit)?;
    let data = bytes
        .get(offset..length)
        .ok_or_else(|| invalid(ErrorKind::Truncated))?;
    let n = channels(color)?;
    for (row, file_row) in data.chunks_exact(disk_pitch).enumerate() {
        let start = row_index(row, height, !options.bottom_up) * image.pitch;
        let dst = &mut image.samples[start..start + width * n];
        for (src, dst) in file_row
            .chunks_exact(pixel_size)
            .zip(dst.chunks_exact_mut(n))
        {
            let pixel = if depth == 8 {
                let pos = usize::from(src[0]) * entry_size;
                palette.get(pos..pos + entry_size).ok_or_else(malformed)?
            } else {
                src
            };
            let rgb = [pixel[2], pixel[1], pixel[0]].map(u16::from);
            let alpha = if depth == 32 {
                u16::from(pixel[3])
            } else {
                255
            };
            pack_pixel(rgb, alpha, 255, color, dst);
            if depth == 32 && color == ColorSpace::Bgrx {
                dst[3] = alpha;
            }
        }
    }
    Ok(image)
}

/// Encode a packed raster as a Windows BMP or binary Netpbm image.
pub fn save_image<T: Copy + Into<u16>>(
    image: PackedImage<'_, T>,
    format: ImageFileFormat,
    options: ImageSaveOptions,
) -> Result<Vec<u8>> {
    let n = channels(image.color)?;
    let gray = image.color == ColorSpace::Gray;
    let width = image.width;
    let height = image.height;
    let bmp = format == ImageFileFormat::Bmp;
    if bmp && options.precision != ImagePrecision::Bits8 {
        return Err(invalid(ErrorKind::UnsupportedPrecision));
    }
    width
        .checked_mul(n)
        .and_then(|row| row.checked_mul(height))
        .ok_or_else(limit)?;
    let samples = image.pack(options.bottom_up != bmp)?;
    let bits = if bmp {
        8
    } else {
        options.precision.sample_bits(options.sample_bits)
    };
    let maximum = ((1u32 << bits) - 1) as u16;
    let word_samples = options.precision != ImagePrecision::Bits8;
    let row_bytes = width * if gray { 1 } else { 3 } * if word_samples { 2 } else { 1 };
    let stride = if bmp {
        row_bytes.next_multiple_of(4)
    } else {
        row_bytes
    };
    let mut bytes = if bmp {
        bmp_header(width, height, stride, gray, options.density)?
    } else {
        let variant = if gray { 5 } else { 6 };
        format!("P{variant}\n{width} {height}\n{maximum}\n").into_bytes()
    };
    let size = stride.checked_mul(height).ok_or_else(limit)?;
    bytes.try_reserve_exact(size).map_err(|_| limit())?;
    for row in samples.chunks_exact(width * n) {
        for pixel in row.chunks_exact(n) {
            let mut rgb = unpack_pixel(pixel, image.color, maximum);
            if bmp {
                rgb.reverse();
            }
            for sample in &rgb[..if gray { 1 } else { 3 }] {
                if word_samples {
                    bytes.extend_from_slice(&sample.to_be_bytes());
                } else {
                    bytes.push(*sample as u8);
                }
            }
        }
        bytes.extend(std::iter::repeat_n(0, stride - row_bytes));
    }
    Ok(bytes)
}

fn bmp_header(
    width: usize,
    height: usize,
    stride: usize,
    gray: bool,
    density: JfifHeader,
) -> Result<Vec<u8>> {
    let header = if gray { 1078 } else { 54 };
    let length = stride
        .checked_mul(height)
        .and_then(|n| n.checked_add(header))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(limit)?;
    let mut bytes = vec![0; header];
    bytes[..2].copy_from_slice(b"BM");
    for (offset, value) in [
        (2, length),
        (10, header as u32),
        (14, 40),
        (18, width as u32),
        (22, height as u32),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bytes[26] = 1;
    bytes[28] = if gray { 8 } else { 24 };
    if density.density_unit == 2 {
        for (i, value) in density.density.into_iter().enumerate() {
            let position = 38 + i * 4;
            bytes[position..position + 4].copy_from_slice(&(u32::from(value) * 100).to_le_bytes());
        }
    }
    if gray {
        bytes[47] = 1;
        for (i, entry) in bytes[54..].as_chunks_mut::<4>().0.iter_mut().enumerate() {
            entry[..3].fill(i as u8);
        }
    }
    Ok(bytes)
}

pub fn read_image(path: impl AsRef<Path>, options: ImageLoadOptions) -> io::Result<LoadedImage> {
    load_image(&std::fs::read(path)?, options)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub fn write_image<T: Copy + Into<u16>>(
    path: impl AsRef<Path>,
    image: PackedImage<'_, T>,
    format: ImageFileFormat,
    options: ImageSaveOptions,
) -> io::Result<()> {
    let bytes = save_image(image, format, options)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    std::fs::write(path, bytes)
}
