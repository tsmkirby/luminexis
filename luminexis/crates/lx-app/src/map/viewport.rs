use lx_pipe::gpu::allocation::CheckedBuffer as _;
use super::{
    Camera, Marker,
    data::{Earth, Geometry, Vertex},
    wrap,
};
use bytemuck::{Pod, Zeroable};
use lx_library::{Coordinate, MapCell};
use lx_pipe::gpu::Core;
use slint::wgpu_30::wgpu;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    size: [f32; 2],
    scale: f32,
    morph: f32,
    centre_lon: f32,
    centre_y: f32,
    sin_pitch: f32,
    cos_pitch: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Pin {
    xy: [f32; 2],
    style: [f32; 3],
    count: u32,
}

struct Mesh {
    buffer: wgpu::Buffer,
    batches: Vec<([i32; 2], std::ops::Range<u32>)>,
    len: u32,
}

impl Mesh {
    fn new(device: &wgpu::Device, geometry: Geometry) -> Self {
        let len = geometry.vertices.len() as u32;
        let buffer = device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Natural Earth geometry"),
            contents: bytemuck::cast_slice(&geometry.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Self {
            buffer,
            batches: geometry.batches,
            len,
        }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, camera: Camera, size: [f64; 2]) {
        if self.len == 0 {
            return;
        }
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        if camera.morph() < 1. {
            pass.draw(0..self.len, 0..1);
            return;
        }
        let [x, y] = camera.centre.mercator();
        let scale = camera.scale(size);
        let x_margin = size[0] / (2. * scale) + 3. / 360.;
        let y_margin = size[1] / (2. * scale);
        let south = Coordinate::from_mercator(x, y + y_margin).latitude() - 4.;
        let north = Coordinate::from_mercator(x, y - y_margin).latitude() + 4.;
        for &([lon, lat], ref range) in &self.batches {
            if f64::from(lat * 10) > north || f64::from(lat * 10 + 10) < south {
                continue;
            }
            let mid_lon = f64::from(lon * 10 + 5);
            if wrap((mid_lon + 180.) / 360. - x).abs() <= x_margin + 5. / 360. {
                pass.draw(range.clone(), 0..1);
            }
        }
    }
}

pub(crate) struct Viewport {
    core: Core,
    uniforms: wgpu::Buffer,
    bindings: wgpu::BindGroup,
    background: wgpu::RenderPipeline,
    fill: wgpu::RenderPipeline,
    coast: wgpu::RenderPipeline,
    border: wgpu::RenderPipeline,
    pin: wgpu::RenderPipeline,
    land: [Mesh; 2],
    lines: [[Mesh; 3]; 3],
    pin_buffer: wgpu::Buffer,
    pins: Vec<Pin>,
}

impl Viewport {
    pub fn new(core: Core, earth: Earth) -> Self {
        let device = &core.device;
        let shader = device.create_shader_module(wgpu::include_wgsl!("viewport.wgsl"));
        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Map camera"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<Uniform>() as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Map pipeline layout"),
            bind_group_layouts: &[Some(&bind_layout)],
            immediate_size: 0,
        });
        let pipeline =
            |vertex, fragment, topology, buffers: &[Option<wgpu::VertexBufferLayout>]| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(fragment),
                    layout: Some(&pipeline_layout),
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
                            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: Default::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let triangles = wgpu::PrimitiveTopology::TriangleList;
        let segments = wgpu::PrimitiveTopology::LineList;
        let ground = &[Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32],
        })];
        let background = pipeline("background_vertex", "background_fragment", triangles, &[]);
        let fill = pipeline("ground_vertex", "land_fragment", triangles, ground);
        let coast = pipeline("ground_vertex", "coast_fragment", segments, ground);
        let border = pipeline("ground_vertex", "border_fragment", segments, ground);
        let pin = pipeline(
            "pin_vertex",
            "pin_fragment",
            triangles,
            &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Pin>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x3, 2 => Uint32],
            })],
        );
        let uniforms = device.checked_buffer(&wgpu::BufferDescriptor {
            label: Some("Map camera"),
            size: size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Map camera"),
            layout: &bind_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let land = earth.land.map(|geometry| Mesh::new(device, geometry));
        let lines = earth
            .lines
            .map(|scale| scale.map(|geometry| Mesh::new(device, geometry)));
        let pin_buffer = pin_buffer(device, 1024);
        Self {
            core,
            uniforms,
            bindings,
            background,
            fill,
            coast,
            border,
            pin,
            land,
            lines,
            pin_buffer,
            pins: Vec::new(),
        }
    }

    pub fn render(
        &mut self,
        camera: Camera,
        size: [u32; 2],
        markers: &[Marker],
        selection: Option<MapCell>,
    ) -> wgpu::Texture {
        let size_f64 = size.map(f64::from);
        let (sin_pitch, cos_pitch) = camera.centre.latitude().to_radians().sin_cos();
        let uniform = Uniform {
            size: size.map(|side| side as f32),
            scale: camera.scale(size_f64) as f32,
            morph: camera.morph() as f32,
            centre_lon: camera.centre.longitude().to_radians() as f32,
            centre_y: camera.centre.mercator()[1] as f32,
            sin_pitch: sin_pitch as f32,
            cos_pitch: cos_pitch as f32,
        };
        self.core
            .queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniform));
        self.pins.clear();
        self.pins.extend(markers.iter().map(|marker| Pin {
            xy: marker.xy.map(|value| value as f32),
            style: [
                marker.radius as f32,
                marker.alpha as f32,
                u8::from(Some(marker.cell) == selection) as f32,
            ],
            count: marker.count,
        }));
        let pin_bytes = bytemuck::cast_slice(&self.pins);
        if pin_bytes.len() as u64 > self.pin_buffer.size() {
            self.pin_buffer = pin_buffer(
                &self.core.device,
                pin_bytes.len().next_power_of_two() / size_of::<Pin>() + 1,
            );
        }
        if !pin_bytes.is_empty() {
            self.core.queue.write_buffer(&self.pin_buffer, 0, pin_bytes);
        }
        let device = &self.core.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Map viewport"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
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
        let view = texture.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Map composition"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.bindings, &[]);
            pass.set_pipeline(&self.background);
            pass.draw(0..6, 0..1);
            let scale = if camera.zoom < 2.65 {
                0
            } else if camera.zoom < 4.5 {
                1
            } else {
                2
            };
            pass.set_pipeline(&self.fill);
            self.land[scale.min(1)].draw(&mut pass, camera, size_f64);
            let [coast, countries, regions] = &self.lines[scale];
            pass.set_pipeline(&self.coast);
            coast.draw(&mut pass, camera, size_f64);
            pass.set_pipeline(&self.border);
            countries.draw(&mut pass, camera, size_f64);
            regions.draw(&mut pass, camera, size_f64);
            if !self.pins.is_empty() {
                pass.set_pipeline(&self.pin);
                pass.set_vertex_buffer(0, self.pin_buffer.slice(..));
                pass.draw(0..6, 0..self.pins.len() as u32);
            }
        }
        self.core.queue.submit([encoder.finish()]);
        texture
    }
}

fn pin_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some("Map photo clusters"),
        size: (capacity * size_of::<Pin>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
