//! Fit selection and a temporary full-fit preview driven by the same edit as Apply.
use super::v2::{grade_handle, model};
use super::{Controller, Inner, MainWindow, SemanticState, same_edit};
use crate::instruments::HarmonyMeasurement;
use crate::worker::{Req, VariantFrame};
use lx_chroma::advice::{Category, Evidence, Recommendation, harmony_recommendations};
use lx_chroma::harmony::ORDER;
use lx_semantic::GradeRange;
use lx_semantic::mixer::{self, MixerChannel, MixerId};
use slint::Image;
use std::rc::Rc;
use std::sync::{Arc, atomic::Ordering};

#[derive(Default)]
pub(super) struct HarmonyState {
    pub measurement: Option<HarmonyMeasurement>,
    selected: usize,
    preview: Option<Preview>,
}

struct Preview {
    rev: u64,
    image: Option<Image>,
}

impl HarmonyState {
    pub(super) fn image(&self) -> Option<Image> {
        self.preview.as_ref()?.image.clone()
    }

    fn selected_move(&self) -> Option<Recommendation> {
        let measurement = self.measurement.as_ref()?;
        let best = measurement.report.best()?;
        let fit = if self.selected == 0 {
            best
        } else {
            measurement.report.fit(ORDER[self.selected - 1])?
        };
        let mut recs = harmony_recommendations(&measurement.raw, &measurement.report, fit);
        recs.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then(b.confidence.total_cmp(&a.confidence))
        });
        recs.into_iter().next()
    }
}

fn vector(hue: f64, chroma: f64) -> (f64, f64) {
    let (y, x) = hue.to_radians().sin_cos();
    (chroma * x, chroma * y)
}

fn target_state(state: &SemanticState, rec: &Recommendation) -> SemanticState {
    let mut target = state.clone();
    match (rec.category, &rec.evidence) {
        (Category::HueShift, Evidence::Outside { shift_lo: Some(lo), shift_hi: Some(hi), .. }) => {
            let shift = state.hue_shift();
            let delta = (f64::from(*lo) + f64::from(*hi)) / 2.0;
            for band in mixer::bands_covering_wheel_range(rec.hue_range, shift) {
                let id = MixerId::new(band, MixerChannel::Hue);
                let native_delta = mixer::wheel_hue_delta(band, shift, state.mixer_native(id), delta);
                target.set_mixer(id, state.mixer(id) + native_delta / mixer::spec(id).gain);
            }
        }
        (Category::Saturation, Evidence::Outside { .. }) => {
            // The oracle's selective saturation action recommends a 30–60% cut.
            for band in mixer::bands_covering_wheel_range(rec.hue_range, state.hue_shift()) {
                let id = MixerId::new(band, MixerChannel::Sat);
                let native_delta = mixer::relative_saturation_delta(state.mixer_native(id), -0.45);
                target.set_mixer(id, state.mixer(id) + native_delta / mixer::spec(id).gain);
            }
        }
        (Category::Accent | Category::TonalTint, Evidence::Missing { node, .. }) => {
            apply_tint(&mut target, rec, *node);
        }
        _ => {}
    }
    target
}

/// Add the missing-node tint on the existing hard [0, 1] chroma scale.
fn apply_tint(target: &mut SemanticState, rec: &Recommendation, node: f64) {
    let (x, y) = vector(node, if rec.category == Category::Accent { 0.08 } else { 0.10 });
    let factors = match (rec.category, rec.region.as_str()) {
        (Category::TonalTint, "highlights") => [0.0, 0.5, 1.0],
        (Category::TonalTint, _) => [1.0, 0.5, 0.0],
        _ => [0.65, 1.0, 0.8],
    };
    for (range, factor) in GradeRange::ALL.into_iter().zip(factors) {
        if factor == 0.0 {
            continue;
        }
        let mut grade = target.grade(range);
        let (base_x, base_y) = vector(grade.hue, grade.chroma);
        let (x, y) = (base_x + x * factor, base_y + y * factor);
        grade.chroma = x.hypot(y).min(1.0);
        if grade.chroma > 0.0 {
            grade.hue = y.atan2(x).to_degrees().rem_euclid(360.0);
        }
        target.set_grade(range, grade);
    }
}

impl Inner {
    fn can_apply_harmony(&self) -> bool {
        !self.before_held
            && !self.shell.loading()
            && self.compare.is_none()
            && !self.photo.variation_open()
            && self.shell.river_preview.is_none()
            && self
                .last_float
                .as_ref()
                .is_some_and(|f| self.shell.analysed.ptr_eq(&Arc::downgrade(f)))
            && self
                .shown_state
                .as_ref()
                .is_some_and(|state| same_edit(state, &self.state))
    }
}

impl Controller {
    pub(super) fn wire_harmony(self: &Rc<Self>, ui: &MainWindow) {
        let c = self.clone();
        ui.on_harmony_select(move |index| {
            if (0..=6).contains(&index) {
                c.clear_harmony_preview();
                c.inner.borrow_mut().shell.harmony.selected = index as usize;
                c.show_harmony();
            }
        });
        let c = self.clone();
        ui.on_harmony_hover(move |hovered| c.hover_harmony(hovered));
        let c = self.clone();
        ui.on_harmony_apply(move || c.apply_harmony());
    }

    pub(super) fn show_harmony(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let inner = self.inner.borrow();
        let harmony = &inner.shell.harmony;
        let mut summary = if ui.get_has_image() {
            "Measuring colour…"
        } else {
            "Open a photo to measure harmony"
        }
        .to_owned();
        let mut action = String::new();
        let mut preview_label = String::new();
        let mut enabled = false;
        let mut targets = Vec::new();
        let mut dominant = -1.0;
        let mut sectors = Vec::new();
        let mut scores = Vec::new();
        if let Some(measurement) = &harmony.measurement {
            let report = &measurement.report;
            let best = report.best();
            scores.push(best.map_or("—".into(), |fit| format!("{:.0}%", fit.score)));
            scores.extend(ORDER.into_iter().map(|rel| {
                report
                    .fit(rel)
                    .map_or("—".into(), |fit| format!("{:.0}%", fit.score))
            }));
            summary = "Too little colour to judge".into();
            if let Some(fit) = best.and_then(|best| {
                if harmony.selected == 0 {
                    Some(best)
                } else {
                    report.fit(ORDER[harmony.selected - 1])
                }
            }) {
                summary = format!(
                    "{} · {:.0}% fit",
                    relationship_label(fit.harmony),
                    fit.score
                );
                preview_label = format!("Previewing: {} advice", relationship_label(fit.harmony));
                sectors = fit.nodes.iter().map(|&node| node as f32).collect();
                dominant = report
                    .clusters
                    .first()
                    .map_or(-1.0, |cluster| cluster.wheel_hue as f32);
                if let Some(rec) = harmony.selected_move() {
                    let target = target_state(&inner.state, &rec);
                    action = rec.action;
                    enabled = !same_edit(&target, &inner.state) && inner.can_apply_harmony();
                    if enabled && !target.same_grading(&inner.state) {
                        targets = GradeRange::ALL
                            .into_iter()
                            .map(|range| grade_handle(range, &target))
                            .collect();
                    }
                } else {
                    action = "No further harmony edits recommended.".into();
                }
            }
        }
        let selected = harmony.selected as i32;
        drop(inner);
        ui.set_harmony_selected(selected);
        ui.set_harmony_scores(model(scores.into_iter().map(Into::into).collect()));
        ui.set_harmony_summary(summary.into());
        ui.set_harmony_preview_label(preview_label.into());
        ui.set_harmony_advice(action.into());
        ui.set_harmony_targets(model(targets));
        ui.set_harmony_dominant(dominant);
        ui.set_harmony_sectors(model(sectors));
        ui.set_harmony_can_apply(enabled);
    }

    fn harmony_target(&self) -> Option<SemanticState> {
        let inner = self.inner.borrow();
        if !inner.can_apply_harmony() {
            return None;
        }
        let recommendation = inner.shell.harmony.selected_move()?;
        let target = target_state(&inner.state, &recommendation);
        (!same_edit(&target, &inner.state)).then_some(target)
    }

    fn hover_harmony(&self, hovered: bool) {
        if !hovered {
            self.clear_harmony_preview();
            return;
        }
        let Some(target) = self.harmony_target() else {
            return;
        };
        if self.inner.borrow().shell.harmony.preview.is_some() {
            return;
        }
        self.clear_range();
        let rev = self.worker.strip_rev.fetch_add(1, Ordering::Relaxed) + 1;
        self.inner.borrow_mut().shell.harmony.preview = Some(Preview { rev, image: None });
        let _ = self.worker.tx.send(Req::Variants {
            rev,
            states: vec![target],
        });
    }

    pub(super) fn receive_harmony(&self, rev: u64, result: &Result<VariantFrame, String>) -> bool {
        let mut inner = self.inner.borrow_mut();
        let Some(preview) = inner
            .shell
            .harmony
            .preview
            .as_mut()
            .filter(|p| p.rev == rev)
        else {
            return false;
        };
        match result {
            Ok(frame) => preview.image = Some(Image::from_rgba8(frame.pixels.clone())),
            Err(_) => inner.shell.harmony.preview = None,
        }
        drop(inner);
        self.refresh_canvas();
        true
    }

    pub(super) fn clear_harmony_preview(&self) {
        if self
            .inner
            .borrow_mut()
            .shell
            .harmony
            .preview
            .take()
            .is_some()
        {
            self.worker.strip_rev.fetch_add(1, Ordering::Relaxed);
            self.refresh_canvas();
        }
    }

    fn apply_harmony(&self) {
        let target = self.harmony_target();
        self.clear_harmony_preview();
        if let Some(target) = target {
            self.edit(|state| *state = target);
        }
    }
}

fn relationship_label(relationship: lx_chroma::harmony::Harmony) -> &'static str {
    use lx_chroma::harmony::Harmony::*;
    match relationship {
        Complementary => "Complementary",
        Analogous => "Analogous",
        SplitComplementary => "Split-complementary",
        Triadic => "Triadic",
        Tetradic => "Tetradic",
        Square => "Square",
    }
}
