use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{
    mixer_auto::{MixerAuto, MixerAutoResult},
    worker::{MixerAutoReq, Req},
};

use super::{Controller, MainWindow};

#[derive(Default)]
pub(super) struct Panel {
    active: Cell<bool>,
    current: Arc<AtomicU64>,
    auto: std::cell::RefCell<MixerAuto>,
}

impl Controller {
    pub(super) fn wire_mixer_auto(self: &Rc<Self>, ui: &MainWindow) {
        let controller = self.clone();
        ui.on_mixer_auto_toggle(move || {
            let panel = &controller.mixer_auto;
            let active = !panel.active.get();
            panel.active.set(active);
            if let Some(ui) = controller.ui.upgrade() {
                ui.set_mixer_auto_active(active);
            }
            if active {
                controller.recompute_mixer_auto();
            } else {
                controller.stale_mixer_auto("");
            }
        });
        let controller = self.clone();
        ui.on_mixer_auto_apply(move || {
            let state = {
                let engine = controller.mixer_auto.auto.borrow();
                let (result, stale) = engine.card();
                result.filter(|_| !stale).map(|result| result.state_at(100))
            };
            if let Some(state) = state {
                controller.edit(|edit| *edit = state);
            }
        });
    }

    pub(super) fn stale_mixer_auto(&self, status: &str) {
        let panel = &self.mixer_auto;
        if panel.active.get() || status.is_empty() {
            let id = panel.auto.borrow_mut().release();
            panel.current.store(id, Ordering::Relaxed);
            self.show_mixer_auto(status, false);
        }
    }

    pub(super) fn recompute_mixer_auto(&self) {
        let panel = &self.mixer_auto;
        if !panel.active.get() || !self.is_loaded() {
            return;
        }
        let rev = panel.auto.borrow_mut().release();
        panel.current.store(rev, Ordering::Relaxed);
        self.show_mixer_auto("Measuring…", false);
        let selection = self.inner.borrow().shell.harmony.initial_selection();
        let relationship = selection
            .checked_sub(1)
            .and_then(|index| lx_chroma::harmony::ORDER.get(index).copied());
        let request = MixerAutoReq {
            rev,
            current: panel.current.clone(),
            state: self.state(),
            relationship,
        };
        if self
            .worker
            .tx
            .send(Req::MixerAuto(Box::new(request)))
            .is_err()
        {
            self.show_mixer_auto("Mixer Auto worker stopped", false);
        }
    }

    pub(super) fn receive_mixer_auto(
        &self,
        revision: u64,
        response: Result<Option<MixerAutoResult>, String>,
    ) {
        let panel = &self.mixer_auto;
        let mut auto = panel.auto.borrow_mut();
        if !panel.active.get() || !auto.is_pending(revision) {
            return;
        }
        match response {
            Ok(result) => {
                let status = result.as_ref().map_or_else(
                    || "No mixer adjustment found".to_owned(),
                    |result| {
                        format!(
                            "{:.0}% → {:.0}% fit",
                            100.0 * result.fit.current_fit,
                            100.0 * result.fit.protected_fit
                        )
                    },
                );
                let ready = result.is_some();
                auto.publish(revision, result);
                self.show_mixer_auto(&status, ready);
            }
            Err(error) => self.show_mixer_auto(&error, false),
        }
    }

    fn show_mixer_auto(&self, status: &str, ready: bool) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_mixer_auto_status(status.into());
            ui.set_mixer_auto_ready(ready);
        }
    }
}
