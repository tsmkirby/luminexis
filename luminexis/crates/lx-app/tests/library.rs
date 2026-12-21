use lx_app::{
    LibraryState,
    headless::Headless,
    library::{LibraryModel, View},
};
use lx_library::{
    Catalogue, Decision, FileRecord, Flag, PhotoMetadata, Thumbnail, colour_signature, hash_file,
};
use slint::{ComponentHandle, Model, platform::Key};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn record(root: &Path, i: usize) -> FileRecord {
    let day = i / 30;
    let session = i % 30 / 15;
    let burst = i % 15 / 3;
    FileRecord {
        path: root.join(format!("Frame-{i:05}.jpg")),
        hash: blake3::hash(&i.to_le_bytes()),
        size: 100,
        mtime_ns: 1,
        metadata: PhotoMetadata {
            camera: "Synthetic camera".into(),
            orientation: 1,
            width: 256,
            height: 170,
            capture_us: Some(
                1_775_000_000_000_000
                    + day as i64 * 86_400_000_000
                    + session as i64 * 3_600_000_000
                    + burst as i64 * 90_000_000
                    + (i % 3) as i64 * 400_000,
            ),
            ..Default::default()
        },
    }
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;
use capture::write_png;

#[test]
fn catalogue_navigation_and_scale() {
    let temp = test_support::scratch("library-");
    let mut cat = Catalogue::open(temp.path()).unwrap();
    let source = Path::new("synthetic");
    let records: Vec<_> = (0..50_000).map(|i| record(source, i)).collect();
    cat.import_records(source, &records).unwrap();
    cat.regroup().unwrap();
    let start = Instant::now();
    let mut model = LibraryModel::new(cat).unwrap();
    eprintln!("50k initial model: {:?}", start.elapsed());
    let first = model.culler.selected.unwrap();
    model.key("5").unwrap();
    model.key("p").unwrap();
    model.key("6").unwrap();
    assert_eq!(
        model.catalogue.decision(first).unwrap(),
        Decision {
            rating: 5,
            flag: Flag::Pick,
            label: Some("red".into())
        }
    );
    model.key("[").unwrap();
    assert_eq!(model.catalogue.decision(first).unwrap().label, None);
    model.key("]").unwrap();
    assert_eq!(
        model.catalogue.decision(first).unwrap().label.as_deref(),
        Some("red")
    );
    model.key("n").unwrap();
    assert_ne!(model.culler.selected, Some(first));
    model.key("previous").unwrap();
    assert_eq!(model.culler.selected, Some(first));
    model.key(" ").unwrap();
    assert_eq!(model.tiles().len(), 3);
    model.key("escape").unwrap();
    model.set_filter(2).unwrap();
    assert_eq!(model.order, vec![first]);
    model.search("Frame-00000").unwrap();
    assert_eq!(model.order, vec![first]);
    model.search("missing").unwrap();
    assert!(model.order.is_empty());
    model.search("").unwrap();
    model.set_filter(1).unwrap();
    let unreviewed = model.culler.selected.unwrap();
    model.key("4").unwrap();
    assert_ne!(model.culler.selected, Some(unreviewed));
    model.key("[").unwrap();
    assert_eq!(model.photos[&unreviewed].decision.rating, 0);
    model.key("]").unwrap();
    assert_eq!(model.photos[&unreviewed].decision.rating, 4);
    model.set_filter(0).unwrap();
    model.key("z").unwrap();
    assert!(model.tiles().len() <= 28);
    assert_eq!(model.tiles().iter().map(|t| t.count).sum::<usize>(), 50_000);
    let start = Instant::now();
    for i in 0..100 {
        model.scrub(i as f32 / 100.);
        assert!(model.tiles().len() <= 28);
    }
    eprintln!("50k scrub + layout, mean: {:?}", start.elapsed() / 100);
    for term in [
        "rating>=3",
        r#"camera:"Synthetic camera""#,
        "iso>=3200",
        "Frame-0",
    ] {
        let start = Instant::now();
        model.preview_search(term).unwrap();
        let toggle = start.elapsed();
        let _ = model
            .index
            .counts_with_base(&model.chips, &model.base_chips().unwrap())
            .unwrap();
        eprintln!(
            "50k model {term}: order {toggle:?}; including counts {:?}",
            start.elapsed()
        );
    }
    model.search("").unwrap();

    model.key("g").unwrap();
    assert_eq!(model.view, View::Grid);
    model.key("c").unwrap();
    assert_eq!(model.view, View::Colour);
    assert!(model.tiles().len() <= 72);
}

fn landscape(i: usize) -> image::DynamicImage {
    let angle = i as f64 * 0.27;
    let palette = |l: f64, chroma: f64, a: f64| {
        let xyz = lx_chroma::colour::oklab_to_xyz([l, chroma * a.cos(), chroma * a.sin()]);
        image::Rgb(
            lx_chroma::colour::xyz_to_linear_srgb(xyz)
                .map(|v| (lx_chroma::colour::srgb_encode(v.clamp(0., 1.)) * 255.) as u8),
        )
    };
    let img = image::RgbImage::from_fn(256, 170, |x, y| {
        let x = x as f64 * 96. / 256.;
        let y = y as f64 * 64. / 170.;
        let horizon = 33. + 5. * ((x / 13.) + angle).sin();
        let dx = x - 55. - (i % 3) as f64 * 4.;
        let dy = y - 24.;
        if dx * dx + dy * dy < 64. {
            palette(0.77, 0.15, angle + 2.)
        } else if y < horizon {
            palette(0.72 - y / 280., 0.11, angle + 1.7)
        } else {
            palette(0.42 - (y - 33.) / 180., 0.13, angle)
        }
    });
    image::DynamicImage::ImageRgb8(img)
}

fn synthetic_catalogue(temp: &Path) -> Catalogue {
    let source = temp.join("photos");
    let store = temp.join("catalogue");
    std::fs::create_dir_all(&source).unwrap();
    let mut cat = Catalogue::open(&store).unwrap();
    let cache = store.join("thumbnails/v1/256");
    std::fs::create_dir_all(&cache).unwrap();
    let mut records = Vec::new();
    let mut signatures = Vec::new();
    for i in 0..180 {
        let mut r = record(&source, i);
        let img = landscape(i);
        img.save(&r.path).unwrap();
        r.hash = hash_file(&r.path).unwrap();
        r.size = std::fs::metadata(&r.path).unwrap().len() as i64;
        let cached = cache.join(format!("{}-1.jpg", r.hash));
        test_support::io_retry(|| std::fs::copy(&r.path, &cached)).unwrap();
        signatures.push(Thumbnail {
            path: cached,
            hash: r.hash,
            colour: colour_signature(&img),
        });
        records.push(r);
    }
    let ids = cat.import_records(&source, &records).unwrap();
    cat.regroup().unwrap();
    for (i, (id, signature)) in ids.into_iter().zip(signatures).enumerate() {
        cat.save_signature(&signature).unwrap();
        if i % 11 == 0 || i % 7 == 0 || i % 5 == 0 {
            cat.set_decision(
                id,
                &Decision {
                    rating: (i % 6) as u8,
                    flag: if i % 11 == 0 {
                        Flag::Reject
                    } else if i % 7 == 0 {
                        Flag::Pick
                    } else {
                        Flag::None
                    },
                    label: None,
                },
            )
            .unwrap();
        }
    }
    cat
}

fn press(h: &Headless, key: &str) {
    h.key(key, true);
    h.key(key, false);
}
fn capture(h: &mut Headless, name: &str) {
    h.wait(test_support::COMPLETION, |h| {
        let state = h.ui.global::<LibraryState>();
        state.get_stage_generation() == state.get_requested_generation()
            && state.get_stage_image().size().width > 0
            && state
                .get_tiles()
                .iter()
                .all(|tile| tile.image.size().width > 0)
    })
    .unwrap();
    let dir = lx_app::data_dir().join("shots");
    std::fs::create_dir_all(&dir).unwrap();
    write_png(&dir.join(format!("library-{name}.png")), &h.render()).unwrap();
}

fn compare_prototype() {
    let dir = lx_app::data_dir().join("shots");
    let prototype = image::open(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/readme/library-time-river.png"),
    )
    .unwrap()
    .to_rgb8();
    let river = image::open(dir.join("library-river.png"))
        .unwrap()
        .to_rgb8();
    let (width, height) = prototype.dimensions();
    let river =
        image::imageops::resize(&river, width, height, image::imageops::FilterType::Lanczos3);
    let mut comparison = image::RgbImage::new(width * 2, height);
    image::imageops::replace(&mut comparison, &prototype, 0, 0);
    image::imageops::replace(&mut comparison, &river, i64::from(width), 0);
    comparison.save(dir.join("library-comparison.png")).unwrap();
}

#[test]
fn offscreen_library_modes_and_import() {
    if test_support::run_isolated() {
        return;
    }
    let parent = lx_app::data_dir();
    std::fs::create_dir_all(&parent).unwrap();
    let temp = tempfile::tempdir_in(parent).unwrap();
    let mut h = Headless::new().unwrap();
    h.ctrl
        .install_library(synthetic_catalogue(temp.path()))
        .unwrap();
    h.render();
    let menu_height = h.ui.get_system_menu_height();
    h.pointer_down(165., 24. + menu_height);
    h.pointer_up(165., 24. + menu_height);
    assert!(h.ui.get_library_mode());
    h.render();
    h.key_special(Key::Delete, true);
    h.key_special(Key::Delete, false);
    assert!(h.ui.global::<LibraryState>().get_delete_open());
    assert!(
        h.ui.global::<LibraryState>()
            .get_delete_summary()
            .contains("1 photos")
    );
    h.key_special(Key::Return, true);
    h.key_special(Key::Return, false);
    assert!(!h.ui.global::<LibraryState>().get_delete_open());
    h.render();
    h.pointer_down(1100., 1040.);
    h.pointer_up(1100., 1040.);
    assert!(h.ui.global::<LibraryState>().get_position() > 0.5);
    let extent = h.ui.global::<LibraryState>().get_extent();
    h.scroll(750., 145. + menu_height, 60.);
    assert!(h.ui.global::<LibraryState>().get_extent() < extent);
    press(&h, "-");
    let before_drag = h.ui.global::<LibraryState>().get_position();
    h.pointer_down(750., 145. + menu_height);
    h.pointer_move(600., 145. + menu_height);
    h.pointer_up(600., 145. + menu_height);
    assert!(h.ui.global::<LibraryState>().get_position() > before_drag);
    h.ui.global::<LibraryState>().invoke_scrub(0.42);
    capture(&mut h, "river");
    compare_prototype();
    let position = h.ui.global::<LibraryState>().get_position();
    h.key_special(Key::F2, true);
    h.key_special(Key::F2, false);
    assert!(!h.ui.get_library_mode());
    h.key_special(Key::F2, true);
    h.key_special(Key::F2, false);
    assert_eq!(h.ui.global::<LibraryState>().get_position(), position);
    press(&h, " ");
    assert!(h.ui.global::<LibraryState>().get_expanded());
    capture(&mut h, "burst");
    press(&h, " ");
    press(&h, "5");
    assert!(
        h.ui.global::<LibraryState>()
            .get_decision()
            .contains("★★★★★")
    );
    press(&h, "p");
    h.ui.global::<LibraryState>().invoke_filter_by(2);
    capture(&mut h, "culling");
    h.ui.global::<LibraryState>().invoke_filter_by(0);
    h.key_special(Key::Alt, true);
    press(&h, "3");
    h.key_special(Key::Alt, false);
    assert_eq!(
        h.ui.global::<LibraryState>().get_filter_chips().row_count(),
        1
    );
    h.ui.global::<LibraryState>()
        .invoke_toggle_chip("kind:jpeg".into(), false);
    assert_eq!(
        h.ui.global::<LibraryState>().get_filter_chips().row_count(),
        2
    );
    assert!(
        h.ui.global::<LibraryState>()
            .get_shown_count()
            .contains(" / 180 shown")
    );
    h.ui.global::<LibraryState>().invoke_filter_facet(0);
    h.ui.global::<LibraryState>().set_filter_open(true);
    capture(&mut h, "filters");
    h.ui.global::<LibraryState>().set_filter_open(false);
    h.ui.global::<LibraryState>()
        .invoke_save_filter("Rated JPEG".into());
    assert_eq!(
        h.ui.global::<LibraryState>()
            .get_saved_filters()
            .row_count(),
        1
    );
    h.ui.global::<LibraryState>()
        .invoke_search("unknown-field:bad".into());
    assert!(
        h.ui.global::<LibraryState>()
            .get_message()
            .contains("Unknown filter field")
    );
    h.ui.global::<LibraryState>().invoke_search("".into());
    h.ui.global::<LibraryState>().invoke_open_filter(0, false);
    assert_eq!(
        h.ui.global::<LibraryState>().get_filter_chips().row_count(),
        2
    );
    h.key_special(Key::Control, true);
    press(&h, "a");
    h.key_special(Key::Control, false);
    assert!(h.ui.global::<LibraryState>().get_selection_count() > 1);
    h.key_special(Key::Control, true);
    h.key_special(Key::Delete, true);
    h.key_special(Key::Delete, false);
    h.key_special(Key::Control, false);
    assert!(h.ui.global::<LibraryState>().get_delete_open());
    capture(&mut h, "delete-dialog");
    h.ui.global::<LibraryState>().invoke_delete_cancel();
    h.key_special(Key::Shift, true);
    h.key_special(Key::Delete, true);
    h.key_special(Key::Delete, false);
    h.key_special(Key::Shift, false);
    assert_eq!(h.ui.global::<LibraryState>().get_delete_mode(), 2);
    h.ui.global::<LibraryState>().invoke_delete_confirm();
    assert!(h.ui.global::<LibraryState>().get_delete_open());
    h.ui.global::<LibraryState>().invoke_delete_cancel();
    h.ui.global::<LibraryState>().invoke_request_delete(0);
    h.ui.global::<LibraryState>().invoke_delete_confirm();
    h.wait(test_support::COMPLETION, |h| {
        !h.ui.global::<LibraryState>().get_delete_open()
    })
    .unwrap();
    assert!(
        h.ui.global::<LibraryState>()
            .get_shown_count()
            .starts_with("0 /")
    );
    h.ui.global::<LibraryState>().invoke_undo_removal();
    assert!(
        h.ui.global::<LibraryState>()
            .get_shown_count()
            .ends_with(" / 180 shown")
    );
    h.ui.global::<LibraryState>().invoke_search("".into());

    h.ui.global::<LibraryState>().invoke_filter_by(0);
    press(&h, "g");
    assert_eq!(h.ui.global::<LibraryState>().get_view(), 3);
    capture(&mut h, "grid");
    press(&h, "c");
    assert_eq!(h.ui.global::<LibraryState>().get_view(), 1);
    capture(&mut h, "constellation");

    // Folder injection uses a disposable copy; originals are hashed before and after.
    let original = PathBuf::from(lx_app::DEFAULT_RAW);
    let before = hash_file(&original).unwrap();
    let input = temp.path().join("import");
    std::fs::create_dir(&input).unwrap();
    let copy = input.join(original.file_name().unwrap());
    test_support::io_retry(|| std::fs::copy(&original, &copy)).unwrap();
    let neighbour = input.join("Burst-neighbour.NEF");
    test_support::io_retry(|| std::fs::copy(&original, &neighbour)).unwrap();
    h.ui.global::<LibraryState>()
        .invoke_import_folder(input.to_string_lossy().as_ref().into());
    h.wait(test_support::COMPLETION, |h| {
        !h.ui.global::<LibraryState>().get_importing()
    })
    .unwrap();
    assert!(
        h.ui.global::<LibraryState>()
            .get_message()
            .contains("Imported 2")
    );
    assert_eq!(hash_file(&original).unwrap(), before);
    assert_eq!(hash_file(&copy).unwrap(), before);
    assert_eq!(hash_file(&neighbour).unwrap(), before);
    assert_eq!(std::fs::read_dir(&input).unwrap().count(), 2);

    // Cancellation rolls back the scan even when the folder is injected.
    let cancel_folder = temp.path().join("cancel");
    std::fs::create_dir(&cancel_folder).unwrap();
    for i in 0..30 {
        std::fs::copy(
            temp.path().join("photos/Frame-00000.jpg"),
            cancel_folder.join(format!("cancel-{i}.jpg")),
        )
        .unwrap();
    }
    h.ui.global::<LibraryState>()
        .invoke_import_folder(cancel_folder.to_string_lossy().as_ref().into());
    h.ui.global::<LibraryState>().invoke_cancel_import();
    h.wait(test_support::COMPLETION, |h| {
        !h.ui.global::<LibraryState>().get_importing()
    })
    .unwrap();
    assert!(
        h.ui.global::<LibraryState>()
            .get_message()
            .contains("cancelled")
    );
    assert_eq!(hash_file(&original).unwrap(), before);

    // Opening an actual catalogue photo enters Develop via its normal load.
    h.ui.global::<LibraryState>().invoke_search(
        original
            .file_name()
            .unwrap()
            .to_string_lossy()
            .as_ref()
            .into(),
    );
    h.ui.global::<LibraryState>().invoke_request_delete(1);
    assert_eq!(h.ui.global::<LibraryState>().get_related_count(), 1);
    h.ui.global::<LibraryState>().set_include_related(true);
    h.ui.global::<LibraryState>().invoke_delete_include();
    capture(&mut h, "delete-dialog");
    h.ui.global::<LibraryState>().invoke_delete_cancel();
    h.ui.global::<LibraryState>().invoke_open_photo();
    assert!(!h.ui.get_library_mode());
    h.wait(test_support::COMPLETION, |h| h.ctrl.is_loaded())
        .unwrap();
    assert!(h.ui.get_roll_burst());
    assert_eq!(h.ui.get_roll_photos().row_count(), 2);
    h.wait(test_support::COMPLETION, |h| {
        h.ui.get_roll_photos()
            .iter()
            .all(|frame| frame.image.size().width > 0)
    })
    .unwrap();
    h.key_special(Key::F2, true);
    h.key_special(Key::F2, false);
    assert!(h.ui.get_library_mode());
    assert!(h.ui.global::<LibraryState>().get_title().contains("Nikon"));
    assert_eq!(hash_file(&original).unwrap(), before);
    assert_eq!(hash_file(&copy).unwrap(), before);
    assert_eq!(hash_file(&neighbour).unwrap(), before);
    assert_eq!(std::fs::read_dir(&input).unwrap().count(), 2);

    // Exercise the actual Slint viewport against a 50k synthetic catalogue.
    // Metadata-only records use placeholder tiles until visible previews exist.
    h.key_special(Key::F2, true);
    h.key_special(Key::F2, false);
    let mut scale = Catalogue::open(temp.path().join("scale")).unwrap();
    let records: Vec<_> = (0..50_000)
        .map(|i| record(Path::new("synthetic"), i))
        .collect();
    scale
        .import_records(Path::new("synthetic"), &records)
        .unwrap();
    scale.regroup().unwrap();
    h.ctrl.install_library(scale).unwrap();
    h.key_special(Key::F2, true);
    h.key_special(Key::F2, false);
    press(&h, "z");
    assert!(
        h.ui.global::<LibraryState>()
            .get_progress()
            .contains("50000")
    );
    assert!(h.ui.global::<LibraryState>().get_tiles().row_count() <= 28);
    for term in [r#"camera:"Synthetic camera""#, "rating>=3", "Frame-0"] {
        let input = Instant::now();
        h.ui.global::<LibraryState>().invoke_search(term.into());
        eprintln!(
            "50k Slint filter {term}: callback including counts {:?}",
            input.elapsed()
        );
    }
    h.ui.global::<LibraryState>().invoke_search("".into());
    let start = Instant::now();
    let mut input_time = Duration::ZERO;
    for i in 0..10 {
        let input = Instant::now();
        h.ui.global::<LibraryState>().invoke_scrub(i as f32 / 9.);
        input_time += input.elapsed();
        h.wait(test_support::COMPLETION, |h| {
            let state = h.ui.global::<LibraryState>();
            state.get_requested_generation() == state.get_stage_generation()
        })
        .unwrap();
        eprintln!("50k input to displayed texture: {:?}", input.elapsed());
        h.render();
    }
    eprintln!("50k Slint scrub input only, mean: {:?}", input_time / 10);
    eprintln!(
        "50k Slint scrub + software frame, mean: {:?}",
        start.elapsed() / 10
    );
    // Exercise the other wgpu views on the same 50k catalogue, after the small
    // and River gates have passed. Zoom in to one burst for comparison.
    for key in ["c", "r", "+", "+", "+", "+", "+", "+", "+", "+", "+", " "] {
        let input = Instant::now();
        press(&h, key);
        h.wait(test_support::COMPLETION, |h| {
            let state = h.ui.global::<LibraryState>();
            state.get_requested_generation() == state.get_stage_generation()
        })
        .unwrap();
        eprintln!(
            "50k view/zoom {key:?} input to displayed texture: {:?}",
            input.elapsed()
        );
    }
    assert!(h.ui.global::<LibraryState>().get_expanded());
}

#[test]
#[ignore = "explicit headless shared-device 50k presentation timing"]
fn library_gpu_presentation_50k() {
    if test_support::run_isolated() {
        return;
    }
    let temp = test_support::scratch("library-");
    let mut scale = Catalogue::open(temp.path()).unwrap();
    let records: Vec<_> = (0..50_000)
        .map(|i| record(Path::new("synthetic"), i))
        .collect();
    scale
        .import_records(Path::new("synthetic"), &records)
        .unwrap();
    scale.regroup().unwrap();
    let h = lx_app::headless::GpuHeadless::new().unwrap();
    h.ctrl.install_library(scale).unwrap();
    let key = |text: slint::SharedString| {
        h.ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
        h.ui.window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
    };
    key(Key::F2.into());
    key("z".into());
    let state = h.ui.global::<LibraryState>();
    assert!(state.get_progress().contains("50000"));
    for i in 0..10 {
        let start = Instant::now();
        state.invoke_scrub(i as f32 / 9.0);
        h.wait(test_support::COMPLETION, |_| {
            state.get_requested_generation() == state.get_stage_generation()
        })
        .unwrap();
        let ready = start.elapsed();
        let paint = h.repaint_timed().unwrap();
        eprintln!(
            "50k shared GPU input ready {ready:?}, presented offscreen {:?}, {paint:?}",
            start.elapsed()
        );
    }
}

#[test]
fn selection_shared_between_library_views() {
    let temp = test_support::scratch("library-");
    let mut c = Catalogue::open(temp.path()).unwrap();
    let records: Vec<_> = (0..6).map(|i| record(Path::new("synthetic"), i)).collect();
    let ids = c.import_records(Path::new("synthetic"), &records).unwrap();
    let mut model = LibraryModel::new(c).unwrap();
    model.select(ids[0]);
    model.select_modified(ids[3], true, false);
    assert_eq!(model.selection.ids().len(), 4);
    for key in ["g", "c", "l", "r"] {
        model.key(key).unwrap();
        assert_eq!(model.selection.ids().len(), 4);
    }
    model.select_modified(ids[1], false, true);
    assert_eq!(model.selection.ids().len(), 3);
    model.key("select-all").unwrap();
    assert_eq!(model.selection.ids().len(), 6);
    model.key("3").unwrap();
    for id in &ids {
        assert_eq!(model.catalogue.decision(*id).unwrap().rating, 3);
    }
    model.key("[").unwrap();
    for id in &ids {
        assert_eq!(model.catalogue.decision(*id).unwrap().rating, 0);
    }
    model.key("]").unwrap();
    for id in &ids {
        assert_eq!(model.catalogue.decision(*id).unwrap().rating, 3);
    }
}
