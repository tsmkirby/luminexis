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

struct Band {
    width: usize,
    values: Vec<i32>,
}

impl Band {
    fn row(&self, y: usize) -> Result<&[i32], Error> {
        self.values
            .get(y * self.width..(y + 1) * self.width)
            .ok_or(InvalidCrxMedia)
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

fn decode_band(
    component: &Component<'_>,
    index: usize,
    x: BandAxis,
    y: BandAxis,
    wavelet: bool,
    quantizer: Option<Quantizer<'_>>,
) -> Result<Band, Error> {
    let band = &component.subbands[index];
    let mut values = Vec::new();
    values
        .try_reserve_exact(x.size * y.size)
        .map_err(|_| InvalidCrxMedia)?;
    if band.data.is_empty() {
        values.resize(x.size * y.size, 0);
    } else {
        let predicted = index == 0 && component.supports_partial;
        let rounding = if predicted {
            component.rounded_bits_mask
        } else {
            0
        };
        let mut decoder = BandDecoder::new(band.data, x.size, predicted, rounding);
        let mut q = i32::from(band.q_param);
        let mut k = 0;
        let mut scale_row = vec![0i32; x.size];
        for row in 0..y.size {
            if wavelet && quantizer.is_none() && band.supports_partial {
                decoder.update_quantizer(&mut q, &mut k)?;
            }
            let line = decoder.next_line()?;
            let start = values.len();
            if let Some(table) = &quantizer {
                table.fill_scales(band, row, &mut scale_row)?;
                values.resize(start + line.len(), 0);
                for ((slot, &value), &scale) in values[start..].iter_mut().zip(line).zip(&scale_row)
                {
                    *slot = value.wrapping_mul(scale);
                }
            } else if wavelet {
                let base = *Q_BASES.get((q % 6) as usize).ok_or(InvalidCrxMedia)?;
                let exponent = q / 6 - 6;
                let scale = if exponent >= 0 {
                    base.wrapping_shl(exponent as u32)
                } else {
                    base.wrapping_shr((-exponent) as u32)
                };
                values.resize(start + line.len(), 0);
                for (slot, &value) in values[start..].iter_mut().zip(line) {
                    *slot = value.wrapping_mul(scale);
                }
            } else {
                values.extend_from_slice(line);
            }
        }
    }
    Ok(Band {
        width: x.size,
        values,
    })
}

#[inline]
fn undo_update(low: i32, left: i32, right: i32) -> i32 {
    low.wrapping_sub(left.wrapping_add(right).wrapping_add(2) >> 2)
}

#[inline]
fn undo_prediction(high: i32, left: i32, right: i32) -> i32 {
    high.wrapping_add(left.wrapping_add(right) >> 1)
}

struct Horizontal<'a> {
    low: &'a Band,
    high: &'a Band,
    low_count: usize,
    high_count: usize,
    high_start: usize,
    pairs: usize,
}

impl<'a> Horizontal<'a> {
    fn new(axis: Axis, low: &'a Band, high: &'a Band) -> Result<Self, Error> {
        let (low_count, high_count, high_start) = lifting_counts(axis);
        if low.width < low_count || (axis.size > 1 && high.width < high_count) {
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
            low,
            high,
            low_count,
            high_count,
            high_start,
            pairs,
        })
    }

    fn row(&self, y: usize, output: &mut [i32]) -> Result<(), Error> {
        let lo = self.low.row(y)?;
        let size = output.len();
        if size == 1 {
            output[0] = lo[0];
            return Ok(());
        }
        let hi = self.high.row(y)?;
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

fn inverse_level(
    x: Axis,
    y: Axis,
    ll: &Band,
    hl: &Band,
    lh: &Band,
    hh: &Band,
) -> Result<Band, Error> {
    let width = x.size;
    let size = y.size;
    let low = Horizontal::new(x, ll, hl)?;
    let mut values = vec![0; size * width];
    if size == 1 {
        low.row(0, &mut values)?;
        return Ok(Band { width, values });
    }
    let high = Horizontal::new(x, lh, hh)?;
    let mut output = values.chunks_exact_mut(width);
    let mut even = output.next().ok_or(InvalidCrxMedia)?;
    let (low_count, high_count, start) = lifting_counts(y);

    // Only the current low row and two adjacent high rows contribute to each
    // pair of output rows. Keep horizontal reconstruction in these buffers.
    let mut lo = vec![0; width];
    let mut left = vec![0; width];
    let mut right = vec![0; width];
    low.row(0, &mut lo)?;
    high.row(start, &mut right)?;
    if y.before {
        high.row(0, &mut left)?;
        // Top-neighbor initialization advances the second horizontal high-pass
        // pointer through its interior pairs before doing the vertical update.
        // The tail runs directly into the first reconstructed even row.
        let offset = width.saturating_sub(2) & !1;
        for x in 0..width {
            let index = x + offset;
            let coefficient = if index < width {
                right[index]
            } else {
                even[index - width]
            };
            even[x] = undo_update(lo[x], left[x], coefficient);
        }
    } else {
        for ((even, &lo), &right) in even.iter_mut().zip(&lo).zip(&right) {
            *even = undo_update(lo, right, right);
        }
    }

    for i in 1..low_count {
        let current = start + i - 1;
        std::mem::swap(&mut left, &mut right);
        let next = if current + 1 < high_count {
            high.row(current + 1, &mut right)?;
            &right
        } else {
            &left
        };
        low.row(i, &mut lo)?;
        let odd = output.next().ok_or(InvalidCrxMedia)?;
        let sources = even.iter().zip(&lo).zip(&left).zip(next);
        if let Some(next_even) = output.next() {
            for ((odd, next_even), (((&even, &lo), &left), &right)) in
                odd.iter_mut().zip(next_even.iter_mut()).zip(sources)
            {
                *next_even = undo_update(lo, left, right);
                *odd = undo_prediction(left, even, *next_even);
            }
            even = next_even;
        } else {
            for (odd, (((&even, &lo), &left), &right)) in odd.iter_mut().zip(sources) {
                *odd = undo_prediction(left, even, undo_update(lo, left, right));
            }
        }
    }
    if size.is_multiple_of(2) && !y.after {
        for (value, (&even, &high)) in output
            .next()
            .ok_or(InvalidCrxMedia)?
            .iter_mut()
            .zip(even.iter().zip(&right))
        {
            *value = even.wrapping_add(high);
        }
    }
    if y.after {
        // With a bottom neighbor, LibRaw stops writing its five output taps
        // at the first even row at or beyond height - 3. GetLine still
        // traverses the ring, so the final rows reuse earlier taps.
        let last = size.saturating_sub(3).next_multiple_of(2);
        for row in last + 1..size {
            let earlier = row.checked_sub(5).ok_or(InvalidCrxMedia)?;
            values.copy_within(earlier * width..(earlier + 1) * width, row * width);
        }
    }
    Ok(Band { width, values })
}

pub(super) fn decode_component(
    compression: Compression,
    tile: &Tile<'_>,
    component: &Component<'_>,
) -> Result<Vec<i32>, Error> {
    let levels = usize::from(compression.levels);
    let scale = if compression.planes == 4 { 2 } else { 1 };
    let x = Axis {
        size: tile.width as usize,
        before: tile.column != 0,
        after: (tile.column + 1) * (compression.tile_width / scale) < compression.width / scale,
    };
    let y = Axis {
        size: tile.height as usize,
        before: tile.row != 0,
        after: (tile.row + 1) * (compression.tile_height / scale) < compression.height / scale,
    };
    if levels == 0 {
        let width = BandAxis {
            size: x.size,
            before: 0,
            after: 0,
        };
        let height = BandAxis {
            size: y.size,
            before: 0,
            after: 0,
        };
        return Ok(decode_band(component, 0, width, height, false, None)?.values);
    }

    let xs = x.bands(levels);
    let ys = y.bands(levels);
    let band = |level, index, x, y| {
        let quantizer = (!tile.quantization.is_empty()).then(|| Quantizer {
            steps: &tile.quantization,
            level: levels - level - 1,
            shift: 2 - level,
            x,
            y,
        });
        decode_band(component, index, x, y, true, quantizer)
    };
    let mut ll = band(levels - 1, 0, xs[levels - 1].0, ys[levels - 1].0)?;
    for level in (0..levels).rev() {
        let index = 3 * (levels - level - 1) + 1;
        let (low_x, high_x) = xs[level];
        let (low_y, high_y) = ys[level];
        let hl = band(level, index, high_x, low_y)?;
        let lh = band(level, index + 1, low_x, high_y)?;
        let hh = band(level, index + 2, high_x, high_y)?;
        let width = if level == 0 {
            x.size
        } else {
            xs[level - 1].0.size
        };
        let height = if level == 0 {
            y.size
        } else {
            ys[level - 1].0.size
        };
        ll = inverse_level(
            Axis { size: width, ..x },
            Axis { size: height, ..y },
            &ll,
            &hl,
            &lh,
            &hh,
        )?;
    }
    Ok(ll.values)
}
