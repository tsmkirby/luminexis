//! Pixelpipe cache keyed like darktable: a stage survives edits that act later.

use std::collections::HashMap;
use std::sync::Arc;

use lx_core::ImageF32;
use lx_history::History;
use lx_op_demosaic_rcd::Roi;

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
    raw: Option<(u64, Arc<RawPrefix>)>,
    camera: Option<(u64, Arc<CameraRgb>)>,
    colorin: Option<StageFrame>,
    stages: HashMap<u64, StageFrame>,
    stock: Option<(u64, Arc<ImageF32>)>,
    dimensions: Option<FrameDimensions>,
    pub raw_renders: u64,
    pub demosaic_renders: u64,
    pub prefix_renders: u64,
    pub suffix_renders: u64,
}

impl StockCache {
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
        self.camera = None;
        self.dimensions = None;
        self.colorin = None;
        self.stages.clear();
        self.stock = None;
        Ok(())
    }

    pub fn store_camera(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        frame: CameraRgb,
    ) -> Result<(), String> {
        self.camera = Some((camera_key(history, fit)?, Arc::new(frame)));
        self.demosaic_renders += 1;
        self.colorin = None;
        self.stages.clear();
        self.stock = None;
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
        Ok(())
    }

    pub(super) fn retain_stages(&mut self, current: &[u64]) -> Vec<Vec<f32>> {
        // Reuse only retired, exclusively owned storage within this render.
        // Never zero or overwrite a checkpoint that another view still holds.
        let mut spare = Vec::new();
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
    cache_hash(history, fit, |name| through_camera(name) || name == "crop")
}

fn colorin_key(history: &History, fit: Option<[u32; 2]>) -> Result<u64, String> {
    cache_hash(history, fit, |name| through_crop(name) || name == "colorin")
}

fn stock_key(history: &History, fit: Option<[u32; 2]>) -> Result<u64, String> {
    cache_hash(history, fit, |_| true)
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
