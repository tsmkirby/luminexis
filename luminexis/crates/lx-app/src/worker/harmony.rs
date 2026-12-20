use super::*;
use crate::instruments::{
    HarmonyMeasurement, display_xyz, encoded_rgb, measure_harmony, sampled_pixels, wheel_image,
};
use lx_chroma::advice::{Category, Evidence, Recommendation, harmony_recommendations};
use lx_chroma::colour::{D65, lab_to_lch, xyz_to_cielab, xyz_to_oklab};
use lx_chroma::harmony::{Harmony, is_skin_candidate, measure_skin_where, skin_check};
use lx_semantic::GradeRange;
use lx_semantic::mixer::{self, MixerChannel, MixerId};
use std::path::Path;

/// HarmonyFit scores are percentages.
pub const MIN_HARMONY_GAIN: f64 = 0.5;
const MAX_NEUTRAL_DELTA_E: f32 = 2.0;
const RAMP_FIT: FitBounds = (256, 64);

#[derive(Clone, Copy, Debug)]
enum BandProfile {
    Uniform,
    Single(usize),
    Blended(usize),
}

impl BandProfile {
    fn amount(self, band: usize, amount: f64) -> Option<f64> {
        match self {
            Self::Single(active) if active != band => None,
            Self::Blended(active) if active != band => Some(0.25 + amount * 0.5),
            _ => Some(amount),
        }
    }
}

pub(super) fn write_ramp(path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|error| error.to_string())?;
    let mut png = png::Encoder::new(file, RAMP_FIT.0, RAMP_FIT.1);
    png.set_color(png::ColorType::Rgb);
    let bytes: Vec<u8> = (0..RAMP_FIT.1)
        .flat_map(|_| (0..=255).flat_map(|g| [g; 3]))
        .collect();
    png.write_header()
        .and_then(|mut writer| writer.write_image_data(&bytes))
        .map_err(|error| error.to_string())
}

pub(super) struct GreyRamp {
    id: ImageId,
    applier: Applier,
    defaults: SemanticState,
}

impl GreyRamp {
    pub(super) fn load(engine: &Engine, config: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(config).map_err(|error| error.to_string())?;
        let path = config.join("harmony-grey-ramp.png");
        write_ramp(&path)?;
        let id = engine.load(path).map_err(|error| error.to_string())?;
        let (applier, defaults) = Applier::prepare(engine, id)?;
        Ok(Self {
            id,
            applier,
            defaults,
        })
    }

    pub(super) fn render(
        &mut self,
        engine: &Engine,
        lut: &EncodeLut,
        photo: &SemanticState,
    ) -> Result<SharedPixelBuffer<Rgba8Pixel>, String> {
        let mut state = self.defaults.clone();
        state.set_character(photo.character());
        for range in GradeRange::ALL {
            state.set_grade(range, photo.grade(range));
        }
        state.set_live_grade(photo.live_grade());
        for id in mixer::IDS {
            state.set_mixer(id, photo.mixer(id));
        }
        self.applier.apply(engine, self.id, &state)?;
        Ok(encode_frame(&super::hybrid::render_graded(engine, self.id, &state, RAMP_FIT)?, lut).pixels)
    }
}

fn lab(pixel: Rgba8Pixel) -> [f32; 3] {
    xyz_to_cielab(display_xyz(pixel), D65)
}

fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

pub(super) fn preserves_ramp(
    baseline: &SharedPixelBuffer<Rgba8Pixel>,
    trial: &SharedPixelBuffer<Rgba8Pixel>,
) -> bool {
    baseline.as_slice().len() == trial.as_slice().len()
        && baseline
            .as_slice()
            .iter()
            .zip(trial.as_slice())
            .all(|(&a, &b)| delta_e(lab(a), lab(b)) <= MAX_NEUTRAL_DELTA_E)
}

pub struct HarmonySearch {
    pub rev: u64,
    pub relationship: Harmony,
    pub baseline: SemanticState,
    pub measurement: HarmonyMeasurement,
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
}

pub struct VerifiedHarmony {
    pub target: SemanticState,
    pub action: String,
    pub before: f64,
    pub after: f64,
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub wheel: SharedPixelBuffer<Rgba8Pixel>,
}

struct Protection {
    neutrals: Vec<(usize, [f32; 3])>,
    skin_mask: Vec<bool>,
    skin: lx_chroma::harmony::SkinToneCheck,
}

impl Protection {
    fn new(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> Self {
        let mut neutrals = Vec::new();
        let mut skin_mask = Vec::new();
        for (index, pixel) in sampled_pixels(pixels).enumerate() {
            let xyz = display_xyz(pixel);
            if lab_to_lch(xyz_to_oklab(xyz))[1] < 0.03 {
                neutrals.push((index, xyz_to_cielab(xyz, D65)));
            }
            skin_mask.push(is_skin_candidate(encoded_rgb(pixel)));
        }
        let skin = skin_check(&measure_skin_where(
            sampled_pixels(pixels).map(encoded_rgb),
            |i, _| skin_mask[i],
        ));
        Self {
            neutrals,
            skin_mask,
            skin,
        }
    }

    fn accepts(&self, pixels: &SharedPixelBuffer<Rgba8Pixel>, trace: bool) -> bool {
        let samples: Vec<_> = sampled_pixels(pixels).collect();
        if samples.len() != self.skin_mask.len() {
            return false;
        }
        if let Some((i, change)) = self.neutrals.iter().find_map(|&(i, baseline)| {
            let change = delta_e(lab(samples[i]), baseline);
            (change > MAX_NEUTRAL_DELTA_E).then_some((i, change))
        }) {
            if trace {
                eprintln!("    neutral sample {i} ΔE {change:.3}");
            }
            return false;
        }
        if !self.skin.detected {
            return true;
        }
        let trial = skin_check(&measure_skin_where(
            samples.into_iter().map(encoded_rgb),
            |i, _| self.skin_mask[i],
        ));
        if trace {
            eprintln!(
                "    skin {:?} -> {:?}, {} -> {}",
                self.skin.deviation,
                trial.deviation,
                self.skin.saturation_verdict,
                trial.saturation_verdict
            );
        }
        let hue_severity = |s: &str| match s {
            "on_line" => 0,
            "slightly_red" | "slightly_yellow" => 1,
            _ => 2,
        };
        trial.detected
            && hue_severity(&trial.verdict) <= hue_severity(&self.skin.verdict)
            && trial.deviation.unwrap().abs() <= self.skin.deviation.unwrap().abs()
            && (trial.saturation_verdict == self.skin.saturation_verdict
                || trial.saturation_verdict == "ok")
    }
}

pub(super) fn search(
    request: &HarmonySearch,
    current: impl Fn() -> bool,
    mut render: impl FnMut(&SemanticState) -> Result<Frame, String>,
    mut preserves_neutrals: impl FnMut(&SemanticState) -> Result<bool, String>,
) -> Result<Option<VerifiedHarmony>, String> {
    let state = &request.baseline;
    let Some(fit) = request.measurement.report.fit(request.relationship) else {
        return Ok(None);
    };
    let mut recs =
        harmony_recommendations(&request.measurement.raw, &request.measurement.report, fit);
    recs.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then(b.confidence.total_cmp(&a.confidence))
    });
    let trace = std::env::var_os("LX_HARMONY_TRACE").is_some();
    if trace {
        eprintln!(
            "harmony {:?}: {:.3} with {} ranked actions",
            request.relationship,
            fit.score,
            recs.len()
        );
    }
    let protection = Protection::new(&request.pixels);
    for rec in recs {
        let bands = match rec.category {
            Category::HueShift | Category::Saturation => {
                mixer::bands_covering_wheel_range(rec.hue_range, state.hue_shift()).collect()
            }
            _ => Vec::new(),
        };
        let mut best: Option<VerifiedHarmony> = None;
        let mut best_amount = 0.5;
        let mut best_profile = BandProfile::Uniform;
        let mut seen = Vec::new();
        let mut probe =
            |amount, profile, best: &mut Option<VerifiedHarmony>| -> Result<bool, String> {
                if !current() {
                    return Ok(false);
                }
                let target = target_state(state, &rec, amount, &bands, profile);
                if crate::controller::same_edit(&target, state)
                    || seen
                        .iter()
                        .any(|old| crate::controller::same_edit(old, &target))
                {
                    return Ok(false);
                }
                seen.push(target.clone());
                let frame = render(&target)?;
                if request.pixels.width() != frame.pixels.width()
                    || request.pixels.height() != frame.pixels.height()
                {
                    return Ok(false);
                }
                let Some(measured) = measure_harmony(&frame.pixels) else {
                    return Ok(false);
                };
                let Some(after) = measured
                    .report
                    .fit(request.relationship)
                    .map(|fit| fit.score)
                else {
                    return Ok(false);
                };
                let protected = protection.accepts(&frame.pixels, trace);
                if trace {
                    eprintln!(
                        "  {} {amount:.2} {profile:?}: {after:.3} (photo protection {})",
                        rec.id, protected
                    );
                }
                if after <= best.as_ref().map_or(fit.score, |best| best.after)
                    || !current()
                    || !protected
                    || !accent_in_range(&rec, request, &frame.pixels)
                    || !preserves_neutrals(&target)?
                {
                    return Ok(false);
                }
                *best = Some(VerifiedHarmony {
                    target,
                    action: rec.action.clone(),
                    before: fit.score,
                    after,
                    wheel: wheel_image(&frame.pixels, &measured.cloud),
                    pixels: frame.pixels,
                });
                Ok(true)
            };
        // Uniform edits and one-band profiles cover the overlapping native nodes.
        // Refine the amount locally around the best viable profile.
        let profiles = std::iter::once(BandProfile::Uniform).chain(
            (0..bands.len())
                .filter(|_| bands.len() > 1)
                .flat_map(|band| [BandProfile::Single(band), BandProfile::Blended(band)]),
        );
        for profile in profiles {
            for amount in [0.5, 0.0, 1.0] {
                if probe(amount, profile, &mut best)? {
                    best_amount = amount;
                    best_profile = profile;
                }
            }
        }
        let center = best_amount;
        for amount in [center - 0.25, center + 0.25] {
            if (0.0..=1.0).contains(&amount) {
                probe(amount, best_profile, &mut best)?;
            }
        }
        if !current() {
            return Ok(None);
        }
        if best
            .as_ref()
            .is_some_and(|b| b.after - b.before >= MIN_HARMONY_GAIN)
        {
            return Ok(best);
        }
    }
    Ok(None)
}

fn accent_in_range(
    rec: &Recommendation,
    request: &HarmonySearch,
    candidate: &SharedPixelBuffer<Rgba8Pixel>,
) -> bool {
    let (Category::Accent, Evidence::Missing { node, .. }) = (rec.category, &rec.evidence) else {
        return true;
    };
    let before: Vec<_> = sampled_pixels(&request.pixels).collect();
    let after: Vec<_> = sampled_pixels(candidate).collect();
    let saturation = |p| {
        let [r, g, b] = encoded_rgb(p);
        let value = r.max(g).max(b);
        if value == 0.0 {
            0.0
        } else {
            (value - r.min(g).min(b)) / value
        }
    };
    let mut total = 0.0;
    let mut changed = 0.0;
    for point in request.measurement.cloud.iter() {
        if lx_chroma::ang_diff(point.wheel_hue, *node).abs() <= 15.0 {
            total += saturation(before[point.pixel_index]);
            changed += saturation(after[point.pixel_index]);
        }
    }
    total > 0.0 && (1.10..=1.25).contains(&(changed / total))
}

fn target_state(
    state: &SemanticState,
    rec: &Recommendation,
    amount: f64,
    bands: &[mixer::Band],
    profile: BandProfile,
) -> SemanticState {
    let mut target = state.clone();
    match (rec.category, &rec.evidence) {
        (
            Category::HueShift,
            Evidence::Outside {
                shift_lo: Some(lo),
                shift_hi: Some(hi),
                ..
            },
        ) => {
            let shift = state.hue_shift();
            for (i, &band) in bands.iter().enumerate() {
                let Some(amount) = profile.amount(i, amount) else {
                    continue;
                };
                let delta = f64::from(*lo) + amount * f64::from(*hi - *lo);
                let id = MixerId::new(band, MixerChannel::Hue);
                let native_delta =
                    mixer::wheel_hue_delta(band, shift, state.mixer_native(id), delta);
                target.set_mixer(id, state.mixer(id) + native_delta / mixer::spec(id).gain);
            }
        }
        (Category::Saturation, Evidence::Outside { .. }) => {
            for (i, &band) in bands.iter().enumerate() {
                let Some(amount) = profile.amount(i, amount) else {
                    continue;
                };
                let id = MixerId::new(band, MixerChannel::Sat);
                let native_delta =
                    mixer::relative_saturation_delta(state.mixer_native(id), -0.30 - 0.30 * amount);
                target.set_mixer(id, state.mixer(id) + native_delta / mixer::spec(id).gain);
            }
        }
        (Category::Accent | Category::TonalTint, Evidence::Missing { node, .. }) => {
            apply_tint(&mut target, rec, *node, amount);
        }
        _ => {}
    }
    target
}

fn vector(hue: f64, radius: f64) -> (f64, f64) {
    let (y, x) = hue.to_radians().sin_cos();
    (radius * x, radius * y)
}

fn apply_tint(target: &mut SemanticState, rec: &Recommendation, node: f64, amount: f64) {
    let (radius, factors) = match (rec.category, rec.region.as_str()) {
        (Category::TonalTint, "highlights") => (0.05 + 0.10 * amount, [0.0, 0.5, 1.0]),
        (Category::TonalTint, _) => (0.05 + 0.10 * amount, [1.0, 0.5, 0.0]),
        _ => (0.05 + 0.10 * amount, [0.65, 1.0, 0.8]),
    };
    let (x, y) = vector(node, radius);
    for (range, factor) in GradeRange::ALL.into_iter().zip(factors) {
        if factor == 0.0 {
            continue;
        }
        let mut grade = lx_semantic::wheel_map::single::wheel_position(range, target.grade(range));
        let (base_x, base_y) = vector(grade.hue, grade.chroma);
        let (x, y) = (base_x + x * factor, base_y + y * factor);
        grade.chroma = x.hypot(y).min(1.0);
        if grade.chroma > 0.0 {
            grade.hue = y.atan2(x).to_degrees().rem_euclid(360.0);
        }
        target.set_grade(range, lx_semantic::wheel_map::single::native_position(range, grade));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(r: u8, g: u8, b: u8) -> SharedPixelBuffer<Rgba8Pixel> {
        let mut pixels = SharedPixelBuffer::new(16, 16);
        pixels.make_mut_slice().fill(Rgba8Pixel { r, g, b, a: 255 });
        pixels
    }

    #[test]
    fn grey_ramp_gate_checks_lightness_and_chroma() {
        let baseline = patch(128, 128, 128);
        assert!(preserves_ramp(&baseline, &patch(129, 129, 129)));
        assert!(!preserves_ramp(&baseline, &patch(150, 150, 150)));
        assert!(!preserves_ramp(&baseline, &patch(144, 111, 128)));
    }

    #[test]
    fn skin_protection_retains_candidates_when_the_edit_moves_them_outside_the_mask() {
        let baseline = patch(176, 121, 90);
        let protection = Protection::new(&baseline);
        assert!(protection.skin.detected);
        assert!(protection.accepts(&baseline, false));
        let trial = patch(176, 60, 120);
        assert!(!is_skin_candidate(encoded_rgb(trial.as_slice()[0])));
        assert!(!protection.accepts(&trial, false));
    }
}
