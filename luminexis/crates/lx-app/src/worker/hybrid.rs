//! Fit preview routing for Native GPU sharpening, masks, and live grade.

use super::{FitBounds, Frame, FrameInfo, RenderPath, encode_frame, encode_frame_into, native, sharpen};
use super::recycle::Recycler;
#[cfg(test)]
use super::render_at_fit;
use super::mask_fit::{BrushOverlay, MaskFit};
use crate::display::EncodeLut;
use crate::revision::RenderReq;
use lx_core::ImageF32;
#[cfg(test)]
use lx_dtbridge::{Engine, ImageId, ProcessOutcome, RenderSize};
use lx_op_exposure::Data as Exposure;
use lx_op_sigmoid::Data as Sigmoid;
#[cfg(test)]
use lx_op_sigmoid::Params as SigmoidParams;
use lx_pipe::gpu::GpuPipe;
#[cfg(test)]
use lx_pipe::gpu::{ErrorStats, compare_display};
use lx_semantic::{RenderingCharacter, SemanticState, WbPreset};
#[cfg(test)]
use lx_semantic::ControlId;
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::hash::{DefaultHasher, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// The inspector samples linear values. On the GPU path, evaluate the CPU twins
/// for the sampled pixel. Masks materialize the linear image on the worker.
pub struct PhotoFrame {
    pub w: u32,
    pub h: u32,
    linear: OnceLock<Arc<ImageF32>>,
    gpu_fill: Option<Arc<GpuLinearFill>>,
    source: Option<(Arc<ImageF32>, Option<(Exposure, Sigmoid)>, lx_grade::GradeV1)>,
    sharpening: Option<(sharpen::Edit, f32)>,
    mask_guide: Option<Arc<ImageF32>>,
    pub(crate) mask_coverage: Option<crate::masks::CoverageCache>,
    mask_layers: Vec<lx_semantic::masks::Layer>,
    pub(crate) brush_overlays: Vec<BrushOverlay>,
}

// OnceLock serializes materialization. Drop the device buffer after the first read.
type GpuLinearFill = Mutex<Option<Box<dyn FnOnce() -> Arc<ImageF32> + Send>>>;

impl PhotoFrame {
    pub(crate) fn defringe_sample(&self, x: f32, y: f32) -> Option<f32> {
        let image = self.mask_guide.as_ref();
        lx_pipe::defringe::sample_hue(
            [self.w, self.h],
            [(x * self.w as f32).round() as u32, (y * self.h as f32).round() as u32],
            lx_pipe::defringe::DEFAULT_RADIUS,
            |x, y| {
                if let Some(image) = image {
                    let pixel = crate::photo::pixel(image, (x, y));
                    [pixel[0], pixel[1], pixel[2]]
                } else {
                    self.rgb((x, y))
                }
            },
        )
    }

    pub(super) fn grade_input(&self, grade: lx_grade::GradeV1) -> Option<Arc<ImageF32>> {
        if let Some((source, mapper, applied_grade)) = &self.source {
            if let Some((edit, scale)) = self.sharpening {
                return Some(if applied_grade.is_identity() {
                    self.linear()
                } else {
                    Arc::new(edit.develop(source, scale, Default::default()))
                });
            }
            let Some((exposure, sigmoid)) = mapper else { return Some(source.clone()); };
            let mut exposed = vec![0.0; source.data.len()];
            let mut data = vec![0.0; source.data.len()];
            let pixels = source.w as usize * source.h as usize;
            lx_op_exposure::process(exposure, &source.data, pixels, 4, &mut exposed);
            lx_op_sigmoid::process(sigmoid, &exposed, pixels, &mut data);
            return Some(Arc::new(ImageF32 { w: source.w, h: source.h, channels: 4, data }));
        }
        grade.is_identity().then(|| self.linear())
    }

    pub(super) fn bridge(image: ImageF32) -> Self {
        Self::bridge_shared(Arc::new(image))
    }

    pub(super) fn native(image: ImageF32, mask_guide: Option<Arc<ImageF32>>) -> Self {
        Self::native_shared(Arc::new(image), mask_guide)
    }

    pub(super) fn native_shared(image: Arc<ImageF32>, mask_guide: Option<Arc<ImageF32>>) -> Self {
        Self { mask_guide, ..Self::bridge_shared(image) }
    }

    pub(super) fn native_resident(w: u32, h: u32, read: impl FnOnce() -> Arc<ImageF32> + Send + 'static) -> Self {
        Self {
            w,
            h,
            linear: OnceLock::new(),
            gpu_fill: Some(Arc::new(Mutex::new(Some(Box::new(read))))),
            source: None,
            sharpening: None,
            mask_guide: None,
            mask_coverage: None,
            mask_layers: Vec::new(),
            brush_overlays: Vec::new(),
        }
    }

    fn with_grain(photo: Arc<Self>, plan:Option<lx_semantic::effects::grain::Plan>)->Arc<Self> {
        let Some(plan)=plan else {return photo};
        Arc::new(Self::native_resident(photo.w,photo.h,move||{
            let mut image=Arc::unwrap_or_clone(photo.linear());
            plan.apply(&mut image.data,image.w as usize,true);
            Arc::new(image)
        }))
    }

    /// The pictures of a finished frame that nobody else reads any more.
    pub(super) fn into_planes(self) -> impl Iterator<Item = Vec<f32>> {
        let source = self.source.map(|(image, ..)| image);
        [source, self.linear.into_inner(), self.mask_guide].into_iter().flatten()
            .filter_map(|image| Arc::try_unwrap(image).ok())
            .map(|image| image.data)
    }

    pub(super) fn is_resident(&self) -> bool {
        self.gpu_fill.is_some()
    }

    pub(super) fn bridge_shared(image: Arc<ImageF32>) -> Self {
        Self {
            w: image.w,
            h: image.h,
            linear: OnceLock::from(image),
            gpu_fill: None,
            source: None,
            sharpening: None,
            mask_guide: None,
            mask_coverage: None,
            mask_layers: Vec::new(),
            brush_overlays: Vec::new(),
        }
    }

    #[cfg(test)]
    fn gpu(source: Arc<ImageF32>, exposure: Exposure, sigmoid: Sigmoid, grade: lx_grade::GradeV1) -> Self {
        Self {
            w: source.w,
            h: source.h,
            linear: OnceLock::new(),
            gpu_fill: None,
            source: Some((source, Some((exposure, sigmoid)), grade)),
            sharpening: None,
            mask_guide: None,
            mask_coverage: None,
            mask_layers: Vec::new(),
            brush_overlays: Vec::new(),
        }
    }

    fn mapped(source: Arc<ImageF32>, grade: lx_grade::GradeV1) -> Self {
        Self { w: source.w, h: source.h, linear: OnceLock::new(), gpu_fill: None, source: Some((source, None, grade)), sharpening: None, mask_guide: None, mask_coverage: None, mask_layers: Vec::new(), brush_overlays: Vec::new() }
    }

    fn sharpened(source: Arc<ImageF32>, grade: lx_grade::GradeV1, edit: sharpen::Edit, scale: f32) -> Self {
        Self { sharpening: Some((edit, scale)), ..Self::mapped(source, grade) }
    }

    pub(crate) fn rgb(&self, at: (u32, u32)) -> [f32; 3] {
        if self.sharpening.is_some() || !self.mask_layers.is_empty() {
            let image = self.linear();
            let p = crate::photo::pixel(&image, at);
            return [p[0], p[1], p[2]];
        }
        if let Some(image) = self.linear.get() {
            let p = crate::photo::pixel(image, at);
            return [p[0], p[1], p[2]];
        }
        if self.gpu_fill.is_some() {
            let image = self.linear();
            let p = crate::photo::pixel(&image, at);
            return [p[0], p[1], p[2]];
        }
        let (source, mapper, grade) = self.source.as_ref().expect("GPU photo source");
        let offset = (at.1 as usize * self.w as usize + at.0 as usize) * 4;
        let mut exposed = [0.0; 4];
        let mut mapped = [0.0; 4];
        if let Some((exposure, sigmoid)) = mapper {
            lx_op_exposure::process(exposure, &source.data[offset..offset + 4], 1, 4, &mut exposed);
            lx_op_sigmoid::process(sigmoid, &exposed, 1, &mut mapped);
        } else {
            mapped.copy_from_slice(&source.data[offset..offset + 4]);
        }
        lx_grade::process(&mapped, &mut exposed, grade);
        [exposed[0], exposed[1], exposed[2]]
    }

    pub(crate) fn linear(&self) -> Arc<ImageF32> {
        if let Some(image) = self.linear.get() {
            return image.clone();
        }
        self.linear
            .get_or_init(|| {
                if let Some(fill) = &self.gpu_fill {
                    let read = fill
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .take()
                        .expect("first linear read");
                    return read();
                }
                if let Some(guide) = &self.mask_guide {
                    return match crate::masks::apply(guide, &self.mask_layers) {
                        Ok(image) => Arc::new(image),
                        Err(error) => {
                            eprintln!("Fit mask linear analysis: {error}");
                            guide.clone()
                        }
                    };
                }
                let (source, mapper, grade) = self.source.as_ref().expect("GPU photo source");
                if let Some((edit, scale)) = self.sharpening {
                    return Arc::new(edit.develop(source, scale, *grade));
                }
                if mapper.is_none() {
                    let mut data = vec![0.0; source.data.len()];
                    lx_grade::process(&source.data, &mut data, grade);
                    return Arc::new(ImageF32 { w: source.w, h: source.h, channels: 4, data });
                }
                let (exposure, sigmoid) = mapper.as_ref().unwrap();
                let mut exposed = vec![0.0; source.data.len()];
                let mut mapped = vec![0.0; source.data.len()];
                let pixels = source.data.len() / 4;
                lx_op_exposure::process(exposure, &source.data, pixels, 4, &mut exposed);
                lx_op_sigmoid::process(sigmoid, &exposed, pixels, &mut mapped);
                if !grade.is_identity() {
                    lx_grade::process(&mapped, &mut exposed, grade);
                    mapped = exposed;
                }
                Arc::new(ImageF32 {
                    w: source.w,
                    h: source.h,
                    channels: 4,
                    data: mapped,
                })
            })
            .clone()
    }

    pub(crate) fn mask_guide(&self) -> Arc<ImageF32> {
        self.mask_guide.clone().unwrap_or_else(|| self.linear())
    }
}

#[allow(dead_code)]
#[derive(Clone, PartialEq)]
struct PrefixKey {
    fit: FitBounds,
    temp: f64,
    tint: f64,
    preset: WbPreset,
    auto_xy: Option<(f64, f64)>,
    flip: Option<i32>,
}

#[allow(dead_code)]
struct Prefix {
    key: PrefixKey,
    source: Result<Arc<ImageF32>, String>,
    uploaded: bool,
    checked: bool,
}

#[derive(PartialEq)]
struct MappedKey {
    fit: FitBounds,
    character: RenderingCharacter,
    writes: Vec<lx_semantic::NativeWrite>,
    modules: Vec<&'static str>,
    presence: [f64; lx_semantic::presence::IDS.len()],
    geometry: lx_semantic::geometry::Edit,
    profiles: super::profiles::Chosen,
}

impl MappedKey {
    fn new(state: &SemanticState, fit: FitBounds) -> Self {
        Self {
            fit,
            character: state.character(),
            writes: state.compose_all(),
            modules: state.required_modules(),
            presence: lx_semantic::presence::IDS.map(|id| state.get(id)),
            geometry: state.geometry(),
            profiles: super::profiles::Chosen::new(state),
        }
    }
}

pub(super) struct Hybrid {
    enabled: bool,
    gpu_fault: Option<String>,
    present_texture: bool,
    pipe: Option<GpuPipe>,
    preparing: Option<super::PreparedGrade>,
    analysis: Option<std::rc::Rc<lx_pipe::gpu::AnalysisGpu>>,
    prefix: Option<Prefix>,
    fit_source: Option<(MappedKey, Arc<ImageF32>)>,
    mask_base: Option<(FitBounds, SemanticState, Arc<ImageF32>)>,
    mask_coverage: crate::masks::CoverageCache,
    defringe_coverage: crate::masks::CoverageCache,
    mask_gpu: Option<MaskFit>,
    #[allow(dead_code)]
    native_mask_path: std::path::PathBuf,
    #[allow(dead_code)]
    native_doc: Option<Result<native::Document, String>>,
    mapped: Option<(MappedKey, Arc<ImageF32>)>,
    sharpen_full: Option<(MappedKey, Arc<ImageF32>)>,
    sharpen_full_pipe: Option<GpuPipe>,
    sharpen_full_uploaded: bool,
    full_extent: Option<(u32, u32)>,
    incompatible_split: bool,
    taps: u64,
    uploads: u64,
    gpu_resident_bytes: u64,
    gpu_peak_bytes: u64,
}

impl Drop for Hybrid {
    fn drop(&mut self) {
        // A bridge-only image may never call ensure_pipe. Do not detach
        // device initialization while the worker tears down the runtime.
        if let Some(task) = self.preparing.take() {
            let _ = task.join();
        }
    }
}

impl Hybrid {
    #[cfg(test)]
    pub(super) fn advice_gpu(&mut self) -> Result<Option<std::rc::Rc<lx_pipe::gpu::AnalysisGpu>>, String> {
        if !self.enabled || !self.ensure_pipe()? {
            return Ok(None);
        }
        Ok(self.analysis.clone())
    }

    pub(super) fn new() -> Self {
        Self {
            enabled: std::env::var("LX_GPU").as_deref() != Ok("off"),
            gpu_fault: None,
            present_texture: false,
            pipe: None,
            preparing: None,
            analysis: None,
            prefix: None,
            fit_source: None,
            mask_base: None,
            mask_coverage: Default::default(),
            defringe_coverage: Default::default(),
            mask_gpu: None,
            native_mask_path: Default::default(),
            native_doc: None,
            mapped: None,
            sharpen_full: None,
            sharpen_full_pipe: None,
            sharpen_full_uploaded: false,
            full_extent: None,
            incompatible_split: false,
            taps: 0,
            uploads: 0,
            gpu_resident_bytes: 0,
            gpu_peak_bytes: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn open_image(&mut self, path: std::path::PathBuf) {
        self.reset_image();
        self.native_mask_path = path;
    }

    pub(super) fn reset_image(&mut self) {
        self.prefix = None;
        self.fit_source = None;
        self.mask_base = None;
        self.mask_coverage = Default::default();
        self.defringe_coverage = Default::default();
        self.mask_gpu = None;
        self.native_mask_path.clear();
        self.native_doc = None;
        if let Some(pipe) = self.pipe.as_mut() {
            pipe.clear_presence_inputs();
        }
        self.mapped = None;
        self.sharpen_full = None;
        self.sharpen_full_pipe = None;
        self.sharpen_full_uploaded = false;
        self.full_extent = None;
        self.incompatible_split = false;
        self.taps = 0;
        self.uploads = 0;
    }

    /// The worker has discarded the failed graph and can rebuild it.
    pub(super) fn retry_gpu(&mut self) {
        self.gpu_fault = None;
    }

    pub(super) fn abandon_gpu(&mut self, reason: &str) {
        self.gpu_fault = Some(reason.to_owned());
        if let Some(task) = self.preparing.take() {
            let _ = task.join();
        }
        self.pipe = None;
        self.analysis = None;
        self.prefix = None;
        self.mask_gpu = None;
        self.sharpen_full_pipe = None;
        self.sharpen_full_uploaded = false;
        self.present_texture = false;
        self.mapped = None;
    }

    fn presence_pipe_available(&mut self, state: &SemanticState) -> bool {
        if !lx_semantic::presence::active(state) || !self.enabled || self.gpu_fault.is_some()
            || crate::masks::native::needed(&state.mask_layers)
        {
            return false;
        }
        match self.ensure_pipe() {
            Ok(available) => available,
            Err(error) => {
                eprintln!("Presence GPU initialization: {error}");
                self.gpu_fault = None;
                self.enabled = false;
                false
            }
        }
    }

    pub(super) fn native_full(&mut self, state: &SemanticState) -> Result<Arc<PhotoFrame>, String> {
        let available = self.presence_pipe_available(state);
        let doc = self.native_doc
            .get_or_insert_with(|| native::Document::open(&self.native_mask_path))
            .as_mut().map_err(|error| error.clone())?;
        doc.presence_full(self.pipe.as_mut().filter(|_| available), state)
    }

    #[cfg(test)]
    pub(super) fn native_document(&mut self) -> Result<&mut native::Document, String> {
        self.native_doc
            .get_or_insert_with(|| native::Document::open(&self.native_mask_path))
            .as_mut().map_err(|error| error.clone())
    }

    #[cfg(test)]
    pub(super) fn render_canvas(
        &mut self, engine: &Engine, id: ImageId, state: &SemanticState,
        q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        self.present_texture = crate::library_viewport::has_shared_device();
        let result = self.render(engine, id, state, q, lut, fit);
        // The identity bridge frame is the exact input for a subsequent
        // mapped grade. Retain only the canvas, never a speculative trial.
        if let Ok(frame) = &result {
            if self.enabled && frame.info.path == RenderPath::Bridge && !sharpen::Edit::new(state).active() && state.live_grade().is_identity() && frame.photo.source.is_none() && frame.photo.mask_guide.is_none() {
                self.fit_source = Some((MappedKey::new(state, fit), frame.photo.linear()));
            }
        }
        self.present_texture = false;
        result
    }

    #[cfg(test)]
    pub(super) fn render(
        &mut self,
        engine: &Engine,
        id: ImageId,
        state: &SemanticState,
        q: RenderReq,
        lut: &EncodeLut,
        fit: FitBounds,
    ) -> Result<Frame, String> {
        if super::native_adjustments(state) {
            let available = self.presence_pipe_available(state);
            let doc = self.native_doc
                .get_or_insert_with(|| native::Document::open(&self.native_mask_path))
                .as_mut().map_err(|error| error.clone())?;
            return doc.presence_frame(self.pipe.as_mut().filter(|_| available), state, q, lut, fit);
        }
        if let Some(error) = &self.gpu_fault {
            return Err(error.clone());
        }
        let start = Instant::now();
        let mask_core = (self.enabled && self.present_texture && !state.mask_layers.is_empty())
            .then(crate::library_viewport::engine_core)
            .flatten();
        let defringe = crate::masks::has_defringe(state);
        if defringe || crate::masks::active(&state.mask_layers) || (mask_core.is_some() && crate::masks::has_brush(&state.mask_layers)) {
            let mut global = state.clone();
            global.mask_layers.clear();
            for id in lx_semantic::defringe::Control::ALL {
                global.set_defringe(id, lx_semantic::defringe::Values::default().get(id));
            }
            let guide = match self.mask_base.as_ref() {
                Some((size, previous, frame)) if *size == fit
                    && crate::controller::same_edit(previous, &global)
                    && previous.sharpening_preview() == global.sharpening_preview() => frame.clone(),
                _ => {
                    let base = if defringe {
                        match self.native_doc
                            .get_or_insert_with(|| native::Document::open(&self.native_mask_path))
                            .as_mut()
                        {
                            Ok(doc) => doc.render_linear(&global, Some(fit))?,
                            Err(_) => self.render(engine, id, &global, q, lut, fit)?.photo.linear(),
                        }
                    } else {
                        self.render(engine, id, &global, q, lut, fit)?.photo.linear()
                    };
                    self.mask_base = Some((fit, global, base.clone()));
                    self.mask_coverage = Default::default();
                    self.defringe_coverage = Default::default();
                    base
                }
            };
            if let Some(core) = mask_core.filter(|core| !defringe && MaskFit::supports(core, &guide, &state.mask_layers)) {
                return self.render_mask_texture(core, guide, state, q, lut, start, None);
            }
            if self.present_texture {
                self.mask_gpu = None;
            }
            let scale = if defringe || state.mask_layers.iter().any(|layer| layer.enabled && layer.adjustments.sharpening != 0.0) {
                let (w, h) = match self.full_extent {
                    Some(extent) => extent,
                    None => {
                        let full = self.full_source(engine, id, state)?;
                        (full.w, full.h)
                    }
                };
                lx_pipe::raw_prefix::NativeGpuDisplay::photo_scale((guide.w, guide.h), (w, h))
            } else { 1.0 };
            let composite_start = Instant::now();
            let image = if defringe {
                let corrected = crate::masks::apply_defringe_on(
                    &guide, state, scale, &mut self.defringe_coverage,
                    crate::library_viewport::engine_core().as_ref(),
                )?;
                if crate::masks::active(&state.mask_layers) {
                    // Range and refine masks may depend on the corrected input.
                    crate::masks::apply_cached(&corrected, &state.mask_layers, scale, &mut Default::default())?
                } else {
                    corrected
                }
            } else {
                crate::masks::apply_cached(&guide, &state.mask_layers, scale, &mut self.mask_coverage)?
            };
            let encode_start = Instant::now();
            let encoded = encode_frame(&image, lut);
            if std::env::var_os("LX_MASK_TIMING").is_some() {
                eprintln!("Fit mask CPU composite {:.2} ms, encode/hash {:.2} ms",
                    (encode_start - composite_start).as_secs_f64() * 1e3,
                    encode_start.elapsed().as_secs_f64() * 1e3);
            }
            let mut photo = PhotoFrame::bridge(image);
            photo.mask_guide = Some(guide);
            photo.mask_coverage = (!defringe).then(|| self.mask_coverage.clone());
            let render_ms = start.elapsed().as_secs_f64() * 1e3;
            return Ok(Frame {
                rev: q.rev, full: q.full, px: (photo.w, photo.h), pixels: encoded.pixels,
                texture: None, render_ms, hash: encoded.hash, photo: Arc::new(photo),
                info: FrameInfo { render_ms, ..self.info(RenderPath::Bridge, 0) },
            });
        }
        let sharpening = sharpen::Edit::new(state);
        if sharpening.active() {
            return self.render_sharpened_fit(engine, id, state, q, lut, fit, start);
        }
        let grade = state.live_grade();
        let mapped_key = (!grade.is_identity() && self.enabled).then(|| MappedKey::new(state, fit));
        if let Some((_, source)) = self.mapped.as_ref().filter(|(key, _)| Some(key) == mapped_key.as_ref()) {
            return self.render_mapped(q, source.clone(), grade, start);
        }
        let mut bridge = None;
        // A retained bridge frame already went through split qualification.
        // Do not wait on the engine (possibly exporting detail) for it again.
        let reuse = self.fit_source.as_ref().is_some_and(|(key, _)| Some(key) == mapped_key.as_ref());
        if self.enabled && !reuse {
            let history = engine.history(id).map_err(|err| err.to_string())?;
            let enabled = enabled_modules(&history);
            let flip = engine
                .get_param(id, "flip", "orientation")
                .ok()
                .map(|v| v as i32);
            let key = PrefixKey {
                fit,
                temp: state.get(ControlId::Temp),
                tint: state.get(ControlId::Tint),
                preset: state.wb_preset.clone(),
                auto_xy: state.auto_xy,
                flip,
            };
            let eligible = !self.incompatible_split && gpu_eligible(state, &enabled);
            if self.prefix.as_ref().is_none_or(|prefix| prefix.key != key) {
                self.taps += 1;
                // The RAW camera-space checkpoint precedes colorin and CAT/WB
                // in the pinned pipe (ADR-002). The current GPU suffix starts
                // in Rec.2020, so this split is incompatible regardless of
                // image pixels. Record the failed qualification for this key
                // without exporting a prefix that cannot be used.
                let source = if enabled.contains(&"demosaic") && enabled.contains(&"colorin") {
                    self.incompatible_split = true;
                    Err("RAW camera-space prefix precedes input colour conversion".into())
                } else {
                    tap(engine, id, &key, enabled.contains(&"exposure"))?.map(Arc::new)
                };
                if let Err(err) = &source {
                    eprintln!(
                        "rev={} prefix_tap={} path=bridge reason={err}",
                        q.rev, self.taps
                    );
                }
                self.prefix = Some(Prefix {
                    key: key.clone(),
                    source,
                    uploaded: false,
                    checked: false,
                });
            }
            if eligible && self.prefix.as_ref().is_some_and(|p| p.source.is_ok()) {
                let prefix = self.prefix.as_mut().expect("prefix prepared");
                if !prefix.uploaded && !prefix.checked {
                    let source = prefix.source.as_ref().expect("tap succeeded");
                    prefix.source =
                        qualify_working(engine, id, &key, source, &enabled)?.map(Arc::new);
                    if let Err(err) = &prefix.source {
                        eprintln!("rev={} path=bridge reason={err}", q.rev);
                        // WB edits can change pixel values, but cannot change
                        // the order of the modules in this loaded image.
                        self.incompatible_split = true;
                    }
                }
            }
            if eligible && self.prefix.as_ref().is_some_and(|p| p.source.is_ok()) {
                if self.ensure_pipe()? {
                    match self.gpu_frame(engine, id, state, q, lut, &enabled, &mut bridge) {
                        Ok(Some(mut frame)) => {
                            frame.render_ms = start.elapsed().as_secs_f64() * 1e3;
                            frame.info.render_ms = frame.render_ms;
                            return Ok(frame);
                        }
                        Ok(None) => {
                            if let Some(prefix) = self.prefix.as_mut() {
                                prefix.source = Err("early GPU split rejected".into());
                            }
                        }
                        Err(err) => return self.stop_gpu(err),
                    }
                }
            }
        }
        // Some imported histories cannot use the early exposure/sigmoid
        // split. Their bridge output is already linear Rec.2020, so retain
        // that mapped checkpoint and run only the native GPU grade suffix.
        if let Some(key) = mapped_key.filter(|_| self.enabled) {
            if self.ensure_pipe()? {
                let source = match self.fit_source.as_ref() {
                    Some((cached, image)) if cached == &key => image.clone(),
                    _ => Arc::new(match bridge.take() {
                        Some(image) => image,
                        None => render_at_fit(engine, id, fit)?,
                    }),
                };
                if let Err(err) = self.pipe.as_mut().unwrap().upload_mapped_image(&source) {
                    return self.stop_gpu(err.to_string());
                }
                self.uploads += 1;
                if let Some(prefix) = self.prefix.as_mut() {
                    prefix.uploaded = false;
                }
                self.mapped = Some((key, source.clone()));
                return self.render_mapped(q, source, grade, start);
            }
        }
        let image = match bridge {
            Some(image) if state.live_grade().is_identity() => image,
            _ => render_graded(engine, id, state, fit)?,
        };
        let encoded = encode_frame(&image, lut);
        let render_ms = start.elapsed().as_secs_f64() * 1e3;
        Ok(Frame {
            rev: q.rev,
            full: q.full,
            px: (image.w, image.h),
            pixels: encoded.pixels,
            texture: None,
            render_ms,
            hash: encoded.hash,
            photo: Arc::new(PhotoFrame::bridge(image)),
            info: FrameInfo { render_ms, ..self.info(RenderPath::Bridge, 0) },
        })
    }

    pub(super) fn native_mask_frame(
        &mut self, guide: Arc<ImageF32>, state: &SemanticState, q: RenderReq,
        lut: &EncodeLut, start: Instant, seed:u32,
    ) -> Result<Option<Frame>, String> {
        let core = (self.enabled && crate::library_viewport::has_shared_device())
            .then(crate::library_viewport::engine_core).flatten();
        if let Some(core) = core.filter(|core| MaskFit::supports(core, &guide, &state.mask_layers)) {
            let grain=(state.effects().grain_amount>0.).then(||lx_semantic::effects::grain::Plan::new(state.effects(),seed,[guide.w,guide.h],[0,0]));
            let mut frame = self.render_mask_texture(core, guide, state, q, lut, start,grain)?;
            frame.info.path = RenderPath::Native;
            return Ok(Some(frame));
        }
        self.mask_gpu = None;
        Ok(None)
    }

    fn render_mask_texture(
        &mut self, core: lx_pipe::gpu::Core, guide: Arc<ImageF32>, state: &SemanticState, q: RenderReq,
        lut: &EncodeLut, start: Instant, grain:Option<lx_semantic::effects::grain::Plan>,
    ) -> Result<Frame, String> {
        if grain.is_some() && !self.ensure_pipe()? {return Err("mask grain device unavailable".into());}
        let gpu = self.mask_gpu.get_or_insert_with(|| MaskFit::new(core, lut.codes()));
        let rendered = gpu.render_with_grain(guide.clone(), &state.mask_layers,grain.zip(self.pipe.as_mut()))?;
        crate::library_viewport::check_shared_device()?;
        let photo = PhotoFrame {
            w: guide.w, h: guide.h, linear: OnceLock::new(), gpu_fill: None, source: None, sharpening: None,
            mask_guide: Some(guide), mask_coverage: Some(rendered.coverage), mask_layers: state.mask_layers.clone(), brush_overlays: rendered.overlays,
        };
        let render_ms = start.elapsed().as_secs_f64() * 1e3;
        Ok(Frame {
            rev: q.rev, full: q.full, px: (photo.w, photo.h),
            pixels: SharedPixelBuffer::new(0, 0), texture: Some(rendered.texture),
            render_ms, hash: 0, photo: PhotoFrame::with_grain(Arc::new(photo),grain),
            info: FrameInfo {
                render_ms, mask_upload_bytes: rendered.uploaded, mask_dirty_pixels: rendered.dirty_pixels,
                mask_layers_rendered: rendered.rerendered, gpu: true, ..self.info(RenderPath::Native, 0)
            },
        })
    }

    fn render_mapped(&mut self, q: RenderReq, source: Arc<ImageF32>, grade: lx_grade::GradeV1, start: Instant) -> Result<Frame, String> {
        self.pipe.as_mut().unwrap().set_grade(grade);
        let mut frame = match self.finish_gpu_frame(q, Arc::new(PhotoFrame::mapped(source, grade)), None) {
            Ok(frame) => frame,
            Err(err) => return self.stop_gpu(err),
        };
        frame.render_ms = start.elapsed().as_secs_f64() * 1e3;
        frame.info.render_ms = frame.render_ms;
        Ok(frame)
    }

    #[cfg(test)]
    fn full_source(&mut self, engine: &Engine, id: ImageId, state: &SemanticState) -> Result<Arc<ImageF32>, String> {
        let key = MappedKey::new(state, (0, 0));
        if let Some((cached, image)) = &self.sharpen_full {
            if *cached == key {
                return Ok(image.clone());
            }
        }
        let image = Arc::new(engine.render(id, RenderSize::Full).map_err(|e| e.to_string())?);
        self.retain_full_source(state, image.clone());
        Ok(image)
    }

    pub(super) fn retain_full_source(&mut self, state: &SemanticState, image: Arc<ImageF32>) {
        let key = MappedKey::new(state, (0, 0));
        self.full_extent = Some((image.w, image.h));
        if self.sharpen_full.as_ref().is_none_or(|(cached, _)| *cached != key) {
            self.sharpen_full = Some((key, image));
            self.sharpen_full_uploaded = false;
        }
    }

    #[cfg(test)]
    fn render_sharpened_fit(
        &mut self, engine: &Engine, id: ImageId, state: &SemanticState,
        q: RenderReq, lut: &EncodeLut, fit: FitBounds, start: Instant,
    ) -> Result<Frame, String> {
        let (w, h) = match self.full_extent {
            Some(extent) => extent,
            None => {
                let full = self.full_source(engine, id, state)?;
                (full.w, full.h)
            }
        };
        self.render_sharpened_fit_from(state, q, lut, fit, start, (w, h), 0, &mut Default::default(), || render_at_fit(engine, id, fit).map(Arc::new))
    }

    /// Present an already finished Native GPU Fit frame on the shared device.
    pub(super) fn present_native_photo(
        &mut self, photo: Arc<PhotoFrame>, q: RenderReq, _lut: &EncodeLut, start: Instant,
    ) -> Result<Frame, String> {
        if !crate::library_viewport::has_shared_device() || !self.ensure_pipe()? {
            return Err("shared GPU presentation is unavailable".into());
        }
        let image = photo.linear();
        // The presentation upload replaces the sharpening input on this pipe.
        self.mapped = None;
        if let Some(prefix) = &mut self.prefix { prefix.uploaded = false; }
        self.pipe.as_mut().unwrap().upload_mapped_image(&image).map_err(|e| e.to_string())?;
        self.pipe.as_mut().unwrap().set_sharpening(None, 1.0, lx_pipe::sharpening::Output::Image)
            .map_err(|e| e.to_string())?;
        self.pipe.as_mut().unwrap().set_grade(Default::default());
        self.present_texture = true;
        let frame = self.finish_gpu_frame(q, photo, None);
        self.present_texture = false;
        let mut frame = frame?;
        frame.render_ms = start.elapsed().as_secs_f64() * 1e3;
        frame.info.render_ms = frame.render_ms;
        frame.info.path = RenderPath::Native;
        Ok(frame)
    }

    pub(super) fn native_sharpened_fit(
        &mut self, state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
        extent: (u32, u32), seed:u32, present_texture: bool, recycler: &mut Recycler,
        input: impl FnOnce() -> Result<Arc<ImageF32>, String>,
    ) -> Result<Frame, String> {
        self.present_texture = present_texture && crate::library_viewport::has_shared_device();
        let mut result = self.render_sharpened_fit_from(state, q, lut, fit, Instant::now(), extent, seed, recycler, input);
        self.present_texture = false;
        if let Ok(frame) = &mut result {
            frame.info.path = RenderPath::Native;
        }
        result
    }

    fn render_sharpened_fit_from(
        &mut self, state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
        start: Instant, (w, h): (u32, u32), seed:u32, recycler: &mut Recycler,
        input: impl FnOnce() -> Result<Arc<ImageF32>, String>,
    ) -> Result<Frame, String> {
        let edit = sharpen::Edit::new(state);
        let grade = edit.grade(state);
        let key = MappedKey::new(state, fit);
        let cached = self.mapped.as_ref().filter(|(k, _)| *k == key);
        let uploaded = cached.is_some();
        let source = match cached.or_else(|| self.fit_source.as_ref().filter(|(k, _)| *k == key)) {
            Some((_, source)) => source.clone(),
            None => input()?,
        };
        let scale = lx_pipe::raw_prefix::NativeGpuDisplay::photo_scale((source.w, source.h), (w, h));
        let grain=(state.effects().grain_amount>0.).then(||lx_semantic::effects::grain::Plan::new(state.effects(),seed,[source.w,source.h],[0,0]));
        let mut frame = if self.ensure_pipe()? {
            let pipe = self.pipe.as_mut().unwrap();
            if !uploaded {
                pipe.upload_mapped_image(&source).map_err(|e| e.to_string())?;
                self.uploads += 1;
                if let Some(prefix) = &mut self.prefix {
                    prefix.uploaded = false;
                }
                self.mapped = Some((key, source.clone()));
            }
            pipe.set_grade(grade);
            self.finish_gpu_frame(q, Arc::new(PhotoFrame::sharpened(source, grade, edit, scale)), Some((edit, scale, grain)))?
        } else {
            let sharpen_started = Instant::now();
            // The window has taken the previous frame while the pipeline ran.
            recycler.reclaim();
            let mut image = edit.develop_into(&source, scale, grade, recycler.plane());
            if let Some(plan)=grain {plan.apply(&mut image.data,image.w as usize,true);}
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!(
                    "lx-app gap sharpen {}x{} {:.2} ms",
                    image.w,
                    image.h,
                    sharpen_started.elapsed().as_secs_f64() * 1e3
                );
            }
            let encoded = encode_frame_into(&image, lut, recycler.pixels(image.w, image.h));
            let photo = PhotoFrame::sharpened(source, grade, edit, scale);
            let _ = photo.linear.set(Arc::new(image));
            Frame {
                rev: q.rev, full: q.full, px: (photo.w, photo.h), pixels: encoded.pixels,
                texture: None, render_ms: 0.0, hash: encoded.hash,
                photo: Arc::new(photo),
                info: self.info(RenderPath::Native, 0),
            }
        };
        frame.render_ms = start.elapsed().as_secs_f64() * 1e3;
        frame.info.render_ms = frame.render_ms;
        Ok(frame)
    }

    #[cfg(test)]
    pub(super) fn render_sharpened_full(
        &mut self, engine: &Engine, id: ImageId, state: &SemanticState, core: lx_pipe::gpu::Core,
    ) -> Result<(slint::wgpu_30::wgpu::Texture, Arc<PhotoFrame>), String> {
        let source = self.full_source(engine, id, state)?;
        self.render_sharpened_full_from(source, state, core, 1.0,0)
    }

    pub(super) fn native_sharpened_full(
        &mut self, state: &SemanticState, core: lx_pipe::gpu::Core, extent: FitBounds, seed:u32,
        input: impl FnOnce() -> Result<Arc<ImageF32>, String>,
    ) -> Result<(slint::wgpu_30::wgpu::Texture, Arc<PhotoFrame>), String> {
        let key = MappedKey::new(state, (0, 0));
        let source = if let Some((_, source)) = self.sharpen_full.as_ref().filter(|(previous, _)| *previous == key) {
            source.clone()
        } else {
            let image = input()?;
            self.retain_full_source(state, image.clone());
            image
        };
        let scale = lx_pipe::raw_prefix::NativeGpuDisplay::photo_scale((source.w, source.h), extent);
        self.render_sharpened_full_from(source, state, core, scale,seed)
    }

    fn render_sharpened_full_from(
        &mut self, source: Arc<ImageF32>, state: &SemanticState, core: lx_pipe::gpu::Core, scale: f32, seed:u32,
    ) -> Result<(slint::wgpu_30::wgpu::Texture, Arc<PhotoFrame>), String> {
        let edit = sharpen::Edit::new(state);
        let grade = edit.grade(state);
        if self.sharpen_full_pipe.is_none() {
            self.sharpen_full_pipe = Some(GpuPipe::with_core(core).map_err(|e| e.to_string())?);
        }
        let pipe = self.sharpen_full_pipe.as_mut().unwrap();
        if !self.sharpen_full_uploaded {
            pipe.upload_mapped_image(&source).map_err(|e| e.to_string())?;
            self.sharpen_full_uploaded = true;
        }
        pipe.set_grade(grade);
        pipe.run_mapped_sharpening(edit.controls, scale, edit.output).map_err(|e| e.to_string())?;
        let grain=(state.effects().grain_amount>0.).then(||lx_semantic::effects::grain::Plan::new(state.effects(),seed,[source.w,source.h],[0,0]));
        if let Some(plan)=grain {pipe.grain_mapped(plan).map_err(|e|e.to_string())?;}
        let texture = pipe.display_texture().map_err(|e| e.to_string())?;
        Ok((texture, PhotoFrame::with_grain(Arc::new(PhotoFrame::sharpened(source, grade, edit, scale)),grain)))
    }

    pub(super) fn start_grade() -> Option<super::PreparedGrade> {
        if std::env::var("LX_GPU").as_deref() == Ok("off") { return None; }
        Some(std::thread::spawn(|| {
            let start = Instant::now();
            let started = crate::library_viewport::catch_shared_gpu(|| {
            let shared = crate::library_viewport::engine_core();
            let has_shared = shared.is_some();
            let mut core = match shared { Some(core) => core, None => lx_pipe::gpu::Core::headless()? };
            let cache = crate::pipeline_cache::Cache::open(&core);
            core.pipeline_cache = cache.as_ref().map(|cache| cache.gpu.clone());
            let pipe = GpuPipe::with_core(core.clone()).and_then(|pipe| {
                pipe.warm_advice()?;
                let analysis = pipe.analysis();
                Ok((pipe, analysis))
            });
            if has_shared { crate::loupe::prepare_renderers(core); }
            if pipe.is_ok() {
                if let Some(cache) = cache { cache.save(); }
            }
            if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
                eprintln!("P522 GPU startup and pipelines {:?}", start.elapsed());
            }
            pipe
            });
            match started {
                Ok(pipe) => pipe,
                Err(error) => Err(lx_pipe::gpu::GpuError::Message(error)),
            }
        }))
    }

    pub(super) fn adopt_grade(&mut self, task: super::PreparedGrade) {
        if self.enabled && self.pipe.is_none() && self.preparing.is_none() && self.gpu_fault.is_none() {
            self.preparing = Some(task);
        }
    }

    pub(super) fn prepare_grade(&mut self) {
        if self.enabled && self.pipe.is_none() && self.preparing.is_none() && self.gpu_fault.is_none() {
            self.preparing = Self::start_grade();
        }
    }

    fn ensure_pipe(&mut self) -> Result<bool, String> {
        if self.gpu_fault.is_some() || crate::library_viewport::check_shared_device().is_err() {
            return Ok(false);
        }
        if self.pipe.is_none() {
            self.prepare_grade();
            let Some(task) = self.preparing.take() else { return Ok(false) };
            match task.join().map_err(|_| "GPU initialization failed")? {
                Ok((pipe, analysis)) => {
                    self.pipe = Some(pipe);
                    self.analysis = analysis.map(std::rc::Rc::new).map_err(|error| {
                        eprintln!("GPU advice initialization: {error}");
                    }).ok();
                }
                Err(lx_pipe::gpu::GpuError::NoAdapter) => {
                    self.enabled = false;
                    eprintln!("GPU initialization: backend=cpu fallback=no compatible GPU adapter");
                }
                Err(err) => return self.stop_gpu(crate::errors::readable_gpu(err)),
            }
        }
        Ok(self.enabled)
    }

    fn stop_gpu<T>(&mut self, error: String) -> Result<T, String> {
        self.gpu_fault = Some(error.clone());
        Err(error)
    }

    fn info(&self, path: RenderPath, readback_bytes: u64) -> FrameInfo {
        FrameInfo {
            path,
            prefix_taps: self.taps,
            prefix_uploads: self.uploads,
            readback_bytes,
            gpu_resident_bytes: self.gpu_resident_bytes,
            gpu_peak_bytes: self.gpu_peak_bytes,
            ..FrameInfo::default()
        }
    }

    #[cfg(test)]
    fn gpu_frame(
        &mut self,
        engine: &Engine,
        id: ImageId,
        state: &SemanticState,
        q: RenderReq,
        lut: &EncodeLut,
        enabled: &[&str],
        bridge: &mut Option<ImageF32>,
    ) -> Result<Option<Frame>, String> {
        let exposure = match exposure_data(engine, id, enabled.contains(&"exposure")) {
            Ok(data) => data,
            Err(err) => { eprintln!("early GPU split rejected: {err}"); return Ok(None); }
        };
        let sigmoid = sigmoid_data(state);
        let prefix = self.prefix.as_mut().expect("prefix prepared");
        let source = prefix.source.as_ref().map_err(Clone::clone)?.clone();
        let pipe = self.pipe.as_mut().expect("GPU initialized");
        if !prefix.uploaded {
            self.mapped = None;
            pipe.upload_image(&source).map_err(|e| e.to_string())?;
            let memory = pipe.memory();
            self.gpu_resident_bytes = memory.pool_bytes + memory.auxiliary_bytes;
            self.gpu_peak_bytes = memory.peak_pool_bytes + memory.auxiliary_bytes;
            prefix.uploaded = true;
            self.uploads += 1;
        }
        let grade = state.live_grade();
        pipe.set_exposure(&exposure).map_err(|e| e.to_string())?;
        pipe.set_sigmoid(&sigmoid);
        if !prefix.checked {
            // Qualify the existing bridge split at identity even when the
            // first request at this size already has an active Live grade.
            pipe.set_grade(lx_grade::GradeV1::default());
            pipe.run().map_err(|e| e.to_string())?;
            let bytes = pipe.read_display().map_err(|e| e.to_string())?;
            let reference = bridge.insert(render_at_fit(engine, id, prefix.key.fit)?);
            if (reference.w, reference.h) != (source.w, source.h) {
                eprintln!("GPU and bridge Fit geometry differ");
                return Ok(None);
            }
            let encoded = encode_frame(reference, lut);
            let errors = compare_display(encoded.pixels.as_bytes(), &bytes);
            errors.log("app split qualification");
            if bytes.len() != encoded.pixels.as_bytes().len() || !passes_display_gate(&errors) {
                eprintln!("GPU and bridge display exceed the approved gate");
                return Ok(None);
            }
            prefix.checked = true;
        }
        pipe.set_grade(grade);
        self.finish_gpu_frame(q, Arc::new(PhotoFrame::gpu(source, exposure, sigmoid, grade)), None).map(Some)
    }

    fn finish_gpu_frame(&mut self, q: RenderReq, photo: Arc<PhotoFrame>, sharpening: Option<(sharpen::Edit, f32,Option<lx_semantic::effects::grain::Plan>)>) -> Result<Frame, String> {
        crate::library_viewport::check_shared_device()?;
        let pipe = self.pipe.as_mut().expect("GPU initialized");
        let gpu_start = Instant::now();
        let report = match sharpening {
            Some((edit, scale,_)) => pipe.run_mapped_sharpening(edit.controls, scale, edit.output),
            None => pipe.run(),
        }.map_err(|e| e.to_string())?;
        let grain=sharpening.and_then(|(_,_,g)|g);
        if let Some(plan)=grain {pipe.grain_mapped(plan).map_err(|e|e.to_string())?;}
        let photo=PhotoFrame::with_grain(photo,grain);
        let gpu_ms = gpu_start.elapsed().as_secs_f64() * 1e3;
        let mut texture_submit_ms = 0.0;
        let (pixels, texture, hash, readback_ms, hash_ms) = if self.present_texture {
            let start = Instant::now();
            let texture = pipe.display_texture().map_err(|e| e.to_string())?;
            texture_submit_ms = start.elapsed().as_secs_f64() * 1e3;
            (SharedPixelBuffer::new(0, 0), Some(texture), 0, 0.0, 0.0)
        } else {
            let copy_start = Instant::now();
            let pixels = pipe.with_display_readback(|bytes| {
                SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(bytes, photo.w, photo.h)
            }).map_err(|e| e.to_string())?;
            let readback_ms = copy_start.elapsed().as_secs_f64() * 1e3;
            let hash_start = Instant::now();
            let hash = display_hash(pixels.as_bytes());
            (pixels, None, hash, readback_ms, hash_start.elapsed().as_secs_f64() * 1e3)
        };
        crate::library_viewport::check_shared_device()?;
        let memory = pipe.memory();
        self.gpu_resident_bytes = memory.pool_bytes + memory.auxiliary_bytes;
        self.gpu_peak_bytes = memory.peak_pool_bytes + memory.auxiliary_bytes;
        let info = FrameInfo {
            gpu_ms,
            gpu_stage_ms: report.gpu_total.map(|d| d.as_secs_f64() * 1e3),
            grade_stage_ms: report.stage_gpu.iter().find(|(stage, _)| *stage == lx_pipe::gpu::Stage::Grade).map(|(_, d)| d.as_secs_f64() * 1e3),
            texture_submit_ms,
            readback_ms,
            hash_ms,
            gpu: true, ..self.info(RenderPath::Native, pixels.as_bytes().len() as u64)
        };
        Ok(Frame {
            rev: q.rev,
            full: q.full,
            px: (photo.w, photo.h),
            pixels,
            texture,
            render_ms: 0.0,
            hash,
            photo,
            info,
        })
    }
}

/// A fixed block decomposition preserves the fingerprint regardless of the
/// number of workers available. Full-res frames can hash on the port pool.
fn display_hash(bytes: &[u8]) -> u64 {
    const BLOCK: usize = 1024 * 1024;
    let mut hashes = vec![0u64; bytes.len().div_ceil(BLOCK)];
    lx_par::par_bands_mut(&mut hashes, 1, 8, |start, band| {
        for (i, hash) in band.iter_mut().enumerate() {
            let offset = (start + i) * BLOCK;
            let mut hasher = DefaultHasher::new();
            hasher.write(&bytes[offset..(offset + BLOCK).min(bytes.len())]);
            *hash = hasher.finish();
        }
    });
    let mut hasher = DefaultHasher::new();
    hasher.write_usize(bytes.len());
    for hash in hashes {
        hasher.write_u64(hash);
    }
    hasher.finish()
}

/// Apply native grade to the linear working pixels immediately before colorout.
#[cfg(test)]
pub(super) fn render_graded(
    engine: &Engine,
    id: ImageId,
    state: &SemanticState,
    fit: FitBounds,
) -> Result<ImageF32, String> {
    render_graded_with(engine, state, || render_at_fit(engine, id, fit))
}

#[cfg(test)]
pub(super) fn render_graded_with(engine: &Engine, state: &SemanticState, render: impl FnOnce() -> Result<ImageF32, String>) -> Result<ImageF32, String> {
    let grade = state.live_grade();
    if grade.is_identity() {
        return render();
    }
    let anchor = "colorout";
    let applied = Arc::new(AtomicBool::new(false));
    let called = applied.clone();
    engine.swap_process(anchor, Box::new(move |args| {
        if args.channels != 4 || args.roi_in != args.roi_out || args.input.is_empty() {
            return ProcessOutcome::FallBackToStock;
        }
        lx_grade::process_colorout_lab(args.input, args.output, &grade);
        called.store(true, Ordering::Relaxed);
        ProcessOutcome::ContinueWithOutput
    })).map_err(|error| error.to_string())?;
    let result = render();
    engine.unswap_process(anchor).map_err(|error| error.to_string())?;
    let image = result?;
    if !applied.load(Ordering::Relaxed) {
        return Err(format!("Live grading stage did not process the input to {anchor}"));
    }
    Ok(image)
}

#[cfg(test)]
fn enabled_modules(history: &str) -> Vec<&str> {
    let mut seen = Vec::new();
    history
        .lines()
        .rev()
        .filter_map(|line| {
            let mut fields = line.split('\t').skip(1);
            let flag = fields.next()?;
            let module = fields.next()?;
            if seen.contains(&module) {
                return None;
            }
            seen.push(module);
            (flag == "1").then_some(module)
        })
        .collect()
}

#[cfg(test)]
fn gpu_eligible(state: &SemanticState, enabled: &[&str]) -> bool {
    let character_ok = matches!(
        state.character(),
        RenderingCharacter::Sigmoid
            | RenderingCharacter::AgX
            | RenderingCharacter::Filmic
            | RenderingCharacter::BaseCurve
    );
    character_ok
        && state
            .required_modules()
            .iter()
            .chain(enabled)
            .all(|module| gpu_plan_module(module))
}

#[cfg(test)]
fn gpu_plan_module(module: &str) -> bool {
    matches!(
        module,
        "rawprepare"
            | "temperature"
            | "highlights"
            | "demosaic"
            | "denoiseprofile"
            | "rotatepixels"
            | "lens"
            | "flip"
            | "exposure"
            | "toneequal"
            | "crop"
            | "colorin"
            | "channelmixerrgb"
            | "sharpen"
            | "colorequal"
            | "colorbalancergb"
            | "rgbcurve"
            | "basecurve"
            | "sigmoid"
            | "agx"
            | "filmicrgb"
            | "shadhi"
            | "bilat"
            | "colorout"
            | "gamma"
            | "finalscale"
    )
}

/// An error in the inner result rejects the GPU path. Failure to restore a
/// modified module is an outer error because the bridge would render that edit.
#[cfg(test)]
fn tap(
    engine: &Engine,
    id: ImageId,
    key: &PrefixKey,
    exposure_enabled: bool,
) -> Result<Result<ImageF32, String>, String> {
    let size = RenderSize::Fit(key.fit.0, key.fit.1);
    if exposure_enabled {
        engine
            .set_enabled(id, "exposure", false)
            .map_err(|e| e.to_string())?;
    }
    let source = engine.render_until(id, "pre:exposure", size);
    if exposure_enabled {
        engine
            .set_enabled(id, "exposure", true)
            .map_err(|e| e.to_string())?;
    }
    Ok(source.map_err(|e| e.to_string()))
}

/// Check that the requested tap is actually in the mapper's working space.
/// Darktable's export filter stops in *pipe* order, independent of history
/// order. The mapper boundary also supplies the final Fit orientation.
#[cfg(test)]
fn qualify_working(
    engine: &Engine,
    id: ImageId,
    key: &PrefixKey,
    source: &ImageF32,
    enabled: &[&str],
) -> Result<Result<ImageF32, String>, String> {
    // Reject incompatible profiles before paying for the reference render.
    if !enabled.contains(&"channelmixerrgb") || engine.get_param(id, "colorin", "type_work").ok() != Some(4.0) {
        return Ok(Err("incompatible working profile or missing channel mixer".into()));
    }
    let modules: Vec<_> = ["exposure", "sigmoid"]
        .into_iter()
        .filter(|m| enabled.contains(m))
        .collect();
    let set = |op, enable| {
        engine
            .set_enabled(id, op, enable)
            .map_err(|e| e.to_string())
    };
    for (i, module) in modules.iter().enumerate() {
        if let Err(err) = set(module, false) {
            for earlier in &modules[..i] {
                set(earlier, true)?;
            }
            return Ok(Err(err));
        }
    }
    let result = engine.render_until(id, "pre:sigmoid", RenderSize::Fit(key.fit.0, key.fit.1));
    let mut restore = Ok(());
    for module in modules {
        if let Err(err) = set(module, true) {
            restore = Err(err);
        }
    }
    restore?;
    let result = result.map_err(|e| e.to_string()).and_then(|reference| {
        if (0..8).any(|orientation| matches_orientation(source, &reference, orientation))
        {
            Ok(reference)
        } else {
            Err("pre:exposure differs from the oriented pre:sigmoid working image".into())
        }
    });
    Ok(result)
}

/// darktable flips input axes before transposing. Test all D4 permutations
/// against its actual Fit frame, including when the parameter selects EXIF.
#[cfg(test)]
fn matches_orientation(source: &ImageF32, reference: &ImageF32, flip: u32) -> bool {
    let (w, h) = (source.w as usize, source.h as usize);
    let (out_w, out_h) = if flip & 4 == 0 { (w, h) } else { (h, w) };
    if source.channels != 4
        || reference.channels != 4
        || (out_w, out_h) != (reference.w as usize, reference.h as usize)
    {
        return false;
    }
    reference.data.chunks_exact(4).enumerate().all(|(i, dst)| {
        let (x, y) = (i % out_w, i / out_w);
        let (x, y) = if flip & 4 == 0 { (x, y) } else { (y, x) };
        let x = if flip & 2 == 0 { x } else { w - 1 - x };
        let y = if flip & 1 == 0 { y } else { h - 1 - y };
        let src = &source.data[(y * w + x) * 4..][..4];
        src.iter().zip(dst).all(|(a, b)| a.to_bits() == b.to_bits())
    })
}

#[cfg(test)]
fn exposure_data(engine: &Engine, id: ImageId, enabled: bool) -> Result<Exposure, String> {
    if !enabled {
        return Ok(Exposure::from_committed(0.0, 0.0, 50.0, -4.0, false));
    }
    let get = |field: &str| {
        engine
            .get_param(id, "exposure", field)
            .map_err(|e| e.to_string())
    };
    if get("mode")? != 0.0
        || get("compensate_exposure_bias")? != 0.0
        || get("compensate_hilite_pres")? != 0.0
    {
        return Err("exposure needs committed darktable parameters".into());
    }
    Ok(Exposure::from_committed(
        get("black")? as f32,
        get("exposure")? as f32,
        50.0,
        -4.0,
        false,
    ))
}

#[cfg(test)]
pub(super) fn sigmoid_data(state: &SemanticState) -> Sigmoid {
    let p = RenderingCharacter::Sigmoid.params();
    let n = |index: usize| state.rendering_value(&p[index]) as f32;
    lx_op_sigmoid::commit_params(&SigmoidParams {
        middle_grey_contrast: n(0),
        contrast_skewness: n(1),
        color_processing: n(2) as i32,
        hue_preservation: n(3),
        base_primaries: n(4) as i32,
        red_inset: n(5),
        red_rotation: n(6),
        green_inset: n(7),
        green_rotation: n(8),
        blue_inset: n(9),
        blue_rotation: n(10),
        purity: n(11),
        display_black_target: n(12),
        display_white_target: n(13),
    })
}

#[cfg(test)]
fn passes_display_gate(diff: &ErrorStats) -> bool {
    diff.max_abs <= 1.0 && diff.p999 == 0.0 && diff.de_max_x100 <= 0.5 && diff.de_p999_x100 <= 0.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_frames_materialize_their_own_pixels_once_in_any_order() {
        let frame = |value| PhotoFrame::native_resident(1, 1, move || {
            Arc::new(ImageF32::new(1, 1, 4, vec![value; 4]).unwrap())
        });
        let older = frame(0.25);
        let newer = frame(0.75);
        assert_eq!(newer.rgb((0, 0)), [0.75; 3]);
        assert_eq!(older.rgb((0, 0)), [0.25; 3]);
        assert!(Arc::ptr_eq(&older.linear(), &older.linear()));
    }

    #[test]
    fn mapped_checkpoint_is_keyed_by_upstream_edits() {
        let mut state = SemanticState::default();
        let initial = MappedKey::new(&state, (1600, 1600));
        let mut grade = lx_grade::GradeV1::default();
        grade.handles[0].radius = 0.5;
        state.set_live_grade(grade);
        assert!(initial == MappedKey::new(&state, (1600, 1600)));
        assert!(initial != MappedKey::new(&state, (6016, 6016)));
        state.set(ControlId::Exposure, 0.5);
        assert!(initial != MappedKey::new(&state, (1600, 1600)));
        state.set(ControlId::Exposure, 0.0);
        for id in lx_semantic::presence::IDS {
            state.set(id, 40.0);
            assert!(initial != MappedKey::new(&state, (1600, 1600)));
            state.set(id, 0.0);
            assert!(initial == MappedKey::new(&state, (1600, 1600)));
        }
        let mut geometry = state.geometry();
        geometry.set_crop([0.1, 0.1, 0.9, 0.9]);
        state.set_geometry(geometry);
        assert!(initial != MappedKey::new(&state, (1600, 1600)));
        state.set_geometry(lx_semantic::geometry::Edit::default());
        assert!(initial == MappedKey::new(&state, (1600, 1600)));
        let mut last = initial;
        let mut changes = |state: &SemanticState| {
            let key = MappedKey::new(state, (1600, 1600));
            assert!(key != last);
            last = key;
        };
        state.set_camera_profile(Some([1; 32]));
        changes(&state);
        state.set_camera_profile_curve(false);
        changes(&state);
        let mut look = lx_semantic::LookEdit { hash: [2; 32], cube: false, amount: None, base: None };
        state.set_look(Some(look));
        changes(&state);
        look.amount = Some(50.0);
        state.set_look(Some(look));
        changes(&state);
        state.set_lens_profile(Some([3; 32]));
        changes(&state);
        let mut options = state.lens_options;
        options.vignetting = false;
        state.set_lens_options(options);
        changes(&state);
        options.automatic = true;
        state.set_lens_options(options);
        changes(&state);
    }

    #[test]
    fn mapped_inspector_and_materialized_image_include_grade() {
        let source = Arc::new(ImageF32::new(1, 1, 4, vec![0.1, 0.1, 0.1, 0.0]).unwrap());
        let mut grade = lx_grade::GradeV1::default();
        grade.handles[1].radius = 0.5;
        let frame = PhotoFrame::mapped(source.clone(), grade);
        let rgb = frame.rgb((0, 0));
        assert_ne!(rgb, [0.1; 3]);
        assert_eq!(rgb, frame.linear().data[..3]);
        assert_eq!(source.data, [0.1, 0.1, 0.1, 0.0]);
    }

    #[test]
    #[ignore = "explicit offscreen synthetic presentation timing; tiny before Fit and full"]
    fn mapped_gpu_software_presentation() {
        let (w, h) = match std::env::var("LX_GRADE_GPU_SIZE").as_deref() {
            Ok("fit") => (1600, 1069),
            Ok("full") => (6016, 4021),
            _ => (8, 8),
        };
        let data = (0..w*h).flat_map(|i| {
            let x = 0.01 + (i % 64) as f32 / 100.0;
            [x, x * 0.8, x * 0.6, 0.0]
        }).collect();
        let source = Arc::new(ImageF32::new(w, h, 4, data).unwrap());
        let mut hybrid = Hybrid::new();
        assert!(hybrid.ensure_pipe().unwrap());
        hybrid.pipe.as_mut().unwrap().upload_mapped_image(&source).unwrap();
        let mut headless = crate::headless::Headless::new().unwrap();
        headless.ui.set_has_image(true);
        headless.ui.set_photo_width(w as i32);
        headless.ui.set_photo_height(h as i32);
        let mut grade = lx_grade::GradeV1::default();
        for (rev, hue) in [90.0, 120.0, 150.0, 180.0, 210.0, 240.0].into_iter().enumerate() {
            grade.handles[0].hue = hue;
            grade.handles[0].radius = 0.5;
            let start = Instant::now();
            let frame = hybrid.render_mapped(RenderReq { rev: rev as u64, full: false }, source.clone(), grade, start).unwrap();
            let image_start = Instant::now();
            headless.ui.set_canvas_image(slint::Image::from_rgba8(frame.pixels));
            let image_ms = image_start.elapsed();
            let repaint_start = Instant::now();
            headless.repaint();
            eprintln!("synthetic app {w}x{h} hue={hue}: {:?}, handoff {image_ms:?}, repaint {:?}, total {:?}", frame.info, repaint_start.elapsed(), start.elapsed());
        }
    }

    #[test]
    #[ignore = "explicit synthetic GPU presentation timing; tiny before Fit and full"]
    fn mapped_gpu_texture_presentation() {
        let headless = crate::headless::GpuHeadless::new().unwrap();
        let core = headless.core.clone();
        let ui = &headless.ui;
        let (w, h) = match std::env::var("LX_GRADE_GPU_SIZE").as_deref() {
            Ok("fit") => (1600, 1069),
            Ok("full") => (6016, 4021),
            _ => (8, 8),
        };
        let data = (0..w*h).flat_map(|i| {
            let x = 0.01 + (i % 64) as f32 / 100.0;
            [x, x * 0.8, x * 0.6, 0.0]
        }).collect();
        let source = Arc::new(ImageF32::new(w, h, 4, data).unwrap());
        let mut hybrid = Hybrid::new();
        hybrid.pipe = Some(GpuPipe::with_core(core.clone()).unwrap());
        hybrid.present_texture = true;
        hybrid.pipe.as_mut().unwrap().upload_mapped_image(&source).unwrap();
        ui.set_has_image(true);
        ui.set_photo_width(w as i32);
        ui.set_photo_height(h as i32);
        let mut grade = lx_grade::GradeV1::default();
        for (rev, hue) in [90.0, 120.0, 150.0, 180.0, 210.0, 240.0].into_iter().enumerate() {
            grade.handles[0].hue = hue;
            grade.handles[0].radius = 0.5;
            let start = Instant::now();
            let frame = hybrid.render_mapped(RenderReq { rev: rev as u64, full: false }, source.clone(), grade, start).unwrap();
            assert_eq!(frame.info.readback_bytes, 0);
            ui.set_canvas_image(slint::Image::try_from(frame.texture.unwrap()).unwrap());
            let paint_start = Instant::now();
            let paint = headless.repaint_timed().unwrap();
            eprintln!("GPU Slint synthetic {w}x{h} hue={hue}: {:?}, paint {:?}, total {:?}, {paint:?}", frame.info, paint_start.elapsed(), start.elapsed());
        }
    }

    #[test]
    fn flip_orientation_uses_darktable_input_axis_bits() {
        let image = |w, h, values: &[f32]| {
            ImageF32::new(w, h, 4, values.iter().flat_map(|&v| [v; 4]).collect()).unwrap()
        };
        let src = image(3, 2, &[1., 2., 3., 4., 5., 6.]);
        let expected = [
            [1., 2., 3., 4., 5., 6.],
            [4., 5., 6., 1., 2., 3.],
            [3., 2., 1., 6., 5., 4.],
            [6., 5., 4., 3., 2., 1.],
            [1., 4., 2., 5., 3., 6.],
            [4., 1., 5., 2., 6., 3.],
            [3., 6., 2., 5., 1., 4.],
            [6., 3., 5., 2., 4., 1.],
        ];
        for (bits, pixels) in expected.iter().enumerate() {
            let (w, h) = if bits < 4 { (3, 2) } else { (2, 3) };
            let reference = image(w, h, pixels);
            assert!(
                matches_orientation(&src, &reference, bits as u32),
                "bits={bits}"
            );
            assert!(
                !matches_orientation(&src, &reference, (bits ^ 1) as u32),
                "bits={bits}"
            );
        }
    }

    #[test]
    fn semantic_routing_checks_the_character_and_all_enabled_modules() {
        let baseline = SemanticState::default();
        let mut state = baseline.clone();
        let native = ["exposure", "sigmoid", "flip", "channelmixerrgb"];
        assert!(gpu_eligible(&state, &native));
        state.set(ControlId::Exposure, 1.0);
        state.set(ControlId::Temp, 10.0);
        assert!(gpu_eligible(&state, &native));
        for control in [
            ControlId::Contrast,
            ControlId::Saturation,
            ControlId::Vibrance,
            ControlId::Highlights,
            ControlId::Shadows,
            ControlId::Whites,
            ControlId::Blacks,
        ] {
            state.set(control, 10.0);
            assert!(gpu_eligible(&state, &native), "{control:?}");
            state.set(control, 0.0);
            assert!(gpu_eligible(&state, &native), "{control:?} reset");
        }
        assert!(gpu_eligible(&state, &["sigmoid", "colorequal"]));
        assert!(gpu_eligible(&state, &["sigmoid", "sharpen"]));
        for character in [
            RenderingCharacter::AgX,
            RenderingCharacter::Filmic,
            RenderingCharacter::BaseCurve,
        ] {
            state.set_character(character);
            assert!(gpu_eligible(&state, &native), "{character:?}");
        }
        let enabled = enabled_modules("0\t1\tsigmoid\n1\t1\tsharpen\n2\t0\tsharpen\n");
        assert_eq!(enabled, ["sigmoid"]);
    }
}
