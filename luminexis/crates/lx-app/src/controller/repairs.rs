use super::*;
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
    }
    pub(super) fn undo_search(&self) -> bool {
        let mut p = self.repairs.borrow_mut();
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
        p.queue.push_back(patch);
        if p.queue.len() == 1 {
            drop(p);
            self.start_repair();
        }
    }
    /// The shown edit is a drag that history does not hold yet.
    fn previewing(&self) -> bool {
        let inner = self.inner.borrow();
        inner.history.as_ref().is_some_and(|h| !same_edit(&h.current(), &inner.state))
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
                    self.enqueue_repair(edit.patches[i].clone());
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
            3 => b.method = if v > 0. { Method::Clone } else { Method::Heal },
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
        let labels: Vec<SharedString> = list
            .iter()
            .enumerate()
            .map(|(i, x)| {
                format!(
                    "{:02}   {:?} {}",
                    i + 1,
                    x.method,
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
                marks.push(crate::RepairMark { ax: a[0], ay: a[1], kind });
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
        for b in list.iter().chain(draft) {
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
            mark(center, if active { 2 } else { 1 });
        }
        *p.outline.borrow_mut() = lines;
        ui.set_repair_revision(ui.get_repair_revision().wrapping_add(1));
        ui.set_repair_marks(ModelRc::new(VecModel::from(marks)));
    }
}
