use lx_library::Catalogue;
use std::fs;

#[path = "../../../test-support/mod.rs"]
mod test_support;

#[test]
fn migration_backs_up_the_catalogue_and_keeps_five() {
    let temp = test_support::scratch("catalogue-backup-");
    let db = rusqlite::Connection::open(temp.path().join("catalogue.sqlite3")).unwrap();
    db.execute_batch(include_str!("../src/schema.sql")).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    db.execute("INSERT INTO roots(id,path) VALUES (1,'synthetic')", [])
        .unwrap();
    drop(db);

    let catalogue = Catalogue::open(temp.path()).unwrap();
    let backups: Vec<_> = fs::read_dir(temp.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("catalogue-backup-") && name.ends_with(".sqlite3"))
        .collect();
    assert_eq!(backups.len(), 1, "migration must write a backup: {backups:?}");
    let backup = rusqlite::Connection::open(temp.path().join(&backups[0])).unwrap();
    let version: i64 = backup
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1, "backup must be taken before the schema migration");
    drop(backup);
    drop(catalogue);

    for _ in 0..6 {
        let catalogue = Catalogue::open(temp.path()).unwrap();
        catalogue.backup().unwrap();
        drop(catalogue);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let kept: Vec<_> = fs::read_dir(temp.path())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("catalogue-backup-") && name.ends_with(".sqlite3"))
        .collect();
    assert_eq!(kept.len(), 5, "only the last five backups are kept: {kept:?}");
}

#[test]
fn current_schema_open_does_not_migrate_or_require_a_backup() {
    let temp = test_support::scratch("catalogue-current-");
    let catalogue = Catalogue::open(temp.path()).unwrap();
    catalogue.backup().unwrap();
    drop(catalogue);
    let again = Catalogue::open(temp.path()).unwrap();
    assert!(again.read_only_message().is_none());
}
