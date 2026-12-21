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
    copy_bayer_inner::<false>(mosaic, geometry, shrink, [0; 4], workers)
}

pub(crate) fn copy_bayer_subtract_black(
    mosaic: &[u16],
    geometry: BayerGeometry,
    shrink: bool,
    black: [u16; 4],
    workers: usize,
) -> Result<Image, Error> {
    copy_bayer_inner::<true>(mosaic, geometry, shrink, black, workers)
}

fn copy_bayer_inner<const SUBTRACT_BLACK: bool>(
    mosaic: &[u16],
    geometry: BayerGeometry,
    shrink: bool,
    black: [u16; 4],
    workers: usize,
) -> Result<Image, Error> {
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
        return Ok(image);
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
        return Ok(image);
    }
    let copy_rows = copy_height.div_ceil(1 << shift);
    let rows_per_worker = copy_rows.div_ceil(workers.clamp(1, copy_rows));
    let fill = |rows: &mut [[u16; 4]], output_start: usize| {
        for (offset, output_row) in rows.chunks_exact_mut(output_width).enumerate() {
            let start = (output_start + offset) << shift;
            let end = (start + (1 << shift)).min(copy_height);
            for row in start..end {
                let input = (row + top) * pitch + left;
                for (column, value) in mosaic[input..input + copy_width].iter().enumerate() {
                    let bit = (((row & 7) << 1) | (column & 1)) << 1;
                    let channel = ((geometry.filters >> bit) & 3) as usize;
                    output_row[column >> shift][channel] = if SUBTRACT_BLACK {
                        value.saturating_sub(black[channel])
                    } else {
                        *value
                    };
                }
            }
        }
    };
    let output = &mut image.pixels[..copy_rows * output_width];
    if rows_per_worker == copy_rows {
        fill(output, 0);
    } else {
        std::thread::scope(|scope| {
            for (index, rows) in output
                .chunks_mut(rows_per_worker * output_width)
                .enumerate()
            {
                scope.spawn(move || fill(rows, index * rows_per_worker));
            }
        });
    }
    Ok(image)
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
