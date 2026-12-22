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
        // LibRaw master src/metadata/canon.cpp: ColorData length 3778/3973 with
        // SubVer 65 (PowerShot V1, R50 V) or 66 (EOS R6 Mark III, C50) uses the
        // ColorData 12 black/white offsets. Flash WB skip is 2 bytes, not 12.
        let (version, as_shot, presets, temperatures, fallback, black, flash) = match tag.count {
            1816 | 1820 | 1824 => (9, 0x47, 0x88, 0x10a, 0x149, 0x318, 30),
            1770 | 2024 | 3656 => (10, 0x55, 0x96, 0x118, 0x157, 0x326, 30),
            3778 | 3973 if matches!(self.subversion, 65 | 66) => {
                (11, 0x69, 0x6e, 0x140, 0x17f, 0x290, 25)
            }
            3778 | 3973 => (11, 0x69, 0xcd, 0x12c, 0x16b, 0x27c, 30),
            4528 => (12, 0x69, 0x6e, 0x140, 0x17f, 0x290, 30),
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

        for (index, offset) in [(1, 0), (11, 5), (10, 10), (3, 15), (14, 20), (4, flash)] {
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
        crate::processing::camera_coefficients(self.cam_xyz, &mut self.pre_mul, &mut self.rgb_cam);
    }
}
