// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw metadata/identify.cpp, metadata/olympus.cpp and tables/colordata.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{maker_directory, maker_subdirectory, tag, Orf};
use crate::processing::{camera_coefficients, BayerCfa, BayerProcess, ProcessMode, RgbHistogram};
use crate::raw2image::{BayerGeometry, Image};
use crate::tiff::{TiffDirectory, TiffTag};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

impl Orf<'_> {
    /// Process the supported Olympus and OM System Bayer layouts using default LibRaw settings.
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let model = tag(&self.root, 272).ok_or(UnsupportedFormat)?.bytes;
        let model = model
            .split(|&value| value == 0)
            .next()
            .unwrap_or_default()
            .trim_ascii_end();
        let model = model.split(|byte| *byte == b',').next().unwrap_or_default();
        let (coefficients, white_override, width_cut) = match model {
            b"TG-5" | b"TG-6" | b"TG-7" => (
                [10899, -3833, -1082, -2112, 10736, 1575, -267, 1452, 5269],
                None,
                26,
            ),
            b"E-10" => (
                [12970, -4703, -1433, -7466, 15843, 1644, -2191, 2451, 6668],
                Some(1023),
                0,
            ),
            b"E-M5MarkII" | b"E-M5 Mark II" => (
                [9422, -3258, -711, -2655, 10898, 2015, -512, 1354, 5512],
                None,
                0,
            ),
            b"STYLUS1" | b"STYLUS 1" => (
                [8360, -2420, -880, -3928, 12353, 1739, -1381, 2416, 5173],
                Some(4095),
                16,
            ),
            b"C5060WZ" | b"C-5060WZ" => (
                [10445, -3362, -1307, -7662, 15690, 2058, -1135, 1176, 7602],
                None,
                0,
            ),
            _ => return Err(UnsupportedFormat),
        };
        let mut xyz = [[0.; 3]; 4];
        for (value, coefficient) in xyz.iter_mut().flatten().zip(coefficients) {
            *value = coefficient as f32 * 0.0001;
        }
        let mut pre_mul = [1., 1., 1., 0.];
        let mut rgb_cam = [[0.; 4]; 3];
        camera_coefficients(xyz, &mut pre_mul, &mut rgb_cam);

        let mut black = [0u16; 4];
        if let Some((base, order, maker)) = maker_directory(self.data, self.order, &self.root)? {
            for entry in maker.tags() {
                let entry = entry?;
                match entry.id {
                    0x1012 => black = black_levels(entry)?,
                    0x2040 | 0x3000 => {
                        for item in maker_subdirectory(base, order, entry)?.tags() {
                            let item = item?;
                            if item.id == 0x0600 {
                                black = black_levels(item)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let precision = if self.coding.valid_bits == 0 {
            12
        } else {
            self.coding.valid_bits
        };
        if !matches!(precision, 10 | 12 | 14) {
            return Err(UnsupportedFormat);
        }
        if precision == 14 {
            black = black.map(|value| value.saturating_mul(4));
        }

        let (mut width, mut height) = (self.width, self.height);
        width = width.checked_sub(width_cut).ok_or(InvalidRawImage)?;
        if self.width == 9280 {
            width -= 6;
            height -= 6;
        }
        let geometry = BayerGeometry {
            raw_width: self.width as u16,
            raw_height: self.height as u16,
            pitch_bytes: self.width as u32 * 2,
            width: width as u16,
            height: height as u16,
            left_margin: 0,
            top_margin: 0,
            filters: self.process_filters()?,
        };
        BayerProcess {
            geometry,
            pre_mul,
            rgb_cam,
            black,
            common: u32::from(black.into_iter().min().unwrap()),
            repeat: None,
            white: white_override.unwrap_or((1 << precision) - 1),
            raw_color: false,
            zero_is_bad: false,
        }
        .run(mosaic, mode, workers)
    }

    fn process_filters(&self) -> Result<u32, Error> {
        let mut pattern = tag(&self.raw_tags, 33422)
            .and_then(|tag| tag.bytes.first_chunk::<4>().copied())
            .unwrap_or([0, 1, 1, 2]);
        if let Some(exif) = tag(&self.root, 34665).and_then(|tag| tag.unsigned(0)) {
            for field in TiffDirectory::at(self.data, self.order, exif)?.0.tags() {
                let field = field?;
                if field.id == 0xa302 && field.long(0) == Some(0x0002_0002) {
                    pattern = *field
                        .bytes
                        .get(4..)
                        .and_then(|bytes| bytes.first_chunk::<4>())
                        .ok_or(InvalidRawImage)?;
                }
            }
        }
        match pattern {
            [0, 1, 1, 2] => Ok(0xb4b4_b4b4),
            [1, 0, 2, 1] => Ok(0xe1e1_e1e1),
            [1, 2, 0, 1] => Ok(0x4b4b_4b4b),
            [2, 1, 1, 0] => Ok(0x1e1e_1e1e),
            _ => Err(UnsupportedFormat),
        }
    }
}

fn black_levels(entry: TiffTag<'_>) -> Result<[u16; 4], Error> {
    let mut black = [0; 4];
    for (slot, index) in black.iter_mut().zip([0, 1, 3, 2]) {
        *slot = entry.word(index).ok_or(InvalidRawImage)?;
    }
    Ok(black)
}
