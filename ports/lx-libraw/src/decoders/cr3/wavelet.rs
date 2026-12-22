// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{entropy::BandDecoder, Component, Compression, QuantizationStep, Subband, Tile};
use crate::Error;
use Error::InvalidCrxMedia;

const EXTRA_COEFFICIENTS: [[[usize; 6]; 8]; 3] = [
    [
        [1, 1, 0, 0, 0, 0],
        [1, 0, 0, 0, 0, 0],
        [1, 1, 0, 0, 0, 0],
        [1, 0, 0, 0, 0, 0],
        [1, 1, 0, 0, 0, 0],
        [1, 0, 0, 0, 0, 0],
        [1, 1, 0, 0, 0, 0],
        [1, 0, 0, 0, 0, 0],
    ],
    [
        [1, 1, 1, 1, 0, 0],
        [1, 0, 1, 0, 0, 0],
        [1, 2, 2, 1, 0, 0],
        [1, 1, 1, 1, 0, 0],
        [1, 1, 1, 1, 0, 0],
        [1, 0, 1, 0, 0, 0],
        [1, 2, 2, 1, 0, 0],
        [1, 1, 1, 1, 0, 0],
    ],
    [
        [1, 1, 1, 1, 1, 1],
        [1, 0, 1, 0, 1, 0],
        [1, 2, 2, 2, 2, 1],
        [1, 1, 1, 2, 2, 1],
        [1, 1, 1, 2, 2, 1],
        [1, 0, 1, 1, 1, 1],
        [1, 2, 2, 1, 1, 1],
        [1, 1, 1, 1, 1, 1],
    ],
];
const Q_BASES: [i32; 6] = [0x28, 0x2d, 0x33, 0x39, 0x40, 0x48];

#[derive(Clone, Copy)]
struct Axis {
    size: usize,
    before: bool,
    after: bool,
}

#[derive(Clone, Copy)]
struct BandAxis {
    size: usize,
    before: usize,
    after: usize,
}

impl Axis {
    fn bands(self, levels: usize) -> Vec<(BandAxis, BandAxis)> {
        let mut size = self.size;
        let extra = EXTRA_COEFFICIENTS[levels - 1][size & 7];
        (0..levels)
            .map(|level| {
                let low = size.div_ceil(2);
                let high = size / 2;
                size = low;
                let low_after = if self.after { extra[2 * level + 1] } else { 0 };
                let high_after = if self.after { extra[2 * level] } else { 0 };
                let high_before = usize::from(self.before);
                (
                    BandAxis {
                        size: low + low_after,
                        before: 0,
                        after: low_after,
                    },
                    BandAxis {
                        size: high + high_before + high_after,
                        before: high_before,
                        after: high_after,
                    },
                )
            })
            .collect()
    }
}

struct Quantizer<'a> {
    steps: &'a [QuantizationStep],
    level: usize,
    shift: usize,
    x: BandAxis,
    y: BandAxis,
}

impl Quantizer<'_> {
    fn fill_scales(&self, band: &Subband<'_>, row: usize, output: &mut [i32]) -> Result<(), Error> {
        let step = &self.steps[self.level];
        let y = if row < self.y.before {
            0
        } else if row < self.y.size - self.y.after {
            row as isize - self.y.after as isize
        } else {
            (self.y.size - self.y.after - self.y.before - 1) as isize
        };
        let (table, index) = if y < 0 {
            let prior = self.level.checked_sub(1).ok_or(InvalidCrxMedia)?;
            let table = &self.steps[prior];
            let index = table.height.checked_add_signed(y).ok_or(InvalidCrxMedia)?;
            (table, index)
        } else {
            (step, y as usize)
        };
        let values = table
            .values
            .get(index * step.width..(index + 1) * step.width)
            .ok_or(InvalidCrxMedia)?;
        let last = self.x.size - self.x.after - self.x.before - 1;
        let base = band.q_step_base;
        let multiplier = u32::from(band.q_step_multiplier);
        if (last >> self.shift) >= values.len() || output.len() != self.x.size {
            return Err(InvalidCrxMedia);
        }
        for (x, slot) in output.iter_mut().enumerate() {
            let index = x.saturating_sub(self.x.before).min(last) >> self.shift;
            *slot = base
                .wrapping_add((values[index].wrapping_mul(multiplier) >> 3) as i32)
                .clamp(1, 0x168000);
        }
        Ok(())
    }
}

struct BandStream<'a> {
    width: usize,
    height: usize,
    row: usize,
    empty: bool,
    wavelet: bool,
    decoder: Option<BandDecoder>,
    predecoded: Option<&'a [i32]>,
    q: i32,
    k: u32,
    supports_partial: bool,
    quantizer: Option<Quantizer<'a>>,
    line: Vec<i32>,
    scale_row: Vec<i32>,
}

impl<'a> BandStream<'a> {
    fn new(
        component: &Component<'a>,
        index: usize,
        x: BandAxis,
        y: BandAxis,
        wavelet: bool,
        quantizer: Option<Quantizer<'a>>,
        predecoded: Option<&'a [i32]>,
    ) -> Self {
        let band = &component.subbands[index];
        let predicted = index == 0 && component.supports_partial;
        let rounding = if predicted {
            component.rounded_bits_mask
        } else {
            0
        };
        Self {
            width: x.size,
            height: y.size,
            row: 0,
            empty: band.data.is_empty(),
            wavelet,
            decoder: (predecoded.is_none() && !band.data.is_empty())
                .then(|| BandDecoder::new(band.data, x.size, predicted, rounding)),
            predecoded,
            q: i32::from(band.q_param),
            k: 0,
            supports_partial: band.supports_partial,
            quantizer,
            line: vec![0; x.size],
            scale_row: vec![0; x.size],
        }
    }

    fn next_line(&mut self, band: &Subband<'_>) -> Result<&[i32], Error> {
        if self.row >= self.height {
            return Err(InvalidCrxMedia);
        }
        if let Some(values) = self.predecoded {
            let start = self.row * self.width;
            let line = values
                .get(start..start + self.width)
                .ok_or(InvalidCrxMedia)?;
            self.row += 1;
            return Ok(line);
        }
        if self.empty {
            self.line.fill(0);
            self.row += 1;
            return Ok(&self.line);
        }
        let decoder = self.decoder.as_mut().ok_or(InvalidCrxMedia)?;
        if self.wavelet && self.quantizer.is_none() && self.supports_partial {
            decoder.update_quantizer(&mut self.q, &mut self.k)?;
        }
        let decoded_len = decoder.next_line()?.len();
        if decoded_len != self.width {
            return Err(InvalidCrxMedia);
        }
        if let Some(table) = &self.quantizer {
            table.fill_scales(band, self.row, &mut self.scale_row)?;
            decoder.scale_row(&self.scale_row);
        } else if self.wavelet {
            let base = *Q_BASES.get((self.q % 6) as usize).ok_or(InvalidCrxMedia)?;
            let exponent = self.q / 6 - 6;
            let scale = if exponent >= 0 {
                base.wrapping_shl(exponent as u32)
            } else {
                base.wrapping_shr((-exponent) as u32)
            };
            decoder.scale_uniform(scale);
        }
        self.row += 1;
        Ok(decoder.decoded_line())
    }
}

#[inline]
fn undo_update(low: i32, left: i32, right: i32) -> i32 {
    low.wrapping_sub(left.wrapping_add(right).wrapping_add(2) >> 2)
}

#[inline]
fn undo_prediction(high: i32, left: i32, right: i32) -> i32 {
    high.wrapping_add(left.wrapping_add(right) >> 1)
}

struct Horizontal {
    low_count: usize,
    high_count: usize,
    high_start: usize,
    pairs: usize,
}

impl Horizontal {
    fn new(axis: Axis, low_width: usize, high_width: usize) -> Result<Self, Error> {
        let (low_count, high_count, high_start) = lifting_counts(axis);
        if low_width < low_count || (axis.size > 1 && high_width < high_count) {
            return Err(InvalidCrxMedia);
        }
        let pairs = if axis.size == 1 {
            0
        } else {
            (low_count - 1)
                .min(high_count - high_start - 1)
                .min((axis.size - 1) / 2)
        };
        Ok(Self {
            low_count,
            high_count,
            high_start,
            pairs,
        })
    }

    fn row(&self, lo: &[i32], hi: &[i32], output: &mut [i32]) -> Result<(), Error> {
        let size = output.len();
        if size == 1 {
            output[0] = *lo.first().ok_or(InvalidCrxMedia)?;
            return Ok(());
        }
        if lo.len() < self.low_count || hi.len() < self.high_count {
            return Err(InvalidCrxMedia);
        }
        let start = self.high_start;
        let pairs = self.pairs;
        let mut even = undo_update(lo[0], hi[0], hi[start]);
        output[0] = even;
        for (((pair, &low), &high), &next) in output[1..1 + 2 * pairs]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(&lo[1..])
            .zip(&hi[start..])
            .zip(&hi[start + 1..])
        {
            let next_even = undo_update(low, high, next);
            *pair = [undo_prediction(high, even, next_even), next_even];
            even = next_even;
        }
        if pairs + 1 < self.low_count {
            let current = start + pairs;
            let next = (current + 1).min(self.high_count - 1);
            let next_even = undo_update(lo[pairs + 1], hi[current], hi[next]);
            output[2 * pairs + 1] = undo_prediction(hi[current], even, next_even);
            if 2 * pairs + 2 < size {
                output[2 * pairs + 2] = next_even;
            }
        } else if size.is_multiple_of(2) {
            output[size - 1] = even.wrapping_add(hi[start + size / 2 - 1]);
        }
        Ok(())
    }
}

fn lifting_counts(axis: Axis) -> (usize, usize, usize) {
    let low = axis.size.div_ceil(2) + usize::from(axis.after && axis.size.is_multiple_of(2));
    let start = usize::from(axis.before);
    let high = axis.size / 2 + start + usize::from(axis.after);
    (low, high, start)
}

enum LowSource<'a> {
    Band {
        stream: BandStream<'a>,
        index: usize,
    },
    Level(Box<Level<'a>>),
}

impl<'a> LowSource<'a> {
    fn width(&self) -> usize {
        match self {
            Self::Band { stream, .. } => stream.width,
            Self::Level(level) => level.width,
        }
    }

    fn next_low_row(
        &mut self,
        component: &Component<'a>,
        hl: &mut BandStream<'a>,
        hl_index: usize,
        horizontal: &Horizontal,
        output: &mut [i32],
    ) -> Result<(), Error> {
        match self {
            Self::Band { stream, index } => {
                let hi = hl.next_line(&component.subbands[hl_index])?;
                let lo = stream.next_line(&component.subbands[*index])?;
                horizontal.row(lo, hi, output)
            }
            Self::Level(level) => {
                let hi = hl.next_line(&component.subbands[hl_index])?;
                let lo = level.next_line(component)?;
                horizontal.row(lo, hi, output)
            }
        }
    }
}

struct HighPair<'a> {
    lh: BandStream<'a>,
    hh: BandStream<'a>,
    lh_index: usize,
    hh_index: usize,
}

impl<'a> HighPair<'a> {
    fn decode_row(
        &mut self,
        component: &Component<'a>,
        horizontal: &Horizontal,
        output: &mut [i32],
    ) -> Result<(), Error> {
        let lh = self.lh.next_line(&component.subbands[self.lh_index])?;
        let hh = self.hh.next_line(&component.subbands[self.hh_index])?;
        horizontal.row(lh, hh, output)
    }
}

struct Level<'a> {
    width: usize,
    height: usize,
    y: Axis,
    low: LowSource<'a>,
    hl: BandStream<'a>,
    hl_index: usize,
    high: HighPair<'a>,
    horizontal_low: Horizontal,
    horizontal_high: Horizontal,
    lo: Vec<i32>,
    left: Vec<i32>,
    right: Vec<i32>,
    even: Vec<i32>,
    odd: Vec<i32>,
    pending_even: bool,
    history: [Vec<i32>; 6],
    produced: usize,
    low_i: usize,
    low_count: usize,
    high_count: usize,
    start: usize,
    initialised: bool,
    tail_done: bool,
}

impl<'a> Level<'a> {
    fn next_line(&mut self, component: &Component<'a>) -> Result<&[i32], Error> {
        if self.produced >= self.height {
            return Err(InvalidCrxMedia);
        }
        if self.y.after {
            let last = self.height.saturating_sub(3).next_multiple_of(2);
            if self.produced > last {
                let earlier = self.produced.checked_sub(5).ok_or(InvalidCrxMedia)?;
                let slot = self.produced % 6;
                let earlier_slot = earlier % 6;
                if slot != earlier_slot {
                    let (left, right) = self.history.split_at_mut(slot.max(earlier_slot));
                    if slot > earlier_slot {
                        right[0].copy_from_slice(&left[earlier_slot]);
                    } else {
                        left[slot].copy_from_slice(&right[0]);
                    }
                }
                return self.finish_emit();
            }
        }
        if self.pending_even {
            self.pending_even = false;
            return self.emit_even();
        }
        if !self.initialised {
            self.initialise(component)?;
            return self.emit_even();
        }
        if self.low_i < self.low_count {
            self.step(component)?;
            return self.emit_odd();
        }
        if self.height.is_multiple_of(2) && !self.y.after && !self.tail_done {
            let slot = self.produced % 6;
            for ((slot_value, &even), &high) in self.history[slot]
                .iter_mut()
                .zip(&self.even)
                .zip(&self.right)
            {
                *slot_value = even.wrapping_add(high);
            }
            self.tail_done = true;
            return self.finish_emit();
        }
        Err(InvalidCrxMedia)
    }

    fn finish_emit(&mut self) -> Result<&[i32], Error> {
        let row = self.produced;
        self.produced += 1;
        Ok(&self.history[row % 6])
    }

    fn emit_even(&mut self) -> Result<&[i32], Error> {
        if self.y.after {
            let slot = self.produced % 6;
            self.history[slot].copy_from_slice(&self.even);
            return self.finish_emit();
        }
        self.produced += 1;
        Ok(&self.even)
    }

    fn emit_odd(&mut self) -> Result<&[i32], Error> {
        if self.y.after {
            let slot = self.produced % 6;
            self.history[slot].copy_from_slice(&self.odd);
            return self.finish_emit();
        }
        self.produced += 1;
        Ok(&self.odd)
    }

    fn initialise(&mut self, component: &Component<'a>) -> Result<(), Error> {
        if self.height == 1 {
            self.low.next_low_row(
                component,
                &mut self.hl,
                self.hl_index,
                &self.horizontal_low,
                &mut self.even,
            )?;
            self.initialised = true;
            self.tail_done = true;
            return Ok(());
        }
        self.low.next_low_row(
            component,
            &mut self.hl,
            self.hl_index,
            &self.horizontal_low,
            &mut self.lo,
        )?;
        if self.y.before {
            // Original code lifts high row `start` first, then high row 0.
            // Decode in stream order and keep row 0 until the top update.
            self.high.decode_row(component, &self.horizontal_high, &mut self.left)?;
            self.high.decode_row(component, &self.horizontal_high, &mut self.right)?;
            let offset = self.width.saturating_sub(2) & !1;
            for x in 0..self.width {
                let index = x + offset;
                let coefficient = if index < self.width {
                    self.right[index]
                } else {
                    self.even[index - self.width]
                };
                self.even[x] = undo_update(self.lo[x], self.left[x], coefficient);
            }
        } else {
            self.high.decode_row(component, &self.horizontal_high, &mut self.right)?;
            for ((even, &lo), &right) in self.even.iter_mut().zip(&self.lo).zip(&self.right) {
                *even = undo_update(lo, right, right);
            }
        }
        self.low_i = 1;
        self.initialised = true;
        Ok(())
    }

    fn step(&mut self, component: &Component<'a>) -> Result<(), Error> {
        let current = self.start + self.low_i - 1;
        std::mem::swap(&mut self.left, &mut self.right);
        let next_is_right = current + 1 < self.high_count;
        if next_is_right {
            self.high.decode_row(component, &self.horizontal_high, &mut self.right)?;
        }
        self.low.next_low_row(
            component,
            &mut self.hl,
            self.hl_index,
            &self.horizontal_low,
            &mut self.lo,
        )?;
        let next_high = if next_is_right {
            self.right.as_slice()
        } else {
            self.left.as_slice()
        };
        let even_row = 2 * self.low_i;
        if even_row < self.height {
            for x in 0..self.width {
                let next_even = undo_update(self.lo[x], self.left[x], next_high[x]);
                self.odd[x] = undo_prediction(self.left[x], self.even[x], next_even);
                self.even[x] = next_even;
            }
            self.pending_even = true;
        } else {
            for x in 0..self.width {
                self.odd[x] = undo_prediction(
                    self.left[x],
                    self.even[x],
                    undo_update(self.lo[x], self.left[x], next_high[x]),
                );
            }
            self.tail_done = true;
        }
        self.low_i += 1;
        Ok(())
    }
}

fn quantizer<'a>(
    steps: &'a [QuantizationStep],
    levels: usize,
    level: usize,
    x: BandAxis,
    y: BandAxis,
) -> Option<Quantizer<'a>> {
    (!steps.is_empty()).then(|| Quantizer {
        steps,
        level: levels - level - 1,
        shift: 2 - level,
        x,
        y,
    })
}

fn build_level<'a>(
    tile: &'a Tile<'a>,
    component: &'a Component<'a>,
    decoded: &'a [Vec<i32>],
    x: Axis,
    y: Axis,
    xs: &[(BandAxis, BandAxis)],
    ys: &[(BandAxis, BandAxis)],
    levels: usize,
    level: usize,
) -> Result<Level<'a>, Error> {
    let (low_x, high_x) = xs[level];
    let (low_y, high_y) = ys[level];
    let width = if level == 0 { x.size } else { xs[level - 1].0.size };
    let height = if level == 0 { y.size } else { ys[level - 1].0.size };
    let axis_x = Axis { size: width, ..x };
    let axis_y = Axis { size: height, ..y };
    let index = 3 * (levels - level - 1) + 1;
    let steps = tile.quantization.as_slice();
    let low = if level + 1 == levels {
        LowSource::Band {
            stream: BandStream::new(
                component,
                0,
                xs[levels - 1].0,
                ys[levels - 1].0,
                true,
                (!steps.is_empty()).then(|| Quantizer {
                    steps,
                    level: 0,
                    shift: 2 - (levels - 1),
                    x: xs[levels - 1].0,
                    y: ys[levels - 1].0,
                }),
                decoded.first().map(Vec::as_slice),
            ),
            index: 0,
        }
    } else {
        LowSource::Level(Box::new(build_level(
            tile,
            component,
            decoded,
            x,
            y,
            xs,
            ys,
            levels,
            level + 1,
        )?))
    };
    let low_width = low.width();
    let (low_count, high_count, start) = lifting_counts(axis_y);
    Ok(Level {
        width,
        height,
        y: axis_y,
        low,
        hl: BandStream::new(
            component,
            index,
            high_x,
            low_y,
            true,
            quantizer(steps, levels, level, high_x, low_y),
            decoded.get(index).map(Vec::as_slice),
        ),
        hl_index: index,
        high: HighPair {
            lh: BandStream::new(
                component,
                index + 1,
                low_x,
                high_y,
                true,
                quantizer(steps, levels, level, low_x, high_y),
                decoded.get(index + 1).map(Vec::as_slice),
            ),
            hh: BandStream::new(
                component,
                index + 2,
                high_x,
                high_y,
                true,
                quantizer(steps, levels, level, high_x, high_y),
                decoded.get(index + 2).map(Vec::as_slice),
            ),
            lh_index: index + 1,
            hh_index: index + 2,
        },
        horizontal_low: Horizontal::new(axis_x, low_width, high_x.size)?,
        horizontal_high: Horizontal::new(axis_x, low_x.size, high_x.size)?,
        lo: vec![0; width],
        left: vec![0; width],
        right: vec![0; width],
        even: vec![0; width],
        odd: vec![0; width],
        pending_even: false,
        history: std::array::from_fn(|_| vec![0; width]),
        produced: 0,
        low_i: 0,
        low_count,
        high_count,
        start,
        initialised: false,
        tail_done: false,
    })
}

fn tile_axes(compression: Compression, tile: &Tile<'_>) -> (Axis, Axis) {
    let scale = if compression.planes == 4 { 2 } else { 1 };
    (
        Axis {
            size: tile.width as usize,
            before: tile.column != 0,
            after: (tile.column + 1) * (compression.tile_width / scale) < compression.width / scale,
        },
        Axis {
            size: tile.height as usize,
            before: tile.row != 0,
            after: (tile.row + 1) * (compression.tile_height / scale) < compression.height / scale,
        },
    )
}

fn band_quantizer<'a>(
    tile: &'a Tile<'a>,
    levels: usize,
    index: usize,
    x: BandAxis,
    y: BandAxis,
) -> Option<Quantizer<'a>> {
    let steps = tile.quantization.as_slice();
    if steps.is_empty() || levels == 0 {
        return None;
    }
    if index == 0 {
        Some(Quantizer {
            steps,
            level: 0,
            shift: 2 - (levels - 1),
            x,
            y,
        })
    } else {
        let level = levels - 1 - (index - 1) / 3;
        quantizer(steps, levels, level, x, y)
    }
}

fn band_axes(
    compression: Compression,
    tile: &Tile<'_>,
    index: usize,
) -> Result<(BandAxis, BandAxis, bool), Error> {
    let (x, y) = tile_axes(compression, tile);
    let levels = usize::from(compression.levels);
    if levels == 0 {
        if index != 0 {
            return Err(InvalidCrxMedia);
        }
        return Ok((
            BandAxis {
                size: x.size,
                before: 0,
                after: 0,
            },
            BandAxis {
                size: y.size,
                before: 0,
                after: 0,
            },
            false,
        ));
    }
    let xs = x.bands(levels);
    let ys = y.bands(levels);
    if index == 0 {
        return Ok((xs[levels - 1].0, ys[levels - 1].0, true));
    }
    if index > 3 * levels {
        return Err(InvalidCrxMedia);
    }
    let level = levels - 1 - (index - 1) / 3;
    let (low_x, high_x) = xs[level];
    let (low_y, high_y) = ys[level];
    Ok(match (index - 1) % 3 {
        0 => (high_x, low_y, true),
        1 => (low_x, high_y, true),
        _ => (high_x, high_y, true),
    })
}

pub(super) fn decode_band(
    compression: Compression,
    tile: &Tile<'_>,
    component: &Component<'_>,
    index: usize,
) -> Result<Vec<i32>, Error> {
    let (axis_x, axis_y, wavelet) = band_axes(compression, tile, index)?;
    let levels = usize::from(compression.levels);
    let mut stream = BandStream::new(
        component,
        index,
        axis_x,
        axis_y,
        wavelet,
        band_quantizer(tile, levels, index, axis_x, axis_y),
        None,
    );
    let mut values = Vec::with_capacity(axis_x.size * axis_y.size);
    for _ in 0..axis_y.size {
        values.extend_from_slice(stream.next_line(&component.subbands[index])?);
    }
    Ok(values)
}

pub(super) fn decode_component(
    compression: Compression,
    tile: &Tile<'_>,
    component: &Component<'_>,
) -> Result<Vec<i32>, Error> {
    let decoded = (0..component.subbands.len())
        .map(|index| decode_band(compression, tile, component, index))
        .collect::<Result<Vec<_>, _>>()?;
    let mut values = Vec::new();
    decode_component_lines(compression, tile, component, &decoded, |_, line| {
        values.extend_from_slice(line);
        Ok(())
    })?;
    Ok(values)
}

pub(super) fn decode_component_lines(
    compression: Compression,
    tile: &Tile<'_>,
    component: &Component<'_>,
    decoded: &[Vec<i32>],
    mut emit: impl FnMut(usize, &[i32]) -> Result<(), Error>,
) -> Result<(), Error> {
    let levels = usize::from(compression.levels);
    let (x, y) = tile_axes(compression, tile);
    if decoded.len() != component.subbands.len() {
        return Err(InvalidCrxMedia);
    }
    if levels == 0 {
        let values = decoded.first().ok_or(InvalidCrxMedia)?;
        if values.len() != x.size * y.size {
            return Err(InvalidCrxMedia);
        }
        for row in 0..y.size {
            emit(row, &values[row * x.size..(row + 1) * x.size])?;
        }
        return Ok(());
    }

    let xs = x.bands(levels);
    let ys = y.bands(levels);
    let mut level = build_level(tile, component, decoded, x, y, &xs, &ys, levels, 0)?;
    for row in 0..y.size {
        let line = level.next_line(component)?;
        if line.len() != x.size {
            return Err(InvalidCrxMedia);
        }
        emit(row, line)?;
    }
    Ok(())
}
