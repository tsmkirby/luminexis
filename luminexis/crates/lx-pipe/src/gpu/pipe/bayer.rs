//! Bayer demosaic modes on device-resident linear camera mosaics.
use super::{
    GpuError, GpuPipe, IMAGE, bind_n, build_stage_with_rounding, f32_from_bytes, param_buffer,
    read_bytes, rcd::PpgMode, StagePipe,
};
pub use lx_op_demosaic_xtrans::DualOptions as BayerDualOptions;
use std::time::Duration;

/// Full-resolution Bayer methods available in the native GPU graph.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum BayerMode {
    /// Patterned Pixel Grouping.
    Ppg = 0,
    Amaze = 1,
    Vng4 = 2,
    Monochrome = 3,
    PhotositeColor = 4,
    #[default]
    Rcd = 5,
    Lmmse = 6,
    AmazeDual = 2049,
    RcdDual = 2053,
}

impl BayerMode {
    pub fn from_method(method: i32) -> Option<Self> {
        match method {
            0 => Some(Self::Ppg),
            1 => Some(Self::Amaze),
            2 => Some(Self::Vng4),
            3 => Some(Self::Monochrome),
            4 => Some(Self::PhotositeColor),
            5 => Some(Self::Rcd),
            6 => Some(Self::Lmmse),
            2049 => Some(Self::AmazeDual),
            2053 => Some(Self::RcdDual),
            _ => None,
        }
    }
}

impl GpuPipe {
    /// Evaluate a full-resolution Bayer mode and return contiguous camera RGBA.
    pub fn eval_bayer(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        mode: BayerMode,
    ) -> Result<Vec<f32>, GpuError> {
        self.eval_bayer_with_dual(
            input,
            width,
            height,
            filters,
            scaler,
            mode,
            BayerDualOptions::DEFAULT,
        )
    }

    /// Evaluate a Bayer mode with an explicit threshold, white balance and mask setting.
    pub fn eval_bayer_with_dual(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        mode: BayerMode,
        dual: BayerDualOptions,
    ) -> Result<Vec<f32>, GpuError> {
        let src = self.upload_bayer_eval(input, width, height, filters)?;
        let out = self.bayer_buffer(&src, width, height, filters, scaler, mode, 0.0, 1, dual);
        self.pool.recycle(src, input.len() as u64 * 4, IMAGE);
        self.read_bayer_eval(out?, [width, height])
    }

    /// Evaluate LMMSE with one of the five version-6 refinement settings.
    pub fn eval_lmmse(
        &mut self, input: &[f32], [width, height]: [u32; 2], filters: u32, scaler: f32, refine: u32,
    ) -> Result<Vec<f32>, GpuError> {
        let src = self.upload_bayer_eval(input, width, height, filters)?;
        let out = self.bayer_buffer(&src, width, height, filters, scaler, BayerMode::Lmmse,
                                    0.0, refine, BayerDualOptions::DEFAULT);
        self.pool.recycle(src, input.len() as u64 * 4, IMAGE);
        self.read_bayer_eval(out?, [width, height])
    }

    /// Evaluate PPG with a version-6 green median threshold.
    pub fn eval_bayer_ppg(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        filters: u32,
        threshold: f32,
    ) -> Result<Vec<f32>, GpuError> {
        if !(0.0..=1.0).contains(&threshold) {
            return Err(GpuError::Message("invalid PPG median threshold".into()));
        }
        let src = self.upload_bayer_eval(input, width, height, filters)?;
        let out = self.bayer_buffer(
            &src,
            width,
            height,
            filters,
            1.0,
            BayerMode::Ppg,
            threshold,
            1,
            BayerDualOptions::DEFAULT,
        );
        self.pool.recycle(src, input.len() as u64 * 4, IMAGE);
        self.read_bayer_eval(out?, [width, height])
    }

    /// RCD, or one-pass Markesteijn with an X-Trans pattern, on a resident mosaic.
    #[doc(hidden)]
    pub fn bench_resident_demosaic(
        &mut self, input: &[f32], [w, h]: [u32; 2], filters: u32, scaler: f32, xtrans: Option<&[[u8; 6]; 6]>,
    ) -> Result<(Duration, Vec<f32>), GpuError> {
        if input.len() as u64 != u64::from(w) * u64::from(h) {
            return Err(GpuError::Message("invalid mosaic length".into()));
        }
        self.bench_resident(input, input.len() as u64 * 16, |pipe, src| match xtrans {
            Some(cfa) => pipe.xtrans_buffer(src, w, h, cfa, super::xtrans::XTransMode::Markesteijn1),
            None => pipe.bayer_buffer(src, w, h, filters, scaler, BayerMode::Rcd, 0.0, 1, BayerDualOptions::DEFAULT),
        })
    }

    /// Time full-resolution demosaic on a resident mosaic using device timestamps.
    pub fn bench_bayer(
        &mut self,
        input: &[f32],
        [width, height]: [u32; 2],
        filters: u32,
        mode: BayerMode,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        self.bench_bayer_with_refinement(input, [width, height], filters, mode, 1, repeats)
    }

    /// Time Bayer demosaic with an explicit LMMSE refinement setting.
    pub fn bench_bayer_with_refinement(
        &mut self,
        input: &[f32],
        [width, height]: [u32; 2],
        filters: u32,
        mode: BayerMode,
        refine: u32,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        self.bench_bayer_mode(input, [width, height], filters, mode, refine, BayerDualOptions::DEFAULT, repeats)
    }

    /// Time Bayer demosaic with an explicit dual threshold, white balance and mask setting.
    pub fn bench_bayer_with_dual(
        &mut self,
        input: &[f32],
        dimensions: [u32; 2],
        filters: u32,
        mode: BayerMode,
        dual: BayerDualOptions,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        self.bench_bayer_mode(input, dimensions, filters, mode, 1, dual, repeats)
    }

    fn bench_bayer_mode(
        &mut self,
        input: &[f32],
        [width, height]: [u32; 2],
        filters: u32,
        mode: BayerMode,
        refine: u32,
        dual: BayerDualOptions,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        if !self.core.timestamps {
            return Err(GpuError::Message("Bayer GPU timestamps unavailable".into()));
        }
        let src = self.upload_bayer_eval(input, width, height, filters)?;
        let times = (0..repeats)
            .map(|_| {
                let dst = self.bayer_buffer(
                    &src, width, height, filters, 1.0, mode, 0.0, refine, dual,
                )?;
                let bytes = dst.size();
                self.pool.recycle(dst, bytes, IMAGE);
                Ok(self.last_twin_time)
            })
            .collect();
        self.pool.recycle(src, input.len() as u64 * 4, IMAGE);
        times
    }

    /// Evaluate darktable's CPU-compatible reduced-resolution Bayer sampler.
    /// Both passthrough modes use the mono sampler, as in the CPU dispatcher.
    pub fn eval_bayer_preview(
        &mut self,
        input: &[f32],
        dimensions: [u32; 2],
        output: [u32; 2],
        filters: u32,
        scale: f32,
        mode: BayerMode,
    ) -> Result<Vec<f32>, GpuError> {
        let params = self.bayer_preview_params(dimensions, output, filters, scale, mode)?;
        let [w, h] = dimensions;
        let src = self.upload_bayer_eval(input, w, h, filters)?;
        let dest = self.bayer_sampling_buffer(&src, params);
        self.pool.recycle(src, input.len() as u64 * 4, IMAGE);
        self.read_bayer_eval(dest, output)
    }

    /// Time the preview sampler on a resident mosaic using device timestamps.
    pub fn bench_bayer_preview(
        &mut self,
        input: &[f32],
        dimensions: [u32; 2],
        output: [u32; 2],
        filters: u32,
        scale: f32,
        mode: BayerMode,
        repeats: usize,
    ) -> Result<Vec<Duration>, GpuError> {
        if !self.core.timestamps {
            return Err(GpuError::Message("Bayer GPU timestamps unavailable".into()));
        }
        let params = self.bayer_preview_params(dimensions, output, filters, scale, mode)?;
        let [w, h] = dimensions;
        let src = self.upload_bayer_eval(input, w, h, filters)?;
        let times = (0..repeats)
            .map(|_| {
                let dest = self.bayer_sampling_buffer(&src, params);
                let bytes = dest.size();
                self.pool.recycle(dest, bytes, IMAGE);
                self.last_twin_time
            })
            .collect();
        self.pool.recycle(src, input.len() as u64 * 4, IMAGE);
        Ok(times)
    }

    pub(super) fn bayer_preview_params(
        &self,
        dimensions: [u32; 2],
        output: [u32; 2],
        filters: u32,
        scale: f32,
        mode: BayerMode,
    ) -> Result<[u32; 8], GpuError> {
        let mono = matches!(mode, BayerMode::Monochrome | BayerMode::PhotositeColor);
        let minimum = if mono { 3 } else { 6 };
        let footprint = 1.0 / scale;
        let [w, h] = dimensions;
        let [ow, oh] = output;
        if w < minimum
            || h < minimum
            || ow == 0
            || oh == 0
            || !footprint.is_finite()
            || footprint <= 0.0
            || footprint * ow.max(oh) as f32 >= i32::MAX as f32
            || u64::from(ow) * u64::from(oh) > self.bayer_pixel_limit()
            || !self.bayer_dispatch_fits(ow, oh)
        {
            return Err(GpuError::Message("invalid Bayer preview geometry".into()));
        }
        let samples = (footprint / if mono { 1.0 } else { 2.0 }).round() as u32;
        Ok([
            w,
            h,
            ow,
            oh,
            filters,
            if mono { 2 } else { 3 },
            footprint.to_bits(),
            samples,
        ])
    }

    fn bayer_pixel_limit(&self) -> u64 {
        u64::from(self.core.device.limits().max_storage_buffer_binding_size) / 16
    }

    fn bayer_dispatch_fits(&self, w: u32, h: u32) -> bool {
        w.max(h).div_ceil(16)
            <= self
                .core
                .device
                .limits()
                .max_compute_workgroups_per_dimension
    }

    fn upload_bayer_eval(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        filters: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        let count = u64::from(width) * u64::from(height);
        if count == 0
            || count != input.len() as u64
            || count > self.bayer_pixel_limit()
            || !super::rcd::standard_bayer(filters)
        {
            return Err(GpuError::Message("invalid Bayer mosaic".into()));
        }
        let src = self.pooled("Bayer mosaic", count * 4);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        Ok(src)
    }

    fn read_bayer_eval(
        &mut self,
        dest: wgpu::Buffer,
        [w, h]: [u32; 2],
    ) -> Result<Vec<f32>, GpuError> {
        let bytes = u64::from(w) * u64::from(h) * 16;
        let out = read_bytes(&self.core, &dest, bytes).map(|b| f32_from_bytes(&b));
        self.pool.recycle(dest, bytes, IMAGE);
        out
    }

    pub(super) fn bayer_buffer(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        mode: BayerMode,
        ppg_threshold: f32,
        lmmse_refine: u32,
        dual: BayerDualOptions,
    ) -> Result<wgpu::Buffer, GpuError> {
        if !self.bayer_dispatch_fits(width, height) {
            return Err(GpuError::Message(
                "Bayer extent exceeds device dispatch limit".into(),
            ));
        }
        let mode = if (width < 16 || height < 16)
            && matches!(mode, BayerMode::Rcd | BayerMode::RcdDual | BayerMode::Ppg |
                        BayerMode::Lmmse | BayerMode::Amaze | BayerMode::AmazeDual)
        {
            BayerMode::Vng4
        } else {
            mode
        };
        match mode {
            BayerMode::Rcd => self.rcd_buffer(src, width, height, filters, scaler),
            BayerMode::Amaze => self.amaze_buffer(src, width, height, filters, scaler),
            BayerMode::Lmmse => self.lmmse_buffer(src, width, height, filters, scaler, lmmse_refine),
            BayerMode::RcdDual | BayerMode::AmazeDual => {
                let dst = if mode == BayerMode::AmazeDual {
                    self.amaze_buffer(src, width, height, filters, scaler)?
                } else {
                    self.rcd_buffer(src, width, height, filters, scaler)?
                };
                if dual.threshold > 0.0 || dual.show_mask {
                    let mut params = [0; 44];
                    params[0] = width as i32;
                    params[1] = height as i32;
                    let filters4 = filters
                        | if filters & 3 == 1 {
                            0x03030303
                        } else {
                            0x0c0c0c0c
                        };
                    params[7] = filters4 as i32;
                    match self.dispatch_dual(src, &dst, width, height, &mut params, dual) {
                        Ok(time) => self.last_twin_time += time,
                        Err(error) => {
                            let bytes = dst.size();
                            self.pool.recycle(dst, bytes, IMAGE);
                            return Err(error);
                        }
                    }
                }
                Ok(dst)
            }
            BayerMode::Ppg => {
                self.rcd_or_ppg_buffer(src, width, height, filters, 1.0, Some(PpgMode::Standalone(ppg_threshold)))
            }
            BayerMode::Vng4 => self.bayer_vng_buffer(src, width, height, filters),
            BayerMode::Monochrome | BayerMode::PhotositeColor => {
                let method = u32::from(mode == BayerMode::PhotositeColor);
                Ok(self.bayer_sampling_buffer(
                    src,
                    [width, height, width, height, filters, method, 0, 0],
                ))
            }
        }
    }

    // Each pass starts after the previous tile has finished writing the same
    // scratch allocation. Keep it resident across bounded queue submissions.
    pub(super) fn record_ordered_bayer_passes<const N: usize>(
        &mut self,
        stage: &StagePipe,
        src: &wgpu::Buffer,
        output: &wgpu::Buffer,
        work: &wgpu::Buffer,
        tables: Option<&wgpu::Buffer>,
        passes: &[([u32; 2], [u32; N])],
        passes_per_submission: usize,
    ) -> Duration {
        let device = self.core.device.clone();
        let settings_size = (N * size_of::<u32>()) as u64;
        let alignment = u64::from(device.limits().min_storage_buffer_offset_alignment);
        let stride = settings_size.next_multiple_of(alignment);
        let mut parameters = vec![0u8; passes.len() * stride as usize];
        for ((_, words), bytes) in passes.iter().zip(parameters.chunks_exact_mut(stride as usize)) {
            bytes[..settings_size as usize].copy_from_slice(bytemuck::cast_slice(words));
        }
        let settings = param_buffer(&device, "Bayer tile params", parameters.len() as u64);
        self.core.queue.write_buffer(&settings, 0, &parameters);
        let mut elapsed = Duration::ZERO;
        for (batch, chunk) in passes.chunks(passes_per_submission).enumerate() {
            let groups: Vec<_> = chunk.iter().enumerate().map(|(i, (size, _))| {
                let index = batch * passes_per_submission + i;
                let params = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &settings, offset: index as u64 * stride,
                    size: wgpu::BufferSize::new(settings_size),
                });
                let entries = [
                    wgpu::BindGroupEntry { binding: 0, resource: src.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: output.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: work.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: params },
                    wgpu::BindGroupEntry { binding: 4, resource: tables.unwrap_or(work).as_entire_binding() },
                ];
                let count = 4 + usize::from(tables.is_some());
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Bayer tile pass"), layout: &stage.layout, entries: &entries[..count],
                });
                (*size, group)
            }).collect();
            elapsed += self.time_encoder(|this, encoder| {
                if batch == 0 { encoder.clear_buffer(work, 0, None); }
                for (i, ([nx, ny], group)) in groups.iter().enumerate() {
                    this.record(encoder, &stage.pipeline, group, *nx, *ny,
                                (i == 0).then_some(0), (i + 1 == groups.len()).then_some(1));
                }
            });
        }
        elapsed
    }

    // Independent virtual workers write disjoint scratch. One compute pass can
    // dispatch every worker that still has a tile at this serial step.
    pub(super) fn record_worker_bayer_rounds<const N: usize>(
        &mut self,
        stage: &StagePipe,
        src: &wgpu::Buffer,
        output: &wgpu::Buffer,
        work: &wgpu::Buffer,
        tables: Option<&wgpu::Buffer>,
        rounds: &[Vec<([u32; 2], [u32; N])>],
        rounds_per_submission: usize,
    ) -> Duration {
        let device = self.core.device.clone();
        let settings_size = (N * size_of::<u32>()) as u64;
        let alignment = u64::from(device.limits().min_storage_buffer_offset_alignment);
        let mut packed = Vec::new();
        let mut round_bindings = Vec::with_capacity(rounds.len());
        for round in rounds {
            let offset = (packed.len() as u64).next_multiple_of(alignment);
            packed.resize(offset as usize, 0);
            let mut nx = 1u32;
            let mut ny = 1u32;
            for (size, words) in round {
                packed.extend_from_slice(bytemuck::cast_slice(words));
                nx = nx.max(size[0]);
                ny = ny.max(size[1]);
            }
            let bytes = ((round.len() as u64) * settings_size).next_multiple_of(alignment);
            packed.resize((offset + bytes) as usize, 0);
            round_bindings.push((offset, bytes, nx, ny, round.len() as u32));
        }
        let settings = param_buffer(&device, "Bayer worker tile params", packed.len() as u64);
        self.core.queue.write_buffer(&settings, 0, &packed);
        let mut elapsed = Duration::ZERO;
        for (batch, chunk) in round_bindings.chunks(rounds_per_submission.max(1)).enumerate() {
            let prepared: Vec<_> = chunk
                .iter()
                .map(|&(offset, bytes, nx, ny, nz)| {
                    let params = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &settings,
                        offset,
                        size: wgpu::BufferSize::new(bytes.max(settings_size)),
                    });
                    let entries = [
                        wgpu::BindGroupEntry { binding: 0, resource: src.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: output.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: work.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 3, resource: params },
                        wgpu::BindGroupEntry { binding: 4, resource: tables.unwrap_or(work).as_entire_binding() },
                    ];
                    let count = 4 + usize::from(tables.is_some());
                    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Bayer worker tile pass"),
                        layout: &stage.layout,
                        entries: &entries[..count],
                    });
                    (nx, ny, nz, group)
                })
                .collect();
            elapsed += self.time_encoder(|this, encoder| {
                if batch == 0 { encoder.clear_buffer(work, 0, None); }
                for (round_i, (nx, ny, nz, group)) in prepared.iter().enumerate() {
                    let timestamp_writes = this.timestamps.as_ref().filter(|_| round_i == 0 || round_i + 1 == prepared.len()).map(|ts| {
                        wgpu::ComputePassTimestampWrites {
                            query_set: &ts.set,
                            beginning_of_pass_write_index: (round_i == 0).then_some(0),
                            end_of_pass_write_index: (round_i + 1 == prepared.len()).then_some(1),
                        }
                    });
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("lx-pipe twin workers"),
                        timestamp_writes,
                    });
                    pass.set_pipeline(&stage.pipeline);
                    pass.set_bind_group(0, group, &[]);
                    pass.dispatch_workgroups((*nx).max(1), (*ny).max(1), (*nz).max(1));
                }
            });
        }
        elapsed
    }

    pub(super) fn bayer_sampling_buffer(&mut self, src: &wgpu::Buffer, params: [u32; 8]) -> wgpu::Buffer {
        let stage = self
            .bayer_sampling
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    &self.core.device,
                    "Bayer preview and passthrough",
                    include_str!("../bayer.wgsl"),
                    "main",
                    &[(0, true), (1, false), (2, true)],
                    true,
                )
            })
            .clone();
        let [_, _, width, height, ..] = params;
        let dest = self.pooled("Bayer RGBA", u64::from(width) * u64::from(height) * 16);
        let settings = param_buffer(&self.core.device, "Bayer sampling params", 32);
        self.core
            .queue
            .write_buffer(&settings, 0, bytemuck::cast_slice(&params));
        let group = bind_n(&self.core.device, &stage.layout, &[src, &dest, &settings]);
        self.last_twin_time = self.time_encoder(|this, encoder| {
            this.record(
                encoder,
                &stage.pipeline,
                &group,
                width.div_ceil(16),
                height.div_ceil(16),
                Some(0),
                Some(1),
            );
        });
        dest
    }
}
