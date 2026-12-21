// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/preprocessing/raw2image.cpp and LibRaw::FC.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::Error;

#[derive(Debug, Clone, Copy)]
pub struct BayerGeometry {
    pub raw_width: u16,
    pub raw_height: u16,
    pub pitch_bytes: u32,
    pub width: u16,
    pub height: u16,
    pub left_margin: u16,
    pub top_margin: u16,
    pub filters: u32,
}

#[derive(Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u16; 4]>,
}

/// Get channel black levels from LibRaw's half-open, sensor-relative masks.
pub(crate) fn masked_black_levels(
    mosaic: &[u16],
    geometry: BayerGeometry,
    masks: impl IntoIterator<Item = [usize; 4]>,
) -> Result<Option<[u16; 4]>, Error> {
    let width = usize::from(geometry.raw_width);
    let height = usize::from(geometry.raw_height);
    let pitch = geometry.pitch_bytes as usize / 2;
    if pitch < width || height > 0 && mosaic.len() < (height - 1) * pitch + width {
        return Err(Error::InvalidRawImage);
    }
    let cfa = crate::processing::BayerCfa {
        filters: geometry.filters,
        colors: 3,
    };
    let mut sums = [0u32; 4];
    let mut counts = [0u32; 4];
    let mut zeros = 0;
    for [top, left, bottom, right] in masks {
        for row in top..bottom.min(height) {
            for column in left..right.min(width) {
                let channel = cfa.channel(row, column);
                let sample = mosaic[row * pitch + column];
                sums[channel] = sums[channel].wrapping_add(u32::from(sample));
                counts[channel] += 1;
                zeros += u32::from(sample == 0);
            }
        }
    }
    Ok((zeros < counts[0] && !counts.contains(&0))
        .then(|| std::array::from_fn(|channel| (sums[channel] / counts[channel]) as u16)))
}

/// Copy the Bayer mosaic into LibRaw's four-channel raw2image layout.
///
/// The CFA phase is the one LibRaw stores after identification. The shrink
/// flag is the resolved raw2image_start decision. Pixel orientation remains
/// sensor-relative. This entry point covers the ordinary Bayer branch.
pub fn copy_bayer(
    mosaic: &[u16],
    geometry: BayerGeometry,
    shrink: bool,
    workers: usize,
) -> Result<Image, Error> {
    copy_bayer_inner::<false, false>(mosaic, geometry, shrink, [0; 4], workers)
        .map(|(image, _)| image)
}

pub(crate) fn copy_bayer_subtract_black<const MEASURE_MAXIMUM: bool>(
    mosaic: &[u16],
    geometry: BayerGeometry,
    shrink: bool,
    black: [u16; 4],
    workers: usize,
) -> Result<(Image, u16), Error> {
    copy_bayer_inner::<true, MEASURE_MAXIMUM>(mosaic, geometry, shrink, black, workers)
}

fn copy_bayer_inner<const SUBTRACT_BLACK: bool, const MEASURE_MAXIMUM: bool>(
    mosaic: &[u16],
    geometry: BayerGeometry,
    shrink: bool,
    black: [u16; 4],
    workers: usize,
) -> Result<(Image, u16), Error> {
    let pitch = geometry.pitch_bytes as usize / 2;
    let raw_width = usize::from(geometry.raw_width);
    let raw_height = usize::from(geometry.raw_height);
    let width = usize::from(geometry.width);
    let height = usize::from(geometry.height);
    let left = usize::from(geometry.left_margin);
    let top = usize::from(geometry.top_margin);
    if geometry.filters <= 9 || geometry.filters == u32::MAX {
        return Err(Error::InvalidRawImage);
    }
    if geometry.pitch_bytes & 1 != 0 || pitch < raw_width {
        return Err(Error::InvalidRawImage);
    }
    let required = pitch
        .checked_mul(raw_height.saturating_sub(1))
        .and_then(|offset| offset.checked_add(raw_width))
        .ok_or(Error::InvalidRawImage)?;
    if raw_height > 0 && mosaic.len() < required {
        return Err(Error::InvalidRawImage);
    }
    let shift = usize::from(shrink);
    let output_width = (width + shift) >> shift;
    let output_height = (height + shift) >> shift;
    let mut image = Image {
        width: output_width,
        height: output_height,
        pixels: Vec::new(),
    };
    if output_width == 0 || output_height == 0 {
        return Ok((image, 0));
    }
    let pixels = output_width
        .checked_mul(output_height)
        .ok_or(Error::InvalidRawImage)?;
    image
        .pixels
        .try_reserve_exact(pixels)
        .map_err(|_| Error::InvalidRawImage)?;
    image.pixels.resize(pixels, [0; 4]);
    let copy_width = width.min(raw_width.saturating_sub(left));
    let copy_height = height.min(raw_height.saturating_sub(top));
    if copy_width == 0 || copy_height == 0 {
        return Ok((image, 0));
    }
    let copy_rows = copy_height.div_ceil(1 << shift);
    let rows_per_worker = copy_rows.div_ceil(workers.clamp(1, copy_rows));
    let fill = |rows: &mut [[u16; 4]], output_start: usize| {
        let mut maxima = [0; 2];
        for (offset, output_row) in rows.chunks_exact_mut(output_width).enumerate() {
            let start = (output_start + offset) << shift;
            let end = (start + (1 << shift)).min(copy_height);
            for row in start..end {
                let input = (row + top) * pitch + left;
                let input = &mosaic[input..input + copy_width];
                let phase = geometry.filters >> ((row & 7) * 4);
                let channels = [(phase & 3) as usize, ((phase >> 2) & 3) as usize];
                let subtract = if SUBTRACT_BLACK {
                    channels.map(|c| black[c])
                } else {
                    [0; 2]
                };
                let sample = |value: u16, parity| value.saturating_sub(subtract[parity]);
                if shrink {
                    for (column, &value) in input.iter().enumerate() {
                        let parity = column & 1;
                        let value = sample(value, parity);
                        if MEASURE_MAXIMUM {
                            maxima[parity] = maxima[parity].max(value);
                        }
                        output_row[column >> 1][channels[parity]] = value;
                    }
                } else {
                    let (pairs, last) = input.as_chunks::<2>();
                    for (&[even, odd], pair) in pairs.iter().zip(output_row.as_chunks_mut::<2>().0)
                    {
                        let even = sample(even, 0);
                        let odd = sample(odd, 1);
                        if MEASURE_MAXIMUM {
                            maxima[0] = maxima[0].max(even);
                            maxima[1] = maxima[1].max(odd);
                        }
                        pair[0][channels[0]] = even;
                        pair[1][channels[1]] = odd;
                    }
                    if let [value] = *last {
                        let value = sample(value, 0);
                        if MEASURE_MAXIMUM {
                            maxima[0] = maxima[0].max(value);
                        }
                        output_row[copy_width - 1][channels[0]] = value;
                    }
                }
            }
        }
        maxima[0].max(maxima[1])
    };
    let output = &mut image.pixels[..copy_rows * output_width];
    let maximum = if rows_per_worker == copy_rows {
        fill(output, 0)
    } else {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = output
                .chunks_mut(rows_per_worker * output_width)
                .enumerate()
                .map(|(index, rows)| scope.spawn(move || fill(rows, index * rows_per_worker)))
                .collect();
            jobs.into_iter()
                .map(|job| job.join().unwrap())
                .max()
                .unwrap_or(0)
        })
    };
    Ok((image, maximum))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropped_odd_bayer_image_with_pitch_and_shrink() {
        let geometry = BayerGeometry {
            raw_width: 4,
            raw_height: 4,
            pitch_bytes: 10,
            width: 3,
            height: 3,
            left_margin: 1,
            top_margin: 1,
            filters: 0xb4b4_b4b4,
        };
        let input: Vec<u16> = (0..20).collect();
        let expected = [[6, 7, 12, 11], [8, 0, 0, 13], [16, 17, 0, 0], [18, 0, 0, 0]];
        for workers in [1, 8] {
            let image = copy_bayer(&input, geometry, true, workers).unwrap();
            assert_eq!((image.width, image.height), (2, 2));
            assert_eq!(image.pixels, expected);
        }
    }
}
