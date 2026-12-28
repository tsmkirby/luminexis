use super::{Metadata, Preferences, Result, Settings, check_cancelled, publish_samples};
use crate::worker::Req;
use lx_library::{Catalogue, PhotoId};
use lx_semantic::SemanticState;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

pub enum Source {
    Photo(PathBuf),
    /// Snapshot when Develop queues a photo, before any pending tier can commit.
    Develop(PathBuf, Box<SemanticState>),
    /// A file with an edit that is not in a catalogue. Used by the export bench.
    Edited(PathBuf, Box<SemanticState>),
    Library(PhotoId),
}

pub struct PhotoJob {
    pub id: i32,
    pub source: Source,
    pub cancelled: Arc<AtomicBool>,
}

pub struct Batch {
    pub store: Option<PathBuf>,
    pub fence: mpsc::Receiver<()>,
    pub settings: Settings,
    pub preferences: Preferences,
    pub photos: Vec<PhotoJob>,
}

pub enum Status {
    Rendering,
    Finishing(PathBuf, u32, u32),
    Encoding,
    Finished(PathBuf, Option<Result<()>>),
    Cancelled,
    Failed(String),
}

pub struct Queue {
    pub submit: Option<mpsc::Sender<Batch>>,
    pub events: mpsc::Receiver<(i32, Status)>,
    stopping: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Queue {
    pub fn new(render: mpsc::Sender<Req>) -> Self {
        let (submit, receiver) = mpsc::channel();
        let (send, events) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let worker = thread::Builder::new()
            .name("lx-export".into())
            .spawn(move || {
                while let Ok(batch) = receiver.recv() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    run(batch, &render, &send, &stop);
                }
            })
            .expect("spawn export worker");
        Self {
            submit: Some(submit),
            events,
            stopping,
            worker: Some(worker),
        }
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.submit.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run(
    batch: Batch,
    render: &mpsc::Sender<Req>,
    events: &mpsc::Sender<(i32, Status)>,
    stop: &AtomicBool,
) {
    let catalogue = (|| -> Result<Option<Catalogue>> {
        batch.fence.recv()?;
        Ok(batch.store.as_ref().map(Catalogue::open).transpose()?)
    })();
    let mut completed = None;
    let count = batch.photos.len();
    for (index, job) in batch.photos.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let status = |state| {
            let _ = events.send((job.id, state));
        };
        let result = (|| -> Result<_> {
            check_cancelled(&job.cancelled)?;
            let catalogue = catalogue.as_ref().map_err(|err| err.to_string())?.as_ref();
            let (path, id) = match &job.source {
                Source::Photo(path) | Source::Develop(path, _) => {
                    let id = if let Some(catalogue) = catalogue {
                        match catalogue.photo_id_at(path)? {
                            Some(id) => Some(id),
                            None => catalogue.photo_id_at(&std::fs::canonicalize(path)?)?,
                        }
                    } else {
                        None
                    };
                    (path.clone(), id)
                }
                Source::Edited(path, _) => (path.clone(), None),
                Source::Library(id) => {
                    let photo = catalogue
                        .ok_or("Library catalogue was closed")?
                        .photo(*id)?
                        .ok_or("Photo was removed")?;
                    (photo.file.path, Some(*id))
                }
            };
            let (state, metadata) = match catalogue.zip(id) {
                Some((catalogue, id)) => {
                    let photo = catalogue
                        .photo(id)?
                        .filter(|photo| photo.present)
                        .ok_or("Photo is missing")?;
                    if photo.file.hash != lx_library::hash_file(&path)? {
                        return Err("Photo changed on disk".into());
                    }
                    let mut state = if let Source::Develop(_, state) = &job.source {
                        Some((**state).clone())
                    } else {
                        let history = catalogue.load_edit_history(id, SemanticState::decode_edit)?;
                        history.steps.into_iter()
                            .find(|step| step.id == history.cursor && step.id > 0)
                            .map(|step| step.state)
                    };
                    if let Some(state) = state.as_mut() {
                        if crate::auto_wb::resolve_path(&path, state).unwrap_or(false) {
                            if !matches!(job.source, Source::Develop(..)) && let Some(store) = batch.store.as_ref() {
                                let _ = crate::auto_wb::persist_current(store, id, state);
                            }
                        }
                    }
                    let state = state.map(Box::new);
                    (
                        state,
                        Metadata::from_catalogue(catalogue, &photo, &batch.preferences)?,
                    )
                }
                None => (
                    match &job.source {
                        Source::Edited(_, state) | Source::Develop(_, state) => Some(state.clone()),
                        _ => None,
                    },
                    Metadata {
                        creator: batch.preferences.creator.clone(),
                        copyright: batch.preferences.copyright.clone(),
                        contact: batch.preferences.contact.clone(),
                        ..Metadata::default()
                    },
                ),
            };
            check_cancelled(&job.cancelled)?;
            status(Status::Rendering);
            let (reply, receive) = mpsc::channel();
            render
                .send(Req::ExportFile {
                    cancel: job.cancelled.clone(),
                    path: path.clone(),
                    state,
                    settings: Box::new(batch.settings.clone()),
                    reply,
                })
                .map_err(|_| "Render worker stopped")?;
            let rendered = receive.recv()?;
            if index + 1 == count {
                // The render graph is as large as everything the encoder needs.
                let _ = render.send(Req::ReleaseExport);
            }
            let (image, icc) = rendered?;
            check_cancelled(&job.cancelled)?;
            check_cancelled(stop)?;
            let size = image.samples().size();
            status(Status::Finishing(path.clone(), size.0, size.1));
            status(Status::Encoding);
            let output = publish_samples(
                image.samples(),
                &icc,
                &batch.settings,
                &metadata,
                &path,
                index + 1,
                &job.cancelled,
            )?;
            let imported = batch
                .settings
                .add_to_library
                .then(|| import_export(&output, size, batch.store.as_deref()));
            Ok((output, imported))
        })();
        status(match result {
            Ok((path, note)) => {
                completed = path.parent().map(|path| path.to_owned());
                Status::Finished(path, note)
            }
            Err(_) if job.cancelled.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) => {
                Status::Cancelled
            }
            Err(error) => Status::Failed(crate::errors::map_error(error.as_ref(), None, "export")),
        });
    }
    if batch.settings.open_folder && !stop.load(Ordering::Relaxed) {
        if let Some(path) = completed {
            #[cfg(windows)]
            let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
            #[cfg(not(windows))]
            let _ = std::process::Command::new("xdg-open").arg(path).spawn();
        }
    }
}

fn import_export(output: &Path, (width, height): (u32, u32), store: Option<&Path>) -> Result<()> {
    let mut catalogue = Catalogue::open(store.ok_or("Catalogue is unavailable")?)?;
    let file = std::fs::metadata(output)?;
    let path = std::fs::canonicalize(output)?;
    let record = lx_library::FileRecord {
        hash: lx_library::hash_file(&path)?,
        size: i64::try_from(file.len())?,
        mtime_ns: i64::try_from(
            file.modified()?
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos(),
        )?,
        path: path.clone(),
        metadata: lx_library::PhotoMetadata {
            width,
            height,
            orientation: 1,
            ..Default::default()
        },
    };
    catalogue.import_records(
        path.parent().ok_or("Export has no parent folder")?,
        &[record],
    )?;
    Ok(())
}
