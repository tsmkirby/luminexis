// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's RAF data generation, Bayer crops and calibration tables.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{Decoder, Raf};
use crate::processing::{
    adobe_camera_coefficients, BayerCfa, BayerProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{BayerGeometry, Image};
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

impl Raf<'_> {
    /// Process the supported conventional Bayer RAF layouts.
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let cfa = self.bayer.ok_or(UnsupportedFormat)?;
        let (width, height, left, top, white, coefficients) = match self.model {
            b"GFX100S" | b"GFX 100S"
                if self.width == 11808
                    && self.height > 8
                    && self.decoder == Decoder::Compressed =>
            {
                (
                    self.width - 146,
                    self.height - 8,
                    0,
                    2,
                    0x3e00,
                    [16212, -8423, -1583, -4336, 12583, 1937, -195, 726, 6199],
                )
            }
            b"FinePix X100" if self.decoder == Decoder::Packed12 => {
                let data = self.raf_sizes.ok_or(UnsupportedFormat)?;
                // Generation 1 stores active width/height at the start of RAFData.
                let width = Order::Little.u32(data) as usize;
                let height = Order::Little.u32(&data[4..]) as usize;
                if !(22..=self.width).contains(&width) || !(22..=self.height).contains(&height) {
                    return Err(UnsupportedFormat);
                }
                let left = (self.width - width) / 4 * 2;
                let top = (self.height - height) / 4 * 2;
                (
                    width,
                    height,
                    left,
                    top,
                    4095,
                    [12161, -4457, -1069, -5034, 12874, 2400, -795, 1724, 6904],
                )
            }
            _ => return Err(UnsupportedFormat),
        };
        let mut black = [0; 4];
        if let Some(pattern) = self.black_pattern {
            if pattern.count != 4 {
                return Err(UnsupportedFormat);
            }
            for position in 0..4 {
                black[cfa.channel(position / 2, position % 2)] =
                    pattern.real(position).ok_or(InvalidRawImage)? as u16;
            }
        }
        let (pre_mul, rgb_cam) = adobe_camera_coefficients(coefficients);
        BayerProcess {
            geometry: BayerGeometry {
                raw_width: self.width as u16,
                raw_height: self.height as u16,
                pitch_bytes: self.width as u32 * 2,
                width: width as u16,
                height: height as u16,
                left_margin: left as u16,
                top_margin: top as u16,
                filters: cfa.filters,
            },
            pre_mul,
            rgb_cam,
            black,
            white,
            common: u32::from(black.into_iter().min().unwrap()),
            repeat: None,
            raw_color: false,
            zero_is_bad: false,
        }
        .run(mosaic, mode, workers)
    }
}
