mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;
use lx_app::headless::Headless;
use slint::{
    ComponentHandle, Model,
    platform::{Key, WindowEvent},
};
use std::time::Instant;
use test_support::COMPLETION;

fn settled(h: &mut Headless) -> u64 {
    h.wait(COMPLETION, |h| h.ctrl.settled()).unwrap();
    h.repaint();
    h.ctrl.last_hash()
}
fn point(h: &Headless, x: f32, y: f32) -> [f32; 2] {
    [
        h.ui.get_photo_x() + h.ui.get_photo_w() * x,
        h.ui.get_photo_y() + h.ui.get_photo_h() * y,
    ]
}
fn drag(h: &Headless, [x, y]: [f32; 2], [u, v]: [f32; 2]) {
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_move(u, v);
    h.pointer_up(u, v);
}
fn toggle(h: &Headless) {
    h.key_special(Key::Shift, true);
    h.key("Q", true);
    h.key("Q", false);
    h.key_special(Key::Shift, false);
}
fn shot(h: &mut Headless, name: &str) {
    let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (w, height, scale) in [(1600, 900, 1.), (1920, 1080, 1.5), (1100, 640, 1.)] {
        h.ui.window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        h.resize(w, height);
        h.repaint();
        let frame = image::RgbImage::from_raw(w, height, h.render()).unwrap();
        frame
            .save(std::path::Path::new(&dir).join(format!("{name}-{w}.png")))
            .unwrap();
    }
    h.ui.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1. });
    h.resize(1600, 900);
    h.repaint();
}
fn cycle(h: &mut Headless, before: u64) -> u64 {
    let after = settled(h);
    assert_ne!(before, after);
    h.ctrl.undo();
    assert_eq!(settled(h), before);
    h.ctrl.redo();
    assert_eq!(settled(h), after);
    after
}
#[test]
fn repair_pointer_history() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let copy = common::CopiedRaw::new(
        std::env::var("LX_REPAIR_RAW").unwrap_or_else(|_| lx_app::DEFAULT_RAW.into()),
    );
    let store = std::path::PathBuf::from(std::env::var_os("LX_LIBRARY_STORE").unwrap());
    let folder = store.join("incoming");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("dust.lcp"),r#"<root Lens="Dust 50mm" Make="Synthetic" Model="Example" ProfileName="Test" FocalLength="50"><PerspectiveModel RadialDistortParam1="-0.1"/></root>"#).unwrap();
    let mut cat = lx_library::Catalogue::open(&store).unwrap();
    let scan = cat.scan_profile_paths(&[folder]);
    cat.import_discovered_profiles(&scan).unwrap();
    drop(cat);
    let mut h = Headless::new().unwrap();
    h.resize(1600, 900);
    h.load_and_wait(copy.path(), COMPLETION).unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    toggle(&h);
    h.repaint();
    assert!(ui.get_repairs_open());
    let plain = settled(&mut h);
    h.key("q", true);
    h.key("q", false);
    let range = ui.get_range_on();
    h.key("q", true);
    h.key("q", false);
    assert_ne!(range, ui.get_range_on());
    h.key("]", true);
    h.key("]", false);
    assert!(ui.get_repair_size() > 0.02);
    h.key("[", true);
    h.key("[", false);
    h.key_special(Key::Shift, true);
    h.key("]", true);
    h.key("]", false);
    assert!(ui.get_repair_feather() > 0.3);
    h.key("[", true);
    h.key("[", false);
    h.key_special(Key::Shift, false);
    h.repaint();
    let pt = point(&h, 0.45, 0.48);
    let t = Instant::now();
    drag(&h, pt, pt);
    h.wait(COMPLETION, |h| h.ctrl.state().retouch().patches.len() == 1)
        .unwrap();
    settled(&mut h);
    eprintln!("spot to frame {:?}", t.elapsed());
    let spot = cycle(&mut h, plain);
    shot(&mut h, "spot");
    settled(&mut h);
    let pt = point(&h, 0.45, 0.48);
    let source = ui.get_repair_marks().iter().find(|m| m.kind == 3).unwrap();
    let a = point(&h, source.ax, source.ay);
    drag(&h, a, [a[0] + 32., a[1] + 13.]);
    let moved = cycle(&mut h, spot);
    let offset = h.ctrl.state().retouch().patches[0].source;
    drag(&h, pt, [pt[0] + 32., pt[1] + 10.]);
    let mut previous = cycle(&mut h, moved);
    assert_eq!(offset, h.ctrl.state().retouch().patches[0].source);
    drag(&h, [1345., 344.], [1345., 344.]);
    assert!(ui.get_repair_selected() >= 0);
    h.wait(COMPLETION, |h| {
        h.ctrl.state().retouch().patches[0].source != offset
    })
    .unwrap();
    previous = cycle(&mut h, previous);
    for (x, y, dx) in [
        (1359., 201., 5.),
        (1403., 238., 45.),
        (1530., 275., -52.),
        (1372., 165., 0.),
    ] {
        let history = h.ctrl.history_len();
        drag(&h, [x, y], [x + dx, y]);
        assert_eq!(h.ctrl.history_len(), history + 1, "control at {y}");
        previous = cycle(&mut h, previous);
    }
    assert!(ui.get_repair_clone());
    let saved = h.ctrl.state().retouch().clone();
    h.ctrl.flush_history().unwrap();
    let second = lx_app::data_dir().join("second.jpg");
    image::RgbImage::from_pixel(480, 320, image::Rgb([175u8, 160, 140]))
        .save(&second)
        .unwrap();
    h.load_and_wait(&second, COMPLETION).unwrap();
    assert!(!ui.get_repairs_open());
    h.load_and_wait(copy.path(), COMPLETION).unwrap();
    assert_eq!(h.ctrl.state().retouch(), &saved);
    assert_eq!(settled(&mut h), previous);
    ui.invoke_focus_keys();
    toggle(&h);
    h.repaint();
    assert!(ui.get_repairs_open(), "shortcut after reopen");
    eprintln!(
        "selected {} pins {}",
        ui.get_repair_selected(),
        ui.get_repair_marks().row_count()
    );
    let pin = ui.get_repair_marks().iter().find(|m| m.kind == 1).unwrap();
    let pin = point(&h, pin.ax, pin.ay);
    drag(&h, pin, pin);
    assert_eq!(ui.get_repair_selected(), 0);
    let original = h.ctrl.state().retouch().clone();
    h.pointer_down(pin[0], pin[1]);
    h.pointer_move(pin[0] + 22., pin[1]);
    toggle(&h);
    h.pointer_up(pin[0] + 22., pin[1]);
    assert_eq!(h.ctrl.state().retouch(), &original);
    toggle(&h);
    settled(&mut h);
    drag(&h, [1550., 379.], [1550., 379.]);
    assert!(h.ctrl.state().retouch().patches.is_empty());
    assert_eq!(cycle(&mut h, previous), plain);
    h.ctrl.undo();
    assert_eq!(settled(&mut h), previous);
    let from = point(&h, 0.3, 0.6);
    drag(&h, from, point(&h, 0.49, 0.63));
    h.wait(COMPLETION, |h| h.ctrl.state().retouch().patches.len() == 2)
        .unwrap();
    let stroke = cycle(&mut h, previous);
    shot(&mut h, "stroke");
    settled(&mut h);
    h.pointer_move(1278., 306.);
    let before = h.render();
    drag(&h, [1278., 306.], [1278., 306.]);
    assert!(ui.get_show_spots());
    h.repaint();
    h.wait(COMPLETION, |h| h.ui.get_spots_image().size().width > 0)
        .unwrap();
    let contrast = h.render();
    let sample = |image: &[u8]| {
        image
            .chunks_exact(1600 * 3)
            .skip(220)
            .take(300)
            .flat_map(|row| row[350 * 3..800 * 3].iter().copied())
            .collect::<Vec<_>>()
    };
    assert_ne!(sample(&before), sample(&contrast));
    ui.set_show_spots(false);
    h.repaint();
    assert!(
        sample(&before) == sample(&h.render()),
        "canvas after Show spots"
    );
    ui.set_show_spots(true);
    h.repaint();
    h.wait(COMPLETION, |h| h.ui.get_spots_image().size().width > 0)
        .unwrap();
    shot(&mut h, "spots");
    ui.set_show_spots(false);
    assert_eq!(settled(&mut h), stroke);
    ui.invoke_focus_keys();
    h.key_special(Key::Delete, true);
    h.key_special(Key::Delete, false);
    assert_eq!(cycle(&mut h, stroke), previous);
    for i in 0..19 {
        let pt = point(
            &h,
            0.15 + 0.13 * (i % 6) as f32,
            0.2 + 0.15 * (i / 6) as f32,
        );
        drag(&h, pt, pt);
    }
    h.wait(COMPLETION, |h| h.ctrl.state().retouch().patches.len() == 20)
        .unwrap();
    let many = settled(&mut h);
    shot(&mut h, "pins");
    settled(&mut h);
    drag(&h, [1510., 343.], [1510., 343.]);
    assert!(h.ctrl.state().retouch().patches.is_empty());
    assert_eq!(cycle(&mut h, many), plain);
    shot(&mut h, "card");
    settled(&mut h);
    let pt = point(&h, 0.45, 0.48);
    drag(&h, pt, pt);
    h.ctrl.undo();
    h.pointer_down(pt[0], pt[1]);
    h.pointer_move(pt[0] + 18., pt[1]);
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    h.pointer_up(pt[0] + 18., pt[1]);
    assert!(!ui.get_repairs_open() && h.ctrl.state().retouch().patches.is_empty());
    toggle(&h);
    let exposure = lx_app::controller::control_index(lx_semantic::ControlId::Exposure);
    for (name, value) in [("light", 2.0), ("dark", -2.0)] {
        h.ctrl.control_commit(exposure, value);
        settled(&mut h);
        shot(&mut h, name);
    }
    // A slider moved while the source is searched must not lose the spot,
    // and a drag still going on must not be recorded half way.
    settled(&mut h);
    let ticking = |h: &Headless| {
        slint::platform::update_timers_and_animations();
        h.ctrl.state().retouch().patches.len() == 1
    };
    let pt = point(&h, 0.6, 0.55);
    for held in [false, true] {
        let steps = h.ctrl.history_len();
        drag(&h, pt, pt);
        if held {
            h.ctrl.control_live(exposure, 0.9);
            assert!(h.wait(std::time::Duration::from_secs(2), ticking).is_err());
            assert_eq!(h.ctrl.history_len(), steps);
        }
        h.ctrl.control_commit(exposure, 0.5 + f64::from(held));
        h.wait(COMPLETION, ticking).unwrap();
        settled(&mut h);
        assert_eq!(h.ctrl.history_len(), steps + 2);
        h.ctrl.undo();
        settled(&mut h);
        assert!(h.ctrl.state().retouch().patches.is_empty());
        h.ctrl.undo();
        settled(&mut h);
    }

    toggle(&h);
    h.wait(std::time::Duration::from_secs(5), |h| {
        h.ui.invoke_lens_choose_open();
        h.ui.global::<lx_app::LensChooseState>()
            .get_makers()
            .row_count()
            > 0
    })
    .unwrap();
    ui.invoke_lens_choose_open();
    let chooser = ui.global::<lx_app::LensChooseState>();
    chooser.invoke_pick_maker(0);
    chooser.invoke_confirm();
    settled(&mut h);
    assert!(h.ctrl.state().lens_profile.is_some());
    ui.invoke_geometry_toggle();
    settled(&mut h);
    ui.invoke_geometry_orientation(1);
    ui.invoke_geometry_orientation(2);
    ui.invoke_geometry_adjust(0, 7., true);
    ui.invoke_geometry_adjust(1, 11., true);
    ui.invoke_geometry_pointer(0, 0, 0., 0.);
    ui.invoke_geometry_pointer(2, 0, 0.08, 0.06);
    ui.invoke_geometry_toggle();
    let transformed = settled(&mut h);
    toggle(&h);
    h.repaint();
    let target = point(&h, 0.41, 0.43);
    drag(&h, target, target);
    h.wait(std::time::Duration::from_secs(20), |h| {
        h.ctrl.state().retouch().patches.len() == 1
    })
    .unwrap();
    assert_ne!(settled(&mut h), transformed);
    let mark = ui.get_repair_marks().iter().find(|m| m.kind == 2).unwrap();
    assert!(
        (mark.ax - 0.41).abs() * ui.get_photo_w() < 1.
            && (mark.ay - 0.43).abs() * ui.get_photo_h() < 1.
    );
    let pt = point(&h, 0.6, 0.6);
    drag(&h, pt, pt);
    h.load_and_wait(&second, COMPLETION).unwrap();
    settled(&mut h);
    assert!(h.ctrl.state().retouch().patches.is_empty());
}

#[test]
fn dust_under_geometry_and_display_only_export() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let path = lx_app::data_dir().join("dust.jpg");
    image::RgbImage::from_fn(800, 600, |x, y| {
        let v = if x.abs_diff(362).pow(2) + y.abs_diff(245).pow(2) <= 25 {
            15
        } else {
            195
        };
        image::Rgb([v, v, v])
    })
    .save(&path)
    .unwrap();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut h = Headless::new_at(1600, 900).unwrap();
    h.load_and_wait(&path, COMPLETION).unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    ui.invoke_geometry_toggle();
    settled(&mut h);
    ui.invoke_geometry_orientation(1);
    ui.invoke_geometry_orientation(2);
    ui.invoke_geometry_adjust(0, 7., true);
    ui.invoke_geometry_adjust(1, 11., true);
    ui.invoke_geometry_pointer(0, 0, 0., 0.);
    ui.invoke_geometry_pointer(2, 0, 0.08, 0.06);
    ui.invoke_geometry_toggle();
    settled(&mut h);
    toggle(&h);
    h.repaint();
    let frame = h.ctrl.last_float().unwrap();
    let (w, height) = (frame.w as usize, frame.h as usize);
    let get = |f: &lx_core::ImageF32, x: usize, y: usize| f.data[(y * w + x) * f.channels as usize];
    let (mut sx, mut sy, mut count) = (0, 0, 0);
    let bg = get(&frame, w / 2, height / 2);
    for y in height / 4..3 * height / 4 {
        for x in w / 4..3 * w / 4 {
            if get(&frame, x, y) < bg * 0.35 {
                sx += x;
                sy += y;
                count += 1;
            }
        }
    }
    assert!(count > 0);
    let (x, y) = (sx / count, sy / count);
    let pt = point(
        &h,
        (x as f32 + 0.5) / w as f32,
        (y as f32 + 0.5) / height as f32,
    );
    drag(&h, pt, pt);
    h.wait(std::time::Duration::from_secs(20), |h| {
        !h.ctrl.state().retouch().patches.is_empty()
    })
    .unwrap();
    settled(&mut h);
    let corrected = h.ctrl.last_float().unwrap();
    assert!(get(&corrected, x, y) > bg * 0.85);
    let worker = lx_app::worker::Worker::spawn_offscreen(lx_app::default_paths());
    let controller = h.ctrl.clone();
    let export = || {
        let (reply, rx) = std::sync::mpsc::channel();
        worker
            .tx
            .send(lx_app::worker::Req::ExportFrame {
                path: path.clone(),
                state: Some(Box::new(controller.state())),
                settings: Box::default(),
                reply,
            })
            .unwrap();
        rx.recv_timeout(COMPLETION).unwrap().unwrap().0.data
    };
    let normal = export();
    ui.set_show_spots(true);
    h.repaint();
    assert_eq!(normal, export());
    toggle(&h);
    assert!(!ui.get_show_spots());
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

/// Run alone with LX_REPAIR_RAW and LX_TEST_RENDER_ENGINE=native-vulkan
/// (or native-cpu). Slint, the controller, search and presentation are timed.
#[test]
#[ignore = "Offscreen interactive benchmark on an idle machine"]
fn repair_pointer_bench() {
    use lx_app::headless::GpuHeadless;
    use slint::{LogicalPosition, platform::PointerEventButton};
    if test_support::run_isolated() {
        return;
    }
    let copy = common::CopiedRaw::new(std::env::var_os("LX_REPAIR_RAW").unwrap());
    let h = GpuHeadless::new().unwrap();
    h.load_and_wait(copy.path(), COMPLETION).unwrap();
    let ui = &h.ui;
    ui.set_reduce_motion(true);
    let ready = || {
        h.wait(COMPLETION, |h| {
            h.ctrl.settled() && (!h.ui.get_zoomed() || h.ui.get_zoom_ready())
        })
        .unwrap();
        h.repaint().unwrap();
    };
    ready();
    ui.invoke_repair_action("toggle".into(), 0);
    ui.invoke_repair_value(0, 0.006, true);
    let event = |phase, x, y| {
        let position = LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        ui.window().dispatch_event(match phase {
            0 => WindowEvent::PointerPressed { position, button },
            1 => WindowEvent::PointerMoved { position },
            _ => WindowEvent::PointerReleased { position, button },
        });
    };
    let at = |x: f32, y: f32| {
        (
            ui.get_photo_x() + x * ui.get_photo_w(),
            ui.get_photo_y() + y * ui.get_photo_h(),
        )
    };
    let spot = |x, y, count| {
        let (x, y) = at(x, y);
        event(1, x, y);
        event(0, x, y);
        let t = Instant::now();
        event(2, x, y);
        h.wait(std::time::Duration::from_secs(15), |h| {
            h.ctrl.state().retouch().patches.len() == count
        })
        .unwrap();
        ready();
        t.elapsed()
    };
    for i in 0..49 {
        spot(
            0.37 + (i % 10) as f32 * 0.028,
            0.4 + (i / 10) as f32 * 0.045,
            i + 1,
        );
    }
    for zoom in [0., 1.] {
        ui.invoke_zoom_to(
            zoom,
            ui.get_loupe_stage_w() / 2.,
            ui.get_loupe_stage_h() / 2.,
        );
        ready();
        if zoom == 1. {
            assert!(ui.get_zoomed());
        }
        let elapsed = spot(0.5, 0.5, 50);
        eprintln!(
            "zoom {zoom} release to visible {elapsed:?} canvas {} x {}",
            ui.get_photo_w(),
            ui.get_photo_h()
        );
        // The same window with another control: what the tool itself costs.
        let exposure = lx_app::controller::control_index(lx_semantic::ControlId::Exposure);
        for open in [true, false] {
            if !open {
                ui.invoke_repair_action("toggle".into(), 0);
                ready();
            }
            let (mut frame, mut paint, mut seen) = (vec![], vec![], vec![]);
            for i in 0..60usize {
                let t = Instant::now();
                h.ctrl.control_live(exposure, 0.1 + (i % 2) as f64 * 0.1);
                if zoom == 1. {
                    h.wait(COMPLETION, |h| h.ui.get_zoom_ready()).unwrap();
                }
                seen.push(t.elapsed().as_secs_f64() * 1000.);
                h.wait(COMPLETION, |h| {
                    h.ctrl.settled() && (!h.ui.get_zoomed() || h.ui.get_zoom_ready())
                })
                .unwrap();
                frame.push(t.elapsed().as_secs_f64() * 1000.);
                h.repaint().unwrap();
                paint.push(t.elapsed().as_secs_f64() * 1000. - frame[i]);
            }
            frame.sort_by(f64::total_cmp);
            paint.sort_by(f64::total_cmp);
            seen.sort_by(f64::total_cmp);
            eprintln!(
                "zoom={zoom} exposure, tool open {open}: zoomed picture median={:.1} all settled {:.1} paint {:.1}",
                seen[30], frame[30], paint[30]
            );
        }
        h.ctrl.control_commit(exposure, 0.);
        ui.invoke_repair_action("toggle".into(), 0);
        ready();
        ui.invoke_repair_action("select".into(), 49);
        ready();
        for kind in [2, 3] {
            let m = ui
                .get_repair_marks()
                .iter()
                .find(|m| m.kind == kind)
                .unwrap();
            let (x, y) = at(m.ax, m.ay);
            event(1, x, y);
            event(0, x, y);
            assert_eq!(ui.get_repair_selected(), 49);
            let before = h.ctrl.state().retouch().clone();
            let mut times = vec![];
            let mut seen = vec![];
            for i in 0..120 {
                let start = Instant::now();
                event(1, x + if i % 2 == 0 { 2. } else { 4. }, y);
                if zoom == 1. {
                    h.wait(COMPLETION, |h| h.ui.get_zoom_ready()).unwrap();
                }
                seen.push(start.elapsed().as_secs_f64() * 1000.);
                ready();
                let ms = start.elapsed().as_secs_f64() * 1000.;
                if i % 10 == 0 {
                    eprintln!("zoom={zoom} handle={kind} step={i} {ms:.2} ms");
                }
                if i >= 20 {
                    times.push(ms);
                }
            }
            event(2, x + 4., y);
            ready();
            assert_ne!(h.ctrl.state().retouch(), &before);
            times.sort_by(f64::total_cmp);
            seen.sort_by(f64::total_cmp);
            eprintln!(
                "zoom={zoom} handle={kind} zoomed picture median={:.2}",
                seen[60]
            );
            eprintln!(
                "zoom={zoom} handle={kind} median={:.2} ms range={:.2}..{:.2}",
                times[50], times[0], times[99]
            );
        }
        ui.invoke_repair_action("delete".into(), 49);
        ready();
    }
}

/// Incremental replay reads isolated rectangles. A cold dense grid can share
/// a single read. Compare both and exercise GPU reuse across a middle edit.
#[test]
fn dense_repair_replay() {
    if test_support::run_isolated() {
        return;
    }
    use lx_pipe::raw_prefix::{NativeGpuSourceCache, StockCache, render_stock_cached};
    use lx_semantic::retouch::Patch;
    let raw = common::CopiedRaw::new(
        std::env::var("LX_REPAIR_RAW").unwrap_or_else(|_| lx_app::DEFAULT_RAW.into()),
    );
    let source = lx_pipe::raw_input::open(raw.path(), lx_par::threads()).unwrap();
    let mut history = source.history(Default::default()).unwrap();
    let mut incremental = StockCache::default();
    let mut cold = StockCache::default();
    let fit = Some([1237, 819]);
    render_stock_cached(&mut cold, &source, &history, fit).unwrap();
    let patch = |i: usize| Patch {
        id: i as u64 + 1,
        points: vec![[
            0.37 + (i % 10) as f32 * 0.028,
            0.27 + (i / 10) as f32 * 0.03,
        ]],
        source: Some([0.04, 0.008]),
        radius: 0.006,
        ..Default::default()
    };
    history.retouch.patches.push(patch(0));
    render_stock_cached(&mut incremental, &source, &history, fit).unwrap();
    history.retouch.patches.extend((1..50).map(patch));
    let reference = render_stock_cached(&mut incremental, &source, &history, fit).unwrap();
    let start = Instant::now();
    let grouped = render_stock_cached(&mut cold, &source, &history, fit).unwrap();
    eprintln!("dense Fit CPU {:?}", start.elapsed());
    let peak = |a: &[f32], b: &[f32]| {
        assert_eq!(a.len(), b.len());
        let max = a
            .iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        eprintln!("dense max {max}");
        assert!(max <= 1e-5);
    };
    peak(&reference.data, &grouped.data);
    let mut pipe = lx_pipe::gpu::GpuPipe::new().unwrap();
    let mut cache = NativeGpuSourceCache::default();
    let initial = cache
        .render_shared(&mut pipe, &source, &history, fit, None)
        .unwrap();
    history.retouch.patches[21].source = Some([-0.028, 0.03]);
    let moved = cache
        .render_shared(&mut pipe, &source, &history, fit, None)
        .unwrap();
    assert_ne!(initial.data, moved.data);
    let fresh = NativeGpuSourceCache::default()
        .render_shared(
            &mut lx_pipe::gpu::GpuPipe::new().unwrap(),
            &source,
            &history,
            fit,
            None,
        )
        .unwrap();
    peak(&fresh.data, &moved.data);
}

#[test]
#[ignore = "Software-only Fit pointer timings with LX_REPAIR_RAW"]
fn software_fit_pointer_bench() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let copy = common::CopiedRaw::new(std::env::var_os("LX_REPAIR_RAW").unwrap());
    let mut h = Headless::new_at(2880, 1620).unwrap();
    h.load_and_wait(copy.path(), COMPLETION).unwrap();
    h.ui.set_reduce_motion(true);
    toggle(&h);
    h.ui.invoke_repair_value(0, 0.006, true);
    settled(&mut h);
    for i in 0..50 {
        let [x, y] = point(
            &h,
            0.37 + 0.028 * (i % 10) as f32,
            0.4 + 0.045 * (i / 10) as f32,
        );
        h.pointer_move(x, y);
        h.pointer_down(x, y);
        let t = Instant::now();
        h.pointer_up(x, y);
        h.wait(std::time::Duration::from_secs(15), |h| {
            h.ctrl.state().retouch().patches.len() == i + 1 && h.ctrl.settled()
        })
        .unwrap();
        let to_frame = t.elapsed();
        h.repaint();
        if i == 0 || i == 49 {
            eprintln!(
                "release #{} frame {:?} paint {:?}",
                i + 1,
                to_frame,
                t.elapsed()
            );
        }
    }
    for kind in [2, 3] {
        let m =
            h.ui.get_repair_marks()
                .iter()
                .find(|m| m.kind == kind)
                .unwrap();
        let [x, y] = point(&h, m.ax, m.ay);
        h.pointer_move(x, y);
        h.pointer_down(x, y);
        assert_eq!(h.ui.get_repair_selected(), 49);
        let before = h.ctrl.state().retouch().clone();
        let mut times = Vec::new();
        for i in 0..120 {
            let start = Instant::now();
            h.pointer_move(x + if i % 2 == 0 { 2. } else { 4. }, y);
            h.wait(COMPLETION, |h| h.ctrl.settled()).unwrap();
            let ms = start.elapsed().as_secs_f64() * 1000.;
            h.repaint();
            if i % 10 == 0 {
                eprintln!("handle={kind} step={i} {ms:.2} ms");
            }
            if i >= 20 {
                times.push(ms);
            }
        }
        h.pointer_up(x + 4., y);
        settled(&mut h);
        assert_ne!(h.ctrl.state().retouch(), &before);
        times.sort_by(f64::total_cmp);
        eprintln!(
            "Fit size {:?} handle={kind} median={:.2} ms range={:.2}..{:.2}",
            h.ctrl.last_frame_px(),
            times[50],
            times[0],
            times[99]
        );
    }
}

#[test]
fn ai_repair_pointer_missing_model() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off")
            .env(
                "LX_MASK_MODELS",
                std::env::temp_dir().join(format!("lx-empty-models-{}", std::process::id())),
            );
    }) {
        return;
    }
    let mut h = Headless::new().unwrap();
    h.resize(1600, 900);
    let photo = lx_app::data_dir().join("repair-test.jpg");
    image::RgbImage::from_fn(960, 640, |x, y| image::Rgb([x as u8, y as u8, 120]))
        .save(&photo)
        .unwrap();
    let hash = lx_library::hash_file(&photo).unwrap();
    h.load_and_wait(&photo, COMPLETION).unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    toggle(&h);
    h.repaint();
    shot(&mut h, "methods");
    for (x, m) in [(1372., 1), (1450., 2), (1530., 3), (1450., 2)] {
        drag(&h, [x, 165.], [x, 165.]);
        h.repaint();
        assert_eq!(ui.get_repair_method(), m, "at {x}");
    }
    let at = point(&h, 0.5, 0.5);
    drag(&h, at, at);
    h.wait(COMPLETION, |_| ui.get_repair_failed()).unwrap();
    assert_eq!(h.ctrl.state().retouch().patches.len(), 1);
    assert!(!ui.get_repair_marks().iter().any(|m| m.kind == 3));
    assert!(
        ui.get_repair_note().contains("not installed"),
        "{}",
        ui.get_repair_note()
    );
    shot(&mut h, "missing");
    h.ctrl.undo();
    assert!(h.ctrl.state().retouch().patches.is_empty());
    assert_eq!(hash, lx_library::hash_file(&photo).unwrap());
}

#[test]
fn ai_repair_decline_undo_and_escape() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off")
            .env_remove("LX_MASK_MODELS");
    }) {
        return;
    }
    lx_ai::store::choose_user_folder(Some(lx_app::data_dir().join("empty")));
    let mut h = Headless::new_at(1600, 900).unwrap();
    let photo = lx_app::data_dir().join("consent.jpg");
    image::RgbImage::from_pixel(800, 600, image::Rgb([125u8, 126, 127]))
        .save(&photo)
        .unwrap();
    let hash = lx_library::hash_file(&photo).unwrap();
    h.load_and_wait(&photo, COMPLETION).unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    toggle(&h);
    h.repaint();
    drag(&h, [1450., 165.], [1450., 165.]);
    assert_eq!(ui.get_repair_method(), 2);
    let at = point(&h, 0.5, 0.5);
    let baseline = h.ctrl.history_len();
    drag(&h, at, at);
    h.wait(std::time::Duration::from_secs(10), |_| {
        !ui.get_repair_license().is_empty()
    })
    .unwrap();
    assert!(ui.get_repair_note().contains("MB"));
    assert!(h.ctrl.state().retouch().is_empty());
    shot(&mut h, "licence");
    drag(&h, [1420., 402.], [1420., 402.]);
    h.repaint();
    shot(&mut h, "expanded");
    ui.invoke_repair_action("decline".into(), 0);
    assert!(ui.get_repair_license().is_empty());
    drag(&h, at, at);
    h.ctrl.undo();
    assert!(h.ctrl.state().retouch().is_empty());
    drag(&h, at, at);
    h.key_special(Key::Escape, true);
    h.key_special(Key::Escape, false);
    h.repaint();
    assert!(!ui.get_repairs_open());
    assert_eq!(h.ctrl.history_len(), baseline);
    assert!(h.ctrl.state().retouch().is_empty());
    assert_eq!(hash, lx_library::hash_file(&photo).unwrap());
}
