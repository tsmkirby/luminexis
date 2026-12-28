use super::{Controller, MainWindow};
use lx_semantic::{Noise, NoiseMode};
use slint::ComponentHandle;
use std::{cell::Cell, rc::Rc, time::Instant};

impl Controller {
    pub(super) fn show_noise(ui: &MainWindow, noise: Noise) {
        ui.set_noise_mode(i32::from(noise.mode == NoiseMode::Profiled));
        ui.set_noise_count(
            i32::from(noise.mode != NoiseMode::Off)
                + i32::from(noise.luminance != 50)
                + i32::from(noise.color != 50),
        );
        ui.set_noise_luminance(noise.luminance.into());
        ui.set_noise_color(noise.color.into());
    }

    pub(super) fn wire_noise(self: &Rc<Self>, ui: &MainWindow) {
        let start = Rc::new(Cell::new(None));
        let c = self.clone();
        let drag = start.clone();
        ui.on_noise_select(move |mode| {
            if !c.ui.upgrade().is_some_and(|ui| ui.get_noise_raw()) {
                return;
            }
            drag.set(None);
            c.edit(|state| {
                let mut noise = state.noise();
                match mode {
                    -1 => noise = Noise::default(),
                    0 => noise.mode = NoiseMode::Off,
                    1 => noise.mode = NoiseMode::Profiled,
                    _ => return,
                }
                state.set_noise(noise);
            });
        });
        let c = self.clone();
        let drag = start.clone();
        ui.on_noise_adjust(move |i, value, commit| {
            if !c.is_loaded() || !value.is_finite() {
                return;
            }
            let mut noise = c.inner.borrow().state.noise();
            if noise.mode != NoiseMode::Profiled {
                return;
            }
            if !commit && drag.get().is_none() {
                drag.set(Some(noise));
            }
            let value = value.round().clamp(0., 100.) as u8;
            match i {
                0 => noise.luminance = value,
                1 => noise.color = value,
                _ => return,
            }
            if commit {
                drag.set(None);
                c.edit(|state| state.set_noise(noise));
            } else {
                c.noise_live(noise);
            }
        });
        let c = self.clone();
        ui.on_noise_cancel(move || {
            if let Some(noise) = start.take() {
                c.noise_live(noise);
            }
        });
        let weak = ui.as_weak();
        ui.on_noise_typed(move |i, text| {
            if let Some(ui) = weak.upgrade()
                && let Ok(v) = text.trim().parse()
            {
                ui.invoke_noise_adjust(i, v, true);
            }
        });
    }

    fn noise_live(&self, noise: Noise) {
        self.inner.borrow_mut().state.set_noise(noise);
        self.sync_slider(Instant::now());
        if let Some(ui) = self.ui.upgrade() {
            Self::show_noise(&ui, noise);
        }
    }
}
