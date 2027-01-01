//! Versioned catalogue representation. Sparse named controls use zero neutral.
//! A null native baseline refers to the immutable root step.
use super::*;
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Serialize, Deserialize)]
enum EditFormat {
    #[serde(rename = "luminexis.semantic-edit.v1")]
    V1,
    #[serde(rename = "luminexis.semantic-edit.v2")]
    V2,
}

// These values are part of the file formats and must survive future UI defaults.
const V1_SHARPENING: sharpening::Values = sharpening::Values {
    amount: 0.0,
    radius: 1.0,
    detail: 25.0,
    masking: 55.0,
};
const V2_SHARPENING: sharpening::Values = sharpening::Values {
    amount: 40.0,
    ..V1_SHARPENING
};

#[derive(Serialize, Deserialize)]
struct StoredEdit<'a> {
    format: EditFormat,
    mapping_version: u32,
    state_version: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    look: Option<LookEdit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    noise: Option<Noise>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calibration: Option<Calibration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effects: Option<effects::Values>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retouch: Option<retouch::Retouch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tone_curve_v1: Option<lx_grade::curve::Curves>,
    #[serde(default)]
    lens_options: LensOptions,
    #[serde(default)]
    lens_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lens_profile: Option<[u8; 32]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camera_profile: Option<[u8; 32]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camera_profile_curve: Option<bool>,
    controls: BTreeMap<ControlId, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sharpening: Option<sharpening::Values>,
    #[serde(default, skip_serializing_if = "defringe::Values::is_default")]
    defringe: defringe::Values,
    #[serde(default, skip_serializing_if = "ca::ChromaticAberration::is_default")]
    ca: ca::ChromaticAberration,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hot_pixels: Option<u8>,
    #[serde(default, skip_serializing_if = "geometry::Edit::is_default")]
    geometry: geometry::Edit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    guides: Vec<geometry::Guide>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mask_layers: Vec<masks::Layer>,
    #[serde(borrow)]
    mixer: BTreeMap<&'a str, f64>,
    native_grades_shadows_midtones_highlights: [Option<Grade>; 3],
    legacy_wheel: Option<wheel_map::WheelEdit>,
    live_grade: Option<StoredLiveGrade>,
    character: RenderingCharacter,
    loaded_character: RenderingCharacter,
    #[serde(borrow)]
    rendering: BTreeMap<&'a str, f64>,
    wb_preset: WbPreset,
    as_shot_xy: (f64, f64),
    /// The camera's daylight gains and menu are per-image, but a saved edit must reproduce its own render on a
    /// catalogue reload, so they travel with it. Absent in edits written before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    daylight_gains: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wb_menu: Option<StoredMenu>,
    /// The temperature module params as loaded, needed to undo a camera preset exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    temperature_baseline: Option<TemperatureParams>,
    auto_xy: Option<(f64, f64)>,
    #[serde(default)]
    auto_wb: AutoWb,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copied_exposure_base: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copied_wb_base: Option<(f64, f64)>,
    #[serde(borrow)]
    native_baseline: Option<StoredBaseline<'a>>,
}

#[derive(Serialize, Deserialize)]
struct StoredBaseline<'a> {
    exposure: f64,
    #[serde(borrow)]
    module_parameters: Vec<(&'a str, &'a str, f64)>,
}

/// The per-image preset menu, stored so a saved edit reproduces its own render without the camera's data.
#[derive(Serialize, Deserialize)]
struct StoredMenu {
    choices: Vec<StoredChoice>,
}

#[derive(Serialize, Deserialize)]
struct StoredChoice {
    label: String,
    preset: WbPreset,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tunings: Vec<wb::WbTuning>,
}

#[derive(Serialize, Deserialize)]
enum StoredLiveGrade {
    V1 {
        shadows: LiveHandle,
        midtones: LiveHandle,
        highlights: LiveHandle,
        shadow_pivot: f32,
        highlight_pivot: f32,
        crossover_half_width: f32,
    },
}

#[derive(Serialize, Deserialize)]
struct LiveHandle {
    hue: f32,
    radius: f32,
    luminance: f32,
}

impl SemanticState {
    pub fn encode_edit(&self, root: Option<&Self>) -> Result<Vec<u8>> {
        let live_grade = self.live.map(|grading::LiveGrade::V1(grade)| {
            let [shadows, midtones, highlights] = grade.handles.map(|h| LiveHandle {
                hue: h.hue,
                radius: h.radius,
                luminance: h.luminance,
            });
            let [shadow_pivot, highlight_pivot, crossover_half_width] = grade.crossovers.values();
            StoredLiveGrade::V1 {
                shadows,
                midtones,
                highlights,
                shadow_pivot,
                highlight_pivot,
                crossover_half_width,
            }
        });
        let edit = StoredEdit {
            format: EditFormat::V2,
            mapping_version: MAPPING_VERSION,
            state_version: self.version,
            look: self.look,
            retouch: (self.retouch != Default::default()).then(|| self.retouch.clone()),
            effects: (!self.effects.is_default()).then_some(self.effects),
            calibration: (self.calibration != Calibration::default()).then_some(self.calibration),
            noise: (self.noise != Noise::default()).then_some(self.noise),
            tone_curve_v1: (self.tone_curve != Default::default()).then_some(self.tone_curve),
            lens_options: self.lens_options,
            lens_name: self.lens_name.clone(),
            lens_profile: self.lens_profile,
            camera_profile: self.camera_profile,
            camera_profile_curve: self.camera_profile.map(|_| self.camera_profile_curve),
            sharpening: (self.sharpening != V2_SHARPENING).then_some(self.sharpening),
            defringe: self.defringe,
            ca: self.ca,
            hot_pixels: (self.hot_pixels != 0).then_some(self.hot_pixels),
            geometry: self.geometry,
            guides: self.guides.clone(),
            mask_layers: self.mask_layers.clone(),
            controls: ALL
                .into_iter()
                .map(|id| (id, self.get(id)))
                .filter(|(_, v)| *v != 0.0)
                .collect(),
            mixer: mixer::IDS
                .into_iter()
                .filter_map(|id| {
                    let v = self.mixer(id);
                    (v != 0.0).then(|| (mixer::key(id), v))
                })
                .collect(),
            native_grades_shadows_midtones_highlights: self.grades,
            legacy_wheel: self.wheel,
            live_grade,
            character: self.character,
            loaded_character: self.loaded_character,
            rendering: self.rendering.clone(),
            wb_preset: self.wb_preset.clone(),
            as_shot_xy: self.as_shot_xy,
            daylight_gains: Some(self.daylight_gains),
            wb_menu: Some(StoredMenu {
                choices: self
                    .wb_menu
                    .choices()
                    .iter()
                    .map(|choice| StoredChoice {
                        label: choice.label.clone(),
                        preset: choice.preset.clone(),
                        tunings: choice.tunings.clone(),
                    })
                    .collect(),
            }),
            auto_xy: self.auto_xy,
            auto_wb: self.auto_wb,
            temperature_baseline: Some(self.temperature_baseline),
            copied_exposure_base: self.copied_exposure_base,
            copied_wb_base: self.copied_wb_base,
            native_baseline: (!root.is_some_and(|root| root.baseline == self.baseline)).then(
                || StoredBaseline {
                    exposure: self.baseline.exposure,
                    module_parameters: self.baseline.other.clone(),
                },
            ),
        };
        Ok(serde_json::to_vec(&edit)?)
    }

    pub fn decode_edit(bytes: &[u8], root: Option<&Self>) -> Result<Self> {
        // Validate once so the JSON reader can borrow its many short field
        // names and string values without revalidating each one.
        let edit: StoredEdit<'_> = serde_json::from_str(std::str::from_utf8(bytes)?)?;
        if edit.mapping_version != MAPPING_VERSION {
            return Err(format!(
                "Unsupported semantic mapping version {}",
                edit.mapping_version
            )
            .into());
        }
        let baseline = match edit.native_baseline {
            Some(saved) => {
                let mut baseline = Baseline::default();
                if saved.module_parameters.len() != baseline.other.len() {
                    return Err("Incomplete native edit baseline".into());
                }
                let mut parameters: BTreeMap<_, _> = saved
                    .module_parameters
                    .into_iter()
                    .map(|(m, p, v)| ((m, p), v))
                    .collect();
                for (m, p, v) in &mut baseline.other {
                    *v = parameters
                        .remove(&(*m, *p))
                        .ok_or("Unknown or missing native edit parameter")?;
                }
                baseline.exposure = saved.exposure;
                baseline
            }
            None => root.ok_or("Missing root edit baseline")?.baseline.clone(),
        };
        let sharpening = match edit.sharpening {
            Some(values) => {
                let mut clamped = values;
                for id in sharpening::Control::ALL {
                    clamped.set(id, values.get(id));
                }
                clamped
            }
            None => match edit.format {
                EditFormat::V1 => V1_SHARPENING,
                EditFormat::V2 => V2_SHARPENING,
            },
        };
        let mut state = Self {
            baseline,
            mask_layers: edit.mask_layers,
            sharpening,
            defringe: defringe::Values::default(),
            ca: edit.ca.normalized(),
            hot_pixels: edit.hot_pixels.filter(|v| *v <= 2).unwrap_or(0),
            geometry: edit.geometry.normalized(),
            guides: edit.guides,
            sharpening_preview: None,
            grades: edit.native_grades_shadows_midtones_highlights,
            wheel: edit.legacy_wheel,
            character: edit.character,
            loaded_character: edit.loaded_character,
            wb_preset: edit.wb_preset,
            as_shot_xy: edit.as_shot_xy,
            daylight_gains: edit.daylight_gains.unwrap_or([1.0; 4]),
            wb_menu: match edit.wb_menu {
                Some(menu) => WbMenu::from_choices(
                    menu.choices
                        .into_iter()
                        .map(|choice| wb::WbChoice {
                            label: choice.label,
                            preset: choice.preset,
                            tunings: choice.tunings,
                        })
                        .collect(),
                ),
                // An edit written before the menu existed has no camera rows; the preset it holds still
                // composes, and the caller can refresh the menu from the image after load.
                None => WbMenu::default(),
            },
            auto_xy: edit.auto_xy,
            auto_wb: edit.auto_wb,
            temperature_baseline: edit.temperature_baseline.unwrap_or_default(),
            copied_exposure_base: edit.copied_exposure_base,
            copied_wb_base: edit.copied_wb_base,
            values: [0.0; ALL.len()],
            mixer: [0.0; mixer::COUNT],
            live: None,
            retouch: edit.retouch.unwrap_or_default(),
            effects: edit.effects.unwrap_or_default().normalized(),
            calibration: edit.calibration.unwrap_or_default().bounded(),
            noise: edit.noise.unwrap_or_default(),
            tone_curve: edit.tone_curve_v1.unwrap_or_default(),
            rendering: BTreeMap::new(),
            version: edit.state_version,
            look: edit.look,
            lens_options: edit.lens_options,
            lens_name: edit.lens_name.clone(),
            lens_profile: edit.lens_profile,
            camera_profile: edit.camera_profile,
            camera_profile_curve: edit.camera_profile.is_some() && edit.camera_profile_curve.unwrap_or(true),
        };
        for (id, value) in edit.controls {
            state.values[idx(id)] = value;
        }
        state.defringe.disabled = edit.defringe.disabled;
        for id in defringe::Control::ALL {
            state.defringe.set(id, edit.defringe.get(id));
        }
        for (key, value) in edit.mixer {
            let id = mixer::IDS
                .into_iter()
                .find(|&id| mixer::key(id) == key)
                .ok_or("Unknown mixer parameter in saved edit")?;
            state.mixer[mixer::index(id)] = value;
        }
        for (key, value) in edit.rendering {
            let parameter = RenderingCharacter::ALL
                .into_iter()
                .flat_map(|c| c.params())
                .find(|p| p.key == key)
                .ok_or("Unknown rendering parameter in saved edit")?;
            state.rendering.insert(parameter.key, value);
        }
        if let Some(StoredLiveGrade::V1 {
            shadows,
            midtones,
            highlights,
            shadow_pivot,
            highlight_pivot,
            crossover_half_width,
        }) = edit.live_grade
        {
            let crossovers =
                lx_grade::Crossovers::new(shadow_pivot, highlight_pivot, crossover_half_width)
                    .ok_or("Invalid Live grading crossovers")?;
            state.live = Some(grading::LiveGrade::V1(lx_grade::GradeV1 {
                handles: [shadows, midtones, highlights].map(|h| lx_grade::Handle {
                    hue: h.hue,
                    radius: h.radius,
                    luminance: h.luminance,
                }),
                crossovers,
                curve: Default::default(),
            }));
        }
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharpening::{Control, Values};

    #[test]
    fn v1_edits_preserve_implicit_and_explicit_sharpening() {
        let root = SemanticState::default();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&root.encode_edit(Some(&root)).unwrap()).unwrap();
        saved["format"] = "luminexis.semantic-edit.v1".into();
        saved.as_object_mut().unwrap().remove("sharpening");

        let decode = |saved: &serde_json::Value| {
            SemanticState::decode_edit(&serde_json::to_vec(saved).unwrap(), Some(&root)).unwrap()
        };
        let implicit = decode(&saved);
        assert_eq!(
            implicit.sharpening(),
            Values { amount: 0.0, radius: 1.0, detail: 25.0, masking: 55.0 }
        );
        let rewritten = implicit.encode_edit(Some(&root)).unwrap();
        assert_eq!(
            SemanticState::decode_edit(&rewritten, Some(&root)).unwrap().sharpening(),
            implicit.sharpening()
        );

        saved["sharpening"] = serde_json::json!({
            "amount": 65.0, "radius": 1.25, "detail": 15.0, "masking": 30.0
        });
        assert_eq!(
            decode(&saved).sharpening(),
            Values { amount: 65.0, radius: 1.25, detail: 15.0, masking: 30.0 }
        );
    }

    #[test]
    fn new_edits_save_the_default_and_reset_all_restores_it() {
        let mut state = SemanticState::default();
        // Owner decision, 2026-12-21 (P6-16).
        let expected = Values { amount: 40.0, radius: 1.0, detail: 25.0, masking: 55.0 };
        assert_eq!(state.sharpening(), expected);
        let bytes = state.encode_edit(None).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["format"], "luminexis.semantic-edit.v2");
        assert!(saved.get("sharpening").is_none());
        assert_eq!(SemanticState::decode_edit(&bytes, None).unwrap().sharpening(), expected);

        for (id, value) in Control::ALL.into_iter().zip([0.0, 2.0, 75.0, 80.0]) {
            state.set_sharpening(id, value);
        }
        state.reset_all();
        assert_eq!(state.sharpening(), expected);
    }
}

#[test]
fn tone_curve_roundtrip_sync_and_reset() {
    use crate::{transfer::Group, transfer_selection::TransferSelection};
    let mut source = SemanticState::default();
    let mut curve = *source.tone_curve();
    curve.parametric.shadows = 37.;
    curve.parametric.set_split(1, 0.42);
    curve.handling = lx_grade::curve::Handling::LuminanceOnly;
    curve.points[4].add([0.3, 0.4]).unwrap();
    source.set_tone_curve(curve);
    let bytes = source.encode_edit(None).unwrap();
    let saved = SemanticState::decode_edit(&bytes, None).unwrap();
    assert_eq!(saved.tone_curve(), &curve);
    let selection = TransferSelection::from_group_mask(Group::ToneCurve.bit());
    let mut target = SemanticState::default();
    target.transfer_from(&saved, selection, None);
    assert_eq!(target.tone_curve(), &curve);
    source.reset_all();
    target.transfer_from(&source, selection, Some(&saved));
    assert_eq!(target.tone_curve(), &Default::default());
    assert!(!String::from_utf8(target.encode_edit(None).unwrap()).unwrap().contains("tone_curve_v1"));
}

#[test]
fn noise_roundtrip_sync_and_reset() {
    use crate::{transfer::Group, transfer_selection::TransferSelection};
    let mut source = SemanticState::default();
    let mut n = Noise { mode: NoiseMode::Profiled, luminance: 12, color: 87, ..Noise::default() };
    source.set_noise(n);
    let saved = SemanticState::decode_edit(&source.encode_edit(None).unwrap(), None).unwrap();
    let selection = TransferSelection::from_group_mask(Group::Noise.bit());
    let mut target = SemanticState::default();
    target.transfer_from(&saved, selection, None);
    assert_eq!(target.noise(), n);
    n.mode = NoiseMode::Off;
    source.set_noise(n);
    target.transfer_from(&source, selection, Some(&saved));
    assert_eq!(target.noise(), n);
    let bytes = target.encode_edit(None).unwrap();
    assert_eq!(SemanticState::decode_edit(&bytes, None).unwrap().noise(), n);
    target.reset_all();
    assert_eq!(target.noise(), Noise::default());
    let reset: serde_json::Value = serde_json::from_slice(&target.encode_edit(None).unwrap()).unwrap();
    assert!(reset.get("noise").is_none());
}

#[test]
fn ai_noise_roundtrip_sync_and_legacy_defaults() {
    use crate::{transfer::Group, transfer_selection::TransferSelection};
    let old: Noise =
        serde_json::from_str(r#"{"mode":"Profiled","luminance":12,"color":87}"#).unwrap();
    assert_eq!(old.tier, 1);
    let n = Noise {
        mode: NoiseMode::Ai,
        tier: 2,
        ai_luma: Some(6750),
        ai_color: 88,
        ..old
    };
    let mut source = SemanticState::default();
    source.set_noise(n);
    let saved = SemanticState::decode_edit(&source.encode_edit(None).unwrap(), None).unwrap();
    let mut target = SemanticState::default();
    target.transfer_from(
        &saved,
        TransferSelection::from_group_mask(Group::Noise.bit()),
        None,
    );
    assert_eq!(target.noise(), n);
    target.reset_all();
    assert_eq!(target.noise(), Noise::default());
}
