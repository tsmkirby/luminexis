// GPL-3.0-or-later. From darktable demosaicing/passthrough.c.
use crate::{vng::LinearInterpolation, XTrans};

/// Copy the sampled value to all three color lanes, preserving its sign.
pub fn monochrome(out: &mut [f32], input: &[f32], width: usize, height: usize, _: &XTrans) {
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), input.len() * 4);
    lx_par::par_bands_mut(out, 4, 4096, |start, band| {
        for (pixel, &value) in band.chunks_exact_mut(4).zip(&input[start..]) {
            pixel.copy_from_slice(&[value, value, value, 0.0]);
        }
    });
}

/// Copy the sampled value to its CFA lane and zero the other lanes.
pub fn photosite_color(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
) {
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), input.len() * 4);
    lx_par::par_bands_mut(out, width * 4, 8, |start, band| {
        for (offset, row) in band.chunks_exact_mut(width * 4).enumerate() {
            let y = start + offset;
            let colors = pattern[y % 6].into_iter().cycle();
            let samples = &input[y * width..(y + 1) * width];
            for ((pixel, &value), channel) in row.chunks_exact_mut(4).zip(samples).zip(colors) {
                pixel.fill(0.0);
                pixel[channel as usize] = value;
            }
        }
    });
}

/// The 3×3 CFA box average used for darktable's passthrough mask display.
pub fn mask_preview_box3(
    out: &mut [f32],
    input: &[f32],
    width: usize,
    height: usize,
    pattern: &XTrans,
) {
    assert_eq!(input.len(), width * height);
    assert_eq!(out.len(), input.len() * 4);
    let interpolate = LinearInterpolation::<true>::new(pattern, width as i32, height as i32);
    lx_par::par_bands_mut(out, width * 4, 8, |start, band| {
        for (offset, row) in band.chunks_exact_mut(width * 4).enumerate() {
            let y = (start + offset) as i32;
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let [r, g, b] = interpolate.pixel(input, y, x as i32);
                pixel.copy_from_slice(&[r, g, b, 0.0]);
            }
        }
    });
}
