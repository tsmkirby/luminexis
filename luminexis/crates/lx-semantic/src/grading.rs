//! Native Color Balance RGB grading controls.
//! darktable src/iop/colorbalancergb.c:63–74 declares the hard ranges.
//! The slider's 0.5 soft limit (line 1914) is presentation only.
use crate::{NativeWrite, SemanticState, wheel_map};

pub(super) const MODULE: &str = "colorbalancergb";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradeRange {
    Shadows,
    Midtones,
    Highlights,
}

impl GradeRange {
    pub const ALL: [Self; 3] = [Self::Shadows, Self::Midtones, Self::Highlights];

    fn fields(self) -> [&'static str; 3] {
        match self {
            Self::Shadows => ["shadows_Y", "shadows_C", "shadows_H"],
            Self::Midtones => ["midtones_Y", "midtones_C", "midtones_H"],
            Self::Highlights => ["highlights_Y", "highlights_C", "highlights_H"],
        }
    }
}

pub(super) fn fields() -> impl Iterator<Item = &'static str> {
    GradeRange::ALL.into_iter().flat_map(GradeRange::fields)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Grade {
    pub luminance: f64,
    pub chroma: f64,
    pub hue: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LiveGrade {
    V1(lx_grade::GradeV1),
}

impl SemanticState {
    fn baseline_grade(&self, range: GradeRange) -> Grade {
        let [luminance, chroma, hue] = range.fields().map(|field| self.baseline.get(MODULE, field));
        Grade {
            luminance,
            chroma,
            hue,
        }
    }

    pub fn grade(&self, range: GradeRange) -> Grade {
        self.grades[range as usize].unwrap_or_else(|| self.baseline_grade(range))
    }

    pub fn live_grade(&self) -> lx_grade::GradeV1 {
        let mut grade = match self.live {
            Some(LiveGrade::V1(params)) => params,
            None => lx_grade::GradeV1::default(),
        };
        grade.curve = self.tone_curve;
        grade
    }

    pub fn tone_curve(&self) -> &lx_grade::curve::Curves {
        &self.tone_curve
    }

    pub fn set_tone_curve(&mut self, curve: lx_grade::curve::Curves) {
        if self.tone_curve != curve {
            self.tone_curve = curve;
            self.version += 1;
        }
    }

    pub fn set_live_grade(&mut self, mut params: lx_grade::GradeV1) {
        // The two controls travel together only during rendering.
        params.curve = Default::default();
        let value = (params != lx_grade::GradeV1::default()).then_some(LiveGrade::V1(params));
        if self.live != value {
            self.live = value;
            self.version += 1;
        }
    }

    /// Native Live controls use the display-referred edit independently of
    /// imported or explicitly edited darktable colour balance parameters.
    pub fn live_wheel_request(&self, range: GradeRange) -> Grade {
        let h = self.live_grade().handles[range as usize];
        Grade {
            hue: f64::from(h.hue),
            chroma: f64::from(h.radius),
            luminance: f64::from(h.luminance),
        }
    }

    pub fn set_live_wheel_grade(&mut self, range: GradeRange, grade: Grade) {
        if ![grade.hue, grade.chroma, grade.luminance].into_iter().all(f64::is_finite) {
            return;
        }
        let mut live = self.live_grade();
        live.handles[range as usize] = lx_grade::Handle {
            hue: grade.hue.rem_euclid(360.0) as f32,
            radius: grade.chroma.clamp(0.0, 1.0) as f32,
            luminance: grade.luminance.clamp(-1.0, 1.0) as f32,
        };
        self.set_live_grade(live);
    }

    pub fn reset_live_wheel_grade(&mut self, range: GradeRange) {
        let mut live = self.live_grade();
        live.handles[range as usize] = Default::default();
        self.set_live_grade(live);
    }

    // The historical P5-04 solve is retained for the native calibration tooling.
    pub fn wheel_handles(&self) -> [wheel_map::Handle; 3] {
        if self.live.is_none() {
            if let Some(edit) = self.wheel {
                return edit.handles;
            }
        }
        GradeRange::ALL.map(|range| wheel_map::Handle {
            grade: self.live_wheel_request(range),
            clamped: false,
        })
    }

    pub fn wheel_request(&self, range: GradeRange) -> Grade {
        if self.live.is_none() {
            if let Some(edit) = self.wheel {
                return edit.requested[range as usize];
            }
        }
        self.live_wheel_request(range)
    }

    pub fn set_wheel_grade(&mut self, range: GradeRange, grade: Grade) {
        self.set_wheel_grade_with_context(range, grade, None);
    }

    pub fn set_wheel_grade_with_context(
        &mut self, range: GradeRange, grade: Grade, context: Option<&wheel_map::Context>,
    ) {
        if ![grade.hue, grade.chroma, grade.luminance].into_iter().all(f64::is_finite) {
            return;
        }
        let mut requested = self.wheel.map(|edit| edit.requested).unwrap_or_else(|| {
            wheel_map::positions(GradeRange::ALL.map(|range| self.grade(range)))
        });
        requested[range as usize] = Grade {
            hue: grade.hue.rem_euclid(360.0),
            chroma: grade.chroma.clamp(0.0, 1.0),
            luminance: grade.luminance.clamp(-1.0, 1.0),
        };
        let baseline = wheel_map::positions(GradeRange::ALL.map(|range| self.baseline_grade(range)));
        if requested == baseline {
            self.wheel = None;
            for range in GradeRange::ALL {
                self.store_grade(range, None);
            }
            return;
        }
        let solution = wheel_map::solve(requested, context);
        for (range, native) in GradeRange::ALL.into_iter().zip(solution.native) {
            self.store_grade(range, (native != self.baseline_grade(range)).then_some(native));
        }
        let edit = Some(wheel_map::WheelEdit { requested, handles: solution.handles });
        if self.wheel != edit {
            self.wheel = edit;
            self.version += 1;
        }
    }

    pub fn reset_wheel_grade(&mut self, range: GradeRange) {
        let baseline = wheel_map::positions(GradeRange::ALL.map(|range| self.baseline_grade(range)));
        self.set_wheel_grade(range, baseline[range as usize]);
    }

    pub fn set_grade(&mut self, range: GradeRange, value: Grade) {
        if [value.luminance, value.chroma, value.hue]
            .iter()
            .any(|v| !v.is_finite())
        {
            return;
        }
        let value = Grade {
            luminance: value.luminance.clamp(-1.0, 1.0),
            chroma: value.chroma.clamp(0.0, 1.0),
            hue: value.hue.clamp(0.0, 360.0),
        };
        self.wheel = None;
        self.store_grade(
            range,
            (value != self.baseline_grade(range)).then_some(value),
        );
    }

    pub fn reset_grade(&mut self, range: GradeRange) {
        self.wheel = None;
        self.store_grade(range, None);
    }

    fn store_grade(&mut self, range: GradeRange, value: Option<Grade>) {
        let current = &mut self.grades[range as usize];
        if *current != value {
            *current = value;
            self.version += 1;
        }
    }

    pub fn same_grading(&self, other: &Self) -> bool {
        self.grades == other.grades && self.wheel == other.wheel && self.live == other.live
    }

    pub fn grading_edit_count(&self) -> i32 {
        self.grades.iter().flatten().count() as i32
            + i32::from(self.live_grade().crossovers != lx_grade::Crossovers::default())
            + self.live_grade().handles.iter().filter(|h| h.radius != 0.0 || h.luminance != 0.0).count() as i32
    }

    pub(super) fn grade_writes(&self, all: bool) -> impl Iterator<Item = NativeWrite> + '_ {
        GradeRange::ALL.into_iter().flat_map(move |range| {
            let grade = self.grade(range);
            let baseline = self.baseline_grade(range);
            range
                .fields()
                .into_iter()
                .zip([grade.luminance, grade.chroma, grade.hue])
                .zip([baseline.luminance, baseline.chroma, baseline.hue])
                .filter_map(move |((field, value), original)| {
                    (all || value != original).then_some(NativeWrite {
                        module: MODULE,
                        field,
                        value,
                    })
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ControlId;

    #[test]
    fn live_wheel_preserves_native_grade_and_resets() {
        let mut state = SemanticState::default();
        state.set_grade(GradeRange::Shadows, Grade { hue: 45.0, chroma: 0.2, luminance: 0.1 });
        let original = state.clone();
        state.set_live_wheel_grade(GradeRange::Shadows, Grade { hue: 90.0, chroma: 0.5, luminance: -0.25 });
        assert_eq!(state.grade(GradeRange::Shadows), original.grade(GradeRange::Shadows));
        assert_eq!(state.wheel_request(GradeRange::Shadows), state.live_wheel_request(GradeRange::Shadows));
        assert_eq!(state.live_grade().handles[0].radius, 0.5);
        state.reset_live_wheel_grade(GradeRange::Shadows);
        assert!(state.same_grading(&original));
    }

    #[test]
    fn native_wheel_and_live_grade_are_independent_until_wiring() {
        let mut state = SemanticState::default();
        let original = state.clone();
        state.set_wheel_grade(GradeRange::Shadows, Grade {
            hue: 90.0, chroma: 0.5, luminance: 0.0,
        });
        assert!(state.live_grade().is_identity());
        assert!(!state.compose().is_empty());
        state.reset_wheel_grade(GradeRange::Shadows);
        assert!(state.same_grading(&original));
        assert!(state.compose().is_empty());
        let mut live = lx_grade::GradeV1::default();
        live.handles[0].radius = 0.25;
        state.set_live_grade(live);
        assert!(state.compose().is_empty());
        assert_eq!(state.live_grade(), live);
    }

    #[test]
    fn wheels_own_disjoint_full_range_fields_and_restore_loaded_values() {
        for range in GradeRange::ALL {
            let mut state = SemanticState::default();
            let [y, c, h] = range.fields();
            state.capture_baseline(|_, field| (field == c).then_some(0.12));
            let mut applied = Vec::new();
            state.set_grade(
                range,
                Grade {
                    luminance: -2.0,
                    chroma: 2.0,
                    hue: 360.0,
                },
            );
            let writes = state.compose_restoring(&mut applied);
            assert_eq!(
                writes
                    .iter()
                    .map(|w| (w.module, w.field, w.value))
                    .collect::<Vec<_>>(),
                vec![(MODULE, y, -1.0), (MODULE, c, 1.0), (MODULE, h, 360.0)]
            );
            assert!(state.required_modules().contains(&MODULE));
            state.set(ControlId::Contrast, 30.0);
            state.reset_grade(range);
            assert_eq!(
                state.compose().iter().map(|w| w.field).collect::<Vec<_>>(),
                ["contrast"]
            );
            assert!(
                state
                    .compose_restoring(&mut applied)
                    .iter()
                    .any(|w| w.field == c && w.value == 0.12)
            );
        }
    }
}
