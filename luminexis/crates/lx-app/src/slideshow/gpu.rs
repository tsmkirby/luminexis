use lx_core::ImageF32;
use lx_pipe::gpu::Core;
use slint::wgpu_30::wgpu;

const SRGB: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const RGBA: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn extent([width, height]: [u32; 2]) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

pub(super) fn upload(core: &Core, image: ImageF32) -> crate::export::Result<wgpu::Texture> {
    if image.w == 0
        || image.h == 0
        || image.channels != 4
        || image.data.len() != image.w as usize * image.h as usize * 4
    {
        return Err("Invalid slideshow frame".into());
    }
    // Export supplied sRGB pixels. A single upload prepares them for all
    // playback frames. The sRGB texture decodes to linear light when sampled.
    let mut rgba = Vec::with_capacity(image.data.len());
    for pixel in image.data.chunks_exact(4) {
        rgba.extend(
            pixel[..3]
                .iter()
                .map(|v| (v.clamp(0., 1.) * 255.).round() as u8),
        );
        rgba.push(255);
    }
    let size = extent([image.w, image.h]);
    let texture = core.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Slideshow resident slide"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SRGB,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    core.queue.write_texture(
        texture.as_image_copy(),
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * image.w),
            rows_per_image: None,
        },
        size,
    );
    // Publish the upload independently of the presentation loop.
    core.queue.submit([]);
    Ok(texture)
}

pub(crate) struct Compositor {
    pub core: Core,
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    output: Option<wgpu::Texture>,
}

impl Compositor {
    pub fn new(core: Core) -> Self {
        let device = &core.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("fade.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Slideshow cross-fade"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SRGB,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        use lx_pipe::gpu::allocation::CheckedBuffer as _;
        let uniform = device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some("Slideshow fade parameters"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            core,
            pipeline,
            sampler,
            uniform,
            output: None,
        }
    }

    /// Submit a frame without reading or waiting for GPU pixels. Slint
    /// presents the same texture from the same queue.
    pub fn present(
        &mut self,
        size: [u32; 2],
        current: &wgpu::Texture,
        next: &wgpu::Texture,
        progress: f32,
        backdrop: slint::Color,
    ) -> Option<wgpu::Texture> {
        let device = &self.core.device;
        let new_output = self
            .output
            .as_ref()
            .is_none_or(|tex| tex.size() != extent(size));
        if new_output {
            self.output = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Slideshow presentation"),
                size: extent(size),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: RGBA,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[SRGB],
            }));
        }
        let output = self.output.as_ref().unwrap();
        let view = output.create_view(&wgpu::TextureViewDescriptor {
            format: Some(SRGB),
            ..Default::default()
        });
        let current = current.create_view(&Default::default());
        let next = next.create_view(&Default::default());
        let linear = |channel| {
            let v = f32::from(channel) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let params = [
            size[0] as f32,
            size[1] as f32,
            progress,
            0.,
            linear(backdrop.red()),
            linear(backdrop.green()),
            linear(backdrop.blue()),
            1.,
        ];
        self.core
            .queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&params));
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Slideshow fade inputs"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&current),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&next),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.draw(0..3, 0..1);
        }
        self.core.queue.submit([encoder.finish()]);
        new_output.then(|| output.clone())
    }
}
