//! Fit selection and the cached, verified full-Fit edit used by hover and Apply.
use super::v2::{grade_handle, model};
use super::{Controller, Inner, MainWindow, same_edit};
use crate::instruments::HarmonyMeasurement;
use crate::worker::{AmountRequest, HarmonySearch, Req, VerifiedHarmony, scaled_target};
use lx_chroma::harmony::{Harmony, ORDER};
use lx_semantic::GradeRange;
use slint::Image;
use std::rc::Rc;
use std::sync::{Arc, atomic::Ordering};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct HarmonyState {
    pub measurement: Option<HarmonyMeasurement>,
    selected: usize,
    preview: Option<Image>,
    pub(super) active_wheel: Option<Image>,
    pending: Option<(u64, usize)>,
    verified: [Option<Result<Option<VerifiedHarmony>, String>>; 6],
    pub(super) eligible: bool,
    amount: Option<i32>,
    measuring: Option<(u64, i32)>,
    sweep_after: Option<Instant>,
    samples: std::collections::BTreeMap<i32, Result<VerifiedHarmony, String>>,
    hovering: bool,
    best_sample: Option<i32>,
}

fn relation_index(relationship: Harmony) -> usize {
    ORDER
        .iter()
        .position(|&candidate| candidate == relationship)
        .unwrap()
}

impl HarmonyState {
    pub(super) fn initial_selection(&self) -> usize { self.selected }
    pub(super) fn measuring_advice(&self) -> bool {
        self.pending.is_some() || self.measuring.is_some() || self.sweep_after.is_some()
    }


    pub(super) fn initial_pending(&mut self, pending: Option<(u64, usize)>) {
        self.pending = pending;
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
        self.sweep_after = None;
        self.samples.clear();
        self.best_sample = None;
        self.hovering = false;
    }

    fn selected_verified(&self) -> Option<&VerifiedHarmony> {
        match self.amount.unwrap_or(100) {
            100 => self.suggestion(),
            n => self.samples.get(&n)?.as_ref().ok(),
        }
    }

    // During fast drags, present the closest completed real frame while
    // the exact trial is pending. Scores and Apply only use exact matches.
    fn preview_sample(&self) -> Option<&VerifiedHarmony> {
        let n = self.amount.unwrap_or(100);
        self.samples
            .iter()
            .filter_map(|(&k, v)| Some((k, v.as_ref().ok()?)))
            .chain(std::iter::once((100, self.suggestion()?)))
            .min_by_key(|(k, _)| (k - n).abs())
            .map(|(_, v)| v)
    }

    fn suggestion(&self) -> Option<&VerifiedHarmony> {
        let slot = if self.selected == 0 {
            relation_index(self.measurement.as_ref()?.report.best()?.harmony)
        } else {
            self.selected - 1
        };
        self.verified[slot].as_ref()?.as_ref().ok()?.as_ref()
    }
}
impl Inner {
    fn can_apply_harmony(&self) -> bool {
        !self.before_held
            && !self.shell.loading()
            && self.gate.settled()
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
                let mut inner = c.inner.borrow_mut();
                if inner.shell.harmony.selected != index as usize {
                    inner.shell.harmony.reset_amount();
                    inner.shell.harmony.pending = None;
                    c.worker.harmony_rev.fetch_add(1, Ordering::Relaxed);
                }
                inner.shell.harmony.selected = index as usize;
                drop(inner);
                c.show_harmony();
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
            c.hover_harmony(true);
        });
        let c = self.clone();
        ui.on_harmony_hover(move |hovered| c.hover_harmony(hovered));
        let c = self.clone();
        ui.on_harmony_apply(move || c.apply_harmony());
    }

    pub(super) fn show_harmony(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let mut inner = self.inner.borrow_mut();
        let current = inner.can_apply_harmony();
        let state = inner.state.clone();
        let pixels = inner.shell.live_pixels.clone();
        let verify_baseline = inner.last_frame_info.path == crate::worker::RenderPath::Gpu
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
                            action = verified.action.clone();
                            let target = scaled_target(&state, &verified.target, amount);
                            let score = harmony
                                .selected_verified()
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
                                relationship_label(relationship),
                                verified.before,
                                score,
                                amount
                            );
                            enabled = true;
                            targets = GradeRange::ALL
                                .into_iter()
                                .map(|range| grade_handle(range, &target))
                                .collect();
                            // Each sweep request yields to user input.
                            let sweep = [150, 200, 50, 125, 175, 75, 25, 0];
                            let next = std::iter::once(amount)
                                .chain(sweep)
                                .find(|&n| n != 100 && !harmony.samples.contains_key(&n));
                            if sweep.iter().all(|n| harmony.samples.contains_key(n)) {
                                best_amount = harmony.best_sample.unwrap_or(100);
                                harmony.sweep_after = None;
                            }
                            if let Some(n) = next.filter(|_| harmony.measuring.is_none()) {
                                // Give foreground input time to supersede a newly
                                // offered suggestion before starting its optional
                                // amount sweep. A requested amount goes immediately.
                                let sweep_after = *harmony.sweep_after.get_or_insert_with(
                                    || Instant::now() + Duration::from_millis(180),
                                );
                                if harmony.amount == Some(n) || Instant::now() >= sweep_after {
                                    let rev =
                                        self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed) + 1;
                                    let request = AmountRequest {
                                        rev,
                                        amount: n,
                                        relationship,
                                        before: verified.before,
                                        baseline: state.clone(),
                                        target: scaled_target(&state, &verified.target, n),
                                    };
                                    if self.worker.tx.send(Req::Amount(Box::new(request))).is_ok() {
                                        harmony.measuring = Some((rev, n));
                                    }
                                }
                            }
                        }
                        Some(Ok(None)) => {
                            action = "No further grading recommended".into();
                            detail = if fit.score + crate::worker::MIN_HARMONY_GAIN > 100.0 {
                                "This relationship is already close to a perfect fit."
                            } else {
                                "No verified gain that preserves skin and neutrals."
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
        let ready = enabled && harmony.selected_verified().is_some();
        let selected = harmony.selected as i32;
        drop(inner);
        ui.set_amount_ready(ready);
        ui.set_amount(amount);
        ui.set_best_amount(best_amount);
        ui.set_harmony_selected(selected);
        ui.set_harmony_scores(model(scores.into_iter().map(Into::into).collect()));
        ui.set_harmony_summary(summary.into());
        ui.set_harmony_preview_label(preview_label.into());
        ui.set_harmony_advice(action.into());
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
        let harmony = &inner.shell.harmony;
        let sweep_due = current && harmony.measuring.is_none()
            && harmony.sweep_after.is_some_and(|due| Instant::now() >= due);
        drop(inner);
        if changed || sweep_due {
            if !current {
                self.clear_harmony_preview();
            }
            self.show_harmony();
        }
    }

    fn hover_harmony(&self, hovered: bool) {
        self.inner.borrow_mut().shell.harmony.hovering = hovered;
        if !hovered {
            self.clear_harmony_preview();
            return;
        }
        let mut inner = self.inner.borrow_mut();
        if !inner.can_apply_harmony() {
            return;
        }
        let Some(verified) = inner.shell.harmony.preview_sample() else {
            return;
        };
        let image = Image::from_rgba8(verified.pixels.clone());
        if inner.shell.harmony.preview.as_ref() == Some(&image) {
            return;
        }
        inner.shell.harmony.preview = Some(image);
        drop(inner);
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
        if h.measuring != Some((rev, amount)) {
            return;
        }
        h.measuring = None;
        let selected = h.amount;
        let peak = h
            .best_sample
            .and_then(|n| h.samples.get(&n)?.as_ref().ok())
            .or_else(|| h.suggestion())
            .map(|v| v.after);
        if result
            .as_ref()
            .is_ok_and(|v| peak.is_some_and(|score| v.after > score))
        {
            h.best_sample = Some(amount);
        }
        let best = h.best_sample;
        h.samples
            .retain(|&n, _| n % 25 == 0 || Some(n) == selected || Some(n) == best);
        h.samples.insert(amount, result);
        let preview = h.hovering && selected == Some(amount);
        drop(inner);
        self.show_harmony();
        if preview {
            self.hover_harmony(true);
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
            drop(inner);
            self.show_harmony();
        }
    }

    pub(super) fn invalidate_harmony(&self) {
        self.clear_harmony_preview();
        self.worker.harmony_rev.fetch_add(1, Ordering::Relaxed);
        let mut inner = self.inner.borrow_mut();
        inner.shell.harmony.pending = None;
        inner.shell.harmony.reset_amount();
        inner.shell.harmony.verified = Default::default();
        drop(inner);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_harmony_can_apply(false);
            ui.set_harmony_advice("".into());
            ui.set_harmony_detail("".into());
            ui.set_harmony_targets(model(Vec::new()));
        }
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
