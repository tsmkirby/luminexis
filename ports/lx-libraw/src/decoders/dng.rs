// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/tiff.cpp, src/metadata/identify.cpp and src/decoders/dng.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

pub(super) mod lossless_jpeg;
pub mod lossy_jpeg;
mod process;
pub mod uncompressed_float;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    Packed,
    LosslessJpeg,
}

/// Default single-frame, unsigned CFA DNG dispatch.
pub struct Dng<'a> {
    pub width: usize,
    pub height: usize,
    pub compression: Compression,
    data: &'a [u8],
    order: Order,
    precision: usize,
    samples: usize,
    version: u32,
    offsets: TiffTag<'a>,
    tile: Option<(usize, usize)>,
    curve: Option<TiffTag<'a>>,
    tags: Vec<TiffTag<'a>>,
    root_tags: Vec<TiffTag<'a>>,
}

impl<'a> Dng<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        Self::open_layout(data, false)
    }

    fn open_layout(data: &'a [u8], linear: bool) -> Result<Self, Error> {
        let Directory {
            order,
            version,
            tags,
            root_tags,
            root_curve,
            inherited_curve,
        } = select_directory(data)?;
        let tag = |id| tags.iter().rev().find(|tag| tag.id == id).copied();
        let integer = |id| tag(id).and_then(|tag| unsigned(tag, 0));
        let precision = integer(258).ok_or(UnsupportedFormat)?;
        let samples = integer(277).unwrap_or(1);
        let layout_supported = matches!(
            (linear, integer(262), samples),
            (false, Some(32803), 1) | (true, Some(34892), 3 | 4)
        );
        if !layout_supported
            || integer(284).unwrap_or(1) != 1
            || !matches!(integer(339).unwrap_or(0), 0 | 1)
            || !(1..=16).contains(&precision)
        {
            return Err(UnsupportedFormat);
        }
        let compression = match integer(259).unwrap_or(0) {
            0 | 1 => Compression::Packed,
            7 if !linear => Compression::LosslessJpeg,
            _ => return Err(UnsupportedFormat),
        };
        let offsets = tag(324).or(tag(273)).ok_or(InvalidRawImage)?;
        let tile = if offsets.id == 324 && offsets.count > 1 {
            let w = integer(322)
                .filter(|&value| value != 0)
                .ok_or(InvalidRawImage)?;
            let h = integer(323)
                .filter(|&value| value != 0)
                .ok_or(InvalidRawImage)?;
            Some((w, h))
        } else {
            None
        };
        Ok(Self {
            width: integer(256).ok_or(InvalidRawImage)?,
            height: integer(257).ok_or(InvalidRawImage)?,
            compression,
            data,
            order,
            precision,
            samples,
            version,
            offsets,
            tile,
            curve: tags
                .iter()
                .rev()
                .find(|tag| matches!(tag.id, 291 | 50712))
                .copied()
                .or(root_curve)
                .filter(|tag| tag.count != 0)
                .or(inherited_curve),
            tags,
            root_tags,
        })
    }

    /// Decode the DNG sensor plane and apply its linearization table.
    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        self.unpack_pixels::<1>().map(Vec::into_flattened)
    }

    fn unpack_pixels<const CHANNELS: usize>(&self) -> Result<Vec<[u16; CHANNELS]>, Error> {
        let (tile_width, tile_height) = self.tile.unwrap_or((self.width, self.height));
        let across = self.width.div_ceil(tile_width);
        let down = self.height.div_ceil(tile_height);
        let stride = tile_width
            .checked_mul(self.precision * self.samples)
            .ok_or(InvalidRawImage)?
            .div_ceil(8);
        if self.tile.is_some()
            && (across * down > self.offsets.count || tile_width > self.width * 2)
        {
            return Err(InvalidRawImage);
        }
        let area = self.width.checked_mul(self.height).ok_or(InvalidRawImage)?;
        if area > 2048 * 1024 * 1024 / (2 * CHANNELS) || area.div_ceil(8) > self.data.len() {
            return Err(InvalidRawImage);
        }
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(area)
            .map_err(|_| InvalidRawImage)?;
        pixels.resize(area, [0; CHANNELS]);
        for (index, (top, left)) in (0..self.height)
            .step_by(tile_height)
            .flat_map(|top| {
                (0..self.width)
                    .step_by(tile_width)
                    .map(move |left| (top, left))
            })
            .enumerate()
        {
            let offset = unsigned(self.offsets, index).ok_or(InvalidRawImage)?;
            let input = self.data.get(offset..).ok_or(InvalidRawImage)?;
            let columns = tile_width.min(self.width - left);
            match self.compression {
                Compression::Packed => {
                    let rows = tile_height.min(self.height - top);
                    let tile_bytes = rows.checked_mul(stride).ok_or(InvalidRawImage)?;
                    let input = input.get(..tile_bytes).ok_or(InvalidRawImage)?;
                    for (y, row) in input.chunks_exact(stride).enumerate() {
                        let start = (top + y) * self.width + left;
                        self.read_row(row, &mut pixels[start..start + columns]);
                    }
                }
                Compression::LosslessJpeg => {
                    let mut jpeg = lossless_jpeg::Image::open(input, self.version)?;
                    if jpeg.row_len() * jpeg.components() == self.width && jpeg.components() > 1 {
                        return Err(UnsupportedFormat);
                    }
                    let mut x = left;
                    let mut y = top;
                    while let Some(row) = jpeg.next_row()? {
                        for &sample in row {
                            if y < self.height {
                                pixels[y * self.width + x][0] = sample;
                            }
                            x += 1;
                            if x == left + columns {
                                x = left;
                                y += 1;
                            }
                        }
                    }
                }
            }
        }
        if let Some(curve) = self.curve.filter(|tag| tag.count != 0) {
            if curve.kind != 3 {
                return Err(InvalidRawImage);
            }
            let table: Vec<_> = (0..curve.count.min(65536))
                .map(|index| curve.unsigned_short(index).ok_or(InvalidRawImage))
                .collect::<Result<_, _>>()?;
            let last = table.len() - 1;
            for pixel in &mut pixels {
                for sample in &mut pixel[..self.samples] {
                    *sample = table[usize::from(*sample).min(last)];
                }
            }
        }
        Ok(pixels)
    }

    fn read_row<const CHANNELS: usize>(&self, row: &[u8], pixels: &mut [[u16; CHANNELS]]) {
        let samples = pixels
            .iter_mut()
            .flat_map(|pixel| &mut pixel[..self.samples]);
        if self.precision == 16 {
            for (sample, bytes) in samples.zip(row.as_chunks::<2>().0) {
                *sample = self.order.u16(bytes);
            }
            return;
        }
        let mut value = 0u32;
        let mut available = 0;
        let mut input = row.iter().copied();
        let mask = (1 << self.precision) - 1;
        for sample in samples {
            while available < self.precision {
                value = (value << 8) | u32::from(input.next().unwrap());
                available += 8;
            }
            available -= self.precision;
            *sample = ((value >> available) & mask) as u16;
        }
    }
}

/// Default-shot, packed unsigned LinearRaw DNG with three or four samples per pixel.
pub struct LinearDng<'a>(Dng<'a>);

impl<'a> LinearDng<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        Dng::open_layout(data, true).map(Self)
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.0.width, self.0.height)
    }

    /// Return the interleaved raster, with zero in unused fourth channels.
    pub fn unpack(&self) -> Result<Vec<[u16; 4]>, Error> {
        self.0.unpack_pixels::<4>()
    }
}

struct Directory<'a> {
    order: Order,
    version: u32,
    tags: Vec<TiffTag<'a>>,
    root_tags: Vec<TiffTag<'a>>,
    root_curve: Option<TiffTag<'a>>,
    inherited_curve: Option<TiffTag<'a>>,
}

fn select_directory(data: &[u8]) -> Result<Directory<'_>, Error> {
    let (order, first) = TiffDirectory::header(data)?;
    let directories = image_directories(data, order, first)?;
    let mut version = 0;
    let mut selected = None;
    let mut root_curve = None;
    let mut root_tags = Vec::new();
    let mut inherited_curve = None;
    for (index, directory) in directories.iter().enumerate() {
        let tags = directory.tags().collect::<Result<Vec<_>, _>>()?;
        let tag = |id| tags.iter().rev().find(|tag| tag.id == id).copied();
        let integer = |id| tag(id).and_then(|tag| unsigned(tag, 0));
        let width = integer(256).unwrap_or(0);
        let height = integer(257).unwrap_or(0);
        if let Some(bytes) = tag(50706).and_then(|tag| tag.bytes.first_chunk::<4>()) {
            version = u32::from_be_bytes(*bytes);
        }
        let curve = tags
            .iter()
            .rev()
            .find(|tag| matches!(tag.id, 291 | 50712))
            .copied();
        if index == 0 {
            root_curve = curve;
            root_tags.clone_from(&tags);
        }
        inherited_curve = curve.filter(|tag| tag.count != 0).or(inherited_curve);
        if selected.is_none()
            && (1..=65535).contains(&width)
            && (1..=65535).contains(&height)
            && integer(254).unwrap_or(0) == 0
            && matches!(integer(262), Some(32803 | 34892))
        {
            selected = Some(tags);
        }
    }
    let tags = selected.filter(|_| version != 0).ok_or(UnsupportedFormat)?;
    Ok(Directory {
        order,
        version,
        tags,
        root_tags,
        root_curve,
        inherited_curve,
    })
}

fn unsigned(tag: TiffTag<'_>, index: usize) -> Option<usize> {
    match tag.kind {
        3 => tag.unsigned_short(index).map(usize::from),
        4 | 13 if index < tag.count => tag.long(index).map(|value| value as usize),
        _ => None,
    }
}
