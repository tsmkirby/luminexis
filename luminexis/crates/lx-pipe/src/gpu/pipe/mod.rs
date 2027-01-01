//! Upload the working image once, then run from the edited stage downward.
//!
//! The suffix the app and the rotated-frame test use is exposure → sigmoid →
//! display. Rawprepare, temperature, highlights and colorin sit ahead of that
//! suffix and stay timestamped no-ops until their setters turn them on.
//! Sharpen, colorequal, color balance, the curves and AgX stay
//! copies until [`GpuPipe::set_sharpen`] and the other setters turn them on.
//! A pre:sigmoid working image already contains those modules; running the
//! darktable defaults again is a second grade. Intermediates stay on the device.
//! [`GpuPipe::run`] dispatches the stages [`super::plan::Plan`] marks.

use crate::gpu::allocation::CheckedBuffer as _;
mod cmte;
mod rawside;
mod geometry;
mod gamma;
mod finalscale;
mod bayer;
mod rcd;
mod hotpixels;
mod structure;
mod glow;
mod lmmse;
mod amaze;
pub use bayer::{BayerDualOptions, BayerMode};
mod xtrans;
pub use xtrans::{XTrans, XTransMode};
mod native;
mod retouch;
mod native_masks;
pub use native_masks::{MaskedExposure, NativeExposureLayer, NativeExposureMask};
pub use native::{BayerPreview, NativeOptions};

pub use rawside::RawBench;
mod stages;
mod capture_sharpen;
mod defringe;
mod fringes;
pub(crate) use fringes::{FringeWindow, Fringes};
pub use defringe::DefringeGpu;
mod shadhi;
mod lens;
mod native_lens;
mod bilateral_grid;
mod native_lab;
mod local_laplacian;
mod presence;
mod soft_proof;
pub(super) mod filmic;
mod dx12_precise;
mod filmic_recon;
mod analysis;
pub use analysis::{AnalysisGpu, AnalysisImage, AnalysisMeasurement, AnalysisMixerEdit, AnalysisMixerParams};

use std::time::{Duration, Instant};

use super::device::Core;
use super::display_ref::{EncodeLut, REC2020_TO_SRGB};
use super::plan::{Plan, Stage};
use super::pool::{Pool, IMAGE};
use super::GpuError;
use lx_core::ImageF32;
use lx_op_exposure::{black_scale, Data as ExposureData};
use lx_op_sigmoid::{rendering_matrices, Data as SigmoidData, Params as SigmoidParams};

fn grade_param_buffer(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Buffer {
    let knots = lx_chroma::wheel::wheel_knot_bases();
    let bytes = 72 + std::mem::size_of_val(&knots) + 4 * lx_grade::curve::MAX_WORDS;
    let buffer = param_buffer(device, "grade-params", bytes as u64);
    queue.write_buffer(&buffer, 72, bytemuck::cast_slice(&knots));
    buffer
}

fn upload_curve(queue: &wgpu::Queue, buffer: &wgpu::Buffer, grade: &lx_grade::GradeV1) {
    if !grade.curve.is_identity() {
        let tables = grade.curve.bake();
        queue.write_buffer(buffer, 72 + 1440 * 4, bytemuck::cast_slice(&tables.data));
    }
}

fn grade_params(grade: &lx_grade::GradeV1, width: u32, height: u32, stride: u32) -> [u32; 18] {
    let mut packed = [0; 18];
    // Bit zero bypasses the wheels. Upper bits select the user curve mode.
    let mode = if grade.curve.is_identity() { 0 } else { 1 + grade.curve.handling as u32 };
    let flags = u32::from(grade.wheels_neutral()) | (mode << 1);
    packed[..4].copy_from_slice(&[width, height, stride, flags]);
    packed[4..7].copy_from_slice(&grade.crossovers.values().map(f32::to_bits));
    for (index, value) in lx_grade::commit(grade).into_iter().flatten().enumerate() {
        packed[7 + index] = value.to_bits();
    }
    packed
}

const EXPOSURE_WGSL: &str = include_str!("../exposure.wgsl");
const SIGMOID_WGSL: &str = include_str!("../sigmoid.wgsl");
const DISPLAY_WGSL: &str = include_str!("../display.wgsl");
const COPY_WGSL: &str = include_str!("../copy.wgsl");

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ExpParams {
    black: f32,
    scale: f32,
    width: u32,
    height: u32,
    stride: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SigParams {
    white_target: f32,
    black_target: f32,
    paper_exposure: f32,
    film_fog: f32,
    film_power: f32,
    paper_power: f32,
    hue: f32,
    color_processing: u32,
    luma_cut: f32,
    one_third: f32,
    epsilon: f32,
    neg_eps: f32,
    one_plus_eps: f32,
    width: u32,
    height: u32,
    stride: u32,
    mats: [f32; 36],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DispParams {
    width: u32,
    height: u32,
    m: [f32; 9],
    stride: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CopyParams {
    width: u32,
    height: u32,
    stride: u32,
    pad: u32,
}

#[derive(Clone)]
struct StagePipe {
    layout: wgpu::BindGroupLayout,
    pipeline: LazyPipeline,
}

/// Pipeline compilation is deferred until the first dispatch. Layouts can be
/// created independently, including on adapters without shader f64 support.
#[derive(Clone)]
struct LazyPipeline {
    pipeline: std::sync::Arc<std::sync::OnceLock<wgpu::ComputePipeline>>,
    build: std::sync::Arc<dyn Fn() -> wgpu::ComputePipeline + Send + Sync>,
}

impl LazyPipeline {
    fn new(build: impl Fn() -> wgpu::ComputePipeline + Send + Sync + 'static) -> Self {
        Self { pipeline: Default::default(), build: std::sync::Arc::new(build) }
    }

    fn prewarm(&self) {
        self.pipeline.get_or_init(|| (self.build)());
    }
}

impl std::ops::Deref for LazyPipeline {
    type Target = wgpu::ComputePipeline;
    fn deref(&self) -> &Self::Target {
        self.pipeline.get_or_init(|| (self.build)())
    }
}

/// Checkpoints a later partial run still reads, plus scratch that exists only
/// while colorequal or the tail is in flight.
///
/// Steady full-resolution set: source, exposure, base, sigmoid (f32) and display
/// (u8). Sharpen's output is folded into the exposure buffer before colorequal,
/// and the working image is dropped from the device until exposure is restored.
/// Colorequal keeps five f32 planes plus a 128-row Gaussian band, and destroys
/// them before the tail allocates its ping-pong buffer. colorbalancergb and
/// rgbcurve are not retained: an edit there replays colorequal first.
struct Images {
    source: Option<wgpu::Buffer>,
    /// Padded working image. Restores `source` after colorequal without a second upload.
    source_cpu: Vec<f32>,
    exposure: wgpu::Buffer,
    /// Present only while sharpen is writing. Folded into `exposure` afterwards.
    sharpen: Option<wgpu::Buffer>,
    /// Tone equalizer output. Kept while that stage is live so a later colorin
    /// edit still reads it. Absent until the stage runs.
    tone: Option<wgpu::Buffer>,
    /// channelmixerrgb output. Kept while that stage is live.
    channelmix: Option<wgpu::Buffer>,
    base: Option<wgpu::Buffer>,
    sigmoid: Option<wgpu::Buffer>,
    display: Option<wgpu::Buffer>,
    /// AgX destination for the current tail submit. Not part of the steady set.
    ping: Option<wgpu::Buffer>,
    /// One f32 per pixel, row-padded. Sharpen's vertical pass.
    sharpen_temp: Option<wgpu::Buffer>,
    /// History USM runs in Lab. These hold the working RGB converted to Lab
    /// and the sharpened Lab before it is converted back to working RGB.
    sharpen_lab: Option<wgpu::Buffer>,
    sharpen_lab_out: Option<wgpu::Buffer>,
    ce: Option<CeScratch>,
    f32_bytes: u64,
    u8_bytes: u64,
    line_bytes: u64,
}

struct CeScratch {
    uv: wgpu::Buffer,
    corr: wgpu::Buffer,
    pack: wgpu::Buffer,
    cov: wgpu::Buffer,
    coeff: wgpu::Buffer,
    temp: wgpu::Buffer,
    /// Original rows the next Gaussian band must still read after this band is written back.
    hold: wgpu::Buffer,
    ds_uv: Option<wgpu::Buffer>,
    ds_corr: Option<wgpu::Buffer>,
    /// Bytes of one full f32 plane. The field name is historical.
    half_bytes: u64,
    temp_bytes: u64,
    hold_bytes: u64,
    ds_bytes: u64,
}

struct Timestamps {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    staging: wgpu::Buffer,
}

/// What one [`GpuPipe::run`] dispatched, and how long the device took.
pub struct RunReport {
    pub stages: Vec<Stage>,
    /// CPU time from submit through the device idle. No image readback.
    pub wall: Duration,
    /// Sum of the per-stage timestamp ranges, when the device provides them.
    pub gpu_total: Option<Duration>,
    pub stage_gpu: Vec<(Stage, Duration)>,
}

/// Bytes resident for the current frame, plus the pool's high-water mark.
pub struct GpuMemory {
    /// Bytes of the image checkpoints currently held.
    pub image_bytes: u64,
    /// LUT, uniforms, timestamp query buffers.
    pub auxiliary_bytes: u64,
    /// Pool buffers still alive, including idle scratch waiting for reuse.
    pub pool_bytes: u64,
    /// Held buffers only. Idle scratch is not included.
    pub steady_bytes: u64,
    /// High-water mark of [`Self::pool_bytes`] since the last [`GpuPipe::reset_memory_peak`].
    pub peak_pool_bytes: u64,
    /// Idle buffers are evicted to stay under this. `u64::MAX` means no cap.
    pub budget_bytes: u64,
    /// wgpu's own allocator total, when the backend reports one.
    pub allocator_bytes: Option<u64>,
}

pub struct GpuPipe {
    #[cfg(feature = "gpu-memory-test")]
    poison: Option<StagePipe>,
    core: Core,
    pool: Pool,
    plan: Plan,
    exposure_pipe: StagePipe,
    sigmoid_pipe: StagePipe,
    glow_pipe: StagePipe,
    pub(crate) hot_pixels: Option<(f32,bool)>,
    hot_pipe: StagePipe,
    repair_pipe: StagePipe,
    repairs: Option<Box<retouch::Repairs>>,
    structure_pipe: StagePipe,
    structure: f32,
    structure_gain: f32,
    structure_input: f32,
    /// The one in use first. Fit and a 100 % window or Loupe need one each.
    guidance: Vec<structure::Guidance>,
    structure_frame: (u64,[u32;2],[u32;2],usize),
    structure_work: Option<structure::Work>,
    fringe_pipes: [StagePipe; 2],
    glow:Option<glow::Glow>,
    grain_pipe: StagePipe,
    grain_field: Option<([[f32;4];7], wgpu::Buffer, wgpu::Buffer)>,
    vignette_pipe: StagePipe,
    vignette: Option<(lx_gc_effects::vignette::Plan,wgpu::Buffer)>,
    creative_pipe: StagePipe,
    creative: Option<([u8;32],f32,wgpu::Buffer,wgpu::Buffer)>,
    curve_pipe: StagePipe,
    curve: Option<([u8;32], wgpu::Buffer)>,
    display_pipe: StagePipe,
    grade_pipe: StagePipe,
    /// A driver may finish compiling the grade shader at its first submission.
    grade_submitted: std::cell::Cell<bool>,
    grade_buf: wgpu::Buffer,
    grade: lx_grade::GradeV1,
    ai_blend: StagePipe,
    ai_params: wgpu::Buffer,
    ai_inputs: [Option<native::AiInputs>; 2],
    copy_pipe: StagePipe,
    copy_buf: wgpu::Buffer,
    exp_buf: wgpu::Buffer,
    sig_buf: wgpu::Buffer,
    disp_buf: wgpu::Buffer,
    lut_buf: wgpu::Buffer,
    timestamps: Option<Timestamps>,
    display_readback: Option<wgpu::Buffer>,
    linear_readback: Vec<wgpu::Buffer>,
    display_hash_pipeline: std::sync::OnceLock<wgpu::ComputePipeline>,
    display_hash_acc: Option<wgpu::Buffer>,
    display_hash_readback: Option<wgpu::Buffer>,
    native_trace: Option<std::path::PathBuf>,
    presentation_pipeline: std::sync::OnceLock<wgpu::ComputePipeline>,
    images: Option<Images>,
    binds: Option<Binds>,
    width: u32,
    height: u32,
    /// Pixel stride of every f32 image. Rounded up to a multiple of 16 so each
    /// row starts on a 256-byte boundary. Logical width stays `width`.
    stride: u32,
    exposure: ExposureData,
    sigmoid: SigmoidData,
    twins: stages::Twins,
    capture_sharpen: capture_sharpen::Pipelines,
    sharpening: Option<capture_sharpen::Settings>,
    filmic: Option<filmic::FilmicStage>,
    filmic_tables: Option<filmic::Tables>,
    filmic_pipelines: [Option<StagePipe>; 2],
    filmic_recon: Option<filmic_recon::ReconPipes>,
    raw: rawside::RawTwins,
    geometry: Option<StagePipe>,
    ashift: Option<StagePipe>,
    rotatepixels: Option<StagePipe>,
    gamma: Option<StagePipe>,
    finalscale: Option<StagePipe>,
    rcd: Option<(StagePipe, StagePipe)>,
    ppg_median: Option<StagePipe>,
    ppg_render: Option<StagePipe>,
    bayer_sampling: Option<StagePipe>,
    lmmse: Option<(StagePipe, wgpu::Buffer)>,
    amaze: Option<StagePipe>,
    xtrans: xtrans::Pipelines,
    last_twin_time: Duration,
    native: Option<native::NativeInput>,
    native_display: Option<native::NativeDisplay>,
    native_running: bool,
    native_history_uses_sigmoid: bool,
    native_exposure_layers: Option<native_masks::ExposureLayers>,
    /// A demosaic for a smaller view that needs a larger plane runs in bands.
    demosaic_plane_limit: u64,
    grouped_mask_kernels: std::sync::Arc<std::sync::OnceLock<std::sync::Arc<super::ColorMaskKernels>>>,
    grouped_coverage: Option<native_masks::GroupedCoverage>,
    noise_kernel: std::sync::Arc<std::sync::OnceLock<std::sync::Arc<super::DenoiseProfile>>>,
    grouped_camera: Option<native::GroupedCamera>,
    detail_camera: Option<native::GroupedCamera>,
    glow_camera: Option<native::GroupedCamera>,
    native_prefix: Option<native::NativePrefix>,
    native_camera_key: u64,
    resident_display: bool,
    haze_window: Option<[u32; 4]>,
    clarity_window: Option<[u32; 4]>,
    haze_runs: u64,
    sensor_key: Option<u64>,
    recovered_sensor: Option<(u64, wgpu::Buffer)>,
    warp_sensor: Option<(u64, wgpu::Buffer)>,
    native_prefix_key: u64,
    native_camera_renders: u64,
    /// The frame is one export band. No later edit resumes from it, so the
    /// camera, prefix and pre-tail checkpoints are neither copied nor kept.
    transient_frame: bool,
    /// The band is read once, for an export. It can retire full-sensor scratch,
    /// convert in place and hand off the tail.
    one_shot_band: bool,
    /// The demosaic in progress is resized right after and never leaves the graph.
    demosaic_is_scratch: bool,
    /// Every whole picture on this pipe is rendered once and read back.
    export_only: bool,
    /// True after a native colour graph has left later-stage images resident.
    native_suffix_ready: bool,
    /// Sharpen/pre-colorequal image. Colorbalance and rgbcurve overwrite
    /// `exposure`, so a later-stage edit restores this checkpoint first.
    native_pre_tail: Option<wgpu::Buffer>,
    native_colorout: Option<StagePipe>,
    shadhi_gaussian: shadhi::GaussianPipelines,
    lens: lens::Pipelines,
    bilateral_grid: bilateral_grid::Pipelines,
    presence: presence::Kernels,
    native_lab: native_lab::Pipelines,
    local_laplacian: local_laplacian::Pipelines,
    soft_proof: soft_proof::State,
    native_scaled: Option<native::NativeDisplay>,
    cmte: cmte::CmTe,
    tone_scratch: Option<cmte::ToneScratch>,
    luma_cut: f32,
    uploads: u64,
    aux_bytes: u64,
    /// `eval_*` borrowed colorequal scratch instead of allocating a pair.
    scratch_borrowed: bool,
}

struct Binds {
    sigmoid: wgpu::BindGroup,
    display: Option<wgpu::BindGroup>,
    colorbalance: wgpu::BindGroup,
    rgbcurve: wgpu::BindGroup,
    basecurve: wgpu::BindGroup,
    agx: wgpu::BindGroup,
    grade: wgpu::BindGroup,
}

impl GpuPipe {
    pub fn new() -> Result<Self, GpuError> {
        Self::with_core(Core::headless()?)
    }

    pub fn with_core(core: Core) -> Result<Self, GpuError> {
        pollster::block_on(Self::open(core))
    }

    async fn open(core: Core) -> Result<Self, GpuError> {
        let device = &core.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let exposure_pipe = build_stage_cached(device, "exposure", EXPOSURE_WGSL, "cs", &[(0, true), (1, false), (2, true)], false, core.pipeline_cache.clone());
        let structure_pipe = build_stage_cached(device,"Structure",include_str!("../structure.wgsl"),"cs",
            &[(0,true),(1,false),(2,false),(3,false),(4,false),(5,false)],true,core.pipeline_cache.clone());
        let repair_pipe = build_stage_cached(device,"Heal and clone",include_str!("../retouch.wgsl"),"cs",
            &[(0,false),(1,true)],false,core.pipeline_cache.clone());
        let hot_pipe = build_stage_cached(device,"hot pixels",include_str!("../hotpixels.wgsl"),"cs",
            &[(0,true),(1,true),(2,false)],false,core.pipeline_cache.clone());
        let fringe_pipes = ["cs", "blur"].map(|entry| build_stage_cached(device, "colour fringes",
            include_str!("../fringes.wgsl"), entry,
            &[(0, true), (1, false), (2, false), (3, false), (4, false)], false, core.pipeline_cache.clone()));
        let glow_pipe=build_stage_cached(device,"glow",include_str!("../glow.wgsl"),"cs",&[(0,false),(1,true),(2,false),(3,false),(4,true)],false,core.pipeline_cache.clone());
        let grain_pipe=build_stage_cached(device,"grain",include_str!("../grain.wgsl"),"cs",&[(0,false),(1,true),(2,false)],true,core.pipeline_cache.clone());
        let vignette_pipe=build_stage_cached(device,"vignette",include_str!("../vignette.wgsl"),"cs",&[(0,false),(1,true),(2,true)],false,core.pipeline_cache.clone());
        let creative_pipe = build_stage_cached(device,"creative-look",
            concat!(include_str!("../camera_look.wgsl"),"\n",include_str!("../creative.wgsl")),
            "creative",&[(0,false),(1,true),(2,true),(3,true)],true,core.pipeline_cache.clone());
        let curve_pipe = build_stage_cached(device, "profile-curve", include_str!("../profile_curve.wgsl"),
            "cs", &[(0,true),(1,false),(2,true),(3,true)], true, core.pipeline_cache.clone());
        let sigmoid_pipe = build_stage_cached(device, "sigmoid", SIGMOID_WGSL, "cs", &[(0, true), (1, false), (2, true)], false, core.pipeline_cache.clone());
        let display_pipe = build_stage_cached(device, "display", DISPLAY_WGSL, "cs", &[(0, true), (1, false), (2, true), (3, true)], false, core.pipeline_cache.clone());
        let grade_pipe = build_stage_cached(device, "lx-grade", include_str!("../grade.wgsl"), "grade_in_place", &[(1, false), (2, true)], true, core.pipeline_cache.clone());
        let grade_buf = grade_param_buffer(device, &core.queue);
        let ai_blend = build_stage_cached(device, "AI camera blend", include_str!("ai_blend.wgsl"),
            "cs", &[(0,true), (1,true), (2,false), (3,true)], true, core.pipeline_cache.clone());
        let ai_params = param_buffer(device, "AI amounts", 16);
        let copy_pipe = build_stage_cached(device, "copy", COPY_WGSL, "cs", &[(0, true), (1, false), (2, true)], false, core.pipeline_cache.clone());
        let twins = stages::Twins::new(&core);
        let raw = rawside::RawTwins::new(device, core.pipeline_cache.as_ref());
        let cmte = cmte::CmTe::new(device, &core.queue, core.pipeline_cache.as_ref());
        if let Some(err) = scope.pop().await {
            return Err(GpuError::Message(err.to_string()));
        }

        let exp_buf = param_buffer(device, "exposure-params", std::mem::size_of::<ExpParams>() as u64);
        let sig_buf = param_buffer(device, "sigmoid-params", std::mem::size_of::<SigParams>() as u64);
        let disp_buf = param_buffer(device, "display-params", std::mem::size_of::<DispParams>() as u64);
        let copy_buf = param_buffer(device, "copy-params", std::mem::size_of::<CopyParams>() as u64);
        let table = EncodeLut::new().gpu_table();
        let lut_bytes = (table.len() * std::mem::size_of::<u32>()) as u64;
        let lut_buf = param_buffer(device, "display-lut", lut_bytes);
        core.queue.write_buffer(&lut_buf, 0, bytemuck::cast_slice(&table));

        let timestamps = if core.timestamps {
            Some(Timestamps {
                set: device.create_query_set(&wgpu::QuerySetDescriptor {
                    label: Some("lx-pipe timestamps"),
                    ty: wgpu::QueryType::Timestamp,
                    count: 34,
                }),
                resolve: device.checked_buffer(&wgpu::BufferDescriptor {
                    label: Some("lx-pipe timestamp resolve"),
                    size: 272,
                    usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                }),
                staging: device.checked_buffer(&wgpu::BufferDescriptor {
                    label: Some("lx-pipe timestamp read"),
                    size: 272,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
            })
        } else {
            None
        };
        let mut aux = std::mem::size_of::<ExpParams>() as u64
            + std::mem::size_of::<SigParams>() as u64
            + std::mem::size_of::<DispParams>() as u64
            + std::mem::size_of::<CopyParams>() as u64
            + lut_bytes + 72;
        if timestamps.is_some() {
            aux += 544;
        }

        let exposure = ExposureData::from_committed(0.0, 0.0, 50.0, -4.0, false);
        let sigmoid = lx_op_sigmoid::commit_params(&SigmoidParams::default());
        let mut plan = Plan::new();
        let (black, scale) = black_scale(&exposure);
        plan.set_exposure(u64::from(black.to_bits()) | (u64::from(scale.to_bits()) << 32));
        plan.set_sigmoid(sigmoid_key(&sigmoid));
        twins.seed(&mut plan);
        aux += twins.aux_bytes;
        aux += raw.aux_bytes();
        aux += cmte.aux;

        let demosaic_plane_limit = u64::from(core.device.limits().max_storage_buffer_binding_size);
        Ok(Self {
            pool: Pool::new(),
            #[cfg(feature = "gpu-memory-test")]
            poison: std::env::var_os("LX_TEST_POOL_NAN").map(|_| build_stage(
                &core.device, "poison recycled plane",
                r#"@group(0) @binding(0) var<storage,read_write> words: array<u32>;
                   @compute @workgroup_size(256)
                   fn fill(@builtin(global_invocation_id) id: vec3<u32>) {
                       let i = id.x + id.y * 4194304u;
                       if i < arrayLength(&words) { words[i] = 0x7fc00000u; }
                   }"#, "fill", &[(0, false)])),
            core,
            plan,
            exposure_pipe,
            sigmoid_pipe,
            repair_pipe, repairs: None,
            hot_pixels: None, hot_pipe, structure_pipe, structure: 0., structure_gain: 1., structure_input: 1., structure_work: None, guidance: Vec::new(), structure_frame: Default::default(),
            glow_pipe,fringe_pipes,glow:None,grain_field:None,grain_pipe,vignette_pipe,vignette:None,
            creative_pipe,creative:None,
            curve_pipe, curve: None,
            display_pipe,
            grade_pipe,
            grade_submitted: std::cell::Cell::new(false),
            grade_buf,
            grade: Default::default(),
            ai_blend,
            ai_params,
            ai_inputs: [None, None],
            copy_pipe,
            copy_buf,
            exp_buf,
            sig_buf,
            disp_buf,
            lut_buf,
            timestamps,
            display_readback: None,
            linear_readback: Vec::new(),
            display_hash_pipeline: Default::default(),
            display_hash_acc: None,
            display_hash_readback: None,
            native_trace: None,
            presentation_pipeline: Default::default(),
            images: None,
            binds: None,
            width: 0,
            height: 0,
            stride: 0,
            exposure,
            sigmoid,
            twins,
            capture_sharpen: Default::default(),
            sharpening: None,
            filmic: None,
            filmic_tables: None,
            filmic_pipelines: [None,None],
            filmic_recon: None,
            raw,
            geometry: None,
            ashift: None,
            rotatepixels: None,
            gamma: None,
            finalscale: None,
            rcd: None,
            ppg_median: None,
            ppg_render: None,
            bayer_sampling: None,
            lmmse: None,
            amaze: None,
            xtrans: xtrans::Pipelines::default(),
            last_twin_time: Duration::ZERO,
            native: None,
            native_display: None,
            native_running: false,
            native_history_uses_sigmoid: true,
            native_exposure_layers: None,
            demosaic_plane_limit,
            grouped_mask_kernels: Default::default(),
            grouped_coverage: None,
            noise_kernel: Default::default(),
            grouped_camera: None,
            detail_camera: None,
            glow_camera: None,
            native_prefix: None,
            native_camera_key: 0,
            resident_display: false,
            haze_window: None,
            clarity_window: None,
            haze_runs: 0,
            sensor_key: None,
            recovered_sensor: None,
            warp_sensor: None,
            native_prefix_key: 0,
            native_camera_renders: 0,
            transient_frame: false,
            one_shot_band: false,
            demosaic_is_scratch: false,
            export_only: false,
            native_suffix_ready: false,
            native_pre_tail: None,
            native_colorout: None,
            shadhi_gaussian: Default::default(),
            lens: Default::default(),
            bilateral_grid: Default::default(),
            presence: Default::default(),
            native_lab: Default::default(),
            local_laplacian: Default::default(),
            soft_proof: Default::default(),
            native_scaled: None,
            cmte,
            tone_scratch: None,
            luma_cut: luma_cut(),
            uploads: 0,
            aux_bytes: aux,
            scratch_borrowed: false,
        })
    }

    fn require_f64(&self, _stage: &str) -> Result<(), GpuError> {
        // DX12 has no SHADER_F64. The twins now run in pinned f32/df64.
        Ok(())
    }

    pub fn adapter_line(&self) -> String {
        format!(
            "{} {:?} {:?}",
            self.core.info.name, self.core.info.device_type, self.core.info.backend
        )
    }

    /// Shared device for export-time mask composition on this pipe.
    pub fn core(&self) -> &super::Core {
        &self.core
    }

    pub fn uploads(&self) -> u64 {
        self.uploads
    }

    pub fn width(&self) -> u32 {
        self.native_display.as_ref().map_or(self.width, |display| display.width)
    }

    pub fn height(&self) -> u32 {
        self.native_display.as_ref().map_or(self.height, |display| display.height)
    }

    pub fn upload_image(&mut self, image: &ImageF32) -> Result<(), GpuError> {
        if image.channels != 4 {
            return Err(GpuError::Message(format!(
                "working image has {} channels, the pipe wants 4",
                image.channels
            )));
        }
        self.upload_rgba(&image.data, image.w, image.h)
    }

    /// Seed the existing post-sigmoid checkpoint with an already mapped
    /// linear Rec.2020 image. The grade/display suffix can then run without
    /// replaying the bridge's upstream modules.
    pub fn upload_mapped_image(&mut self, image: &ImageF32) -> Result<(), GpuError> {
        if image.channels != 4 {
            return Err(GpuError::Message("mapped image must be RGBA".into()));
        }
        rgba_bytes(&image.data, image.w, image.h)?;
        self.clear_native();
        self.set_profile_curve(None);
        self.ensure_images(image.w, image.h)?;
        self.disable_filmic();
        self.twins.live[stages::LIVE_AGX] = false;
        self.alloc_tail()?;
        let padded = super::layout::pad_rows(&image.data, image.w, image.h, self.stride);
        let mapped = self.images.as_ref().unwrap().sigmoid.as_ref().unwrap();
        self.core.queue.write_buffer(mapped, 0, bytemuck::cast_slice(&padded));
        // Older mapper parameter keys are retained, but all upstream stages
        // are already represented in this checkpoint.
        self.plan.take();
        self.plan.touch(Stage::Agx);
        self.uploads += 1;
        Ok(())
    }

    pub fn upload_rgba(&mut self, rgba: &[f32], width: u32, height: u32) -> Result<(), GpuError> {
        let need = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| GpuError::Message("image dimensions overflow".into()))?;
        if rgba.len() != need {
            return Err(GpuError::Message(format!(
                "rgba len {} != {width}*{height}*4",
                rgba.len()
            )));
        }
        if width == 0 || height == 0 {
            return Err(GpuError::Message("empty working image".into()));
        }
        self.clear_native();
        self.set_profile_curve(None);
        self.ensure_images(width, height)?;
        self.alloc_source_if_missing()?;
        let padded = super::layout::pad_rows(rgba, width, height, self.stride);
        let source = self.images.as_ref().unwrap().source.as_ref().expect("working image");
        self.core.queue.write_buffer(source, 0, bytemuck::cast_slice(&padded));
        self.images.as_mut().unwrap().source_cpu = padded;
        self.uploads += 1;
        self.plan.source_replaced();
        Ok(())
    }

    pub fn set_exposure(&mut self, data: &ExposureData) -> Result<(), GpuError> {
        if data.deflicker {
            return Err(GpuError::Message(
                "exposure deflicker has no GPU twin; the CPU port declines it too".into(),
            ));
        }
        let (black, scale) = black_scale(data);
        let key = u64::from(black.to_bits()) | (u64::from(scale.to_bits()) << 32);
        self.exposure = *data;
        self.plan.set_exposure(key);
        Ok(())
    }

    pub fn set_sigmoid(&mut self, data: &SigmoidData) {
        self.disable_filmic();
        let key = sigmoid_key(data);
        self.sigmoid = *data;
        self.plan.set_sigmoid(key);
    }

    /// The mapper output is transient, so changing grade replays the last mapper.
    pub fn set_grade(&mut self, grade: lx_grade::GradeV1) {
        if self.grade != grade {
            if self.grade.curve != grade.curve {
                upload_curve(&self.core.queue, &self.grade_buf, &grade);
            }
            self.grade = grade;
            self.plan.touch(Stage::Agx);
        }
    }

    /// Dispatch dirty stages. Does not read the image back.
    pub fn run(&mut self) -> Result<RunReport, GpuError> {
        self.pool.mixer_clarity = self.resident_display && self.native_lab.clarity_key.is_some()
            && self.twins.live[stages::LIVE_CE];
        self.pool.next_frame();
        if self.native.is_some() { return self.run_native(); }
        self.run_graph(false, false, None)
    }

    fn run_graph(
        &mut self,
        defer_grade: bool,
        linear_output: bool,
        pre_mixer: Option<&mut Option<ImageF32>>,
    ) -> Result<RunReport, GpuError> {
        if self.images.is_none() {
            return Err(GpuError::Message("upload a working image before running".into()));
        }
        if self.native_running {
            // Exposure has read the camera picture. Colorin takes its plane.
            self.recycle_images_plane(|images| &mut images.source);
        }
        self.prepare_raw_graph()?;
        let stages = self.plan.take();
        if stages.is_empty() {
            return Ok(RunReport {
                stages,
                wall: Duration::ZERO,
                gpu_total: None,
                stage_gpu: Vec::new(),
            });
        }
        // colorbalancergb, rgbcurve and their outputs are not kept. An edit
        // there replays from colorequal, which still has sharpen's image.
        // The reported stage list stays the plan's list.
        let mut work = Vec::new();
        if let Some(first) = stages.first().copied() {
            if (Stage::ColorBalanceRgb..=Stage::BaseCurve).contains(&first) {
                work.push(Stage::ColorEqual);
                if first > Stage::ColorBalanceRgb {
                    work.push(Stage::ColorBalanceRgb);
                }
                if first > Stage::RgbCurve {
                    work.push(Stage::RgbCurve);
                }
            }
        }
        work.extend_from_slice(&stages);
        if defer_grade {
            work.retain(|stage| *stage != Stage::Grade);
        }
        if linear_output {
            work.retain(|stage| *stage != Stage::Display);
        }
        if work.contains(&Stage::Agx) && self.filmic.is_none() && self.twins.live[stages::LIVE_AGX] && self.twins.agx_precise {
            if let Err(err) = self.require_f64("agx") {
                self.plan.touch(stages[0]);
                return Err(err);
            }
        }
        if work.first().is_some_and(|stage| *stage < Stage::Agx) {
            self.binds = None;
        }
        if self.native_running && work.contains(&Stage::ColorEqual) {
            // The mixer allocates its plane before the first submission.
            self.binds = None;
            self.recycle_images_plane(|images| &mut images.ping);
        }
        if let Err(err) = self.prepare_cmte(&work) {
            self.plan.touch(stages[0]);
            return Err(err);
        }

        crate::cancel::check_gpu()?;
        let mut wall = Duration::ZERO;
        let mut stage_gpu = Vec::new();
        let clobber = work.iter().any(|stage| {
            matches!(stage, Stage::ColorEqual | Stage::RgbCurve)
        });
        if let Some(at) = work.iter().position(|stage| *stage == Stage::ColorEqual) {
            // Keep the tail buffers warm. Colour Equalizer scratch stays allocated
            // across interactive edits so each frame does not destroy and recreate
            // five full planes and then poll the device.
            // A colour edit does not list sharpen. Replay it so colorequal still
            // reads the sharpened image, and keep it out of the reported timestamps.
            // A native frame that resumes here has its sharpened image in the
            // exposure buffer already, copied back from the pre-tail checkpoint.
            let mut head = work[..at].to_vec();
            let resumed = self.native_running && head.is_empty();
            // Native history sharpening can be an identity copy after the
            // channel mixer. Its output takes ownership of that plane.
            let move_mixed = self.native_running && !resumed && self.cm_output().is_some()
                && (!self.twins.live[stages::LIVE_SHARP] || self.sharpening.is_some());
            if !resumed {
                if move_mixed {
                    head.retain(|s| *s != Stage::Sharpen);
                } else if !head.contains(&Stage::Sharpen) {
                    head.insert(0, Stage::Sharpen);
                }
                if !move_mixed { self.prepare_history_sharpen()?; }
                crate::cancel::check_gpu()?;
                let (part, gpu) = self.submit(&head, &stages)?;
                wall += part;
                stage_gpu.extend(gpu);
            }
            self.finish_cmte();
            if let Some(working) = self.colorin_output() {
                self.trace_native_stage("lab-to-working", &working, [self.width, self.height, self.stride, 4])?;
            }
            if let Some(mixed) = &self.images.as_ref().expect("native frame").channelmix {
                self.trace_native_stage("channelmixerrgb", mixed, [self.width, self.height, self.stride, 4])?;
            }
            if !resumed {
                if move_mixed {
                    self.recycle_images_plane(|images| &mut images.sharpen);
                    let images = self.images.as_mut().unwrap();
                    images.sharpen = images.channelmix.take();
                }
                self.fold_sharpen_into_exposure();
            }
            if self.native_running {
                // Edits resume from the colour-in prefix or the pre-tail
                // checkpoint. Nothing reads these again, so the tail and the
                // Lab stages take over their planes.
                self.recycle_images_plane(|images| &mut images.channelmix);
                self.recycle_colorin();
            }
            if self.native_running && !self.transient_frame && !resumed {
                self.store_native_pre_tail();
            }
            if self.native_running {
                self.run_texture()?;
            }
            if self.twins.live[stages::LIVE_SHARP] {
                self.free_sharpen_temp();
            }
            if let Some(frame) = pre_mixer {
                *frame = Some(ImageF32 {
                    w: self.width,
                    h: self.height,
                    channels: 4,
                    data: self.read_plane(|images| &images.exposure)?,
                });
            }
            // A suffix frame (exposure + sigmoid only) must not allocate the
            // guided-filter scratch or run colorequal's defaults over a
            // working image that already includes that module.
            if self.twins.live[stages::LIVE_CE] {
                if !self.native_running && self.sharpening.is_none() { self.park_source(); }
                self.alloc_ce()?;
                crate::cancel::check_gpu()?;
                let (part, gpu) = self.submit(&[Stage::ColorEqual], &stages)?;
                wall += part;
                stage_gpu.extend(gpu);
                let output = &self.images.as_ref().expect("native frame").exposure;
                self.trace_native_stage("colorequal", output, [self.width, self.height, self.stride, 4])?;
                if self.native_running && self.native_prefix_key == 0 && self.native_camera_key != 0 {
                    // The pyramid and tail can borrow the Mixer planes.
                    if let Some(ce) = self.images.as_mut().and_then(|images| images.ce.take()) {
                        for buf in [Some(ce.uv), Some(ce.corr), Some(ce.pack), Some(ce.cov),
                            Some(ce.coeff), Some(ce.temp), Some(ce.hold), ce.ds_uv, ce.ds_corr]
                            .into_iter().flatten()
                        {
                            let bytes = buf.size();
                            self.pool.recycle(buf, bytes, IMAGE);
                        }
                    }
                }
            }
            // Native colour passes alternate exposure -> ping -> exposure.
            // The next three passes follow the same pattern. Scene effects
            // before a live base curve need a distinct third plane.
            let compact = self.native_running && self.native_trace.is_none()
                && self.glow.is_none() && self.vignette.is_none()
                && self.images.as_ref().is_some_and(|i| i.base.is_none() && i.sigmoid.is_none());
            if compact {
                crate::cancel::check_gpu()?;
                self.alloc_tail_outputs()?;
                let images = self.images.as_mut().unwrap();
                images.base = images.ping.clone();
                images.sigmoid = Some(images.exposure.clone());
                self.binds = None;
                let result = self.ensure_bound().and_then(|_| self.submit(&work[at + 1..], &stages));
                // Remove both aliases even on cancellation, before recycling.
                let images = self.images.as_mut().unwrap();
                images.base = None;
                images.sigmoid = None;
                // The deferred grade still uses the ping bind group.
                let (part, gpu) = result?;
                wall += part;
                stage_gpu.extend(gpu);
            } else {
                self.alloc_tail()?;
                self.ensure_bound()?;
                let mut tail = &work[at + 1..];
                if self.native_trace.is_some() {
                    if let Some(index) = tail.iter().position(|stage| *stage == Stage::ColorBalanceRgb) {
                        let (part, gpu) = self.submit(&tail[..=index], &stages)?;
                        wall += part;
                        stage_gpu.extend(gpu);
                        let output = self.images.as_ref().and_then(|images| images.ping.as_ref())
                            .expect("color balance output");
                        self.trace_native_stage("colorbalancergb", output, [self.width, self.height, self.stride, 4])?;
                        tail = &tail[index + 1..];
                    }
                }
                crate::cancel::check_gpu()?;
                let (part, gpu) = self.submit(tail, &stages)?;
                wall += part;
                stage_gpu.extend(gpu);
            }
        } else {
            if work.contains(&Stage::Sharpen) {
                self.prepare_history_sharpen()?;
            }
            if self.native_running && !self.transient_frame {
                self.store_native_pre_tail();
            }
            self.alloc_tail()?;
            self.ensure_bound()?;
            crate::cancel::check_gpu()?;
            let (part, gpu) = self.submit(&work, &stages)?;
            wall += part;
            stage_gpu.extend(gpu);
        }
        if self.native_trace.is_some() {
            let images = self.images.as_ref().expect("native frame");
            let extent = [self.width, self.height, self.stride, 4];
            if self.native_history_uses_sigmoid {
                if let Some(frame) = &images.sigmoid {
                    self.trace_native_stage("sigmoid", frame, extent)?;
                }
            } else if let Some(frame) = &images.ping {
                self.trace_native_stage("agx", frame, extent)?;
            }
        }
        if self.native_running {
            // The finished tail is in the ping. The next frame allocates these
            // again, normally from the idle planes of this one.
            self.recycle_images_plane(|images| &mut images.base);
            self.recycle_images_plane(|images| &mut images.sigmoid);
        } else if clobber {
            self.restore_source()?;
            let (part, _) = self.submit(&[Stage::Exposure], &[])?;
            wall += part;
        }
        // Keep the tail allocation warm across active wheel edits.
        if self.grade.is_identity() && !self.native_running {
            self.free_ping();
        }
        self.finish_cmte();
        let gpu_total = if stage_gpu.is_empty() {
            None
        } else {
            Some(stage_gpu.iter().map(|(_, d)| *d).fold(Duration::ZERO, |a, b| a + b))
        };
        Ok(RunReport { stages, wall, gpu_total, stage_gpu })
    }

    fn submit(&self, work: &[Stage], timed: &[Stage]) -> Result<(Duration, Vec<(Stage, Duration)>), GpuError> {
        if !self.grade.is_identity() {
            if let Some(at) = work.iter().position(|&stage| stage == Stage::Grade) {
                let (mut wall, mut times) = self.submit_batch(&work[..at], timed)?;
                let started = Instant::now();
                let group = &self.binds.as_ref().expect("grade bound").grade;
                // Bound each submission to 64 former tiles. Even full frames
                // are broken into short bands, with the existing 100 ms guard.
                let rows = (1_048_576 / self.width).max(1);
                let mut params = grade_params(&self.grade, self.width, self.height, self.stride);
                let mut gpu_time = self.timestamps.as_ref().map(|_| Duration::ZERO);
                for row in (0..self.height).step_by(rows as usize) {
                    let count = rows.min(self.height - row);
                    params[16] = row;
                    params[17] = count;
                    self.core.queue.write_buffer(&self.grade_buf, 0, bytemuck::cast_slice(&params));
                    let mut encoder = self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("lx-grade band"),
                    });
                    {
                        let timestamp_writes = self.timestamps.as_ref().map(|ts| wgpu::ComputePassTimestampWrites {
                            query_set: &ts.set,
                            beginning_of_pass_write_index: Some(0),
                            end_of_pass_write_index: Some(1),
                        });
                        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                            label: Some("lx-grade"), timestamp_writes,
                        });
                        pass.set_pipeline(&self.grade_pipe.pipeline);
                        pass.set_bind_group(0, group, &[]);
                        pass.dispatch_workgroups(self.width.div_ceil(16), count, 1);
                    }
                    if let Some(ts) = self.timestamps.as_ref() {
                        encoder.resolve_query_set(&ts.set, 0..2, &ts.resolve, 0);
                        encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, 16);
                    }
                    let tile_started = Instant::now();
                    let submission = self.core.queue.submit([encoder.finish()]);
                    let tile_times = if self.timestamps.is_some() {
                        self.read_timestamps(&[Stage::Grade], 2, submission)?
                    } else {
                        if !self.grade.wheels_neutral() {
                            self.core.try_wait(Some(submission))?;
                        }
                        Vec::new()
                    };
                    let waited = tile_started.elapsed();
                    let elapsed = tile_times.first().map(|(_, duration)| *duration);
                    // The first wait can include that compile, which is not GPU
                    // time. Its measured GPU time still counts, and so does every
                    // later wait.
                    let compiled = self.grade_submitted.replace(true);
                    let limit = Duration::from_millis(100);
                    if elapsed.is_some_and(|gpu| gpu >= limit) || (compiled && waited >= limit) {
                        return Err(GpuError::Message("Live grading tile exceeded 100 ms".into()));
                    }
                    gpu_time = gpu_time.zip(elapsed).map(|(total, duration)| total + duration);
                }
                if timed.contains(&Stage::Grade) {
                    if let Some(duration) = gpu_time {
                        times.push((Stage::Grade, duration));
                    }
                }
                wall += started.elapsed();
                let (part, tail) = self.submit_batch(&work[at + 1..], timed)?;
                wall += part;
                times.extend(tail);
                return Ok((wall, times));
            }
        }
        self.submit_batch(work, timed)
    }

    fn submit_batch(&self, work: &[Stage], timed: &[Stage]) -> Result<(Duration, Vec<(Stage, Duration)>), GpuError> {
        if work.is_empty() {
            return Ok((Duration::ZERO, Vec::new()));
        }
        self.write_params(work);
        let mut encoder = self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("lx-pipe frame"),
        });
        let mut query_index = 0u32;
        let profile = self.profile_native_submission();
        let mut timed_here = Vec::new();
        let mut reconstructed = None;
        for stage in work {
            let stamp = profile && timed.contains(stage) && self.timestamps.is_some();
            let (begin, end) = if stamp {
                let begin = query_index;
                query_index += 2;
                timed_here.push(*stage);
                (Some(begin), Some(begin + 1))
            } else {
                (None, None)
            };
            // Preserve the RGB curve checkpoint. Ping is free between RGB curve
            // and AgX and can hold a scene-adjusted input to a live base curve.
            let before_base = self.native_running && *stage == Stage::BaseCurve
                && self.twins.live[stages::LIVE_BASE]
                && (self.glow.is_some() || self.vignette.as_ref().is_some_and(|(p,_)|p.scene()));
            if before_base {
                let images=self.images.as_ref().unwrap();
                self.encode_copy(&mut encoder,&images.exposure,images.ping.as_ref().unwrap(),None,None);
            } else {
                self.encode(&mut encoder, *stage, begin, end, &mut reconstructed);
            }
            if self.native_running && *stage==if self.filmic.is_some(){Stage::Filmic}else{Stage::Agx}
                && let Some((_,_,params,cells))=&self.creative {
                let dst=self.images.as_ref().unwrap().ping.as_ref().unwrap();
                let group=bind_n(&self.core.device,&self.creative_pipe.layout,&[dst,params,cells,&self.copy_buf]);
                let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("creative-look"),timestamp_writes:None});
                pass.set_pipeline(&self.creative_pipe.pipeline);
                pass.set_bind_group(0,&group,&[]);
                pass.dispatch_workgroups(self.width.div_ceil(16),self.height.div_ceil(16),1);
            }
            if self.native_running && *stage==Stage::BaseCurve && self.glow.is_some() {
                let images=self.images.as_ref().unwrap();
                self.encode_glow(&mut encoder,if before_base {&images.ping}else{&images.base}.as_ref().unwrap());
            }
            if self.native_running && let Some((plan,params))=&self.vignette {
                let when=if plan.scene(){Stage::BaseCurve}else if self.filmic.is_some(){Stage::Filmic}else{Stage::Agx};
                if *stage==when {
                    let images=self.images.as_ref().unwrap();
                    let dst=if plan.scene() && !before_base {&images.base}else{&images.ping};
                    let group=bind_n(&self.core.device,&self.vignette_pipe.layout,&[dst.as_ref().unwrap(),params,&self.copy_buf]);
                    let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("vignette"),timestamp_writes:None});
                    pass.set_pipeline(&self.vignette_pipe.pipeline);
                    pass.set_bind_group(0,&group,&[]);
                    pass.dispatch_workgroups(self.width.div_ceil(16),self.height.div_ceil(16),1);
                }
            }
            if before_base {
                let images=self.images.as_ref().unwrap();
                let src=images.ping.as_ref().unwrap();
                let dst=images.base.as_ref().unwrap();
                if !self.twins.encode_base_fusion(&self.core.device,&mut encoder,src,dst,self.width,self.height,self.stride,
                    begin.zip(self.timestamps.as_ref()).map(|(i,t)|(&t.set,i)),end.zip(self.timestamps.as_ref()).map(|(i,t)|(&t.set,i))) {
                    let group=bind_n(&self.core.device,&self.twins.base.layout,&[src,dst,&self.twins.base_lut,&self.twins.base_params]);
                    self.record(&mut encoder,&self.twins.base.pipeline,&group,self.width.div_ceil(16),self.height.div_ceil(16),begin,end);
                }
            }
        }
        if let Some(ts) = self.timestamps.as_ref() {
            if query_index > 0 {
                let bytes = u64::from(query_index) * 8;
                encoder.resolve_query_set(&ts.set, 0..query_index, &ts.resolve, 0);
                encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, bytes);
            }
        }
        let t0 = Instant::now();
        let submission = self.core.queue.submit([encoder.finish()]);
        if let Some(frame) = reconstructed {
            *self.filmic_recon.as_ref().unwrap().kept.lock().unwrap() = Some(frame);
        }
        // Native intermediates stay on this queue. The terminal readback
        // or presentation fence still observes completion and device loss.
        if !profile { return Ok((t0.elapsed(), Vec::new())); }
        let stage_gpu = self.read_timestamps(&timed_here, query_index, submission)?;
        let wall = t0.elapsed();
        Ok((wall, stage_gpu))
    }

    pub fn read_exposure(&self) -> Result<Vec<f32>, GpuError> {
        self.read_plane(|images| &images.exposure)
    }

    pub fn read_sharpen(&self) -> Result<Vec<f32>, GpuError> {
        self.read_optional(|images| images.sharpen.as_ref(), "sharpen")
    }

    pub fn read_colorequal(&self) -> Result<Vec<f32>, GpuError> {
        // `eval_colorequal` leaves the filtered image in the exposure buffer.
        self.read_plane(|images| &images.exposure)
    }

    pub fn read_colorbalance(&self) -> Result<Vec<f32>, GpuError> {
        Err(GpuError::Message("colorbalancergb output is not retained".into()))
    }

    pub fn read_rgbcurve(&self) -> Result<Vec<f32>, GpuError> {
        Err(GpuError::Message("rgbcurve output is not retained".into()))
    }

    pub fn read_basecurve(&self) -> Result<Vec<f32>, GpuError> {
        self.read_optional(|images| images.base.as_ref(), "basecurve")
    }

    pub fn read_sigmoid(&self) -> Result<Vec<f32>, GpuError> {
        self.read_optional(|images| images.sigmoid.as_ref(), "sigmoid")
    }

    pub fn read_agx(&self) -> Result<Vec<f32>, GpuError> {
        Err(GpuError::Message("agx output is not retained".into()))
    }

    fn read_plane(&self, which: impl Fn(&Images) -> &wgpu::Buffer) -> Result<Vec<f32>, GpuError> {
        let images = self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?;
        let raw = f32_from_bytes(&read_bytes(&self.core, which(images), images.f32_bytes)?);
        Ok(super::layout::unpack_rows(&raw, self.width, self.height, self.stride))
    }

    fn read_optional(
        &self,
        which: impl Fn(&Images) -> Option<&wgpu::Buffer>,
        name: &str,
    ) -> Result<Vec<f32>, GpuError> {
        let images = self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?;
        let Some(buf) = which(images) else {
            return Err(GpuError::Message(format!("{name} output is not resident")));
        };
        let raw = f32_from_bytes(&read_bytes(&self.core, buf, images.f32_bytes)?);
        Ok(super::layout::unpack_rows(&raw, self.width, self.height, self.stride))
    }

    /// Compile only the pipelines needed for the native grade and presentation.
    /// No image allocations or GPU dispatches are needed during startup.
    pub fn warm_advice(&self) -> Result<(), GpuError> {
        let scope = self.core.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _ = &*self.copy_pipe.pipeline;
        let _ = &*self.grade_pipe.pipeline;
        let _ = &*self.display_pipe.pipeline;
        let _ = self.presentation_pipeline();
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(GpuError::Message(error.to_string()));
        }
        Ok(())
    }

    pub fn analysis(&self) -> Result<AnalysisGpu, GpuError> {
        AnalysisGpu::new(self.core.clone())
    }

    fn presentation_pipeline(&self) -> &wgpu::ComputePipeline {
        let device = &self.core.device;
        self.presentation_pipeline.get_or_init(|| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("display texture"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../present.wgsl").into()),
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("display texture"),
                layout: None,
                module: &shader,
                entry_point: Some("cs"),
                compilation_options: Default::default(),
                cache: self.core.pipeline_cache.as_ref(),
            })
        })
    }

    /// Snapshot the packed display into a GPU-only texture owned by the caller.
    /// A fresh texture keeps earlier frames immutable while subsequent edits run.
    pub fn display_texture(&self) -> Result<wgpu::Texture, GpuError> {
        let (display, width, height) = self.display_plane()?;
        self.texture_from_display(display, width, height)
    }

    fn texture_from_display(&self, display: &wgpu::Buffer, width: u32, height: u32) -> Result<wgpu::Texture, GpuError> {
        let device = &self.core.device;
        let pipeline = self.presentation_pipeline();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("photo canvas"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("display texture"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: display.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(width.div_ceil(16), height.div_ceil(16), 1);
        }
        self.core.queue.submit([encoder.finish()]);
        Ok(texture)
    }

    /// Fingerprint the packed display without a full-frame CPU readback.
    pub fn display_hash(&mut self) -> Result<u64, GpuError> {
        let (display, width, height) = self.display_plane()?;
        let display = display.clone();
        let count = width.saturating_mul(height);
        if count == 0 {
            return Ok(0);
        }
        if self.display_hash_acc.is_none() {
            self.display_hash_acc = Some(self.core.device.checked_buffer(&wgpu::BufferDescriptor {
                label: Some("display hash acc"),
                size: 8,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if self.display_hash_readback.is_none() {
            self.display_hash_readback = Some(readback_buffer(&self.core, 8));
        }
        let pipeline = self.display_hash_pipeline().clone();
        let acc = self.display_hash_acc.as_ref().unwrap();
        self.core.queue.write_buffer(acc, 0, &[0u8; 8]);
        let bindings = self.core.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("display hash"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &display, offset: 0, size: std::num::NonZeroU64::new(u64::from(count) * 4),
                }) },
                wgpu::BindGroupEntry { binding: 1, resource: acc.as_entire_binding() },
            ],
        });
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(count.div_ceil(256).min(256), 1, 1);
        }
        self.core.queue.submit([encoder.finish()]);
        let staging = self.display_hash_readback.as_ref().unwrap();
        let words = copy_readback(&self.core, acc, staging, 8, |view| {
            let mut words = [0u32; 2];
            words[0] = u32::from_le_bytes(view[0..4].try_into().unwrap());
            words[1] = u32::from_le_bytes(view[4..8].try_into().unwrap());
            words
        })?;
        let mut hash = 0xcbf29ce484222325u64;
        hash = (hash ^ u64::from(words[0])).wrapping_mul(0x100000001b3);
        hash = (hash ^ u64::from(words[1])).wrapping_mul(0x100000001b3);
        hash = (hash ^ u64::from(width)).wrapping_mul(0x100000001b3);
        Ok((hash ^ u64::from(height)).wrapping_mul(0x100000001b3))
    }

    fn display_hash_pipeline(&self) -> wgpu::ComputePipeline {
        self.display_hash_pipeline.get_or_init(|| {
            let shader = self.core.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("display hash"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../display_hash.wgsl").into()),
            });
            self.core.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("display hash"),
                layout: None,
                module: &shader,
                entry_point: Some("cs"),
                compilation_options: Default::default(),
                cache: self.core.pipeline_cache.as_ref(),
            })
        }).clone()
    }

    fn display_plane(&self) -> Result<(&wgpu::Buffer,u32,u32),GpuError> {
        if let Some(display)=&self.native_display { return Ok((&display.buf,display.width,display.height)); }
        let display=self.images.as_ref().and_then(|images|images.display.as_ref()).ok_or_else(||GpuError::Message("display output is not resident".into()))?;
        Ok((display,self.width,self.height))
    }
    pub fn read_display(&self) -> Result<Vec<u8>, GpuError> {
        if let Some(display)=&self.native_display { return read_bytes(&self.core,&display.buf,display.buf.size()); }
        let images = self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?;
        let Some(display) = images.display.as_ref() else {
            return Err(GpuError::Message("display output is not resident".into()));
        };
        read_bytes(&self.core, display, images.u8_bytes)
    }

    /// Copy the packed display directly into the caller's pixel buffer.
    pub fn read_display_into(&mut self, out: &mut [u8]) -> Result<(), GpuError> {
        if self.display_plane().is_err() || self.display_plane().is_ok_and(|(buffer,_,_)|buffer.size()!=out.len() as u64) {
            return Err(GpuError::Message("display readback size mismatch".into()));
        }
        self.with_display_readback(|view| out.copy_from_slice(view))
    }

    /// Consume the mapped RGBA8 pixels before unmapping the reusable staging
    /// buffer. A caller can construct its own pixel buffer in one allocation.
    pub fn with_display_readback<T>(&mut self, copy: impl FnOnce(&[u8]) -> T) -> Result<T, GpuError> {
        let (display,_,_)=self.display_plane()?;
        let display=display.clone();
        let bytes=display.size();
        if self.display_readback.as_ref().is_none_or(|buffer| buffer.size() != bytes) {
            self.display_readback = Some(readback_buffer(&self.core, bytes));
        }
        let staging = self.display_readback.as_ref().unwrap();
        copy_readback(&self.core, &display, staging, bytes, copy)
    }

    pub fn memory(&self) -> GpuMemory {
        let image_bytes = self.images.as_ref().map(Images::held_bytes).unwrap_or(0) + self.raw.graph_bytes()
            + self.native.as_ref().map_or(0, |native| native.mosaic.size())
            + self.native_display.as_ref().map_or(0, |display| display.buf.size());
        GpuMemory {
            image_bytes,
            auxiliary_bytes: self.aux_bytes + self.display_readback.as_ref().map_or(0, |b| b.size()) + self.filmic.as_ref().map_or(0, |f| f.params.size()+f.trc.size())
                + self.filmic_recon.as_ref().map_or(0, |r|r.auxiliary_bytes())
                + self.twins.base_fusion_bytes(),
            pool_bytes: self.pool.allocated(),
            steady_bytes: self.pool.steady(),
            peak_pool_bytes: self.pool.peak(),
            budget_bytes: self.pool.budget(),
            allocator_bytes: allocator_bytes(&self.core.device),
        }
    }

    fn drop_warp_sensor(&mut self) {
        if let Some((_,old)) = self.warp_sensor.take() {
            let bytes = old.size();
            self.pool.recycle(old,bytes,IMAGE);
        }
    }

    pub(crate) fn set_sensor_key(&mut self, key: Option<u64>) {
        let key = key.filter(|_| self.native_trace.is_none());
        if self.sensor_key != key { self.drop_warp_sensor(); }
        self.sensor_key = key;
        if self.recovered_sensor.as_ref().is_some_and(|(old, _)| Some(*old) != key) {
            let (_, old) = self.recovered_sensor.take().unwrap();
            let bytes = old.size();
            self.pool.recycle(old, bytes, IMAGE);
        }
    }

    pub(crate) fn memory_trace(&self, point: &str, host_bytes: usize) {
        if std::env::var_os("LX_PIPE_MEMORY").is_none() { return; }
        let stats = self.memory();
        eprintln!("lx-memory {point} {}x{} host_output={} upload_source={} readback={} display_staging={} sensor={} pool_live={} pool_idle={} pool_peak={} allocator={:?}",
            self.width, self.height, host_bytes, self.native.as_ref().map_or(0, |n| n.mosaic.size()),
            self.linear_readback.iter().map(wgpu::Buffer::size).sum::<u64>(),
            self.display_readback.as_ref().map_or(0, |b| b.size()),
            self.recovered_sensor.as_ref().map_or(0, |(_, b)| b.size()),
            self.pool.steady(), self.pool.idle_bytes(), self.pool.peak(), stats.allocator_bytes);
    }

    /// Evict idle buffers once `bytes` more would pass this cap. Exact-size
    /// reuse still does not allocate. `u64::MAX` removes the cap. The previous
    /// image size is always freed before a different size is created.
    pub fn set_memory_budget(&mut self, bytes: u64) {
        self.pool.set_budget(bytes);
        if self.pool.poll_if_dropped() {
            self.core.wait();
        }
    }

    /// Retire the cheapest scratch before dropping checkpoints on failure.
    pub fn drop_idle_buffers(&mut self) {
        self.filmic_tables = None;
        if let Some(recon) = &self.filmic_recon { recon.kept.lock().unwrap().take(); }
        self.pool.drop_idle();
    }

    /// Destroy idle buffers and wait until the device has released them.
    pub fn reclaim_idle(&mut self) {
        self.drop_structure_guides(0);
        self.filmic_tables = None;
        if let Some(recon) = &self.filmic_recon { recon.kept.lock().unwrap().take(); }
        self.clear_ai_inputs();
        self.capture_sharpen.release();
        self.linear_readback.clear();
        self.pool.drop_idle();
        self.twins.release_base_fusion_workspace();
        self.core.wait();
        let _ = self.pool.poll_if_dropped();
    }

    /// Give back every picture-sized buffer. Compiled pipelines stay, so the
    /// next render only allocates again. The caller's sensor upload is untouched.
    pub fn release_frame(&mut self) {
        self.set_sensor_key(None);
        self.set_transient_frame(true);
        self.set_transient_frame(false);
        self.clear_native();
        if let Some(images) = self.images.take() {
            self.destroy_images(images);
        }
        self.release_raw_graph();
        self.binds = None;
        self.display_readback = None;
        self.reclaim_idle();
        self.memory_trace("frame released", 0);
    }

    /// Peak accounting for the size that is resident now starts here.
    pub fn reset_memory_peak(&mut self) {
        self.pool.reset_peak();
    }

    /// The full-sensor RGB of a demosaic. A resize follows in most views, and
    /// then the larger highlights scratch, idle by now, serves as well.
    pub(crate) fn demosaic_plane_limit(&self) -> u64 {
        self.demosaic_plane_limit
    }

    #[cfg(test)]
    pub(crate) fn limit_demosaic_plane(&mut self, bytes: u64) {
        self.demosaic_plane_limit = bytes;
    }

    fn pooled_demosaic(&mut self, label: &str, bytes: u64) -> wgpu::Buffer {
        if self.demosaic_is_scratch { self.pooled_at_least(label, bytes) } else { self.pooled(label, bytes) }
    }

    /// An idle plane that is large enough, or a new one. Recycle it by its own
    /// size, and never take the extent of the picture from it.
    fn pooled_at_least(&mut self, label: &str, bytes: u64) -> wgpu::Buffer {
        match self.pool.take_at_least(bytes, IMAGE) {
            Some(buffer) => {
                #[cfg(feature = "gpu-memory-test")]
                self.poison_recycled(&buffer);
                if self.pool.trace {
                    eprintln!("lx-memory pool reused {label} {} allocated={} idle={}", buffer.size(), self.pool.allocated(), self.pool.idle_bytes());
                }
                buffer
            }
            None => self.pooled(label, bytes),
        }
    }

    #[cfg(feature = "gpu-memory-test")]
    fn poison_recycled(&self, buffer: &wgpu::Buffer) {
        let Some(stage) = &self.poison else { return };
        let group = bind_n(&self.core.device, &stage.layout, &[buffer]);
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        let groups = buffer.size().div_ceil(1024) as u32;
        self.record(&mut encoder, &stage.pipeline, &group, groups.min(16384), groups.div_ceil(16384), None, None);
        self.core.queue.submit([encoder.finish()]);
    }

    fn pooled(&mut self, label: &str, bytes: u64) -> wgpu::Buffer {
        if self.pool.prepare(bytes, IMAGE) {
            self.core.wait();
        }
        let before = self.pool.allocated();
        let buffer = self.pool.alloc(&self.core.device, label, bytes, IMAGE);
        #[cfg(feature = "gpu-memory-test")]
        if self.pool.allocated() == before { self.poison_recycled(&buffer); }
        if self.pool.trace {
            let made = if self.pool.allocated() > before { "new" } else { "reused" };
            eprintln!("lx-memory pool {made} {label} {bytes} allocated={} idle={}", self.pool.allocated(), self.pool.idle_bytes());
            if made == "new" {
                eprintln!("lx-memory allocated={allocated} allocator={:?}", allocator_bytes(&self.core.device), allocated=self.pool.allocated());
            }
        }
        buffer
    }

    /// One exposure dispatch on `rgba`, read back. Does not replace the cached
    /// working image. The next [`Self::run`] writes the graph uniforms again.
    pub fn eval_exposure(
        &mut self,
        rgba: &[f32],
        width: u32,
        height: u32,
        data: &ExposureData,
    ) -> Result<Vec<f32>, GpuError> {
        if data.deflicker {
            return Err(GpuError::Message("exposure deflicker has no GPU twin".into()));
        }
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        let (black, scale) = black_scale(data);
        let params = ExpParams { black, scale, width, height, stride, pad: 0 };
        self.core.queue.write_buffer(&self.exp_buf, 0, bytemuck::bytes_of(&params));
        let group = bind_n(&self.core.device, &self.exposure_pipe.layout, &[&src, &dst, &self.exp_buf]);
        dispatch(&self.core, &self.exposure_pipe.pipeline, &group, width, height);
        let out = self.take_scratch(src, dst, bytes, width, height, stride)?;
        Ok(out)
    }

    pub(crate) fn set_vignette(&mut self,plan:Option<lx_gc_effects::vignette::Plan>){
        if self.vignette.as_ref().map(|v|v.0)==plan {return;}
        let old=self.vignette.take();
        let scene=old.as_ref().is_some_and(|v|v.0.scene()) || plan.is_some_and(|v|v.scene());
        self.vignette=plan.map(|v|{
            let buf=old.map(|o|o.1).unwrap_or_else(||param_buffer(&self.core.device,"vignette",48));
            self.core.queue.write_buffer(&buf,0,bytemuck::cast_slice(&v.0));
            (v,buf)
        });
        self.plan.touch(if scene {Stage::BaseCurve} else {Stage::Agx});
    }

    pub(crate) fn set_creative(&mut self,history:&lx_history::History) {
        let Some((hash,look,a,table))=history.finishing_look() else {
            if self.creative.take().is_some(){self.plan.touch(Stage::Sigmoid);}
            return;
        };
        // Without the table the same file packs differently.
        let mut hash=*hash;
        hash[0]^=u8::from(table);
        if let Some((key,old,params,_))=&mut self.creative && *key==hash {
            if *old==a{return;}
            self.core.queue.write_buffer(params,0,bytemuck::bytes_of(&a));
            *old=a;
        }else{
            let (p,c)=look.pack(a,table);
            let upload=|v:&[f32]|{
                let buf=param_buffer(&self.core.device,"creative-look",v.len() as u64*4);
                self.core.queue.write_buffer(&buf,0,bytemuck::cast_slice(v));
                buf
            };
            self.creative=Some((hash,a,upload(&p),upload(&c)));
        }
        self.plan.touch(Stage::Sigmoid);
    }

    pub(crate) fn set_profile_curve(&mut self, tone: Option<&crate::raw_prefix::camera_look::tone::Tone>) {
        if self.curve.as_ref().map(|c| c.0) == tone.map(|t| t.hash) { return; }
        self.curve = tone.map(|t| {
            let mut data = Vec::with_capacity(21 + t.table.len());
            data.extend(t.input);
            data.extend(t.output);
            data.extend([t.knee,t.room,t.rate]);
            data.extend_from_slice(&t.table);
            let lut = param_buffer(&self.core.device, "profile-curve", data.len() as u64 * 4);
            self.core.queue.write_buffer(&lut,0,bytemuck::cast_slice(&data));
            (t.hash,lut)
        });
        self.binds = None;
        self.plan.touch(Stage::Sigmoid);
    }

    pub(crate) fn eval_profile_curve(&mut self, rgba:&[f32], width:u32, height:u32,
        tone:&crate::raw_prefix::camera_look::tone::Tone) -> Result<Vec<f32>,GpuError> {
        self.set_profile_curve(Some(tone));
        let (src,dst,bytes,stride) = self.scratch_pair(rgba,width,height)?;
        self.core.queue.write_buffer(&self.copy_buf,0,bytemuck::cast_slice(&[width,height,stride,0]));
        let group = bind_n(&self.core.device,&self.curve_pipe.layout,
            &[&src,&dst,&self.copy_buf,&self.curve.as_ref().unwrap().1]);
        dispatch(&self.core,&self.curve_pipe.pipeline,&group,width,height);
        self.take_scratch(src,dst,bytes,width,height,stride)
    }

    pub fn eval_sigmoid(
        &mut self,
        rgba: &[f32],
        width: u32,
        height: u32,
        data: &SigmoidData,
    ) -> Result<Vec<f32>, GpuError> {
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        let params = pack_sigmoid(data, width, height, stride, self.luma_cut);
        self.core.queue.write_buffer(&self.sig_buf, 0, bytemuck::bytes_of(&params));
        let group = bind_n(&self.core.device, &self.sigmoid_pipe.layout, &[&src, &dst, &self.sig_buf]);
        dispatch(&self.core, &self.sigmoid_pipe.pipeline, &group, width, height);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    /// Replay a prepared point-stage fixture through the production encoder.
    #[doc(hidden)]
    pub fn bench_resident_point_stage(
        &mut self,
        stage: Stage,
        repeats: usize,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        if !(1..=4000).contains(&repeats)
            || !matches!(stage, Stage::Exposure | Stage::ColorIn | Stage::ChannelMixerRgb | Stage::ColorBalanceRgb | Stage::Sigmoid | Stage::ColorEqual)
            || (stage == Stage::ColorEqual && repeats != 1)
        {
            return Err(GpuError::Message("invalid resident point-stage request".into()));
        }
        if stage == Stage::ChannelMixerRgb {
            self.alloc_cm_out()?;
        }
        if stage == Stage::ColorIn {
            self.prepare_raw_graph()?;
        }
        if matches!(stage, Stage::ColorBalanceRgb | Stage::Sigmoid) {
            self.alloc_tail()?;
            self.ensure_bound()?;
        }
        if stage == Stage::ColorEqual {
            self.alloc_ce()?;
        }
        self.write_params(&[stage]);
        let images = self.images.as_ref().ok_or_else(|| GpuError::Message("no fixture image".into()))?;
        let source = images.source.as_ref().ok_or_else(|| GpuError::Message("no fixture input".into()))?;
        let mut warmup = self.core.device.create_command_encoder(&Default::default());
        let seed = match stage {
            Stage::Sigmoid => images.base.as_ref(),
            Stage::ColorIn | Stage::ChannelMixerRgb | Stage::ColorBalanceRgb | Stage::ColorEqual => Some(&images.exposure),
            _ => None,
        };
        if let Some(seed) = seed {
            warmup.copy_buffer_to_buffer(source, 0, seed, 0, images.f32_bytes);
        }
        self.encode(&mut warmup, stage, None, None, &mut None);
        self.core.queue.submit([warmup.finish()]);
        self.core.wait();
        if stage == Stage::ColorEqual {
            // The production Mixer is in-place. Restore the original resident
            // fixture before the single timed call, outside the measured span.
            let mut restore = self.core.device.create_command_encoder(&Default::default());
            restore.copy_buffer_to_buffer(source, 0, &images.exposure, 0, images.f32_bytes);
            self.core.queue.submit([restore.finish()]);
            self.core.wait();
        }

        let start = std::time::Instant::now();
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        for _ in 0..repeats {
            self.encode(&mut encoder, stage, None, None, &mut None);
        }
        self.core.queue.submit([encoder.finish()]);
        self.core.wait();
        let elapsed = start.elapsed();
        let output = match stage {
            Stage::Exposure => self.read_exposure(),
            Stage::ColorIn => {
                let buffer = self.colorin_output().ok_or_else(|| GpuError::Message("no Color Input result".into()))?;
                let raw = f32_from_bytes(&read_bytes(&self.core, &buffer, images.f32_bytes)?);
                Ok(super::layout::unpack_rows(&raw, self.width, self.height, self.stride))
            }
            Stage::ChannelMixerRgb => self.read_optional(|images| images.channelmix.as_ref(), "mixer"),
            Stage::ColorBalanceRgb => self.read_optional(|images| images.ping.as_ref(), "balance"),
            Stage::Sigmoid => self.read_sigmoid(),
            Stage::ColorEqual => self.read_colorequal(),
            _ => unreachable!(),
        }?;
        Ok((elapsed, output))
    }

    /// Replay the float Rec.2020 export boundary with a resident Lab fixture.
    #[doc(hidden)]
    pub fn bench_resident_colorout(
        &mut self, input: &[f32], extent: [u32; 2],
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        let [w, h] = extent;
        self.bench_resident_rgba(input, extent, extent, |pipe, src| {
            let dst = pipe.pooled("Color Output benchmark result", u64::from(w) * u64::from(h) * 16);
            pipe.native_lab_convert(src, &dst, [w, h, w], true, true);
            Ok(dst)
        })
    }

    /// Submit one Local Laplacian call from a prepared Lab fixture.
    #[doc(hidden)]
    pub fn bench_resident_clarity(
        &mut self, input: &[f32], extent: [u32; 2], params: &lx_op_bilat::Params,
        iscale: f32, scale: f32,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        let [w, h] = extent;
        self.bench_resident_rgba(input, extent, extent, |pipe, src| {
            if iscale == 1.0 && scale < 1.0 {
                pipe.local_contrast_preview(src, [w, h, w], params, scale)
            } else {
                pipe.local_contrast_buffer(src, [w, h, w], params, iscale, scale)
            }
        })
    }

    /// Replay the standalone Lanczos export resampler on resident pixels.
    #[doc(hidden)]
    pub fn bench_resident_finalscale(
        &mut self, input: &[f32], src: lx_op_finalscale::Roi, dst: lx_op_finalscale::Roi,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        let extent_in = [src.width.max(0) as u32, src.height.max(0) as u32];
        let extent_out = [dst.width.max(0) as u32, dst.height.max(0) as u32];
        self.bench_resident_rgba(input, extent_in, extent_out, |pipe, pixels| {
            pipe.finalscale_buffer(pixels, src, dst, lx_op_finalscale::Interpolator::FRESH_CONFIG, 4, extent_in[0])
        })
    }

    pub(super) fn bench_resident_rgba(
        &mut self, input: &[f32], extent: [u32; 2], output: [u32; 2],
        dispatch: impl FnMut(&mut Self, &wgpu::Buffer) -> Result<wgpu::Buffer, GpuError>,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        rgba_bytes(input, extent[0], extent[1])?;
        self.bench_resident(input, u64::from(output[0]) * u64::from(output[1]) * 16, dispatch)
    }

    /// Time one warmed stage from resident input to resident output.
    pub(super) fn bench_resident(
        &mut self, input: &[f32], output_bytes: u64,
        mut dispatch: impl FnMut(&mut Self, &wgpu::Buffer) -> Result<wgpu::Buffer, GpuError>,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        let size = (input.len() as u64 * 4).next_multiple_of(16);
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if size == 0 || output_bytes == 0 || size.max(output_bytes) > limit {
            return Err(GpuError::Message("resident benchmark exceeds device bounds".into()));
        }
        let src = self.pooled("resident benchmark input", size);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(input));
        self.core.queue.submit([]);
        self.core.wait();
        // Measure through a single final wait without diagnostic query copies.
        let timestamps = self.timestamps.take();
        let native_running = std::mem::replace(&mut self.native_running, true);
        let result = (|| {
            let warm = dispatch(self, &src)?;
            self.core.wait();
            if warm != src {
                let bytes = warm.size();
                self.pool.recycle(warm, bytes, IMAGE);
            }
            let clock = std::time::Instant::now();
            let dst = dispatch(self, &src)?;
            self.core.wait();
            let elapsed = clock.elapsed();
            let output = read_bytes(&self.core, &dst, output_bytes).map(|bytes| f32_from_bytes(&bytes));
            if dst != src {
                let bytes = dst.size();
                self.pool.recycle(dst, bytes, IMAGE);
            }
            output.map(|output| (elapsed, output))
        })();
        self.native_running = native_running;
        self.timestamps = timestamps;
        self.pool.recycle(src, size, IMAGE);
        result
    }

    pub fn eval_display(&mut self, rgba: &[f32], width: u32, height: u32) -> Result<Vec<u8>, GpuError> {
        let stride = super::layout::row_stride(width);
        let src_bytes = u64::from(stride) * u64::from(height) * 16;
        rgba_bytes(rgba, width, height)?;
        let padded = super::layout::pad_rows(rgba, width, height, stride);
        let dst_bytes = u64::from(width) * u64::from(height) * 4;
        let src = self.pooled("scratch-src", src_bytes);
        let dst = self.pooled("scratch-dst", dst_bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(&padded));
        let params = pack_display(width, height, stride);
        self.core.queue.write_buffer(&self.disp_buf, 0, bytemuck::bytes_of(&params));
        let group = bind_n(
            &self.core.device,
            &self.display_pipe.layout,
            &[&src, &dst, &self.lut_buf, &self.disp_buf],
        );
        dispatch(&self.core, &self.display_pipe.pipeline, &group, width, height);
        let raw = read_bytes(&self.core, &dst, dst_bytes)?;
        self.pool.recycle(src, src_bytes, IMAGE);
        self.pool.recycle(dst, dst_bytes, IMAGE);
        Ok(raw)
    }

    fn ensure_images(&mut self, width: u32, height: u32) -> Result<(), GpuError> {
        if self.width == width && self.height == height && self.images.is_some() {
            return Ok(());
        }
        let switching = self.images.is_some() && self.keeps_two_sizes();
        if let Some(old) = self.images.take() {
            self.display_readback = None;
            self.capture_sharpen.release();
            self.twins.release_base_fusion_workspace();
            self.destroy_images(old);
            self.release_raw_graph();
            if let Some(pre_tail) = self.native_pre_tail.take() {
                let size = pre_tail.size();
                self.pool.recycle(pre_tail, size, IMAGE);
            }
            self.native_suffix_ready = false;
        }
        // The full-sensor scratch of the raw stages is larger than all planes
        // created below. Keeping it too would nearly double the peak of a Fit.
        if !switching { self.pool.drop_idle(); }
        let stride = super::layout::row_stride(width);
        let f32_bytes = u64::from(stride) * u64::from(height) * 16;
        let line_bytes = u64::from(stride) * u64::from(height) * 4;
        let u8_bytes = u64::from(width) * u64::from(height) * 4;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if f32_bytes > limit {
            return Err(GpuError::Message(format!(
                "image {width}x{height} is {f32_bytes} bytes, above the storage binding limit {limit}"
            )));
        }
        // replace_graph_source already owns the native camera plane.
        let source = (!self.native_running).then(|| self.pooled("working", f32_bytes));
        let exposure = self.pooled("exposure-out", f32_bytes);
        self.images = Some(Images {
            source,
            source_cpu: Vec::new(),
            exposure,
            sharpen: None,
            tone: None,
            channelmix: None,
            base: None,
            sigmoid: None,
            display: None,
            ping: None,
            sharpen_temp: None,
            sharpen_lab: None,
            sharpen_lab_out: None,
            ce: None,
            f32_bytes,
            u8_bytes,
            line_bytes,
        });
        self.width = width;
        self.height = height;
        self.stride = stride;
        self.binds = None;
        Ok(())
    }

    fn ensure_bound(&mut self) -> Result<(), GpuError> {
        if self.binds.is_some() {
            return Ok(());
        }
        let Some(images) = self.images.as_ref() else {
            return Err(GpuError::Message("upload a working image before running".into()));
        };
        let exposure_img = images.exposure.clone();
        let ping = images.ping.clone().ok_or_else(|| GpuError::Message("tail ping is missing".into()))?;
        let base_img = images.base.clone().ok_or_else(|| GpuError::Message("basecurve buffer is missing".into()))?;
        let sigmoid_img = images.sigmoid.clone().ok_or_else(|| GpuError::Message("sigmoid buffer is missing".into()))?;
        // After colorequal, the exposure buffer holds that stage's image until
        // rgbcurve overwrites it. basecurve reads that. AgX then reuses the ping.
        let sigmoid = if let Some((_, lut)) = &self.curve {
            bind_n(&self.core.device, &self.curve_pipe.layout, &[&base_img, &sigmoid_img, &self.copy_buf, lut])
        } else {
            bind_n(&self.core.device, &self.sigmoid_pipe.layout, &[&base_img, &sigmoid_img, &self.sig_buf])
        };
        let display = images.display.as_ref().map(|dst| bind_n(&self.core.device, &self.display_pipe.layout, &[
            &ping, dst, &self.lut_buf, &self.disp_buf,
        ]));
        let colorbalance = bind_n(&self.core.device, &self.twins.cbr.layout, &[
            &exposure_img, &ping, &self.twins.cbr_lut, &self.twins.cbr_params,
        ]);
        let rgbcurve = bind_n(&self.core.device, &self.twins.rgb.layout, &[
            &ping, &exposure_img, &self.twins.rgb_lut, &self.twins.rgb_params,
        ]);
        let basecurve = bind_n(&self.core.device, &self.twins.base.layout, &[
            &exposure_img, &base_img, &self.twins.base_lut, &self.twins.base_params,
        ]);
        let agx_pipe = if self.twins.agx_precise { &self.twins.agx } else { &self.twins.agx_fast };
        let agx = if let Some(filmic) = &self.filmic {
            bind_n(&self.core.device,&filmic.pipe.layout,&[&sigmoid_img,&ping,&filmic.params,&filmic.trc])
        } else { bind_n(&self.core.device, &agx_pipe.layout, &[
            &sigmoid_img, &ping, &self.twins.agx_params,
        ]) };
        let grade = stages::run::grade_bind(&self.core.device, &self.grade_pipe.layout, &ping, &self.grade_buf);
        self.binds = Some(Binds { sigmoid, display, colorbalance, rgbcurve, basecurve, agx, grade });
        Ok(())
    }

    fn write_params(&self, work: &[Stage]) {
        // Wheel edits only replay the mapper and display. Avoid uploading the
        // unrelated sharpening and color-profile LUTs for those submissions.
        if work.first().is_some_and(|stage| *stage >= Stage::Agx) {
            let disp = pack_display(self.width, self.height, self.stride);
            self.core.queue.write_buffer(&self.disp_buf, 0, bytemuck::bytes_of(&disp));
            if work.contains(&Stage::Agx) || work.contains(&Stage::Filmic) {
                let copy = CopyParams { width: self.width, height: self.height, stride: self.stride, pad: 0 };
                self.core.queue.write_buffer(&self.copy_buf, 0, bytemuck::bytes_of(&copy));
                self.twins.upload_agx(&self.core.queue, self.width, self.height, self.stride);
                if let Some(filmic) = &self.filmic {
                    filmic.upload(&self.core.queue, self.width, self.height, self.stride);
                }
            }
            return;
        }
        let (black, scale) = black_scale(&self.exposure);
        let exp = ExpParams { black, scale, width: self.width, height: self.height, stride: self.stride, pad: 0 };
        self.core.queue.write_buffer(&self.exp_buf, 0, bytemuck::bytes_of(&exp));
        let sig = pack_sigmoid(&self.sigmoid, self.width, self.height, self.stride, self.luma_cut);
        self.core.queue.write_buffer(&self.sig_buf, 0, bytemuck::bytes_of(&sig));
        let disp = pack_display(self.width, self.height, self.stride);
        self.core.queue.write_buffer(&self.disp_buf, 0, bytemuck::bytes_of(&disp));
        let copy = CopyParams { width: self.width, height: self.height, stride: self.stride, pad: 0 };
        self.core.queue.write_buffer(&self.copy_buf, 0, bytemuck::bytes_of(&copy));
        self.twins.upload(&self.core.queue, self.width, self.height, self.stride);
        if let Some(filmic)=&self.filmic { filmic.upload(&self.core.queue,self.width,self.height,self.stride); }
    }

    fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        stage: Stage,
        begin: Option<u32>,
        end: Option<u32>,
        save: &mut Option<(filmic_recon::Key, wgpu::Buffer)>,
    ) {
        if matches!(stage, Stage::RawPrepare | Stage::Temperature | Stage::Highlights | Stage::ColorIn) {
            self.encode_raw_stage(encoder, stage, begin, end);
            return;
        }
        if stage == Stage::ToneEqual {
            self.encode_toneequal(encoder, begin, end);
            return;
        }
        if stage == Stage::ChannelMixerRgb {
            self.encode_channelmixerrgb(encoder, begin, end);
            return;
        }
        if stage == Stage::Sharpen {
            if let Some(settings) = self.sharpening.filter(|_| !self.native_running) {
                let src = self.pre_sharpen_source();
                let dst = self.images.as_ref().expect("frame").sharpen.as_ref().expect("sharpen output");
                let frame = capture_sharpen::Frame {
                    src: &src, dst, extent: [self.width, self.height, self.stride], scharr: None,
                };
                self.encode_sharpening(encoder, settings, frame, begin, end);
            } else if self.twins.live[stages::LIVE_SHARP] && self.sharpening.is_none() {
                self.encode_sharpen(encoder, begin, end);
            } else {
                let src = self.pre_sharpen_source();
                let dst = self.images.as_ref().expect("frame").sharpen.as_ref().expect("sharpen output").clone();
                self.encode_copy(encoder, &src, &dst, begin, end);
            }
            return;
        }
        if stage == Stage::ColorEqual {
            if self.twins.live[stages::LIVE_CE] {
                self.encode_colorequal(encoder, begin, end);
            }
            return;
        }
        if stage == Stage::Exposure {
            let prefix = if self.native_running { None } else { self.exposure_source() };
            let images = self.images.as_ref().expect("frame");
            let source = prefix.unwrap_or_else(|| images.source.as_ref().expect("working image").clone());
            let group = bind_n(&self.core.device, &self.exposure_pipe.layout, &[
                &source, &images.exposure, &self.exp_buf,
            ]);
            let layers = self.native_exposure_layers.as_ref().filter(|_| self.native_running);
            let timestamp_writes = match (begin, end, self.timestamps.as_ref()) {
                (Some(b), Some(e), Some(ts)) => Some(wgpu::ComputePassTimestampWrites {
                    query_set: &ts.set,
                    beginning_of_pass_write_index: Some(b),
                    end_of_pass_write_index: layers.is_none().then_some(e),
                }),
                _ => None,
            };
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(stage.name()),
                timestamp_writes,
            });
            pass.set_pipeline(&self.exposure_pipe.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(self.width.div_ceil(16), self.height.div_ceil(16), 1);
            drop(pass);
            if let Some(layers) = layers {
                layers.encode(&self.core.device, encoder, [self.width, self.height, self.stride], &images.exposure);
                if let (Some(_), Some(e), Some(ts)) = (begin, end, self.timestamps.as_ref()) {
                    let _pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("masked exposure timing end"),
                        timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                            query_set: &ts.set,
                            beginning_of_pass_write_index: None,
                            end_of_pass_write_index: Some(e),
                        }),
                    });
                }
            }
            return;
        }
        // Filmic and AgX share the tone-mapper output checkpoint. Only the
        // selected mapper writes it. Keep an empty timestamped pass for the
        // inactive stage so reporting retains the graph order.
        if stage == Stage::Grade || (stage == Stage::Filmic && self.filmic.is_none()) || (stage == Stage::Agx && self.filmic.is_some()) {
            let timestamp_writes = match (begin, end, self.timestamps.as_ref()) {
                (Some(b), Some(e), Some(ts)) => Some(wgpu::ComputePassTimestampWrites {
                    query_set: &ts.set, beginning_of_pass_write_index: Some(b), end_of_pass_write_index: Some(e),
                }),
                _ => None,
            };
            let _pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some(stage.name()), timestamp_writes });
            return;
        }
        if stage==Stage::Filmic {
            if let Some(filmic)=self.filmic.as_ref().filter(|f|f.reconstructs()) {
                let images=self.images.as_ref().expect("frame");
                let context=filmic.context(self.width,self.height);
                let recon = self.filmic_recon.as_ref().expect("reconstruction pipes");
                let key = filmic.upstream.filter(|_| self.native_running)
                    .map(|k| filmic_recon::Key::new(k, &filmic.data, &context, self.stride));
                let hit = recon.kept.lock().unwrap().take().filter(|(old, _)| Some(*old) == key);
                let reused = hit.is_some();
                let reconstructed = hit.map(|(_, b)| b).unwrap_or_else(|| recon.encode(
                    &self.core.device,encoder,images.sigmoid.as_ref().expect("Filmic input"),&filmic.data,&context,self.stride,
                    begin.zip(self.timestamps.as_ref()).map(|(index,ts)|(&ts.set,index)),
                ));
                *save = key.map(|k| (k, reconstructed.clone()));
                let group=bind_n(&self.core.device,&filmic.pipe.layout,&[&reconstructed,images.ping.as_ref().expect("Filmic output"),&filmic.params,&filmic.trc]);
                let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label:Some("filmic tone"),timestamp_writes:end.zip(self.timestamps.as_ref()).map(|(index,ts)|wgpu::ComputePassTimestampWrites {query_set:&ts.set,beginning_of_pass_write_index:if reused {begin} else {None},end_of_pass_write_index:Some(index)}),
                });
                pass.set_pipeline(&filmic.pipe.pipeline);pass.set_bind_group(0,&group,&[]);
                pass.dispatch_workgroups(self.width.div_ceil(16),self.height.div_ceil(16),1);
                return;
            }
        }
        if let Some((src, dst)) = self.bypass_pair(stage) {
            self.encode_copy(encoder, &src, &dst, begin, end);
            return;
        }
        if stage == Stage::BaseCurve {
            let images = self.images.as_ref().expect("frame");
            if self.twins.encode_base_fusion(&self.core.device,encoder,&images.exposure,images.base.as_ref().expect("basecurve output"),self.width,self.height,self.stride,
                begin.zip(self.timestamps.as_ref()).map(|(i,t)|(&t.set,i)),end.zip(self.timestamps.as_ref()).map(|(i,t)|(&t.set,i))) { return; }
        }
        if stage == Stage::Display && self.native_running { self.stamp_noop(encoder, begin, end); return; }
        let binds = self.binds.as_ref().expect("stages are bound before encode");
        let (pipeline, group) = match stage {
            Stage::Grade => unreachable!(),
            Stage::Demosaic | Stage::DenoiseProfile | Stage::RotatePixels | Stage::Lens | Stage::Flip | Stage::Crop | Stage::ShadowsHighlights | Stage::LocalContrast | Stage::Finalscale | Stage::ColorOut | Stage::Gamma => unreachable!("native graph dispatch"),
            Stage::Exposure => unreachable!("exposure binds its own group"),
            Stage::ColorBalanceRgb => (self.twins.cbr_pipeline(), &binds.colorbalance),
            Stage::RgbCurve => (&self.twins.rgb.pipeline, &binds.rgbcurve),
            Stage::BaseCurve => (&self.twins.base.pipeline, &binds.basecurve),
            Stage::Sigmoid if self.curve.is_some() => (&self.curve_pipe.pipeline, &binds.sigmoid),
            Stage::Sigmoid => (&self.sigmoid_pipe.pipeline, &binds.sigmoid),
            Stage::Agx => {
                let pipe = if self.twins.agx_precise { &self.twins.agx } else { &self.twins.agx_fast };
                (&pipe.pipeline, &binds.agx)
            }
            Stage::Filmic => (&self.filmic.as_ref().expect("selected Filmic").pipe.pipeline,&binds.agx),
            Stage::Display => (&self.display_pipe.pipeline, binds.display.as_ref().expect("display output")),
            Stage::Sharpen | Stage::ColorEqual => unreachable!(),
            Stage::ToneEqual | Stage::ChannelMixerRgb => unreachable!(),
            Stage::RawPrepare | Stage::Temperature | Stage::Highlights | Stage::ColorIn => unreachable!(),
        };
        let timestamp_writes = match (begin, end, self.timestamps.as_ref()) {
            (Some(b), Some(e), Some(ts)) => Some(wgpu::ComputePassTimestampWrites {
                query_set: &ts.set,
                beginning_of_pass_write_index: Some(b),
                end_of_pass_write_index: Some(e),
            }),
            _ => None,
        };
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(stage.name()),
            timestamp_writes,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(self.width.div_ceil(16), self.height.div_ceil(16), 1);
    }

    /// Src/dst for a stage that is still a copy. `None` means run the real twin.
    fn bypass_pair(&self, stage: Stage) -> Option<(wgpu::Buffer, wgpu::Buffer)> {
        let images = self.images.as_ref()?;
        let live = &self.twins.live;
        match stage {
            Stage::ColorBalanceRgb if !live[stages::LIVE_CBR] => {
                Some((images.exposure.clone(), images.ping.clone()?))
            }
            Stage::RgbCurve if !live[stages::LIVE_RGB] => {
                Some((images.ping.clone()?, images.exposure.clone()))
            }
            Stage::BaseCurve if !live[stages::LIVE_BASE] => {
                Some((images.exposure.clone(), images.base.clone()?))
            }
            Stage::Sigmoid if self.filmic.is_some()
                || (self.native_running && !self.native_history_uses_sigmoid) =>
            {
                Some((images.base.clone()?, images.sigmoid.clone()?))
            }
            Stage::Agx if self.filmic.is_none() && !live[stages::LIVE_AGX] => {
                Some((images.sigmoid.clone()?, images.ping.clone()?))
            }
            _ => None,
        }
    }

    fn encode_copy(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let group = bind_n(&self.core.device, &self.copy_pipe.layout, &[src, dst, &self.copy_buf]);
        self.record(
            encoder,
            &self.copy_pipe.pipeline,
            &group,
            self.width.div_ceil(16),
            self.height.div_ceil(16),
            begin,
            end,
        );
    }

    fn read_timestamps(&self, stages: &[Stage], queries: u32, submission: wgpu::SubmissionIndex) -> Result<Vec<(Stage, Duration)>, GpuError> {
        if queries == 0 || self.core.timestamp_period <= 0.0 {
            self.core.try_wait(Some(submission))?;
            return Ok(Vec::new());
        }
        let Some(ts) = self.timestamps.as_ref() else {
            self.core.try_wait(Some(submission))?;
            return Ok(Vec::new());
        };
        let slice = ts.staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.core.try_wait(Some(submission))?;
        rx.recv_timeout(Duration::from_secs(5))
            .map_err(|err| GpuError::Message(format!("timestamp map: {err}")))?
            .map_err(|err| GpuError::Message(err.to_string()))?;
        let view = slice.get_mapped_range().map_err(|err| GpuError::Message(err.to_string()))?;
        let mut out = Vec::with_capacity(stages.len());
        for (i, stage) in stages.iter().enumerate() {
            let at = i * 16;
            if at + 16 > view.len() {
                break;
            }
            let begin = u64::from_le_bytes(view[at..at + 8].try_into().unwrap());
            let end = u64::from_le_bytes(view[at + 8..at + 16].try_into().unwrap());
            let ns = (end.saturating_sub(begin) as f64) * f64::from(self.core.timestamp_period);
            out.push((*stage, Duration::from_nanos(ns.round() as u64)));
        }
        drop(view);
        ts.staging.unmap();
        if out.iter().all(|(_, time)| time.is_zero()) {
            return Ok(Vec::new());
        }
        Ok(out)
    }
}

impl Images {
    fn held_bytes(&self) -> u64 {
        let mut n = self.f32_bytes;
        if self.source.is_some() {
            n += self.f32_bytes;
        }
        if self.sharpen.is_some() {
            n += self.f32_bytes;
        }
        if self.tone.is_some() {
            n += self.f32_bytes;
        }
        if self.channelmix.is_some() {
            n += self.f32_bytes;
        }
        for extra in [&self.base, &self.sigmoid, &self.ping] {
            if extra.is_some() {
                n += self.f32_bytes;
            }
        }
        if self.sharpen_temp.is_some() {
            n += self.line_bytes;
        }
        if self.sharpen_lab.is_some() {
            n += self.f32_bytes;
        }
        if self.sharpen_lab_out.is_some() {
            n += self.f32_bytes;
        }
        if self.display.is_some() {
            n += self.u8_bytes;
        }
        if let Some(ce) = &self.ce {
            n += ce.half_bytes * 5 + ce.temp_bytes + ce.hold_bytes
                + ce.ds_bytes * u64::from(ce.ds_uv.is_some())
                + ce.ds_bytes * u64::from(ce.ds_corr.is_some());
        }
        n
    }
}

impl GpuPipe {
    /// While a zoomed view is dragged, small Fit renders for the instruments
    /// alternate with it. With room for both, neither gives up its planes.
    fn keeps_two_sizes(&self) -> bool {
        self.pool.roomy() && !self.transient_frame
    }

    fn destroy_buf(&mut self, buf: wgpu::Buffer, bytes: u64) {
        if self.keeps_two_sizes() {
            let usage = buf.usage();
            self.pool.recycle(buf, bytes, usage);
        } else {
            drop(buf);
            self.pool.destroy(bytes);
        }
    }

    fn destroy_images(&mut self, old: Images) {
        if let Some(buf) = old.source {
            let bytes = buf.size();
            self.destroy_buf(buf, bytes);
        }
        self.destroy_buf(old.exposure, old.f32_bytes);
        if let Some(buf) = old.sharpen { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(buf) = old.tone { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(buf) = old.channelmix { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(buf) = old.base { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(buf) = old.sigmoid { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(buf) = old.display { self.destroy_buf(buf, old.u8_bytes); }
        if let Some(buf) = old.ping { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(buf) = old.sharpen_temp { self.destroy_buf(buf, old.line_bytes); }
        if let Some(buf) = old.sharpen_lab { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(buf) = old.sharpen_lab_out { self.destroy_buf(buf, old.f32_bytes); }
        if let Some(ce) = old.ce { self.destroy_ce(ce); }
        self.finish_cmte();
        if self.pool.poll_if_dropped() {
            self.core.wait();
        }
    }

    fn destroy_ce(&mut self, ce: CeScratch) {
        self.destroy_buf(ce.uv, ce.half_bytes);
        self.destroy_buf(ce.corr, ce.half_bytes);
        self.destroy_buf(ce.pack, ce.half_bytes);
        self.destroy_buf(ce.cov, ce.half_bytes);
        self.destroy_buf(ce.coeff, ce.half_bytes);
        self.destroy_buf(ce.temp, ce.temp_bytes);
        self.destroy_buf(ce.hold, ce.hold_bytes);
        if let Some(buf) = ce.ds_uv { self.destroy_buf(buf, ce.ds_bytes); }
        if let Some(buf) = ce.ds_corr { self.destroy_buf(buf, ce.ds_bytes); }
    }

    #[allow(dead_code)]
    fn free_tail(&mut self) {
        let taken = self.images.as_mut().map(|images| {
            (
                images.base.take(),
                images.sigmoid.take(),
                images.display.take(),
                images.ping.take(),
                images.f32_bytes,
                images.u8_bytes,
            )
        });
        let Some((base, sigmoid, display, ping, f32_bytes, u8_bytes)) = taken else { return };
        if let Some(buf) = base { self.destroy_buf(buf, f32_bytes); }
        if let Some(buf) = sigmoid { self.destroy_buf(buf, f32_bytes); }
        if let Some(buf) = display { self.destroy_buf(buf, u8_bytes); }
        if let Some(buf) = ping { self.destroy_buf(buf, f32_bytes); }
        self.binds = None;
        if self.pool.poll_if_dropped() {
            self.core.wait();
        }
    }

    fn free_ping(&mut self) {
        let taken = self.images.as_mut().map(|images| (images.ping.take(), images.f32_bytes));
        let Some((ping, bytes)) = taken else { return };
        self.binds = None;
        if let Some(buf) = ping {
            self.destroy_buf(buf, bytes);
        }
    }

    fn free_sharpen_temp(&mut self) {
        let taken = self.images.as_mut().map(|images| (images.sharpen_temp.take(), images.line_bytes));
        let Some((temp, bytes)) = taken else { return };
        if let Some(buf) = temp {
            self.pool.recycle(buf, bytes, IMAGE);
        }
    }

    fn alloc_sharpen_temp(&mut self) -> Result<(), GpuError> {
        let bytes = self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?.line_bytes;
        if self.images.as_ref().unwrap().sharpen_temp.is_some() {
            return Ok(());
        }
        let buf = self.pooled("sharpen-temp", bytes);
        self.images.as_mut().unwrap().sharpen_temp = Some(buf);
        Ok(())
    }

    fn alloc_sharpen_dst(&mut self) -> Result<(), GpuError> {
        if self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?.sharpen.is_some() {
            return Ok(());
        }
        let bytes = self.images.as_ref().unwrap().f32_bytes;
        let buf = self.pooled("sharpen-out", bytes);
        self.images.as_mut().unwrap().sharpen = Some(buf);
        Ok(())
    }

    fn alloc_sharpen_lab(&mut self) -> Result<(), GpuError> {
        let bytes = self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?.f32_bytes;
        if self.images.as_ref().unwrap().sharpen_lab.is_none() {
            let buf = self.pooled("sharpen-lab", bytes);
            self.images.as_mut().unwrap().sharpen_lab = Some(buf);
        }
        if self.images.as_ref().unwrap().sharpen_lab_out.is_none() {
            let buf = self.pooled("sharpen-lab-out", bytes);
            self.images.as_mut().unwrap().sharpen_lab_out = Some(buf);
        }
        Ok(())
    }

    fn prepare_history_sharpen(&mut self) -> Result<(), GpuError> {
        self.alloc_sharpen_dst()?;
        if self.twins.live[stages::LIVE_SHARP] && self.sharpening.is_none() {
            self.alloc_sharpen_temp()?;
            if self.native_running {
                self.alloc_sharpen_lab()?;
                let _ = self.lab_pipeline(true);
            }
        }
        Ok(())
    }

    fn alloc_source_if_missing(&mut self) -> Result<(), GpuError> {
        if self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?.source.is_some() {
            return Ok(());
        }
        let bytes = self.images.as_ref().unwrap().f32_bytes;
        let buf = self.pooled("working", bytes);
        self.images.as_mut().unwrap().source = Some(buf);
        Ok(())
    }

    /// Keep the sharpened pixels in the exposure buffer. The old plane becomes
    /// the next frame's sharpen output: destroying it here made every colour
    /// edit wait for the device and allocate a full plane again.
    fn fold_sharpen_into_exposure(&mut self) {
        let (stale, bytes) = {
            let images = self.images.as_mut().expect("frame");
            let sharpened = images.sharpen.take().expect("sharpen output");
            let stale = std::mem::replace(&mut images.exposure, sharpened);
            (stale, images.f32_bytes)
        };
        self.pool.recycle(stale, bytes, IMAGE);
    }

    /// Return one plane of a one-shot band to the pool. Work already queued on
    /// it runs before anything that a later owner submits.
    fn recycle_images_plane(&mut self, plane: impl FnOnce(&mut Images) -> &mut Option<wgpu::Buffer>) {
        // The camera picture may be a larger plane than this frame needs.
        if let Some(buf) = self.images.as_mut().and_then(|images| plane(images).take()) {
            let bytes = buf.size();
            self.pool.recycle(buf, bytes, IMAGE);
        }
    }

    /// Drop the working image from the device. The CPU copy brings it back.
    fn park_source(&mut self) {
        let buf = self.images.as_mut().expect("frame").source.take();
        if let Some(buf) = buf {
            let bytes = buf.size();
            self.destroy_buf(buf, bytes);
        }
        if self.pool.poll_if_dropped() {
            self.core.wait();
        }
    }

    fn restore_source(&mut self) -> Result<(), GpuError> {
        if self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?.source.is_some() {
            return Ok(());
        }
        let bytes = self.images.as_ref().unwrap().f32_bytes;
        let buf = self.pooled("working", bytes);
        {
            let cpu = &self.images.as_ref().unwrap().source_cpu;
            if cpu.is_empty() {
                return Err(GpuError::Message("working image was parked with no CPU copy".into()));
            }
            self.core.queue.write_buffer(&buf, 0, bytemuck::cast_slice(cpu));
        }
        self.images.as_mut().unwrap().source = Some(buf);
        Ok(())
    }

    fn alloc_tail(&mut self) -> Result<(), GpuError> {
        let f32_bytes = self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?.f32_bytes;
        if self.images.as_ref().unwrap().base.is_none() {
            let buf = self.pooled("basecurve-out", f32_bytes);
            self.images.as_mut().unwrap().base = Some(buf);
        }
        if self.images.as_ref().unwrap().sigmoid.is_none() {
            let buf = self.pooled("sigmoid-out", f32_bytes);
            self.images.as_mut().unwrap().sigmoid = Some(buf);
        }
        self.alloc_tail_outputs()
    }

    fn alloc_tail_outputs(&mut self) -> Result<(), GpuError> {
        let images = self.images.as_ref().unwrap();
        let (f32_bytes, u8_bytes) = (images.f32_bytes, images.u8_bytes);
        // Native display is encoded from the scaled frame instead.
        if !self.native_running && self.images.as_ref().unwrap().display.is_none() {
            let buf = self.pooled("display-out", u8_bytes);
            self.images.as_mut().unwrap().display = Some(buf);
        }
        if self.images.as_ref().unwrap().ping.is_none() {
            let buf = self.pooled("tail-ping", f32_bytes);
            self.images.as_mut().unwrap().ping = Some(buf);
        }
        Ok(())
    }

    fn alloc_ce(&mut self) -> Result<(), GpuError> {
        let half = self.images.as_ref().ok_or_else(|| GpuError::Message("no frame".into()))?.f32_bytes;
        let stride = super::layout::row_stride(self.width);
        let mut band_rows = 128u32;
        let mut hold_rows = 8u32;
        for sigma in self.twins.ce_sigma {
            band_rows = band_rows.max(stages::run::gauss_band_rows(sigma));
            hold_rows = hold_rows.max(stages::run::gauss_hold_rows(sigma));
        }
        let temp_bytes = u64::from(stride) * u64::from(band_rows) * 16;
        let hold_bytes = u64::from(stride) * u64::from(hold_rows) * 16;
        let hue = self.twins.hue_sigma;
        let par = self.twins.par_sigma;
        let ds_bytes = ds_scratch_bytes(self.width, self.height, hue).max(ds_scratch_bytes(self.width, self.height, par));
        let need_ds = ds_bytes > 0;
        if self.images.as_ref().and_then(|images| images.ce.as_ref()).is_some_and(|ce| {
            ce.half_bytes == half
                && ce.temp_bytes == temp_bytes
                && ce.hold_bytes == hold_bytes
                && ce.ds_bytes == ds_bytes
                && ce.ds_uv.is_some() == need_ds
        }) {
            return Ok(());
        }
        self.free_ce();
        let uv = self.pooled("ce-uv", half);
        let corr = self.pooled("ce-corr", half);
        let pack = self.pooled("ce-pack", half);
        let cov = self.pooled("ce-cov", half);
        let coeff = self.pooled("ce-coeff", half);
        let temp = self.pooled("ce-gauss-temp", temp_bytes);
        let hold = self.pooled("ce-gauss-hold", hold_bytes);
        let ds_uv = need_ds.then(|| self.pooled("ce-ds-uv", ds_bytes));
        let ds_corr = need_ds.then(|| self.pooled("ce-ds-corr", ds_bytes));
        self.images.as_mut().unwrap().ce = Some(CeScratch {
            uv, corr, pack, cov, coeff, temp, hold, ds_uv, ds_corr,
            half_bytes: half, temp_bytes, hold_bytes, ds_bytes,
        });
        Ok(())
    }

    fn free_ce(&mut self) {
        let ce = self.images.as_mut().and_then(|images| images.ce.take());
        if let Some(ce) = ce {
            self.destroy_ce(ce);
        }
        if self.pool.poll_if_dropped() {
            self.core.wait();
        }
    }
}

fn ds_scratch_bytes(width: u32, height: u32, sigma: f32) -> u64 {
    let floored = (sigma - 1.5).floor();
    let scaling = if floored > 4.0 { 4.0 } else if floored < 1.0 { 1.0 } else { floored };
    if scaling <= 1.0 {
        return 0;
    }
    let dw = (width as f32 / scaling) as i32 as u32;
    let dh = (height as f32 / scaling) as i32 as u32;
    if dw == 0 || dh == 0 {
        return 0;
    }
    // The same buffer is later the full-resolution upsample destination.
    let stride = super::layout::row_stride(width);
    u64::from(stride) * u64::from(height) * 16
}

impl GpuPipe {
    fn scratch_pair(&mut self, rgba: &[f32], width: u32, height: u32) -> Result<(wgpu::Buffer, wgpu::Buffer, u64, u32), GpuError> {
        self.eval_pair(rgba, width, height, true)
    }

    fn eval_pair(&mut self, rgba: &[f32], width: u32, height: u32, borrow_checkpoints: bool) -> Result<(wgpu::Buffer, wgpu::Buffer, u64, u32), GpuError> {
        rgba_bytes(rgba, width, height)?;
        let stride = super::layout::row_stride(width);
        let bytes = u64::from(stride) * u64::from(height) * 16;
        let padded = super::layout::pad_rows(rgba, width, height, stride);
        let borrowed = self.images.as_ref().filter(|_| borrow_checkpoints).and_then(|images| {
            if images.f32_bytes != bytes || self.width != width || self.height != height {
                return None;
            }
            // Reuse two checkpoints so a full-frame eval does not allocate.
            // The caller finishes the frame after this readback.
            // Exposure stays intact: a later partial run still reads it.
            Some((images.sigmoid.clone()?, images.base.clone()?))
        });
        if let Some((src, dst)) = borrowed {
            self.scratch_borrowed = true;
            self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(&padded));
            return Ok((src, dst, bytes, stride));
        }
        self.scratch_borrowed = false;
        let src = self.pooled("scratch-src", bytes);
        let dst = self.pooled("scratch-dst", bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(&padded));
        Ok((src, dst, bytes, stride))
    }

    fn take_scratch(
        &mut self,
        src: wgpu::Buffer,
        dst: wgpu::Buffer,
        bytes: u64,
        width: u32,
        height: u32,
        stride: u32,
    ) -> Result<Vec<f32>, GpuError> {
        let raw = f32_from_bytes(&read_bytes(&self.core, &dst, bytes)?);
        if self.scratch_borrowed {
            self.scratch_borrowed = false;
        } else {
            self.pool.recycle(src, bytes, IMAGE);
            self.pool.recycle(dst, bytes, IMAGE);
        }
        Ok(super::layout::unpack_rows(&raw, width, height, stride))
    }
}

fn rgba_bytes(rgba: &[f32], width: u32, height: u32) -> Result<u64, GpuError> {
    let need = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| GpuError::Message("image dimensions overflow".into()))?;
    if width == 0 || height == 0 || rgba.len() as u64 != need {
        return Err(GpuError::Message(format!(
            "eval buffer {} != {width}x{height} RGBA",
            rgba.len()
        )));
    }
    Ok(need * 4)
}

fn build_stage(device: &wgpu::Device, label: &str, source: &str, entry: &str, bindings: &[(u32, bool)]) -> StagePipe {
    build_stage_with_rounding(device, label, source, entry, bindings, false)
}

fn build_stage_with_rounding(device: &wgpu::Device, label: &str, source: &str, entry: &str, bindings: &[(u32, bool)], precise: bool) -> StagePipe {
    build_stage_cached(device, label, source, entry, bindings, precise, None)
}

fn build_stage_cached_keep_pin(device: &wgpu::Device, label: &str, source: &str, entry: &str, bindings: &[(u32, bool)], cache: Option<wgpu::PipelineCache>) -> StagePipe {
    let source = source.to_owned();
    let shader_entry = entry.to_owned();
    build_stage_with_module(device, label, entry, bindings, cache, move |device, label, bindings| {
        if dx12_precise::spirv_available(device) {
            (
                filmic::precise_shader_keep_pin(device, label, &source, &shader_entry, bindings),
                shader_entry.clone(),
            )
        } else if dx12_precise::hlsl_available(device) {
            dx12_precise::precise_shader(device, label, &source, &shader_entry, bindings, false)
        } else {
            (
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
                }),
                shader_entry.clone(),
            )
        }
    })
}

fn build_stage_dx12_unpinned(device: &wgpu::Device, label: &str, source: &str, entry: &str, bindings: &[(u32, bool)]) -> StagePipe {
    let source = source.to_owned();
    let shader_entry = entry.to_owned();
    build_stage_with_module(device, label, entry, bindings, None, move |device, label, bindings| {
        dx12_precise::precise_shader(device, label, &source, &shader_entry, bindings, true)
    })
}

fn build_stage_cached(device: &wgpu::Device, label: &str, source: &str, entry: &str, bindings: &[(u32, bool)], precise: bool, cache: Option<wgpu::PipelineCache>) -> StagePipe {
    let source = source.to_owned();
    let shader_entry = entry.to_owned();
    build_stage_with_module(device, label, entry, bindings, cache, move |device, label, bindings| {
        if precise && dx12_precise::spirv_available(device) {
            (
                filmic::precise_shader(device, label, &source, &shader_entry, bindings),
                shader_entry.clone(),
            )
        } else {
            (
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
                }),
                shader_entry.clone(),
            )
        }
    })
}

fn build_stage_with_module(
    device: &wgpu::Device,
    label: &str,
    entry: &str,
    bindings: &[(u32, bool)],
    cache: Option<wgpu::PipelineCache>,
    module: impl Fn(&wgpu::Device, &str, &[(u32, bool)]) -> (wgpu::ShaderModule, String) + Send + Sync + 'static,
) -> StagePipe {
    let entries: Vec<wgpu::BindGroupLayoutEntry> = bindings
        .iter()
        .map(|&(binding, read_only)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .collect();
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries,
    });
    let device = device.clone();
    let label = label.to_owned();
    let entry = entry.to_owned();
    let bind_layout = layout.clone();
    let bindings = bindings.to_vec();
    let pipeline = LazyPipeline::new(move || {
        let (device, label, entry, layout) = (&device, label.as_str(), entry.as_str(), &bind_layout);
        let start = std::time::Instant::now();
        let (module, hlsl_entry) = module(device, label, &bindings);
        let shader = start.elapsed();
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(hlsl_entry.as_str()),
            compilation_options: Default::default(),
            cache: cache.as_ref(),
        });
        if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
            eprintln!("native compile {label}/{entry} shader={shader:?} pipeline={:?}", start.elapsed() - shader);
        }
        pipeline
    });
    StagePipe { layout, pipeline }
}

fn param_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn bind_n(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, buffers: &[&wgpu::Buffer]) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = buffers
        .iter()
        .enumerate()
        .map(|(i, buf)| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: buf.as_entire_binding(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

fn dispatch(core: &Core, pipeline: &wgpu::ComputePipeline, group: &wgpu::BindGroup, width: u32, height: u32) {
    let mut encoder = core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lx-pipe eval"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("eval"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(width.div_ceil(16), height.div_ceil(16), 1);
    }
    core.queue.submit([encoder.finish()]);
    core.wait();
}

fn f32_from_bytes(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn sigmoid_key(data: &SigmoidData) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mix = |h: &mut u64, bits: u32| {
        *h = h.wrapping_mul(0x9E37_79B1_85EB_CA87).wrapping_add(u64::from(bits));
    };
    mix(&mut h, data.white_target.to_bits());
    mix(&mut h, data.black_target.to_bits());
    mix(&mut h, data.paper_exposure.to_bits());
    mix(&mut h, data.film_fog.to_bits());
    mix(&mut h, data.film_power.to_bits());
    mix(&mut h, data.paper_power.to_bits());
    mix(&mut h, data.color_processing as u32);
    mix(&mut h, data.hue_preservation.to_bits());
    for v in data.inset {
        mix(&mut h, v.to_bits());
    }
    for v in data.rotation {
        mix(&mut h, v.to_bits());
    }
    mix(&mut h, data.purity.to_bits());
    mix(&mut h, data.base_primaries as u32);
    h
}

/// Greatest finite f32 whose f64 value is still `<= 1e-9`.
/// The CPU rgb-ratio path compares the promoted luma with a double literal.
fn luma_cut() -> f32 {
    let mut bits = (1e-9_f64 as f32).to_bits();
    if (f32::from_bits(bits) as f64) > 1e-9 {
        while bits > 0 && (f32::from_bits(bits) as f64) > 1e-9 {
            bits -= 1;
        }
    } else {
        loop {
            let next = bits + 1;
            if next > 0x7f7f_ffff || (f32::from_bits(next) as f64) > 1e-9 {
                break;
            }
            bits = next;
        }
    }
    f32::from_bits(bits)
}

fn pack_sigmoid(data: &SigmoidData, width: u32, height: u32, stride: u32, cut: f32) -> SigParams {
    let mut mats = [0.0_f32; 36];
    if let Some(triple) = rendering_matrices(data) {
        for (m, matrix) in triple.iter().enumerate() {
            for row in 0..3 {
                for col in 0..4 {
                    mats[m * 12 + row * 4 + col] = matrix[row][col];
                }
            }
        }
    }
    let epsilon = 1e-6_f64 as f32;
    SigParams {
        white_target: data.white_target,
        black_target: data.black_target,
        paper_exposure: data.paper_exposure,
        film_fog: data.film_fog,
        film_power: data.film_power,
        paper_power: data.paper_power,
        hue: data.hue_preservation,
        color_processing: if data.color_processing == 0 { 0 } else { 1 },
        luma_cut: cut,
        one_third: f32::from_bits(0x3eaa_aaab),
        epsilon,
        neg_eps: -epsilon,
        one_plus_eps: f32::from_bits(0x3f80_0008),
        width,
        height,
        stride,
        mats,
    }
}

fn pack_display(width: u32, height: u32, stride: u32) -> DispParams {
    let m = REC2020_TO_SRGB;
    DispParams {
        width,
        height,
        m: [m[0][0], m[0][1], m[0][2], m[1][0], m[1][1], m[1][2], m[2][0], m[2][1], m[2][2]],
        stride,
    }
}

fn allocator_bytes(device: &wgpu::Device) -> Option<u64> {
    let report = device.generate_allocator_report()?;
    Some(report.total_allocated_bytes)
}

fn read_bytes(core: &Core, src: &wgpu::Buffer, bytes: u64) -> Result<Vec<u8>, GpuError> {
    with_readback(core, src, bytes, |view| view.to_vec())
}

fn with_readback<T>(core: &Core, src: &wgpu::Buffer, bytes: u64, copy: impl FnOnce(&[u8]) -> T) -> Result<T, GpuError> {
    let staging = readback_buffer(core, bytes);
    copy_readback(core, src, &staging, bytes, copy)
}

pub(super) fn readback_buffer(core: &Core, bytes: u64) -> wgpu::Buffer {
    core.device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some("lx-pipe readback"),
        size: bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

pub(super) fn copy_readback<T>(core: &Core, src: &wgpu::Buffer, staging: &wgpu::Buffer, bytes: u64, copy: impl FnOnce(&[u8]) -> T) -> Result<T, GpuError> {
    copy_readback_at(core, src, 0, staging, bytes, copy)
}

fn copy_readback_at<T>(core: &Core, src: &wgpu::Buffer, offset: u64, staging: &wgpu::Buffer,
    bytes: u64, copy: impl FnOnce(&[u8]) -> T) -> Result<T, GpuError> {
    let mut encoder = core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("lx-pipe readback"),
    });
    encoder.copy_buffer_to_buffer(src, offset, staging, 0, bytes);
    core.queue.submit([encoder.finish()]);
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    core.try_wait(None)?;
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|err| GpuError::Message(format!("readback map: {err}")))?
        .map_err(|err| GpuError::Message(err.to_string()))?;
    let view = slice.get_mapped_range().map_err(|err| GpuError::Message(err.to_string()))?;
    let out = copy(&view);
    drop(view);
    staging.unmap();
    Ok(out)
}

/// Host-visible bytes per staging slot. Large planes pass through a few slots
/// in turn: creating one staging buffer as large as the plane costs more than
/// the transfer, and it would be thrown away after each export band.
const STAGING_SLOT: u64 = 16 << 20;
const STAGING_SLOTS: usize = 3;

/// Copy whole rows of `src` to the host. `copy(row, view)` receives consecutive
/// rows, starting at `row` relative to `offset`. One slot is mapped while the
/// next transfers are already queued.
pub(super) fn read_rows(
    core: &Core, slots: &mut Vec<wgpu::Buffer>, src: &wgpu::Buffer, offset: u64,
    row_bytes: u64, rows: u64, mut copy: impl FnMut(usize, &[u8]),
) -> Result<(), GpuError> {
    if row_bytes == 0 || rows == 0 { return Ok(()); }
    let step = (STAGING_SLOT / row_bytes).clamp(1, rows);
    let bytes = step * row_bytes;
    let wanted = (rows.div_ceil(step) as usize).min(STAGING_SLOTS);
    slots.retain(|slot| slot.size() >= bytes);
    while slots.len() < wanted { slots.push(readback_buffer(core, bytes.max(STAGING_SLOT.min(rows * row_bytes)))); }
    let mut pending = std::collections::VecDeque::with_capacity(wanted);
    let mut next = 0;
    let mut turn = 0;
    let result = loop {
        while next < rows && pending.len() < wanted {
            let count = step.min(rows - next);
            let slot = &slots[turn % wanted];
            turn += 1;
            let mut encoder = core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("lx-pipe row readback"),
            });
            encoder.copy_buffer_to_buffer(src, offset + next * row_bytes, slot, 0, count * row_bytes);
            let submission = core.queue.submit([encoder.finish()]);
            let (tx, rx) = std::sync::mpsc::channel();
            slot.slice(..count * row_bytes).map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
            pending.push_back((slot, next, count, submission, rx));
            next += count;
        }
        let Some((slot, first, count, submission, rx)) = pending.pop_front() else { break Ok(()) };
        let mapped = core.try_wait(Some(submission)).and_then(|()| {
            rx.recv_timeout(Duration::from_secs(5))
                .map_err(|err| GpuError::Message(format!("readback map: {err}")))?
                .map_err(|err| GpuError::Message(err.to_string()))?;
            let view = slot.slice(..count * row_bytes).get_mapped_range()
                .map_err(|err| GpuError::Message(err.to_string()))?;
            copy(first as usize, &view);
            Ok(())
        });
        if mapped.is_err() { break mapped; }
        slot.unmap();
    };
    // A failed transfer can leave slots mapped or pending. Start afresh.
    if result.is_err() { slots.clear(); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_rows_match_a_whole_plane_readback() {
        let core = Core::headless().unwrap();
        // More rows than fit all slots, a partial last slot and an offset.
        let (row, rows) = (4096_u64 * 16, 1000_u64);
        let words: Vec<u32> = (0..(row * (rows + 1) / 4) as u32).map(|i| i.wrapping_mul(0x9e37_79b1)).collect();
        let src = core.device.checked_buffer(&wgpu::BufferDescriptor {
            label: None, size: row * (rows + 1), usage: IMAGE, mapped_at_creation: false,
        });
        core.queue.write_buffer(&src, 0, bytemuck::cast_slice(&words));
        let mut slots = Vec::new();
        for (first, count) in [(1, rows), (0, 3), (5, 700)] {
            let mut out = vec![0_u8; (row * count) as usize];
            read_rows(&core, &mut slots, &src, first * row, row, count, |at, view| {
                let start = at * row as usize;
                out[start..start + view.len()].copy_from_slice(view);
            }).unwrap();
            let start = (first * row) as usize;
            assert!(out == bytemuck::cast_slice::<u32, u8>(&words)[start..start + out.len()]);
        }
    }

    #[test]
    fn display_texture_matches_packed_pixels() {
        let mut pipe = GpuPipe::new().unwrap();
        let (width, height) = (17, 5);
        let input: Vec<f32> = (0..width * height).flat_map(|i| {
            let value = i as f32 / (width * height) as f32;
            [value, value * 0.5, 0.1, 1.0]
        }).collect();
        pipe.upload_rgba(&input, width, height).unwrap();
        pipe.run().unwrap();
        let expected = pipe.read_display().unwrap();
        let texture = pipe.display_texture().unwrap();
        // The saved frame must survive a subsequent edit of the shared packed buffer.
        let mut grade = lx_grade::GradeV1::default();
        grade.handles[0] = lx_grade::Handle { hue: 90.0, radius: 0.5, luminance: 0.0 };
        pipe.set_grade(grade);
        pipe.run().unwrap();
        assert_ne!(pipe.read_display().unwrap(), expected);
        let stride = 256;
        let staging = readback_buffer(&pipe.core, u64::from(stride * height));
        let mut encoder = pipe.core.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(height) },
        }, texture.size());
        pipe.core.queue.submit([encoder.finish()]);
        let slice = staging.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
        pipe.core.wait();
        rx.recv().unwrap().unwrap();
        let mapped = slice.get_mapped_range().unwrap();
        let actual: Vec<_> = mapped.chunks_exact(stride as usize).flat_map(|row| row[..(width * 4) as usize].iter().copied()).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn luma_cut_matches_the_f64_compare() {
        let cut = luma_cut();
        assert!((cut as f64) <= 1e-9);
        let next = f32::from_bits(cut.to_bits() + 1);
        assert!((next as f64) > 1e-9);
        for bits in [0u32, 1, 0x8000_0000, 0x3f80_0000, cut.to_bits(), cut.to_bits() + 1] {
            let x = f32::from_bits(bits);
            if x.is_finite() {
                assert_eq!(x > cut, (x as f64) > 1e-9, "bits {bits:08x}");
            }
        }
    }

    #[test]
    fn default_sigmoid_params_are_pod_sized() {
        let data = lx_op_sigmoid::commit_params(&SigmoidParams::default());
        let packed = pack_sigmoid(&data, 3, 5, 16, luma_cut());
        assert_eq!(packed.width, 3);
        assert_eq!(packed.height, 5);
        assert_eq!(packed.color_processing, 0);
        // Identity pipe→base for the Rec.2020 base: diagonal 1s in the first matrix.
        assert_eq!(packed.mats[0].to_bits(), 1.0f32.to_bits());
        assert_eq!(packed.mats[5].to_bits(), 1.0f32.to_bits());
        assert_eq!(packed.mats[10].to_bits(), 1.0f32.to_bits());
    }
}
