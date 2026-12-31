//! GPU twins for rawprepare, temperature, highlights and colorin.
//!
//! `eval_*` is the numerical check. It does not mark a stage live. `set_*`
//! engages the stage on the RGBA graph when the operation is four-channel.
//! A mosaic `set_*` still marks the stage, but the resident image is the
//! post-demosaic (here, post-colorin) RGBA frame: Bayer-indexing that buffer
//! would be the wrong domain, so the graph pass is a timestamped no-op and the
//! mosaic twin runs through `eval_*`.

use crate::gpu::allocation::CheckedBuffer as _;
use super::{bind_n, build_stage, build_stage_cached, build_stage_with_module, f32_from_bytes, param_buffer, read_bytes, LazyPipeline, StagePipe, IMAGE};
use bytemuck::Zeroable;
use crate::gpu::plan::Stage;
use crate::gpu::GpuError;
use std::time::Duration;
use lx_op_colorin::{Piece, LUT_SAMPLES};
use lx_op_highlights::{mode, round_size, Ctx as HlCtx, Data as HlData, Error as HlError, Roi, CLIP_MAGICS};
use lx_op_rawprepare::{readable_rows, Call, Ctx as RpCtx, Data as RpData, GainMaps};
use lx_op_temperature::Data as TpData;

const RAWPREPARE_WGSL: &str = include_str!("../rawprepare.wgsl");
const TEMPERATURE_WGSL: &str = include_str!("../temperature.wgsl");
const HIGHLIGHTS_WGSL: &str = concat!(include_str!("../ucrt_math.wgsl"), include_str!("../highlights.wgsl"));
const COLORIN_WGSL: &str = concat!(include_str!("../ucrt_math.wgsl"), include_str!("../colorin.wgsl"));
const NOOP_WGSL: &str = "@compute @workgroup_size(1) fn cs() {}";

const HL_CLIP_RGBA: u32 = 0;
const HL_CLIP_MOSAIC: u32 = 1;
const HL_MASK: u32 = 2;
const HL_DILATE: u32 = 3;
const HL_REDUCE: u32 = 4;
const HL_FOLD: u32 = 5;
const HL_RECON: u32 = 6;
const HL_CLEAR: u32 = 7;
const HL_GATHER: u32 = 8;
const HL_COMPACT: u32 = 9;
const HL_REDUCE_NATIVE_COMPACT: u32 = 10;
/// 256 band accumulator words, then four bitmasks per colour and 128-pixel tile.
/// 64 MiB covers opposed-highlights partials through 100 MP Bayer frames.
/// 16 MiB was enough for about 44 million samples and overflowed on D850.
const PARTIALS_BYTES: u64 = 64 * 1024 * 1024;
const HL_TILE: u32 = 128;

const RP: usize = 0;
const TP: usize = 1;
const HL: usize = 2;
const CIN: usize = 3;

const LUT_FLOATS: usize = 3 * LUT_SAMPLES;

impl From<HlError> for GpuError {
    fn from(error: HlError) -> Self {
        Self::Message(error.to_string())
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HlTile {
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    amount: u32,
    flag: u32,
}

/// Which raw-side kernel [`GpuPipe::bench_raw`] times. The figure is the device
/// timestamp around the dispatch, with no readback.
#[derive(Clone, Copy, Debug)]
pub enum RawBench {
    RawPrepare,
    Temperature,
    HighlightsClip,
    HighlightsOpposed,
    ColorIn,
}

impl RawBench {
    pub fn label(self) -> &'static str {
        match self {
            Self::RawPrepare => "rawprepare",
            Self::Temperature => "temperature",
            Self::HighlightsClip => "highlights clip",
            Self::HighlightsOpposed => "highlights opposed",
            Self::ColorIn => "colorin",
        }
    }
}

#[link(name = "ucrt")]
unsafe extern "C" {
    #[link_name = "pow"]
    fn pow_f64(x: f64, y: f64) -> f64;
}

fn powd(x: f64, y: f64) -> f64 {
    unsafe { pow_f64(x, y) }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RpParams {
    width: u32,
    height: u32,
    in_stride: u32,
    out_stride: u32,
    read_x: u32,
    read_y: u32,
    crop_x: u32,
    crop_y: u32,
    out_x: u32,
    out_y: u32,
    site_x: u32,
    site_y: u32,
    channels: u32,
    mosaic: u32,
    apply_gain: u32,
    map_h: u32,
    map_w: u32,
    sub0: f32,
    sub1: f32,
    sub2: f32,
    sub3: f32,
    div0: f32,
    div1: f32,
    div2: f32,
    div3: f32,
    im_to_rel_x: f32,
    im_to_rel_y: f32,
    rel_to_map_x: f32,
    rel_to_map_y: f32,
    origin_h: f32,
    origin_v: f32,
    off0: u32,
    off1: u32,
    off2: u32,
    off3: u32,
    mw0: u32,
    mw1: u32,
    mw2: u32,
    mw3: u32,
    gain_len: u32,
    packed_u16: u32,
    pad_g1: u32,
    pad_g2: u32,
    pad_g3: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TpParams {
    width: u32,
    height: u32,
    stride: u32,
    kind: u32,
    origin_x: u32,
    origin_y: u32,
    filters: u32,
    pad0: u32,
    c0: f32,
    c1: f32,
    c2: f32,
    c3: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HlParams {
    op: u32,
    linear: u32,
    width: u32,
    height: u32,
    stride: u32,
    out_w: u32,
    out_h: u32,
    out_stride: u32,
    filters: u32,
    mwidth: u32,
    mheight: u32,
    msize: u32,
    bands: u32,
    per: u32,
    in_x: i32,
    in_y: i32,
    out_x: i32,
    out_y: i32,
    clear_n: u32,
    clear_span: u32,
    passthru: u32,
    pad_u: u32,
    clip0: f32,
    clip1: f32,
    clip2: f32,
    clip3: f32,
    corr0: f32,
    corr1: f32,
    corr2: f32,
    corr3: f32,
    lo0: f32,
    lo1: f32,
    lo2: f32,
    lo3: f32,
    gate: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
    pad3: f32,
    pad4: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CinParams {
    width: u32,
    height: u32,
    stride: u32,
    mode: u32,
    blue: u32,
    clip: u32,
    sum_n: u32,
    sum_l: u32,
    corr0: f32,
    corr1: f32,
    corr2: f32,
    corr3: f32,
    d50_0: f32,
    d50_1: f32,
    d50_2: f32,
    epsilon: f32,
    kappa: f32,
    inv_116: f32,
    blue_gain: f32,
    rec2020: u32,
    cm: [f32; 16],
    nm: [f32; 16],
    lm: [f32; 16],
    unb: [f32; 12],
}

const _: () = assert!(std::mem::size_of::<RpParams>() == 176);
const _: () = assert!(std::mem::size_of::<TpParams>() == 48);
const _: () = assert!(std::mem::size_of::<HlParams>() == 160);
const _: () = assert!(std::mem::size_of::<CinParams>() == 320);

struct Held {
    buf: wgpu::Buffer,
    bytes: u64,
}

struct RpState {
    params: RpParams,
    gain: Vec<f32>,
}

struct TpState {
    coeffs: [f32; 4],
    filters: u32,
    xt: [u32; 36],
}

struct HlState {
    geom: HlGeom,
}

struct CinState {
    params: CinParams,
    lut: Vec<f32>,
}

/// Chrominance geometry shared by the mosaic and linear opposed passes.
struct HlGeom {
    reference_order: bool,
    reconstruction: i32,
    linear: bool,
    filters: u32,
    clips: [f32; 4],
    corr: [f32; 4],
    lo: [f32; 4],
    gate: f32,
    quality: bool,
    opposed: bool,
    passthru: bool,
    xt: [u32; 36],
    /// Clip uses one threshold in `clips[0]` for every RGBA lane.
    rgba_clip: bool,
}

pub(super) struct RawTwins {
    rp: StagePipe,
    tp: StagePipe,
    hl: [StagePipe; 11],
    hl_lch: std::sync::OnceLock<StagePipe>,
    hl_inpaint: std::sync::OnceLock<StagePipe>,
    hl_io: std::sync::OnceLock<[StagePipe; 5]>,
    hl_blur: std::sync::OnceLock<StagePipe>,
    hl_guide: std::sync::OnceLock<StagePipe>,
    hl_morph: std::sync::OnceLock<StagePipe>,
    hl_weights: std::sync::OnceLock<StagePipe>,
    hl_recovery_gauss: std::sync::OnceLock<StagePipe>,
    hl_submission_peak_ns: std::sync::atomic::AtomicU64,
    hl_gpu_ns: std::sync::atomic::AtomicU64,
    hl_upload_ns: std::sync::atomic::AtomicU64,
    hl_download_ns: std::sync::atomic::AtomicU64,
    hl_profile: std::sync::atomic::AtomicBool,
    cin: StagePipe,
    noop: StagePipe,
    noop_group: wgpu::BindGroup,
    rp_params: wgpu::Buffer,
    tp_params: wgpu::Buffer,
    hl_params: [wgpu::Buffer; 12],
    cin_params: wgpu::Buffer,
    gain: wgpu::Buffer,
    gain_cap: u64,
    xt: wgpu::Buffer,
    lut: wgpu::Buffer,
    partials: wgpu::Buffer,
    chroma: wgpu::Buffer,
    dummy: wgpu::Buffer,
    prefix: [Option<Held>; 2],
    colorin: Option<Held>,
    mask: Option<Held>,
    live: [bool; 4],
    /// Four-channel work that can read and write the resident RGBA image.
    rgba: [bool; 4],
    rp_state: Option<RpState>,
    tp_state: Option<TpState>,
    hl_state: Option<HlState>,
    cin_state: Option<CinState>,
    aux_bytes: u64,
}

impl RawTwins {
    pub(super) fn native_bayer_pipelines(&self) -> impl Iterator<Item = &LazyPipeline> {
        [&self.rp, &self.hl[HL_REDUCE_NATIVE_COMPACT as usize], &self.tp].into_iter()
            .chain(self.hl.iter().enumerate().filter_map(|(op, stage)| {
                (!matches!(op as u32, HL_CLIP_RGBA | HL_REDUCE | HL_REDUCE_NATIVE_COMPACT)).then_some(stage)
            }))
            .chain([&self.cin, &self.noop]).map(|stage| &stage.pipeline)
    }

    pub(super) fn new(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>) -> Self {
        let build = |label, shader, entry, bindings| {
            build_stage_cached(device, label, shader, entry, bindings, false, cache.cloned())
        };
        let rp = build("rawprepare", RAWPREPARE_WGSL, "cs", &[
            (0, true), (1, false), (2, true), (3, true),
        ]);
        let tp = build("temperature", TEMPERATURE_WGSL, "cs", &[
            (0, true), (1, false), (2, true), (3, true),
        ]);
        // The opposed passes share WGSL parsing and validation, while each
        // entry point still gets its own lazy compute pipeline.
        let opposed = std::sync::Arc::new(std::sync::OnceLock::<wgpu::ShaderModule>::new());
        let hl = std::array::from_fn(|op| {
            let bindings = &[(0, true), (1, false), (2, false), (3, false), (4, false), (5, true), (6, true)];
            let entry = match op as u32 {
                HL_CLIP_RGBA | HL_CLIP_MOSAIC => return build("highlights", include_str!("../highlights_clip.wgsl"), "cs", bindings),
                HL_MASK => "mask_pixels",
                HL_DILATE => "dilate",
                HL_REDUCE => "reduce",
                HL_FOLD => "fold",
                HL_RECON => "reconstruct",
                HL_CLEAR => "clear_mask",
                HL_GATHER => "gather",
                HL_COMPACT => "compact",
                HL_REDUCE_NATIVE_COMPACT => "reduce_native_compact",
                _ => unreachable!(),
            };
            let opposed = opposed.clone();
            let shader_entry = entry.to_owned();
            build_stage_with_module(device, "highlights", entry, bindings, cache.cloned(), move |device, label, _| {
                (
                    opposed.get_or_init(|| device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some(label),
                        source: wgpu::ShaderSource::Wgsl(HIGHLIGHTS_WGSL.into()),
                    })).clone(),
                    shader_entry.clone(),
                )
            })
        });
        let cin = build("colorin", COLORIN_WGSL, "cs", &[
            (0, true), (1, false), (2, true), (3, true),
        ]);
        let noop = build("raw-noop", NOOP_WGSL, "cs", &[]);
        let noop_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("raw-noop"),
            layout: &noop.layout,
            entries: &[],
        });
        let hl_params = std::array::from_fn(|i| {
            param_buffer(device, "highlights-params", std::mem::size_of::<HlParams>() as u64 + i as u64 * 0)
        });
        let gain_cap = 4096u64;
        let lut_bytes = (LUT_FLOATS * 4) as u64;
        let mut aux = std::mem::size_of::<RpParams>() as u64
            + std::mem::size_of::<TpParams>() as u64
            + std::mem::size_of::<HlParams>() as u64 * 12
            + std::mem::size_of::<CinParams>() as u64
            + gain_cap
            + 256
            + lut_bytes
            + PARTIALS_BYTES
            + 256
            + 256;
        let _ = &mut aux;
        Self {
            rp,
            tp,
            hl,
            hl_lch: std::sync::OnceLock::new(),
            hl_inpaint: std::sync::OnceLock::new(),
            hl_io: std::sync::OnceLock::new(),
            hl_blur: std::sync::OnceLock::new(),
            hl_guide: std::sync::OnceLock::new(),
            hl_morph: std::sync::OnceLock::new(),
            hl_weights: std::sync::OnceLock::new(),
            hl_recovery_gauss: std::sync::OnceLock::new(),
            hl_submission_peak_ns: std::sync::atomic::AtomicU64::new(0),
            hl_gpu_ns: std::sync::atomic::AtomicU64::new(0),
            hl_upload_ns: std::sync::atomic::AtomicU64::new(0),
            hl_download_ns: std::sync::atomic::AtomicU64::new(0),
            hl_profile: std::sync::atomic::AtomicBool::new(false),
            cin,
            noop,
            noop_group,
            rp_params: param_buffer(device, "rawprepare-params", std::mem::size_of::<RpParams>() as u64),
            tp_params: param_buffer(device, "temperature-params", std::mem::size_of::<TpParams>() as u64),
            hl_params,
            cin_params: param_buffer(device, "colorin-params", std::mem::size_of::<CinParams>() as u64),
            gain: param_buffer(device, "rawprepare-gain", gain_cap),
            gain_cap,
            xt: param_buffer(device, "cfa-xtrans", 256),
            lut: param_buffer(device, "colorin-lut", lut_bytes),
            partials: param_buffer(device, "highlights-partials", PARTIALS_BYTES),
            chroma: param_buffer(device, "highlights-chroma", 256),
            dummy: param_buffer(device, "raw-dummy", 256),
            prefix: [None, None],
            colorin: None,
            mask: None,
            live: [false; 4],
            rgba: [false; 4],
            rp_state: None,
            tp_state: None,
            hl_state: None,
            cin_state: None,
            aux_bytes: aux,
        }
    }

    pub(super) fn aux_bytes(&self) -> u64 {
        self.aux_bytes
    }

    fn prefix_count(&self) -> usize {
        (0..3).filter(|&i| self.live[i] && self.rgba[i]).count()
    }

    fn ordinal(&self, stage: usize) -> Option<usize> {
        if !(self.live[stage] && self.rgba[stage]) {
            return None;
        }
        Some((0..stage).filter(|&i| self.live[i] && self.rgba[i]).count())
    }

    pub(super) fn graph_bytes(&self) -> u64 {
        self.prefix.iter().flatten().map(|h| h.bytes).sum::<u64>()
            + self.colorin.as_ref().map(|h| h.bytes).unwrap_or(0)
            + self.mask.as_ref().map(|h| h.bytes).unwrap_or(0)
    }
}

impl super::GpuPipe {
    /// Allocate or drop the RGBA prefix, colorin output and highlights mask
    /// so they match the live four-channel stages and the current frame.
    pub(in crate::gpu::pipe) fn prepare_raw_graph(&mut self) -> Result<(), GpuError> {
        let Some(bytes) = self.images.as_ref().map(|images| images.f32_bytes) else {
            return Ok(());
        };
        let want_prefix = self.raw.prefix_count() > 0;
        let want_colorin = self.raw.live[CIN] && self.raw.rgba[CIN];
        let want_mask = self.raw.live[HL] && self.raw.rgba[HL]
            && self.raw.hl_state.as_ref().is_some_and(|s| s.geom.opposed && s.geom.quality);
        if !want_prefix {
            self.release_prefix();
        } else if self.raw.prefix[0].as_ref().is_none_or(|h| h.bytes != bytes) {
            self.release_prefix();
            let a = self.pooled("raw-prefix-a", bytes);
            let b = self.pooled("raw-prefix-b", bytes);
            self.raw.prefix = [Some(Held { buf: a, bytes }), Some(Held { buf: b, bytes })];
        }
        if !want_colorin {
            self.release_colorin();
        } else if self.raw.colorin.as_ref().is_none_or(|h| h.bytes != bytes) {
            self.release_colorin();
            let buf = self.pooled("colorin-out", bytes);
            self.raw.colorin = Some(Held { buf, bytes });
        }
        let mask_bytes = if want_mask { self.highlights_mask_bytes()? } else { 0 };
        if mask_bytes == 0 {
            self.release_mask();
        } else if self.raw.mask.as_ref().is_none_or(|h| h.bytes != mask_bytes) {
            self.release_mask();
            let buf = self.pooled("highlights-mask", mask_bytes);
            self.raw.mask = Some(Held { buf, bytes: mask_bytes });
        }
        Ok(())
    }

    pub(in crate::gpu::pipe) fn release_raw_graph(&mut self) {
        self.release_prefix();
        self.release_colorin();
        self.release_mask();
    }

    fn release_prefix(&mut self) {
        let prefix = std::mem::replace(&mut self.raw.prefix, [None, None]);
        for slot in prefix {
            if let Some(held) = slot {
                self.destroy_buf(held.buf, held.bytes);
            }
        }
    }

    fn release_colorin(&mut self) {
        if let Some(held) = self.raw.colorin.take() {
            self.destroy_buf(held.buf, held.bytes);
        }
    }

    /// Hand the finished colorin plane to the stages that follow.
    pub(in crate::gpu::pipe) fn recycle_colorin(&mut self) {
        if let Some(held) = self.raw.colorin.take() {
            self.pool.recycle(held.buf, held.bytes, IMAGE);
        }
    }

    fn release_mask(&mut self) {
        if let Some(held) = self.raw.mask.take() {
            self.destroy_buf(held.buf, held.bytes);
        }
    }

    fn highlights_mask_bytes(&self) -> Result<u64, GpuError> {
        let (w, h) = (self.width, self.height);
        let msize = mask_size(w, h);
        let bytes = align_up((6 * msize.max(1)) * 4, 16);
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if bytes > limit {
            return Err(GpuError::Message(format!(
                "highlights mask is {bytes} bytes, above the storage binding limit {limit}"
            )));
        }
        Ok(bytes)
    }

    /// Buffer the exposure stage reads. The RGBA raw prefix when one is live.
    pub(in crate::gpu::pipe) fn exposure_source(&self) -> Option<wgpu::Buffer> {
        let n = self.raw.prefix_count();
        if n == 0 {
            return None;
        }
        self.raw.prefix[(n - 1) % 2].as_ref().map(|h| h.buf.clone())
    }

    /// Colorin's RGBA output, when that stage is live on the graph.
    pub(in crate::gpu::pipe) fn colorin_output(&self) -> Option<wgpu::Buffer> {
        if self.raw.live[CIN] && self.raw.rgba[CIN] {
            self.raw.colorin.as_ref().map(|held| held.buf.clone())
        } else {
            None
        }
    }

    pub(in crate::gpu::pipe) fn encode_raw_stage(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        stage: Stage,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let idx = match stage {
            Stage::RawPrepare => RP,
            Stage::Temperature => TP,
            Stage::Highlights => HL,
            Stage::ColorIn => CIN,
            _ => return,
        };
        if !(self.raw.live[idx] && self.raw.rgba[idx]) {
            self.record(encoder, &self.raw.noop.pipeline, &self.raw.noop_group, 1, 1, begin, end);
            return;
        }
        match stage {
            Stage::RawPrepare => self.encode_rawprepare(encoder, begin, end),
            Stage::Temperature => self.encode_temperature(encoder, begin, end),
            Stage::Highlights => self.encode_highlights_graph(encoder, begin, end),
            Stage::ColorIn => self.encode_colorin_graph(encoder, begin, end),
            _ => {}
        }
    }

    pub(in crate::gpu::pipe) fn stamp_noop(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        self.record(encoder, &self.raw.noop.pipeline, &self.raw.noop_group, 1, 1, begin, end);
    }

    fn chain_buffers(&self, ordinal: usize) -> (wgpu::Buffer, wgpu::Buffer) {
        let images = self.images.as_ref().expect("frame");
        let src = if ordinal == 0 {
            images.source.as_ref().expect("working image").clone()
        } else {
            self.raw.prefix[(ordinal - 1) % 2].as_ref().expect("raw prefix").buf.clone()
        };
        let dst = self.raw.prefix[ordinal % 2].as_ref().expect("raw prefix").buf.clone();
        (src, dst)
    }

    fn encode_rawprepare(&self, encoder: &mut wgpu::CommandEncoder, begin: Option<u32>, end: Option<u32>) {
        let Some(state) = &self.raw.rp_state else { return };
        let Some(ord) = self.raw.ordinal(RP) else { return };
        let (src, dst) = self.chain_buffers(ord);
        let mut params = state.params;
        params.width = self.width;
        params.height = self.height;
        params.in_stride = self.stride;
        params.out_stride = self.stride;
        params.read_x = 0;
        params.read_y = 0;
        self.core.queue.write_buffer(&self.raw.rp_params, 0, bytemuck::bytes_of(&params));
        self.write_gain(&state.gain);
        let group = bind_n(&self.core.device, &self.raw.rp.layout, &[
            &src, &dst, &self.raw.rp_params, &self.raw.gain,
        ]);
        let (nx, ny) = grid32(self.width, self.height);
        self.record(encoder, &self.raw.rp.pipeline, &group, nx, ny, begin, end);
    }

    fn encode_temperature(&self, encoder: &mut wgpu::CommandEncoder, begin: Option<u32>, end: Option<u32>) {
        let Some(state) = &self.raw.tp_state else { return };
        let Some(ord) = self.raw.ordinal(TP) else { return };
        let (src, dst) = self.chain_buffers(ord);
        let params = tp_params(self.width, self.height, self.stride, 2, [0, 0], state.filters, state.coeffs);
        self.core.queue.write_buffer(&self.raw.tp_params, 0, bytemuck::bytes_of(&params));
        self.core.queue.write_buffer(&self.raw.xt, 0, bytemuck::cast_slice(&state.xt));
        let group = bind_n(&self.core.device, &self.raw.tp.layout, &[
            &src, &dst, &self.raw.tp_params, &self.raw.xt,
        ]);
        let (nx, ny) = grid32(self.width, self.height);
        self.record(encoder, &self.raw.tp.pipeline, &group, nx, ny, begin, end);
    }

    fn encode_colorin_graph(&self, encoder: &mut wgpu::CommandEncoder, begin: Option<u32>, end: Option<u32>) {
        let ready = {
            let Some(state) = &self.raw.cin_state else { return };
            let mut params = state.params;
            params.width = self.width;
            params.height = self.height;
            params.stride = self.stride;
            self.core.queue.write_buffer(&self.raw.cin_params, 0, bytemuck::bytes_of(&params));
            if !state.lut.is_empty() {
                self.core.queue.write_buffer(&self.raw.lut, 0, bytemuck::cast_slice(&state.lut));
            }
            self.raw.colorin.as_ref().map(|held| held.buf.clone())
        };
        let Some(dst) = ready else { return };
        let src = self.colorin_source();
        let group = bind_n(&self.core.device, &self.raw.cin.layout, &[
            &src, &dst, &self.raw.cin_params, &self.raw.lut,
        ]);
        self.record(
            encoder,
            &self.raw.cin.pipeline,
            &group,
            self.width.div_ceil(16),
            self.height.div_ceil(16),
            begin,
            end,
        );
        self.encode_structure(encoder, &dst);
    }

    fn encode_highlights_graph(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let Some(state) = &self.raw.hl_state else { return };
        let Some(ord) = self.raw.ordinal(HL) else { return };
        let (src, dst) = self.chain_buffers(ord);
        let mask = self.raw.mask.as_ref().map(|h| h.buf.clone()).unwrap_or_else(|| self.raw.dummy.clone());
        self.dispatch_highlights(
            Some(encoder),
            &src,
            &dst,
            &mask,
            &state.geom,
            self.width,
            self.height,
            self.stride,
            self.width,
            self.height,
            self.stride,
            0,
            0,
            0,
            0,
            begin,
            end,
            false,
        );
    }

    /// `(sample - sub) / div` on the GPU, then the bilinear gain when the data asks for it.
    /// `src` is already f32: a u16 sample converts exactly with `as f32` on the CPU.
    pub fn eval_rawprepare(
        &mut self,
        data: &RpData,
        call: &Call,
        channels: usize,
        src: &[f32],
        ctx: &RpCtx<'_>,
    ) -> Result<Vec<f32>, GpuError> {
        self.require_f64("rawprepare")?;
        if channels == 0 || channels > 4 || call.width == 0 {
            return Ok(Vec::new());
        }
        let per = if channels == 1 { 1 } else { channels };
        let rows = readable_rows(call, src.len(), per).min(call.height);
        if rows == 0 {
            return Ok(Vec::new());
        }
        let (params, gain) = pack_rawprepare(data, call, channels, rows, ctx, src.len());
        let out_n = rows * call.width * per;
        let pipeline = self.raw.rp.pipeline.clone();
        let layout = self.raw.rp.layout.clone();
        let params_buf = self.raw.rp_params.clone();
        let gain_buf = self.raw.gain.clone();
        self.run_f32(
            &pipeline,
            &layout,
            src,
            out_n,
            &params,
            &params_buf,
            Some(&gain),
            &gain_buf,
            grid32(call.width as u32, rows as u32),
        )
    }

    /// Bayer, X-Trans or four-lane white balance. `origin` is added to the global id
    /// before the CFA lookup. The CPU mosaic walks output-local coordinates, so a
    /// fixture replay passes origin 0.
    pub fn eval_temperature(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        data: &TpData,
        filters: u32,
        xtrans: &[u8; 36],
        origin: [u32; 2],
    ) -> Result<Vec<f32>, GpuError> {
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        let kind = if filters == 0 { 2 } else if filters == 9 { 1 } else { 0 };
        let per = if kind == 2 { 4 } else { 1 };
        let need = (width as usize) * (height as usize) * per;
        if input.len() < need {
            return Err(GpuError::Message(format!(
                "temperature input {} is shorter than {width}x{height} x {per}",
                input.len()
            )));
        }
        let xt = xt_u32(xtrans);
        let params = tp_params(width, height, width, kind, origin, filters, data.coeffs);
        self.core.queue.write_buffer(&self.raw.xt, 0, bytemuck::cast_slice(&xt));
        let pipeline = self.raw.tp.pipeline.clone();
        let layout = self.raw.tp.layout.clone();
        let params_buf = self.raw.tp_params.clone();
        let xt_buf = self.raw.xt.clone();
        self.run_f32(
            &pipeline,
            &layout,
            &input[..need],
            need,
            &params,
            &params_buf,
            None,
            &xt_buf,
            grid32(width, height),
        )
    }

    /// The port's `process` dispatch: clip, opposed, linear opposed, or the mosaic
    /// pass-through. The opposed cache is cold, so chrominance is always recomputed.
    /// Not-ported modes return an error and leave nothing implied.
    pub fn eval_highlights(
        &mut self,
        input: &[f32],
        data: &HlData,
        ctx: &HlCtx,
        roi_in: &Roi,
        roi_out: &Roi,
    ) -> Result<Vec<f32>, GpuError> {
        if ctx.filters != 0 && !ctx.mask_passthru
            && (data.mode() == mode::LAPLACIAN || (data.mode() == mode::SEGMENTS && !ctx.fast_pipe))
        {
            return self.eval_highlights_hybrid(input, data, ctx, roi_in, roi_out);
        }
        let geom = classify_highlights(data, ctx)?;
        if geom.reconstruction != mode::CLIP {
            self.require_f64("highlights")?;
        }
        if geom.opposed && (roi_in.x != 0 || roi_in.y != 0) {
            return Err(GpuError::Message(hl_msg(&HlError::RoiOriginNotZero)));
        }
        if geom.opposed && geom.linear && roi_in.scale != roi_out.scale {
            return Err(GpuError::Message(hl_msg(&HlError::NotPorted(
                "linear opposed internal downscaler",
            ))));
        }
        let mosaic = ctx.filters != 0;
        let per_in = if mosaic { 1 } else { 4 };
        let per_out = per_in;
        let wi = roi_in.width.max(0) as usize;
        let hi = roi_in.height.max(0) as usize;
        let wo = roi_out.width.max(0) as usize;
        let ho = roi_out.height.max(0) as usize;
        if [wi, hi, wo, ho].iter().any(|&dim| dim > i32::MAX as usize) {
            return Err(GpuError::Message("highlights dimensions exceed shader indices".into()));
        }
        let src_n = wi.checked_mul(hi).and_then(|n| n.checked_mul(per_in))
            .ok_or_else(|| GpuError::Message("highlights input size overflow".into()))?;
        let out_n = wo.checked_mul(ho).and_then(|n| n.checked_mul(per_out))
            .ok_or_else(|| GpuError::Message("highlights output size overflow".into()))?;
        if input.len() < src_n || (geom.rgba_clip && out_n > src_n) {
            return Err(GpuError::Message(hl_msg(&HlError::BufferTooSmall)));
        }
        if wo == 0 || ho == 0 {
            return Ok(Vec::new());
        }
        let new_scan = matches!(geom.reconstruction, mode::LCH | mode::INPAINT);
        if new_scan && (wo > wi || ho > hi || wi.saturating_mul(hi) > i32::MAX as usize
            || (geom.filters == 9 && geom.xt.iter().any(|&c| c >= 3))) {
            return Err(GpuError::Message("invalid highlights mosaic geometry".into()));
        }
        let limit = self.core.device.limits().max_storage_buffer_binding_size as usize;
        // Scratch buffers are rounded to 16 bytes. Round the limit down so
        // checking even a maliciously large dimension cannot overflow.
        let aligned_limit = limit / 16 * 16;
        if src_n > aligned_limit / 4
            || out_n > aligned_limit / 4
            || (new_scan && wo.max(ho).saturating_mul(16) > limit) {
            return Err(GpuError::Message("highlights image exceeds storage binding limit".into()));
        }
        let (src, dst, mask) = self.highlights_scratch(&input[..src_n], out_n, &geom, wi as u32, hi as u32)?;
        if new_scan {
            self.dispatch_highlights_modes(&src, &dst, &geom, wi as u32, hi as u32, wo as u32, ho as u32);
        } else {
            self.dispatch_highlights(
                None,
                &src,
                &dst,
                &mask,
                &geom,
                wi as u32,
                hi as u32,
                wi as u32,
                wo as u32,
                ho as u32,
                wo as u32,
                roi_in.x as i32,
                roi_in.y as i32,
                roi_out.x as i32,
                roi_out.y as i32,
                None,
                None,
                false,
            );
        }
        let bytes = align_up(out_n as u64 * 4, 16);
        let raw = self.highlights_download(&dst, bytes)?;
        let out = f32_from_bytes(&raw).into_iter().take(out_n).collect();
        self.pool.recycle(src, align_up(src_n as u64 * 4, 16), IMAGE);
        self.pool.recycle(dst, bytes, IMAGE);
        if geom.opposed {
            let mask_bytes = mask.size();
            self.pool.recycle(mask, mask_bytes, IMAGE);
        }
        Ok(out)
    }

    /// Opposed highlights as the resident graph queues it. The colour offset
    /// is computed in every call.
    #[doc(hidden)]
    pub fn bench_resident_highlights(
        &mut self, input: &[f32], data: &HlData, ctx: &HlCtx, roi_in: &Roi, roi_out: &Roi,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        let geom = classify_highlights(data, ctx)?;
        let [wi, hi, wo, ho] = [roi_in.width, roi_in.height, roi_out.width, roi_out.height].map(|v| v.max(0) as u32);
        if !geom.opposed || geom.linear || input.len() as u64 != u64::from(wi) * u64::from(hi) {
            return Err(GpuError::Message("expected an opposed sensor mosaic".into()));
        }
        let count = wo as usize * ho as usize;
        let bytes = align_up(count as u64 * 4, 16);
        let mask_bytes = self.hl_eval_mask_bytes(wi, hi, geom.linear);
        let (elapsed, mut output) = self.bench_resident(input, bytes, |pipe, src| {
            let dst = pipe.pooled("highlights benchmark result", bytes);
            let mask = pipe.pooled("highlights benchmark mask", mask_bytes);
            // One command buffer, as in the graph of a photo.
            let mut encoder = pipe.core.device.create_command_encoder(&Default::default());
            pipe.dispatch_highlights(Some(&mut encoder), src, &dst, &mask, &geom, wi, hi, wi, wo, ho, wo,
                roi_in.x as i32, roi_in.y as i32, roi_out.x as i32, roi_out.y as i32, None, None, false);
            pipe.core.queue.submit([encoder.finish()]);
            pipe.pool.recycle(mask, mask_bytes, IMAGE);
            Ok(dst)
        })?;
        output.truncate(count);
        Ok((elapsed, output))
    }

    /// Reset the measured wall-clock peak for highlights compute submissions.
    pub fn reset_highlights_submission_peak(&self) {
        self.raw.hl_submission_peak_ns.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn highlights_submission_peak(&self) -> Duration {
        Duration::from_nanos(self.raw.hl_submission_peak_ns.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Profile compute timestamps independently of host transfers and waits.
    pub fn set_highlights_profiling(&self, enabled: bool) {
        self.raw.hl_gpu_ns.store(0, std::sync::atomic::Ordering::Relaxed);
        self.raw.hl_upload_ns.store(0, std::sync::atomic::Ordering::Relaxed);
        self.raw.hl_download_ns.store(0, std::sync::atomic::Ordering::Relaxed);
        self.raw.hl_profile.store(enabled, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn highlights_gpu_time(&self) -> Option<Duration> {
        self.timestamps.as_ref()?;
        Some(Duration::from_nanos(self.raw.hl_gpu_ns.load(std::sync::atomic::Ordering::Relaxed)))
    }

    /// Synchronous image-plane transfer wall times in the profiling run.
    pub fn highlights_transfer_times(&self) -> (Duration, Duration) {
        let load = |counter: &std::sync::atomic::AtomicU64| Duration::from_nanos(counter.load(std::sync::atomic::Ordering::Relaxed));
        (load(&self.raw.hl_upload_ns), load(&self.raw.hl_download_ns))
    }

    fn highlights_upload(&self, buffer: &wgpu::Buffer, bytes: &[u8]) {
        let start = std::time::Instant::now();
        self.core.queue.write_buffer(buffer, 0, bytes);
        if self.raw.hl_profile.load(std::sync::atomic::Ordering::Relaxed) {
            self.core.queue.submit([]);
            self.core.wait();
            self.raw.hl_upload_ns.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn highlights_download(&self, buffer: &wgpu::Buffer, bytes: u64) -> Result<Vec<u8>, GpuError> {
        let start = std::time::Instant::now();
        let result = read_bytes(&self.core, buffer, bytes);
        if self.raw.hl_profile.load(std::sync::atomic::Ordering::Relaxed) {
            self.raw.hl_download_ns.fetch_add(start.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        }
        result
    }

    fn highlights_submit(&self, record: impl FnOnce(&mut wgpu::CommandEncoder, Option<u32>, Option<u32>)) {
        let profile = self.raw.hl_profile.load(std::sync::atomic::Ordering::Relaxed);
        let ts = self.timestamps.as_ref().filter(|_| profile);
        let mut encoder = self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("highlights eval"),
        });
        record(&mut encoder, ts.map(|_| 0), ts.map(|_| 1));
        if let Some(ts) = ts {
            encoder.resolve_query_set(&ts.set, 0..2, &ts.resolve, 0);
            encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, 16);
        }
        let command = encoder.finish();
        let start = std::time::Instant::now();
        self.core.queue.submit([command]);
        self.core.wait();
        self.note_highlights_submission(start.elapsed());
        if ts.is_some() {
            if let Some(span) = self.read_span() {
                self.raw.hl_gpu_ns.fetch_add(span.as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }

    fn note_highlights_submission(&self, elapsed: Duration) {
        self.raw.hl_submission_peak_ns.fetch_max(elapsed.as_nanos().min(u64::MAX as u128) as u64,
            std::sync::atomic::Ordering::Relaxed);
    }

    /// Matrix, LUT-then-matrix, or Lab copy. `curve` rebuilds the 65536-entry LUT
    /// with UCRT `pow` when `piece.nonlinear_lut` is set. An invalid matrix
    /// (and not Lab) returns zeros, which is the defined GPU result for the
    /// path the CPU leaves untouched.
    pub fn eval_colorin(
        &mut self,
        rgba: &[f32],
        width: u32,
        height: u32,
        piece: &Piece,
        corr: [f32; 4],
        curve: Option<[f64; 5]>,
    ) -> Result<Vec<f32>, GpuError> {
        self.require_f64("colorin")?;
        let n = (width as usize) * (height as usize) * 4;
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        if rgba.len() < n {
            return Err(GpuError::Message(format!(
                "colorin input {} is shorter than {width}x{height} RGBA",
                rgba.len()
            )));
        }
        if !piece.lab_copy && !piece.matrix_valid {
            return Ok(vec![0.0; n]);
        }
        let (params, lut) = pack_colorin(piece, corr, curve, width, height, width)?;
        if !lut.is_empty() {
            self.core.queue.write_buffer(&self.raw.lut, 0, bytemuck::cast_slice(&lut));
        }
        let bytes = align_up(n as u64 * 4, 16);
        let src = self.pooled("colorin-src", bytes);
        let dst = self.pooled("colorin-dst", bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(&rgba[..n]));
        self.core.queue.write_buffer(&self.raw.cin_params, 0, bytemuck::bytes_of(&params));
        let group = bind_n(&self.core.device, &self.raw.cin.layout, &[
            &src, &dst, &self.raw.cin_params, &self.raw.lut,
        ]);
        submit_xy(&self.core, &self.raw.cin.pipeline, &group, width.div_ceil(16), height.div_ceil(16));
        let raw = read_bytes(&self.core, &dst, bytes)?;
        self.pool.recycle(src, bytes, IMAGE);
        self.pool.recycle(dst, bytes, IMAGE);
        Ok(f32_from_bytes(&raw).into_iter().take(n).collect())
    }

    pub fn set_rawprepare(&mut self, data: &RpData, channels: usize, ctx: &RpCtx<'_>) -> Result<(), GpuError> {
        if let Some(native)=self.native.as_mut() {
            let raw=native.raw.as_mut().ok_or_else(|| GpuError::Message("rawprepare edit requires the native RAW source".into()))?;
            if channels!=1 || raw.crop!=data.crop { return Err(GpuError::Message("rawprepare geometry change requires a new RAW call".into())); }
            let (params,gain)=pack_rawprepare(data,&raw.call,1,raw.call.height,ctx,(native.mosaic.size()/4) as usize);
            raw.params=params; raw.gain=gain;
            self.plan.touch(Stage::RawPrepare);
            return Ok(());
        }
        self.require_f64("rawprepare")?;
        if channels == 0 || channels > 4 {
            return Err(GpuError::Message(format!("rawprepare channels {channels} are not 1..=4")));
        }
        let call = Call::new(1, 1, 1, [0, 0]);
        let (mut params, gain) = pack_rawprepare(data, &call, channels, 1, ctx, 4);
        params.width = 0;
        params.height = 0;
        let key = hash_bytes(bytemuck::bytes_of(&params));
        self.ensure_gain(&gain);
        self.raw.rp_state = Some(RpState { params, gain });
        self.raw.live[RP] = true;
        self.raw.rgba[RP] = channels == 4;
        self.plan.set_key(Stage::RawPrepare, key);
        Ok(())
    }

    pub fn set_temperature(&mut self, data: &TpData, filters: u32) -> Result<(), GpuError> {
        if let Some(native) = self.native.as_mut() {
            let raw = native.raw.as_mut().ok_or_else(|| GpuError::Message("temperature edit requires the native RAW source".into()))?;
            if native.filters != filters { return Err(GpuError::Message("temperature CFA differs from native source".into())); }
            raw.temperature = *data;
            self.plan.touch(Stage::Temperature);
            return Ok(());
        }
        let xt = [0u32; 36];
        let key = hash_f32(&data.coeffs) ^ u64::from(filters);
        self.raw.tp_state = Some(TpState { coeffs: data.coeffs, filters, xt });
        self.raw.live[TP] = true;
        self.raw.rgba[TP] = filters == 0;
        self.plan.set_key(Stage::Temperature, key);
        Ok(())
    }

    pub fn set_highlights(&mut self, data: &HlData, ctx: &HlCtx) -> Result<(), GpuError> {
        if self.native.is_some() {
            let geom = classify_highlights(data,ctx)?;
            if !geom.passthru && matches!(geom.reconstruction,mode::LAPLACIAN | mode::SEGMENTS) { return Err(GpuError::Message("native RAW requires a fully GPU highlights mode".into())); }
            let native = self.native.as_mut().unwrap();
            if native.filters != ctx.filters { return Err(GpuError::Message("highlights CFA differs from native source".into())); }
            if let Some((cfa, _)) = &native.xtrans {
                if !cfa.iter().flatten().copied().map(u32::from).eq(geom.xt) {
                    return Err(GpuError::Message("highlights CFA differs from native source".into()));
                }
            }
            let raw = native.raw.as_mut().ok_or_else(|| GpuError::Message("highlights edit requires the native RAW source".into()))?;
            raw.highlights=geom;
            native.scaler=ctx.processed_maximum[..3].iter().copied().fold(1.0f32,f32::max);
            native.amaze_clip=lx_op_demosaic_rcd::processed_minimum(&ctx.processed_maximum);
            self.plan.touch(Stage::Highlights);
            return Ok(());
        }
        let geom = classify_highlights(data, ctx)?;
        if geom.reconstruction != mode::CLIP {
            self.require_f64("highlights")?;
        }
        let rgba = ctx.filters == 0;
        let mut key = hash_f32(&geom.clips) ^ hash_f32(&geom.corr) ^ u64::from(geom.filters) ^ u64::from(geom.opposed) ^ ((geom.reconstruction as u64) << 32);
        if matches!(geom.reconstruction, mode::LAPLACIAN | mode::SEGMENTS) {
            key ^= hash_bytes(&data.params.to_bytes());
        }
        self.raw.hl_state = Some(HlState { geom });
        self.raw.live[HL] = true;
        self.raw.rgba[HL] = rgba;
        self.plan.set_key(Stage::Highlights, key);
        Ok(())
    }

    pub fn set_colorin(
        &mut self,
        piece: &Piece,
        corr: [f32; 4],
        curve: Option<[f64; 5]>,
    ) -> Result<(), GpuError> {
        self.set_colorin_output(piece, corr, curve, false)
    }

    pub(crate) fn set_colorin_rec2020(
        &mut self, piece: &Piece, corr: [f32; 4],
    ) -> Result<(), GpuError> {
        self.set_colorin_output(piece, corr, None, true)
    }

    #[doc(hidden)]
    pub fn bench_set_colorin_rec2020(&mut self, piece: &Piece, correction: [f32; 4]) -> Result<(), GpuError> {
        self.set_colorin_rec2020(piece, correction)
    }

    fn set_colorin_output(
        &mut self,
        piece: &Piece,
        corr: [f32; 4],
        curve: Option<[f64; 5]>,
        rec2020: bool,
    ) -> Result<(), GpuError> {
        self.require_f64("colorin")?;
        let (mut params, lut) = if !piece.lab_copy && !piece.matrix_valid {
            (colorin_zeros(), Vec::new())
        } else {
            pack_colorin(piece, corr, curve, 1, 1, 1)?
        };
        params.rec2020 = u32::from(rec2020);
        let key = hash_bytes(bytemuck::bytes_of(&params)) ^ hash_f32(&lut) ^ u64::from(self.structure.to_bits())
            ^ if self.structure != 0. { (u64::from(self.structure_gain.to_bits()) << 32).rotate_left(1) ^ u64::from(self.structure_input.to_bits()).rotate_left(17) } else { 0 };
        self.raw.cin_state = Some(CinState { params, lut });
        self.raw.live[CIN] = true;
        self.raw.rgba[CIN] = true;
        self.plan.set_key(Stage::ColorIn, key);
        Ok(())
    }

    fn write_gain(&self, gain: &[f32]) {
        if gain.is_empty() {
            return;
        }
        let bytes = (gain.len() * 4) as u64;
        if bytes > self.raw.gain_cap {
            return;
        }
        self.core.queue.write_buffer(&self.raw.gain, 0, bytemuck::cast_slice(gain));
    }

    fn ensure_gain(&mut self, gain: &[f32]) {
        let bytes = align_up((gain.len().max(1) * 4) as u64, 16);
        if bytes <= self.raw.gain_cap {
            if !gain.is_empty() {
                self.core.queue.write_buffer(&self.raw.gain, 0, bytemuck::cast_slice(gain));
            }
            return;
        }
        let buf = param_buffer(&self.core.device, "rawprepare-gain", bytes);
        self.core.queue.write_buffer(&buf, 0, bytemuck::cast_slice(gain));
        self.raw.gain = buf;
        self.raw.gain_cap = bytes;
    }

    #[allow(clippy::too_many_arguments)]
    fn run_f32<T: bytemuck::Pod>(
        &mut self,
        pipeline: &wgpu::ComputePipeline,
        layout: &wgpu::BindGroupLayout,
        src_px: &[f32],
        out_n: usize,
        params: &T,
        params_buf: &wgpu::Buffer,
        gain: Option<&[f32]>,
        extra: &wgpu::Buffer,
        grid: (u32, u32),
    ) -> Result<Vec<f32>, GpuError> {
        if let Some(g) = gain {
            self.ensure_gain(g);
        }
        let src_bytes = align_up((src_px.len().max(1) * 4) as u64, 16);
        let dst_bytes = align_up((out_n.max(1) * 4) as u64, 16);
        let src = self.pooled("raw-eval-src", src_bytes);
        let dst = self.pooled("raw-eval-dst", dst_bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(src_px));
        self.core.queue.write_buffer(params_buf, 0, bytemuck::bytes_of(params));
        let bound_extra = if gain.is_some() { &self.raw.gain } else { extra };
        let group = bind_n(&self.core.device, layout, &[&src, &dst, params_buf, bound_extra]);
        submit_xy(&self.core, pipeline, &group, grid.0, grid.1);
        let raw = read_bytes(&self.core, &dst, dst_bytes)?;
        self.pool.recycle(src, src_bytes, IMAGE);
        self.pool.recycle(dst, dst_bytes, IMAGE);
        Ok(f32_from_bytes(&raw).into_iter().take(out_n).collect())
    }

    fn highlights_scratch(
        &mut self,
        input: &[f32],
        out_n: usize,
        geom: &HlGeom,
        width: u32,
        height: u32,
    ) -> Result<(wgpu::Buffer, wgpu::Buffer, wgpu::Buffer), GpuError> {
        let src_bytes = align_up((input.len().max(1) * 4) as u64, 16);
        let dst_bytes = align_up((out_n.max(1) * 4) as u64, 16);
        let src = self.pooled("hl-src", src_bytes);
        let dst = self.pooled("hl-dst", dst_bytes);
        self.highlights_upload(&src, bytemuck::cast_slice(input));
        let mask = if geom.opposed {
            let bytes = self.hl_eval_mask_bytes(width, height, geom.linear);
            let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
            if bytes > limit {
                self.pool.recycle(src, src_bytes, IMAGE);
                self.pool.recycle(dst, dst_bytes, IMAGE);
                return Err(GpuError::Message(format!(
                    "highlights mask is {bytes} bytes, above the storage binding limit {limit}"
                )));
            }
            self.pooled("hl-mask", bytes)
        } else {
            self.raw.dummy.clone()
        };
        Ok((src, dst, mask))
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_highlights(
        &self,
        encoder: Option<&mut wgpu::CommandEncoder>,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        mask: &wgpu::Buffer,
        geom: &HlGeom,
        width: u32,
        height: u32,
        stride: u32,
        out_w: u32,
        out_h: u32,
        out_stride: u32,
        in_x: i32,
        in_y: i32,
        out_x: i32,
        out_y: i32,
        begin: Option<u32>,
        end: Option<u32>,
        queued: bool,
    ) {
        self.core.queue.write_buffer(&self.raw.xt, 0, bytemuck::cast_slice(&geom.xt));
        self.core.queue.write_buffer(&self.raw.chroma, 0, &[0u8; 16]);
        let base = HlBase {
            reference_order: geom.reference_order,
            linear: u32::from(geom.linear),
            width,
            height,
            stride,
            out_w,
            out_h,
            out_stride,
            filters: geom.filters,
            in_x,
            in_y,
            out_x,
            out_y,
            passthru: u32::from(geom.passthru),
            clips: geom.clips,
            corr: geom.corr,
            lo: geom.lo,
            gate: geom.gate,
        };
        let mut steps: Vec<(u32, u32, u32)> = Vec::new();
        if geom.rgba_clip || (!geom.opposed && !geom.linear) || geom.passthru {
            let op = if geom.linear || geom.rgba_clip { HL_CLIP_RGBA } else { HL_CLIP_MOSAIC };
            if geom.passthru {
                steps.push((HL_CLIP_MOSAIC, out_w, out_h));
            } else if op == HL_CLIP_RGBA {
                steps.push((HL_CLIP_RGBA, out_w, out_h));
            } else {
                steps.push((HL_CLIP_MOSAIC, out_w, out_h));
            }
        } else {
            let (mw, mh, msize) = mask_dims(width, height);
            let (bands, per) = if geom.linear || geom.reference_order {
                (1u32, height)
            } else if height == 0 {
                (0, 0)
            } else {
                let bands = 32.min(height);
                (bands, height.div_ceil(bands))
            };
            if geom.quality && mw > 0 && mh > 0 && msize > 0 {
                let clear_n = 6 * msize;
                steps.push((HL_CLEAR, clear_n, 0));
                if geom.linear {
                    steps.push((HL_MASK, width, height));
                } else {
                    steps.push((HL_MASK, mw, mh));
                }
                steps.push((HL_DILATE, mw, mh));
                if !geom.linear && width > 0 {
                    let tpb = (u64::from(per) * u64::from(width)).div_ceil(u64::from(HL_TILE));
                    let nx = u32::try_from(tpb.min(65535)).unwrap_or(65535).max(1);
                    steps.push((HL_GATHER, nx, bands.max(1)));
                    steps.push((HL_COMPACT, tpb.div_ceil(8).min(65535) as u32, bands.max(1) * 3));
                }
                let tiles_per_band = (u64::from(per) * u64::from(width)).div_ceil(u64::from(HL_TILE));
                let blocks_per_band = tiles_per_band.div_ceil(8);
                let blocks = u64::from(bands) * 3 * blocks_per_band;
                let partials = 256 + u64::from(bands) * tiles_per_band * 12 + blocks;
                let mask_words = u64::from(clear_n) + u64::from(width) * u64::from(height) + blocks / 3 * 1024;
                let reduce = if geom.reference_order && !geom.linear && blocks_per_band <= 65535
                    && partials <= PARTIALS_BYTES / 4 && mask_words <= mask.size() / 4
                {
                    HL_REDUCE_NATIVE_COMPACT
                } else {
                    HL_REDUCE
                };
                steps.push((reduce, bands, if geom.linear { 1 } else { 3 }));
                steps.push((HL_FOLD, 1, 1));
            }
            steps.push((HL_RECON, out_w, out_h));
            self.write_hl_steps(&steps, &base, mw, mh, msize, bands, per);
        }
        if !geom.opposed {
            let (mw, mh, msize) = mask_dims(width, height);
            self.write_hl_steps(&steps, &base, mw, mh, msize, 1, height);
        }
        if let Some(encoder) = encoder {
            self.record_highlight_steps(encoder, src, dst, mask, &steps, begin, end);
        } else {
            self.dispatch_highlights_eval(src, dst, mask, &steps, &base, queued);
        }
    }

    // Every tile is submitted and waited independently. Ordered scan state
    // carries over between 64-site chunks, preserving the CPU recurrence.
    fn dispatch_highlights_modes(
        &self, src: &wgpu::Buffer, dst: &wgpu::Buffer, geom: &HlGeom,
        width: u32, height: u32, out_w: u32, out_h: u32,
    ) {
        let core = &self.core;
        let state = core.device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some("highlights scan state"),
            size: u64::from(out_w.max(out_h)) * 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        core.queue.write_buffer(&self.raw.xt, 0, bytemuck::cast_slice(&geom.xt));
        let base = HlBase {
            reference_order: false,
            linear: 0, width, height, stride: width, out_w, out_h, out_stride: out_w,
            filters: geom.filters, in_x: 0, in_y: 0, out_x: 0, out_y: 0, passthru: 0,
            clips: geom.clips, corr: geom.corr, lo: geom.lo, gate: geom.gate,
        };
        let (slot, entry) = if geom.reconstruction == mode::LCH {
            (&self.raw.hl_lch, "lch")
        } else {
            (&self.raw.hl_inpaint, "inpaint")
        };
        let stage = slot.get_or_init(|| build_stage(
            &core.device, "highlights-modes", include_str!("../highlights_modes.wgsl"),
            entry, &[(0, true), (1, false), (2, true), (3, true), (4, false)],
        ));
        let submit = |op, x, y, reverse, nx, ny| {
            let mut params = base.to_params(op, 0, 0, 0, 0, 0, 0);
            params.clear_n = x;
            params.clear_span = y;
            params.pad_u = reverse;
            let buffer = &self.raw.hl_params[op as usize];
            core.queue.write_buffer(buffer, 0, bytemuck::bytes_of(&params));
            let group = bind_n(&core.device, &stage.layout, &[src, dst, buffer, &self.raw.xt, &state]);
            self.highlights_submit(|encoder, begin, end|
                self.record(encoder, &stage.pipeline, &group, nx, ny, begin, end));
        };
        if geom.reconstruction == mode::LCH {
            for y in (0..out_h).step_by(128) {
                for x in (0..out_w).step_by(4096) {
                    submit(9, x, y, 0, (out_w - x).min(4096).div_ceil(32), (out_h - y).min(128));
                }
            }
        } else {
            for (op, lines, length) in [(10, out_h, out_w), (11, out_w, out_h)] {
                for reverse in 0..2 {
                    for step in (0..length).step_by(64) {
                        for line in (0..lines).step_by(4096) {
                            submit(op, line, step, reverse, (lines - line).min(4096).div_ceil(32), 1);
                        }
                    }
                }
            }
        }
    }

    fn dispatch_highlights_eval(
        &self,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        mask: &wgpu::Buffer,
        steps: &[(u32, u32, u32)],
        base: &HlBase,
        queued: bool,
    ) {
        let submit = |step| {
            if queued {
                // Submit each parameter write with its bounded dispatch so
                // the next write cannot overtake a reader of the shared buffer.
                let mut encoder = self.core.device.create_command_encoder(&Default::default());
                self.record_highlight_steps(&mut encoder, src, dst, mask, std::slice::from_ref(&step), None, None);
                self.core.queue.submit([encoder.finish()]);
            } else {
                self.highlights_submit(|encoder, begin, end| {
                    self.record_highlight_steps(encoder, src, dst, mask, std::slice::from_ref(&step), begin, end);
                });
            }
        };
        for step in steps {
            let before = self.raw.hl_gpu_ns.load(std::sync::atomic::Ordering::Relaxed);
            // Carry each band's ordered floating-point sum between bounded
            // chunks; only the independent bands/colours run in parallel.
            if matches!(step.0, HL_REDUCE | HL_REDUCE_NATIVE_COMPACT | HL_GATHER) && base.linear == 0 {
                let (mw, mh, msize) = mask_dims(base.width, base.height);
                let bands = if base.reference_order { 1 } else { 32.min(base.height) };
                let per = base.height.div_ceil(bands);
                let tiles = (u64::from(per) * u64::from(base.width)).div_ceil(u64::from(HL_TILE));
                let fits = 256 + u64::from(bands) * tiles * 12 <= PARTIALS_BYTES / 4
                    && (u64::from(msize) * 6 + u64::from(base.width) * u64::from(base.height)) * 4 <= mask.size();
                if fits {
                    let chunk = if base.reference_order { 4096 } else { 512 };
                    for offset in (0..tiles as u32).step_by(chunk as usize) {
                        let mut params = base.to_params(step.0, mw, mh, msize, bands, per, bands);
                        params.pad_u = offset;
                        params.clear_span = chunk;
                        self.core.queue.write_buffer(&self.raw.hl_params[step.0 as usize], 0, bytemuck::bytes_of(&params));
                        let bounded = if step.0 == HL_GATHER {
                            (step.0, (tiles as u32 - offset).min(chunk), bands)
                        } else { *step };
                        submit(bounded);
                    }
                    self.highlights_profile_op(step.0, before);
                    continue;
                }
            }
            submit(*step);
            self.highlights_profile_op(step.0, before);
        }
    }

    fn highlights_profile_op(&self, op: u32, before: u64) {
        if self.raw.hl_profile.load(std::sync::atomic::Ordering::Relaxed) {
            let elapsed = self.raw.hl_gpu_ns.load(std::sync::atomic::Ordering::Relaxed) - before;
            let name = ["clip rgba", "clip mosaic", "mask", "dilate", "reduce", "fold", "reconstruct", "clear", "gather", "compact", "native compact reduce"][op as usize];
            eprintln!("  highlights {name}: {:.3} ms GPU", elapsed as f64 / 1e6);
        }
    }

    fn eval_highlights_hybrid(
        &mut self, input: &[f32], data: &HlData, ctx: &HlCtx, rin: &Roi, rout: &Roi,
    ) -> Result<Vec<f32>, GpuError> {
        let count = |r: &Roi| {
            let w = usize::try_from(r.width).ok()?;
            let h = usize::try_from(r.height).ok()?;
            w.checked_mul(h)
        };
        let in_n = count(rin).ok_or_else(|| GpuError::Message("invalid highlights input ROI".into()))?;
        let out_n = count(rout).ok_or_else(|| GpuError::Message("invalid highlights output ROI".into()))?;
        if input.len() < in_n { return Err(HlError::BufferTooSmall.into()); }
        if out_n == 0 { return Ok(Vec::new()); }
        if in_n == 0 || in_n > i32::MAX as usize || out_n > i32::MAX as usize {
            return Err(GpuError::Message("invalid highlights mosaic geometry".into()));
        }
        if data.mode() == mode::LAPLACIAN {
            self.require_f64("highlights Laplacian")?;
            return self.highlights_laplacian(input, data, ctx, rin, rout);
        }
        let mut output = vec![0.0; out_n];
        {
            self.require_f64("highlights segmentation")?;
            let mut opposed = *data;
            opposed.params.mode = mode::OPPOSED;
            let mut quality = *ctx;
            quality.high_quality = true;
            let keep = self.eval_highlights(input, &opposed, &quality, rin, rin)?;
            lx_op_highlights::segmentation_with_keep(data, ctx,
                &mut lx_op_highlights::opposed::OpposedCache::cold(), rin, input, rout, &mut output, Some(keep),
                |mask, w, h, offsets, erode| self.highlights_morphology(mask, w, h, offsets, erode),
                |plane, labels, w, h, clip| {
                    let stage = self.raw.hl_weights.get_or_init(|| build_stage(&self.core.device,
                        "highlights candidate", include_str!("../highlights_candidate.wgsl"), "cs",
                        &[(0,true),(1,false),(2,true),(3,true)]));
                    self.highlights_scalar_pass(stage, plane, w, h, clip.to_bits(), bytemuck::cast_slice(labels)).map(Some)
                },
                |plane,w,h,weights| {
                    let stage = self.raw.hl_recovery_gauss.get_or_init(|| build_stage(&self.core.device,
                        "highlights recovery Gaussian", include_str!("../highlights_recovery_gauss.wgsl"), "cs",
                        &[(0,true),(1,false),(2,true),(3,true)]));
                    self.highlights_scalar_pass(stage, plane, w, h, 0, bytemuck::cast_slice(weights))
                })?;
        }
        Ok(output)
    }

    fn highlights_tile_buffer(&self, label: &str, bytes: u64) -> Result<wgpu::Buffer, GpuError> {
        if bytes == 0 || bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message(format!("{label} exceeds storage binding limit: {bytes}")));
        }
        Ok(self.core.device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some(label), size: bytes, usage: IMAGE, mapped_at_creation: false,
        }))
    }

    fn highlights_tiles(&self, stage: &StagePipe, group: &wgpu::BindGroup,
        params: &wgpu::Buffer, mut tile: HlTile, tile_w: u32, tile_h: u32,
    ) {
        for y in (0..tile.height).step_by(tile_h as usize) {
            for x in (0..tile.width).step_by(tile_w as usize) {
                tile.x = x;
                tile.y = y;
                self.core.queue.write_buffer(params, 0, bytemuck::bytes_of(&tile));
                self.highlights_submit(|encoder, begin, end| self.record(encoder, &stage.pipeline, group,
                    (tile.width-x).min(tile_w).div_ceil(32), (tile.height-y).min(tile_h), begin, end));
            }
        }
    }

    fn highlights_laplacian(&self, input: &[f32], data: &HlData, ctx: &HlCtx,
        rin: &Roi, rout: &Roi) -> Result<Vec<f32>, GpuError> {
        if rin.scale != rout.scale {
            return Err(HlError::NotPorted("distort_mask resample").into());
        }
        let (w,h) = (rin.width as u32, rin.height as u32);
        let (dw,dh) = (w/4,h/4);
        if dw == 0 || dh == 0 {
            let mut out = vec![0.0; rout.samples()];
            lx_op_highlights::copy_image_roi(input, rin, &mut out, rout)?;
            return Ok(out);
        }
        let bytes = u64::from(w)*u64::from(h)*16;
        let limits = self.core.device.limits();
        if bytes + u64::from(w)*16 > u64::from(limits.max_storage_buffer_binding_size)
            || rout.samples() as u64*4 > u64::from(limits.max_storage_buffer_binding_size)
            || limits.max_storage_buffers_per_shader_stage < 7
            || w.div_ceil(32) > limits.max_compute_workgroups_per_dimension {
            // The earlier hybrid path only needs quarter-resolution RGBA
            // bindings. Keep that supported geometry on smaller adapters.
            let mut out = vec![0.0; rout.samples()];
            lx_op_highlights::laplacian_with_iterations(data,ctx,rin,input,rout,&mut out,
                |pixels,mask,w,h,radii,iterations,noise,solid| {
                    let bytes = pixels.len() as u64*16;
                    let src = self.highlights_tile_buffer("Laplacian downsample RGB",bytes)?;
                    let opacity = self.highlights_tile_buffer("Laplacian downsample opacity",bytes)?;
                    self.highlights_upload(&src,bytemuck::cast_slice(pixels));
                    self.highlights_upload(&opacity,bytemuck::cast_slice(mask));
                    let result = self.highlights_wavelets(src,&opacity,w,h,radii,iterations,noise,solid)?;
                    let raw = self.highlights_download(&result,bytes)?;
                    Ok::<_,GpuError>(Some(raw.chunks_exact(16).map(|p| std::array::from_fn(|i|
                        f32::from_le_bytes(p[i*4..i*4+4].try_into().unwrap()))).collect()))
                })?;
            return Ok(out);
        }
        let small_bytes = u64::from(dw)*u64::from(dh)*16;
        let src = self.highlights_tile_buffer("Laplacian raw", bytes/4)?;
        let rgb = self.highlights_tile_buffer("Laplacian RGB and column state", bytes+u64::from(w)*16)?;
        let mask = self.highlights_tile_buffer("Laplacian opacity", bytes)?;
        let aux = self.highlights_tile_buffer("Laplacian horizontal opacity", bytes)?;
        let ds = self.highlights_tile_buffer("Laplacian downsample RGB", small_bytes)?;
        let dm = self.highlights_tile_buffer("Laplacian downsample opacity", small_bytes)?;
        let dst = self.highlights_tile_buffer("Laplacian remosaic", rout.samples() as u64*4)?;
        let params = param_buffer(&self.core.device, "Laplacian tile", 24);
        let geometry = param_buffer(&self.core.device, "Laplacian geometry", 80);
        let mut words = vec![w,h,dw,dh,ctx.filters,rout.x as u32,rout.y as u32,0];
        words.extend(ctx.processed_maximum.map(|v| (v*data.clipper()).to_bits()));
        let wb = if ctx.temperature_coeffs[0] != 0.0 {
            [ctx.temperature_coeffs[0],ctx.temperature_coeffs[1],ctx.temperature_coeffs[2],1.0]
        } else { [1.0;4] };
        words.extend(wb.map(f32::to_bits));
        words.extend([(w as f32*(1.0/dw as f32)).to_bits(),(h as f32*(1.0/dh as f32)).to_bits(),
            (dw as f32*(1.0/w as f32)).to_bits(),(dh as f32*(1.0/h as f32)).to_bits()]);
        self.core.queue.write_buffer(&geometry,0,bytemuck::cast_slice(&words));
        self.highlights_upload(&src,bytemuck::cast_slice(&input[..rin.samples()]));
        let stages = self.raw.hl_io.get_or_init(|| ["interpolate","horizontal","vertical","downsample","remosaic"].map(|entry|
            build_stage(&self.core.device, entry, include_str!("../highlights_laplacian_io.wgsl"), entry,
                &[(0,true),(1,false),(2,true),(3,true),(4,false),(5,false),(6,false)])));
        let tile = HlTile {width:w,height:h,x:0,y:0,amount:0,flag:0};
        for stage in &stages[..2] {
            let group = bind_n(&self.core.device,&stage.layout,&[&src,&rgb,&params,&geometry,&mask,&aux,&dst]);
            self.highlights_tiles(stage,&group,&params,tile,2048,256);
        }
        let group = bind_n(&self.core.device,&stages[2].layout,&[&src,&rgb,&params,&geometry,&mask,&aux,&dst]);
        for y in (0..h).step_by(64) {
            let tile = HlTile {y,..tile};
            self.core.queue.write_buffer(&params,0,bytemuck::bytes_of(&tile));
            self.highlights_submit(|encoder,begin,end| self.record(encoder,&stages[2].pipeline,&group,w.div_ceil(32),1,begin,end));
        }
        for (flag,buffer) in [(0,&ds),(1,&dm)] {
            let group = bind_n(&self.core.device,&stages[3].layout,&[&src,&rgb,&params,&geometry,&mask,buffer,&dst]);
            self.highlights_tiles(&stages[3],&group,&params,HlTile {width:dw,height:dh,flag,..tile},2048,512);
        }
        drop(group);
        drop(rgb);
        drop(aux);
        let radii = lx_op_highlights::laplacian_radii(data,rin);
        let noise = data.params.noise_level/(4.0/rin.scale).max(1.0);
        let result = self.highlights_wavelets(ds,&dm,dw as usize,dh as usize,&radii,data.params.iterations,noise,data.params.solid_color)?;
        let group = bind_n(&self.core.device,&stages[4].layout,&[&src,&result,&params,&geometry,&mask,&dm,&dst]);
        self.highlights_tiles(&stages[4],&group,&params,HlTile {width:rout.width as u32,height:rout.height as u32,..tile},2048,256);
        Ok(f32_from_bytes(&self.highlights_download(&dst,rout.samples() as u64*4)?))
    }

    fn highlights_wavelets(&self, pixels: wgpu::Buffer, mask_buf: &wgpu::Buffer, w: usize, h: usize,
        radii: &[f32], iterations: i32, noise: f32, solid: f32)
        -> Result<wgpu::Buffer, GpuError> {
        if iterations <= 0 { return Ok(pixels); }
        let bytes = pixels.size();
        let mut lf = [pixels,self.highlights_tile_buffer("wavelet low frequency", bytes)?];
        let temp = self.highlights_tile_buffer("wavelet vertical", bytes)?;
        let mut accum = self.highlights_tile_buffer("wavelet accumulated", bytes)?;
        let params = param_buffer(&self.core.device, "wavelet tile", std::mem::size_of::<HlTile>() as u64);
        let factors = param_buffer(&self.core.device, "wavelet guide factors", 16);
        let blur = self.raw.hl_blur.get_or_init(|| build_stage(&self.core.device,
            "highlights wavelet", include_str!("../highlights_laplacian_blur.wgsl"), "cs",
            &[(0,true),(1,false),(2,true)]));
        let guide = self.raw.hl_guide.get_or_init(|| build_stage(&self.core.device,
            "highlights guide", include_str!("../highlights_laplacian_guide.wgsl"), "cs",
            &[(0,true),(1,false),(2,true),(3,true),(4,true),(5,true)]));
        // Preserve the resident planes across scales and both wavelets of each
        // iteration, including final-iteration RGB noise.
        for iteration in 0..iterations {
          for chroma in [false, true] {
            let salt = !chroma && iteration+1 == iterations;
        for (scale, &radius) in radii.iter().enumerate() {
            let source = &lf[scale%2];
            let low = &lf[(scale+1)%2];
            let step = 1u32 << scale;
            for (horizontal, from, to) in [(0,source,&temp),(1,&temp,low)] {
                let group = bind_n(&self.core.device, &blur.layout, &[from,to,&params]);
                let tile = HlTile { width:w as u32, height:h as u32, x:0,y:0,amount:step,flag:horizontal };
                self.highlights_tiles(blur, &group, &params, tile, 2048, 1024);
            }
            self.core.queue.write_buffer(&factors, 0, bytemuck::cast_slice(&[radius,solid,1.0/3.182727439285017f32,noise]));
            let group = bind_n(&self.core.device, &guide.layout, &[source,&accum,&params,mask_buf,&factors,low]);
            let flag = u32::from(chroma) | (u32::from(scale+1==radii.len())<<1)
                | (u32::from(scale==0)<<2) | 8 | (u32::from(salt)<<4);
            let tile = HlTile { width:w as u32,height:h as u32,x:0,y:0,amount:step,flag };
            let (tile_w, tile_h) = if salt && noise != 0.0 && scale+1==radii.len() { (512,128) } else { (2048,1024) };
            self.highlights_tiles(guide, &group, &params, tile, tile_w, tile_h);
        }
            std::mem::swap(&mut lf[0], &mut accum);
          }
        }
        Ok(lf[0].clone())
    }

    fn highlights_morphology(&self, mask: &[u32], w: usize, h: usize,
        offsets: &[(isize,isize)], erode: bool) -> Result<Vec<u32>, GpuError> {
        if offsets.len() > 257 || offsets.iter().any(|&(y,x)| y.abs()>8 || x.abs()>8) {
            return Err(GpuError::Message("invalid segmentation offsets".into()));
        }
        let bytes = mask.len() as u64 * 4;
        let src = self.highlights_tile_buffer("morphology source", bytes)?;
        let dst = self.highlights_tile_buffer("morphology output", bytes)?;
        let params = param_buffer(&self.core.device, "morphology tile", std::mem::size_of::<HlTile>() as u64);
        let offset_data: Vec<[i32;2]> = offsets.iter().map(|&(y,x)| [y as i32,x as i32]).collect();
        let offset_buffer = param_buffer(&self.core.device, "morphology offsets", offset_data.len() as u64*8);
        self.highlights_upload(&src, bytemuck::cast_slice(mask));
        self.core.queue.write_buffer(&offset_buffer, 0, bytemuck::cast_slice(&offset_data));
        let stage = self.raw.hl_morph.get_or_init(|| build_stage(&self.core.device,
            "highlights morphology", include_str!("../highlights_morphology.wgsl"), "cs",
            &[(0,true),(1,false),(2,true),(3,true)]));
        let group = bind_n(&self.core.device, &stage.layout, &[&src,&dst,&params,&offset_buffer]);
        let tile = HlTile { width:w as u32,height:h as u32,x:0,y:0,amount:offsets.len() as u32,flag:u32::from(erode) };
        self.highlights_tiles(stage, &group, &params, tile, 256, 64);
        let raw = self.highlights_download(&dst, bytes)?;
        Ok(raw.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect())
    }

    fn highlights_scalar_pass(&self, stage: &StagePipe, plane: &[f32], w: usize, h: usize,
        amount: u32, extra: &[u8]) -> Result<Vec<f32>, GpuError> {
        let bytes = plane.len() as u64 * 4;
        let src = self.highlights_tile_buffer("highlights scalar source", bytes)?;
        let dst = self.highlights_tile_buffer("highlights scalar output", bytes)?;
        let params = param_buffer(&self.core.device, "highlights scalar tile", std::mem::size_of::<HlTile>() as u64);
        let extra_buf = self.highlights_tile_buffer("highlights scalar extra", extra.len() as u64)?;
        self.highlights_upload(&src, bytemuck::cast_slice(plane));
        self.highlights_upload(&extra_buf, extra);
        let group = bind_n(&self.core.device, &stage.layout, &[&src,&dst,&params,&extra_buf]);
        let tile = HlTile { width:w as u32,height:h as u32,x:0,y:0,amount,flag:0 };
        self.highlights_tiles(stage, &group, &params, tile, 512, 64);
        let raw = self.highlights_download(&dst, bytes)?;
        Ok(f32_from_bytes(&raw))
    }

    fn write_hl_steps(&self, steps: &[(u32, u32, u32)], base: &HlBase, mw: u32, mh: u32, msize: u32, bands: u32, per: u32) {
        for &(op, dim_x, dim_y) in steps {
            let params = base.to_params(op, mw, mh, msize, bands, per, dim_x);
            self.core.queue.write_buffer(&self.raw.hl_params[op as usize], 0, bytemuck::bytes_of(&params));
            let _ = dim_y;
        }
    }

    fn record_highlight_steps(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        mask: &wgpu::Buffer,
        steps: &[(u32, u32, u32)],
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let n = steps.len();
        for (i, &(op, dim_x, dim_y)) in steps.iter().enumerate() {
            let params = &self.raw.hl_params[op as usize];
            let stage = &self.raw.hl[op as usize];
            let group = bind_n(&self.core.device, &stage.layout, &[src, dst, mask, &self.raw.partials, &self.raw.chroma, params, &self.raw.xt]);
            let (nx, ny) = if op == HL_CLEAR {
                let span = 8192u32;
                (span.div_ceil(32), dim_x.div_ceil(span).max(1))
            } else if matches!(op, HL_REDUCE | HL_REDUCE_NATIVE_COMPACT | HL_GATHER | HL_COMPACT) {
                (dim_x.max(1), dim_y.max(1))
            } else if op == HL_FOLD {
                (1, 1)
            } else {
                grid32(dim_x, dim_y)
            };
            let b = if i == 0 { begin } else { None };
            let e = if i + 1 == n { end } else { None };
            self.record(encoder, &stage.pipeline, &group, nx, ny, b, e);
        }
    }

    /// Device time for one raw-side kernel at `width`×`height`, repeated.
    /// Mosaic kernels (rawprepare, temperature, highlights) run on a one-float
    /// buffer of that size. Colorin runs on RGBA. Nothing is read back.
    pub fn bench_raw(
        &mut self,
        which: RawBench,
        width: u32,
        height: u32,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        if width == 0 || height == 0 || repeats == 0 {
            return Ok(Vec::new());
        }
        match which {
            RawBench::RawPrepare => self.bench_rawprepare(width, height, repeats),
            RawBench::Temperature => self.bench_temperature(width, height, repeats),
            RawBench::HighlightsClip => self.bench_highlights(false, width, height, repeats),
            RawBench::HighlightsOpposed => self.bench_highlights(true, width, height, repeats),
            RawBench::ColorIn => self.bench_colorin(width, height, repeats),
        }
    }

    fn bench_rawprepare(&mut self, width: u32, height: u32, repeats: usize) -> Result<Vec<Duration>, GpuError> {
        self.require_f64("rawprepare")?;
        let n = (width as usize) * (height as usize);
        let bytes = align_up((n as u64) * 4, 16);
        let src = self.pooled("bench-rp-src", bytes);
        let dst = self.pooled("bench-rp-dst", bytes);
        write_const(&self.core.queue, &src, n, 0.25);
        let data = RpData {
            crop: [0, 0, width, height],
            sub: [1024.0; 4],
            div: [30.0; 4],
            black: 0,
            white: 16383,
            apply_gainmaps: false,
        };
        let call = Call::new(width as usize, height as usize, width as usize, [0, 0]);
        let (params, gain) = pack_rawprepare(&data, &call, 1, height as usize, &RpCtx::plain(), n);
        self.ensure_gain(&gain);
        self.core.queue.write_buffer(&self.raw.rp_params, 0, bytemuck::bytes_of(&params));
        let pipeline = self.raw.rp.pipeline.clone();
        let group = bind_n(&self.core.device, &self.raw.rp.layout, &[
            &src, &dst, &self.raw.rp_params, &self.raw.gain,
        ]);
        let (nx, ny) = grid32(width, height);
        let times = self.repeat(repeats, |this, encoder| {
            this.record(encoder, &pipeline, &group, nx, ny, Some(0), Some(1));
        });
        self.release_pair(src, dst, bytes);
        Ok(times)
    }

    fn bench_temperature(&mut self, width: u32, height: u32, repeats: usize) -> Result<Vec<Duration>, GpuError> {
        let n = (width as usize) * (height as usize);
        let bytes = align_up((n as u64) * 4, 16);
        let src = self.pooled("bench-tp-src", bytes);
        let dst = self.pooled("bench-tp-dst", bytes);
        write_const(&self.core.queue, &src, n, 0.25);
        let params = tp_params(width, height, width, 0, [0, 0], 0x0000_00b4, [1.25, 0.5, 2.0, 4.0]);
        self.core.queue.write_buffer(&self.raw.tp_params, 0, bytemuck::bytes_of(&params));
        let pipeline = self.raw.tp.pipeline.clone();
        let group = bind_n(&self.core.device, &self.raw.tp.layout, &[
            &src, &dst, &self.raw.tp_params, &self.raw.xt,
        ]);
        let (nx, ny) = grid32(width, height);
        let times = self.repeat(repeats, |this, encoder| {
            this.record(encoder, &pipeline, &group, nx, ny, Some(0), Some(1));
        });
        self.release_pair(src, dst, bytes);
        Ok(times)
    }

    fn bench_highlights(
        &mut self,
        opposed: bool,
        width: u32,
        height: u32,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        if opposed { self.require_f64("highlights")?; }
        let n = (width as usize) * (height as usize);
        let bytes = align_up((n as u64) * 4, 16);
        let mode_id = if opposed { mode::OPPOSED } else { mode::CLIP };
        let data = HlData {
            params: lx_op_highlights::Params { mode: mode_id, clip: 1.0, ..lx_op_highlights::Params::default() },
        };
        let ctx = HlCtx::mosaic(0x0000_00b4);
        let geom = classify_highlights(&data, &ctx)?;
        let src = self.pooled("bench-hl-src", bytes);
        let dst = self.pooled("bench-hl-dst", bytes);
        write_const(&self.core.queue, &src, n, 0.4);
        let mask_bytes = self.hl_eval_mask_bytes(width, height, geom.linear);
        let mask = if geom.opposed {
            let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
            if mask_bytes > limit {
                self.release_pair(src, dst, bytes);
                return Err(GpuError::Message(format!(
                    "highlights mask is {mask_bytes} bytes, above the storage binding limit {limit}"
                )));
            }
            self.pooled("bench-hl-mask", mask_bytes)
        } else {
            self.raw.dummy.clone()
        };
        let times = self.repeat(repeats, |this, encoder| {
            this.dispatch_highlights(
                Some(encoder),
                &src,
                &dst,
                &mask,
                &geom,
                width,
                height,
                width,
                width,
                height,
                width,
                0,
                0,
                0,
                0,
                Some(0),
                Some(1),
                false,
            );
        });
        self.release_pair(src, dst, bytes);
        if geom.opposed {
            self.pool.recycle(mask, mask_bytes, IMAGE);
            self.pool.drop_idle();
        }
        Ok(times)
    }

    /// Opposed highlights on a caller mosaic. `samples` is one float per CFA site,
    /// row-major RGGB, length `width * height`, with unit temperature gains.
    /// Values at or above the effective opposed threshold (0.987) are
    /// the hot sites. Returns the whole-pipeline device times and the reduce-step
    /// times. The complete reduce step is re-timed after candidate deltas exist.
    pub fn bench_opposed_mosaic(
        &mut self,
        samples: &[f32],
        width: u32,
        height: u32,
        repeats: usize,
    ) -> Result<(Vec<Duration>, Vec<Duration>), GpuError> {
        self.require_f64("highlights")?;
        let n = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| GpuError::Message("highlights mosaic size overflow".into()))?;
        if samples.len() != n || repeats == 0 {
            return Err(GpuError::Message(format!(
                "highlights mosaic len {} != {width}*{height}",
                samples.len()
            )));
        }
        let bytes = align_up((n as u64) * 4, 16);
        let data = HlData {
            params: lx_op_highlights::Params { mode: mode::OPPOSED, clip: 1.0, ..lx_op_highlights::Params::default() },
        };
        let ctx = HlCtx::mosaic(0x9494_9494);
        let geom = classify_highlights(&data, &ctx)?;
        let src = self.pooled("bench-hl-src", bytes);
        let dst = self.pooled("bench-hl-dst", bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(samples));
        let mask_bytes = self.hl_eval_mask_bytes(width, height, geom.linear);
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if mask_bytes > limit {
            self.release_pair(src, dst, bytes);
            return Err(GpuError::Message(format!(
                "highlights mask is {mask_bytes} bytes, above the storage binding limit {limit}"
            )));
        }
        let mask = self.pooled("bench-hl-mask", mask_bytes);
        let total = self.repeat(repeats, |this, encoder| {
            this.dispatch_highlights(
                Some(encoder),
                &src,
                &dst,
                &mask,
                &geom,
                width,
                height,
                width,
                width,
                height,
                width,
                0,
                0,
                0,
                0,
                Some(0),
                Some(1),
                false,
            );
        });
        let reduce = self.repeat(repeats, |this, encoder| {
            let params = &this.raw.hl_params[HL_REDUCE as usize];
            let group = bind_n(&this.core.device, &this.raw.hl[HL_REDUCE as usize].layout, &[
                &src, &dst, &mask, &this.raw.partials, &this.raw.chroma, params, &this.raw.xt,
            ]);
            let bands = if height == 0 { 1 } else { 32.min(height).max(1) };
            this.record(encoder, &this.raw.hl[HL_REDUCE as usize].pipeline, &group, bands, 3, Some(0), Some(1));
        });
        // Profile individual passes after retiming the complete ordered reduction.
        if self.raw.hl_profile.load(std::sync::atomic::Ordering::Relaxed) {
            self.dispatch_highlights(
                None,
                &src,
                &dst,
                &mask,
                &geom,
                width,
                height,
                width,
                width,
                height,
                width,
                0,
                0,
                0,
                0,
                None,
                None,
                false,
            );
        }
        self.release_pair(src, dst, bytes);
        self.pool.recycle(mask, mask_bytes, IMAGE);
        self.pool.drop_idle();
        Ok((total, reduce))
    }

    fn hl_eval_mask_bytes(&self, width: u32, height: u32, linear: bool) -> u64 {
        let base = align_up(6 * mask_size(width, height).max(1) * 4, 16);
        let gathered = align_up(base + u64::from(width) * u64::from(height) * 4, 16);
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if !linear && gathered <= limit {
            let bands = 32.min(height).max(1);
            let tiles = (u64::from(height.div_ceil(bands)) * u64::from(width)).div_ceil(128);
            let blocks = tiles.div_ceil(8) * u64::from(bands) * 3;
            // The three colour lists of a block share its 1024 slots.
            let compact = gathered + blocks / 3 * 1024 * 4;
            if tiles.div_ceil(8) <= 65535 && compact <= limit && 256 + u64::from(bands) * tiles * 12 + blocks <= PARTIALS_BYTES / 4 {
                compact
            } else { gathered }
        } else { base }
    }

    fn bench_colorin(&mut self, width: u32, height: u32, repeats: usize) -> Result<Vec<Duration>, GpuError> {
        self.require_f64("colorin")?;
        let n = (width as usize) * (height as usize) * 4;
        let bytes = align_up((n as u64) * 4, 16);
        let src = self.pooled("bench-cin-src", bytes);
        let dst = self.pooled("bench-cin-dst", bytes);
        write_const(&self.core.queue, &src, n, 0.25);
        // Identity matrix, Lab output. `commit` reserves a 768 KiB LUT temporary
        // on the stack even for a linear profile, which overflows this thread
        // once the pipe and the bridge are already on it. The arithmetic is the
        // same matrix-then-Lab path the corpus cameras take.
        let mut params = colorin_zeros();
        params.width = width;
        params.height = height;
        params.stride = width;
        params.mode = 1;
        params.corr0 = 1.0;
        params.corr1 = 1.0;
        params.corr2 = 1.0;
        params.corr3 = 1.0;
        params.d50_0 = f32::from_bits(0x3f84_c0a6);
        params.d50_1 = 1.0;
        params.d50_2 = f32::from_bits(0x3f9b_2b9b);
        params.epsilon = f32::from_bits(0x3c11_1aa7);
        params.kappa = f32::from_bits(0x4461_d2f7);
        params.inv_116 = 1.0 / 116.0;
        params.cm[0] = 1.0;
        params.cm[5] = 1.0;
        params.cm[10] = 1.0;
        self.core.queue.write_buffer(&self.raw.cin_params, 0, bytemuck::bytes_of(&params));
        let pipeline = self.raw.cin.pipeline.clone();
        let group = bind_n(&self.core.device, &self.raw.cin.layout, &[
            &src, &dst, &self.raw.cin_params, &self.raw.lut,
        ]);
        let nx = width.div_ceil(16);
        let ny = height.div_ceil(16);
        let times = self.repeat(repeats, |this, encoder| {
            this.record(encoder, &pipeline, &group, nx, ny, Some(0), Some(1));
        });
        self.release_pair(src, dst, bytes);
        Ok(times)
    }

    pub(in crate::gpu::pipe) fn repeat(&mut self, n: usize, mut f: impl FnMut(&Self, &mut wgpu::CommandEncoder)) -> Vec<Duration> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.time_encoder(&mut f));
        }
        out
    }

    // RAW preparation, WB and RCD borders feed the next dispatch directly.
    // Queue order protects their results. Retain explicit waits for probes,
    // readbacks and the independently timed RCD batch watchdog.
    pub(super) fn profile_native_submission(&self) -> bool {
        !self.native_running || self.native_trace.is_some()
            || std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some()
            || std::env::var_os("LX_PIPELINE_PROBE_STAGE_TIMINGS").is_some()
    }

    pub(super) fn submit_prefix(&mut self, f: impl FnOnce(&Self, &mut wgpu::CommandEncoder)) -> Duration {
        if self.profile_native_submission() {
            return self.time_encoder(f);
        }
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        f(self, &mut encoder);
        self.core.queue.submit([encoder.finish()]);
        Duration::ZERO
    }

    pub(in crate::gpu::pipe) fn time_encoder(&mut self, f: impl FnOnce(&Self, &mut wgpu::CommandEncoder)) -> Duration {
        let wall = std::time::Instant::now();
        let mut encoder = self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rawside bench"),
        });
        let timed = self.timestamps.is_some();
        f(self, &mut encoder);
        if let Some(ts) = self.timestamps.as_ref() {
            encoder.resolve_query_set(&ts.set, 0..2, &ts.resolve, 0);
            encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, 16);
        }
        self.core.queue.submit(Some(encoder.finish()));
        if timed {
            if let Some(span) = self.read_span() {
                return span;
            }
        }
        self.core.wait();
        wall.elapsed()
    }

    pub(super) fn read_span(&self) -> Option<Duration> {
        if self.core.timestamp_period <= 0.0 {
            return None;
        }
        let ts = self.timestamps.as_ref()?;
        let slice = ts.staging.slice(..16);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.core.try_wait(None).ok()?;
        rx.recv_timeout(Duration::from_secs(5)).ok()?.ok()?;
        let view = slice.get_mapped_range().ok()?;
        let begin = u64::from_le_bytes(view[0..8].try_into().ok()?);
        let end = u64::from_le_bytes(view[8..16].try_into().ok()?);
        drop(view);
        ts.staging.unmap();
        let ns = (end.saturating_sub(begin) as f64) * f64::from(self.core.timestamp_period);
        if ns <= 0.0 {
            return None;
        }
        Some(Duration::from_nanos(ns.round() as u64))
    }

    fn release_pair(&mut self, src: wgpu::Buffer, dst: wgpu::Buffer, bytes: u64) {
        self.pool.recycle(src, bytes, IMAGE);
        self.pool.recycle(dst, bytes, IMAGE);
        self.pool.drop_idle();
    }
}

fn write_const(queue: &wgpu::Queue, buf: &wgpu::Buffer, n_floats: usize, value: f32) {
    if n_floats == 0 {
        return;
    }
    let chunk = 1usize << 20;
    let pattern = value.to_le_bytes().repeat(chunk.min(n_floats));
    let mut done = 0usize;
    while done < n_floats {
        let n = (n_floats - done).min(pattern.len() / 4);
        queue.write_buffer(buf, (done * 4) as u64, &pattern[..n * 4]);
        done += n;
    }
}

struct HlBase {
    reference_order: bool,
    linear: u32,
    width: u32,
    height: u32,
    stride: u32,
    out_w: u32,
    out_h: u32,
    out_stride: u32,
    filters: u32,
    in_x: i32,
    in_y: i32,
    out_x: i32,
    out_y: i32,
    passthru: u32,
    clips: [f32; 4],
    corr: [f32; 4],
    lo: [f32; 4],
    gate: f32,
}

impl HlBase {
    fn to_params(&self, op: u32, mw: u32, mh: u32, msize: u32, bands: u32, per: u32, clear_hint: u32) -> HlParams {
        let clear_n = if op == HL_CLEAR { clear_hint } else { 6 * msize };
        HlParams {
            op,
            linear: self.linear,
            width: self.width,
            height: self.height,
            stride: self.stride,
            out_w: self.out_w,
            out_h: self.out_h,
            out_stride: self.out_stride,
            filters: self.filters,
            mwidth: mw,
            mheight: mh,
            msize,
            bands,
            per,
            in_x: self.in_x,
            in_y: self.in_y,
            out_x: self.out_x,
            out_y: self.out_y,
            clear_n,
            clear_span: 8192,
            passthru: self.passthru,
            pad_u: 0,
            clip0: self.clips[0],
            clip1: self.clips[1],
            clip2: self.clips[2],
            clip3: self.clips[3],
            corr0: self.corr[0],
            corr1: self.corr[1],
            corr2: self.corr[2],
            corr3: self.corr[3],
            lo0: self.lo[0],
            lo1: self.lo[1],
            lo2: self.lo[2],
            lo3: self.lo[3],
            gate: self.gate,
            pad0: if self.reference_order { 1.0 } else { 0.0 },
            pad1: 0.0,
            pad2: 0.0,
            pad3: 0.0,
            pad4: 0.0,
        }
    }
}

fn grid32(w: u32, h: u32) -> (u32, u32) {
    (w.div_ceil(32).max(1), h.max(1))
}

fn align_up(n: u64, align: u64) -> u64 {
    n.div_ceil(align) * align
}

fn mask_size(width: u32, height: u32) -> u64 {
    let (_, _, msize) = mask_dims(width, height);
    u64::from(msize)
}

fn mask_dims(width: u32, height: u32) -> (u32, u32, u32) {
    let mw = width / 3;
    let mh = height / 3;
    let msize = (round_size(mw as usize, 8) * round_size(mh as usize, 8)) as u32;
    (mw, mh, msize)
}

fn submit_xy(core: &super::Core, pipeline: &wgpu::ComputePipeline, group: &wgpu::BindGroup, nx: u32, ny: u32) -> Duration {
    let mut encoder = core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("raw eval") });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("raw eval"),
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(nx.max(1), ny.max(1), 1);
    }
    let command = encoder.finish();
    let start = std::time::Instant::now();
    core.queue.submit([command]);
    core.wait();
    start.elapsed()
}

fn tp_params(width: u32, height: u32, stride: u32, kind: u32, origin: [u32; 2], filters: u32, c: [f32; 4]) -> TpParams {
    TpParams {
        width,
        height,
        stride,
        kind,
        origin_x: origin[0],
        origin_y: origin[1],
        filters,
        pad0: 0,
        c0: c[0],
        c1: c[1],
        c2: c[2],
        c3: c[3],
    }
}

fn xt_u32(xtrans: &[u8; 36]) -> [u32; 36] {
    let mut o = [0u32; 36];
    for (i, v) in xtrans.iter().enumerate() {
        o[i] = u32::from(*v);
    }
    o
}

fn pack_rawprepare(
    data: &RpData,
    call: &Call,
    channels: usize,
    rows: usize,
    ctx: &RpCtx<'_>,
    _src_len: usize,
) -> (RpParams, Vec<f32>) {
    let mosaic = channels == 1;
    let (gain, map_w, map_h, offs, mws, rel_x, rel_y, origin_h, origin_v, im_x, im_y, apply) =
        pack_gain(data, ctx, mosaic);
    let params = RpParams {
        width: call.width as u32,
        height: rows as u32,
        in_stride: call.in_stride as u32,
        out_stride: call.width as u32,
        read_x: call.read_origin[0] as u32,
        read_y: call.read_origin[1] as u32,
        crop_x: call.crop_origin[0] as u32,
        crop_y: call.crop_origin[1] as u32,
        out_x: call.out_origin[0] as u32,
        out_y: call.out_origin[1] as u32,
        site_x: call.site_crop[0] as u32,
        site_y: call.site_crop[1] as u32,
        channels: channels as u32,
        mosaic: u32::from(mosaic),
        apply_gain: u32::from(apply),
        map_h,
        map_w,
        sub0: data.sub[0],
        sub1: data.sub[1],
        sub2: data.sub[2],
        sub3: data.sub[3],
        div0: data.div[0],
        div1: data.div[1],
        div2: data.div[2],
        div3: data.div[3],
        im_to_rel_x: im_x,
        im_to_rel_y: im_y,
        rel_to_map_x: rel_x,
        rel_to_map_y: rel_y,
        origin_h,
        origin_v,
        off0: offs[0],
        off1: offs[1],
        off2: offs[2],
        off3: offs[3],
        mw0: mws[0],
        mw1: mws[1],
        mw2: mws[2],
        mw3: mws[3],
        gain_len: gain.len() as u32,
        packed_u16: 0,
        pad_g1: 0,
        pad_g2: 0,
        pad_g3: 0,
    };
    (params, if gain.is_empty() { vec![0.0] } else { gain })
}

fn pack_gain(
    data: &RpData,
    ctx: &RpCtx<'_>,
    mosaic: bool,
) -> (Vec<f32>, u32, u32, [u32; 4], [u32; 4], f32, f32, f32, f32, f32, f32, bool) {
    let none = (vec![0.0], 0, 0, [0; 4], [0; 4], 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, false);
    if !mosaic || !data.apply_gainmaps {
        return none;
    }
    let Some(maps) = ctx.maps else { return none };
    pack_maps(maps, ctx.sensor)
}

fn pack_maps(maps: &GainMaps<'_>, sensor: [f32; 2]) -> (Vec<f32>, u32, u32, [u32; 4], [u32; 4], f32, f32, f32, f32, f32, f32, bool) {
    let first = &maps[0].meta;
    let mut gain = Vec::new();
    let mut offs = [0u32; 4];
    let mut mws = [0u32; 4];
    for (id, map) in maps.iter().enumerate() {
        offs[id] = gain.len() as u32;
        mws[id] = map.width as u32;
        gain.extend_from_slice(map.values);
    }
    let rel_x = (1.0f64 / first.map_spacing_h) as f32;
    let rel_y = (1.0f64 / first.map_spacing_v) as f32;
    (
        gain,
        first.map_points_h,
        first.map_points_v,
        offs,
        mws,
        rel_x,
        rel_y,
        first.map_origin_h as f32,
        first.map_origin_v as f32,
        1.0 / sensor[0],
        1.0 / sensor[1],
        true,
    )
}

fn classify_highlights(data: &HlData, ctx: &HlCtx) -> Result<HlGeom, GpuError> {
    let mosaic = ctx.filters != 0;
    if ctx.mask_passthru {
        if !mosaic {
            return Err(GpuError::Message(hl_msg(&HlError::NotPorted(
                "masks passthru clip-and-zoom for linear RAW",
            ))));
        }
        return Ok(hl_geom(ctx, [data.clip(); 4], 0.0, false, false, true, false));
    }
    let dmode = if ctx.fast_pipe && data.mode() == mode::SEGMENTS { mode::OPPOSED } else { data.mode() };
    let clipper = data.clip() * CLIP_MAGICS[dmode.clamp(0, 5) as usize];
    if !mosaic {
        if dmode == mode::CLIP {
            return Ok(hl_geom(ctx, [clipper, clipper, clipper, clipper], 0.0, false, false, false, true));
        }
        let (clips, lo, corr) = opposed_thresholds(ctx, clipper);
        return Ok(HlGeom {
            reference_order: false,
            reconstruction: mode::OPPOSED,
            linear: true,
            filters: 0,
            clips,
            corr,
            lo,
            gate: 30.0,
            quality: ctx.high_quality,
            opposed: true,
            passthru: false,
            xt: flatten_xtrans(&ctx.xtrans),
            rgba_clip: false,
        });
    }
    match dmode {
        mode::INPAINT | mode::LCH => {
            let mut clips = [clipper; 4];
            if dmode == mode::INPAINT {
                for c in 0..3 { clips[c] = clipper * ctx.processed_maximum[c]; }
                clips[3] = 1.0;
            }
            let mut geom = hl_geom(ctx, clips, 0.0, false, false, false, false);
            geom.reconstruction = dmode;
            Ok(geom)
        },
        mode::SEGMENTS | mode::LAPLACIAN => {
            let clips = if dmode == mode::LAPLACIAN {
                ctx.processed_maximum.map(|v| v*clipper)
            } else {
                ctx.temperature_coeffs.map(|v| v*clipper.max(0.1))
            };
            let mut geom = hl_geom(ctx, clips, 0.0, false, false, false, false);
            geom.reconstruction = dmode;
            Ok(geom)
        }
        mode::CLIP => {
            let mut clips = [clipper; 4];
            if ctx.temperature_enabled && ctx.late_correction {
                for c in 0..3 {
                    clips[c] = clipper * (ctx.as_shot[c] / ctx.d65[c]) as f32;
                }
            }
            Ok(hl_geom(ctx, clips, 0.0, false, false, false, false))
        }
        _ => {
            let (clips, lo, corr) = opposed_thresholds(ctx, clipper);
            Ok(HlGeom {
                reference_order: false,
                reconstruction: mode::OPPOSED,
                linear: false,
                filters: ctx.filters,
                clips,
                corr,
                lo,
                gate: 100.0,
                quality: ctx.high_quality,
                opposed: true,
                passthru: false,
                xt: flatten_xtrans(&ctx.xtrans),
                rgba_clip: false,
            })
        }
    }
}

fn hl_geom(
    ctx: &HlCtx,
    clips: [f32; 4],
    gate: f32,
    quality: bool,
    opposed: bool,
    passthru: bool,
    rgba_clip: bool,
) -> HlGeom {
    HlGeom {
        reference_order: false,
        reconstruction: mode::CLIP,
        linear: ctx.filters == 0,
        filters: ctx.filters,
        clips,
        corr: ctx.correction(),
        lo: [0.0; 4],
        gate,
        quality,
        opposed,
        passthru,
        xt: flatten_xtrans(&ctx.xtrans),
        rgba_clip,
    }
}

fn opposed_thresholds(ctx: &HlCtx, clipper: f32) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let icoeffs = ctx.icoeffs();
    let mut clips = [0.0f32; 4];
    let mut lo = [0.0f32; 4];
    for c in 0..3 {
        clips[c] = clipper * icoeffs[c];
        lo[c] = 0.2 * clips[c];
    }
    (clips, lo, ctx.correction())
}

fn flatten_xtrans(xtrans: &[[u8; 6]; 6]) -> [u32; 36] {
    let mut o = [0u32; 36];
    for r in 0..6 {
        for c in 0..6 {
            o[r * 6 + c] = u32::from(xtrans[r][c]);
        }
    }
    o
}

fn hl_msg(err: &HlError) -> String {
    err.to_string()
}

fn pack_colorin(
    piece: &Piece,
    corr: [f32; 4],
    curve: Option<[f64; 5]>,
    width: u32,
    height: u32,
    stride: u32,
) -> Result<(CinParams, Vec<f32>), GpuError> {
    let blue = piece.blue_mapping && piece.matrix_correction_supported;
    let clip = piece.nmatrix[0].is_finite();
    let mode = if piece.lab_copy {
        0
    } else if piece.nonlinear_lut {
        2
    } else {
        1
    };
    let lut = if mode == 2 {
        let Some(curve) = curve else {
            return Err(GpuError::Message(
                "colorin nonlinear LUT needs the parametric curve; the port keeps the table private".into(),
            ));
        };
        build_lut(curve)
    } else {
        Vec::new()
    };
    let sum_n = if blue && clip { 2 } else if blue { 1 } else { 0 };
    let mut unb = [0.0f32; 12];
    for c in 0..3 {
        unb[c * 4] = piece.unbounded[c][0];
        unb[c * 4 + 1] = piece.unbounded[c][1];
        unb[c * 4 + 2] = piece.unbounded[c][2];
    }
    let params = CinParams {
        width,
        height,
        stride,
        mode,
        blue: u32::from(blue),
        clip: u32::from(clip),
        sum_n,
        sum_l: 0,
        corr0: corr[0],
        corr1: corr[1],
        corr2: corr[2],
        corr3: corr[3],
        d50_0: f32::from_bits(0x3f84_c0a6),
        d50_1: 1.0,
        d50_2: f32::from_bits(0x3f9b_2b9b),
        epsilon: f32::from_bits(0x3c11_1aa7),
        kappa: f32::from_bits(0x4461_d2f7),
        inv_116: 1.0f32 / 116.0,
        blue_gain: f32::from_bits(0x3e61_47ae),
        rec2020: 0,
        cm: piece.cmatrix,
        nm: piece.nmatrix,
        lm: piece.lmatrix,
        unb,
    };
    Ok((params, lut))
}

/// lcms2 parametric curve in f64, cast to f32. Gamma-only when `a == 1`, `b == 0`, `d == 0`.
fn eval_parametric(p: [f64; 5], x: f32) -> f32 {
    let xd = f64::from(x);
    if p[1] == 1.0 && p[2] == 0.0 && p[4] == 0.0 {
        powd(xd, p[0]) as f32
    } else if xd >= p[4] {
        powd(p[1] * xd + p[2], p[0]) as f32
    } else {
        (p[3] * xd) as f32
    }
}

fn build_lut(curve: [f64; 5]) -> Vec<f32> {
    let mut lut = vec![0.0f32; LUT_FLOATS];
    let inv = 1.0f32 / (LUT_SAMPLES as f32 - 1.0);
    for c in 0..3 {
        for k in 0..LUT_SAMPLES {
            let x = k as f32 * inv;
            lut[c * LUT_SAMPLES + k] = eval_parametric(curve, x);
        }
    }
    lut
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        h = h.wrapping_mul(0x100_0000_01b3).wrapping_add(u64::from(*b));
    }
    h
}

fn hash_f32(xs: &[f32]) -> u64 {
    hash_bytes(bytemuck::cast_slice(xs))
}

fn colorin_zeros() -> CinParams {
    let mut params = CinParams::zeroed();
    params.mode = 3;
    params
}

/// Committed raw-side uniforms for a native mosaic source. The original raw
/// buffer remains resident and this state is replayed before demosaicing.
pub(super) struct NativeRawState {
    pub(super) sensor_dimensions: [u32; 2],
    call: Call,
    pub(super) crop: [u32;4],
    params: RpParams,
    gain: Vec<f32>,
    temperature: TpData,
    highlights: HlGeom,
}

impl super::GpuPipe {
    /// Upload a linearized integer RAW mosaic (u16 values converted exactly to
    /// f32), with the rawprepare call describing its actual packed input and
    /// output geometry. The highlights context supplies the post-rawprepare CFA.
    #[allow(clippy::too_many_arguments)]
    pub fn upload_native_raw(
        &mut self, input: &[f32], data: &RpData, call: &Call, ctx: &RpCtx<'_>,
        temperature: &TpData, highlights: &HlData, highlights_ctx: &HlCtx,
        scaler: f32, options: super::NativeOptions,
    ) -> Result<(),GpuError> {
        self.upload_native_raw_samples(
            lx_op_rawprepare::Src::F32(input), data, call, ctx, temperature, highlights,
            highlights_ctx, scaler, options, None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upload_native_raw_samples(
        &mut self, input: lx_op_rawprepare::Src<'_>, data: &RpData, call: &Call, ctx: &RpCtx<'_>,
        temperature: &TpData, highlights: &HlData, highlights_ctx: &HlCtx,
        scaler: f32, options: super::NativeOptions, resident: Option<&mut Option<wgpu::Buffer>>,
    ) -> Result<(), GpuError> {
        use lx_op_rawprepare::Src;
        self.require_f64("rawprepare")?;
        let len = match input { Src::F32(input) => input.len(), Src::U16(input) => input.len() };
        let rows=readable_rows(call,len,1).min(call.height);
        let width=call.width as u32; let height=rows as u32;
        let filters=highlights_ctx.filters;
        let geom=classify_highlights(highlights,highlights_ctx)?;
        let xtrans = (filters == 9).then(|| {
            std::array::from_fn(|y| std::array::from_fn(|x| geom.xt[y * 6 + x] as u8))
        });
        let supported_cfa = xtrans.as_ref().map_or_else(
            || super::rcd::standard_bayer(filters),
            super::xtrans::valid_cfa,
        );
        if width==0 || height==0 || !supported_cfa || !scaler.is_finite() || scaler<=0.0 || rows!=call.height {
            return Err(GpuError::Message("invalid native rawprepare geometry or CFA context".into()));
        }
        if !geom.passthru && matches!(geom.reconstruction,mode::LAPLACIAN | mode::SEGMENTS) {
            return Err(GpuError::Message("native RAW requires a fully GPU highlights mode".into()));
        }
        let (mut params, gain) = pack_rawprepare(data, call, 1, rows, ctx, len);
        let packed = matches!(input, Src::U16(_));
        params.packed_u16 = u32::from(packed);
        let bytes = align_up(len as u64 * if packed { 2 } else { 4 }, 16);
        let limit=u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        // One sample per pixel here. A camera RGB plane may be larger than one
        // binding: views are demosaiced in bands, and the stages that need a
        // whole plane check it themselves.
        let mask = if geom.opposed { self.hl_eval_mask_bytes(width, height, geom.linear) } else { 0 };
        if bytes>limit || (u64::from(width)*u64::from(height)*4).max(mask)>limit { return Err(GpuError::Message("native RAW exceeds storage binding limit".into())); }
        let reuse = resident.as_ref().and_then(|buffer| buffer.as_ref()).cloned();
        let keep_resident = resident.is_some();
        let src = if let Some(buffer) = reuse {
            buffer
        } else {
            let start = std::time::Instant::now();
            let src = self.pooled("native RAW source", bytes);
            if std::env::var_os("LX_PIPE_MEMORY").is_some() {
                eprintln!("lx-memory raw host_input={} queue_upload_aligned={bytes}", len * if packed { 2 } else { 4 });
            }
            match input {
                Src::F32(input) => self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(input)),
                Src::U16(input) => {
                    let paired = len & !1;
                    if paired != 0 {
                        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(&input[..paired]));
                    }
                    if let Some(&last) = input.get(paired) {
                        self.core.queue.write_buffer(&src, paired as u64 * 2, &u32::from(last).to_le_bytes());
                    }
                }
            }
            if let Some(buffer) = resident {
                *buffer = Some(src.clone());
                // The source cache now owns the lifetime, including after
                // the graph switches documents. Report it separately.
                self.pool.transfer_out(bytes);
                // Flush the first transfer while the remaining graph is
                // committed and its lazy pipelines compile on the host.
                self.core.queue.submit([]);
            }
            self.uploads += 1;
            if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
                eprintln!("native RAW upload staging {bytes} bytes {:?}", start.elapsed());
            }
            src
        };
        self.install_native_mosaic(src,width,height,filters,scaler,options);
        let native = self.native.as_mut().unwrap();
        native.resident_mosaic = keep_resident;
        native.amaze_clip = lx_op_demosaic_rcd::processed_minimum(&highlights_ctx.processed_maximum);
        native.xtrans = xtrans.map(|cfa| (cfa, super::XTransMode::default()));
        native.raw=Some(NativeRawState {
            sensor_dimensions: [call.in_stride as u32, (len / call.in_stride) as u32],
            call:*call,crop:data.crop,params,gain,temperature:*temperature,highlights:geom,
        });
        self.plan.touch(Stage::RawPrepare);
        Ok(())
    }
    pub(crate) fn set_native_highlights_reference_order(&mut self) {
        let raw = self.native.as_mut().and_then(|input| input.raw.as_mut())
            .expect("native RAW input installed");
        if !raw.highlights.reference_order {
            raw.highlights.reference_order = true;
            self.plan.touch(Stage::Highlights);
        }
    }

    fn encode_native_raw_point(
        &self, encoder: &mut wgpu::CommandEncoder, stage: Stage,
        input: &wgpu::Buffer, output: &wgpu::Buffer, extent: [u32; 2],
        timestamps: [Option<u32>; 2],
    ) {
        let (pipe, params, extra) = match stage {
            Stage::RawPrepare => (&self.raw.rp, &self.raw.rp_params, &self.raw.gain),
            Stage::Temperature => (&self.raw.tp, &self.raw.tp_params, &self.raw.xt),
            _ => unreachable!(),
        };
        let group = bind_n(&self.core.device, &pipe.layout, &[input, output, params, extra]);
        let (nx, ny) = grid32(extent[0], extent[1]);
        self.record(encoder, &pipe.pipeline, &group, nx, ny, timestamps[0], timestamps[1]);
    }

    /// Run the native sensor prefix's rawprepare dispatch on a resident fixture.
    #[doc(hidden)]
    pub fn bench_resident_rawprepare(
        &mut self, input: &[u16], data: &RpData, call: &Call, repeats: usize,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        self.require_f64("rawprepare")?;
        if data.apply_gainmaps || readable_rows(call, input.len(), 1) < call.height {
            return Err(GpuError::Message("unsupported rawprepare fixture".into()));
        }
        let (mut params, gain) = pack_rawprepare(data, call, 1, call.height, &RpCtx::plain(), input.len());
        params.packed_u16 = 1;
        self.ensure_gain(&gain);
        self.core.queue.write_buffer(&self.raw.rp_params, 0, bytemuck::bytes_of(&params));
        let mut padded = input.to_vec();
        padded.resize(input.len().next_multiple_of(8), 0);
        self.bench_resident_raw_point(
            Stage::RawPrepare, bytemuck::cast_slice(&padded), [params.width, params.height], repeats,
        )
    }

    /// Run the native sensor prefix's temperature dispatch on a resident fixture.
    #[doc(hidden)]
    pub fn bench_resident_temperature(
        &mut self, input: &[f32], data: &TpData, filters: u32, xtrans: [u8; 36],
        [width, height]: [u32; 2], repeats: usize,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        if input.len() as u64 != u64::from(width) * u64::from(height) || filters == 0 {
            return Err(GpuError::Message("invalid temperature fixture".into()));
        }
        let params = tp_params(width, height, width, u32::from(filters == 9), [0, 0], filters, data.coeffs);
        self.core.queue.write_buffer(&self.raw.tp_params, 0, bytemuck::bytes_of(&params));
        if filters == 9 {
            self.core.queue.write_buffer(&self.raw.xt, 0, bytemuck::cast_slice(&xtrans.map(u32::from)));
        }
        self.bench_resident_raw_point(
            Stage::Temperature, bytemuck::cast_slice(input), [width, height], repeats,
        )
    }

    fn bench_resident_raw_point(
        &mut self, stage: Stage, input: &[u8], extent: [u32; 2], repeats: usize,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        let bytes = u64::from(extent[0]) * u64::from(extent[1]) * 4;
        let input_bytes = align_up(input.len() as u64, 16);
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if bytes == 0 || input_bytes == 0 || input_bytes.max(align_up(bytes, 16)) > limit
            || !(1..=4000).contains(&repeats)
        {
            return Err(GpuError::Message("unsupported resident mosaic extent or repeats".into()));
        }
        let src = self.pooled("resident mosaic input", input_bytes);
        let dst = self.pooled("resident mosaic output", align_up(bytes, 16));
        self.core.queue.write_buffer(&src, 0, input);
        let submit = |pipe: &Self| {
            let mut encoder = pipe.core.device.create_command_encoder(&Default::default());
            pipe.encode_native_raw_point(&mut encoder, stage, &src, &dst, extent, [None, None]);
            pipe.core.queue.submit([encoder.finish()]);
        };
        submit(self);
        self.core.wait();
        let start = std::time::Instant::now();
        for _ in 0..repeats {
            submit(self);
        }
        self.core.wait();
        let elapsed = start.elapsed();
        let output = read_bytes(&self.core, &dst, bytes).map(|raw| f32_from_bytes(&raw));
        self.pool.recycle(src, input_bytes, IMAGE);
        self.pool.recycle(dst, align_up(bytes, 16), IMAGE);
        Ok((elapsed, output?))
    }

    pub(super) fn native_raw_prefix(&mut self,src:&wgpu::Buffer,state:&NativeRawState,filters:u32, output: lx_op_finalscale::Roi) -> Result<(wgpu::Buffer,Vec<(Stage,Duration)>),GpuError> {
        let width=state.params.width; let height=state.params.height;
        let [out_w, out_h] = [output.width as u32, output.height as u32];
        let bytes=align_up(u64::from(width)*u64::from(height)*4,16);
        // The bands share the recovered sensor. The full-sensor scratch has
        // no consumer after the queued highlight passes, even in later bands.
        let retire_scratch = self.one_shot_band && self.sensor_key.is_some();
        let a=self.pooled("native rawprepare",bytes); let b=self.pooled("native temperature",bytes);
        self.ensure_gain(&state.gain);
        self.core.queue.write_buffer(&self.raw.rp_params,0,bytemuck::bytes_of(&state.params));
        let t1=self.submit_prefix(|this,enc|this.encode_native_raw_point(
            enc, Stage::RawPrepare, src, &a, [width, height], [Some(0), Some(1)]));
        self.trace_native_stage("rawprepare", &a, [width, height, width, 1])?;
        let tp=tp_params(width,height,width,u32::from(filters == 9),[0,0],filters,state.temperature.coeffs);
        self.core.queue.write_buffer(&self.raw.tp_params,0,bytemuck::bytes_of(&tp));
        if filters == 9 {
            self.core.queue.write_buffer(&self.raw.xt, 0, bytemuck::cast_slice(&state.highlights.xt));
        }
        let t2=self.submit_prefix(|this,enc|this.encode_native_raw_point(
            enc, Stage::Temperature, &a, &b, [width, height], [Some(0), Some(1)]));
        self.trace_native_stage("temperature", &b, [width, height, width, 1])?;
        let geom=&state.highlights;
        let profile = std::env::var_os("LX_PIPELINE_PROBE_STAGE_TIMINGS").is_some();
        if profile { self.set_highlights_profiling(true); }
        if matches!(geom.reconstruction,mode::LCH | mode::INPAINT) {
            self.dispatch_highlights_modes(&b,&a,geom,width,height,width,height);
        } else {
            if geom.opposed && !geom.linear {
                let bands = 32.min(height).max(1);
                let tiles = (u64::from(height.div_ceil(bands)) * u64::from(width)).div_ceil(128);
                let blocks = tiles.div_ceil(8) * u64::from(bands) * 3;
                if 256 + u64::from(bands) * tiles * 12 + blocks > PARTIALS_BYTES / 4 {
                    return Err(GpuError::Message("opposed highlights partials exceed the GPU buffer".into()));
                }
            }
            let mask=if geom.opposed { self.pooled("native highlights mask",self.hl_eval_mask_bytes(width,height,geom.linear)) } else { self.raw.dummy.clone() };
            self.dispatch_highlights(None,&b,&a,&mask,geom,width,height,width,out_w,out_h,width,0,0,output.x,output.y,None,None,!profile);
            if geom.opposed {
                let size = mask.size();
                if retire_scratch {
                    self.destroy_buf(mask, size);
                } else {
                    self.pool.recycle(mask, size, IMAGE);
                }
            }
        }
        let mut times = vec![(Stage::RawPrepare, t1), (Stage::Temperature, t2)];
        if profile {
            if let Some(time) = self.highlights_gpu_time() {
                times.push((Stage::Highlights, time));
            }
            self.set_highlights_profiling(false);
        }
        if retire_scratch {
            self.destroy_buf(b, bytes);
        } else {
            self.pool.recycle(b, bytes, IMAGE);
        }
        self.trace_native_stage("highlights", &a, [out_w, out_h, width, 1])?;
        Ok((a, times))
    }
}
