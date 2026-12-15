//! Versioned transfer between a wheel handle and native Color Balance RGB.
//! The radius is a fraction of the grey-ramp response available in that direction.
use crate::{Grade, GradeRange};

#[path = "wheel_map_v1.rs"]
mod data;

pub const VERSION: u32 = 1;
const LEVELS: [f64; 6] = [0.0, 0.1, 0.25, 0.5, 0.75, 1.0];
const STEP: f64 = 15.0;
type Point = [f64; 2];

#[derive(Clone, Copy)]
struct Vertex {
    response: Point,
    native: Point,
}

fn vertex(range: GradeRange, level: usize, angle: usize) -> Vertex {
    Vertex {
        response: if level == 0 {
            [0.0; 2]
        } else {
            data::RAMP[range as usize][level - 1][angle % 24]
        },
        native: [angle as f64 * STEP, LEVELS[level]],
    }
}

fn cell(range: GradeRange, level: usize, angle: usize) -> [[Vertex; 3]; 2] {
    let a = vertex(range, level, angle);
    let b = vertex(range, level, angle + 1);
    let c = vertex(range, level + 1, angle);
    let d = vertex(range, level + 1, angle + 1);
    [[a, b, d], [a, d, c]]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn weights(points: [Point; 3], p: Point) -> Option<[f64; 3]> {
    let [a, b, c] = points;
    let u = sub(b, a);
    let v = sub(c, a);
    let det = cross(u, v);
    if det.abs() < 1e-14 {
        return None;
    }
    let p = sub(p, a);
    let b = cross(p, v) / det;
    let c = cross(u, p) / det;
    Some([1.0 - b - c, b, c])
}

fn interpolate(vertices: [Point; 3], weights: [f64; 3]) -> Point {
    std::array::from_fn(|i| {
        vertices
            .into_iter()
            .zip(weights)
            .map(|(p, w)| p[i] * w)
            .sum()
    })
}

fn direction(angle: f64) -> Point {
    let (y, x) = angle.to_radians().sin_cos();
    [x, y]
}

fn triangles(range: GradeRange) -> impl Iterator<Item = [Vertex; 3]> {
    (0..5).flat_map(move |level| (0..24).flat_map(move |angle| cell(range, level, angle)))
}

/// Intersect the measured triangles with a ray. Stop at the first gap so
/// every radius up to the returned limit has an inverse in the measured mesh.
fn envelope(range: GradeRange, ray: Point) -> f64 {
    let mut spans = Vec::new();
    for triangle in triangles(range) {
        let response = triangle.map(|v| v.response);
        let Some(start) = weights(response, [0.0, 0.0]) else {
            continue;
        };
        let end = weights(response, ray).unwrap();
        let mut lo: f64 = 0.0;
        let mut hi: f64 = 1.0;
        for (a, b) in start.into_iter().zip(end) {
            let slope = b - a;
            if slope > 0.0 {
                lo = lo.max(-a / slope);
            } else if slope < 0.0 {
                hi = hi.min(-a / slope);
            } else if a < 0.0 {
                hi = -1.0;
            }
        }
        if hi >= lo {
            spans.push((lo, hi));
        }
    }
    spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut limit: f64 = 0.0;
    for (lo, hi) in spans {
        if lo > limit + 1e-10 {
            break;
        }
        limit = limit.max(hi);
    }
    limit
}

/// Decode a stored native grade into its predicted display-wheel direction
/// and normalized magnitude. Session and history values retain native units.
pub fn wheel_position(range: GradeRange, native: Grade) -> Grade {
    if native.chroma == 0.0 {
        return native;
    }
    let hue = native.hue.rem_euclid(360.0);
    let chroma = native.chroma.clamp(0.0, 1.0);
    let level = LEVELS
        .partition_point(|&c| c <= chroma)
        .saturating_sub(1)
        .min(4);
    let angle = (hue / STEP) as usize;
    let response = if level == 0 {
        let a = vertex(range, 1, angle).response;
        let b = vertex(range, 1, angle + 1).response;
        let fraction = hue / STEP - angle as f64;
        std::array::from_fn(|i| (a[i] + fraction * (b[i] - a[i])) * chroma / LEVELS[1])
    } else {
        cell(range, level, angle)
            .into_iter()
            .find_map(|triangle| {
                let w = weights(triangle.map(|v| v.native), [hue, chroma])?;
                w.iter()
                    .all(|&value| value >= -1e-10)
                    .then(|| interpolate(triangle.map(|v| v.response), w))
            })
            .unwrap_or_default()
    };
    let [x, y] = response;
    let hue = y.atan2(x).to_degrees().rem_euclid(360.0);
    let max = envelope(range, direction(hue));
    let chroma = if max > 0.0 {
        (x.hypot(y) / max).min(1.0)
    } else {
        0.0
    };
    Grade {
        hue,
        chroma,
        ..native
    }
}

/// Invert a handle position in the measured mesh. When multiple native
/// settings predict the same response, prefer the first lower-chroma cell.
pub fn native_position(range: GradeRange, wheel: Grade) -> Grade {
    if !wheel.hue.is_finite() || !wheel.chroma.is_finite() || wheel.chroma <= 0.0 {
        return Grade {
            chroma: 0.0,
            ..wheel
        };
    }
    let ray = direction(wheel.hue);
    let magnitude = envelope(range, ray) * wheel.chroma.clamp(0.0, 1.0);
    let target = ray.map(|x| x * magnitude);
    for triangle in triangles(range) {
        let Some(w) = weights(triangle.map(|v| v.response), target) else {
            continue;
        };
        if w.iter().all(|&value| value >= -1e-9) {
            let [mut hue, chroma] = interpolate(triangle.map(|v| v.native), w);
            if triangle[0].native[1] == 0.0 && chroma > 0.0 {
                // The two neutral vertices collapse to the same point. Decode
                // hue on the first measured ring, independent of the radius.
                hue = (w[1] * triangle[1].native[0] + w[2] * triangle[2].native[0]) / (w[1] + w[2]);
            }
            return Grade {
                hue: hue.rem_euclid(360.0),
                chroma: chroma.clamp(0.0, 1.0),
                ..wheel
            };
        }
    }
    Grade {
        chroma: 0.0,
        ..wheel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_to_first_ring_keeps_direction_at_constant_native_hue() {
        for range in GradeRange::ALL {
            let grade = Grade {
                hue: 7.5,
                chroma: 0.1,
                luminance: 0.0,
            };
            let outer = wheel_position(range, grade);
            let inner = wheel_position(
                range,
                Grade {
                    chroma: 0.02,
                    ..grade
                },
            );
            assert!((outer.hue - inner.hue).abs() < 1e-5);
            assert!((inner.chroma - outer.chroma * 0.2).abs() < 1e-6);
            let actual = native_position(range, inner);
            assert!((actual.hue - grade.hue).abs() < 1e-5);
            assert!((actual.chroma - 0.02).abs() < 1e-6);
        }
    }

    #[test]
    fn measured_mesh_inverts_all_wheel_directions() {
        for range in GradeRange::ALL {
            for hue in (0..360).step_by(3) {
                for chroma in [0.1, 0.25, 0.5, 0.75, 1.0] {
                    let wheel = Grade {
                        hue: f64::from(hue),
                        chroma,
                        luminance: 0.23,
                    };
                    let actual = wheel_position(range, native_position(range, wheel));
                    let error = (actual.hue - wheel.hue + 180.0).rem_euclid(360.0) - 180.0;
                    assert!(error.abs() < 1e-5, "{range:?} {wheel:?} {actual:?}");
                    assert!(
                        (actual.chroma - wheel.chroma).abs() < 1e-6,
                        "{range:?} {wheel:?} {actual:?}"
                    );
                    assert_eq!(actual.luminance, wheel.luminance);
                }
            }
        }
    }
}
