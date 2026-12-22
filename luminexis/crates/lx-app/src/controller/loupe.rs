use super::{Controller, Req, SemanticState, same_frame, settings};
use crate::worker::PhotoFrame;
use crate::{MainWindow, loupe as lens};
use slint::ComponentHandle;
use slint::wgpu_30::wgpu::Texture;
use std::rc::Rc;
use std::sync::Arc;

struct FullFrame {
    token: u64,
    state: SemanticState,
    texture: Texture,
    photo: Arc<PhotoFrame>,
}

#[derive(Default)]
pub(super) struct Loupe {
    serial: u64,
    idle_since: Option<std::time::Instant>,
    skip_prefetch: bool,
    pending: Option<(u64, SemanticState)>,
    source: Option<FullFrame>,
    baseline: Option<FullFrame>,
    failed: Option<SemanticState>,
    renderer: Option<lens::Renderer>,
    placement: Option<lens::Placement>,
    zoom_renderer: Option<lens::Renderer>,
    zoom_draw: Option<(u64, [f32; 4], [u32; 2], bool)>,
    before_draw: Option<(u64, [f32; 4], [u32; 2])>,
    views: std::collections::HashMap<std::path::PathBuf, (f32, f32, f32, i32, i32)>,
    path: Option<std::path::PathBuf>,
    draw: Option<(u64, [f32; 2], u32, bool, i32)>,
}

impl Controller {
    pub(super) fn set_navigator_mode(&self, ui: &MainWindow, mode: i32) {
        let mode = if mode == -1 { if ui.get_navigator_active() { 2 } else { 1 } } else { mode };
        ui.set_navigator_mode(mode);
        let path = self.touch_sample_path.with_file_name("navigator-mode");
        if let Err(error) = settings::save_size(&path, mode as u32) {
            ui.set_settings_message(format!("Navigator settings: {error}").into());
        }
    }

    pub(super) fn set_loupe_prefetch(&self, enabled: bool) {
        self.loupe.borrow_mut().skip_prefetch = !enabled;
    }

    pub(super) fn wire_loupe(self: &Rc<Self>, ui: &MainWindow) {
        let path = self.touch_sample_path.with_file_name("loupe-size");
        ui.set_loupe_size(settings::load_loupe(&path) as i32);
        let weak = ui.as_weak();
        let c = self.clone();
        ui.on_loupe_size_selected(move |size| {
            if !lens::SIZES.contains(&(size as u32)) {
                return;
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_loupe_size(size);
                if let Err(error) = settings::save_size(&path, size as u32) {
                    ui.set_settings_message(format!("Loupe settings: {error}").into());
                }
                c.update_loupe();
            }
        });
        let c = self.clone();
        ui.on_loupe_update(move || c.update_loupe());
        let c = self.clone();
        ui.on_zoom_update(move || c.update_loupe());

        let path = self.touch_sample_path.with_file_name("navigator-size");
        ui.set_navigator_size(settings::load_navigator(&path) as i32);
        ui.set_navigator_mode(settings::load_navigator_mode(&self.touch_sample_path.with_file_name("navigator-mode")) as i32);
        let weak = ui.as_weak();
        ui.on_navigator_size_selected(move |size| {
            if !settings::NAVIGATOR_SIZES.contains(&(size as u32)) {
                return;
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_navigator_size(size);
                if let Err(error) = settings::save_size(&path, size as u32) {
                    ui.set_settings_message(format!("Navigator settings: {error}").into());
                }
            }
        });
    }

    pub(super) fn reset_loupe(&self, raw: &std::path::Path) {
        if let Some(ui) = self.ui.upgrade() {
            let mut l = self.loupe.borrow_mut();
            if let Some(path) = l.path.take() {
                l.views.insert(
                    path,
                    (
                        ui.get_zoom_level(),
                        ui.get_zoom_center_x(),
                        ui.get_zoom_center_y(),
                        ui.get_detail_width(),
                        ui.get_detail_height(),
                    ),
                );
            }
            let view = l.views.get(raw).copied().unwrap_or((0., 0.5, 0.5, 0, 0));
            l.path = Some(raw.to_owned());
            ui.invoke_restore_view(view.0, view.1, view.2, view.3, view.4);
            ui.set_zoom_ready(false);
            ui.set_zoom_before_ready(false);
            ui.set_zoom_image(slint::Image::default());
            ui.set_zoom_before_image(slint::Image::default());
            l.zoom_draw = None;
            l.before_draw = None;
        }
        let mut l = self.loupe.borrow_mut();
        l.serial += 1;
        l.idle_since = None;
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

    pub(super) fn receive_loupe(
        &self,
        token: u64,
        result: Result<(Texture, Arc<PhotoFrame>), String>,
    ) {
        let mut l = self.loupe.borrow_mut();
        if !l.pending.as_ref().is_some_and(|(id, _)| *id == token) {
            return;
        }
        let (_, state) = l.pending.take().unwrap();
        let is_baseline = self
            .inner
            .borrow()
            .history
            .as_ref()
            .is_some_and(|h| same_frame(&h.initial(), &state));
        match result {
            Ok((source, photo)) => {
                eprintln!(
                    "Loupe full resolution: {}x{}",
                    source.width(),
                    source.height()
                );
                if l.renderer.is_none() {
                    l.renderer = lens::prepared_loupe();
                }
                let frame = FullFrame {
                    token,
                    state,
                    texture: source,
                    photo,
                };
                if is_baseline {
                    l.baseline = Some(frame);
                } else {
                    l.source = Some(frame);
                }
                l.draw = None;
            }
            Err(error) => {
                eprintln!("Loupe render: {error}");
                l.failed = Some(state);
            }
        }
    }

    pub(super) fn full_photo(&self) -> Option<Arc<PhotoFrame>> {
        let ui = self.ui.upgrade()?;
        if !ui.get_zoomed() || !ui.get_zoom_ready() {
            return None;
        }
        let inner = self.inner.try_borrow().ok()?;
        let state = if ui.get_before_view() {
            inner.history.as_ref()?.initial()
        } else {
            inner.shown_state.clone()?
        };
        let l = self.loupe.try_borrow().ok()?;
        l.source
            .as_ref()
            .filter(|f| same_frame(&f.state, &state))
            .or_else(|| l.baseline.as_ref().filter(|f| same_frame(&f.state, &state)))
            .map(|f| f.photo.clone())
    }

    pub(super) fn update_loupe(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        // A restored zoom view may already have dimensions but no texture.
        // Give the Fit analysis and foreground edits first use of the bridge.
        let prefetch = ui.get_has_image() && crate::library_viewport::has_shared_device()
            && self.loupe.try_borrow().is_ok_and(|l| !l.skip_prefetch
                && (ui.get_detail_width() == 0 || (l.baseline.is_none() && l.source.is_none())));
        if !ui.get_loupe_active() && !ui.get_zoomed() && !prefetch {
            return;
        }
        let Ok(inner) = self.inner.try_borrow() else {
            return;
        };
        if inner.history.is_none() || inner.shell.loading() {
            return;
        }
        if !ui.get_loupe_active() && !ui.get_zoomed() {
            let Ok(mut l) = self.loupe.try_borrow_mut() else { return };
            if !inner.gate.settled() || !inner.shell.harmony.eligible
                || inner.shell.harmony.measuring_advice() || ui.get_harmony_previewing()
            {
                l.idle_since = None;
                return;
            }
            if l.idle_since.get_or_insert_with(std::time::Instant::now).elapsed()
                < std::time::Duration::from_millis(180) { return; }
        }
        let baseline = inner.history.as_ref().map(|h| h.initial());
        let state = if ui.get_before_view() {
            // The baseline is captured in the loaded before snapshot.
            inner.history.as_ref().map(|h| h.initial())
        } else {
            inner.shown_state.clone()
        };
        drop(inner);
        let Some(state) = state else { return };
        let Ok(mut l) = self.loupe.try_borrow_mut() else {
            return;
        };
        let scale = ui.get_device_scale().max(0.1);
        let top = if ui.get_wide() { 0. } else { 44. };
        let placement = if ui.get_loupe_active() {
            let placement = lens::place(
                [
                    ui.get_loupe_stage_w() * scale,
                    (ui.get_loupe_stage_h() - top).max(1.) * scale,
                ],
                [
                    ui.get_loupe_pointer_x() * scale,
                    (ui.get_loupe_pointer_y() - top) * scale,
                ],
                ui.get_loupe_size() as u32,
                l.placement,
            );
            l.placement = Some(placement);
            ui.set_loupe_x(placement.x / scale);
            ui.set_loupe_y(placement.y / scale + top);
            ui.set_loupe_extent(lens::extent(placement.diameter) as f32 / scale);
            Some(placement)
        } else {
            None
        };
        let cached = l
            .source
            .as_ref()
            .filter(|f| same_frame(&f.state, &state))
            .or_else(|| l.baseline.as_ref().filter(|f| same_frame(&f.state, &state)))
            .map(|f| (f.token, f.texture.clone()));
        let Some((token, source)) = cached else {
            ui.set_loupe_ready(false);
            ui.set_zoom_ready(false);
            if l.failed.as_ref().is_some_and(|s| same_frame(s, &state)) {
                ui.set_loupe_status("Detail unavailable".into());
            } else {
                ui.set_loupe_status("Loading detail…".into());
                if l.pending.is_none() && crate::library_viewport::has_shared_device() {
                    l.serial += 1;
                    let token = l.serial;
                    l.pending = Some((token, state.clone()));
                    let _ = self.worker.tx.send(Req::Loupe {
                        token,
                        state: Box::new(state),
                    });
                }
            }
            return;
        };
        if ui.get_detail_width() != source.width() as i32
            || ui.get_detail_height() != source.height() as i32
        {
            ui.invoke_detail_arrived(source.width() as i32, source.height() as i32);
        }
        if ui.get_zoomed() {
            let rect = [
                (ui.get_photo_x() - ui.get_stage_left()) * scale,
                (ui.get_photo_y() - ui.get_stage_top()) * scale,
                ui.get_photo_w() * scale,
                ui.get_photo_h() * scale,
            ];
            let size = [
                (ui.get_loupe_stage_w() * scale).round().max(1.) as u32,
                (ui.get_loupe_stage_h() * scale).round().max(1.) as u32,
            ];
            if l.zoom_renderer.is_none() {
                let Some(renderer) = lens::prepared_zoom() else { return; };
                l.zoom_renderer = Some(renderer);
            }
            let clipping = ui.get_clipping_on() && !ui.get_before_view() && state.sharpening_preview().is_none();
            let key = (token, rect, size, clipping);
            if l.zoom_draw != Some(key) {
                match l
                    .zoom_renderer
                    .as_ref()
                    .unwrap()
                    .render_zoom(&source, size, rect, clipping)
                    .and_then(|t| slint::Image::try_from(t).map_err(|e| format!("{e:?}")))
                {
                    Ok(image) => {
                        ui.set_zoom_image(image);
                        ui.set_zoom_ready(true);
                        l.zoom_draw = Some(key);
                    }
                    Err(e) => {
                        eprintln!("Zoom: {e}");
                        ui.set_zoom_ready(false);
                    }
                }
            } else {
                ui.set_zoom_ready(true);
            }
            if ui.get_split_active() && !ui.get_before_view() {
                if let Some(frame) = l.baseline.as_ref() {
                    let key = (frame.token, rect, size);
                    if l.before_draw != Some(key) {
                        if let Ok(image) = l
                            .zoom_renderer
                            .as_ref()
                            .unwrap()
                            .render_zoom(&frame.texture, size, rect, false)
                            .and_then(|t| slint::Image::try_from(t).map_err(|e| format!("{e:?}")))
                        {
                            ui.set_zoom_before_image(image);
                            ui.set_zoom_before_ready(true);
                            l.before_draw = Some(key);
                        }
                    }
                } else if let Some(state) = baseline {
                    if l.pending.is_none()
                        && !l.failed.as_ref().is_some_and(|s| same_frame(s, &state))
                    {
                        l.serial += 1;
                        let token = l.serial;
                        l.pending = Some((token, state.clone()));
                        let _ = self.worker.tx.send(Req::Loupe {
                            token,
                            state: Box::new(state),
                        });
                    }
                }
            }
        }
        let Some(placement) = placement else { return };
        let at = [ui.get_loupe_photo_x(), ui.get_loupe_photo_y()];
        let clipping = ui.get_clipping_on() && !ui.get_before_view() && state.sharpening_preview().is_none();
        let key = (token, at, placement.diameter, clipping, ui.get_surround());
        if l.draw == Some(key) {
            ui.set_loupe_ready(true);
            return;
        }
        if l.renderer.is_none() {
            let Some(renderer) = lens::prepared_loupe() else { return; };
            l.renderer = Some(renderer);
        }
        match l
            .renderer
            .as_ref()
            .unwrap()
            .render(&source, at, placement.diameter, clipping, ui.get_surround())
            .and_then(|texture| slint::Image::try_from(texture).map_err(|e| format!("{e:?}")))
        {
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
