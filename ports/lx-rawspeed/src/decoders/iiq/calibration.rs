// SPDX-License-Identifier: LGPL-2.1-or-later
// Derived from RawSpeed IiqDecoder.cpp (flat-field algorithm based on dcraw
// by Dave Coffin).
// Copyright (C) 2009-2014 Klaus Post
// Copyright (C) 2014-2015 Pedro Côrte-Real
// Copyright (C) 2017-2019 Roman Lebedev
// Copyright (C) 2019 Robert Bridge

use super::{bound_records, decoder_error};
use crate::adt::Point;
use crate::common::RawImage;
use crate::io::ByteStream;
use crate::lookup::Spline;
use crate::metadata::CfaColor;
use crate::Result;

pub(super) fn apply(
    image: &mut RawImage,
    mut data: ByteStream<'_>,
    split_row: usize,
    split_col: usize,
    black: u32,
) -> Result<()> {
    data.skip(8)?;
    let offset = data.get::<u32>()?;
    let mut directory = data.tail_stream(offset)?;
    let count = directory.get::<u32>()?;
    directory.skip(4)?;
    let mut entries = bound_records(directory, count, 12)?;
    let (mut defects_seen, mut quadrants_seen) = (false, false);
    for _ in 0..count {
        let tag = entries.get::<u32>()?;
        let len = entries.get::<u32>()?;
        let offset = entries.get::<u32>()?;
        match tag {
            0x400 => {
                if defects_seen {
                    return Err(decoder_error(
                        "Second sensor defects entry seen. Unexpected.",
                    ));
                }
                defects(image, data.substream(offset, len)?)?;
                defects_seen = true;
            }
            0x40b => flat_field::<4>(image, data.substream(offset, len)?)?,
            0x410 => flat_field::<2>(image, data.substream(offset, len)?)?,
            0x431 => {
                if quadrants_seen {
                    return Err(decoder_error(
                        "Second quadrant multipliers entry seen. Unexpected.",
                    ));
                }
                quadrants(
                    image,
                    data.substream(offset, len)?,
                    split_row,
                    split_col,
                    black,
                )?;
                quadrants_seen = true;
            }
            _ => {}
        }
    }
    Ok(())
}

fn quadrants(
    image: &mut RawImage,
    mut data: ByteStream<'_>,
    split_row: usize,
    split_col: usize,
    black: u32,
) -> Result<()> {
    let mut coords = [0; 9];
    coords[8] = 65535;
    for x in &mut coords[1..8] {
        *x = data.get::<u32>()?;
    }
    if coords.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(decoder_error(
            "The X coordinates must all be strictly increasing",
        ));
    }
    let mut points = [[Point::default(); 9]; 4];
    for quadrant in &mut points {
        for (point, x) in quadrant[1..8].iter_mut().zip(&coords[1..8]) {
            let y = u64::from(data.get::<u32>()?) * u64::from(*x) / 10000;
            if y > 65535 {
                return Err(decoder_error(format!("The Y coordinate {y} is too large")));
            }
            *point = Point::new(*x as i32, y as i32);
        }
        quadrant[8] = Point::new(65535, 65535);
    }

    let width = image.dimensions.x as usize;
    let height = image.dimensions.y as usize;
    let mut curves = Vec::with_capacity(4);
    for points in &points {
        let curve = Spline::new(points)?.curve_u16();
        curves.push(
            (0..=u16::MAX)
                .map(|sample| {
                    let diff = u32::from(sample).min(black) as u16;
                    curve[usize::from(sample - diff)].wrapping_add(diff)
                })
                .collect::<Vec<_>>(),
        );
    }
    let stride = image.pitch() / size_of::<u16>();
    let pixels = image.u16_storage_mut()?;
    let remap = |start: usize, band: &mut [u16]| {
        for (y, row) in band.chunks_exact_mut(stride).enumerate() {
            let top = 2 * usize::from(start + y >= split_row);
            let (left, right) = row[..width].split_at_mut(split_col);
            for (segment, curve) in [(left, &curves[top]), (right, &curves[top + 1])] {
                for pixel in segment {
                    *pixel = curve[usize::from(*pixel)];
                }
            }
        }
    };
    let workers = crate::decoders::worker_count(height);
    if workers == 1 {
        remap(0, pixels);
    } else {
        let rows_per_worker = height.div_ceil(workers);
        std::thread::scope(|scope| {
            for (batch, band) in pixels.chunks_mut(rows_per_worker * stride).enumerate() {
                scope.spawn(move || remap(batch * rows_per_worker, band));
            }
        });
    }
    Ok(())
}

fn flat_field<const CHANNELS: usize>(image: &mut RawImage, mut data: ByteStream<'_>) -> Result<()> {
    let mut head = [0i32; 8];
    for item in &mut head {
        *item = i32::from(data.get::<u16>()?);
    }
    let [left, top, width, height, step_x, step_y, _, _] = head;
    if width == 0 || height == 0 || step_x == 0 || step_y == 0 {
        return Ok(());
    }
    let wide = (width as u32).div_ceil(step_x as u32) as usize;
    let high = (height as u32).div_ceil(step_y as u32) as usize;
    let mut grid = vec![[0.0f32; 4]; wide];
    let dimensions = image.dimensions;
    let cfa = image.cfa.clone();
    for y in 0..high {
        for node in &mut grid {
            for c in (0..CHANNELS).step_by(2) {
                let gain = f32::from(data.get::<u16>()?) / 32768.0;
                if y == 0 {
                    node[c] = gain;
                } else {
                    node[c + 1] = (gain - node[c]) / step_y as f32;
                }
            }
        }
        if y == 0 {
            continue;
        }
        let end_y = top + y as i32 * step_y;
        let max_y = end_y.min(dimensions.y).min(top + height - step_y);
        for row in end_y - step_y..max_y {
            let pixels = image.u16_row_mut(row as usize, false)?;
            for x in 1..wide {
                let mut gain = [0.0f32; 4];
                for c in (0..CHANNELS).step_by(2) {
                    gain[c] = grid[x - 1][c];
                    gain[c + 1] = (grid[x][c] - gain[c]) / step_x as f32;
                }
                let end_x = left + x as i32 * step_x;
                let max_x = end_x.min(dimensions.x).min(left + width - step_x);
                let start_x = end_x - step_x;
                if start_x >= max_x {
                    continue;
                }
                let segment = &mut pixels[start_x as usize..max_x as usize];
                for (i, pixel) in segment.iter_mut().enumerate() {
                    // The vendored chroma correction passes row as the CFA x coordinate.
                    let c = if CHANNELS == 4 {
                        cfa.color_at(row, start_x + i as i32)? as usize
                    } else {
                        0
                    };
                    if c & 1 == 0 {
                        let factor = gain
                            .get(c)
                            .ok_or_else(|| decoder_error("Invalid chroma CFA color"))?;
                        *pixel = (f32::from(*pixel) * factor) as u16;
                    }
                    for c in (0..CHANNELS).step_by(2) {
                        gain[c] += gain[c + 1];
                    }
                }
            }
            for node in &mut grid {
                for c in (0..CHANNELS).step_by(2) {
                    node[c] += node[c + 1];
                }
            }
        }
    }
    Ok(())
}

fn defects(image: &mut RawImage, mut data: ByteStream<'_>) -> Result<()> {
    while data.remaining() != 0 {
        let col = data.get::<u16>()?;
        let row = data.get::<u16>()?;
        let kind = data.get::<u16>()?;
        data.skip(2)?;
        if i32::from(col) >= image.dimensions.x {
            continue;
        }
        match kind {
            131 | 137 => bad_column(image, i32::from(col))?,
            129 => image
                .bad_pixel_positions
                .push((u32::from(row) << 16) | u32::from(col)),
            _ => {}
        }
    }
    Ok(())
}

fn bad_column(image: &mut RawImage, col: i32) -> Result<()> {
    if col < 2 || col + 2 >= image.dimensions.x {
        return Ok(());
    }
    for row in 2..image.dimensions.y - 2 {
        let x = col as usize;
        let y = row as usize;
        let value = if image.cfa.color_at(col, row)? == CfaColor::Green {
            let above = image.u16_row(y - 1, false)?;
            let below = image.u16_row(y + 1, false)?;
            let vals = [above[x - 1], below[x - 1], above[x + 1], below[x + 1]].map(i32::from);
            let sum: i32 = vals.iter().sum();
            let mut farthest = vals[0];
            for &value in &vals[1..] {
                if (4 * value - sum).abs() > (4 * farthest - sum).abs() {
                    farthest = value;
                }
            }
            ((sum - farthest + 1) / 3) as u16
        } else {
            let above = image.u16_row(y - 2, false)?;
            let below = image.u16_row(y + 2, false)?;
            let middle = image.u16_row(y, false)?;
            let diags = [above[x - 2], below[x - 2], above[x + 2], below[x + 2]]
                .into_iter()
                .map(f64::from)
                .sum::<f64>();
            let horiz = f64::from(middle[x - 2]) + f64::from(middle[x + 2]);
            (diags * 0.0732233 + horiz * 0.3535534).round() as u16
        };
        image.u16_row_mut(y, false)?[x] = value;
    }
    Ok(())
}
