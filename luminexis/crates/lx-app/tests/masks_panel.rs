use lx_app::{
    ExportState,
    headless::{Headless, write_png},
};
use lx_library::{Catalogue, hash_file};
use lx_mask::Mode;
use lx_semantic::{ControlId, SemanticState, masks::Source};
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(60);

#[test]
fn local_mask_panel_history_overlay_and_export() {
    let review = std::env::var_os("LX_TEST_ARTIFACTS")
        .or_else(|| std::env::var_os("LX_DATA"))
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/masks-panel-review"),
            |data| std::path::PathBuf::from(data).join("masks-panel-review"),
        );
    fs::create_dir_all(&review).unwrap();
    let inputs = tempfile::tempdir_in(&review).unwrap();
    let photo = inputs.path().join("Mask fixture.png");
    let rgb = image::RgbImage::from_fn(1280, 800, |x, y| {
        image::Rgb([
            (25 + x / 12) as u8,
            (35 + y / 8) as u8,
            (45 + (x + y) / 20) as u8,
        ])
    });
    rgb.save(&photo).unwrap();
    let original = hash_file(&photo).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&photo, WAIT).unwrap();
    h.ui.set_masks_open(true);
    let mask = |h: &Headless, action: &str, value| h.ui.invoke_mask_action(action.into(), value);
    let pointer = |h: &Headless, phase, x, y| h.ui.invoke_mask_pointer(phase, x, y);
    mask(&h, "new", 0);
    assert_eq!(h.ui.get_mask_scope(), "Mask 1");
    assert_eq!(h.ui.get_local_defringe(), cfg!(feature = "local-defringe"));
    for tool in 0..6 {
        mask(&h, "add", tool);
        pointer(&h, 0, 0.2, 0.2);
        pointer(&h, 1, 0.45, 0.25);
        pointer(&h, 1, 0.55, 0.40);
        pointer(&h, 2, 0.3, 0.5);
    }
    for tool in 6..10 {
        mask(&h, "add", tool);
    }
    assert_eq!(h.ui.get_mask_components().row_count(), 10);
    assert_eq!(h.ui.get_mask_range_parameters().row_count(), 1);
    h.ui.invoke_mask_value("range-detail".into(), 0.4, true);
    mask(&h, "combine", 1);
    assert_eq!(
        h.ctrl.state().mask_layers[0].components[9].mode,
        Mode::Subtract
    );
    mask(&h, "combine", 2);
    assert_eq!(
        h.ctrl.state().mask_layers[0].components[9].mode,
        Mode::Intersect
    );
    mask(&h, "combine", 0);
    assert_eq!(h.ctrl.state().mask_layers[0].components[9].mode, Mode::Add);
    mask(&h, "invert-component", 0);
    assert!(h.ctrl.state().mask_layers[0].components[9].invert);
    mask(&h, "component", 9);
    let combined = h.ui.get_mask_overlay().to_rgba8().unwrap();
    mask(&h, "hover", 4);
    let hover = h.ui.get_mask_overlay().to_rgba8().unwrap();
    assert_ne!(combined.as_bytes(), hover.as_bytes());
    mask(&h, "hover", -1);
    assert_eq!(
        h.ui.get_mask_overlay().to_rgba8().unwrap().as_bytes(),
        combined.as_bytes()
    );
    write_png(&review.join("mask-components.png"), &h.render()).unwrap();
    h.ui.invoke_mask_value("opacity".into(), 0.8, true);
    h.ui.invoke_mask_value("refine".into(), 0.2, true);
    mask(&h, "invert", 0);
    assert!(h.ctrl.state().mask_layers[0].invert);
    mask(&h, "invert", 0);
    mask(&h, "duplicate", 0);
    assert!(matches!(
        h.ctrl.state().mask_layers[1].components[0].source,
        Source::Reuse { layer: 1 }
    ));
    h.ctrl.undo();
    assert_eq!(h.ctrl.state().mask_layers.len(), 1);
    h.ctrl.redo();
    assert_eq!(h.ctrl.state().mask_layers.len(), 2);
    mask(&h, "scope", 1);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    let baseline = h.ctrl.last_hash();
    h.ui.invoke_mask_value("exposure".into(), 0.7, true);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_ne!(h.ctrl.last_hash(), baseline);
    assert_eq!(h.ctrl.state().get(ControlId::Exposure), 0.0);
    h.ui.invoke_canvas_press(0.4, 0.4, 500.0, 400.0, false, false);
    h.ui.invoke_canvas_move(500.0, 350.0, false);
    h.ui.invoke_canvas_release(true);
    assert_eq!(h.ctrl.state().mask_layers[1].adjustments.exposure, 1.2);

    let mut slider_ms = Vec::new();
    for value in [0.3, 0.5, 0.7, 0.9, 1.1] {
        let start = Instant::now();
        h.ui.invoke_mask_value("exposure".into(), value, false);
        h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
        h.repaint();
        slider_ms.push(start.elapsed().as_secs_f64() * 1e3);
    }
    h.ui.invoke_mask_value("exposure".into(), 1.1, true);
    mask(&h, "add", 0);
    pointer(&h, 0, 0.1, 0.8);
    let mut brush_ms = Vec::new();
    for x in [0.15, 0.20, 0.25, 0.30, 0.35] {
        let start = Instant::now();
        pointer(&h, 1, x, 0.8);
        h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
        h.repaint();
        brush_ms.push(start.elapsed().as_secs_f64() * 1e3);
    }
    pointer(&h, 2, 0.4, 0.8);
    eprintln!(
        "Fit {:?}; slider ms {slider_ms:?}; brush ms {brush_ms:?}",
        h.ctrl.last_frame_px()
    );
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    write_png(&review.join("masked-exposure.png"), &h.render()).unwrap();
    h.ctrl.flush_history().unwrap();
    let store = std::env::var_os("LX_LIBRARY_STORE").map_or_else(
        || lx_app::default_paths().config.join("library"),
        std::path::PathBuf::from,
    );
    let catalogue = Catalogue::open(&store).unwrap();
    let photo_id = catalogue
        .photo_id_at(&photo.canonicalize().unwrap())
        .unwrap()
        .unwrap();
    let saved = catalogue
        .load_edit_history(photo_id, SemanticState::decode_edit)
        .unwrap();
    assert_eq!(
        saved
            .steps
            .iter()
            .find(|step| step.id == saved.cursor)
            .unwrap()
            .state
            .mask_layers,
        h.ctrl.state().mask_layers
    );

    let destination = inputs.path().join("export");
    let view = h.ui.global::<ExportState>();
    view.invoke_open(0);
    view.set_destination(destination.to_string_lossy().as_ref().into());
    view.set_format(4);
    view.set_profile(3);
    view.invoke_enqueue(false);
    h.wait(WAIT, |h| {
        h.ui.global::<ExportState>()
            .get_rows()
            .row_data(0)
            .is_some_and(|row| !row.active && row.status.starts_with("Saved "))
    })
    .unwrap();
    let edited = image::open(destination.join("Mask fixture.png"))
        .unwrap()
        .to_rgb8();
    h.ctrl.undo();
    h.ctrl.undo();
    h.ctrl.undo();
    h.ctrl.flush_history().unwrap();
    let view = h.ui.global::<ExportState>();
    view.invoke_open(0);
    view.invoke_enqueue(false);
    h.wait(WAIT, |h| {
        h.ui.global::<ExportState>()
            .get_rows()
            .row_data(1)
            .is_some_and(|row| !row.active && row.status.starts_with("Saved "))
    })
    .unwrap();
    let unedited = image::open(destination.join("Mask fixture-1.png"))
        .unwrap()
        .to_rgb8();
    assert_ne!(edited.as_raw(), unedited.as_raw());
    mask(&h, "component", 0);
    h.ui.invoke_mask_value("sharpening".into(), 45.0, true);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ctrl.state().mask_layers[1].adjustments.sharpening, 45.0);
    assert_eq!(hash_file(&photo).unwrap(), original);
    assert_eq!(
        fs::read_dir(inputs.path()).unwrap().count(),
        2,
        "no source sidecar"
    );
}
