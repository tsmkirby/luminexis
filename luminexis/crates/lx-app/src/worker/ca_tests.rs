use super::*;
use lx_semantic::{
    ca::ChromaticAberration,
    mixer::{Band, MixerChannel, MixerId},
};

#[test]
#[ignore = "Offscreen. Set LX_CA_PHOTO, optionally LX_CA_GPU=1 outside sandbox."]
fn ca_drag_benchmark() {
    let shared = std::env::var_os("LX_CA_GPU").is_some();
    // Every row gets a new device, pool, document and settings directory.
    let Ok(case) = std::env::var("LX_CA_CASE") else {
        for view in ["fit", "detail"] {
            for axis in ["Bayer", "Remaining", "Exposure", "Clarity", "Mixer"] {
                for enabled in [false, true] {
                    if axis == "Bayer" && !enabled {
                        continue;
                    }
                    let case = format!("{view}/{axis}/{enabled}");
                    assert!(crate::test_support::run_isolated_with(|cmd| {
                        cmd.env("LX_CA_CASE", &case);
                        if shared {
                            cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
                        } else {
                            cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
                                .env("LX_GPU", "off");
                        }
                    }));
                }
            }
        }
        return;
    };
    let parts: Vec<_> = case.split('/').collect();
    let [view, axis, enabled] = parts[..] else {
        panic!("invalid CA case")
    };
    let zoom = view == "detail";
    let enabled = enabled == "true";
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let hash = lx_library::hash_file(&path).unwrap();
    let device = shared.then(|| crate::library_viewport::offscreen_core().unwrap());
    let mut gpu = device
        .as_ref()
        .map(|(_, core)| native_gpu::PreparedGpu::rebuild(core.clone()).unwrap());
    let lut = EncodeLut::new();
    {
        let mut hybrid = Hybrid::new();
        let mut doc = Document::open(&path).unwrap();
        for phase in ["baseline", "switch", "drag"] {
            if phase == "drag" && axis == "Bayer" {
                continue;
            }
            let mut times = Vec::new();
            let mut texture = false;
            let steps = std::env::var("LX_CA_STEPS").ok().and_then(|n| n.parse().ok()).unwrap_or(8);
            let count = if phase == "drag" { steps } else { 1 };
            let mut first_ms = 0.;
            for step in 0..count {
                if phase == "drag" && step == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
                let mut state = doc.baseline.clone();
                state.set_chromatic_aberration(ChromaticAberration {
                    raw: phase != "baseline" && enabled && std::env::var_os("LX_CA_NO_RAW").is_none(),
                    amount: if phase == "baseline" || !enabled || axis == "Bayer" || std::env::var_os("LX_CA_NO_RGB").is_some() {
                        0
                    } else if phase == "drag" && axis == "Remaining" {
                        45 + step % 40
                    } else {
                        50
                    },
                    ..Default::default()
                });
                if phase == "drag" {
                    match axis {
                        "Exposure" => state.set(ControlId::Exposure, f64::from(step % 40 + 1) / 20.),
                        "Clarity" => state.set(ControlId::Clarity, 20. + f64::from(step)),
                        "Mixer" => state.set_mixer(
                            MixerId::new(Band::Blue, MixerChannel::Lum),
                            20. + f64::from(step),
                        ),
                        _ => {}
                    }
                }
                let start = Instant::now();
                if zoom {
                    let view = DetailView {
                        scale: 1.,
                        stage: [2880., 1620.],
                        center: [0.5; 2],
                        loupe: None,
                        zooming: false,
                    };
                    let (_, _, tex) = doc
                        .develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut)
                        .unwrap();
                    texture = tex.is_some();
                } else {
                    let req = RenderReq {
                        rev: step.into(),
                        full: false,
                    };
                    if shared {
                        texture = doc
                            .canvas(&mut hybrid, gpu.as_mut(), &state, req, &lut, (2880, 1620))
                            .unwrap()
                            .texture
                            .is_some();
                    } else {
                        doc.frame(&state, req, &lut, (2880, 1620)).unwrap();
                    }
                }
                if let Some((_, core)) = &device {
                    core.wait();
                }
                let ms = start.elapsed().as_secs_f64() * 1000.;
                if step == 0 {
                    first_ms = ms;
                }
                if step > 0 || count == 1 {
                    times.push(ms);
                }
            }
            if times.len() > 20 {
                eprintln!("CA {case} every tenth step {:.1?}", times.iter().step_by(10).collect::<Vec<_>>());
            }
            times.sort_by(f64::total_cmp);
            eprintln!(
                "CA {case} {phase} texture={texture} first={first_ms:.2} median {:.2} ms range {:.2}..{:.2} pool peak {:?}",
                times[times.len() / 2],
                times[0],
                times.last().unwrap(),
                gpu.as_ref().map(|g| g.pipe.memory().peak_pool_bytes)
            );
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

/// Single pixels may land on either side of the manifold split, as they do
/// on the CPU when the camera picture changes by one rounding step.
fn close(a: &ImageF32, b: &ImageF32, label: &str) {
    if (a.w, a.h) != (b.w, b.h) {
        eprintln!("{label} SIZE {}x{} against {}x{}", a.w, a.h, b.w, b.h);
        assert!(std::env::var_os("LX_CA_SURVEY").is_some());
        return;
    }
    let (mut max, mut above, mut far) = (0f32, 0usize, 0usize);
    for (p, q) in a.data.chunks_exact(4).zip(b.data.chunks_exact(4)) {
        let d = (0..3).map(|c| (p[c] - q[c]).abs()).fold(0., f32::max);
        assert!(d.is_finite());
        max = max.max(d);
        above += usize::from(d > 1e-5);
        far += usize::from(d > 2e-3);
    }
    let n = (a.w * a.h) as f64;
    eprintln!("{label} {}x{} max {max:e}, above 1e-5 {:.4} %, above 2e-3 {far} pixels", a.w, a.h, above as f64 / n * 100.);
    if far > 1000 {
        let mean = |im: &ImageF32| std::array::from_fn::<f64, 3, _>(|c| im.data.chunks_exact(4).map(|p| f64::from(p[c])).sum::<f64>() / n);
        eprintln!("   means {:.4?} and {:.4?}", mean(a), mean(b));
    }
    if std::env::var_os("LX_CA_SURVEY").is_none() {
        // Dehaze takes its light from single pixels at a percentile. One of
        // them across the split tints the picture, on the CPU alone as well
        // (`ca_fringe_conditioning`).
        let tint = label.starts_with("dehaze") || label.starts_with("all");
        assert!((tint || above as f64 <= 0.002 * n) && far as f64 <= 2e-5 * n + 2., "{label}");
    }
}

/// Every view and export with both corrections and one more edit: GPU against
/// CPU, and the 100 % window against the same place of the whole picture.
#[test]
#[ignore = "offscreen camera checks with LX_CA_PHOTO, LX_PICK_LENS and LX_LIBRARY_STORE for a lens"]
fn ca_camera_routes() {
    use crate::export::{Settings, Size};
    use lx_semantic::masks::{Component, Layer, Source};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let lens = std::env::var_os("LX_PICK_LENS").map(|name| {
        let bytes = std::fs::read(name).unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
        let store = lx_profiles::ProfileStore::open(root.join("profiles")).unwrap();
        store.put(lx_profiles::ProfileKind::LensLcp, &bytes).unwrap();
        lx_profiles::hash_bytes(&bytes)
    });
    let mut doc = Document::open(&path).unwrap();
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let lut = EncodeLut::new();
    let mut hybrid = Hybrid::new();
    let only = std::env::var("LX_CA_CASE").ok();
    for case in ["plain", "crop", "turn", "straight", "perspective", "lens", "mask", "clarity", "dehaze",
        "texture", "mixer", "noise", "noise lens", "effects", "all"] {
        if only.as_deref().is_some_and(|c| c != case) || (case.contains("lens") && lens.is_none()) {
            continue;
        }
        let is = |name: &str| case == "all" || case.split(' ').any(|c| c == name);
        let mut s = doc.baseline.clone();
        let on = |name| std::env::var(name).is_ok();
        s.set_chromatic_aberration(ChromaticAberration {
            raw: !on("LX_CA_NO_RAW"),
            amount: if on("LX_CA_NO_RGB") { 0 } else { 60 },
            ..Default::default()
        });
        s.set(ControlId::Exposure, 0.3);
        let mut geometry = s.geometry();
        if is("crop") { geometry.crop = [0.07, 0.11, 0.93, 0.88]; }
        if is("turn") { geometry.quarter_turns = 1; geometry.mirror = true; }
        if is("straight") { geometry.angle = 3.3; }
        if is("perspective") { geometry.vertical = 14.; geometry.horizontal = -6.; }
        s.set_geometry(geometry);
        if is("lens") { s.set_lens_profile(lens); }
        if is("mask") {
            let mut layer = Layer::new(1);
            layer.adjustments.exposure = 0.45;
            layer.components.push(Component::new(Source::Geometry {
                shape: lx_mask::Shape::Radial { center: [0.5; 2], radius: [0.4, 0.3], angle: 0.2, feather: 0.7 },
            }));
            s.mask_layers.push(layer);
        }
        if is("clarity") { s.set(ControlId::Clarity, 24.); }
        if is("dehaze") { s.set(ControlId::Dehaze, 20.); }
        if is("texture") { s.set(ControlId::Texture, 20.); }
        if is("mixer") { s.set_mixer(MixerId::new(Band::Blue, MixerChannel::Lum), 25.); }
        if is("noise") {
            let mut noise = s.noise();
            noise.mode = lx_semantic::NoiseMode::Profiled;
            s.set_noise(noise);
        }
        if is("effects") {
            let mut e = lx_semantic::effects::Values { grain_amount: 40., vignette_amount: -30., ..Default::default() };
            e.glow[0].amount = 40.;
            s.set_effects(e);
        }
        let req = RenderReq { rev: 1, full: false };
        // A quarter turn fits before turning, so its sizes round differently.
        for box_ in [(1280, 800), (2417, 1501)].into_iter().filter(|_| case != "turn") {
            let frame = doc.canvas(&mut hybrid, Some(&mut gpu), &s, req, &lut, box_).unwrap();
            let photo = frame.photo.linear();
            let cpu = doc.frame(&s, req, &lut, box_).unwrap().photo.linear();
            close(&cpu, &photo, &format!("{case}: Fit gpu={}", frame.info.gpu));
        }
        let whole = doc.full(&s).unwrap().linear();
        for (loupe, center) in [(None, [0.5; 2]), (None, [0.12, 0.2]), (Some([0.4, 0.6]), [0.5; 2])] {
            let view = DetailView { scale: 1., stage: [900., 640.], center, loupe, zooming: false };
            for device in [false, true] {
                let (photo, region, texture) = doc
                    .develop_view(&mut hybrid, device.then_some(&mut gpu), &s, view, &lut).unwrap();
                let photo = photo.linear();
                let label = format!("{case}: 100 % gpu={device} texture={} loupe={}", texture.is_some(), loupe.is_some());
                let Some(region) = region else {
                    close(&photo, &whole, &label);
                    continue;
                };
                assert_eq!(region.extent, [whole.w, whole.h]);
                let x = (region.norm[0] * whole.w as f32).round() as usize;
                let y = (region.norm[1] * whole.h as f32).round() as usize;
                let data = (0..photo.h as usize).flat_map(|row| {
                    let start = ((row + y) * whole.w as usize + x) * 4;
                    whole.data[start..start + photo.w as usize * 4].iter().copied()
                }).collect();
                close(&photo, &ImageF32 { w: photo.w, h: photo.h, channels: 4, data }, &label);
            }
        }
        for size in [Size::Original, Size::Percent(50.), Size::LongEdge(2048)] {
            let settings = Settings { size, sharpening: None, ..Default::default() };
            let (device, _) = doc.export_opened(Some(&s), &settings, Some(&mut gpu.pipe)).unwrap();
            // Without this the export opens a device of its own.
            // SAFETY: the only test of this process.
            unsafe { std::env::set_var("LX_GPU", "off") };
            let (host, _) = doc.export_opened(Some(&s), &settings, None).unwrap();
            unsafe { std::env::remove_var("LX_GPU") };
            close(&device, &host, &format!("{case}: export {size:?}"));
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}

/// Neither earlier views nor a change of device may reach an export.
#[test]
#[ignore = "LX_CA_PHOTO, several graphics devices in turn"]
fn noise_export_after_views_and_device_change() {
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let mut doc = Document::open(&path).unwrap();
    let mut s = doc.baseline.clone();
    let settings = crate::export::Settings { sharpening: None, ..Default::default() };
    let mut noise = s.noise();
    noise.mode = lx_semantic::NoiseMode::Profiled;
    s.set_noise(noise);
    let lut = EncodeLut::new();
    let view = DetailView { scale: 1., stage: [900., 640.], center: [0.12, 0.2], loupe: None, zooming: false };
    let mean = |im: &ImageF32| im.data.iter().map(|v| f64::from(*v)).sum::<f64>() / im.data.len() as f64;
    let mut worst = 0f64;
    let mut first = None;
    for steps in ["", "x", "f", "w", "fx", "wf"] {
        let mut hybrid = Hybrid::new();
        let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
        for step in steps.chars() {
            match step {
                'f' => { doc.canvas(&mut hybrid, Some(&mut gpu), &s, RenderReq { rev: 1, full: false }, &lut, (1280, 800)).unwrap(); }
                'w' => { doc.develop_view(&mut hybrid, Some(&mut gpu), &s, view, &lut).unwrap(); }
                _ => { eprintln!("NOISE step x {:.4}", mean(&doc.export_opened(Some(&s), &settings, Some(&mut gpu.pipe)).unwrap().0)); }
            }
        }
        let image = doc.export_opened(Some(&s), &settings, Some(&mut gpu.pipe)).unwrap().0;
        let got = mean(&image);
        let want = *first.get_or_insert(got);
        eprintln!("NOISE after {steps:?} mean {got:.4}");
        worst = worst.max((got / want - 1.).abs());
    }
    assert!(worst < 1e-3);
}
