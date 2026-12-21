//! Full-resolution Bayer RCD, with bounded batches of 112-pixel tiles.
use super::{
    GpuError, GpuPipe, IMAGE, bind_n, build_stage_with_rounding, f32_from_bytes, param_buffer,
    read_bytes,
};
const BATCH: u32 = 32;
const TILE: u32 = 112;
const VALID: u32 = 92;
const SHADER: &str = include_str!("../rcd.wgsl");
// CPU port's proven rcpss mantissas, copied from rcp_table.rs, little-endian.
pub(super) const RCP: &[u8; 8192] = include_bytes!("../rcd_rcp.bin");

pub(super) enum PpgMode {
    Standalone(f32),
    LmmseBorder,
}

/// A post-rawprepare Bayer word has one red, two green, and one blue site.
pub(super) fn standard_bayer(filters: u32) -> bool {
    let byte = filters & 255;
    if filters != byte * 0x01010101 {
        return false;
    }
    let mut counts = [0; 4];
    for i in 0..4 {
        counts[((byte >> (2 * i)) & 3) as usize] += 1;
    }
    counts == [1, 2, 1, 0] && ((byte & 3) == 1) == (((byte >> 6) & 3) == 1)
}

impl GpuPipe {
    pub fn eval_rcd(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
    ) -> Result<Vec<f32>, GpuError> {
        let count = u64::from(width) * u64::from(height);
        if count == 0 {
            return Ok(Vec::new());
        }
        if input.len() as u64 != count
            || !standard_bayer(filters)
            || !scaler.is_finite()
            || scaler <= 0.0
        {
            return Err(GpuError::Message(
                "invalid RCD mosaic, Bayer filters or scaler".into(),
            ));
        }
        let src_bytes = count * 4;
        let dst_bytes = count * 16;
        if dst_bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message(
                "RCD exceeds storage binding limit".into(),
            ));
        }
        let src = self.pooled("rcd mosaic", src_bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        let dst = self.rcd_buffer(&src, width, height, filters, scaler);
        self.pool.recycle(src, src_bytes, IMAGE);
        let dst = dst?;
        let result = read_bytes(&self.core, &dst, dst_bytes).map(|b| f32_from_bytes(&b));
        self.pool.recycle(dst, dst_bytes, IMAGE);
        result
    }

    /// Fixture replay with the CPU port's full-frame tile-grid phase. The
    /// extension is an edge-replicated halo; only the original ROI is returned.
    pub fn eval_rcd_at(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        origin: [i64; 2],
    ) -> Result<Vec<f32>, GpuError> {
        let px = origin[0].rem_euclid(VALID as i64) as u32;
        let py = origin[1].rem_euclid(VALID as i64) as u32;
        if (px == 0 && py == 0) || width < 20 || height < 20 {
            return self.eval_rcd(input, width, height, filters, scaler);
        }
        if input.len() as u64 != u64::from(width) * u64::from(height) {
            return Err(GpuError::Message(
                "RCD origin replay extent mismatch".into(),
            ));
        }
        let pw = width + px;
        let ph = height + py;
        let mut padded = Vec::with_capacity(pw as usize * ph as usize);
        for y in 0..ph {
            for x in 0..pw {
                padded.push(input[(y.saturating_sub(py) * width + x.saturating_sub(px)) as usize]);
            }
        }
        let output = self.eval_rcd(&padded, pw, ph, filters, scaler)?;
        let mut result = Vec::with_capacity(width as usize * height as usize * 4);
        for y in py..ph {
            let start = ((y * pw + px) * 4) as usize;
            result.extend_from_slice(&output[start..start + width as usize * 4]);
        }
        Ok(result)
    }

    pub(super) fn rcd_buffer(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
    ) -> Result<wgpu::Buffer, GpuError> {
        self.rcd_or_ppg_buffer(src, width, height, filters, scaler, None)
    }

    pub(super) fn rcd_or_ppg_buffer(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        ppg: Option<PpgMode>,
    ) -> Result<wgpu::Buffer, GpuError> {
        let dst_bytes = u64::from(width) * u64::from(height) * 16;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if dst_bytes == 0
            || dst_bytes > limit
            || src.size() < dst_bytes / 4
            || !standard_bayer(filters)
            || !scaler.is_finite()
            || scaler <= 0.0
        {
            return Err(GpuError::Message("invalid RCD device input".into()));
        }
        let bindings = &[(0, true), (1, false), (2, false), (3, true), (4, true)];
        let (tiles, border) = self
            .rcd
            .get_or_insert_with(|| {
                (
                    build_stage_with_rounding(
                        &self.core.device,
                        "rcd tiles",
                        SHADER,
                        "tiles",
                        bindings,
                        true,
                    ),
                    build_stage_with_rounding(
                        &self.core.device,
                        "rcd border",
                        SHADER,
                        "border",
                        bindings,
                        true,
                    ),
                )
            })
            .clone();
        let dst = self.pooled("rcd rgba", dst_bytes);
        let ppg_only = ppg.is_some();
        let border = if ppg_only {
            self.ppg_render.get_or_insert_with(|| {
                build_stage_with_rounding(&self.core.device, "PPG", SHADER, "ppg_render", bindings, true)
            }).clone()
        } else {
            border
        };
        let (threshold, border_step) = match ppg {
            Some(PpgMode::Standalone(threshold)) => (threshold, 1),
            Some(PpgMode::LmmseBorder) => (0.0, 7),
            None => (scaler, 0),
        };
        let use_median = ppg_only && threshold > 0.0;
        let work_bytes = if use_median {
            dst_bytes / 4
        } else if ppg_only {
            4
        } else {
            u64::from(BATCH * TILE * TILE * 9 * 4)
        };
        let work = self.pooled("rcd scratch", work_bytes);
        let table = param_buffer(&self.core.device, "rcd reciprocal", 8192);
        self.core.queue.write_buffer(&table, 0, RCP);
        let (tx, ty) = if !ppg_only && width >= 20 && height >= 20 {
            (
                (width - 20).max(1).div_ceil(VALID),
                (height - 20).max(1).div_ceil(VALID),
            )
        } else {
            (0, 0)
        };
        let params = [
            width,
            height,
            filters,
            threshold.to_bits(),
            (1.0 / scaler).to_bits(),
            tx,
            ty,
            0,
            0,
            border_step,
        ];
        let border_params = param_buffer(&self.core.device, "rcd border params", 40);
        self.core
            .queue
            .write_buffer(&border_params, 0, bytemuck::cast_slice(&params));
        let group = bind_n(
            &self.core.device,
            &border.layout,
            &[src, &dst, &work, &border_params, &table],
        );
        let mut median_time = std::time::Duration::ZERO;
        if use_median {
            let median = self.ppg_median.get_or_insert_with(|| {
                build_stage_with_rounding(&self.core.device, "PPG green median", SHADER, "ppg_median", bindings, true)
            }).clone();
            let median_group = bind_n(
                &self.core.device, &median.layout, &[src, &dst, &work, &border_params, &table],
            );
            median_time = self.time_encoder(|this, encoder| {
                this.record(encoder, &median.pipeline, &median_group, width.div_ceil(16), height.div_ceil(16), Some(0), Some(1));
            });
        }
        self.last_twin_time = median_time + self.time_encoder(|this, encoder| {
            this.record(
                encoder,
                &border.pipeline,
                &group,
                width.div_ceil(16),
                height.div_ceil(16),
                Some(0),
                Some(1),
            )
        });
        for first in (0..tx * ty).step_by(BATCH as usize) {
            let n = BATCH.min(tx * ty - first);
            let mut groups = Vec::with_capacity(6);
            for step in 0..6 {
                let mut params = params;
                params[7] = first;
                params[8] = n;
                params[9] = step;
                let uniform = param_buffer(&self.core.device, "rcd tile params", 40);
                self.core
                    .queue
                    .write_buffer(&uniform, 0, bytemuck::cast_slice(&params));
                let group = bind_n(
                    &self.core.device,
                    &tiles.layout,
                    &[src, &dst, &work, &uniform, &table],
                );
                groups.push(group);
            }
            let elapsed = self.time_encoder(|this, encoder| {
                for (step, group) in groups.iter().enumerate() {
                    this.record(
                        encoder,
                        &tiles.pipeline,
                        group,
                        n * 7,
                        7,
                        (step == 0).then_some(0),
                        (step == 5).then_some(1),
                    );
                }
            });
            if elapsed >= std::time::Duration::from_millis(100) {
                self.pool.recycle(work, work_bytes, IMAGE);
                self.pool.recycle(dst, dst_bytes, IMAGE);
                return Err(GpuError::Message("RCD tile batch exceeded 100 ms".into()));
            }
            self.last_twin_time += elapsed;
        }
        self.pool.recycle(work, work_bytes, IMAGE);
        Ok(dst)
    }
}
