use super::{Controller, MainWindow};
use lx_semantic::effects::{Control, GlowStyle, Values, VignetteStyle};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::Cell, rc::Rc, time::Instant};

impl Controller {
    pub(super) fn show_effects(ui: &MainWindow, v: Values) {
        ui.set_effects_count((0..3).filter(|&i| !v.group(i).is_default()).count() as i32);
        ui.set_vignette_style(v.vignette_style as i32);
        ui.set_glow_style(v.glow_style as i32);
        ui.set_effects_values(ModelRc::new(VecModel::from(
            Control::ALL.map(|c| c.get(v) as i32).to_vec(),
        )));
    }
    fn effects_live(&self, v: Values) {
        self.inner.borrow_mut().state.set_effects(v);
        self.sync_slider(Instant::now());
        if let Some(ui) = self.ui.upgrade() {
            Self::show_effects(&ui, v);
        }
    }
    pub(super) fn wire_effects(self: &Rc<Self>, ui: &MainWindow) {
        let start = Rc::new(Cell::new(None));
        let drag = start.clone();
        let c = self.clone();
        ui.on_effects_adjust(move |index, value, commit| {
            if !c.is_loaded() || !value.is_finite() {
                return;
            }
            let Some(control) = Control::ALL.get(index as usize) else {
                return;
            };
            let mut v = c.inner.borrow().state.effects();
            if !commit && drag.get().is_none() {
                drag.set(Some(v));
            }
            control.set(&mut v, value);
            if commit {
                drag.set(None);
                c.edit(|s| s.set_effects(v));
            } else {
                c.effects_live(v);
            }
        });
        let c = self.clone();
        ui.on_effects_cancel(move || {
            if let Some(v) = start.take() {
                c.effects_live(v);
            }
        });
        let c = self.clone();
        ui.on_effects_style(move |glow, i| {
            if !(0..3).contains(&i) {
                return;
            }
            c.edit(|s| {
                let mut v = s.effects();
                if glow {
                    v.glow_style = GlowStyle::ALL[i as usize];
                } else {
                    v.vignette_style = VignetteStyle::ALL[i as usize];
                }
                s.set_effects(v);
            });
        });
        let weak = ui.as_weak();
        ui.on_effects_typed(move |i, text| {
            if let Some(ui) = weak.upgrade()
                && let Ok(v) = text.trim().trim_end_matches('%').trim().parse()
            {
                ui.invoke_effects_adjust(i, v, true);
            }
        });
        let c = self.clone();
        ui.on_effects_reset(move || c.edit(|s| s.set_effects(Default::default())));
    }
}
