// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's Sony identification, TIFF metadata and colour tables.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{Decoder, Sensor, Sony};
use crate::processing::{
    adobe_camera_coefficients, adobe_camera_coefficients_four, compensate_applied_white_balance,
    BayerCfa, BayerProcess, ColorProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{masked_black_levels, BayerGeometry, Image};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

impl Sony<'_> {
    /// Process the supported Sony Bayer and tiled YCbCr RAW layouts.
    pub fn process(
        &self,
        sensor: Sensor,
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        if self.decoder == Decoder::Srf {
            let Sensor::Mosaic(mosaic) = sensor else {
                return Err(InvalidRawImage);
            };
            return self.process_srf(&mosaic, mode, workers);
        }
        let (width, height, coefficients) = match self.model {
            b"DSC-R1" if self.width == 3984 => (
                3925,
                self.height,
                [8512, -2641, -694, -8042, 15670, 2526, -1821, 2117, 7414],
            ),
            b"ILCE-7RM5" if self.width == 9600 => (
                self.width - 36,
                self.height,
                [8200, -2976, -719, -4296, 12053, 2532, -429, 1282, 5774],
            ),
            b"ILCE-7RM3" | b"ILCE-7RM3A" if self.width == 8000 => (
                self.width - 32,
                self.height,
                [6640, -1847, -503, -5238, 13010, 2474, -993, 1673, 6527],
            ),
            b"ZV-E10M2" if self.width == 6656 && self.height >= 4168 => (
                6240,
                4168,
                [6972, -2408, -600, -4330, 12101, 2515, -388, 1277, 5847],
            ),
            b"ILME-FX2" if self.width == 3584 && self.height >= 2344 => (
                3516,
                2344,
                [7460, -2365, -588, -5687, 13442, 2474, -624, 1156, 6584],
            ),
            b"ILCE-7S" if self.width == 2816 => (
                self.width - 32,
                self.height,
                [5838, -1430, -246, -3497, 11477, 2297, -748, 1885, 5778],
            ),
            b"Lunar" | b"NEX-7" if self.width == 6048 => (
                self.width - 24,
                self.height,
                [5491, -1192, -363, -4951, 12342, 2948, -911, 1722, 7192],
            ),
            b"DSLR-A200" if self.width == 3880 && self.decoder == Decoder::Arw => (
                self.width,
                self.height,
                [9847, -3091, -928, -8485, 16345, 2225, -715, 595, 7103],
            ),
            _ => return Err(UnsupportedFormat),
        };
        let (mut pre_mul, rgb_cam) = adobe_camera_coefficients(coefficients);
        match sensor {
            Sensor::Color4(mut pixels) if self.decoder == Decoder::Ycbcr => {
                if pixels.len() != self.width * self.height {
                    return Err(InvalidRawImage);
                }
                if mode == ProcessMode::Srgb {
                    let gains = self.as_shot.ok_or(UnsupportedFormat)?;
                    let [Some(r), Some(g), Some(b)] = [0, 1, 3].map(|index| gains.word(index))
                    else {
                        return Err(InvalidRawImage);
                    };
                    compensate_applied_white_balance(&mut pre_mul, [r, g, b].map(f32::from));
                }
                for row in 1..height {
                    let start = row * self.width;
                    pixels.copy_within(start..start + width, row * width);
                }
                pixels.truncate(width * height);
                ColorProcess {
                    pre_mul,
                    rgb_cam,
                    white: 17536,
                    black: 1024,
                }
                .run(
                    Image {
                        pixels,
                        width,
                        height,
                    },
                    mode,
                    workers,
                )
            }
            Sensor::Mosaic(mosaic) if self.decoder != Decoder::Ycbcr => {
                let geometry = BayerGeometry {
                    raw_width: self.width as u16,
                    raw_height: self.height as u16,
                    pitch_bytes: self.width as u32 * 2,
                    width: width as u16,
                    height: height as u16,
                    top_margin: 0,
                    left_margin: 0,
                    filters: self
                        .pattern
                        .and_then(|tag| BayerCfa::from_pattern(tag.bytes))
                        .ok_or(UnsupportedFormat)?
                        .filters,
                };
                let black = if let Some(values) = self.black {
                    let [Some(r), Some(g), Some(b), Some(g2)] =
                        [0, 1, 3, 2].map(|index| values.word(index))
                    else {
                        return Err(InvalidRawImage);
                    };
                    [r, g, b, g2]
                } else {
                    self.sr2_black()?
                };
                let precision = if self.decoder == Decoder::Arw2 {
                    14
                } else {
                    self.precision
                };
                BayerProcess {
                    geometry,
                    pre_mul,
                    rgb_cam,
                    black,
                    common: u32::from(black.into_iter().min().unwrap()),
                    white: self.white.unwrap_or((1usize << precision) - 1) as u32,
                    repeat: None,
                    raw_color: false,
                    zero_is_bad: false,
                }
                .run(&mosaic, mode, workers)
            }
            _ => Err(UnsupportedFormat),
        }
    }

    fn process_srf(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let geometry = BayerGeometry {
            raw_width: self.width as u16,
            raw_height: self.height as u16,
            pitch_bytes: self.width as u32 * 2,
            width: 3287,
            height: self.height as u16,
            top_margin: 0,
            left_margin: 6,
            filters: 0x6363_6363,
        };
        let left = usize::from(geometry.left_margin);
        let right = left + usize::from(geometry.width);
        let masks = [
            [0, 0, self.height, left],
            [0, right, self.height, self.width - 17],
        ];
        let black = masked_black_levels(mosaic, geometry, masks)?.ok_or(InvalidRawImage)?;
        let (pre_mul, rgb_cam) = adobe_camera_coefficients_four([
            [7924, -1910, -777],
            [-8226, 15459, 2998],
            [-1517, 2199, 6818],
            [-7242, 11401, 3481],
        ]);
        BayerProcess {
            geometry,
            pre_mul,
            rgb_cam,
            black,
            common: u32::from(black.into_iter().min().unwrap()),
            white: 0x3ff0,
            repeat: None,
            raw_color: false,
            zero_is_bad: false,
        }
        .run_with_colors::<4>(mosaic, mode, workers)
    }
}
