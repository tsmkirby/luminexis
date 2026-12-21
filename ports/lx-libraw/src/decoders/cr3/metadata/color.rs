// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/metadata/canon.cpp and src/utils/utils_dcraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::tables::Calibration;
use super::TiffTag;
use crate::Error;

#[derive(Debug, Clone)]
pub struct Color {
    pub cam_mul: [f32; 4],
    pub pre_mul: [f32; 4],
    pub rgb_cam: [[f32; 4]; 3],
    pub cam_xyz: [[f32; 3]; 4],
    pub black: u32,
    pub cblack: [u32; 4],
    pub black_stat: [u32; 8],
    pub maximum: u32,
    pub linear_max: [i32; 4],
    pub raw_bps: u32,
    pub wb_coeffs: [[i32; 4]; 256],
    pub wbct_coeffs: [[f32; 5]; 64],
}

impl Default for Color {
    fn default() -> Self {
        Self {
            cam_mul: [0.0, 1.0, 0.0, 0.0],
            pre_mul: [1.0, 1.0, 1.0, 0.0],
            rgb_cam: std::array::from_fn(|i| std::array::from_fn(|j| f32::from(i == j))),
            cam_xyz: [[0.0; 3]; 4],
            black: 0,
            cblack: [0; 4],
            black_stat: [0; 8],
            maximum: 0,
            linear_max: [0; 4],
            raw_bps: 0,
            wb_coeffs: [[0; 4]; 256],
            wbct_coeffs: [[0.0; 5]; 64],
        }
    }
}

#[derive(Debug, Default)]
pub struct CanonColor {
    pub version: i32,
    pub subversion: i32,
    pub channel_black: [u32; 4],
    pub average_black: i32,
    pub normal_white: i32,
    pub specular_white: i32,
}

impl CanonColor {
    pub(super) fn read(&mut self, tag: TiffTag<'_>, color: &mut Color) -> Result<(), Error> {
        if tag.count <= 500 {
            return Ok(());
        }
        let word = |offset| tag.word(offset).ok_or(Error::InvalidAtom);
        self.subversion = i32::from(word(0)?);
        let (version, as_shot, presets, temperatures, fallback, black) = match tag.count {
            1816 | 1820 | 1824 => (9, 0x47, 0x88, 0x10a, 0x149, 0x318),
            1770 | 2024 | 3656 => (10, 0x55, 0x96, 0x118, 0x157, 0x326),
            3778 | 3973 => (11, 0x69, 0xcd, 0x12c, 0x16b, 0x27c),
            4528 => (12, 0x69, 0x6e, 0x140, 0x17f, 0x290),
            _ => return Ok(()),
        };
        let rggb = |offset| -> Result<[u16; 4], Error> {
            Ok([
                word(offset)?,
                word(offset + 1)?,
                word(offset + 3)?,
                word(offset + 2)?,
            ])
        };
        self.version = version;
        color.cam_mul = rggb(as_shot)?.map(f32::from);
        color.wb_coeffs[82] = rggb(as_shot + 5)?.map(i32::from);
        color.wb_coeffs[110] = rggb(as_shot + 10)?.map(i32::from);

        for (index, offset) in [(1, 0), (11, 5), (10, 10), (3, 15), (14, 20), (4, 30)] {
            color.wb_coeffs[index] = rggb(presets + offset)?.map(i32::from);
        }
        for (i, coeffs) in color.wbct_coeffs[..15].iter_mut().enumerate() {
            let offset = temperatures + i * 4;
            *coeffs = [
                f32::from(word(offset + 3)?),
                1024.0 / f32::from(word(offset + 1)?.max(1)),
                1.0,
                1024.0 / f32::from(word(offset + 2)?.max(1)),
                1.0,
            ];
        }

        self.channel_black = rggb(black)?.map(u32::from);
        let mut sum = self.channel_black.iter().sum::<u32>();
        if sum / 4 == 0 {
            self.channel_black = rggb(fallback)?.map(u32::from);
            sum += self.channel_black.iter().sum::<u32>();
        }
        self.average_black = (sum / 4) as i32;
        self.normal_white = i32::from(word(black + 4)?);
        self.specular_white = i32::from(word(black + 5)?);
        color.linear_max.fill(self.specular_white);
        Ok(())
    }
}

impl Color {
    pub(super) fn apply_calibration(&mut self, calibration: &Calibration) {
        if calibration.black > 0
            || (calibration.black < 0 && self.black == 0 && self.cblack.iter().sum::<u32>() < 4)
        {
            self.black = calibration.black.unsigned_abs();
            self.cblack = [0; 4];
        }
        self.maximum = calibration.maximum;
        if calibration.matrix[0] == 0 {
            return;
        }
        for (row, coefficients) in self
            .cam_xyz
            .iter_mut()
            .zip(calibration.matrix.as_chunks::<3>().0)
        {
            for (value, &coefficient) in row.iter_mut().zip(coefficients) {
                // The shipped build strength-reduces division by 10000.f to this multiply.
                *value = coefficient as f32 * 0.0001_f32;
            }
        }
        let xyz_rgb = [
            [0.4124564, 0.3575761, 0.1804375],
            [0.2126729, 0.7151522, 0.0721750],
            [0.0193339, 0.1191920, 0.9503041],
        ];
        let mut cam_rgb = [[0.0; 3]; 3];
        for (i, row) in cam_rgb.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                for (k, xyz) in xyz_rgb.iter().enumerate() {
                    *value += f64::from(self.cam_xyz[i][k]) * xyz[j];
                }
            }
            let sum = row.iter().sum::<f64>();
            if sum > 0.00001 {
                self.pre_mul[i] = (1.0 / sum) as f32;
                for value in row {
                    *value /= sum;
                }
            } else {
                *row = [0.0; 3];
            }
        }
        let inverse = pseudoinverse(cam_rgb);
        for (i, row) in self.rgb_cam.iter_mut().enumerate() {
            for (value, column) in row.iter_mut().zip(inverse) {
                *value = column[i] as f32;
            }
        }
    }
}

fn pseudoinverse(input: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut work = [[0.0; 6]; 3];
    for (i, row) in work.iter_mut().enumerate() {
        row[i + 3] = 1.0;
        for (j, value) in row[..3].iter_mut().enumerate() {
            for sample in input {
                *value += sample[i] * sample[j];
            }
        }
    }
    for i in 0..3 {
        let pivot = work[i][i];
        if pivot.abs() > f64::from(0.00001_f32) {
            for value in &mut work[i] {
                *value /= pivot;
            }
        }
        let normalized = work[i];
        for (k, row) in work.iter_mut().enumerate() {
            if k != i {
                let scale = row[i];
                for (value, coefficient) in row.iter_mut().zip(normalized) {
                    *value -= coefficient * scale;
                }
            }
        }
    }
    std::array::from_fn(|i| {
        std::array::from_fn(|j| work[j][3..].iter().zip(input[i]).map(|(a, b)| a * b).sum())
    })
}
