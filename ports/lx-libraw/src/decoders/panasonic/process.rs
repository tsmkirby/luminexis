// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw metadata/identify.cpp, utils/open.cpp, and tables/colordata.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{tag, Rw2};
use crate::processing::{camera_coefficients, BayerCfa, BayerProcess, ProcessMode, RgbHistogram};
use crate::raw2image::{BayerGeometry, Image};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

const COEFFICIENTS: &[(&[u8], [i16; 9])] = &[
    (
        b"DC-S1R",
        [11822, -5321, -1249, -5958, 15114, 766, -614, 1264, 7043],
    ),
    (
        b"DC-S5M2",
        [10308, -4206, -783, -4088, 12102, 2229, -125, 1051, 5912],
    ),
    (
        b"DMC-FZ200",
        [8112, -2563, -740, -3730, 11784, 2197, -941, 2075, 4933],
    ),
    (
        b"DMC-LX3",
        [8128, -2668, -655, -6134, 13307, 3161, -1782, 2568, 6083],
    ),
    (
        b"DMC-LX5",
        [10909, -4295, -948, -1333, 9306, 2399, 22, 1738, 4582],
    ),
    (
        b"DMC-LX7",
        [10148, -3743, -991, -2837, 11366, 1659, -701, 1893, 4899],
    ),
];

impl Rw2<'_> {
    /// Process the supported RW2 and RWL Bayer layouts using default LibRaw settings.
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let number = |id| tag(&self.tags, id).and_then(|field| field.unsigned(0));
        let model = tag(&self.tags, 272).ok_or(UnsupportedFormat)?.bytes;
        let model = model
            .split(|&value| value == 0)
            .next()
            .unwrap_or_default()
            .trim_ascii_end();
        let model = match model {
            b"V-LUX 4" => b"DMC-FZ200".as_slice(),
            b"D-LUX 4" => b"DMC-LX3".as_slice(),
            b"D-LUX 5" => b"DMC-LX5".as_slice(),
            b"D-LUX 6" => b"DMC-LX7".as_slice(),
            _ => model,
        };
        let (_, coefficients) = COEFFICIENTS
            .iter()
            .find(|(prefix, _)| model.starts_with(prefix))
            .ok_or(UnsupportedFormat)?;
        let mut xyz = [[0.; 3]; 4];
        for (value, &coefficient) in xyz.iter_mut().flatten().zip(coefficients) {
            *value = f32::from(coefficient) * 0.0001;
        }
        let mut pre_mul = [1., 1., 1., 0.];
        let mut rgb_cam = [[0.; 4]; 3];
        camera_coefficients(xyz, &mut pre_mul, &mut rgb_cam);
        let width = number(5).unwrap_or(0) + number(7).unwrap_or(self.width);
        let height = (number(6).unwrap_or(self.height) + 12).min(self.height);
        if !(22..=self.width).contains(&width) || height < 22 {
            return Err(InvalidRawImage);
        }
        let filters = match number(9) {
            Some(1) => 0xb4b4_b4b4,
            Some(2) => 0xe1e1_e1e1,
            Some(3) => 0x4b4b_4b4b,
            Some(4) => 0x1e1e_1e1e,
            _ => return Err(UnsupportedFormat),
        };
        let encoding = number(45).unwrap_or(0);
        let [red, green, blue] = [28, 29, 30].map(|id| number(id).unwrap_or(0) as u16);
        let mut black = [red, green, blue, green];
        let declared_black = !black.contains(&0);
        let white = if matches!(encoding, 6..=8) {
            [14, 15, 16]
                .into_iter()
                .map(|id| match number(id).unwrap_or(0) {
                    16383 => 16319,
                    4095 => 4079,
                    limit => limit as u32,
                })
                .max()
                .filter(|&limit| limit > 0)
                .ok_or(InvalidRawImage)?
        } else {
            black = if declared_black {
                black.map(|value| value.saturating_add(if encoding == 4 { 15 } else { 0 }))
            } else {
                [15; 4]
            };
            if model.starts_with(b"DMC-FZ200") {
                4095
            } else {
                (1 << self.precision) - 1
            }
        };
        BayerProcess {
            geometry: BayerGeometry {
                raw_width: self.width as u16,
                raw_height: self.height as u16,
                pitch_bytes: self.width as u32 * 2,
                width: width as u16,
                height: height as u16,
                left_margin: 0,
                top_margin: 0,
                filters,
            },
            pre_mul,
            rgb_cam,
            black,
            common: u32::from(black.into_iter().min().unwrap()),
            repeat: None,
            white,
            raw_color: false,
            zero_is_bad: encoding != 5 || !declared_black,
        }
        .run(mosaic, mode, workers)
    }
}
