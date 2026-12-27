use lx_pipe::gpu::allocation::CheckedBuffer as _;
use crate::{display, masks::CoverageCache};
use lx_core::ImageF32;
use lx_mask::Shape;
use lx_pipe::gpu::Core;
use lx_semantic::masks::{Layer, Source};
use slint::{Rgba8Pixel, SharedPixelBuffer, wgpu_30::wgpu};
use std::sync::Arc;

pub enum Thumbnail {
    Texture(wgpu::Texture),
    Pixels(SharedPixelBuffer<Rgba8Pixel>),
}

pub struct MaskThumbnails {
    pub images: Vec<Thumbnail>,
    pub planes: Vec<Option<Arc<[f32]>>>,
}

#[derive(Default)]
pub(super) struct Thumbnails {
    guide: Option<Arc<ImageF32>>,
    coverage: CoverageCache,
    gpu: Option<Gpu>,
}

fn needs_photo(layers: &[Layer]) -> bool {
    layers.iter().any(|layer| {
        layer.refine > 0.0
            || layer.components.iter().any(|component| {
                matches!(
                    component.source,
                    Source::Details { .. }
                        | Source::Parametric { .. }
                        | Source::Geometry {
                            shape: Shape::Luminance { .. } | Shape::Color { .. }
                        }
                )
            })
    })
}

impl Thumbnails {
    pub(super) fn abandon_gpu(&mut self) {
        self.gpu = None;
    }

    pub(super) fn render(
        &mut self,
        image: Arc<ImageF32>,
        layers: &[Layer],
        rendered: Option<&CoverageCache>,
        lut: &display::EncodeLut,
    ) -> MaskThumbnails {
        if !self
            .guide
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &image))
        {
            if self
                .guide
                .as_ref()
                .is_none_or(|old| (old.w, old.h) != (image.w, image.h))
                || needs_photo(layers)
            {
                self.coverage = CoverageCache::default();
            }
            self.guide = Some(image.clone());
        }
        let size = [
            64 * image.w / image.w.max(image.h),
            64 * image.h / image.w.max(image.h),
        ]
        .map(|extent| extent.max(1));
        let samples: Vec<_> = (0..size[1])
            .flat_map(|y| (0..size[0]).map(move |x| [x, y]))
            .map(|[x, y]| {
                let sx = (2 * x + 1) * image.w / (2 * size[0]);
                let sy = (2 * y + 1) * image.h / (2 * size[1]);
                (sy * image.w + sx) as usize
            })
            .collect();
        let photo: Vec<_> = samples
            .iter()
            .flat_map(|&i| image.data[i * 4..i * 4 + 4].iter().copied())
            .collect();
        let mut encoded = vec![0; photo.len()];
        display::encode_pixels(&photo, 4, lut, &mut encoded);
        if !super::cpu_replay() && self.gpu.is_none() && crate::library_viewport::check_shared_device().is_ok() {
            self.gpu = crate::library_viewport::engine_core().map(Gpu::new);
        }
        let planes = self.coverage.planes(&image, layers, rendered);
        let images = planes
            .iter()
            .map(|plane| {
                let samples: Vec<[u32; 2]> = encoded
                    .chunks_exact(4)
                    .zip(&samples)
                    .map(|(color, &i)| {
                        let weight = plane.as_ref().map_or(0.0, |plane| plane[i]);
                        [
                            u32::from_le_bytes(color.try_into().unwrap()),
                            weight.to_bits(),
                        ]
                    })
                    .collect();
                match &self.gpu {
                    Some(gpu) => Thumbnail::Texture(gpu.render(size, &samples)),
                    None => {
                        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(size[0], size[1]);
                        for (pixel, [color, weight]) in
                            pixels.make_mut_slice().iter_mut().zip(samples)
                        {
                            let [r, g, b, _] = color.to_le_bytes();
                            let alpha = f32::from_bits(weight) * (154.0 / 255.0);
                            let blend = |base: u8, tint: u8| {
                                (f32::from(base) * (1.0 - alpha) + f32::from(tint) * alpha).round()
                                    as u8
                            };
                            *pixel = Rgba8Pixel {
                                r: blend(r, 239),
                                g: blend(g, 72),
                                b: blend(b, 101),
                                a: 255,
                            };
                        }
                        Thumbnail::Pixels(pixels)
                    }
                }
            })
            .collect();
        MaskThumbnails { images, planes }
    }
}

struct Gpu {
    core: Core,
    pipeline: wgpu::ComputePipeline,
}

impl Gpu {
    fn new(core: Core) -> Self {
        let shader = core
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Mask thumbnail"),
                source: wgpu::ShaderSource::Wgsl(include_str!("mask_thumbnails.wgsl").into()),
            });
        let pipeline = core
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Mask thumbnail"),
                layout: None,
                module: &shader,
                entry_point: Some("render"),
                compilation_options: Default::default(),
                cache: core.pipeline_cache.as_ref(),
            });
        Self { core, pipeline }
    }

    fn render(&self, [width, height]: [u32; 2], samples: &[[u32; 2]]) -> wgpu::Texture {
        let device = &self.core.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Mask thumbnail"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let input = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(samples),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        }
        self.core.queue.submit([encoder.finish()]);
        texture
    }
}
