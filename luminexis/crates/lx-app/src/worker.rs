//! The engine worker. The darktable engine is created and driven here, never on
//! the UI thread. Queued renders are coalesced to the newest (cancellation);
//! an in-flight render cannot be aborted, so its result is dropped by the UI's
//! `RevisionGate` if a newer frame has already been shown.

use crate::display::{encode_rgba8, EncodeLut};
use crate::photo::{luma, tone_control};
use crate::revision::{coalesce, RenderReq};
use lx_core::ImageF32;
use lx_dtbridge::{Engine, ImageId, RenderSize};
use lx_semantic::mixer::{has_colour, range_response, sample_ucs};
use lx_semantic::{ControlId, RenderingCharacter, SemanticState};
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
    Variants { rev: u64, states: Vec<SemanticState> },
    ToneMask { rev: u64, frame: Arc<ImageF32>, control: ControlId },
    ColourMask { rev: u64, frame: Arc<ImageF32>, weights: [f64; 8] },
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
    /// `swapped`: the ops `lx-pipe` installed, for the latency header line.
    Loaded { baseline: Box<SemanticState>, frame: Frame, init_ms: f64, load_ms: f64, swapped: String },
    Frame(Frame),
    Variant { rev: u64, tile: usize, result: Result<VariantFrame, String> },
    ToneMask { rev: u64, pixels: SharedPixelBuffer<Rgba8Pixel> },
    ColourMask { rev: u64, pixels: SharedPixelBuffer<Rgba8Pixel> },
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
    loaded_enabled: Vec<&'static str>,
    active_mapper: Option<RenderingCharacter>,
}

const ADDED_MODULES: [&str; 3] = ["toneequal", "colorbalancergb", "colorequal"];

impl Applier {
    fn prepare(eng: &Engine, id: ImageId) -> Result<(Self, SemanticState), String> {
        let history = eng.history(id).map_err(|e| e.to_string())?;
        let enabled = |module: &str| {
            history.lines().rev().filter_map(|line| {
                let mut fields = line.split('\t').skip(1);
                let flag = fields.next()?;
                (fields.next()? == module).then_some(flag == "1")
            }).next().unwrap_or(false)
        };
        // Prefer the workflow default if a loaded history has stacked mappers.
        let active = [RenderingCharacter::Sigmoid, RenderingCharacter::AgX, RenderingCharacter::Filmic,
            RenderingCharacter::BaseCurve].into_iter()
            .find(|c| enabled(c.module())).unwrap_or_default();
        for c in RenderingCharacter::ALL {
            let module = c.module();
            let present = history.lines().any(|line| line.split('\t').nth(2) == Some(module));
            if !present {
                eng.add_module(id, module).map_err(|e| format!("add {module}: {e}"))?;
            }
            if !present || enabled(module) != (c == active) {
                eng.set_enabled(id, module, c == active)
                    .map_err(|e| format!("set {module} enabled: {e}"))?;
            }
        }
        let mut baseline = SemanticState::default();
        baseline.capture_character(active);
        baseline.capture_baseline(|m, f| eng.get_param(id, m, f).ok());
        Ok((Self {
            active_mapper: Some(active),
            loaded_enabled: ADDED_MODULES.into_iter().filter(|m| enabled(m)).collect(),
            ..Self::default()
        }, baseline))
    }

    fn apply(&mut self, eng: &Engine, id: ImageId, st: &SemanticState) -> Result<(), String> {
        let req = st.required_modules();
        if self.active_mapper != Some(st.character()) {
            // Clear the cache before editing so a partial failure can be retried.
            self.active_mapper = None;
            for c in RenderingCharacter::ALL.into_iter().filter(|c| !st.mapper_enabled(*c)) {
                eng.set_enabled(id, c.module(), false).map_err(|e| format!("disable {}: {e}", c.module()))?;
            }
            let m = st.character().module();
            eng.set_enabled(id, m, true).map_err(|e| format!("enable {m}: {e}"))?;
            self.active_mapper = Some(st.character());
        }
        for m in ADDED_MODULES {
            if self.loaded_enabled.contains(&m) {
                continue;
            }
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

/// Unaffected pixels are dimmed to this fraction of their brightness. The rest
/// of the falloff is the gesture's curve response, so the locked colour stays
/// at full brightness.
const COLOUR_DIM: f64 = 0.45;
/// Curve response at which a pixel counts as inside the edited colour. The
/// outline is drawn just outside that contour, on a blurred response so weave
/// and ring texture do not become a stippled edge.
const OUTLINE_RESPONSE: f32 = 0.45;
const OUTLINE_RADIUS: i32 = 2;
const OUTLINE_BLUR: i32 = 8;

/// Dim pixels the locked colour-touch weights do not move, and stroke the
/// contour. Computed once, on the press frame, at full fit size.
fn colour_mask(frame: &ImageF32, locked: &[f64; 8]) -> SharedPixelBuffer<Rgba8Pixel> {
    let w = frame.w as usize;
    let h = frame.h as usize;
    let ch = frame.channels as usize;
    let mut response = vec![0.0_f32; w.saturating_mul(h)];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let rows_per = (h / threads).max(1);
    std::thread::scope(|scope| {
        let mut rest = response.as_mut_slice();
        let mut y0 = 0;
        while y0 < h {
            let rows = (h - y0).min(rows_per);
            let (chunk, tail) = rest.split_at_mut(rows * w);
            rest = tail;
            let data = &frame.data;
            let y_start = y0;
            scope.spawn(move || {
                for row in 0..rows {
                    let y = y_start + row;
                    for x in 0..w {
                        let i = (y * w + x) * ch;
                        let src = &data[i..i + 3];
                        chunk[row * w + x] = if has_colour(src) {
                            range_response(sample_ucs(src).hue, locked) as f32
                        } else {
                            0.0
                        };
                    }
                }
            });
            y0 += rows;
        }
    });
    let response = box_blur(&response, w, h, OUTLINE_BLUR);

    let mut pixels = SharedPixelBuffer::new(frame.w, frame.h);
    let out = pixels.make_mut_slice();
    std::thread::scope(|scope| {
        let response = response.as_slice();
        let mut rest = out;
        let mut y0 = 0;
        while y0 < h {
            let rows = (h - y0).min(rows_per);
            let (dst, tail) = rest.split_at_mut(rows * w);
            rest = tail;
            let y_start = y0;
            scope.spawn(move || {
                for row in 0..rows {
                    let y = y_start + row;
                    for x in 0..w {
                        let dst = &mut dst[row * w + x];
                        if colour_outline(response, w, h, x, y) {
                            *dst = Rgba8Pixel { r: 236, g: 232, b: 220, a: 220 };
                            continue;
                        }
                        let gain = COLOUR_DIM + (1.0 - COLOUR_DIM) * f64::from(response[y * w + x]);
                        let alpha = ((1.0 - gain) * 255.0).round().clamp(0.0, 255.0) as u8;
                        *dst = Rgba8Pixel { r: 0, g: 0, b: 0, a: alpha };
                    }
                }
            });
            y0 += rows;
        }
    });
    pixels
}

/// Separable box blur. The window shrinks at the frame edge so the rim is not
/// pulled toward zero.
fn box_blur(src: &[f32], w: usize, h: usize, radius: i32) -> Vec<f32> {
    let mut horizontal = vec![0.0_f32; w.saturating_mul(h)];
    for y in 0..h {
        let row = y * w;
        let mut prefix = vec![0.0_f32; w + 1];
        for x in 0..w {
            prefix[x + 1] = prefix[x] + src[row + x];
        }
        for x in 0..w {
            let x0 = (x as i32 - radius).max(0) as usize;
            let x1 = ((x as i32 + radius + 1).min(w as i32)) as usize;
            horizontal[row + x] = (prefix[x1] - prefix[x0]) / (x1 - x0) as f32;
        }
    }
    let mut out = vec![0.0_f32; w.saturating_mul(h)];
    for x in 0..w {
        let mut prefix = vec![0.0_f32; h + 1];
        for y in 0..h {
            prefix[y + 1] = prefix[y] + horizontal[y * w + x];
        }
        for y in 0..h {
            let y0 = (y as i32 - radius).max(0) as usize;
            let y1 = ((y as i32 + radius + 1).min(h as i32)) as usize;
            out[y * w + x] = (prefix[y1] - prefix[y0]) / (y1 - y0) as f32;
        }
    }
    out
}

/// A pixel just outside the edited colour: itself below the contour, with an
/// in-range pixel inside a 2px radius. That is a thin ring at fit resolution.
fn colour_outline(response: &[f32], w: usize, h: usize, x: usize, y: usize) -> bool {
    if response[y * w + x] >= OUTLINE_RESPONSE {
        return false;
    }
    let (x0, y0) = (x as i32, y as i32);
    for dy in -OUTLINE_RADIUS..=OUTLINE_RADIUS {
        for dx in -OUTLINE_RADIUS..=OUTLINE_RADIUS {
            if dx == 0 && dy == 0 {
                continue;
            }
            let nx = x0 + dx;
            let ny = y0 + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            if response[ny as usize * w + nx as usize] >= OUTLINE_RESPONSE {
                return true;
            }
        }
    }
    false
}

fn run(paths: Paths, rx: Receiver<Req>, tx: Sender<Msg>, strip_rev: Arc<AtomicU64>) {
    let lut = EncodeLut::new();
    let mut engine: Option<Engine> = None;
    let mut image: Option<ImageId> = None;
    let mut applier = Applier::default();
    let mut main_state = SemanticState::default();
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
                Req::ColourMask { rev, frame, weights } => {
                    let _ = tx.send(Msg::ColourMask { rev, pixels: colour_mask(&frame, &weights) });
                }
                Req::Variants { rev, states } => {
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else { continue };
                    let mut touched = false;
                    for (tile, state) in states.iter().enumerate() {
                        if strip_rev.load(Ordering::Relaxed) != rev {
                            break;
                        }
                        touched = true;
                        let result = applier.apply(eng, id, state)
                            .and_then(|_| render_pipe(eng, id))
                            .map(|img| encode_frame(&img, &lut));
                        if strip_rev.load(Ordering::Relaxed) != rev {
                            break;
                        }
                        let _ = tx.send(Msg::Variant { rev, tile, result });
                    }
                    if touched {
                        if let Err(error) = applier.apply(eng, id, &main_state) {
                            let _ = tx.send(Msg::Failed(format!("restore after previews: {error}")));
                        }
                    }
                }
                Req::Load { raw } => {
                    let t0 = Instant::now();
                    let started = Engine::start(&paths.runtime, &paths.config, &paths.cache);
                    let init_ms = t0.elapsed().as_secs_f64() * 1e3;
                    let res = started.map_err(|e| e.to_string()).and_then(|eng| {
                        // Install the Rust op swaps once, before the first render, so
                        // every export pipe this process creates is born swapped.
                        // `LX_SWAP` selects them (unset = all, `off` = none).
                        lx_pipe::apply_swap(&eng).map_err(|e| format!("apply_swap: {e}"))?;
                        let swapped = lx_pipe::swap_report();
                        let t1 = Instant::now();
                        let id = eng.load(&raw).map_err(|e| e.to_string())?;
                        let (prepared, baseline) = Applier::prepare(&eng, id)?;
                        let frame = render_frame(&eng, id, 0, true, &lut)?;
                        engine = Some(eng);
                        image = Some(id);
                        applier = prepared;
                        main_state = baseline.clone();
                        Ok(Msg::Loaded {
                            baseline: Box::new(baseline),
                            frame,
                            init_ms,
                            load_ms: t1.elapsed().as_secs_f64() * 1e3,
                            swapped,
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
                    if res.is_ok() {
                        main_state = *state;
                    }
                    let _ = tx.send(match res {
                        Ok(f) => Msg::Frame(f),
                        Err(error) => Msg::RenderFailed { rev: q.rev, error },
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Warm two exposure edits, then time `n` more. Restores the loaded exposure.
    fn exposure_drag_ms(engine: &Engine, id: ImageId, n: usize) -> (f64, f64, f64) {
        let base = engine.get_param(id, "exposure", "exposure").unwrap();
        let mut samples = Vec::with_capacity(n);
        for i in 0..n + 2 {
            engine
                .set_param(id, "exposure", "exposure", base + (i as f64 + 1.0) * 0.03)
                .unwrap();
            let t = Instant::now();
            render_pipe(engine, id).unwrap();
            if i >= 2 {
                samples.push(t.elapsed().as_secs_f64() * 1e3);
            }
        }
        engine.set_param(id, "exposure", "exposure", base).unwrap();
        render_pipe(engine, id).unwrap();
        samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (samples[0], samples[n / 2], samples[n - 1])
    }

    #[test]
    fn bridge_enables_one_mapper_and_preparation_preserves_the_loaded_render() {
        let mut paths = crate::default_paths();
        let data = crate::data_dir().join("mapper-chain-test");
        paths.config = data.join("config");
        paths.cache = data.join("cache");
        let engine = Engine::start(paths.runtime, paths.config, paths.cache).unwrap();
        let id = engine.load(crate::DEFAULT_RAW).unwrap();
        let loaded_img = render_pipe(&engine, id).unwrap();
        let loaded = fnv(&loaded_img.data);
        let exposure = engine.get_param(id, "exposure", "exposure").unwrap();
        // Same process, back to back: did preparing the disabled mappers slow an exposure drag?
        let before_ms = exposure_drag_ms(&engine, id, 7);
        assert_eq!(loaded, fnv(&render_pipe(&engine, id).unwrap().data), "exposure restore drifted");
        let enabled = |history: &str| {
            history
                .lines()
                .filter(|line| line.split('\t').nth(1) == Some("1"))
                .filter_map(|line| line.split('\t').nth(2))
                .collect::<Vec<_>>()
                .join(",")
        };
        eprintln!("enabled before prepare: {}", enabled(&engine.history(id).unwrap()));
        let (mut applier, mut state) = Applier::prepare(&engine, id).unwrap();
        let prepared = render_pipe(&engine, id).unwrap();
        eprintln!(
            "enabled after prepare: {} ({}x{})",
            enabled(&engine.history(id).unwrap()),
            prepared.w,
            prepared.h
        );
        assert_eq!(loaded, fnv(&prepared.data));
        // The faster post-prepare samples must still be real exposure edits.
        engine.set_param(id, "exposure", "exposure", exposure + 0.3).unwrap();
        let edited = fnv(&render_pipe(&engine, id).unwrap().data);
        engine.set_param(id, "exposure", "exposure", exposure).unwrap();
        assert_ne!(edited, loaded, "exposure +0.3 did not change the render after prepare");
        assert_eq!(loaded, fnv(&render_pipe(&engine, id).unwrap().data));
        let after_ms = exposure_drag_ms(&engine, id, 7);
        assert_eq!(loaded, fnv(&render_pipe(&engine, id).unwrap().data), "exposure restore drifted after prepare");
        engine.add_module(id, "colorbalancergb").unwrap();
        engine.set_enabled(id, "colorbalancergb", true).unwrap();
        let balance_ms = exposure_drag_ms(&engine, id, 7);
        engine.set_enabled(id, "colorbalancergb", false).unwrap();
        let restored_ms = exposure_drag_ms(&engine, id, 7);
        assert_eq!(loaded, fnv(&render_pipe(&engine, id).unwrap().data), "disabled colorbalancergb drifted");
        eprintln!(
            "LATENCY exposure-drag min/median/max n=7 after 2 warmups: stock {before_ms:?}, disabled mappers {after_ms:?}, colorbalancergb enabled at default {balance_ms:?}, colorbalancergb disabled again {restored_ms:?}"
        );
        for character in RenderingCharacter::ALL {
            state.set_character(character);
            applier.apply(&engine, id, &state).unwrap();
            let history = engine.history(id).unwrap();
            for c in RenderingCharacter::ALL {
                let flag = history.lines().rev().find_map(|line| {
                    let mut fields = line.split('\t').skip(1);
                    let flag = fields.next()?;
                    (fields.next()? == c.module()).then_some(flag)
                });
                assert_eq!(flag, Some(if character == c { "1" } else { "0" }), "{history}");
            }
        }
    }
}
