use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use lx_semantic::ControlId;

use crate::light_auto::{self, LightAuto};
use crate::worker::{LightAutoReq, Req};

use super::{Controller, MainWindow};
use lx_semantic::ALL;
use std::rc::Rc;

#[derive(Default)]
pub(super) struct Panel {
    current: Arc<AtomicU64>,
    photo: std::cell::Cell<u64>,
    pending: std::cell::Cell<bool>,
    geometry: std::cell::Cell<lx_semantic::geometry::Edit>,
    only: std::cell::Cell<Option<ControlId>>,
}

impl Controller {
    pub(super) fn wire_light_auto(self: &Rc<Self>, ui: &MainWindow) {
        let c = self.clone();
        ui.on_light_auto(move || c.request_light_auto());
        let c = self.clone();
        ui.on_light_auto_one(move |i| {
            if let Some(&id) = ALL.get(i as usize) {
                c.request_light_auto_one(id);
            }
        });
    }

    pub fn request_light_auto(&self) {
        self.request_light_auto_for(None);
    }

    pub fn request_light_auto_one(&self, id: ControlId) {
        if light_auto::is_auto_control(id) {
            self.request_light_auto_for(Some(id));
        }
    }

    fn request_light_auto_for(&self, only: Option<ControlId>) {
        if !self.is_loaded() {
            return;
        }
        self.restore_profile_preview();
        self.cancel_light_auto();
        let state = self.inner.borrow().state.clone();
        let rev = self.light_auto.current.fetch_add(1, Ordering::Relaxed) + 1;
        self.light_auto.photo.set(self.edit_key.get());
        self.light_auto.pending.set(true);
        self.light_auto.geometry.set(state.geometry());
        self.light_auto.only.set(only);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cmd_status("Auto…".into());
        }
        let request = LightAutoReq {
            rev,
            photo: self.edit_key.get(),
            current: self.light_auto.current.clone(),
            state,
        };
        if self
            .worker
            .tx
            .send(Req::LightAuto(Box::new(request)))
            .is_err()
        {
            self.light_auto.pending.set(false);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_cmd_status("Auto could not start".into());
            }
        }
    }

    pub(super) fn receive_light_auto(
        &self,
        rev: u64,
        photo: u64,
        result: Result<LightAuto, String>,
    ) {
        if rev != self.light_auto.current.load(Ordering::Relaxed) {
            return;
        }
        if photo != self.edit_key.get() || photo != self.light_auto.photo.get() {
            return;
        }
        if self.inner.borrow().state.geometry() != self.light_auto.geometry.get() {
            self.cancel_light_auto();
            return;
        }
        self.light_auto.pending.set(false);
        match result {
            Ok(auto) => self.apply_light_auto(auto),
            Err(error) if error.contains("cancelled") => {}
            Err(error) => {
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_cmd_status(format!("Auto failed: {error}").into());
                }
            }
        }
    }

    fn apply_light_auto(&self, auto: LightAuto) {
        let only = self.light_auto.only.get();
        self.edit(|state| match only {
            Some(id) => auto.apply_one(state, id),
            None => auto.apply(state),
        });
        if let Some(ui) = self.ui.upgrade() {
            ui.set_cmd_status("".into());
        }
    }

    pub(super) fn cancel_light_auto(&self) {
        self.light_auto.current.fetch_add(1, Ordering::Relaxed);
        if self.light_auto.pending.replace(false) {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_cmd_status("".into());
            }
        }
    }

    pub fn light_auto_pending(&self) -> bool {
        self.light_auto.pending.get()
    }
}
