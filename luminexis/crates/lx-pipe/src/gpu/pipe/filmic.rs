use super::{bind_n, build_stage_with_rounding, param_buffer, GpuError, GpuPipe};
use bytemuck::{Pod, Zeroable};
use lx_op_filmicrgb::{color, crt, pixels::Ctx, Data};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FilmicGpu {
    dims: [u32; 4],
    modes: [u32; 4],
    tone: [f32; 4],
    curve: [f32; 4],
    bounds: [f32; 4],
    display: [f32; 4],
    sat2: f32,
    export_profile: u32,
    log_base: u32,
    log_count: u32,
    pow_base: u32,
    pow_count: u32,
    padding: [u32; 2],
    coefficients: [[f32; 4]; 5],
    luma: [f32; 4],
    trc_coeff: [[f32; 4]; 3],
    matrices: [color::Mat; 5],
}

// Only scalar CRT samples are shared. Profile matrices and all curve
// coefficients are packed afresh. Nonlinear profile LUTs stay private.
type TableKey = [u32; 5];
pub(super) struct Tables(TableKey, wgpu::Buffer, wgpu::Buffer);

fn pack(d: &Data, ctx: &Ctx<'_>, stride: u32, previous: Option<&Tables>) -> (FilmicGpu, TableKey, Vec<f32>) {
    let m = color::prepare_matrices(ctx.work, ctx.export);
    let (gamut_input, gamut_output, gamut_rows) = if m.use_output_profile {
        (
            m.export_input_matrix_trans,
            m.export_output_matrix_trans,
            m.export_output_matrix,
        )
    } else {
        (m.input_matrix_trans, m.output_matrix_trans, m.output_matrix)
    };
    let mut gpu = FilmicGpu {
        dims: [
            ctx.roi_width as u32,
            ctx.roi_height as u32,
            stride,
            d.version as u32,
        ],
        modes: [
            d.preserve_color as u32,
            d.spline.curve_type[0] as u32,
            d.spline.curve_type[1] as u32,
            0,
        ],
        tone: [d.grey_source, d.black_source, d.dynamic_range, d.saturation],
        curve: [
            d.output_power,
            d.sigma_toe,
            d.sigma_shoulder,
            lx_op_filmicrgb::rcp_newton(d.dynamic_range),
        ],
        bounds: [
            1.0 / d.grey_source,
            1.0 / d.dynamic_range,
            d.grey_source * crt::exp2(d.black_source),
            d.grey_source * crt::exp2(d.dynamic_range + d.black_source),
        ],
        display: [
            crt::pow(d.spline.y[0], d.output_power),
            crt::pow(d.spline.y[4], d.output_power),
            d.spline.latitude_min,
            d.spline.latitude_max,
        ],
        sat2: lx_op_filmicrgb::rsqrt_newton(d.saturation) * 0.5,
        export_profile: u32::from(m.use_output_profile),
        log_base: 0,
        log_count: 0,
        pow_base: 0,
        pow_count: 0,
        padding: [0; 2],
        coefficients: [
            d.spline.m1,
            d.spline.m2,
            d.spline.m3,
            d.spline.m4,
            d.spline.m5,
        ],
        luma: ctx
            .work
            .map_or([0.2225045, 0.7168786, 0.0606169, 0.0], |p| p.matrix_in[1]),
        trc_coeff: [[0.0; 4]; 3],
        matrices: [
            m.input_matrix_trans,
            m.output_matrix_trans,
            gamut_input,
            gamut_output,
            gamut_rows,
        ],
    };
    // Reuse the CPU port's exhaustively verified Intel reciprocal mantissas.
    let table = include_str!("../../../../../../ports/lx-op-filmicrgb/src/rcp_table.rs");
    let values = table
        .split("const MANT: [u32; 2048] = [")
        .nth(1)
        .unwrap()
        .split("];")
        .next()
        .unwrap();
    let mut lut: Vec<f32> = values
        .split(',')
        .filter_map(|v| v.trim().strip_prefix("0x"))
        .map(|v| f32::from_bits(u32::from_str_radix(v, 16).unwrap()))
        .collect();
    assert_eq!(lut.len(), 2048);
    if let Some(trc) = ctx.work.and_then(|p| p.trc.as_ref()) {
        gpu.modes[3] = trc.lutsize as u32;
        for c in 0..3 {
            lut.extend_from_slice(&trc.lut[c]);
            gpu.trc_coeff[c][..3].copy_from_slice(&trc.coeffs[c]);
        }
    }
    // A single log2f ulp can flip several units in a catastrophically
    // conditioned polynomial spline. Use the actual CRT samples around the
    // affected transition on such frames. The table is indexed by float bits.
    let severe = d
        .spline
        .m1
        .iter()
        .chain(&d.spline.m2)
        .chain(&d.spline.m3)
        .chain(&d.spline.m4)
        .chain(&d.spline.m5)
        .any(|c| c.abs() > 64.0);
    let large_frame =
        ctx.roi_width == 0 || ctx.roi_width.saturating_mul(ctx.roi_height) > 1_000_000;
    if severe || gpu.display[1] > 1.0 || d.saturation.abs() > 0.5 || large_frame {
        let low = crt::exp2(d.dynamic_range * d.spline.latitude_max + d.black_source) * 0.999;
        let high = crt::exp2(d.dynamic_range + d.black_source) * 1.001;
        if low > 0.0 && high.is_finite() && high > low {
            let base = low.to_bits();
            let count = high.to_bits() - base + 1;
            if count <= 50_331_648 {
                gpu.log_base = base;
                gpu.log_count = count;
            }
        }
    }
    if gpu.display[1] > 1.0 || large_frame {
        let base = 0.5f32.to_bits();
        let end = d.spline.y[4].max(1.0).to_bits();
        let count = end - base + 1;
        if count <= 33_554_432 {
            gpu.pow_base = base;
            gpu.pow_count = count;
        }
    }
    // Contrast moves the start by a few float codes. Round storage
    // outwards only, keeping the original shader branch limits exact.
    let first = gpu.log_base & !0xfffff;
    let span = gpu.log_base - first + gpu.log_count;
    gpu.padding = [gpu.log_base - first, span];
    let key = [first, span, gpu.pow_base, gpu.pow_count, d.output_power.to_bits()];
    if gpu.modes[3] == 0 && previous.is_some_and(|old| old.0 == key) {
        return (gpu, key, Vec::new());
    }
    let prefix = lut.len();
    lut.reserve_exact(span as usize + gpu.pow_count as usize + 512);
    lut.resize(prefix + span as usize + gpu.pow_count as usize, 0.);
    let (logs, powers) = lut[prefix..].split_at_mut(span as usize);
    lx_par::par_bands_mut(logs, 1, 16384, |start, band| {
        for (i, v) in band.iter_mut().enumerate() {
            *v = crt::log2(f32::from_bits(first + (start + i) as u32));
        }
    });
    lx_par::par_bands_mut(powers, 1, 16384, |start, band| {
        for (i, v) in band.iter_mut().enumerate() {
            *v = crt::pow(f32::from_bits(gpu.pow_base + (start + i) as u32), d.output_power);
        }
    });
    // Exact binary anchors for the shader's reduced log1p series. Splitting
    // each f64 value keeps the storage buffer's existing f32 layout.
    for i in 0..128 {
        let anchor = 1.0 + f64::from(i) / 128.0;
        for value in [anchor.log2(), 1.0 / anchor] {
            let high = value as f32;
            lut.extend([high, (value - f64::from(high)) as f32]);
        }
    }
    (gpu, key, lut)
}

pub(super) struct FilmicStage {
    pub pipe: super::StagePipe,
    pub params: wgpu::Buffer,
    pub trc: wgpu::Buffer,
    packed: FilmicGpu,
    pub data: Data,
    pub upstream: Option<u64>,
    work: Option<color::Profile>,
    roi_scale: f32,
    iscale: f32,
    buf_w: u32,
    buf_h: u32,
    fast_pipe: bool,
    export: Option<color::Profile>,
}
impl FilmicStage {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipe: super::StagePipe,
        d: &Data,
        ctx: &Ctx<'_>,
        stride: u32,
        tables: &mut Option<Tables>,
    ) -> Self {
        let (packed, key, lut) = pack(d, ctx, stride, tables.as_ref());
        let (params, trc) = if lut.is_empty() {
            let cached = tables.as_ref().unwrap();
            (cached.1.clone(), cached.2.clone())
        } else {
            *tables = None;
            let params = param_buffer(device, "filmic-params", std::mem::size_of::<FilmicGpu>() as u64);
            let trc = param_buffer(device, "filmic-trc", (lut.len() * 4) as u64);
            queue.write_buffer(&trc, 0, bytemuck::cast_slice(&lut));
            if packed.modes[3] == 0 {
                *tables = Some(Tables(key, params.clone(), trc.clone()));
            }
            (params, trc)
        };
        queue.write_buffer(&params, 0, bytemuck::bytes_of(&packed));
        Self {
            pipe,
            params,
            trc,
            packed,
            data: *d,
            upstream: None,
            work: ctx.work.cloned(),
            export: ctx.export.cloned(),
            roi_scale: ctx.roi_scale,
            iscale: ctx.iscale,
            buf_w: ctx.buf_w,
            buf_h: ctx.buf_h,
            fast_pipe: ctx.fast_pipe,
        }
    }
    pub fn context(&self, width: u32, height: u32) -> Ctx<'_> {
        Ctx {
            roi_width: width as usize,
            roi_height: height as usize,
            roi_scale: self.roi_scale,
            iscale: self.iscale,
            buf_w: if self.buf_w == 0 { width } else { self.buf_w },
            buf_h: if self.buf_h == 0 { height } else { self.buf_h },
            fast_pipe: self.fast_pipe,
            work: self.work.as_ref(),
            export: self.export.as_ref(),
        }
    }
    pub fn reconstructs(&self) -> bool {
        self.data.enable_highlight_reconstruction != 0 && !self.fast_pipe
    }
    pub fn upload(&self, queue: &wgpu::Queue, width: u32, height: u32, stride: u32) {
        let mut packed = self.packed;
        packed.dims[..3].copy_from_slice(&[width, height, stride]);
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&packed));
    }
}
impl GpuPipe {
    fn filmic_pipeline(&mut self, version: i32) -> super::StagePipe {
        let index = usize::from(version >= lx_op_filmicrgb::COLORSSCIENCE_V4);
        self.filmic_pipelines[index]
            .get_or_insert_with(|| {
                let entry = if index == 0 { "legacy_cs" } else { "modern_cs" };
                let source = filmic_wgsl(&self.core.device);
                build_stage_with_rounding(
                    &self.core.device,
                    "filmic",
                    &source,
                    entry,
                    &[(0, true), (1, false), (2, true), (3, true)],
                    true,
                )
            })
            .clone()
    }
    /// Select Filmic as the final scene-referred tone mapper for this frame.
    /// The default context is a full-resolution frame.
    pub fn set_filmic(
        &mut self,
        d: &Data,
        work: Option<&color::Profile>,
        export: Option<&color::Profile>,
    ) -> Result<(), GpuError> {
        let ctx = Ctx {
            roi_width: 0,
            roi_height: 0,
            roi_scale: 1.0,
            iscale: 1.0,
            buf_w: 0,
            buf_h: 0,
            fast_pipe: false,
            work,
            export,
        };
        self.set_filmic_with_context(d, &ctx)
    }
    /// Select Filmic with explicit scaled-ROI geometry for reconstruction.
    pub fn set_filmic_with_context(&mut self, d: &Data, ctx: &Ctx<'_>) -> Result<(), GpuError> {
        self.require_f64("filmic")?;
        let pipeline = self.filmic_pipeline(d.version);
        if d.enable_highlight_reconstruction != 0 && !ctx.fast_pipe {
            self.filmic_recon
                .get_or_insert_with(|| super::filmic_recon::ReconPipes::new(&self.core.device));
        }
        let switching = self.filmic.is_none();
        self.filmic = Some(FilmicStage::new(
            &self.core.device,
            &self.core.queue,
            pipeline,
            d,
            ctx,
            self.stride,
            &mut self.filmic_tables,
        ));
        self.plan.touch(if switching {
            super::Stage::Sigmoid
        } else {
            super::Stage::Filmic
        });
        self.binds = None;
        Ok(())
    }
    pub(crate) fn filmic_input_key(&mut self, key: u64) {
        if let Some(stage) = &mut self.filmic {
            stage.upstream = Some(key);
        }
    }

    pub(crate) fn retire_filmic(&mut self, active: bool, reconstruct: bool) {
        if !active { self.filmic_tables = None; }
        if !reconstruct { self.filmic_recon = None; }
    }

    pub fn disable_filmic(&mut self) {
        if self.filmic.take().is_some() {
            self.binds = None;
            self.plan.touch(super::Stage::Sigmoid);
        }
    }
    /// Evaluate a committed Filmic frame using the GPU reconstruction and tone mapper.
    pub fn eval_filmic(
        &mut self,
        rgba: &[f32],
        d: &Data,
        ctx: &Ctx<'_>,
    ) -> Result<Vec<f32>, GpuError> {
        self.require_f64("filmic")?;
        let width = ctx.roi_width as u32;
        let height = ctx.roi_height as u32;
        super::rgba_bytes(rgba, width, height)?;
        let (src, dst, bytes, stride) = self.scratch_pair(rgba, width, height)?;
        let pipeline = self.filmic_pipeline(d.version);
        let stage = FilmicStage::new(
            &self.core.device,
            &self.core.queue,
            pipeline,
            d,
            ctx,
            stride,
            &mut None,
        );
        if d.enable_highlight_reconstruction != 0 && !ctx.fast_pipe {
            let recon = self
                .filmic_recon
                .get_or_insert_with(|| super::filmic_recon::ReconPipes::new(&self.core.device));
            let mut encoder =
                self.core
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("filmic frame"),
                    });
            let reconstructed =
                recon.encode(&self.core.device, &mut encoder, &src, d, ctx, stride, None);
            let group = bind_n(
                &self.core.device,
                &stage.pipe.layout,
                &[&reconstructed, &dst, &stage.params, &stage.trc],
            );
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("filmic tone"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&stage.pipe.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(width.div_ceil(16), height.div_ceil(16), 1);
            }
            self.core.queue.submit([encoder.finish()]);
            self.core.wait();
        } else {
            let group = bind_n(
                &self.core.device,
                &stage.pipe.layout,
                &[&src, &dst, &stage.params, &stage.trc],
            );
            super::dispatch(&self.core, &stage.pipe.pipeline, &group, width, height);
        }
        self.take_scratch(src, dst, bytes, width, height, stride)
    }
}

fn filmic_wgsl(device: &wgpu::Device) -> String {
    let source = include_str!("../filmic.wgsl");
    if device.features().contains(wgpu::Features::SHADER_F64)
        && device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS)
    {
        source
            .replace(
                "if native_rounding { return sqrt(x); }",
                "if native_rounding { return f32(sqrt(f64(x))); }",
            )
            .replace(
                "return pin(a/b);",
                "return f32(f64(a)/f64(b));",
            )
    } else {
        source.to_owned()
    }
}

/// Vulkan can keep the CPU's separate rounding points using SPIR-V's
/// NoContraction decoration instead of promoting every operation to f64.
pub(in crate::gpu) fn precise_shader(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    entry: &str,
    bindings: &[(u32, bool)],
) -> wgpu::ShaderModule {
    precise_shader_rounding(device, label, source, entry, bindings, true)
}

pub(in crate::gpu) fn precise_shader_keep_pin(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    entry: &str,
    bindings: &[(u32, bool)],
) -> wgpu::ShaderModule {
    precise_shader_rounding(device, label, source, entry, bindings, false)
}

fn precise_shader_rounding(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    entry: &str,
    bindings: &[(u32, bool)],
    native_rounding: bool,
) -> wgpu::ShaderModule {
    let words = precise_spirv_mapped_rounding(source, entry, bindings, native_rounding);
    // SAFETY: Naga validated the WGSL and emits bounds-checked SPIR-V. The
    // added decorations only constrain floating-point contraction.
    unsafe {
        device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
            label: Some(label),
            spirv: Some(words.into()),
            entry_points: vec![wgpu::PassthroughShaderEntryPoint {
                name: entry.into(),
                workgroup_size: (0, 0, 0), // Vulkan reads the execution mode from SPIR-V.
            }].into(),
            ..Default::default()
        })
    }
}

#[inline(never)]
fn precise_spirv_mapped(source: &str, entry: &str, bindings: &[(u32, bool)]) -> Vec<u32> {
    precise_spirv_mapped_rounding(source, entry, bindings, true)
}

fn precise_spirv_mapped_rounding(source: &str, entry: &str, bindings: &[(u32, bool)], native_rounding: bool) -> Vec<u32> {
    // Both Mixer shaders store their own rounding lane before loading it.
    // gauss_fast fills its own column with the central chunk and forward
    // results before the reverse scan. Inactive lanes return and gauss_line never reads the tile.
    // The non-f64 variant inserts an ieee_lane assignment at each
    // rounding_lane assignment. Its ieee_round slots follow the same rule.
    const CE: &str = include_str!("../colorequal.wgsl");
    let mixer = source == include_str!("../gauss.wgsl")
        || source.starts_with(CE)
        || (source.contains("ieee_lane = lane;") && source.starts_with(&CE.replace(
            "rounding_lane = lane;", "rounding_lane = lane;\n    ieee_lane = lane;",
        )));
    let source = if native_rounding {
        source.replacen(
            "const native_rounding = false;",
            "const native_rounding = true;",
            1,
        )
    } else {
        source.to_owned()
    };
    let module = naga::front::wgsl::parse_str(&source).unwrap();
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap();
    use naga::proc::{BoundsCheckPolicies, BoundsCheckPolicy::ReadZeroSkipWrite};
    // wgpu 30's Vulkan HAL assigns consecutive descriptor bindings in
    // ascending logical binding order. Native SPIR-V bypasses that remapping.
    let mut logical_bindings: Vec<_> = bindings.iter().map(|&(binding, _)| binding).collect();
    logical_bindings.sort_unstable();
    let binding_map = logical_bindings.into_iter().enumerate().map(|(index, binding)| {
        (naga::ResourceBinding { group: 0, binding }, naga::back::spv::BindingInfo {
            descriptor_set: 0, binding: index as u32, binding_array_size: None,
        })
    }).collect();
    let mut options = naga::back::spv::Options {
        binding_map,
        fake_missing_bindings: bindings.is_empty(),
        bounds_check_policies: BoundsCheckPolicies {
            index: ReadZeroSkipWrite,
            buffer: ReadZeroSkipWrite,
            image_load: ReadZeroSkipWrite,
            binding_array: ReadZeroSkipWrite,
        },
        ..Default::default()
    };
    if mixer {
        options.zero_initialize_workgroup_memory = naga::back::spv::ZeroInitializeWorkgroupMemoryMode::None;
    }
    let mut words = naga::back::spv::write_vec(
        &module,
        &info,
        &options,
        Some(&naga::back::spv::PipelineOptions {
            shader_stage: naga::ShaderStage::Compute,
            entry_point: entry.into(),
        }),
    )
    .unwrap();
    // SPIR-V logical layout places annotations before types and constants.
    // OpFAdd/FSub/FMul results are independently rounded on the CPU.
    let mut annotations = Vec::new();
    let mut insertion = None;
    let mut i = 5;
    while i < words.len() {
        let count = (words[i] >> 16) as usize;
        let opcode = words[i] & 0xffff;
        if (19..=39).contains(&opcode) {
            insertion.get_or_insert(i);
        } // OpType*
        if matches!(opcode, 129 | 131 | 133) {
            annotations.extend([(3 << 16) | 71, words[i + 2], 42]); // OpDecorate NoContraction
        }
        i += count;
    }
    words.splice(insertion.unwrap()..insertion.unwrap(), annotations);
    words
}

#[cfg(test)]
#[test]
fn precise_filmic_spirv_validates() {
    let scratch = crate::test_support::scratch("filmic-spv-");
    for (source, entry, target) in [
        (include_str!("../filmic.wgsl"), "legacy_cs", "spv1.0"),
        (include_str!("../filmic.wgsl"), "modern_cs", "spv1.0"),
        (include_str!("../highlights_modes.wgsl"), "inpaint", "vulkan1.0"),
    ] {
        let words = precise_spirv_mapped(source, entry, &[]);
        // Verify every decorated arithmetic result and the annotation section.
        let mut results = std::collections::BTreeSet::new();
        let mut decorations = std::collections::BTreeSet::new();
        let mut seen_type = false;
        let mut i = 5;
        while i < words.len() {
            let count = (words[i] >> 16) as usize;
            assert!(count > 0 && i + count <= words.len());
            let opcode = words[i] & 0xffff;
            if (19..=39).contains(&opcode) { seen_type = true; }
            if matches!(opcode, 129 | 131 | 133) { results.insert(words[i + 2]); }
            if opcode == 71 && count == 3 && words[i + 2] == 42 {
                assert!(!seen_type);
                assert!(decorations.insert(words[i + 1]));
            }
            i += count;
        }
        assert!(!results.is_empty());
        assert_eq!(results, decorations);
        if let Some(validator) = std::env::var_os("LX_SPIRV_VAL") {
            let path = scratch.path().join(format!("{entry}.spv"));
            let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
            crate::test_support::io_retry(|| std::fs::write(&path, &bytes)).unwrap();
            let output = std::process::Command::new(validator)
                .args(["--target-env", target]).arg(&path).output().unwrap();
            crate::test_support::io_retry(|| std::fs::remove_file(&path)).unwrap();
            assert!(output.status.success(), "{entry}: {}", String::from_utf8_lossy(&output.stderr));
        }
    }
}
#[cfg(test)]
#[test]
fn precise_sparse_vulkan_bindings_validate() {
    let scratch = crate::test_support::scratch("sparse-spv-");
    let words = precise_spirv_mapped(include_str!("../grade.wgsl"), "grade_in_place", &[(1, false), (2, true)]);
    let mut bindings = std::collections::BTreeSet::new();
    let mut cursor = 5;
    while cursor < words.len() {
        let count = (words[cursor] >> 16) as usize;
        assert!(count > 0 && cursor + count <= words.len());
        if words[cursor] & 0xffff == 71 && count == 4 && words[cursor + 2] == 33 {
            bindings.insert(words[cursor + 3]); // OpDecorate Binding
        }
        cursor += count;
    }
    assert_eq!(bindings, [0, 1].into_iter().collect());
    if let Some(validator) = std::env::var_os("LX_SPIRV_VAL") {
        let path = scratch.path().join("sparse.spv");
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        crate::test_support::io_retry(|| std::fs::write(&path, &bytes)).unwrap();
        let output = std::process::Command::new(validator).args(["--target-env", "vulkan1.0"]).arg(&path).output().unwrap();
        crate::test_support::io_retry(|| std::fs::remove_file(&path)).unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }
}

#[test]
fn mixer_spirv_omits_workgroup_clear() {
    let ce = [
        include_str!("../colorequal.wgsl"), include_str!("../ucs_math.wgsl"),
        include_str!("../ucs_div.wgsl"), include_str!("../ucrt_pow_tables_f64.wgsl"),
        include_str!("../ucrt_pow_f64.wgsl"),
    ].join("\n");
    for (source, entry, rounding) in [
        (include_str!("../gauss.wgsl"), "gauss_v", true),
        (include_str!("../gauss.wgsl"), "gauss_h", true),
        (ce.as_str(), "front", false),
    ] {
        let words = precise_spirv_mapped_rounding(source, entry, &[], rounding);
        let mut i = 5;
        while i < words.len() {
            // Naga's workgroup initialization ends in OpControlBarrier.
            assert_ne!(words[i] & 0xffff, 224, "{entry}");
            i += (words[i] >> 16) as usize;
        }
    }
}
