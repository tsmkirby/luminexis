use super::*;
use lx_semantic::{ControlId, Noise, NoiseMode};

fn profiled(base: &SemanticState, luminance: u8, color: u8) -> SemanticState {
    let mut state = base.clone();
    state.set_noise(Noise {
        mode: NoiseMode::Profiled,
        luminance,
        color,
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
                            zooming: false,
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
        let view = DetailView { scale: 1., stage: [2880., 1620.], center: [0.5; 2], loupe: None, zooming: false };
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
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let on = profiled(&doc.baseline, 50, 50);
    let whole = doc.render_linear(&on, None).unwrap();
    let settings = crate::export::Settings {
        profile: crate::export::OutputProfile::Rec2020,
        ..Default::default()
    };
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
            zooming: false,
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
