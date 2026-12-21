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
    fn scales(
        &self,
        band: &Subband<'_>,
        row: usize,
    ) -> Result<impl Iterator<Item = i32> + '_, Error> {
        let step = &self.steps[self.level];
        // LibRaw's interior row index subtracts the trailing extension.
        let y = if row < self.y.before {
            0
        } else if row < self.y.size - self.y.after {
            row as isize - self.y.after as isize
        } else {
            (self.y.size - self.y.after - self.y.before - 1) as isize
        };
        // Each level's QP rows are contiguous in the upstream allocation.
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
        if (last >> self.shift) >= values.len() {
            return Err(InvalidCrxMedia);
        }
        Ok((0..self.x.size).map(move |x| {
            let index = x.saturating_sub(self.x.before).min(last) >> self.shift;
            base.wrapping_add((values[index].wrapping_mul(multiplier) >> 3) as i32)
                .clamp(1, 0x168000)
        }))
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
        for row in 0..y.size {
            if wavelet && quantizer.is_none() && band.supports_partial {
                decoder.update_quantizer(&mut q, &mut k)?;
            }
            let line = decoder.next_line()?;
            if let Some(table) = &quantizer {
                let scales = table.scales(band, row)?;
                values.extend(
                    line.iter()
                        .zip(scales)
                        .map(|(value, scale)| value.wrapping_mul(scale)),
                );
            } else if wavelet {
                let base = *Q_BASES.get((q % 6) as usize).ok_or(InvalidCrxMedia)?;
                let exponent = q / 6 - 6;
                let scale = if exponent >= 0 {
                    base.wrapping_shl(exponent as u32)
                } else {
                    base.wrapping_shr((-exponent) as u32)
                };
                values.extend(line.iter().map(|value| value.wrapping_mul(scale)));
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

fn inverse_axis(axis: Axis, low: &Band, high: &Band, horizontal: bool) -> Result<Band, Error> {
    let size = axis.size;
    let low_count = size.div_ceil(2) + usize::from(axis.after && size.is_multiple_of(2));
    let high_count = size / 2 + usize::from(axis.before) + usize::from(axis.after);
    if horizontal {
        if low.width < low_count || (size > 1 && high.width < high_count) {
            return Err(InvalidCrxMedia);
        }
        let rows = low.values.len() / low.width;
        let mut values = Vec::with_capacity(size * rows);
        for y in 0..rows {
            let lo = low.row(y)?;
            if size == 1 {
                values.push(lo[0]);
                continue;
            }
            let hi = high.row(y)?;
            let start = usize::from(axis.before);
            let mut even = undo_update(lo[0], hi[0], hi[start]);
            values.push(even);
            for (i, &low) in lo.iter().enumerate().take(low_count).skip(1) {
                let current = start + i - 1;
                let next = (current + 1).min(high_count - 1);
                let next_even = undo_update(low, hi[current], hi[next]);
                values.push(undo_prediction(hi[current], even, next_even));
                if 2 * i < size {
                    values.push(next_even);
                }
                even = next_even;
            }
            if size.is_multiple_of(2) && !axis.after {
                values.push(even.wrapping_add(hi[start + size / 2 - 1]));
            }
        }
        return Ok(Band {
            width: size,
            values,
        });
    }

    let width = low.width;
    let mut values = vec![0; size * width];
    if size == 1 {
        values.copy_from_slice(low.row(0)?);
        return Ok(Band { width, values });
    }
    let start = usize::from(axis.before);
    let mut even = vec![0; width];
    let left = high.row(0)?;
    let right = high.row(start)?;
    let lo = low.row(0)?;
    if axis.before {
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
        for x in 0..width {
            even[x] = undo_update(lo[x], left[x], right[x]);
        }
    }
    values[..width].copy_from_slice(&even);
    for i in 1..low_count {
        let current = start + i - 1;
        let left = high.row(current)?;
        let right = high.row((current + 1).min(high_count - 1))?;
        let lo = low.row(i)?;
        let odd_row = (2 * i - 1) * width;
        for x in 0..width {
            let next_even = undo_update(lo[x], left[x], right[x]);
            values[odd_row + x] = undo_prediction(left[x], even[x], next_even);
            even[x] = next_even;
        }
        if 2 * i < size {
            values[odd_row + width..odd_row + 2 * width].copy_from_slice(&even);
        }
    }
    if size.is_multiple_of(2) && !axis.after {
        let last = high.row(start + size / 2 - 1)?;
        for (value, (even, high)) in values[(size - 1) * width..]
            .iter_mut()
            .zip(even.into_iter().zip(last))
        {
            *value = even.wrapping_add(*high);
        }
    }
    if axis.after {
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
        let low = inverse_axis(Axis { size: width, ..x }, &ll, &hl, true)?;
        let high = inverse_axis(Axis { size: width, ..x }, &lh, &hh, true)?;
        ll = inverse_axis(Axis { size: height, ..y }, &low, &high, false)?;
    }
    Ok(ll.values)
}
