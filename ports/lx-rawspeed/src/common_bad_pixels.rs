// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed common/{RawImage,RawImageDataU16,RawImageDataFloat}.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::common::{RawImage, RawImageType};
use crate::Result;

impl RawImage {
    pub fn fix_bad_pixels(&mut self) -> Result<()> {
        self.transfer_bad_pixels_to_map()?;
        if self.bad_pixel_map().0.is_empty() {
            return Ok(());
        }
        let dim = self.uncropped_dimensions();
        let width = (((dim.x + 15) / 32) * 32).min(dim.x) as usize;
        let pitch = self.bad_pixel_map().1;
        for y in 0..dim.y {
            for byte in 0..width.div_ceil(8) {
                let mut positions = self.bad_pixel_map().0[y as usize * pitch + byte];
                while positions != 0 {
                    let x = byte * 8 + positions.trailing_zeros() as usize;
                    if x >= width {
                        break;
                    }
                    for component in 0..self.cpp() {
                        self.interpolate_bad_pixel(x as i32, y, component)?;
                    }
                    positions &= positions - 1;
                }
            }
        }
        Ok(())
    }

    fn is_bad(&self, x: i32, y: i32) -> bool {
        let (map, pitch) = self.bad_pixel_map();
        (map[y as usize * pitch + (x as usize >> 3)] >> (x & 7)) & 1 != 0
    }

    fn interpolate_bad_pixel(&mut self, x: i32, y: i32, component: usize) -> Result<()> {
        let dim = self.uncropped_dimensions();
        let step = if self.is_cfa { 2 } else { 1 };
        let mut values = [-1.0f32; 4];
        let mut distances = [0; 4];
        let kind = self.data_type();
        for (index, (dx, dy)) in [(-step, 0), (step, 0), (0, -step), (0, step)]
            .into_iter()
            .enumerate()
        {
            let (mut nx, mut ny) = (x + dx, y + dy);
            while nx >= 0 && nx < dim.x && ny >= 0 && ny < dim.y && values[index] < 0.0 {
                if !self.is_bad(nx, ny) {
                    let sample = nx as usize + component;
                    values[index] = match kind {
                        RawImageType::U16 => f32::from(self.u16_row(ny as usize, false)?[sample]),
                        RawImageType::F32 => self.f32_row(ny as usize, false)?[sample],
                    };
                    distances[index] = (nx - x).abs() + (ny - y).abs();
                }
                nx += dx;
                ny += dy;
            }
        }
        let sample = x as usize + component;
        match kind {
            RawImageType::U16 => {
                let mut shift = 7;
                let mut sum = 0;
                for i in [0, 2] {
                    let total = distances[i] + distances[i + 1];
                    if total != 0 {
                        let weight = if distances[i] == 0 {
                            0
                        } else {
                            (total - distances[i]) * 256 / total
                        };
                        sum += (values[i].max(0.0) as i32) * weight;
                        sum += (values[i + 1].max(0.0) as i32) * (256 - weight);
                        shift += 1;
                    }
                }
                self.u16_row_mut(y as usize, false)?[sample] =
                    (sum >> shift).clamp(0, 65535) as u16;
            }
            RawImageType::F32 => {
                let mut divisor = 0.000001f32;
                let mut sum = 0.0;
                for i in [0, 2] {
                    let total = (distances[i] + distances[i + 1]) as f32;
                    if total != 0.0 {
                        let weight = if distances[i] == 0 {
                            0.0
                        } else {
                            (total - distances[i] as f32) / total
                        };
                        if values[i] >= 0.0 {
                            sum += values[i] * weight;
                        }
                        if values[i + 1] >= 0.0 {
                            sum += values[i + 1] * (1.0 - weight);
                        }
                        divisor += 1.0;
                    }
                }
                self.f32_row_mut(y as usize, false)?[sample] = sum / divisor;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adt::Point;

    #[test]
    fn bad_pixels_use_the_same_cfa_phase_and_distance_weights() {
        let mut image = RawImage::new(RawImageType::U16);
        image.dimensions = Point::new(19, 5);
        image.create_data().unwrap();
        for y in 0..5 {
            let row = image.u16_row_mut(y, false).unwrap();
            row.fill(1000);
            row[0] = 100;
            row[2] = 200;
            row[4] = 300;
        }
        image.u16_row_mut(2, false).unwrap()[2] = 0;
        image.bad_pixel_positions.push(2 | (2 << 16));
        image.fix_bad_pixels().unwrap();
        assert_eq!(image.u16_row(2, false).unwrap()[2], 200);
    }
}
