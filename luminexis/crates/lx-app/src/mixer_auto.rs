//! Engine API shared by the colour mixer and colour strip.

use lx_chroma::harmony::Harmony;
use lx_chroma::solve::mixer::{self as solve, Bands, MixerSolution, Pixel};
use lx_core::ImageF32;
use lx_grade::GradeV1;
use lx_pipe::gpu::{AnalysisGpu, AnalysisMixerParams, GpuPipe};
use lx_semantic::mixer::{self, Band, MixerChannel, MixerId};
use lx_semantic::{RenderingCharacter, SemanticState};

/// A solve against a single committed edit. Supply a wheel proposal to solve
/// the mixer after that proposal's effect, or use the state's current grade.
pub struct MixerAutoRequest<'a> {
    pub baseline: &'a SemanticState,
    pub relationship: Option<Harmony>,
    pub wheel_grade: Option<GradeV1>,
}

pub struct MixerAutoResult {
    /// Reference is the input to the wheel advice. Current includes the
    /// selected wheel grade. Reachable includes the wheel and mixer together.
    pub fit: MixerSolution,
    baseline: SemanticState,
}

impl MixerAutoResult {
    pub fn state_at(&self, amount: u8) -> SemanticState {
        state_with_bands(&self.baseline, self.fit.bands(amount))
    }
}

fn state_with_bands(base: &SemanticState, bands: Bands) -> SemanticState {
    let mut state = base.clone();
    for id in mixer::IDS {
        let setting = bands[id.channel as usize][id.band as usize];
        if setting != base.mixer(id) / 100. {
            state.set_mixer(id, setting * 100.);
        }
    }
    state
}

fn by_band<T>(read: impl Fn(MixerId) -> T) -> [[T; 8]; 3] {
    MixerChannel::ALL.map(|channel| Band::ALL.map(|band| read(MixerId::new(band, channel))))
}

impl MixerAutoRequest<'_> {
    /// Run on a registered image pair. The renderer must apply the full
    /// semantic state in pipeline order and return encoded display pixels on
    /// the reference lattice. It can batch candidates without a GUI or bridge.
    pub fn solve_registered(
        &self,
        working: &ImageF32,
        reference: &[Pixel],
        mut render: impl FnMut(&[SemanticState]) -> Result<Vec<Vec<Pixel>>, String>,
    ) -> Result<Option<MixerAutoResult>, String> {
        let [w, h] = [working.w as usize, working.h as usize];
        if working.channels != 4
            || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(working.data.len())
        {
            return Err("Invalid mixer working image".into());
        }
        let base = self.baseline;
        let mut with_wheel = base.clone();
        if let Some(grade) = self.wheel_grade {
            with_wheel.set_live_grade(grade);
        }
        let controls = by_band(|id| base.mixer(id) / 100.);
        let bounds = [0, 1].map(|bound| by_band(|id| base.mixer_solve_bounds(id)[bound] / 100.));
        let shift = base.hue_shift().to_radians();
        let solution = solve::solve(
            [w, h],
            reference,
            self.relationship,
            controls,
            bounds,
            |i| {
                let hue = mixer::sample_ucs(&working.data[4 * i..][..3]).hue - shift;
                [mixer::band_weights(hue, 0.); 3]
            },
            |candidates| {
                let states: Vec<_> = candidates
                    .iter()
                    .map(|&bands| state_with_bands(&with_wheel, bands))
                    .collect();
                render(&states)
            },
        )?;
        Ok(solution.map(|fit| MixerAutoResult {
            fit,
            baseline: with_wheel,
        }))
    }

    /// Native Sigmoid replay from a Rec.2020 checkpoint immediately before
    /// colorequal. The returned fits describe this analysis resolution.
    /// `loaded_mixer_enabled` is the module's enabled flag before semantic edits.
    pub fn solve_sigmoid(
        &self,
        gpu: &mut AnalysisGpu,
        working: &ImageF32,
        params: AnalysisMixerParams,
        roi: f32,
        sigmoid: &lx_op_sigmoid::Data,
        long_edge: u32,
        loaded_mixer_enabled: bool,
    ) -> Result<Option<MixerAutoResult>, String> {
        self.solve_visible(gpu, working, params, roi, sigmoid, long_edge, loaded_mixer_enabled, None)
    }

    fn solve_visible(
        &self, gpu: &mut AnalysisGpu, working: &ImageF32, mut params: AnalysisMixerParams,
        roi: f32, sigmoid: &lx_op_sigmoid::Data, long_edge: u32, loaded_mixer_enabled: bool,
        registration: Option<&crate::masks::native::Registration>,
    ) -> Result<Option<MixerAutoResult>, String> {
        if !gpu.has_mixer_curve() && self.baseline.character() != RenderingCharacter::Sigmoid {
            return Err("Sigmoid replay requires a Sigmoid baseline".into());
        }
        let edge = working.w.max(working.h);
        let (checkpoint, reduced) = if edge > long_edge {
            let checkpoint = gpu
                .downsample(working, long_edge)
                .map_err(|e| e.to_string())?;
            let reduced = gpu
                .read_checkpoint(&checkpoint)
                .map_err(|e| e.to_string())?;
            (checkpoint, Some(reduced))
        } else {
            (
                gpu.fit_mixer_checkpoint(working)
                    .map_err(|e| e.to_string())?,
                None,
            )
        };
        let samples = reduced.as_ref().unwrap_or(working);
        let scale = samples.w.max(samples.h) as f32 / edge as f32;
        let roi = roi * scale;
        params.hue_shift = self.baseline.hue_shift();
        let candidate = |state: &SemanticState| {
            let enabled = loaded_mixer_enabled || state.mixer_edit_count() != 0;
            let bands = enabled.then(|| by_band(|id| state.mixer_native(id) as f32));
            (bands, state.live_grade())
        };
        // Preserve the two-dimensional GPU neighbourhood for every trial.
        // Only the statistics and their registered hue basis omit empty pixels.
        let visible = registration.map(|map| {
            (0..samples.w * samples.h).filter(|&i| map.visible([
                ((i % samples.w) as f32 + 0.5) / samples.w as f32,
                ((i / samples.w) as f32 + 0.5) / samples.h as f32,
            ])).map(|i| i as usize).collect::<Vec<_>>()
        });
        let packed;
        let samples = if let Some(indices) = &visible {
            if indices.is_empty() { return Ok(None); }
            let data = indices.iter().flat_map(|&i| samples.data[4*i..4*i+4].iter().copied()).collect();
            packed = ImageF32::new(indices.len() as u32, 1, 4, data).map_err(|e| e.to_string())?;
            &packed
        } else { samples };
        let mut render = |trials: &[_]| -> Result<Vec<Vec<Pixel>>, String> {
            gpu.encoded_mixer(&checkpoint, params, roi, sigmoid, trials)
                .map_err(|e| e.to_string())
                .map(|rows| {
                    rows.into_iter()
                        .map(|row| {
                            let rgb = |[r,g,b,_]: [u8;4]| [r,g,b];
                            match &visible {
                                Some(indices) => indices.iter().map(|&i| rgb(row[i])).collect(),
                                None => row.into_iter().map(rgb).collect(),
                            }
                        })
                        .collect()
                })
        };
        let reference_trial = candidate(self.baseline);
        let reference = render(&[reference_trial])?.remove(0);
        self.solve_registered(samples, &reference, |states| {
            let trials: Vec<_> = states.iter().map(candidate).collect();
            let unrendered: Vec<_> = trials
                .iter()
                .copied()
                .filter(|trial| *trial != reference_trial)
                .collect();
            let mut rendered = render(&unrendered)?.into_iter();
            Ok(trials
                .into_iter()
                .map(|trial| {
                    if trial == reference_trial {
                        reference.clone()
                    } else {
                        rendered.next().expect("one frame per native mixer trial")
                    }
                })
                .collect())
        })
    }
}

/// Lifecycle for an Auto consumer. Live edits invalidate an in-flight solve
/// and retain the previous card. Release supplies a fresh committed checkpoint
/// and a ticket. A previous photo, selection, or edit cannot publish over it.
#[derive(Default)]
pub struct MixerAuto {
    revision: u64,
    stale: bool,
    result: Option<MixerAutoResult>,
}

impl MixerAuto {
    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.stale = true;
    }

    pub fn release(&mut self) -> u64 {
        self.invalidate();
        self.revision
    }

    pub fn recompute_on_release(
        &mut self,
        solve: impl FnOnce() -> Result<Option<MixerAutoResult>, String>,
    ) -> Result<(), String> {
        let revision = self.release();
        let result = solve()?;
        self.publish(revision, result);
        Ok(())
    }

    /// Run release against a native Fit graph committed for the request's edit.
    /// The graph must use linear Rec.2020 as its work profile and Sigmoid as its
    /// only mapper. Keep the same document/edit revision while publishing the solve.
    pub fn recompute_native_on_release(
        &mut self,
        request: &MixerAutoRequest<'_>,
        pipe: &mut GpuPipe,
        gpu: &mut AnalysisGpu,
        params: AnalysisMixerParams,
        sigmoid: &lx_op_sigmoid::Data,
        long_edge: u32,
        loaded_mixer_enabled: bool,
    ) -> Result<(), String> {
        self.recompute_on_release(|| request.solve_native(
            pipe, gpu, params, sigmoid, long_edge, loaded_mixer_enabled,
        ))
    }

    pub fn publish(&mut self, revision: u64, result: Option<MixerAutoResult>) -> bool {
        if revision != self.revision || !self.stale {
            return false;
        }
        self.result = result;
        self.stale = false;
        true
    }

    pub fn card(&self) -> (Option<&MixerAutoResult>, bool) {
        (self.result.as_ref(), self.stale)
    }

    pub(crate) fn is_pending(&self, revision: u64) -> bool {
        revision == self.revision && self.stale
    }
}

impl MixerAutoRequest<'_> {
    pub(crate) fn solve_native(
        &self,
        pipe: &mut GpuPipe,
        gpu: &mut AnalysisGpu,
        params: AnalysisMixerParams,
        sigmoid: &lx_op_sigmoid::Data,
        long_edge: u32,
        loaded_mixer_enabled: bool,
    ) -> Result<Option<MixerAutoResult>, String> {
        self.solve_native_visible(pipe, gpu, params, sigmoid, long_edge, loaded_mixer_enabled, None)
    }

    pub(crate) fn solve_native_visible(
        &self, pipe: &mut GpuPipe, gpu: &mut AnalysisGpu, params: AnalysisMixerParams,
        sigmoid: &lx_op_sigmoid::Data, long_edge: u32, loaded_mixer_enabled: bool,
        registration: Option<&crate::masks::native::Registration>,
    ) -> Result<Option<MixerAutoResult>, String> {
        let (working, roi) = pipe.capture_native_pre_mixer().map_err(|e| e.to_string())?;
        gpu.set_mixer_profile(Some(pipe));
        let result = self.solve_visible(gpu, &working, params, roi, sigmoid, long_edge, loaded_mixer_enabled, registration);
        gpu.set_mixer_profile(None);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{AnalysisGpu, GpuPipe, MixerAuto, MixerAutoRequest, SemanticState};

    #[test]
    fn mixer_release_retracts_superseded_work() {
        let mut auto = MixerAuto::default();
        let first = auto.release();
        auto.invalidate();
        assert!(!auto.publish(first, None));
        assert!(auto.card().1);
        let second = auto.release();
        assert!(auto.publish(second, None));
        assert!(!auto.card().1);
        assert!(!auto.publish(second, None));
        let failed = auto.recompute_on_release(|| Err("missing checkpoint".into()));
        assert!(failed.is_err());
        assert!(auto.card().1);
    }

    #[test]
    fn mixer_release_uses_the_native_graph() {
        let _quiet = crate::heavy_test();
        let mut pipe = GpuPipe::new().unwrap();
        let mut analysis = pipe.analysis().unwrap();
        let mosaic: Vec<_> = (0..65 * 53)
            .map(|i| match (i / 65 % 2, i % 65 % 2) {
                (0, 0) => 0.375,
                (1, 1) => 0.0625,
                _ => 0.1875,
            })
            .collect();
        pipe.upload_native_bayer(&mosaic, 65, 53, 0x94949494, 1.0, Default::default())
            .unwrap();
        let sigmoid = lx_op_sigmoid::commit_params(&Default::default());
        pipe.set_sigmoid(&sigmoid);
        let state = SemanticState::default();
        let request = MixerAutoRequest {
            baseline: &state,
            relationship: None,
            wheel_grade: None,
        };
        let mut auto = MixerAuto::default();
        let obsolete = auto.release();
        auto.recompute_native_on_release(
            &request,
            &mut pipe,
            &mut analysis,
            AnalysisGpu::default_mixer_params(),
            &sigmoid,
            256,
            false,
        )
        .unwrap();
        assert!(!auto.card().1);
        assert!(!auto.publish(obsolete, None));
    }
}
