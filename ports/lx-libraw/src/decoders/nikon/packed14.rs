// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/decoders/decoders_libraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use super::Sensor;
use crate::Error::{self, InvalidRawImage};

pub(super) fn stride(width: usize, channels: usize) -> usize {
    (width * channels * 7 / 4).next_multiple_of(16)
}

pub(super) fn decode(
    data: &[u8],
    width: usize,
    height: usize,
    channels: usize,
) -> Result<Sensor, Error> {
    let stride = stride(width, channels);
    let data = data.get(..stride * height).ok_or(InvalidRawImage)?;
    let groups = width / 4;
    if channels == 1 {
        let mut output = vec![0; width * height];
        for (row, pixels) in data
            .chunks_exact(stride)
            .zip(output.chunks_exact_mut(width))
        {
            for (packed, pixels) in row
                .as_chunks::<7>()
                .0
                .iter()
                .zip(pixels.as_chunks_mut::<4>().0)
            {
                pixels.copy_from_slice(&four_samples(packed));
            }
        }
        return Ok(Sensor::Mosaic(output));
    }

    let mut output = vec![[0; 4]; width * height];
    for (row, pixels) in data
        .chunks_exact(stride)
        .zip(output.chunks_exact_mut(width))
    {
        let samples = row.as_chunks::<7>().0[..groups * 3]
            .iter()
            .flat_map(four_samples);
        for (channel, sample) in pixels
            .iter_mut()
            .flat_map(|pixel| &mut pixel[..3])
            .zip(samples)
        {
            *channel = sample;
        }
    }
    Ok(Sensor::Color4(output))
}

fn four_samples(bytes: &[u8; 7]) -> [u16; 4] {
    let [a, b, c, d, e, f, g] = bytes.map(u16::from);
    [
        (b & 0x3f) << 8 | a,
        (d & 0xf) << 10 | c << 2 | b >> 6,
        (f & 3) << 12 | e << 4 | d >> 4,
        g << 6 | f >> 2,
    ]
}
