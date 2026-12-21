// SPDX-License-Identifier: GPL-3.0-or-later
use bytemuck::{Pod, Zeroable};
use lx_op_denoiseprofile::{
    Committed, Geometry,
    gpu::{Filter, prepare},
};
use wgpu::util::DeviceExt;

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
    padding: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BandParams {
    adjustment: [f32; 4],
    variance: f32,
    inv_variance: f32,
    band: u32,
    partials: u32,
}

/// Offscreen profiled denoise on packed linear camera RGBA storage buffers.
/// Process after demosaic and before camera-to-working-space color conversion.
pub struct DenoiseProfile {
    copy: wgpu::ComputePipeline,
    forward: wgpu::ComputePipeline,
    inverse: wgpu::ComputePipeline,
    nlm: wgpu::ComputePipeline,
    decompose: wgpu::ComputePipeline,
    partial_sums: wgpu::ComputePipeline,
    threshold: wgpu::ComputePipeline,
    accumulate: wgpu::ComputePipeline,
}

impl DenoiseProfile {
    pub fn new(device: &wgpu::Device) -> Self {
        const DEFAULT_POW: &str = "
fn denoise_pow(base: vec4<f32>, power: vec4<f32>) -> vec4<f32> {
    return pow(base, power);
}";
        let pow = if device.features().contains(wgpu::Features::SHADER_F64) {
            include_str!("denoiseprofile_pow.wgsl")
        } else {
            DEFAULT_POW
        };
        let source = format!("{}\n{pow}", include_str!("denoiseprofile.wgsl"));
        let source = source.as_str();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("profiled denoise"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = |entry, bindings: &[u32]| {
            let bindings: Vec<_> = std::iter::once(0)
                .chain(bindings.iter().copied())
                .map(|binding| (binding, matches!(binding, 1 | 4 | 5)))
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
                .contains(wgpu::Features::PASSTHROUGH_SHADERS)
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
            copy: pipeline("copy_pixels", &[1, 2]),
            forward: pipeline("forward", &[1, 2]),
            inverse: pipeline("inverse", &[1, 2, 4]),
            nlm: pipeline("nlm", &[1, 2, 5]),
            decompose: pipeline("decompose", &[1, 2, 3, 6]),
            partial_sums: pipeline("partial_sums", &[3, 6, 7]),
            threshold: pipeline("threshold", &[6, 7]),
            accumulate: pipeline("accumulate", &[2, 3, 6, 7]),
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
        let dispatch = [width.div_ceil(8), height.div_ceil(8)];
        if dispatch
            .into_iter()
            .any(|groups| groups > limits.max_compute_workgroups_per_dimension)
            || size > u64::from(limits.max_storage_buffer_binding_size)
            || input.size() != size
            || output.size() != size
        {
            return Err(GpuError::Message(
                "profiled denoise storage buffer extent is unsupported".into(),
            ));
        }

        let (filter, vst) = prepare(settings, geometry);
        let mut params = Params {
            extent: [width, height],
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
        if matches!(filter, Filter::Copy) {
            compute(
                device,
                encoder,
                &self.copy,
                &uniform,
                &[(1, input), (2, output)],
                dispatch,
            );
            return Ok(());
        }

        let first = storage(device, size);
        compute(
            device,
            encoder,
            &self.forward,
            &uniform,
            &[(1, input), (2, &first)],
            dispatch,
        );
        match filter {
            Filter::Nlm { offsets, .. } => {
                let shifts = upload(
                    device,
                    bytemuck::cast_slice(&offsets),
                    wgpu::BufferUsages::STORAGE,
                );
                compute(
                    device,
                    encoder,
                    &self.nlm,
                    &uniform,
                    &[(1, &first), (2, output), (5, &shifts)],
                    dispatch,
                );
            }
            Filter::Wavelets(bands) => {
                let second = storage(device, size);
                let detail = storage(device, size);
                let denoised = storage(device, size);
                let partials = count.div_ceil(128).min(1024);
                let statistics = storage(device, u64::from(partials + 1) * 16);
                let (mut current, mut coarse) = (&first, &second);
                for (band, constants) in bands.into_iter().enumerate() {
                    let band_uniform = upload(
                        device,
                        bytemuck::bytes_of(&BandParams {
                            adjustment: constants.adjustment,
                            variance: constants.variance,
                            inv_variance: constants.inv_variance,
                            band: band as u32,
                            partials,
                        }),
                        wgpu::BufferUsages::UNIFORM,
                    );
                    compute(
                        device,
                        encoder,
                        &self.decompose,
                        &uniform,
                        &[(1, current), (2, coarse), (3, &detail), (6, &band_uniform)],
                        dispatch,
                    );
                    compute(
                        device,
                        encoder,
                        &self.partial_sums,
                        &uniform,
                        &[(3, &detail), (6, &band_uniform), (7, &statistics)],
                        [partials, 1],
                    );
                    compute(
                        device,
                        encoder,
                        &self.threshold,
                        &uniform,
                        &[(6, &band_uniform), (7, &statistics)],
                        [1, 1],
                    );
                    compute(
                        device,
                        encoder,
                        &self.accumulate,
                        &uniform,
                        &[
                            (2, &denoised),
                            (3, &detail),
                            (6, &band_uniform),
                            (7, &statistics),
                        ],
                        dispatch,
                    );
                    std::mem::swap(&mut current, &mut coarse);
                }
                compute(
                    device,
                    encoder,
                    &self.inverse,
                    &uniform,
                    &[(1, &denoised), (2, output), (4, current)],
                    dispatch,
                );
            }
            Filter::Copy => unreachable!(),
        }
        Ok(())
    }
}

fn storage(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("profiled denoise work buffer"),
        size,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    })
}

fn upload(device: &wgpu::Device, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("profiled denoise parameters"),
        contents,
        usage,
    })
}

fn compute(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    uniform: &wgpu::Buffer,
    buffers: &[(u32, &wgpu::Buffer)],
    [width, height]: [u32; 2],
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
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups(width, height, 1);
}
