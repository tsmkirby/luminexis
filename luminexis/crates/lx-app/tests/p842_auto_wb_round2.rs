//! P8-42 round 2: Auto handling through the controller and worker.

use lx_app::{
    headless::Headless,
    EditSyncState, ExportState, LibraryState,
};
use lx_library::{hash_file, Catalogue, FileRecord, PhotoMetadata};
use lx_semantic::{geometry::Edit, AutoWb, ControlId, WbPreset};
use sha2::{Digest, Sha256};
use slint::{ComponentHandle, Model};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const T: Duration = test_support::COMPLETION;

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn sha(path: &Path) -> [u8; 32] {
    Sha256::digest(fs::read(path).unwrap()).into()
}

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/fullcorpus")
}

fn canon() -> PathBuf {
    corpus().join("libraw-extra/cr3-more/Canon_-_EOS_R5_-_3_2.CR3")
}

fn nikon() -> PathBuf {
    corpus().join("rawspeed/nikon/Nikon_-_Z_fc_-_14bit_compressed_(Lossless)_(3_2).NEF")
}

fn settle(h: &mut Headless) {
    h.wait(T, |h| h.ctrl.settled()).expect("settle");
}

fn choose_auto(h: &mut Headless) {
    let auto = h.ctrl.state().wb_menu.position(&WbPreset::Auto).expect("Auto row");
    h.ctrl.preset_select(auto);
    h.wait(T, |h| {
        h.ctrl.state().wb_preset == WbPreset::Auto
            && h.ctrl.state().auto_wb != AutoWb::NotEstimated
            && h.ctrl.settled()
    })
    .expect("Auto estimate");
}

fn crop_photo(h: &mut Headless, inset: f32) {
    h.key("r", true);
    h.key("r", false);
    h.repaint();
    let (x, y) = (h.ui.get_photo_x(), h.ui.get_photo_y());
    let (width, height) = (h.ui.get_photo_w(), h.ui.get_photo_h());
    h.pointer_down(x + 2.0, y + height - 2.0);
    h.pointer_move(x + width * inset, y + height * (1.0 - inset));
    h.pointer_up(x + width * inset, y + height * (1.0 - inset));
    h.key("r", true);
    h.key("r", false);
    settle(h);
    assert_ne!(h.ctrl.state().geometry().crop, Edit::FULL);
}

fn jpeg(path: &Path, rgb: [u8; 3]) {
    image::RgbImage::from_pixel(320, 240, image::Rgb(rgb))
        .save(path)
        .unwrap();
}

fn import(dir: &Path, names: &[&str]) -> Vec<FileRecord> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let path = dir.join(name);
            FileRecord {
                hash: hash_file(&path).unwrap(),
                size: fs::metadata(&path).unwrap().len() as i64,
                mtime_ns: 0,
                path,
                metadata: PhotoMetadata {
                    width: 320,
                    height: 240,
                    orientation: 1,
                    capture_us: Some(index as i64 * 600_000_000),
                    ..Default::default()
                },
            }
        })
        .collect()
}

#[test]
fn switching_photos_while_auto_is_pending_keeps_each_photo() {
    if test_support::run_isolated() {
        return;
    }
    let a = canon();
    let b = nikon();
    let before = [sha(&a), sha(&b)];
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&a, T).unwrap();
    settle(&mut h);
    let auto = h.ctrl.state().wb_menu.position(&WbPreset::Auto).unwrap();
    h.ctrl.preset_select(auto);
    h.load_and_wait(&b, T).unwrap();
    settle(&mut h);
    h.wait(T, |h| h.ctrl.settled()).unwrap();
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::AsShot);
    assert_eq!(h.ctrl.state().auto_wb, AutoWb::NotEstimated);
    assert_eq!(sha(&a), before[0]);
    assert_eq!(sha(&b), before[1]);
}

#[test]
fn opening_stored_auto_with_another_crop_leaves_history() {
    if test_support::run_isolated() {
        return;
    }
    let a = canon();
    let b = nikon();
    let before = [sha(&a), sha(&b)];
    let sources = lx_app::data_dir().join("sources");
    fs::create_dir_all(&sources).unwrap();
    let copy_a = sources.join("A.CR3");
    let copy_b = sources.join("B.NEF");
    fs::copy(&a, &copy_a).unwrap();
    fs::copy(&b, &copy_b).unwrap();
    let records = [
        FileRecord {
            hash: hash_file(&copy_a).unwrap(),
            size: fs::metadata(&copy_a).unwrap().len() as i64,
            mtime_ns: 0,
            path: copy_a.clone(),
            metadata: PhotoMetadata::default(),
        },
        FileRecord {
            hash: hash_file(&copy_b).unwrap(),
            size: fs::metadata(&copy_b).unwrap().len() as i64,
            mtime_ns: 0,
            path: copy_b.clone(),
            metadata: PhotoMetadata::default(),
        },
    ];
    let mut catalogue = Catalogue::open_default().unwrap();
    catalogue.import_records(&sources, &records).unwrap();
    let mut h = Headless::new().unwrap();
    h.ctrl.install_library(Catalogue::open_default().unwrap()).unwrap();
    h.load_and_wait(&copy_a, T).unwrap();
    settle(&mut h);
    crop_photo(&mut h, 0.18);
    choose_auto(&mut h);
    h.ctrl.flush_history().unwrap();
    h.load_and_wait(&copy_b, T).unwrap();
    settle(&mut h);
    crop_photo(&mut h, 0.28);
    choose_auto(&mut h);
    h.ctrl.flush_history().unwrap();
    let stored = h.ctrl.state().clone();
    let len = h.ctrl.history_len();
    h.load_and_wait(&copy_a, T).unwrap();
    settle(&mut h);
    h.load_and_wait(&copy_b, T).unwrap();
    settle(&mut h);
    assert_eq!(h.ctrl.history_len(), len);
    assert_eq!(h.ctrl.state().auto_xy, stored.auto_xy);
    assert_eq!(h.ctrl.state().auto_wb, stored.auto_wb);
    assert_eq!(h.ctrl.state().geometry().crop, stored.geometry().crop);
    assert_eq!(sha(&a), before[0]);
    assert_eq!(sha(&b), before[1]);
}

#[test]
fn undo_and_redo_across_a_crop_keep_auto() {
    if test_support::run_isolated() {
        return;
    }
    let photo = canon();
    let before = sha(&photo);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&photo, T).unwrap();
    settle(&mut h);
    choose_auto(&mut h);
    let auto_xy = h.ctrl.state().auto_xy;
    crop_photo(&mut h, 0.2);
    assert_eq!(h.ctrl.state().auto_xy, auto_xy);
    let cropped = h.ctrl.state().geometry().crop;
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::Auto);
    assert_eq!(h.ctrl.state().auto_xy, auto_xy);
    assert_eq!(h.ctrl.state().geometry().crop, Edit::FULL);
    h.ctrl.redo();
    settle(&mut h);
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::Auto);
    assert_eq!(h.ctrl.state().auto_xy, auto_xy);
    assert_eq!(h.ctrl.state().geometry().crop, cropped);
    assert_eq!(sha(&photo), before);
}

#[test]
fn black_frame_falls_back_once_and_stays_after_reopen() {
    if test_support::run_isolated() {
        return;
    }
    let sources = lx_app::data_dir().join("sources");
    fs::create_dir_all(&sources).unwrap();
    let path = sources.join("black.jpg");
    jpeg(&path, [0, 0, 0]);
    let before = sha(&path);
    let records = import(&sources, &["black.jpg"]);
    let mut catalogue = Catalogue::open_default().unwrap();
    catalogue.import_records(&sources, &records).unwrap();
    let mut h = Headless::new().unwrap();
    h.ctrl.install_library(Catalogue::open_default().unwrap()).unwrap();
    h.load_and_wait(&path, T).unwrap();
    settle(&mut h);
    choose_auto(&mut h);
    assert_eq!(h.ctrl.state().auto_wb, AutoWb::FellBack);
    assert!(h.ui.get_cmd_status().contains("fell back"));
    h.ctrl.flush_history().unwrap();
    let len = h.ctrl.history_len();
    h.load_and_wait(&nikon(), T).unwrap();
    settle(&mut h);
    h.load_and_wait(&path, T).unwrap();
    settle(&mut h);
    assert_eq!(h.ctrl.state().auto_wb, AutoWb::FellBack);
    assert_eq!(h.ctrl.history_len(), len);
    assert_eq!(sha(&path), before);
}

#[test]
fn choosing_auto_is_one_undo_step() {
    if test_support::run_isolated() {
        return;
    }
    let photo = nikon();
    let before = sha(&photo);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&photo, T).unwrap();
    settle(&mut h);
    let len = h.ctrl.history_len();
    choose_auto(&mut h);
    assert_eq!(h.ctrl.history_len(), len + 1);
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::AsShot);
    assert_eq!(h.ctrl.history_len(), len + 1);
    assert_eq!(sha(&photo), before);
}

#[test]
fn paste_auto_onto_unopened_photo_export_matches_develop() {
    if test_support::run_isolated() {
        return;
    }
    let sources = lx_app::data_dir().join("sources");
    fs::create_dir_all(&sources).unwrap();
    jpeg(&sources.join("warm.jpg"), [180, 90, 40]);
    jpeg(&sources.join("cool.jpg"), [40, 90, 180]);
    let records = import(&sources, &["warm.jpg", "cool.jpg"]);
    let before: Vec<_> = records.iter().map(|r| sha(&r.path)).collect();
    let mut catalogue = Catalogue::open_default().unwrap();
    catalogue.import_records(&sources, &records).unwrap();
    let mut h = Headless::new().unwrap();
    h.ctrl.install_library(Catalogue::open_default().unwrap()).unwrap();
    h.load_and_wait(&records[0].path, T).unwrap();
    settle(&mut h);
    choose_auto(&mut h);
    h.ui.invoke_focus_keys();
    h.key_special(slint::platform::Key::Control, true);
    h.key_special(slint::platform::Key::Shift, true);
    h.key("C", true);
    h.key("C", false);
    h.key_special(slint::platform::Key::Shift, false);
    h.key_special(slint::platform::Key::Control, false);
    let dialog = h.ui.global::<EditSyncState>();
    dialog.invoke_check_all();
    dialog.invoke_confirm();
    h.wait(T, |h| !h.ui.global::<EditSyncState>().get_busy()).unwrap();
    h.ui.invoke_toggle_library();
    h.ui.global::<LibraryState>().invoke_key("g".into());
    h.ui.global::<LibraryState>().invoke_select(1);
    h.wait(T, |h| h.ui.global::<LibraryState>().get_selection_count() == 1)
        .unwrap();
    h.key_special(slint::platform::Key::Control, true);
    h.key_special(slint::platform::Key::Shift, true);
    h.key("V", true);
    h.key("V", false);
    h.key_special(slint::platform::Key::Shift, false);
    h.key_special(slint::platform::Key::Control, false);
    h.wait(T, |h| !h.ui.global::<EditSyncState>().get_busy()).unwrap();
    h.ctrl.flush_history().unwrap();
    let dest = lx_app::data_dir().join("export-unopened");
    fs::create_dir_all(&dest).unwrap();
    {
        let view = h.ui.global::<ExportState>();
        view.invoke_open(1);
        view.set_destination(dest.to_string_lossy().as_ref().into());
        view.set_format(4);
        view.invoke_enqueue(false);
    }
    h.wait(T, |h| {
        h.ui.global::<ExportState>()
            .get_rows()
            .row_data(0)
            .is_some_and(|row| !row.active)
    })
    .unwrap();
    let first_row = h.ui.global::<ExportState>().get_rows().row_data(0).unwrap();
    assert!(first_row.status.starts_with("Saved "), "{}", first_row.status);
    let first = fs::read_dir(&dest)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "png"))
        .unwrap_or_else(|| panic!("unopened export missing in {}", dest.display()));
    let first_pixels = image::open(&first).unwrap().to_rgb8();
    h.ui.global::<ExportState>().invoke_close(1);
    h.load_and_wait(&records[1].path, T).unwrap();
    settle(&mut h);
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::Auto);
    assert_ne!(h.ctrl.state().auto_wb, AutoWb::NotEstimated);
    let dest2 = lx_app::data_dir().join("export-develop");
    fs::create_dir_all(&dest2).unwrap();
    let before_rows = h.ui.global::<ExportState>().get_rows().row_count();
    {
        let view = h.ui.global::<ExportState>();
        view.invoke_open(0);
        view.set_destination(dest2.to_string_lossy().as_ref().into());
        view.set_format(4);
        view.invoke_enqueue(false);
    }
    h.wait(T, |h| {
        let rows = h.ui.global::<ExportState>().get_rows();
        rows.row_count() > before_rows
            && rows
                .row_data(rows.row_count() - 1)
                .is_some_and(|row| !row.active)
            && dest2.join("cool.png").is_file()
    })
    .unwrap();
    let second_row = h
        .ui
        .global::<ExportState>()
        .get_rows()
        .row_data(h.ui.global::<ExportState>().get_rows().row_count() - 1)
        .unwrap();
    assert!(second_row.status.starts_with("Saved "), "{}", second_row.status);
    let second = dest2.join("cool.png");
    assert_eq!(image::open(&second).unwrap().to_rgb8(), first_pixels);
    for (record, hash) in records.iter().zip(&before) {
        assert_eq!(&sha(&record.path), hash);
    }
}

#[test]
fn auto_estimate_matches_at_two_window_sizes_on_both_engines() {
    if let Ok(out) = std::env::var("LX_P842_XY") {
        let photo = canon();
        let before = sha(&photo);
        let mut h = Headless::new().unwrap();
        h.load_and_wait(&photo, T).unwrap();
        settle(&mut h);
        choose_auto(&mut h);
        let xy = h.ctrl.state().auto_xy.expect("estimate");
        fs::write(&out, format!("{} {}", xy.0.to_bits(), xy.1.to_bits())).unwrap();
        assert_eq!(sha(&photo), before);
        return;
    }
    if test_support::run_isolated() {
        return;
    }
    let mut seen = Vec::new();
    for engine in ["native", "native-vulkan"] {
        for (w, h) in [(1280, 720), (1920, 1080)] {
            let out = lx_app::data_dir().join(format!("{engine}-{w}x{h}.txt"));
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "auto_estimate_matches_at_two_window_sizes_on_both_engines",
                    "--nocapture",
                ])
                .env("LX_P842_XY", &out)
                .env("LX_TEST_RENDER_ENGINE", engine)
                .env("LX_BENCH_W", w.to_string())
                .env("LX_BENCH_H", h.to_string())
                .env("LX_ISOLATED_TEST_CASE", "auto_estimate_matches_at_two_window_sizes_on_both_engines")
                .env("LX_DATA", lx_app::data_dir())
                .env("LX_LIBRARY_STORE", std::env::var_os("LX_LIBRARY_STORE").unwrap())
                .status()
                .unwrap();
            assert!(status.success(), "{engine} {w}x{h}");
            seen.push(fs::read_to_string(&out).unwrap());
        }
    }
    assert!(seen.windows(2).all(|pair| pair[0] == pair[1]), "{seen:?}");
}

#[allow(dead_code)]
fn _keep_control_id() {
    let _ = ControlId::Temp;
}

#[test]
fn editing_undoing_and_choosing_again_while_auto_is_pending() {
    if test_support::run_isolated() {
        return;
    }
    let photo = canon();
    let before = sha(&photo);
    let mut h = Headless::new().unwrap();
    h.load_and_wait(&photo, T).unwrap();
    settle(&mut h);
    let len = h.ctrl.history_len();
    let auto = h.ctrl.state().wb_menu.position(&WbPreset::Auto).unwrap();

    // The answer is only read by the event loop, so nothing below can race with it.
    h.ctrl.preset_select(auto);
    h.ctrl.undo();
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::AsShot);
    assert_eq!(h.ctrl.history_len(), len);

    h.ctrl.preset_select(auto);
    h.ctrl.run_command("exposure 0.5");
    assert_eq!(h.ctrl.history_len(), len, "a half-finished Auto reached the history");
    choose_auto(&mut h);
    assert_eq!(h.ctrl.state().auto_wb, AutoWb::Estimated);
    assert_eq!(h.ctrl.state().get(ControlId::Exposure), 0.5);
    assert_eq!(h.ctrl.history_len(), len + 1);
    h.ctrl.undo();
    settle(&mut h);
    assert_eq!(h.ctrl.state().wb_preset, WbPreset::AsShot);
    assert_eq!(h.ctrl.state().get(ControlId::Exposure), 0.0);
    assert_eq!(sha(&photo), before);
}
