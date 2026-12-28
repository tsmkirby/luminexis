use super::{Controller, MainWindow};
use crate::worker::{
    LightAutoReq, Req,
    perspective::{Action, Frame, orientation},
};
use lx_semantic::geometry::{Edit, Guide};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

#[derive(Default)]
pub(super) struct Panel {
    current: Arc<AtomicU64>,
    /// Counts openings and closings of the panel. A button press must not
    /// cancel the analysis it is about to use.
    lines: Arc<AtomicU64>,
    selected: Cell<Option<usize>>,
    drag: Cell<Option<Drag>>,
    draft: RefCell<Option<Vec<Guide>>>,
    pending: Cell<bool>,
    version: Cell<u64>,
}
#[derive(Clone, Copy)]
struct Drag {
    index: usize,
    end: usize,
    start: [f32; 2],
    before: Edit,
    new: bool,
}
impl Panel {
    pub(super) fn reset(&self) {
        self.current.fetch_add(1, Ordering::Relaxed);
        self.pending.set(false);
        self.selected.set(None);
        self.drag.set(None);
        self.draft.take();
    }
}
impl Controller {
    pub fn perspective_pending(&self) -> bool {
        self.guides.pending.get()
    }
    pub(super) fn wire_guides(self: &Rc<Self>, ui: &MainWindow) {
        let c = self.clone();
        ui.on_geometry_tool(move |tool| {
            let Some(ui) = c.ui.upgrade() else {
                return;
            };
            match tool {
                0 => c.leave_guides(),
                1..=3 => {
                    c.leave_guides();
                    ui.set_straightening(false);
                    ui.set_guide_mode(tool);
                    c.show_guides(&ui);
                }
                4 | 5 => {
                    c.leave_guides();
                    ui.set_straightening(false);
                    c.request_perspective(if tool == 4 {
                        Action::Level
                    } else {
                        Action::Auto
                    });
                }
                6 | 7 => {
                    let mut lines = c.state().perspective_guides().to_vec();
                    if tool == 6 {
                        lines.clear();
                    } else if let Some(i) = c.guides.selected.get().filter(|&i| i < lines.len()) {
                        lines.remove(i);
                    } else {
                        return;
                    }
                    c.guides.reset();
                    c.guides.draft.replace(Some(lines));
                    c.request_perspective(Action::Guides(true, ui.get_guide_mode() == 3));
                }
                _ => {}
            }
        });
    }
    pub(super) fn leave_guides(&self) {
        if let Some(ui) = self.ui.upgrade() {
            if let Some(drag) = self.guides.drag.get() {
                self.inner.borrow_mut().state.set_geometry(drag.before);
                self.sync_render(true, Instant::now());
            }
            self.guides.reset();
            ui.set_guide_mode(0);
            ui.set_guide_lines(Default::default());
            ui.set_cmd_status("".into());
        }
    }
    pub(super) fn show_guides(&self, ui: &MainWindow) {
        if !ui.get_geometry_open() || ui.get_guide_mode() == 0 {
            return;
        }
        let Some(source) = self.auto_wb.sensor.borrow().upgrade() else {
            return;
        };
        let inner = self.inner.borrow();
        let frame = Frame::new(&source, inner.state.geometry());
        let draft = self.guides.draft.borrow();
        let lines = draft
            .as_deref()
            .unwrap_or_else(|| inner.state.perspective_guides());
        let rows = lines
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let [[ax, ay], [bx, by]] = g.points.map(|p| frame.display(p));
                crate::GuideLine {
                    ax,
                    ay,
                    bx,
                    by,
                    selected: self.guides.selected.get() == Some(i),
                }
            })
            .collect::<Vec<_>>();
        ui.set_guide_lines(slint::ModelRc::new(slint::VecModel::from(rows)));
    }
    /// Called when the Crop panel opens or closes.
    pub(super) fn prepare_perspective(&self, open: bool) {
        let rev = self.guides.lines.fetch_add(1, Ordering::Relaxed) + 1;
        if open {
            let _ = self.worker.tx.send(Req::PerspectiveLines(Box::new(LightAutoReq {
                rev,
                photo: self.edit_key.get(),
                current: self.guides.lines.clone(),
                state: self.state(),
            })));
        }
    }
    fn request_perspective(&self, action: Action) {
        self.cancel_light_auto();
        let mut state = self.state();
        self.guides.version.set(state.version());
        if let Some(lines) = self.guides.draft.borrow().as_ref() {
            state.set_perspective_guides(lines.clone());
        }
        let rev = self.guides.current.fetch_add(1, Ordering::Relaxed) + 1;
        let req = LightAutoReq {
            rev,
            photo: self.edit_key.get(),
            current: self.guides.current.clone(),
            state,
        };
        self.guides.pending.set(
            self.worker
                .tx
                .send(Req::Perspective(Box::new(req), action))
                .is_ok(),
        );
    }
    pub(super) fn receive_perspective(
        &self,
        req: LightAutoReq,
        action: Action,
        answer: Option<Edit>,
    ) {
        if req.rev != self.guides.current.load(Ordering::Relaxed)
            || req.photo != self.edit_key.get()
        {
            return;
        }
        self.guides.pending.set(false);
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        if !ui.get_geometry_open()
            || self.inner.borrow().state.version() != self.guides.version.get()
        {
            self.guides.reset();
            self.show_guides(&ui);
            return;
        }
        let live = matches!(action, Action::Guides(false, _));
        let Some(edit) = answer else {
            if !live {
                if let Some(d) = self.guides.drag.take() {
                    self.inner.borrow_mut().state.set_geometry(d.before);
                    self.sync_render(true, Instant::now());
                }
                self.guides.draft.take();
                self.show_geometry();
                ui.set_cmd_status("No clear lines found. Draw them instead.".into());
            }
            return;
        };
        ui.set_cmd_status("".into());
        if live {
            self.inner.borrow_mut().state.set_geometry(edit);
            self.sync_slider(Instant::now());
            self.show_geometry();
        } else {
            let moved = self.guides.drag.take().is_some_and(|d| !d.new);
            self.guides.draft.take();
            if moved {
                let mut inner = self.inner.borrow_mut();
                inner.shown_state = None;
                inner.last_sent = None;
            }
            self.edit(|s| {
                s.set_geometry(edit);
                s.set_perspective_guides(req.state.perspective_guides().to_vec());
            });
            self.show_geometry();
        }
    }
    pub(super) fn guide_pointer(&self, phase: i32, at: [f32; 2]) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let mode = ui.get_guide_mode();
        if mode == 0 {
            return;
        }
        let Some(source) = self.auto_wb.sensor.borrow().upgrade() else {
            return;
        };
        let state = self.state();
        let e = state.geometry();
        let frame = Frame::new(&source, e);
        let point = frame.original(at);
        if !point.into_iter().all(f32::is_finite) {
            return;
        }
        let delta = |p: [f32; 2]| {
            [
                (p[0] - at[0]) * ui.get_photo_w(),
                (p[1] - at[1]) * ui.get_photo_h(),
            ]
        };
        if phase == 0 || phase == 4 {
            if self.guides.pending.get() {
                return;
            }
            let mut lines = state.perspective_guides().to_vec();
            let mut hit = None;
            let mut best = 12.;
            for (i, g) in lines.iter().enumerate() {
                let [a, b] = g.points.map(|p| delta(frame.display(p)));
                for (end, [x, y]) in [a, b].into_iter().enumerate() {
                    let d = x.hypot(y);
                    if d < best {
                        best = d;
                        hit = Some((i, end));
                    }
                }
                if phase == 4 {
                    let (x, y) = (b[0] - a[0], b[1] - a[1]);
                    let t = (-(a[0] * x + a[1] * y) / (x * x + y * y)).clamp(0., 1.);
                    let d = (a[0] + t * x).hypot(a[1] + t * y);
                    if d < best {
                        best = d;
                        hit = Some((i, 0));
                    }
                }
            }
            if phase == 4 {
                if let Some((i, _)) = hit {
                    self.guides.selected.set(Some(i));
                    ui.invoke_geometry_tool(7);
                }
                return;
            }
            let (index, end) = hit.unwrap_or((lines.len(), 1));
            if hit.is_none() {
                if lines.len() >= lx_op_ashift::MAX_SAVED_LINES || mode == 3 && lines.len() >= 4 {
                    return;
                }
                lines.push(Guide {
                    points: [point; 2],
                    vertical: (mode == 1) ^ (orientation(&source, e) & 4 != 0),
                });
            }
            self.guides.selected.set(Some(index));
            self.guides.drag.set(Some(Drag {
                index,
                end,
                start: at,
                before: e,
                new: hit.is_none(),
            }));
            self.guides.draft.replace(Some(lines));
            self.show_guides(&ui);
            return;
        }
        let Some(d) = self.guides.drag.get() else {
            return;
        };
        let [dx, dy] = delta(d.start);
        if phase == 3 || phase == 2 && dx.hypot(dy) < 2. {
            self.guides.current.fetch_add(1, Ordering::Relaxed);
            self.guides.pending.set(false);
            self.guides.draft.take();
            self.guides.drag.set(None);
            self.inner.borrow_mut().state.set_geometry(d.before);
            self.show_geometry();
            self.sync_render(true, Instant::now());
            return;
        }
        {
            let mut draft = self.guides.draft.borrow_mut();
            let Some(line) = draft.as_mut().and_then(|v| v.get_mut(d.index)) else {
                return;
            };
            line.points[d.end] = point;
            if d.new && mode == 3 {
                line.vertical = (dy.abs() >= dx.abs()) ^ (orientation(&source, e) & 4 != 0);
            }
        }
        self.show_guides(&ui);
        if phase == 2 || !d.new {
            self.request_perspective(Action::Guides(phase == 2, mode == 3));
        }
    }
}
