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
