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
#[test]
fn catalogue_culling_persistence() {
    let temp = tempfile::tempdir().unwrap();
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
    let temp = tempfile::tempdir().unwrap();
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
    assert_eq!(version, 3);
}

#[test]
fn camera_and_lens_are_stored_as_text() {
    let temp = tempfile::tempdir().unwrap();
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
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("source");
    fs::create_dir(&root).unwrap();
    let a = root.join("a.jpg");
    fs::write(&a, b"one").unwrap();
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
    fs::rename(&a, &b).unwrap();
    assert_eq!(c.scan(&root, &FakeMetadata, |_, _| true).unwrap().moved, 1);
    assert_eq!(c.photo(id).unwrap().unwrap().decision.rating, 5);
    fs::write(&b, b"changed").unwrap();
    assert_eq!(
        c.scan(&root, &FakeMetadata, |_, _| true).unwrap().modified,
        1
    );
    fs::write(&a, b"new").unwrap();
    assert!(
        c.scan(&root, &FakeMetadata, |_, _| false)
            .unwrap()
            .cancelled
    );
    assert_eq!(c.query(&Filter::default()).unwrap(), vec![id]);
    fs::remove_file(&b).unwrap();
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
    let temp = tempfile::tempdir().unwrap();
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
    let temp = tempfile::tempdir().unwrap();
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
    let temp = tempfile::tempdir().unwrap();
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
        fs::copy(&originals.last().unwrap().0, &copy).unwrap();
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
        fs::copy(raw, &copy).unwrap();
        assert_eq!(hash_file(&copy).unwrap(), guard.1);
        let rendered = ThumbnailRenderer::render(&engine, &copy, 256).unwrap();
        assert_eq!(rendered.width().max(rendered.height()), 256);
        assert_eq!(hash_file(&copy).unwrap(), guard.1);
    }
    let cache = ThumbnailCache::new(&c, exiv, Arc::new(engine));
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
