// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's TIFF identification and dcraw_process.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{unsigned, Dng, TiffTag};
use crate::processing::{
    camera_coefficients_f64, BayerCfa, BayerProcess, ProcessMode, RgbHistogram,
};
use crate::raw2image::{BayerGeometry, Image};
use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

impl Dng<'_> {
    /// Process an ordinary three-colour integer CFA DNG with default LibRaw settings.
    pub fn process(
        &self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        if self.samples != 1 {
            return Err(UnsupportedFormat);
        }
        let geometry = self.processing_geometry()?;
        let (pre_mul, rgb_cam) = self.processing_matrix()?;
        let (black, common, repeat) = self.processing_black(mosaic, geometry)?;
        let white = self
            .inherited_tag(50717)
            .and_then(|tag| unsigned(tag, 0))
            .filter(|&value| value != 0)
            .map_or((1 << self.precision) - 1, |value| value as u32);
        BayerProcess {
            geometry,
            pre_mul,
            rgb_cam,
            black,
            common,
            repeat: repeat
                .as_ref()
                .map(|(rows, cols, values)| (*rows, *cols, values.as_slice())),
            white,
            raw_color: false,
            zero_is_bad: false,
        }
        .run(mosaic, mode, workers)
    }

    fn inherited_tag(&self, id: u16) -> Option<TiffTag<'_>> {
        tag(&self.tags, id).or_else(|| tag(&self.root_tags, id))
    }

    fn processing_geometry(&self) -> Result<BayerGeometry, Error> {
        let mut area = [0, 0, self.height, self.width];
        if let Some(tag) = tag(&self.tags, 50829) {
            for (index, value) in area.iter_mut().enumerate() {
                *value = unsigned(tag, index).ok_or(InvalidRawImage)?;
            }
        }
        let [mut top, mut left, bottom, right] = area;
        let mut height = bottom.checked_sub(top).ok_or(InvalidRawImage)?;
        let mut width = right.checked_sub(left).ok_or(InvalidRawImage)?;
        let make = tag(&self.root_tags, 271).map_or(&[][..], |tag| tag.bytes);
        let model = tag(&self.root_tags, 272).map_or(&[][..], |tag| {
            tag.bytes
                .split(|&byte| byte == 0)
                .next()
                .unwrap_or_default()
        });
        if self.inherited_tag(50711).and_then(|tag| unsigned(tag, 0)) == Some(2) {
            return Err(UnsupportedFormat);
        }
        let dims = self.inherited_tag(33421).ok_or(UnsupportedFormat)?;
        if unsigned(dims, 0) != Some(2) || unsigned(dims, 1) != Some(2) {
            return Err(UnsupportedFormat);
        }
        let pattern = self.inherited_tag(33422).ok_or(UnsupportedFormat)?;
        let plane = self
            .inherited_tag(50710)
            .map_or(&[0, 1, 2][..], |tag| tag.bytes);
        if plane != [0, 1, 2] {
            return Err(UnsupportedFormat);
        }
        let mut pattern = *pattern.bytes.first_chunk::<4>().ok_or(InvalidRawImage)?;
        if make.starts_with(b"PENTAX")
            && width == 4352
            && matches!(
                crate::decoders::pentax::camera_id(self.data, self.order, &self.root_tags),
                Some(0x12dfe | 0x12e6c)
            )
        {
            width = 4309;
            pattern = [2, 1, 1, 0];
        }
        if make
            .get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"Leica"))
        {
            let model = if model
                .get(..6)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"Leica "))
            {
                &model[6..]
            } else {
                model
            };
            let (cut_width, cut_height) = match (model, self.width) {
                (b"SL2", _) => (0, 3 + 16),
                (b"SL3", 9536) => (12, 0),
                (b"SL3", 7424) => (14, 0),
                (b"SL3", 5312) => (18, 0),
                _ => (0, 0),
            };
            width = width.checked_sub(cut_width).ok_or(InvalidRawImage)?;
            height = height.checked_sub(cut_height).ok_or(InvalidRawImage)?;
        }
        if !matches!(
            pattern,
            [0, 1, 1, 2] | [1, 0, 2, 1] | [1, 2, 0, 1] | [2, 1, 1, 0]
        ) {
            return Err(UnsupportedFormat);
        }
        let filters = (0..4)
            .map(|i| u32::from(pattern[i]) << (2 * i))
            .sum::<u32>()
            * 0x0101_0101;
        let split = filters
            | (((filters >> 2 & 0x2222_2222) | (filters << 2 & 0x8888_8888)) & (filters << 1));
        pattern = std::array::from_fn(|i| ((split >> (2 * i)) & 3) as u8);
        let phase = (top & 1) * 2 + (left & 1);
        width = width.checked_sub(left & 1).ok_or(InvalidRawImage)?;
        height = height.checked_sub(top & 1).ok_or(InvalidRawImage)?;
        top += top & 1;
        left += left & 1;
        if width < 22 || height < 22 || width + left > self.width || height + top > self.height {
            return Err(InvalidRawImage);
        }
        let filters = (0..4)
            .map(|i| u32::from(pattern[i ^ phase]) << (2 * i))
            .sum::<u32>()
            * 0x0101_0101;
        Ok(BayerGeometry {
            raw_width: self.width as u16,
            raw_height: self.height as u16,
            pitch_bytes: self.width as u32 * 2,
            width: width as u16,
            height: height as u16,
            left_margin: left as u16,
            top_margin: top as u16,
            filters,
        })
    }

    fn processing_matrix(&self) -> Result<([f32; 4], [[f32; 4]; 3]), Error> {
        let source = |id| {
            tag(&self.tags, id)
                .map(|tag| (0, tag))
                .or_else(|| tag(&self.root_tags, id).map(|tag| (1, tag)))
        };
        let daytime = (|| {
            let (index, first) = source(50778)?;
            let (other, second) = source(50779)?;
            if other != index || source(50721)?.0 != index || source(50722)?.0 != index {
                return None;
            }
            let illuminants = [unsigned(first, 0)?, unsigned(second, 0)?];
            if illuminants.contains(&0) {
                return None;
            }
            let choice = illuminants.iter().position(|&ill| ill == 21).or_else(|| {
                illuminants
                    .iter()
                    .position(|&ill| matches!(ill, 1 | 4 | 20 | 22 | 23))
            })? as u16;
            let (_, matrix) = source(50721 + choice)?;
            let same_ifd = |id| {
                source(id)
                    .filter(|(other, _)| *other == index)
                    .map(|(_, tag)| tag)
            };
            Some((
                matrix,
                same_ifd(50723 + choice),
                same_ifd(50727),
                None,
                true,
            ))
        })();
        let fallback = || {
            for tags in [&self.tags, &self.root_tags] {
                if let Some(matrix) = tags.iter().rev().find(|t| matches!(t.id, 50721 | 50722)) {
                    let calibration = tags
                        .iter()
                        .rev()
                        .find(|t| matches!(t.id, 50723 | 50724))
                        .copied();
                    return Some((
                        *matrix,
                        calibration,
                        tag(tags, 50727),
                        tag(tags, 50729),
                        false,
                    ));
                }
            }
            None
        };
        let (matrix, calibration, balance, white_xy, rounded) =
            daytime.or_else(fallback).ok_or(UnsupportedFormat)?;
        if matrix.count != 9 || calibration.is_some_and(|tag| tag.count != 9) {
            return Err(UnsupportedFormat);
        }
        let read = |tag: TiffTag<'_>, index| {
            let value = tag.real(index).unwrap_or(0.);
            if rounded {
                f64::from(value as f32)
            } else {
                value
            }
        };
        let white = white_xy.map_or([1.; 3], |tag| {
            let x = read(tag, 0);
            let y = read(tag, 1);
            [
                x / f64::from(0.95047f32),
                y,
                (1. - x - y) / f64::from(1.08883f32),
            ]
        });
        let mut xyz = [[0.; 3]; 4];
        for (row, values) in xyz[..3].iter_mut().enumerate() {
            let factor = if let Some(tag) = balance.filter(|tag| row < tag.count) {
                read(tag, row)
            } else {
                1.
            };
            for (col, value) in values.iter_mut().enumerate() {
                for k in 0..3 {
                    let cc = calibration
                        .map_or(f64::from(u8::from(row == k)), |tag| read(tag, row * 3 + k));
                    *value += ((cc * factor) * read(matrix, k * 3 + col)) * white[col];
                }
            }
        }
        let mut pre_mul = [1., 1., 1., 0.];
        let mut rgb_cam = [[0.; 4]; 3];
        camera_coefficients_f64(xyz, &mut pre_mul, &mut rgb_cam);
        if rgb_cam[0][0] <= 0.125 || !rgb_cam.iter().flatten().all(|value| value.is_finite()) {
            return Err(UnsupportedFormat);
        }
        Ok((pre_mul, rgb_cam))
    }

    fn processing_black(
        &self,
        mosaic: &[u16],
        geometry: BayerGeometry,
    ) -> Result<BlackLevels, Error> {
        let mut dimensions = (0, 0);
        let mut pattern = Vec::new();
        let mut common = 0u32;
        let raw_levels = self.tags.iter().any(is_black_tag);
        let tags = if raw_levels {
            &self.tags
        } else {
            &self.root_tags
        };
        for &entry in tags.iter().filter(|tag| is_black_tag(tag)) {
            match entry.id {
                50713 => {
                    dimensions = (
                        unsigned(entry, 0).ok_or(InvalidRawImage)?,
                        unsigned(entry, 1).ok_or(InvalidRawImage)?,
                    );
                    if dimensions.0 * dimensions.1 > 4097 {
                        dimensions = (1, 1);
                    }
                }
                50714 if dimensions.0 * dimensions.1 < 2 && entry.count == 1 => {
                    common = (entry.real(0).ok_or(InvalidRawImage)? as f32) as i64 as u32;
                }
                50714 if dimensions.0 * dimensions.1 <= entry.count => {
                    pattern = (0..dimensions.0 * dimensions.1)
                        .map(|i| (entry.real(i).unwrap_or_default() as f32) as i64 as u32)
                        .collect();
                    common = 0;
                }
                50715 | 50716 if entry.count > 0 => {
                    let sum = (0..entry.count.min(65536))
                        .map(|i| entry.real(i).unwrap_or_default())
                        .sum::<f64>();
                    common = common.wrapping_add((sum / entry.count as f64 + 0.5) as i64 as u32);
                }
                _ => {}
            }
        }
        let mut channels = [0; 4];
        let (rows, cols) = dimensions;
        pattern.resize(rows * cols, 0);
        if let Some(mask) = self.inherited_tag(50830) {
            if mosaic.len() < self.width * self.height {
                return Err(InvalidRawImage);
            }
            let mut sums = [0u32; 4];
            let mut counts = [0u32; 4];
            let mut zero_count = 0;
            for index in (0..mask.count.min(32) / 4).map(|i| i * 4) {
                let [top, left, bottom, right] =
                    [0, 1, 2, 3].map(|i| unsigned(mask, index + i).unwrap_or(0));
                for row in top..bottom.min(self.height) {
                    for col in left..right.min(self.width) {
                        let sample = mosaic[row * self.width + col];
                        let channel = channel(geometry.filters, row, col);
                        sums[channel] = sums[channel].wrapping_add(u32::from(sample));
                        counts[channel] += 1;
                        zero_count += u32::from(sample == 0);
                    }
                }
            }
            if zero_count < counts[0] && !counts.contains(&0) {
                return Ok((
                    std::array::from_fn(|i| (sums[i] / counts[i]) as u16),
                    (0..4).map(|i| sums[i] / counts[i]).min().unwrap(),
                    None,
                ));
            }
        }
        if (1..=2).contains(&rows) && (1..=2).contains(&cols) {
            for i in 0..4 {
                channels[channel(geometry.filters, i / 2, i % 2)] =
                    pattern[i / 2 % rows * cols + i % 2 % cols];
            }
            pattern.clear();
        }
        let mut repeat = None;
        if let Some(minimum) = pattern.iter().copied().min() {
            common = common.wrapping_add(minimum);
            pattern
                .iter_mut()
                .for_each(|value| *value = value.wrapping_sub(minimum));
            if pattern.iter().any(|&value| value != 0) {
                repeat = Some((rows, cols, pattern));
            }
        }
        let minimum = channels.into_iter().min().unwrap();
        Ok((
            channels.map(|value| value.wrapping_add(common) as u16),
            common.wrapping_add(minimum),
            repeat,
        ))
    }
}

type BlackLevels = ([u16; 4], u32, Option<(usize, usize, Vec<u32>)>);

fn tag<'a>(tags: &[TiffTag<'a>], id: u16) -> Option<TiffTag<'a>> {
    tags.iter().rev().find(|tag| tag.id == id).copied()
}

fn is_black_tag(tag: &TiffTag<'_>) -> bool {
    matches!(tag.id, 50713..=50716)
}

fn channel(filters: u32, row: usize, col: usize) -> usize {
    ((filters >> (((row & 7) * 2 + (col & 1)) * 2)) & 3) as usize
}
