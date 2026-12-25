use super::*;
use rusqlite::{Transaction, TransactionBehavior};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct EditStep<T> {
    pub id: i64,
    pub parent: Option<i64>,
    pub label: String,
    pub timestamp_us: i64,
    pub state: T,
}

pub struct EditWrite<'a> {
    pub photo: Option<(PhotoId, &'a Path)>,
    pub source: Option<&'a FileRecord>,
    pub revision: i64,
    pub cursor: i64,
    pub steps: &'a [EditStep<&'a [u8]>],
}

pub struct SavedHistory<T> {
    pub cursor: i64,
    pub revision: i64,
    pub next_id: i64,
    pub steps: Vec<EditStep<T>>,
    pub preferred: HashMap<i64, i64>,
    pub recovered: bool,
}

impl<T> Default for SavedHistory<T> {
    fn default() -> Self {
        Self {
            cursor: 0,
            revision: 0,
            next_id: 1,
            steps: Vec::new(),
            preferred: HashMap::new(),
            recovered: false,
        }
    }
}

fn checksum(step: &EditStep<&[u8]>) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();
    hash.update(&step.id.to_le_bytes());
    hash.update(&step.parent.unwrap_or(-1).to_le_bytes());
    hash.update(&step.timestamp_us.to_le_bytes());
    hash.update(&(step.label.len() as u64).to_le_bytes());
    hash.update(step.label.as_bytes());
    hash.update(step.state);
    hash.finalize()
}

fn head_checksum(photo: PhotoId, cursor: i64, revision: i64) -> blake3::Hash {
    let mut bytes = [0; 24];
    bytes[..8].copy_from_slice(&photo.to_le_bytes());
    bytes[8..16].copy_from_slice(&cursor.to_le_bytes());
    bytes[16..].copy_from_slice(&revision.to_le_bytes());
    blake3::hash(&bytes)
}

impl Catalogue {
    pub fn photo_id_at(&self, path: &Path) -> Result<Option<PhotoId>> {
        Ok(self
            .db
            .prepare_cached("SELECT id FROM photos WHERE path=?")?
            .query_row([path_text(path)?], |row| row.get(0))
            .optional()?)
    }

    /// Prepare a direct-open source for registration. The caller can do the
    /// expensive file reads before taking the SQLite writer lock.
    pub fn edit_source(path: PathBuf, reader: &impl MetadataReader) -> Result<FileRecord> {
        let before = fs::metadata(&path)?;
        let hash = hash_file(&path)?;
        let metadata = reader.read(&path).unwrap_or_default();
        let after = fs::metadata(&path)?;
        let mtime_ns = stamp(&before)?;
        if after.len() != before.len() || stamp(&after)? != mtime_ns {
            return Err("Source changed while registering it for edit history".into());
        }
        Ok(FileRecord {
            path,
            hash,
            metadata,
            size: i64::try_from(before.len())?,
            mtime_ns,
        })
    }

    /// Add the root and first edit, append one step, or move the cursor.
    /// The revision prevents an older editor from silently overwriting a newer history.
    pub fn save_edit(
        &mut self,
        photo: Option<(PhotoId, &Path)>,
        source: Option<&FileRecord>,
        revision: i64,
        cursor: i64,
        steps: &[EditStep<&[u8]>],
    ) -> Result<PhotoId> {
        Ok(self.save_edits(&[EditWrite { photo, source, revision, cursor, steps }])?[0])
    }

    /// Commit every photo's history update or roll back the entire selection.
    pub fn save_edits(&mut self, writes: &[EditWrite<'_>]) -> Result<Vec<PhotoId>> {
        self.require_writable()?;
        let store = &self.store;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ids = writes.iter().map(|write| Self::write_edit(&tx, store, write))
            .collect::<Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(ids)
    }

    fn write_edit(tx: &Transaction<'_>, store: &Path, write: &EditWrite<'_>) -> Result<PhotoId> {
        let EditWrite { photo, source, revision, cursor, steps } = *write;
        let id = match (photo, source) {
            (Some((id, path)), _) => {
                if !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM photos WHERE id=? AND path=?)",
                    params![id, path_text(path)?],
                    |row| row.get::<_, bool>(0),
                )? {
                    return Err("Photo was removed or moved before the edit could be saved".into());
                }
                id
            }
            (None, Some(file)) => {
                let parent = file.path.parent().ok_or("Source has no parent folder")?;
                if parent.starts_with(store) {
                    return Err(
                        "Photos inside the catalogue store cannot be registered as sources".into(),
                    );
                }
                let existing = tx
                    .query_row(
                        "SELECT id, hash FROM photos WHERE path=?",
                        [path_text(&file.path)?],
                        |r| Ok((r.get::<_, PhotoId>(0)?, r.get::<_, Vec<u8>>(1)?)),
                    )
                    .optional()?;
                match existing {
                    Some((id, hash)) if hash == file.hash.as_bytes().as_slice() => id,
                    Some(_) => {
                        return Err(
                            "Catalogue source changed before the edit could be saved".into()
                        );
                    }
                    None => upsert(tx, root_id(tx, parent)?, file)?,
                }
            }
            _ => return Err("Missing photo identity for edit history".into()),
        };
        let old: i64 = tx
            .query_row(
                "SELECT COALESCE((SELECT revision FROM edit_heads WHERE photo_id=p.id),0)
             FROM photos p WHERE p.id=?",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or("Photo was removed before the edit could be saved")?;
        if revision != old {
            return Err("Edit history changed in another session. Reopen the photo to load the saved history.".into());
        }
        for step in steps {
            if step.parent.is_none() != (step.id == 0) {
                return Err("Invalid edit tree root".into());
            }
            if let Some(parent) = step.parent {
                if !step_exists(tx, id, parent)? {
                    return Err("Edit step is missing its parent".into());
                }
            }
            tx.execute(
                "INSERT INTO edit_steps(photo_id,step,parent,label,timestamp_us,state,checksum) VALUES (?,?,?,?,?,?,?)",
                params![id, step.id, step.parent, step.label, step.timestamp_us, step.state, checksum(step).as_bytes().as_slice()],
            )?;
        }
        if !step_exists(tx, id, cursor)? {
            return Err("Edit cursor points to a missing step".into());
        }
        if steps.is_empty() {
            // Restoring a branch changes the preferred redo path back to the root.
            tx.execute(
                "WITH RECURSIVE route(step,parent) AS (
                   SELECT step,parent FROM edit_steps WHERE photo_id=?1 AND step=?2
                   UNION ALL SELECT s.step,s.parent FROM edit_steps s JOIN route r
                   ON s.photo_id=?1 AND s.step=r.parent AND s.step<r.step
                 )
                 UPDATE edit_steps AS s SET preferred=r.step FROM route r
                 WHERE s.photo_id=?1 AND s.step=r.parent AND s.preferred IS NOT r.step",
                params![id, cursor],
            )?;
        } else if let Some(parent) = steps.last().and_then(|step| step.parent) {
            tx.execute(
                "UPDATE edit_steps SET preferred=? WHERE photo_id=? AND step=?",
                params![cursor, id, parent],
            )?;
        }
        let revision = revision.checked_add(1).ok_or("Edit revision overflow")?;
        tx.execute(
            "INSERT INTO edit_heads VALUES (?,?,?,?) ON CONFLICT(photo_id) DO UPDATE
             SET cursor=excluded.cursor, revision=excluded.revision, checksum=excluded.checksum",
            params![
                id,
                cursor,
                revision,
                head_checksum(id, cursor, revision).as_bytes().as_slice()
            ],
        )?;
        Ok(id)
    }

    /// Rewrite the current step's state in place. Used when Auto is resolved on first render
    /// and must be stored without adding an undo entry.
    pub fn replace_current_edit_state(
        &mut self,
        id: PhotoId,
        revision: i64,
        cursor: i64,
        state: &[u8],
    ) -> Result<()> {
        self.require_writable()?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old: i64 = tx
            .query_row(
                "SELECT COALESCE((SELECT revision FROM edit_heads WHERE photo_id=p.id),0)
             FROM photos p WHERE p.id=?",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or("Photo was removed before the edit could be saved")?;
        if revision != old {
            return Err("Edit history changed in another session. Reopen the photo to load the saved history.".into());
        }
        let (parent, label, timestamp_us): (Option<i64>, String, i64) = tx.query_row(
            "SELECT parent,label,timestamp_us FROM edit_steps WHERE photo_id=? AND step=?",
            params![id, cursor],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let record = EditStep {
            id: cursor,
            parent,
            label,
            timestamp_us,
            state,
        };
        tx.execute(
            "UPDATE edit_steps SET state=?, checksum=? WHERE photo_id=? AND step=?",
            params![state, checksum(&record).as_bytes().as_slice(), id, cursor],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Verify snapshots independently. A malformed step and its descendants
    /// are skipped, while intact branches and their redo choices are retained.
    pub fn load_edit_history<T>(
        &self,
        id: PhotoId,
        mut decode: impl FnMut(&[u8], Option<&T>) -> Result<T>,
    ) -> Result<SavedHistory<T>> {
        let mut intact = std::collections::HashSet::new();
        self.load_edit_history_inner(id, |root, rows| {
            let mut states = Vec::with_capacity(rows.len());
            for row in rows {
                let state = if row.parent.is_none_or(|parent| intact.contains(&parent)) {
                    decode(
                        &row.state,
                        root.or_else(|| states.first().and_then(Option::as_ref)),
                    )
                    .ok()
                } else {
                    None
                };
                if state.is_some() {
                    intact.insert(row.id);
                }
                states.push(state);
            }
            states
        })
    }

    /// Verify bounded batches inside one SQLite snapshot. The caller can
    /// decode each batch of descendants against the root on its worker pool.
    /// Results must be returned in the original row order.
    pub fn load_edit_history_batch<T>(
        &self,
        id: PhotoId,
        decode_root: impl Fn(&[u8]) -> Result<T>,
        decode_descendants: impl Fn(&T, &[EditStep<Vec<u8>>]) -> Vec<Option<T>>,
    ) -> Result<SavedHistory<T>> {
        self.load_edit_history_inner(id, |saved_root, rows| {
            if let Some(root) = saved_root {
                return decode_descendants(root, rows);
            }
            let Some((root, descendants)) = rows.split_first() else {
                return Vec::new();
            };
            if root.id != 0 {
                return std::iter::repeat_with(|| None).take(rows.len()).collect();
            }
            let Ok(root) = decode_root(&root.state) else {
                return std::iter::repeat_with(|| None).take(rows.len()).collect();
            };
            let states = decode_descendants(&root, descendants);
            std::iter::once(Some(root)).chain(states).collect()
        })
    }

    fn load_edit_history_inner<T>(
        &self,
        id: PhotoId,
        mut decode: impl FnMut(Option<&T>, &[EditStep<Vec<u8>>]) -> Vec<Option<T>>,
    ) -> Result<SavedHistory<T>> {
        let mut result = SavedHistory::default();
        // Keep the head and tree in the same WAL read snapshot.
        let tx = self.db.unchecked_transaction()?;
        let head = tx
            .prepare_cached("SELECT cursor,revision,checksum FROM edit_heads WHERE photo_id=?")?
            .query_row([id], |r| {
                Ok((
                    r.get::<_, i64>(0).ok(),
                    r.get::<_, i64>(1)?,
                    r.get::<_, Vec<u8>>(2).ok(),
                ))
            })
            .optional()?;
        let Some((cursor, revision, expected_head_checksum)) = head else {
            return Ok(result);
        };
        let head_intact = cursor.is_some_and(|cursor| {
            expected_head_checksum.as_deref()
                == Some(head_checksum(id, cursor, revision).as_bytes().as_slice())
        });
        result.revision = revision;
        let mut stmt = tx.prepare_cached(
            "SELECT step,parent,label,timestamp_us,state,checksum,preferred
             FROM edit_steps WHERE photo_id=? ORDER BY step",
        )?;
        let mut rows = stmt.query([id])?;
        let mut parents = HashMap::new();
        let mut verified = std::collections::HashSet::new();
        let mut good = HashMap::new();
        let mut checked = Vec::new();
        let mut checked_bytes = 0;
        while let Some(row) = rows.next()? {
            let step: i64 = row.get(0)?;
            result.next_id = step.checked_add(1).ok_or("Edit step overflow")?;
            let parent = row
                .get::<_, Option<i64>>(1)
                .ok()
                .flatten()
                .filter(|p| *p < step);
            parents.insert(step, parent);
            let record = (|| -> Result<_> {
                let bytes = row.get_ref(4)?.as_blob()?;
                let record = EditStep {
                    id: step,
                    parent: row.get(1)?,
                    label: row.get(2)?,
                    timestamp_us: row.get(3)?,
                    state: bytes,
                };
                if record.parent != parent
                    || !(step == 0 && parent.is_none()
                        || parent.is_some_and(|p| verified.contains(&p)))
                    || checksum(&record).as_bytes().as_slice() != row.get_ref(5)?.as_blob()?
                {
                    return Err("Damaged edit step".into());
                }
                Ok(EditStep {
                    id: step,
                    parent,
                    label: record.label,
                    timestamp_us: record.timestamp_us,
                    state: bytes.to_vec(),
                })
            })();
            match record {
                Ok(record) => {
                    verified.insert(step);
                    if !checked.is_empty() && checked_bytes + record.state.len() > 1024 * 1024 {
                        decode_steps(&mut result, &mut good, &mut checked, &mut decode)?;
                        checked_bytes = 0;
                    }
                    checked_bytes += record.state.len();
                    checked.push(record);
                    if let Ok(Some(preferred)) = row.get::<_, Option<i64>>(6) {
                        result.preferred.insert(step, preferred);
                    }
                }
                Err(_) => result.recovered = true,
            }
            // Bound the borrowed SQLite snapshot's copied payload while the
            // caller decodes it. Large individual masks get their own batch.
            if checked.len() == 128 || checked_bytes >= 1024 * 1024 {
                decode_steps(&mut result, &mut good, &mut checked, &mut decode)?;
                checked_bytes = 0;
            }
        }
        decode_steps(&mut result, &mut good, &mut checked, &mut decode)?;
        result
            .preferred
            .retain(|step, child| good.get(child) == Some(&Some(*step)));
        for step in result.steps.iter().rev() {
            if let Some(parent) = step.parent {
                result.preferred.entry(parent).or_insert(step.id);
            }
        }
        if !head_intact {
            result.recovered = true;
            result.cursor = result.steps.last().map_or(0, |step| step.id);
            return Ok(result);
        }
        let cursor = cursor.unwrap_or_default();
        result.cursor = cursor;
        while !good.contains_key(&result.cursor) {
            result.recovered = true;
            if let Some(Some(parent)) = parents.get(&result.cursor) {
                result.cursor = *parent;
            } else {
                result.cursor = result
                    .steps
                    .iter()
                    .rev()
                    .find(|step| step.id < cursor)
                    .map_or(0, |step| step.id);
                break;
            }
        }
        Ok(result)
    }

    pub fn is_edited(&self, id: PhotoId) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM edit_heads WHERE photo_id=?1 AND cursor>0)
                 OR EXISTS(SELECT 1 FROM edits WHERE photo_id=?1)",
            )?
            .query_row([id], |r| r.get(0))?)
    }
}

fn decode_steps<T>(
    history: &mut SavedHistory<T>,
    good: &mut HashMap<i64, Option<i64>>,
    checked: &mut Vec<EditStep<Vec<u8>>>,
    decode: &mut impl FnMut(Option<&T>, &[EditStep<Vec<u8>>]) -> Vec<Option<T>>,
) -> Result<()> {
    if checked.is_empty() {
        return Ok(());
    }
    let decoded = decode(history.steps.first().map(|root| &root.state), checked);
    if checked.len() != decoded.len() {
        return Err("Incorrect number of decoded edit steps".into());
    }
    for (record, state) in checked.drain(..).zip(decoded) {
        if let Some(state) = state.filter(|_| {
            record
                .parent
                .is_none_or(|parent| good.contains_key(&parent))
        }) {
            good.insert(record.id, record.parent);
            history.steps.push(EditStep {
                id: record.id,
                parent: record.parent,
                label: record.label,
                timestamp_us: record.timestamp_us,
                state,
            });
        } else {
            history.preferred.remove(&record.id);
            history.recovered = true;
        }
    }
    Ok(())
}

fn step_exists(db: &Connection, photo: PhotoId, step: i64) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM edit_steps WHERE photo_id=? AND step=?)")?
        .query_row(params![photo, step], |r| r.get(0))?)
}
