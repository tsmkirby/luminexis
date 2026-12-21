use lx_app::{LibraryState, MapState, headless::GpuHeadless};
use lx_library::{Catalogue, Coordinate, FileRecord, PhotoMetadata};
use slint::{
    ComponentHandle, LogicalPosition, Model,
    platform::{PointerEventButton, WindowEvent},
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Instant},
};

fn record(root: &Path, i: u32, gps: Option<Coordinate>) -> FileRecord {
    FileRecord {
        path: root.join(format!("map-{i:05}.jpg")),
        hash: blake3::hash(&i.to_le_bytes()),
        size: 30,
        mtime_ns: 1,
        metadata: PhotoMetadata {
            capture_us: Some(1_736_899_200_000_000 + i64::from(i) * 1_000_000),
            offset_minutes: Some(0),
            gps,
            ..Default::default()
        },
    }
}

fn present(h: &GpuHeadless) {
    h.repaint().unwrap();
    h.ctrl.pump();
    h.repaint().unwrap();
}

fn measure(h: &GpuHeadless, name: &str, mut gesture: impl FnMut(usize)) {
    let state = h.ui.global::<MapState>();
    let mut samples = Vec::new();
    for i in 0..132 {
        let old = state.get_frame_id();
        let start = Instant::now();
        gesture(i);
        h.ctrl.pump();
        h.repaint().unwrap();
        assert_ne!(state.get_frame_id(), old, "{name} frame {i}");
        if i >= 12 {
            samples.push(start.elapsed().as_secs_f64() * 1_000.);
        }
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name}: n={} median {:.3} ms p95 {:.3} ms p99 {:.3} ms max {:.3} ms",
        samples.len(),
        samples[59],
        samples[113],
        samples[118],
        samples[119]
    );
}

#[path = "../../../test-support/mod.rs"]
mod test_support;
#[path = "common/capture.rs"]
mod capture;

#[test]
fn map_to_library_and_catalogue_then_50k_offscreen_frames() {
    if test_support::run_isolated() {
        return;
    }
    let h = GpuHeadless::new().unwrap();
    h.ui.set_reduce_motion(true);
    let tmp = test_support::scratch("map_workspace-");
    let store = tmp.path().join("library");
    let photos = tmp.path().join("photos");
    fs::create_dir(&photos).unwrap();
    let mut catalogue = Catalogue::open(&store).unwrap();
    let initial = Coordinate::new(27., 5.).unwrap();
    let records = [
        record(&photos, 0, Some(initial)),
        record(&photos, 1, Some(initial)),
        record(&photos, 2, Coordinate::new(48., -46.)),
        record(&photos, 3, None),
    ];
    for file in &records {
        image::RgbImage::new(12, 12).save(&file.path).unwrap();
    }
    let hashes: Vec<_> = records
        .iter()
        .map(|f| lx_library::hash_file(&f.path).unwrap())
        .collect();
    let ids = catalogue.import_records(&photos, &records).unwrap();
    h.ctrl.install_library(catalogue).unwrap();
    h.ui.invoke_toggle_library();
    let map = h.ui.global::<MapState>();
    map.invoke_open();
    present(&h);
    assert!(map.get_frame_id() > 0, "{}", map.get_data_message());
    assert_eq!(map.get_scale_label(), "Globe");
    let centre = [map.get_stage_width() / 2., map.get_stage_height() / 2.];
    h.ui.set_reduce_motion(false);
    map.invoke_zoom(2.6, centre[0], centre[1]);
    h.wait(test_support::COMPLETION, |_| {
        map.get_scale_label() == "Globe → Map"
    })
    .unwrap();
    h.wait(test_support::COMPLETION, |_| {
        map.get_scale_label().starts_with("Map")
    })
    .unwrap();
    h.ui.set_reduce_motion(true);
    map.invoke_reset();
    present(&h);
    map.invoke_pick(centre[0], centre[1]);
    assert_eq!(map.get_match_count(), 2);
    assert_eq!(map.get_selected_count(), 2);
    assert!(map.get_location_filter());
    map.invoke_close(0);
    let library = h.ui.global::<LibraryState>();
    assert!(library.get_search_text().starts_with("location:"));
    assert_eq!(library.get_view(), 0);
    assert_eq!(library.get_tiles().row_count(), 2);
    library.invoke_key("c".into());
    assert_eq!(library.get_view(), 1);
    assert_eq!(
        library
            .get_tiles()
            .iter()
            .map(|tile| tile.count)
            .sum::<i32>(),
        2
    );
    map.invoke_open();
    present(&h);
    map.invoke_clear();
    assert_eq!(map.get_match_count(), 4);
    let stage_y = h.ui.get_system_menu_height() + 52.;
    let grab = LogicalPosition::new(map.get_stage_width() + 40., stage_y + 40.);
    let drop = LogicalPosition::new(centre[0] + 80., stage_y + centre[1]);
    h.ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: grab });
    h.ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: grab,
        button: PointerEventButton::Left,
    });
    h.ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: drop });
    h.ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: drop,
        button: PointerEventButton::Left,
    });
    let check = Catalogue::open(&store).unwrap();
    let geo = |i: usize| check.photo(ids[i]).unwrap().unwrap().file.metadata.gps;
    assert_ne!(geo(0), Some(initial), "{}", map.get_message());
    assert_eq!(geo(0), geo(1));

    map.invoke_find_place("Paris France".into());
    assert!(map.get_places().row_data(0).unwrap().starts_with("Paris,"));
    map.invoke_preview_place(0);
    map.invoke_apply_place();
    assert!((geo(0).unwrap().latitude() - 48.86).abs() < 0.1);
    assert_eq!(geo(0), geo(1));
    map.invoke_set_coordinate("45.2, -122.1".into());
    assert_eq!(geo(0), Coordinate::new(45.2, -122.1));

    let gpx = tmp.path().join("track.gpx");
    fs::write(
        &gpx,
        r#"<gpx xmlns="http://www.topografix.com/GPX/1/1"><trk><trkseg>
        <trkpt lat="10" lon="179"><time>2025-01-15T00:00:00Z</time></trkpt>
        <trkpt lat="14" lon="-179"><time>2025-01-15T00:00:02Z</time></trkpt>
        </trkseg></trk></gpx>"#,
    )
    .unwrap();
    let hash = lx_library::hash_file(&gpx).unwrap();
    map.invoke_apply_track(gpx.to_string_lossy().as_ref().into(), "".into());
    assert_eq!(map.get_message(), "Matched 2 of 2 selected photos.");
    assert_eq!(geo(0), Coordinate::new(10., 179.));
    assert_eq!(geo(1), Coordinate::new(12., -180.));
    assert_eq!(lx_library::hash_file(&gpx).unwrap(), hash);
    map.invoke_remove_location();
    assert_eq!(geo(0), None);
    assert_eq!(geo(1), None);
    for (file, hash) in records.iter().zip(hashes) {
        assert_eq!(lx_library::hash_file(&file.path).unwrap(), hash);
        assert!(!file.path.with_extension("xmp").exists());
    }
    map.invoke_close(1);

    let root = tmp.path().join("50k");
    let mut catalogue = Catalogue::open(tmp.path().join("benchmark")).unwrap();
    let cities = [
        [27., 5.],
        [48.86, 2.35],
        [35.68, 139.69],
        [40.71, -74.01],
        [-33.86, 151.21],
        [-33.94, 18.42],
    ];
    let mut seed = 986_123u64;
    let mut sample = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 32) as f64 / (u32::MAX as f64 + 1.)
    };
    let records: Vec<_> = (0..50_000)
        .map(|i| {
            let (lat, lon) = if i % 2 == 0 {
                let [lat, lon] = cities[(i / 2) as usize % cities.len()];
                (lat + 2. * sample() - 1., lon + 2. * sample() - 1.)
            } else {
                (150. * sample() - 75., 360. * sample() - 180.)
            };
            record(&root, i, Coordinate::new(lat, lon))
        })
        .collect();
    catalogue.import_records(&root, &records).unwrap();
    h.ctrl.install_library(catalogue).unwrap();
    map.invoke_open();
    map.invoke_reset();
    present(&h);
    h.wait(test_support::COMPLETION, |_| {
        map.get_scale_label() == "Globe"
    })
    .unwrap();
    let review = std::env::var_os("LX_MAP_REVIEW").map(PathBuf::from);
    if let Some(path) = &review {
        fs::create_dir_all(path).unwrap();
        capture::gpu_screenshot(&h, &path.join("globe.png")).unwrap();
    }
    measure(&h, "globe pan 50k", |i| {
        map.invoke_pan(if i % 2 == 0 { 4. } else { -4. }, 0.)
    });
    map.invoke_zoom(1.4, centre[0], centre[1]);
    present(&h);
    assert_eq!(map.get_scale_label(), "Globe → Map");
    if let Some(path) = &review {
        capture::gpu_screenshot(&h, &path.join("morph.png")).unwrap();
    }
    map.invoke_reset();
    present(&h);
    measure(&h, "projection sweep 50k", |i| {
        let step = i % 132;
        map.invoke_zoom(
            if step < 66 { 2.6 / 66. } else { -2.6 / 66. },
            centre[0],
            centre[1],
        );
    });
    map.invoke_find_place("Cape Town South Africa".into());
    assert!(map.get_places().row_data(0).unwrap().contains("Cape Town"));
    map.invoke_preview_place(0);
    present(&h);
    assert!(map.get_scale_label().starts_with("Map"));
    if let Some(path) = &review {
        capture::gpu_screenshot(&h, &path.join("flat.png")).unwrap();
    }
    measure(&h, "flat pan/zoom 50k", |i| {
        let direction = if i % 2 == 0 { 1. } else { -1. };
        map.invoke_pan(4. * direction, 2. * direction);
        map.invoke_zoom(0.025 * direction, centre[0], centre[1]);
    });
}
