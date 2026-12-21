// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/decoders/load_mfbacks.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{long, Calibration};
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage};

impl Calibration {
    pub(super) fn output_polynomial(
        &self,
        pixels: &mut [u16],
        data: &[u8],
        order: Order,
        temperature: f32,
    ) -> Result<(), Error> {
        let polynomial = data.get(4..36).ok_or(InvalidRawImage)?;
        let words = polynomial.as_chunks::<4>().0;
        let [_, constant, _, linear, _, quadratic, scale, reference] =
            std::array::from_fn(|index| f32::from_bits(order.u32(&words[index])));
        // The shipped GCC object adds the unit term to poly[3] first.
        let linear = (temperature - reference) * scale + (linear + 1.0);
        let curve: Vec<_> = (0..65536)
            .map(|value| {
                let x = value as f32;
                ((quadratic * x + linear) * x + constant) as u16
            })
            .collect();
        for row in pixels.chunks_exact_mut(usize::from(self.geometry.raw_width)) {
            for sample in row.iter_mut().skip(self.split_col) {
                *sample = curve[usize::from(*sample)];
            }
        }
        Ok(())
    }

    pub(super) fn column_calibration(
        &self,
        pixels: &mut [u16],
        data: &[u8],
        order: Order,
    ) -> Result<(), Error> {
        let head = |index| long(order, data, index).map(|value| (value & 0x7fff) as usize);
        let points = head(1)?;
        let columns = head(3)?;
        let first = points * columns;
        let second = head(2)? * head(4)?;
        if !(1..=10_240_000).contains(&first) || !(1..=10_240_000).contains(&second) {
            return Err(InvalidRawImage);
        }
        // Both sets are contiguous. The last column interpolates into the second set.
        if second < points {
            return Err(InvalidRawImage);
        }
        let count = first + second;
        let values = data.get(38..38 + count * 4).ok_or(InvalidRawImage)?;
        let knots = data
            .get(38 + count * 4..38 + count * 6)
            .ok_or(InvalidRawImage)?;
        let values: Vec<_> = values
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| f32::from_bits(order.u32(word)))
            .collect();
        let knots: Vec<_> = knots
            .as_chunks::<2>()
            .0
            .iter()
            .map(|word| order.u16(word))
            .collect();
        let width = usize::from(self.geometry.raw_width);
        let positions: Vec<_> = (0..width)
            .map(|col| {
                let coordinate = col as f32 * columns as f32 / width as f32;
                let index = coordinate as usize;
                (
                    index * points,
                    index as f32 + (1.0 - coordinate),
                    coordinate - index as f32,
                )
            })
            .collect();
        for (row, samples) in pixels.chunks_exact_mut(width).enumerate() {
            for (sample, &(start, left, right)) in samples.iter_mut().zip(&positions) {
                let half = f32::from(*sample) * 0.5;
                let low = column_gain(&knots, &values, start, points, half);
                let high = column_gain(&knots, &values, start + points, points, half);
                *sample = (((low * left + high * right) * row as f32 + half) * 2.0) as u16;
            }
        }
        Ok(())
    }
}

fn column_gain(knots: &[u16], values: &[f32], start: usize, points: usize, sample: f32) -> f32 {
    let Some(column) = knots.get(start..start + points) else {
        return 0.0;
    };
    let mut index = 0;
    for (point, &knot) in column.iter().enumerate() {
        index = point;
        if sample < f32::from(knot) {
            if point > 0 && knot != column[point - 1] {
                let fraction =
                    (f32::from(knot) - sample) / (f32::from(knot) - f32::from(column[point - 1]));
                let at = start + point;
                return fraction * values[at - 1] + values[at] * (1.0 - fraction);
            }
            break;
        }
    }
    values[start + index]
}
