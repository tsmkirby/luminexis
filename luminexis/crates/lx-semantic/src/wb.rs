//! White balance group: the preset plus Temp/Tint, composed into `temperature` or `channelmixerrgb`.
//!
//! darktable's temperature module (`temperature.c`) offers "as shot", "camera reference" (D65) and the
//! per-camera presets from `wb_presets.json` (`temperature.c:1662-1679`, `745-810`). Choosing one of those
//! writes the four gains and the combo position into `temperature` and nothing else
//! (`temperature.c:1810-1913`); `channelmixerrgb` then derives its adaptation from the gains temperature
//! publishes (`channelmixerrgb.c:615-646`).
//!
//! The scene-referred raw default leaves `temperature` at "as shot to reference" (`temperature.c:1177`) and does
//! the adaptation in `channelmixerrgb` (`channelmixerrgb.c:3862-3906`), so our own illuminant entries write there.
//! `AsShot` at Temp = Tint = 0 writes nothing. `Auto` writes nothing only while
//! no estimate is stored; with an estimate it writes that illuminant as custom xy.

use serde::{Deserialize, Serialize};

use crate::NativeWrite;

/// `temperature.c:59-64`. Only `AS_SHOT` and `D65` are reachable from this layer; the point of carrying the
/// position is that the pipe treats `D65_LATE` differently (`colorin.c:652`, `raw_prefix.rs:99`), so a preset
/// must never be mistaken for it.
pub const TEMP_PRESET_AS_SHOT: i32 = 0;
pub const TEMP_PRESET_D65: i32 = 3;

/// One camera preset from darktable's `wb_presets.json`, at one fine-tune value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameraWb {
    /// Matching key: the lower-cased name darktable compares (`wb_presets.c:246`).
    pub name: String,
    /// The menu spelling from the data file.
    pub label: String,
    /// The fine-tune value the data file's `tuning` column holds.
    pub tuning: i32,
    /// darktable's combo row: `DT_IOP_NUM_OF_STD_TEMP_PRESETS` + the camera-menu index (`temperature.c:800-804`).
    pub position: i32,
    /// Gains written into `temperature.red/green/blue/various`, green normalised to 1.
    pub gains: [f64; 4],
    /// Chromaticity of this preset's white point, used only when Temp/Tint shift it.
    pub xy: (f64, f64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WbPreset {
    AsShot,
    Auto,
    /// darktable's "camera reference": the camera's daylight (D65) multipliers, green normalised. The gains
    /// travel with the preset because they come from the camera matrix, which this layer never sees.
    CameraReference { gains: [f64; 4] },
    A,
    D50,
    D55,
    D65,
    D75,
    E,
    F2,
    F7,
    F11,
    LedB5,
    /// A camera preset from `wb_presets.json` (Daylight, Cloudy, Shade, ...).
    Camera(CameraWb),
    /// Measured scene illuminant, independent of the receiving camera.
    Picked(f64, f64),
}

/// Our own illuminant section, in menu order. darktable's combo starts with five fixed rows
/// (`temperature.c:1662-1679`); "from image area" and "user modified" have no counterpart here, so our own
/// section keeps Auto and the illuminants, and the camera rows sit between them and As Shot.
pub const PRESETS: [WbPreset; 11] = [
    WbPreset::Auto,
    WbPreset::A,
    WbPreset::D50,
    WbPreset::D55,
    WbPreset::D65,
    WbPreset::D75,
    WbPreset::E,
    WbPreset::F2,
    WbPreset::F7,
    WbPreset::F11,
    WbPreset::LedB5,
];

/// The camera-independent presets a drawn mask layer can apply locally, in the order the mask panel has always
/// shown them. A layer writes a duplicate `channelmixerrgb` instance, so the camera presets (which live in the
/// temperature module) are not offered there. The order is part of the stored layer format.
pub const MASK_PRESETS: [WbPreset; 12] = [
    WbPreset::AsShot,
    WbPreset::Auto,
    WbPreset::A,
    WbPreset::D50,
    WbPreset::D55,
    WbPreset::D65,
    WbPreset::D75,
    WbPreset::E,
    WbPreset::F2,
    WbPreset::F7,
    WbPreset::F11,
    WbPreset::LedB5,
];

impl WbPreset {
    pub fn label(&self) -> &str {
        match self {
            Self::AsShot => "As Shot",
            Self::Auto => "Auto",
            Self::Picked(..) => "Picked",
            Self::CameraReference { .. } => "Camera reference",
            Self::A => "A (incandescent)",
            Self::D50 => "D50",
            Self::D55 => "D55",
            Self::D65 => "D65",
            Self::D75 => "D75",
            Self::E => "E (equi-energy)",
            Self::F2 => "F2 (cool white fluorescent)",
            Self::F7 => "F7 (D65 simulator)",
            Self::F11 => "F11 (narrow-band 4000 K)",
            Self::LedB5 => "LED B5",
            Self::Camera(wb) => &wb.label,
        }
    }

    /// The row text. A camera preset shows its fine-tune value, which darktable puts on a separate slider
    /// (`temperature.c:1352`).
    pub fn display(&self) -> String {
        match self {
            Self::Camera(wb) if wb.tuning != 0 => format!("{} {:+#}", wb.label, wb.tuning),
            other => other.label().to_string(),
        }
    }

    /// True for the presets darktable applies through the temperature module's own coefficients.
    pub fn is_temperature(&self) -> bool {
        matches!(self, Self::CameraReference { .. } | Self::Camera(_))
    }

    /// The gains the temperature module must hold, when this preset owns them: `(gains, combo position)`.
    pub fn temperature_gains(&self) -> Option<([f64; 4], i32)> {
        match self {
            Self::CameraReference { gains } => Some((*gains, TEMP_PRESET_D65)),
            Self::Camera(wb) => Some((wb.gains, wb.position)),
            _ => None,
        }
    }

    /// `(illuminant enum, daylight temperature, fluo index, led index)`: illuminants.h:28-36, 45-67.
    fn native(&self) -> (f64, Option<f64>, Option<f64>, Option<f64>) {
        match self {
            Self::AsShot | Self::Auto | Self::Picked(..) => (10.0, None, None, None),
            Self::A => (1.0, None, None, None),
            Self::D50 => (0.0, None, None, None),
            Self::D55 => (2.0, Some(5500.0), None, None),
            Self::D65 => (2.0, Some(6504.0), None, None),
            Self::D75 => (2.0, Some(7500.0), None, None),
            Self::E => (3.0, None, None, None),
            Self::F2 => (4.0, None, Some(1.0), None),
            Self::F7 => (4.0, None, Some(6.0), None),
            Self::F11 => (4.0, None, Some(10.0), None),
            Self::LedB5 => (5.0, None, None, Some(4.0)),
            // Unreachable: the temperature presets return from `compose_wb` before the illuminant is resolved.
            Self::CameraReference { .. } | Self::Camera(_) => (10.0, None, None, None),
        }
    }

    /// Chromaticity of the preset illuminant, from the tables darktable uses (illuminants.h:86-116, 245-312).
    pub fn xy(&self, as_shot: (f64, f64), auto: Option<(f64, f64)>) -> (f64, f64) {
        match self {
            Self::AsShot => as_shot,
            Self::Picked(x, y) => (*x, *y),
            Self::Auto => auto.unwrap_or(as_shot),
            // A D65-referenced image sits on the daylight locus at 6504 K.
            Self::CameraReference { .. } => daylight_xy(6504.0),
            Self::A => (0.44757, 0.40745),
            Self::D50 => (0.34567, 0.35850),
            Self::D55 => daylight_xy(5500.0),
            Self::D65 => daylight_xy(6504.0),
            Self::D75 => daylight_xy(7500.0),
            Self::E => (1.0 / 3.0, 1.0 / 3.0),
            Self::F2 => (0.37208, 0.37529),
            Self::F7 => (0.31292, 0.32933),
            Self::F11 => (0.38052, 0.37713),
            Self::LedB5 => (0.3118, 0.3236),
            Self::Camera(wb) => wb.xy,
        }
    }
}

/// One fine-tune value of a camera preset group: the tuning the data file holds, its gains and its white point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WbTuning {
    pub tuning: i32,
    pub gains: [f64; 4],
    pub xy: (f64, f64),
}

/// A camera preset row as the pipeline resolves it, before this layer attaches menu positions.
#[derive(Clone, Debug, PartialEq)]
pub struct WbRow {
    pub name: String,
    pub label: String,
    /// The value darktable's fine-tune slider rests on (`no_ft_pos`, temperature.c:1908).
    pub default_tuning: i32,
    pub tunings: Vec<WbTuning>,
}

/// A menu row: the preset it selects and, for a fine-tunable camera preset, every tuning darktable offers
/// (`temperature.c:1258-1266`, `1898-1910`).
#[derive(Clone, Debug, PartialEq)]
pub struct WbChoice {
    pub label: String,
    pub preset: WbPreset,
    pub tunings: Vec<WbTuning>,
}

impl WbChoice {
    /// The tuning darktable's slider rests on (`no_ft_pos`, temperature.c:1908).
    pub fn default_tuning(&self) -> Option<&WbTuning> {
        let current = match &self.preset {
            WbPreset::Camera(wb) => wb.tuning,
            _ => return None,
        };
        self.tunings.iter().find(|t| t.tuning == current).or_else(|| self.tunings.first())
    }

    /// The preset at the next/previous fine-tune value. `None` when this row is not fine-tunable or the end of
    /// the range is reached, so a caller can fall back to stepping the menu.
    pub fn tuned(&self, delta: i32) -> Option<WbPreset> {
        let WbPreset::Camera(wb) = &self.preset else { return None };
        let index = self.tunings.iter().position(|t| t.tuning == wb.tuning)?;
        let next = index as i32 + delta;
        let tuning = self.tunings.get(usize::try_from(next).ok()?)?;
        Some(WbPreset::Camera(CameraWb {
            tuning: tuning.tuning,
            gains: tuning.gains,
            xy: tuning.xy,
            ..wb.clone()
        }))
    }
}

/// The preset menu for one loaded camera, in darktable's order: As Shot, Camera reference, the camera's own
/// presets from `wb_presets.json`, then our illuminant section.
#[derive(Clone, Debug, PartialEq)]
pub struct WbMenu {
    choices: Vec<WbChoice>,
}

impl Default for WbMenu {
    fn default() -> Self {
        Self::build(Vec::new(), None)
    }
}

impl WbMenu {
    /// `camera` is the camera's own rows in file order (darktable's `_generate_preset_combo`), `reference` the
    /// camera's daylight gains when the camera matrix allows them (darktable's `_calculate_bogus_daylight_wb`).
    pub fn build(camera: Vec<WbChoice>, reference: Option<[f64; 4]>) -> Self {
        let mut choices = vec![WbChoice {
            label: WbPreset::AsShot.label().to_string(),
            preset: WbPreset::AsShot,
            tunings: Vec::new(),
        }];
        if let Some(gains) = reference {
            choices.push(WbChoice {
                label: WbPreset::CameraReference { gains }.label().to_string(),
                preset: WbPreset::CameraReference { gains },
                tunings: Vec::new(),
            });
        }
        choices.extend(camera);
        for preset in PRESETS {
            choices.push(WbChoice { label: preset.label().to_string(), preset, tunings: Vec::new() });
        }
        Self { choices }
    }

    /// Build from a plain row list, one entry per camera preset: `(name, label, default tuning, tunings)`.
    ///
    /// The gains darktable writes are the file's channel multipliers, green already 1
    /// (`wb_presets.c:256-265`), so a row carries them verbatim. `position` is the combo index darktable
    /// assigns (`DT_IOP_NUM_OF_STD_TEMP_PRESETS` + the row's menu index, temperature.c:800-804), which keeps a
    /// preset from ever colliding with `DT_IOP_TEMP_D65_LATE`.
    pub fn from_rows(rows: Vec<WbRow>, reference: Option<[f64; 4]>) -> Self {
        let first_row = if reference.is_some() { 2 } else { 1 };
        let camera = rows
            .into_iter()
            .enumerate()
            .map(|(index, row)| {
                let name = row.name.clone();
                let label = row.label.clone();
                let camera_wb = |entry: &WbTuning| CameraWb {
                    name: name.clone(),
                    label: label.clone(),
                    tuning: entry.tuning,
                    position: 5 + (first_row + index) as i32,
                    gains: entry.gains,
                    xy: entry.xy,
                };
                let default = row
                    .tunings
                    .iter()
                    .find(|entry| entry.tuning == row.default_tuning)
                    .or_else(|| row.tunings.first())
                    .cloned();
                let tunings = row.tunings.clone();
                match default {
                    Some(default) => WbChoice {
                        label: row.label,
                        preset: WbPreset::Camera(camera_wb(&default)),
                        tunings,
                    },
                    // A row with no tunings cannot be selected; darktable's data has none.
                    None => WbChoice { label: row.label, preset: WbPreset::AsShot, tunings: Vec::new() },
                }
            })
            .collect();
        Self::build(camera, reference)
    }

    pub fn choices(&self) -> &[WbChoice] {
        &self.choices
    }

    /// A menu rebuilt from stored rows (see `stored_edit`).
    pub fn from_choices(choices: Vec<WbChoice>) -> Self {
        Self { choices }
    }

    pub fn labels(&self) -> Vec<String> {
        self.choices.iter().map(|c| c.preset.display()).collect()
    }

    pub fn len(&self) -> usize {
        self.choices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.choices.is_empty()
    }

    /// The row that selects `preset`, matched on the preset itself so a fine-tune value keeps its row.
    pub fn position(&self, preset: &WbPreset) -> Option<usize> {
        self.choices.iter().position(|c| &c.preset == preset).or_else(|| {
            let WbPreset::Camera(wb) = preset else { return None };
            self.choices.iter().position(|c| match &c.preset {
                WbPreset::Camera(row) => row.name == wb.name,
                _ => false,
            })
        })
    }

    pub fn choice(&self, index: usize) -> Option<&WbChoice> {
        self.choices.get(index)
    }

    /// The next menu row after `preset`, wrapping.
    pub fn step(&self, preset: &WbPreset, delta: i32) -> Option<&WbPreset> {
        let n = self.choices.len() as i32;
        if n == 0 {
            return None;
        }
        let current = self.position(preset).unwrap_or(0) as i32;
        self.choices.get((current + delta).rem_euclid(n) as usize).map(|c| &c.preset)
    }
}

/// illuminants.h:138-153 (valid 4000-25000 K).
pub fn daylight_xy(t: f64) -> (f64, f64) {
    let x = if t <= 7000.0 {
        ((-4.6070e9 / t + 2.9678e6) / t + 0.09911e3) / t + 0.244063
    } else {
        ((-2.0064e9 / t + 1.9018e6) / t + 0.24748e3) / t + 0.237040
    };
    (x, (-3.0 * x + 2.87) * x - 0.275)
}

/// illuminants.h:157-177 (valid 1667-25000 K; input is clamped).
pub fn blackbody_xy(t: f64) -> (f64, f64) {
    let t = t.clamp(1667.0, 25000.0);
    let x = if t <= 4000.0 {
        ((-0.2661239e9 / t - 0.2343589e6) / t + 0.8776956e3) / t + 0.179910
    } else {
        ((-3.0258469e9 / t + 2.1070379e6) / t + 0.2226347e3) / t + 0.240390
    };
    let y = if t <= 2222.0 {
        ((-1.1063814 * x - 1.34811020) * x + 2.18555832) * x - 0.20219683
    } else if t <= 4000.0 {
        ((-0.9549476 * x - 1.37418593) * x + 2.09137015) * x - 0.16748867
    } else {
        ((3.0817580 * x - 5.87338670) * x + 3.75112997) * x - 0.37001483
    };
    (x, y)
}

fn xy_to_uv(x: f64, y: f64) -> (f64, f64) {
    let d = -2.0 * x + 12.0 * y + 3.0;
    (4.0 * x / d, 6.0 * y / d)
}

fn uv_to_xy(u: f64, v: f64) -> (f64, f64) {
    let d = 2.0 * u - 8.0 * v + 4.0;
    (3.0 * u / d, 2.0 * v / d)
}

/// McCamy approximation; only used to pick the local locus direction.
fn mccamy_cct(x: f64, y: f64) -> f64 {
    let n = (x - 0.3320) / (0.1858 - y);
    (449.0 * n * n * n + 3525.0 * n * n + 6823.3 * n + 5520.33).clamp(1700.0, 24000.0)
}

/// Shift an illuminant chromaticity. `temp` is mired, positive = warmer image = illuminant assumed bluer
/// (lower mired). `tint` is duv x1000, positive = magenta image = illuminant assumed greener (+v).
pub fn shift_xy(xy: (f64, f64), temp: f64, tint: f64) -> (f64, f64) {
    let (u, v) = xy_to_uv(xy.0, xy.1);
    let m = 1e6 / mccamy_cct(xy.0, xy.1);
    let at = |mm: f64| {
        let (x, y) = blackbody_xy(1e6 / mm.max(40.0));
        xy_to_uv(x, y)
    };
    let (u1, v1) = at(m + 5.0);
    let (u0, v0) = at(m - 5.0);
    let (du, dv) = ((u1 - u0) / 10.0, (v1 - v0) / 10.0); // d(uv)/d(mired) along the locus
    let dm = -temp;
    let len = (du * du + dv * dv).sqrt();
    let (mut nu, mut nv) = (-dv / len, du / len);
    if nv < 0.0 {
        nu = -nu;
        nv = -nv;
    }
    uv_to_xy(u + du * dm + nu * tint * 0.001, v + dv * dm + nv * tint * 0.001)
}

pub(crate) fn compose_wb(
    preset: &WbPreset,
    temp: f64,
    tint: f64,
    as_shot: (f64, f64),
    auto: Option<(f64, f64)>,
) -> Vec<NativeWrite> {
    let w = |field: &'static str, value: f64| NativeWrite { module: "channelmixerrgb", field, value };
    let t = |field: &'static str, value: f64| NativeWrite { module: "temperature", field, value };
    let shifted = temp != 0.0 || tint != 0.0;
    let mut out = Vec::with_capacity(8);
    // Camera presets and camera reference own the temperature module's coefficients, exactly as darktable's
    // `_preset_tune_callback` writes them (temperature.c:1835-1913). channelmixerrgb is left alone, so its
    // commit derives the adaptation from the published gains, which is what the GUI path does too.
    if let Some((gains, position)) = preset.temperature_gains() {
        for (field, value) in
            [("red", gains[0]), ("green", gains[1]), ("blue", gains[2]), ("various", gains[3])]
        {
            out.push(t(field, value));
        }
        out.push(t("preset", f64::from(position)));
        if shifted {
            // Temp/Tint then act on the preset's own white point through channelmixerrgb. darktable has no such
            // combination (its Temp/Tint sliders overwrite the coefficients as "user modified"); this is the
            // extension our separate Temp/Tint controls imply, and it leaves the preset's gains intact.
            let (x, y) = shift_xy(preset.xy(as_shot, auto), temp, tint);
            out.push(w("illuminant", 7.0)); // DT_ILLUMINANT_CUSTOM: x and y are used directly
            out.push(w("x", x));
            out.push(w("y", y));
        }
        return out;
    }
    if let WbPreset::Picked(x, y) = *preset {
        let (x, y) = if shifted { shift_xy((x, y), temp, tint) } else { (x, y) };
        return vec![w("illuminant", 7.0), w("x", x), w("y", y)];
    }
    let (ill, dtemp, fluo, led) = preset.native();
    let auto_active = *preset == WbPreset::Auto && auto.is_some();
    // Neutral (As Shot, or Auto with no estimate, at Temp = Tint = 0): the loaded fields stay untouched.
    if (*preset == WbPreset::AsShot || (*preset == WbPreset::Auto && !auto_active)) && !shifted {
        return out;
    }
    if !shifted && !auto_active {
        // Plain preset: the enum selector alone defines the illuminant. x, y and temperature are left as
        // loaded (the as-shot values the caller reads into `as_shot_xy`); darktable recomputes x, y at commit.
        out.push(w("illuminant", ill));
        if let Some(dt) = dtemp {
            out.push(w("temperature", dt));
        }
    } else {
        let (x, y) = shift_xy(preset.xy(as_shot, auto), temp, tint);
        out.push(w("illuminant", 7.0)); // DT_ILLUMINANT_CUSTOM: x and y are used directly
        out.push(w("x", x));
        out.push(w("y", y));
    }
    if let Some(f) = fluo {
        out.push(w("illum_fluo", f));
    }
    if let Some(l) = led {
        out.push(w("illum_led", l));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> CameraWb {
        CameraWb {
            name: "daylight".into(),
            label: "Daylight".into(),
            tuning: 0,
            position: 5,
            gains: [1.868164, 1.0, 1.535156, 0.0],
            xy: (0.31, 0.33),
        }
    }

    #[test]
    fn camera_preset_writes_only_the_temperature_coefficients() {
        let w = compose_wb(&WbPreset::Camera(camera()), 0.0, 0.0, (0.3, 0.3), None);
        assert_eq!(
            w,
            vec![
                NativeWrite { module: "temperature", field: "red", value: 1.868164 },
                NativeWrite { module: "temperature", field: "green", value: 1.0 },
                NativeWrite { module: "temperature", field: "blue", value: 1.535156 },
                NativeWrite { module: "temperature", field: "various", value: 0.0 },
                NativeWrite { module: "temperature", field: "preset", value: 5.0 },
            ]
        );
    }

    #[test]
    fn camera_reference_writes_the_daylight_gains_at_preset_three() {
        let w =
            compose_wb(&WbPreset::CameraReference { gains: [2.0, 1.0, 1.5, 0.0] }, 0.0, 0.0, (0.3, 0.3), None);
        assert_eq!(w.len(), 5);
        assert_eq!(w[0].value, 2.0);
        assert_eq!(w[4], NativeWrite { module: "temperature", field: "preset", value: 3.0 });
    }

    #[test]
    fn temp_and_tint_shift_a_camera_presets_white_point() {
        let w = compose_wb(&WbPreset::Camera(camera()), 10.0, 0.0, (0.3, 0.3), None);
        let field = |name| w.iter().find(|x| x.field == name).map(|x| x.value).unwrap();
        assert_eq!(field("preset"), 5.0);
        assert_eq!(field("illuminant"), 7.0);
        // A warmer image assumes a bluer illuminant: x drops below the preset's own chromaticity.
        assert!(field("x") < 0.31, "{}", field("x"));
        assert!((field("y") - 0.33).abs() < 0.02);
    }

    #[test]
    fn as_shot_and_plain_illuminants_do_not_touch_temperature() {
        for preset in [WbPreset::AsShot, WbPreset::Auto, WbPreset::D65, WbPreset::LedB5] {
            let w = compose_wb(&preset, 0.0, 0.0, (0.3, 0.3), None);
            assert!(w.iter().all(|x| x.module != "temperature"), "{preset:?}");
        }
    }

    #[test]
    fn display_appends_a_non_default_tuning() {
        let mut wb = camera();
        wb.tuning = 3;
        assert_eq!(WbPreset::Camera(wb).display(), "Daylight +3");
        assert_eq!(WbPreset::Camera(camera()).display(), "Daylight");
    }

    fn row(name: &str, tunings: &[(i32, f64)]) -> WbChoice {
        let list: Vec<WbTuning> = tunings
            .iter()
            .map(|&(tuning, red)| WbTuning { tuning, gains: [red, 1.0, 2.0, 0.0], xy: (0.3, 0.32) })
            .collect();
        let default = list.iter().find(|t| t.tuning == 0).unwrap();
        WbChoice {
            label: name.into(),
            preset: WbPreset::Camera(CameraWb {
                name: name.to_lowercase(),
                label: name.into(),
                tuning: default.tuning,
                position: 5,
                gains: default.gains,
                xy: default.xy,
            }),
            tunings: list,
        }
    }

    #[test]
    fn menu_order_is_as_shot_reference_camera_then_illuminants() {
        let menu = WbMenu::build(vec![row("Daylight", &[(-1, 1.5), (0, 1.6), (1, 1.7)])], Some([2.0, 1.0, 1.5, 0.0]));
        let labels = menu.labels();
        assert_eq!(labels[0], "As Shot");
        assert_eq!(labels[1], "Camera reference");
        assert_eq!(labels[2], "Daylight");
        assert_eq!(labels[3], "Auto");
        assert_eq!(menu.len(), 2 + 1 + PRESETS.len());
        // As Shot, Camera reference, Daylight, then Auto, A, D50, D55, D65.
        assert_eq!(menu.position(&WbPreset::D65), Some(2 + 1 + 4));
    }

    #[test]
    fn menu_steps_and_wraps() {
        let menu = WbMenu::build(Vec::new(), None);
        let next = menu.step(&WbPreset::AsShot, 1).unwrap().clone();
        assert_eq!(next, WbPreset::Auto);
        let last = menu.choices().last().unwrap().preset.clone();
        assert_eq!(menu.step(&last, 1).unwrap(), &WbPreset::AsShot);
        assert_eq!(menu.step(&WbPreset::AsShot, -1).unwrap(), &last);
    }

    #[test]
    fn a_fine_tunable_row_moves_its_gains_and_a_plain_row_does_not() {
        let choice = row("Daylight", &[(-1, 1.5), (0, 1.6), (1, 1.7)]);
        let up = choice.tuned(1).unwrap();
        let WbPreset::Camera(wb) = &up else { panic!() };
        assert_eq!(wb.tuning, 1);
        assert_eq!(wb.gains[0], 1.7);
        assert_eq!(wb.label, "Daylight");
        // The end of the range has no next value, so the caller falls back to the menu.
        assert_eq!(choice.tuned(2), None);
        let down = choice.tuned(-1).unwrap();
        let WbPreset::Camera(wb) = &down else { panic!() };
        assert_eq!(wb.tuning, -1);
        assert_eq!(wb.gains[0], 1.5);
        let plain = WbChoice { label: "Auto".into(), preset: WbPreset::Auto, tunings: Vec::new() };
        assert_eq!(plain.tuned(1), None);
    }
}
