//! Pixelpipe cache keyed like darktable: a stage survives edits that act later.

use std::collections::HashMap;

use lx_core::ImageF32;
use lx_history::History;

use super::hash::{cache_hash, through_camera, through_crop};
use super::{CameraRgb, RawPrefix};

/// One retained CPU pixelpipe checkpoint.
#[derive(Clone)]
pub struct StageFrame {
    pub hash: u64,
    pub image: ImageF32,
    pub in_lab: bool,
}

/// Retained native Fit intermediates for one decoded source.
#[derive(Default)]
pub struct StockCache {
    raw: Option<(u64, RawPrefix)>,
    camera: Option<(u64, CameraRgb)>,
    colorin: Option<StageFrame>,
    stages: HashMap<u64, StageFrame>,
    stock: Option<(u64, ImageF32)>,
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
        let key = stock_key(history, fit)?;
        Ok(self
            .stock
            .as_ref()
            .filter(|(cached, _)| *cached == key)
            .map(|(_, image)| image.clone()))
    }

    pub fn cached_raw(&self, history: &History) -> Result<Option<RawPrefix>, String> {
        let key = raw_key(history)?;
        Ok(self
            .raw
            .as_ref()
            .filter(|(cached, _)| *cached == key)
            .map(|(_, frame)| frame.clone()))
    }

    pub fn cached_camera(
        &self,
        history: &History,
        fit: Option<[u32; 2]>,
    ) -> Result<Option<CameraRgb>, String> {
        let key = camera_key(history, fit)?;
        Ok(self
            .camera
            .as_ref()
            .filter(|(cached, _)| *cached == key)
            .map(|(_, frame)| frame.clone()))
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
        self.raw = Some((raw_key(history)?, frame));
        self.raw_renders += 1;
        self.camera = None;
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
        self.camera = Some((camera_key(history, fit)?, frame));
        self.demosaic_renders += 1;
        self.colorin = None;
        self.stages.clear();
        self.stock = None;
        Ok(())
    }

    pub fn store_colorin(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        image: ImageF32,
        in_lab: bool,
    ) -> Result<(), String> {
        self.colorin = Some(StageFrame {
            hash: colorin_key(history, fit)?,
            image,
            in_lab,
        });
        self.stages.clear();
        self.stock = None;
        Ok(())
    }

    pub fn store_stage(&mut self, hash: u64, image: ImageF32, in_lab: bool) {
        self.stages.insert(hash, StageFrame { hash, image, in_lab });
        self.suffix_renders += 1;
        self.stock = None;
    }

    pub fn store_stock(
        &mut self,
        history: &History,
        fit: Option<[u32; 2]>,
        image: ImageF32,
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
    cache_hash(history, fit, through_camera)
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
    cache_hash(history, fit, super::hash::through_stage(history, last))
}
