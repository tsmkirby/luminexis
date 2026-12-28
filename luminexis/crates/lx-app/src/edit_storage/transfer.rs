use super::*;
use lx_library::{EditWrite, FileRecord, Result};

pub(crate) enum SettingsSource {
    Snapshot(SemanticState),
    Photo(PathBuf),
}

pub(crate) enum BatchAction {
    Copy(SettingsSource),
    Apply {
        source: SettingsSource,
        selection: lx_semantic::TransferSelection,
        before: Option<SemanticState>,
        active_edit: Option<SemanticState>,
    },
    Reset,
    Move {
        changes: Vec<CursorMove>,
        undo: bool,
    },
}

pub(crate) struct BatchRequest {
    pub store: PathBuf,
    pub active: Option<(u64, PathBuf, SemanticState)>,
    pub targets: Vec<PathBuf>,
    pub action: BatchAction,
    pub label: &'static str,
}

#[derive(Clone)]
pub(crate) struct CursorMove {
    pub path: PathBuf,
    pub before: i64,
    pub after: i64,
}

pub(crate) struct BatchResult {
    pub store: PathBuf,
    pub copied: Option<SemanticState>,
    pub changes: Vec<CursorMove>,
    pub saved: Vec<(PhotoId, bool)>,
    pub active: Option<(u64, History<SemanticState>)>,
}

struct Prepared {
    path: PathBuf,
    identity_path: PathBuf,
    active_key: Option<u64>,
    photo: Option<PhotoId>,
    file: Option<FileRecord>,
    revision: i64,
    active_history: Option<History<SemanticState>>,
    cursor: i64,
    before: i64,
    steps: Vec<EditStep<Vec<u8>>>,
}

fn read(
    catalogue: &Catalogue,
    photo: Option<PhotoId>,
) -> Result<(i64, Option<History<SemanticState>>)> {
    let Some(id) = photo else {
        return Ok((0, None));
    };
    let saved = load_history(catalogue, id)?;
    let revision = saved.revision;
    let history = History::from_saved(saved, same_edit);
    if revision != 0 && history.is_none() {
        return Err("A selected photo has unreadable edit history".into());
    }
    Ok((revision, history))
}

impl SettingsSource {
    fn load(self, catalogue: &Catalogue) -> Result<SemanticState> {
        match self {
            Self::Snapshot(state) => Ok(state),
            Self::Photo(path) => {
                let (id, _) = resolve_photo(catalogue, &path)?;
                let (_, history) = read(catalogue, id)?;
                match history {
                    Some(history) => Ok(history.current()),
                    None => Ok(crate::worker::native_edit_root(&path)?),
                }
            }
        }
    }
}

pub(super) fn run(
    catalogues: &mut HashMap<PathBuf, Catalogue>,
    bindings: &mut HashMap<u64, Binding>,
    request: BatchRequest,
) -> Result<BatchResult> {
    let BatchRequest {
        store,
        active,
        targets,
        action,
        label,
    } = request;
    let catalogue = match catalogues.entry(store.clone()) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(entry) => entry.insert(Catalogue::open(&store)?),
    };
    let mut result = BatchResult {
        store,
        copied: None,
        changes: Vec::new(),
        saved: Vec::new(),
        active: None,
    };
    let action = match action {
        BatchAction::Copy(source) => {
            result.copied = Some(source.load(catalogue)?);
            return Ok(result);
        }
        BatchAction::Apply {
            source,
            selection,
            before,
            active_edit,
        } => BatchAction::Apply {
            source: SettingsSource::Snapshot(source.load(catalogue)?),
            selection,
            before,
            active_edit,
        },
        action => action,
    };
    let mut prepared = Vec::new();
    for path in targets {
        let active = active.as_ref().filter(|(_, current, _)| *current == path);
        let binding = active.and_then(|(key, _, _)| bindings.get(key));
        if active.is_some() && binding.is_none_or(|binding| binding.store != result.store) {
            return Err("Reopen the active photo before applying settings".into());
        }
        let (photo, photo_path) = resolve_photo(catalogue, &path)?;
        let (revision, history) = read(catalogue, photo)?;
        if binding.is_some_and(|binding| binding.revision != revision) {
            return Err("Edit history changed in another session. Reopen the active photo.".into());
        }
        let mut history = match history {
            Some(history) => history,
            None if matches!(action, BatchAction::Reset) => continue,
            None if matches!(action, BatchAction::Move { .. }) => {
                return Err("A photo's batch history is missing".into());
            }
            None => History::new(
                match active {
                    Some((_, _, root)) => root.clone(),
                    None => crate::worker::native_edit_root(&path)?,
                },
                same_edit,
            ),
        };
        let before_cursor = history.stored_cursor();
        let mut steps = Vec::new();
        if let BatchAction::Move { changes, undo } = &action {
            let change = changes
                .iter()
                .find(|change| change.path == path)
                .ok_or("Missing batch cursor")?;
            let (from, to) = if *undo {
                (change.after, change.before)
            } else {
                (change.before, change.after)
            };
            if before_cursor != from || !history.restore_stored(to) {
                return Err(
                    "A selected photo's history has moved. Restore its batch step before retrying."
                        .into(),
                );
            }
        } else {
            let root = history.initial();
            let state = match &action {
                BatchAction::Apply {
                    source: SettingsSource::Snapshot(source),
                    selection,
                    before,
                    active_edit,
                } => {
                    let mut state = if let Some(state) = active_edit.as_ref().filter(|_| active.is_some()) {
                        state.clone()
                    } else {
                        let mut state = history.current();
                        // Edits saved before lens switches have no recorded lens name.
                        if source.lens_options.manual
                            && state.lens_name.is_empty()
                            && let Some(id) = photo
                            && let Some(record) = catalogue.photo(id)?
                        {
                            state.lens_name = record.file.metadata.lens;
                        }
                        state.transfer_from(source, *selection, before.as_ref());
                        state
                    };
                    rebase(catalogue, photo, &mut state)?;
                    state
                }
                BatchAction::Reset => root.clone(),
                _ => unreachable!(),
            };
            if !history.push_named(state, label.to_owned()) {
                continue;
            }
            if revision == 0 {
                steps.push(encode_owned(history.stored_step(0), None)?);
            }
            steps.push(encode_owned(
                history.stored_step(history.cursor()),
                Some(&root),
            )?);
        }
        let file = if photo.is_none() {
            Some(Catalogue::edit_source(
                photo_path.clone(),
                &crate::controller::library::exiv2(),
            )?)
        } else {
            None
        };
        let cursor = history.stored_cursor();
        prepared.push(Prepared {
            path,
            identity_path: photo_path,
            active_key: active.map(|(key, _, _)| *key),
            photo,
            file,
            revision,
            active_history: active.map(|_| history),
            cursor,
            before: before_cursor,
            steps,
        });
    }
    let encoded: Vec<Vec<_>> = prepared
        .iter()
        .map(|entry| {
            entry
                .steps
                .iter()
                .map(|step| EditStep {
                    id: step.id,
                    parent: step.parent,
                    label: step.label.clone(),
                    timestamp_us: step.timestamp_us,
                    state: step.state.as_slice(),
                })
                .collect()
        })
        .collect();
    let writes: Vec<_> = prepared
        .iter()
        .zip(&encoded)
        .map(|(entry, steps)| EditWrite {
            photo: entry.photo.map(|id| (id, entry.identity_path.as_path())),
            source: entry.file.as_ref(),
            revision: entry.revision,
            cursor: entry.cursor,
            steps,
        })
        .collect();
    if writes.is_empty() {
        return Ok(result);
    }
    let ids = catalogue.save_edits(&writes)?;
    for (entry, id) in prepared.into_iter().zip(ids) {
        let cursor = entry.cursor;
        result.saved.push((id, catalogue.is_edited(id).unwrap_or(cursor != 0)));
        if let Some((key, history)) = entry.active_key.zip(entry.active_history) {
            let binding = bindings.get_mut(&key).expect("validated active binding");
            binding.revision = entry.revision + 1;
            binding.photo = Some(id);
            result.active = Some((key, history));
        }
        result.changes.push(CursorMove {
            path: entry.path,
            before: entry.before,
            after: cursor,
        });
    }
    Ok(result)
}

/// A camera profile fits one body. Copied settings use the profile of the same
/// name for the body of this photo.
fn rebase(catalogue: &Catalogue, photo: Option<PhotoId>, state: &mut SemanticState) -> Result<()> {
    let base = state.look.and_then(|look| look.base);
    if state.camera_profile.is_none() && base.is_none() {
        return Ok(());
    }
    let Some(record) = photo.map(|id| catalogue.photo(id)).transpose()?.flatten() else { return Ok(()) };
    let body = lx_profiles::split_camera(&record.file.metadata.camera);
    let wanted: Vec<_> = state.camera_profile.into_iter().chain(base).collect();
    let found = catalogue.camera_profiles_for_body(body, &wanted);
    if let Some(Some(profile)) = state.camera_profile.and(found.first()) {
        state.camera_profile = Some(*profile);
    }
    if let (Some(look), Some(_)) = (&mut state.look, base) {
        // Without a fitting profile the look runs on the one of the photo.
        look.base = found.last().copied().flatten();
    }
    Ok(())
}

fn encode_owned(step: Step, root: Option<&SemanticState>) -> Result<EditStep<Vec<u8>>> {
    Ok(EditStep {
        id: step.id,
        parent: step.parent,
        label: step.label,
        timestamp_us: step.timestamp_us,
        state: step.state.encode_edit(root)?,
    })
}
