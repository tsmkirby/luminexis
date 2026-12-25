use super::{
    GpuError, GpuPipe, IMAGE, bind_n, build_stage_with_rounding, param_buffer, read_bytes,
};

impl GpuPipe {
    pub(super) fn gamma_pipeline(&mut self) -> &super::StagePipe {
        self
            .gamma
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    &self.core.device,
                    "gamma",
                    include_str!("../gamma.wgsl"),
                    "cs",
                    &[(0, true), (1, false), (2, true)],
                    true,
                )
            })
    }

    /// Gamma's BGR byte conversion, preserving the caller's fourth byte.
    pub fn eval_gamma(
        &mut self,
        input: &[f32],
        width: u32,
        height: u32,
        ctx: &lx_op_gamma::Ctx,
        canary: u8,
    ) -> Result<Vec<u8>, GpuError> {
        let count = u64::from(width) * u64::from(height);
        if count == 0 {
            return Ok(Vec::new());
        }
        if input.len() as u64 != count * 4 {
            return Err(GpuError::Message("gamma input extent mismatch".into()));
        }
        let src_bytes = count * 16;
        let dst_bytes = count * 4;
        if src_bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message(
                "gamma exceeds storage binding limit".into(),
            ));
        }
        let src = self.pooled("gamma-src", src_bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        let dst = self.gamma_buffer(&src, width, height, width, ctx, canary, false)?;
        let result = read_bytes(&self.core, &dst, dst_bytes);
        self.pool.recycle(src, src_bytes, IMAGE);
        self.pool.recycle(dst, dst_bytes, IMAGE);
        result
    }

    /// Time the real resident gamma dispatch, with one upload and no readback.
    pub fn bench_gamma(&mut self, input: &[f32], width: u32, height: u32, repeats: usize)
        -> Result<Vec<std::time::Duration>, GpuError>
    {
        let bytes = u64::from(width) * u64::from(height) * 16;
        if bytes == 0 || input.len() as u64 * 4 != bytes ||
            bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message("invalid gamma benchmark extent".into()));
        }
        let src = self.pooled("gamma timing input", bytes);
        self.core.queue.write_buffer(&src, 0, bytemuck::cast_slice(input));
        self.core.queue.submit([]);
        self.core.wait();
        let mut samples = Vec::with_capacity(repeats);
        let ctx = lx_op_gamma::Ctx::default();
        for _ in 0..repeats {
            let dst = match self.gamma_buffer(&src, width, height, width, &ctx, 255, false) {
                Ok(dst) => dst,
                Err(err) => {
                    self.pool.recycle(src, bytes, IMAGE);
                    return Err(err);
                }
            };
            samples.push(self.last_twin_time);
            self.pool.recycle(dst, bytes / 4, IMAGE);
        }
        self.pool.recycle(src, bytes, IMAGE);
        Ok(samples)
    }

    /// Exact shape/format guards and caller-owned fourth bytes, as in the CPU
    /// port. The normal image graph always enters with four equal-size lanes.
    pub fn eval_gamma_into(
        &mut self,
        input: &[f32],
        ri: lx_op_gamma::Roi,
        channels: usize,
        output: &mut [u8],
        ro: lx_op_gamma::Roi,
        ctx: &lx_op_gamma::Ctx,
    ) -> Result<(), GpuError> {
        if channels != 4 {
            let copy = ri.samples().min(ro.samples()) * channels.min(4);
            if input.len() < ri.samples() * channels || output.len() < copy * 4 {
                return Err(GpuError::Message(
                    "gamma format guard buffer too small".into(),
                ));
            }
            output[..copy * 4].copy_from_slice(bytemuck::cast_slice(&input[..copy]));
            output[copy * 4..].fill(0);
            return Ok(());
        }
        if ri != ro {
            return Ok(());
        }
        let n = ri.samples();
        if input.len() < n * 4 || output.len() < n * 4 {
            return Err(GpuError::Message("gamma buffer too small".into()));
        }
        if n == 0 {
            return Ok(());
        }
        let src_bytes = n as u64 * 16;
        let dst_bytes = n as u64 * 4;
        let src = self.pooled("gamma input", src_bytes);
        let dst = self.pooled("gamma output", dst_bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(&input[..n * 4]));
        self.core.queue.write_buffer(&dst, 0, &output[..n * 4]);
        self.dispatch_gamma(
            &src,
            &dst,
            ri.width as u32,
            ri.height as u32,
            ri.width as u32,
            ctx,
            0,
            2,
        );
        let result = read_bytes(&self.core, &dst, dst_bytes);
        self.pool.recycle(src, src_bytes, IMAGE);
        self.pool.recycle(dst, dst_bytes, IMAGE);
        output[..n * 4].copy_from_slice(&result?);
        Ok(())
    }

    pub(super) fn gamma_buffer(
        &mut self,
        src: &wgpu::Buffer,
        width: u32,
        height: u32,
        stride: u32,
        ctx: &lx_op_gamma::Ctx,
        canary: u8,
        rgba_order: bool,
    ) -> Result<wgpu::Buffer, GpuError> {
        let dst_bytes = u64::from(width) * u64::from(height) * 4;
        let dst = self.pooled("gamma-dst", dst_bytes);
        self.dispatch_gamma(
            src,
            &dst,
            width,
            height,
            stride,
            ctx,
            canary,
            u32::from(rgba_order),
        );
        Ok(dst)
    }
    #[allow(clippy::too_many_arguments)]
    fn dispatch_gamma(
        &mut self,
        src: &wgpu::Buffer,
        dst: &wgpu::Buffer,
        width: u32,
        height: u32,
        stride: u32,
        ctx: &lx_op_gamma::Ctx,
        canary: u8,
        flags: u32,
    ) {
        let pipe = self.gamma_pipeline().clone();
        let uniform = param_buffer(&self.core.device, "gamma-params", 32);
        let params = [
            width,
            height,
            ctx.mask_display as u32,
            u32::from(ctx.channel_display == lx_op_gamma::ChannelDisplay::FalseColor),
            lx_op_gamma::clip(ctx.mask_mix).to_bits(),
            u32::from(canary),
            stride,
            flags,
        ];
        self.core
            .queue
            .write_buffer(&uniform, 0, bytemuck::cast_slice(&params));
        let group = bind_n(&self.core.device, &pipe.layout, &[src, dst, &uniform]);
        self.last_twin_time = self.time_encoder(|this, encoder| {
            this.record(
                encoder,
                &pipe.pipeline,
                &group,
                width.div_ceil(32),
                height.div_ceil(8),
                Some(0),
                Some(1),
            )
        });
    }
}
