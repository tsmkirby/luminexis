//! One Auto for Light and Color: Exposure, Contrast, Highlights, Shadows,
//! Whites, Blacks, Vibrance and Saturation, from a small render of the cropped
//! photo through our own pipeline.
//!
//! The idea of a restrained, deterministic Auto that leaves white balance alone
//! follows GreyCard's Light Auto (`greycard-edit/src/auto.rs`, GPL-3.0-or-later).
//! GreyCard aims through its own display curve, so none of its slider numbers
//! are used here. Every candidate is measured on a real render of our pipeline.

use lx_core::ImageF32;
use lx_semantic::{ControlId, SemanticState, spec};

/// Long edge of the analysis render. Independent of window size and zoom.
pub const ANALYSIS_EDGE: u32 = 320;
/// Rec.2020 luminance, the working space of the Develop render.
const LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];

const AUTO_IDS: [ControlId; 8] = [
    ControlId::Exposure,
    ControlId::Contrast,
    ControlId::Highlights,
    ControlId::Shadows,
    ControlId::Whites,
    ControlId::Blacks,
    ControlId::Vibrance,
    ControlId::Saturation,
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub middle: f32,
    pub p005: f32,
    pub p03: f32,
    pub p10: f32,
    pub p25: f32,
    pub p50: f32,
    pub p90: f32,
    pub p97: f32,
    pub p995: f32,
    pub clipped: f32,
    pub highlight_clip: f32,
    pub black_clip: f32,
    pub gamut: f32,
    pub dark: f32,
    pub light: f32,
    pub chroma: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightAuto {
    pub exposure: f64,
    pub contrast: f64,
    pub highlights: f64,
    pub shadows: f64,
    pub whites: f64,
    pub blacks: f64,
    pub vibrance: f64,
    pub saturation: f64,
}

impl LightAuto {
    pub fn get(self, id: ControlId) -> f64 {
        match id {
            ControlId::Exposure => self.exposure,
            ControlId::Contrast => self.contrast,
            ControlId::Highlights => self.highlights,
            ControlId::Shadows => self.shadows,
            ControlId::Whites => self.whites,
            ControlId::Blacks => self.blacks,
            ControlId::Vibrance => self.vibrance,
            ControlId::Saturation => self.saturation,
            _ => spec(id).neutral,
        }
    }

    pub fn apply(self, state: &mut SemanticState) {
        for id in AUTO_IDS {
            self.apply_one(state, id);
        }
    }

    pub fn apply_one(self, state: &mut SemanticState, id: ControlId) {
        if AUTO_IDS.contains(&id) {
            if id == ControlId::Exposure && state.get(id) != self.exposure {
                state.reset(id);
            }
            state.set(id, self.get(id));
        }
    }
}

pub fn is_auto_control(id: ControlId) -> bool {
    AUTO_IDS.contains(&id)
}

/// The eight Auto sliders at their loaded neutrals. White balance, crop,
/// profiles, the tone mapper and every other control stay as they are.
pub fn neutral_edit(state: &SemanticState) -> SemanticState {
    let mut next = state.clone();
    for id in AUTO_IDS {
        next.reset(id);
    }
    next
}

pub fn measure(image: &ImageF32) -> Stats {
    let n = (image.w as usize).saturating_mul(image.h as usize);
    if n == 0 || image.channels < 3 {
        return Stats::default();
    }
    let ch = image.channels as usize;
    let mut luma = Vec::with_capacity(n);
    let mut chroma_sum = 0.0f64;
    let mut gamut = 0u32;
    let (mut dark, mut light) = (0., 0.);
    let mut highlight_clip = 0u32;
    let mut black_clip = 0u32;

    for i in 0..n {
        let p = &image.data[i * ch..];
        let y = (LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2]).max(0.0);
        luma.push(y);
        let mx = p[0].max(p[1]).max(p[2]);
        let mn = p[0].min(p[1]).min(p[2]);
        // Relative chroma is invariant to exposure. Ignore colour in zero signal.
        if mx > 0.0 {
            chroma_sum += f64::from((mx - mn.max(0.0)) / mx);
        }
        if mn >= 1.0 {
            highlight_clip += 1;
        } else if mx <= 0.0 {
            black_clip += 1;
        } else if mn < 0.0 || mx > 1.0 {
            gamut += 1;
        }
        dark += f64::from(1.0 - ease(0.01, 0.08, y));
        light += f64::from(ease(0.45, 0.85, y));
    }
    luma.sort_unstable_by(f32::total_cmp);
    let q = |t: f32| percentile(&luma, t);
    let mid = &luma[n / 10..n - n / 10];
    let sum: f64 = mid.iter().map(|y| f64::from(y.max(1e-8).ln())).sum();
    let trimmed = (sum / mid.len() as f64).exp() as f32;
    Stats {
        middle: trimmed,
        p005: q(0.005),
        p03: q(0.03),
        p10: q(0.10),
        p25: q(0.25),
        p50: q(0.50),
        p90: q(0.90),
        p97: q(0.97),
        p995: q(0.995),
        dark: (dark / n as f64) as f32,
        light: (light / n as f64) as f32,
        gamut: gamut as f32 / n as f32,
        clipped: (highlight_clip + black_clip) as f32 / n as f32,
        highlight_clip: highlight_clip as f32 / n as f32,
        black_clip: black_clip as f32 / n as f32,
        chroma: (chroma_sum / n as f64) as f32,
    }
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let x = q.clamp(0.0, 1.0) * (sorted.len() - 1) as f32;
    let i = x.floor() as usize;
    let f = x - i as f32;
    if i + 1 < sorted.len() {
        sorted[i] * (1.0 - f) + sorted[i + 1] * f
    } else {
        sorted[i]
    }
}

fn snap(id: ControlId, value: f64) -> f64 {
    let s = spec(id);
    let step = s.step.max(1e-6);
    let v = (value / step).round() * step;
    let v = if v == 0.0 { 0.0 } else { v };
    v.clamp(s.min, s.max)
}

fn with_auto(base: &SemanticState, auto: LightAuto) -> SemanticState {
    let mut state = base.clone();
    auto.apply(&mut state);
    state
}

fn stops(from: f32, to: f32) -> f32 {
    (to.max(1e-6) / from.max(1e-6)).log2()
}

fn snap_all(auto: &mut LightAuto) {
    auto.exposure = snap(ControlId::Exposure, auto.exposure);
    auto.contrast = snap(ControlId::Contrast, auto.contrast);
    auto.highlights = snap(ControlId::Highlights, auto.highlights);
    auto.shadows = snap(ControlId::Shadows, auto.shadows);
    auto.whites = snap(ControlId::Whites, auto.whites);
    auto.blacks = snap(ControlId::Blacks, auto.blacks);
    auto.vibrance = snap(ControlId::Vibrance, auto.vibrance);
    auto.saturation = snap(ControlId::Saturation, auto.saturation);
}

fn ease(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Only move part way to the nearest edge. Small bright sources in a dark
// scene and broad areas of light both reduce the available lift.
fn guess(s: Stats) -> LightAuto {
    let night = ease(0.32, 0.8, s.dark) * ease(0.5, 0.9, s.p995);
    let room = (1. - ease(0.35, 0.88, s.p90)) * (1. - ease(0.02, 0.24, s.light));
    let lift = stops(s.middle, 0.15).max(0.)
        * 0.62
        * room
        * (1. - 0.9 * night)
        * ease(0., 0.012, s.middle);
    // Light scenes stay light. Only a picture pressed against white comes down.
    let pressed = ease(0.95, 0.99, s.p995).max(ease(0.0, 0.03, s.highlight_clip));
    let cut = stops(0.32, s.middle).max(0.) * (0.04 + 0.56 * pressed);
    LightAuto {
        exposure: (lift - cut).clamp(-2., 2.).into(),
        ..Default::default()
    }
}

fn colour_from(s: Stats) -> (f32, f32) {
    let signal = ease(0.01, 0.09, s.chroma);
    (
        16. * signal * (1. - ease(0.15, 0.55, s.chroma)),
        2. * signal * (1. - ease(0.07, 0.16, s.chroma)),
    )
}

// Fraction of a measured probe. Ridge damping attenuates weak responses
// continuously and gives zero for an unreachable endpoint.
fn fraction(wanted: f32, response: f32, floor: f32) -> f64 {
    (wanted * response / (response * response + floor * floor))
        .clamp(0., 1.)
        .into()
}

/// Fixed sequence of measured corrections. Each accepted edit is a safe
/// fallback. Backtrack only the control that just increased clipping.
pub fn solve(
    state: &SemanticState,
    mut render: impl FnMut(&SemanticState) -> Result<ImageF32, String>,
    cancelled: impl Fn() -> bool,
) -> Result<LightAuto, String> {
    let base = neutral_edit(state);
    let mut sample = |a| -> Result<Stats, String> {
        if cancelled() {
            return Err("Auto cancelled".into());
        }
        Ok(measure(&render(&with_auto(&base, a))?))
    };
    let mut a = LightAuto::default();
    let start = sample(a)?;
    let mut s = start;
    // A single scalar changes per trial, so clipping cannot cause unrelated
    // sliders to drift. Quantize before measuring, including the last trial.
    macro_rules! try_control {
        ($field:ident, $value:expr) => {{
            let mut next = a;
            next.$field = $value;
            for _ in 0..3 {
                snap_all(&mut next);
                if next == a {
                    break;
                }
                let m = sample(next)?;
                if m.clipped <= start.clipped + 0.001
                    && m.black_clip <= start.black_clip + 0.001
                    && m.highlight_clip <= start.highlight_clip + 0.001
                {
                    a = next;
                    s = m;
                    break;
                }
                next.$field = (next.$field + a.$field) * 0.5;
            }
        }};
    }
    try_control!(exposure, guess(start).exposure);
    // Correct for the actual slope of the selected curve, without pursuing
    // the band edge again or amplifying a weak response.
    if a.exposure != 0. {
        let actual = stops(start.middle, s.middle);
        let desired = guess(start).exposure as f32;
        let correction = fraction(desired, actual, 0.04);
        if actual.abs() > desired.abs() {
            try_control!(exposure, a.exposure * (0.5 + 0.5 * correction));
        }
    }

    // Lift only a real bright tail. Leave fog, dusk and pictures without
    // whites alone. Ease down a shoulder that already crowds the ceiling.
    let white = 0.055
        * ease(0.44, 0.72, s.p995)
        * (1. - ease(0.71, 0.91, s.p995))
        * ease(0.12, 0.4, s.p995 - s.p50)
        * ease(0.025, 0.12, s.middle)
        - 0.045 * ease(0.93, 1., s.p995);
    if white.abs() > 0.0001 {
        let probe = if white > 0. { 36. } else { -28. };
        let p = sample(LightAuto { whites: probe, ..a })?;
        try_control!(whites, probe * fraction(white, p.p995 - s.p995, 0.035));
    }
    // A raised floor merits a little depth. Lift a blocked shadow only
    // when it occupies more than a few isolated pixels.
    let black = -0.006 * ease(0.009, 0.035, s.p005) * (1. - ease(0.06, 0.16, s.p005))
        + 0.002 * (1. - ease(0.001, 0.006, s.p03)) * ease(0.01, 0.09, s.middle);
    if black.abs() > 0.00001 {
        let probe = if black > 0. { 20. } else { -28. };
        let p = sample(LightAuto { blacks: probe, ..a })?;
        try_control!(blacks, probe * fraction(black, p.p005 - s.p005, 0.0012));
    }
    try_control!(highlights, f64::from(-40. * ease(0.45, 1., s.p97)));
    try_control!(
        shadows,
        f64::from(
            38. * (1. - ease(0.004, 0.07, s.p10))
                * ease(0.006, 0.07, s.middle)
                * (1. - ease(0.55, 0.95, s.dark))
        )
    );
    let spread = stops(s.p10, s.p90);
    try_control!(
        contrast,
        f64::from(
            7. * (1. - ease(1., 2.8, spread)) - 6. * ease(5., 8., spread) * ease(0.3, 0.75, s.p90)
        )
    );
    let (v, sat) = colour_from(s);
    try_control!(vibrance, f64::from(v));
    try_control!(saturation, f64::from(sat));
    debug_assert!(s.clipped <= start.clipped + 0.001);
    Ok(a)
}

/// Fit bounds that keep the long edge at [`ANALYSIS_EDGE`].
pub fn analysis_fit(width: u32, height: u32) -> (u32, u32) {
    let long = width.max(height).max(1);
    if long <= ANALYSIS_EDGE {
        return (width.max(1), height.max(1));
    }
    let scale = ANALYSIS_EDGE as f32 / long as f32;
    (
        ((width as f32) * scale).round().max(1.0) as u32,
        ((height as f32) * scale).round().max(1.0) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(y: f32, chroma: f32, w: u32, h: u32) -> ImageF32 {
        let mut data = vec![0.0; (w * h * 4) as usize];
        for i in 0..(w * h) as usize {
            data[i * 4] = (y + chroma).clamp(0.0, 1.2);
            data[i * 4 + 1] = y;
            data[i * 4 + 2] = (y - chroma * 0.4).clamp(0.0, 1.2);
            data[i * 4 + 3] = 1.0;
        }
        ImageF32 {
            w,
            h,
            channels: 4,
            data,
        }
    }

    fn ramp() -> ImageF32 {
        let (w, h) = (64, 48);
        let mut data = vec![0.0; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let t = (x + y * w) as f32 / (w * h - 1) as f32;
                let v = 0.02 + t * 0.7;
                let i = ((y * w + x) * 4) as usize;
                data[i] = v;
                data[i + 1] = v * 0.95;
                data[i + 2] = v * 0.9;
                data[i + 3] = 1.0;
            }
        }
        ImageF32 {
            w,
            h,
            channels: 4,
            data,
        }
    }

    #[test]
    fn measure_is_deterministic() {
        let a = measure(&ramp());
        let b = measure(&ramp());
        assert_eq!(a, b);
        assert!(a.p005 < a.p50 && a.p50 < a.p995);
    }

    #[test]
    fn a_well_exposed_middle_hardly_moves() {
        let s = measure(&flat(0.18, 0.04, 32, 24));
        let g = guess(s);
        assert!(g.exposure.abs() < 0.15, "{g:?} {s:?}");
    }

    #[test]
    fn a_dark_frame_is_lifted_within_two_stops() {
        let s = measure(&flat(0.04, 0.02, 32, 24));
        let g = guess(s);
        assert!(g.exposure > 0.4 && g.exposure <= 2.0, "{g:?}");
    }

    #[test]
    fn a_night_frame_stays_dark() {
        let mut img = flat(0.02, 0.01, 40, 30);
        for i in 0..40 {
            img.data[i * 4] = 0.95;
            img.data[i * 4 + 1] = 0.9;
            img.data[i * 4 + 2] = 0.7;
        }
        let s = measure(&img);
        let g = guess(s);
        assert!(g.exposure <= 0.4, "{g:?} {s:?}");
    }

    #[test]
    fn pale_pictures_get_vibrance_colourful_ones_do_not() {
        let pale = colour_from(measure(&flat(0.2, 0.02, 16, 16)));
        let rich = colour_from(measure(&flat(0.2, 0.25, 16, 16)));
        assert!(pale.0 > 0.0);
        assert_eq!(rich, (0.0, 0.0));
        assert!(pale.1 <= 3.0);
    }

    #[test]
    fn solve_is_idempotent_on_a_synthetic_renderer() {
        let state = SemanticState::default();
        let render = |st: &SemanticState| {
            let ev = st.get(ControlId::Exposure) as f32;
            Ok(flat(0.05 * 2f32.powf(ev), 0.03, 24, 16))
        };
        let a = solve(&state, render, || false).unwrap();
        let mut once = state.clone();
        a.apply(&mut once);
        let b = solve(&once, render, || false).unwrap();
        assert_eq!(a, b);
        assert_eq!(once.get(ControlId::Temp), state.get(ControlId::Temp));
    }

    #[test]
    fn earlier_auto_sliders_do_not_change_the_answer() {
        let mut dirty = SemanticState::default();
        dirty.set(ControlId::Exposure, 1.25);
        dirty.set(ControlId::Contrast, 40.0);
        dirty.set(ControlId::Vibrance, -20.0);
        let render = |st: &SemanticState| {
            let ev = st.get(ControlId::Exposure) as f32;
            Ok(flat(0.07 * 2f32.powf(ev), 0.03, 24, 16))
        };
        let clean = solve(&SemanticState::default(), render, || false).unwrap();
        let from_dirty = solve(&dirty, render, || false).unwrap();
        assert_eq!(clean, from_dirty);
    }

    #[test]
    fn single_slider_equals_the_full_solve() {
        let auto = LightAuto {
            exposure: 0.35,
            contrast: 8.0,
            highlights: -12.0,
            shadows: 10.0,
            whites: -4.0,
            blacks: -6.0,
            vibrance: 8.0,
            saturation: 0.0,
        };
        let mut full = SemanticState::default();
        auto.apply(&mut full);
        for id in AUTO_IDS {
            let mut one = SemanticState::default();
            auto.apply_one(&mut one, id);
            assert_eq!(one.get(id), full.get(id));
            assert_eq!(one.get(ControlId::Temp), 0.0);
        }
    }

    #[test]
    fn nearby_pictures_give_nearby_settings() {
        let scaled = |scale: f32| {
            solve(
                &SemanticState::default(),
                |st| {
                    let mut img = ramp();
                    let gain = scale * 2f32.powf(st.get(ControlId::Exposure) as f32);
                    for p in img.data.chunks_exact_mut(4) {
                        for c in &mut p[..3] {
                            *c *= gain;
                        }
                    }
                    Ok(img)
                },
                || false,
            )
            .unwrap()
        };
        for level in [0.15, 0.5, 0.6, 1., 1.3] {
            let (a, b) = (scaled(level), scaled(level * 1.02));
            for id in AUTO_IDS {
                assert!(
                    (a.get(id) - b.get(id)).abs() <= 2. * spec(id).step + 1e-9,
                    "{id:?} {a:?} {b:?}"
                );
            }
            assert_eq!((a.blacks, a.whites), (0., 0.), "inert probes");
        }
    }

    #[test]
    fn colour_is_relative_and_gamut_is_not_clipping() {
        let a = measure(&flat(0.2, 0.1, 8, 8));
        let b = measure(&flat(0.4, 0.2, 8, 8));
        assert_eq!(a.chroma, b.chroma);
        let mut img = ramp();
        for pixel in img.data.chunks_exact_mut(4) {
            pixel[..3].copy_from_slice(&[1.1, 0.2, -0.1]);
        }
        let s = measure(&img);
        assert_eq!((s.clipped, s.gamut), (0., 1.));
        assert_eq!(measure(&flat(0., 0., 8, 8)).black_clip, 1.);
        assert_eq!(measure(&flat(1., 0., 8, 8)).highlight_clip, 1.);
    }

    #[test]
    fn analysis_fit_keeps_the_long_edge() {
        assert_eq!(analysis_fit(6000, 4000), (320, 213));
        assert_eq!(analysis_fit(200, 100), (200, 100));
    }
}
