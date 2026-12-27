// SPDX-License-Identifier: GPL-3.0-or-later
//! Resident one-channel RAW blending and mask preparation.

use crate::gpu::allocation::CheckedBuffer as _;
use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Params {
    extent: [u32; 2],
    input_offset: [u32; 2],
    input_width: u32,
    mode: u32,
    opacity: f32,
    invert: u32,
}

/// Geometry of a tightly packed output contained in the original input.
#[derive(Clone, Copy, Debug)]
pub struct RawBlendRegion {
    pub extent: [u32; 2],
    pub input_offset: [u32; 2],
    pub input_width: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum RawBlendLayout {
    Raw,
    Raw4,
}

pub struct RawBlendKernels {
    prepare_mask: wgpu::ComputePipeline,
    blend: wgpu::ComputePipeline,
    blend_raw4: wgpu::ComputePipeline,
    normal_with_mask: wgpu::ComputePipeline,
    normal_with_mask_aligned: wgpu::ComputePipeline,
}

impl RawBlendKernels {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("RAW blend"),
            source: wgpu::ShaderSource::Wgsl(include_str!("raw_blend.wgsl").into()),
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
            prepare_mask: pipeline("prepare_mask"),
            blend: pipeline("blend"),
            blend_raw4: pipeline("blend_raw4"),
            normal_with_mask: pipeline("normal_with_mask"),
            normal_with_mask_aligned: pipeline("normal_with_mask_aligned"),
        }
    }

    /// Refine a registered mask with normalized global opacity and complement.
    pub fn prepare_mask(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        extent: [u32; 2],
        opacity: f32,
        invert: bool,
        form: &wgpu::Buffer,
        weights: &wgpu::Buffer,
    ) {
        dispatch(
            device,
            encoder,
            &self.prepare_mask,
            Params {
                extent,
                opacity,
                invert: u32::from(invert),
                ..Default::default()
            },
            1,
            [(3, form), (4, weights)],
        );
    }

    /// Prepare a reusable binding for a fused single-channel RAW normal blend.
    /// Opacity is normalized. The prepared weight stays in the shader and the
    /// form buffer can be used by other consumers.
    pub fn bind_normal_with_mask(
        &self,
        device: &wgpu::Device,
        region: RawBlendRegion,
        opacity: f32,
        invert: bool,
        reverse: bool,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        form: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) -> impl Fn(&mut wgpu::CommandEncoder) + use<'_> {
        let params = Params {
            extent: region.extent,
            input_offset: region.input_offset,
            input_width: region.input_width,
            opacity,
            invert: u32::from(invert),
            mode: u32::from(reverse),
        };
        let aligned = (params.extent[0] | params.input_width | params.input_offset[0]) % 4 == 0;
        let (pipeline, pixels_per_group) = if aligned {
            (&self.normal_with_mask_aligned, 512)
        } else {
            (&self.normal_with_mask, 128)
        };
        let bindings = bind(
            device,
            pipeline,
            params,
            [(1, input), (2, processed), (3, form), (4, output)],
        );
        move |encoder| {
            if params.extent.contains(&0) {
                return;
            }
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(
                params.extent[0].div_ceil(pixels_per_group),
                params.extent[1],
                1,
            );
        }
    }

    /// Blend registered input, processed samples and weights into a distinct output.
    /// The mode is the serialized darktable mode with its optional reverse bit.
    /// For RAW4, all four channels use the same single-channel weight.
    pub fn blend(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        region: RawBlendRegion,
        mode: u32,
        layout: RawBlendLayout,
        input: &wgpu::Buffer,
        processed: &wgpu::Buffer,
        weights: &wgpu::Buffer,
        output: &wgpu::Buffer,
    ) {
        let (pipeline, lanes) = match layout {
            RawBlendLayout::Raw => (&self.blend, 1),
            RawBlendLayout::Raw4 => (&self.blend_raw4, 4),
        };
        dispatch(
            device,
            encoder,
            pipeline,
            Params {
                extent: region.extent,
                input_offset: region.input_offset,
                input_width: region.input_width,
                mode,
                ..Default::default()
            },
            lanes,
            [(1, input), (2, processed), (3, weights), (4, output)],
        );
    }
}

fn dispatch<const N: usize>(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    params: Params,
    lanes: u32,
    buffers: [(u32, &wgpu::Buffer); N],
) {
    if params.extent.contains(&0) {
        return;
    }
    let bindings = bind(device, pipeline, params, buffers);
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    let samples_per_row = params.extent[0]
        .checked_mul(lanes)
        .expect("RAW row size overflow");
    pass.dispatch_workgroups(
        samples_per_row.div_ceil(32),
        params.extent[1].div_ceil(4),
        1,
    );
}

fn bind<const N: usize>(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    params: Params,
    buffers: [(u32, &wgpu::Buffer); N],
) -> wgpu::BindGroup {
    let uniform = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("RAW blend parameters"),
        contents: bytemuck::bytes_of(&params),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mut entries = Vec::with_capacity(N + 1);
    entries.push(wgpu::BindGroupEntry {
        binding: 0,
        resource: uniform.as_entire_binding(),
    });
    entries.extend(buffers.map(|(binding, buffer)| wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }));
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("RAW blend buffers"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}
