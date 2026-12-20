//! White balance group: the preset plus Temp/Tint, composed into `channelmixerrgb` (color calibration, CAT16).
//! The scene-referred raw default keeps `temperature` (white balance) at camera reference
//! (temperature.c:1177) and does the adaptation in channelmixerrgb (channelmixerrgb.c:3862-3906), so the
//! semantic WB writes there.

use crate::NativeWrite;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum WbPreset {
    AsShot,
    Auto,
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
}

pub const PRESETS: [WbPreset; 12] = [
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
    pub fn label(self) -> &'static str {
        match self {
            Self::AsShot => "As Shot",
            Self::Auto => "Auto",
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
        }
    }

    /// (illuminant enum, daylight temperature, fluo index, led index): illuminants.h:28-36, 45-67.
    fn native(self) -> (f64, Option<f64>, Option<f64>, Option<f64>) {
        match self {
            Self::AsShot | Self::Auto => (10.0, None, None, None),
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
        }
    }

    /// Chromaticity of the preset illuminant, from the tables darktable uses (illuminants.h:86-116, 245-312).
    pub fn xy(self, as_shot: (f64, f64), auto: Option<(f64, f64)>) -> (f64, f64) {
        match self {
            Self::AsShot => as_shot,
            Self::Auto => auto.unwrap_or(as_shot),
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
        }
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
    preset: WbPreset,
    temp: f64,
    tint: f64,
    as_shot: (f64, f64),
    auto: Option<(f64, f64)>,
) -> Vec<NativeWrite> {
    let w = |field: &'static str, value: f64| NativeWrite { module: "channelmixerrgb", field, value };
    let (ill, dtemp, fluo, led) = preset.native();
    let auto_active = preset == WbPreset::Auto && auto.is_some();
    let mut out = Vec::with_capacity(6);
    // Neutral (As Shot, or Auto with no estimate, at Temp = Tint = 0): the loaded fields stay untouched.
    if (preset == WbPreset::AsShot || (preset == WbPreset::Auto && !auto_active)) && temp == 0.0 && tint == 0.0 {
        return out;
    }
    if temp == 0.0 && tint == 0.0 && !auto_active {
        // Plain preset: the enum selector alone defines the illuminant. x, y and temperature are left as
        // loaded (the as-shot values the caller reads into `as_shot_xy`); darktable recomputes x, y at commit.
        out.push(w("illuminant", ill));
        if let Some(t) = dtemp {
            out.push(w("temperature", t));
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
