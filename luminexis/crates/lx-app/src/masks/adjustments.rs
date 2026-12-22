use lx_semantic::{ControlId, GradeRange, mixer, spec_by_key};

pub(super) const GROUPS: [&str; 9] = [
    "Basic",
    "White balance",
    "Mixer",
    "Curve",
    "Grading",
    "Denoise",
    "Local contrast",
    "Sharpening",
    "Presence",
];

pub(crate) struct Control {
    pub key: &'static str,
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

pub(super) const CURVE: [&str; 3] = ["curve.shadows", "curve.midtones", "curve.highlights"];
pub(crate) const WHEELS: [[&str; 3]; 3] = [
    [
        "grade.shadows.hue",
        "grade.shadows.chroma",
        "grade.shadows.luminance",
    ],
    [
        "grade.midtones.hue",
        "grade.midtones.chroma",
        "grade.midtones.luminance",
    ],
    [
        "grade.highlights.hue",
        "grade.highlights.chroma",
        "grade.highlights.luminance",
    ],
];
pub(super) const DENOISE: &str = "denoise.strength";
pub(super) const LOCAL_CONTRAST: &str = "local-contrast.amount";
pub(crate) const WB_PRESET: &str = "wb.preset";

pub(crate) fn controls(group: usize) -> Vec<Control> {
    let row = |key, label: &str, min, max, step| Control {
        key,
        label: label.into(),
        min,
        max,
        step,
    };
    match GROUPS.get(group).copied() {
        Some("Basic" | "White balance" | "Presence") => lx_semantic::SPECS
            .iter()
            .filter(|spec| match group {
                1 => matches!(spec.id, ControlId::Temp | ControlId::Tint),
                8 => lx_semantic::presence::IDS.contains(&spec.id),
                _ => !matches!(spec.id, ControlId::Temp | ControlId::Tint)
                    && !lx_semantic::presence::IDS.contains(&spec.id),
            })
            .map(|spec| {
                row(
                    spec.key,
                    spec.label,
                    spec.min as f32,
                    spec.max as f32,
                    spec.fine_step as f32,
                )
            })
            .collect(),
        Some("Mixer") => mixer::IDS
            .iter()
            .map(|&id| {
                let spec = mixer::spec(id);
                Control {
                    key: spec.key,
                    label: format!("{} {}", id.band.label(), id.channel.label().to_lowercase()),
                    min: spec.min as f32,
                    max: spec.max as f32,
                    step: spec.fine_step as f32,
                }
            })
            .collect(),
        Some("Curve") => CURVE
            .into_iter()
            .zip(["Shadows", "Midtones", "Highlights"])
            .map(|(key, label)| row(key, label, -24.0, 24.0, 0.1))
            .collect(),
        Some("Grading") => WHEELS
            .into_iter()
            .zip(GradeRange::ALL)
            .flat_map(|(keys, range)| {
                let label = match range {
                    GradeRange::Shadows => "Shadows",
                    GradeRange::Midtones => "Midtones",
                    GradeRange::Highlights => "Highlights",
                };
                keys.into_iter()
                    .zip([
                        ("hue", 0.0, 360.0, 1.0),
                        ("chroma", 0.0, 1.0, 0.01),
                        ("luminance", -1.0, 1.0, 0.01),
                    ])
                    .map(move |(key, (axis, min, max, step))| Control {
                        key,
                        label: format!("{label} {axis}"),
                        min,
                        max,
                        step,
                    })
            })
            .collect(),
        Some("Denoise") => vec![row(DENOISE, "Strength", 0.0, 500.0, 1.0)],
        Some("Local contrast") => vec![row(LOCAL_CONTRAST, "Amount", 0.0, 100.0, 1.0)],
        Some("Sharpening") => vec![row("sharpening", "Amount", 0.0, 150.0, 1.0)],
        _ => Vec::new(),
    }
}

pub(crate) fn set(
    adjustments: &mut lx_semantic::masks::Adjustments,
    key: &str,
    value: f32,
) -> bool {
    let Some(control) = (0..GROUPS.len())
        .flat_map(controls)
        .find(|control| control.key == key)
    else {
        return false;
    };
    let value = value.clamp(control.min, control.max);
    if spec_by_key(key).is_some_and(|spec| spec.id == ControlId::Exposure) {
        adjustments.exposure = value;
    } else {
        adjustments.set_local_value(key, value);
    }
    true
}
