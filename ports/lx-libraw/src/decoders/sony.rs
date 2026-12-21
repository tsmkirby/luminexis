// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's TIFF dispatch and Sony RAW loaders.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::dng::lossless_jpeg::Image;
use super::Sensor;
use crate::tiff::{image_directories, Order, TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

mod process;
mod sr2;
mod srf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decoder {
    Arw,
    Arw2,
    Unpacked,
    LosslessJpeg,
    Ycbcr,
    Arq,
    Srf,
}

impl Decoder {
    pub fn libraw_name(self) -> &'static str {
        match self {
            Self::Arw => "sony_arw_load_raw()",
            Self::Arw2 => "sony_arw2_load_raw()",
            Self::Unpacked => "unpacked_load_raw()",
            Self::LosslessJpeg => "sony_ljpeg_load_raw()",
            Self::Ycbcr => "sony_ycbcr_load_raw()",
            Self::Arq => "sony_arq_load_raw()",
            Self::Srf => "sony_load_raw()",
        }
    }
}

struct Tiles<'a> {
    width: usize,
    height: usize,
    offsets: TiffTag<'a>,
    sizes: TiffTag<'a>,
}

/// Default-shot Sony TIFF sensor decoding, including Sony-based Hasselblad ARW.
pub struct Sony<'a> {
    pub width: usize,
    pub height: usize,
    pub decoder: Decoder,
    data: &'a [u8],
    offset: usize,
    order: Order,
    curve: Option<[u16; 4096]>,
    tiles: Option<Tiles<'a>>,
    model: &'a [u8],
    precision: usize,
    pattern: Option<TiffTag<'a>>,
    black: Option<TiffTag<'a>>,
    as_shot: Option<TiffTag<'a>>,
    white: Option<usize>,
    private_ifd: Option<usize>,
}

fn tag<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|entry| entry.id == id).copied()
}

fn number(tags: &[TiffTag<'_>], id: u16) -> Option<usize> {
    tag(tags, id)?.unsigned(0)
}

impl<'a> Sony<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Error> {
        let (mut order, first) = TiffDirectory::header(data)?;
        let directories = image_directories(data, order, first)?;
        let mut sony = false;
        let mut best_precision = 0;
        let mut best_rank = 0;
        let mut raw = None;
        let mut curve = None;
        let mut model = &[][..];
        let mut black = None;
        let mut as_shot = None;
        let mut white = None;
        let mut private_ifd = None;
        for (index, directory) in directories.iter().enumerate() {
            let tags = directory.tags().collect::<Result<Vec<_>, _>>()?;
            if index == 0 {
                let make = tag(&tags, 271).ok_or(UnsupportedFormat)?.bytes;
                sony = make
                    .get(..4)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"Sony"));
                let sony_hasselblad = make
                    .get(..10)
                    .is_some_and(|s| s.eq_ignore_ascii_case(b"Hasselblad"))
                    && tag(&tags, 272).is_some_and(|model| {
                        let name = model
                            .bytes
                            .split(|&byte| byte == 0)
                            .next()
                            .unwrap_or_default();
                        matches!(name, b"Lunar" | b"Stellar" | b"HV" | b"Lusso")
                    });
                if !sony && !sony_hasselblad {
                    return Err(UnsupportedFormat);
                }
                model = tag(&tags, 272)
                    .and_then(|entry| entry.bytes.split(|&byte| byte == 0).next())
                    .unwrap_or_default()
                    .trim_ascii_end();
            }
            if tag(&tags, 50706).is_some() {
                return Err(UnsupportedFormat);
            }
            if let Some(entry) = tag(&tags, 0x7010) {
                curve = Some(sony_curve(entry)?);
            }
            black = tag(&tags, 0x7310).or(black);
            as_shot = tag(&tags, 0x7313).or(as_shot);
            white = number(&tags, 50717).or(white);
            private_ifd = tag(&tags, 0xc634)
                .and_then(|tag| tag.long(0))
                .map(|offset| offset as usize)
                .or(private_ifd);
            let width = number(&tags, 256).unwrap_or(0);
            let height = number(&tags, 257).unwrap_or(0);
            let mut precision = number(&tags, 258).unwrap_or(0);
            let compression = number(&tags, 259).unwrap_or(0);
            let samples = number(&tags, 277)
                .or_else(|| tag(&tags, 258).map(|entry| entry.count & 7))
                .unwrap_or(0);
            let photometric = number(&tags, 262).unwrap_or(0);
            if sony && samples == 1 && precision > 33 {
                precision = number(&tags, 50717)
                    .filter(|&white| white > 0)
                    .map_or(14, |white| (usize::BITS - white.leading_zeros()) as usize);
            }
            if !(1..=65535).contains(&width)
                || !(1..=65535).contains(&height)
                || precision > 32
                || samples > 12
                || (compression == 6 && samples == 3 && !(sony && precision >= 12))
                || (sony
                    && precision == 8
                    && photometric == 6
                    && compression == 7
                    && samples == 3
                    && number(&tags, 254) == Some(1))
                || (photometric == 2 && samples > 3 && tag(&tags, 338).is_some())
            {
                continue;
            }
            let area = (width * height) as u32;
            let rank = if best_precision == 0 {
                area
            } else {
                area.wrapping_mul(precision as u32)
            };
            if rank > best_rank {
                best_precision = precision;
                best_rank = area.wrapping_mul(precision.max(1) as u32);
                raw = Some((
                    width,
                    height,
                    precision,
                    compression,
                    samples,
                    photometric,
                    tags,
                ));
            }
        }
        let (width, mut height, precision, compression, samples, photometric, tags) =
            raw.ok_or(UnsupportedFormat)?;
        let area = width * height;
        let bytes = number(&tags, 279).unwrap_or(0);
        let decoder = match (compression, samples, photometric) {
            _ if sony && model == b"DSC-F828" && width == 3360 => Decoder::Srf,
            (32767, 1, _) if bytes == area => Decoder::Arw2,
            (0 | 1 | 32767, 1, _) if sony && bytes == area * 2 => Decoder::Unpacked,
            (32767, 1, _) if bytes as u64 * 8 != area as u64 * precision as u64 => {
                height += 8;
                Decoder::Arw
            }
            (0 | 1, 4, _) if sony && bytes == area * 8 => Decoder::Arq,
            (6 | 7, 1, 32803) if sony => Decoder::LosslessJpeg,
            (6 | 7, 3, 6) if sony && precision >= 12 => Decoder::Ycbcr,
            _ => return Err(UnsupportedFormat),
        };
        if width == 3984 {
            order = Order::Big;
        }
        let offset = if decoder == Decoder::Srf {
            862144
        } else {
            number(&tags, 324)
                .or_else(|| number(&tags, 273))
                .ok_or(InvalidRawImage)?
        };
        let tiles = match tag(&tags, 324) {
            Some(offsets) if offsets.count > 1 => {
                let tile_width = number(&tags, 322)
                    .filter(|&n| n != 0 && n <= width)
                    .ok_or(InvalidRawImage)?;
                let tile_height = number(&tags, 323)
                    .filter(|&n| n != 0 && n <= height)
                    .ok_or(InvalidRawImage)?;
                let sizes = tag(&tags, 325).ok_or(InvalidRawImage)?;
                let count = width.div_ceil(tile_width) * height.div_ceil(tile_height);
                if count > 1024 || sizes.count != count || offsets.count != count {
                    return Err(InvalidRawImage);
                }
                Some(Tiles {
                    width: tile_width,
                    height: tile_height,
                    offsets,
                    sizes,
                })
            }
            _ => None,
        };
        let pixel_bytes = if matches!(decoder, Decoder::Arq | Decoder::Ycbcr) {
            8
        } else {
            2
        };
        if !(22..=64000).contains(&width)
            || !(22..=64000).contains(&height)
            || (width as u64 * height as u64 * pixel_bytes) > 2048 * 1024 * 1024
        {
            return Err(InvalidRawImage);
        }
        Ok(Self {
            width,
            height,
            decoder,
            data,
            offset,
            order,
            curve,
            tiles,
            model,
            precision,
            pattern: tag(&tags, 33422),
            black,
            as_shot,
            white,
            private_ifd,
        })
    }

    pub fn unpack_with_workers(&self, workers: usize) -> Result<Sensor, Error> {
        let area = self.width * self.height;
        let payload = self.data.get(self.offset..).ok_or(InvalidRawImage)?;
        let mosaic = match self.decoder {
            Decoder::Srf => self.unpack_srf(payload)?,
            Decoder::Arw => unpack_arw(payload, self.width, self.height)?,
            Decoder::Arw2 => self.unpack_arw2(payload, workers)?,
            Decoder::Unpacked => payload
                .get(..area * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .map(|word| self.order.u16(word))
                .collect(),
            Decoder::Arq => {
                let pixels = payload
                    .get(..area * 8)
                    .ok_or(InvalidRawImage)?
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|word| [0, 2, 6, 4].map(|index| self.order.u16(&word[index..])))
                    .collect();
                return Ok(Sensor::Color4(pixels));
            }
            Decoder::LosslessJpeg => {
                let mut mosaic = vec![0; area];
                self.visit_tiles(&mut mosaic, workers, |band, input, x, width, _| {
                    let mut jpeg = Image::open(input, 0)?;
                    if jpeg.components() != 4 {
                        return Err(UnsupportedFormat);
                    }
                    for rows in band.chunks_exact_mut(self.width * 2) {
                        let Some(samples) = jpeg.next_row()? else {
                            break;
                        };
                        for (col, &[a, b, c, d]) in (x..self.width.min(x + width) - 1)
                            .step_by(2)
                            .zip(samples.as_chunks::<4>().0)
                        {
                            rows[col..col + 2].copy_from_slice(&[a, b]);
                            rows[col + self.width..col + self.width + 2].copy_from_slice(&[c, d]);
                        }
                    }
                    Ok(())
                })?;
                mosaic
            }
            Decoder::Ycbcr => {
                if self.tiles.is_none() {
                    return Err(InvalidRawImage);
                }
                let mut pixels = vec![[0; 4]; area];
                self.visit_tiles(&mut pixels, workers, |band, input, x, width, height| {
                    let ycc = Image::sony_ycc(input, width, height)?;
                    for (row, source) in band
                        .chunks_exact_mut(self.width)
                        .zip(ycc.chunks_exact(width))
                    {
                        for (dest, &[luma, cb, cr]) in
                            row[x..(x + width).min(self.width)].iter_mut().zip(source)
                        {
                            let y = f32::from(luma);
                            let cb = f32::from(cb) - 16383.0;
                            let cr = f32::from(cr) - 16383.0;
                            let rgb = [
                                y + 1.40200 * cr,
                                // The shipped fast-math object sums both chroma terms first.
                                y - (0.34414 * cb + 0.71414 * cr),
                                y + 1.77200 * cb,
                            ];
                            dest[..3].copy_from_slice(
                                &rgb.map(|value| value.clamp(0.0, 65535.0) as u16),
                            );
                        }
                    }
                    Ok(())
                })?;
                return Ok(Sensor::Color4(pixels));
            }
        };
        Ok(Sensor::Mosaic(mosaic))
    }

    fn visit_tiles<T: Send>(
        &self,
        output: &mut [T],
        workers: usize,
        decode: impl Fn(&mut [T], &[u8], usize, usize, usize) -> Result<(), Error> + Sync,
    ) -> Result<(), Error> {
        let Some(tiles) = &self.tiles else {
            return decode(
                output,
                &self.data[self.offset..],
                0,
                self.width,
                self.height,
            );
        };
        let across = self.width.div_ceil(tiles.width);
        let band_len = self.width * tiles.height;
        let decode_band = |y, band: &mut [T]| -> Result<(), Error> {
            for (column, x) in (0..self.width).step_by(tiles.width).enumerate() {
                let index = y * across + column;
                let offset = tiles.offsets.unsigned(index).ok_or(InvalidRawImage)?;
                let size = tiles.sizes.unsigned(index).ok_or(InvalidRawImage)?;
                let input = self
                    .data
                    .get(offset..)
                    .and_then(|bytes| bytes.get(..size))
                    .ok_or(InvalidRawImage)?;
                decode(band, input, x, tiles.width, tiles.height)?;
            }
            Ok(())
        };
        let workers = workers.clamp(1, self.height.div_ceil(tiles.height));
        if workers == 1 {
            for (y, band) in output.chunks_mut(band_len).enumerate() {
                decode_band(y, band)?;
            }
        } else {
            let mut assignments: Vec<Vec<_>> = (0..workers).map(|_| Vec::new()).collect();
            for (y, band) in output.chunks_mut(band_len).enumerate() {
                assignments[y % workers].push((y, band));
            }
            std::thread::scope(|scope| {
                let decode_band = &decode_band;
                let handles: Vec<_> = assignments
                    .into_iter()
                    .map(|bands| {
                        scope.spawn(move || {
                            for (y, band) in bands {
                                decode_band(y, band)?;
                            }
                            Ok::<(), Error>(())
                        })
                    })
                    .collect();
                for handle in handles {
                    handle.join().map_err(|_| InvalidRawImage)??;
                }
                Ok::<(), Error>(())
            })?;
        }
        Ok(())
    }

    fn unpack_arw2(&self, data: &[u8], workers: usize) -> Result<Vec<u16>, Error> {
        let mut pixels = vec![0; self.width * self.height];
        let data = data.get(..pixels.len()).ok_or(InvalidRawImage)?;
        let decode = |input: &[u8], output: &mut [u16]| {
            for (source, row) in input
                .chunks_exact(self.width)
                .zip(output.chunks_exact_mut(self.width))
            {
                self.decode_arw2_row(source, row);
            }
        };
        let workers = workers.clamp(1, self.height);
        if workers == 1 {
            decode(data, &mut pixels);
        } else {
            let chunk = self.width * self.height.div_ceil(workers);
            std::thread::scope(|scope| {
                for (input, output) in data.chunks(chunk).zip(pixels.chunks_mut(chunk)) {
                    scope.spawn(move || decode(input, output));
                }
            });
        }
        Ok(pixels)
    }

    fn decode_arw2_row(&self, source: &[u8], row: &mut [u16]) {
        let mut col = 0;
        for (index, &block) in source.as_chunks::<16>().0.iter().enumerate() {
            if col + 30 >= self.width {
                break;
            }
            let bits = u128::from_le_bytes(block);
            let header = bits as u32;
            let max = (header & 2047) as u16;
            let min = ((header >> 11) & 2047) as u16;
            let imax = ((header >> 22) & 15) as usize;
            let imin = ((header >> 26) & 15) as usize;
            let shift = 9u32.saturating_sub(max.saturating_sub(min).leading_zeros());
            let mut deltas = bits >> 30;
            for i in 0..16 {
                let value = if i == imax {
                    max
                } else if i == imin {
                    min
                } else {
                    // Identical extrema indices consume one additional delta.
                    let delta = if imax == imin && i == 15 && imax != 15 {
                        u16::from(source.get(index * 16 + 16).copied().unwrap_or_default()) & 127
                    } else {
                        deltas as u16 & 127
                    };
                    deltas >>= 7;
                    ((delta << shift) + min).min(2047)
                };
                let value = value << 1;
                row[col + i * 2] = self
                    .curve
                    .as_ref()
                    .map_or(value, |lut| lut[usize::from(value)]);
            }
            col += if col & 1 == 0 { 1 } else { 31 };
        }
    }
}

fn sony_curve(tag: TiffTag<'_>) -> Result<[u16; 4096], Error> {
    let mut limit = [0usize, 0, 0, 0, 0, 4095];
    for index in 0..4 {
        limit[index + 1] = usize::from(tag.word(index).ok_or(InvalidRawImage)? >> 2 & 4095);
    }
    let mut curve = std::array::from_fn(|i| i as u16);
    for (shift, range) in limit.windows(2).enumerate() {
        for index in range[0] + 1..=range[1] {
            curve[index] = curve[index - 1] + (1 << shift);
        }
    }
    Ok(curve)
}

fn unpack_arw(data: &[u8], width: usize, height: usize) -> Result<Vec<u16>, Error> {
    const CODES: [(usize, u8); 18] = [
        (15, 17),
        (15, 16),
        (14, 15),
        (13, 14),
        (12, 13),
        (11, 12),
        (10, 11),
        (9, 10),
        (8, 9),
        (7, 8),
        (6, 7),
        (5, 6),
        (4, 5),
        (3, 4),
        (3, 3),
        (3, 0),
        (2, 2),
        (2, 1),
    ];
    let mut lookup = vec![(0, 0); 1 << 15];
    let mut start = 0;
    for (len, category) in CODES {
        let end = start + (1 << (15 - len));
        lookup[start..end].fill((len, category));
        start = end;
    }
    let mut mosaic = vec![0; width * height];
    let mut input = data.iter().copied();
    let (mut bits, mut buffered) = (0u32, 0usize);
    let mut sum = 0i32;
    for col in (0..width).rev() {
        for row in (0..height).step_by(2).chain((1..height).step_by(2)) {
            while buffered < 15 {
                bits = (bits << 8) | u32::from(input.next().ok_or(InvalidRawImage)?);
                buffered += 8;
            }
            let (length, category) = lookup[((bits >> (buffered - 15)) & 32767) as usize];
            buffered -= length;
            let diff = match category {
                0 => 0,
                16 => -32768,
                n => {
                    let n = usize::from(n);
                    while buffered < n {
                        bits = (bits << 8) | u32::from(input.next().ok_or(InvalidRawImage)?);
                        buffered += 8;
                    }
                    buffered -= n;
                    let mask = (1 << n) - 1;
                    let value = ((bits >> buffered) as i32) & mask;
                    if value <= mask / 2 {
                        value - mask
                    } else {
                        value
                    }
                }
            };
            sum += diff;
            if !(0..4096).contains(&sum) {
                return Err(InvalidRawImage);
            }
            mosaic[row * width + col] = sum as u16;
        }
    }
    Ok(mosaic)
}
