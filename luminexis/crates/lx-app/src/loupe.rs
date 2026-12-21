use slint::wgpu_30::wgpu;
use lx_pipe::gpu::Core;
use wgpu::util::DeviceExt;

pub const DEFAULT_SIZE: u32 = 640;
pub const SIZES: [u32; 4] = [320, 480, 640, 800];
const PAD: u32 = 12;
const GAP: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub diameter: u32,
    quadrant: usize,
}

/// Coordinates and diameters are in physical pixels. Reserve room for the shadow.
pub fn place(stage: [f32; 2], pointer: [f32; 2], size: u32, previous: Option<Placement>) -> Placement {
    let mut diameter = size.min((stage[0].min(stage[1]) - 2.0 * PAD as f32).max(1.0) as u32);
    loop {
        let extent = diameter as f32 + 2.0 * PAD as f32;
        let half = extent / 2.0;
        let offset = (diameter as f32 / 2.0 + GAP) * std::f32::consts::FRAC_1_SQRT_2;
        let signs = [[1., 1.], [-1., 1.], [1., -1.], [-1., -1.]];
        let candidate = |q: usize, distance: f32| {
            [pointer[0] + signs[q][0] * distance - half, pointer[1] + signs[q][1] * distance - half]
        };
        let room = signs.map(|sign| {
            let x = pointer[0] + sign[0] * offset - half;
            let y = pointer[1] + sign[1] * offset - half;
            x.min(y).min(stage[0] - x - extent).min(stage[1] - y - extent)
        });
        let clamp = |[x, y]: [f32; 2]| [x.round().clamp(0., (stage[0] - extent).max(0.)),
            y.round().clamp(0., (stage[1] - extent).max(0.))];
        let clearance = |[x, y]: [f32; 2]| {
            (x + half - pointer[0]).hypot(y + half - pointer[1]) - diameter as f32 / 2.0
        };
        let best = (0..4).rev().max_by(|&a, &b| room[a].total_cmp(&room[b])).unwrap();
        let quadrant = previous.map(|p| p.quadrant).filter(|&q| {
            if room[best] >= 0.0 { room[q] >= 0.0 && (q == 0 || room[0] < 8.0) }
            else { room[q] >= room[best] - 8.0 }
        }).or_else(|| (0..4).find(|&q| room[q] >= 0.0)).unwrap_or(best);
        let mut top_left = clamp(candidate(quadrant, offset));
        if clearance(top_left) < GAP - 1.0 {
            // A clamp may move the circle toward the pointer. Shift farther
            // along the chosen diagonal until the configured gap is restored.
            let mut low = offset;
            let mut high = stage[0].max(stage[1]) + extent;
            for _ in 0..12 {
                let middle = (low + high) / 2.0;
                if clearance(clamp(candidate(quadrant, middle))) >= GAP { high = middle; }
                else { low = middle; }
            }
            top_left = clamp(candidate(quadrant, high));
        }
        if clearance(top_left) >= 3. || diameter <= 32 {
            let [x, y] = top_left;
            return Placement { x, y, diameter, quadrant };
        }
        // A small stage may make the chosen size physically impossible without
        // obscuring the pointer. Reduce diameter only as much as necessary.
        diameter = diameter.saturating_sub(8).max(1);
    }
}

pub fn extent(diameter: u32) -> u32 { diameter + 2 * PAD }

/// The bridge renders full-resolution linear pixels on its CPU export path.
/// Encode once, in bounded row chunks, into a shared GPU-resident display texture.
pub(crate) fn upload(core: &Core, image: &lx_core::ImageF32, lut: &crate::display::EncodeLut) -> Result<wgpu::Texture, String> {
    crate::library_viewport::check_shared_device()?;
    let max = core.device.limits().max_texture_dimension_2d;
    if image.w > max || image.h > max { return Err("Full-resolution texture exceeds GPU limits".into()); }
    let texture = core.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Full resolution loupe source"),
        size: wgpu::Extent3d { width: image.w, height: image.h, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // Encode directly into one reusable staging chunk.
    let mut bytes = vec![0; image.w as usize * 4 * 64];
    for y in (0..image.h).step_by(64) {
        crate::library_viewport::check_shared_device()?;
        let rows = (image.h - y).min(64);
        let start = y as usize * image.w as usize * image.channels as usize;
        let end = start + rows as usize * image.w as usize * image.channels as usize;
        let out = &mut bytes[..rows as usize * image.w as usize * 4];
        crate::display::encode_pixels(&image.data[start..end], image.channels as usize, lut, out);
        core.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y, z: 0 }, aspect: wgpu::TextureAspect::All },
            out, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(image.w * 4), rows_per_image: Some(rows) },
            wgpu::Extent3d { width: image.w, height: rows, depth_or_array_layers: 1 });
        core.queue.submit([]);
    }
    Ok(texture)
}

#[derive(Clone)]
pub(crate) struct Renderer {
    core: Core,
    pipeline: wgpu::RenderPipeline,
}

static LOUPE_RENDERER: std::sync::OnceLock<Renderer> = std::sync::OnceLock::new();
static ZOOM_RENDERER: std::sync::OnceLock<Renderer> = std::sync::OnceLock::new();

pub(crate) fn prepare_renderers(core: Core) {
    LOUPE_RENDERER.get_or_init(|| Renderer::new(core.clone()));
    ZOOM_RENDERER.get_or_init(|| Renderer::zoom(core));
}

pub(crate) fn prepared_loupe() -> Option<Renderer> { LOUPE_RENDERER.get().cloned() }
pub(crate) fn prepared_zoom() -> Option<Renderer> { ZOOM_RENDERER.get().cloned() }

impl Renderer {
    pub fn new(core: Core) -> Self {
        Self::with_shader(core, include_str!("loupe.wgsl"))
    }

    pub fn zoom(core: Core) -> Self {
        Self::with_shader(core, include_str!("zoom.wgsl"))
    }

    fn with_shader(core: Core, shader_source: &str) -> Self {
        let device = &core.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Develop loupe"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Develop loupe"), layout: None,
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs"), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            multiview_mask: None, cache: core.pipeline_cache.as_ref(),
        });
        Self { core, pipeline }
    }

    pub fn render(&self, source: &wgpu::Texture, at: [f32; 2], diameter: u32, clipping: bool, surround: i32) -> Result<wgpu::Texture, String> {
        crate::library_viewport::check_shared_device()?;
        let size = extent(diameter);
        let params = [
            (at[0] * source.width() as f32).floor().clamp(0., source.width() as f32 - 1.),
            (at[1] * source.height() as f32).floor().clamp(0., source.height() as f32 - 1.),
            diameter as f32, if clipping { 1.0 } else { 0.0 },
            match surround { 0 => 5., 2 => 244., _ => 119. } / 255., 0., 0., 0.,
        ];
        self.draw(source, [size, size], &params)
    }

    pub fn render_zoom(&self, source: &wgpu::Texture, size: [u32; 2], rect: [f32; 4], clipping: bool) -> Result<wgpu::Texture, String> {
        self.draw(source, size, &[rect[0], rect[1], rect[2], rect[3], if clipping { 1. } else { 0. }, 0., 0., 0.])
    }

    fn draw(&self, source: &wgpu::Texture, size: [u32; 2], params: &[f32]) -> Result<wgpu::Texture, String> {
        crate::library_viewport::check_shared_device()?;
        let device = &self.core.device;
        let max = device.limits().max_texture_dimension_2d;
        if size[0] == 0 || size[1] == 0 || size[0] > max || size[1] > max { return Err("Viewport texture exceeds GPU limits".into()); }
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Loupe sample"), contents: bytemuck::cast_slice(params), usage: wgpu::BufferUsages::UNIFORM,
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Loupe presentation"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let source_view = source.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&source_view) },
                wgpu::BindGroupEntry { binding: 1, resource: uniform.as_entire_binding() }],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.core.queue.submit([encoder.finish()]);
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flips_and_stays_in_stage() {
        let stage = [1800., 1400.];
        for (point, quadrant) in [([10.,10.],0), ([1790.,10.],1), ([10.,1390.],2), ([1790.,1390.],3),
            ([900.,10.],0), ([1790.,700.],1), ([10.,700.],0), ([900.,1390.],2)] {
            let p = place(stage, point, 640, None);
            assert_eq!(p.quadrant, quadrant);
            assert!(p.x >= 0. && p.y >= 0. && p.x + extent(p.diameter) as f32 <= stage[0] && p.y + extent(p.diameter) as f32 <= stage[1]);
        }
    }
    #[test]
    fn retains_size_on_normal_stage_and_keeps_pointer_clear() {
        for (stage, point) in [([1576., 846.], [788., 423.]), ([1200., 720.], [600., 360.])] {
            let p = place(stage, point, 640, None);
            let half = extent(p.diameter) as f32 / 2.0;
            assert!((p.x + half - point[0]).hypot(p.y + half - point[1]) >= p.diameter as f32 / 2.0);
            if stage[0] == 1576. { assert_eq!(p.diameter, 640); }
        }
    }

    #[test]
    fn sample_exact_source_pixels() {
        let core = Core::headless().expect("GPU device");
        let dimensions = wgpu::Extent3d { width: 256, height: 256, depth_or_array_layers: 1 };
        let source = core.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Known pixel pattern"), size: dimensions,
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let pattern: Vec<u8> = (0..256).flat_map(|y| (0..256).flat_map(move |x| [x as u8, y as u8, (x ^ y) as u8, 255])).collect();
        core.queue.write_texture(source.as_image_copy(), &pattern,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1024), rows_per_image: Some(256) }, dimensions);
        let renderer = Renderer::new(core.clone());
        let target = renderer.render(&source, [0.5, 0.25], 64, false, 1).unwrap();
        let pixels = readback(&core, &target).unwrap();
        let center = extent(64) / 2;
        for (dx, dy) in [(0, 0), (1, 1), (-10, 9), (10, -9), (11, 10), (31, 0)] {
            let x = (center as i32 + dx) as usize;
            let y = (center as i32 + dy) as usize;
            let index = (y * extent(64) as usize + x) * 4;
            let sx = (128 + dx) as u8;
            let sy = (64 + dy) as u8;
            assert_eq!(&pixels[index..index+4], &[sx, sy, sx ^ sy, 255]);
        }
        let dark = ((center * extent(64) + center + 32) * 4) as usize;
        let light = dark + 4;
        assert_eq!(&pixels[dark..dark + 4], &[25, 25, 25, 255]);
        assert_eq!(&pixels[light..light + 4], &[209, 209, 209, 255]);
        assert!(pixels[3] < 8, "transparent outside circle");

        for (mode, level) in [(0, 5), (1, 119), (2, 244)] {
            let edge = renderer.render(&source, [0., 0.], 64, true, mode).unwrap();
            let rgba = readback(&core, &edge).unwrap();
            let i = ((center - 10) * extent(64) + center - 10) as usize * 4;
            assert_eq!(&rgba[i..i+4], &[level, level, level, 255]);
        }

        // Tiny viewport gate: validate the full-source shader before real RAWs.
        let zoom = Renderer::zoom(core.clone());
        let target = zoom.render_zoom(&source, [32, 32], [-128., -64., 256., 256.], false).unwrap();
        let pixels = readback(&core, &target).unwrap();
        assert_eq!(&pixels[..4], &[128, 64, 192, 255]);
        let target = zoom.render_zoom(&source, [32, 32], [-512., -256., 1024., 1024.], false).unwrap();
        let pixels = readback(&core, &target).unwrap();
        assert_eq!(&pixels[..4], &[128, 64, 192, 255]);
        assert_eq!(&pixels[12..16], &[128, 64, 192, 255]);
        assert_eq!(&pixels[16..20], &[129, 64, 193, 255]);
        let target = zoom.render_zoom(&source, [32, 32], [0., 0., 128., 128.], false).unwrap();
        let pixels = readback(&core, &target).unwrap();
        assert!((pixels[4] as i32 - 3).abs() <= 1);
        assert!((pixels[5] as i32 - 1).abs() <= 1);
        let target = zoom.render_zoom(&source, [32, 32], [0., 0., 256., 256.], true).unwrap();
        let pixels = readback(&core, &target).unwrap();
        assert!(pixels[2] > pixels[0], "shadow clipping is blue");
    }

}
/// Test and screenshot helper. Readback is deliberately outside the display path.
pub(crate) fn readback(core: &Core, texture: &wgpu::Texture) -> Result<Vec<u8>, String> {
    let stride = (texture.width() * 4).div_ceil(256) * 256;
    let buf = core.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Offscreen loupe verification"),
        size: u64::from(stride) * u64::from(texture.height()),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = core.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo { buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(texture.height()) } },
        texture.size());
    let submission = core.queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buf.slice(..).map_async(wgpu::MapMode::Read, move |r| { let _ = tx.send(r); });
    core.device.poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(std::time::Duration::from_secs(5)) })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(5)).map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let map = buf.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
    Ok(map.chunks_exact(stride as usize).flat_map(|r| r[..texture.width() as usize * 4].iter().copied()).collect())
}
