// SPDX-License-Identifier: GPL-3.0-or-later
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefficients {
    pub a: [f32; 3],
    pub b: [f32; 3],
}

impl Coefficients {
    pub const GENERIC: Self = Self {
        a: [0.0001; 3],
        b: [0.0; 3],
    };

    pub(crate) fn same_bits(self, other: Self) -> bool {
        self.a.map(f32::to_bits) == other.a.map(f32::to_bits)
            && self.b.map(f32::to_bits) == other.b.map(f32::to_bits)
    }
}

/// Names already normalized by the camera metadata layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Camera<'a> {
    pub maker: &'a str,
    pub model: &'a str,
    pub iso: f32,
    pub highlight_preservation_ev: f32,
}

impl Camera<'_> {
    pub(crate) fn iso_shift(self) -> u32 {
        self.highlight_preservation_ev.floor() as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSource<'a> {
    Generic,
    Exact(&'a str),
    Interpolated { lower: i32, upper: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileMatch<'a> {
    pub coefficients: Coefficients,
    pub effective_iso: i32,
    pub source: ProfileSource<'a>,
}

#[derive(Debug)]
struct Profile {
    name: String,
    iso: i32,
    coefficients: Coefficients,
}

#[derive(Debug)]
struct Model {
    name: String,
    profiles: Vec<Profile>,
}

#[derive(Debug)]
struct Maker {
    name: String,
    models: Vec<Model>,
}

#[derive(Debug)]
pub struct ProfileDatabase(Vec<Maker>);

impl ProfileDatabase {
    /// Parse the version-zero darktable profile database or a compatible override.
    /// Missing or invalid databases can be represented by passing None to resolve.
    pub fn from_json(json: &str) -> Option<Self> {
        let root: Value = serde_json::from_str(json).ok()?;
        if root["version"].as_i64()? != 0 {
            return None;
        }
        let mut makers = Vec::new();
        for maker in root["noiseprofiles"].as_array()? {
            let mut models = Vec::new();
            for model in maker["models"].as_array()? {
                let mut profiles = Vec::new();
                for entry in model["profiles"].as_array()? {
                    let profile = Profile {
                        name: entry["name"].as_str()?.to_owned(),
                        iso: entry["iso"].as_f64()? as i32,
                        coefficients: Coefficients {
                            a: triplet(&entry["a"])?,
                            b: triplet(&entry["b"])?,
                        },
                    };
                    if entry["skip"].as_bool() != Some(true) {
                        profiles.push(profile);
                    }
                }
                // The C list is prepended and then stable-sorted by ISO.
                profiles.reverse();
                profiles.sort_by_key(|profile| profile.iso);
                models.push(Model {
                    name: model["model"].as_str()?.to_owned(),
                    profiles,
                });
            }
            makers.push(Maker {
                name: maker["maker"].as_str()?.to_owned(),
                models,
            });
        }
        Some(Self(makers))
    }

    pub fn shipped() -> Self {
        Self::from_json(include_str!("../data/noiseprofiles.json"))
            .expect("invalid embedded darktable noise profile database")
    }

    pub fn resolve(&self, camera: Camera<'_>, compensate_highlights: bool) -> ProfileMatch<'_> {
        resolve(Some(self), camera, compensate_highlights)
    }
}

pub(crate) fn resolve<'a>(
    database: Option<&'a ProfileDatabase>,
    camera: Camera<'_>,
    compensate_highlights: bool,
) -> ProfileMatch<'a> {
    let shift = if compensate_highlights {
        camera.iso_shift()
    } else {
        0
    };
    let effective_iso = (camera.iso as i32).checked_shr(shift).unwrap_or(0);
    let generic = ProfileMatch {
        coefficients: Coefficients::GENERIC,
        effective_iso,
        source: ProfileSource::Generic,
    };
    let Some(model) = database.and_then(|db| {
        db.0.iter()
            .filter(|maker| camera.maker.contains(&maker.name))
            .flat_map(|maker| &maker.models)
            .find(|model| camera.model == model.name)
    }) else {
        return generic;
    };

    let split = model.profiles.partition_point(|p| p.iso < effective_iso);
    let Some(upper) = model.profiles.get(split) else {
        return generic;
    };
    if upper.iso == effective_iso {
        return ProfileMatch {
            coefficients: upper.coefficients,
            effective_iso,
            source: ProfileSource::Exact(&upper.name),
        };
    }
    if split == 0 {
        return generic;
    }
    let lower = &model.profiles[split - 1];
    let t = (effective_iso - lower.iso) as f32 / (upper.iso - lower.iso) as f32;
    let lerp = |lo: [f32; 3], hi: [f32; 3]| std::array::from_fn(|c| (1.0 - t) * lo[c] + t * hi[c]);
    ProfileMatch {
        coefficients: Coefficients {
            a: lerp(lower.coefficients.a, upper.coefficients.a),
            b: lerp(lower.coefficients.b, upper.coefficients.b),
        },
        effective_iso,
        source: ProfileSource::Interpolated {
            lower: lower.iso,
            upper: upper.iso,
        },
    }
}

fn triplet(value: &Value) -> Option<[f32; 3]> {
    let values = value.as_array()?;
    if values.len() != 3 {
        return None;
    }
    Some([
        values[0].as_f64()? as f32,
        values[1].as_f64()? as f32,
        values[2].as_f64()? as f32,
    ])
}
