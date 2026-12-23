//! Fit selection and the cached, verified full-Fit edit used by hover and Apply.
use super::v2::{grade_handle, model};
use super::{Controller, Inner, MainWindow, same_edit};
use crate::instruments::HarmonyMeasurement;
use crate::worker::{AmountRequest, HarmonySearch, Req, VerifiedHarmony};
use lx_chroma::harmony::{Harmony, ORDER};
use lx_semantic::GradeRange;
use slint::Image;
use std::rc::Rc;
use std::sync::{Arc, atomic::Ordering};

#[derive(Default)]
pub(super) struct HarmonyState {
    measurement: Option<HarmonyMeasurement>,
    measurement_frame: std::sync::Weak<crate::worker::PhotoFrame>,
    selected: usize,
    preview: Option<Image>,
    pub(super) active_wheel: Option<Image>,
    pending: Option<(u64, usize)>,
    verified: [Option<Result<Option<VerifiedHarmony>, String>>; 6],
    pub(super) eligible: bool,
    amount: Option<i32>,
    measuring: Option<(u64, i32)>,
    samples: std::collections::BTreeMap<i32, Result<VerifiedHarmony, String>>,
    best_observed: Option<(i32, f64)>,
    hovering: bool,
    card_hover: bool,
    chip_hover: Option<usize>,
    hover_slot: Option<usize>,
    hover_measuring: Option<(u64, i32, usize)>,
    hover_sample: Option<VerifiedHarmony>,
    dragging: bool,
}

fn relation_index(relationship: Harmony) -> usize {
    ORDER
        .iter()
        .position(|&candidate| candidate == relationship)
        .unwrap()
}

impl HarmonyState {
    pub(super) fn measurement_for(
        &self,
        frame: &Arc<crate::worker::PhotoFrame>,
    ) -> Option<&HarmonyMeasurement> {
        self.measurement_frame.ptr_eq(&Arc::downgrade(frame))
            .then_some(self.measurement.as_ref())
            .flatten()
    }

    pub(super) fn initial_selection(&self) -> usize { self.selected }
    pub(super) fn dragging(&self) -> bool { self.dragging }
    pub(super) fn measuring_advice(&self) -> bool {
        self.pending.is_some() || self.measuring.is_some()
    }


    pub(super) fn initial_pending(&mut self, pending: Option<(u64, usize)>) {
        self.pending = pending;
    }

    pub(super) fn set_measurement(
        &mut self,
        frame: &Arc<crate::worker::PhotoFrame>,
        measurement: Option<HarmonyMeasurement>,
    ) {
        self.measurement = measurement;
        self.measurement_frame = Arc::downgrade(frame);
    }

    pub(super) fn image(&self) -> Option<Image> {
        self.preview.clone()
    }

    pub(super) fn wheel(&self) -> Option<Image> {
        if self.preview.is_some() {
            if let Some(verified) = self.preview_sample() {
                return Some(Image::from_rgba8(verified.wheel.clone()));
            }
        }
        self.active_wheel.clone()
    }

    fn reset_amount(&mut self) {
        self.amount = None;
        self.measuring = None;
        self.samples.clear();
        self.best_observed = None;
        self.hover_measuring = None;
        self.hover_sample = None;
    }

    fn selected_verified(&self) -> Option<&VerifiedHarmony> {
        match self.amount.unwrap_or(100) {
            100 => self.suggestion(),
            n => self.samples.get(&n).and_then(|v| v.as_ref().ok())
                .or_else(|| self.suggestion()?.amount_preview(n)),
        }
    }

    // During fast drags, present the closest completed real frame while
    // the exact trial is pending. Scores and Apply only use exact matches.
    fn preview_sample(&self) -> Option<&VerifiedHarmony> {
        if self.chip_hover.is_some() {
            return self.preview_verified();
        }
        if let Some(exact) = self.selected_verified() {
            return Some(exact);
        }
        let n = self.amount.unwrap_or(100);
        self.samples
            .iter()
            .filter_map(|(&k, v)| Some((k, v.as_ref().ok()?)))
            .chain(std::iter::once((100, self.suggestion()?)))
            .min_by_key(|(k, _)| (k - n).abs())
            .map(|(_, v)| v)
    }

    fn suggestion(&self) -> Option<&VerifiedHarmony> {
        self.verified_for(self.selected)
    }

    fn slot_for(&self, index: usize) -> Option<usize> {
        if index == 0 {
            Some(relation_index(self.measurement.as_ref()?.report.best()?.harmony))
        } else {
            index.checked_sub(1).filter(|&slot| slot < 6)
        }
    }

    fn verified_for(&self, index: usize) -> Option<&VerifiedHarmony> {
        let slot = self.slot_for(index)?;
        self.verified[slot].as_ref()?.as_ref().ok()?.as_ref()
    }

    fn preview_index(&self) -> usize {
        self.chip_hover.unwrap_or(self.selected)
    }

    fn preview_verified(&self) -> Option<&VerifiedHarmony> {
        let index = self.preview_index();
        let verified = self.verified_for(index)?;
        let amount = self.amount.unwrap_or(100);
        if amount == 100 {
            return Some(verified);
        }
        if self.chip_hover.is_some() && index != self.selected {
            if let Some(sample) = self.hover_sample.as_ref().filter(|_| {
                self.hover_slot == self.slot_for(index)
            }) {
                return Some(sample);
            }
            return verified.amount_preview(amount).or(Some(verified));
        }
        self.selected_verified()
    }
}
impl Inner {
    fn can_apply_harmony(&self) -> bool {
        !self.before_held
            && !self.shell.harmony.dragging
            && !self.shell.loading()
            && self.gate.settled()
            && self.compare.is_none()
            && !self.photo.variation_open()
            && self.shell.river_preview.is_none()
            && self
                .last_float
                .as_ref()
                .is_some_and(|f| self.shell.harmony.measurement_frame.ptr_eq(&Arc::downgrade(f)))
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
                let mut inner = c.inner.borrow_mut();
                if inner.shell.harmony.selected != index as usize {
                    inner.shell.harmony.reset_amount();
                    inner.shell.harmony.pending = None;
                    c.worker.harmony_rev.fetch_add(1, Ordering::Relaxed);
                }
                inner.shell.harmony.selected = index as usize;
                let hovering = inner.shell.harmony.hovering;
                drop(inner);
                c.show_harmony();
                c.recompute_mixer_auto();
                if hovering {
                    c.present_harmony_preview();
                }
            }
        });
        let c = self.clone();
        ui.on_amount_change(move |n| {
            let mut inner = c.inner.borrow_mut();
            if !inner.can_apply_harmony() || inner.shell.harmony.suggestion().is_none() {
                return;
            }
            let h = &mut inner.shell.harmony;
            h.amount = Some(n.clamp(0, 200));
            h.hovering = true;
            if h.selected_verified().is_none() && h.measuring.is_some_and(|(_, a)| a != n) {
                h.measuring = None;
            }
            drop(inner);
            c.show_harmony();
            c.present_harmony_preview();
        });
        let c = self.clone();
        ui.on_harmony_hover(move |hovered| c.hover_harmony(hovered));
        let c = self.clone();
        ui.on_harmony_chip_hover(move |index| c.hover_harmony_chip(index));
        let c = self.clone();
        ui.on_harmony_apply(move || c.apply_harmony());
    }

    pub(super) fn show_harmony(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let mut inner = self.inner.borrow_mut();
        let current = inner.can_apply_harmony();
        if inner.shell.harmony.dragging {
            drop(inner);
            ui.set_harmony_stale(true);
            ui.set_harmony_can_apply(false);
            ui.set_amount_ready(false);
            return;
        }
        let state = inner.state.clone();
        let pixels = inner.shell.live_pixels.clone();
        let verify_baseline = inner.last_frame_info.gpu
            && inner.last_frame_info.readback_bytes == 0;
        let harmony = &mut inner.shell.harmony;
        harmony.eligible = current;
        let mut summary = if ui.get_has_image() {
            "Measuring colour…"
        } else {
            "Open a photo to measure harmony"
        }
        .to_owned();
        let mut action = String::new();
        let mut detail = String::new();
        let mut preview_label = String::new();
        let mut enabled = false;
        let amount = harmony.amount.unwrap_or(100);
        let mut best_amount = -1;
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
                if current {
                    let relationship = fit.harmony;
                    let slot = relation_index(relationship);
                    match &harmony.verified[slot] {
                        Some(Ok(Some(verified))) => {
                            let selected = harmony.selected_verified();
                            let target = selected.map_or_else(
                                || verified.at_amount(&state, amount),
                                |v| v.target.clone(),
                            );
                            // Keep the last confirmed description while an exact render
                            // is pending. Skin protection can change the applied target.
                            action = selected.map_or_else(
                                || ui.get_harmony_advice().to_string(),
                                |v| v.describe_move(&state),
                            );
                            let score = selected
                                .map(|v| format!("{:.1}%", v.after))
                                .unwrap_or_else(|| {
                                    if harmony.samples.contains_key(&amount) {
                                        "unavailable".into()
                                    } else {
                                        "…".into()
                                    }
                                });
                            summary = format!(
                                "{} {:.1}% → {} at {}%",
                                relationship_label(relationship), verified.before, score, amount,
                            );
                            if let Some(solved) = verified.solved_amount() {
                                let (best, reachable_fit) = harmony.best_observed
                                    .unwrap_or((solved.best_amount, solved.reachable_fit));
                                best_amount = best;
                                detail = format!(
                                    "Ideal {:.1}% · Reachable {:.1}% · Current {:.1}%",
                                    solved.ideal_fit, reachable_fit, verified.before,
                                );
                            }
                            enabled = amount != 100
                                || verified.after - verified.before >= crate::worker::MIN_HARMONY_GAIN;
                            if !enabled {
                                action = "No further grading recommended".into();
                            }
                            targets = GradeRange::ALL
                                .into_iter()
                                .map(|range| grade_handle(range, &target))
                                .collect();
                            if amount != 100 && harmony.measuring.is_none()
                                && !harmony.samples.contains_key(&amount)
                                && verified.amount_preview(amount).is_none()
                            {
                                let rev = self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed) + 1;
                                let request = AmountRequest {
                                    rev,
                                    amount,
                                    relationship,
                                    before: verified.before,
                                    baseline: state.clone(),
                                    target,
                                    skin: (amount <= 100).then(|| verified.skin.clone()).flatten(),
                                };
                                if self.worker.tx.send(Req::Amount(Box::new(request))).is_ok() {
                                    harmony.measuring = Some((rev, amount));
                                }
                            }
                        }
                        Some(Ok(None)) => {
                            action = "No further grading recommended".into();
                            detail = if fit.score + crate::worker::MIN_HARMONY_GAIN > 100.0 {
                                "This relationship is already close to a perfect fit."
                            } else {
                                "There is too little colour to solve this relationship."
                            }
                            .into();
                        }
                        Some(Err(_)) => action = "Advice verification unavailable".into(),
                        None => {
                            action = "Verifying advice…".into();
                            if harmony.pending.is_none() {
                                let rev =
                                    self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed) + 1;
                                harmony.pending = Some((rev, slot));
                                let request = HarmonySearch {
                                    rev,
                                    relationship,
                                    baseline: state.clone(),
                                    measurement: measurement.clone(),
                                    pixels: pixels.clone().expect("analysed live frame"),
                                    verify_baseline,
                                };
                                if self
                                    .worker
                                    .tx
                                    .send(Req::Harmony(Box::new(request)))
                                    .is_err()
                                {
                                    harmony.pending = None;
                                    action = "Advice verification unavailable".into();
                                }
                            }
                        }
                    }
                }
            }
        }
        let ready = current && harmony.selected_verified().is_some();
        let selected = harmony.selected as i32;
        drop(inner);
        ui.set_harmony_stale(false);
        ui.set_amount_ready(ready);
        ui.set_amount(amount);
        ui.set_best_amount(best_amount);
        ui.set_harmony_selected(selected);
        ui.set_harmony_scores(model(scores.into_iter().map(Into::into).collect()));
        ui.set_harmony_summary(summary.into());
        ui.set_harmony_preview_label(preview_label.into());
        if ui.get_harmony_advice().as_str() != action {
            ui.set_harmony_advice(action.into());
        }
        ui.set_harmony_detail(detail.into());
        ui.set_harmony_targets(model(targets));
        ui.set_harmony_dominant(dominant);
        ui.set_harmony_sectors(model(sectors));
        ui.set_harmony_can_apply(enabled);
    }

    pub(super) fn refresh_harmony_eligibility(&self) {
        let inner = self.inner.borrow();
        let current = inner.can_apply_harmony();
        let changed = current != inner.shell.harmony.eligible;
        drop(inner);
        if changed {
            if !current {
                self.clear_harmony_preview();
            }
            self.show_harmony();
        }
    }

    fn hover_harmony(&self, hovered: bool) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.shell.harmony.card_hover = hovered;
            inner.shell.harmony.hovering = hovered || inner.shell.harmony.chip_hover.is_some();
        }
        if !hovered && self.inner.borrow().shell.harmony.chip_hover.is_none() {
            self.clear_harmony_preview();
            return;
        }
        self.present_harmony_preview();
    }

    fn hover_harmony_chip(&self, index: i32) {
        let next = (0..=6).contains(&index).then_some(index as usize);
        {
            let mut inner = self.inner.borrow_mut();
            if inner.shell.harmony.chip_hover == next {
                if next.is_some() {
                    drop(inner);
                    self.present_harmony_preview();
                }
                return;
            }
            if inner.shell.harmony.chip_hover != next {
                inner.shell.harmony.hover_sample = None;
                inner.shell.harmony.hover_measuring = None;
            }
            inner.shell.harmony.chip_hover = next;
            inner.shell.harmony.hovering =
                next.is_some() || inner.shell.harmony.card_hover;
        }
        if next.is_none() {
            if self.inner.borrow().shell.harmony.card_hover {
                self.present_harmony_preview();
            } else {
                self.clear_harmony_preview();
            }
            return;
        }
        self.ensure_harmony_preview();
        self.present_harmony_preview();
    }

    fn ensure_harmony_preview(&self) {
        let mut inner = self.inner.borrow_mut();
        if !inner.can_apply_harmony() {
            return;
        }
        let index = inner.shell.harmony.preview_index();
        let Some(slot) = inner.shell.harmony.slot_for(index) else {
            return;
        };
        inner.shell.harmony.hover_slot = Some(slot);
        if inner.shell.harmony.verified[slot].is_some() {
            let amount = inner.shell.harmony.amount.unwrap_or(100);
            let selected = inner.shell.harmony.selected;
            if amount != 100
                && inner.shell.harmony.chip_hover.is_some()
                && index != selected
                && inner.shell.harmony.verified_for(index).is_some_and(|verified| {
                    verified.amount_preview(amount).is_none()
                })
                && inner.shell.harmony.hover_sample.is_none()
                && inner.shell.harmony.hover_measuring.is_none()
            {
                let verified = inner.shell.harmony.verified_for(index).unwrap();
                let relationship = if index == 0 {
                    inner
                        .shell
                        .harmony
                        .measurement
                        .as_ref()
                        .and_then(|measurement| measurement.report.best())
                        .map(|fit| fit.harmony)
                } else {
                    ORDER.get(index - 1).copied()
                };
                let Some(relationship) = relationship else {
                    return;
                };
                let state = inner.state.clone();
                let before = verified.before;
                let target = verified.at_amount(&state, amount);
                let skin = (amount <= 100).then(|| verified.skin.clone()).flatten();
                let rev = self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed) + 1;
                let request = AmountRequest {
                    rev,
                    amount,
                    relationship,
                    before,
                    baseline: state,
                    target,
                    skin,
                };
                if self.worker.tx.send(Req::Amount(Box::new(request))).is_ok() {
                    inner.shell.harmony.hover_measuring = Some((rev, amount, slot));
                }
            }
            return;
        }
        if inner.shell.harmony.pending.is_some() {
            return;
        }
        let Some(measurement) = inner.shell.harmony.measurement.clone() else {
            return;
        };
        let relationship = if index == 0 {
            let Some(best) = measurement.report.best() else {
                return;
            };
            best.harmony
        } else {
            ORDER[index - 1]
        };
        let pixels = inner.shell.live_pixels.clone();
        let verify_baseline =
            inner.last_frame_info.gpu && inner.last_frame_info.readback_bytes == 0;
        let state = inner.state.clone();
        let rev = self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed) + 1;
        inner.shell.harmony.pending = Some((rev, slot));
        let request = HarmonySearch {
            rev,
            relationship,
            baseline: state,
            measurement,
            pixels: pixels.expect("analysed live frame"),
            verify_baseline,
        };
        if self.worker.tx.send(Req::Harmony(Box::new(request))).is_err() {
            inner.shell.harmony.pending = None;
        }
    }

    fn present_harmony_preview(&self) {
        let mut inner = self.inner.borrow_mut();
        if !inner.shell.harmony.hovering || !inner.can_apply_harmony() {
            return;
        }
        if inner.shell.harmony.chip_hover.is_some()
            && inner.shell.harmony.preview_verified().is_none()
        {
            drop(inner);
            self.ensure_harmony_preview();
            return;
        }
        if inner.shell.harmony.chip_hover.is_some() {
            let amount = inner.shell.harmony.amount.unwrap_or(100);
            let usable = inner.shell.harmony.preview_verified().is_some_and(|verified| {
                amount != 100
                    || verified.after - verified.before >= crate::worker::MIN_HARMONY_GAIN
            });
            if !usable {
                drop(inner);
                if !self.inner.borrow().shell.harmony.card_hover {
                    self.clear_harmony_preview();
                }
                return;
            }
        }
        let Some(verified) = inner.shell.harmony.preview_sample() else {
            return;
        };
        let image = Image::from_rgba8(verified.pixels.clone());
        let label = inner.shell.harmony.chip_hover.and_then(|index| {
            let relationship = if index == 0 {
                inner.shell.harmony.measurement.as_ref()?.report.best()?.harmony
            } else {
                *ORDER.get(index - 1)?
            };
            Some(format!(
                "Previewing: {} advice",
                relationship_label(relationship)
            ))
        });
        if inner.shell.harmony.preview.as_ref() == Some(&image) {
            drop(inner);
            if let (Some(ui), Some(label)) = (self.ui.upgrade(), label) {
                ui.set_harmony_preview_label(label.into());
            }
            return;
        }
        inner.shell.harmony.preview = Some(image);
        drop(inner);
        if let (Some(ui), Some(label)) = (self.ui.upgrade(), label) {
            ui.set_harmony_preview_label(label.into());
        }
        self.clear_range();
        self.refresh_canvas();
    }

    pub(super) fn receive_amount(
        &self,
        rev: u64,
        amount: i32,
        result: Result<VerifiedHarmony, String>,
    ) {
        let mut inner = self.inner.borrow_mut();
        let h = &mut inner.shell.harmony;
        if let Some((_, _, slot)) = h.hover_measuring.filter(|(rev_at, amount_at, _)| {
            *rev_at == rev && *amount_at == amount
        }) {
            h.hover_measuring = None;
            h.hover_slot = Some(slot);
            h.hover_sample = result.ok();
            let preview = h.hovering;
            drop(inner);
            if preview {
                self.present_harmony_preview();
            }
            return;
        }
        if h.measuring != Some((rev, amount)) {
            return;
        }
        h.measuring = None;
        let selected = h.amount;
        let peak = h.best_observed.map(|(_, fit)| fit)
            .or_else(|| h.suggestion()?.solved_amount().map(|v| v.reachable_fit));
        if let Ok(sample) = &result {
            if peak.is_some_and(|fit| sample.after > fit) {
                h.best_observed = Some((amount, sample.after));
            }
        }
        h.samples.retain(|&at, _| h.best_observed.is_some_and(|(best, _)| at == best));
        h.samples.insert(amount, result);
        let preview = h.hovering && selected == Some(amount);
        drop(inner);
        self.show_harmony();
        if preview {
            self.present_harmony_preview();
        }
    }

    pub(super) fn receive_harmony(
        &self,
        rev: u64,
        result: Result<Option<VerifiedHarmony>, String>,
    ) {
        let mut inner = self.inner.borrow_mut();
        let harmony = &mut inner.shell.harmony;
        if let Some((pending, slot)) = harmony.pending.filter(|(pending, _)| *pending == rev) {
            debug_assert_eq!(rev, pending);
            harmony.pending = None;
            if let Err(error) = &result {
                eprintln!("harmony verification failed: {error}");
            }
            harmony.verified[slot] = Some(result);
            let hovering = harmony.hovering;
            drop(inner);
            self.show_harmony();
            if hovering {
                self.ensure_harmony_preview();
                self.present_harmony_preview();
            }
        }
    }

    pub(super) fn invalidate_harmony(&self) {
        self.clear_harmony_preview();
        self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed);
        let mut inner = self.inner.borrow_mut();
        inner.shell.harmony.dragging = false;
        inner.shell.harmony.pending = None;
        inner.shell.harmony.reset_amount();
        inner.shell.harmony.verified = Default::default();
        inner.shell.harmony.chip_hover = None;
        inner.shell.harmony.card_hover = false;
        drop(inner);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_harmony_can_apply(false);
            ui.set_harmony_advice("".into());
            ui.set_harmony_detail("".into());
            ui.set_harmony_targets(model(Vec::new()));
        }
    }

    pub(super) fn stale_harmony(&self) {
        let mut inner = self.inner.borrow_mut();
        let h = &mut inner.shell.harmony;
        if h.dragging {
            return;
        }
        h.dragging = true;
        h.pending = None;
        h.measuring = None;
        drop(inner);
        self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed);
        self.clear_harmony_preview();
    }

    pub(super) fn harmony_dragging(&self) -> bool {
        self.inner.borrow().shell.harmony.dragging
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
            self.refresh_canvas();
        }
    }
    fn apply_harmony(&self) {
        if !self.ui.upgrade().is_some_and(|ui| ui.get_harmony_can_apply()) {
            return;
        }
        let target = {
            let inner = self.inner.borrow();
            inner
                .can_apply_harmony()
                .then(|| inner.shell.harmony.selected_verified())
                .flatten()
                .map(|v| v.target.clone())
        };
        self.clear_harmony_preview();
        if let Some(target) = target {
            self.edit(|state| *state = target);
        }
    }
}

pub(super) fn relationship_label(relationship: lx_chroma::harmony::Harmony) -> &'static str {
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
