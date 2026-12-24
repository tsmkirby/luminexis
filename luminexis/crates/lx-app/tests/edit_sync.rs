use lx_app::headless::{EXPO, Headless, write_png};
use lx_app::{
    EditSyncState, ExportState, LibraryState,
    controller::{CmdOutcome, same_edit},
};
use lx_library::{Catalogue, EditStep, FileRecord, PhotoMetadata, hash_file};
use lx_semantic::{
    Band, ControlId, Grade, GradeRange, MixerChannel, MixerId, RenderingCharacter, SemanticState,
    defringe, masks, sharpening, transfer::Group,
};
use slint::{ComponentHandle, Model, platform::Key};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

#[path = "../../../test-support/mod.rs"]
mod test_support;

fn run_isolated() -> bool {
    // The Native renderer supports editing these self-contained JPEG fixtures.
    test_support::run_isolated_with(|command| {
        command.env("LX_TEST_RENDER_ENGINE", "native");
    })
}

fn command(scene: &Headless, text: &str) {
    assert!(
        matches!(scene.ctrl.run_command(text), CmdOutcome::Applied(_)),
        "{text}"
    );
}

fn chord(scene: &Headless, modifier: Key, key: &str) {
    scene.key_special(Key::Control, true);
    scene.key_special(modifier, true);
    scene.key(key, true);
    scene.key(key, false);
    scene.key_special(modifier, false);
    scene.key_special(Key::Control, false);
}

fn capture(scene: &mut Headless, name: &str) {
    if let Some(dir) = std::env::var_os("LX_EDIT_SYNC_SCREENSHOTS") {
        let path = PathBuf::from(dir).join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_png(&path, &scene.render()).unwrap();
    }
}

fn seed(
    catalogue: &mut Catalogue,
    photo: i64,
    path: &Path,
    root: &SemanticState,
    state: &SemanticState,
) {
    let root = root.encode_edit(None).unwrap();
    let state = state.encode_edit(None).unwrap();
    catalogue
        .save_edit(
            Some((photo, path)),
            None,
            0,
            1,
            &[
                EditStep {
                    id: 0,
                    parent: None,
                    label: "Opened".into(),
                    timestamp_us: 0,
                    state: &root,
                },
                EditStep {
                    id: 1,
                    parent: Some(0),
                    label: "Fixture adjustments".into(),
                    timestamp_us: 1,
                    state: &state,
                },
            ],
        )
        .unwrap();
}

fn history(catalogue: &Catalogue, photo: i64) -> lx_library::SavedHistory<SemanticState> {
    let history = catalogue
        .load_edit_history(photo, SemanticState::decode_edit)
        .unwrap();
    assert!(!history.recovered);
    history
}

fn fixture(dir: &Path, count: usize) -> Vec<FileRecord> {
    fs::create_dir_all(dir).unwrap();
    (0..count)
        .map(|index| {
            let path = dir.join(format!("Photo {index:02}.jpg"));
            image::RgbImage::from_fn(240, 160, |x, y| {
                image::Rgb([(x / 2) as u8 + 15, y as u8 + 18, ((x + y) / 3) as u8 + 22])
            })
            .save(&path)
            .unwrap();
            FileRecord {
                hash: hash_file(&path).unwrap(),
                size: fs::metadata(&path).unwrap().len() as i64,
                mtime_ns: 0,
                path,
                metadata: PhotoMetadata {
                    width: 240,
                    height: 160,
                    orientation: 1,
                    capture_us: Some(index as i64 * 600_000_000),
                    ..Default::default()
                },
            }
        })
        .collect()
}

fn settle(scene: &mut Headless) {
    scene
        .wait(test_support::COMPLETION, |scene| {
            !scene.ui.global::<EditSyncState>().get_busy()
        })
        .unwrap();
    scene.ctrl.flush_history().unwrap();
}

#[test]
fn copy_groups_from_develop_and_paste_with_shortcuts() {
    if run_isolated() {
        return;
    }
    let sources = lx_app::data_dir().join("sources");
    let records = fixture(&sources, 2);
    let mut catalogue = Catalogue::open_default().unwrap();
    let ids = catalogue.import_records(&sources, &records).unwrap();
    let root = SemanticState::default();
    let mut state = root.clone();
    state.baseline.exposure = 0.25;
    state.as_shot_xy = (0.31, 0.32);
    state.set(ControlId::Exposure, 0.85);
    state.set(ControlId::Contrast, 23.0);
    state.set(ControlId::Temp, 11.0);
    state.set_mixer(MixerId::new(Band::Red, MixerChannel::Hue), 5.0);
    state.set_live_wheel_grade(
        GradeRange::Midtones,
        Grade {
            hue: 21.0,
            chroma: 0.1,
            luminance: 0.05,
        },
    );
    state.set_sharpening(sharpening::Control::Radius, 1.8);
    state.set_defringe(defringe::Control::PurpleCenter, 280.0);
    state.set_character(RenderingCharacter::AgX);
    state.mask_layers.push(masks::Layer::new(41));
    let mut geometry = lx_semantic::geometry::Edit::default();
    geometry.set_crop([0.1, 0.2, 0.9, 0.8]);
    geometry.aspect = lx_semantic::geometry::Aspect::ThreeTwo;
    geometry.turn(true);
    state.set_geometry(geometry);
    seed(&mut catalogue, ids[0], &records[0].path, &root, &state);
    let mut scene = Headless::new().unwrap();
    let ui = scene.ui.clone_strong();
    scene
        .ctrl
        .install_library(Catalogue::open_default().unwrap())
        .unwrap();
    for group in Group::ALL.into_iter().filter(|group| group.available()) {
        scene
            .load_and_wait(&records[0].path, test_support::COMPLETION)
            .unwrap();
        scene.ui.invoke_focus_keys();
        chord(&scene, Key::Shift, "C");
        let dialog = ui.global::<EditSyncState>();
        assert!(dialog.get_open());
        assert!(
            !dialog
                .get_groups()
                .row_data(Group::Masks as usize)
                .unwrap()
                .checked
        );
        let crop_row = dialog
            .get_groups()
            .row_data(Group::CropGeometry as usize)
            .unwrap();
        assert!(crop_row.available, "Crop and geometry must be offered");
        assert!(
            !crop_row.checked,
            "Crop and geometry must open unticked: a batch copies it only when ticked"
        );
        if matches!(group, Group::Light) {
            capture(&mut scene, "copy-settings.png");
        }
        for candidate in Group::ALL {
            dialog.invoke_toggle(candidate as i32, candidate.bit() == group.bit());
        }
        dialog.invoke_confirm();
        scene
            .load_and_wait(&records[1].path, test_support::COMPLETION)
            .unwrap();
        let before = scene.ctrl.state();
        chord(&scene, Key::Shift, "V");
        settle(&mut scene);
        let after = scene.ctrl.state();
        assert!(
            !same_edit(&before, &after),
            "{} produced no edit",
            group.name()
        );
        let mut expected = before.clone();
        expected.transfer_from(&state, group.bit(), None);
        assert!(
            same_edit(&after, &expected),
            "{} changed an unrelated setting",
            group.name()
        );
        if matches!(group, Group::Light | Group::Colour) {
            let module = if matches!(group, Group::Light) {
                "exposure"
            } else {
                "channelmixerrgb"
            };
            let writes = |s: &SemanticState| {
                s.compose()
                    .into_iter()
                    .filter(|write| write.module == module)
                    .collect::<Vec<_>>()
            };
            assert_eq!(writes(&after), writes(&state));
        }
        scene.ui.invoke_undo();
        settle(&mut scene);
        assert!(same_edit(&scene.ctrl.state(), &before));
        scene.ui.invoke_redo();
        settle(&mut scene);
        assert!(same_edit(&scene.ctrl.state(), &after));
    }
    chord(&scene, Key::Alt, "V");
    settle(&mut scene);
    assert_eq!(scene.ctrl.state().get(ControlId::Exposure), 0.85);
    // The seeded root plus one committed step per available group.
    assert_eq!(history(&catalogue, ids[1]).steps.len(), 1 + Group::ALL.iter().filter(|g| g.available()).count());
    for record in records {
        assert_eq!(hash_file(&record.path).unwrap(), record.hash);
    }
}

#[test]
fn default_copy_and_auto_sync_leave_the_destination_crop_alone() {
    if run_isolated() {
        return;
    }
    let sources = lx_app::data_dir().join("sources");
    let records = fixture(&sources, 2);
    let mut catalogue = Catalogue::open_default().unwrap();
    let ids = catalogue.import_records(&sources, &records).unwrap();
    let root = SemanticState::default();
    let mut source = root.clone();
    source.set(ControlId::Exposure, 0.9);
    let mut source_geometry = lx_semantic::geometry::Edit::default();
    source_geometry.set_crop([0.05, 0.05, 0.45, 0.55]);
    source_geometry.turn(true);
    source.set_geometry(source_geometry);
    seed(&mut catalogue, ids[0], &records[0].path, &root, &source);
    // The destination carries its own crop before either command runs.
    let mut own = root.clone();
    let mut own_geometry = lx_semantic::geometry::Edit::default();
    own_geometry.set_crop([0.3, 0.2, 0.95, 0.9]);
    own.set_geometry(own_geometry);
    seed(&mut catalogue, ids[1], &records[1].path, &root, &own);

    let mut scene = Headless::new().unwrap();
    let ui = scene.ui.clone_strong();
    scene
        .ctrl
        .install_library(Catalogue::open_default().unwrap())
        .unwrap();

    // Copy the source through the chooser's defaults, then paste.
    scene
        .load_and_wait(&records[0].path, test_support::COMPLETION)
        .unwrap();
    scene.ui.invoke_focus_keys();
    chord(&scene, Key::Shift, "C");
    let dialog = ui.global::<EditSyncState>();
    let checked: Vec<bool> = dialog
        .get_groups()
        .iter()
        .map(|row| row.checked)
        .collect();
    assert_eq!(
        checked,
        Group::ALL
            .into_iter()
            .map(|group| lx_semantic::transfer::DEFAULT_GROUPS & group.bit() != 0)
            .collect::<Vec<_>>(),
        "the chooser does not open with the batch defaults"
    );
    assert!(!checked[Group::CropGeometry as usize]);
    assert!(!checked[Group::Masks as usize]);
    dialog.invoke_confirm();
    settle(&mut scene);
    scene
        .load_and_wait(&records[1].path, test_support::COMPLETION)
        .unwrap();
    chord(&scene, Key::Shift, "V");
    settle(&mut scene);
    let pasted = scene.ctrl.state();
    assert_eq!(pasted.geometry(), own_geometry, "a plain paste moved the destination crop");
    assert_eq!(pasted.get(ControlId::Exposure), 0.9, "the plain paste dropped Exposure");

    // Auto Sync needs a filmstrip with the source active and the target
    // selected, so shift-select both.
    let paths: Vec<_> = records.iter().map(|record| record.path.clone()).collect();
    scene.ctrl.set_photo_roll(paths);
    scene
        .load_and_wait(&records[0].path, test_support::COMPLETION)
        .unwrap();
    scene.ui.invoke_roll_select_modified(1, true, false);
    command(&scene, "Auto Sync");
    dialog.invoke_confirm();
    assert!(dialog.get_auto_sync());
    let source_crop = scene.ctrl.state().geometry();
    command(&scene, "Rotate Right");
    settle(&mut scene);
    let turned = scene.ctrl.state().geometry();
    assert_eq!(turned.quarter_turns, source_crop.quarter_turns + 1);
    scene.ctrl.control_commit(EXPO, 1.2);
    settle(&mut scene);
    let target = history(&catalogue, ids[1]);
    let synced = target.steps.iter().find(|step| step.id == target.cursor).unwrap();
    assert_eq!(synced.state.get(ControlId::Exposure), 1.2, "Auto Sync dropped the changed control");
    assert_eq!(synced.state.geometry(), own_geometry, "Auto Sync with the default groups moved the crop");
    for record in records {
        assert_eq!(hash_file(&record.path).unwrap(), record.hash);
    }
}

#[test]
fn library_batch_auto_sync_export_and_navigator_restart() {
    let data = lx_app::data_dir();
    if std::env::var_os("LX_EDIT_SYNC_REOPEN").is_some() {
        let mut scene = Headless::new().unwrap();
        assert_eq!(scene.ui.get_navigator_mode(), 2);
        scene
            .load_and_wait(&data.join("sources/Photo 01.jpg"), test_support::COMPLETION)
            .unwrap();
        assert_eq!(scene.ctrl.state().get(ControlId::Exposure), 1.4);
        return;
    }
    if run_isolated() {
        return;
    }
    let sources = data.join("sources");
    let records = fixture(&sources, 21);
    let mut catalogue = Catalogue::open_default().unwrap();
    let ids = catalogue.import_records(&sources, &records).unwrap();
    let root = SemanticState::default();
    let mut state = root.clone();
    state.set(ControlId::Exposure, 0.8);
    seed(&mut catalogue, ids[0], &records[0].path, &root, &state);
    let mut scene = Headless::new().unwrap();
    let ui = scene.ui.clone_strong();
    scene
        .ctrl
        .install_library(Catalogue::open_default().unwrap())
        .unwrap();
    scene.ui.invoke_toggle_library();
    let library = ui.global::<LibraryState>();
    library.invoke_key("g".into());
    library.invoke_select(0);
    scene.wait(test_support::COMPLETION, |_| library.get_preview().size().width > 0).unwrap();
    command(&scene, "Copy Settings");
    scene.ui.global::<EditSyncState>().invoke_confirm();
    settle(&mut scene);
    library.invoke_key("select-all".into());
    assert_eq!(library.get_selection_count(), 21);
    let start = Instant::now();
    chord(&scene, Key::Shift, "S");
    assert!(scene.ui.global::<EditSyncState>().get_open());
    capture(&mut scene, "sync-settings.png");
    let commit = Instant::now();
    scene.ui.global::<EditSyncState>().invoke_confirm();
    settle(&mut scene);
    eprintln!(
        "20 photo sync completed in {:?} after chooser confirmation ({:?} including chooser)",
        commit.elapsed(),
        start.elapsed()
    );
    for &id in &ids[1..] {
        let h = history(&catalogue, id);
        assert_eq!(h.steps.len(), 2);
        assert_eq!(h.steps[1].state.get(ControlId::Exposure), 0.8);
        assert_eq!(h.cursor, 1);
    }
    command(&scene, "Undo");
    settle(&mut scene);
    assert!(
        ids[1..]
            .iter()
            .all(|id| history(&catalogue, *id).cursor == 0)
    );
    command(&scene, "Redo");
    settle(&mut scene);
    assert!(
        ids[1..]
            .iter()
            .all(|id| history(&catalogue, *id).cursor == 1)
    );
    scene.ui.invoke_toggle_library();
    let paths: Vec<_> = records.iter().map(|r| r.path.clone()).collect();
    scene.ctrl.set_photo_roll(paths);
    scene
        .load_and_wait(&records[0].path, test_support::COMPLETION)
        .unwrap();
    scene.ui.invoke_roll_select_modified(20, true, false);
    command(&scene, "Auto Sync");
    scene.ui.global::<EditSyncState>().invoke_confirm();
    assert!(scene.ui.global::<EditSyncState>().get_auto_sync());
    let start = Instant::now();
    scene.ctrl.control_commit(EXPO, 1.4);
    settle(&mut scene);
    eprintln!("21 photo Auto Sync completed in {:?}", start.elapsed());
    assert!(ids.iter().all(|id| history(&catalogue, *id).cursor == 2));
    scene.ui.invoke_undo();
    settle(&mut scene);
    assert!(ids.iter().all(|id| history(&catalogue, *id).cursor == 1));
    scene.ui.invoke_redo();
    settle(&mut scene);
    assert!(ids.iter().all(|id| history(&catalogue, *id).cursor == 2));
    command(&scene, "Auto Sync");
    assert!(!scene.ui.global::<EditSyncState>().get_auto_sync());

    scene.ui.invoke_roll_selected(1);
    scene
        .wait(test_support::COMPLETION, |scene| {
            scene.ctrl.state().get(ControlId::Exposure) == 1.4 && scene.ui.get_has_image()
        })
        .unwrap();
    scene.ui.invoke_focus_keys();
    assert!(!scene.ui.get_navigator_active());
    chord(&scene, Key::Alt, "N");
    assert!(scene.ui.get_navigator_active());
    capture(&mut scene, "navigator-show-fit.png");
    command(&scene, "Navigator Auto");
    assert!(!scene.ui.get_navigator_active());
    scene.ui.invoke_menu_zoom(2.0);
    assert!(scene.ui.get_navigator_active());
    chord(&scene, Key::Alt, "N");
    assert!(!scene.ui.get_navigator_active());
    capture(&mut scene, "navigator-hide-zoom.png");

    let export = ui.global::<ExportState>();
    let destination = data.join("export");
    export.invoke_open(0);
    export.set_destination(destination.to_string_lossy().as_ref().into());
    export.set_format(4);
    export.invoke_enqueue(false);
    scene
        .wait(test_support::COMPLETION, |scene| {
            scene
                .ui
                .global::<ExportState>()
                .get_rows()
                .row_data(0)
                .is_some_and(|row| !row.active)
        })
        .unwrap();
    assert!(
        export
            .get_rows()
            .row_data(0)
            .unwrap()
            .status
            .starts_with("Saved ")
    );
    let edited = image::open(destination.join("Photo 01.png"))
        .unwrap()
        .to_rgb8();
    export.invoke_close(1);
    scene.ui.invoke_toggle_library();
    library.invoke_key("select-all".into());
    command(&scene, "Reset Settings");
    settle(&mut scene);
    for &id in &ids {
        let h = history(&catalogue, id);
        let current = h.steps.iter().find(|step| step.id == h.cursor).unwrap();
        assert!(same_edit(&current.state, &h.steps[0].state));
    }
    scene.ui.invoke_toggle_library();
    export.invoke_open(0);
    export.set_destination(destination.to_string_lossy().as_ref().into());
    export.invoke_enqueue(false);
    scene
        .wait(test_support::COMPLETION, |_| {
            destination.join("Photo 01-1.png").is_file()
        })
        .unwrap();
    scene
        .wait(test_support::COMPLETION, |scene| {
            scene
                .ui
                .global::<ExportState>()
                .get_rows()
                .iter()
                .all(|row| !row.active)
        })
        .unwrap();
    let reset = image::open(destination.join("Photo 01-1.png"))
        .unwrap()
        .to_rgb8();
    assert_ne!(reset.as_raw(), edited.as_raw());
    eprintln!("Synced export decoded RGB blake3 {}", blake3::hash(edited.as_raw()));
    export.invoke_close(0);
    command(&scene, "Undo");
    settle(&mut scene);
    for &id in &ids {
        let h = history(&catalogue, id);
        assert_eq!(h.cursor, 2);
        let current = h.steps.iter().find(|step| step.id == h.cursor).unwrap();
        assert_eq!(current.state.get(ControlId::Exposure), 1.4);
    }
    drop(ui);
    drop(scene);
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "library_batch_auto_sync_export_and_navigator_restart",
            "--nocapture",
        ])
        .env("LX_EDIT_SYNC_REOPEN", "1")
        .status()
        .unwrap();
    assert!(status.success());
    for record in records {
        assert_eq!(hash_file(&record.path).unwrap(), record.hash);
    }
}
