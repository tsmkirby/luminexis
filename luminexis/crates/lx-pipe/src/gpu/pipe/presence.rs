use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, build_stage_with_rounding, f32_from_bytes, param_buffer,
    read_bytes,
};
use crate::gpu::pipe::stages::run::bind_at;

const ATROUS: &str = include_str!("../atrous.wgsl");
const HAZE: &str = include_str!("../hazeremoval.wgsl");

#[derive(Default)]
pub(super) struct Kernels {
    atrous: Option<[StagePipe; 2]>,
    haze: Option<[StagePipe; 6]>,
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
    _pad: [f32; 3],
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
        let bytes = self.presence_extent(input, width, height, 4)?;
        let (radius, guide_radius) = params.radii(scale, input_scale);
        let model = lx_op_hazeremoval::ambient_light(
            input,
            width as usize,
            height as usize,
            radius,
            params.compatibility_mode,
        );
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
            _pad: [0.0; 3],
        };
        let device = self.core.device.clone();
        let simple = [(0, true), (1, false), (3, true)];
        let auxiliary = [(0, true), (1, false), (2, true), (3, true)];
        let pipes = self
            .presence
            .haze
            .get_or_insert_with(|| {
                [
                    kernel(&device, HAZE, "transition", &simple),
                    kernel(&device, HAZE, "extremum", &simple),
                    kernel(&device, HAZE, "moments", &auxiliary),
                    kernel(&device, HAZE, "box_mean", &simple),
                    kernel(&device, HAZE, "solve", &simple),
                    kernel(&device, HAZE, "recover", &auxiliary),
                ]
            })
            .clone();
        let image = self.pooled("Dehaze input", bytes);
        let a = self.pooled("Dehaze transition A", bytes);
        let b = self.pooled("Dehaze transition B", bytes);
        let moments_a = self.pooled("Dehaze moments A", bytes * 4);
        let moments_b = self.pooled("Dehaze moments B", bytes * 4);
        self.core
            .queue
            .write_buffer(&image, 0, bytemuck::cast_slice(input));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let groups = [width.div_ceil(8), height.div_ceil(8)];
        let mut run = |stage: usize,
                       src: &wgpu::Buffer,
                       dst: &wgpu::Buffer,
                       extra: Option<&wgpu::Buffer>,
                       cfg: HazeParams,
                       shape: [u32; 2]| {
            let buf = param_buffer(&device, "Dehaze parameters", size_of::<HazeParams>() as u64);
            self.core
                .queue
                .write_buffer(&buf, 0, bytemuck::bytes_of(&cfg));
            let mut resources = vec![(0, src), (1, dst), (3, &buf)];
            resources.extend(extra.map(|buffer| (2, buffer)));
            encode(&mut encoder, &device, &pipes[stage], &resources, shape);
        };
        run(0, &image, &a, None, config, groups);
        for mode in [2, 3, 0, 1] {
            let (src, dst) = if mode & 1 == 0 { (&a, &b) } else { (&b, &a) };
            run(1, src, dst, None, HazeParams { mode, ..config }, groups);
        }
        run(2, &image, &moments_a, Some(&a), config, groups);
        let guide = HazeParams {
            radius: guide_radius as u32,
            ..config
        };
        run(
            3,
            &moments_a,
            &moments_b,
            None,
            HazeParams { mode: 2, ..guide },
            [(height * 4).div_ceil(64), 1],
        );
        run(
            3,
            &moments_b,
            &moments_a,
            None,
            HazeParams { mode: 3, ..guide },
            [(width * 4).div_ceil(64), 1],
        );
        run(4, &moments_a, &a, None, guide, groups);
        run(3, &a, &b, None, guide, [height.div_ceil(64), 1]);
        run(
            3,
            &b,
            &a,
            None,
            HazeParams { mode: 1, ..guide },
            [width.div_ceil(64), 1],
        );
        run(5, &image, &b, Some(&a), config, groups);
        self.core.queue.submit([encoder.finish()]);
        let output = read_bytes(&self.core, &b, bytes).map(|data| f32_from_bytes(&data));
        for (buffer, size) in [
            (image, bytes),
            (a, bytes),
            (b, bytes),
            (moments_a, bytes * 4),
            (moments_b, bytes * 4),
        ] {
            self.pool.recycle(buffer, size, IMAGE);
        }
        output
    }

    fn presence_extent(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
        planes: u64,
    ) -> Result<u64, GpuError> {
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if width == 0 || height == 0 || width.max(height) > 8192 {
            return Err(GpuError::Message("unsupported Presence GPU extent".into()));
        }
        let bytes = u64::from(width) * u64::from(height) * 16;
        if bytes * planes > limit || bytes != input.len() as u64 * 4 {
            return Err(GpuError::Message("unsupported Presence GPU extent".into()));
        }
        Ok(bytes)
    }
}
