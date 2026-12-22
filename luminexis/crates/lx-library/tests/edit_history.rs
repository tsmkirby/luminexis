use lx_library::*;
use rusqlite::Connection;
use std::{fs, path::Path};

fn step(id: i64, parent: Option<i64>, state: &[u8]) -> EditStep<&[u8]> {
    EditStep {
        id,
        parent,
        state,
        label: format!("step {id}"),
        timestamp_us: 1_760_000_000_000_000 + id,
    }
}

fn setup(temp: &Path) -> (Catalogue, PhotoId, FileRecord) {
    let folder = temp.join("sources");
    fs::create_dir(&folder).unwrap();
    let path = folder.join("test.nef");
    test_support::io_retry(|| fs::write(&path, b"disposable original for catalogue tests")).unwrap();
    let file = FileRecord {
        hash: hash_file(&path).unwrap(),
        size: fs::metadata(&path).unwrap().len() as i64,
        path,
        mtime_ns: 0,
        metadata: PhotoMetadata::default(),
    };
    let mut cat = Catalogue::open(temp.join("store")).unwrap();
    let id = cat.import_records(&folder, &[file.clone()]).unwrap()[0];
    (cat, id, file)
}

fn load(catalogue: &Catalogue, id: PhotoId) -> SavedHistory<String> {
    catalogue
        .load_edit_history(id, |bytes, _| Ok(std::str::from_utf8(bytes)?.into()))
        .unwrap()
}

fn edited(catalogue: &Catalogue) -> Vec<PhotoId> {
    FilterIndex::load(catalogue)
        .unwrap()
        .matching(&Chip::parse("edited:yes").unwrap())
        .unwrap()
}

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn selection_history_writes_are_atomic_on_a_stale_revision() {
    let temp = test_support::scratch("history-batch-");
    let (mut catalogue, first, original) = setup(temp.path());
    let mut second_file = original.clone();
    second_file.path.set_file_name("second.nef");
    fs::copy(&original.path, &second_file.path).unwrap();
    let second = catalogue.import_records(second_file.path.parent().unwrap(), &[second_file.clone()]).unwrap()[0];
    let steps = [step(0, None, b"root"), step(1, Some(0), b"synced")];
    let mut writes = [
        EditWrite { photo: Some((first, &original.path)), source: None, revision: 0, cursor: 1, steps: &steps },
        EditWrite { photo: Some((second, &second_file.path)), source: None, revision: 1, cursor: 1, steps: &steps },
    ];
    assert!(catalogue.save_edits(&writes).unwrap_err().to_string().contains("changed in another session"));
    assert!(load(&catalogue, first).steps.is_empty());
    assert!(load(&catalogue, second).steps.is_empty());
    writes[1].revision = 0;
    assert_eq!(catalogue.save_edits(&writes).unwrap(), [first, second]);
    for id in [first, second] {
        let saved = load(&catalogue, id);
        assert_eq!(saved.cursor, 1);
        assert_eq!(saved.steps[1].state, "synced");
    }
}

#[test]
fn migration_from_empty_v3_and_future_version_read_only() {
    let temp = test_support::scratch("edit_history-");
    let db_path = temp.path().join("catalogue.sqlite3");
    let db = Connection::open(&db_path).unwrap();
    db.execute_batch(include_str!("../src/schema.sql")).unwrap();
    db.execute_batch(
        "ALTER TABLE photos ADD COLUMN bracket INTEGER NOT NULL DEFAULT 0;
                      PRAGMA user_version=3;",
    )
    .unwrap();
    drop(db);
    let mut catalogue = Catalogue::open(temp.path()).unwrap();
    assert!(catalogue.query(&Filter::default()).unwrap().is_empty());
    assert!(catalogue.saved_filters().unwrap().is_empty());
    let db = Connection::open(&db_path).unwrap();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 5);
    drop(catalogue);
    db.pragma_update(None, "user_version", 6).unwrap();
    drop(db);
    let hash = hash_file(&db_path).unwrap();
    catalogue = Catalogue::open(temp.path()).unwrap();
    assert!(catalogue.read_only_message().unwrap().contains("version 6"));
    assert!(catalogue.query(&Filter::default()).unwrap().is_empty());
    assert!(
        catalogue
            .save_edit(Some((1, temp.path())), None, 0, 0, &[])
            .unwrap_err()
            .to_string()
            .contains("read-only")
    );
    drop(catalogue);
    assert_eq!(hash_file(&db_path).unwrap(), hash);
}

#[test]
fn truncated_wal_recovers_at_transaction_boundary() {
    let temp = test_support::scratch("edit_history-");
    let (mut cat, id, file) = setup(temp.path());
    cat.save_edit(
        Some((id, &file.path)),
        None,
        0,
        1,
        &[step(0, None, b"root"), step(1, Some(0), b"first")],
    )
    .unwrap();
    let db = Connection::open(cat.store().join("catalogue.sqlite3")).unwrap();
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    cat.save_edit(
        Some((id, &file.path)),
        None,
        1,
        2,
        &[step(2, Some(1), b"second")],
    )
    .unwrap();
    let crash = temp.path().join("crash-copy");
    fs::create_dir(&crash).unwrap();
    fs::copy(
        cat.store().join("catalogue.sqlite3"),
        crash.join("catalogue.sqlite3"),
    )
    .unwrap();
    let mut wal = fs::read(cat.store().join("catalogue.sqlite3-wal")).unwrap();
    assert!(wal.len() > 64);
    wal.truncate(wal.len() - 17);
    test_support::io_retry(|| fs::write(crash.join("catalogue.sqlite3-wal"), &wal)).unwrap();
    let recovered = Catalogue::open(crash).unwrap();
    let history = load(&recovered, id);
    assert_eq!(history.cursor, 1);
    assert_eq!(history.steps.last().unwrap().state, "first");
    assert_eq!(history.revision, 1);
    assert_eq!(hash_file(&file.path).unwrap(), file.hash);
}

#[test]
fn corrupt_tail_recovers_parent_preserves_branch_and_accepts_new_steps() {
    let temp = test_support::scratch("edit_history-");
    let (mut cat, id, file) = setup(temp.path());
    cat.save_edit(
        Some((id, &file.path)),
        None,
        0,
        1,
        &[step(0, None, b"root"), step(1, Some(0), b"one")],
    )
    .unwrap();
    cat.save_edit(
        Some((id, &file.path)),
        None,
        1,
        2,
        &[step(2, Some(1), b"two")],
    )
    .unwrap();
    cat.save_edit(Some((id, &file.path)), None, 2, 1, &[])
        .unwrap();
    cat.save_edit(
        Some((id, &file.path)),
        None,
        3,
        3,
        &[step(3, Some(1), b"other branch")],
    )
    .unwrap();
    assert!(
        cat.save_edit(Some((id, &file.path)), None, 3, 2, &[])
            .is_err()
    );
    let db = Connection::open(cat.store().join("catalogue.sqlite3")).unwrap();
    db.execute(
        "UPDATE edit_steps SET state=substr(state,1,2) WHERE step=3",
        [],
    )
    .unwrap();
    drop(db);
    let saved = load(&cat, id);
    assert!(saved.recovered);
    assert_eq!(saved.cursor, 1);
    assert_eq!(
        saved.steps.iter().map(|s| s.id).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    cat.save_edit(
        Some((id, &file.path)),
        None,
        saved.revision,
        saved.next_id,
        &[step(saved.next_id, Some(1), b"recovered edit")],
    )
    .unwrap();
    let saved = load(&cat, id);
    assert_eq!(saved.cursor, 4);
    assert_eq!(saved.preferred[&1], 4);
    assert_eq!(
        saved.steps.last().unwrap().timestamp_us,
        1_760_000_000_000_004
    );
    assert_eq!(saved.steps.last().unwrap().label, "step 4");
    let db = Connection::open(cat.store().join("catalogue.sqlite3")).unwrap();
    db.execute("UPDATE edit_heads SET cursor=2 WHERE photo_id=?", [id])
        .unwrap();
    let saved = load(&cat, id);
    assert!(saved.recovered);
    assert_eq!(
        saved.cursor, 4,
        "a damaged cursor cannot silently select another valid step"
    );
}

#[test]
fn batch_decode_preserves_branches_when_a_payload_is_unreadable() {
    let temp = tempfile::tempdir().unwrap();
    let (mut cat, id, file) = setup(temp.path());
    let mut steps = vec![step(0, None, b"root"), step(1, Some(0), b"valid")];
    // Keep the row checksums valid and fail only the application decoder.
    steps.push(step(2, Some(1), b"invalid"));
    for index in 3..=130 {
        steps.push(step(index, Some(index - 1), b"descendant"));
    }
    steps.push(step(131, Some(1), b"another branch"));
    cat.save_edit(Some((id, &file.path)), None, 0, 130, &steps)
        .unwrap();
    let saved = cat
        .load_edit_history_batch(
            id,
            |root| Ok(root.to_vec()),
            |root, rows| {
                assert_eq!(root, b"root");
                rows.iter()
                    .map(|row| (row.state != b"invalid").then(|| row.state.clone()))
                    .collect()
            },
        )
        .unwrap();
    assert!(saved.recovered);
    assert_eq!(saved.next_id, 132);
    assert_eq!(saved.cursor, 1);
    assert_eq!(saved.preferred[&1], 131);
    assert_eq!(
        saved.steps.iter().map(|row| row.id).collect::<Vec<_>>(),
        [0, 1, 131]
    );
}

#[test]
fn edited_facet_removal_undo_and_cascade() {
    let temp = test_support::scratch("edit_history-");
    let (mut cat, id, file) = setup(temp.path());
    assert!(edited(&cat).is_empty());
    cat.save_edit(
        Some((id, &file.path)),
        None,
        0,
        1,
        &[step(0, None, b"root"), step(1, Some(0), b"one")],
    )
    .unwrap();
    assert_eq!(edited(&cat), [id]);
    cat.save_edit(Some((id, &file.path)), None, 1, 0, &[])
        .unwrap();
    assert!(edited(&cat).is_empty());
    cat.save_edit(Some((id, &file.path)), None, 2, 1, &[])
        .unwrap();
    let plan = cat.removal_plan([id]).unwrap();
    let undo = cat
        .execute_removal(&plan, RemovalMode::Library, false)
        .unwrap()
        .unwrap();
    assert!(load(&cat, id).steps.is_empty());
    assert!(edited(&cat).is_empty());
    assert_eq!(hash_file(&file.path).unwrap(), file.hash);
    assert_eq!(
        fs::read_dir(file.path.parent().unwrap()).unwrap().count(),
        1
    );
    cat.undo_removal(&undo).unwrap();
    assert_eq!(load(&cat, id).steps.len(), 2);
    assert_eq!(edited(&cat), [id]);
    #[cfg(windows)]
    if recycle_bin_count(&file.path).is_ok() {
        cat.execute_removal(&plan, RemovalMode::Recycle, false)
            .unwrap();
    } else {
        assert!(
            cat.execute_removal(&plan, RemovalMode::Recycle, false)
                .is_err()
        );
        assert_eq!(load(&cat, id).steps.len(), 2);
        cat.execute_removal(&plan, RemovalMode::Permanent, false)
            .unwrap();
    }
    #[cfg(not(windows))]
    cat.execute_removal(&plan, RemovalMode::Permanent, false)
        .unwrap();
    assert!(!file.path.exists());
    assert!(load(&cat, id).steps.is_empty());
    assert!(edited(&cat).is_empty());
    let db = Connection::open(cat.store().join("catalogue.sqlite3")).unwrap();
    let remaining: i64 = db
        .query_row("SELECT count(*) FROM edit_steps", [], |r| r.get(0))
        .unwrap();
    assert_eq!(remaining, 0);
}
