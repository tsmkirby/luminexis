//! Finalscale shares the CPU port's precomputed interpolation plans. The
//! horizontal and vertical accumulators run on the device in CPU tap order.
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, bind_n, build_stage_cached, f32_from_bytes, param_buffer, read_bytes,
};
use lx_op_finalscale::{AxisPlan, Interpolator, Roi, Sampling, prepare_plan};

const MAX_TAPS: u32 = 131_072;
fn packed_plan(plan: &AxisPlan) -> Result<(Vec<u32>, u32), GpuError> {
    let max_taps = plan.lengths.iter().copied().max().unwrap_or(0) as u32;
    if max_taps > MAX_TAPS {
        return Err(GpuError::Message(
            "finalscale plan exceeds bounded GPU tap count".into(),
        ));
    }
    let mut words = Vec::with_capacity(plan.meta.len() * 2 + plan.index.len() * 2);
    let base = (plan.meta.len() * 2) as u32;
    for &[length, kernel, _] in &plan.meta {
        let count = plan.lengths[length as usize] as u32;

        words.extend([base + 2 * kernel as u32, count]);
    }
    for (&index, &weight) in plan.index.iter().zip(&plan.kernel) {
        words.extend([index as u32, weight.to_bits()]);
    }
    Ok((words, max_taps))
}

impl GpuPipe {
    pub(super) fn finalscale_pipeline(&mut self) -> &StagePipe {
        self.finalscale.get_or_insert_with(|| build_stage_cached(
            &self.core.device, "finalscale", include_str!("../finalscale.wgsl"), "cs",
            &[(0, true), (1, false), (2, true), (3, true)], true,
            self.core.pipeline_cache.clone(),
        ))
    }

    /// Whether the standalone full-frame resize fits this device's storage bindings.
    pub fn finalscale_fits(&self, input: Roi, output: Roi, channels: u32) -> bool {
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        [(input.width, input.height), (output.width, output.height), (output.width, input.height)]
            .into_iter()
            .all(|(width, height)| {
                let bytes = u64::from(width.max(0) as u32) * u64::from(height.max(0) as u32);
                bytes.checked_mul(u64::from(channels) * 4).is_some_and(|bytes| bytes <= limit)
            })
    }

    pub fn eval_finalscale(
        &mut self,
        input: &[f32],
        ri: Roi,
        mut ro: Roi,
        kernel: Interpolator,
        sampling: Sampling,
        channels: u32,
    ) -> Result<Vec<f32>, GpuError> {
        if channels != 1 && channels != 4 {
            return Err(GpuError::Message(
                "finalscale requires 1 or 4 channels".into(),
            ));
        }
        if channels == 4 && sampling == Sampling::Export {
            ro = ro.without_origin();
        }
        let width = ri.width.max(0) as u32;
        let height = ri.height.max(0) as u32;
        let ow = ro.width.max(0) as u32;
        let oh = ro.height.max(0) as u32;
        let src_bytes = u64::from(width) * u64::from(height) * u64::from(channels) * 4;
        let dst_bytes = u64::from(ow) * u64::from(oh) * u64::from(channels) * 4;
        let temp_bytes = u64::from(ow) * u64::from(height) * u64::from(channels) * 4;
        if input.len() as u64 * 4 < src_bytes {
            return Err(GpuError::Message(
                "finalscale input shorter than ROI".into(),
            ));
        }
        if dst_bytes == 0 {
            return Ok(Vec::new());
        }
        if ro.scale == 1.0 {
            return self.eval_geometry(
                input,
                [
                    width,
                    height,
                    ow,
                    oh,
                    channels,
                    0,
                    ro.x.max(0) as u32,
                    ro.y.max(0) as u32,
                ],
            );
        }
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if src_bytes.max(dst_bytes).max(temp_bytes) > limit {
            return Err(GpuError::Message(
                "finalscale exceeds storage binding limit".into(),
            ));
        }
        if !ro.scale.is_finite()
            || ro.scale <= 0.0
            || ro.scale < (2 * kernel.half_width()) as f32 / MAX_TAPS as f32
        {
            return Err(GpuError::Message(
                "finalscale unsupported scale for bounded taps".into(),
            ));
        }
        let src = self.pooled("finalscale-src", src_bytes);
        self.core.queue.write_buffer(
            &src,
            0,
            bytemuck::cast_slice(&input[..(src_bytes / 4) as usize]),
        );
        let dst = self.finalscale_buffer(&src, ri, ro, kernel, channels, width);
        self.pool.recycle(src, src_bytes, IMAGE);
        let dst = dst?;
        let result = read_bytes(&self.core, &dst, dst_bytes).map(|b| f32_from_bytes(&b));
        self.pool.recycle(dst, dst_bytes, IMAGE);
        result
    }

    /// Time both resident resampling passes after a single upload.
    pub fn bench_finalscale(&mut self, input: &[f32], ri: Roi, ro: Roi,
        kernel: Interpolator, repeats: usize) -> Result<Vec<std::time::Duration>, GpuError>
    {
        let width = ri.width.max(0) as u32;
        let height = ri.height.max(0) as u32;
        let bytes = u64::from(width) * u64::from(height) * 16;
        if bytes == 0 || input.len() as u64 * 4 != bytes ||
            bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message("invalid finalscale benchmark extent".into()));
        }
        let src = self.pooled("finalscale timing input", bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(input));
        self.core.queue.submit([]);
        self.core.wait();
        let mut samples = Vec::with_capacity(repeats);
        for _ in 0..repeats {
            let dst = match self.finalscale_buffer(&src, ri, ro.without_origin(), kernel, 4, width) {
                Ok(dst) => dst,
                Err(err) => {
                    self.pool.recycle(src, bytes, IMAGE);
                    return Err(err);
                }
            };
            samples.push(self.last_twin_time);
            let size = dst.size();
            self.pool.recycle(dst, size, IMAGE);
        }
        self.pool.recycle(src, bytes, IMAGE);
        Ok(samples)
    }

    pub(super) fn finalscale_buffer(
        &mut self,
        src: &wgpu::Buffer,
        ri: Roi,
        ro: Roi,
        kernel: Interpolator,
        channels: u32,
        in_stride: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let width = ri.width.max(0) as u32;
        let height = ri.height.max(0) as u32;
        let ow = ro.width.max(0) as u32;
        let oh = ro.height.max(0) as u32;
        let dst_bytes = u64::from(ow) * u64::from(oh) * u64::from(channels) * 4;
        let temp_bytes = u64::from(ow) * u64::from(height) * u64::from(channels) * 4;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if dst_bytes == 0 || dst_bytes.max(temp_bytes) > limit || src.size() > limit {
            return Err(GpuError::Message("invalid finalscale device extent".into()));
        }
        if ro.scale == 1.0 {
            return self.geometry_buffer(
                src,
                [
                    width,
                    height,
                    ow,
                    oh,
                    channels,
                    0,
                    ro.x.max(0) as u32,
                    ro.y.max(0) as u32,
                ],
                in_stride,
                ow,
            );
        }
        if !ro.scale.is_finite()
            || ro.scale <= 0.0
            || ro.scale < (2 * kernel.half_width()) as f32 / MAX_TAPS as f32
        {
            return Err(GpuError::Message(
                "finalscale unsupported scale for bounded taps".into(),
            ));
        }
        let taps_bound = ((2 * kernel.half_width()) as f32 / ro.scale.min(1.0)).ceil() as u64;
        if u64::from(ow.max(oh)).saturating_mul(8 * (taps_bound + 1)) > limit {
            return Err(GpuError::Message(
                "finalscale tap plan exceeds binding limit".into(),
            ));
        }
        let h = prepare_plan(kernel, ri.width, ro.width, ro.x.max(0), ro.scale)
            .map_err(|e| GpuError::Message(e.to_string()))?
            .unwrap();
        let v = prepare_plan(kernel, ri.height, ro.height, ro.y.max(0), ro.scale)
            .map_err(|e| GpuError::Message(e.to_string()))?
            .unwrap();
        let h = packed_plan(&h)?;
        let v = packed_plan(&v)?;
        let pipe = self.finalscale_pipeline().clone();
        let tmp = self.pooled("finalscale-temp", temp_bytes);
        let dst = self.pooled("finalscale-dst", dst_bytes);
        self.last_twin_time = std::time::Duration::ZERO;
        for (from, to, params, (plan, max_taps)) in [
            (
                src,
                &tmp,
                [in_stride, height, ow, height, channels, 0, 0, 0],
                h,
            ),
            (&tmp, &dst, [ow, height, ow, oh, channels, 1, 0, 0], v),
        ] {
            let uniform = param_buffer(&self.core.device, "finalscale-params", 32);
            let taps = param_buffer(
                &self.core.device,
                "finalscale-taps",
                (plan.len() * 4) as u64,
            );
            self.core
                .queue
                .write_buffer(&taps, 0, bytemuck::cast_slice(&plan));
            let group = bind_n(
                &self.core.device,
                &pipe.layout,
                &[from, to, &uniform, &taps],
            );
            // Ordinary scales take one dispatch. Extremely small scales have
            // long tap vectors; limit the work submitted at once in row bands.
            let rows = if max_taps <= 256 {
                params[3]
            } else {
                (8_000_000u64 / (u64::from(params[2]) * u64::from(max_taps)))
                    .max(1)
                    .min(u64::from(params[3])) as u32
            };
            for row in (0..params[3]).step_by(rows as usize) {
                let mut band = params;
                band[6] = row;
                band[7] = rows.min(params[3] - row);
                self.core
                    .queue
                    .write_buffer(&uniform, 0, bytemuck::cast_slice(&band));
                let record = |this: &Self, encoder: &mut wgpu::CommandEncoder| {
                    this.record(
                        encoder,
                        &pipe.pipeline,
                        &group,
                        band[2].div_ceil(16),
                        band[7].div_ceil(16),
                        Some(0),
                        Some(1),
                    )
                };
                // Queue order protects the ordinary single dispatch. Long
                // tap vectors keep one bounded submission in flight.
                let elapsed = if rows == params[3] { self.submit_prefix(record) } else { self.time_encoder(record) };
                self.last_twin_time += elapsed;
                if std::env::var_os("LX_P474_PROFILE").is_some() {
                    eprintln!("finalscale pass {} max taps {}: {:.3} ms", band[5], max_taps, elapsed.as_secs_f64()*1000.0);
                }
            }
        }
        self.pool.recycle(tmp, temp_bytes, IMAGE);
        Ok(dst)
    }
}
