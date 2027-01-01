//! Semantic control layer (P2-02). The UI writes canonical semantic state; `compose` derives native darktable
//! params from that state alone (never from deltas). See `docs/ui/CONTROLS.md`.
//! Numbers here are product-specific starting points, not equivalent to any other editor's sliders.

mod command;
mod stored_edit;
pub use lx_gc_retouch as retouch;
impl SemanticState {
    pub fn retouch(&self) -> &retouch::Retouch { &self.retouch }
    pub fn set_retouch(&mut self, edit: retouch::Retouch) {
        if self.retouch != edit {
            self.retouch = edit;
            self.version += 1;
        }
    }
}
pub use lx_gc_effects as effects;
impl SemanticState {
    pub fn effects(&self) -> effects::Values { self.effects }
    pub fn set_effects(&mut self, value: effects::Values) {
        let value=value.normalized();
        if self.effects!=value { self.effects=value; self.version+=1; }
    }
}
mod calibration;
pub use calibration::Calibration;
pub mod transfer;
pub mod transfer_selection;
pub use transfer_selection::TransferSelection;
pub mod grading;
pub mod wheel_map;
pub mod mixer;
pub use grading::{Grade, GradeRange};
pub mod rendering;
pub mod sharpening;
pub mod defringe;
pub mod ca;
pub mod presence;
pub mod geometry;
pub mod wb;
pub mod auto_wb;

pub use command::{Command, Value, parse_command, parse_command_for};
pub use mixer::{Band, MixerChannel, MixerId};
pub use rendering::{RenderingCharacter, RenderingParam};
pub use wb::{CameraWb, WbChoice, WbMenu, WbPreset, WbRow, WbTuning};
pub use wb::{TEMP_PRESET_AS_SHOT, TEMP_PRESET_D65};

/// Stored Auto white-balance outcome for one photo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AutoWb {
    /// Auto has not been estimated for this photo.
    #[default]
    NotEstimated,
    /// An illuminant was estimated and stored in `auto_xy`.
    Estimated,
    /// The frame could not name a reliable light; Auto stays at As Shot.
    FellBack,
}
use std::collections::BTreeMap;

/// 3 adds the Color Mixer. Basic and Rendering transfers are unchanged from version 2.
pub const MAPPING_VERSION: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum ControlId {
    Temp,
    Tint,
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Vibrance,
    Saturation,
    Texture,
    Clarity,
    Dehaze,
    Structure,
}

pub const ALL: [ControlId; 14] = [
    ControlId::Temp,
    ControlId::Tint,
    ControlId::Exposure,
    ControlId::Contrast,
    ControlId::Highlights,
    ControlId::Shadows,
    ControlId::Whites,
    ControlId::Blacks,
    ControlId::Vibrance,
    ControlId::Saturation,
    ControlId::Texture,
    ControlId::Clarity,
    ControlId::Dehaze,
    ControlId::Structure,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Global,
    GlobalAndLocal,
}

/// How a control value becomes a native contribution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    /// native += gain * value (additive; allowed on shared fields).
    Lin(f64),
    /// native = default * 2^(per_unit * value) (exclusive fields only).
    Log2Scale(f64),
}

/// Composition rule declared for every native field that any control writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    /// Exactly one control may write the field.
    Exclusive,
    /// Several controls add their `Lin` contributions to the module default; the sum is clamped.
    SumClamped,
}

#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub module: &'static str,
    pub field: &'static str,
    pub transfer: Transfer,
}

/// A native field with its default (the value composed at neutral) and legal range from the C introspection.
#[derive(Clone, Copy, Debug)]
pub struct NativeField {
    pub module: &'static str,
    pub field: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub rule: Rule,
}

#[derive(Clone, Copy, Debug)]
pub struct ControlSpec {
    pub id: ControlId,
    pub key: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub neutral: f64,
    pub units: &'static str,
    pub step: f64,
    pub fine_step: f64,
    pub strip_step: f64,
    pub scope: Scope,
    /// Scalar bindings. Temp/Tint have none: they are composed jointly with the WB preset (see `wb`).
    pub bindings: &'static [Binding],
    pub interacts: &'static [ControlId],
}

const fn b(module: &'static str, field: &'static str, transfer: Transfer) -> Binding {
    Binding { module, field, transfer }
}

use ControlId::*;
use Transfer::*;

// Tone equalizer band centres (EV from mid-grey, toneequal.c:154-155): noise -8, ultra_deep_blacks -7,
// deep_blacks -6, blacks -5, shadows -4, midtones -3, highlights -2, whites -1, speculars 0.
// Gains are native EV per slider unit (weight/100).
const HIGHLIGHTS_B: [Binding; 3] = [
    b("toneequal", "midtones", Lin(0.15 / 100.0)),
    b("toneequal", "highlights", Lin(0.75 / 100.0)),
    b("toneequal", "whites", Lin(0.35 / 100.0)),
];
const WHITES_B: [Binding; 2] = [
    b("toneequal", "whites", Lin(0.65 / 100.0)),
    b("toneequal", "speculars", Lin(1.0 / 100.0)),
];
const SHADOWS_B: [Binding; 3] = [
    b("toneequal", "shadows", Lin(0.75 / 100.0)),
    b("toneequal", "blacks", Lin(0.40 / 100.0)),
    b("toneequal", "deep_blacks", Lin(0.10 / 100.0)),
];
const BLACKS_B: [Binding; 3] = [
    b("toneequal", "deep_blacks", Lin(0.40 / 100.0)),
    b("toneequal", "ultra_deep_blacks", Lin(0.80 / 100.0)),
    b("toneequal", "noise", Lin(0.50 / 100.0)),
];
const EXPOSURE_B: [Binding; 1] = [b("exposure", "exposure", Lin(1.0))];
const CONTRAST_B: [Binding; 1] = [b("colorbalancergb", "contrast", Lin(0.005))];
const VIBRANCE_B: [Binding; 1] = [b("colorbalancergb", "vibrance", Lin(0.01))];
const SATURATION_B: [Binding; 1] = [b("colorbalancergb", "saturation_global", Lin(0.01))];

pub static SPECS: [ControlSpec; ALL.len()] = [
    ControlSpec { id: Temp, key: "basic.temp", label: "Temp", min: -100.0, max: 100.0, neutral: 0.0,
        units: "mired (+ = warmer image)", step: 1.0, fine_step: 0.1, strip_step: 10.0,
        scope: Scope::Global, bindings: &[], interacts: &[Tint] },
    ControlSpec { id: Tint, key: "basic.tint", label: "Tint", min: -50.0, max: 50.0, neutral: 0.0,
        units: "duv x1000 (+ = magenta image)", step: 1.0, fine_step: 0.1, strip_step: 5.0,
        scope: Scope::Global, bindings: &[], interacts: &[Temp] },
    ControlSpec { id: Exposure, key: "basic.exposure", label: "Exposure", min: -5.0, max: 5.0, neutral: 0.0,
        units: "EV", step: 0.05, fine_step: 0.01, strip_step: 0.5,
        scope: Scope::GlobalAndLocal, bindings: &EXPOSURE_B, interacts: &[Contrast, Highlights, Whites] },
    ControlSpec { id: Contrast, key: "basic.contrast", label: "Contrast", min: -100.0, max: 100.0, neutral: 0.0,
        units: "slider", step: 1.0, fine_step: 0.1, strip_step: 20.0,
        scope: Scope::Global, bindings: &CONTRAST_B, interacts: &[Exposure, Highlights, Shadows] },
    ControlSpec { id: Highlights, key: "basic.highlights", label: "Highlights", min: -100.0, max: 100.0, neutral: 0.0,
        units: "slider", step: 1.0, fine_step: 0.1, strip_step: 25.0,
        scope: Scope::GlobalAndLocal, bindings: &HIGHLIGHTS_B, interacts: &[Whites, Exposure, Contrast] },
    ControlSpec { id: Shadows, key: "basic.shadows", label: "Shadows", min: -100.0, max: 100.0, neutral: 0.0,
        units: "slider", step: 1.0, fine_step: 0.1, strip_step: 25.0,
        scope: Scope::GlobalAndLocal, bindings: &SHADOWS_B, interacts: &[Blacks, Contrast] },
    ControlSpec { id: Whites, key: "basic.whites", label: "Whites", min: -100.0, max: 100.0, neutral: 0.0,
        units: "slider", step: 1.0, fine_step: 0.1, strip_step: 25.0,
        scope: Scope::GlobalAndLocal, bindings: &WHITES_B, interacts: &[Highlights, Exposure] },
    ControlSpec { id: Blacks, key: "basic.blacks", label: "Blacks", min: -100.0, max: 100.0, neutral: 0.0,
        units: "slider", step: 1.0, fine_step: 0.1, strip_step: 25.0,
        scope: Scope::GlobalAndLocal, bindings: &BLACKS_B, interacts: &[Shadows] },
    ControlSpec { id: Vibrance, key: "basic.vibrance", label: "Vibrance", min: -100.0, max: 100.0, neutral: 0.0,
        units: "slider", step: 1.0, fine_step: 0.1, strip_step: 25.0,
        scope: Scope::GlobalAndLocal, bindings: &VIBRANCE_B, interacts: &[Saturation] },
    ControlSpec { id: Saturation, key: "basic.saturation", label: "Saturation", min: -100.0, max: 100.0, neutral: 0.0,
        units: "slider", step: 1.0, fine_step: 0.1, strip_step: 25.0,
        scope: Scope::GlobalAndLocal, bindings: &SATURATION_B, interacts: &[Vibrance] },
    presence::spec(Texture, "basic.texture", "Texture"),
    presence::spec(Clarity, "basic.clarity", "Clarity"),
    presence::spec(Dehaze, "basic.dehaze", "Dehaze"),
    ControlSpec { scope: Scope::Global, ..presence::spec(Structure, "basic.structure", "Structure") },
];

const fn nf(module: &'static str, field: &'static str, default: f64, min: f64, max: f64, rule: Rule) -> NativeField {
    NativeField { module, field, default, min, max, rule }
}

/// Every native field written by a scalar control or by the WB group. Defaults are darktable 5.6.2 values
/// (exposure dossier, toneequal.c:171-185, colorbalancergb.c params).
pub static FIELDS: [NativeField; 19] = [
    nf("exposure", "exposure", 0.7, -18.0, 18.0, Rule::Exclusive),
    nf("colorbalancergb", "contrast", 0.0, -1.0, 1.0, Rule::Exclusive),
    nf("toneequal", "noise", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "ultra_deep_blacks", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "deep_blacks", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "blacks", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "shadows", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "midtones", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "highlights", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "whites", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("toneequal", "speculars", 0.0, -2.0, 2.0, Rule::SumClamped),
    nf("colorbalancergb", "vibrance", 0.0, -1.0, 1.0, Rule::Exclusive),
    nf("colorbalancergb", "saturation_global", 0.0, -1.0, 1.0, Rule::Exclusive),
    // WB group: owned jointly by Temp, Tint and the preset through one composer (wb.rs). The remaining WB
    // fields (illum_fluo, illum_led) are enum selectors written only for the matching presets.
    nf("channelmixerrgb", "illuminant", 10.0, 0.0, 10.0, Rule::Exclusive),
    nf("channelmixerrgb", "x", 0.333, 0.0, 1.0, Rule::Exclusive),
    nf("channelmixerrgb", "y", 0.333, 0.0, 1.0, Rule::Exclusive),
    nf("channelmixerrgb", "temperature", 5003.0, 1667.0, 25000.0, Rule::Exclusive),
    nf("channelmixerrgb", "illum_fluo", 0.0, 0.0, 10.0, Rule::Exclusive),
    nf("channelmixerrgb", "illum_led", 0.0, 0.0, 10.0, Rule::Exclusive),
];

pub fn spec(id: ControlId) -> &'static ControlSpec {
    &SPECS[idx(id)]
}

pub fn spec_by_key(key: &str) -> Option<&'static ControlSpec> {
    SPECS.iter().find(|s| s.key == key)
}

pub fn field(module: &str, name: &str) -> Option<&'static NativeField> {
    FIELDS.iter().find(|f| f.module == module && f.field == name)
}

fn idx(id: ControlId) -> usize {
    ALL.iter().position(|c| *c == id).unwrap()
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeWrite {
    pub module: &'static str,
    pub field: &'static str,
    pub value: f64,
}

/// Loaded values of every native field the controls own. Semantic 0 means "the loaded value": the caller reads
/// them from the engine once after load (`SemanticState::capture_baseline`). Before a capture they hold darktable
/// 5.6.2's documented module defaults, which are only a fallback (non-raw images and other workflows differ).
#[derive(Clone, Debug, PartialEq)]
pub struct Baseline {
    /// `exposure.exposure` as loaded (the scene-referred raw default is 0.7, but it is read, not assumed).
    pub exposure: f64,
    other: Vec<(&'static str, &'static str, f64)>,
}

impl Default for Baseline {
    fn default() -> Self {
        let exposure = FIELDS.iter().find(|f| f.module == "exposure").map_or(0.0, |f| f.default);
        let other = FIELDS
            .iter()
            .filter(|f| f.module != "exposure")
            .map(|f| (f.module, f.field, f.default))
            .chain(RenderingCharacter::ALL.iter().flat_map(|c| {
                c.params().iter().map(|p| (c.module(), p.field, p.neutral))
            }))
            .chain(mixer::baseline_keys())
            .chain(grading::fields().map(|field| (grading::MODULE, field, 0.0)))
            .collect();
        Self { exposure, other }
    }
}

impl Baseline {
    pub fn get(&self, module: &str, field: &str) -> f64 {
        if module == "exposure" && field == "exposure" {
            return self.exposure;
        }
        self.other
            .iter()
            .find(|(m, f, _)| *m == module && *f == field)
            .map_or(0.0, |x| x.2)
    }
    pub fn set(&mut self, module: &str, field: &str, value: f64) {
        if module == "exposure" && field == "exposure" {
            self.exposure = value;
        } else if let Some(x) = self.other.iter_mut().find(|(m, f, _)| *m == module && *f == field) {
            x.2 = value;
        }
    }
}

pub mod masks;

/// The temperature module's own params, as darktable stores them (`dt_iop_temperature_params_t` v4).
///
/// darktable's camera presets write here rather than into `channelmixerrgb`, so returning to As Shot has to put
/// these back. They are not in `FIELDS` because no semantic control owns them: the preset does.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TemperatureParams {
    pub gains: [f64; 4],
    pub preset: i32,
}

impl Default for TemperatureParams {
    fn default() -> Self {
        Self { gains: [1.0; 4], preset: TEMP_PRESET_AS_SHOT }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LookEdit {
    pub hash: [u8;32],
    pub cube: bool,
    /// Percentage. None uses the profile default.
    pub amount: Option<f32>,
    /// The camera profile that this look is made for, from the library, for
    /// the camera of this photo.
    #[serde(default)]
    pub base: Option<[u8;32]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LensOptions {
    #[serde(default)]
    pub automatic: bool,
    pub manual: bool,
    pub distortion: bool,
    pub fringing: bool,
    pub vignetting: bool,
}
impl Default for LensOptions {
    fn default() -> Self {
        Self {
            automatic: false,
            manual: false,
            distortion: true,
            fringing: true,
            vignetting: true,
        }
    }
}

/// Canonical semantic state: one value per control, the WB preset, and a version bumped on every change.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticState {
    pub mask_layers: Vec<masks::Layer>,
    sharpening: sharpening::Values,
    defringe: defringe::Values,
    hot_pixels: u8,
    ca: ca::ChromaticAberration,
    geometry: geometry::Edit,
    guides: Vec<geometry::Guide>,
    sharpening_preview: Option<sharpening::Control>,
    values: [f64; ALL.len()],
    mixer: [f64; mixer::COUNT],
    grades: [Option<Grade>; 3],
    wheel: Option<wheel_map::WheelEdit>,
    live: Option<grading::LiveGrade>,
    retouch: retouch::Retouch,
    effects: effects::Values,
    calibration: Calibration,
    noise: Noise,
    tone_curve: lx_grade::curve::Curves,
    character: RenderingCharacter,
    loaded_character: RenderingCharacter,
    rendering: BTreeMap<&'static str, f64>,
    pub wb_preset: WbPreset,
    /// As-shot illuminant chromaticity, read once per image from the engine (`channelmixerrgb.x/.y` after load).
    /// Needed only when Temp/Tint are non-zero. Defaults to D50 until the caller fills it.
    pub as_shot_xy: (f64, f64),
    /// The camera's daylight (D65) gains, read from `temperature` after load. This is darktable's "camera
    /// reference" (`temperature.c:1590-1594`) and the illuminant `channelmixerrgb` adapts away from.
    pub daylight_gains: [f64; 4],
    /// The `temperature` module params as loaded, so a camera preset can be undone exactly. darktable's presets
    /// write these and nothing else (`temperature.c:1835-1913`).
    pub temperature_baseline: TemperatureParams,
    /// The preset menu for this image's camera. The caller fills it from `wb_presets.json` and the camera
    /// matrix at load; the default is the camera-independent part (As Shot and the illuminants).
    pub wb_menu: WbMenu,
    /// Estimate supplied by an analysis step for the Auto preset; `None` makes Auto behave like As Shot.
    pub auto_xy: Option<(f64, f64)>,
    /// Whether Auto has been estimated for this photo. Fallback is remembered so opening does not try again.
    pub auto_wb: AutoWb,
    /// Loaded native values; semantic neutral = these (decisions 4 and 6).
    pub baseline: Baseline,
    copied_exposure_base: Option<f64>,
    copied_wb_base: Option<(f64, f64)>,
    pub look: Option<LookEdit>,
    pub lens_options: LensOptions,
    pub lens_name: String,
    pub lens_profile: Option<[u8; 32]>,
    pub camera_profile: Option<[u8; 32]>,
    pub camera_profile_curve: bool,
    version: u64,
}

impl Default for SemanticState {
    fn default() -> Self {
        Self {
            mask_layers: Vec::new(),
            sharpening: sharpening::Values::default(), sharpening_preview: None,
            defringe: defringe::Values::default(),
            hot_pixels: 0,
            ca: Default::default(),
            geometry: geometry::Edit::default(),
            guides: Vec::new(),
            values: [0.0; ALL.len()], mixer: [0.0; mixer::COUNT], grades: [None; 3], wheel: None, live: None, retouch: Default::default(), effects: Default::default(), calibration: Calibration::default(), noise: Noise::default(), tone_curve: Default::default(), character: RenderingCharacter::default(),
            loaded_character: RenderingCharacter::default(), rendering: BTreeMap::new(),
            wb_preset: WbPreset::AsShot, as_shot_xy: (0.34567, 0.35850),
            daylight_gains: [1.0; 4], temperature_baseline: TemperatureParams::default(),
            wb_menu: WbMenu::default(), auto_xy: None, auto_wb: AutoWb::NotEstimated,
            baseline: Baseline::default(), copied_exposure_base: None, copied_wb_base: None, look: None, lens_options: Default::default(), lens_name: String::new(), lens_profile: None, camera_profile: None, camera_profile_curve: false, version: 0,
        }
    }
}

impl SemanticState {
    pub fn get(&self, id: ControlId) -> f64 {
        self.values[idx(id)]
    }
    pub fn mixer(&self, id: MixerId) -> f64 {
        self.mixer[mixer::index(id)]
    }
    pub fn mixer_native(&self, id: MixerId) -> f64 {
        let spec = mixer::spec(id);
        mixer::native_value(self.baseline.get("colorequal", spec.field), self.mixer(id), &spec)
    }
    /// The interval with a native response, including the current setting if
    /// a loaded native baseline makes part of the slider range redundant.
    pub fn mixer_solve_bounds(&self, id: MixerId) -> [f64; 2] {
        let spec = mixer::spec(id);
        let loaded = self.baseline.get("colorequal", spec.field);
        let current = self.mixer(id);
        [
            ((spec.native_min - loaded) / spec.gain).max(spec.min).min(current),
            ((spec.native_max - loaded) / spec.gain).min(spec.max).max(current),
        ]
    }
    pub fn hue_shift(&self) -> f32 {
        self.baseline.get("colorequal", "hue_shift") as f32
    }
    pub fn same_mixer(&self, other: &Self) -> bool {
        self.mixer == other.mixer
    }
    pub fn mixer_edit_count(&self) -> i32 {
        mixer::IDS.iter().filter(|id| self.mixer(MixerId::new(id.band, id.channel)) != 0.0).count() as i32
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn character(&self) -> RenderingCharacter {
        self.character
    }
    pub fn set_character(&mut self, character: RenderingCharacter) {
        if self.character != character {
            self.character = character;
            self.version += 1;
        }
    }
    pub fn capture_character(&mut self, character: RenderingCharacter) {
        self.loaded_character = character;
        self.character = character;
    }
    pub fn mapper_enabled(&self, character: RenderingCharacter) -> bool {
        character == self.character
    }
    pub fn rendering_neutral(&self, p: &RenderingParam) -> f64 {
        self.baseline.get(p.character.module(), p.field)
    }
    pub fn rendering_value(&self, p: &RenderingParam) -> f64 {
        self.rendering.get(p.key).copied().unwrap_or_else(|| self.rendering_neutral(p))
    }
    /// Display range of a parameter, in the units the panel shows. AgX's pivot is
    /// shown in EV against the current black point and range (agx.c:1002-1018).
    pub fn rendering_display(&self, p: &RenderingParam) -> (f64, f64, f64) {
        (
            self.rendering_to_display(p, p.min),
            self.rendering_to_display(p, p.max),
            self.rendering_to_display(p, self.rendering_value(p)),
        )
    }

    /// A native value in the units the panel shows.
    pub fn rendering_to_display(&self, p: &RenderingParam, native: f64) -> f64 {
        if let (Some(black), Some(white)) = (
            RenderingCharacter::AgX.range_param("range_black_relative_ev"),
            RenderingCharacter::AgX.range_param("range_white_relative_ev"),
        ) && p.character == RenderingCharacter::AgX && p.field == "curve_pivot_x"
        {
            let black = self.rendering_value(black);
            let white = self.rendering_value(white);
            return black + native * (white - black);
        }
        native * p.display_factor + p.display_offset
    }

    /// Native value for a display value in the units the panel shows.
    pub fn rendering_from_display(&self, p: &RenderingParam, display: f64) -> f64 {
        if let (Some(black), Some(white)) = (
            RenderingCharacter::AgX.range_param("range_black_relative_ev"),
            RenderingCharacter::AgX.range_param("range_white_relative_ev"),
        ) && p.character == RenderingCharacter::AgX && p.field == "curve_pivot_x"
        {
            let black = self.rendering_value(black);
            let white = self.rendering_value(white);
            let range = white - black;
            return if range > 0.0 { (display - black) / range } else { p.neutral };
        }
        (display - p.display_offset) / p.display_factor
    }

    pub fn set_rendering(&mut self, p: &RenderingParam, value: f64) {
        // The bridge stores native floats and discrete choices. Canonicalize
        // before comparing to the loaded value so an exact reset stays neutral.
        if value.is_finite() {
            let v = value.clamp(p.min, p.max);
            let v = if p.choices.is_empty() { f64::from(v as f32) } else { v.round() };
            let previous = self.rendering_value(p);
            if previous != v {
                // The controls darktable's `gui_changed` couples to the exposure
                // range, reproduced so a dragged control does what the module's
                // does: the range scales and the pivot keeps its EV.
                let follow = (p.character == RenderingCharacter::AgX
                    && p.field == "range_black_relative_ev"
                    || p.character == RenderingCharacter::AgX
                        && p.field == "range_white_relative_ev")
                    .then(|| self.agx_pivot_ev())
                    .flatten();
                let scale = match (p.character, p.field) {
                    // agx.c:1781-1795: `ratio = (new - prev) / (prev + 1)`.
                    (RenderingCharacter::AgX, "dynamic_range_scaling") => {
                        Some((v - previous) / (previous + 1.0))
                    }
                    // filmicrgb.c:4642-4660: `ratio = (new - prev) / (prev + 100)`.
                    (RenderingCharacter::Filmic, "security_factor") => {
                        Some((v - previous) / (previous + 100.0))
                    }
                    _ => None,
                };
                self.store_rendering(p, v);
                if let Some((pivot, ev)) = follow {
                    self.follow_agx_pivot(pivot, ev);
                }
                if let Some(ratio) = scale {
                    self.scale_exposure_range(p.character, ratio);
                }
                if p.character == RenderingCharacter::Filmic && p.field=="grey_point_source" && v>0. && previous>0. {
                    let shift = (previous/v).log2();
                    for (name,delta) in [("black_point_source",-shift),("white_point_source",shift)] {
                        let q=p.character.param(name).unwrap();
                        self.store_rendering(q,(self.rendering_value(q)+delta).clamp(q.min,q.max) as f32 as f64);
                    }
                }
                if p.character == RenderingCharacter::Filmic && matches!(p.field,
                    "auto_hardness"|"security_factor"|"black_point_source"|"white_point_source"|"grey_point_source") {
                    let get = |field| self.rendering_value(p.character.param(field).unwrap()) as f32;
                    if get("auto_hardness") != 0. {
                        let black = get("black_point_source");
                        let power = (get("grey_point_target") / 100.).ln() /
                            (-black / (get("white_point_source") - black)).ln();
                        if power.is_finite() {
                            self.store_rendering(p.character.param("output_power").unwrap(),power.clamp(1.,10.) as f64);
                        }
                    }
                }
                self.version += 1;
            }
        }
    }

    /// Multiply the character's black and white relative exposure by `1 + ratio`,
    /// as the module's GUI does, keeping the pivot's EV.
    fn scale_exposure_range(&mut self, character: RenderingCharacter, ratio: f64) {
        let (Some(black), Some(white)) = (
            character.param("range_black_relative_ev").or_else(|| character.param("black_point_source")),
            character.param("range_white_relative_ev").or_else(|| character.param("white_point_source")),
        ) else { return };
        let follow = (character == RenderingCharacter::AgX).then(|| self.agx_pivot_ev()).flatten();
        let factor = 1.0 + ratio;
        let old_black = self.rendering_value(black);
        let old_white = self.rendering_value(white);
        let new_black = f64::from((old_black * factor) as f32).clamp(black.min, black.max);
        let new_white = f64::from((old_white * factor) as f32).clamp(white.min, white.max);
        if new_black == old_black && new_white == old_white {
            return;
        }
        self.store_rendering(black, new_black);
        self.store_rendering(white, new_white);
        if let Some((pivot, ev)) = follow {
            self.follow_agx_pivot(pivot, ev);
        }
    }

    fn store_rendering(&mut self, p: &RenderingParam, v: f64) {
        if f64::from(self.rendering_neutral(p) as f32) == v {
            self.rendering.remove(p.key);
        } else {
            self.rendering.insert(p.key, v);
        }
    }

    /// Store a value verbatim, without the panel's `gui_changed` couplings.
    /// Copy/paste and catalogue loading use this: the reference copies its params
    /// struct as bytes, so a pasted character must reproduce the source exactly
    /// rather than re-deriving the pivot or the exposure range.
    pub fn set_rendering_verbatim(&mut self, p: &RenderingParam, value: f64) {
        if !value.is_finite() {
            return;
        }
        let v = value.clamp(p.min, p.max);
        let v = if p.choices.is_empty() { f64::from(v as f32) } else { v.round() };
        if self.rendering_value(p) != v {
            self.store_rendering(p, v);
            self.version += 1;
        }
    }

    /// The AgX pivot and its EV in the current exposure range, when the edited
    /// parameter is one of the three the module recomputes the pivot for.
    fn agx_pivot_ev(&self) -> Option<(&'static RenderingParam, f64)> {
        let character = RenderingCharacter::AgX;
        let pivot = character.range_param("curve_pivot_x")?;
        let black = self.rendering_value(character.range_param("range_black_relative_ev")?);
        let white = self.rendering_value(character.range_param("range_white_relative_ev")?);
        Some((pivot, black + self.rendering_value(pivot) * (white - black)))
    }

    /// Clamp a preserved pivot EV into the new range and store the fraction.
    fn follow_agx_pivot(&mut self, pivot: &'static RenderingParam, ev: f64) {
        let character = RenderingCharacter::AgX;
        let Some(black) = character.range_param("range_black_relative_ev") else { return };
        let Some(white) = character.range_param("range_white_relative_ev") else { return };
        let black = self.rendering_value(black);
        let white = self.rendering_value(white);
        let range = white - black;
        if range <= 0.0 {
            return;
        }
        let clamped = ev.clamp(black, white);
        let native = f64::from(((clamped - black) / range) as f32).clamp(pivot.min, pivot.max);
        self.store_rendering(pivot, native);
    }
    pub fn reset_rendering(&mut self, p: &RenderingParam) {
        if self.rendering.remove(p.key).is_some() {
            self.version += 1;
        }
    }
    pub fn same_rendering(&self, other: &Self) -> bool {
        self.character == other.character && self.rendering == other.rendering
    }
    /// Character switches plus mapper parameters that differ from the loaded value.
    pub fn rendering_edit_count(&self) -> i32 {
        (self.character != self.loaded_character) as i32 + self.rendering.len() as i32
    }
    /// Absolute set, clamped to the display range. Non-finite input is ignored.
    pub fn set(&mut self, id: ControlId, value: f64) {
        if !value.is_finite() {
            return;
        }
        let s = spec(id);
        let v = value.clamp(s.min, s.max);
        if self.values[idx(id)] != v {
            self.values[idx(id)] = v;
            self.version += 1;
        }
    }
    pub fn adjust(&mut self, id: ControlId, delta: f64) {
        self.set(id, self.get(id) + delta);
    }
    /// Select a preset and step through the camera's fine-tune range when the menu row has one, which is what
    /// darktable's preset slider does (`temperature.c:1808-1913`).
    pub fn set_preset(&mut self, p: WbPreset) {
        if self.wb_preset != p || self.copied_wb_base.is_some() {
            self.wb_preset = p;
            self.copied_wb_base = None;
            self.version += 1;
        }
    }

    /// True when Auto is selected and this photo has never recorded an estimate or a fallback.
    pub fn needs_auto_estimate(&self) -> bool {
        self.wb_preset == WbPreset::Auto && self.auto_wb == AutoWb::NotEstimated
    }

    /// Store the Auto illuminant. `None` makes Auto behave like As Shot.
    pub fn set_auto_xy(&mut self, xy: Option<(f64, f64)>) {
        let outcome = if xy.is_some() { AutoWb::Estimated } else { AutoWb::NotEstimated };
        if self.auto_xy != xy || self.auto_wb != outcome {
            self.auto_xy = xy;
            self.auto_wb = outcome;
            self.version += 1;
        }
    }

    /// Record a finished Auto estimate, including a remembered fallback to As Shot.
    pub fn set_auto_outcome(&mut self, xy: Option<(f64, f64)>, fallback: bool) {
        let outcome = if fallback {
            AutoWb::FellBack
        } else if xy.is_some() {
            AutoWb::Estimated
        } else {
            AutoWb::NotEstimated
        };
        let xy = if fallback { None } else { xy };
        if self.auto_xy != xy || self.auto_wb != outcome {
            self.auto_xy = xy;
            self.auto_wb = outcome;
            self.version += 1;
        }
    }

    /// Clear any stored Auto outcome so the next Auto choice estimates afresh.
    pub fn clear_auto_outcome(&mut self) {
        if self.auto_xy.is_some() || self.auto_wb != AutoWb::NotEstimated {
            self.auto_xy = None;
            self.auto_wb = AutoWb::NotEstimated;
            self.version += 1;
        }
    }

    /// Move the fine-tune value of the selected camera preset, keeping its menu row.
    /// `None` when the selection is not a fine-tunable camera preset at that end of its range.
    pub fn tune_preset(&mut self, delta: i32) -> Option<WbPreset> {
        let index = self.wb_menu.position(&self.wb_preset)?;
        let next = self.wb_menu.choice(index)?.tuned(delta)?;
        self.set_preset(next.clone());
        Some(next)
    }
    pub fn set_mixer(&mut self, id: MixerId, value: f64) {
        if !value.is_finite() {
            return;
        }
        let s = mixer::spec(id);
        let v = value.clamp(s.min, s.max);
        let i = mixer::index(id);
        if self.mixer[i] != v {
            self.mixer[i] = v;
            self.version += 1;
        }
    }
    pub fn reset(&mut self, id: ControlId) {
        self.set(id, spec(id).neutral);
        if id == Exposure && self.copied_exposure_base.take().is_some() {
            self.version += 1;
        }
    }
    pub fn white_setting(&self) -> WhiteSetting {
        WhiteSetting { preset: self.wb_preset.clone(), temp: self.get(Temp), tint: self.get(Tint),
            copied: self.copied_wb_base, auto: self.auto_wb.clone(), xy: self.auto_xy }
    }

    pub fn restore_white(&mut self, setting: WhiteSetting) {
        self.set_preset(setting.preset);
        self.set(Temp, setting.temp);
        self.set(Tint, setting.tint);
        self.copied_wb_base = setting.copied;
        self.auto_wb = setting.auto;
        self.auto_xy = setting.xy;
    }

    pub fn camera_white(&self) -> bool {
        self.wb_preset == WbPreset::AsShot && self.copied_wb_base.is_none()
            && self.get(Temp) == 0.0 && self.get(Tint) == 0.0
    }

    /// Temp, Tint and the preset together.
    pub fn reset_wb(&mut self) {
        self.reset(Temp);
        self.reset(Tint);
        self.set_preset(WbPreset::AsShot);
    }
    pub fn set_look(&mut self, mut look: Option<LookEdit>) {
        if let Some(l)=&mut look {l.amount=l.amount.filter(|v|v.is_finite()).map(|v|v.clamp(0.,200.));}
        if self.look!=look {self.look=look;self.version+=1;}
    }
    pub fn set_lens_options(&mut self, options: LensOptions) {
        if self.lens_options!=options {self.lens_options=options;self.version+=1;}
    }
    pub fn set_lens_profile(&mut self, hash: Option<[u8; 32]>) {
        if self.lens_profile != hash {
            self.lens_profile = hash;
            self.version += 1;
        }
    }
    pub fn set_camera_profile(&mut self, hash: Option<[u8; 32]>) {
        if self.camera_profile != hash {
            self.camera_profile = hash;
            self.camera_profile_curve = hash.is_some();
            self.version += 1;
        }
    }
    pub fn set_camera_profile_curve(&mut self, enabled: bool) {
        let enabled = enabled && self.camera_profile.is_some();
        if self.camera_profile_curve != enabled {
            self.camera_profile_curve = enabled;
            self.version += 1;
        }
    }
    pub fn reset_all(&mut self) {
        self.set_retouch(Default::default());
        self.set_effects(Default::default());
        self.set_calibration(Calibration::default());
        self.set_noise(Noise::default());
        self.set_tone_curve(Default::default());
        self.set_look(None);
        self.set_lens_options(Default::default());
        self.set_lens_profile(None);
        self.set_camera_profile(None);
        self.set_geometry(geometry::Edit::default());
        self.set_perspective_guides(Vec::new());
        for id in ALL {
            self.reset(id);
        }
        for id in sharpening::Control::ALL {
            self.set_sharpening(id, id.default_value());
        }
        for id in mixer::IDS {
            self.set_mixer(id, 0.0);
        }
        self.set_preset(WbPreset::AsShot);
        for range in GradeRange::ALL { self.reset_grade(range); }
        self.set_live_grade(Default::default());
        self.set_hot_pixels(0);
        self.set_chromatic_aberration(Default::default());
        self.clear_defringe();
    }
    pub fn is_neutral(&self) -> bool {
        self.retouch.patches.is_empty() && self.effects.is_default() && self.calibration == Calibration::default() && self.noise == Noise::default() && self.tone_curve == Default::default() && self.look.is_none() && self.lens_profile.is_none() && self.camera_profile.is_none() && ALL.iter().all(|id| self.get(*id) == spec(*id).neutral)
            && self.sharpening.is_default()
            && self.defringe.is_default()
            && self.hot_pixels == 0
            && self.ca.is_default()
            && self.geometry.is_default() && self.guides.is_empty()
            && self.mixer.iter().all(|v| *v == 0.0)
            && self.wb_preset == WbPreset::AsShot
            && self.copied_exposure_base.is_none() && self.copied_wb_base.is_none()
            && self.character == self.loaded_character
            && self.rendering.is_empty()
            && self.grades.iter().all(Option::is_none)
    }

    /// Read the loaded native values once after load (`read(module, field)` is typically `Engine::get_param(..).ok()`).
    /// Fields the engine does not have yet (modules not in history) keep their documented defaults. Also fills
    /// `as_shot_xy` from `channelmixerrgb.x/.y` when present. Does not change the version or any control.
    pub fn capture_baseline(&mut self, mut read: impl FnMut(&str, &str) -> Option<f64>) {
        for f in FIELDS.iter() {
            if let Some(v) = read(f.module, f.field) {
                self.baseline.set(f.module, f.field, v);
            }
        }
        for c in RenderingCharacter::ALL {
            for p in c.params() {
                if let Some(v) = read(c.module(), p.field) {
                    self.baseline.set(c.module(), p.field, v);
                }
            }
        }
        for (module, field, _) in mixer::baseline_keys() {
            if let Some(v) = read(module, field) {
                self.baseline.set(module, field, v);
            }
        }
        for field in grading::fields() {
            if let Some(value) = read(grading::MODULE, field) {
                self.baseline.set(grading::MODULE, field, value);
            }
        }
        if let (Some(x), Some(y)) = (read("channelmixerrgb", "x"), read("channelmixerrgb", "y")) {
            self.as_shot_xy = (x, y);
        }
        let gains: Option<[f64; 4]> = ["red", "green", "blue", "various"]
            .iter()
            .map(|field| read("temperature", field))
            .collect::<Option<Vec<_>>>()
            .and_then(|values| values.try_into().ok());
        let preset = read("temperature", "preset");
        if let (Some(gains), Some(preset)) = (gains, preset) {
            self.temperature_baseline = TemperatureParams { gains, preset: preset as i32 };
        }
    }

    fn scalar_value(&self, f: &NativeField) -> f64 {
        let base = if f.module == "exposure" {
            self.copied_exposure_base.unwrap_or(self.baseline.exposure)
        } else {
            self.baseline.get(f.module, f.field)
        };
        let (mut sum, mut value) = (0.0, base);
        for s in &SPECS {
            for bd in s.bindings.iter().filter(|bd| bd.module == f.module && bd.field == f.field) {
                let v = self.get(s.id);
                match bd.transfer {
                    Lin(g) => sum += g * v,
                    Log2Scale(p) => value = base * (p * v).exp2(),
                }
            }
        }
        (value + sum).clamp(f.min, f.max)
    }

    fn scalar_active(&self, f: &NativeField) -> bool {
        (f.module == "exposure" && self.copied_exposure_base.is_some()) || SPECS.iter().any(|s| {
            self.get(s.id) != s.neutral && s.bindings.iter().any(|bd| bd.module == f.module && bd.field == f.field)
        })
    }

    /// Deterministic composition from canonical state alone. Only fields owned by a non-neutral control are
    /// written, so neutral leaves the loaded state untouched (decision 6): neutral composes no writes at all.
    /// Moving a control back to neutral must restore the loaded value: use [`Self::compose_restoring`].
    pub fn compose(&self) -> Vec<NativeWrite> {
        let mut out = Vec::new();
        for f in FIELDS.iter().filter(|f| f.module != "channelmixerrgb") {
            if self.scalar_active(f) {
                out.push(NativeWrite { module: f.module, field: f.field, value: self.scalar_value(f) });
            }
        }
        out.extend(self.wb_writes());
        out.extend(self.rendering_writes(false));
        out.extend(self.mixer_writes(false));
        out.extend(self.grade_writes(false));
        out
    }

    fn mixer_writes(&self, all: bool) -> Vec<NativeWrite> {
        mixer::IDS.iter().filter_map(|id| {
            let semantic = self.mixer(*id);
            let spec = mixer::spec(*id);
            if !all && semantic == spec.neutral {
                return None;
            }
            Some(NativeWrite {
                module: "colorequal",
                field: spec.field,
                value: self.mixer_native(*id),
            })
        }).collect()
    }

    fn rendering_writes(&self, all: bool) -> impl Iterator<Item = NativeWrite> + '_ {
        RenderingCharacter::ALL.into_iter().flat_map(move |c| {
            c.params().iter().filter_map(move |p| {
                let value = if all { self.rendering_value(p) } else { *self.rendering.get(p.key)? };
                Some(NativeWrite { module: c.module(), field: p.field, value })
            })
        })
    }

    /// Every owned field, neutral ones at their baseline value (the old "full" composition; for tests and tools).
    pub fn compose_all(&self) -> Vec<NativeWrite> {
        let mut out: Vec<NativeWrite> = FIELDS
            .iter()
            .filter(|f| f.module != "channelmixerrgb")
            .map(|f| NativeWrite { module: f.module, field: f.field, value: self.scalar_value(f) })
            .collect();
        let wb = self.wb_writes();
        for f in FIELDS.iter().filter(|f| f.module == "channelmixerrgb") {
            match wb.iter().find(|w| w.field == f.field) {
                Some(w) => out.push(w.clone()),
                None => out.push(NativeWrite { module: f.module, field: f.field, value: self.baseline.get(f.module, f.field) }),
            }
        }
        out.extend(self.rendering_writes(true));
        out.extend(self.mixer_writes(true));
        out.extend(self.grade_writes(true));
        out
    }

    /// `compose()` plus the baseline value for every field that an earlier call wrote (tracked in `applied`) and
    /// that is now neutral again, so returning a control to neutral puts the loaded value back exactly.
    /// A field that was never written is never touched.
    pub fn compose_restoring(&self, applied: &mut Vec<(&'static str, &'static str)>) -> Vec<NativeWrite> {
        let mut out = self.compose();
        for w in &out {
            if !applied.contains(&(w.module, w.field)) {
                applied.push((w.module, w.field));
            }
        }
        for &(m, f) in applied.iter() {
            if !out.iter().any(|w| w.module == m && w.field == f) {
                out.push(NativeWrite { module: m, field: f, value: self.loaded_value(m, f) });
            }
        }
        out
    }

    /// The value a field had when the image was loaded, for the restore path.
    fn loaded_value(&self, module: &str, field: &str) -> f64 {
        match (module, field) {
            ("temperature", "red") => self.temperature_baseline.gains[0],
            ("temperature", "green") => self.temperature_baseline.gains[1],
            ("temperature", "blue") => self.temperature_baseline.gains[2],
            ("temperature", "various") => self.temperature_baseline.gains[3],
            ("temperature", "preset") => f64::from(self.temperature_baseline.preset),
            _ => self.baseline.get(module, field),
        }
    }

    /// Modules that carry a non-neutral contribution and must be enabled (others may be left as they are).
    pub fn required_modules(&self) -> Vec<&'static str> {
        let mut mods: Vec<&'static str> = Vec::new();
        let mut add = |m: &'static str| {
            if !mods.contains(&m) {
                mods.push(m);
            }
        };
        for s in SPECS.iter().filter(|s| self.get(s.id) != s.neutral) {
            if matches!(s.id, Temp | Tint) {
                add("channelmixerrgb");
            }
            for bd in s.bindings {
                add(bd.module);
            }
        }
        if self.copied_exposure_base.is_some() {
            add("exposure");
        }
        if self.wb_preset.is_temperature() || self.copied_wb_base.is_some() {
            // darktable's camera presets and camera reference run in the temperature module, which must be
            // enabled for its coefficients to reach the pipe (`temperature.c:718-722`).
            add("temperature");
        }
        let shifted = self.get(Temp) != 0.0 || self.get(Tint) != 0.0;
        if (self.wb_preset != WbPreset::AsShot && !self.wb_preset.is_temperature())
            || self.copied_wb_base.is_some()
            || (self.wb_preset.is_temperature() && shifted)
        {
            add("channelmixerrgb");
        }
        if self.mixer.iter().any(|v| *v != 0.0) {
            add("colorequal");
        }
        if self.grades.iter().any(Option::is_some) { add(grading::MODULE); }
        add(self.character.module());
        mods
    }
}

/// Session-only side of the As Shot switch. No history, masks or profile data.
#[derive(Clone)]
pub struct WhiteSetting {
    preset: WbPreset,
    temp: f64,
    tint: f64,
    copied: Option<(f64,f64)>,
    auto: AutoWb,
    xy: Option<(f64,f64)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum NoiseMode {
    #[default]
    Off,
    Profiled,
    Ai,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Noise {
    /// Fast, Balanced, Best.
    pub tier: u8,
    /// Percentage points in hundredths, so the ISO seed survives a round trip.
    pub ai_luma: Option<u16>,
    pub ai_color: u8,
    pub mode: NoiseMode,
    pub luminance: u8,
    pub color: u8,
}

impl Default for Noise {
    fn default() -> Self {
        Self { mode: NoiseMode::Off, tier: 1, ai_luma: None, ai_color: 100, luminance: 50, color: 50 }
    }
}

impl SemanticState {
    pub fn noise(&self) -> Noise { self.noise }

    pub fn set_noise(&mut self, mut noise: Noise) {
        noise.tier = noise.tier.min(2);
        noise.ai_luma = noise.ai_luma.map(|s| s.min(10000));
        noise.ai_color = noise.ai_color.min(100);
        noise.luminance = noise.luminance.min(100);
        noise.color = noise.color.min(100);
        if self.noise != noise {
            self.noise = noise;
            self.version += 1;
        }
    }
}

impl SemanticState {
    /// 0 off, 1 normal, 2 permissive.
    pub fn hot_pixels(&self) -> u8 { self.hot_pixels }
    pub fn set_hot_pixels(&mut self, mode: u8) {
        if mode <= 2 && self.hot_pixels != mode {
            self.hot_pixels = mode;
            self.version += 1;
        }
    }
    pub fn sensor_corrections(&self) -> (bool,u8) { (self.ca.raw,self.hot_pixels) }
}
