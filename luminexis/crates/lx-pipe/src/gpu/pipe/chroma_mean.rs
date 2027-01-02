//! The one number in Defringe that depends on the whole photo, measured on the
//! finished picture of the graph. Only the sums of small tiles are read back.
use super::{build_stage_cached, param_buffer, with_readback, bind_n, GpuError, GpuPipe, StagePipe, IMAGE};
use lx_op_filmicrgb::color::LIN_REC2020;

/// Workgroup storage of the shader, in bytes: two planes of pairs and the parts.
const SHARED: u32 = (2025 + 1408) * 8 + 256 * 4;
/// Pixels of a submission. Keeps a batch short on slow cards.
const BATCH: u32 = 12_000_000;

impl GpuPipe {
    pub(super) fn chroma_mean_pipeline(&mut self) -> StagePipe {
        let (device, cache) = (&self.core.device, self.core.pipeline_cache.clone());
        self.chroma_mean.get_or_insert_with(|| build_stage_cached(device, "chroma mean",
            include_str!("../chroma_mean.wgsl"), "chroma_mean", &[(0, true), (1, false), (2, true)], false, cache)).clone()
    }

    /// Mean squared distance of every pixel's Oklab chroma from its blurred
    /// surroundings, over the resident picture. `kernel` runs from the centre out.
    pub(crate) fn mean_chroma_deviation(&mut self, kernel: &[f32]) -> Result<f32, GpuError> {
        let limits = self.core.device.limits();
        let radius = kernel.len() as u32 - 1;
        // The largest core whose two planes fit the shader's arrays.
        let core = (1..=32).rev().find(|c| (c + 2 * radius).pow(2) <= 2025 && c * (c + 2 * radius) <= 1408)
            .filter(|_| kernel.len() <= 16 && limits.max_compute_workgroup_storage_size >= SHARED)
            .ok_or_else(|| GpuError::Message("blur too wide for the chroma mean".into()))?;
        let frame = self.native_scaled.clone().ok_or_else(|| GpuError::Message("no native frame".into()))?;
        let [w, h] = [frame.width, frame.height];
        if u64::from(w) * u64::from(h) * 16 > u64::from(limits.max_storage_buffer_binding_size) {
            return Err(GpuError::Message("picture too large for the chroma mean".into()));
        }
        let stage = self.chroma_mean_pipeline();
        let (cols, rows) = (w.div_ceil(core), h.div_ceil(core));
        let bytes = u64::from(cols) * u64::from(rows) * 4;
        let sums = self.pooled("chroma mean", bytes);
        let mut words = [0u32; 56];
        words[..8].copy_from_slice(&[w, h, w, frame.lab.into(), core, radius, 0, cols]);
        let mut put = |at: usize, row: &[f32]| for (word, v) in words[at..].iter_mut().zip(row) { *word = v.to_bits(); };
        for i in 0..3 {
            put(8 + 4 * i, &LIN_REC2020.matrix_out[i][..3]);
            put(20 + 4 * i, &lx_gc_defringe::Oklab::for_working_space().to_lms[i]);
        }
        for i in 0..2 { put(32 + 4 * i, &lx_gc_defringe::LMS_TO_LAB[i + 1]); }
        put(40, kernel);
        let step = (BATCH / (w * core)).max(1);
        for first in (0..rows).step_by(step as usize) {
            words[6] = first;
            let params = param_buffer(&self.core.device, "chroma mean parameters", size_of_val(&words) as u64);
            self.core.queue.write_buffer(&params, 0, bytemuck::cast_slice(&words));
            let group = bind_n(&self.core.device, &stage.layout, &[&frame.buf, &sums, &params]);
            let mut encoder = self.core.device.create_command_encoder(&Default::default());
            self.record(&mut encoder, &stage.pipeline, &group, cols, step.min(rows - first), None, None);
            self.core.queue.submit([encoder.finish()]);
        }
        let total = with_readback(&self.core, &sums, bytes, |view|
            bytemuck::cast_slice::<u8, f32>(view).iter().map(|&v| f64::from(v)).sum::<f64>());
        self.pool.recycle(sums, bytes, IMAGE);
        Ok((total? / (f64::from(w) * f64::from(h))) as f32)
    }

    /// A part of the resident picture as linear Rec.2020, through the same
    /// conversion as a published detail window.
    pub(crate) fn read_linear_part(&mut self, [x, y, w, h]: [u32; 4]) -> Result<lx_core::ImageF32, GpuError> {
        let (width, height) = self.native_frame_size()?;
        if w == 0 || h == 0 || w > width || h > height || x > width - w || y > height - h {
            return Err(GpuError::Message("invalid picture part".into()));
        }
        let frame = self.native_scaled.as_ref().unwrap().clone();
        let bytes = u64::from(w) * u64::from(h) * 16;
        let mut lab = self.geometry_buffer(&frame.buf, [width, height, w, h, 4, 0, x, y], width, w)?;
        if !frame.lab {
            let converted = self.pooled("detail Lab", bytes);
            self.native_lab_convert(&lab, &converted, [w, h, w], false, true);
            self.pool.recycle(std::mem::replace(&mut lab, converted), bytes, IMAGE);
        }
        let linear = self.pooled("detail linear", bytes);
        self.native_lab_convert(&lab, &linear, [w, h, w], true, true);
        self.pool.recycle(lab, bytes, IMAGE);
        let pixels = self.read_packed(&linear, w, h);
        self.pool.recycle(linear, bytes, IMAGE);
        lx_core::ImageF32::new(w, h, 4, pixels?).map_err(|e| GpuError::Message(e.to_string()))
    }
}
