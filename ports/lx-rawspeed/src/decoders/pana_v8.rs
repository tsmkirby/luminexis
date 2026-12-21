// SPDX-License-Identifier: LGPL-2.1-or-later
// Ported from RawSpeed decompressors/PanasonicV8Decompressor.cpp and Rw2Decoder.cpp.
// Copyright (C) 2022-2024 LibRaw LLC
// Copyright (C) 2024 Daniel Vogelbacher
// Copyright (C) 2025 Kolton Yager

use super::short;
use crate::adt::Point;
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::io::{Buffer, ByteStream, EndianValue};
use crate::tiff::{TiffIfd, TiffTag};
use crate::{Error, Result};

fn vector<T: EndianValue>(raw: &TiffIfd<'_>, tag: TiffTag) -> Result<Vec<T>> {
    let mut stream = raw.entry(tag)?.data();
    let count = stream.get::<u16>()?;
    stream.get_vec(count.into())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Tile {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

fn tiles(dim: Point, positions: &[u32], widths: &[u16], heights: &[u16]) -> Result<Vec<Tile>> {
    if !dim.has_positive_area() {
        return Err(decoder_error("Empty image requested"));
    }
    if dim.x % 2 != 0 || dim.y % 2 != 0 {
        return Err(decoder_error("Image size is not multiple of 2"));
    }
    if positions.len() != widths.len() || positions.len() != heights.len() {
        return Err(decoder_error("Inputs have mismatched length"));
    }
    if positions.is_empty() {
        return Err(decoder_error("No strips provided"));
    }

    let (width, height) = (dim.x as usize, dim.y as usize);
    let mut result = Vec::with_capacity(positions.len());
    for ((&position, &w), &h) in positions.iter().zip(widths).zip(heights) {
        let tile = Tile {
            x: (position & 0xffff) as usize,
            y: (position >> 16) as usize,
            width: w.into(),
            height: h.into(),
        };
        if tile.x + tile.width > width || tile.y + tile.height > height {
            return Err(decoder_error("Tile isn't fully within the output image"));
        }
        if w == 0 || h == 0 {
            return Err(decoder_error("The tile is empty"));
        }
        if (tile.x | tile.y) & 1 != 0 {
            return Err(decoder_error("Tile position is not multiple of 2"));
        }
        if (w | h) & 1 != 0 {
            return Err(decoder_error("Tile size is not multiple of 2"));
        }
        result.push(tile);
    }

    if result[0].x != 0 || result[0].y != 0 {
        return Err(decoder_error("First tile is out-of-order"));
    }
    for pair in result.windows(2) {
        let [prev, next] = [pair[0], pair[1]];
        let right = prev.x + prev.width;
        if next.x == right && next.y == prev.y && next.height == prev.height {
            continue;
        }
        if next.x != 0 || next.y != prev.y + prev.height {
            return Err(decoder_error("Invalid tiling config"));
        }
        if right != width {
            return Err(decoder_error("Previous row has not been fully filled yet"));
        }
    }
    let last = result.last().unwrap();
    if last.x + last.width != width || last.y + last.height != height {
        return Err(decoder_error("Tiles do not cover whole output image"));
    }
    Ok(result)
}

const INVALID: i32 = 0;
const LENGTH_MASK: i32 = 63;
const NEEDS_RESIDUAL: i32 = 64;
const VALUE_SHIFT: u32 = 7;

fn extend(bits: i32, category: u32) -> i32 {
    if category == 0 || bits >= 1 << (category - 1) {
        bits
    } else {
        bits + 1 - (1 << category)
    }
}

fn code_table(mut stream: ByteStream<'_>) -> Result<Vec<i32>> {
    let count = stream.get::<u16>()?;
    if !(1..=17).contains(&count) {
        return Err(decoder_error(format!(
            "Unexpected number of symbols: {count}"
        )));
    }
    let mut lookup = vec![INVALID; 1 << 16];
    for category in 0..u32::from(count) {
        let length = stream.get::<u16>()?;
        if !(1..=16).contains(&length) {
            return Err(decoder_error("Unexpected symbol length"));
        }
        let prefix = usize::from(stream.get::<u16>()?);
        if prefix >= (1 << length) {
            return Err(decoder_error("Bad symbol code"));
        }
        if length == 7 && category == 0 {
            return Err(decoder_error("Sentinel symbol encountered"));
        }
        // Overlapping prefixes are legal. The first matching entry wins.
        let suffix = u32::from(16 - length);
        let total = i32::from(length) + category as i32;
        let first = prefix << suffix;
        for (index, entry) in lookup[first..((prefix + 1) << suffix)].iter_mut().enumerate() {
            if *entry == INVALID {
                *entry = if category <= suffix {
                    let bits = (index >> (suffix - category)) as i32;
                    (extend(bits, category) << VALUE_SHIFT) | total
                } else {
                    ((category as i32) << VALUE_SHIFT) | NEEDS_RESIDUAL | total
                };
            }
        }
    }
    Ok(lookup)
}

// These are serialized RawImage warnings from the pinned RawSpeed archive.
// Its exception formatter includes the native function and source line.
const SHORT_WORD_WARNING: &str = "rawspeed::BitStreamerReplenisherBase<Tag>::BitStreamerReplenisherBase(rawspeed::Array1DRef<const std::byte>) [with Tag = rawspeed::BitStreamerRevMSB], line 59: Bit stream size is smaller than MaxProcessBytes";
const OVERFLOW_WARNING: &str = "std::array<std::byte, rawspeed::BitStreamerTraits<Tag>::MaxProcessBytes> rawspeed::BitStreamerReversedSequentialReplenisher<Tag>::getInput() [with Tag = rawspeed::BitStreamerRevMSB], line 105: Buffer overflow read in BitStreamer";
const INVALID_CODE_WARNING: &str = "int32_t rawspeed::PanasonicV8Decompressor::InternalDecoder::decodeNextDiffValue(), line 460: Decoding encountered an invalid value!";

struct Entropy<'a> {
    input: &'a [u8],
    offset: usize,
    cache: u64,
    available: u32,
}

impl<'a> Entropy<'a> {
    fn new(input: &'a [u8]) -> Result<Self> {
        if input.len() < 4 {
            return Err(Error::io(SHORT_WORD_WARNING));
        }
        Ok(Self {
            input,
            offset: 0,
            cache: 0,
            available: 0,
        })
    }

    fn difference(&mut self, lookup: &[i32]) -> Result<i32> {
        if self.available < 32 {
            let offset = self.offset;
            let next = if let Some(bytes) = self.input.get(offset..offset + 4) {
                u32::from_le_bytes(bytes.try_into().unwrap()).reverse_bits()
            } else {
                if offset > self.input.len() + 8 {
                    return Err(Error::io(OVERFLOW_WARNING));
                }
                // The vendored replenisher leaves a short final word in MSB order.
                let mut tail = [0; 4];
                if let Some(rest) = self.input.get(offset..) {
                    tail[..rest.len()].copy_from_slice(rest);
                }
                u32::from_be_bytes(tail)
            };
            self.cache |= u64::from(next) << (32 - self.available);
            self.offset += 4;
            self.available += 32;
        }
        let code = lookup[(self.cache >> 48) as usize];
        if code == INVALID {
            return Err(decoder_error(INVALID_CODE_WARNING));
        }
        let length = (code & LENGTH_MASK) as u32;
        let mut value = code >> VALUE_SHIFT;
        if code & NEEDS_RESIDUAL != 0 {
            let category = value as u32;
            let bits = (self.cache >> (64 - length)) as i32 & ((1 << category) - 1);
            value = extend(bits, category);
        }
        self.cache <<= length;
        self.available -= length;
        Ok(value)
    }
}

type RowPair<'a> = (&'a mut [u16], &'a mut [u16]);

fn decompress<'a>(
    rows: impl IntoIterator<Item = RowPair<'a>>,
    data: &[u8],
    lookup: &[i32],
    mut first: [u16; 4],
) -> Result<()> {
    let mut entropy = Entropy::new(data)?;
    for (top, bottom) in rows {
        let mut prediction = first;
        for (column, (top, bottom)) in top
            .chunks_exact_mut(2)
            .zip(bottom.chunks_exact_mut(2))
            .enumerate()
        {
            let [left_top, right_top] = top else {
                unreachable!()
            };
            let [left_bottom, right_bottom] = bottom else {
                unreachable!()
            };
            for (sample, pixel) in
                prediction
                    .iter_mut()
                    .zip([left_top, left_bottom, right_top, right_bottom])
            {
                let difference = entropy.difference(lookup)?;
                *sample = (i32::from(*sample) + difference).clamp(0, i32::from(u16::MAX)) as u16;
                *pixel = *sample;
            }
            if column == 0 {
                first = prediction;
            }
        }
    }
    Ok(())
}

fn pair_rows(output: &mut [u16], pitch: usize) -> impl Iterator<Item = RowPair<'_>> {
    output
        .chunks_exact_mut(pitch * 2)
        .map(move |pair| pair.split_at_mut(pitch))
}

struct Strip<'out, 'input> {
    rows: Vec<RowPair<'out>>,
    data: &'input [u8],
}

fn decompress_parallel(
    output: &mut [u16],
    pitch: usize,
    tiles: &[Tile],
    strips: &[&[u8]],
    lookup: &[i32],
    prediction: [u16; 4],
    workers: usize,
) -> Vec<Error> {
    let mut strips = strips.iter().copied();
    let mut jobs = Vec::with_capacity(tiles.len());
    let mut rows = pair_rows(output, pitch);
    // Validated tile bands span the entire image. Split each output row into
    // disjoint slices so adjacent horizontal tiles can decode concurrently.
    for band in tiles.chunk_by(|a, b| a.y == b.y) {
        let height = band[0].height / 2;
        let start = jobs.len();
        jobs.extend(strips.by_ref().take(band.len()).map(|data| Strip {
            rows: Vec::with_capacity(height),
            data,
        }));
        for (mut top, mut bottom) in rows.by_ref().take(height) {
            for (tile, job) in band.iter().zip(&mut jobs[start..]) {
                let (tile_top, next_top) = top.split_at_mut(tile.width);
                let (tile_bottom, next_bottom) = bottom.split_at_mut(tile.width);
                job.rows.push((tile_top, tile_bottom));
                top = next_top;
                bottom = next_bottom;
            }
        }
    }

    let jobs_per_thread = jobs.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let threads: Vec<_> = jobs
            .chunks_mut(jobs_per_thread)
            .map(|batch| {
                scope.spawn(move || {
                    batch
                        .iter_mut()
                        .filter_map(|job| {
                            decompress(job.rows.drain(..), job.data, lookup, prediction).err()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    })
}

pub(super) fn decode(image: &mut RawImage, file: Buffer<'_>, raw: &TiffIfd<'_>) -> Result<()> {
    use TiffTag as Tag;
    let count = usize::from(short(raw, Tag::PANASONIC_V8_NUMBER_OF_STRIPS_H)?)
        * usize::from(short(raw, Tag::PANASONIC_V8_NUMBER_OF_STRIPS_V)?);
    let offsets = vector::<u32>(raw, Tag::PANASONIC_V8_STRIP_BYTE_OFFSETS)?;
    let positions = vector::<u32>(raw, Tag::PANASONIC_V8_STRIP_LINE_OFFSETS)?;
    let sizes = vector::<u32>(raw, Tag::PANASONIC_V8_STRIP_DATA_SIZE)?;
    let widths = vector::<u16>(raw, Tag::PANASONIC_V8_STRIP_WIDTHS)?;
    let heights = vector::<u16>(raw, Tag::PANASONIC_V8_STRIP_HEIGHTS)?;
    let red = short(raw, Tag::PANASONIC_V8_INIT_PRED_RED)?;
    short(raw, Tag::PANASONIC_V8_INIT_PRED_GREEN1)?;
    // The in-place transpose runs in column order and copies G2 to both greens.
    let green = short(raw, Tag::PANASONIC_V8_INIT_PRED_GREEN2)?;
    let blue = short(raw, Tag::PANASONIC_V8_INIT_PRED_BLUE)?;
    let shift_down = vector::<u16>(raw, Tag::PANASONIC_V8_HUF_SHIFT_DOWN)?;
    let clip = short(raw, Tag::PANASONIC_V8_CLIP_VAL)?;
    for (length, name) in [
        (offsets.len(), "byte offset"),
        (widths.len(), "widths"),
        (heights.len(), "heights"),
        (positions.len(), "line offset"),
        (sizes.len(), "bit length"),
    ] {
        if length < count {
            return Err(decoder_error(format!(
                "Strip {name} list does not have enough entries for the number of strips!"
            )));
        }
    }
    if shift_down.iter().any(|&value| value != 0) {
        return Err(decoder_error(
            "Non-zero shift down value encountered! Shift down decoding has never been tested!",
        ));
    }
    if clip != u16::MAX {
        return Err(decoder_error(format!("Got non-no-op gammaClipVal ({clip}). Not known to happen in-the-wild. Please file a bug!")));
    }
    let points = vector::<u32>(raw, Tag::PANASONIC_V8_GAMMA_POINTS)?;
    let slopes = vector::<u32>(raw, Tag::PANASONIC_V8_GAMMA_SLOPES)?;
    if points.iter().any(|&point| point != 0) || slopes.iter().any(|&slope| slope != 65536) {
        return Err(decoder_error(
            "Non-identity gamma curve encountered. Never encountered in any testing samples!",
        ));
    }
    let strips = offsets[..count]
        .iter()
        .zip(&sizes)
        .map(|(&offset, &bits)| {
            file.subview(offset, bits.wrapping_add(7) / 8)
                .map(Buffer::bytes)
        })
        .collect::<Result<Vec<_>>>()?;
    let lookup = code_table(raw.entry(Tag::PANASONIC_V8_HUF_TABLE)?.data())?;
    let tiles = tiles(image.dimensions, &positions, &widths, &heights)?;
    if strips.len() != tiles.len() {
        return Err(decoder_error(
            "Got different number of input strips vs output tiles",
        ));
    }
    if strips.iter().any(|strip| strip.is_empty()) {
        return Err(decoder_error("Got empty input strip"));
    }
    if image.cpp() != 1 || image.data_type() != RawImageType::U16 {
        return Err(decoder_error("Unexpected component count / data type"));
    }
    let min_bits = lookup
        .iter()
        .filter(|&&code| code != INVALID)
        .map(|code| (code & LENGTH_MASK) as usize)
        .min()
        .ok_or_else(|| decoder_error("No usable V8 symbols"))?;
    for (tile, data) in tiles.iter().zip(&strips) {
        if tile.width * tile.height > data.len() * 8 / min_bits {
            return Err(decoder_error(
                "Input strip is unsufficient to produce requested tile",
            ));
        }
    }

    image.create_data()?;
    let pitch = image.pitch() / 2;
    let output = image.u16_storage_mut()?;
    let prediction = [red, green, green, blue];
    let workers = crate::decoders::worker_count(tiles.len());
    let errors = if workers > 1 {
        decompress_parallel(output, pitch, &tiles, &strips, &lookup, prediction, workers)
    } else {
        tiles
            .into_iter()
            .zip(strips)
            .filter_map(|(tile, data)| {
                let start = tile.y * pitch;
                let band = &mut output[start..start + tile.height * pitch];
                let range = tile.x..tile.x + tile.width;
                let rows = pair_rows(band, pitch)
                    .map(|(top, bottom)| (&mut top[range.clone()], &mut bottom[range.clone()]));
                decompress(rows, data, &lookup, prediction).err()
            })
            .collect()
    };
    for error in errors {
        image.errors.push(error.message);
    }
    Ok(())
}
