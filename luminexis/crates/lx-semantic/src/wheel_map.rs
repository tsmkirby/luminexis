//! Versioned map between the three display-wheel targets and native Color Balance RGB.
use crate::Grade;
use lx_chroma::colour::xyz_to_oklab;
use lx_chroma::rules::lstar_to_y;
use lx_chroma::wheel::oklab_to_wheel;
use std::sync::LazyLock;

// The render-verified harmony search uses the original independent tint proposals.
#[path = "wheel_map_single.rs"]
pub mod single;

pub const VERSION: u32 = 2;
const LEVELS: [f64; 7] = [0.0, 0.035, 0.1, 0.25, 0.5, 0.75, 1.0];
const FULL_RADIUS: [f64; 3] = [0.06, 0.06, 0.06];
const LIGHTNESS: [f64; 3] = [20.0, 52.5, 82.5];
type Plane = [f64; 2];
type Vector = [f64; 6];
const TONES: usize = 24;
type ToneResponse = [Plane; TONES];

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Handle {
    pub grade: Grade,
    pub clamped: bool,
}

pub struct Solution {
    pub native: [Grade; 3],
    pub handles: [Handle; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct WheelEdit {
    pub requested: [Grade; 3],
    pub handles: [Handle; 3],
}

fn polar(hue: f64, radius: f64) -> Plane {
    let (y, x) = hue.to_radians().sin_cos();
    [radius * x, radius * y]
}

fn hue([x, y]: Plane) -> f64 {
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

fn length([x, y]: Plane) -> f64 {
    x.hypot(y)
}

fn rotate([x, y]: Plane, [c, s]: Plane) -> Plane {
    [x * c - y * s, x * s + y * c]
}

/// Local opponent basis around a neutral of the measured zone's lightness.
/// Native H is Filmlight Ych (colorbalancergb.c:48–50, 1144–1167).
/// Ych -> Yrg -> LMS -> D65 XYZ follows colorspaces_inline_conversions.h:
/// 989–993, 1020–1038, 1072–1081, 1122–1132, 1189–1197.
fn analytic_basis(zone: usize, native_hue: f64) -> Plane {
    let y = lstar_to_y(LIGHTNESS[zone]);
    let [dr, dg] = polar(native_hue - 30.0, 0.001);
    let to_ab = |sign: f64| {
        let r = 0.21902143 + sign * dr;
        let g = 0.54371398 + sign * dg;
        let b = 1.0 - r - g;
        let l = 0.95 * r + 0.38 * g;
        let m = 0.05 * r + 0.62 * g + 0.03 * b;
        let s = 0.97 * b;
        let scale = y / (0.68990272 * l + 0.34832189 * m);
        let xyz = [
            1.80794659 * l - 1.29971660 * m + 0.34785879 * s,
            0.61783960 * l + 0.39595453 * m - 0.04104687 * s,
            -0.12546960 * l + 0.20478038 * m + 1.74274183 * s,
        ];
        let [_, a, b] = xyz_to_oklab(xyz.map(|component| (component * scale) as f32));
        [f64::from(a), f64::from(b)]
    };
    let [a, b] = to_ab(1.0);
    let [a0, b0] = to_ab(-1.0);
    polar(hue([a - a0, b - b0]), 1.0)
}

struct Knot {
    hue: f64,
    residual: ToneResponse,
}

struct Profile {
    ramp: Context,
    rings: [[Vec<Knot>; LEVELS.len() - 1]; 3],
}

fn from_le_bytes(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes.try_into().unwrap())
}

fn float(bytes: &[u8]) -> f64 {
    f64::from(f32::from_bits(from_le_bytes(bytes)))
}

static PROFILE: LazyLock<Profile> = LazyLock::new(|| {
    const BASE_BYTES: usize = 12 * TONES;
    const RECORD_BYTES: usize = 12 + 8 * TONES;
    let (header, contents) = include_bytes!("wheel_profile.bin").split_at(4);
    assert_eq!(header, b"LXW2");
    let (baseline, records) = contents.split_at(BASE_BYTES);
    assert_eq!(records.len() % RECORD_BYTES, 0);
    let ramp = Context::from_groups(baseline.chunks_exact(12).enumerate().map(|(tone, record)| {
        (
            tone,
            [float(&record[4..8]), float(&record[8..12])],
            from_le_bytes(&record[..4]),
        )
    }));
    let mut rings: [[Vec<Knot>; LEVELS.len() - 1]; 3] =
        std::array::from_fn(|_| std::array::from_fn(|_| Vec::new()));
    for record in records.chunks_exact(RECORD_BYTES) {
        let handle = from_le_bytes(&record[..4]) as usize;
        let h = float(&record[4..8]);
        let c = float(&record[8..12]);
        let ring = LEVELS
            .iter()
            .position(|&level| (level - c).abs() < 1e-7)
            .unwrap()
            - 1;
        let basis: [Plane; 3] = std::array::from_fn(|zone| analytic_basis(zone, h));
        let residual = std::array::from_fn(|tone| {
            let offset = 12 + 8 * tone;
            let point = [
                float(&record[offset..offset + 4]),
                float(&record[offset + 4..offset + 8]),
            ];
            let [x, y] = basis[tone / (TONES / 3)];
            rotate(point, [x, -y])
        });
        rings[handle][ring].push(Knot { hue: h, residual });
    }
    Profile { ramp, rings }
});

fn blend(a: Plane, b: Plane, t: f64) -> Plane {
    std::array::from_fn(|axis| a[axis] + t * (b[axis] - a[axis]))
}

fn ring_response(knots: &[Knot], h: f64) -> ToneResponse {
    let next = knots.partition_point(|knot| knot.hue <= h);
    let a = &knots[(next + knots.len() - 1) % knots.len()];
    let b = &knots[next % knots.len()];
    let t = (h - a.hue).rem_euclid(360.0) / (b.hue - a.hue).rem_euclid(360.0);
    std::array::from_fn(|tone| blend(a.residual[tone], b.residual[tone], t))
}

/// One column of the three-zone response, with a two-dimensional opponent
/// plane in each entry. Interpolate in the analytic basis to preserve hue
/// across the native hue seam and through the neutral origin.
fn column(handle: usize, native: Plane) -> ToneResponse {
    let c = length(native).min(1.0);
    if c == 0.0 {
        return [[0.0; 2]; TONES];
    }
    let h = hue(native);
    let hi = LEVELS
        .partition_point(|&level| level <= c)
        .min(LEVELS.len() - 1);
    let lo = hi - 1;
    let rings = &PROFILE.rings[handle];
    let a = if lo == 0 {
        [[0.0; 2]; TONES]
    } else {
        ring_response(&rings[lo - 1], h)
    };
    let b = ring_response(&rings[hi - 1], h);
    let t = (c - LEVELS[lo]) / (LEVELS[hi] - LEVELS[lo]);
    let basis: [Plane; 3] = std::array::from_fn(|zone| analytic_basis(zone, h));
    std::array::from_fn(|tone| rotate(blend(a[tone], b[tone], t), basis[tone / (TONES / 3)]))
}

struct Group {
    tone: usize,
    ab: Plane,
    wheel: Plane,
    weight: f64,
}

/// A compact summary of the baseline display colors used when projecting
/// the three jointly applied OKLab displacements onto the perceptual wheel.
pub struct Context {
    groups: [Vec<Group>; 3],
}

impl Context {
    fn from_groups(groups: impl IntoIterator<Item = (usize, Plane, u32)>) -> Self {
        let mut zones: [Vec<Group>; 3] = std::array::from_fn(|_| Vec::new());
        for (tone, ab, count) in groups {
            if count > 0 {
                zones[tone / (TONES / 3)].push(Group {
                    tone,
                    ab,
                    wheel: to_wheel(ab),
                    weight: f64::from(count),
                });
            }
        }
        for groups in &mut zones {
            let total = groups.iter().map(|group| group.weight).sum::<f64>();
            for group in groups {
                group.weight /= total;
            }
        }
        Self { groups: zones }
    }

    pub fn from_samples(samples: impl IntoIterator<Item = (f32, [f32; 2])>) -> Self {
        const CLUSTERS: usize = 9;
        let mut groups = [[(0, [0.0; 2]); CLUSTERS]; TONES];
        for (lightness, ab) in samples {
            let ab = ab.map(f64::from);
            let sector = if length(ab) < 0.012 {
                0
            } else {
                1 + (hue(ab) / 45.0) as usize % 8
            };
            let (count, sum) = &mut groups[tone_bin(lightness)][sector];
            *count += 1;
            sum[0] += ab[0];
            sum[1] += ab[1];
        }
        Self::from_groups(groups.into_iter().enumerate().flat_map(|(tone, groups)| {
            groups.map(|(n, sum)| (tone, sum.map(|v| v / f64::from(n.max(1))), n))
        }))
    }
}

pub fn tone_bin(lightness: f32) -> usize {
    let zone = if lightness < 35.0 {
        0
    } else if lightness <= 70.0 {
        1
    } else {
        2
    };
    let (lo, hi) = [(0.0, 35.0), (35.0, 70.0), (70.0, 100.0)][zone];
    let bin = (((lightness - lo) / (hi - lo)) * (TONES / 3) as f32) as usize;
    zone * (TONES / 3) + bin.min(TONES / 3 - 1)
}

fn to_wheel(ab: Plane) -> Plane {
    polar(oklab_to_wheel(hue(ab)), length(ab))
}

fn response(native: Vector, context: &Context) -> Vector {
    let columns = std::array::from_fn::<_, 3, _>(|i| column(i, [native[2 * i], native[2 * i + 1]]));
    let offsets: ToneResponse = std::array::from_fn(|tone| {
        std::array::from_fn(|axis| columns.iter().map(|col| col[tone][axis]).sum())
    });
    let measured: [Plane; 3] = std::array::from_fn(|zone| {
        let mut sum = [0.0; 2];
        let groups = if context.groups[zone].is_empty() {
            &PROFILE.ramp.groups[zone]
        } else {
            &context.groups[zone]
        };
        for group in groups {
            let [a, b] = group.ab;
            let [da, db] = offsets[group.tone];
            let [x, y] = to_wheel([a + da, b + db]);
            sum[0] += (x - group.wheel[0]) * group.weight;
            sum[1] += (y - group.wheel[1]) * group.weight;
        }
        sum
    });
    std::array::from_fn(|i| measured[i / 2][i % 2])
}

fn error(actual: Vector, target: Vector, weights: Vector) -> f64 {
    (0..6)
        .map(|i| weights[i] * (actual[i] - target[i]).powi(2))
        .sum()
}

fn linear_solve(mut matrix: [Vector; 6], mut rhs: Vector) -> Vector {
    for axis in 0..6 {
        let pivot = (axis..6)
            .max_by(|&a, &b| matrix[a][axis].abs().total_cmp(&matrix[b][axis].abs()))
            .unwrap();
        matrix.swap(axis, pivot);
        rhs.swap(axis, pivot);
        for row in axis + 1..6 {
            let factor = matrix[row][axis] / matrix[axis][axis];
            for col in axis..6 {
                matrix[row][col] -= factor * matrix[axis][col];
            }
            rhs[row] -= factor * rhs[axis];
        }
    }
    for row in (0..6).rev() {
        for col in row + 1..6 {
            rhs[row] -= matrix[row][col] * rhs[col];
        }
        rhs[row] /= matrix[row][row];
    }
    rhs
}

fn fit(target: Vector, weights: Vector, context: &Context) -> Vector {
    const RIDGE: f64 = 0.0004;
    let cost = |native: Vector| {
        error(response(native, context), target, weights)
            + RIDGE * native.iter().map(|v| v * v).sum::<f64>()
    };
    let mut native = [0.0; 6];
    for _ in 0..18 {
        let baseline = response(native, context);
        let current_cost = cost(native);
        if current_cost < 1e-14 {
            break;
        }
        let jacobian: [Vector; 6] = std::array::from_fn(|axis| {
            let mut left = native;
            let mut right = native;
            left[axis] -= 0.0005;
            right[axis] += 0.0005;
            let left = response(left, context);
            let right = response(right, context);
            std::array::from_fn(|i| (right[i] - left[i]) / 0.001)
        });
        let normal = std::array::from_fn(|row| {
            std::array::from_fn(|col| {
                let regularization = if row == col { RIDGE } else { 0.0 };
                regularization
                    + (0..6)
                        .map(|i| weights[i] * jacobian[row][i] * jacobian[col][i])
                        .sum::<f64>()
            })
        });
        let rhs = std::array::from_fn(|row| {
            (0..6)
                .map(|i| weights[i] * jacobian[row][i] * (target[i] - baseline[i]))
                .sum::<f64>()
                - RIDGE * native[row]
        });
        let step = linear_solve(normal, rhs);
        let Some(next) = [1.0, 0.5, 0.25, 0.125, 0.0625]
            .into_iter()
            .find_map(|scale| {
                let mut trial: Vector = std::array::from_fn(|i| native[i] + scale * step[i]);
                for p in trial.chunks_exact_mut(2) {
                    let norm = p[0].hypot(p[1]).max(1.0);
                    p[0] /= norm;
                    p[1] /= norm;
                }
                (cost(trial) < current_cost).then_some(trial)
            })
        else {
            break;
        };
        native = next;
    }
    native
}

pub fn positions(native: [Grade; 3]) -> [Grade; 3] {
    let points = native.map(|g| polar(g.hue, g.chroma));
    let measured = response(std::array::from_fn(|i| points[i / 2][i % 2]), &PROFILE.ramp);
    std::array::from_fn(|zone| {
        let point = [measured[2 * zone], measured[2 * zone + 1]];
        let radius = length(point);
        Grade {
            hue: if radius < 1e-8 {
                native[zone].hue
            } else {
                hue(point)
            },
            chroma: (radius / FULL_RADIUS[zone]).min(1.0),
            ..native[zone]
        }
    })
}

pub fn solve(wheel: [Grade; 3], context: Option<&Context>) -> Solution {
    let context = context.unwrap_or(&PROFILE.ramp);
    let targets =
        std::array::from_fn::<_, 3, _>(|i| polar(wheel[i].hue, wheel[i].chroma * FULL_RADIUS[i]));
    let target: Vector = std::array::from_fn(|i| targets[i / 2][i % 2]);
    // Prioritize edited zones while suppressing leakage into neutral zones.
    // Regularization keeps weak, nearly dependent columns from driving large
    // opposing chroma values on the strength of an uncertain residual.
    let weights = std::array::from_fn(|i| if wheel[i / 2].chroma > 0.0 { 1.0 } else { 0.1 });
    let native = fit(target, weights, context);
    let predicted = response(native, context);
    let at_bound = native
        .chunks_exact(2)
        .any(|p| p[0].hypot(p[1]) >= 1.0 - 1e-9);
    Solution {
        native: std::array::from_fn(|zone| {
            let p = [native[2 * zone], native[2 * zone + 1]];
            let chroma = length(p).min(1.0);
            Grade {
                chroma,
                hue: if chroma == 0.0 {
                    wheel[zone].hue
                } else {
                    hue(p)
                },
                ..wheel[zone]
            }
        }),
        handles: std::array::from_fn(|i| {
            let grade = wheel[i];
            let achieved = predicted[2 * i] * grade.hue.to_radians().cos()
                + predicted[2 * i + 1] * grade.hue.to_radians().sin();
            let radius = (achieved / FULL_RADIUS[i]).clamp(0.0, grade.chroma);
            let clamped = at_bound && radius < grade.chroma * 0.99;
            Handle {
                grade: if clamped {
                    Grade {
                        chroma: radius,
                        ..grade
                    }
                } else {
                    grade
                },
                clamped,
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposing_full_radius_requests_report_the_native_limit() {
        let wheel = [45.0, 180.0, 135.0].map(|hue| Grade {
            hue,
            chroma: 1.0,
            luminance: 0.25,
        });
        let solved = solve(wheel, None);
        assert!(solved.native.iter().all(|grade| grade.chroma <= 1.0));
        assert!(solved.native.iter().all(|grade| grade.luminance == 0.25));
        assert!(
            solved.native.iter().any(|grade| grade.chroma > 1.0 - 1e-9),
            "{:?}",
            solved.native
        );
        assert!(
            solved
                .handles
                .iter()
                .any(|handle| handle.clamped && handle.grade.chroma < 1.0),
            "{:?}",
            solved.handles
        );
    }
}
