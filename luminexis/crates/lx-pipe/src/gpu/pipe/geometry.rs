//! Bit-preserving geometric operations over tightly packed pixel buffers.
use super::{
    GpuError, GpuPipe, IMAGE, bind_n, build_stage, f32_from_bytes, param_buffer, read_bytes,
};

impl GpuPipe {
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
        let [_, _, ow, oh, channels, ..] = params;
        let dst_bytes = u64::from(out_stride) * u64::from(oh) * u64::from(channels) * 4;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if dst_bytes == 0 || dst_bytes > limit || src.size() > limit {
            return Err(GpuError::Message(
                "geometry buffer extent exceeds binding limits".into(),
            ));
        }
        let pipe = self
            .geometry
            .get_or_insert_with(|| {
                build_stage(
                    &self.core.device,
                    "geometry",
                    include_str!("../geometry.wgsl"),
                    "cs",
                    &[(0, true), (1, false), (2, true)],
                )
            })
            .clone();
        let uniform = param_buffer(&self.core.device, "geometry-params", 40);
        let dst = self.pooled("geometry-dst", dst_bytes);
        let mut words = [0u32; 10];
        words[..8].copy_from_slice(&params);
        words[8] = in_stride;
        words[9] = out_stride;
        self.core
            .queue
            .write_buffer(&uniform, 0, bytemuck::cast_slice(&words));
        let group = bind_n(&self.core.device, &pipe.layout, &[src, &dst, &uniform]);
        self.last_twin_time = self.time_encoder(|this, encoder| {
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
