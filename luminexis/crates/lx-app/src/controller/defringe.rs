use super::{Controller, MainWindow, RowData};
use lx_semantic::defringe::{Control, Values};
use slint::{Model, ModelRc};
use std::{rc::Rc, time::Instant};

fn rounded(id: Control, value: f32) -> f32 {
    if id == Control::Radius { (value * 10.).round() / 10. } else { value.round() }
}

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
        let c = self.clone();
        ui.on_hot_selected(move |i| {
            if c.is_loaded() && c.ui.upgrade().is_some_and(|ui| ui.get_hot_reason().is_empty()) {
                c.edit(|s| s.set_hot_pixels(i as u8));
            }
        });
        let c = self.clone();
        let start = Rc::new(std::cell::Cell::new(None));
        let drag = start.clone();
        ui.on_ca_adjust(move |index, value, commit| {
            if !c.is_loaded() || !value.is_finite() { return; }
            let mut ca = c.inner.borrow().state.chromatic_aberration();
            if commit {
                drag.set(None);
            } else if drag.get().is_none() {
                drag.set(Some(ca));
            }
            match index {
                0 => ca.raw = value != 0.,
                1 => ca.amount = value.round() as u8,
                2 => ca.radius = value.round().clamp(1., 10.) as u16,
                3 => ca.guide = [1,0,2][value.round().clamp(0.,2.) as usize],
                4 => ca.mode = value.round().clamp(0.,2.) as u8,
                _ => return,
            }
            if commit {
                c.edit(|s| s.set_chromatic_aberration(ca));
            } else {
                c.inner.borrow_mut().state.set_chromatic_aberration(ca);
                c.sync_render(false, Instant::now());
                c.show_all();
            }
        });
        let c = self.clone();
        ui.on_ca_cancel(move || {
            if let Some(ca) = start.take() {
                c.inner.borrow_mut().state.set_chromatic_aberration(ca);
                c.sync_render(false, Instant::now());
                c.show_all();
            }
        });
        let c = self.clone();
        ui.on_toggle_defringe(move |on| c.edit(|s| s.enable_defringe(on)));
        ui.set_defringe_rows(ModelRc::from(self.defringe_rows.clone()));
        let c = self.clone();
        ui.on_defringe_live(move |index, value| {
            if let Some(&id) = Control::ALL.get(index as usize).filter(|_| c.is_loaded()) {
                c.inner.borrow_mut().state.set_defringe(id, rounded(id,value));
                c.sync_render(false, Instant::now());
                c.show_all();
            }
        });
        let c = self.clone();
        ui.on_defringe_commit(move |index, value| {
            if let Some(&id) = Control::ALL.get(index as usize) {
                c.edit(|state| state.set_defringe(id, rounded(id,value)));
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
                if let Ok(value) = text.trim().trim_end_matches("px").trim().parse::<f32>() {
                    if value.is_finite() {
                        c.edit(|state| state.set_defringe(id, rounded(id,value)));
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
                minimum: if id == Control::Radius {0.5} else {0.},
                maximum: id.maximum(),
                neutral,
                step: if id == Control::Radius {0.1} else {1.},
                units: if id == Control::Radius {" px"} else if id.maximum() == 360.0 { "°" } else { "" }.into(),
                value,
                text: if id == Control::Radius {format!("{value:.1} px")} else {format!("{value:.0}")}.into(),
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
            let inner = self.inner.borrow();
            let ca = inner.state.chromatic_aberration();
            let reason = if let Some(source) = self.auto_wb.sensor.borrow().upgrade() {
                let m = &source.metadata;
                if !lx_pipe::raw_prefix::supports_bayer_ca(&source) {
                    if m.filters == 9 { "X-Trans uses Remaining fringes." }
                    else if m.monochrome || m.monochrome_sensor { "Unavailable on monochrome sensors." }
                    else { "Requires an RGB Bayer RAW mosaic." }
                } else { "" }
            } else { "Requires an RGB Bayer RAW mosaic." };
            ui.set_defringe_enabled(values.enabled());
            let mosaic = self.auto_wb.sensor.borrow().upgrade().is_some_and(|s|
                lx_pipe::raw_prefix::supports_bayer_ca(&s) || s.input.xtrans.is_some());
            ui.set_hot_reason(if mosaic {""} else {"Requires a Bayer or X-Trans RAW mosaic."}.into());
            ui.set_hot_mode(if mosaic {inner.state.hot_pixels().into()} else {0});
            ui.set_ca_reason(reason.into());
            ui.set_ca_raw(ca.raw && reason.is_empty());
            ui.set_ca_amount(ca.amount.into());
            ui.set_ca_radius(ca.radius.into());
            ui.set_ca_guide([1,0,2][ca.guide as usize]);
            ui.set_ca_mode(ca.mode.into());
            changed += i32::from(ca != Default::default());
            ui.set_defringe_changed(changed);
        }
        changed
    }
}
