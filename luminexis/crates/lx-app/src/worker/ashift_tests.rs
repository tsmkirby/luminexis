use super::*;
use lx_semantic::ControlId;

fn fixture() -> std::path::PathBuf {
    std::env::var_os("LX_ASHIFT_PHOTO")
        .expect("set LX_ASHIFT_PHOTO")
        .into()
}

#[test]
#[ignore = "offscreen, run outside sandbox with LX_ASHIFT_PHOTO"]
fn ashift_drag_benchmark() {
    // A CPU export otherwise opens a separate Vulkan pipe.
    if std::env::var_os("LX_ASHIFT_CPU_ONLY").is_none()
        && std::env::var_os("LX_ASHIFT_GPU_ONLY").is_none()
    {
        for flag in ["LX_ASHIFT_CPU_ONLY", "LX_ASHIFT_GPU_ONLY"] {
            assert!(crate::test_support::run_isolated_with(|cmd| {
                cmd.env(flag, "1")
                    .env("LX_TEST_RENDER_ENGINE", "native-vulkan");
                if flag == "LX_ASHIFT_CPU_ONLY" {
                    cmd.env("LX_GPU", "off");
                }
            }));
        }
        return;
    }
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan");
        if std::env::var_os("LX_ASHIFT_CPU_ONLY").is_some() {
            cmd.env("LX_GPU", "off");
        }
    }) {
        return;
    }
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    for shared in [false, true] {
        if shared && std::env::var_os("LX_ASHIFT_CPU_ONLY").is_some() {
            break;
        }
        if !shared && std::env::var_os("LX_ASHIFT_GPU_ONLY").is_some() {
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
        // Prepare each edit at Fit before entering its detail view. In
        // particular, plain Exposure must start on a plain document.
        for axis in [
            "Neutral Exposure",
            "Exposure",
            "Angle",
            "Vertical",
            "OpenAngle",
        ] {
            for zoom in [false, true] {
                let mut times = Vec::new();
                let initial = gpu.as_ref().map_or(0, |g| g.pipe.native_camera_renders());
                for step in 0..40 {
                    let tick = step % 10;
                    let mut state = base.clone();
                    let mut edit = state.geometry();
                    if axis != "Neutral Exposure" {
                        edit.angle = 4.;
                    }
                    match axis {
                        "Angle" | "OpenAngle" => {
                            edit.angle += tick as f32 * 0.2;
                            edit.keep_inside = axis != "OpenAngle";
                        }
                        "Vertical" => edit.vertical = tick as f32 * 2.,
                        _ => state.set(ControlId::Exposure, tick as f64 / 20.),
                    }
                    state.set_geometry(edit);
                    let t = Instant::now();
                    if zoom {
                        let view = DetailView {
                            scale: 1.,
                            stage: [2880., 1620.],
                            center: [0.5; 2],
                            loupe: None,
                            zooming: false, live: false,
                        };
                        if let Some(gpu) = &mut gpu {
                            gpu.pipe.swap_detail_camera();
                        }
                        let result =
                            doc.develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut);
                        if let Some(gpu) = &mut gpu {
                            gpu.pipe.swap_detail_camera();
                        }
                        let (_, region, texture) = result.unwrap();
                        assert!(region.is_some());
                        assert_eq!(texture.is_some(), shared);
                    } else {
                        let req = RenderReq {
                            rev: 0,
                            full: false,
                        };
                        let moving = matches!(axis, "Angle" | "OpenAngle" | "Vertical");
                        let frame = doc
                            .live_canvas(
                                &mut hybrid,
                                gpu.as_mut(),
                                &state,
                                req,
                                &lut,
                                (2880, 1620),
                                moving,
                            )
                            .unwrap();
                        assert_eq!(frame.texture.is_some(), shared);
                    }
                    if let Some((_, core)) = &device {
                        core.wait();
                    }
                    if step > 0 {
                        times.push(t.elapsed().as_secs_f64() * 1000.);
                    }
                }
                eprintln!(
                    "camera renders {}",
                    gpu.as_ref().map_or(0, |g| g.pipe.native_camera_renders()) - initial
                );
                times.sort_by(f64::total_cmp);
                eprintln!(
                    "gpu={shared} zoom={zoom} {axis} ms median {:.3} range {:.3}..{:.3} pool peak {:?}",
                    times[times.len() / 2],
                    times[0],
                    times[times.len() - 1],
                    gpu.as_ref().map(|g| g.pipe.memory().peak_pool_bytes)
                );
            }
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
#[ignore = "set LX_ASHIFT_PHOTO for Fit preview comparison"]
fn ashift_release_difference() {
    use lx_chroma::colour::{D65, linear_rec2020_to_xyz, xyz_to_cielab};
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let mut state = doc.baseline.clone();
    let mut worst = 0_f64;
    for (angle, vertical, keep) in [
        (4., 0., true),
        (5.8, 0., true),
        (4., 18., true),
        (5.8, 0., false),
    ] {
        let mut edit = state.geometry();
        edit.angle = angle;
        edit.vertical = vertical;
        edit.keep_inside = keep;
        state.set_geometry(edit);
        doc.history.geometry_drag = true;
        let a = doc
            .render(&state, Some((2880, 1620)), false)
            .unwrap()
            .linear();
        doc.history.geometry_drag = false;
        let b = doc
            .render(&state, Some((2880, 1620)), false)
            .unwrap()
            .linear();
        assert_eq!((a.w, a.h), (b.w, b.h));
        let lab = |p: &[f32]| xyz_to_cielab(linear_rec2020_to_xyz([p[0], p[1], p[2]]), D65);
        let mut sum = 0.;
        let mut peak = 0_f32;
        let mut n = 0;
        for (p, q) in a
            .data
            .chunks_exact(4)
            .zip(b.data.chunks_exact(4))
            .step_by(17)
        {
            let de = super::super::p837_export_gpu::delta_e_2000(lab(p), lab(q));
            assert!(de.is_finite());
            sum += f64::from(de);
            n += 1;
            peak = peak.max(de);
        }
        let mean = sum / f64::from(n);
        worst = worst.max(mean);
        eprintln!(
            "preview {angle} v={vertical} keep={keep} {}x{} mean={mean} peak={peak}",
            a.w, a.h
        );
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
    assert!(worst < 0.5, "worst mean {worst}");
}

#[test]
#[ignore = "set LX_ASHIFT_PHOTO to a camera original"]
fn warp_extent_is_the_picture() {
    let doc = Document::open(&fixture()).unwrap();
    // The size every geometry calculation starts from is the picture the
    // pipeline really feeds to the warp, also on a diagonal sensor.
    let plain = Document::render_history(&doc.source, &doc.history, &doc.baseline, false).unwrap();
    let plain = raw_prefix::render_stock(&doc.source, &plain, None).unwrap();
    let mut extent = raw_prefix::warp_extent(&doc.source);
    if raw_prefix::compose_orientation(doc.source.metadata.orientation, 0, false) & 4 != 0 {
        extent.swap(0, 1);
    }
    assert_eq!([plain.w, plain.h], extent);
}

#[test]
#[ignore = "set LX_ASHIFT_PHOTO to a camera original"]
fn ashift_photo() {
    let path = fixture();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut doc = Document::open(&path).unwrap();
    let mut state = doc.baseline.clone();
    let mut edit = state.geometry();
    edit.angle = 8.3;
    edit.vertical = 12.;
    edit.horizontal = -8.;
    edit.shear = 4.;
    state.set_geometry(edit);
    doc.apply_edit(&state).unwrap();
    let mut open = edit;
    open.keep_inside = false;
    let (samples, width, _) = crate::auto_wb::sample_camera_grid(&doc.source, open).unwrap();
    let height = samples.len() / width;
    let mut untrimmed = state.clone();
    untrimmed.set_geometry(open);
    let registration = crate::worker::pick_registration(&doc.source, &untrimmed).unwrap();
    let mut outside = 0;
    for (i, sample) in samples.iter().enumerate() {
        let point = [
            ((i % width) as f32 + 0.5) / width as f32,
            ((i / width) as f32 + 0.5) / height as f32,
        ];
        if !registration.visible(point) {
            assert_eq!(*sample, [0.; 3]);
            outside += 1;
        }
    }
    assert!(outside > 0 && outside < samples.len());
    let history = Document::render_history(&doc.source, &doc.history, &state, false).unwrap();
    let full = raw_prefix::render_stock(&doc.source, &history, None).unwrap();
    let rect = [full.w / 2 - 256, full.h / 2 - 192, 512, 384];
    let [x, y, w, h] = rect;
    let cpu = doc
        .detail_cache
        .render_window(&doc.source, &history, rect)
        .unwrap();
    let (_device, core) = crate::library_viewport::offscreen_core().unwrap();
    let mut prepared = native_gpu::PreparedGpu::rebuild(core).unwrap();
    let gpu = doc
        .gpu_cache
        .render_window(
            &mut prepared.pipe,
            &doc.source,
            &history,
            rect,
            Default::default(),
        )
        .unwrap();
    let mut worst = [0f32; 2];
    let crop = image::RgbImage::from_fn(w, h, |i, j| {
        let a = ((i + x + (j + y) * full.w) * 4) as usize;
        let b = ((i + j * w) * 4) as usize;
        image::Rgb(std::array::from_fn(|c| {
            let value = full.data[a + c];
            for (k, tile) in [&cpu.data, &gpu.data].iter().enumerate() {
                worst[k] = worst[k].max((value - tile[b + c]).abs());
            }
            (value.max(0.).powf(1. / 2.2) * 255.) as u8
        }))
    });
    eprintln!("{}x{} vs CPU/GPU windows {worst:?}", full.w, full.h);
    if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        crop.save(std::path::PathBuf::from(dir).join(format!(
            "crop-{}.png",
            path.extension().unwrap().to_string_lossy()
        )))
        .unwrap();
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
    assert!(worst.iter().all(|&v| v <= 1e-5));
    drop(full);
    let whole = doc.full(&state).unwrap().linear();
    let mut hybrid = Hybrid::new();
    for (shared, loupe) in [(false, true), (true, true), (false, false), (true, false)] {
        let view = DetailView {
            scale: 1.,
            stage: [456., 330.],
            loupe: loupe.then_some([0.51, 0.43]),
            center: [0.5; 2],
            zooming: false, live: false,
        };
        let (photo, region, texture) = doc
            .develop_view(
                &mut hybrid,
                shared.then_some(&mut prepared),
                &state,
                view,
                &EncodeLut::new(),
            )
            .unwrap();
        assert_eq!(texture.is_some(), shared);
        let r = region.expect("Loupe ROI");
        assert_eq!(r.extent, [whole.w, whole.h]);
        let tile = photo.linear();
        let x = (r.norm[0] * whole.w as f32).round() as usize;
        let y = (r.norm[1] * whole.h as f32).round() as usize;
        let mut delta = 0f32;
        for (j, row) in tile.data.chunks_exact(tile.w as usize * 4).enumerate() {
            let offset = ((j + y) * whole.w as usize + x) * 4;
            for (a, b) in row.iter().zip(&whole.data[offset..]) {
                delta = delta.max((a - b).abs());
            }
        }
        eprintln!("Loupe={loupe} shared={shared} vs full {delta:e}");
        assert!(delta <= 1e-5);
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn ashift_straighten_sweep() {
    use crate::worker::geometry::{line_warp, straighten};
    let scratch = crate::test_support::scratch("line");
    let path = scratch.path().join("line.jpg");
    image::RgbImage::new(801, 603).save(&path).unwrap();
    let doc = Document::open(&path).unwrap();
    let mut worst = 0_f32;
    for turn in 0..4 {
        for mirror in [false, true] {
            for target in [-19., -6., 8., 21.] {
                for v in [-43., 35.] {
                    for upright in [false, true] {
                        let mut edit = doc.baseline.geometry();
                        edit.quarter_turns = turn;
                        edit.mirror = mirror;
                        edit.angle = target;
                        edit.vertical = v;
                        edit.horizontal = -27.;
                        edit.shear = 21.;
                        let desired = line_warp(&doc.source, edit).unwrap();
                        let out = desired.output();
                        let (x, y) = (out.width as f32 * 0.5, out.height as f32 * 0.5);
                        let mut original = if upright {
                            [[x, y - 96.], [x, y + 96.]]
                        } else {
                            [[x - 128., y], [x + 128., y]]
                        };
                        desired.distort_backtransform(&mut original);
                        edit.angle = 2.;
                        let current = line_warp(&doc.source, edit).unwrap();
                        let mut line = original;
                        current.distort_transform(&mut line);
                        for p in &mut line {
                            p[0] /= current.output().width as f32;
                            p[1] /= current.output().height as f32;
                            if mirror {
                                p[0] = 1. - p[0];
                            }
                            for _ in 0..turn {
                                *p = [1. - p[1], p[0]];
                            }
                        }
                        edit.angle = straighten(&doc.source, edit, line).unwrap();
                        line_warp(&doc.source, edit)
                            .unwrap()
                            .distort_transform(&mut original);
                        let [a, b] = original;
                        let (dx, dy) = ((a[0] - b[0]).abs(), (a[1] - b[1]).abs());
                        let error = if upright { dx.atan2(dy) } else { dy.atan2(dx) }.to_degrees();
                        assert!(error < 0.05, "{edit:?} target {target} error {error}");
                        worst = worst.max(error);
                    }
                }
            }
        }
    }
    eprintln!("straighten worst {worst}");
}

#[test]
fn ashift_jpeg_crop_and_registration() {
    use lx_semantic::{
        geometry::Aspect,
        masks::{AiKind, Component, Layer, Raster, Source},
    };
    let scratch = crate::test_support::scratch("ashift");
    let path = scratch.path().join("flat.jpg");
    image::RgbImage::from_pixel(385, 289, image::Rgb([162, 151, 140]))
        .save(&path)
        .unwrap();
    let hash = lx_library::hash_file(&path).unwrap();
    let doc = Document::open(&path).unwrap();
    let mut state = doc.baseline.clone();
    let mut layer = Layer::new(1);
    layer.components.push(Component::new(Source::Circle {
        center: [0.38, 0.44],
        radius: 0.12,
        feather: 0.01,
    }));
    let mut ai = Layer::new(2);
    ai.components.push(Component::new(Source::Ai {
        kind: AiKind::Subject,
        map: Raster {
            width: 385,
            height: 289,
            values: (0..385 * 289)
                .map(|i| if i % 385 < 192 { 65535u16 } else { 0 })
                .collect::<Vec<_>>()
                .into(),
        },
        depth: Default::default(),
    }));
    let mut brush = Layer::new(3);
    brush.components.push(Component::new(Source::Geometry {
        shape: lx_mask::Shape::Brush {
            strokes: vec![lx_mask::Stroke {
                points: vec![[0.35, 0.44], [0.41, 0.44]],
                radius: 0.09,
                feather: 0.2,
                ..Default::default()
            }],
        },
    }));
    let mut gradient = Layer::new(4);
    gradient.components.push(Component::new(Source::Geometry {
        shape: lx_mask::Shape::Linear {
            from: [0.3, 0.34],
            to: [0.6, 0.64],
        },
    }));
    state.mask_layers = vec![layer, ai, brush, gradient];
    let plain = crate::worker::pick_registration(&doc.source, &doc.baseline).unwrap();
    for angle in [-32., 9.5, 45., 0.] {
        for turn in 0..4 {
            for mirror in [false, true] {
                let mut e = state.geometry();
                e.angle = angle;
                e.vertical = 24.;
                e.horizontal = -13.;
                e.shear = 8.;
                e.quarter_turns = turn;
                e.mirror = mirror;
                e.aspect = Aspect::Square;
                if angle == 0. {
                    e.vertical = 0.;
                    e.horizontal = 0.;
                    e.shear = 0.;
                    e.crop = [0.14, 0.12, 0.84, 0.88];
                    e.aspect = Aspect::Free;
                } else {
                    e.crop = lx_semantic::geometry::Edit::FULL;
                }
                state.set_geometry(e);
                let h = Document::render_history(&doc.source, &doc.history, &state, false).unwrap();
                let img = raw_prefix::render_stock(&doc.source, &h, None).unwrap();
                if angle == 0. {
                    assert!(img.w.max(img.h) < 320);
                } else {
                    assert!(img.w.abs_diff(img.h) <= 2, "{e:?} {}x{}", img.w, img.h);
                }
                assert!(img.data.chunks_exact(4).all(|p| p[0] > 0.01), "{e:?}");
                let mapped = super::super::geometry::projected(&doc.source, &state, &img).unwrap();
                let reg = crate::masks::native::Registration::new(&doc.source, &h).unwrap();
                let mut cov = crate::masks::Coverage::new(&img);
                let drawn = cov.layer(&mapped.mask_layers, 1).unwrap();
                let ai = cov.layer(&mapped.mask_layers, 2).unwrap();
                let brush = cov.layer(&mapped.mask_layers, 3).unwrap();
                let gradient = cov.layer(&mapped.mask_layers, 4).unwrap();
                let mut covered = 0;
                for y in (2..img.h).step_by(7) {
                    for x in (2..img.w).step_by(7) {
                        let point = [x as f32 / img.w as f32, y as f32 / img.h as f32];
                        let [u, v] = reg.original(point, doc.source.metadata.orientation);
                        let i = (y * img.w + x) as usize;
                        let expected = plain.point([u, v]);
                        let picked = reg.point(point);
                        assert!(
                            (picked[0] - expected[0]).abs() < 1e-5
                                && (picked[1] - expected[1]).abs() < 1e-5
                        );
                        if (u - 0.38).hypot(v - 0.44) < 0.04 {
                            assert!(brush[i] > 0.9);
                        }
                        if (u - 0.38).hypot(v - 0.44) > 0.16 {
                            assert!(brush[i] < 0.1);
                        }
                        if u + v < 0.63 {
                            assert!(gradient[i] > 0.95);
                        }
                        if u + v > 1.25 {
                            assert!(gradient[i] < 0.05);
                        }
                        if (u - 0.5).abs() > 0.025 {
                            assert_eq!(ai[i] > 0.5, u < 0.5, "{e:?} {point:?} {u} {v}");
                        }
                        let d = ((u - 0.38) * 385.).hypot((v - 0.44) * 289.);
                        if d < 24. {
                            assert!(drawn[i] > 0.9);
                            covered += 1;
                        }
                        if d > 46. {
                            assert!(drawn[i] < 0.1);
                        }
                    }
                }
                assert!(covered > 0);
            }
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

#[test]
fn ashift_transfer_thumbnail_print_and_jpeg() {
    use crate::{export, print};
    use lx_semantic::transfer_selection::{SettingKind, TransferSelection, catalog};
    if crate::test_support::run_isolated_with(|cmd| {
        cmd.env("LX_GPU", "off");
    }) {
        return;
    }
    let dir = crate::test_support::scratch("geometry-output");
    let first = dir.path().join("first.png");
    let second = dir.path().join("second.png");
    image::RgbImage::new(345, 233).save(&first).unwrap();
    image::RgbImage::from_fn(333, 471, |x, y| {
        image::Rgb(if x < 130 && y < 240 {
            [222, 41, 30]
        } else {
            [34, 100, 136]
        })
    })
    .save(&second)
    .unwrap();
    let hashes = [&first, &second].map(|p| lx_library::hash_file(p).unwrap());
    let mut source = Document::open(&first).unwrap().baseline;
    source.set_geometry(lx_semantic::geometry::Edit {
        angle: 12.,
        vertical: 18.,
        ..Default::default()
    });
    let mut doc = Document::open(&second).unwrap();
    let mut open = doc.baseline.clone();
    open.set_geometry(lx_semantic::geometry::Edit {
        angle: 22.,
        keep_inside: false,
        ..Default::default()
    });
    let analysis = doc.auto_image(&open).unwrap();
    let (width, height) = doc.extent();
    let full = doc
        .render_linear(&open, Some(crate::light_auto::analysis_fit(width, height)))
        .unwrap();
    let map = crate::worker::pick_registration(&doc.source, &open).unwrap();
    let count = (0..full.w * full.h)
        .filter(|&i| {
            map.visible([
                ((i % full.w) as f32 + 0.5) / full.w as f32,
                ((i / full.w) as f32 + 0.5) / full.h as f32,
            ])
        })
        .count();
    assert_eq!(analysis.data.len(), count * 4);
    assert!(analysis.data.len() < full.data.len());
    assert!(analysis.data.len() > full.data.len() / 3);
    let mut copied = doc.baseline.clone();
    let mut selection = TransferSelection::empty();
    selection.set(
        catalog()
            .iter()
            .position(|d| matches!(d.kind, SettingKind::Angle))
            .unwrap(),
        true,
    );
    copied.transfer_from(&source, selection, None);
    assert_eq!(copied.geometry().angle, 12.);
    assert_eq!(copied.geometry().vertical, 0.);
    let mut direct = doc.baseline.clone();
    direct.set_geometry(lx_semantic::geometry::Edit {
        angle: 12.,
        ..Default::default()
    });
    let before = doc.full(&doc.baseline.clone()).unwrap().linear();
    let after = doc.full(&copied).unwrap().linear();
    assert_ne!((before.w, before.h), (after.w, after.h));
    assert_eq!(after.data, doc.full(&direct).unwrap().linear().data);
    assert_eq!(
        before.data,
        doc.full(&doc.baseline.clone()).unwrap().linear().data
    );
    let thumb =
        crate::worker::edited_thumbnail(&second, 199, &copied, &Default::default()).unwrap();
    assert!(thumb.width() < thumb.height() && thumb.height() <= 199);
    let thumb_ref =
        crate::worker::edited_thumbnail(&second, 199, &direct, &Default::default()).unwrap();
    assert_eq!(thumb.as_raw(), thumb_ref.as_raw());
    let sheet = print::Settings {
        dpi: 72,
        ..Default::default()
    };
    let frame = crate::worker::print_frame(&second, Some(&copied)).unwrap();
    assert_eq!((frame.w, frame.h), (after.w, after.h));
    let page = print::render_sheet(&sheet, std::iter::once(Ok(frame)), true, None).unwrap();
    assert!(
        page.pixels
            .chunks_exact(3)
            .any(|p| p[0].saturating_sub(p[1]) > 50)
    );
    let settings = export::Settings {
        destination: dir.path().join("out"),
        ..Default::default()
    };
    let (pixels, icc) = doc.export_file(Some(&copied), &settings, None).unwrap();
    let path = export::publish_samples(
        pixels.samples(),
        &icc,
        &settings,
        &Default::default(),
        &second,
        1,
        &Default::default(),
    )
    .unwrap();
    let jpeg = image::open(path).unwrap().into_rgb8();
    assert_eq!(jpeg.dimensions(), (after.w, after.h));
    assert!(jpeg.pixels().any(|p| p[0].saturating_sub(p[1]) > 80));
    assert_eq!(
        hashes,
        [&first, &second].map(|p| lx_library::hash_file(p).unwrap())
    );
}
