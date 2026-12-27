// SPDX-License-Identifier: GPL-3.0-or-later
//! Single-band decomposition and synthesis for profiled denoise on the GPU.

use crate::gpu::allocation::CheckedBuffer as _;
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    extent: [u32; 2],
    band: u32,
    inv_sigma2: f32,
    threshold: [f32; 4],
}

/// Band kernels consume tightly packed RGBA f32 storage buffers. Callers own
/// the variance reduction, transforms and order of the bands.
pub struct DenoiseWaveletKernels {
    decompose: wgpu::ComputePipeline,
    synthesize: wgpu::ComputePipeline,
}

impl DenoiseWaveletKernels {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("profiled denoise wavelet bands"),
            source: wgpu::ShaderSource::Wgsl(include_str!("denoiseprofile_wavelet.wgsl").into()),
        });
        let pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            decompose: pipeline("decompose"),
            synthesize: pipeline("synthesize"),
        }
    }

    /// Decompose a variance-stabilized image into coarse and detail buffers.
    pub fn decompose(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        band: u32,
        inv_sigma2: f32,
        input: &wgpu::Buffer,
        coarse: &wgpu::Buffer,
        detail: &wgpu::Buffer,
    ) {
        assert!(band < 7);
        dispatch(
            device,
            encoder,
            &self.decompose,
            Params {
                extent,
                band,
                inv_sigma2,
                threshold: [0.0; 4],
            },
            [(1, input), (2, coarse), (3, detail)],
        );
    }

    /// Add thresholded detail to the next coarser band, with unit boost.
    pub fn synthesize(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        threshold: [f32; 4],
        coarse: &wgpu::Buffer,
        detail: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) {
        dispatch(
            device,
            encoder,
            &self.synthesize,
            Params {
                extent,
                band: 0,
                inv_sigma2: 0.0,
                threshold,
            },
            [(1, coarse), (2, output), (4, detail)],
        );
    }
}

fn dispatch(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    params: Params,
    buffers: [(u32, &wgpu::Buffer); 3],
) {
    if params.extent.contains(&0) {
        return;
    }
    let uniform = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("profiled denoise band parameters"),
        contents: bytemuck::bytes_of(&params),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mut entries = Vec::with_capacity(4);
    entries.push(wgpu::BindGroupEntry {
        binding: 0,
        resource: uniform.as_entire_binding(),
    });
    entries.extend(buffers.map(|(binding, buffer)| wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }));
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("profiled denoise band buffers"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.dispatch_workgroups(
        params.extent[0].div_ceil(8),
        params.extent[1].div_ceil(8),
        1,
    );
}
