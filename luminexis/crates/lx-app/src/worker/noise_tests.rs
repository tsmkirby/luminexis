use super::*;
use lx_semantic::{ControlId, Noise, NoiseMode};

fn profiled(base: &SemanticState, luminance: u8, color: u8) -> SemanticState {
    let mut state = base.clone();
    state.set_noise(Noise {
        mode: NoiseMode::Profiled,
        luminance,
        color,
        ..Noise::default()
    });
    state
}

fn fixture() -> std::path::PathBuf {
    std::env::var_os("LX_NOISE_PHOTO")
        .map(Into::into)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus/rawspeed/sony/Sony_-_DSLR-A200_-_12bit_12bit_compressed_(3_2).ARW")
        })
}

#[test]
fn noise_restart_pixels() {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let fit = Some((961, 641));
    let off = doc.render_linear(&base, fit).unwrap();
    let on = profiled(&base, 50, 50);
    let normal = doc.render_linear(&on, fit).unwrap();
    assert_ne!(off.data, normal.data);
    let count = doc.cache_counts().1;
    for (y, uv) in [(0, 50), (100, 50), (50, 0), (50, 100), (50, 50)] {
        let state = profiled(&base, y, uv);
        let image = doc.render_linear(&state, fit).unwrap();
        assert_eq!(doc.cache_counts().1, count, "repeated demosaic");
        let rms = (image
            .data
            .iter()
            .zip(&normal.data)
            .map(|(a, b)| f64::from(a - b).powi(2))
            .sum::<f64>()
            / image.data.len() as f64)
            .sqrt();
        eprintln!("Y={y} UV={uv} RMS vs default={rms:e}");
        assert_eq!(rms == 0., (y, uv) == (50, 50));
    }
    let mut fresh = Document::open(&path).unwrap();
    let strongest = profiled(&base, 50, 100);
    assert_eq!(
        fresh.render_linear(&strongest, fit).unwrap().data,
        doc.render_linear(&strongest, fit).unwrap().data
    );
    let histogram = doc.tone_curve_histogram(&on, (961, 641)).unwrap();
    assert_eq!(histogram.bins, lx_grade::curve::histogram(&normal.data));
    let mut saved = SemanticState::decode_edit(&on.encode_edit(None).unwrap(), None).unwrap();
    let mut reopened = Document::open(&path).unwrap();
    assert_eq!(
        normal.data,
        reopened.render_linear(&saved, fit).unwrap().data
    );
    let mut geo = saved.geometry();
    geo.crop = [0.1, 0.1, 0.8, 0.9];
    geo.turn(true);
    saved.set_geometry(geo);
    assert_eq!(
        doc.render_linear(&saved, fit).unwrap().data,
        reopened.render_linear(&saved, fit).unwrap().data
    );
    assert_eq!(off.data, doc.render_linear(&base, fit).unwrap().data);
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "full-resolution offscreen crops, LX_NOISE_PHOTO and LX_PANEL_SHOTS"]
fn noise_crops() {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let folder =
        std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").expect("set LX_PANEL_SHOTS"));
    std::fs::create_dir_all(&folder).unwrap();
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    eprintln!("{}", doc.source.metadata.noise_description());
    let mut pair = image::RgbImage::new(768, 384);
    for (i, state) in [base.clone(), profiled(&base, 50, 50)].iter().enumerate() {
        let frame = doc.render_linear(state, None).unwrap();
        for y in 0..384 {
            for x in 0..384 {
                let index =
                    (((frame.h / 2 - 192 + y) * frame.w + frame.w / 2 - 192 + x) * 4) as usize;
                pair.put_pixel(
                    x + i as u32 * 384,
                    y,
                    image::Rgb([0, 1, 2].map(|c| {
                        let v = frame.data[index + c].clamp(0., 1.);
                        let s = if v <= 0.0031308 {
                            12.92 * v
                        } else {
                            1.055 * v.powf(1. / 2.4) - 0.055
                        };
                        (255. * s).round() as u8
                    })),
                );
            }
        }
    }
    pair.save(folder.join(format!(
        "{}-pair.png",
        path.file_stem().unwrap().to_string_lossy()
    )))
    .unwrap();
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "offscreen, run outside sandbox with LX_NOISE_PHOTO"]
fn noise_drag_benchmark() {
    // A CPU export otherwise opens a separate Vulkan pipe.
    if std::env::var_os("LX_NOISE_CPU_ONLY").is_none()
        && std::env::var_os("LX_NOISE_GPU_ONLY").is_none()
    {
        for flag in ["LX_NOISE_CPU_ONLY", "LX_NOISE_GPU_ONLY"] {
            assert!(crate::test_support::run_isolated_with(|cmd| {
                cmd.env(flag, "1")
                    .env("LX_NOISE_PROFILE", "1")
                    .env("LX_TEST_RENDER_ENGINE", "native-vulkan");
                if flag == "LX_NOISE_CPU_ONLY" {
                    cmd.env("LX_GPU", "off");
                }
            }));
        }
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan")
            .env("LX_NOISE_PROFILE", "1");
        if std::env::var_os("LX_NOISE_CPU_ONLY").is_some() {
            cmd.env("LX_GPU", "off");
        }
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    for shared in [false, true] {
        if shared && std::env::var_os("LX_NOISE_CPU_ONLY").is_some() {
            break;
        }
        if !shared && std::env::var_os("LX_NOISE_GPU_ONLY").is_some() {
            continue;
        }
        let mut doc = Document::open(&path).unwrap();
        let device = shared.then(|| crate::library_viewport::offscreen_core().unwrap());
        let mut gpu = device
            .as_ref()
            .map(|(_, core)| native_gpu::PreparedGpu::rebuild(core.clone()).unwrap());
        let mut hybrid = Hybrid::new();
        let lut = EncodeLut::new();
        let base = doc.baseline.clone();
        let on = profiled(&base, 50, 50);
        // Clarity has its own full-image pyramid. Measure it separately
        // so its high-water mark does not hide the plain Zoom allocation.
        for (zoom, clarity) in [(false, false), (true, false), (false, true), (true, true)] {
            for (label, mut state) in [("Off", base.clone()), ("Profiled", on.clone())] {
                if let Some(g) = gpu.as_mut() {
                    g.pipe.reset_memory_peak();
                }
                let steps: &[usize] = if clarity {
                    &[4, 5]
                } else if label == "Off" {
                    &[0, 1]
                } else {
                    &[0, 1, 2, 3]
                };
                for &step in steps {
                    match step {
                        1 => state.set(ControlId::Exposure, 0.25),
                        2 => state = profiled(&state, 65, 50),
                        3 => state = profiled(&state, 65, 70),
                        4 => state.set(ControlId::Clarity, 20.),
                        5 => state.set(ControlId::Clarity, 25.),
                        _ => {}
                    };
                    let t = Instant::now();
                    if zoom {
                        let view = DetailView {
                            scale: 1.,
                            stage: [2880., 1620.],
                            center: [0.5; 2],
                            loupe: None,
                            zooming: false, live: false,
                        };
                        let (_, _, texture) = doc
                            .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)
                            .unwrap();
                        assert_eq!(texture.is_some(), shared);
                    } else {
                        let req = RenderReq {
                            rev: 0,
                            full: false,
                        };
                        if shared {
                            let frame = doc
                                .canvas(&mut hybrid, gpu.as_mut(), &state, req, &lut, (2880, 1620))
                                .unwrap();
                            assert!(frame.texture.is_some());
                        } else {
                            doc.frame(&state, req, &lut, (2880, 1620)).unwrap();
                        }
                    }
                    if let Some((_, core)) = &device {
                        core.wait();
                    }
                    if let Some(g) = &gpu {
                        eprintln!(
                            "GPU peak pool {} bytes, camera runs {}",
                            g.pipe.memory().peak_pool_bytes,
                            g.pipe.native_camera_renders()
                        );
                    }
                    eprintln!(
                        "gpu={shared} zoom={zoom} {label} {} {:?} cache={:?}",
                        [
                            "first",
                            "Exposure",
                            "Luminance",
                            "Color",
                            "Clarity start",
                            "Clarity"
                        ][step],
                        t.elapsed(),
                        doc.cache_counts()
                    );
                }
            }
        }
        // A whole drag at 100 %. The steps above are first steps, which also allocate.
        let view = DetailView { scale: 1., stage: [2880., 1620.], center: [0.5; 2], loupe: None, zooming: false, live: false };
        for axis in ["Luminance", "Color", "Exposure"] {
            let mut ms: Vec<f64> = (0..12u8)
                .map(|i| {
                    let mut state = match axis {
                        "Luminance" => profiled(&on, 40 + i, 50),
                        "Color" => profiled(&on, 50, 30 + i),
                        _ => on.clone(),
                    };
                    if axis == "Exposure" {
                        state.set(ControlId::Exposure, f64::from(i) * 0.05);
                    }
                    let t = Instant::now();
                    doc.develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut).unwrap();
                    if let Some((_, core)) = &device {
                        core.wait();
                    }
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            ms.drain(..2);
            ms.sort_by(f64::total_cmp);
            eprintln!("gpu={shared} drag at 100% {axis} median {:.1} ms, worst {:.1}", ms[5], ms[9]);
        }
        doc.release_spare_frames();
        let mut times = [0.; 2];
        for (i, state) in [base, on].iter().enumerate() {
            let t = Instant::now();
            let (img, _) = doc
                .export_opened(
                    Some(state),
                    &Default::default(),
                    gpu.as_mut().map(|g| &mut g.pipe),
                )
                .unwrap();
            if let Some(g) = &gpu {
                eprintln!(
                    "GPU export pool peak {} bytes",
                    g.pipe.memory().peak_pool_bytes
                );
            }
            times[i] = t.elapsed().as_secs_f64() * 1000.;
            eprintln!(
                "{}x{} RGBA checkpoint {} bytes",
                img.w,
                img.h,
                u64::from(img.w) * u64::from(img.h) * 16
            );
        }
        eprintln!(
            "gpu={shared} export ms {times:?} added {}",
            times[1] - times[0]
        );
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn noise_local_and_global() {
    use lx_semantic::masks::{Component, Layer, Source};
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let global = profiled(&base, 15, 25);
    let mut both = global.clone();
    let mut layer = Layer::new(1);
    layer.adjustments.set_local_value("denoise.strength", 160.);
    layer.components.push(Component::new(Source::Circle {
        center: [0.5; 2],
        radius: 0.3,
        feather: 0.08,
    }));
    both.mask_layers.push(layer);
    let mut local = both.clone();
    local.set_noise(Noise::default());
    let fit = Some((961, 641));
    let a = doc.render_linear(&global, fit).unwrap();
    let b = doc.render_linear(&both, fit).unwrap();
    let c = doc.render_linear(&local, fit).unwrap();
    assert!(a.data != b.data);
    assert!(c.data != b.data);
    assert_eq!(b.data, doc.render_linear(&both, fit).unwrap().data);
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn noise_detail_matches_whole() {
    compare_noise_detail(false)
}

#[test]
#[ignore = "offline model, LX_MASK_MODELS"]
fn ai_noise_detail_matches_whole() {
    compare_noise_detail(true)
}

fn compare_noise_detail(ai: bool) {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let on = if ai {learned(&doc.baseline,1,None,100)} else {profiled(&doc.baseline, 50, 50)};
    doc.require_ai(&on, &Default::default()).unwrap();
    let whole = doc.render_linear(&on, None).unwrap();
    let settings = crate::export::Settings {
        profile: crate::export::OutputProfile::Rec2020,
        ..Default::default()
    };
    if ai { crate::ai_denoise::wait_for_cache(); crate::ai_denoise::forget_pair(); }
    let (export, _) = Document::export(&path, Some(&on), &settings).unwrap();
    assert_eq!((export.w, export.h), (whole.w, whole.h));
    let error = export
        .data
        .iter()
        .zip(&whole.data)
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    eprintln!("original-size export vs view {error:e}");
    assert!(error <= 1e-5);
    drop(export);
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    for loupe in [None, Some([0.4, 0.6])] {
        let view = DetailView {
            scale: 1.,
            stage: [641., 481.],
            center: [0.5; 2],
            loupe,
            zooming: false, live: false,
        };
        let (photo, region, _) = doc
            .develop_view(&mut hybrid, None, &on, view, &lut)
            .unwrap();
        let region = region.expect("published detail");
        let part = photo.linear();
        let x = (region.norm[0] * whole.w as f32).round() as u32;
        let y = (region.norm[1] * whole.h as f32).round() as u32;
        let mut max = 0f32;
        for row in 0..part.h {
            let start = (((y + row) * whole.w + x) * 4) as usize;
            let stride = part.w as usize * 4;
            for (a, b) in whole.data[start..start + stride]
                .iter()
                .zip(&part.data[row as usize * stride..])
            {
                max = max.max((a - b).abs());
            }
        }
        eprintln!("loupe={loupe:?} {}x{} max={max:e}", part.w, part.h);
        assert!(max <= 1e-5);
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "full-resolution offscreen crops, LX_NOISE_PHOTO and LX_PANEL_SHOTS"]
fn ai_noise_crops() {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let folder =
        std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").expect("set LX_PANEL_SHOTS"));
    std::fs::create_dir_all(&folder).unwrap();
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    eprintln!("{}", doc.source.metadata.noise_description());
    let mut pair = image::RgbImage::new(1152, 384);
    for (i, state) in [
        base.clone(),
        profiled(&base, 50, 50),
        learned(&base, 1, None, 100),
    ]
    .iter()
    .enumerate()
    {
        doc.require_ai(state, &Default::default()).unwrap();
        let frame = doc.render_linear(state, None).unwrap();
        for y in 0..384 {
            for x in 0..384 {
                let index =
                    (((frame.h / 2 - 192 + y) * frame.w + frame.w / 2 - 192 + x) * 4) as usize;
                pair.put_pixel(
                    x + i as u32 * 384,
                    y,
                    image::Rgb([0, 1, 2].map(|c| {
                        let v = frame.data[index + c].clamp(0., 1.);
                        let s = if v <= 0.0031308 {
                            12.92 * v
                        } else {
                            1.055 * v.powf(1. / 2.4) - 0.055
                        };
                        (255. * s).round() as u8
                    })),
                );
            }
        }
    }
    pair.save(folder.join(format!(
        "{}-ai.png",
        path.file_stem().unwrap().to_string_lossy()
    )))
    .unwrap();
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

fn learned(base: &SemanticState, tier: u8, ai_luma: Option<u16>, ai_color: u8) -> SemanticState {
    let mut s = base.clone();
    s.set_noise(Noise {
        mode: NoiseMode::Ai,
        tier,
        ai_luma,
        ai_color,
        ..Default::default()
    });
    s
}

#[test]
#[ignore = "offline model timings, LX_NOISE_PHOTO, LX_MASK_MODELS, optional LX_NOISE_GPU_ONLY"]
fn ai_noise_drag_benchmark() {
    let shared = std::env::var_os("LX_NOISE_GPU_ONLY").is_some();
    if crate::test_support::run_isolated_with(|cmd| {
        if !shared {
            cmd.env("LX_GPU", "off");
        }
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
    }) {
        return;
    }
    assert!(std::env::var_os("LX_MASK_MODELS").is_some());
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let device = shared.then(|| crate::library_viewport::offscreen_core().unwrap());
    let mut gpu = device
        .as_ref()
        .map(|(_, core)| native_gpu::PreparedGpu::rebuild(core.clone()).unwrap());
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let fit = (2880, 1620);
    for tier in [0, 2, 1] {
        let start = Instant::now();
        let state = learned(&base, tier, None, 100);
        doc.require_ai(&state, &Default::default()).unwrap();
        let rendering = Instant::now();
        doc.render_linear(&state, Some(fit)).unwrap();
        eprintln!("first Fit rendering {:?}", rendering.elapsed());
        eprintln!(
            "{} first Fit {:?}",
            crate::ai_denoise::tier(tier),
            start.elapsed()
        );
    }
    let on = learned(&base, 1, None, 100);
    let fresh = doc.render_linear(&on, Some(fit)).unwrap();
    drop(doc);
    crate::ai_denoise::wait_for_cache();
    crate::ai_denoise::forget_pair();
    let mut doc = Document::open(&path).unwrap();
    let start = Instant::now();
    doc.require_ai(&on, &Default::default()).unwrap();
    let cached = doc.render_linear(&on, Some(fit)).unwrap();
    eprintln!("disk to Fit {:?}", start.elapsed());
    assert!(fresh.data == cached.data);
    for zoom in [false, true] {
        for axis in ["Off Exposure", "AI Exposure", "Luminance", "Color"] {
            let mut times = Vec::new();
            for i in 0..9u8 {
                let mut state = match axis {
                    "Off Exposure" => base.clone(),
                    "Luminance" => learned(&base, 1, Some(4000 + 100 * u16::from(i)), 100),
                    "Color" => learned(&base, 1, None, 50 + i),
                    _ => on.clone(),
                };
                if axis.ends_with("Exposure") {
                    state.set(ControlId::Exposure, f64::from(i) * 0.05)
                }
                let start = Instant::now();
                if zoom {
                    let view = DetailView {
                        scale: 1.,
                        stage: [2880., 1620.],
                        center: [0.5; 2],
                        loupe: None,
                        zooming: false, live: false,
                    };
                    let (_, _, texture) = doc
                        .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)
                        .unwrap();
                    assert_eq!(texture.is_some(), shared);
                } else {
                    let req = RenderReq {
                        rev: 0,
                        full: false,
                    };
                    if shared {
                        assert!(
                            doc.canvas(&mut hybrid, gpu.as_mut(), &state, req, &lut, fit)
                                .unwrap()
                                .texture
                                .is_some()
                        );
                    } else {
                        doc.frame(&state, req, &lut, fit).unwrap();
                    }
                }
                if let Some((_, core)) = &device {
                    core.wait();
                }
                if i >= 2 {
                    times.push(start.elapsed())
                }
            }
            times.sort();
            eprintln!(
                "gpu={shared} zoom={zoom} {axis} median {:?}, range {:?}..{:?}, pool peak {:?}",
                times[3],
                times[0],
                times[6],
                gpu.as_ref().map(|g| g.pipe.memory().peak_pool_bytes)
            );
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

/// The window with the busiest edge between blown and unblown areas, Off beside each AI tier.
#[test]
#[ignore = "set LX_NOISE_PHOTO, LX_MASK_MODELS and LX_PANEL_SHOTS"]
fn ai_noise_blown_areas() {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    const N: usize = 384;
    let folder = std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").expect("set LX_PANEL_SHOTS"));
    let path = fixture();
    let mut doc = Document::open(&path).unwrap();
    let mut base = doc.baseline.clone();
    base.set(ControlId::Exposure, -1.5);
    let states = [base.clone(), learned(&base, 0, Some(10000), 100), learned(&base, 1, Some(10000), 100), learned(&base, 2, Some(10000), 100)];
    let raw = lx_pipe::raw_prefix::process(&doc.source, &doc.source.history(Default::default()).unwrap(), |_, _| {}).unwrap();
    let frames: Vec<_> = states.iter().map(|s| { doc.require_ai(s, &Default::default()).unwrap(); doc.render_linear(s, None).unwrap() }).collect();
    let (w, h) = (frames[0].w as usize, frames[0].h as usize);
    // Unturned photos only: the sensor and the picture then share coordinates.
    assert_eq!((w, h), (raw.width as usize, raw.height as usize));
    let white = raw.pixels.iter().fold(0f32, |a, &v| a.max(v));
    let low = raw.temperature.map_or(1., |t| t.coeffs[..3].iter().fold(f32::MAX, |a, &v| a.min(v)));
    let blown = |x: usize, y: usize| raw.pixels[y * w + x] >= 0.98 * low;
    let mut best = (0, 0, 0);
    for y in (0..h - N).step_by(N / 2) {
        for x in (0..w - N).step_by(N / 2) {
            let n = (0..N * N / 16).filter(|i| blown(x + i % (N / 4) * 4, y + i / (N / 4) * 4)).count();
            best = best.max((n * (N * N / 16 - n), x, y));
        }
    }
    let (_, x0, y0) = best;
    let mut sheet = image::RgbImage::new((N * frames.len()) as u32, N as u32);
    for (k, f) in frames.iter().enumerate() {
        let (mut shift, mut worst, mut count) = (0f64, 0f64, 0usize);
        for y in 0..N {
            for x in 0..N {
                let at = ((y0 + y) * w + x0 + x) * 4;
                let p = &f.data[at..at + 3];
                if blown(x0 + x, y0 + y) {
                    let q = &frames[0].data[at..at + 3];
                    let c = |v: &[f32]| { let s = f64::from(v[0] + v[1] + v[2]).max(1e-6); [f64::from(v[0]) / s, f64::from(v[1]) / s] };
                    let (a, b) = (c(p), c(q));
                    let d = (a[0] - b[0]).hypot(a[1] - b[1]);
                    shift += d; worst = worst.max(d); count += 1;
                }
                sheet.put_pixel((k * N + x) as u32, y as u32, image::Rgb([0, 1, 2].map(|c| (255. * p[c].clamp(0., 1.).powf(1. / 2.2)).round() as u8)));
            }
        }
        eprintln!("blown window {x0},{y0} white {white:.2} picture {k}: {count} blown, chromaticity shift mean {:.4} worst {worst:.4}", shift / count.max(1) as f64);
    }
    sheet.save(folder.join(format!("blown-{}.png", path.file_stem().unwrap().to_string_lossy()))).unwrap();
}

#[test]
#[ignore = "real offline denoiser, LX_MASK_MODELS"]
fn ai_noise_transfer_runs() {
    use crate::ai_denoise as ai;
    if crate::test_support::run_isolated_with(|cmd| { cmd.env("LX_GPU","off"); }) { return; }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let second = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus/rawspeed/fujifilm/Fujifilm_-_X100T_-_14bit_14bit_uncompressed_(3_2).RAF");
    let second_hash = lx_library::hash_file(&second).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let saved = learned(&doc.baseline, 0, None, 100);
    let mut pasted = doc.baseline.clone();
    let selection = lx_semantic::TransferSelection::from_group_mask(lx_semantic::transfer::Group::Noise.bit());
    pasted.transfer_from(&saved, selection, None);
    assert_eq!(pasted.noise(), saved.noise());
    let (tx,rx) = std::sync::mpsc::channel();
    doc.notify_ai = Some(tx);
    let dir = ai::folder();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("limit-gb"), "0").unwrap();
    for expected in 1..=2 {
        // Sync the Bayer edit to a different X-Trans photo.
        if expected == 2 {
            let mut other = Document::open(&second).unwrap();
            other.notify_ai = doc.notify_ai.take();
            doc = other;
            pasted = doc.baseline.clone();
            pasted.transfer_from(&saved, selection, None);
        }
        ai::release_previous(&Arc::downgrade(&doc.source));
        doc.apply_edit(&pasted).unwrap();
        assert!(doc.history.ai_camera.is_none());
        assert!(matches!(rx.try_recv(), Ok(Msg::AiMissing(_, 0))));
        assert_eq!(ai::network_runs(),expected-1);
        let pair = ai::prepare(&doc.source,0,None,&Default::default(),&|_|{}).unwrap();
        ai::publish(&doc.source,0,pair);
        doc.apply_edit(&pasted).unwrap();
        assert!(doc.history.ai_camera.is_some());
        assert_eq!(ai::network_runs(),expected);
    }
    assert_eq!(hash,lx_library::hash_file(&path).unwrap());
    assert_eq!(second_hash,lx_library::hash_file(&second).unwrap());
}

#[test]
#[ignore = "empty offline model store and LX_NOISE_PHOTO"]
fn ai_noise_missing_output() {
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env_remove("LX_MASK_MODELS").env("LX_GPU","off");
    }) { return; }
    lx_ai::store::choose_user_folder(Some(crate::data_dir().join("empty-models")));
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let state = learned(&doc.baseline,1,None,100);
    let settings = crate::export::Settings {
        size: crate::export::Size::Fit(451,321), ..Default::default()
    };
    let error = doc.export_opened(Some(&state),&settings,None).err().expect("missing model");
    assert!(error.to_string().contains("not installed"),"{error}");
    assert!(doc.export_opened(None,&settings,None).is_ok());
    assert_eq!(crate::ai_denoise::network_runs(),0);
    assert_eq!(hash,lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "offline model and offscreen Vulkan"]
fn ai_noise_route_matrix() {
    use crate::export::{OutputProfile,Settings,Size};
    use lx_semantic::masks::{Component,Layer,Source};
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env_remove("LX_GPU").env("LX_TEST_RENDER_ENGINE","native-vulkan");
    }) { return; }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = learned(&doc.baseline,0,Some(6800),73);
    doc.require_ai(&base,&Default::default()).unwrap();
    crate::ai_denoise::wait_for_cache();
    let mut turned = base.clone();
    let mut geometry = turned.geometry();
    geometry.crop = [0.11,0.13,0.85,0.91];
    geometry.turn(true);
    turned.set_geometry(geometry);
    let mut masked = base.clone();
    let mut layer = Layer::new(1);
    layer.components.push(Component::new(Source::Circle {
        center:[0.5;2],radius:0.25,feather:0.08,
    }));
    layer.adjustments.set_local_value("basic.contrast",35.);
    masked.mask_layers.push(layer);
    let mut presence = base.clone();
    presence.set(ControlId::Texture,30.);
    for (name,state) in [("plain",base),("rotated crop",turned),("masked",masked),("presence",presence)] {
        let fit = Some((957,639));
        let a = doc.render_linear(&state,fit).unwrap();
        let mut changed = state.clone();
        changed.set_noise(Noise {ai_color:21,..state.noise()});
        let b = doc.render_linear(&changed,fit).unwrap();
        assert!(a.data!=b.data,"{name} ignored amount");
        assert!(a.data==doc.render_linear(&state,fit).unwrap().data,"{name} stale Fit");
        let settings = Settings {profile:OutputProfile::Rec2020,size:Size::Percent(50.),..Default::default()};
        let actual = doc.export_opened(Some(&state),&settings,None).unwrap().0;
        let full = doc.render(&state,None,true).unwrap().linear();
        let expected = crate::export::finish_linear_rec2020(Arc::unwrap_or_clone(full),&settings,None,&Default::default()).unwrap().0;
        assert_eq!((actual.w,actual.h,actual.channels),(expected.w,expected.h,expected.channels));
        let mut max = 0f32;
        let mut codes = 0;
        for (&x,&y) in actual.data.iter().zip(&expected.data) {
            assert!(x.is_finite() && y.is_finite());
            max=max.max((x-y).abs());
            let code = |v:f32| (v.clamp(0.,1.)*65535.).round() as i32;
            codes=codes.max((code(x)-code(y)).abs());
        }
        eprintln!("{name} half {}x{} max={max:e} codes={codes}",actual.w,actual.h);
        assert!(max<=1e-5 || codes<=1,"{name}");
    }
    assert_eq!(hash,lx_library::hash_file(&path).unwrap());
}
