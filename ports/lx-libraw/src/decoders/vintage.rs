// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/{identify,misc_parsers}.cpp and
// src/decoders/{decoders_dcraw,decoders_libraw_dcrdefs,generic}.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::smal::Smal;
use crate::tiff::{Order, TiffDirectory};
use crate::Error::{self, InvalidRawImage};

mod quicktake;

#[derive(Clone, Copy)]
enum Loader {
    Bytes,
    Words,
    Rollei,
    QuickTake100,
    KodakRadc,
    MinoltaRd175,
    Nokia { reverse_words: bool },
    Broadcom { stride: usize },
    Smal(Smal),
}

/// Sensor raster in a standalone non-TIFF camera container.
pub struct Vintage<'a> {
    pub width: usize,
    pub height: usize,
    stream: &'a [u8],
    loader: Loader,
}

impl<'a> Vintage<'a> {
    pub fn identify(data: &'a [u8], shot: u32) -> Result<Option<Self>, Error> {
        if data.starts_with(b"CI") {
            Self::cine(data, shot).map(Some)
        } else if data.starts_with(b"qktk\0") {
            let [width, height, offset] = quicktake::identify(data)?;
            Self::new(data, offset, width, height, Loader::QuickTake100).map(Some)
        } else if data.starts_with(b"qktn\0") {
            let [width, height, offset] = quicktake::identify(data)?;
            Self::new(data, offset, width, height, Loader::KodakRadc).map(Some)
        } else if data.starts_with(b"PXN\0") {
            Self::new(data, 3632, 768, 512, Loader::KodakRadc).map(Some)
        } else if data.starts_with(b"DSC-Image") {
            Self::rollei(data).map(Some)
        } else if data.starts_with(b"NOKIARAW") || data.starts_with(b"\0\x01\0\x01\0@") {
            Self::nokia(data).map(Some)
        } else if data.starts_with(b"\xff\xd8") {
            Self::broadcom(data)
        } else if let Some((smal, width, height)) = Smal::identify(data) {
            Self::new(data, 0, width, height, Loader::Smal(smal)).map(Some)
        } else if data.len() == 1_138_688 && TiffDirectory::header(data).is_err() {
            Self::new(data, 513, 1534, 986, Loader::MinoltaRd175).map(Some)
        } else {
            Ok(None)
        }
    }

    fn new(
        data: &'a [u8],
        offset: usize,
        width: usize,
        height: usize,
        loader: Loader,
    ) -> Result<Self, Error> {
        if !(22..=64000).contains(&width) || !(22..=64000).contains(&height) {
            return Err(InvalidRawImage);
        }
        let stream = data.get(offset..).ok_or(InvalidRawImage)?;
        Ok(Self {
            width,
            height,
            stream,
            loader,
        })
    }

    fn cine(data: &'a [u8], shot: u32) -> Result<Self, Error> {
        let header = data.first_chunk::<44>().ok_or(InvalidRawImage)?;
        let order = Order::Little;
        let frames = order.u32(&header[20..]);
        if order.u16(&header[4..]) != 2 || frames == 0 {
            return Err(Error::UnsupportedFormat);
        }
        let bitmap = order.u32(&header[24..]) as usize;
        let setup = order.u32(&header[28..]) as usize;
        let indices = order.u32(&header[32..]) as usize;
        let info = data
            .get(bitmap..)
            .and_then(|x| x.first_chunk::<16>())
            .ok_or(InvalidRawImage)?;
        let camera = data
            .get(setup..)
            .and_then(|x| x.first_chunk::<816>())
            .ok_or(InvalidRawImage)?;
        if !matches!(order.u32(&camera[808..]) & 0xff_ffff, 3 | 4) {
            return Err(Error::UnsupportedFormat);
        }
        let loader = match order.u16(&info[14..]) {
            8 => Loader::Bytes,
            16 => Loader::Words,
            _ => return Err(Error::UnsupportedFormat),
        };
        let index = if shot < frames { shot as usize } else { 0 };
        let entry = data
            .get(indices..)
            .and_then(|x| x.get(index * 8..))
            .and_then(|x| x.first_chunk::<8>())
            .ok_or(InvalidRawImage)?;
        let offset = usize::try_from(u64::from_le_bytes(*entry))
            .ok()
            .and_then(|x| x.checked_add(8))
            .ok_or(InvalidRawImage)?;
        Self::new(
            data,
            offset,
            order.u32(&info[4..]) as usize,
            order.u32(&info[8..]) as usize,
            loader,
        )
    }

    fn rollei(data: &'a [u8]) -> Result<Self, Error> {
        let (mut width, mut height, mut preview, mut tw, mut th) = (0, 0, 0, 0, 0);
        for line in data.split(|&byte| byte == b'\n') {
            if line.starts_with(b"EOHD") {
                let offset = usize::checked_mul(tw, th)
                    .and_then(|pixels| pixels.checked_mul(2))
                    .and_then(|bytes| bytes.checked_add(preview))
                    .ok_or(InvalidRawImage)?;
                if width > 16383 || height > 16383 {
                    return Err(InvalidRawImage);
                }
                return Self::new(data, offset, width, height, Loader::Rollei);
            }
            let Some(separator) = line.iter().position(|&byte| byte == b'=') else {
                continue;
            };
            let field = match &line[..separator] {
                b"X  " => &mut width,
                b"Y  " => &mut height,
                b"HDR" => &mut preview,
                b"TX " => &mut tw,
                b"TY " => &mut th,
                _ => continue,
            };
            *field = std::str::from_utf8(&line[separator + 1..])
                .ok()
                .and_then(|value| value.trim().parse().ok())
                .ok_or(InvalidRawImage)?;
        }
        Err(InvalidRawImage)
    }

    fn nokia(data: &'a [u8]) -> Result<Self, Error> {
        if data.starts_with(b"NOKIARAW") {
            let header = data.get(300..312).ok_or(InvalidRawImage)?;
            let order = Order::Little;
            let offset = order.u32(header) as usize;
            let size = order.u32(&header[4..]) as usize;
            let width = usize::from(order.u16(&header[8..]));
            let height = usize::from(order.u16(&header[10..]));
            let count = width * height;
            if width == 0
                || height == 0
                || width > 16000
                || height > 16000
                || !(count..=2 * count).contains(&size)
            {
                return Err(InvalidRawImage);
            }
            let bits = size * 8 / count;
            let loader = match bits {
                8 => Loader::Bytes,
                10 => Loader::Nokia {
                    reverse_words: true,
                },
                _ => return Err(Error::UnsupportedFormat),
            };
            Self::new(data, offset, width, size / (width * bits / 8), loader)
        } else {
            let header = data.get(38..46).ok_or(InvalidRawImage)?;
            let order = Order::Big;
            Self::new(
                data,
                usize::from(order.u16(header)),
                usize::from(order.u16(&header[4..])),
                usize::from(order.u16(&header[6..])),
                Loader::Nokia {
                    reverse_words: false,
                },
            )
        }
    }

    fn broadcom(data: &'a [u8]) -> Result<Option<Self>, Error> {
        const TRAILERS: [usize; 2] = [0x9c_b600, 0x61_b800];
        let Some((base, trailer)) = TRAILERS.into_iter().find_map(|length| {
            let offset = data.len().checked_sub(length)?;
            let trailer = &data[offset..];
            trailer.starts_with(b"BRCM").then_some((offset, trailer))
        }) else {
            return Ok(None);
        };
        // The shipped fallback looks for a camera model in the JPEG's embedded TIFF.
        let mut segments = &data[2..base];
        while let Some((head, tail)) = segments.split_first_chunk::<4>() {
            if head[0] != 0xff || matches!(head[1], 0xda | 0xd9) {
                break;
            }
            let length = usize::from(Order::Big.u16(&head[2..]));
            let Some((payload, rest)) =
                length.checked_sub(2).and_then(|n| tail.split_at_checked(n))
            else {
                break;
            };
            if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                let (order, root) = TiffDirectory::header(tiff)?;
                let (directory, _) = TiffDirectory::at(tiff, order, root)?;
                for tag in directory.tags() {
                    let tag = tag?;
                    let correct_model = if trailer.len() == TRAILERS[0] {
                        tag.bytes.starts_with(b"RP_imx219")
                    } else {
                        tag.bytes.starts_with(b"ov5647") || tag.bytes.starts_with(b"RP_OV5647")
                    };
                    if tag.id == 272 && correct_model {
                        let header = &trailer[0xd0..];
                        let width = usize::from(Order::Little.u16(header));
                        let height = usize::from(Order::Little.u16(&header[2..]));
                        let padding = usize::from(Order::Little.u16(&header[4..]));
                        let stride = ((width + padding) * 5).div_ceil(4).next_multiple_of(32);
                        return Self::new(
                            trailer,
                            0x8000,
                            width,
                            height,
                            Loader::Broadcom { stride },
                        )
                        .map(Some);
                    }
                }
            }
            segments = rest;
        }
        Ok(None)
    }

    pub fn decoder_name(&self) -> &'static str {
        match self.loader {
            Loader::Bytes => "eight_bit_load_raw()",
            Loader::Words => "unpacked_load_raw()",
            Loader::Rollei => "rollei_load_raw()",
            Loader::QuickTake100 => "quicktake_100_load_raw()",
            Loader::KodakRadc => "kodak_radc_load_raw()",
            Loader::MinoltaRd175 => "minolta_rd175_load_raw()",
            Loader::Nokia { .. } => "nokia_load_raw()",
            Loader::Broadcom { .. } => "broadcom_load_raw()",
            Loader::Smal(smal) => smal.decoder_name(),
        }
    }

    pub fn unpack(&self) -> Result<Vec<u16>, Error> {
        let count = self.width * self.height;
        match self.loader {
            Loader::Bytes => Ok(self
                .stream
                .get(..count)
                .ok_or(InvalidRawImage)?
                .iter()
                .copied()
                .map(u16::from)
                .collect()),
            Loader::Words => Ok(self
                .stream
                .get(..count * 2)
                .ok_or(InvalidRawImage)?
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect()),
            Loader::Rollei => self.unpack_rollei(count),
            Loader::QuickTake100 => quicktake::unpack(self.stream, self.width, self.height),
            Loader::KodakRadc => super::radc::unpack(self.stream, self.width, self.height, false),
            Loader::MinoltaRd175 => self.unpack_rd175(count),
            Loader::Nokia { reverse_words } => {
                self.unpack_raw10((self.width * 5 + 1) / 4, reverse_words)
            }
            Loader::Broadcom { stride } => self.unpack_raw10(stride, false),
            Loader::Smal(smal) => smal.unpack(self.stream, self.width, self.height),
        }
    }

    fn unpack_rd175(&self, count: usize) -> Result<Vec<u16>, Error> {
        let stream = self.stream.get(..1481 * 768).ok_or(InvalidRawImage)?;
        let mut output = vec![0; count];
        let width = self.width;
        for (index, input) in stream.as_chunks::<768>().0.iter().enumerate() {
            let mut bank = index / 82;
            let mut row = (index % 82) * 12 + if bank < 12 { bank | 1 } else { (bank - 12) * 2 };
            match index {
                1476 => row = 984,
                1477 | 1479 => continue,
                1478 => {
                    row = 985;
                    bank = 1;
                }
                1480 => row = 985,
                _ => {}
            }
            let at = |i| u16::from(input[i]);
            if bank < 12 && bank & 1 != 0 {
                for col in 0..1533 {
                    if col != 1 {
                        output[row * width + col] = if (col + 1) & 2 != 0 {
                            at(col / 2 - 1) + at(col / 2 + 1)
                        } else {
                            at(col / 2) << 1
                        };
                    }
                    row ^= 1;
                }
                output[row * width + 1] = at(1) << 1;
                output[row * width + 1533] = at(765) << 1;
            } else {
                for col in ((row & 1)..1534).step_by(2) {
                    output[row * width + col] = at(col / 2) << 1;
                }
            }
        }
        Ok(output)
    }

    fn unpack_rollei(&self, count: usize) -> Result<Vec<u16>, Error> {
        let mut pixels = vec![0; count];
        let (mut primary, mut secondary) = (0, count * 5 / 8);
        for block in self.stream.as_chunks::<10>().0 {
            let mut combined = 0u32;
            for &[high, low] in block.as_chunks::<2>().0 {
                if let Some(pixel) = pixels.get_mut(primary) {
                    *pixel = u16::from_be_bytes([high, low]) & 0x3ff;
                }
                primary += 1;
                combined = (combined << 6) | u32::from(high >> 2);
            }
            for shift in [20, 10, 0] {
                if let Some(pixel) = pixels.get_mut(secondary) {
                    *pixel = ((combined >> shift) & 0x3ff) as u16;
                }
                secondary += 1;
            }
            if secondary > self.width * (self.height + 7) {
                return Err(InvalidRawImage);
            }
        }
        Ok(pixels)
    }

    fn unpack_raw10(&self, stride: usize, reverse_words: bool) -> Result<Vec<u16>, Error> {
        let used = self.width.div_ceil(4) * 5;
        if used > stride || (reverse_words && !stride.is_multiple_of(4)) {
            return Err(InvalidRawImage);
        }
        let stream = self
            .stream
            .get(..stride * self.height)
            .ok_or(InvalidRawImage)?;
        let mut pixels = vec![0; self.width * self.height];
        let mut swapped = vec![0; stride];
        for (row, output) in stream
            .chunks_exact(stride)
            .zip(pixels.chunks_exact_mut(self.width))
        {
            let row = if reverse_words {
                let words = row.as_chunks::<4>().0;
                for (out, &[a, b, c, d]) in swapped.as_chunks_mut::<4>().0.iter_mut().zip(words) {
                    *out = [d, c, b, a];
                }
                &swapped
            } else {
                row
            };
            let packed = row[..used].as_chunks::<5>().0;
            let (groups, tail) = output.as_chunks_mut::<4>();
            for (out, block) in groups.iter_mut().zip(packed) {
                *out = unpack_raw10_group(block);
            }
            if !tail.is_empty() {
                tail.copy_from_slice(&unpack_raw10_group(&packed[groups.len()])[..tail.len()]);
            }
        }
        Ok(pixels)
    }
}

pub(super) fn unpack_raw10_group(&[a, b, c, d, low]: &[u8; 5]) -> [u16; 4] {
    [
        u16::from(a) << 2 | u16::from(low & 3),
        u16::from(b) << 2 | u16::from((low >> 2) & 3),
        u16::from(c) << 2 | u16::from((low >> 4) & 3),
        u16::from(d) << 2 | u16::from(low >> 6),
    ]
}
