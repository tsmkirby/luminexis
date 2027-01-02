use super::*;
use lx_history::History;
use lx_pipe::{raw_input::{self, RawSource}, raw_prefix};
use std::borrow::Cow;
use std::path::Path;
use std::time::Instant;

// Owned by a single decoded document. Fit and unity alternate while
// instruments refresh, so each has its own input and whole-frame mean.
struct FringeInput {
    fit: Option<FitBounds>,
    plain: SemanticState,
    profile: profiles::Chosen,
    image: Arc<ImageF32>,
    /// The blur and the mean deviation of the whole picture at that blur.
    mean: Option<(f32, f32)>,
}

impl FringeInput {
    fn matches(&self, plain: &SemanticState, fit: Option<FitBounds>) -> bool {
        self.fit == fit && self.profile == profiles::Chosen::new(plain)
            && self.plain.sharpening_preview() == plain.sharpening_preview()
            && crate::controller::same_edit(&self.plain, plain)
    }
}

/// Defringe around the visible part, for exact and for live frames.
#[derive(Default)]
pub(super) struct FringeWindow {
    pub(super) detection: lx_pipe::defringe::Detection,
    /// The card could not hold the whole photo. Do not try at every step.
    refused: bool,
}

pub(super) struct Document {
    fringe: [Option<FringeInput>; 2],
    pub(super) fringe_window: FringeWindow,
    pub source: Arc<RawSource>,
    history: History,
    answers:Option<(u64,crate::ai_repair::Answers)>,
    applied_fills:Vec<[u8;32]>,
    ai: crate::ai_denoise::Kept,
    pub(super) notify_ai: Option<Sender<Msg>>,
    profile: profiles::Resolver,
    applier: Applier,
    pub baseline: SemanticState,
    auto_result: Option<(SemanticState, LightAuto)>,
    pub(super) structure: Option<super::perspective::Structure>,
    mask_base: Option<(FitBounds, SemanticState, profiles::Chosen, Arc<ImageF32>)>,
    gpu_cache: raw_prefix::NativeGpuSourceCache,
    stock_cache: raw_prefix::StockCache,
    detail_cache: raw_prefix::StockCache,
    // Small stages behind the Tone Curve panel's picture. No sensor data.
    curve_cache: raw_prefix::StockCache,
    detail_recycler: recycle::Recycler,
    grain_fields:[lx_semantic::effects::grain::Field;2],
    detail_sharp: Vec<f32>,
    /// The edit without Clarity whose exact Mixer result the last zoomed
    /// render of the whole photo left behind.
    detail_mixed: Option<SemanticState>,
    // A valid key means detail_sharp still holds the input to the user curve.
    detail_curve_input: Option<([u32; 4], profiles::Chosen, SemanticState)>,
    detail_input: Vec<f32>,
    device_masks: [crate::masks::DeviceCoverage; 2],
    detail_masks: crate::masks::WindowCoverage,
    fit_masks: Option<((u32, u32), crate::masks::CoverageCache)>,
    presence_preview: raw_prefix::PresencePreview,
    detail_presence: raw_prefix::PresencePreview,
    recycler: recycle::Recycler,
}

impl Document {
    pub fn open(path: &Path) -> Result<Self, String> {
        let start = Instant::now();
        let source = Arc::new(open_source(path)?);
        if std::env::var_os("P863_JPEG_DECODE").is_some() {
            eprintln!("P863_LX_DECODE\t{}", start.elapsed().as_nanos());
        }
        if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
            eprintln!("lx-native open_source={:?}", start.elapsed());
        }
        Self::from_source(source)
    }

    pub(super) fn overview_seed(&self) -> Box<raw_prefix::StockCache> {
        self.stock_cache.instrument_cache()
    }

    pub(super) fn seed_overview(&mut self, seed: raw_prefix::StockCache) {
        self.stock_cache = seed;
    }

    pub(super) fn from_source(source: Arc<RawSource>) -> Result<Self, String> {
        let mut history = source.history(Default::default()).map_err(|e| e.to_string())?;
        let (applier, mut baseline) = Applier::prepare_history(&mut history)?;
        baseline.lens_name.clone_from(&source.metadata.lens);
        Ok(Self {
            fringe: Default::default(), fringe_window: Default::default(),
            grain_fields:Default::default(),
            applied_fills:Vec::new(),answers:None, notify_ai: None, ai: Default::default(), source, history, applier, baseline, profile: Default::default(), mask_base: None, auto_result: None, structure: None,
            gpu_cache: Default::default(), stock_cache: Default::default(),
            detail_cache: Default::default(), curve_cache: Default::default(), detail_recycler: Default::default(), detail_sharp: Vec::new(), detail_curve_input: None, detail_mixed: None, detail_input: Vec::new(),
            device_masks: Default::default(), detail_masks: Default::default(), fit_masks: None,
            presence_preview: Default::default(), detail_presence: Default::default(), recycler: Default::default(),
        })
    }

    fn apply_edit(&mut self, state: &SemanticState) -> Result<(), String> {
        self.profile.attach(&self.source, &mut self.history, state);
        self.applier.apply_history(&mut self.history, state)?;
        let noise = state.noise();
        let paired = self
            .ai
            .resolve(&self.source, noise, state.sensor_corrections());
        if self.history.ai_camera.is_some() != paired.is_some() {
            self.detail_curve_input = None;
            self.mask_base = None;
            self.fringe = Default::default();
            self.auto_result = None;
        }
        self.history.ai_camera = paired;
        if crate::ai_repair::wanted(state) {
            let key = crate::ai_repair::signature(state);
            if let Some((_, a)) = self.answers.as_ref().filter(|(k, _)| *k == key) {
                a.attach(&mut self.history, state);
            } else if let Some(a) = crate::ai_repair::lookup(&self.source, None) {
                a.attach(&mut self.history, state);
            }
        }
        if !self.applied_fills.is_empty() || crate::ai_repair::wanted(state) {
            let keys = self
                .history
                .retouch
                .patches
                .iter()
                .filter_map(|p| p.fill.as_ref().map(|f| f.key));
            if keys.clone().ne(self.applied_fills.iter().copied()) {
                self.applied_fills = keys.collect();
                self.detail_curve_input = None;
                self.mask_base = None;
                self.fringe = Default::default();
                self.auto_result = None;
                self.presence_preview = Default::default();
                self.detail_presence = Default::default();
            }
        }
        if self.history.ai_camera.is_none()
            && crate::ai_denoise::wanted(noise)
            && let Some(tx) = &self.notify_ai
        {
            let _ = tx.send(Msg::AiMissing(Arc::downgrade(&self.source), noise.tier));
        }
        Ok(())
    }

    pub(super) fn require_ai(
        &mut self,
        state: &SemanticState,
        cancel: &Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<(), String> {
        self.ai.require(
            &self.source,
            state.noise(),
            state.sensor_corrections(),
            cancel,
        )?;
        if crate::ai_repair::wanted(state) {
            let key = crate::ai_repair::signature(state);
            if self.answers.as_ref().is_none_or(|(k, _)| *k != key) {
                let a = if let Some(a) = crate::ai_repair::lookup(&self.source, Some(key)) {
                    a
                } else {
                    let mut models = crate::ai_repair::Models {
                        stop: cancel,
                        consent: None,
                        missing: None,
                        status: &|_| {},
                    };
                    self.make_repairs(state, &mut models)?
                };
                self.answers = Some((key, a));
            }
        }
        Ok(())
    }

    pub(super) fn make_repairs(
        &mut self,
        state: &SemanticState,
        models: &mut crate::ai_repair::Models,
    ) -> Result<crate::ai_repair::Answers, String> {
        use crate::ai_repair as repair;
        let mut base = state.clone();
        base.set_preset(lx_semantic::WbPreset::AsShot);
        base.set_retouch(Default::default());
        self.ai.require(
            &self.source,
            base.noise(),
            base.sensor_corrections(),
            models.stop,
        )?;
        self.apply_edit(&base)?;
        let mut answers = repair::Answers::default();
        let colour = repair::colour(&self.source);
        let folder = crate::ai_denoise::folder();
        let limit = crate::ai_denoise::limit() * 1_000_000_000;
        for mut p in state.retouch().patches.clone() {
            repair::check(models.stop)?;
            if repair::ai(&p) && p.opacity > 0. {
                let (r, width, height) =
                    raw_prefix::repair_region(&self.source, &self.history, &p)?;
                let (w, depth) = repair::window_for(&r, width, height);
                let remove = p.method == lx_semantic::retouch::Method::AiRemove
                    && repair::can_remove(w, depth);
                if !remove && p.method == lx_semantic::retouch::Method::AiRemove {
                    answers.fallback.push(p.id);
                }
                let pixels = raw_prefix::repair_input(
                    &self.source,
                    &self.history,
                    &mut self.stock_cache,
                    lx_semantic::retouch::Rect {
                        x: w.x,
                        y: w.y,
                        w: w.width,
                        h: w.height,
                    },
                )?;
                repair::check(models.stop)?;
                let f = repair::make(
                    models, &p, &r, w, depth, &pixels, colour, remove, &folder, limit,
                )?;
                repair::check(models.stop)?;
                answers.fills.push((p.id, f.clone()));
                p.fill = Some(f);
            }
            self.history.retouch.patches.push(p);
        }
        Ok(answers)
    }

    pub(super) fn resolve_repair(&mut self, state: &SemanticState, mut patch: lx_semantic::retouch::Patch)
        -> Result<SemanticState, String>
    {
        if patch.source.is_none() && !state.retouch().patches.iter().any(|p|p.id==patch.id) {
            return self.add_repair(state, patch);
        }
        let mut edit = state.retouch().clone();
        let index = edit.patches.iter().position(|p| p.id == patch.id).ok_or("missing repair")?;
        let mut prior = edit.clone();
        prior.patches.truncate(index);
        let mut next = state.clone();
        next.set_retouch(prior);
        self.apply_edit(&next)?;
        lx_pipe::raw_prefix::next_repair_source(&self.source, &self.history, &mut self.stock_cache, &mut patch)?;
        edit.patches[index] = patch;
        next.set_retouch(edit);
        Ok(next)
    }

    pub(super) fn add_repair(&mut self, state: &SemanticState, patch: lx_semantic::retouch::Patch)
        -> Result<SemanticState, String>
    {
        self.apply_edit(state)?;
        crate::controller::add_repair(state, &self.source, &self.history, &mut self.stock_cache, patch)
    }

    pub fn cache_counts(&self) -> (u64, u64, u64) {
        (self.stock_cache.raw_renders, self.stock_cache.demosaic_renders, self.stock_cache.prefix_renders)
    }

    /// Drop GPU-resident caches after a lost device. CPU caches stay, so the
    /// replayed job can finish without touching the dead mosaic buffer.
    pub(super) fn abandon_gpu(&mut self) {
        self.gpu_cache = Default::default();
        self.device_masks = Default::default();
        self.presence_preview = Default::default();
        self.detail_presence = Default::default();
        self.mask_base = None;
    }

    /// darktable's white-balance menu for this image: the camera's own presets and its daylight gains.
    pub fn wb_menu(&self) -> lx_pipe::wb_menu::WbMenuData {
        lx_pipe::wb_menu::menu(&self.source)
    }

    pub(super) fn grain_seed(&self) -> u32 { self.source.grain_seed() }

    pub(super) fn holds_spare_frames(&self) -> bool {
        self.fringe.iter().any(Option::is_some) || !self.recycler.is_empty() || !self.detail_recycler.is_empty()
            || self.curve_cache.holds_noise_work() || self.stock_cache.holds_noise_work() || self.detail_cache.holds_noise_work()
    }

    pub(super) fn release_spare_frames(&mut self) {
        self.fringe = Default::default();
        self.detail_curve_input = None;
        self.detail_sharp = Vec::new();
        self.detail_input = Vec::new();
        self.device_masks = Default::default();
        self.detail_masks = Default::default();
        self.fit_masks = None;
        self.detail_recycler = Default::default();
        self.detail_cache.release_recycled();
        self.curve_cache.release_recycled();
        self.recycler = Default::default();
        self.stock_cache.release_recycled();
    }

    /// Give the pipeline the memory of a frame the window has finished with.
    fn lend_frame(&mut self) {
        self.recycler.reclaim();
        let plane = self.recycler.plane();
        if !plane.is_empty() && let Some(plane) = self.stock_cache.recycle(plane) {
            self.recycler.give_back(plane);
        }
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
        self.apply_edit(state)?;
        let started = Instant::now();
        // Borrow the applied history on the common Fit path. Cloning it on every
        // drag was the P8-31 `into_owned` cost; a naive Cow borrow hit E0502.
        let image = if fit.is_none() && !crate::masks::has_defringe(state) && !state.geometry().changes_pixels() && detail_region_eligible(state) && state.live_grade().is_identity()
            && !crate::masks::active(&state.mask_layers) && !lx_semantic::presence::active(state)
            && raw_prefix::supports_detail_window(&self.source, &self.history)
        {
            let (w, h) = self.extent();
            self.stock_cache.render_window(&self.source, &self.history, [0, 0, w, h])?
        } else if !lx_semantic::presence::active(state) && !state.geometry().changes_pixels() {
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

    // Only the untransformed window path has a known output extent
    // before a full render. Use the same eligibility checks as develop_view.
    pub(super) fn initial_detail_extent(&self, state: &SemanticState) -> Option<FitBounds> {
        (!state.geometry().changes_pixels() && self.source.metadata.orientation <= 0 && detail_region_eligible(state)
            && raw_prefix::supports_detail_window(&self.source, &self.history))
            .then(|| self.extent())
    }

    pub(crate) fn extent(&self) -> FitBounds {
        let [left, top, right, bottom] = self.source.input.crop;
        (self.source.input.width - left - right, self.source.input.height - top - bottom)
    }

    fn scale(&self, image: &ImageF32, state: &SemanticState) -> f32 {
        self.scale_of((image.w, image.h), state)
    }

    fn scale_of(&self, size: (u32, u32), state: &SemanticState) -> f32 {
        let mut extent = self.extent();
        if state.geometry().warped()
            && let Ok(history) = Self::render_history(&self.source, &self.history, state, false)
            && let Ok([w,h]) = raw_prefix::detail_extent(&self.source,&history,[extent.0,extent.1]) {
            extent = (w,h);
        }
        raw_prefix::NativeGpuDisplay::photo_scale(size, extent)
    }

    fn render(&mut self,state:&SemanticState,fit:Option<FitBounds>,export:bool)->Result<PhotoFrame,String> {
        let photo = if !export && fit.is_some() && state.defringe().active()
            && state.mask_layers.is_empty() && !lx_semantic::presence::active(state) {
            self.fringe_preview(state, fit, None)?
        } else { self.render_base(state,fit,export)? };
        if state.effects().grain_amount==0. { self.grain_fields=Default::default(); }
        if export || state.effects().grain_amount==0. {return Ok(photo);}
        let linear=photo.linear();
        drop(photo);
        Ok(self.grain_linear(state,linear))
    }

    fn grain_photo(&mut self,state:&SemanticState,photo:Arc<PhotoFrame>)->Arc<PhotoFrame> {
        if state.effects().grain_amount==0. {return photo;}
        let linear=photo.linear();
        drop(photo);
        Arc::new(self.grain_linear(state,linear))
    }

    fn grain_linear(&mut self,state:&SemanticState,linear:Arc<ImageF32>)->PhotoFrame {
        let mut image=Arc::unwrap_or_clone(linear);
        lx_semantic::effects::grain::Plan::new(state.effects(),self.source.grain_seed(),[image.w,image.h],[0,0])
            .preview(&mut image.data,image.w as usize,&mut self.grain_fields[0]);
        PhotoFrame::native(image,None)
    }

    fn render_base(
        &mut self, state: &SemanticState, fit: Option<FitBounds>, export: bool,
    ) -> Result<PhotoFrame, String> {
        let mut sharpen = sharpen::Edit::new(state);
        if export {
            sharpen.output = lx_pipe::sharpening::Output::Image;
        }
        let grade = sharpen.grade(state);
        let defringe = crate::masks::has_defringe(state);
        if self.uses_mask_history(state)? {
            self.apply_edit(state)?;
            let history = Self::render_history(&self.source, &self.history, state, true)?.into_owned();
            let stock = self.render_cached_stock_shared(&history, fit)?;
            let image = if sharpen.active() {
                sharpen.develop(&stock, self.scale(&stock, state), grade)
            } else if !grade.is_identity() {
                let mut data = vec![0.0; stock.data.len()];
                lx_grade::process(&stock.data, &mut data, &grade);
                ImageF32 { w: stock.w, h: stock.h, channels: stock.channels, data }
            } else {
                return if defringe {
                    let state = &*super::geometry::projected(&self.source, state, &stock)?;
                    let corrected = crate::masks::apply_defringe(
                        &stock, state, self.scale(&stock, state), &mut Default::default(),
                    )?;
                    Ok(PhotoFrame::native(corrected, Some(stock)))
                } else {
                    Ok(PhotoFrame::native_shared(stock, None))
                };
            };
            if defringe {
                let state = &*super::geometry::projected(&self.source, state, &image)?;
                let corrected = crate::masks::apply_defringe(
                    &image, state, self.scale(&image, state), &mut Default::default(),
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
            sharpen.develop(&image, self.scale(&image, state), grade)
        } else if grade.is_identity() {
            Arc::unwrap_or_clone(self.ungraded_shared(state, fit)?)
        } else {
            self.apply_edit(state)?;
            let history = Self::render_history(&self.source, &self.history, state, false)?;
            raw_prefix::render_with_colorout_input(
                &self.source, &history, fit.map(|(w, h)| [w, h]), |lab| Self::grade_lab(lab, &grade),
            )?
        };
        if !export && fit.is_some() && !defringe && crate::masks::active(&state.mask_layers) {
            return self.fit_overlay(Arc::new(image), state);
        }
        self.finish_photo_on(image, state, None)
    }

    fn fit_overlay(&mut self, source: Arc<ImageF32>, state: &SemanticState) -> Result<PhotoFrame, String> {
        let state=&*super::geometry::projected(&self.source,state,&source)?;
        let size = (source.w, source.h);
        let mut coverage = self.fit_masks.take().filter(|(old, _)| *old == size)
            .map(|(_, cache)| cache).unwrap_or_default();
        coverage.new_guide(&state.mask_layers);
        self.recycler.reclaim();
        let image = crate::masks::apply_fit(&source, &state.mask_layers, &mut coverage, self.recycler.plane())?;
        self.fit_masks = Some((size, coverage.clone()));
        let mut photo = PhotoFrame::native(image, Some(source));
        photo.mask_coverage = Some(coverage);
        Ok(photo)
    }

    fn fringe_preview(&mut self, state: &SemanticState, fit: Option<FitBounds>,
                      rect: Option<[u32; 4]>) -> Result<PhotoFrame, String> {
        use lx_semantic::defringe::Control;
        let slot = usize::from(fit.is_none());
        let plain = crate::masks::without_defringe(state);
        self.apply_edit(&plain)?;
        if !self.fringe[slot].as_ref().is_some_and(|f| f.matches(&plain, fit)) {
            self.fringe[slot] = None;
            let image = self.render_base(&plain, fit, false)?.linear();
            self.fringe[slot] = Some(FringeInput {
                fit, profile: profiles::Chosen::new(&plain), plain, image, mean: None,
            });
        }
        let source = self.fringe[slot].as_ref().unwrap().image.clone();
        let mut options = crate::masks::fringe_options(state, self.scale(&source, state));
        options.radius = state.defringe().get(Control::Radius);
        options.threshold = state.defringe().get(Control::Threshold);
        let (sw, sh) = (source.w as usize, source.h as usize);
        let cache = self.fringe[slot].as_mut().unwrap();
        let sigma = options.sigma();
        // Only this number needs the whole picture. The rest is local.
        let mean = match cache.mean {
            Some((kept, mean)) if kept == sigma => mean,
            _ => {
                let mean = lx_pipe::defringe::mean_deviation::<4>(&source.data, sw, sh, sigma);
                cache.mean = Some((sigma, mean));
                mean
            }
        };
        let [x,y,w,h] = rect.unwrap_or([0,0,source.w,source.h]);
        if x+w > source.w || y+h > source.h { return Err("invalid Defringe region".into()); }
        let copy = |src: &ImageF32, [x, y, w, h]: [u32; 4]| {
            let stride = w as usize * 4;
            let mut data = vec![0.; stride * h as usize];
            lx_par::par_bands_mut(&mut data, stride, 4, |first, rows| {
                for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
                    let at = ((y as usize + first + dy) * src.w as usize + x as usize) * 4;
                    row.copy_from_slice(&src.data[at..at+stride]);
                }
            });
            ImageF32 { w, h, channels: 4, data }
        };
        let halo = if rect.is_some() { lx_pipe::defringe::Detection::halo(&options) as u32 } else { 0 };
        let (left, top) = (x.saturating_sub(halo), y.saturating_sub(halo));
        let part = [left, top, (x + w + halo).min(source.w) - left, (y + h + halo).min(source.h) - top];
        let input = if part == [0, 0, source.w, source.h] { source.clone() } else { Arc::new(copy(&source, part)) };
        let guide = if rect.is_some() { Arc::new(copy(&source, [x, y, w, h])) } else { source };
        let mut image = copy(&guide, [0, 0, w, h]);
        let local = &mut self.fringe_window.detection;
        if options.fits(sw, sh)
            && local.detect_window::<4>(&input.data, part[2] as usize, part[3] as usize, &options, mean) {
            local.correct(&mut image.data, [x - left, y - top, w, h].map(|v| v as usize), &options);
        }
        Ok(PhotoFrame::native(image, Some(guide)))
    }

    /// One step of a zoomed drag. Only the mean deviation needs the whole
    /// photo. CPU strips or the device measure it and the host corrects
    /// the visible part. The device's picture differs by up to 1e-5, which can
    /// move a pixel across the threshold. The frame after the drag is exact.
    /// None leaves the frame to the exact route.
    fn fringe_live(
        &mut self, gpu: Option<&mut native_gpu::PreparedGpu>, state: &SemanticState, full: [u32; 2], [x, y, w, h]: [u32; 4],
    ) -> Result<Option<ImageF32>, String> {
        use lx_pipe::defringe::Detection;
        use lx_semantic::defringe::Control;
        let plain = crate::masks::without_defringe(state);
        if (gpu.is_some() && self.fringe_window.refused) || state.sharpening_preview().is_some() { return Ok(None); }
        // Defringe's own sliders keep the exact picture they start from.
        if !lx_semantic::presence::active(state)
            && self.fringe[1].as_ref().is_some_and(|f| f.matches(&plain, None)) { return Ok(None); }
        self.apply_edit(&plain)?;
        self.detail_recycler.reclaim();
        let history = Self::render_history(&self.source, &self.history, &plain, false)?;
        if gpu.is_some() && !raw_prefix::gpu_history_eligibility(&history).eligible { return Ok(None); }
        let mut options = crate::masks::fringe_options(state, self.scale_of((full[0], full[1]), state));
        options.radius = state.defringe().get(Control::Radius);
        options.threshold = state.defringe().get(Control::Threshold);
        let halo = Detection::halo(&options) as u32;
        let (left, top) = (x.saturating_sub(halo), y.saturating_sub(halo));
        let part = [left, top, (x + w + halo).min(full[0]) - left, (y + h + halo).min(full[1]) - top];
        let (input, mean) = if let Some(gpu) = gpu {
            let rendered = self.gpu_cache.render_fringe_input(&mut gpu.pipe, &self.source, &history, full, part,
                Self::display_controls(&plain), &options);
            match rendered {
                Ok(result) => result,
                Err(error) => {
                    lx_pipe::cancel::check()?;
                    crate::library_viewport::check_shared_device()?;
                    log_cpu_fallback("Live Defringe", &error);
                    self.fringe_window.refused = true;
                    return Ok(None);
                }
            }
        } else {
            let edit = sharpen::Edit::new(&plain);
            if !edit.grade(&plain).is_identity() || history.profiled_noise.is_some()
                || !history.retouch.is_empty() || state.geometry().warped()
                || state.get(ControlId::Clarity) != 0. || state.get(ControlId::Texture) != 0.
                || self.source.metadata.ldr { return Ok(None); }
            let scale = self.scale_of((full[0], full[1]), state);
            self.detail_cache.prepare_detail(&self.stock_cache, None);
            self.detail_cache.set_haze_window(None);
            self.detail_cache.set_clarity_window(None);
            let result = raw_prefix::render_fringe_strips(&mut self.detail_cache, &self.source, &history,
                part, edit.controls, scale, options.sigma());
            self.detail_cache.finish_detail();
            let Some(input) = result? else { return Ok(None); };
            input
        };
        let (dx, dy, stride) = ((x - left) as usize, (y - top) as usize, w as usize * 4);
        let mut data = self.detail_recycler.plane();
        data.resize(stride * h as usize, 0.);
        lx_par::par_bands_mut(&mut data, stride, 4, |first, rows| {
            for (row, out) in rows.chunks_exact_mut(stride).enumerate() {
                let at = ((first + row + dy) * part[2] as usize + dx) * 4;
                out.copy_from_slice(&input.data[at..at + stride]);
            }
        });
        // A picture without any colour contrast has nothing to correct.
        let local = &mut self.fringe_window.detection;
        if options.fits(full[0] as usize, full[1] as usize)
            && local.detect_window::<4>(&input.data, part[2] as usize, part[3] as usize, &options, mean) {
            local.correct(&mut data, [dx, dy, w as usize, h as usize], &options);
        }
        Ok(Some(ImageF32 { w, h, channels: 4, data }))
    }

    /// CPU stock checkpoint immediately before defringe. The GPU graph is
    /// within 1e-5 of this picture, but defringe's deviation threshold is
    /// discontinuous at about 2e-7, so the GPU graph cannot feed it.
    /// Without grain: callers add it last, as `render` does.
    fn cpu_defringe_checkpoint(
        &mut self, state: &SemanticState, fit: Option<FitBounds>, export: bool,
    ) -> Result<ImageF32, String> {
        let plain = crate::masks::without_defringe(state);
        if self.uses_mask_history(&plain)? {
            return Ok(Arc::unwrap_or_clone(self.render_base(&plain, fit, export)?.linear()));
        }
        let mut global = plain;
        global.mask_layers.clear();
        Ok(Arc::unwrap_or_clone(self.render_base(&global, fit, export)?.linear()))
    }

    // The photo as the user has it, with only the eight Auto sliders at their
    // loaded neutrals. White balance and tone mapper settings are measured.
    pub(super) fn auto_base(&self, edit: &SemanticState) -> SemanticState {
        crate::light_auto::neutral_edit(edit).with_sharpening_preview(None)
    }

    // Keep the displayed Fit checkpoints intact. Only the immutable sensor
    // prefix is shared with the short-lived analysis cache.
    pub(super) fn structure_preview(&mut self, state: &SemanticState) -> Result<Arc<ImageF32>, String> {
        let mut input = self.baseline.clone();
        input.set_lens_options(state.lens_options);
        input.set_lens_profile(state.lens_profile);
        input.set_geometry(Default::default());
        let fit = std::mem::take(&mut self.stock_cache);
        self.stock_cache.prepare_detail(&fit, None);
        let result = (|| {
            self.apply_edit(&input)?;
            let history = Self::render_history(&self.source, &self.history, &input, false)?.into_owned();
            self.render_cached_stock_shared(&history, Some((1440, 1440)))
        })();
        self.stock_cache = fit;
        result
    }

    pub(super) fn light_auto(&mut self, request: &LightAutoReq) -> Result<LightAuto, String> {
        let base = self.auto_base(&request.state);
        // One answer per open document. Do not retain raster masks or reuse
        // their answer when local adjustments change. `same_edit` covers the
        // profiles, look, lens, geometry, white balance and tone mapper.
        if base.mask_layers.is_empty()
            && let Some((edit, answer)) = &self.auto_result
            && crate::controller::same_edit(edit, &base)
        {
            return Ok(*answer);
        }
        let fit = std::mem::take(&mut self.stock_cache);
        self.stock_cache.prepare_detail(&fit, None);
        let result = crate::light_auto::solve(
            &base, |state| self.auto_image(state), || !request.is_current(),
        );
        self.stock_cache = fit;
        if base.mask_layers.is_empty() && request.is_current() && let Ok(answer) = result {
            self.auto_result = Some((base, answer));
        }
        result
    }

    /// Panel backdrop from a small, independent CPU checkpoint. Exclude
    /// post-grade overlays and never replace the visible Fit cache.
    pub(crate) fn tone_curve_histogram(
        &mut self, state: &SemanticState, bounds: FitBounds,
    ) -> Result<Box<CurveInput>, String> {
        let mut input = state.clone().with_sharpening_preview(None);
        input.set_tone_curve(Default::default());
        input.set_live_grade(Default::default());
        // Keep this size's own stages between requests. Without them every
        // edit repeats the reduction of the whole sensor.
        let fit = std::mem::replace(&mut self.stock_cache, std::mem::take(&mut self.curve_cache));
        self.stock_cache.prepare_detail(&fit, None);
        let result = (|| {
            self.apply_edit(&input)?;
            let masked = self.uses_mask_history(&input)?;
            let history = Self::render_history(&self.source, &self.history, &input, masked)?.into_owned();
            let stock = self.render_cached_stock_shared(&history, Some(bounds))?;
            let edit = sharpen::Edit::new(&input);
            let image = if edit.active() {
                Arc::new(edit.develop(&stock, self.scale(&stock, &input), Default::default()))
            } else {
                stock
            };
            Ok(Box::new(CurveInput::new(image)))
        })();
        self.curve_cache = std::mem::replace(&mut self.stock_cache, fit);
        // Let go of the shared sensor picture, so it is not kept twice.
        self.curve_cache.prepare_detail(&Default::default(), None);
        result
    }

    pub(super) fn auto_image(&mut self, state: &SemanticState) -> Result<ImageF32, String> {
        let (w, h) = self.extent();
        let fit = crate::light_auto::analysis_fit(w, h);
        let mut image=Arc::unwrap_or_clone(self.render_linear(state, Some(fit))?);
        if state.geometry().warped() && !state.geometry().keep_inside {
            let registration=super::pick_registration(&self.source,state)?;
            let (w,h)=(image.w,image.h);
            let mut kept=0;
            for i in 0..w*h {
                if registration.visible([((i%w) as f32+0.5)/w as f32,((i/w) as f32+0.5)/h as f32]) {
                    let at=i as usize*4;
                    image.data.copy_within(at..at+4,kept*4);
                    kept+=1;
                }
            }
            image.data.truncate(kept*4);
            image.w=kept as u32;
            image.h=1;
        }
        Ok(image)
    }

    pub(crate) fn render_linear(
        &mut self, state: &SemanticState, fit: Option<FitBounds>,
    ) -> Result<Arc<ImageF32>, String> {
        Ok(self.render(state, fit, false)?.linear())
    }

    fn grade_lab(lab: &mut Vec<f32>, grade: &lx_grade::GradeV1) {
        if !grade.is_identity() {
            let mut graded = vec![0.0; lab.len()];
            lx_grade::process_colorout_lab(lab, &mut graded, grade);
            *lab = graded;
        }
    }

    fn finish_photo(&self, image: ImageF32, state: &SemanticState) -> Result<PhotoFrame, String> {
        self.finish_photo_on(image, state, None)
    }

    fn finish_photo_on(
        &self, mut image: ImageF32, state: &SemanticState, gpu: Option<&lx_pipe::gpu::Core>,
    ) -> Result<PhotoFrame, String> {
        let defringe = crate::masks::has_defringe(state);
        let state=&*super::geometry::projected(&self.source,state,&image)?;
        let scale = self.scale(&image, state);
        let mut guide = if defringe {
            let corrected = crate::masks::apply_defringe_on(
                &image, state, scale, &mut Default::default(), gpu,
            )?;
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
        if crate::masks::native::needs_extended(&state.mask_layers) {
            if let Some(frame) = self.local_gpu_frame(gpu.as_mut().map(|gpu| &mut gpu.pipe), state, q, lut, fit)? {
                return Ok(self.stamp_cache(frame));
            }
            log_cpu_fallback("Fit readback local masks", "local GPU path unavailable");
        }
        if !self.uses_mask_history(state)? && crate::masks::active(&state.mask_layers) {
            // The GPU history alone omits raster-only overlays on advice tiles.
            return self.frame(state, q, lut, fit);
        }
        if state.effects().grain_amount > 0. && !crate::masks::has_defringe(state)
            && let Some(device) = gpu.as_deref_mut()
            && let Some(photo) = self.vulkan_resident(device,state,Some(fit))?
        {
            return Ok(self.stamp_cache(Self::encode_vulkan(photo,q,lut,start)));
        }
        if let Some(photo) = self.vulkan(gpu, state, Some(fit))? {
            let frame = Self::encode_vulkan(self.grain_photo(state,photo), q, lut, start);
            return Ok(self.stamp_cache(frame));
        }
        // Preview and committed pixels must agree when capture sharpening is active.
        if sharpen::Edit::new(state).active()
            && !crate::masks::has_defringe(state)
            && !crate::masks::native::needed(&state.mask_layers)
            && !crate::masks::active(&state.mask_layers)
            && !crate::masks::has_brush(&state.mask_layers)
        {
            match hybrid.native_sharpened_fit(state, q, lut, fit, self.extent(), self.grain_seed(), false, &mut Default::default(), || {
                self.ungraded_shared(state, Some(fit))
            }) {
                Ok(frame) => return Ok(self.stamp_cache(frame)),
                Err(error) => log_cpu_fallback("Fit readback", &error),
            }
        }
        self.frame(state, q, lut, fit)
    }

    pub(super) fn live_canvas(
        &mut self,
        hybrid: &mut Hybrid,
        gpu: Option<&mut native_gpu::PreparedGpu>,
        state: &SemanticState,
        q: RenderReq,
        lut: &EncodeLut,
        fit: FitBounds,
        moving: bool,
    ) -> Result<Frame, String> {
        self.history.geometry_drag = moving && !q.full && self.can_preview_geometry(state);
        let result = self.canvas(hybrid, gpu, state, q, lut, fit);
        self.history.geometry_drag = false;
        result
    }

    fn can_preview_geometry(&self, state: &SemanticState) -> bool {
        state.geometry().warped()
            && !self.source.metadata.ldr
            && self.history.profiled_noise.is_none()
            && self.history.ai_camera.is_none()
            && self.history.lens_profile.is_none()
            && state.mask_layers.is_empty()
            && !lx_semantic::presence::active(state)
    }

    pub fn canvas(
        &mut self, hybrid: &mut Hybrid, gpu: Option<&mut native_gpu::PreparedGpu>,
        state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        // The overlay cache is consulted before apply_edit. Its semantic key
        // cannot distinguish a pending pair from the completed camera input.
        if self.mask_base.is_some() && crate::ai_denoise::wanted(state.noise())
            && self.history.ai_camera.is_none() {
            self.mask_base = None;
        }
        if super::cpu_replay() {
            return self.frame(state, q, lut, fit);
        }
        if let Err(error) = crate::library_viewport::poll_shared_device() {
            log_cpu_fallback("Fit device", &error);
            return self.frame(state, q, lut, fit);
        }
        // wgpu's create_buffer_init panics when a mapped upload fails after
        // the device is lost. Catch that so this worker can replay on the CPU.
        let painted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.canvas_on_device(hybrid, gpu, state, q, lut, fit)
        }));
        // A loss during submission can leave an apparently valid texture.
        // Discard it and replay this same revision using the CPU.
        let lost = crate::library_viewport::poll_shared_device();
        match painted {
            Ok(result) => {
                if let Err(error) = lost {
                    log_cpu_fallback("Fit device", &error);
                    return self.frame(state, q, lut, fit);
                }
                result
            }
            Err(payload) => {
                if let Err(error) = lost {
                    log_cpu_fallback("Fit device", &error);
                    return self.frame(state, q, lut, fit);
                }
                std::panic::resume_unwind(payload)
            }
        }
    }

    fn canvas_on_device(
        &mut self, hybrid: &mut Hybrid, mut gpu: Option<&mut native_gpu::PreparedGpu>,
        state: &SemanticState, q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Frame, String> {
        // Keep the incremental brush compositor when the global edit is
        // unchanged. A global slider invalidates its uploaded guide.
        if !q.full && !self.source.metadata.ldr && crate::library_viewport::has_shared_device()
            && crate::masks::DeviceCoverage::supports(state)
            && !self.mask_base.as_ref().is_some_and(|(bounds, old, chosen, _)| {
                if *bounds != fit || *chosen != profiles::Chosen::new(state) { return false; }
                let mut global = state.clone();
                global.mask_layers.clear();
                crate::controller::same_edit(old, &global)
                    && old.sharpening_preview() == global.sharpening_preview()
            })
            && let Some(gpu) = gpu.as_deref_mut()
        {
            let start = Instant::now();
            match self.resident_overlay(gpu, state, fit, q, start) {
                Ok(frame) => return Ok(self.stamp_cache(frame)),
                Err(error) if lx_pipe::cancel::superseded_here() => return Err(error),
                Err(error) => log_cpu_fallback("Fit overlay", &error),
            }
        }
        if lx_semantic::presence::active(state)
            || (state.get(ControlId::Structure) != 0. && crate::masks::active(&state.mask_layers))
        {
            if ((!q.full && crate::library_viewport::has_shared_device()) || state.effects().grain_amount>0.) && Self::preview_presence(state)
                && let Some(gpu) = gpu.as_deref_mut()
            {
                let start = Instant::now();
                if let Some(photo) = self.vulkan_resident(gpu, state, Some(fit))? {
                    if !crate::library_viewport::has_shared_device() {
                        return Ok(self.stamp_cache(Self::encode_vulkan(photo,q,lut,start)));
                    }
                    match Self::present_native_resident(gpu, photo, q, start) {
                        Ok(frame) => return Ok(self.stamp_cache(frame)),
                        Err(error) => log_cpu_fallback("Fit Presence presentation", &error),
                    }
                }
                crate::library_viewport::check_shared_device()?;
            }
            if let Some(frame) = self.presence_gpu_frame(gpu.as_mut().map(|gpu| &mut gpu.pipe), state, q, lut, fit)? {
                return Ok(self.stamp_cache(frame));
            }
            log_cpu_fallback("Fit Presence", "Presence GPU path unavailable");
        }
        if crate::masks::native::needs_extended(&state.mask_layers) {
            if let Some(frame) = self.local_gpu_frame(gpu.as_mut().map(|gpu| &mut gpu.pipe), state, q, lut, fit)? {
                return Ok(self.stamp_cache(frame));
            }
            log_cpu_fallback("Fit local masks", "local GPU path unavailable");
        }
        let overlay = !self.uses_mask_history(state)?
            && (crate::masks::active(&state.mask_layers) || crate::masks::has_brush(&state.mask_layers));
        if overlay {
            let start = Instant::now();
            let mut global = state.clone();
            global.mask_layers.clear();
            let source = match &self.mask_base {
                Some((bounds, previous, chosen, source)) if *bounds == fit
                    && *chosen == profiles::Chosen::new(&global)
                    && crate::controller::same_edit(previous, &global)
                    && previous.sharpening_preview() == global.sharpening_preview() => source.clone(),
                _ => {
                    let source = match self.vulkan(gpu, &global, Some(fit))? {
                        Some(photo) => photo.linear(),
                        None => self.render_base(&global, Some(fit), false)?.linear(),
                    };
                    let chosen = profiles::Chosen::new(&global);
                    self.mask_base = Some((fit, global, chosen, source.clone()));
                    source
                }
            };
            let projected=super::geometry::projected(&self.source,state,&source)?;
            match hybrid.native_mask_frame(source.clone(), &projected, q, lut, start, self.grain_seed()) {
                Ok(Some(frame)) => return Ok(self.stamp_cache(frame)),
                Ok(None) => {}
                Err(error) => log_cpu_fallback("Fit masks", &error),
            }
            let photo = Arc::new(self.fit_overlay(source, state)?);
            let photo = self.grain_photo(state,photo);
            let frame = Self::encode(photo, q, lut, start);
            self.recycler.keep(&frame);
            return Ok(self.stamp_cache(frame));
        }
        let start = Instant::now();
        if let Some(gpu) = gpu.as_mut() {
            let resident_live = ((!q.full && crate::library_viewport::has_shared_device()) || state.effects().grain_amount>0.)
                && !crate::masks::has_defringe(state);
            if resident_live {
                if let Some(photo) = self.vulkan_resident(gpu, state, Some(fit))? {
                    if !crate::library_viewport::has_shared_device() {
                        return Ok(self.stamp_cache(Self::encode_vulkan(photo,q,lut,start)));
                    }
                    match Self::present_native_resident(gpu, photo, q, start) {
                        Ok(frame) => return Ok(self.stamp_cache(frame)),
                        Err(error) => log_cpu_fallback("Fit resident presentation", &error),
                    }
                }
            }
            crate::library_viewport::check_shared_device()?;
            if let Some(photo) = self.vulkan(Some(gpu), state, Some(fit))? {
                if state.effects().grain_amount==0. && !crate::masks::has_defringe(state) && crate::library_viewport::has_shared_device() {
                    match Self::present_native_resident(gpu, photo.clone(), q, start) {
                        Ok(frame) => return Ok(self.stamp_cache(frame)),
                        Err(error) => log_cpu_fallback("Fit resident presentation", &error),
                    }
                }
                let photo=self.grain_photo(state,photo);
                let frame = self.present_vulkan(hybrid, photo, q, lut, start);
                return Ok(self.stamp_cache(frame));
            }
        } else if let Some(photo) = self.vulkan(None, state, Some(fit))? {
            let photo=self.grain_photo(state,photo);
                let frame = self.present_vulkan(hybrid, photo, q, lut, start);
            return Ok(self.stamp_cache(frame));
        }
        if sharpen::Edit::new(state).active()
            && !crate::masks::has_defringe(state)
            && !crate::masks::native::needed(&state.mask_layers)
        {
            crate::library_viewport::check_shared_device()?;
            self.lend_frame();
            let mut recycler = std::mem::take(&mut self.recycler);
            let result = hybrid.native_sharpened_fit(state, q, lut, fit, self.extent(), self.grain_seed(), true, &mut recycler, || {
                self.ungraded_shared(state, Some(fit))
            });
            self.recycler = recycler;
            match result {
                Ok(frame) => {
                    self.recycler.keep(&frame);
                    return Ok(self.stamp_cache(frame));
                }
                Err(error) if lx_pipe::cancel::superseded_here() => return Err(error),
                Err(error) => log_cpu_fallback("Fit sharpening", &error),
            }
        }
        self.frame(state, q, lut, fit)
    }

    fn present_native_resident(
        gpu: &mut native_gpu::PreparedGpu, photo: Arc<PhotoFrame>, q: RenderReq, start: Instant,
    ) -> Result<Frame, String> {
        crate::library_viewport::check_shared_device()?;
        if !photo.is_resident() {
            gpu.pipe.ensure_native_display().map_err(|error| error.to_string())?;
        }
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
        if crate::masks::native::needs_extended(&state.mask_layers) {
            return self.local_full(gpu.map(|gpu| &mut gpu.pipe), state);
        }
        if !self.uses_mask_history(state)? && crate::masks::active(&state.mask_layers) {
            let mut global = state.clone();
            global.mask_layers.clear();
            if let Some(photo) = self.vulkan(gpu, &global, None)? {
                let source = photo.linear();
                let state = &*super::geometry::projected(&self.source, state, &source)?;
                let image = crate::masks::apply_cached(
                    &source, &state.mask_layers, 1.0, &mut Default::default(),
                )?;
                return Ok(self.grain_photo(state,Arc::new(PhotoFrame::native(image, Some(source)))));
            }
            return self.full(state);
        }
        match self.vulkan(gpu, state, None)? {
            Some(photo) => Ok(self.grain_photo(state,photo)),
            None => self.full(state),
        }
    }

    /// Use the same graph as Fit below unity. A cheaper sensor window may
    /// still win near unity. Trim processing margins before publishing.
    pub fn develop_view(
        &mut self, hybrid: &mut Hybrid, mut gpu: Option<&mut native_gpu::PreparedGpu>, state: &SemanticState,
        view: crate::worker::DetailView, lut: &EncodeLut,
    ) -> Result<(Arc<PhotoFrame>, Option<crate::worker::DetailRegion>, Option<slint::wgpu_30::wgpu::Texture>), String> {
        let (fw, fh) = self.extent();
        self.apply_edit(state)?;
        let history = Self::render_history(&self.source, &self.history, state, false)?;
        let mut history=history;
        if !view.zooming && self.can_preview_geometry(state) {
            history.to_mut().geometry_drag=true;
        }
        let extent = raw_prefix::detail_extent(&self.source, &history, [fw, fh])?;
        let warped = state.geometry().warped();
        // Plan and publish in final image coordinates. Geometry::plan in
        // both renderers inverts crop then flip against the full rounded
        // extent, before the sensor backend expands to its tile grid.
        let mapped = !warped && (state.geometry().changes_pixels() || self.source.metadata.orientation > 0);
        let [fw, fh] = extent;
        // Full previews measure capture sharpening against the uncropped
        // long edge. A unity crop must use that same radius on both devices.
        let mut display = Self::display_controls(state);
        display.scale = if mapped {
            raw_prefix::NativeGpuDisplay::photo_scale((fw, fh), self.extent())
        } else { 1. };
        let visible = view.visible(extent.map(|n| n as f32));
        let plan = raw_prefix::detail_halo(&self.source, &history);
        let overlap = plan.map(|(halo, _)| halo);
        // CPU expands only the camera input. The device needs the support
        // in its dispatch rectangle as well.
        let extra = if gpu.is_none() && history.profiled_noise.is_some() {
            overlap.unwrap_or(0).saturating_sub(254)
        } else {overlap.unwrap_or(0)};
        let (window, inner) = if warped && !view.zooming && view.loupe.is_none() && view.scale>=1.
            && extra==0 && self.can_preview_geometry(state) {
            // During editing the next angle invalidates the pan margin.
            // Keep the work and published sizes stable as the origin moves.
            let mut work=[0;4];
            let mut inner=[0;4];
            for axis in 0..2 {
                let full=[fw,fh][axis];
                let span=((view.stage[axis]/view.scale).ceil() as u32).saturating_add(4).min(full);
                let lo=(visible[axis]*full as f32).floor() as u32;
                let start=lo.saturating_sub(1).min(full-span);
                let origin=start.saturating_sub(48)/32*32;
                let size=(span+2*48+31).div_ceil(32)*32;
                work[axis]=origin;
                work[axis+2]=size.min(full-origin);
                inner[axis]=start;
                inner[axis+2]=span;
            }
            (work,inner)
        } else if warped || mapped {
            // Geometry aligns the inverse sensor footprint. The destination
            // only needs the capture sharpener's block grid and overlap.
            aligned_detail(visible, [fw,fh], 32, 48 + extra, view.loupe.is_some())
        } else if self.source.input.filters == 9 {
            aligned_detail(visible, [fw, fh], 96, 64 + extra, view.loupe.is_some())
        } else if gpu.is_some() || view.loupe.is_none() || extra > 0 {
            aligned_detail(visible, [fw, fh], 736, 48 + extra, view.loupe.is_some())
        } else {
            detail_rects(visible, [fw, fh])
        };
        let mut window = window;
        let mut inner = inner;
        // Keep a short pan margin for expensive point mappers. Only the
        // demosaic needs sensor tile alignment on the CPU.
        if gpu.is_none() && !mapped && !warped && view.loupe.is_none() && overlap == Some(0)
            && state.mask_layers.is_empty() && !crate::masks::has_defringe(state)
            && matches!(state.character(), lx_semantic::RenderingCharacter::AgX
                | lx_semantic::RenderingCharacter::Filmic | lx_semantic::RenderingCharacter::BaseCurve)
        {
            for axis in 0..2 {
                let n = extent[axis];
                let lo = (visible[axis] * n as f32).floor() as u32;
                let hi = ((visible[axis] + visible[axis+2]) * n as f32).ceil() as u32;
                let start = lo.saturating_sub(16);
                let end = (hi + 16).min(n);
                inner[axis] = start;
                inner[axis+2] = end - start;
                window[axis] = start.saturating_sub(64) / 32 * 32;
                window[axis+2] = (end + 64).min(n) - window[axis];
            }
        }
        let masked = crate::masks::active(&state.mask_layers);
        let margin = if masked { crate::masks::support(&state.mask_layers, [fw, fh]) }
            else { 0 };
        // Publish only inner. Local operations read mask_rect, and the RAW
        // graph in turn needs its normal demosaic and capture margin around it.
        let mut mask_rect = inner;
        if margin != 0 {
            let xtrans = self.source.input.filters == 9;
            let grid = if xtrans { 96 } else { 736 };
            let halo = if xtrans { 64 } else { 48 } + extra;
            for axis in 0..2 {
                let n = [fw, fh][axis];
                let lo = inner[axis].saturating_sub(margin) / 32 * 32;
                let hi = (inner[axis] + inner[axis + 2] + margin).div_ceil(32) * 32;
                mask_rect[axis] = lo;
                mask_rect[axis + 2] = hi.min(n) - lo;
                window[axis] = lo.saturating_sub(halo) / grid * grid;
                let end = if xtrans { hi + halo } else {
                    (hi + 36 + extra - 10).div_ceil(92) * 92 + 20
                };
                window[axis + 2] = end.min(n) - window[axis];
            }
        }
        if !mapped && gpu.is_none() && (extra >= 64 || history.ai_camera.is_some() || history.profiled_noise.is_some() || state.get(lx_semantic::ControlId::Dehaze) != 0.)
            && self.source.input.filters != 9
        {
            // Leave the published margin alone. Only the demosaic needs the
            // 92-pixel RCD phase, while sharpening needs a multiple of 32.
            for axis in 0..2 {
                let origin = mask_rect[axis].saturating_sub(48 + extra) / 32 * 32;
                if history.ai_camera.is_some() || history.profiled_noise.is_some() {
                    window[axis+2]=(mask_rect[axis]+mask_rect[axis+2]+48+extra).min([fw,fh][axis])-origin;
                } else {
                    window[axis + 2] -= origin - window[axis];
                }
                window[axis] = origin;
            }
        }
        if mapped && gpu.is_some() {
            // RCD and Markesteijn start at the first sensor site of the
            // complete crop. After a reflection this is the high edge.
            let edit = state.geometry();
            let orientation = raw_prefix::compose_orientation(self.source.metadata.orientation,
                edit.quarter_turns, edit.mirror);
            let step = if self.source.input.filters == 9 { 96 } else { 92 };
            for axis in 0..2 {
                let sensor_axis = axis ^ usize::from(orientation & 4 != 0);
                if orientation & [2,1][sensor_axis] != 0 {
                    let gap = extent[axis] - window[axis] - window[axis+2];
                    window[axis+2] += gap % step;
                } else {
                    let delta = window[axis] % (if step == 92 { 736 } else { 96 });
                    window[axis] -= delta;
                    window[axis+2] += delta;
                }
            }
        }
        if matches!(plan, Some((_, true))) {
            // Anchor each coarsest sample at the same site as on the full frame.
            for axis in 0..2 {
                let delta = window[axis] % 128;
                window[axis] -= delta;
                window[axis + 2] += delta;
            }
        }
        if std::env::var_os("LX_ADVICE_PROFILE").is_some() {
            eprintln!("detail visible={visible:?} work={window:?} published={inner:?}");
        }
        let texture = state.get(lx_semantic::ControlId::Texture) != 0.;
        let warp_window = warped && detail_region_eligible(state) && !crate::masks::has_defringe(state);
        let can_window = !(mapped && matches!(plan, Some((_, true)))) && !crate::masks::has_defringe(state)
            && (!texture || window[2].min(window[3]) >= 1024)
            && (warp_window || (!warped && detail_region_eligible(state))) && overlap.is_some()
            && (warp_window || margin != 0 || window != [0, 0, fw, fh]);
        if let Some([w, h]) = view.render_bounds(extent)
            && (!can_window || 5 * u64::from(window[2]) * u64::from(window[3]) >= 4 * u64::from(w) * u64::from(h))
        {
            self.detail_cache.prepare_detail(&self.stock_cache, None);
            self.detail_cache.set_haze_window(None);
            self.detail_cache.set_clarity_window(None);
            std::mem::swap(&mut self.stock_cache, &mut self.detail_cache);
            std::mem::swap(&mut self.recycler, &mut self.detail_recycler);
            std::mem::swap(&mut self.presence_preview, &mut self.detail_presence);
            self.device_masks.swap(0, 1);
            let full = !view.live && crate::masks::DeviceCoverage::supports(state);
            let result = self.canvas(hybrid, gpu, state, RenderReq { rev: 0, full }, lut, (w, h));
            self.device_masks.swap(0, 1);
            std::mem::swap(&mut self.presence_preview, &mut self.detail_presence);
            std::mem::swap(&mut self.recycler, &mut self.detail_recycler);
            std::mem::swap(&mut self.stock_cache, &mut self.detail_cache);
            self.detail_cache.finish_detail();
            let frame = result?;
            let texture = frame.texture.or_else(|| upload_display_pixels(&frame.pixels));
            let region = DetailRegion { norm: [0., 0., 1., 1.], visible, extent, scaled: Some([w, h]), estimated: false };
            return Ok((frame.photo, Some(region), texture));
        }
        let cpu_clarity = gpu.is_none()
            && state.get(lx_semantic::ControlId::Clarity) != 0. && state.live_grade().is_identity();
        let overlay = masked && detail_region_eligible(state);
        // The same post-Dehaze cut works without a crop or overlay.
        // Expand it below for all eight Texture bands before sharpening.
        let cpu_haze = gpu.is_none() && !cpu_clarity && !warped
            && state.get(lx_semantic::ControlId::Dehaze) != 0. && state.live_grade().is_identity()
            && (Self::preview_presence(state) || overlay)
            && raw_prefix::detail_halo(&self.source, &self.history) == Some((0, false));
        if cpu_haze && texture {
            for axis in 0..2 {
                let n = extent[axis];
                let origin = mask_rect[axis].saturating_sub(48 + 510).min(n.saturating_sub(1024)) / 32 * 32;
                let end = (mask_rect[axis] + mask_rect[axis+2] + 48 + 510).max(origin + 1024).min(n);
                window[axis] = origin;
                window[axis+2] = end - origin;
            }
        }
        let whole_presence = !can_window && (!warped || state.get(ControlId::Clarity) != 0.)
            && (Self::preview_presence(state) || (overlay && lx_semantic::presence::active(state)))
            && (gpu.is_some() || cpu_clarity || cpu_haze);
        if view.live && view.loupe.is_none() && state.defringe().active() && state.mask_layers.is_empty()
            && inner != [0,0,fw,fh] && u64::from(fw)*u64::from(fh) <= 50_000_000
            && (gpu.is_some() || view.scale >= 1.)
        {
            let Some(mut image) = self.fringe_live(gpu.as_deref_mut(), state, extent, inner)? else {
                return self.develop_view(hybrid, gpu, state, crate::worker::DetailView { live: false, ..view }, lut);
            };
            let [x,y,w,h] = inner;
            if state.effects().grain_amount > 0. {
                lx_semantic::effects::grain::Plan::new(state.effects(),self.source.grain_seed(),extent,[x,y])
                    .preview(&mut image.data,w as usize,&mut self.grain_fields[1]);
            }
            let norm = [x as f32/fw as f32, y as f32/fh as f32, w as f32/fw as f32, h as f32/fh as f32];
            let region = DetailRegion { norm, visible, extent, scaled: None, estimated: true };
            let photo = Arc::new(PhotoFrame::native(image, None));
            self.detail_recycler.keep_window(photo.clone());
            return Ok((photo, Some(region), None));
        }
        // Without a device the whole-photo route corrects the same CPU picture.
        if state.defringe().active() && state.mask_layers.is_empty()
            && (!lx_semantic::presence::active(state) || gpu.is_none()) && extent == [fw,fh]
            && inner != [0,0,fw,fh] && u64::from(fw)*u64::from(fh) <= 50_000_000
        {
            let [x,y,w,h] = inner;
            let photo = self.fringe_preview(state, None, Some(inner))?;
            let norm = [x as f32/fw as f32, y as f32/fh as f32, w as f32/fw as f32, h as f32/fh as f32];
            let region = DetailRegion { norm, visible, extent, scaled: None, estimated: false };
            let photo = if state.effects().grain_amount > 0. {
                let mut image = Arc::unwrap_or_clone(photo.linear());
                lx_semantic::effects::grain::Plan::new(state.effects(),self.source.grain_seed(),extent,[x,y])
                    .preview(&mut image.data,w as usize,&mut self.grain_fields[1]);
                PhotoFrame::native(image,None)
            } else { photo };
            return Ok((Arc::new(photo),Some(region),None));
        }
        if !can_window && !whole_presence {
            return Ok((self.develop_full(gpu, state)?, None, None));
        }
        if cpu_clarity && whole_presence {
            // The entire camera and all upstream filters have already been
            // accounted for by the pyramid. Only capture sharpening follows.
            for axis in 0..2 {
                let origin = mask_rect[axis].saturating_sub(48) / 32 * 32;
                let end = (mask_rect[axis] + mask_rect[axis + 2] + 48).min([fw, fh][axis]);
                window[axis] = origin;
                window[axis + 2] = end - origin;
            }
        }
        // Clarity reads the whole photo and the Mixer before it. While another
        // control moves, mix only around the visible part at full size. A
        // Clarity drag keeps the exact Mixer result it already has.
        let mixed = history.effective(&lx_history::Instance::base("colorequal")).is_ok_and(|s| s.enabled);
        let mut upstream = state.clone();
        upstream.set(ControlId::Clarity, 0.);
        // A range can turn a small change of its guide into a different
        // selection. Newly windowed overlays must see the exact Mixer.
        let exact_overlay = masked && (warped || state.mask_layers.iter().any(|layer|
            layer.components.iter().any(|c| matches!(c.source, lx_semantic::masks::Source::Parametric { .. }))));
        let near = (view.live && whole_presence && mixed && !exact_overlay && state.get(ControlId::Clarity) != 0.
            && state.live_grade().is_identity() && !self.detail_mixed.as_ref().is_some_and(|old| crate::controller::same_edit(old, &upstream))
            && (gpu.is_none() || u64::from(fw) * u64::from(fh) > 16_777_216))
            .then(|| lx_pipe::near_mixer::plan(if cpu_clarity { window } else { mask_rect }, [fw, fh])).flatten();
        let estimated = near.is_some();
        if estimated { history.to_mut().near_mixer = near; }
        self.detail_mixed = (whole_presence && mixed && !estimated).then_some(upstream);
        lx_pipe::cancel::check()?;
        let fixed = view.live && overlay && margin == 0 && crate::masks::DeviceCoverage::supports(state);
        let device = gpu.as_mut().filter(|_| fixed || (!masked && (!texture || Self::preview_presence(state)))).and_then(|gpu| {
            let work = if whole_presence { [0, 0, fw, fh] } else { window };
            let layers = if fixed {
                self.device_masks[1].prepare(&mut gpu.pipe, &self.source, &history, state, inner, extent)
                    .map_err(|e| log_cpu_fallback("Detail coverage", &e)).ok()?
            } else { Vec::new() };
            self.gpu_cache.resident_detail_overlay(&mut gpu.pipe, &self.source, &history, work, inner,
                display, &layers).map_err(|e| log_cpu_fallback("Detail", &e)).ok()
        });
        lx_pipe::cancel::check()?;
        if gpu.is_some() { crate::library_viewport::check_shared_device()?; }
        let [x, y, w, h] = inner;
        let norm = [x as f32 / fw as f32, y as f32 / fh as f32,
                    w as f32 / fw as f32, h as f32 / fh as f32];
        let region = Some(DetailRegion { norm, visible, extent: [fw, fh], scaled: None, estimated });
        if let Some((texture, read)) = device {
            let source = self.source.clone();
            let state = state.clone();
            let photo = PhotoFrame::native_resident(w, h, move || {
                if crate::library_viewport::check_shared_device().is_ok()
                    && let Ok(Ok(image)) = crate::library_viewport::catch_shared_gpu(read) { return Arc::new(image); }
                // Replay the exact published coordinates on loss, even when
                // the CPU planner would choose a different pan margin.
                let _guard = lx_pipe::cancel::Generation::default().begin();
                let mut doc = Self::from_source(source).expect("reopen detail source");
                let image = doc.full(&state).expect("CPU detail recovery").linear();
                let mut data = Vec::with_capacity(w as usize * h as usize * 4);
                for row in y..y+h {
                    let base = (row as usize * fw as usize + x as usize) * 4;
                    data.extend_from_slice(&image.data[base..base + w as usize * 4]);
                }
                Arc::new(ImageF32 { w, h, channels: 4, data })
            });
            return Ok((Arc::new(photo), region, Some(texture)));
        }
        let [x, y, w, h] = mask_rect;
        self.detail_recycler.reclaim();
        let readback = gpu.as_mut().filter(|_| overlay).and_then(|gpu| {
            let work = if whole_presence { [0, 0, fw, fh] } else { window };
            self.gpu_cache.render_detail_into(&mut gpu.pipe, &self.source, &history, work, mask_rect,
                display, self.detail_recycler.plane())
                .map_err(|e| log_cpu_fallback("Masked detail", &e)).ok()
        });
        if readback.is_none() && whole_presence && !cpu_clarity && !cpu_haze {
            return Ok((self.develop_full(gpu, state)?, None, None));
        }
        let mut image = if let Some(image) = readback { image } else {
            // A point operation can run after cropping away the halo. Keep the
            // sharpened input in the existing reusable plane during a curve drag.
            let edit = sharpen::Edit::new(state);
            let grade = edit.grade(state);
            let key = (edit.active() && !grade.curve.is_identity() && state.mask_layers.is_empty()
                && !lx_semantic::presence::active(state)).then(|| {
                let mut input = state.clone();
                input.set_tone_curve(Default::default());
                (window, profiles::Chosen::new(state), input)
            });
            let hit = self.detail_curve_input.take().zip(key.as_ref()).is_some_and(
                |((rect, chosen, old), (next, profiles, new))| {
                    rect == *next && chosen == *profiles && crate::controller::same_edit(&old, new)
                        && old.sharpening_preview() == new.sharpening_preview()
                });
            let image = if hit {
                Arc::new(ImageF32 { w: window[2], h: window[3], channels: 4,
                    data: std::mem::take(&mut self.detail_sharp) })
            } else {
                let upstream_grade = if key.is_some() { Default::default() } else { grade };
                self.detail_cache.prepare_detail(&self.stock_cache, (!cpu_clarity && !cpu_haze).then_some(window));
                self.detail_cache.set_haze_window(cpu_haze.then_some(window));
                self.detail_cache.set_clarity_window(cpu_clarity.then_some(window));
                let result = if let Some(gpu) = gpu.as_mut().filter(|_| texture && !mapped && !warped) {
                    gpu.pipe.reset_native_history_controls();
                    self.detail_presence.render_texture_window(
                        &mut gpu.pipe, &self.source, &self.history, &history, window,
                        |lab| if !edit.active() { Self::grade_lab(lab, &grade) },
                    ).map(|(image, _)| Arc::new(image))
                } else if !edit.active() && !grade.is_identity() {
                    raw_prefix::render_window_adjusted(&mut self.detail_cache, &self.source, &history,
                        |lab| Self::grade_lab(lab, &grade))
                } else {
                    raw_prefix::render_stock_cached_shared(&mut self.detail_cache, &self.source, &history, None)
                };
                self.detail_cache.finish_detail();
                let stock = result?;
                // Global Clarity needs the full pyramid. Capture sharpening and
                // publication need only the aligned window with its support.
                let stock = if cpu_clarity && [stock.w, stock.h] != [window[2], window[3]] {
                    if [stock.w, stock.h] != [fw, fh] || stock.channels != 4 {
                        return Err("unexpected global Clarity extent".into());
                    }
                    let [left, top, width, height] = window;
                    let stride = width as usize * 4;
                    let mut data = std::mem::take(&mut self.detail_input);
                    data.resize(stride * height as usize, 0.);
                    lx_par::par_bands_mut(&mut data, stride, 4, |first, rows| {
                        for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
                            let at = ((top as usize + first + dy) * fw as usize + left as usize) * 4;
                            row.copy_from_slice(&stock.data[at..at + stride]);
                        }
                    });
                    Arc::new(ImageF32 { w: width, h: height, channels: 4, data })
                } else { stock };
                if edit.active() {
                    let result = edit.develop_into(&stock, display.scale, upstream_grade, std::mem::take(&mut self.detail_sharp));
                    if cpu_clarity && let Ok(input) = Arc::try_unwrap(stock) { self.detail_input = input.data; }
                    Arc::new(result)
                } else { stock }
            };
            if [image.w, image.h] != [window[2], window[3]] || image.channels != 4 {
                return Ok((self.develop_full(gpu, state)?, None, None));
            }
            let stride = w as usize * 4;
            let mut data = self.detail_recycler.plane();
            data.resize(stride * h as usize, 0.0);
            lx_par::par_bands_mut(&mut data, stride, 4, |y0, rows| {
                for (dy, row) in rows.chunks_exact_mut(stride).enumerate() {
                    let offset = ((y0 + dy + (y - window[1]) as usize) * image.w as usize
                        + (x - window[0]) as usize) * 4;
                    row.copy_from_slice(&image.data[offset..offset + stride]);
                }
            });
            if key.is_some() {
                lx_grade::process_in_place(&mut data, &grade);
            }
            if let Ok(image) = Arc::try_unwrap(image) {
                self.detail_curve_input = key;
                self.detail_sharp = image.data;
            }
            ImageF32 { w, h, channels: 4, data }
        };
        if masked {
            let start = Instant::now();
            if warped {
                let plan = raw_prefix::MaskWarp::window(&self.source, &history, extent, mask_rect)?
                    .ok_or("missing perspective mask transform")?;
                crate::masks::apply_warped_window(&mut image, &state.mask_layers, [x, y], extent,
                    state.geometry(), &mut self.detail_masks, &plan)?;
            } else if mapped {
                crate::masks::apply_mapped_window(&mut image, &state.mask_layers, [x, y], [fw, fh],
                    state.geometry(), &mut self.detail_masks)?;
            } else {
                crate::masks::apply_window(&mut image, &state.mask_layers, [x, y], [fw, fh], &mut self.detail_masks)?;
            }
            if std::env::var_os("LX_PIPE_STAGE_MS").is_some() {
                eprintln!("mask window {mask_rect:?} published {inner:?} {:.2} ms", start.elapsed().as_secs_f64() * 1e3);
            }
            if mask_rect != inner {
                let stride = inner[2] as usize * 4;
                for row in 0..inner[3] as usize {
                    let at = (((inner[1] - y) as usize + row) * w as usize + (inner[0] - x) as usize) * 4;
                    image.data.copy_within(at..at + stride, row * stride);
                }
                image.data.truncate(stride * inner[3] as usize);
                image.w = inner[2];
                image.h = inner[3];
            }
        }
        if state.effects().grain_amount>0. {
            lx_semantic::effects::grain::Plan::new(state.effects(),self.source.grain_seed(),extent,[inner[0],inner[1]])
                .preview(&mut image.data,image.w as usize,&mut self.grain_fields[1]);
        }
        let photo = Arc::new(PhotoFrame::native(image, None));
        self.detail_recycler.keep_window(photo.clone());
        Ok((photo, region, None))
    }

    fn try_gpu_export_presence(
        &mut self, state: &SemanticState, gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
    ) -> Result<Option<Arc<ImageF32>>, String> {
        if std::env::var("LX_GPU").as_deref() == Ok("off") {
            log_cpu_fallback("Export", "LX_GPU=off");
            return Ok(None);
        }
        let rendered = if let Some(pipe) = gpu {
            self.presence_photo(Some(pipe), state, None)
        } else {
            match crate::export::with_export_pipe(|pipe| self.presence_photo(Some(pipe), state, None)) {
                Ok(result) => result,
                Err(error) => {
                    log_cpu_fallback("Export", &error);
                    return Ok(None);
                }
            }
        };
        match rendered {
            Ok(Some((photo, _))) => {
                let image = photo.linear();
                eprintln!("Native Export: backend=gpu presence {}x{}", image.w, image.h);
                Ok(Some(image))
            }
            Ok(None) => {
                log_cpu_fallback("Export", "Presence GPU path unavailable");
                Ok(None)
            }
            Err(error) => {
                log_cpu_fallback("Export", &crate::errors::readable_gpu(&error));
                Ok(None)
            }
        }
    }

    fn export_defringe(
        &self, gpu: Option<&mut lx_pipe::gpu::GpuPipe>, image: &ImageF32, state: &SemanticState,
    ) -> Result<ImageF32, String> {
        if !crate::masks::has_defringe(state) {
            return Ok(image.clone());
        }
        let state = &*super::geometry::projected(&self.source, state, image)?;
        let scale = self.scale(image, state);
        let run = |pipe: &mut lx_pipe::gpu::GpuPipe| {
            crate::masks::apply_defringe_on(
                image, state, scale, &mut Default::default(), Some(pipe.core()),
            )
        };
        if let Some(pipe) = gpu {
            let corrected = run(pipe)?;
            eprintln!("Native Export: backend=gpu defringe {}x{}", corrected.w, corrected.h);
            return Ok(corrected);
        }
        match crate::export::with_export_pipe(run) {
            Ok(Ok(corrected)) => {
                eprintln!("Native Export: backend=gpu defringe {}x{}", corrected.w, corrected.h);
                Ok(corrected)
            }
            Ok(Err(error)) => Err(error),
            Err(error) => {
                log_cpu_fallback("Export defringe", &error);
                crate::masks::apply_defringe(image, state, scale, &mut Default::default())
            }
        }
    }

    /// `resize` lets finalscale run on the GPU too. The flag says whether it did.
    /// Callers that still have to work on the full-size picture pass `None`.
    fn try_gpu_export_linear(
        &mut self, state: &SemanticState, gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
        resize: Option<&crate::export::Settings>,
    ) -> Result<Option<(Arc<ImageF32>, bool)>, String> {
        // Only a finished linear image may go straight into finalscale.
        if lx_semantic::presence::active(state) && !Self::resident_presence(state) {
            return Ok(None);
        }
        if std::env::var("LX_GPU").as_deref() == Ok("off") {
            log_cpu_fallback("Export", "LX_GPU=off");
            return Ok(None);
        }
        let masked = self.uses_mask_history(state)?;
        self.apply_edit(state)?;
        let history = Self::render_history(&self.source, &self.history, state, masked)?.into_owned();
        let eligibility = raw_prefix::gpu_history_eligibility(&history);
        if !eligibility.eligible {
            log_cpu_fallback(
                "Export",
                eligibility.reason.as_deref().unwrap_or("history is not GPU-plan eligible"),
            );
            return Ok(None);
        }
        let display = Self::display_controls(state);
        let (cache, source) = (&mut self.gpu_cache, &self.source);
        let output_roi = resize.filter(|settings| crate::export::gpu_finalscale(settings.size))
            .map(|settings| move |w: u32, h: u32| crate::export::output_roi(settings, w, h));
        let mut render = |pipe: &mut lx_pipe::gpu::GpuPipe| {
            let output_roi = output_roi.as_ref()
                .map(|roi| roi as &dyn Fn(u32, u32) -> Result<lx_op_finalscale::Roi, String>);
            cache.render_export_linear(pipe, source, &history, masked, display, output_roi)
        };
        let rendered = if let Some(pipe) = gpu {
            render(pipe)
        } else {
            match crate::export::with_export_pipe(render) {
                Ok(result) => result,
                Err(error) => {
                    log_cpu_fallback("Export", &error);
                    return Ok(None);
                }
            }
        };
        match rendered {
            Ok((image, resized)) => {
                let scaler = if resized { " finalscale=gpu linear" } else { "" };
                eprintln!("Native Export: backend=gpu{scaler} {}x{}", image.w, image.h);
                Ok(Some((image, resized)))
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
        let mut frame = Self::encode(self.grain_photo(state,photo), q, lut, start);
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
        let mut frame = Self::encode(self.grain_photo(state,photo), q, lut, start);
        frame.info.gpu = readback != 0;
        frame.info.readback_bytes = readback;
        if frame.photo.mask_coverage.is_some() { self.recycler.keep_window(frame.photo.clone()); }
        Ok(Some(frame))
    }

    pub(super) fn presence_full(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
    ) -> Result<Arc<PhotoFrame>, String> {
        match self.presence_photo(pipe, state, None)? {
            Some((photo, _)) => Ok(self.grain_photo(state,photo)),
            None => self.full(state),
        }
    }

    pub(super) fn preview_presence(state: &SemanticState) -> bool {
        lx_semantic::presence::active(state)
            && !crate::masks::active(&state.mask_layers) && !crate::masks::has_defringe(state)
    }

    pub(super) fn resident_presence(state: &SemanticState) -> bool {
        Self::preview_presence(state)
            && (!state.geometry().changes_pixels() || state.geometry().warped())
    }

    fn presence_photo(
        &mut self, mut pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
        fit: Option<FitBounds>,
    ) -> Result<Option<(Arc<PhotoFrame>, u64)>, String> {
        // Keep the same camera checkpoints and sharpening as the unmasked
        // canvas. The overlay needs one scaled linear guide, before grain.
        if let Some((w, h)) = fit
            && (lx_semantic::presence::active(state) || state.get(ControlId::Structure) != 0.)
            && crate::masks::active(&state.mask_layers)
            && !crate::masks::native::needed(&state.mask_layers)
            && !crate::masks::has_defringe(state)
            && let Some(pipe) = pipe.as_deref_mut()
        {
            self.apply_edit(state)?;
            let history = Self::render_history(&self.source, &self.history, state, false)?;
            self.recycler.reclaim();
            let result = self.gpu_cache.render_resident_display(
                pipe, &self.source, &history, Some([w, h]), false, Self::display_controls(state),
            ).and_then(|(width, height)| {
                let mut data = self.recycler.plane();
                data.resize(width as usize * height as usize * 4, 0.);
                pipe.read_native_rows([0, 0, width, height], &mut data).map_err(|e| e.to_string())?;
                Ok(ImageF32 { w: width, h: height, channels: 4, data })
            });
            match result {
                Ok(image) => {
                    let bytes = image.data.len() as u64 * 4;
                    return Ok(Some((Arc::new(self.fit_overlay(Arc::new(image), state)?), bytes)));
                }
                Err(error) if lx_pipe::cancel::superseded_here() => return Err(error),
                Err(error) => {
                    log_cpu_fallback("Presence overlay", &error);
                    return Ok(None);
                }
            }
        }
        // Dehaze alone can cross the fringe threshold on the GPU input.
        // Keep Clarity and Texture drags on their existing resident prefix.
        if fit.is_some() && pipe.is_some() && state.defringe().active() && state.mask_layers.is_empty()
            && state.get(ControlId::Dehaze) != 0. && state.get(ControlId::Clarity) == 0.
            && state.get(ControlId::Texture) == 0.
        {
            return self.fringe_preview(state, fit, None).map(|photo| Some((Arc::new(photo), 0)));
        }
        if lx_semantic::presence::active(state) && (!state.geometry().changes_pixels() || state.geometry().warped())
            && !crate::masks::native::needed(&state.mask_layers)
            && let Some(pipe) = pipe.as_deref_mut()
        {
            self.apply_edit(state)?;
            let history = Self::render_history(&self.source, &self.history, state, false)?;
            match self.gpu_cache.render_shared_display(pipe, &self.source, &history,
                fit.map(|(w, h)| [w, h]), Self::display_controls(state))
            {
                Ok(image) => {
                    let bytes = image.data.len() as u64 * 4;
                    let photo = if Self::resident_presence(state) {
                        PhotoFrame::native_shared(image, None)
                    } else {
                        self.finish_photo_on(Arc::unwrap_or_clone(image), state, Some(pipe.core()))?
                    };
                    return Ok(Some((Arc::new(photo), bytes)));
                }
                Err(error) if lx_pipe::cancel::superseded_here() => return Err(error),
                Err(error) => log_cpu_fallback("Resident Presence", &error),
            }
        }
        self.replay_presence_photo(pipe, state, fit)
    }

    fn replay_presence_photo(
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
        self.apply_edit(state)?;
        let mut base = self.history.clone();
        super::geometry::apply(&self.source,&mut base,state.geometry())?;
        let mut history=base.clone();
        crate::masks::native::append_global_presence(&mut history, state)?;
        let sharpen = sharpen::Edit::new(state);
        let grade = sharpen.grade(state);
        let (mut image, readback) = native_gpu::render_presence(
            pipe, &mut self.presence_preview, &self.source, &base, &history, fit, |lab| {
                if !sharpen.active() {
                    Self::grade_lab(lab, &grade);
                }
            },
        )?;
        if sharpen.active() {
            image = sharpen.develop(&image, self.scale(&image, state), grade);
        }
        Ok(Some((Arc::new(self.finish_photo_on(image, state, Some(pipe.core()))?), readback)))
    }

    fn local_gpu_frame(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
        q: RenderReq, lut: &EncodeLut, fit: FitBounds,
    ) -> Result<Option<Frame>, String> {
        let start = Instant::now();
        match self.local_photo(pipe, state, Some(fit)) {
            Ok(Some((photo, readback))) => {
                let mut frame = Self::encode(self.grain_photo(state,photo), q, lut, start);
                frame.info.gpu = readback != 0;
                frame.info.readback_bytes = readback;
                Ok(Some(frame))
            }
            Ok(None) => Ok(None),
            Err(error) => {
                log_cpu_fallback("Fit local masks", &crate::errors::readable_gpu(&error));
                Ok(None)
            }
        }
    }

    fn local_full(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
    ) -> Result<Arc<PhotoFrame>, String> {
        match self.local_photo(pipe, state, None) {
            Ok(Some((photo, _))) => Ok(self.grain_photo(state,photo)),
            Ok(None) => self.full(state),
            Err(error) => {
                log_cpu_fallback("Develop local masks", &crate::errors::readable_gpu(&error));
                self.full(state)
            }
        }
    }

    fn local_photo(
        &mut self, pipe: Option<&mut lx_pipe::gpu::GpuPipe>, state: &SemanticState,
        fit: Option<FitBounds>,
    ) -> Result<Option<(Arc<PhotoFrame>, u64)>, String> {
        let Some(pipe) = pipe.filter(|_| crate::masks::native::needs_extended(&state.mask_layers)) else {
            return Ok(None);
        };
        if std::env::var("LX_GPU").as_deref() == Ok("off") {
            return Ok(None);
        }
        pipe.reset_native_history_controls();
        self.apply_edit(state)?;
        let history = Self::render_history(&self.source, &self.history, state, true)?.into_owned();
        let mut sharpen = sharpen::Edit::new(state);
        if fit.is_none() {
            sharpen.output = lx_pipe::sharpening::Output::Image;
        }
        let grade = sharpen.grade(state);
        // Defringe's threshold is discontinuous, so this walk stays on the CPU
        // stock picture and only the fringe correction uses the GPU twin.
        let (mut image, readback) = if crate::masks::has_defringe(state) {
            let stock = raw_prefix::render_develop(&self.source, &history, fit.map(|(w, h)| [w, h]))?;
            (stock, 0)
        } else {
            self.presence_preview.render_gpu_twins(
                pipe, &self.source, &self.history, &history, fit.map(|(w, h)| [w, h]), |lab| {
                    if !sharpen.active() {
                        Self::grade_lab(lab, &grade);
                    }
                },
            )?
        };
        if sharpen.active() {
            image = sharpen.develop(&image, self.scale(&image, state), grade);
        } else if crate::masks::has_defringe(state) && !grade.is_identity() {
            let mut data = vec![0.0; image.data.len()];
            lx_grade::process(&image.data, &mut data, &grade);
            image = ImageF32 { w: image.w, h: image.h, channels: image.channels, data };
        }
        if crate::masks::has_defringe(state) {
            let state = &*super::geometry::projected(&self.source, state, &image)?;
            let corrected = crate::masks::apply_defringe_on(
                &image, state, self.scale(&image, state), &mut Default::default(), Some(pipe.core()),
            )?;
            return Ok(Some((Arc::new(PhotoFrame::native(corrected, Some(Arc::new(image)))), readback)));
        }
        Ok(Some((Arc::new(PhotoFrame::native(image, None)), readback)))
    }

    fn try_gpu_export_local(
        &mut self, state: &SemanticState, gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
    ) -> Result<Option<Arc<ImageF32>>, String> {
        if std::env::var("LX_GPU").as_deref() == Ok("off") {
            log_cpu_fallback("Export", "LX_GPU=off");
            return Ok(None);
        }
        let rendered = if let Some(pipe) = gpu {
            self.local_photo(Some(pipe), state, None)
        } else {
            match crate::export::with_export_pipe(|pipe| self.local_photo(Some(pipe), state, None)) {
                Ok(result) => result,
                Err(error) => {
                    log_cpu_fallback("Export", &error);
                    return Ok(None);
                }
            }
        };
        match rendered {
            Ok(Some((photo, _))) => {
                let image = photo.linear();
                eprintln!("Native Export: backend=gpu local {}x{}", image.w, image.h);
                Ok(Some(image))
            }
            Ok(None) => {
                log_cpu_fallback("Export", "local GPU path unavailable");
                Ok(None)
            }
            Err(error) => {
                log_cpu_fallback("Export", &crate::errors::readable_gpu(&error));
                Ok(None)
            }
        }
    }

    fn display_controls(state: &SemanticState) -> raw_prefix::NativeGpuDisplay {
        let sharpen = sharpen::Edit::new(state);
        raw_prefix::NativeGpuDisplay {
            sharpening: sharpen.active().then_some((sharpen.controls, sharpen.output)),
            grade: sharpen.grade(state),
            scale: raw_prefix::NativeGpuDisplay::PHOTO_SCALE,
        }
    }

    fn resident_overlay(
        &mut self, gpu: &mut native_gpu::PreparedGpu, state: &SemanticState,
        fit: FitBounds, q: RenderReq, start: Instant,
    ) -> Result<Frame, String> {
        self.apply_edit(state)?;
        let history = Self::render_history(&self.source, &self.history, state, false)?;
        let (w,h) = self.gpu_cache.render_resident_display(
            &mut gpu.pipe, &self.source, &history, Some([fit.0,fit.1]), false, Self::display_controls(state),
        )?;
        let layers = self.device_masks[0].prepare(&mut gpu.pipe, &self.source, &history,
            state, [0,0,w,h], [w,h])?;
        let grain = (state.effects().grain_amount > 0.).then(||
            lx_semantic::effects::grain::Plan::new(state.effects(), self.source.grain_seed(), [w,h], [0,0]));
        let read = gpu.pipe.snapshot_overlay(&layers, grain).map_err(|e| e.to_string())?;
        let source = self.source.clone();
        let state = state.clone();
        let photo = PhotoFrame::native_resident(w,h, move || {
            if crate::library_viewport::check_shared_device().is_ok()
                && let Ok(Ok(image)) = crate::library_viewport::catch_shared_gpu(read) {
                return Arc::new(image);
            }
            let _guard = lx_pipe::cancel::Generation::default().begin();
            Self::from_source(source).and_then(|mut doc| doc.render(&state, Some(fit), false))
                .expect("CPU overlay recovery").linear()
        });
        let mut frame = Self::present_native_resident(gpu, Arc::new(photo), q, start)?;
        frame.info.mask_layers_rendered = layers.len() as u64;
        Ok(frame)
    }

    fn vulkan_resident(
        &mut self, gpu: &mut native_gpu::PreparedGpu, state: &SemanticState, fit: Option<FitBounds>,
    ) -> Result<Option<Arc<PhotoFrame>>, String> {
        if lx_semantic::presence::active(state) && !Self::preview_presence(state) {
            return Ok(None);
        }
        let masked = self.uses_mask_history(state)?;
        self.apply_edit(state)?;
        let bounds = fit.map(|(w, h)| [w, h]);
        let history = Self::render_history(&self.source, &self.history, state, masked)?;
        let eligibility = raw_prefix::gpu_history_eligibility(&history);
        if !eligibility.eligible {
            return Ok(None);
        }
        let display = Self::display_controls(state);
        match self.gpu_cache.render_resident_display(
            &mut gpu.pipe, &self.source, &history, bounds, masked, display,
        ) {
            Ok((w, h)) => {
                let grain=state.effects().grain_amount>0.;
                let read:Box<dyn FnOnce()->Result<ImageF32,lx_pipe::gpu::GpuError>+Send+Sync>=if grain {
                    let plan=lx_semantic::effects::grain::Plan::new(state.effects(),self.source.grain_seed(),[w,h],[0,0]);
                    Box::new(gpu.pipe.snapshot_grained(plan).map_err(|e|e.to_string())?)
                } else {Box::new(gpu.pipe.snapshot_native_for_display().map_err(|e|e.to_string())?)};
                let source = self.source.clone();
                let state = state.clone();
                Ok(Some(Arc::new(PhotoFrame::native_resident(w, h, move || {
                    match crate::library_viewport::check_shared_device()
                        .and_then(|_| crate::library_viewport::catch_shared_gpu(read))
                        .and_then(|result| result.map_err(|e| e.to_string())) {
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
        if crate::masks::native::needs_extended(&state.mask_layers) {
            match self.local_photo(Some(&mut gpu.pipe), state, fit) {
                Ok(photo) => return Ok(photo.map(|(photo, _)| photo)),
                Err(error) => {
                    log_cpu_fallback("Vulkan Develop local masks", &crate::errors::readable_gpu(&error));
                    return Ok(None);
                }
            }
        }
        if crate::masks::has_defringe(state) {
            if fit.is_some() && state.mask_layers.is_empty() {
                return self.fringe_preview(state, fit, None).map(|photo| Some(Arc::new(photo)));
            }
            let masked = self.uses_mask_history(state)?;
            let image = self.cpu_defringe_checkpoint(state, fit, false)?;
            if masked {
                let state = &*super::geometry::projected(&self.source, state, &image)?;
                let corrected = crate::masks::apply_defringe_on(
                    &image, state, self.scale(&image, state), &mut Default::default(),
                    Some(gpu.pipe.core()),
                )?;
                return Ok(Some(Arc::new(PhotoFrame::native(corrected, Some(Arc::new(image))))));
            }
            return Ok(Some(Arc::new(self.finish_photo_on(
                image, state, Some(gpu.pipe.core()),
            )?)));
        }
        let masked = self.uses_mask_history(state)?;
        self.apply_edit(state)?;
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
        let display = Self::display_controls(state);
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
                        let state = &*super::geometry::projected(&self.source, state, &image)?;
                        let corrected = crate::masks::apply_defringe_on(
                            &image, state, self.scale(&image, state), &mut Default::default(),
                            Some(gpu.pipe.core()),
                        )?;
                        return Ok(Some(Arc::new(PhotoFrame::native(corrected, Some(image)))));
                    }
                    Ok(Some(Arc::new(self.finish_photo_on(
                        Arc::unwrap_or_clone(image), state, Some(gpu.pipe.core()),
                    )?)))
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
        if state.geometry().warped() || !crate::masks::native::needed(&state.mask_layers) {
            return Ok(false);
        }
        self.apply_edit(state)?;
        Ok(crate::masks::native::can_register(&self.source, &self.history))
    }

    pub fn export(
        path: &Path, state: Option<&SemanticState>, settings: &crate::export::Settings,
    ) -> crate::export::Result<(ImageF32, Vec<u8>)> {
        let mut doc = Self::open(path)?;
        doc.export_opened(state, settings, None)
    }

    /// The same picture as `export_opened`, as 8-bit rows if the file needs no
    /// more and the GPU can hand them over band by band.
    pub(super) fn export_file(
        &mut self, state: Option<&SemanticState>, settings: &crate::export::Settings,
        mut gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
    ) -> crate::export::Result<(crate::export::Picture, Vec<u8>)> {
        if let Some(state) = state { self.require_ai(state, &Default::default())?; }
        if let Some(packed) = self.try_gpu_export_rgb8(state, settings, gpu.as_deref_mut())? {
            return Ok(packed);
        }
        let (image, icc) = self.export_opened(state, settings, gpu)?;
        Ok((crate::export::Picture::Float(image), icc))
    }

    /// The sharpened, unmasked-overlay route of `export_opened`. `None` leaves the
    /// export to that function, which also reports why the GPU was not used.
    fn try_gpu_export_rgb8(
        &mut self, state: Option<&SemanticState>, settings: &crate::export::Settings,
        gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
    ) -> crate::export::Result<Option<(crate::export::Picture, Vec<u8>)>> {
        if std::env::var("LX_GPU").as_deref() == Ok("off")
            || (gpu.is_some() && crate::library_viewport::check_shared_device().is_err())
        {
            return Ok(None);
        }
        let Some((rows, icc)) = crate::export::Rgb8Rows::new(settings)? else { return Ok(None) };
        let state = &match state {
            Some(state) => {
                let mut state = state.clone().with_sharpening_preview(None);
                crate::auto_wb::resolve(&self.source, &mut state);
                state
            }
            None => self.baseline.clone(),
        };
        let masked = self.uses_mask_history(state)?;
        if sharpen::Edit::new(state).controls.amount == 0.0
            || lx_semantic::presence::active(state)
            || crate::masks::native::needs_extended(&state.mask_layers)
            || crate::masks::has_defringe(state)
            || (!masked && crate::masks::active(&state.mask_layers))
        {
            return Ok(None);
        }
        self.apply_edit(state)?;
        let history = Self::render_history(&self.source, &self.history, state, masked)?.into_owned();
        if !raw_prefix::gpu_history_eligibility(&history).eligible {
            return Ok(None);
        }
        let display = Self::display_controls(state);
        let (cache, source) = (&mut self.gpu_cache, &self.source);
        let mut data = Vec::new();
        let mut render = |pipe: &mut lx_pipe::gpu::GpuPipe| {
            let packed = |[w, h]: [u32; 2]| w as usize * h as usize * 3;
            cache.render_export_rows(pipe, source, &history, masked, display, packed, |size, row, pixels| {
                if data.is_empty() {
                    data = vec![0; packed(size)];
                }
                let start = row * size[0] as usize * 3;
                let grain = (history.effects.grain_amount > 0.).then(||
                    lx_semantic::effects::grain::Plan::new(history.effects,source.grain_seed(),size,[0,row as u32]));
                rows.convert(pixels, &mut data[start..start + pixels.len() / 4 * 3], grain, size[0] as usize);
            })
        };
        let rendered = match gpu {
            Some(pipe) => render(pipe),
            None => crate::export::with_export_pipe(render).and_then(|result| result),
        };
        match rendered {
            Ok(Some([w, h])) => {
                eprintln!("Native Export: backend=gpu rgb8 {w}x{h}");
                Ok(Some((crate::export::Picture::Rgb8 { w, h, data }, icc)))
            }
            Ok(None) => Ok(None),
            Err(error) => {
                log_cpu_fallback("Export rows", &crate::errors::readable_gpu(&error));
                Ok(None)
            }
        }
    }

    pub(super) fn export_opened(&mut self,state:Option<&SemanticState>,settings:&crate::export::Settings,
        gpu:Option<&mut lx_pipe::gpu::GpuPipe>)->crate::export::Result<(ImageF32,Vec<u8>)> {
        let (mut image,icc)=self.export_base(state,settings,gpu)?;
        if let Some(state)=state.filter(|s|s.effects().grain_amount>0.) {
            lx_semantic::effects::grain::Plan::new(state.effects(),self.source.grain_seed(),[image.w,image.h],[0,0])
                .apply(&mut image.data,image.w as usize,false);
        }
        Ok((image,icc))
    }
    fn export_base(
        &mut self, state: Option<&SemanticState>, settings: &crate::export::Settings,
        mut gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
    ) -> crate::export::Result<(ImageF32, Vec<u8>)> {
        if let Some(state) = state { self.require_ai(state, &Default::default())?; }
        if gpu.is_some() && crate::library_viewport::check_shared_device().is_err() {
            gpu = None;
        }
        let baseline = self.baseline.clone();
        // Alt preview is a Develop overlay. Export always writes the image.
        let mut exported = state.map(|state| state.clone().with_sharpening_preview(None));
        if let Some(state) = exported.as_mut() {
            crate::auto_wb::resolve(&self.source, state);
        }
        let state = exported.as_ref().unwrap_or(&baseline);
        let masked = self.uses_mask_history(state)?;
        let sharpened = sharpen::Edit::new(state).controls.amount != 0.0;
        let overlay = !masked && crate::masks::active(&state.mask_layers);
        let defringe = crate::masks::has_defringe(state);
        if lx_semantic::presence::active(state) {
            // Use the same whole-frame or band plan as plain exports. Keep
            // original size, ordered replay and host composition unchanged.
            if Self::resident_presence(state) && crate::export::gpu_finalscale(settings.size)
                && let Some((image, resized)) =
                    self.try_gpu_export_linear(state, gpu.as_deref_mut(), Some(settings))?
            {
                let image = Arc::unwrap_or_clone(image);
                return if resized {
                    crate::export::finish_resized_linear(image, settings, &Default::default())
                } else {
                    crate::export::finish_linear_rec2020(image, settings, None, &Default::default())
                };
            }
            if let Some(image) = self.try_gpu_export_presence(state, gpu.as_deref_mut())? {
                return crate::export::finish_linear_rec2020(
                    Arc::unwrap_or_clone(image), settings, None, &Default::default(),
                );
            }
            let image = self.render(state, None, true)?.linear();
            return crate::export::finish_linear_rec2020(
                Arc::unwrap_or_clone(image), settings, None, &Default::default(),
            );
        }
        if crate::masks::native::needs_extended(&state.mask_layers) {
            if let Some(image) = self.try_gpu_export_local(state, gpu.as_deref_mut())? {
                return crate::export::finish_linear_rec2020(
                    Arc::unwrap_or_clone(image), settings, None, &Default::default(),
                );
            }
            let image = self.render(state, None, true)?.linear();
            return crate::export::finish_linear_rec2020(
                Arc::unwrap_or_clone(image), settings, None, &Default::default(),
            );
        }
        if defringe && std::env::var("LX_GPU").as_deref() != Ok("off") {
            let checkpoint = self.cpu_defringe_checkpoint(state, None, true)?;
            let corrected = self.export_defringe(gpu.as_deref_mut(), &checkpoint, state)?;
            let image = if overlay {
                let state = &*super::geometry::projected(&self.source, state, &corrected)?;
                match self.gpu_overlay_composite(gpu.as_deref_mut(), &corrected, &state.mask_layers, settings) {
                    Ok((image, true)) => {
                        return crate::export::finish_resized_linear(image, settings, &Default::default());
                    }
                    Ok((image, false)) => image,
                    Err(error) => {
                        log_cpu_fallback("Export masks", &error);
                        let mut coverage = crate::masks::CoverageCache::default();
                        crate::masks::apply_cached(
                            &corrected, &state.mask_layers, 1.0, &mut coverage,
                        )?
                    }
                }
            } else {
                corrected
            };
            return crate::export::finish_linear_rec2020(
                image, settings, None, &Default::default(),
            );
        }
        if sharpened || defringe || overlay || masked {
            if overlay {
                let mut global = state.clone();
                global.mask_layers.clear();
                // The overlay is composited at full size, so finalscale stays after
                // it, on the GPU buffer that holds the composite.
                if let Some((source, _)) = self.try_gpu_export_linear(&global, gpu.as_deref_mut(), None)? {
                    let source = if defringe {
                        Arc::new(self.export_defringe(gpu.as_deref_mut(), &source, state)?)
                    } else {
                        source
                    };
                    let state=&*super::geometry::projected(&self.source,state,&source)?;
                    let image = match self.gpu_overlay_composite(gpu.as_deref_mut(), &source, &state.mask_layers, settings) {
                        Ok((image, true)) => {
                            return crate::export::finish_resized_linear(image, settings, &Default::default());
                        }
                        Ok((image, false)) => image,
                        Err(error) => {
                            log_cpu_fallback("Export masks", &error);
                            let mut coverage = crate::masks::CoverageCache::default();
                            crate::masks::apply_cached(
                                &source, &state.mask_layers, 1.0, &mut coverage,
                            )?
                        }
                    };
                    return crate::export::finish_linear_rec2020(
                        image, settings, None, &Default::default(),
                    );
                }
            } else if let Some((image, resized)) = self.try_gpu_export_linear(
                state, gpu.as_deref_mut(), (!defringe).then_some(settings),
            )? {
                if resized {
                    return crate::export::finish_resized_linear(
                        Arc::unwrap_or_clone(image), settings, &Default::default(),
                    );
                }
                let image = if defringe {
                    self.export_defringe(gpu.as_deref_mut(), &image, state)?
                } else {
                    Arc::unwrap_or_clone(image)
                };
                return crate::export::finish_linear_rec2020(
                    image, settings, None, &Default::default(),
                );
            }
            let image = self.render(state, None, true)?.linear();
            return crate::export::finish_linear_rec2020(
                Arc::unwrap_or_clone(image), settings, None, &Default::default(),
            );
        }
        self.apply_edit(state)?;
        let history = Self::render_history(&self.source, &self.history, state, masked)?;
        match gpu {
            Some(pipe) => crate::export::render_native_export_on(
                &self.source, &history, state.live_grade(), settings, pipe, &mut self.gpu_cache,
            ),
            None => crate::export::render_native_export(&self.source, &history, state.live_grade(), settings),
        }
    }
}

#[cfg(test)]
impl Document {
    /// Exports whose finalscale ran on the GPU before readback.
    pub(super) fn gpu_resizes(&self) -> u64 {
        self.gpu_cache.gpu_resizes()
    }
}

impl Document {
    /// Overlay masks on the finished full-size picture, then finalscale while the
    /// composite is still on the GPU. The flag says whether that resize ran.
    fn gpu_overlay_composite(
        &mut self,
        gpu: Option<&mut lx_pipe::gpu::GpuPipe>,
        source: &ImageF32,
        layers: &[lx_semantic::masks::Layer],
        settings: &crate::export::Settings,
    ) -> Result<(ImageF32, bool), String> {
        let output = if crate::export::gpu_finalscale(settings.size) {
            Some(crate::export::output_roi(settings, source.w, source.h)?)
        } else {
            None
        };
        let run = |pipe: &mut lx_pipe::gpu::GpuPipe| crate::masks::gpu_export::apply(pipe, source, layers, output);
        let (image, resized) = match gpu {
            Some(pipe) => run(pipe),
            None => crate::export::with_export_pipe(run).and_then(|result| result),
        }?;
        if resized { self.gpu_cache.count_gpu_resize(); }
        let scaler = if resized { " finalscale=gpu" } else { "" };
        eprintln!("Native Export: backend=gpu masks{scaler} {}x{}", image.w, image.h);
        Ok((image, resized))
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

#[cfg(test)]
#[path = "ashift_tests.rs"]
mod ashift_tests;

#[cfg(test)]
#[path = "ca_tests.rs"]
mod ca_tests;

#[cfg(test)]
#[path = "effects_tests.rs"]
mod effects_tests;

#[cfg(test)]
#[path = "calibration_tests.rs"]
mod calibration_tests;
#[cfg(test)]
#[path = "noise_tests.rs"]
mod noise_tests;
#[cfg(test)]
#[path = "tone_curve_tests.rs"]
mod tone_curve_tests;

#[cfg(test)]
#[path = "pick_tests.rs"]
mod pick_tests;

#[cfg(test)]
mod zoom_tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../bench/work/corpus/d750.nef")
    }

    fn mixer_windows(gpu: bool) {
        use lx_semantic::mixer::{Band, MixerChannel, MixerId};
        let path = fixture();
        let before = lx_library::hash_file(&path).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let mut state = doc.baseline.clone();
        state.set_mixer(MixerId::new(Band::Blue, MixerChannel::Lum), -20.);
        state.set_mixer(MixerId::new(Band::Green, MixerChannel::Sat), 30.);
        let mut grade = lx_grade::GradeV1::default();
        grade.handles[1].radius = 0.2;
        state.set_live_grade(grade);
        doc.applier.apply_history(&mut doc.history, &state).unwrap();
        assert_eq!(raw_prefix::zoom_halo(&doc.source, &doc.history), Some(64));
        let mut pipe = gpu.then(|| lx_pipe::gpu::GpuPipe::with_core(
            lx_pipe::gpu::Core::headless_vulkan().unwrap()).unwrap());
        let display = Document::display_controls(&state);
        let full = if let Some(pipe) = &mut pipe {
            doc.gpu_cache.render_shared_display(pipe, &doc.source, &doc.history, None, display).unwrap()
        } else {
            doc.full(&state).unwrap().linear()
        };
        let mut hybrid = Hybrid::new();
        let lut = EncodeLut::new();
        for pos in [0., 0.5, 1.] {
            let view = DetailView { scale: 1., stage: [640., 480.], center: [pos; 2], loupe: None, zooming: false, live: false };
            let extent = [full.w, full.h];
            let (window, inner) = aligned_detail(view.visible(extent.map(|n| n as f32)), extent, 736, 112, false);
            let [x, y, w, h] = inner;
            let actual = if let Some(pipe) = &mut pipe {
                Arc::new(doc.gpu_cache.render_detail(pipe, &doc.source, &doc.history, window, inner, display).unwrap())
            } else {
                let (photo, region, _) = doc.develop_view(&mut hybrid, None, &state, view, &lut).unwrap();
                assert_eq!(region.unwrap().scaled, None);
                photo.linear()
            };
            assert_eq!((actual.w, actual.h), (w, h));
            let mut max = 0.0f32;
            for row in 0..h {
                let offset = ((y + row) * full.w + x) as usize * 4;
                let local = (row * w) as usize * 4;
                for i in 0..w as usize * 4 {
                    let d = (full.data[offset + i] - actual.data[local + i]).abs();
                    assert!(d.is_finite());
                    max = max.max(d);
                }
            }
            eprintln!("Mixer GPU={gpu} inner={inner:?} max abs={max:e}");
            assert!(max <= 1e-5);
        }
        assert_eq!(before, lx_library::hash_file(&path).unwrap());
    }

    #[test]
    fn mixer_window_cpu() {
        let _quiet = crate::heavy_test(); mixer_windows(false); }

    #[test]
    fn mixer_window_gpu() {
        let _quiet = crate::heavy_test(); mixer_windows(true); }

    #[test]
    fn texture_windows_match_full() {
        check_detail_windows("Texture", |state| state.set(lx_semantic::ControlId::Texture, 30.));
    }

    #[test]
    fn radial_windows_match_full() {
        check_detail_windows("Radial", |state| {
            use lx_semantic::masks::{Component, Layer, Source};
            let mut layer = Layer::new(1);
            layer.adjustments.exposure = 0.5;
            layer.components.push(Component::new(Source::Geometry {
                shape: lx_mask::Shape::Radial {
                    center: [0.5; 2], radius: [0.75, 0.6], angle: 0.2, feather: 0.7,
                },
            }));
            state.mask_layers.push(layer);
        });
    }

    fn check_detail_windows(label: &str, configure: impl Fn(&mut SemanticState)) {
        let _quiet = crate::heavy_test();
        let path = fixture();
        let before = lx_library::hash_file(&path).unwrap();
        for device in [false, true] {
            let mut doc = Document::open(&path).unwrap();
            let mut state = doc.baseline.clone();
            configure(&mut state);
            let mut gpu = device.then(|| native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap());
            let full = doc.develop_full(gpu.as_mut(), &state).unwrap().linear();
            let mut hybrid = Hybrid::new();
            let lut = EncodeLut::new();
            for pos in [0., 0.5, 1.] {
                let view = DetailView { scale: 1., stage: [720., 640.], center: [pos; 2], loupe: None, zooming: false, live: false };
                let (photo, region, _) = doc.develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut).unwrap();
                let region = region.expect("expected a detail window");
                assert_eq!(region.scaled, None);
                let x = (region.norm[0] * full.w as f32).round() as u32;
                let y = (region.norm[1] * full.h as f32).round() as u32;
                let actual = photo.linear();
                let mut max = 0.0f32;
                for (row, pixels) in actual.data.chunks_exact(actual.w as usize * 4).enumerate() {
                    let offset = ((y + row as u32) * full.w + x) as usize * 4;
                    for (a, b) in pixels.iter().zip(&full.data[offset..]) {
                        let d = (a - b).abs();
                        assert!(d.is_finite());
                        max = max.max(d);
                    }
                }
                eprintln!("{label} GPU={device} at {x},{y} max abs={max:e}");
                assert!(max <= 1e-5);
            }
        }
        assert_eq!(before, lx_library::hash_file(&path).unwrap());
    }

    #[test]
    fn zoom_mask_windows_cpu() { zoom_mask_windows(false); }

    #[test]
    fn zoom_mask_windows_gpu() { zoom_mask_windows(true); }

    fn zoom_mask_windows(device: bool) {
        let _quiet = crate::heavy_test();
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let mut gpu = device.then(|| native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap());
            let mut hybrid = Hybrid::new();
            let lut = EncodeLut::new();
            for name in ["ai", "path", "local-sharpen", "refine"] {
                let mut state = doc.baseline.clone();
                state.mask_layers = vec![crate::headless::zoom_mask(name).unwrap()];
                state.set(lx_semantic::ControlId::Exposure, 0.25);
                let full = doc.develop_full(gpu.as_mut(), &state).unwrap().linear();
                for center in [[0., 0.], [1., 0.], [0.5; 2], [0., 1.], [1., 1.], [0.2, 0.5], [0.5, 0.2], [0.8, 0.7]] {
                    let view = DetailView { scale: 1., stage: [720., 640.], center, loupe: None, zooming: false, live: false };
                    let mut prior = state.clone();
                    prior.set(lx_semantic::ControlId::Exposure, -0.25);
                    doc.develop_view(&mut hybrid, gpu.as_mut(), &prior, view, &lut).unwrap();
                    let (photo, region, _) = doc.develop_view(&mut hybrid, gpu.as_mut(), &state, view, &lut).unwrap();
                    let region = region.expect("expected window");
                    assert_eq!(region.scaled, None);
                    let x = (region.norm[0] * full.w as f32).round() as usize;
                    let y = (region.norm[1] * full.h as f32).round() as usize;
                    let actual = photo.linear();
                    assert!(actual.w < full.w && actual.h < full.h);
                    let mut max = 0f32;
                    for (row, pixels) in actual.data.chunks_exact(actual.w as usize * 4).enumerate() {
                        let offset = ((y + row) * full.w as usize + x) * 4;
                        for (a, b) in pixels.iter().zip(&full.data[offset..offset + pixels.len()]) {
                            assert!(a.is_finite() && b.is_finite());
                            if !device && name != "refine" { assert_eq!(a.to_bits(), b.to_bits(), "{name} {center:?} row {row}"); }
                            max = max.max((a - b).abs());
                        }
                    }
                    eprintln!("{name} {center:?} GPU={device} max={max:e}");
                    assert!(max <= 1e-5);
                }
            }
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    fn presence_fixtures() -> [std::path::PathBuf; 2] {
        [fixture(), Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../bench/work/fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF")]
    }

    fn compare_presence(expected: &ImageF32, actual: &ImageF32, label: &str) {
        assert_eq!((expected.w, expected.h, expected.channels), (actual.w, actual.h, actual.channels));
        assert_eq!(expected.data.len(), actual.data.len());
        let mut max = 0f32;
        for (a, b) in expected.data.iter().zip(&actual.data) {
            assert!(a.is_finite() && b.is_finite());
            max = max.max((a - b).abs());
        }
        eprintln!("{label} {}x{} max {max:e}", actual.w, actual.h);
        if max > 1e-5 {
            // The real-photo gate also accepts Delta E 2000 below 0.5.
            // Measure in continuous colour, before display quantization.
            use lx_chroma::colour::{linear_rec2020_to_xyz, xyz_to_cielab, D65};
            let lab = |p: &[f32]| xyz_to_cielab(linear_rec2020_to_xyz([p[0], p[1], p[2]]), D65);
            let mut de = 0f32;
            for (p, q) in expected.data.chunks_exact(4).zip(actual.data.chunks_exact(4)) {
                assert!((p[3] - q[3]).abs() <= 1e-5);
                if p[..3] != q[..3] {
                    let d = super::super::p837_export_gpu::delta_e_2000(lab(p), lab(q));
                    assert!(d.is_finite());
                    de = de.max(d);
                }
            }
            eprintln!("{label} max dE2000 {de:e}");
            assert!(de < 0.5, "{label} max {max:e}, dE2000 {de:e}");
        }
    }

    #[test]
    fn resident_presence_full_and_window() {
        let _quiet = crate::heavy_test();
        use lx_semantic::ControlId::{Clarity, Dehaze, Texture};
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let core = lx_pipe::gpu::Core::headless_vulkan().unwrap();
            for controls in [&[Clarity][..], &[Texture], &[Dehaze], &[Texture, Clarity, Dehaze]] {
                let mut state = doc.baseline.clone();
                for &control in controls { state.set(control, 30.); }
                let expected = {
                    let mut replay = lx_pipe::gpu::GpuPipe::with_core(core.clone()).unwrap();
                    let photo = doc.replay_presence_photo(Some(&mut replay), &state, None).unwrap().unwrap().0;
                    eprintln!("replay {controls:?} peak pool {}", replay.memory().peak_pool_bytes);
                    photo.linear()
                };
                doc.presence_preview = Default::default();
                let mut pipe = lx_pipe::gpu::GpuPipe::with_core(core.clone()).unwrap();
                pipe.set_memory_budget(3 << 30);
                doc.gpu_cache = Default::default();
                let history = Document::render_history(&doc.source, &doc.history, &state, false).unwrap();
                let display = Document::display_controls(&state);
                let actual = doc.gpu_cache.render_shared_display(&mut pipe, &doc.source, &history, None, display).unwrap();
                eprintln!("resident {controls:?} peak pool {}", pipe.memory().peak_pool_bytes);
                compare_presence(&expected, &actual, &format!("Full {controls:?}"));
                let (_, read) = doc.gpu_cache.resident_detail(&mut pipe, &doc.source, &history,
                    [0, 0, actual.w, actual.h], [151, 213, 640, 480], display).unwrap();
                let detail = read().unwrap();
                assert_eq!((detail.w, detail.h), (640, 480));
                for (i, row) in detail.data.chunks_exact(640 * 4).enumerate() {
                    let start = ((213 + i) * actual.w as usize + 151) * 4;
                    assert!(row == &actual.data[start..start + row.len()], "published row {i}");
                }
                if controls == [Dehaze] || controls == [Clarity] {
                    let (dx, dy) = (actual.w - 640, actual.h - 480);
                    let runs = pipe.native_haze_runs();
                    for (x, y) in [(0, 0), (dx, 0), (dx / 2, dy / 2), (0, dy), (dx, dy)] {
                        let (_, read) = doc.gpu_cache.resident_detail(&mut pipe, &doc.source, &history,
                            [0, 0, actual.w, actual.h], [x, y, 640, 480], display).unwrap();
                        let part = read().unwrap();
                        assert_eq!((part.w, part.h), (640, 480));
                        for (i, row) in part.data.chunks_exact(640 * 4).enumerate() {
                            let start = ((y as usize + i) * actual.w as usize + x as usize) * 4;
                            assert!(row == &actual.data[start..start + row.len()], "window {x},{y} row {i}");
                        }
                        assert!(pipe.native_haze_runs() <= runs + 1);
                        assert!(pipe.native_frame_size().unwrap().0 <= 768);
                    }
                    drop(pipe);
                    // A first request at a nonzero tile origin must work even
                    // before a complete Dehaze checkpoint exists.
                    let mut cold = lx_pipe::gpu::GpuPipe::with_core(core.clone()).unwrap();
                    let (x, y) = (dx / 2, dy / 2);
                    let (_, read) = raw_prefix::NativeGpuSourceCache::default().resident_detail(
                        &mut cold, &doc.source, &history, [0, 0, actual.w, actual.h],
                        [x, y, 640, 480], display).unwrap();
                    let part = read().unwrap();
                    for (i, row) in part.data.chunks_exact(640 * 4).enumerate() {
                        let start = ((y as usize + i) * actual.w as usize + x as usize) * 4;
                        assert!(row == &actual.data[start..start + row.len()], "cold window row {i}");
                    }
                }
            }
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    #[test]
    fn cpu_haze_checkpoint_matches_cold() {
        let _quiet = crate::heavy_test();
        use lx_semantic::ControlId::{Dehaze, Exposure, Contrast, Tint};
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let mut state = doc.baseline.clone();
            for (id, value) in [(Dehaze, 20.), (Dehaze, 30.), (Exposure, 0.2),
                (Exposure, 0.4), (Contrast, 12.), (Tint, 15.), (Dehaze, 45.), (Exposure, 0.5),
                (Exposure, 0.6), (Dehaze, 0.)] {
                state.set(id, value);
                let warm = doc.ungraded_shared(&state, Some((640, 480))).unwrap();
                let mut cold = Document::from_source(doc.source.clone()).unwrap();
                let fresh = cold.ungraded_shared(&state, Some((640, 480))).unwrap();
                assert!(warm.data == fresh.data, "{id:?} {value}");
            }
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    #[test]
    fn cpu_haze_and_texture_windows() {
        cpu_presence_windows(lx_semantic::ControlId::Dehaze);
        cpu_presence_windows(lx_semantic::ControlId::Texture);
    }

    #[test]
    fn cpu_clarity_publishes_exact_windows() {
        cpu_presence_windows(lx_semantic::ControlId::Clarity);
    }

    #[test]
    fn cpu_combined_presence_windows() {
        use lx_semantic::ControlId::{Clarity, Texture, Dehaze};
        check_presence_windows(&[Clarity, Texture, Dehaze]);
    }

    fn cpu_presence_windows(control: lx_semantic::ControlId) {
        check_presence_windows(&[control]);
    }

    #[test]
    fn cpu_mixer_and_presence_replay_changes() {
        use lx_semantic::ControlId::{Clarity, Exposure, Contrast, Texture, Dehaze, Tint};
        use lx_semantic::mixer::{Band, MixerChannel, MixerId};
        let _quiet = crate::heavy_test();
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let mut state = doc.baseline.clone();
            state.set_mixer(MixerId::new(Band::Blue, MixerChannel::Lum), -20.);
            for (id, value) in [(Exposure, 0.3), (Contrast, 12.), (Clarity, 30.),
                (Texture, 30.), (Dehaze, 30.), (Exposure, 0.5), (Tint, 15.),
                (Clarity, -20.), (Texture, 0.), (Clarity, 0.)] {
                state.set(id, value);
                let warm = doc.ungraded_shared(&state, Some((640, 480))).unwrap();
                let mut cold = Document::from_source(doc.source.clone()).unwrap();
                let fresh = cold.ungraded_shared(&state, Some((640, 480))).unwrap();
                assert!(warm.data == fresh.data, "{id:?} {value}");
            }
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    #[test]
    fn cpu_mixer_all_corners() {
        check_presence_windows(&[]);
    }

    fn check_presence_windows(controls: &[lx_semantic::ControlId]) {
        let _quiet = crate::heavy_test();
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let mut state = doc.baseline.clone();
            if controls.is_empty() {
                use lx_semantic::mixer::{Band, MixerChannel, MixerId};
                state.set_mixer(MixerId::new(Band::Blue, MixerChannel::Lum), -20.);
            }
            for &control in controls { state.set(control, 30.); }
            state.set(lx_semantic::ControlId::Exposure, 0.3);
            let full = doc.full(&state).unwrap().linear();
            doc = Document::from_source(doc.source.clone()).unwrap();
            let mut hybrid = Hybrid::new();
            hybrid.abandon_gpu("CPU Presence test");
            let lut = EncodeLut::new();
            for center in [[0.,0.], [1.,0.], [0.5,0.5], [0.,1.], [1.,1.]] {
                let view = DetailView { scale: 1., stage: [640., 480.], center, loupe: None, zooming: false, live: false };
                let (photo, region, _) = doc.develop_view(&mut hybrid, None, &state, view, &lut).unwrap();
                if controls.contains(&lx_semantic::ControlId::Clarity) {
                    // Pixel equality alone also passes a whole render followed by a crop.
                    let history = Document::render_history(&doc.source, &doc.history, &state, false).unwrap();
                    let stock = doc.detail_cache.cached_stock_shared(&history, None).unwrap().unwrap();
                    assert!(stock.w < full.w && stock.h < full.h, "whole Clarity output at {center:?}");
                }
                let norm = region.unwrap().norm;
                let x = (norm[0] * full.w as f32).round() as usize;
                let y = (norm[1] * full.h as f32).round() as usize;
                let part = photo.linear();
                assert!(part.w < full.w && part.h < full.h);
                for (i, row) in part.data.chunks_exact(part.w as usize * 4).enumerate() {
                    let start = ((y + i) * full.w as usize + x) * 4;
                    assert!(row == &full.data[start..start + row.len()], "{controls:?} {center:?} row {i}");
                }
            }
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    #[test]
    fn dehaze_display_checkpoint_matches_cold() {
        let _quiet = crate::heavy_test();
        use lx_semantic::ControlId::{Dehaze, Exposure, Contrast, Tint};
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let core = lx_pipe::gpu::Core::headless_vulkan().unwrap();
            let mut pipe = lx_pipe::gpu::GpuPipe::with_core(core.clone()).unwrap();
            let mut state = doc.baseline.clone();
            for (i, (id, value)) in [(Dehaze, 20.), (Dehaze, 30.), (Exposure, 0.2),
                (Exposure, 0.4), (Contrast, 12.), (Tint, 15.), (Dehaze, 45.), (Exposure, 0.5),
                (Exposure, 0.6), (Dehaze, 0.)]
                .into_iter().enumerate() {
                state.set(id, value);
                if i == 8 {
                    let mut geometry = state.geometry();
                    geometry.quarter_turns = 1;
                    state.set_geometry(geometry);
                }
                let history = Document::render_history(&doc.source, &doc.history, &state, false).unwrap();
                let display = Document::display_controls(&state);
                let fit = Some([512, 384]);
                doc.gpu_cache.render_resident_display(&mut pipe, &doc.source, &history, fit, false, display).unwrap();
                let actual = pipe.read_native_linear_rec2020().unwrap();
                let mut cold = lx_pipe::gpu::GpuPipe::with_core(core.clone()).unwrap();
                let expected = raw_prefix::NativeGpuSourceCache::default()
                    .render_shared_display(&mut cold, &doc.source, &history, fit, display).unwrap();
                compare_presence(&expected, &actual, &format!("checkpoint {id:?} {value}"));
                if i <= 4 {
                    assert_eq!(pipe.native_camera_renders(), 1);
                    assert_eq!(pipe.native_haze_runs(), (i as u64 + 1).min(3));
                }
                if i == 7 {
                    let mut cropped = state.clone();
                    let mut geometry = state.geometry();
                    geometry.crop = [0.1, 0.1, 0.8, 0.8];
                    cropped.set_geometry(geometry);
                    // The ambient model belongs to the cropped camera. Neither a warm
                    // nor a cold graph may keep the one of the whole photo.
                    let mut fresh = Document::open(&path).unwrap();
                    let expected = fresh.render(&cropped, Some((512, 384)), false).unwrap().linear();
                    let crop = Document::render_history(&doc.source, &fresh.history, &cropped, false).unwrap();
                    for (graph, name) in [(&mut pipe, "warm"), (&mut cold, "cold")] {
                        doc.gpu_cache.render_resident_display(graph, &doc.source, &crop,
                            fit, false, display).unwrap();
                        let actual = graph.read_native_linear_rec2020().unwrap();
                        compare_presence(&expected, &actual, &format!("cropped Dehaze {name}"));
                    }
                }
            }
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    #[test]
    #[ignore = "offscreen camera test with LX_CA_PHOTO"]
    fn mapped_presence_fit() {
        use lx_semantic::ControlId::{Clarity, Dehaze, Exposure, Texture};
        let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
        let before = lx_library::hash_file(&path).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let mut gpu = native_gpu::PreparedGpu::open(Default::default(), false, false).unwrap();
        let fit = Some((637, 451));
        for n in 0..8 {
            let mut state = doc.baseline.clone();
            let mut edit = state.geometry();
            edit.quarter_turns = n % 4;
            edit.mirror = n >= 4;
            edit.crop = [0.071, 0.119, 0.931, 0.887];
            state.set_geometry(edit);
            for controls in [&[Clarity][..], &[Texture], &[Dehaze], &[Texture, Clarity, Dehaze]] {
                let mut s = state.clone();
                for &control in controls { s.set(control, 30.); }
                for ev in [0.1, 0.4] {
                    s.set(Exposure, ev);
                    let expected = doc.render(&s, fit, false).unwrap().linear();
                    let actual = doc.vulkan_resident(&mut gpu, &s, fit).unwrap().expect("resident Fit").linear();
                    compare_presence(&expected, &actual, &format!("Fit {n} {controls:?} EV {ev}"));
                }
            }
        }
        assert_eq!(before, lx_library::hash_file(&path).unwrap());
    }

    #[test]
    fn resident_presence_fit() {
        let _quiet = crate::heavy_test();
        use lx_semantic::ControlId::{Clarity, Dehaze, Exposure, Texture};
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let core = lx_pipe::gpu::Core::headless_vulkan().unwrap();
            let mut oracle = lx_pipe::gpu::GpuPipe::with_core(core.clone()).unwrap();
            for controls in [&[Clarity][..], &[Texture], &[Dehaze], &[Texture, Clarity, Dehaze]] {
                let mut state = doc.baseline.clone();
                let mut pipe = lx_pipe::gpu::GpuPipe::with_core(core.clone()).unwrap();
                doc.gpu_cache = Default::default();
                for (ev, value) in [(0.1, 30.), (0.4, 30.), (0.4, 45.)] {
                    for &control in controls { state.set(control, value); }
                    state.set(Exposure, ev);
                    let expected = doc.replay_presence_photo(Some(&mut oracle), &state, Some((512, 384)))
                        .unwrap().unwrap().0.linear();
                    let history = Document::render_history(&doc.source, &doc.history, &state, false).unwrap();
                    let actual = doc.gpu_cache.render_shared_display(&mut pipe, &doc.source, &history,
                        Some([512, 384]), Document::display_controls(&state)).unwrap();
                    compare_presence(&expected, &actual, &format!("{controls:?} {value} EV {ev}"));
                    assert_eq!(doc.gpu_cache.camera_renders(), 1);
                }
            }
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    #[test]
    fn resident_presence_with_mask_and_mixer() {
        let _quiet = crate::heavy_test();
        use lx_semantic::masks::{Component, Layer, Source};
        use lx_semantic::mixer::{Band, MixerChannel, MixerId};
        for path in presence_fixtures() {
            let before = lx_library::hash_file(&path).unwrap();
            let mut doc = Document::open(&path).unwrap();
            let mut state = doc.baseline.clone();
            for id in lx_semantic::presence::IDS { state.set(id, 30.); }
            state.set_mixer(MixerId::new(Band::Green, MixerChannel::Sat), 30.);
            let mut layer = Layer::new(1);
            layer.adjustments.exposure = 0.5;
            layer.components.push(Component::new(Source::Geometry {
                shape: lx_mask::Shape::Radial {
                    center: [0.5; 2], radius: [0.75, 0.6], angle: 0.2, feather: 0.7,
                },
            }));
            state.mask_layers.push(layer);
            let mut pipe = lx_pipe::gpu::GpuPipe::with_core(lx_pipe::gpu::Core::headless_vulkan().unwrap()).unwrap();
            let fit = Some((803, 601));
            let expected = doc.replay_presence_photo(Some(&mut pipe), &state, fit).unwrap().unwrap().0.linear();
            let actual = doc.presence_photo(Some(&mut pipe), &state, fit).unwrap().unwrap().0.linear();
            assert_eq!(doc.gpu_cache.camera_renders(), 1);
            compare_presence(&expected, &actual, "Radial Exposure, Mixer and Presence");
            assert_eq!(before, lx_library::hash_file(&path).unwrap());
        }
    }

    #[test]
    fn presence_exposure_matches_cold_replay() {
        let _quiet = crate::heavy_test();
        use lx_semantic::ControlId::{Clarity, Dehaze, Exposure, Texture};
        let path = fixture();
        let before = lx_library::hash_file(&path).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let mut pipe = lx_pipe::gpu::GpuPipe::with_core(lx_pipe::gpu::Core::headless_vulkan().unwrap()).unwrap();
        for control in [Clarity, Texture, Dehaze] {
            let mut state = doc.baseline.clone();
            state.set(control, 30.);
            let mut render = |doc: &mut Document, ev| {
                state.set(Exposure, ev);
                let (photo, bytes) = doc.presence_photo(Some(&mut pipe), &state, Some((512, 384)))
                    .unwrap().unwrap();
                assert_ne!(bytes, 0);
                super::super::fnv(&photo.linear().data)
            };
            let old = render(&mut doc, 0.1);
            let warm = render(&mut doc, 0.4);
            assert_ne!(old, warm);
            doc.presence_preview = Default::default();
            assert_eq!(warm, render(&mut doc, 0.4));
        }
        assert_eq!(before, lx_library::hash_file(&path).unwrap());
    }

    #[test]
    fn zoom_mixer_exposure_reuses_fit_and_window_cameras() {
        let _quiet = crate::heavy_test();
        use lx_semantic::mixer::{Band, MixerChannel, MixerId};
        let path = fixture();
        let before = lx_library::hash_file(&path).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let mut state = doc.baseline.clone();
        state.set_mixer(MixerId::new(Band::Blue, MixerChannel::Lum), -20.);
        let mut pipe = lx_pipe::gpu::GpuPipe::with_core(lx_pipe::gpu::Core::headless_vulkan().unwrap()).unwrap();
        let view = DetailView { scale: 1., stage: [640., 480.], center: [0.5; 2], loupe: None, zooming: false, live: false };
        let mut hybrid = Hybrid::new();
        let lut = EncodeLut::new();
        let mut previous = None;
        for ev in [0.1, 0.4] {
            state.set(lx_semantic::ControlId::Exposure, ev);
            doc.render(&state, Some((960, 640)), false).unwrap();
            let (photo, _, _) = doc.develop_view(&mut hybrid, None, &state, view, &lut).unwrap();
            let hash = super::super::fnv(&photo.linear().data);
            assert_ne!(previous, Some(hash));
            previous = Some(hash);
            assert_eq!((doc.stock_cache.demosaic_renders, doc.detail_cache.demosaic_renders), (1, 1));
            let display = Document::display_controls(&state);
            doc.gpu_cache.render_resident_display(&mut pipe, &doc.source, &doc.history,
                Some([960, 640]), false, display).unwrap();
            pipe.swap_detail_camera();
            doc.gpu_cache.render_window(&mut pipe, &doc.source, &doc.history,
                [1472, 736, 1024, 768], display).unwrap();
            pipe.swap_detail_camera();
            assert_eq!(pipe.native_camera_renders(), 2);
        }
        assert_eq!(before, lx_library::hash_file(&path).unwrap());
    }

    #[test]
    fn scaled_zoom_matches_fit_and_keeps_both_camera_planes() {
        let _quiet = crate::heavy_test();
        let path = fixture();
        let before = lx_library::hash_file(&path).unwrap();
        let mut doc = Document::open(&path).unwrap();
        let mut state = doc.baseline.clone();
        let mut hybrid = Hybrid::new();
        hybrid.abandon_gpu("CPU parity test");
        let lut = EncodeLut::new();
        let view = DetailView { scale: 0.25, stage: [1280., 800.], center: [0.5; 2], loupe: None, zooming: false, live: false };
        let mut reference = Document::from_source(doc.source.clone()).unwrap();
        for ev in [0.1, 0.4] {
            state.set(lx_semantic::ControlId::Exposure, ev);
            doc.render(&state, Some((1024, 768)), false).unwrap();
            let (photo, region, _) = doc.develop_view(&mut hybrid, None, &state, view, &lut).unwrap();
            let region = region.unwrap();
            let [w, h] = region.scaled.unwrap();
            assert_eq!(Some([w, h]), view.bounds(region.extent));
            let expected = reference.render(&state, Some((w, h)), false).unwrap().linear();
            assert_eq!((photo.w, photo.h), (expected.w, expected.h));
            assert!(photo.linear().data.iter().zip(&expected.data).all(|(a, b)| a.to_bits() == b.to_bits()));
            assert_eq!((doc.stock_cache.demosaic_renders, doc.detail_cache.demosaic_renders), (1, 1));
        }
        assert_eq!(before, lx_library::hash_file(&path).unwrap());
    }
}

#[test]
fn wide_pane_sharpens_at_the_photo_scale() {
    let pane = (2400, 1000);
    let full = (6000, 4000);
    let photo = (1500, 1000);
    let display = Document::display_controls(&SemanticState::default());
    assert_eq!(display.scale, raw_prefix::NativeGpuDisplay::PHOTO_SCALE);
    let scale = raw_prefix::NativeGpuDisplay::photo_scale;
    assert_eq!(scale(photo, full), 0.25);
    assert_ne!(scale(photo, full), scale(pane, full));
    assert_eq!(scale((1000, 1500), full), 0.25);
    assert_eq!(scale(full, full), 1.0);
}

// Keep the true CFA, RCD and 32-pixel early-stop phases. At each
// internal edge protect a complete capture block plus its four taps
// and the upstream demosaic reach (10 for Bayer, 22 for dual X-Trans).
fn aligned_detail(visible: [f32; 4], full: [u32; 2], grid: u32, halo: u32, loupe: bool)
    -> ([u32; 4], [u32; 4])
{
    let mut work = [0; 4];
    let mut inner = [0; 4];
    for axis in 0..2 {
        let n = full[axis];
        let low = (visible[axis] * n as f32).floor().max(0.) as u32;
        let high = ((visible[axis] + visible[axis + 2]) * n as f32).ceil() as u32;
        let pad = if loupe { (high - low).div_ceil(4) } else { (high - low).div_ceil(12) };
        let origin = low.saturating_sub(halo + 2) / grid * grid;
        let start = low.saturating_sub(pad).max(if origin == 0 { 0 } else { origin + halo });
        let end = (high + pad).min(n);
        let mut limit = (end + halo).min(n);
        if grid == 736 {
            // Finish the last RCD tile used by a published capture block.
            limit = ((end + 36 + halo.saturating_sub(48)).saturating_sub(10).div_ceil(92) * 92 + 20).min(n);
        }
        work[axis] = origin;
        work[axis + 2] = limit - origin;
        inner[axis] = start;
        inner[axis + 2] = end - start;
    }
    (work, inner)
}

fn detail_rects(visible: [f32; 4], full: [u32; 2]) -> ([u32; 4], [u32; 4]) {
    // Align the processing origin to both RCD (92) and Richardson-Lucy
    // early-stop blocks (32). Keep a complete RCD tile plus one capture
    // block outside the reusable pan margin. Real sensor edges stay put.
    const GRID: u32 = 736;
    const HALO: u32 = 112 + 32;
    let mut window = [0; 4];
    let mut inner = [0; 4];
    for axis in 0..2 {
        let n = full[axis];
        let pad = visible[axis + 2] * DETAIL_MARGIN;
        let start = ((visible[axis] - pad) * n as f32).floor().max(0.0) as u32;
        let end = (((visible[axis] + visible[axis + 2] + pad) * n as f32).ceil() as u32).min(n);
        let origin = start.saturating_sub(HALO) / GRID * GRID;
        inner[axis] = start;
        inner[axis + 2] = end - start;
        window[axis] = origin;
        window[axis + 2] = (end + HALO).min(n) - origin;
    }
    (window, inner)
}

#[test]
fn detail_margin_keeps_both_tile_phases_and_sensor_edges() {
    for xy in [0.0, 0.42, 0.9] {
        let (work, inner) = detail_rects([xy, xy, 0.1, 0.1], [8288, 5520]);
        for (axis, extent) in [8288, 5520].into_iter().enumerate() {
            assert_eq!(work[axis] % 92, 0);
            assert_eq!(work[axis] % 32, 0);
            assert!(work[axis] == 0 || work[axis] + 144 <= inner[axis]);
            let end = work[axis] + work[axis + 2];
            assert!(end == extent || end >= inner[axis] + inner[axis + 2] + 144);
        }
    }
}

#[test]
fn published_detail_stays_inside_sensor_context() {
    let extent = [6048, 4024];
    for (grid, halo) in [(736, 48), (96, 64)] {
        for loupe in [false, true] {
            for offset in 0..=90 {
                let pos = offset as f32 / 100.0;
                let (work, inner) = aligned_detail([pos, pos, 0.1, 0.1], extent, grid, halo, loupe);
                for axis in 0..2 {
                    let end = work[axis] + work[axis + 2];
                    let published = inner[axis] + inner[axis + 2];
                    assert_eq!(work[axis] % grid, 0);
                    assert!(work[axis] == 0 || inner[axis] >= work[axis] + halo);
                    assert!(end == extent[axis] || end >= published + if grid == 736 { 46 } else { halo });
                    assert!(inner[axis] <= (pos * extent[axis] as f32).floor() as u32);
                    assert!(published >= ((pos + 0.1) * extent[axis] as f32).ceil() as u32);
                }
            }
        }
    }
}

#[cfg(test)]
#[path="repair_output_tests.rs"]
mod repair_output_tests;
