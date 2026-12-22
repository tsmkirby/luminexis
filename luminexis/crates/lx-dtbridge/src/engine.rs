//! One thread owns the darktable singleton. `Engine` is `Send + Sync`.

use crate::ffi::{self, Bridge, CRoi, FfiError};
use lx_core::ImageF32;
use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt;
use std::fs;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};

/// Upper bound for a first full-resolution attempt (about 30 MP RGBA).
const FULL_FLOATS: usize = 120_000_000;

/// Image handle returned by [`Engine::load`]. Valid for this process only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageId(pub i32);

/// One darktable ROI (`dt_iop_roi_t`): origin, size, and the pipe scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roi {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

/// Arguments for a swapped process. Slices are packed
/// `width * height * channels` floats. The X-Trans hook has one input
/// channel and four output channels. Ordinarily `data` is the module's committed
/// `piece->data`; its length is the allocator block size, which may be
/// larger than the struct. X-Trans receives a native i32 method and 36 CFA bytes,
/// followed by method-specific settings when the shim supports them.
///
/// The callback runs inside darktable's process call. It must not call
/// back into [`Engine`]: that thread is blocked in the pipe, and the swap
/// lock is held for the duration.
pub struct ProcessArgs<'a> {
    pub input: &'a [f32],
    pub output: &'a mut [f32],
    pub roi_in: Roi,
    pub roi_out: Roi,
    pub iscale: f32,
    pub channels: i32,
    pub data: &'a [u8],
    /// The pipe's `processed_maximum` (4 floats). An op that the stock module
    /// makes scale it must do so here, as the module's own process does.
    pub pipe_state: &'a mut [f32],
}

/// What a swapped process did with one piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessOutcome {
    /// `output` holds the result.
    Done,
    /// The op declines this piece. darktable's own `process_plain` then runs
    /// instead, exactly as if the module were not swapped. This is the only
    /// fallback to the stock process.
    FallBackToStock,
    /// Feed the callback's same-size float output to the original module.
    ContinueWithOutput,
}

/// Full resolution uses darktable's high-quality export. `Fit` is the early
/// downscale preview path (both axes are maximums).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderSize {
    Full,
    Fit(u32, u32),
}

#[derive(Clone, Copy, Debug)]
pub enum ExportSize {
    Original,
    Fit(u32, u32),
    Scale(f64),
}

#[derive(Debug)]
pub enum Error {
    Message(String),
    Io(io::Error),
    Stopped,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Message(m) => f.write_str(m),
            Error::Io(e) => write!(f, "{e}"),
            Error::Stopped => f.write_str("darktable engine stopped"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Error::Io(value)
    }
}

impl From<FfiError> for Error {
    fn from(value: FfiError) -> Self {
        Error::Message(value.to_string())
    }
}

enum Req {
    Load {
        path: PathBuf,
        reply: Sender<Result<ImageId, Error>>,
    },
    ApplyXmp {
        id: ImageId,
        path: PathBuf,
        reply: Sender<Result<(), Error>>,
    },
    SetParam {
        id: ImageId,
        module: String,
        field: String,
        value: f64,
        reply: Sender<Result<(), Error>>,
    },
    GetParam {
        id: ImageId,
        module: String,
        field: String,
        reply: Sender<Result<f64, Error>>,
    },
    SetEnabled {
        id: ImageId,
        module: String,
        enabled: bool,
        reply: Sender<Result<(), Error>>,
    },
    AddModule {
        id: ImageId,
        module: String,
        reply: Sender<Result<(), Error>>,
    },
    History {
        id: ImageId,
        reply: Sender<Result<String, Error>>,
    },
    Render {
        id: ImageId,
        size: RenderSize,
        filter: Option<String>,
        reply: Sender<Result<ImageF32, Error>>,
    },
    Export {
        id: ImageId,
        size: ExportSize,
        upscale: bool,
        reply: Sender<Result<ImageF32, Error>>,
    },
    PreviewOpen {
        id: ImageId,
        w: u32,
        h: u32,
        reply: Sender<Result<(), Error>>,
    },
    PreviewRender {
        id: ImageId,
        size: RenderSize,
        reply: Sender<Result<ImageF32, Error>>,
    },
    PreviewClose {
        id: ImageId,
        reply: Sender<Result<(), Error>>,
    },
    PreviewStats {
        id: ImageId,
        reply: Sender<Result<PreviewStats, Error>>,
    },
    CanPrefetchFull {
        id: ImageId,
        reply: Sender<Result<bool, Error>>,
    },
    PreviewTrace {
        on: bool,
        reply: Sender<Result<(), Error>>,
    },
    Swap {
        op: String,
        func: Arc<dyn for<'a> Fn(ProcessArgs<'a>) -> ProcessOutcome + Send + Sync>,
        reply: Sender<Result<bool, Error>>,
    },
    Unswap {
        op: String,
        reply: Sender<Result<(), Error>>,
    },
    Shutdown,
}

/// Pipe-cache counters of the persistent preview (cumulative since open).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewStats {
    /// Cache lines reused (module outputs not recomputed).
    pub hits: u64,
    /// Cache lookups.
    pub tests: u64,
    /// `preview_render` runs.
    pub runs: u64,
    /// Revision tag of the last completed render.
    pub revision: u64,
}

struct State {
    bridge: Bridge,
    cache: PathBuf,
    imports: Vec<tempfile::TempDir>,
    /// Scratch for the cached preview pipe, which is copied into the frame it
    /// returns. [`render_image`] does not use it: a full render owns its buffer.
    buf: Vec<f32>,
    preview: Option<(i32, u32, u32)>,
    revision: u64,
    /// Stable allocations. The C user pointer is the Hook; it stays put
    /// until unswap, which the shim will not overlap with a callback.
    hooks: HashMap<String, Box<Hook>>,
}

struct Hook {
    func: RwLock<Arc<dyn for<'a> Fn(ProcessArgs<'a>) -> ProcessOutcome + Send + Sync>>,
}

struct Inner {
    tx: Sender<Req>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let _ = self.tx.send(Req::Shutdown);
        if let Ok(mut slot) = self.join.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
    }
}

/// The darktable pipeline. Clone shares the same engine thread.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

/// Validated runtime with its process-global Windows DLL search path installed.
/// The application can establish this before it starts its independent GPU and
/// darktable initialization threads.
pub struct PreparedRuntime {
    dll: PathBuf,
    datadir: String,
}

// Run the app coverage gate in a separate process with this set. Exit even
// when a caller would catch a render error or ignore a worker thread panic.
fn assert_bridge_allowed() {
    if std::env::var_os("LX_TEST_FORBID_DTBRIDGE").is_some() {
        eprintln!("Native coverage failure: attempted to use lx-dtbridge::Engine");
        std::process::exit(86);
    }
}

impl Engine {
    /// `runtime_dir` is the staged tree (`bin/`, `lib/darktable`, `share/darktable`).
    /// Imports are copied under `cache_dir` before darktable sees them.
    /// While an engine is starting, running or shutting down, another start
    /// returns an error. Clone the existing engine to share it.
    pub fn start(
        runtime_dir: impl AsRef<Path>,
        config_dir: impl AsRef<Path>,
        cache_dir: impl AsRef<Path>,
    ) -> Result<Self, Error> {
        let prepared = Self::prepare_runtime(runtime_dir)?;
        Self::start_prepared(&prepared, config_dir, cache_dir)
    }

    /// Configure the process loader before concurrent subsystem initialization.
    /// No darktable DLL is loaded and no engine thread is started here.
    pub fn prepare_runtime(runtime_dir: impl AsRef<Path>) -> Result<PreparedRuntime, Error> {
        assert_bridge_allowed();
        let runtime = abs_path(runtime_dir.as_ref());
        let bin = runtime.join("bin");
        let dll = bin.join("dtbridge.dll");
        let lib = bin.join("libdarktable.dll");
        let datadir = runtime.join("share").join("darktable");
        let modules = runtime.join("lib").join("darktable");
        for (label, path) in [
            ("dtbridge.dll", dll.as_path()),
            ("libdarktable.dll", lib.as_path()),
        ] {
            if !path.is_file() {
                return Err(Error::Message(format!(
                    "{label} is missing at {} — run stage_runtime.ps1",
                    path.display()
                )));
            }
        }
        if !datadir.is_dir() {
            return Err(Error::Message(format!(
                "darktable datadir is missing at {}",
                datadir.display()
            )));
        }
        if !modules.is_dir() {
            return Err(Error::Message(format!(
                "darktable moduledir is missing at {}",
                modules.display()
            )));
        }
        let datadir = path_str(&datadir)?;
        ffi::prepare_dll_search(&bin)?;
        Ok(PreparedRuntime { dll, datadir })
    }

    /// Start the engine without changing process-wide DLL search directories or PATH.
    pub fn start_prepared(
        prepared: &PreparedRuntime,
        config_dir: impl AsRef<Path>,
        cache_dir: impl AsRef<Path>,
    ) -> Result<Self, Error> {
        assert_bridge_allowed();
        let config = abs_path(config_dir.as_ref());
        let cache = abs_path(cache_dir.as_ref());
        fs::create_dir_all(&config)?;
        fs::create_dir_all(cache.join("lx-imports"))?;
        let dll = prepared.dll.clone();
        let datadir_s = prepared.datadir.clone();
        let config_s = path_str(&config)?;
        let cache_s = path_str(&cache)?;
        let (ready_tx, ready_rx) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("lx-dtbridge".into())
            .spawn(move || engine_main(dll, datadir_s, config_s, cache_s, cache, rx, ready_tx))
            .map_err(|e| Error::Message(format!("failed to spawn the engine thread: {e}")))?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                inner: Arc::new(Inner {
                    tx,
                    join: Mutex::new(Some(join)),
                }),
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = join.join();
                Err(Error::Stopped)
            }
        }
    }

    pub fn load(&self, path: impl AsRef<Path>) -> Result<ImageId, Error> {
        let path = path.as_ref().to_path_buf();
        self.call(|reply| Req::Load { path, reply })
    }

    pub fn apply_xmp(&self, id: ImageId, path: impl AsRef<Path>) -> Result<(), Error> {
        let path = path.as_ref().to_path_buf();
        self.call(|reply| Req::ApplyXmp { id, path, reply })
    }

    pub fn set_param(&self, id: ImageId, module: &str, field: &str, value: f64) -> Result<(), Error> {
        let module = module.to_string();
        let field = field.to_string();
        self.call(|reply| Req::SetParam {
            id,
            module,
            field,
            value,
            reply,
        })
    }

    pub fn get_param(&self, id: ImageId, module: &str, field: &str) -> Result<f64, Error> {
        let module = module.to_string();
        let field = field.to_string();
        self.call(|reply| Req::GetParam {
            id,
            module,
            field,
            reply,
        })
    }

    pub fn set_enabled(&self, id: ImageId, module: &str, enabled: bool) -> Result<(), Error> {
        let module = module.to_string();
        self.call(|reply| Req::SetEnabled {
            id,
            module,
            enabled,
            reply,
        })
    }

    /// Append `module` to the image history with its default params, enabled,
    /// at darktable's iop_order position. No-op if it is already in the history.
    pub fn add_module(&self, id: ImageId, module: &str) -> Result<(), Error> {
        let module = module.to_string();
        self.call(|reply| Req::AddModule { id, module, reply })
    }

    /// Keep a persistent pipe with a module cache for `id`, rendering at most
    /// `max_w` x `max_h`. Only one image holds a preview at a time.
    pub fn preview_open(&self, id: ImageId, max_w: u32, max_h: u32) -> Result<(), Error> {
        self.call(|reply| Req::PreviewOpen { id, w: max_w, h: max_h, reply })
    }

    /// Linear Rec.2020 RGBA like [`Engine::render`] at the same `Fit` size,
    /// through the persistent pipe: edits since the last call re-run only the
    /// changed module and what follows it. Opens (or reopens, if the size
    /// differs) the preview on demand. `Full` is not supported.
    pub fn preview_render(&self, id: ImageId, size: RenderSize) -> Result<ImageF32, Error> {
        self.call(|reply| Req::PreviewRender { id, size, reply })
    }

    pub fn preview_close(&self, id: ImageId) -> Result<(), Error> {
        self.call(|reply| Req::PreviewClose { id, reply })
    }

    pub fn preview_stats(&self, id: ImageId) -> Result<PreviewStats, Error> {
        self.call(|reply| Req::PreviewStats { id, reply })
    }

    /// Keep large exports out of the foreground engine queue until requested.
    /// Older runtimes retain their existing prefetch behavior.
    pub fn can_prefetch_full(&self, id: ImageId) -> Result<bool, Error> {
        self.call(|reply| Req::CanPrefetchFull { id, reply })
    }

    /// Print darktable's per-module pipe trace (stderr). Debug aid.
    pub fn preview_trace(&self, on: bool) -> Result<(), Error> {
        self.call(|reply| Req::PreviewTrace { on, reply })
    }

    /// Replace `op`'s CPU `process_plain` with `process`.
    ///
    /// The callback runs on the thread darktable uses for that piece, with
    /// the swap table's reader lock held. It must not call back into this
    /// engine. A second call for the same op replaces the callback. The
    /// module is kept off OpenCL, and the preview cache is flushed. Returning
    /// [`ProcessOutcome::FallBackToStock`] makes darktable run the module's
    /// own CPU process for that piece.
    pub fn swap_process(
        &self,
        op: &str,
        process: Box<dyn for<'a> Fn(ProcessArgs<'a>) -> ProcessOutcome + Send + Sync>,
    ) -> Result<(), Error> {
        let op = op.to_string();
        let func = Arc::from(process);
        if self.call(|reply| Req::Swap { op, func, reply })? {
            Ok(())
        } else {
            Err(Error::Message("this bridge does not support the X-Trans swap".into()))
        }
    }

    /// Install the optional one-channel X-Trans to RGBA hook. Older staged
    /// runtimes return false and continue with their stock demosaic.
    pub fn swap_xtrans(
        &self,
        process: Box<dyn for<'a> Fn(ProcessArgs<'a>) -> ProcessOutcome + Send + Sync>,
    ) -> Result<bool, Error> {
        let func = Arc::from(process);
        self.call(|reply| Req::Swap { op: "demosaic".into(), func, reply })
    }

    /// Restore `op`'s CPU process. Does nothing if `op` is not swapped.
    /// After it returns, the callback will not run again.
    pub fn unswap_process(&self, op: &str) -> Result<(), Error> {
        let op = op.to_string();
        self.call(|reply| Req::Unswap { op, reply })
    }

    pub fn history(&self, id: ImageId) -> Result<String, Error> {
        self.call(|reply| Req::History { id, reply })
    }

    /// Linear Rec.2020 RGBA, alpha 0. `Full` is the high-quality export.
    pub fn render(&self, id: ImageId, size: RenderSize) -> Result<ImageF32, Error> {
        self.call(|reply| Req::Render {
            id,
            size,
            filter: None,
            reply,
        })
    }

    /// Render with CPU demosaic and finalscale at its late export position.
    pub fn render_export(
        &self,
        id: ImageId,
        size: ExportSize,
        upscale: bool,
    ) -> Result<ImageF32, Error> {
        self.call(|reply| Req::Export {
            id,
            size,
            upscale,
            reply,
        })
    }

    /// Enqueue an export in the same FIFO as parameter changes. The
    /// caller can continue independent GPU work while the singleton renders.
    pub fn enqueue_full(&self, id: ImageId) -> Result<Receiver<Result<ImageF32, Error>>, Error> {
        assert_bridge_allowed();
        let (reply, result) = mpsc::channel();
        self.inner.tx.send(Req::Render {
            id, size: RenderSize::Full, filter: None, reply,
        }).map_err(|_| Error::Stopped)?;
        Ok(result)
    }

    /// Pipe tap. `until` is darktable's export filter, for example `pre:exposure`
    /// (modules after that op are disabled; the op itself still runs if enabled).
    pub fn render_until(&self, id: ImageId, until: &str, size: RenderSize) -> Result<ImageF32, Error> {
        let filter = until.to_string();
        self.call(|reply| Req::Render {
            id,
            size,
            filter: Some(filter),
            reply,
        })
    }

    fn call<T>(&self, make: impl FnOnce(Sender<Result<T, Error>>) -> Req) -> Result<T, Error> {
        assert_bridge_allowed();
        let (tx, rx) = mpsc::channel();
        self.inner.tx.send(make(tx)).map_err(|_| Error::Stopped)?;
        rx.recv().map_err(|_| Error::Stopped)?
    }
}

fn engine_main(
    dll: PathBuf,
    datadir: String,
    config: String,
    cache_s: String,
    cache: PathBuf,
    rx: Receiver<Req>,
    ready: Sender<Result<(), Error>>,
) {
    // The shim mutates static argv and darktable globals before setting
    // g_inited. Claim ownership before opening the bridge DLL and keep it through Bridge
    // drop (dt_cleanup + FreeLibrary), including early returns and unwinding.
    // Waiting here would deadlock callers that already hold an Engine.
    static OWNER: Mutex<()> = Mutex::new(());
    let _owner = match OWNER.try_lock() {
        Ok(owner) => owner,
        Err(std::sync::TryLockError::WouldBlock) => {
            let _ = ready.send(Err(Error::Message("darktable engine already active".into())));
            return;
        }
        Err(std::sync::TryLockError::Poisoned(_)) => {
            let _ = ready.send(Err(Error::Message("darktable engine previously panicked".into())));
            return;
        }
    };
    let mut bridge = match Bridge::open(&dll) {
        Ok(b) => b,
        Err(e) => {
            let _ = ready.send(Err(e.into()));
            return;
        }
    };
    if let Err(e) = bridge.init(&datadir, &config, &cache_s) {
        let _ = ready.send(Err(e.into()));
        return;
    }
    if ready.send(Ok(())).is_err() {
        return;
    }
    let mut state = State {
        bridge,
        cache,
        imports: Vec::new(),
        buf: Vec::new(),
        preview: None,
        revision: 0,
        hooks: HashMap::new(),
    };
    while let Ok(req) = rx.recv() {
        if matches!(req, Req::Shutdown) {
            break;
        }
        dispatch(&mut state, req);
    }
    release_swaps(&mut state);
}

fn dispatch(state: &mut State, req: Req) {
    match req {
        Req::Load { path, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| import_and_load(state, &path)));
            let _ = reply.send(flatten(result));
        }
        Req::ApplyXmp { id, path, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                let text = path_str(&path)?;
                state.bridge.apply_xmp(id.0, &text)?;
                Ok(())
            }));
            let _ = reply.send(flatten(result));
        }
        Req::SetParam {
            id,
            module,
            field,
            value,
            reply,
        } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                state.bridge.set_param(id.0, &module, &field, value)?;
                Ok(())
            }));
            let _ = reply.send(flatten(result));
        }
        Req::GetParam {
            id,
            module,
            field,
            reply,
        } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| state.bridge.get_param(id.0, &module, &field).map_err(Error::from)));
            let _ = reply.send(flatten(result));
        }
        Req::SetEnabled {
            id,
            module,
            enabled,
            reply,
        } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                state.bridge.set_enabled(id.0, &module, enabled)?;
                Ok(())
            }));
            let _ = reply.send(flatten(result));
        }
        Req::AddModule { id, module, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                state.bridge.add_module(id.0, &module)?;
                Ok(())
            }));
            let _ = reply.send(flatten(result));
        }
        Req::History { id, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| state.bridge.history(id.0).map_err(Error::from)));
            let _ = reply.send(flatten(result));
        }
        Req::Render {
            id,
            size,
            filter,
            reply,
        } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                render_image(state, id.0, size, filter.as_deref())
            }));
            let _ = reply.send(flatten(result));
        }
        Req::Export { id, size, upscale, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                let (bounds, scale, capacity) = match size {
                    ExportSize::Original => ((0, 0), 0.0, full_capacity(state, id.0)),
                    ExportSize::Fit(w, h) if w > 0 && h > 0 => (
                        (dim_i32(w)?, dim_i32(h)?),
                        0.0,
                        buf_floats(RenderSize::Fit(w, h))?.min(FULL_FLOATS),
                    ),
                    ExportSize::Scale(scale) if scale.is_finite() && scale > 0.0 => {
                        ((0, 0), scale, full_capacity(state, id.0))
                    }
                    _ => return Err(Error::Message("Invalid export size".into())),
                };
                collect_render(capacity, |buf| {
                    state.bridge.render_export(id.0, bounds, upscale, scale, buf)
                })
            }));
            let _ = reply.send(flatten(result));
        }
        Req::PreviewOpen { id, w, h, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| preview_open(state, id.0, w, h)));
            let _ = reply.send(flatten(result));
        }
        Req::PreviewRender { id, size, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| preview_render(state, id.0, size)));
            let _ = reply.send(flatten(result));
        }
        Req::PreviewClose { id, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                state.bridge.preview_close(id.0)?;
                if state.preview.map(|p| p.0) == Some(id.0) {
                    state.preview = None;
                }
                Ok(())
            }));
            let _ = reply.send(flatten(result));
        }
        Req::PreviewStats { id, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                let (hits, tests, runs, revision) = state.bridge.preview_stats(id.0)?;
                Ok(PreviewStats {
                    hits: hits.max(0) as u64,
                    tests: tests.max(0) as u64,
                    runs: runs.max(0) as u64,
                    revision: revision.max(0) as u64,
                })
            }));
            let _ = reply.send(flatten(result));
        }
        Req::CanPrefetchFull { id, reply } => {
            let within_budget = state.bridge.preview_source_floats(id.0)
                .is_none_or(|floats| floats <= FULL_FLOATS);
            let _ = reply.send(Ok(within_budget));
        }
        Req::PreviewTrace { on, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                state.bridge.trace_pipe(on);
                Ok(())
            }));
            let _ = reply.send(flatten(result));
        }
        Req::Swap { op, func, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| install_swap(state, &op, func)));
            let _ = reply.send(flatten(result));
        }
        Req::Unswap { op, reply } => {
            let result = panic::catch_unwind(AssertUnwindSafe(|| remove_swap(state, &op)));
            let _ = reply.send(flatten(result));
        }
        Req::Shutdown => {}
    }
}

fn install_swap(
    state: &mut State,
    op: &str,
    func: Arc<dyn for<'a> Fn(ProcessArgs<'a>) -> ProcessOutcome + Send + Sync>,
) -> Result<bool, Error> {
    if let Some(hook) = state.hooks.get(op) {
        *hook.func.write().unwrap_or_else(|err| err.into_inner()) = func;
        let hook_ref: &Hook = hook;
        let user = (hook_ref as *const Hook) as *mut c_void;
        return Ok(state.bridge.swap_process(op, process_trampoline, user)?);
    }
    let hook = Box::new(Hook {
        func: RwLock::new(func),
    });
    let user = (&*hook as *const Hook) as *mut c_void;
    if !state.bridge.swap_process(op, process_trampoline, user)? {
        return Ok(false);
    }
    state.hooks.insert(op.to_string(), hook);
    Ok(true)
}

fn remove_swap(state: &mut State, op: &str) -> Result<(), Error> {
    if !state.hooks.contains_key(op) {
        return Ok(());
    }
    state.bridge.unswap_process(op)?;
    state.hooks.remove(op);
    Ok(())
}

fn release_swaps(state: &mut State) {
    let ops: Vec<String> = state.hooks.keys().cloned().collect();
    for op in ops {
        if let Err(err) = state.bridge.unswap_process(&op) {
            eprintln!("[lx-dtbridge] unswap {op} during shutdown: {err}");
        }
        state.hooks.remove(&op);
    }
}

fn roi_from(roi: &CRoi) -> Roi {
    Roi {
        x: roi.x,
        y: roi.y,
        width: roi.width,
        height: roi.height,
        scale: roi.scale,
    }
}

fn plane_len(width: i32, height: i32, channels: i32) -> Option<usize> {
    if width < 0 || height < 0 || channels < 0 {
        return None;
    }
    (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(channels as usize)
}

/// Safety: `user` is a `Hook` kept alive by the shim's reader lock, which is
/// held for this whole call. `in_ptr` / `out_ptr` cover `roi * channels` floats
/// when the counts are non-zero. `data` covers `data_size` bytes.
///
/// Returns 0 when the callback wrote the output, or 1 to let darktable run the
/// module's own CPU process for this piece.
unsafe extern "C" fn process_trampoline(
    in_ptr: *const f32,
    out_ptr: *mut f32,
    roi_in: *const CRoi,
    roi_out: *const CRoi,
    iscale: f32,
    channels: i32,
    data: *const c_void,
    data_size: usize,
    pipe_state: *mut f32,
    user: *mut c_void,
) -> i32 {
    if user.is_null() || roi_in.is_null() || roi_out.is_null() {
        return 1;
    }
    let hook = unsafe { &*(user as *const Hook) };
    let ri = unsafe { &*roi_in };
    let ro = unsafe { &*roi_out };
    let (in_channels, out_channels) = if channels == -1 { (1, 4) } else { (channels, channels) };
    let Some(in_n) = plane_len(ri.width, ri.height, in_channels) else {
        return 1;
    };
    let Some(out_n) = plane_len(ro.width, ro.height, out_channels) else {
        return 1;
    };
    if (in_n > 0 && in_ptr.is_null()) || (out_n > 0 && out_ptr.is_null()) {
        return 1;
    }
    let input = if in_n == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(in_ptr, in_n) }
    };
    let output = if out_n == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(out_ptr, out_n) }
    };
    let bytes = if data.is_null() || data_size == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(data as *const u8, data_size) }
    };
    // `pipe_state` is the pipe's processed_maximum: 4 floats, never null.
    let pipe = if pipe_state.is_null() {
        &mut [][..]
    } else {
        unsafe { std::slice::from_raw_parts_mut(pipe_state, 4) }
    };
    let func = {
        let guard = hook.func.read().unwrap_or_else(|err| err.into_inner());
        Arc::clone(&guard)
    };
    let run = || {
        func(ProcessArgs {
            input,
            output,
            roi_in: roi_from(ri),
            roi_out: roi_from(ro),
            iscale,
            channels: in_channels,
            data: bytes,
            pipe_state: pipe,
        })
    };
    match panic::catch_unwind(AssertUnwindSafe(run)) {
        Ok(ProcessOutcome::Done) => 0,
        Ok(ProcessOutcome::FallBackToStock) => 1,
        Ok(ProcessOutcome::ContinueWithOutput) => 2,
        Err(_) => {
            // A panicking op must not leave a half-written buffer behind; the
            // stock process is the only safe result.
            eprintln!("[lx-dtbridge] swapped process panicked; falling back to the stock process");
            1
        }
    }
}

fn preview_open(state: &mut State, id: i32, w: u32, h: u32) -> Result<(), Error> {
    state.bridge.preview_open(id, dim_i32(w)?, dim_i32(h)?)?;
    state.preview = Some((id, w, h));
    Ok(())
}

fn preview_render(state: &mut State, id: i32, size: RenderSize) -> Result<ImageF32, Error> {
    let (w, h) = match size {
        RenderSize::Fit(w, h) if w > 0 && h > 0 => (w, h),
        _ => return Err(Error::Message("preview_render needs a Fit size with both axes > 0".into())),
    };
    let start = std::time::Instant::now();
    if state.preview != Some((id, w, h)) {
        preview_open(state, id, w, h)?;
    }
    let opened = std::time::Instant::now();
    ensure_buf(&mut state.buf, size)?;
    state.revision += 1;
    let rev = state.revision as i64;
    let (ow, oh) = match state.bridge.preview_render(id, &mut state.buf, rev) {
        Ok(wh) => wh,
        Err(FfiError::TooSmall { floats, .. }) => {
            if floats <= state.buf.len() {
                return Err(Error::Message("preview buffer was large enough but the shim rejected it".into()));
            }
            state.buf.resize(floats, 0.0);
            state.bridge.preview_render(id, &mut state.buf, rev)?
        }
        Err(other) => return Err(other.into()),
    };
    if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
        eprintln!("P522 bridge preview_open={:?} render={:?}", opened.duration_since(start), opened.elapsed());
    }
    if ow <= 0 || oh <= 0 {
        return Err(Error::Message(format!("preview returned non-positive size {ow}x{oh}")));
    }
    let n = (ow as usize) * (oh as usize) * 4;
    if n > state.buf.len() {
        return Err(Error::Message("preview size exceeds the buffer".into()));
    }
    ImageF32::new(ow as u32, oh as u32, 4, state.buf[..n].to_vec()).map_err(|e| Error::Message(e.to_string()))
}

fn flatten<T>(result: thread::Result<Result<T, Error>>) -> Result<T, Error> {
    match result {
        Ok(value) => value,
        Err(_) => Err(Error::Message(
            "engine thread panicked; the darktable call was aborted".into(),
        )),
    }
}

fn import_and_load(state: &mut State, src: &Path) -> Result<ImageId, Error> {
    let start = std::time::Instant::now();
    let (dir, dst) = copy_into_cache(&state.cache.join("lx-imports"), src)?;
    let copied = std::time::Instant::now();
    let text = path_str(&dst)?;
    let id = state.bridge.load_image(&text)?;
    state.imports.push(dir);
    if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
        eprintln!("P522 bridge copy={:?} import={:?}", copied.duration_since(start), copied.elapsed());
    }
    Ok(ImageId(id))
}

/// Copy `src` under the cache. Darktable only ever opens this copy.
fn copy_into_cache(root: &Path, src: &Path) -> Result<(tempfile::TempDir, PathBuf), Error> {
    let name = src.file_name().ok_or_else(|| {
        Error::Message(format!("path has no file name: {}", src.display()))
    })?;
    // Keep imports private to this load, including across engine restarts.
    // Copy bytes so the source's read-only attribute stays off the cache file.
    let dir = tempfile::tempdir_in(root)?;
    let dst = dir.path().join(name);
    let mut source = fs::File::open(src).map_err(|error| {
        Error::Message(format!("open original for reading {}: {error}", src.display()))
    })?;
    let mut staged = fs::File::create_new(&dst).map_err(|error| {
        Error::Message(format!("create staged import {}: {error}", dst.display()))
    })?;
    let n = io::copy(&mut source, &mut staged).map_err(|error| {
        Error::Message(format!("copy {} to {}: {error}", src.display(), dst.display()))
    })?;
    if n == 0 {
        return Err(Error::Message(format!(
            "refusing to import an empty file: {}",
            src.display()
        )));
    }
    let src_len = source.metadata()?.len();
    if n != src_len {
        return Err(Error::Message(format!(
            "copy of {} was {n} bytes, source is {src_len}",
            src.display()
        )));
    }
    Ok((dir, dst))
}

fn render_image(
    state: &mut State,
    id: i32,
    size: RenderSize,
    filter: Option<&str>,
) -> Result<ImageF32, Error> {
    let (max_w, max_h) = match size {
        RenderSize::Full => (0, 0),
        RenderSize::Fit(w, h) => (dim_i32(w)?, dim_i32(h)?),
    };
    // The shim copies the finished pipe into this buffer once, and the frame
    // then takes that allocation. A decoded preview gives a size hint for
    // large full exports. Rotation and other geometry can still need a retry.
    let capacity = match size {
        RenderSize::Full => full_capacity(state, id),
        _ => buf_floats(size)?,
    };
    collect_render(capacity, |buf| state.bridge.render_filter(id, max_w, max_h, filter, buf))
}

fn full_capacity(state: &State, id: i32) -> usize {
    FULL_FLOATS.max(state.bridge.preview_source_floats(id).unwrap_or(0))
}

fn collect_render(
    capacity: usize,
    render: impl Fn(&mut [f32]) -> Result<(i32, i32), FfiError>,
) -> Result<ImageF32, Error> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(capacity)
        .map_err(|err| Error::Message(format!("Cannot allocate render buffer: {err}")))?;
    buf.resize(capacity, 0.0);
    let rendered = match render(&mut buf) {
        Ok(wh) => wh,
        Err(FfiError::TooSmall { floats, .. }) => {
            if floats <= buf.len() {
                return Err(Error::Message(
                    "render buffer was large enough but the shim still rejected it".into(),
                ));
            }
            buf.try_reserve_exact(floats - buf.len())
                .map_err(|err| Error::Message(format!("Cannot grow render buffer: {err}")))?;
            buf.resize(floats, 0.0);
            render(&mut buf)?
        }
        Err(other) => return Err(other.into()),
    };
    let (w, h) = rendered;
    if w <= 0 || h <= 0 {
        return Err(Error::Message(format!("render returned non-positive size {w}x{h}")));
    }
    let n = (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| Error::Message("render size overflow".into()))?;
    if n > buf.len() {
        return Err(Error::Message("render size exceeds the buffer".into()));
    }
    buf.truncate(n);
    // Hand back the surplus over the upper bound. The allocator shrinks a block
    // this large in place (measured 0.3 ms for 380 MB, against 20-60 ms for a
    // copy), so this is not a second copy; keeping it means a live frame does
    // not pin 100 MB it will never use.
    buf.shrink_to_fit();
    ImageF32::new(w as u32, h as u32, 4, buf).map_err(|e| Error::Message(e.to_string()))
}

/// Floats to allocate for one render. `Fit` cannot exceed the requested box;
/// `Full` has no size until the shim reports one, so it takes the bound.
fn buf_floats(size: RenderSize) -> Result<usize, Error> {
    match size {
        RenderSize::Full => Ok(FULL_FLOATS),
        RenderSize::Fit(w, h) => {
            if w == 0 || h == 0 {
                // `Fit(0, 0)` means full resolution to the shim; start small and
                // let the too-small reply size the real allocation.
                let edge = (w.max(h).max(1) as usize).saturating_mul(2);
                Ok(edge.saturating_mul(edge).saturating_mul(4).max(4))
            } else {
                (w as usize)
                    .checked_mul(h as usize)
                    .and_then(|n| n.checked_mul(4))
                    .ok_or_else(|| Error::Message("render size overflow".into()))
            }
        }
    }
}

fn ensure_buf(buf: &mut Vec<f32>, size: RenderSize) -> Result<(), Error> {
    let need = buf_floats(size)?;
    if buf.len() < need {
        buf.resize(need, 0.0);
    }
    Ok(())
}

fn dim_i32(v: u32) -> Result<i32, Error> {
    i32::try_from(v).map_err(|_| Error::Message(format!("render dimension {v} does not fit in i32")))
}

fn abs_path(path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn path_str(path: &Path) -> Result<String, Error> {
    path.to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| Error::Message(format!("path is not utf-8: {}", path.display())))
}
