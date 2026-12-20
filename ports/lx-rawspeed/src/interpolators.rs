// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed interpolators/Cr2sRawInterpolator.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use crate::adt::{Array2D, Point};
use crate::common::RawImage;
use crate::decoders::decoder_error;
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cr2Conversion {
    Eos40D,
    Matrix,
    Eos5dMarkIii,
}

/// Convert Canon's packed YCbCr MCUs to interpolated RGB.
/// RawSpeed processes 4:2:2 serially and distributes 4:2:0 row pairs.
pub fn interpolate_cr2_sraw(
    image: &mut RawImage,
    input: Array2D<&[u16]>,
    coefficients: [i32; 3],
    hue: i32,
    conversion: Cr2Conversion,
    threads: usize,
) -> Result<()> {
    let sampling = image.metadata.subsampling;
    let lines = match sampling {
        Point { x: 2, y: 1 } => 1,
        Point { x: 2, y: 2 } if conversion != Cr2Conversion::Eos40D => 2,
        _ => {
            return Err(decoder_error(format!(
                "Unknown subsampling: ({}; {})",
                sampling.x, sampling.y
            )))
        }
    };
    let dim = image.uncropped_dimensions();
    if !dim.has_positive_area()
        || image.cpp() != 3
        || dim.x % 2 != 0
        || !(dim.y as usize).is_multiple_of(lines)
    {
        return Err(decoder_error("Invalid sRAW image dimensions"));
    }
    let mcus = dim.x as usize / 2;
    let height = dim.y as usize / lines;
    let samples = 2 * lines + 2;
    if mcus <= 1 || input.width() != mcus * samples || input.height() != height {
        return Err(decoder_error("Invalid packed sRAW dimensions"));
    }
    let pitch = image.pitch() / 2;
    let pixels = image.u16_storage_mut()?;
    let band_height = if lines == 1 {
        height
    } else {
        height.div_ceil(threads.clamp(1, height))
    };
    let recipe = Cr2Recipe {
        lines,
        samples,
        mcus,
        height,
        coefficients,
        hue,
        conversion,
    };
    std::thread::scope(|scope| {
        for (band, output) in pixels.chunks_mut(band_height * pitch * lines).enumerate() {
            let first = band * band_height;
            if band_height == height {
                recipe.band(input, output, pitch, first);
            } else {
                scope.spawn(move || recipe.band(input, output, pitch, first));
            }
        }
    });
    Ok(())
}

#[derive(Clone, Copy)]
struct Cr2Recipe {
    lines: usize,
    samples: usize,
    mcus: usize,
    height: usize,
    coefficients: [i32; 3],
    hue: i32,
    conversion: Cr2Conversion,
}

impl Cr2Recipe {
    fn band(self, input: Array2D<&[u16]>, output: &mut [u16], pitch: usize, first: usize) {
        for (offset, dest) in output.chunks_exact_mut(pitch * self.lines).enumerate() {
            let y = first + offset;
            let top = input.row(y).expect("valid row");
            let bottom = input
                .row((y + 1).min(self.height - 1))
                .expect("valid next row");
            for x in 0..self.mcus {
                let right = (x + 1).min(self.mcus - 1);
                let a = self.chroma(top, x);
                let b = self.chroma(top, right);
                let c = self.chroma(bottom, x);
                let d = self.chroma(bottom, right);
                let chroma = [
                    a,
                    average_two(a, b),
                    average_two(a, c),
                    [
                        a[0].wrapping_add(b[0])
                            .wrapping_add(c[0])
                            .wrapping_add(d[0])
                            >> 2,
                        a[1].wrapping_add(b[1])
                            .wrapping_add(c[1])
                            .wrapping_add(d[1])
                            >> 2,
                    ],
                ];
                for (pixel, &[cb, cr]) in chroma.iter().enumerate().take(2 * self.lines) {
                    let dest_index = pitch * (pixel / 2) + 6 * x + 3 * (pixel % 2);
                    let y = i32::from(top[self.samples * x + pixel]);
                    dest[dest_index..dest_index + 3].copy_from_slice(&self.rgb(y, cb, cr));
                }
            }
        }
    }

    fn chroma(self, row: &[u16], x: usize) -> [i32; 2] {
        let i = self.samples * x + 2 * self.lines;
        [i32::from(row[i]) - 16384, i32::from(row[i + 1]) - 16384]
            .map(|value| value.wrapping_add(self.hue))
    }

    fn rgb(self, y: i32, cb: i32, cr: i32) -> [u16; 3] {
        let combine = |a: i32, b: i32| cb.wrapping_mul(a).wrapping_add(cr.wrapping_mul(b)) >> 12;
        let values = match self.conversion {
            Cr2Conversion::Eos40D => [
                y.wrapping_add(cr).wrapping_sub(512),
                y.wrapping_add(combine(-778, -2048)).wrapping_sub(512),
                y.wrapping_add(cb).wrapping_sub(512),
            ],
            Cr2Conversion::Matrix => [
                y.wrapping_add(combine(50, 22929)),
                y.wrapping_add(combine(-5640, -11751)),
                y.wrapping_add(combine(29040, -101)),
            ],
            Cr2Conversion::Eos5dMarkIii => [
                y.wrapping_add(cr),
                y.wrapping_add(combine(-778, -2048)),
                y.wrapping_add(cb),
            ],
        };
        std::array::from_fn(|i| {
            (values[i].wrapping_mul(self.coefficients[i]) >> 8).clamp(0, 65535) as u16
        })
    }
}

fn average_two(a: [i32; 2], b: [i32; 2]) -> [i32; 2] {
    [a[0].wrapping_add(b[0]) >> 1, a[1].wrapping_add(b[1]) >> 1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::RawImageType;

    #[test]
    fn canon_420_retains_last_chroma_and_is_thread_invariant() {
        let packed = [
            10, 20, 30, 40, 16384, 16400, 50, 60, 70, 80, 16384, 16416, 90, 100, 110, 120, 16384,
            16432, 130, 140, 150, 160, 16384, 16448,
        ];
        let input = Array2D::new(packed.as_slice(), 12, 2, 12).unwrap();
        let run = |threads| {
            let mut image = RawImage::new(RawImageType::U16);
            image.dimensions = Point::new(4, 4);
            image.metadata.subsampling = Point::new(2, 2);
            image.set_cpp(3).unwrap();
            image.create_data().unwrap();
            interpolate_cr2_sraw(
                &mut image,
                input,
                [256; 3],
                0,
                Cr2Conversion::Eos5dMarkIii,
                threads,
            )
            .unwrap();
            (0..4)
                .map(|y| image.u16_row(y, false).unwrap().to_vec())
                .collect::<Vec<_>>()
        };
        let first = run(1);
        assert_eq!(first, run(8));
        assert_eq!(
            first
                .iter()
                .map(|row| [row[0], row[3], row[6], row[9]])
                .collect::<Vec<_>>(),
            [
                [26, 44, 82, 92],
                [62, 80, 118, 128],
                [138, 156, 194, 204],
                [158, 176, 214, 224]
            ]
        );
    }
}
