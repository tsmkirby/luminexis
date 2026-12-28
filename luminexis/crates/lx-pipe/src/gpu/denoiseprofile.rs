// SPDX-License-Identifier: GPL-3.0-or-later
use crate::gpu::allocation::CheckedBuffer as _;
use bytemuck::{Pod, Zeroable};
use lx_op_denoiseprofile::{
    BANDS, Committed, Geometry,
    gpu::{Filter, prepare},
};
use std::sync::Mutex;

use super::GpuError;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    extent: [u32; 2],
    kind: u32,
    offset_count: u32,
    exponent: [f32; 4],
    inverse_exponent: [f32; 4],
    forward_scale: [f32; 4],
    inverse_scale: [f32; 4],
    white_balance: [f32; 4],
    to_yuv: [[f32; 4]; 3],
    to_rgb: [[f32; 4]; 3],
    bias: [f32; 4],
    b: f32,
    radius: i32,
    center: f32,
    center_norm: f32,
    sharpness: f32,
    add_residual: u32,
    chunks: u32,
    pixel_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BandParams {
    adjustment: [f32; 3],
    inv_count: f32,
    variance: f32,
    inv_variance: f32,
    band: u32,
    slot: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BandBatch {
    entries: [BandParams; BANDS],
    count: u32,
    padding: [u32; 3],
}

/// Offscreen profiled denoise on packed linear camera RGBA storage buffers.
/// Process after demosaic and before camera-to-working-space color conversion.
pub struct DenoiseProfile {
    power_tables: Option<wgpu::Buffer>,
    copy: wgpu::ComputePipeline,
    forward: wgpu::ComputePipeline,
    inverse: wgpu::ComputePipeline,
    nlm: wgpu::ComputePipeline,
    shrink: wgpu::ComputePipeline,
    decompose: wgpu::ComputePipeline,
    accumulate: wgpu::ComputePipeline,
    finish_wavelets: wgpu::ComputePipeline,
    preview_scratch: Mutex<Option<WaveletScratch>>,
    estimate_chunks: wgpu::ComputePipeline,
    estimate_prefixes: wgpu::ComputePipeline,
    round_chunks: wgpu::ComputePipeline,
    ordered_threshold: wgpu::ComputePipeline,
}

impl DenoiseProfile {
    pub fn new(device: &wgpu::Device) -> Self {
        const DEFAULT_POW: &str = "
fn denoise_pow(base: vec4<f32>, power: vec4<f32>) -> vec4<f32> {
    return pow(base, power);
}";
        let power_tables = device
            .features()
            .contains(wgpu::Features::SHADER_F64)
            .then(|| {
                let mut tables = Vec::with_capacity(257 * 2 + 64);
                for i in 0..=256 {
                    let f = 1.0 + f64::from(i) / 256.0;
                    tables.extend([2.0 / f, f.ln()]);
                }
                tables.extend((0..64).map(|i| (f64::from(i) / 64.0).exp2()));
                upload(
                    device,
                    bytemuck::cast_slice(&tables),
                    wgpu::BufferUsages::STORAGE,
                )
            });
        let pow = if power_tables.is_some() {
            include_str!("denoiseprofile_pow.wgsl")
        } else {
            DEFAULT_POW
        };
        let source = format!(
            "{}\n{}\n{pow}",
            include_str!("denoiseprofile.wgsl"),
            include_str!("denoiseprofile_stats.wgsl"),
        );
        let source = source.as_str();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("profiled denoise"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = |entry, bindings: &[u32]| {
            let bindings: Vec<_> = std::iter::once(0)
                .chain(bindings.iter().copied())
                .chain(
                    power_tables
                        .as_ref()
                        .filter(|_| {
                            matches!(entry, "forward" | "inverse" | "nlm" | "finish_wavelets")
                        })
                        .map(|_| 8),
                )
                .map(|binding| (binding, matches!(binding, 1 | 4 | 5 | 8)))
                .collect();
            let entries: Vec<_> = bindings
                .iter()
                .map(|&(binding, read_only)| {
                    let ty = if matches!(binding, 0 | 6) {
                        wgpu::BufferBindingType::Uniform
                    } else {
                        wgpu::BufferBindingType::Storage { read_only }
                    };
                    wgpu::BindGroupLayoutEntry {
                        binding,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }
                })
                .collect();
            let group = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(entry),
                entries: &entries,
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[Some(&group)],
                immediate_size: 0,
            });
            let precise;
            let module = if device
                .features()
                .contains(wgpu::Features::SHADER_F64 | wgpu::Features::PASSTHROUGH_SHADERS)
            {
                precise =
                    super::pipe::filmic::precise_shader(device, entry, source, entry, &bindings);
                &precise
            } else {
                &shader
            };
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            power_tables: power_tables.clone(),
            copy: pipeline("copy_pixels", &[1, 2]),
            forward: pipeline("forward", &[1, 2]),
            inverse: pipeline("inverse", &[1, 2, 4]),
            nlm: pipeline("nlm", &[1, 2, 5]),
            shrink: pipeline("shrink", &[1, 2, 3, 6, 9]),
            decompose: pipeline("decompose", &[1, 2, 3, 6]),
            accumulate: pipeline("accumulate", &[2, 3, 6, 7]),
            finish_wavelets: pipeline("finish_wavelets", &[2, 3, 4, 6, 7]),
            preview_scratch: Mutex::new(None),
            estimate_chunks: pipeline("estimate_chunks", &[3, 6, 7]),
            estimate_prefixes: pipeline("estimate_prefixes", &[6, 7]),
            round_chunks: pipeline("round_chunks", &[3, 6, 7]),
            ordered_threshold: pipeline("ordered_threshold", &[3, 6, 7, 9]),
        }
    }

    /// Encode a complete equal-ROI denoise. The input and output must be
    /// distinct buffers with STORAGE usage and exactly width × height pixels.
    pub fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        settings: &Committed,
        geometry: Geometry,
        input: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) -> Result<(), GpuError> {
        let sums = storage(device, BANDS as u64 * 12);
        self.encode_native(
            device, encoder, settings, geometry, input, output, &sums, None, None,
        )
    }

    pub(crate) fn encode_native(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        settings: &Committed,
        geometry: Geometry,
        input: &wgpu::Buffer,
        output: &wgpu::Buffer,
        sums: &wgpu::Buffer,
        global: Option<lx_op_denoiseprofile::Statistics>,
        scratch: Option<&wgpu::Buffer>,
    ) -> Result<(), GpuError> {
        let limits = device.limits();
        let extent = [geometry.width, geometry.height].map(|size| u32::try_from(size).ok());
        let [Some(width), Some(height)] = extent else {
            return Err(GpuError::Message(
                "profiled denoise extent exceeds device limits".into(),
            ));
        };
        if width == 0 || height == 0 {
            return Ok(());
        }
        let count = width.checked_mul(height).ok_or_else(|| {
            GpuError::Message("profiled denoise pixel count exceeds device limits".into())
        })?;
        let size = u64::from(count) * 16;
        let dispatch = [width.div_ceil(8), height.div_ceil(8), 1];
        if dispatch
            .into_iter()
            .any(|groups| groups > limits.max_compute_workgroups_per_dimension)
            // The resident pool can lend a slightly larger plane. Dispatch
            // and indexing use the logical extent, never the buffer length.
            || [input.size(), output.size()].into_iter().any(|bytes|
                bytes < size || bytes > u64::from(limits.max_storage_buffer_binding_size))
        {
            return Err(GpuError::Message(
                "profiled denoise storage buffer extent is unsupported".into(),
            ));
        }

        let (filter, vst) = prepare(settings, geometry);
        let mut params = Params {
            extent: [width, height],
            chunks: count.div_ceil(512),
            pixel_count: count,
            kind: vst.kind,
            exponent: vst.exponent,
            inverse_exponent: vst.inverse_exponent,
            forward_scale: vst.forward_scale,
            inverse_scale: vst.inverse_scale,
            white_balance: vst.white_balance,
            to_yuv: vst.to_yuv,
            to_rgb: vst.to_rgb,
            bias: vst.bias,
            b: vst.b,
            ..Params::zeroed()
        };
        if let Filter::Nlm {
            radius,
            ref offsets,
            center,
            center_norm,
            sharpness,
        } = filter
        {
            if !(0..=12).contains(&radius) || offsets.is_empty() {
                return Err(GpuError::Message(
                    "profiled denoise patch search is outside its supported range".into(),
                ));
            }
            params.radius = radius;
            params.offset_count = offsets.len() as u32;
            params.center = center;
            params.center_norm = center_norm;
            params.sharpness = sharpness;
        }
        params.add_residual = u32::from(matches!(filter, Filter::Wavelets(_)));
        let uniform = upload(
            device,
            bytemuck::bytes_of(&params),
            wgpu::BufferUsages::UNIFORM,
        );
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        if matches!(filter, Filter::Copy) {
            compute(
                device,
                &mut pass,
                &self.copy,
                &uniform,
                &[(1, input), (2, output)],
                dispatch,
            );
            return Ok(());
        }

        let power = self.power_tables.as_ref().map(|table| (8, table));
        let mut bindings = Vec::with_capacity(6);
        match filter {
            Filter::Nlm { offsets, .. } => {
                let first = storage(device, size);
                bindings.extend([(1, input), (2, &first)]);
                bindings.extend(power);
                compute(
                    device,
                    &mut pass,
                    &self.forward,
                    &uniform,
                    &bindings,
                    dispatch,
                );
                let shifts = upload(
                    device,
                    bytemuck::cast_slice(&offsets),
                    wgpu::BufferUsages::STORAGE,
                );
                bindings.clear();
                bindings.extend([(1, &first), (2, output), (5, &shifts)]);
                bindings.extend(power);
                compute(device, &mut pass, &self.nlm, &uniform, &bindings, dispatch);
            }
            Filter::Wavelets(bands) => {
                if let Some(temp) = scratch {
                    let thresholds = global.map(|s| s.limits(settings, bands.len()));
                    // Ping-pong with the destination. The residual must end
                    // in temp so that inverse can write the destination.
                    let (mut cur, mut next) = if bands.len() % 2 == 0 {
                        (temp, output)
                    } else {
                        (output, temp)
                    };
                    bindings.extend([(1, input), (2, cur)]);
                    bindings.extend(power);
                    compute(
                        device,
                        &mut pass,
                        &self.forward,
                        &uniform,
                        &bindings,
                        dispatch,
                    );
                    for (index, level) in bands.iter().enumerate() {
                        let mut constants = BandBatch::zeroed();
                        constants.entries[0] = BandParams {
                            adjustment: thresholds.as_ref().map_or(level.adjustment, |t| t[index])
                                [..3]
                                .try_into()
                                .unwrap(),
                            inv_count: if global.is_some() {
                                0.
                            } else {
                                1. / (count as f32 - 1.)
                            },
                            variance: level.variance,
                            inv_variance: level.inv_variance,
                            band: index as u32,
                            slot: 0,
                        };
                        let band = upload(
                            device,
                            bytemuck::bytes_of(&constants),
                            wgpu::BufferUsages::UNIFORM,
                        );
                        // Native input is a disposable work copy, dead after forward.
                        compute(
                            device,
                            &mut pass,
                            &self.shrink,
                            &uniform,
                            &[(1, cur), (2, next), (3, input), (6, &band), (9, sums)],
                            dispatch,
                        );
                        std::mem::swap(&mut cur, &mut next);
                    }
                    bindings.clear();
                    bindings.extend([(1, input), (2, output), (4, cur)]);
                    bindings.extend(power);
                    compute(
                        device,
                        &mut pass,
                        &self.inverse,
                        &uniform,
                        &bindings,
                        dispatch,
                    );
                    return Ok(());
                }
                // Small previews can keep every detail plane resident and
                // run the ordered variance passes for several levels together.
                const DETAIL_BUDGET: u64 = 160 << 20;
                let batch_size =
                    (DETAIL_BUDGET.min(u64::from(limits.max_storage_buffer_binding_size)) / size)
                        .max(1)
                        .min(bands.len() as u64) as usize;
                let chunks = params.chunks;
                let single_batch = batch_size == bands.len();
                let scratch = if single_batch {
                    // Each encoded operator initializes every scratch range it
                    // reads. Complete operators execute in queue order, so an
                    // in-flight submission can share these buffers.
                    let mut cache = self.preview_scratch.lock().unwrap();
                    let key = (size, batch_size);
                    if cache.as_ref().is_none_or(|scratch| scratch.key != key) {
                        *cache = Some(WaveletScratch::new(device, size, chunks, batch_size));
                    }
                    cache.as_ref().unwrap().clone()
                } else {
                    WaveletScratch::new(device, size, chunks, batch_size)
                };
                let WaveletScratch {
                    first,
                    second,
                    detail,
                    statistics,
                    ..
                } = scratch;
                let denoised = (!single_batch).then(|| storage(device, size));
                bindings.extend([(1, input), (2, &first)]);
                bindings.extend(power);
                compute(
                    device,
                    &mut pass,
                    &self.forward,
                    &uniform,
                    &bindings,
                    dispatch,
                );
                let inv_count = 1.0 / (count as f32 - 1.0);
                let (mut current, mut coarse) = (&first, &second);
                for (batch_index, levels) in bands.chunks(batch_size).enumerate() {
                    let mut constants = BandBatch {
                        count: levels.len() as u32,
                        ..BandBatch::zeroed()
                    };
                    for (slot, level) in levels.iter().enumerate() {
                        let band = BandParams {
                            adjustment: level.adjustment[..3].try_into().unwrap(),
                            inv_count,
                            variance: level.variance,
                            inv_variance: level.inv_variance,
                            band: (batch_index * batch_size + slot) as u32,
                            slot: slot as u32,
                        };
                        constants.entries[slot] = band;
                        let mut single = BandBatch::zeroed();
                        single.entries[0] = band;
                        let band_uniform = upload(
                            device,
                            bytemuck::bytes_of(&single),
                            wgpu::BufferUsages::UNIFORM,
                        );
                        compute(
                            device,
                            &mut pass,
                            &self.decompose,
                            &uniform,
                            &[(1, current), (2, coarse), (3, &detail), (6, &band_uniform)],
                            dispatch,
                        );
                        std::mem::swap(&mut current, &mut coarse);
                    }
                    let band_uniform = upload(
                        device,
                        bytemuck::bytes_of(&constants),
                        wgpu::BufferUsages::UNIFORM,
                    );
                    let bindings = [(3, &detail), (6, &band_uniform), (7, &statistics)];
                    let depth = levels.len() as u32;
                    let chunk_dispatch = [chunks.min(32768), chunks.div_ceil(32768), depth];
                    compute(
                        device,
                        &mut pass,
                        &self.estimate_chunks,
                        &uniform,
                        &bindings,
                        chunk_dispatch,
                    );
                    compute(
                        device,
                        &mut pass,
                        &self.estimate_prefixes,
                        &uniform,
                        &[(6, &band_uniform), (7, &statistics)],
                        [1, 1, depth],
                    );
                    compute(
                        device,
                        &mut pass,
                        &self.round_chunks,
                        &uniform,
                        &bindings,
                        chunk_dispatch,
                    );
                    compute(
                        device,
                        &mut pass,
                        &self.ordered_threshold,
                        &uniform,
                        &[
                            (3, &detail),
                            (6, &band_uniform),
                            (7, &statistics),
                            (9, sums),
                        ],
                        [3, 1, depth],
                    );
                    if let Some(denoised) = &denoised {
                        compute(
                            device,
                            &mut pass,
                            &self.accumulate,
                            &uniform,
                            &[
                                (2, denoised),
                                (3, &detail),
                                (6, &band_uniform),
                                (7, &statistics),
                            ],
                            dispatch,
                        );
                    } else {
                        let bindings: Vec<_> = [
                            (2, output),
                            (3, &detail),
                            (4, current),
                            (6, &band_uniform),
                            (7, &statistics),
                        ]
                        .into_iter()
                        .chain(power)
                        .collect();
                        compute(
                            device,
                            &mut pass,
                            &self.finish_wavelets,
                            &uniform,
                            &bindings,
                            dispatch,
                        );
                    }
                }
                if let Some(denoised) = &denoised {
                    bindings.clear();
                    bindings.extend([(1, denoised), (2, output), (4, current)]);
                    bindings.extend(power);
                    compute(
                        device,
                        &mut pass,
                        &self.inverse,
                        &uniform,
                        &bindings,
                        dispatch,
                    );
                }
            }
            Filter::Copy => unreachable!(),
        }
        Ok(())
    }
}

#[derive(Clone)]
struct WaveletScratch {
    key: (u64, usize),
    first: wgpu::Buffer,
    second: wgpu::Buffer,
    detail: wgpu::Buffer,
    statistics: wgpu::Buffer,
}

impl WaveletScratch {
    fn new(device: &wgpu::Device, size: u64, chunks: u32, depth: usize) -> Self {
        Self {
            key: (size, depth),
            first: storage(device, size),
            second: storage(device, size),
            detail: storage(device, size * depth as u64),
            statistics: storage(device, (u64::from(chunks) * 7 + 3) * 16 * depth as u64),
        }
    }
}

fn storage(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some("profiled denoise work buffer"),
        size,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    })
}

fn upload(device: &wgpu::Device, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("profiled denoise parameters"),
        contents,
        usage,
    })
}

fn compute(
    device: &wgpu::Device,
    pass: &mut wgpu::ComputePass<'_>,
    pipeline: &wgpu::ComputePipeline,
    uniform: &wgpu::Buffer,
    buffers: &[(u32, &wgpu::Buffer)],
    groups: [u32; 3],
) {
    let entries: Vec<_> = std::iter::once((0, uniform))
        .chain(buffers.iter().copied())
        .map(|(binding, buffer)| wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        })
        .collect();
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("profiled denoise buffers"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups(groups[0], groups[1], groups[2]);
}
