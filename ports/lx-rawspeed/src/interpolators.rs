// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed interpolators/Cr2sRawInterpolator.cpp.
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2017-2025 Roman Lebedev

use std::mem::MaybeUninit;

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
    let recipe = Cr2Recipe::new(
        image.uncropped_dimensions(),
        image.cpp(),
        image.metadata.subsampling,
        input,
        coefficients,
        hue,
        conversion,
    )?;
    let pitch = image.pitch() / 2;
    recipe.convert(input, image.u16_storage_mut()?, pitch, threads);
    Ok(())
}

pub(crate) fn create_cr2_sraw(
    image: &mut RawImage,
    input: Array2D<&[u16]>,
    coefficients: [i32; 3],
    hue: i32,
    conversion: Cr2Conversion,
    threads: usize,
) -> Result<()> {
    let recipe = Cr2Recipe::new(
        image.dimensions,
        image.cpp(),
        image.metadata.subsampling,
        input,
        coefficients,
        hue,
        conversion,
    )?;
    // Each validated source MCU produces two RGB pixels per output line.
    // The output bands cover every line exactly once.
    #[allow(unsafe_code)]
    unsafe {
        image.create_u16_data_with(|pixels, pitch| {
            debug_assert_eq!(pixels.len(), pitch * recipe.lines * recipe.height);
            recipe.convert(input, pixels, pitch, threads);
            Ok(())
        })
    }
}

trait RgbSample: Send {
    fn from_sample(value: u16) -> Self;
}

impl RgbSample for u16 {
    #[inline]
    fn from_sample(value: u16) -> Self {
        value
    }
}

impl RgbSample for MaybeUninit<u16> {
    #[inline]
    fn from_sample(value: u16) -> Self {
        Self::new(value)
    }
}

#[derive(Clone, Copy)]
struct Cr2Recipe {
    lines: usize,
    height: usize,
    coefficients: [i32; 3],
    hue: i32,
    conversion: Cr2Conversion,
}

impl Cr2Recipe {
    fn new(
        dim: Point,
        cpp: usize,
        sampling: Point,
        input: Array2D<&[u16]>,
        coefficients: [i32; 3],
        hue: i32,
        conversion: Cr2Conversion,
    ) -> Result<Self> {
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
        if !dim.has_positive_area()
            || cpp != 3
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
        Ok(Self {
            lines,
            height,
            coefficients,
            hue,
            conversion,
        })
    }

    fn convert<T: RgbSample>(
        self,
        input: Array2D<&[u16]>,
        pixels: &mut [T],
        pitch: usize,
        threads: usize,
    ) {
        let band_height = if self.lines == 1 {
            self.height
        } else {
            self.height.div_ceil(threads.clamp(1, self.height))
        };
        std::thread::scope(|scope| {
            for (band, output) in pixels
                .chunks_mut(band_height * pitch * self.lines)
                .enumerate()
            {
                let first = band * band_height;
                if band_height == self.height {
                    self.band(input, output, pitch, first);
                } else {
                    scope.spawn(move || self.band(input, output, pitch, first));
                }
            }
        });
    }

    fn band<T: RgbSample>(
        self,
        input: Array2D<&[u16]>,
        output: &mut [T],
        pitch: usize,
        first: usize,
    ) {
        match self.conversion {
            Cr2Conversion::Eos40D => self.convert_band::<0, T>(input, output, pitch, first),
            Cr2Conversion::Matrix => self.convert_band::<1, T>(input, output, pitch, first),
            Cr2Conversion::Eos5dMarkIii => self.convert_band::<2, T>(input, output, pitch, first),
        }
    }

    fn convert_band<const VERSION: u8, T: RgbSample>(
        self,
        input: Array2D<&[u16]>,
        output: &mut [T],
        pitch: usize,
        first: usize,
    ) {
        for (offset, dest) in output.chunks_exact_mut(pitch * self.lines).enumerate() {
            let y = first + offset;
            let top = input.row(y).expect("valid row");
            if self.lines == 1 {
                let mcus = top.as_chunks::<4>().0;
                let (last, left) = mcus.split_last().expect("validated MCU count");
                let mut chroma = self.chroma(mcus[0][2], mcus[0][3]);
                let mut dest = dest.as_chunks_mut::<6>().0.iter_mut();
                for ((mcu, right), out) in left.iter().zip(&mcus[1..]).zip(&mut dest) {
                    let next = self.chroma(right[2], right[3]);
                    *out = self.rgb_pair::<VERSION, T>(
                        mcu[0],
                        mcu[1],
                        chroma,
                        average_two(chroma, next),
                    );
                    chroma = next;
                }
                *dest.next().expect("last output MCU") = self.rgb_pair::<VERSION, T>(
                    last[0],
                    last[1],
                    chroma,
                    average_two(chroma, chroma),
                );
            } else {
                let bottom = input
                    .row((y + 1).min(self.height - 1))
                    .expect("valid next row");
                self.convert_420::<VERSION, T>(top, bottom, dest, pitch);
            }
        }
    }

    fn convert_420<const VERSION: u8, T: RgbSample>(
        self,
        top: &[u16],
        bottom: &[u16],
        dest: &mut [T],
        pitch: usize,
    ) {
        let top = top.as_chunks::<6>().0;
        let bottom = bottom.as_chunks::<6>().0;
        let (upper, lower) = dest.split_at_mut(pitch);
        let mut output = upper
            .as_chunks_mut::<6>()
            .0
            .iter_mut()
            .zip(lower.as_chunks_mut::<6>().0);
        let (last, left) = top.split_last().expect("validated MCU count");
        let mut a = self.chroma(top[0][4], top[0][5]);
        let mut c = self.chroma(bottom[0][4], bottom[0][5]);
        for ((mcu, (right, below_right)), (upper, lower)) in left
            .iter()
            .zip(top[1..].iter().zip(&bottom[1..]))
            .zip(&mut output)
        {
            let b = self.chroma(right[4], right[5]);
            let d = self.chroma(below_right[4], below_right[5]);
            let diagonal = std::array::from_fn(|i| {
                a[i].wrapping_add(b[i])
                    .wrapping_add(c[i])
                    .wrapping_add(d[i])
                    >> 2
            });
            *upper = self.rgb_pair::<VERSION, T>(mcu[0], mcu[1], a, average_two(a, b));
            *lower = self.rgb_pair::<VERSION, T>(mcu[2], mcu[3], average_two(a, c), diagonal);
            a = b;
            c = d;
        }
        let (upper, lower) = output.next().expect("last output MCU");
        let diagonal =
            std::array::from_fn(|i| a[i].wrapping_mul(2).wrapping_add(c[i].wrapping_mul(2)) >> 2);
        *upper = self.rgb_pair::<VERSION, T>(last[0], last[1], a, average_two(a, a));
        *lower = self.rgb_pair::<VERSION, T>(last[2], last[3], average_two(a, c), diagonal);
    }

    #[inline]
    fn chroma(self, cb: u16, cr: u16) -> [i32; 2] {
        [i32::from(cb) - 16384, i32::from(cr) - 16384].map(|value| value.wrapping_add(self.hue))
    }

    #[inline]
    fn rgb_pair<const VERSION: u8, T: RgbSample>(
        self,
        first: u16,
        second: u16,
        [a, b]: [i32; 2],
        [c, d]: [i32; 2],
    ) -> [T; 6] {
        let [r0, g0, b0] = self.rgb::<VERSION>(i32::from(first), a, b);
        let [r1, g1, b1] = self.rgb::<VERSION>(i32::from(second), c, d);
        [r0, g0, b0, r1, g1, b1].map(T::from_sample)
    }

    #[inline]
    fn rgb<const VERSION: u8>(self, y: i32, cb: i32, cr: i32) -> [u16; 3] {
        let combine = |a: i32, b: i32| cb.wrapping_mul(a).wrapping_add(cr.wrapping_mul(b)) >> 12;
        let values = match VERSION {
            0 => [
                y.wrapping_add(cr).wrapping_sub(512),
                y.wrapping_add(combine(-778, -2048)).wrapping_sub(512),
                y.wrapping_add(cb).wrapping_sub(512),
            ],
            1 => [
                y.wrapping_add(combine(50, 22929)),
                y.wrapping_add(combine(-5640, -11751)),
                y.wrapping_add(combine(29040, -101)),
            ],
            _ => [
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
