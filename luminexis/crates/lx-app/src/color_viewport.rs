use lx_pipe::gpu::allocation::CheckedBuffer as _;
use bytemuck::{Pod, Zeroable};
use lx_pipe::gpu::Core;
use slint::wgpu_30::wgpu;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

const RADIUS: f32 = 0.86;
const FULL_CHROMA: f32 = 0.25;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Dot {
    xy: [f32; 2],
    rgb: u32,
}

impl Dot {
    pub(crate) fn new(hue: f64, chroma: f32, pixel: Rgba8Pixel) -> Self {
        let angle = (hue as f32).to_radians();
        let r = RADIUS * (chroma / FULL_CHROMA).clamp(0., 1.);
        Self {
            xy: [r * angle.sin(), -r * angle.cos()],
            rgb: u32::from_le_bytes([pixel.r, pixel.g, pixel.b, 160]),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Settings {
    size: f32,
    count: u32,
    half_sector: f32,
    radius: f32,
    nodes: [f32; 4],
}

pub(crate) struct Viewport {
    core: Core,
    grid: wgpu::RenderPipeline,
    cloud: wgpu::RenderPipeline,
}

impl Viewport {
    pub(crate) fn new(core: Core) -> Self {
        let shader = core
            .device
            .create_shader_module(wgpu::include_wgsl!("color_viewport.wgsl"));
        let pipeline = |vertex, fragment, buffers: &[Option<wgpu::VertexBufferLayout>], blend| {
            core.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(fragment),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vertex),
                        compilation_options: Default::default(),
                        buffers,
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: FORMAT,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
        };
        let grid = pipeline("grid_vertex", "grid_fragment", &[], None);
        let cloud = pipeline(
            "dot_vertex",
            "dot_fragment",
            &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Dot>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4],
            })],
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        Self { core, grid, cloud }
    }

    pub(crate) fn render(&self, size: u32, dots: &[Dot], nodes: &[f32]) -> wgpu::Texture {
        let device = &self.core.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Color analysis wheel"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut settings = Settings {
            size: size as f32,
            count: nodes.len() as u32,
            half_sector: (lx_chroma::harmony::SECTOR_HALF as f32).to_radians(),
            radius: RADIUS,
            nodes: [0.; 4],
        };
        for (dst, &node) in settings.nodes.iter_mut().zip(nodes) {
            *dst = node.to_radians();
        }
        let uniform = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&settings),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = |pipeline: &wgpu::RenderPipeline| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                }],
            })
        };
        let grid = bind(&self.grid);
        let cloud = bind(&self.cloud);
        let points = (!dots.is_empty()).then(|| {
            device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::cast_slice(dots),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let view = texture.create_view(&Default::default());
        let mut commands = device.create_command_encoder(&Default::default());
        {
            let mut pass = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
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
            pass.set_pipeline(&self.grid);
            pass.set_bind_group(0, &grid, &[]);
            pass.draw(0..3, 0..1);
            if let Some(points) = &points {
                pass.set_pipeline(&self.cloud);
                pass.set_bind_group(0, &cloud, &[]);
                pass.set_vertex_buffer(0, points.slice(..));
                pass.draw(0..6, 0..dots.len() as u32);
            }
        }
        self.core.queue.submit([commands.finish()]);
        texture
    }
}

/// Software Slint cannot import a wgpu texture. Draw the same coordinates at
/// device scale for the software harness and for systems without shared wgpu.
pub(crate) fn software(size: u32, dots: &[Dot], nodes: &[f32]) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    let data = buffer.make_mut_slice();
    let half = size as f32 / 2.;
    let px = 1. / half;
    for y in 0..size {
        for x in 0..size {
            let a = (x as f32 + 0.5) * px - 1.;
            let b = (y as f32 + 0.5) * px - 1.;
            let r = a.hypot(b);
            let hue = a.atan2(-b).to_degrees().rem_euclid(360.);
            let angle = nodes
                .iter()
                .map(|&node| lx_chroma::ang_diff(f64::from(hue), f64::from(node)).abs())
                .fold(f64::INFINITY, f64::min);
            let rgb = if (r - (RADIUS + 0.05)).abs() < 2. * px {
                [3., 1., 5.].map(|k| {
                    let wave = (hue / 60. + k).rem_euclid(6.);
                    (65. + 118. * (2. - (wave - 3.).abs()).clamp(0., 1.)) as u8
                })
            } else if r <= RADIUS
                && angle <= lx_chroma::harmony::SECTOR_HALF
                && (r > RADIUS - 0.024 || angle < 1.0 && r > 0.10)
            {
                [93, 141, 188]
            } else if r <= RADIUS
                && ((r % (RADIUS / 4.)).min(RADIUS / 4. - r % (RADIUS / 4.)) < px
                    || a.abs().min(b.abs()) < px * 0.58)
            {
                [51, 51, 51]
            } else if r <= RADIUS && angle <= lx_chroma::harmony::SECTOR_HALF {
                [28, 34, 41]
            } else {
                [26, 26, 26]
            };
            data[(y * size + x) as usize] = Rgba8Pixel {
                r: rgb[0],
                g: rgb[1],
                b: rgb[2],
                a: 255,
            };
        }
    }
    for dot in dots {
        let [x, y] = dot.xy.map(|v| ((v + 1.) * half).floor() as i32);
        let [r, g, b, a] = dot.rgb.to_le_bytes();
        let blend = |base, color| {
            ((u16::from(base) * (255 - u16::from(a)) + u16::from(color) * u16::from(a)) / 255) as u8
        };
        for dy in -1..=1 {
            for dx in -1..=1 {
                let ix = (x + dx).clamp(0, size as i32 - 1) as usize;
                let iy = (y + dy).clamp(0, size as i32 - 1) as usize;
                let p = &mut data[iy * size as usize + ix];
                (p.r, p.g, p.b) = (blend(p.r, r), blend(p.g, g), blend(p.b, b));
            }
        }
    }
    Image::from_rgba8(buffer)
}
