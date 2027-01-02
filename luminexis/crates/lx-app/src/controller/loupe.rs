use super::{Controller, Req, SemanticState, same_frame, settings};
use crate::worker::PhotoFrame;
use crate::{MainWindow, loupe as lens};
use slint::ComponentHandle;
use slint::wgpu_30::wgpu::Texture;
use std::rc::Rc;
use std::sync::Arc;

struct FullFrame {
    token: u64,
    live_overlay: bool,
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
    initial_extent: Option<(u32, u32)>,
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
            stage: [ui.get_loupe_size().max(1) as f32; 2], zooming: false, live: false,
        });
    }
    let scale = ui.get_device_scale().max(0.1);
    Some(crate::worker::DetailView {
        loupe: None,
        center: [ui.get_zoom_center_x().clamp(0.0, 1.0), ui.get_zoom_center_y().clamp(0.0, 1.0)],
        scale: ui.get_actual_zoom(),
        stage: [ui.get_loupe_stage_w() * scale, ui.get_loupe_stage_h() * scale], zooming: false, live: false,
    })
}

// The pixel picker requires the entire native-resolution image.
fn full_resolution(region: Option<crate::worker::DetailRegion>) -> bool {
    region.is_none()
}

fn serves_view(region: Option<crate::worker::DetailRegion>, view: Option<crate::worker::DetailView>,
    visible: Option<[f32; 4]>, simultaneous: bool) -> bool
{
    let Some(region) = region else { return true };
    if simultaneous { return false; }
    if let Some(bounds) = region.scaled {
        // A larger picture of the same edit shrinks; a smaller one never stretches.
        return view.and_then(|v| v.bounds(region.extent))
            .is_some_and(|[w, h]| bounds[0] >= w && bounds[1] >= h);
    }
    visible.is_some_and(|v| region.contains(v))
}

fn region_rect([x, y, w, h]: [f32; 4], [u, v, du, dv]: [f32; 4]) -> [f32; 4] {
    [x + u * w, y + v * h, du * w, dv * h]
}

#[test]
fn resident_detail_serves_wheel_steps_and_scaled_frames_shrink_but_never_stretch() {
    let extent = [6000, 4000];
    let visible = Some([0.4, 0.4, 0.2, 0.2]);
    let scaled = crate::worker::DetailRegion {
        norm: [0., 0., 1., 1.], visible: visible.unwrap(), extent, scaled: Some([3000, 2000]), estimated: false,
    };
    for scale in [0.4, 0.5, 0.6, 1., 1.2] {
        let view = Some(crate::worker::DetailView { loupe: None, center: [0.5; 2], scale, stage: [800.; 2], zooming: false, live: false });
        assert!(serves_view(None, view, visible, false));
        assert!(serves_view(Some(crate::worker::DetailRegion { scaled: None, ..scaled }), view, visible, false));
        assert_eq!(serves_view(Some(scaled), view, visible, false), scale <= 0.5);
    }
    // Zooming renders with headroom, slider drags at the exact size.
    let view = |scale, zooming| crate::worker::DetailView { loupe: None, center: [0.5; 2], scale, stage: [800.; 2], zooming, live: false };
    assert_eq!(view(0.4, false).render_bounds(extent), Some([2400, 1600]));
    assert_eq!(view(0.4, true).render_bounds(extent), Some([3600, 2400]));
    assert_eq!(view(0.6, true).render_bounds(extent), Some([3600, 2400]));
    assert_eq!(view(1.0, true).render_bounds(extent), None);
    assert!(!serves_view(Some(scaled), None, None, false));
}

#[test]
#[ignore = "long offscreen zoom drag with LX_CA_PHOTO"]
fn zoom_drag_refreshes_and_restores_instruments() {
    use std::time::{Duration, Instant};
    const WAIT: Duration = Duration::from_secs(120);
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let digest = lx_library::hash_file(&path).unwrap();
    let h = crate::headless::GpuHeadless::new().unwrap();
    h.ui.set_reduce_motion(true);
    h.load_and_wait(&path, WAIT).unwrap();
    let exposure = crate::controller::control_index(lx_semantic::ControlId::Exposure);
    let ready = |h: &crate::headless::GpuHeadless| h.ctrl.settled() && h.ui.get_zoom_ready();
    let settled = |h: &crate::headless::GpuHeadless| ready(h) && h.ctrl.live_instruments_current();
    let plots = || [h.ui.get_tone_density(), h.ui.get_hue_density(), h.ui.get_wheel_image()]
        .map(|img| img.to_rgba8().unwrap().as_bytes().to_vec());
    let snapshot = || {
        assert!(!h.ui.get_showing_drag_overview());
        let l = h.ctrl.loupe.borrow();
        let token = l.zoom_draw.unwrap().0;
        let frame = [&l.source, &l.baseline].into_iter().flatten().find(|f| f.token == token).unwrap();
        let detail = frame.photo.linear();
        let i = h.ctrl.inner.borrow();
        let nav = i.shell.live_pixels.as_ref().unwrap();
        assert!(i.live_img.as_ref() == Some(&h.ui.get_canvas_image()));
        (plots(), nav.as_bytes().to_vec(), detail)
    };
    h.ctrl.control_commit(exposure, 0.35);
    h.wait(WAIT, |h| h.ctrl.settled() && h.ctrl.live_instruments_current()).unwrap();
    h.ui.invoke_zoom_to(1., h.ui.get_loupe_stage_w()/2., h.ui.get_loupe_stage_h()/2.);
    h.repaint().unwrap();
    h.wait(WAIT, settled).unwrap();
    let reference = snapshot();
    h.ctrl.control_commit(exposure, 0.);
    h.wait(WAIT, settled).unwrap();
    let mut previous = h.ui.get_tone_density();
    let mut nav = h.ui.get_drag_overview();
    let mut changes = 0;
    let mut maps = 0;
    let start = Instant::now();
    let mut n = 0;
    while start.elapsed() < Duration::from_secs(4) {
        // Never repeat a value. A short cycle can line up with the refresh
        // interval, and equal pictures then look like missing updates.
        h.ctrl.control_live(exposure, (n as f64 * 0.381_966).fract() * 1.5 - 0.6);
        h.wait(WAIT, ready).unwrap();
        h.repaint().unwrap();
        let current = h.ui.get_tone_density();
        if current != previous && current.to_rgba8().unwrap().as_bytes() != previous.to_rgba8().unwrap().as_bytes() {
            changes += 1;
            previous = current;
        }
        if h.ui.get_showing_drag_overview() && h.ui.get_drag_overview() != nav {
            maps += 1;
            nav = h.ui.get_drag_overview();
            assert!(nav.size().width <= 768 && nav.size().height <= 768);
            assert!(nav != h.ui.get_canvas_image());
        }
        n += 1;
    }
    let seconds = start.elapsed().as_secs_f64();
    eprintln!("{n} steps in {seconds:.2}s, {changes} histogram changes, {maps} Navigator updates");
    h.ctrl.control_commit(exposure, 0.35);
    h.wait(WAIT, settled).unwrap();
    let after = snapshot();
    assert!(reference.0 == after.0, "instrument pixels");
    assert!(reference.1 == after.1, "Navigator pixels");
    assert_eq!((reference.2.w,reference.2.h), (after.2.w,after.2.h));
    assert!(reference.2.data.iter().zip(&after.2.data).all(|(a,b)| a.to_bits() == b.to_bits()), "detail pixels");
    assert_eq!(digest, lx_library::hash_file(&path).unwrap());
    assert!(changes.min(maps) as f64 >= (seconds * 3.).floor(), "live refresh cadence");
}

#[test]
#[ignore = "offscreen app with LX_CA_PHOTO, above 16.8 megapixels"]
fn zoomed_mixer_drag_ends_on_the_exact_picture() {
    use std::time::Duration;
    const WAIT: Duration = Duration::from_secs(120);
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let h = crate::headless::GpuHeadless::new().unwrap();
    h.ui.set_reduce_motion(true);
    h.load_and_wait(&path, WAIT).unwrap();
    let index = crate::controller::control_index;
    let blue = lx_semantic::mixer::index(lx_semantic::mixer::MixerId::new(
        lx_semantic::mixer::Band::Blue, lx_semantic::mixer::MixerChannel::Sat));
    h.ctrl.mixer_commit(blue, 60.);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ctrl.control_commit(index(lx_semantic::ControlId::Clarity), 60.);
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ui.invoke_zoom_to(1., h.ui.get_loupe_stage_w() / 2., h.ui.get_loupe_stage_h() / 2.);
    h.repaint().unwrap();
    let ready = |h: &crate::headless::GpuHeadless| h.ctrl.settled() && h.ui.get_zoom_ready();
    h.wait(WAIT, ready).unwrap();
    let shown = || {
        let l = h.ctrl.loupe.borrow();
        let token = l.zoom_draw.unwrap().0;
        let frame = [&l.source, &l.baseline].into_iter().flatten().find(|f| f.token == token).unwrap();
        (frame.region.unwrap().estimated, frame.photo.linear())
    };
    let exposure = index(lx_semantic::ControlId::Exposure);
    let (estimated, before) = shown();
    assert!(!estimated);
    for value in [0.2, 0.4, 0.] {
        h.ctrl.control_live(exposure, value);
        h.wait(WAIT, ready).unwrap();
        h.repaint().unwrap();
        assert!(shown().0, "a moving slider at {value}");
    }
    h.ctrl.control_commit(exposure, 0.);
    h.wait(WAIT, |h| ready(h) && !shown().0).unwrap();
    assert!(before.data == shown().1.data, "the picture after the drag");
}

/// Alone and with Dehaze, whose exact picture is the whole photo.
#[test]
#[ignore = "offscreen app with LX_CA_PHOTO and LX_TEST_RENDER_ENGINE=native-vulkan"]
fn zoomed_defringe_drag_ends_on_the_exact_picture() {
    assert!(std::env::var("LX_TEST_RENDER_ENGINE").is_ok_and(|e| e == "native-vulkan"), "requires the GPU engine");
    check_zoomed_defringe_drag();
}

#[test]
#[ignore = "offscreen app with LX_CA_PHOTO and LX_TEST_RENDER_ENGINE=native-cpu"]
fn zoomed_defringe_drag_cpu_ends_on_the_exact_picture() {
    assert!(std::env::var("LX_TEST_RENDER_ENGINE").is_ok_and(|e| e == "native-cpu"));
    check_zoomed_defringe_drag();
}

fn check_zoomed_defringe_drag() {
    use std::time::Duration;
    use lx_semantic::ControlId;
    const WAIT: Duration = Duration::from_secs(120);
    let path = std::path::PathBuf::from(std::env::var_os("LX_CA_PHOTO").unwrap());
    let h = crate::headless::GpuHeadless::new().unwrap();
    h.ui.set_reduce_motion(true);
    h.load_and_wait(&path, WAIT).unwrap();
    h.ctrl.edit(|state| state.enable_defringe(true));
    h.wait(WAIT, |h| h.ctrl.settled()).unwrap();
    h.ui.invoke_zoom_to(1., h.ui.get_loupe_stage_w() / 2., h.ui.get_loupe_stage_h() / 2.);
    h.repaint().unwrap();
    let ready = |h: &crate::headless::GpuHeadless| h.ctrl.settled() && h.ui.get_zoom_ready();
    let shown = || {
        let l = h.ctrl.loupe.borrow();
        let token = l.zoom_draw.unwrap().0;
        let frame = [&l.source, &l.baseline].into_iter().flatten().find(|f| f.token == token).unwrap();
        (frame.region.is_some_and(|r| r.estimated), frame.photo.linear())
    };
    let exposure = crate::controller::control_index(ControlId::Exposure);
    for dehaze in [0., 40.] {
        h.ctrl.control_commit(crate::controller::control_index(ControlId::Dehaze), dehaze);
        h.ctrl.control_commit(exposure, 0.);
        h.wait(WAIT, |h| ready(h) && !shown().0).unwrap();
        let before = shown().1;
        for value in [0.2, 0.4, 0.] {
            h.ctrl.control_live(exposure, value);
            h.wait(WAIT, ready).unwrap();
            h.repaint().unwrap();
            // The start of the drag is still the exact picture of that edit.
            assert!(value == 0. || shown().0, "Dehaze {dehaze}, a moving slider at {value}");
        }
        h.ctrl.control_commit(exposure, 0.);
        h.wait(WAIT, |h| ready(h) && !shown().0).unwrap();
        assert!(before.data == shown().1.data, "Dehaze {dehaze}, the picture after the drag");
    }
}

#[test]
fn before_and_picker_reject_both_kinds_of_preview() {
    let mut region = crate::worker::DetailRegion {
        norm: [0., 0., 1., 1.], visible: [0., 0., 1., 1.],
        extent: [6000, 4000], scaled: Some([3000, 2000]), estimated: false,
    };
    assert!(!full_resolution(Some(region)));
    region.scaled = None;
    assert!(!full_resolution(Some(region)));
    assert!(full_resolution(None));
}

#[test]
fn zoom_region_preserves_the_panned_photo_position() {
    assert_eq!(region_rect([-300., -200., 800., 600.], [0.25, 0.25, 0.5, 0.5]),
        [-100., -50., 400., 300.]);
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

    pub(super) fn set_loupe_prefetch(&self, enabled: bool, extent: Option<(u32, u32)>) {
        let mut l = self.loupe.borrow_mut();
        l.skip_prefetch = !enabled;
        l.initial_extent = extent;
        drop(l);
        // The first wheel step needs the true Fit scale before zoom-step
        // computes its anchor. Slint otherwise starts with a provisional 20%.
        if let Some((w, h)) = extent && let Some(ui) = self.ui.upgrade()
            && ui.get_detail_width() == 0
        {
            ui.invoke_detail_arrived(w as i32, h as i32);
        }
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

    // A pending AI edit and its completed picture have the same semantic state.
    // Retire detail frames and tokens without disturbing the chosen zoom or pan.
    pub(super) fn invalidate_ai_detail(&self, ui: &MainWindow) {
        self.worker.detail.bump();
        let mut l = self.loupe.borrow_mut();
        l.serial += 1;
        l.pending = None;
        l.source = None;
        l.baseline = None;
        l.failed = None;
        l.draw = None;
        l.zoom_draw = None;
        l.before_draw = None;
        drop(l);
        ui.set_loupe_ready(false);
        ui.set_zoom_ready(false);
        ui.set_zoom_before_ready(false);
    }

    pub(super) fn reset_loupe(&self, raw: &std::path::Path) {
        self.worker.detail.bump();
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
            ui.set_zoom_shown(false);
            ui.set_zoom_before_ready(false);
            ui.set_zoom_image(slint::Image::default());
            ui.set_zoom_before_image(slint::Image::default());
            l.zoom_draw = None;
            l.before_draw = None;
        }
        let mut l = self.loupe.borrow_mut();
        l.serial += 1;
        l.initial_extent = None;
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
                    live_overlay: _view.is_some_and(|v| v.live) && crate::masks::DeviceCoverage::supports(&state),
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
                // A scaled crop can lose pixels to rounding. Use the original
                // extent rather than reconstructing it from the texture.
                if let Some(ui) = self.ui.upgrade() {
                    if let Some(frame) = slot.as_ref() {
                        let (full_w, full_h) = if let Some(region) = frame.region {
                            (region.extent[0] as i32, region.extent[1] as i32)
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
                drop(l);
                if self.inner.borrow().deferred_fit.is_some() {
                    self.sync_render(true, std::time::Instant::now());
                }
            }
        }
    }

    /// A full-size picture of the opened or edited photo is ready. The photo's
    /// size is known earlier, so it does not say this.
    #[doc(hidden)]
    pub fn full_size_ready(&self) -> bool {
        let l = self.loupe.borrow();
        [&l.source, &l.baseline].into_iter().flatten().any(|f| full_resolution(f.region))
    }

    /// The texture actually placed on stage, including a partial 1:1 window.
    pub(super) fn picker_detail(&self) -> Option<(Arc<PhotoFrame>, [f32; 4])> {
        let l = self.loupe.try_borrow().ok()?;
        let token = l.zoom_draw?.0;
        let frame = [&l.source, &l.baseline].into_iter().flatten().find(|f| f.token == token)?;
        Some((frame.photo.clone(), frame.region.map_or([0., 0., 1., 1.], |r| r.norm)))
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
            .filter(|f| full_resolution(f.region) && same_frame(&f.state, &state))
            .or_else(|| l.baseline.as_ref().filter(|f| full_resolution(f.region) && same_frame(&f.state, &state)))
            .map(|f| f.photo.clone())
    }

    pub(super) fn update_loupe(&self) {
        if crate::library_viewport::check_shared_device().is_err() { return; }
        let Some(ui) = self.ui.upgrade() else { return };
        // A restored zoom view may already have dimensions but no texture.
        // Give the Fit analysis and foreground edits first use of the bridge.
        // The Crop panel shows the whole photo and needs the worker itself.
        let prefetch = ui.get_has_image() && !ui.get_geometry_open() && crate::library_viewport::has_shared_device()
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
        // Release can require a new Fit while the final detail is already
        // on stage. Don't replace it with the previous Fit's edit.
        if !inner.gate.settled() && ui.get_zoomed() && ui.get_zoom_shown()
            && !ui.get_zoom_ready() && !ui.get_before_view() {
            return;
        }
        if !ui.get_loupe_active() && !ui.get_zoomed() {
            // A requested zoom can resolve back to Fit after learning the
            // cropped extent. Do not queue a speculative full CPU Defringe
            // behind it: that would displace Fit's Dehaze checkpoint.
            if self.worker.cpu_only && inner.shown_state.as_ref().is_some_and(|s|
                s.defringe().active() && s.geometry().changes_pixels()) {
                return;
            }
            // Let the first pointer gesture request its actual window
            // before committing a speculative full-resolution graph.
            if !inner.gate.settled() || !inner.last_full {
                if let Ok(mut l) = self.loupe.try_borrow_mut() { l.idle_since = None; }
                return;
            }
            {
                let Ok(mut l) = self.loupe.try_borrow_mut() else { return };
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
            inner.deferred_fit.as_ref().map(|live| live.rendering.clone())
                .or_else(|| inner.shown_state.clone())
        };
        let live = inner.deferred_fit.is_some() && !ui.get_before_view();
        let editing = inner.deferred_fit.is_some() || !inner.gate.settled() || !inner.last_full;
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
        // Resolve Slint's pending pointer anchor before picking the first
        // window. Otherwise the worker renders the centre, then the anchor
        // moves outside its pan margin and requests a second graph.
        if ui.get_zoomed() && ui.get_detail_width() == 0
            && crate::worker::detail_region_eligible(&state)
            && let Some((w, h)) = l.initial_extent
        {
            ui.invoke_detail_arrived(w as i32, h as i32);
        }
        let wanted_view = detail_view(&ui).map(|view| crate::worker::DetailView { zooming: !editing, live, ..view });
        // The full photo extent in pixels, once any full-resolution frame has
        // reported it. Until then only a full frame can serve a view.
        let known_extent = (ui.get_detail_width() > 0 && ui.get_detail_height() > 0)
            .then(|| [ui.get_detail_width() as f32, ui.get_detail_height() as f32]);
        let wanted_visible = wanted_view.zip(known_extent).map(|(view, full)| view.visible(full));
        // A full-resolution frame serves every zoom; a visible-region frame
        // serves its own region and any view it already contains.
        let serves = |frame: &FullFrame| {
            same_frame(&frame.state, &state) && (live || (!frame.live_overlay && !frame.region.is_some_and(|r| r.estimated)))
                && serves_view(frame.region, wanted_view, wanted_visible, ui.get_zoomed() && ui.get_loupe_active())
        };
        // A prefetched full-resolution frame already contains every visible
        // Zoom/Loupe pixel. Crop it in the existing lens renderer.
        let cached = l
            .source
            .as_ref()
            .filter(|f| serves(f))
            .or_else(|| l.baseline.as_ref().filter(|f| serves(f)))
            .map(|f| (f.token, f.texture.clone(), f.region));
        let Some((token, source, source_region)) = cached else {
            // A cached foreground may have a split-view baseline in flight.
            // Only supersede it when the foreground itself needs a render.
            if l.pending.as_ref().is_some_and(|(_, pending, _)| !same_frame(pending, &state)) {
                self.worker.detail.bump();
                l.pending = None;
            }
            ui.set_loupe_ready(false);
            ui.set_zoom_ready(false);
            if l.failed.as_ref().is_some_and(|s| same_frame(s, &state)) {
                ui.set_loupe_status("Detail unavailable".into());
            } else {
                ui.set_loupe_status("Loading detail…".into());
                let region = wanted_view.filter(|v| (v.scale < 1. || crate::worker::detail_view_eligible(&state, v.live))
                    && !(ui.get_zoomed() && ui.get_loupe_active()));
                if region.is_some()
                    && l.pending.as_ref().is_some_and(|(_, _, view)| view.is_none())
                {
                    self.worker.detail.bump();
                    l.pending = None;
                }
                if l.pending.is_none() && crate::library_viewport::has_shared_device() {
                    l.serial += 1;
                    let token = l.serial;
                    let request_view = region;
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
            // zoom.wgsl consumes a destination rectangle in stage pixels.
            let photo_rect = [
                (ui.get_photo_x() - ui.get_stage_left()) * scale,
                (ui.get_photo_y() - ui.get_stage_top()) * scale,
                ui.get_photo_w() * scale,
                ui.get_photo_h() * scale,
            ];
            let actual_zoom = ui.get_actual_zoom();
            let place = |region: Option<crate::worker::DetailRegion>, texture: &Texture| {
                let rect = match region {
                    Some(region) if region.scaled.is_some()
                        && (texture.width() as f32 - photo_rect[2]).abs() <= 1.5
                        && (texture.height() as f32 - photo_rect[3]).abs() <= 1.5 =>
                        [photo_rect[0].round(), photo_rect[1].round(), texture.width() as f32, texture.height() as f32],
                    // A whole photo has norm 0, 0, 1, 1.
                    Some(region) => region_rect(photo_rect, region.norm),
                    None => photo_rect,
                };
                if actual_zoom == 1.0 { rect.map(f32::round) } else { rect }
            };
            let rect = place(source_region.filter(|_| view_frame), &source);
            if l.zoom_renderer.is_none() {
                if lens::prepared_zoom().is_none() {
                    if let Some(core) = crate::library_viewport::engine_core() {
                        let _ = crate::library_viewport::catch_shared_gpu(|| lens::prepare_renderers(core));
                    }
                }
                let Some(renderer) = lens::prepared_zoom() else { return; };
                l.zoom_renderer = Some(renderer);
            }
            let clipping = ui.get_clipping_on() && !ui.get_before_view() && state.sharpening_preview().is_none();
            let key = (token, rect, size, clipping);
            if l.zoom_draw != Some(key) {
                match crate::library_viewport::catch_shared_gpu(|| {
                    l.zoom_renderer
                        .as_ref()
                        .unwrap()
                        .render_zoom(&source, size, rect, clipping)
                })
                .map_err(|error| error)
                .and_then(|result| result)
                .and_then(|t| slint::Image::try_from(t).map_err(|e| format!("{e:?}")))
                {
                    Ok(image) => {
                        ui.set_zoom_image(image);
                        // Pan and split crop a full-resolution frame. A visible
                        // region render is already full resolution for the
                        // pixels it covers, so it is ready on its own.
                        ui.set_zoom_ready(true);
                        ui.set_zoom_shown(true);
                        l.zoom_draw = Some(key);
                        if ui.get_show_spots() { self.defer_spots(); }
                    }
                    Err(e) => {
                        eprintln!("Zoom: {e}");
                        ui.set_zoom_ready(false);
                    }
                }
            } else {
                ui.set_zoom_ready(true);
            }
            // A window already contains the exact view. Do not displace it
            // or block an edit with an unsolicited full graph while zoomed.
            if ui.get_split_active() && !ui.get_before_view() {
                let simultaneous = ui.get_loupe_active();
                if let Some(frame) = l.baseline.as_ref()
                    .filter(|f| serves_view(f.region, wanted_view, wanted_visible, simultaneous))
                {
                    let before_rect = place(frame.region, &frame.texture);
                    let key = (frame.token, before_rect, size);
                    if l.before_draw != Some(key) {
                        if let Ok(image) = crate::library_viewport::catch_shared_gpu(|| {
                            l.zoom_renderer
                                .as_ref()
                                .unwrap()
                                .render_zoom(&frame.texture, size, before_rect, false)
                        })
                        .map_err(|error| error)
                        .and_then(|result| result)
                        .and_then(|t| slint::Image::try_from(t).map_err(|e| format!("{e:?}")))
                        {
                            ui.set_zoom_before_image(image);
                            ui.set_zoom_before_ready(true);
                            l.before_draw = Some(key);
                        }
                    }
                } else if let Some(state) = baseline {
                    ui.set_zoom_before_ready(false);
                    l.before_draw = None;
                    if l.pending.is_none()
                        && !l.failed.as_ref().is_some_and(|s| same_frame(s, &state))
                    {
                        l.serial += 1;
                        let token = l.serial;
                        let request_view = wanted_view.filter(|v| !simultaneous
                            && (v.scale < 1. || crate::worker::detail_region_eligible(&state)));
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
        let mut at = [ui.get_loupe_photo_x(), ui.get_loupe_photo_y()];
        if let Some(region) = source_region {
            for axis in 0..2 {
                let full = region.extent[axis] as f32;
                let origin = (region.norm[axis] * full).round();
                let size = (region.norm[axis + 2] * full).round();
                at[axis] = ((at[axis] * full).floor() - origin + 0.5) / size;
            }
        }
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
        match crate::library_viewport::catch_shared_gpu(|| {
            l.renderer
                .as_ref()
                .unwrap()
                .render(&source, at, placement.diameter, clipping, ui.get_surround())
        })
        .map_err(|error| error)
        .and_then(|result| result)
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
