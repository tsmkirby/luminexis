use lx_app::{
    ExportState, LibraryState,
    headless::{EXPO, Headless},
};
use lx_library::hash_file;
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const WAIT: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn export_workspace_uses_saved_edit_and_cancels_pending_photos() {
    let Ok(scratch_path) = std::env::var("LX_EXPORT_TEST_ROOT") else {
        let scratch = test_support::scratch("export-");
        let original = Path::new(lx_app::DEFAULT_RAW);
        let before = hash_file(original).unwrap();
        let source = scratch.path().join("source");
        fs::create_dir(&source).unwrap();
        let raw = source.join("Nikon D750.nef");
        test_support::io_retry(|| fs::copy(original, &raw)).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "export_workspace_uses_saved_edit_and_cancels_pending_photos",
                "--nocapture",
            ])
            .env("LX_DATA", scratch.path().join("app"))
            .env("LX_LIBRARY_STORE", scratch.path().join("catalogue"))
            .env("LX_EXPORT_TEST_ROOT", scratch.path())
            .status()
            .unwrap();
        assert_eq!(hash_file(original).unwrap(), before);
        assert_eq!(hash_file(&raw).unwrap(), before);
        assert_eq!(fs::read_dir(&source).unwrap().count(), 1);
        assert!(result.success());
        return;
    };
    let scratch = PathBuf::from(scratch_path);
    let raw = scratch.join("source/Nikon D750.nef");
    let destination = scratch.join("LUMINEXIS Export");
    let mut scene = Headless::new().unwrap();
    scene.load_and_wait(&raw, WAIT).unwrap();
    shortcut(&scene, false);
    {
        let view = scene.ui.global::<ExportState>();
        assert!(scene.ui.get_export_mode());
        view.set_destination(destination.to_string_lossy().as_ref().into());
        view.set_format(4);
        view.set_profile(3);
        view.set_size(1);
        view.set_size_value("960".into());
        view.invoke_refresh();
        view.invoke_enqueue(false);
        assert_eq!(view.get_rows().row_count(), 1, "{}", view.get_message());
    }
    wait_saved(&mut scene, 0);
    let baseline = png_bytes(&destination.join("Nikon D750.png"));
    scene.ui.global::<ExportState>().invoke_close(1);
    scene.ctrl.control_commit(EXPO, 1.25);
    // The export waits on the storage fence even when save acknowledgment is pending.
    {
        let view = scene.ui.global::<ExportState>();
        view.invoke_open(0);
        view.set_creator("LUMINEXIS test".into());
        view.set_preset_name("Proof PNG".into());
        view.invoke_save_preset();
        assert!(
            view.get_presets()
                .iter()
                .any(|preset| preset == "Proof PNG")
        );
    }
    capture(&mut scene, "export-workspace.png");
    scene.ui.global::<ExportState>().invoke_close(1);
    shortcut(&scene, true);
    assert!(!scene.ui.get_export_mode());
    {
        let view = scene.ui.global::<ExportState>();
        assert_eq!(view.get_rows().row_count(), 2, "{}", view.get_message());
        view.invoke_open(0);
        view.invoke_enqueue(true);
        view.invoke_cancel(2);
        view.invoke_close(1);
        assert!(!scene.ui.get_export_mode());
    }
    wait_saved(&mut scene, 1);
    scene
        .wait(WAIT, |scene| {
            scene
                .ui
                .global::<ExportState>()
                .get_rows()
                .row_data(2)
                .is_some_and(|row| row.status == "Cancelled")
        })
        .unwrap();
    assert!(
        baseline != png_bytes(&destination.join("Nikon D750-1.png")),
        "The saved edit did not change the decoded export pixels"
    );
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 2);
    scene.ui.global::<ExportState>().invoke_open(0);
    capture(&mut scene, "export-queue.png");
    {
        let view = scene.ui.global::<ExportState>();
        view.set_size(0);
        view.set_profile(0);
        view.set_format(1);
        view.set_compression(0);
        view.set_add_to_library(true);
        view.invoke_enqueue(false);
    }
    wait_saved(&mut scene, 3);
    let output = fs::canonicalize(destination.join("Nikon D750.tif")).unwrap();
    let mut tiff =
        tiff::decoder::Decoder::new(std::io::BufReader::new(fs::File::open(&output).unwrap()))
            .unwrap();
    let dimensions = tiff.dimensions().unwrap();
    assert!(dimensions.0 > 960 && dimensions.1 > 960);
    let icc = tiff.get_tag_u8_vec(tiff::tags::Tag::IccProfile).unwrap();
    assert!(lx_cms::Profile::from_bytes(&icc).is_ok());
    let catalogue = lx_library::Catalogue::open_default().unwrap();
    let added = catalogue
        .photo_id_at(&output)
        .unwrap()
        .expect("opt-in catalogue import");
    let photo = catalogue.photo(added).unwrap().unwrap();
    assert_eq!(
        (photo.file.metadata.width, photo.file.metadata.height),
        dimensions
    );
    scene.ctrl.install_library(catalogue).unwrap();
    let export = scene.ui.global::<ExportState>();
    export.invoke_close(0);
    scene
        .ui
        .global::<LibraryState>()
        .invoke_key("select-all".into());
    export.invoke_open(1);
    assert_eq!(export.get_source_label(), "Library selection · 2 photos");
    export.invoke_close(0);
    export.invoke_open(2);
    assert_eq!(
        export.get_source_label(),
        "Current Library filter · 2 photos"
    );
}

fn shortcut(scene: &Headless, previous: bool) {
    use slint::platform::Key;
    scene.key_special(Key::Control, true);
    scene.key_special(Key::Shift, true);
    if previous {
        scene.key_special(Key::Alt, true);
    }
    scene.key("E", true);
    scene.key("E", false);
    if previous {
        scene.key_special(Key::Alt, false);
    }
    scene.key_special(Key::Shift, false);
    scene.key_special(Key::Control, false);
}

fn wait_saved(scene: &mut Headless, index: usize) {
    scene
        .wait(WAIT, |scene| {
            scene
                .ui
                .global::<ExportState>()
                .get_rows()
                .row_data(index)
                .is_some_and(|row| !row.active)
        })
        .unwrap();
    let row = scene
        .ui
        .global::<ExportState>()
        .get_rows()
        .row_data(index)
        .unwrap();
    assert!(row.status.starts_with("Saved "), "{}", row.status);
}

fn png_bytes(path: &Path) -> Vec<u8> {
    let mut decoder = png::Decoder::new(fs::File::open(path).unwrap())
        .read_info()
        .unwrap();
    let mut pixels = vec![0; decoder.output_buffer_size()];
    decoder.next_frame(&mut pixels).unwrap();
    pixels
}

fn capture(scene: &mut Headless, name: &str) {
    if let Some(folder) = std::env::var_os("LX_EXPORT_SCREENSHOTS") {
        let path = PathBuf::from(folder).join(name);
        let destination = scene.ui.global::<ExportState>().get_destination();
        scene
            .ui
            .global::<ExportState>()
            .set_destination("Pictures/LUMINEXIS Export".into());
        write_png(&path, &scene.render()).unwrap();
        scene
            .ui
            .global::<ExportState>()
            .set_destination(destination);
    }
}
