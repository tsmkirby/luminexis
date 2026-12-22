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
    let mut decoded: Vec<[Option<Vec<i32>>; 4]> =
        (0..tiles.len()).map(|_| Default::default()).collect();
    let mut active = [true; 4];
    let mut jobs = Vec::new();
    for (index, tile) in tiles.iter().enumerate() {
        for (plane, component) in tile.components.iter().enumerate() {
            if header.levels == 0 && component.subbands[0].data.is_empty() {
                active[plane] = false;
            }
            if active[plane] {
                jobs.push((index, tile, plane, component));
            }
        }
    }
    let count = workers.clamp(1, jobs.len().max(1));
    let decode = |(index, tile, plane, component)| {
        Ok((index, plane, decode_component(header, tile, component)?))
    };
    let chunks: Vec<_> = if count == 1 {
        vec![jobs
            .into_iter()
            .map(decode)
            .collect::<Result<Vec<_>, Error>>()?]
    } else {
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let handles: Vec<_> = (0..count)
                .map(|_| {
                    let jobs = &jobs;
                    let next = &next;
                    let decode = &decode;
                    scope.spawn(move || {
                        let mut local = Vec::new();
                        loop {
                            let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(job) = jobs.get(index).copied() else {
                                break;
                            };
                            local.push(decode(job)?);
                        }
                        Ok(local)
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
    for (index, plane, values) in chunks.into_iter().flatten() {
        decoded[index][plane] = Some(values);
    }
    let row_count = height / scale;
    let rows_per_thread = row_count.div_ceil(workers.clamp(1, row_count));
    let finish = |rows: &mut [u16], start_row| match header.encoding {
        3 => {
            scatter::<3>(rows, start_row, header, &decoded);
            convert_type3(rows, width, header);
        }
        1 => scatter::<1>(rows, start_row, header, &decoded),
        _ => scatter::<0>(rows, start_row, header, &decoded),
    };
    if rows_per_thread == row_count {
        finish(&mut pixels, 0);
    } else {
        std::thread::scope(|scope| {
            for (chunk, rows) in pixels
                .chunks_mut(rows_per_thread * scale * width)
                .enumerate()
            {
                let finish = &finish;
                scope.spawn(move || finish(rows, chunk * rows_per_thread));
            }
        });
    }
    Ok(Mosaic {
        width,
        height,
        maximum,
        pixels,
    })
}

fn scatter<const ENCODING: u8>(
    rows: &mut [u16],
    start_row: usize,
    header: Compression,
    tiles: &[[Option<Vec<i32>>; 4]],
) {
    let width = header.width as usize;
    let scale = if header.planes == 4 { 2 } else { 1 };
    let tile_width = header.tile_width as usize / scale;
    let tile_height = header.tile_height as usize / scale;
    let columns = (width / scale).div_ceil(tile_width);
    let layout = usize::from(header.cfa_layout);
    let middle = 1i32 << (header.bits - 1);
    let convert = |value: i32| match ENCODING {
        3 => value as u16,
        1 => value.clamp(-middle, middle - 1) as u16,
        _ => value.wrapping_add(middle).clamp(0, 2 * middle - 1) as u16,
    };
    for (row, output) in rows.chunks_exact_mut(scale * width).enumerate() {
        let row = start_row + row;
        let first = (row / tile_height) * columns;
        let row_in_tile = row % tile_height;
        let (top, bottom) = output.split_at_mut(width);
        for column in 0..columns {
            let x = column * tile_width;
            let samples = tile_width.min(width / scale - x);
            let input = |position: usize| {
                tiles[first + column][position ^ layout]
                    .as_deref()
                    .map(|values| &values[row_in_tile * samples..][..samples])
            };
            if scale == 1 {
                if let Some(values) = &tiles[first + column][0] {
                    for (pixel, &value) in top[x..][..samples]
                        .iter_mut()
                        .zip(&values[row_in_tile * samples..][..samples])
                    {
                        *pixel = convert(value);
                    }
                }
                continue;
            }
            for (output, left, right) in [
                (&mut *top, input(0), input(1)),
                (&mut *bottom, input(2), input(3)),
            ] {
                let output = output[2 * x..][..2 * samples].as_chunks_mut::<2>().0;
                if let (Some(left), Some(right)) = (left, right) {
                    for (pair, (&left, &right)) in output.iter_mut().zip(left.iter().zip(right)) {
                        *pair = [convert(left), convert(right)];
                    }
                } else {
                    for (position, plane) in [left, right].into_iter().enumerate() {
                        if let Some(plane) = plane {
                            for (pair, &value) in output.iter_mut().zip(plane) {
                                pair[position] = convert(value);
                            }
                        }
                    }
                }
            }
        }
    }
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
