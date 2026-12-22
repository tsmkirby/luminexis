use super::*;
use lx_history::History;
use lx_pipe::{raw_input::{self, RawSource}, raw_prefix};
use std::borrow::Cow;
use std::path::Path;

pub(super) struct Document {
    pub source: Arc<RawSource>,
    history: History,
    applier: Applier,
    pub baseline: SemanticState,
    mask_base: Option<(FitBounds, SemanticState, Arc<ImageF32>)>,
    gpu_cache: raw_prefix::NativeGpuSourceCache,
    presence_preview: raw_prefix::PresencePreview,
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, String> {
        let extension = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
        let source = if matches!(extension.as_deref(), Some("jpg" | "jpeg" | "png" | "tif" | "tiff")) {
            open_ldr(path)?
        } else {
            raw_input::open(path, lx_par::threads()).map_err(|error| error.to_string())?
        };
        let source = Arc::new(source);
        let mut history = source.history(Default::default()).map_err(|e| e.to_string())?;
        let (applier, baseline) = Applier::prepare_history(&mut history)?;
        Ok(Self { source, history, applier, baseline, mask_base: None, gpu_cache: Default::default(), presence_preview: Default::default() })
    }

    pub fn ungraded(&mut self, state: &SemanticState, fit: Option<FitBounds>) -> Result<ImageF32, String> {
        self.applier.apply_history(&mut self.history, state)?;
        let history = self.render_history(state, false)?;
        raw_prefix::render_stock(&self.source, &history, fit.map(|(w, h)| [w, h]))
    }

    fn extent(&self) -> FitBounds {
        let [left, top, right, bottom] = self.source.input.crop;
        (self.source.input.width - left - right, self.source.input.height - top - bottom)
    }

    fn scale(&self, image: &ImageF32) -> f32 {
        let (w, h) = self.extent();
        (image.w.max(image.h) as f32 / w.max(h) as f32).min(1.0)
    }

    fn render(
        &mut self, state: &SemanticState, fit: Option<FitBounds>, export: bool,
    ) -> Result<PhotoFrame, String> {
        let mut sharpen = sharpen::Edit::new(state);
        if export {
            sharpen.output = lx_pipe::sharpening::Output::Image;
        }
        let grade = sharpen.grade(state);
        let defringe = crate::masks::has_defringe(state);
        if crate::masks::native::needed(&state.mask_layers) {
            self.applier.apply_history(&mut self.history, state)?;
            let history = self.render_history(state, true)?;
            let mut image = raw_prefix::render_stock(&self.source, &history, fit.map(|(w, h)| [w, h]))?;
            if sharpen.active() {
                image = sharpen.develop(&image, self.scale(&image), grade);
            } else if !grade.is_identity() {
                let mut data = vec![0.0; image.data.len()];
                lx_grade::process(&image.data, &mut data, &grade);
                image.data = data;
            }
            if defringe {
                let corrected = crate::masks::apply_defringe(
                    &image, state, self.scale(&image), &mut Default::default(),
                )?;
                return Ok(PhotoFrame::native(corrected, Some(Arc::new(image))));
            }
            return Ok(PhotoFrame::native(image, None));
        }
        let image = if sharpen.active() {
            let image = self.ungraded(state, fit)?;
            sharpen.develop(&image, self.scale(&image), grade)
        } else {
            self.applier.apply_history(&mut self.history, state)?;
            let history = self.render_history(state, false)?;
            raw_prefix::render_with_colorout_input(
                &self.source, &history, fit.map(|(w, h)| [w, h]), |lab| Self::grade_lab(lab, &grade),
            )?
        };
        self.finish_photo(image, state)
    }

    fn grade_lab(lab: &mut Vec<f32>, grade: &lx_grade::GradeV1) {
        if !grade.is_identity() {
            let mut graded = vec![0.0; lab.len()];
            lx_grade::process_colorout_lab(lab, &mut graded, grade);
            *lab = graded;
        }
    }

    fn finish_photo(&self, mut image: ImageF32, state: &SemanticState) -> Result<PhotoFrame, String> {
        let defringe = crate::masks::has_defringe(state);
        let scale = self.scale(&image);
        let mut guide = if defringe {
            let corrected = crate::masks::apply_defringe(&image, state, scale, &mut Default::default())?;
            Some(Arc::new(std::mem::replace(&mut image, corrected)))
        } else {
            None
        };
        if crate::masks::active(&state.mask_layers) {
            let composed = if defringe {
                crate::masks::apply_cached(&image, &state.mask_layers, scale, &mut Default::default())?
            } else {
                crate::masks::apply(&image, &state.mask_layers)?
            };
            let base = std::mem::replace(&mut image, composed);
            if guide.is_none() {
                guide = Some(Arc::new(base));
            }
        }
        Ok(PhotoFrame::native(image, guide))
    }

    pub fn frame(
        &mut self, state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        let start = Instant::now();
        let photo = Arc::new(self.render(state, Some(fit), false)?);
        Ok(Self::encode(photo, q, lut, start))
    }

    pub fn fit_readback(
        &mut self, hybrid: &mut Hybrid, state: &SemanticState,
        q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        // Preview and committed pixels must agree when capture sharpening is active.
        if sharpen::Edit::new(state).active()
            && !crate::masks::has_defringe(state)
            && !crate::masks::native::needed(&state.mask_layers)
            && !crate::masks::active(&state.mask_layers)
            && !crate::masks::has_brush(&state.mask_layers)
        {
            return hybrid.native_sharpened_fit(state, q, lut, fit, self.extent(), false, || {
                self.ungraded(state, Some(fit))
            });
        }
        self.frame(state, q, lut, fit)
    }

    pub fn canvas(
        &mut self, hybrid: &mut Hybrid, gpu: Option<&mut native_gpu::PreparedGpu>,
        state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        if lx_semantic::presence::active(state) {
            return self.presence_frame(gpu.map(|gpu| &mut gpu.pipe), state, q, lut, fit);
        }
        if crate::masks::native::needed(&state.mask_layers) || crate::masks::has_defringe(state) {
            return self.frame(state, q, lut, fit);
        }
        if !crate::masks::active(&state.mask_layers) && !crate::masks::has_brush(&state.mask_layers) {
            if sharpen::Edit::new(state).active() {
                return hybrid.native_sharpened_fit(state, q, lut, fit, self.extent(), true, || {
                    self.ungraded(state, Some(fit))
                });
            }
            let start = Instant::now();
            if let Some(photo) = self.vulkan(gpu, state, Some(fit))? {
                let mut frame = Self::encode(photo, q, lut, start);
                frame.info.gpu = true;
                frame.info.readback_bytes = u64::from(frame.px.0) * u64::from(frame.px.1) * 16;
                return Ok(frame);
            }
            return self.frame(state, q, lut, fit);
        }
        let start = Instant::now();
        let mut global = state.clone();
        global.mask_layers.clear();
        let source = match &self.mask_base {
            Some((bounds, previous, source)) if *bounds == fit
                && crate::controller::same_edit(previous, &global)
                && previous.sharpening_preview() == global.sharpening_preview() => source.clone(),
            _ => {
                let source = self.render(&global, Some(fit), false)?.linear();
                self.mask_base = Some((fit, global, source.clone()));
                source
            }
        };
        if let Some(frame) = hybrid.native_mask_frame(source.clone(), state, q, lut, start)? {
            return Ok(frame);
        }
        let image = crate::masks::apply(&source, &state.mask_layers)?;
        let photo = Arc::new(PhotoFrame::native(image, Some(source)));
        Ok(Self::encode(photo, q, lut, start))
    }

    fn encode(photo: Arc<PhotoFrame>, q: RenderReq, lut: &EncodeLut, start: Instant) -> Frame {
        let encoded = encode_frame(&photo.linear(), lut);
        let render_ms = start.elapsed().as_secs_f64() * 1000.0;
        Frame {
            rev: q.rev, full: q.full, px: (photo.w, photo.h), pixels: encoded.pixels,
            texture: None, render_ms, hash: encoded.hash, photo,
            info: FrameInfo { path: RenderPath::Native, render_ms, ..FrameInfo::default() },
        }
    }

    pub fn full(&mut self, state: &SemanticState) -> Result<Arc<PhotoFrame>, String> {
        self.render(state, None, false).map(Arc::new)
    }

    pub fn develop_full(
        &mut self, gpu: Option<&mut native_gpu::PreparedGpu>, state: &SemanticState,
    ) -> Result<Arc<PhotoFrame>, String> {
        if lx_semantic::presence::active(state) {
            return self.presence_full(gpu.map(|gpu| &mut gpu.pipe), state);
        }
        match self.vulkan(gpu, state, None)? {
            Some(photo) => Ok(photo),
            None => self.full(state),
        }
    }

    pub(super) fn presence_frame(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
        q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        let start = Instant::now();
        let Some((photo, readback)) = self.presence_photo(pipe, state, Some(fit))? else {
            return self.frame(state, q, lut, fit);
        };
        let mut frame = Self::encode(photo, q, lut, start);
        frame.info.gpu = readback != 0;
        frame.info.readback_bytes = readback;
        Ok(frame)
    }

    pub(super) fn presence_full(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
    ) -> Result<Arc<PhotoFrame>, String> {
        match self.presence_photo(pipe, state, None)? {
            Some((photo, _)) => Ok(photo),
            None => self.full(state),
        }
    }

    fn presence_photo(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
        fit: Option<FitBounds>,
    ) -> Result<Option<(Arc<PhotoFrame>, u64)>, String> {
        let Some(pipe) = pipe.filter(|_| lx_semantic::presence::active(state)) else {
            return Ok(None);
        };
        if crate::masks::native::needed(&state.mask_layers) {
            return Ok(None);
        }
        self.applier.apply_history(&mut self.history, state)?;
        let mut history = self.history.clone();
        crate::masks::native::append_global_presence(&mut history, state)?;
        let sharpen = sharpen::Edit::new(state);
        let grade = sharpen.grade(state);
        let (mut image, readback) = native_gpu::render_presence(
            pipe, &mut self.presence_preview, &self.source, &self.history, &history, fit, |lab| {
                if !sharpen.active() {
                    Self::grade_lab(lab, &grade);
                }
            },
        )?;
        if sharpen.active() {
            image = sharpen.develop(&image, self.scale(&image), grade);
        }
        Ok(Some((Arc::new(self.finish_photo(image, state)?), readback)))
    }

    fn vulkan(
        &mut self, gpu: Option<&mut native_gpu::PreparedGpu>, state: &SemanticState,
        fit: Option<FitBounds>,
    ) -> Result<Option<Arc<PhotoFrame>>, String> {
        let Some(gpu) = gpu else { return Ok(None) };
        // The graph returns display-ready Rec.2020. Grade requires the earlier
        // Lab boundary, and per-instance masks and sharpening have CPU paths.
        if !state.mask_layers.is_empty() || !state.live_grade().is_identity()
            || sharpen::Edit::new(state).active()
            || crate::masks::has_defringe(state)
            || lx_semantic::presence::active(state)
        {
            return Ok(None);
        }
        self.applier.apply_history(&mut self.history, state)?;
        match self.gpu_cache.render_shared(
            &mut gpu.pipe, &self.source, &self.history, fit.map(|(w, h)| [w, h]), None,
        ) {
            Ok(image) => Ok(Some(Arc::new(PhotoFrame::native_shared(image, None)))),
            Err(error) => {
                if std::env::var_os("LX_PIPELINE_PROBE_GPU_TIMINGS").is_some() {
                    eprintln!("Native Vulkan Develop: {error}");
                }
                Ok(None)
            }
        }
    }

    fn render_history(&self, state: &SemanticState, masked: bool) -> Result<Cow<'_, History>, String> {
        if !masked && !lx_semantic::presence::active(state) {
            return Ok(Cow::Borrowed(&self.history));
        }
        // Render-only instances must disappear when an adjustment returns to zero.
        let mut history = self.history.clone();
        if masked {
            crate::masks::native::append(&self.source, &mut history, &state.mask_layers)?;
        }
        crate::masks::native::append_global_presence(&mut history, state)?;
        Ok(Cow::Owned(history))
    }

    pub fn export(
        path: &Path, state: Option<&SemanticState>, settings: &crate::export::Settings,
    ) -> crate::export::Result<(ImageF32, Vec<u8>)> {
        let mut doc = Self::open(path)?;
        let baseline = doc.baseline.clone();
        let state = state.unwrap_or(&baseline);
        let masked = crate::masks::native::needed(&state.mask_layers);
        let sharpened = sharpen::Edit::new(state).controls.amount != 0.0;
        if sharpened || crate::masks::has_defringe(state) || (!masked && crate::masks::active(&state.mask_layers)) {
            let photo = doc.render(state, None, true)?;
            return crate::export::finish_linear_rec2020(
                Arc::unwrap_or_clone(photo.linear()), settings, None, &Default::default(),
            );
        }
        doc.applier.apply_history(&mut doc.history, state)?;
        let history = doc.render_history(state, masked)?;
        crate::export::render_native_export(&doc.source, &history, state.live_grade(), settings)
    }
}

fn open_ldr(path: &Path) -> Result<RawSource, String> {
    use image::ImageDecoder;
    let decode = || -> Result<RawSource, Box<dyn std::error::Error>> {
        let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
        let profile = decoder.icc_profile()?;
        let orientation = decoder.orientation()?.to_exif();
        let pixels = image::DynamicImage::from_decoder(decoder)?.into_rgba32f();
        let (w, h) = pixels.dimensions();
        let image = ImageF32::new(w, h, 4, pixels.into_raw())?;
        Ok(RawSource::from_ldr_raster(image, orientation, profile)?)
    };
    decode().map_err(|error| error.to_string())
}
