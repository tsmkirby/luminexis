use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, build_stage_with_rounding, copy_readback, f32_from_bytes,
    param_buffer, read_bytes, readback_buffer,
};
use crate::gpu::pipe::stages::run::bind_at;

const ATROUS: &str = include_str!("../atrous.wgsl");
const HAZE: &str = include_str!("../hazeremoval.wgsl");

/// Above this side length the filters use less memory and shorter submissions,
/// at the price of a wavelet cache. The arithmetic is the same.
const LARGE_SIDE: u32 = 8192;

#[derive(Default)]
pub(super) struct Kernels {
    ambient: Option<[StagePipe; 5]>,
    texture: Option<[StagePipe; 3]>,
    texture_bands: Vec<lx_op_atrous::Band>,
    atrous: Option<[StagePipe; 2]>,
    haze: Option<[StagePipe; 6]>,
    haze_cpu: Option<[StagePipe; 6]>,
    atrous_cpu: Option<[StagePipe; 3]>,
    inputs: Inputs,
    alternate: Inputs,
    full: bool,
}

#[derive(Default)]
struct Inputs {
    wavelets: Option<Wavelets>,
    haze_input: Option<HazeInput>,
    clarity_input: Option<ResidentInput>,
    readback: Option<wgpu::Buffer>,
}

struct ResidentInput {
    pixels: std::sync::Arc<Vec<f32>>,
    extent: [u32; 2],
    buffer: wgpu::Buffer,
}

impl ResidentInput {
    fn matches(&self, input: &[f32], extent: [u32; 2]) -> bool {
        self.extent == extent
            && (std::ptr::eq(self.pixels.as_slice(), input)
                || bytemuck::cast_slice::<_, u8>(&self.pixels) == bytemuck::cast_slice::<_, u8>(input))
    }
}

struct HazeInput {
    image: ResidentInput,
    radius: usize,
    compatibility: bool,
    exact: bool,
    model: lx_op_hazeremoval::Ambient,
}

struct Wavelets {
    pixels: Vec<f32>,
    extent: [u32; 2],
    sharpness: Vec<u32>,
    coarse: wgpu::Buffer,
    detail: Vec<wgpu::Buffer>,
    params: Vec<wgpu::Buffer>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AtrousParams {
    extent: [u32; 2],
    step: u32,
    sharpness: f32,
    threshold: [f32; 4],
    boost: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HazeParams {
    extent: [u32; 2],
    radius: u32,
    mode: u32,
    ambient: [f32; 3],
    strength: f32,
    floor: f32,
    _pad: u32,
    origin: [u32; 2],
    tile: [u32; 2],
    target: [u32; 2],
    inverse_light: [f32; 3],
    _end: f32,
}

fn kernel(device: &wgpu::Device, source: &str, entry: &str, bindings: &[(u32, bool)]) -> StagePipe {
    build_stage_with_rounding(device, entry, source, entry, bindings, true)
}

fn encode(
    encoder: &mut wgpu::CommandEncoder,
    device: &wgpu::Device,
    kernel: &StagePipe,
    resources: &[(u32, &wgpu::Buffer)],
    groups: [u32; 2],
) {
    let group = bind_at(device, &kernel.layout, resources);
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
    pass.set_pipeline(&kernel.pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups(groups[0], groups[1], 1);
}

impl GpuPipe {
    pub(crate) fn presence_fits(&self, w: u32, h: u32, haze: bool) -> bool {
        let limits = self.core.device.limits();
        let limit = limits.max_buffer_size.min(u64::from(limits.max_storage_buffer_binding_size));
        let groups = limits.max_compute_workgroups_per_dimension;
        if w == 0 || h == 0 || w.max(h).div_ceil(8) > groups { return false; }
        let pixels = u64::from(w) * u64::from(h);
        let bytes = u64::from(super::super::layout::row_stride(w)) * u64::from(h) * 16;
        bytes <= limit && (!haze || (pixels.div_ceil(4096) <= u64::from(groups)
            && u64::from(w.min(576)) * u64::from(h.min(576)) * 64 <= limit))
    }

    pub(super) fn texture_pipelines(&mut self) -> [StagePipe; 3] {
        let device = &self.core.device;
        self.presence.texture.get_or_insert_with(|| {
            const SOURCE: &str = concat!(include_str!("../atrous.wgsl"), include_str!("../texture.wgsl"));
            [
                kernel(device, SOURCE, "extract_l", &[(0, true), (4, true), (6, false)]),
                kernel(device, SOURCE, "texture_band", &[(4, true), (5, true), (6, false), (7, false)]),
                kernel(device, SOURCE, "restore_l", &[(1, false), (4, true), (5, true), (7, false)]),
            ]
        }).clone()
    }

    pub(crate) fn set_texture_bands(&mut self, bands: Vec<lx_op_atrous::Band>) {
        if !bands.is_empty() || !self.presence.texture_bands.is_empty() {
            self.plan.touch(super::Stage::ColorEqual);
        }
        self.presence.texture_bands = bands;
    }

    // The uniform Lab L blend discards chroma details. Keep a pair of L
    // planes and accumulate each band's detail in decomposition order.
    pub(super) fn run_texture(&mut self) -> Result<(), GpuError> {
        if self.presence.texture_bands.is_empty() { return Ok(()); }
        let (w, h, stride) = (self.width, self.height, self.stride);
        let image = self.images.as_ref().unwrap().exposure.clone();
        self.convert_export_lab_in_place(&image, [w, h, stride, 0], 2);
        self.texture_lab(&image, [w, h, stride])?;
        self.convert_export_lab_in_place(&image, [w, h, stride, 0], 1);
        Ok(())
    }

    fn texture_lab(&mut self, image: &wgpu::Buffer, [w, h, stride]: [u32; 3]) -> Result<(), GpuError> {
        let bytes = u64::from(w) * u64::from(h) * 4;
        let device = self.core.device.clone();
        let [extract, band, restore] = self.texture_pipelines();
        let mut src = self.pooled("Texture L", bytes);
        let mut dst = self.pooled("Texture coarse L", bytes);
        // Borrow a released colour plane for the accumulator. The other
        // two planes are exactly the size of Clarity's finest levels.
        let detail = self.pooled_at_least("Texture accumulated L", bytes);
        let rows = (2_000_000 / w / 8).max(1) * 8;
        let result: Result<(), GpuError> = (|| {
            for (level, b) in self.presence.texture_bands.iter().enumerate() {
                for y in (0..h).step_by(rows as usize) {
                    crate::cancel::check_gpu()?;
                    let words = [w, h, stride, y, 1 << level, b.sharpness.to_bits(),
                        b.threshold[0].to_bits(), b.boost[0].to_bits()];
                    let params = param_buffer(&device, "Texture L band", 32);
                    self.core.queue.write_buffer(&params, 0, bytemuck::cast_slice(&words));
                    let groups = [w.div_ceil(8), (h - y).min(rows).div_ceil(8)];
                    let mut encoder = device.create_command_encoder(&Default::default());
                    // Extract the whole first level before any halo can read it.
                    if level == 0 && y == 0 {
                        encode(&mut encoder, &device, &extract, &[(0, image), (4, &params), (6, &src)],
                            [groups[0], h.div_ceil(8)]);
                    }
                    encode(&mut encoder, &device, &band,
                        &[(4, &params), (5, &src), (6, &dst), (7, &detail)], groups);
                    if level + 1 == self.presence.texture_bands.len() {
                        encode(&mut encoder, &device, &restore,
                            &[(1, image), (4, &params), (5, &dst), (7, &detail)], groups);
                    }
                    self.core.queue.submit([encoder.finish()]);
                }
                std::mem::swap(&mut src, &mut dst);
            }
            Ok(())
        })();
        for buf in [src, dst, detail] {
            let size = buf.size();
            self.pool.recycle(buf, size, IMAGE);
        }
        result
    }

    /// The Texture bands of Develop on a resident Lab picture. The timed span
    /// includes a copy of the input, because the stage works in place.
    #[doc(hidden)]
    pub fn bench_resident_texture(
        &mut self, input: &[f32], extent: [u32; 2], params: &lx_op_atrous::Params, frame: lx_op_atrous::Frame,
    ) -> Result<(std::time::Duration, Vec<f32>), GpuError> {
        let [w, h] = extent;
        let previous = std::mem::replace(&mut self.presence.texture_bands, lx_op_atrous::bands(params, frame));
        let result = self.bench_resident_rgba(input, extent, extent, |pipe, src| {
            let image = pipe.pooled("Texture benchmark picture", src.size());
            let mut encoder = pipe.core.device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(src, 0, &image, 0, src.size());
            pipe.core.queue.submit([encoder.finish()]);
            pipe.texture_lab(&image, [w, h, w])?;
            Ok(image)
        });
        self.presence.texture_bands = previous;
        result
    }

    /// Dehaze as Develop runs it, with the ambient estimate on the device.
    #[doc(hidden)]
    pub fn bench_resident_haze(
        &mut self, input: &[f32], extent: [u32; 2], params: lx_op_hazeremoval::Params, scale: f32, input_scale: f32,
    ) -> Result<(std::time::Duration, Vec<f32>), GpuError> {
        let (radius, guide) = params.radii(scale, input_scale);
        let config = HazeParams {
            extent, radius: radius as u32, strength: params.strength, floor: params.distance,
            ..bytemuck::Zeroable::zeroed()
        };
        self.bench_resident_rgba(input, extent, extent,
            |pipe, src| Ok(pipe.haze_buffer(src, config, guide, true, true, None)))
    }

    /// Contrast equalizer with the shipped OpenCL decomposition and synthesis order.
    pub fn eval_atrous(
        &mut self,
        input: &[f32],
        params: &lx_op_atrous::Params,
        frame: lx_op_atrous::Frame,
    ) -> Result<Vec<f32>, GpuError> {
        let width = u32::try_from(frame.width)
            .map_err(|_| GpuError::Message("invalid Atrous width".into()))?;
        let height = u32::try_from(frame.height)
            .map_err(|_| GpuError::Message("invalid Atrous height".into()))?;
        let bytes = self.presence_extent(input, width, height, 1)?;
        let bands = lx_op_atrous::bands(params, frame);
        if bands.is_empty() {
            return Ok(input.to_vec());
        }
        let device = self.core.device.clone();
        let pipes = self
            .presence
            .atrous
            .get_or_insert_with(|| {
                ["decompose", "synthesize"].map(|entry| {
                    kernel(
                        &device,
                        ATROUS,
                        entry,
                        &[(0, true), (1, false), (2, false), (3, true)],
                    )
                })
            })
            .clone();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let image = self.pooled("Atrous input", bytes);
        self.core
            .queue
            .write_buffer(&image, 0, bytemuck::cast_slice(input));
        let mut src = image;
        let mut dst = self.pooled("Atrous coarse", bytes);
        let detail: Vec<_> = bands
            .iter()
            .map(|_| self.pooled("Atrous detail", bytes))
            .collect();
        let params: Vec<_> = bands
            .iter()
            .enumerate()
            .map(|(i, band)| {
                let p = AtrousParams {
                    extent: [width, height],
                    step: 1 << i,
                    sharpness: band.sharpness,
                    threshold: band.threshold,
                    boost: band.boost,
                };
                let buf = param_buffer(&device, "Atrous band", size_of::<AtrousParams>() as u64);
                self.core
                    .queue
                    .write_buffer(&buf, 0, bytemuck::bytes_of(&p));
                buf
            })
            .collect();
        let groups = [width.div_ceil(8), height.div_ceil(8)];
        for i in 0..bands.len() {
            encode(
                &mut encoder,
                &device,
                &pipes[0],
                &[(0, &src), (1, &dst), (2, &detail[i]), (3, &params[i])],
                groups,
            );
            std::mem::swap(&mut src, &mut dst);
        }
        for i in (0..bands.len()).rev() {
            encode(
                &mut encoder,
                &device,
                &pipes[1],
                &[(0, &src), (1, &dst), (2, &detail[i]), (3, &params[i])],
                groups,
            );
            std::mem::swap(&mut src, &mut dst);
        }
        self.core.queue.submit([encoder.finish()]);
        let output = read_bytes(&self.core, &src, bytes).map(|data| f32_from_bytes(&data));
        self.pool.recycle(src, bytes, IMAGE);
        self.pool.recycle(dst, bytes, IMAGE);
        for buffer in detail {
            self.pool.recycle(buffer, bytes, IMAGE);
        }
        output
    }

    /// Release the resident document inputs when the worker changes images.
    pub fn clear_presence_inputs(&mut self) {
        self.clear_ai_inputs();
        for inputs in [
            std::mem::take(&mut self.presence.inputs),
            std::mem::take(&mut self.presence.alternate),
        ] {
            if let Some(cache) = inputs.wavelets {
                self.recycle_wavelets(cache);
            }
            for image in [
                inputs.haze_input.map(|cache| cache.image),
                inputs.clarity_input,
            ]
            .into_iter()
            .flatten()
            {
                self.recycle_presence_buffer(image.buffer);
            }
        }
        self.presence.full = false;
    }

    fn recycle_wavelets(&mut self, cache: Wavelets) {
        self.recycle_presence_buffer(cache.coarse);
        for buffer in cache.detail {
            self.recycle_presence_buffer(buffer);
        }
    }

    fn recycle_presence_buffer(&mut self, buffer: wgpu::Buffer) {
        let bytes = buffer.size();
        self.pool.recycle(buffer, bytes, IMAGE);
    }

    pub(crate) fn select_presence_resolution(&mut self, full: bool) {
        if self.presence.full != full {
            std::mem::swap(&mut self.presence.inputs, &mut self.presence.alternate);
            self.presence.full = full;
        }
    }

    fn read_presence(&mut self, output: &wgpu::Buffer, bytes: u64) -> Result<Vec<f32>, GpuError> {
        if self
            .presence
            .inputs
            .readback
            .as_ref()
            .is_none_or(|buffer| buffer.size() != bytes)
        {
            self.presence.inputs.readback = Some(readback_buffer(&self.core, bytes));
        }
        let staging = self
            .presence
            .inputs
            .readback
            .as_ref()
            .expect("Presence readback");
        copy_readback(&self.core, output, staging, bytes, f32_from_bytes)
    }

    fn resident_presence_input(
        &mut self,
        pixels: std::sync::Arc<Vec<f32>>,
        extent: [u32; 2],
        bytes: u64,
    ) -> ResidentInput {
        let buffer = self.pooled("Presence input", bytes);
        self.core
            .queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(&pixels));
        ResidentInput {
            pixels,
            extent,
            buffer,
        }
    }

    /// The Develop Texture path follows the CPU tap approximation and adds
    /// details in ascending band order before adding the residual.
    pub fn develop_atrous(
        &mut self,
        input: &[f32],
        params: &lx_op_atrous::Params,
        frame: lx_op_atrous::Frame,
    ) -> Result<Vec<f32>, GpuError> {
        let width = u32::try_from(frame.width)
            .map_err(|_| GpuError::Message("invalid Atrous width".into()))?;
        let height = u32::try_from(frame.height)
            .map_err(|_| GpuError::Message("invalid Atrous height".into()))?;
        let extent = [width, height];
        let bytes = self.presence_extent(input, width, height, 1)?;
        let bands = lx_op_atrous::bands(params, frame);
        if bands.is_empty() {
            return Ok(input.to_vec());
        }
        let device = self.core.device.clone();
        let [decompose, accumulate, finish] = self
            .presence
            .atrous_cpu
            .get_or_insert_with(|| {
                [
                    kernel(
                        &device,
                        ATROUS,
                        "decompose_cpu",
                        &[(0, true), (1, false), (2, false), (3, true)],
                    ),
                    kernel(
                        &device,
                        ATROUS,
                        "accumulate_cpu",
                        &[(1, false), (2, false), (3, true)],
                    ),
                    kernel(
                        &device,
                        ATROUS,
                        "finish_cpu",
                        &[(0, true), (1, false), (3, true)],
                    ),
                ]
            })
            .clone();

        let sharpness: Vec<_> = bands.iter().map(|band| band.sharpness.to_bits()).collect();
        let groups = [width.div_ceil(8), height.div_ceil(8)];
        if width.max(height) > LARGE_SIDE {
            return self.develop_atrous_large(
                input, &bands, extent, bytes, [&decompose, &accumulate, &finish],
            );
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let cache_hit = self.presence.inputs.wavelets.as_ref().is_some_and(|cache| {
            extent == cache.extent
                && sharpness == cache.sharpness
                && bytemuck::cast_slice::<_, u8>(input)
                    == bytemuck::cast_slice::<_, u8>(&cache.pixels)
        });
        let mut scratch = None;
        if !cache_hit {
            if let Some(old) = self.presence.inputs.wavelets.take() {
                self.recycle_wavelets(old);
            }
            let mut src = self.pooled("Texture input", bytes);
            let mut dst = self.pooled("Texture coarse", bytes);
            self.core
                .queue
                .write_buffer(&src, 0, bytemuck::cast_slice(input));
            let mut detail = Vec::with_capacity(bands.len());
            let mut params = Vec::with_capacity(bands.len());
            for (i, band) in bands.iter().enumerate() {
                let layer = self.pooled("Texture detail", bytes);
                let uniform =
                    param_buffer(&device, "Texture band", size_of::<AtrousParams>() as u64);
                self.core.queue.write_buffer(
                    &uniform,
                    0,
                    bytemuck::bytes_of(&AtrousParams {
                        extent,
                        step: 1 << i,
                        sharpness: band.sharpness,
                        threshold: band.threshold,
                        boost: band.boost,
                    }),
                );
                encode(
                    &mut encoder,
                    &device,
                    &decompose,
                    &[(0, &src), (1, &dst), (2, &layer), (3, &uniform)],
                    groups,
                );
                std::mem::swap(&mut src, &mut dst);
                detail.push(layer);
                params.push(uniform);
            }
            self.presence.inputs.wavelets = Some(Wavelets {
                pixels: input.to_vec(),
                extent,
                sharpness,
                coarse: src,
                detail,
                params,
            });
            scratch = Some(dst);
        }
        let output = self.pooled("Texture output", bytes);
        encoder.clear_buffer(&output, 0, Some(bytes));
        let cache = self
            .presence
            .inputs
            .wavelets
            .as_ref()
            .expect("Texture decomposition");
        for (i, (layer, uniform)) in cache.detail.iter().zip(&cache.params).enumerate() {
            if cache_hit {
                let band = bands[i];
                self.core.queue.write_buffer(
                    uniform,
                    0,
                    bytemuck::bytes_of(&AtrousParams {
                        extent,
                        step: 1 << i,
                        sharpness: band.sharpness,
                        threshold: band.threshold,
                        boost: band.boost,
                    }),
                );
            }
            encode(
                &mut encoder,
                &device,
                &accumulate,
                &[(1, &output), (2, layer), (3, uniform)],
                groups,
            );
        }
        encode(
            &mut encoder,
            &device,
            &finish,
            &[(0, &cache.coarse), (1, &output), (3, &cache.params[0])],
            groups,
        );
        self.core.queue.submit([encoder.finish()]);
        let result = self.read_presence(&output, bytes);
        if let Some(scratch) = scratch {
            self.recycle_presence_buffer(scratch);
        }
        self.pool.recycle(output, bytes, IMAGE);
        result
    }

    /// [`Self::develop_atrous`] for a large picture. Each band is added to the
    /// output as soon as it exists, so a single detail plane serves all bands:
    /// four planes in total instead of one more per band. The bands still add up
    /// in the same order. Every band is its own submission.
    fn develop_atrous_large(
        &mut self,
        input: &[f32],
        bands: &[lx_op_atrous::Band],
        extent: [u32; 2],
        bytes: u64,
        [decompose, accumulate, finish]: [&StagePipe; 3],
    ) -> Result<Vec<f32>, GpuError> {
        if let Some(old) = self.presence.inputs.wavelets.take() {
            self.recycle_wavelets(old);
        }
        let device = self.core.device.clone();
        let groups = extent.map(|n| n.div_ceil(8));
        let mut src = self.pooled("Texture input", bytes);
        let mut dst = self.pooled("Texture coarse", bytes);
        let detail = self.pooled("Texture detail", bytes);
        let output = self.pooled("Texture output", bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(input));
        for (i, band) in bands.iter().enumerate() {
            let uniform = param_buffer(&device, "Texture band", size_of::<AtrousParams>() as u64);
            self.core.queue.write_buffer(
                &uniform,
                0,
                bytemuck::bytes_of(&AtrousParams {
                    extent,
                    step: 1 << i,
                    sharpness: band.sharpness,
                    threshold: band.threshold,
                    boost: band.boost,
                }),
            );
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            if i == 0 {
                encoder.clear_buffer(&output, 0, Some(bytes));
            }
            encode(
                &mut encoder,
                &device,
                decompose,
                &[(0, &src), (1, &dst), (2, &detail), (3, &uniform)],
                groups,
            );
            encode(
                &mut encoder,
                &device,
                accumulate,
                &[(1, &output), (2, &detail), (3, &uniform)],
                groups,
            );
            std::mem::swap(&mut src, &mut dst);
            if i + 1 == bands.len() {
                encode(
                    &mut encoder,
                    &device,
                    finish,
                    &[(0, &src), (1, &output), (3, &uniform)],
                    groups,
                );
            }
            self.core.queue.submit([encoder.finish()]);
        }
        let result = self.read_presence(&output, bytes);
        for buffer in [src, dst, detail, output] {
            self.pool.recycle(buffer, bytes, IMAGE);
        }
        result
    }

    /// Reuse the Lab source upload while the local contrast parameters change.
    pub fn develop_clarity(
        &mut self,
        input: &[f32],
        extent: [u32; 2],
        params: &lx_op_bilat::Params,
        scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        self.clarity_input(input, None, extent, params, scale)
    }

    pub(crate) fn develop_clarity_shared(
        &mut self, input: &std::sync::Arc<Vec<f32>>, extent: [u32; 2],
        params: &lx_op_bilat::Params, scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        self.clarity_input(input, Some(input.clone()), extent, params, scale)
    }

    fn clarity_input(
        &mut self, input: &[f32], shared: Option<std::sync::Arc<Vec<f32>>>, extent: [u32; 2],
        params: &lx_op_bilat::Params, scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        let [width, height] = extent;
        let bytes = self.presence_extent(input, width, height, 1)?;
        if !self
            .presence
            .inputs
            .clarity_input
            .as_ref()
            .is_some_and(|image| image.matches(input, extent))
        {
            if let Some(old) = self.presence.inputs.clarity_input.take() {
                self.recycle_presence_buffer(old.buffer);
            }
            self.presence.inputs.clarity_input =
                Some(self.resident_presence_input(shared.unwrap_or_else(|| input.to_vec().into()), extent, bytes));
        }
        let src = self
            .presence
            .inputs
            .clarity_input
            .as_ref()
            .expect("Clarity input")
            .buffer
            .clone();
        let dst = self.local_contrast_preview(&src, [width, height, width], params, scale)?;
        let result = self.read_presence(&dst, bytes);
        if src != dst {
            self.pool.recycle(dst, bytes, IMAGE);
        }
        result
    }

    /// Keep the exact ambient estimate on the CPU. The GPU performs the
    /// full-resolution transition refinement and RGB recovery.
    pub fn eval_hazeremoval(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        params: lx_op_hazeremoval::Params,
        scale: f32,
        input_scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        self.hazeremoval(input, [width, height], params, scale, input_scale, false)
    }

    /// Dehaze with the CPU guided-filter tiling and arithmetic used by Develop.
    pub fn develop_hazeremoval(
        &mut self,
        input: &[f32],
        extent: [u32; 2],
        params: lx_op_hazeremoval::Params,
        scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        self.hazeremoval(input, extent, params, scale, 1.0, true)
    }

    fn hazeremoval(
        &mut self,
        input: &[f32],
        [width, height]: [u32; 2],
        params: lx_op_hazeremoval::Params,
        scale: f32,
        input_scale: f32,
        cpu: bool,
    ) -> Result<Vec<f32>, GpuError> {
        let bytes = self.presence_extent(input, width, height, if cpu { 1 } else { 4 })?;
        let (radius, guide_radius) = params.radii(scale, input_scale);
        let extent = [width, height];
        if !self
            .presence
            .inputs
            .haze_input
            .as_ref()
            .is_some_and(|cache| {
                cache.radius == radius
                    && cache.compatibility == params.compatibility_mode
                    && cache.exact == cpu
                    && cache.image.matches(input, extent)
            })
        {
            // Develop uses the exact percentiles, like its CPU route.
            let estimate = if cpu { lx_op_hazeremoval::ambient_light_exact } else { lx_op_hazeremoval::ambient_light };
            let model = estimate(
                input,
                width as usize,
                height as usize,
                radius,
                params.compatibility_mode,
            );
            if let Some(old) = self.presence.inputs.haze_input.take() {
                self.recycle_presence_buffer(old.image.buffer);
            }
            self.presence.inputs.haze_input = Some(HazeInput {
                image: self.resident_presence_input(input.to_vec().into(), extent, bytes),
                radius,
                compatibility: params.compatibility_mode,
                exact: cpu,
                model,
            });
        }
        let cache = self
            .presence
            .inputs
            .haze_input
            .as_ref()
            .expect("Dehaze input");
        let model = cache.model;
        if cpu && model.light.iter().any(|value| !value.recip().is_finite()) {
            return Err(GpuError::Message(
                "Dehaze ambient light cannot be normalized".into(),
            ));
        }
        let image = cache.image.buffer.clone();
        let floor = (-params.distance * model.max_depth)
            .exp()
            .clamp(1.0 / 1024.0, 1.0);
        let config = HazeParams {
            extent: [width, height],
            radius: radius as u32,
            mode: 0,
            ambient: model.light,
            strength: params.strength,
            floor,
            inverse_light: model.light.map(|channel| 1.0 / channel),
            ..bytemuck::Zeroable::zeroed()
        };
        let output = self.haze_buffer(&image, config, guide_radius, cpu, false, None);
        let pixels = self.read_presence(&output, bytes);
        self.pool.recycle(output, bytes, IMAGE);
        pixels
    }

    pub(super) fn haze_pipelines(&mut self, cpu: bool) -> [StagePipe; 6] {
        let device = self.core.device.clone();
        let simple = [(0, true), (1, false), (3, true)];
        let auxiliary = [(0, true), (1, false), (2, true), (3, true)];
        let kernels = if cpu {
            &mut self.presence.haze_cpu
        } else {
            &mut self.presence.haze
        };
        kernels
            .get_or_insert_with(|| {
                let stages = if cpu {
                    [
                        "transition_cpu",
                        "extremum",
                        "moments_cpu",
                        "box_mean_cpu",
                        "solve_cpu",
                        "recover_cpu",
                    ]
                } else {
                    [
                        "transition",
                        "extremum",
                        "moments",
                        "box_mean",
                        "solve",
                        "recover",
                    ]
                };
                std::array::from_fn(|i| {
                    kernel(
                        &device,
                        HAZE,
                        stages[i],
                        match i {
                            0 => &[(0, true), (7, false), (3, true)],
                            1 => &[(6, true), (7, false), (3, true)],
                            2 => &[(0, true), (1, false), (6, true), (3, true)],
                            5 => &auxiliary,
                            _ => &simple,
                        },
                    )
                })
            })
            .clone()
    }

    pub(super) fn ambient_pipelines(&mut self) -> [StagePipe; 5] {
        let device = &self.core.device;
        self.presence.ambient.get_or_insert_with(|| {
            const SRC: &str = concat!(include_str!("../hazeremoval.wgsl"), include_str!("../ambient.wgsl"));
            [
                kernel(device, SRC, "dark_horizontal", &[(0,true), (7,false), (3,true)]),
                // Radix counting has no multiply-add. Use wgpu's regular
                // bounds handling for dynamically indexed atomic bins.
                super::build_stage(device, "Dehaze histogram", SRC, "histogram",
                    &[(0,true), (6,true), (3,true), (4,false)]),
                super::build_stage(device, "Dehaze percentile", SRC, "percentile", &[(3,true), (4,false)]),
                kernel(device, SRC, "select_light", &[(0,true), (6,true), (3,true), (4,false), (5,false)]),
                kernel(device, SRC, "sum_light", &[(0,true), (3,true), (4,false), (5,false)]),
            ]
        }).clone()
    }

    fn ambient_buffer(&mut self, image: &wgpu::Buffer, a: &wgpu::Buffer, b: &wgpu::Buffer,
        config: HazeParams, vertical: &StagePipe) -> wgpu::Buffer {
        let device = self.core.device.clone();
        let [horizontal, histogram, percentile, select, sum] = self.ambient_pipelines();
        let [w, h] = config.extent;
        let groups = [w.div_ceil(8), h.div_ceil(8)];
        let chunks = (w * h).div_ceil(4096);
        let model = self.pooled("Dehaze ambient model", 48 + 256 * 4);
        let flags = self.pooled("Dehaze light selection", u64::from((w * h).div_ceil(32)) * 4);
        let params = |mode, first| {
            let buf = param_buffer(&device, "Ambient parameters", size_of::<HazeParams>() as u64);
            self.core.queue.write_buffer(&buf, 0, bytemuck::bytes_of(&HazeParams {
                mode, origin: [first, 0], ..config
            }));
            buf
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.clear_buffer(&model, 0, None);
        encode(&mut encoder, &device, &horizontal, &[(0,image), (7,a), (3,&params(0,0))], groups);
        encode(&mut encoder, &device, vertical, &[(6,a), (7,b), (3,&params(1,0))], groups);
        self.core.queue.submit([encoder.finish()]);
        for mode in 0..8 {
            let p = params(mode, 0);
            let mut encoder = device.create_command_encoder(&Default::default());
            encode(&mut encoder, &device, &histogram, &[(0,image), (6,b), (3,&p), (4,&model)], [chunks,1]);
            encode(&mut encoder, &device, &percentile, &[(3,&p), (4,&model)], [1,1]);
            self.core.queue.submit([encoder.finish()]);
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        encode(&mut encoder, &device, &select,
            &[(0,image), (6,b), (3,&params(0,0)), (4,&model), (5,&flags)], [chunks,1]);
        for (step, first) in (0..(w * h).div_ceil(32)).step_by(2048).enumerate() {
            if step % 16 == 0 {
                self.core.queue.submit([encoder.finish()]);
                encoder = device.create_command_encoder(&Default::default());
            }
            encode(&mut encoder, &device, &sum,
                &[(0,image), (3,&params(0,first)), (4,&model), (5,&flags)], [1,1]);
        }
        self.core.queue.submit([encoder.finish()]);
        self.recycle_presence_buffer(flags);
        model
    }

    pub(super) fn release_ambient(&mut self) {
        if let Some((_, model)) = self.grouped_camera.as_mut().and_then(|c| c.ambient.take()) {
            self.recycle_presence_buffer(model);
        }
    }

    pub(super) fn native_haze(&mut self, image: wgpu::Buffer, extent: [u32; 2],
        params: lx_op_hazeremoval::Params, scale: f32) -> wgpu::Buffer {
        let (radius, guide) = params.radii(scale, 1.0);
        let config = HazeParams {
            extent, radius: radius as u32, strength: params.strength, floor: params.distance,
            ..bytemuck::Zeroable::zeroed()
        };
        // Only an unpromoted slider frame can omit tiles. The next identical
        // request may promote the result and must write every pixel.
        let window = self.haze_window.filter(|_| self.grouped_camera.as_ref()
            .is_some_and(|c| c.last_haze != Some(params)));
        let result = self.haze_buffer(&image, config, guide, true, true, window);
        self.recycle_presence_buffer(image);
        result
    }

    fn haze_buffer(&mut self, image: &wgpu::Buffer, config: HazeParams, guide_radius: usize,
        cpu: bool, estimate: bool, window: Option<[u32; 4]>) -> wgpu::Buffer {
        let [width, height] = config.extent;
        let bytes = u64::from(width) * u64::from(height) * 16;
        let device = self.core.device.clone();
        let pipes = self.haze_pipelines(cpu);
        const TILE: u32 = 512;
        let overlap = (3 * guide_radius as u32).div_ceil(16) * 16;
        let scratch_extent =
            (TILE + 2 * overlap).min(width) as u64 * (TILE + 2 * overlap).min(height) as u64;
        let moment_bytes = if cpu { scratch_extent * 64 } else { bytes * 4 };
        // The untiled solve also uses A for vec4 coefficients.
        let a_bytes = if cpu { bytes / 4 } else { bytes };
        let a = self.pooled("Dehaze transition A", a_bytes);
        let b = self.pooled("Dehaze transition B", bytes);
        let retain = estimate && self.resident_display && self.native_camera_key != 0;
        let model = estimate.then(|| {
            if retain {
                if let Some((_, model)) = self.grouped_camera.as_ref()
                    .and_then(|c| c.ambient.as_ref()).filter(|(radius, _)| *radius == config.radius)
                {
                    // Only the transmission floor depends on distance. In this
                    // mode sum_light returns before reading its flags binding.
                    let model = model.clone();
                    let p = param_buffer(&device, "Dehaze distance", size_of::<HazeParams>() as u64);
                    self.core.queue.write_buffer(&p, 0, bytemuck::bytes_of(&HazeParams { mode: 1, ..config }));
                    let mut encoder = device.create_command_encoder(&Default::default());
                    encode(&mut encoder, &device, &self.ambient_pipelines()[4],
                        &[(0, image), (3, &p), (4, &model), (5, &b)], [1, 1]);
                    self.core.queue.submit([encoder.finish()]);
                    return model;
                }
                self.release_ambient();
            }
            let model = self.ambient_buffer(image, &a, &b, config, &pipes[1]);
            if retain {
                self.grouped_camera.as_mut().unwrap().ambient = Some((config.radius, model.clone()));
            }
            model
        });
        let moments_a = self.pooled("Dehaze moments A", moment_bytes);
        let moments_b = self.pooled("Dehaze moments B", moment_bytes);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let groups = [width.div_ceil(8), height.div_ceil(8)];
        let run = |encoder: &mut wgpu::CommandEncoder,
                       stage: usize,
                       src: &wgpu::Buffer,
                       dst: &wgpu::Buffer,
                       extra: Option<&wgpu::Buffer>,
                       cfg: HazeParams,
                       shape: [u32; 2]| {
            let buf = param_buffer(&device, "Dehaze parameters", size_of::<HazeParams>() as u64);
            self.core
                .queue
                .write_buffer(&buf, 0, bytemuck::bytes_of(&cfg));
            let input = if stage == 1 { 6 } else { 0 };
            let output = if stage <= 1 { 7 } else { 1 };
            let mut resources = vec![(input, src), (output, dst), (3, &buf)];
            if let Some(model) = &model {
                // The queue patches just the fields read by each kernel.
                if stage == 0 { encoder.copy_buffer_to_buffer(model, 16, &buf, 64, 12); }
                if stage == 5 {
                    encoder.copy_buffer_to_buffer(model, 0, &buf, 16, 12);
                    encoder.copy_buffer_to_buffer(model, 12, &buf, 32, 4);
                }
            }
            resources.extend(extra.map(|buffer| (if stage == 2 { 6 } else { 2 }, buffer)));
            encode(encoder, &device, &pipes[stage], &resources, shape);
        };
        // Work back from complete guided tiles, including their original
        // scan prefixes. Each extremum consumes one more radius of support.
        let region = |remaining: u32| {
            let Some([x, y, w, h]) = window else { return (config, groups); };
            let halo = overlap + remaining * config.radius;
            let axis = |start: u32, len: u32, limit: u32| {
                let lo = (start / TILE * TILE).saturating_sub(halo);
                let hi = ((start + len).div_ceil(TILE) * TILE + halo).min(limit);
                (lo, hi - lo)
            };
            let (x, gx) = axis(x, w, width);
            let (y, gy) = axis(y, h, height);
            (HazeParams { origin: [x, y], tile: [gx, gy], ..config }, [gx.div_ceil(8), gy.div_ceil(8)])
        };
        let (transition, shape) = region(4);
        run(&mut encoder, 0, image, &a, None, transition, shape);
        for (mode, remaining) in [(2, 3), (3, 2), (0, 1), (1, 0)] {
            let (src, dst) = if mode & 1 == 0 { (&a, &b) } else { (&b, &a) };
            let (area, shape) = region(remaining);
            run(&mut encoder, 1, src, dst, None, HazeParams { mode, ..area }, shape);
            if estimate {
                self.core.queue.submit([encoder.finish()]);
                encoder = device.create_command_encoder(&Default::default());
            }
        }
        let guide = HazeParams {
            radius: guide_radius as u32,
            ..config
        };
        if cpu {
            let [left, top, w, h] = window.unwrap_or([0, 0, width, height]);
            for y in (top / TILE * TILE..top + h).step_by(TILE as usize) {
                for x in (left / TILE * TILE..left + w).step_by(TILE as usize) {
                    if estimate && x != 0 && x % (4 * TILE) == 0 {
                        self.core.queue.submit([encoder.finish()]);
                        encoder = device.create_command_encoder(&Default::default());
                    }
                    let origin = [x.saturating_sub(overlap), y.saturating_sub(overlap)];
                    let tile = [
                        (x + TILE + overlap).min(width) - origin[0],
                        (y + TILE + overlap).min(height) - origin[1],
                    ];
                    let guide = HazeParams {
                        origin,
                        tile,
                        target: [x, y],
                        ..guide
                    };
                    let tile_groups = tile.map(|n| n.div_ceil(8));
                    run(&mut encoder, 2, &image, &moments_a, Some(&a), guide, tile_groups);
                    run(
                        &mut encoder,
                        3,
                        &moments_a,
                        &moments_b,
                        None,
                        HazeParams { mode: 2, ..guide },
                        [(tile[1] * 4).div_ceil(64), 1],
                    );
                    run(
                        &mut encoder,
                        3,
                        &moments_b,
                        &moments_a,
                        None,
                        HazeParams { mode: 3, ..guide },
                        [(tile[0] * 4).div_ceil(64), 1],
                    );
                    run(&mut encoder, 4, &moments_a, &moments_b, None, guide, tile_groups);
                    run(
                        &mut encoder,
                        3,
                        &moments_b,
                        &moments_a,
                        None,
                        guide,
                        [tile[1].div_ceil(64), 1],
                    );
                    run(
                        &mut encoder,
                        3,
                        &moments_a,
                        &moments_b,
                        None,
                        HazeParams { mode: 1, ..guide },
                        [tile[0].div_ceil(64), 1],
                    );
                    run(
                        &mut encoder,
                        5,
                        &image,
                        &b,
                        Some(&moments_b),
                        guide,
                        [
                            (width - x).min(TILE).div_ceil(8),
                            (height - y).min(TILE).div_ceil(8),
                        ],
                    );
                }
                // Hundreds of tiles in one submission could trip the driver's
                // time limit. The next row of tiles waits in the same queue.
                if estimate || width.max(height) > LARGE_SIDE {
                    let done = std::mem::replace(
                        &mut encoder,
                        device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default()),
                    );
                    self.core.queue.submit([done.finish()]);
                }
            }
        } else {
            run(&mut encoder, 2, &image, &moments_a, Some(&a), config, groups);
            run(
                &mut encoder,
                3,
                &moments_a,
                &moments_b,
                None,
                HazeParams { mode: 2, ..guide },
                [(height * 4).div_ceil(64), 1],
            );
            run(
                &mut encoder,
                3,
                &moments_b,
                &moments_a,
                None,
                HazeParams { mode: 3, ..guide },
                [(width * 4).div_ceil(64), 1],
            );
            run(&mut encoder, 4, &moments_a, &a, None, guide, groups);
            run(&mut encoder, 3, &a, &b, None, guide, [height.div_ceil(64), 1]);
            run(
                &mut encoder,
                3,
                &b,
                &a,
                None,
                HazeParams { mode: 1, ..guide },
                [width.div_ceil(64), 1],
            );
            run(&mut encoder, 5, &image, &b, Some(&a), config, groups);
        }
        self.core.queue.submit([encoder.finish()]);
        if let Some(model) = model.filter(|_| !retain) { self.recycle_presence_buffer(model); }
        for (buffer, size) in [
            (a, a_bytes),
            (moments_a, moment_bytes),
            (moments_b, moment_bytes),
        ] {
            self.pool.recycle(buffer, size, IMAGE);
        }
        b
    }

    fn presence_extent(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
        planes: u64,
    ) -> Result<u64, GpuError> {
        let limits = self.core.device.limits();
        let limit = u64::from(limits.max_storage_buffer_binding_size);
        // Every kernel covers at least eight pixels per group and side.
        if width == 0
            || height == 0
            || width.max(height).div_ceil(8) > limits.max_compute_workgroups_per_dimension
        {
            return Err(GpuError::Message("unsupported Presence GPU extent".into()));
        }
        let bytes = u64::from(width) * u64::from(height) * 16;
        if bytes * planes > limit || bytes != input.len() as u64 * 4 {
            return Err(GpuError::Message("unsupported Presence GPU extent".into()));
        }
        Ok(bytes)
    }
}
