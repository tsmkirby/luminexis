// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/metadata/identify.cpp, src/utils/utils_dcraw.cpp
// and src/tables/colordata.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{Canon, Loader, Sensor};
use crate::processing::{
    adobe_camera_coefficients, BayerCfa, BayerProcess, ColorProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{masked_black_levels, BayerGeometry, Image};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

/// Canon's identified crop and processing calibration, retained across unpack.
pub struct CanonProcessing {
    geometry: BayerGeometry,
    white: u32,
    coefficients: [i16; 9],
    mask: Option<Mask>,
    zero_is_bad: bool,
}

struct Mask {
    left: std::ops::Range<usize>,
    right: std::ops::Range<usize>,
}

impl Canon<'_> {
    pub fn processing(&self) -> Result<CanonProcessing, Error> {
        let mut geometry = BayerGeometry {
            raw_width: self.width as u16,
            raw_height: self.height as u16,
            pitch_bytes: self.width as u32 * 2,
            width: self.width as u16,
            height: self.height as u16,
            left_margin: 0,
            top_margin: 0,
            filters: 0xb4b4_b4b4,
        };
        let mut mask = None;
        let mut zero_is_bad = false;
        let (white, coefficients) = match &self.loader {
            Loader::Packed { data, bits } => {
                let (left, top, right, bottom, edge, coefficients) = match data.len() {
                    12_945_240 => (
                        12,
                        6,
                        52,
                        6,
                        0,
                        [13124, -5329, -1390, -3602, 11658, 1944, -1612, 2863, 4885],
                    ),
                    19_131_120 => (
                        92,
                        16,
                        4,
                        1,
                        4,
                        [13898, -5076, -1447, -1405, 10109, 1297, -244, 1860, 3687],
                    ),
                    30_858_240 => (
                        8,
                        16,
                        56,
                        16,
                        0,
                        [11657, -3781, -1136, -3544, 11262, 2283, -160, 1219, 4700],
                    ),
                    _ => return Err(UnsupportedFormat),
                };
                crop(&mut geometry, left, top, right, bottom);
                mask = Some(Mask {
                    left: 0..usize::from(left),
                    right: self.width - usize::from(right)..self.width - edge,
                });
                zero_is_bad = true;
                ((1 << bits) - 1, coefficients)
            }
            Loader::Ciff { .. }
                if self.model == b"Canon EOS D30" && (self.width, self.height) == (2224, 1456) =>
            {
                crop(&mut geometry, 48, 6, 0, 2);
                mask = jpeg_mask(geometry);
                (
                    4095,
                    [9900, -2771, -1324, -7072, 14229, 3140, -2790, 3344, 8861],
                )
            }
            Loader::Lossless { .. }
                if self.model == b"Canon EOS 6D" && (self.width, self.height) == (5568, 3708) =>
            {
                crop(&mut geometry, 72, 38, 0, 0);
                mask = jpeg_mask(geometry);
                (
                    0x3c82,
                    [7034, -804, -1014, -4420, 12564, 2058, -851, 1994, 5758],
                )
            }
            Loader::Reduced { .. } => {
                geometry.filters = 0;
                let coefficients = match self.model {
                    b"Canon EOS 5D Mark III" => {
                        [6722, -635, -963, -4287, 12460, 2028, -908, 2162, 5668]
                    }
                    b"Canon EOS 6D" => [7034, -804, -1014, -4420, 12564, 2058, -851, 1994, 5758],
                    b"Canon EOS 50D" => [4920, 616, -593, -6493, 13964, 2784, -1774, 3178, 7005],
                    _ => return Err(UnsupportedFormat),
                };
                (0x3fff, coefficients)
            }
            _ => return Err(UnsupportedFormat),
        };
        Ok(CanonProcessing {
            geometry,
            white,
            coefficients,
            mask,
            zero_is_bad,
        })
    }
}

impl CanonProcessing {
    pub fn process(
        &self,
        sensor: Sensor,
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let (pre_mul, rgb_cam) = adobe_camera_coefficients(self.coefficients);
        let geometry = self.geometry;
        match sensor {
            Sensor::Color4(pixels) if geometry.filters == 0 => ColorProcess {
                pre_mul,
                rgb_cam,
                white: self.white,
                black: 0,
            }
            .run(
                Image {
                    width: usize::from(geometry.width),
                    height: usize::from(geometry.height),
                    pixels,
                },
                mode,
                workers,
            ),
            Sensor::Mosaic(mosaic) if geometry.filters != 0 => {
                let black = match &self.mask {
                    Some(mask) => {
                        let top = usize::from(geometry.top_margin);
                        let bottom = top + usize::from(geometry.height);
                        let rectangles = [&mask.left, &mask.right]
                            .map(|span| [top, span.start, bottom, span.end]);
                        masked_black_levels(&mosaic, geometry, rectangles)?.unwrap_or_default()
                    }
                    None => [0; 4],
                };
                BayerProcess {
                    geometry,
                    pre_mul,
                    rgb_cam,
                    black,
                    common: u32::from(black.into_iter().min().unwrap()),
                    repeat: None,
                    white: self.white,
                    raw_color: false,
                    zero_is_bad: self.zero_is_bad,
                }
                .run(&mosaic, mode, workers)
            }
            _ => Err(InvalidRawImage),
        }
    }
}

fn crop(geometry: &mut BayerGeometry, left: u16, top: u16, right: u16, bottom: u16) {
    geometry.left_margin = left;
    geometry.top_margin = top;
    geometry.width -= left + right;
    geometry.height -= top + bottom;
}

fn jpeg_mask(geometry: BayerGeometry) -> Option<Mask> {
    let left = usize::from(geometry.left_margin);
    let width = usize::from(geometry.width);
    Some(Mask {
        left: 2..left.saturating_sub(2),
        right: left + width + 2..usize::from(geometry.raw_width),
    })
}
