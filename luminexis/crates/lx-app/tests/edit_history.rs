use lx_app::{
    LibraryState,
    headless::{EXPO, Headless},
};
use lx_library::{Catalogue, hash_file};
use lx_semantic::{ControlId, SemanticState};
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const WAIT: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn saved_edit_river_survives_restart() {
    let Ok(phase) = std::env::var("LX_HISTORY_TEST_PHASE") else {
        let scratch = test_support::scratch("edit_history-");
        let source = scratch.path().join("source");
        fs::create_dir(&source).unwrap();
        let original = Path::new(lx_app::DEFAULT_RAW);
        let before = hash_file(original).unwrap();
        let raw = source.join("Nikon D750.nef");
        test_support::io_retry(|| fs::copy(original, &raw)).unwrap();
        for phase in ["save", "reopen", "redo"] {
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "saved_edit_river_survives_restart",
                    "--nocapture",
                ])
                .env("LX_HISTORY_TEST_PHASE", phase)
                .env("LX_LIBRARY_STORE", scratch.path().join("catalogue"))
                .env("LX_DATA", scratch.path().join("app"))
                .env("LX_HISTORY_TEST_ROOT", scratch.path())
                .status()
                .unwrap();
            assert!(status.success(), "{phase} failed");
        }
        assert_eq!(hash_file(original).unwrap(), before);
        assert_eq!(hash_file(&raw).unwrap(), before);
        assert_eq!(
            fs::read_dir(source).unwrap().count(),
            1,
            "source folder acquired a sidecar"
        );
        return;
    };
    let scratch = PathBuf::from(std::env::var_os("LX_HISTORY_TEST_ROOT").unwrap());
    let raw = scratch.join("source/Nikon D750.nef");
    let expected = scratch.join("expected-state.json");
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&raw, WAIT).unwrap();
    assert!(
        h.ui.get_history_message().is_empty(),
        "{}",
        h.ui.get_history_message()
    );
    if phase == "save" {
        assert_eq!(h.ctrl.history_len(), 1);
        for exposure in [0.2, 0.35, 0.6, 0.85] {
            h.ctrl.control_live(EXPO, exposure);
        }
        assert_eq!(h.ctrl.history_len(), 1);
        h.ctrl.control_commit(EXPO, 0.85);
        assert_eq!(h.ctrl.history_len(), 2);
        h.ctrl.run_command("shadows +28");
        h.ui.invoke_zones_change(78, -25);
        h.ui.invoke_grade_finish(true);
        h.ui.invoke_grade_value(0, 1, "0.18".into());
        h.ctrl.run_command("contrast +12");
        let original_branch = h.ctrl.history_len() - 1;
        h.ctrl.undo();
        h.ctrl.run_command("warmer");
        assert_eq!(h.ctrl.history_len(), original_branch + 2);
        let encoded = h.ctrl.state().encode_edit(None).unwrap();
        test_support::io_retry(|| fs::write(&expected, &encoded)).unwrap();
        h.ctrl.flush_history().unwrap();
        let catalogue = Catalogue::open_default().unwrap();
        let id = catalogue
            .photo_id_at(&fs::canonicalize(&raw).unwrap())
            .unwrap()
            .unwrap();
        assert!(catalogue.is_edited(id).unwrap());
        let saved = catalogue
            .load_edit_history(id, SemanticState::decode_edit)
            .unwrap();
        assert_eq!(saved.steps.len(), original_branch + 2);
        assert!(
            saved
                .steps
                .iter()
                .all(|step| step.timestamp_us > 0 && !step.label.is_empty())
        );
        return;
    }

    let saved = SemanticState::decode_edit(&fs::read(&expected).unwrap(), None).unwrap();
    let len = h.ctrl.history_len();
    assert!(len >= 5);
    if phase == "redo" {
        assert_ne!(
            h.ctrl.state().get(ControlId::Temp),
            saved.get(ControlId::Temp)
        );
        h.ctrl.redo();
        assert_eq!(h.ctrl.state(), saved);
        h.ctrl.flush_history().unwrap();
        return;
    }

    assert_eq!(h.ctrl.state(), saved);
    assert_eq!(h.ui.get_river_nodes().row_count(), len);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    let shown = h.ui.get_canvas_image().to_rgba8().unwrap();
    assert!(!h.ui.get_before_ready());
    h.ctrl.set_before(true);
    h.wait(WAIT, |h| h.ui.get_before_ready()).unwrap();
    let before = h.ui.get_canvas_image().to_rgba8().unwrap();
    assert_ne!(shown.as_bytes(), before.as_bytes());
    h.ctrl.set_before(false);
    assert_eq!(
        shown.as_bytes(),
        h.ui.get_canvas_image().to_rgba8().unwrap().as_bytes()
    );
    if let Some(path) = std::env::var_os("LX_HISTORY_SCREENSHOT") {
        h.wait(WAIT, |h| {
            h.ctrl.live_instruments_current()
                && h.ui.get_wheel_image().size().width > 0
                && !h.ui.get_harmony_summary().starts_with("Measuring")
        })
        .unwrap();
        write_png(&PathBuf::from(path), &h.render()).unwrap();
    }
    h.ui.invoke_river_hover(1);
    h.wait(WAIT, |h| h.ui.get_river_preview_image().size().width > 0)
        .unwrap();
    assert_eq!(h.ctrl.state(), saved, "scrubbing only previews");
    h.ui.invoke_river_hover(-1);
    h.ui.invoke_river_restore((len - 2) as i32);
    assert_ne!(h.ctrl.state(), saved);
    h.ui.invoke_river_restore((len - 1) as i32);
    assert_eq!(h.ctrl.state(), saved);
    h.ctrl.flush_history().unwrap();
    h.ui.invoke_toggle_library();
    h.repaint();
    let ui = h.ui.clone_strong();
    let library = ui.global::<LibraryState>();
    library.invoke_search("edited:yes".into());
    h.wait(WAIT, |h| {
        h.ui.global::<LibraryState>().get_preview().size().width > 0
    })
    .unwrap();
    let edited = library
        .get_preview()
        .to_rgba8()
        .unwrap()
        .as_bytes()
        .to_vec();
    h.ui.invoke_toggle_library();
    for _ in 0..len {
        h.ctrl.undo();
    }
    assert_eq!(h.ctrl.current_exposure(), Some(0.0));
    h.ctrl.flush_history().unwrap();
    h.ui.invoke_toggle_library();
    assert_eq!(
        library.get_tiles().row_count(),
        0,
        "root should leave the Edited facet"
    );
    library.invoke_search("".into());
    h.repaint();
    h.wait(WAIT, |h| {
        h.ui.global::<LibraryState>().get_preview().size().width > 0
    })
    .unwrap();
    let original = library.get_preview().to_rgba8().unwrap();
    assert_ne!(original.as_bytes(), edited);
    h.ui.invoke_toggle_library();
    for _ in 0..(len - 3) {
        h.ctrl.redo();
    }
    assert_eq!(h.ctrl.current_exposure(), Some(0.85));
    assert_ne!(
        h.ctrl.state().get(ControlId::Temp),
        saved.get(ControlId::Temp)
    );
    h.ctrl.flush_history().unwrap();
}
