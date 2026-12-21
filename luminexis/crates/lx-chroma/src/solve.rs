//! Native-wheel colour advice. Offsets are Cartesian displacements in the
//! standard wheel plane, in OKLab chroma units. Luminance handles are held fixed.

pub mod mixer;
mod native;
mod protection;
use protection::Protection;
pub use protection::{MAX_NEUTRAL_DELTA_E, ProtectionReport, Screen, display_xyz, predict_display};

use crate::analysis::CHROMATIC_C;
use crate::colour::{Triple, lab_to_lch, xyz_to_oklab};
use crate::harmony::{
    Harmony, HarmonyFit, ORDER, Wheel, fit_at, fit_relationship, nearest_node, normalized_wheel,
};
use crate::{ang_diff, oklab_to_wheel, wheel_to_oklab};
use std::fmt;

pub const MAX_OFFSET: f64 = 0.035;
type Point = [f64; 2];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grade {
    pub offsets: [Point; 3],
    pub blending: f64,
    pub balance: f64,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            offsets: [[0.; 2]; 3],
            blending: 50.,
            balance: 0.,
        }
    }
}

impl Grade {
    pub fn valid(self) -> bool {
        (0. ..=100.).contains(&self.blending)
            && (-100. ..=100.).contains(&self.balance)
            && self
                .offsets
                .iter()
                .all(|p| p[0].hypot(p[1]) <= MAX_OFFSET + 1e-10)
    }

    pub fn interpolate(self, to: Self, t: f64) -> Self {
        let mix = |a, b| a + t * (b - a);
        Self {
            offsets: std::array::from_fn(|i| {
                std::array::from_fn(|j| mix(self.offsets[i][j], to.offsets[i][j]))
            }),
            blending: mix(self.blending, to.blending),
            balance: mix(self.balance, to.balance),
        }
    }
}

/// Copy of lx-grade v1's crossover and fade formulas. lx-grade depends on
/// lx-chroma, so parity is checked against the operator in integration tests.
pub fn zone_weights(tone: f32, blending: f64, balance: f64) -> [f32; 3] {
    Crossovers::new(blending, balance).at(tone)
}

#[derive(Clone, Copy)]
struct Crossovers {
    shadow: [f32; 2],
    highlight: [f32; 2],
}

impl Crossovers {
    fn new(blending: f64, balance: f64) -> Self {
        let b = (blending as f32).clamp(0., 100.);
        let width = if b <= 50. {
            0.5 + b * 0.05
        } else {
            3. + (b - 50.) * 0.24
        } / 116.;
        let shift = (balance as f32).clamp(-100., 100.) * 0.14;
        let bounds = |pivot: f32| {
            let pivot = (pivot - shift) / 116.;
            [pivot - width, pivot + width]
        };
        Self {
            shadow: bounds(51.),
            highlight: bounds(86.),
        }
    }

    fn at(self, tone: f32) -> [f32; 3] {
        let s = 1. - smoothstep(self.shadow[0], self.shadow[1], tone);
        let h = smoothstep(self.highlight[0], self.highlight[1], tone);
        [s, 1. - s - h, h]
    }
}

fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Debug, Clone, Copy)]
pub struct Sample {
    lab: Triple,
    rgb: Option<Triple>,
    tone: f32,
    fade: f64,
    wheel: Point,
    native_wheel: [f32; 2],
    /// Existing S/M/H luminance offsets are fixed during the solve.
    luminance: [f32; 3],
}

fn polar(chroma: f64, hue: f64) -> Point {
    let (sin, cos) = hue.to_radians().sin_cos();
    [chroma * cos, chroma * sin]
}

impl Sample {
    pub fn from_rec2020(rgb: Triple, luminance: [f32; 3]) -> Option<Self> {
        let y = 0.2627002 * rgb[0] + 0.6779981 * rgb[1] + 0.0593017 * rgb[2];
        Self::new(native::to_lab(rgb), y, luminance).map(|s| Self {
            rgb: Some(rgb),
            ..s
        })
    }

    pub fn new(lab: Triple, y: f32, luminance: [f32; 3]) -> Option<Self> {
        if !lab
            .into_iter()
            .chain([y])
            .chain(luminance)
            .all(f32::is_finite)
        {
            return None;
        }
        let [l, c, h] = lab_to_lch(lab);
        if !c.is_finite() {
            return None;
        }
        let hue = oklab_to_wheel(f64::from(h));
        let wheel = polar(f64::from(c), hue);
        let theta = hue.to_radians();
        let native_wheel = [c * theta.cos() as f32, c * theta.sin() as f32];
        let fade = if (0. ..1.).contains(&l) {
            smoothstep(0., 0.15, l) * smoothstep(0., 0.15, 1. - l)
        } else {
            0.
        };
        Some(Self {
            lab,
            rgb: None,
            tone: native::cube_root(y.max(0.)),
            fade: f64::from(fade),
            wheel,
            native_wheel,
            luminance,
        })
    }

    fn basis(self, grade: Grade) -> [f64; 3] {
        self.basis_at(Crossovers::new(grade.blending, grade.balance))
    }

    fn basis_at(self, crossovers: Crossovers) -> [f64; 3] {
        crossovers.at(self.tone).map(|w| f64::from(w) * self.fade)
    }

    fn wheel_point(self, grade: Grade) -> Point {
        let w = self.basis(grade);
        std::array::from_fn(|c| {
            self.wheel[c] + (0..3).map(|i| w[i] * grade.offsets[i][c]).sum::<f64>()
        })
    }

    /// The two rows are X/Y; columns are Sx, Sy, Mx, My, Hx, Hy,
    /// Blending and Balance, in native control units. At the blending
    /// midpoint the symmetric difference averages the two one-sided slopes.
    pub fn sensitivity(self, grade: Grade) -> [[f64; 8]; 2] {
        let w = self.basis(grade);
        let mut columns = [[0.; 8]; 2];
        for c in 0..2 {
            for i in 0..3 {
                columns[c][i * 2 + c] = w[i];
            }
        }
        for (i, low, high, min, max) in [
            (
                6,
                Grade {
                    blending: grade.blending - 0.05,
                    ..grade
                },
                Grade {
                    blending: grade.blending + 0.05,
                    ..grade
                },
                0.,
                100.,
            ),
            (
                7,
                Grade {
                    balance: grade.balance - 0.05,
                    ..grade
                },
                Grade {
                    balance: grade.balance + 0.05,
                    ..grade
                },
                -100.,
                100.,
            ),
        ] {
            let value = if i == 6 {
                grade.blending
            } else {
                grade.balance
            };
            let span = (value + 0.05).min(max) - (value - 0.05).max(min);
            let before = self.wheel_point(low);
            let after = self.wheel_point(high);
            for c in 0..2 {
                columns[c][i] = (after[c] - before[c]) / span;
            }
        }
        columns
    }

    /// Convert the wheel-plane Jacobian to pre-gamut OKLab a/b. Use a small
    /// symmetric displacement through the same wheel mapping as the grader.
    /// At zero chroma the wheel mapping has directional derivatives only.
    pub fn oklab_sensitivity(self, grade: Grade) -> [[f64; 8]; 2] {
        let point = self.wheel_point(grade);
        let j = self.sensitivity(grade);
        let as_ab = |p: Point| polar(p[0].hypot(p[1]), wheel_to_oklab(wheel_hue(p)));
        let mut rows = [[0.; 8]; 2];
        for i in 0..8 {
            let step = if i < 6 { 1e-6 } else { 0.05 };
            let lo = as_ab(std::array::from_fn(|axis| point[axis] - step * j[axis][i]));
            let hi = as_ab(std::array::from_fn(|axis| point[axis] + step * j[axis][i]));
            for axis in 0..2 {
                rows[axis][i] = (hi[axis] - lo[axis]) / (2. * step);
            }
        }
        rows
    }
}

#[derive(Debug, Clone)]
pub struct Target {
    pub relationship: Harmony,
    pub rotation: f64,
    /// Signed hue motion for each standard-wheel bin, in degrees.
    pub hue_flow: Wheel,
    /// Per-sample OKLab a/b, in input order, preserving baseline chroma.
    pub ab: Vec<Point>,
    pub ideal_fit: f64,
}

fn flow(angle: f64, fit: &HarmonyFit) -> f64 {
    let (distance, i) = nearest_node(angle, &fit.nodes);
    distance.copysign(ang_diff(fit.nodes[i], angle))
}

fn wheel_hue([x, y]: Point) -> f64 {
    y.atan2(x).to_degrees().rem_euclid(360.)
}

fn make_target(base: &[Point], fit: &HarmonyFit, weights: &Wheel) -> (Target, Vec<Point>) {
    let hue_flow = std::array::from_fn(|i| flow(i as f64, fit));
    let mut projected = [0.; 360];
    for (i, &w) in weights.iter().enumerate() {
        let h = (i as f64 + hue_flow[i]).round().rem_euclid(360.);
        projected[h as usize] += w;
    }
    let mut ab = Vec::with_capacity(base.len());
    let mut wheel = Vec::with_capacity(base.len());
    for &p in base {
        let c = p[0].hypot(p[1]);
        let angle = wheel_hue(p);
        let h = if c >= f64::from(CHROMATIC_C) {
            angle + flow(angle, fit)
        } else {
            angle
        };
        ab.push(polar(c, wheel_to_oklab(h)));
        wheel.push(polar(c, h));
    }
    (
        Target {
            relationship: fit.harmony,
            rotation: fit.rotation,
            hue_flow,
            ab,
            ideal_fit: fit_at(&projected, fit.harmony, fit.rotation).score,
        },
        wheel,
    )
}

fn histogram(points: impl IntoIterator<Item = Point>) -> Wheel {
    let mut raw = [0.; 360];
    for p in points {
        let c = p[0].hypot(p[1]);
        if c >= f64::from(CHROMATIC_C) {
            raw[wheel_hue(p) as usize % 360] += c;
        }
    }
    normalized_wheel(&raw)
}

/// Small weighted least-squares system supporting arbitrary real basis
/// functions of each sample. S/M/H supplies three basis columns per colour.
#[derive(Clone)]
struct LeastSquares<const N: usize> {
    gram: [[f64; N]; N],
    rhs: [f64; N],
}

impl<const N: usize> LeastSquares<N> {
    fn new() -> Self {
        Self {
            gram: [[0.; N]; N],
            rhs: [0.; N],
        }
    }

    fn add(&mut self, weight: f64, row: [f64; N], target: f64) {
        for (i, &a) in row.iter().enumerate() {
            let wa = weight * a;
            self.rhs[i] += wa * target;
            for (g, &b) in self.gram[i].iter_mut().zip(&row) {
                *g += wa * b;
            }
        }
    }

    fn gradient(&self, x: [f64; N]) -> [f64; N] {
        std::array::from_fn(|i| dot(self.gram[i], x) - self.rhs[i])
    }

    fn step_size(&self) -> f64 {
        let norm = self
            .gram
            .iter()
            .map(|r| r.iter().map(|x| x.abs()).sum::<f64>())
            .fold(0., f64::max);
        1. / norm.max(1e-12)
    }
}

fn dot<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

fn disc(point: Point, centre: Point, radius: f64) -> Point {
    let d = [point[0] - centre[0], point[1] - centre[1]];
    let scale = (radius / d[0].hypot(d[1]).max(1e-20)).min(1.);
    [centre[0] + d[0] * scale, centre[1] + d[1] * scale]
}

#[derive(Debug, Clone, Copy)]
pub struct Solution {
    pub grade: Grade,
    pub predicted_fit: f64,
    pub deviation: ProtectionReport,
}

#[derive(Debug, Clone)]
pub struct Advice {
    pub current: Solution,
    pub optimal: Solution,
    pub unconstrained: Solution,
    pub target: Target,
    target_wheel: Vec<Point>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Optimal,
    Unconstrained,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolveError {
    InvalidGrade,
    InvalidFrame,
    InvalidVerification,
    ConflictingAmountEndpoints,
}

impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidGrade => "native grade is outside its control ranges",
            Self::InvalidFrame => "input samples and Fit frame are not registered",
            Self::InvalidVerification => {
                "verification needs a valid score and one finite OKLab observation per sample"
            }
            Self::ConflictingAmountEndpoints => {
                "the unconstrained endpoint scores below the protected endpoint"
            }
        })
    }
}

impl std::error::Error for SolveError {}

/// Above 100%, evaluate a finite set of interpolated grades and retain only
/// successive score records that do not exceed the score at 200%. Holding
/// the previous key between records gives a monotone map even where hue
/// binning or sector coverage makes the fit discontinuous.
pub struct AmountCurve<'solver, 'samples> {
    solver: &'solver Solver<'samples>,
    relationship: Harmony,
    current: Solution,
    keys: Vec<(f64, Solution)>,
}

impl AmountCurve<'_, '_> {
    pub fn at(&self, amount: f64) -> Solution {
        let amount = if amount.is_nan() {
            100.
        } else {
            amount.clamp(0., 200.)
        };
        if amount < 100. {
            return self.solver.lower_amount(
                self.relationship,
                self.current,
                self.keys[0].1,
                amount,
            );
        }
        self.keys[self.keys.partition_point(|&(at, _)| at <= amount) - 1].1
    }
}

/// Registered render observations. The fit is the measured ChromaScope
/// score. One OKLab value per input sample supplies the residual direction
/// a scalar score alone cannot identify.
pub struct Verification<'a> {
    pub fit: f64,
    pub lab: &'a [Triple],
}

pub struct Refinement {
    pub measured_fit: f64,
    pub proposal: Solution,
}

/// A discrete path through grades ranked by the caller's render evaluator.
/// Upper-branch keys advance only when their measured fit strictly increases.
pub struct ScoredAmount {
    pub ideal_fit: f64,
    pub current_fit: f64,
    pub reachable_fit: f64,
    pub best_amount: i32,
    current: Grade,
    protected: Grade,
    upper: Vec<(i32, Grade)>,
}

impl ScoredAmount {
    pub fn grade(&self, amount: i32) -> Grade {
        let amount = amount.clamp(0, 200);
        if amount == 100 {
            return self.protected;
        }
        if amount < 100 {
            return self.current.interpolate(self.protected, f64::from(amount) / 100.);
        }
        self.upper[self.upper.partition_point(|&(at, _)| at <= amount) - 1].1
    }
}

pub struct Solver<'a> {
    samples: &'a [Sample],
    current: Grade,
    base: Vec<Point>,
    source: Vec<Point>,
    weights: Wheel,
    protection: Protection,
    /// Uniformly decimated indices for the nonlinear crossover solve.
    objective: Vec<(usize, f64)>,
    chromatic: Vec<(usize, f64)>,
}

impl<'a> Solver<'a> {
    pub fn new(samples: &'a [Sample], current: Grade) -> Result<Self, SolveError> {
        Self::prepare(samples, current, None)
    }

    /// Register the full Fit input and its encoded current render. The
    /// objective samples must use the same row-major stride as ChromaScope.
    /// This also enables the overlapping local skin gates.
    pub fn with_frame(
        samples: &'a [Sample],
        current: Grade,
        input: &[[f32; 4]],
        displayed: &[[u8; 3]],
        width: usize,
        height: usize,
    ) -> Result<Self, SolveError> {
        let screen = Screen::from_frame(displayed, width, height).ok_or(SolveError::InvalidFrame)?;
        Self::with_screen(samples, current, input, displayed, screen, true)
    }

    pub fn with_skin_screen(
        samples: &'a [Sample],
        current: Grade,
        input: &[[f32; 4]],
        displayed: &[[u8; 3]],
        screen: Screen,
    ) -> Result<Self, SolveError> {
        Self::with_screen(samples, current, input, displayed, screen, false)
    }

    fn with_screen(
        samples: &'a [Sample],
        current: Grade,
        input: &[[f32; 4]],
        displayed: &[[u8; 3]],
        screen: Screen,
        protect_neutrals: bool,
    ) -> Result<Self, SolveError> {
        if !current.valid() {
            return Err(SolveError::InvalidGrade);
        }
        let stride = (displayed.len() / 8192).max(1);
        if displayed.len() != input.len() || displayed.len().div_ceil(stride) != samples.len() {
            return Err(SolveError::InvalidFrame);
        }
        let luminance = samples.first().map_or([0.; 3], |s| s.luminance);
        let protection =
            Protection::registered(input, screen, current, luminance, protect_neutrals)
                .ok_or(SolveError::InvalidFrame)?;
        let base = displayed
            .iter()
            .step_by(stride)
            .map(|&p| {
                let [_, c, h] = lab_to_lch(xyz_to_oklab(display_xyz(p)));
                polar(f64::from(c), oklab_to_wheel(f64::from(h)))
            })
            .collect();
        Self::prepare(samples, current, Some((base, protection)))
    }

    fn prepare(
        samples: &'a [Sample],
        current: Grade,
        registered: Option<(Vec<Point>, Protection)>,
    ) -> Result<Self, SolveError> {
        if !current.valid() {
            return Err(SolveError::InvalidGrade);
        }
        let (base, protection) = registered.unwrap_or_else(|| {
            (
                samples.iter().map(|s| s.wheel_point(current)).collect(),
                Protection::new(samples, current),
            )
        });
        let source = samples
            .iter()
            .zip(&base)
            .map(|(s, base)| {
                let model = s.wheel_point(current);
                std::array::from_fn(|i| s.wheel[i] + base[i] - model[i])
            })
            .collect();
        let weights = histogram(base.iter().copied());
        let eligible: Vec<_> = base
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let c = p[0].hypot(p[1]);
                (c >= f64::from(CHROMATIC_C)).then_some((i, c))
            })
            .collect();
        let count = eligible.len().min(768);
        let objective = (0..count)
            .map(|i| eligible[(i * eligible.len() + eligible.len() / 2) / count])
            .collect();
        Ok(Self {
            samples,
            current,
            base,
            source,
            weights,
            protection,
            objective,
            chromatic: eligible,
        })
    }

    pub fn solve_all(&self) -> [Advice; 6] {
        let mut solutions = std::array::from_fn::<_, 6, _>(|_| None);
        lx_par::par_bands_mut(&mut solutions, 1, 1, |start, band| {
            for (slot, &relationship) in band.iter_mut().zip(&ORDER[start..]) {
                *slot = Some(self.solve(relationship));
            }
        });
        solutions.map(Option::unwrap)
    }

    /// Seed the score optimization with the joint least-squares solutions.
    /// Score both the protected and free branches with the same evaluator;
    /// the protected branch also has to pass the registered skin gate.
    pub fn solve_scored<E>(
        &self,
        relationship: Harmony,
        mut evaluate: impl FnMut(&[Grade], bool) -> Result<Vec<f64>, E>,
        mut verify_skin: impl FnMut(Grade) -> Result<bool, E>,
    ) -> Result<ScoredAmount, E> {
        let fit = fit_relationship(&self.weights, relationship);
        let (target, desired) = make_target(&self.base, &fit, &self.weights);
        let free_seed = self.outer(&desired, Mode::Unconstrained);
        let local = self.outer(&desired, Mode::Optimal);
        let along_skin = self.protection.skin_direction(self.samples, local);
        let mut candidates = vec![self.current];
        for seed in [free_seed, local, along_skin] {
            for t in [1., 0.75, 0.5, 0.25, 0.125, 0.0625] {
                let trial = self.current.interpolate(seed, t);
                if !candidates.contains(&trial) {
                    candidates.push(trial);
                }
            }
        }
        let mut scores = evaluate(&candidates, false)?;
        let baseline = scores[0];
        let best_index = |scores: &[f64]| {
            (0..scores.len()).fold(0, |best, i| if scores[i] > scores[best] { i } else { best })
        };
        let seed = candidates[best_index(&scores)];
        let mut refinement = Vec::new();
        for axis in 0..8 {
            for sign in [-1., 1.] {
                let mut trial = seed;
                match axis {
                    6 => trial.blending = (trial.blending + sign * 12.5).clamp(0., 100.),
                    7 => trial.balance = (trial.balance + sign * 12.5).clamp(-100., 100.),
                    _ => {
                        let handle = &mut trial.offsets[axis / 2];
                        handle[axis % 2] += sign * 0.005;
                        *handle = disc(*handle, [0.; 2], MAX_OFFSET);
                    }
                }
                if !candidates.contains(&trial) && !refinement.contains(&trial) {
                    refinement.push(trial);
                }
            }
        }
        scores.extend(evaluate(&refinement, false)?);
        candidates.extend(refinement);
        let mut order: Vec<_> = (0..scores.len()).collect();
        order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
        let mut protected = self.current;
        for &i in &order {
            if scores[i] <= baseline {
                break;
            }
            if self.protection.accepts(self.samples, candidates[i]) && verify_skin(candidates[i])? {
                protected = candidates[i];
                break;
            }
        }
        let free = candidates[best_index(&scores)];
        let mut sweep = [0.25, 0.5, 0.75, 1.].map(|t| self.current.interpolate(protected, t)).to_vec();
        sweep.extend((1..=16).map(|i| protected.interpolate(free, f64::from(i) / 16.)));
        let scores = evaluate(&sweep, true)?;
        let mut upper = vec![(100, protected)];
        let mut upper_fit = scores[3];
        let mut best = (100, upper_fit);
        for (amount, score) in [0, 25, 50, 75].into_iter().zip([baseline, scores[0], scores[1], scores[2]]) {
            if score > best.1 {
                best = (amount, score);
            }
        }
        for (i, (&grade, &score)) in sweep[4..].iter().zip(&scores[4..]).enumerate() {
            if score > upper_fit {
                let amount = 100 + ((i as i32 + 1) * 100 / 16);
                upper.push((amount, grade));
                upper_fit = score;
                if score > best.1 {
                    best = (amount, score);
                }
            }
        }
        // Once the peak is reached, keep the earlier keys' relative positions
        // and assign the final distinct grade to 200%.
        if let Some((amount, _)) = upper.last_mut().filter(|(amount, _)| *amount > 100) {
            if best.0 == *amount {
                best.0 = 200;
            }
            *amount = 200;
        }
        Ok(ScoredAmount {
            ideal_fit: target.ideal_fit,
            current_fit: baseline,
            reachable_fit: upper_fit,
            best_amount: best.0,
            current: self.current,
            protected,
            upper,
        })
    }

    pub fn solve(&self, relationship: Harmony) -> Advice {
        let fit = fit_relationship(&self.weights, relationship);
        let (target, desired) = make_target(&self.base, &fit, &self.weights);
        let free = self.outer(&desired, Mode::Unconstrained);
        let local = self.outer(&desired, Mode::Optimal);
        let protected = if self.protection.accepts(self.samples, free) {
            free
        } else {
            let mut best = self.protected_move(self.current, local);
            let mut loss = self.loss(best, &desired, &self.chromatic);
            for trial in [self.protection.skin_direction(self.samples, local), free] {
                let trial_loss = self.loss(trial, &desired, &self.chromatic);
                if trial_loss < loss {
                    let trial = self.protected_move(self.current, trial);
                    let trial_loss = self.loss(trial, &desired, &self.chromatic);
                    if trial_loss < loss {
                        best = trial;
                        loss = trial_loss;
                    }
                }
            }
            best
        };
        let current = Solution {
            grade: self.current,
            predicted_fit: fit.score,
            deviation: ProtectionReport::default(),
        };
        let unconstrained = self.measure(relationship, free);
        Advice {
            current,
            optimal: if protected == free {
                unconstrained
            } else {
                self.measure(relationship, protected)
            },
            unconstrained,
            target,
            target_wheel: desired,
        }
    }

    pub fn measure(&self, relationship: Harmony, grade: Grade) -> Solution {
        Solution {
            grade,
            predicted_fit: self.predicted_fit(relationship, grade),
            deviation: self.protection.measure(self.samples, grade),
        }
    }

    fn predicted_fit(&self, relationship: Harmony, grade: Grade) -> f64 {
        if grade == self.current {
            return fit_relationship(&self.weights, relationship).score;
        }
        let crossovers = Crossovers::new(grade.blending, grade.balance);
        let wheel = histogram((0..self.samples.len()).map(|i| self.point_at(i, grade, crossovers)));
        fit_relationship(&wheel, relationship).score
    }

    fn point(&self, i: usize, grade: Grade) -> Point {
        self.point_at(i, grade, Crossovers::new(grade.blending, grade.balance))
    }

    fn point_at(&self, i: usize, grade: Grade, crossovers: Crossovers) -> Point {
        let w = self.samples[i].basis_at(crossovers);
        std::array::from_fn(|c| {
            self.source[i][c] + (0..3).map(|j| w[j] * grade.offsets[j][c]).sum::<f64>()
        })
    }

    /// Recheck Amount 100% through the caller's registered CPU/GPU render.
    /// Correct quantization or gamut-model disagreements by taking a
    /// shorter feasible step. The baseline is already known to pass.
    pub fn verify_optimal<E>(
        &self,
        advice: &mut Advice,
        mut render_gate: impl FnMut(Grade) -> Result<bool, E>,
    ) -> Result<(), E> {
        for t in [1., 0.75, 0.5, 0.25, 0.125, 0.0625] {
            let grade = if t == 1. {
                advice.optimal.grade
            } else {
                self.current.interpolate(advice.optimal.grade, t)
            };
            if render_gate(grade)? {
                if t != 1. {
                    advice.optimal = self.measure(advice.target.relationship, grade);
                }
                return Ok(());
            }
        }
        advice.optimal = advice.current;
        Ok(())
    }

    /// Evaluate the first half of Amount with linear interpolation of all
    /// controls. Protection is evaluated at the requested controls.
    pub fn amount_to_optimal(&self, advice: &Advice, amount: f64) -> Solution {
        self.lower_amount(
            advice.target.relationship,
            advice.current,
            advice.optimal,
            amount,
        )
    }

    fn lower_amount(
        &self,
        relationship: Harmony,
        current: Solution,
        optimal: Solution,
        amount: f64,
    ) -> Solution {
        let t = if amount.is_nan() {
            1.
        } else {
            amount.clamp(0., 100.) / 100.
        };
        if t == 0. {
            current
        } else if t == 1. {
            optimal
        } else {
            self.measure(relationship, current.grade.interpolate(optimal.grade, t))
        }
    }

    pub fn amount_curve(&self, advice: &Advice) -> Result<AmountCurve<'_, 'a>, SolveError> {
        let first = advice.optimal;
        let last = advice.unconstrained;
        if last.predicted_fit < first.predicted_fit {
            return Err(SolveError::ConflictingAmountEndpoints);
        }
        let mut keys = vec![(100., first)];
        for i in 1..16 {
            let t = f64::from(i) / 16.;
            let grade = first.grade.interpolate(last.grade, t);
            let predicted_fit = self.predicted_fit(advice.target.relationship, grade);
            if predicted_fit >= keys.last().unwrap().1.predicted_fit
                && predicted_fit <= last.predicted_fit
            {
                keys.push((
                    100. + 100. * t,
                    Solution {
                        grade,
                        predicted_fit,
                        deviation: self.protection.measure(self.samples, grade),
                    },
                ));
            }
        }
        keys.push((200., last));
        Ok(AmountCurve {
            solver: self,
            relationship: advice.target.relationship,
            current: advice.current,
            keys,
        })
    }

    /// One damped Gauss–Newton step using the registered real render at
    /// `at`. The caller verifies the proposal on a subsequent render.
    pub fn refine(
        &self,
        advice: &Advice,
        at: Grade,
        mode: Mode,
        observed: Verification<'_>,
    ) -> Result<Refinement, SolveError> {
        if !at.valid()
            || !(0. ..=100.).contains(&observed.fit)
            || observed.lab.len() != self.samples.len()
            || advice.target_wheel.len() != self.samples.len()
            || observed.lab.iter().flatten().any(|x| !x.is_finite())
        {
            return Err(SolveError::InvalidVerification);
        }
        let mut system = LeastSquares::<8>::new();
        // Scale controls so the normal equations work in comparable units.
        let scale = [0.035, 0.035, 0.035, 0.035, 0.035, 0.035, 50., 100.];
        for &(i, weight) in &self.chromatic {
            let [_, c, h] = lab_to_lch(observed.lab[i]);
            let real = polar(f64::from(c), oklab_to_wheel(f64::from(h)));
            let want = advice.target_wheel[i];
            for (axis, row) in self.samples[i].sensitivity(at).into_iter().enumerate() {
                system.add(
                    weight,
                    std::array::from_fn(|j| row[j] * scale[j]),
                    want[axis] - real[axis],
                );
            }
        }
        let step = system.step_size();
        for (i, row) in system.gram.iter_mut().enumerate() {
            row[i] += 0.002 / step;
        }
        let step = system.step_size();
        let mut delta = [0.; 8];
        for _ in 0..48 {
            let g = system.gradient(delta);
            for i in 0..8 {
                delta[i] = (delta[i] - step * g[i]).clamp(-0.25, 0.25);
            }
        }
        let mut grade = at;
        for i in 0..3 {
            let p = std::array::from_fn(|j| {
                at.offsets[i][j] + 0.5 * delta[2 * i + j] * scale[2 * i + j]
            });
            grade.offsets[i] = disc(p, [0.; 2], MAX_OFFSET);
        }
        grade.blending = (at.blending + 0.5 * delta[6] * scale[6]).clamp(0., 100.);
        grade.balance = (at.balance + 0.5 * delta[7] * scale[7]).clamp(-100., 100.);
        if mode == Mode::Optimal {
            let from = if self.protection.measure(self.samples, at).passes() {
                at
            } else {
                self.current
            };
            grade = self.protected_move(from, grade);
        }
        let corrected = histogram(observed.lab.iter().enumerate().map(|(i, &lab)| {
            let [_, c, h] = lab_to_lch(lab);
            let real = polar(f64::from(c), oklab_to_wheel(f64::from(h)));
            let p = self.point(i, grade);
            let q = self.point(i, at);
            std::array::from_fn(|axis| real[axis] + p[axis] - q[axis])
        }));
        let proposal = Solution {
            grade,
            predicted_fit: fit_relationship(&corrected, advice.target.relationship).score,
            deviation: self.protection.measure(self.samples, grade),
        };
        Ok(Refinement {
            measured_fit: observed.fit,
            proposal,
        })
    }

    fn loss(&self, grade: Grade, desired: &[Point], support: &[(usize, f64)]) -> f64 {
        let crossovers = Crossovers::new(grade.blending, grade.balance);
        support
            .iter()
            .map(|&(i, weight)| {
                let p = self.point_at(i, grade, crossovers);
                let d = [p[0] - desired[i][0], p[1] - desired[i][1]];
                weight * dot(d, d)
            })
            .sum()
    }

    fn inner(
        &self,
        mut grade: Grade,
        desired: &[Point],
        mode: Mode,
        support: &[(usize, f64)],
    ) -> Grade {
        let mut systems = [LeastSquares::new(), LeastSquares::new()];
        let crossovers = Crossovers::new(grade.blending, grade.balance);
        for &(i, weight) in support {
            let s = self.samples[i];
            let w = s.basis_at(crossovers);
            for axis in 0..2 {
                systems[axis].add(weight, w, desired[i][axis] - self.source[i][axis]);
            }
        }
        let step = systems[0].step_size();
        // The smaller initial trust region gives the protected solve
        // directions distinct from the full-radius solution. Screen below
        // using the real gates, and also consider feasible full-radius moves.
        let radius = if mode == Mode::Optimal {
            0.007
        } else {
            MAX_OFFSET * 2.
        };
        grade.offsets = self.current.offsets;
        let mut momentum = grade.offsets;
        for k in 0..32 {
            let gradients = [0, 1].map(|axis| systems[axis].gradient(momentum.map(|p| p[axis])));
            let previous = grade.offsets;
            for i in 0..3 {
                let p = std::array::from_fn(|c| momentum[i][c] - step * gradients[c][i]);
                grade.offsets[i] = disc(
                    disc(p, self.current.offsets[i], radius),
                    [0.; 2],
                    MAX_OFFSET,
                );
                momentum[i] = std::array::from_fn(|c| {
                    grade.offsets[i][c]
                        + (grade.offsets[i][c] - previous[i][c]) * k as f64 / (k as f64 + 3.)
                });
            }
        }
        grade
    }

    fn outer(&self, desired: &[Point], mode: Mode) -> Grade {
        let solve = |shape| self.inner(shape, desired, mode, &self.objective);
        let mut best = solve(self.current);
        let mut loss = self.loss(best, desired, &self.objective);
        // Bounded pattern minimization works on both branches of the
        // piecewise crossover, including flat zones and boundary optima.
        for step in [50., 25., 12.5, 6.25] {
            let at = best;
            for (b, a) in [(step, 0.), (-step, 0.), (0., step), (0., -step)] {
                let shape = Grade {
                    blending: (at.blending + b).clamp(0., 100.),
                    balance: (at.balance + a).clamp(-100., 100.),
                    ..at
                };
                if shape.blending == at.blending && shape.balance == at.balance {
                    continue;
                }
                let trial = solve(shape);
                let score = self.loss(trial, desired, &self.objective);
                if score < loss {
                    best = trial;
                    loss = score;
                }
            }
        }
        self.inner(best, desired, mode, &self.chromatic)
    }

    fn protected_move(&self, from: Grade, to: Grade) -> Grade {
        self.protection.retract(self.samples, from, to)
    }
}
