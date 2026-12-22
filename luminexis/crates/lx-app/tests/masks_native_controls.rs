use lx_app::{
    ExportState,
    export::{Settings, Size},
    headless::{Headless, write_png},
    worker::{Msg, RenderPath, Req, Worker},
};
use lx_library::{Catalogue, Exiv2, hash_file};
use lx_semantic::{SemanticState, masks::{Component, Layer, Source}};
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::Path,
    sync::mpsc::channel,
    time::{Duration, Instant},
};

#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

const WAIT: Duration = Duration::from_secs(60);

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn corpus_raw() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../bench/work/fullcorpus/rawspeed/panasonic/Panasonic_-_DMC-LX7_-_16_9.RW2")
}

#[test]
fn readonly_original_load_thumbnails_and_export() {
    if test_support::run_isolated() {
        return;
    }
    let scratch = test_support::scratch("readonly-source-");
    let mut paths = lx_app::default_paths();
    paths.config = scratch.path().join("config");
    paths.cache = scratch.path().join("cache");
    let source_dir = scratch.path().join("originals");
    fs::create_dir(&source_dir).unwrap();
    let photo = source_dir.join("Read-only source.rw2");
    let original = corpus_raw();
    let before = hash_file(&original).unwrap();
    fs::copy(&original, &photo).unwrap();
    let mut permissions = fs::metadata(&photo).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&photo, permissions).unwrap();

    // Model a previous Bridge session's cache with a read-only import.
    let stale_dir = paths.cache.join("lx-imports/1");
    fs::create_dir_all(&stale_dir).unwrap();
    let stale = stale_dir.join(photo.file_name().unwrap());
    fs::copy(&photo, &stale).unwrap();
    assert!(fs::metadata(&stale).unwrap().permissions().readonly());

    // FILE_SHARE_READ denies write and delete access during every request.
    // macOS has no mandatory share mode on open. Read-only file permissions
    // and the hash checks still cover preservation of the original there.
    #[cfg(windows)]
    let guard = fs::OpenOptions::new().read(true).share_mode(1).open(&photo).unwrap();
    let worker = Worker::spawn_offscreen(paths);
    let (saved, saved_history) = channel();
    saved.send(Default::default()).unwrap();
    worker.tx.send(Req::Load {
        raw: photo.clone(), initial_harmony: None, saved_history, requested: Instant::now(),
    }).unwrap();
    let mut state = loop {
        match worker.rx.recv_timeout(WAIT).unwrap() {
            Msg::Loaded { state, frame, .. } => {
                let engine = std::env::var("LX_TEST_RENDER_ENGINE");
                let expected = match engine.as_deref().unwrap_or(Worker::DEFAULT_ENGINE) {
                    "native" | "native-vulkan" => RenderPath::Native,
                    _ => RenderPath::Bridge,
                };
                assert_eq!(frame.info.path, expected);
                if engine.as_deref() == Ok("native-vulkan") {
                    assert!(frame.info.gpu, "read-only Bayer RAW did not render on Vulkan");
                }
                break state;
            }
            Msg::LoadFailed(error) => panic!("loading {}: {error}", photo.display()),
            _ => {}
        }
    };

    let (reply, result) = channel();
    worker.tx.send(Req::LibraryThumbnail { path: photo.clone(), edge: 256, reply }).unwrap();
    assert!(result.recv_timeout(WAIT).unwrap().unwrap().width() > 0);
    #[cfg(windows)]
    let default_exiv2 = r"C:\msys64\ucrt64\bin\exiv2.exe";
    #[cfg(not(windows))]
    let default_exiv2 = "exiv2";
    let exiv2 = std::env::var_os("LX_EXIV2").unwrap_or_else(|| default_exiv2.into());
    assert!(Exiv2::new(exiv2).embedded_preview(&photo).unwrap().is_some());

    let settings = Box::new(Settings { size: Size::Fit(320, 320), ..Settings::default() });
    for masked in [false, true] {
        if masked {
            let mut layer = Layer::new(1);
            layer.components.push(Component::new(Source::Circle {
                center: [0.5, 0.5], radius: 0.2, feather: 0.3,
            }));
            layer.adjustments.set_local_value("basic.contrast", 35.0);
            state.mask_layers.push(layer);
        }
        let (reply, result) = channel();
        worker.tx.send(Req::EditedThumbnail {
            path: photo.clone(), edge: 256, state: state.clone(), reply,
        }).unwrap();
        assert!(result.recv_timeout(WAIT).unwrap().unwrap().width() > 0);
        let (reply, result) = channel();
        worker.tx.send(Req::ExportFrame {
            path: photo.clone(), state: Some(state.clone()), settings: settings.clone(), reply,
        }).unwrap();
        let (frame, profile) = result.recv_timeout(WAIT).unwrap().unwrap();
        assert!((1..=320).contains(&frame.w.max(frame.h)));
        assert!(!profile.is_empty());
    }
    drop(worker);
    assert_eq!(fs::read_dir(&source_dir).unwrap().count(), 1);
    for path in [&photo, &stale] {
        assert!(fs::metadata(path).unwrap().permissions().readonly());
        assert_eq!(hash_file(path).unwrap(), before);
    }
    assert_eq!(hash_file(&original).unwrap(), before);
    #[cfg(windows)]
    drop(guard);
}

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
    let review = if let Some(root) = std::env::var_os("LX_TEST_ARTIFACTS") {
        std::path::PathBuf::from(root).join("masks-native-controls")
    } else {
        std::env::var_os("LX_TEST_SCRATCH")
            .or_else(|| std::env::var_os("LX_DATA"))
            .map_or(bench, std::path::PathBuf::from)
            .join("masks-panel-review")
    };
    fs::create_dir_all(&review).unwrap();
    let scratch = tempfile::tempdir_in(&review).unwrap();
    let original = corpus_raw();
    let before = hash_file(&original).unwrap();
    let photo = scratch.path().join("Native local adjustments.rw2");
    fs::copy(&original, &photo).unwrap();
    #[cfg(windows)]
    let _guard = fs::OpenOptions::new().read(true).share_mode(1).open(&photo).unwrap();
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
            RenderPath::Native,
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
    assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 2);
    assert_eq!(hash_file(&photo).unwrap(), before);
    assert_eq!(hash_file(&original).unwrap(), before);
}
