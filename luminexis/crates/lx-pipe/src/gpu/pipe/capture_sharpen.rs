use lx_op_sharpen::capture;

use super::{GpuError, GpuPipe, StagePipe, build_stage_with_rounding, param_buffer, rgba_bytes};
use crate::sharpening::{Output, Sharpening, linear_luminance, rec2020_luminance};

impl GpuPipe {
    /// Isolated Lab stage evaluation with GPU convolution and CPU display
    /// composition. The optional Scharr plane is registered to `lab`.
    pub fn eval_sharpening(
        &mut self,
        lab: &[f32],
        width: u32,
        height: u32,
        controls: Sharpening,
        scale: f32,
        output: Output,
        scharr: Option<&[f32]>,
    ) -> Result<Vec<f32>, GpuError> {
        rgba_bytes(lab, width, height)?;
        if !scale.is_finite() || scale <= 0.0 || scharr.is_some_and(|g| g.len() != lab.len() / 4) {
            return Err(GpuError::Message(
                "invalid sharpening scale or Scharr dimensions".into(),
            ));
        }
        let p = controls.commit(scale);
        if output == Output::Image && p.usm.amount == 0.0 {
            return Ok(lab.to_vec());
        }
        let mask = if p.usm.amount != 0.0 || output == Output::Masking {
            p.mask(lab, width as usize, height as usize, scharr)
        } else {
            None
        };
        let usm = if p.needs_usm(output) {
            Some(self.eval_sharpen(lab, width, height, &p.usm, scale, 1.0)?)
        } else {
            None
        };
        if output == Output::Image && p.detail == 0.0 && p.masking == 0.0 {
            let mut usm = usm.expect("nonzero Amount requests unsharp mask");
            for (dst, src) in usm.chunks_exact_mut(4).zip(lab.chunks_exact(4)) {
                dst[3] = src[3];
            }
            return Ok(usm);
        }
        let rl = if p.needs_capture(output) {
            let y: Vec<_> = lab
                .chunks_exact(4)
                .map(|px| linear_luminance(px[0]))
                .collect();
            let k = p.capture.pedestal();
            let luma: Vec<_> = y
                .iter()
                .map(|&y| rec2020_luminance(&[y; 3]).max(0.0) + k)
                .collect();
            let result = self.deconvolve_sharpen(&luma, width, height, p.capture)?;
            Some(
                y.into_iter()
                    .zip(luma)
                    .zip(result)
                    .map(|((y, start), end)| {
                        let v = (y + k) * (end / start) - k;
                        capture::l_star(rec2020_luminance(&[v; 3]))
                    })
                    .collect::<Vec<_>>(),
            )
        } else {
            None
        };
        Ok(p.compose(lab, output, usm.as_deref(), rl.as_deref(), mask.as_deref()))
    }

    fn deconvolve_sharpen(
        &self,
        luma: &[f32],
        width: u32,
        height: u32,
        options: capture::SharpenOptions,
    ) -> Result<Vec<f32>, GpuError> {
        let kernel = options.kernel(None);
        let tile = capture::tile_for(height as usize) as u32;
        let half = kernel.len() / 2;
        let border = capture::border_for(half, options.iterations) as u32;
        let side = tile + 2 * border;
        let tile_bytes = u64::from(side * side) * 12;
        let total = width.div_ceil(tile) * height.div_ceil(tile);
        let device = &self.core.device;
        let limits = device.limits();
        let storage_limit = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        let image_bytes = std::mem::size_of_val(luma) as u64;
        if image_bytes > storage_limit || tile_bytes > storage_limit {
            return Err(GpuError::Message(
                "capture sharpening exceeds the device storage-buffer limit".into(),
            ));
        }
        // Bound the live scratch planes independently of frame size.
        let batch = ((storage_limit.min(32 << 20) / tile_bytes) as u32)
            .min(total)
            .min(limits.max_compute_workgroups_per_dimension);
        let stage = self.capture_sharpen.get_or_init(|| capture_stage(device));
        let src = param_buffer(device, "capture luminance", image_bytes);
        let config = param_buffer(device, "capture parameters", 21 * 4);
        let storage = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
        };
        let dst = storage("capture result", image_bytes);
        let scratch = storage("capture tile planes", u64::from(batch) * tile_bytes);
        let bind = super::stages::run::bind_at(
            device,
            &stage.layout,
            &[(0, &src), (1, &dst), (2, &scratch), (3, &config)],
        );
        let mut packed = [0; 21];
        packed[..8].copy_from_slice(&[
            width,
            height,
            tile,
            border,
            half as u32,
            options.iterations as u32,
            0,
            options.pedestal().to_bits(),
        ]);
        for (dst, tap) in packed[8..].iter_mut().zip(kernel) {
            *dst = tap.to_bits();
        }
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(luma));
        for first in (0..total).step_by(batch as usize) {
            packed[6] = first;
            self.core
                .queue
                .write_buffer(&config, 0, bytemuck::cast_slice(&packed));
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("capture batch"),
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
                pass.set_pipeline(&stage.pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups(batch.min(total - first), 1, 1);
            }
            self.core.queue.submit([encoder.finish()]);
        }
        super::with_readback(&self.core, &dst, image_bytes, super::f32_from_bytes)
    }
}

fn capture_stage(device: &wgpu::Device) -> StagePipe {
    build_stage_with_rounding(
        device,
        "capture sharpen",
        include_str!("../capture_sharpen.wgsl"),
        "capture_sharpen",
        &[(0, true), (1, false), (2, false), (3, true)],
        true,
    )
}
