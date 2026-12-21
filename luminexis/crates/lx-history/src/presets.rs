use std::{
    collections::{HashMap, HashSet},
    ops::RangeInclusive,
    sync::LazyLock,
};

use crate::{ImageMetadata, Workflow, registry::decode_hex};

pub const FOR_LDR: u32 = 1;
pub const FOR_RAW: u32 = 2;
pub const FOR_HDR: u32 = 4;
pub const FOR_NOT_MONO: u32 = 8;
pub const FOR_NOT_COLOR: u32 = 16;
pub const FOR_MATRIX: u32 = 32;

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub operation: String,
    pub version: i32,
    pub name: String,
    pub write_protected: bool,
    pub format: u32,
    pub model: String,
    pub make: String,
    pub lens: String,
    pub iso: RangeInclusive<f64>,
    pub exposure: RangeInclusive<f64>,
    pub aperture: RangeInclusive<f64>,
    pub focal_length: RangeInclusive<f64>,
    pub enabled: bool,
    pub params: Vec<u8>,
    pub blend_version: i32,
    pub blend: Vec<u8>,
    pub instance_name: String,
    pub hand_edited: bool,
}

impl Preset {
    pub fn matches(&self, image: &ImageMetadata) -> bool {
        let mut format = if image.raw_prepare { FOR_RAW } else { FOR_LDR };
        if image.hdr {
            format |= FOR_HDR;
        }
        if image.matrix_correction {
            format |= FOR_MATRIX;
        }
        let excluded = if image.monochrome_for_presets {
            FOR_NOT_MONO
        } else {
            FOR_NOT_COLOR
        };
        let camera_matches = |model, make| like(model, &self.model) && like(make, &self.make);
        let value = |value: f32, max: f32| value.min(max).max(0.0) as f64;
        (self.format == 0 || (self.format & format != 0 && !self.format & excluded != 0))
            && (camera_matches(&image.model, &image.make)
                || camera_matches(&image.camera_alias, &image.camera_make))
            && like(&image.lens, &self.lens)
            && self.iso.contains(&value(image.iso, f32::MAX))
            && self.exposure.contains(&value(image.exposure, 1_000_000.0))
            && self.aperture.contains(&value(image.aperture, 1_000_000.0))
            && self
                .focal_length
                .contains(&value(image.focal_length, 1_000_000.0))
    }

    fn specificity(&self) -> (usize, usize, usize) {
        (
            self.model.chars().count(),
            self.make.chars().count(),
            self.lens.chars().count(),
        )
    }
}

#[derive(Debug)]
pub struct PresetSelection<'a> {
    pub history: Vec<&'a Preset>,
    /// Instance priorities parallel to `history`, assigned before the final sort.
    pub priorities: Vec<i32>,
    pub order: Option<&'a Preset>,
}

pub fn select_presets<'a>(
    presets: &'a [Preset],
    image: &ImageMetadata,
    workflow: Workflow,
) -> PresetSelection<'a> {
    select_from(presets.iter(), image, workflow)
}

pub(crate) fn select_from<'a>(
    presets: impl Iterator<Item = &'a Preset>,
    image: &ImageMetadata,
    workflow: Workflow,
) -> PresetSelection<'a> {
    let matching: Vec<_> = presets.filter(|preset| preset.matches(image)).collect();
    let user_operations: HashSet<_> = matching
        .iter()
        .filter(|preset| !preset.write_protected)
        .map(|preset| preset.operation.as_str())
        .collect();
    let order = matching
        .iter()
        .copied()
        .filter(|preset| preset.operation == "ioporder")
        .min_by_key(|preset| (preset.write_protected, preset.specificity()));
    let mut next_priority = HashMap::new();
    let mut selected: Vec<_> = matching
        .into_iter()
        .filter(|preset| {
            let op = preset.operation.as_str();
            !matches!(
                op,
                "ioporder" | "metadata" | "modulegroups" | "export" | "tagging" | "collect"
            ) && (workflow == Workflow::DisplayReferred || op != "basecurve")
                && (!preset.write_protected || !user_operations.contains(op))
        })
        .map(|preset| {
            let next = next_priority.entry(preset.operation.as_str()).or_insert(0);
            let priority = *next;
            *next += 1;
            (preset, priority)
        })
        .collect();
    // The window partitions by operation before the outer ORDER BY.
    selected.sort_by_key(|(preset, _)| {
        (
            !preset.write_protected,
            preset.specificity(),
            preset.operation.as_str(),
        )
    });
    let (history, priorities) = selected.into_iter().unzip();
    PresetSelection {
        history,
        priorities,
        order,
    }
}

// SQLite LIKE folds ASCII only, and '_' consumes one Unicode scalar.
fn like(value: &str, pattern: &str) -> bool {
    let mut value = value.chars();
    let mut pattern = pattern.chars();
    let mut rewind = None;
    loop {
        let previous_value = value.clone();
        match (pattern.next(), value.next()) {
            (None, None) => return true,
            (Some('%'), _) => {
                value = previous_value;
                rewind = Some((pattern.clone(), value.clone()));
            }
            (Some('_'), Some(_)) => {}
            (Some(p), Some(v)) if p.eq_ignore_ascii_case(&v) => {}
            _ => {
                let Some((saved_pattern, saved_value)) = &mut rewind else {
                    return false;
                };
                if saved_value.next().is_none() {
                    return false;
                }
                value = saved_value.clone();
                pattern = saved_pattern.clone();
            }
        }
    }
}

pub fn shipped_presets() -> &'static [Preset] {
    shipped_presets_for(Workflow::SceneReferred)
}

pub fn shipped_presets_for(workflow: Workflow) -> &'static [Preset] {
    static SCENE: LazyLock<Vec<Preset>> =
        LazyLock::new(|| parse_shipped(include_str!("../data/presets.tsv")));
    static DISPLAY: LazyLock<Vec<Preset>> =
        LazyLock::new(|| parse_shipped(include_str!("../data/presets-display.tsv")));
    static NONE: LazyLock<Vec<Preset>> =
        LazyLock::new(|| parse_shipped(include_str!("../data/presets-none.tsv")));
    match workflow {
        Workflow::SceneReferred => &SCENE,
        Workflow::DisplayReferred => &DISPLAY,
        Workflow::None => &NONE,
    }
}

fn parse_shipped(data: &str) -> Vec<Preset> {
    data.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let c: Vec<_> = line.split('\t').collect();
            let string = |i: usize| String::from_utf8(decode_hex(c[i]).unwrap()).unwrap();
            let range = |i: usize| c[i].parse().unwrap()..=c[i + 1].parse().unwrap();
            Preset {
                operation: c[0].into(),
                version: c[1].parse().unwrap(),
                name: string(2),
                write_protected: c[3] == "1",
                format: c[4].parse().unwrap(),
                model: string(5),
                make: string(6),
                lens: string(7),
                iso: range(8),
                exposure: range(10),
                aperture: range(12),
                focal_length: range(14),
                enabled: c[16] == "1",
                params: decode_hex(c[17]).unwrap(),
                blend_version: c[18].parse().unwrap(),
                blend: decode_hex(c[19]).unwrap(),
                instance_name: string(20),
                hand_edited: c[21] == "1",
            }
        })
        .collect()
}
