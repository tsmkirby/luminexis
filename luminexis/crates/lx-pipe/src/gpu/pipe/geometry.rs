//! Bit-preserving geometric operations over tightly packed pixel buffers.
use super::{
    GpuError, GpuPipe, IMAGE, StagePipe, bind_n, build_stage_cached, build_stage_with_rounding, f32_from_bytes,
    param_buffer, read_bytes,
};

impl GpuPipe {
    pub(super) fn ashift_pipeline(&mut self) -> &StagePipe {
        self.ashift.get_or_insert_with(|| build_stage_cached(
            &self.core.device, "ashift", include_str!("../ashift.wgsl"), "cs",
            &[(0, true), (1, false), (2, true)], true, self.core.pipeline_cache.clone(),
        ))
    }

    pub(super) fn ashift_buffer(&mut self, src: &wgpu::Buffer, warp: lx_op_ashift::Warp,
        input: lx_op_ashift::Roi, out: lx_op_ashift::Roi) -> Result<wgpu::Buffer, GpuError> {
        let size = out.samples() as u64 * 16;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if size == 0 || size > limit || src.size() > limit || input.samples() as u64 * 16 > src.size() {
            return Err(GpuError::Message("ashift ROI exceeds binding limits".into()));
        }
        let (m, [cx, cy]) = warp.sampling_transform(out.scale);
        let mut words = [0u32; 21];
        words[..8].copy_from_slice(&[input.width, input.height, out.width, out.height,
            input.x, input.y, out.x, out.y].map(|n| n as u32));
        words[8..12].copy_from_slice(&[input.scale, out.scale, cx, cy].map(f32::to_bits));
        for (word, v) in words[12..].iter_mut().zip(m.into_iter().flatten()) { *word = v.to_bits(); }
        let pipe = self.ashift_pipeline().clone();
        let params = param_buffer(&self.core.device, "ashift params", 84);
        self.core.queue.write_buffer(&params, 0, bytemuck::cast_slice(&words));
        let dst = self.pooled("ashift", size);
        let group = bind_n(&self.core.device, &pipe.layout, &[src, &dst, &params]);
        self.last_twin_time = self.submit_prefix(|this, encoder| {
            this.record(encoder, &pipe.pipeline, &group, (out.width as u32).div_ceil(16),
                (out.height as u32).div_ceil(16), Some(0), Some(1))
        });
        Ok(dst)
    }

    pub(super) fn geometry_pipeline(&mut self) -> &StagePipe {
        self.geometry.get_or_insert_with(|| build_stage_cached(
            &self.core.device, "geometry", include_str!("../geometry.wgsl"), "cs",
            &[(0, true), (1, false), (2, true)], false, self.core.pipeline_cache.clone(),
        ))
    }

    /// Timestamp span of the most recent standalone geometry, gamma, finalscale or RCD evaluation.
    pub fn last_twin_time(&self) -> std::time::Duration {
        self.last_twin_time
    }

    /// Flip a local rectangle, with the CPU port's orientation bit convention.
    pub fn eval_flip(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        channels: u32,
        orientation: i32,
    ) -> Result<Vec<f32>, GpuError> {
        let (ow, oh) = if orientation & 4 != 0 {
            (height, width)
        } else {
            (width, height)
        };
        self.eval_geometry(
            input,
            [width, height, ow, oh, channels, orientation as u32, 0, 0],
        )
    }

    /// Copy a crop ROI, zero-filling samples outside the input rectangle.
    pub fn eval_crop(
        &mut self,
        input: &[f32],
        roi_in: lx_op_crop::Roi,
        roi_out: lx_op_crop::Roi,
        channels: u32,
    ) -> Result<Vec<f32>, GpuError> {
        let (dx, dy) = if roi_in.width == roi_out.width && roi_in.height == roi_out.height {
            (0, 0)
        } else {
            (
                roi_out.x.saturating_sub(roi_in.x),
                roi_out.y.saturating_sub(roi_in.y),
            )
        };
        self.eval_geometry(
            input,
            [
                roi_in.width.max(0) as u32,
                roi_in.height.max(0) as u32,
                roi_out.width.max(0) as u32,
                roi_out.height.max(0) as u32,
                channels,
                0,
                dx as u32,
                dy as u32,
            ],
        )
    }

    pub(super) fn eval_geometry(
        &mut self,
        input: &[f32],
        params: [u32; 8],
    ) -> Result<Vec<f32>, GpuError> {
        let [width, height, ow, oh, channels, ..] = params;
        if channels == 0 || channels > 4 {
            return Err(GpuError::Message(
                "geometry requires one to four channels".into(),
            ));
        }
        let src_bytes = u64::from(width) * u64::from(height) * u64::from(channels) * 4;
        let dst_bytes = u64::from(ow) * u64::from(oh) * u64::from(channels) * 4;
        if input.len() as u64 * 4 < src_bytes {
            return Err(GpuError::Message("geometry input shorter than ROI".into()));
        }
        if dst_bytes == 0 {
            return Ok(Vec::new());
        }
        if src_bytes == 0 {
            return Ok(vec![0.0; (dst_bytes / 4) as usize]);
        }
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if src_bytes.max(dst_bytes) > limit {
            return Err(GpuError::Message(
                "geometry exceeds storage buffer binding limit".into(),
            ));
        }
        let src = self.pooled("geometry-src", src_bytes);
        self.core.queue.write_buffer(
            &src,
            0,
            bytemuck::cast_slice(&input[..(src_bytes / 4) as usize]),
        );
        let dst = self.geometry_buffer(&src, params, width, ow);
        self.pool.recycle(src, src_bytes, IMAGE);
        let dst = dst?;
        let result = read_bytes(&self.core, &dst, dst_bytes).map(|bytes| f32_from_bytes(&bytes));
        self.pool.recycle(dst, dst_bytes, IMAGE);
        result
    }
    /// Device-to-device geometry, allowing padded graph checkpoints.
    pub(super) fn geometry_buffer(
        &mut self,
        src: &wgpu::Buffer,
        params: [u32; 8],
        in_stride: u32,
        out_stride: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        self.geometry_buffer_to(src, params, in_stride, out_stride, false)
    }

    /// `any_plane` lets the result use a larger idle plane.
    pub(super) fn geometry_buffer_to(
        &mut self,
        src: &wgpu::Buffer,
        params: [u32; 8],
        in_stride: u32,
        out_stride: u32,
        any_plane: bool,
    ) -> Result<wgpu::Buffer, GpuError> {
        let [_, _, ow, oh, channels, ..] = params;
        let dst_bytes = u64::from(out_stride) * u64::from(oh) * u64::from(channels) * 4;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if dst_bytes == 0 || dst_bytes > limit || src.size() > limit {
            return Err(GpuError::Message(
                "geometry buffer extent exceeds binding limits".into(),
            ));
        }
        let pipe = self.geometry_pipeline().clone();
        let uniform = param_buffer(&self.core.device, "geometry-params", 40);
        let dst = if any_plane {
            self.pooled_at_least("geometry-dst", dst_bytes)
        } else {
            self.pooled("geometry-dst", dst_bytes)
        };
        let mut words = [0u32; 10];
        words[..8].copy_from_slice(&params);
        words[8] = in_stride;
        words[9] = out_stride;
        self.core
            .queue
            .write_buffer(&uniform, 0, bytemuck::cast_slice(&words));
        let group = bind_n(&self.core.device, &pipe.layout, &[src, &dst, &uniform]);
        self.last_twin_time = self.submit_prefix(|this, encoder| {
            this.record(
                encoder,
                &pipe.pipeline,
                &group,
                ow.div_ceil(16),
                oh.div_ceil(16),
                Some(0),
                Some(1),
            )
        });
        Ok(dst)
    }
}

impl GpuPipe {
    /// Evaluate rotatepixels over the supplied packed RGBA input and output ROIs.
    pub fn eval_rotatepixels(
        &mut self,
        input: &[f32],
        committed: lx_op_rotatepixels::Committed,
        roi_in: lx_op_rotatepixels::Roi,
        roi_out: lx_op_rotatepixels::Roi,
        iscale: f32,
        filter: lx_op_rotatepixels::Interpolator,
    ) -> Result<Vec<f32>, GpuError> {
        let src_bytes = rotatepixels_bytes(roi_in)?;
        let dst_bytes = rotatepixels_bytes(roi_out)?;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if src_bytes / 4 != input.len() as u64 || src_bytes.max(dst_bytes) > limit {
            return Err(GpuError::Message(
                "rotatepixels input does not match its ROI or binding limit".into(),
            ));
        }
        if dst_bytes == 0 {
            return Ok(Vec::new());
        }
        if src_bytes == 0 {
            return Ok(vec![0.0; (dst_bytes / 4) as usize]);
        }
        let src = self.pooled("rotatepixels-src", src_bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        let result = self.rotatepixels_buffer(&src, committed, roi_in, roi_out, iscale, filter);
        self.pool.recycle(src, src_bytes, IMAGE);
        let dst = result?;
        let result = read_bytes(&self.core, &dst, dst_bytes).map(|bytes| f32_from_bytes(&bytes));
        self.pool.recycle(dst, dst_bytes, IMAGE);
        result
    }

    pub(super) fn rotatepixels_buffer(
        &mut self,
        src: &wgpu::Buffer,
        committed: lx_op_rotatepixels::Committed,
        roi_in: lx_op_rotatepixels::Roi,
        roi_out: lx_op_rotatepixels::Roi,
        iscale: f32,
        filter: lx_op_rotatepixels::Interpolator,
    ) -> Result<wgpu::Buffer, GpuError> {
        let bytes = rotatepixels_bytes(roi_out)?;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if bytes == 0
            || bytes > limit
            || src.size() > limit
            || rotatepixels_bytes(roi_in)? > src.size()
        {
            return Err(GpuError::Message(
                "rotatepixels ROI exceeds buffer limits".into(),
            ));
        }
        let pipe = self
            .rotatepixels
            .get_or_insert_with(|| {
                let precise = self
                    .core
                    .device
                    .features()
                    .contains(wgpu::Features::SHADER_F64 | wgpu::Features::PASSTHROUGH_SHADERS);
                let source = include_str!("../rotatepixels.wgsl");
                let source = if precise {
                    std::borrow::Cow::Owned(
                        source.replace("native_rounding = false", "native_rounding = true"),
                    )
                } else {
                    std::borrow::Cow::Borrowed(source)
                };
                build_stage_with_rounding(
                    &self.core.device,
                    "rotatepixels",
                    &source,
                    "cs",
                    &[(0, true), (1, false), (2, true)],
                    precise,
                )
            })
            .clone();
        let [dx, dy] = committed.raster_offset(roi_in, iscale);
        let [m0, m1, m2, m3] = committed.matrix.map(f32::to_bits);
        let words = [
            roi_in.width as u32,
            roi_in.height as u32,
            roi_out.width as u32,
            roi_out.height as u32,
            roi_out.x as u32,
            roi_out.y as u32,
            filter.id() as u32,
            0,
            m0,
            m1,
            m2,
            m3,
            dx.to_bits(),
            dy.to_bits(),
            0,
            0,
        ];
        let uniform = param_buffer(&self.core.device, "rotatepixels params", 64);
        self.core
            .queue
            .write_buffer(&uniform, 0, bytemuck::cast_slice(&words));
        let dst = self.pooled("rotatepixels-dst", bytes);
        let group = bind_n(&self.core.device, &pipe.layout, &[src, &dst, &uniform]);
        self.last_twin_time = self.time_encoder(|this, encoder| {
            this.record(
                encoder,
                &pipe.pipeline,
                &group,
                (roi_out.width as u32).div_ceil(16),
                (roi_out.height as u32).div_ceil(16),
                Some(0),
                Some(1),
            )
        });
        Ok(dst)
    }
}

fn rotatepixels_bytes(roi: lx_op_rotatepixels::Roi) -> Result<u64, GpuError> {
    u64::try_from(roi.width)
        .ok()
        .zip(u64::try_from(roi.height).ok())
        .and_then(|(w, h)| w.checked_mul(h)?.checked_mul(16))
        .ok_or_else(|| GpuError::Message("invalid rotatepixels ROI".into()))
}
