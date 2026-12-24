use super::*;
use crate::instruments::{
    HarmonyMeasurement, display_xyz, sampled_pixels, wheel_image,
};
#[cfg(test)]
use lx_chroma::advice::{Category, Evidence, Recommendation, harmony_recommendations};
#[cfg(test)]
use lx_chroma::colour::{D65, lab_to_lch, xyz_to_cielab, xyz_to_oklab};
use lx_chroma::harmony::{
    Harmony, fit_relationship, normalized_wheel,
};
#[cfg(test)]
use lx_chroma::harmony::{is_skin_candidate, measure_skin_where, skin_check};
use lx_semantic::GradeRange;
#[cfg(test)]
use lx_semantic::mixer::{MixerChannel, MixerId};
use lx_semantic::mixer;
#[cfg(test)]
use lx_dtbridge::{Engine, ImageId};
#[cfg(test)]
use std::path::Path;

#[cfg(test)]
use crate::instruments::encoded_rgb;

/// HarmonyFit scores are percentages.
pub const MIN_HARMONY_GAIN: f64 = 0.5;
#[cfg(test)]
const MAX_NEUTRAL_DELTA_E: f32 = 2.0;
#[cfg(test)]
const RAMP_FIT: FitBounds = (256, 64);

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
enum BandProfile {
    Uniform,
    Single(usize),
    Blended(usize),
}

#[cfg(test)]
impl BandProfile {
    fn amount(self, band: usize, amount: f64) -> Option<f64> {
        match self {
            Self::Single(active) if active != band => None,
            Self::Blended(active) if active != band => Some(0.25 + amount * 0.5),
            _ => Some(amount),
        }
    }
}

#[cfg(test)]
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

#[cfg(test)]
pub(super) struct GreyRamp {
    id: ImageId,
    applier: Applier,
    defaults: SemanticState,
}

#[cfg(test)]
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
        Ok(encode_frame(
            &super::hybrid::render_graded(engine, self.id, &state, RAMP_FIT)?,
            lut,
        )
        .pixels)
    }
}

#[cfg(test)]
fn lab(pixel: Rgba8Pixel) -> [f32; 3] {
    xyz_to_cielab(display_xyz(pixel), D65)
}

#[cfg(test)]
fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

#[cfg(test)]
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
    pub verify_baseline: bool,
}

pub struct AmountRequest {
    pub rev: u64,
    pub amount: i32,
    pub baseline: SemanticState,
    pub target: SemanticState,
    pub relationship: Harmony,
    pub before: f64,
    pub(crate) skin: Option<Arc<lx_chroma::solve::Screen>>,
}

impl AmountRequest {
    pub(super) fn measure(&self, frame: Frame) -> Result<VerifiedHarmony, String> {
        measure_preview(self.relationship, self.before, self.target.clone(), frame.pixels)
    }
}

fn measure_preview(
    relationship: Harmony,
    before: f64,
    target: SemanticState,
    pixels: SharedPixelBuffer<Rgba8Pixel>,
) -> Result<VerifiedHarmony, String> {
        let measured =
            lx_chroma::analysis::analyse_xyz(sampled_pixels(&pixels).map(display_xyz))
                .map_err(|_| "Cannot measure this Amount")?;
        let raw = std::array::from_fn(|i| f64::from(measured.wheel_hist[i]));
        let after = fit_relationship(&normalized_wheel(&raw), relationship).score;
        Ok(VerifiedHarmony {
            target,
            before,
            after,
            action: String::new(),
            wheel: wheel_image(&pixels, &measured.cloud),
            pixels,
            solved: None,
            previews: Default::default(),
            skin: None,
        })
}

/// Scale the displacement in the wheel plane, including across hue zero.
pub(crate) fn scaled_target(
    base: &SemanticState,
    verified: &SemanticState,
    amount: i32,
) -> SemanticState {
    if amount == 100 {
        return verified.clone();
    }
    let mut target = base.clone();
    if amount == 0 {
        return target;
    }
    let t = f64::from(amount) / 100.;
    for range in GradeRange::ALL {
        let mut a = base.live_wheel_request(range);
        let b = verified.live_wheel_request(range);
        if a.hue == b.hue && a.chroma == b.chroma {
            continue;
        }
        let (x, y) = vector(a.hue, a.chroma);
        let (u, v) = vector(b.hue, b.chroma);
        let (x, y) = (x + t * (u - x), y + t * (v - y));
        a.chroma = x.hypot(y).min(1.);
        if a.chroma > 0. {
            a.hue = y.atan2(x).to_degrees().rem_euclid(360.);
        }
        target.set_live_wheel_grade(range, a);
    }
    for id in mixer::IDS {
        let delta = verified.mixer(id) - base.mixer(id);
        if delta != 0. {
            target.set_mixer(id, base.mixer(id) + t * delta);
        }
    }
    target
}

pub struct VerifiedHarmony {
    pub target: SemanticState,
    pub action: String,
    pub before: f64,
    pub after: f64,
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    pub wheel: SharedPixelBuffer<Rgba8Pixel>,
    pub(super) solved: Option<Arc<lx_chroma::solve::ScoredAmount>>,
    previews: std::collections::BTreeMap<i32, VerifiedHarmony>,
    pub(crate) skin: Option<Arc<lx_chroma::solve::Screen>>,
}

impl VerifiedHarmony {
    pub(crate) fn solved_amount(&self) -> Option<&lx_chroma::solve::ScoredAmount> {
        self.solved.as_deref()
    }

    pub(crate) fn at_amount(&self, base: &SemanticState, amount: i32) -> SemanticState {
        self.solved_amount().map_or_else(
            || scaled_target(base, &self.target, amount),
            |solution| state_with_grade(base, solution.grade(amount)),
        )
    }

    pub(crate) fn amount_preview(&self, amount: i32) -> Option<&Self> {
        self.previews.get(&amount)
    }

    pub(crate) fn describe_move(&self, base: &SemanticState) -> String {
        describe_grade_move(grade_from(base), grade_from(&self.target))
    }
}

fn describe_grade_move(base: lx_chroma::solve::Grade, target: lx_chroma::solve::Grade) -> String {
    const HUES: [&str; 12] = [
        "red", "orange", "yellow", "chartreuse", "green", "teal",
        "cyan", "azure", "blue", "violet", "magenta", "rose",
    ];
    let mut tints = Vec::new();
    let mut adjustments = Vec::new();
    for (i, zone) in ["shadows", "midtones", "highlights"].into_iter().enumerate() {
        let [x, y] = target.offsets[i];
        let [u, v] = base.offsets[i];
        let (dx, dy) = (x - u, y - v);
        // Use the distance moved on the wheel, in units of its full radius.
        // Omit moves below half a point on the 0–100 scale.
        let distance = dx.hypot(dy) / lx_chroma::solve::MAX_OFFSET;
        let strength = if distance < 0.005 {
            continue;
        } else if distance < 0.20 {
            "gently"
        } else if distance < 0.50 {
            "moderately"
        } else {
            "strongly"
        };
        let sector = (dy.atan2(dx).to_degrees().rem_euclid(360.) / 30.).round() as usize;
        let hue = HUES[sector % HUES.len()];
        tints.push(format!("the {zone} {strength} toward {hue}"));
    }
    if target.balance > base.balance {
        adjustments.push("shift the balance toward highlights");
    } else if target.balance < base.balance {
        adjustments.push("shift the balance toward shadows");
    }
    if target.blending > base.blending {
        adjustments.push("blend the tones more smoothly");
    } else if target.blending < base.blending {
        adjustments.push("blend the tones less for clearer separation");
    }

    let tint = match tints.as_slice() {
        [] => String::new(),
        [one] => format!("Tint {one}."),
        [one, two] => format!("Tint {one} and {two}."),
        [one, two, three] => format!("Tint {one}, {two}, and {three}."),
        _ => unreachable!("there are three grading zones"),
    };
    let mut crossover = adjustments.join(" and ");
    if let Some(first) = crossover.get_mut(..1) {
        first.make_ascii_uppercase();
        crossover.push('.');
    }
    match (tint.is_empty(), crossover.is_empty()) {
        (true, true) => "No grading change at this Amount.".into(),
        (true, false) => crossover,
        (false, true) => tint,
        (false, false) => format!("{tint} {crossover}"),
    }
}

#[cfg(test)]
mod move_description_tests {
    use super::{describe_grade_move, vector};
    use lx_chroma::solve::{Grade, MAX_OFFSET};

    #[test]
    fn covers_the_wheel_and_names_the_displacement_from_the_current_grade() {
        let mut base = Grade::default();
        base.offsets[0] = [0.04 * MAX_OFFSET, 0.];
        for (i, hue) in [
            "red", "orange", "yellow", "chartreuse", "green", "teal",
            "cyan", "azure", "blue", "violet", "magenta", "rose", "red",
        ].into_iter().enumerate() {
            let (x, y) = vector((i as f64 * 30.).min(359.), 0.08 * MAX_OFFSET);
            let mut target = base;
            target.offsets[0] = [base.offsets[0][0] + x, y];
            assert_eq!(
                describe_grade_move(base, target),
                format!("Tint the shadows gently toward {hue}."),
            );
        }

        let mut target = base;
        target.offsets[0] = [0., 0.];
        assert_eq!(describe_grade_move(base, target), "Tint the shadows gently toward cyan.");
    }

    #[test]
    fn describes_each_zone_strength_and_crossover_direction_in_two_sentences() {
        let base = Grade::default();
        let (x, y) = vector(150., 0.30 * MAX_OFFSET);
        let mut target = Grade {
            offsets: [
                [0.08 * MAX_OFFSET, 0.],
                [x, y],
                [-0.65 * MAX_OFFSET, 0.],
            ],
            blending: 60.,
            balance: 12.,
        };
        assert_eq!(
            describe_grade_move(base, target),
            "Tint the shadows gently toward red, the midtones moderately toward teal, and the highlights strongly toward cyan. Shift the balance toward highlights and blend the tones more smoothly.",
        );
        target.offsets = base.offsets;
        target.blending = 30.;
        target.balance = -10.;
        assert_eq!(
            describe_grade_move(base, target),
            "Shift the balance toward shadows and blend the tones less for clearer separation.",
        );
        assert_eq!(describe_grade_move(base, base), "No grading change at this Amount.");
    }
}

fn grade_from(state: &SemanticState) -> lx_chroma::solve::Grade {
    let native = state.live_grade();
    let [blending, balance] = native.crossovers.controls().map(f64::from);
    lx_chroma::solve::Grade {
        offsets: native.handles.map(|handle| {
            let (x, y) = vector(
                f64::from(handle.hue),
                f64::from(handle.radius) * lx_chroma::solve::MAX_OFFSET,
            );
            [x, y]
        }),
        blending,
        balance,
    }
}

fn native_grade(base: &SemanticState, grade: lx_chroma::solve::Grade) -> lx_grade::GradeV1 {
    let mut result = base.live_grade();
    if grade == grade_from(base) {
        return result;
    }
    for (handle, [x, y]) in result.handles.iter_mut().zip(grade.offsets) {
        handle.radius = (x.hypot(y) / lx_chroma::solve::MAX_OFFSET).min(1.) as f32;
        if handle.radius > 0. {
            handle.hue = y.atan2(x).to_degrees().rem_euclid(360.) as f32;
        }
    }
    result.crossovers = lx_grade::Crossovers::from_controls(grade.blending as f32, grade.balance as f32);
    result
}

fn state_with_grade(base: &SemanticState, grade: lx_chroma::solve::Grade) -> SemanticState {
    let mut target = base.clone();
    target.set_live_grade(native_grade(base, grade));
    target
}

pub(super) fn solve(
    request: &HarmonySearch,
    source: &ImageF32,
    gpu: Option<&lx_pipe::gpu::AnalysisGpu>,
    lut: &EncodeLut,
    current: impl Fn() -> bool,
    mut render: impl FnMut(&SemanticState) -> Result<Frame, String>,
) -> Result<Option<VerifiedHarmony>, String> {
    use lx_chroma::solve::{Sample, Screen, Solver};
    if !request.measurement.report.enough_colour {
        return Ok(None);
    }
    let baseline_fit = request.measurement.report.fit(request.relationship).ok_or("Missing Fit score")?.score;
    if baseline_fit + MIN_HARMONY_GAIN > 100.0 {
        return Ok(None);
    }
    if source.channels != 4 || (source.w, source.h) != (request.pixels.width(), request.pixels.height()) {
        return Err("Advice checkpoint does not match Fit".into());
    }
    let input: &[[f32; 4]] = source.data.as_chunks::<4>().0;
    let displayed: Vec<_> = request.pixels.as_slice().iter().map(|p| [p.r, p.g, p.b]).collect();
    let width = source.w as usize;
    let height = source.h as usize;
    let span = (input.len() / 8192).max(1);
    let fit_samples: Vec<_> = input.iter().step_by(span).copied().collect();
    let state = &request.baseline;
    let luminance = state.live_grade().handles.map(|h| h.luminance);
    let samples = fit_samples.iter().map(|&[r, g, b, _]| Sample::from_rec2020([r, g, b], luminance))
        .collect::<Option<Vec<_>>>().ok_or("Invalid Fit colour sample")?;
    let make_screen = || Screen::skin_only(&displayed, width, height).ok_or("Invalid Fit skin screen");
    let screen = Arc::new(make_screen()?);
    let solver = Solver::with_skin_screen(&samples, grade_from(state), input, &displayed, (*screen).clone())
        .map_err(|e| e.to_string())?;
    let checkpoint = gpu.map(|gpu| gpu.fit_samples(&fit_samples)).transpose().map_err(|e| e.to_string())?;
    let mut verified = None;
    let mut solution = solver.solve_scored(
        request.relationship,
        |grades, verify| -> Result<Vec<f64>, String> {
            if !current() {
                return Err("Superseded advice".into());
            }
            let mut distinct = Vec::new();
            let indices: Vec<_> = grades.iter().map(|&grade| {
                let native = native_grade(state, grade);
                distinct.iter().position(|&item| item == native).unwrap_or_else(|| {
                    distinct.push(native);
                    distinct.len() - 1
                })
            }).collect();
            let expand = |scores: Vec<f64>| indices.iter().map(|&i| scores[i]).collect();
            if let (Some(gpu), Some(checkpoint)) = (gpu, &checkpoint) {
                if verify {
                    let pixels = gpu.encoded_grades(checkpoint, &distinct).map_err(|e| e.to_string())?;
                    let mut scores = vec![Ok(0.); pixels.len()];
                    lx_par::par_bands_mut(&mut scores, 1, 1, |start, band| {
                        for (slot, row) in band.iter_mut().zip(&pixels[start..]) {
                            *slot = fit_pixels(row.iter().map(|p| [p[0], p[1], p[2]]), request.relationship);
                        }
                    });
                    return scores.into_iter().collect::<Result<Vec<_>, _>>().map(expand);
                }
                return gpu.measure_grade_fits(checkpoint, &distinct, request.relationship)
                    .map(expand)
                    .map_err(|e| e.to_string());
            }
            // The software canvas uses the same Fit sampling lattice.
            let mut linear = vec![0.; fit_samples.len() * 4];
            let mut bytes = vec![0; linear.len()];
            let input = fit_samples.as_flattened();
            distinct.iter().map(|grade| {
                lx_grade::process(input, &mut linear, grade);
                crate::display::encode_pixels(&linear, 4, lut, &mut bytes);
                fit_pixels(bytes.chunks_exact(4).map(|p| [p[0], p[1], p[2]]), request.relationship)
            }).collect::<Result<Vec<_>, _>>().map(expand)
        },
        |grade| {
            if !current() {
                return Err("Superseded advice".into());
            }
            let target = state_with_grade(state, grade);
            let frame = render(&target)?;
            let pixels = frame.pixels.as_slice();
            if !screen.accepts_skin(pixels.len(), |i| {
                let p = pixels[i];
                [p.r, p.g, p.b]
            }) {
                return Ok(false);
            }
            let proposal = verify_amount(request, target, frame, baseline_fit)?;
            if proposal.after < baseline_fit {
                return Ok(false);
            }
            verified = Some(proposal);
            Ok(true)
        },
    )?;
    let protected_target = state_with_grade(state, solution.grade(100));
    if !current() {
        return Ok(None);
    }
    let mut verified = match verified {
        Some(verified) => verified,
        None => VerifiedHarmony {
            target: protected_target,
            action: String::new(),
            before: baseline_fit,
            after: baseline_fit,
            pixels: request.pixels.clone(),
            wheel: wheel_image(&request.pixels, &request.measurement.cloud),
            solved: None,
            previews: Default::default(),
            skin: None,
        },
    };
    let baseline = VerifiedHarmony {
        target: state.clone(),
        action: String::new(),
        before: baseline_fit,
        after: baseline_fit,
        pixels: request.pixels.clone(),
        wheel: wheel_image(&request.pixels, &request.measurement.cloud),
        solved: None,
        previews: Default::default(),
        skin: None,
    };
    let mut previews = std::collections::BTreeMap::from([(0, baseline)]);
    let targets = [25, 50, 75, 125, 150, 175, 200]
        .map(|amount| (amount, state_with_grade(state, solution.grade(amount))));
    let mut missing = Vec::new();
    for (_, target) in &targets {
        let grade = target.live_grade();
        if grade != verified.target.live_grade() && grade != state.live_grade() && !missing.contains(&grade) {
            missing.push(grade);
        }
    }
    // Sharpened Fit pixels are replayed by the canvas pipeline. The CPU
    // checkpoint is sufficient for the search, but its rounding can change
    // encoded bytes, so use the exact canvas render for cached previews.
    let mut gpu_previews = match gpu.filter(|_| !missing.is_empty() && state.sharpening().amount == 0.0) {
        Some(gpu) => {
            let checkpoint = gpu.fit_image(source).map_err(|e| e.to_string())?;
            let encoded = gpu.encoded_grades(&checkpoint, &missing).map_err(|e| e.to_string())?;
            missing.into_iter().zip(encoded).collect::<Vec<_>>()
        }
        None => Vec::new(),
    };
    let mut confirmed = std::collections::BTreeMap::new();
    for (amount, target) in targets {
        if !current() {
            return Ok(None);
        }
        let cached = std::iter::once(&verified).chain(previews.values())
            .chain(confirmed.values().filter(|_| amount >= 100))
            .find(|v| crate::controller::same_edit(&v.target, &target));
        let preview = if let Some(preview) = cached {
            VerifiedHarmony {
                target,
                action: String::new(),
                before: preview.before,
                after: preview.after,
                pixels: preview.pixels.clone(),
                wheel: preview.wheel.clone(),
                solved: None,
                previews: Default::default(),
                skin: None,
            }
        } else {
            let grade = target.live_grade();
            let pixels = if let Some(index) = gpu_previews.iter().position(|(item, _)| *item == grade) {
                let (_, pixels) = gpu_previews.swap_remove(index);
                SharedPixelBuffer::clone_from_slice(pixels.as_flattened(), source.w, source.h)
            } else {
                render(&target)?.pixels
            };
            let preview = measure_preview(request.relationship, baseline_fit, target.clone(), pixels)?;
            if amount < 100 && !accepts_skin(&screen, &preview.pixels) {
                confirmed.insert(amount, preview);
                let baseline = &previews[&0];
                VerifiedHarmony {
                    target: state.clone(), action: String::new(), before: baseline_fit, after: baseline_fit,
                    pixels: baseline.pixels.clone(), wheel: baseline.wheel.clone(), solved: None,
                    previews: Default::default(), skin: None,
                }
            } else {
                preview
            }
        };
        previews.insert(amount, preview);
    }
    let (best_amount, best_fit) = previews.iter()
        .fold((100, verified.after), |best, (&amount, preview)| {
            if preview.after > best.1 { (amount, preview.after) } else { best }
        });
    solution.best_amount = best_amount;
    solution.reachable_fit = best_fit;
    solution.current_fit = baseline_fit;
    verified.solved = Some(Arc::new(solution));
    verified.previews = previews;
    verified.skin = Some(screen);
    Ok(Some(verified))
}

pub(super) fn accepts_skin(screen: &lx_chroma::solve::Screen, pixels: &SharedPixelBuffer<Rgba8Pixel>) -> bool {
    let pixels = pixels.as_slice();
    screen.accepts_skin(pixels.len(), |i| {
        let p = pixels[i];
        [p.r, p.g, p.b]
    })
}

fn fit_pixels(
    pixels: impl Iterator<Item = [u8; 3]>,
    relationship: Harmony,
) -> Result<f64, String> {
    let measured = lx_chroma::analysis::wheel_histogram(pixels.map(lx_chroma::solve::display_xyz))
        .map_err(|_| "Cannot measure Fit colour")?;
    let raw = measured.map(f64::from);
    Ok(fit_relationship(&normalized_wheel(&raw), relationship).score)
}

fn verify_amount(
    request: &HarmonySearch,
    target: SemanticState,
    frame: Frame,
    before: f64,
) -> Result<VerifiedHarmony, String> {
    measure_preview(request.relationship, before, target, frame.pixels)
}

#[cfg(test)]
struct Protection {
    neutrals: Vec<(usize, [f32; 3])>,
    skin_mask: Vec<bool>,
    skin: lx_chroma::harmony::SkinToneCheck,
    skin_regions: Vec<SkinRegion>,
}

#[cfg(test)]
struct SkinRegion {
    indices: Vec<usize>,
    mask: Vec<bool>,
    baseline: lx_chroma::harmony::SkinToneCheck,
}

/// A global median can hide a change on a face among other warm objects.
/// Check overlapping, densely skin-coloured patches that are already on the
/// skin line with the same fixed-candidate test as the global measurement.
#[cfg(test)]
fn skin_regions(pixels: &SharedPixelBuffer<Rgba8Pixel>) -> Vec<SkinRegion> {
    let (width, height) = (pixels.width() as usize, pixels.height() as usize);
    const EDGE: usize = 20;
    if width < 8 * EDGE || height < 8 * EDGE {
        return Vec::new();
    }
    let mut regions = Vec::new();
    for row in 0..15 {
        for col in 0..15 {
            let (left, top) = (col * width / 16, row * height / 16);
            let (w, h) = ((col + 2) * width / 16 - left, (row + 2) * height / 16 - top);
            let indices: Vec<_> = (0..EDGE)
                .flat_map(|y| {
                    (0..EDGE).map(move |x| (top + y * h / EDGE) * width + left + x * w / EDGE)
                })
                .collect();
            let mask: Vec<_> = indices
                .iter()
                .map(|&i| is_skin_candidate(encoded_rgb(pixels.as_slice()[i])))
                .collect();
            if mask.iter().filter(|&&keep| keep).count() < EDGE * EDGE * 3 / 4 {
                continue;
            }
            let baseline = skin_check(&measure_skin_where(
                indices.iter().map(|&i| encoded_rgb(pixels.as_slice()[i])),
                |i, _| mask[i],
            ));
            if baseline.detected && baseline.verdict == "on_line" {
                regions.push(SkinRegion {
                    indices,
                    mask,
                    baseline,
                });
            }
        }
    }
    regions
}

#[cfg(test)]
fn skin_preserved(
    before: &lx_chroma::harmony::SkinToneCheck,
    trial: &lx_chroma::harmony::SkinToneCheck,
) -> bool {
    let hue_severity = |s: &str| match s {
        "on_line" => 0,
        "slightly_red" | "slightly_yellow" => 1,
        _ => 2,
    };
    trial.detected
        && hue_severity(&trial.verdict) <= hue_severity(&before.verdict)
        && trial.deviation.unwrap().abs() <= before.deviation.unwrap().abs()
        && (trial.saturation_verdict == before.saturation_verdict
            || trial.saturation_verdict == "ok")
}

#[cfg(test)]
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
            skin_regions: skin_regions(pixels),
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
                eprintln!("    neutral sample {i} Î”E {change:.3}");
            }
            return false;
        }
        if self.skin.detected {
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
            if !skin_preserved(&self.skin, &trial) {
                return false;
            }
        }
        self.skin_regions.iter().all(|region| {
            let trial = skin_check(&measure_skin_where(
                region
                    .indices
                    .iter()
                    .map(|&i| encoded_rgb(pixels.as_slice()[i])),
                |i, _| region.mask[i],
            ));
            skin_preserved(&region.baseline, &trial)
        })
    }
}

#[cfg(test)]
pub(super) fn search(
    request: &HarmonySearch,
    current: impl Fn() -> bool,
    mut render: impl FnMut(&SemanticState) -> Result<Frame, String>,
    mut preserves_neutrals: impl FnMut(&SemanticState) -> Result<bool, String>,
) -> Result<Option<VerifiedHarmony>, String> {
    let state = &request.baseline;
    if !request.measurement.report.enough_colour {
        return Ok(None);
    }
    let Some(fit) = request.measurement.report.fit(request.relationship) else {
        return Ok(None);
    };
    if fit.score + MIN_HARMONY_GAIN > 100.0 {
        return Ok(None);
    }
    let mut recs =
        harmony_recommendations(&request.measurement.raw, &request.measurement.report, fit);
    recs.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then(b.confidence.total_cmp(&a.confidence))
    });
    // Probe the resident native grade before paying for selective
    // bridge rerenders. Preserve oracle order within each cost class.
    recs.sort_by_key(|r| !matches!(r.category, Category::TonalTint | Category::Accent));
    let trace = std::env::var_os("LX_HARMONY_TRACE").is_some();
    if trace {
        eprintln!(
            "harmony {:?}: {:.3} with {} ranked actions",
            request.relationship,
            fit.score,
            recs.len()
        );
    }
    if recs.is_empty() {
        return Ok(None);
    }
    let protection = Protection::new(&request.pixels);
    let mut seen_by_rec = vec![Vec::new(); recs.len()];
    let mut promising = vec![false; recs.len()];
    // The quick pass tries each ranked action at a few conservative strengths.
    // Only a search without a verified result needs the slower band profiles.
    for quick in [true, false] {
        for ((rec, seen), promising) in recs.iter().zip(&mut seen_by_rec).zip(&mut promising) {
            let bands = match rec.category {
                Category::HueShift | Category::Saturation => {
                    mixer::bands_covering_wheel_range(rec.hue_range, state.hue_shift()).collect()
                }
                _ => Vec::new(),
            };
            let refine = *promising || rec.category == Category::Accent;
            let mut probe = |amount,
                             profile,
                             strength|
             -> Result<Option<VerifiedHarmony>, String> {
                if !current() {
                    return Ok(None);
                }
                let target = target_state(state, rec, amount, &bands, profile, strength);
                if crate::controller::same_edit(&target, state)
                    || seen
                        .iter()
                        .any(|old| crate::controller::same_edit(old, &target))
                {
                    return Ok(None);
                }
                seen.push(target.clone());
                let started = std::time::Instant::now();
                let frame = render(&target)?;
                if trace {
                    eprintln!("advice {} render {:?}", rec.id, started.elapsed());
                }
                if request.pixels.width() != frame.pixels.width()
                    || request.pixels.height() != frame.pixels.height()
                {
                    return Ok(None);
                }
                let Ok(measured) = lx_chroma::analysis::analyse_xyz(
                    sampled_pixels(&frame.pixels).map(display_xyz),
                ) else {
                    return Ok(None);
                };
                if measured.chromatic_fraction < 0.05 {
                    return Ok(None);
                }
                let raw = std::array::from_fn(|i| f64::from(measured.wheel_hist[i]));
                let after = fit_relationship(&normalized_wheel(&raw), request.relationship).score;
                if after <= fit.score || !current() {
                    return Ok(None);
                }
                let protected = protection.accepts(&frame.pixels, trace);
                if quick && protected {
                    *promising = true;
                }
                if trace {
                    eprintln!(
                        "  {} {amount:.2} x {strength:.2} {profile:?}: {after:.3} (photo protection {})",
                        rec.id, protected
                    );
                }
                if after - fit.score < MIN_HARMONY_GAIN
                    || !current()
                    || !protected
                    || !accent_in_range(rec, request, &frame.pixels)
                    || !preserves_neutrals(&target)?
                {
                    return Ok(None);
                }
                Ok(Some(VerifiedHarmony {
                    target,
                    action: if strength < 1.0 {
                        format!("{} (gentler adjustment).", rec.title)
                    } else {
                        rec.action.clone()
                    },
                    before: fit.score,
                    after,
                    wheel: wheel_image(&frame.pixels, &measured.cloud),
                    pixels: frame.pixels,
                    solved: None,
                    previews: Default::default(),
                    skin: None,
                }))
            };
            // Return the first render that meets every gate. Try gentler edits too:
            // an oracle interval can be larger than the native operator can safely apply.
            let profiles = std::iter::once(BandProfile::Uniform).chain(
                (0..bands.len())
                    .filter(|_| bands.len() > 1)
                    .flat_map(|band| [BandProfile::Single(band), BandProfile::Blended(band)]),
            );
            for profile in
                profiles.filter(|profile| !quick || matches!(profile, BandProfile::Uniform))
            {
                let amounts: &[(f64, f64)] = match profile {
                    BandProfile::Uniform if quick => &[(0.5, 0.25), (0.5, 0.5), (0.5, 1.0)],
                    BandProfile::Uniform if refine => {
                        &[(0.0, 1.0), (1.0, 1.0), (0.25, 1.0), (0.75, 1.0)]
                    }
                    BandProfile::Uniform => &[],
                    BandProfile::Single(_) if refine => {
                        &[(0.5, 0.5), (0.5, 1.0), (0.0, 1.0), (1.0, 1.0)]
                    }
                    BandProfile::Single(_) => &[(0.5, 0.5), (0.5, 1.0)],
                    BandProfile::Blended(_) if refine => &[(0.5, 1.0), (0.0, 1.0), (1.0, 1.0)],
                    BandProfile::Blended(_) => &[(0.5, 1.0)],
                };
                for &(amount, strength) in amounts {
                    if !current() {
                        return Ok(None);
                    }
                    if let Some(verified) = probe(amount, profile, strength)? {
                        return Ok(Some(verified));
                    }
                }
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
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

#[cfg(test)]
fn target_state(
    state: &SemanticState,
    rec: &Recommendation,
    amount: f64,
    bands: &[mixer::Band],
    profile: BandProfile,
    strength: f64,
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
                let delta = strength * (f64::from(*lo) + amount * f64::from(*hi - *lo));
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
                let native_delta = mixer::relative_saturation_delta(
                    state.mixer_native(id),
                    strength * (-0.30 - 0.30 * amount),
                );
                target.set_mixer(id, state.mixer(id) + native_delta / mixer::spec(id).gain);
            }
        }
        (Category::Accent | Category::TonalTint, Evidence::Missing { node, .. }) => {
            apply_tint(&mut target, rec, *node, amount, strength);
        }
        _ => {}
    }
    target
}

fn vector(hue: f64, radius: f64) -> (f64, f64) {
    let (y, x) = hue.to_radians().sin_cos();
    (radius * x, radius * y)
}

#[cfg(test)]
fn apply_tint(
    target: &mut SemanticState,
    rec: &Recommendation,
    node: f64,
    amount: f64,
    strength: f64,
) {
    let (radius, factors) = match (rec.category, rec.region.as_str()) {
        (Category::TonalTint, "highlights") => (0.05 + 0.10 * amount, [0.0, 0.5, 1.0]),
        (Category::TonalTint, _) => (0.05 + 0.10 * amount, [1.0, 0.5, 0.0]),
        _ => (0.05 + 0.10 * amount, [0.65, 1.0, 0.8]),
    };
    let (x, y) = vector(node, radius * strength);
    for (range, factor) in GradeRange::ALL.into_iter().zip(factors) {
        if factor == 0.0 {
            continue;
        }
        let mut grade = target.live_wheel_request(range);
        let (base_x, base_y) = vector(grade.hue, grade.chroma);
        let (x, y) = (base_x + x * factor, base_y + y * factor);
        grade.chroma = x.hypot(y).min(1.0);
        if grade.chroma > 0.0 {
            grade.hue = y.atan2(x).to_degrees().rem_euclid(360.0);
        }
        target.set_live_wheel_grade(range, grade);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_scales_existing_vectors_across_zero_and_mixer_deltas() {
        let mut base = SemanticState::default();
        let id = mixer::IDS[0];
        base.set_mixer(id, 4.);
        let mut grade = base.live_grade();
        grade.handles[0].hue = 350.;
        grade.handles[0].radius = 0.4;
        grade.crossovers = lx_grade::Crossovers::from_controls(70., 30.);
        base.set_live_grade(grade);
        let mut suggestion = base.clone();
        grade.handles[0].hue = 10.;
        suggestion.set_live_grade(grade);
        suggestion.set_mixer(id, 9.);
        let half = scaled_target(&base, &suggestion, 50);
        assert!(half.live_grade().handles[0].hue.to_radians().cos() > 0.99999);
        assert_eq!(half.live_grade().crossovers, grade.crossovers);
        assert_eq!(half.mixer(id), 6.5);
        assert_eq!(scaled_target(&base, &suggestion, 200).mixer(id), 14.);
    }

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

    #[test]
    fn skin_protection_recognizes_local_drift_hidden_by_the_global_median() {
        let mut baseline = SharedPixelBuffer::new(320, 320);
        baseline.make_mut_slice().fill(Rgba8Pixel {
            r: 176,
            g: 121,
            b: 90,
            a: 255,
        });
        let protection = Protection::new(&baseline);
        assert!(!protection.skin_regions.is_empty());
        assert!(protection.accepts(&baseline, false));
        let mut trial = baseline.clone();
        for (i, pixel) in trial.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = (i % 320, i / 320);
            pixel.g = if (120..200).contains(&x) && (120..200).contains(&y) {
                118
            } else {
                123
            };
        }
        let global = skin_check(&measure_skin_where(
            sampled_pixels(&trial).map(encoded_rgb),
            |i, _| protection.skin_mask[i],
        ));
        assert!(skin_preserved(&protection.skin, &global));
        assert!(!protection.accepts(&trial, false));
    }
}
