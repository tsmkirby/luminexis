//! Native RAW graph. Keep the source mosaic and graph intermediates on the
//! shared device; the existing RGBA graph supplies the colour operations.
use crate::gpu::allocation::CheckedBuffer as _;
use super::{
    GpuError, GpuPipe, IMAGE, RunReport, Stage, bind_n, build_stage, pack_display, param_buffer,
    BayerDualOptions, BayerMode, XTrans, XTransMode,
};
use lx_op_finalscale::{Interpolator, Roi};
use lx_core::ImageF32;
use std::time::{Duration, Instant};

/// Guide-independent coverage in publication coordinates.
pub struct OverlayPlane {
    weights: crate::gpu::pool::Snapshot,
    size: [u32; 2],
    device: std::sync::Arc<wgpu::Device>,
}

impl OverlayPlane {
    pub fn matches(&self, pipe: &GpuPipe, size: [u32; 2]) -> bool {
        self.size == size && std::sync::Arc::ptr_eq(&self.device, &pipe.core.device)
    }
}

impl GpuPipe {
    pub fn upload_overlay(&mut self, size: [u32; 2], weights: &[f32]) -> Result<OverlayPlane, GpuError> {
        let bytes = std::mem::size_of_val(weights) as u64;
        if bytes == 0 || bytes > self.core.device.limits().max_storage_buffer_binding_size as u64
            || weights.len() as u64 != u64::from(size[0]) * u64::from(size[1])
        {
            return Err(GpuError::Message("invalid overlay size".into()));
        }
        let buffer = self.pooled("overlay coverage", bytes);
        let weights_gpu = self.pool.snapshot(buffer);
        self.core.queue.write_buffer(&weights_gpu.buffer, 0, bytemuck::cast_slice(weights));
        Ok(OverlayPlane { weights: weights_gpu, size, device: self.core.device.clone() })
    }

    fn expose_overlay(&self, rgb: &wgpu::Buffer, [w,h]: [u32;2], layers: &[(&OverlayPlane, f32)]) -> Result<(), GpuError> {
        for &(plane, scale) in layers {
            if !plane.matches(self, [w,h]) {
                return Err(GpuError::Message("overlay belongs to a different view".into()));
            }
            let device = &self.core.device;
            let params = param_buffer(device, "overlay parameters", 12);
            self.core.queue.write_buffer(&params, 0, bytemuck::cast_slice(&[w,h,scale.to_bits()]));
            let group = bind_n(device, &self.overlay_pipe.layout, &[rgb, &plane.weights.buffer, &params]);
            let mut encoder = device.create_command_encoder(&Default::default());
            self.record(&mut encoder, &self.overlay_pipe.pipeline, &group, w.div_ceil(16), h.div_ceil(16), None, None);
            self.core.queue.submit([encoder.finish()]);
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct NativeOptions {
    pub orientation: i32,
    /// Crop coordinates in the oriented, full-resolution image.
    pub crop: Option<lx_op_crop::Roi>,
    /// Optional late scale (output ROI and interpolation algorithm).
    pub finalscale: Option<(Roi, Interpolator)>,
    pub gamma: lx_op_gamma::Ctx,
}
impl Default for NativeOptions {
    fn default() -> Self {
        Self {
            orientation: 0,
            crop: None,
            finalscale: None,
            gamma: Default::default(),
        }
    }
}

/// The demosaic output geometry requested by a native Bayer preview pipe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BayerPreview {
    pub scale: f32,
    /// Interpolation used after full demosaic, including above the half-size cutoff.
    pub interpolation: Interpolator,
    /// A downstream detail-mask request forces the full demosaic route.
    pub want_detail_mask: bool,
}

pub(super) struct NativeInput {
    pub(super) mosaic: wgpu::Buffer,
    pub(super) resident_mosaic: bool,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) filters: u32,
    pub(super) scaler: f32,
    pub(super) amaze_clip: f32,
    bayer_mode: BayerMode,
    bayer_dual: BayerDualOptions,
    ppg_threshold: f32,
    lmmse_refine: u32,
    bayer_preview: Option<BayerPreview>,
    bayer_export_fit: Option<Roi>,
    linear_output: bool,
    linear_fit: bool,
    pub(super) xtrans: Option<(XTrans, XTransMode)>,
    pub(super) options: NativeOptions,
    corrected_window: Option<Roi>,
    corrected: Option<(u64, [u32; 2], [u32; 2])>,
    pub(super) raw: Option<super::rawside::NativeRawState>,
    pub(super) shadhi: Option<super::native_lab::Shadhi>,
    pub(super) local_contrast: Option<super::native_lab::LocalContrast>,
    pub(super) lens: Option<super::native_lens::NativeLens>,
    haze: Option<lx_op_hazeremoval::Params>,
    fringes: Option<super::Fringes>,
    denoiseprofile: Option<NativeDenoiseProfile>,
    ai_camera: Option<lx_history::AiCamera>,
    ai_denoised: Option<wgpu::Buffer>,
    rotatepixels: Option<(lx_op_rotatepixels::Committed, Interpolator)>,
    rotate_plan: Option<(Roi, Roi)>,
    ashift: Option<(lx_op_ashift::Warp, Roi, Roi)>,
    pub(super) exposure_history: Option<super::native_masks::ExposureHistory>,
    demosaic_key: Option<u64>,
    grouped_camera_key: Option<[lx_history::ModuleDefaults; 4]>,
}

pub(super) struct AiInputs {
    key: ([u8;32], [u32;6]),
    planes: [wgpu::Buffer;2],
}

pub(super) struct GroupedCamera {
    // The slot holds either demosaiced pixels or the packed post-lens Dehaze result.
    pub(super) last_haze: Option<lx_op_hazeremoval::Params>,
    pub(super) ambient: Option<(u32, wgpu::Buffer)>,
    after_haze: bool,
    /// The correction inside `last_haze` and `ambient`.
    haze_fringes: Option<super::Fringes>,
    fringes: Option<super::fringes::Prepared>,
    demosaic_key: Option<u64>,
    denoised: Option<wgpu::Buffer>,
    noise_sums: Option<wgpu::Buffer>,
    mosaic: wgpu::Buffer,
    key: u64,
    stages: Option<[lx_history::ModuleDefaults; 4]>,
    roi: Option<Roi>,
    pixels: wgpu::Buffer,
    width: u32,
    height: u32,
    scale: f32,
}

/// Pre-colorin GPU checkpoint: exposure, tone equalizer and crop already applied.
pub(super) struct NativePrefix {
    pub key: u64,
    pub buf: wgpu::Buffer,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl NativeInput {
    fn bayer_scaler(&self, mode: BayerMode) -> f32 {
        match mode {
            BayerMode::Amaze | BayerMode::AmazeDual => self.amaze_clip,
            BayerMode::Lmmse => self.scaler.max(1.0),
            _ => self.scaler,
        }
    }
}

impl NativeInput {
    pub(super) fn pre_lens_dimensions(&self) -> [i32; 2] {
        let [w, h] = [self.width as i32, self.height as i32];
        self.rotatepixels.map_or([w, h], |(data, filter)| {
            let full = data.modify_roi_out(Roi::new(0, 0, w, h, 1.0), 1.0, filter);
            [full.width, full.height]
        })
    }
}
struct NativeDenoiseProfile {
    statistics: Option<lx_op_denoiseprofile::Statistics>,
    crop: Option<[u32;4]>,
    kernel: std::sync::Arc<super::super::DenoiseProfile>,
    settings: lx_op_denoiseprofile::Committed,
    geometry: lx_op_denoiseprofile::Geometry,
}

#[derive(Clone)]
pub(super) struct NativeDisplay {
    pub(super) buf: wgpu::Buffer,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) lab: bool,
}
impl GpuPipe {
    pub(super) fn native_colorout_pipeline(&mut self) -> &super::StagePipe {
        self
            .native_colorout
            .get_or_insert_with(|| {
                build_stage(
                    &self.core.device,
                    "native colorout",
                    include_str!("../native_colorout.wgsl"),
                    "cs",
                    &[(0, true), (1, false), (2, true), (3, true)],
                )
            })
    }

    pub(crate) fn tracing_native_stages(&self) -> bool { self.native_trace.is_some() }

    /// Save packed stage outputs from a native render for offscreen comparisons.
    pub fn set_native_stage_trace(&mut self, prefix: Option<std::path::PathBuf>) {
        self.native_trace = prefix;
    }

    pub(super) fn trace_native_stage(
        &self,
        name: &str,
        buffer: &wgpu::Buffer,
        [width, height, stride, channels]: [u32; 4],
    ) -> Result<(), GpuError> {
        let Some(prefix) = &self.native_trace else {
            return Ok(());
        };
        let filename = prefix.file_name()
            .ok_or_else(|| GpuError::Message("missing stage trace filename".into()))?
            .to_string_lossy();
        let path = prefix.with_file_name(format!("{filename}-{name}.f32"));
        let row = (width * channels * 4) as usize;
        let padded = (stride * channels * 4) as usize;
        super::with_readback(&self.core, buffer, padded as u64 * u64::from(height), |mapped| {
            use std::io::Write;
            let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
            for line in mapped.chunks_exact(padded) {
                file.write_all(&line[..row])?;
            }
            file.flush()
        })?
        .map_err(|error| GpuError::Message(format!("write {name} stage trace: {error}")))
    }

    /// Upload the full-resolution Bayer mosaic at the post-highlights tap.
    /// Repeated edits replay from this device-resident checkpoint.
    pub fn upload_native_bayer(
        &mut self,
        mosaic: &[f32],
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        options: NativeOptions,
    ) -> Result<(), GpuError> {
        let n = u64::from(width) * u64::from(height);
        if n == 0
            || mosaic.len() as u64 != n
            || !super::rcd::standard_bayer(filters)
            || !scaler.is_finite()
            || scaler <= 0.0
            || n * 16 > u64::from(self.core.device.limits().max_storage_buffer_binding_size)
        {
            return Err(GpuError::Message(
                "invalid full-resolution Bayer mosaic".into(),
            ));
        }
        let buffer = self.pooled("native mosaic", n * 4);
        self.core
            .queue
            .write_buffer(&buffer, 0, bytemuck::cast_slice(mosaic));
        self.install_native_mosaic(buffer, width, height, filters, scaler, options);
        self.uploads += 1;
        Ok(())
    }

    /// Upload a post-highlights X-Trans mosaic with a CFA phased to its origin.
    pub fn upload_native_xtrans(
        &mut self,
        mosaic: &[f32],
        width: u32,
        height: u32,
        cfa: XTrans,
        options: NativeOptions,
    ) -> Result<(), GpuError> {
        let buffer = self.upload_xtrans_mosaic(mosaic, width, height, &cfa)?;
        self.install_native_mosaic(buffer, width, height, 9, 1.0, options);
        self.native.as_mut().unwrap().xtrans = Some((cfa, XTransMode::default()));
        self.uploads += 1;
        Ok(())
    }

    /// Translate the demosaic module's version-6 method parameter.
    pub fn set_native_demosaicing_method(&mut self, method: i32) -> Result<(), GpuError> {
        let input = self.native.as_ref()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        if input.xtrans.is_some() {
            let mode = XTransMode::from_method(method)
                .ok_or_else(|| GpuError::Message(format!("unsupported X-Trans demosaic method {method}")))?;
            self.set_native_xtrans_mode(mode)
        } else {
            let mode = BayerMode::from_method(method)
                .ok_or_else(|| GpuError::Message(format!("unsupported Bayer demosaic method {method}")))?;
            self.set_native_bayer_mode(mode)
        }
    }

    /// Select a full-resolution Bayer mode and replay from demosaic on the next render.
    pub fn set_native_bayer_mode(&mut self, mode: BayerMode) -> Result<(), GpuError> {
        let input = self.native.as_mut().filter(|input| input.xtrans.is_none())
            .ok_or_else(|| GpuError::Message("upload a Bayer mosaic first".into()))?;
        if input.bayer_mode != mode {
            input.bayer_mode = mode;
            self.plan.touch(Stage::Demosaic);
        }
        Ok(())
    }

    /// Set the preview pipe's scale. The Bayer stage chooses its own sampler
    /// from the scale, method and detail-mask request. Pass `None` for full-pipe behavior.
    pub fn set_native_bayer_preview(&mut self, preview: Option<BayerPreview>) -> Result<(), GpuError> {
        if preview.is_some_and(|p| !p.scale.is_finite() || !(0.0 < p.scale && p.scale <= 1.0)) {
            return Err(GpuError::Message("invalid native Bayer preview scale".into()));
        }
        let input = self.native.as_mut().filter(|input| input.xtrans.is_none())
            .ok_or_else(|| GpuError::Message("upload a Bayer mosaic first".into()))?;
        if input.bayer_preview != preview {
            input.bayer_preview = preview;
            self.plan.touch(Stage::Demosaic);
        }
        Ok(())
    }

    /// Set the threshold and mask options used by a native Bayer dual mode.
    pub fn set_native_bayer_dual_options(&mut self, options: BayerDualOptions) -> Result<(), GpuError> {
        let input = self.native.as_mut().filter(|input| input.xtrans.is_none())
            .ok_or_else(|| GpuError::Message("upload a Bayer mosaic first".into()))?;
        if input.bayer_dual != options {
            input.bayer_dual = options;
            if matches!(input.bayer_mode, BayerMode::RcdDual | BayerMode::AmazeDual) {
                self.plan.touch(Stage::Demosaic);
            }
        }
        Ok(())
    }

    /// Set the version-6 LMMSE refinement used by the native Bayer stage.
    pub fn set_native_lmmse_refine(&mut self, refine: u32) -> Result<(), GpuError> {
        if refine > 4 {
            return Err(GpuError::Message("invalid LMMSE refinement".into()));
        }
        let input = self.native.as_mut().filter(|input| input.xtrans.is_none())
            .ok_or_else(|| GpuError::Message("upload a Bayer mosaic first".into()))?;
        if input.lmmse_refine != refine {
            input.lmmse_refine = refine;
            if input.bayer_mode == BayerMode::Lmmse {
                self.plan.touch(Stage::Demosaic);
            }
        }
        Ok(())
    }

    /// Set the green median threshold used by native PPG.
    pub fn set_native_ppg_threshold(&mut self, threshold: f32) -> Result<(), GpuError> {
        if !(0.0..=1.0).contains(&threshold) {
            return Err(GpuError::Message("invalid PPG median threshold".into()));
        }
        let input = self.native.as_mut().filter(|input| input.xtrans.is_none())
            .ok_or_else(|| GpuError::Message("upload a Bayer mosaic first".into()))?;
        if input.ppg_threshold != threshold {
            input.ppg_threshold = threshold;
            if input.bayer_mode == BayerMode::Ppg {
                self.plan.touch(Stage::Demosaic);
            }
        }
        Ok(())
    }

    /// Select an X-Trans mode after applying image-specific settings such as
    /// the ISO crossover that distinguishes the two FDC variants.
    pub fn set_native_xtrans_mode(&mut self, mode: XTransMode) -> Result<(), GpuError> {
        let (_, current) = self.native.as_mut().and_then(|input| input.xtrans.as_mut())
            .ok_or_else(|| GpuError::Message("upload an X-Trans mosaic first".into()))?;
        if *current != mode {
            *current = mode;
            self.plan.touch(Stage::Demosaic);
        }
        Ok(())
    }

    pub(super) fn install_native_mosaic(
        &mut self,
        mosaic: wgpu::Buffer,
        width: u32,
        height: u32,
        filters: u32,
        scaler: f32,
        options: NativeOptions,
    ) {
        self.clear_native();
        if self.detail_camera.as_ref().is_some_and(|c| c.mosaic != mosaic)
            && let Some(old) = self.detail_camera.take()
        {
            if let Some(buf)=old.denoised {
                let bytes=buf.size();
                self.pool.recycle(buf,bytes,IMAGE);
            }
            let bytes = old.pixels.size();
            self.pool.recycle(old.pixels, bytes, IMAGE);
        }
        self.native = Some(NativeInput {
            mosaic,
            resident_mosaic: false,
            width,
            height,
            filters,
            scaler,
            amaze_clip: scaler.max(1.0),
            bayer_mode: BayerMode::default(),
            bayer_dual: BayerDualOptions::DEFAULT,
            ppg_threshold: 0.0,
            lmmse_refine: 1,
            bayer_preview: None,
            bayer_export_fit: None,
            linear_output: false,
            linear_fit: false,
            xtrans: None,
            options,
            raw: None,
            corrected_window: None,
            corrected: None,
            shadhi: None,
            local_contrast: None,
            lens: None,
            fringes: None,
            haze: None,
            denoiseprofile: None,
            ai_camera: None,
            ai_denoised: None,
            rotatepixels: None,
            rotate_plan: None,
            ashift: None,
            exposure_history: None,
            demosaic_key: None,
            grouped_camera_key: None,
        });
        self.plan.touch(Stage::Demosaic);
    }

    pub(crate) fn retain_grouped_camera(&mut self, stages: [lx_history::ModuleDefaults; 4]) {
        self.native.as_mut().expect("native mosaic installed").grouped_camera_key = Some(stages);
    }
    /// Request the export-type Bayer Fit path, which resamples full RCD.
    pub(crate) fn set_native_bayer_export_fit(&mut self, roi: Roi) -> Result<(), GpuError> {
        let native = self.native.as_mut().ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        if native.bayer_export_fit != Some(roi) {
            native.bayer_export_fit = Some(roi);
            self.plan.touch(Stage::Demosaic);
        }
        Ok(())
    }

    pub(crate) fn set_native_ashift(&mut self, plan: Option<(lx_op_ashift::Warp, Roi, Roi)>) -> Result<(), GpuError> {
        let native = self.native.as_mut().ok_or_else(|| GpuError::Message("missing native input".into()))?;
        if native.ashift.is_some() || plan.is_some() {
            native.ashift = plan;
            self.plan.touch(Stage::Flip);
        }
        Ok(())
    }

    /// Planned rotatepixels input and output ROIs from the shared geometry plan.
    pub(crate) fn set_native_rotate_plan(&mut self, plan: Option<(Roi, Roi)>) -> Result<(), GpuError> {
        let native = self.native.as_mut().ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        if native.rotate_plan != plan {
            native.rotate_plan = plan;
            self.plan.touch(Stage::RotatePixels);
        }
        Ok(())
    }

    /// Clear optional controls before replacing the graph state from history.
    pub fn reset_native_history_controls(&mut self) {
        self.twins.live.fill(false);
        self.reset_native_optional_controls();
        self.plan.touch(Stage::Demosaic);
    }

    /// Drop later-stage overlays without dirtying RAW or demosaic.
    pub fn reset_native_optional_controls(&mut self) {
        // A reused mosaic must not keep the masks of the last history.
        self.native_exposure_layers = None;
        if let Some(input) = self.native.as_mut() {
            input.haze = None;
            input.exposure_history = None;
        }
        self.set_texture_bands(Vec::new());
        self.native_lab.clarity_key = None;
        // Live flags decide whether a stage runs or copies. A reused mosaic must
        // still drop them so a reset control returns to the load kernel.
        self.twins.live.fill(false);
        self.set_grade(Default::default());
        self.disable_toneequal();
        self.disable_filmic();
        self.binds = None;
    }

    pub(crate) fn corrected_key(&self) -> Option<u64> {
        self.native.as_ref()?.corrected.map(|v| v.0)
    }

    pub(crate) fn mark_corrected(&mut self, key: u64, sensor: [u32; 2], crop: [u32; 2], clip: f32) {
        let native = self.native.as_mut().unwrap();
        native.corrected = Some((key, sensor, crop));
        native.amaze_clip = clip;
    }

    pub(crate) fn set_corrected_window(&mut self, window: Option<Roi>) {
        self.native.as_mut().unwrap().corrected_window = window;
    }

    pub(crate) fn reset_corrected_view(&mut self) {
        let native = self.native.as_mut().unwrap();
        native.bayer_export_fit = None;
        native.grouped_camera_key = None;
        self.reset_native_history_controls();
    }

    pub fn native_source_ready(&self) -> bool {
        self.native.as_ref().is_some_and(|native| native.raw.is_some())
    }

    pub(crate) fn set_native_haze(&mut self, params: lx_op_hazeremoval::Params) {
        self.native.as_mut().expect("native mosaic installed").haze = Some(params);
        self.plan.touch(Stage::Lens);
    }

    pub(crate) fn set_native_fringes(&mut self, settings: Option<super::Fringes>) {
        let native = self.native.as_mut().expect("native mosaic installed");
        if native.fringes != settings {
            native.fringes = settings;
            self.plan.touch(Stage::Lens);
        }
    }

    /// Disable resume checkpoints for a one-shot render.
    pub(super) fn set_transient_frame(&mut self, on: bool) {
        self.transient_frame = on;
        if on {
            self.set_native_cache_keys(0, 0);
            // A checkpoint from an earlier frame would only hold memory.
            self.release_ambient();
            let planes = self.grouped_camera.as_mut().and_then(|camera| camera.fringes.take());
            self.drop_fringes(planes);
            let held = [self.native_prefix.take().map(|prefix| prefix.buf), self.native_pre_tail.take(),
                self.grouped_camera.as_mut().and_then(|camera|camera.denoised.take()),
                self.grouped_camera.take().map(|camera| camera.pixels)];
            for buffer in held.into_iter().flatten() {
                let bytes = buffer.size();
                self.pool.recycle(buffer, bytes, IMAGE);
            }
        }
    }

    /// Render one prepared band and restore normal residency policy on return.
    /// `one_shot` is for exports: the band also gives up buffers that a later
    /// full-size render would reuse.
    pub(crate) fn run_sensor_band(&mut self, one_shot: bool) -> Result<RunReport, GpuError> {
        self.set_transient_frame(true);
        self.one_shot_band = one_shot;
        let result = self.run();
        self.one_shot_band = false;
        self.set_transient_frame(false);
        result
    }

    /// Tell the pipe that no edit ever resumes from its pictures. Whole-picture
    /// renders then keep no camera, prefix or pre-tail checkpoint, each as large
    /// as the picture, and release their planes as bands do.
    pub fn set_export_only(&mut self) {
        self.export_only = true;
    }

    /// Whether whole pictures are read once. A stage trace needs every plane.
    pub(crate) fn exports_once(&self) -> bool {
        self.export_only && self.native_trace.is_none()
    }

    /// Run a prepared whole picture.
    pub(crate) fn run_whole(&mut self) -> Result<RunReport, GpuError> {
        if self.exports_once() { self.run_sensor_band(true) } else { self.run() }
    }

    pub fn set_native_cache_keys(&mut self, camera: u64, prefix: u64) {
        self.native_camera_key = camera;
        self.native_prefix_key = prefix;
    }

    /// Only the post-demosaic camera plane survives an Exposure change.
    /// Keep one for each view and share all scratch and the uploaded mosaic.
    pub fn swap_detail_camera(&mut self) {
        self.pool.detail = !self.pool.detail;
        std::mem::swap(&mut self.grouped_camera, &mut self.detail_camera);
    }

    pub(crate) fn is_resident_preview(&self) -> bool { self.resident_display }

    pub(crate) fn with_resident_display<T>(&mut self, window: Option<[u32; 4]>,
        render: impl FnOnce(&mut Self) -> T) -> T {
        self.resident_display = true;
        self.haze_window = window;
        let result = render(self);
        self.haze_window = None;
        self.clarity_window = None;
        self.resident_display = false;
        result
    }

    // A nested analysis must neither consume the requested Clarity crop
    // nor replace the exposure checkpoint for the visible frame.
    pub(crate) fn with_glow_camera<T>(&mut self, render: impl FnOnce(&mut Self)->T)->T {
        let haze=self.haze_window.take();
        let clarity=self.clarity_window.take();
        std::mem::swap(&mut self.grouped_camera,&mut self.glow_camera);
        let result=render(self);
        std::mem::swap(&mut self.grouped_camera,&mut self.glow_camera);
        self.haze_window=haze;
        self.clarity_window=clarity;
        result
    }

    /// Where the part starts that Dehaze hands to the later stages. With Clarity
    /// the cut comes after them.
    pub(crate) fn haze_cut(&self, clarity: bool) -> Option<[u32; 2]> {
        self.haze_window.filter(|_| !clarity).map(|[x, y, _, _]| [x, y])
    }

    pub fn native_haze_runs(&self) -> u64 { self.haze_runs }

    pub(crate) fn native_demosaic_key(&self) -> Option<u64> {
        self.native.as_ref()?.demosaic_key
    }

    pub(crate) fn set_native_demosaic_key(&mut self, key: u64) {
        if let Some(native) = self.native.as_mut() { native.demosaic_key = Some(key); }
    }

    pub(crate) fn prior_camera_roi(&self) -> Option<Roi> {
        self.grouped_camera.as_ref()?.roi
    }

    pub fn native_camera_key(&self) -> u64 {
        self.native_camera_key
    }

    pub fn native_camera_renders(&self) -> u64 {
        self.native_camera_renders
    }

    pub(crate) fn set_native_history_sigmoid(&mut self, enabled: bool) {
        if self.native_history_uses_sigmoid != enabled {
            self.native_history_uses_sigmoid = enabled;
            self.plan.touch(Stage::Sigmoid);
        }
    }

    pub(crate) fn set_native_linear_output(&mut self, fit: bool) {
        let native = self.native.as_mut().expect("native input installed");
        native.linear_output = true;
        native.linear_fit = fit;
    }

    /// Return floating-point Lab after native finalscale, for export colorout.
    pub fn read_native_lab(&mut self) -> Result<ImageF32, GpuError> {
        let frame = self.native_scaled.clone().ok_or_else(|| GpuError::Message("no native frame".into()))?;
        let [w, h] = [frame.width, frame.height];
        let bytes = u64::from(w) * u64::from(h) * 16;
        let converted = !frame.lab;
        let lab = if frame.lab {
            frame.buf.clone()
        } else {
            let lab = self.pooled("native export Lab", bytes);
            self.native_lab_convert(&frame.buf, &lab, [w, h, w], false, true);
            lab
        };
        let output = self.read_packed(&lab, w, h);
        if converted {
            self.pool.recycle(lab, bytes, IMAGE);
        }
        ImageF32::new(w, h, 4, output?).map_err(|error| GpuError::Message(error.to_string()))
    }

    /// Consume the packed band and publish only its scaled rows: linear Rec.2020
    /// as finalscale leaves it, or Lab ready for colorout.
    pub(crate) fn read_resized_export_band(
        &mut self,
        band_y: u32,
        input_width: u32,
        plans: [&lx_op_finalscale::AxisPlan; 2],
        chunks: &[(std::ops::Range<usize>, std::ops::Range<u32>)],
        linear: bool,
        output: &mut [f32],
    ) -> Result<(), GpuError> {
        let frame = self.native_scaled.take().ok_or_else(|| GpuError::Message("no native export band".into()))?;
        let bytes = frame.buf.size();
        let result = (|| {
            let (Some(first), Some(last)) = (chunks.first(), chunks.last()) else {
                return Err(GpuError::Message("missing export output rows".into()));
            };
            let first = first.1.start - band_y;
            let end = last.1.end - band_y;
            self.convert_export_lab_in_place(&frame.buf, [input_width, end - first, frame.width, first], u32::from(frame.lab));
            let width = plans[0].meta.len() as u32;
            let pitch = width as usize * 4;
            for (rows, source) in chunks {
                crate::cancel::check_gpu()?;
                let height = rows.len() as u32;
                let dst = self.finalscale_export_rows(
                    &frame.buf, [frame.width, source.start - band_y, source.end - source.start, width, height],
                    plans, rows.clone(), source.start,
                )?;
                if !linear {
                    self.convert_export_lab_in_place(&dst, [width, height, width, 0], 2);
                }
                let read = super::read_rows(&self.core, &mut self.linear_readback, &dst, 0,
                    pitch as u64 * 4, height.into(), |at, view| {
                        let src = bytemuck::cast_slice::<u8, f32>(view);
                        let start = (rows.start + at) * pitch;
                        output[start..start + src.len()].copy_from_slice(src);
                    });
                let dst_bytes = dst.size();
                drop(dst);
                self.pool.destroy(dst_bytes);
                read?;
            }
            Ok(())
        })();
        self.pool.recycle(frame.buf, bytes, IMAGE);
        result
    }

    /// Encode the resident linear Fit frame for display without a CPU readback.
    pub fn ensure_native_display(&mut self) -> Result<(), GpuError> {
        let scaled = self.native_scaled.clone().ok_or_else(|| GpuError::Message("no native frame".into()))?;
        let gamma = self.native.as_ref().map(|native| native.options.gamma).unwrap_or_default();
        let mut times = Vec::new();
        self.finish_native_display(&scaled, &gamma, &mut times)
    }

    /// Fit size of the resident native frame, without a CPU readback.
    pub fn native_frame_size(&self) -> Result<(u32, u32), GpuError> {
        let frame = self.native_scaled.as_ref().ok_or_else(|| GpuError::Message("no native frame".into()))?;
        Ok((frame.width, frame.height))
    }

    fn native_linear_buffer(&mut self, snapshot: bool) -> Result<(wgpu::Buffer, u32, u32), GpuError> {
        let frame = self.native_scaled.clone().ok_or_else(|| GpuError::Message("no native frame".into()))?;
        let [w, h] = [frame.width, frame.height];
        let bytes = u64::from(w) * u64::from(h) * 16;
        let lab = if frame.lab {
            frame.buf.clone()
        } else {
            let lab = self.pooled_at_least("native linear colorout Lab", bytes);
            self.native_lab_convert(&frame.buf, &lab, [w, h, w], false, true);
            if !snapshot {
                // The Lab copy is ours. Its plane can be larger than the picture.
                self.convert_export_lab_in_place(&lab, [w, h, w, 0], 1);
                return Ok((lab, w, h));
            }
            lab
        };
        // A snapshot can outlive this pipe, so it must not be charged to its
        // scratch pool or returned there while another revision still owns it.
        let rgb = self.pooled("native linear colorout RGB", bytes);
        self.native_lab_convert(&lab, &rgb, [w, h, w], true, true);
        if !frame.lab {
            let size = lab.size();
            self.pool.recycle(lab, size, IMAGE);
        }
        Ok((rgb, w, h))
    }

    /// Give a live Fit frame exclusive ownership of its converted buffer.
    /// No pipe slot or worker rendezvous is needed when sampling it later.
    pub fn snapshot_native_linear(&mut self)
        -> Result<impl FnOnce() -> Result<ImageF32, GpuError> + Send + Sync + use<>, GpuError>
    {
        self.snapshot_linear(false,None, &[])
    }

    /// Encode the very same immutable linear pixels used for later sampling.
    /// A non-Lab tail keeps its original display path, since sampling that
    /// tail includes a Lab round trip which display does not perform.
    pub fn snapshot_native_for_display(&mut self)
        -> Result<impl FnOnce() -> Result<ImageF32, GpuError> + Send + Sync + use<>, GpuError>
    {
        self.snapshot_linear(true,None, &[])
    }

    pub fn snapshot_grained(&mut self, plan:lx_gc_effects::grain::Plan)
        -> Result<impl FnOnce() -> Result<ImageF32, GpuError> + Send + Sync + use<>, GpuError>
    { self.snapshot_linear(true,Some(plan), &[]) }

    /// The hybrid sharpener rebuilds ping on every call. Its mapped source
    /// remains untouched for the next drag.
    pub fn grain_mapped(&mut self,plan:lx_gc_effects::grain::Plan)->Result<(),GpuError>{
        let rgb=self.images.as_ref().and_then(|images|images.ping.clone())
            .ok_or_else(||GpuError::Message("missing mapped frame".into()))?;
        self.grain_strided(&rgb,plan,self.width,self.height,self.stride);
        self.submit(&[Stage::Display],&[])?;
        Ok(())
    }

    /// The caller owns this packed, writable copy, never a shared checkpoint.
    pub fn grain_snapshot(&mut self,rgb:&wgpu::Buffer,plan:lx_gc_effects::grain::Plan,w:u32,h:u32) {
        self.grain_strided(rgb, plan, w, h, w)
    }

    pub(super) fn grain_strided(&mut self,rgb:&wgpu::Buffer,plan:lx_gc_effects::grain::Plan,w:u32,h:u32,stride:u32) {
        let mut key=plan.pack(w,h);
        let amount=key[0][0];
        key[0][0]=1.;
        let bytes=u64::from(w)*u64::from(h)*16;
        if self.grain_field.as_ref().is_some_and(|(_,b,_)| b.size()!=bytes) {
            let (_,buf,_)=self.grain_field.take().unwrap();
            let size=buf.size(); self.pool.recycle(buf,size,IMAGE);
        }
        if self.grain_field.is_none() {
            let buf=self.pooled("unit grain",bytes);
            let params=param_buffer(&self.core.device,"grain parameters",std::mem::size_of_val(&key) as u64);
            self.grain_field=Some(([[0.;4];7],buf,params));
        }
        let (old,field,params)=self.grain_field.as_ref().unwrap();
        let mut p=key;
        p[0][0]=amount;
        p[6][2]=if *old==key {0.} else {1.};
        p[6][3]=stride as f32;
        self.core.queue.write_buffer(params,0,bytemuck::cast_slice(&p));
        let group=bind_n(&self.core.device,&self.grain_pipe.layout,&[rgb,params,field]);
        let mut encoder=self.core.device.create_command_encoder(&Default::default());
        self.record(&mut encoder,&self.grain_pipe.pipeline,&group,w.div_ceil(16),h.div_ceil(16),None,None);
        self.core.queue.submit([encoder.finish()]);
        self.grain_field.as_mut().unwrap().0=key;
    }

    pub fn snapshot_overlay(&mut self, layers: &[(&OverlayPlane, f32)], grain: Option<lx_gc_effects::grain::Plan>)
        -> Result<impl FnOnce() -> Result<ImageF32, GpuError> + Send + Sync + use<>, GpuError>
    {
        self.snapshot_linear(true, grain, layers)
    }

    fn snapshot_linear(&mut self, display: bool,grain:Option<lx_gc_effects::grain::Plan>, layers: &[(&OverlayPlane, f32)])
        -> Result<impl FnOnce() -> Result<ImageF32, GpuError> + Send + Sync + use<>, GpuError>
    {
        let (rgb, w, h) = self.native_linear_buffer(true)?;
        let lease = self.pool.snapshot(rgb);
        let rgb = &lease.buffer;
        self.expose_overlay(rgb, [w,h], layers)?;
        if let Some(plan)=grain {self.grain_snapshot(&rgb,plan,w,h);}
        if display {
            if !layers.is_empty() || grain.is_some() || self.native_scaled.as_ref().is_some_and(|frame| frame.lab) {
                let gamma = self.native.as_ref().map(|native| native.options.gamma).unwrap_or_default();
                let linear = NativeDisplay { buf: rgb.clone(), width: w, height: h, lab: false };
                self.finish_native_display(&linear, &gamma, &mut Vec::new())?;
            } else {
                self.ensure_native_display()?;
            }
        }
        let core = self.core.clone();
        Ok(move || {
            let output = read_packed_once(&core, &lease.buffer, w, h)?;
            ImageF32::new(w, h, 4, output).map_err(|error| GpuError::Message(error.to_string()))
        })
    }

    /// Only the cropped linear result escapes the graph. The texture
    /// belongs to the UI and has no dependency on a mutable Fit slot.
    pub(crate) fn detail_snapshot(&mut self, [x, y, w, h]: [u32; 4],grain:Option<lx_gc_effects::grain::Plan>, layers: &[(&OverlayPlane, f32)])
        -> Result<(wgpu::Texture, impl FnOnce() -> Result<ImageF32, GpuError> + Send + Sync + use<>), GpuError>
    {
        let (width, height) = self.native_frame_size()?;
        let limit = self.core.device.limits().max_texture_dimension_2d;
        if w == 0 || h == 0 || w > limit || h > limit || w > width || h > height
            || x > width - w || y > height - h
        {
            return Err(GpuError::Message("invalid detail viewport".into()));
        }
        // Crop before the pointwise Lab round-trip. No halo is needed
        // after sharpening, and only the published pixels need conversion.
        let frame = self.native_scaled.as_ref().unwrap().clone();
        let bytes = u64::from(w) * u64::from(h) * 16;
        let crop = self.geometry_buffer(&frame.buf, [width, height, w, h, 4, 0, x, y], width, w)?;
        let lab = if frame.lab {
            crop
        } else {
            let lab = self.pooled("detail Lab", bytes);
            self.native_lab_convert(&crop, &lab, [w, h, w], false, true);
            self.pool.recycle(crop, bytes, IMAGE);
            lab
        };
        let cropped = self.pooled("detail linear", bytes);
        self.native_lab_convert(&lab, &cropped, [w, h, w], true, true);
        self.pool.recycle(lab, bytes, IMAGE);
        let lease = self.pool.snapshot(cropped);
        let cropped = &lease.buffer;
        self.expose_overlay(cropped, [w,h], layers)?;
        if let Some(plan)=grain {self.grain_snapshot(&cropped,plan,w,h);}
        let packed = self.pooled("detail display", bytes / 4);
        let params = pack_display(w, h, w);
        let uniform = param_buffer(&self.core.device, "detail display params", std::mem::size_of_val(&params) as u64);
        self.core.queue.write_buffer(&uniform, 0, bytemuck::bytes_of(&params));
        let group = bind_n(&self.core.device, &self.display_pipe.layout,
            &[&cropped, &packed, &self.lut_buf, &uniform]);
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, &self.display_pipe.pipeline, &group, w.div_ceil(16), h.div_ceil(16), None, None);
        self.core.queue.submit([encoder.finish()]);
        let texture = self.texture_from_display(&packed, w, h);
        self.pool.recycle(packed, bytes / 4, IMAGE);
        let core = self.core.clone();
        Ok((texture?, move || {
            let pixels = read_packed_once(&core, &lease.buffer, w, h)?;
            ImageF32::new(w, h, 4, pixels).map_err(|e| GpuError::Message(e.to_string()))
        }))
    }

    /// Read only published rows, trimming any horizontal halo while the
    /// staging view is mapped. Do not allocate an intermediate host image.
    pub fn read_native_rows(&mut self, rect: [u32; 4], out: &mut [f32]) -> Result<(), GpuError> {
        self.read_native_band(rect, out, false)
    }

    pub(crate) fn read_native_band(&mut self, rect: [u32; 4], out: &mut [f32], lab: bool) -> Result<(), GpuError> {
        let [left, first, cols, rows] = rect;
        let (w, h) = self.native_frame_size()?;
        if rows == 0 || first > h || rows > h - first || cols == 0 || left > w || cols > w - left
            || out.len() != cols as usize * rows as usize * 4
        {
            return Err(GpuError::Message("invalid native row range".into()));
        }
        let stride = u64::from(w) * 16;
        let (buffer, owned) = if lab {
            let frame = self.native_scaled.as_ref().unwrap().clone();
            if frame.lab {
                (frame.buf, false)
            } else {
                let dst = self.pooled("export band Lab", stride * u64::from(h));
                self.native_lab_convert(&frame.buf, &dst, [w, h, w], false, true);
                (dst, true)
            }
        } else {
            (self.native_linear_buffer(false)?.0, true)
        };
        let pitch = w as usize * 4;
        let width = cols as usize * 4;
        let result = super::read_rows(&self.core, &mut self.linear_readback, &buffer,
            stride * u64::from(first), stride, u64::from(rows), |at, view| {
            let src = bytemuck::cast_slice::<u8, f32>(view);
            let count = src.len() / pitch;
            copy_rows(&mut out[at * width..(at + count) * width], width, src, pitch, left as usize * 4);
        });
        if owned {
            let size = buffer.size();
            self.pool.recycle(buffer, size, IMAGE);
        }
        self.memory_trace("interior", out.len() * 4);
        result
    }

    /// Consume a one-shot band and publish its whole rows `[first, count]`. The
    /// conversion runs in place, on those rows only, with the shader math of
    /// `read_native_band`, so no further plane is allocated.
    pub(crate) fn read_export_band(&mut self, range: [u32; 2], out: &mut [f32], lab: bool) -> Result<(), GpuError> {
        let (w, _) = self.native_frame_size()?;
        let pitch = w as usize * 4;
        if out.len() != range[1] as usize * pitch {
            return Err(GpuError::Message("invalid export row range".into()));
        }
        let host_bytes = out.len() * 4;
        self.read_export_rows(range, lab, host_bytes, |at, src| {
            let start = at * pitch;
            out[start..start + src.len()].copy_from_slice(src);
        })
    }

    /// [`Self::read_export_band`] without a host picture: `publish(row, pixels)`
    /// sees consecutive whole rows in mapped memory, counted from `first`.
    /// `host_bytes` is what the caller holds, for the memory trace.
    pub(crate) fn read_export_rows(
        &mut self, [first, rows]: [u32; 2], lab: bool, host_bytes: usize, mut publish: impl FnMut(usize, &[f32]),
    ) -> Result<(), GpuError> {
        let (w, h) = self.native_frame_size()?;
        if rows == 0 || first > h || rows > h - first {
            return Err(GpuError::Message("invalid export row range".into()));
        }
        let frame = self.native_scaled.take().ok_or_else(|| GpuError::Message("no native export band".into()))?;
        let mode = match (frame.lab, lab) {
            (false, false) => Some(0),
            (true, false) => Some(1),
            (false, true) => Some(2),
            (true, true) => None,
        };
        if let Some(mode) = mode {
            self.convert_export_lab_in_place(&frame.buf, [w, rows, w, first], mode);
        }
        let stride = u64::from(w) * 16;
        let result = super::read_rows(&self.core, &mut self.linear_readback, &frame.buf,
            stride * u64::from(first), stride, u64::from(rows), |at, view| publish(at, bytemuck::cast_slice(view)));
        let bytes = frame.buf.size();
        self.pool.recycle(frame.buf, bytes, IMAGE);
        self.memory_trace("interior", host_bytes);
        result
    }

    /// Return floating-point linear Rec.2020 after native finalscale.
    pub fn read_native_linear_rec2020(&mut self) -> Result<ImageF32, GpuError> {
        let (rgb, w, h) = self.native_linear_buffer(false)?;
        let bytes = u64::from(w) * u64::from(h) * 16;
        let output = self.read_packed(&rgb, w, h);
        let size = rgb.size();
        self.pool.recycle(rgb, size, IMAGE);
        self.memory_trace("linear", bytes as usize);
        ImageF32::new(w, h, 4, output?).map_err(|error| GpuError::Message(error.to_string()))
    }

    /// Finalscale of a finished packed linear picture that is already on this
    /// device. Only the output is read back. Check [`Self::finalscale_fits`] first.
    pub fn resize_linear_buffer(&mut self, src: &wgpu::Buffer, input: Roi, output: Roi) -> Result<ImageF32, GpuError> {
        let output = output.without_origin();
        if input.width <= 0 || input.height <= 0
            || src.size() < u64::from(input.width as u32) * u64::from(input.height as u32) * 16
        {
            return Err(GpuError::Message("invalid finalscale input extent".into()));
        }
        let scaled = self.finalscale_buffer(src, input, output, Interpolator::Lanczos3, 4, input.width as u32)?;
        let (w, h) = (output.width as u32, output.height as u32);
        let pixels = self.read_packed(&scaled, w, h);
        let bytes = scaled.size();
        self.pool.recycle(scaled, bytes, IMAGE);
        ImageF32::new(w, h, 4, pixels?).map_err(|error| GpuError::Message(error.to_string()))
    }

    pub(super) fn read_packed(&mut self, src: &wgpu::Buffer, w: u32, h: u32) -> Result<Vec<f32>, GpuError> {
        let pitch = w as usize * 4;
        let mut out = vec![0.0; pitch * h as usize];
        super::read_rows(&self.core, &mut self.linear_readback, src, 0, pitch as u64 * 4, h.into(), |at, view| {
            let src = bytemuck::cast_slice::<u8, f32>(view);
            let start = at * pitch;
            copy_rows(&mut out[start..start + src.len()], pitch, src, pitch, 0);
        })?;
        Ok(out)
    }

    /// Update geometry and display parameters without uploading the source.
    pub fn set_native_options(&mut self, options: NativeOptions) -> Result<(), GpuError> {
        let native = self
            .native
            .as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        let changed = native.options.orientation != options.orientation
            || native.options.crop != options.crop
            || native.options.finalscale != options.finalscale
            || native.options.gamma.mask_display != options.gamma.mask_display
            || native.options.gamma.channel_display != options.gamma.channel_display
            || native.options.gamma.mask_mix != options.gamma.mask_mix;
        if changed {
            native.options = options;
            self.plan.touch(Stage::Flip);
        }
        Ok(())
    }

    /// Set diagonal sensor geometry after uploading a native mosaic.
    /// A missing or disabled history entry leaves the stage inactive.
    pub fn set_native_rotatepixels(
        &mut self,
        settings: Option<(lx_op_rotatepixels::Committed, Interpolator)>,
    ) -> Result<(), GpuError> {
        let native = self.native.as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        let settings = settings.filter(|(data, _)| data.enabled);
        if native.rotatepixels != settings {
            native.rotatepixels = settings;
            let dimensions = native.pre_lens_dimensions();
            if let Some(lens) = &mut native.lens {
                lens.recommit(dimensions);
            }
            self.plan.touch(Stage::RotatePixels);
        }
        Ok(())
    }
    /// Enable profiled denoise on camera RGB after demosaic and before lens
    /// correction. Pass None to disable the stage.
    /// Configure profiled denoise for the native mosaic. A Bayer preview supplies
    /// the active ROI extent and scale at render time.
    pub fn set_native_denoiseprofile(
        &mut self,
        setup: Option<(lx_op_denoiseprofile::Committed, lx_op_denoiseprofile::Geometry)>,
    ) -> Result<(), GpuError> {
        let native = self.native.as_mut()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        let enable = setup.is_some();
        if setup.is_none() && native.denoiseprofile.is_none() {
            return Ok(());
        }
        if let Some((settings, geometry)) = setup {
            if (geometry.width, geometry.height) != (native.width as usize, native.height as usize) {
                return Err(GpuError::Message("profiled denoise ROI does not match the native mosaic".into()));
            }
            if let Some(stage) = &mut native.denoiseprofile {
                stage.statistics = None;
                stage.crop = None;
                stage.settings = settings;
                stage.geometry = geometry;
            } else {
                native.denoiseprofile = Some(NativeDenoiseProfile {
                    statistics: None,
                    crop: None,
                    kernel: self.noise_kernel.get_or_init(||std::sync::Arc::new(
                        super::super::DenoiseProfile::new(&self.core.device))).clone(),
                    settings,
                    geometry,
                });
            }
        } else {
            native.denoiseprofile = None;
        }
        if enable && let Some(ai) = native.ai_denoised.take() {
            let size = ai.size();
            self.pool.recycle(ai, size, IMAGE);
            self.plan.touch(Stage::Demosaic);
        }
        self.plan.touch(Stage::DenoiseProfile);
        Ok(())
    }

    /// Replace demosaic with GreyCard AI denoise on matching full-frame RAW
    /// taps. RAW input edits must supply new taps and rerun this entry point.
    /// Pass None to return to the regular demosaic. An inference error or
    /// cancellation leaves the previous selection in place.
    #[cfg(feature = "ai-denoise")]
    pub fn set_native_ai_denoise(
        &mut self,
        setup: Option<(&mut lx_ai::Denoiser, lx_ai::denoise::RawMosaic<'_>)>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(), GpuError> {
        let native = self.native.as_ref()
            .ok_or_else(|| GpuError::Message("upload a native mosaic first".into()))?;
        let output = if let Some((model, input)) = setup {
            let pattern = input.pattern;
            let phase_matches = match &native.xtrans {
                Some((cfa, _)) => pattern.is_xtrans()
                    && cfa.iter().flatten().zip(&pattern.colors)
                        .all(|(&expected, color)| color.rgb_index() == Some(usize::from(expected))),
                None => (pattern.width, pattern.height, pattern.colors.len()) == (2, 2, 4)
                    && pattern.colors.iter().enumerate().all(|(i, color)| {
                        color.rgb_index() == Some(((native.filters >> (2 * i)) & 3) as usize)
                    }),
            };
            if (input.width, input.height) != (native.width as usize, native.height as usize)
                || !phase_matches
            {
                return Err(GpuError::Message("AI denoise mosaic does not match the native input".into()));
            }
            let rgb = model.run_prepared(input, stop)
                .map_err(|error| GpuError::Message(error.to_string()))?;
            let rgba: Vec<[f32; 4]> = rgb.as_chunks::<3>().0.iter()
                .map(|&[r, g, b]| [r, g, b, 0.0])
                .collect();
            let bytes = bytemuck::cast_slice(&rgba);
            let output = self.pooled("native AI denoise", bytes.len() as u64);
            self.core.queue.write_buffer(&output, 0, bytes);
            self.uploads += 1;
            Some(output)
        } else {
            None
        };
        let native = self.native.as_mut().unwrap();
        if output.is_some() {
            native.denoiseprofile = None;
        }
        if let Some(old) = std::mem::replace(&mut native.ai_denoised, output) {
            let size = old.size();
            self.pool.recycle(old, size, IMAGE);
        }
        self.plan.touch(Stage::Demosaic);
        Ok(())
    }

    pub(crate) fn crop_after_noise(&mut self, crop: [u32; 4]) {
        if let Some(stage) = self.native.as_mut().and_then(|n| n.denoiseprofile.as_mut()) {
            stage.crop = Some(crop);
        }
        // A later whole replay must never reuse the shorter prefix.
        self.native_prefix_key ^= 0x8bb4_3cc7_a833_19ec;
        self.native_camera_key ^= 0x8bb4_3cc7_a833_19ec;
    }

    pub(crate) fn set_noise_statistics(&mut self, stats: lx_op_denoiseprofile::Statistics) {
        if let Some(stage) = self.native.as_mut().and_then(|n| n.denoiseprofile.as_mut()) {
            stage.statistics = Some(stats);
        }
    }

    fn run_native_denoiseprofile(
        &mut self,
        rgba: wgpu::Buffer,
        native: &NativeInput,
        extent: [u32; 2],
        scale: f32,
        times: &mut Vec<(Stage, Duration)>,
    ) -> Result<wgpu::Buffer, GpuError> {
        let Some(stage) = &native.denoiseprofile else {
            return Ok(rgba);
        };
        let size = rgba.size();
        let output = self.pooled("native profiled denoise", size);
        let keep = self.resident_display
            && native.demosaic_key.is_some()
            && stage.statistics.is_none()
            && self.native_camera_key != 0;
        let saved = self
            .grouped_camera
            .as_ref()
            .filter(|_| keep)
            .and_then(|c| c.noise_sums.clone());
        let scratch =
            (saved.is_some() || stage.statistics.is_some()).then(|| self.pooled("noise wavelet", size));
        let sums = saved.unwrap_or_else(|| {
            self.core.device.checked_buffer(&wgpu::BufferDescriptor {
                label: Some("noise band sums"),
                size: 84,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        });
        let device = &self.core.device;
        let mut encoder = device.create_command_encoder(&Default::default());
        if let Some(ts) = &self.timestamps {
            let _pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("profiled denoise timing start"),
                timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                    query_set: &ts.set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: None,
                }),
            });
        }
        let geometry = lx_op_denoiseprofile::Geometry {
            width: extent[0] as usize,
            height: extent[1] as usize,
            roi_scale: native.bayer_preview.map_or(stage.geometry.roi_scale, |_| scale),
            ..stage.geometry
        };
        let encoded = stage.kernel.encode_native(
            device, &mut encoder, &stage.settings, geometry, &rgba, &output,
            &sums,stage.statistics,scratch.as_ref(),
        );
        if let Err(error) = encoded {
            if let Some(buf)=scratch {
                let bytes=buf.size();
                self.pool.recycle(buf,bytes,IMAGE);
            }
            self.pool.recycle(rgba, size, IMAGE);
            self.pool.recycle(output, size, IMAGE);
            return Err(error);
        }
        let queries = if let Some(ts) = &self.timestamps {
            {
                let _pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("profiled denoise timing end"),
                    timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                        query_set: &ts.set,
                        beginning_of_pass_write_index: None,
                        end_of_pass_write_index: Some(1),
                    }),
                });
            }
            encoder.resolve_query_set(&ts.set, 0..2, &ts.resolve, 0);
            encoder.copy_buffer_to_buffer(&ts.resolve, 0, &ts.staging, 0, 16);
            2
        } else {
            0
        };
        let submission = self.core.queue.submit([encoder.finish()]);
        if let Some(buf)=scratch {
            let bytes=buf.size();
            self.pool.recycle(buf,bytes,IMAGE);
        }
        if keep && let Some(slot)=self.grouped_camera.as_mut(){ slot.noise_sums=Some(sums); }
        let timing = self.read_timestamps(&[Stage::DenoiseProfile], queries, submission);
        self.pool.recycle(rgba, size, IMAGE);
        match timing {
            Ok(timing) => times.extend(timing),
            Err(error) => {
                self.pool.recycle(output, size, IMAGE);
                return Err(error);
            }
        }
        Ok(output)
    }

    pub(super) fn clear_native(&mut self) {
        self.set_texture_bands(Vec::new());
        self.prepare_presence_checkpoints(None, false);
        self.native_history_uses_sigmoid = true;
        self.native_exposure_layers = None;
        if let Some(input) = self.native.take() {
            if !input.resident_mosaic {
                let size = input.mosaic.size();
                self.pool.recycle(input.mosaic, size, IMAGE);
            }
            if let Some(ai) = input.ai_denoised {
                let size = ai.size();
                self.pool.recycle(ai, size, IMAGE);
            }
        }
        if let Some(display) = self.native_display.take() {
            let size = display.buf.size();
            self.pool.recycle(display.buf, size, IMAGE);
        }
        if let Some(scaled) = self.native_scaled.take() {
            let size = scaled.buf.size();
            self.pool.recycle(scaled.buf, size, IMAGE);
        }
        if let Some(prefix) = self.native_prefix.take() {
            let size = prefix.buf.size();
            self.pool.recycle(prefix.buf, size, IMAGE);
        }
        if let Some(pre_tail) = self.native_pre_tail.take() {
            let size = pre_tail.size();
            self.pool.recycle(pre_tail, size, IMAGE);
        }
        self.sensor_key = None;
        self.native_camera_key = 0;
        self.native_prefix_key = 0;
        self.native_suffix_ready = false;
    }
    fn replace_graph_source(
        &mut self,
        source: wgpu::Buffer,
        w: u32,
        h: u32,
    ) -> Result<(), GpuError> {
        self.ensure_images(w, h)?;
        let images = self.images.as_mut().unwrap();
        let old = images.source.replace(source);
        images.source_cpu = Vec::new();
        if let Some(old) = old {
            let bytes = old.size();
            self.pool.recycle(old, bytes, IMAGE);
        }
        self.binds = None;
        Ok(())
    }
    pub(super) fn restore_native_exposure(&self) {
        let images = self.images.as_ref().unwrap();
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(
            images.source.as_ref().unwrap(),
            0,
            &images.exposure,
            0,
            images.f32_bytes,
        );
        self.core.queue.submit([encoder.finish()]);
        self.core.wait();
    }

    /// Queue the exposure restore without a device-wide poll. The next submit
    /// on this queue is ordered after the copy.
    pub(super) fn restore_native_exposure_queued(&self) {
        let images = self.images.as_ref().unwrap();
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(
            images.source.as_ref().unwrap(),
            0,
            &images.exposure,
            0,
            images.f32_bytes,
        );
        self.core.queue.submit([encoder.finish()]);
    }
    pub(super) fn run_native(&mut self) -> Result<RunReport, GpuError> {
        self.run_native_capture(None)
    }

    /// Run the committed native graph and capture the working-profile pixels
    /// immediately before Color Equalizer. The scale is the graph ROI scale
    /// before output resizing. Call after committing all upstream edits.
    pub fn capture_native_pre_mixer(&mut self) -> Result<(ImageF32, f32), GpuError> {
        if self.native.is_none() {
            return Err(GpuError::Message("pre-mixer capture requires native RAW input".into()));
        }
        // The frame is read back only on demand. A display-only or clean run
        // has no intermediate at this boundary to read back.
        self.native_suffix_ready = false;
        self.plan.touch(Stage::ColorIn);
        let mut checkpoint = None;
        self.run_native_capture(Some(&mut checkpoint))?;
        checkpoint.ok_or_else(|| GpuError::Message("pre-mixer checkpoint was not produced".into()))
    }

    fn run_native_capture(
        &mut self,
        checkpoint: Option<&mut Option<(ImageF32, f32)>>,
    ) -> Result<RunReport, GpuError> {
        let dirty = self.plan.take();
        // An export consumes the finished frame. The same picture asked for
        // again then has to be rendered again, even if nothing was edited.
        if dirty.is_empty() && self.native_display.is_some() && self.native_scaled.is_some() {
            return Ok(RunReport {
                stages: Vec::new(),
                wall: Duration::ZERO,
                gpu_total: None,
                stage_gpu: Vec::new(),
            });
        }
        for stage in &dirty {
            self.plan.touch(*stage);
        }
        if dirty == [Stage::Display] {
            if let Some(scaled) = self.native_scaled.clone() {
                let started = Instant::now();
                let gamma = self.native.as_ref().unwrap().options.gamma;
                let mut times = Vec::new();
                if let Err(error) = self.finish_native_display(&scaled, &gamma, &mut times) {
                    self.plan.touch(Stage::ColorOut);
                    return Err(error);
                }
                return Ok(self.native_report(vec![Stage::ColorOut, Stage::Gamma], started, times));
            }
        }
        let native = self.native.take().expect("native source");
        self.native_running = true;
        if native.local_contrast.is_some() {
            self.clarity_window = self.haze_window.take();
        }
        let result = self.run_native_inner(&native, checkpoint);
        self.native_lab.clarity_key = None;
        self.native_running = false;
        self.native = Some(native);
        if result.is_err() {
            self.plan.touch(Stage::Demosaic);
        }
        result
    }
    fn run_native_inner(
        &mut self,
        native: &NativeInput,
        checkpoint: Option<&mut Option<(ImageF32, f32)>>,
    ) -> Result<RunReport, GpuError> {
        crate::cancel::check_gpu()?;
        let started = Instant::now();
        let mut times = Vec::new();
        let demosaic_roi = native.bayer_export_fit.map(|output| {
            native.lens.as_ref().filter(|lens| lens.enabled).map_or(output, |lens| {
                lens.input_roi(native.pre_lens_dimensions(), output)
            })
        });
        if let Some(roi) = demosaic_roi {
            self.pool.begin_extent(roi.width as u32, roi.height as u32);
        }
        let prefix_hit = self.native_prefix.as_ref().is_some_and(|prefix| {
            self.native_prefix_key != 0
                && prefix.key == self.native_prefix_key
                && prefix.width > 0
                && prefix.height > 0
        });
        // A later-stage edit keeps the colour-in prefix and the resident graph.
        // Restoring the prefix would copy camera RGB back over ColorIn and force
        // every colour stage to run again. The tail ping must still be resident:
        // a later render whose plan is empty reuses that ping, and a missing ping
        // used to panic after instruments, variation or compare recycled it.
        let ping_ready = self
            .images
            .as_ref()
            .is_some_and(|images| images.ping.is_some());
        let size_ready = self.native_prefix.as_ref().is_some_and(|prefix| {
            prefix.width == self.width && prefix.height == self.height
        });
        let dirty_later = self
            .plan
            .dirty_from()
            .is_some_and(|stage| stage >= Stage::ColorEqual);
        let pre_tail_ready = self.native_pre_tail.as_ref().is_some_and(|pre_tail| {
            self.images
                .as_ref()
                .is_some_and(|images| images.exposure.size() == pre_tail.size())
        });
        let later_hit = prefix_hit
            && self.native_suffix_ready
            && ping_ready
            && size_ready
            && pre_tail_ready
            && dirty_later;
        let lab_hit = checkpoint.is_none() && self.native_trace.is_none() && self.grade.is_identity()
            && ping_ready && self.native_lab.clarity_lab.as_ref().is_some_and(|(key, extent, _)|
                Some(*key) == self.native_lab.clarity_key && *extent == [self.width, self.height, self.stride]);
        let (cw, ch, scale) = if lab_hit {
            self.plan.take();
            (self.width, self.height, 1.0)
        } else if later_hit {
            let (cw, ch, scale) = {
                let prefix = self.native_prefix.as_ref().expect("native prefix cache");
                (prefix.width, prefix.height, prefix.scale)
            };
            self.restore_native_pre_tail()?;
            // Colorbalance and rgbcurve overwrite the exposure buffer. Replay
            // from colorequal, which still expects the sharpened image.
            self.plan.touch(Stage::ColorEqual);
            (cw, ch, scale)
        } else if prefix_hit {
            self.native_suffix_ready = false;
            self.restore_native_prefix()?
        } else {
            self.native_suffix_ready = false;
            self.run_native_prefix(native, demosaic_roi, &mut times)?
        };
        crate::cancel::check_gpu()?;
        if !later_hit && !lab_hit {
            self.plan.take();
            self.plan.touch(Stage::ColorIn);
        }
        let cs = super::super::layout::row_stride(cw);
        let sharpening = self.sharpening.filter(|settings| settings.active());
        let use_lab = native.shadhi.is_some()
            || native.local_contrast.is_some()
            || sharpening.is_some()
            || !self.grade.is_identity();
        let mut pre_mixer = None;
        if !lab_hit {
            let report = self.run_graph(use_lab, native.linear_output, checkpoint.is_some().then_some(&mut pre_mixer))?;
            if let Some(checkpoint) = checkpoint {
                *checkpoint = pre_mixer.map(|frame| (frame, scale));
            }
            times.extend(report.stage_gpu.into_iter()
                .filter(|(s, _)| *s != Stage::Display && (*s != Stage::Sharpen || sharpening.is_none())));
        }
        if self.images.as_ref().is_none_or(|images| images.ping.is_none()) {
            self.native_suffix_ready = false;
            self.restore_native_prefix()?;
            self.plan.touch(Stage::ColorIn);
            self.run_graph(use_lab, native.linear_output, None)?;
        }
        let mapped = self
            .images
            .as_ref()
            .and_then(|images| images.ping.as_ref())
            .ok_or_else(|| GpuError::Message("native tail ping is missing".into()))?
            .clone();
        let mut fit_lab = None;
        if use_lab {
            fit_lab = self.run_native_lab(
                &mapped, [cw, ch, cs], native.shadhi.as_ref(), native.local_contrast.as_ref(),
                sharpening, native.linear_fit && native.options.finalscale.is_none() && self.grade.is_identity(),
                native.linear_output,
                &mut times,
            )?;
            if fit_lab.is_none() && sharpening.is_none_or(|settings| !settings.is_preview()) {
                let (_, grade) = self.submit(&[Stage::Grade], &[Stage::Grade])?;
                times.extend(grade);
            }
        }
        // Clarity wrote a packed window into the beginning of the tail ping.
        // Keep the full graph dimensions for the next Lab checkpoint lookup.
        let (cw, ch, cs) = self.clarity_window.map_or((cw, ch, cs), |[_, _, w, h]| (w, h, w));
        let (ro, k) = native.options.finalscale.map_or(
            (Roi::new(0, 0, cw as i32, ch as i32, 1.0), Interpolator::Bilinear),
            |(mut roi, kernel)| {
                roi.scale /= scale;
                (roi, kernel)
            },
        );
        let ri = Roi::new(0, 0, cw as i32, ch as i32, 1.0);
        let lab = fit_lab.is_some();
        let take_packed_ping = self.one_shot_band && !lab && cs == cw && ro == ri;
        // A packed Lab result is already an owned scratch allocation.
        let scaled = if lab && cs == cw && ro == ri {
            self.last_twin_time = Duration::ZERO;
            Ok(fit_lab.unwrap())
        } else if take_packed_ping {
            // Identity geometry on packed rows only copies 32-bit words.
            // Move the finished ping into the readback slot for this band.
            self.last_twin_time = Duration::ZERO;
            self.binds = None;
            Ok(self.images.as_mut().unwrap().ping.take().expect("native tail ping"))
        } else if ro == ri {
            // Only the row padding goes.
            let source = fit_lab.as_ref().unwrap_or(&mapped);
            let packed = self.geometry_buffer_to(source, [cw, ch, cw, ch, 4, 0, 0, 0], cs, cw, true);
            if let Some(buffer) = fit_lab {
                let size = buffer.size();
                self.pool.recycle(buffer, size, IMAGE);
            }
            packed
        } else {
            let scaled = self.finalscale_buffer(fit_lab.as_ref().unwrap_or(&mapped), ri, ro, k, 4, cs);
            if let Some(buffer) = fit_lab {
                let size = buffer.size();
                self.pool.recycle(buffer, size, IMAGE);
            }
            scaled
        };
        times.push((Stage::Finalscale, self.last_twin_time));
        let scaled = NativeDisplay { buf: scaled?, width: ro.width as u32, height: ro.height as u32, lab };
        if !native.linear_output {
            if let Err(error) = self.finish_native_display(&scaled, &native.options.gamma, &mut times) {
                let size = scaled.buf.size();
                self.pool.recycle(scaled.buf, size, IMAGE);
                return Err(error);
            }
        }
        if let Some(old) = self.native_scaled.replace(scaled) {
            let size = old.buf.size();
            self.pool.recycle(old.buf, size, IMAGE);
        }
        if native.linear_output {
            if let Some(display) = self.native_display.take() {
                let size = display.buf.size();
                self.pool.recycle(display.buf, size, IMAGE);
            }
        }
        // Keep the tail ping resident so the next later-stage edit can resume
        // from the graph output without rebuilding ColorIn.
        self.native_suffix_ready = !take_packed_ping;
        let first = if native.raw.is_some() && native.ai_denoised.is_none() {
            Stage::RawPrepare
        } else {
            Stage::Demosaic
        };
        let stages = Stage::NATIVE_ALL
            .into_iter()
            .filter(|s| *s >= first && *s <= if native.linear_output { Stage::Finalscale } else { Stage::Gamma })
            .flat_map(|stage| {
                let denoise = (stage == Stage::Demosaic && native.denoiseprofile.is_some())
                    .then_some(Stage::DenoiseProfile);
                let rotate = (stage == Stage::Demosaic && native.rotatepixels.is_some())
                    .then_some(Stage::RotatePixels);
                std::iter::once(stage).chain(denoise).chain(rotate)
            })
            .collect();
        Ok(self.native_report(stages, started, times))
    }

    /// A newer edit can end a render here. The pool has to get the plane back:
    /// a plane that is only dropped stays in its count, and after some of them
    /// the pool believes the card is full and gives up every reusable plane.
    fn unless_superseded(&mut self, plane: wgpu::Buffer) -> Result<wgpu::Buffer, GpuError> {
        match crate::cancel::check_gpu() {
            Ok(()) => Ok(plane),
            Err(error) => {
                let bytes = plane.size();
                self.pool.recycle(plane, bytes, IMAGE);
                Err(error)
            }
        }
    }

    fn camera_before_exposure(
        &mut self,
        native: &NativeInput,
        demosaic_roi: Option<Roi>,
        times: &mut Vec<(Stage, Duration)>,
    ) -> Result<(wgpu::Buffer, u32, u32, f32), GpuError> {
        // Only interactive histories have a second restart point. The original
        // camera remains valid across strength edits. All subsequent edits read
        // the filtered plane, using the same work copy as an ordinary replay.
        let keep = self.resident_display
            && native.denoiseprofile.is_some()
            && native.demosaic_key.is_some()
            && self.native_camera_key != 0;
        let crop = native.denoiseprofile.as_ref().and_then(|s| s.crop);
        // The prepared planes stand for every stage up to and including the lens.
        if let Some(settings) = native.fringes {
            let held = self.grouped_camera.as_mut()
                .filter(|c| self.native_camera_key != 0 && !c.after_haze && c.key == self.native_camera_key
                    && c.mosaic == native.mosaic && c.roi == demosaic_roi)
                .and_then(|c| Some((c.fringes.take()?, c.scale)));
            if let Some((held, scale)) = held {
                let out = self.cached_fringes(&held, settings);
                if out.is_some() {
                    self.grouped_camera.as_mut().unwrap().fringes = Some(held);
                } else {
                    self.drop_fringes(Some(held));
                }
                if let Some((pixels, w, h)) = out { return Ok((self.camera_haze(native, pixels, [w, h], scale), w, h, scale)); }
            }
        }
        let hit = self
            .grouped_camera
            .as_ref()
            .filter(|c| {
                keep && !c.after_haze
                    && c.key == self.native_camera_key
                    && c.mosaic == native.mosaic
                    && c.roi == demosaic_roi
            })
            .and_then(|c| {
                let [w, h] = crop.map_or([c.width, c.height], |r| [r[2], r[3]]);
                Some((c.denoised.clone()?, w, h, c.scale))
            });
        let (rgba, w, h, scale) = if let Some((pixels, w, h, scale)) = hit {
            (self.copy_grouped_camera(&pixels), w, h, scale)
        } else {
            let (rgba, w, h, scale) = self.native_camera_replay(native, demosaic_roi, times)?;
            let rgba = self.unless_superseded(rgba)?;
            self.trace_native_stage("demosaic", &rgba, [w, h, w, 4])?;
            let planes = self.grouped_camera.as_mut().and_then(|slot| slot.fringes.take());
            self.drop_fringes(planes);
            if let Some(slot) = self.grouped_camera.as_mut() {
                if let Some(old) = slot.denoised.take() {
                    let bytes = old.size();
                    self.pool.recycle(old, bytes, IMAGE);
                }
                if slot.key != self.native_camera_key {
                    slot.key = self.native_camera_key;
                    slot.last_haze = None;
                    self.release_ambient();
                }
            }
            let pixels = self.run_native_denoiseprofile(rgba, native, [w, h], scale, times)?;
            let (pixels, w, h) = if let Some([x, y, cw, ch]) = crop {
                if x + cw > w || y + ch > h {
                    return Err(GpuError::Message("invalid Noise crop".into()));
                }
                let part = self.geometry_buffer(&pixels, [w, h, cw, ch, 4, 0, x, y], w, cw)?;
                let bytes = pixels.size();
                self.pool.recycle(pixels, bytes, IMAGE);
                (part, cw, ch)
            } else {
                (pixels, w, h)
            };
            if keep {
                let saved = self.copy_grouped_camera(&pixels);
                self.grouped_camera.as_mut().expect("keyed camera").denoised = Some(saved);
            }
            (pixels, w, h, scale)
        };
        let rgba = self.unless_superseded(rgba)?;
        // The uncorrected detail path already consumed the camera ROI.
        // A lens replay would restore the larger demosaic dimensions here.
        if crop.is_some() {
            return Ok((rgba, w, h, scale));
        }
        let (rgba, w, h) = if let Some((data, filter)) = native.rotatepixels {
            let (ri, ro) = native.rotate_plan.unwrap_or_else(|| {
                let ri = Roi::new(0, 0, w as i32, h as i32, scale);
                let [ow, oh] = native.pre_lens_dimensions().map(|n| (n as f32 * scale) as i32);
                (ri, Roi::new(0, 0, ow, oh, scale))
            });
            let rotated = self.rotatepixels_buffer(&rgba, data, ri, ro, 1.0, filter);
            let size = rgba.size();
            self.pool.recycle(rgba, size, IMAGE);
            times.push((Stage::RotatePixels, self.last_twin_time));
            (rotated?, ro.width as u32, ro.height as u32)
        } else {
            (rgba, w, h)
        };
        let input_roi = if native.rotatepixels.is_some() {
            native.rotate_plan.map(|(_, output)| output).unwrap_or(Roi::new(0, 0, w as i32, h as i32, scale))
        } else {
            demosaic_roi.unwrap_or(Roi::new(0, 0, w as i32, h as i32, scale))
        };
        let output_roi = if native.rotatepixels.is_some() {
            input_roi
        } else {
            native.bayer_export_fit.unwrap_or(input_roi)
        };
        let rgba = self.unless_superseded(rgba)?;
        let rgba = self.run_native_lens(rgba, native, input_roi, output_roi, times)?;
        let rgba = self.unless_superseded(rgba)?;
        let [w, h] = [output_roi.width as u32, output_roi.height as u32];
        let (rgba, w, h) = if let Some(settings) = native.fringes {
            let keep = self.native_camera_key != 0 && self.grouped_camera.is_some();
            let (out, held) = self.run_fringes(rgba, [w, h], scale, settings, keep)?;
            if let Some(slot) = self.grouped_camera.as_mut() {
                let old = std::mem::replace(&mut slot.fringes, held);
                self.drop_fringes(old);
            }
            self.trace_native_stage("cacorrectrgb", &out.0, [out.1, out.2, out.1, 4])?;
            out
        } else {
            (rgba, w, h)
        };
        Ok((self.camera_haze(native, rgba, [w, h], scale), w, h, scale))
    }

    fn camera_haze(&mut self, native: &NativeInput, rgba: wgpu::Buffer, extent: [u32; 2], scale: f32) -> wgpu::Buffer {
        self.overlay_repairs(&rgba, extent);
        let Some(params) = native.haze else { return rgba; };
        self.haze_runs += 1;
        // Tile selection and the final cut both precede flip. Other stages
        // (Structure, effects and publication) use the display rectangle.
        let display = self.haze_window;
        self.haze_window = display.map(|r| Self::haze_sensor_rect(native.options.orientation, extent, r));
        // Promotion on the second identical request writes a full plane.
        // The first cut's scratch must not crowd out that plane.
        if display.is_some() && native.options.orientation != 0
            && self.grouped_camera.as_ref().is_some_and(|c| c.last_haze == Some(params) && !c.after_haze)
            && self.pool.idle_bytes() > rgba.size() / 2
        {
            self.pool.drop_idle();
        }
        let result = self.native_haze(rgba, extent, params, scale);
        self.haze_window = display;
        result
    }

    fn haze_sensor_rect(o: i32, [w, h]: [u32; 2], [x, y, width, height]: [u32; 4]) -> [u32; 4] {
        let (fw, fh) = if o & 4 != 0 { (h, w) } else { (w, h) };
        let roi = lx_op_flip::modify_roi_in(o, fw as i32, fh as i32,
            &lx_op_flip::Roi::new(x as i32, y as i32, width as i32, height as i32));
        [roi.x as u32, roi.y as u32, roi.width as u32, roi.height as u32]
    }

    fn camera_for_exposure(
        &mut self, native: &NativeInput, roi: Option<Roi>, times: &mut Vec<(Stage, Duration)>,
    ) -> Result<(wgpu::Buffer, u32, u32, f32), GpuError> {
        let Some(params) = native.haze.filter(|_| self.resident_display && self.native_camera_key != 0)
        else { return self.camera_before_exposure(native, roi, times); };
        // At the first turned unity frame the previous zoom can still
        // protect several sensor planes. Retire those before allocating
        // the complete Dehaze input, never on a warm camera hit.
        if self.haze_window.is_some() && native.options.orientation != 0
            && !self.grouped_camera.as_ref().is_some_and(|c| c.key == self.native_camera_key
                && c.roi == roi && c.mosaic == native.mosaic)
            && self.pool.idle_bytes() > u64::from(native.width) * u64::from(native.height) * 16
        {
            self.pool.drop_idle();
        }
        // The filtered picture and its ambient light belong to one correction.
        if self.grouped_camera.as_ref().is_some_and(|c| c.haze_fringes != native.fringes) {
            self.release_ambient();
            self.grouped_camera.as_mut().unwrap().last_haze = None;
        }
        let hit = self.grouped_camera.as_ref().filter(|c| c.after_haze && c.last_haze == Some(params)
            && c.key == self.native_camera_key && c.roi == roi && c.mosaic == native.mosaic);
        let (pixels, w, h, scale, retained) = if let Some(c) = hit {
            (c.pixels.clone(), c.width, c.height, c.scale, true)
        } else {
            let (pixels, w, h, scale) = self.camera_before_exposure(native, roi, times)?;
            // Keep the demosaic during a strength drag. On the first repeat,
            // trade it for the filtered picture before allocating any tail work.
            let slot = self.grouped_camera.as_mut().expect("keyed camera");
            slot.haze_fringes = native.fringes;
            let promote = slot.last_haze.replace(params) == Some(params);
            if promote {
                let old = std::mem::replace(&mut slot.pixels, pixels.clone());
                slot.after_haze = true;
                let planes = slot.fringes.take();
                if let Some(noise) = slot.denoised.take() {
                    let bytes = noise.size();
                    self.pool.recycle(noise, bytes, IMAGE);
                }
                slot.width = w;
                slot.height = h;
                let bytes = old.size();
                self.pool.recycle(old, bytes, IMAGE);
                self.drop_fringes(planes);
                self.release_ambient();
            }
            (pixels, w, h, scale, promote)
        };
        if let Some(rect) = self.haze_window {
            let [x, y, width, height] = Self::haze_sensor_rect(native.options.orientation, [w, h], rect);
            if x.saturating_add(width) > w || y.saturating_add(height) > h
                || native.options.crop.is_some() {
                return Err(GpuError::Message("invalid Dehaze window".into()));
            }
            let part = self.geometry_buffer(&pixels, [w, h, width, height, 4, 0, x, y], w, width)?;
            if !retained {
                let bytes = pixels.size();
                self.pool.recycle(pixels, bytes, IMAGE);
            }
            return Ok((part, width, height, scale));
        }
        let work = if retained { self.copy_grouped_camera(&pixels) } else { pixels };
        Ok((work, w, h, scale))
    }

    fn run_native_prefix(
        &mut self,
        native: &NativeInput,
        demosaic_roi: Option<Roi>,
        times: &mut Vec<(Stage, Duration)>,
    ) -> Result<(u32, u32, f32), GpuError> {
        crate::cancel::check_gpu()?;
        // Ashift reads its source without modifying it. A replay with no
        // intervening operation can bind the retained plane directly.
        let retained=self.grouped_camera.as_ref().filter(|c| {
            self.repairs.is_none() && native.ashift.is_some() && native.denoiseprofile.is_none() && native.haze.is_none() && native.fringes.is_none()
                && native.rotatepixels.is_none() && !native.lens.as_ref().is_some_and(|l|l.enabled)
                && !c.after_haze && self.native_camera_key!=0 && c.key==self.native_camera_key
                && c.mosaic==native.mosaic && c.roi==demosaic_roi
        });
        let borrowed=retained.is_some();
        let (rgba,w,h,scale)=if let Some(c)=retained {
            (c.pixels.clone(),c.width,c.height,c.scale)
        } else { self.camera_for_exposure(native, demosaic_roi, times)? };
        let scale=native.ashift.map_or(scale,|(_,_,out)|out.scale);
        let (rgba,w,h) = if let Some((warp,input,out)) = native.ashift {
            let shifted = self.ashift_buffer(&rgba, warp, input, out);
            let size = rgba.size();
            if !borrowed { self.pool.recycle(rgba, size, IMAGE); }
            times.push((Stage::Flip, self.last_twin_time));
            (shifted?,out.width as u32,out.height as u32)
        } else { (rgba,w,h) };
        let o = native.options.orientation;
        let (fw, fh) = if o & 4 != 0 { (h, w) } else { (w, h) };
        if let Some(layers) = &self.native_exposure_layers {
            layers.check_registration(fw, fh, scale)?;
        }
        let stride = super::super::layout::row_stride(fw);
        let oriented = if o == 0 && w == stride {
            rgba
        } else {
            let flipped = self.geometry_buffer(&rgba, [w, h, fw, fh, 4, o as u32, 0, 0], w, stride);
            let size = rgba.size();
            self.pool.recycle(rgba, size, IMAGE);
            times.push((Stage::Flip, self.last_twin_time));
            flipped?
        };
        self.replace_graph_source(oriented, fw, fh)?;
        self.prepare_cmte(&[Stage::Exposure, Stage::ToneEqual])?;
        let prefix_stages: &[Stage] = if let Some(history) = &native.exposure_history {
            use crate::masks::MaskGeometry;
            let start = Instant::now();
            let mut geometry = Vec::new();
            let image_size = if let Some(raw) = &native.raw {
                let [left, top, ..] = raw.crop;
                geometry.push(("rawprepare", MaskGeometry::RawPrepare { left, top }));
                raw.sensor_dimensions
            } else if let Some((_, dimensions, [left, top])) = native.corrected {
                geometry.push(("rawprepare", MaskGeometry::RawPrepare { left, top }));
                dimensions
            } else {
                [native.width, native.height]
            };
            if let Some((data, _)) = native.rotatepixels {
                geometry.push(("rotatepixels", MaskGeometry::RotatePixels {
                    data, buffer_scale: 1.0, input_scale: 1.0,
                }));
            }
            let dimensions = native.pre_lens_dimensions();
            if let Some(lens) = native.lens.as_ref().filter(|lens| lens.enabled) {
                geometry.push(("lens", lens.mask_geometry(dimensions)));
            }
            let dimensions = if let Some((warp,_,_)) = native.ashift {
                geometry.push(("ashift", MaskGeometry::Ashift(warp)));
                [warp.output().width,warp.output().height]
            } else { dimensions };
            geometry.push(("flip", MaskGeometry::Flip { orientation: o, buffer_dimensions: dimensions }));
            history.render(self, image_size, scale, geometry)?;
            times.push((Stage::Exposure, start.elapsed()));
            &[Stage::ToneEqual]
        } else {
            &[Stage::Exposure, Stage::ToneEqual]
        };
        let (_, prefix) = self.submit(prefix_stages, prefix_stages)?;
        times.extend(prefix);
        self.finish_cmte();
        let images = self.images.as_ref().expect("native frame");
        self.trace_native_stage("exposure", &images.exposure, [fw, fh, stride, 4])?;
        if let Some(tone) = &images.tone {
            self.trace_native_stage("toneequal", tone, [fw, fh, stride, 4])?;
        }
        let crop = native.options.crop.map_or(
            lx_op_crop::Roi::new(0, 0, fw as i32, fh as i32),
            |crop| {
                if scale == 1.0 {
                    return crop;
                }
                let scaled = |n: i32| (n as f32 * scale) as i32;
                let (x, y) = (scaled(crop.x), scaled(crop.y));
                let width = scaled(crop.x.saturating_add(crop.width)) - x;
                let height = scaled(crop.y.saturating_add(crop.height)) - y;
                lx_op_crop::Roi::new(x, y, width, height)
            },
        );
        if crop.width <= 0 || crop.height <= 0 {
            return Err(GpuError::Message("empty native crop".into()));
        }
        let (cw, ch) = (crop.width as u32, crop.height as u32);
        let (dx, dy) = if cw == fw && ch == fh {
            (0, 0)
        } else {
            (crop.x, crop.y)
        };
        let cs = super::super::layout::row_stride(cw);
        if [cw, ch] != [fw, fh] || self.images.as_ref().unwrap().tone.is_some() {
            let exposed = self.colorin_source();
            let cropped = self.geometry_buffer(
                &exposed,
                [fw, fh, cw, ch, 4, 0, dx as u32, dy as u32],
                stride,
                cs,
            )?;
            times.push((Stage::Crop, self.last_twin_time));
            drop(exposed);
            self.replace_graph_source(cropped, cw, ch)?;
            if let Some(tone) = self.images.as_mut().unwrap().tone.take() {
                let size = tone.size();
                self.pool.recycle(tone, size, IMAGE);
            }
            self.restore_native_exposure_queued();
        }
        self.store_native_prefix(cw, ch, scale);
        Ok((cw, ch, scale))
    }

    fn restore_native_prefix(&mut self) -> Result<(u32, u32, f32), GpuError> {
        let (width, height, scale, buf) = {
            let prefix = self.native_prefix.as_ref().expect("native prefix cache");
            (prefix.width, prefix.height, prefix.scale, prefix.buf.clone())
        };
        let work = self.copy_grouped_camera(&buf);
        self.replace_graph_source(work, width, height)?;
        if let Some(tone) = self.images.as_mut().unwrap().tone.take() {
            let size = tone.size();
            self.pool.recycle(tone, size, IMAGE);
        }
        self.restore_native_exposure_queued();
        Ok((width, height, scale))
    }

    fn store_native_prefix(&mut self, width: u32, height: u32, scale: f32) {
        if self.native_prefix_key == 0 {
            return;
        }
        let source = self.colorin_source();
        let buf = self.copy_grouped_camera(&source);
        if let Some(stale) = self.native_prefix.take() {
            let bytes = stale.buf.size();
            self.pool.recycle(stale.buf, bytes, IMAGE);
        }
        self.native_prefix = Some(NativePrefix {
            key: self.native_prefix_key,
            buf,
            width,
            height,
            scale,
        });
    }

    fn native_camera_replay(
        &mut self,
        native: &NativeInput,
        roi: Option<Roi>,
        times: &mut Vec<(Stage, Duration)>,
    ) -> Result<(wgpu::Buffer, u32, u32, f32), GpuError> {
        let stages = native.grouped_camera_key.clone();
        let keyed = self.native_camera_key != 0 || stages.is_some();
        if !keyed {
            self.native_camera_renders += 1;
            return self.native_camera_input(native, roi, times);
        }
        if let Some(cache) = &self.grouped_camera {
            let key_hit = self.native_camera_key != 0 && (cache.key == self.native_camera_key
                || (native.demosaic_key.is_some() && cache.demosaic_key == native.demosaic_key));
            let stage_hit = stages.as_ref().is_some_and(|stages| cache.stages.as_ref() == Some(stages));
            if !cache.after_haze && cache.mosaic == native.mosaic && cache.roi == roi && (key_hit || (self.native_camera_key == 0 && stage_hit)) {
                let (pixels, w, h, scale) = (cache.pixels.clone(), cache.width, cache.height, cache.scale);
                let work = self.copy_grouped_camera(&pixels);
                return Ok((work, w, h, scale));
            }
        }
        self.release_ambient();
        if let Some(mut stale) = self.grouped_camera.take() {
            self.drop_fringes(stale.fringes.take());
            if let Some(buf)=stale.denoised {
                let bytes=buf.size();
                self.pool.recycle(buf,bytes,IMAGE);
            }
            let bytes = stale.pixels.size();
            self.pool.recycle(stale.pixels, bytes, IMAGE);
        }
        self.native_camera_renders += 1;
        let (image, width, height, scale) = self.native_camera_input(native, roi, times)?;
        if self.images.is_none() {
            // First picture: neither the copy below nor any later stage uses
            // the planes of the full-size demosaic.
            self.pool.drop_idle();
        }
        // A full sensor scratch plane may be several times larger than
        // this ROI. Do not retain it and copy its unused suffix each step.
        let pixels = self.pooled("retained camera RGB", image.size());
        self.copy_buffer(&image,&pixels);
        self.grouped_camera = Some(GroupedCamera {
            last_haze: None,
            ambient: None,
            after_haze: false,
            haze_fringes: None,
            fringes: None,
            demosaic_key: native.demosaic_key,
            denoised: None,
            noise_sums: None,
            mosaic: native.mosaic.clone(),
            key: self.native_camera_key,
            stages,
            roi,
            pixels,
            width,
            height,
            scale,
        });
        Ok((image, width, height, scale))
    }

    fn copy_grouped_camera(&mut self, source: &wgpu::Buffer) -> wgpu::Buffer {
        let size = source.size();
        let dest = self.pooled_at_least("resident grouped Fit camera RGB", size);
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(source, 0, &dest, 0, size);
        self.core.queue.submit([encoder.finish()]);
        dest
    }

    fn copy_buffer(&self, source: &wgpu::Buffer, dest: &wgpu::Buffer) {
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(source, 0, dest, 0, source.size());
        self.core.queue.submit([encoder.finish()]);
    }

    pub(super) fn store_native_pre_tail(&mut self) {
        if self.native_prefix_key == 0 && self.native_camera_key != 0 { return; }
        let Some(source) = self.images.as_ref().map(|images| images.exposure.clone()) else {
            return;
        };
        let size = source.size();
        if self
            .native_pre_tail
            .as_ref()
            .is_none_or(|held| held.size() != size)
        {
            if let Some(old) = self.native_pre_tail.take() {
                let bytes = old.size();
                self.pool.recycle(old, bytes, IMAGE);
            }
            self.native_pre_tail = Some(self.pooled("native pre-tail", size));
        }
        let dest = self.native_pre_tail.as_ref().expect("native pre-tail").clone();
        self.copy_buffer(&source, &dest);
    }

    fn restore_native_pre_tail(&mut self) -> Result<(), GpuError> {
        let source = self
            .native_pre_tail
            .clone()
            .ok_or_else(|| GpuError::Message("native pre-tail checkpoint is missing".into()))?;
        let dest = self
            .images
            .as_ref()
            .ok_or_else(|| GpuError::Message("upload a working image before running".into()))?
            .exposure
            .clone();
        if source.size() != dest.size() {
            return Err(GpuError::Message("native pre-tail size changed".into()));
        }
        self.copy_buffer(&source, &dest);
        Ok(())
    }

    pub(crate) fn attach_ai_camera(&mut self, ai: Option<lx_history::AiCamera>) {
        if let Some(native) = self.native.as_mut() { native.ai_camera = ai; }
    }

    fn recycle_ai_inputs(&mut self, slot: usize) {
        if let Some(old) = self.ai_inputs[slot].take() {
            for plane in old.planes {
                let bytes = plane.size();
                self.pool.recycle(plane, bytes, IMAGE);
            }
        }
    }

    pub fn clear_ai_inputs(&mut self) {
        self.recycle_ai_inputs(0);
        self.recycle_ai_inputs(1);
    }

    fn blend_ai_region(&mut self, ai: &lx_history::AiCamera, roi: lx_op_demosaic_rcd::Roi)
        -> Result<wgpu::Buffer, GpuError> {
        let filter = Interpolator::FRESH_CONFIG;
        let (w,h) = (roi.width as u32, roi.height as u32);
        let key = (ai.pair.key, [roi.x as u32,roi.y as u32,w,h,roi.scale.to_bits(),filter as u32]);
        let slot = usize::from(roi.scale == 1.);
        let bytes = roi.samples() as u64 * 16;
        if self.ai_inputs[slot].as_ref().is_none_or(|v| v.key != key) {
            self.recycle_ai_inputs(slot);
            let inputs = crate::raw_prefix::ai_planes(ai, roi, filter).map_err(GpuError::Message)?;
            let planes = inputs.map(|pixels| {
                let buffer = self.pooled("AI camera half",bytes);
                self.core.queue.write_buffer(&buffer,0,bytemuck::cast_slice(pixels.as_slice()));
                buffer
            });
            self.ai_inputs[slot] = Some(AiInputs { key, planes });
        }
        let out = self.pooled("AI camera region",bytes);
        let [plain,model] = &self.ai_inputs[slot].as_ref().unwrap().planes;
        let [s,c] = ai.amounts.map(|v| (f32::from(v.min(10000))/10000.).to_bits());
        self.core.queue.write_buffer(&self.ai_params,0,bytemuck::cast_slice(&[w,h,s,c]));
        let group = bind_n(&self.core.device, &self.ai_blend.layout, &[plain,model,&out,&self.ai_params]);
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        self.record(&mut encoder,&self.ai_blend.pipeline,&group,w.div_ceil(16),h.div_ceil(16),None,None);
        self.core.queue.submit([encoder.finish()]);
        Ok(out)
    }

    fn sensor_roi(native: &NativeInput, out:Roi) -> Roi {
        if native.ashift.is_none() || native.xtrans.is_some() || out.scale >= 1. {
            return bayer_input_roi(out);
        }
        let mut roi=lx_op_demosaic_rcd::Roi::new(out.x.into(),out.y.into(),out.width.into(),out.height.into());
        roi.scale=out.scale;
        let input=crate::raw_prefix::fit_sensor_roi(roi,[native.width,native.height],true);
        Roi::new(input.x as i32,input.y as i32,input.width as i32,input.height as i32,1.)
    }

    fn native_camera_input(
        &mut self,
        native: &NativeInput,
        demosaic_roi: Option<Roi>,
        times: &mut Vec<(Stage, Duration)>,
    ) -> Result<(wgpu::Buffer, u32, u32, f32), GpuError> {
        if let Some(ai) = &native.ai_camera {
            let r = demosaic_roi.unwrap_or(Roi::new(0, 0, native.width as i32, native.height as i32, 1.));
            let mut roi = lx_op_demosaic_rcd::Roi::new(r.x.into(), r.y.into(), r.width.into(), r.height.into());
            roi.scale = r.scale;
            // Cap residency per view. Large unbanded exports retain the single-plane route.
            if roi.scale <= 1. && roi.samples() <= 10_000_000
                && roi.samples() as u64 * 16 <= self.core.device.limits().max_storage_buffer_binding_size as u64 {
                let work = self.blend_ai_region(ai, roi)?;
                return Ok((work, r.width as u32, r.height as u32, r.scale));
            }
            let camera = crate::raw_prefix::ai_camera(ai, roi, lx_op_finalscale::Interpolator::FRESH_CONFIG)
                .map_err(GpuError::Message)?;
            let bytes = bytemuck::cast_slice(camera.pixels.as_slice());
            let work = self.pooled("AI camera region", bytes.len() as u64);
            self.core.queue.write_buffer(&work, 0, bytes);
            return Ok((work, r.width as u32, r.height as u32, r.scale));
        }
        if let Some(ai) = &native.ai_denoised {
            // Downstream stages take ownership of their input and recycle it.
            // Keep the inference result for replays of this RAW source.
            let size = ai.size();
            let work = self.pooled("native AI denoise replay", size);
            let mut encoder = self.core.device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(ai, 0, &work, 0, size);
            self.core.queue.submit([encoder.finish()]);
            return Ok((work, native.width, native.height, 1.0));
        }
        let (iw, ih) = (native.width, native.height);
        let prepared = if let Some(raw) = &native.raw {
            let roi = demosaic_roi.map_or(Roi::new(0, 0, iw as i32, ih as i32, 1.0), |out| Self::sensor_roi(native,out));
            if roi.x < 0 || roi.y < 0 || roi.width <= 0 || roi.height <= 0
                || roi.x + roi.width > iw as i32 || roi.y + roi.height > ih as i32
            {
                return Err(GpuError::Message("invalid native demosaic input ROI".into()));
            }
            // Opposed computes global statistics. Keep its full mosaic once,
            // then crop at the RCD input, including for a nonzero detail origin.
            if let Some(key) = self.sensor_key {
                if let Some((_, pixels)) = &self.recovered_sensor {
                    Some(pixels.clone())
                } else {
                    let full = Roi::new(0, 0, iw as i32, ih as i32, 1.0);
                    let (buf, prefix) = self.native_raw_prefix(&native.mosaic, raw, native.filters, full)?;
                    times.extend(prefix);
                    if self.images.is_none() {
                        // First picture: the highlight scratch is larger than
                        // everything the demosaic and the resampling create.
                        self.pool.drop_idle();
                    }
                    self.recovered_sensor = Some((key, buf.clone()));
                    Some(buf)
                }
            } else {
                let (buf, prefix) = self.native_raw_prefix(&native.mosaic, raw, native.filters, roi)?;
                times.extend(prefix);
                Some(buf)
            }
        } else {
            None
        };
        let input = prepared.as_ref().unwrap_or(&native.mosaic);
        let repaired = self.hot_pixels.map(|(threshold,permissive)|
            self.hot_pixel_buffer(input,iw,ih,native.xtrans.as_ref().map(|(cfa,_)|cfa),threshold,permissive));
        let input = repaired.as_ref().unwrap_or(input);
        let rgba = match (&native.xtrans, native.bayer_preview) {
            (Some((_, mode)), _) if demosaic_roi.is_some() => {
                self.native_xtrans_export_buffer(input, native, demosaic_roi.unwrap(), *mode)
            }
            (Some((cfa, mode)), _) => {
                let demosaiced = self.xtrans_buffer(input, iw, ih, cfa, *mode)?;
                Ok((demosaiced, iw, ih, 1.0))
            }
            (None, _) if demosaic_roi.is_some() => {
                self.native_bayer_export_buffer(input, native, demosaic_roi.unwrap())
            }
            (None, Some(preview)) => self.native_bayer_preview_buffer(input, native, preview),
            (None, None) => self.bayer_buffer(
                input, iw, ih, native.filters, native.bayer_scaler(native.bayer_mode), native.bayer_mode,
                native.ppg_threshold, native.lmmse_refine, native.bayer_dual,
            ).map(|buf| (buf, iw, ih, 1.0)),
        };
        if let Some(buf) = repaired {
            let size=buf.size();
            self.pool.recycle(buf,size,IMAGE);
        }
        if self.sensor_key.is_none() && let Some(buf) = prepared {
            let size = buf.size();
            self.pool.recycle(buf, size, IMAGE);
        }
        let (rgba, w, h, scale) = rgba?;
        times.push((Stage::Demosaic, self.last_twin_time));
        Ok((rgba, w, h, scale))
    }

    fn native_xtrans_export_buffer(
        &mut self,
        input: &wgpu::Buffer,
        native: &NativeInput,
        output_roi: Roi,
        mode: XTransMode,
    ) -> Result<(wgpu::Buffer, u32, u32, f32), GpuError> {
        let (cfa, _) = native.xtrans.ok_or_else(|| GpuError::Message("X-Trans CFA is missing".into()))?;
        let input_roi = bayer_input_roi(output_roi);
        let [w, h] = [input_roi.width as u32, input_roi.height as u32];
        let ow = output_roi.width as u32;
        let oh = output_roi.height as u32;
        let (x, y) = if native.raw.is_some() && self.sensor_key.is_none() {
            (0, 0)
        } else {
            (input_roi.x, input_roi.y)
        };
        let crop = if [w, h] == [native.width, native.height] && (x, y) == (0, 0) {
            None
        } else {
            Some(self.geometry_buffer(
                input, [native.width, native.height, w, h, 1, 0, x as u32, y as u32], native.width, w,
            )?)
        };
        let mut elapsed = crop.as_ref().map_or(Duration::ZERO, |_| self.last_twin_time);
        let mut phased = cfa;
        let flat = lx_op_rawprepare::shifted_xtrans(
            &{
                let mut bytes = [0u8; 36];
                for (i, value) in cfa.iter().flatten().enumerate() {
                    bytes[i] = *value;
                }
                bytes
            },
            input_roi.x.max(0) as usize,
            input_roi.y.max(0) as usize,
        );
        phased.as_flattened_mut().copy_from_slice(&flat);
        self.demosaic_is_scratch = [w, h] != [ow, oh] || output_roi.scale != 1.0;
        let demosaiced = self.xtrans_buffer(crop.as_ref().unwrap_or(input), w, h, &phased, mode);
        self.demosaic_is_scratch = false;
        if let Some(crop) = crop {
            let bytes = crop.size();
            self.pool.recycle(crop, bytes, IMAGE);
        }
        let demosaiced = demosaiced?;
        elapsed += self.last_twin_time;

        if [w, h] == [ow, oh] && output_roi.scale == 1.0 {
            self.last_twin_time = elapsed;
            return Ok((demosaiced, ow, oh, output_roi.scale));
        }
        let resample_input = Roi::new(0, 0, input_roi.width, input_roi.height, 1.0);
        let resample_output = Roi::new(0, 0, output_roi.width, output_roi.height, output_roi.scale);
        let out = self.finalscale_buffer(
            &demosaiced, resample_input, resample_output, Interpolator::FRESH_CONFIG, 4, w,
        );
        let bytes = demosaiced.size();
        self.pool.recycle(demosaiced, bytes, IMAGE);
        self.last_twin_time += elapsed;
        Ok((out?, ow, oh, output_roi.scale))
    }

    fn native_bayer_export_buffer(
        &mut self,
        input: &wgpu::Buffer,
        native: &NativeInput,
        output_roi: Roi,
    ) -> Result<(wgpu::Buffer, u32, u32, f32), GpuError> {
        let mut input_roi = Self::sensor_roi(native,output_roi);
        // Match camera_rgb_roi's RCD phase before trimming the visible area.
        let mut trim = [0, 0];
        if let Some(whole) = native.corrected_window && output_roi.scale == 1.0
            && input_roi.x == output_roi.x && input_roi.y == output_roi.y
            && input_roi.width == output_roi.width && input_roi.height == output_roi.height
        {
            // Tiles start and end with the complete crop.
            let axis = |at: i32, n: i32, origin: i32, extent: i32| {
                let (first, n) = crate::raw_prefix::rcd_cover((at - origin).into(), n.into(), extent as u32);
                (origin + first as i32, n as i32)
            };
            let (left, width) = axis(input_roi.x, input_roi.width, whole.x, whole.width);
            let (top, height) = axis(input_roi.y, input_roi.height, whole.y, whole.height);
            trim = [input_roi.x - left, input_roi.y - top];
            input_roi = Roi::new(left, top, width, height, 1.);
        }
        let [w, h] = [input_roi.width as u32, input_roi.height as u32];
        let ow = output_roi.width as u32;
        let oh = output_roi.height as u32;
        let (x, y) = if native.raw.is_some() && self.sensor_key.is_none() { (0, 0) } else { (input_roi.x, input_roi.y) };
        let filters = if native.raw.is_some() || native.corrected.is_some() {
            lx_op_rawprepare::shifted_filters(
                native.filters,
                input_roi.x.max(0) as usize,
                input_roi.y.max(0) as usize,
            )
        } else {
            native.filters
        };
        if output_roi.scale < 1.0 && u64::from(w) * u64::from(h) * 16 > self.demosaic_plane_limit {
            let out = self.native_bayer_fit_in_bands(input, native, [x as u32, y as u32, w, h], filters, output_roi)?;
            return Ok((out, ow, oh, output_roi.scale));
        }
        let keep = native.ashift.is_some() && self.resident_display && self.sensor_key.is_some()
            && self.native_camera_key != 0 && output_roi.scale < 1. && input_roi.x==0 && input_roi.y==0
            && [w,h]==[native.width,native.height];
        if keep && let Some((_,pixels))=self.warp_sensor.as_ref().filter(|(key,_)|*key==self.native_camera_key) {
            let src=pixels.clone();
            let dest=Roi::new(0,0,output_roi.width,output_roi.height,output_roi.scale);
            let out=self.finalscale_buffer(&src,input_roi,dest,Interpolator::FRESH_CONFIG,4,w)?;
            return Ok((out,ow,oh,output_roi.scale));
        }
        self.drop_warp_sensor();
        let crop = if [w, h] == [native.width, native.height] && (x, y) == (0, 0) {
            None
        } else {
            Some(self.geometry_buffer(
                input, [native.width, native.height, w, h, 1, 0, x as u32, y as u32], native.width, w,
            )?)
        };
        let mut elapsed = crop.as_ref().map_or(Duration::ZERO, |_| self.last_twin_time);
        self.demosaic_is_scratch = [w, h] != [ow, oh] || output_roi.scale != 1.0;
        let demosaiced = self.rcd_buffer(crop.as_ref().unwrap_or(input), w, h, filters, native.scaler);
        self.demosaic_is_scratch = false;
        if let Some(crop) = crop {
            let bytes = crop.size();
            self.pool.recycle(crop, bytes, IMAGE);
        }
        let demosaiced = demosaiced?;
        elapsed += self.last_twin_time;
        if native.corrected_window.is_some() && std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
            eprintln!("CA GPU input {w}x{h} at {x},{y} trim {trim:?}");
        }
        if native.corrected_window.is_some() && output_roi.scale == 1. && ([w,h] != [ow,oh] || trim != [0, 0]) {
            let part = self.geometry_buffer(&demosaiced,
                [w, h, ow, oh, 4, 0, trim[0] as u32, trim[1] as u32], w, ow);
            let bytes = demosaiced.size();
            self.pool.recycle(demosaiced, bytes, IMAGE);
            self.last_twin_time += elapsed;
            return Ok((part?, ow, oh, 1.0));
        }
        if [w, h] == [ow, oh] && output_roi.scale == 1.0 {
            self.last_twin_time = elapsed;
            return Ok((demosaiced, ow, oh, output_roi.scale));
        }
        if self.images.is_none() {
            // First picture: the resampling below makes its peak.
            self.pool.drop_idle();
        }
        // Demosaic uses dt_iop_clip_and_zoom_roi in an export-type pipe.
        // The output retains its absolute coordinates for lens, while
        // the resampling plan starts at the origin of its packed input.
        let resample_input = Roi::new(0, 0, input_roi.width, input_roi.height, 1.0);
        let resample_output = Roi::new(0, 0, output_roi.width, output_roi.height, output_roi.scale);
        let out = self.finalscale_buffer(
            &demosaiced, resample_input, resample_output, Interpolator::FRESH_CONFIG, 4, w,
        );
        if keep {
            self.warp_sensor=Some((self.native_camera_key,demosaiced));
        } else {
            let bytes = demosaiced.size();
            self.pool.recycle(demosaiced, bytes, IMAGE);
        }
        self.last_twin_time += elapsed;
        Ok((out?, ow, oh, output_roi.scale))
    }

    /// Demosaic and resample a photo whose camera RGB does not fit one buffer.
    /// The bands start on the RCD tile grid and only rows inside their halo are
    /// sampled, so the picture is that of the whole plane.
    fn native_bayer_fit_in_bands(
        &mut self, input: &wgpu::Buffer, native: &NativeInput, [x, y, w, h]: [u32; 4],
        filters: u32, output: Roi,
    ) -> Result<wgpu::Buffer, GpuError> {
        const HALO: u32 = 160;
        let kernel = Interpolator::FRESH_CONFIG;
        let plan = |before: u32, after: i32| lx_op_finalscale::prepare_plan(kernel, before as i32, after, 0, output.scale)
            .map_err(|e| GpuError::Message(e.to_string()))?
            .ok_or_else(|| GpuError::Message("missing Fit resampling plan".into()));
        let [horizontal, vertical] = [plan(w, output.width)?, plan(h, output.height)?];
        let (ow, oh) = (output.width as u32, output.height as usize);
        let taps = |row: usize| {
            let [length, _, index] = vertical.meta[row];
            let taps = &vertical.index[index as usize..][..vertical.lengths[length as usize] as usize];
            taps.iter().min().map_or(0, |&v| v as u32)..taps.iter().max().map_or(0, |&v| v as u32 + 1)
        };
        // Tall bands: each seam renders its halo twice.
        let height = (self.demosaic_plane_limit.min(1 << 30) / (u64::from(w) * 16)).min(u64::from(h)) as u32;
        let bytes = u64::from(ow) * oh as u64 * 16;
        let mut out = self.pooled("native banded Fit", bytes);
        let mut elapsed = Duration::ZERO;
        let mut next = 0;
        while next < oh {
            out = self.unless_superseded(out)?;
            let begin = next;
            let mut source = taps(next);
            let top = source.start.saturating_sub(HALO) / super::rcd::VALID * super::rcd::VALID;
            let rows = height.min(h - top);
            let trusted = if top + rows == h { h } else { top + rows.saturating_sub(HALO) };
            while next < oh {
                let span = taps(next);
                if span.end > trusted { break; }
                source.end = source.end.max(span.end);
                next += 1;
            }
            if next == begin {
                self.pool.recycle(out, bytes, IMAGE);
                return Err(GpuError::Message("Fit demosaic band exceeds the device limits".into()));
            }
            let mosaic = self.geometry_buffer(
                input, [native.width, native.height, w, rows, 1, 0, x, y + top], native.width, w,
            )?;
            elapsed += self.last_twin_time;
            self.demosaic_is_scratch = true;
            let rgba = self.rcd_buffer(&mosaic, w, rows, filters, native.scaler);
            self.demosaic_is_scratch = false;
            let size = mosaic.size();
            self.pool.recycle(mosaic, size, IMAGE);
            let rgba = rgba?;
            elapsed += self.last_twin_time;
            let band = self.finalscale_rows(&rgba, w, source.start - top, [&horizontal, &vertical], begin..next, source)?;
            elapsed += self.last_twin_time;
            let mut encoder = self.core.device.create_command_encoder(&Default::default());
            let row = u64::from(ow) * 16;
            encoder.copy_buffer_to_buffer(&band, 0, &out, begin as u64 * row, (next - begin) as u64 * row);
            self.core.queue.submit([encoder.finish()]);
            for buffer in [band, rgba] {
                let size = buffer.size();
                self.pool.recycle(buffer, size, IMAGE);
            }
        }
        self.last_twin_time = elapsed;
        Ok(out)
    }

    fn native_bayer_preview_buffer(
        &mut self,
        input: &wgpu::Buffer,
        native: &NativeInput,
        preview: BayerPreview,
    ) -> Result<(wgpu::Buffer, u32, u32, f32), GpuError> {
        let (w, h) = (native.width, native.height);
        let scale = preview.scale;
        let extent = |n| ((n as f32 * scale) as u32).max(1);
        let (ow, oh) = (extent(w), extent(h));
        let mode = match native.bayer_mode {
            BayerMode::RcdDual => BayerMode::Rcd,
            BayerMode::AmazeDual => BayerMode::Amaze,
            other => other,
        };
        if scale <= 0.5 && !preview.want_detail_mask {
            // Darktable's OpenCL preview dispatch uses half-size for photosite color.
            let sampling_mode = if mode == BayerMode::PhotositeColor { BayerMode::Rcd } else { mode };
            let params = self.bayer_preview_params([w, h], [ow, oh], native.filters, scale, sampling_mode)?;
            let out = self.bayer_sampling_buffer(input, params);
            return Ok((out, ow, oh, scale));
        }

        let full = self.bayer_buffer(
            input, w, h, native.filters, native.bayer_scaler(mode), mode,
            native.ppg_threshold, native.lmmse_refine, BayerDualOptions::DEFAULT,
        )?;
        if scale == 1.0 {
            return Ok((full, w, h, scale));
        }
        let elapsed = self.last_twin_time;
        let ri = Roi::new(0, 0, w as i32, h as i32, 1.0);
        let ro = Roi::new(0, 0, ow as i32, oh as i32, scale);
        let out = self.finalscale_buffer(&full, ri, ro, preview.interpolation, 4, w);
        let bytes = full.size();
        self.pool.recycle(full, bytes, IMAGE);
        self.last_twin_time += elapsed;
        Ok((out?, ow, oh, scale))
    }

    fn native_report(&self, stages: Vec<Stage>, started: Instant, mut times: Vec<(Stage, Duration)>) -> RunReport {
        let gpu_total = self.core.timestamps.then(|| times.iter().map(|(_, d)| *d).sum());
        if !self.core.timestamps {
            times.clear();
        }
        RunReport {
            stages,
            wall: started.elapsed(),
            gpu_total,
            stage_gpu: times,
        }
    }

    fn finish_native_display(&mut self, scaled: &NativeDisplay, gamma: &lx_op_gamma::Ctx,
        times: &mut Vec<(Stage, Duration)>) -> Result<(), GpuError> {
        let (w, h) = (scaled.width, scaled.height);
        // Fit keeps the scaled frame in Lab. Display encoding expects linear RGB.
        let rgb = if scaled.lab {
            let bytes = scaled.buf.size();
            let rgb = self.pooled("native display RGB", bytes);
            self.native_lab_convert(&scaled.buf, &rgb, [w, h, w], true, true);
            Some(rgb)
        } else {
            None
        };
        let encoded = self.native_colorout_buffer(rgb.as_ref().unwrap_or(&scaled.buf), w, h)?;
        if let Some(rgb) = rgb {
            let size = rgb.size();
            self.pool.recycle(rgb, size, IMAGE);
        }
        times.push((Stage::ColorOut, self.last_twin_time));
        let display = self.gamma_buffer(&encoded, w, h, w, gamma, 255, true);
        let size = encoded.size();
        self.pool.recycle(encoded, size, IMAGE);
        let display = display?;
        times.push((Stage::Gamma, self.last_twin_time));
        if let Some(old) = self.native_display.replace(NativeDisplay { buf: display, width: w, height: h, lab: false }) {
            let size = old.buf.size();
            self.pool.recycle(old.buf, size, IMAGE);
        }
        Ok(())
    }
    fn native_colorout_buffer(
        &mut self,
        src: &wgpu::Buffer,
        w: u32,
        h: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        if let Some(out) = self.native_proof_buffer(src, w, h) {
            return Ok(out);
        }
        let pipe = self.native_colorout_pipeline().clone();
        let dst = self.pooled("native colorout", u64::from(w) * u64::from(h) * 16);
        let params = param_buffer(
            &self.core.device,
            "native colorout parameters",
            std::mem::size_of::<super::DispParams>() as u64,
        );
        self.core
            .queue
            .write_buffer(&params, 0, bytemuck::bytes_of(&pack_display(w, h, w)));
        let group = bind_n(
            &self.core.device,
            &pipe.layout,
            &[src, &dst, &self.lut_buf, &params],
        );
        self.last_twin_time = self.time_encoder(|this, encoder| {
            this.record(
                encoder,
                &pipe.pipeline,
                &group,
                w.div_ceil(16),
                h.div_ceil(16),
                Some(0),
                Some(1),
            )
        });
        Ok(dst)
    }
}

fn read_packed_once(core: &super::Core, src: &wgpu::Buffer, w: u32, h: u32) -> Result<Vec<f32>, GpuError> {
    let pitch = w as usize * 4;
    let mut out = vec![0.0; pitch * h as usize];
    super::read_rows(core, &mut Vec::new(), src, 0, pitch as u64 * 4, h.into(), |at, view| {
        let src = bytemuck::cast_slice::<u8, f32>(view);
        let start = at * pitch;
        copy_rows(&mut out[start..start + src.len()], pitch, src, pitch, 0);
    })?;
    Ok(out)
}

/// Copy rows of `width` floats starting `left` floats into each source row.
/// The destination is usually fresh memory, so the pages fault in parallel.
fn copy_rows(dst: &mut [f32], width: usize, src: &[f32], pitch: usize, left: usize) {
    if dst.len() < 262144 && width == pitch {
        dst.copy_from_slice(src);
        return;
    }
    lx_par::par_bands_mut(dst, width, 4, |y, band| {
        let start = y * pitch + left;
        if width == pitch {
            band.copy_from_slice(&src[start..start + band.len()]);
        } else {
            for (dy, row) in band.chunks_exact_mut(width).enumerate() {
                let base = start + dy * pitch;
                row.copy_from_slice(&src[base..base + width]);
            }
        }
    });
}

fn bayer_input_roi(output: Roi) -> Roi {
    let mut roi = lx_op_demosaic_rcd::Roi::new(i64::from(output.x), i64::from(output.y), i64::from(output.width), i64::from(output.height));
    roi.scale = output.scale;
    let input = lx_op_demosaic_rcd::modify_roi_in(&roi);
    Roi::new(input.x as i32, input.y as i32, input.width as i32, input.height as i32, 1.0)
}

#[test]
fn ai_gpu_region_blend() {
    use lx_op_demosaic_rcd::Roi as CameraRoi;
    use std::sync::Arc;
    let mut pipe = GpuPipe::new().unwrap();
    let plane = |a| (0..521*349*3).map(|i| ((i*179+a)%1531) as f32/1024.-0.1).collect();
    let pair = Arc::new(lx_history::DenoisePair {
        key: [9;32], size: [521,349], maximum: [1.;4],
        plain: Arc::new(plane(11)), network: plane(133),
        fit: Default::default(), blends: Default::default(),
    });
    let mut fit = CameraRoi::new(0,0,251,167);
    fit.scale = 0.49;
    let mut worst = 0f32;
    for roi in [fit, CameraRoi::new(17,31,291,173), CameraRoi::new(38,33,291,173),
                CameraRoi::new(0,0,521,349), CameraRoi::new(0,124,521,33), fit] {
        let mut first = None;
        for amounts in [[10000,10000],[6750,10000],[10000,0],[0,10000],[0,0]] {
            let ai = lx_history::AiCamera { pair: pair.clone(), amounts };
            let cpu = crate::raw_prefix::ai_camera(&ai,roi,Interpolator::FRESH_CONFIG).unwrap();
            let gpu = pipe.blend_ai_region(&ai,roi).unwrap();
            let inputs = &pipe.ai_inputs[usize::from(roi.scale==1.)].as_ref().unwrap().planes;
            assert_eq!(first.get_or_insert_with(|| inputs.clone()),inputs);
            let bytes = gpu.size();
            let staging = super::readback_buffer(&pipe.core,bytes);
            super::copy_readback(&pipe.core,&gpu,&staging,bytes,|data| {
                let values: &[f32] = bytemuck::cast_slice(data);
                assert_eq!(values.len(),cpu.pixels.len());
                for (a,b) in values.iter().zip(cpu.pixels.iter()) {
                    let err = (a-b).abs();
                    assert!(err <= 1e-5, "{a} vs {b}");
                    worst = worst.max(err);
                }
            }).unwrap();
            pipe.pool.recycle(gpu, bytes, IMAGE);
        }
    }
    eprintln!("AI region max {worst:e}");
    pipe.clear_presence_inputs();
    assert!(pipe.ai_inputs.iter().all(Option::is_none));
}

#[test]
fn effects_grain_snapshot() {
    use wgpu::util::DeviceExt;
    let mut pipe = GpuPipe::new().unwrap();
    let (w, h) = (317, 199);
    for (full, origin, size) in [
        ([1919, 1279], [31, 9], 25.),
        ([8288, 5520], [3711, 2345], 85.),
    ] {
        let plan = lx_gc_effects::grain::Plan::new(
            lx_gc_effects::Values {
                grain_amount: 75.,
                grain_size: size,
                roughness: 64.,
                ..Default::default()
            },
            0x172234ab,
            full,
            origin,
        );
        let mut cpu: Vec<f32> = (0..w * h * 4)
            .map(|i| ((i * 617) % 1031) as f32 / 1031.)
            .collect();
        let buf = pipe
            .core
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("grain test"),
                contents: bytemuck::cast_slice(&cpu),
                usage: IMAGE,
            });
        pipe.grain_snapshot(&buf, plan, w, h);
        let gpu = read_packed_once(&pipe.core, &buf, w, h).unwrap();
        plan.apply(&mut cpu, w as usize, true);
        let max = cpu
            .iter()
            .zip(gpu)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        eprintln!("grain max {max:e}");
        assert!(max <= 1e-5);
    }
}
