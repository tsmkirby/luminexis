//! Chroma-weighted fitting on the standard 360-bin wheel.
use crate::{Analysis, ang_diff, colour::circular_mean_deg, wheel_name};
use serde::Deserialize;
use std::collections::BTreeMap;

pub type Wheel = [f64; 360];
pub const SECTOR_HALF: f64 = 15.0;
pub const COVERAGE_FLOOR: f64 = 0.05;
pub(crate) const CB_SCALE: f64 = 0.564;
pub(crate) const CR_SCALE: f64 = 0.713;
pub const DEV_SCALE: f64 = 45.0;
const SCORE_TIE: f64 = 1e-9;
const DEVIATION_TIE: f64 = 1e-9;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Harmony {
    Complementary,
    Analogous,
    SplitComplementary,
    Triadic,
    Tetradic,
    Square,
}

pub const ORDER: [Harmony; 6] = [
    Harmony::Complementary,
    Harmony::Analogous,
    Harmony::SplitComplementary,
    Harmony::Triadic,
    Harmony::Tetradic,
    Harmony::Square,
];

impl Harmony {
    pub fn name(self) -> &'static str {
        match self {
            Self::Complementary => "complementary",
            Self::Analogous => "analogous",
            Self::SplitComplementary => "split complementary",
            Self::Triadic => "triadic",
            Self::Tetradic => "tetradic",
            Self::Square => "square",
        }
    }

    fn offsets(self) -> &'static [f64] {
        match self {
            Self::Complementary => &[0., 180.],
            Self::Analogous => &[-30., 0., 30.],
            Self::SplitComplementary => &[0., 150., 210.],
            Self::Triadic => &[0., 120., 240.],
            Self::Tetradic => &[0., 60., 180., 240.],
            Self::Square => &[0., 90., 180., 270.],
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct HarmonyFit {
    pub harmony: Harmony,
    pub score: f64,
    pub rotation: f64,
    pub nodes: Vec<f64>,
    pub node_shares: Vec<f64>,
    pub outside_share: f64,
    pub mean_deviation: f64,
}

#[derive(Debug, Deserialize)]
pub struct HueCluster {
    pub wheel_hue: f64,
    pub start: usize,
    pub end: usize,
    pub share: f64,
    pub area: f64,
    pub mean_chroma: f64,
    pub name: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SkinMetrics {
    pub skin_share: f64,
    pub skin_angle_median: Option<f64>,
    pub skin_angle_iqr: Option<f64>,
    pub skin_sat_median: Option<f64>,
    pub skin_hue_start: Option<f64>,
    pub skin_hue_end: Option<f64>,
    pub skin_source: Option<String>,
    pub skin_faces: usize,
    pub skin_count: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SkinToneCheck {
    pub detected: bool,
    pub share: f64,
    pub hue_angle: Option<f64>,
    pub line_angle: f64,
    pub deviation: Option<f64>,
    pub saturation: Option<f64>,
    pub verdict: String,
    pub saturation_verdict: String,
    pub confidence: f64,
    pub hue_start: Option<f64>,
    pub hue_end: Option<f64>,
    pub source: String,
    pub faces: usize,
    pub pixels: usize,
}

#[derive(Debug, Deserialize)]
pub struct HarmonyAnalysis {
    pub chromatic_share: f64,
    pub clusters: Vec<HueCluster>,
    pub fits: Vec<HarmonyFit>,
    pub skin: Option<SkinToneCheck>,
    pub enough_colour: bool,
    pub as_shot_scores: BTreeMap<Harmony, f64>,
}

impl HarmonyAnalysis {
    pub fn best(&self) -> Option<&HarmonyFit> {
        self.fits.first().filter(|_| self.enough_colour)
    }

    pub fn fit(&self, harmony: Harmony) -> Option<&HarmonyFit> {
        self.fits.iter().find(|fit| fit.harmony == harmony)
    }
}

pub fn normalized_wheel(raw: &Wheel) -> Wheel {
    let total = raw.iter().sum::<f64>();
    if total > 0.0 && total.is_finite() {
        raw.map(|w| w / total)
    } else {
        [0.0; 360]
    }
}

fn nodes(harmony: Harmony, rotation: f64) -> Vec<f64> {
    harmony
        .offsets()
        .iter()
        .map(|&offset| (rotation + offset).rem_euclid(360.0))
        .collect()
}

pub fn sector_distance(harmony: Harmony, rotation: f64) -> (Wheel, [usize; 360], Vec<f64>) {
    let nodes = nodes(harmony, rotation);
    let mut dist = [0.0; 360];
    let mut nearest = [0; 360];
    for bin in 0..360 {
        let (d, i) = nearest_node(bin as f64, &nodes);
        dist[bin] = d;
        nearest[bin] = i;
    }
    (dist, nearest, nodes)
}

pub(crate) fn nearest_node(angle: f64, nodes: &[f64]) -> (f64, usize) {
    let (i, distance) = nodes
        .iter()
        .enumerate()
        .map(|(i, &node)| (i, ang_diff(angle, node).abs()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    ((distance - SECTOR_HALF).max(0.0), i)
}

pub(crate) fn score(mean_dev: f64, shares: &[f64], analogous: bool) -> f64 {
    let coverage = if analogous {
        f64::from(shares.iter().sum::<f64>() > 1e-9)
    } else {
        let mut covered = [0.0; 4];
        let covered = &mut covered[..shares.len()];
        for (value, &share) in covered.iter_mut().zip(shares) {
            *value = (share / COVERAGE_FLOOR).min(1.0);
        }
        covered.sort_by(f64::total_cmp);
        covered.iter().sum::<f64>() / covered.len() as f64
    };
    (100.0 * (1.0 - (mean_dev / DEV_SCALE).min(1.0)) * coverage).clamp(0.0, 100.0)
}

fn fit_geometry(
    weights: &Wheel,
    harmony: Harmony,
    rotation: f64,
    count: usize,
    geometry: impl Fn(usize) -> (f64, usize),
) -> HarmonyFit {
    let mut node_shares = [0.0; 4];
    let mut outside_share = 0.0;
    let mut mean_deviation = 0.0;
    for (bin, &weight) in weights.iter().enumerate() {
        let (distance, nearest) = geometry(bin);
        mean_deviation += weight * distance;
        if distance <= 1e-6 {
            node_shares[nearest] += weight;
        } else {
            outside_share += weight;
        }
    }
    let node_shares = &node_shares[..count];
    HarmonyFit {
        harmony,
        rotation,
        node_shares: node_shares.to_vec(),
        nodes: nodes(harmony, rotation),
        outside_share,
        mean_deviation,
        score: score(mean_deviation, node_shares, harmony == Harmony::Analogous),
    }
}

fn integer_fit(
    weights: &Wheel,
    harmony: Harmony,
    alpha: usize,
    lookup: &[(f64, usize); 360],
) -> HarmonyFit {
    fit_geometry(
        weights,
        harmony,
        alpha as f64,
        harmony.offsets().len(),
        |bin| lookup[(bin + 360 - alpha) % 360],
    )
}

fn lookup(harmony: Harmony) -> [(f64, usize); 360] {
    let nodes = nodes(harmony, 0.0);
    std::array::from_fn(|bin| nearest_node(bin as f64, &nodes))
}

pub fn fit_at(weights: &Wheel, harmony: Harmony, rotation: f64) -> HarmonyFit {
    let alpha = rotation.rem_euclid(360.0);
    let rounded = alpha.round_ties_even();
    if (alpha - rounded).abs() > 1e-6 {
        let (dist, nearest, nodes) = sector_distance(harmony, alpha);
        fit_geometry(weights, harmony, alpha, nodes.len(), |bin| {
            (dist[bin], nearest[bin])
        })
    } else {
        integer_fit(weights, harmony, rounded as usize % 360, &lookup(harmony))
    }
}

pub fn fit_relationships(weights: &Wheel) -> Vec<HarmonyFit> {
    let mut fits: Vec<_> = ORDER.into_iter().map(|harmony| fit_relationship(weights, harmony)).collect();
    fits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.harmony.cmp(&b.harmony)));
    fits
}

/// Refit one pinned relationship using the same tie-breaking as Auto.
pub fn fit_relationship(weights: &Wheel, harmony: Harmony) -> HarmonyFit {
    let lookup = lookup(harmony);
    let period = match harmony {
        Harmony::Complementary | Harmony::Tetradic => 180,
        Harmony::Triadic => 120,
        Harmony::Square => 90,
        _ => 360,
    };
    let occupied: Vec<_> = weights.iter().copied().enumerate().filter(|&(_, w)| w != 0.).collect();
    let doubled: [(f64, usize); 720] = std::array::from_fn(|i| lookup[i % 360]);
    let rotation = (0..period)
        .min_by_key(|&alpha| {
            let rotated = &doubled[360 - alpha..720 - alpha];
            let mut mean = 0.;
            let mut shares = [0.; 4];
            for &(bin, weight) in &occupied {
                let (dist, nearest) = rotated[bin];
                mean += weight * dist;
                if dist <= 1e-6 {
                    shares[nearest] += weight;
                }
            }
            let score = score(mean, &shares[..harmony.offsets().len()], harmony == Harmony::Analogous);
            (
                -(score / SCORE_TIE).round_ties_even() as i64,
                (mean / DEVIATION_TIE).round_ties_even() as i64,
                alpha,
            )
        })
        .unwrap();
    integer_fit(weights, harmony, rotation, &lookup)
}

pub(crate) fn smooth(weights: &Wheel) -> Wheel {
    // scipy.ndimage gaussian_filter1d(sigma=4, truncate=4, mode="wrap").
    const RADIUS: usize = 16;
    let mut kernel: [f64; 33] = std::array::from_fn(|i| {
        let x = i as f64 - RADIUS as f64;
        (-0.5 / 16.0 * x * x).exp()
    });
    let sum = kernel.iter().sum::<f64>();
    kernel.iter_mut().for_each(|weight| *weight /= sum);
    std::array::from_fn(|bin| {
        let mut value = weights[bin] * kernel[RADIUS];
        for i in 0..RADIUS {
            let d = RADIUS - i;
            value += kernel[i] * (weights[(bin + 360 - d) % 360] + weights[(bin + d) % 360]);
        }
        value
    })
}

fn arc(start: usize, end: usize, skip_start: bool) -> impl Iterator<Item = usize> {
    let len = (end + 360 - start) % 360;
    (usize::from(skip_start)..len).map(move |offset| (start + offset) % 360)
}

pub(crate) fn mean_hue(bins: &[usize], weights: &Wheel) -> Option<f64> {
    circular_mean_deg(bins.iter().map(|&bin| (bin as f64, weights[bin]))).0
}

fn clusters(
    weights: &Wheel,
    raw: &Wheel,
    count: Option<&Wheel>,
    chromatic: f64,
) -> Vec<HueCluster> {
    if weights.iter().sum::<f64>() <= 0.0 {
        return Vec::new();
    }
    let smooth = smooth(weights);
    let peaks: Vec<_> = (0..360)
        .filter(|&i| {
            smooth[i] >= smooth[(i + 359) % 360]
                && smooth[i] > smooth[(i + 1) % 360]
                && smooth[i] > 1e-12
        })
        .collect();
    let mut splits = Vec::new();
    for (&a, &b) in peaks.iter().zip(peaks.iter().cycle().skip(1)) {
        if let Some(valley) = arc(a, b, true).min_by(|&i, &j| smooth[i].total_cmp(&smooth[j])) {
            if smooth[valley] < 0.5 * smooth[a].min(smooth[b]) {
                splits.push(valley);
            }
        }
    }
    splits.sort_unstable();
    splits.dedup();
    let groups: Vec<Vec<usize>> = if splits.len() >= 2 {
        splits
            .iter()
            .zip(splits.iter().cycle().skip(1))
            .map(|(&a, &b)| arc(a, b, false).filter(|&i| weights[i] > 0.0).collect())
            .collect()
    } else {
        let mut occupied: Vec<_> = (0..360).filter(|&i| weights[i] > 0.0).collect();
        if splits.is_empty() && !occupied.is_empty() {
            let cut = occupied
                .iter()
                .zip(occupied.iter().skip(1).copied().chain([occupied[0] + 360]))
                .enumerate()
                .min_by_key(|&(_, (&a, b))| a as isize - b as isize)
                .unwrap()
                .0
                + 1;
            occupied.rotate_left(cut);
        }
        vec![occupied]
    };
    let positive: f64 = weights.iter().copied().filter(|&w| w > 0.0).sum();
    let assigned: f64 = groups.iter().flatten().map(|&i| weights[i]).sum();
    assert!(
        (positive - assigned).abs() <= 1e-6,
        "cluster arcs must conserve chromatic weight"
    );

    let mut out: Vec<_> = groups
        .into_iter()
        .filter_map(|bins| {
            let share = bins.iter().map(|&i| weights[i]).sum::<f64>();
            if share < 0.02 {
                return None;
            }
            let wheel_hue = mean_hue(&bins, weights).filter(|h| h.is_finite())?;
            let count = count.map_or(0.0, |count| bins.iter().map(|&i| count[i]).sum());
            Some(HueCluster {
                wheel_hue,
                start: bins[0],
                end: *bins.last().unwrap(),
                share,
                area: share * chromatic,
                mean_chroma: if count > 0.0 {
                    bins.iter().map(|&i| raw[i]).sum::<f64>() / count
                } else {
                    0.0
                },
                name: wheel_name(wheel_hue).into(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.share.total_cmp(&a.share));
    out
}

pub fn skin_check(metrics: &SkinMetrics) -> SkinToneCheck {
    let angle = 123.0_f64.to_radians();
    let cb = angle.cos() * (CB_SCALE / 0.492);
    let cr = angle.sin() * (CR_SCALE / 0.877);
    let line_angle = cr.atan2(cb).to_degrees().rem_euclid(360.0);
    let share = if metrics.skin_share.is_finite() {
        metrics.skin_share
    } else {
        0.0
    };
    let source = metrics.skin_source.as_deref().unwrap_or("colour");
    let people = source != "colour";
    let hue_angle = metrics
        .skin_angle_median
        .filter(|v| v.is_finite())
        .map(|v| v.rem_euclid(360.0));
    let deviation = hue_angle.map(|hue| (hue - line_angle + 180.0).rem_euclid(360.0) - 180.0);
    let verdict = match deviation.unwrap_or_default() {
        d if d < -12.0 => "too_red",
        d if d < -5.0 => "slightly_red",
        d if d > 12.0 => "too_yellow",
        d if d > 5.0 => "slightly_yellow",
        _ => "on_line",
    };
    let saturation = metrics.skin_sat_median.filter(|v| v.is_finite());
    let saturation_verdict = match saturation {
        Some(s) if s > 0.60 => "oversaturated",
        Some(s) if s < 0.15 => "undersaturated",
        _ => "ok",
    };
    let broad = metrics
        .skin_angle_iqr
        .is_some_and(|v| v.is_finite() && v > 25.0);
    let mut confidence = if people {
        (0.55 + 0.1 * (metrics.skin_count.max(1) as f64 / 50.0).log10()).clamp(0.55, 0.9)
    } else {
        (0.3 + 4.0 * share).clamp(0.3, 0.8)
    };
    if broad {
        confidence *= if people { 0.8 } else { 0.7 };
    }
    if !people && share > 0.40 {
        confidence *= 0.5;
    }
    SkinToneCheck {
        detected: hue_angle.is_some() && (people || share >= 0.01),
        share,
        hue_angle,
        line_angle,
        deviation,
        saturation,
        verdict: verdict.into(),
        saturation_verdict: saturation_verdict.into(),
        confidence,
        hue_start: metrics.skin_hue_start.filter(|v| v.is_finite()),
        hue_end: metrics.skin_hue_end.filter(|v| v.is_finite()),
        source: source.into(),
        faces: metrics.skin_faces,
        pixels: metrics.skin_count,
    }
}

pub fn analysis_from_arrays(
    weights: &Wheel,
    raw: &Wheel,
    count: Option<&Wheel>,
    chromatic_share: f64,
    skin_metrics: Option<&SkinMetrics>,
) -> HarmonyAnalysis {
    let total: f64 = raw.iter().sum();
    let fits = fit_relationships(weights);
    let as_shot_scores = fits.iter().map(|fit| (fit.harmony, fit.score)).collect();
    HarmonyAnalysis {
        chromatic_share,
        fits,
        as_shot_scores,
        clusters: clusters(weights, raw, count, chromatic_share),
        skin: skin_metrics.map(skin_check),
        enough_colour: chromatic_share >= 0.05 && total > 0.0 && total.is_finite(),
    }
}

pub fn analyze_harmony(analysis: &Analysis, skin_metrics: Option<&SkinMetrics>) -> HarmonyAnalysis {
    let raw = std::array::from_fn(|i| f64::from(analysis.wheel_hist[i]));
    let count = std::array::from_fn(|i| analysis.wheel_hist_count[i] as f64);
    analysis_from_arrays(
        &normalized_wheel(&raw),
        &raw,
        Some(&count),
        analysis.chromatic_fraction,
        skin_metrics,
    )
}

pub(crate) fn tonal_place(hue: f64) -> &'static str {
    if (90.0..300.0).contains(&hue.rem_euclid(360.0)) {
        "shadows"
    } else {
        "highlights"
    }
}

pub(crate) fn overlaps_skin_wheel(start: usize, end: usize) -> bool {
    start > end || start <= 50
}

/// Colour-based skin candidates measured on gamut-clipped encoded display RGB.
/// Thresholds and BT.601 vectorscope measurements follow ChromaScope's skin.py.
pub fn measure_skin(rgb: impl IntoIterator<Item = [f64; 3]>) -> SkinMetrics {
    measure_skin_where(rgb, |_, rgb| is_skin_candidate(rgb))
}

pub fn is_skin_candidate([r, g, b]: [f64; 3]) -> bool {
    let value = r.max(g).max(b);
    if !(0.20..=0.98).contains(&value) {
        return false;
    }
    let delta = value - r.min(g).min(b);
    let sat = delta / value;
    if !(0.10..=0.75).contains(&sat) {
        return false;
    }
    let hue = encoded_hue(r, g, b, value, delta);
    hue <= 50.0 || hue >= 345.0
}

fn encoded_hue(r: f64, g: f64, b: f64, value: f64, delta: f64) -> f64 {
    if delta == 0.0 {
        return 0.0;
    }
    let hue = if value == r {
        (g - b) / delta
    } else if value == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    (hue * 60.0).rem_euclid(360.0)
}

/// Measure the same candidate locations across two registered display frames.
pub fn measure_skin_where(
    rgb: impl IntoIterator<Item = [f64; 3]>,
    mut keep: impl FnMut(usize, [f64; 3]) -> bool,
) -> SkinMetrics {
    let mut n = 0;
    let mut start = f64::INFINITY;
    let mut end = f64::NEG_INFINITY;
    let mut angles = Vec::new();
    let mut saturations = Vec::new();
    for (index, rgb) in rgb.into_iter().enumerate() {
        n += 1;
        if !keep(index, rgb) {
            continue;
        }
        let [r, g, b] = rgb;
        let value = r.max(g).max(b);
        let delta = value - r.min(g).min(b);
        let sat = if value == 0.0 { 0.0 } else { delta / value };
        let hue = encoded_hue(r, g, b, value, delta);
        let shifted = (hue - 345.0).rem_euclid(360.0);
        start = start.min(shifted);
        end = end.max(shifted);
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        angles.push((CR_SCALE * (r - y)).atan2(CB_SCALE * (b - y)).to_degrees());
        saturations.push(sat);
    }
    if angles.is_empty() {
        return SkinMetrics::default();
    }
    let mut metrics = SkinMetrics {
        skin_share: angles.len() as f64 / f64::from(n),
        skin_hue_start: Some((start + 345.0).rem_euclid(360.0)),
        skin_hue_end: Some((end + 345.0).rem_euclid(360.0)),
        ..SkinMetrics::default()
    };
    if angles.len() >= 200 {
        let (mean, _) = circular_mean_deg(angles.iter().map(|&angle| (angle, 1.0)));
        let mean = mean.unwrap();
        for angle in &mut angles {
            *angle = (*angle - mean + 180.0).rem_euclid(360.0) - 180.0;
        }
        angles.sort_by(f64::total_cmp);
        saturations.sort_by(f64::total_cmp);
        metrics.skin_angle_median = Some((mean + percentile(&angles, 0.50)).rem_euclid(360.0));
        metrics.skin_angle_iqr = Some(percentile(&angles, 0.75) - percentile(&angles, 0.25));
        metrics.skin_sat_median = Some(percentile(&saturations, 0.50));
    }
    metrics
}

/// The two medians used when checking an already registered skin mask.
/// Like the full measurement, unwrap vector angles around their circular
/// mean before selecting the median.
pub(crate) fn skin_gate_medians(rgb: impl IntoIterator<Item = [f64; 3]>) -> (f64, f64) {
    let mut angles = Vec::new();
    let mut saturations = Vec::new();
    for [r, g, b] in rgb {
        let value = r.max(g).max(b);
        let delta = value - r.min(g).min(b);
        saturations.push(if value == 0. { 0. } else { delta / value });
        let y = 0.299 * r + 0.587 * g + 0.114 * b;
        angles.push((CR_SCALE * (r - y)).atan2(CB_SCALE * (b - y)).to_degrees());
    }
    let (mean, _) = circular_mean_deg(angles.iter().map(|&angle| (angle, 1.)));
    let mean = mean.unwrap();
    for angle in &mut angles {
        *angle = (*angle - mean + 180.).rem_euclid(360.) - 180.;
    }
    let median = |values: &mut [f64]| {
        let n = values.len();
        let (lower, high, _) = values.select_nth_unstable_by(n / 2, f64::total_cmp);
        if n % 2 == 1 {
            *high
        } else {
            let low = lower.iter().copied().max_by(f64::total_cmp).unwrap();
            low + (*high - low) * 0.5
        }
    };
    ((mean + median(&mut angles)).rem_euclid(360.), median(&mut saturations))
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    let index = (sorted.len() - 1) as f64 * q;
    let low = sorted[index.floor() as usize];
    low + (sorted[index.ceil() as usize] - low) * index.fract()
}
