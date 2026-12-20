//! Existing colour-advice gates on registered display pixels.

use super::native::DisplayGrade;
use super::{Grade, MAX_OFFSET, Point, Sample, disc, dot};
use crate::analysis::CHROMATIC_C;
use crate::ang_diff;
use crate::colour::{
    D65, lab_to_lch, linear_srgb_to_xyz, srgb_decode, srgb_encode, xyz_to_cielab, xyz_to_oklab,
};
use crate::harmony::{
    CB_SCALE, CR_SCALE, SkinToneCheck, is_skin_candidate, measure_skin_where, skin_check,
    skin_gate_medians,
};
use std::sync::LazyLock;

pub const MAX_NEUTRAL_DELTA_E: f32 = 2.;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ProtectionReport {
    pub neutral_delta_e: f32,
    pub ramp_delta_e: f32,
    /// Largest increase in absolute BT.601 skin line deviation, in degrees.
    pub skin_hue_worsening: f64,
    /// Largest change in median HSV saturation, as a fraction.
    pub skin_saturation_change: f64,
    pub skin_violation: bool,
    pub neutral_violation: bool,
}

impl ProtectionReport {
    pub fn passes(self) -> bool {
        !self.skin_violation && !self.neutral_violation
    }
}

type Rgb = [u8; 3];

fn encoded(rgb: Rgb) -> [f64; 3] {
    rgb.map(|v| f64::from(v) / 255.)
}

pub fn display_xyz(rgb: Rgb) -> [f32; 3] {
    static DECODE: LazyLock<[f32; 256]> =
        LazyLock::new(|| std::array::from_fn(|i| srgb_decode(i as f32 / 255.)));
    linear_srgb_to_xyz(rgb.map(|v| DECODE[v as usize]))
}

fn cielab(rgb: Rgb) -> [f32; 3] {
    xyz_to_cielab(display_xyz(rgb), D65)
}

fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

#[derive(Debug, Clone)]
struct SkinRegion {
    indices: Vec<usize>,
    before: SkinToneCheck,
    representative: usize,
}

fn skin_angle([r, g, b]: [f64; 3]) -> f64 {
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    (CR_SCALE * (r - y)).atan2(CB_SCALE * (b - y)).to_degrees()
}

#[derive(Debug, Clone)]
pub struct Screen {
    neutrals: Vec<(usize, [f32; 3])>,
    regions: Vec<SkinRegion>,
    len: usize,
}

impl Screen {
    /// The app's global sampling grid plus its overlapping 20×20 skin regions.
    /// Returns None for invalid frame dimensions.
    pub fn from_frame(pixels: &[Rgb], width: usize, height: usize) -> Option<Self> {
        Self::from_frame_with_neutrals(pixels, width, height, true)
    }

    pub fn skin_only(pixels: &[Rgb], width: usize, height: usize) -> Option<Self> {
        Self::from_frame_with_neutrals(pixels, width, height, false)
    }

    fn from_frame_with_neutrals(
        pixels: &[Rgb],
        width: usize,
        height: usize,
        neutrals: bool,
    ) -> Option<Self> {
        if width == 0 || height == 0 || width.checked_mul(height)? != pixels.len() {
            return None;
        }
        let mut screen = Self::new(
            pixels,
            (0..pixels.len()).step_by((pixels.len() / 8192).max(1)),
            neutrals,
        );
        const EDGE: usize = 20;
        if width >= 8 * EDGE && height >= 8 * EDGE {
            for row in 0..15 {
                for col in 0..15 {
                    let (left, top) = (col * width / 16, row * height / 16);
                    let (w, h) = ((col + 2) * width / 16 - left, (row + 2) * height / 16 - top);
                    let indices = (0..EDGE).flat_map(|y| {
                        (0..EDGE).map(move |x| (top + y * h / EDGE) * width + left + x * w / EDGE)
                    });
                    screen.add_region(pixels, indices, true);
                }
            }
        }
        Some(screen)
    }

    fn new(pixels: &[Rgb], indices: impl Iterator<Item = usize> + Clone, protect_neutrals: bool) -> Self {
        let neutrals = indices
            .clone()
            .filter(|_| protect_neutrals)
            .filter_map(|i| {
                let xyz = display_xyz(pixels[i]);
                (lab_to_lch(xyz_to_oklab(xyz))[1] < CHROMATIC_C)
                    .then(|| (i, xyz_to_cielab(xyz, D65)))
            })
            .collect();
        let mut screen = Self {
            neutrals,
            regions: Vec::new(),
            len: pixels.len(),
        };
        screen.add_region(pixels, indices, false);
        screen
    }

    fn add_region(&mut self, pixels: &[Rgb], indices: impl Iterator<Item = usize>, local: bool) {
        let mut count = 0;
        let indices: Vec<_> = indices
            .inspect(|_| count += 1)
            .filter(|&i| is_skin_candidate(encoded(pixels[i])))
            .collect();
        if indices.len() < 200 || (local && indices.len() * 4 < count * 3) {
            return;
        }
        let before = skin_check(&measure_skin_where(
            indices
                .iter()
                .map(|&i| encoded(pixels[i]))
                .chain(std::iter::repeat_n([0.; 3], count - indices.len())),
            |i, _| i < indices.len(),
        ));
        if before.detected && (!local || before.verdict == "on_line") {
            let median = before.hue_angle.unwrap();
            let distance = |i| ang_diff(skin_angle(encoded(pixels[i])), median).abs();
            let representative = *indices
                .iter()
                .min_by(|&&a, &&b| distance(a).total_cmp(&distance(b)))
                .unwrap();
            self.regions.push(SkinRegion {
                indices,
                before,
                representative,
            });
        }
    }

    /// Evaluate the original fixed candidate masks on a registered render.
    /// The ramp pair must have equal lengths and may be supplied separately.
    pub fn measure(&self, pixels: &[Rgb], ramp: (&[Rgb], &[Rgb])) -> Option<ProtectionReport> {
        if pixels.len() != self.len || ramp.0.len() != ramp.1.len() {
            return None;
        }
        let mut report = self.check(|i| pixels[i], false, true);
        report.ramp_delta_e = ramp
            .0
            .iter()
            .zip(ramp.1)
            .map(|(&a, &b)| delta_e(cielab(a), cielab(b)))
            .fold(0., f32::max);
        report.neutral_violation |= report.ramp_delta_e > MAX_NEUTRAL_DELTA_E;
        Some(report)
    }

    pub fn accepts_skin(&self, len: usize, rgb: impl FnMut(usize) -> Rgb) -> bool {
        len == self.len && !self.check(rgb, true, false).skin_violation
    }

    fn check(&self, mut rgb: impl FnMut(usize) -> Rgb, early_exit: bool, neutrals: bool) -> ProtectionReport {
        let mut report = ProtectionReport::default();
        for &(i, before) in self.neutrals.iter().take(if neutrals { self.neutrals.len() } else { 0 }) {
            let change = delta_e(cielab(rgb(i)), before);
            report.neutral_delta_e = report.neutral_delta_e.max(change);
            report.neutral_violation |= change > MAX_NEUTRAL_DELTA_E;
            if early_exit && report.neutral_violation {
                return report;
            }
        }
        for group in &self.regions {
            let (angle, saturation) =
                skin_gate_medians(group.indices.iter().map(|&i| encoded(rgb(i))));
            let after = (angle - group.before.line_angle + 180.).rem_euclid(360.) - 180.;
            let worse = after.abs() - group.before.deviation.unwrap().abs();
            report.skin_hue_worsening = report.skin_hue_worsening.max(worse);
            let sat = (saturation - group.before.saturation.unwrap()).abs();
            report.skin_saturation_change = report.skin_saturation_change.max(sat);
            report.skin_violation |= worse > 0.
                || (saturation < 0.15 && group.before.saturation_verdict != "undersaturated")
                || (saturation > 0.60 && group.before.saturation_verdict != "oversaturated");
            if early_exit && report.skin_violation {
                return report;
            }
        }
        report
    }
}

/// Native v1 display prediction including the OKLab gamut knee and 8-bit
/// quantization used to screen neutral and skin colours.
pub fn predict_display(sample: Sample, grade: Grade) -> Rgb {
    DisplayGrade::new(grade).rgb(sample)
}

pub struct Protection {
    screen: Screen,
    ramp: Vec<(Sample, [f32; 3])>,
    baseline: Grade,
    registered: Option<Vec<Sample>>,
}

impl Protection {
    pub fn new(samples: &[Sample], baseline: Grade) -> Self {
        let display = DisplayGrade::new(baseline);
        let rgb: Vec<_> = samples.iter().map(|&s| display.rgb(s)).collect();
        let screen = Screen::new(&rgb, 0..rgb.len(), true);
        let luminance = samples.first().map_or([0.; 3], |s| s.luminance);
        Self {
            screen,
            ramp: ramp(baseline, luminance),
            baseline,
            registered: None,
        }
    }

    pub(super) fn registered(
        pixels: &[[f32; 4]],
        mut screen: Screen,
        baseline: Grade,
        luminance: [f32; 3],
        protect_neutrals: bool,
    ) -> Option<Self> {
        if pixels.len() != screen.len {
            return None;
        }
        if !protect_neutrals {
            screen.neutrals.clear();
        }
        let mut indices: Vec<_> = screen
            .neutrals
            .iter()
            .map(|&(i, _)| i)
            .chain(
                screen
                    .regions
                    .iter()
                    .flat_map(|r| r.indices.iter().copied()),
            )
            .collect();
        indices.sort_unstable();
        indices.dedup();
        let samples = indices
            .iter()
            .map(|&i| {
                let [r, g, b, _] = pixels[i];
                Sample::from_rec2020([r, g, b], luminance)
            })
            .collect::<Option<Vec<_>>>()?;
        for (i, _) in &mut screen.neutrals {
            *i = indices.binary_search(i).unwrap();
        }
        for group in &mut screen.regions {
            for i in &mut group.indices {
                *i = indices.binary_search(i).unwrap();
            }
            group.representative = indices.binary_search(&group.representative).unwrap();
        }
        Some(Self {
            screen,
            ramp: if protect_neutrals { ramp(baseline, luminance) } else { Vec::new() },
            baseline,
            registered: Some(samples),
        })
    }

    pub fn measure(&self, samples: &[Sample], grade: Grade) -> ProtectionReport {
        self.check(samples, grade, false)
    }

    pub(super) fn accepts(&self, samples: &[Sample], grade: Grade) -> bool {
        self.check(samples, grade, true).passes()
    }

    fn check(&self, samples: &[Sample], grade: Grade, early_exit: bool) -> ProtectionReport {
        let samples = self.registered.as_deref().unwrap_or(samples);
        if grade == self.baseline {
            return ProtectionReport::default();
        }
        let display = DisplayGrade::new(grade);
        let mut ramp_delta_e = 0_f32;
        for &(s, before) in &self.ramp {
            ramp_delta_e = ramp_delta_e.max(delta_e(cielab(display.rgb(s)), before));
            if early_exit && ramp_delta_e > MAX_NEUTRAL_DELTA_E {
                return ProtectionReport {
                    ramp_delta_e,
                    neutral_violation: true,
                    ..Default::default()
                };
            }
        }
        let mut predicted = vec![None; samples.len()];
        let mut report = self.screen.check(
            |i| *predicted[i].get_or_insert_with(|| display.rgb(samples[i])),
            early_exit,
            true,
        );
        report.ramp_delta_e = ramp_delta_e;
        report.neutral_violation |= ramp_delta_e > MAX_NEUTRAL_DELTA_E;
        report
    }

    pub(super) fn retract(&self, samples: &[Sample], from: Grade, to: Grade) -> Grade {
        // The quantized skin and neutral gates need not be convex. Every
        // candidate returned here is explicitly checked.
        for t in [1., 0.75, 0.5, 0.25, 0.125, 0.0625] {
            let step = from.interpolate(to, t);
            if self.check(samples, step, true).passes() {
                return step;
            }
        }
        from
    }

    /// Linearize the protected skin medians on their nearest baseline
    /// samples. Use these half-spaces to find a feasible direction, then
    /// let the full fixed-mask median gates accept or reject it.
    pub(super) fn skin_direction(&self, samples: &[Sample], mut grade: Grade) -> Grade {
        let baseline = self.baseline;
        let samples = self.registered.as_deref().unwrap_or(samples);
        let angle = |s, g| {
            skin_angle(
                DisplayGrade::new(g)
                    .linear(s)
                    .map(|v| f64::from(srgb_encode(v.clamp(0., 1.)))),
            )
        };
        let planes: Vec<_> = self
            .screen
            .regions
            .iter()
            .filter_map(|region| {
                let s = samples[region.representative];
                let gradient: Point = std::array::from_fn(|axis| {
                    let shifted = |d| Grade {
                        offsets: baseline.offsets.map(|mut p| {
                            p[axis] += d;
                            p
                        }),
                        ..baseline
                    };
                    ang_diff(angle(s, shifted(0.0001)), angle(s, shifted(-0.0001))) / 0.0002
                });
                let w = s.basis(grade);
                let norm = dot(gradient, gradient) * dot(w, w);
                (norm > 1e-8).then_some((s, w, gradient, norm, region.before.deviation.unwrap()))
            })
            .collect();
        for _ in 0..8 {
            for &(s, w, g, norm, baseline_angle) in &planes {
                let p = s.wheel_point(grade);
                let b = s.wheel_point(baseline);
                let change = dot([p[0] - b[0], p[1] - b[1]], g);
                let margin = baseline_angle.abs();
                let target = (baseline_angle + change).clamp(-margin, margin) - baseline_angle;
                let correction = (change - target) / norm;
                if correction != 0. {
                    for i in 0..3 {
                        let p = std::array::from_fn(|axis| {
                            grade.offsets[i][axis] - w[i] * g[axis] * correction
                        });
                        grade.offsets[i] = disc(p, [0.; 2], MAX_OFFSET);
                    }
                }
            }
        }
        grade
    }
}

fn ramp(baseline: Grade, luminance: [f32; 3]) -> Vec<(Sample, [f32; 3])> {
    (0..256)
        .map(|v| {
            let rgb = srgb_decode(v as f32 / 255.);
            let s = Sample::from_rec2020([rgb; 3], luminance).unwrap();
            (s, cielab(predict_display(s, baseline)))
        })
        .collect()
}
