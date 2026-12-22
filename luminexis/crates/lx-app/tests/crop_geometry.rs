//! Offscreen crop editing, orientation, and catalogue reopen.

mod common;
#[path = "../../../test-support/mod.rs"]
mod test_support;

use lx_app::{
    DEFAULT_RAW, ExportState,
    headless::{Headless, write_png},
};
use lx_core::ImageF32;
use lx_semantic::geometry::Edit;
use slint::{ComponentHandle, Model};
use std::{path::PathBuf, time::Instant};

fn ready(app: &mut Headless) {
    app.wait(test_support::COMPLETION, |app| {
        app.ctrl.settled() || app.ui.get_render_state() == "Error"
    })
    .unwrap();
    assert_ne!(
        app.ui.get_render_state(),
        "Error",
        "{}",
        app.ui.get_message()
    );
    app.repaint();
}

fn key(app: &Headless, text: &str) {
    app.key(text, true);
    app.key(text, false);
}

fn red_excess(image: &ImageF32, [x, y]: [f32; 2]) -> f32 {
    let column = (x * image.w as f32) as usize;
    let row = (y * image.h as f32) as usize;
    let pixel = (row * image.w as usize + column) * image.channels as usize;
    image.data[pixel] - image.data[pixel + 1]
}

#[test]
fn crop_handles_grid_orientation_and_reopen() {
    let original = common::CopiedRaw::new(DEFAULT_RAW);
    let mut app = Headless::new().unwrap();
    app.load_and_wait(original.path(), test_support::COMPLETION)
        .unwrap();
    ready(&mut app);
    let original_px = app.ctrl.last_frame_px();
    // A red cloth patch on the D750 fixture exposes a Bayer phase error when
    // the crop sends an odd origin upstream to the demosaic stage.
    let cloth = [0.5, 0.2];
    assert!(red_excess(&app.ctrl.last_float().unwrap(), cloth) > 0.0);

    key(&app, "r");
    assert!(app.ui.get_geometry_open());
    key(&app, "o");
    assert_eq!(app.ui.get_geometry_grid(), 1);
    key(&app, "o");
    assert_eq!(app.ui.get_geometry_grid(), 2);
    app.repaint();

    let (x, y) = (app.ui.get_photo_x(), app.ui.get_photo_y());
    let (width, height) = (app.ui.get_photo_w(), app.ui.get_photo_h());
    let start = Instant::now();
    app.pointer_down(x + 2.0, y + height - 2.0);
    app.pointer_move(x + width * 0.21, y + height * 0.72);
    app.repaint();
    println!(
        "crop pointer down, move, and offscreen repaint: {:.2} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    assert!(app.ui.get_geometry_left() > 0.18);
    assert!(app.ui.get_geometry_bottom() < 0.75);
    app.pointer_up(x + width * 0.21, y + height * 0.72);
    let crop = app.ctrl.state().geometry().crop;
    assert_ne!(crop, Edit::FULL);
    if let Some(path) = std::env::var_os("LX_CROP_REVIEW").map(PathBuf::from) {
        std::fs::create_dir_all(&path).unwrap();
        write_png(&path.join("crop-handles.png"), &app.render()).unwrap();
    }

    key(&app, "r");
    ready(&mut app);
    let cropped_px = app.ctrl.last_frame_px();
    let original_aspect = original_px.0 as f32 / original_px.1 as f32;
    let cropped_aspect = cropped_px.0 as f32 / cropped_px.1 as f32;
    assert!(
        cropped_aspect > original_aspect,
        "{original_px:?} -> {cropped_px:?}"
    );
    app.ctrl.undo();
    ready(&mut app);
    assert_eq!(app.ctrl.state().geometry(), Edit::default());
    app.ctrl.redo();
    ready(&mut app);
    assert_eq!(app.ctrl.last_frame_px(), cropped_px);

    app.ctrl.run_command("Rotate Right");
    ready(&mut app);
    assert_eq!(app.ctrl.state().geometry().quarter_turns, 1);
    let rotated = app.ctrl.last_frame_px();
    assert!(rotated.1 > rotated.0, "{rotated:?}");
    app.ctrl.run_command("Flip Horizontal");
    ready(&mut app);
    let edited = app.ctrl.state().geometry();
    assert!(edited.mirror);
    let [left, top, right, bottom] = crop;
    let cloth_after_turn_and_flip = [
        (cloth[1] - top) / (bottom - top),
        (cloth[0] - left) / (right - left),
    ];
    assert!(red_excess(&app.ctrl.last_float().unwrap(), cloth_after_turn_and_flip) > 0.0);
    app.ctrl.flush_history().unwrap();

    app.load_and_wait(original.path(), test_support::COMPLETION)
        .unwrap();
    assert_eq!(app.ctrl.state().geometry(), edited);
    if let Some(path) = std::env::var_os("LX_CROP_REVIEW").map(PathBuf::from) {
        write_png(&path.join("crop-rotated-and-flipped.png"), &app.render()).unwrap();
    }

    let destination = test_support::scratch("crop-export-");
    let export = app.ui.global::<ExportState>();
    export.invoke_open(0);
    export.set_destination(destination.path().to_string_lossy().as_ref().into());
    export.set_format(4);
    export.set_profile(3);
    export.set_size(1);
    export.set_size_value("480".into());
    export.invoke_refresh();
    export.invoke_enqueue(false);
    assert_eq!(export.get_rows().row_count(), 1, "{}", export.get_message());
    app.wait(test_support::COMPLETION, |app| {
        app.ui
            .global::<ExportState>()
            .get_rows()
            .row_data(0)
            .is_some_and(|row| !row.active)
    })
    .unwrap();
    let row = app
        .ui
        .global::<ExportState>()
        .get_rows()
        .row_data(0)
        .unwrap();
    assert!(row.status.starts_with("Saved "), "{}", row.status);
    let image = std::fs::read_dir(destination.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().and_then(|extension| extension.to_str()) == Some("png"))
        .expect("exported PNG");
    let (width, height) = image::image_dimensions(image).unwrap();
    assert_eq!(height, 480);
    assert!(height > width, "{width}x{height}");

    app.ui.global::<ExportState>().invoke_close(1);
    key(&app, "r");
    ready(&mut app);
    assert!(app.ui.get_geometry_open());
    app.ui.invoke_geometry_aspect_changed(2);
    ready(&mut app);
    assert!(app.ui.get_geometry_locked());
    let [left, top, right, bottom] = app.ctrl.state().geometry().crop;
    let frame_width = app.ui.get_photo_w();
    let frame_height = app.ui.get_photo_h();
    let x = app.ui.get_photo_x() + right * frame_width - 2.0;
    let y = app.ui.get_photo_y() + bottom * frame_height - 2.0;
    app.pointer_down(x, y);
    let travel = (right - left) * frame_width * 0.2;
    let mut samples = [0.0; 8];
    for (index, sample) in samples.iter_mut().enumerate() {
        let start = Instant::now();
        app.pointer_move(x - travel * (index + 1) as f32 / 8.0, y);
        app.repaint();
        *sample = start.elapsed().as_secs_f64() * 1000.0;
    }
    app.pointer_up(x - travel, y);
    samples.sort_by(f64::total_cmp);
    println!(
        "locked crop Fit move and offscreen repaint (8 moves): median {:.2} ms, max {:.2} ms",
        (samples[3] + samples[4]) * 0.5,
        samples[7]
    );
    let [new_left, new_top, new_right, new_bottom] = app.ctrl.state().geometry().crop;
    assert_eq!([new_left, new_top], [left, top]);
    assert!(new_right < right && new_bottom < bottom);
    let width = (new_right - new_left) * frame_width;
    let height = (new_bottom - new_top) * frame_height;
    assert!((width - height).abs() <= 1.0, "{width}x{height}");
}
