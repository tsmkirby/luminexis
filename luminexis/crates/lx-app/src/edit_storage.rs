use crate::controller::same_edit;
use crate::edit::History;
use lx_library::{Catalogue, EditStep, PhotoId};
use lx_semantic::SemanticState;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

mod transfer;
pub(crate) use transfer::{BatchAction, BatchRequest, BatchResult, CursorMove, SettingsSource};

type Step = EditStep<Arc<SemanticState>>;

fn load_history(catalogue: &Catalogue, id: PhotoId) -> lx_library::Result<lx_library::SavedHistory<SemanticState>> {
    catalogue.load_edit_history_batch(
        id,
        |bytes| SemanticState::decode_edit(bytes, None),
        |root, rows| lx_par::par_map_index(rows.len(), 16, |index| {
            SemanticState::decode_edit(&rows[index].state, Some(root)).ok()
        }),
    )
}

enum Request {
    Open {
        key: u64,
        store: PathBuf,
        path: PathBuf,
        reply: mpsc::Sender<Opened>,
    },
    Append {
        key: u64,
        root: Step,
        step: Step,
    },
    Select {
        key: u64,
        cursor: i64,
    },
    Release(u64),
    Batch(Box<BatchRequest>),
    Flush(mpsc::Sender<()>),
    Quit,
}

#[derive(Default)]
pub struct Opened {
    pub history: Option<History<SemanticState>>,
    pub warning: Option<String>,
    pub writable: bool,
}

pub(crate) enum Event {
    Saved {
        store: PathBuf,
        id: PhotoId,
        edited: bool,
    },
    Failed {
        key: u64,
        error: String,
    },
    Skipped,
    Batch(Box<Result<BatchResult, String>>),
}

struct Binding {
    store: PathBuf,
    path: PathBuf,
    photo: Option<PhotoId>,
    revision: i64,
}

pub(crate) struct EditStorage {
    tx: mpsc::Sender<Request>,
    pub events: mpsc::Receiver<Event>,
    queued: usize,
    writer: Option<thread::JoinHandle<()>>,
}

impl EditStorage {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (events, receive) = mpsc::channel();
        let writer = thread::Builder::new()
            .name("lx-edit-storage".into())
            .spawn(move || run(rx, events))
            .expect("spawn edit storage");
        Self {
            tx,
            events: receive,
            queued: 0,
            writer: Some(writer),
        }
    }

    pub fn open(&self, key: u64, store: PathBuf, path: &Path) -> mpsc::Receiver<Opened> {
        let (reply, receive) = mpsc::channel();
        let _ = self.tx.send(Request::Open {
            key,
            store,
            path: path.to_owned(),
            reply,
        });
        receive
    }

    pub fn append(&mut self, key: u64, history: &History<SemanticState>) {
        self.enqueue(Request::Append {
            key,
            root: history.stored_step(0),
            step: history.stored_step(history.cursor()),
        });
    }

    pub fn select(&mut self, key: u64, cursor: i64) {
        self.enqueue(Request::Select { key, cursor });
    }

    pub fn batch(&mut self, request: BatchRequest) {
        self.enqueue(Request::Batch(Box::new(request)));
    }

    fn enqueue(&mut self, request: Request) {
        if self.tx.send(request).is_ok() {
            self.queued += 1;
        }
    }

    pub fn finished(&mut self) {
        self.queued -= 1;
    }

    pub fn is_idle(&self) -> bool {
        self.queued == 0
    }

    pub fn release(&self, key: u64) {
        let _ = self.tx.send(Request::Release(key));
    }

    /// For shutdown and the offscreen restart test. UI callbacks never wait here.
    pub fn flush(&self, timeout: Duration) -> Result<(), String> {
        self.fence()?.recv_timeout(timeout).map_err(|e| e.to_string())
    }

    /// Enqueue an acknowledgement after all edit writes already submitted.
    pub fn fence(&self) -> Result<mpsc::Receiver<()>, String> {
        let (reply, done) = mpsc::channel();
        self.tx
            .send(Request::Flush(reply))
            .map_err(|e| e.to_string())?;
        Ok(done)
    }
}

impl Drop for EditStorage {
    fn drop(&mut self) {
        let _ = self.tx.send(Request::Quit);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

fn run(rx: mpsc::Receiver<Request>, events: mpsc::Sender<Event>) {
    let mut catalogues = HashMap::new();
    let mut bindings = HashMap::new();
    let measure = std::env::var_os("LX_HISTORY_TIMING").is_some();
    while let Ok(request) = rx.recv() {
        let started = measure.then(Instant::now);
        match request {
            Request::Open {
                key,
                store,
                path,
                reply,
            } => {
                let result = open(&mut catalogues, &mut bindings, key, store, &path);
                if let Some(t) = started {
                    eprintln!("History open: {:.3} ms", t.elapsed().as_secs_f64() * 1000.);
                }
                let opened = result.unwrap_or_else(|error| Opened {
                    warning: Some(format!("Edit history unavailable: {error}")),
                    ..Opened::default()
                });
                if reply.send(opened).is_err() {
                    bindings.remove(&key);
                }
            }
            Request::Append { key, root, step } => {
                let result = save(
                    &mut catalogues,
                    &mut bindings,
                    key,
                    step.id,
                    Some((root, step)),
                );
                notify(&events, &mut bindings, key, result, started);
            }
            Request::Select { key, cursor } => {
                let result = save(&mut catalogues, &mut bindings, key, cursor, None);
                notify(&events, &mut bindings, key, result, started);
            }
            Request::Release(key) => {
                bindings.remove(&key);
            }
            Request::Batch(request) => {
                let result = transfer::run(&mut catalogues, &mut bindings, *request)
                    .map_err(|error| error.to_string());
                let _ = events.send(Event::Batch(Box::new(result)));
            }
            Request::Flush(reply) => {
                let _ = reply.send(());
            }
            Request::Quit => break,
        }
    }
}

fn open(
    catalogues: &mut HashMap<PathBuf, Catalogue>,
    bindings: &mut HashMap<u64, Binding>,
    key: u64,
    store: PathBuf,
    path: &Path,
) -> lx_library::Result<Opened> {
    let catalogue = match catalogues.entry(store.clone()) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(entry) => entry.insert(Catalogue::open(&store)?),
    };
    let (photo, path) = resolve_photo(catalogue, path)?;
    let read_only = catalogue.read_only_message();
    let saved = match photo {
        Some(id) => match load_history(catalogue, id) {
            Ok(history) => history,
            Err(error) => {
                return match read_only {
                    Some(message) => Ok(Opened {
                        warning: Some(message),
                        ..Opened::default()
                    }),
                    None => Err(error),
                };
            }
        },
        None => Default::default(),
    };
    let revision = saved.revision;
    let unreadable = revision != 0 && saved.steps.is_empty();
    let warning = read_only.clone().or_else(|| {
        if unreadable {
            Some("Saved edits could not be read. The original is shown. Editing in this session will stay unsaved.".into())
        } else if saved.recovered {
            Some("Damaged history was skipped. Reopened the last intact edit.".into())
        } else {
            None
        }
    });
    let writable = !unreadable && read_only.is_none();
    if writable {
        bindings.insert(
            key,
            Binding {
                store,
                path,
                photo,
                revision,
            },
        );
    }
    Ok(Opened {
        history: History::from_saved(saved, same_edit),
        warning,
        writable,
    })
}

fn resolve_photo(catalogue: &Catalogue, path: &Path) -> lx_library::Result<(Option<PhotoId>, PathBuf)> {
    if let Some(id) = catalogue.photo_id_at(path)? {
        return Ok((Some(id), path.to_owned()));
    }
    // On Windows canonicalize adds a verbatim prefix. Imported records can
    // already have an absolute path without that prefix or mixed separators.
    #[cfg(windows)]
    {
        let absolute = std::path::absolute(path)?;
        if let Some(id) = catalogue.photo_id_at(&absolute)? {
            return Ok((Some(id), absolute));
        }
    }
    let canonical = std::fs::canonicalize(path)?;
    Ok((catalogue.photo_id_at(&canonical)?, canonical))
}

fn encode(step: Step, bytes: &[u8]) -> EditStep<&[u8]> {
    EditStep {
        id: step.id,
        parent: step.parent,
        label: step.label,
        timestamp_us: step.timestamp_us,
        state: bytes,
    }
}

fn save(
    catalogues: &mut HashMap<PathBuf, Catalogue>,
    bindings: &mut HashMap<u64, Binding>,
    key: u64,
    cursor: i64,
    appended: Option<(Step, Step)>,
) -> lx_library::Result<Event> {
    let binding = bindings
        .get_mut(&key)
        .ok_or("Reopen the photo before saving more edits")?;
    let catalogue = catalogues
        .get_mut(&binding.store)
        .ok_or("Catalogue is unavailable")?;
    let new_source = if binding.photo.is_none() {
        Some(Catalogue::edit_source(
            binding.path.clone(),
            &crate::controller::library::exiv2(),
        )?)
    } else {
        None
    };
    let identity = binding.photo.map(|id| (id, binding.path.as_path()));
    let photo = match appended {
        Some((root, step)) => {
            let bytes = step.state.encode_edit(Some(&root.state))?;
            if binding.revision == 0 {
                let root_bytes = root.state.encode_edit(None)?;
                catalogue.save_edit(
                    identity,
                    new_source.as_ref(),
                    0,
                    cursor,
                    &[encode(root, &root_bytes), encode(step, &bytes)],
                )?
            } else {
                catalogue.save_edit(
                    identity,
                    None,
                    binding.revision,
                    cursor,
                    &[encode(step, &bytes)],
                )?
            }
        }
        None => catalogue.save_edit(identity, None, binding.revision, cursor, &[])?,
    };
    binding.photo = Some(photo);
    binding.revision += 1;
    Ok(Event::Saved {
        store: catalogue.store().to_owned(),
        id: photo,
        edited: catalogue.is_edited(photo)?,
    })
}

fn notify(
    events: &mpsc::Sender<Event>,
    bindings: &mut HashMap<u64, Binding>,
    key: u64,
    result: lx_library::Result<Event>,
    started: Option<Instant>,
) {
    if let Some(t) = started {
        eprintln!("History write: {:.3} ms", t.elapsed().as_secs_f64() * 1000.);
    }
    let event = result.unwrap_or_else(|error| {
        // Later requests depend on this transaction. Stop saving this session
        // so a newer cursor cannot mask the error or overwrite durable work.
        if bindings.remove(&key).is_some() {
            Event::Failed {
                key,
                error: error.to_string(),
            }
        } else {
            Event::Skipped
        }
    });
    let _ = events.send(event);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_library::{FileRecord, PhotoMetadata};
    use lx_semantic::{
        Band, ControlId, Grade, GradeRange, MixerChannel, MixerId, RenderingCharacter, WbPreset,
    };

    fn percentile95(mut samples: Vec<Duration>) -> Duration {
        samples.sort_unstable();
        samples[(samples.len() * 95).div_ceil(100) - 1]
    }

    #[test]
    fn edit_storage_timings_and_full_state() {
        let _quiet = crate::heavy_test();
        if crate::test_support::run_isolated() {
            return;
        }
        let scratch = crate::test_support::scratch("edit-storage-");
        let source = scratch.path().join("measure.nef");
        std::fs::write(&source, b"source identity for storage timing").unwrap();
        let store = scratch.path().join("store");
        let mut catalogue = Catalogue::open(&store).unwrap();
        let file = FileRecord {
            path: source.clone(),
            hash: lx_library::hash_file(&source).unwrap(),
            size: std::fs::metadata(&source).unwrap().len() as i64,
            mtime_ns: 0,
            metadata: PhotoMetadata::default(),
        };
        let id = catalogue.import_records(scratch.path(), &[file]).unwrap()[0];
        let mut storage = EditStorage::new();
        assert!(storage.open(1, store, &source).recv().unwrap().writable);
        let mut base = SemanticState::default();
        base.baseline
            .set("exposure", "exposure", 0.7123456789012345);
        base.auto_xy = Some((0.31, 0.33));
        let mut history = History::new(base.clone(), same_edit);
        let measurement = crate::test_support::Measurement::begin("edit-storage");
        let mut enqueue = Vec::new();
        let mut ack = Vec::new();
        let mut state = base;
        state.set_preset(WbPreset::Auto);
        state.set_character(RenderingCharacter::AgX);
        let sigmoid = &RenderingCharacter::Sigmoid.params()[0];
        state.set_rendering(sigmoid, (sigmoid.min + sigmoid.max) * 0.25);
        state.set_mixer(MixerId::new(Band::Red, MixerChannel::Hue), 33.123);
        state.set_live_wheel_grade(
            GradeRange::Midtones,
            Grade {
                hue: 189.5,
                chroma: 0.45,
                luminance: 0.2,
            },
        );
        let mut grade = state.live_grade();
        grade.crossovers = lx_grade::Crossovers::from_controls(96., -64.);
        state.set_live_grade(grade);
        for i in 1..=500 {
            state.set(ControlId::Exposure, f64::from(i) * 0.0027);
            assert!(history.push_named(state.clone(), format!("Exposure {i}")));
            let t = Instant::now();
            storage.append(1, &history);
            enqueue.push(t.elapsed());
            let event = storage.events.recv_timeout(crate::test_support::COMPLETION).unwrap();
            ack.push(t.elapsed());
            storage.finished();
            match event {
                Event::Saved { id: actual, .. } => assert_eq!(actual, id),
                Event::Failed { error, .. } => panic!("{error}"),
                Event::Skipped => panic!("Queued edit was skipped"),
                Event::Batch(_) => panic!("Unexpected batch result"),
            }
        }
        let mut load = Vec::new();
        for _ in 0..12 {
            let t = Instant::now();
            let saved = load_history(&catalogue, id).unwrap();
            let restored = History::from_saved(saved, same_edit).unwrap();
            load.push(t.elapsed());
            assert_eq!(restored.len(), 501);
            assert_eq!(restored.current(), state);
        }
        let enqueue = percentile95(enqueue);
        let ack = percentile95(ack);
        let load = percentile95(load);
        eprintln!(
            "500 steps: UI enqueue p95 {enqueue:?}, background acknowledgement p95 {ack:?}, reopen p95 {load:?}"
        );
        assert!(enqueue < Duration::from_millis(1), "enqueue p95 {enqueue:?} exceeded the <1 ms gate; verify host load");
        assert!(load < Duration::from_millis(20), "reopen p95 {load:?} exceeded the <20 ms gate; verify host load");
        drop(measurement);
    }
}
