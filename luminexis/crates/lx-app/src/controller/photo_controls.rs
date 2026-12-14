use super::{Controller, control_index, format_value, round3};
use crate::photo::{Probe, pixel};
use crate::worker::{Req, VariantFrame};
use crate::{MainWindow, VariantTile};
use lx_core::ImageF32;
use lx_semantic::{ALL, ControlId, SemanticState, spec};
use slint::{Image, Model, ModelRc, VecModel};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[derive(Default)]
pub(super) struct PhotoControls {
    pub probe: Option<(u32, u32)>,
    pub tone: Option<ToneDrag>,
    tone_rev: u64,
    strip: Option<Variation>,
}

pub(super) struct ToneDrag {
    pub rev: u64,
    control: ControlId,
    last_y: f32,
    value: f64,
}

struct Variation {
    control: ControlId,
    step: f64,
    values: [f64; 5],
    batch: TileBatch<5>,
}

/// Shared state for full-fit alternative renders.
pub(super) struct TileBatch<const N: usize> {
    pub hashes: [Option<u64>; N],
    pub tiles: Rc<VecModel<VariantTile>>,
}

impl<const N: usize> TileBatch<N> {
    pub fn new(labels: [String; N]) -> Self {
        let tiles = labels.map(|value| VariantTile {
            value: value.into(),
            status: "Rendering…".into(),
            image: Image::default(),
        });
        Self { hashes: [None; N], tiles: Rc::new(VecModel::from(Vec::from(tiles))) }
    }

    pub fn receive(&mut self, rev: u64, tile: usize, result: Result<VariantFrame, String>) {
        let Some(mut row) = self.tiles.row_data(tile) else { return };
        match result {
            Ok(frame) => {
                self.hashes[tile] = Some(frame.hash);
                row.image = Image::from_rgba8(frame.pixels);
                row.status = "".into();
            }
            Err(err) => {
                row.status = "Render failed".into();
                eprintln!("alternative render rev={rev} tile={tile}: {err}");
            }
        }
        self.tiles.set_row_data(tile, row);
    }

    pub fn image(&self, tile: usize) -> Option<Image> {
        self.hashes.get(tile)?.as_ref()?;
        self.tiles.row_data(tile).map(|row| row.image)
    }
}

fn fitted_point(frame: &ImageF32, x: f32, y: f32) -> (u32, u32) {
    ((x * frame.w as f32) as u32, (y * frame.h as f32) as u32)
}

impl Controller {
    pub(super) fn wire_photo(self: &Rc<Self>, ui: &MainWindow) {
        let c = self.clone();
        ui.on_probe_hover(move |x, y| c.set_probe(x, y));
        let c = self.clone();
        ui.on_probe_open(move |x, y| c.open_probe_panel(x, y));
        let c = self.clone();
        ui.on_probe_move(move |dx, dy| c.move_probe(dx, dy));
        let c = self.clone();
        ui.on_tone_start(move |x, y, screen_y| c.start_tone(x, y, screen_y));
        let c = self.clone();
        ui.on_tone_move(move |y, fine| c.move_tone(y, fine));
        let c = self.clone();
        ui.on_tone_end(move |commit| c.end_tone(commit));
        let c = self.clone();
        ui.on_tone_nudge(move |delta| c.nudge_tone(delta));
        let c = self.clone();
        ui.on_variation_open(move |idx| c.open_variation(idx as usize));
        let c = self.clone();
        ui.on_variation_wheel(move |direction| c.variation_wheel(direction));
        let c = self.clone();
        ui.on_variation_apply(move |tile| c.apply_variation(tile as usize));
        let c = self.clone();
        ui.on_variation_close(move || c.close_variation(true));
    }

    fn probe_frame(&self) -> Option<Arc<ImageF32>> {
        let i = self.inner.borrow();
        if i.before_held {
            i.before_float.clone()
        } else {
            i.last_float.clone()
        }
    }

    pub fn probe_position(&self) -> Option<(u32, u32)> {
        self.inner.borrow().photo.probe
    }

    pub fn probe_readout(&self) -> Option<Probe> {
        let frame = self.probe_frame()?;
        let (x, y) = self.probe_position().unwrap_or((frame.w / 2, frame.h / 2));
        Some(Probe::read(pixel(
            &frame,
            (x.min(frame.w - 1), y.min(frame.h - 1)),
        )))
    }

    fn set_probe(&self, x: f32, y: f32) {
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return;
        }
        if let Some(frame) = self.probe_frame() {
            let (x, y) = fitted_point(&frame, x, y);
            self.inner.borrow_mut().photo.probe = Some((x.min(frame.w - 1), y.min(frame.h - 1)));
            self.refresh_probe();
        }
    }

    fn move_probe(&self, dx: i32, dy: i32) {
        if let Some(frame) = self.probe_frame() {
            let (x, y) = self.probe_position().unwrap_or((frame.w / 2, frame.h / 2));
            self.inner.borrow_mut().photo.probe = Some((
                x.saturating_add_signed(dx).min(frame.w - 1),
                y.saturating_add_signed(dy).min(frame.h - 1),
            ));
            self.refresh_probe();
        }
    }

    pub(super) fn refresh_probe(&self) {
        let (Some(ui), Some(frame), Some(probe)) =
            (self.ui.upgrade(), self.probe_frame(), self.probe_readout())
        else {
            return;
        };
        let (x, y) = self.probe_position().unwrap_or((frame.w / 2, frame.h / 2));
        ui.set_probe_x((x as f32 + 0.5) / frame.w as f32);
        ui.set_probe_y((y as f32 + 0.5) / frame.h as f32);
        let zone = if probe.control == ControlId::Exposure {
            "Midtones"
        } else {
            spec(probe.control).label
        };
        ui.set_probe_tone(format!("{zone} · {:+.2} EV from mid-grey", probe.ev).into());
        ui.set_probe_hue(format!("Hue · {}", probe.hue).into());
        let clip = match (probe.high_clip, probe.low_clip) {
            (true, true) => "▲ Highlight and ▼ shadow clipping",
            (true, false) => "▲ Highlight clipping",
            (false, true) => "▼ Shadow clipping",
            (false, false) => "No clipping",
        };
        ui.set_probe_clip(clip.into());
    }

    fn open_probe_panel(&self, x: f32, y: f32) {
        use ControlId::{Contrast, Exposure, Vibrance};
        self.set_probe(x, y);
        let (Some(ui), Some(probe)) = (self.ui.upgrade(), self.probe_readout()) else {
            return;
        };
        let mut ids = vec![control_index(probe.control) as i32];
        if probe.control != Exposure {
            ids.push(control_index(Exposure) as i32);
        }
        ids.push(control_index(Contrast) as i32);
        if probe.hue != "Neutral" {
            ids.push(control_index(Vibrance) as i32);
        }
        ui.set_mini_rows(ModelRc::new(VecModel::from(ids)));
        ui.set_mini_x(ui.get_probe_x());
        ui.set_mini_y(ui.get_probe_y());
        ui.set_mini_open(true);
    }

    fn start_tone(&self, x: f32, y: f32, screen_y: f32) {
        if self.inner.borrow().before_held {
            return;
        }
        self.set_probe(x, y);
        let (Some(ui), Some(frame), Some(probe)) =
            (self.ui.upgrade(), self.probe_frame(), self.probe_readout())
        else {
            return;
        };
        let mut i = self.inner.borrow_mut();
        i.photo.tone_rev += 1;
        let rev = i.photo.tone_rev;
        let control = probe.control;
        let value = i.state.get(control);
        i.photo.tone = Some(ToneDrag {
            rev,
            control,
            value,
            last_y: screen_y,
        });
        drop(i);
        ui.set_tone_mask(Image::default());
        ui.set_tone_dragging(true);
        ui.set_tone_text(
            format!("{} {}", spec(control).label, format_value(control, value)).into(),
        );
        let _ = self.worker.tx.send(Req::ToneMask {
            rev,
            frame,
            control,
        });
    }

    fn move_tone(&self, y: f32, fine: bool) {
        let (id, value) = {
            let mut i = self.inner.borrow_mut();
            let Some(tone) = i.photo.tone.as_mut() else {
                return;
            };
            let sp = spec(tone.control);
            let scale = if tone.control == ControlId::Exposure {
                0.01
            } else {
                0.5
            };
            let delta = f64::from(tone.last_y - y) * scale * if fine { 0.1 } else { 1.0 };
            tone.last_y = y;
            tone.value = (tone.value + delta).clamp(sp.min, sp.max);
            (tone.control, tone.value)
        };
        self.control_live(control_index(id), value);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_tone_text(
                format!("{} {}", spec(id).label, format_value(id, self.value(id))).into(),
            );
        }
    }

    fn end_tone(&self, commit: bool) {
        let tone = self.inner.borrow_mut().photo.tone.take();
        let Some(tone) = tone else { return };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_tone_dragging(false);
            ui.set_tone_mask(Image::default());
        }
        if commit {
            self.control_commit(control_index(tone.control), tone.value);
        } else {
            let committed = self.inner.borrow().history.as_ref().map(|h| h.current());
            if let Some(state) = committed {
                self.apply_state(state);
            }
        }
    }

    fn nudge_tone(&self, delta: i32) {
        if self.inner.borrow().before_held {
            return;
        }
        if let Some(probe) = self.probe_readout() {
            let id = probe.control;
            self.control_commit(
                control_index(id),
                self.value(id) + spec(id).step * f64::from(delta),
            );
        }
    }

    pub fn open_variation(&self, idx: usize) {
        let Some(&control) = ALL.get(idx) else { return };
        if !self.is_loaded() {
            return;
        }
        self.close_compare();
        self.refresh_probe();
        if let Some(ui) = self.ui.upgrade() {
            ui.set_strip_selected(2);
            ui.set_strip_open(true);
            ui.invoke_focus_keys();
        }
        self.queue_variations(control, spec(control).strip_step);
    }

    fn queue_variations(&self, control: ControlId, step: f64) {
        let rev = self.worker.strip_rev.fetch_add(1, Ordering::Relaxed) + 1;
        let mut i = self.inner.borrow_mut();
        let center = i.state.get(control);
        let states: [SemanticState; 5] = std::array::from_fn(|n| {
            let mut state = i.state.clone();
            state.set(control, round3(center + (n as f64 - 2.0) * step));
            state
        });
        let values = std::array::from_fn(|n| states[n].get(control));
        let batch = TileBatch::new(values.map(|v| format_value(control, v)));
        let tiles = batch.tiles.clone();
        i.photo.strip = Some(Variation {
            control,
            step,
            values,
            batch,
        });
        drop(i);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_strip_title(
                format!(
                    "{} · step {}",
                    spec(control).label,
                    format_value(control, step).trim_start_matches('+')
                )
                .into(),
            );
            ui.set_strip_tiles(ModelRc::from(tiles));
        }
        let _ = self.worker.tx.send(Req::Variants {
            rev,
            states: Vec::from(states),
        });
    }

    fn variation_wheel(&self, direction: i32) {
        let Some((id, step)) = self
            .inner
            .borrow()
            .photo
            .strip
            .as_ref()
            .map(|s| (s.control, s.step))
        else {
            return;
        };
        let sp = spec(id);
        let next = round3((step * 1.5_f64.powi(direction)).clamp(sp.step, (sp.max - sp.min) / 4.0));
        if next != step {
            self.queue_variations(id, next);
        }
    }

    pub fn variation_hashes(&self) -> [Option<u64>; 5] {
        self.inner
            .borrow()
            .photo
            .strip
            .as_ref()
            .map_or([None; 5], |s| s.batch.hashes)
    }

    pub(super) fn on_variant(&self, rev: u64, tile: usize, result: Result<VariantFrame, String>) {
        if self.worker.strip_rev.load(Ordering::Relaxed) != rev {
            return;
        }
        let mut i = self.inner.borrow_mut();
        if let Some(compare) = &mut i.compare {
            compare.batch.receive(rev, tile, result);
            drop(i);
            self.refresh_canvas();
        } else if let Some(strip) = &mut i.photo.strip {
            strip.batch.receive(rev, tile, result);
        }
    }

    fn apply_variation(&self, tile: usize) {
        let selected = self
            .inner
            .borrow()
            .photo
            .strip
            .as_ref()
            .and_then(|s| s.values.get(tile).copied().map(|value| (s.control, value)));
        if let Some((id, value)) = selected {
            self.close_variation(true);
            self.control_commit(control_index(id), value);
        }
    }

    pub(super) fn close_variation(&self, restore_focus: bool) {
        let Some(strip) = self.inner.borrow_mut().photo.strip.take() else {
            return;
        };
        self.worker.strip_rev.fetch_add(1, Ordering::Relaxed);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_strip_open(false);
            ui.set_strip_tiles(ModelRc::default());
            if restore_focus {
                ui.invoke_focus_row(control_index(strip.control) as i32);
            }
        }
    }
}
