use super::*;
use lx_semantic::{ControlId, effects::Values};

fn fixture() -> std::path::PathBuf {
    std::env::var_os("LX_EFFECTS_PHOTO")
        .expect("set LX_EFFECTS_PHOTO")
        .into()
}

#[test]
#[ignore = "offscreen, run outside sandbox with LX_EFFECTS_PHOTO"]
fn effects_drag_benchmark() {
    // A CPU export otherwise opens a separate Vulkan pipe.
    if std::env::var_os("LX_EFFECTS_CPU_ONLY").is_none()
        && std::env::var_os("LX_EFFECTS_GPU_ONLY").is_none()
    {
        for flag in ["LX_EFFECTS_CPU_ONLY", "LX_EFFECTS_GPU_ONLY"] {
            assert!(crate::test_support::run_isolated_with(|cmd| {
                cmd.env(flag, "1")
                    .env("LX_TEST_RENDER_ENGINE", "native-vulkan");
                if flag == "LX_EFFECTS_CPU_ONLY" {
                    cmd.env("LX_GPU", "off");
                }
            }));
        }
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
        if std::env::var_os("LX_EFFECTS_CPU_ONLY").is_some() {
            cmd.env("LX_GPU", "off");
        }
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    for shared in [false, true] {
        if shared && std::env::var_os("LX_EFFECTS_CPU_ONLY").is_some() {
            break;
        }
        if !shared && std::env::var_os("LX_EFFECTS_GPU_ONLY").is_some() {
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
        for zoom in [false, true] {
            let mut cases = Vec::new();
            for axis in ["Exposure", "Clarity", "Mixer", "Masked"] {
                for active in ["None", "Grain", "Glow", "Vignette", "All"] {
                    cases.push((axis, active));
                }
            }
            for axis in [
                "Vignette",
                "Grain",
                "Glow",
                "Size",
                "Roughness",
                "GlowSize",
                "Midpoint",
            ] {
                cases.push((axis, "None"));
            }
            for (axis, active) in cases {
                if let Ok(filter) = std::env::var("LX_EFFECTS_AXIS")
                    && !filter.split(',').any(|s| s == axis)
                {
                    continue;
                }
                let mut resumed = 0.;
                let mut times = Vec::new();
                for step in 0..11 {
                    let mut state = base.clone();
                    let mut edit = Values::default();
                    if matches!(active, "All" | "Grain") {
                        edit.grain_amount = 45.;
                    }
                    if matches!(active, "All" | "Glow") {
                        edit.glow[0].amount = 45.;
                    }
                    if matches!(active, "All" | "Vignette") {
                        edit.vignette_amount = -45.;
                    }
                    let value = 30. + step as f32;
                    match axis {
                        "Clarity" => state.set(ControlId::Clarity, value as f64),
                        "Mixer" => {
                            use lx_semantic::mixer::{Band, MixerChannel, MixerId};
                            state.set_mixer(
                                MixerId::new(Band::Blue, MixerChannel::Lum),
                                value as f64,
                            );
                        }
                        "Masked" => {
                            use lx_semantic::masks::{Component, Layer, Source};
                            let mut layer = Layer::new(1);
                            layer.adjustments.exposure = (value / 100.) as _;
                            layer.components.push(Component::new(Source::Geometry {
                                shape: lx_mask::Shape::Radial {
                                    center: [0.5; 2],
                                    radius: [0.75, 0.6],
                                    angle: 0.2,
                                    feather: 0.7,
                                },
                            }));
                            state.mask_layers.push(layer);
                        }
                        "Size" => {
                            edit.grain_amount = 45.;
                            edit.grain_size = value;
                        }
                        "Roughness" => {
                            edit.grain_amount = 45.;
                            edit.roughness = value;
                        }
                        "Midpoint" => {
                            edit.vignette_amount = -45.;
                            edit.midpoint = value;
                        }
                        "GlowSize" => {
                            edit.glow[0].amount = 45.;
                            edit.glow[0].size = value;
                        }
                        "Exposure" => state.set(ControlId::Exposure, step as f64 / 20.),
                        "Vignette" => edit.vignette_amount = -30. - step as f32,
                        "Grain" => edit.grain_amount = 30. + step as f32,
                        _ => edit.glow[0].amount = 30. + step as f32,
                    }
                    state.set_effects(edit);
                    if step == 10 {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                        doc.release_spare_frames();
                    }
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
                        eprintln!("texture={}", texture.is_some());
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
                    if step == 10 {
                        resumed = t.elapsed().as_secs_f64() * 1000.;
                    } else if step > 0 {
                        times.push(t.elapsed().as_secs_f64() * 1000.);
                    }
                }
                times.sort_by(f64::total_cmp);
                eprintln!(
                    "gpu={shared} zoom={zoom} {axis} active={active} resumed={resumed:.3} ms median {:.3} range {:.3}..{:.3} pool peak {:?}",
                    times[4],
                    times[0],
                    times[8],
                    gpu.as_ref().map(|g| g.pipe.memory().peak_pool_bytes)
                );
            }
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "real photo sheets, LX_EFFECTS_PHOTO and LX_PANEL_SHOTS"]
fn effects_sheet() {
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let base = doc.baseline.clone();
    let dir = std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let fit = Some((560, 390));
    let off = doc.render_linear(&base, fit).unwrap();
    for axis in ["vignette", "grain", "diffusion", "bloom", "halation"] {
        let mut sheet = image::RgbImage::new(3 * off.w, off.h);
        for (col, a) in [0., 45., 100.].into_iter().enumerate() {
            let mut edit = Values::default();
            match axis {
                "vignette" => edit.vignette_amount = -a,
                "grain" => {
                    edit.grain_amount = a;
                    edit.grain_size = 80.;
                }
                style => {
                    let i = ["diffusion", "bloom", "halation"].iter().position(|s| *s == style).unwrap();
                    edit.glow_style = lx_semantic::effects::GlowStyle::ALL[i];
                    edit.glow[i].amount = a;
                }
            }
            let mut state = base.clone();
            state.set_effects(edit);
            let frame = doc.render_linear(&state, fit).unwrap();
            assert!(frame.data.iter().all(|x| x.is_finite()));
            if a == 0. {
                assert_eq!(off.data, frame.data);
            } else {
                // A photo without bright areas has no bloom or halation.
                if matches!(axis, "vignette" | "grain" | "diffusion") {
                    assert_ne!(off.data, frame.data);
                }
            }
            if a == 45. {
                let saved =
                    SemanticState::decode_edit(&state.encode_edit(None).unwrap(), None).unwrap();
                assert_eq!(
                    frame.data,
                    Document::open(&path)
                        .unwrap()
                        .render_linear(&saved, fit)
                        .unwrap()
                        .data
                );
            }
            for (i, p) in frame.data.chunks_exact(4).enumerate() {
                let rgb = crate::display::REC2020_TO_SRGB.map(|m| {
                    (crate::display::srgb_encode(m[0] * p[0] + m[1] * p[1] + m[2] * p[2]) * 255.)
                        .round() as u8
                });
                sheet.put_pixel(
                    col as u32 * off.w + i as u32 % off.w,
                    i as u32 / off.w,
                    image::Rgb(rgb),
                );
            }
        }
        sheet.save(dir.join(format!("{axis}.png"))).unwrap();
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn effects_output_grid() {
    use crate::export::{Medium, Settings, Size, Strength};
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off")
            .env("LX_TEST_RENDER_ENGINE", "native-cpu");
    }) {
        return;
    }
    let tmp = crate::test_support::scratch("effects-export-");
    let path = tmp.path().join("chart.jpg");
    image::RgbImage::from_fn(642, 478, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8])
    })
    .save(&path)
    .unwrap();
    let mut doc = Document::open(&path).unwrap();
    let mut state = doc.baseline.clone();
    let mut edit = Values {
        vignette_amount: -55.,
        grain_size: 80.,
        ..Default::default()
    };
    edit.glow[0].amount = 60.;
    for size in [Size::Original, Size::Percent(50.)] {
        let settings = Settings {
            size,
            sharpening: Some((Medium::Screen, Strength::High)),
            ..Default::default()
        };
        edit.grain_amount = 0.;
        state.set_effects(edit);
        let (mut expected, icc) = doc.export_opened(Some(&state), &settings, None).unwrap();
        assert_ne!(
            expected.data,
            doc.export_opened(None, &settings, None).unwrap().0.data
        );
        edit.grain_amount = 60.;
        state.set_effects(edit);
        let (actual, profile) = doc.export_opened(Some(&state), &settings, None).unwrap();
        // Bytes 24 to 35 of a profile are its creation time, to the second.
        let undated = |icc: &[u8]| [&icc[..24], &icc[36..]].concat();
        assert_eq!(undated(&icc), undated(&profile));
        assert_ne!(expected.data, actual.data);
        lx_semantic::effects::grain::Plan::new(
            edit,
            doc.source.grain_seed(),
            [expected.w, expected.h],
            [0, 0],
        )
        .apply(&mut expected.data, expected.w as usize, false);
        assert!(expected.data == actual.data);
    }
}

#[test]
#[ignore = "write small diagnostic crops under LX_PANEL_SHOTS"]
fn effects_contact_sheets() {
    use lx_semantic::effects::{GlowStyle, glow, grain};
    let dir = std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let mut sheet = image::RgbImage::new(9 * 96, 3 * 96);
    let lstar = |p: &[f32]| {
        let linear = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let y = 0.2126 * linear(p[0]) + 0.7152 * linear(p[1]) + 0.0722 * linear(p[2]);
        if y > 0.008856 {
            116. * y.cbrt() - 16.
        } else {
            903.3 * y
        }
    };
    for (j, color) in [[0.46, 0.68, 0.86], [0.77, 0.52, 0.40], [0.08, 0.09, 0.11]]
        .into_iter()
        .enumerate()
    {
        for (i, size) in [10., 25., 60.].into_iter().enumerate() {
            for (k, amount) in [25., 50., 100.].into_iter().enumerate() {
                let plan = grain::Plan::new(
                    Values {
                        grain_amount: amount,
                        grain_size: size,
                        ..Default::default()
                    },
                    1234567,
                    [8288, 5520],
                    [2673, 1961],
                );
                let mut data = [color[0], color[1], color[2], 1.].repeat(96 * 96);
                plan.apply(&mut data, 96, false);
                let mut bias = 0.;
                for (idx, p) in data.chunks_exact(4).enumerate() {
                    sheet.put_pixel(
                        ((i * 3 + k) * 96 + idx % 96) as u32,
                        (j * 96 + idx / 96) as u32,
                        image::Rgb([0, 1, 2].map(|c| (255. * p[c]).round() as u8)),
                    );
                    bias += (lstar(p) - lstar(&color)) as f64;
                }
                eprintln!(
                    "patch={j} size={size} amount={amount} mean dL* {:.6}",
                    bias / 9216.
                );
            }
        }
    }
    sheet.save(dir.join("grain.png")).unwrap();
    let w = 8192usize;
    let h = 1024usize;
    let mut scene = [0.004, 0.006, 0.01, 1.].repeat(w * h);
    for j in 0..3 {
        for i in 1..=6 {
            let light = [10., 35., 100.][j];
            for y in 0..i {
                for x in 0..i {
                    let at = ((403 + 96 * j + y) * w + 3747 + 96 * i + x) * 4;
                    scene[at..at + 3].copy_from_slice(&[light, light * 0.83, light * 0.55]);
                }
            }
        }
    }
    let mut sheet = image::RgbImage::new(3 * 576, 3 * 288);
    for (j, style) in GlowStyle::ALL.into_iter().enumerate() {
        let mut v = Values {
            glow_style: style,
            ..Default::default()
        };
        v.glow[j].amount = 100.;
        let mut frames = Vec::new();
        for (column, factor) in [1, 2, 4].into_iter().enumerate() {
            let (sw, sh) = (w / factor, h / factor);
            let mut reduced = vec![0.; sw * sh * 4];
            lx_par::par_bands_mut(&mut reduced, sw * 4, 1, |start, band| {
                for (y, row) in band.chunks_exact_mut(sw * 4).enumerate() {
                    for dy in 0..factor {
                        let at = ((start + y) * factor + dy) * w * 4;
                        for (x, p) in scene[at..at + w * 4].chunks_exact(4).enumerate() {
                            for c in 0..3 {
                                row[x / factor * 4 + c] += p[c] / (factor * factor) as f32;
                            }
                        }
                    }
                }
            });
            let plan = glow::Plan::commit(v, sw, sh, sw);
            let grid = plan.spread_rgba(&reduced);
            let mut crop = Vec::new();
            for y in 355..643 {
                crop.extend_from_slice(&scene[(y * w + 3795) * 4..(y * w + 3795 + 576) * 4]);
            }
            plan.apply_scaled(&mut crop, &grid, 576, [3795, 355], 1. / factor as f32);
            for (i, p) in crop.chunks_exact(4).enumerate() {
                sheet.put_pixel(
                    (column * 576 + i % 576) as u32,
                    (j * 288 + i / 576) as u32,
                    image::Rgb(
                        [0, 1, 2].map(|c| (255. * crate::display::srgb_encode(p[c])).round() as u8),
                    ),
                );
            }
            frames.push(crop);
        }
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            let mut sum = 0.;
            let mut max = 0f32;
            for (x, y) in frames[a].chunks_exact(4).zip(frames[b].chunks_exact(4)) {
                for k in 0..3 {
                    let d = (x[k] - y[k]).abs();
                    sum += d as f64;
                    max = max.max(d);
                }
            }
            eprintln!(
                "{style:?} {a}-{b} mean {:.7} max {max:.7}",
                sum / (576. * 288. * 3.)
            );
        }
    }
    sheet.save(dir.join("night.png")).unwrap();
}

#[test]
#[ignore = "offscreen camera checks with LX_EFFECTS_PHOTO"]
fn effects_camera_routes() {
    use crate::export::{Format, Picture, Settings, Size};
    let path = fixture();
    let digest = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let mut state = doc.baseline.clone();
    let mut edit = Values {
        grain_amount: 50.,
        grain_size: 60.,
        vignette_amount: -40.,
        ..Default::default()
    };
    edit.glow[0].amount = 55.;
    state.set_effects(edit);
    let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
    let lut = EncodeLut::new();
    let mut hybrid = Hybrid::new();
    for case in ["plain", "mask", "clarity"] {
        let mut s = state.clone();
        if case == "mask" {
            use lx_semantic::masks::{Component, Layer, Source};
            let mut layer = Layer::new(1);
            layer.adjustments.exposure = 0.45;
            layer.components.push(Component::new(Source::Geometry {
                shape: lx_mask::Shape::Radial {
                    center: [0.5; 2],
                    radius: [0.75, 0.6],
                    angle: 0.2,
                    feather: 0.7,
                },
            }));
            s.mask_layers.push(layer);
        }
        if case == "clarity" {
            s.set(ControlId::Clarity, 24.);
        }
        let req = RenderReq { rev: 1, full: true };
        let cpu = doc
            .frame(&s, req, &lut, (1280, 800))
            .unwrap()
            .photo
            .linear();
        let frame = doc
            .canvas(&mut hybrid, Some(&mut gpu), &s, req, &lut, (1280, 800))
            .unwrap();
        let actual = frame.photo.linear();
        let compare = |a: &ImageF32, b: &ImageF32, label: &str| {
            assert_eq!((a.w, a.h), (b.w, b.h));
            let max = a
                .data
                .iter()
                .zip(&b.data)
                .map(|(x, y)| (x - y).abs())
                .fold(0f32, f32::max);
            eprintln!("{case} {label} {}x{} max={max:e}", a.w, a.h);
            assert!(max <= 1e-5);
        };
        eprintln!("Fit gpu={}", frame.info.gpu);
        compare(&cpu, &actual, "Fit");
        for loupe in [None, Some([0.5, 0.5])] {
            let view = DetailView {
                scale: 1.,
                stage: [720., 640.],
                center: [0.5; 2],
                loupe,
                zooming: false, live: false,
            };
            let (host, hr, _) = doc.develop_view(&mut hybrid, None, &s, view, &lut).unwrap();
            let (device, dr, texture) = doc
                .develop_view(&mut hybrid, Some(&mut gpu), &s, view, &lut)
                .unwrap();
            eprintln!(
                "loupe={loupe:?} texture={} regions {:?} {:?}",
                texture.is_some(),
                hr.map(|r| r.norm),
                dr.map(|r| r.norm)
            );
            let a = host.linear();
            let b = device.linear();
            let mut patches = Vec::new();
            for (image, region) in [(&a, hr), (&b, dr)] {
                let extent = region.map_or([image.w, image.h], |r| r.extent);
                let origin = region.map_or([0., 0.], |r| [r.norm[0], r.norm[1]]);
                let ox = (origin[0] * extent[0] as f32).round() as usize;
                let oy = (origin[1] * extent[1] as f32).round() as usize;
                let mut data = Vec::new();
                for y in 0..128 {
                    let offset = ((extent[1] as usize / 2 - 64 + y - oy) * image.w as usize
                        + extent[0] as usize / 2
                        - 64
                        - ox)
                        * 4;
                    data.extend_from_slice(&image.data[offset..offset + 512]);
                }
                patches.push(ImageF32 {
                    w: 128,
                    h: 128,
                    channels: 4,
                    data,
                });
            }
            compare(&patches[0], &patches[1], "detail");
        }
    }
    for size in [Size::Original, Size::Percent(50.), Size::LongEdge(2048)] {
        let settings = Settings {
            size,
            format: Format::Jpeg {
                quality: 95,
                subsampling: Default::default(),
            },
            sharpening: None,
            ..Default::default()
        };
        let (image, _) = doc
            .export_opened(Some(&state), &settings, Some(&mut gpu.pipe))
            .unwrap();
        let (file, _) = doc
            .export_file(Some(&state), &settings, Some(&mut gpu.pipe))
            .unwrap();
        match file {
            Picture::Rgb8 { data, .. } => {
                let expected = image.data.chunks_exact(4).flat_map(|p| {
                    [p[0], p[1], p[2]].map(|v| (v * 255.).clamp(0., 255.).round() as u8)
                });
                assert!(data.iter().copied().eq(expected));
                eprintln!("packed rows identical");
            }
            Picture::Float(f) => assert!(image.data == f.data),
        }
    }
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
}
