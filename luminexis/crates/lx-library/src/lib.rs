//! Headless catalogue. Source files are opened for reading only.
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

mod culling;
mod edit_history;
mod filter_index;
mod geography;
mod import;
mod metadata;
mod parallel;
mod profiles;
pub use profiles::*;
mod removal;
mod saved_filters;
mod selection;
mod thumbnails;
mod timeline;
mod xmp;
pub use culling::*;
pub use edit_history::*;
pub use filter_index::*;
pub use geography::*;
pub use import::*;
pub use metadata::*;
pub use removal::*;
pub use saved_filters::*;
pub use selection::*;
pub use thumbnails::*;
pub use timeline::*;
pub use xmp::*;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub type PhotoId = i64;

#[derive(Clone, Debug, Default)]
pub struct PhotoMetadata {
    pub camera: String,
    pub lens: String,
    /// UTC microseconds if offset known; otherwise naive wall-clock microseconds.
    pub capture_us: Option<i64>,
    pub offset_minutes: Option<i32>,
    pub exposure: Option<f64>,
    pub aperture: Option<f64>,
    pub iso: Option<f64>,
    pub focal_length: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub orientation: u8,
    pub gps: Option<Coordinate>,
}
#[derive(Clone, Debug)]
pub struct FileRecord {
    pub path: PathBuf,
    pub hash: blake3::Hash,
    pub size: i64,
    pub mtime_ns: i64,
    pub metadata: PhotoMetadata,
}
#[derive(Clone, Debug)]
pub struct Photo {
    pub id: PhotoId,
    pub file: FileRecord,
    pub present: bool,
    pub decision: Decision,
    pub colour: Option<[f64; 3]>,
    pub day: Option<i64>,
    pub session: Option<i64>,
    pub burst: Option<i64>,
    pub bracket: bool,
    pub gps_override: bool,
}

pub struct Catalogue {
    pub(crate) db: Connection,
    store: PathBuf,
    newer_version: Option<i64>,
}
const SCHEMA_VERSION: i64 = 6;

macro_rules! photo_columns {
    () => {
        "id,path,hash,size,mtime_ns,camera,lens,capture_us,offset_minutes,exposure,
                    aperture,iso,focal_length,width,height,orientation,present,rating,flag,label,
                    l,a,b,day,session,burst,bracket,latitude,longitude,gps_override"
    };
}

fn read_photo(r: &rusqlite::Row) -> rusqlite::Result<Photo> {
    let hash: Vec<u8> = r.get(2)?;
    let hash = blake3::Hash::from_bytes(
        hash.try_into().map_err(|_| rusqlite::Error::InvalidQuery)?,
    );
    let metadata = PhotoMetadata {
        camera: r.get(5)?,
        lens: r.get(6)?,
        capture_us: r.get(7)?,
        offset_minutes: r.get(8)?,
        exposure: r.get(9)?,
        aperture: r.get(10)?,
        iso: r.get(11)?,
        focal_length: r.get(12)?,
        width: r.get(13)?,
        height: r.get(14)?,
        orientation: r.get(15)?,
        gps: geography::read_coordinate(r, 27)?,
    };
    let file = FileRecord {
        path: PathBuf::from(r.get::<_, String>(1)?),
        hash,
        size: r.get(3)?,
        mtime_ns: r.get(4)?,
        metadata,
    };
    let decision = Decision {
        rating: r.get(17)?,
        flag: Flag::from_db(r.get(18)?),
        label: r.get(19)?,
    };
    let colour = match r.get::<_, Option<f64>>(20)? {
        Some(l) => Some([l, r.get(21)?, r.get(22)?]),
        None => None,
    };
    Ok(Photo {
        id: r.get(0)?,
        file,
        present: r.get(16)?,
        decision,
        colour,
        day: r.get(23)?,
        session: r.get(24)?,
        burst: r.get(25)?,
        bracket: r.get(26)?,
        gps_override: r.get(29)?,
    })
}

impl Catalogue {
    pub fn default_store() -> Result<PathBuf> {
        std::env::var_os("LX_LIBRARY_STORE")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("LUMINEXIS/library"))
            })
            .ok_or_else(|| "No application data directory; set LX_LIBRARY_STORE".into())
    }
    pub fn open_default() -> Result<Self> {
        Self::open(Self::default_store()?)
    }
    pub fn open(store: impl AsRef<Path>) -> Result<Self> {
        fs::create_dir_all(store.as_ref())?;
        let store = fs::canonicalize(store)?;
        let path = store.join("catalogue.sqlite3");
        if path.exists() {
            let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            db.busy_timeout(std::time::Duration::from_secs(5))?;
            let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
            if version > SCHEMA_VERSION {
                return Ok(Self { db, store, newer_version: Some(version) });
            }
        }
        let mut db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version == SCHEMA_VERSION {
            return Ok(Self { db, store, newer_version: None });
        }
        if version > 0 && version < SCHEMA_VERSION {
            backup_catalogue(&db, &store)?;
        }
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            drop(tx);
            return Self::open(store);
        }
        if version == 0 {
            tx.execute_batch(include_str!("schema.sql"))?;
            tx.pragma_update(None, "user_version", 1)?;
        }
        if version < 2 {
            tx.execute_batch("ALTER TABLE photos ADD COLUMN bracket INTEGER NOT NULL DEFAULT 0;")?;
            tx.pragma_update(None, "user_version", 2)?;
        }
        if version < 3 {
            // SQLite TEXT affinity permits BLOB values. Recover legacy metadata
            // written as bytes, including malformed EXIF strings, as UTF-8 text.
            let rows = {
                let mut stmt = tx.prepare(
                    "SELECT id, CAST(camera AS BLOB), CAST(lens AS BLOB) FROM photos
                     WHERE typeof(camera) != 'text' OR typeof(lens) != 'text'",
                )?;
                stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Vec<u8>>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
            };
            for (id, camera, lens) in rows {
                tx.execute(
                    "UPDATE photos SET camera=?,lens=? WHERE id=?",
                    params![
                        String::from_utf8_lossy(&camera).as_ref(),
                        String::from_utf8_lossy(&lens).as_ref(),
                        id
                    ],
                )?;
            }
            tx.execute_batch(
                "CREATE TRIGGER photos_metadata_text_insert BEFORE INSERT ON photos
                 WHEN typeof(NEW.camera) != 'text' OR typeof(NEW.lens) != 'text'
                 BEGIN SELECT RAISE(ABORT, 'Camera and lens must be text'); END;
                 CREATE TRIGGER photos_metadata_text_update BEFORE UPDATE OF camera,lens ON photos
                 WHEN typeof(NEW.camera) != 'text' OR typeof(NEW.lens) != 'text'
                 BEGIN SELECT RAISE(ABORT, 'Camera and lens must be text'); END;",
            )?;
            tx.pragma_update(None, "user_version", 3)?;
        }
        if version < 4 {
            tx.execute_batch(include_str!("edit_history.sql"))?;
        }
        if version < 5 {
            tx.execute_batch(include_str!("geography.sql"))?;
        }
        if version < 6 {
            tx.execute_batch(include_str!("profiles.sql"))?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        tx.commit()?;
        Ok(Self { db, store, newer_version: None })
    }
    pub fn read_only_message(&self) -> Option<String> {
        self.newer_version.map(|version| format!(
            "Catalogue version {version} is newer than this app supports (version {SCHEMA_VERSION}). Opened read-only."
        ))
    }
    pub(crate) fn require_writable(&self) -> Result<()> {
        match self.read_only_message() {
            Some(message) => Err(message.into()),
            None => Ok(()),
        }
    }
    pub fn store(&self) -> &Path {
        &self.store
    }
    /// Copy the catalogue database and its WAL beside the store, keeping the last five backups.
    pub fn backup(&self) -> Result<PathBuf> {
        backup_catalogue(&self.db, &self.store)
    }
    pub fn import_records(&mut self, root: &Path, records: &[FileRecord]) -> Result<Vec<PhotoId>> {
        let tx = self.db.transaction()?;
        let root_id = root_id(&tx, root)?;
        let mut ids = Vec::with_capacity(records.len());
        for record in records {
            ids.push(upsert(&tx, root_id, record)?);
        }
        tx.commit()?;
        Ok(ids)
    }
    pub fn photo(&self, id: PhotoId) -> Result<Option<Photo>> {
        Ok(self
            .db
            .prepare_cached(concat!("SELECT ", photo_columns!(), " FROM photos WHERE id=?"))?
            .query_row([id], read_photo)
            .optional()?)
    }
    /// Every present photo in capture order, as [`Filter::default`] selects them.
    pub fn photos(&self) -> Result<Vec<Photo>> {
        Ok(self
            .db
            .prepare(concat!(
                "SELECT ", photo_columns!(),
                " FROM photos WHERE present=1 ORDER BY capture_us IS NULL,capture_us,id"
            ))?
            .query_map([], read_photo)?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn roots(&self) -> Result<Vec<PathBuf>> {
        let mut s = self.db.prepare("SELECT path FROM roots ORDER BY path")?;
        Ok(
            s.query_map([], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?
                .collect::<rusqlite::Result<_>>()?,
        )
    }
    pub fn deck(&self, burst: PhotoId) -> Result<Vec<PhotoId>> {
        let mut s = self
            .db
            .prepare("SELECT id FROM photos WHERE present=1 AND burst=? ORDER BY capture_us,id")?;
        Ok(s.query_map([burst], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn set_tag(&self, id: PhotoId, tag: &str, enabled: bool) -> Result<()> {
        if enabled {
            self.db
                .execute("INSERT OR IGNORE INTO tags VALUES (?,?)", params![id, tag])?;
        } else {
            self.db.execute(
                "DELETE FROM tags WHERE photo_id=? AND tag=?",
                params![id, tag],
            )?;
        }
        Ok(())
    }
    pub fn tags(&self, id: PhotoId) -> Result<Vec<String>> {
        let mut s = self
            .db
            .prepare("SELECT tag FROM tags WHERE photo_id=? ORDER BY tag")?;
        Ok(s.query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
    /// Store identity and History::nodes() index, supplied by the edit-store owner.
    pub fn link_edit(&self, id: PhotoId, history: &str, node: i64) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO edits VALUES (?,?,?)",
            params![id, history, node],
        )?;
        Ok(())
    }
    pub fn edits(&self, id: PhotoId) -> Result<Vec<(String, i64)>> {
        let mut s = self
            .db
            .prepare("SELECT history,node FROM edits WHERE photo_id=? ORDER BY history,node")?;
        Ok(s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }
}
const BACKUP_KEEP: usize = 5;

fn backup_catalogue(db: &Connection, store: &Path) -> Result<PathBuf> {
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let backup = store.join(format!("catalogue-backup-{stamp}.sqlite3"));
    let source = store.join("catalogue.sqlite3");
    fs::copy(&source, &backup)?;
    let wal = store.join("catalogue.sqlite3-wal");
    if wal.exists() {
        fs::copy(&wal, store.join(format!("catalogue-backup-{stamp}.sqlite3-wal")))?;
    }
    let profiles = store.join("profiles");
    if profiles.is_dir() {
        copy_dir(&profiles, &store.join(format!("catalogue-backup-{stamp}-profiles")))?;
    }
    prune_backups(store)?;
    Ok(backup)
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

fn prune_backups(store: &Path) -> Result<()> {
    let mut backups: Vec<_> = fs::read_dir(store)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("catalogue-backup-") && name.ends_with(".sqlite3"))
        })
        .collect();
    backups.sort();
    while backups.len() > BACKUP_KEEP {
        let oldest = backups.remove(0);
        let wal = PathBuf::from(format!("{}-wal", oldest.display()));
        let _ = fs::remove_file(&oldest);
        let _ = fs::remove_file(wal);
        if let Some(stem) = oldest.file_stem().and_then(|s| s.to_str()) {
            let profiles = store.join(format!("{stem}-profiles"));
            let _ = fs::remove_dir_all(profiles);
        }
    }
    Ok(())
}

fn path_text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| "Non-Unicode file path".into())
}
fn root_id(db: &Connection, root: &Path) -> Result<i64> {
    let path = path_text(root)?;
    db.execute("INSERT OR IGNORE INTO roots(path) VALUES (?)", [path])?;
    Ok(db.query_row("SELECT id FROM roots WHERE path=?", [path], |r| r.get(0))?)
}
fn upsert(db: &Connection, root: i64, f: &FileRecord) -> Result<PhotoId> {
    upsert_photo(db, root, f, true)
}

fn upsert_photo(db: &Connection, root: i64, f: &FileRecord, read_sidecar: bool) -> Result<PhotoId> {
    let m = &f.metadata;
    let existing: bool = db
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM photos WHERE path=?)")?
        .query_row([path_text(&f.path)?], |r| r.get(0))?;

    let mut statement = db.prepare_cached(
        "INSERT INTO photos(root_id,path,hash,size,mtime_ns,camera,lens,capture_us,offset_minutes,
           exposure,aperture,iso,focal_length,width,height,orientation,latitude,longitude,gps_read)
         VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,1)
         ON CONFLICT(path) DO UPDATE SET root_id=excluded.root_id,hash=excluded.hash,
           size=excluded.size,mtime_ns=excluded.mtime_ns,camera=excluded.camera,lens=excluded.lens,
           capture_us=excluded.capture_us,offset_minutes=excluded.offset_minutes,exposure=excluded.exposure,
           aperture=excluded.aperture,iso=excluded.iso,focal_length=excluded.focal_length,
           width=excluded.width,height=excluded.height,orientation=excluded.orientation,present=1,
           latitude=CASE WHEN gps_override=0 THEN excluded.latitude ELSE latitude END,
           longitude=CASE WHEN gps_override=0 THEN excluded.longitude ELSE longitude END,
           gps_read=1,
           l=CASE WHEN photos.hash=excluded.hash AND photos.orientation=excluded.orientation THEN l END,
           a=CASE WHEN photos.hash=excluded.hash AND photos.orientation=excluded.orientation THEN a END,
           b=CASE WHEN photos.hash=excluded.hash AND photos.orientation=excluded.orientation THEN b END
         RETURNING id"
    )?;
    let id = statement.query_row(
        params![
            root,
            path_text(&f.path)?,
            f.hash.as_bytes().as_slice(),
            f.size,
            f.mtime_ns,
            m.camera.as_str(),
            m.lens.as_str(),
            m.capture_us,
            m.offset_minutes,
            m.exposure,
            m.aperture,
            m.iso,
            m.focal_length,
            m.width,
            m.height,
            m.orientation,
            m.gps.map(Coordinate::latitude),
            m.gps.map(Coordinate::longitude)
        ],
        |r| r.get(0),
    )?;
    if !existing && read_sidecar {
        if let Some(xmp) = ImportedXmp::sidecar(&f.path)? {
            xmp.apply(db, id)?;
        }
    }
    Ok(id)
}
/// A photo is worth more than its ratings: it is added without them.
fn xmp_issue(path: &Path, error: &impl std::fmt::Display) -> String {
    format!("{}: added without its XMP, which cannot be read: {error}", path.display())
}
pub fn hash_file(path: &Path) -> Result<blake3::Hash> {
    // Large blocks let the hash use every vector lane.
    import::stream(path, io::sink(), || Ok(()))
        .map_err(Into::into)
}
fn stamp(m: &fs::Metadata) -> Result<i64> {
    let time = m.modified()?;
    Ok(match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos())?,
        Err(e) => -i64::try_from(e.duration().as_nanos())?,
    })
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct ScanReport {
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
    pub moved: usize,
    pub unchanged: usize,
    pub cancelled: bool,
    /// Photos left out because their metadata cannot be read, and photos added
    /// without their damaged XMP, with the reason.
    pub issues: Vec<String>,
}
impl Catalogue {
    /// Progress callback returns false to cancel; cancelled scans roll back entirely.
    pub fn scan(
        &mut self,
        root: &Path,
        reader: &impl MetadataReader,
        mut progress: impl FnMut(usize, &Path) -> bool,
    ) -> Result<ScanReport> {
        self.require_writable()?;
        let root = fs::canonicalize(root)?;
        if self.store.starts_with(&root) || root.starts_with(&self.store) {
            return Err("Catalogue store and source root must be separate".into());
        }
        let tx = self.db.transaction()?;
        let rid = root_id(&tx, &root)?;
        let mut old = {
            let mut s = tx
                .prepare("SELECT path,id,hash,size,mtime_ns,present,gps_read FROM photos WHERE root_id=?")?;
            let rows = s.query_map([rid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (
                        r.get::<_, i64>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, bool>(5)?,
                        r.get::<_, bool>(6)?,
                    ),
                ))
            })?;
            rows.collect::<rusqlite::Result<std::collections::BTreeMap<_, _>>>()?
        };
        let mut report = ScanReport::default();
        let mut pending = Vec::new();
        struct Work {
            path: PathBuf,
            size: i64,
            mtime_ns: i64,
            modified: bool,
        }
        let mut work = Vec::new();
        for entry in walkdir::WalkDir::new(&root)
            .follow_links(false)
            .sort_by_file_name()
        {
            let entry = entry?;
            if !entry.file_type().is_file() || !supported(entry.path()) {
                continue;
            }
            let path = entry.path();
            if !progress(report.unchanged + work.len() + report.modified, path) {
                return Ok(ScanReport {
                    cancelled: true,
                    ..Default::default()
                });
            }
            let stat = entry.metadata()?;
            let mtime = stamp(&stat)?;
            let prior = old.get(path_text(path)?);
            if let Some((id, _, size, mt, _, gps_read)) = prior {
                if *gps_read && *size == i64::try_from(stat.len())? && *mt == mtime {
                    tx.execute("UPDATE photos SET present=1 WHERE id=?", [id])?;
                    old.remove(path_text(path)?);
                    report.unchanged += 1;
                    continue;
                }
            }
            work.push(Work {
                path: path.into(),
                size: i64::try_from(stat.len())?,
                mtime_ns: mtime,
                modified: prior.is_some(),
            });
        }
        let budget = parallel::ReadBudget::new();
        let mapped = parallel::map(&work, None, |item| {
            (|| -> Result<_> {
                // Declared before the bytes, so released after them.
                let _claim = budget.claim(u64::try_from(item.size)?);
                let content = fs::read(&item.path)?;
                let hash = blake3::hash(&content);
                let metadata = match reader.read_in(&item.path, &content) {
                    Ok(metadata) => metadata,
                    Err(error) => return Ok(Err(format!("{}: {error}", item.path.display()))),
                };
                // Embedded XMP counts for new photos without a sidecar. Its
                // error matters only if the photo turns out not to have moved.
                let xmp = if item.modified {
                    Ok(None)
                } else {
                    match ImportedXmp::sidecar(&item.path) {
                        Ok(None) => reader.xmp_in(&item.path, &content),
                        Ok(Some(_)) => Ok(None),
                        Err(error) => Err(error),
                    }
                };
                let after = fs::metadata(&item.path)?;
                if i64::try_from(after.len())? != item.size || stamp(&after)? != item.mtime_ns {
                    return Err("File changed during scan".into());
                }
                let record = FileRecord {
                    path: item.path.clone(),
                    hash,
                    size: item.size,
                    mtime_ns: item.mtime_ns,
                    metadata,
                };
                Ok(Ok((record, xmp)))
            })()
        });
        for (item, result) in work.iter().zip(mapped) {
            let known = old.remove(path_text(&item.path)?);
            let (record, xmp) = match result.ok_or("Scan worker stopped")?? {
                Ok(read) => read,
                Err(issue) => {
                    // One unreadable photo must not hold back its folder. A
                    // known one keeps its record.
                    if let Some((id, ..)) = known {
                        tx.execute("UPDATE photos SET present=1 WHERE id=?", [id])?;
                    }
                    report.issues.push(issue);
                    continue;
                }
            };
            if item.modified {
                upsert(&tx, rid, &record)?;
                report.modified += 1;
            } else {
                pending.push((record, xmp));
            }
        }
        for (record, xmp) in pending {
            let matches: Vec<_> = old
                .iter()
                .filter(|(_, (_, hash, _, _, _, _))| hash.as_slice() == record.hash.as_bytes())
                .map(|(p, _)| p.clone())
                .collect();
            if matches.len() == 1 {
                let (_, (id, _, _, _, _, _)) = old.remove_entry(&matches[0]).unwrap();
                tx.execute(
                    "UPDATE photos SET path=? WHERE id=?",
                    params![path_text(&record.path)?, id],
                )?;
                report.moved += 1;
            } else {
                report.added += 1;
            }
            let id = upsert_photo(&tx, rid, &record, xmp.is_ok())?;
            if matches.len() != 1 {
                match xmp {
                    Ok(Some(xmp)) => xmp.apply(&tx, id)?,
                    Ok(None) => {}
                    Err(error) => report.issues.push(xmp_issue(&record.path, &error)),
                }
            }
        }
        for (_, (id, _, _, _, present, _)) in old {
            if present {
                tx.execute("UPDATE photos SET present=0 WHERE id=?", [id])?;
                report.removed += 1;
            }
        }
        timeline::regroup_db(&tx)?;
        tx.commit()?;
        Ok(report)
    }
}
