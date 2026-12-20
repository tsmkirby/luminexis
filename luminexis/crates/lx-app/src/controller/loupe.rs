use super::{Controller, Req, SemanticState, same_edit, settings};
use crate::{MainWindow, loupe as lens};
use slint::wgpu_30::wgpu::Texture;
use std::rc::Rc;
use slint::ComponentHandle;

#[derive(Default)]
pub(super) struct Loupe {
    serial: u64,
    pending: Option<(u64, SemanticState)>,
    source: Option<(u64, SemanticState, Texture)>,
    baseline: Option<(u64, SemanticState, Texture)>,
    failed: Option<SemanticState>,
    renderer: Option<lens::Renderer>,
    placement: Option<lens::Placement>,
    draw: Option<(u64, [f32; 2], u32, bool)>,
}

impl Controller {
    pub(super) fn wire_loupe(self: &Rc<Self>, ui: &MainWindow) {
        let path = self.touch_sample_path.with_file_name("loupe-size");
        ui.set_loupe_size(settings::load_loupe(&path) as i32);
        let weak = ui.as_weak();
        let c = self.clone();
        ui.on_loupe_size_selected(move |size| {
            if !lens::SIZES.contains(&(size as u32)) { return; }
            if let Some(ui) = weak.upgrade() {
                ui.set_loupe_size(size);
                if let Err(error) = settings::save_loupe(&path, size as u32) {
                    ui.set_settings_message(format!("Loupe settings: {error}").into());
                }
                c.update_loupe();
            }
        });
        let c = self.clone();
        ui.on_loupe_update(move || c.update_loupe());
    }

    pub(super) fn reset_loupe(&self) {
        let mut l = self.loupe.borrow_mut();
        l.serial += 1;
        l.pending = None;
        l.source = None;
        l.baseline = None;
        l.failed = None;
        l.draw = None;
        l.placement = None;
        drop(l);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_loupe_ready(false);
            ui.set_loupe_image(slint::Image::default());
        }
    }

    pub(super) fn receive_loupe(&self, token: u64, result: Result<Texture, String>) {
        let mut l = self.loupe.borrow_mut();
        if !l.pending.as_ref().is_some_and(|(id, _)| *id == token) { return; }
        let (_, state) = l.pending.take().unwrap();
        let is_baseline = self.inner.borrow().history.as_ref()
            .is_some_and(|h| same_edit(&h.initial(), &state));
        match result {
            Ok(source) => {
                eprintln!("Loupe full resolution: {}x{}", source.width(), source.height());
                let frame = (token, state, source);
                if is_baseline { l.baseline = Some(frame); }
                else { l.source = Some(frame); }
                l.draw = None;
            }
            Err(error) => {
                eprintln!("Loupe render: {error}");
                l.failed = Some(state);
            }
        }
    }

    pub(super) fn update_loupe(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !ui.get_loupe_active() { return; }
        let Ok(inner) = self.inner.try_borrow() else { return };
        if inner.history.is_none() || inner.shell.loading() { return; }
        let state = if ui.get_before_view() {
            // The baseline is captured in the loaded before snapshot.
            inner.history.as_ref().map(|h| h.initial())
        } else { inner.shown_state.clone() };
        drop(inner);
        let Some(state) = state else { return };
        let Ok(mut l) = self.loupe.try_borrow_mut() else { return };
        let scale = ui.get_device_scale().max(0.1);
        let top = if ui.get_wide() { 0. } else { 44. };
        let placement = lens::place([ui.get_loupe_stage_w() * scale, (ui.get_loupe_stage_h() - top).max(1.) * scale],
            [ui.get_loupe_pointer_x() * scale, (ui.get_loupe_pointer_y() - top) * scale],
            ui.get_loupe_size() as u32, l.placement);
        l.placement = Some(placement);
        ui.set_loupe_x(placement.x / scale);
        ui.set_loupe_y(placement.y / scale + top);
        ui.set_loupe_extent(lens::extent(placement.diameter) as f32 / scale);
        let cached = l.source.as_ref().filter(|(_, s, _)| same_edit(s, &state))
            .or_else(|| l.baseline.as_ref().filter(|(_, s, _)| same_edit(s, &state)))
            .map(|(token, _, texture)| (*token, texture.clone()));
        let Some((token, source)) = cached else {
            ui.set_loupe_ready(false);
            if l.failed.as_ref().is_some_and(|s| same_edit(s, &state)) {
                ui.set_loupe_status("Detail unavailable".into());
            } else {
                ui.set_loupe_status("Loading detail…".into());
                if l.pending.is_none() && crate::library_viewport::has_shared_device() {
                    l.serial += 1;
                    let token = l.serial;
                    l.pending = Some((token, state.clone()));
                    let _ = self.worker.tx.send(Req::Loupe { token, state: Box::new(state) });
                }
            }
            return;
        };
        let at = [ui.get_loupe_photo_x(), ui.get_loupe_photo_y()];
        let clipping = ui.get_clipping_on() && !ui.get_before_view();
        let key = (token, at, placement.diameter, clipping);
        if l.draw == Some(key) { ui.set_loupe_ready(true); return; }
        if l.renderer.is_none() {
            let Some(core) = crate::library_viewport::engine_core() else { return };
            l.renderer = Some(lens::Renderer::new(core));
        }
        match l.renderer.as_ref().unwrap().render(&source, at, placement.diameter, clipping)
            .and_then(|texture| slint::Image::try_from(texture).map_err(|e| format!("{e:?}"))) {
            Ok(image) => {
                ui.set_loupe_image(image);
                ui.set_loupe_ready(true);
                l.draw = Some(key);
            }
            Err(error) => {
                eprintln!("Loupe presentation: {error}");
                ui.set_loupe_ready(false);
                ui.set_loupe_status("Detail unavailable".into());
                l.failed = Some(state);
                l.source = None;
                l.baseline = None;
            }
        }
    }
}
