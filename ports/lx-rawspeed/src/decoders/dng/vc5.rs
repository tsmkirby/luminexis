// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed decompressors/VC5Decompressor.cpp.
// Copyright (C) 2018 Stefan Loffler and 2018-2019 Roman Lebedev.

use super::vc5_table::TABLE;
use crate::adt::{Point, Rectangle};
use crate::bitstreams::{BitOrder, BitPump};
use crate::codes::{Backend, CodeKind, CodeSymbol, DecodeMode, PrefixCode, PrefixDecoder};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::{ByteStream, Endianness};
use crate::lookup::SimpleLut;
use crate::metadata::CfaColor::{Blue, Green, Red};
use crate::Result;

#[derive(Clone, Copy)]
enum EncodedBand<'a> {
    Low(&'a [u8], u8),
    High(&'a [u8], i16),
}

struct Channel<'a> {
    bands: [Option<EncodedBand<'a>>; 10],
    prescale: [u16; 3],
}

impl Channel<'_> {
    fn new() -> Self {
        Self {
            bands: [None; 10],
            prescale: [0; 3],
        }
    }
}

fn require(valid: bool, message: &'static str) -> Result<()> {
    if valid {
        Ok(())
    } else {
        Err(decoder_error(message))
    }
}

fn parse<'a>(mut input: ByteStream<'a>, size: Point) -> Result<[Channel<'a>; 4]> {
    input.set_byte_order(Endianness::Big);
    require(
        input.get::<u32>()? == 0x56432d35,
        "not a valid VC-5 datablock",
    )?;
    let mut channels = std::array::from_fn(|_| Channel::new());
    let (mut channel, mut subband, mut precision, mut quantum) = (0, None, None, None);
    loop {
        let signed = input.get::<i16>()?;
        let value = input.get::<u16>()?;
        let optional = signed < 0;
        let tag = signed.unsigned_abs();
        match tag {
            0x000c => require(value == 4, "Bad VC-5 channel count")?,
            0x000e => require(value == 10, "Bad VC-5 subband count")?,
            0x0014 => require(i32::from(value) == size.x, "VC-5 image width mismatch")?,
            0x0015 => require(i32::from(value) == size.y, "VC-5 image height mismatch")?,
            0x0023 => {
                require((8..=16).contains(&value), "Invalid VC-5 lowpass precision")?;
                precision = Some(value as u8);
            }
            0x0030 => {
                require(value < 10, "Invalid VC-5 subband number")?;
                subband = Some(value as usize);
            }
            0x0035 => quantum = Some(value as i16),
            0x003e => {
                require(value < 4, "Invalid VC-5 channel number")?;
                channel = value as usize;
            }
            0x0054 => require(value == 4, "Unexpected VC-5 image format")?,
            0x0066 => require(value == 12, "Unexpected VC-5 bits per component")?,
            0x006a | 0x006b => require(value == 2, "Unexpected VC-5 pattern size")?,
            0x006c => require(value == 1, "Unexpected VC-5 components per sample")?,
            0x006d => {
                for (i, shift) in channels[channel].prescale.iter_mut().enumerate() {
                    *shift = (value >> (14 - 2 * i)) & 3;
                }
            }
            _ if tag & 0x6000 == 0x6000 => {
                let words = (u32::from(tag & 255) << 16) | u32::from(value);
                let bytes = input.get_bytes(4 * words)?;
                let band = subband
                    .take()
                    .ok_or_else(|| decoder_error("Missing VC-5 subband number"))?;
                let slot = &mut channels[channel].bands[band];
                require(slot.is_none(), "Duplicate VC-5 band")?;
                *slot = Some(if band == 0 {
                    let precision = precision
                        .take()
                        .ok_or_else(|| decoder_error("Missing VC-5 lowpass precision"))?;
                    EncodedBand::Low(bytes, precision)
                } else {
                    let quantum = quantum
                        .take()
                        .ok_or_else(|| decoder_error("Missing VC-5 quantization"))?;
                    EncodedBand::High(bytes, quantum)
                });
                if channels
                    .iter()
                    .all(|channel| channel.bands.iter().all(Option::is_some))
                {
                    return Ok(channels);
                }
            }
            _ if tag & 0x2000 != 0 => {}
            _ if optional => {
                if tag & 0x4000 != 0 {
                    input.skip(u32::from(value) * 4)?;
                }
            }
            _ => return Err(decoder_error("Unknown required VC-5 tag")),
        }
    }
}

fn prefix_decoder() -> Result<PrefixDecoder> {
    let symbols: Vec<_> = TABLE
        .iter()
        .map(|&(len, bits, _, _)| CodeSymbol { len, bits })
        .collect();
    let values: Vec<_> = TABLE
        .iter()
        .map(|&(_, _, count, value)| {
            let c = f64::from(value);
            let mag = (c + c * c * c * 768.0 / (255.0 * 255.0 * 255.0)) as u32;
            (mag << 9) | u32::from(count)
        })
        .collect();
    PrefixDecoder::new(
        PrefixCode::explicit(CodeKind::Vc5, &symbols, &values)?,
        DecodeMode::Value,
        Backend::Tree,
        true,
    )
}

struct Band {
    width: usize,
    height: usize,
    samples: Vec<i16>,
}

impl Band {
    fn get(&self, x: usize, y: usize) -> i32 {
        i32::from(self.samples[y * self.width + x])
    }

    fn decode(
        input: EncodedBand<'_>,
        width: usize,
        height: usize,
        prefix: &PrefixDecoder,
    ) -> Result<Self> {
        let area = width * height;
        let mut samples = Vec::new();
        match input {
            EncodedBand::Low(bytes, precision) => {
                let required = (area * usize::from(precision)).div_ceil(64) * 8;
                let bytes = bytes
                    .get(..required)
                    .ok_or_else(|| crate::Error::io("Short VC-5 lowpass band"))?;
                let mut bits = BitPump::new(bytes, BitOrder::Msb)?;
                samples.reserve_exact(area);
                for _ in 0..area {
                    samples.push(bits.get(precision)? as i16);
                }
            }
            EncodedBand::High(bytes, quantum) => {
                let mut bits = BitPump::new(bytes, BitOrder::Msb)?;
                let mut next = || -> Result<(i16, usize)> {
                    let code = prefix.decode(&mut bits)? as u32;
                    let count = (code & 511) as usize;
                    let mut value = (code >> 9) as i16;
                    if value != 0 && bits.get(1)? != 0 {
                        value = -value;
                    }
                    Ok((value, count))
                };
                while samples.len() < area {
                    let (value, count) = next()?;
                    require(
                        count != 0,
                        "Got EndOfBand marker while looking for next pixel",
                    )?;
                    require(count <= area - samples.len(), "Not all pixels consumed?")?;
                    let value = value.checked_mul(quantum).ok_or_else(|| {
                        decoder_error("Impossible RLV value given current quantum")
                    })?;
                    samples.resize(samples.len() + count, value);
                }
                require(next()? == (1, 0), "EndOfBand marker not found")?;
            }
        }
        Ok(Self {
            width,
            height,
            samples,
        })
    }
}

const FIRST: [[i32; 4]; 2] = [[1, 11, -4, 1], [-1, 5, 4, -1]];
const MIDDLE: [[i32; 4]; 2] = [[1, 1, 8, -1], [-1, -1, 8, 1]];
const LAST: [[i32; 4]; 2] = [[1, -1, 4, 5], [-1, 1, -4, 11]];

fn pair(
    high: i32,
    index: usize,
    extent: usize,
    low: impl Fn(usize) -> i32,
    shift: u32,
) -> [i32; 2] {
    let (coefficients, start) = if index == 0 {
        (FIRST, 0)
    } else if index + 1 == extent {
        (LAST, index - 2)
    } else {
        (MIDDLE, index - 1)
    };
    let [a, b, c] = [low(start), low(start + 1), low(start + 2)];
    coefficients.map(|[h, x, y, z]| ((h * high + ((x * a + y * b + z * c + 4) >> 3)) << shift) >> 1)
}

fn vertical(high: &Band, low: &Band) -> Band {
    let width = high.width;
    let height = high.height * 2;
    let mut samples = vec![0; width * height];
    for y in 0..high.height {
        for x in 0..width {
            let [a, b] = pair(high.get(x, y), y, high.height, |row| low.get(x, row), 0);
            samples[2 * y * width + x] = a as i16;
            samples[(2 * y + 1) * width + x] = b as i16;
        }
    }
    Band {
        width,
        height,
        samples,
    }
}

fn horizontal(high: &Band, low: &Band, shift: u32, final_level: bool) -> Band {
    let width = high.width * 2;
    let height = high.height;
    let mut samples = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..high.width {
            for value in pair(high.get(x, y), x, high.width, |col| low.get(col, y), shift) {
                samples.push(if final_level {
                    value.clamp(0, 16383)
                } else {
                    value
                } as i16);
            }
        }
    }
    Band {
        width,
        height,
        samples,
    }
}

fn reconstruct(channel: Channel<'_>, size: Point, prefix: &PrefixDecoder) -> Result<Band> {
    let width = size.x as usize;
    let height = size.y as usize;
    let bands = channel
        .bands
        .map(|band| band.expect("VC-5 parser requires every band"));
    let mut low = Band::decode(bands[0], width.div_ceil(16), height.div_ceil(16), prefix)?;
    for level in (0..3).rev() {
        let divisor = 1 << (level + 2);
        let (w, h) = (width.div_ceil(divisor), height.div_ceil(divisor));
        require(
            w >= 3 && h >= 3,
            "VC-5 wavelet too small for boundary filters",
        )?;
        let i = 1 + 3 * (2 - level);
        let high_low = Band::decode(bands[i + 1], w, h, prefix)?;
        let low_rows = vertical(&high_low, &low);
        let low_high = Band::decode(bands[i], w, h, prefix)?;
        let high_high = Band::decode(bands[i + 2], w, h, prefix)?;
        let high_rows = vertical(&high_high, &low_high);
        let shift = if channel.prescale[level] == 2 { 2 } else { 0 };
        low = horizontal(&high_rows, &low_rows, shift, level == 0);
    }
    Ok(low)
}

pub(super) fn decode(input: ByteStream<'_>, image: &mut RawImage, tile: Rectangle) -> Result<()> {
    let size = image.dimensions;
    require(
        image.cpp() == 1 && image.data_type() == RawImageType::U16,
        "Unexpected component count / data type",
    )?;
    require(
        size.x % 2 == 0 && size.y % 2 == 0,
        "VC-5 dimensions are not even",
    )?;
    require(
        image.cfa.size() == Point::new(2, 2),
        "Image has invalid CFA.",
    )?;
    let gbrg = match image.cfa.colors() {
        [Red, Green, Green, Blue] => false,
        [Green, Blue, Red, Green] => true,
        _ => return Err(decoder_error("Unexpected Bayer phase")),
    };
    let white = image.white_point.unwrap_or_default();
    require((1..=65535).contains(&white), "Bad VC-5 white level")?;
    let channels = parse(input, size)?;
    require(
        tile.position == Point::default() && tile.dimensions == size,
        "VC5Decompressor expects to fill the whole image, not some tile.",
    )?;
    let prefix = prefix_decoder()?;
    let mut bands = Vec::with_capacity(4);
    for channel in channels {
        bands.push(reconstruct(channel, size, &prefix)?);
    }
    let shift = (white as u16).leading_zeros();
    let lut = SimpleLut::new(12, |i, size| {
        let norm = i as f64 / (size as f64 - 1.0);
        ((65535.0 * ((113.0_f64.powf(norm) - 1.0) / 112.0)) as u16) >> shift
    })?;

    for y in 0..size.y as usize / 2 {
        for x in 0..size.x as usize / 2 {
            let gs = bands[0].get(x, y);
            let rg = bands[1].get(x, y) - 2048;
            let bg = bands[2].get(x, y) - 2048;
            let gd = bands[3].get(x, y) - 2048;
            let [r, g1, g2, b] = [gs + 2 * rg, gs + gd, gs - gd, gs + 2 * bg].map(|v| *lut.get(v));
            let (row0, row1) = if gbrg {
                ([g1, b], [r, g2])
            } else {
                ([r, g1], [g2, b])
            };
            image.u16_row_mut(2 * y, false)?[2 * x..2 * x + 2].copy_from_slice(&row0);
            image.u16_row_mut(2 * y + 1, false)?[2 * x..2 * x + 2].copy_from_slice(&row1);
        }
    }
    Ok(())
}
