// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's Nikon identification, maker notes and colour tables.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{nikon_note_directory, number, Decoder, Nikon, Sensor};
use crate::processing::{
    adobe_camera_coefficients, adobe_camera_coefficients_four, compensate_applied_white_balance,
    stretch, BayerCfa, BayerProcess, ColorProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{BayerGeometry, Image};
use crate::tiff::TiffDirectory;
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

const COEFFICIENTS: &[(&[u8], [i16; 9])] = &[
    (
        b"D4S",
        [8598, -2848, -857, -5618, 13606, 2195, -1002, 1773, 7137],
    ),
    (
        b"1 J2",
        [8994, -2667, -865, -4594, 12324, 2552, -699, 1786, 6260],
    ),
    (
        b"COOLPIX P7800",
        [10321, -3920, -931, -2750, 11146, 1824, -442, 1545, 5539],
    ),
    (
        b"D100",
        [5902, -933, -782, -8983, 16719, 2354, -1402, 1455, 6464],
    ),
    (
        b"D1H",
        [7659, -2238, -935, -8942, 16969, 2004, -2701, 3051, 8690],
    ),
    (
        b"D2H",
        [5733, -911, -629, -7967, 15987, 2055, -3050, 4013, 7048],
    ),
    (
        b"D50",
        [7732, -2422, -789, -8238, 15884, 2498, -859, 783, 7330],
    ),
    (
        b"D1X",
        [7702, -2245, -975, -9114, 17242, 1875, -2679, 3055, 8521],
    ),
    (
        b"D2X",
        [10231, -2768, -1254, -8302, 15900, 2551, -797, 681, 7148],
    ),
    (
        b"D2Xs",
        [10231, -2768, -1254, -8302, 15900, 2551, -797, 681, 7148],
    ),
    (
        b"D750",
        [9020, -2890, -715, -4535, 12436, 2348, -934, 1919, 7086],
    ),
    (
        b"D780",
        [9943, -3269, -839, -5323, 13269, 2259, -1198, 2083, 7557],
    ),
    (
        b"D810",
        [9369, -3195, -791, -4488, 12430, 2301, -893, 1796, 6872],
    ),
    (
        b"D810A",
        [11973, -5685, -888, -1965, 10326, 1901, -115, 1123, 7169],
    ),
    (
        b"D850",
        [10405, -3755, -1270, -5461, 13787, 1793, -1040, 2015, 6785],
    ),
    (
        b"Z 5",
        [8695, -2558, -648, -5015, 12711, 2575, -1279, 2215, 7514],
    ),
    (
        b"Z 6",
        [9943, -3269, -839, -5323, 13269, 2259, -1198, 2083, 7557],
    ),
    (
        b"Z 6_2",
        [9943, -3269, -839, -5323, 13269, 2259, -1198, 2083, 7557],
    ),
    (
        b"Z 9",
        [13389, -6049, -1441, -4544, 12757, 1969, 229, 498, 7390],
    ),
    (
        b"Z fc",
        [11640, -4829, -1079, -5107, 13006, 2325, -972, 1711, 7380],
    ),
    (
        b"Z f",
        [11607, -4491, -977, -4522, 12460, 2304, -458, 1519, 7616],
    ),
];

impl Nikon<'_> {
    /// Process supported Nikon Bayer and small RAW layouts.
    pub fn process(
        &self,
        sensor: Sensor,
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        if self.model == b"E5700" {
            let Sensor::Mosaic(mosaic) = sensor else {
                return Err(UnsupportedFormat);
            };
            let (pre_mul, rgb_cam) = adobe_camera_coefficients_four([
                [-6475, 12496, 2428],
                [5409, -16, 3180],
                [-5965, 10912, 5866],
                [-177, 9918, 248],
            ]);
            return BayerProcess {
                geometry: BayerGeometry {
                    raw_width: self.width as u16,
                    raw_height: self.height as u16,
                    pitch_bytes: self.width as u32 * 2,
                    width: self.width as u16,
                    height: self.decoded_rows as u16,
                    left_margin: 0,
                    top_margin: 0,
                    filters: 0xb4b4_b4b4,
                },
                pre_mul,
                rgb_cam,
                black: [0; 4],
                common: 0,
                repeat: None,
                white: (1 << self.precision) - 1,
                raw_color: false,
                zero_is_bad: false,
            }
            .run_with_colors::<4>(&mosaic, mode, workers);
        }
        let model: &[u8] = match self.model {
            b"D2Hs" => b"D2H",
            b"D70" | b"D70s" => b"D50",
            model => model,
        };
        let &(_, coefficients) = COEFFICIENTS
            .iter()
            .find(|(name, _)| model.eq_ignore_ascii_case(name))
            .ok_or(UnsupportedFormat)?;
        let (pre_mul, rgb_cam) = adobe_camera_coefficients(coefficients);
        let sensor = match (self.decoder, sensor) {
            (Decoder::SmallRaw, Sensor::Color4(pixels)) => {
                let mut pre_mul = pre_mul;
                if mode == ProcessMode::Srgb {
                    compensate_applied_white_balance(
                        &mut pre_mul,
                        self.process_as_shot_white_balance()?.unwrap_or_default(),
                    );
                }
                return ColorProcess {
                    pre_mul,
                    rgb_cam: std::array::from_fn(|row| {
                        std::array::from_fn(|col| u8::from(row == col) as f32)
                    }),
                    white: 16383,
                    black: 0,
                }
                .run(
                    Image {
                        width: self.width,
                        height: self.height,
                        pixels,
                    },
                    mode,
                    workers,
                );
            }
            (_, sensor) => sensor,
        };
        let Sensor::Mosaic(mosaic) = sensor else {
            return Err(UnsupportedFormat);
        };
        let mut width = self.width;
        let mut left = 0;
        let height = self.decoded_rows;
        match self.model {
            b"D1X" => width -= 4,
            b"D2H" | b"D2Hs" => {
                left = 6;
                width -= 14;
            }
            b"D50" | b"D70" | b"D70s" => width -= 1,
            b"D2X" | b"D2Xs" => width -= if width == 3264 { 32 } else { 8 },
            b"D100" if matches!(self.packing, super::Packing::MsbWithControl) => width -= 3,
            _ => {}
        }
        let filters = self
            .cfa
            .and_then(|tag| BayerCfa::from_pattern(tag.bytes))
            .ok_or(UnsupportedFormat)?
            .filters;
        let geometry = BayerGeometry {
            raw_width: self.width as u16,
            raw_height: self.height as u16,
            pitch_bytes: self.width as u32 * 2,
            width: width as u16,
            height: height as u16,
            left_margin: left,
            top_margin: 0,
            filters,
        };
        let white = if self.model == b"COOLPIX P7800" {
            65504
        } else {
            (1 << self.precision) - 1
        };
        let black = self.process_black()?;
        let (mut image, cfa, histogram) = BayerProcess {
            geometry,
            pre_mul,
            rgb_cam,
            black,
            white,
            common: u32::from(black.into_iter().min().unwrap()),
            repeat: None,
            raw_color: false,
            zero_is_bad: false,
        }
        .run(&mosaic, mode, workers)?;
        if self.model == b"D1X" {
            stretch(&mut image, 0.5, cfa.colors)?;
        }
        Ok((image, cfa, histogram))
    }

    fn process_as_shot_white_balance(&self) -> Result<Option<[f32; 3]>, Error> {
        let mut coefficients = None;
        self.visit_process_maker_notes(|entry| {
            if entry.id == 0x000c && entry.kind == 5 && entry.count == 4 {
                let [r, g, b] = [0, 2, 1].map(|index| entry.real(index).map(|value| value as f32));
                if let (Some(r), Some(g), Some(b)) = (r, g, b) {
                    coefficients = Some([r, g, b]);
                }
            }
            Ok(())
        })?;
        Ok(coefficients)
    }

    fn visit_process_maker_notes(
        &self,
        mut visit: impl FnMut(crate::tiff::TiffTag<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let (order, root) = TiffDirectory::header(self.data)?;
        let tags = TiffDirectory::at(self.data, order, root)?
            .0
            .tags()
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(exif) = number(&tags, 34665) {
            for note in TiffDirectory::at(self.data, order, exif)?.0.tags() {
                let Some((_, notes)) = nikon_note_directory(self.data, order, note?)? else {
                    continue;
                };
                for entry in notes.tags() {
                    visit(entry?)?;
                }
            }
        }
        Ok(())
    }

    fn process_black(&self) -> Result<[u16; 4], Error> {
        let mut common = 0u16;
        let mut black = [0; 4];
        self.visit_process_maker_notes(|entry| {
            if entry.id == 0x003d {
                for (slot, index) in black.iter_mut().zip([0, 1, 3, 2]) {
                    *slot = entry.word(index).ok_or(InvalidRawImage)?;
                }
                let minimum = black.into_iter().min().unwrap();
                common = common.saturating_add(minimum);
                black = black.map(|level| level - minimum);
            }
            Ok(())
        })?;
        if common == 0 && black.iter().map(|&value| u32::from(value)).sum::<u32>() < 4 {
            common = match self.model {
                b"D750" | b"D780" => 600,
                b"COOLPIX P7800" => 3200,
                _ => 0,
            };
            if common != 0 {
                black = [0; 4];
            }
        }
        if self.precision == 12
            && matches!(
                self.decoder,
                Decoder::Compressed | Decoder::Packed | Decoder::PaddedPacked
            )
        {
            common /= 4;
            black = black.map(|level| level / 4);
        }
        Ok(black.map(|level| level.saturating_add(common)))
    }
}
