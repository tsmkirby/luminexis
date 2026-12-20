// Port of Lensfun modifier.cpp, mod-coord.cpp and mod-subpix.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// SPDX-License-Identifier: LGPL-3.0-only

use std::{
    error::Error,
    fmt,
    ops::{BitOr, BitOrAssign},
};

use crate::color::ColorStages;
use crate::text::insert_sorted;
use crate::{ColorError, ComponentRoles, PixelFormat, PixelsMut, VignettingCalibration};
use crate::{DistortionCalibration, DistortionModel, Lens, LensType, TcaCalibration, TcaModel};

pub type Coord = [f32; 2];
pub type SubpixelCoord = [Coord; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputTooShort;

impl fmt::Display for OutputTooShort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("output buffer is too short for the requested rectangle")
    }
}

impl Error for OutputTooShort {}

type Callback<T> = Box<dyn Fn(&mut [T]) + Send + Sync>;

struct Stage<T> {
    priority: i32,
    callback: Callback<T>,
}

fn add_stage<T>(stages: &mut Vec<Stage<T>>, priority: i32, callback: Callback<T>) {
    insert_sorted(stages, Stage { priority, callback }, |a, b| {
        a.priority.cmp(&b.priority)
    });
}

fn run<T>(stages: &[Stage<T>], row: &mut [T]) {
    for stage in stages {
        (stage.callback)(row);
    }
}

/// Lensfun's row-oriented coordinate modifier.
///
/// Callbacks receive normalized coordinates. The output slices supplied to the
/// apply methods determine the alignment and hence Lensfun's SIMD dispatch.
pub struct Modifier {
    width: i32,
    height: i32,
    center: [f64; 2],
    norm_scale: f64,
    norm_unscale: f64,
    normalized_mm: f64,
    aspect_correction: f64,
    max: [f64; 2],
    coord: Vec<Stage<Coord>>,
    color: ColorStages,
    subpixel: Vec<Stage<SubpixelCoord>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifyFlags(u32);

impl ModifyFlags {
    pub const TCA: Self = Self(1);
    pub const VIGNETTING: Self = Self(2);
    pub const DISTORTION: Self = Self(8);
    pub const GEOMETRY: Self = Self(16);
    pub const SCALE: Self = Self(32);
    pub const ALL: Self = Self(u32::MAX);
    pub const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
    pub const fn bits(self) -> u32 {
        self.0
    }
    pub const fn contains(self, flags: Self) -> bool {
        self.0 & flags.0 == flags.0
    }
}

impl BitOr for ModifyFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for ModifyFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = *self | rhs;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModifierSettings {
    pub format: PixelFormat,
    pub focal: f32,
    pub aperture: f32,
    pub distance: f32,
    pub scale: f32,
    pub target: LensType,
    pub flags: ModifyFlags,
    pub reverse: bool,
}

const NEWTON_EPS: f64 = 0.00001;

impl Modifier {
    pub fn new(lens: Option<&Lens>, crop: f32, width: i32, height: i32) -> Self {
        let width = if width >= 2 { width - 1 } else { 1 };
        let height = if height >= 2 { height - 1 } else { 1 };
        let size = width.min(height) as f32;
        let aspect = width.max(height) as f32 / size;
        let calibration_crop = lens.map_or(f32::NAN, |lens| lens.crop_factor);
        let aspect_correction = lens.map_or(f64::NAN, |lens| {
            f64::from((lens.aspect_ratio * lens.aspect_ratio + 1.0).sqrt())
        });
        let correction = (1.0 / f64::from((aspect * aspect + 1.0).sqrt())
            * f64::from(calibration_crop)
            / f64::from(crop)
            * aspect_correction) as f32;
        let correction = f64::from(correction);
        let norm_scale = 2.0 / f64::from(size) * correction;
        let center_x = lens.map_or(0.0, |lens| f64::from(lens.center_x));
        let center_y = lens.map_or(0.0, |lens| f64::from(lens.center_y));
        Self {
            width,
            height,
            center: [
                (f64::from(width as f32 / size) + center_x) * correction,
                (f64::from(height as f32 / size) + center_y) * correction,
            ],
            norm_scale,
            norm_unscale: f64::from(size) * 0.5 / correction,
            normalized_mm: (36.0f64 * 36.0 + 24.0 * 24.0).sqrt()
                / 2.0
                / aspect_correction
                / f64::from(calibration_crop),
            aspect_correction,
            max: [
                f64::from(width) / 2.0 * norm_scale,
                f64::from(height) / 2.0 * norm_scale,
            ],
            coord: Vec::new(),
            color: ColorStages::default(),
            subpixel: Vec::new(),
        }
    }

    pub fn initialize(&mut self, lens: &Lens, settings: ModifierSettings) -> ModifyFlags {
        let ModifierSettings {
            format,
            focal,
            aperture,
            distance,
            scale,
            target,
            flags,
            reverse,
        } = settings;
        let mut active = ModifyFlags::default();
        if flags.contains(ModifyFlags::TCA) {
            if let Some(calibration) = lens.interpolate_tca(focal) {
                if self.add_tca(calibration, reverse) {
                    active |= ModifyFlags::TCA;
                }
            }
        }
        if flags.contains(ModifyFlags::VIGNETTING) {
            if let Some(calibration) = lens.interpolate_vignetting(focal, aperture, distance) {
                if self.add_vignetting(calibration, format, reverse) {
                    active |= ModifyFlags::VIGNETTING;
                }
            }
        }
        if flags.contains(ModifyFlags::DISTORTION) {
            if let Some(calibration) = lens.interpolate_distortion(focal) {
                if self.add_distortion(calibration, reverse) {
                    active |= ModifyFlags::DISTORTION;
                }
            }
        }
        if flags.contains(ModifyFlags::GEOMETRY) && lens.lens_type != target {
            let real_focal = self.real_focal_length(Some(lens), focal)
                / hugin_focal_correction(Some(lens), focal);
            let (from, to) = if reverse {
                (target, lens.lens_type)
            } else {
                (lens.lens_type, target)
            };
            if self.add_geometry(from, to, real_focal) {
                active |= ModifyFlags::GEOMETRY;
            }
        }
        if flags.contains(ModifyFlags::SCALE) && scale != 1.0 && self.add_scale(scale, reverse) {
            active |= ModifyFlags::SCALE;
        }
        active
    }

    pub fn add_vignetting(
        &mut self,
        calibration: VignettingCalibration,
        format: PixelFormat,
        reverse: bool,
    ) -> bool {
        let step = (self.norm_scale / self.aspect_correction) as f32;
        let aspect = (1.0 / self.aspect_correction) as f32;
        self.color
            .add_vignetting(calibration, format, reverse, step, aspect)
    }

    pub fn add_color_callback(
        &mut self,
        priority: i32,
        callback: impl Fn(Coord, &mut PixelsMut<'_>, ComponentRoles, usize) + Send + Sync + 'static,
    ) {
        self.color.add_callback(priority, callback);
    }

    /// Apply color callbacks. The row stride is measured in elements of the
    /// selected pixel format, including any trailing row padding.
    pub fn apply_color_modification(
        &self,
        origin: Coord,
        width: usize,
        height: usize,
        roles: ComponentRoles,
        row_stride: usize,
        pixels: PixelsMut<'_>,
    ) -> Result<bool, ColorError> {
        self.color.apply(
            pixels,
            self.normalized(origin),
            [width, height],
            roles,
            row_stride,
            self.norm_scale,
        )
    }

    fn normalized(&self, origin: Coord) -> Coord {
        std::array::from_fn(|axis| {
            (f64::from(origin[axis]) * self.norm_scale - self.center[axis]) as f32
        })
    }

    pub fn add_coord_callback(
        &mut self,
        priority: i32,
        callback: impl Fn(&mut [Coord]) + Send + Sync + 'static,
    ) {
        add_stage(&mut self.coord, priority, Box::new(callback));
    }

    pub fn add_subpixel_callback(
        &mut self,
        priority: i32,
        callback: impl Fn(&mut [SubpixelCoord]) + Send + Sync + 'static,
    ) {
        add_stage(&mut self.subpixel, priority, Box::new(callback));
    }

    pub fn add_distortion(&mut self, calibration: DistortionCalibration, reverse: bool) -> bool {
        let model = calibration.model;
        let mut terms = calibration.terms;
        if model == DistortionModel::None
            || (reverse && model == DistortionModel::Poly3 && terms[0] == 0.0)
        {
            return false;
        }
        if reverse && model == DistortionModel::Poly3 {
            terms[0] = reciprocal(terms[0]);
        }
        self.add_coord_callback(if reverse { 250 } else { 750 }, move |row| {
            let prefix = crate::modifier_sse::distort(row, model, terms, reverse);
            for point in &mut row[prefix..] {
                if reverse {
                    invert_distortion(point, model, terms);
                } else {
                    distort(point, model, terms);
                }
            }
        });
        true
    }

    pub fn add_tca(&mut self, calibration: TcaCalibration, reverse: bool) -> bool {
        let [vr, vb, cr, cb, br, bb] = calibration.terms;
        match calibration.model {
            TcaModel::None => return false,
            TcaModel::Linear => {
                if reverse && (vr == 0.0 || vb == 0.0) {
                    return false;
                }
                let [kr, kb] = if reverse {
                    [reciprocal(vr), reciprocal(vb)]
                } else {
                    [vr, vb]
                };
                self.add_subpixel_callback(500, move |row| {
                    for [red, _, blue] in row {
                        multiply(red, kr);
                        multiply(blue, kb);
                    }
                });
            }
            TcaModel::Poly3 => {
                let simple = cr == 0.0 && cb == 0.0;
                self.add_subpixel_callback(500, move |row| {
                    for [red, _, blue] in row {
                        for (point, v, c, b) in [(red, vr, cr, br), (blue, vb, cb, bb)] {
                            if reverse {
                                invert_tca(point, v, c, b);
                            } else {
                                let r2 = radius_squared(*point);
                                let multiplier = if simple {
                                    b * r2 + v
                                } else {
                                    b * r2 + c * r2.sqrt() + v
                                };
                                multiply(point, multiplier);
                            }
                        }
                    }
                });
            }
        }
        true
    }

    /// Register a transform that maps target-projection coordinates to the lens projection.
    pub fn add_geometry(&mut self, from: LensType, to: LensType, focal: f32) -> bool {
        if from == to || from == LensType::Unknown || to == LensType::Unknown {
            return false;
        }
        let dist = (f64::from(focal) / self.normalized_mm) as f32;
        let inverse = reciprocal(dist);
        let mut add = |projection: crate::projection::Projection| {
            self.add_coord_callback(500, move |row| {
                for point in row {
                    *point = projection(*point, dist, inverse);
                }
            });
        };
        if let Some(projection) = crate::projection::direct(to, from) {
            add(projection);
        } else {
            add(crate::projection::direct(to, LensType::Equirectangular).unwrap());
            add(crate::projection::direct(LensType::Equirectangular, from).unwrap());
        }
        true
    }

    pub fn real_focal_length(&self, lens: Option<&Lens>, focal: f32) -> f32 {
        if let Some(calibration) = lens.and_then(|lens| lens.interpolate_real_focal(focal)) {
            return calibration.real_focal;
        }

        let mut result = focal;
        if let Some((lens, calibration)) =
            lens.and_then(|lens| lens.interpolate_fov(focal).map(|c| (lens, c)))
        {
            let fov = f64::from(
                (f64::from(calibration.field_of_view) * std::f64::consts::PI / 180.0) as f32,
            );
            let half_width = f64::from((self.normalized_mm * f64::from(lens.aspect_ratio)) as f32);
            let half_angle = fov / 2.0;
            result = match lens.lens_type {
                LensType::Unknown => focal,
                LensType::Rectilinear => (half_width / half_angle.tan()) as f32,
                LensType::Fisheye | LensType::Panoramic | LensType::Equirectangular => {
                    (half_width / half_angle) as f32
                }
                LensType::Orthographic => (half_width / half_angle.sin()) as f32,
                LensType::Stereographic => (half_width / (2.0 * (fov / 4.0).tan())) as f32,
                LensType::Equisolid => (half_width / (2.0 * (fov / 4.0).sin())) as f32,
                LensType::Thoby => (half_width / (1.47 * (0.713 * fov / 2.0).sin())) as f32,
            };
        }
        result * hugin_focal_correction(lens, focal)
    }

    pub fn add_scale(&mut self, scale: f32, reverse: bool) -> bool {
        let scale = if scale == 0.0 {
            self.auto_scale(reverse)
        } else {
            scale
        };
        if scale == 0.0 {
            return false;
        }
        let multiplier = if reverse { scale } else { reciprocal(scale) };
        self.add_coord_callback(if reverse { 900 } else { 100 }, move |row| {
            for point in row {
                multiply(point, multiplier);
            }
        });
        true
    }

    pub fn auto_scale(&self, reverse: bool) -> f32 {
        let subpixel_scale = if self.subpixel.is_empty() { 1.0 } else { 1.001 };
        if self.coord.is_empty() {
            return subpixel_scale;
        }

        let angle = (self.height as f32).atan2(self.width as f32);
        let pi = std::f64::consts::PI;
        // The original squares the integer pixel spans before casting.
        let diagonal = self
            .width
            .wrapping_mul(self.width)
            .wrapping_add(self.height.wrapping_mul(self.height));
        let diagonal = (f64::from((diagonal as f32).sqrt()) * 0.5 * self.norm_scale) as f32;
        let x = self.max[0] as f32;
        let y = self.max[1] as f32;
        let mut scale: f32 = 0.01;
        for (angle, distance) in [
            (0.0, x),
            (angle, diagonal),
            ((pi / 2.0) as f32, y),
            ((pi - f64::from(angle)) as f32, diagonal),
            (pi as f32, x),
            ((pi + f64::from(angle)) as f32, diagonal),
            ((pi * 3.0 / 2.0) as f32, y),
            ((2.0 * pi - f64::from(angle)) as f32, diagonal),
        ] {
            let ratio = distance / self.transformed_distance(angle, distance);
            if ratio > scale {
                scale = ratio;
            }
        }
        scale = (f64::from(scale) * 1.001) as f32;
        scale *= subpixel_scale;
        if reverse {
            reciprocal(scale)
        } else {
            scale
        }
    }

    fn transformed_distance(&self, angle: f32, distance: f32) -> f32 {
        let sin = f64::from(angle.sin());
        let cos = f64::from(angle.cos());
        let residual = |radius: f32| {
            let mut point = [[
                (cos * f64::from(radius)) as f32,
                (sin * f64::from(radius)) as f32,
            ]];
            run(&self.coord, &mut point);
            let [x, y] = point[0].map(f64::from);
            let mut result = x - self.max[0];
            for value in [-self.max[0] - x, y - self.max[1], -self.max[1] - y] {
                if value > result {
                    result = value;
                }
            }
            result
        };
        let mut radius = distance;
        let mut delta = 0.0001;
        for step in 0..=50 {
            let error = residual(radius);
            if error > -NEWTON_EPS * 100.0 && error < NEWTON_EPS * 100.0 {
                return radius;
            }
            if step == 50 {
                break;
            }

            let error_delta = residual(radius + delta) - error;
            if error_delta.abs() < 0.00001 {
                delta *= 2.0;
            } else {
                let derivative = error_delta / f64::from(delta);
                radius = (f64::from(radius) - error / derivative) as f32;
            }
        }
        -1.0
    }

    pub fn apply_geometry_distortion(
        &self,
        origin: Coord,
        width: usize,
        height: usize,
        output: &mut [Coord],
    ) -> Result<bool, OutputTooShort> {
        if self.coord.is_empty() || height == 0 {
            return Ok(false);
        }
        self.map_rows(origin, width, height, output, |row| {
            run(&self.coord, row);
        })
    }

    pub fn apply_subpixel_distortion(
        &self,
        origin: Coord,
        width: usize,
        height: usize,
        output: &mut [SubpixelCoord],
    ) -> Result<bool, OutputTooShort> {
        if self.subpixel.is_empty() || height == 0 {
            return Ok(false);
        }
        self.map_rows(origin, width, height, output, |row| {
            run(&self.subpixel, row);
        })
    }

    pub fn apply_subpixel_geometry_distortion(
        &self,
        origin: Coord,
        width: usize,
        height: usize,
        output: &mut [SubpixelCoord],
    ) -> Result<bool, OutputTooShort> {
        if self.coord.is_empty() && self.subpixel.is_empty() || height == 0 {
            return Ok(false);
        }
        self.map_rows(origin, width, height, output, |row| {
            run(&self.coord, row.as_flattened_mut());
            run(&self.subpixel, row);
        })
    }

    fn map_rows<T: RowItem>(
        &self,
        origin: Coord,
        width: usize,
        height: usize,
        output: &mut [T],
        transform: impl Fn(&mut [T]),
    ) -> Result<bool, OutputTooShort> {
        let len = width.checked_mul(height).ok_or(OutputTooShort)?;
        let output = output.get_mut(..len).ok_or(OutputTooShort)?;
        let [start_x, mut y] = self.normalized(origin);
        for row_index in 0..height {
            let offset = row_index * width;
            let row = &mut output[offset..offset + width];
            let mut x = start_x;
            for item in &mut *row {
                *item = T::from_point([x, y]);
                x = (f64::from(x) + self.norm_scale) as f32;
            }
            transform(row);
            for item in row {
                for point in item.points() {
                    for (axis, coord) in point.iter_mut().enumerate() {
                        *coord =
                            ((f64::from(*coord) + self.center[axis]) * self.norm_unscale) as f32;
                    }
                }
            }
            y = (f64::from(y) + self.norm_scale) as f32;
        }
        Ok(true)
    }
}

trait RowItem {
    fn from_point(point: Coord) -> Self;
    fn points(&mut self) -> &mut [Coord];
}

impl RowItem for Coord {
    fn from_point(point: Coord) -> Self {
        point
    }
    fn points(&mut self) -> &mut [Coord] {
        std::slice::from_mut(self)
    }
}

impl RowItem for SubpixelCoord {
    fn from_point(point: Coord) -> Self {
        [point; 3]
    }
    fn points(&mut self) -> &mut [Coord] {
        self
    }
}

fn reciprocal(value: f32) -> f32 {
    (1.0 / f64::from(value)) as f32
}

fn multiply([x, y]: &mut Coord, scale: f32) {
    *x *= scale;
    *y *= scale;
}

fn radius_squared([x, y]: Coord) -> f32 {
    x * x + y * y
}

fn distort(point: &mut Coord, model: DistortionModel, [a, b, c]: [f32; 3]) {
    let r2 = radius_squared(*point);
    let scale = match model {
        DistortionModel::None => return,
        DistortionModel::Poly3 => (1.0 - a) + a * r2,
        DistortionModel::Poly5 => (1.0 + f64::from(a * r2) + f64::from(b * r2 * r2)) as f32,
        DistortionModel::PtLens => {
            let r = r2.sqrt();
            let d = (1.0 - f64::from(a) - f64::from(b) - f64::from(c)) as f32;
            a * r2 * r + b * r2 + c * r + d
        }
    };
    multiply(point, scale);
}

fn newton(radius: f64, evaluate: impl Fn(f64) -> (f64, f64)) -> Option<f64> {
    let mut solution = radius;
    for step in 0..=6 {
        let (residual, derivative) = evaluate(solution);
        if (-NEWTON_EPS..NEWTON_EPS).contains(&residual) {
            return Some(solution / radius);
        }
        if step < 6 {
            solution -= residual / derivative;
        }
    }
    None
}

fn multiply_precise(point: &mut Coord, scale: f64) {
    *point = point.map(|value| (f64::from(value) * scale) as f32);
}

fn invert_distortion(point: &mut Coord, model: DistortionModel, [a, b, c]: [f32; 3]) {
    let r = f64::from(radius_squared(*point).sqrt());
    if r == 0.0 {
        return;
    }
    let scale = match model {
        DistortionModel::None => return,
        DistortionModel::Poly3 => {
            let coefficient = f64::from(((1.0 - 1.0 / f64::from(a)) * f64::from(a)) as f32);
            let target = f64::from((r * f64::from(a)) as f32);
            newton(r, |u| {
                (
                    u * u * u + u * coefficient - target,
                    3.0 * u * u + coefficient,
                )
            })
        }
        DistortionModel::Poly5 => newton(r, |u| {
            let u2 = u * u;
            (
                u * (1.0 + f64::from(a) * u2 + f64::from(b) * u2 * u2) - r,
                1.0 + f64::from(3.0 * a) * u2 + f64::from(5.0 * b) * u2 * u2,
            )
        }),
        DistortionModel::PtLens => {
            let d = f64::from((1.0 - f64::from(a) - f64::from(b) - f64::from(c)) as f32);
            newton(r, |u| {
                (
                    u * (f64::from(a) * u * u * u + f64::from(b) * u * u + f64::from(c) * u + d)
                        - r,
                    f64::from(4.0 * a) * u * u * u
                        + f64::from(3.0 * b) * u * u
                        + f64::from(2.0 * c) * u
                        + d,
                )
            })
        }
    };
    if let Some(scale) = scale.filter(|scale| *scale >= 0.0) {
        multiply_precise(point, scale);
    }
}

fn invert_tca(point: &mut Coord, v: f32, c: f32, b: f32) {
    let r = f64::from(radius_squared(*point).sqrt());
    if r == 0.0 {
        return;
    }
    let scale = newton(r, |u| {
        let u2 = u * u;
        (
            f64::from(b) * u2 * u + f64::from(c) * u2 + f64::from(v) * u - r,
            f64::from(3.0 * b) * u2 + f64::from(2.0 * c) * u + f64::from(v),
        )
    });
    if let Some(scale) = scale.filter(|scale| *scale > 0.0) {
        multiply_precise(point, scale);
    }
}

fn hugin_focal_correction(lens: Option<&Lens>, focal: f32) -> f32 {
    let Some(calibration) = lens.and_then(|lens| lens.interpolate_distortion(focal)) else {
        return 1.0;
    };
    let [a, b, c] = calibration.terms;
    match calibration.model {
        DistortionModel::Poly3 => 1.0 - a,
        DistortionModel::PtLens => 1.0 - a - b - c,
        _ => 1.0,
    }
}
