use super::{Controller, MainWindow, RowData};
use lx_semantic::sharpening::{Control, Values};
use slint::{Model, ModelRc};
use std::rc::Rc;
use std::time::Instant;

pub(super) fn formatted(id: Control, values: Values) -> String {
    let value = values.get(id);
    if id == Control::Radius {
        format!("{value:.2}")
    } else {
        format!("{value:.0}")
    }
}

impl Controller {
    pub(super) fn wire_sharpening(self: &Rc<Self>, ui: &MainWindow) {
        ui.set_sharpening_rows(ModelRc::from(self.sharpening_rows.clone()));
        let c = self.clone();
        ui.on_sharpening_live(move |i, value| {
            let Some(&id) = Control::ALL.get(i as usize) else {
                return;
            };
            if c.is_loaded() {
                c.inner
                    .borrow_mut()
                    .state
                    .set_sharpening(id, slider_value(id, value));
                c.sync_render(false, Instant::now());
                c.show_all();
            }
        });
        let c = self.clone();
        ui.on_sharpening_commit(move |i, value| c.sharpening_commit(i, value));
        let c = self.clone();
        ui.on_sharpening_reset(move |i| {
            if let Some(id) = Control::ALL.get(i as usize) {
                c.sharpening_commit(i, id.default_value());
            }
        });
        let c = self.clone();
        ui.on_sharpening_typed(move |i, text| match text.trim().parse::<f32>() {
            Ok(value) if value.is_finite() => c.sharpening_commit(i, value),
            _ => {
                c.show_sharpening();
            }
        });
        let c = self.clone();
        ui.on_sharpening_preview(move |i| {
            let selection = Control::ALL.get(i as usize).copied();
            if c.is_loaded() && c.sharpening_preview.replace(selection) != selection {
                c.sync_render(false, Instant::now());
            }
        });
    }

    fn sharpening_commit(&self, i: i32, value: f32) {
        let Some(&id) = Control::ALL.get(i as usize) else {
            return;
        };
        self.sharpening_preview.set(None);
        self.edit(|state| state.set_sharpening(id, slider_value(id, value)));
    }

    pub(super) fn show_sharpening(&self) -> i32 {
        let values = self.inner.borrow().state.sharpening();
        let mut changed = Vec::new();
        for (i, id) in Control::ALL.into_iter().enumerate() {
            let (minimum, maximum) = id.range();
            let neutral = id.default_value();
            let value = values.get(id);
            let is_changed = value != neutral;
            if is_changed {
                changed.push(id.label());
            }
            let row = RowData {
                label: id.label().into(),
                minimum,
                maximum,
                neutral,
                step: step(id),
                units: if id == Control::Radius {
                    "px".into()
                } else {
                    "".into()
                },
                value,
                text: formatted(id, values).into(),
                changed: is_changed,
            };
            match self.sharpening_rows.row_data(i) {
                None => self.sharpening_rows.push(row),
                Some(previous) if previous != row => self.sharpening_rows.set_row_data(i, row),
                _ => {}
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_sharpening_changed(changed.len() as i32);
            ui.set_sharpening_summary(if changed.is_empty() {
                "Sharpening".into()
            } else {
                changed.join(", ").into()
            });
        }
        changed.len() as i32
    }
}

fn step(id: Control) -> f32 {
    if id == Control::Radius { 0.1 } else { 1.0 }
}

fn slider_value(id: Control, value: f32) -> f32 {
    let precision = if id == Control::Radius { 100.0 } else { 1.0 };
    (value * precision).round() / precision
}
