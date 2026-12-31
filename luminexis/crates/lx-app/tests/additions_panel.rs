//! Real Slint pointer input on the offscreen platform only.
mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;
use lx_app::{MainWindow, headless::Headless};
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{PointerEventButton, WindowEvent},
};
use std::path::Path;

fn drag(ui: &MainWindow, x: f32, y: f32, dx: f32) {
    let button = PointerEventButton::Left;
    let position = LogicalPosition::new(x, y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerPressed { position, button });
    let position = LogicalPosition::new(x + dx, y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    ui.window()
        .dispatch_event(WindowEvent::PointerReleased { position, button });
}

fn settled(h: &mut Headless) -> u64 {
    h.wait(test_support::COMPLETION, |h| h.ctrl.settled())
        .unwrap();
    h.ctrl.last_hash()
}

#[test]
fn additions_panel_pixels() {
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let copy = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(copy.path(), test_support::COMPLETION)
        .unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    ui.set_profile_open(false);
    ui.set_light_open(false);
    ui.set_detail_open(true);
    h.resize(1920, 1080);
    h.repaint();
    h.scroll(1820., 950., -1500.);
    h.repaint();
    let before = settled(&mut h);
    eprintln!(
        "hot {} {} {}",
        ui.get_hot_x(),
        ui.get_hot_y(),
        ui.get_hot_width()
    );
    if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        let frame = image::RgbImage::from_raw(1920, 1080, h.render()).unwrap();
        image::imageops::crop_imm(&frame, 1540, 0, 380, 1080)
            .to_image()
            .save(Path::new(&dir).join("detail-start.png"))
            .unwrap();
    }
    assert_eq!(ui.get_hot_reason().as_str(), "");
    for (mode, x) in [(1, 0.46), (2, 0.85), (0, 0.1)] {
        drag(
            &ui,
            ui.get_hot_x() + x * ui.get_hot_width(),
            ui.get_hot_y() + 12.,
            0.,
        );
        h.repaint();
        assert_eq!(h.ctrl.state().hot_pixels(), mode);
        let pixels = settled(&mut h);
        if mode == 0 {
            assert_eq!(pixels, before);
        } else {
            let s = h.ctrl.state();
            let restored =
                lx_semantic::SemanticState::decode_edit(&s.encode_edit(None).unwrap(), None)
                    .unwrap();
            assert_eq!(restored.hot_pixels(), mode);
        }
    }
    h.ctrl.undo();
    assert_eq!(h.ctrl.state().hot_pixels(), 2);
    settled(&mut h);
    // Exercise each mapper through the panel model, using native field
    // names so reordering either fold cannot retarget the test.
    for (character, field, value) in [
        (
            lx_semantic::RenderingCharacter::AgX,
            "curve_contrast_around_pivot",
            2.1,
        ),
        (lx_semantic::RenderingCharacter::Filmic, "contrast", 1.8),
        (
            lx_semantic::RenderingCharacter::BaseCurve,
            "exposure_fusion",
            1.,
        ),
        (
            lx_semantic::RenderingCharacter::Sigmoid,
            "middle_grey_contrast",
            2.2,
        ),
    ] {
        h.ctrl.set_character(character);
        let baseline = settled(&mut h);
        let slot = character
            .params()
            .iter()
            .position(|p| p.field == field)
            .unwrap();
        let model = ui.get_rendering_rows();
        assert_eq!(model.row_count(), character.params().len());
        assert!(model.row_data(slot).unwrap().basic);
        ui.invoke_rendering_commit(slot as i32, value);
        assert_ne!(settled(&mut h), baseline, "{field}");
        ui.invoke_reset_character();
        assert_eq!(settled(&mut h), baseline, "reset {field}");
    }
    ui.set_detail_open(false);
    ui.set_optics_open(true);
    h.repaint();
    h.scroll(1820., 950., -1500.);
    h.repaint();
    drag(
        &ui,
        ui.get_defringe_x() + 10.,
        ui.get_defringe_y() + 12.,
        0.,
    );
    h.repaint();
    assert!(h.ctrl.state().defringe().active());
    let on = settled(&mut h);
    drag(
        &ui,
        ui.get_defringe_x() + 10.,
        ui.get_defringe_y() + 12.,
        0.,
    );
    h.repaint();
    assert!(!h.ctrl.state().defringe().active());
    assert_ne!(settled(&mut h), on);
    if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        ui.invoke_toggle_defringe(true);
        ui.set_defringe_more(true);
        for (panel, id, character) in [
            ("optics", 6, None), ("detail", 4, None), ("rendering", 3, None),
            ("agx", 3, Some(lx_semantic::RenderingCharacter::AgX)),
            ("filmic", 3, Some(lx_semantic::RenderingCharacter::Filmic)),
            ("base", 3, Some(lx_semantic::RenderingCharacter::BaseCurve)),
        ] {
            if let Some(character) = character {
                h.ctrl.set_character(character);
                settled(&mut h);
            }
            ui.set_detail_open(id == 4);
            ui.set_optics_open(id == 6);
            ui.set_rendering_open(id == 3);
            ui.set_advanced_open(true);
            for scale in [1., 1.5] {
                ui.window().dispatch_event(WindowEvent::ScaleFactorChanged {
                    scale_factor: scale,
                });
                ui.set_device_scale(scale);
                let (w, height) = ((1920. * scale) as u32, (1200. * scale) as u32);
                h.resize(w, height);
                h.repaint();
                h.scroll(1820., 950., 1500.);
                h.repaint();
                let top = ui.get_panel_handle_ys().row_data(id).unwrap();
                h.scroll(1820., 950., 120. - top);
                h.repaint();
                let frame = image::RgbImage::from_raw(w, height, h.render()).unwrap();
                let left = (1540. * scale) as u32;
                let top = ((ui.get_panel_handle_ys().row_data(id).unwrap() - 28.) * scale) as u32;
                image::imageops::crop_imm(&frame, left, top, w - left, height - top)
                    .to_image()
                    .save(Path::new(&dir).join(format!("{panel}-{}.png", (scale * 100.) as u32)))
                    .unwrap();
            }
        }
    }
}

#[test]
#[ignore = "Set LX_CA_PHOTO to a Bayer or X-Trans photo"]
fn real_hot_samples() {
    use lx_pipe::{raw_input, raw_prefix};
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let original = lx_library::hash_file(&path).unwrap();
    let source = raw_input::open(&path, 32).unwrap();
    let mut history = source.history(Default::default()).unwrap();
    let raw = raw_prefix::process(&source, &history, |_, _| {}).unwrap();
    let w = raw.width as usize;
    let h = raw.height as usize;
    history.add_module("hotpixels").unwrap();
    history.set_enabled("hotpixels", true).unwrap();
    let mut src = raw.pixels;
    let i = (h / 2) * w + w / 2;
    let data = std::sync::Arc::make_mut(&mut src);
    for y in -3..=3 {
        for x in -3..=5 {
            let k = (i as isize + y * w as isize + x) as usize;
            data[k] = data[k].min(0.002);
        }
    }
    data[i] = 0.035;
    data[i + 2] = 0.035;
    for (threshold, permissive) in [(0.05, 0.), (0.05, 1.), (0.02, 1.), (0.01, 1.)] {
        history
            .set_param("hotpixels", "threshold", threshold)
            .unwrap();
        history
            .set_param("hotpixels", "permissive", permissive)
            .unwrap();
        let mut dst = src.clone();
        raw_prefix::repair_hot_pixels(&history, &mut dst, raw.width, raw.xtrans, [0; 2]).unwrap();
        let count = src.iter().zip(dst.iter()).filter(|(a, b)| a != b).count();
        eprintln!(
            "{w}x{h} {threshold} {permissive} changed {count}, pair {} {}",
            dst[i],
            dst[i + 2]
        );
        if threshold == 0.02 {
            assert!(dst[i] < 0.035 && dst[i + 2] < 0.035);
            if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
                std::fs::create_dir_all(&dir).unwrap();
                for (name, plane) in [("before", &src), ("after", &dst)] {
                    let image = image::GrayImage::from_fn(248, 248, |x, y| {
                        let k = i + (y as usize / 8) * w + x as usize / 8 - 15 * w - 15;
                        image::Luma([(plane[k] * 6000.) as u8])
                    });
                    image
                        .save(Path::new(&dir).join(format!("hot-{w}-{name}.png")))
                        .unwrap();
                }
            }
        }
    }
    assert_eq!(original, lx_library::hash_file(&path).unwrap());
}

#[test]
fn structure_panel_pixels() {
    use lx_semantic::{
        ControlId::Structure,
        SemanticState,
        transfer_selection::{SettingKind, TransferSelection, catalog},
    };
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let source =
        std::env::var_os("LX_STRUCTURE_PHOTO").unwrap_or_else(|| lx_app::DEFAULT_RAW.into());
    let copy = common::CopiedRaw::new(source);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(copy.path(), test_support::COMPLETION)
        .unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    ui.set_profile_open(false);
    ui.set_light_open(true);
    h.resize(1920, 1200);
    h.repaint();
    h.scroll(1810., 900., 800. - ui.get_structure_slider_y());
    h.repaint();
    let before = settled(&mut h);
    let x = ui.get_structure_slider_x() + ui.get_structure_slider_w() * 0.5;
    let y = ui.get_structure_slider_y() + 14.;
    drag(&ui, x, y, ui.get_structure_slider_w() * 0.3);
    let value = h.ctrl.state().get(Structure);
    assert!(value > 0., "Structure at {x},{y}");
    let changed = settled(&mut h);
    assert_ne!(before, changed);
    let encoded = h.ctrl.state().encode_edit(None).unwrap();
    let loaded = SemanticState::decode_edit(&encoded, None).unwrap();
    assert_eq!(loaded.get(Structure), value);
    let mut target = SemanticState::default();
    let mut selection = TransferSelection::empty();
    let slot = catalog()
        .iter()
        .position(|d| d.kind == SettingKind::Control(Structure))
        .unwrap();
    assert!(!selection.get(slot));
    selection.set(slot, true);
    target.transfer_from(&loaded, selection, None);
    assert_eq!(target.get(Structure), value);
    h.ctrl.undo();
    assert_eq!(settled(&mut h), before);
    h.ctrl.redo();
    assert_eq!(settled(&mut h), changed);
    h.repaint();
    for _ in 0..2 {
        h.pointer_down(x, y);
        h.pointer_up(x, y);
    }
    assert_eq!(h.ctrl.state().get(Structure), 0.);
    assert_eq!(settled(&mut h), before);
    if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        for scale in [1., 1.5] {
            ui.window().dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
            ui.set_device_scale(scale);
            let (w, height) = ((1920. * scale) as u32, (1200. * scale) as u32);
            h.resize(w, height);
            for n in [-100, 0, 100] {
                h.ctrl
                    .control_commit(lx_app::controller::control_index(Structure), n as f64);
                settled(&mut h);
                let frame = image::RgbImage::from_raw(w, height, h.render()).unwrap();
                frame
                    .save(Path::new(&dir).join(format!(
                        "{}-{}-{n}.png",
                        if std::env::var_os("LX_STRUCTURE_PHOTO").is_some() {
                            "landscape"
                        } else {
                            "light"
                        },
                        (scale * 100.) as u32
                    )))
                    .unwrap();
            }
        }
    }
}

#[test]
fn wheel_pointer_constraints() {
    use slint::platform::Key;
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let copy = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(copy.path(), test_support::COMPLETION)
        .unwrap();
    h.wait(test_support::COMPLETION, |h| h.ui.get_instruments_ready())
        .unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    let handle = || ui.get_grade_handles().row_data(1).unwrap();
    for scale in [1., 1.5] {
        ui.window().dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
        ui.set_device_scale(scale);
        let (w, height) = ((1100. * scale) as u32, (640. * scale) as u32);
        h.resize(w, height);
        h.repaint();
        let before = settled(&mut h);
        let shot = |h: &mut Headless, name: &str| {
            if let Some(dir) = std::env::var_os("LX_PANEL_SHOTS") {
                std::fs::create_dir_all(&dir).unwrap();
                image::RgbImage::from_raw(w, height, h.render())
                    .unwrap()
                    .save(
                        Path::new(&dir).join(format!("wheel-{}-{name}.png", (scale * 100.) as u32)),
                    )
                    .unwrap();
            }
        };
        let (x, y) = (ui.get_wheel_x() + 122., ui.get_wheel_y() + 60.);
        let click = |h: &Headless, x, y| {
            h.pointer_move(x, y);
            h.pointer_down(x, y);
            h.pointer_up(x, y);
        };
        shot(&mut h, "small");
        click(&h, x, y);
        h.repaint();
        assert!(ui.get_wheel_large(), "dial at {x},{y}");
        let size = ui.get_large_size();
        let (left, top) = (ui.get_large_x(), ui.get_large_y());
        assert!(
            size > 244. && left >= 0. && top >= 0. && left + size <= 1100. && top + size <= 640.
        );
        shot(&mut h, "large");
        let (cx, cy, r) = (left + size / 2., top + size / 2., size / 2.44);
        h.pointer_move(cx, cy);
        h.pointer_down(cx, cy);
        h.key_special(Key::Shift, true);
        h.pointer_move(cx + 0.3 * r, cy - 0.4 * r);
        let hue = handle().degrees;
        assert!((hue - 36.8699).abs() < 0.01, "first direction {hue}");
        for i in 0..101 {
            h.pointer_move(cx + r * (0.3 + i as f32 / 200.), cy - r * 0.45);
            assert!((handle().degrees - hue).abs() < 0.01);
        }
        shot(&mut h, "shift");
        h.key_special(Key::Control, true);
        h.pointer_move(cx + 0.45 * r, cy - 0.35 * r);
        assert!((handle().degrees - hue).abs() < 0.01);
        h.key_special(Key::Shift, false);
        let strength = handle().strength;
        for i in 0..101 {
            h.pointer_move(
                cx + r * (0.45 - i as f32 / 150.),
                cy + r * (-0.35 + i as f32 / 200.),
            );
            assert!((handle().strength - strength).abs() < 0.0001);
        }
        assert!((handle().degrees - hue).abs() > 10.);
        shot(&mut h, "ctrl");
        h.key_special(Key::Control, false);
        let (ex, ey) = (cx + r * (0.45 - 100. / 150.), cy + r * 0.15);
        let locked = handle();
        h.pointer_move(ex + 0.01, ey);
        assert!((handle().strength - locked.strength).abs() < 0.001);
        h.pointer_up(ex + 0.01, ey);
        assert_ne!(settled(&mut h), before);
        h.ctrl.undo();
        assert_eq!(settled(&mut h), before);
        h.key_special(Key::Escape, true);
        h.key_special(Key::Escape, false);
        assert!(!ui.get_wheel_large());
        click(&h, x, y);
        h.repaint();
        assert!(ui.get_wheel_large());
        click(&h, 20., 150.);
        assert!(!ui.get_wheel_large());
        click(&h, x, y);
        h.repaint();
        click(&h, cx, cy - 0.65 * r);
        assert!(!ui.get_wheel_large());
    }
}

#[test]
fn mask_wheel_pointer_constraints() {
    use slint::platform::Key;
    if test_support::run_isolated_with(|cmd| {
        cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu")
            .env("LX_GPU", "off");
    }) {
        return;
    }
    let copy = common::CopiedRaw::new(lx_app::DEFAULT_RAW);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(copy.path(), test_support::COMPLETION)
        .unwrap();
    let ui = h.ui.clone_strong();
    ui.set_reduce_motion(true);
    h.resize(1100, 640);
    ui.set_masks_open(true);
    ui.invoke_mask_action("new".into(), 0);
    ui.invoke_mask_action("add".into(), 4);
    ui.invoke_mask_pointer(0, 0.5, 0.5);
    ui.invoke_mask_pointer(2, 0.73, 0.6);
    ui.invoke_mask_action("overlay".into(), 0);
    ui.invoke_mask_action("adjustments".into(), 4);
    let before = settled(&mut h);
    let handle = || ui.get_mask_grade_handles().row_data(1).unwrap();
    let global = h.ctrl.state().live_grade();
    ui.set_wheel_large(true);
    h.repaint();
    let r = ui.get_large_size() / 2.44;
    let x = ui.get_large_x() + ui.get_large_size() / 2.;
    let y = ui.get_large_y() + ui.get_large_size() / 2.;
    h.pointer_move(x, y);
    h.pointer_down(x, y);
    h.pointer_move(x + 0.3 * r, y - 0.25 * r);
    let hue = handle().degrees;
    h.key_special(Key::Shift, true);
    for n in 0..100 {
        h.pointer_move(x + r * 0.5, y - r * (0.15 + 0.003 * n as f32));
        assert!((handle().degrees - hue).abs() < 0.01);
    }
    h.key_special(Key::Shift, false);
    h.key_special(Key::Control, true);
    let strength = handle().strength;
    assert!(strength > 0.4, "mask strength {strength} hue {hue}");
    for n in 0..100 {
        h.pointer_move(x + r * (0.5 - 0.008 * n as f32), y - r * 0.45);
        assert!((handle().strength - strength).abs() < 0.0001);
    }
    h.pointer_up(x - r * 0.292, y - r * 0.45);
    h.key_special(Key::Control, false);
    assert_ne!(settled(&mut h), before);
    assert_eq!(global, h.ctrl.state().live_grade());
    h.ctrl.undo();
    assert_eq!(settled(&mut h), before);
}
