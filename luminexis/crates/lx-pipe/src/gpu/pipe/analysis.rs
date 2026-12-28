//! GPU-resident box-filtered checkpoints and batched colour measurements.
//! The readback contains histograms and fit scores.

use crate::gpu::allocation::CheckedBuffer as _;
use super::{
    Core, EncodeLut, GpuError, GpuPipe, ImageF32, SigmoidData, StagePipe, bind_n,
    build_stage_cached, grade_params, luma_cut, pack_display, pack_sigmoid, readback_buffer,
    rgba_bytes,
};
use lx_chroma::analysis::CHROMATIC_C;
use lx_chroma::colour::{D65, rgb_to_xyz_matrix, srgb_decode};
use lx_chroma::harmony::{COVERAGE_FLOOR, DEV_SCALE, ORDER, sector_distance};
use lx_grade::GradeV1;
pub use lx_op_colorequal::Params as AnalysisMixerParams;
use lx_op_colorequal::WORK_REC2020;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{sync::mpsc, time::Duration};
use wgpu::{Buffer, BufferUsages as Usage, CommandEncoder};

const MAX_LONG_EDGE: u32 = 512;
const MAX_BATCH: usize = 12;
const BINS: usize = 360;
const HISTOGRAM_BYTES: u64 = (BINS * 2 * size_of::<u32>()) as u64;
const SCORE_BYTES: u64 = (ORDER.len() * size_of::<f32>()) as u64;

pub struct AnalysisImage {
    buffer: Buffer,
    width: u32,
    height: u32,
    stride: u32,
}

impl AnalysisImage {
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

pub struct AnalysisMeasurement {
    pub weights: [f64; BINS],
    pub counts: [u32; BINS],
    /// Indexed by `lx_chroma::harmony::ORDER`.
    pub fits: [f32; ORDER.len()],
}

/// Only the node values changed by colour advice. The source profile,
/// brightness controls and spatial filter settings are shared by the batch.
#[derive(Clone, Copy)]
pub struct AnalysisMixerEdit {
    pub saturation: [f32; 8],
    pub hue: [f32; 8],
}

pub struct AnalysisGpu {
    core: Core,
    area: StagePipe,
    grade: StagePipe,
    sigmoid: StagePipe,
    display: StagePipe,
    histogram: StagePipe,
    fit: StagePipe,
    fit_selected: StagePipe,
    lut: Buffer,
    measure_params: Buffer,
    knots: [f32; 1440],
    mixer: Option<GpuPipe>,
    mixer_curve: Option<Buffer>,
    mixer_settings: Option<[u32; 9]>,
    faulted: AtomicBool,
}

impl AnalysisGpu {
    /// Pack the exact ChromaScope sample positions from the mapped Fit image.
    /// Grade and display are point operators, so unsampled pixels need no
    /// dispatch. Colours are never resampled or averaged.
    pub fn fit_samples(&self, samples: &[[f32; 4]]) -> Result<AnalysisImage, GpuError> {
        self.check_device()?;
        if samples.is_empty() || samples.len() >= 16384 {
            return Err(GpuError::Message("invalid Fit analysis sample count".into()));
        }
        Ok(AnalysisImage {
            buffer: data_buffer(&self.core, "exact Fit samples", samples),
            width: samples.len() as u32,
            height: 1,
            stride: samples.len() as u32,
        })
    }

    /// Upload an unchanged mapped Fit for batch preview rendering.
    pub fn fit_image(&self, source: &ImageF32) -> Result<AnalysisImage, GpuError> {
        self.check_device()?;
        let bytes = rgba_bytes(&source.data, source.w, source.h)?;
        if source.channels != 4 || bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message("Fit preview exceeds the analysis binding limit".into()));
        }
        Ok(AnalysisImage {
            buffer: data_buffer(&self.core, "mapped Fit preview input", &source.data),
            width: source.w,
            height: source.h,
            stride: source.w,
        })
    }

    /// Upload an exact Fit working image for spatial colorequal replay.
    pub fn fit_mixer_checkpoint(&self, source: &ImageF32) -> Result<AnalysisImage, GpuError> {
        self.check_device()?;
        let (w, h) = (source.w, source.h);
        let stride = crate::gpu::layout::row_stride(w);
        let padded_bytes = u64::from(stride) * u64::from(h) * 16;
        rgba_bytes(&source.data, w, h)?;
        if source.channels != 4 || padded_bytes > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message("Fit mixer checkpoint exceeds the analysis binding limit".into()));
        }
        let padded = crate::gpu::layout::pad_rows(&source.data, w, h, stride);
        let buffer = self.core.device.checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mixer Fit checkpoint"),
            contents: bytemuck::cast_slice(&padded),
            usage: Usage::STORAGE | Usage::COPY_SRC,
        });
        Ok(AnalysisImage { buffer, width: w, height: h, stride })
    }

    pub fn new(core: Core) -> Result<Self, GpuError> {
        let stage = |label, source, entry, bindings: &[(u32, bool)], precise| {
            build_stage_cached(
                &core.device,
                label,
                source,
                entry,
                bindings,
                precise,
                core.pipeline_cache.clone(),
            )
        };
        let measurement_shader = include_str!("../analysis_fit.wgsl");
        let scope = core.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let area = stage(
            "analysis area average",
            include_str!("../area_downsample.wgsl"),
            "cs",
            &[(0, true), (1, false), (2, true)],
            false,
        );
        let grade = stage(
            "analysis native grade",
            include_str!("../grade.wgsl"),
            "live_grade",
            &[(0, true), (1, false), (2, true)],
            true,
        );
        let display = stage(
            "analysis display",
            super::DISPLAY_WGSL,
            "cs",
            &[(0, true), (1, false), (2, true), (3, true)],
            false,
        );
        let sigmoid = stage(
            "analysis sigmoid",
            super::SIGMOID_WGSL,
            "cs",
            &[(0, true), (1, false), (2, true)],
            false,
        );
        let histogram = stage(
            "analysis histogram",
            measurement_shader,
            "histogram",
            &[(0, true), (1, true), (2, false)],
            false,
        );
        let fit = stage(
            "analysis fit",
            measurement_shader,
            "fit",
            &[(1, true), (2, false), (3, false)],
            false,
        );
        let fit_selected = stage(
            "analysis selected fit",
            measurement_shader,
            "fit_selected",
            &[(1, true), (2, false), (3, false), (4, true)],
            false,
        );
        for stage in [&area, &grade, &display, &histogram, &fit, &fit_selected, &sigmoid] {
            let _ = &*stage.pipeline;
        }
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(GpuError::Message(error.to_string()));
        }
        let knots = lx_chroma::wheel::wheel_knot_bases();
        let matrix = rgb_to_xyz_matrix([[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]], D65);
        let mut params = Vec::new();
        params.extend(
            matrix
                .iter()
                .flatten()
                .map(|&value| (value as f32).to_bits()),
        );
        params.extend([CHROMATIC_C, COVERAGE_FLOOR as f32, DEV_SCALE as f32].map(f32::to_bits));
        params.extend((0..256).map(|code| srgb_decode(code as f32 / 255.0).to_bits()));
        params.extend(knots.map(f32::to_bits));
        for relationship in ORDER {
            let (distances, nodes, _) = sector_distance(relationship, 0.0);
            params.extend(
                distances
                    .into_iter()
                    .zip(nodes)
                    .map(|(d, node)| ((d as u32) << 2) | node as u32),
            );
        }
        let lut = data_buffer(&core, "analysis sRGB LUT", &EncodeLut::new().gpu_table());
        let measure_params = data_buffer(&core, "analysis wheel geometry", &params);
        Ok(Self {
            core,
            area,
            grade,
            sigmoid,
            display,
            histogram,
            fit,
            fit_selected,
            lut,
            measure_params,
            knots,
            mixer: None,
            mixer_curve: None,
            mixer_settings: None,
            faulted: AtomicBool::new(false),
        })
    }

    pub fn default_mixer_params() -> AnalysisMixerParams {
        super::stages::default_ce()
    }

    /// Upload a bridge checkpoint once. GPU checkpoints can go straight to
    /// `downsample_buffer` with their existing row stride.
    pub fn downsample(&self, source: &ImageF32, long_edge: u32) -> Result<AnalysisImage, GpuError> {
        self.check_device()?;
        let size = rgba_bytes(&source.data, source.w, source.h)?;
        if source.channels != 4 {
            return Err(GpuError::Message(
                "analysis needs a four-channel checkpoint".into(),
            ));
        }
        if size > u64::from(self.core.device.limits().max_storage_buffer_binding_size) {
            return Err(GpuError::Message(
                "analysis checkpoint exceeds the storage binding limit".into(),
            ));
        }
        let buffer = data_buffer(&self.core, "analysis Fit checkpoint", &source.data);
        self.downsample_buffer(&buffer, source.w, source.h, source.w, long_edge)
    }

    /// Read the same spatially registered working samples used by mixer replay.
    pub fn read_checkpoint(&self, source: &AnalysisImage) -> Result<ImageF32, GpuError> {
        self.check_device()?;
        if !source.buffer.usage().contains(Usage::COPY_SRC) {
            return Err(GpuError::Message("analysis checkpoint cannot be read back".into()));
        }
        let (w, h) = source.dimensions();
        let bytes = super::read_bytes(&self.core, &source.buffer, u64::from(source.stride) * u64::from(h) * 16)?;
        Ok(ImageF32 {
            w, h, channels: 4,
            data: bytes.chunks_exact(source.stride as usize * 16)
                .flat_map(|row| row[..w as usize * 16].chunks_exact(4))
                .map(|channel| f32::from_ne_bytes(channel.try_into().unwrap()))
                .collect(),
        })
    }

    pub(super) fn downsample_buffer(
        &self,
        source: &Buffer,
        width: u32,
        height: u32,
        stride: u32,
        long_edge: u32,
    ) -> Result<AnalysisImage, GpuError> {
        self.check_device()?;
        let source_edge = width.max(height);
        let edge = long_edge.min(source_edge);
        if width == 0
            || height == 0
            || edge == 0
            || long_edge > MAX_LONG_EDGE
            || edge * 64 < source_edge
            || width > stride
            || u64::from(stride) * u64::from(height) * 16 > source.size()
        {
            return Err(GpuError::Message(
                "unsupported analysis checkpoint dimensions".into(),
            ));
        }
        let scaled = |size: u32| ((size * edge + source_edge / 2) / source_edge).max(1);
        let (w, h) = (scaled(width), scaled(height));
        if width > w * 64 || height > h * 64 {
            return Err(GpuError::Message("analysis reduction exceeds 64:1".into()));
        }
        let dst_stride = crate::gpu::layout::row_stride(w);
        let buffer = empty_buffer(
            &self.core,
            "analysis checkpoint",
            u64::from(dst_stride * h) * 16,
            Usage::STORAGE | Usage::COPY_SRC,
        );
        let params = data_buffer(
            &self.core,
            "analysis box dimensions",
            &[width, height, stride, w, h, dst_stride],
        );
        let mut encoder = self.encoder();
        let group = bind_n(
            &self.core.device,
            &self.area.layout,
            &[source, &buffer, &params],
        );
        dispatch(
            &mut encoder,
            &self.area,
            &group,
            w.div_ceil(8),
            h.div_ceil(8),
        );
        let submission = self.core.queue.submit([encoder.finish()]);
        self.wait(submission)?;
        Ok(AnalysisImage {
            buffer,
            width: w,
            height: h,
            stride: dst_stride,
        })
    }

    pub fn measure_grades(
        &self,
        source: &AnalysisImage,
        grades: &[GradeV1],
    ) -> Result<Vec<AnalysisMeasurement>, GpuError> {
        self.check_device()?;
        let mut result = Vec::with_capacity(grades.len());
        for batch in grades.chunks(MAX_BATCH) {
            result.extend(self.measure_batch(source, batch, None)?);
        }
        Ok(result)
    }

    pub fn measure_grade_fits(
        &self,
        source: &AnalysisImage,
        grades: &[GradeV1],
        relationship: lx_chroma::harmony::Harmony,
    ) -> Result<Vec<f64>, GpuError> {
        self.check_device()?;
        let index = ORDER.iter().position(|&item| item == relationship).unwrap();
        let mut fits = Vec::with_capacity(grades.len());
        for batch in grades.chunks(MAX_BATCH) {
            fits.extend(self.measure_batch(source, batch, Some(index))?.into_iter()
                .map(|item| f64::from(item.fits[index])));
        }
        Ok(fits)
    }

    /// Verify a shortlisted grade on the same encoded pixels as the display.
    /// The caller can use the CPU ChromaScope oracle to break close GPU scores.
    pub fn encoded_grades(
        &self,
        source: &AnalysisImage,
        grades: &[GradeV1],
    ) -> Result<Vec<Vec<[u8; 4]>>, GpuError> {
        self.check_device()?;
        self.encoded_outputs(source, grades, |encoder, grade| {
            self.encode_grade(encoder, source, &source.buffer, grade)
        })
    }

    fn encoded_outputs<T>(
        &self,
        source: &AnalysisImage,
        candidates: &[T],
        mut render: impl FnMut(&mut CommandEncoder, &T) -> Buffer,
    ) -> Result<Vec<Vec<[u8; 4]>>, GpuError> {
        let (w, h) = source.dimensions();
        let bytes = u64::from(w) * u64::from(h) * 4;
        // Bound staging and temporary grade buffers for large viewports.
        let batch_len = ((32 * 1024 * 1024 / bytes) as usize).clamp(1, MAX_BATCH);
        let params = data_buffer(
            &self.core, "analysis display dimensions", &[pack_display(w, h, source.stride)],
        );
        let mut result = Vec::with_capacity(candidates.len());
        for batch in candidates.chunks(batch_len) {
            let staging = readback_buffer(&self.core, bytes * batch.len() as u64);
            let encoded = empty_buffer(&self.core, "verified analysis display", bytes, Usage::STORAGE | Usage::COPY_SRC);
            let mut encoder = self.encoder();
            for (index, candidate) in batch.iter().enumerate() {
                let graded = render(&mut encoder, candidate);
                let group = bind_n(&self.core.device, &self.display.layout, &[&graded, &encoded, &self.lut, &params]);
                dispatch(&mut encoder, &self.display, &group, w.div_ceil(16), h.div_ceil(16));
                encoder.copy_buffer_to_buffer(&encoded, 0, &staging, index as u64 * bytes, bytes);
            }
            let slice = staging.slice(..);
            let (tx, rx) = mpsc::channel();
            let submission = self.core.queue.submit([encoder.finish()]);
            slice.map_async(wgpu::MapMode::Read, move |mapped| { let _ = tx.send(mapped); });
            self.wait(submission)?;
            rx.recv_timeout(Duration::from_secs(1))
                .map_err(|e| GpuError::Message(e.to_string()))?
                .map_err(|e| GpuError::Message(e.to_string()))?;
            let view = slice.get_mapped_range().map_err(|e| GpuError::Message(e.to_string()))?;
            result.extend(view.chunks_exact(bytes as usize).map(|slice| slice.as_chunks::<4>().0.to_vec()));
        }
        Ok(result)
    }

    /// Reuse the resident profile table for native Mixer Auto candidates.
    pub fn set_mixer_profile(&mut self, pipe: Option<&GpuPipe>) {
        self.mixer_curve = pipe.and_then(|p| p.curve.as_ref().map(|c| c.1.clone()));
    }

    pub fn has_mixer_curve(&self) -> bool {
        self.mixer_curve.is_some()
    }

    /// Encode registered candidate renders through colorequal, tone mapping, the
    /// native live grade and display. Use a padded checkpoint from
    /// `fit_mixer_checkpoint` or `downsample`.
    /// Each edit sets all three node curves. Spatial settings come from params.
    pub fn encoded_mixer(
        &mut self,
        source: &AnalysisImage,
        params: AnalysisMixerParams,
        roi: f32,
        sigmoid: &SigmoidData,
        edits: &[(Option<[[f32; 8]; 3]>, GradeV1)],
    ) -> Result<Vec<Vec<[u8; 4]>>, GpuError> {
        self.check_device()?;
        if edits.is_empty() {
            return Ok(Vec::new());
        }
        let (w, h) = source.dimensions();
        if w < 3 || h < 3 || !roi.is_finite() || !(0.0..=1.0).contains(&roi)
            || source.stride != crate::gpu::layout::row_stride(w)
            || !source.buffer.usage().contains(Usage::COPY_SRC)
        {
            return Err(GpuError::Message("unsupported mixer analysis checkpoint".into()));
        }
        let mut pipe = match self.mixer.take() {
            Some(pipe) => pipe,
            None => GpuPipe::with_core(self.core.clone())?,
        };
        let cached_settings = self.mixer_settings.take();
        pipe.ensure_images(w, h)?;
        // Candidate uploads replace the node LUTs, so only shared settings
        // and ROI need to participate in this commit cache.
        let settings = [
            params.threshold.to_bits(), params.smoothing_hue.to_bits(), params.contrast.to_bits(),
            params.white_level.to_bits(), params.chroma_size.to_bits(), params.param_size.to_bits(),
            params.use_filter as u32, params.hue_shift.to_bits(), roi.to_bits(),
        ];
        if cached_settings != Some(settings) {
            pipe.set_colorequal(&params, &WORK_REC2020, roi);
        }
        if cached_settings != Some(settings) || pipe.images.as_ref().is_some_and(|images| images.ce.is_none()) {
            pipe.alloc_ce()?;
        }
        pipe.twins.upload_ce(&self.core.queue, w, h, source.stride);
        let images = pipe.images.as_ref().expect("colorequal plane");
        let mixer_plane = &images.exposure;
        let size = mixer_plane.size();
        let sig_params = if self.mixer_curve.is_some() {
            data_buffer(&self.core, "analysis curve dimensions", &[w, h, source.stride, 0])
        } else {
            data_buffer(&self.core, "analysis sigmoid parameters",
                &[pack_sigmoid(sigmoid, w, h, source.stride, luma_cut())])
        };
        let batch = edits.iter().any(|(edit, _)| edit.is_some()).then(|| {
            let ce = images.ce.as_ref().expect("colorequal scratch");
            let prefix = [&ce.uv, &ce.pack].map(|plane| {
                (plane, empty_buffer(&self.core, "mixer analysis prefilter", size, Usage::COPY_SRC | Usage::COPY_DST))
            });
            (pipe.plan_colorequal_batch(), prefix)
        });
        let mut prefilt = false;
        let result = self.encoded_outputs(source, edits, |encoder, (edit, grade)| {
            let working = if let Some([hue, saturation, brightness]) = edit {
                let adjusted = AnalysisMixerParams {
                    hue: *hue, saturation: *saturation, brightness: *brightness, ..params
                };
                let (apply, prefix) = batch.as_ref().expect("planned mixer batch");
                if prefilt {
                    for (dst, cached) in prefix {
                        encoder.copy_buffer_to_buffer(cached, 0, *dst, 0, size);
                    }
                } else {
                    // The front, saturation blur and UV prefilter share all
                    // inputs across candidates. HSB and its guide mutate both
                    // working planes, so restore them before each replay.
                    encoder.copy_buffer_to_buffer(&source.buffer, 0, mixer_plane, 0, size);
                    apply(encoder, true);
                    for (src, cached) in prefix {
                        encoder.copy_buffer_to_buffer(*src, 0, cached, 0, size);
                    }
                    prefilt = true;
                }
                pipe.upload_colorequal_candidate(encoder, &adjusted, &WORK_REC2020, roi);
                apply(encoder, false);
                mixer_plane
            } else {
                &source.buffer
            };
            let mapped = empty_buffer(&self.core, "analysis sigmoid output", size, Usage::STORAGE);
            let (stage, group) = if let Some(lut) = &self.mixer_curve {
                (&pipe.curve_pipe, bind_n(&self.core.device, &pipe.curve_pipe.layout,
                    &[working, &mapped, &sig_params, lut]))
            } else {
                (&self.sigmoid, bind_n(&self.core.device, &self.sigmoid.layout, &[working, &mapped, &sig_params]))
            };
            dispatch(encoder, stage, &group, w.div_ceil(16), h.div_ceil(16));
            self.encode_grade(encoder, source, &mapped, grade)
        });
        drop(batch);
        self.mixer = Some(pipe);
        self.mixer_settings = Some(settings);
        result
    }

    /// Replay the existing colorequal and sigmoid twins from a checkpoint in
    /// the Rec.2020 working space before colorequal. `None` bypasses the Mixer
    /// for a state in which the module is disabled.
    pub fn measure_mixer(
        &mut self,
        source: &AnalysisImage,
        params: AnalysisMixerParams,
        roi: f32,
        sigmoid: &SigmoidData,
        edits: &[(Option<AnalysisMixerEdit>, GradeV1)],
    ) -> Result<Vec<AnalysisMeasurement>, GpuError> {
        self.check_device()?;
        if edits.is_empty() {
            return Ok(Vec::new());
        }
        let (w, h) = source.dimensions();
        if w < 3 || h < 3 || !roi.is_finite() || !(0.0..=1.0).contains(&roi) {
            return Err(GpuError::Message(
                "unsupported colorequal analysis ROI".into(),
            ));
        }
        self.mixer_settings = None;
        let mut pipe = match self.mixer.take() {
            Some(pipe) => pipe,
            None => GpuPipe::with_core(self.core.clone())?,
        };
        pipe.ensure_images(w, h)?;
        pipe.set_colorequal(&params, &WORK_REC2020, roi);
        pipe.alloc_ce()?;
        pipe.twins.upload_ce(&self.core.queue, w, h, source.stride);
        let mixer_plane = &pipe.images.as_ref().expect("colorequal plane").exposure;
        let size = mixer_plane.size();
        let sig_params = data_buffer(
            &self.core,
            "analysis sigmoid parameters",
            &[pack_sigmoid(sigmoid, w, h, source.stride, luma_cut())],
        );
        let mut results = Vec::with_capacity(edits.len());
        for batch in edits.chunks(MAX_BATCH) {
            results.extend(self.measure_outputs(source, batch.len(), None, |encoder, index| {
                let (edit, grade) = &batch[index];
                let working = if let Some(edit) = edit {
                    let adjusted = AnalysisMixerParams {
                        hue: edit.hue,
                        saturation: edit.saturation,
                        ..params
                    };
                    let data = lx_op_colorequal::commit_params(&adjusted, None);
                    let tables = [data.lut_saturation, data.lut_hue];
                    let upload =
                        self.core
                            .device
                            .checked_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("analysis Mixer node LUT"),
                                contents: bytemuck::cast_slice(tables.as_flattened()),
                                usage: Usage::COPY_SRC,
                            });
                    encoder.copy_buffer_to_buffer(
                        &upload,
                        0,
                        &pipe.twins.ce_luts,
                        0,
                        upload.size(),
                    );
                    encoder.copy_buffer_to_buffer(&source.buffer, 0, mixer_plane, 0, size);
                    pipe.encode_colorequal(encoder, None, None);
                    mixer_plane
                } else {
                    &source.buffer
                };
                let mapped =
                    empty_buffer(&self.core, "analysis sigmoid output", size, Usage::STORAGE);
                let group = bind_n(
                    &self.core.device,
                    &self.sigmoid.layout,
                    &[working, &mapped, &sig_params],
                );
                dispatch(
                    encoder,
                    &self.sigmoid,
                    &group,
                    w.div_ceil(16),
                    h.div_ceil(16),
                );
                self.encode_grade(encoder, source, &mapped, grade)
            })?);
        }
        self.mixer = Some(pipe);
        Ok(results)
    }

    fn measure_batch(
        &self,
        source: &AnalysisImage,
        grades: &[GradeV1],
        relationship: Option<usize>,
    ) -> Result<Vec<AnalysisMeasurement>, GpuError> {
        self.measure_outputs(source, grades.len(), relationship, |encoder, index| {
            self.encode_grade(encoder, source, &source.buffer, &grades[index])
        })
    }

    fn encode_grade(
        &self,
        encoder: &mut CommandEncoder,
        source: &AnalysisImage,
        input: &Buffer,
        grade: &GradeV1,
    ) -> Buffer {
        let (w, h) = source.dimensions();
        if grade.is_identity() {
            return input.clone();
        }
        let buffer = empty_buffer(
            &self.core,
            "analysis grade output",
            u64::from(source.stride * h) * 16,
            Usage::STORAGE,
        );
        let mut params = Vec::from(grade_params(grade, w, h, source.stride));
        params.extend(self.knots.map(f32::to_bits));
        if grade.curve.is_identity() {
            params.push(0);
        } else {
            params.extend(grade.curve.bake().data.into_iter().map(f32::to_bits));
        }
        let params = data_buffer(&self.core, "analysis grade parameters", &params);
        let group = bind_n(
            &self.core.device,
            &self.grade.layout,
            &[input, &buffer, &params],
        );
        dispatch(encoder, &self.grade, &group, w.div_ceil(16), h.div_ceil(16));
        buffer
    }

    fn measure_outputs(
        &self,
        source: &AnalysisImage,
        count: usize,
        relationship: Option<usize>,
        mut render: impl FnMut(&mut CommandEncoder, usize) -> Buffer,
    ) -> Result<Vec<AnalysisMeasurement>, GpuError> {
        let (w, h) = source.dimensions();
        let len = w * h;
        let groups = (w.div_ceil(16), h.div_ceil(16));
        let display_params = data_buffer(
            &self.core,
            "analysis display dimensions",
            &[pack_display(w, h, source.stride)],
        );
        let output_bytes = HISTOGRAM_BYTES + SCORE_BYTES;
        let selected = relationship.map(|index| data_buffer(&self.core, "analysis selected relationship", &[index as u32]));
        let staging = readback_buffer(&self.core, output_bytes * count as u64);
        let mut encoder = self.encoder();
        for index in 0..count {
            let graded = render(&mut encoder, index);
            let pixels = empty_buffer(
                &self.core,
                "analysis encoded pixels",
                u64::from(len) * 4,
                Usage::STORAGE,
            );
            let group = bind_n(
                &self.core.device,
                &self.display.layout,
                &[&graded, &pixels, &self.lut, &display_params],
            );
            dispatch(&mut encoder, &self.display, &group, groups.0, groups.1);

            let bins = empty_buffer(
                &self.core,
                "analysis wheel bins",
                HISTOGRAM_BYTES,
                Usage::STORAGE | Usage::COPY_SRC | Usage::COPY_DST,
            );
            encoder.clear_buffer(&bins, 0, None);
            let group = bind_n(
                &self.core.device,
                &self.histogram.layout,
                &[&pixels, &self.measure_params, &bins],
            );
            dispatch(
                &mut encoder,
                &self.histogram,
                &group,
                len.div_ceil((len / 8192).max(1)).div_ceil(128),
                1,
            );
            let scores = empty_buffer(
                &self.core,
                "analysis fit scores",
                SCORE_BYTES,
                Usage::STORAGE | Usage::COPY_SRC,
            );
            let mut bindings = vec![(1, &self.measure_params), (2, &bins), (3, &scores)];
            let (fit, count) = if let Some(selected) = &selected {
                bindings.push((4, selected));
                (&self.fit_selected, 1)
            } else {
                (&self.fit, ORDER.len() as u32)
            };
            let group = super::stages::run::bind_at(&self.core.device, &fit.layout, &bindings);
            dispatch(&mut encoder, fit, &group, count, 1);
            let offset = output_bytes * index as u64;
            encoder.copy_buffer_to_buffer(&bins, 0, &staging, offset, HISTOGRAM_BYTES);
            encoder.copy_buffer_to_buffer(
                &scores,
                0,
                &staging,
                offset + HISTOGRAM_BYTES,
                SCORE_BYTES,
            );
        }
        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        let submission = self.core.queue.submit([encoder.finish()]);
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.wait(submission)?;
        rx.recv_timeout(Duration::from_secs(1))
            .map_err(|error| GpuError::Message(error.to_string()))?
            .map_err(|error| GpuError::Message(error.to_string()))?;
        let view = slice
            .get_mapped_range()
            .map_err(|error| GpuError::Message(error.to_string()))?;
        let values: &[u32] = bytemuck::cast_slice(&view);
        Ok(values
            .chunks_exact(BINS * 2 + ORDER.len())
            .map(|item| AnalysisMeasurement {
                weights: std::array::from_fn(|i| f64::from(item[i]) / 131072.0),
                counts: std::array::from_fn(|i| item[BINS + i]),
                fits: std::array::from_fn(|i| f32::from_bits(item[BINS * 2 + i])),
            })
            .collect())
    }

    fn encoder(&self) -> CommandEncoder {
        self.core
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("colour analysis"),
            })
    }

    fn wait(&self, submission: wgpu::SubmissionIndex) -> Result<(), GpuError> {
        self.core
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(3)),
            })
            .map_err(|error| {
                self.faulted.store(true, Ordering::Relaxed);
                GpuError::Message(format!("analysis GPU submission failed: {error}"))
            })?;
        Ok(())
    }

    fn check_device(&self) -> Result<(), GpuError> {
        if self.faulted.load(Ordering::Relaxed) {
            return Err(GpuError::Message(
                "analysis GPU stopped after a submission failure".into(),
            ));
        }
        Ok(())
    }
}

fn data_buffer<T: bytemuck::Pod>(core: &Core, label: &str, content: &[T]) -> Buffer {
    core.device
        .checked_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(content),
            usage: Usage::STORAGE,
        })
}

fn empty_buffer(core: &Core, label: &str, size: u64, usage: Usage) -> Buffer {
    core.device.checked_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn dispatch(
    encoder: &mut CommandEncoder,
    stage: &StagePipe,
    group: &wgpu::BindGroup,
    x: u32,
    y: u32,
) {
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
    pass.set_pipeline(&stage.pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.dispatch_workgroups(x, y, 1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_chroma::colour::linear_srgb_to_xyz;
    use lx_chroma::harmony::{fit_relationship, normalized_wheel};

    #[test]
    fn analysis_shaders_validate_without_device() {
        for source in [
            include_str!("../area_downsample.wgsl"),
            include_str!("../analysis_fit.wgsl"),
        ] {
            let module = naga::front::wgsl::parse_str(source).unwrap();
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap();
        }
    }

    #[test]
    #[ignore = "explicit offscreen GPU replay gate"]
    fn mixer_brightness_batch_matches_individual_replays() {
        let mut gpu = AnalysisGpu::new(Core::headless().unwrap()).unwrap();
        let source = ImageF32::new(19, 12, 4, (0..19 * 12).flat_map(|i| [
            0.04 + (i % 23) as f32 / 192.,
            0.13 + (i % 13) as f32 / 96.,
            0.33 + (i % 18) as f32 / 64.,
            1.,
        ]).collect()).unwrap();
        let checkpoint = gpu.fit_mixer_checkpoint(&source).unwrap();
        assert_eq!(gpu.read_checkpoint(&checkpoint).unwrap().data, source.data);
        let params = AnalysisGpu::default_mixer_params();
        let sigmoid = lx_op_sigmoid::commit_params(&lx_op_sigmoid::Params::default());
        let trials = [0.5, 1., 1.8, 0.5].map(|value| {
            (Some([[0.; 8], [1.; 8], [value; 8]]), GradeV1::default())
        });
        let batch = gpu.encoded_mixer(&checkpoint, params, 1., &sigmoid, &trials).unwrap();
        assert_eq!(batch[0], batch[3]);
        let sum = |frame: &[[u8; 4]]| frame.iter().flat_map(|p| &p[..3]).map(|&code| u64::from(code)).sum::<u64>();
        assert!(sum(&batch[0]) < sum(&batch[1]) && sum(&batch[1]) < sum(&batch[2]));
        for (trial, expected) in trials.iter().zip(batch) {
            let individual = gpu.encoded_mixer(&checkpoint, params, 1., &sigmoid, std::slice::from_ref(trial)).unwrap();
            assert_eq!(individual[0], expected);
        }
    }

    #[test]
    #[ignore = "explicit GPU safety probe on two tiny analysis images"]
    fn analysis_tiny_gpu_gate() {
        let gpu = AnalysisGpu::new(Core::headless().unwrap()).unwrap();
        let image = ImageF32 {
            w: 3,
            h: 2,
            channels: 4,
            data: vec![
                0.10, 0.20, 0.55, 1.0, 0.85, 0.50, 0.10, 1.0, 0.45, 0.04, 0.20, 1.0, 0.04, 0.20,
                0.65, 1.0, 0.20, 0.54, 0.16, 1.0, 0.30, 0.02, 0.10, 1.0,
            ],
        };
        let checkpoint = gpu.downsample(&image, 2).unwrap();
        assert_eq!(checkpoint.dimensions(), (2, 1));
        let expected: Vec<f32> = [[2.0, 1.0, 0.0], [0.0, 1.0, 2.0]]
            .into_iter()
            .flat_map(|weights| {
                let data = &image.data;
                (0..4).map(move |channel| {
                    (0..6)
                        .map(|i| data[i * 4 + channel] * weights[i % 3])
                        .sum::<f32>()
                        / 6.0
                })
            })
            .collect();
        let raw = super::super::read_bytes(&gpu.core, &checkpoint.buffer, 32).unwrap();
        for (actual, expected) in bytemuck::cast_slice::<u8, f32>(&raw).iter().zip(&expected) {
            assert!((actual - expected).abs() <= 1e-7);
        }
        let mut grade = GradeV1::default();
        grade.handles[1] = lx_grade::Handle {
            hue: 40.0,
            radius: 0.4,
            luminance: 0.0,
        };
        let grades = [GradeV1::default(), grade];
        let results = gpu.measure_grades(&checkpoint, &grades).unwrap();
        for (grade, result) in grades.iter().zip(results) {
            let mut graded = vec![0.0; expected.len()];
            lx_grade::process(&expected, &mut graded, grade);
            let mut bytes = vec![0; graded.len()];
            crate::gpu::encode_rgba8(&graded, &EncodeLut::new(), &mut bytes);
            let analysis = lx_chroma::analysis::analyse_xyz(bytes.chunks_exact(4).map(|p| {
                linear_srgb_to_xyz(std::array::from_fn(|i| {
                    srgb_decode(f32::from(p[i]) / 255.0)
                }))
            }))
            .unwrap();
            assert!(
                result
                    .counts
                    .into_iter()
                    .map(u64::from)
                    .eq(analysis.wheel_hist_count)
            );
            let wheel =
                normalized_wheel(&std::array::from_fn(|i| f64::from(analysis.wheel_hist[i])));
            for (relationship, score) in ORDER.into_iter().zip(result.fits) {
                let expected = fit_relationship(&wheel, relationship).score;
                assert!(
                    (f64::from(score) - expected).abs() <= 0.01,
                    "{relationship:?}: {score} vs {expected}"
                );
            }
        }
    }
}
