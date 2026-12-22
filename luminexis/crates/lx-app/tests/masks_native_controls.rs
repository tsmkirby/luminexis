use lx_app::{
    ExportState,
    headless::{Headless, write_png},
    worker::RenderPath,
};
use lx_library::{Catalogue, hash_file};
use lx_semantic::SemanticState;
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(60);

fn settle(h: &mut Headless) {
    h.wait(WAIT, |h| {
        h.ctrl.settled() || h.ui.get_render_state() == "Error"
    })
    .unwrap();
    assert_ne!(h.ui.get_render_state(), "Error", "{}", h.ui.get_message());
}

#[test]
fn drawn_layer_adjustments_render_and_reopen() {
    let bench = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work");
    let review = std::env::var_os("LX_TEST_ARTIFACTS").map_or_else(
        || bench.join("masks-panel-review"),
        |root| std::path::PathBuf::from(root).join("masks-native-controls"),
    );
    fs::create_dir_all(&review).unwrap();
    let scratch = tempfile::tempdir_in(&review).unwrap();
    let original = bench.join("fullcorpus/rawspeed/panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2");
    let before = hash_file(&original).unwrap();
    let photo = scratch.path().join("Native local adjustments.rw2");
    fs::copy(&original, &photo).unwrap();
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&photo, WAIT).unwrap();
    h.ui.set_masks_open(true);
    let action = |h: &Headless, name: &str, value| h.ui.invoke_mask_action(name.into(), value);
    action(&h, "new", 0);
    action(&h, "add", 4);
    h.ui.invoke_mask_pointer(0, 0.5, 0.5);
    h.ui.invoke_mask_pointer(2, 0.73, 0.6);
    action(&h, "overlay", 0);
    settle(&mut h);
    let mut last_hash = h.ctrl.last_hash();

    let cases = [
        (0, "basic.contrast", 45.0, "basic"),
        (1, "basic.temp", 40.0, "white-balance"),
        (2, "mixer.red.sat", 35.0, "mixer"),
        (3, "curve.midtones", 14.0, "curve"),
        (4, "grade.midtones.luminance", 0.3, "grading"),
        (5, "denoise.strength", 120.0, "denoise"),
        (6, "local-contrast.amount", 50.0, "local-contrast"),
        (7, "sharpening", 70.0, "sharpening"),
    ];
    for (group, key, value, label) in cases {
        action(&h, "adjustments", group);
        assert!(
            h.ui.get_mask_adjustment_parameters()
                .iter()
                .any(|row| row.key == key)
        );
        if group == 4 {
            h.ui.invoke_mask_grade_value(1, 2, value.to_string().into());
        } else {
            h.ui.invoke_mask_value(key.into(), value, true);
        }
        settle(&mut h);
        assert_eq!(
            h.ctrl.last_frame_info().path,
            RenderPath::NativeCpu,
            "{label}"
        );
        assert_ne!(h.ctrl.last_hash(), last_hash, "{label}");
        if group == 0 {
            let edited = h.ctrl.last_hash();
            h.ctrl.undo();
            settle(&mut h);
            assert_eq!(h.ctrl.last_hash(), last_hash, "{label} undo");
            h.ctrl.redo();
            settle(&mut h);
            assert_eq!(h.ctrl.last_hash(), edited, "{label} redo");
        }
        last_hash = h.ctrl.last_hash();
        write_png(&review.join(format!("part3-{label}.png")), &h.render()).unwrap();
    }

    let mut drag_ms = Vec::new();
    action(&h, "adjustments", 0);
    for value in [18.0, 25.0, 33.0, 39.0, 45.0] {
        let start = Instant::now();
        h.ui.invoke_mask_value("basic.contrast".into(), value, false);
        settle(&mut h);
        h.repaint();
        drag_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    h.ui.invoke_mask_value("basic.contrast".into(), 45.0, true);
    settle(&mut h);
    eprintln!(
        "Native layer Fit {:?}, adjustment drag ms {drag_ms:?}",
        h.ctrl.last_frame_px()
    );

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
    let saved = &saved
        .steps
        .iter()
        .find(|step| step.id == saved.cursor)
        .unwrap()
        .state;
    assert_eq!(saved.mask_layers, h.ctrl.state().mask_layers);

    let destination = scratch.path().join("export");
    let view = h.ui.global::<ExportState>();
    view.invoke_open(0);
    view.set_destination(destination.to_string_lossy().as_ref().into());
    view.set_format(4);
    view.set_profile(3);
    view.set_size(1);
    view.set_size_value("960".into());
    view.invoke_enqueue(false);
    h.wait(WAIT, |h| {
        h.ui.global::<ExportState>()
            .get_rows()
            .row_data(0)
            .is_some_and(|row| !row.active)
    })
    .unwrap();
    let row = h.ui.global::<ExportState>().get_rows().row_data(0).unwrap();
    assert!(row.status.starts_with("Saved "), "{}", row.status);
    assert!(destination.join("Native local adjustments.png").is_file());
    assert_eq!(hash_file(&photo).unwrap(), before);
    assert_eq!(hash_file(&original).unwrap(), before);
}
