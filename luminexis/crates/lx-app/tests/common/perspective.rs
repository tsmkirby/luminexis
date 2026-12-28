use super::{Headless, ready, shot, test_support};
use slint::Model;
use std::time::Instant;

fn wait_fit(h: &mut Headless) {
    h.wait(test_support::COMPLETION, |h| !h.ctrl.perspective_pending())
        .unwrap();
    ready(h);
}
fn button(h: &mut Headless, offset: f32, y: f32) {
    let x = h.ui.get_stage_left() + h.ui.get_loupe_stage_w() - offset;
    let y = h.ui.get_stage_top() + y;
    h.pointer_down(x, y);
    h.pointer_up(x, y);
    h.repaint();
}
fn drag(h: &mut Headless, a: [f32; 2], b: [f32; 2]) {
    let p = |[x, y]: [f32; 2]| {
        (
            h.ui.get_photo_x() + x * h.ui.get_photo_w(),
            h.ui.get_photo_y() + y * h.ui.get_photo_h(),
        )
    };
    let (a, b) = (p(a), p(b));
    h.pointer_down(a.0, a.1);
    h.pointer_move(b.0, b.1);
    h.pointer_up(b.0, b.1);
    wait_fit(h);
}
#[test]
fn perspective_tools() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let tmp = test_support::scratch("structure");
    let path = tmp.path().join("building.png");
    image::RgbImage::from_fn(901, 601, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let bright = (x + y / 20) % 120 < 8 || (y - x / 20) % 94 < 7;
        image::Rgb([if bright { 205 } else { 42 }; 3])
    })
    .save(&path)
    .unwrap();
    let blank = tmp.path().join("blank.png");
    image::RgbImage::from_pixel(455, 303, image::Rgb([29; 3]))
        .save(&blank)
        .unwrap();
    let blank_hash = lx_library::hash_file(&blank).unwrap();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&path, test_support::COMPLETION).unwrap();
    h.ui.invoke_geometry_toggle();
    ready(&mut h);
    shot(&mut h, "guides-start");
    button(&mut h, 165., 282.);
    wait_fit(&mut h);
    let level = h.ctrl.state().geometry();
    println!("level {level:?}");
    assert!((level.angle - 2.8624).abs() < 0.1);
    assert_eq!((level.horizontal, level.vertical), (0., 0.));
    h.ctrl.undo();
    ready(&mut h);
    button(&mut h, 85., 282.);
    assert!(h.ui.get_perspective_open());
    shot(&mut h, "guides-open");
    button(&mut h, 272., 313.);
    wait_fit(&mut h);
    let auto = h.ctrl.state().geometry();
    println!("auto {auto:?}");
    assert!((auto.angle - 2.8624).abs() < 0.3);
    h.ui.invoke_geometry_reset();
    ready(&mut h);
    for (mode, x) in [(1, 218.), (2, 142.), (3, 60.)] {
        button(&mut h, x, 313.);
        assert_eq!(h.ui.get_guide_mode(), mode);
        let v = [([0.22, 0.15], [0.18, 0.84]), ([0.76, 0.15], [0.82, 0.84])];
        let hor = [([0.22, 0.15], [0.76, 0.18]), ([0.18, 0.84], [0.82, 0.82])];
        let lines = match mode {
            1 => v.to_vec(),
            2 => hor.to_vec(),
            _ => vec![
                v[0],
                v[1],
                ([0.32, 0.16], [0.66, 0.17]),
                ([0.3, 0.84], [0.7, 0.82]),
            ],
        };
        for (i, &(start, end)) in lines.iter().enumerate() {
            drag(&mut h, start, end);
            assert_eq!(
                h.ctrl.state().perspective_guides().len(),
                i + 1,
                "mode {mode} {}",
                h.ui.get_cmd_status()
            );
        }
        let saved = h.ctrl.state();
        assert!(saved.geometry().warped());
        shot(&mut h, &format!("guides-{mode}"));
        let first = h.ui.get_guide_lines().row_data(0).unwrap();
        drag(
            &mut h,
            [first.ax, first.ay],
            [first.ax + 0.012, first.ay + 0.009],
        );
        assert_ne!(
            h.ctrl.state().perspective_guides()[0],
            saved.perspective_guides()[0]
        );
        assert_ne!(h.ctrl.state().geometry(), saved.geometry());
        h.ctrl.undo();
        ready(&mut h);
        assert_eq!(
            h.ctrl.state().perspective_guides(),
            saved.perspective_guides()
        );
        h.key_special(slint::platform::Key::Delete, true);
        h.key_special(slint::platform::Key::Delete, false);
        wait_fit(&mut h);
        assert_eq!(h.ctrl.state().perspective_guides().len(), lines.len() - 1);
        h.ctrl.undo();
        ready(&mut h);
        assert_eq!(
            h.ctrl.state().perspective_guides(),
            saved.perspective_guides()
        );
        {
            use slint::{
                ComponentHandle,
                platform::{PointerEventButton, WindowEvent},
            };
            let line = h.ui.get_guide_lines().row_data(0).unwrap();
            let position = slint::LogicalPosition::new(
                h.ui.get_photo_x() + h.ui.get_photo_w() * (line.ax + line.bx) * 0.5,
                h.ui.get_photo_y() + h.ui.get_photo_h() * (line.ay + line.by) * 0.5,
            );
            let button = PointerEventButton::Right;
            h.ui.window()
                .dispatch_event(WindowEvent::PointerPressed { position, button });
            h.ui.window()
                .dispatch_event(WindowEvent::PointerReleased { position, button });
            wait_fit(&mut h);
            assert_eq!(h.ctrl.state().perspective_guides().len(), lines.len() - 1);
            h.ctrl.undo();
            ready(&mut h);
            h.ui.invoke_geometry_tool(6);
            wait_fit(&mut h);
            assert!(h.ctrl.state().perspective_guides().is_empty());
            h.ctrl.undo();
            ready(&mut h);
        }
        h.ui.invoke_geometry_orientation(1);
        ready(&mut h);
        assert_eq!(
            h.ctrl.state().perspective_guides(),
            saved.perspective_guides()
        );
        h.key_special(slint::platform::Key::Escape, true);
        h.key_special(slint::platform::Key::Escape, false);
        assert_eq!(h.ui.get_guide_mode(), 0);
        assert!(h.ui.get_geometry_open());
        h.ctrl.flush_history().unwrap();
        h.load_and_wait(&blank, test_support::COMPLETION).unwrap();
        h.ui.invoke_geometry_toggle();
        ready(&mut h);
        let untouched = h.ctrl.state();
        h.ui.invoke_geometry_tool(5);
        wait_fit(&mut h);
        assert_eq!(h.ctrl.state(), untouched);
        assert_eq!(
            h.ui.get_cmd_status(),
            "No clear lines found. Draw them instead."
        );
        assert_eq!(blank_hash, lx_library::hash_file(&blank).unwrap());
        h.load_and_wait(&path, test_support::COMPLETION).unwrap();
        ready(&mut h);
        assert_eq!(
            h.ctrl.state().perspective_guides(),
            saved.perspective_guides()
        );
        h.ui.invoke_geometry_toggle();
        h.ui.invoke_geometry_reset();
        ready(&mut h);
        assert!(h.ui.get_geometry_open());
        if !h.ui.get_perspective_open() {
            button(&mut h, 85., 282.);
        }
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

fn thumbnail(h: &Headless) -> image::RgbImage {
    let f = h.ctrl.last_float().unwrap();
    let src = image::RgbImage::from_fn(f.w, f.h, |x, y| {
        let i = ((y * f.w + x) * 4) as usize;
        image::Rgb(std::array::from_fn(|c| {
            let v = f.data[i + c].clamp(0., 1.);
            let v = if v < 0.0031308 {
                12.92 * v
            } else {
                1.055 * v.powf(1. / 2.4) - 0.055
            };
            (v * 255.).round() as u8
        }))
    });
    image::imageops::thumbnail(&src, 1000, (1000 * f.h / f.w).max(1))
}

/// Supply a manifest of index, SHA-256 and path. The scratch copy is the only
/// photo opened by the app. Run explicitly on the workstation corpus.
#[test]
#[ignore = "requires LX_STRUCTURE_INPUT and LX_PANEL_SHOTS"]
fn corpus_structure() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let output = std::path::PathBuf::from(std::env::var_os("LX_PANEL_SHOTS").unwrap());
    std::fs::create_dir_all(&output).unwrap();
    let mut h = Headless::new().unwrap();
    for row in std::fs::read_to_string(std::env::var_os("LX_STRUCTURE_INPUT").unwrap())
        .unwrap()
        .lines()
    {
        let mut fields = row.splitn(3, ' ');
        let id = fields.next().unwrap();
        let _hash = fields.next().unwrap();
        let raw = super::common::CopiedRaw::new(fields.next().unwrap());
        if let Err(e) = h.load_and_wait(raw.path(), test_support::COMPLETION) {
            println!("{id} load failed {e}");
            continue;
        }
        ready(&mut h);
        let before = thumbnail(&h);
        h.ui.invoke_geometry_toggle();
        ready(&mut h);
        for mode in [4, 5] {
            if std::env::var_os("LX_NO_PAUSE").is_none() {
                std::thread::sleep(std::time::Duration::from_millis(700));
                ready(&mut h);
            }
            let start = Instant::now();
            h.ui.invoke_geometry_tool(mode);
            wait_fit(&mut h);
            println!(
                "photo {id} tool {mode} {:.2} ms {:?} {:?} {}",
                start.elapsed().as_secs_f64() * 1000.,
                h.ctrl.last_frame_px(),
                h.ctrl.state().geometry(),
                h.ui.get_cmd_status()
            );
            if mode == 4 {
                h.ui.invoke_geometry_reset();
                ready(&mut h);
            }
        }
        h.ui.invoke_geometry_toggle();
        ready(&mut h);
        let after = thumbnail(&h);
        let mut sheet = image::RgbImage::new(2000, before.height().max(after.height()));
        image::imageops::replace(&mut sheet, &before, 0, 0);
        image::imageops::replace(&mut sheet, &after, 1000, 0);
        sheet.save(output.join(format!("pair-{id}.png"))).unwrap();
        if id == "2" {
            h.ui.invoke_geometry_toggle();
            h.ui.invoke_geometry_reset();
            ready(&mut h);
            h.ui.invoke_geometry_tool(1);
            drag(&mut h, [0.22, 0.15], [0.18, 0.84]);
            drag(&mut h, [0.76, 0.15], [0.82, 0.84]);
            let first = h.ui.get_guide_lines().row_data(0).unwrap();
            let x = h.ui.get_photo_x() + first.ax * h.ui.get_photo_w();
            let y = h.ui.get_photo_y() + first.ay * h.ui.get_photo_h();
            h.pointer_down(x, y);
            for i in 1..=9 {
                let start = Instant::now();
                h.pointer_move(x + i as f32 * 1.3, y);
                wait_fit(&mut h);
                println!(
                    "drag {i} {:.2} ms {:?} angle {}",
                    start.elapsed().as_secs_f64() * 1000.,
                    h.ctrl.last_frame_px(),
                    h.ctrl.state().geometry().angle
                );
            }
            h.pointer_up(x + 11.7, y);
            wait_fit(&mut h);
            h.ui.invoke_geometry_toggle();
            ready(&mut h);
        }
    }
}

#[test]
fn dark_cropped_turns() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let tmp = test_support::scratch("dark-level");
    let path = tmp.path().join("portrait.png");
    image::RgbImage::from_fn(601, 901, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let bright = (x + y / 20) % 110 < 10 || (y - x / 20).rem_euclid(119) < 10;
        image::Rgb([if bright { 25 } else { 3 }; 3])
    })
    .save(&path)
    .unwrap();
    let hash = lx_library::hash_file(&path).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&path, test_support::COMPLETION).unwrap();
    h.ui.invoke_geometry_toggle();
    ready(&mut h);
    h.ui.invoke_geometry_pointer(0, 0, 0., 0.);
    h.ui.invoke_geometry_pointer(2, 0, 0.12, 0.16);
    ready(&mut h);
    for _ in 0..2 {
        for _ in 0..4 {
            let before = h.ctrl.state().geometry();
            assert_ne!(before.crop, lx_semantic::geometry::Edit::FULL);
            h.ui.invoke_geometry_tool(4);
            wait_fit(&mut h);
            let level = h.ctrl.state().geometry();
            assert!((level.angle - 2.8624).abs() < 0.1, "{level:?}");
            assert_eq!(
                level,
                lx_semantic::geometry::Edit {
                    angle: level.angle,
                    ..before
                }
            );
            h.ctrl.undo();
            ready(&mut h);
            assert_eq!(h.ctrl.state().geometry(), before);
            h.ui.invoke_geometry_orientation(1);
            ready(&mut h);
        }
        h.ui.invoke_geometry_orientation(2);
        ready(&mut h);
    }
    assert_eq!(hash, lx_library::hash_file(&path).unwrap());
}

/// A single clean horizon, which darktable's line selection drops, and a
/// facade whose level lines run to two different vanishing points.
#[test]
fn horizon_and_angled_facade() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let tmp = test_support::scratch("horizon");
    let sea = tmp.path().join("sea.png");
    image::RgbImage::from_fn(1200, 800, |x, y| {
        let d = y as f32 - 400. - (x as f32 - 600.) * 2f32.to_radians().tan();
        let v = 200. - 120. * (d + 0.5).clamp(0., 1.);
        image::Rgb([v as u8; 3])
    })
    .save(&sea)
    .unwrap();
    let house = tmp.path().join("house.png");
    image::RgbImage::from_fn(1200, 800, |x, y| {
        let (x, y) = (x as f32 - 600., y as f32 - 400.);
        // Converging uprights. The two walls fall away left and right.
        let u = x / (1. + y * 0.0002);
        let v = (y + 1500.) * (1. - x.abs() * 0.0002);
        let bright = u.rem_euclid(110.) < 12. || v.rem_euclid(90.) < 10.;
        image::Rgb([if bright { 210 } else { 40 }; 3])
    })
    .save(&house)
    .unwrap();
    let mut h = Headless::new().unwrap();
    for (path, tool) in [(&sea, 4), (&sea, 5), (&house, 5)] {
        h.load_and_wait(path, test_support::COMPLETION).unwrap();
        if !h.ui.get_geometry_open() {
            h.ui.invoke_geometry_toggle();
        }
        ready(&mut h);
        h.ui.invoke_geometry_reset();
        ready(&mut h);
        h.ui.invoke_geometry_tool(tool);
        wait_fit(&mut h);
        let e = h.ctrl.state().geometry();
        println!("{path:?} {tool} {e:?} {}", h.ui.get_cmd_status());
        if path == &sea {
            assert!((e.angle.abs() - 2.).abs() < 0.1, "{e:?}");
            assert_eq!([e.vertical, e.horizontal], [0.; 2]);
        } else {
            assert!(e.angle.abs() < 0.3 && e.vertical.abs() > 5., "{e:?}");
            assert_eq!(e.horizontal, 0., "{e:?}");
        }
    }
}

/// Offscreen frame completion, including the GPU presentation wait.
#[test]
#[ignore = "requires LX_STRUCTURE_45MP and a Vulkan device"]
fn gpu_structure() {
    use slint::{
        ComponentHandle,
        platform::{PointerEventButton, WindowEvent},
    };
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-vulkan")
            .env_remove("LX_GPU");
    }) {
        return;
    }
    let raw = super::common::CopiedRaw::new(&std::env::var("LX_STRUCTURE_45MP").unwrap());
    let h = lx_app::headless::GpuHeadless::new().unwrap();
    h.load_and_wait(raw.path(), test_support::COMPLETION)
        .unwrap();
    let settle = || {
        h.wait(test_support::COMPLETION, |h| {
            !h.ctrl.perspective_pending() && h.ctrl.settled()
        })
        .unwrap();
        h.repaint().unwrap();
        assert!(h.ctrl.last_frame_info().gpu);
    };
    h.ui.invoke_geometry_toggle();
    settle();
    for tool in [5, 4] {
        // Time to reach the button. LX_NO_PAUSE measures an instant press.
        if std::env::var_os("LX_NO_PAUSE").is_none() {
            std::thread::sleep(std::time::Duration::from_millis(700));
            settle();
        }
        let start = Instant::now();
        h.ui.invoke_geometry_tool(tool);
        settle();
        println!(
            "GPU tool {tool} {:.2} ms {:?} {:?}",
            start.elapsed().as_secs_f64() * 1000.,
            h.ctrl.last_frame_px(),
            h.ctrl.state().geometry()
        );
        h.ui.invoke_geometry_reset();
        settle();
    }
    h.ui.invoke_geometry_tool(1);
    let button = PointerEventButton::Left;
    let pos = |x, y| {
        slint::LogicalPosition::new(
            h.ui.get_photo_x() + x * h.ui.get_photo_w(),
            h.ui.get_photo_y() + y * h.ui.get_photo_h(),
        )
    };
    let event = |e| h.ui.window().dispatch_event(e);
    for (x, u) in [(0.22, 0.18), (0.76, 0.82)] {
        event(WindowEvent::PointerPressed {
            position: pos(x, 0.15),
            button,
        });
        event(WindowEvent::PointerMoved {
            position: pos(u, 0.84),
        });
        event(WindowEvent::PointerReleased {
            position: pos(u, 0.84),
            button,
        });
        settle();
    }
    assert_eq!(h.ctrl.state().perspective_guides().len(), 2);
    let line = h.ui.get_guide_lines().row_data(0).unwrap();
    let mut position = pos(line.ax, line.ay);
    event(WindowEvent::PointerPressed { position, button });
    for i in 1..=9 {
        position.x += 1.3;
        let start = Instant::now();
        event(WindowEvent::PointerMoved { position });
        settle();
        println!(
            "GPU drag {i} {:.2} ms {:?} angle {}",
            start.elapsed().as_secs_f64() * 1000.,
            h.ctrl.last_frame_px(),
            h.ctrl.state().geometry().angle
        );
    }
    event(WindowEvent::PointerReleased { position, button });
    settle();
}
