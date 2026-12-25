//! Shadows and highlights in Lab. Gaussian recurrences keep the CPU tap order
//! and operate on whole lines, including when those lines cross dispatch bands.

use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, bind_n, build_stage_with_rounding, f32_from_bytes,
    param_buffer, read_bytes,
};
use lx_op_shadhi::{Data, GAUSSIAN, UNBOUND_GAUSSIAN, gaussian_coefficients};
use std::time::Duration;

/// Longest recurrence, as in the shader. Lines cross no tile, so length changes
/// neither the picture nor the memory. The storage binding is the real limit.
const MAX_LINE: u32 = 65535;
const MAX_SAMPLES_PER_BAND: u32 = 4_000_000;
const SOURCE: &str = include_str!("../shadhi_gaussian.wgsl");

#[derive(Default)]
pub(super) struct GaussianPipelines {
    blur: Option<StagePipe>,
    transpose: Option<StagePipe>,
    apply: Option<StagePipe>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    extent: [u32; 4],
    a: [f32; 4],
    b: [f32; 4],
    band: [u32; 4],
}

fn correction(value: f32, strength: f32) -> f32 {
    let sign = if strength < 0.0 { -1.0 } else { 1.0 };
    (((value * 0.01).clamp(0.0, 1.0) as f64 - 0.5) * sign + 0.5) as f32
}

fn schedule(lines: u32, line_length: u32, block: u32) -> impl Iterator<Item = (u32, u32)> {
    let band = (MAX_SAMPLES_PER_BAND / line_length / block).max(1) * block;
    (0..lines)
        .step_by(band as usize)
        .map(move |start| (start, band.min(lines - start)))
}

impl GpuPipe {
    /// Evaluate the Gaussian Labx module against a tightly packed input.
    pub fn eval_shadhi(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        data: &Data,
        roi_scale: f32,
        input_scale: f32,
    ) -> Result<Vec<f32>, GpuError> {
        let (src, bytes) = self.upload_shadhi_input(input, width, height)?;
        let dst = self.shadhi_buffer(&src, [width, height, width], data, roi_scale, input_scale);
        self.pool.recycle(src, bytes, IMAGE);
        let dst = dst?;
        let result = read_bytes(&self.core, &dst, bytes).map(|v| f32_from_bytes(&v));
        self.pool.recycle(dst, bytes, IMAGE);
        result
    }

    /// Measure resident compute passes after a single upload.
    pub fn bench_shadhi(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        data: &Data,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        let (src, bytes) = self.upload_shadhi_input(input, width, height)?;
        self.core.queue.submit([]);
        self.core.wait();
        let result = (0..repeats)
            .map(|_| {
                let dst = self.shadhi_buffer(&src, [width, height, width], data, 1.0, 1.0)?;
                self.pool.recycle(dst, bytes, IMAGE);
                Ok(self.last_twin_time)
            })
            .collect();
        self.pool.recycle(src, bytes, IMAGE);
        result
    }

    fn upload_shadhi_input(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Result<(wgpu::Buffer, u64), GpuError> {
        let bytes = self.shadhi_extent(width, height, width)?;
        if input.len() as u64 * 4 != bytes {
            return Err(GpuError::Message(
                "invalid Shadows and highlights input length".into(),
            ));
        }
        let src = self.pooled("shadhi source", bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        Ok((src, bytes))
    }

    fn shadhi_extent(&self, width: u32, height: u32, stride: u32) -> Result<u64, GpuError> {
        if width == 0 || height == 0 || width.max(height) > MAX_LINE || stride < width {
            return Err(GpuError::Message(
                "invalid Shadows and highlights GPU extent".into(),
            ));
        }
        let bytes = u64::from(stride) * u64::from(height) * 16;
        if bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message(
                "Shadows and highlights exceeds storage binding limit".into(),
            ));
        }
        Ok(bytes)
    }

    pub(super) fn shadhi_buffer(
        &mut self,
        src: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        data: &Data,
        roi_scale: f32,
        input_scale: f32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let bytes = self.shadhi_extent(width, height, stride)?;
        let sigma = data.radius.max(0.1) * roi_scale / input_scale;
        if src.size() < bytes || !sigma.is_finite() || sigma <= 0.0 {
            return Err(GpuError::Message(
                "invalid Shadows and highlights GPU parameters".into(),
            ));
        }
        if data.shadhi_algo != GAUSSIAN {
            return self.shadhi_bilateral_buffer(src, [width, height, stride], data, sigma, bytes);
        }
        Ok(self.shadhi_gaussian_buffer(src, [width, height, stride], data, sigma, bytes))
    }

    fn shadhi_gaussian_buffer(
        &mut self,
        src: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        data: &Data,
        sigma: f32,
        bytes: u64,
    ) -> wgpu::Buffer {
        let c = gaussian_coefficients(sigma, data.order);
        let device = &self.core.device;
        let blur = self
            .shadhi_gaussian
            .blur
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    device,
                    "shadhi Gaussian",
                    SOURCE,
                    "blur",
                    &[(0, true), (1, false), (2, true)],
                    true,
                )
            })
            .clone();
        let transpose = self
            .shadhi_gaussian
            .transpose
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    device,
                    "shadhi transpose",
                    SOURCE,
                    "transpose",
                    &[(0, true), (1, false), (2, true)],
                    true,
                )
            })
            .clone();
        let lx_bytes = u64::from(width) * u64::from(height) * 8;
        let lx = self.pooled("shadhi L and x", lx_bytes);
        let transposed = self.pooled("shadhi transposed L and x", lx_bytes);
        let params_buf = param_buffer(&self.core.device, "shadhi parameters", 64);
        let mut params = Params {
            extent: [width, height, stride, 4],
            a: [c.a0, c.a1, c.a2, c.a3],
            b: [c.b1, c.b2, c.coefp, c.coefn],
            band: [0, 0, u32::from(data.flags & UNBOUND_GAUSSIAN != 0), 0],
        };
        self.last_twin_time = Duration::ZERO;
        for (w, h, src_stride, channels, from, to) in [
            (width, height, stride, 4, src, &lx),
            (height, width, height, 2, &transposed, &lx),
        ] {
            params.extent = [w, h, src_stride, channels];
            let group = bind_n(&self.core.device, &blur.layout, &[from, to, &params_buf]);
            for (start, count) in schedule(w, h, 64) {
                params.band[0] = start;
                params.band[1] = count;
                self.shadhi_dispatch(&blur, &group, &params_buf, &params, count.div_ceil(64), 1);
            }
            let group = bind_n(
                &self.core.device,
                &transpose.layout,
                &[to, &transposed, &params_buf],
            );
            for (start, count) in schedule(h, w, 16) {
                params.band[0] = start;
                self.shadhi_dispatch(
                    &transpose,
                    &group,
                    &params_buf,
                    &params,
                    w.div_ceil(16),
                    count.div_ceil(16),
                );
            }
        }
        let dst = self.shadhi_mix_buffer(
            src,
            &transposed,
            [width, height, stride],
            data,
            data.flags & UNBOUND_GAUSSIAN != 0,
            bytes,
        );
        self.pool.recycle(lx, lx_bytes, IMAGE);
        self.pool.recycle(transposed, lx_bytes, IMAGE);
        dst
    }

    pub(super) fn shadhi_mix_buffer(
        &mut self,
        src: &wgpu::Buffer,
        filtered: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        data: &Data,
        unbound: bool,
        bytes: u64,
    ) -> wgpu::Buffer {
        let device = &self.core.device;
        let apply = self
            .shadhi_gaussian
            .apply
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    device,
                    "shadhi apply",
                    SOURCE,
                    "apply",
                    &[(0, true), (2, true), (3, true), (4, false)],
                    true,
                )
            })
            .clone();
        let dst = self.pooled("shadhi output", bytes);
        let params_buf = param_buffer(&self.core.device, "shadhi mix parameters", 64);
        let shadows = 2.0 * (data.shadows * 0.01).clamp(-1.0, 1.0);
        let highlights = -2.0 * (data.highlights * 0.01).clamp(-1.0, 1.0);
        let compress = (data.compress * 0.01).clamp(0.0, 0.99);
        let mut params = Params {
            extent: [width, height, stride, 4],
            a: [
                shadows,
                highlights,
                1.0 / (1.0 - data.whitepoint * 0.01).max(0.01),
                compress,
            ],
            b: [
                correction(data.shadows_ccorrect, shadows),
                correction(data.highlights_ccorrect, highlights),
                data.low_approximation,
                1.0 / (compress - 1.0),
            ],
            band: [0, 0, data.flags, u32::from(unbound)],
        };
        let group = self
            .core
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadhi apply"),
                layout: &apply.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: src.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: params_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: filtered.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: dst.as_entire_binding(),
                    },
                ],
            });
        for (start, count) in schedule(height, width, 16) {
            params.band[0] = start;
            params.band[1] = count;
            self.shadhi_dispatch(
                &apply,
                &group,
                &params_buf,
                &params,
                width.div_ceil(16),
                count.div_ceil(16),
            );
        }
        dst
    }

    fn shadhi_dispatch(
        &mut self,
        stage: &StagePipe,
        group: &wgpu::BindGroup,
        params_buf: &wgpu::Buffer,
        params: &Params,
        x: u32,
        y: u32,
    ) {
        self.core
            .queue
            .write_buffer(params_buf, 0, bytemuck::bytes_of(params));
        let elapsed = self.time_encoder(|this, encoder| {
            this.record(encoder, &stage.pipeline, group, x, y, Some(0), Some(1));
        });
        self.last_twin_time += elapsed;
    }
}
