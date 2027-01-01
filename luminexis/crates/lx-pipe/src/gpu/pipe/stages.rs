mod basecurve_fusion;
pub(super) mod run;

// WGSL twins for sharpen, colorequal, colorbalancergb, rgbcurve, basecurve and AgX.
// What the CPU commit computes (LUTs, matrices, IIR coefficients) is uploaded.
// The shaders do the per-pixel work and colorequal's guided filter.

use super::super::native_lut;
use super::{build_stage, build_stage_with_rounding, param_buffer, StagePipe};
use crate::gpu::plan::{Plan, Stage};
use bytemuck::Zeroable;
use lx_op_agx::{commit_params as agx_commit, Params as AgxParamsIn, WORK_REC2020 as AGX_2020};
use lx_op_basecurve::{commit_params as base_commit, Params as BaseParamsIn, NORM_NONE};
use lx_op_colorbalancergb::{commit_params as cbr_commit, Params as CbrParamsIn, WorkProfile as CbrProfile};
use lx_op_colorequal::{commit_params as ce_commit, Params as CeParamsIn, Profile as CeProfile, WORK_REC2020 as CE_2020};
use lx_op_rgbcurve::{commit_curves, Params as RgbParamsIn, WorkProfile as RgbProfile};
use lx_op_sharpen::{Params as SharpParamsIn, MAXR};

const SHARP_WGSL: &str = include_str!("../sharpen.wgsl");
const CBR_WGSL: &str = include_str!("../colorbalance.wgsl");
const RGB_WGSL: &str = include_str!("../rgbcurve.wgsl");
fn precise_base(device: &wgpu::Device) -> bool {
    device.features().contains(wgpu::Features::SHADER_F64)
        && device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS)
}
fn sqrt_cpu_wgsl(precise: bool) -> &'static str {
    if precise {
        "fn sqrt_cpu(x: f32) -> f32 { if (x <= 0.0) { return x; } return f32(sqrt(f64(x))); }\n"
    } else {
        "fn sqrt_cpu(x: f32) -> f32 { if (x <= 0.0) { return x; } return ieee_sqrt(x); }\n"
    }
}
pub(super) fn fusion_wgsl(device: &wgpu::Device) -> String {
    let precise = precise_base(device);
    if precise {
        format!("{}{}", sqrt_cpu_wgsl(true), include_str!("../basecurve_fusion.wgsl"))
    } else {
        format!(
            "{}\n{}{}",
            include_str!("../ieee32.wgsl"),
            sqrt_cpu_wgsl(false),
            include_str!("../basecurve_fusion.wgsl")
        )
        .replace("rounding_lane = lane;", "rounding_lane = lane;\n    ieee_lane = lane;")
    }
}
fn base_wgsl(device: &wgpu::Device) -> String {
    let precise = precise_base(device);
    let pow = if precise {
        format!(
            "{}\n{}\n{}",
            sqrt_cpu_wgsl(true),
            include_str!("../ucrt_pow_tables_f64.wgsl"),
            include_str!("../ucrt_pow_f64.wgsl"),
        )
    } else {
        format!(
            "{}\n{}\n{}\n{}",
            include_str!("../ieee32.wgsl"),
            sqrt_cpu_wgsl(false),
            include_str!("../ucrt_pow_tables_df64.wgsl"),
            include_str!("../ucrt_pow_df64.wgsl"),
        )
    };
    let source = format!("{}\n{}", pow, include_str!("../basecurve.wgsl"));
    if precise {
        source
    } else {
        source.replace("rounding_lane = lane;", "rounding_lane = lane;\n    ieee_lane = lane;")
    }
}
const AGX_WGSL: &str = include_str!("../agx.wgsl");
const AGX_F64_WGSL: &str = include_str!("../agx_f64.wgsl");
const AGX_SF64_WGSL: &str = include_str!("../agx_sf64.wgsl");
const AGX_FAST_WGSL: &str = include_str!("../agx_fast.wgsl");
fn agx_wgsl(device: &wgpu::Device) -> &'static str {
    if precise_base(device) { AGX_F64_WGSL } else { AGX_SF64_WGSL }
}
const GAUSS_WGSL: &str = include_str!("../gauss.wgsl");
const CE_WGSL: &str = include_str!("../colorequal.wgsl");

const GAUSS_OPS: usize = 4096;
const DIMS: usize = 40;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct SharpGpu {
    amount: f32,
    threshold: f32,
    width: u32,
    height: u32,
    stride: u32,
    rad: u32,
    wd: u32,
    end_bulk: u32,
    copy_all: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RgbGpu {
    width: u32,
    height: u32,
    stride: u32,
    autoscale: u32,
    preserve: u32,
    pad0: u32,
    y0: f32,
    y1: f32,
    y2: f32,
    exp0: f32,
    exp1: f32,
    exp2: f32,
    exp3: f32,
    exp4: f32,
    exp5: f32,
    exp6: f32,
    exp7: f32,
    exp8: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BaseGpu {
    width: u32,
    height: u32,
    stride: u32,
    preserve: u32,
    legacy: u32,
    interpolate: u32,
    mul: f32,
    y0: f32,
    y1: f32,
    y2: f32,
    e0: f32,
    e1: f32,
    e2: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AgxGpu {
    black_relative_ev: f32,
    inv_range_in_ev: f32,
    curve_gamma: f32,
    toe_transition_x: f32,
    shoulder_transition_x: f32,
    slope: f32,
    intercept: f32,
    target_black: f32,
    target_white: f32,
    toe_scale: f32,
    toe_power: f32,
    toe_transition_y: f32,
    toe_fallback_coefficient: f32,
    toe_fallback_power: f32,
    shoulder_scale: f32,
    shoulder_power: f32,
    shoulder_transition_y: f32,
    shoulder_fallback_coefficient: f32,
    shoulder_fallback_power: f32,
    look_lift: f32,
    look_slope: f32,
    look_power: f32,
    look_saturation: f32,
    look_original_hue_mix_ratio: f32,
    need_convex_toe: u32,
    need_concave_shoulder: u32,
    look_tuned: u32,
    restore_hue: u32,
    same_profile: u32,
    width: u32,
    height: u32,
    stride: u32,
    mats: [f32; 64],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CbrGpu {
    width: u32,
    height: u32,
    stride: u32,
    formula: u32,
    g0: f32, g1: f32, g2: f32, g3: f32,
    s0: f32, s1: f32, s2: f32, s3: f32,
    h0: f32, h1: f32, h2: f32, h3: f32,
    m0: f32, m1: f32, m2: f32, m3: f32,
    c0: f32, c1: f32, c2: f32, c3: f32,
    sat0: f32, sat1: f32, sat2: f32, sat3: f32,
    b0: f32, b1: f32, b2: f32, b3: f32,
    chroma_global: f32,
    saturation_global: f32,
    brilliance_global: f32,
    vibrance: f32,
    contrast: f32,
    midtones_y: f32,
    white_fulcrum: f32,
    grey_fulcrum: f32,
    shadows_weight: f32,
    highlights_weight: f32,
    midtones_weight: f32,
    mask_grey_fulcrum: f32,
    hue_r00: f32,
    hue_r01: f32,
    hue_r10: f32,
    hue_r11: f32,
    l_white: f32,
    use_opacity_masks: u32,
    own_vibrance: f32,
    own_saturation: f32,
    input_t: [f32; 16],
    output_t: [f32; 16],
    gamut_soft_floor: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CeGpu {
    width: u32,
    height: u32,
    stride: u32,
    use_filter: u32,
    white: f32,
    sat_shift: f32,
    bright_shift: f32,
    gradient_amp: f32,
    input_m: [f32; 16],
    output_m: [f32; 16],
    gamut_soft_floor: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GaussGpu {
    width: u32,
    height: u32,
    stride: u32,
    chan_mask: u32,
    coef_index: u32,
    pad0: u32,
    pad1: u32,
    row0: u32,
    rows: u32,
    prefix: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DimGpu {
    width: u32,
    height: u32,
    stride: u32,
    flags: u32,
    eps: f32,
    src_w: u32,
    src_h: u32,
    src_stride: u32,
    dst_w: u32,
    dst_h: u32,
    dst_stride: u32,
    ch: u32,
}

struct CePipes {
    front: StagePipe,
    hsb: StagePipe,
    finish: StagePipe,
    cov_init: StagePipe,
    solve: StagePipe,
    pre_apply: StagePipe,
    guide_apply: StagePipe,
    bilinear: StagePipe,
    gauss_v: StagePipe,
    gauss_h: StagePipe,
    gauss_hold: StagePipe,
}

pub(super) struct Twins {
    pub(super) cbr: StagePipe,
    cbr_jz: StagePipe,
    pub(super) cbr_params: wgpu::Buffer,
    pub(super) cbr_lut: wgpu::Buffer,
    pub(super) rgb: StagePipe,
    pub(super) rgb_params: wgpu::Buffer,
    pub(super) rgb_lut: wgpu::Buffer,
    pub(super) base: StagePipe,
    pub(super) base_params: wgpu::Buffer,
    pub(super) base_lut: wgpu::Buffer,
    pub(super) agx: StagePipe,
    pub(super) agx_fast: StagePipe,
    /// Endpoint curves (gamma, look power, slope, saturation, toe/shoulder fallbacks)
    /// miss the sigmoid gate on the f32 transcendentals. Those frames use `agx`.
    pub(super) agx_precise: bool,
    pub(super) agx_params: wgpu::Buffer,
    pub(super) sharp_v: StagePipe,
    pub(super) sharp_h: StagePipe,
    sharp_params: wgpu::Buffer,
    sharp_kernel: wgpu::Buffer,
    ce: CePipes,
    ce_params: wgpu::Buffer,
    pub(super) ce_luts: wgpu::Buffer,
    ce_weights: wgpu::Buffer,
    ce_coefs: wgpu::Buffer,
    gauss_ops: Vec<wgpu::Buffer>,
    dims: [wgpu::Buffer; DIMS],
    sharp: SharpGpu,
    kernel: [f32; 25],
    cbr_gpu: CbrGpu,
    cbr_table: Vec<f32>,
    rgb_gpu: RgbGpu,
    rgb_table: Vec<f32>,
    base_gpu: BaseGpu,
    fusion: Option<basecurve_fusion::Fusion>,
    multipliers: Vec<f32>,
    base_radius: u32,
    base_table: Vec<f32>,
    agx_gpu: AgxGpu,
    ce_gpu: CeGpu,
    /// What the Mixer was committed from, with its scale.
    ce_data: Option<(lx_op_colorequal::Data, CeProfile, f32)>,
    ce_table: Vec<f32>,
    ce_weight: Vec<f32>,
    ce_coef: [f32; 40],
    pub(super) ce_sigma: [f32; 5],
    eps_pre: f32,
    eps_guide: f32,
    pub(super) hue_sigma: f32,
    pub(super) par_sigma: f32,
    keys: [u64; 6],
    /// Sharpen, colorequal, color balance, rgb curve, base curve, AgX.
    /// False copies the stage's input to its output. `set_*` turns the twin on.
    pub(super) live: [bool; 6],
    pub(super) aux_bytes: u64,
}

pub(super) const LIVE_SHARP: usize = 0;
pub(super) const LIVE_CE: usize = 1;
pub(super) const LIVE_CBR: usize = 2;
pub(super) const LIVE_RGB: usize = 3;
pub(super) const LIVE_BASE: usize = 4;
pub(super) const LIVE_AGX: usize = 5;

fn rw(bindings: &[u32], writers: &[u32]) -> Vec<(u32, bool)> {
    bindings.iter().map(|b| (*b, !writers.contains(b))).collect()
}

impl Twins {
    pub(super) fn colorequal_pipelines(&self) -> [super::LazyPipeline; 11] {
        [
            self.ce.front.pipeline.clone(),
            self.ce.hsb.pipeline.clone(),
            self.ce.finish.pipeline.clone(),
            self.ce.cov_init.pipeline.clone(),
            self.ce.solve.pipeline.clone(),
            self.ce.pre_apply.pipeline.clone(),
            self.ce.guide_apply.pipeline.clone(),
            self.ce.bilinear.pipeline.clone(),
            self.ce.gauss_v.pipeline.clone(),
            self.ce.gauss_h.pipeline.clone(),
            self.ce.gauss_hold.pipeline.clone(),
        ]
    }

    pub(super) fn new(core: &super::Core) -> Self {
        let device = core.device.as_ref();
        let backend = core.info.backend;
        let sharp_v = build_stage_with_rounding(device, "sharpen-v", SHARP_WGSL, "vertical", &rw(&[0, 1, 3, 4], &[1]), true);
        let sharp_h = build_stage_with_rounding(device, "sharpen-h", SHARP_WGSL, "horizontal", &rw(&[0, 1, 2, 3, 4], &[1, 2]), true);
        let rgb = build_stage(device, "rgbcurve", RGB_WGSL, "cs", &rw(&[0, 1, 2, 3], &[1]));
        let base_source = base_wgsl(device);
        let base = build_stage_with_rounding(device, "basecurve", &base_source, "cs", &rw(&[0, 1, 2, 3], &[1]), true);
        let agx = build_stage(device, "agx", agx_wgsl(device), "cs", &rw(&[0, 1, 2], &[1]));
        let agx_fast = build_stage(device, "agx-fast", AGX_FAST_WGSL, "cs", &rw(&[0, 1, 2], &[1]));
        let (gauss_v, gauss_h) = if backend == wgpu::Backend::Dx12 {
            ("gauss_v_line", "gauss_h_line")
        } else {
            ("gauss_v", "gauss_h")
        };
        let precise_ucs = device.features().contains(wgpu::Features::SHADER_F64)
            && device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS);
        let ucs_math = if precise_ucs {
            include_str!("../ucs_math.wgsl").to_string()
        } else {
            format!("{}\n{}", include_str!("../ieee32.wgsl"), include_str!("../ucs_math_df64.wgsl"))
        };
        let ucrt_pow = if precise_ucs {
            format!("{}\n{}", include_str!("../ucrt_pow_tables_f64.wgsl"), include_str!("../ucrt_pow_f64.wgsl"))
        } else {
            format!(
                "{}\n{}",
                include_str!("../ucrt_pow_tables_df64.wgsl"),
                include_str!("../ucrt_pow_df64.wgsl"),
            )
        };
        let division = include_str!("../ucs_div.wgsl");
        let mut cbr_source = format!("{CBR_WGSL}\n{ucs_math}\n{division}\n{ucrt_pow}");
        if !precise_ucs {
            cbr_source = cbr_source.replace("\r\n", "\n");
            cbr_source = cbr_source.replace("rounding_lane = lane;", "rounding_lane = lane;\n    ieee_lane = lane;");
            // DX12 has FMA, so the product error is exact without a Dekker split.
            cbr_source = cbr_source.replace(
                "fn ieee_two_prod(a: f32, b: f32) -> vec2<f32> {\n    let p = ieee_pin(a * b);\n    let as_ = ieee_split(a);\n    let bs = ieee_split(b);\n    var t = ieee_pin(-p + ieee_pin(as_.x * bs.x));\n    t = ieee_pin(t + ieee_pin(as_.x * bs.y));\n    t = ieee_pin(t + ieee_pin(as_.y * bs.x));\n    return vec2<f32>(p, ieee_pin(t + ieee_pin(as_.y * bs.y)));\n}",
                "fn ieee_two_prod(a: f32, b: f32) -> vec2<f32> {\n    let p = ieee_pin(a * b);\n    return vec2<f32>(p, ieee_pin(fma(a, b, -p)));\n}",
            );
            cbr_source = cbr_source.replace(
                "fn ieee_add(a: f32, b: f32) -> f32 { return ieee_pin(a + b); }\nfn ieee_sub(a: f32, b: f32) -> f32 { return ieee_pin(a - b); }\nfn ieee_mul(a: f32, b: f32) -> f32 { return ieee_pin(a * b); }",
                "fn ieee_add(a: f32, b: f32) -> f32 { return a + b; }\nfn ieee_sub(a: f32, b: f32) -> f32 { return a - b; }\nfn ieee_mul(a: f32, b: f32) -> f32 { return a * b; }",
            );
            cbr_source = cbr_source.replace(
                "fn ieee_div(a: f32, b: f32) -> f32 {\n    let q = ieee_pin(a / b);\n    let inv = ieee_pin(1.0 / b);\n    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38\n        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {\n        return ieee_pin(fma(ieee_pin(fma(-q, b, a)), inv, q));\n    }\n    return q;\n}",
                "fn ieee_div(a: f32, b: f32) -> f32 {\n    let q = a / b;\n    let inv = 1.0 / b;\n    if (abs(b) >= 1.17549435e-38 && abs(b) <= 3.40282347e38\n        && abs(inv) >= 1.17549435e-38 && abs(q) <= 3.40282347e38) {\n        return fma(fma(-q, b, a), inv, q);\n    }\n    return q;\n}",
            );
            if super::dx12_precise::hlsl_available(device) {
                cbr_source = cbr_source.replace(
                    "const native_rounding = false;",
                    "const native_rounding = true;",
                );
                cbr_source = cbr_source.replace(
                    "fn ieee_pin(v: f32) -> f32 {\n    let i = ieee_lane & 255u;\n    atomicStore(&ieee_round[i], bitcast<u32>(v));\n    return bitcast<f32>(atomicLoad(&ieee_round[i]));\n}",
                    "fn ieee_pin(v: f32) -> f32 { return v; }",
                );
            }
        }
        let cbr_stage = |label, entry| {
            super::build_stage_cached_keep_pin(
                device, label, &cbr_source, entry, &rw(&[0, 1, 2, 3], &[1]),
                core.pipeline_cache.clone(),
            )
        };
        let cbr = cbr_stage("colorbalance-ucs", "cs_ucs");
        let cbr_jz = cbr_stage("colorbalance-jzazbz", "cs_jz");
        let mut ce_source = format!("{CE_WGSL}\n{ucs_math}\n{division}\n{ucrt_pow}");
        if !precise_ucs {
            ce_source = ce_source.replace("rounding_lane = lane;", "rounding_lane = lane;\n    ieee_lane = lane;");
        }
        let ce_stage = |label, entry, bindings: &[(u32, bool)]| {
            super::build_stage_cached_keep_pin(device, label, &ce_source, entry, bindings, core.pipeline_cache.clone())
        };
        let ce_gauss = |label, entry, bindings: &[(u32, bool)]| {
            super::build_stage_cached(device, label, GAUSS_WGSL, entry, bindings, true, core.pipeline_cache.clone())
        };
        let ce = CePipes {
            front: ce_stage("ce-front", "front", &rw(&[0, 1, 2, 4, 11], &[1, 2, 4])),
            hsb: ce_stage("ce-hsb", "hsb", &rw(&[1, 2, 3, 4, 5, 8, 9, 11], &[1, 2, 3, 4, 5, 8])),
            finish: ce_stage("ce-finish", "finish", &rw(&[3, 8, 9, 11], &[3, 8])),
            cov_init: super::build_stage_cached(
                device, "ce-cov-init", &ce_source, "cov_init",
                &rw(&[1, 3, 4, 5, 12], &[1, 3, 4, 5]), true, core.pipeline_cache.clone(),
            ),
            solve: ce_stage("ce-solve", "solve", &rw(&[1, 3, 4, 5, 12], &[1, 3, 4, 5])),
            pre_apply: ce_stage("ce-pre", "pre_apply", &rw(&[1, 2, 6, 7, 10, 11], &[1, 2, 6, 7])),
            guide_apply: ce_stage("ce-gapply", "guide_apply", &rw(&[1, 2, 3, 6, 7, 10, 11], &[1, 2, 3, 6, 7])),
            bilinear: ce_stage("ce-bilinear", "bilinear", &rw(&[1, 8, 12], &[1, 8])),
            gauss_v: ce_gauss("gauss-v", gauss_v, &rw(&[0, 1, 2, 3, 4], &[0, 1, 4])),
            gauss_h: ce_gauss("gauss-h", gauss_h, &rw(&[0, 1, 2, 3, 4], &[0, 1, 4])),
            gauss_hold: build_stage(device, "gauss-hold", GAUSS_WGSL, "copy_hold", &rw(&[0, 3, 4], &[0, 4])),
        };
        let rgb_table = vec![0.0f32; 3 * 65536];
        let base_table = vec![0.0f32; 65536];
        let cbr_table = vec![0.0f32; 512];
        let ce_table = vec![0.0f32; 2048];
        let ce_weight = vec![0.0f32; 8193];
        let sharp_params = param_buffer(device, "sharpen-params", std::mem::size_of::<SharpGpu>() as u64);
        let sharp_kernel = param_buffer(device, "sharpen-kernel", 25 * 4);
        let cbr_params = param_buffer(device, "cbr-params", std::mem::size_of::<CbrGpu>() as u64);
        let cbr_lut = param_buffer(device, "cbr-lut", (cbr_table.len() * 4) as u64);
        let rgb_params = param_buffer(device, "rgb-params", std::mem::size_of::<RgbGpu>() as u64);
        let rgb_lut = param_buffer(device, "rgb-lut", (rgb_table.len() * 4) as u64);
        let base_params = param_buffer(device, "base-params", std::mem::size_of::<BaseGpu>() as u64);
        let base_lut = param_buffer(device, "base-lut", (base_table.len() * 4) as u64);
        let agx_params = param_buffer(device, "agx-params", std::mem::size_of::<AgxGpu>() as u64);
        let ce_params = param_buffer(device, "ce-params", std::mem::size_of::<CeGpu>() as u64);
        let ce_luts = param_buffer(device, "ce-luts", (ce_table.len() * 4) as u64);
        let ce_weights = param_buffer(device, "ce-weights", (ce_weight.len() * 4) as u64);
        let ce_coefs = param_buffer(device, "ce-coefs", 40 * 4);
        let gauss_ops: Vec<wgpu::Buffer> = (0..GAUSS_OPS)
            .map(|i| param_buffer(device, &format!("gauss-op-{i}"), std::mem::size_of::<GaussGpu>() as u64))
            .collect();
        let dims = std::array::from_fn(|i| param_buffer(device, &format!("ce-dim-{i}"), std::mem::size_of::<DimGpu>() as u64));
        let aux = std::mem::size_of::<SharpGpu>() as u64 + 100
            + std::mem::size_of::<CbrGpu>() as u64 + (cbr_table.len() * 4) as u64
            + std::mem::size_of::<RgbGpu>() as u64 + (rgb_table.len() * 4) as u64
            + std::mem::size_of::<BaseGpu>() as u64 + (base_table.len() * 4) as u64
            + std::mem::size_of::<AgxGpu>() as u64
            + std::mem::size_of::<CeGpu>() as u64 + (ce_table.len() * 4) as u64
            + (ce_weight.len() * 4) as u64 + 160
            + (GAUSS_OPS as u64) * std::mem::size_of::<GaussGpu>() as u64
            + (DIMS as u64) * std::mem::size_of::<DimGpu>() as u64;
        let _ = aux;
        let mut twins = Self {
            cbr, cbr_jz, cbr_params, cbr_lut, rgb, rgb_params, rgb_lut, base, base_params, base_lut,
            agx, agx_fast, agx_precise: false, agx_params,
            sharp_v, sharp_h, sharp_params, sharp_kernel, ce, ce_params, ce_luts, ce_weights, ce_coefs,
            gauss_ops, dims,
            sharp: SharpGpu::zeroed(),
            kernel: [0.0; 25],
            cbr_gpu: CbrGpu::zeroed(),
            cbr_table,
            rgb_gpu: RgbGpu::zeroed(),
            rgb_table,
            base_gpu: BaseGpu::zeroed(),
            fusion: None,
            multipliers: Vec::new(),
            base_radius: 256,
            base_table,
            agx_gpu: AgxGpu::zeroed(),
            ce_gpu: CeGpu::zeroed(),
            ce_data: None,
            ce_table,
            ce_weight,
            ce_coef: [0.0; 40],
            ce_sigma: [0.0; 5],
            eps_pre: 0.0,
            eps_guide: 0.0,
            hue_sigma: 0.0,
            par_sigma: 0.0,
            keys: [0; 6],
            live: [false; 6],
            aux_bytes: 0,
        };
        twins.store_sharpen(&SharpParamsIn::default(), 1.0, 1.0);
        twins.store_cbr(&CbrParamsIn::default(), &CbrProfile::linear_rec2020(), Default::default());
        twins.store_rgb(&RgbParamsIn::default(), &RgbProfile::default());
        twins.store_base(&BaseParamsIn::default(), 1.0, 1.0);
        twins.store_agx(&AgxParamsIn::default(), AGX_2020);
        twins.store_ce(&default_ce(), &CE_2020, 1.0);
        twins.aux_bytes = aux;
        twins
    }

    pub(super) fn seed(&self, plan: &mut Plan) {
        plan.set_key(Stage::Sharpen, self.keys[0]);
        plan.set_key(Stage::ColorEqual, self.keys[1]);
        plan.set_key(Stage::ColorBalanceRgb, self.keys[2]);
        plan.set_key(Stage::RgbCurve, self.keys[3]);
        plan.set_key(Stage::BaseCurve, self.keys[4]);
        plan.set_key(Stage::Agx, self.keys[5]);
    }

    fn upload_sharpen(&self, queue: &wgpu::Queue, width: u32, height: u32, stride: u32) {
        let sharp = self.sharp.for_extent([width, height, stride]);
        queue.write_buffer(&self.sharp_params, 0, bytemuck::bytes_of(&sharp));
        queue.write_buffer(&self.sharp_kernel, 0, bytemuck::cast_slice(&self.kernel));
    }

    pub(super) fn upload(&self, queue: &wgpu::Queue, width: u32, height: u32, stride: u32) {
        self.upload_sharpen(queue, width, height, stride);
        let mut cbr = self.cbr_gpu;
        cbr.width = width; cbr.height = height; cbr.stride = stride;
        queue.write_buffer(&self.cbr_params, 0, bytemuck::bytes_of(&cbr));
        queue.write_buffer(&self.cbr_lut, 0, bytemuck::cast_slice(&self.cbr_table));
        let mut rgb = self.rgb_gpu;
        rgb.width = width; rgb.height = height; rgb.stride = stride;
        queue.write_buffer(&self.rgb_params, 0, bytemuck::bytes_of(&rgb));
        queue.write_buffer(&self.rgb_lut, 0, bytemuck::cast_slice(&self.rgb_table));
        let mut base = self.base_gpu;
        base.width = width; base.height = height; base.stride = stride;
        queue.write_buffer(&self.base_params, 0, bytemuck::bytes_of(&base));
        queue.write_buffer(&self.base_lut, 0, bytemuck::cast_slice(&self.base_table));
        self.upload_agx(queue, width, height, stride);
        self.upload_ce(queue, width, height, stride);
    }

    pub(super) fn upload_ce(&self, queue: &wgpu::Queue, width: u32, height: u32, stride: u32) {
        let mut ce = self.ce_gpu;
        ce.width = width; ce.height = height; ce.stride = stride;
        queue.write_buffer(&self.ce_params, 0, bytemuck::bytes_of(&ce));
        queue.write_buffer(&self.ce_luts, 0, bytemuck::cast_slice(&self.ce_table));
        queue.write_buffer(&self.ce_weights, 0, bytemuck::cast_slice(&self.ce_weight));
        queue.write_buffer(&self.ce_coefs, 0, bytemuck::cast_slice(&self.ce_coef));
    }

    pub(super) fn upload_agx(&self, queue: &wgpu::Queue, width: u32, height: u32, stride: u32) {
        let mut agx = self.agx_gpu;
        agx.width = width;
        agx.height = height;
        agx.stride = stride;
        queue.write_buffer(&self.agx_params, 0, bytemuck::bytes_of(&agx));
    }

    fn store_sharpen(&mut self, params: &SharpParamsIn, roi: f32, iscale: f32) {
        (self.sharp, self.kernel) = sharpen_gpu_params(params, roi, iscale);
        self.keys[0] = mix(&[params.radius.to_bits(), params.amount.to_bits(), params.threshold.to_bits(), roi.to_bits(), iscale.to_bits()]);
    }

    pub(super) fn cbr_pipeline(&self) -> &super::LazyPipeline {
        if self.cbr_gpu.formula == lx_op_colorbalancergb::SaturationFormula::JzAzBz as u32 {
            &self.cbr_jz.pipeline
        } else {
            &self.cbr.pipeline
        }
    }

    fn store_cbr(&mut self, params: &CbrParamsIn, profile: &CbrProfile, controls: lx_vibrance::Controls) {
        let committed = cbr_commit(params, profile);
        self.cbr_gpu = run::pack_cbr(&committed, profile);
        self.cbr_gpu.own_vibrance = controls.vibrance;
        self.cbr_gpu.own_saturation = controls.saturation;
        self.cbr_table.clear();
        self.cbr_table.extend_from_slice(&committed.gamut_lut);
        self.cbr_table.resize(512, 0.0);
        self.keys[2] = mix(&[run::mix_params_cbr(params, profile) as u32, controls.vibrance.to_bits(), controls.saturation.to_bits()]);
    }

    fn store_rgb(&mut self, params: &RgbParamsIn, profile: &RgbProfile) {
        let curves = commit_curves(params);
        self.rgb_table.clear();
        for curve in &curves {
            self.rgb_table.extend_from_slice(&curve.table);
        }
        let y = run::profile_luma(profile);
        self.rgb_gpu = RgbGpu {
            width: 0, height: 0, stride: 0,
            autoscale: params.curve_autoscale as u32,
            preserve: params.preserve_colors as u32,
            pad0: 0,
            y0: y[0], y1: y[1], y2: y[2],
            exp0: curves[0].exp[0], exp1: curves[0].exp[1], exp2: curves[0].exp[2],
            exp3: curves[1].exp[0], exp4: curves[1].exp[1], exp5: curves[1].exp[2],
            exp6: curves[2].exp[0], exp7: curves[2].exp[1], exp8: curves[2].exp[2],
        };
        self.keys[3] = mix(&[
            params.curve_autoscale as u32,
            params.preserve_colors as u32,
            u32::from(params.compensate_middle_grey),
        ]);
    }

    fn store_base(&mut self, params: &BaseParamsIn, scale: f32, iscale: f32) {
        self.base_radius = (256.0 * scale / iscale).ceil() as u32;
        let data = base_commit(params);
        self.base_table.clear();
        self.base_table.extend_from_slice(data.table.as_ref());
        let y = lx_op_basecurve::rec2020_profile().y;
        self.base_gpu = BaseGpu {
            width: 0, height: 0, stride: 0,
            preserve: data.preserve_colors as u32,
            legacy: u32::from(data.preserve_colors == NORM_NONE),
            interpolate: 0,
            mul: 1.0,
            y0: y[0], y1: y[1], y2: y[2],
            e0: data.unbounded_coeffs[0],
            e1: data.unbounded_coeffs[1],
            e2: data.unbounded_coeffs[2],
        };
        let mut key = vec![data.preserve_colors as u32, data.exposure_fusion as u32,
            data.exposure_stops.to_bits(), data.exposure_bias.to_bits(), self.base_radius];
        key.extend(data.unbounded_coeffs.map(f32::to_bits));
        key.extend(data.table.iter().map(|v| v.to_bits()));
        self.keys[4] = mix(&key);
        self.multipliers.clear();
        if data.exposure_fusion != 0 {
            #[link(name = "ucrt")]
            unsafe extern "C" { fn exp2f(x: f32) -> f32; }
            let offset = (data.exposure_bias-1.0)*0.5*data.exposure_fusion as f32;
            self.multipliers.extend((0..=data.exposure_fusion).map(|e| unsafe { exp2f((offset+e as f32)*data.exposure_stops) }));
        }
    }

    pub(super) fn base_fusion_bytes(&self) -> u64 {
        self.fusion.as_ref().map_or(0, |f| f.workspace_bytes())
    }

    pub(super) fn release_base_fusion_workspace(&self) {
        if let Some(fusion) = &self.fusion { fusion.release_workspace(); }
    }

    pub(super) fn prepare_base_fusion(&mut self, device: &wgpu::Device) {
        if self.multipliers.is_empty() { self.fusion = None; }
        else if self.fusion.is_none() { self.fusion = Some(basecurve_fusion::Fusion::new(device)); }
    }

    pub(super) fn encode_base_fusion(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder,
        src: &wgpu::Buffer, dst: &wgpu::Buffer, width: u32, height: u32, stride: u32,
        start: Option<(&wgpu::QuerySet,u32)>, end: Option<(&wgpu::QuerySet,u32)>) -> bool {
        let Some(fusion) = &self.fusion else { return false; };
        let mut base = self.base_gpu;
        base.width=width; base.height=height; base.stride=stride;
        fusion.encode(device,encoder,src,dst,&self.base_lut,base,&self.multipliers,self.base_radius,start,end);
        true
    }

    fn store_agx(&mut self, params: &AgxParamsIn, pipe_work: &'static lx_op_agx::Profile) {
        let data = agx_commit(params);
        self.agx_gpu = run::pack_agx(&data, pipe_work);
        self.agx_precise = agx_needs_precise(&self.agx_gpu);
        self.keys[5] = mix(&[params.curve_gamma.to_bits(), params.look_slope.to_bits(), params.base_primaries as u32]);
    }

    fn store_ce(&mut self, params: &CeParamsIn, profile: &CeProfile, roi: f32) {
        self.store_ce_reference(params, profile, roi, false);
    }

    /// Set the filter sizes for a picture at this fraction of the committed scale.
    pub(super) fn scale_ce(&mut self, fraction: f32) {
        let Some((data, profile, roi)) = &self.ce_data else { return };
        let roi = roi * fraction;
        self.ce_gpu = run::pack_ce(data, profile, roi);
        self.ce_coef = run::pack_ce_coefs(data, roi);
        self.ce_sigma = run::ce_sigmas(data, roi);
        self.hue_sigma = data.chroma_size * (0.5 * roi);
        self.par_sigma = data.param_size * (0.5 * roi);
    }

    fn store_ce_reference(&mut self, params: &CeParamsIn, profile: &CeProfile, roi: f32, single_thread: bool) {
        let data = if single_thread {
            lx_op_colorequal::commit_single_thread_reference(params, Some(profile))
        } else {
            ce_commit(params, Some(profile))
        };
        let mut table = Vec::with_capacity(2048);
        table.extend_from_slice(&data.lut_saturation);
        table.extend_from_slice(&data.lut_hue);
        table.extend_from_slice(&data.lut_brightness);
        table.extend_from_slice(&data.gamut_lut);
        self.ce_table = table;
        self.ce_weight = native_lut::satweights(data.contrast);
        self.eps_pre = data.chroma_feathering;
        self.eps_guide = data.param_feathering;
        self.ce_data = Some((data, *profile, roi));
        self.scale_ce(1.);
        let mut parts = vec![
            params.threshold.to_bits(),
            params.smoothing_hue.to_bits(),
            params.contrast.to_bits(),
            params.white_level.to_bits(),
            params.chroma_size.to_bits(),
            params.param_size.to_bits(),
            params.use_filter as u32,
            params.hue_shift.to_bits(),
            roi.to_bits(),
            u32::from(single_thread),
        ];
        parts.extend(params.saturation.map(f32::to_bits));
        parts.extend(params.hue.map(f32::to_bits));
        parts.extend(params.brightness.map(f32::to_bits));
        self.keys[1] = mix(&parts);
    }
}

/// The f32 log2/pow path stays inside the sigmoid gate for ordinary curves.
/// Fallbacks, a gamma outside about [1, 3], a look power far from 1, or a
/// slope/saturation past 2 are the ranges P4-17 missed by more than 1e-5.
fn agx_needs_precise(g: &AgxGpu) -> bool {
    let gamma = g.curve_gamma;
    let power = g.look_power;
    let slope = if g.look_slope >= 0.0 { g.look_slope } else { -g.look_slope };
    let sat = if g.look_saturation >= 0.0 { g.look_saturation } else { -g.look_saturation };
    g.need_convex_toe != 0
        || g.need_concave_shoulder != 0
        || gamma < 1.0
        || gamma > 3.0
        || slope > 2.0
        || sat > 2.0
        || (g.look_tuned != 0 && (power < 0.5 || power > 2.0))
}

fn mix(parts: &[u32]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for bits in parts {
        h = h.wrapping_mul(0x9E37_79B1_85EB_CA87).wrapping_add(u64::from(*bits));
    }
    h
}

fn gmax(a: f32, b: f32) -> f32 { if a > b { a } else { b } }
fn gmin(a: f32, b: f32) -> f32 { if a < b { a } else { b } }

fn gaussian_kernel(rad: usize, sigma2: f32) -> Vec<f32> {
    let inv = 1.0 / (2.0 * sigma2);
    let mut kernel = vec![0.0f32; 2 * rad + 1];
    let mut weight = 0.0f32;
    for l in -(rad as i32)..=rad as i32 {
        let k = (((-l * l) as f32) * inv).exp();
        kernel[(l + rad as i32) as usize] = k;
        weight += k;
    }
    let invw = 1.0 / weight;
    for k in &mut kernel { *k *= invw; }
    kernel
}

pub(super) fn default_ce() -> CeParamsIn {
    CeParamsIn {
        threshold: 0.1,
        smoothing_hue: 1.0,
        contrast: 0.0,
        white_level: 1.0,
        chroma_size: 1.5,
        param_size: 1.0,
        use_filter: 1,
        saturation: [1.0; 8],
        hue: [0.0; 8],
        brightness: [1.0; 8],
        hue_shift: 0.0,
    }
}

impl SharpGpu {
    pub(super) fn for_extent(self, [width, height, stride]: [u32; 3]) -> Self {
        let mut sharp = self;
        sharp.width = width;
        sharp.height = height;
        sharp.stride = stride;
        sharp.end_bulk = width & !3;
        if self.copy_all == 0 && (width < 2 * sharp.rad + 1 || height < 2 * sharp.rad + 1) {
            sharp.copy_all = 1;
        }
        sharp
    }
}

pub(super) fn sharpen_gpu_params(params: &SharpParamsIn, roi: f32, iscale: f32) -> (SharpGpu, [f32; 25]) {
    let scaled = ((2.5 * params.radius) * roi) / iscale;
    let rad = if scaled.is_nan() || scaled <= 0.0 { 0 } else { (scaled.ceil() as u32).min(MAXR as u32) };
    let copy_all = u32::from(rad == 0);
    let sigma_radius = scaled;
    let r64 = sigma_radius as f64;
    let sigma2 = ((r64 * r64) * (1.0 / 6.25)) as f32;
    let mut kernel = [0.0f32; 25];
    if rad > 0 && sigma2 > 0.0 {
        let built = gaussian_kernel(rad as usize, sigma2);
        kernel[..built.len()].copy_from_slice(&built);
    }
    let params = SharpGpu {
        amount: params.amount,
        threshold: params.threshold,
        width: 0,
        height: 0,
        stride: 0,
        rad,
        wd: rad * 2 + 1,
        end_bulk: 0,
        copy_all,
        pad0: 0,
        pad1: 0,
        pad2: 0,
    };
    (params, kernel)
}
