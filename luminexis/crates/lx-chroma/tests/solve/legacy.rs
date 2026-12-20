//! Headless reproduction of app search order for the P5-24 Fit audit.
use super::{Grade, Pixel, display_xyz, render};
use lx_chroma::advice::{Category, Evidence, Recommendation, harmony_recommendations};
use lx_chroma::analysis::analyse_xyz;
use lx_chroma::harmony::{
    Harmony, HarmonyAnalysis, Wheel, analyze_harmony, measure_skin, normalized_wheel,
};
use lx_chroma::solve::{MAX_OFFSET, Screen};
use lx_dtbridge::{Engine, ImageF32, ImageId, RenderSize};
use lx_semantic::{
    RenderingCharacter, SemanticState,
    mixer::{self, MixerChannel, MixerId},
};
use std::collections::BTreeMap;
use std::path::Path;

pub fn pixels(image: ImageF32) -> Vec<Pixel> {
    assert_eq!(image.channels, 4);
    image
        .data
        .chunks_exact(4)
        .map(|p| p.try_into().unwrap())
        .collect()
}

fn loaded(engine: &Engine, id: ImageId) -> BTreeMap<String, bool> {
    engine
        .history(id)
        .unwrap()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').skip(1);
            let enabled = fields.next()? == "1";
            Some((fields.next()?.to_owned(), enabled))
        })
        .collect()
}

pub fn prepare_photo(engine: &Engine, id: ImageId) -> RenderingCharacter {
    let state = loaded(engine, id);
    let active = [
        RenderingCharacter::Sigmoid,
        RenderingCharacter::AgX,
        RenderingCharacter::Filmic,
        RenderingCharacter::BaseCurve,
    ]
    .into_iter()
    .find(|c| state.get(c.module()) == Some(&true))
    .unwrap_or_default();
    set_character(engine, id, active);
    active
}

fn set_character(engine: &Engine, id: ImageId, active: RenderingCharacter) {
    let state = loaded(engine, id);
    for character in RenderingCharacter::ALL {
        let module = character.module();
        if !state.contains_key(module) {
            engine.add_module(id, module).unwrap();
        }
        if state.get(module) != Some(&(character == active)) {
            engine.set_enabled(id, module, character == active).unwrap();
        }
    }
}

fn encode(p: [u8; 3]) -> [f64; 3] {
    p.map(|x| f64::from(x) / 255.)
}

pub struct Legacy<'a> {
    engine: &'a Engine,
    photo: ImageId,
    ramp: ImageId,
    size: RenderSize,
    source: &'a [Pixel],
    ramp_source: Vec<Pixel>,
    screen: &'a Screen,
    stride: usize,
    report: HarmonyAnalysis,
    raw: Wheel,
    cloud: Vec<lx_chroma::analysis::CloudPoint>,
}

impl<'a> Legacy<'a> {
    pub fn ramp_source(&self) -> &[Pixel] {
        &self.ramp_source
    }

    pub fn new(
        engine: &'a Engine,
        photo: ImageId,
        size: RenderSize,
        source: &'a [Pixel],
        baseline: &[[u8; 3]],
        screen: &'a Screen,
        directory: &Path,
        character: RenderingCharacter,
    ) -> Self {
        let path = directory.join("legacy-grey-ramp.png");
        if !path.exists() {
            let mut png = png::Encoder::new(std::fs::File::create(&path).unwrap(), 256, 64);
            png.set_color(png::ColorType::Rgb);
            let data: Vec<_> = (0..64)
                .flat_map(|_| (0..=255).flat_map(|g| [g; 3]))
                .collect();
            png.write_header().unwrap().write_image_data(&data).unwrap();
        }
        let ramp = engine.load(path).unwrap();
        set_character(engine, ramp, character);
        for id in [photo, ramp] {
            if !loaded(engine, id).contains_key("colorequal") {
                engine.add_module(id, "colorequal").unwrap();
            }
            engine.set_enabled(id, "colorequal", false).unwrap();
        }
        let ramp_source = pixels(
            engine
                .preview_render(ramp, RenderSize::Fit(256, 64))
                .unwrap(),
        );
        let stride = (source.len() / 8192).max(1);
        let sampled = || baseline.iter().step_by(stride).copied();
        let a = analyse_xyz(sampled().map(display_xyz)).unwrap();
        let report = analyze_harmony(&a, Some(&measure_skin(sampled().map(encode))));
        let raw = std::array::from_fn(|i| f64::from(a.wheel_hist[i]));
        Self {
            engine,
            photo,
            ramp,
            size,
            source,
            ramp_source,
            screen,
            stride,
            report,
            raw,
            cloud: a.cloud,
        }
    }

    pub fn search(&self, relationship: Harmony) -> Option<f64> {
        let fit = self.report.fit(relationship)?;
        if !self.report.enough_colour || fit.score + 0.5 > 100. {
            return None;
        }
        let mut recs = harmony_recommendations(&self.raw, &self.report, fit);
        recs.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then(b.confidence.total_cmp(&a.confidence))
        });
        recs.sort_by_key(|r| !matches!(r.category, Category::TonalTint | Category::Accent));
        let mut seen: Vec<_> = (0..recs.len()).map(|_| Vec::new()).collect();
        let mut promising = vec![false; recs.len()];
        let mut state = SemanticState::default();
        state.capture_baseline(|m, f| self.engine.get_param(self.photo, m, f).ok());
        let mut active = Vec::new();
        let ramp_before = render(&self.ramp_source, Grade::default());
        for quick in [true, false] {
            for ((rec, seen), promising) in recs.iter().zip(&mut seen).zip(&mut promising) {
                let mixer = matches!(rec.category, Category::HueShift | Category::Saturation);
                let bands: Vec<_> = if mixer {
                    mixer::bands_covering_wheel_range(rec.hue_range, state.hue_shift()).collect()
                } else {
                    Vec::new()
                };
                let refine = *promising || rec.category == Category::Accent;
                let profiles = std::iter::once(Profile::Uniform).chain(
                    (0..bands.len())
                        .filter(|_| !quick && bands.len() > 1)
                        .flat_map(|i| [Profile::Single(i), Profile::Blended(i)]),
                );
                for profile in profiles {
                    for &(amount, strength) in profile.amounts(quick, refine) {
                        let candidate =
                            make_candidate(rec, amount, strength, profile, &bands, &state);
                        if candidate == Candidate::default() || seen.contains(&candidate) {
                            continue;
                        }
                        let after = match &candidate {
                            Candidate::Tint(grade) => render(self.source, *grade),
                            Candidate::Mixer(writes) => {
                                self.apply(self.photo, writes, &mut active);
                                render(
                                    &pixels(
                                        self.engine.preview_render(self.photo, self.size).unwrap(),
                                    ),
                                    Grade::default(),
                                )
                            }
                        };
                        let a = analyse_xyz(
                            after.iter().step_by(self.stride).copied().map(display_xyz),
                        )
                        .unwrap();
                        let wheel =
                            normalized_wheel(&std::array::from_fn(|i| f64::from(a.wheel_hist[i])));
                        let score =
                            lx_chroma::harmony::fit_relationship(&wheel, relationship).score;
                        let protected = a.chromatic_fraction >= 0.05
                            && score > fit.score
                            && self.screen.measure(&after, (&[], &[])).unwrap().passes();
                        if quick && protected {
                            *promising = true;
                        }
                        if protected && score - fit.score >= 0.5 && self.accent_ok(rec, &after) {
                            let ramp_after = match &candidate {
                                Candidate::Tint(grade) => render(&self.ramp_source, *grade),
                                Candidate::Mixer(writes) => {
                                    let mut ramp_active = Vec::new();
                                    self.apply(self.ramp, writes, &mut ramp_active);
                                    let result = render(
                                        &pixels(
                                            self.engine
                                                .preview_render(self.ramp, RenderSize::Fit(256, 64))
                                                .unwrap(),
                                        ),
                                        Grade::default(),
                                    );
                                    self.apply(self.ramp, &[], &mut ramp_active);
                                    result
                                }
                            };
                            if self
                                .screen
                                .measure(&after, (&ramp_before, &ramp_after))
                                .unwrap()
                                .passes()
                            {
                                self.apply(self.photo, &[], &mut active);
                                return Some(score);
                            }
                        }
                        seen.push(candidate);
                    }
                }
            }
        }
        self.apply(self.photo, &[], &mut active);
        None
    }

    fn apply(&self, id: ImageId, writes: &[Write], active: &mut Vec<Write>) {
        for &(field, old, _) in active.iter() {
            self.engine.set_param(id, "colorequal", field, old).unwrap();
        }
        for &(field, _, new) in writes {
            self.engine.set_param(id, "colorequal", field, new).unwrap();
        }
        self.engine
            .set_enabled(id, "colorequal", !writes.is_empty())
            .unwrap();
        active.clear();
        active.extend_from_slice(writes);
    }

    fn accent_ok(&self, rec: &Recommendation, after: &[[u8; 3]]) -> bool {
        let (Category::Accent, Evidence::Missing { node, .. }) = (rec.category, &rec.evidence)
        else {
            return true;
        };
        let sat = |p| {
            let [r, g, b] = encode(p);
            let max = r.max(g).max(b);
            if max == 0. {
                0.
            } else {
                (max - r.min(g).min(b)) / max
            }
        };
        let mut base_sat = 0.;
        let mut new_sat = 0.;
        let before = render(self.source, Grade::default());
        for point in &self.cloud {
            if lx_chroma::ang_diff(point.wheel_hue, *node).abs() <= 15. {
                let i = point.pixel_index * self.stride;
                base_sat += sat(before[i]);
                new_sat += sat(after[i]);
            }
        }
        base_sat > 0. && (1.10..=1.25).contains(&(new_sat / base_sat))
    }
}

#[derive(Clone, Copy)]
enum Profile {
    Uniform,
    Single(usize),
    Blended(usize),
}

impl Profile {
    fn amounts(self, quick: bool, refine: bool) -> &'static [(f64, f64)] {
        match self {
            Self::Uniform if quick => &[(0.5, 0.25), (0.5, 0.5), (0.5, 1.)],
            Self::Uniform if refine => &[(0., 1.), (1., 1.), (0.25, 1.), (0.75, 1.)],
            Self::Uniform => &[],
            Self::Single(_) if refine => &[(0.5, 0.5), (0.5, 1.), (0., 1.), (1., 1.)],
            Self::Single(_) => &[(0.5, 0.5), (0.5, 1.)],
            Self::Blended(_) if refine => &[(0.5, 1.), (0., 1.), (1., 1.)],
            Self::Blended(_) => &[(0.5, 1.)],
        }
    }

    fn at(self, i: usize, amount: f64) -> Option<f64> {
        match self {
            Self::Single(active) if i != active => None,
            Self::Blended(active) if i != active => Some(0.25 + amount * 0.5),
            _ => Some(amount),
        }
    }
}

type Write = (&'static str, f64, f64);

#[derive(PartialEq)]
enum Candidate {
    Tint(Grade),
    Mixer(Vec<Write>),
}

impl Default for Candidate {
    fn default() -> Self {
        Self::Tint(Grade::default())
    }
}

fn make_candidate(
    rec: &Recommendation,
    amount: f64,
    strength: f64,
    profile: Profile,
    bands: &[mixer::Band],
    state: &SemanticState,
) -> Candidate {
    match (rec.category, &rec.evidence) {
        (Category::Accent | Category::TonalTint, Evidence::Missing { node, .. }) => {
            let (sin, cos) = node.to_radians().sin_cos();
            let radius = (0.05 + 0.10 * amount) * strength * MAX_OFFSET;
            let factors = match (rec.category, rec.region.as_str()) {
                (Category::TonalTint, "highlights") => [0., 0.5, 1.],
                (Category::TonalTint, _) => [1., 0.5, 0.],
                _ => [0.65, 1., 0.8],
            };
            Candidate::Tint(Grade {
                offsets: factors.map(|f| [f * radius * cos, f * radius * sin]),
                ..Grade::default()
            })
        }
        (
            kind @ (Category::HueShift | Category::Saturation),
            Evidence::Outside {
                shift_lo, shift_hi, ..
            },
        ) => {
            let writes: Vec<_> = bands
                .iter()
                .enumerate()
                .filter_map(|(i, &band)| {
                    let amount = profile.at(i, amount)?;
                    let channel = if kind == Category::HueShift {
                        MixerChannel::Hue
                    } else {
                        MixerChannel::Sat
                    };
                    let id = MixerId::new(band, channel);
                    let spec = mixer::spec(id);
                    let base = state.mixer_native(id);
                    let delta = if kind == Category::HueShift {
                        let (lo, hi) = (f64::from((*shift_lo)?), f64::from((*shift_hi)?));
                        mixer::wheel_hue_delta(
                            band,
                            state.hue_shift(),
                            base,
                            strength * (lo + amount * (hi - lo)),
                        )
                    } else {
                        mixer::relative_saturation_delta(base, strength * (-0.30 - 0.30 * amount))
                    };
                    let new = mixer::native_value(
                        base,
                        (delta / spec.gain).clamp(spec.min, spec.max),
                        &spec,
                    );
                    (new != base).then_some((spec.field, base, new))
                })
                .collect();
            if writes.is_empty() {
                Candidate::default()
            } else {
                Candidate::Mixer(writes)
            }
        }
        _ => Candidate::default(),
    }
}
