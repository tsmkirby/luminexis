//! Resident colourout preview of the CPU's Little CMS transform stages.

use super::{
    GpuError, GpuPipe, IMAGE, Stage, StagePipe, bind_n, build_stage_with_rounding, param_buffer,
    read_bytes,
};
use lx_cms::{PreviewCurve, PreviewStage, PreviewTables};
use lx_op_colorout::{Piece, ProfileMode};
use std::time::Duration;

const MAX_STAGES: usize = 24;
const STAGE_WORDS: usize = 8;
const BAND_PIXELS: u32 = 512_000;

#[derive(Default)]
pub(super) struct State {
    stage: Option<StagePipe>,
    installed: Option<ResidentProof>,
    active: Option<ProfileMode>,
}

#[derive(Clone)]
struct ResidentProof {
    data: wgpu::Buffer,
    matrices: wgpu::Buffer,
    layout: [u32; 4],
    alarm: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    extent: [u32; 4],
    program: [u32; 4],
    alarm: [f32; 4],
}

fn pack(tables: PreviewTables) -> (Vec<u32>, Vec<f32>) {
    let count = tables.color.len() + tables.gamut.as_ref().map_or(0, Vec::len);
    let mut words = vec![0u32; STAGE_WORDS * count];
    let mut matrices = Vec::new();
    for (i, stage) in tables
        .color
        .into_iter()
        .chain(tables.gamut.into_iter().flatten())
        .enumerate()
    {
        let mut record = [0u32; STAGE_WORDS];
        match stage {
            PreviewStage::Matrix {
                inputs,
                outputs,
                coefficients,
                offsets,
            } => {
                record[..4].copy_from_slice(&[1, inputs, outputs, matrices.len() as u32]);
                matrices.extend(coefficients.into_iter().map(|v| v as f32));
                matrices.extend(offsets.into_iter().map(|v| v as f32));
            }
            PreviewStage::LabToXyz => record[0] = 2,
            PreviewStage::XyzToLab => record[0] = 3,
            PreviewStage::LabV2ToV4 => record[0] = 4,
            PreviewStage::LabV4ToV2 => record[0] = 5,
            PreviewStage::Curves(curves) => {
                record[0] = 6;
                record[1] = curves.len() as u32;
                for (channel, curve) in curves.into_iter().enumerate() {
                    record[2 + channel] = words.len() as u32;
                    match curve {
                        PreviewCurve::Quantized(values) => {
                            words.extend(values.into_vec().into_iter().map(u32::from))
                        }
                        PreviewCurve::Sampled(values) => {
                            record[6] |= 1 << channel;
                            words.extend(values.into_vec().into_iter().map(f32::to_bits));
                        }
                    }
                }
            }
            PreviewStage::Clut16 {
                dimensions,
                outputs,
                values,
            } => {
                record[..4].copy_from_slice(&[
                    7,
                    dimensions.len() as u32,
                    outputs,
                    words.len() as u32,
                ]);
                record[4..].fill(1);
                record[4..4 + dimensions.len()].copy_from_slice(&dimensions);
                words.extend(values.into_iter().map(u32::from));
            }
            PreviewStage::ClipNegatives => record[0] = 8,
        }
        words[i * STAGE_WORDS..][..STAGE_WORDS].copy_from_slice(&record);
    }
    if words.is_empty() {
        words.push(0);
    }
    if matrices.is_empty() {
        matrices.push(0.0f32);
    }
    (words, matrices)
}

impl GpuPipe {
    /// Select the resolved CPU colorout proofing piece for native preview.
    /// Tables are uploaded once; refreshing a frame reuses the same buffers.
    pub fn set_native_soft_proof(&mut self, piece: Option<&Piece>) -> Result<(), GpuError> {
        let proof = piece.map(|piece| self.upload_proof(piece)).transpose()?;
        self.soft_proof.active = proof.as_ref().map(|proof| {
            if proof.layout[1] == 0 {
                ProfileMode::Softproof
            } else {
                ProfileMode::Gamutcheck
            }
        });
        self.soft_proof.installed = proof;
        self.plan.touch(Stage::ColorOut);
        Ok(())
    }

    /// Switch display modes without rebuilding the installed tables. Install a
    /// gamut-check piece to switch among all three modes.
    pub fn set_native_proof_mode(&mut self, mode: ProfileMode) -> Result<(), GpuError> {
        let next = (mode != ProfileMode::Normal).then_some(mode);
        if next.is_some()
            && self
                .soft_proof
                .installed
                .as_ref()
                .is_none_or(|proof| mode == ProfileMode::Gamutcheck && proof.layout[1] == 0)
        {
            return Err(GpuError::Message(
                "install a proofing piece for the requested preview mode".into(),
            ));
        }
        if self.soft_proof.active != next {
            self.soft_proof.active = next;
            self.plan.touch(Stage::ColorOut);
        }
        Ok(())
    }

    fn upload_proof(&self, piece: &Piece) -> Result<ResidentProof, GpuError> {
        self.require_f64("soft-proof preview")?;
        let tables = piece
            .proof_preview_tables()
            .map_err(|error| GpuError::Message(error.to_string()))?;
        let color = tables.color.len();
        let gamut = tables.gamut.as_ref().map_or(0, Vec::len);
        if color > MAX_STAGES || gamut > MAX_STAGES {
            return Err(GpuError::Message(
                "ICC preview pipeline exceeds shader stage limit".into(),
            ));
        }
        let alarm = [tables.alarm[0], tables.alarm[1], tables.alarm[2], 0.0];
        let (words, coefficients) = pack(tables);
        let table_bytes = words.len() as u64 * 4;
        let limit = u64::from(self.core.device.limits().max_storage_buffer_binding_size);
        if table_bytes > limit {
            return Err(GpuError::Message(
                "ICC preview tables exceed storage binding limit".into(),
            ));
        }
        let data = param_buffer(&self.core.device, "ICC preview tables", table_bytes);
        let matrices = param_buffer(
            &self.core.device,
            "ICC preview matrices",
            coefficients.len() as u64 * 4,
        );
        self.core
            .queue
            .write_buffer(&data, 0, bytemuck::cast_slice(&words));
        self.core
            .queue
            .write_buffer(&matrices, 0, bytemuck::cast_slice(&coefficients));
        Ok(ResidentProof {
            data,
            matrices,
            layout: [
                color as u32,
                u32::from(piece.mode == ProfileMode::Gamutcheck as i32),
                gamut as u32,
                0,
            ],
            alarm,
        })
    }

    /// Evaluate a preview in display bytes, taking a tight LabA input.
    pub fn eval_soft_proof(
        &mut self,
        input: &[f32],
        w: u32,
        h: u32,
        piece: &Piece,
    ) -> Result<Vec<u8>, GpuError> {
        let proof = self.upload_proof(piece)?;
        let (src, bytes) = self.upload_proof_input(input, w, h)?;
        let result = self.proof_buffer(&src, w, h, &proof);
        self.pool.recycle(src, bytes, IMAGE);
        let (encoded, _) = result;
        let display = self.gamma_buffer(&encoded, w, h, w, &Default::default(), 255, true)?;
        self.pool.recycle(encoded, bytes, IMAGE);
        let result = read_bytes(&self.core, &display, bytes / 4);
        self.pool.recycle(display, bytes / 4, IMAGE);
        result
    }

    /// Returns table preparation/upload time and `(GPU, wall)` per frame.
    pub fn bench_soft_proof(
        &mut self,
        input: &[f32],
        w: u32,
        h: u32,
        piece: &Piece,
        repeats: usize,
    ) -> Result<(Duration, Vec<(Duration, Duration)>), GpuError> {
        let start = std::time::Instant::now();
        let proof = self.upload_proof(piece)?;
        self.core.queue.submit([]);
        self.core.wait();
        let preparation = start.elapsed();
        let (src, bytes) = self.upload_proof_input(input, w, h)?;
        self.core.queue.submit([]);
        self.core.wait();
        let result = (0..repeats)
            .map(|_| {
                let start = std::time::Instant::now();
                let (encoded, proof_time) = self.proof_buffer(&src, w, h, &proof);
                let display = self.gamma_buffer(&encoded, w, h, w, &Default::default(), 255, true);
                self.pool.recycle(encoded, bytes, IMAGE);
                self.pool.recycle(display?, bytes / 4, IMAGE);
                Ok((proof_time + self.last_twin_time, start.elapsed()))
            })
            .collect::<Result<Vec<_>, GpuError>>();
        self.pool.recycle(src, bytes, IMAGE);
        Ok((preparation, result?))
    }

    fn upload_proof_input(
        &mut self,
        input: &[f32],
        w: u32,
        h: u32,
    ) -> Result<(wgpu::Buffer, u64), GpuError> {
        if w == 0 || h == 0 || w.max(h) > 8192 {
            return Err(GpuError::Message(
                "invalid Lab extent for GPU proofing".into(),
            ));
        }
        let bytes = u64::from(w) * u64::from(h) * 16;
        if input.len() as u64 * 4 != bytes
            || bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size)
        {
            return Err(GpuError::Message(
                "invalid Lab storage for GPU proofing".into(),
            ));
        }
        let src = self.pooled("soft-proof Lab input", bytes);
        self.core
            .queue
            .write_buffer(&src, 0, bytemuck::cast_slice(input));
        Ok((src, bytes))
    }

    pub(super) fn native_proof_buffer(
        &mut self,
        working: &wgpu::Buffer,
        w: u32,
        h: u32,
    ) -> Option<wgpu::Buffer> {
        let mode = self.soft_proof.active?;
        let mut proof = self.soft_proof.installed.clone()?;
        if mode == ProfileMode::Softproof {
            proof.layout[1] = 0;
            proof.layout[2] = 0;
        }
        let bytes = working.size();
        let lab = self.pooled("soft-proof native Lab", bytes);
        let conversion = self.native_lab_convert(working, &lab, [w, h, w], false, false);
        let (output, elapsed) = self.proof_buffer(&lab, w, h, &proof);
        self.pool.recycle(lab, bytes, IMAGE);
        self.last_twin_time = elapsed + conversion;
        Some(output)
    }

    fn proof_buffer(
        &mut self,
        src: &wgpu::Buffer,
        w: u32,
        h: u32,
        proof: &ResidentProof,
    ) -> (wgpu::Buffer, Duration) {
        let stage = self
            .soft_proof
            .stage
            .get_or_insert_with(|| {
                build_stage_with_rounding(
                    &self.core.device,
                    "ICC proof preview",
                    include_str!("../soft_proof.wgsl"),
                    "proof",
                    &[(0, true), (1, false), (2, true), (3, true), (4, true)],
                    true,
                )
            })
            .clone();
        let dst = self.pooled("soft-proof RGB output", u64::from(w) * u64::from(h) * 16);
        let param_buf = param_buffer(&self.core.device, "ICC proof preview parameters", 48);
        let bind = bind_n(
            &self.core.device,
            &stage.layout,
            &[src, &dst, &proof.data, &proof.matrices, &param_buf],
        );
        let mut elapsed = Duration::ZERO;
        let rows = (BAND_PIXELS / w / 16).max(1) * 16;
        for start in (0..h).step_by(rows as usize) {
            let count = rows.min(h - start);
            let params = Params {
                extent: [w, h, start, count],
                program: proof.layout,
                alarm: proof.alarm,
            };
            self.core
                .queue
                .write_buffer(&param_buf, 0, bytemuck::bytes_of(&params));
            elapsed += self.time_encoder(|this, encoder| {
                this.record(
                    encoder,
                    &stage.pipeline,
                    &bind,
                    w.div_ceil(16),
                    count.div_ceil(16),
                    Some(0),
                    Some(1),
                );
            });
        }
        (dst, elapsed)
    }
}
