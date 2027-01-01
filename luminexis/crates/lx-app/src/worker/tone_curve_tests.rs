use super::*;

fn fixture() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef")
}

fn changed(base: &SemanticState, amount: f32) -> SemanticState {
    let mut state = base.clone();
    let mut curve = *base.tone_curve();
    curve.parametric.darks = amount;
    curve.points[0].add([0.6, 0.66]).unwrap();
    state.set_tone_curve(curve);
    state
}

fn compare(a: &ImageF32, b: &ImageF32) {
    assert_eq!((a.w, a.h, a.channels), (b.w, b.h, b.channels));
    let mut max = 0f32;
    let mut codes = 0;
    for (&x, &y) in a.data.iter().zip(&b.data) {
        assert!(x.is_finite() && y.is_finite());
        max = max.max((x - y).abs());
        let code = |v: f32| (v.clamp(0., 1.) * 65535.).round() as i32;
        codes = codes.max((code(x) - code(y)).abs());
    }
    eprintln!("{}x{} max={max:e} codes={codes}", a.w, a.h);
    assert!(max <= 1e-5 || codes <= 1);
}

#[test]
fn tone_curve_auto() {
    let _quiet = crate::heavy_test();
    let path = fixture();
    if !path.is_file() {
        return;
    }
    if crate::test_support::run_isolated_with(|_| {}) {
        return;
    }
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let edited = changed(&base, 90.);
    assert!(!crate::controller::same_edit(&base, &edited));
    let bins = doc.tone_curve_histogram(&edited, (321, 215)).unwrap();
    let before = doc.render_linear(&base, Some((321, 215))).unwrap();
    assert_eq!(bins.bins, lx_grade::curve::histogram(&before.data));
    compare(&bins.image, &before);
    let req = |state| LightAutoReq {
        rev: 0,
        photo: 1,
        current: Default::default(),
        state,
    };
    let a = doc.light_auto(&req(base.clone())).unwrap();
    let b = doc.light_auto(&req(edited.clone())).unwrap();
    assert_ne!(a, b);
    assert_eq!(
        doc.auto_result.as_ref().unwrap().0.tone_curve(),
        edited.tone_curve()
    );
    assert_eq!(a, doc.light_auto(&req(base)).unwrap());
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn tone_curve_pictures() {
    let _quiet = crate::heavy_test();
    let path = fixture();
    if !path.is_file() {
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
    }) {
        return;
    }
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let edited = changed(&base, 75.);
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    let mut cpu = Vec::new();
    for shared in [false, true] {
        let device = shared.then(|| crate::library_viewport::offscreen_core().unwrap());
        let mut gpu = device
            .as_ref()
            .map(|(_, core)| native_gpu::PreparedGpu::rebuild(core.clone()).unwrap());
        for route in 0..3 {
            let mut render = |state: &SemanticState| {
                if route == 0 {
                    if shared {
                        let frame = doc
                            .canvas(
                                &mut hybrid,
                                gpu.as_mut(),
                                state,
                                RenderReq {
                                    rev: 0,
                                    full: false,
                                },
                                &lut,
                                (961, 641),
                            )
                            .unwrap();
                        assert!(frame.texture.is_some());
                        frame.photo.linear()
                    } else {
                        doc.render_linear(state, Some((961, 641))).unwrap()
                    }
                } else {
                    let view = DetailView {
                        scale: 1.,
                        stage: [641., 481.],
                        center: [0.5; 2],
                        loupe: (route == 2).then_some([0.4, 0.6]),
                        zooming: false, live: false,
                    };
                    let (photo, region, texture) = doc
                        .develop_view(&mut hybrid, gpu.as_mut(), state, view, &lut)
                        .unwrap();
                    let region = region.unwrap();
                    assert_eq!(texture.is_some(), shared);
                    // The two planners publish different pan margins. Compare
                    // the same sensor pixels inside the visible rectangle.
                    let img = photo.linear();
                    let [x, y] = [0, 1].map(|i| {
                        let origin = (region.norm[i] * region.extent[i] as f32).round() as u32;
                        let center = ((region.visible[i] + region.visible[i + 2] * 0.5)
                            * region.extent[i] as f32)
                            .round() as u32;
                        center - origin - 64
                    });
                    let mut data = Vec::new();
                    for row in y..y + 128 {
                        let k = ((row * img.w + x) * 4) as usize;
                        data.extend_from_slice(&img.data[k..k + 512]);
                    }
                    Arc::new(ImageF32 {
                        w: 128,
                        h: 128,
                        channels: 4,
                        data,
                    })
                }
            };
            let before = render(&base);
            let after = render(&edited);
            let moved = render(&changed(&base, -45.));
            assert_ne!(after.data, moved.data);
            let restored = render(&edited);
            assert_eq!(after.data, restored.data);
            let undo = render(&base);
            assert_ne!(before.data, after.data);
            assert!(
                before
                    .data
                    .iter()
                    .zip(&undo.data)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
            eprintln!(
                "shared={shared} route={route} hash={:?}",
                super::super::fnv(&after.data)
            );
            if !shared {
                cpu.push(after)
            } else {
                compare(&cpu[route], &after)
            }
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn tone_curve_exports() {
    let _quiet = crate::heavy_test();
    let xtrans = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF");
    let photos: Vec<_> = [fixture(), xtrans].into_iter().filter(|p| p.is_file()).collect();
    if photos.is_empty() {
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan")
            .env_remove("LX_GPU");
    }) {
        return;
    }
    use crate::export::{OutputProfile, Settings, Size};
    for path in photos {
        let hash = lx_library::hash_file(&path).unwrap();
        let sharp = changed(&Document::open(&path).unwrap().baseline, 55.);
        let mut soft = sharp.clone();
        soft.set_sharpening(lx_semantic::sharpening::Control::Amount, 0.);
        assert_ne!(sharp.sharpening(), soft.sharpening());
        // A colour curve too: it takes the scalar path on the CPU.
        let mut curve = *soft.tone_curve();
        curve.points[5].add([0.5, 0.55]).unwrap();
        soft.set_tone_curve(curve);
        for (state, size) in [
            (&sharp, Size::Original),
            (&sharp, Size::Percent(50.)),
            (&soft, Size::Percent(50.)),
        ] {
            let settings = Settings {
                profile: OutputProfile::Rec2020,
                size,
                ..Default::default()
            };
            let gpu = Document::export(&path, Some(state), &settings).unwrap().0;
            unsafe { std::env::set_var("LX_GPU", "off") };
            let cpu = Document::export(&path, Some(state), &settings).unwrap().0;
            unsafe { std::env::remove_var("LX_GPU") };
            compare(&cpu, &gpu);
        }
        assert_eq!(hash, lx_library::hash_file(&path).unwrap());
    }
}

#[test]
#[ignore = "offscreen drag timings, run outside the sandbox"]
fn tone_curve_drag_benchmark() {
    let path = fixture();
    if !path.is_file() {
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
    }) {
        return;
    }
    let hash = lx_library::hash_file(&path).unwrap();
    for shared in [false, true] {
        if shared && std::env::var_os("LX_CURVE_CPU_ONLY").is_some() {
            break;
        }
        let mut doc = Document::open(&path).unwrap();
        let device = shared.then(|| crate::library_viewport::offscreen_core().unwrap());
        let mut gpu = device
            .as_ref()
            .map(|(_, core)| native_gpu::PreparedGpu::rebuild(core.clone()).unwrap());
        let mut hybrid = Hybrid::new();
        let lut = EncodeLut::new();
        for zoom in [false, true] {
            let mut samples = [Vec::new(), Vec::new(), Vec::new()];
            for pair in 0..8 {
                for row in if pair % 2 == 0 { [0, 1, 2] } else { [2, 1, 0] } {
                    // Prime each row at the preceding slider value so switching
                    // comparison arms never charges Exposure to a curve drag.
                    for step in [pair, pair + 1] {
                        let mut state = doc.baseline.clone();
                        if row != 0 {
                            state = changed(&state, if row == 1 { 30. + step as f32 } else { 30. });
                        }
                        if row != 1 {
                            state.set(lx_semantic::ControlId::Exposure, 0.1 + step as f64 * 0.01);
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
                        } else if shared {
                            let frame = doc
                                .canvas(
                                    &mut hybrid,
                                    gpu.as_mut(),
                                    &state,
                                    RenderReq {
                                        rev: 0,
                                        full: false,
                                    },
                                    &lut,
                                    (2880, 1620),
                                )
                                .unwrap();
                            assert!(frame.texture.is_some());
                        } else {
                            doc.frame(
                                &state,
                                RenderReq {
                                    rev: 0,
                                    full: false,
                                },
                                &lut,
                                (2880, 1620),
                            )
                            .unwrap();
                        }
                        if let Some((_, core)) = &device {
                            core.wait();
                        }
                        if pair > 0 && step == pair + 1 {
                            samples[row].push(start.elapsed().as_secs_f64() * 1000.);
                        }
                    }
                }
            }
            for (label, mut times) in ["Exposure", "Curve", "Exposure with curve"]
                .into_iter()
                .zip(samples)
            {
                times.sort_by(f64::total_cmp);
                eprintln!(
                    "GPU={shared} zoom={zoom} {label} median={} ms {times:?}",
                    times[3]
                );
            }
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn tone_curve_masked_fit() {
    use lx_semantic::masks::{Component, Layer, Source};
    let _quiet = crate::heavy_test();
    let path = fixture();
    if !path.is_file() {
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
    }) {
        return;
    }
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let mut state = doc.baseline.clone();
    let mut layer = Layer::new(1);
    layer.adjustments.exposure = 0.5;
    layer.components.push(Component::new(Source::Geometry {
        shape: lx_mask::Shape::Radial {
            center: [0.5; 2],
            radius: [0.75, 0.6],
            angle: 0.2,
            feather: 0.7,
        },
    }));
    state.mask_layers.push(layer);
    let mut gpu =
        native_gpu::PreparedGpu::rebuild(lx_pipe::gpu::Core::headless_vulkan().unwrap()).unwrap();
    let mut previous = None;
    let mut hybrid = Hybrid::new();
    let lut = EncodeLut::new();
    for current in [&state, &changed(&state, 65.), &state] {
        let fit = Some((801, 537));
        let cpu = doc.render_linear(current, fit).unwrap();
        // canvas composes the radial overlay on the cached global render.
        // vulkan alone returns the global image before that overlay.
        let device = doc
            .canvas(&mut hybrid, Some(&mut gpu), current,
                RenderReq { rev: 0, full: false }, &lut, fit.unwrap())
            .unwrap().photo.linear();
        compare(&cpu, &device);
        let pixels = super::super::fnv(&device.data);
        assert_ne!(previous, Some(pixels));
        previous = Some(pixels);
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "timing of the panel's small input picture"]
fn tone_curve_input_benchmark() {
    let path = std::env::var_os("LX_CURVE_RAW").map_or_else(fixture, Into::into);
    if !path.is_file() {
        return;
    }
    if crate::test_support::run_isolated_with(|_| {}) {
        return;
    }
    let mut doc = Document::open(&path).unwrap();
    let mut state = doc.baseline.clone();
    doc.render_linear(&state, Some((1536, 1024))).unwrap();
    for i in 0..5 {
        state.set(lx_semantic::ControlId::Exposure, 0.1 * f64::from(i));
        let start = Instant::now();
        doc.tone_curve_histogram(&state, (512, 512)).unwrap();
        eprintln!("input {i}: {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
    }
}
