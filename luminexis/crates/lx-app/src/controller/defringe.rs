use super::{Controller, MainWindow, RowData};
use lx_semantic::defringe::{Control, Values};
use slint::{Model, ModelRc};
use std::{rc::Rc, time::Instant};

impl Controller {
    pub(super) fn pick_defringe(&self, x: f32, y: f32) -> bool {
        let Some(ui) = self.ui.upgrade().filter(|ui| ui.get_defringe_picking()) else {
            return false;
        };
        if !self.settled() || !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return true;
        }
        let sample = self
            .inner
            .borrow()
            .last_float
            .clone()
            .and_then(|frame| frame.defringe_sample(x, y));
        if let Some(hue) = sample {
            ui.set_defringe_picking(false);
            self.edit(|state| {
                let values = state.defringe();
                let id = if lx_pipe::defringe::nearer_window(
                    hue,
                    values.get(Control::PurpleCenter),
                    values.get(Control::GreenCenter),
                ) {
                    Control::PurpleCenter
                } else {
                    Control::GreenCenter
                };
                state.set_defringe(id, hue);
            });
        } else {
            ui.set_message("No fringe hue at this point".into());
        }
        true
    }

    pub(super) fn wire_defringe(self: &Rc<Self>, ui: &MainWindow) {
        ui.set_defringe_rows(ModelRc::from(self.defringe_rows.clone()));
        let c = self.clone();
        ui.on_defringe_live(move |index, value| {
            if let Some(&id) = Control::ALL.get(index as usize).filter(|_| c.is_loaded()) {
                c.inner.borrow_mut().state.set_defringe(id, value.round());
                c.sync_render(false, Instant::now());
                c.show_all();
            }
        });
        let c = self.clone();
        ui.on_defringe_commit(move |index, value| {
            if let Some(&id) = Control::ALL.get(index as usize) {
                c.edit(|state| state.set_defringe(id, value.round()));
            }
        });
        let c = self.clone();
        ui.on_defringe_reset(move |index| {
            if let Some(&id) = Control::ALL.get(index as usize) {
                c.edit(|state| state.set_defringe(id, Values::default().get(id)));
            }
        });
        let c = self.clone();
        ui.on_defringe_typed(move |index, text| {
            if let Some(&id) = Control::ALL.get(index as usize) {
                if let Ok(value) = text.trim().parse::<f32>() {
                    if value.is_finite() {
                        c.edit(|state| state.set_defringe(id, value.round()));
                        return;
                    }
                }
                c.show_defringe();
            }
        });
    }

    pub(super) fn show_defringe(&self) -> i32 {
        let values = self.inner.borrow().state.defringe();
        let mut changed = 0;
        for (i, id) in Control::ALL.into_iter().enumerate() {
            let value = values.get(id);
            let neutral = Values::default().get(id);
            let row = RowData {
                label: id.label().into(),
                minimum: 0.0,
                maximum: id.maximum(),
                neutral,
                step: 1.0,
                units: if id.maximum() == 360.0 { "°" } else { "" }.into(),
                value,
                text: format!("{value:.0}").into(),
                changed: value != neutral,
            };
            changed += i32::from(row.changed);
            match self.defringe_rows.row_data(i) {
                None => self.defringe_rows.push(row),
                Some(current) if current != row => self.defringe_rows.set_row_data(i, row),
                _ => {}
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_defringe_changed(changed);
        }
        changed
    }
}
