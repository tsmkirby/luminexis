use super::{Controller, MainWindow, SemanticState};
use lx_semantic::geometry::{Aspect, Edit};
use std::{rc::Rc, time::Instant};

#[derive(Clone, Copy)]
pub(super) struct Drag {
    start: [f32; 2],
    edges: [f32; 4],
    handle: i32,
    frame_aspect: f32,
}

const PRESETS: [Aspect; 6] = [
    Aspect::Free,
    Aspect::Original,
    Aspect::Square,
    Aspect::FourFive,
    Aspect::ThreeTwo,
    Aspect::SixteenNine,
];

impl Controller {
    pub(super) fn wire_geometry(self: &Rc<Self>, ui: &MainWindow) {
        self.wire_guides(ui);
        let controller = self.clone();
        ui.on_geometry_toggle(move || controller.toggle_geometry());
        let c = self.clone();
        ui.on_geometry_inside(move || c.change_geometry(|e| e.keep_inside = !e.keep_inside));
        let c = self.clone();
        let start = Rc::new(std::cell::Cell::new(None));
        let drag = start.clone();
        ui.on_geometry_adjust(move |index, value, commit| {
            let mut edit = c.inner.borrow().state.geometry();
            if !commit && drag.get().is_none() {
                drag.set(Some(edit));
            }
            match index {
                0 => edit.angle = (value * 10.).round() / 10.,
                1 => edit.vertical = value.round(),
                2 => edit.horizontal = value.round(),
                3 => edit.shear = value.round(),
                _ => return,
            }
            if commit {
                if drag.take().is_some() {
                    // A preview at the same angle may use a larger camera plane.
                    let mut inner = c.inner.borrow_mut();
                    inner.shown_state = None;
                    inner.last_sent = None;
                }
                c.change_geometry(|e| *e = edit);
            } else {
                c.cancel_light_auto();
                c.inner.borrow_mut().state.set_geometry(edit);
                c.sync_slider(Instant::now());
                c.show_geometry();
            }
        });
        let c = self.clone();
        ui.on_geometry_cancel(move || {
            if let Some(edit) = start.take() {
                c.inner.borrow_mut().state.set_geometry(edit);
                c.show_geometry();
                c.sync_render(true, Instant::now());
            }
        });
        let c = self.clone();
        ui.on_geometry_typed(move |index, text| {
            if let Some(ui) = c.ui.upgrade()
                && let Ok(v) = text.trim().trim_end_matches('°').parse::<f32>()
            {
                ui.invoke_geometry_adjust(index, v, true);
            }
        });
        let controller = self.clone();
        ui.on_geometry_orientation(move |action| controller.geometry_orientation(action));
        let controller = self.clone();
        ui.on_geometry_aspect_changed(move |index| {
            if let Some(&aspect) = PRESETS.get(index as usize) {
                controller.set_geometry_aspect(aspect);
            } else {
                controller.set_geometry_aspect(Aspect::Custom {
                    width: 3,
                    height: 2,
                });
            }
        });
        let controller = self.clone();
        ui.on_geometry_custom(move |text| {
            if let Some((width, height)) = text.split_once(':')
                && let (Ok(width), Ok(height)) =
                    (width.trim().parse::<u16>(), height.trim().parse::<u16>())
                && width > 0
                && height > 0
            {
                controller.set_geometry_aspect(Aspect::Custom { width, height });
            } else {
                controller.show_geometry();
            }
        });
        let controller = self.clone();
        ui.on_geometry_lock(move || controller.change_geometry(|edit| edit.locked = !edit.locked));
        let controller = self.clone();
        ui.on_geometry_reset(move || {
            controller.guides.reset();
            controller.edit(|state| {
                state.set_geometry(Edit::default());
                state.set_perspective_guides(Vec::new());
            });
        });
        let controller = self.clone();
        ui.on_geometry_pointer(move |phase, handle, x, y| {
            controller.crop_pointer(phase, handle, [x, y])
        });
    }

    fn change_geometry(&self, change: impl FnOnce(&mut Edit)) {
        self.cancel_light_auto();
        self.edit(|state| {
            let mut edit = state.geometry();
            change(&mut edit);
            state.set_geometry(edit);
        });
    }

    pub(super) fn geometry_orientation(&self, action: i32) {
        self.change_geometry(|edit| match action {
            0 => edit.turn(false),
            1 => edit.turn(true),
            2 => edit.flip(false),
            3 => edit.flip(true),
            _ => {}
        });
    }

    pub(super) fn toggle_geometry(&self) {
        let Some(ui) = self
            .ui
            .upgrade()
            .filter(|ui| self.is_loaded() && !ui.get_library_mode())
        else {
            return;
        };
        self.geometry_drag.set(None);
        if !ui.get_geometry_open() {
            self.close_repairs();
            if ui.get_masks_open() { ui.invoke_mask_action("toggle".into(), 0); }
            ui.invoke_menu_zoom(0.0);
        }
        self.leave_guides();
        ui.set_straightening(false);
        ui.set_geometry_open(!ui.get_geometry_open());
        self.prepare_perspective(ui.get_geometry_open());
        self.update_fit();
        ui.invoke_focus_keys();
        self.show_geometry();
        self.sync_render(true, Instant::now());
    }

    pub(super) fn geometry_preview(&self, state: &mut SemanticState) {
        if self.ui.upgrade().is_some_and(|ui| ui.get_geometry_open()) {
            let mut edit = state.geometry();
            edit.crop = Edit::FULL;
            if edit.warped() {
                edit.keep_inside = false;
            }
            state.set_geometry(edit);
        }
    }

    pub(super) fn show_geometry(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let edit = self.inner.borrow().state.geometry();
        self.show_guides(&ui);
        ui.set_geometry_values(slint::ModelRc::new(slint::VecModel::from(vec![
            edit.angle,
            edit.vertical,
            edit.horizontal,
            edit.shear,
        ])));
        ui.set_keep_inside(edit.keep_inside);
        let mut edges = edit.crop;
        if ui.get_geometry_open()
            && edit.warped()
            && edit.keep_inside
            && let Some(source) = self.auto_wb.sensor.borrow().upgrade()
        {
            edges = crate::worker::geometry::preview_crop(&source, edit).unwrap_or(edges);
        }
        show_edges(&ui, edges);
        ui.set_geometry_locked(edit.locked);
        ui.set_geometry_aspect(
            PRESETS
                .iter()
                .position(|&aspect| aspect == edit.aspect)
                .unwrap_or(6) as i32,
        );
        if let Aspect::Custom { width, height } = edit.aspect {
            ui.set_geometry_ratio(format!("{width}:{height}").into());
        }
    }

    fn frame_aspect(&self) -> f32 {
        let (width, height) = self.inner.borrow().last_frame_px;
        width.max(1) as f32 / height.max(1) as f32
    }

    fn set_geometry_aspect(&self, aspect: Aspect) {
        let frame = self.frame_aspect();
        self.change_geometry(|edit| {
            edit.aspect = aspect;
            edit.locked = aspect != Aspect::Free;
            if edit.warped() && edit.keep_inside && edit.crop == Edit::FULL {
                return;
            }
            if let Some(ratio) = aspect.ratio(frame) {
                let [left, top, right, bottom] = edit.crop;
                let width = (right - left).min((bottom - top) * ratio / frame);
                let height = (bottom - top).min((right - left) * frame / ratio);
                let x = (left + right - width) / 2.0;
                let y = (top + bottom - height) / 2.0;
                edit.set_crop([x, y, x + width, y + height]);
            }
        });
    }

    fn crop_pointer(&self, phase: i32, handle: i32, at: [f32; 2]) {
        let Some(ui) = self.ui.upgrade().filter(|ui| ui.get_geometry_open()) else {
            return;
        };
        let edit = self.inner.borrow().state.geometry();
        if handle == 6 { self.guide_pointer(phase, at); return; }
        if handle == 5 {
            if !ui.get_straightening() {
                self.geometry_drag.set(None);
                return;
            }
            if phase == 0 {
                self.geometry_drag.set(Some(Drag {
                    start: at,
                    edges: edit.crop,
                    handle,
                    frame_aspect: self.frame_aspect(),
                }));
            } else if phase >= 2 {
                ui.set_straightening(false);
                if let Some(drag) = self.geometry_drag.take()
                    && phase == 2
                {
                    let dx = (at[0] - drag.start[0]) * ui.get_photo_w();
                    let dy = (at[1] - drag.start[1]) * ui.get_photo_h();
                    if dx.hypot(dy) >= 4. {
                        if (edit.vertical != 0. || edit.horizontal != 0. || edit.shear != 0.)
                            && let Some(source) = self.auto_wb.sensor.borrow().upgrade()
                            && let Some(angle) =
                                crate::worker::geometry::straighten(&source, edit, [drag.start, at])
                        {
                            // Preserve sub-tenth precision for the solved line.
                            self.change_geometry(|e| e.angle = angle);
                            return;
                        }
                        let theta = dy.atan2(dx).to_degrees();
                        let delta = theta - 90. * (theta / 90.).round();
                        let camera = self
                            .auto_wb
                            .sensor
                            .borrow()
                            .upgrade()
                            .map_or(0, |s| s.metadata.orientation);
                        let o = lx_pipe::raw_prefix::compose_orientation(
                            camera,
                            edit.quarter_turns,
                            edit.mirror,
                        );
                        let sign = if (o & 7).count_ones() % 2 == 0 {
                            1.
                        } else {
                            -1.
                        };
                        ui.invoke_geometry_adjust(0, edit.angle + sign * delta, true);
                    }
                }
            }
            return;
        }
        // Opening Crop starts a new Fit render. The displayed handles
        // already define normalized coordinates while that request runs.
        if phase == 0 && self.is_loaded() {
            self.geometry_drag.set(Some(Drag {
                start: at,
                edges: [
                    ui.get_geometry_left(),
                    ui.get_geometry_top(),
                    ui.get_geometry_right(),
                    ui.get_geometry_bottom(),
                ],
                handle,
                frame_aspect: self.frame_aspect(),
            }));
        } else if phase == 3 {
            self.geometry_drag.set(None);
            show_edges(&ui, edit.crop);
        } else if let Some(drag) = self.geometry_drag.get() {
            let ratio = edit
                .locked
                .then(|| (drag.edges[2] - drag.edges[0]) / (drag.edges[3] - drag.edges[1]));
            let crop = drag.resize(at, ratio);
            if phase == 2 {
                self.geometry_drag.set(None);
                self.change_geometry(|edit| edit.set_crop(crop));
            } else if phase == 1 {
                show_edges(&ui, crop);
            }
        }
    }
}

fn show_edges(ui: &MainWindow, [left, top, right, bottom]: [f32; 4]) {
    ui.set_geometry_left(left);
    ui.set_geometry_top(top);
    ui.set_geometry_right(right);
    ui.set_geometry_bottom(bottom);
}

impl Drag {
    fn resize(self, at: [f32; 2], ratio: Option<f32>) -> [f32; 4] {
        let [left, top, right, bottom] = self.edges;
        let [dx, dy] = std::array::from_fn(|i| at[i] - self.start[i]);
        if self.handle == 4 {
            let dx = dx.clamp(-left, 1.0 - right);
            let dy = dy.clamp(-top, 1.0 - bottom);
            return [left + dx, top + dy, right + dx, bottom + dy];
        }
        let right_edge = self.handle & 1 != 0;
        let bottom_edge = self.handle & 2 != 0;
        let (anchor_x, x, sx) = if right_edge {
            (left, right, 1.0)
        } else {
            (right, left, -1.0)
        };
        let (anchor_y, y, sy) = if bottom_edge {
            (top, bottom, 1.0)
        } else {
            (bottom, top, -1.0)
        };
        let max_width = if right_edge { 1.0 - anchor_x } else { anchor_x };
        let max_height = if bottom_edge {
            1.0 - anchor_y
        } else {
            anchor_y
        };
        let width = ((x + dx - anchor_x) * sx).clamp(0.01_f32.min(max_width), max_width);
        let height = ((y + dy - anchor_y) * sy).clamp(0.01_f32.min(max_height), max_height);
        let (width, height) = ratio.map_or((width, height), |ratio| {
            let max_width = max_width.min(max_height * ratio);
            let min_width = 0.01_f32.max(0.01 * ratio).min(max_width);
            // Project the pointer onto the locked diagonal in display space.
            // Horizontal and vertical drags can both shrink or grow the box.
            let display_ratio = ratio * self.frame_aspect;
            let display_width = width * self.frame_aspect;
            let projected_height =
                (display_width * display_ratio + height) / (display_ratio * display_ratio + 1.0);
            let width = (projected_height * ratio).clamp(min_width, max_width);
            (width, width / ratio)
        });
        let x = anchor_x + sx * width;
        let y = anchor_y + sy * height;
        [
            anchor_x.min(x),
            anchor_y.min(y),
            anchor_x.max(x),
            anchor_y.max(y),
        ]
    }
}
