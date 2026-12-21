// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;

use serde::Deserialize;

use crate::CameraIdentity;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Preset {
    pub name: String,
    #[serde(default)]
    pub tuning: i32,
    pub channels: [f64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetSource {
    Exact,
    Interpolated { lower: i32, upper: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresetMatch {
    pub channels: [f64; 4],
    pub source: PresetSource,
}

impl PresetMatch {
    pub fn coefficients(self) -> [f32; 4] {
        self.channels.map(|channel| channel as f32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecognizedPreset<'a> {
    pub name: &'a str,
    pub tuning: i32,
    pub source: PresetSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FineTuning {
    pub min: i32,
    pub default: i32,
    pub max: i32,
}

#[derive(Debug)]
pub struct WhiteBalanceDatabase(HashMap<String, HashMap<String, Vec<Preset>>>);

#[derive(Deserialize)]
struct File {
    version: i32,
    wb_presets: Vec<Maker>,
}

#[derive(Deserialize)]
struct Maker {
    maker: String,
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    model: String,
    presets: Vec<Preset>,
}

impl WhiteBalanceDatabase {
    pub fn from_json(json: &str) -> Option<Self> {
        let file: File = serde_json::from_str(json).ok()?;
        if file.version > 1 {
            return None;
        }
        let mut makers = HashMap::<_, HashMap<_, Vec<_>>>::new();
        for maker in file.wb_presets {
            let models = makers.entry(maker.maker).or_default();
            for model in maker.models {
                let presets = models.entry(model.model).or_default();
                presets.extend(model.presets.into_iter().map(|mut preset| {
                    preset.name = preset.name.to_lowercase();
                    preset
                }));
            }
        }
        Some(Self(makers))
    }

    pub fn bundled() -> Self {
        Self::from_json(include_str!("../data/wb_presets.json"))
            .expect("invalid pinned darktable white-balance presets")
    }

    pub fn presets(&self, camera: &CameraIdentity<'_>) -> &[Preset] {
        self.0
            .get(camera.maker.as_ref())
            .and_then(|models| models.get(camera.model.as_ref()))
            .map_or(&[], Vec::as_slice)
    }

    /// The first matching row is used by temperature's RGB fallback.
    pub fn first(&self, camera: &CameraIdentity<'_>) -> Option<&Preset> {
        self.presets(camera).first()
    }

    fn group(&self, camera: &CameraIdentity<'_>, name: &str) -> Option<&[Preset]> {
        let presets = self.presets(camera);
        let start = presets.iter().position(|preset| preset.name == name)?;
        let first = &presets[start];
        if first.tuning == 0 {
            return Some(&presets[start..=start]);
        }
        let mut end = start;
        for (offset, preset) in presets[start + 1..]
            .iter()
            .take_while(|p| p.name == name)
            .enumerate()
        {
            if preset.tuning > presets[end].tuning {
                end = start + 1 + offset;
            }
        }
        Some(&presets[start..=end])
    }

    pub fn fine_tuning(&self, camera: &CameraIdentity<'_>, name: &str) -> Option<FineTuning> {
        let group = self.group(camera, name)?;
        let first = group.first()?.tuning;
        Some(FineTuning {
            min: first,
            default: if group.iter().any(|preset| preset.tuning == 0) {
                0
            } else {
                first
            },
            max: group.last()?.tuning,
        })
    }

    pub fn resolve(
        &self,
        camera: &CameraIdentity<'_>,
        name: &str,
        tuning: i32,
    ) -> Option<PresetMatch> {
        let group = self.group(camera, name)?;
        if let Some(preset) = group.iter().find(|preset| preset.tuning == tuning) {
            return Some(PresetMatch {
                channels: preset.channels,
                source: PresetSource::Exact,
            });
        }
        let pair = group
            .windows(2)
            .find(|pair| pair[0].tuning < tuning && tuning < pair[1].tuning)?;
        Some(interpolate(&pair[0], &pair[1], tuning))
    }

    /// Reverse-match the camera presets after checking the image's reference
    /// white balances. Temperature checks all recorded entries before gaps.
    pub fn match_coefficients(
        &self,
        camera: &CameraIdentity<'_>,
        coefficients: [f32; 4],
    ) -> Option<RecognizedPreset<'_>> {
        let rgb_equal = |channels: [f64; 4]| {
            (0..3).all(|i| (coefficients[i] - channels[i] as f32).abs() < 0.00001)
        };
        let presets = self.presets(camera);
        if let Some(preset) = presets.iter().find(|preset| rgb_equal(preset.channels)) {
            return Some(RecognizedPreset {
                name: &preset.name,
                tuning: preset.tuning,
                source: PresetSource::Exact,
            });
        }
        for pair in presets
            .windows(2)
            .filter(|pair| pair[0].name == pair[1].name)
        {
            let lower = &pair[0];
            let upper = &pair[1];
            for tuning in lower.tuning.saturating_add(1)..upper.tuning {
                let candidate = interpolate(lower, upper, tuning);
                if rgb_equal(candidate.channels) {
                    return Some(RecognizedPreset {
                        name: &lower.name,
                        tuning,
                        source: candidate.source,
                    });
                }
            }
        }
        None
    }
}

fn interpolate(lower: &Preset, upper: &Preset, tuning: i32) -> PresetMatch {
    let t = (f64::from(tuning) - f64::from(lower.tuning))
        / (f64::from(upper.tuning) - f64::from(lower.tuning));
    let mut channels = [0.0; 4];
    for (i, channel) in channels[..3].iter_mut().enumerate() {
        *channel = 1.0 / ((1.0 - t) / lower.channels[i] + t / upper.channels[i]);
    }
    PresetMatch {
        channels,
        source: PresetSource::Interpolated {
            lower: lower.tuning,
            upper: upper.tuning,
        },
    }
}
