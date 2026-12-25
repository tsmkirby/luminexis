//! Auto white-balance illuminant estimate.
//!
//! Exact port of GreyCard `auto_neutral` (`greycard-core/src/color.rs:580-737`).
//! The wrapper around it falls back to As Shot when the picture cannot name a
//! light, or when the named light would drive an extreme colour.

/// Above this fraction of a channel's clip a pixel is taken as clipped.
pub const AUTO_CLIP: f32 = 0.95;
/// Below this fraction of the sensor's white a pixel is noise.
pub const AUTO_FLOOR: f32 = 0.005;
/// Fewer usable pixels than this and the estimator will not guess.
pub const AUTO_MIN_PIXELS: usize = 300;
const AUTO_PRIOR_SPREAD: f32 = 0.25;
const AUTO_GREY_SPREAD: f32 = 0.1;

/// How far an estimated gain may sit from the as-shot gain before Auto falls
/// back. A factor of three is already a strong colour cast; beyond it the
/// picture is treated as unable to name a reliable light.
pub const AUTO_MAX_GAIN_RATIO: f32 = 3.0;

pub type Matrix3 = [[f32; 3]; 3];

/// Outcome of an Auto estimate on a sampled camera-space grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AutoEstimate {
    /// Camera-space colour of the estimated light.
    Light([f32; 3]),
    /// Keep As Shot. `reason` is photographer-facing status text.
    Fallback { reason: &'static str },
}

#[inline]
pub fn apply3(m: &Matrix3, v: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2])
}

pub fn invert3(m: Matrix3) -> Option<Matrix3> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-12 {
        return None;
    }
    let d = 1.0 / det;
    Some([
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * d,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * d,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * d,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * d,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * d,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * d,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * d,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * d,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * d,
        ],
    ])
}

fn to_camera(px: [f32; 3], gains: [f32; 3], inv: &Matrix3) -> [f32; 3] {
    let cam = apply3(inv, px);
    std::array::from_fn(|r| cam[r] / gains[r])
}

fn chroma2(px: [f32; 3], white: [f32; 3]) -> f32 {
    let g = px[1] / white[1];
    let rg = (px[0] / white[0] / g).ln();
    let bg = (px[2] / white[2] / g).ln();
    rg * rg + bg * bg
}

fn weighted_mean(pixels: &[[f32; 3]], weight: impl Fn([f32; 3]) -> f32) -> Option<[f32; 3]> {
    let (mut sum, mut total) = ([0.0f64; 3], 0.0f64);
    for &p in pixels {
        let w = f64::from(weight(p));
        total += w;
        for k in 0..3 {
            sum[k] += w * f64::from(p[k]);
        }
    }
    (total > 1e-12 && sum.iter().all(|&s| s > 0.0)).then(|| sum.map(|s| (s / total) as f32))
}

fn edges(grid: &[Option<[f32; 3]>], width: usize) -> Vec<[f32; 3]> {
    if width < 2 {
        return Vec::new();
    }
    let rows = grid.len() / width;
    let mut out = Vec::new();
    for y in 0..rows.saturating_sub(1) {
        for x in 0..width - 1 {
            let i = y * width + x;
            let (Some(a), Some(right), Some(below)) = (grid[i], grid[i + 1], grid[i + width]) else {
                continue;
            };
            let g: [f32; 3] = std::array::from_fn(|c| (right[c] - a[c]).hypot(below[c] - a[c]));
            if g.iter().all(|&v| v > 0.0) {
                out.push(g);
            }
        }
    }
    out
}

/// GreyCard `auto_neutral` (`color.rs:668-711`), ported exactly.
pub fn auto_neutral(
    pixels: &[[f32; 3]],
    width: usize,
    gains: [f32; 3],
    matrix: Matrix3,
    clip: f32,
    as_shot: [f32; 3],
) -> Option<[f32; 3]> {
    let inv = invert3(matrix)?;
    let top: [f32; 3] = std::array::from_fn(|c| (clip / gains[c]).min(1.0));
    let camera: Vec<Option<[f32; 3]>> = pixels
        .iter()
        .map(|&p| {
            let v = to_camera(p, gains, &inv);
            (0..3)
                .all(|c| v[c].is_finite() && v[c] > AUTO_FLOOR && v[c] <= top[c] * AUTO_CLIP)
                .then_some(v)
        })
        .collect();
    let usable: Vec<[f32; 3]> = camera.iter().flatten().copied().collect();
    if usable.len() < AUTO_MIN_PIXELS {
        return None;
    }
    let edges = edges(&camera, width);
    let samples = if edges.len() >= AUTO_MIN_PIXELS { &edges } else { &usable };
    let shot = as_shot.map(|g| 1.0 / g);
    let prior = AUTO_PRIOR_SPREAD * AUTO_PRIOR_SPREAD;
    let first = weighted_mean(samples, |p| 1.0 / (1.0 + chroma2(p, shot) / prior))?;
    let spread = 2.0 * AUTO_GREY_SPREAD * AUTO_GREY_SPREAD;
    let light = weighted_mean(samples, |p| (-chroma2(p, first) / spread).exp()).unwrap_or(first);
    Some(apply3(&matrix, std::array::from_fn(|c| light[c] * gains[c])))
}

/// Estimate the light from a camera-space grid already normalised to sensor white = 1.
///
/// `as_shot` are the camera's as-shot multipliers, green typically near 1.
pub fn estimate_from_camera_grid(pixels: &[[f32; 3]], width: usize, as_shot: [f32; 3]) -> AutoEstimate {
    const IDENTITY: Matrix3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if as_shot.iter().any(|g| !g.is_finite() || *g <= 0.0) {
        return AutoEstimate::Fallback { reason: "Auto white balance fell back to As Shot" };
    }
    let Some(light) = auto_neutral(pixels, width, [1.0; 3], IDENTITY, 1.0, as_shot) else {
        return AutoEstimate::Fallback { reason: "Auto white balance fell back to As Shot" };
    };
    if light.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return AutoEstimate::Fallback { reason: "Auto white balance fell back to As Shot" };
    }
    let gains = [light[1] / light[0], 1.0, light[1] / light[2]];
    let shot = [as_shot[0] / as_shot[1], 1.0, as_shot[2] / as_shot[1]];
    let extreme = (0..3).any(|c| {
        let ratio = gains[c] / shot[c];
        !ratio.is_finite() || ratio > AUTO_MAX_GAIN_RATIO || ratio < 1.0 / AUTO_MAX_GAIN_RATIO
    });
    if extreme {
        AutoEstimate::Fallback { reason: "Auto white balance fell back to As Shot" }
    } else {
        AutoEstimate::Light(light)
    }
}

/// Green-normalised camera gains that make `light` neutral.
pub fn gains_from_light(light: [f32; 3]) -> Option<[f64; 4]> {
    if light.iter().any(|v| !v.is_finite() || *v <= 0.0) {
        return None;
    }
    Some([(light[1] / light[0]) as f64, 1.0, (light[1] / light[2]) as f64, 0.0])
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY3: Matrix3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn plain(pixels: &[[f32; 3]], clip: f32) -> Option<[f32; 3]> {
        auto_neutral(pixels, 1, [1.0; 3], IDENTITY3, clip, [1.0; 3])
    }

    fn cast_ramp(cast: [f32; 3], n: usize) -> Vec<[f32; 3]> {
        (0..n)
            .map(|i| {
                let level = 0.02 + 0.6 * i as f32 / n as f32;
                cast.map(|c| c * level)
            })
            .collect()
    }

    fn ratios(px: [f32; 3]) -> [f32; 2] {
        [px[0] / px[1], px[2] / px[1]]
    }

    fn within(got: [f32; 3], cast: [f32; 3], tolerance: f32) -> bool {
        ratios(got).iter().zip(ratios(cast)).all(|(g, w)| (g / w - 1.0).abs() < tolerance)
    }

    #[test]
    fn auto_neutral_finds_the_cast_of_a_grey_ramp() {
        let cast = [1.3f32, 1.0, 0.75];
        let got = plain(&cast_ramp(cast, 2000), 1.0).unwrap();
        assert!(within(got, cast, 0.01), "{got:?}");
    }

    #[test]
    fn auto_neutral_wants_enough_of_the_picture() {
        let cast = [1.1f32, 1.0, 0.9];
        assert!(plain(&cast_ramp(cast, AUTO_MIN_PIXELS - 1), 1.0).is_none());
        assert!(plain(&cast_ramp(cast, AUTO_MIN_PIXELS), 1.0).is_some());
        let mut dark = vec![[0.001f32, 0.002, 0.001]; 5000];
        dark.extend(vec![[0.99f32, 0.99, 0.99]; 5000]);
        dark.extend(cast_ramp(cast, 100));
        assert!(plain(&dark, 1.0).is_none());
    }

    #[test]
    fn nearly_black_or_clipped_falls_back() {
        let dark = vec![[0.001f32, 0.002, 0.001]; 2000];
        assert!(matches!(
            estimate_from_camera_grid(&dark, 1, [2.0, 1.0, 1.5]),
            AutoEstimate::Fallback { .. }
        ));
        let clipped = vec![[0.99f32, 0.99, 0.99]; 2000];
        assert!(matches!(
            estimate_from_camera_grid(&clipped, 1, [2.0, 1.0, 1.5]),
            AutoEstimate::Fallback { .. }
        ));
    }

    #[test]
    fn one_dominant_colour_falls_back_instead_of_an_extreme_cast() {
        let red = (0..2000)
            .map(|i| {
                let level = 0.1 + 0.4 * (i as f32 / 2000.0);
                [level, level * 0.08, level * 0.05]
            })
            .collect::<Vec<_>>();
        assert!(matches!(
            estimate_from_camera_grid(&red, 50, [2.0, 1.0, 1.5]),
            AutoEstimate::Fallback { .. }
        ));
    }

    #[test]
    fn a_grey_ramp_is_accepted() {
        let cast = [0.55f32, 1.0, 0.72];
        match estimate_from_camera_grid(&cast_ramp(cast, 2000), 1, [1.8, 1.0, 1.4]) {
            AutoEstimate::Light(light) => assert!(within(light, cast, 0.02), "{light:?}"),
            other => panic!("{other:?}"),
        }
    }
}
