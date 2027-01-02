use super::{ALL, Controller, MainWindow, SemanticState, control_index, format_value, same_edit};
use crate::edit::History;
use crate::instruments::{AnalysisQueue, Input, PlotSizes};
use crate::photo::{TONE_CONTROLS, tone_edges};
use crate::revision::RenderReq;
use crate::worker::{Req, VariantFrame, viewport_fit};
use crate::{BandDot, GradeHandle, RiverNode, RollPhoto};
use lx_semantic::mixer::{self, Band, MixerChannel, MixerId};
use lx_semantic::{GradeRange, spec};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Shell {
    analysis: AnalysisQueue,
    plot_sizes: PlotSizes,
    pub(super) harmony: super::harmony::HarmonyState,
    pub(super) analysed: Weak<crate::worker::PhotoFrame>,
    pub live_pixels: Option<SharedPixelBuffer<Rgba8Pixel>>,
    pub before_pixels: Option<SharedPixelBuffer<Rgba8Pixel>>,
    range: Option<(i32, usize, u64)>,
    drag: Option<StripDrag>,
    colour_drag: Option<ColourDrag>,
    wheel_pending: Option<usize>,
    wheel_timer: slint::Timer,
    pub river_preview: Option<RiverPreview>,
    roll: Vec<(PathBuf, Image)>,
    roll_visible: Option<Vec<usize>>,
    roll_burst: bool,
    roll_selection: std::collections::HashSet<PathBuf>,
    active_photo: Option<usize>,
    pending_photo: Option<usize>,
    session_pins: HashMap<usize, Vec<i64>>,
}

impl Shell {
    pub fn loading(&self) -> bool {
        self.pending_photo.is_some()
    }

    pub(super) fn active_path(&self) -> Option<&Path> {
        self.active_photo.map(|index| self.roll[index].0.as_path())
    }

    pub(super) fn pending_path(&self) -> Option<&Path> {
        self.pending_photo.and_then(|index| self.roll.get(index).map(|(path, _)| path.as_path()))
    }

    pub(super) fn selected_roll_paths(&self) -> Vec<PathBuf> {
        self.roll.iter().filter(|(path, _)| self.roll_selection.contains(path))
            .map(|(path, _)| path.clone()).collect()
    }

}

pub(super) fn reduce_motion() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, value: *mut i32, flags: u32) -> i32;
        }
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut enabled = 1;
        // Windows writes a BOOL for SPI_GETCLIENTAREAANIMATION.
        (unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut enabled, 0) != 0 })
            && enabled == 0
    }
    #[cfg(not(windows))]
    false
}

pub(super) struct RiverPreview {
    node: usize,
    rev: u64,
    pub image: Option<Image>,
    pixels: Option<SharedPixelBuffer<Rgba8Pixel>>,
    frame: Option<Arc<crate::worker::PhotoFrame>>,
}

struct StripDrag {
    strip: i32,
    index: usize,
    last_y: f32,
    value: f64,
}

/// Colour-strip band drag. The direction locks after [`LOCK_PX`]: vertical = luminance, horizontal = hue, and
/// Shift (any direction) = saturation.
struct ColourDrag {
    band: Band,
    x0: f32,
    y0: f32,
    /// One band spacing on the even axis, px. Hue +-100 = one spacing.
    spacing: f32,
    lock: Option<MixerChannel>,
    start: [f64; 3],
    value: f64,
}

pub const LOCK_PX: f32 = 5.0;
const WHEEL_STEP: f64 = 5.0;
const WHEEL_IDLE: Duration = Duration::from_millis(600);

/// Display hues of the eight bands on the standard colour wheel (as the strip's dots and blocks draw them).
const BAND_HUES: [f64; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 225.0, 270.0, 315.0];

/// Shift of a band's displayed hue, degrees: a fraction of the way to the neighbouring band in the shift's direction.
pub(super) fn display_hue_shift(band: usize, v: f64) -> f64 {
    if v == 0.0 {
        return 0.0;
    }
    let here = BAND_HUES[band];
    let n = BAND_HUES[(band + if v > 0.0 { 1 } else { 7 }) % 8];
    let d = if v > 0.0 { (n - here).rem_euclid(360.0) } else { -(here - n).rem_euclid(360.0) };
    d * v.abs() / 100.0
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [u8; 3] {
    let (s, l) = (s / 100.0, l / 100.0);
    let a = s * l.min(1.0 - l);
    let f = |n: f64| {
        let k = (n + h / 30.0).rem_euclid(12.0);
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [f(0.0), f(8.0), f(4.0)].map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// The band's resulting colour: hue shift, saturation and luminance applied to a mid-strength swatch.
pub(super) fn band_colour(band: usize, hue: f64, sat: f64, lum: f64) -> [u8; 3] {
    let h = (BAND_HUES[band] + display_hue_shift(band, hue)).rem_euclid(360.0);
    let s = (80.0 * (1.0 + sat / 100.0)).clamp(0.0, 100.0);
    let l = (62.0 + lum * 0.22).clamp(12.0, 88.0);
    hsl_to_rgb(h, s, l)
}

/// The strip dot and Colour panel block for one band.
pub(super) fn band_dot(st: &SemanticState, band: Band) -> BandDot {
    let v = |c| st.mixer(MixerId::new(band, c));
    let (h, s, l) = (v(MixerChannel::Hue), v(MixerChannel::Sat), v(MixerChannel::Lum));
    let parts: Vec<String> = [("H", h), ("S", s), ("L", l)]
        .into_iter()
        .filter(|(_, x)| *x != 0.0)
        .map(|(t, x)| format!("{t}{}", format_value_signed(x)))
        .collect();
    let [r, g, b] = band_colour(band as usize, h, s, l);
    BandDot {
        hue: (h / 100.0) as f32,
        sat: (s / 100.0) as f32,
        lum: (l / 100.0) as f32,
        colour: slint::Color::from_rgb_u8(r, g, b),
        text: parts.join(" ").into(),
        short: match parts.len() {
            0 => "".into(),
            1 => parts[0].clone().into(),
            _ => "●".into(),
        },
        changed: !parts.is_empty(),
    }
}

fn format_value_signed(v: f64) -> String {
    let t = super::format_mixer(v);
    t.replace('-', "\u{2212}")
}

pub(super) fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

const SHORT_ZONES: [&str; 5] = ["Blk", "Shd", "Exp", "Hi", "Wh"];

pub(super) fn grade_handle(range: GradeRange, state: &SemanticState) -> GradeHandle {
    format_grade_handle(range, state.live_wheel_request(range))
}

pub(super) fn format_grade_handle(range: GradeRange, grade: lx_semantic::Grade) -> GradeHandle {
    let angle = grade.hue.to_radians();
    let neutral_offset = if grade.chroma == 0.0 {
        (range as i32 - 1) as f32 * 24.0
    } else {
        0.0
    };
    GradeHandle {
        degrees: grade.hue as f32,
        strength: grade.chroma as f32,
        x: 122.0 + neutral_offset + (100.0 * grade.chroma * angle.sin()) as f32,
        y: 122.0 - (100.0 * grade.chroma * angle.cos()) as f32,
        hue: format!("{:.1}", grade.hue).into(),
        chroma: format!("{:.3}", grade.chroma).into(),
        luminance: format!("{:+.3}", grade.luminance).into(),
        clamped: false,
    }
}

pub(super) fn edit_label(before: &SemanticState, after: &SemanticState) -> String {
    if before.perspective_guides() != after.perspective_guides() {
        return "Perspective guides".into();
    }
    if before.geometry() != after.geometry() {
        return "Crop and geometry".into();
    }
    if before.mask_layers != after.mask_layers {
        if after.mask_layers.len() > before.mask_layers.len() {
            if let Some(layer) = after.mask_layers.last() {
                return if layer.group { "New group" }
                else if layer.parent.is_some() { "Add mask to group" }
                else { "New mask" }.into();
            }
        }
        if after.mask_layers.len() < before.mask_layers.len() {
            let ungrouped = before.mask_layers.iter().any(|layer| {
                layer.group && !after.mask_layers.iter().any(|remaining| remaining.id == layer.id)
            });
            return if ungrouped { "Ungroup" } else { "Delete mask" }.into();
        }
        if before.mask_layers.iter().zip(&after.mask_layers)
            .any(|(old, new)| old.id == new.id && old.parent != new.parent)
        {
            return "Move mask or group".into();
        }
        return "Edit mask".into();
    }
    if before.hot_pixels() != after.hot_pixels() {
        return format!("Hot pixels {}", ["Off","Normal","Aggressive"][after.hot_pixels() as usize]);
    }
    if before.defringe().enabled() != after.defringe().enabled() {
        return format!("Defringe {}",if after.defringe().enabled() {"on"} else {"off"});
    }
    let ca = after.chromatic_aberration();
    if ca != before.chromatic_aberration() {
        return if ca.raw != before.chromatic_aberration().raw {
            format!("Remove chromatic aberration {}", if ca.raw { "on" } else { "off" })
        } else { format!("Remaining fringes {}", ca.amount) };
    }
    let defringe = after.defringe();
    if let Some(id) = lx_semantic::defringe::Control::ALL.into_iter()
        .find(|&id| before.defringe().get(id) != defringe.get(id))
    {
        return format!("Defringe {} {:.0}", id.label(), defringe.get(id));
    }
    let sharpening = after.sharpening();
    if let Some(id) = lx_semantic::sharpening::Control::ALL.into_iter()
        .find(|&id| before.sharpening().get(id) != sharpening.get(id))
    {
        return format!("Sharpening {} {}", id.label(), super::sharpening::formatted(id, sharpening));
    }
    if before.character() != after.character() {
        return after.character().label().into();
    }
    if before.wb_preset != after.wb_preset {
        return after.wb_preset.label().into();
    }
    let auto_ids = [
        lx_semantic::ControlId::Exposure,
        lx_semantic::ControlId::Contrast,
        lx_semantic::ControlId::Highlights,
        lx_semantic::ControlId::Shadows,
        lx_semantic::ControlId::Whites,
        lx_semantic::ControlId::Blacks,
        lx_semantic::ControlId::Vibrance,
        lx_semantic::ControlId::Saturation,
    ];
    let auto_changed = auto_ids.iter().filter(|&&id| before.get(id) != after.get(id)).count();
    let other_changed = ALL.iter().any(|&id| !auto_ids.contains(&id) && before.get(id) != after.get(id));
    if auto_changed > 1 && !other_changed {
        return "Auto".into();
    }
    if let Some(&id) = ALL.iter().find(|&&id| before.get(id) != after.get(id)) {
        return format!("{} {}", spec(id).label, format_value(id, after.get(id)));
    }
    if let Some(id) = mixer::IDS
        .iter()
        .find(|&&id| before.mixer(id) != after.mixer(id))
    {
        return format!("{} {}", id.band.label(), id.channel.short());
    }
    if before.retouch() != after.retouch() {
        let a = &before.retouch().patches;
        let b = &after.retouch().patches;
        return if b.is_empty() { "Reset repairs" }
        else if b.len() < a.len() { "Delete repair" }
        else if b.len() > a.len() {
            match b.last().unwrap().method {
                lx_semantic::retouch::Method::Clone => "Clone",
                _ => "Heal",
            }
        } else if let Some((p,q)) = a.iter().zip(b).find(|(p,q)| p != q) {
            if p.method != q.method { "Repair method" }
            else if p.radius != q.radius { "Repair size" }
            else if p.feather != q.feather { "Repair feather" }
            else if p.opacity != q.opacity { "Repair opacity" }
            else if p.source != q.source { "Move source" }
            else { "Move repair" }
        } else { "Heal and clone" }.into();
    }
    if before.effects()!=after.effects() {return "Effects".into();}
    if before.calibration() != after.calibration() { return "Colour Calibration".into(); }
    if before.noise() != after.noise() { return "Noise".into(); }
    if before.tone_curve() != after.tone_curve() {
        return "Tone Curve".into();
    }
    if !before.same_grading(after) {
        return "Color grading".into();
    }
    if before.look.map(|l| (l.hash, l.base)) != after.look.map(|l| (l.hash, l.base))
        || before.camera_profile != after.camera_profile
    {
        return "Profile".into();
    }
    if before.look != after.look {
        return "Profile amount".into();
    }
    if before.camera_profile_curve != after.camera_profile_curve {
        return "Profile contrast curve".into();
    }
    if before.lens_profile != after.lens_profile || before.lens_options != after.lens_options {
        return "Lens profile".into();
    }
    "Rendering values".into()
}

impl Controller {
    pub(super) fn wire_shell(self: &Rc<Self>, ui: &MainWindow) {
        ui.set_tone_edges(model(tone_edges().to_vec()));
        ui.set_tone_labels(model(TONE_CONTROLS.map(|id| spec(id).label.into()).to_vec()));
        ui.set_short_tone_labels(model(SHORT_ZONES.map(Into::into).to_vec()));
        ui.set_tone_values(model(vec![0.0; TONE_CONTROLS.len()]));
        ui.set_tone_readouts(model(vec![slint::SharedString::default(); TONE_CONTROLS.len()]));
        let c = self.clone();
        ui.on_ribbon_hover(move |strip, i| c.hover_range(strip, i));
        let c = self.clone();
        ui.on_ribbon_press(move |strip, index, channel, y| c.strip_press(strip, index, channel, y));
        let c = self.clone();
        ui.on_ribbon_move(move |y, fine| c.strip_move(y, fine));
        let c = self.clone();
        ui.on_ribbon_release(move |commit| c.strip_release(commit));
        let c = self.clone();
        ui.on_ribbon_nudge(move |strip, index, channel, dir, fine| {
            c.strip_press(strip, index, channel, 0.0);
            // Colour strip keys step 5, Alt 1; tone keys keep their control step, Alt a quarter.
            let step = if strip == 0 {
                let Some(&id) = TONE_CONTROLS.get(index as usize) else {
                    return;
                };
                spec(id).step
            } else {
                5.0
            };
            let fine_k = if strip == 0 { 0.25 } else { 0.2 };
            c.adjust_strip(f64::from(dir) * step * if fine { fine_k } else { 1.0 });
            c.strip_release(true);
        });
        let c = self.clone();
        ui.on_band_press(move |band, x, y, spacing, shift| c.band_press(band, x, y, spacing, shift));
        let c = self.clone();
        ui.on_band_move(move |x, y, shift, fine| c.band_move(x, y, shift, fine));
        let c = self.clone();
        ui.on_band_wheel(move |band, dir, fine| {
            c.band_wheel(band, dir, fine);
            c.arm_wheel_timer();
        });
        let c = self.clone();
        ui.on_ribbon_reset(move |strip, index, channel| {
            if strip == 0 {
                if let Some(id) = TONE_CONTROLS.get(index as usize) {
                    c.control_reset(control_index(*id));
                }
            } else if let Some(&band) = Band::ALL.get(index as usize) {
                if channel < 0 {
                    // Double-click or Delete on a colour-strip band: reset all three of its channels in one edit.
                    c.edit(|s| {
                        for ch in MixerChannel::ALL {
                            s.set_mixer(MixerId::new(band, ch), 0.0);
                        }
                    });
                } else {
                    c.mixer_reset(mixer::index(MixerId::new(band, Self::ribbon_channel(channel))));
                }
            }
        });
        let c = self.clone();
        ui.on_clear_range(move || c.clear_range());
        let c = self.clone();
        ui.on_clipping_changed(move || {
            if let Some(ui) = c.ui.upgrade() {
                ui.set_clipping_mask(Image::default());
            }
            c.refresh_instruments();
        });
        let c = self.clone();
        ui.on_river_pin(move || {
            if let Some(history) = c.inner.borrow_mut().history.as_mut() {
                history.pin();
            }
            c.show_river();
        });
        ui.on_river_nearest({
            let weak = ui.as_weak();
            move |along, cross, pitch, scale| {
                let Some(ui) = weak.upgrade() else {
                    return -1;
                };
                ui.get_river_nodes()
                    .iter()
                    .enumerate()
                    .map(|(index, node)| {
                        let da = along - (16.0 + node.depth as f32 * pitch);
                        let db = cross - node.cross * scale;
                        (index as i32, da.abs() + db.abs() * 0.85)
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map_or(-1, |(index, _)| index)
            }
        });
        let c = self.clone();
        ui.on_river_hover(move |id| c.hover_river(id));
        let c = self.clone();
        ui.on_river_restore(move |id| c.restore_river(id));
        let c = self.clone();
        ui.on_zones_change(move |b, v| {
            if !c.is_loaded() { return; }
            let mut inner = c.inner.borrow_mut();
            let mut grade = inner.state.live_grade();
            grade.crossovers = lx_grade::Crossovers::from_controls(b as f32, v as f32);
            inner.state.set_live_grade(grade);
            drop(inner);
            c.sync_render(false, Instant::now());
            c.show_all();
        });
        let c = self.clone();
        ui.on_grade_drag(move |idx, x, y| {
            if !c.is_loaded() {
                return;
            }
            if let Some(&range) = GradeRange::ALL.get(idx as usize) {
                let mut inner = c.inner.borrow_mut();
                let i = &mut *inner;
                let mut grade = i.state.live_wheel_request(range);
                let (x, y) = (f64::from(x), f64::from(y));
                grade.chroma = x.hypot(y).min(1.0);
                if grade.chroma > 0.0 {
                    grade.hue = x.atan2(-y).to_degrees().rem_euclid(360.0);
                }
                i.state.set_live_wheel_grade(range, grade);
                drop(inner);
                c.sync_render(false, Instant::now());
                c.show_all();
            }
        });
        let c = self.clone();
        ui.on_grade_finish(move |commit| {
            if commit {
                c.commit_current();
            } else {
                let current = c.inner.borrow().history.as_ref().map(|h| h.current());
                if let Some(state) = current {
                    c.apply_state(state);
                }
            }
        });
        let c = self.clone();
        ui.on_grade_reset(move |idx| {
            if let Some(&range) = GradeRange::ALL.get(idx as usize) {
                c.edit(|s| s.reset_live_wheel_grade(range));
            }
        });
        let c = self.clone();
        ui.on_grade_value(move |idx, field, text| {
            if let (Some(&range), Ok(value)) = (
                GradeRange::ALL.get(idx as usize),
                text.trim().parse::<f64>(),
            ) {
                c.edit(|s| {
                    if field == 2 {
                        let mut g = s.live_wheel_request(range);
                        g.luminance = value;
                        s.set_live_wheel_grade(range, g);
                    } else {
                        let mut g = s.live_wheel_request(range);
                        if field == 0 {
                            g.hue = value.clamp(0.0, 360.0);
                        } else {
                            g.chroma = value.clamp(0.0, 1.0);
                        }
                        s.set_live_wheel_grade(range, g);
                    }
                });
            }
            c.show_all();
        });
        let c = self.clone();
        ui.on_grade_nudge(move |idx, dx, dy, luminance| {
            if let Some(&range) = GradeRange::ALL.get(idx as usize) {
                c.edit(|s| {
                    if luminance {
                        let mut g = s.live_wheel_request(range);
                        g.luminance += f64::from(dy) * 0.01;
                        s.set_live_wheel_grade(range, g);
                    } else {
                        let mut g = s.live_wheel_request(range);
                        g.hue = (g.hue + f64::from(dx)).rem_euclid(360.0);
                        g.chroma = (g.chroma + f64::from(dy) * 0.01).clamp(0.0, 1.0);
                        s.set_live_wheel_grade(range, g);
                    }
                });
            }
        });
        let c = self.clone();
        ui.on_roll_selected(move |n| c.select_photo(n as usize));
        let c = self.clone();
        ui.on_roll_select_modified(move |n, shift, control| c.select_roll_modified(n as usize, shift, control));
    }

    pub(super) fn show_shell_state(&self, st: &SemanticState, ui: &MainWindow) {
        let describe = |range: std::ops::Range<usize>| {
            range
                .filter_map(|i| {
                    let id = ALL[i];
                    (st.get(id) != spec(id).neutral)
                        .then(|| format!("{} {}", spec(id).label, format_value(id, st.get(id))))
                })
                .collect::<Vec<_>>()
        };
        let mut light = describe(0..8);
        light.extend(describe(10..ALL.len()));
        if st.wb_preset != lx_semantic::WbPreset::AsShot {
            light.insert(0, st.wb_preset.label().into());
        }
        let mut colour = describe(8..10);
        if st.mixer_edit_count() > 0 {
            colour.push(format!("Mixer {}", st.mixer_edit_count()));
        }
        if st.grading_edit_count() > 0 {
            colour.push(format!("Grade {}", st.grading_edit_count()));
        }
        ui.set_light_summary(if light.is_empty() {
            "As shot · no changes".into()
        } else {
            light.join(" · ").into()
        });
        ui.set_colour_summary(if colour.is_empty() {
            "No changes".into()
        } else {
            colour.join(" · ").into()
        });
        ui.set_colour_changed(
            describe(8..10).len() as i32 + st.mixer_edit_count() + st.grading_edit_count(),
        );
        ui.set_light_changed(light.len() as i32);
        ui.set_rendering_changed(st.rendering_edit_count());
        let [blend, balance] = st.live_grade().crossovers.controls();
        ui.set_blending(blend as i32);
        ui.set_balance(balance as i32);
        for (n, range) in GradeRange::ALL.into_iter().enumerate() {
            let handle = grade_handle(range, st);
            if n == self.grade_handles.row_count() {
                self.grade_handles.push(handle);
            } else if self.grade_handles.row_data(n).as_ref() != Some(&handle) {
                self.grade_handles.set_row_data(n, handle);
            }
        }
        let values = TONE_CONTROLS.map(|id| (st.get(id) / spec(id).max) as f32);
        if !ui.get_tone_values().iter().eq(values) {
            ui.set_tone_values(model(values.to_vec()));
        }
        let readouts = TONE_CONTROLS.map(|id| slint::SharedString::from(format_value(id, st.get(id))));
        if !ui.get_tone_readouts().iter().eq(readouts.iter().cloned()) {
            ui.set_tone_readouts(model(readouts.to_vec()));
        }
    }

    pub(super) fn update_fit(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let scale = ui.window().scale_factor();
        ui.set_device_scale(scale);
        let fit = viewport_fit(ui.get_fit_width() * scale, ui.get_fit_height() * scale);
        if !self.worker.set_fit(fit) || !self.is_loaded() {
            return;
        }
        self.invalidate_harmony();
        self.clear_river();
        self.clear_range();
        self.close_compare();
        self.close_variation(false);
        let mut i = self.inner.borrow_mut();
        let mut state = i.state.clone();
        self.geometry_preview(&mut state);
        let rev = i.gate.next();
        i.deferred_fit = None;
        self.clear_overview();
        i.inputs.insert(rev, (Instant::now(), state.clone()));
        i.last_sent = Some(state.clone());
        i.shown_state = None;
        drop(i);
        self.worker.edits.bump();
        self.worker.detail.bump();
        let _ = self
            .worker
            .tx
            .send(Req::Render(RenderReq { rev, full: true }, Box::new(state)));
        ui.set_render_state("Rendering".into());
    }

    fn plot_sizes(ui: &MainWindow) -> PlotSizes {
        let scale = ui.window().scale_factor();
        let px = |v: f32| (v * scale).round().max(1.0) as u32;
        [
            (px(ui.get_tone_plot_width()), px(ui.get_tone_plot_height())),
            (px(ui.get_hue_plot_width()), px(ui.get_hue_plot_height())),
        ]
    }

    pub(super) fn clear_overview(&self) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_showing_drag_overview(false);
            ui.set_drag_overview(Image::default());
        }
    }

    pub(super) fn show_overview(&self, overview: crate::worker::OverviewFrame) {
        let Some(ui) = self.ui.upgrade() else { return };
        let mut i = self.inner.borrow_mut();
        let Some(live) = i.deferred_fit.as_mut() else { return };
        if overview.chosen != crate::worker::profiles::Chosen::new(&overview.state) { return; }
        let hue_shift = overview.state.hue_shift();
        let frame = &overview.frame;
        let photo = frame.photo.clone();
        let (image, pixels) = super::canvas_image(frame.texture.clone(), frame.pixels.clone());
        live.overview = Some(overview);
        ui.set_drag_overview(image);
        ui.set_showing_drag_overview(true);
        let sizes = Self::plot_sizes(&ui);
        i.shell.plot_sizes = sizes;
        i.shell.analysis.submit(Input {
            frame: photo, pixels, hue_shift, clipping: false, sizes,
        }, true);
    }

    pub(super) fn refresh_instruments(&self) {
        let Some(ui) = self.ui.upgrade() else {
            return;
        };
        let mut i = self.inner.borrow_mut();
        if self.mask_interacting() || ui.get_defringe_dragging() || ui.get_sharpening_dragging() || i.shown_state.as_ref().is_some_and(|s| s.sharpening_preview().is_some()) {
            return;
        }
        // Live drag frames stay on the GPU. Instruments wait for the committed frame.
        if !i.last_full || i.deferred_fit.is_some() {
            return;
        }
        let (frame, pixels) = if i.before_held {
            (i.before_float.clone(), i.shell.before_pixels.clone())
        } else if let Some(preview) = i.shell.river_preview.as_ref().filter(|p| p.frame.is_some()) {
            (preview.frame.clone(), preview.pixels.clone())
        } else {
            (i.last_float.clone(), i.shell.live_pixels.clone())
        };
        if let Some(frame) = frame {
            let hue_shift = i.state.hue_shift();
            let sizes = Self::plot_sizes(&ui);
            i.shell.plot_sizes = sizes;
            let immediate = !i.shell.harmony.dragging() && i.gate.settled();
            i.shell.analysis.submit(Input {
                frame,
                pixels,
                hue_shift,
                clipping: ui.get_clipping_on(),
                sizes,
            }, immediate);
        }
    }

    pub(super) fn expedite_instruments(&self) {
        self.inner.borrow_mut().shell.analysis.expedite();
    }

    pub fn live_instruments_current(&self) -> bool {
        let i = self.inner.borrow();
        i.deferred_fit.is_none() && i.last_float.as_ref().is_some_and(|frame| Weak::ptr_eq(&i.shell.analysed, &Arc::downgrade(frame)))
            && self.ui.upgrade().is_some_and(|ui| {
                let sizes = Self::plot_sizes(&ui);
                let tone = ui.get_tone_density().size();
                let hue = ui.get_hue_density().size();
                (tone.width, tone.height) == sizes[0] && (hue.width, hue.height) == sizes[1]
            })
    }

    pub(super) fn poll_instruments(&self) -> bool {
        if let Some(ui) = self.ui.upgrade() {
            let resized = self.inner.borrow().shell.plot_sizes != Self::plot_sizes(&ui);
            if resized && self.is_loaded() {
                self.refresh_instruments();
            }
        }
        let mut i = self.inner.borrow_mut();
        let Some(done) = i.shell.analysis.poll() else {
            return false;
        };
        let expected = if i.before_held {
            i.before_float.as_ref()
        } else {
            i.shell
                .river_preview
                .as_ref()
                .and_then(|p| p.frame.as_ref())
                .or(i.last_float.as_ref())
        };
        let current = i.deferred_fit.as_ref().map_or_else(
            || expected.is_some_and(|f| Arc::ptr_eq(f, &done.frame)),
            |live| live.overview.as_ref().is_some_and(|o| Arc::ptr_eq(&o.frame.photo, &done.frame)),
        );
        if !current
            || i.state.hue_shift() != done.hue_shift
            || i.shell.plot_sizes != done.sizes
        {
            return false;
        }
        if i.last_float.as_ref().is_some_and(|f| Arc::ptr_eq(f, &done.frame)) {
            i.shell.live_pixels = Some(done.pixels.clone());
        }
        if i.before_float.as_ref().is_some_and(|f| Arc::ptr_eq(f, &done.frame)) {
            i.shell.before_pixels = Some(done.pixels.clone());
        }
        i.shell.analysed = Arc::downgrade(&done.frame);
        i.shell.harmony.set_measurement(&done.frame, done.harmony);
        i.shell.harmony.active_wheel = Some(Image::from_rgba8(done.wheel));
        let wheel = i.shell.harmony.wheel();
        drop(i);
        self.log_line(&format!(
            "instruments {}x{} measure_ms={:.3} plot_ms={:.3} sizes={:?}",
            done.frame.w, done.frame.h, done.measure_ms, done.plot_ms, done.sizes
        ));
        if let Some(ui) = self.ui.upgrade() {
            self.show_harmony();
            ui.set_tone_density(Image::from_rgba8(done.tone));
            ui.set_hue_density(Image::from_rgba8(done.hue));
            if let Some(wheel) = wheel {
                ui.set_wheel_image(wheel);
            }
            if ui.get_clipping_on() {
                if let Some(mask) = done.clipping {
                    ui.set_clipping_mask(Image::from_rgba8(mask));
                }
            }
        }
        true
    }

    fn ribbon_channel(channel: i32) -> MixerChannel {
        match channel {
            0 => MixerChannel::Hue,
            2 => MixerChannel::Lum,
            _ => MixerChannel::Sat,
        }
    }

    fn hover_range(&self, strip: i32, index: i32) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !self.is_loaded()
            || index < 0
            || !ui.get_range_on()
            || ui.get_gesture_live()
            || self.inner.borrow().shell.drag.is_some()
            || self.inner.borrow().shell.colour_drag.is_some()
        {
            self.clear_range();
            return;
        }
        let index = index as usize;
        let full = self.full_photo();
        let mut i = self.inner.borrow_mut();
        if i.shell
            .range
            .is_some_and(|(s, n, _)| (s, n) == (strip, index))
        {
            return;
        }
        let Some(frame) = full.or_else(|| i.last_float.clone()) else {
            return;
        };
        let rev = self.worker.range_rev.fetch_add(1, Ordering::Relaxed) + 1;
        let request = if strip == 0 {
            let Some(&control) = TONE_CONTROLS.get(index) else {
                return;
            };
            Req::ToneMask {
                rev,
                frame,
                control,
            }
        } else {
            let mut weights = [0.0; 8];
            let Some(weight) = weights.get_mut(index) else {
                return;
            };
            *weight = 1.0;
            Req::ColourMask {
                rev,
                frame,
                weights,
            }
        };
        i.shell.range = Some((strip, index, rev));
        drop(i);
        ui.set_range_mask(Image::default());
        let _ = self.worker.tx.send(request);
    }

    pub(super) fn range_current(&self, rev: u64) -> bool {
        self.inner
            .borrow()
            .shell
            .range
            .is_some_and(|(_, _, active)| active == rev)
    }

    pub(super) fn clear_range(&self) {
        if self.inner.borrow_mut().shell.range.take().is_some() {
            self.worker.range_rev.fetch_add(1, Ordering::Relaxed);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_range_mask(Image::default());
            }
        }
    }

    fn strip_press(&self, strip: i32, index: i32, channel: i32, y: f32) {
        self.clear_range();
        if !self.is_loaded() || self.inner.borrow().before_held {
            return;
        }
        let st = self.state();
        let index = index as usize;
        let (index, value) = if strip == 0 {
            let Some(&id) = TONE_CONTROLS.get(index) else {
                return;
            };
            (control_index(id), st.get(id))
        } else {
            let Some(&band) = Band::ALL.get(index) else {
                return;
            };
            let id = MixerId::new(band, Self::ribbon_channel(channel));
            (mixer::index(id), st.mixer(id))
        };
        self.inner.borrow_mut().shell.drag = Some(StripDrag {
            strip,
            index,
            last_y: y,
            value,
        });
    }

    fn strip_move(&self, y: f32, fine: bool) {
        let delta = {
            let mut i = self.inner.borrow_mut();
            let Some(drag) = i.shell.drag.as_mut() else {
                return;
            };
            let scale = if drag.strip != 0 {
                1.4
            } else if ALL[drag.index] == lx_semantic::ControlId::Exposure {
                0.03
            } else {
                1.2
            };
            let delta = f64::from(drag.last_y - y) * scale * if fine { 0.25 } else { 1.0 };
            drag.last_y = y;
            delta
        };
        self.adjust_strip(delta);
    }

    fn adjust_strip(&self, delta: f64) {
        if delta == 0.0 {
            return;
        }
        let (strip, index, value) = {
            let mut i = self.inner.borrow_mut();
            let Some(drag) = i.shell.drag.as_mut() else {
                return;
            };
            let (min, max) = if drag.strip == 0 {
                let s = spec(ALL[drag.index]);
                (s.min, s.max)
            } else {
                let s = mixer::spec(mixer::IDS[drag.index]);
                (s.min, s.max)
            };
            drag.value = (drag.value + delta).clamp(min, max);
            (drag.strip, drag.index, drag.value)
        };
        if strip == 0 {
            self.control_live(index, value);
        } else {
            self.mixer_live(index, value);
        }
    }

    /// Transient strip chrome: the band being adjusted (readout) and the band whose saturation ring shows.
    fn strip_chrome(&self, active: i32, sat: i32) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_strip_active(active);
            ui.set_sat_active(sat);
        }
    }

    /// Press on a colour-strip band's dot. `spacing` is one band's width in px; Shift locks saturation at once.
    pub fn band_press(&self, band: i32, x: f32, y: f32, spacing: f32, shift: bool) {
        self.clear_range();
        self.wheel_flush();
        if !self.is_loaded() || self.inner.borrow().before_held {
            return;
        }
        let Some(&band) = Band::ALL.get(band as usize) else {
            return;
        };
        let st = self.state();
        let start = MixerChannel::ALL.map(|c| st.mixer(MixerId::new(band, c)));
        let lock = shift.then_some(MixerChannel::Sat);
        self.inner.borrow_mut().shell.colour_drag = Some(ColourDrag {
            band,
            x0: x,
            y0: y,
            spacing: spacing.max(1.0),
            lock,
            start,
            value: lock.map_or(0.0, |c| start[c as usize]),
        });
        self.strip_chrome(band as i32, if shift { band as i32 } else { -1 });
    }

    /// Pointer move during a colour-strip drag (`x`, `y` in the same space as the press).
    pub fn band_move(&self, x: f32, y: f32, shift: bool, fine: bool) {
        let mut sat_band = None;
        let (idx, value) = {
            let mut i = self.inner.borrow_mut();
            let Some(drag) = i.shell.colour_drag.as_mut() else {
                return;
            };
            let (dx, dy) = (f64::from(x - drag.x0), f64::from(drag.y0 - y));
            if drag.lock.is_none() {
                if dx.hypot(dy) < f64::from(LOCK_PX) {
                    return;
                }
                let channel = if shift {
                    MixerChannel::Sat
                } else if dx.abs() > dy.abs() {
                    MixerChannel::Hue
                } else {
                    MixerChannel::Lum
                };
                drag.lock = Some(channel);
                drag.value = drag.start[channel as usize];
                if channel == MixerChannel::Sat {
                    sat_band = Some(drag.band as i32);
                }
            }
            let channel = drag.lock.unwrap_or(MixerChannel::Lum);
            let k = if fine { 0.25 } else { 1.0 };
            let delta = match channel {
                MixerChannel::Hue => dx / f64::from(drag.spacing) * 100.0,
                MixerChannel::Sat => (dx + dy) * 1.2,
                MixerChannel::Lum => dy * 1.4,
            };
            let sp = mixer::spec(MixerId::new(drag.band, channel));
            drag.value = (drag.start[channel as usize] + delta * k).round().clamp(sp.min, sp.max);
            (mixer::index(MixerId::new(drag.band, channel)), drag.value)
        };
        if let Some(b) = sat_band {
            if let Some(ui) = self.ui.upgrade() {
                ui.set_sat_active(b);
            }
        }
        self.mixer_live(idx, value);
    }

    /// Mouse wheel over a band: saturation, +-5 per notch (Alt +-1). The edit commits after a short idle.
    pub fn band_wheel(&self, band: i32, dir: f32, fine: bool) {
        if !self.is_loaded() || self.inner.borrow().before_held || self.inner.borrow().shell.colour_drag.is_some() {
            return;
        }
        let Some(&b) = Band::ALL.get(band as usize) else {
            return;
        };
        if self.inner.borrow().shell.wheel_pending.is_some_and(|p| p != band as usize) {
            self.wheel_flush();
        }
        let id = MixerId::new(b, MixerChannel::Sat);
        let sp = mixer::spec(id);
        let step = if fine { 1.0 } else { WHEEL_STEP };
        let now = self.state().mixer(id);
        let value = (now + f64::from(dir.signum()) * step).clamp(sp.min, sp.max);
        self.inner.borrow_mut().shell.wheel_pending = Some(band as usize);
        self.strip_chrome(band, band);
        self.mixer_live(mixer::index(id), value);
    }

    /// Start (or restart) the idle timer that commits a wheel edit. Needs the shared controller.
    pub(super) fn arm_wheel_timer(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.inner.borrow().shell.wheel_timer.start(slint::TimerMode::SingleShot, WHEEL_IDLE, move || {
            if let Some(c) = weak.upgrade() {
                c.wheel_flush();
            }
        });
    }

    /// Commit a pending wheel edit now (idle timeout, or before another gesture starts).
    pub fn wheel_flush(&self) {
        let pending = {
            let mut i = self.inner.borrow_mut();
            i.shell.wheel_timer.stop();
            i.shell.wheel_pending.take()
        };
        if pending.is_some() {
            self.strip_chrome(-1, -1);
            self.commit_current();
        }
    }

    fn strip_release(&self, commit: bool) {
        let colour = self.inner.borrow_mut().shell.colour_drag.take();
        if let Some(drag) = colour {
            self.strip_chrome(-1, -1);
            match (commit, drag.lock) {
                (true, Some(channel)) => {
                    self.mixer_commit(mixer::index(MixerId::new(drag.band, channel)), drag.value)
                }
                (false, Some(_)) => {
                    let state = self.inner.borrow().history.as_ref().map(|h| h.current());
                    if let Some(state) = state {
                        self.apply_state(state);
                    }
                }
                _ => {}
            }
            return;
        }
        let drag = self.inner.borrow_mut().shell.drag.take();
        let Some(drag) = drag else {
            return;
        };
        if !commit {
            let state = self.inner.borrow().history.as_ref().map(|h| h.current());
            if let Some(state) = state {
                self.apply_state(state);
            }
        } else if drag.strip == 0 {
            self.control_commit(drag.index, drag.value);
        } else {
            self.mixer_commit(drag.index, drag.value);
        }
    }

    pub(super) fn show_river(&self) {
        let i = self.inner.borrow();
        let Some(history) = &i.history else {
            return;
        };
        let active = history.active_path();
        let preferred = history.preferred_path();
        let mut positions = Vec::with_capacity(history.len());
        // Keep the selected branch on the main channel. Each competing fork gets its own lane.
        let mut side_lanes = 0;
        let mut nodes = Vec::with_capacity(history.len());
        let mut occupied = std::collections::HashSet::new();
        for (n, entry) in history.nodes().iter().enumerate() {
            let (a, b, parent_lane) = entry.parent.map_or((0, 0.0, 0), |p| positions[p]);
            let depth = a + i32::from(entry.parent.is_some());
            let lane = if preferred[n] {
                0
            } else if parent_lane != 0 && occupied.insert((depth, parent_lane)) {
                parent_lane
            } else {
                side_lanes += 1;
                occupied.insert((depth, side_lanes));
                side_lanes
            };
            let cross = 5.0 * (depth as f32 * 0.9).sin() + 14.0 * lane as f32;
            positions.push((depth, cross, lane));
            nodes.push(RiverNode {
                depth,
                cross,
                parent_depth: a,
                parent_cross: b,
                has_parent: entry.parent.is_some(),
                active: active[n],
                branch: !preferred[n],
                current: n == history.cursor(),
                pinned: entry.pinned,
                label: entry.label.as_str().into(),
            });
        }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_river_depth(
                positions
                    .iter()
                    .map(|(depth, _, _)| *depth)
                    .max()
                    .unwrap_or(0),
            );
            ui.set_river_extent((14 * side_lanes).max(14) as f32);
            ui.set_river_nodes(model(nodes));
        }
    }

    fn hover_river(&self, id: i32) {
        let id = id as usize;
        let (state, label) = {
            let i = self.inner.borrow();
            if i.compare.is_some()
                || i.before_held
                || i.shell.river_preview.as_ref().is_some_and(|p| p.node == id)
            {
                return;
            }
            let Some(node) = i.history.as_ref().and_then(|h| h.nodes().get(id)) else {
                drop(i);
                self.clear_river();
                return;
            };
            ((*node.state).clone(), node.label.clone())
        };
        self.clear_river();
        self.clear_range();
        self.close_variation(false);
        let rev = self.worker.strip_rev.fetch_add(1, Ordering::Relaxed) + 1;
        self.inner.borrow_mut().shell.river_preview = Some(RiverPreview {
            node: id,
            rev,
            image: None,
            pixels: None,
            frame: None,
        });
        if let Some(ui) = self.ui.upgrade() {
            ui.set_river_preview_index(id as i32);
            ui.set_river_preview_label(label.into());
        }
        let _ = self.worker.tx.send(Req::Variants {
            rev,
            states: vec![state],
        });
    }

    pub(super) fn receive_river(&self, rev: u64, result: &Result<VariantFrame, String>) -> bool {
        let mut i = self.inner.borrow_mut();
        let Some(preview) = i.shell.river_preview.as_mut().filter(|p| p.rev == rev) else {
            return false;
        };
        if let Ok(frame) = result {
            let image = Image::from_rgba8(frame.pixels.clone());
            preview.image = Some(image.clone());
            preview.pixels = Some(frame.pixels.clone());
            preview.frame = frame.photo.clone();
            drop(i);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_river_preview_image(image);
                ui.set_clipping_mask(Image::default());
            }
            self.refresh_canvas();
            self.refresh_instruments();
        } else if let (Err(error), Some(ui)) = (result, self.ui.upgrade()) {
            ui.set_river_preview_label(error.as_str().into());
        }
        true
    }

    pub(super) fn clear_river(&self) {
        self.clear_harmony_preview();
        if self.inner.borrow_mut().shell.river_preview.take().is_some() {
            self.worker.strip_rev.fetch_add(1, Ordering::Relaxed);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_river_preview_index(-1);
                ui.set_river_preview_image(Image::default());
                ui.set_clipping_mask(Image::default());
            }
            self.refresh_canvas();
            self.refresh_instruments();
        }
    }

    fn restore_river(&self, id: i32) {
        if !self.is_loaded() { return; }
        let state = self
            .inner
            .borrow_mut()
            .history
            .as_mut()
            .and_then(|h| h.restore(id as usize));
        if let Some(state) = state {
            self.save_history_cursor();
            self.apply_state(state);
        }
    }

    pub(super) fn add_library_roll(&self, deck: Vec<(PathBuf, Image)>, burst: bool) {
        let mut inner = self.inner.borrow_mut();
        let mut visible = Vec::new();
        for (path, image) in deck {
            if let Some(index) = inner.shell.roll.iter().position(|(p, _)| *p == path) {
                if image.size().width > 0 { inner.shell.roll[index].1 = image; }
                visible.push(index);
            } else {
                visible.push(inner.shell.roll.len());
                inner.shell.roll.push((path, image));
            }
        }
        inner.shell.roll_visible = Some(visible);
        inner.shell.roll_burst = burst;
        drop(inner);
        self.show_roll();
    }

    pub(super) fn refresh_library_roll(&self, photos: Vec<(PathBuf, Image)>) {
        {
            let mut inner = self.inner.borrow_mut();
            for (path, image) in photos {
                if let Some(entry) = inner.shell.roll.iter_mut().find(|(p, _)| *p == path) {
                    if image.size().width > 0 { entry.1 = image; }
                }
            }
        }
        self.show_roll();
    }

    pub fn set_photo_roll(&self, paths: Vec<PathBuf>) {
        self.inner.borrow_mut().shell.roll_selection.clear();
        self.inner.borrow_mut().shell.roll_visible = None;
        self.inner.borrow_mut().shell.roll_burst = false;
        self.inner.borrow_mut().shell.roll =
            paths.into_iter().map(|p| (p, Image::default())).collect();
        self.show_roll();
    }

    fn select_photo(&self, n: usize) {
        let path = {
            let i = self.inner.borrow();
            let n = match &i.shell.roll_visible {
                Some(visible) => match visible.get(n) { Some(n) => *n, None => return },
                None => n,
            };
            i.shell.roll.get(n).map(|(path, _)| path.clone())
        };
        if let Some(path) = path {
            self.set_roll_selection(Default::default());
            self.load(&path);
        }
    }

    pub(super) fn set_roll_selection(&self, selection: std::collections::HashSet<PathBuf>) {
        self.inner.borrow_mut().shell.roll_selection = selection;
        self.show_roll();
    }

    fn select_roll_modified(&self, index: usize, shift: bool, control: bool) {
        if !shift && !control { self.select_photo(index); return; }
        let mut inner = self.inner.borrow_mut();
        let shell = &mut inner.shell;
        let visible = shell.roll_visible.clone().unwrap_or_else(|| (0..shell.roll.len()).collect());
        let Some(&target) = visible.get(index) else { return; };
        if shift {
            let anchor = visible.iter().position(|&n| Some(n) == shell.active_photo).unwrap_or(index);
            if !control { shell.roll_selection.clear(); }
            for &n in &visible[index.min(anchor)..=index.max(anchor)] {
                shell.roll_selection.insert(shell.roll[n].0.clone());
            }
        } else {
            let path = shell.roll[target].0.clone();
            if !shell.roll_selection.remove(&path) { shell.roll_selection.insert(path); }
        }
        drop(inner);
        self.show_roll();
    }

    pub(super) fn show_roll(&self) {
        let i = self.inner.borrow();
        if let Some(ui) = self.ui.upgrade() {
            let visible = i.shell.roll_visible.clone().unwrap_or_else(|| (0..i.shell.roll.len()).collect());
            ui.set_roll_burst(i.shell.roll_burst && visible.len() > 1);
            ui.set_roll_photos(model(
                visible.into_iter()
                    .map(|n| {
                        let (p, img) = &i.shell.roll[n];
                        RollPhoto {
                        title: p
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Photo")
                            .into(),
                        image: img.clone(),
                            current: i.shell.active_photo == Some(n),
                            selected: i.shell.roll_selection.contains(p),
                    }})
                    .collect(),
            ));
        }
    }

    pub(super) fn begin_photo_load(&self, path: &Path) -> bool {
        let mut i = self.inner.borrow_mut();
        if i.shell.loading() {
            return false;
        }
        let n = if let Some(n) = i.shell.roll.iter().position(|(p, _)| p == path) {
            n
        } else {
            i.shell.roll.push((path.to_path_buf(), Image::default()));
            i.shell.roll.len() - 1
        };
        if i.shell.active_photo == Some(n) {
            return false;
        }
        i.shell.pending_photo = Some(n);
        i.gate.keep_shown();
        i.inputs.clear();
        true
    }

    pub(super) fn finish_photo_load(&self, previous: Option<History<SemanticState>>) {
        let mut i = self.inner.borrow_mut();
        let Some(n) = i.shell.pending_photo.take() else { return; };
        if let Some(old) = i.shell.active_photo.filter(|&old| old != n) {
            self.edit_sync.borrow_mut().previous_develop = Some(i.shell.roll[old].0.clone());
        }
        if let (Some(old), Some(history)) = (i.shell.active_photo, i.history.take()) {
            let pins = history.pinned_ids();
            if !pins.is_empty() { i.shell.session_pins.insert(old, pins); }
        }
        let mut history = previous.unwrap_or_else(|| History::new(i.state.clone(), same_edit));
        if let Some(pins) = i.shell.session_pins.remove(&n) {
            history.restore_pins(&pins);
        }
        i.history = Some(history);
        i.shell.active_photo = Some(n);
    }

    pub(super) fn cancel_photo_load(&self) {
        let mut i = self.inner.borrow_mut();
        i.shell.pending_photo = None;
        i.last_sent = None;
        i.shown_state = None;
        let loaded = i.history.is_some();
        let active = i.shell.active_photo.map(|n| i.shell.roll[n].0.clone());
        drop(i);
        if let Some(path) = active { self.reset_loupe(&path); }
        if let Some(ui) = self.ui.upgrade() {
            ui.set_has_image(loaded);
        }
        if loaded {
            self.sync_render(true, Instant::now());
        }
    }

    pub(super) fn show_roll_image(&self) {
        let mut i = self.inner.borrow_mut();
        if let (Some(n), Some(image)) = (i.shell.active_photo, i.live_img.clone()) {
            i.shell.roll[n].1 = image;
        }
        drop(i);
        self.show_roll();
    }
}

#[cfg(test)]
mod strip_tests {
    use super::*;

    #[test]
    fn display_hue_moves_toward_the_neighbour_band() {
        // Red +100 reaches orange (30 deg); red -100 reaches magenta (315 deg = -45).
        assert!((display_hue_shift(0, 100.0) - 30.0).abs() < 1e-9);
        assert!((display_hue_shift(0, -100.0) + 45.0).abs() < 1e-9);
        assert!((display_hue_shift(0, 50.0) - 15.0).abs() < 1e-9);
        assert_eq!(display_hue_shift(3, 0.0), 0.0);
    }

    #[test]
    fn band_dot_reports_deltas_and_colour() {
        let mut st = SemanticState::default();
        assert!(!band_dot(&st, Band::Red).changed);
        st.set_mixer(MixerId::new(Band::Red, MixerChannel::Hue), 20.0);
        st.set_mixer(MixerId::new(Band::Red, MixerChannel::Sat), 35.0);
        let d = band_dot(&st, Band::Red);
        assert!(d.changed && d.text == "H+20 S+35" && d.short == "●");
        assert!((d.sat - 0.35).abs() < 1e-6);
        assert_ne!(band_colour(0, 0.0, 0.0, 0.0), band_colour(0, 0.0, 0.0, 50.0));
    }
}
