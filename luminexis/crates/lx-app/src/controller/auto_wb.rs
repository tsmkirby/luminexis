use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

use lx_semantic::{AutoWb, SemanticState, WbPreset};

use crate::worker::{AutoWbReq, AutoWbResult, Req};

use super::Controller;

#[derive(Default)]
pub(super) struct Panel {
    pub(super) sensor: std::cell::RefCell<std::sync::Weak<lx_pipe::raw_input::RawSource>>,
    remembered: std::cell::RefCell<std::collections::HashMap<std::path::PathBuf, lx_semantic::WhiteSetting>>,
    current: Arc<AtomicU64>,
    photo: std::cell::Cell<u64>,
    pending: std::cell::Cell<bool>,
    rewrite: std::cell::Cell<bool>,
}

impl Controller {
    pub(super) fn set_pick_sensor(&self, sensor: std::sync::Weak<lx_pipe::raw_input::RawSource>) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_picking(false);
            ui.set_wb_reason(
                sensor
                    .upgrade()
                    .map_or("No photo", |s| crate::auto_wb::unavailable(&s))
                    .into(),
            );
        }
        self.auto_wb.sensor.replace(sensor);
    }

    pub(super) fn pick_white(&self, x: f32, y: f32, keep: bool) {
        use slint::ComponentHandle;
        let Some(ui) = self.ui.upgrade() else { return };
        if !ui.get_picking() || !self.is_loaded() {
            return;
        }
        let Some(source) = self.auto_wb.sensor.borrow().upgrade() else {
            return;
        };
        let scale = ui.window().scale_factor();
        let size = [ui.get_photo_w() * scale, ui.get_photo_h() * scale];
        // A pointer on a pixel boundary belongs to the pixel to its right
        // and below, just as in the magnifier. Centre the box on that site.
        let at = if !ui.get_zoomed() && let Some(frame) = &self.inner.borrow().last_float {
            let center = |v: f32, n: u32| ((v * n as f32).floor() + 0.5) / n as f32;
            [center(x, frame.w), center(y, frame.h)]
        } else {
            [x, y]
        };
        let result = crate::auto_wb::pick(&source, &self.inner.borrow().state, at, size);
        match result {
            Ok(preset) => {
                self.cancel_auto_wb();
                ui.set_pick_error("".into());
                ui.set_picking(keep);
                self.edit(|s| {
                    s.reset_wb();
                    s.set_preset(preset);
                });
            }
            Err(error) => ui.set_pick_error(error.into()),
        }
    }

    pub(super) fn toggle_as_shot(&self) {
        self.abandon_pending_auto();
        let inner = self.inner.borrow();
        let Some(path) = inner.shell.active_path().map(|p| p.to_owned()) else {
            return;
        };
        let restore = if inner.state.camera_white() {
            self.auto_wb.remembered.borrow().get(&path).cloned()
        } else {
            self.auto_wb
                .remembered
                .borrow_mut()
                .insert(path, inner.state.white_setting());
            None
        };
        drop(inner);
        self.edit(|s| {
            if let Some(setting) = restore {
                s.restore_white(setting);
            } else {
                s.reset_wb();
            }
        });
    }

    /// The user chose Auto and its estimate has not arrived, so nothing is in the history yet.
    /// A pasted Auto is already there and only waits for its estimate.
    pub(super) fn auto_wb_pending(&self) -> bool {
        self.auto_wb.pending.get() && !self.auto_wb.rewrite.get()
    }

    pub(super) fn select_preset(&self, preset: WbPreset) {
        if preset == WbPreset::Auto {
            if !self.is_loaded() {
                return;
            }
            self.cancel_auto_wb();
            {
                let mut inner = self.inner.borrow_mut();
                inner.state.set_preset(WbPreset::Auto);
                inner.state.clear_auto_outcome();
            }
            self.show_all();
            self.auto_wb.rewrite.set(false);
            self.request_auto_wb();
            return;
        }
        self.cancel_auto_wb();
        self.edit(|s| if preset == WbPreset::AsShot { s.reset_wb(); } else { s.set_preset(preset); });
    }

    pub(super) fn request_auto_wb(&self) {
        if !self.is_loaded() {
            return;
        }
        let state = self.inner.borrow().state.clone();
        if state.wb_preset != WbPreset::Auto {
            return;
        }
        let rev = self.auto_wb.current.fetch_add(1, Ordering::Relaxed) + 1;
        self.auto_wb.photo.set(self.edit_key.get());
        self.auto_wb.pending.set(true);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cmd_status("Estimating white balance…".into());
        }
        let request = AutoWbReq {
            rev,
            photo: self.edit_key.get(),
            path: self.inner.borrow().shell.active_path().map(|p| p.to_owned()),
            current: self.auto_wb.current.clone(),
            geometry: state.geometry(),
        };
        if self.worker.tx.send(Req::AutoWb(Box::new(request))).is_err() {
            self.finish_auto_wb(AutoWbResult {
                xy: None,
                fallback: true,
                status: "Auto white balance fell back to As Shot",
                light: None,
            });
        }
    }

    pub(super) fn receive_auto_wb(&self, rev: u64, photo: u64, result: Result<AutoWbResult, String>) {
        if rev != self.auto_wb.current.load(Ordering::Relaxed) {
            return;
        }
        if photo != self.edit_key.get() || photo != self.auto_wb.photo.get() {
            return;
        }
        if self.inner.borrow().state.wb_preset != WbPreset::Auto {
            return;
        }
        match result {
            Ok(result) => self.finish_auto_wb(result),
            Err(error) if error.contains("another photo") => {}
            Err(_) => self.finish_auto_wb(AutoWbResult {
                xy: None,
                fallback: true,
                status: "Auto white balance fell back to As Shot",
                light: None,
            }),
        }
    }

    fn finish_auto_wb(&self, result: AutoWbResult) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.state.set_auto_outcome(result.xy, result.fallback);
        }
        self.auto_wb.pending.set(false);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cmd_status(result.status.into());
        }
        if self.auto_wb.rewrite.get() {
            self.rewrite_auto_wb();
        } else {
            self.commit_current();
        }
        self.auto_wb.rewrite.set(false);
    }

    fn rewrite_auto_wb(&self) {
        let state = self.inner.borrow().state.clone();
        if let Some(history) = self.inner.borrow_mut().history.as_mut() {
            history.replace_current(state.clone());
        }
        self.persist_auto_wb(&state);
        self.sync_render(true, Instant::now());
        self.show_all();
        self.show_river();
    }

    fn persist_auto_wb(&self, state: &SemanticState) {
        let Some(store) = self.library_store.borrow().clone() else {
            return;
        };
        let Some(path) = self.inner.borrow().shell.active_path().map(|p| p.to_owned()) else {
            return;
        };
        if let Ok(catalogue) = lx_library::Catalogue::open(&store) {
            if let Ok(Some(id)) = catalogue.photo_id_at(&path) {
                let _ = crate::auto_wb::persist_current(&store, id, state);
            }
        }
    }

    pub(super) fn cancel_auto_wb(&self) {
        self.auto_wb.current.fetch_add(1, Ordering::Relaxed);
        self.auto_wb.pending.set(false);
        self.auto_wb.rewrite.set(false);
    }

    /// Stop waiting for an estimate. True when a chosen Auto was dropped and the last committed state restored.
    pub(super) fn abandon_pending_auto(&self) -> bool {
        let chosen = self.auto_wb_pending();
        if self.auto_wb.pending.get() {
            self.cancel_auto_wb();
        }
        if !chosen {
            return false;
        }
        let committed = self.inner.borrow().history.as_ref().map(|h| h.current());
        if let Some(state) = committed {
            self.inner.borrow_mut().state = state;
        }
        true
    }

    /// Leaving the photo keeps a chosen Auto. Its first decode later fills in the estimate.
    pub(super) fn keep_pending_auto(&self) {
        let chosen = self.auto_wb_pending();
        self.cancel_auto_wb();
        if chosen {
            self.commit_current();
        }
    }

    pub(super) fn maybe_request_auto_wb(&self) {
        let state: SemanticState = self.inner.borrow().state.clone();
        if state.needs_auto_estimate() {
            self.auto_wb.rewrite.set(true);
            self.request_auto_wb();
        }
    }

    /// After a photo opens, keep a stored outcome. Resolve only when Auto arrived without one.
    pub(super) fn settle_loaded_auto_wb(&self) {
        let loaded = self.inner.borrow().state.clone();
        let current = self.inner.borrow().history.as_ref().map(|h| h.current());
        if loaded.wb_preset == WbPreset::Auto && loaded.auto_wb != AutoWb::NotEstimated {
            if current.as_ref().is_some_and(|c| c.needs_auto_estimate()) {
                if let Some(history) = self.inner.borrow_mut().history.as_mut() {
                    history.replace_current(loaded.clone());
                }
                self.persist_auto_wb(&loaded);
            }
            return;
        }
        self.maybe_request_auto_wb();
    }
}
