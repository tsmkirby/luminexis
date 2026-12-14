use super::{Controller, control_index, format_value, round3};
use crate::photo::{Probe, pixel};
use crate::worker::{Req, VariantFrame};
use crate::{MainWindow, VariantTile};
use lx_core::ImageF32;
use lx_semantic::mixer::{self, band_weights, edit_weights, has_colour, sample_ucs, Band, MixerChannel, MixerId};
use lx_semantic::{ALL, ControlId, SemanticState, spec};
use slint::{Image, Model, ModelRc, VecModel};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

const AXIS_LOCK_PX: f32 = 6.0;
const DRAG_PER_PX: f64 = 0.5;
const DRAG_FINE: f64 = 0.25;
const NO_COLOUR: &str = "No colour here — try a more saturated spot";

#[derive(Default)]
pub(super) struct PhotoControls {
    pub probe: Option<(u32, u32)>,
    gesture: Option<Gesture>,
    gesture_rev: u64,
    strip: Option<Variation>,
}

impl PhotoControls {
    pub fn tone_mask_current(&self, rev: u64) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.rev == rev && matches!(g.lock, Lock::Tone { .. }))
    }
    pub fn colour_mask_current(&self, rev: u64) -> bool {
        self.gesture.as_ref().is_some_and(|g| g.rev == rev && matches!(g.lock, Lock::Colour { .. }))
    }
}

struct Gesture {
    rev: u64,
    press_x: f32,
    press_y: f32,
    lock: Lock,
    ctrl: bool,
    alt: bool,
    neutral: bool,
    weights: [f64; 8],
    mixer_start: [f64; 24],
    tone_control: ControlId,
    tone_value: f64,
    frame: Arc<ImageF32>,
}

enum Lock {
    Pending,
    Tone { control: ControlId, last_y: f32, value: f64 },
    Colour { channel: MixerChannel, last_x: f32, values: [f64; 24] },
    Rejected,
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

fn signed_band(v: f64) -> String {
    let r = round3(v);
    let whole = (r - r.round()).abs() < 5e-4;
    let body = if whole { format!("{}", r.abs().round() as i64) } else { format!("{:.1}", r.abs()) };
    if r < -5e-4 { format!("−{body}") } else if r > 5e-4 { format!("+{body}") } else { "0".into() }
}

fn colour_readout(channel: MixerChannel, start: &[f64; 24], values: &[f64; 24], weights: &[f64; 8]) -> String {
    let mut bands = Vec::new();
    for band in Band::ALL {
        let i = mixer::index(MixerId::new(band, channel));
        let d = round3(values[i]) - round3(start[i]);
        if d.abs() >= 0.5 {
            bands.push((weights[band as usize].abs(), band, round3(values[i])));
        }
    }
    bands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut text = channel.label().to_string();
    for (_, band, shown) in bands.iter().take(6) {
        text.push_str(" · ");
        text.push_str(band.label());
        text.push(' ');
        text.push_str(&signed_band(*shown));
    }
    text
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
        ui.on_canvas_press(move |x, y, sx, sy, ctrl, alt| c.start_canvas(x, y, sx, sy, ctrl, alt));
        let c = self.clone();
        ui.on_canvas_move(move |sx, sy, shift| c.move_canvas(sx, sy, shift));
        let c = self.clone();
        ui.on_canvas_release(move |commit| c.end_canvas(commit));
        let c = self.clone();
        ui.on_tone_nudge(move |delta| c.nudge_tone(delta));
        let c = self.clone();
        ui.on_colour_nudge(move |dir, shift, ctrl, alt| c.nudge_colour(dir, shift, ctrl, alt));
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

    fn start_canvas(&self, x: f32, y: f32, sx: f32, sy: f32, ctrl: bool, alt: bool) {
        if self.inner.borrow().before_held {
            self.clear_gesture_chrome();
            return;
        }
        self.set_probe(x, y);
        let (Some(ui), Some(frame), Some(probe)) =
            (self.ui.upgrade(), self.probe_frame(), self.probe_readout())
        else {
            self.clear_gesture_chrome();
            return;
        };
        let (px, py) = self.probe_position().unwrap_or((frame.w / 2, frame.h / 2));
        let rgb = pixel(&frame, (px.min(frame.w - 1), py.min(frame.h - 1)));
        let sample = sample_ucs(rgb);
        let mut i = self.inner.borrow_mut();
        i.photo.gesture_rev += 1;
        let rev = i.photo.gesture_rev;
        let shift = i.state.hue_shift();
        let mixer_start = std::array::from_fn(|n| i.state.mixer(mixer::IDS[n]));
        i.photo.gesture = Some(Gesture {
            rev,
            press_x: sx,
            press_y: sy,
            lock: Lock::Pending,
            ctrl,
            alt,
            neutral: !has_colour(rgb),
            weights: edit_weights(band_weights(sample.hue, shift)),
            mixer_start,
            tone_control: probe.control,
            tone_value: i.state.get(probe.control),
            frame,
        });
        drop(i);
        ui.set_gesture_live(true);
        ui.set_tone_dragging(false);
        ui.set_colour_dragging(false);
        ui.set_gesture_note(false);
        ui.set_tone_mask(Image::default());
        ui.set_colour_mask(Image::default());
    }

    fn move_canvas(&self, x: f32, y: f32, shift: bool) {
        enum Kind { Tone, Colour, Rejected }
        struct Step {
            kind: Kind,
            tone: Option<(ControlId, f64)>,
            colour: Option<[f64; 24]>,
            text: String,
            mask_tone: Option<(u64, Arc<ImageF32>, ControlId)>,
            mask_colour: Option<(u64, Arc<ImageF32>, [f64; 8])>,
        }
        let step = {
            let mut i = self.inner.borrow_mut();
            let Some(g) = i.photo.gesture.as_mut() else { return };
            let mut just_locked = false;
            if matches!(g.lock, Lock::Pending) {
                let dx = x - g.press_x;
                let dy = y - g.press_y;
                if dx.hypot(dy) < AXIS_LOCK_PX {
                    return;
                }
                just_locked = true;
                if g.ctrl || g.alt || dx.abs() >= dy.abs() {
                    if g.neutral {
                        g.lock = Lock::Rejected;
                    } else {
                        let channel = if g.ctrl {
                            MixerChannel::Hue
                        } else if g.alt {
                            MixerChannel::Lum
                        } else {
                            MixerChannel::Sat
                        };
                        g.lock = Lock::Colour { channel, last_x: g.press_x, values: g.mixer_start };
                    }
                } else {
                    g.lock = Lock::Tone { control: g.tone_control, last_y: g.press_y, value: g.tone_value };
                }
            }
            let weights = g.weights;
            let start = g.mixer_start;
            let rev = g.rev;
            let frame = just_locked.then(|| g.frame.clone());
            let fine = if shift { DRAG_FINE } else { 1.0 };
            match &mut g.lock {
                Lock::Pending => return,
                Lock::Rejected => Step {
                    kind: Kind::Rejected,
                    tone: None,
                    colour: None,
                    text: NO_COLOUR.into(),
                    mask_tone: None,
                    mask_colour: None,
                },
                Lock::Tone { control, last_y, value } => {
                    let id = *control;
                    let scale = if id == ControlId::Exposure { 0.01 } else { DRAG_PER_PX };
                    let delta = f64::from(*last_y - y) * scale * fine;
                    *last_y = y;
                    let sp = spec(id);
                    *value = (*value + delta).clamp(sp.min, sp.max);
                    let v = *value;
                    Step {
                        kind: Kind::Tone,
                        tone: Some((id, v)),
                        colour: None,
                        text: format!("{} {}", spec(id).label, format_value(id, round3(v))),
                        mask_tone: frame.map(|frame| (rev, frame, id)),
                        mask_colour: None,
                    }
                }
                Lock::Colour { channel, last_x, values } => {
                    let channel = *channel;
                    let delta = f64::from(x - *last_x) * DRAG_PER_PX * fine;
                    *last_x = x;
                    for band in Band::ALL {
                        let w = weights[band as usize];
                        if w == 0.0 {
                            continue;
                        }
                        let id = MixerId::new(band, channel);
                        let idx = mixer::index(id);
                        let sp = mixer::spec(id);
                        values[idx] = (values[idx] + w * delta).clamp(sp.min, sp.max);
                    }
                    let now = *values;
                    Step {
                        kind: Kind::Colour,
                        tone: None,
                        colour: Some(now),
                        text: colour_readout(channel, &start, &now, &weights),
                        mask_tone: None,
                        mask_colour: frame.map(|frame| (rev, frame, weights)),
                    }
                }
            }
        };
        match step.kind {
            Kind::Tone => {
                let (id, value) = step.tone.unwrap();
                self.control_live(control_index(id), value);
            }
            Kind::Colour => self.write_mixer_live(&step.colour.unwrap()),
            Kind::Rejected => {}
        }
        if let Some((rev, frame, control)) = step.mask_tone {
            let _ = self.worker.tx.send(Req::ToneMask { rev, frame, control });
        }
        if let Some((rev, frame, weights)) = step.mask_colour {
            let _ = self.worker.tx.send(Req::ColourMask { rev, frame, weights });
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_tone_dragging(matches!(step.kind, Kind::Tone));
            ui.set_colour_dragging(matches!(step.kind, Kind::Colour));
            ui.set_gesture_note(matches!(step.kind, Kind::Rejected));
            ui.set_tone_text(step.text.into());
        }
    }

    fn end_canvas(&self, commit: bool) {
        let gesture = self.inner.borrow_mut().photo.gesture.take();
        self.clear_gesture_chrome();
        let Some(gesture) = gesture else { return };
        let edited = matches!(gesture.lock, Lock::Tone { .. } | Lock::Colour { .. });
        if !commit || !edited {
            if !commit && edited {
                let committed = self.inner.borrow().history.as_ref().map(|h| h.current());
                if let Some(state) = committed {
                    self.apply_state(state);
                }
            }
            return;
        }
        match gesture.lock {
            Lock::Tone { control, value, .. } => self.control_commit(control_index(control), value),
            Lock::Colour { values, .. } => {
                {
                    let mut i = self.inner.borrow_mut();
                    for id in mixer::IDS {
                        i.state.set_mixer(id, round3(values[mixer::index(id)]));
                    }
                }
                self.commit_current();
            }
            Lock::Pending | Lock::Rejected => {}
        }
    }

    fn clear_gesture_chrome(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_gesture_live(false);
            ui.set_tone_dragging(false);
            ui.set_colour_dragging(false);
            ui.set_gesture_note(false);
            ui.set_tone_mask(Image::default());
            ui.set_colour_mask(Image::default());
        }
    }

    /// Weights of the inspector probe, when that pixel is above the chroma gate.
    pub(super) fn probe_weights(&self) -> Option<[f64; 8]> {
        let frame = self.probe_frame()?;
        let (x, y) = self.probe_position().unwrap_or((frame.w / 2, frame.h / 2));
        let rgb = pixel(&frame, (x.min(frame.w - 1), y.min(frame.h - 1)));
        let sample = sample_ucs(rgb);
        if !has_colour(rgb) {
            return None;
        }
        let shift = self.inner.borrow().state.hue_shift();
        Some(edit_weights(band_weights(sample.hue, shift)))
    }

    pub(super) fn sky_weights(&self) -> [f64; 8] {
        self.probe_weights().unwrap_or_else(mixer::sky_fallback_weights)
    }

    fn nudge_colour(&self, dir: i32, shift: bool, ctrl: bool, alt: bool) {
        if dir == 0 || self.inner.borrow().before_held || !self.is_loaded() {
            return;
        }
        let channel = if ctrl { MixerChannel::Hue } else if alt { MixerChannel::Lum } else { MixerChannel::Sat };
        let Some(weights) = self.probe_weights() else {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_gesture_note(true);
                ui.set_tone_text(NO_COLOUR.into());
            }
            return;
        };
        if let Some(ui) = self.ui.upgrade() {
            ui.set_gesture_note(false);
        }
        let step = mixer::spec(MixerId::new(Band::Red, channel)).step * if shift { 10.0 } else { 1.0 } * f64::from(dir);
        self.edit(|s| {
            for band in Band::ALL {
                let w = weights[band as usize];
                if w.abs() < mixer::WEIGHT_FLOOR {
                    continue;
                }
                let id = MixerId::new(band, channel);
                s.set_mixer(id, round3(s.mixer(id) + w * step));
            }
        });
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
