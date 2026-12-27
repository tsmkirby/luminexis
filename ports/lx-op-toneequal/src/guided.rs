//! Native guided and exposure-independent guided filters from the shipped GCC lowering.
//!
//! The scalar and packed reciprocal/root paths retain the oracle's 32 static
//! chunks. Packed lanes use the proven Intel lookup tables in `native.rs`.
//! Box mean uses the separately rounded scalar reciprocal from `box_filters.cc`.
//! Both fixed-downsample filters reject geometries that would produce empty buffers.

use crate::native::{FIXTURE_TEAM, oracle_chunks, packed_div, packed_sqrt};

/// `dt_iop_guided_filter_blending_t` (`FGF:42-46`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blending {
    Linear,
    Geomean,
}

/// `fast_clamp` (`FGF:85-91`): `fmaxf(fminf(value, top), bottom)`.
#[inline]
pub fn fast_clamp(value: f32, bottom: f32, top: f32) -> f32 {
    crate::crt::maxss(crate::crt::minss(value, top), bottom)
}

/// `quantize` (`FGF:233-265`). `sampling == 0` is a copy; `1` is the whole-EV fast track.
pub fn quantize(
    image: &[f32],
    out: &mut [f32],
    num_elem: usize,
    sampling: f32,
    clip_min: f32,
    clip_max: f32,
) {
    let _pass = crate::profile::Pass::new("quantize");
    if num_elem == 0 || image.len() < num_elem || out.len() < num_elem {
        return;
    }
    if sampling == 0.0 {
        // The zero-sampling branch copies the input.
        out[..num_elem].copy_from_slice(&image[..num_elem]);
        return;
    }
    let reciprocal = 1.0 / sampling;
    lx_par::par_bands_mut(&mut out[..num_elem], 1, 4096, |start, band| {
        for (i, dst) in band.iter_mut().enumerate() {
            let k = start + i;
            let log = crate::crt::log2(image[k]);
            let exponent = if sampling == 1.0 {
                log.floor()
            } else {
                (log * reciprocal).floor() * sampling
            };
            *dst = crate::crt::maxss(
                clip_min,
                crate::crt::minss(clip_max, crate::crt::exp2(exponent)),
            );
        }
    });
}
/// `dt_box_mean` (`BOX:603-630`): the box mean the variance analysis uses, from this crate rather
/// than a second compiled copy. See `boxfilter.rs` for why that is exact here.
pub fn box_mean(
    buf: &mut [f32],
    height: usize,
    width: usize,
    ch: usize,
    radius: usize,
    iterations: u32,
) {
    let _pass = crate::profile::Pass::new("box");
    crate::boxfilter::box_mean(buf, height, width, ch, radius, iterations);
}

/// `dt_gaussian_mean_blur` (`GAUSS:62-78`): the IIR blur `eigf.h` blurs its statistics with.
pub fn gaussian_mean_blur(buf: &mut [f32], width: i32, height: i32, ch: i32, sigma: f32) {
    if width <= 0 || height <= 0 || !(1..=4).contains(&ch) {
        return;
    }
    if buf.len() < (width as usize * height as usize * ch as usize) {
        return;
    }
    crate::gauss::blur(buf, width, height, ch, sigma, &[-1e9; 4], &[1e9; 4]);
}

/// `interpolate_bilinear` (`FGF:94-153`), `ch` lanes per pixel.
#[allow(clippy::too_many_arguments)]
pub fn interpolate_bilinear(
    input: &[f32],
    width_in: usize,
    height_in: usize,
    output: &mut [f32],
    width_out: usize,
    height_out: usize,
    ch: usize,
) {
    let _pass = crate::profile::Pass::new("resample");
    if width_in == 0 || height_in == 0 || width_out == 0 || height_out == 0 || ch == 0 {
        return;
    }
    if input.len() < width_in * height_in * ch || output.len() < width_out * height_out * ch {
        return;
    }
    match ch {
        1 => interpolate::<1>(
            input, width_in, height_in, output, width_out, height_out, ch,
        ),
        2 => interpolate::<2>(
            input, width_in, height_in, output, width_out, height_out, ch,
        ),
        4 => interpolate::<4>(
            input, width_in, height_in, output, width_out, height_out, ch,
        ),
        _ => interpolate::<0>(
            input, width_in, height_in, output, width_out, height_out, ch,
        ),
    }
}

fn interpolate<const CHANNELS: usize>(
    input: &[f32],
    width_in: usize,
    height_in: usize,
    output: &mut [f32],
    width_out: usize,
    height_out: usize,
    channels: usize,
) {
    let ch = if CHANNELS == 0 { channels } else { CHANNELS };
    // Shipped specialized resamplers, GIMPLE 12203–13550.
    let scale_x = width_in as f32 * (1.0 / width_out as f32);
    let scale_y = height_in as f32 * (1.0 / height_out as f32);
    let xs: Vec<_> = (0..width_out)
        .map(|j| {
            let x = j as f32 * scale_x;
            let xp = (x as usize).min(width_in - 1);
            let xn = (x as usize + 1).min(width_in - 1);
            (xp * ch, xn * ch, xn as f32 - x, (x + 1.0) - xn as f32)
        })
        .collect();
    lx_par::par_bands_mut(
        &mut output[..width_out * height_out * ch],
        width_out * ch,
        8,
        |start, band| {
            for (r, row) in band.chunks_mut(width_out * ch).enumerate() {
                let y = (start + r) as f32 * scale_y;
                let yp = (y as usize).min(height_in - 1);
                let yn = (y as usize + 1).min(height_in - 1);
                let dy_next = yn as f32 - y;
                let dy_prev = (y + 1.0) - yn as f32;
                let north = &input[yp * width_in * ch..(yp + 1) * width_in * ch];
                let south = &input[yn * width_in * ch..(yn + 1) * width_in * ch];
                for (pixel, &(xp, xn, dx_next, dx_prev)) in row.chunks_exact_mut(ch).zip(&xs) {
                    for c in 0..ch {
                        pixel[c] = dy_prev * (south[xp + c] * dx_next + south[xn + c] * dx_prev)
                            + dy_next * (north[xp + c] * dx_next + north[xn + c] * dx_prev);
                    }
                }
            }
        },
    );
}
/// `variance_analyse` (`FGF:155-202`): the patch statistics behind `a` and `b`.
pub fn variance_analyse(
    guide: &[f32],
    mask: &[f32],
    ab: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    feathering: f32,
) {
    variance_analyse_with_team(
        guide,
        mask,
        ab,
        width,
        height,
        radius,
        feathering,
        FIXTURE_TEAM,
    )
}

fn variance_analyse_with_team(
    guide: &[f32],
    mask: &[f32],
    ab: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    feathering: f32,
    team: usize,
) {
    let _pass = crate::profile::Pass::new("guided_stats_inclusive");
    if width == 0 || height == 0 || ab.len() < width * height * 2 {
        return;
    }
    let n = width * height;
    if guide.len() < n || mask.len() < n {
        return;
    }
    let mut input = vec![0.0; n * 4];
    lx_par::par_bands_mut(&mut input, 4, 4096, |start, band| {
        for (i, px) in band.chunks_exact_mut(4).enumerate() {
            let k = start + i;
            let g = guide[k];
            let m = mask[k];
            px.copy_from_slice(&[g, m, g * g, g * m]);
        }
    });
    box_mean(&mut input, height, width, 4, radius, 1);
    // GIMPLE 2908–3393, object 2abc–2ad7: packed Newton division,
    // scalar final lane uses divss. Intersect physical bands with the virtual
    // chunks so the packed/scalar decision never depends on the worker count.
    lx_par::par_bands_mut(&mut ab[..n * 2], 2, 4096, |start, band| {
        for range in oracle_chunks(n, team) {
            let packed = range.len() / 2 * 2;
            let lo = range.start.max(start);
            let hi = range.end.min(start + band.len() / 2);
            for k in lo..hi {
                let lane = k - range.start;
                let g = input[4 * k];
                let m = input[4 * k + 1];
                let d = crate::crt::maxss((input[4 * k + 2] + feathering) - g * g, 1e-15);
                let cov = input[4 * k + 3] - g * m;
                let a = if lane < packed {
                    packed_div(cov, d)
                } else {
                    cov / d
                };
                band[2 * (k - start)] = a;
                band[2 * (k - start) + 1] = m - a * g;
            }
        }
    });
}
/// `apply_linear_blending` (`FGF:206-216`).
pub fn apply_linear_blending(image: &mut [f32], ab: &[f32], num_elem: usize) {
    let _pass = crate::profile::Pass::new("linear_blend");
    if num_elem == 0 || image.len() < num_elem || ab.len() < num_elem * 2 {
        return;
    }
    lx_par::par_bands_mut(&mut image[..num_elem], 1, 4096, |start, band| {
        for (i, dst) in band.iter_mut().enumerate() {
            let k = start + i;
            *dst = crate::crt::maxss(*dst * ab[2 * k] + ab[2 * k + 1], crate::MIN_FLOAT);
        }
    });
}

/// `apply_linear_blending_w_geomean` (`FGF:220-232`).
pub fn apply_linear_blending_w_geomean(image: &mut [f32], ab: &[f32], num_elem: usize) {
    apply_linear_blending_w_geomean_with_team(image, ab, num_elem, FIXTURE_TEAM)
}

fn apply_linear_blending_w_geomean_with_team(
    image: &mut [f32],
    ab: &[f32],
    num_elem: usize,
    team: usize,
) {
    let _pass = crate::profile::Pass::new("geomean_blend");
    if num_elem == 0 || image.len() < num_elem || ab.len() < num_elem * 2 {
        return;
    }
    lx_par::par_bands_mut(&mut image[..num_elem], 1, 4096, |start, band| {
        for range in oracle_chunks(num_elem, team) {
            let packed = range.len() / 2 * 2;
            let lo = range.start.max(start);
            let hi = range.end.min(start + band.len());
            for k in lo..hi {
                let lane = k - range.start;
                let x = band[k - start]
                    * crate::crt::maxss(
                        band[k - start] * ab[2 * k] + ab[2 * k + 1],
                        crate::MIN_FLOAT,
                    );
                band[k - start] = if lane < packed {
                    packed_sqrt(x)
                } else {
                    x.sqrt()
                };
            }
        }
    });
}

/// `fast_surface_blur` (`FGF:267-343`), in place on a one-channel image.
///
/// Returns `false` when the fixed downsample of four would leave an empty temporary, which is the
/// case the source does not define.
#[allow(clippy::too_many_arguments)]
pub fn fast_surface_blur(
    image: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    feathering: f32,
    iterations: i32,
    filter: Blending,
    scale: f32,
    quantization: f32,
    quantize_min: f32,
    quantize_max: f32,
) -> bool {
    fast_surface_blur_with_team(
        image,
        width,
        height,
        radius,
        feathering,
        iterations,
        filter,
        scale,
        quantization,
        quantize_min,
        quantize_max,
        FIXTURE_TEAM,
    )
}

pub(crate) fn fast_surface_blur_with_team(
    image: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    feathering: f32,
    iterations: i32,
    filter: Blending,
    _scale: f32,
    quantization: f32,
    quantize_min: f32,
    quantize_max: f32,
    team: usize,
) -> bool {
    if width < 4 || height < 4 || image.len() < width * height || iterations < 1 {
        return false;
    }
    // Shipped process GIMPLE 22762–23261.
    let ds_width = (width as f32 * 0.25) as usize;
    let ds_height = (height as f32 * 0.25) as usize;
    let ds_radius = ((radius as f32 * 0.25) as usize).max(1);
    let n = ds_width * ds_height;
    let mut ds_image = vec![0.0; n];
    let mut ds_mask = vec![0.0; if quantization == 0.0 { 0 } else { n }];
    let mut ds_ab = vec![0.0; n * 2];
    let mut ab = vec![0.0; width * height * 2];
    interpolate_bilinear(image, width, height, &mut ds_image, ds_width, ds_height, 1);
    for i in 0..iterations {
        let guide = if quantization == 0.0 {
            &ds_image
        } else {
            quantize(
                &ds_image,
                &mut ds_mask,
                n,
                quantization,
                quantize_min,
                quantize_max,
            );
            &ds_mask
        };
        variance_analyse_with_team(
            guide, &ds_image, &mut ds_ab, ds_width, ds_height, ds_radius, feathering, team,
        );
        box_mean(&mut ds_ab, ds_height, ds_width, 2, ds_radius, 1);
        if i != iterations - 1 {
            apply_linear_blending(&mut ds_image, &ds_ab, n);
        }
    }
    interpolate_bilinear(&ds_ab, ds_width, ds_height, &mut ab, width, height, 2);
    match filter {
        Blending::Linear => apply_linear_blending(image, &ab, width * height),
        Blending::Geomean => {
            apply_linear_blending_w_geomean_with_team(image, &ab, width * height, team)
        }
    }
    true
}

/// `fast_eigf_surface_blur` (`EIGF:231-303`), in place on a one-channel image.
///
/// `sigma` here is the committed `radius` (`TE:909-929` passes `d->radius`, an `int`, into a
/// `float` parameter). The downsample factor is `clamp(sigma, 1, 4)` and the resized sigma is
/// `max(sigma / factor, 1)` (`EIGF:242-243`).
#[allow(clippy::too_many_arguments)]
pub fn fast_eigf_surface_blur(
    image: &mut [f32],
    width: usize,
    height: usize,
    sigma: f32,
    feathering: f32,
    iterations: i32,
    filter: Blending,
    scale: f32,
    quantization: f32,
    quantize_min: f32,
    quantize_max: f32,
) -> bool {
    fast_eigf_surface_blur_with_team(
        image,
        width,
        height,
        sigma,
        feathering,
        iterations,
        filter,
        scale,
        quantization,
        quantize_min,
        quantize_max,
        FIXTURE_TEAM,
    )
}

pub(crate) fn fast_eigf_surface_blur_with_team(
    image: &mut [f32],
    width: usize,
    height: usize,
    sigma: f32,
    feathering: f32,
    iterations: i32,
    filter: Blending,
    _scale: f32,
    quantization: f32,
    quantize_min: f32,
    quantize_max: f32,
    team: usize,
) -> bool {
    if width == 0 || height == 0 || image.len() < width * height || iterations < 1 {
        return false;
    }
    let scaling = crate::crt::maxss(crate::crt::minss(sigma, 4.0), 1.0);
    if (height as f32) < scaling || (width as f32) < scaling {
        return false;
    }
    let ds_sigma = crate::crt::maxss(sigma / scaling, 1.0);
    let ds_width = (width as f32 / scaling) as usize;
    let ds_height = (height as f32 / scaling) as usize;
    let n = width * height;
    let nd = ds_width * ds_height;
    let mut mask = vec![0.0; if quantization != 0.0 { n } else { 0 }];
    let mut ds_image = vec![0.0; nd];
    let mut ds_mask = vec![0.0; nd];
    let mut ds_av = vec![0.0; nd * 4];
    let mut av = vec![0.0; n * if quantization != 0.0 { 4 } else { 2 }];
    for i in 0..iterations {
        let blend = if i == iterations - 1 {
            filter
        } else {
            Blending::Linear
        };
        interpolate_bilinear(image, width, height, &mut ds_image, ds_width, ds_height, 1);
        if quantization != 0.0 {
            quantize(
                image,
                &mut mask,
                n,
                quantization,
                quantize_min,
                quantize_max,
            );
            interpolate_bilinear(&mask, width, height, &mut ds_mask, ds_width, ds_height, 1);
            eigf_variance(
                &ds_mask, &ds_image, &mut ds_av, ds_width, ds_height, ds_sigma,
            );
            interpolate_bilinear(&ds_av, ds_width, ds_height, &mut av, width, height, 4);
            eigf_blending(image, &mask, &av, n, blend, feathering, team);
        } else {
            eigf_variance_no_mask(&ds_image, &mut ds_av, ds_width, ds_height, ds_sigma);
            interpolate_bilinear(&ds_av, ds_width, ds_height, &mut av, width, height, 2);
            eigf_blending_no_mask(image, &av, n, blend, feathering, team);
        }
    }
    true
}

fn eigf_blending(
    image: &mut [f32],
    mask: &[f32],
    av: &[f32],
    n: usize,
    filter: Blending,
    feathering: f32,
    team: usize,
) {
    let _pass = crate::profile::Pass::new("eigf_blend");
    // Shipped eigf_blending._omp_fn.0, object 200–2b4 and 60d–697.
    lx_par::par_bands_mut(&mut image[..n], 1, 4096, |start, band| {
        for range in oracle_chunks(n, team) {
            let packed = range.len() / 2 * 2;
            let lo = range.start.max(start);
            let hi = range.end.min(start + band.len());
            for k in lo..hi {
                let lane = k - range.start;
                let g = av[k * 4];
                let m = av[k * 4 + 2];
                let ng = crate::crt::maxss(g * band[k - start], 1e-6);
                let nm = crate::crt::maxss(m * mask[k], 1e-6);
                let a = if lane < packed {
                    packed_div(
                        av[k * 4 + 3],
                        packed_sqrt(ng * nm) * (packed_div(av[k * 4 + 1], ng) + feathering),
                    )
                } else {
                    av[k * 4 + 3] / ((ng * nm).sqrt() * (av[k * 4 + 1] / ng + feathering))
                };
                let value = crate::crt::maxss((band[k - start] * a + m) - g * a, crate::MIN_FLOAT);
                band[k - start] = match filter {
                    Blending::Linear => value,
                    Blending::Geomean if lane < packed => packed_sqrt(band[k - start] * value),
                    Blending::Geomean => (band[k - start] * value).sqrt(),
                };
            }
        }
    });
}

fn eigf_blending_no_mask(
    image: &mut [f32],
    av: &[f32],
    n: usize,
    filter: Blending,
    feathering: f32,
    team: usize,
) {
    let _pass = crate::profile::Pass::new("eigf_blend");
    // Shipped eigf_blending_no_mask._omp_fn.0, object ec5–f3d.
    lx_par::par_bands_mut(&mut image[..n], 1, 4096, |start, band| {
        for range in oracle_chunks(n, team) {
            let packed = range.len() / 2 * 2;
            let lo = range.start.max(start);
            let hi = range.end.min(start + band.len());
            for k in lo..hi {
                let lane = k - range.start;
                let g = av[k * 2];
                let ng = crate::crt::maxss(g * band[k - start], 1e-6);
                let a = if lane < packed {
                    let v = packed_div(av[k * 2 + 1], ng);
                    packed_div(v, v + feathering)
                } else {
                    let v = av[k * 2 + 1] / ng;
                    v / (v + feathering)
                };
                let value =
                    crate::crt::maxss(g * (1.0 - a) + band[k - start] * a, crate::MIN_FLOAT);
                band[k - start] = match filter {
                    Blending::Linear => value,
                    Blending::Geomean if lane < packed => packed_sqrt(band[k - start] * value),
                    Blending::Geomean => (band[k - start] * value).sqrt(),
                };
            }
        }
    });
}

fn eigf_variance(
    guide: &[f32],
    mask: &[f32],
    out: &mut [f32],
    width: usize,
    height: usize,
    sigma: f32,
) {
    let _pass = crate::profile::Pass::new("eigf_stats_inclusive");
    let n = width * height;
    let (min, max) = fill_with_range::<4>(&mut out[..4 * n], |k| {
        let (g, m) = (guide[k], mask[k]);
        [g, g * g, m, g * m]
    });
    crate::gauss::blur(out, width as i32, height as i32, 4, sigma, &min, &max);
    lx_par::par_bands_mut(&mut out[..4 * n], 4, 4096, |_, band| {
        for px in band.chunks_exact_mut(4) {
            px[1] -= px[0] * px[0];
            px[3] -= px[0] * px[2];
        }
    });
}

fn eigf_variance_no_mask(guide: &[f32], out: &mut [f32], width: usize, height: usize, sigma: f32) {
    let _pass = crate::profile::Pass::new("eigf_stats_inclusive");
    let n = width * height;
    let (min, max) = fill_with_range::<2>(&mut out[..2 * n], |k| [guide[k], guide[k] * guide[k]]);
    crate::gauss::blur(out, width as i32, height as i32, 2, sigma, &min, &max);
    lx_par::par_bands_mut(&mut out[..2 * n], 2, 4096, |_, band| {
        for px in band.chunks_exact_mut(2) { px[1] -= px[0] * px[0]; }
    });
}

/// Fill the picture and return the range of each channel, starting from
/// `[0, 1e7]` like the source. `minss` and `maxss` forget everything before a
/// NaN, so a band that met one replaces the result of the bands before it.
fn fill_with_range<const C: usize>(out: &mut [f32], value: impl Fn(usize) -> [f32; C] + Sync) -> ([f32; 4], [f32; 4]) {
    let bands = std::sync::Mutex::new(Vec::new());
    lx_par::par_bands_mut(out, C, 4096, |start, band| {
        let (mut min, mut max, mut fresh) = ([1e7f32; C], [0.0f32; C], [false; C]);
        for (i, px) in band.chunks_exact_mut(C).enumerate() {
            let values = value(start + i);
            px.copy_from_slice(&values);
            for c in 0..C {
                min[c] = crate::crt::minss(min[c], values[c]);
                max[c] = crate::crt::maxss(max[c], values[c]);
                fresh[c] |= values[c].is_nan();
            }
        }
        bands.lock().unwrap().push((start, min, max, fresh));
    });
    let mut bands = bands.into_inner().unwrap();
    bands.sort_unstable_by_key(|band| band.0);
    let (mut min, mut max) = ([1e7; 4], [0.0; 4]);
    for (_, low, high, fresh) in bands {
        for c in 0..C {
            min[c] = if fresh[c] { low[c] } else { crate::crt::minss(min[c], low[c]) };
            max[c] = if fresh[c] { high[c] } else { crate::crt::maxss(max[c], high[c]) };
        }
    }
    (min, max)
}

#[cfg(test)]
mod range_tests {
    use super::fill_with_range;
    use crate::crt::{maxss, minss};

    #[test]
    fn banded_range_is_the_serial_one() {
        let n = 50_000;
        for bad in [None, Some(0), Some(n / 2), Some(n - 1)] {
            let source: Vec<f32> = (0..n).map(|i| if bad == Some(i) { f32::NAN }
                else { ((i * 7919) % 10_007) as f32 * 1e-3 - 1.0 }).collect();
            let (mut low, mut high) = (1e7, 0.0);
            for &v in &source { low = minss(low, v); high = maxss(high, v); }
            let mut out = vec![0.0; n * 2];
            let (min, max) = fill_with_range::<2>(&mut out, |k| [source[k], 1.0]);
            assert_eq!([min[0].to_bits(), max[0].to_bits(), min[1].to_bits()], [low.to_bits(), high.to_bits(), 1f32.to_bits()]);
            assert!(out.chunks_exact(2).zip(&source).all(|(px, v)| px[0].to_bits() == v.to_bits()));
        }
    }
}
