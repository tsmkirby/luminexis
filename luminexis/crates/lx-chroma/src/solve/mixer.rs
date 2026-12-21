//! Registered, render-verified least squares for the eight mixer bands.

use super::{LeastSquares, Screen, display_xyz, dot, make_target, polar};
use crate::analysis::{CHROMATIC_C, wheel_histogram};
use crate::colour::{lab_to_lch, xyz_to_oklab};
use crate::harmony::{
    Harmony, Wheel, fit_relationship, fit_relationships, normalized_wheel, score as harmony_score,
    sector_distance,
};
use crate::oklab_to_wheel;

/// Channel order is hue, saturation, luminance. Values are normalized controls.
pub type Bands = [[f64; 8]; 3];
pub type Pixel = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmountStep {
    pub amount: u8,
    pub bands: Bands,
    pub fit: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MixerSolution {
    pub relationship: Harmony,
    pub rotation: f64,
    pub ideal_fit: f64,
    pub reference_fit: f64,
    pub current_fit: f64,
    pub protected_fit: f64,
    pub reachable_fit: f64,
    pub best_amount: u8,
    current: Bands,
    protected: Bands,
    // Only scored, strictly improving upper settings may be selected.
    upper: Vec<AmountStep>,
}

impl MixerSolution {
    pub fn bands(&self, amount: u8) -> Bands {
        if amount <= 100 {
            return mix(self.current, self.protected, f64::from(amount) / 100.);
        }
        self.upper
            .iter()
            .rev()
            .find(|step| step.amount <= amount)
            .map_or(self.protected, |step| step.bands)
    }

    pub fn upper_steps(&self) -> &[AmountStep] {
        &self.upper
    }

    /// Score of the actual setting selected by Amount, if already verified.
    /// Intermediate values below 100 can be measured by the caller on demand.
    pub fn verified_fit(&self, amount: u8) -> Option<f64> {
        match amount {
            0 => Some(self.current_fit),
            1..=99 if self.current != self.protected => None,
            1..=100 => Some(self.protected_fit),
            _ => Some(
                self.upper
                    .iter()
                    .rev()
                    .find(|step| step.amount <= amount)
                    .map_or(self.protected_fit, |step| step.fit),
            ),
        }
    }
}

fn mix(from: Bands, to: Bands, t: f64) -> Bands {
    match t {
        0. => from,
        1. => to,
        _ => std::array::from_fn(|c| {
            std::array::from_fn(|i| from[c][i] + t * (to[c][i] - from[c][i]))
        }),
    }
}

fn lab(pixel: Pixel) -> [f64; 3] {
    xyz_to_oklab(display_xyz(pixel)).map(f64::from)
}

fn weights(pixels: &[Pixel], stride: usize) -> Wheel {
    let histogram = wheel_histogram(pixels.iter().step_by(stride).copied().map(display_xyz))
        .expect("encoded display pixels have finite XYZ");
    normalized_wheel(&histogram.map(f64::from))
}

struct Observation {
    index: usize,
    desired: [f64; 3],
    weight: f64,
    sensitivity: [[f64; 24]; 3],
}

fn propose(samples: &[Observation], rendered: &[Pixel], at: Bands, lo: Bands, hi: Bands) -> Bands {
    let mut system = LeastSquares::<24>::new();
    for sample in samples {
        let actual = lab(rendered[sample.index]);
        for (j, row) in sample.sensitivity.iter().enumerate() {
            system.add(sample.weight, *row, sample.desired[j] - actual[j]);
        }
    }
    let ridge = 0.003 / system.step_size();
    for (i, row) in system.gram.iter_mut().enumerate() {
        row[i] += ridge;
    }
    let step = system.step_size();
    let mut delta = [0.; 24];
    for _ in 0..48 {
        let gradient = system.gradient(delta);
        for (i, value) in delta.iter_mut().enumerate() {
            let (c, b) = (i / 8, i % 8);
            *value = (*value - step * gradient[i]).clamp(lo[c][b] - at[c][b], hi[c][b] - at[c][b]);
        }
    }
    std::array::from_fn(|c| {
        std::array::from_fn(|b| (at[c][b] + delta[c * 8 + b]).clamp(lo[c][b], hi[c][b]))
    })
}

fn score_proposals(
    samples: &[Observation],
    rendered: &[Pixel],
    controls: [Bands; 3],
    fit: &crate::harmony::HarmonyFit,
) -> [Bands; 3] {
    let [at, lo, hi] = controls;
    let (distances, nearest, nodes) = sector_distance(fit.harmony, fit.rotation);
    let actual: Vec<_> = samples
        .iter()
        .map(|sample| lab(rendered[sample.index]))
        .collect();
    let mut best = [(f64::NEG_INFINITY, at); 3];
    for axis in 0..24 {
        let (c, b) = (axis / 8, axis % 8);
        for step in [-0.18, 0.18] {
            let mut bands = at;
            bands[c][b] = (at[c][b] + step).clamp(lo[c][b], hi[c][b]);
            let delta = bands[c][b] - at[c][b];
            if delta == 0. {
                continue;
            }
            let mut distance = 0.;
            let mut total = 0.;
            let mut shares = [0.; 4];
            for (sample, &[_, a, b]) in samples.iter().zip(&actual) {
                let a = a + delta * sample.sensitivity[1][axis];
                let b = b + delta * sample.sensitivity[2][axis];
                let chroma = a.hypot(b);
                if chroma >= f64::from(CHROMATIC_C) {
                    let bin =
                        oklab_to_wheel(b.atan2(a).to_degrees().rem_euclid(360.)) as usize % 360;
                    total += chroma;
                    distance += distances[bin] * chroma;
                    if distances[bin] <= 1e-6 {
                        shares[nearest[bin]] += chroma;
                    }
                }
            }
            let score = if total > 0. {
                let shares = shares.map(|share| share / total);
                harmony_score(
                    distance / total,
                    &shares[..nodes.len()],
                    fit.harmony == Harmony::Analogous,
                )
            } else {
                0.
            };
            if score > best[c].0 {
                best[c] = (score, bands);
            }
        }
    }
    best.map(|(_, bands)| bands)
}

/// `reference` is the registered Live-wheel render used to select/project the
/// template. `render` replays candidates with the grade already chosen for the
/// mixer pass. `basis` supplies per-channel node weights at the source hue.
/// All images must have the same sample positions and display encoding.
pub fn solve(
    [width, height]: [usize; 2],
    reference: &[Pixel],
    relationship: Option<Harmony>,
    current: Bands,
    bounds: [Bands; 2],
    mut basis: impl FnMut(usize) -> Bands,
    mut render: impl FnMut(&[Bands]) -> Result<Vec<Vec<Pixel>>, String>,
) -> Result<Option<MixerSolution>, String> {
    let len = reference.len();
    if len == 0 || width.checked_mul(height) != Some(len) {
        return Err("Mixer reference does not match its checkpoint".into());
    }
    let [lo, hi] = bounds;
    if (0..3).any(|c| {
        (0..8).any(|b| {
            !lo[c][b].is_finite()
                || !hi[c][b].is_finite()
                || !(lo[c][b]..=hi[c][b]).contains(&current[c][b])
        })
    }) {
        return Err("Invalid mixer control bounds".into());
    }
    let stride = (len / 8192).max(1);
    let reference_weights = weights(reference, stride);
    let points: Vec<_> = reference
        .iter()
        .step_by(stride)
        .map(|&pixel| {
            let [_, c, h] = lab_to_lch(xyz_to_oklab(display_xyz(pixel)));
            polar(f64::from(c), oklab_to_wheel(f64::from(h)))
        })
        .collect();
    let eligible: Vec<_> = points
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let c = p[0].hypot(p[1]);
            (c >= f64::from(CHROMATIC_C)).then_some((i, c))
        })
        .collect();
    if eligible.len() * 20 < points.len() {
        return Ok(None);
    }
    let fit = relationship.map_or_else(
        || fit_relationships(&reference_weights).remove(0),
        |relationship| fit_relationship(&reference_weights, relationship),
    );
    let (target, _) = make_target(&points, &fit, &reference_weights);
    let score = |pixels: &[Pixel]| fit_relationship(&weights(pixels, stride), fit.harmony).score;
    let mut checked_render = |candidates: &[Bands]| {
        let frames = render(candidates)?;
        if frames.len() != candidates.len() || frames.iter().any(|frame| frame.len() != len) {
            return Err("Mixer renders do not match the analysis checkpoint".into());
        }
        Ok::<_, String>(frames)
    };

    // Probe the actual render in each channel. Factor each response through
    // the band interpolation basis to obtain a local Jacobian in 24 controls.
    let probes: [Bands; 4] = std::array::from_fn(|p| {
        let mut trial = current;
        if p > 0 {
            let c = p - 1;
            let positive_room = (0..8).map(|i| hi[c][i] - current[c][i]).sum::<f64>();
            let negative_room = (0..8).map(|i| current[c][i] - lo[c][i]).sum::<f64>();
            let d = if positive_room >= negative_room {
                0.2
            } else {
                -0.2
            };
            for b in 0..8 {
                trial[c][b] = (trial[c][b] + d).clamp(lo[c][b], hi[c][b]);
            }
        }
        trial
    });
    let first = checked_render(&probes)?;
    let baseline = &first[0];
    let current_fit = score(baseline);
    let screen = Screen::skin_only(baseline, width, height).expect("validated mixer dimensions");
    let count = eligible.len().min(768);
    let samples: Vec<_> = (0..count)
        .map(|i| {
            let (sample, weight) = eligible[(i * eligible.len() + eligible.len() / 2) / count];
            let index = sample * stride;
            let basis = basis(index);
            let original = lab(baseline[index]);
            let sensitivity: [_; 3] = std::array::from_fn(|c| {
                let delta = std::array::from_fn(|b| probes[c + 1][c][b] - current[c][b]);
                let distance = dot(basis[c], delta);
                let measured = lab(first[c + 1][index]);
                let change = if distance.abs() > 0.04 {
                    std::array::from_fn(|j| (measured[j] - original[j]) / distance)
                } else {
                    [0.; 3]
                };
                (basis[c], change)
            });
            let [a, b] = target.ab[sample];
            Observation {
                index,
                desired: [lab(reference[index])[0], a, b],
                weight,
                sensitivity: std::array::from_fn(|j| {
                    std::array::from_fn(|i| {
                        let (basis, change) = sensitivity[i / 8];
                        basis[i % 8] * change[j]
                    })
                }),
            }
        })
        .collect();

    let mut protected = (current, current_fit);
    let mut free = protected;
    let score_batch =
        |frames: &[Vec<Pixel>]| lx_par::par_map_index(frames.len(), 1, |i| score(&frames[i]));
    let mut consider = |candidates: &[Bands], frames: &[Vec<Pixel>]| {
        let mut best = None;
        for (i, ((&bands, pixels), fit)) in candidates
            .iter()
            .zip(frames)
            .zip(score_batch(frames))
            .enumerate()
        {
            if fit > free.1 {
                free = (bands, fit);
                best = Some(i);
            }
            if fit > protected.1 && screen.accepts_skin(pixels.len(), |j| pixels[j]) {
                protected = (bands, fit);
            }
        }
        (best, free.0)
    };
    let (best_probe, _) = consider(&probes[1..], &first[1..]);
    let probe_render = best_probe.map_or(baseline, |i| &first[i + 1]);
    let seed = propose(&samples, baseline, current, lo, hi);
    let trials = [1., 0.5, 0.25, 0.125].map(|t| mix(current, seed, t));
    let frames = checked_render(&trials)?;
    let (best, at) = consider(&trials, &frames);
    let observed = best.map_or(probe_render, |i| &frames[i]);
    let refined = propose(&samples, observed, at, lo, hi);
    let rendered_fit = fit_relationship(&weights(observed, stride), fit.harmony);
    let [a, b, c] = score_proposals(&samples, observed, [at, lo, hi], &rendered_fit);
    let refined_trials = [refined, mix(at, refined, 0.5), a, b, c];
    consider(&refined_trials, &checked_render(&refined_trials)?);

    let mut upper = Vec::new();
    if free.1 > protected.1 {
        let sweep = [0.2, 0.4, 0.6, 0.8].map(|t| mix(protected.0, free.0, t));
        let frames = checked_render(&sweep)?;
        let mut verified = vec![protected];
        let mut protected_index = 0;
        for (i, ((bands, pixels), fit)) in sweep
            .into_iter()
            .zip(&frames)
            .zip(score_batch(&frames))
            .enumerate()
        {
            if fit > protected.1 && screen.accepts_skin(pixels.len(), |j| pixels[j]) {
                protected = (bands, fit);
                protected_index = i + 1;
            }
            verified.push((bands, fit));
        }
        verified.push(free);
        let peak = (0..verified.len()).fold(protected_index, |best, i| {
            if verified[i].1 > verified[best].1 {
                i
            } else {
                best
            }
        });
        let mut leading_fit = protected.1;
        for i in 1..=peak.abs_diff(protected_index) {
            let index = if peak > protected_index {
                protected_index + i
            } else {
                protected_index - i
            };
            let (bands, fit) = verified[index];
            if fit > leading_fit {
                upper.push(AmountStep {
                    amount: 100 + i as u8 * 20,
                    bands,
                    fit,
                });
                leading_fit = fit;
            }
        }
        if let Some(peak) = upper.last_mut() {
            peak.amount = 200;
        }
    }
    Ok(Some(MixerSolution {
        relationship: fit.harmony,
        rotation: fit.rotation,
        ideal_fit: target.ideal_fit,
        reference_fit: fit.score,
        current_fit,
        protected_fit: protected.1,
        reachable_fit: upper.last().map_or(protected.1, |peak| peak.fit),
        best_amount: if upper.is_empty() { 100 } else { 200 },
        current,
        protected: protected.0,
        upper,
    }))
}
