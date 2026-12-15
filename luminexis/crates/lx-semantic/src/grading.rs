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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grade {
    pub luminance: f64,
    pub chroma: f64,
    pub hue: f64,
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

    pub fn wheel_handles(&self) -> [wheel_map::Handle; 3] {
        self.wheel.map_or_else(
            || {
                wheel_map::positions(GradeRange::ALL.map(|range| self.grade(range))).map(|grade| {
                    wheel_map::Handle {
                        grade,
                        clamped: false,
                    }
                })
            },
            |edit| edit.handles,
        )
    }

    pub fn wheel_request(&self, range: GradeRange) -> Grade {
        self.wheel.map_or_else(
            || self.wheel_handles()[range as usize].grade,
            |edit| edit.requested[range as usize],
        )
    }

    pub fn set_wheel_grade(
        &mut self,
        range: GradeRange,
        grade: Grade,
        context: Option<&wheel_map::Context>,
    ) {
        if !grade.hue.is_finite() || !grade.chroma.is_finite() {
            return;
        }
        let mut requested = GradeRange::ALL.map(|range| self.wheel_request(range));
        requested[range as usize] = Grade {
            hue: grade.hue.rem_euclid(360.0),
            chroma: grade.chroma.clamp(0.0, 1.0),
            luminance: self.grade(range).luminance,
        };
        let solution = wheel_map::solve(requested, context);
        for (range, native) in GradeRange::ALL.into_iter().zip(solution.native) {
            self.set_grade(range, native);
        }
        self.wheel = Some(wheel_map::WheelEdit {
            requested,
            handles: solution.handles,
        });
    }

    pub fn reset_wheel_grade(&mut self, range: GradeRange, context: Option<&wheel_map::Context>) {
        if self.wheel.is_none() {
            self.reset_grade(range);
            return;
        }
        let baseline = GradeRange::ALL.map(|range| self.baseline_grade(range));
        let target = wheel_map::positions(baseline)[range as usize];
        self.set_wheel_grade(range, target, context);
        let mut native = self.grade(range);
        native.luminance = target.luminance;
        self.set_grade(range, native);
        if self.wheel.is_some_and(|edit| {
            edit.requested
                .into_iter()
                .zip(wheel_map::positions(baseline))
                .all(|(a, b)| a.chroma == b.chroma && (a.chroma == 0.0 || a.hue == b.hue))
        }) {
            for range in GradeRange::ALL {
                let luminance = self.grade(range).luminance;
                self.set_grade(
                    range,
                    Grade {
                        luminance,
                        ..baseline[range as usize]
                    },
                );
            }
            self.wheel = None;
        }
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
        let current = self.grade(range);
        if current.hue != value.hue || current.chroma != value.chroma {
            self.wheel = None;
        } else if let Some(edit) = &mut self.wheel {
            edit.requested[range as usize].luminance = value.luminance;
            edit.handles[range as usize].grade.luminance = value.luminance;
        }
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
        self.grades == other.grades
    }

    pub fn grading_edit_count(&self) -> i32 {
        self.grades.iter().flatten().count() as i32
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
