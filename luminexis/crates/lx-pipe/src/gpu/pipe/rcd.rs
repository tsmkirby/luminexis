//! Full-resolution Bayer RCD, with bounded batches of 112-pixel tiles.
use super::{
    GpuError, GpuPipe, IMAGE, Stage, bind_n, build_stage_cached, build_stage_with_rounding, f32_from_bytes, param_buffer,
    read_bytes,
};
const BATCH: u32 = 32;
const BATCHES_PER_SUBMISSION: usize = 8;
/// RCD submissions recorded ahead of the oldest unfinished one.
const QUEUED_SUBMISSIONS: usize = 3;
const WATCHDOG: std::time::Duration = std::time::Duration::from_millis(100);
const TILE: u32 = 112;
pub(super) const VALID: u32 = 92;
const SHADER: &str = include_str!("../rcd.wgsl");
// CPU port's proven rcpss mantissas, copied from rcp_table.rs, little-endian.
pub(super) const RCP: &[u8; 8192] = include_bytes!("../rcd_rcp.bin");
const RCD_BINDINGS: &[(u32, bool)] = &[(0, true), (1, false), (2, false), (3, true), (4, true)];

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
    /// Compile the stock Bayer source, resampling and color kernels before the first render.
    pub fn prewarm_native_bayer(&mut self) {
        if let Some(task) = self.start_native_bayer_prewarm() {
            task.join().expect("native Bayer pipeline preparation panicked");
        }
    }

    /// Prepare lazy pipelines on background threads. A render can concurrently
    /// stage the source and waits only for each pipeline when it is used.
    pub fn start_native_bayer_prewarm(&mut self) -> Option<std::thread::JoinHandle<()>> {
        self.start_native_prewarm(false)
    }

    /// Warm the Bayer graph and the drawn exposure kernels used by Develop.
    pub fn start_native_develop_prewarm(&mut self) -> Option<std::thread::JoinHandle<()>> {
        self.start_native_prewarm(true)
    }

    fn start_native_prewarm(&mut self, drawn_masks: bool) -> Option<std::thread::JoinHandle<()>> {
        if !self.core.device.features().contains(wgpu::Features::SHADER_F64) {
            return None;
        }
        let (tiles, border) = self.rcd_pipelines().clone();
        let lab = self.lab_pipeline(true).pipeline.clone();
        let resize = self.finalscale_pipeline().pipeline.clone();
        let ashift = self.ashift_pipeline().pipeline.clone();
        let geometry = self.geometry_pipeline().pipeline.clone();
        let mut stages: Vec<_> = [border.pipeline, tiles.pipeline].into_iter()
            .chain(self.raw.native_bayer_pipelines().cloned())
            .chain([lab, resize, geometry, ashift, self.hot_pipe.pipeline.clone(), self.structure_pipe.pipeline.clone(), self.copy_pipe.pipeline.clone(),
                self.exposure_pipe.pipeline.clone(), self.sigmoid_pipe.pipeline.clone(), self.curve_pipe.pipeline.clone(), self.creative_pipe.pipeline.clone(),self.vignette_pipe.pipeline.clone(),self.grain_pipe.pipeline.clone(), self.overlay_pipe.pipeline.clone(),self.glow_pipe.pipeline.clone()])
            .chain(self.cmte.bayer_pipelines().into_iter().cloned())
            .chain(self.twins.colorequal_pipelines()).collect();
        if drawn_masks {
            stages.push(self.ai_blend.pipeline.clone());
            stages.extend(self.clarity_pipelines());
            stages.extend(self.near_mixer_pipelines().map(|stage| stage.pipeline));
            stages.push(self.chroma_mean_pipeline().pipeline);
            stages.extend(self.texture_pipelines().map(|stage| stage.pipeline));
            stages.push(self.export_lab_pipeline().pipeline);
            stages.extend(self.ambient_pipelines().map(|stage| stage.pipeline));
            stages.extend(self.haze_pipelines(true).map(|stage| stage.pipeline));
            stages.extend(self.stock_sharpen_pipelines());
            stages.push(self.native_colorout_pipeline().pipeline.clone());
            stages.push(self.gamma_pipeline().pipeline.clone());
            stages.push(self.display_pipe.pipeline.clone());
        }
        let noise = self.noise_kernel.clone();
        let masks = drawn_masks.then(|| (self.grouped_mask_kernels.clone(), self.core.device.clone()));
        Some(std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let next = std::sync::atomic::AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| {
                        while let Some(stage) = stages.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                            stage.prewarm();
                        }
                    });
                }
            });
            if let Some((kernels, device)) = masks {
                noise.get_or_init(|| std::sync::Arc::new(super::super::DenoiseProfile::new(&device)));
                kernels.get_or_init(|| std::sync::Arc::new(super::super::ColorMaskKernels::new(&device)));
            }
            if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
                eprintln!("native Bayer background compile {:?}", start.elapsed());
            }
        }))
    }

    fn rcd_pipelines(&mut self) -> &(super::StagePipe, super::StagePipe) {
        self.rcd.get_or_insert_with(|| {
            let build = |label, entry| build_stage_cached(
                &self.core.device, label, SHADER, entry, RCD_BINDINGS, true,
                self.core.pipeline_cache.clone(),
            );
            (build("rcd tiles", "tiles"), build("rcd border", "border"))
        })
    }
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
        let bindings = RCD_BINDINGS;
        let (tiles, border) = self.rcd_pipelines().clone();
        // Rounded ROI endpoints can change the crop by a row or column.
        // Only scratch goes straight to the dimensioned resampler/crop.
        let capacity = if self.demosaic_is_scratch && dst_bytes >= 64 << 20 {
            dst_bytes.next_multiple_of(4 << 20).min(limit & !3)
        } else { dst_bytes };
        let dst = self.pooled_demosaic("rcd rgba", capacity);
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
        self.last_twin_time = median_time + self.submit_prefix(|this, encoder| {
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
        let tile_count = tx * ty;
        let batches_per_submission = if self.timestamps.is_some() && self.core.timestamp_period > 0.0 {
            BATCHES_PER_SUBMISSION
        } else {
            1
        };
        let slots = (tile_count.div_ceil(BATCH) as usize).min(batches_per_submission);
        let bindings: Vec<[_; 6]> = (0..slots).map(|_| {
            std::array::from_fn(|_| {
                let uniform = param_buffer(&self.core.device, "rcd tile params", 40);
                let group = bind_n(
                    &self.core.device, &tiles.layout, &[src, &dst, &work, &uniform, &table],
                );
                (uniform, group)
            })
        }).collect();
        let tiles_per_submission = BATCH * batches_per_submission as u32;
        // Product renders keep the queue fed: each submission stays as small as
        // before, but the next ones are recorded while it runs. The watchdog
        // measures the spacing of completions instead of device timestamps.
        let overlap = !self.profile_native_submission();
        let mut queued = std::collections::VecDeque::new();
        let mut completed = std::time::Instant::now();
        for first in (0..tile_count).step_by(tiles_per_submission as usize) {
            let batch_count = (tile_count - first).min(tiles_per_submission).div_ceil(BATCH);
            let batch_start = |index: usize| first + index as u32 * BATCH;
            let batch_size = |index| BATCH.min(tile_count - batch_start(index));
            let active = &bindings[..batch_count as usize];
            for (index, bindings) in active.iter().enumerate() {
                for (step, (uniform, _)) in bindings.iter().enumerate() {
                    let mut params = params;
                    params[7] = batch_start(index);
                    params[8] = batch_size(index);
                    params[9] = step as u32;
                    self.core.queue.write_buffer(uniform, 0, bytemuck::cast_slice(&params));
                }
            }
            let encode = |this: &Self, encoder: &mut wgpu::CommandEncoder| {
                for (index, bindings) in active.iter().enumerate() {
                    for (step, (_, group)) in bindings.iter().enumerate() {
                        this.record(
                            encoder, &tiles.pipeline, group, batch_size(index) * 7, 7,
                            (step == 0).then_some(2 * index as u32),
                            (step == 5).then_some(2 * index as u32 + 1),
                        );
                    }
                }
            };
            if overlap {
                let mut encoder = self.core.device.create_command_encoder(&Default::default());
                encode(self, &mut encoder);
                queued.push_back((self.core.queue.submit([encoder.finish()]), batch_count));
                if queued.len() < QUEUED_SUBMISSIONS { continue; }
                let (submission, batches) = queued.pop_front().unwrap();
                let waited = self.core.try_wait(Some(submission));
                let late = completed.elapsed() >= WATCHDOG * batches;
                completed = std::time::Instant::now();
                if waited.is_err() || late {
                    self.pool.recycle(work, work_bytes, IMAGE);
                    let size = dst.size();
                    self.pool.recycle(dst, size, IMAGE);
                    waited?;
                    return Err(GpuError::Message("RCD tile batch exceeded 100 ms".into()));
                }
                continue;
            }
            let timings = if let Some(ts) = self.timestamps.as_ref().filter(|_| batch_count > 1) {
                let started = std::time::Instant::now();
                let mut encoder = self.core.device.create_command_encoder(&Default::default());
                encode(self, &mut encoder);
                let queries = 2 * batch_count;
                encoder.resolve_query_set(&ts.set, 0..queries, &ts.resolve, 0);
                encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, u64::from(queries) * 8);
                let submission = self.core.queue.submit([encoder.finish()]);
                self.read_timestamps(
                    &[Stage::Demosaic; BATCHES_PER_SUBMISSION][..batch_count as usize], queries, submission,
                ).map(|times| {
                    if times.is_empty() { vec![started.elapsed()] }
                    else { times.into_iter().map(|(_, elapsed)| elapsed).collect() }
                })
            } else {
                Ok(vec![self.time_encoder(encode)])
            };
            match timings {
                Ok(times) if times.iter().all(|time| *time < WATCHDOG) => {
                    self.last_twin_time += times.into_iter().sum::<std::time::Duration>();
                }
                other => {
                    self.pool.recycle(work, work_bytes, IMAGE);
                    let size = dst.size();
                    self.pool.recycle(dst, size, IMAGE);
                    return Err(other.err().unwrap_or_else(|| GpuError::Message("RCD tile batch exceeded 100 ms".into())));
                }
            }
        }
        self.pool.recycle(work, work_bytes, IMAGE);
        Ok(dst)
    }
}
