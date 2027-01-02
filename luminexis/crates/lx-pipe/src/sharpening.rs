//! Lightroom-style sharpening at the RGBA-layout Lab stage boundary.

use lx_op_sharpen::capture;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sharpening {
    pub amount: f32,
    pub radius: f32,
    pub detail: f32,
    pub masking: f32,
}

impl Default for Sharpening {
    fn default() -> Self {
        let [amount, radius, detail, masking] = lx_core::SHARPENING_DEFAULTS;
        Self { amount, radius, detail, masking }
    }
}

/// Working planes of one sharpening pass. Tiles lend them on, because a frame
/// has hundreds of tiles and fresh zeroed planes for each cost more memory
/// traffic and page faults than the picture itself.
#[derive(Default)]
pub(crate) struct Scratch {
    lab: Vec<f32>,
    pub(crate) usm: Vec<f32>,
    gradient: Vec<f32>,
    luma: Vec<f32>,
}

/// A plane of `len` values with unspecified contents. A fresh plane keeps the
/// zero pages of the allocator, so parallel writers are the first to touch it.
fn plane(buf: &mut Vec<f32>, len: usize) -> Vec<f32> {
    let mut buf = std::mem::take(buf);
    if buf.capacity() < len { return vec![0.0; len]; }
    buf.resize(len, 0.0);
    buf
}

/// Each preview is a neutral Lab image at the input resolution.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Output {
    #[default]
    Image,
    Amount,
    Radius,
    Detail,
    Masking,
}

impl Sharpening {
    /// CPU counterpart of the mapped linear Rec.2020 preview. Export uses
    /// scale 1 before resizing. The Lab stage can also accept a registered
    /// Scharr plane when the caller operates at the native Lab boundary.
    pub fn render_rec2020(
        self,
        image: &lx_core::ImageF32,
        scale: f32,
        output: Output,
    ) -> lx_core::ImageF32 {
        self.render_rec2020_into(image, scale, output, Vec::new())
    }

    /// [`Self::render_rec2020`] writing over a retired picture of the same size.
    /// The contents of `spare` do not matter. Any other size allocates afresh.
    pub fn render_rec2020_into(
        self,
        image: &lx_core::ImageF32,
        scale: f32,
        output: Output,
        spare: Vec<f32>,
    ) -> lx_core::ImageF32 {
        if self.amount == 0.0 && output == Output::Image {
            return image.clone();
        }
        let (w, h) = (image.w as usize, image.h as usize);
        let data = if w >= 512 && h >= 384 && scale <= 1.0 && output == Output::Image {
            self.render_tiles(&image.data, w, h, scale, spare)
        } else if w * h > 16_000_000 {
            self.render_bands(&image.data, w, h, scale, output)
        } else {
            self.render_rows(&image.data, w, h, scale, output)
        };
        lx_core::ImageF32 { w: image.w, h: image.h, channels: 4, data }
    }

    fn render_bands(self, src: &[f32], w: usize, h: usize, scale: f32, output: Output) -> Vec<f32> {
        // Preserve the 32-row early-stop phase and real top/bottom edges.
        // One block covers USM, Scharr + smoothing and capture dependencies.
        const ROWS: usize = 1024;
        let stride = w * 4;
        let mut out = vec![0.0; src.len()];
        for y in (0..h).step_by(ROWS) {
            let top = y.saturating_sub(capture::BLOCK);
            let end = (y + ROWS).min(h);
            let bottom = (end + capture::BLOCK).min(h);
            let band = self.render_rows(&src[top * stride..bottom * stride], w, bottom - top, scale, output);
            // First-touch and copy disjoint rows on the existing worker pool.
            lx_par::par_bands_mut(&mut out[y * stride..end * stride], stride, 4, |row, dst| {
                let start = (y - top + row) * stride;
                dst.copy_from_slice(&band[start..start + dst.len()]);
            });
        }
        out
    }

    fn render_tiles(self, src: &[f32], w: usize, h: usize, scale: f32, spare: Vec<f32>) -> Vec<f32> {
        // Keep capture phase (32) and the four-column USM epilogue aligned.
        // Even a one-pixel tail must have room for the whole USM diameter.
        let halo = if self.commit(scale).usm.radius * 2.5 * scale <= 4.0 { 8 } else { 16 };
        let mut out = if spare.len() == src.len() { spare } else { vec![0.0; src.len()] };
        let mut jobs = Vec::new();
        for (iy, band) in out.chunks_mut(128 * w * 4).enumerate() {
            let mut rows: Vec<_> = band.chunks_mut(w * 4).collect();
            for x in (0..w).step_by(256) {
                let n = 4 * (w - x).min(256);
                let dst: Vec<_> = rows.iter_mut().map(|row| {
                    let (left, rest) = std::mem::take(row).split_at_mut(n);
                    *row = rest;
                    left
                }).collect();
                jobs.push((x, iy * 128, dst));
            }
        }
        let lent = std::sync::Mutex::new(Vec::<Scratch>::new());
        lx_par::par_bands_mut(&mut jobs, 1, 1, |_, jobs| lx_par::within_tile(|| {
            let mut scratch = lent.lock().unwrap().pop().unwrap_or_default();
            for (x, y, rows) in jobs {
                let (x, y) = (*x, *y);
                let (left, top) = (x.saturating_sub(halo), y.saturating_sub(halo));
                let (tw, th) = ((x + 256 + halo).min(w) - left, (y + 128 + halo).min(h) - top);
                let core = [x - left, y - top, rows[0].len() / 4, rows.len()];
                let tile = self.render_strided(&src[4 * (top * w + left)..], w, tw, th,
                    scale, Output::Image, core, false, &mut scratch);
                for (dy, row) in rows.iter_mut().enumerate() {
                    let i = ((core[1] + dy) * tw + core[0]) * 4;
                    row.copy_from_slice(&tile[i..i + row.len()]);
                }
                scratch.usm = tile;
            }
            lent.lock().unwrap().push(scratch);
        }));
        out
    }

    fn render_rows(self, src: &[f32], w: usize, h: usize, scale: f32, output: Output) -> Vec<f32> {
        self.render_strided(src, w, w, h, scale, output, [0, 0, w, h], true, &mut Scratch::default())
    }

    pub(crate) fn render_strided(self, src: &[f32], stride: usize, w: usize, h: usize, scale: f32,
                      output: Output, core: [usize; 4], trace: bool, scratch: &mut Scratch) -> Vec<f32> {
        use lx_op_filmicrgb::color::LIN_REC2020;
        const WHITE: [f32; 3] = [0.9642, 1.0, 0.8249];
        const KAPPA: f32 = 24389.0 / 27.0;
        fn matrix(rows: &[[f32; 4]; 4], rgb: &[f32]) -> [f32; 3] {
            std::array::from_fn(|i| {
                let r = rows[i];
                (r[0] * rgb[0] + r[1] * rgb[1]) + r[2] * rgb[2]
            })
        }
        fn inverse(v: f32) -> f32 {
            if v > 6.0 / 29.0 { v * v * v } else { (116.0 * v - 16.0) / KAPPA }
        }
        let timing = trace.then(|| std::env::var_os("LX_FIT_TIMELINE")).flatten().map(|_| std::time::Instant::now());
        let mut lab = plane(&mut scratch.lab, w * h * 4);
        lx_par::par_bands_mut(&mut lab, w * 4, 4, |start, band| {
            for (dy, dst) in band.chunks_mut(w * 4).enumerate() {
                let i = 4 * (start + dy) * stride;
                let input = &src[i..i + w * 4];
                for (pixels, out) in input.chunks(32).zip(dst.chunks_mut(32)) {
                    let mut values = [1.0; 24];
                    for (p, xyz) in pixels.chunks_exact(4).zip(values.chunks_exact_mut(3)) {
                        let v = matrix(&LIN_REC2020.matrix_in, p);
                        for c in 0..3 { xyz[c] = v[c] / WHITE[c]; }
                    }
                    let low = |x: f32| x <= 216.0 / 24389.0;
                    #[cfg(all(windows, target_arch = "x86_64"))]
                    let roots = lx_op_colorin::lab_roots(values.map(|x| if low(x) { 1.0 } else { x }));
                    #[cfg(not(all(windows, target_arch = "x86_64")))]
                    let roots = values.map(|x| if low(x) { 1.0 } else { x.cbrt() });
                    for (j, q) in out.chunks_exact_mut(4).enumerate() {
                        let [x, y, z] = std::array::from_fn(|c| {
                            let k = 3 * j + c;
                            let v = values[k];
                            if low(v) { (KAPPA * v + 16.0) / 116.0 } else { roots[k] }
                        });
                        q.copy_from_slice(&[116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z), pixels[4 * j + 3]]);
                    }
                }
            }
        });
        let converted = timing.map(|t| t.elapsed());
        let mut data = self.render_core(&lab, w, h, scale, output, None, core, scratch);
        scratch.lab = lab;
        let sharpened = timing.map(|t| t.elapsed());
        // Neighbouring tiles own the halo. Only the core is copied out.
        let [x, y, cw, ch] = core;
        let stride = w * 4;
        lx_par::par_bands_mut(&mut data[y * stride..(y + ch) * stride], stride, 4, |_, band| {
            for p in band.chunks_exact_mut(stride)
                .flat_map(|row| row[x * 4..(x + cw) * 4].chunks_exact_mut(4))
            {
                let y = (p[0] + 16.0) / 116.0;
                let rgb = if output == Output::Image {
                    let xyz = [inverse(y + p[1] / 500.0) * WHITE[0], inverse(y),
                        inverse(y - p[2] / 200.0) * WHITE[2]];
                    matrix(&LIN_REC2020.matrix_out, &xyz)
                } else {
                    [inverse(y); 3]
                };
                p[..3].copy_from_slice(&rgb);
            }
        });
        if let (Some(t), Some(entry), Some(mid)) = (timing, converted, sharpened) {
            eprintln!("fit-sharpen {w}x{h} rgb-lab={entry:?} filter={:?} lab-rgb={:?}",
                mid - entry, t.elapsed() - mid);
        }
        data
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Committed {
    pub(crate) usm: lx_op_sharpen::Params,
    pub(crate) capture: capture::SharpenOptions,
    pub(crate) detail: f32,
    pub(crate) masking: f32,
}

impl Sharpening {
    pub(crate) fn commit(self, scale: f32) -> Committed {
        fn bounded(value: f32, min: f32, max: f32, default: f32) -> f32 {
            if value.is_finite() {
                value.clamp(min, max)
            } else {
                default
            }
        }
        let defaults = Self::default();
        let radius = bounded(self.radius, 0.5, 3.0, defaults.radius);
        Committed {
            usm: lx_op_sharpen::Params {
                radius,
                amount: bounded(self.amount, 0.0, 150.0, defaults.amount) / 100.0,
                threshold: lx_op_sharpen::Params::default().threshold,
            },
            capture: capture::SharpenOptions {
                // A narrow PSF isolates the finest available detail. With
                // three taps, two RL iterations fit inside the five-pixel halo.
                radius: capture::Radius::Fixed((0.55 * scale).clamp(0.4, 0.59)),
                iterations: 2,
                contrast: capture::Threshold::Fixed(0.0),
                ..Default::default()
            },
            detail: bounded(self.detail, 0.0, 100.0, defaults.detail) / 100.0,
            masking: bounded(self.masking, 0.0, 100.0, defaults.masking) / 100.0,
        }
    }

    /// Render the selected output. Supply an optional Scharr plane already
    /// registered to these pixels, or derive it from this frame's luminance.
    /// `scale` is processing pixels per full-resolution image pixel.
    pub fn render(
        self,
        lab: &[f32],
        width: usize,
        height: usize,
        scale: f32,
        output: Output,
        scharr: Option<&[f32]>,
    ) -> Vec<f32> {
        self.render_core(lab, width, height, scale, output, scharr, [0, 0, width, height], &mut Scratch::default())
    }

    fn render_core(self, lab: &[f32], width: usize, height: usize, scale: f32,
                   output: Output, scharr: Option<&[f32]>, core: [usize; 4], scratch: &mut Scratch) -> Vec<f32> {
        validate(lab, width, height, scale, scharr);
        let p = self.commit(scale);
        if output == Output::Image && p.usm.amount == 0.0 {
            return lab.to_vec();
        }
        let mask = if p.usm.amount != 0.0 || output == Output::Masking {
            p.mask(lab, width, height, scharr, scratch)
        } else {
            None
        };
        let usm = p.needs_usm(output).then(|| {
            // The USM kernel leaves interior alpha untouched. Composition
            // restores it from Lab, but the direct USM return needs it now.
            let direct = output == Output::Image && p.detail == 0.0 && p.masking == 0.0;
            let mut sharpened = plane(&mut scratch.usm, lab.len());
            if direct { sharpened.copy_from_slice(lab); }
            lx_op_sharpen::process(
                &lx_op_sharpen::commit(&p.usm),
                lab,
                width,
                height,
                scale,
                1.0,
                &mut sharpened,
            );
            sharpened
        });
        if output == Output::Image && p.detail == 0.0 && p.masking == 0.0 {
            return usm.expect("nonzero Amount requests unsharp mask");
        }
        let capture = p.needs_capture(output).then(|| {
            debug_assert!(p.capture.stop_early && p.capture.iterations == 2);
            p.capture.kernel(None).try_into().expect("three-tap capture kernel")
        });
        p.compose_core(
            lab,
            width,
            height,
            output,
            usm,
            capture,
            mask.as_deref(),
            core,
        )
    }
}

pub(crate) fn validate(lab: &[f32], w: usize, h: usize, scale: f32, scharr: Option<&[f32]>) {
    assert!(
        w > 0 && h > 0 && w.checked_mul(h).and_then(|n| n.checked_mul(4)) == Some(lab.len()),
        "expected a nonempty Lab frame"
    );
    assert!(
        scale.is_finite() && scale > 0.0,
        "expected a positive processing scale"
    );
    assert!(
        scharr.is_none_or(|g| g.len() == lab.len() / 4),
        "Scharr dimensions differ from Lab"
    );
}

fn linear_luminance(lstar: f32) -> f32 {
    let f = (lstar + 16.0) * (1.0 / 116.0);
    if lstar > 8.0 {
        (f * f) * f
    } else {
        (f - 16.0 / 116.0) * (1.0 / 7.787)
    }
}

fn capture_input(lstar: f32, pedestal: f32) -> f32 {
    let y = linear_luminance(lstar);
    let [r, g, b] = capture::LUMA;
    (r * y + g * y + b * y).max(0.0) + pedestal
}

impl Committed {
    pub(crate) fn needs_usm(self, output: Output) -> bool {
        self.usm.amount != 0.0 && output != Output::Masking
    }

    pub(crate) fn needs_capture(self, output: Output) -> bool {
        self.usm.amount != 0.0
            && self.detail != 0.0
            && matches!(output, Output::Image | Output::Amount | Output::Detail)
    }

    fn mask(
        self,
        lab: &[f32],
        w: usize,
        h: usize,
        scharr: Option<&[f32]>,
        scratch: &mut Scratch,
    ) -> Option<Vec<f32>> {
        if self.masking == 0.0 {
            return None;
        }
        let inverse = self.mask_inverse();
        let response = if let Some(gradient) = scharr {
            let mut response = vec![0.0; gradient.len()];
            lx_par::par_bands_mut(&mut response, 1, 4096, |i0, band| {
                for (i, dst) in band.iter_mut().enumerate() {
                    *dst = mask_response(gradient[i0 + i], inverse);
                }
            });
            response
        } else {
            scharr_response(lab, w, h, inverse, scratch)
        };
        let mut mask = lx_op_demosaic_xtrans::smooth_detail_mask(&response, w, h);
        scratch.gradient = response;
        let weight = (4.0 * self.masking).min(1.0);
        if weight < 1.0 {
            mask.iter_mut().for_each(|m| *m = 1.0 + weight * (*m - 1.0));
        }
        Some(mask)
    }

    pub(crate) fn mask_inverse(self) -> f32 {
        let threshold = 0.005 * (self.masking * self.masking);
        (16.0f64 / f64::from(threshold).max(1e-7)) as f32
    }

    #[cfg(test)]
    fn compose(
        self,
        lab: &[f32],
        width: usize,
        height: usize,
        output: Output,
        usm: Option<Vec<f32>>,
        capture: Option<[f32; 3]>,
        mask: Option<&[f32]>,
    ) -> Vec<f32> {
        self.compose_core(lab, width, height, output, usm, capture, mask, [0, 0, width, height])
    }

    fn compose_core(
        self,
        lab: &[f32],
        width: usize,
        height: usize,
        output: Output,
        usm: Option<Vec<f32>>,
        capture: Option<[f32; 3]>,
        mask: Option<&[f32]>,
        [left, top, cw, ch]: [usize; 4],
    ) -> Vec<f32> {
        let has_usm = usm.is_some();
        let mut result = usm.unwrap_or_else(|| vec![0.0; lab.len()]);
        let pedestal = self.capture.pedestal();
        let row = width * 4;
        let mut bands: Vec<_> = result[top * row..(top + ch) * row].chunks_mut(row * capture::BLOCK).collect();
        lx_par::par_bands_mut(&mut bands, 1, 1, |first, jobs| {
            for (offset, band) in jobs.iter_mut().enumerate() {
                let y0 = top + (first + offset) * capture::BLOCK;
                let rows = band.len() / row;
                for x0 in (left..left + cw).step_by(capture::BLOCK) {
                    let cols = capture::BLOCK.min(width - x0);
                    let skip = output == Output::Image && mask.is_some_and(|m| {
                        (0..rows).all(|dy| {
                            let at = (y0 + dy) * width + x0;
                            m[at..at + cols].iter().all(|&v| v == 0.0)
                        })
                    });
                    if skip {
                        for dy in 0..rows {
                            let at = dy * row + x0 * 4;
                            let src = y0 * row + at;
                            band[at..at + cols * 4].copy_from_slice(&lab[src..src + cols * 4]);
                        }
                        continue;
                    }
                    let mut write = |dx: usize, dy: usize, pair: Option<(f32, f32)>| {
                        let i = (y0 + dy) * width + x0 + dx;
                        let at = dy * row + (x0 + dx) * 4;
                        let pixel = &mut band[at..at + 4];
                        let original = lab[4 * i];
                        let unsharp = if has_usm { pixel[0] } else { original };
                        pixel[1..].copy_from_slice(&lab[4 * i + 1..4 * i + 4]);
                        let m = mask.map_or(1.0, |m| m[i]);
                        let sharpened = pair.map_or(unsharp, |(start, end)| {
                            let (x, y) = (x0 + dx, y0 + dy);
                            let at = |x, y| lab[4 * (y * width + x)];
                            let fine = ((original - at(x.saturating_sub(1), y))
                                + (original - at((x + 1).min(width - 1), y)))
                                + ((original - at(x, y.saturating_sub(1)))
                                    + (original - at(x, (y + 1).min(height - 1))));
                            let gain = 0.25 + (2.0 * (end / start - 1.0).abs()).min(0.75);
                            unsharp + (self.detail * self.usm.amount) * ((0.25 * fine) * gain)
                        });
                        let masked = if m == 1.0 || sharpened.to_bits() == original.to_bits() {
                            sharpened
                        } else if m == 0.0 {
                            original
                        } else {
                            original + m * (sharpened - original)
                        };
                        pixel[0] = match output {
                            Output::Image => masked,
                            Output::Amount => masked.clamp(0.0, 100.0),
                            Output::Radius => (4.0 * m * (unsharp - original).abs()).min(100.0),
                            Output::Detail => (4.0 * (masked - original).abs()).min(100.0),
                            Output::Masking => 100.0 * m,
                        };
                        if output != Output::Image {
                            pixel[1..3].fill(0.0);
                        }
                    };
                    if let Some(k) = capture {
                        capture::develop_block(width, height, x0, y0, k, pedestal,
                            |i| capture_input(lab[i * 4], pedestal),
                            |x, y, a, b| write(x, y, Some((a, b))));
                    } else {
                        for y in 0..rows {
                            for x in 0..cols { write(x, y, None); }
                        }
                    }
                }
            }
        });
        result
    }
}

#[inline]
fn mask_response(g: f32, inverse: f32) -> f32 {
    let exponent = 16.0 - inverse * g.clamp(0.0, 1.0);
    let bits = (0x3f800000 as f32 + exponent * ((0x402df854 - 0x3f800000) as f32)) as i32;
    1.0 / (1.0 + f32::from_bits(bits.max(0) as u32))
}

fn scharr_response(lab: &[f32], w: usize, h: usize, inverse: f32, scratch: &mut Scratch) -> Vec<f32> {
    let mut gradient = plane(&mut scratch.gradient, w * h);
    if w < 3 || h < 3 {
        gradient.fill(mask_response(0.0, inverse));
        return gradient;
    }
    let mut luma = plane(&mut scratch.luma, w * h);
    lx_par::par_bands_mut(&mut luma, 1, 4_096, |i0, band| {
        for (i, dst) in band.iter_mut().enumerate() {
            *dst = linear_luminance(lab[(i0 + i) * 4]).max(0.0).sqrt();
        }
    });
    lx_par::par_bands_mut(&mut gradient, w, 4, |y0, band| {
        for (local, row) in band.chunks_exact_mut(w).enumerate() {
            let y = y0 + local;
            for (x, value) in row.iter_mut().enumerate() {
                let i = y.clamp(1, h - 2) * w + x.clamp(1, w - 2);
                let (nw, ne, sw, se) = (
                    luma[i - w - 1],
                    luma[i - w + 1],
                    luma[i + w - 1],
                    luma[i + w + 1],
                );
                let gx = (47.0 / 255.0) * ((nw + sw) - (ne + se))
                    + (162.0 / 255.0) * (luma[i - 1] - luma[i + 1]);
                let gy = (47.0 / 255.0) * ((nw + ne) - (sw + se))
                    + (162.0 / 255.0) * (luma[i - w] - luma[i + w]);
                *value = mask_response(((gx * gx + gy * gy).sqrt() * (1.0 / 16.0)).min(1.0), inverse);
            }
        }
    });
    scratch.luma = luma;
    gradient
}

#[test]
fn compose_reuses_usm_luminance_but_restores_lab_and_alpha() {
    let controls = Sharpening::default().commit(1.0);
    let lab = [50.0, -3.0, 2.0, 0.75, 60.0, 5.0, 6.0, 0.25];
    let usm = vec![51.0, 0.0, 0.0, 0.0, 59.0, 0.0, 0.0, 0.0];
    let result = controls.compose(&lab, 2, 1, Output::Image, Some(usm), None, Some(&[1.0, 0.0]));
    assert_eq!(result, [51.0, -3.0, 2.0, 0.75, 60.0, 5.0, 6.0, 0.25]);
}

#[test]
fn sharpen_bands_preserve_partial_blocks_and_seams() {
    let (w, h) = (73, 2113);
    let src: Vec<_> = (0..w * h * 4).map(|i| ((i * 5917) % 997) as f32 / 997.0).collect();
    let edit = Sharpening { radius: 3.0, ..Default::default() };
    for mode in [Output::Image, Output::Masking, Output::Detail] {
        let full = edit.render_rows(&src, w, h, 1.0, mode);
        let bands = edit.render_bands(&src, w, h, 1.0, mode);
        assert_eq!(bands.len(), full.len());
        assert!(bands.iter().zip(full).all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}

#[test]
fn fused_tiles_match_whole_frame_at_partial_blocks() {
    let (w, h) = (515, 385);
    let src: Vec<_> = (0..w * h * 4)
        .map(|i| (((i % 997) * 5917) % 997) as f32 / 997.0)
        .collect();
    for (scale, radius) in [(0.35, 1.0), (1.0, 3.0)] {
        let edit = Sharpening { radius, ..Default::default() };
        let expected = edit.render_rows(&src, w, h, scale, Output::Image);
        let actual = edit.render_tiles(&src, w, h, scale, Vec::new());
        for (i, (a, b)) in actual.iter().zip(expected).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "sample {i} at {scale}");
        }
    }
}

/// Tiles of one worker share their planes. Leftovers of a larger tile, of the
/// early-stop blocks or of an unmasked pass must never reach the picture.
#[test]
fn reused_tile_planes_leave_no_trace() {
    let (w, h) = (777, 391);
    let src: Vec<_> = (0..w * h * 4)
        .map(|i| (((i % 1009) * 6151) % 1009) as f32 / 900.0)
        .collect();
    let default = Sharpening::default();
    for edit in [
        default,
        Sharpening { masking: 0.0, ..default },
        Sharpening { masking: 0.0, detail: 0.0, ..default },
        Sharpening { masking: 100.0, radius: 3.0, ..default },
    ] {
        let expected = edit.render_rows(&src, w, h, 0.7, Output::Image);
        let actual = edit.render_tiles(&src, w, h, 0.7, vec![f32::NAN; src.len()]);
        for (i, (a, b)) in actual.iter().zip(expected).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "sample {i} of {edit:?}");
        }
    }
}
