// Derived from libjpeg-turbo 3.2.1 jdcoefct.c.
// See LICENSE.md and README.ijg.

use crate::marker::Input;
use crate::{Block, CoefficientImage, CoefficientPlane, ErrorKind, Result};

use super::Scan;

const FREQUENCIES: [usize; 10] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24];
const DC_INTERPOLATION: [[i16; 25]; 10] = [
    [
        -1, -1, 0, 1, 1, -3, 13, 0, -13, 3, -3, 38, 0, -38, 3, -3, 13, 0, -13, 3, -1, -1, 0, 1, 1,
    ],
    [
        -1, -3, -3, -3, -1, -1, 13, 38, 13, -1, 0, 0, 0, 0, 0, 1, -13, -38, -13, 1, 1, 3, 3, 3, 1,
    ],
    [
        0, 0, 1, 0, 0, 0, 2, 7, 2, 0, 0, -5, -14, -5, 0, 0, 2, 7, 2, 0, 0, 0, 1, 0, 0,
    ],
    [
        -1, 0, 0, 0, 1, 0, 9, 0, -9, 0, 0, 0, 0, 0, 0, 0, -9, 0, 9, 0, 1, 0, 0, 0, -1,
    ],
    [
        0, 0, 0, 0, 0, 0, 2, -5, 2, 0, 1, 7, -14, 7, 1, 0, 2, -5, 2, 0, 0, 0, 0, 0, 0,
    ],
    [
        0, 0, 0, 0, 0, 0, 1, 0, -1, 0, 0, 2, 0, -2, 0, 0, 1, 0, -1, 0, 0, 0, 0, 0, 0,
    ],
    [
        0, 0, 0, 0, 0, 0, 1, -3, 1, 0, 0, 0, 0, 0, 0, 0, -1, 3, -1, 0, 0, 0, 0, 0, 0,
    ],
    [
        0, 0, 0, 0, 0, 0, 1, 0, -1, 0, 0, -3, 0, 3, 0, 0, 1, 0, -1, 0, 0, 0, 0, 0, 0,
    ],
    [
        0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, -1, -2, -1, 0, 0, 0, 0, 0, 0,
    ],
    [
        -2, -6, -8, -6, -2, -6, 6, 42, 6, -6, -8, 42, 152, 42, -8, -6, 6, 42, 6, -6, -2, -6, -8,
        -6, -2,
    ],
];

const AC_ESTIMATES: [[i16; 25]; 5] = [
    [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -7, 50, 0, -50, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
    [
        0, 0, -7, 0, 0, 0, 0, 50, 0, 0, 0, 0, 0, 0, 0, 0, 0, -50, 0, 0, 0, 0, 7, 0, 0,
    ],
    [
        0, 0, -1, 0, 0, 0, 0, 13, 0, 0, 0, 0, -24, 0, 0, 0, 0, 13, 0, 0, 0, 0, -1, 0, 0,
    ],
    [
        0, -1, 0, 1, 0, -1, 10, 0, -10, 1, 0, 0, 0, 0, 0, 1, -10, 0, 10, -1, 0, 1, 0, -1, 0,
    ],
    [
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, -1, 13, -24, 13, -1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ],
];

pub(crate) struct Smoothing {
    pub(crate) components: Vec<Component>,
}

pub(crate) struct Component {
    precision: [i8; 10],
    padded_width: usize,
    padded_height: usize,
    dc: Vec<i16>,
}

impl Smoothing {
    pub(super) fn new(image: &CoefficientImage, input: &Input<'_>) -> Result<Self> {
        let components = image
            .components
            .iter()
            .map(|plane| {
                let h = usize::from(plane.horizontal_sampling);
                let v = usize::from(plane.vertical_sampling);
                let padded_width = plane.blocks_wide.div_ceil(h) * h;
                let padded_height = plane.blocks_high.div_ceil(v) * v;
                let count = padded_width * padded_height;
                let mut dc = Vec::new();
                dc.try_reserve_exact(count)
                    .map_err(|_| input.error(ErrorKind::ResourceLimit))?;
                dc.resize(count, 0);
                Ok(Component {
                    precision: [-1; 10],
                    padded_width,
                    padded_height,
                    dc,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self { components })
    }

    pub(super) fn update(&mut self, scan: &Scan) {
        if scan.start < FREQUENCIES.len() {
            let end = scan.end.min(FREQUENCIES.len() - 1);
            for component in &scan.components {
                self.components[component.index].precision[scan.start..=end].fill(scan.low as i8);
            }
        }
    }

    pub(crate) fn applicable(&self, image: &CoefficientImage) -> bool {
        self.components
            .iter()
            .zip(&image.components)
            .all(|(smoothing, plane)| {
                smoothing.precision[0] >= 0
                    && plane.quantization.as_ref().is_some_and(|table| {
                        FREQUENCIES.iter().all(|&position| table[position] != 0)
                    })
            })
            && self.components.iter().any(|smoothing| {
                smoothing.precision[1..]
                    .iter()
                    .any(|&precision| precision != 0)
            })
    }
}

impl Component {
    pub(super) fn padding(&mut self, x: usize, y: usize) -> &mut i16 {
        &mut self.dc[y * self.padded_width + x]
    }

    pub(crate) fn block(
        &self,
        plane: &CoefficientPlane,
        x: usize,
        y: usize,
        first: usize,
    ) -> Block {
        let quantization = plane
            .quantization
            .as_ref()
            .expect("smoothing requires a quantization table");
        let mut block = plane.blocks[y * plane.blocks_wide + x];
        let interpolate_dc = self.precision[1..].iter().all(|&precision| precision == -1);
        let vertical = usize::from(plane.vertical_sampling);
        let mcu_row = y / vertical;
        let mcu_rows = self.padded_height / vertical;
        let block_rows = if mcu_row + 1 == mcu_rows {
            plane.blocks_high - mcu_row * vertical
        } else {
            vertical
        };
        // The coefficient controller computes its edge checks with the last
        // iMCU row's visible block count, which can differ from its stride.
        let logical_row = (mcu_row * block_rows + y % vertical) as isize;
        let logical_last = (mcu_rows * block_rows - 1) as isize;
        let dc: [i32; 25] = std::array::from_fn(|i| {
            let offset = (i as isize / 5 - 2).clamp(-logical_row, logical_last - logical_row);
            let y = (y as isize + offset) as usize;
            let x = (x as isize + i as isize % 5 - 2)
                .clamp(first as isize, (plane.blocks_wide - 1) as isize)
                as usize;
            let value = if y < plane.blocks_high {
                plane.blocks[y * plane.blocks_wide + x][0]
            } else {
                self.dc[y * self.padded_width + x]
            };
            i32::from(value)
        });

        let estimate = |weights: &[i16; 25], q: u16, precision: i8| {
            let weighted: i32 = weights
                .iter()
                .zip(dc)
                .map(|(&weight, sample)| i32::from(weight) * sample)
                .sum();
            let numerator = weighted.wrapping_mul(i32::from(quantization[0]));
            let q = i32::from(q);
            let mut predicted = (numerator.wrapping_abs().wrapping_add(q << 7)) / (q << 8);
            if precision > 0 {
                predicted = predicted.min((1 << precision) - 1);
            }
            (numerator.signum() * predicted) as i16
        };
        let filters: &[[i16; 25]] = if interpolate_dc {
            &DC_INTERPOLATION[..9]
        } else {
            &AC_ESTIMATES
        };
        for (i, weights) in filters.iter().enumerate() {
            let precision = self.precision[i + 1];
            let position = FREQUENCIES[i + 1];
            if precision != 0 && block[position] == 0 {
                block[position] = estimate(weights, quantization[position], precision);
            }
        }
        if interpolate_dc {
            block[0] = estimate(&DC_INTERPOLATION[9], quantization[0], 0);
        }
        block
    }
}
