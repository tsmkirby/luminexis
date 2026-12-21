use lx_app::{ImportState, MenuState, headless::Headless};
use lx_library::{Catalogue, Filter, hash_file};
use slint::{ComponentHandle, Model};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[path = "common/capture.rs"]
mod capture;
#[path = "../../../test-support/mod.rs"]
mod test_support;

fn scratch() -> tempfile::TempDir {
    test_support::scratch("import-window-")
}

fn jpeg(seed: u8) -> Vec<u8> {
    let frame = image::RgbImage::from_fn(192, 128, |x, y| {
        let ridge = (x as f32 * 0.045).sin() * 12. + (x as f32 * 0.093).cos() * 5.;
        if y as f32 > 72. + ridge {
            image::Rgb([29 + seed, 64 + (y % 22) as u8, 64 + (x % 23) as u8])
        } else {
            image::Rgb([103 + seed, 127 + (y / 3) as u8, 164 + (x / 8) as u8])
        }
    });
    let mut bytes = Cursor::new(Vec::new());
    frame
        .write_to(&mut bytes, image::ImageFormat::Jpeg)
        .unwrap();
    bytes.into_inner()
}

fn with_exif(seed: u8, date: &[u8; 20]) -> Vec<u8> {
    let body = jpeg(seed);
    let preview = jpeg(seed.saturating_add(16));
    let mut app1 = b"Exif\0\0II\x2a\0\x08\0\0\0".to_vec();
    let entry = |block: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32| {
        block.extend(tag.to_le_bytes());
        block.extend(kind.to_le_bytes());
        block.extend(count.to_le_bytes());
        block.extend(value.to_le_bytes());
    };
    // TIFF offsets are relative to the byte-order field, after the Exif header.
    app1.extend(1u16.to_le_bytes());
    entry(&mut app1, 0x8769, 4, 1, 26);
    app1.extend(44u32.to_le_bytes()); // IFD1 at 44
    app1.extend(1u16.to_le_bytes()); // EXIF IFD at 26
    entry(&mut app1, 0x9003, 2, 20, 86);
    app1.extend(0u32.to_le_bytes());
    app1.extend(3u16.to_le_bytes()); // thumbnail IFD at 44
    entry(&mut app1, 0x0103, 3, 1, 6);
    entry(&mut app1, 0x0201, 4, 1, 106);
    entry(&mut app1, 0x0202, 4, 1, preview.len() as u32);
    app1.extend(0u32.to_le_bytes());
    assert_eq!(app1.len(), 6 + 86);
    app1.extend(date);
    app1.extend(preview);
    let len = (app1.len() + 2) as u16;
    let mut out = vec![0xff, 0xd8, 0xff, 0xe1];
    out.extend(len.to_be_bytes());
    out.extend(app1);
    out.extend_from_slice(&body[2..]);
    out
}

fn write(root: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    test_support::io_retry(|| fs::write(&path, bytes)).unwrap();
    path
}

fn open(app: &Headless, path: &Path, card: bool) {
    app.ui
        .global::<ImportState>()
        .invoke_add_source(path.to_string_lossy().as_ref().into(), card);
}

fn wait(app: &mut Headless) {
    app.wait(test_support::COMPLETION, |h| {
        let state = h.ui.global::<ImportState>();
        !state.get_scanning() && !state.get_working()
    })
    .unwrap();
}

fn names(app: &Headless) -> Vec<String> {
    app.ui
        .global::<ImportState>()
        .get_tiles()
        .iter()
        .map(|tile| tile.name.into())
        .collect()
}

#[test]
fn import_window_sources_selection_filter_and_copy() {
    if test_support::run_isolated() {
        return;
    }
    let temp = scratch();
    let store = temp.path().join("catalogue");
    let mut app = Headless::new().unwrap();
    app.ctrl
        .install_library(Catalogue::open(&store).unwrap())
        .unwrap();
    let loose = write(temp.path(), "loose/loose.jpg", &jpeg(8));
    let first = write(temp.path(), "first/z-folder.jpg", &jpeg(16));
    let nested = write(temp.path(), "first/sub/a-subfolder.jpg", &jpeg(26));
    let second = write(temp.path(), "second/second.jpg", &jpeg(34));
    let dropped = write(temp.path(), "drop/drop.jpg", &jpeg(42));
    let card = temp.path().join("card");
    let raw = write(
        &card,
        "DCIM/100/z-pair.dng",
        &with_exif(53, b"2026:03:04 05:06:07\0"),
    );
    let jpg = write(
        &card,
        "DCIM/100/z-pair.jpg",
        &with_exif(63, b"2026:03:04 05:06:07\0"),
    );
    let ignored = write(&card, "outside-dcim.jpg", &jpeg(70));
    let originals = [
        &loose, &first, &nested, &second, &dropped, &raw, &jpg, &ignored,
    ];
    let before: Vec<_> = originals
        .iter()
        .map(|path| hash_file(path).unwrap())
        .collect();

    let menu = app.ui.global::<MenuState>();
    let file_menu = menu.get_groups().row_data(0).unwrap();
    let entry = file_menu
        .items
        .iter()
        .find(|item| item.title.contains("Import"))
        .unwrap();
    assert_eq!(entry.title, "&Import…");
    menu.invoke_item_selected(entry.id);
    assert!(app.ui.global::<ImportState>().get_opened());

    open(&app, &loose, false);
    open(&app, &temp.path().join("first"), false);
    open(&app, &temp.path().join("second"), false);
    app.ui
        .global::<ImportState>()
        .invoke_drop_path(dropped.to_string_lossy().as_ref().into());
    open(&app, &card, true);
    wait(&mut app);
    assert_eq!(
        names(&app),
        [
            "z-pair.dng",
            "drop.jpg",
            "loose.jpg",
            "second.jpg",
            "z-folder.jpg"
        ]
    );
    app.wait(test_support::COMPLETION, |h| {
        h.ui.global::<ImportState>()
            .get_tiles()
            .row_data(0)
            .unwrap()
            .image
            .size()
            .width
            > 0
    })
    .unwrap();
    let state = app.ui.global::<ImportState>();
    assert!(state.get_summary().starts_with("5 selected · 6 files"));
    state.set_recursive(true);
    state.invoke_rescan();
    wait(&mut app);
    assert_eq!(names(&app).len(), 6);
    assert!(names(&app).iter().any(|name| name == "a-subfolder.jpg"));
    let state = app.ui.global::<ImportState>();
    state.set_by_name(true);
    state.set_prefer_jpeg(true);
    state.invoke_reorder();
    assert_eq!(names(&app)[0], "a-subfolder.jpg");
    assert!(names(&app).iter().any(|name| name == "z-pair.jpg"));
    app.repaint();
    let state = app.ui.global::<ImportState>();
    state.invoke_select(false);
    assert!(state.get_summary().starts_with("0 selected"));
    app.pointer_down(390., 240.);
    app.pointer_up(390., 240.);
    assert!(state.get_tiles().row_data(0).unwrap().selected);
    app.key(" ", true);
    app.key(" ", false);
    assert!(!state.get_tiles().row_data(0).unwrap().selected);
    let rows = state.get_tiles();
    let loose_tile = rows.iter().find(|tile| tile.name == "loose.jpg").unwrap();
    state.invoke_toggle(loose_tile.index);
    assert!(state.get_summary().starts_with("1 selected · 1 file"));
    state.invoke_toggle(loose_tile.index);
    assert!(state.get_summary().starts_with("0 selected"));
    state.invoke_select(true);
    assert!(state.get_summary().starts_with("6 selected · 7 files"));
    state.invoke_select(false);
    state.invoke_toggle(loose_tile.index);
    state.invoke_start();
    wait(&mut app);
    assert!(!names(&app).iter().any(|name| name == "loose.jpg"));
    let state = app.ui.global::<ImportState>();
    assert_eq!(state.get_imported_count(), 1);
    state.set_show_imported(true);
    state.invoke_reorder();
    let loose_tile = state
        .get_tiles()
        .iter()
        .find(|tile| tile.name == "loose.jpg")
        .unwrap();
    assert!(loose_tile.imported);
    assert!(!loose_tile.selected);
    state.invoke_select(true);
    assert!(state.get_summary().starts_with("5 selected · 6 files"));

    let review = std::env::var_os("LX_IMPORT_REVIEW").map(PathBuf::from);
    app.wait(test_support::COMPLETION, |h| {
        h.ui.global::<ImportState>()
            .get_tiles()
            .iter()
            .all(|t| t.image.size().width > 0)
    })
    .unwrap();
    if let Some(review) = &review {
        capture::write_png(&review.join("import-add.png"), &app.render()).unwrap();
    }

    let dest = temp.path().join("primary");
    let backup = temp.path().join("backup");
    fs::create_dir(&dest).unwrap();
    fs::create_dir(&backup).unwrap();
    let state = app.ui.global::<ImportState>();
    state.set_copy_mode(true);
    state.set_backup_enabled(true);
    state.set_destination(dest.to_string_lossy().as_ref().into());
    state.set_backup(backup.to_string_lossy().as_ref().into());
    state.set_filename("{hour}{minute}{second}-{sequence}-{name}.{ext}".into());
    state.invoke_select(false);
    let pair = state
        .get_tiles()
        .iter()
        .find(|tile| tile.name == "z-pair.jpg")
        .unwrap();
    state.invoke_toggle(pair.index);
    assert!(state.get_example().contains("050607-0001-z-pair.jpg"));
    if let Some(review) = &review {
        // Start the Fluent buttons' 150 ms color transition before capturing.
        app.repaint();
        std::thread::sleep(Duration::from_millis(170));
        capture::write_png(&review.join("import-copy.png"), &app.render()).unwrap();
    }
    let started = Instant::now();
    app.ui.global::<ImportState>().invoke_start();
    wait(&mut app);
    eprintln!(
        "paired verified copy with backup and catalogue refresh: {:?}",
        started.elapsed()
    );
    let state = app.ui.global::<ImportState>();
    assert!(
        state.get_last_result().contains("2 added"),
        "{}",
        state.get_last_result()
    );
    for (ext, hash) in [("dng", before[5]), ("jpg", before[6])] {
        let relative = format!("2026/2026-03-04/050607-0001-z-pair.{ext}");
        assert_eq!(hash_file(&dest.join(&relative)).unwrap(), hash);
        assert_eq!(hash_file(&backup.join(&relative)).unwrap(), hash);
    }
    let cat = Catalogue::open(&store).unwrap();
    assert_eq!(cat.query(&Filter::default()).unwrap().len(), 3);
    for (path, expected) in originals.into_iter().zip(before) {
        assert_eq!(hash_file(path).unwrap(), expected);
    }
    state.invoke_close();
    app.key_special(slint::platform::Key::Control, true);
    app.key("k", true);
    app.key("k", false);
    app.key_special(slint::platform::Key::Control, false);
    app.repaint();
    assert!(app.ui.get_cmd_open());
    for letter in ["i", "m", "p", "o", "r", "t"] {
        app.key(letter, true);
        app.key(letter, false);
    }
    app.key_special(slint::platform::Key::Return, true);
    app.key_special(slint::platform::Key::Return, false);
    assert!(app.ui.global::<ImportState>().get_opened());
}

#[test]
fn ten_thousand_preview_keeps_offscreen_input_responsive_and_cancels() {
    if test_support::run_isolated() {
        return;
    }
    let temp = scratch();
    let folder = temp.path().join("bulk");
    let data = jpeg(1);
    fs::create_dir(&folder).unwrap();
    let original = blake3::hash(&data);
    let files: Vec<_> = (0..10_000)
        .map(|index| {
            let path = folder.join(format!("frame-{index:05}.jpg"));
            test_support::io_retry(|| fs::write(&path, &data)).unwrap();
            assert_eq!(hash_file(&path).unwrap(), original);
            path
        })
        .collect();
    let mut app = Headless::new().unwrap();
    let store = temp.path().join("catalogue");
    app.ctrl
        .install_library(Catalogue::open(&store).unwrap())
        .unwrap();
    app.ui
        .global::<ImportState>()
        .invoke_drop_path(folder.to_string_lossy().as_ref().into());
    let start = Instant::now();
    app.wait(Duration::from_secs(30), |h| {
        h.ui.global::<ImportState>()
            .get_status()
            .starts_with("Reading photo metadata")
    })
    .unwrap();
    let state = app.ui.global::<ImportState>();
    assert!(state.get_scanning());
    let interaction = Instant::now();
    state.set_by_name(true);
    state.invoke_reorder();
    app.repaint();
    let input_time = interaction.elapsed();
    assert!(input_time < Duration::from_millis(500), "{input_time:?}");
    assert!(app.ui.global::<ImportState>().get_scanning());
    wait(&mut app);
    eprintln!(
        "10,000-JPEG scan: {:?}; sort input + software repaint during scan: {input_time:?}",
        start.elapsed()
    );
    let state = app.ui.global::<ImportState>();
    assert_eq!(state.get_page_label(), "1–24 of 10000");
    assert_eq!(state.get_tiles().row_count(), 24);
    state.invoke_change_page(1);
    assert_eq!(state.get_page_label(), "25–48 of 10000");
    let destination = temp.path().join("cancelled-copy");
    fs::create_dir(&destination).unwrap();
    state.set_destination(destination.to_string_lossy().as_ref().into());
    state.set_copy_mode(true);
    state.invoke_options_changed();
    state.invoke_start();
    assert!(state.get_working());
    state.invoke_cancel();
    app.wait(Duration::from_secs(30), |h| {
        !h.ui.global::<ImportState>().get_working()
    })
    .unwrap();
    let state = app.ui.global::<ImportState>();
    assert!(state.get_last_result().starts_with("Cancelled · 0 added"));
    assert_eq!(fs::read_dir(&destination).unwrap().count(), 0);
    assert!(
        Catalogue::open(&store)
            .unwrap()
            .query(&Filter::default())
            .unwrap()
            .is_empty()
    );
    state.invoke_rescan();
    app.wait(Duration::from_secs(30), |h| {
        h.ui.global::<ImportState>()
            .get_status()
            .starts_with("Reading photo metadata")
    })
    .unwrap();
    let cancelled = Instant::now();
    app.ui.global::<ImportState>().invoke_cancel();
    wait(&mut app);
    eprintln!("10,000-JPEG scan cancellation: {:?}", cancelled.elapsed());
    let state = app.ui.global::<ImportState>();
    assert_eq!(state.get_status(), "Preview cancelled");
    assert!(!state.get_ready());
    for path in files {
        assert_eq!(hash_file(&path).unwrap(), original);
    }
}
