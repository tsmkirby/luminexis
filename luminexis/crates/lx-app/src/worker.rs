//! The engine worker owns the selected renderer and its document state.
//! Rendering runs off the UI thread. Queued renders are coalesced to the newest (cancellation);
//! an in-flight render cannot be aborted, so its result is dropped by the UI's
//! `RevisionGate` if a newer frame has already been shown.

use crate::display::{encode_rgba8, EncodeLut};
use crate::photo::{luma, tone_control};
use crate::revision::{coalesce, RenderReq};
use lx_core::ImageF32;
use lx_dtbridge::{Engine, ImageId, PreparedRuntime, RenderSize};
use lx_semantic::mixer::{has_colour, range_response, sample_ucs};
use lx_semantic::{ControlId, RenderingCharacter, SemanticState};
use lx_semantic::masks::{AiKind, Raster};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Instant;

mod hybrid;
mod mask_fit;
mod mask_thumbnails;
mod sharpen;
mod harmony;
mod mixer;
mod native;
mod native_gpu;
pub use mixer::Request as MixerAutoReq;
use hybrid::Hybrid;
pub use hybrid::PhotoFrame;
pub use mask_thumbnails::{MaskThumbnails, Thumbnail as MaskThumbnail};
pub mod pipeline_probe;
#[cfg(test)]
mod native_coverage;
#[cfg(test)]
use harmony::scaled_target;
pub use harmony::{AmountRequest, HarmonySearch, MIN_HARMONY_GAIN, VerifiedHarmony};

pub const FIT: u32 = 1600;

fn render_saved_frame(
    engine: &Engine,
    path: PathBuf,
    state: Option<&SemanticState>,
    settings: &crate::export::Settings,
) -> crate::export::Result<(ImageF32, Vec<u8>)> {
    let image_state = state
        .filter(|state| state.sharpening_preview().is_some())
        .map(|state| state.clone().with_sharpening_preview(None));
    let state = image_state.as_ref().or(state);
    let id = engine.load(path)?;
    let (mut applier, baseline) = Applier::prepare(engine, id)?;
    let state = state.unwrap_or(&baseline);
    applier.apply(engine, id, state)?;
    if crate::masks::active(&state.mask_layers) || crate::masks::has_defringe(state) {
        let full = render_local_full(engine, id, state)?;
        return crate::export::finish_linear_rec2020(full, settings, None, &Default::default());
    }
    let edit = sharpen::Edit::new(state);
    if edit.controls.amount != 0.0 {
        let input = engine.render(id, RenderSize::Full)?;
        let image = edit.develop(&input, 1.0, state.live_grade());
        return crate::export::finish_linear_rec2020(image, settings, None, &Default::default());
    }
    crate::export::render_export(engine, id, state.live_grade(), settings)
}

// Prepare destination-specific defaults through the Native document path.
pub(crate) fn native_edit_root(path: &std::path::Path) -> Result<SemanticState, String> {
    native::Document::open(path).map(|document| document.baseline)
}

fn native_adjustments(state: &SemanticState) -> bool {
    lx_semantic::presence::active(state) || crate::masks::native::needed(&state.mask_layers)
}

fn render_local_full(engine: &Engine, id: ImageId, state: &SemanticState) -> Result<ImageF32, String> {
    let render = || engine.render(id, RenderSize::Full).map_err(|error| error.to_string());
    let sharpen = sharpen::Edit::new(state);
    let mut base = if sharpen.active() {
        sharpen.develop(&render()?, 1.0, state.live_grade())
    } else {
        hybrid::render_graded_with(engine, state, render)?
    };
    if crate::masks::has_defringe(state) {
        base = crate::masks::apply_defringe(&base, state, 1.0, &mut Default::default())?;
    }
    crate::masks::apply(&base, &state.mask_layers)
}

/// Long edge of the full frame. `LX_FIT_PX` overrides it (small renders in tests).
pub fn fit_px() -> u32 {
    std::env::var("LX_FIT_PX").ok().and_then(|v| v.parse().ok()).unwrap_or(FIT)
}
// Owner rule: no reduced-resolution previews. Every frame, including those shown
// during a drag, is rendered at the full fit size.

pub(crate) type FitBounds = (u32, u32);

pub(crate) fn viewport_fit(width: f32, height: f32) -> FitBounds {
    fit_bounds(width, height, std::env::var("LX_FIT_PX").ok().as_deref())
}

fn fit_bounds(width: f32, height: f32, override_px: Option<&str>) -> FitBounds {
    if let Some(value) = override_px {
        let edge = value.parse().unwrap_or(FIT);
        return (edge, edge);
    }
    (width.round().max(1.0) as u32, height.round().max(1.0) as u32)
}

#[test]
fn lx_fit_px_explicitly_overrides_the_viewport() {
    assert_eq!(fit_bounds(1536.0, 814.0, None), (1536, 814));
    assert_eq!(fit_bounds(1536.0, 814.0, Some("1600")), (1600, 1600));
}

#[derive(Clone)]
pub struct Paths {
    pub runtime: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
}

type PreparedGrade = JoinHandle<Result<(
    lx_pipe::gpu::GpuPipe,
    Result<lx_pipe::gpu::AnalysisGpu, lx_pipe::gpu::GpuError>,
), lx_pipe::gpu::GpuError>>;

pub enum Req {
    PrepareGrade(PreparedGrade),
    Load { raw: PathBuf, initial_harmony: Option<(u64, usize)>, saved_history: Receiver<crate::edit_storage::Opened>, requested: Instant },
    LibraryThumbnail { path: PathBuf, edge: u32, reply: Sender<lx_library::Result<image::DynamicImage>> },
    EditedThumbnail { path: PathBuf, edge: u32, state: Box<SemanticState>, reply: Sender<lx_library::Result<image::RgbaImage>> },
    ExportFrame { path: PathBuf, state: Option<Box<SemanticState>>, settings: Box<crate::export::Settings>, reply: Sender<crate::export::Result<(ImageF32, Vec<u8>)>> },
    SlideshowFrame(Box<crate::slideshow::RenderRequest>),
    /// A render of an absolute semantic state (never a delta).
    Render(RenderReq, Box<SemanticState>),
    Before,
    Loupe { token: u64, state: Box<SemanticState> },
    MaskAi { token: u64, kind: AiKind, point: Option<[f32; 2]>, consent: Option<String> },
    MaskThumbnails { revision: u64, frame: Arc<PhotoFrame>, layers: Vec<lx_semantic::masks::Layer> },
    Variants { rev: u64, states: Vec<SemanticState> },
    Harmony(Box<HarmonySearch>),
    MixerAuto(Box<MixerAutoReq>),
    Amount(Box<AmountRequest>),
    ToneMask { rev: u64, frame: Arc<PhotoFrame>, control: ControlId },
    ColourMask { rev: u64, frame: Arc<PhotoFrame>, weights: [f64; 8] },
    Quit,
}

pub struct Frame {
    pub rev: u64,
    pub full: bool,
    pub px: (u32, u32),
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub texture: Option<slint::wgpu_30::wgpu::Texture>,
    pub render_ms: f64,
    /// Render fingerprint for CPU-visible frames; zero for GPU-only textures.
    pub hash: u64,
    pub(crate) photo: Arc<PhotoFrame>,
    pub info: FrameInfo,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderPath {
    #[default]
    Bridge,
    Native,
}

impl RenderPath {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bridge => "bridge",
            Self::Native => "native",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInfo {
    pub path: RenderPath,
    /// A GPU stage produced the presented frame. Native otherwise uses the CPU reference.
    pub gpu: bool,
    /// Prefix qualification attempts, including structural rejections before an export.
    pub prefix_taps: u64,
    pub prefix_uploads: u64,
    /// CPU stock/prefix completions that rebuilt a cached Fit source.
    pub prefix_renders: u64,
    /// RAW prepare/temperature completions retained by the native prefix cache.
    pub raw_renders: u64,
    /// Highlight/demosaic completions retained by the native prefix cache.
    pub demosaic_renders: u64,
    pub gpu_resident_bytes: u64,
    pub gpu_peak_bytes: u64,
    pub readback_bytes: u64,
    /// Fit mask preview's image and coverage transfers. Brush segment parameters are separate.
    pub mask_upload_bytes: u64,
    pub mask_dirty_pixels: u64,
    pub mask_layers_rendered: u64,
    pub gpu_ms: f64,
    pub gpu_stage_ms: Option<f64>,
    pub grade_stage_ms: Option<f64>,
    pub texture_submit_ms: f64,
    pub readback_ms: f64,
    pub hash_ms: f64,
    pub render_ms: f64,
    pub image_handoff_ms: f64,
    pub ui_ms: f64,
}

pub enum Msg {
    /// The first frame already uses the selected saved state when there is one.
    /// `swapped`: the ops `lx-pipe` installed, for the latency header line.
    Loaded { state: Box<SemanticState>, frame_is_before: bool, fit: FitBounds, frame: Frame, init_ms: f64, load_ms: f64, swapped: String, camera: String, early_harmony: Option<(u64, usize, crate::instruments::HarmonyMeasurement)>, saved_history: crate::edit_storage::Opened, prefetch_full: bool },
    LoadFailed(String),
    Loupe { token: u64, result: Result<(slint::wgpu_30::wgpu::Texture, Arc<PhotoFrame>), String> },
    MaskAi { token: u64, result: Result<Raster, String> },
    MaskThumbnails { revision: u64, thumbnails: MaskThumbnails },
    Frame(Frame),
    Before { fit: FitBounds, frame: Frame },
    Variant { rev: u64, tile: usize, result: Result<VariantFrame, String> },
    Amount { rev: u64, amount: i32, result: Result<VerifiedHarmony, String> },
    Harmony { rev: u64, result: Result<Option<VerifiedHarmony>, String> },
    MixerAuto { rev: u64, result: Result<Option<crate::mixer_auto::MixerAutoResult>, String> },
    ToneMask { rev: u64, pixels: SharedPixelBuffer<Rgba8Pixel>, texture: Option<slint::wgpu_30::wgpu::Texture> },
    ColourMask { rev: u64, pixels: SharedPixelBuffer<Rgba8Pixel>, texture: Option<slint::wgpu_30::wgpu::Texture> },
    Cancelled(Vec<u64>),
    RenderFailed { rev: u64, error: String },
    Failed(String),
}

pub struct VariantFrame {
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub hash: u64,
    pub(crate) photo: Option<Arc<PhotoFrame>>,
}

pub struct Worker {
    pub tx: Sender<Req>,
    pub rx: Receiver<Msg>,
    pub strip_rev: Arc<AtomicU64>,
    pub range_rev: Arc<AtomicU64>,
    pub harmony_rev: Arc<AtomicU64>,
    native: bool,
    fit: Arc<AtomicU64>,
    join: Option<JoinHandle<()>>,
}

impl Worker {
    pub const DEFAULT_ENGINE: &str = "native";

    pub fn spawn(paths: Paths) -> Self {
        let engine = std::env::var("LX_PIPELINE");
        Self::spawn_with_engine(paths, engine.as_deref().unwrap_or(Self::DEFAULT_ENGINE))
    }

    /// Allow tests to select a specific renderer independently of the GUI.
    pub fn spawn_offscreen(paths: Paths) -> Self {
        let engine = std::env::var("LX_TEST_RENDER_ENGINE");
        Self::spawn_with_engine(paths, engine.as_deref().unwrap_or(Self::DEFAULT_ENGINE))
    }

    fn spawn_with_engine(paths: Paths, engine: &str) -> Self {
        // Windows DLL directories and PATH are process-wide. Set them before
        // either the engine or the renderer starts loading DLLs in parallel.
        let native = matches!(engine, "native" | "native-vulkan");
        let prepared = (!native).then(|| Engine::prepare_runtime(&paths.runtime));
        let vulkan = engine == "native-vulkan" && std::env::var("LX_GPU").as_deref() != Ok("off");
        let (tx, wrx) = channel();
        let (wtx, rx) = channel();
        let strip_rev = Arc::new(AtomicU64::new(0));
        let worker_rev = strip_rev.clone();
        let range_rev = Arc::new(AtomicU64::new(0));
        let range = range_rev.clone();
        let harmony_rev = Arc::new(AtomicU64::new(0));
        let advice = harmony_rev.clone();
        let fit = Arc::new(AtomicU64::new(pack_fit((fit_px(), fit_px()))));
        let worker_fit = fit.clone();
        let join = thread::Builder::new()
            .name("lx-app-worker".into())
            .spawn(move || run(paths, prepared, vulkan, wrx, wtx, worker_rev, range, advice, worker_fit))
            .expect("spawn worker");
        Self { tx, rx, strip_rev, range_rev, harmony_rev, native, fit, join: Some(join) }
    }

    pub(crate) fn is_native(&self) -> bool {
        self.native
    }
    /// Start preparation after the application's shared device has been installed.
    /// The costly GPU work runs independently of engine initialization and the UI.
    pub fn prepare_grade(&self) {
        if let Some(task) = Hybrid::start_grade() {
            let _ = self.tx.send(Req::PrepareGrade(task));
        } else if let Some(mut core) = crate::library_viewport::engine_core() {
            // Loupe and zoom still use the shared renderer with LX_GPU=off.
            std::thread::spawn(move || {
                let cache = crate::pipeline_cache::Cache::open(&core);
                core.pipeline_cache = cache.as_ref().map(|cache| cache.gpu.clone());
                crate::loupe::prepare_renderers(core);
                if let Some(cache) = cache { cache.save(); }
            });
        }
    }

    pub(crate) fn set_fit(&self, fit: FitBounds) -> bool {
        let packed = pack_fit(fit);
        self.fit.swap(packed, Ordering::Relaxed) != packed
    }

    pub(crate) fn fit(&self) -> FitBounds { unpack_fit(self.fit.load(Ordering::Relaxed)) }
}

fn pack_fit((w, h): FitBounds) -> u64 { (u64::from(w) << 32) | u64::from(h) }
fn unpack_fit(value: u64) -> FitBounds { ((value >> 32) as u32, value as u32) }

impl Drop for Worker {
    fn drop(&mut self) {
        self.strip_rev.fetch_add(1, Ordering::Relaxed);
        self.harmony_rev.fetch_add(1, Ordering::Relaxed);
        let _ = self.tx.send(Req::Quit);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// All frames use the cached preview pipe at the full fit size.
#[cfg(test)]
fn render_pipe(engine: &Engine, id: ImageId) -> Result<ImageF32, String> {
    render_at_fit(engine, id, (fit_px(), fit_px()))
}

fn render_at_fit(engine: &Engine, id: ImageId, fit: FitBounds) -> Result<ImageF32, String> {
    engine.preview_render(id, RenderSize::Fit(fit.0, fit.1)).map_err(|e| e.to_string())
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
    written: Vec<lx_semantic::NativeWrite>,
    added: Vec<(&'static str, Option<bool>)>,
    loaded_enabled: Vec<&'static str>,
    active_mapper: Option<RenderingCharacter>,
    loaded_shadhi: Option<[f64; 2]>,
}

const ADDED_MODULES: [&str; 6] = [
    "exposure", "channelmixerrgb", "toneequal", "colorbalancergb", "colorequal", "shadhi",
];

trait EditHistory {
    fn module_rows(&self) -> Result<Vec<(String, bool)>, String>;
    fn get_param(&self, module: &str, field: &str) -> Result<f64, String>;
    fn add_module(&mut self, module: &str) -> Result<(), String>;
    fn set_enabled(&mut self, module: &str, enabled: bool) -> Result<(), String>;
    fn set_param(&mut self, module: &str, field: &str, value: f64) -> Result<(), String>;
}

struct BridgeHistory<'a>(&'a Engine, ImageId);

impl EditHistory for BridgeHistory<'_> {
    fn module_rows(&self) -> Result<Vec<(String, bool)>, String> {
        let rows = self.0.history(self.1).map_err(|error| error.to_string())?;
        Ok(rows.lines().filter_map(|line| {
            let mut fields = line.split('\t').skip(1);
            let enabled = fields.next()? == "1";
            Some((fields.next()?.to_owned(), enabled))
        }).collect())
    }

    fn get_param(&self, module: &str, field: &str) -> Result<f64, String> {
        self.0.get_param(self.1, module, field).map_err(|error| error.to_string())
    }

    fn add_module(&mut self, module: &str) -> Result<(), String> {
        self.0.add_module(self.1, module).map_err(|error| error.to_string())
    }

    fn set_enabled(&mut self, module: &str, enabled: bool) -> Result<(), String> {
        self.0.set_enabled(self.1, module, enabled).map_err(|error| error.to_string())
    }

    fn set_param(&mut self, module: &str, field: &str, value: f64) -> Result<(), String> {
        self.0.set_param(self.1, module, field, value).map_err(|error| error.to_string())
    }
}

impl EditHistory for lx_history::History {
    fn module_rows(&self) -> Result<Vec<(String, bool)>, String> {
        Ok(self.active_rows().iter().map(|row| {
            (row.instance.operation.clone(), row.enabled)
        }).collect())
    }

    fn get_param(&self, module: &str, field: &str) -> Result<f64, String> {
        self.get_param(module, field).map_err(|error| error.to_string())
    }

    fn add_module(&mut self, module: &str) -> Result<(), String> {
        self.add_module(module).map_err(|error| error.to_string())
    }

    fn set_enabled(&mut self, module: &str, enabled: bool) -> Result<(), String> {
        self.set_enabled(module, enabled).map_err(|error| error.to_string())
    }

    fn set_param(&mut self, module: &str, field: &str, value: f64) -> Result<(), String> {
        self.set_param(module, field, value).map_err(|error| error.to_string())
    }
}

impl Applier {
    fn prepare(eng: &Engine, id: ImageId) -> Result<(Self, SemanticState), String> {
        Self::prepare_history(&mut BridgeHistory(eng, id))
    }

    fn prepare_history(history: &mut impl EditHistory) -> Result<(Self, SemanticState), String> {
        let rows = history.module_rows()?;
        let enabled = |module: &str| {
            rows.iter().rev().find(|(name, _)| name == module).is_some_and(|(_, enabled)| *enabled)
        };
        // Prefer the workflow default if a loaded history has stacked mappers.
        let active = [RenderingCharacter::Sigmoid, RenderingCharacter::AgX, RenderingCharacter::Filmic,
            RenderingCharacter::BaseCurve].into_iter()
            .find(|c| enabled(c.module())).unwrap_or_default();
        for c in RenderingCharacter::ALL {
            let module = c.module();
            let present = rows.iter().any(|(name, _)| name == module);
            if !present {
                history.add_module(module).map_err(|e| format!("add {module}: {e}"))?;
            }
            if !present || enabled(module) != (c == active) {
                history.set_enabled(module, c == active)
                    .map_err(|e| format!("set {module} enabled: {e}"))?;
            }
        }
        let mut baseline = SemanticState::default();
        baseline.capture_character(active);
        baseline.capture_baseline(|m, f| history.get_param(m, f).ok());
        let loaded_shadhi = if enabled("shadhi") {
            let original = |field| history.get_param("shadhi", field);
            Some([original("shadows")?, original("highlights")?])
        } else {
            None
        };
        Ok((Self {
            active_mapper: Some(active),
            loaded_enabled: ADDED_MODULES.into_iter().filter(|m| enabled(m)).collect(),
            loaded_shadhi,
            ..Self::default()
        }, baseline))
    }

    fn apply(&mut self, eng: &Engine, id: ImageId, st: &SemanticState) -> Result<(), String> {
        self.apply_history(&mut BridgeHistory(eng, id), st)
    }

    fn apply_history(&mut self, history: &mut impl EditHistory, st: &SemanticState) -> Result<(), String> {
        let strengths = [st.get(ControlId::Shadows), st.get(ControlId::Highlights)];
        let shadhi_active = strengths != [0.0; 2];
        // Preserve the existing Blacks and Whites bands, with Shadows and
        // Highlights owned by the display-referred module on this path.
        let mut regular = st.clone();
        regular.set(ControlId::Shadows, 0.0);
        regular.set(ControlId::Highlights, 0.0);
        let req = regular.required_modules();
        if self.active_mapper != Some(st.character()) {
            // Clear the cache before editing so a partial failure can be retried.
            self.active_mapper = None;
            for c in RenderingCharacter::ALL.into_iter().filter(|c| !st.mapper_enabled(*c)) {
                history.set_enabled(c.module(), false).map_err(|e| format!("disable {}: {e}", c.module()))?;
            }
            let m = st.character().module();
            history.set_enabled(m, true).map_err(|e| format!("enable {m}: {e}"))?;
            self.active_mapper = Some(st.character());
        }
        for m in ADDED_MODULES {
            if self.loaded_enabled.contains(&m) {
                continue;
            }
            let enable = req.contains(&m) || (m == "shadhi" && shadhi_active);
            if let Some((_, enabled)) = self.added.iter_mut().find(|(module, _)| *module == m) {
                if *enabled != Some(enable) {
                    *enabled = None;
                    history.set_enabled(m, enable).map_err(|e| format!("enable {m}: {e}"))?;
                    *enabled = Some(enable);
                }
            } else if enable {
                history.add_module(m).map_err(|e| format!("add {m}: {e}"))?;
                self.added.push((m, None));
                history.set_enabled(m, true).map_err(|e| format!("enable {m}: {e}"))?;
                self.added.last_mut().expect("added module").1 = Some(true);
            }
        }
        let mut writes = regular.compose_restoring(&mut self.applied);
        if shadhi_active || (self.loaded_shadhi.is_some() && self.written.iter().any(|w| w.module == "shadhi")) {
            let baseline = self.loaded_shadhi.unwrap_or([0.0; 2]);
            writes.extend(["shadows", "highlights"].into_iter().enumerate().map(|(i, field)| {
                lx_semantic::NativeWrite {
                    module: "shadhi", field, value: (baseline[i] + strengths[i]).clamp(-100.0, 100.0),
                }
            }));
        }
        for w in writes {
            let previous = self.written.iter().position(|old| old.module == w.module && old.field == w.field);
            if previous.is_some_and(|index| self.written[index].value == w.value) {
                continue;
            }
            // On failure forget the cached value; the next restore must write it again.
            if let Some(index) = previous {
                self.written.swap_remove(index);
            }
            history.set_param(w.module, w.field, w.value).map_err(|e| format!("{}.{}: {e}", w.module, w.field))?;
            self.written.push(w);
        }
        Ok(())
    }
}

fn encode_frame(img: &ImageF32, lut: &EncodeLut) -> VariantFrame {
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(img.w, img.h);
    encode_rgba8(img, lut, pixels.make_mut_bytes());
    VariantFrame { pixels, hash: fnv(&img.data), photo: None }
}

// Classify the press frame once. The mask stays fixed while live renders change.
/// Full-resolution Range masks are uploaded on the worker in bounded chunks,
/// keeping the UI handoff as cheap as the photo itself. Fit keeps its existing
/// small bitmap path, including software rendering.
fn full_range_texture(pixels: &SharedPixelBuffer<Rgba8Pixel>, fit: FitBounds) -> Option<slint::wgpu_30::wgpu::Texture> {
    use slint::wgpu_30::wgpu;
    if pixels.width() <= fit.0 && pixels.height() <= fit.1 { return None; }
    let core = crate::library_viewport::engine_core()?;
    let w = pixels.width();
    let h = pixels.height();
    let max = core.device.limits().max_texture_dimension_2d;
    if w > max || h > max || crate::library_viewport::check_shared_device().is_err() { return None; }
    let texture = core.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Full-resolution Range mask"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    for y in (0..h).step_by(64) {
        if crate::library_viewport::check_shared_device().is_err() { return None; }
        let rows = (h - y).min(64);
        let start = y as usize * w as usize * 4;
        let end = start + rows as usize * w as usize * 4;
        core.queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0,
            origin: wgpu::Origin3d { x: 0, y, z: 0 }, aspect: wgpu::TextureAspect::All },
            &pixels.as_bytes()[start..end], wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(rows) },
            wgpu::Extent3d { width: w, height: rows, depth_or_array_layers: 1 });
        core.queue.submit([]);
    }
    Some(texture)
}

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

fn run(paths: Paths, prepared: Option<Result<PreparedRuntime, lx_dtbridge::Error>>, vulkan: bool, rx: Receiver<Req>, tx: Sender<Msg>, strip_rev: Arc<AtomicU64>,
    range_rev: Arc<AtomicU64>, harmony_rev: Arc<AtomicU64>, fit: Arc<AtomicU64>) {
    let lut = EncodeLut::new();
    let startup = Instant::now();
    let native = prepared.is_none();
    let start_engine = || -> Result<Engine, lx_dtbridge::Error> {
        let prepared = prepared.as_ref().expect("bridge selected")
            .as_ref().map_err(|error| lx_dtbridge::Error::Message(error.to_string()))?;
        let eng = Engine::start_prepared(prepared, &paths.config, &paths.cache)?;
        lx_pipe::apply_swap(&eng)?;
        if std::env::var("LX_GPU").as_deref() != Ok("off") {
            lx_pipe::install_xtrans_for_develop(&eng, crate::library_viewport::engine_core)?;
        }
        Ok(eng)
    };
    let mut engine = match (!native).then(start_engine).transpose() {
        Ok(eng) => eng,
        Err(error) => {
            eprintln!("Engine startup: {error}");
            None // The existing request path can retry initialization.
        }
    };
    let mut startup_ms = startup.elapsed().as_secs_f64() * 1e3;
    if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
        eprintln!("P522 engine startup={startup_ms:.2} ms");
    }
    let mut image: Option<ImageId> = None;
    let mut applier = Applier::default();
    let mut hybrid = Hybrid::new();
    let mut main_photo: Option<Arc<PhotoFrame>> = None;
    let mut main_state = SemanticState::default();
    let mut baseline_state = SemanticState::default();
    let mut mixer = mixer::Session::default();
    let mut document: Option<native::Document> = None;
    let mut gpu_start = vulkan.then(|| native_gpu::PreparedGpu::start_vulkan(paths.cache.clone()));
    let mut gpu: Option<native_gpu::PreparedGpu> = None;
    if native {
        if !vulkan {
            mixer.prewarm(&paths.cache);
        }
        eprintln!("[lx-app] render engine Native");
    }
    let mut before_fit = None;
    let mut detail_job: Option<thread::JoinHandle<()>> = None;
    let mut mask_ai_job: Option<thread::JoinHandle<()>> = None;
    let mut mask_thumbnails = mask_thumbnails::Thumbnails::default();
    let (detail_source, detail_cache) = channel::<(ImageId, SemanticState, Arc<ImageF32>)>();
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
        let mut thumbnail_request = None;
        for r in batch {
            for (id, state, source) in detail_cache.try_iter() {
                if image == Some(id) {
                    hybrid.retain_full_source(&state, source);
                }
            }
            let bounds = unpack_fit(fit.load(Ordering::Relaxed));
            match r {
                Req::MaskThumbnails { revision, frame, layers } => {
                    thumbnail_request = Some((revision, frame, layers));
                }
                Req::PrepareGrade(task) => hybrid.adopt_grade(task),
                Req::Quit => {
                    if let Some(job) = detail_job.take() { let _ = job.join(); }
                    if let Some(job) = gpu_start.take() { let _ = job.join(); }
                    mixer.finish_prewarm();
                    return;
                }
                Req::LibraryThumbnail { path, edge, reply } if native => {
                    let result = (|| -> lx_library::Result<_> {
                        let mut doc = native::Document::open(&path)?;
                        let frame = doc.ungraded(&doc.baseline.clone(), Some((edge, edge)))?;
                        lx_library::preview_from_linear_rec2020(frame.w, frame.h, &frame.data)
                    })();
                    let _ = reply.send(result);
                }
                Req::LibraryThumbnail { path, edge, reply } => {
                    let result = (|| -> lx_library::Result<image::DynamicImage> {
                        if engine.is_none() {
                            engine = Some(start_engine()?);
                        }
                        lx_library::ThumbnailRenderer::render(engine.as_ref().unwrap(), &path, edge)
                    })();
                    let _ = reply.send(result);
                }
                Req::EditedThumbnail { path, edge, state, reply } => {
                    let result = (|| -> lx_library::Result<image::RgbaImage> {
                        if native || native_adjustments(&state) {
                            let mut doc = native::Document::open(&path)?;
                            let frame = doc.frame(&state, RenderReq { rev: 0, full: true }, &lut, (edge, edge))?;
                            return image::RgbaImage::from_raw(frame.px.0, frame.px.1, frame.pixels.as_bytes().to_vec())
                                .ok_or_else(|| "Invalid edited thumbnail".into());
                        }
                        if engine.is_none() {
                            engine = Some(start_engine()?);
                        }
                        let eng = engine.as_ref().unwrap();
                        // Keep the thumbnail import separate from Develop's history.
                        let id = eng.load(path)?;
                        let (mut edit, _) = Applier::prepare(eng, id)?;
                        edit.apply(eng, id, &state)?;
                        let mut img = hybrid::render_graded(eng, id, &state, (edge, edge))?;
                        if crate::masks::has_defringe(&state) {
                            let full = eng.render(id, RenderSize::Full)?;
                            let scale = img.w.max(img.h) as f32 / full.w.max(full.h) as f32;
                            img = crate::masks::apply_defringe(&img, &state, scale.min(1.0), &mut Default::default())?;
                        }
                        let img = if crate::masks::active(&state.mask_layers) {
                            crate::masks::apply(&img, &state.mask_layers)?
                        } else {
                            img
                        };
                        let mut rgba = vec![0; img.w as usize * img.h as usize * 4];
                        encode_rgba8(&img, &lut, &mut rgba);
                        image::RgbaImage::from_raw(img.w, img.h, rgba).ok_or_else(|| "Invalid edited thumbnail".into())
                    })();
                    let _ = reply.send(result);
                }
                Req::ExportFrame { path, state, settings, reply } => {
                    let result = (|| -> crate::export::Result<_> {
                        if native || state.as_deref().is_some_and(native_adjustments) {
                            return native::Document::export(&path, state.as_deref(), &settings);
                        }
                        if engine.is_none() { engine = Some(start_engine()?); }
                        render_saved_frame(engine.as_ref().unwrap(), path, state.as_deref(), &settings)
                    })();
                    let _ = reply.send(result);
                }
                Req::SlideshowFrame(request) => {
                    let result = request.render(|path, state, settings| {
                        if native || state.is_some_and(native_adjustments) {
                            return native::Document::export(&path, state, settings);
                        }
                        if engine.is_none() { engine = Some(start_engine()?); }
                        render_saved_frame(engine.as_ref().unwrap(), path, state, settings)
                    });
                    let _ = request.reply.send(result);
                }
                Req::ToneMask { rev, frame, control } if rev == range_rev.load(Ordering::Relaxed) => {
                    let pixels = tone_mask(&frame.linear(), control);
                    if rev == range_rev.load(Ordering::Relaxed) {
                        let texture = full_range_texture(&pixels, bounds);
                        let _ = tx.send(Msg::ToneMask { rev, pixels, texture });
                    }
                }
                Req::ColourMask { rev, frame, weights } if rev == range_rev.load(Ordering::Relaxed) => {
                    let pixels = colour_mask(&frame.linear(), &weights);
                    if rev == range_rev.load(Ordering::Relaxed) {
                        let texture = full_range_texture(&pixels, bounds);
                        let _ = tx.send(Msg::ColourMask { rev, pixels, texture });
                    }
                }
                Req::ToneMask { .. } | Req::ColourMask { .. } => {}
                Req::Amount(mut request) => {
                    let (rev, amount) = (request.rev, request.amount);
                    if harmony_rev.load(Ordering::Relaxed) != rev { continue; }
                    let started = Instant::now();
                    let result = (|| {
                        if native {
                            let doc = document.as_mut().ok_or("No photo")?;
                            if !crate::controller::same_edit(&main_state, &request.baseline) {
                                return Err("Stale advice".into());
                            }
                            let q = RenderReq { rev, full: true };
                            let mut frame = doc.fit_readback(&mut hybrid, &request.target, q, &lut, bounds)?;
                            if request.skin.as_ref().is_some_and(|screen| !harmony::accepts_skin(screen, &frame.pixels)) {
                                request.target = request.baseline.clone();
                                frame = doc.fit_readback(&mut hybrid, &request.target, q, &lut, bounds)?;
                            }
                            return request.measure(frame);
                        }
                        let (Some(eng), Some(id)) = (engine.as_ref(), image) else { return Err("No photo".into()); };
                        if !crate::controller::same_edit(&main_state, &request.baseline) {
                            return Err("Stale advice".into());
                        }
                        let q = RenderReq { rev, full: true };
                        let mut frame = hybrid.render(eng, id, &request.target, q, &lut, bounds)?;
                        if request.skin.as_ref().is_some_and(|screen| !harmony::accepts_skin(screen, &frame.pixels)) {
                            request.target = request.baseline.clone();
                            frame = hybrid.render(eng, id, &request.target, q, &lut, bounds)?;
                        }
                        request.measure(frame)
                    })();
                    if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
                        eprintln!("P481 amount {amount} completed in {:?}", started.elapsed());
                    }
                    let _ = tx.send(Msg::Amount { rev, amount, result });
                }
                Req::Harmony(request) if native => {
                    let mut request = *request;
                    let rev = request.rev;
                    let current = || harmony_rev.load(Ordering::Relaxed) == rev
                        && unpack_fit(fit.load(Ordering::Relaxed)) == bounds;
                    if !current() { continue; }
                    let result = (|| {
                        let doc = document.as_mut().ok_or("No photo")?;
                        if !crate::controller::same_edit(&main_state, &request.baseline) {
                            return Err("Stale advice".into());
                        }
                        let q = RenderReq { rev, full: true };
                        if request.verify_baseline {
                            let actual = doc.fit_readback(&mut hybrid, &request.baseline, q, &lut, bounds)?;
                            request.measurement = crate::instruments::measure_harmony(&actual.pixels)
                                .ok_or("could not measure the baseline render")?;
                            request.pixels = actual.pixels;
                        }
                        let source = doc.ungraded(&request.baseline, Some(bounds))?;
                        harmony::solve(&request, &source, None, &lut, current, |state| {
                            doc.fit_readback(&mut hybrid, state, q, &lut, bounds)
                        })
                    })();
                    if current() { let _ = tx.send(Msg::Harmony { rev, result }); }
                }
                Req::Harmony(request) => {
                    let rev = request.rev;
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else {
                        let _ = tx.send(Msg::Harmony { rev, result: Err("no loaded image".into()) });
                        continue;
                    };
                    let current = || harmony_rev.load(Ordering::Relaxed) == rev
                        && unpack_fit(fit.load(Ordering::Relaxed)) == bounds;
                    if !current() { continue; }
                    if !crate::controller::same_edit(&main_state, &request.baseline) {
                        let _ = tx.send(Msg::Harmony { rev, result: Err("stale baseline".into()) });
                        continue;
                    }
                    let mut request = *request;
                    if request.verify_baseline {
                        let actual = hybrid.render(eng, id, &request.baseline, RenderReq { rev, full: true }, &lut, bounds)
                            .and_then(|frame| {
                                let measurement = crate::instruments::measure_harmony(&frame.pixels)
                                    .ok_or("could not measure the baseline render")?;
                                request.pixels = frame.pixels;
                                request.measurement = measurement;
                                Ok(())
                            });
                        if let Err(error) = actual {
                            let _ = tx.send(Msg::Harmony { rev, result: Err(error) });
                            continue;
                        }
                    }
                    let started = Instant::now();
                    let result = (|| {
                        let photo = main_photo.as_ref().ok_or("No Fit checkpoint")?;
                        let source = match photo.grade_input(request.baseline.live_grade()) {
                            Some(input) => input,
                            None => Arc::new(render_at_fit(eng, id, bounds)?),
                        };
                        let gpu = hybrid.advice_gpu()?;
                        harmony::solve(&request, &source, gpu.as_deref(), &lut, current, |state| {
                            hybrid.render(eng, id, state, RenderReq { rev, full: true }, &lut, bounds)
                        })
                    })();
                    if current() {
                        if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
                            eprintln!("P526 solved advice and Amount sweep {:?} in {:?}", request.relationship, started.elapsed());
                        }
                        let _ = tx.send(Msg::Harmony { rev, result });
                    }
                }
                Req::Variants { rev, states } => {
                    if native {
                        let Some(doc) = document.as_mut() else { continue };
                        for (tile, state) in states.iter().enumerate() {
                            if strip_rev.load(Ordering::Relaxed) != rev { break; }
                            let result = doc.fit_readback(&mut hybrid, state, RenderReq { rev, full: true }, &lut, bounds)
                                .map(|frame| VariantFrame { pixels: frame.pixels, hash: frame.hash, photo: Some(frame.photo) });
                            if strip_rev.load(Ordering::Relaxed) != rev { break; }
                            let _ = tx.send(Msg::Variant { rev, tile, result });
                        }
                        continue;
                    }
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else { continue };
                    let mut touched = false;
                    for (tile, state) in states.iter().enumerate() {
                        if strip_rev.load(Ordering::Relaxed) != rev {
                            break;
                        }
                        touched = true;
                        let result = applier.apply(eng, id, state)
                            .and_then(|_| hybrid.render(eng, id, state, RenderReq { rev, full: true }, &lut, bounds))
                            .map(|frame| {
                                eprintln!("variant rev={rev} tile={tile} path={}", frame.info.path.label());
                                VariantFrame { pixels: frame.pixels, hash: frame.hash, photo: Some(frame.photo) }
                            });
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
                Req::Load { raw, initial_harmony, saved_history, .. } if native => {
                    let start = Instant::now();
                    document = None;
                    mixer.open(raw.clone());
                    if !vulkan {
                        mixer.prewarm(&paths.cache);
                    }
                    hybrid.reset_image();
                    let mut early_request = None;
                    let result = (|| {
                        let mut doc = native::Document::open(&raw)?;
                        let saved_history = saved_history.recv().unwrap_or_else(|_| crate::edit_storage::Opened {
                            warning: Some("Edit storage worker stopped".into()), ..Default::default()
                        });
                        let selected = saved_history.history.as_ref().map_or_else(|| doc.baseline.clone(), |h| h.current());
                        let before = saved_history.history.as_ref().map_or_else(|| doc.baseline.clone(), |h| h.initial());
                        let frame_is_before = crate::controller::same_edit(&selected, &before);
                        if let Some(gpu) = gpu.as_mut() {
                            gpu.pipe.clear_presence_inputs();
                        }
                        if let Some(start) = gpu_start.take() {
                            match start.join() {
                                Ok(Ok(prepared)) => gpu = Some(prepared),
                                Ok(Err(error)) => native::log_cpu_fallback("Vulkan startup", &error),
                                Err(_) => native::log_cpu_fallback("Vulkan startup", "GPU preparation panicked"),
                            }
                        }
                        let frame = doc.canvas(&mut hybrid, gpu.as_mut(), &selected, RenderReq { rev: 0, full: true }, &lut, bounds)?;
                        let early_harmony = initial_harmony
                            .filter(|(rev, _)| harmony_rev.load(Ordering::Relaxed) == *rev)
                            .and_then(|(rev, selection)| {
                                use lx_chroma::harmony::ORDER;
                                let measurement = crate::instruments::measure_harmony(&frame.pixels)?;
                                let relationship = if selection == 0 {
                                    measurement.report.best()?.harmony
                                } else {
                                    *ORDER.get(selection - 1)?
                                };
                                let option = ORDER.iter().position(|&candidate| candidate == relationship)?;
                                early_request = Some(HarmonySearch {
                                    rev, relationship, baseline: selected.clone(), measurement: measurement.clone(),
                                    pixels: frame.pixels.clone(), verify_baseline: false,
                                });
                                Some((rev, option, measurement))
                            });
                        mixer.use_source(doc.source.clone());
                        document = Some(doc);
                        main_state = selected.clone();
                        baseline_state = before;
                        before_fit = frame_is_before.then_some(bounds);
                        Ok(Msg::Loaded {
                            state: Box::new(selected), frame_is_before, fit: bounds, frame,
                            init_ms: std::mem::take(&mut startup_ms), load_ms: start.elapsed().as_secs_f64() * 1e3,
                            swapped: String::new(), camera: crate::camera::title(&raw).unwrap_or_else(|| "Unknown camera".into()),
                            early_harmony, saved_history, prefetch_full: true,
                        })
                    })();
                    let _ = tx.send(result.unwrap_or_else(Msg::LoadFailed));
                    if let Some(request) = early_request { pending.push(Req::Harmony(Box::new(request))); }
                }
                Req::Load { raw, initial_harmony, saved_history, requested } => {
                    mixer.open(raw.clone());
                    let mut early_request = None;
                    hybrid.prepare_grade();
                    let t0 = Instant::now();
                    let res = (|| {
                        if engine.is_none() {
                            engine = Some(start_engine().map_err(|e| e.to_string())?);
                        }
                        let init_ms = std::mem::take(&mut startup_ms) + t0.elapsed().as_secs_f64() * 1e3;
                        let eng = engine.as_ref().expect("started engine");
                        let swapped = lx_pipe::swap_report();
                        let t1 = Instant::now();
                        if let Some(previous) = image {
                            applier.apply(eng, previous, &baseline_state)?;
                            main_state = baseline_state.clone();
                        }
                        let imported = Instant::now();
                        let id = eng.load(&raw).map_err(|e| e.to_string())?;
                        let prepared_at = Instant::now();
                        let (mut prepared, baseline) = Applier::prepare(eng, id)?;
                        let saved_history = saved_history.recv().unwrap_or_else(|_| crate::edit_storage::Opened {
                            warning: Some("Edit storage worker stopped".into()), ..Default::default()
                        });
                        let selected = saved_history.history.as_ref().map_or_else(|| baseline.clone(), |h| h.current());
                        let before = saved_history.history.as_ref().map_or_else(|| baseline.clone(), |h| h.initial());
                        let frame_is_before = crate::controller::same_edit(&selected, &before);
                        if !crate::controller::same_edit(&selected, &baseline) {
                            prepared.apply(eng, id, &selected)?;
                        }
                        hybrid.open_image(raw.clone());
                        let fit_at = Instant::now();
                        let trace = std::env::var_os("LX_ADVICE_MODULE_TRACE").is_some();
                        if trace { eng.preview_trace(true).map_err(|error| error.to_string())?; }
                        let frame = hybrid.render_canvas(eng, id, &selected, RenderReq { rev: 0, full: true }, &lut, bounds);
                        if trace { eng.preview_trace(false).map_err(|error| error.to_string())?; }
                        let frame = frame?;
                        if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
                            eprintln!("P522 worker queued={:?} previous={:?} import={:?} prepare={:?} fit={:?} init_ms={init_ms:.2}",
                                t0.duration_since(requested), imported.duration_since(t1),
                                prepared_at.duration_since(imported), fit_at.duration_since(prepared_at), fit_at.elapsed());
                        }
                        main_photo = Some(frame.photo.clone());
                        image = Some(id);
                        applier = prepared;
                        main_state = selected.clone();
                        baseline_state = before;
                        before_fit = frame_is_before.then_some(bounds);
                        // The bridge frame contains the exact displayed pixels. Start
                        // verification immediately, without waiting for presentation or
                        // histogram plots. Zero-copy GPU baselines use the normal path
                        // because they require a separate actual GPU readback.
                        if let Some((rev, selection)) = initial_harmony.filter(|(rev, _)|
                            harmony_rev.load(Ordering::Relaxed) == *rev && !frame.pixels.as_bytes().is_empty()) {
                            if let Some(measurement) = crate::instruments::measure_harmony(&frame.pixels) {
                                use lx_chroma::harmony::ORDER;
                                let relationship = if selection == 0 {
                                    measurement.report.best().map(|fit| fit.harmony)
                                } else {
                                    ORDER.get(selection - 1).copied()
                                };
                                if let Some(relationship) = relationship {
                                    early_request = Some(HarmonySearch {
                                        rev, relationship, baseline: selected.clone(), measurement,
                                        pixels: frame.pixels.clone(), verify_baseline: false,
                                    });
                                }
                            }
                        }
                        let early_harmony = early_request.as_ref().map(|request| (
                            request.rev,
                            lx_chroma::harmony::ORDER.iter().position(|&rel| rel == request.relationship).unwrap(),
                            request.measurement.clone(),
                        ));
                        Ok(Msg::Loaded {
                            state: Box::new(selected),
                            frame_is_before,
                            fit: bounds,
                            frame,
                            init_ms,
                            load_ms: t1.elapsed().as_secs_f64() * 1e3,
                            swapped,
                            camera: crate::camera::title(&raw).unwrap_or_else(|| "Unknown camera".into()),
                            early_harmony,
                            saved_history,
                            prefetch_full: eng.can_prefetch_full(id).unwrap_or(true),
                        })
                    })();
                    let _ = tx.send(res.unwrap_or_else(Msg::LoadFailed));
                    if let Some(request) = early_request {
                        pending.push(Req::Harmony(Box::new(request)));
                    }
                }
                Req::Before => {
                    if native {
                        if let Some(doc) = document.as_mut() {
                            let result = doc.canvas(&mut hybrid, gpu.as_mut(), &baseline_state, RenderReq { rev: 0, full: true }, &lut, bounds);
                            let _ = tx.send(match result {
                                Ok(frame) => { before_fit = Some(bounds); Msg::Before { fit: bounds, frame } }
                                Err(error) => Msg::Failed(error),
                            });
                        }
                        continue;
                    }
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else { continue; };
                    let rendered = applier.apply(eng, id, &baseline_state).and_then(|_| {
                        hybrid.render_canvas(eng, id, &baseline_state, RenderReq { rev: 0, full: true }, &lut, bounds)
                    });
                    let restored = applier.apply(eng, id, &main_state);
                    match restored.and(rendered) {
                        Ok(frame) => {
                            before_fit = Some(bounds);
                            let _ = tx.send(Msg::Before { fit: bounds, frame });
                        }
                        Err(error) => { let _ = tx.send(Msg::Failed(error)); }
                    }
                }
                Req::MaskAi { token, kind, point, consent } => {
                    if mask_ai_job.as_ref().is_some_and(|job| !job.is_finished()) {
                        let _ = tx.send(Msg::MaskAi { token, result: Err("An AI mask is still processing.".into()) });
                        continue;
                    }
                    if let Some(job) = mask_ai_job.take() { let _ = job.join(); }
                    let source = if native {
                        document.as_mut().ok_or_else(|| "Open a photo first".to_string())
                            .and_then(|doc| doc.ungraded(&main_state, None))
                    } else { match (engine.as_ref(), image) {
                        (Some(eng), Some(id)) => eng.render(id, RenderSize::Full).map_err(|e| e.to_string()),
                        _ => Err("Open a photo first".into()),
                    }};
                    let reply = tx.clone();
                    mask_ai_job = Some(thread::spawn(move || {
                        let result = source.and_then(|image| crate::masks::ai::run(&image, kind, point, consent));
                        let _ = reply.send(Msg::MaskAi { token, result });
                    }));
                }
                Req::Loupe { token, state } => {
                    if native {
                        let result = (|| {
                            let core = crate::library_viewport::engine_core().ok_or("No shared GPU device")?;
                            crate::library_viewport::check_shared_device()?;
                            let doc = document.as_mut().ok_or("Open a photo first")?;
                            if std::env::var("LX_GPU").as_deref() != Ok("off")
                                && sharpen::Edit::new(&state).active() && !crate::masks::active(&state.mask_layers)
                                && !crate::masks::has_defringe(&state)
                                && !native_adjustments(&state)
                            {
                                match hybrid.native_sharpened_full(&state, core.clone(), || doc.ungraded(&state, None)) {
                                    Ok(frame) => return Ok(frame),
                                    Err(error) => native::log_cpu_fallback("Loupe sharpening", &error),
                                }
                            }
                            let profile = std::env::var_os("LX_ADVICE_PROFILE").is_some();
                            let started = Instant::now();
                            let photo = doc.develop_full(gpu.as_mut(), &state)?;
                            let rendered = started.elapsed();
                            let texture = crate::loupe::upload(&core, &photo.linear(), &lut)?;
                            if profile {
                                eprintln!(
                                    "Loupe {token} {}x{} render {:?}, upload {:?}",
                                    photo.w, photo.h, rendered, started.elapsed() - rendered,
                                );
                            }
                            Ok((texture, photo))
                        })();
                        let _ = tx.send(Msg::Loupe { token, result });
                        continue;
                    }
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else { continue };
                    // A matching ungraded frame needs no swap or temporary
                    // parameter writes. Queue it before later edits, then
                    // return the Fit worker to the resident grading path.
                    if !native_adjustments(&state)
                        && !crate::masks::active(&state.mask_layers)
                        && !crate::masks::has_defringe(&state)
                        && !sharpen::Edit::new(&state).active()
                        && state.live_grade().is_identity()
                        && crate::controller::same_edit(&main_state, &state)
                    {
                        let started = Instant::now();
                        let profile = std::env::var_os("LX_ADVICE_PROFILE").is_some();
                        if profile {
                            eprintln!("P481 detail {token} queued");
                        }
                        if let Some(job) = detail_job.take() { let _ = job.join(); }
                        let export = eng.enqueue_full(id);
                        let reply = tx.clone();
                        let detail_source = detail_source.clone();
                        detail_job = Some(thread::spawn(move || {
                            let result = (|| {
                                let image = Arc::new(export.map_err(|e| e.to_string())?.recv()
                                    .map_err(|_| "Full export stopped")?.map_err(|e| e.to_string())?);
                                let _ = detail_source.send((id, *state, image.clone()));
                                if profile {
                                    eprintln!("P481 detail {token} exported in {:?}", started.elapsed());
                                }
                                let core = crate::library_viewport::engine_core().ok_or("No shared GPU device")?;
                                let texture = crate::loupe::upload(&core, &image, &EncodeLut::new())?;
                                Ok((texture, Arc::new(PhotoFrame::bridge_shared(image))))
                            })();
                            let _ = reply.send(Msg::Loupe { token, result });
                        }));
                        continue;
                    }
                    let result = (|| {
                        let core = crate::library_viewport::engine_core().ok_or("No shared GPU device")?;
                        crate::library_viewport::check_shared_device()?;
                        if native_adjustments(&state) {
                            let photo = hybrid.native_full(&state)?;
                            let texture = crate::loupe::upload(&core, &photo.linear(), &lut)?;
                            return Ok((texture, photo));
                        }
                        if crate::masks::active(&state.mask_layers) || crate::masks::has_defringe(&state) {
                            applier.apply(eng, id, &state)?;
                            let result = render_local_full(eng, id, &state);
                            applier.apply(eng, id, &main_state)?;
                            let image = result?;
                            let texture = crate::loupe::upload(&core, &image, &lut)?;
                            return Ok((texture, Arc::new(PhotoFrame::bridge(image))));
                        }
                        if sharpen::Edit::new(&state).active() {
                            applier.apply(eng, id, &state)?;
                            let result = hybrid.render_sharpened_full(eng, id, &state, core);
                            applier.apply(eng, id, &main_state)?;
                            return result;
                        }
                        let result = applier.apply(eng, id, &state).and_then(|_| {
                            hybrid::render_graded_with(eng, &state, || {
                                eng.render(id, RenderSize::Full).map_err(|e| e.to_string())
                            })
                        });
                        applier.apply(eng, id, &main_state)?;
                        let image = result?;
                        let texture = crate::loupe::upload(&core, &image, &lut)?;
                        Ok((texture, Arc::new(PhotoFrame::bridge(image))))
                    })();
                    let _ = tx.send(Msg::Loupe { token, result });
                }
                Req::MixerAuto(request) => {
                    if request.is_current() {
                        let (w, h) = unpack_fit(fit.load(Ordering::Relaxed));
                        let result = mixer.solve(&request, [w, h]);
                        if request.is_current() {
                            let _ = tx.send(Msg::MixerAuto { rev: request.rev, result });
                        }
                    }
                }
                Req::Render(q, state) => {
                    if Some(q) != newest {
                        continue; // cancelled above
                    }
                    if native {
                        let Some(doc) = document.as_mut() else { continue };
                        let result = (|| {
                            if before_fit.is_some_and(|cached| cached != bounds) {
                                let frame = doc.canvas(&mut hybrid, gpu.as_mut(), &baseline_state, q, &lut, bounds)?;
                                before_fit = Some(bounds);
                                let _ = tx.send(Msg::Before { fit: bounds, frame });
                            }
                            doc.canvas(&mut hybrid, gpu.as_mut(), &state, q, &lut, bounds)
                        })();
                        let _ = tx.send(match result {
                            Ok(frame) => { main_state = *state; Msg::Frame(frame) }
                            Err(error) => Msg::RenderFailed { rev: q.rev, error },
                        });
                        continue;
                    }
                    let (Some(eng), Some(id)) = (engine.as_ref(), image) else { continue };
                    let res = (|| {
                        if before_fit.is_some_and(|cached| cached != bounds) {
                            applier.apply(eng, id, &baseline_state)?;
                            let frame = hybrid.render_canvas(eng, id, &baseline_state, q, &lut, bounds)?;
                            before_fit = Some(bounds);
                            let _ = tx.send(Msg::Before { fit: bounds, frame });
                        }
                        applier.apply(eng, id, &state)?;
                        hybrid.render_canvas(eng, id, &state, q, &lut, bounds)
                    })();
                    if let Ok(frame) = &res {
                        main_photo = Some(frame.photo.clone());
                        main_state = *state;
                    }
                    let _ = tx.send(match res {
                        Ok(f) => Msg::Frame(f),
                        Err(error) => Msg::RenderFailed { rev: q.rev, error },
                    });
                }
            }
        }
        if let Some((revision, frame, layers)) = thumbnail_request {
            let thumbnails = mask_thumbnails.render(frame.mask_guide(), &layers, frame.mask_coverage.as_ref(), &lut);
            let _ = tx.send(Msg::MaskThumbnails { revision, thumbnails });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_uses_the_develop_amount_and_preserves_v1_stock_pixels() {
        use crate::export::{OutputProfile, Settings};
        use lx_semantic::sharpening::Control;

        if crate::test_support::run_isolated() {
            return;
        }
        let scratch = crate::test_support::scratch("export-develop-sharpening-");
        let chart = scratch.path().join("chart.png");
        image::RgbImage::from_fn(96, 64, |x, y| {
            let grey = if (x + y) % 7 < 3 { 75 } else { 150 };
            image::Rgb([grey, grey, grey])
        })
        .save(&chart)
        .unwrap();
        let engine = Engine::start(
            crate::default_paths().runtime,
            scratch.path().join("config"),
            scratch.path().join("cache"),
        )
        .unwrap();
        let id = engine.load(&chart).unwrap();
        let (_, current) = Applier::prepare(&engine, id).unwrap();
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&current.encode_edit(None).unwrap()).unwrap();
        legacy["format"] = "luminexis.semantic-edit.v1".into();
        legacy.as_object_mut().unwrap().remove("sharpening");
        let legacy =
            SemanticState::decode_edit(&serde_json::to_vec(&legacy).unwrap(), None).unwrap();
        let settings = Settings { profile: OutputProfile::Rec2020, ..Settings::default() };
        let bits = |image: ImageF32| image.data.into_iter().map(f32::to_bits).collect::<Vec<_>>();
        let render = |state| {
            bits(render_saved_frame(&engine, chart.clone(), state, &settings).unwrap().0)
        };
        let stock = bits(crate::export::render_export(
            &engine, id, Default::default(), &settings,
        ).unwrap().0);
        assert_eq!(render(Some(&legacy)), stock);
        // Owner decision, 2026-12-21 (P6-16).
        assert_eq!(current.sharpening().get(Control::Amount), 40.0);
        let new = render(None);
        assert_eq!(render(Some(&current)), new);
        assert_ne!(new, stock);
    }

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
        let scratch = crate::test_support::scratch("mapper-chain-");
        let data = scratch.path();
        paths.config = data.join("config");
        paths.cache = data.join("cache");
        let engine = Engine::start(paths.runtime, paths.config, paths.cache).unwrap();
        let original = std::path::Path::new(crate::DEFAULT_RAW);
        let before = lx_library::hash_file(original).unwrap();
        let copy = data.join(original.file_name().unwrap());
        crate::test_support::io_retry(|| std::fs::copy(original, &copy)).unwrap();
        let id = engine.load(&copy).unwrap();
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
        assert_eq!(lx_library::hash_file(original).unwrap(), before);
        assert_eq!(lx_library::hash_file(&copy).unwrap(), before);
    }
}

#[cfg(test)]
mod calibration;

#[cfg(test)]
mod advice_audit;
