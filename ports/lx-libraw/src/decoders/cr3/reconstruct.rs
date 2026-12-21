// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/crx.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::{wavelet::decode_component, Compression, Media};
use crate::Error;
use Error::InvalidCrxMedia;

#[derive(Debug)]
pub struct Mosaic {
    pub width: usize,
    pub height: usize,
    pub maximum: u16,
    pub pixels: Vec<u16>,
}

pub(super) fn unpack(media: &Media<'_>, workers: usize) -> Result<Mosaic, Error> {
    let header = media.compression;
    if header.bits == 0
        || header.bits > 15
        || header.cfa_layout > 3
        || (header.encoding == 3 && !(1..=16).contains(&header.median_bits))
    {
        return Err(InvalidCrxMedia);
    }
    let tiles = media.tiles()?;
    let planes = usize::from(header.planes);
    let mut active = [true; 4];
    let mut jobs = Vec::new();
    for tile in &tiles {
        for (plane, component) in tile.components.iter().enumerate() {
            if header.levels == 0 && component.subbands[0].data.is_empty() {
                active[plane] = false;
            }
            if active[plane] {
                jobs.push((tile, plane, component));
            }
        }
    }
    let count = workers.clamp(1, jobs.len().max(1));
    let decode =
        |(tile, plane, component)| Ok((tile, plane, decode_component(header, tile, component)?));
    let chunks: Vec<_> = if count == 1 {
        vec![jobs
            .into_iter()
            .map(decode)
            .collect::<Result<Vec<_>, Error>>()?]
    } else {
        std::thread::scope(|scope| {
            let handles: Vec<_> = jobs
                .chunks(jobs.len().div_ceil(count))
                .map(|chunk| {
                    scope.spawn(|| {
                        chunk
                            .iter()
                            .copied()
                            .map(decode)
                            .collect::<Result<Vec<_>, Error>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().map_err(|_| InvalidCrxMedia)?)
                .collect::<Result<_, Error>>()
        })?
    };

    let width = header.width as usize;
    let height = header.height as usize;
    let maximum = (1 << header.bits) - 1;
    let scale = if planes == 4 { 2 } else { 1 };
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(width * height)
        .map_err(|_| InvalidCrxMedia)?;
    pixels.resize(width * height, 0);
    let layout = usize::from(header.cfa_layout);
    for (tile, plane, values) in chunks.into_iter().flatten() {
        let x = tile.column as usize * header.tile_width as usize;
        let y = tile.row as usize * header.tile_height as usize;
        let position = if planes == 4 { plane ^ layout } else { 0 };
        let row_offset = y + position / 2;
        let col_offset = x + position % 2;
        for (row, values) in values.chunks_exact(tile.width as usize).enumerate() {
            let start = (row_offset + row * scale) * width + col_offset;
            let output = &mut pixels[start..][..(values.len() - 1) * scale + 1];
            for (output, &value) in output.iter_mut().step_by(scale).zip(values) {
                *output = match header.encoding {
                    3 => value as u16,
                    1 => {
                        let middle = 1i32 << (header.bits - 1);
                        value.clamp(-middle, middle - 1) as u16
                    }
                    _ => {
                        let middle = 1i32 << (header.bits - 1);
                        value.wrapping_add(middle).clamp(0, i32::from(maximum)) as u16
                    }
                };
            }
        }
    }
    if header.encoding == 3 {
        let rows_per_thread = (height / 2).div_ceil(workers.clamp(1, height / 2));
        if rows_per_thread == height / 2 {
            convert_type3(&mut pixels, width, header);
        } else {
            std::thread::scope(|scope| {
                for rows in pixels.chunks_mut(rows_per_thread * 2 * width) {
                    scope.spawn(move || convert_type3(rows, width, header));
                }
            });
        }
    }
    Ok(Mosaic {
        width,
        height,
        maximum,
        pixels,
    })
}

fn convert_type3(pixels: &mut [u16], width: usize, header: Compression) {
    let median = (1 << (header.median_bits - 1)) << 10;
    let ceiling = (1 << header.median_bits) - 1;
    let layout = usize::from(header.cfa_layout);
    for rows in pixels.chunks_exact_mut(2 * width) {
        for x in (0..width).step_by(2) {
            let offsets = [x, x + 1, x + width, x + width + 1];
            let [p0, p1, p2, p3] =
                [0, 1, 2, 3].map(|plane| i32::from(rows[offsets[plane ^ layout]] as i16));
            let base = median + (p0 << 10);
            let green = base - 168 * p1 - 585 * p3;
            let even = ((green.abs() + 512) >> 9) & !1;
            let green = if green < 0 { -even } else { even };
            let values = [
                (base + 1510 * p3 + 512) >> 10,
                (p2 + green + 1) >> 1,
                (green - p2 + 1) >> 1,
                (base + 1927 * p1 + 512) >> 10,
            ];
            for (plane, value) in values.into_iter().enumerate() {
                rows[offsets[plane ^ layout]] = value.clamp(0, ceiling) as u16;
            }
        }
    }
}
