//! Pixelpipe cache keyed like darktable: a stage survives edits that act later.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use lx_core::ImageF32;
use lx_history::History;
use lx_op_demosaic_rcd::Roi;
use lx_op_highlights::opposed::OpposedCache;

use super::hash::{cache_hash, through_camera, through_crop};
use super::{CameraRgb, FrameDimensions, RawPrefix};

/// One retained CPU pixelpipe checkpoint. Pixels are shared so a cache hit
/// does not copy the frame before the next stage reads it.
#[derive(Clone)]
pub struct StageFrame {
    pub hash: u64,
    pub pixels: Arc<Vec<f32>>,
    pub w: u32,
    pub h: u32,
    pub in_lab: bool,
    pub roi: Roi,
}

/// Retained native Fit intermediates for one decoded source.
#[derive(Default)]
pub struct StockCache {
    pub(super) repairs: Option<Box<super::retouch::Store>>,
    // Full-resolution source scoring must not displace the Fit tiles.
    pub(super) repair_search: Option<Box<super::retouch::Store>>,
    pub(super) capture: Option<lx_op_finalscale::Roi>,
    pub(super) fringes: super::cacorrect::Fringes,
    pub(super) structure: Option<(u64, Arc<lx_gc_structure::Guidance>)>,
    pub(super) glow_analysis: Option<Box<StockCache>>,
    pub(super) glow: Option<(u64,Arc<Vec<f32>>,[usize;3])>,
    source_id: u64,
    raw: Option<(u64, Arc<RawPrefix>)>,
    camera: Option<(u64, Arc<CameraRgb>)>,
    // Alternate camera key checked only after backward ROI planning.
    pub(super) prewarp: Option<u64>,
    // On a pan discard all destination checkpoints. Only the verified
    // source plane can be carried across the change in window coordinates.
    carried: Option<Arc<CameraRgb>>,
    pub(super) warp_spare: Vec<f32>,
    pub(super) warped: Option<(u64, CameraRgb)>,
    // Bound to the camera entry. Only a preview can resume from this stage.
    pub(super) denoised: Option<([u8; 2], CameraRgb)>,
    // A repeated setting replaces camera RGB. A changing strength keeps RGB
    // and only the small ambient estimate computed from it.
    pub(super) haze_candidate: Option<u64>,
    pub(super) haze: Option<(u64, CameraRgb)>,
    pub(super) ambient: Option<(usize, bool, lx_op_hazeremoval::Ambient)>,
    pub(super) texture: lx_op_atrous::LightnessScratch,
    // Lab and RGB before a windowed collapse. Released at the end of a drag.
    pub(super) clarity_spare: Vec<Vec<f32>>,
    pub(super) after_clarity: Option<[u32; 4]>,
    pub(super) noise_work: lx_op_denoiseprofile::WaveletWork,
    pub(super) noise_stats: Option<lx_op_denoiseprofile::Statistics>,
    pub(super) after_haze: Option<[u32; 4]>,
    // One unscaled Bayer checkpoint, shared with the Fit resampler.
    pub(super) sensor: Option<(u64, CameraRgb)>,
    pub(super) instrument_fit: bool,
    // Whole-sensor highlight colour, which every detail window needs.
    opposed: Option<(u64, usize, OpposedCache)>,
    pub(super) window: Option<[u32; 4]>,
    pub(super) retain_detail: bool,
    colorin: Option<StageFrame>,
    stages: HashMap<u64, StageFrame>,
    stock: Option<(u64, Arc<ImageF32>)>,
    /// Mixer work shared by the steps of one Mixer drag, and the picture it
    /// belongs to. A weak reference keeps that picture's address from being
    /// given to another one, without keeping its pixels.
    mixer: (Weak<Vec<f32>>, Option<lx_op_colorequal::Kept>),
    mixer_work: lx_op_colorequal::Work,
    pub(super) near_mixer: crate::near_mixer::Kept,
    dimensions: Option<FrameDimensions>,
    // A picture the window has finished with, for the next one to overwrite.
    recycled: Vec<f32>,
    pub raw_renders: u64,
    pub demosaic_renders: u64,
    pub prefix_renders: u64,
    pub suffix_renders: u64,
}

impl StockCache {
    pub(super) fn bind_source(&mut self, source_id: u64) {
        if self.source_id != source_id {
            *self = Self { source_id, window: self.window, after_haze: self.after_haze, after_clarity: self.after_clarity, retain_detail: self.retain_detail, ..Default::default() };
        }
    }

    /// Independent instrument render. Only this cache can resample the
    /// main Fit's sensor even if the two Fit sizes round the border differently.
    pub fn instrument_cache(&self) -> Box<Self> {
        let mut cache = Box::<Self>::default();
        cache.prepare_detail(self, None);
        cache.instrument_fit = true;
        cache
    }

    /// Detail and Fit share the immutable sensor prefix. Stage hashes for
    /// unscaled frames omit the origin, so changing windows resets all stages.
    pub fn prepare_detail(&mut self, fit: &Self, rect: Option<[u32; 4]>) {
        if self.window != rect || (fit.source_id != 0 && self.source_id != fit.source_id) {
            let mut next = Self { source_id: fit.source_id, window: rect, ..Default::default() };
            if self.prewarp.is_some() && self.window.is_some() && rect.is_some()
                && (fit.source_id == 0 || self.source_id == fit.source_id) {
                next.source_id=self.source_id;
                next.prewarp=self.prewarp;
                next.warp_spare=self.warped.take().and_then(|(_,f)|Arc::into_inner(f.pixels)).unwrap_or_default();
                next.recycled=self.stock.take().and_then(|(_,f)|Arc::into_inner(f)).map(|f|f.data).unwrap_or_default();
                next.carried=self.camera.take().map(|(_,frame)|frame).or_else(||self.carried.take());
            }
            if next.source_id==self.source_id {
                next.repairs=self.repairs.take();
                next.structure=self.structure.take();
                next.glow=self.glow.take();
                next.glow_analysis=self.glow_analysis.take();
            }
            *self=next;
        }
        self.retain_detail = true;
        if rect.is_some() { self.set_haze_window(None); }
        self.raw = fit.raw.clone();
        self.opposed = fit.opposed.clone();
        self.sensor = fit.sensor.clone();
    }

    /// Clarity keeps the full camera and pyramid. Only the final stock
    /// picture depends on the expansion rectangle.
    pub fn set_clarity_window(&mut self, rect: Option<[u32; 4]>) {
        if self.after_clarity != rect {
            self.clear_stock();
            self.after_clarity = rect;
            if rect.is_none() { self.clarity_spare.clear(); }
        }
    }

    pub(super) fn capture_cache(&self, roi: lx_op_finalscale::Roi) -> Self {
        Self { source_id:self.source_id, raw:self.raw.clone(), opposed:self.opposed.clone(),
            sensor:self.sensor.clone(), capture:Some(roi), retain_detail:true, ..Default::default() }
    }
    pub(super) fn keep_prefix(&mut self, other:Self) {
        self.raw=other.raw;
        self.opposed=other.opposed;
    }
    pub fn holds_noise_work(&self) -> bool { self.noise_work.retained() }

    /// Crop only after the whole-image ambient estimate and guided filter.
    pub fn set_haze_window(&mut self, rect: Option<[u32; 4]>) {
        if self.after_haze != rect {
            self.clear_stock();
            self.after_haze = rect;
        }
    }

    pub(super) fn promote_haze(&mut self, key: u64, camera: CameraRgb) {
        self.denoised = None;
        self.noise_work = Default::default();
        self.noise_stats = None;
        self.camera = None;
        self.ambient = None;
        self.haze = Some((key, camera));
    }

    /// Do not pin a second full sensor after a scaled render.
    pub fn finish_detail(&mut self) {
        self.sensor = None;
        self.raw = None;
        self.opposed = None;
    }

    /// Isolate window-specific checkpoints from the interactive Fit cache.
    pub fn render_window(
        &self, source: &super::RawSource, history: &History, rect: [u32; 4],
    ) -> Result<Arc<ImageF32>, String> {
        let mut local = Self {
            source_id: self.source_id,
            raw: self.raw.clone(), sensor: self.sensor.clone(), window: Some(rect), structure: self.structure.clone(),
            opposed: self.opposed.clone(),
            ..Default::default()
        };
        super::render_stock_cached_shared(&mut local, source, history, None)
    }

    /// Lend the next render the memory of a retired picture. Its contents do
    /// not matter. Returns the buffer when one is already waiting.
    pub fn recycle(&mut self, pixels: Vec<f32>) -> Option<Vec<f32>> {
        if !self.recycled.is_empty() { return Some(pixels); }
        self.recycled = pixels;
        None
    }

    /// Free a lent buffer that no render has used.
    pub fn release_recycled(&mut self) {
        self.recycled = Vec::new();
        self.warp_spare=Vec::new();
        self.noise_work = Default::default();
        self.clarity_spare.clear();
        self.texture = Default::default();
        self.mixer_work = Default::default();
        self.near_mixer = Default::default();
        self.drop_mixer();
    }

    /// Highlight colour of this source under the RAW settings in `key`. The
    /// reduction order, hence the last bits, also depends on `workers`.
    pub(super) fn opposed(&self, key: u64, workers: usize) -> OpposedCache {
        match &self.opposed {
            Some((k, n, kept)) if (*k, *n) == (key, workers) => kept.clone(),
            _ => OpposedCache::cold(),
        }
    }

    pub(super) fn store_opposed(&mut self, key: u64, workers: usize, kept: OpposedCache) {
        self.opposed = Some((key, workers, kept));
    }

    pub(super) fn sensor_window(&self, key: u64, roi: Roi, full: [u32; 2]) -> Option<CameraRgb> {
        let (stored, sensor) = self.sensor.as_ref()?;
        let src = sensor.roi;
        if *stored != key || src.x != 0 || src.y != 0 || roi.scale != 1.0
            || roi.x < 0 || roi.y < 0 || roi.width <= 0 || roi.height <= 0
        {
            return None;
        }
        // Fit can truncate the last rows/columns. The partial edge tiles
        // then have a different neighbourhood from a full-size replay.
        for (end, limit, extent) in [(roi.x + roi.width, src.width, full[0]),
                                     (roi.y + roi.height, src.height, full[1])] {
            if end > limit || (limit != i64::from(extent) && end + 112 > limit) {
                return None;
            }
        }
        if src == roi { return Some(sensor.clone()); }
        let mut pixels = vec![0.0; roi.samples() * 4];
        let stride = roi.width as usize * 4;
        lx_par::par_bands_mut(&mut pixels, stride, 4, |y0, band| {
            for (y, row) in band.chunks_exact_mut(stride).enumerate() {
                let at = ((roi.y as usize + y0 + y) * src.width as usize + roi.x as usize) * 4;
                row.copy_from_slice(&sensor.pixels[at..at + stride]);
            }
        });
        Some(CameraRgb { roi, pixels: Arc::new(pixels), processed_maximum: sensor.processed_maximum, lens_done: false })
    }

    pub(super) fn clear_stock(&mut self) {
        self.stock = None;
    }

    pub fn cached_stock(
        &self,
        history: &History,
        fit: Option<[u32; 2]>,
    ) -> Result<Option<ImageF32>, String> {
        Ok(self.cached_stock_shared(history, fit)?.map(|image| image.as_ref().clone()))
    }

    pub fn cached_stock_shared(
        &self,
        history: &History,
        fit: Option<[u32; 2]>,
    ) -> Result<Option<Arc<ImageF32>>, String> {
        let key = stock_key(history, fit)?;
        Ok(self
            .stock
            .as_ref()
            .filter(|(cached, _)| *cached == key)
            .map(|(_, image)| Arc::clone(image)))
    }

    pub fn cached_raw(&self, history: &History) -> Result<Option<RawPrefix>, String> {
        Ok(self.cached_raw_shared(history)?.map(|frame| frame.as_ref().clone()))
    }

    pub fn cached_raw_shared(&self, history: &History) -> Result<Option<Arc<RawPrefix>>, String> {
        let key = raw_key(history)?;
        Ok(self
            .raw
            .as_ref()
            .filter(|(cached, _)| *cached == key)
            .map(|(_, frame)| Arc::clone(frame)))
    }

    // A miss replaces this camera. Hand the allocation back before blending
    // so the old checkpoint does not force a fresh plane on each amount step.
    pub(super) fn recycle_ai_camera(&mut self, ai: &lx_history::AiCamera) {
        if let Some((_, image)) = self.camera.take()
            && let Some(image) = Arc::into_inner(image)
            && image.pixels.len() <= 40_000_000 {
            let slot = usize::from(image.roi.scale == 1.);
            *ai.pair.blends[slot].lock().unwrap_or_else(|e| e.into_inner()) = Some(image.pixels);
        }
    }

    pub(super) fn prior_input(&self) -> Option<lx_op_finalscale::Roi> {
        self.prewarp?;
        let r=self.camera.as_ref().map(|(_,f)|f).or(self.carried.as_ref())?.roi;
        Some(lx_op_finalscale::Roi::new(r.x as i32,r.y as i32,r.width as i32,r.height as i32,r.scale))
    }

    pub(super) fn before_warp(&self, key:u64, roi:Roi) -> Option<Arc<CameraRgb>> {
        let frame = self.camera.as_ref().map(|(_,f)|f).or(self.carried.as_ref())?;
        (self.prewarp == Some(key) && frame.roi == roi).then(|| frame.clone())
    }

    pub fn cached_camera(
        &self,
        history: &History,
        fit: Option<[u32; 2]>,
    ) -> Result<Option<Arc<CameraRgb>>, String> {
        let key = camera_key(history, fit)?;
        Ok(self
            .camera
            .as_ref()
            .filter(|(cached, _)| *cached == key)
            .map(|(_, frame)| frame.clone()))
    }

    pub(super) fn cached_dimensions(&self) -> Option<FrameDimensions> {
        self.dimensions
    }

    pub fn cached_colorin(
        &self,
        history: &History,
        fit: Option<[u32; 2]>,
    ) -> Result<Option<StageFrame>, String> {
        let key = colorin_key(history, fit)?;
        Ok(self.colorin.as_ref().filter(|frame| frame.hash == key).cloned())
    }

    pub fn cached_stage(&self, hash: u64) -> Option<StageFrame> {
        self.stages.get(&hash).cloned()
    }

    pub fn store_raw(&mut self, history: &History, frame: RawPrefix) -> Result<(), String> {
        self.store_raw_shared(history, Arc::new(frame))
    }

    pub fn store_raw_shared(&mut self, history: &History, frame: Arc<RawPrefix>) -> Result<(), String> {
        self.raw = Some((raw_key(history)?, frame));
        self.raw_renders += 1;
        self.haze = None;
        self.ambient = None;
        self.haze_candidate = None;
        self.denoised = None;
        self.noise_work = Default::default();
        self.noise_stats = None;
        self.camera = None;
        self.sensor = None;
        self.dimensions = None;
        self.colorin = None;
        self.stages.clear();
        self.stock = None;
        self.drop_mixer();
        Ok(())
    }

    pub fn store_camera(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        frame: CameraRgb,
    ) -> Result<(), String> {
        self.haze = None;
        self.ambient = None;
        self.haze_candidate = None;
        self.denoised = None;
        self.noise_work = Default::default();
        self.noise_stats = None;
        self.carried = None;
        self.prewarp = None;
        self.warped = None;
        self.camera = Some((camera_key(history, fit)?, Arc::new(frame)));
        self.demosaic_renders += 1;
        self.colorin = None;
        self.stages.clear();
        self.stock = None;
        self.drop_mixer();
        Ok(())
    }

    pub(super) fn store_dimensions(&mut self, dimensions: FrameDimensions) {
        self.dimensions = Some(dimensions);
    }

    pub fn store_colorin(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        image: ImageF32,
        in_lab: bool,
        roi: Roi,
    ) -> Result<(), String> {
        self.store_colorin_shared(history, fit, Arc::new(image.data), image.w, image.h, in_lab, roi)
    }

    pub fn store_colorin_shared(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        pixels: Arc<Vec<f32>>,
        w: u32,
        h: u32,
        in_lab: bool,
        roi: Roi,
    ) -> Result<(), String> {
        self.colorin = Some(StageFrame {
            hash: colorin_key(history, fit)?,
            pixels,
            w,
            h,
            in_lab,
            roi,
        });
        self.stages.clear();
        self.stock = None;
        self.drop_mixer();
        Ok(())
    }

    /// The coming checkpoints all start from the retained camera picture.
    pub(super) fn restart_from_camera(&mut self) {
        self.colorin = None;
        self.stages.clear();
        self.stock = None;
        self.drop_mixer();
    }

    /// The kept Mixer work for `input`, empty if it was made from another picture.
    pub(super) fn mixer_kept(&mut self, input: &Arc<Vec<f32>>)
        -> (&mut Option<lx_op_colorequal::Kept>, &mut lx_op_colorequal::Work)
    {
        let input = Arc::downgrade(input);
        if !self.mixer.0.ptr_eq(&input) {
            self.mixer = (input, None);
        }
        (&mut self.mixer.1, &mut self.mixer_work)
    }

    /// Working memory for a Mixer step that shares nothing with the next one.
    pub(super) fn mixer_work(&mut self) -> &mut lx_op_colorequal::Work {
        self.drop_mixer();
        &mut self.mixer_work
    }

    pub(super) fn drop_mixer(&mut self) {
        self.mixer = Default::default();
    }

    pub(super) fn retire_colorin(&mut self, spare: &mut Vec<Vec<f32>>) {
        if let Some(frame) = self.colorin.take()
            && let Ok(pixels) = Arc::try_unwrap(frame.pixels)
        {
            spare.push(pixels);
        }
    }

    pub(super) fn retain_stages(&mut self, current: &[u64]) -> Vec<Vec<f32>> {
        // Reuse only retired, exclusively owned storage within this render.
        // Never zero or overwrite a checkpoint that another view still holds.
        let mut spare = Vec::new();
        spare.append(&mut self.clarity_spare);
        // Called only after the complete-image lookup missed.
        if let Some((_, image)) = self.stock.take()
            && let Ok(image) = Arc::try_unwrap(image)
        {
            spare.push(image.data);
        }
        for (_, frame) in self.stages.extract_if(|hash, _| !current.contains(hash)) {
            if spare.len() < 3 && let Ok(pixels) = Arc::try_unwrap(frame.pixels) {
                spare.push(pixels);
            }
        }
        if !self.recycled.is_empty() { spare.push(std::mem::take(&mut self.recycled)); }
        spare
    }

    pub fn store_stage(&mut self, hash: u64, image: ImageF32, in_lab: bool, roi: Roi) {
        self.store_stage_shared(hash, Arc::new(image.data), image.w, image.h, in_lab, roi);
    }

    pub fn store_stage_shared(&mut self, hash: u64, pixels: Arc<Vec<f32>>, w: u32, h: u32, in_lab: bool, roi: Roi) {
        self.stages.insert(hash, StageFrame {
            hash,
            pixels,
            w,
            h,
            in_lab,
            roi,
        });
        self.suffix_renders += 1;
        self.stock = None;
    }

    pub fn store_stock(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        image: ImageF32,
    ) -> Result<(), String> {
        self.store_stock_shared(history, fit, Arc::new(image))
    }

    pub fn store_stock_shared(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        image: Arc<ImageF32>,
    ) -> Result<(), String> {
        self.stock = Some((stock_key(history, fit)?, image));
        self.prefix_renders += 1;
        Ok(())
    }
}

fn raw_key(history: &History) -> Result<u64, String> {
    cache_hash(history, None, |name| matches!(name, "rawprepare" | "temperature"))
}

fn camera_key(history: &History, fit: Option<[u32; 2]>) -> Result<u64, String> {
    // Camera RGB is before crop, but the demosaic ROI follows the crop. A Zoom
    // region can request the same output Fit size as the canvas while needing a
    // different camera window, so crop belongs in this key. Exposure does not.
    // The global wavelets run after this checkpoint. When active they also
    // prevent lens correction from being folded into demosaic.
    if history.profiled_noise.is_some() {
        return cache_hash(history, fit, |name| (through_camera(name) && name != "denoiseprofile") || name == "crop")
            .map(|key| super::hash::mix_bytes(key, b"before global noise"));
    }
    cache_hash(history, fit, |name| through_camera(name) || name == "crop")
}

fn colorin_key(history: &History, fit: Option<[u32; 2]>) -> Result<u64, String> {
    // V50Jpeg also runs its RGB prelude after colorin. Include that
    // fixed dependency set as well as every ordered predecessor for RAW.
    let input = lx_history::Instance::base("colorin");
    let upstream = super::hash::through_stage(history, &input);
    cache_hash(history, fit, |name| through_crop(name) || upstream(name) || name == "colorin")
}

fn stock_key(history: &History, fit: Option<[u32; 2]>) -> Result<u64, String> {
    cache_hash(history, fit, |_| true)
}

/// A render borrows one immutable history. Build all stage keys on first use
/// and discard them with this render. Duplicate operation names use the
/// original name-based inclusion rule, including later instances.
pub(super) fn render_keys(history: &History, fit: Option<[u32; 2]>)
    -> impl Fn(&lx_history::Instance) -> Result<u64, String> + '_
{
    use super::hash::{mix_bytes, mix_u64, piece_hash};
    let order = history.order().entries();
    let keys = std::cell::OnceCell::new();
    move |last| {
        let table = keys.get_or_init(|| {
            let mut names = std::collections::HashSet::with_capacity(order.len());
            let mut hash = cache_hash(history, None, |_| false).ok()?;
            let mut table = Vec::with_capacity(order.len());
            for instance in order {
                if !names.insert(instance.operation.as_str()) { return None; }
                hash = mix_u64(hash, piece_hash(history, instance, &history.render_effective(instance).ok()?));
                let mut key = hash;
                if let Some([w, h]) = fit {
                    key = mix_u64(mix_u64(key, u64::from(w)), u64::from(h));
                }
                key = mix_bytes(key, instance.operation.as_bytes());
                table.push(mix_u64(key, instance.priority as u32 as u64));
            }
            Some(table)
        });
        if let Some(table) = table {
            if let Some(i) = order.iter().position(|id| id == last) { return Ok(table[i]); }
        }
        stage_hash(history, fit, last)
    }
}

pub(super) fn stage_hash(
    history: &History,
    fit: Option<[u32; 2]>,
    last: &lx_history::Instance,
) -> Result<u64, String> {
    // Duplicate instances share an operation name but produce distinct pixels.
    let prefix = cache_hash(history, fit, super::hash::through_stage(history, last))?;
    let prefix = super::hash::mix_bytes(prefix, last.operation.as_bytes());
    Ok(super::hash::mix_u64(prefix, last.priority as u32 as u64))
}

#[test]
fn retiring_checkpoints_releases_only_obsolete_frames() {
    let mut cache = StockCache::default();
    let pixels = Arc::new(vec![0.0; 4]);
    for hash in 0..64 {
        cache.store_stage_shared(hash, pixels.clone(), 1, 1, false, Roi::new(0, 0, 1, 1));
    }
    let shown = cache.cached_stage(1).unwrap();
    cache.retain_stages(&[0, 63]);
    assert_eq!(cache.stages.len(), 2);
    assert!(cache.cached_stage(1).is_none());
    assert!(Arc::ptr_eq(&shown.pixels, &pixels));
    assert_eq!(Arc::strong_count(&pixels), 4);
}

#[test]
fn retired_buffers_exclude_shared_and_current_frames() {
    let mut cache = StockCache::default();
    for hash in 1..=3 {
        cache.store_stage_shared(hash, Arc::new(vec![hash as f32; 4]), 1, 1, false, Roi::new(0, 0, 1, 1));
    }
    let held = cache.cached_stage(2).unwrap();
    let mut spare = cache.retain_stages(&[3]);
    assert_eq!(spare, vec![vec![1.0; 4]]);
    spare[0].fill(9.0);
    assert_eq!(*held.pixels, vec![2.0; 4]);
    assert_eq!(*cache.cached_stage(3).unwrap().pixels, vec![3.0; 4]);
}

#[test]
fn a_lent_picture_waits_for_one_render() {
    let mut cache = StockCache::default();
    assert!(cache.recycle(vec![1.0; 4]).is_none());
    assert_eq!(cache.recycle(vec![2.0; 4]), Some(vec![2.0; 4]));
    assert_eq!(cache.retain_stages(&[]), vec![vec![1.0; 4]]);
    assert!(cache.retain_stages(&[]).is_empty());
    assert!(cache.recycle(vec![3.0; 4]).is_none());
    cache.release_recycled();
    assert!(cache.retain_stages(&[]).is_empty());
}

#[test]
fn switching_decodes_drops_all_reusable_stages() {
    let mut cache = StockCache::default();
    cache.bind_source(1);
    cache.store_stage_shared(42, Arc::new(vec![0.0; 4]), 1, 1, false, Roi::new(0, 0, 1, 1));
    cache.bind_source(1);
    assert!(cache.cached_stage(42).is_some());
    cache.bind_source(2);
    assert!(cache.cached_stage(42).is_none());
}
