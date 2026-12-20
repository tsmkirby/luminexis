//! Hue and chroma measurements of the caller's preview pixels.

use std::{error::Error, fmt, sync::LazyLock};

use serde::{Deserialize, Serialize};

use crate::colour::{
    Triple, anchor_srgb_to_oklab, chroma, circular_mean_deg, hue_deg, linear_rec2020_to_xyz,
    xyz_to_linear_srgb, xyz_to_oklab, y_to_lstar,
};
use crate::wheel::{oklab_to_wheel, probe_wheel, saturated_srgb};

pub const CHROMATIC_C: f32 = 0.03;
pub const CHANNELS: [&str; 8] = [
    "red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta",
];
const VS_RANGE: f32 = 0.32;

static CHANNEL_BOUNDARIES: LazyLock<[f64; 8]> = LazyLock::new(|| {
    let centres = [0., 30., 60., 120., 180., 240., 270., 300.].map(|wheel| {
        let [_, a, b] = anchor_srgb_to_oklab(saturated_srgb(wheel));
        f64::from(hue_deg(a, b))
    });
    std::array::from_fn(|i| {
        let next = if i == 7 { centres[0] + 360.0 } else { centres[i + 1] };
        ((centres[i] + next) / 2.0).rem_euclid(360.0)
    })
});

pub fn hue_channel_index(hue: f64) -> usize {
    let h = f64::from((hue as f32).rem_euclid(360.0));
    let edges = &*CHANNEL_BOUNDARIES;
    if h >= edges[7] {
        0
    } else {
        edges[..7].partition_point(|&edge| edge <= h || h.is_nan())
    }
}

pub fn hue_channel(hue: f64) -> &'static str {
    CHANNELS[hue_channel_index(hue)]
}

pub fn cast_direction(a: f64, b: f64) -> &'static str {
    if a.hypot(b) < 0.006 {
        return "neutral";
    }
    match (b.abs() >= 0.003, a.abs() >= 0.003, b > 0.0, a > 0.0) {
        (true, true, true, true) => "warm-magenta",
        (true, true, true, false) => "warm-green",
        (true, true, false, true) => "cool-magenta",
        (true, true, false, false) => "cool-green",
        (true, false, true, _) => "warm",
        (true, false, false, _) => "cool",
        (false, true, _, true) => "magenta",
        (false, true, _, false) => "green",
        _ => "neutral",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalysisError {
    pub pixel_index: usize,
}

impl fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "non-finite colour at preview pixel {}", self.pixel_index)
    }
}

impl Error for AnalysisError {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CloudPoint {
    /// Flat row-major index in the supplied preview.
    pub pixel_index: usize,
    pub wheel_hue: f64,
    pub chroma: f32,
    pub lightness: f32,
    /// Chroma weight used by the wheel histogram.
    pub weight: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelStats {
    pub fraction: f64,
    pub chroma_mean: f64,
    pub chroma_p90: f64,
    pub lightness_mean: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Tint {
    pub a: f64,
    pub b: f64,
    pub chroma: f64,
    pub hue: f64,
    pub fraction: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    /// 72 bins at 5 degrees of OKLab hue, weighted by chroma.
    pub hue_hist: Vec<f32>,
    /// 64 bins spanning OKLab chroma [0, 0.32), with overflow in bin 63.
    pub chroma_hist: Vec<u64>,
    /// 360 bins at 1 degree of standard-wheel hue, weighted by chroma.
    pub wheel_hist: Vec<f32>,
    pub wheel_hist_count: Vec<u64>,
    /// Normalized 360-bin histogram using the oracle's probe lookup.
    pub probe_weights: Vec<f64>,
    pub cloud: Vec<CloudPoint>,
    pub chroma_mean: f64,
    pub chroma_p50: f64,
    pub chroma_p90: f64,
    pub chromatic_fraction: f64,
    pub hue_mean_deg: Option<f64>,
    pub hue_concentration: f64,
    pub hue_channels: [ChannelStats; 8],
    /// Shadows, midtones, highlights in CIE L* order.
    pub tint: [Tint; 3],
    pub cast: Tint,
    /// Mean neutral (a, b) in shadows, midtones, and highlights.
    pub cast_by_band: [[f64; 2]; 3],
    pub out_of_srgb_fraction: f64,
}

/// Measure a row-major linear Rec.2020 RGB preview without clamping its channels.
pub fn analyse_rgb(pixels: &[Triple]) -> Result<Analysis, AnalysisError> {
    analyse_xyz(pixels.iter().copied().map(linear_rec2020_to_xyz))
}

/// Measure a row-major linear Rec.2020 RGBA preview. Alpha is ignored.
pub fn analyse_rgba(pixels: &[[f32; 4]]) -> Result<Analysis, AnalysisError> {
    analyse_xyz(pixels.iter().map(|&[r, g, b, _]| linear_rec2020_to_xyz([r, g, b])))
}

/// The same wheel histogram as `analyse_xyz`, without the display instruments.
pub fn wheel_histogram(pixels: impl IntoIterator<Item = Triple>) -> Result<[f32; 360], AnalysisError> {
    let mut weights = [0.0_f64; 360];
    for (pixel_index, xyz) in pixels.into_iter().enumerate() {
        let [l, a, b] = xyz_to_oklab(xyz);
        let c = chroma(a, b);
        if ![l, a, b, c].into_iter().all(f32::is_finite) {
            return Err(AnalysisError { pixel_index });
        }
        if c >= CHROMATIC_C {
            let (_, bin) = wheel_position(hue_deg(a, b));
            weights[bin] += f64::from(c);
        }
    }
    Ok(weights.map(|v| v as f32))
}

fn wheel_position(hue: f32) -> (f64, usize) {
    let wheel = oklab_to_wheel(f64::from(hue));
    (wheel, wheel as usize % 360)
}

#[derive(Default)]
struct TintSum {
    count: usize,
    a: f64,
    b: f64,
}

impl TintSum {
    fn push(&mut self, a: f32, b: f32) {
        self.count += 1;
        self.a += f64::from(a);
        self.b += f64::from(b);
    }

    fn ab(&self) -> [f64; 2] {
        let n = self.count.max(1) as f64;
        [(self.a / n) as f32 as f64, (self.b / n) as f32 as f64]
    }

    fn finish(&self, total: f64) -> Tint {
        let [a, b] = self.ab();
        Tint {
            a, b, chroma: a.hypot(b), hue: b.atan2(a).to_degrees().rem_euclid(360.0),
            fraction: self.count as f64 / total,
        }
    }
}

fn percentile(sorted: &[f32], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = p * (sorted.len() - 1) as f64;
    let lo = index as usize;
    let a = f64::from(sorted[lo]);
    let b = f64::from(sorted[(lo + 1).min(sorted.len() - 1)]);
    a + (b - a) * index.fract()
}

/// Measures a stream of linear D65 XYZ pixels, useful when the caller already has XYZ.
pub fn analyse_xyz(pixels: impl IntoIterator<Item = Triple>) -> Result<Analysis, AnalysisError> {
    let mut count = 0;
    let mut hue_hist = [0.0_f64; 72];
    let mut chroma_hist = vec![0; 64];
    let mut wheel_hist = [0.0_f64; 360];
    let mut wheel_hist_count = vec![0; 360];
    let mut probe_weights = vec![0.0; 360];
    let mut cloud = Vec::new();
    let mut chromas = Vec::new();
    let mut hue_samples = Vec::new();
    let mut channel_chromas: [Vec<f32>; 8] = Default::default();
    let mut channel_lightness = [0.0_f64; 8];
    let mut tints: [TintSum; 3] = Default::default();
    let mut cast_by_band: [TintSum; 3] = Default::default();
    let mut cast = TintSum::default();
    let mut outside = 0;

    for (pixel_index, xyz) in pixels.into_iter().enumerate() {
        let [l, a, b] = xyz_to_oklab(xyz);
        let c = chroma(a, b);
        let lstar = y_to_lstar(xyz[1]);
        let srgb = xyz_to_linear_srgb(xyz);
        if ![l, a, b, c, lstar].into_iter().chain(srgb).all(f32::is_finite) {
            return Err(AnalysisError { pixel_index });
        }
        count += 1;
        chromas.push(c);
        chroma_hist[((c / VS_RANGE * 64.0) as usize).min(63)] += 1;
        outside += usize::from(srgb.iter().any(|v| !(-0.001..=1.001).contains(v)));

        let band = if lstar < 35.0 { 0 } else if lstar <= 70.0 { 1 } else { 2 };
        tints[band].push(a, b);
        if c < 0.04 && l > 0.15 && l < 0.95 {
            cast.push(a, b);
            cast_by_band[band].push(a, b);
        }
        if c >= CHROMATIC_C {
            let hue = hue_deg(a, b);
            let (wheel, bin) = wheel_position(hue);
            let weight = f64::from(c);
            hue_hist[((hue / 5.0) as usize).min(71)] += weight;
            wheel_hist[bin] += weight;
            wheel_hist_count[bin] += 1;
            probe_weights[probe_wheel(hue) as usize % 360] += weight;
            cloud.push(CloudPoint { pixel_index, wheel_hue: wheel, chroma: c, lightness: l, weight: c });
            hue_samples.push((f64::from(hue), weight));
            let channel = hue_channel_index(f64::from(hue));
            channel_chromas[channel].push(c);
            channel_lightness[channel] += f64::from(l);
        }
    }

    let weight_sum: f64 = probe_weights.iter().sum();
    if weight_sum > 0.0 {
        probe_weights.iter_mut().for_each(|w| *w /= weight_sum);
    }
    chromas.sort_unstable_by(f32::total_cmp);
    let total = count.max(1) as f64;
    let chroma_mean = (chromas.iter().copied().map(f64::from).sum::<f64>() / total) as f32 as f64;
    let (hue_mean_deg, hue_concentration) = circular_mean_deg(hue_samples);
    let hue_channels = std::array::from_fn(|i| {
        let c = &mut channel_chromas[i];
        c.sort_unstable_by(f32::total_cmp);
        let n = c.len().max(1) as f64;
        ChannelStats {
            fraction: c.len() as f64 / total,
            chroma_mean: (c.iter().copied().map(f64::from).sum::<f64>() / n) as f32 as f64,
            chroma_p90: percentile(c, 0.9),
            lightness_mean: (channel_lightness[i] / n) as f32 as f64,
        }
    });
    Ok(Analysis {
        hue_hist: hue_hist.iter().map(|&v| v as f32).collect(),
        chroma_hist, wheel_hist: wheel_hist.iter().map(|&v| v as f32).collect(),
        wheel_hist_count, probe_weights,
        chroma_mean, chroma_p50: percentile(&chromas, 0.5), chroma_p90: percentile(&chromas, 0.9),
        chromatic_fraction: cloud.len() as f64 / total, cloud, hue_mean_deg, hue_concentration,
        hue_channels, tint: tints.map(|band| band.finish(total)), cast: cast.finish(total),
        cast_by_band: cast_by_band.map(|band| band.ab()), out_of_srgb_fraction: outside as f64 / total,
    })
}
