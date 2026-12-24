use super::*;
use lx_history::History;
use lx_pipe::{raw_input::{self, RawSource}, raw_prefix};
use std::borrow::Cow;
use std::path::Path;
use std::time::Instant;

pub(super) struct Document {
    pub source: Arc<RawSource>,
    history: History,
    applier: Applier,
    pub baseline: SemanticState,
    mask_base: Option<(FitBounds, SemanticState, Arc<ImageF32>)>,
    gpu_cache: raw_prefix::NativeGpuSourceCache,
    stock_cache: raw_prefix::StockCache,
    presence_preview: raw_prefix::PresencePreview,
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, String> {
        let start = Instant::now();
        let source = Arc::new(open_source(path)?);
        if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
            eprintln!("lx-native open_source={:?}", start.elapsed());
        }
        Self::from_source(source)
    }

    fn from_source(source: Arc<RawSource>) -> Result<Self, String> {
        let mut history = source.history(Default::default()).map_err(|e| e.to_string())?;
        let (applier, baseline) = Applier::prepare_history(&mut history)?;
        Ok(Self {
            source, history, applier, baseline, mask_base: None,
            gpu_cache: Default::default(), stock_cache: Default::default(),
            presence_preview: Default::default(),
        })
    }

    pub fn cache_counts(&self) -> (u64, u64, u64) {
        (self.stock_cache.raw_renders, self.stock_cache.demosaic_renders, self.stock_cache.prefix_renders)
    }

    /// darktable's white-balance menu for this image: the camera's own presets and its daylight gains.
    pub fn wb_menu(&self) -> lx_pipe::wb_menu::WbMenuData {
        lx_pipe::wb_menu::menu(&self.source)
    }

    fn stamp_cache(&self, mut frame: Frame) -> Frame {
        if frame.info.gpu {
            let uploads = self.gpu_cache.mosaic_uploads();
            frame.info.raw_renders = uploads;
            frame.info.demosaic_renders = uploads;
            frame.info.prefix_renders = 0;
            frame.info.prefix_uploads = 0;
        } else {
            let (raw, demosaic, prefix) = self.cache_counts();
            frame.info.raw_renders = raw;
            frame.info.demosaic_renders = demosaic;
            frame.info.prefix_renders = prefix;
        }
        frame
    }

    fn render_cached_stock_shared(
        &mut self, history: &History, fit: Option<FitBounds>,
    ) -> Result<Arc<ImageF32>, String> {
        raw_prefix::render_stock_cached_shared(
            &mut self.stock_cache, &self.source, history, fit.map(|(w, h)| [w, h]),
        )
    }

    pub fn ungraded(&mut self, state: &SemanticState, fit: Option<FitBounds>) -> Result<ImageF32, String> {
        Ok(Arc::unwrap_or_clone(self.ungraded_shared(state, fit)?))
    }

    pub fn ungraded_shared(
        &mut self, state: &SemanticState, fit: Option<FitBounds>,
    ) -> Result<Arc<ImageF32>, String> {
        self.applier.apply_history(&mut self.history, state)?;
        let started = Instant::now();
        // Borrow the applied history on the common Fit path. Cloning it on every
        // drag was the P8-31 `into_owned` cost; a naive Cow borrow hit E0502.
        let image = if !lx_semantic::presence::active(state) && !state.geometry().changes_pixels() {
            raw_prefix::render_stock_cached_shared(
                &mut self.stock_cache, &self.source, &self.history, fit.map(|(w, h)| [w, h]),
            )?
        } else {
            let history = Self::render_history(&self.source, &self.history, state, false)?.into_owned();
            self.render_cached_stock_shared(&history, fit)?
        };
        if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
            eprintln!(
                "lx-app gap stock {} {:.2} ms",
                fit.map(|(w, h)| format!("{w}x{h}")).unwrap_or_else(|| "full".into()),
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        Ok(image)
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
        if self.uses_mask_history(state)? {
            self.applier.apply_history(&mut self.history, state)?;
            let history = Self::render_history(&self.source, &self.history, state, true)?.into_owned();
            let stock = self.render_cached_stock_shared(&history, fit)?;
            let image = if sharpen.active() {
                sharpen.develop(&stock, self.scale(&stock), grade)
            } else if !grade.is_identity() {
                let mut data = vec![0.0; stock.data.len()];
                lx_grade::process(&stock.data, &mut data, &grade);
                ImageF32 { w: stock.w, h: stock.h, channels: stock.channels, data }
            } else {
                return if defringe {
                    let corrected = crate::masks::apply_defringe(
                        &stock, state, self.scale(&stock), &mut Default::default(),
                    )?;
                    Ok(PhotoFrame::native(corrected, Some(stock)))
                } else {
                    Ok(PhotoFrame::native_shared(stock, None))
                };
            };
            if defringe {
                let corrected = crate::masks::apply_defringe(
                    &image, state, self.scale(&image), &mut Default::default(),
                )?;
                return Ok(PhotoFrame::native(corrected, Some(Arc::new(image))));
            }
            return Ok(PhotoFrame::native(image, None));
        }
        if !sharpen.active() && grade.is_identity() && !crate::masks::has_defringe(state)
            && !crate::masks::active(&state.mask_layers)
        {
            return Ok(PhotoFrame::native_shared(self.ungraded_shared(state, fit)?, None));
        }
        let image = if sharpen.active() {
            let image = self.ungraded_shared(state, fit)?;
            sharpen.develop(&image, self.scale(&image), grade)
        } else if grade.is_identity() {
            Arc::unwrap_or_clone(self.ungraded_shared(state, fit)?)
        } else {
            self.applier.apply_history(&mut self.history, state)?;
            let history = Self::render_history(&self.source, &self.history, state, false)?;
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
        let mut coverage = crate::masks::CoverageCache::default();
        if crate::masks::active(&state.mask_layers) {
            let composed = if defringe {
                crate::masks::apply_cached(&image, &state.mask_layers, scale, &mut Default::default())?
            } else {
                crate::masks::apply_cached(&image, &state.mask_layers, 1.0, &mut coverage)?
            };
            let base = std::mem::replace(&mut image, composed);
            if guide.is_none() {
                guide = Some(Arc::new(base));
            }
        }
        let mut frame = PhotoFrame::native(image, guide);
        frame.mask_coverage = (!defringe && crate::masks::active(&state.mask_layers)).then_some(coverage);
        Ok(frame)
    }

    pub fn frame(
        &mut self, state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        let start = Instant::now();
        let photo = Arc::new(self.render(state, Some(fit), false)?);
        Ok(self.stamp_cache(Self::encode(photo, q, lut, start)))
    }

    pub fn fit_readback(
        &mut self, hybrid: &mut Hybrid, mut gpu: Option<&mut native_gpu::PreparedGpu>,
        state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        let start = Instant::now();
        if lx_semantic::presence::active(state) {
            if let Some(frame) = self.presence_gpu_frame(gpu.as_mut().map(|gpu| &mut gpu.pipe), state, q, lut, fit)? {
                return Ok(self.stamp_cache(frame));
            }
            log_cpu_fallback("Fit readback Presence", "Presence GPU path unavailable");
        }
        if !self.uses_mask_history(state)? && crate::masks::active(&state.mask_layers) {
            // The GPU history alone omits raster-only overlays on advice tiles.
            return self.frame(state, q, lut, fit);
        }
        if let Some(photo) = self.vulkan(gpu, state, Some(fit))? {
            let frame = Self::encode_vulkan(photo, q, lut, start);
            return Ok(self.stamp_cache(frame));
        }
        // Preview and committed pixels must agree when capture sharpening is active.
        if sharpen::Edit::new(state).active()
            && !crate::masks::has_defringe(state)
            && !crate::masks::native::needed(&state.mask_layers)
            && !crate::masks::active(&state.mask_layers)
            && !crate::masks::has_brush(&state.mask_layers)
        {
            match hybrid.native_sharpened_fit(state, q, lut, fit, self.extent(), false, || {
                self.ungraded_shared(state, Some(fit))
            }) {
                Ok(frame) => return Ok(self.stamp_cache(frame)),
                Err(error) => log_cpu_fallback("Fit readback", &error),
            }
        }
        self.frame(state, q, lut, fit)
    }

    pub fn canvas(
        &mut self, hybrid: &mut Hybrid, gpu: Option<&mut native_gpu::PreparedGpu>,
        state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        if let Err(error) = crate::library_viewport::poll_shared_device() {
            log_cpu_fallback("Fit device", &error);
            return self.frame(state, q, lut, fit);
        }
        let result = self.canvas_on_device(hybrid, gpu, state, q, lut, fit);
        // A loss during submission can leave an apparently valid texture.
        // Discard it and replay this same revision using the CPU.
        if let Err(error) = crate::library_viewport::check_shared_device() {
            log_cpu_fallback("Fit device", &error);
            return self.frame(state, q, lut, fit);
        }
        result
    }

    fn canvas_on_device(
        &mut self, hybrid: &mut Hybrid, mut gpu: Option<&mut native_gpu::PreparedGpu>,
        state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        if lx_semantic::presence::active(state) {
            if let Some(frame) = self.presence_gpu_frame(gpu.as_mut().map(|gpu| &mut gpu.pipe), state, q, lut, fit)? {
                return Ok(self.stamp_cache(frame));
            }
            log_cpu_fallback("Fit Presence", "Presence GPU path unavailable");
        }
        let overlay = !self.uses_mask_history(state)?
            && (crate::masks::active(&state.mask_layers) || crate::masks::has_brush(&state.mask_layers));
        if overlay {
            let start = Instant::now();
            let mut global = state.clone();
            global.mask_layers.clear();
            let source = match &self.mask_base {
                Some((bounds, previous, source)) if *bounds == fit
                    && crate::controller::same_edit(previous, &global)
                    && previous.sharpening_preview() == global.sharpening_preview() => source.clone(),
                _ => {
                    let source = match self.vulkan(gpu, &global, Some(fit))? {
                        Some(photo) => photo.linear(),
                        None => self.render(&global, Some(fit), false)?.linear(),
                    };
                    self.mask_base = Some((fit, global, source.clone()));
                    source
                }
            };
            match hybrid.native_mask_frame(source.clone(), state, q, lut, start) {
                Ok(Some(frame)) => return Ok(self.stamp_cache(frame)),
                Ok(None) => {}
                Err(error) => log_cpu_fallback("Fit masks", &error),
            }
            let mut coverage = crate::masks::CoverageCache::default();
            let image = crate::masks::apply_cached(&source, &state.mask_layers, 1.0, &mut coverage)?;
            let mut photo = PhotoFrame::native(image, Some(source));
            photo.mask_coverage = Some(coverage);
            let photo = Arc::new(photo);
            return Ok(self.stamp_cache(Self::encode(photo, q, lut, start)));
        }
        let start = Instant::now();
        if let Some(gpu) = gpu.as_mut() {
            let resident_live = !q.full
                && crate::library_viewport::has_shared_device()
                && !crate::masks::has_defringe(state);
            if resident_live {
                if let Some(photo) = self.vulkan_resident(gpu, state, Some(fit))? {
                    match Self::present_native_resident(gpu, photo, q, start) {
                        Ok(frame) => return Ok(self.stamp_cache(frame)),
                        Err(error) => log_cpu_fallback("Fit resident presentation", &error),
                    }
                }
            }
            if let Some(photo) = self.vulkan(Some(gpu), state, Some(fit))? {
                if !crate::masks::has_defringe(state) && crate::library_viewport::has_shared_device() {
                    match Self::present_native_resident(gpu, photo.clone(), q, start) {
                        Ok(frame) => return Ok(self.stamp_cache(frame)),
                        Err(error) => log_cpu_fallback("Fit resident presentation", &error),
                    }
                }
                let frame = self.present_vulkan(hybrid, photo, q, lut, start);
                return Ok(self.stamp_cache(frame));
            }
        } else if let Some(photo) = self.vulkan(None, state, Some(fit))? {
            let frame = self.present_vulkan(hybrid, photo, q, lut, start);
            return Ok(self.stamp_cache(frame));
        }
        if sharpen::Edit::new(state).active()
            && !crate::masks::has_defringe(state)
            && !crate::masks::native::needed(&state.mask_layers)
        {
            match hybrid.native_sharpened_fit(state, q, lut, fit, self.extent(), true, || {
                self.ungraded_shared(state, Some(fit))
            }) {
                Ok(frame) => return Ok(self.stamp_cache(frame)),
                Err(error) => log_cpu_fallback("Fit sharpening", &error),
            }
        }
        self.frame(state, q, lut, fit)
    }

    fn present_native_resident(
        gpu: &mut native_gpu::PreparedGpu, photo: Arc<PhotoFrame>, q: RenderReq, start: Instant,
    ) -> Result<Frame, String> {
        crate::library_viewport::check_shared_device()?;
        gpu.pipe.ensure_native_display().map_err(|error| error.to_string())?;
        let texture = gpu.pipe.display_texture().map_err(|error| error.to_string())?;
        crate::library_viewport::check_shared_device()?;
        let resident = photo.is_resident();
        let bytes = u64::from(photo.w) * u64::from(photo.h) * 16;
        let hash = if resident {
            gpu.pipe.display_hash().map_err(|error| error.to_string())?
        } else {
            super::fnv(&photo.linear().data)
        };
        let render_ms = start.elapsed().as_secs_f64() * 1e3;
        Ok(Frame {
            rev: q.rev, full: q.full, px: (photo.w, photo.h),
            pixels: slint::SharedPixelBuffer::new(0, 0), texture: Some(texture),
            render_ms, hash, photo,
            info: FrameInfo {
                path: RenderPath::Native, render_ms, gpu: true, readback_bytes: 0,
                hash_readback_bytes: if resident { 8 } else { 0 },
                linear_snapshot_bytes: if resident { bytes } else { 0 },
                ..FrameInfo::default()
            },
        })
    }

    fn present_vulkan(
        &self, hybrid: &mut Hybrid, photo: Arc<PhotoFrame>, q: RenderReq, lut: &EncodeLut, start: Instant,
    ) -> Frame {
        if crate::library_viewport::has_shared_device() {
            match hybrid.present_native_photo(photo.clone(), q, lut, start) {
                Ok(frame) => return frame,
                Err(error) => log_cpu_fallback("Fit presentation", &error),
            }
        }
        Self::encode_vulkan(photo, q, lut, start)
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

    fn encode_vulkan(photo: Arc<PhotoFrame>, q: RenderReq, lut: &EncodeLut, start: Instant) -> Frame {
        let mut frame = Self::encode(photo, q, lut, start);
        frame.info.gpu = true;
        frame.info.readback_bytes = u64::from(frame.px.0) * u64::from(frame.px.1) * 16;
        frame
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
        if !self.uses_mask_history(state)? && crate::masks::active(&state.mask_layers) {
            let mut global = state.clone();
            global.mask_layers.clear();
            if let Some(photo) = self.vulkan(gpu, &global, None)? {
                let source = photo.linear();
                let image = crate::masks::apply_cached(
                    &source, &state.mask_layers, 1.0, &mut Default::default(),
                )?;
                return Ok(Arc::new(PhotoFrame::native(image, Some(source))));
            }
            return self.full(state);
        }
        match self.vulkan(gpu, state, None)? {
            Some(photo) => Ok(photo),
            None => self.full(state),
        }
    }

    /// Render the visible Zoom or Loupe region from full-resolution pixels.
    ///
    /// The region is a crop of the full-resolution pipeline fed by the cached
    /// upstream stages, exactly as darktable's full pipe works at 100%: a real
    /// render of the visible region, never an upscaled Fit. Zoom output is one
    /// image pixel per screen pixel for the region, so a pan crops the resident
    /// texture instead of running the graph again.
    pub fn develop_view(
        &mut self, gpu: Option<&mut native_gpu::PreparedGpu>, state: &SemanticState,
        view: crate::worker::DetailView,
    ) -> Result<(Arc<PhotoFrame>, crate::worker::DetailRegion), String> {
        use crate::worker::{DETAIL_MARGIN, DetailRegion};
        let (full_w, full_h) = self.extent();
        let visible = view.visible([full_w as f32, full_h as f32]);
        let (norm, out_w, out_h) = if view.loupe.is_some() {
            (visible, crate::worker::LOUPE_PIXELS, crate::worker::LOUPE_PIXELS)
        } else {
            let (mx, my) = (visible[2] * DETAIL_MARGIN, visible[3] * DETAIL_MARGIN);
            let x = (visible[0] - mx).max(0.0);
            let y = (visible[1] - my).max(0.0);
            let norm = [
                x,
                y,
                (visible[0] + visible[2] + mx).min(1.0) - x,
                (visible[1] + visible[3] + my).min(1.0) - y,
            ];
            // The region's own pixel count: 100% zoom renders exactly the
            // pixels it shows, and the pan margin costs nothing extra.
            let out_w = (norm[2] * full_w as f32).round().max(1.0) as u32;
            let out_h = (norm[3] * full_h as f32).round().max(1.0) as u32;
            (norm, out_w, out_h)
        };
        let x = (norm[0] * full_w as f32).floor();
        let y = (norm[1] * full_h as f32).floor();
        let w = (norm[2] * full_w as f32).ceil().max(4.0);
        let h = (norm[3] * full_h as f32).ceil().max(4.0);
        let cx = (x / full_w as f32).clamp(0.0, 0.99);
        let cy = (y / full_h as f32).clamp(0.0, 0.99);
        let cw = ((x + w) / full_w as f32).clamp(cx + 0.01, 1.0);
        let ch = ((y + h) / full_h as f32).clamp(cy + 0.01, 1.0);
        lx_pipe::cancel::check()?;
        self.applier.apply_history(&mut self.history, state)?;
        let masked = self.uses_mask_history(state)?;
        let mut history = Self::render_history(&self.source, &self.history, state, masked)?.into_owned();
        // Default RAW history has no crop module. Add one so the visible
        // Zoom/Loupe region is taken from full-resolution pixels.
        history.add_module("crop").map_err(|error| error.to_string())?;
        let (cx, cy, cw, ch) = if history.get_param("crop", "cw").ok().is_some_and(|w| w < 0.999)
            || history.get_param("crop", "ch").ok().is_some_and(|h| h < 0.999)
        {
            let ux = history.get_param("crop", "cx").unwrap_or(0.0) as f32;
            let uy = history.get_param("crop", "cy").unwrap_or(0.0) as f32;
            let uw = history.get_param("crop", "cw").unwrap_or(1.0) as f32;
            let uh = history.get_param("crop", "ch").unwrap_or(1.0) as f32;
            (ux + cx * uw, uy + cy * uh, (cw * uw).max(0.01), (ch * uh).max(0.01))
        } else {
            (cx, cy, cw, ch)
        };
        history.set_enabled("crop", true).map_err(|error| error.to_string())?;
        history.set_param("crop", "cx", f64::from(cx)).map_err(|error| error.to_string())?;
        history.set_param("crop", "cy", f64::from(cy)).map_err(|error| error.to_string())?;
        history.set_param("crop", "cw", f64::from(cw)).map_err(|error| error.to_string())?;
        history.set_param("crop", "ch", f64::from(ch)).map_err(|error| error.to_string())?;
        let fit = Some((out_w, out_h));
        let photo = if let Some(gpu) = gpu {
            let display = self.display_controls(state, fit);
            match self.gpu_cache.render_shared_display(
                &mut gpu.pipe, &self.source, &history, fit.map(|(w, h)| [w, h]), display,
            ) {
                Ok(image) => Arc::new(PhotoFrame::native_shared(image, None)),
                Err(_) if lx_pipe::cancel::superseded_here() => return Err("superseded".into()),
                Err(_) => Arc::new(PhotoFrame::native(
                    raw_prefix::render_stock_cached(
                        &mut self.stock_cache, &self.source, &history, fit.map(|(w, h)| [w, h]),
                    )?,
                    None,
                )),
            }
        } else {
            Arc::new(PhotoFrame::native(
                raw_prefix::render_stock_cached(
                    &mut self.stock_cache, &self.source, &history, fit.map(|(w, h)| [w, h]),
                )?,
                None,
            ))
        };
        Ok((photo, DetailRegion { norm: [cx, cy, cw - cx, ch - cy], visible, extent: [full_w, full_h] }))
    }

    fn try_gpu_export_linear(
        &mut self, state: &SemanticState, gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
    ) -> Result<Option<Arc<ImageF32>>, String> {
        if lx_semantic::presence::active(state) {
            log_cpu_fallback("Export", "Presence stays on the CPU export path");
            return Ok(None);
        }
        if std::env::var("LX_GPU").as_deref() == Ok("off") {
            log_cpu_fallback("Export", "LX_GPU=off");
            return Ok(None);
        }
        let masked = self.uses_mask_history(state)?;
        self.applier.apply_history(&mut self.history, state)?;
        let history = Self::render_history(&self.source, &self.history, state, masked)?.into_owned();
        let eligibility = raw_prefix::gpu_history_eligibility(&history);
        if !eligibility.eligible {
            log_cpu_fallback(
                "Export",
                eligibility.reason.as_deref().unwrap_or("history is not GPU-plan eligible"),
            );
            return Ok(None);
        }
        let display = self.display_controls(state, None);
        let rendered = if let Some(pipe) = gpu {
            if masked {
                self.gpu_cache.render_shared_drawn_display(pipe, &self.source, &history, None, display)
            } else {
                self.gpu_cache.render_shared_display(pipe, &self.source, &history, None, display)
            }
        } else {
            match crate::export::with_export_pipe(|pipe| {
                if masked {
                    self.gpu_cache.render_shared_drawn_display(pipe, &self.source, &history, None, display)
                } else {
                    self.gpu_cache.render_shared_display(pipe, &self.source, &history, None, display)
                }
            }) {
                Ok(result) => result,
                Err(error) => {
                    log_cpu_fallback("Export", &error);
                    return Ok(None);
                }
            }
        };
        match rendered {
            Ok(image) => {
                eprintln!("Native Export: backend=gpu {}x{}", image.w, image.h);
                Ok(Some(image))
            }
            Err(error) => {
                let reason = crate::errors::readable_gpu(&error);
                log_cpu_fallback("Export", &reason);
                Ok(None)
            }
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
        Ok(self.stamp_cache(frame))
    }

    fn presence_gpu_frame(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
        q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Option<Frame>, String> {
        let start = Instant::now();
        let Some((photo, readback)) = self.presence_photo(pipe, state, Some(fit))? else {
            return Ok(None);
        };
        let mut frame = Self::encode(photo, q, lut, start);
        frame.info.gpu = readback != 0;
        frame.info.readback_bytes = readback;
        Ok(Some(frame))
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
        // Native Vulkan Fit leaves sharpening, Grade and live twins on the pipe.
        pipe.reset_native_history_controls();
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

    fn display_controls(&self, state: &SemanticState, fit: Option<FitBounds>) -> raw_prefix::NativeGpuDisplay {
        let sharpen = sharpen::Edit::new(state);
        let (width, height) = self.extent();
        let scale = fit.map_or(1.0, |(w, h)| {
            (w.max(h) as f32 / width.max(height) as f32).min(1.0)
        });
        raw_prefix::NativeGpuDisplay {
            sharpening: sharpen.active().then_some((sharpen.controls, sharpen.output)),
            grade: sharpen.grade(state),
            scale,
        }
    }

    fn vulkan_resident(
        &mut self, gpu: &mut native_gpu::PreparedGpu, state: &SemanticState, fit: Option<FitBounds>,
    ) -> Result<Option<Arc<PhotoFrame>>, String> {
        if lx_semantic::presence::active(state) {
            return Ok(None);
        }
        let masked = self.uses_mask_history(state)?;
        self.applier.apply_history(&mut self.history, state)?;
        let bounds = fit.map(|(w, h)| [w, h]);
        let history = Self::render_history(&self.source, &self.history, state, masked)?;
        let eligibility = raw_prefix::gpu_history_eligibility(&history);
        if !eligibility.eligible {
            return Ok(None);
        }
        let display = self.display_controls(state, fit);
        match self.gpu_cache.render_resident_display(
            &mut gpu.pipe, &self.source, &history, bounds, masked, display,
        ) {
            Ok((w, h)) => {
                let read = gpu.pipe.snapshot_native_linear().map_err(|error| error.to_string())?;
                let source = self.source.clone();
                let state = state.clone();
                Ok(Some(Arc::new(PhotoFrame::native_resident(w, h, move || {
                    match read() {
                        Ok(image) => Arc::new(image),
                        Err(error) => {
                            log_cpu_fallback("Fit sampling", &error.to_string());
                            // Sampling an already displayed frame is independent of a newer walk.
                            let _recovery = lx_pipe::cancel::Generation::default().begin();
                            Self::from_source(source).and_then(|mut doc| doc.render(&state, fit, false))
                                .map(|photo| photo.linear())
                                .expect("CPU recovery after device loss")
                        }
                    }
                }))))
            }
            Err(error) => {
                let reason = crate::errors::readable_gpu(&error);
                if reason.contains("superseded") {
                    return Err("superseded".into());
                }
                log_cpu_fallback("Vulkan Develop", &reason);
                Ok(None)
            }
        }
    }

    fn vulkan(
        &mut self, gpu: Option<&mut native_gpu::PreparedGpu>, state: &SemanticState,
        fit: Option<FitBounds>,
    ) -> Result<Option<Arc<PhotoFrame>>, String> {
        let Some(gpu) = gpu else { return Ok(None) };
        if lx_semantic::presence::active(state) {
            return Ok(None);
        }
        let masked = self.uses_mask_history(state)?;
        self.applier.apply_history(&mut self.history, state)?;
        let bounds = fit.map(|(w, h)| [w, h]);
        let history = Self::render_history(&self.source, &self.history, state, masked)?;
        let eligibility = raw_prefix::gpu_history_eligibility(&history);
        if !eligibility.eligible {
            log_cpu_fallback(
                "Vulkan Develop",
                eligibility.reason.as_deref().unwrap_or("history is not GPU-plan eligible"),
            );
            return Ok(None);
        }
        let display = self.display_controls(state, fit);
        let rendered = if masked {
            self.gpu_cache.render_shared_drawn_display(
                &mut gpu.pipe, &self.source, &history, bounds, display,
            )
        } else {
            self.gpu_cache.render_shared_display(
                &mut gpu.pipe, &self.source, &history, bounds, display,
            )
        };
        match rendered {
            Ok(image) => {
                if crate::masks::has_defringe(state) {
                    if masked {
                        // Native history already applied these layers.
                        let corrected = crate::masks::apply_defringe(
                            &image, state, self.scale(&image), &mut Default::default(),
                        )?;
                        return Ok(Some(Arc::new(PhotoFrame::native(corrected, Some(image)))));
                    }
                    Ok(Some(Arc::new(self.finish_photo(Arc::unwrap_or_clone(image), state)?)))
                } else {
                    Ok(Some(Arc::new(PhotoFrame::native_shared(image, None))))
                }
            }
            Err(error) => {
                let reason = crate::errors::readable_gpu(&error);
                if reason.contains("superseded") {
                    return Err("superseded".into());
                }
                log_cpu_fallback("Vulkan Develop", &reason);
                Ok(None)
            }
        }
    }

    fn render_history<'a>(
        source: &RawSource, base: &'a History, state: &SemanticState, masked: bool,
    ) -> Result<Cow<'a, History>, String> {
        let geometry = state.geometry();
        if !masked && !lx_semantic::presence::active(state) && !geometry.changes_pixels() {
            return Ok(Cow::Borrowed(base));
        }
        // Render-only instances must disappear when an adjustment returns to zero.
        let mut history = base.clone();
        super::geometry::apply(source, &mut history, geometry)?;
        if masked {
            crate::masks::native::append(source, &mut history, &state.mask_layers)?;
        }
        crate::masks::native::append_global_presence(&mut history, state)?;
        Ok(Cow::Owned(history))
    }

    fn uses_mask_history(&mut self, state: &SemanticState) -> Result<bool, String> {
        if crate::masks::native::needs_extended(&state.mask_layers) {
            return Ok(true);
        }
        if !crate::masks::native::needed(&state.mask_layers) {
            return Ok(false);
        }
        self.applier.apply_history(&mut self.history, state)?;
        Ok(crate::masks::native::can_register(&self.source, &self.history))
    }

    pub fn export(
        path: &Path, state: Option<&SemanticState>, settings: &crate::export::Settings,
    ) -> crate::export::Result<(ImageF32, Vec<u8>)> {
        let mut doc = Self::open(path)?;
        doc.export_opened(state, settings, None)
    }

    pub(super) fn export_opened(
        &mut self, state: Option<&SemanticState>, settings: &crate::export::Settings,
        gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
    ) -> crate::export::Result<(ImageF32, Vec<u8>)> {
        let gpu = gpu.filter(|_| crate::library_viewport::check_shared_device().is_ok());
        let baseline = self.baseline.clone();
        // Alt preview is a Develop overlay. Export always writes the image.
        let exported = state.map(|state| state.clone().with_sharpening_preview(None));
        let state = exported.as_ref().unwrap_or(&baseline);
        let masked = self.uses_mask_history(state)?;
        let sharpened = sharpen::Edit::new(state).controls.amount != 0.0;
        let overlay = !masked && crate::masks::active(&state.mask_layers);
        if sharpened || crate::masks::has_defringe(state) || overlay {
            if !crate::masks::has_defringe(state) {
                if overlay {
                    let mut global = state.clone();
                    global.mask_layers.clear();
                    if let Some(source) = self.try_gpu_export_linear(&global, gpu)? {
                        let mut coverage = crate::masks::CoverageCache::default();
                        let image = crate::masks::apply_cached(
                            &source, &state.mask_layers, 1.0, &mut coverage,
                        )?;
                        return crate::export::finish_linear_rec2020(
                            image, settings, None, &Default::default(),
                        );
                    }
                } else if let Some(image) = self.try_gpu_export_linear(state, gpu)? {
                    return crate::export::finish_linear_rec2020(
                        Arc::unwrap_or_clone(image), settings, None, &Default::default(),
                    );
                }
            } else {
                log_cpu_fallback("Export", "defringe stays on the CPU export path");
            }
            let image = self.render(state, None, true)?.linear();
            return crate::export::finish_linear_rec2020(
                Arc::unwrap_or_clone(image), settings, None, &Default::default(),
            );
        }
        self.applier.apply_history(&mut self.history, state)?;
        let history = Self::render_history(&self.source, &self.history, state, masked)?;
        match gpu {
            Some(pipe) => crate::export::render_native_export_on(
                &self.source, &history, state.live_grade(), settings, pipe, &mut self.gpu_cache,
            ),
            None => crate::export::render_native_export(&self.source, &history, state.live_grade(), settings),
        }
    }
}

pub(super) fn log_cpu_fallback(route: &str, reason: &str) {
    eprintln!("Native {route}: backend=cpu fallback={reason}");
}

pub(super) fn open_source(path: &Path) -> Result<RawSource, String> {
    let extension = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
    if matches!(extension.as_deref(), Some("jpg" | "jpeg" | "png" | "tif" | "tiff" | "webp")) {
        return open_ldr(path).map_err(|error| crate::errors::unreadable_file(path, error));
    }
    raw_input::open(path, lx_par::threads()).map_err(|error| crate::errors::unreadable_file(path, error))
}

fn open_ldr(path: &Path) -> Result<RawSource, Box<dyn std::error::Error>> {
    use image::ImageDecoder;
    let reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let format = reader.format();
    let mut decoder = reader.into_decoder()?;
    let profile = decoder.icc_profile()?;
    let orientation = decoder.orientation()?.to_exif();
    let image = if format == Some(image::ImageFormat::Jpeg) {
        let decoded = lx_jpeg::decode(&std::fs::read(path)?, lx_jpeg::DecodeOptions {
            color_space: lx_jpeg::ColorSpace::Rgb,
            ..Default::default()
        })?;
        let normalizer = 1.0 / ((1u32 << decoded.precision) - 1) as f32;
        let pixels = decoded.samples.chunks_exact(3).flat_map(|pixel| {
            [pixel[0], pixel[1], pixel[2], 0].map(|sample| f32::from(sample) * normalizer)
        }).collect();
        ImageF32::new(decoded.width, decoded.height, 4, pixels)?
    } else {
        let decoded = image::DynamicImage::from_decoder(decoder)?;
        let (width, height) = (decoded.width(), decoded.height());
        let rgba = |[r, g, b]: [f32; 3]| [r, g, b, 0.0];
        let pixels = match decoded.color() {
            image::ColorType::Rgb32F | image::ColorType::Rgba32F => {
                decoded.into_rgb32f().pixels().flat_map(|p| rgba(p.0)).collect()
            }
            image::ColorType::L16 | image::ColorType::La16 | image::ColorType::Rgb16 | image::ColorType::Rgba16 => {
                decoded.into_rgb16().pixels().flat_map(|p| {
                    rgba(p.0.map(|sample| f32::from(sample) * (1.0 / 65535.0)))
                }).collect()
            }
            _ => decoded.into_rgb8().pixels().flat_map(|p| {
                rgba(p.0.map(|sample| f32::from(sample) * (1.0 / 255.0)))
            }).collect(),
        };
        ImageF32::new(width, height, 4, pixels)?
    };
    Ok(RawSource::from_ldr_raster(image, orientation, profile)?)
}
