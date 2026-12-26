//! Display-referred Lab modules in the native linear Rec.2020 graph.

use super::{
    GpuError, GpuPipe, IMAGE, Stage, StagePipe, bind_n, build_stage_cached, param_buffer,
};
use lx_op_filmicrgb::color::LIN_REC2020;
use lx_op_shadhi::{Data, Params, commit};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Pipelines {
    pub(super) clarity_key: Option<u64>,
    pub(super) clarity_lab: Option<(u64, [u32; 3], wgpu::Buffer)>,
    convert: Option<StagePipe>,
    reference: Option<StagePipe>,
    export_in_place: Option<StagePipe>,
}

#[derive(PartialEq)]
pub(super) struct Shadhi {
    data: Data,
    roi_scale: f32,
    input_scale: f32,
}

#[derive(PartialEq)]
pub(super) struct LocalContrast {
    params: lx_op_bilat::Params,
    roi_scale: f32,
    input_scale: f32,
}

fn valid_scale(roi_scale: f32, input_scale: f32) -> bool {
    roi_scale.is_finite() && roi_scale > 0.0 && input_scale.is_finite() && input_scale > 0.0
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LabParams {
    image: [u32; 4],
    band: [u32; 4],
    rows: [[f32; 4]; 3],
}

impl GpuPipe {
    pub(crate) fn prepare_presence_checkpoints(&mut self, key: Option<u64>, haze: bool) {
        self.native_lab.clarity_key = key;
        if self.native_lab.clarity_lab.as_ref().is_some_and(|(old, _, _)| Some(*old) != key) {
            let (_, _, buf) = self.native_lab.clarity_lab.take().unwrap();
            let bytes = buf.size();
            self.pool.recycle(buf, bytes, IMAGE);
        }
        if key.is_some() || haze {
            // Dehaze starts at the camera. Clarity additionally keeps its Lab
            // input. Neither needs the prefix and pre-tail copies.
            self.native_prefix_key = 0;
            for buf in [self.native_prefix.take().map(|p| p.buf), self.native_pre_tail.take(),
                self.native_scaled.take().map(|frame| frame.buf), self.native_display.take().map(|frame| frame.buf)]
                .into_iter().flatten()
            {
                let bytes = buf.size();
                self.pool.recycle(buf, bytes, IMAGE);
            }
        }
    }

    /// Enable, edit or disable the v5 Lab module on the current native mosaic.
    pub fn set_native_shadhi(
        &mut self,
        params: Option<&Params>,
        roi_scale: f32,
        input_scale: f32,
    ) -> Result<(), GpuError> {
        let next = params.map(|params| Shadhi {
            data: commit(params),
            roi_scale,
            input_scale,
        });
        if next.is_some() && !valid_scale(roi_scale, input_scale) {
            return Err(GpuError::Message(
                "invalid native Shadows and highlights scale".into(),
            ));
        }
        let native = self
            .native
            .as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        if native.shadhi != next {
            native.shadhi = next;
            self.plan.touch(Stage::ShadowsHighlights);
        }
        Ok(())
    }

    /// Enable, edit or disable darktable's display-referred Local contrast.
    pub fn set_native_local_contrast(
        &mut self,
        params: Option<&lx_op_bilat::Params>,
        roi_scale: f32,
        input_scale: f32,
    ) -> Result<(), GpuError> {
        if params.is_some() && !valid_scale(roi_scale, input_scale) {
            return Err(GpuError::Message(
                "invalid native Local contrast scale".into(),
            ));
        }
        let next = params.copied().map(|params| LocalContrast {
            params,
            roi_scale,
            input_scale,
        });
        let native = self
            .native
            .as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        if native.local_contrast != next {
            native.local_contrast = next;
            self.plan.touch(Stage::LocalContrast);
        }
        Ok(())
    }

    pub(super) fn run_native_lab(
        &mut self,
        working: &wgpu::Buffer,
        extent: [u32; 3],
        shadhi: Option<&Shadhi>,
        contrast: Option<&LocalContrast>,
        sharpening: Option<super::capture_sharpen::Settings>,
        retain_lab: bool,
        reference: bool,
        times: &mut Vec<(Stage, Duration)>,
    ) -> Result<Option<wgpu::Buffer>, GpuError> {
        let bytes = working.size();
        // The exit conversion overwrites the working plane, so a one-shot band
        // that only sharpens can hold its Lab input there.
        let in_place = self.one_shot_band && reference && !retain_lab
            && shadhi.is_none() && contrast.is_none() && sharpening.is_some();
        let cached = self.native_lab.clarity_lab.as_ref()
            .filter(|(key, size, _)| Some(*key) == self.native_lab.clarity_key
                && *size == extent && contrast.is_some());
        let resumed = cached.is_some();
        let (mut lab, mut entry_time) = if let Some((_, _, input)) = cached {
            (input.clone(), Duration::ZERO)
        } else if in_place {
            let [width, height, stride] = extent;
            self.convert_export_lab_in_place(working, [width, height, stride, 0], 2);
            // The tail is finished, so sharpening can write into its first plane.
            // The grade that may follow reads the working plane only.
            self.recycle_images_plane(|images| &mut images.base);
            (working.clone(), Duration::ZERO)
        } else {
            let lab = self.pooled("native Lab input", bytes);
            let time = self.native_lab_convert(working, &lab, extent, false, reference);
            (lab, time)
        };
        if let Some(state) = shadhi.filter(|_| !resumed) {
            self.trace_native_stage("shadhi-input", &lab, [extent[0], extent[1], extent[2], 4])?;
            let processed = self.shadhi_buffer(
                &lab,
                extent,
                &state.data,
                state.roi_scale,
                state.input_scale,
            );
            self.pool.recycle(lab, bytes, IMAGE);
            lab = processed?;
            self.trace_native_stage("shadhi", &lab, [extent[0], extent[1], extent[2], 4])?;
            times.push((Stage::ShadowsHighlights, entry_time + self.last_twin_time));
            entry_time = Duration::ZERO;
        }
        if let Some(state) = contrast {
            let keep = self.native_lab.clarity_key.filter(|_| !self.transient_frame);
            if let Some(key) = keep {
                self.native_lab.clarity_lab = Some((key, extent, lab.clone()));
            }
            // Batch preview levels. Full frames keep the four-million-point
            // submission limit, without a host wait between bands.
            let processed = if state.input_scale == 1.0 && u64::from(extent[0]) * u64::from(extent[1]) <= 4_000_000 {
                self.local_contrast_preview(&lab, extent, &state.params, state.roi_scale)
            } else {
                self.local_contrast_buffer(&lab, extent, &state.params, state.input_scale, state.roi_scale)
            };
            match processed {
                Ok(processed) => {
                    if keep.is_none() && !resumed && processed != lab {
                        self.pool.recycle(lab, bytes, IMAGE);
                    }
                    lab = processed;
                }
                Err(error) => {
                    if keep.is_none() && !resumed {
                        self.pool.recycle(lab, bytes, IMAGE);
                    }
                    return Err(error);
                }
            }
            times.push((Stage::LocalContrast, entry_time + self.last_twin_time));
            entry_time = Duration::ZERO;
        }
        let extent = self.clarity_window.map_or(extent, |[_, _, w, h]| [w, h, w]);
        let bytes = lab.size();
        if let Some(settings) = sharpening {
            let dst = self.pooled("native Lab sharpening result", bytes);
            let elapsed = self.submit_prefix(|this, encoder| {
                let frame = super::capture_sharpen::Frame { src: &lab, dst: &dst, extent, scharr: None };
                this.encode_sharpening(encoder, settings, frame, Some(0), Some(1));
            });
            if !in_place {
                self.pool.recycle(lab, bytes, IMAGE);
            }
            lab = dst;
            times.push((Stage::Sharpen, entry_time + elapsed));
        }
        if retain_lab {
            return Ok(Some(lab));
        }
        let exit_time = self.native_lab_convert(&lab, working, extent, true, reference);
        self.pool.recycle(lab, bytes, IMAGE);
        // A grade alone also passes through Lab. No earlier stage has run
        // when the graph held everything up to here.
        match times.last_mut() {
            Some((_, time)) => *time += exit_time,
            None => times.push((Stage::Grade, entry_time + exit_time)),
        }
        Ok(None)
    }

    pub(super) fn native_lab_convert(
        &mut self,
        from: &wgpu::Buffer,
        to: &wgpu::Buffer,
        extent: [u32; 3],
        from_lab: bool,
        reference: bool,
    ) -> Duration {
        self.lab_convert(from, to, extent, u32::from(from_lab), reference)
    }

    pub(super) fn lab_pipeline(&mut self, reference: bool) -> &StagePipe {
        let (pipeline, source, entry) = if reference {
            (
                &mut self.native_lab.reference,
                concat!(
                    include_str!("../ucrt_math.wgsl"),
                    include_str!("../native_lab.wgsl"),
                    include_str!("../native_lab_reference.wgsl"),
                    include_str!("../native_lab_reference_dispatch.wgsl"),
                ),
                "convert_reference",
            )
        } else {
            (&mut self.native_lab.convert, include_str!("../native_lab.wgsl"), "convert")
        };
        pipeline
            .get_or_insert_with(|| {
                build_stage_cached(
                    &self.core.device,
                    "native Lab conversion",
                    source,
                    entry,
                    &[(0, true), (1, false), (2, true)],
                    true,
                    self.core.pipeline_cache.clone(),
                )
            })
    }

    pub(super) fn export_lab_pipeline(&mut self) -> StagePipe {
        self.native_lab.export_in_place.get_or_insert_with(|| build_stage_cached(
            &self.core.device, "export Lab conversion", concat!(
                include_str!("../ucrt_math.wgsl"),
                include_str!("../native_lab_reference.wgsl"),
                include_str!("../export_lab_convert.wgsl"),
            ), "convert_export_lab", &[(0, false), (1, true)], true,
            self.core.pipeline_cache.clone(),
        )).clone()
    }

    pub(super) fn convert_export_lab_in_place(
        &mut self, pixels: &wgpu::Buffer, extent: [u32; 4], mode: u32,
    ) {
        let stage = self.export_lab_pipeline();
        let mut words = [0; 32];
        words[..4].copy_from_slice(&extent);
        words[4] = mode;
        for (word, value) in words[8..].iter_mut().zip(
            LIN_REC2020.matrix_in[..3].iter().chain(&LIN_REC2020.matrix_out[..3]).flatten(),
        ) {
            *word = value.to_bits();
        }
        let block_rows = (4_000_000 / extent[0] / 16).max(1) * 16;
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        for start in (0..extent[1]).step_by(block_rows as usize) {
            let rows = block_rows.min(extent[1] - start);
            words[1] = rows;
            words[3] = extent[3] + start;
            let params = param_buffer(&self.core.device, "export Lab matrices", 128);
            self.core.queue.write_buffer(&params, 0, bytemuck::cast_slice(&words));
            let group = bind_n(&self.core.device, &stage.layout, &[pixels, &params]);
            self.record(&mut encoder, &stage.pipeline, &group, extent[0].div_ceil(16),
                rows.div_ceil(16), None, None);
        }
        self.core.queue.submit([encoder.finish()]);
    }

    pub(super) fn lab_convert(
        &mut self,
        from: &wgpu::Buffer,
        to: &wgpu::Buffer,
        [width, height, stride]: [u32; 3],
        direction: u32, // 0: RGB to Lab; 1: Lab to RGB; 2: neutral L* to RGB.
        reference: bool,
    ) -> Duration {
        let stage = self.lab_pipeline(reference).clone();
        let matrix = if direction != 0 {
            LIN_REC2020.matrix_out
        } else {
            LIN_REC2020.matrix_in
        };
        let mut params = LabParams {
            image: [width, height, stride, direction],
            band: [0; 4],
            rows: [matrix[0], matrix[1], matrix[2]],
        };
        let rows = (4_000_000 / width / 16).max(1) * 16;
        let mut bands = Vec::with_capacity(height.div_ceil(rows) as usize);
        for start in (0..height).step_by(rows as usize) {
            let count = rows.min(height - start);
            let params_buf = param_buffer(&self.core.device, "native Lab matrix", 80);
            params.band = [start, count, 0, 0];
            self.core.queue.write_buffer(&params_buf, 0, bytemuck::bytes_of(&params));
            bands.push((count, bind_n(&self.core.device, &stage.layout, &[from, to, &params_buf])));
        }
        self.submit_prefix(|this, encoder| {
            for (index, (count, group)) in bands.iter().enumerate() {
                this.record(
                    encoder,
                    &stage.pipeline,
                    group,
                    width.div_ceil(16),
                    count.div_ceil(16),
                    (index == 0).then_some(0),
                    (index + 1 == bands.len()).then_some(1),
                );
            }
        })
    }

    /// Record a Lab conversion into an existing graph encoder. The reference
    /// pipeline must already be built; history USM uses this around the twin.
    pub(super) fn record_lab_convert(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::Buffer,
        to: &wgpu::Buffer,
        direction: u32,
        begin: Option<u32>,
        end: Option<u32>,
    ) {
        let stage = self
            .native_lab
            .reference
            .as_ref()
            .expect("native Lab reference pipeline");
        let matrix = if direction != 0 {
            LIN_REC2020.matrix_out
        } else {
            LIN_REC2020.matrix_in
        };
        let mut params = LabParams {
            image: [self.width, self.height, self.stride, direction],
            band: [0; 4],
            rows: [matrix[0], matrix[1], matrix[2]],
        };
        let rows = (4_000_000 / self.width / 16).max(1) * 16;
        let bands = self.height.div_ceil(rows);
        for (index, start) in (0..self.height).step_by(rows as usize).enumerate() {
            let count = rows.min(self.height - start);
            let params_buf = param_buffer(&self.core.device, "native Lab matrix", 80);
            params.band = [start, count, 0, 0];
            self.core
                .queue
                .write_buffer(&params_buf, 0, bytemuck::bytes_of(&params));
            let group = bind_n(&self.core.device, &stage.layout, &[from, to, &params_buf]);
            let first = index == 0;
            let last = index + 1 == bands as usize;
            self.record(
                encoder,
                &stage.pipeline,
                &group,
                self.width.div_ceil(16),
                count.div_ceil(16),
                first.then_some(begin).flatten(),
                last.then_some(end).flatten(),
            );
        }
    }
}
