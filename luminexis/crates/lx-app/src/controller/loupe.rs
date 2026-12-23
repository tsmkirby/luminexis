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
    region: Option<crate::worker::DetailRegion>,
}

#[derive(Default)]
pub(super) struct Loupe {
    serial: u64,
    idle_since: Option<std::time::Instant>,
    skip_prefetch: bool,
    pending: Option<(u64, SemanticState, Option<crate::worker::DetailView>)>,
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

/// The Zoom or Loupe view the worker should render, from the UI's own state.
/// The photo rectangle is not used: on the first zoom the UI has no
/// full-resolution extent yet, and the region must still be exact.
fn detail_view(ui: &MainWindow) -> Option<crate::worker::DetailView> {
    if !ui.get_zoomed() && !ui.get_loupe_active() {
        return None;
    }
    if ui.get_loupe_active() && !ui.get_zoomed() {
        return Some(crate::worker::DetailView {
            loupe: Some([ui.get_loupe_photo_x().clamp(0.0, 1.0), ui.get_loupe_photo_y().clamp(0.0, 1.0)]),
            center: [0.5, 0.5],
            scale: 1.0,
            stage: [crate::worker::LOUPE_PIXELS as f32; 2],
        });
    }
    let scale = ui.get_device_scale().max(0.1);
    Some(crate::worker::DetailView {
        loupe: None,
        center: [ui.get_zoom_center_x().clamp(0.0, 1.0), ui.get_zoom_center_y().clamp(0.0, 1.0)],
        scale: ui.get_actual_zoom() * scale,
        stage: [ui.get_loupe_stage_w() * scale, ui.get_loupe_stage_h() * scale],
    })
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
        result: Result<(Texture, Arc<PhotoFrame>, Option<crate::worker::DetailRegion>), String>,
    ) {
        let mut l = self.loupe.borrow_mut();
        if !l.pending.as_ref().is_some_and(|(id, _, _)| *id == token) {
            return;
        }
        let (_, state, _view) = l.pending.take().unwrap();
        let is_baseline = self
            .inner
            .borrow()
            .history
            .as_ref()
            .is_some_and(|h| same_frame(&h.initial(), &state));
        match result {
            Ok((source, photo, region)) => {
                if l.renderer.is_none() {
                    l.renderer = lens::prepared_loupe();
                }
                let frame = FullFrame {
                    token,
                    state: state.clone(),
                    texture: source,
                    photo,
                    region,
                };
                let slot = if is_baseline { &mut l.baseline } else { &mut l.source };
                // A later visible-region render must not drop a full-resolution
                // frame of the same edit. Zoom, pan and before/after crop that
                // full frame without another graph run.
                let keep_full = frame.region.is_some()
                    && slot.as_ref().is_some_and(|old| {
                        old.region.is_none() && same_frame(&old.state, &frame.state)
                    });
                if !keep_full {
                    *slot = Some(frame);
                }
                // A visible-region render already knows the full photo extent:
                // its pixel size divided by the normalized crop. Publish that
                // extent so the region can serve Zoom before the full frame
                // prefetch finishes. Without this, `serves` rejects every
                // region while detail-width is still 0 and first Zoom never
                // becomes ready.
                if let Some(ui) = self.ui.upgrade() {
                    if let Some(frame) = slot.as_ref() {
                        let (full_w, full_h) = if let Some(region) = frame.region {
                            (
                                (frame.photo.w as f32 / region.norm[2].max(1e-4)).round().max(1.0) as i32,
                                (frame.photo.h as f32 / region.norm[3].max(1e-4)).round().max(1.0) as i32,
                            )
                        } else {
                            (frame.photo.w as i32, frame.photo.h as i32)
                        };
                        if ui.get_detail_width() != full_w || ui.get_detail_height() != full_h {
                            ui.invoke_detail_arrived(full_w, full_h);
                        }
                    }
                }
                l.draw = None;
            }
            Err(error) if error.contains("superseded") => {
                l.idle_since = None;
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
            && self.loupe.try_borrow().is_ok_and(|l| {
                let have_full = l.source.as_ref().is_some_and(|f| f.region.is_none())
                    || l.baseline.as_ref().is_some_and(|f| f.region.is_none());
                !l.skip_prefetch && (!have_full || ui.get_detail_width() == 0)
            });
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
            let have_full = self.loupe.try_borrow().is_ok_and(|l| {
                l.source.as_ref().is_some_and(|f| f.region.is_none())
                    || l.baseline.as_ref().is_some_and(|f| f.region.is_none())
            });
            // GPU: the first full frame starts as soon as Fit is shown.
            // CPU full develop is slower than a zoom region, so CPU keeps
            // the idle wait. After a full frame exists, both wait until Fit
            // is idle so a slider drag is not interleaved with another graph.
            let cpu = std::env::var("LX_GPU").as_deref() == Ok("off");
            if cpu || have_full {
                let Ok(mut l) = self.loupe.try_borrow_mut() else { return };
                if !inner.gate.settled() {
                    l.idle_since = None;
                    return;
                }
                if l.idle_since.get_or_insert_with(std::time::Instant::now).elapsed()
                    < std::time::Duration::from_millis(180)
                {
                    return;
                }
            }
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
        let wanted_view = detail_view(&ui);
        // The full photo extent in pixels, once any full-resolution frame has
        // reported it. Until then only a full frame can serve a view.
        let known_extent = (ui.get_detail_width() > 0 && ui.get_detail_height() > 0)
            .then(|| [ui.get_detail_width() as f32, ui.get_detail_height() as f32]);
        let wanted_visible = wanted_view.zip(known_extent).map(|(view, full)| view.visible(full));
        // A full-resolution frame serves every zoom; a visible-region frame
        // serves its own region and any view it already contains.
        let serves = |frame: &FullFrame| {
            same_frame(&frame.state, &state)
                && match (&frame.region, wanted_visible) {
                    (None, _) => true,
                    (Some(_), None) => true,
                    (Some(region), Some(visible)) => region.contains(visible),
                }
        };
        let full_ready = l.source.as_ref().is_some_and(|f| f.region.is_none() && same_frame(&f.state, &state))
            || l.baseline.as_ref().is_some_and(|f| f.region.is_none() && same_frame(&f.state, &state));
        if l.pending.as_ref().is_some_and(|(_, pending_state, _)| !same_frame(pending_state, &state)) {
            l.pending = None;
        }
        // A prefetched full-resolution frame already contains every visible
        // Zoom/Loupe pixel. Crop it in the existing lens renderer.
        let cached = l
            .source
            .as_ref()
            .filter(|f| serves(f))
            .or_else(|| l.baseline.as_ref().filter(|f| serves(f)))
            .map(|f| (f.token, f.texture.clone(), f.region));
        let Some((token, source, source_region)) = cached else {
            ui.set_loupe_ready(false);
            ui.set_zoom_ready(false);
            if l.failed.as_ref().is_some_and(|s| same_frame(s, &state)) {
                ui.set_loupe_status("Detail unavailable".into());
            } else {
                ui.set_loupe_status("Loading detail…".into());
                let cpu = std::env::var("LX_GPU").as_deref() == Ok("off");
                // CPU full-frame develop is slower than a visible-region
                // render. If Zoom starts before the prefetch finishes, show
                // the region and leave the full frame for later.
                if cpu
                    && ui.get_zoomed()
                    && !ui.get_loupe_active()
                    && l.pending.as_ref().is_some_and(|(_, _, view)| view.is_none())
                {
                    l.pending = None;
                }
                if l.pending.is_none() && crate::library_viewport::has_shared_device() {
                    l.serial += 1;
                    let token = l.serial;
                    let request_view = if ui.get_loupe_active() {
                        None
                    } else if ui.get_zoomed() && (cpu || ui.get_detail_width() > 0) {
                        wanted_view
                    } else {
                        None
                    };
                    l.pending = Some((token, state.clone(), request_view));
                    let _ = self.worker.tx.send(Req::Loupe {
                        token,
                        state: Box::new(state),
                        view: request_view,
                    });
                }
            }
            return;
        };
        // A visible-region render is already the stage image. Navigator and
        // sampling stay on the full-resolution photo size from the last full frame.
        let source_full = source_region.is_none();
        let view_frame = ui.get_zoomed() && !source_full;
        if source_full
            && (ui.get_detail_width() != source.width() as i32
                || ui.get_detail_height() != source.height() as i32)
        {
            ui.invoke_detail_arrived(source.width() as i32, source.height() as i32);
        }
        if ui.get_zoomed() {
            let size = [
                (ui.get_loupe_stage_w() * scale).round().max(1.) as u32,
                (ui.get_loupe_stage_h() * scale).round().max(1.) as u32,
            ];
            // The stage shows the part of the resident frame under it. A
            // visible-region render covers exactly its own photo region, so the
            // rect is that sub-rectangle in source texels.
            let photo_rect = [
                (ui.get_photo_x() - ui.get_stage_left()) * scale,
                (ui.get_photo_y() - ui.get_stage_top()) * scale,
                ui.get_photo_w() * scale,
                ui.get_photo_h() * scale,
            ];
            let region_rect = |region: &crate::worker::DetailRegion, region_w: f32, region_h: f32| {
                // Pan can stay inside the rendered margin. Crop the current
                // view, not the visible rect stored when the region arrived.
                let [vx, vy, vw, vh] = wanted_visible.unwrap_or(region.visible);
                let [nx, ny, nw, nh] = region.norm;
                [
                    ((vx - nx) / nw * region_w).max(0.0),
                    ((vy - ny) / nh * region_h).max(0.0),
                    (vw / nw * region_w).min(region_w),
                    (vh / nh * region_h).min(region_h),
                ]
            };
            let rect = if let (true, Some(region)) = (view_frame, source_region) {
                region_rect(&region, source.width() as f32, source.height() as f32)
            } else {
                photo_rect
            };
            if l.zoom_renderer.is_none() {
                if lens::prepared_zoom().is_none() {
                    if let Some(core) = crate::library_viewport::engine_core() {
                        lens::prepare_renderers(core);
                    }
                }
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
                        // Pan and split crop a full-resolution frame. A visible
                        // region render is already full resolution for the
                        // pixels it covers, so it is ready on its own.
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
            // Prepare the full frame in the background so pan, split and the
            // navigator become exact, and the next edit reuses it.
            let cpu = std::env::var("LX_GPU").as_deref() == Ok("off");
            if !cpu && !source_full && !full_ready && l.pending.is_none()
                && crate::library_viewport::has_shared_device()
            {
                l.serial += 1;
                let token = l.serial;
                l.pending = Some((token, state.clone(), None));
                let _ = self.worker.tx.send(Req::Loupe {
                    token,
                    state: Box::new(state.clone()),
                    view: None,
                });
            }
            if ui.get_split_active() && !ui.get_before_view() {
                if let Some(frame) = l.baseline.as_ref().filter(|f| f.region.is_none() || serves(f)) {
                    let before_rect = if let Some(region) = frame.region {
                        region_rect(
                            &region,
                            frame.texture.width() as f32,
                            frame.texture.height() as f32,
                        )
                    } else {
                        photo_rect
                    };
                    let key = (frame.token, before_rect, size);
                    if l.before_draw != Some(key) {
                        if let Ok(image) = l
                            .zoom_renderer
                            .as_ref()
                            .unwrap()
                            .render_zoom(&frame.texture, size, before_rect, false)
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
                        let request_view = if source_full || ui.get_loupe_active() {
                            None
                        } else {
                            wanted_view
                        };
                        l.pending = Some((token, state.clone(), request_view));
                        let _ = self.worker.tx.send(Req::Loupe {
                            token,
                            state: Box::new(state),
                            view: request_view,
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
