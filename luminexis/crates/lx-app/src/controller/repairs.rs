use super::*;
use crate::ai_repair as ai;
use std::sync::{atomic::AtomicBool, mpsc};

struct Job {
    stop: Arc<AtomicBool>,
    status: Arc<std::sync::Mutex<String>>,
    done: mpsc::Receiver<(Result<ai::Answers, String>, Option<&'static lx_ai::Model>)>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
struct Work {
    job: Option<Job>,
    pending: Option<Patch>,
    waiting: VecDeque<Patch>,
    sensor: std::sync::Weak<lx_pipe::raw_input::RawSource>,
    key: Option<u64>,
    license: Option<String>,
    consent: Option<String>,
    failed: bool,
    fallback: Vec<u64>,
    note: String,
}
fn method(m: Method) -> i32 {
    match m {
        Method::Heal => 0,
        Method::Clone => 1,
        Method::AiRemove => 3,
        _ => 2,
    }
}

use crate::worker::LightAutoReq;
use lx_semantic::retouch::{Method, Patch};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
};
type Pos = [f32; 2];

enum Drag {
    Draw(Patch),
    Move(Patch, Pos, bool),
}
#[derive(Default)]
pub(super) struct Panel {
    work: Work,
    brush: Patch,
    selected: Option<u64>,
    drag: Option<Drag>,
    map: Option<crate::masks::native::Registration>,
    registration: Option<(
        lx_semantic::geometry::Edit,
        lx_semantic::LensOptions,
        Option<[u8; 32]>,
    )>,
    queue: VecDeque<Patch>,
    current: Arc<AtomicU64>,
    live: bool,
    spots: Arc<AtomicU64>,
    outline: Rc<RefCell<Vec<Vec<Pos>>>>,
}

impl Controller {
    pub(super) fn wire_repairs(self: &Rc<Self>, ui: &MainWindow) {
        let c = self.clone();
        ui.on_refresh_spots(move || c.request_spots());
        let c = self.clone();
        ui.on_repair_action(move |a, i| c.repair_action(&a, i));
        let c = self.clone();
        ui.on_repair_value(move |i, v, end| c.repair_value(i, v, end));
        let c = self.clone();
        ui.on_repair_scale(move |x, y| {
            let panel = c.repairs.borrow();
            let Some(map) = &panel.map else { return 1. };
            let at = map.repair_point([x, y]);
            let a = map.repair_display(at, [0.; 2]);
            let dx = map.repair_display(at, [0.001, 0.])[0] - a[0];
            let dy = map.repair_display(at, [0., 0.001])[0] - a[0];
            1000. * dx.hypot(dy)
        });
        let c = self.clone();
        ui.on_repair_pointer(move |phase, x, y, w, h| c.repair_pointer(phase, [x, y], [w, h]));
        let lines = self.repairs.borrow().outline.clone();
        ui.on_repair_outline(move |_, w, h| {
            use std::fmt::Write;
            let mut path = String::new();
            for line in lines.borrow().iter() {
                for (i, p) in line.iter().enumerate() {
                    let verb = if i == 0 { 'M' } else { 'L' };
                    let _ = write!(path, "{verb}{:.2} {:.2} ", p[0] * w, p[1] * h);
                }
            }
            path.into()
        });
    }

    pub(super) fn defer_spots(&self) {
        let ui = self.ui.clone();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_refresh_spots();
            }
        });
    }
    pub(super) fn request_spots(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let current = self.repairs.borrow().spots.clone();
        let rev = current.fetch_add(1, Ordering::Relaxed) + 1;
        if !ui.get_show_spots() || !ui.get_repairs_open() {
            ui.set_spots_image(Image::default());
            return;
        }
        let Some((frame, bounds)) =
            self.picker_detail()
                .filter(|_| ui.get_zoomed())
                .or_else(|| {
                    self.inner
                        .borrow()
                        .last_float
                        .clone()
                        .map(|f| (f, [0., 0., 1., 1.]))
                })
        else {
            return;
        };
        let _ = self.worker.tx.send(Req::Spots(
            rev,
            current,
            frame,
            ui.get_spot_threshold(),
            bounds,
        ));
    }
    pub(super) fn receive_spots(
        &self,
        rev: u64,
        pixels: slint::SharedPixelBuffer<slint::Rgba8Pixel>,
        bounds: [f32; 4],
    ) {
        if rev != self.repairs.borrow().spots.load(Ordering::Relaxed) {
            return;
        }
        if let Some(ui) = self.ui.upgrade().filter(|u| u.get_show_spots()) {
            ui.set_spots_x(bounds[0]);
            ui.set_spots_y(bounds[1]);
            ui.set_spots_w(bounds[2]);
            ui.set_spots_h(bounds[3]);
            ui.set_spots_image(Image::from_rgba8(pixels));
        }
    }
    pub(super) fn cancel_search(&self) {
        let mut p = self.repairs.borrow_mut();
        p.current.fetch_add(1, Ordering::Relaxed);
        p.queue.clear();
        p.work = Work::default();
    }
    pub(super) fn undo_search(&self) -> bool {
        let mut p = self.repairs.borrow_mut();
        if p.work.waiting.pop_back().is_some() {
            return true;
        }
        if p.work.pending.is_some() {
            p.work = Work::default();
            drop(p);
            self.show_repairs();
            return true;
        }
        if p.queue.pop_back().is_none() {
            return false;
        }
        if p.queue.is_empty() {
            p.current.fetch_add(1, Ordering::Relaxed);
            drop(p);
            self.show_repairs();
        }
        true
    }
    fn enqueue_repair(&self, patch: Patch) {
        let mut p = self.repairs.borrow_mut();
        if ai::ai(&patch) {
            if p.work.pending.is_some() {
                p.work.waiting.push_back(patch);
                return;
            }
            p.work.pending = Some(patch);
            p.work.key = None;
            drop(p);
            self.pump_repairs();
            self.show_repairs();
            return;
        }
        p.queue.push_back(patch);
        if p.queue.len() == 1 {
            drop(p);
            self.start_repair();
        }
    }
    /// The shown edit is a drag that history does not hold yet.
    fn previewing(&self) -> bool {
        let inner = self.inner.borrow();
        inner
            .history
            .as_ref()
            .is_some_and(|h| !same_edit(&h.current(), &inner.state))
    }
    fn retry_repair(&self) {
        let ui = self.ui.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
            if let Some(ui) = ui.upgrade() {
                ui.invoke_repair_action("retry".into(), 0);
            }
        });
    }
    fn start_repair(&self) {
        let p = self.repairs.borrow();
        let Some(patch) = p.queue.front().cloned() else {
            return;
        };
        let req = LightAutoReq {
            rev: p.current.fetch_add(1, Ordering::Relaxed) + 1,
            current: p.current.clone(),
            photo: self.edit_key.get(),
            state: self.state(),
        };
        drop(p);
        if self
            .worker
            .tx
            .send(Req::Repair(Box::new(req), patch))
            .is_err()
        {
            self.cancel_search();
        }
    }
    pub(super) fn receive_repair(
        &self,
        req: LightAutoReq,
        result: Result<Box<SemanticState>, String>,
    ) {
        let mut p = self.repairs.borrow_mut();
        if req.rev != p.current.load(Ordering::Relaxed) {
            return;
        }
        if req.photo != self.edit_key.get() {
            p.queue.clear();
            drop(p);
            self.show_repairs();
            return;
        }
        if !same_edit(&req.state, &self.inner.borrow().state) || self.previewing() {
            // Another control moved meanwhile. The spot is kept and searched
            // again once that edit is recorded.
            drop(p);
            self.retry_repair();
            return;
        }
        let Some(job) = p.queue.pop_front() else {
            return;
        };
        match result {
            Ok(state) => {
                if job.source.is_none()
                    && p.drag.is_none()
                    && self.ui.upgrade().is_some_and(|u| u.get_repairs_open())
                {
                    p.selected = state.retouch().patches.last().map(|a| a.id);
                }
                drop(p);
                self.inner.borrow_mut().state = *state;
                self.commit_named(job.source.is_some().then_some("New source"));
            }
            Err(e) => {
                drop(p);
                if let Some(ui) = self.ui.upgrade() {
                    ui.set_cmd_status(e.into());
                }
            }
        }
        self.start_repair();
    }
    pub(super) fn close_repairs(&self) {
        let Some(ui) = self.ui.upgrade().filter(|u| u.get_repairs_open()) else {
            return;
        };
        // A running repair finishes with the tool closed. One that waits for an
        // answer about the download, or failed, goes.
        {
            let mut p = self.repairs.borrow_mut();
            if p.work.pending.is_some() && p.work.job.is_none() {
                p.work = Work::default();
            }
        }
        ui.set_repairs_open(false);
        ui.set_show_spots(false);
        ui.set_gesture_live(false);
        let mut p = self.repairs.borrow_mut();
        p.drag = None;
        p.map = None;
        p.selected = None;
        if std::mem::take(&mut p.live) {
            drop(p);
            let mut inner = self.inner.borrow_mut();
            if let Some(h) = &inner.history {
                inner.state = h.current();
            }
            drop(inner);
            self.sync_render(true, Instant::now());
        }
    }
    fn repair_action(&self, a: &str, index: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        if a == "toggle" {
            if ui.get_repairs_open() {
                self.close_repairs();
                return;
            }
            if !self.is_loaded() || ui.get_library_mode() || !ui.get_has_image() {
                return;
            }
            if ui.get_masks_open() {
                ui.invoke_mask_action("toggle".into(), 0);
            }
            if ui.get_geometry_open() {
                self.toggle_geometry();
            }
            self.close_profile_picker(true);
            ui.set_focus_mode(false);
            ui.set_picking(false);
            ui.set_repairs_open(true);
            ui.invoke_focus_keys();
            self.show_repairs();
            return;
        }
        if a == "retry" {
            if self.repairs.borrow().queue.is_empty() {
                return;
            }
            if self.previewing() {
                self.retry_repair();
            } else {
                self.start_repair();
            }
            return;
        }
        if !ui.get_repairs_open() {
            return;
        }
        let mut p = self.repairs.borrow_mut();
        let mut edit = self.inner.borrow().state.retouch().clone();
        let at = edit.patches.iter().position(|x| Some(x.id) == p.selected);
        match a {
            "decline" | "download" | "retry-ai" => {
                if a == "decline" {
                    p.work = Work::default();
                    p.work.key = Some(ai::signature(&self.state()));
                    p.work.sensor = self.auto_wb.sensor.borrow().clone();
                    p.work.failed = ai::wanted(&self.state());
                    if p.work.failed {
                        p.work.note = "AI repair paused".into();
                    }
                } else {
                    p.work.consent = if a == "download" {
                        p.work.license.take()
                    } else {
                        None
                    };
                    p.work.key = None;
                }
                drop(p);
                self.pump_repairs();
                self.show_repairs();
                return;
            }
            "select" => {
                let id = edit.patches.get(index as usize).map(|x| x.id);
                p.selected = if p.selected == id { None } else { id };
            }
            "delete" | "reset" => {
                if a == "reset" {
                    edit.patches.clear();
                    p.selected = None;
                } else {
                    let Some(i) = (if index < 0 { at } else { Some(index as usize) })
                        .filter(|&i| i < edit.patches.len())
                    else {
                        return;
                    };
                    if Some(edit.patches.remove(i).id) == p.selected {
                        p.selected = None;
                    }
                }
                drop(p);
                self.inner.borrow_mut().state.set_retouch(edit);
                self.commit_named(Some(if a == "reset" {
                    "Reset repairs"
                } else {
                    "Delete repair"
                }));
                return;
            }
            "next" => {
                if let Some(i) = at {
                    drop(p);
                    if edit.patches[i].method == Method::AiRemove {
                        edit.patches[i].seed = edit.patches[i].seed.wrapping_add(1);
                        self.inner.borrow_mut().state.set_retouch(edit);
                        self.commit_named(Some("Try AI Remove again"));
                    } else if !ai::ai(&edit.patches[i]) {
                        self.enqueue_repair(edit.patches[i].clone());
                    }
                }
                return;
            }
            "size" | "feather" => {
                let b = at.map_or(&p.brush, |i| &edit.patches[i]);
                let (i, v) = if a == "size" {
                    (0, b.radius * 1.12_f32.powi(index))
                } else {
                    (1, b.feather + index as f32 * 0.05)
                };
                drop(p);
                self.repair_value(i, v, true);
                return;
            }
            _ => return,
        }
        drop(p);
        self.show_repairs();
    }
    fn repair_value(&self, i: i32, v: f32, end: bool) {
        let mut p = self.repairs.borrow_mut();
        let mut edit = self.inner.borrow().state.retouch().clone();
        let selected = edit.patches.iter_mut().find(|x| Some(x.id) == p.selected);
        let active = selected.is_some();
        let b = selected.unwrap_or(&mut p.brush);
        match i {
            0 => b.resize(v.clamp(0.002, 0.3)),
            1 => b.feather = v.clamp(0., 1.),
            2 => b.opacity = v.clamp(0., 1.),
            3 => {
                b.method = match v as i32 {
                    1 => Method::Clone,
                    2 => Method::AiHeal,
                    3 => Method::AiRemove,
                    _ => Method::Heal,
                };
                if ai::ai(b) {
                    b.source = None;
                }
                if active && !ai::ai(b) && b.source.is_none() {
                    let patch = b.clone();
                    drop(p);
                    self.enqueue_repair(patch);
                    return;
                }
            }
            _ => return,
        }
        p.live = active && !end;
        drop(p);
        if active {
            self.inner.borrow_mut().state.set_retouch(edit);
            if end {
                self.commit_current();
                return;
            }
            self.sync_slider(Instant::now());
        }
        self.show_repairs();
    }
    pub(super) fn show_repairs(&self) {
        let Some(ui) = self.ui.upgrade().filter(|u| u.get_repairs_open()) else {
            return;
        };
        let inner = self.inner.borrow();
        let mut p = self.repairs.borrow_mut();
        let key = (
            inner.state.geometry(),
            inner.state.lens_options,
            inner.state.lens_profile,
        );
        if p.map.is_none() || p.registration != Some(key) {
            p.registration = Some(key);
            p.map = self
                .auto_wb
                .sensor
                .borrow()
                .upgrade()
                .and_then(|s| crate::worker::pick_registration(&s, &inner.state).ok());
        }
        let list = &inner.state.retouch().patches;
        let index = list.iter().position(|x| Some(x.id) == p.selected);
        let b = index.map_or(&p.brush, |i| &list[i]);
        ui.set_repair_selected(index.map_or(-1, |i| i as i32));
        ui.set_repair_size(b.radius);
        ui.set_repair_feather(b.feather);
        ui.set_repair_opacity(b.opacity);
        ui.set_repair_clone(b.method == Method::Clone);
        ui.set_repair_method(method(b.method));
        let work = &p.work;
        let fallback = work.fallback.contains(&b.id);
        ui.set_repair_fallback(fallback);
        ui.set_repair_note(if fallback && work.note.is_empty() {
            "Using AI Heal for this repair.".into()
        } else {
            work.note.as_str().into()
        });
        ui.set_repair_license(work.license.as_deref().unwrap_or("").into());
        ui.set_repair_busy(work.job.is_some());
        ui.set_repair_failed(work.failed);
        let labels: Vec<SharedString> = list
            .iter()
            .enumerate()
            .map(|(i, x)| {
                format!(
                    "{:02}   {} {}",
                    i + 1,
                    ["Heal", "Clone", "AI Heal", "AI Remove"][method(x.method) as usize],
                    if x.points.len() > 1 { "stroke" } else { "spot" }
                )
                .into()
            })
            .collect();
        if ui.get_repair_names().iter().ne(labels.iter().cloned()) {
            ui.set_repair_names(ModelRc::new(VecModel::from(labels)));
        }
        self.draw_repairs(&ui, &p, list);
    }
}

fn add(a: Pos, b: Pos) -> Pos {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: Pos, b: Pos) -> Pos {
    [a[0] - b[0], a[1] - b[1]]
}
impl Controller {
    fn repair_pointer(&self, phase: i32, point: Pos, size: Pos) {
        let Some(ui) = self.ui.upgrade().filter(|u| u.get_repairs_open()) else {
            return;
        };
        if phase == 3 {
            self.close_repairs();
            return;
        }
        let mut panel = self.repairs.borrow_mut();
        let Some(map) = panel.map.as_ref() else {
            return;
        };
        let at = map.repair_point(point.map(|x| x.clamp(0., 1.)));
        if !at.iter().all(|x| x.is_finite()) {
            return;
        }
        let mut edit = self.inner.borrow().state.retouch().clone();
        if phase == 0 {
            let near = |p| {
                let d = sub(map.repair_display(p, [0.; 2]), point);
                (d[0] * size[0]).hypot(d[1] * size[1]) <= 9.
            };
            let source = edit.patches.iter().find(|p| {
                Some(p.id) == panel.selected && p.source.is_some_and(|s| near(add(p.center(), s)))
            });
            let hit = source.or_else(|| {
                edit.patches
                    .iter()
                    .rev()
                    .find(|p| near(p.center()) || p.points.iter().copied().any(near))
            });
            if let Some(p) = hit {
                panel.selected = Some(p.id);
                panel.drag = Some(Drag::Move(p.clone(), at, source.is_some()));
            } else {
                panel.selected = None;
                panel.drag = Some(Drag::Draw(Patch {
                    points: vec![at],
                    ..panel.brush.clone()
                }));
            }
            drop(panel);
            self.show_repairs();
            return;
        }
        let Some(mut drag) = panel.drag.take() else {
            return;
        };
        match &mut drag {
            Drag::Draw(p) => {
                // Strokes are drawn as capsules between their points. A fast
                // mouse reports far more of them than the shape needs.
                let step = p.points.last().map_or(f32::MAX, |&q| {
                    let d = sub(at, q);
                    d[0].hypot(d[1])
                });
                if step > p.radius * 0.1 || (phase == 2 && step > 0.) {
                    p.points.push(at);
                }
                if phase == 2 {
                    let Drag::Draw(p) = drag else { unreachable!() };
                    drop(panel);
                    self.enqueue_repair(p);
                    return;
                }
                panel.drag = Some(drag);
                self.draw_repairs(&ui, &panel, &edit.patches);
            }
            Drag::Move(p, origin, source) => {
                let Some(dst) = edit.patches.iter_mut().find(|x| x.id == p.id) else {
                    return;
                };
                let delta = sub(at, *origin);
                if *source {
                    dst.source = p.source.map(|s| add(s, delta));
                } else if let Some(first) = p.points.first() {
                    *dst = p.moved_to(add(*first, delta));
                }
                let changed = *dst != *p;
                if phase != 2 {
                    panel.drag = Some(drag);
                }
                let live = panel.live;
                panel.live = phase != 2 && (changed || live);
                drop(panel);
                if !changed && !live {
                    return;
                }
                self.inner.borrow_mut().state.set_retouch(edit);
                if phase == 2 {
                    self.commit_current();
                } else {
                    self.sync_slider(Instant::now());
                    self.show_repairs();
                }
            }
        }
    }

    fn draw_repairs(&self, ui: &MainWindow, p: &Panel, list: &[Patch]) {
        let Some(map) = &p.map else { return };
        let project = |a| map.repair_display(a, [0.; 2]);
        let mut marks = Vec::new();
        let mut mark = |a: Pos, kind| {
            if a.iter().all(|v| v.is_finite()) {
                marks.push(crate::RepairMark {
                    ax: a[0],
                    ay: a[1],
                    kind,
                });
            }
        };
        let mut lines: Vec<Vec<Pos>> = Vec::new();
        let mut line = |points: Vec<Pos>| {
            lines.extend(
                points
                    .split(|p| !p.iter().all(|v| v.is_finite()))
                    .filter(|part| part.len() > 1)
                    .map(<[Pos]>::to_vec),
            );
        };
        let draft = if let Some(Drag::Draw(b)) = &p.drag {
            Some(b)
        } else {
            None
        };
        for b in list.iter().chain(draft).chain(p.work.pending.iter()) {
            let center = project(b.center());
            let active = Some(b.id) == p.selected || draft.is_some_and(|d| std::ptr::eq(d, b));
            if active {
                if let Some(s) = b.source {
                    let src = project(add(b.center(), s));
                    line(vec![center, src]);
                    mark(src, 3);
                }
                for (points, r) in b.strokes() {
                    if points.is_empty() {
                        continue;
                    }
                    let edge =
                        |pt, angle: f32| map.repair_display(pt, [r * angle.cos(), r * angle.sin()]);
                    let mut arc = |pt, angle: f32, count| {
                        line(
                            (0..=count)
                                .map(|i| edge(pt, angle + std::f32::consts::PI * i as f32 / 20.))
                                .collect(),
                        );
                    };
                    if points.len() == 1 {
                        arc(points[0], 0., 40);
                        continue;
                    }
                    let normal = |a: Pos, b: Pos| {
                        (b[1] - a[1]).atan2(b[0] - a[0]) + std::f32::consts::FRAC_PI_2
                    };
                    let n = points.len();
                    arc(points[0], normal(points[0], points[1]), 20);
                    arc(points[n - 1], normal(points[n - 1], points[n - 2]), 20);
                    for side in [0., std::f32::consts::PI] {
                        line(
                            points
                                .iter()
                                .enumerate()
                                .map(|(i, &pt)| {
                                    let (a, b) =
                                        (points[i.saturating_sub(1)], points[(i + 1).min(n - 1)]);
                                    edge(pt, side + normal(a, b))
                                })
                                .collect(),
                        );
                    }
                }
            }
            mark(
                center,
                if ai::ai(b) && p.work.job.is_some() {
                    4
                } else if active {
                    2
                } else {
                    1
                },
            );
        }
        *p.outline.borrow_mut() = lines;
        ui.set_repair_revision(ui.get_repair_revision().wrapping_add(1));
        ui.set_repair_marks(ModelRc::new(VecModel::from(marks)));
    }
}

impl Controller {
    pub(super) fn pump_repairs(&self) {
        let mut panel = self.repairs.borrow_mut();
        let w = &mut panel.work;
        let inner = self.inner.borrow();
        if w.pending.is_none() && !ai::wanted(&inner.state) {
            if w.key.is_some() || w.job.is_some() {
                *w = Work::default();
                drop(inner);
                drop(panel);
                self.show_repairs();
            }
            return;
        }
        if inner.shell.loading() {
            *w = Work::default();
            return;
        }
        if w.pending.is_none()
            && w.job.is_none()
            && w.key == Some(ai::signature(&inner.state))
            && w.sensor.ptr_eq(&self.auto_wb.sensor.borrow())
        {
            return;
        }
        if inner
            .history
            .as_ref()
            .is_some_and(|h| !same_edit(&h.current(), &inner.state))
        {
            return;
        }
        let Some(sensor) = self.auto_wb.sensor.borrow().upgrade() else {
            return;
        };
        let weak = Arc::downgrade(&sensor);
        if !w.sensor.ptr_eq(&weak) && w.key.is_some() {
            *w = Work::default();
        }
        let mut state = inner.state.clone();
        drop(inner);
        if let Some(p) = &mut w.pending {
            let mut edit = state.retouch().clone();
            p.id = edit.next_id();
            edit.enabled = true;
            edit.patches.push(p.clone());
            state.set_retouch(edit);
        }
        let key = ai::signature(&state);
        if w.key != Some(key) {
            w.job = None;
            w.key = Some(key);
            w.sensor = weak.clone();
            w.failed = false;
            w.note.clear();
            w.license = None;
            if w.pending.is_none()
                && let Some(answer) = ai::lookup(&sensor, Some(key))
            {
                w.fallback = answer.fallback;
                return;
            }
            let consent = w.consent.take();
            let stop = Arc::new(AtomicBool::new(false));
            let status = Arc::new(std::sync::Mutex::new(ai::MAKING.to_string()));
            let (tx, done) = mpsc::channel();
            w.job = Some(Job {
                stop: stop.clone(),
                status: status.clone(),
                done,
            });
            w.note = ai::MAKING.into();
            std::thread::spawn(move || {
                let mut models = ai::Models {
                    stop: &stop,
                    consent: consent.as_deref(),
                    missing: None,
                    status: &|s| *status.lock().unwrap_or_else(|e| e.into_inner()) = s,
                };
                let result = crate::worker::make_repairs(sensor, &state, &mut models);
                let _ = tx.send((result, models.missing));
            });
            drop(panel);
            self.show_repairs();
            return;
        }
        let Some(job) = &w.job else { return };
        let (result, missing) = match job.done.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => {
                let now = job.status.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if now != w.note {
                    w.note = now;
                    drop(panel);
                    self.show_repairs();
                }
                return;
            }
            Err(_) => (Err("AI repair stopped".into()), None),
        };
        w.job = None;
        if let Some(m) = missing {
            if w.pending.is_some() && self.ui.upgrade().is_some_and(|u| !u.get_repairs_open()) {
                // Nobody is there to answer about the download.
                *w = Work::default();
                return;
            }
            w.license = Some(m.license_note());
            w.note = format!(
                "Download {:.0} MB · {}",
                m.bytes() as f64 / 1e6,
                m.license.name
            );
            drop(panel);
            self.show_repairs();
            return;
        }
        match result {
            Ok(a) => {
                w.fallback = a.fallback.clone();
                ai::publish(weak, key, a);
                w.note.clear();
            }
            Err(e) => {
                w.failed = true;
                w.note = e;
            }
        }
        let append = w.pending.take();
        if let Some(next) = w.waiting.pop_front() {
            w.pending = Some(next);
            w.key = None;
        }
        if let Some(p) = &append
            && self.ui.upgrade().is_some_and(|u| u.get_repairs_open())
        {
            panel.selected = Some(p.id);
        }
        drop(panel);
        {
            let mut inner = self.inner.borrow_mut();
            inner.last_sent = None;
            inner.shown_state = None;
            if append.is_some() {
                inner.state.set_retouch(state.retouch().clone());
            }
        }
        if let Some(ui) = self.ui.upgrade() {
            self.invalidate_ai_detail(&ui);
        }
        if append.is_some() {
            self.commit_named(Some("AI repair"));
        } else {
            self.sync_render(true, Instant::now());
        }
        self.show_repairs();
    }
}

#[cfg(test)]
mod checks {
    use super::*;
    use crate::test_support::run_isolated_with;
    const COMPLETION: std::time::Duration = std::time::Duration::from_secs(35);
    use lx_semantic::retouch::Retouch;
    #[test]
    fn ai_repair_finishes_with_the_tool_closed() {
        if run_isolated_with(|cmd| {
            cmd.env("LX_TEST_RENDER_ENGINE", "native-cpu").env("LX_GPU", "off");
        }) {
            return;
        }
        ai::TEST_ENGINE.store(true, Ordering::Relaxed);
        let photo = crate::data_dir().join("closed.jpg");
        image::RgbImage::from_fn(640, 480, |x, y| image::Rgb([x as u8, y as u8, 90]))
            .save(&photo)
            .unwrap();
        let mut h = crate::headless::Headless::new_at(1600, 900).unwrap();
        h.load_and_wait(&photo, COMPLETION).unwrap();
        let ui = h.ui.clone_strong();
        ui.invoke_repair_action("toggle".into(), 0);
        for x in [0.3, 0.6] {
            h.ctrl.enqueue_repair(Patch {
                method: Method::AiHeal,
                points: vec![[x, 0.3]],
                ..Default::default()
            });
        }
        assert!(h.ctrl.repairs.borrow().work.job.is_some());
        ui.invoke_repair_action("toggle".into(), 0);
        assert!(!ui.get_repairs_open());
        h.wait(COMPLETION, |h| h.ctrl.state().retouch().patches.len() == 2).unwrap();
        assert!(h.ctrl.repairs.borrow().selected.is_none());
        h.wait(COMPLETION, |h| h.ctrl.settled() && h.ctrl.repairs.borrow().work.job.is_none()).unwrap();
        // The first repair is not made again for the second.
        assert_eq!(ai::TEST_RUNS.load(Ordering::Relaxed), 2);
        h.ctrl.undo();
        assert_eq!(h.ctrl.state().retouch().patches.len(), 1);
    }
    #[test]
    #[ignore = "full window benchmark with a local RAW"]
    fn ai_repair_pointer_bench() {
        let cpu = std::env::var_os("LX_REPAIR_CPU").is_some();
        if run_isolated_with(|cmd| {
            cmd.env(
                "LX_TEST_RENDER_ENGINE",
                if cpu { "native-cpu" } else { "native-vulkan" },
            );
            if cpu {
                cmd.env("LX_GPU", "off");
            } else {
                cmd.env_remove("LX_GPU");
            }
        }) {
            return;
        }
        let path = std::path::PathBuf::from(std::env::var_os("LX_REPAIR_RAW").unwrap());
        let digest = lx_library::hash_file(&path).unwrap();
        ai::TEST_ENGINE.store(true, Ordering::Relaxed);
        // The CPU pipeline also uses the offscreen presenter for the zoom texture.
        let h = crate::headless::GpuHeadless::new().unwrap();
        h.load_and_wait(&path, COMPLETION).unwrap();
        let ui = h.ui.clone_strong();
        let ctrl = h.ctrl.clone();
        ui.set_reduce_motion(true);
        ui.invoke_repair_action("toggle".into(), 0);
        // Repeat the baseline after zoom so a persistent post-zoom cost is visible.
        for method in [Method::Heal, Method::AiHeal, Method::Heal] {
            let edit = Retouch {
                enabled: true,
                patches: (0..20)
                    .map(|i| Patch {
                        id: i + 1,
                        method,
                        points: vec![[
                            0.37 + (i % 10) as f32 * 0.028,
                            0.29 + (i / 10) as f32 * 0.045,
                        ]],
                        source: (method == Method::Heal).then_some([0.04, 0.008]),
                        radius: 0.006,
                        ..Default::default()
                    })
                    .collect(),
            };
            let start = Instant::now();
            ctrl.edit(|s| s.set_retouch(edit));
            h.wait(COMPLETION, |h| h.ctrl.settled() && !ui.get_repair_busy())
                .unwrap();
            assert!(!ui.get_repair_failed(), "{}", ui.get_repair_note());
            let runs = ai::TEST_RUNS.load(Ordering::Relaxed);
            eprintln!(
                "P894 {method:?} preparation {:?} runs {runs}",
                start.elapsed()
            );
            if method == Method::AiHeal {
                assert_eq!(runs, 20);
            }
            for zoom in [0., 1.] {
                h.wait(COMPLETION, |h| h.ctrl.settled()).unwrap();
                ui.invoke_zoom_to(
                    zoom,
                    ui.get_loupe_stage_w() / 2.,
                    ui.get_loupe_stage_h() / 2.,
                );
                h.repaint().unwrap();
                ctrl.update_loupe();
                h.wait(COMPLETION, |h| {
                    h.ctrl.settled() && (!ui.get_zoomed() || ui.get_zoom_ready())
                })
                .unwrap();
                assert_eq!(ui.get_zoomed(), zoom == 1.);
                h.repaint().unwrap();
                for id in [
                    lx_semantic::ControlId::Exposure,
                    lx_semantic::ControlId::Contrast,
                ] {
                    let index = crate::controller::control_index(id);
                    let mut elapsed = Vec::new();
                    for i in 0..32 {
                        let t = Instant::now();
                        ctrl.control_live(
                            index,
                            if id == lx_semantic::ControlId::Exposure {
                                0.1 + (i % 2) as f64 * 0.1
                            } else {
                                5. + (i % 2) as f64 * 5.
                            },
                        );
                        h.wait(COMPLETION, |h| {
                            h.ctrl.settled() && (!ui.get_zoomed() || ui.get_zoom_ready())
                        })
                        .unwrap();
                        elapsed.push(t.elapsed().as_secs_f64() * 1000.);
                        h.repaint().unwrap();
                    }
                    elapsed.sort_by(f64::total_cmp);
                    eprintln!(
                        "P894 cpu={cpu} {method:?} zoom={zoom} {id:?} {:.2} ms",
                        elapsed[16]
                    );
                    ctrl.control_commit(index, 0.);
                    h.repaint().unwrap();
                    h.wait(COMPLETION, |h| h.ctrl.settled()).unwrap();
                }
                assert_eq!(ai::TEST_RUNS.load(Ordering::Relaxed), runs);
            }
            ui.invoke_zoom_to(0., 0., 0.);
            h.repaint().unwrap();
        }
        assert_eq!(digest, lx_library::hash_file(&path).unwrap());
    }
}
