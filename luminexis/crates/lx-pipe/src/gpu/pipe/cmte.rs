//! GPU twins for toneequal and channelmixerrgb.
//!
//! Channel mix matrices are the port's, uploaded once. Divisions that are
//! `divss` on the CPU are f64-rounded in the shader; the gamut power is the
//! precise entry only when the exponent is neither 0 nor 1. Toneequal uploads
//! the committed LUT. The guided box mean keeps the port's running sum. The
//! variance and EIGF blend use the oracle Intel reciprocal/root tables and
//! independently rounded operations. Full Bradford and adaptation Last are refused.

use super::{GpuPipe, bind_n, param_buffer};
use crate::gpu::GpuError;
use crate::gpu::layout;
use crate::gpu::plan::Stage;
use crate::gpu::pool::IMAGE;
use bytemuck::Zeroable;
use lx_op_channelmixerrgb::{
    Adaptation, BRADFORD_LMS_TO_XYZ, CAT16_LMS_TO_XYZ, CommitContext, D50_XY, INVERSE_SQRT_3,
    NORM_MIN, Params as CmParamsIn, Piece, Profiles, XYZ_TO_BRADFORD_LMS, XYZ_TO_CAT16_LMS,
    colormatrix_mul, colormatrix_transpose, commit_params as cm_commit, piece_at_process,
};
use lx_op_toneequal::{
    CONTRAST_FULCRUM, Data as TeData, LUT_LEN, LUT_RESOLUTION, MAX_EV, MIN_EV, MIN_FLOAT,
    Params as TeParamsIn, commit_params as te_commit, details, exp, exp2, method,
};
use std::{sync::OnceLock, time::Duration};

#[allow(dead_code)]
#[path = "../../../../../../ports/lx-op-filmicrgb/src/rcp_table.rs"]
mod rcp_table;
#[path = "../../../../../../ports/lx-op-filmicrgb/src/rsqrt_table.rs"]
mod rsqrt_table;

const CM_WGSL: &str = include_str!("../channelmixerrgb.wgsl");
const TE_WGSL: &str = include_str!("../toneequal.wgsl");
const CW_F64_WGSL: &str = include_str!("../cw_f64.wgsl");

fn precise_f64(device: &wgpu::Device) -> bool {
    device.features().contains(wgpu::Features::SHADER_F64)
        && device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS)
}

fn cm_wgsl(device: &wgpu::Device) -> String {
    if !precise_f64(device) {
        return CM_WGSL.to_string();
    }
    // Vulkan NoContraction supplies the rounding barrier. Keep the
    // residual-corrected f32 division and reserve f64 for general powers.
    let mut source = CM_WGSL.replace("\r\n", "\n")
        .replace("var<workgroup> ieee_round: array<atomic<u32>, 256>;", "")
        .replace(
            "let i = ieee_lane & 255u;\n    atomicStore(&ieee_round[i], bitcast<u32>(v));\n    return bitcast<f32>(atomicLoad(&ieee_round[i]));",
            "return v;",
        )
        .replace("fn hsqrt(x: f32) -> f32 { return ieee_sqrt(x); }", r#"
fn hsqrt(x: f32) -> f32 {
    if (!(x > 0.0)) { return x; }
    let y = sqrt(x);
    return fma(fma(-y, y, x), 0.5 / y, y);
}"#)
        .replace(
            "if (base > 0.0) { return df_pow_cw(base, expn); }",
            "if (base > 0.0) { return f32(exp_cw(f64c(expn) * ln_cw(f64c(base)))); }",
        );
    source.push('\n');
    source.push_str(CW_F64_WGSL);
    source
}

fn te_wgsl(device: &wgpu::Device) -> String {
    if !precise_f64(device) {
        return TE_WGSL.to_string();
    }
    let mut source = TE_WGSL
        .replace(
            "fn hdiv(a: f32, b: f32) -> f32 { return df_to_f32(df_div(df_from(a), df_from(b))); }",
            "fn hdiv(a: f32, b: f32) -> f32 { return f32(f64(a) / f64(b)); }",
        )
        .replace(
            "if (!packed) { return ieee_sqrt(x); }",
            "if (!packed) { return f32(sqrt(f64(x))); }",
        )
        .replace(
            "fn log2_f(x: f32) -> f32 {\n    return df_log2_cw(x);\n}",
            "fn log2_f(x: f32) -> f32 {\n    if (!(x > 0.0)) { return bitcast<f32>(0xff800000u); }\n    let bits = bitcast<u32>(x);\n    let exp = i32((bits >> 23u) & 0xffu) - 127;\n    let mant = bitcast<f32>((bits & 0x7fffffu) | 0x3f800000u);\n    let ln2 = f64(0.69314718055994530941723212145818);\n    return f32(ln_cw(f64(mant)) / ln2 + f64(exp));\n}",
        )
        .replace(
            "raw = ieee_mul(ieee_sqrt(sum), params.exposure_boost);",
            "raw = f32(sqrt(f64(sum))) * params.exposure_boost;",
        );
    source.push('\n');
    source.push_str(CW_F64_WGSL);
    source
}
const QUANT_TABLE_CAPACITY: usize = 4096;
const QUANT_TABLE_OFFSET: usize = 2 * LUT_LEN + 6144;
const TE_MAX_ITERATIONS: i32 = 20;
// Guided with quantization uses up to twelve passes per iteration, plus setup and apply.
const TE_SLOTS: usize = TE_MAX_ITERATIONS as usize * 12 + 4;
const D50_UV: [f32; 2] = [0.20915914598542354, 0.488075320769787];

// The CPU's first representable luminance in each LUT bin, including its
// log2f and rounding behaviour. The shader uses log2 only to seed the lookup.
fn tone_lut_edges() -> &'static [f32] {
    static EDGES: OnceLock<Vec<f32>> = OnceLock::new();
    EDGES.get_or_init(|| {
        let mut edges = vec![0.0];
        let mut lo = MIN_FLOAT.to_bits();
        for bin in 1..LUT_LEN {
            let mut hi = 1.0f32.to_bits();
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                let ev = lx_op_toneequal::log2(f32::from_bits(mid)).clamp(MIN_EV, MAX_EV);
                let scaled = (ev - MIN_EV) * LUT_RESOLUTION as f32;
                if (lx_op_toneequal::round_half_away(scaled) as usize) < bin {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            edges.push(f32::from_bits(lo));
        }
        edges
    })
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CmGpu {
    width: u32,
    height: u32,
    stride: u32,
    kind: u32,
    version: u32,
    clip: u32,
    grey: u32,
    precise: u32,
    gamut: f32,
    p: f32,
    floorv: f32,
    norm_min: f32,
    one_third: f32,
    sqrt3: f32,
    inv_sqrt3: f32,
    pad0: f32,
    ill0: f32,
    ill1: f32,
    ill2: f32,
    ill3: f32,
    sat0: f32,
    sat1: f32,
    sat2: f32,
    sat3: f32,
    lit0: f32,
    lit1: f32,
    lit2: f32,
    lit3: f32,
    gry0: f32,
    gry1: f32,
    gry2: f32,
    gry3: f32,
    d50_0: f32,
    d50_1: f32,
    d50_2: f32,
    d50_3: f32,
    uv0: f32,
    uv1: f32,
    xy0: f32,
    xy1: f32,
    mats: [f32; 96],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct TeGpu {
    op: u32,
    width: u32,
    height: u32,
    stride: u32,
    width_out: u32,
    height_out: u32,
    ch: u32,
    radius: u32,
    method: u32,
    blend: u32,
    flags: u32,
    lut_last: u32,
    exposure_boost: f32,
    fulcrum: f32,
    contrast: f32,
    feathering: f32,
    sampling: f32,
    quant_min: f32,
    quant_max: f32,
    min_float: f32,
    min_ev: f32,
    lut_res: f32,
    third_boost: f32,
    half_boost: f32,
    a0: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    b1: f32,
    b2: f32,
    coefp: f32,
    coefn: f32,
    gmin: f32,
    scale_x: f32,
    scale_y: f32,
    quant_reciprocal: f32,
    reference_team: u32,
}

struct TonePipes {
    layout: wgpu::BindGroupLayout,
    lum: super::LazyPipeline,
    apply: super::LazyPipeline,
    bilinear: super::LazyPipeline,
    pack: super::LazyPipeline,
    box_row: super::LazyPipeline,
    transpose: super::LazyPipeline,
    var_ab: super::LazyPipeline,
    blend: super::LazyPipeline,
    var_finish: super::LazyPipeline,
    gauss_col: super::LazyPipeline,
    gauss_row: super::LazyPipeline,
    mm_init: super::LazyPipeline,
    quant: super::LazyPipeline,
}

struct ToneJob {
    pipe: u8,
    group: wgpu::BindGroup,
    nx: u32,
    ny: u32,
}

struct CmState {
    gpu: CmGpu,
    precise: bool,
}

struct TeState {
    data: TeData,
    scale: f32,
    piece_extent: Option<u32>,
}

pub(super) struct ToneScratch {
    lum: wgpu::Buffer,
    aux: wgpu::Buffer,
    p: wgpu::Buffer,
    q: wgpu::Buffer,
    ab: wgpu::Buffer,
    s: wgpu::Buffer,
    plane: u64,
    wide: u64,
    filtered: bool,
}

use crate::raw_prefix::camera_look::Look;

struct CameraLook {
    layout: wgpu::BindGroupLayout,
    pipeline: super::LazyPipeline,
    params: wgpu::Buffer,
    values: Option<[f32;48]>,
    tables: Option<([u8;32], wgpu::Buffer)>,
}

pub(super) struct CmTe {
    look: CameraLook,
    cm_layout: wgpu::BindGroupLayout,
    cm_fast: super::LazyPipeline,
    cm_precise: super::LazyPipeline,
    cm_buf: wgpu::Buffer,
    tone: TonePipes,
    te_buf: Vec<wgpu::Buffer>,
    lut: wgpu::Buffer,
    /// Read-only placeholder. A read_write binding cannot alias it in one dispatch.
    dummy_ro: wgpu::Buffer,
    dummy_rw: wgpu::Buffer,
    dummy_dst: wgpu::Buffer,
    mm: wgpu::Buffer,
    pub aux: u64,
    cm: Option<CmState>,
    te: Option<TeState>,
    pub cm_live: bool,
    pub te_live: bool,
    jobs: Vec<ToneJob>,
}

const P_LUM: u8 = 0;
const P_APPLY: u8 = 1;
const P_BILINEAR: u8 = 2;
const P_PACK: u8 = 3;
const P_BOX: u8 = 4;
const P_TRANSPOSE: u8 = 5;
const P_VAR: u8 = 6;
const P_BLEND: u8 = 7;
const P_VFIN: u8 = 8;
const P_GCOL: u8 = 9;
const P_GROW: u8 = 10;
const P_MM: u8 = 11;
const P_QUANT: u8 = 12;

impl CmTe {
    pub(super) fn bayer_pipelines(&self) -> [&super::LazyPipeline; 3] {
        [&self.cm_fast, &self.cm_precise, &self.look.pipeline]
    }

    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue, cache: Option<&wgpu::PipelineCache>) -> Self {
        let cm_source = cm_wgsl(device);
        let te_source = te_wgsl(device);
        let (cm_layout, cm_pipes) = build_multi(
            device,
            "channelmixerrgb",
            &cm_source,
            &["cs", "cs_precise"],
            &[(0, true), (1, false), (2, true)],
            cache,
        );
        let (tone_layout, tone_pipes) = build_multi(
            device,
            "toneequal",
            &te_source,
            &[
                "lum",
                "apply",
                "bilinear",
                "pack",
                "box_row",
                "transpose",
                "var_ab",
                "blend",
                "var_finish",
                "gauss_col",
                "gauss_row",
                "mm_init",
                "quant",
            ],
            &[
                (0, true),
                (1, false),
                (2, false),
                (3, true),
                (4, true),
                (5, true),
                (6, false),
            ],
            cache,
        );
        let te_size = std::mem::size_of::<TeGpu>() as u64;
        let cm_size = std::mem::size_of::<CmGpu>() as u64;
        let lut_bytes =
            ((QUANT_TABLE_OFFSET + 2 * QUANT_TABLE_CAPACITY) * std::mem::size_of::<f32>()) as u64;
        let te_buf = (0..TE_SLOTS)
            .map(|_| param_buffer(device, "toneequal-params", te_size))
            .collect::<Vec<_>>();
        let cm_buf = param_buffer(device, "channelmixerrgb-params", cm_size);
        let lut = param_buffer(device, "toneequal-lut", lut_bytes);
        queue.write_buffer(
            &lut,
            (LUT_LEN * 4) as u64,
            bytemuck::cast_slice(tone_lut_edges()),
        );
        let mut estimates = Vec::with_capacity(6144);
        for i in 0..2048 {
            estimates.push(
                rcp_table::rcpss(f32::from_bits(0x3f800000 | (i << 12))).to_bits() & 0x7fffff,
            );
        }
        for exp in [127, 128] {
            for i in 0..2048 {
                let value = rsqrt_table::rsqrt(f32::from_bits((exp << 23) | (i << 12)));
                let shift = (127 + ((exp + 1) & 1) as i32 - exp as i32) / 2;
                estimates.push(value.to_bits().wrapping_sub((shift * 0x800000) as u32));
            }
        }
        queue.write_buffer(
            &lut,
            (2 * LUT_LEN * 4) as u64,
            bytemuck::cast_slice(&estimates),
        );
        let dummy_ro = param_buffer(device, "cmte-dummy-ro", 256);
        let dummy_rw = param_buffer(device, "cmte-dummy-rw", 256);
        let dummy_dst = param_buffer(device, "cmte-dummy-dst", 256);
        let mm = param_buffer(device, "toneequal-minmax", 64);
        let aux = te_size * TE_SLOTS as u64 + cm_size + lut_bytes + 256 * 3 + 64;
        let tone = TonePipes {
            layout: tone_layout,
            lum: tone_pipes[0].clone(),
            apply: tone_pipes[1].clone(),
            bilinear: tone_pipes[2].clone(),
            pack: tone_pipes[3].clone(),
            box_row: tone_pipes[4].clone(),
            transpose: tone_pipes[5].clone(),
            var_ab: tone_pipes[6].clone(),
            blend: tone_pipes[7].clone(),
            var_finish: tone_pipes[8].clone(),
            gauss_col: tone_pipes[9].clone(),
            gauss_row: tone_pipes[10].clone(),
            mm_init: tone_pipes[11].clone(),
            quant: tone_pipes[12].clone(),
        };
        let (layout, pipelines) = build_multi(device, "camera-look", include_str!("../camera_look.wgsl"),
            &["cs"], &[(0,false),(1,true),(2,true)], cache);
        Self {
            look: CameraLook {
                layout, pipeline: pipelines[0].clone(),
                params: param_buffer(device, "camera-look-params", 192),
                tables: None, values: None,
            },
            cm_layout,
            cm_fast: cm_pipes[0].clone(),
            cm_precise: cm_pipes[1].clone(),
            cm_buf,
            tone,
            te_buf,
            lut,
            dummy_ro,
            dummy_rw,
            dummy_dst,
            mm,
            aux,
            cm: None,
            te: None,
            cm_live: false,
            te_live: false,
            jobs: Vec::new(),
        }
    }
}

fn build_multi(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    entries: &[&str],
    bindings: &[(u32, bool)],
    cache: Option<&wgpu::PipelineCache>,
) -> (wgpu::BindGroupLayout, Vec<super::LazyPipeline>) {
    let layout_entries: Vec<wgpu::BindGroupLayoutEntry> = bindings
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
        entries: &layout_entries,
    });
    let pipes = entries.iter().map(|entry| {
        let device = device.clone();
        let layout = layout.clone();
        let label = label.to_owned();
        let source = source.to_owned();
        let entry = (*entry).to_owned();
        let bindings = bindings.to_vec();
        let cache = cache.cloned();
        super::LazyPipeline::new(move || {
            let (device, label, source, entry) = (&device, label.as_str(), source.as_str(), entry.as_str());
            let start = std::time::Instant::now();
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let module = if matches!(label, "toneequal" | "channelmixerrgb" | "camera-look")
                && !matches!(entry, "pack" | "mm_init")
                && device
                    .features()
                    .contains(wgpu::Features::SHADER_F64)
                && device
                    .features()
                    .contains(wgpu::Features::PASSTHROUGH_SHADERS)
            {
                // Gaussian only reads bounds after the atomic reduction pass.
                // Naga cannot emit bounds-checked atomic loads in SPIR-V.
                if matches!(entry, "gauss_col" | "gauss_row") {
                    let mut gauss_source = source
                        .replace("array<atomic<u32>>", "array<u32>")
                        .replace("atomicLoad(&mm[k * 2u])", "mm[k * 2u]")
                        .replace("atomicLoad(&mm[k * 2u + 1u])", "mm[k * 2u + 1u]")
                        .replace("atomicMin(&mm[k * 2u], bits);", "mm[k * 2u] = bits;")
                        .replace(
                            "atomicMax(&mm[k * 2u + 1u], bits);",
                            "mm[k * 2u + 1u] = bits;",
                        );
                    // These stores belong to the unreachable mm_init entry point.
                    for i in 0..8 {
                        let value = if i % 2 == 0 { "bits" } else { "0u" };
                        gauss_source = gauss_source.replace(
                            &format!("atomicStore(&mm[{i}], {value});"),
                            &format!("mm[{i}] = {value};"),
                        );
                    }
                    super::filmic::precise_shader(device, label, &gauss_source, entry, &bindings)
                } else {
                    super::filmic::precise_shader(device, label, source, entry, &bindings)
                }
            } else {
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                })
            };
            let shader = start.elapsed();
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: cache.as_ref(),
            });
            if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
                eprintln!("native compile {label}/{entry} shader={shader:?} pipeline={:?}", start.elapsed() - shader);
            }
            pipeline
        })
    }).collect();
    (layout, pipes)
}

fn refuse_adaptation(kind: Adaptation) -> Result<(), GpuError> {
    match kind {
        Adaptation::FullBradford => Err(GpuError::Message(
            "channelmixerrgb full Bradford is not ported (rcpps reciprocal)".into(),
        )),
        Adaptation::Last => Err(GpuError::Message(
            "channelmixerrgb adaptation Last is not ported".into(),
        )),
        _ => Ok(()),
    }
}

fn pack_cm(piece: &Piece, profiles: &Profiles, width: u32, height: u32, stride: u32) -> CmGpu {
    let kind = piece.adaptation;
    let (rgb_to_lms, mix_to_xyz) = match kind {
        Adaptation::LinearBradford | Adaptation::FullBradford => (
            colormatrix_mul(&XYZ_TO_BRADFORD_LMS, &profiles.rgb_to_xyz),
            colormatrix_mul(&BRADFORD_LMS_TO_XYZ, &piece.mix),
        ),
        Adaptation::Cat16 => (
            colormatrix_mul(&XYZ_TO_CAT16_LMS, &profiles.rgb_to_xyz),
            colormatrix_mul(&CAT16_LMS_TO_XYZ, &piece.mix),
        ),
        Adaptation::Xyz => (profiles.rgb_to_xyz, piece.mix),
        _ => (
            [[0.0; 4]; 4],
            colormatrix_mul(&profiles.rgb_to_xyz, &piece.mix),
        ),
    };
    let (basis_to, basis_from) = match kind {
        Adaptation::LinearBradford | Adaptation::FullBradford => {
            (XYZ_TO_BRADFORD_LMS, BRADFORD_LMS_TO_XYZ)
        }
        Adaptation::Cat16 => (XYZ_TO_CAT16_LMS, CAT16_LMS_TO_XYZ),
        _ => ([[0.0; 4]; 4], [[0.0; 4]; 4]),
    };
    let mats_m = [
        colormatrix_transpose(&profiles.rgb_to_xyz),
        colormatrix_transpose(&rgb_to_lms),
        colormatrix_transpose(&mix_to_xyz),
        colormatrix_transpose(&profiles.xyz_to_rgb),
        colormatrix_transpose(&basis_to),
        colormatrix_transpose(&basis_from),
    ];
    let mut mats = [0.0f32; 96];
    for (which, m) in mats_m.iter().enumerate() {
        for c in 0..4 {
            for r in 0..4 {
                mats[which * 16 + c * 4 + r] = m[c][r];
            }
        }
    }
    let d50 = match kind {
        Adaptation::LinearBradford | Adaptation::FullBradford => [0.996078, 1.020646, 0.818155],
        Adaptation::Cat16 => [0.994535, 1.000997, 0.833036],
        Adaptation::Xyz => [0.9642119944211994, 1.0, 0.8251882845188288],
        _ => [0.0; 3],
    };
    let precise = piece.gamut != 0.0 && piece.gamut != 1.0;
    CmGpu {
        width,
        height,
        stride,
        kind: kind as u32,
        version: piece.version as u32,
        clip: u32::from(piece.clip),
        grey: u32::from(piece.apply_grey),
        precise: u32::from(precise),
        gamut: piece.gamut,
        p: piece.p,
        floorv: if piece.clip {
            0.0
        } else {
            f32::from_bits(0xff7f_ffff)
        },
        norm_min: NORM_MIN,
        one_third: 1.0f32 / 3.0,
        sqrt3: 1.0 / INVERSE_SQRT_3,
        inv_sqrt3: INVERSE_SQRT_3,
        pad0: 0.0,
        ill0: piece.illuminant[0],
        ill1: piece.illuminant[1],
        ill2: piece.illuminant[2],
        ill3: piece.illuminant[3],
        sat0: piece.saturation[0],
        sat1: piece.saturation[1],
        sat2: piece.saturation[2],
        sat3: piece.saturation[3],
        lit0: piece.lightness[0],
        lit1: piece.lightness[1],
        lit2: piece.lightness[2],
        lit3: piece.lightness[3],
        gry0: piece.grey[0],
        gry1: piece.grey[1],
        gry2: piece.grey[2],
        gry3: piece.grey[3],
        d50_0: d50[0],
        d50_1: d50[1],
        d50_2: d50[2],
        d50_3: 0.0,
        uv0: D50_UV[0],
        uv1: D50_UV[1],
        xy0: D50_XY[0],
        xy1: D50_XY[1],
        mats,
    }
}

fn cm_key(piece: &Piece, profiles: &Profiles) -> u64 {
    let mut words = Vec::new();
    for b in piece.to_bytes().chunks(4) {
        words.push(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    }
    for m in [profiles.rgb_to_xyz, profiles.xyz_to_rgb] {
        for row in m {
            for v in row {
                words.push(v.to_bits());
            }
        }
    }
    mix_key(&words)
}

fn mix_key(parts: &[u32]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for bits in parts {
        h = h
            .wrapping_mul(0x9E37_79B1_85EB_CA87)
            .wrapping_add(u64::from(*bits));
    }
    h
}

fn gauss_zero(sigma: f32) -> [f32; 8] {
    let alpha = 1.695 / sigma;
    let ema = exp(-alpha);
    let ema2 = exp(-2.0 * alpha);
    let b1 = -2.0 * ema;
    let b2 = ema2;
    let k = ((1.0 - ema) * (1.0 - ema)) / (-((-2.0 * alpha) * ema) - ema2 + 1.0);
    let a0 = k;
    let a1 = k * ((alpha - 1.0) * ema);
    let a2 = k * ((alpha + 1.0) * ema);
    let a3 = (-k) * ema2;
    let den = b1 + (1.0 + b2);
    let coefp = (a0 + a1) / den;
    let coefn = (a2 + a3) / den;
    [a0, a1, a2, a3, b1, b2, coefp, coefn]
}

struct ToneGeom {
    width: u32,
    height: u32,
    stride: u32,
    radius: i32,
    #[allow(dead_code)]
    details: i32,
    method: i32,
    iterations: i32,
    feathering: f32,
    quantization: f32,
    exposure_boost: f32,
    contrast: f32,
    fulcrum: f32,
    blend: u32,
    filtered: bool,
    guided: bool,
    quant_table: Vec<f32>,
    reference_team: u32,
}

fn tone_geom_from(
    data: &TeData,
    width: u32,
    height: u32,
    stride: u32,
    scale: f32,
) -> Result<ToneGeom, GpuError> {
    tone_geom_for_reference(data, width, height, stride, scale, None)
}

fn tone_geom_for_reference(
    data: &TeData,
    width: u32,
    height: u32,
    stride: u32,
    scale: f32,
    piece_extent: Option<u32>,
) -> Result<ToneGeom, GpuError> {
    let max_size = piece_extent.unwrap_or(width.max(height)) as f32;
    let diameter = data.blending * max_size * scale;
    let radius = ((diameter - 1.0) / 2.0) as i32;
    let guided = matches!(data.details, details::GUIDED | details::AVG_GUIDED);
    let eigf = matches!(data.details, details::EIGF | details::AVG_EIGF);
    let filtered = guided || eigf;
    if filtered && !(1..=TE_MAX_ITERATIONS).contains(&data.iterations) {
        return Err(GpuError::Message(
            "toneequal filter iterations must be in 1..=20".into(),
        ));
    }
    if !(method::MEAN..=method::GEOMEAN).contains(&data.method) {
        return Err(GpuError::Message(
            "unsupported toneequal luminance method".into(),
        ));
    }
    if guided && (width < 4 || height < 4) {
        return Err(GpuError::Message(
            "toneequal guided filter needs at least 4 pixels".into(),
        ));
    }
    if eigf {
        let sigma = radius.max(0) as f32;
        let scaling = clampf(sigma, 1.0, 4.0);
        if (height as f32) < scaling || (width as f32) < scaling {
            return Err(GpuError::Message(
                "toneequal EIGF downsample is empty".into(),
            ));
        }
    }
    let buffered = matches!(data.details, details::GUIDED | details::EIGF);
    let (fulcrum, contrast) = if buffered {
        (CONTRAST_FULCRUM, data.contrast_boost)
    } else {
        (0.0, 1.0)
    };
    let blend = u32::from(matches!(
        data.details,
        details::AVG_GUIDED | details::AVG_EIGF
    ));
    Ok(ToneGeom {
        width,
        height,
        stride,
        radius,
        details: data.details,
        method: data.method,
        iterations: data.iterations,
        feathering: data.feathering,
        quantization: data.quantization,
        exposure_boost: data.exposure_boost,
        contrast,
        fulcrum,
        blend,
        filtered,
        guided,
        quant_table: quant_table(data.quantization),
        reference_team: if piece_extent.is_some() { 1 } else { 32 },
    })
}

fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    let t = if v < hi { v } else { hi };
    if t > lo { t } else { lo }
}

// CPU quantizer transition edges, including UCRT log2 rounding. Each pair is
// the first f32 input and its clipped exp2 output. Tiny sampling falls back
// to the arithmetic kernel to keep the table bounded.
fn quant_table(sampling: f32) -> Vec<f32> {
    if sampling < 0.01 || !sampling.is_finite() {
        return Vec::new();
    }
    let reciprocal = 1.0 / sampling;
    let mut table = vec![0.0, exp2(-14.0)];
    let mut lo = 1u32;
    for level in ((-14.0 * reciprocal).floor() as i32 + 1)..=((2.0 * reciprocal).ceil() as i32) {
        let mut hi = 0x7f7fffff;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if (lx_op_toneequal::log2(f32::from_bits(mid)) * reciprocal).floor() < level as f32 {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        table.extend([
            f32::from_bits(lo),
            exp2(level as f32 * sampling).clamp(exp2(-14.0), 4.0),
        ]);
    }
    table
}

fn te_base(g: &ToneGeom) -> TeGpu {
    let third = f32::from_bits(0x3eaa_aaab) * g.exposure_boost;
    TeGpu {
        op: g.quant_table.len() as u32 / 2,
        width: g.width,
        height: g.height,
        stride: g.stride,
        width_out: g.width,
        height_out: g.height,
        ch: 1,
        radius: g.radius.max(0) as u32,
        method: g.method as u32,
        blend: g.blend,
        flags: 0,
        lut_last: (LUT_LEN - 1) as u32,
        exposure_boost: g.exposure_boost,
        fulcrum: g.fulcrum,
        contrast: g.contrast,
        feathering: g.feathering,
        sampling: g.quantization,
        quant_min: exp2(-14.0),
        quant_max: 4.0,
        min_float: MIN_FLOAT,
        min_ev: MIN_EV,
        lut_res: 10_000.0,
        third_boost: third,
        half_boost: 0.5 * g.exposure_boost,
        a0: 0.0,
        a1: 0.0,
        a2: 0.0,
        a3: 0.0,
        b1: 0.0,
        b2: 0.0,
        coefp: 0.0,
        coefn: 0.0,
        gmin: 10_000_000.0,
        scale_x: 0.0,
        scale_y: 0.0,
        quant_reciprocal: 1.0 / g.quantization,
        reference_team: g.reference_team,
    }
}

impl GpuPipe {
    pub(in crate::gpu::pipe) fn tone_output(&self) -> Option<wgpu::Buffer> {
        if !self.cmte.te_live {
            return None;
        }
        self.images.as_ref().and_then(|images| images.tone.clone())
    }

    pub(in crate::gpu::pipe) fn cm_output(&self) -> Option<wgpu::Buffer> {
        if !self.cmte.cm_live {
            return None;
        }
        self.images
            .as_ref()
            .and_then(|images| images.channelmix.clone())
    }

    pub(in crate::gpu::pipe) fn pre_sharpen_source(&self) -> wgpu::Buffer {
        if let Some(buf) = self.cm_output() {
            return buf;
        }
        if let Some(buf) = self.colorin_output() {
            return buf;
        }
        if let Some(buf) = self.tone_output() {
            return buf;
        }
        self.images.as_ref().expect("frame").exposure.clone()
    }

    pub(in crate::gpu::pipe) fn colorin_source(&self) -> wgpu::Buffer {
        if let Some(buf) = self.tone_output() {
            return buf;
        }
        self.images.as_ref().expect("frame").exposure.clone()
    }

    pub fn set_channelmixerrgb(
        &mut self,
        params: &CmParamsIn,
        ctx: &CommitContext,
        profiles: &Profiles,
    ) -> Result<(), GpuError> {
        self.set_channelmixerrgb_look(params, ctx, profiles, None)
    }

    pub(crate) fn set_channelmixerrgb_look(
        &mut self, params: &CmParamsIn, ctx: &CommitContext, profiles: &Profiles, look: Option<&Look>,
    ) -> Result<(), GpuError> {
        self.require_f64("channelmixerrgb")?;
        refuse_adaptation(params.adaptation)?;
        let piece = cm_commit(params, ctx);
        let eff = piece_at_process(&piece, ctx);
        refuse_adaptation(eff.adaptation)?;
        let gpu = pack_cm(&eff, profiles, self.width, self.height, self.stride);
        let precise = gpu.precise != 0;
        let mut key = cm_key(&eff, profiles);
        self.cmte.look.values = None;
        if let Some(look) = look {
            let values = self.upload_camera_look(look)?;
            for byte in look.hash { key = (key ^ u64::from(byte)).wrapping_mul(0x100000001b3); }
            for value in values { key = (key ^ u64::from(value.to_bits())).wrapping_mul(0x100000001b3); }
            self.cmte.look.values = Some(values);
        }
        self.cmte.cm = Some(CmState { gpu, precise });
        if !self.cmte.cm_live {
            self.cmte.cm_live = true;
            self.plan.touch(Stage::ChannelMixerRgb);
        }
        self.plan.set_key(Stage::ChannelMixerRgb, key);
        Ok(())
    }

    fn upload_camera_look(&mut self, look: &Look) -> Result<[f32;48], GpuError> {
        let mut p = [0.;48];
        p[38] = if look.profile.is_some() || look.extra.is_some() { 1. } else { 0. };
        if let Some(matrix) = look.calibration {
            p[39..48].copy_from_slice(matrix.0.as_flattened());
            p[38] += 2.;
        }
        p[3] = look.gain;
        p[4] = look.weight;
        p[5..14].copy_from_slice(&look.input);
        p[14..23].copy_from_slice(&look.output);
        let mut data: [&[f32];4] = [&[];4];
        let profile = look.profile.as_deref();
        if let Some(t) = profile.and_then(|p| p.huesat.as_ref()) {
            p[23..27].copy_from_slice(&[t.hue_divs as f32,t.sat_divs as f32,t.val_divs as f32,t.encoding as f32]);
            data[0] = &t.data1;
            if let Some(second) = &t.data2 { data[1] = second; p[31] = 1.; }
        }
        if let Some(t) = profile.and_then(|p| p.look.as_ref()) {
            p[27..31].copy_from_slice(&[t.hue_divs as f32,t.sat_divs as f32,t.val_divs as f32,t.encoding as f32]);
            data[2] = &t.data;
        }
        if let Some((extra, amount)) = &look.extra && let Some(t) = extra.table() {
            p[32..36].copy_from_slice(&[t.hue_divs as f32,t.sat_divs as f32,t.val_divs as f32,t.encoding as f32]);
            p[36] = *amount;
            p[37] = data.iter().map(|s| s.len()).sum::<usize>() as f32;
            data[3] = &t.data;
        }
        if self.cmte.look.tables.as_ref().map(|t| t.0) != Some(look.hash) {
            let size = data.iter().map(|s| s.len() as u64 * 4).sum::<u64>().max(4);
            if size > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
                return Err(GpuError::Message("DCP exceeds storage binding limit".into()));
            }
            let buffer = param_buffer(&self.core.device, "camera-look-tables", size);
            let mut offset = 0;
            for slice in data {
                if !slice.is_empty() {
                    self.core.queue.write_buffer(&buffer, offset, bytemuck::cast_slice(slice));
                    offset += slice.len() as u64 * 4;
                }
            }
            self.cmte.look.tables = Some((look.hash,buffer));
        }
        Ok(p)
    }

    fn camera_look_group(&self, dst: &wgpu::Buffer, mut p: [f32;48], dims: [u32;3]) -> wgpu::BindGroup {
        let look = &self.cmte.look;
        p[..3].copy_from_slice(&dims.map(|v| v as f32));
        self.core.queue.write_buffer(&look.params, 0, bytemuck::cast_slice(&p));
        bind_n(&self.core.device, &look.layout, &[dst, &look.params, &look.tables.as_ref().unwrap().1])
    }

    pub fn set_toneequal(&mut self, params: &TeParamsIn, roi_scale: f32) -> Result<(), GpuError> {
        self.set_toneequal_reference(params, roi_scale, None)
    }

    pub(crate) fn set_toneequal_reference(
        &mut self,
        params: &TeParamsIn,
        roi_scale: f32,
        piece_extent: Option<u32>,
    ) -> Result<(), GpuError> {
        self.require_f64("toneequal")?;
        let data = te_commit(params);
        let bytes = params.to_bytes();
        let mut words = bytes
            .chunks_exact(4)
            .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
            .collect::<Vec<_>>();
        words.push(roi_scale.to_bits());
        words.push(piece_extent.unwrap_or(0));
        let key = mix_key(&words);
        self.cmte.te = Some(TeState {
            data,
            scale: roi_scale,
            piece_extent,
        });
        if !self.cmte.te_live {
            self.cmte.te_live = true;
            self.plan.touch(Stage::ToneEqual);
        }
        self.plan.set_key(Stage::ToneEqual, key);
        Ok(())
    }

    pub fn disable_toneequal(&mut self) {
        if self.cmte.te_live {
            self.cmte.te_live = false;
            self.cmte.te = None;
            self.plan.touch(Stage::ToneEqual);
        }
    }

    pub fn eval_channelmixerrgb(
        &mut self,
        rgba: &[f32],
        width: u32,
        height: u32,
        params: &CmParamsIn,
        ctx: &CommitContext,
        profiles: &Profiles,
    ) -> Result<Vec<f32>, GpuError> {
        self.require_f64("channelmixerrgb")?;
        refuse_adaptation(params.adaptation)?;
        let piece = cm_commit(params, ctx);
        let eff = piece_at_process(&piece, ctx);
        refuse_adaptation(eff.adaptation)?;
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        let gpu = pack_cm(&eff, profiles, width, height, stride);
        let precise = gpu.precise != 0;
        self.core
            .queue
            .write_buffer(&self.cmte.cm_buf, 0, bytemuck::bytes_of(&gpu));
        let pipe = if precise {
            &self.cmte.cm_precise
        } else {
            &self.cmte.cm_fast
        };
        let group = bind_n(
            &self.core.device,
            &self.cmte.cm_layout,
            &[&src, &dst, &self.cmte.cm_buf],
        );
        super::dispatch(&self.core, pipe, &group, width, height);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    pub fn eval_toneequal(
        &mut self,
        rgba: &[f32],
        width: u32,
        height: u32,
        params: &TeParamsIn,
        roi_scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        self.require_f64("toneequal")?;
        let data = te_commit(params);
        let stride_guess = layout::row_stride(width);
        let geom = tone_geom_from(&data, width, height, stride_guess, roi_scale)?;
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        self.core.queue.write_buffer(
            &self.cmte.lut,
            0,
            bytemuck::cast_slice(&data.correction_lut),
        );
        let scratch = self.alloc_named_scratch(&geom)?;
        let mut jobs = Vec::new();
        let built = self.build_tone(&geom, &src, &dst, &scratch, &mut jobs);
        if let Err(err) = built {
            drop(jobs);
            self.free_scratch(scratch);
            self.release_eval_pair(src, dst, bytes);
            return Err(err);
        }
        self.submit_tone(&jobs);
        drop(jobs);
        self.free_scratch(scratch);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    pub(in crate::gpu::pipe) fn prepare_cmte(&mut self, work: &[Stage]) -> Result<(), GpuError> {
        self.prepare_structure(work)?;
        self.cmte.jobs.clear();
        if let Some(old) = self.tone_scratch.take() {
            self.free_scratch(old);
        }
        if work.contains(&Stage::ToneEqual) && self.cmte.te_live {
            let state = self.cmte.te.as_ref().expect("toneequal state");
            let scale = state.scale;
            let piece_extent = state.piece_extent;
            let data = state.data.clone();
            self.core.queue.write_buffer(
                &self.cmte.lut,
                0,
                bytemuck::cast_slice(&data.correction_lut),
            );
            let geom = tone_geom_for_reference(&data, self.width, self.height, self.stride, scale, piece_extent)?;
            self.alloc_tone_out()?;
            let scratch = self.alloc_named_scratch(&geom)?;
            let src = self.images.as_ref().unwrap().exposure.clone();
            let dst = self.images.as_ref().unwrap().tone.clone().unwrap();
            let mut jobs = Vec::new();
            if let Err(err) = self.build_tone(&geom, &src, &dst, &scratch, &mut jobs) {
                drop(jobs);
                self.free_scratch(scratch);
                return Err(err);
            }
            self.cmte.jobs = jobs;
            self.tone_scratch = Some(scratch);
        }
        if work.contains(&Stage::ChannelMixerRgb) && self.cmte.cm_live {
            self.alloc_cm_out()?;
        }
        Ok(())
    }

    pub(in crate::gpu::pipe) fn finish_cmte(&mut self) {
        self.finish_structure();
        self.cmte.jobs.clear();
        if let Some(scratch) = self.tone_scratch.take() {
            self.free_scratch(scratch);
        }
    }

    pub(in crate::gpu::pipe) fn encode_toneequal(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        if !self.cmte.te_live || self.cmte.jobs.is_empty() {
            self.stamp_noop(encoder, begin, end);
            return;
        }
        self.record_tone(encoder, &self.cmte.jobs, begin, end);
    }

    pub(in crate::gpu::pipe) fn encode_channelmixerrgb(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let Some(state) = &self.cmte.cm else {
            self.stamp_noop(encoder, begin, end);
            return;
        };
        if !self.cmte.cm_live {
            self.stamp_noop(encoder, begin, end);
            return;
        }
        let mut gpu = state.gpu;
        gpu.width = self.width;
        gpu.height = self.height;
        gpu.stride = self.stride;
        self.core
            .queue
            .write_buffer(&self.cmte.cm_buf, 0, bytemuck::bytes_of(&gpu));
        let src = self.cm_source();
        let dst = self
            .images
            .as_ref()
            .expect("frame")
            .channelmix
            .clone()
            .expect("channelmix output");
        let pipe = if state.precise {
            &self.cmte.cm_precise
        } else {
            &self.cmte.cm_fast
        };
        let group = bind_n(
            &self.core.device,
            &self.cmte.cm_layout,
            &[&src, &dst, &self.cmte.cm_buf],
        );
        self.record(
            encoder,
            pipe,
            &group,
            self.width.div_ceil(16),
            self.height.div_ceil(16),
            begin,
            if self.cmte.look.values.is_some() { None } else { end },
        );
        if let Some(p) = self.cmte.look.values {
            let group = self.camera_look_group(&dst, p, [self.width,self.height,self.stride]);
            self.record(encoder, &self.cmte.look.pipeline, &group,
                self.width.div_ceil(16), self.height.div_ceil(16), None, end);
        }
    }

    fn cm_source(&self) -> wgpu::Buffer {
        if let Some(buf) = self.colorin_output() {
            return buf;
        }
        if let Some(buf) = self.tone_output() {
            return buf;
        }
        self.images.as_ref().expect("frame").exposure.clone()
    }

    fn alloc_tone_out(&mut self) -> Result<(), GpuError> {
        if self
            .images
            .as_ref()
            .ok_or_else(|| GpuError::Message("no frame".into()))?
            .tone
            .is_some()
        {
            return Ok(());
        }
        let bytes = self.images.as_ref().unwrap().f32_bytes;
        let buf = self.pooled("toneequal-out", bytes);
        self.images.as_mut().unwrap().tone = Some(buf);
        Ok(())
    }

    pub(super) fn alloc_cm_out(&mut self) -> Result<(), GpuError> {
        if self
            .images
            .as_ref()
            .ok_or_else(|| GpuError::Message("no frame".into()))?
            .channelmix
            .is_some()
        {
            return Ok(());
        }
        let bytes = self.images.as_ref().unwrap().f32_bytes;
        let buf = self.pooled("channelmixerrgb-out", bytes);
        self.images.as_mut().unwrap().channelmix = Some(buf);
        Ok(())
    }

    fn alloc_named_scratch(&mut self, geom: &ToneGeom) -> Result<ToneScratch, GpuError> {
        let plane = u64::from(geom.width) * u64::from(geom.height) * 4;
        let wide = plane * 4;
        let lum = self.pooled("tone-lum", plane.max(16));
        if !geom.filtered {
            let dummy = self.cmte.dummy_ro.clone();
            return Ok(ToneScratch {
                aux: dummy.clone(),
                p: dummy.clone(),
                q: dummy.clone(),
                ab: dummy.clone(),
                s: dummy,
                lum,
                plane,
                wide: 0,
                filtered: false,
            });
        }
        Ok(ToneScratch {
            lum,
            aux: self.pooled("tone-aux", plane.max(16)),
            p: self.pooled("tone-p", wide.max(16)),
            q: self.pooled("tone-q", wide.max(16)),
            ab: self.pooled("tone-ab", wide.max(16)),
            s: self.pooled("tone-s", wide.max(16)),
            plane,
            wide,
            filtered: true,
        })
    }

    fn free_scratch(&mut self, scratch: ToneScratch) {
        self.pool.recycle(scratch.lum, scratch.plane.max(16), IMAGE);
        if scratch.filtered {
            self.pool.recycle(scratch.aux, scratch.plane.max(16), IMAGE);
            self.pool.recycle(scratch.p, scratch.wide.max(16), IMAGE);
            self.pool.recycle(scratch.q, scratch.wide.max(16), IMAGE);
            self.pool.recycle(scratch.ab, scratch.wide.max(16), IMAGE);
            self.pool.recycle(scratch.s, scratch.wide.max(16), IMAGE);
        }
    }

    fn build_tone(
        &self,
        geom: &ToneGeom,
        rgba_src: &wgpu::Buffer,
        rgba_dst: &wgpu::Buffer,
        scratch: &ToneScratch,
        jobs: &mut Vec<ToneJob>,
    ) -> Result<(), GpuError> {
        let quant = &geom.quant_table;
        if !quant.is_empty() {
            self.core.queue.write_buffer(
                &self.cmte.lut,
                (QUANT_TABLE_OFFSET * 4) as u64,
                bytemuck::cast_slice(quant),
            );
        }
        let mut slot = 0usize;
        let mut base = te_base(geom);
        base.ch = 1;
        self.push(
            jobs,
            &mut slot,
            P_LUM,
            base,
            rgba_src,
            &scratch.lum,
            &self.cmte.dummy_rw,
            &self.cmte.dummy_ro,
            geom.width.div_ceil(16),
            geom.height.div_ceil(16),
        )?;
        if geom.filtered {
            if geom.guided {
                self.plan_guided(geom, scratch, jobs, &mut slot)?;
            } else {
                self.plan_eigf(geom, scratch, jobs, &mut slot)?;
            }
        }
        self.push(
            jobs,
            &mut slot,
            P_APPLY,
            base,
            rgba_src,
            rgba_dst,
            &self.cmte.dummy_rw,
            &scratch.lum,
            geom.width.div_ceil(16),
            geom.height.div_ceil(16),
        )?;
        Ok(())
    }

    fn plan_guided(
        &self,
        geom: &ToneGeom,
        scratch: &ToneScratch,
        jobs: &mut Vec<ToneJob>,
        slot: &mut usize,
    ) -> Result<(), GpuError> {
        let ds_w = (geom.width as f32 / 4.0) as u32;
        let ds_h = (geom.height as f32 / 4.0) as u32;
        let ds_radius = if geom.radius < 4 {
            1u32
        } else {
            (geom.radius.max(0) as u32) / 4
        };
        self.resample(
            jobs,
            slot,
            &scratch.lum,
            &scratch.aux,
            geom.width,
            geom.height,
            ds_w,
            ds_h,
            1,
        )?;
        let iters = geom.iterations.max(1);
        for i in 0..iters {
            if geom.quantization != 0.0 {
                let mut q = te_base(geom);
                q.width = ds_w;
                q.height = ds_h;
                q.ch = 1;
                self.push(
                    jobs,
                    slot,
                    P_QUANT,
                    q,
                    &scratch.aux,
                    &scratch.q,
                    &self.cmte.dummy_rw,
                    &self.cmte.dummy_ro,
                    ds_w.div_ceil(16),
                    ds_h.div_ceil(16),
                )?;
            }
            let (guide, image) = if geom.quantization != 0.0 {
                (&scratch.q, &scratch.aux)
            } else {
                (&scratch.aux, &scratch.aux)
            };
            let mut pack = te_base(geom);
            pack.width = ds_w;
            pack.height = ds_h;
            pack.ch = 4;
            self.push(
                jobs,
                slot,
                P_PACK,
                pack,
                guide,
                &scratch.p,
                &self.cmte.dummy_rw,
                image,
                ds_w.div_ceil(16),
                ds_h.div_ceil(16),
            )?;
            self.box_mean(
                jobs, slot, &scratch.p, &scratch.q, &scratch.s, ds_w, ds_h, 4, ds_radius,
            )?;
            let mut var = te_base(geom);
            var.width = ds_w;
            var.height = ds_h;
            var.flags = 0;
            self.push(
                jobs,
                slot,
                P_VAR,
                var,
                &scratch.p,
                &scratch.ab,
                &self.cmte.dummy_rw,
                &self.cmte.dummy_ro,
                ds_w.div_ceil(16),
                ds_h.div_ceil(16),
            )?;
            self.box_mean(
                jobs,
                slot,
                &scratch.ab,
                &scratch.q,
                &scratch.s,
                ds_w,
                ds_h,
                2,
                ds_radius,
            )?;
            if i + 1 != iters {
                let mut blend = te_base(geom);
                blend.width = ds_w;
                blend.height = ds_h;
                blend.blend = 0;
                blend.flags = 0;
                self.push(
                    jobs,
                    slot,
                    P_BLEND,
                    blend,
                    &scratch.ab,
                    &scratch.aux,
                    &self.cmte.dummy_rw,
                    &self.cmte.dummy_ro,
                    ds_w.div_ceil(16),
                    ds_h.div_ceil(16),
                )?;
            }
        }
        self.resample(
            jobs,
            slot,
            &scratch.ab,
            &scratch.p,
            ds_w,
            ds_h,
            geom.width,
            geom.height,
            2,
        )?;
        let mut blend = te_base(geom);
        blend.flags = 0;
        self.push(
            jobs,
            slot,
            P_BLEND,
            blend,
            &scratch.p,
            &scratch.lum,
            &self.cmte.dummy_rw,
            &self.cmte.dummy_ro,
            geom.width.div_ceil(16),
            geom.height.div_ceil(16),
        )?;
        Ok(())
    }

    fn plan_eigf(
        &self,
        geom: &ToneGeom,
        scratch: &ToneScratch,
        jobs: &mut Vec<ToneJob>,
        slot: &mut usize,
    ) -> Result<(), GpuError> {
        let sigma = geom.radius.max(0) as f32;
        let scaling = clampf(sigma, 1.0, 4.0);
        let ds_sigma = (sigma / scaling).max(1.0);
        let ds_w = (geom.width as f32 / scaling) as u32;
        let ds_h = (geom.height as f32 / scaling) as u32;
        if ds_w == 0 || ds_h == 0 {
            return Err(GpuError::Message(
                "toneequal EIGF downsample is empty".into(),
            ));
        }
        let coeffs = gauss_zero(ds_sigma);
        let iters = geom.iterations.max(1);
        let masked = geom.quantization != 0.0;
        let channels = if masked { 4 } else { 2 };
        for i in 0..iters {
            self.resample(
                jobs,
                slot,
                &scratch.lum,
                &scratch.aux,
                geom.width,
                geom.height,
                ds_w,
                ds_h,
                1,
            )?;
            if masked {
                self.push(
                    jobs,
                    slot,
                    P_QUANT,
                    te_base(geom),
                    &scratch.lum,
                    &scratch.s,
                    &self.cmte.dummy_rw,
                    &self.cmte.dummy_ro,
                    geom.width.div_ceil(16),
                    geom.height.div_ceil(16),
                )?;
                self.resample(
                    jobs,
                    slot,
                    &scratch.s,
                    &scratch.q,
                    geom.width,
                    geom.height,
                    ds_w,
                    ds_h,
                    1,
                )?;
            }
            let init = te_base(geom);
            self.push(
                jobs,
                slot,
                P_MM,
                init,
                &self.cmte.dummy_ro,
                &self.cmte.dummy_dst,
                &self.cmte.dummy_rw,
                &self.cmte.dummy_ro,
                1,
                1,
            )?;
            let mut pack = te_base(geom);
            pack.width = ds_w;
            pack.height = ds_h;
            pack.ch = channels;
            pack.flags = 1;
            let guide = if masked { &scratch.q } else { &scratch.aux };
            self.push(
                jobs,
                slot,
                P_PACK,
                pack,
                guide,
                &scratch.p,
                &self.cmte.dummy_rw,
                &scratch.aux,
                ds_w.div_ceil(16),
                ds_h.div_ceil(16),
            )?;
            let mut g = te_base(geom);
            g.width = ds_w;
            g.height = ds_h;
            g.ch = channels;
            g.a0 = coeffs[0];
            g.a1 = coeffs[1];
            g.a2 = coeffs[2];
            g.a3 = coeffs[3];
            g.b1 = coeffs[4];
            g.b2 = coeffs[5];
            g.coefp = coeffs[6];
            g.coefn = coeffs[7];
            self.push(
                jobs,
                slot,
                P_GCOL,
                g,
                &scratch.p,
                &scratch.q,
                &self.cmte.dummy_rw,
                &self.cmte.dummy_ro,
                ds_w.div_ceil(64),
                1,
            )?;
            self.push(
                jobs,
                slot,
                P_GROW,
                g,
                &scratch.q,
                &scratch.ab,
                &self.cmte.dummy_rw,
                &self.cmte.dummy_ro,
                ds_h.div_ceil(64),
                1,
            )?;
            let mut fin = te_base(geom);
            fin.width = ds_w;
            fin.height = ds_h;
            fin.ch = channels;
            self.push(
                jobs,
                slot,
                P_VFIN,
                fin,
                &self.cmte.dummy_ro,
                &scratch.ab,
                &self.cmte.dummy_rw,
                &self.cmte.dummy_ro,
                ds_w.div_ceil(16),
                ds_h.div_ceil(16),
            )?;
            self.resample(
                jobs,
                slot,
                &scratch.ab,
                &scratch.p,
                ds_w,
                ds_h,
                geom.width,
                geom.height,
                channels,
            )?;
            let mut blend = te_base(geom);
            blend.flags = 1;
            blend.ch = channels;
            blend.blend = if i + 1 == iters { geom.blend } else { 0 };
            let mask = if masked {
                &scratch.s
            } else {
                &self.cmte.dummy_ro
            };
            self.push(
                jobs,
                slot,
                P_BLEND,
                blend,
                &scratch.p,
                &scratch.lum,
                &self.cmte.dummy_rw,
                mask,
                geom.width.div_ceil(16),
                geom.height.div_ceil(16),
            )?;
        }
        Ok(())
    }

    fn resample(
        &self,
        jobs: &mut Vec<ToneJob>,
        slot: &mut usize,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        sw: u32,
        sh: u32,
        dw: u32,
        dh: u32,
        ch: u32,
    ) -> Result<(), GpuError> {
        let mut p = TeGpu::zeroed();
        p.width = sw;
        p.height = sh;
        p.width_out = dw;
        p.height_out = dh;
        p.ch = ch;
        p.min_float = MIN_FLOAT;
        p.min_ev = MIN_EV;
        p.lut_res = 10_000.0;
        p.lut_last = (LUT_LEN - 1) as u32;
        p.gmin = 10_000_000.0;
        p.scale_x = sw as f32 * (1.0 / dw as f32);
        p.scale_y = sh as f32 * (1.0 / dh as f32);
        self.push(
            jobs,
            slot,
            P_BILINEAR,
            p,
            src,
            dst,
            &self.cmte.dummy_rw,
            &self.cmte.dummy_ro,
            dw.div_ceil(16),
            dh.div_ceil(16),
        )
    }

    fn box_mean(
        &self,
        jobs: &mut Vec<ToneJob>,
        slot: &mut usize,
        src: &wgpu::Buffer,
        ping: &wgpu::Buffer,
        scratch: &wgpu::Buffer,
        width: u32,
        height: u32,
        ch: u32,
        radius: u32,
    ) -> Result<(), GpuError> {
        let mut p = TeGpu::zeroed();
        p.width = width;
        p.height = height;
        p.ch = ch;
        p.radius = radius;
        self.push(
            jobs,
            slot,
            P_BOX,
            p,
            src,
            ping,
            scratch,
            &self.cmte.dummy_ro,
            height.div_ceil(64),
            1,
        )?;
        self.push(
            jobs,
            slot,
            P_TRANSPOSE,
            p,
            ping,
            src,
            &self.cmte.dummy_rw,
            &self.cmte.dummy_ro,
            width.div_ceil(16),
            height.div_ceil(16),
        )?;
        let mut swapped = p;
        swapped.width = height;
        swapped.height = width;
        self.push(
            jobs,
            slot,
            P_BOX,
            swapped,
            src,
            ping,
            scratch,
            &self.cmte.dummy_ro,
            width.div_ceil(64),
            1,
        )?;
        self.push(
            jobs,
            slot,
            P_TRANSPOSE,
            swapped,
            ping,
            src,
            &self.cmte.dummy_rw,
            &self.cmte.dummy_ro,
            height.div_ceil(16),
            width.div_ceil(16),
        )?;
        Ok(())
    }

    fn push(
        &self,
        jobs: &mut Vec<ToneJob>,
        slot: &mut usize,
        pipe: u8,
        params: TeGpu,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        scratch: &wgpu::Buffer,
        extra: &wgpu::Buffer,
        nx: u32,
        ny: u32,
    ) -> Result<(), GpuError> {
        if *slot >= self.cmte.te_buf.len() {
            return Err(GpuError::Message(
                "toneequal dispatch exceeded the parameter slots".into(),
            ));
        }
        let buf = &self.cmte.te_buf[*slot];
        self.core
            .queue
            .write_buffer(buf, 0, bytemuck::bytes_of(&params));
        let group = bind_n(
            &self.core.device,
            &self.cmte.tone.layout,
            &[src, dst, scratch, extra, buf, &self.cmte.lut, &self.cmte.mm],
        );
        jobs.push(ToneJob {
            pipe,
            group,
            nx: nx.max(1),
            ny: ny.max(1),
        });
        *slot += 1;
        Ok(())
    }

    fn submit_tone(&self, jobs: &[ToneJob]) {
        let mut encoder =
            self.core
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("toneequal eval"),
                });
        self.record_tone(&mut encoder, jobs, None, None);
        self.core.queue.submit([encoder.finish()]);
        self.core.wait();
    }

    fn record_tone(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        jobs: &[ToneJob],
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let timestamp_writes = self
            .timestamps
            .as_ref()
            .filter(|_| begin.is_some() || end.is_some())
            .map(|ts| wgpu::ComputePassTimestampWrites {
                query_set: &ts.set,
                beginning_of_pass_write_index: begin,
                end_of_pass_write_index: end,
            });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("toneequal"),
            timestamp_writes,
        });
        for job in jobs {
            pass.set_pipeline(self.tone_pipe(job.pipe));
            pass.set_bind_group(0, &job.group, &[]);
            pass.dispatch_workgroups(job.nx, job.ny, 1);
        }
    }

    fn tone_pipe(&self, id: u8) -> &wgpu::ComputePipeline {
        let t = &self.cmte.tone;
        match id {
            P_LUM => &t.lum,
            P_APPLY => &t.apply,
            P_BILINEAR => &t.bilinear,
            P_PACK => &t.pack,
            P_BOX => &t.box_row,
            P_TRANSPOSE => &t.transpose,
            P_VAR => &t.var_ab,
            P_BLEND => &t.blend,
            P_VFIN => &t.var_finish,
            P_GCOL => &t.gauss_col,
            P_GROW => &t.gauss_row,
            P_MM => &t.mm_init,
            _ => &t.quant,
        }
    }

    /// Device time for one channelmixerrgb dispatch. The upload happens once
    /// and is not included. Nothing is read back.
    pub fn bench_channelmixerrgb(
        &mut self,
        rgba: &[f32],
        width: u32,
        height: u32,
        params: &CmParamsIn,
        ctx: &CommitContext,
        profiles: &Profiles,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        self.require_f64("channelmixerrgb")?;
        refuse_adaptation(params.adaptation)?;
        let piece = cm_commit(params, ctx);
        let eff = piece_at_process(&piece, ctx);
        refuse_adaptation(eff.adaptation)?;
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        let gpu = pack_cm(&eff, profiles, width, height, stride);
        let precise = gpu.precise != 0;
        self.core
            .queue
            .write_buffer(&self.cmte.cm_buf, 0, bytemuck::bytes_of(&gpu));
        let pipe = if precise {
            self.cmte.cm_precise.clone()
        } else {
            self.cmte.cm_fast.clone()
        };
        let group = bind_n(
            &self.core.device,
            &self.cmte.cm_layout,
            &[&src, &dst, &self.cmte.cm_buf],
        );
        let times = self.repeat(repeats, |this, encoder| {
            this.record(
                encoder,
                &pipe,
                &group,
                width.div_ceil(16),
                height.div_ceil(16),
                Some(0),
                Some(1),
            );
        });
        self.release_eval_pair(src, dst, bytes);
        Ok(times)
    }

    /// Device time for the whole multi-dispatch toneequal stage. The LUT
    /// upload and the job setup happen once and are not included.
    pub fn bench_toneequal(
        &mut self,
        rgba: &[f32],
        width: u32,
        height: u32,
        params: &TeParamsIn,
        roi_scale: f32,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        self.require_f64("toneequal")?;
        let data = te_commit(params);
        let stride_guess = layout::row_stride(width);
        let geom = tone_geom_from(&data, width, height, stride_guess, roi_scale)?;
        let (src, dst, bytes, _stride) = self.scratch_pair(rgba, width, height)?;
        self.core.queue.write_buffer(
            &self.cmte.lut,
            0,
            bytemuck::cast_slice(&data.correction_lut),
        );
        let scratch = self.alloc_named_scratch(&geom)?;
        let mut jobs = Vec::new();
        if let Err(err) = self.build_tone(&geom, &src, &dst, &scratch, &mut jobs) {
            drop(jobs);
            self.free_scratch(scratch);
            self.release_eval_pair(src, dst, bytes);
            return Err(err);
        }
        let times = self.repeat(repeats, |this, encoder| {
            this.record_tone(encoder, &jobs, Some(0), Some(1));
        });
        drop(jobs);
        self.free_scratch(scratch);
        self.release_eval_pair(src, dst, bytes);
        Ok(times)
    }

    fn release_eval_pair(&mut self, src: wgpu::Buffer, dst: wgpu::Buffer, bytes: u64) {
        if self.scratch_borrowed {
            self.scratch_borrowed = false;
            return;
        }
        self.pool.recycle(src, bytes, IMAGE);
        self.pool.recycle(dst, bytes, IMAGE);
    }
}

#[test]
fn calibration_gpu_preserves_neutrals() {
    let mut pipe = GpuPipe::new().unwrap();
    let mut look = crate::raw_prefix::camera_look::tests::fixture();
    look.profile = None;
    look.calibration = lx_op_sigmoid::primaries::Matrix::new(
        [-100,100,100,-100,-100,100], [[70,40,-10],[0,100,0],[-20,15,105]]);
    let input: Vec<f32> = (0..1031).flat_map(|i| {
        let v = i as f32 / 247.;
        [v,v,v,0.75]
    }).collect();
    let (src,dst,bytes,stride) = pipe.scratch_pair(&input,1031,1).unwrap();
    let params = pipe.upload_camera_look(&look).unwrap();
    let group = pipe.camera_look_group(&src,params,[1031,1,stride]);
    super::dispatch(&pipe.core,&pipe.cmte.look.pipeline,&group,1031,1);
    let actual = pipe.take_scratch(dst,src,bytes,1031,1,stride).unwrap();
    assert_eq!(input,actual);
}

#[test]
fn camera_look_gpu_matches_cpu() {
    use crate::raw_prefix::camera_look::tests::{fixture, pixels, compare};
    let mut pipe = GpuPipe::new().unwrap();
    let mut look = fixture();
    for weight in [0.31, 0.86] {
        look.weight = weight;
        let mut input = pixels(1031);
        let (src,dst,bytes,stride) = pipe.scratch_pair(&input,1031,1).unwrap();
        let params = pipe.upload_camera_look(&look).unwrap();
        let group = pipe.camera_look_group(&src,params,[1031,1,stride]);
        super::dispatch(&pipe.core,&pipe.cmte.look.pipeline,&group,1031,1);
        let actual = pipe.take_scratch(dst,src,bytes,1031,1,stride).unwrap();
        look.apply(&mut input);
        compare(&input,&actual);
    }
}
