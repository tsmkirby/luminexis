use lx_core::ImageF32;
use lx_semantic::ControlId;
use lx_semantic::mixer::{self, Band};
use std::f32::consts::TAU;

const MID_GREY: f32 = 0.18;

// Native tone-equalizer EV is relative to 1.0 (CONTROLS.md calibration).
// Split deep blacks/blacks at -5.5 and highlights/whites at -1.5.
// Exposure covers middle grey between the shadow and highlight regions.
// Its upper boundary is halfway in EV from middle grey to the -2 EV band.
const BLACKS_EDGE: f32 = 0.022097087;
const SHADOWS_EDGE: f32 = 0.125;
const HIGHLIGHTS_EDGE: f32 = 0.21213204;
const WHITES_EDGE: f32 = 0.35355338;

/// The strip and photo probe share the same tone boundaries in scene EV.
pub const TONE_CONTROLS: [ControlId; 5] = [
    ControlId::Blacks, ControlId::Shadows, ControlId::Exposure, ControlId::Highlights, ControlId::Whites,
];

pub fn tone_position(y: f32) -> f32 {
    ev_position((y.max(0.0) / MID_GREY).log2())
}

/// The strip spans -8 EV .. +3.2 EV around middle grey.
const EV_MIN: f32 = -8.0;
const EV_MAX: f32 = 3.2;

/// The zone boundaries in EV relative to middle grey, from the native luminance edges above.
fn zone_knots() -> [f32; 6] {
    let ev = |y: f32| (y / MID_GREY).log2();
    [EV_MIN, ev(BLACKS_EDGE), ev(SHADOWS_EDGE), ev(HIGHLIGHTS_EDGE), ev(WHITES_EDGE), EV_MAX]
}

/// The strip position of an EV, on an **even-zone** axis (owner, 2026-12-15). As on the colour strip, each of the five
/// tone zones gets an equal fifth of the width. The EV is interpolated linearly inside its zone, so the narrow Exposure
/// and Highlights zones are stretched and the wide Blacks zone is compressed. The histogram, zone edges, hover marker
/// and probe all use this one mapping.
pub fn ev_position(ev: f32) -> f32 {
    let k = zone_knots();
    let ev = ev.clamp(EV_MIN, EV_MAX);
    for z in 0..5 {
        if ev <= k[z + 1] || z == 4 {
            let t = ((ev - k[z]) / (k[z + 1] - k[z])).clamp(0.0, 1.0);
            return (z as f32 + t) / 5.0;
        }
    }
    1.0
}

pub fn tone_edges() -> [f32; 6] {
    [0.0, 0.2, 0.4, 0.6, 0.8, 1.0]
}

#[cfg(test)]
mod even_zone_tests {
    use super::*;

    #[test]
    fn zone_edges_land_on_fifths_and_the_axis_is_monotonic() {
        let k = zone_knots();
        for (z, ev) in k.iter().enumerate() {
            assert!((ev_position(*ev) - z as f32 / 5.0).abs() < 1e-6, "edge {z}");
        }
        let mut last = -1.0;
        for i in 0..=1120 {
            let p = ev_position(EV_MIN + i as f32 * 0.01);
            assert!(p >= last);
            last = p;
        }
        // Every luminance classifies into the zone whose fifth contains its position.
        for y in [0.001f32, 0.05, 0.15, 0.18, 0.25, 0.6, 2.0] {
            let zone = TONE_CONTROLS.iter().position(|c| *c == tone_control(y)).unwrap();
            let p = tone_position(y);
            assert!(p >= zone as f32 / 5.0 - 1e-6 && p <= (zone + 1) as f32 / 5.0 + 1e-6, "y {y}");
        }
    }
}

pub fn luma(rgb: &[f32]) -> f32 {
    0.2627 * rgb[0] + 0.6780 * rgb[1] + 0.0593 * rgb[2]
}

pub fn tone_control(y: f32) -> ControlId {
    if y < BLACKS_EDGE {
        ControlId::Blacks
    } else if y < SHADOWS_EDGE {
        ControlId::Shadows
    } else if y < HIGHLIGHTS_EDGE {
        ControlId::Exposure
    } else if y < WHITES_EDGE {
        ControlId::Highlights
    } else {
        ControlId::Whites
    }
}

pub fn pixel(frame: &ImageF32, (x, y): (u32, u32)) -> &[f32] {
    let i = (y as usize * frame.w as usize + x as usize) * frame.channels as usize;
    &frame.data[i..i + 3]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    pub control: ControlId,
    pub ev: f32,
    pub hue: &'static str,
    pub high_clip: bool,
    pub low_clip: bool,
}

impl Probe {
    pub fn read(rgb: &[f32]) -> Self {
        let y = luma(rgb);
        Self {
            control: tone_control(y),
            ev: (y.max(0.0) / MID_GREY).log2(),
            hue: hue_band(rgb),
            high_clip: rgb.iter().any(|&c| c >= 1.0),
            low_clip: rgb.iter().any(|&c| c <= 0.0),
        }
    }
}

/// Map the Mixer's circular hue axis onto eight equal regions. Each pair of
/// consecutive native nodes owns one segment, including Magenta to Red.
pub(crate) struct HueAxis {
    centres: [f32; 9],
    red: f32,
    shift: f32,
}

impl HueAxis {
    pub fn new(shift: f32) -> Self {
        let red = mixer::node_hue(0, shift);
        let mut centres = std::array::from_fn(|i| {
            (mixer::node_hue(i % 8, shift) - red).rem_euclid(TAU)
        });
        centres[8] = TAU;
        Self { centres, red, shift }
    }

    pub fn position(&self, hue: f32, shift: f32) -> f32 {
        let red = if shift == self.shift { self.red } else { mixer::node_hue(0, shift) };
        let hue = (hue - red).rem_euclid(TAU);
        let i = (self.centres.partition_point(|&centre| centre <= hue) - 1).min(7);
        let fraction = (hue - self.centres[i]) / (self.centres[i + 1] - self.centres[i]);
        ((i as f32 + 0.5 + fraction) / 8.0).rem_euclid(1.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TouchSample {
    Pixel,
    #[default]
    Three,
    Five,
    Ten,
}

impl TouchSample {
    pub fn from_size(size: i32) -> Option<Self> {
        match size {
            1 => Some(Self::Pixel),
            3 => Some(Self::Three),
            5 => Some(Self::Five),
            10 => Some(Self::Ten),
            _ => None,
        }
    }

    pub fn size(self) -> i32 {
        match self {
            Self::Pixel => 1,
            Self::Three => 3,
            Self::Five => 5,
            Self::Ten => 10,
        }
    }

    pub(crate) fn suffix(self) -> String {
        let n = self.size();
        if n == 1 { " · Pixel".into() } else { format!(" · {n}×{n} avg") }
    }

    pub fn read(
        self, at: (u32, u32), size: (u32, u32), shift: f32,
        rgb_at: impl Fn((u32, u32)) -> [f32; 3],
    ) -> SampleReading {
        let rgb = rgb_at(at);
        let mut probe = Probe::read(&rgb);
        if self == Self::Pixel {
            let colour = mixer::has_colour(&rgb).then(|| {
                let hue = mixer::sample_ucs(&rgb).hue;
                SampleColour { hue, weights: mixer::edit_weights(mixer::band_weights(hue, shift)) }
            });
            return SampleReading { probe, colour };
        }

        let n = self.size();
        let start = -(n - 1) / 2;
        let mut y = 0.0;
        let mut votes = ColourVotes::default();
        for dy in start..start + n {
            for dx in start..start + n {
                let p = (at.0.saturating_add_signed(dx).min(size.0 - 1),
                         at.1.saturating_add_signed(dy).min(size.1 - 1));
                let rgb = rgb_at(p);
                y += luma(&rgb);
                let chroma = mixer::oklab_chroma(&rgb);
                if chroma > mixer::OKLAB_CHROMA_MIN {
                    votes.add(mixer::sample_ucs(&rgb).hue, chroma, shift);
                }
            }
        }
        let y = y / (n * n) as f32;
        probe.control = tone_control(y);
        probe.ev = (y.max(0.0) / MID_GREY).log2();
        let colour = votes.finish(n * n);
        probe.hue = colour.map_or("Neutral", |c| display_band(c.dominant()));
        SampleReading { probe, colour }
    }
}

#[derive(Clone, Copy)]
pub struct SampleReading {
    pub probe: Probe,
    pub colour: Option<SampleColour>,
}

#[derive(Clone, Copy)]
pub struct SampleColour {
    pub hue: f32,
    pub weights: [f64; 8],
}

impl SampleColour {
    pub fn dominant(self) -> Band {
        Band::ALL.into_iter().max_by(|a, b| {
            self.weights[*a as usize].total_cmp(&self.weights[*b as usize])
        }).unwrap()
    }

    pub(crate) fn mix(self) -> String {
        let total: f64 = self.weights.iter().sum();
        let mut bands = Band::ALL;
        bands.sort_by(|a, b| self.weights[*b as usize].total_cmp(&self.weights[*a as usize]));
        bands.into_iter().filter_map(|band| {
            let weight = self.weights[band as usize];
            (weight > 0.0).then(|| format!("{} {:.0}%", display_band(band), 100.0 * weight / total))
        }).collect::<Vec<_>>().join(" ")
    }
}

fn display_band(band: Band) -> &'static str {
    match band {
        Band::Cyan => "Aqua",
        Band::Lavender => "Purple",
        _ => band.label(),
    }
}

#[derive(Default)]
struct ColourVotes {
    count: i32,
    weights: [f64; 8],
    direction: [f32; 2],
}

impl ColourVotes {
    fn add(&mut self, hue: f32, chroma: f32, shift: f32) {
        let gate = f64::from(((chroma - mixer::OKLAB_CHROMA_MIN) / 0.12).min(1.0));
        let positive = mixer::band_weights(hue, shift).map(|w| w.max(0.0));
        let sum: f64 = positive.iter().sum();
        if sum > 0.0 {
            for (weight, vote) in self.weights.iter_mut().zip(positive) {
                *weight += gate * vote / sum;
            }
        }
        let (sin, cos) = hue.sin_cos();
        self.direction[0] += chroma * cos;
        self.direction[1] += chroma * sin;
        self.count += 1;
    }

    fn finish(self, total: i32) -> Option<SampleColour> {
        let sum: f64 = self.weights.iter().sum();
        if self.count * 10 < total * 3 || sum == 0.0 {
            return None;
        }
        let weights = self.weights.map(|w| if w >= 0.10 * sum { w } else { 0.0 });
        let kept: f64 = weights.iter().sum();
        Some(SampleColour {
            hue: self.direction[1].atan2(self.direction[0]),
            weights: weights.map(|w| w / kept),
        })
    }
}

fn hue_band(rgb: &[f32]) -> &'static str {
    let [r, g, b] = [rgb[0], rgb[1], rgb[2]];
    let high = r.max(g).max(b);
    let chroma = high - r.min(g).min(b);
    if high <= 0.0 || chroma < 0.05 * high {
        return "Neutral";
    }
    let sector = if high == r {
        (g - b) / chroma
    } else if high == g {
        (b - r) / chroma + 2.0
    } else {
        (r - g) / chroma + 4.0
    };
    let hue = (sector * 60.0).rem_euclid(360.0);
    match hue {
        h if !(15.0..330.0).contains(&h) => "Red",
        h if h < 45.0 => "Orange",
        h if h < 90.0 => "Yellow",
        h if h < 150.0 => "Green",
        h if h < 210.0 => "Aqua",
        h if h < 255.0 => "Blue",
        h if h < 285.0 => "Purple",
        _ => "Magenta",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_uses_linear_luminance_and_chroma_gated_band_ratios() {
        // Synthetic Rec.2020 colours near the Blue and Cyan/Aqua Mixer nodes.
        let (blue, aqua) = ([0.05, 0.35, 0.875], [0.175, 0.8, 0.9]);
        let read = |first, a, b| TouchSample::Five.read((2, 2), (5, 5), 0.0, |(x, y)| {
            if x + y * 5 < first { a } else { b }
        });
        // 18 + 7 is the nearest whole-pixel split to 70:30 on a 25 px grid.
        let colour = read(18, blue, aqua).colour.unwrap();
        assert!((colour.weights[Band::Blue as usize] - 0.72).abs() < 0.001);
        assert!((colour.weights[Band::Cyan as usize] - 0.28).abs() < 0.001);
        assert_eq!(colour.weights.iter().filter(|&&w| w > 0.0).count(), 2);
        let pruned = read(23, blue, aqua).colour.unwrap();
        assert_eq!(pruned.weights[Band::Blue as usize], 1.0);
        assert_eq!(pruned.weights[Band::Cyan as usize], 0.0);

        let patch = read(7, blue, [0.18; 3]);
        assert!(patch.colour.is_none());
        assert!(read(8, blue, [0.18; 3]).colour.is_some());
        let mean = (7.0 * luma(&blue) + 18.0 * luma(&[0.18; 3])) / 25.0;
        assert!((patch.probe.ev - (mean / MID_GREY).log2()).abs() < 1e-6);
    }

    #[test]
    fn pixel_mode_preserves_the_calibrated_response_and_three_is_default() {
        assert_eq!(TouchSample::default(), TouchSample::Three);
        for rgb in [[0.04, 0.13, 0.4], [0.18; 3]] {
            let reading = TouchSample::Pixel.read((2, 2), (5, 5), 0.0, |_| rgb);
            assert_eq!(reading.probe, Probe::read(&rgb));
            let old_weights = mixer::has_colour(&rgb).then(|| {
                mixer::edit_weights(mixer::band_weights(mixer::sample_ucs(&rgb).hue, 0.0))
            });
            assert_eq!(reading.colour.map(|c| c.weights), old_weights);
        }
    }

    #[test]
    fn hue_nodes_are_centred_in_equal_width_sections() {
        for shift in [0.0, -12.0, 17.0] {
            let axis = HueAxis::new(shift);
            for i in 0..8 {
                let p = axis.position(mixer::node_hue(i, shift), shift);
                assert!((p - (i as f32 + 0.5) / 8.0).abs() < 1e-6);
            }
            let seam = axis.position(mixer::midpoint_hue(7, shift), shift);
            assert!(seam.min(1.0 - seam) < 1e-6);
        }
    }
}
