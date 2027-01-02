//! The engine worker owns the selected renderer and its document state.
//! Rendering runs off the UI thread. Queued renders are coalesced to the newest.
//! An in-flight walk gives way between stages when a newer revision arrives.

use crate::display::{encode_rgba8, EncodeLut};
use crate::photo::{luma, tone_control};
use crate::revision::{coalesce, RenderReq};
use lx_core::ImageF32;
use lx_semantic::mixer::{has_colour, range_response, sample_ucs};
use lx_semantic::{ControlId, RenderingCharacter, SemanticState};
use lx_semantic::masks::{AiKind, Raster};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

mod hybrid;
pub(crate) mod geometry;
pub mod perspective;

pub(crate) fn pick_registration(
    source: &lx_pipe::raw_input::RawSource, state: &SemanticState,
) -> Result<crate::masks::native::Registration, String> {
    let mut history = source.history(Default::default()).map_err(|e| e.to_string())?;
    let (mut applier, _) = Applier::prepare_history(&mut history)?;
    profiles::Resolver::default().attach(source, &mut history, state);
    applier.apply_history(&mut history, state)?;
    geometry::apply(source, &mut history, state.geometry())?;
    crate::masks::native::Registration::new(source, &history)
}

mod mask_fit;
mod mask_thumbnails;
mod sharpen;
mod harmony;
mod mixer;
pub(crate) mod profiles;
mod native;

/// Headless comparison using the same document and analysis path as the button.
#[doc(hidden)]
pub fn light_auto_pair(
    path: &std::path::Path, edit: Option<&SemanticState>,
) -> Result<(LightAuto, ImageF32, ImageF32), String> {
    let mut doc = native::Document::open(path)?;
    let mut state = doc.auto_base(edit.unwrap_or(&doc.baseline));
    let before = doc.auto_image(&state)?;
    let auto = crate::light_auto::solve(&state, |st| doc.auto_image(st), || false)?;
    auto.apply(&mut state);
    Ok((auto, before, doc.auto_image(&state)?))
}

mod native_gpu;
mod overview;
pub(crate) use overview::{Overview, OverviewFrame};
mod recycle;
pub use mixer::Request as MixerAutoReq;
pub use crate::auto_wb::AutoWbResult;
pub use crate::light_auto::LightAuto;
use hybrid::Hybrid;
pub use hybrid::PhotoFrame;
pub use mask_thumbnails::{MaskThumbnails, Thumbnail as MaskThumbnail};

#[derive(Clone)]
pub struct AutoWbReq {
    pub rev: u64,
    pub photo: u64,
    pub path: Option<std::path::PathBuf>,
    pub current: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub geometry: lx_semantic::geometry::Edit,
}

impl AutoWbReq {
    fn is_current(&self) -> bool {
        self.rev == self.current.load(std::sync::atomic::Ordering::Relaxed)
    }
}

#[derive(Clone)]
pub struct LightAutoReq {
    pub rev: u64,
    pub photo: u64,
    pub current: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub state: SemanticState,
}

impl LightAutoReq {
    fn is_current(&self) -> bool {
        self.rev == self.current.load(std::sync::atomic::Ordering::Relaxed)
    }
}
pub mod pipeline_probe;
#[cfg(test)]
mod native_coverage;
#[cfg(test)]
mod p827_mask_export;
#[cfg(test)]
mod p837_export_gpu;
#[cfg(test)]
use harmony::scaled_target;
pub use harmony::{AmountRequest, HarmonySearch, MIN_HARMONY_GAIN, VerifiedHarmony};

pub const FIT: u32 = 1600;

// Prepare destination-specific defaults through the Native document path.
pub(crate) fn native_edit_root(path: &std::path::Path) -> Result<SemanticState, String> {
    native::Document::open(path).map(|document| document.baseline)
}

pub(crate) fn jpeg_bench_plan(
    path: &std::path::Path, xmp: &std::path::Path,
) -> crate::export::Result<()> {
    use lx_pipe::raw_input::RawPixels;
    use sha2::{Digest, Sha256};
    let source = open_source(path)?;
    let RawPixels::MosaicU16(raw) = &source.input.pixels else {
        return Err("JPEG benchmark requires an unsigned 16-bit RAW mosaic".into());
    };
    let mut history = source.history(Default::default())?;
    let (mut applier, state) = Applier::prepare_history(&mut history)?;
    applier.apply_history(&mut history, &state)?;
    // Develop's native capture sharpening is separate from the darktable
    // demosaic option. This plan is for the sharpening-off comparison.
    history.add_module("demosaic")?;
    history.set_param("demosaic", "cs_enabled", 0.0)?;
    for entry in history.order().entries().to_vec() {
        if entry.priority == 0 && history.effective(&entry)?.enabled {
            history.add_module(&entry.operation)?;
        }
    }
    std::fs::write(xmp, lx_history::write_export_xmp(&history))?;
    println!("P863_RAW\t{}\t{}\t{:x}", source.input.width, source.input.height,
        Sha256::digest(bytemuck::cast_slice(raw)));
    Ok(())
}

/// Library tiles render on the thumbnail thread so a filmstrip refresh cannot
/// stall Develop or Export on the engine worker.
pub(crate) fn library_thumbnail(
    path: &std::path::Path, edge: u32,
) -> lx_library::Result<image::DynamicImage> {
    let mut doc = native::Document::open(path)?;
    let frame = doc.ungraded(&doc.baseline.clone(), Some((edge, edge)))?;
    lx_library::preview_from_linear_rec2020(frame.w, frame.h, &frame.data)
}

pub(crate) fn open_source(path: &std::path::Path) -> Result<lx_pipe::raw_input::RawSource, String> {
    native::open_source(path)
}

/// Called on the print thread. The sheet consumes full-size linear Rec.2020.
pub(crate) fn print_frame(path: &std::path::Path, state: Option<&SemanticState>)
    -> crate::export::Result<ImageF32> {
    let settings = crate::export::Settings {
        profile: crate::export::OutputProfile::Rec2020, ..Default::default()
    };
    native::Document::export(path, state, &settings).map(|(frame,_)| frame)
}

pub(crate) fn edited_thumbnail(
    path: &std::path::Path, edge: u32, state: &SemanticState, cancel: &Arc<std::sync::atomic::AtomicBool>,
) -> lx_library::Result<image::RgbaImage> {
    let mut doc = native::Document::open(path)?;
    doc.require_ai(state, cancel)?;
    let mut resolved = state.clone();
    crate::auto_wb::resolve(&doc.source, &mut resolved);
    let lut = EncodeLut::new();
    let frame = doc.frame(&resolved, RenderReq { rev: 0, full: true }, &lut, (edge, edge))?;
    image::RgbaImage::from_raw(frame.px.0, frame.px.1, frame.pixels.as_bytes().to_vec())
        .ok_or_else(|| "Invalid edited thumbnail".into())
}

fn native_adjustments(state: &SemanticState) -> bool {
    state.geometry().changes_pixels()
        || lx_semantic::presence::active(state)
        || crate::masks::native::needed(&state.mask_layers)
}

/// A view can be published as a rectangle even when a global filter needs
/// the whole image. The RAW planner separately checks the processing halo.
pub(crate) fn detail_region_eligible(state: &SemanticState) -> bool {
    // Supported overlays consume the published rectangle even when
    // Clarity or Dehaze needs a global input.
    !crate::masks::native::needed(&state.mask_layers)
        && (!crate::masks::active(&state.mask_layers) || crate::masks::window_supported(&state.mask_layers))
        && (!crate::masks::has_defringe(state) || (state.mask_layers.is_empty()
            && !lx_semantic::presence::active(state)))
}

/// What a view at or above 100 % may ask for. While a slider moves, Defringe
/// publishes its visible part after Dehaze and the other Presence sliders too.
/// The exact picture of those edits is the whole photo.
pub(crate) fn detail_view_eligible(state: &SemanticState, live: bool) -> bool {
    detail_region_eligible(state)
        || (live && state.defringe().active() && state.mask_layers.is_empty())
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
    // Before the Develop canvas is laid out (first start, or while another workspace is
    // shown) its size is a placeholder. Never render a photo into a few pixels: keep the
    // default Fit until the canvas has a real size, which triggers its own re-render.
    if width < MIN_CANVAS_PX || height < MIN_CANVAS_PX {
        return (FIT, FIT);
    }
    (width.round() as u32, height.round() as u32)
}

const MIN_CANVAS_PX: f32 = 32.0;

#[test]
fn lx_fit_px_explicitly_overrides_the_viewport() {
    assert_eq!(fit_bounds(1536.0, 814.0, None), (1536, 814));
    assert_eq!(fit_bounds(1536.0, 814.0, Some("1600")), (1600, 1600));
    // A canvas that has not been laid out yet keeps the default Fit.
    assert_eq!(fit_bounds(1.0, 1.0, None), (FIT, FIT));
    assert_eq!(fit_bounds(1536.0, 20.0, None), (FIT, FIT));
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

/// What the worker should render for Zoom or Loupe.
///
/// Zoom is described by the view itself (centre, screen pixels per photo pixel,
/// stage size), not by the laid-out photo rectangle: the first zoom happens
/// before any full-resolution frame has told the UI the photo size, and the
/// region must still be exact. The worker clamps it to the photo and reports the
/// region it actually rendered, so the UI crops by the returned numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetailView {
    /// Loupe centre in normalized oriented coordinates. `None` for Zoom.
    pub loupe: Option<[f32; 2]>,
    /// Zoom centre in normalized oriented coordinates.
    pub center: [f32; 2],
    /// Screen pixels per photo pixel.
    pub scale: f32,
    /// Stage size in physical pixels.
    pub stage: [f32; 2],
    /// Zooming, not editing: render below 100 % larger than shown, so the next
    /// wheel steps shrink real pixels instead of rendering again.
    pub zooming: bool,
    /// A control is being dragged. The picture after it is asked for again.
    pub live: bool,
}

/// The region a [`DetailView`] render covered, in normalized oriented
/// coordinates, and the pixels it produced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetailRegion {
    pub norm: [f32; 4],
    pub visible: [f32; 4],
    pub extent: [u32; 2],
    /// Whole photo rendered with these physical Fit bounds. None for a 1:1 crop.
    pub scaled: Option<[u32; 2]>,
    /// Clarity read an estimate of the Mixer far outside this region.
    /// Good enough for a moving slider, not for the picture that stays.
    pub estimated: bool,
}

impl DetailRegion {
    /// True when this render already holds every pixel `visible` needs.
    pub fn contains(&self, visible: [f32; 4]) -> bool {
        let [x, y, w, h] = self.norm;
        let [vx, vy, vw, vh] = visible;
        let eps = 2.0 * f32::EPSILON;
        vx >= x - eps && vy >= y - eps
            && vx + vw <= x + w + eps && vy + vh <= y + h + eps
    }
}

/// Fraction of the visible extent added on each side for Zoom, so a small pan
/// crops the resident texture instead of running the graph again.
pub const DETAIL_MARGIN: f32 = 0.25;
/// Loupe radius in normalized oriented coordinates.
pub const LOUPE_RADIUS: f32 = 0.08;
/// Loupe render size in pixels.
pub const LOUPE_PIXELS: u32 = 256;

impl DetailView {
    pub fn bounds(self, extent: [u32; 2]) -> Option<[u32; 2]> {
        (self.loupe.is_none() && self.scale > 0.0 && self.scale < 1.0)
            .then(|| extent.map(|n| (n as f32 * self.scale).round().max(1.) as u32))
    }

    /// The bounds to render for this view: `bounds`, or larger while zooming.
    pub fn render_bounds(self, extent: [u32; 2]) -> Option<[u32; 2]> {
        const HEADROOM: f32 = 1.5;
        let scale = if self.zooming && self.scale * HEADROOM < 0.8 { self.scale * HEADROOM } else { self.scale };
        Self { scale, ..self }.bounds(extent)
    }

    /// The photo region this view shows, in normalized oriented coordinates.
    /// `full` is the processed photo extent in pixels, which only the worker
    /// knows before the first full-resolution frame exists.
    pub fn visible(&self, full: [f32; 2]) -> [f32; 4] {
        if let Some([cx, cy]) = self.loupe {
            let mut rect = [0.0; 4];
            for (axis, center) in [cx, cy].into_iter().enumerate() {
                let half = (self.stage[axis] * 0.5 + 2.0) / full[axis].max(1.0);
                rect[axis] = (center - half).max(0.0);
                rect[axis + 2] = (center + half).min(1.0) - rect[axis];
            }
            return rect;
        }
        let w = (self.stage[0] / self.scale.max(1e-4) / full[0].max(1.0)).clamp(1e-4, 1.0);
        let h = (self.stage[1] / self.scale.max(1e-4) / full[1].max(1.0)).clamp(1e-4, 1.0);
        let x = (self.center[0] - w * 0.5).clamp(0.0, (1.0 - w).max(0.0));
        let y = (self.center[1] - h * 0.5).clamp(0.0, (1.0 - h).max(0.0));
        [x, y, w, h]
    }
}

/// The picture as it enters the Tone Curve, for the panel.
pub struct CurveInput {
    pub bins: [[u32; 256]; 3],
    /// Oklab lightness, the axis of the two colour curves.
    pub light: [u32; 256],
    pub image: Arc<ImageF32>,
}

impl CurveInput {
    pub fn new(image: Arc<ImageF32>) -> Self {
        let mut light = [0; 256];
        for px in image.data.chunks_exact(4) {
            let l = lx_chroma::colour::linear_rec2020_to_oklab([px[0], px[1], px[2]])[0];
            light[(l.clamp(0., 1.) * 255.).round() as usize] += 1;
        }
        Self { bins: lx_grade::curve::histogram(&image.data), light, image }
    }
}

pub enum Req {
    OverviewSeed(std::sync::Weak<lx_pipe::raw_input::RawSource>, Sender<Box<lx_pipe::raw_prefix::StockCache>>),
    ReleaseAiSpare(Sender<()>),
    CurveInput(Box<LightAutoReq>),
    PrepareGrade(PreparedGrade),
    Load { raw: PathBuf, initial_harmony: Option<(u64, usize)>, saved_history: Receiver<crate::edit_storage::Opened>, requested: Instant },
    LibraryThumbnail { path: PathBuf, edge: u32, reply: Sender<lx_library::Result<image::DynamicImage>> },
    EditedThumbnail { path: PathBuf, edge: u32, state: Box<SemanticState>, reply: Sender<lx_library::Result<image::RgbaImage>> },
    ExportFrame { path: PathBuf, state: Option<Box<SemanticState>>, settings: Box<crate::export::Settings>, reply: Sender<crate::export::Result<(ImageF32, Vec<u8>)>> },
    /// `ExportFrame` for the encoder, which can take 8-bit rows for a JPEG.
    ExportFile { path: PathBuf, cancel: Arc<std::sync::atomic::AtomicBool>, state: Option<Box<SemanticState>>, settings: Box<crate::export::Settings>, reply: Sender<crate::export::Result<(crate::export::Picture, Vec<u8>)>> },
    /// The batch has no more frames to render, only files to encode.
    ReleaseExport,
    SlideshowFrame(Box<crate::slideshow::RenderRequest>),
    /// A render of an absolute semantic state (never a delta).
    Render(RenderReq, Box<SemanticState>),
    Before,
    Loupe { token: u64, state: Box<SemanticState>, view: Option<DetailView> },
    MaskAi { token: u64, kind: AiKind, point: Option<[f32; 2]>, consent: Option<String> },
    MaskThumbnails { revision: u64, frame: Arc<PhotoFrame>, layers: Vec<lx_semantic::masks::Layer> },
    Variants { rev: u64, states: Vec<SemanticState> },
    Harmony(Box<HarmonySearch>),
    MixerAuto(Box<MixerAutoReq>),
    AutoWb(Box<AutoWbReq>),
    Perspective(Box<LightAutoReq>, perspective::Action),
    /// Look for straight lines ahead of the automatic buttons.
    PerspectiveLines(Box<LightAutoReq>),
    Spots(u64, Arc<AtomicU64>, Arc<PhotoFrame>, f32, [f32;4]),
    Repair(Box<LightAutoReq>, lx_semantic::retouch::Patch),
    LightAuto(Box<LightAutoReq>),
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
    /// Render fingerprint. Resident native frames hash the packed device display.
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
    /// Display pixels copied to the host for presentation.
    pub readback_bytes: u64,
    pub hash_readback_bytes: u64,
    pub linear_snapshot_bytes: u64,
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
    AiMissing(std::sync::Weak<lx_pipe::raw_input::RawSource>, u8),
    CurveInput { rev: u64, photo: u64, result: Result<Box<CurveInput>, String> },
    /// The first frame already uses the selected saved state when there is one.
    /// `swapped`: the ops `lx-pipe` installed, for the latency header line.
    Loaded { ai_pending: bool, sensor: std::sync::Weak<lx_pipe::raw_input::RawSource>, state: Box<SemanticState>, frame_is_before: bool, fit: FitBounds, frame: Frame, init_ms: f64, load_ms: f64, swapped: String, camera: String, metadata: Box<lx_history::ImageMetadata>, format: f32, menu: Box<lx_semantic::WbMenu>, early_harmony: Option<(u64, usize, crate::instruments::HarmonyMeasurement)>, saved_history: crate::edit_storage::Opened, prefetch_full: bool, detail_extent: Option<FitBounds> },
    LoadFailed(String),
    Loupe { token: u64, result: Result<(slint::wgpu_30::wgpu::Texture, Arc<PhotoFrame>, Option<crate::worker::DetailRegion>), String> },
    MaskAi { token: u64, result: Result<Raster, String> },
    MaskThumbnails { revision: u64, thumbnails: MaskThumbnails },
    Frame(Frame),
    Before { fit: FitBounds, frame: Frame },
    Variant { rev: u64, tile: usize, result: Result<VariantFrame, String> },
    Amount { rev: u64, amount: i32, result: Result<VerifiedHarmony, String> },
    Harmony { rev: u64, result: Result<Option<VerifiedHarmony>, String> },
    MixerAuto { rev: u64, result: Result<Option<crate::mixer_auto::MixerAutoResult>, String> },
    AutoWb { rev: u64, photo: u64, result: Result<AutoWbResult, String> },
    Perspective(Box<LightAutoReq>, perspective::Action, Option<lx_semantic::geometry::Edit>),
    Spots(u64, SharedPixelBuffer<Rgba8Pixel>, [f32;4]),
    Repair(Box<LightAutoReq>, Result<Box<SemanticState>, String>),
    LightAuto { rev: u64, photo: u64, result: Result<LightAuto, String> },
    ToneMask { rev: u64, pixels: SharedPixelBuffer<Rgba8Pixel>, texture: Option<slint::wgpu_30::wgpu::Texture> },
    ColourMask { rev: u64, pixels: SharedPixelBuffer<Rgba8Pixel>, texture: Option<slint::wgpu_30::wgpu::Texture> },
    Cancelled(Vec<u64>),
    RenderFailed { rev: u64, error: String },
    Failed(String),
}

/// Convert the pipeline's plain camera menu into the semantic menu.
///
/// The preset rows and the daylight gains come from the decoder (see `lx_pipe::wb_menu`); this is the seam where
/// they become the semantic preset type.
pub fn wb_menu_for(data: &lx_pipe::wb_menu::WbMenuData) -> lx_semantic::WbMenu {
    let rows = data
        .rows
        .iter()
        .map(|row| lx_semantic::WbRow {
            name: row.name.clone(),
            label: row.label.clone(),
            default_tuning: row.default_tuning,
            tunings: row
                .tunings
                .iter()
                .map(|tuning| lx_semantic::WbTuning {
                    tuning: tuning.tuning,
                    gains: tuning.gains,
                    xy: tuning.xy,
                })
                .collect(),
        })
        .collect();
    lx_semantic::WbMenu::from_rows(rows, data.reference)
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
    pub(crate) edits: lx_pipe::cancel::Generation,
    pub(crate) commits: lx_pipe::cancel::Generation,
    pub(crate) detail: lx_pipe::cancel::Generation,
    native: bool,
    pub(crate) cpu_only: bool,
    fit: Arc<AtomicU64>,
    join: Option<JoinHandle<()>>,
}

impl Worker {
    pub const DEFAULT_ENGINE: &str = "native";

    pub fn spawn(paths: Paths) -> Self {
        // The app renders on the Native GPU graph by default; LX_PIPELINE=native-cpu or LX_GPU=off
        // forces the Native CPU path, and a missing or failing GPU falls back to it.
        let vulkan = std::env::var("LX_PIPELINE").as_deref() != Ok("native-cpu");
        Self::spawn_with_vulkan(paths, vulkan)
    }

    /// Allow tests to select the Native Vulkan device independently of the GUI.
    pub fn spawn_offscreen(paths: Paths) -> Self {
        let vulkan = std::env::var("LX_TEST_RENDER_ENGINE").as_deref() == Ok("native-vulkan");
        Self::spawn_with_vulkan(paths, vulkan)
    }

    fn spawn_with_vulkan(paths: Paths, vulkan: bool) -> Self {
        let vulkan = vulkan && std::env::var("LX_GPU").as_deref() != Ok("off");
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
        let edits = lx_pipe::cancel::Generation::default();
        let commits = lx_pipe::cancel::Generation::default();
        let detail = lx_pipe::cancel::Generation::default();
        let join = thread::Builder::new()
            .name("lx-app-worker".into())
            .spawn({
                let (edit, commit, loupe) = (edits.clone(), commits.clone(), detail.clone());
                move || run(paths, vulkan, wrx, wtx, edit, commit, loupe, worker_rev, range, advice, worker_fit)
            })
            .expect("spawn worker");
        Self { tx, rx, strip_rev, range_rev, harmony_rev, edits, commits, detail, native: true, cpu_only: !vulkan, fit, join: Some(join) }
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
                let _ = crate::library_viewport::catch_shared_gpu(|| {
                    let cache = crate::pipeline_cache::Cache::open(&core);
                    core.pipeline_cache = cache.as_ref().map(|cache| cache.gpu.clone());
                    crate::loupe::prepare_renderers(core);
                    if let Some(cache) = cache { cache.save(); }
                });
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

fn discard_worker_gpu(
    gpu: &mut Option<native_gpu::PreparedGpu>,
    hybrid: &mut Hybrid,
    document: &mut Option<native::Document>,
    mask_thumbnails: &mut mask_thumbnails::Thumbnails,
    reason: &str,
) {
    eprintln!("Discarding worker GPU caches: {reason}");
    *gpu = None;
    hybrid.abandon_gpu(reason);
    if let Some(doc) = document.as_mut() {
        doc.abandon_gpu();
    }
    mask_thumbnails.abandon_gpu();
}

thread_local! {
    static CPU_REPLAY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn cpu_replay() -> bool { CPU_REPLAY.get() }

#[derive(Clone, Debug, PartialEq)]
enum Picture {
    Fit(FitBounds),
    Detail(Option<([f32; 2], f32, bool)>),
    Export(PathBuf, crate::export::Size, bool),
    Thumbnails(u32, u32),
    Other,
}

#[derive(Default)]
struct Recovery {
    // Pictures that did not fit in graphics memory, at most one of each kind.
    // Fit and detail take turns in a zoomed drag: one must not unblock the other.
    blocked: Vec<Picture>,
    // The healthy pipe while a blocked picture renders on the CPU.
    parked: Option<native_gpu::PreparedGpu>,
    rebuild: Option<lx_pipe::gpu::Core>,
    permanent: bool,
    resume: bool,
}

impl Recovery {
    // A wheel preview and the settled crop alternate at the same scale.
    // Remember a failed allocation separately for each of those routes.
    fn same_route(a: &Picture, b: &Picture) -> bool {
        match (a, b) {
            (Picture::Detail(Some((_, _, x))), Picture::Detail(Some((_, _, y)))) => x == y,
            _ => std::mem::discriminant(a) == std::mem::discriminant(b),
        }
    }

    fn cpu(&mut self, picture: &Picture) -> bool {
        self.blocked.retain(|p| p == picture || !Self::same_route(p, picture));
        self.permanent || self.blocked.contains(picture)
    }

    fn block(&mut self, picture: &Picture) {
        self.blocked.retain(|p| !Self::same_route(p, picture));
        self.blocked.push(picture.clone());
    }
}

// Presentation can still require a texture after CPU processing. If even
// that fails, keep the previous frame instead of publishing invalid pixels.
trait FailedJob {
    fn failed() -> Self;
}
impl<T, E: From<String>> FailedJob for Result<T, E> {
    fn failed() -> Self { Err("GPU presentation failed after CPU replay".to_owned().into()) }
}
impl<T> FailedJob for Option<T> {
    fn failed() -> Self { None }
}
impl FailedJob for mask_thumbnails::MaskThumbnails {
    fn failed() -> Self { Self { images: Vec::new(), planes: Vec::new() } }
}

// Retry from a fresh graph. Never reuse a checkpoint or half-encoded
// command stream after unwinding. Keep the device and compiled cache.
macro_rules! gpu_job {
    ($recovery:ident, $picture:expr, $gpu:ident, $hybrid:ident, $document:ident, $mask_thumbnails:ident, $body:expr) => {{
        use lx_pipe::gpu::allocation::{attempt, Failure};
        let picture = &$picture;
        if !$recovery.permanent && let Err(loss) = crate::library_viewport::check_shared_device() {
            discard_worker_gpu(&mut $gpu, &mut $hybrid, &mut $document, &mut $mask_thumbnails, &loss);
            crate::export::discard_export_pipe();
            $recovery.rebuild = None;
            $recovery.parked = None;
            $recovery.permanent = true;
        }
        let mut cpu = $recovery.cpu(picture);
        if cpu && !$recovery.permanent && !$recovery.resume {
            $recovery.resume = true;
            // Keep the pipe and its shaders. Rebuilding them at every turn of a
            // zoomed drag would cost more than the picture.
            if let Some(mut prepared) = $gpu.take() {
                prepared.pipe.drop_idle_buffers();
                $recovery.parked = Some(prepared);
            }
            if let Some(doc) = $document.as_mut() {
                doc.abandon_gpu();
            }
            $hybrid.abandon_gpu("CPU replay");
            $mask_thumbnails.abandon_gpu();
        }
        if !cpu && $recovery.resume {
            $hybrid.retry_gpu();
            if let Some(prepared) = $recovery.parked.take() {
                $gpu = Some(prepared);
            }
            $recovery.resume = false;
        }
        let mut previous = None;
        loop {
            CPU_REPLAY.set(cpu);
            let outcome = attempt(|| {
                if !cpu && let Some(core) = &$recovery.rebuild {
                    match native_gpu::PreparedGpu::rebuild(core.clone()) {
                        Ok(prepared) => {
                            $gpu = Some(prepared);
                            $recovery.rebuild = None;
                        }
                        Err(error) => native::log_cpu_fallback("GPU restart", &error),
                    }
                }
                $body
            });
            CPU_REPLAY.set(false);
            let failure = match outcome {
                Ok(Ok(value)) => break value,
                Ok(Err(failure)) => failure,
                Err(payload) => {
                    let _ = crate::library_viewport::poll_shared_device();
                    if crate::library_viewport::check_shared_device().is_ok() {
                        std::panic::resume_unwind(payload);
                    }
                    Failure::Other
                }
            };
            let loss = crate::library_viewport::check_shared_device().err();
            if cpu {
                eprintln!("GPU presentation failed after CPU replay: {failure:?}");
                break FailedJob::failed();
            }
            if let Some(prepared) = $gpu.as_mut() {
                $recovery.rebuild = Some(prepared.pipe.core().clone());
                if loss.is_none() {
                    prepared.pipe.drop_idle_buffers();
                }
            }
            crate::export::discard_export_pipe();
            let reason = loss.as_deref().unwrap_or(match failure {
                Failure::Memory => "out of graphics memory",
                Failure::Other => "GPU validation or submission error",
            });
            discard_worker_gpu(&mut $gpu, &mut $hybrid, &mut $document, &mut $mask_thumbnails, reason);
            if loss.is_none() && let Some(core) = &$recovery.rebuild {
                // Only the failure path waits for retired buffers.
                let _ = core.device.poll(slint::wgpu_30::wgpu::PollType::Wait {
                    submission_index: None, timeout: Some(Duration::from_secs(5)),
                });
            }
            if loss.is_some() || crate::library_viewport::check_shared_device().is_err()
                || (failure == Failure::Other && previous == Some(failure))
            {
                $recovery.permanent = true;
                $recovery.rebuild = None;
                eprintln!("GPU disabled for this worker: {reason}");
                cpu = true;
            } else if previous.is_some() {
                $recovery.resume = true;
                eprintln!("{reason}: using CPU for {picture:?}");
                if *picture != Picture::Other {
                    $recovery.block(picture);
                }
                cpu = true;
            } else {
                eprintln!("{reason}: cleared GPU caches, retrying {picture:?} once");
                previous = Some(failure);
                $hybrid.retry_gpu();
            }
        }
    }};
}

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
fn render_pipe(engine: &lx_dtbridge::Engine, id: lx_dtbridge::ImageId) -> Result<ImageF32, String> {
    engine.preview_render(id, lx_dtbridge::RenderSize::Fit(fit_px(), fit_px())).map_err(|e| e.to_string())
}

#[cfg(test)]
fn render_at_fit(engine: &lx_dtbridge::Engine, id: lx_dtbridge::ImageId, fit: FitBounds) -> Result<ImageF32, String> {
    engine.preview_render(id, lx_dtbridge::RenderSize::Fit(fit.0, fit.1)).map_err(|e| e.to_string())
}

/// Fingerprint of a rendered frame. Bands are fixed so the value is identical at
/// any thread count (LX_THREADS, 1 or 8), and the scan runs in parallel because a
/// 4K frame is 46 M floats and the serial chain cost 40–70 ms per presented frame.
fn fnv(data: &[f32]) -> u64 {
    const BAND: usize = 1 << 15;
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let hash_band = |band: &[f32]| {
        let mut h = OFFSET;
        for v in band {
            h = (h ^ u64::from(v.to_bits())).wrapping_mul(PRIME);
        }
        h
    };
    let bands = data.len().div_ceil(BAND);
    let mut h = OFFSET;
    if bands <= 1 {
        h = hash_band(data);
    } else {
        for band in lx_par::par_map_index(bands, 8, |i| hash_band(&data[i * BAND..((i + 1) * BAND).min(data.len())])) {
            h = (h ^ band).wrapping_mul(PRIME);
        }
    }
    (h ^ data.len() as u64).wrapping_mul(PRIME)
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

const ADDED_MODULES: [&str; 9] = [
    "hotpixels", "cacorrect", "cacorrectrgb",
    "exposure", "channelmixerrgb", "toneequal", "colorbalancergb", "colorequal", "shadhi",
];

/// The user exposure as Structure sees it: what it multiplies its result by,
/// and what its input already contains. Structure judges tones before the user
/// exposure, so applying it afterwards keeps the guide during an Exposure drag.
/// Blacks and Whites run between the two and depend on the exposure, so with
/// either on, also in a mask, it stays where it is and Structure divides it out.
pub(crate) fn structure_exposure(st: &SemanticState) -> [f32; 2] {
    if st.get(ControlId::Structure) == 0. { return [1.; 2]; }
    let gain = (st.get(ControlId::Exposure) as f32).exp2();
    let between = [ControlId::Blacks, ControlId::Whites];
    let first = between.iter().any(|&id| st.get(id) != 0.
        || st.mask_layers.iter().any(|l| l.adjustments.local_value(lx_semantic::spec(id).key) != 0.));
    if first { [1., gain] } else { [gain, 1.] }
}

trait EditHistory {
    fn module_rows(&self) -> Result<Vec<(String, bool)>, String>;
    fn get_param(&self, module: &str, field: &str) -> Result<f64, String>;
    fn add_module(&mut self, module: &str) -> Result<(), String>;
    fn set_enabled(&mut self, module: &str, enabled: bool) -> Result<(), String>;
    fn set_param(&mut self, module: &str, field: &str, value: f64) -> Result<(), String>;
}

#[cfg(test)]
struct BridgeHistory<'a>(&'a lx_dtbridge::Engine, lx_dtbridge::ImageId);

#[cfg(test)]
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
    #[cfg(test)]
    fn prepare(eng: &lx_dtbridge::Engine, id: lx_dtbridge::ImageId) -> Result<(Self, SemanticState), String> {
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

    #[cfg(test)]
    fn apply(&mut self, eng: &lx_dtbridge::Engine, id: lx_dtbridge::ImageId, st: &SemanticState) -> Result<(), String> {
        self.apply_history(&mut BridgeHistory(eng, id), st)
    }

    fn apply_history(&mut self, history: &mut impl EditHistory, st: &SemanticState) -> Result<(), String> {
        let strengths = [st.get(ControlId::Shadows), st.get(ControlId::Highlights)];
        let shadhi_active = strengths != [0.0; 2];
        // Preserve the existing Blacks and Whites bands, with Shadows and
        // Highlights owned by the display-referred module on this path.
        let mut regular = st.clone();
        // GreyCard applies the user exposure at finish, after Structure.
        // Keep the camera's baseline and bias in the existing exposure module.
        if structure_exposure(st)[0] != 1. {
            regular.set(ControlId::Exposure, 0.);
        }
        regular.set(ControlId::Shadows, 0.0);
        regular.set(ControlId::Highlights, 0.0);
        let req = regular.required_modules();
        let ca = st.chromatic_aberration();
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
            let enable = match m {
                "hotpixels" => st.hot_pixels() != 0,
                "cacorrect" => ca.raw,
                "cacorrectrgb" => ca.amount != 0,
                _ => req.contains(&m) || (m == "shadhi" && shadhi_active),
            };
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
        if st.hot_pixels() != 0 {
            for (field,value) in crate::ai_denoise::hot_fields(st.hot_pixels()) {
                writes.push(lx_semantic::NativeWrite {module:"hotpixels",field,value});
            }
        }
        if ca.amount != 0 {
            for (field, value) in [
                ("strength", ca.strength()), ("radius", f64::from(ca.radius)),
                ("guide_channel", f64::from(ca.guide)), ("mode", f64::from(ca.mode)),
            ] {
                writes.push(lx_semantic::NativeWrite { module: "cacorrectrgb", field, value });
            }
        }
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

/// Page faults of this process so far. Fresh memory costs one for every 4 KB.
#[cfg(windows)]
fn page_faults() -> u32 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: the structure is writable and `size` is its exact length. The
    // pseudo handle of the current process needs no closing.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    counters.PageFaultCount
}

#[cfg(not(windows))]
fn page_faults() -> u32 { 0 }

fn encode_frame(img: &ImageF32, lut: &EncodeLut) -> VariantFrame {
    encode_frame_into(img, lut, SharedPixelBuffer::new(img.w, img.h))
}

/// `pixels` has the size of the picture. Every byte of it is written.
fn encode_frame_into(img: &ImageF32, lut: &EncodeLut, mut pixels: SharedPixelBuffer<Rgba8Pixel>) -> VariantFrame {
    let encode_started = Instant::now();
    encode_rgba8(img, lut, pixels.make_mut_bytes());
    let encode_ms = encode_started.elapsed().as_secs_f64() * 1e3;
    let hash_started = Instant::now();
    // Hash the packed display bytes. They are a quarter of the linear float
    // frame and already identify the picture the canvas shows.
    let hash = fnv_bytes(pixels.as_bytes());
    if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
        eprintln!(
            "lx-app gap encode-only {}x{} {:.2} ms hash {:.2} ms",
            img.w,
            img.h,
            encode_ms,
            hash_started.elapsed().as_secs_f64() * 1e3
        );
    }
    VariantFrame { pixels, hash, photo: None }
}

fn fnv_bytes(data: &[u8]) -> u64 {
    const BAND: usize = 1 << 16;
    const OFFSET: u64 = 0xcbf29ce484222325;
    const PRIME: u64 = 0x100000001b3;
    let hash_band = |band: &[u8]| {
        let mut h = OFFSET;
        for v in band {
            h = (h ^ u64::from(*v)).wrapping_mul(PRIME);
        }
        h
    };
    let bands = data.len().div_ceil(BAND);
    let mut h = OFFSET;
    if bands <= 1 {
        h = hash_band(data);
    } else {
        for band in lx_par::par_map_index(bands, 8, |i| hash_band(&data[i * BAND..((i + 1) * BAND).min(data.len())])) {
            h = (h ^ band).wrapping_mul(PRIME);
        }
    }
    (h ^ data.len() as u64).wrapping_mul(PRIME)
}

// Classify the press frame once. The mask stays fixed while live renders change.
/// Full-resolution Range masks are uploaded on the worker in bounded chunks,
/// keeping the UI handoff as cheap as the photo itself. Fit keeps its existing
/// small bitmap path, including software rendering.
fn full_range_texture(pixels: &SharedPixelBuffer<Rgba8Pixel>, fit: FitBounds) -> Option<slint::wgpu_30::wgpu::Texture> {
    if pixels.width() <= fit.0 && pixels.height() <= fit.1 { return None; }
    upload_display_pixels(pixels)
}

fn upload_display_pixels(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> Option<slint::wgpu_30::wgpu::Texture> {
    use slint::wgpu_30::wgpu;
    if cpu_replay() { return None; }
    let core = crate::library_viewport::engine_core()?;
    let w = pixels.width();
    let h = pixels.height();
    let max = core.device.limits().max_texture_dimension_2d;
    if w > max || h > max || crate::library_viewport::check_shared_device().is_err() { return None; }
    let texture = core.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Encoded display pixels"),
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

/// Display only: detail darker than its surroundings, white on black. Runs on
/// the worker, never the event loop, for CPU and GPU frames alike. `share` is
/// the part of the photo's width this frame covers. Dust keeps its size on the
/// photo, so the neighbourhood grows with the zoom and every view marks the
/// same spots.
fn spot_view(frame: &ImageF32, threshold: f32, share: [f32; 2]) -> SharedPixelBuffer<Rgba8Pixel> {
    let (w, h, ch) = (frame.w as usize, frame.h as usize, frame.channels as usize);
    let mut pixels = SharedPixelBuffer::new(frame.w, frame.h);
    if w == 0 || h == 0 { return pixels; }
    let long = (w as f32 / share[0].max(1e-3)).max(h as f32 / share[1].max(1e-3));
    let k = ((long * 0.0012).round() as usize).max(1);
    let (gw, gh) = (w.div_ceil(k), h.div_ceil(k));
    let mut light = vec![0f32; gw * gh];
    lx_par::par_bands_mut(&mut light, gw, 1, |start, rows| {
        for (dy, row) in rows.chunks_exact_mut(gw).enumerate() {
            let y = (start + dy) * k;
            for (gx, dst) in row.iter_mut().enumerate() {
                let (x, x1, y1) = (gx * k, (gx * k + k).min(w), (y + k).min(h));
                let mut sum = 0.;
                for v in y..y1 {
                    for p in frame.data[(v * w + x) * ch..(v * w + x1) * ch].chunks_exact(ch) {
                        sum += (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).max(0.);
                    }
                }
                *dst = (sum / ((x1 - x) * (y1 - y)) as f32).sqrt();
            }
        }
    });
    let cutoff = 0.001 + threshold * threshold * 0.1;
    let mut dark = vec![0f32; gw * gh];
    lx_par::par_bands_mut(&mut dark, gw, 1, |start, rows| {
        for (dy, row) in rows.chunks_exact_mut(gw).enumerate() {
            let y = start + dy;
            let (up, down) = (y.saturating_sub(5) * gw, (y + 5).min(gh - 1) * gw);
            for (x, dst) in row.iter_mut().enumerate() {
                let (left, right) = (x.saturating_sub(5), (x + 5).min(gw - 1));
                let ring = (light[y * gw + left] + light[y * gw + right] + light[up + x] + light[down + x]) * 0.25;
                *dst = ring - light[y * gw + x] - cutoff;
            }
        }
    });
    let cell = |i: usize, n: usize| {
        let at = ((i as f32 + 0.5) / k as f32 - 0.5).clamp(0., (n - 1) as f32);
        (at as usize, (at as usize + 1).min(n - 1), at.fract())
    };
    lx_par::par_bands_mut(pixels.make_mut_slice(), w, 1, |start, rows| {
        for (dy, row) in rows.chunks_exact_mut(w).enumerate() {
            let (y0, y1, fy) = cell(start + dy, gh);
            for (x, dst) in row.iter_mut().enumerate() {
                let (x0, x1, fx) = cell(x, gw);
                let mix = |y: usize| dark[y * gw + x0] * (1. - fx) + dark[y * gw + x1] * fx;
                let v = ((mix(y0) * (1. - fy) + mix(y1) * fy) * 8192. + 32.).clamp(0., 255.) as u8;
                *dst = Rgba8Pixel { r: v, g: v, b: v, a: 255 };
            }
        }
    });
    pixels
}

#[cfg(test)]
mod spot_view_tests {
    use super::*;

    /// A faint soft speck on a noisy sky, drawn at Fit and at 1:1.
    #[test]
    fn the_same_dust_shows_at_every_zoom() {
        for (w, share) in [(1400u32, 1f32), (2000, 0.25), (1000, 0.125)] {
            let h = w * 2 / 3;
            let long = w as f32 / share;
            let (cx, cy, r) = (w as f32 * 0.5, h as f32 * 0.5, long * 0.003);
            let mut seed = 1u32;
            let mut data = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let noise = ((seed >> 16) as f32 / 65536. - 0.5) * 0.01;
                    let d = (x as f32 - cx).hypot(y as f32 - cy) / r;
                    let v = 0.5 * (1. - 0.06 * (1. - d).clamp(0., 0.5) * 2.) * (1. + noise);
                    data.extend([v, v, v]);
                }
            }
            let out = spot_view(&ImageF32 { w, h, channels: 3, data }, 0.3, [share; 2]);
            let lit = |x: u32, y: u32| out.as_slice()[(y * w + x) as usize].r > 64;
            assert!(lit(w / 2, h / 2), "speck at {w}/{share}");
            let count = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).filter(|&(x, y)| lit(x, y)).count();
            assert!((count as f32) < 4. * std::f32::consts::PI * r * r, "{count} lit at {w}/{share}");
        }
    }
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
    lx_par::par_bands_mut(&mut response, 1, 1024, |start, band| {
        for (i, dst) in band.iter_mut().enumerate() {
            let offset = (start + i) * ch;
            let src = &frame.data[offset..offset + 3];
            if has_colour(src) {
                *dst = range_response(sample_ucs(src).hue, locked) as f32;
            }
        }
    });
    let response = box_blur(&response, w, h, OUTLINE_BLUR);
    let mut pixels = SharedPixelBuffer::new(frame.w, frame.h);
    lx_par::par_bands_mut(pixels.make_mut_slice(), w, 4, |first, band| {
        for (row, line) in band.chunks_exact_mut(w).enumerate() {
            let y = first + row;
            for (x, dst) in line.iter_mut().enumerate() {
                if colour_outline(&response, w, h, x, y) {
                    *dst = Rgba8Pixel { r: 236, g: 232, b: 220, a: 220 };
                    continue;
                }
                let gain = COLOUR_DIM + (1.0 - COLOUR_DIM) * f64::from(response[y * w + x]);
                let alpha = ((1.0 - gain) * 255.0).round().clamp(0.0, 255.0) as u8;
                *dst = Rgba8Pixel { r: 0, g: 0, b: 0, a: alpha };
            }
        }
    });
    pixels
}

/// Separable box blur. The window shrinks at the frame edge so the rim is not
/// pulled toward zero.
fn box_blur(src: &[f32], w: usize, h: usize, radius: i32) -> Vec<f32> {
    let mut out = vec![0.0_f32; w.saturating_mul(h)];
    if out.is_empty() { return out; }
    lx_par::par_bands_mut(&mut out, w, 4, |first, band| {
        let mut prefix = vec![0.0_f32; w + 1];
        for (row, line) in band.chunks_exact_mut(w).enumerate() {
            let start = (first + row) * w;
            for x in 0..w {
                prefix[x + 1] = prefix[x] + src[start + x];
            }
            for (x, dst) in line.iter_mut().enumerate() {
                let x0 = (x as i32 - radius).max(0) as usize;
                let x1 = (x as i32 + radius + 1).min(w as i32) as usize;
                *dst = (prefix[x1] - prefix[x0]) / (x1 - x0) as f32;
            }
        }
    });
    // Give each job disjoint column strips. Walk adjacent columns together
    // while preserving the original top-to-bottom f32 addition order.
    const STRIP: usize = 32;
    let mut strips: Vec<Vec<_>> = (0..w.div_ceil(STRIP)).map(|_| Vec::with_capacity(h)).collect();
    for row in out.chunks_exact_mut(w) {
        for (strip, part) in strips.iter_mut().zip(row.chunks_mut(STRIP)) {
            strip.push(part);
        }
    }
    lx_par::par_bands_mut(&mut strips, 1, 1, |_, jobs| {
        let mut prefix = vec![0.0_f32; (h + 1) * STRIP];
        for rows in jobs {
            for (y, row) in rows.iter().enumerate() {
                for (x, value) in row.iter().enumerate() {
                    prefix[(y + 1) * STRIP + x] = prefix[y * STRIP + x] + value;
                }
            }
            for (y, row) in rows.iter_mut().enumerate() {
                let y0 = (y as i32 - radius).max(0) as usize;
                let y1 = (y as i32 + radius + 1).min(h as i32) as usize;
                for (x, dst) in row.iter_mut().enumerate() {
                    *dst = (prefix[y1 * STRIP + x] - prefix[y0 * STRIP + x]) / (y1 - y0) as f32;
                }
            }
        }
    });
    out
}

#[test]
fn colour_blur_keeps_serial_prefix_order_across_partial_strips() {
    let (w, h) = (1031usize, 19usize);
    let src: Vec<_> = (0..w * h).map(|i| (i % 37) as f32 / 37.0).collect();
    let mut expected = src.clone();
    for (lines, len, stride, step) in [(h, w, w, 1), (w, h, 1, w)] {
        for line in 0..lines {
            let mut sums = vec![0.0_f32; len + 1];
            for i in 0..len {
                sums[i + 1] = sums[i] + expected[line * stride + i * step];
            }
            for i in 0..len {
                let (a, b) = (i.saturating_sub(8), (i + 9).min(len));
                expected[line * stride + i * step] = (sums[b] - sums[a]) / (b - a) as f32;
            }
        }
    }
    assert_eq!(box_blur(&src, w, h, 8), expected);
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

fn run(paths: Paths, vulkan: bool, rx: Receiver<Req>, tx: Sender<Msg>,
    edits: lx_pipe::cancel::Generation, commits: lx_pipe::cancel::Generation,
    detail: lx_pipe::cancel::Generation, strip_rev: Arc<AtomicU64>,
    range_rev: Arc<AtomicU64>, harmony_rev: Arc<AtomicU64>, fit: Arc<AtomicU64>) {
    let lut = EncodeLut::new();
    let startup = Instant::now();
    let mut startup_ms = startup.elapsed().as_secs_f64() * 1e3;
    if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
        eprintln!("P522 engine startup={startup_ms:.2} ms");
    }
    let mut hybrid = Hybrid::new();
    let mut finish_next_fit = false;
    let trace_fit = std::env::var_os("LX_FIT_TIMELINE").is_some();
    let mut previous_finish = Instant::now();
    let mut main_state = SemanticState::default();
    let mut baseline_state = SemanticState::default();
    let mut mixer = mixer::Session::default();
    let mut document: Option<native::Document> = None;
    let mut loaded_path: Option<PathBuf> = None;
    let mut gpu_start = vulkan.then(|| native_gpu::PreparedGpu::start_vulkan(paths.cache.clone()));
    let mut recovery = Recovery::default();
    let mut gpu: Option<native_gpu::PreparedGpu> = None;
    if !vulkan {
        mixer.prewarm(&paths.cache);
    }
    eprintln!("[lx-app] render engine Native");
    let mut before_fit = None;
    let mut mask_ai_job: Option<thread::JoinHandle<()>> = None;
    let mut mask_thumbnails = mask_thumbnails::Thumbnails::default();
    let mut pending: Vec<Req> = Vec::new();
    // Advice searches stay off the worker until Fit has been idle, so the first
    // colour-touch, zoom or Loupe is not stuck behind a post-load solve.
    const ADVICE_IDLE: Duration = Duration::from_millis(180);
    const SPARE_IDLE: Duration = Duration::from_secs(1);
    let mut last_edit = Instant::now();
    loop {
        if pending.is_empty() {
            // Between the frames of a drag their memory is reused. Give it back
            // to the system when the drag is over.
            let request = match document.as_mut().filter(|doc| doc.holds_spare_frames()) {
                Some(doc) => match rx.recv_timeout(SPARE_IDLE) {
                    Err(RecvTimeoutError::Timeout) => {
                        doc.release_spare_frames();
                        if let Some(gpu) = gpu.as_mut() { gpu.pipe.clear_ai_inputs(); }
                        continue;
                    }
                    other => other.ok(),
                },
                None => rx.recv().ok(),
            };
            match request {
                Some(r) => pending.push(r),
                None => return,
            }
        }
        while let Ok(r) = rx.try_recv() {
            pending.push(r);
        }
        let advice_only = pending.iter().all(|r| matches!(r, Req::Harmony(_) | Req::Amount(_) | Req::MixerAuto(_) | Req::CurveInput(_) | Req::PerspectiveLines(_)));
        if advice_only && last_edit.elapsed() < ADVICE_IDLE {
            match rx.recv_timeout(ADVICE_IDLE.saturating_sub(last_edit.elapsed())) {
                Ok(r) => pending.push(r),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            continue;
        }
        let mut batch = std::mem::take(&mut pending);
        // Fit edits stay ahead of a queued Loupe prefetch or detail request.
        batch.sort_by_key(|r| match r {
            Req::ExportFrame { .. } | Req::ExportFile { .. } => 0,
            Req::Render(_, _) => 1,
            Req::LibraryThumbnail { .. } | Req::EditedThumbnail { .. } => 3,
            _ => 2,
        });
        let renders: Vec<RenderReq> = batch
            .iter()
            .filter_map(|r| if let Req::Render(q, _) = r { Some(*q) } else { None })
            .collect();
        let (newest, cancelled) = coalesce(&renders);
        if !cancelled.is_empty() {
            let _ = tx.send(Msg::Cancelled(cancelled));
        }
        // Advice searches render several Fit frames. Keep them behind a waiting
        // Develop frame so a strip, touch or slider release is not stuck behind
        // harmony verification that started when the histograms finished.
        let export_waiting = batch.iter().any(|r| matches!(r, Req::ExportFrame { .. } | Req::ExportFile { .. }));
        if !renders.is_empty() || export_waiting {
            let mut kept = Vec::with_capacity(batch.len());
            for r in batch {
                if matches!(r, Req::Harmony(_) | Req::Amount(_) | Req::MixerAuto(_) | Req::CurveInput(_) | Req::PerspectiveLines(_)) {
                    pending.push(r);
                } else {
                    kept.push(r);
                }
            }
            batch = kept;
        }
        // Only one detail token can be accepted by the controller.
        let newest_detail = batch.iter().rev().find_map(|req| match req {
            Req::Loupe { token, .. } => Some(*token),
            _ => None,
        });
        let mut thumbnail_request = None;
        for r in batch {
            let bounds = unpack_fit(fit.load(Ordering::Relaxed));
            let picture = match &r {
                Req::Load { .. } => {
                    recovery.blocked.clear();
                    Picture::Fit(bounds)
                }
                Req::Render(..) | Req::Before => Picture::Fit(bounds),
                Req::Loupe { view, .. } => Picture::Detail(view.map(|v| (v.stage, v.scale, v.zooming))),
                Req::ExportFrame { path, settings, .. } | Req::ExportFile { path, settings, .. } =>
                    Picture::Export(path.clone(), settings.size, settings.dont_enlarge),
                _ => Picture::Other,
            };
            match r {
                Req::MaskThumbnails { revision, frame, layers } => {
                    thumbnail_request = Some((revision, frame, layers));
                }
                Req::ReleaseAiSpare(ready) => {
                    if let Some(doc) = document.as_mut() { doc.release_spare_frames(); }
                    if let Some(gpu) = gpu.as_mut() { gpu.pipe.reclaim_idle(); }
                    let _ = ready.send(());
                }
                Req::PrepareGrade(task) => hybrid.adopt_grade(task),
                Req::Quit => {
                    if let Some(job) = gpu_start.take() { let _ = job.join(); }
                    mixer.finish_prewarm();
                    return;
                }
                Req::LibraryThumbnail { path, edge, reply } => {
                    let _ = reply.send(library_thumbnail(&path, edge));
                }
                Req::EditedThumbnail { path, edge, state, reply } => {
                    thread::spawn(move || {
                        let _ = reply.send(edited_thumbnail(&path, edge, &state, &Default::default()));
                    });
                }
                Req::ExportFrame { path, state, settings, reply } => {
                    if state.as_deref().is_some_and(|st| crate::ai_denoise::wanted(st.noise()) || crate::ai_repair::wanted(st)) {
                        let source = document.as_ref().filter(|_| loaded_path.as_ref() == Some(&path))
                            .map(|doc| doc.source.clone());
                        thread::spawn(move || {
                            let result = (|| {
                                let mut doc = match source {
                                    Some(source) => native::Document::from_source(source)?,
                                    None => native::Document::open(&path)?,
                                };
                                doc.export_opened(state.as_deref(), &settings, None)
                            })();
                            let _ = reply.send(result);
                        });
                        continue;
                    }
                    let result = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                        if loaded_path.as_ref() == Some(&path) {
                            if let Some(doc) = document.as_mut() {
                                doc.export_opened(
                                    state.as_deref(),
                                    &settings,
                                    gpu.as_mut().map(|gpu| &mut gpu.pipe),
                                )
                            } else {
                                native::Document::export(&path, state.as_deref(), &settings)
                            }
                        } else {
                            native::Document::export(&path, state.as_deref(), &settings)
                        }
                    });
                    let _ = reply.send(result);
                }
                Req::ExportFile { path, state, settings, cancel, reply } => {
                    if state.as_deref().is_some_and(|st| crate::ai_denoise::wanted(st.noise()) || crate::ai_repair::wanted(st)) {
                        let source = document.as_ref().filter(|_| loaded_path.as_ref() == Some(&path))
                            .map(|doc| doc.source.clone());
                        thread::spawn(move || {
                            let result = (|| {
                                let mut doc = match source {
                                    Some(source) => native::Document::from_source(source)?,
                                    None => native::Document::open(&path)?,
                                };
                                doc.require_ai(state.as_deref().unwrap(), &cancel)?;
                                doc.export_file(state.as_deref(), &settings, None)
                            })();
                            let _ = reply.send(result);
                        });
                        continue;
                    }
                    let result = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                        match document.as_mut().filter(|_| loaded_path.as_ref() == Some(&path)) {
                            Some(doc) => doc.export_file(
                                state.as_deref(), &settings, gpu.as_mut().map(|gpu| &mut gpu.pipe),
                            ),
                            None => native::Document::open(&path).map_err(Into::into)
                                .and_then(|mut doc| doc.export_file(state.as_deref(), &settings, None)),
                        }
                    });
                    let _ = reply.send(result);
                }
                Req::ReleaseExport => crate::export::release_export_frame(),
                Req::SlideshowFrame(request) => {
                    thread::spawn(move || {
                        let result = request.render(|path, state, settings| {
                            let mut doc = native::Document::open(&path)?;
                            if let Some(st) = state { doc.require_ai(st, &request.cancelled)?; }
                            doc.export_opened(state, settings, None)
                        });
                        let _ = request.reply.send(result);
                    });
                }
                Req::ToneMask { rev, frame, control } if rev == range_rev.load(Ordering::Relaxed) => {
                    let pixels = tone_mask(&frame.linear(), control);
                    if rev == range_rev.load(Ordering::Relaxed) {
                        let texture = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                            full_range_texture(&pixels, bounds)
                        });
                        let _ = tx.send(Msg::ToneMask { rev, pixels, texture });
                    }
                }
                Req::ColourMask { rev, frame, weights } if rev == range_rev.load(Ordering::Relaxed) => {
                    let pixels = colour_mask(&frame.linear(), &weights);
                    if rev == range_rev.load(Ordering::Relaxed) {
                        let texture = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                            full_range_texture(&pixels, bounds)
                        });
                        let _ = tx.send(Msg::ColourMask { rev, pixels, texture });
                    }
                }
                Req::ToneMask { .. } | Req::ColourMask { .. } => {}
                Req::Amount(mut request) => {
                    let (rev, amount) = (request.rev, request.amount);
                    if harmony_rev.load(Ordering::Relaxed) != rev { continue; }
                    let started = Instant::now();
                    let result = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                        (|| {
                            let doc = document.as_mut().ok_or("No photo")?;
                            if !crate::controller::same_edit(&main_state, &request.baseline) {
                                return Err("Stale advice".into());
                            }
                            let q = RenderReq { rev, full: true };
                            let mut frame = doc.fit_readback(&mut hybrid, gpu.as_mut(), &request.target, q, &lut, bounds)?;
                            if request.skin.as_ref().is_some_and(|screen| !harmony::accepts_skin(screen, &frame.pixels)) {
                                request.target = request.baseline.clone();
                                frame = doc.fit_readback(&mut hybrid, gpu.as_mut(), &request.target, q, &lut, bounds)?;
                            }
                            request.measure(frame)
                        })()
                    });
                    if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
                        eprintln!("P481 amount {amount} completed in {:?}", started.elapsed());
                    }
                    let _ = tx.send(Msg::Amount { rev, amount, result });
                }
                Req::Harmony(request) => {
                    let _walk = edits.begin();
                    let mut request = *request;
                    let rev = request.rev;
                    let incoming = RefCell::new(Vec::new());
                    let interrupted = Cell::new(false);
                    let current = || {
                        while let Ok(msg) = rx.try_recv() {
                            if matches!(msg, Req::Render(_, _) | Req::Loupe { .. } | Req::ExportFrame { .. } | Req::ExportFile { .. }) {
                                interrupted.set(true);
                            }
                            incoming.borrow_mut().push(msg);
                        }
                        !interrupted.get()
                            && harmony_rev.load(Ordering::Relaxed) == rev
                            && unpack_fit(fit.load(Ordering::Relaxed)) == bounds
                    };
                    let started = current();
                    let result = if started {
                        Some(gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                            (|| {
                                let doc = document.as_mut().ok_or("No photo")?;
                                if !crate::controller::same_edit(&main_state, &request.baseline) {
                                    return Err("Stale advice".into());
                                }
                                let q = RenderReq { rev, full: true };
                                if request.verify_baseline {
                                    if !current() {
                                        return Err("Superseded advice".into());
                                    }
                                    let actual = doc.fit_readback(&mut hybrid, gpu.as_mut(), &request.baseline, q, &lut, bounds)?;
                                    request.measurement = crate::instruments::measure_harmony(&actual.pixels)
                                        .ok_or("could not measure the baseline render")?;
                                    request.pixels = actual.pixels;
                                }
                                if !current() {
                                    return Err("Superseded advice".into());
                                }
                                let source = doc.ungraded(&request.baseline, Some(bounds))?;
                                if !current() {
                                    return Err("Superseded advice".into());
                                }
                                harmony::solve(&request, &source, None, &lut, &current, |state| {
                                    doc.fit_readback(&mut hybrid, gpu.as_mut(), state, q, &lut, bounds)
                                })
                            })()
                        }))
                    } else {
                        None
                    };
                    let still_current = current();
                    pending.extend(incoming.into_inner());
                    if interrupted.get() && harmony_rev.load(Ordering::Relaxed) == rev {
                        pending.push(Req::Harmony(Box::new(request)));
                    } else if let (true, Some(result)) = (still_current, result) {
                        let _ = tx.send(Msg::Harmony { rev, result });
                    }
                }
                Req::Variants { rev, states } => {
                    if document.is_none() { continue; }
                    for (tile, state) in states.iter().enumerate() {
                        if strip_rev.load(Ordering::Relaxed) != rev { break; }
                        let result = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                            document.as_mut().unwrap().fit_readback(&mut hybrid, gpu.as_mut(), state, RenderReq { rev, full: true }, &lut, bounds)
                                .map(|frame| VariantFrame { pixels: frame.pixels, hash: frame.hash, photo: Some(frame.photo) })
                        });
                        if strip_rev.load(Ordering::Relaxed) != rev { break; }
                        let _ = tx.send(Msg::Variant { rev, tile, result });
                    }
                }
                Req::Load { raw, initial_harmony, saved_history, .. } => {
                    let start = Instant::now();
                    document = None;
                    loaded_path = None;
                    mixer.open(raw.clone());
                    if !vulkan {
                        mixer.prewarm(&paths.cache);
                    }
                    hybrid.reset_image();
                    let mut early_request = None;
                    let result = (|| {
                        let decode_started = Instant::now();
                        let raw_decode = raw.clone();
                        let decode = thread::spawn(move || native::Document::open(&raw_decode));
                        let saved_history = saved_history.recv().unwrap_or_else(|_| crate::edit_storage::Opened {
                            warning: Some("Edit storage worker stopped".into()), ..Default::default()
                        });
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
                        let gpu_ready = decode_started.elapsed();
                        let doc = decode.join().map_err(|_| "RAW decode panicked".to_string())??;
                        let decode_ms = decode_started.elapsed();
                        if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
                            eprintln!("first load decode={decode_ms:?} gpu_wait={gpu_ready:?}");
                        }
                        let mut selected = saved_history.history.as_ref().map_or_else(|| doc.baseline.clone(), |h| h.current());
                        crate::auto_wb::resolve(&doc.source, &mut selected);
                        let before = saved_history.history.as_ref().map_or_else(|| doc.baseline.clone(), |h| h.initial());
                        let frame_is_before = crate::controller::same_edit(&selected, &before);
                        // A missing model must never prevent opening a photo. Display the
                        // other saved edits while the panel obtains consent or runs the tier.
                        let noise = selected.noise();
                        let ai_pending = crate::ai_denoise::wanted(noise);
                        let mut initial = selected.clone();
                        if ai_pending {
                            initial.set_noise(lx_semantic::Noise { mode: lx_semantic::NoiseMode::Off, ..noise });
                        }
                        let mut loading = Some(doc);
                        let frame = gpu_job!(recovery, picture, gpu, hybrid, loading, mask_thumbnails, {
                            loading.as_mut().unwrap().canvas(&mut hybrid, gpu.as_mut(), &initial,
                                RenderReq { rev: 0, full: true }, &lut, bounds)
                        })?;
                        let mut doc = loading.unwrap();
                        doc.notify_ai = Some(tx.clone());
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
                        let sensor = Arc::downgrade(&doc.source);
                        let menu = doc.wb_menu();
                        let detail_extent = doc.initial_detail_extent(&selected);
                        let metadata = Box::new(doc.source.metadata.clone());
                        let format = doc.source.format_factor();
                        document = Some(doc);
                        loaded_path = Some(raw.clone());
                        main_state = selected.clone();
                        baseline_state = before;
                        before_fit = frame_is_before.then_some(bounds);
                        Ok(Msg::Loaded {
                            ai_pending, sensor, state: Box::new(selected), frame_is_before, fit: bounds, frame,
                            init_ms: std::mem::take(&mut startup_ms), load_ms: start.elapsed().as_secs_f64() * 1e3,
                            swapped: String::new(), camera: crate::camera::title(&raw).unwrap_or_else(|| "Unknown camera".into()),
                            metadata, format, menu: Box::new(wb_menu_for(&menu)),
                            early_harmony, saved_history, prefetch_full: true, detail_extent,
                        })
                    })();
                    let _ = tx.send(result.unwrap_or_else(Msg::LoadFailed));
                    last_edit = Instant::now();
                    if let Some(request) = early_request { pending.push(Req::Harmony(Box::new(request))); }
                }
                Req::Before => {
                    if document.is_some() {
                        let result = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                            document.as_mut().unwrap().canvas(&mut hybrid, gpu.as_mut(), &baseline_state, RenderReq { rev: 0, full: true }, &lut, bounds)
                        });
                        let _ = tx.send(match result {
                            Ok(frame) => { before_fit = Some(bounds); Msg::Before { fit: bounds, frame } }
                            Err(error) => Msg::Failed(error),
                        });
                    }
                }
                Req::MaskAi { token, kind, point, consent } => {
                    if mask_ai_job.as_ref().is_some_and(|job| !job.is_finished()) {
                        let _ = tx.send(Msg::MaskAi { token, result: Err("An AI mask is still processing.".into()) });
                        continue;
                    }
                    if let Some(job) = mask_ai_job.take() { let _ = job.join(); }
                    let source = document.as_mut().ok_or_else(|| "Open a photo first".to_string())
                        .and_then(|doc| {
                            let mut original=main_state.clone();
                            if original.geometry().changes_pixels() { original.set_geometry(Default::default()); }
                            doc.ungraded(&original,None)
                        });
                    let reply = tx.clone();
                    mask_ai_job = Some(thread::spawn(move || {
                        let result = source.and_then(|image| crate::masks::ai::run(&image, kind, point, consent));
                        let _ = reply.send(Msg::MaskAi { token, result });
                    }));
                }
                Req::Loupe { token, state, view } => {
                    if Some(token) != newest_detail { continue; }
                    last_edit = Instant::now();
                    let _walk = detail.begin();
                    while let Ok(extra) = rx.try_recv() {
                        pending.push(extra);
                    }
                    if pending.iter().any(|r| matches!(r, Req::Loupe { .. })) {
                        continue;
                    }
                    if pending.iter().any(|r| matches!(r, Req::Render(_, _) | Req::ExportFrame { .. } | Req::ExportFile { .. })) {
                        pending.push(Req::Loupe { token, state, view });
                        continue;
                    }
                    let result = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                    (|| {
                        let core = crate::library_viewport::engine_core().ok_or("No shared GPU device")?;
                        crate::library_viewport::check_shared_device()?;
                        let doc = document.as_mut().ok_or("Open a photo first")?;
                        if view.is_none()
                            && gpu.is_none()
                            && std::env::var("LX_GPU").as_deref() != Ok("off")
                            && sharpen::Edit::new(&state).active() && !crate::masks::active(&state.mask_layers)
                            && !crate::masks::has_defringe(&state)
                            && !native_adjustments(&state)
                        {
                            match hybrid.native_sharpened_full(&state, core.clone(), doc.extent(), doc.grain_seed(), || doc.ungraded_shared(&state, None)) {
                                Ok((texture, photo)) => return Ok((texture, photo, None)),
                                Err(error) => native::log_cpu_fallback("Loupe sharpening", &error),
                            }
                        }
                        let profile = std::env::var_os("LX_ADVICE_PROFILE").is_some();
                        let started = Instant::now();
                        let view = view.filter(|v| {
                            v.scale < 1. || detail_view_eligible(&state, v.live)
                        });
                        let (photo, region, resident) = if let Some(view) = view {
                            if let Some(gpu) = &mut gpu { gpu.pipe.swap_detail_camera(); }
                            let result = doc.develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut);
                            if let Some(gpu) = &mut gpu { gpu.pipe.swap_detail_camera(); }
                            result?
                        } else {
                            (doc.develop_full(gpu.as_mut(), &state)?, None, None)
                        };
                        let rendered = started.elapsed();
                        lx_pipe::cancel::check()?;
                        let texture = match resident {
                            Some(texture) => texture,
                            None if cpu_replay() => crate::library_viewport::catch_shared_gpu(||
                                crate::loupe::upload(&core, &photo.linear(), &lut))??,
                            None => crate::loupe::upload(&core, &photo.linear(), &lut)?,
                        };
                        if profile {
                            eprintln!(
                                "Loupe {token} {}x{} render {:?}, upload {:?}",
                                photo.w, photo.h, rendered, started.elapsed() - rendered,
                            );
                        }
                        Ok((texture, photo, region))
                    })()
                    });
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
                Req::AutoWb(request) => {
                    if request.is_current() {
                        let result = match (document.as_ref(), loaded_path.as_ref(), request.path.as_ref()) {
                            (Some(doc), Some(loaded), Some(path)) if loaded == path => {
                                Ok(crate::auto_wb::estimate(&doc.source, request.geometry))
                            }
                            (Some(_), _, _) => Err("Auto white balance request belongs to another photo".into()),
                            _ => Err("Open a photo first".into()),
                        };
                        if request.is_current() {
                            let _ = tx.send(Msg::AutoWb { rev: request.rev, photo: request.photo, result });
                        }
                    }
                }
                Req::OverviewSeed(source, reply) => {
                    if let Some(doc) = document.as_ref()
                        && source.ptr_eq(&Arc::downgrade(&doc.source))
                    {
                        let _ = reply.send(doc.overview_seed());
                    }
                }
                Req::CurveInput(request) => {
                    if request.is_current() && let Some(doc) = document.as_mut() {
                        let result = doc.tone_curve_histogram(&request.state, (512, 512));
                        if request.is_current() {
                            let _ = tx.send(Msg::CurveInput { rev: request.rev, photo: request.photo, result });
                        }
                    }
                }
                Req::PerspectiveLines(request) => {
                    if request.is_current() && let Some(doc) = document.as_mut() {
                        doc.analyse_lines(&request.state, || !request.is_current());
                    }
                }
                Req::Perspective(request, action) => {
                    if request.is_current() {
                        let result = document.as_mut().and_then(|doc| doc.perspective(&request, action));
                        if request.is_current() {
                            let _ = tx.send(Msg::Perspective(request, action, result));
                        }
                    }
                }
                Req::Spots(rev, current, frame, threshold, bounds) => {
                    if rev == current.load(Ordering::Relaxed) {
                        let pixels = spot_view(&frame.linear(), threshold, [bounds[2], bounds[3]]);
                        let _ = tx.send(Msg::Spots(rev, pixels, bounds));
                    }
                }
                Req::Repair(request, patch) => {
                    if request.is_current() {
                        let result = document.as_mut().ok_or_else(|| "Open a photo first".to_string())
                            .and_then(|doc| doc.resolve_repair(&request.state, patch)).map(Box::new);
                        let _ = tx.send(Msg::Repair(request, result));
                    }
                }
                Req::LightAuto(request) => {
                    if request.is_current() {
                        let result = match document.as_mut() {
                            Some(doc) => doc.light_auto(&request),
                            None => Err("Open a photo first".into()),
                        };
                        if request.is_current() {
                            let _ = tx.send(Msg::LightAuto {
                                rev: request.rev,
                                photo: request.photo,
                                result,
                            });
                        }
                    }
                }
                Req::Render(q, state) => {
                    last_edit = Instant::now();
                    if Some(q) != newest {
                        continue; // cancelled above
                    }
                    if document.is_none() { continue; }
                    // Guarantee progress under continuous input. After yielding
                    // once, complete the newest coalesced frame unconditionally.
                    // A mouse sample is not a reason to throw away a live
                    // frame. Coalesce queued samples after each completion.
                    // Release can still preempt it, and a new drag can
                    // interrupt an older committed render.
                    let _walk = (!finish_next_fit).then(|| {
                        if q.full { edits.begin() } else { commits.begin() }
                    });
                    let faults = if trace_fit { page_faults() } else { 0 };
                    let started = Instant::now();
                    let result = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                        (|| {
                            let doc = document.as_mut().ok_or("No photo")?;
                            if before_fit.is_some_and(|cached| cached != bounds) {
                                let frame = doc.canvas(&mut hybrid, gpu.as_mut(), &baseline_state, q, &lut, bounds)?;
                                before_fit = Some(bounds);
                                let _ = tx.send(Msg::Before { fit: bounds, frame });
                            }
                            doc.live_canvas(&mut hybrid, gpu.as_mut(), &state, q, &lut, bounds,
                                state.geometry()!=main_state.geometry())
                        })()
                    });
                    finish_next_fit = result.is_err() && lx_pipe::cancel::superseded_here();
                    if trace_fit {
                        let now = Instant::now();
                        eprintln!("fit-worker rev={} full={} queued={} gap_ms={:.2} work_ms={:.2} faults={} cancelled={} gpu={}",
                            q.rev, q.full, renders.len(), (started - previous_finish).as_secs_f64() * 1e3,
                            (now - started).as_secs_f64() * 1e3, page_faults().wrapping_sub(faults), finish_next_fit,
                            result.as_ref().is_ok_and(|f| f.info.gpu));
                        previous_finish = now;
                    }
                    let _ = tx.send(match result {
                        Ok(frame) => { main_state = *state; Msg::Frame(frame) }
                        Err(_) if finish_next_fit => Msg::Cancelled(vec![q.rev]),
                        Err(error) => Msg::RenderFailed { rev: q.rev, error },
                    });
                }
            }
        }
        if let Some((revision, frame, layers)) = thumbnail_request {
            let picture = Picture::Thumbnails(frame.w, frame.h);
            let thumbnails = gpu_job!(recovery, picture, gpu, hybrid, document, mask_thumbnails, {
                let image=frame.mask_guide();
                let mut edit=main_state.clone();
                edit.mask_layers.clone_from(&layers);
                let projected=document.as_ref().and_then(|doc| geometry::projected(&doc.source,&edit,&image).ok());
                let layers=projected.as_deref().map_or(layers.as_slice(),|s| &s.mask_layers);
                mask_thumbnails.render(image, layers, frame.mask_coverage.as_ref(), &lut)
            });
            let _ = tx.send(Msg::MaskThumbnails { revision, thumbnails });
        }
    }
}

#[cfg(test)]
mod recovery_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use lx_dtbridge::{Engine, ImageId};

    #[test]
    fn export_uses_the_develop_amount_and_preserves_v1_stock_pixels() {
        let _quiet = crate::heavy_test();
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
        let current = native_edit_root(&chart).unwrap();
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&current.encode_edit(None).unwrap()).unwrap();
        legacy["format"] = "luminexis.semantic-edit.v1".into();
        legacy.as_object_mut().unwrap().remove("sharpening");
        let legacy =
            SemanticState::decode_edit(&serde_json::to_vec(&legacy).unwrap(), None).unwrap();
        let settings = Settings { profile: OutputProfile::Rec2020, ..Settings::default() };
        let bits = |image: ImageF32| image.data.into_iter().map(f32::to_bits).collect::<Vec<_>>();
        let render = |state: Option<&SemanticState>| {
            bits(native::Document::export(&chart, state, &settings).unwrap().0)
        };
        let mut stock_state = current.clone();
        stock_state.set_sharpening(Control::Amount, 0.0);
        let stock = render(Some(&stock_state));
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
        let _quiet = crate::heavy_test();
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

pub(crate) fn make_repairs(source:Arc<lx_pipe::raw_input::RawSource>,state:&SemanticState,models:&mut crate::ai_repair::Models)->Result<crate::ai_repair::Answers,String>{
    native::Document::from_source(source)?.make_repairs(state,models)
}
