// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed common/RawImageDataU16.cpp and RawImageDataFloat.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::adt::{Point, Rectangle};
use crate::common::{RawImage, RawImageType};
use crate::decoders::decoder_error;
use crate::Result;

impl RawImage {
    pub fn calculate_black_areas(&mut self) -> Result<()> {
        let origin = self.crop_offset();
        let mut total = 0;
        let mut sums = [0.0f32; 4];
        let mut histogram = Vec::<[u16; 4]>::new();
        let is_u16 = self.data_type() == RawImageType::U16;
        if is_u16 && !self.black_areas.is_empty() {
            histogram.resize(65536, [0; 4]);
        }
        let uncropped = self.uncropped_dimensions();
        for area in &self.black_areas {
            let size = area.size & !1;
            let bound = if area.vertical {
                uncropped.x
            } else {
                uncropped.y
            };
            if u64::from(area.offset) + u64::from(size) > bound as u64 {
                let axis = if area.vertical { "width" } else { "height" };
                return Err(decoder_error(format!(
                    "Offset + size is larger than {axis} of image"
                )));
            }
            if size == 0 {
                continue;
            }
            let area_start = area.offset as usize;
            let area_end = (area.offset + size) as usize;
            let (xs, xe, ys, ye) = if area.vertical {
                (
                    area_start,
                    area_end,
                    origin.y as usize,
                    (origin.y + self.dimensions.y) as usize,
                )
            } else {
                (
                    origin.x as usize,
                    (origin.x + self.dimensions.x) as usize,
                    area_start,
                    area_end,
                )
            };
            total += (xe - xs) * (ye - ys);
            for y in ys..ye {
                if is_u16 {
                    // RawSpeed updates a parity-specific histogram from one
                    // fixed sample per row, including for a vertical area.
                    let row = self.u16_row(y, false)?;
                    let bin = &mut histogram[row[xs] as usize];
                    for x in xs..xe {
                        let i = ((y & 1) << 1) | (x & 1);
                        bin[i] = bin[i].wrapping_add(1);
                    }
                } else {
                    let row = self.f32_row(y, false)?;
                    for (x, value) in row.iter().enumerate().take(xe).skip(xs) {
                        sums[((y & 1) << 1) | (x & 1)] += value;
                    }
                }
            }
        }
        let mut levels = if total == 0 {
            [self.black_level; 4]
        } else if is_u16 {
            let target = total / 8;
            std::array::from_fn(|i| {
                let mut accumulated = 0;
                histogram
                    .iter()
                    .position(|bin| {
                        accumulated += usize::from(bin[i]);
                        accumulated > target
                    })
                    .unwrap_or(65535) as i32
            })
        } else {
            sums.map(|sum| (65535.0 * sum / (total / 4) as f32) as i32)
        };
        if total != 0 && !self.is_cfa {
            levels = [(levels.iter().sum::<i32>() + 2) >> 2; 4];
        }
        self.black_level_separate = Some(levels);
        Ok(())
    }

    pub fn scale_black_white(&mut self) -> Result<()> {
        let dim = self.dimensions;
        let estimate_black = self.black_areas.is_empty()
            && self.black_level_separate.is_none()
            && self.black_level < 0;
        match self.data_type() {
            RawImageType::U16 => {
                if estimate_black || self.white_point.is_none() {
                    let mut low = 65536;
                    let mut high = 0;
                    let end = (dim.x - 250) * self.cpp() as i32;
                    for y in 250..dim.y - 250 {
                        let row = self.u16_row(y as usize, true)?;
                        for x in 250..end {
                            let value = i32::from(row[(250 + x) as usize]);
                            low = low.min(value);
                            high = high.max(value);
                        }
                    }
                    if self.black_level < 0 {
                        self.black_level = low;
                    }
                    if self.white_point.is_none() {
                        self.white_point = Some(high);
                    }
                }
                if (self.black_areas.is_empty()
                    && self.black_level == 0
                    && self.white_point == Some(65535)
                    && self.black_level_separate.is_none())
                    || dim.area() == 0
                {
                    return Ok(());
                }
            }
            RawImageType::F32 => {
                if estimate_black {
                    let mut low = 100000000.0f32;
                    let end = (dim.x - 150) * self.cpp() as i32;
                    for y in 150 * self.cpp() as i32..dim.y - 150 {
                        let row = self.f32_row(y as usize, true)?;
                        for x in 150..end {
                            low = row[x as usize].min(low);
                        }
                    }
                    self.black_level = low as i32;
                }
            }
        }

        if self.black_level_separate.is_none() {
            self.calculate_black_areas()?;
        }
        let black = self.black_level_separate.expect("calculated black levels");
        let white = self
            .white_point
            .ok_or_else(|| decoder_error("Cannot scale without a white point"))?;
        let origin = self.crop_offset();
        let phase = ((origin.y & 1) << 1 | (origin.x & 1)) as usize;

        if self.data_type() == RawImageType::F32 {
            let factor = black.map(|value| 65535.0 / (white - value) as f32);
            for y in 0..dim.y as usize {
                for (x, sample) in self.f32_row_mut(y, true)?.iter_mut().enumerate() {
                    let i = (((y & 1) << 1) | (x & 1)) ^ phase;
                    *sample = (*sample - black[i] as f32) * factor[i];
                }
            }
            return Ok(());
        }

        let scale = 65535.0 / (white - black[0]) as f32;
        let full = (scale * 4.0) as i32;
        let half = (scale * 4095.0) as i32;
        let dither = self.dither_scale;
        if cfg!(target_arch = "x86_64") && scale < 63.0 {
            self.scale_u16_sse2_arithmetic(black, white, full, half, origin, dither)
        } else {
            let mul = black.map(|value| (16384.0 * 65535.0 / (white - value) as f32) as i32);
            for y in 0..dim.y as usize {
                let mut random = dim.x.wrapping_add((y as i32).wrapping_mul(36969));
                for (x, sample) in self.u16_row_mut(y, true)?.iter_mut().enumerate() {
                    let i = (((y & 1) << 1) | (x & 1)) ^ phase;
                    let jitter = if dither {
                        random = 18000 * (random & 65535) + (random >> 16);
                        half.wrapping_sub(full.wrapping_mul(random & 2047))
                    } else {
                        0
                    };
                    let value = (i32::from(*sample) - black[i])
                        .wrapping_mul(mul[i])
                        .wrapping_add(8192)
                        .wrapping_add(jitter)
                        >> 14;
                    *sample = value.clamp(0, 65535) as u16;
                }
            }
            Ok(())
        }
    }

    fn scale_u16_sse2_arithmetic(
        &mut self,
        black: [i32; 4],
        white: i32,
        full: i32,
        half: i32,
        origin: Point,
        dither: bool,
    ) -> Result<()> {
        let dim = self.dimensions;
        let width = self.uncropped_dimensions().x as usize / 8 * 8;
        let crop_x = (origin.x & 1) as usize;
        let even_odd = |p: usize| -> [u16; 2] {
            let word = black[p] as u32 | (black[p ^ 1] as u32) << 16;
            [word as u16, (word >> 16) as u16]
        };
        let black = [even_odd(crop_x), even_odd(2 + crop_x)];
        let mut mul = [[0; 2]; 2];
        // Each pair of multipliers occupies the low and high 16-bit lanes of a word.
        let all_black = self.black_level_separate.expect("calculated black levels");
        for (y, pair) in mul.iter_mut().enumerate() {
            let a = (1024.0 * 65535.0 / (white - all_black[2 * y + crop_x]) as f32) as i32;
            let b = (1024.0 * 65535.0 / (white - all_black[2 * y + (crop_x ^ 1)]) as f32) as i32;
            let packed = a as u32 | (b as u32) << 16;
            *pair = [packed as u16, (packed >> 16) as u16];
        }
        for y in 0..dim.y {
            let seed = [
                (dim.x * 1234).wrapping_add(y.wrapping_mul(23464)),
                (dim.x * 4272).wrapping_add(y.wrapping_mul(12123)),
                (dim.x * 2342).wrapping_add(y.wrapping_mul(34311)),
                (dim.x * 1676).wrapping_add(y.wrapping_mul(18000)),
            ];
            let mut random: [i16; 8] =
                std::array::from_fn(|i| (seed[i / 2] >> (16 * (i & 1))) as i16);
            let parity = ((y + origin.y) & 1) as usize;
            let row = self.u16_row_mut((y + origin.y) as usize, false)?;
            for block in row[..width].as_chunks_mut::<8>().0 {
                for (i, sample) in block.iter_mut().enumerate() {
                    let multiplier = if !dither {
                        0
                    } else if i & 1 == 0 {
                        0x1d32
                    } else {
                        0x4d9f
                    };
                    let product = i32::from(random[i]) * multiplier;
                    random[i] = (product ^ (product >> 16)) as i16;
                    let jitter =
                        (half >> 4) - i32::from((random[i] as u16 & 255).wrapping_mul(full as u16));
                    let value = i32::from(sample.saturating_sub(black[parity][i & 1]))
                        .wrapping_mul(i32::from(mul[parity][i & 1]))
                        .wrapping_add(512)
                        .wrapping_add(jitter)
                        >> 10;
                    *sample = value.clamp(0, 65535) as u16;
                }
            }
        }
        Ok(())
    }

    pub fn clear_area(&mut self, area: Rectangle) -> Result<()> {
        let area = area.overlap(Rectangle::new(Point::default(), self.dimensions));
        if !area.dimensions.has_positive_area() {
            return Ok(());
        }
        let left = area.position.x as usize;
        let right = area.dimensions.x as usize * self.cpp();
        if left < right {
            for y in area.position.y..area.bottom_right().y {
                self.u16_row_mut(y as usize, true)?[left..right].fill(0);
            }
        }
        Ok(())
    }

    pub fn sixteen_bit_lookup(&mut self) -> Result<()> {
        let Some(table) = self.lookup.take() else {
            return Ok(());
        };
        let result = (|| {
            let dim = self.uncropped_dimensions();
            // APPLY_LOOKUP carries RawSpeed's FULL_IMAGE worker flag.
            for y in 0..dim.y {
                let mut random = ((dim.x + y * 13) as u32) ^ 0x45694584;
                for sample in self.u16_row_mut(y as usize, false)? {
                    *sample = table.lookup_image_sample(*sample, &mut random);
                }
            }
            Ok(())
        })();
        self.lookup = Some(table);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_area_histogram_produces_the_four_rawspeed_parities() {
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(4, 4);
        image.create_data().unwrap();
        image.black_areas.push(crate::metadata::BlackArea {
            offset: 0,
            size: 4,
            vertical: false,
        });
        for y in 0..4 {
            image
                .u16_row_mut(y, false)
                .unwrap()
                .copy_from_slice(&[10 + y as u16, 400, 500, 600]);
        }
        image.calculate_black_areas().unwrap();
        assert_eq!(image.black_level_separate, Some([12, 12, 13, 13]));
    }
}
