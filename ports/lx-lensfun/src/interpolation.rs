// Port of Lensfun lens.cpp and auxfun.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// SPDX-License-Identifier: LGPL-3.0-only

use crate::*;

fn hermite([y1, y2, y3, y4]: [f32; 4], t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    let tangent2 = if y1 == f32::MAX {
        y3 - y2
    } else {
        (y3 - y1) * 0.5
    };
    let tangent3 = if y4 == f32::MAX {
        y3 - y2
    } else {
        (y4 - y2) * 0.5
    };

    (2.0 * t3 - 3.0 * t2 + 1.0) * y2
        + (t3 - 2.0 * t2 + t) * tangent2
        + (-2.0 * t3 + 3.0 * t2) * y3
        + (t3 - t2) * tangent3
}

enum Neighborhood<'a, T> {
    Sample(&'a T),
    Spline([Option<&'a T>; 4], f32),
}

fn neighborhood<T, M: Copy + PartialEq>(
    samples: &[T],
    focal: f32,
    focal_of: impl Fn(&T) -> f32,
    model_of: impl Fn(&T) -> Option<M>,
) -> Option<Neighborhood<'_, T>> {
    let mut nearest = [None; 4];
    let mut offsets = [-f32::MAX, -f32::MAX, f32::MAX, f32::MAX];
    let mut model = None;
    for sample in samples {
        let Some(sample_model) = model_of(sample) else {
            continue;
        };
        if sample_model != *model.get_or_insert(sample_model) {
            continue;
        }
        let offset = focal - focal_of(sample);
        if offset == 0.0 {
            return Some(Neighborhood::Sample(sample));
        }
        let index = if offset < 0.0 {
            if offset > offsets[1] {
                offsets[0] = offsets[1];
                nearest[0] = nearest[1];
                Some(1)
            } else {
                (offset > offsets[0]).then_some(0)
            }
        } else if offset < offsets[2] {
            offsets[3] = offsets[2];
            nearest[3] = nearest[2];
            Some(2)
        } else {
            (offset < offsets[3]).then_some(3)
        };
        if let Some(index) = index {
            offsets[index] = offset;
            nearest[index] = Some(sample);
        }
    }

    if let (Some(next), Some(previous)) = (nearest[1], nearest[2]) {
        let t = (focal - focal_of(next)) / (focal_of(previous) - focal_of(next));
        Some(Neighborhood::Spline(nearest, t))
    } else {
        nearest[1].or(nearest[2]).map(Neighborhood::Sample)
    }
}

impl Lens {
    pub fn interpolate_distortion(&self, focal: f32) -> Option<DistortionCalibration> {
        match neighborhood(
            &self.distortion,
            focal,
            |c| c.focal,
            |c| (c.model != DistortionModel::None).then_some(c.model),
        )? {
            Neighborhood::Sample(sample) => Some(*sample),
            Neighborhood::Spline(samples, t) => {
                let terms = std::array::from_fn(|i| {
                    hermite(
                        samples.map(|c| c.map_or(f32::MAX, |c| c.terms[i] * c.focal)),
                        t,
                    ) / focal
                });
                Some(DistortionCalibration {
                    model: samples[1].unwrap().model,
                    focal,
                    terms,
                })
            }
        }
    }

    pub fn interpolate_tca(&self, focal: f32) -> Option<TcaCalibration> {
        match neighborhood(
            &self.tca,
            focal,
            |c| c.focal,
            |c| (c.model != TcaModel::None).then_some(c.model),
        )? {
            Neighborhood::Sample(sample) => Some(*sample),
            Neighborhood::Spline(samples, t) => {
                let terms = std::array::from_fn(|i| {
                    if i < 2 {
                        hermite(samples.map(|c| c.map_or(f32::MAX, |c| c.terms[i])), t)
                    } else {
                        hermite(
                            samples.map(|c| c.map_or(f32::MAX, |c| c.terms[i] * c.focal)),
                            t,
                        ) / focal
                    }
                });
                Some(TcaCalibration {
                    model: samples[1].unwrap().model,
                    focal,
                    terms,
                })
            }
        }
    }

    pub fn interpolate_crop(&self, focal: f32) -> Option<CropCalibration> {
        match neighborhood(
            &self.crop,
            focal,
            |c| c.focal,
            |c| (c.mode != CropMode::None).then_some(c.mode),
        )? {
            Neighborhood::Sample(sample) => Some(*sample),
            Neighborhood::Spline(samples, t) => {
                let bounds = std::array::from_fn(|i| {
                    hermite(samples.map(|c| c.map_or(f32::MAX, |c| c.bounds[i])), t)
                });
                Some(CropCalibration {
                    mode: samples[1].unwrap().mode,
                    focal,
                    bounds,
                })
            }
        }
    }

    pub fn interpolate_fov(&self, focal: f32) -> Option<FovCalibration> {
        match neighborhood(
            &self.fov,
            focal,
            |c| c.focal,
            |c| (c.field_of_view != 0.0).then_some(()),
        )? {
            Neighborhood::Sample(sample) => Some(*sample),
            Neighborhood::Spline(samples, t) => Some(FovCalibration {
                focal,
                field_of_view: hermite(samples.map(|c| c.map_or(f32::MAX, |c| c.field_of_view)), t),
            }),
        }
    }

    pub fn interpolate_real_focal(&self, focal: f32) -> Option<RealFocalCalibration> {
        match neighborhood(
            &self.real_focal,
            focal,
            |c| c.focal,
            |c| (c.real_focal != 0.0).then_some(()),
        )? {
            Neighborhood::Sample(sample) => Some(*sample),
            Neighborhood::Spline(samples, t) => Some(RealFocalCalibration {
                focal,
                real_focal: hermite(samples.map(|c| c.map_or(f32::MAX, |c| c.real_focal)), t),
            }),
        }
    }

    pub fn interpolate_vignetting(
        &self,
        focal: f32,
        aperture: f32,
        distance: f32,
    ) -> Option<VignettingCalibration> {
        let mut result = VignettingCalibration {
            focal,
            aperture,
            distance,
            ..VignettingCalibration::default()
        };
        let mut total_weight = 0.0;
        let mut nearest = f32::MAX;
        for sample in &self.vignetting {
            if result.model == VignettingModel::None {
                result.model = sample.model;
            } else if result.model != sample.model {
                continue;
            }
            let delta = self.vignetting_distance(sample, focal, aperture, distance);
            if f64::from(delta) < 0.0001 {
                return Some(*sample);
            }
            if delta < nearest {
                nearest = delta;
            }
            let weight = (1.0 / f64::from(delta.powf(3.5))).abs() as f32;
            for (result, sample) in result.terms.iter_mut().zip(sample.terms) {
                *result += weight * sample;
            }
            total_weight += weight;
        }
        if nearest > 1.0 || !(total_weight > 0.0 && nearest < f32::MAX) {
            return None;
        }
        for term in &mut result.terms {
            *term /= total_weight;
        }
        Some(result)
    }

    fn vignetting_distance(
        &self,
        sample: &VignettingCalibration,
        focal: f32,
        aperture: f32,
        distance: f32,
    ) -> f32 {
        let mut f1 = focal - self.min_focal;
        let mut f2 = sample.focal - self.min_focal;
        let range = self.max_focal - self.min_focal;
        if range != 0.0 {
            f1 /= range;
            f2 /= range;
        }
        let a1 = (4.0 / f64::from(aperture)) as f32;
        let a2 = (4.0 / f64::from(sample.aperture)) as f32;
        let d1 = (0.1 / f64::from(distance)) as f32;
        let d2 = (0.1 / f64::from(sample.distance)) as f32;
        let square = |value: f32| value * value;
        (square(f2 - f1) + square(a2 - a1) + square(d2 - d1)).sqrt()
    }
}
