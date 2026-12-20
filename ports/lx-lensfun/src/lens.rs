// Port of Lensfun lens.cpp, camera.cpp and mount.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// SPDX-License-Identifier: LGPL-3.0-only

use std::{cmp::Ordering, sync::OnceLock};

use crate::text::{compare, number, Fuzzy};
use crate::LocalizedString;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Camera {
    pub maker: LocalizedString,
    pub model: LocalizedString,
    pub variant: LocalizedString,
    pub mount: Option<String>,
    pub crop_factor: f32,
}

impl Camera {
    pub fn check(&self) -> bool {
        self.maker.default_text().is_some()
            && self.model.default_text().is_some()
            && self.mount.is_some()
            && (self.crop_factor > 0.0 || self.crop_factor.is_nan())
    }

    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        compare(self.maker.default_text(), other.maker.default_text())
            .then_with(|| compare(self.model.default_text(), other.model.default_text()))
            .then_with(|| compare(self.variant.default_text(), other.variant.default_text()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mount {
    pub name: LocalizedString,
    pub compatible: Vec<String>,
}

impl Mount {
    pub fn check(&self) -> bool {
        self.name.default_text().is_some()
    }
}

macro_rules! model {
    ($name:ident, $default:ident $(, $variant:ident)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        #[repr(i32)]
        pub enum $name {
            #[default]
            $default,
            $($variant,)*
        }
    };
}

model!(DistortionModel, None, Poly3, Poly5, PtLens);
model!(TcaModel, None, Linear, Poly3);
model!(VignettingModel, None, Pa);
model!(CropMode, None, Rectangle, Circle);
model!(
    LensType,
    Unknown,
    Rectilinear,
    Fisheye,
    Panoramic,
    Equirectangular,
    Orthographic,
    Stereographic,
    Equisolid,
    Thoby
);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DistortionCalibration {
    pub model: DistortionModel,
    pub focal: f32,
    pub terms: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TcaCalibration {
    pub model: TcaModel,
    pub focal: f32,
    pub terms: [f32; 6],
}

impl Default for TcaCalibration {
    fn default() -> Self {
        Self {
            model: TcaModel::None,
            focal: 0.0,
            terms: [1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VignettingCalibration {
    pub model: VignettingModel,
    pub focal: f32,
    pub aperture: f32,
    pub distance: f32,
    pub terms: [f32; 3],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CropCalibration {
    pub mode: CropMode,
    pub focal: f32,
    pub bounds: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FovCalibration {
    pub focal: f32,
    pub field_of_view: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RealFocalCalibration {
    pub focal: f32,
    pub real_focal: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lens {
    pub maker: LocalizedString,
    pub model: LocalizedString,
    pub min_focal: f32,
    pub max_focal: f32,
    pub min_aperture: f32,
    pub max_aperture: f32,
    pub mounts: Vec<String>,
    pub center_x: f32,
    pub center_y: f32,
    pub crop_factor: f32,
    pub aspect_ratio: f32,
    pub lens_type: LensType,
    pub distortion: Vec<DistortionCalibration>,
    pub tca: Vec<TcaCalibration>,
    pub vignetting: Vec<VignettingCalibration>,
    pub crop: Vec<CropCalibration>,
    pub fov: Vec<FovCalibration>,
    pub real_focal: Vec<RealFocalCalibration>,
}

macro_rules! calibration_methods {
    ($add:ident, $remove:ident, $field:ident, $ty:ty, $($coordinate:ident),+) => {
        pub fn $add(&mut self, value: $ty) {
            let list = &mut self.$field;
            if let Some(existing) = list.iter_mut().find(|calibration| {
                $(calibration.$coordinate == value.$coordinate)&&+
            }) {
                *existing = value;
            } else {
                list.push(value);
            }
        }

        pub fn $remove(&mut self, index: usize) -> Option<$ty> {
            (index < self.$field.len()).then(|| self.$field.remove(index))
        }
    };
}

fn name_parameters(model: &str) -> Option<(f32, Option<f32>, f32)> {
    static PATTERNS: OnceLock<[(regex::Regex, [usize; 3]); 3]> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            (r"(?i)([[:space:]]+|^)([0-9]+[0-9.]*)(-[0-9]+[0-9.]*)?(mm)?[[:space:]]+(f/|f|1/|1:)?([0-9.]+)(-[0-9.]+)?", [2, 3, 6]),
            (r"(?i)[[:space:]]+1:([0-9.]+)(-[0-9.]+)?[[:space:]]+([0-9.]+)(-[0-9.]+)?(mm)?", [3, 4, 1]),
            (r"([0-9.]+)(-[0-9.]+)?[[:space:]]*/[[:space:]]*([0-9.]+)(-[0-9.]+)?", [3, 4, 1]),
        ]
        .map(|(pattern, indices)| (regex::Regex::new(pattern).unwrap(), indices))
    });
    for (pattern, [min, max, aperture]) in patterns {
        if let Some(captures) = pattern.captures(model) {
            return Some((
                number(&captures[*min]) as f32,
                captures.get(*max).map(|m| number(&m.as_str()[1..]) as f32),
                number(&captures[*aperture]) as f32,
            ));
        }
    }
    None
}

fn quantified_compare(a: f32, b: f32) -> Ordering {
    let difference = (a - b) * 100.0;
    let integer = if (-2147483648.0..2147483648.0).contains(&difference) {
        difference as i32
    } else {
        i32::MIN
    };
    integer.cmp(&0)
}

impl Lens {
    calibration_methods!(
        add_distortion,
        remove_distortion,
        distortion,
        DistortionCalibration,
        focal
    );
    calibration_methods!(add_tca, remove_tca, tca, TcaCalibration, focal);
    calibration_methods!(
        add_vignetting,
        remove_vignetting,
        vignetting,
        VignettingCalibration,
        focal,
        aperture,
        distance
    );
    calibration_methods!(add_crop, remove_crop, crop, CropCalibration, focal);
    calibration_methods!(add_fov, remove_fov, fov, FovCalibration, focal);
    calibration_methods!(
        add_real_focal,
        remove_real_focal,
        real_focal,
        RealFocalCalibration,
        focal
    );

    pub fn guess_parameters(&mut self) {
        let missing_min = self.min_aperture == 0.0 || self.min_focal == 0.0;
        let mut min_focal = i32::MAX as f32;
        let mut max_focal = i32::MIN as f32;
        let mut min_aperture = i32::MAX as f32;
        let mut max_aperture = i32::MIN as f32;

        if missing_min {
            if let Some(model) = self.model.default_text().filter(|model| {
                !["adapter", "reducer", "booster", "extender", "converter"]
                    .iter()
                    .any(|word| model.contains(word))
            }) {
                if let Some((min, max, aperture)) = name_parameters(model) {
                    min_focal = min;
                    max_focal = max.unwrap_or(max_focal);
                    min_aperture = aperture;
                }
            }

            for focal in self
                .distortion
                .iter()
                .map(|v| v.focal)
                .chain(self.tca.iter().map(|v| v.focal))
                .chain(self.vignetting.iter().map(|v| v.focal))
                .chain(self.crop.iter().map(|v| v.focal))
                .chain(self.fov.iter().map(|v| v.focal))
                .chain(self.real_focal.iter().map(|v| v.focal))
            {
                if focal < min_focal {
                    min_focal = focal;
                }
                if focal > max_focal {
                    max_focal = focal;
                }
            }
            for aperture in self.vignetting.iter().map(|v| v.aperture) {
                if aperture < min_aperture {
                    min_aperture = aperture;
                }
                if aperture > max_aperture {
                    max_aperture = aperture;
                }
            }
        }

        for (value, guessed, sentinel) in [
            (&mut self.min_focal, min_focal, i32::MAX),
            (&mut self.max_focal, max_focal, i32::MIN),
            (&mut self.min_aperture, min_aperture, i32::MAX),
            (&mut self.max_aperture, max_aperture, i32::MIN),
        ] {
            if *value == 0.0 && guessed != sentinel as f32 {
                *value = guessed;
            }
        }
        if self.max_focal == 0.0 {
            self.max_focal = self.min_focal;
        }
    }

    pub fn check(&mut self) -> bool {
        self.guess_parameters();
        self.model.default_text().is_some()
            && !self.mounts.is_empty()
            && !(self.crop_factor <= 0.0
                || self.min_focal > self.max_focal
                || self.max_aperture != 0.0 && self.min_aperture > self.max_aperture
                || self.aspect_ratio < 1.0)
    }

    pub(crate) fn compare_names(&self, other: &Self) -> Ordering {
        compare(self.maker.default_text(), other.maker.default_text())
            .then_with(|| compare(self.model.default_text(), other.model.default_text()))
    }

    pub(crate) fn compare(&self, other: &Self) -> Ordering {
        self.compare_names(other)
            .then_with(|| quantified_compare(self.crop_factor, other.crop_factor))
    }

    pub(crate) fn compare_details(&self, other: &Self) -> Ordering {
        quantified_compare(self.min_focal, other.min_focal)
            .then_with(|| quantified_compare(self.max_focal, other.max_focal))
            .then_with(|| quantified_compare(self.min_aperture, other.min_aperture))
            .then_with(|| self.compare_names(other))
    }

    pub(crate) fn score(&self, candidate: &Self, model: &Fuzzy, compatible: &[&str]) -> i32 {
        if self.lens_type != LensType::Unknown && self.lens_type != candidate.lens_type {
            return 0;
        }

        let crop = f64::from(self.crop_factor);
        let target = f64::from(candidate.crop_factor);
        if crop > 0.01 && crop < target * 0.96 {
            return 0;
        }
        let mut score = [
            (1.41, 2),
            (1.31, 4),
            (1.21, 6),
            (1.11, 8),
            (1.01, 10),
            (1.0, 5),
            (0.96, 3),
        ]
        .into_iter()
        .find(|(threshold, _)| crop >= target * threshold)
        .map_or(0, |(_, points)| points);

        for (a, b) in [
            (self.min_focal, candidate.min_focal),
            (self.max_focal, candidate.max_focal),
            (self.min_aperture, candidate.min_aperture),
            (self.max_aperture, candidate.max_aperture),
            (self.aspect_ratio, candidate.aspect_ratio),
        ] {
            if a != 0.0 && b != 0.0 {
                let ratio = f64::from(a / b);
                if ratio <= 0.99 || ratio >= 1.01 {
                    return 0;
                }
                score += 10;
            }
        }

        if !candidate.mounts.is_empty() && (!self.mounts.is_empty() || !compatible.is_empty()) {
            let matches = |name| {
                candidate
                    .mounts
                    .iter()
                    .any(|mount| compare(Some(name), Some(mount)).is_eq())
            };
            if self.mounts.iter().map(String::as_str).any(matches) {
                score += 10;
            } else if compatible.iter().copied().any(matches) {
                score += 9;
            } else {
                return 0;
            }
        }

        if let Some(maker) = self.maker.default_text() {
            if candidate.maker.default_text().is_some() {
                if !candidate
                    .maker
                    .values()
                    .take_while(|value| !value.is_empty())
                    .any(|value| compare(Some(maker), Some(value)).is_eq())
                {
                    return 0;
                }
                score += 10;
            }
        }

        if self.model.default_text().is_some() && candidate.model.default_text().is_some() {
            let points = model.score(&candidate.model);
            if points == 0 {
                return 0;
            }
            score += (points * 4 / 10).max(1);
        }
        score
    }
}
