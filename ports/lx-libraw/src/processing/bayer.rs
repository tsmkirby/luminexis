// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw src/postprocessing/dcraw_process.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{
    ahd::ahd_with_progress, convert_to_rgb_with_workers, default_scale_gains, fuji_rotate,
    mix_green, ppg_bayer, pre_interpolate_bayer, scale_colors_samples, scale_without_black,
    vng_bayer, BayerCfa, BayerPreparation, RgbHistogram,
};
use crate::lifecycle::{Progress, Stage};
use crate::raw2image::{copy_bayer, copy_bayer_subtract_black, BayerGeometry, Image};
use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessMode {
    Srgb,
    CameraAhd,
    CameraHalfSize,
}

#[derive(Clone, Copy)]
pub(crate) struct BayerProcess<'a> {
    pub geometry: BayerGeometry,
    pub pre_mul: [f32; 4],
    pub rgb_cam: [[f32; 4]; 3],
    pub black: [u16; 4],
    pub common: u32,
    pub repeat: Option<(usize, usize, &'a [u32])>,
    pub white: u32,
    pub raw_color: bool,
    pub zero_is_bad: bool,
}

impl BayerProcess<'_> {
    pub(crate) fn run(
        self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        self.run_with_colors::<3>(mosaic, mode, workers)
    }

    pub(crate) fn run_with_colors<const COLORS: usize>(
        self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        self.run_with_progress::<COLORS>(mosaic, mode, workers, &mut Progress::default())
    }

    pub(crate) fn run_with_progress<const COLORS: usize>(
        self,
        mosaic: &[u16],
        mode: ProcessMode,
        workers: usize,
        progress: &mut Progress<'_>,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let Self {
            geometry,
            black,
            zero_is_bad,
            ..
        } = self;
        let half_size = mode == ProcessMode::CameraHalfSize;
        let cfa = BayerCfa {
            filters: geometry.filters,
            colors: COLORS,
        };
        let (image, measured) = if zero_is_bad {
            let mut image = copy_bayer(mosaic, geometry, half_size, workers)?;
            remove_zeroes(&mut image, geometry, cfa, usize::from(half_size));
            let mut measured = 0;
            for pixel in &mut image.pixels {
                for (sample, level) in pixel.iter_mut().zip(black) {
                    *sample = sample.saturating_sub(level);
                    measured = measured.max(*sample);
                }
            }
            (image, measured)
        } else {
            copy_bayer_subtract_black::<true>(mosaic, geometry, half_size, black, workers)?
        };
        progress.complete(Stage::Raw2Image);
        if zero_is_bad {
            progress.complete(Stage::RemoveZeroes);
        }
        self.finish_with_progress::<COLORS>(image, measured, None, mode, workers, progress)
    }

    pub(crate) fn finish<const COLORS: usize>(
        self,
        image: Image,
        measured: u16,
        fuji_width: Option<u16>,
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        self.finish_with_progress::<COLORS>(
            image,
            measured,
            fuji_width,
            mode,
            workers,
            &mut Progress::default(),
        )
    }

    fn finish_with_progress<const COLORS: usize>(
        self,
        mut image: Image,
        measured: u16,
        fuji_width: Option<u16>,
        mode: ProcessMode,
        workers: usize,
        progress: &mut Progress<'_>,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let Self {
            geometry,
            pre_mul,
            rgb_cam,
            common,
            repeat,
            white,
            raw_color,
            ..
        } = self;
        let srgb = mode == ProcessMode::Srgb;
        let half_size = mode == ProcessMode::CameraHalfSize;
        if srgb {
            progress.notify(Stage::ScaleColors, 0, 2)?;
            let mut maximum = white.wrapping_sub(common);
            let measured = u32::from(measured);
            if measured < maximum && measured as f32 > maximum as f32 * 0.75 {
                maximum = measured;
            }
            let gains = default_scale_gains(pre_mul, maximum);
            if let Some((rows, cols, values)) = repeat {
                scale_colors_samples(&mut image, gains, [0; 4], Some((rows, cols, values)))?;
            } else {
                scale_without_black(&mut image.pixels, gains, workers);
            }
            progress.finish(Stage::ScaleColors)?;
        }
        let mut cfa = BayerCfa {
            colors: COLORS,
            filters: geometry.filters,
        };
        progress.notify(Stage::PreInterpolate, 0, 2)?;
        let mixed = pre_interpolate_bayer(
            &mut image,
            &mut cfa,
            BayerPreparation {
                active_width: usize::from(geometry.width),
                active_height: usize::from(geometry.height),
                shrink: half_size,
                half_size,
                four_color_rgb: false,
            },
        )?;
        progress.finish(Stage::PreInterpolate)?;
        if !half_size {
            if srgb && fuji_width.is_some() {
                ppg_bayer(&mut image, cfa)?;
            } else if COLORS == 4 {
                vng_bayer(&mut image, cfa)?;
            } else {
                ahd_with_progress(&mut image, cfa, rgb_cam, workers, progress)?;
            }
            progress.complete(Stage::Interpolate);
        }
        if mixed {
            mix_green(&mut image, &mut cfa.colors)?;
            progress.complete(Stage::MixGreen);
        }
        if let Some(fuji_width) = fuji_width {
            fuji_rotate(&mut image, fuji_width, half_size, cfa.colors)?;
        }
        progress.complete(Stage::FujiRotate);
        progress.notify(Stage::ConvertRgb, 0, 2)?;
        let histogram = convert_to_rgb_with_workers(
            &mut image,
            &mut cfa.colors,
            rgb_cam,
            i32::from(srgb),
            &mut (!srgb || raw_color),
            workers,
        )?;
        progress.finish(Stage::ConvertRgb)?;
        progress.complete(Stage::Stretch);
        Ok((image, cfa, histogram))
    }
}

fn remove_zeroes(image: &mut Image, geometry: BayerGeometry, cfa: BayerCfa, shift: usize) {
    let width = usize::from(geometry.width);
    let height = usize::from(geometry.height);
    let index = |row, col| (row >> shift) * image.width + (col >> shift);
    for row in 0..height {
        for col in 0..width {
            let channel = cfa.channel(row, col);
            let pixel = index(row, col);
            if image.pixels[pixel][channel] != 0 {
                continue;
            }
            let mut sum = 0u32;
            let mut count = 0u32;
            for y in row.saturating_sub(2)..=(row + 2).min(height - 1) {
                for x in col.saturating_sub(2)..=(col + 2).min(width - 1) {
                    if cfa.channel(y, x) == channel {
                        let value = image.pixels[index(y, x)][channel];
                        sum += u32::from(value);
                        count += u32::from(value != 0);
                    }
                }
            }
            if let Some(average) = sum.checked_div(count) {
                image.pixels[pixel][channel] = average as u16;
            }
        }
    }
}
