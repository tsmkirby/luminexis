// SPDX-License-Identifier: GPL-3.0-or-later
//! Guided Laplacian, hlreconstruct/laplacian.c:43?685 and common/bspline.h.
use crate::segments::{random, splitmix};
use crate::{copy_image_roi, fc, Ctx, Data, Error, Roi};

type Pixel = [f32; 4];

fn trace(name: &str, pixels: &[Pixel]) {
    if let Ok(dir) = std::env::var("LX_LAP_TRACE") {
        let bytes: Vec<u8> = pixels
            .iter()
            .flatten()
            .flat_map(|x| x.to_le_bytes())
            .collect();
        std::fs::write(
            std::path::Path::new(&dir).join(format!("{name}.rust.f32")),
            bytes,
        )
        .unwrap();
    }
}

fn norm(p: Pixel) -> f32 {
    ((p[0] * p[0] + p[1] * p[1]) + p[2] * p[2]).sqrt()
}

fn interpolate(
    input: &[f32],
    w: usize,
    h: usize,
    filters: u32,
    clips: Pixel,
    wb: Pixel,
) -> (Vec<Pixel>, Vec<Pixel>) {
    let mut paired = vec![([0.0; 4],[0.0; 4]); w * h];
    lx_par::par_bands_mut(&mut paired,w.max(1),4,|y0,band| for (ly,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let y=y0+ly;
        for x in 0..w {
            let pos = y * w + x;
            let center = input[pos];
            let color = fc(filters, y as i64, x as i64);
            let mut p = [0.0; 4];
            let mut clipped = [0.0; 4];
            for c in 0..3 {
                let values = if x == 0 || y == 0 || x + 1 == w || y + 1 == h || color == c {
                    [center; 4]
                } else if c == 1 {
                    [
                        input[pos - w],
                        input[pos + w],
                        input[pos + 1],
                        input[pos - 1],
                    ]
                } else if fc(filters, y as i64 - 1, x as i64) == c {
                    [
                        input[pos - w],
                        input[pos + w],
                        input[pos - w],
                        input[pos + w],
                    ]
                } else if fc(filters, y as i64, x as i64 - 1) == c {
                    [
                        input[pos - 1],
                        input[pos + 1],
                        input[pos - 1],
                        input[pos + 1],
                    ]
                } else {
                    [
                        input[pos - w - 1],
                        input[pos - w + 1],
                        input[pos + w + 1],
                        input[pos + w - 1],
                    ]
                };
                p[c] = ((values[0] + values[1]) + (values[2] + values[3])) * 0.25;
                clipped[c] = f32::from(values.iter().any(|&v| {
                    v > clips[if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                        color
                    } else {
                        c
                    }]
                }));
            }
            p[3] = norm(p);
            clipped[3] = f32::from(clipped[..3].iter().any(|&v| v > 0.0));
            row[x] = (core::array::from_fn(|c| (p[c] / wb[c]).max(0.0)),clipped);
        }
    });
    let (rgb,mask): (Vec<Pixel>,Vec<Pixel>)=paired.into_iter().unzip();
    (rgb, mask)
}

fn resize(input: &[Pixel], w: usize, h: usize, ow: usize, oh: usize) -> Vec<Pixel> {
    let sx = w as f32 * (1.0 / ow as f32);
    let sy = h as f32 * (1.0 / oh as f32);
    let mut out = vec![[0.0; 4]; ow * oh];
    lx_par::par_bands_mut(&mut out,ow.max(1),4,|y0,band| for (ly,row) in band.chunks_exact_mut(ow.max(1)).enumerate() {
        let y=y0+ly;
        for x in 0..ow {
            let xx = x as f32 * sx;
            let yy = y as f32 * sy;
            let xp = (xx as usize).min(w - 1);
            let xn = (xx as usize + 1).min(w - 1);
            let yp = (yy as usize).min(h - 1);
            let yn = (yy as usize + 1).min(h - 1);
            let dx = xn as f32 - xx;
            let ex = (xx + 1.0) - xn as f32;
            let dy = yn as f32 - yy;
            let ey = (yy + 1.0) - yn as f32;
            row[x] = core::array::from_fn(|c| {
                ey * (input[yn * w + xp][c] * dx + input[yn * w + xn][c] * ex)
                    + dy * (input[yp * w + xp][c] * dx + input[yp * w + xn][c] * ex)
            });
        }
    });
    out
}

fn blur(input: &[Pixel], w: usize, h: usize, m: usize) -> Vec<Pixel> {
    let mut vertical = vec![[0.0; 4]; w * h];
    lx_par::par_bands_mut(&mut vertical,w.max(1),4,|y0,band| for (ly,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let y=y0+ly;
        for x in 0..w {
            let a = input[y.saturating_sub(2 * m) * w + x];
            let b = input[y.saturating_sub(m) * w + x];
            let c = input[y * w + x];
            let d = input[(y + m).min(h - 1) * w + x];
            let e = input[(y + 2 * m).min(h - 1) * w + x];
            row[x] = core::array::from_fn(|k| {
                (((b[k] * 0.25 + a[k] * 0.0625) + e[k] * 0.0625) + (d[k] * 0.25 + c[k] * 0.375))
                    .max(0.0)
            });
        }
    });
    let mut out = vertical.clone();
    lx_par::par_bands_mut(&mut out,w.max(1),4,|y0,band| for (ly,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let y=y0+ly;
        for x in 0..w {
            let a = vertical[y * w + x.saturating_sub(2 * m)];
            let b = vertical[y * w + x.saturating_sub(m)];
            let c = vertical[y * w + x];
            let d = vertical[y * w + (x + m).min(w - 1)];
            let e = vertical[y * w + (x + 2 * m).min(w - 1)];
            row[x] = core::array::from_fn(|k| {
                ((b[k] * 0.25 + a[k] * 0.0625) + (c[k] * 0.375 + (e[k] * 0.0625 + d[k] * 0.25)))
                    .max(0.0)
            });
        }
    });
    out
}

fn neighbours(hf: &[Pixel], w: usize, h: usize, x: usize, y: usize, m: usize) -> [Pixel; 9] {
    let ys = [y.saturating_sub(m), y, (y + m).min(h - 1)];
    let xs = [x.saturating_sub(m), x, (x + m).min(w - 1)];
    core::array::from_fn(|k| hf[ys[k / 3] * w + xs[k % 3]])
}

fn guide(mut pixel: Pixel, neighbors: [Pixel; 9], alpha: Pixel, radius: f32) -> Pixel {
    let mean: Pixel = core::array::from_fn(|c| {
        neighbors.iter().map(|v| v[c]).fold(0.0, |a, b| a + b) * (1.0 / 9.0)
    });
    let delta = neighbors.map(|p| core::array::from_fn::<_, 4, _>(|c| p[c] - mean[c]));
    let var: Pixel = core::array::from_fn(|c| {
        delta.iter().map(|p| p[c] * p[c]).fold(0.0, |a, b| a + b) * (1.0 / 9.0)
    });
    let mut guide = 3;
    let mut best = 0.0;
    for c in 0..3 {
        if var[c] > best {
            guide = c;
            best = var[c];
        }
    }
    let inv = 1.0 / var[guide];
    let scale = 1.0 / radius;
    for c in 0..4 {
        let cov = delta
            .iter()
            .map(|p| p[c] * (p[guide] * (1.0 / 9.0)))
            .fold(0.0, |a, b| a + b);
        let a = (cov * inv).max(0.0);
        let weight = scale * alpha[c];
        pixel[c] =
            weight * ((mean[c] + a * pixel[guide]) - a * mean[guide]) + (1.0 - weight) * pixel[c];
    }
    pixel
}

fn diffuse(mut pixel: Pixel, neighbors: [Pixel; 9], alpha: Pixel, solid: f32) -> Pixel {
    let kernel = [0.25, 0.5, 0.25, 0.5, -3.0, 0.5, 0.25, 0.5, 0.25];
    for c in 0..3 {
        let lap = neighbors
            .iter()
            .zip(kernel)
            .map(|(p, k)| p[c] * k)
            .fold(0.0, |a, b| a + b);
        pixel[c] += (alpha[c] * (1.0 / 3.182727439285017f32)) * (lap - solid * pixel[c]);
    }
    pixel
}

fn add_noise(pixel: &mut Pixel, x: usize, y: usize, level: f32, alpha: f32) {
    let mut state = [
        splitmix((x + 1) as u64),
        splitmix(((x + 1) * (y + 3)) as u64),
        splitmix(1337),
        splitmix(666),
    ];
    for _ in 0..4 {
        random(&mut state);
    }
    for c in 0..3 {
        let u1 = random(&mut state).max(f32::MIN_POSITIVE);
        let u2 = random(&mut state);
        let theta = std::f32::consts::TAU * u2;
        let noise = (-2.0 * u1.ln()).sqrt() * if c % 2 == 0 { theta.cos() } else { theta.sin() };
        let sigma = pixel[c] * level;
        let r = noise * sigma + 2.0 * (pixel[c] + 0.375).max(0.0).sqrt();
        let n = (r * r - sigma * sigma) * 0.25 - 0.375;
        let bright = pixel[c] + (n - pixel[c]).abs();
        pixel[c] = (alpha * bright + (1.0 - alpha) * pixel[c]).max(0.0);
    }
}

fn sigma_square(step: usize) -> f32 {
    let sigma = (1u64 << step) as f32 * 1.0553651328015339f32;
    sigma * sigma
}

fn equivalent_sigma(step: usize) -> f32 {
    let start = step.saturating_sub(3);
    let mut sum = if start == 0 {
        sigma_square(0)
    } else {
        let v = equivalent_sigma(start);
        v * v
    };
    for i in start + 1..=step {
        sum += sigma_square(i);
    }
    sum.sqrt()
}

pub(crate) fn radius_square(s: usize) -> f32 {
    if s == 0 {
        return sigma_square(0);
    }
    let step = 4 * s;
    let prior = step - 4;
    let base = if prior == 0 {
        sigma_square(0)
    } else {
        let v = equivalent_sigma(prior - 3);
        (sigma_square(prior) + v * v) + (sigma_square(prior - 1) + sigma_square(prior - 2))
    };
    ((sigma_square(step) + sigma_square(step - 2))
        + (sigma_square(step - 1) + sigma_square(step - 3)))
        + base
}

fn finish_wavelet_pixel(pixel: &mut Pixel, alpha: Pixel, x: usize, y: usize,
    chroma: bool, salt: bool, noise: f32) {
    if chroma {
        if alpha[3] > 0.0 {
            let n = norm(*pixel);
            if n > 1e-4 {
                for c in 0..3 { pixel[c] *= 1.0 / n; }
            }
        }
        for c in 0..3 { pixel[c] *= pixel[3]; }
    } else {
        if salt && alpha[3] > 0.0 { add_noise(pixel, x, y, noise, alpha[3]); }
        let n = norm(*pixel).max(1e-6);
        for c in 0..3 { pixel[c] *= 1.0 / n; }
        pixel[3] = n;
    }
}

pub(crate) fn finish_wavelet_rgb(out: &mut [Pixel], mask: &[Pixel], w: usize, noise: f32) {
    lx_par::par_bands_mut(out, w.max(1), 4, |y0, band| {
        for (ly, row) in band.chunks_exact_mut(w.max(1)).enumerate() {
            let y = y0 + ly;
            for (x, pixel) in row.iter_mut().enumerate() {
                finish_wavelet_pixel(pixel, mask[y*w+x], x, y, false, true, noise);
            }
        }
    });
}

fn wavelet<E>(
    input: &[Pixel],
    mask: &[Pixel],
    w: usize,
    h: usize,
    scales: usize,
    chroma: bool,
    noise: f32,
    salt: bool,
    solid: f32,
    gpu_wavelet: &mut impl FnMut(&[Pixel], &[Pixel], usize, usize, &[f32], bool, f32) -> Result<Option<Vec<Pixel>>, E>,
) -> Result<Vec<Pixel>, E> {
    let radii: Vec<_> = (0..scales).map(radius_square).collect();
    if let Some(mut out) = gpu_wavelet(input, mask, w, h, &radii, chroma, solid)? {
        lx_par::par_bands_mut(&mut out, w.max(1), 4, |y0, band| {
            for (ly, row) in band.chunks_exact_mut(w.max(1)).enumerate() {
                let y = y0+ly;
                for (x, pixel) in row.iter_mut().enumerate() {
                    finish_wavelet_pixel(pixel, mask[y*w+x], x, y, chroma, salt, noise);
                }
            }
        });
        return Ok(out);
    }
    let mut out = vec![[0.0; 4]; w * h];
    let mut lf = input.to_vec();
    for s in 0..scales {
        let mult = 1 << s;
        let radius = radii[s];
        let low = blur(&lf, w, h, mult);
        trace(&format!("lap_low_{}_{s}", usize::from(chroma)), &low);
        let hf: Vec<Pixel> = lf
            .iter()
            .zip(&low)
            .map(|(a, b)| core::array::from_fn(|c| a[c] - b[c]))
            .collect();
        lx_par::par_bands_mut(&mut out,w.max(1),4,|y0,band| for (ly,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let y=y0+ly;
            for x in 0..w {
                let p = y * w + x;
                let mut high = hf[p];
                let alpha = mask[p];
                if alpha[3] > 0.0 {
                    let n = neighbours(&hf, w, h, x, y, mult);
                    high = if chroma {
                        diffuse(high, n, alpha, solid)
                    } else {
                        guide(high, n, alpha, radius)
                    };
                }
                for c in 0..4 {
                    row[x][c] += high[c];
                }
                if s + 1 == scales {
                    for c in 0..4 {
                        row[x][c] = (row[x][c] + low[p][c]).max(0.0);
                    }
                    finish_wavelet_pixel(&mut row[x], alpha, x, y, chroma, salt, noise);
                }
            }
        });
        lf = low;
        trace(&format!("lap_wave_{}_{s}", usize::from(chroma)), &out);
    }
    Ok(out)
}

pub(super) fn process(
    d: &Data,
    ctx: &Ctx,
    roi: &Roi,
    input: &[f32],
    out_roi: &Roi,
    output: &mut [f32],
    clipper: f32,
) -> Result<(), Error> {
    process_with_wavelet(d, ctx, roi, input, out_roi, output, clipper,
        |_, _, _, _, _, _, _| Ok(None), |_, _, _, _, _, _, _, _| Ok(None))
}

pub(crate) fn process_with_wavelet<E: From<Error>>(
    d: &Data, ctx: &Ctx, roi: &Roi, input: &[f32], out_roi: &Roi,
    output: &mut [f32], clipper: f32,
    mut gpu_wavelet: impl FnMut(&[Pixel], &[Pixel], usize, usize, &[f32], bool, f32) -> Result<Option<Vec<Pixel>>, E>,
    mut gpu_iterations: impl FnMut(&[Pixel], &[Pixel], usize, usize, &[f32], i32, f32, f32) -> Result<Option<Vec<Pixel>>, E>,
) -> Result<(), E> {
    let (w, h) = (roi.width as usize, roi.height as usize);
    let clips = ctx.processed_maximum.map(|v| v * clipper);
    let wb = if ctx.temperature_coeffs[0] != 0.0 {
        [
            ctx.temperature_coeffs[0],
            ctx.temperature_coeffs[1],
            ctx.temperature_coeffs[2],
            1.0,
        ]
    } else {
        [1.0; 4]
    };
    let (rgb, mask) = interpolate(input, w, h, ctx.filters, clips, wb);
    trace("lap_rgb", &rgb);
    let mut smooth: Vec<f32> = mask.into_iter().flatten().collect();
    crate::boxfilter_multi::box_mean(&mut smooth, h, w, 4, 2, 1);
    let mask: Vec<Pixel> = smooth
        .chunks_exact(4)
        .map(|p| p.try_into().unwrap())
        .collect();
    trace("lap_mask", &mask);
    let (dw, dh) = (w / 4, h / 4);
    if dw == 0 || dh == 0 {
        return Ok(copy_image_roi(input, roi, output, out_roi)?);
    }
    let mut ds = resize(&rgb, w, h, dw, dh);
    let dm = resize(&mask, w, h, dw, dh);
    trace("lap_ds", &ds);
    trace("lap_dm", &dm);
    let scale = (4.0 / roi.scale).max(1.0);
    let scales = (((1u32 << d.params.scales.clamp(0, 30)) as f32 / scale)
        .log2()
        .ceil() as usize)
        .clamp(1, 12);
    let radii: Vec<_> = (0..scales).map(radius_square).collect();
    if let Some(result) = gpu_iterations(&ds, &dm, dw, dh, &radii, d.params.iterations,
        d.params.noise_level / scale, d.params.solid_color)? {
        ds = result;
    } else { for i in 0..d.params.iterations {
        let salt = i == d.params.iterations - 1;
        let rgb = wavelet(
            &ds,
            &dm,
            dw,
            dh,
            scales,
            false,
            d.params.noise_level / scale,
            salt,
            d.params.solid_color,
            &mut gpu_wavelet,
        )?;
        ds = wavelet(
            &rgb,
            &dm,
            dw,
            dh,
            scales,
            true,
            d.params.noise_level / scale,
            salt,
            d.params.solid_color,
            &mut gpu_wavelet,
        )?;
    } }
    let up = resize(&ds, dw, dh, w, h);
    trace("lap_up", &up);
    let mut out = vec![0.0; w * h];
    lx_par::par_bands_mut(&mut out,w.max(1),4,|y0,band| for (ly,row) in band.chunks_exact_mut(w.max(1)).enumerate() {
        let y=y0+ly;
        for x in 0..w {
            let p = y * w + x;
            let c = fc(ctx.filters, y as i64, x as i64);
            let a = mask[p][3].clamp(0.0, 1.0);
            row[x] = a * (up[p][c] * wb[c]).max(0.0) + (1.0 - a) * input[p];
        }
    });
    Ok(copy_image_roi(&out, roi, output, out_roi)?)
}
