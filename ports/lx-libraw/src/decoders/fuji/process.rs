// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's RAF data generation, Bayer crops and calibration tables.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{Decoder, Raf};
use crate::processing::{
    adobe_camera_coefficients, convert_to_rgb_with_workers, default_scale_gains,
    scale_colors_samples, scale_without_black, xtrans_interpolate, BayerCfa, BayerProcess,
    ProcessMode, RgbHistogram,
};
use crate::raw2image::{BayerGeometry, Image};
use crate::tiff::Order;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

impl Raf<'_> {
    /// Process supported Bayer, SuperCCD and X-Trans RAF layouts.
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        if let Some(pattern) = self.xtrans {
            return self.process_xtrans(mosaic, pattern, mode, workers);
        }
        if let Some(layout) = self.rotated_layout {
            if !matches!(
                self.model,
                b"GFX100S" | b"GFX 100S" | b"FinePix X100" | b"FinePix F550EXR"
            ) {
                return self.process_superccd(mosaic, layout, mode, workers);
            }
        }
        let cfa = self.bayer.ok_or(UnsupportedFormat)?;
        let (width, height, left, top, white, coefficients) = match self.model {
            b"FinePix F550EXR" if self.width == 3328 => (
                self.width - 66,
                self.height,
                34,
                0,
                4095,
                [13690, -5358, -1474, -3369, 11600, 1998, -132, 1554, 4395],
            ),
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
        let mut black = if self.model == b"FinePix F550EXR" {
            [256; 4]
        } else {
            [0; 4]
        };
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

    fn process_superccd(
        &self,
        mosaic: &[u16],
        layout: bool,
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let (mut width, mut height) = self.active_size.ok_or(UnsupportedFormat)?;
        let (coefficients, white) = match self.model {
            b"FinePixS2Pro" => {
                (width, height) = (2880, 2144);
                (
                    [12741, -4916, -1420, -8510, 16791, 1715, -1767, 2302, 7771],
                    4095,
                )
            }
            b"FinePix S5000" => (
                [8754, -2732, -1019, -7204, 15069, 2276, -1702, 2334, 6982],
                15872,
            ),
            b"FinePix S5200" | b"FinePix S5600" => (
                [9636, -2804, -988, -7442, 15040, 2589, -1803, 2311, 8621],
                15872,
            ),
            b"FinePix S6500fd" | b"FinePix S6000fd" => (
                [12628, -4887, -1401, -6861, 14996, 1962, -2198, 2782, 7091],
                15872,
            ),
            b"FinePix S9500" | b"FinePix S9000" => (
                [10491, -3423, -1145, -7385, 15027, 2538, -1809, 2275, 8692],
                15872,
            ),
            b"FinePix S100FS" => (
                [11521, -4355, -1065, -6524, 13767, 3058, -1466, 1984, 6045],
                15872,
            ),
            b"FinePix S3Pro" => (
                [11807, -4612, -1294, -8927, 16968, 1988, -2120, 2741, 8006],
                15872,
            ),
            b"FinePix S5Pro" => (
                [12300, -5110, -1304, -9117, 17143, 1998, -1947, 2448, 8100],
                15872,
            ),
            _ => return Err(UnsupportedFormat),
        };
        width >>= usize::from(layout);
        height <<= usize::from(layout);
        let inset = if matches!(
            self.model,
            b"FinePix S100FS" | b"FinePix S3Pro" | b"FinePix S5Pro"
        ) {
            self.inset_size.zip(self.inset_origin)
        } else {
            None
        };
        if let Some(((w, h), _)) = inset {
            (width, height) = (w, h);
        }
        if !(1..=self.width).contains(&width)
            || !(1..=self.height).contains(&height)
            || mosaic.len() != self.width * self.height
        {
            return Err(InvalidRawImage);
        }
        let (left, top) = inset.map_or_else(
            || ((self.width - width) / 4 * 2, (self.height - height) / 4 * 2),
            |(_, origin)| origin,
        );
        if left + width > self.width || top * 2 >= self.height {
            return Err(InvalidRawImage);
        }
        let fuji_width = width >> usize::from(!layout);
        let width = (height >> usize::from(layout)) + fuji_width;
        let height = width - 1;
        let cfa = BayerCfa {
            colors: 3,
            filters: if fuji_width & 1 == 0 {
                0x4b4b4b4b
            } else {
                0xb4b4b4b4
            },
        };
        let shift = usize::from(mode == ProcessMode::CameraHalfSize);
        let iw = (width + shift) >> shift;
        let ih = (height + shift) >> shift;
        let mut image = Image {
            width: iw,
            height: ih,
            pixels: vec![[0; 4]; iw * ih],
        };
        let mut measured = 0;
        let black = self.raf_black;
        for row in 0..self.height - top * 2 {
            let line = &mosaic[(row + top) * self.width + left..][..self.width - left];
            for (col, &value) in line
                .iter()
                .take(fuji_width << usize::from(!layout))
                .enumerate()
            {
                let (r, c) = if layout {
                    (
                        (fuji_width - 1 + (row >> 1)).wrapping_sub(col),
                        col + row.div_ceil(2),
                    )
                } else {
                    (fuji_width - 1 + row - (col >> 1), row + col.div_ceil(2))
                };
                if r < height && c < width {
                    let channel = cfa.channel(r, c);
                    let value = value.saturating_sub(black[channel]);
                    image.pixels[(r >> shift) * iw + (c >> shift)][channel] = value;
                    measured = measured.max(value);
                }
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
                top_margin: top as u16,
                left_margin: left as u16,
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
        .finish::<3>(image, measured, Some(fuji_width as u16), mode, workers)
    }

    fn process_xtrans(
        &self,
        mosaic: &[u16],
        pattern: [u8; 36],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let half_size = mode == ProcessMode::CameraHalfSize;
        let srgb = mode == ProcessMode::Srgb;
        let (width, height, left, top) = match self.width {
            7872 => (7752, 5178, 0, 6),
            6384 => (6246, 4170, 0, 6),
            6336 => (6264, 4176, 0, 6),
            4992 if self.model == b"FinePix X100T" || self.model == b"X100T" => (4934, 3296, 6, 0),
            4096 if self.model == b"X30" => (4032, 3012, 0, 0),
            _ => return Err(UnsupportedFormat),
        };
        if left + width > self.width
            || top + height > self.height
            || mosaic.len() != self.width * self.height
        {
            return Err(InvalidRawImage);
        }
        let shift = usize::from(half_size);
        let iw = (width + shift) >> shift;
        let ih = (height + shift) >> shift;
        let mut image = Image {
            width: iw,
            height: ih,
            pixels: vec![[0; 4]; iw * ih],
        };
        let mut levels = [0; 36];
        if let Some(tag) = self.black_pattern {
            if tag.count != 36 {
                return Err(UnsupportedFormat);
            }
            for (index, level) in levels.iter_mut().enumerate() {
                *level = tag.real(index).ok_or(InvalidRawImage)? as u32;
            }
        }
        let black = levels.into_iter().min().unwrap();
        let mut measured = 0u16;
        for row in 0..height {
            let start = (row + top) * self.width + left;
            let input = &mosaic[start..start + width];
            let target = &mut image.pixels[(row >> shift) * iw..][..iw];
            for (col, &sample) in input.iter().enumerate() {
                let value = sample.saturating_sub(black as u16);
                target[col >> shift][usize::from(pattern[row % 6 * 6 + col % 6])] = value;
                measured = measured.max(value);
            }
        }
        let coefficients = match self.model {
            b"X-T5" => Some([11809, -5358, -1141, -4248, 12164, 2343, -514, 1097, 5848]),
            b"X-T4" | b"X-S10" | b"X-T30 III" => {
                Some([13426, -6334, -1177, -4244, 12136, 2371, -580, 1303, 5980])
            }
            b"X100T" | b"FinePix X100T" => {
                Some([10592, -4262, -1008, -3514, 11355, 2465, -870, 2025, 6386])
            }
            b"X30" => Some([12328, -5256, -1144, -4469, 12927, 1675, -87, 1291, 4351]),
            b"X-E5" => None,
            _ => return Err(UnsupportedFormat),
        };
        let (pre_mul, rgb_cam) = coefficients.map_or(
            (
                [1.0, 1.0, 1.0, 0.0],
                [
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                ],
            ),
            adobe_camera_coefficients,
        );
        if half_size {
            fill_half_xtrans_chroma(&mut image);
        } else {
            if srgb {
                let mut white = (if self.model == b"X30" {
                    4095u32
                } else {
                    16383u32
                })
                .wrapping_sub(black);
                if u32::from(measured) < white && f32::from(measured) > white as f32 * 0.75 {
                    white = u32::from(measured);
                }
                let gains = default_scale_gains(pre_mul, white);
                let residual = levels.map(|level| level - black);
                if residual == [0; 36] {
                    scale_without_black(&mut image.pixels, gains, workers);
                } else {
                    scale_colors_samples(&mut image, gains, [0; 4], Some((6, 6, &residual)))?;
                }
            }
            xtrans_interpolate(&mut image, pattern, rgb_cam)?;
        }
        let mut cfa = BayerCfa {
            colors: 3,
            filters: if half_size { 0 } else { 9 },
        };
        let histogram = convert_to_rgb_with_workers(
            &mut image,
            &mut cfa.colors,
            rgb_cam,
            i32::from(srgb),
            &mut (!srgb || coefficients.is_none()),
            workers,
        )?;
        Ok((image, cfa, histogram))
    }
}

fn fill_half_xtrans_chroma(image: &mut Image) {
    let (width, height) = (image.width, image.height);
    let empty = (0..3)
        .flat_map(|row| (1..4).map(move |col| (row, col)))
        .find(|&(row, col)| {
            let [red, _, blue, _] = image.pixels[row * width + col];
            red | blue == 0
        });
    if let Some((first_row, first_col)) = empty {
        for row in (first_row..height).step_by(3) {
            let line = &mut image.pixels[row * width..][..width];
            for col in (first_col..width - 1).step_by(3) {
                for channel in [0, 2] {
                    line[col][channel] = ((u32::from(line[col - 1][channel])
                        + u32::from(line[col + 1][channel]))
                        / 2) as u16;
                }
            }
        }
    }
}
