//! Finalscale shares the CPU port's precomputed interpolation plans. The
//! horizontal and vertical accumulators run on the device in CPU tap order.
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, bind_n, build_stage_cached, f32_from_bytes, param_buffer, read_bytes,
};
use lx_op_finalscale::{AxisPlan, Interpolator, Roi, Sampling, prepare_plan};
use std::ops::Range;

const MAX_TAPS: u32 = 131_072;
fn packed_plan(plan: &AxisPlan) -> Result<(Vec<u32>, u32), GpuError> {
    pack_plan_rows(plan, 0..plan.meta.len(), 0)
}

fn pack_plan_rows(plan: &AxisPlan, rows: Range<usize>, origin: u32) -> Result<(Vec<u32>, u32), GpuError> {
    let index_start = plan.meta.get(rows.start).map_or(plan.index.len(), |meta| meta[2] as usize);
    let index_end = plan.meta.get(rows.end).map_or(plan.index.len(), |meta| meta[2] as usize);
    let meta = &plan.meta[rows];
    let mut words = Vec::with_capacity((meta.len() + index_end - index_start) * 2);
    words.resize(meta.len() * 2, 0);
    let mut max_taps = 0;
    for (row, &[length, kernel, index]) in meta.iter().enumerate() {
        let count = plan.lengths[length as usize] as u32;
        if count > MAX_TAPS {
            return Err(GpuError::Message("finalscale plan exceeds bounded GPU tap count".into()));
        }
        max_taps = max_taps.max(count);
        words[row * 2] = words.len() as u32;
        words[row * 2 + 1] = count;
        for tap in 0..count as usize {
            let index = (plan.index[index as usize + tap] as u32).checked_sub(origin)
                .ok_or_else(|| GpuError::Message("finalscale tap precedes input rows".into()))?;
            words.extend([index, plan.kernel[kernel as usize + tap].to_bits()]);
        }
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
        Ok(self.dispatch_finalscale(src, [in_stride, 0, height, ow, oh, channels], h, v, false))
    }

    /// The output rows `rows` of a resize, from the input rows `source` that
    /// start at row `first` of `src`.
    pub(super) fn finalscale_rows(
        &mut self, src: &wgpu::Buffer, stride: u32, first: u32,
        plans: [&AxisPlan; 2], rows: Range<usize>, source: Range<u32>,
    ) -> Result<wgpu::Buffer, GpuError> {
        let extent = [stride, first, source.end - source.start, plans[0].meta.len() as u32, rows.len() as u32, 4];
        let h = packed_plan(plans[0])?;
        let v = pack_plan_rows(plans[1], rows, source.start)?;
        Ok(self.dispatch_finalscale(src, extent, h, v, false))
    }

    pub(super) fn finalscale_export_rows(
        &mut self,
        src: &wgpu::Buffer,
        extent: [u32; 5],
        plans: [&AxisPlan; 2],
        output_rows: Range<usize>,
        source_origin: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let [stride, first, rows, ow, oh] = extent;
        let h = packed_plan(plans[0])?;
        let v = pack_plan_rows(plans[1], output_rows, source_origin)?;
        Ok(self.dispatch_finalscale(src, [stride, first, rows, ow, oh, 4], h, v, true))
    }

    fn dispatch_finalscale(
        &mut self, src: &wgpu::Buffer, [stride, first, height, ow, oh, channels]: [u32; 6],
        h: (Vec<u32>, u32), v: (Vec<u32>, u32), transient: bool,
    ) -> wgpu::Buffer {
        let dst_bytes = u64::from(ow) * u64::from(oh) * u64::from(channels) * 4;
        let temp_bytes = u64::from(ow) * u64::from(height) * u64::from(channels) * 4;
        let pipe = self.finalscale_pipeline().clone();
        // Both passes use the plan's stride and row count. The temporary
        // never escapes to a length-dependent consumer.
        let tmp = self.pooled_at_least("finalscale-temp", temp_bytes);
        let temp_bytes = tmp.size();
        let dst = self.pooled("finalscale-dst", dst_bytes);
        self.last_twin_time = std::time::Duration::ZERO;
        for (from, to, params, (plan, max_taps)) in [
            (
                src,
                &tmp,
                [stride, first, ow, height, channels, 0, 0, 0],
                h,
            ),
            (&tmp, &dst, [ow, 0, ow, oh, channels, 1, 0, 0], v),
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
                        (!transient).then_some(0),
                        (!transient).then_some(1),
                    )
                };
                // Queue order protects the ordinary single dispatch. Long
                // tap vectors keep one bounded submission in flight.
                let elapsed = if transient {
                    // Export only accepts ordinary tap counts. Its row readback
                    // waits for the conversions and both passes in queue order.
                    let mut encoder = self.core.device.create_command_encoder(&Default::default());
                    record(self, &mut encoder);
                    self.core.queue.submit([encoder.finish()]);
                    std::time::Duration::ZERO
                } else if rows == params[3] { self.submit_prefix(record) } else { self.time_encoder(record) };
                self.last_twin_time += elapsed;
                if !transient && std::env::var_os("LX_P474_PROFILE").is_some() {
                    eprintln!("finalscale pass {} max taps {}: {:.3} ms", band[5], max_taps, elapsed.as_secs_f64()*1000.0);
                }
            }
        }
        if transient {
            drop(tmp);
            self.pool.destroy(temp_bytes);
        } else {
            self.pool.recycle(tmp, temp_bytes, IMAGE);
        }
        dst
    }
}
