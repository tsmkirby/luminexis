use lx_library::{
    Catalogue, Filter, ImportMode, ImportNaming, ImportSource, MetadataReader, PhotoMetadata,
    Result, hash_file,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[path = "../../../test-support/mod.rs"]
mod test_support;

struct Reader;
impl MetadataReader for Reader {
    fn read(&self, _: &Path) -> Result<PhotoMetadata> {
        let (capture_us, offset_minutes) =
            lx_library::capture_time("2026:01:02 03:04:05", "", "+02:00");
        Ok(PhotoMetadata {
            capture_us,
            offset_minutes,
            camera: "Camera/One".into(),
            ..Default::default()
        })
    }
}

fn scratch() -> tempfile::TempDir {
    test_support::scratch("import-engine-")
}

fn source(path: &Path, card: bool) -> ImportSource {
    ImportSource {
        path: path.into(),
        card,
    }
}

fn put(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

#[test]
fn copy_verifies_primary_and_backup_skips_duplicates_and_protects_card() {
    let temp = scratch();
    let card = temp.path().join("card");
    let original = card.join("DCIM/101/IMG_0712.NEF");
    let jpeg = original.with_extension("JPG");
    put(&original, b"synthetic raw");
    put(&jpeg, b"synthetic companion jpeg");
    put(&card.join("outside.jpg"), b"outside dcim");
    let hashes = [hash_file(&original).unwrap(), hash_file(&jpeg).unwrap()];
    let mut cat = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let cancel = AtomicBool::default();
    let preview = cat
        .preview_import(
            &[source(&card, true), source(&original, false)],
            false,
            &Reader,
            &cancel,
            |_| {},
        )
        .unwrap();
    assert_eq!(preview.items.len(), 1);
    assert_eq!(preview.items[0].members.len(), 2);
    let raw = preview.items[0].preview(false);
    assert!(raw.path.ends_with("IMG_0712.NEF"));
    assert!(
        preview.items[0]
            .preview(true)
            .path
            .ends_with("IMG_0712.JPG")
    );
    let naming = ImportNaming {
        folders: "$(EXIF.YEAR)/{year}-{month}-{day}".into(),
        filename: "$(FILE.NAME)-{hour}{minute}{second}-$(SEQUENCE[3,9])-{camera}.$(FILE.EXTENSION)"
            .into(),
    };
    let relative = PathBuf::from("2026/2026-01-02/IMG_0712-030405-009-Camera_One.NEF");
    assert_eq!(naming.relative(raw, 1).unwrap(), relative);
    let dest = temp.path().join("primary");
    let backup = temp.path().join("backup");
    fs::create_dir(&dest).unwrap();
    fs::create_dir(&backup).unwrap();
    assert!(
        cat.commit_import(
            &preview.items,
            &ImportMode::Copy {
                destination: card.join("DCIM"),
                backup: None,
                naming: naming.clone(),
            },
            &Reader,
            &cancel,
            |_, _| {}
        )
        .is_err()
    );

    // The same content already exists under an unrelated filename.
    let duplicate = dest.join("previous/Other-name.NEF");
    put(&duplicate, b"synthetic raw");
    let mode = ImportMode::Copy {
        destination: dest.clone(),
        backup: Some(backup.clone()),
        naming,
    };
    let report = cat
        .commit_import(&preview.items, &mode, &Reader, &cancel, |_, _| {})
        .unwrap();
    assert!(report.issues.is_empty(), "{report:?}");
    assert_eq!((report.imported, report.duplicates), (1, 1));
    assert!(!dest.join(&relative).exists());
    assert_eq!(hash_file(&backup.join(&relative)).unwrap(), hashes[0]);
    let jpeg_relative = relative.with_extension("JPG");
    assert_eq!(hash_file(&dest.join(&jpeg_relative)).unwrap(), hashes[1]);
    assert_eq!(hash_file(&backup.join(&jpeg_relative)).unwrap(), hashes[1]);
    let retry = cat
        .commit_import(&preview.items, &mode, &Reader, &cancel, |_, _| {})
        .unwrap();
    assert_eq!((retry.imported, retry.duplicates), (0, 2));
    let ids = cat.query(&Filter::default()).unwrap();
    assert_eq!(ids.len(), 2);
    for id in ids {
        let photo = cat.photo(id).unwrap().unwrap();
        assert!(
            photo
                .file
                .path
                .starts_with(fs::canonicalize(&dest).unwrap())
        );
        assert_eq!(photo.file.hash, hash_file(&photo.file.path).unwrap());
    }
    assert_eq!(hash_file(&original).unwrap(), hashes[0]);
    assert_eq!(hash_file(&jpeg).unwrap(), hashes[1]);
}

#[test]
fn copy_collision_and_cancel_leave_existing_files_intact() {
    let temp = scratch();
    let original = temp.path().join("source/frame.jpg");
    let dest = temp.path().join("primary");
    let backup = temp.path().join("backup");
    let conflict = backup.join("frame.jpg");
    put(&original, b"source content");
    put(&conflict, b"existing photo");
    let before = hash_file(&original).unwrap();
    let conflict_hash = hash_file(&conflict).unwrap();
    fs::create_dir(&dest).unwrap();
    let mut cat = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let cancel = AtomicBool::default();
    let preview = cat
        .preview_import(&[source(&original, false)], false, &Reader, &cancel, |_| {})
        .unwrap();
    let mode = ImportMode::Copy {
        destination: dest.clone(),
        backup: Some(backup),
        naming: ImportNaming {
            folders: String::new(),
            ..Default::default()
        },
    };
    let report = cat
        .commit_import(&preview.items, &mode, &Reader, &cancel, |_, _| {})
        .unwrap();
    assert_eq!(report.issues.len(), 1);
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    assert!(cat.query(&Filter::default()).unwrap().is_empty());
    let cancelled = cat
        .commit_import(&preview.items, &mode, &Reader, &cancel, |_, _| {
            cancel.store(true, Ordering::Relaxed)
        })
        .unwrap();
    assert!(cancelled.cancelled);
    assert!(cancelled.issues.is_empty());
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    assert_eq!(hash_file(&original).unwrap(), before);
    assert_eq!(hash_file(&conflict).unwrap(), conflict_hash);
}

#[test]
fn catalogue_identity_hash_is_checked_even_if_size_and_mtime_match() {
    let temp = scratch();
    let photo = temp.path().join("photo.jpg");
    put(&photo, b"one");
    let mut cat = Catalogue::open(temp.path().join("catalogue")).unwrap();
    let cancel = AtomicBool::default();
    let preview = || [source(&photo, false)];
    let start = cat
        .preview_import(&preview(), false, &Reader, &cancel, |_| {})
        .unwrap();
    cat.commit_import(
        &start.items,
        &ImportMode::InPlace,
        &Reader,
        &cancel,
        |_, _| {},
    )
    .unwrap();
    let unchanged = cat
        .preview_import(&preview(), false, &Reader, &cancel, |_| {})
        .unwrap();
    assert!(unchanged.items[0].already_imported());
    let timestamp = fs::metadata(&photo).unwrap().modified().unwrap();
    put(&photo, b"two");
    fs::File::options()
        .write(true)
        .open(&photo)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(timestamp))
        .unwrap();
    let changed = cat
        .preview_import(&preview(), false, &Reader, &cancel, |_| {})
        .unwrap();
    assert!(!changed.items[0].already_imported());
}
