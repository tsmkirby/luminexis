//! Full-sensor Bayer CA checkpoint, shared across Fit and detail windows.
use super::{RawPrefix, RawSource, hash};
use lx_history::History;
use lx_op_cacorrect::{Bayer, Scratch};
use lx_op_demosaic_rcd::Roi;
use lx_op_highlights::opposed::OpposedCache;
use std::sync::Arc;

pub(super) fn phase(source: &RawSource, filters: u32) -> Option<Bayer> {
    let image = &source.metadata;
    if !image.raw
        || !image.raw_prepare
        || image.monochrome
        || image.monochrome_sensor
        || image.mono_sraw
        || image.four_bayer
        || source.input.xtrans.is_some()
    {
        return None;
    }
    match filters {
        0x94949494 => Some(Bayer::Rggb),
        0x61616161 => Some(Bayer::Grbg),
        0x49494949 => Some(Bayer::Gbrg),
        0x16161616 => Some(Bayer::Bggr),
        _ => None,
    }
}

pub(super) fn sensor_key(history: &History, workers: usize) -> Result<u64, String> {
    // The decoded source owns this entry. Later masks and geometry cannot
    // affect the raw sensor, so do not include their forms or viewport.
    let mut key = hash::mix_u64(hash::start_hash(), workers as u64);
    for id in history.order().entries().iter().filter(|id| {
        matches!(
            id.operation.as_str(),
            "rawprepare" | "temperature" | "highlights" | "cacorrect"
        )
    }) {
        let state = history.render_effective(id).map_err(|e| e.to_string())?;
        key = hash::mix_u64(key, hash::piece_hash(history, id, &state));
    }
    Ok(key)
}

pub(super) fn apply(
    source: &RawSource,
    history: &History,
    input: &mut RawPrefix,
    phase: Bayer,
    roi: &Roi,
    workers: usize,
    opposed: &mut OpposedCache,
    mut observe: impl FnMut(&RawPrefix),
) -> Result<(), String> {
    let full = Roi::new(0, 0, input.width.into(), input.height.into());
    if roi.x < 0
        || roi.y < 0
        || roi.width <= 0
        || roi.height <= 0
        || roi.x + roi.width > full.width
        || roi.y + roi.height > full.height
    {
        return Err("invalid Bayer CA window".into());
    }
    let key = sensor_key(history, workers)?;
    let mut slot = source
        .corrected_mosaic
        .lock()
        .map_err(|_| "Bayer CA checkpoint unavailable")?;
    if let Some((_, pixels)) = slot.as_ref().filter(|(stored, _)| *stored == key) {
        input.pixels = Arc::clone(pixels);
    } else {
        *slot = None;
        if input.recover_mosaic_highlights(source, history, &full, workers, opposed)? {
            observe(input);
        }
        let max = input.processed_maximum[..3]
            .iter()
            .copied()
            .fold(1., f32::max);
        // One idle workspace across photos. Concurrent exports never wait on
        // another render, and closing a document cannot pin its own scratch.
        static IDLE: std::sync::Mutex<Option<Scratch>> = std::sync::Mutex::new(None);
        let mut scratch = IDLE.lock().unwrap().take().unwrap_or_default();
        let start = std::time::Instant::now();
        scratch.correct(
            Arc::make_mut(&mut input.pixels).as_mut_slice(),
            input.width as usize,
            phase,
            max,
        );
        if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
            eprintln!("cacorrect kernel {:?}", start.elapsed());
        }
        *IDLE.lock().unwrap() = Some(scratch);
        *slot = Some((key, Arc::clone(&input.pixels)));
    }
    drop(slot);
    if *roi != full {
        let width = roi.width as usize;
        let mut crop = vec![0.; roi.samples()];
        lx_par::par_bands_mut(&mut crop, width, 1, |first, band| {
            for (i, row) in band.chunks_exact_mut(width).enumerate() {
                let start = (roi.y as usize + first + i) * input.width as usize + roi.x as usize;
                row.copy_from_slice(&input.pixels[start..start + width]);
            }
        });
        input.width = roi.width as u32;
        input.height = roi.height as u32;
        input.pixels = Arc::new(crop);
    }
    Ok(())
}

/// Recursive filter warmup measured on odd, noisy windows. The first
/// manifold pass in refined mode uses radius squared.
pub(super) fn halo(radius: f32, refined: bool) -> Option<u32> {
    if !(1.0..=10.).contains(&radius) {
        return None;
    }
    let reach = if refined { radius * radius } else { radius };
    let warmup = if radius > 5. { 48. } else { 24. };
    Some((warmup * reach).ceil() as u32 + 16)
}

/// The enabled correction's parameters.
pub(super) fn residual(history: &History) -> Result<Option<Vec<u8>>, String> {
    let id = lx_history::Instance::base("cacorrectrgb");
    if !history.active_rows().iter().any(|r| r.enabled && r.instance.operation == id.operation) {
        return Ok(None);
    }
    let state = history.effective(&id).map_err(|e| e.to_string())?;
    if !state.enabled { return Ok(None); }
    super::require_unblended(&state, &id)?;
    if state.params.len() != 20 { return Err("invalid cacorrectrgb v1 parameters".into()); }
    Ok(Some(state.params.to_vec()))
}

/// Camera rows and columns that a window needs around itself, aligned to the
/// demosaic tiles. The device reads them directly from the sensor.
pub(super) fn padded(params: &[u8], [x, y, w, h]: [i32; 4], extent: [i32; 2], xtrans: bool)
    -> Result<[i32; 4], String> {
    let halo = halo(f32::from_bits(super::word(params, 4)), super::word(params, 16) != 0)
        .ok_or("this fringe radius needs the whole picture")? as i32;
    let (step, border) = if xtrans { (96, 64) } else { (92, 48) };
    let axis = |x: i32, n: i32, limit: i32| {
        let start = (x - halo - border).max(0) / step * step;
        let end = ((x + n + halo + border + step - 1) / step * step + 20).min(limit);
        (start, end - start)
    };
    let ((x, w), (y, h)) = (axis(x, w, extent[0]), axis(y, h, extent[1]));
    Ok([x, y, w, h])
}

#[derive(Default)]
pub(super) struct Fringes {
    input: std::sync::Weak<Vec<f32>>,
    key: [u32; 10],
    result: Option<(u32, Arc<Vec<f32>>)>,
    work: lx_op_cacorrect::rgb::Prepared,
}

impl Fringes {
    fn key(frame: &super::CameraRgb, bytes: &[u8], extent: Option<[u32; 2]>) -> [u32; 10] {
        let read = |i| super::word(bytes, i);
        let roi = frame.roi;
        let region = match extent {
            Some([w, h])
                if roi.scale == 1.
                    && roi.x >= 0
                    && roi.y >= 0
                    && roi.x + roi.width <= i64::from(w)
                    && roi.y + roi.height <= i64::from(h) =>
            {
                [roi.x as u32, roi.y as u32, w, h]
            }
            _ => [0, 0, roi.width as u32, roi.height as u32],
        };
        [
            read(0),
            read(4),
            read(12),
            read(16),
            roi.width as u32,
            roi.scale.to_bits(),
            region[0],
            region[1],
            region[2],
            region[3],
        ]
    }

    pub(super) fn cached(
        &mut self,
        frame: &super::CameraRgb,
        bytes: &[u8],
        extent: [u32; 2],
        inner: Option<[usize; 4]>,
    ) -> Result<Arc<Vec<f32>>, String> {
        let strength = super::word(bytes, 8);
        if self.input.ptr_eq(&Arc::downgrade(&frame.pixels))
            && self.key == Self::key(frame, bytes, Some(extent))
            && let Some((_, result)) = self.result.as_ref().filter(|(s, _)| *s == strength)
        {
            return Ok(result.clone());
        }
        let mut out = self
            .result
            .take()
            .and_then(|(_, p)| Arc::into_inner(p))
            .unwrap_or_default();
        out.resize(inner.map_or(frame.pixels.len(), |[_, _, w, h]| w * h * 4), 0.);
        self.process(frame, bytes, Some(extent), inner, &mut out, false)?;
        let out = Arc::new(out);
        self.result = Some((strength, out.clone()));
        Ok(out)
    }

    pub(super) fn process(
        &mut self,
        frame: &super::CameraRgb,
        bytes: &[u8],
        extent: Option<[u32; 2]>,
        inner: Option<[usize; 4]>,
        output: &mut [f32],
        export: bool,
    ) -> Result<(), String> {
        use lx_op_cacorrect::rgb::{Mode, Params};
        if bytes.len() != 20 {
            return Err("invalid cacorrectrgb v1 parameters".into());
        }
        let read = |i| super::word(bytes, i);
        let guide = read(0);
        let radius = f32::from_bits(read(4));
        let strength = f32::from_bits(read(8));
        let mode = match read(12) {
            0 => Mode::Standard,
            1 => Mode::Darken,
            2 => Mode::Brighten,
            _ => return Err("invalid RGB CA mode".into()),
        };
        if guide > 2 || !(1.0..=500.).contains(&radius) || !(0.0..=4.).contains(&strength) {
            return Err("invalid RGB CA settings".into());
        }
        let roi = frame.roi;
        let key = Self::key(frame, bytes, extent);
        let region = [key[6], key[7], key[8], key[9]];
        let input = frame.pixels.as_chunks::<4>().0;
        let params = Params {
            guide: guide as usize,
            mode,
            radius,
            refine: read(16) != 0,
        };
        if export
            && roi.scale == 1.
            && roi.height > 1536
            && region == [0, 0, roi.width as u32, roi.height as u32]
            && let Some(halo) = halo(radius, params.refine)
        {
            self.result = None;
            self.input = Default::default();
            self.work.render_bands(
                input,
                output.as_chunks_mut::<4>().0,
                roi.width as usize,
                params,
                strength,
                halo as usize,
            );
            return Ok(());
        }
        let identity = Arc::downgrade(&frame.pixels);
        if !self.input.ptr_eq(&identity) || key != self.key {
            self.work.prepare_region(
                input,
                roi.width as usize,
                roi.scale,
                params,
                region.map(|v| v as usize),
            );
            self.key = key;
            self.input = identity;
        }
        self.result = None;
        let output = output.as_chunks_mut::<4>().0;
        if let Some(rect) = inner {
            self.work.render_rect(input, roi.width as usize, rect, output, strength);
        } else {
            self.work.render(input, output, strength);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw_prefix::{StockCache, render_stock_cached_shared};

    #[test]
    #[ignore = "LX_CA_PHOTO, LX_CA_REGION=x,y,w,h and LX_CA_SHOTS output directory"]
    fn ca_export_crops() {
        use lx_op_colorout as color;
        use lx_op_finalscale::Roi;
        let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
        let folder = std::path::PathBuf::from(std::env::var_os("LX_CA_SHOTS").unwrap());
        let [x, y, w, h]: [usize; 4] = std::env::var("LX_CA_REGION")
            .unwrap()
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let source = crate::raw_input::open(&path, lx_par::threads()).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        let piece = color::commit(color::ProfileType::Srgb, color::Intent::Perceptual).unwrap();
        for (name, module) in [
            ("baseline", None),
            ("raw", Some("cacorrect")),
            ("both", Some("cacorrectrgb")),
        ] {
            if let Some(op) = module {
                history.add_module(op).unwrap();
                history.set_enabled(op, true).unwrap();
            }
            let image = crate::raw_prefix::render_export_lab(&source, &history, |w, h| {
                Ok(Roi::new(0, 0, w as i32, h as i32, 1.))
            })
            .unwrap();
            eprintln!("{name} {}x{}", image.w, image.h);
            assert!(x + w <= image.w as usize && y + h <= image.h as usize);
            let mut crop = Vec::with_capacity(4 * w * h);
            for row in y..y + h {
                let start = 4 * (row * image.w as usize + x);
                crop.extend_from_slice(&image.data[start..start + 4 * w]);
            }
            color::process_in_place(&piece, &mut crop).unwrap();
            assert!(crop.iter().all(|v| v.is_finite()));
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for pixel in crop.chunks_exact(4) {
                ppm.extend(pixel[..3].iter().map(|v| (v * 255.).round() as u8));
            }
            std::fs::write(folder.join(format!("native-{name}.ppm")), ppm).unwrap();
        }
    }

    #[test]
    #[ignore = "requires LX_CA_PHOTO pointing to a Bayer RAW with fringes"]
    fn ca_drag_benchmark() {
        let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
        let source = crate::raw_input::open(&path, lx_par::threads()).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        let mut cache = StockCache::default();
        let fit = Some([1441, 961]);
        let mut render = |history: &History, name: &str| {
            let now = std::time::Instant::now();
            let frame = render_stock_cached_shared(&mut cache, &source, history, fit).unwrap();
            eprintln!("{name} {}x{} {:?}", frame.w, frame.h, now.elapsed());
            frame
        };
        let before = render(&history, "off");
        assert!(source.corrected_mosaic.lock().unwrap().is_none());
        history.add_module("cacorrect").unwrap();
        history.set_enabled("cacorrect", true).unwrap();
        let on = render(&history, "on");
        assert_ne!(on.data, before.data);
        let checkpoint = || {
            source
                .corrected_mosaic
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .1
                .clone()
        };
        let first = checkpoint();
        history.set_enabled("cacorrect", false).unwrap();
        let off = render(&history, "off again");
        assert!(
            off.data
                .iter()
                .zip(&before.data)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
        history.set_enabled("cacorrect", true).unwrap();
        let again = render(&history, "on again");
        assert!(
            on.data
                .iter()
                .zip(&again.data)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        );
        for ev in [0.25, 0.5, 0.75, 1.] {
            history.set_param("exposure", "exposure", ev).unwrap();
            let edited = render(&history, "exposure");
            assert_ne!(edited.data, on.data);
            assert!(Arc::ptr_eq(&first, &checkpoint()));
        }
        let window = cache
            .render_window(&source, &history, [256, 256, 769, 513])
            .unwrap();
        assert_eq!((window.w, window.h), (769, 513));
        assert!(Arc::ptr_eq(&first, &checkpoint()));
        history.add_module("cacorrectrgb").unwrap();
        history.set_enabled("cacorrectrgb", true).unwrap();
        for s in [0.5, 0.6, 0.7, 0.8] {
            history.set_param("cacorrectrgb", "strength", s).unwrap();
            let now = std::time::Instant::now();
            let frame = render_stock_cached_shared(&mut cache, &source, &history, fit).unwrap();
            eprintln!("strength {s} {:?}", now.elapsed());
            assert!(frame.data.iter().all(|v| v.is_finite()));
            assert!(Arc::ptr_eq(&first, &checkpoint()));
        }
        let prior = cache.fringes.result.as_ref().unwrap().1.clone();
        history.set_param("exposure", "exposure", 0.15).unwrap();
        let cached = render_stock_cached_shared(&mut cache, &source, &history, fit).unwrap();
        assert!(Arc::ptr_eq(
            &prior,
            &cache.fringes.result.as_ref().unwrap().1
        ));
        let ordered = super::super::render_stock(&source, &history, fit).unwrap();
        compare(&cached, &ordered);
    }

    fn compare(a: &lx_core::ImageF32, b: &lx_core::ImageF32) {
        assert_eq!((a.w, a.h, a.data.len()), (b.w, b.h, b.data.len()));
        let mut worst = 0f32;
        for (x, y) in a.data.iter().zip(&b.data) {
            let delta = (x - y).abs();
            assert!(delta.is_finite());
            worst = worst.max(delta);
        }
        eprintln!("{}x{} max {worst:e}", a.w, a.h);
        if worst > 1e-5 {
            let i = a
                .data
                .iter()
                .zip(&b.data)
                .position(|(x, y)| (x - y).abs() == worst)
                .unwrap();
            eprintln!(
                "max at {},{} c{} {} vs {} first {:?} {:?}",
                i / 4 % a.w as usize,
                i / 4 / a.w as usize,
                i % 4,
                a.data[i],
                b.data[i],
                &a.data[..4],
                &b.data[..4]
            );
        }
        assert!(worst <= 1e-5);
    }

    #[test]
    #[ignore = "LX_CA_PHOTO and an offscreen GPU adapter"]
    fn ca_bayer_gpu_routes() {
        use super::super::gpu::{NativeGpuDisplay, NativeGpuSourceCache};
        use crate::gpu::{Core, GpuPipe};
        let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
        let mut pipe = GpuPipe::with_core(Core::headless().unwrap()).unwrap();
        let source = crate::raw_input::open(&path, lx_par::threads()).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        history.add_module("cacorrect").unwrap();
        let mut gpu = NativeGpuSourceCache::default();
        let mut cpu = StockCache::default();
        let mut first: Option<Arc<lx_core::ImageF32>> = None;
        for enabled in [true, false, true] {
            history.set_enabled("cacorrect", enabled).unwrap();
            let fit = Some([1441, 961]);
            let image = gpu
                .render_shared(&mut pipe, &source, &history, fit, None)
                .unwrap();
            compare(
                &image,
                &render_stock_cached_shared(&mut cpu, &source, &history, fit).unwrap(),
            );
            if enabled {
                if let Some(prev) = first.as_ref() {
                    assert!(
                        prev.data
                            .iter()
                            .zip(&image.data)
                            .all(|(x, y)| x.to_bits() == y.to_bits())
                    );
                }
                first = Some(image);
                let key = pipe.corrected_key().unwrap();
                let rect = [256, 256, 769, 513];
                let window = gpu
                    .render_window(
                        &mut pipe,
                        &source,
                        &history,
                        rect,
                        NativeGpuDisplay::default(),
                    )
                    .unwrap();
                compare(
                    &window,
                    &cpu.render_window(&source, &history, rect).unwrap(),
                );
                assert_eq!(pipe.corrected_key(), Some(key));
            } else {
                assert!(pipe.corrected_key().is_none());
            }
        }
    }

    /// Every GPU route against the CPU, and windows against the same place of
    /// the whole picture. Later steps reuse the prepared planes.
    #[test]
    #[ignore = "LX_CA_PHOTO and an offscreen GPU adapter"]
    fn ca_fringe_gpu_routes() {
        use super::super::gpu::{NativeGpuDisplay, NativeGpuSourceCache};
        use crate::gpu::{Core, GpuPipe};
        let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
        let mut pipe = GpuPipe::with_core(Core::headless().unwrap()).unwrap();
        let source = crate::raw_input::open(&path, lx_par::threads()).unwrap();
        let mut history = source.history(Default::default()).unwrap();
        history.add_module("cacorrectrgb").unwrap();
        history.set_enabled("cacorrectrgb", true).unwrap();
        let [l, t, r, b] = source.input.crop;
        let [w, h] = [source.input.width - l - r, source.input.height - t - b];
        let mut gpu = NativeGpuSourceCache::default();
        let mut cpu = StockCache::default();
        let set = |history: &mut History, name: &str, value: f64| {
            history.set_param("cacorrectrgb", name, value).unwrap();
        };
        let cases = [
            (1., 5., 0., 0.5), (1., 5., 0., 0.9), (0., 5., 1., 0.9), (2., 3., 2., 0.5), (1., 1., 0., 1.), (1., 10., 0., 0.5),
        ];
        for (guide, radius, mode, strength) in cases {
            for (name, value) in [("guide_channel", guide), ("radius", radius), ("mode", mode), ("strength", strength)] {
                set(&mut history, name, value);
            }
            for ev in [0.3, 0.6] {
                history.set_param("exposure", "exposure", ev).unwrap();
                for fit in [[1441, 961], [2880, 1619]] {
                    let image = gpu.render_shared(&mut pipe, &source, &history, Some(fit), None).unwrap();
                    eprint!("guide {guide} radius {radius} mode {mode} fit ");
                    compare_visible(&image, &render_stock_cached_shared(&mut cpu, &source, &history, Some(fit)).unwrap());
                }
            }
            let whole = super::super::render_stock(&source, &history, None).unwrap();
            let (x, y) = (w / 2 / 736 * 736, h / 2 / 736 * 736);
            for rect in [[x, y, 1492, 1124], [0, 0, 756, 756]] {
                let [x, y, rw, rh] = rect;
                let mut part = Vec::new();
                for row in y..y + rh {
                    let start = (row as usize * w as usize + x as usize) * 4;
                    part.extend_from_slice(&whole.data[start..start + rw as usize * 4]);
                }
                let part = lx_core::ImageF32::new(rw, rh, 4, part).unwrap();
                let host = cpu.render_window(&source, &history, rect).unwrap();
                eprint!("cpu window ");
                compare_inside(&host, &part);
                let device = gpu.render_window(&mut pipe, &source, &history, rect, NativeGpuDisplay::default()).unwrap();
                eprint!("gpu window ");
                compare_inside(&device, &part);
            }
            if strength == 0.9 {
                eprint!("whole ");
                compare_visible(&gpu.render_shared(&mut pipe, &source, &history, None, None).unwrap(), &whole);
            }
        }
    }

    /// The manifold split compares a pixel with its own blurred average. A
    /// flat area sits exactly on that edge, where the last bit decides, so
    /// single pixels may differ by more than rounding. The project's
    /// perceptual rule applies: below half a unit of CIEDE76.
    fn compare_visible(a: &lx_core::ImageF32, b: &lx_core::ImageF32) {
        assert_eq!((a.w, a.h, a.data.len()), (b.w, b.h, b.data.len()));
        let (mut worst, mut above, mut colour) = (0f32, 0usize, 0f32);
        let lab = |image: &lx_core::ImageF32| {
            let mut out = vec![0.; image.data.len()];
            lx_op_colorin::linear_rgb_to_lab(&lx_op_filmicrgb::color::LIN_REC2020.matrix_in, &image.data, &mut out);
            out
        };
        let (la, lb) = (lab(a), lab(b));
        for i in 0..a.data.len() / 4 {
            let far = (0..3).map(|c| (a.data[4 * i + c] - b.data[4 * i + c]).abs()).fold(0., f32::max);
            assert!(far.is_finite());
            worst = worst.max(far);
            above += usize::from(far > 1e-5);
            let d: f32 = (0..3).map(|c| (la[4 * i + c] - lb[4 * i + c]).powi(2)).sum();
            colour = colour.max(d.sqrt());
        }
        let visible = la.chunks_exact(4).zip(lb.chunks_exact(4))
            .filter(|(p, q)| (0..3).map(|c| (p[c] - q[c]).powi(2)).sum::<f32>() >= 0.25).count();
        let share = above as f64 / (a.data.len() / 4) as f64;
        eprintln!("{}x{} max {worst:e} above 1e-5 {:.4} % colour {colour:.4}, {visible} pixels from 0.5", a.w, a.h, share * 100.);
        if std::env::var_os("LX_CA_SURVEY").is_none() { assert!(share < 0.002 && visible as f64 <= 2e-5 * (a.data.len() / 4) as f64); }
    }

    /// The caller trims its demosaic border.
    fn compare_inside(a: &lx_core::ImageF32, b: &lx_core::ImageF32) {
        let trim = |image: &lx_core::ImageF32| {
            let (w, h) = (image.w as usize, image.h as usize);
            let data = (48..h - 48).flat_map(|y| &image.data[(y * w + 48) * 4..(y * w + w - 48) * 4]).copied().collect();
            lx_core::ImageF32::new(image.w - 96, image.h - 96, 4, data).unwrap()
        };
        compare_visible(&trim(a), &trim(b));
    }

    /// How far the CPU kernel itself moves if its input changes by one
    /// rounding step. The GPU cannot be asked to agree more closely.
    #[test]
    #[ignore = "LX_CA_PHOTO"]
    fn ca_fringe_conditioning() {
        use lx_op_cacorrect::rgb::{Mode, Params, Prepared};
        let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
        let source = crate::raw_input::open(&path, lx_par::threads()).unwrap();
        let history = source.history(Default::default()).unwrap();
        let mut camera = None;
        crate::raw_prefix::stock::render_stages(&source, &history, None, |name, pixels| {
            if name == "demosaic" { camera = Some(pixels.to_vec()); }
        }).unwrap();
        let [l, _, r, _] = source.input.crop;
        let w = (source.input.width - l - r) as usize;
        let camera = camera.unwrap();
        let moved: Vec<f32> = camera.iter().enumerate()
            .map(|(i, v)| if i % 7 < 3 { f32::from_bits(v.to_bits() + 1) } else { *v }).collect();
        for (guide, radius, mode, strength) in [(1, 5., Mode::Standard, 0.5), (0, 5., Mode::Darken, 0.9), (1, 1., Mode::Standard, 1.), (1, 10., Mode::Standard, 0.5)] {
            let run = |data: &[f32]| {
                let mut work = Prepared::default();
                let mut out = vec![0.; data.len()];
                let pixels = data.as_chunks::<4>().0;
                work.prepare(pixels, w, 1., Params { guide, radius, mode, refine: false });
                work.render(pixels, out.as_chunks_mut::<4>().0, strength);
                lx_core::ImageF32::new(w as u32, (data.len() / 4 / w) as u32, 4, out).unwrap()
            };
            eprint!("one rounding step, guide {guide} radius {radius} ");
            compare_visible(&run(&camera), &run(&moved));
        }
        // Dehaze picks its light from single pixels at a percentile, so one of
        // them on the other side of the split tints the whole picture a little.
        let mut fitted = None;
        let picture = crate::raw_prefix::stock::render_stages(&source, &history, Some([1280, 800]), |name, pixels| {
            if name == "demosaic" { fitted = Some(pixels.to_vec()); }
        }).unwrap();
        let (fitted, w) = (fitted.unwrap(), picture.w as usize);
        let h = picture.h as usize;
        assert_eq!(fitted.len(), w * h * 4);
        let light = |data: &[f32]| {
            let mut work = Prepared::default();
            let mut out = vec![0.; data.len()];
            let pixels = data.as_chunks::<4>().0;
            work.prepare(pixels, w, 1., Params { guide: 1, radius: 1., mode: Mode::Standard, refine: false });
            work.render(pixels, out.as_chunks_mut::<4>().0, 0.6);
            let (radius, _) = lx_op_hazeremoval::Params::default().radii(w as f32 / 8288., 1.);
            lx_op_hazeremoval::ambient_light_exact(&out, w, h, radius, false)
        };
        eprintln!("Dehaze light {:?}", light(&fitted));
        for pattern in 2..14 {
            let moved: Vec<f32> = fitted.iter().enumerate()
                .map(|(i, v)| if i % pattern == 0 { f32::from_bits(v.to_bits() + 1) } else { *v }).collect();
            eprintln!("Dehaze light, pattern {pattern}, {:?}", light(&moved));
        }
    }
}
