//! Pixelpipe cache keyed like darktable: a stage survives edits that act later.

use lx_core::ImageF32;
use lx_history::{History, IopOrder, Instance, ModuleDefaults, StoredForm};

use super::{CameraRgb, RawPrefix};

#[derive(Clone, Debug, PartialEq, Eq)]
struct StageKey {
    order: IopOrder,
    modules: Vec<(Instance, ModuleDefaults)>,
    forms: Vec<StoredForm>,
    fit: Option<[u32; 2]>,
}

/// Retained native Fit intermediates for one decoded source.
#[derive(Default)]
pub struct StockCache {
    raw: Option<(StageKey, RawPrefix)>,
    camera: Option<(StageKey, CameraRgb)>,
    stock: Option<(StageKey, ImageF32)>,
    pub raw_renders: u64,
    pub demosaic_renders: u64,
    pub prefix_renders: u64,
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

    pub fn store_raw(&mut self, history: &History, frame: RawPrefix) -> Result<(), String> {
        self.raw = Some((raw_key(history)?, frame));
        self.raw_renders += 1;
        self.camera = None;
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
        self.stock = None;
        Ok(())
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

fn raw_key(history: &History) -> Result<StageKey, String> {
    stage_key(history, None, |name| matches!(name, "rawprepare" | "temperature"))
}

fn camera_key(history: &History, fit: Option<[u32; 2]>) -> Result<StageKey, String> {
    stage_key(history, fit, |name| {
        matches!(
            name,
            "rawprepare"
                | "temperature"
                | "highlights"
                | "demosaic"
                | "lens"
                | "crop"
                | "flip"
                | "rotatepixels"
        )
    })
}

fn stock_key(history: &History, fit: Option<[u32; 2]>) -> Result<StageKey, String> {
    stage_key(history, fit, |_| true)
}

fn stage_key(
    history: &History,
    fit: Option<[u32; 2]>,
    include: impl Fn(&str) -> bool,
) -> Result<StageKey, String> {
    let order = history.order().clone();
    let mut modules = Vec::new();
    for instance in order.entries() {
        if include(&instance.operation) {
            modules.push((
                instance.clone(),
                history
                    .effective(instance)
                    .map_err(|error| error.to_string())?,
            ));
        }
    }
    Ok(StageKey {
        order,
        modules,
        forms: history.active_forms().to_vec(),
        fit,
    })
}
