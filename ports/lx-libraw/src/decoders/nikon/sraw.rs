// SPDX-License-Identifier: LGPL-2.1-only OR CDDL-1.0
// Derived from src/utils/open.cpp and src/decoders/decoders_libraw.cpp.
// Copyright 2019-2025 LibRaw LLC (info@libraw.org).

use crate::Error::{self, InvalidRawImage, UnsupportedFormat};

pub(super) fn decode(
    data: &[u8],
    width: usize,
    height: usize,
    workers: usize,
) -> Result<Vec<[u16; 4]>, Error> {
    if !width.is_multiple_of(2) {
        return Err(UnsupportedFormat);
    }
    let curve: Vec<_> = (0..=3072)
        .map(|index| {
            let x = f64::from(index) / 3072.0;
            let beta1 = -5.79342238397656e-2;
            let beta2 = 3.28163551282665;
            let beta3 = -8.43136004842678;
            let beta4 = 1.03533181861023e1;
            let y = 1.0
                - (-beta1 * x - beta2 * x * x - beta3 * x * x * x - beta4 * x * x * x * x).exp();
            (y.max(0.0) * 16383.0) as u16
        })
        .collect();
    let data = data.get(..width * height * 3).ok_or(InvalidRawImage)?;
    let mut pixels = vec![[0; 4]; width * height];
    let workers = workers.clamp(1, height);
    if workers == 1 {
        decode_rows(data, &mut pixels, width, &curve);
    } else {
        let rows = height.div_ceil(workers);
        std::thread::scope(|scope| {
            for (input, output) in data
                .chunks(rows * width * 3)
                .zip(pixels.chunks_mut(rows * width))
            {
                let curve = &curve;
                scope.spawn(move || decode_rows(input, output, width, curve));
            }
        });
    }
    Ok(pixels)
}

fn decode_rows(data: &[u8], pixels: &mut [[u16; 4]], width: usize, curve: &[u16]) {
    for (row, output) in data
        .chunks_exact(width * 3)
        .zip(pixels.chunks_exact_mut(width))
    {
        let pairs = row.as_chunks::<6>().0;
        for (index, (pair, output)) in pairs.iter().zip(output.as_chunks_mut::<2>().0).enumerate() {
            let (y_even, y_odd) = pair12(&pair[..3]);
            let (cb, cr) = pair12(&pair[3..]);
            let (next_cb, next_cr) = pairs
                .get(index + 1)
                .map_or((cb, cr), |next| pair12(&next[3..]));
            output[0] = rgb(y_even, cb, cr, curve);
            output[1] = rgb(y_odd, (cb + next_cb) / 2, (cr + next_cr) / 2, curve);
        }
    }
}

#[inline]
fn pair12(bytes: &[u8]) -> (u16, u16) {
    let [a, b, c] = *bytes.first_chunk::<3>().unwrap();
    (
        u16::from(b & 15) << 8 | u16::from(a),
        u16::from(c) << 4 | u16::from(b >> 4),
    )
}

#[inline]
fn rgb(y: u16, cb: u16, cr: u16, curve: &[u16]) -> [u16; 4] {
    // The shipped GCC object uses reciprocal multiplication and sums
    // both green chroma terms before adding Y.
    let luminance = (f32::from(y) * (1.0f32 / 2549.0)).min(1.0);
    let lookup = |value: f32| curve[(value.clamp(0.0, 1.0) * 3072.0) as usize];
    if luminance > 0.803 {
        let value = lookup(luminance);
        return [value, value, value, 0];
    }
    let cb = (i32::from(cb) - 1280) as f32 * (1.0f32 / 1536.0);
    let cr = (i32::from(cr) - 1280) as f32 * (1.0f32 / 1536.0);
    let red = (cr - 0.5) * 1.402 + luminance;
    let green = ((0.5 - cr) * 0.71414 + (0.5 - cb) * 0.34414) + luminance;
    let blue = (cb - 0.5) * 1.772 + luminance;
    [lookup(red), lookup(green), lookup(blue), 0]
}
