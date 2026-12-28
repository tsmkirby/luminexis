use super::{Controller, MainWindow};
use lx_semantic::Calibration;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::Cell, rc::Rc, time::Instant};

impl Controller {
    pub(super) fn show_calibration(ui: &MainWindow, edit: Calibration) {
        let mut primary = 0;
        let mut mix = 0;
        for (i, (v, base)) in edit.0.into_iter().zip(Calibration::default().0).enumerate() {
            if v != base {
                if i < 6 {
                    primary += 1;
                } else {
                    mix += 1;
                }
            }
        }
        ui.set_calibration_count(primary + mix);
        ui.set_calibration_summary(
            match (primary, mix) {
                (0, 0) => "Unchanged",
                (0, _) => "Channel mixer",
                (_, 0) => "Primaries",
                _ => "Primaries and channel mixer",
            }
            .into(),
        );
        ui.set_calibration_values(ModelRc::new(VecModel::from(edit.0.map(i32::from).to_vec())));
        ui.set_calibration_scalable(ModelRc::new(VecModel::from(
            [0, 1, 2].map(|i| edit.balanced(i).is_some()).to_vec(),
        )));
    }
    pub(super) fn wire_calibration(self: &Rc<Self>, ui: &MainWindow) {
        let start = Rc::new(Cell::new(None));
        let drag = start.clone();
        let c = self.clone();
        ui.on_calibration_adjust(move |index, value, commit| {
            if !c.is_loaded() || !value.is_finite() || !(0..15).contains(&index) {
                return;
            }
            let mut edit = c.inner.borrow().state.calibration();
            if !commit && drag.get().is_none() {
                drag.set(Some(edit));
            }
            edit.0[index as usize] = value.round() as i16;
            if commit {
                drag.set(None);
                c.edit(|s| s.set_calibration(edit));
            } else {
                c.calibration_live(edit);
            }
        });
        let c = self.clone();
        ui.on_calibration_cancel(move || {
            if let Some(edit) = start.take() {
                c.calibration_live(edit);
            }
        });
        let weak = ui.as_weak();
        ui.on_calibration_typed(move |i, text| {
            if let Some(ui) = weak.upgrade()
                && let Ok(value) = text.trim().trim_end_matches('%').trim().parse()
            {
                ui.invoke_calibration_adjust(i, value, true);
            }
        });
        let c = self.clone();
        ui.on_calibration_reset(move || c.edit(|s| s.set_calibration(Calibration::default())));
        let c = self.clone();
        ui.on_calibration_balance(move |i| {
            c.edit(|s| {
                if let Some(edit) = s.calibration().balanced(i as usize) {
                    s.set_calibration(edit);
                }
            })
        });
    }
    fn calibration_live(&self, edit: Calibration) {
        self.inner.borrow_mut().state.set_calibration(edit);
        self.sync_slider(Instant::now());
        if let Some(ui) = self.ui.upgrade() {
            Self::show_calibration(&ui, self.inner.borrow().state.calibration());
        }
    }
}
