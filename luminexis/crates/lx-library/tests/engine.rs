use image::{DynamicImage, Rgb, RgbImage};
use lx_library::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};
struct FakeMetadata;
impl MetadataReader for FakeMetadata {
    fn read(&self, _: &Path) -> Result<PhotoMetadata> {
        Ok(PhotoMetadata {
            camera: "camera".into(),
            capture_us: Some(1),
            orientation: 1,
            ..Default::default()
        })
    }
}
struct Raster;
impl ThumbnailRenderer for Raster {
    fn render(&self, path: &Path, _: u32) -> Result<DynamicImage> {
        Ok(image::open(path)?)
    }
}
struct BridgeRenderer(lx_dtbridge::Engine);
fn bridge_thumb(engine: &lx_dtbridge::Engine, path: &Path, edge: u32) -> Result<DynamicImage> {
    let id = engine.load(path)?;
    let frame = engine.render(id, lx_dtbridge::RenderSize::Fit(edge, edge))?;
    preview_from_linear_rec2020(frame.w, frame.h, &frame.data)
}
impl ThumbnailRenderer for BridgeRenderer {
    fn render(&self, path: &Path, edge: u32) -> Result<DynamicImage> {
        bridge_thumb(&self.0, path, edge)
    }
}
fn record(i: i64) -> FileRecord {
    FileRecord {
        path: PathBuf::from(format!("synthetic/{i:05}.jpg")),
        hash: blake3::hash(&i.to_le_bytes()),
        size: 100,
        mtime_ns: 1,
        metadata: PhotoMetadata {
            camera: "camera".into(),
            lens: "lens".into(),
            capture_us: Some(i * 500_000),
            orientation: 1,
            ..Default::default()
        },
    }
}
#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn catalogue_culling_persistence() {
    let temp = test_support::scratch("engine-");
    let mut c = Catalogue::open(temp.path()).unwrap();
    let ids = c
        .import_records(Path::new("synthetic"), &[record(1), record(2), record(3)])
        .unwrap();
    c.regroup().unwrap();
    assert_eq!(c.roots().unwrap(), vec![PathBuf::from("synthetic")]);
    assert_eq!(c.deck(ids[0]).unwrap(), ids);
    let mut model = Culler::default();
    model.refresh(&c).unwrap();
    assert_eq!(model.selected, Some(ids[0]));
    model.execute(&c, CullCommand::Rate(4)).unwrap();
    model.execute(&c, CullCommand::Flag(Flag::Pick)).unwrap();
    model
        .execute(&c, CullCommand::Label(Some("red".into())))
        .unwrap();
    model.execute(&c, CullCommand::Undo).unwrap();
    assert_eq!(c.decision(ids[0]).unwrap().label, None);
    model.execute(&c, CullCommand::Redo).unwrap();
    assert_eq!(c.decision(ids[0]).unwrap().label.as_deref(), Some("red"));
    model.execute(&c, CullCommand::NextUnrated).unwrap();
    assert_eq!(model.selected, Some(ids[1]));
    model.execute(&c, CullCommand::Previous).unwrap();
    assert_eq!(model.selected, Some(ids[0]));
    assert_eq!(
        c.query(&Filter {
            min_rating: Some(4),
            flag: Some(Flag::Pick),
            label: Some("red".into()),
            camera: Some("camera".into()),
            lens: Some("lens".into()),
            from_us: Some(0),
            until_us: Some(1_000_000),
            ..Default::default()
        })
        .unwrap(),
        vec![ids[0]]
    );
    assert_eq!(
        c.query(&Filter {
            collapse_bursts: true,
            ..Default::default()
        })
        .unwrap()
        .len(),
        1
    );
    c.set_tag(ids[0], "travel", true).unwrap();
    c.link_edit(ids[0], "history", 3).unwrap();
    drop(c);
    let c = Catalogue::open(temp.path()).unwrap();
    assert_eq!(c.tags(ids[0]).unwrap(), vec!["travel"]);
    assert_eq!(c.edits(ids[0]).unwrap(), vec![("history".into(), 3)]);
    assert_eq!(c.decision(ids[0]).unwrap().rating, 4);
}
#[test]
fn migrates_v1_catalogue() {
    let temp = test_support::scratch("engine-");
    let db = rusqlite::Connection::open(temp.path().join("catalogue.sqlite3")).unwrap();
    db.execute_batch(include_str!("../src/schema.sql")).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    db.execute("INSERT INTO roots(id,path) VALUES (1,'synthetic')", [])
        .unwrap();
    db.execute(
        "INSERT INTO photos(id,root_id,path,hash,size,mtime_ns,camera,lens,width,height,orientation,rating)
         VALUES (1,1,'synthetic/old.jpg',zeroblob(32),100,1,'camera','lens',100,50,1,4)",
        [],
    ).unwrap();
    drop(db);
    let c = Catalogue::open(temp.path()).unwrap();
    let photo = c.photo(1).unwrap().unwrap();
    assert_eq!(photo.decision.rating, 4);
    assert!(!photo.bracket);
    drop(c);
    let db = rusqlite::Connection::open(temp.path().join("catalogue.sqlite3")).unwrap();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 5);
}

#[test]
fn gps_edits_survive_import_and_filter_cache_is_updated() {
    let temp = test_support::scratch("engine-");
    let mut catalogue = Catalogue::open(temp.path()).unwrap();
    let west = Coordinate::new(50., -123.).unwrap();
    let east = Coordinate::new(48., 140.).unwrap();
    let mut photo = record(1);
    photo.metadata.gps = Some(west);
    let ids = catalogue.import_records(Path::new("synthetic"), &[photo.clone(), record(2)]).unwrap();
    let id = ids[0];
    let west_chip = MapCell::at(12, west).chip();
    let east_chip = MapCell::at(12, east).chip();
    assert_eq!(Chip::parse(&west_chip.term()).unwrap(), [west_chip.clone()]);
    assert!(Chip::parse("location:99/0/0").is_err());
    let mut index = FilterIndex::load(&catalogue).unwrap();
    assert_eq!(index.matching(std::slice::from_ref(&west_chip)).unwrap(), [id]);
    assert!(catalogue.set_locations(&[(id, Some(east)), (-999, Some(east))]).is_err());
    assert_eq!(catalogue.photo(id).unwrap().unwrap().file.metadata.gps, Some(west));
    catalogue.set_locations(&[(id, Some(east))]).unwrap();
    index.update_location(id, Some(east));
    assert!(index.matching(&[west_chip]).unwrap().is_empty());
    assert_eq!(index.matching(std::slice::from_ref(&east_chip)).unwrap(), [id]);
    catalogue.import_records(Path::new("synthetic"), &[photo.clone()]).unwrap();
    assert_eq!(catalogue.photo(id).unwrap().unwrap().file.metadata.gps, Some(east));
    catalogue.set_locations(&[(id, None)]).unwrap();
    catalogue.import_records(Path::new("synthetic"), &[photo]).unwrap();
    let reread = catalogue.photo(id).unwrap().unwrap();
    assert!(reread.gps_override);
    assert_eq!(reread.file.metadata.gps, None);
    assert!(FilterIndex::load(&catalogue).unwrap().matching(&[east_chip]).unwrap().is_empty());
}

#[test]
fn camera_and_lens_are_stored_as_text() {
    let temp = test_support::scratch("engine-");
    let mut c = Catalogue::open(temp.path()).unwrap();
    let mut f = record(1);
    f.metadata.camera = "Nikon D\u{fffd}750".into();
    f.metadata.lens = "50 mm".into();
    let id = c.import_records(Path::new("synthetic"), &[f]).unwrap()[0];
    c.regroup().unwrap();
    drop(c);
    let db = rusqlite::Connection::open(temp.path().join("catalogue.sqlite3")).unwrap();
    let types: (String, String) = db
        .query_row(
            "SELECT typeof(camera),typeof(lens) FROM photos WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(types, ("text".into(), "text".into()));
    assert!(
        db.execute("UPDATE photos SET camera=X'FF' WHERE id=?", [id])
            .is_err()
    );
    // Simulate a legacy v2 catalogue with metadata previously stored as bytes.
    db.execute_batch(
        "DROP TRIGGER photos_metadata_text_insert;
        DROP TRIGGER photos_metadata_text_update;
        DROP TABLE edit_heads;
        DROP TABLE edit_steps;
        ALTER TABLE photos DROP COLUMN latitude;
        ALTER TABLE photos DROP COLUMN longitude;
        ALTER TABLE photos DROP COLUMN gps_override;
        ALTER TABLE photos DROP COLUMN gps_read;
        PRAGMA user_version=2;
        UPDATE photos SET camera=X'4E696B6F6EFF',lens=X'3530206D6D';",
    )
    .unwrap();
    drop(db);
    let mut c = Catalogue::open(temp.path()).unwrap();
    c.regroup().unwrap();
    let metadata = c.photo(id).unwrap().unwrap().file.metadata;
    assert_eq!(metadata.camera, "Nikon\u{fffd}");
    assert_eq!(metadata.lens, "50 mm");
    assert_eq!(
        c.query(&Filter {
            camera: Some(metadata.camera),
            ..Default::default()
        })
        .unwrap(),
        vec![id]
    );
}
#[test]
fn scan_move_remove_modify_cancel() {
    let temp = test_support::scratch("engine-");
    let root = temp.path().join("source");
    fs::create_dir(&root).unwrap();
    let a = root.join("a.jpg");
    test_support::io_retry(|| fs::write(&a, b"one")).unwrap();
    let mut c = Catalogue::open(temp.path().join("store")).unwrap();
    assert_eq!(c.scan(&root, &FakeMetadata, |_, _| true).unwrap().added, 1);
    let id = c.query(&Filter::default()).unwrap()[0];
    c.set_decision(
        id,
        &Decision {
            rating: 5,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        c.scan(&root, &FakeMetadata, |_, _| true).unwrap().unchanged,
        1
    );
    let b = root.join("b.jpg");
    test_support::io_retry(|| fs::rename(&a, &b)).unwrap();
    assert_eq!(c.scan(&root, &FakeMetadata, |_, _| true).unwrap().moved, 1);
    assert_eq!(c.photo(id).unwrap().unwrap().decision.rating, 5);
    test_support::io_retry(|| fs::write(&b, b"changed")).unwrap();
    assert_eq!(
        c.scan(&root, &FakeMetadata, |_, _| true).unwrap().modified,
        1
    );
    test_support::io_retry(|| fs::write(&a, b"new")).unwrap();
    assert!(
        c.scan(&root, &FakeMetadata, |_, _| false)
            .unwrap()
            .cancelled
    );
    assert_eq!(c.query(&Filter::default()).unwrap(), vec![id]);
    test_support::io_retry(|| fs::remove_file(&b)).unwrap();
    assert_eq!(
        c.scan(&root, &FakeMetadata, |_, _| true).unwrap().removed,
        1
    );
    assert!(!c.photo(id).unwrap().unwrap().present);
}
#[test]
fn time_groups() {
    let (a, offset) = capture_time("2026:12:19 10:30:00", "123456789", "-05:00");
    let (b, _) = capture_time("2026:12:19 15:30:00", "123456", "+00:00");
    assert_eq!(a, b);
    assert_eq!(offset, Some(-300));
    let frames = vec![
        Frame {
            id: 1,
            time: 0,
            offset_minutes: None,
            camera: "A".into(),
            exposure: Some(0.01),
        },
        Frame {
            id: 2,
            time: 500_000,
            offset_minutes: None,
            camera: "A".into(),
            exposure: Some(0.02),
        },
        Frame {
            id: 3,
            time: 800_000,
            offset_minutes: None,
            camera: "B".into(),
            exposure: None,
        },
        Frame {
            id: 4,
            time: SESSION_GAP_US + 1_000_000,
            offset_minutes: None,
            camera: "B".into(),
            exposure: None,
        },
    ];
    let groups = group_frames(frames);
    assert_eq!(groups[1].burst, 1);
    assert!(groups[0].bracket);
    assert_eq!(groups[2].burst, 3);
    assert_eq!(groups[3].session, 4);
}
#[test]
fn thumbnails_and_colour() {
    let temp = test_support::scratch("engine-");
    let path = temp.path().join("red.jpg");
    RgbImage::from_pixel(1200, 600, Rgb([255, 0, 0]))
        .save(&path)
        .unwrap();
    let original = hash_file(&path).unwrap();
    let mut c = Catalogue::open(temp.path().join("store")).unwrap();
    let exiv = Exiv2::new(r"C:\msys64\ucrt64\bin\exiv2.exe");
    let mut metadata = exiv.read(&path).unwrap();
    metadata.orientation = 6;
    let f = FileRecord {
        path: path.clone(),
        hash: original,
        size: fs::metadata(&path).unwrap().len() as i64,
        mtime_ns: 0,
        metadata,
    };
    let ids = c.import_records(temp.path(), &[f.clone()]).unwrap();
    let cache = ThumbnailCache::new(&c, exiv, Arc::new(Raster));
    let mut thumbs = Vec::new();
    cache.visible_first(
        [ThumbnailRequest {
            file: f.clone(),
            size: ThumbnailSize::Grid,
        }],
        [ThumbnailRequest {
            file: f,
            size: ThumbnailSize::Detail,
        }],
        2,
        1,
        |r| thumbs.push(r.unwrap()),
    );
    assert_eq!(thumbs.len(), 2);
    for t in thumbs {
        c.save_signature(&t).unwrap();
        assert!(t.colour[1] > 0.15);
        assert!(t.path.starts_with(c.store()));
    }
    assert_eq!(hash_file(&path).unwrap(), original);
    assert!(c.photo(ids[0]).unwrap().unwrap().colour.is_some());
    let oriented = orient(DynamicImage::ImageRgb8(RgbImage::new(10, 20)), 6);
    assert_eq!((oriented.width(), oriented.height()), (20, 10));
}
#[test]
fn scale_50k() {
    let temp = test_support::scratch("engine-");
    let mut c = Catalogue::open(temp.path()).unwrap();
    let records: Vec<_> = (0..50_000).map(record).collect();
    let t = Instant::now();
    c.import_records(Path::new("synthetic"), &records).unwrap();
    let import = t.elapsed();
    let t = Instant::now();
    let groups = c.regroup().unwrap();
    let grouping = t.elapsed();
    assert_eq!(groups.len(), 50_000);
    let t = Instant::now();
    let ids = c
        .query(&Filter {
            camera: Some("camera".into()),
            min_rating: Some(0),
            ..Default::default()
        })
        .unwrap();
    let filter = t.elapsed();
    assert_eq!(ids.len(), 50_000);
    let mut model = Culler::default();
    model.refresh(&c).unwrap();
    let t = Instant::now();
    model.execute(&c, CullCommand::NextUnrated).unwrap();
    let next = t.elapsed();
    assert_eq!(model.selected, Some(ids[1]));
    eprintln!(
        "50k import {import:?}; grouping {grouping:?}; filter {filter:?}; next-unrated {next:?}"
    );
}
struct OriginalGuard(PathBuf, blake3::Hash);
impl Drop for OriginalGuard {
    fn drop(&mut self) {
        assert_eq!(hash_file(&self.0).unwrap(), self.1);
    }
}
#[test]
fn corpus_copies() {
    let root = Path::new(r"C:\Dev\LUMINEXIS_data\corpus\nikon");
    if !root.is_dir() {
        eprintln!("Corpus unavailable");
        return;
    }
    let temp = test_support::scratch("engine-");
    let source = temp.path().join("source");
    fs::create_dir(&source).unwrap();
    let mut originals = Vec::new();
    let mut files: Vec<_> = fs::read_dir(root)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| supported(p))
        .collect();
    files.sort();
    for p in files.into_iter().take(2) {
        let hash = hash_file(&p).unwrap();
        let copy = source.join(p.file_name().unwrap());
        originals.push(OriginalGuard(p, hash));
        test_support::io_retry(|| fs::copy(&originals.last().unwrap().0, &copy)).unwrap();
        assert_eq!(hash_file(&copy).unwrap(), hash);
    }
    assert_eq!(originals.len(), 2);
    let exiv = Exiv2::new(r"C:\msys64\ucrt64\bin\exiv2.exe");
    let mut c = Catalogue::open(temp.path().join("store")).unwrap();
    assert_eq!(c.scan(&source, &exiv, |_, _| true).unwrap().added, 2);
    for id in c.query(&Filter::default()).unwrap() {
        let p = c.photo(id).unwrap().unwrap();
        assert!(!p.file.metadata.camera.is_empty());
        assert!(p.file.metadata.width > 0);
        assert!(p.file.metadata.capture_us.is_some());
        let cache = ThumbnailCache::new(&c, exiv.clone(), Arc::new(Raster));
        for size in [ThumbnailSize::Grid, ThumbnailSize::Detail] {
            let thumb = cache
                .generate(&ThumbnailRequest {
                    file: p.file.clone(),
                    size,
                })
                .unwrap();
            let img = image::open(&thumb.path).unwrap();
            assert_eq!(img.width().max(img.height()), size.edge());
            c.save_signature(&thumb).unwrap();
        }
        assert_eq!(hash_file(&p.file.path).unwrap(), p.file.hash);
    }
    assert_eq!(fs::read_dir(&source).unwrap().count(), 2);
}

#[test]
fn bridge_render_fallback() {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target");
    fs::create_dir_all(&target).unwrap();
    let temp = tempfile::Builder::new()
        .prefix("lx-library-")
        .tempdir_in(target)
        .unwrap();
    let source = temp.path().join("source.jpg");
    RgbImage::from_pixel(400, 200, Rgb([80, 120, 160]))
        .save(&source)
        .unwrap();
    let hash = hash_file(&source).unwrap();
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../runtime/darktable");
    let engine = lx_dtbridge::Engine::start(
        runtime,
        temp.path().join("config"),
        temp.path().join("cache"),
    )
    .unwrap();
    let exiv = Exiv2::new(r"C:\msys64\ucrt64\bin\exiv2.exe");
    let c = Catalogue::open(temp.path().join("store")).unwrap();
    let file = FileRecord {
        path: source.clone(),
        hash,
        size: fs::metadata(&source).unwrap().len() as i64,
        mtime_ns: 0,
        metadata: exiv.read(&source).unwrap(),
    };
    let raw = Path::new(
        r"C:\Dev\LUMINEXIS_data\corpus\nikon\Nikon_-_D750_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    );
    if raw.is_file() {
        let guard = OriginalGuard(raw.to_owned(), hash_file(raw).unwrap());
        let copy = temp.path().join("fallback.NEF");
        test_support::io_retry(|| fs::copy(raw, &copy)).unwrap();
        assert_eq!(hash_file(&copy).unwrap(), guard.1);
        let rendered = bridge_thumb(&engine, &copy, 256).unwrap();
        assert_eq!(rendered.width().max(rendered.height()), 256);
        assert_eq!(hash_file(&copy).unwrap(), guard.1);
    }
    let cache = ThumbnailCache::new(&c, exiv, Arc::new(BridgeRenderer(engine)));
    let thumb = cache
        .generate(&ThumbnailRequest {
            file,
            size: ThumbnailSize::Grid,
        })
        .unwrap();
    let img = image::open(thumb.path).unwrap();
    assert_eq!(img.width().max(img.height()), 256);
    assert_eq!(hash_file(&source).unwrap(), hash);
    assert!(!source.with_extension("jpg.xmp").exists());

    // Recreate the CPU-side phase after a native RAW render, with the bridge
    // still alive inside the cache but idle. No GPU or additional bridge
    // calls are involved in this catalogue transaction.
    let mut scale = Catalogue::open(temp.path().join("idle-bridge-catalogue")).unwrap();
    let records: Vec<_> = (0..50_000).map(record).collect();
    let ids = scale
        .import_records(Path::new("synthetic"), &records)
        .unwrap();
    scale.regroup().unwrap();
    for id in ids {
        assert_eq!(
            scale.photo(id).unwrap().unwrap().file.metadata.camera,
            "camera"
        );
    }
    drop(cache);
}

#[test]
fn indexed_filters_and_facet_counts_at_50k() {
    let temp = test_support::scratch("engine-");
    let mut c = Catalogue::open(temp.path()).unwrap();
    let records: Vec<_> = (0..50_000)
        .map(|i| {
            let mut r = record(i);
            r.metadata.camera = if i % 2 == 0 { "Nikon" } else { "Canon" }.into();
            r.metadata.iso = Some(if i % 4 == 0 { 6400. } else { 100. });
            r
        })
        .collect();
    let ids = c.import_records(Path::new("synthetic"), &records).unwrap();
    c.set_decision(
        ids[0],
        &Decision {
            rating: 4,
            flag: Flag::Pick,
            label: Some("purple".into()),
        },
    )
    .unwrap();
    c.link_edit(ids[0], "history", 1).unwrap();
    let mut index = FilterIndex::load(&c).unwrap();
    assert_eq!(
        index
            .matching(&Chip::parse("camera:Nikon iso>=3200").unwrap())
            .unwrap()
            .len(),
        12_500
    );
    assert_eq!(
        index
            .matching(&Chip::parse("camera:Nikon camera:Canon !flag:pick").unwrap())
            .unwrap()
            .len(),
        49_999
    );
    assert_eq!(
        index
            .matching(&Chip::parse("edited:yes label:purple rating>=3").unwrap())
            .unwrap(),
        vec![ids[0]]
    );
    assert!(Chip::parse("unknown:foo").is_err());
    assert!(Chip::parse("iso>=banana").is_err());
    let chips = Chip::parse("camera:Nikon").unwrap();
    assert_eq!(index.counts(&chips).unwrap()[&Facet::Rating]["4"], 1);
    assert_eq!(
        index.counts(&chips).unwrap()[&Facet::Camera]["canon"],
        25_000
    );
    index.update_decision(ids[0], &Decision::default());
    assert!(
        index
            .matching(&Chip::parse("flag:pick").unwrap())
            .unwrap()
            .is_empty()
    );
    for query in [
        "camera:Nikon",
        "rating>=3",
        "iso>=3200",
        "synthetic",
        "edited:yes",
    ] {
        let chips = Chip::parse(query).unwrap();
        let start = Instant::now();
        let matches = index.matching(&chips).unwrap();
        let toggle = start.elapsed();
        let _counts = index.counts(&chips).unwrap();
        eprintln!(
            "{query}: {} matches, toggle {:?}, with counts {:?}",
            matches.len(),
            toggle,
            start.elapsed()
        );
    }
}

#[test]
fn saved_filters_persist_and_recent_filters_are_bounded() {
    let temp = test_support::scratch("engine-");
    let c = Catalogue::open(temp.path()).unwrap();
    let mut filter = SavedFilter {
        query: "iso>=3200".into(),
        sort: "capture".into(),
        view: Some("river".into()),
        decision: 2,
    };
    c.save_filter("Low light", &filter).unwrap();
    for n in 0..12 {
        filter.query = format!("iso>={n}");
        c.remember_filter(&filter).unwrap();
    }
    filter.query = "iso>=5".into();
    c.remember_filter(&filter).unwrap();
    drop(c);
    let c = Catalogue::open(temp.path()).unwrap();
    assert_eq!(c.saved_filters().unwrap()[0].1.query, "iso>=3200");
    let recent = c.recent_filters().unwrap();
    assert_eq!(recent.len(), 10);
    assert_eq!(recent[0], filter);
    assert_eq!(recent.iter().filter(|f| **f == filter).count(), 1);
}

#[test]
fn selection_range_toggle_and_matching() {
    let order = [5, 8, 2, 4, 1];
    let mut selection = Selection::default();
    selection.click(&order, 8, false, false);
    selection.click(&order, 4, true, false);
    assert_eq!(selection.ids().len(), 3);
    assert!(selection.contains(8) && selection.contains(2) && selection.contains(4));
    selection.click(&order, 2, false, true);
    assert!(!selection.contains(2));
    selection.all(&order);
    assert_eq!(selection.ids().len(), 5);
    selection.retain_matching(&[5, 2]);
    assert_eq!(selection.ids().len(), 2);
}

#[test]
fn remove_undo_and_permanent_delete_temp_copies() {
    let temp = test_support::scratch("engine-");
    let src = temp.path().join("source");
    fs::create_dir(&src).unwrap();
    let original = temp.path().join("seed");
    test_support::io_retry(|| fs::write(&original, b"disposable test content")).unwrap();
    let jpeg_seed = temp.path().join("jpeg-seed");
    test_support::io_retry(|| fs::write(&jpeg_seed, b"separate disposable JPEG test content")).unwrap();
    let mut c = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let mut records = Vec::new();
    for (i, name) in ["a.nef", "a.jpg", "duplicate.nef"].iter().enumerate() {
        let path = src.join(name);
        test_support::io_retry(|| fs::copy(if i == 1 { &jpeg_seed } else { &original }, &path)).unwrap();
        let mut r = record(i as i64);
        r.path = path;
        r.hash = hash_file(&r.path).unwrap();
        r.size = fs::metadata(&r.path).unwrap().len() as i64;
        records.push(r);
    }
    let ids = c.import_records(&src, &records).unwrap();
    let cache = c.store().join("thumbnails/v1/256");
    fs::create_dir_all(&cache).unwrap();
    let raw_thumbnail = cache.join(format!("{}-1.jpg", records[0].hash));
    let jpeg_thumbnail = cache.join(format!("{}-1.jpg", records[1].hash));
    test_support::io_retry(|| fs::write(&raw_thumbnail, b"cache")).unwrap();
    test_support::io_retry(|| fs::write(&jpeg_thumbnail, b"cache")).unwrap();
    c.set_tag(ids[0], "keep", true).unwrap();
    c.link_edit(ids[0], "history", 1).unwrap();
    let plan = c.removal_plan([ids[0]]).unwrap();
    assert_eq!(plan.related.len(), 2);
    assert_ne!(records[0].hash, records[1].hash);
    assert_eq!(plan.folders(true).len(), 1);
    let undo = c
        .execute_removal(&plan, RemovalMode::Library, false)
        .unwrap()
        .unwrap();
    assert!(records[0].path.exists());
    assert!(raw_thumbnail.exists()); // Still shared by the duplicate.
    assert!(c.photo(ids[0]).unwrap().is_none());
    c.undo_removal(&undo).unwrap();
    assert_eq!(c.tags(ids[0]).unwrap(), vec!["keep"]);
    assert_eq!(c.edits(ids[0]).unwrap(), vec![("history".into(), 1)]);
    c.execute_removal(&plan, RemovalMode::Permanent, true)
        .unwrap();
    for (id, r) in ids.iter().zip(records) {
        assert!(!r.path.exists());
        assert!(c.photo(*id).unwrap().is_none());
    }
    assert!(!raw_thumbnail.exists());
    assert!(!jpeg_thumbnail.exists());
    assert!(original.exists());
    assert!(jpeg_seed.exists());
}
#[cfg(windows)]
#[test]
fn recycle_temp_copy() {
    let temp = test_support::scratch("engine-");
    let seed = temp.path().join("seed");
    test_support::io_retry(|| fs::write(&seed, b"recycle test disposable copy")).unwrap();
    let path = temp.path().join("p603-recycle-test.jpg");
    test_support::io_retry(|| fs::copy(&seed, &path)).unwrap();
    let mut r = record(0);
    r.path = path.clone();
    r.hash = hash_file(&path).unwrap();
    r.size = fs::metadata(&path).unwrap().len() as i64;
    let mut c = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let ids = c.import_records(temp.path(), &[r]).unwrap();
    let plan = c.removal_plan(ids.clone()).unwrap();
    let before = recycle_bin_count(&path);
    if let Err(error) = &before {
        eprintln!("Recycle Bin unavailable in this environment: {error}");
        assert!(
            c.execute_removal(&plan, RemovalMode::Recycle, false)
                .is_err()
        );
        assert!(path.exists());
        assert!(c.photo(ids[0]).unwrap().is_some());
        return;
    }
    let before = before.unwrap();
    c.execute_removal(&plan, RemovalMode::Recycle, false)
        .unwrap();
    assert!(!path.exists());
    assert!(c.photo(ids[0]).unwrap().is_none());
    let after = recycle_bin_count(&seed).unwrap();
    eprintln!("Recycle Bin item count before={before}, after={after}");
    assert!(after > before);
    assert!(seed.exists());
}

#[test]
fn imports_xmp_read_only_and_preserves_catalogue_decisions() {
    let temp = test_support::scratch("engine-");
    let src = temp.path().join("source");
    fs::create_dir(&src).unwrap();
    let photo = src.join("photo.jpg");
    test_support::io_retry(|| fs::write(&photo, b"disposable image bytes")).unwrap();
    let sidecar = src.join("photo.jpg.xmp");
    let xml = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmp:Rating="4" xmp:Label="Purple"><dc:subject><rdf:Bag><rdf:li>Travel &amp; nature</rdf:li><rdf:li>Mountains</rdf:li></rdf:Bag></dc:subject></rdf:Description></rdf:RDF></x:xmpmeta>"#;
    test_support::io_retry(|| fs::write(&sidecar, xml)).unwrap();
    let photo_hash = hash_file(&photo).unwrap();
    let xmp_hash = hash_file(&sidecar).unwrap();
    let mut c = Catalogue::open(temp.path().join("catalogue")).unwrap();
    c.scan(&src, &FakeMetadata, |_, _| true).unwrap();
    let id = c.query(&Filter::default()).unwrap()[0];
    assert_eq!(c.decision(id).unwrap().rating, 4);
    assert_eq!(c.decision(id).unwrap().label.as_deref(), Some("purple"));
    assert_eq!(c.tags(id).unwrap(), vec!["Mountains", "Travel & nature"]);
    c.set_decision(id, &Decision::default()).unwrap();
    c.scan(&src, &FakeMetadata, |_, _| true).unwrap();
    assert_eq!(c.decision(id).unwrap(), Decision::default());
    assert_eq!(hash_file(&photo).unwrap(), photo_hash);
    assert_eq!(hash_file(&sidecar).unwrap(), xmp_hash);
    assert_eq!(fs::read_dir(&src).unwrap().count(), 2);
}

#[test]
fn facet_ranges_cover_high_cardinality_capture_settings() {
    let temp = test_support::scratch("engine-");
    let mut cat = Catalogue::open(temp.path()).unwrap();
    let records: Vec<_> = (0..200)
        .map(|i| {
            let mut r = record(i);
            r.metadata.iso = Some(i as f64 + 100.);
            r.metadata.exposure = Some(1. / 125.);
            r.metadata.aperture = Some(2.8);
            r.metadata.focal_length = Some(35.);
            r.metadata.capture_us = Some(1_775_000_000_000_000 + i * 86_400_000_000);
            r
        })
        .collect();
    let ids = cat
        .import_records(Path::new("synthetic"), &records)
        .unwrap();
    cat.set_tag(ids[0], "Travel and nature", true).unwrap();
    let index = FilterIndex::load(&cat).unwrap();
    let counts = index.counts(&[]).unwrap();
    assert_eq!(counts[&Facet::Iso].values().sum::<usize>(), 200);
    assert!(counts[&Facet::Iso].len() <= 32);
    for (term, count) in &counts[&Facet::Iso] {
        assert_eq!(
            index
                .matching(&Chip::parse(&format!("iso:{term}")).unwrap())
                .unwrap()
                .len(),
            *count
        );
    }
    let chips = Chip::parse(
        "iso:150..199 aperture:2.8 shutter<=1/60 focal:35 kind:jpeg date:2026-04..2026-10",
    )
    .unwrap();
    assert_eq!(index.matching(&chips).unwrap().len(), 50);
    assert_eq!(
        index
            .matching(&Chip::parse("keyword:\"Travel and nature\"").unwrap())
            .unwrap(),
        vec![ids[0]]
    );
    assert_eq!(
        index
            .matching(&Chip::parse("folder:synthetic").unwrap())
            .unwrap()
            .len(),
        200
    );
}

/// A damaged sidecar costs the photo its ratings, never the folder its photos.
#[test]
fn a_damaged_sidecar_does_not_stop_its_folder() {
    let temp = test_support::scratch("engine-");
    let root = temp.path().join("source");
    fs::create_dir(&root).unwrap();
    for (name, bytes) in [("a.jpg", &b"a"[..]), ("b.jpg", b"b"), ("b.jpg.xmp", b"<x:xmpmeta <not xml")] {
        test_support::io_retry(|| fs::write(root.join(name), bytes)).unwrap();
    }
    let mut c = Catalogue::open(temp.path().join("store")).unwrap();
    let report = c.scan(&root, &FakeMetadata, |_, _| true).unwrap();
    assert_eq!((report.added, report.issues.len()), (2, 1), "{:?}", report.issues);
    assert!(report.issues[0].contains("b.jpg") && report.issues[0].contains("XMP"));
    // The sidecar is read once, for a new photo. Nothing is reported again.
    let again = c.scan(&root, &FakeMetadata, |_, _| true).unwrap();
    assert_eq!((again.unchanged, again.issues.len()), (2, 0));
    assert_eq!(fs::read(root.join("b.jpg.xmp")).unwrap(), b"<x:xmpmeta <not xml");
}

struct FailsOnBad;
impl MetadataReader for FailsOnBad {
    fn read(&self, path: &Path) -> Result<PhotoMetadata> {
        if path.file_name().is_some_and(|name| name == "bad.jpg") {
            return Err("unknown image type".into());
        }
        FakeMetadata.read(path)
    }
}
#[test]
fn an_unreadable_photo_does_not_stop_its_folder() {
    let temp = test_support::scratch("engine-");
    let root = temp.path().join("source");
    fs::create_dir(&root).unwrap();
    for name in ["a.jpg", "bad.jpg", "c.jpg"] {
        test_support::io_retry(|| fs::write(root.join(name), name.as_bytes())).unwrap();
    }
    let mut c = Catalogue::open(temp.path().join("store")).unwrap();
    let report = c.scan(&root, &FailsOnBad, |_, _| true).unwrap();
    assert_eq!((report.added, report.issues.len()), (2, 1));
    assert!(report.issues[0].contains("bad.jpg") && report.issues[0].contains("unknown image type"));
    // Once read, a photo keeps its record when a later version cannot be read.
    assert_eq!(c.scan(&root, &FakeMetadata, |_, _| true).unwrap().added, 1);
    test_support::io_retry(|| fs::write(root.join("bad.jpg"), b"damaged now")).unwrap();
    let report = c.scan(&root, &FailsOnBad, |_, _| true).unwrap();
    assert_eq!((report.removed, report.modified, report.unchanged, report.issues.len()), (0, 0, 2, 1));
    let present = c.query(&Filter::default()).unwrap().into_iter()
        .filter(|&id| c.photo(id).unwrap().unwrap().present).count();
    assert_eq!(present, 3);
}
