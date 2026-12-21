// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from LibRaw's misc_demosaic.cpp, postprocessing, and aspect_ratio.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

//! Individual LibRaw processing stages over the four-channel raw2image layout.

use crate::raw2image::Image;
use crate::Error::{self, InvalidRawImage};

mod aahd;
mod ahd;
mod bayer;
mod dcb;
mod dht;
mod highlights;
mod rgb;
mod vng;
mod wavelet;
mod xtrans;
pub use aahd::aahd_bayer;
pub use ahd::ahd_bayer;
pub(crate) use bayer::BayerProcess;
pub use bayer::ProcessMode;
pub use dcb::{dcb_bayer, dcb_bayer_enhanced};
pub use dht::dht_bayer;
pub use highlights::process_highlights;
use rgb::camera_coefficients_for_colors;
pub(crate) use rgb::{camera_coefficients, camera_coefficients_f64, convert_to_rgb_with_workers};
pub use rgb::{convert_to_rgb, RgbHistogram};
pub use vng::vng_bayer;
pub use wavelet::{wavelet_denoise, WaveletLevels};
pub(crate) use xtrans::interpolate as xtrans_interpolate;

pub(crate) fn adobe_camera_coefficients(coefficients: [i16; 9]) -> ([f32; 4], [[f32; 4]; 3]) {
    let mut xyz = [[0.; 3]; 4];
    for (value, coefficient) in xyz.iter_mut().flatten().zip(coefficients) {
        *value = f32::from(coefficient) * 0.0001;
    }
    let mut pre_mul = [1., 1., 1., 0.];
    let mut rgb_cam = [[0.; 4]; 3];
    camera_coefficients(xyz, &mut pre_mul, &mut rgb_cam);
    (pre_mul, rgb_cam)
}

pub(crate) fn adobe_camera_coefficients_four(
    coefficients: [[i16; 3]; 4],
) -> ([f32; 4], [[f32; 4]; 3]) {
    let xyz = coefficients.map(|row| row.map(|value| f64::from(f32::from(value) * 0.0001)));
    let mut pre_mul = [1.; 4];
    let mut rgb_cam = [[0.; 4]; 3];
    camera_coefficients_for_colors::<4>(xyz, &mut pre_mul, &mut rgb_cam);
    (pre_mul, rgb_cam)
}

pub(crate) struct ColorProcess {
    pub pre_mul: [f32; 4],
    pub rgb_cam: [[f32; 4]; 3],
    pub white: u32,
    pub black: u16,
}

pub(crate) fn compensate_applied_white_balance(pre_mul: &mut [f32; 4], cam_mul: [f32; 3]) {
    if cam_mul.iter().all(|&value| value > 0.00001) {
        for (gain, camera_gain) in pre_mul.iter_mut().zip(cam_mul) {
            *gain /= camera_gain;
        }
    }
}

impl ColorProcess {
    /// Default processing of a cropped, interleaved sensor image. LibRaw disables
    /// raw2image shrink when the loader supplies full-colour pixels.
    pub(crate) fn run(
        self,
        mut image: Image,
        mode: ProcessMode,
        workers: usize,
    ) -> Result<(Image, BayerCfa, RgbHistogram), Error> {
        let srgb = mode == ProcessMode::Srgb;
        if self.black != 0 {
            for sample in image.pixels.iter_mut().flatten() {
                *sample = sample.saturating_sub(self.black);
            }
        }
        if srgb {
            let mut maximum = self.white - u32::from(self.black);
            let measured = u32::from(image.pixels.iter().flatten().copied().max().unwrap_or(0));
            if measured < maximum && measured as f32 > maximum as f32 * 0.75 {
                maximum = measured;
            }
            scale_without_black(
                &mut image.pixels,
                default_scale_gains(self.pre_mul, maximum),
                workers,
            );
        }
        let mut cfa = BayerCfa {
            colors: 3,
            filters: 0,
        };
        let histogram = convert_to_rgb_with_workers(
            &mut image,
            &mut cfa.colors,
            self.rgb_cam,
            i32::from(srgb),
            &mut !srgb,
            workers,
        )?;
        Ok((image, cfa, histogram))
    }
}

/// Average the two interpolated green channels after four-colour processing.
pub fn mix_green(image: &mut Image, colors: &mut usize) -> Result<(), Error> {
    validate_image(image)?;
    *colors = 3;
    for pixel in &mut image.pixels {
        pixel[1] = ((u32::from(pixel[1]) + u32::from(pixel[3])) >> 1) as u16;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub struct BayerCfa {
    pub filters: u32,
    pub colors: usize,
}

impl BayerCfa {
    pub(crate) fn from_pattern(pattern: &[u8]) -> Option<Self> {
        let filters = match pattern {
            [0, 1, 1, 2] => 0xb4b4_b4b4,
            [1, 0, 2, 1] => 0xe1e1_e1e1,
            [1, 2, 0, 1] => 0x4b4b_4b4b,
            [2, 1, 1, 0] => 0x1e1e_1e1e,
            _ => return None,
        };
        Some(Self { filters, colors: 3 })
    }

    pub(crate) fn channel(self, row: usize, col: usize) -> usize {
        ((self.filters >> (((row & 7) * 2 + (col & 1)) * 2)) & 3) as usize
    }

    fn validate(self) -> Result<(), Error> {
        if self.filters <= 1000 || self.filters == u32::MAX || !(3..=4).contains(&self.colors) {
            return Err(InvalidRawImage);
        }
        Ok(())
    }

    fn is_three_color_bayer(self) -> bool {
        self.colors == 3 && [0x16161616, 0x61616161, 0x49494949, 0x94949494].contains(&self.filters)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BayerPreparation {
    pub active_width: usize,
    pub active_height: usize,
    pub shrink: bool,
    pub half_size: bool,
    pub four_color_rgb: bool,
}

/// Resolve the ordinary Bayer pre-interpolation state and return LibRaw's mix-green flag.
pub fn pre_interpolate_bayer(
    image: &mut Image,
    cfa: &mut BayerCfa,
    options: BayerPreparation,
) -> Result<bool, Error> {
    validate_image(image)?;
    cfa.validate()?;
    let BayerPreparation {
        active_width,
        active_height,
        shrink,
        half_size,
        four_color_rgb,
    } = options;
    let shift = usize::from(shrink);
    if (image.width, image.height)
        != (
            active_width.div_ceil(1 << shift),
            active_height.div_ceil(1 << shift),
        )
    {
        return Err(InvalidRawImage);
    }
    if shrink && !half_size {
        let mut expanded = allocate(active_width, active_height)?;
        for (row, line) in expanded.pixels.chunks_exact_mut(active_width).enumerate() {
            for (col, pixel) in line.iter_mut().enumerate() {
                let channel = cfa.channel(row, col);
                pixel[channel] = image.pixels[(row / 2) * image.width + col / 2][channel];
            }
        }
        *image = expanded;
    }
    let mix_green = cfa.colors == 3 && (four_color_rgb ^ half_size);
    if cfa.colors == 3 {
        if four_color_rgb || half_size {
            cfa.colors += 1;
        } else {
            for row in ((cfa.channel(1, 0) >> 1)..image.height).step_by(2) {
                for col in ((cfa.channel(row, 1) & 1)..image.width).step_by(2) {
                    let pixel = &mut image.pixels[row * image.width + col];
                    pixel[1] = pixel[3];
                }
            }
            cfa.filters &= !((cfa.filters & 0x5555_5555) << 1);
        }
    }
    if half_size {
        cfa.filters = 0;
    }
    Ok(mix_green)
}

/// LibRaw's linear interpolation for ordinary Bayer, including its one-pixel border.
pub fn bilinear_bayer(image: &mut Image, cfa: BayerCfa) -> Result<(), Error> {
    validate_image(image)?;
    cfa.validate()?;
    let (width, height) = (image.width, image.height);
    border_interpolate(image, cfa, 1);
    for row in 1..height - 1 {
        for col in 1..width - 1 {
            let center = cfa.channel(row, col);
            let mut sum = [0u32; 4];
            let mut weights = [0u32; 4];
            for y in row - 1..=row + 1 {
                for x in col - 1..=col + 1 {
                    let channel = cfa.channel(y, x);
                    if channel != center {
                        let weight = 1 << u32::from(y == row || x == col);
                        sum[channel] += u32::from(image.pixels[y * width + x][channel]) * weight;
                        weights[channel] += weight;
                    }
                }
            }
            let pixel = &mut image.pixels[row * width + col];
            for channel in 0..cfa.colors {
                if channel != center {
                    pixel[channel] = ((sum[channel]
                        * 256u32.checked_div(weights[channel]).unwrap_or(0))
                        >> 8) as u16;
                }
            }
        }
    }
    Ok(())
}

fn border_interpolate(image: &mut Image, cfa: BayerCfa, border: usize) {
    interpolate_border(image, |row, col| cfa.channel(row, col), cfa.colors, border);
}

fn interpolate_border(
    image: &mut Image,
    channel_at: impl Fn(usize, usize) -> usize,
    colors: usize,
    border: usize,
) {
    let (width, height) = (image.width, image.height);
    for row in 0..height {
        let mut col = 0;
        while col < width {
            if col == border && row >= border && row + border < height && width > 2 * border {
                col = width - border;
            }
            let mut sum = [0u32; 4];
            let mut count = [0u32; 4];
            for y in row.saturating_sub(1)..=(row + 1).min(height - 1) {
                for x in col.saturating_sub(1)..=(col + 1).min(width - 1) {
                    let channel = channel_at(y, x);
                    sum[channel] += u32::from(image.pixels[y * width + x][channel]);
                    count[channel] += 1;
                }
            }
            let center = channel_at(row, col);
            let pixel = &mut image.pixels[row * width + col];
            for channel in 0..colors {
                if channel != center && count[channel] != 0 {
                    pixel[channel] = (sum[channel] / count[channel]) as u16;
                }
            }
            col += 1;
        }
    }
}

/// Patterned Pixel Grouping interpolation for a collapsed three-colour Bayer CFA.
pub fn ppg_bayer(image: &mut Image, cfa: BayerCfa) -> Result<(), Error> {
    validate_image(image)?;
    cfa.validate()?;
    // The reference dispatch only reaches PPG for ordinary three-colour Bayer.
    if !cfa.is_three_color_bayer() || image.width < 7 || image.height < 7 {
        return Err(InvalidRawImage);
    }
    let (width, height) = (image.width, image.height);
    border_interpolate(image, cfa, 3);

    let directions = [1, width as isize];
    for row in 3..height - 3 {
        let first = 3 + (cfa.channel(row, 3) & 1);
        let color = cfa.channel(row, first);
        for col in (first..width - 3).step_by(2) {
            let index = row * width + col;
            let sample = |delta, channel| ppg_sample(image, index, delta, channel);
            let center = sample(0, color);
            let candidates = directions.map(|delta| {
                let green = [sample(-delta, 1), sample(delta, 1)];
                let outer = [sample(-2 * delta, color), sample(2 * delta, color)];
                let guess = 2 * (green[0] + center + green[1]) - outer[0] - outer[1];
                let gradient = 3
                    * ((outer[0] - center).abs()
                        + (outer[1] - center).abs()
                        + (green[0] - green[1]).abs())
                    + 2 * ((sample(3 * delta, 1) - green[1]).abs()
                        + (sample(-3 * delta, 1) - green[0]).abs());
                (
                    gradient,
                    (guess >> 2).clamp(green[0].min(green[1]), green[0].max(green[1])),
                )
            });
            let best = usize::from(candidates[0].0 > candidates[1].0);
            image.pixels[index][1] = candidates[best].1 as u16;
        }
    }
    for row in 1..height - 1 {
        let first = 1 + (cfa.channel(row, 2) & 1);
        let horizontal_color = cfa.channel(row, first + 1);
        for col in (first..width - 1).step_by(2) {
            let index = row * width + col;
            for (delta, color) in directions
                .into_iter()
                .zip([horizontal_color, 2 - horizontal_color])
            {
                let (_, guess) = ppg_chroma(image, index, delta, color);
                image.pixels[index][color] = (guess >> 1).clamp(0, 65535) as u16;
            }
        }
    }
    for row in 1..height - 1 {
        let first = 1 + (cfa.channel(row, 1) & 1);
        let color = 2 - cfa.channel(row, first);
        for col in (first..width - 1).step_by(2) {
            let index = row * width + col;
            let (a, guess_a) = ppg_chroma(image, index, width as isize + 1, color);
            let (b, guess_b) = ppg_chroma(image, index, width as isize - 1, color);
            let value = match a.cmp(&b) {
                std::cmp::Ordering::Less => guess_a >> 1,
                std::cmp::Ordering::Greater => guess_b >> 1,
                std::cmp::Ordering::Equal => (guess_a + guess_b) >> 2,
            };
            image.pixels[index][color] = value.clamp(0, 65535) as u16;
        }
    }
    Ok(())
}

fn ppg_sample(image: &Image, index: usize, delta: isize, channel: usize) -> i32 {
    i32::from(image.pixels[index.wrapping_add_signed(delta)][channel])
}

fn ppg_chroma(image: &Image, index: usize, delta: isize, channel: usize) -> (i32, i32) {
    let left = ppg_sample(image, index, -delta, channel);
    let right = ppg_sample(image, index, delta, channel);
    let green = ppg_sample(image, index, 0, 1);
    let green_a = ppg_sample(image, index, -delta, 1);
    let green_b = ppg_sample(image, index, delta, 1);
    let difference = (left - right).abs() + (green_a - green).abs() + (green_b - green).abs();
    (difference, left + right + 2 * green - green_a - green_b)
}

/// Apply LibRaw's red and blue chroma median passes, including channel 3 scratch state.
pub fn median_filter(image: &mut Image, passes: usize) -> Result<(), Error> {
    validate_image(image)?;
    let (width, height) = (image.width, image.height);
    for _ in 0..passes {
        for channel in [0, 2] {
            for pixel in &mut image.pixels {
                pixel[3] = pixel[channel];
            }
            for row in 1..height - 1 {
                for col in 1..width - 1 {
                    let mut differences = [0; 9];
                    for (y, line) in differences.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let start = (row + y - 1) * width + col - 1;
                        for (difference, pixel) in
                            line.iter_mut().zip(&image.pixels[start..start + 3])
                        {
                            *difference = i32::from(pixel[3]) - i32::from(pixel[1]);
                        }
                    }
                    let (_, median, _) = differences.select_nth_unstable(4);
                    let pixel = &mut image.pixels[row * width + col];
                    pixel[channel] = (*median + i32::from(pixel[1])).clamp(0, 65535) as u16;
                }
            }
        }
    }
    Ok(())
}

/// The per-sample loop of scale_colors, using resolved gains and black levels.
pub fn scale_colors_samples(
    image: &mut Image,
    gains: [f32; 4],
    channel_black: [u32; 4],
    pattern: Option<(usize, usize, &[u32])>,
) -> Result<(), Error> {
    validate_image(image)?;
    if pattern.is_none() && channel_black == [0; 4] && gains.iter().all(|gain| gain.is_finite()) {
        scale_without_black(&mut image.pixels, gains, 1);
        return Ok(());
    }
    if let Some((rows, cols, levels)) = pattern {
        if rows == 0 || cols == 0 || rows.checked_mul(cols) != Some(levels.len()) {
            return Err(InvalidRawImage);
        }
    }
    for (row, line) in image.pixels.chunks_exact_mut(image.width).enumerate() {
        for (col, pixel) in line.iter_mut().enumerate() {
            let local_black = pattern.map_or(0, |(rows, cols, levels)| {
                levels[(row % rows) * cols + col % cols]
            });
            for (channel, value) in pixel.iter_mut().enumerate() {
                let black = channel_black[channel].wrapping_add(local_black) as i32;
                let corrected = i32::from(*value).wrapping_sub(black);
                let scaled = if *value == 0 {
                    0.0
                } else {
                    corrected as f32 * gains[channel]
                };
                *value = (scaled as i32).clamp(0, 65535) as u16;
            }
        }
    }
    Ok(())
}

pub(crate) fn default_scale_gains(mut gains: [f32; 4], maximum: u32) -> [f32; 4] {
    if gains[1] == 0. {
        gains[1] = 1.;
    }
    if gains[3] == 0. {
        gains[3] = gains[1];
    }
    let min = gains.into_iter().fold(f32::INFINITY, f32::min);
    if f64::from(min) > 0.00001 && maximum > 0 {
        // The archive forms two reciprocals, then scales the normalized gains.
        let normalize = 1. / min;
        let white = (1. / maximum as f32) * 65535.;
        gains.map(|gain| (gain * normalize) * white)
    } else {
        [1.; 4]
    }
}

pub(crate) fn scale_without_black(pixels: &mut [[u16; 4]], gains: [f32; 4], workers: usize) {
    let scale = |pixels: &mut [[u16; 4]]| {
        for pixel in pixels {
            for (sample, gain) in pixel.iter_mut().zip(gains) {
                *sample = (f32::from(*sample) * gain) as u16;
            }
        }
    };
    let workers = workers.clamp(1, pixels.len().div_ceil(65536).max(1));
    if workers == 1 {
        scale(pixels);
    } else {
        let chunk_size = pixels.len().div_ceil(workers);
        std::thread::scope(|scope| {
            for pixels in pixels.chunks_mut(chunk_size) {
                scope.spawn(move || scale(pixels));
            }
        });
    }
}

/// Match Bayer's second green to the first in locally flat, unsaturated regions.
pub fn green_matching(
    image: &mut Image,
    cfa: BayerCfa,
    maximum: u32,
    shrink: bool,
    half_size: bool,
) -> Result<(), Error> {
    validate_image(image)?;
    if shrink || half_size || image.width <= 5 || image.height <= 5 {
        return Ok(());
    }
    cfa.validate()?;
    let mut row = 2;
    let mut col = 2;
    if cfa.channel(row, col) != 3 {
        row += 1;
    }
    if cfa.channel(row, col) != 3 {
        col += 1;
    }
    if cfa.channel(row, col) != 3 {
        row -= 1;
    }
    if cfa.channel(row, col) != 3 {
        return Err(InvalidRawImage);
    }

    let (width, height) = (image.width, image.height);
    let mut snapshot = allocate(width, height)?;
    snapshot.pixels.copy_from_slice(&image.pixels);
    let threshold = f64::from(maximum as f32 * 0.01);
    for y in (row..height - 3).step_by(2) {
        for x in (col..width - 3).step_by(2) {
            let at = y * width + x;
            let a = [
                at - width - 1,
                at - width + 1,
                at + width - 1,
                at + width + 1,
            ]
            .map(|index| i32::from(snapshot.pixels[index][1]));
            let b = [at - 2 * width, at + 2 * width, at - 2, at + 2]
                .map(|index| i32::from(snapshot.pixels[index][3]));
            let value = f64::from(snapshot.pixels[at][3]);
            if value < f64::from(maximum) * 0.95
                && green_contrast(a) < threshold
                && green_contrast(b) < threshold
            {
                let m1 = f64::from(a.iter().sum::<i32>()) * 0.25;
                let m2 = f64::from(b.iter().sum::<i32>()) * 0.25;
                let corrected = (value * m1 / m2) as f32;
                image.pixels[at][3] = if corrected > 65535.0 {
                    65535
                } else {
                    corrected as u16
                };
            }
        }
    }
    Ok(())
}

fn green_contrast([a, b, c, d]: [i32; 4]) -> f64 {
    let sum = (a - b).abs()
        + (a - c).abs()
        + (a - d).abs()
        + (b - c).abs()
        + (c - d).abs()
        + (b - d).abs();
    f64::from(sum) * (1.0 / 6.0)
}

/// Stretch the raster using the integral source coordinates in LibRaw's aspect stage.
pub fn stretch(image: &mut Image, pixel_aspect: f64, colors: usize) -> Result<(), Error> {
    validate_image(image)?;
    if !pixel_aspect.is_finite() || pixel_aspect <= 0.0 || !(1..=4).contains(&colors) {
        return Err(InvalidRawImage);
    }
    if pixel_aspect == 1.0 {
        return Ok(());
    }
    let vertical = pixel_aspect < 1.0;
    let (width, height) = if vertical {
        (
            image.width,
            dimension(image.height as f64 / pixel_aspect + 0.5)?,
        )
    } else {
        (
            dimension(image.width as f64 * pixel_aspect + 0.5)?,
            image.height,
        )
    };
    let mut output = allocate(width, height)?;
    let mut position = 0.0;
    if vertical {
        for row in output.pixels.chunks_exact_mut(width) {
            let start = (position as usize) * width;
            let source = image
                .pixels
                .get(start..start + width)
                .ok_or(InvalidRawImage)?;
            for (pixel, value) in row.iter_mut().zip(source) {
                pixel[..colors].copy_from_slice(&value[..colors]);
            }
            position += pixel_aspect;
        }
    } else {
        let step = 1.0 / pixel_aspect;
        for col in 0..width {
            let source_col = position as usize;
            if source_col >= image.width {
                return Err(InvalidRawImage);
            }
            for row in 0..height {
                output.pixels[row * width + col][..colors]
                    .copy_from_slice(&image.pixels[row * image.width + source_col][..colors]);
            }
            position += step;
        }
    }
    *image = output;
    Ok(())
}

/// Rotate a SuperCCD raster after interpolation.
pub fn fuji_rotate(
    image: &mut Image,
    fuji_width: u16,
    shrink: bool,
    colors: usize,
) -> Result<(), Error> {
    validate_image(image)?;
    if fuji_width == 0 {
        return Ok(());
    }
    let shift = usize::from(shrink);
    let fuji_width = (usize::from(fuji_width) - 1 + shift) >> shift;
    if image.width < 2
        || image.height < 2
        || fuji_width >= image.height
        || !(1..=4).contains(&colors)
    {
        return Err(InvalidRawImage);
    }
    let step = 0.5_f64.sqrt();
    let width = dimension(fuji_width as f64 / step)?;
    let height = dimension((image.height - fuji_width) as f64 / step)?;
    let mut output = allocate(width, height)?;
    for (row, line) in output.pixels.chunks_exact_mut(width).enumerate() {
        for (col, pixel) in line.iter_mut().enumerate() {
            let r = (fuji_width as f64 + (row as f64 - col as f64) * step) as f32;
            let c = ((row + col) as f64 * step) as f32;
            // A coordinate between -1 and 0 truncates to index zero in the reference.
            let y = r as i32 as usize;
            let x = c as usize;
            if y > image.height - 2 || x > image.width - 2 {
                continue;
            }
            let fr = r - y as f32;
            let fc = c - x as f32;
            let top = y * image.width + x;
            let bottom = top + image.width;
            for (channel, sample) in pixel.iter_mut().enumerate().take(colors) {
                let at = |index: usize| f32::from(image.pixels[index][channel]);
                let a = at(top) * (1.0 - fc) + at(top + 1) * fc;
                let b = at(bottom) * (1.0 - fc) + at(bottom + 1) * fc;
                *sample = (a * (1.0 - fr) + b * fr) as i32 as u16;
            }
        }
    }
    *image = output;
    Ok(())
}

fn dimension(value: f64) -> Result<usize, Error> {
    if (1.0..65536.0).contains(&value) {
        Ok(value as usize)
    } else {
        Err(InvalidRawImage)
    }
}

fn validate_image(image: &Image) -> Result<(), Error> {
    if image.width == 0
        || image.height == 0
        || image.width.checked_mul(image.height) != Some(image.pixels.len())
    {
        return Err(InvalidRawImage);
    }
    Ok(())
}

fn allocate(width: usize, height: usize) -> Result<Image, Error> {
    let len = width.checked_mul(height).ok_or(InvalidRawImage)?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).map_err(|_| InvalidRawImage)?;
    pixels.resize(len, [0; 4]);
    Ok(Image {
        width,
        height,
        pixels,
    })
}
