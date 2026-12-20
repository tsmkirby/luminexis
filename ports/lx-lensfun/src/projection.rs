// Port of Lensfun mod-coord.cpp.
// Copyright (C) 2007 by Andrew Zabolotny
// Projection math based on PanoTools, as in the upstream implementation.
// SPDX-License-Identifier: LGPL-3.0-only

use std::f64::consts::PI;

use crate::{Coord, LensType};

pub(crate) type Projection = fn(Coord, f32, f32) -> Coord;
const OUTSIDE: f32 = 1.6e16;
const EPSILON: f64 = 1.0e-10;
const THOBY_K1: f32 = 1.47;
const THOBY_K2: f32 = 0.713;

pub(crate) fn direct(input: LensType, output: LensType) -> Option<Projection> {
    use LensType::*;

    Some(match (input, output) {
        (Fisheye, Rectilinear) => fisheye_to_rect,
        (Rectilinear, Fisheye) => rect_to_fisheye,
        (Panoramic, Rectilinear) => pano_to_rect,
        (Rectilinear, Panoramic) => rect_to_pano,
        (Fisheye, Panoramic) => fisheye_to_pano,
        (Panoramic, Fisheye) => pano_to_fisheye,
        (Equirectangular, Rectilinear) => equirect_to_rect,
        (Rectilinear, Equirectangular) => rect_to_equirect,
        (Equirectangular, Fisheye) => equirect_to_fisheye,
        (Fisheye, Equirectangular) => fisheye_to_equirect,
        (Equirectangular, Panoramic) => equirect_to_pano,
        (Panoramic, Equirectangular) => pano_to_equirect,
        (Orthographic, Equirectangular) => orthographic_to_equirect,
        (Equirectangular, Orthographic) => equirect_to_orthographic,
        (Stereographic, Equirectangular) => stereographic_to_equirect,
        (Equirectangular, Stereographic) => equirect_to_stereographic,
        (Equisolid, Equirectangular) => equisolid_to_equirect,
        (Equirectangular, Equisolid) => equirect_to_equisolid,
        (Thoby, Equirectangular) => thoby_to_equirect,
        (Equirectangular, Thoby) => equirect_to_thoby,
        _ => return None,
    })
}

fn radius(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn fisheye_to_rect([x, y]: Coord, _: f32, inverse: f32) -> Coord {
    let theta = radius(x, y) * inverse;
    let scale = if f64::from(theta) >= PI / 2.0 {
        OUTSIDE
    } else if theta == 0.0 {
        1.0
    } else {
        theta.tan() / theta
    };
    [scale * x, scale * y]
}

fn rect_to_fisheye([x, y]: Coord, _: f32, inverse: f32) -> Coord {
    let r = radius(x, y) * inverse;
    let scale = if r == 0.0 { 1.0 } else { r.atan() / r };
    [scale * x, scale * y]
}

fn pano_to_rect([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let x = x * inverse;
    [dist * x.tan(), y / x.cos()]
}

fn rect_to_pano([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let new_x = dist * (x * inverse).atan();
    [new_x, y * (new_x * inverse).cos()]
}

fn fisheye_to_pano([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let r = f64::from(radius(x, y));
    let theta = r * f64::from(inverse);
    let s = if theta == 0.0 {
        f64::from(inverse)
    } else {
        theta.sin() / r
    };
    let vx = theta.cos();
    let vy = s * f64::from(x);
    let dist = f64::from(dist);
    [
        (dist * vy.atan2(vx)) as f32,
        (dist * s * f64::from(y) / (vx * vx + vy * vy).sqrt()) as f32,
    ]
}

fn pano_to_fisheye([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let phi = f64::from(x * inverse);
    let dist = f64::from(dist);
    let s = dist * phi.sin();
    let r = (s * s + f64::from(y * y)).sqrt();
    let theta = if r == 0.0 {
        0.0
    } else {
        dist * r.atan2(dist * phi.cos()) / r
    };
    [(theta * s) as f32, (theta * f64::from(y)) as f32]
}

fn spherical_angles([x, y]: Coord, inverse: f32) -> (f64, f64) {
    let mut phi = f64::from(x * inverse);
    let mut theta = f64::from(-y * inverse) + PI / 2.0;
    if theta < 0.0 {
        theta = -theta;
        phi += PI;
    }
    if theta > PI {
        theta = 2.0 * PI - theta;
        phi += PI;
    }
    (phi, theta)
}

fn equirect_to_rect(point: Coord, dist: f32, inverse: f32) -> Coord {
    let (phi, theta) = spherical_angles(point, inverse);
    let dist = f64::from(dist);
    [
        (dist * phi.tan()) as f32,
        (dist / (theta.tan() * phi.cos())) as f32,
    ]
}

fn rect_to_equirect([x, y]: Coord, dist: f32, _: f32) -> Coord {
    [
        dist * x.atan2(dist),
        dist * y.atan2((dist * dist + x * x).sqrt()),
    ]
}

fn equirect_to_fisheye(point: Coord, dist: f32, inverse: f32) -> Coord {
    let (phi, theta) = spherical_angles(point, inverse);
    let s = theta.sin();
    let vx = s * phi.sin();
    let vy = theta.cos();
    let r = (vx * vx + vy * vy).sqrt();
    let theta = f64::from(dist) * r.atan2(s * phi.cos());
    let inv_r = 1.0 / r;
    [(theta * vx * inv_r) as f32, (theta * vy * inv_r) as f32]
}

fn fisheye_to_equirect([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let r = f64::from(radius(x, y));
    let theta = r * f64::from(inverse);
    let s = if theta == 0.0 {
        f64::from(inverse)
    } else {
        theta.sin() / r
    };
    let vx = theta.cos();
    let vy = s * f64::from(x);
    let dist = f64::from(dist);
    [
        (dist * vy.atan2(vx)) as f32,
        (dist * (s * f64::from(y) / (vx * vx + vy * vy).sqrt()).atan()) as f32,
    ]
}

fn equirect_to_pano([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    [x, dist * (y * inverse).tan()]
}

fn pano_to_equirect([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    [x, dist * (y * inverse).atan()]
}

fn radial_to_equirect(
    point: Coord,
    theta: f64,
    dist: f32,
    inverse: f32,
    theta_first: bool,
) -> Coord {
    let [x, y] = point;
    let phi = f64::from(y.atan2(x));
    let dist = f64::from(dist);
    let (lhs, rhs) = if theta_first {
        (theta, dist)
    } else {
        (dist, theta)
    };
    let s = if theta == 0.0 {
        f64::from(inverse)
    } else {
        theta.sin() / (lhs * rhs)
    };
    let vx = theta.cos();
    let vy = s * dist * theta * phi.cos();
    [
        (dist * vy.atan2(vx)) as f32,
        (dist * (s * dist * theta * phi.sin() / (vx * vx + vy * vy).sqrt()).atan()) as f32,
    ]
}

fn orthographic_to_equirect([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let r = f64::from(radius(x, y));
    let theta = if r < f64::from(dist) {
        (r * f64::from(inverse)).asin()
    } else {
        PI / 2.0
    };
    radial_to_equirect([x, y], theta, dist, inverse, true)
}

fn radial_angles(point: Coord, inverse: f32) -> (f64, f64) {
    let (phi, theta) = spherical_angles(point, inverse);
    let s = theta.sin();
    let vx = s * phi.sin();
    let vy = theta.cos();
    (
        (vx * vx + vy * vy).sqrt().atan2(s * phi.cos()),
        vy.atan2(vx),
    )
}

fn equirect_to_orthographic(point: Coord, dist: f32, inverse: f32) -> Coord {
    let (theta, phi) = radial_angles(point, inverse);
    let rho = f64::from(dist) * theta.sin();
    [(rho * phi.cos()) as f32, (rho * phi.sin()) as f32]
}

fn stereographic_to_equirect([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let x = x * inverse;
    let y = y * inverse;
    let radius = f64::from(radius(x, y));
    let c = 2.0 * (radius / 2.0).atan();
    let sin_c = c.sin();
    let cos_c = c.cos();
    if radius.abs() <= EPSILON {
        return [0.0, OUTSIDE];
    }
    let dist = f64::from(dist);
    let x_result = if cos_c.abs() >= EPSILON || f64::from(x).abs() >= EPSILON {
        ((f64::from(x) * sin_c).atan2(cos_c * radius) * dist) as f32
    } else {
        OUTSIDE
    };
    [
        x_result,
        ((f64::from(y) * sin_c / radius).asin() * dist) as f32,
    ]
}

fn equirect_to_stereographic([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let lon = x * inverse;
    let lat = y * inverse;
    let cos_phi = f64::from(lat.cos());
    let scale = f64::from(dist) * 2.0 / (1.0 + cos_phi * f64::from(lon.cos()));
    [
        (scale * cos_phi * f64::from(lon.sin())) as f32,
        (scale * f64::from(lat.sin())) as f32,
    ]
}

fn equisolid_to_equirect([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let r = f64::from(radius(x, y));
    let theta = if r < f64::from(dist) * 2.0 {
        2.0 * (r * f64::from(inverse) / 2.0).asin()
    } else {
        PI / 2.0
    };
    radial_to_equirect([x, y], theta, dist, inverse, false)
}

fn equirect_to_equisolid([x, y]: Coord, dist: f32, _: f32) -> Coord {
    let lambda = f64::from(x / dist);
    let phi = f64::from(y / dist);
    let denominator = 1.0 + phi.cos() * lambda.cos();
    if denominator.abs() <= EPSILON {
        [OUTSIDE, OUTSIDE]
    } else {
        let scale = f64::from(dist) * (2.0 / denominator).sqrt();
        [
            (scale * phi.cos() * lambda.sin()) as f32,
            (scale * phi.sin()) as f32,
        ]
    }
}

fn thoby_to_equirect([x, y]: Coord, dist: f32, inverse: f32) -> Coord {
    let rho = f64::from(radius(x, y) * inverse);
    let k1 = f64::from(THOBY_K1);
    if rho < -k1 || rho > k1 {
        [OUTSIDE, OUTSIDE]
    } else {
        let theta = (rho / k1).asin() / f64::from(THOBY_K2);
        radial_to_equirect([x, y], theta, dist, inverse, false)
    }
}

fn equirect_to_thoby(point: Coord, dist: f32, inverse: f32) -> Coord {
    let (theta, phi) = radial_angles(point, inverse);
    let rho = f64::from(THOBY_K1 * dist) * (theta * f64::from(THOBY_K2)).sin();
    [(rho * phi.cos()) as f32, (rho * phi.sin()) as f32]
}
