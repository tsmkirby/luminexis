use crate::gpu::allocation::CheckedBuffer as _;
use super::{AgxGpu, CbrGpu, CeGpu, DimGpu};
use crate::gpu::pipe::GpuPipe;
use lx_op_agx::{base_profile_of, create_matrices, Data as AgxData, Profile as AgxProfile};
use lx_op_colorbalancergb::{Committed, Params as CbrParams, WorkProfile as CbrProfile};
use lx_op_colorequal::{Data as CeData, Profile as CeProfile};
use lx_op_rgbcurve::WorkProfile as RgbProfile;

const CAT_D50_TO_D65: [[f32; 4]; 4] = [
    [9.89466254e-01, -4.00304626e-02, 4.40530317e-02, 0.0],
    [-5.40518733e-03, 1.00666069e+00, -1.75551955e-03, 0.0],
    [-4.03920992e-04, 1.50768030e-02, 1.30210211e+00, 0.0],
    [0.0; 4],
];
const CAT_D65_TO_D50: [[f32; 4]; 4] = [
    [1.01085433e+00, 4.07086103e-02, -3.41445825e-02, 0.0],
    [5.42814201e-03, 9.93581926e-01, 1.15592039e-03, 0.0],
    [2.50722468e-04, -1.14918759e-02, 7.67964947e-01, 0.0],
    [0.0; 4],
];

pub(super) fn profile_luma(profile: &RgbProfile) -> [f32; 3] {
    [profile.matrix_in[1][0], profile.matrix_in[1][1], profile.matrix_in[1][2]]
}

pub(super) fn mix_params_cbr(params: &CbrParams, profile: &CbrProfile) -> u64 {
    super::mix(&[
        params.global_Y.to_bits(),
        params.saturation_global.to_bits(),
        params.saturation_formula as u32,
        profile.matrix_in[0][0].to_bits(),
    ])
}

pub(super) fn pack_cbr(d: &Committed, profile: &CbrProfile) -> CbrGpu {
    let (input_t, output_t) = lx_op_colorbalancergb::pipe_matrices(profile.matrix_in, profile.matrix_out);
    let hue = d.hue_angle;
    // With unity shadow/highlight multipliers and zero per-mask adjustments,
    // the alpha/beta complements sum to one and opacity cannot affect RGB.
    let use_opacity_masks = d.shadows != [1.0; 4]
        || d.highlights != [1.0; 4]
        || d.chroma != [0.0; 4]
        || d.saturation != [0.0; 4]
        || d.brilliance != [0.0; 4]
        || !d.mask_grey_fulcrum.is_finite()
        || d.mask_grey_fulcrum <= 0.0
        || !d.shadows_weight.is_finite()
        || !d.highlights_weight.is_finite();
    let l_white = lx_op_colorbalancergb::y_to_dt_ucs_l_star(d.white_fulcrum);
    CbrGpu {
        width: 0, height: 0, stride: 0,
        formula: d.saturation_formula as u32,
        g0: d.global[0], g1: d.global[1], g2: d.global[2], g3: d.global[3],
        s0: d.shadows[0], s1: d.shadows[1], s2: d.shadows[2], s3: d.shadows[3],
        h0: d.highlights[0], h1: d.highlights[1], h2: d.highlights[2], h3: d.highlights[3],
        m0: d.midtones[0], m1: d.midtones[1], m2: d.midtones[2], m3: d.midtones[3],
        c0: d.chroma[0], c1: d.chroma[1], c2: d.chroma[2], c3: d.chroma[3],
        sat0: d.saturation[0], sat1: d.saturation[1], sat2: d.saturation[2], sat3: d.saturation[3],
        b0: d.brilliance[0], b1: d.brilliance[1], b2: d.brilliance[2], b3: d.brilliance[3],
        chroma_global: d.chroma_global,
        saturation_global: d.saturation_global,
        brilliance_global: d.brilliance_global,
        vibrance: d.vibrance,
        contrast: d.contrast,
        midtones_y: d.midtones_y,
        white_fulcrum: d.white_fulcrum,
        grey_fulcrum: d.grey_fulcrum,
        shadows_weight: d.shadows_weight,
        highlights_weight: d.highlights_weight,
        midtones_weight: d.midtones_weight,
        mask_grey_fulcrum: d.mask_grey_fulcrum,
        hue_r00: hue.cos(),
        hue_r01: -hue.sin(),
        hue_r10: hue.sin(),
        hue_r11: hue.cos(),
        l_white,
        use_opacity_masks: u32::from(use_opacity_masks),
        own_vibrance: 0.0, own_saturation: 0.0,
        input_t: flatten(&input_t), output_t: flatten(&output_t),
        gamut_soft_floor: if d.saturation_formula == lx_op_colorbalancergb::SaturationFormula::DtUcs {
            gamut_soft_floor(&d.gamut_lut, l_white)
        } else {
            [0.0; 4]
        },
    }
}

pub(super) fn pack_agx(data: &AgxData, pipe_work: &'static AgxProfile) -> AgxGpu {
    let base = base_profile_of(data, pipe_work);
    let (rendering_to_xyz, pipe_to_base, base_to_rendering, rendering_to_pipe) =
        create_matrices(&data.primaries, pipe_work, base);
    let mut mats = [0.0f32; 64];
    pack_mat(&mut mats, 0, &rendering_to_xyz);
    pack_mat(&mut mats, 16, &pipe_to_base);
    pack_mat(&mut mats, 32, &base_to_rendering);
    pack_mat(&mut mats, 48, &rendering_to_pipe);
    let t = &data.tone_mapping;
    AgxGpu {
        black_relative_ev: t.black_relative_ev,
        inv_range_in_ev: 1.0 / t.range_in_ev,
        curve_gamma: t.curve_gamma,
        toe_transition_x: t.toe_transition_x,
        shoulder_transition_x: t.shoulder_transition_x,
        slope: t.slope,
        intercept: t.intercept,
        target_black: t.target_black,
        target_white: t.target_white,
        toe_scale: t.toe_scale,
        toe_power: t.toe_power,
        toe_transition_y: t.toe_transition_y,
        toe_fallback_coefficient: t.toe_fallback_coefficient,
        toe_fallback_power: t.toe_fallback_power,
        shoulder_scale: t.shoulder_scale,
        shoulder_power: t.shoulder_power,
        shoulder_transition_y: t.shoulder_transition_y,
        shoulder_fallback_coefficient: t.shoulder_fallback_coefficient,
        shoulder_fallback_power: t.shoulder_fallback_power,
        look_lift: t.look_lift,
        look_slope: t.look_slope,
        look_power: t.look_power,
        look_saturation: t.look_saturation,
        look_original_hue_mix_ratio: t.look_original_hue_mix_ratio,
        need_convex_toe: u32::from(t.need_convex_toe),
        need_concave_shoulder: u32::from(t.need_concave_shoulder),
        look_tuned: u32::from(t.look_tuned),
        restore_hue: u32::from(t.restore_hue),
        same_profile: u32::from(std::ptr::eq(pipe_work, base)),
        width: 0, height: 0, stride: 0,
        mats,
    }
}

pub(super) fn pack_ce(data: &CeData, profile: &CeProfile, roi: f32) -> CeGpu {
    let input = mat_mul(&CAT_D50_TO_D65, &profile.matrix_in);
    let output = mat_mul(&profile.matrix_out, &CAT_D65_TO_D50);
    let white = y_to_l(data.white_level);
    let sat_shift = data.threshold;
    let max_brightness_shift = 0.01 * data.max_brightness;
    let corr_shift = max_brightness_shift * super::gmin(5.0, data.param_size.sqrt());
    let bright_shift = sat_shift + corr_shift;
    let gradient_amp = (4.0 * data.max_brightness.sqrt()) * (roi * roi);
    CeGpu {
        width: 0, height: 0, stride: 0,
        // Full-grid moments can be written by the pixel producer.
        // A reduced grid must form products after interpolation.
        use_filter: if data.use_filter {
            1 | (u32::from(get_scaling(data.chroma_size * (0.5 * roi)) == 1.) << 1)
              | (u32::from(get_scaling(data.param_size * (0.5 * roi)) == 1.) << 2)
              | (u32::from(ce_sigmas(data, roi)[4] <= 0.05) << 3)
        } else { 0 },
        white, sat_shift, bright_shift, gradient_amp,
        input_m: flatten(&input),
        output_m: flatten(&output),
        gamut_soft_floor: gamut_soft_floor(&data.gamut_lut, white),
    }
}

pub(super) fn ce_sigmas(data: &CeData, roi: f32) -> [f32; 5] {
    let hue_sigma = data.chroma_size * (0.5 * roi);
    let par_sigma = data.param_size * (0.5 * roi);
    let sat_sigma = super::gmax(0.5, roi);
    let scharr_sigma = super::gmax(0.5, roi);
    let pre_scale = get_scaling(hue_sigma);
    let guide_scale = get_scaling(par_sigma);
    let pre_g = super::gmax(0.2, hue_sigma / pre_scale);
    let guide_g = super::gmax(0.2, par_sigma / guide_scale);
    [sat_sigma, pre_g, scharr_sigma, guide_g, 0.1 * guide_g]
}

pub(super) fn pack_ce_coefs(data: &CeData, roi: f32) -> [f32; 40] {
    let sigmas = ce_sigmas(data, roi);
    let mut out = [0.0f32; 40];
    for (index, sigma) in sigmas.iter().enumerate() {
        put_coef(&mut out, index, *sigma);
    }
    out
}

/// Samples of zero-state warmup before a chunk is bit-identical to the serial IIR.
/// `ema^n = exp(-1.695 * n / sigma)`, so `n = 16 * sigma` is about `exp(-27)`.
fn gauss_warmup(sigma: f32) -> u32 {
    let n = (16.0 * sigma.max(0.0)).ceil() as u32;
    n.saturating_add(4).max(8)
}

const GAUSS_CHUNK: u32 = 16;
/// Rows of the Gaussian intermediate. A multiple of [`GAUSS_CHUNK`] so each
/// band is the same recurrence as the full-height filter.
const GAUSS_BAND: u32 = 128;

pub(in crate::gpu::pipe) fn gauss_band_rows(sigma: f32) -> u32 {
    let warm = gauss_warmup(sigma).div_ceil(GAUSS_CHUNK) * GAUSS_CHUNK;
    GAUSS_BAND.max(warm)
}

pub(in crate::gpu::pipe) fn gauss_hold_rows(sigma: f32) -> u32 {
    gauss_warmup(sigma)
}

fn put_coef(out: &mut [f32; 40], index: usize, sigma: f32) {
    let c = super::super::super::native_lut::gauss_coeffs(sigma);
    out[index * 8..index * 8 + 8].copy_from_slice(&c);
}

/// Lower bound on the UCS gamut soft knee for four ranges of positive J.
fn gamut_soft_floor(lut: &[f32], white: f32) -> [f32; 4] {
    if !(1.0e-4..=2.1).contains(&white) || lut.iter().any(|v| !(1.0e-10..=10.0).contains(v)) {
        return [0.0; 4];
    }
    let lo = lut.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = lut.iter().copied().fold(0.0, f32::max);
    let white = f64::from(white);
    [0.25, 0.5, 1.0, 2.0].map(|j| {
        // For a fixed LUT value, C / (J * (1 + C^HK)) decreases with J
        // because C is proportional to J^L and L < 1. At a fixed J the
        // ratio has one maximum in C, so either LUT endpoint bounds it.
        let knee = |m2: f32| {
            let c = f64::from(15.932993652962535_f32) / white
                * ((j * white).powf(f64::from(0.6523997524738018_f32))
                    * f64::from(m2).powf(f64::from(0.6007557017508491_f32)));
            0.8 * c / (j * (1.0 + c.powf(f64::from(1.33654221029386_f32))))
        };
        // Leave margin for f32 LUT interpolation, powers, and products.
        (0.99 * knee(lo).min(knee(hi))) as f32
    })
}

fn y_to_l(y: f32) -> f32 {
    let y_hat = super::super::super::native_lut::powf_ucrt(y, 0.631651345306265);
    2.098883786377 * y_hat / (y_hat + 1.12426773749357)
}

fn flatten(m: &[[f32; 4]; 4]) -> [f32; 16] {
    let mut o = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 { o[r * 4 + c] = m[r][c]; }
    }
    o
}

fn pack_mat(dst: &mut [f32; 64], base: usize, m: &[[f32; 4]; 4]) {
    for k in 0..4 {
        for r in 0..4 { dst[base + k * 4 + r] = m[k][r]; }
    }
}

fn mat_mul(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut dst = [[0.0f32; 4]; 4];
    for k in 0..3 {
        for i in 0..4 {
            let mut sum = 0.0;
            for j in 0..3 { sum += a[k][j] * b[j][i]; }
            dst[k][i] = sum;
        }
    }
    dst
}

fn sanitise_agx_input(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        let lo = f32::from_bits(0xc974_2400);
        let hi = f32::from_bits(0x4974_2400);
        if x >= lo { if x <= hi { x } else { hi } } else { lo }
    }
}

fn get_scaling(sigma: f32) -> f32 {
    super::gmax(1.0, super::gmin(4.0, (sigma - 1.5).floor()))
}

fn ds_dim(n: u32, scaling: f32) -> u32 { (n as f32 / scaling) as i32 as u32 }

pub(in crate::gpu::pipe) fn bind_at(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, pairs: &[(u32, &wgpu::Buffer)]) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = pairs.iter().map(|(binding, buf)| wgpu::BindGroupEntry {
        binding: *binding,
        resource: buf.as_entire_binding(),
    }).collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
}

struct Job {
    kind: u8,
    group: wgpu::BindGroup,
    nx: u32,
    ny: u32,
}

const K_FRONT: u8 = 0;
const K_HSB: u8 = 1;
const K_FINISH: u8 = 2;
const K_COV_INIT: u8 = 3;
const K_SOLVE: u8 = 4;
const K_PRE: u8 = 5;
const K_GAPPLY: u8 = 6;
const K_BILINEAR: u8 = 7;
const K_GV: u8 = 8;
const K_GH: u8 = 9;
const K_GHOLD: u8 = 10;

impl GpuPipe {
    pub(in crate::gpu::pipe) fn encode_sharpen(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let exposure = self.pre_sharpen_source();
        let images = self.images.as_ref().expect("frame");
        let device = self.core.device.as_ref();
        let dst = images.sharpen.as_ref().expect("sharpen output");
        let temp = images.sharpen_temp.as_ref().expect("sharpen temp");
        // Native history is linear Rec.2020. CPU sharpen runs in Lab, so the
        // native graph converts around the same USM twin. The RGBA graph
        // already uploads Lab and keeps the original bindings.
        let native_lab = self.native_running;
        let (src, out, usm_begin, usm_end) = if native_lab {
            let lab = images.sharpen_lab.as_ref().expect("sharpen Lab");
            let lab_out = images.sharpen_lab_out.as_ref().expect("sharpen Lab output");
            self.record_lab_convert(encoder, &exposure, lab, 0, begin, None);
            (lab, lab_out, None, None)
        } else {
            (&exposure, dst, begin, end)
        };
        let gv = bind_at(device, &self.twins.sharp_v.layout, &[
            (0, src), (1, temp), (3, &self.twins.sharp_kernel), (4, &self.twins.sharp_params),
        ]);
        let gh = bind_at(device, &self.twins.sharp_h.layout, &[
            (0, src), (1, temp), (2, out), (3, &self.twins.sharp_kernel), (4, &self.twins.sharp_params),
        ]);
        let nx = self.width.div_ceil(16);
        let ny = self.height.div_ceil(16);
        self.record(encoder, &self.twins.sharp_v.pipeline, &gv, nx, ny, usm_begin, None);
        self.record(encoder, &self.twins.sharp_h.pipeline, &gh, nx, ny, None, usm_end);
        if native_lab {
            self.record_lab_convert(encoder, out, dst, 1, None, end);
        }
    }

    pub(in crate::gpu::pipe) fn encode_colorequal(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let mut jobs = Vec::new();
        self.plan_colorequal(&mut jobs);
        let n = jobs.len();
        for (i, job) in jobs.iter().enumerate() {
            let b = if i == 0 { begin } else { None };
            let e = if i + 1 == n { end } else { None };
            let pipeline = self.kind_pipeline(job.kind);
            self.record(encoder, pipeline, &job.group, job.nx, job.ny, b, e);
        }
    }

    /// Replace the three node curves and their brightness-dependent constants
    /// between candidates within one command buffer. The profile/gamut and
    /// spatial filters were committed once by the analysis checkpoint.
    pub(in crate::gpu::pipe) fn upload_colorequal_candidate(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        params: &lx_op_colorequal::Params,
        profile: &CeProfile,
        roi: f32,
    ) {
        let data = lx_op_colorequal::commit_params(params, None);
        let mut packed = pack_ce(&data, profile, roi);
        packed.width = self.width;
        packed.height = self.height;
        packed.stride = self.stride;
        let tables = [data.lut_saturation, data.lut_hue, data.lut_brightness];
        for (destination, bytes) in [
            (&self.twins.ce_params, bytemuck::bytes_of(&packed)),
            (&self.twins.ce_luts, bytemuck::cast_slice(tables.as_flattened())),
        ] {
            let upload = self.core.device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("analysis colorequal candidate"),
                contents: bytes,
                usage: wgpu::BufferUsages::COPY_SRC,
            });
            encoder.copy_buffer_to_buffer(&upload, 0, destination, 0, upload.size());
        }
    }

    pub(in crate::gpu::pipe) fn plan_colorequal_batch(&self) -> impl Fn(&mut wgpu::CommandEncoder, bool) + '_ {
        let mut jobs = Vec::new();
        self.plan_colorequal(&mut jobs);
        let split = jobs.iter().position(|job| job.kind == K_HSB).expect("colorequal HSB pass");
        move |encoder, prefilter| {
            let jobs = if prefilter { &jobs[..split] } else { &jobs[split..] };
            for job in jobs {
                self.record(encoder, self.kind_pipeline(job.kind), &job.group, job.nx, job.ny, None, None);
            }
        }
    }

    fn kind_pipeline(&self, kind: u8) -> &super::super::LazyPipeline {
        let ce = &self.twins.ce;
        match kind {
            K_FRONT => &ce.front.pipeline,
            K_HSB => &ce.hsb.pipeline,
            K_FINISH => &ce.finish.pipeline,
            K_COV_INIT => &ce.cov_init.pipeline,
            K_SOLVE => &ce.solve.pipeline,
            K_PRE => &ce.pre_apply.pipeline,
            K_GAPPLY => &ce.guide_apply.pipeline,
            K_BILINEAR => &ce.bilinear.pipeline,
            K_GV => &ce.gauss_v.pipeline,
            K_GH => &ce.gauss_h.pipeline,
            K_GHOLD => &ce.gauss_hold.pipeline,
            _ => &ce.front.pipeline,
        }
    }

    pub(in crate::gpu::pipe) fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::ComputePipeline,
        group: &wgpu::BindGroup,
        nx: u32,
        ny: u32,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let timestamp_writes = self.timestamps.as_ref().filter(|_| begin.is_some() || end.is_some()).map(|ts| {
            wgpu::ComputePassTimestampWrites {
                query_set: &ts.set,
                beginning_of_pass_write_index: begin,
                end_of_pass_write_index: end,
            }
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("lx-pipe twin"),
            timestamp_writes,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(nx.max(1), ny.max(1), 1);
    }

    fn plan_colorequal(&self, jobs: &mut Vec<Job>) {
        let images = self.images.as_ref().expect("frame");
        let scratch = images.ce.as_ref().expect("colorequal scratch");
        let device = self.core.device.as_ref();
        let w = self.width;
        let h = self.height;
        let stride = self.stride;
        let mut gi = 0usize;
        let mut di = 0usize;
        let nx = w.div_ceil(16);
        let ny = h.div_ceil(16);
        let image = &images.exposure;
        let front = bind_at(device, &self.twins.ce.front.layout, &[
            (0, image), (1, &scratch.uv), (2, &scratch.pack), (4, &scratch.cov), (11, &self.twins.ce_params),
        ]);
        jobs.push(Job { kind: K_FRONT, group: front, nx, ny });
        self.blur(jobs, &scratch.pack, 0x1, 0, w, h, stride, &mut gi);
        if self.twins.ce_gpu.use_filter != 0 {
            self.prefilter(jobs, w, h, stride, &mut gi, &mut di);
        }
        let hsb = bind_at(device, &self.twins.ce.hsb.layout, &[
            (1, &scratch.uv), (2, &scratch.pack), (3, &scratch.corr),
            (4, &scratch.cov), (5, &scratch.coeff), (8, image), (9, &self.twins.ce_luts), (11, &self.twins.ce_params),
        ]);
        jobs.push(Job { kind: K_HSB, group: hsb, nx, ny });
        if self.twins.ce_gpu.use_filter != 0 {
            self.blur(jobs, &scratch.corr, 0x8, 2, w, h, stride, &mut gi);
            self.guide(jobs, w, h, stride, &mut gi, &mut di);
        }
        let finish = bind_at(device, &self.twins.ce.finish.layout, &[
            (3, &scratch.corr), (8, image),
            (9, &self.twins.ce_luts), (11, &self.twins.ce_params),
        ]);
        jobs.push(Job { kind: K_FINISH, group: finish, nx, ny });
        let _ = (gi, di);
        if self.core.info.backend == wgpu::Backend::Vulkan {
            self.prepare_colorequal_pipelines(jobs);
        }
    }

    fn prepare_colorequal_pipelines(&self, jobs: &[Job]) {
        let kinds = jobs.iter().fold(0u32, |mask, job| mask | (1 << job.kind));
        let mut pending: Vec<_> = (K_FRONT..=K_GHOLD)
            .filter(|kind| kinds & (1 << kind) != 0)
            .map(|kind| self.kind_pipeline(kind))
            .filter(|pipeline| pipeline.pipeline.get().is_none())
            .collect();
        if self.native_running && self.twins.live[super::LIVE_CBR] {
            let cbr = self.twins.cbr_pipeline();
            if cbr.pipeline.get().is_none() {
                pending.insert(0, cbr);
            }
        }
        if pending.len() > 1 {
            // The first edit uses several independent Vulkan pipelines. Build
            // them in parallel without adding work to the adapter's cold startup.
            std::thread::scope(|scope| {
                for chunk in pending.chunks(pending.len().div_ceil(4)) {
                    scope.spawn(move || {
                        for &pipeline in chunk {
                            let _ = std::ops::Deref::deref(pipeline);
                        }
                    });
                }
            });
        }
    }

    fn blur(&self, jobs: &mut Vec<Job>, buf: &wgpu::Buffer, mask: u32, coef: u32, w: u32, h: u32, stride: u32, gi: &mut usize) {
        let images = self.images.as_ref().expect("frame");
        let scratch = images.ce.as_ref().expect("colorequal scratch");
        let sigma = self.twins.ce_sigma.get(coef as usize).copied().unwrap_or(1.0);
        let device = self.core.device.as_ref();
        let warm = gauss_warmup(sigma);
        let band = gauss_band_rows(sigma);
        let mut row0 = 0u32;
        while row0 < h {
            let rows = (h - row0).min(band);
            let op = super::GaussGpu {
                width: w, height: h, stride, chan_mask: mask, coef_index: coef,
                pad0: GAUSS_CHUNK, pad1: warm, row0, rows, prefix: warm,
            };
            let slot = &self.twins.gauss_ops[*gi];
            self.core.queue.write_buffer(slot, 0, bytemuck::bytes_of(&op));
            let bind = |layout: &wgpu::BindGroupLayout| {
                bind_at(device, layout, &[
                    (0, buf), (1, &scratch.temp), (2, &self.twins.ce_coefs), (3, slot), (4, &scratch.hold),
                ])
            };
            jobs.push(Job { kind: K_GV, group: bind(&self.twins.ce.gauss_v.layout), nx: w.div_ceil(32), ny: rows.div_ceil(GAUSS_CHUNK).max(1) });
            if row0 + rows < h {
                let copy = bind_at(device, &self.twins.ce.gauss_hold.layout, &[
                    (0, buf), (3, slot), (4, &scratch.hold),
                ]);
                jobs.push(Job { kind: K_GHOLD, group: copy, nx: w.div_ceil(32), ny: warm.max(1) });
            }
            jobs.push(Job { kind: K_GH, group: bind(&self.twins.ce.gauss_h.layout), nx: rows.div_ceil(32).max(1), ny: w.div_ceil(GAUSS_CHUNK).max(1) });
            *gi += 1;
            row0 += rows;
        }
    }

    fn dim_of(&self, di: &mut usize, w: u32, h: u32, stride: u32, flags: u32, eps: f32) -> &wgpu::Buffer {
        let dim = DimGpu {
            width: w, height: h, stride, flags, eps,
            src_w: 0, src_h: 0, src_stride: 0, dst_w: 0, dst_h: 0, dst_stride: 0, ch: 0,
        };
        let slot = &self.twins.dims[*di];
        self.core.queue.write_buffer(slot, 0, bytemuck::bytes_of(&dim));
        *di += 1;
        slot
    }

    fn prefilter(&self, jobs: &mut Vec<Job>, w: u32, h: u32, stride: u32, gi: &mut usize, di: &mut usize) {
        let hue_sigma = self.hue_sigma();
        let scaling = get_scaling(hue_sigma);
        let ds_w = ds_dim(w, scaling);
        let ds_h = ds_dim(h, scaling);
        if ds_w == 0 || ds_h == 0 { return; }
        let images = self.images.as_ref().expect("frame");
        let ce = images.ce.as_ref().expect("colorequal scratch");
        let resized = ds_w != w || ds_h != h;
        if resized {
            let ds_stride = super::super::super::layout::row_stride(ds_w);
            let ds_uv = ce.ds_uv.as_ref().expect("downsample uv");
            let ds_b = ce.ds_corr.as_ref().expect("downsample scratch");
            self.bilinear(jobs, &ce.uv, ds_uv, w, h, stride, ds_w, ds_h, ds_stride, 2, di);
            self.filter_ab(jobs, ds_uv, &ce.corr, ds_w, ds_h, ds_stride, 1, self.twins.eps_pre, false, gi, di);
            self.bilinear(jobs, &ce.cov, ds_b, ds_w, ds_h, ds_stride, w, h, stride, 4, di);
            self.bilinear(jobs, &ce.coeff, ds_uv, ds_w, ds_h, ds_stride, w, h, stride, 2, di);
            self.pre_apply(jobs, ds_b, ds_uv, w, h);
        } else {
            self.filter_ab(jobs, &ce.uv, &ce.corr, w, h, stride, 1, self.twins.eps_pre, false, gi, di);
            self.pre_apply(jobs, &ce.cov, &ce.coeff, w, h);
        }
    }

    fn guide(&self, jobs: &mut Vec<Job>, w: u32, h: u32, stride: u32, gi: &mut usize, di: &mut usize) {
        let par = self.par_sigma();
        let scaling = get_scaling(par);
        let ds_w = ds_dim(w, scaling);
        let ds_h = ds_dim(h, scaling);
        if ds_w == 0 || ds_h == 0 { return; }
        let images = self.images.as_ref().expect("frame");
        let ce = images.ce.as_ref().expect("colorequal scratch");
        let resized = ds_w != w || ds_h != h;
        if resized {
            let ds_stride = super::super::super::layout::row_stride(ds_w);
            let ds_uv = ce.ds_uv.as_ref().expect("downsample uv");
            let ds_corr = ce.ds_corr.as_ref().expect("downsample corr");
            self.bilinear(jobs, &ce.uv, ds_uv, w, h, stride, ds_w, ds_h, ds_stride, 2, di);
            self.bilinear(jobs, &ce.corr, ds_corr, w, h, stride, ds_w, ds_h, ds_stride, 4, di);
            self.filter_ab(jobs, ds_uv, ds_corr, ds_w, ds_h, ds_stride, 3, self.twins.eps_guide, true, gi, di);
            self.bilinear(jobs, &ce.cov, ds_uv, ds_w, ds_h, ds_stride, w, h, stride, 4, di);
            self.bilinear(jobs, &ce.coeff, ds_corr, ds_w, ds_h, ds_stride, w, h, stride, 2, di);
            self.guide_apply(jobs, &ce.uv, &ce.corr, ds_uv, ds_corr, w, h);
        } else {
            self.filter_ab(jobs, &ce.uv, &ce.corr, w, h, stride, 3, self.twins.eps_guide, true, gi, di);
            self.guide_apply(jobs, &ce.uv, &ce.corr, &ce.cov, &ce.coeff, w, h);
        }
    }

    fn filter_ab(
        &self, jobs: &mut Vec<Job>, uv: &wgpu::Buffer, corr: &wgpu::Buffer,
        w: u32, h: u32, stride: u32, coef: u32, eps: f32, guide: bool,
        gi: &mut usize, di: &mut usize,
    ) {
        let images = self.images.as_ref().expect("frame");
        let ce = images.ce.as_ref().expect("colorequal scratch");
        let nx = w.div_ceil(16);
        let ny = h.div_ceil(16);
        let device = self.core.device.as_ref();
        let flags = u32::from(guide);
        let dim = self.dim_slot(di, w, h, stride, flags, eps);
        let bindings = [(1, uv), (3, corr), (4, &ce.cov), (5, &ce.coeff), (12, dim)];
        let moments_ready = if guide { 4 } else { 2 };
        if self.twins.ce_gpu.use_filter & moments_ready == 0 {
            let init = bind_at(device, &self.twins.ce.cov_init.layout, &bindings);
            jobs.push(Job { kind: K_COV_INIT, group: init, nx, ny });
        }
        self.blur(jobs, uv, 0x3, coef, w, h, stride, gi);
        self.blur(jobs, &ce.cov, 0xf, coef, w, h, stride, gi);
        if guide {
            self.blur(jobs, corr, 0x3, coef, w, h, stride, gi);
            // Match the CPU narrow_blur cutoff. HSB writes the clamped
            // brightness directly, avoiding two more scans of RGBA.
            if self.twins.ce_gpu.use_filter & 8 == 0 {
                self.blur(jobs, corr, 0x4, 4, w, h, stride, gi);
            }
            self.blur(jobs, &ce.coeff, 0xf, coef, w, h, stride, gi);
        }
        let solve = bind_at(device, &self.twins.ce.solve.layout, &bindings);
        jobs.push(Job { kind: K_SOLVE, group: solve, nx, ny });
        self.blur(jobs, &ce.cov, 0xf, coef, w, h, stride, gi);
        self.blur(jobs, &ce.coeff, 0x3, coef, w, h, stride, gi);
    }

    fn dim_slot(&self, di: &mut usize, w: u32, h: u32, stride: u32, flags: u32, eps: f32) -> &wgpu::Buffer {
        self.dim_of(di, w, h, stride, flags, eps)
    }

    fn pre_apply(&self, jobs: &mut Vec<Job>, a: &wgpu::Buffer, b: &wgpu::Buffer, w: u32, h: u32) {
        let images = self.images.as_ref().expect("frame");
        let ce = images.ce.as_ref().expect("colorequal scratch");
        let device = self.core.device.as_ref();
        let g = bind_at(device, &self.twins.ce.pre_apply.layout, &[
            (1, &ce.uv), (2, &ce.pack), (6, a), (7, b),
            (10, &self.twins.ce_weights), (11, &self.twins.ce_params),
        ]);
        jobs.push(Job { kind: K_PRE, group: g, nx: w.div_ceil(16), ny: h.div_ceil(16) });
    }

    fn guide_apply(&self, jobs: &mut Vec<Job>, uv: &wgpu::Buffer, corr: &wgpu::Buffer, a: &wgpu::Buffer, b: &wgpu::Buffer, w: u32, h: u32) {
        let images = self.images.as_ref().expect("frame");
        let ce = images.ce.as_ref().expect("colorequal scratch");
        let device = self.core.device.as_ref();
        let g = bind_at(device, &self.twins.ce.guide_apply.layout, &[
            (1, uv), (2, &ce.pack), (3, corr), (6, a), (7, b),
            (10, &self.twins.ce_weights), (11, &self.twins.ce_params),
        ]);
        jobs.push(Job { kind: K_GAPPLY, group: g, nx: w.div_ceil(16), ny: h.div_ceil(16) });
    }

    fn bilinear(
        &self, jobs: &mut Vec<Job>, src: &wgpu::Buffer, dst: &wgpu::Buffer,
        sw: u32, sh: u32, ss: u32, dw: u32, dh: u32, ds: u32, ch: u32, di: &mut usize,
    ) {
        let dim = DimGpu {
            width: 0, height: 0, stride: 0, flags: 0, eps: 0.0,
            src_w: sw, src_h: sh, src_stride: ss, dst_w: dw, dst_h: dh, dst_stride: ds, ch,
        };
        let slot = &self.twins.dims[*di];
        self.core.queue.write_buffer(slot, 0, bytemuck::bytes_of(&dim));
        *di += 1;
        let device = self.core.device.as_ref();
        let g = bind_at(device, &self.twins.ce.bilinear.layout, &[(1, src), (8, dst), (12, slot)]);
        jobs.push(Job { kind: K_BILINEAR, group: g, nx: dw.div_ceil(16), ny: dh.div_ceil(16) });
    }

    fn hue_sigma(&self) -> f32 { self.twins.hue_sigma }
    fn par_sigma(&self) -> f32 { self.twins.par_sigma }
}

impl GpuPipe {
    fn engage(&mut self, index: usize, stage: StageKey) {
        if !self.twins.live[index] {
            self.twins.live[index] = true;
            self.plan.touch(stage);
        }
    }

    pub fn set_sharpen(&mut self, params: &lx_op_sharpen::Params, roi_scale: f32, iscale: f32) {
        self.twins.store_sharpen(params, roi_scale, iscale);
        self.engage(super::LIVE_SHARP, StageKey::Sharpen);
        self.plan.set_key(StageKey::Sharpen, self.twins.keys[0]);
    }

    pub fn set_colorbalance(&mut self, params: &lx_op_colorbalancergb::Params, profile: &lx_op_colorbalancergb::WorkProfile) {
        self.set_colorbalance_with(params, profile, Default::default());
    }

    /// Color Balance followed by our own Vibrance and Saturation.
    pub fn set_colorbalance_with(
        &mut self, params: &lx_op_colorbalancergb::Params, profile: &lx_op_colorbalancergb::WorkProfile,
        controls: lx_vibrance::Controls,
    ) {
        self.twins.store_cbr(params, profile, controls);
        self.engage(super::LIVE_CBR, StageKey::ColorBalanceRgb);
        self.plan.set_key(StageKey::ColorBalanceRgb, self.twins.keys[2]);
    }

    pub fn set_rgbcurve(&mut self, params: &lx_op_rgbcurve::Params, profile: &lx_op_rgbcurve::WorkProfile) {
        self.twins.store_rgb(params, profile);
        self.engage(super::LIVE_RGB, StageKey::RgbCurve);
        self.plan.set_key(StageKey::RgbCurve, self.twins.keys[3]);
    }

    pub fn set_basecurve(&mut self, params: &lx_op_basecurve::Params) -> Result<(), crate::gpu::GpuError> {
        self.set_basecurve_with_scale(params, 1.0, 1.0)
    }

    /// Set base curve using the scaled ROI geometry for the fusion pyramid.
    pub fn set_basecurve_with_scale(&mut self, params: &lx_op_basecurve::Params, scale: f32, iscale: f32) -> Result<(), crate::gpu::GpuError> {
        self.set_native_basecurve(params,scale,iscale,false)
    }

    pub(crate) fn set_native_basecurve(&mut self,params:&lx_op_basecurve::Params,scale:f32,iscale:f32,look:bool)->Result<(),crate::gpu::GpuError>{
        self.twins.store_base(params, scale, iscale);
        if look && params.exposure_fusion==0 {
            self.twins.base_gpu.interpolate=1;
            self.twins.keys[4]^=1;
        }
        self.twins.prepare_base_fusion(&self.core.device);
        self.engage(super::LIVE_BASE, StageKey::BaseCurve);
        self.plan.set_key(StageKey::BaseCurve, self.twins.keys[4]);
        Ok(())
    }

    pub fn set_agx(&mut self, params: &lx_op_agx::Params, pipe_work: &'static lx_op_agx::Profile) {
        self.disable_filmic();
        let was = self.twins.agx_precise;
        self.twins.store_agx(params, pipe_work);
        if was != self.twins.agx_precise {
            self.binds = None;
        }
        self.engage(super::LIVE_AGX, StageKey::Agx);
        self.plan.set_key(StageKey::Agx, self.twins.keys[5]);
    }

    pub fn set_colorequal(&mut self, params: &lx_op_colorequal::Params, profile: &lx_op_colorequal::Profile, roi: f32) {
        self.twins.store_ce(params, profile, roi);
        self.engage(super::LIVE_CE, StageKey::ColorEqual);
        self.plan.set_key(StageKey::ColorEqual, self.twins.keys[1]);
    }

    pub(crate) fn set_colorequal_reference(&mut self, params: &lx_op_colorequal::Params, profile: &CeProfile, roi: f32) {
        self.twins.store_ce_reference(params, profile, roi, true);
        self.engage(super::LIVE_CE, StageKey::ColorEqual);
        self.plan.set_key(StageKey::ColorEqual, self.twins.keys[1]);
    }

    /// Max abs of the three 512-entry adjustment tables, legacy serial solve versus the exact native commit LUTs. The GPU now uploads the latter.
    pub fn colorequal_lut_delta(params: &lx_op_colorequal::Params) -> [f32; 3] {
        let native = super::super::super::native_lut::native_adjustment_luts(
            params.saturation, params.hue, params.brightness, params.hue_shift, params.smoothing_hue,
        );
        let c = lx_op_colorequal::commit_params(params, None);
        let tables = [c.lut_saturation, c.lut_hue, c.lut_brightness];
        let mut out = [0.0f32; 3];
        for (k, table) in tables.iter().enumerate() {
            let mut m = 0.0f32;
            for (a, b) in native[k].iter().zip(table.iter()) {
                m = m.max((a - b).abs());
            }
            out[k] = m;
        }
        out
    }

    pub fn eval_sharpen(&mut self, rgba: &[f32], width: u32, height: u32, params: &lx_op_sharpen::Params, roi: f32, iscale: f32) -> Result<Vec<f32>, crate::gpu::GpuError> {
        let saved = (self.twins.sharp, self.twins.kernel, self.twins.keys[0]);
        let (src, dst, bytes, stride) = self.eval_pair(rgba, width, height, false)?;
        self.twins.store_sharpen(params, roi, iscale);
        self.twins.upload_sharpen(&self.core.queue, width, height, stride);
        (self.twins.sharp, self.twins.kernel, self.twins.keys[0]) = saved;
        let line = u64::from(stride) * u64::from(height) * 4;
        let temp = self.pooled("sharp-temp", line);
        let device = self.core.device.clone();
        let gv = bind_at(&device, &self.twins.sharp_v.layout, &[
            (0, &src), (1, &temp), (3, &self.twins.sharp_kernel), (4, &self.twins.sharp_params),
        ]);
        let gh = bind_at(&device, &self.twins.sharp_h.layout, &[
            (0, &src), (1, &temp), (2, &dst), (3, &self.twins.sharp_kernel), (4, &self.twins.sharp_params),
        ]);
        super::super::dispatch(&self.core, &self.twins.sharp_v.pipeline, &gv, width, height);
        super::super::dispatch(&self.core, &self.twins.sharp_h.pipeline, &gh, width, height);
        self.pool.recycle(temp, line, crate::gpu::pool::IMAGE);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    /// Isolated grading evaluation. Each dispatch contains at most 16,384 pixels.
    /// The readback waits for each tile before submitting the next.
    pub fn eval_grade(
        &mut self, rgba: &[f32], width: u32, height: u32, grade: &lx_grade::GradeV1,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        self.eval_grade_timed(rgba, width, height, grade).map(|(pixels, _, _)| pixels)
    }

    /// Returns the output, summed GPU pass time (when supported), and longest submission wait.
    pub fn eval_grade_timed(
        &mut self, rgba: &[f32], width: u32, height: u32, grade: &lx_grade::GradeV1,
    ) -> Result<(Vec<f32>, Option<std::time::Duration>, std::time::Duration), crate::gpu::GpuError> {
        use std::time::{Duration, Instant};
        super::super::rgba_bytes(rgba, width, height)?;
        let setup_start = Instant::now();
        let stage = super::super::build_stage_with_rounding(
            &self.core.device, "lx-grade", include_str!("../../grade.wgsl"),
            "live_grade", &super::rw(&[0, 1, 2], &[1]), true,
        );
        let params = super::super::grade_param_buffer(&self.core.device, &self.core.queue);
        super::super::upload_curve(&self.core.queue, &params, grade);
        let mut output = Vec::with_capacity(rgba.len());
        let mut gpu_total = self.timestamps.as_ref().map(|_| Duration::ZERO);
        let mut longest_wait = Duration::ZERO;
        let setup = setup_start.elapsed();
        let mut upload = Duration::ZERO;
        let mut cpu_encode = Duration::ZERO;
        let mut submit_wait = Duration::ZERO;
        let mut readback = Duration::ZERO;
        for chunk in rgba.chunks(16_384 * 4) {
            let pixels = (chunk.len() / 4) as u32;
            // Full tiles occupy 128x128; the final partial tile is one row.
            let (w, h) = if pixels == 16_384 { (128, 128) } else { (pixels, 1) };
            let started = Instant::now();
            let (src, dst, bytes, stride) = self.scratch_pair(chunk, w, h)?;
            upload += started.elapsed();
            let started = Instant::now();
            let packed = super::super::grade_params(grade, w, h, stride);
            self.core.queue.write_buffer(&params, 0, bytemuck::cast_slice(&packed));
            let group = bind_at(&self.core.device, &stage.layout, &[
                (0, &src), (1, &dst), (2, &params),
            ]);
            let mut encoder = self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("lx-grade tile"),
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
                pass.set_pipeline(&stage.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
            }
            if let Some(ts) = self.timestamps.as_ref() {
                encoder.resolve_query_set(&ts.set, 0..2, &ts.resolve, 0);
                encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, 16);
            }
            let command = encoder.finish();
            cpu_encode += started.elapsed();
            let started = Instant::now();
            let submission = self.core.queue.submit([command]);
            let times = self.read_timestamps(&[super::super::Stage::Grade], 2, submission)?;
            let waited = started.elapsed();
            submit_wait += waited;
            longest_wait = longest_wait.max(waited);
            let elapsed = times.first().map(|(_, time)| *time);
            gpu_total = gpu_total.zip(elapsed).map(|(total, time)| total + time);
            if elapsed.unwrap_or(waited) >= Duration::from_millis(100) || waited >= Duration::from_millis(100) {
                return Err(crate::gpu::GpuError::Message("Live grading tile exceeded the 100 ms submission limit".into()));
            }
            let started = Instant::now();
            output.extend(self.take_scratch(src, dst, bytes, w, h, stride)?);
            readback += started.elapsed();
        }
        if std::env::var_os("LX_GRADE_GPU_PROFILE").is_some() {
            eprintln!("grade profile: setup {setup:?}, upload preparation {upload:?}, CPU encode {cpu_encode:?}, submit + wait + timestamp read {submit_wait:?}, pixel readback + copy {readback:?}");
        }
        Ok((output, gpu_total, longest_wait))
    }

    pub fn eval_colorbalance(
        &mut self, rgba: &[f32], width: u32, height: u32,
        params: &lx_op_colorbalancergb::Params, profile: &lx_op_colorbalancergb::WorkProfile,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        self.eval_colorbalance_with(rgba, width, height, params, profile, Default::default())
    }

    pub fn eval_colorbalance_with(
        &mut self, rgba: &[f32], width: u32, height: u32,
        params: &lx_op_colorbalancergb::Params, profile: &lx_op_colorbalancergb::WorkProfile,
        controls: lx_vibrance::Controls,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        self.twins.store_cbr(params, profile, controls);
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        self.twins.upload(&self.core.queue, width, height, stride);
        let group = bind_at(self.core.device.as_ref(), &self.twins.cbr.layout, &[
            (0, &src), (1, &dst), (2, &self.twins.cbr_lut), (3, &self.twins.cbr_params),
        ]);
        super::super::dispatch(&self.core, self.twins.cbr_pipeline(), &group, width, height);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    pub fn eval_rgbcurve(
        &mut self, rgba: &[f32], width: u32, height: u32,
        params: &lx_op_rgbcurve::Params, profile: &lx_op_rgbcurve::WorkProfile,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        self.twins.store_rgb(params, profile);
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        self.twins.upload(&self.core.queue, width, height, stride);
        let group = bind_at(self.core.device.as_ref(), &self.twins.rgb.layout, &[
            (0, &src), (1, &dst), (2, &self.twins.rgb_lut), (3, &self.twins.rgb_params),
        ]);
        super::super::dispatch(&self.core, &self.twins.rgb.pipeline, &group, width, height);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    pub fn eval_basecurve(
        &mut self, rgba: &[f32], width: u32, height: u32, params: &lx_op_basecurve::Params,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        self.eval_basecurve_with_scale(rgba, width, height, params, 1.0, 1.0)
    }

    /// Evaluate base curve with the fixture's ROI and input scales.
    pub fn eval_basecurve_with_scale(
        &mut self, rgba: &[f32], width: u32, height: u32, params: &lx_op_basecurve::Params, scale: f32, iscale: f32,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        self.twins.store_base(params, scale, iscale);
        self.twins.prepare_base_fusion(&self.core.device);
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        self.twins.upload(&self.core.queue, width, height, stride);
        if params.exposure_fusion != 0 {
            let mut encoder = self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("basecurve fusion eval") });
            self.twins.encode_base_fusion(&self.core.device,&mut encoder,&src,&dst,width,height,stride,None,None);
            self.core.queue.submit([encoder.finish()]);
            return self.take_scratch(src,dst,bytes,width,height,stride);
        }
        let group = bind_at(self.core.device.as_ref(), &self.twins.base.layout, &[
            (0, &src), (1, &dst), (2, &self.twins.base_lut), (3, &self.twins.base_params),
        ]);
        super::super::dispatch(&self.core, &self.twins.base.pipeline, &group, width, height);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    pub fn eval_agx(
        &mut self, rgba: &[f32], width: u32, height: u32,
        params: &lx_op_agx::Params, pipe_work: &'static lx_op_agx::Profile,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        // The CPU prologue classifies NaN and clamps infinities before any math.
        // Storage-buffer loads are not a reliable place to observe those bits.
        let cleaned: Vec<f32> = rgba.iter().copied().map(sanitise_agx_input).collect();
        self.twins.store_agx(params, pipe_work);
        let (src, dst, bytes, stride) = self.scratch_pair(&cleaned, width, height)?;
        self.twins.upload(&self.core.queue, width, height, stride);
        if self.twins.agx_precise {
            self.require_f64("agx")?;
        }
        let agx_pipe = if self.twins.agx_precise { &self.twins.agx } else { &self.twins.agx_fast };
        let group = bind_at(self.core.device.as_ref(), &agx_pipe.layout, &[
            (0, &src), (1, &dst), (2, &self.twins.agx_params),
        ]);
        super::super::dispatch(&self.core, &agx_pipe.pipeline, &group, width, height);
        self.take_scratch(src, dst, bytes, width, height, stride)
    }

    pub fn eval_colorequal(
        &mut self, rgba: &[f32], width: u32, height: u32,
        params: &lx_op_colorequal::Params, profile: &lx_op_colorequal::Profile, roi: f32,
    ) -> Result<Vec<f32>, crate::gpu::GpuError> {
        self.twins.store_ce(params, profile, roi);
        self.ensure_images(width, height)?;
        self.alloc_ce()?;
        self.twins.upload(&self.core.queue, width, height, self.stride);
        let padded = super::super::super::layout::pad_rows(rgba, width, height, self.stride);
        let exposure = self.images.as_ref().unwrap().exposure.clone();
        self.core.queue.write_buffer(&exposure, 0, bytemuck::cast_slice(&padded));
        let mut encoder = self.core.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ce-eval") });
        self.encode_colorequal(&mut encoder, None, None);
        self.core.queue.submit([encoder.finish()]);
        self.core.wait();
        let out = self.read_colorequal();
        self.free_ce();
        out
    }
}

use crate::gpu::plan::Stage as StageKey;

pub(in crate::gpu::pipe) fn grade_bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, image: &wgpu::Buffer, params: &wgpu::Buffer) -> wgpu::BindGroup {
    bind_at(device, layout, &[(1, image), (2, params)])
}
