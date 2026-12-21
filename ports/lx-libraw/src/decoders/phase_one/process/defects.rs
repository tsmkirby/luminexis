// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from the sensor defect repair in LibRaw's src/decoders/load_mfbacks.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{Calibration, Order};

const NEIGHBOURS: [(isize, isize); 12] = [
    (-1, -1),
    (-1, 1),
    (1, -1),
    (1, 1),
    (-2, 0),
    (0, -2),
    (0, 2),
    (2, 0),
    (-2, -2),
    (-2, 2),
    (2, -2),
    (2, 2),
];

const COLUMN_NEIGHBOURS: [&[(isize, isize)]; 3] = [
    &[(-2, -2), (-2, 2), (2, -2), (2, 2)],
    &[
        (-2, -4),
        (-4, -2),
        (2, -4),
        (4, -2),
        (-2, 4),
        (-4, 2),
        (2, 4),
        (4, 2),
    ],
    &[(-4, -4), (-4, 4), (4, -4), (4, 4)],
];

const GRADIENTS: [[(isize, isize); 12]; 7] = [
    [
        (-4, -2),
        (4, 2),
        (-3, -1),
        (1, 1),
        (-1, -1),
        (3, 1),
        (-4, -1),
        (0, 1),
        (-2, -1),
        (2, 1),
        (0, -1),
        (4, 1),
    ],
    [
        (-2, -2),
        (2, 2),
        (-3, -1),
        (-1, 1),
        (-1, -1),
        (1, 1),
        (1, -1),
        (3, 1),
        (-2, -1),
        (0, 1),
        (0, -1),
        (2, 1),
    ],
    [
        (-2, -4),
        (2, 4),
        (-1, -3),
        (1, 1),
        (-1, -1),
        (1, 3),
        (-2, -1),
        (0, 3),
        (-1, -2),
        (1, 2),
        (0, -3),
        (2, 1),
    ],
    [
        (0, -2),
        (0, 2),
        (-1, -1),
        (-1, 1),
        (1, -1),
        (1, 1),
        (-1, -2),
        (-1, 2),
        (0, -1),
        (0, -1),
        (1, -2),
        (1, 2),
    ],
    [
        (-2, 4),
        (2, -4),
        (-1, 3),
        (1, -1),
        (-1, 1),
        (1, -3),
        (-2, 1),
        (0, -3),
        (-1, 2),
        (1, -2),
        (0, 3),
        (2, -1),
    ],
    [
        (-2, 2),
        (2, -2),
        (-3, 1),
        (-1, -1),
        (-1, 1),
        (1, -1),
        (1, 1),
        (3, -1),
        (-2, 1),
        (0, -1),
        (0, 1),
        (2, -1),
    ],
    [
        (-4, 2),
        (4, -2),
        (-3, 1),
        (1, -1),
        (-1, 1),
        (3, -1),
        (-4, 1),
        (0, -1),
        (-2, 1),
        (2, -1),
        (0, 1),
        (4, -1),
    ],
];

impl Calibration {
    pub(super) fn defect_records(
        &self,
        pixels: &mut [u16],
        bytes: &[u8],
        order: Order,
        bad_cols: &mut Vec<usize>,
    ) {
        let width = usize::from(self.geometry.raw_width);
        let height = usize::from(self.geometry.raw_height);
        for record in bytes.as_chunks::<8>().0 {
            let col = usize::from(order.u16(record));
            let row = usize::from(order.u16(&record[2..]));
            if col >= width {
                continue;
            }
            match order.u16(&record[4..]) {
                131 | 137 => bad_cols.push(col),
                129 if row < height => {
                    let offset = usize::from(self.channel(row, col) != 1) * 4;
                    if let Some(value) =
                        self.neighbour_average(pixels, row, col, &NEIGHBOURS[offset..offset + 8])
                    {
                        pixels[row * width + col] = value;
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn fix_columns(&self, pixels: &mut [u16], columns: &mut [usize]) {
        columns.sort_unstable();
        let mut previous_isolated = true;
        let width = usize::from(self.geometry.raw_width);
        for (index, &col) in columns.iter().enumerate() {
            let next_isolated = columns.get(index + 1).is_none_or(|&next| next > col + 4);
            for row in 0..usize::from(self.geometry.raw_height) {
                if previous_isolated && next_isolated {
                    pixels[row * width + col] = self.estimate_column_pixel(pixels, row, col);
                } else if let Some(value) = COLUMN_NEIGHBOURS
                    .iter()
                    .find_map(|offsets| self.neighbour_average(pixels, row, col, offsets))
                {
                    pixels[row * width + col] = value;
                }
            }
            previous_isolated = next_isolated;
        }
    }

    fn neighbour_average(
        &self,
        pixels: &[u16],
        row: usize,
        col: usize,
        offsets: &[(isize, isize)],
    ) -> Option<u16> {
        let (mut sum, mut count) = (0, 0);
        for &offset in offsets {
            if let Some(value) = self.sample(pixels, row, col, offset) {
                sum += value;
                count += 1;
            }
        }
        (sum + count / 2)
            .checked_div(count)
            .map(|value| value as u16)
    }

    fn estimate_column_pixel(&self, pixels: &[u16], row: usize, col: usize) -> u16 {
        let at = |offset| self.sample(pixels, row, col, offset).unwrap_or(0);
        let left = at((0, -2));
        let right = at((0, 2));
        let estimates = GRADIENTS.map(|offsets| {
            let samples = offsets.map(at);
            let distance = samples
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| pair[0].abs_diff(pair[1]))
                .sum::<u32>();
            (samples[0] + samples[1], distance)
        });
        let limit = 3 * estimates
            .iter()
            .map(|&(_, distance)| distance)
            .min()
            .unwrap()
            / 2;
        let (mut sum, mut count) = (0, 0);
        for (value, distance) in estimates {
            if distance <= limit {
                sum += value;
                count += 2;
            }
        }
        ((sum + count / 2) / count).clamp(left.min(right), left.max(right)) as u16
    }

    fn sample(
        &self,
        pixels: &[u16],
        row: usize,
        col: usize,
        (dy, dx): (isize, isize),
    ) -> Option<u32> {
        let row = row.checked_add_signed(dy)?;
        let col = col.checked_add_signed(dx)?;
        let width = usize::from(self.geometry.raw_width);
        let height = usize::from(self.geometry.raw_height);
        (row < height && col < width).then(|| u32::from(pixels[row * width + col]))
    }
}
