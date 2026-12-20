use super::*;
use rusqlite::types::Value;
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalMode {
    Library,
    Recycle,
    Permanent,
}

#[derive(Clone, Debug)]
pub struct RemovalPlan {
    pub selected: Vec<Photo>,
    pub related: Vec<Photo>,
}
impl RemovalPlan {
    pub fn photos(&self, include_related: bool) -> impl Iterator<Item = &Photo> {
        self.selected
            .iter()
            .chain(self.related.iter().take(if include_related {
                self.related.len()
            } else {
                0
            }))
    }
    pub fn total_size(&self, include_related: bool) -> i64 {
        self.photos(include_related).map(|p| p.file.size).sum()
    }
    pub fn folders(&self, include_related: bool) -> BTreeSet<PathBuf> {
        self.photos(include_related)
            .filter_map(|p| p.file.path.parent().map(Path::to_owned))
            .collect()
    }
}
struct RemovedRow {
    values: Vec<Value>,
    tags: Vec<String>,
    edits: Vec<(String, i64)>,
    edit_steps: Vec<Vec<Value>>,
    edit_head: Vec<Vec<Value>>,
}

fn edit_rows(db: &Connection, table: &str, id: PhotoId) -> Result<Vec<Vec<Value>>> {
    let mut stmt = db.prepare(&format!("SELECT * FROM {table} WHERE photo_id=?"))?;
    let columns = stmt.column_count();
    Ok(stmt.query_map([id], |row| (0..columns).map(|column| row.get(column)).collect())?
        .collect::<rusqlite::Result<_>>()?)
}

fn restore_edit_rows(db: &Connection, table: &str, rows: &[Vec<Value>]) -> Result<()> {
    for row in rows {
        let placeholders = vec!["?"; row.len()].join(",");
        db.execute(
            &format!("INSERT INTO {table} VALUES ({placeholders})"),
            rusqlite::params_from_iter(row),
        )?;
    }
    Ok(())
}
pub struct RemovalUndo {
    rows: Vec<RemovedRow>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum PairKind {
    Raw,
    Jpeg,
}
fn pair_key(photo: &Photo) -> Option<(String, String, PairKind)> {
    let p = &photo.file.path;
    let extension = p.extension()?.to_string_lossy().to_ascii_lowercase();
    let kind = match extension.as_str() {
        "jpg" | "jpeg" => PairKind::Jpeg,
        "tif" | "tiff" => return None,
        _ if supported(p) => PairKind::Raw,
        _ => return None,
    };
    Some((
        p.parent()?.to_string_lossy().to_lowercase(),
        p.file_stem()?.to_string_lossy().to_lowercase(),
        kind,
    ))
}
impl Catalogue {
    pub fn removal_plan(&self, ids: impl IntoIterator<Item = PhotoId>) -> Result<RemovalPlan> {
        let ids: HashSet<_> = ids.into_iter().collect();
        let mut selected = Vec::new();
        let mut related = Vec::new();
        for id in &ids {
            selected.push(self.photo(*id)?.ok_or("Photo no longer exists")?);
        }
        selected.sort_by_key(|p| p.id);
        let hashes: HashSet<_> = selected.iter().map(|p| p.file.hash).collect();
        let pairs: HashSet<_> = selected.iter().filter_map(pair_key).collect();
        for id in self.query(&Filter::default())? {
            if !ids.contains(&id) {
                if let Some(photo) = self.photo(id)? {
                    let paired = pair_key(&photo).is_some_and(|(folder, stem, kind)| {
                        pairs.contains(&(
                            folder,
                            stem,
                            if kind == PairKind::Raw {
                                PairKind::Jpeg
                            } else {
                                PairKind::Raw
                            },
                        ))
                    });
                    if hashes.contains(&photo.file.hash) || paired {
                        related.push(photo);
                    }
                }
            }
        }
        Ok(RemovalPlan { selected, related })
    }
    fn snapshot(&self, photo: &Photo) -> Result<RemovedRow> {
        let mut stmt = self.db.prepare("SELECT * FROM photos WHERE id=?")?;
        let count = stmt.column_count();
        let values = stmt.query_row([photo.id], |r| {
            (0..count).map(|i| r.get::<_, Value>(i)).collect()
        })?;
        Ok(RemovedRow {
            values,
            tags: self.tags(photo.id)?,
            edits: self.edits(photo.id)?,
            edit_steps: edit_rows(&self.db, "edit_steps", photo.id)?,
            edit_head: edit_rows(&self.db, "edit_heads", photo.id)?,
        })
    }
    fn drop_record(db: &Connection, id: PhotoId) -> Result<()> {
        db.execute("DELETE FROM tags WHERE photo_id=?", [id])?;
        db.execute("DELETE FROM edits WHERE photo_id=?", [id])?;
        db.execute("DELETE FROM photos WHERE id=?", [id])?;
        Ok(())
    }
    fn drop_thumbnail(&self, photo: &Photo) -> Result<()> {
        let shared: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM photos WHERE hash=? AND orientation=?)",
            params![
                photo.file.hash.as_bytes().as_slice(),
                photo.file.metadata.orientation
            ],
            |r| r.get(0),
        )?;
        if !shared {
            for edge in [256, 1024] {
                let thumb = self.store().join(format!(
                    "thumbnails/v1/{edge}/{}-{}.jpg",
                    photo.file.hash, photo.file.metadata.orientation
                ));
                match fs::remove_file(thumb) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(())
    }
    /// Execute only after the user confirms a plan. Revalidate paths and hashes
    /// before touching the file system. Successful disk operations are committed
    /// individually so a later failure leaves the catalogue consistent.
    pub fn execute_removal(
        &self,
        plan: &RemovalPlan,
        mode: RemovalMode,
        include_related: bool,
    ) -> Result<Option<RemovalUndo>> {
        self.require_writable()?;
        let photos: Vec<_> = plan.photos(include_related).collect();
        let library_tx = (mode == RemovalMode::Library)
            .then(|| rusqlite::Transaction::new_unchecked(&self.db, rusqlite::TransactionBehavior::Immediate))
            .transpose()?;
        let mut snapshots = Vec::new();
        for photo in &photos {
            let current = self.photo(photo.id)?.ok_or("Photo no longer exists")?;
            if current.file.path != photo.file.path || current.file.hash != photo.file.hash {
                return Err("Catalogue changed since confirmation".into());
            }
            if mode == RemovalMode::Library {
                snapshots.push(self.snapshot(photo)?);
            } else {
                #[cfg(windows)]
                if mode == RemovalMode::Recycle {
                    recycle_bin_count(&photo.file.path)?;
                }
                let stat = fs::symlink_metadata(&photo.file.path)?;
                if !stat.is_file()
                    || stat.file_type().is_symlink()
                    || hash_file(&photo.file.path)? != photo.file.hash
                {
                    return Err(format!(
                        "Source changed since confirmation: {}",
                        photo.file.path.display()
                    )
                    .into());
                }
            }
        }
        if let Some(tx) = library_tx {
            for photo in &photos {
                Self::drop_record(&tx, photo.id)?;
            }
            for photo in photos {
                self.drop_thumbnail(photo)?;
            }
            tx.commit()?;
            return Ok(Some(RemovalUndo { rows: snapshots }));
        }
        for photo in photos {
            // Check again immediately before the shell operation: a batch may
            // take time, and source files may have changed since preflight.
            if hash_file(&photo.file.path)? != photo.file.hash {
                return Err("File changed during removal".into());
            }
            let tx = self.db.unchecked_transaction()?;
            Self::drop_record(&tx, photo.id)?;
            match mode {
                RemovalMode::Library => {}
                RemovalMode::Permanent => fs::remove_file(&photo.file.path)?,
                RemovalMode::Recycle => recycle(&photo.file.path)?,
            }
            tx.commit()?;
            self.drop_thumbnail(photo)?;
        }
        Ok(None)
    }
    pub fn undo_removal(&self, undo: &RemovalUndo) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for row in &undo.rows {
            let placeholders = vec!["?"; row.values.len()].join(",");
            tx.execute(
                &format!("INSERT INTO photos VALUES ({placeholders})"),
                rusqlite::params_from_iter(&row.values),
            )?;
            let id = &row.values[0];
            for tag in &row.tags {
                tx.execute("INSERT INTO tags VALUES (?,?)", params![id, tag])?;
            }
            for (history, node) in &row.edits {
                tx.execute(
                    "INSERT INTO edits VALUES (?,?,?)",
                    params![id, history, node],
                )?;
            }
            restore_edit_rows(&tx, "edit_steps", &row.edit_steps)?;
            restore_edit_rows(&tx, "edit_heads", &row.edit_head)?;
        }
        tx.commit()?;
        Ok(())
    }
}
#[cfg(windows)]
fn recycle(path: &Path) -> Result<()> {
    // A shell delete may fall back to permanent deletion when the bin is
    // unavailable. Refuse before requesting it if the volume's bin is inaccessible.
    recycle_bin_count(path)?;

    use windows::{
        Win32::{System::Com::*, UI::Shell::*},
        core::HSTRING,
    };
    // The shell operation runs on a dedicated STA, never on the Slint event loop's COM apartment.
    let path = path.to_owned();
    std::thread::spawn(move || -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
            let _apartment = Apartment;
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            operation.SetOperationFlags(
                FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NO_UI | FOF_FILESONLY,
            )?;
            let display = path.to_string_lossy();
            let shell_path = display.strip_prefix(r"\\?\").unwrap_or(&display);
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(shell_path), None)?;
            operation.DeleteItem(&item, None)?;
            operation.PerformOperations()?;
            if operation.GetAnyOperationsAborted()?.as_bool() || path.exists() {
                return Err("Recycle Bin operation did not complete".into());
            }
        }
        Ok(())
    })
    .join()
    .map_err(|_| "Recycle worker failed")?
}
#[cfg(not(windows))]
fn recycle(_: &Path) -> Result<()> {
    Err("Recycle Bin is unavailable on this platform".into())
}

#[cfg(windows)]
pub fn recycle_bin_count(path: &Path) -> Result<i64> {
    use std::path::{Component, Prefix};
    use windows::{
        Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW},
        core::HSTRING,
    };
    let absolute = fs::canonicalize(path)?;
    let Some(Component::Prefix(prefix)) = absolute.components().next() else {
        return Err("Recycle Bin needs a local drive".into());
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return Err("Recycle Bin needs a local drive".into()),
    };
    let root = HSTRING::from(format!("{}:\\", drive as char));
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        SHQueryRecycleBinW(&root, &mut info)?;
    }
    Ok(info.i64NumItems)
}
