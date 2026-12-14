//! The engine worker. The darktable engine is created and driven here, never on
//! the UI thread. Queued renders are coalesced to the newest (cancellation);
//! an in-flight render cannot be aborted, so its result is dropped by the UI's
//! `RevisionGate` if a newer frame has already been shown.

use crate::display::{encode_rgba8, EncodeLut};
use crate::photo::{luma, tone_control};
use crate::revision::{coalesce, RenderReq};
use lx_core::ImageF32;
use lx_dtbridge::{Engine, ImageId, RenderSize};
use lx_semantic::{ControlId, SemanticState};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Instant;

pub const FIT: u32 = 1600;

/// Long edge of the full frame. `LX_FIT_PX` overrides it (small renders in tests).
pub fn fit_px() -> u32 {
    std::env::var("LX_FIT_PX").ok().and_then(|v| v.parse().ok()).unwrap_or(FIT)
}
// Owner rule: no reduced-resolution previews. Every frame, including those shown
// during a drag, is rendered at the full fit size.

pub struct Paths {
    pub runtime: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
}

pub enum Req {
    Load { raw: PathBuf },
    /// A render of an absolute semantic state (never a delta).
    Render(RenderReq, Box<SemanticState>),
    Variants { rev: u64, states: Box<[SemanticState; 5]> },
    ToneMask { rev: u64, frame: Arc<ImageF32>, control: ControlId },
    Quit,
}

pub struct Frame {
    pub rev: u64,
    pub full: bool,
    pub px: (u32, u32),
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub render_ms: f64,
    /// FNV-1a over the float pixels: equal hashes mean bit-identical renders.
    pub hash: u64,
    pub float: Arc<ImageF32>,
}

pub enum Msg {
    /// `baseline`: a default `SemanticState` with the loaded native values captured.
    Loaded { baseline: Box<SemanticState>, frame: Frame, init_ms: f64, load_ms: f64 },
    Frame(Frame),
    Variant { rev: u64, tile: usize, result: Result<VariantFrame, String> },
    ToneMask { rev: u64, pixels: SharedPixelBuffer<Rgba8Pixel> },
    Cancelled(Vec<u64>),
    RenderFailed { rev: u64, error: String },
    Failed(String),
}

pub struct VariantFrame {
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub hash: u64,
}

pub struct Worker {
    pub tx: Sender<Req>,
    pub rx: Receiver<Msg>,
    pub strip_rev: Arc<AtomicU64>,
    join: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn spawn(paths: Paths) -> Self {
        let (tx, wrx) = channel();
        let (wtx, rx) = channel();
        let strip_rev = Arc::new(AtomicU64::new(0));
        let worker_rev = strip_rev.clone();
        let join = thread::Builder::new()
            .name("lx-app-worker".into())
            .spawn(move || run(paths, wrx, wtx, worker_rev))
            .expect("spawn worker");
        Self { tx, rx, strip_rev, join: Some(join) }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.strip_rev.fetch_add(1, Ordering::Relaxed);
        let _ = self.tx.send(Req::Quit);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// All frames use the cached preview pipe at the full fit size.
fn render_pipe(engine: &Engine, id: ImageId) -> Result<ImageF32, String> {
    let edge = fit_px();
    engine.preview_render(id, RenderSize::Fit(edge, edge)).map_err(|e| e.to_string())
}

fn fnv(data: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for v in data {
        h = (h ^ v.to_bits() as u64).wrapping_mul(0x100000001b3);
    }
    h
}

/// Brings the engine's history in line with a semantic state (CONTROLS.md caller protocol):
/// enable (adding if needed) the modules the state needs, disable added modules that are
/// neutral again, then write `compose_restoring`.
#[derive(Default)]
struct Applier {
    applied: Vec<(&'static str, &'static str)>,
    added: Vec<&'static str>,
}

const ADDED_MODULES: [&str; 2] = ["toneequal", "colorbalancergb"];

impl Applier {
    fn apply(&mut self, eng: &Engine, id: ImageId, st: &SemanticState) -> Result<(), String> {
        let req = st.required_modules();
        for m in ADDED_MODULES {
            if req.contains(&m) {
                eng.add_module(id, m).map_err(|e| format!("add {m}: {e}"))?;
                eng.set_enabled(id, m, true).map_err(|e| format!("enable {m}: {e}"))?;
                if !self.added.contains(&m) {
                    self.added.push(m);
                }
            } else if self.added.contains(&m) {
                eng.set_enabled(id, m, false).map_err(|e| format!("disable {m}: {e}"))?;
            }
        }
        for w in st.compose_restoring(&mut self.applied) {
            eng.set_param(id, w.module, w.field, w.value).map_err(|e| format!("{}.{}: {e}", w.module, w.field))?;
        }
        Ok(())
    }
}

fn render_frame(engine: &Engine, id: ImageId, rev: u64, full: bool, lut: &EncodeLut) -> Result<Frame, String> {
    let t = Instant::now();
    let img = render_pipe(engine, id)?;
    let VariantFrame { pixels, hash } = encode_frame(&img, lut);
    Ok(Frame { rev, full, px: (img.w, img.h), pixels, render_ms: t.elapsed().as_secs_f64() * 1e3, hash, float: Arc::new(img) })
}

fn encode_frame(img: &ImageF32, lut: &EncodeLut) -> VariantFrame {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(img.w, img.h);
    encode_rgba8(img, lut, pixels.make_mut_bytes());
    VariantFrame { pixels, hash: fnv(&img.data) }
}

// Classify the press frame once. The mask stays fixed while live renders change.
fn tone_mask(frame: &ImageF32, control: ControlId) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut pixels = SharedPixelBuffer::new(frame.w, frame.h);
    for (src, dst) in frame.data.chunks_exact(frame.channels as usize).zip(pixels.make_mut_slice()) {
        if tone_control(luma(src)) == control {
            *dst = Rgba8Pixel { r: 71, g: 156, b: 245, a: 117 };
        }
    }
    pixels
}

fn run(paths: Paths, rx: Receiver<Req>, tx: Sender<Msg>, strip_rev: Arc<AtomicU64>) {
    let lut = EncodeLut::new();
    let mut engine: Option<Engine> = None;
    let mut image: Option<ImageId> = None;
    let mut applier = Applier::default();
    let mut pending: Vec<Req> = Vec::new();
    loop {
        if pending.is_empty() {
            match rx.recv() {
                Ok(r) => pending.push(r),
                Err(_) => return,
            }
        }
        while let Ok(r) = rx.try_recv() {
            pending.push(r);
        }
        let batch = std::mem::take(&mut pending);
        let renders: Vec<RenderReq> = batch
            .iter()
            .filter_map(|r| if let Req::Render(q, _) = r { Some(*q) } else { None })
            .collect();
        let (newest, cancelled) = coalesce(&renders);
        if !cancelled.is_empty() {
            let _ = tx.send(Msg::Cancelled(cancelled));
        }
        for r in batch {
            match r {
                Req::Quit => return,
                Req::ToneMask { rev, frame, control } => {
                    let _ = tx.send(Msg::ToneMask { rev, pixels: tone_mask(&frame, control) });
                }
                Req::Variants { rev, states } => {
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else { continue };
                    for (tile, state) in states.iter().enumerate() {
                        if strip_rev.load(Ordering::Relaxed) != rev {
                            break;
                        }
                        let result = applier.apply(eng, id, state)
                            .and_then(|_| render_pipe(eng, id))
                            .map(|img| encode_frame(&img, &lut));
                        if strip_rev.load(Ordering::Relaxed) != rev {
                            break;
                        }
                        let _ = tx.send(Msg::Variant { rev, tile, result });
                    }
                }
                Req::Load { raw } => {
                    let t0 = Instant::now();
                    let started = Engine::start(&paths.runtime, &paths.config, &paths.cache);
                    let init_ms = t0.elapsed().as_secs_f64() * 1e3;
                    let res = started.map_err(|e| e.to_string()).and_then(|eng| {
                        let t1 = Instant::now();
                        let id = eng.load(&raw).map_err(|e| e.to_string())?;
                        let mut baseline = SemanticState::default();
                        baseline.capture_baseline(|m, f| eng.get_param(id, m, f).ok());
                        let frame = render_frame(&eng, id, 0, true, &lut)?;
                        engine = Some(eng);
                        image = Some(id);
                        applier = Applier::default();
                        Ok(Msg::Loaded {
                            baseline: Box::new(baseline),
                            frame,
                            init_ms,
                            load_ms: t1.elapsed().as_secs_f64() * 1e3,
                        })
                    });
                    let _ = tx.send(res.unwrap_or_else(Msg::Failed));
                }
                Req::Render(q, state) => {
                    if Some(q) != newest {
                        continue; // cancelled above
                    }
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else { continue };
                    let res = applier
                        .apply(eng, id, &state)
                        .and_then(|_| render_frame(eng, id, q.rev, q.full, &lut));
                    let _ = tx.send(match res {
                        Ok(f) => Msg::Frame(f),
                        Err(error) => Msg::RenderFailed { rev: q.rev, error },
                    });
                }
            }
        }
    }
}
