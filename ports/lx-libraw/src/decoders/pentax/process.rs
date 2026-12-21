// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw metadata/identify.cpp and tables/colordata.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{maker_note, tag, Pef};
use crate::processing::{camera_coefficients, BayerCfa, BayerProcess, ProcessMode, RgbHistogram};
use crate::raw2image::{BayerGeometry, Image};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

const COEFFICIENTS: &[(&[u8], [i16; 9])] = &[
    (
        b"*istDL2",
        [10504, -2438, -1189, -8603, 16207, 2531, -1022, 863, 12242],
    ),
    (
        b"*istDL",
        [10829, -2838, -1115, -8339, 15817, 2696, -837, 680, 11939],
    ),
    (
        b"*istDS2",
        [10504, -2438, -1189, -8603, 16207, 2531, -1022, 863, 12242],
    ),
    (
        b"*istDS",
        [10371, -2333, -1206, -8688, 16231, 2602, -1230, 1116, 11282],
    ),
    (
        b"*istD",
        [9651, -2059, -1189, -8881, 16512, 2487, -1460, 1345, 10687],
    ),
    (
        b"K10D",
        [9679, -2965, -811, -8622, 16514, 2182, -975, 883, 9793],
    ),
    (
        b"K20D",
        [9427, -2714, -868, -7493, 16092, 1373, -2199, 3264, 7180],
    ),
    (
        b"K-x",
        [8843, -2837, -625, -5025, 12644, 2668, -411, 1234, 7410],
    ),
    (
        b"K-r",
        [9895, -3077, -850, -5304, 13035, 2521, -883, 1768, 6936],
    ),
    (
        b"K-5 II",
        [8170, -2725, -639, -4440, 12017, 2744, -771, 1465, 6599],
    ),
    (
        b"K-5",
        [8713, -2833, -743, -4342, 11900, 2772, -722, 1543, 6247],
    ),
    (
        b"645D",
        [10646, -3593, -1158, -3329, 11699, 1831, -667, 2874, 6287],
    ),
];

impl Pef<'_> {
    /// Process the supported Pentax Bayer layouts using default LibRaw settings.
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let make = tag(&self.root, 271).ok_or(UnsupportedFormat)?.bytes;
        let model = tag(&self.root, 272).ok_or(UnsupportedFormat)?.bytes;
        let model = model.split(|&byte| byte == 0).next().unwrap_or_default();
        let samsung = make
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"SAMSUNG"));
        let model = model.strip_prefix(b"PENTAX ").unwrap_or(model);
        let compact = model
            .iter()
            .copied()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect::<Vec<_>>();
        let mut camera_id = 0;
        let mut black = [0u16; 4];
        if !samsung {
            if let Ok(note) = maker_note(self.data, self.order, &self.root) {
                for entry in note.tags() {
                    let entry = entry?;
                    match entry.id {
                        5 => camera_id = entry.long(0).ok_or(InvalidRawImage)?,
                        0x0200 => {
                            for (channel, index) in [0, 1, 3, 2].into_iter().enumerate() {
                                black[channel] = entry.word(index).ok_or(InvalidRawImage)?;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let (mut width, mut height) = (self.width, self.height);
        let (mut left, mut top) = (0, 0);
        let mut filters = match tag(&self.raw_tags, 33422).map(|tag| tag.bytes) {
            Some([0, 1, 1, 2]) => 0x9494_9494,
            Some([1, 0, 2, 1]) => 0x6161_6161,
            Some([1, 2, 0, 1]) => 0x4949_4949,
            Some([2, 1, 1, 0]) => 0x1616_1616,
            None => 0x9494_9494,
            _ => return Err(UnsupportedFormat),
        };
        match (width, height, camera_id) {
            (3936, 2624, _) => (width, height) = (3896, 2616),
            (4864, 3136, _) => (width, height, filters) = (4688, 3124, 0x1616_1616),
            (4352, _, 0x12dfe | 0x12e6c) => (width, filters) = (4309, 0x1616_1616),
            (4960.., _, 0x12e76 | 0x12f70 | 0x12f71) => {
                (width, left, filters) = (4950, 10, 0x1616_1616)
            }
            (7424, _, 0x12e08) => {
                (width, height, left, top, filters) = (7328, 5501, 48, 30, 0x1616_1616)
            }
            (_, _, 0x12aa2) => height -= 2,
            _ => {}
        }
        if width + left > self.width || height + top > self.height {
            return Err(InvalidRawImage);
        }
        filters |= ((filters >> 2 & 0x2222_2222) | (filters << 2 & 0x8888_8888)) & (filters << 1);
        let mut pre_mul = [1., 1., 1., 0.];
        let mut rgb_cam = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
        if !samsung {
            let (_, coefficients) = COEFFICIENTS
                .iter()
                .find(|(prefix, _)| {
                    if prefix.starts_with(b"*ist") {
                        compact.starts_with(prefix)
                    } else {
                        model.starts_with(prefix)
                    }
                })
                .ok_or(UnsupportedFormat)?;
            let mut xyz = [[0.; 3]; 4];
            for (value, &coefficient) in xyz.iter_mut().flatten().zip(coefficients) {
                *value = f32::from(coefficient) * 0.0001;
            }
            camera_coefficients(xyz, &mut pre_mul, &mut rgb_cam);
        }
        let white = if !samsung && model.starts_with(b"645D") {
            0x3e00
        } else {
            (1 << self.precision) - 1
        };
        let geometry = BayerGeometry {
            raw_width: self.width as u16,
            raw_height: self.height as u16,
            pitch_bytes: (self.width * 2) as u32,
            width: width as u16,
            height: height as u16,
            left_margin: left as u16,
            top_margin: top as u16,
            filters,
        };
        BayerProcess {
            geometry,
            pre_mul,
            rgb_cam,
            black,
            common: u32::from(black.into_iter().min().unwrap()),
            repeat: None,
            white,
            raw_color: samsung,
            zero_is_bad: false,
        }
        .run(mosaic, mode, workers)
    }
}
